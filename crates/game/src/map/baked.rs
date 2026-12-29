//! Lumière du ciel précalculée (sans Bevy) : combien de ciel voit chaque point de la ville.
//!
//! C'est le « light baking » des scènes Blender, adapté à un jeu où l'heure change. On ne fige pas
//! la lumière elle-même, seulement ce qui ne bouge jamais : la part de ciel visible depuis chaque
//! point de la rue, et de quel côté elle se trouve. Le soleil, l'heure et la pluie restent
//! calculés en direct ; `light.wesl` les combine avec ce volume.
//!
//! Principe : une carte des hauteurs des immeubles, puis, pour chaque point et 12 directions, la
//! hauteur de l'horizon bâti. Ce qui dépasse l'horizon est du ciel. Chaque case garde quatre
//! nombres (harmoniques sphériques d'ordre 1), assez pour retrouver la lumière reçue par une
//! surface tournée dans n'importe quel sens.

use std::f32::consts::{PI, TAU};

/// Case du volume, au sol (m) et en hauteur (m). Plus fin, le volume dépasse vite 100 Mo pour une
/// ville de 4 km, sans différence à l'œil.
pub const CELL: f32 = 3.2;
pub const LAYER: f32 = 4.0;
/// Couches en hauteur, et hauteur de la première (m) : on couvre jusqu'aux combles.
pub const LAYERS: usize = 8;
pub const FIRST_LAYER: f32 = 0.4;
/// Case de la carte des hauteurs (m) : deux fois plus fine que le volume.
const FINE: f32 = CELL / 2.0;
/// Directions regardées autour d'un point.
const DIRECTIONS: usize = 12;
/// Pas réguliers jusqu'à 20 m, puis de plus en plus longs jusqu'à `REACH` m.
const EVEN_STEPS: usize = 16;
const STRETCH: f32 = 1.18;
const REACH: f32 = 130.0;
/// Feuillage : rayon d'une couronne (m), hauteur de son dessous, part du ciel qu'elle cache.
const CROWN_RADIUS: f32 = 2.8;
const CROWN_BOTTOM: f32 = 3.5;
const CROWN_SHADE: f32 = 0.45;
/// Passes qui étendent les valeurs de la rue à l'intérieur des murs (en cases).
const SPREAD: usize = 3;

/// Une case prête pour la texture, et la case prise dans un immeuble. Aucun ciel ne donne quatre
/// zéros : il faudrait qu'il soit à la fois tout à l'ouest et tout au nord.
type Texel = [u8; 4];
const BLOCKED: Texel = [0; 4];

/// Un immeuble : contour, cours et hauteur qui cache le ciel (m).
pub struct Block<'a> {
    pub outer: &'a [[f32; 2]],
    pub holes: &'a [Vec<[f32; 2]>],
    pub top: f32,
}

/// Volume précalculé, prêt à devenir une texture 3D : x vers l'est, y vers le sud, z vers le haut.
pub struct SkyVolume {
    pub size: [usize; 3],
    /// Coin bas nord-ouest du volume (m), bords des cases compris.
    pub min: [f32; 3],
    /// Rouge, vert, bleu : direction moyenne du ciel (x, y, z du jeu) ; alpha : ouverture.
    pub texels: Vec<Texel>,
}

/// Ouverture `a` (0 à 1) et direction `b` du ciel vu d'un point ; voir `sky_light`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sight {
    pub a: f32,
    pub b: [f32; 3],
}

impl Sight {
    /// Terrain nu : tout le ciel.
    #[cfg(test)]
    pub const OPEN: Sight = Sight {
        a: 1.0,
        b: [0.0, 1.0, 0.0],
    };

    /// Lumière du ciel reçue par une surface de normale `n` : 1 au sol d'un terrain nu, 0,5 pour un
    /// mur isolé. Même formule que `light.wesl`.
    #[cfg(test)]
    pub fn sky_light(&self, n: [f32; 3]) -> f32 {
        let along: f32 = (0..3).map(|k| self.b[k] * n[k]).sum();
        (0.5 * (self.a + along)).clamp(0.0, 1.0)
    }

    fn pack(&self) -> Texel {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        [
            byte(self.b[0] * 0.5 + 0.5),
            byte(self.b[1]),
            byte(self.b[2] * 0.5 + 0.5),
            byte(self.a),
        ]
    }
}

/// Grille plate de `w` × `h` cases de `cell` m, coin nord-ouest en `min`.
struct Grid {
    min: [f32; 2],
    w: usize,
    h: usize,
    cells: Vec<f32>,
}

impl Grid {
    fn new(min: [f32; 2], w: usize, h: usize) -> Self {
        Self {
            min,
            w,
            h,
            cells: vec![0.0; w * h],
        }
    }

    /// Valeur à la position `p`, 0 hors de la grille.
    fn at(&self, p: [f32; 2]) -> f32 {
        let x = (p[0] - self.min[0]) / FINE;
        let z = (p[1] - self.min[1]) / FINE;
        if x < 0.0 || z < 0.0 || x >= self.w as f32 || z >= self.h as f32 {
            return 0.0;
        }
        self.cells[z as usize * self.w + x as usize]
    }

    /// Remplit un polygone à trous, ligne par ligne (règle pair-impair), en gardant le maximum.
    fn fill(&mut self, block: &Block) {
        let rings = || std::iter::once(block.outer).chain(block.holes.iter().map(Vec::as_slice));
        let (mut z0, mut z1) = (f32::MAX, f32::MIN);
        for p in block.outer {
            z0 = z0.min(p[1]);
            z1 = z1.max(p[1]);
        }
        let row = |z: f32| ((z - self.min[1]) / FINE - 0.5).ceil().max(0.0) as usize;
        let (first, last) = (row(z0), row(z1).min(self.h));
        let mut cuts = Vec::new();
        for r in first..last {
            let z = self.min[1] + (r as f32 + 0.5) * FINE;
            cuts.clear();
            for ring in rings() {
                for (i, a) in ring.iter().enumerate() {
                    let b = ring[(i + 1) % ring.len()];
                    if (a[1] <= z) != (b[1] <= z) {
                        cuts.push(a[0] + (z - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
            }
            cuts.sort_by(f32::total_cmp);
            for pair in cuts.as_chunks::<2>().0 {
                let col = |x: f32| ((x - self.min[0]) / FINE - 0.5).ceil().max(0.0) as usize;
                for c in col(pair[0])..col(pair[1]).min(self.w) {
                    let cell = &mut self.cells[r * self.w + c];
                    *cell = cell.max(block.top);
                }
            }
        }
    }

    /// Marque un disque autour de `p`.
    fn stamp(&mut self, p: [f32; 2], radius: f32) {
        let n = (radius / FINE).ceil() as i32;
        let (cx, cz) = (
            ((p[0] - self.min[0]) / FINE).floor() as i32,
            ((p[1] - self.min[1]) / FINE).floor() as i32,
        );
        for z in cz - n..=cz + n {
            for x in cx - n..=cx + n {
                let inside = x >= 0 && z >= 0 && (x as usize) < self.w && (z as usize) < self.h;
                let far = ((x - cx).pow(2) + (z - cz).pow(2)) as f32 * FINE * FINE;
                if inside && far <= radius * radius {
                    self.cells[z as usize * self.w + x as usize] = 1.0;
                }
            }
        }
    }
}

/// Distances regardées dans chaque direction (m).
fn steps() -> Vec<f32> {
    let mut out: Vec<f32> = (1..=EVEN_STEPS).map(|k| k as f32 * FINE).collect();
    let mut s = EVEN_STEPS as f32 * FINE * STRETCH;
    while s < REACH {
        out.push(s);
        s *= STRETCH;
    }
    out
}

/// Ciel vu depuis la colonne `p`, à chaque couche. `None` : la couche est dans un immeuble.
fn look_up(
    heights: &Grid,
    p: [f32; 2],
    rays: &[[f32; 2]],
    steps: &[f32],
) -> [Option<Sight>; LAYERS] {
    let own = heights.at(p);
    let level = |k: usize| FIRST_LAYER + k as f32 * LAYER;
    let mut sum = [Sight::default(); LAYERS];
    for d in rays {
        // Pente de l'horizon bâti, par couche.
        let mut slope = [0.0f32; LAYERS];
        for &s in steps {
            let h = heights.at([p[0] + d[0] * s, p[1] + d[1] * s]);
            if h > 0.0 {
                for (k, v) in slope.iter_mut().enumerate() {
                    *v = v.max((h - level(k)) / s);
                }
            }
        }
        for (sight, t) in sum.iter_mut().zip(slope) {
            // Ciel visible de l'horizon (élévation `e`) au zénith, dans ce secteur.
            let sin = t / (1.0 + t * t).sqrt();
            let e = t.atan();
            let flat = (PI / 2.0 - e) / 2.0 - (2.0 * e).sin() / 4.0;
            sight.a += 1.0 - sin;
            sight.b[1] += (1.0 - sin * sin) / 2.0;
            sight.b[0] += flat * d[0];
            sight.b[2] += flat * d[1];
        }
    }
    let sector = TAU / rays.len() as f32;
    std::array::from_fn(|k| {
        (level(k) >= own).then(|| Sight {
            a: sum[k].a * sector / TAU,
            b: sum[k].b.map(|v| v * sector / PI),
        })
    })
}

/// Étend les valeurs de la rue aux cases prises dans les murs : sinon une façade, à cheval sur
/// deux cases, lirait à moitié le noir de l'intérieur.
fn spread(layer: &mut [Texel], w: usize) {
    let h = layer.len() / w;
    for _ in 0..SPREAD {
        let before = layer.to_vec();
        for (i, cell) in layer.iter_mut().enumerate() {
            if *cell != BLOCKED {
                continue;
            }
            let (x, z) = ((i % w) as i32, (i / w) as i32);
            let (mut sum, mut n) = ([0u32; 4], 0);
            for (dx, dz) in (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx, dz))) {
                let (x, z) = (x + dx, z + dz);
                if x < 0 || z < 0 || x >= w as i32 || z >= h as i32 {
                    continue;
                }
                let near = before[z as usize * w + x as usize];
                if near != BLOCKED {
                    for (s, v) in sum.iter_mut().zip(near) {
                        *s += u32::from(v);
                    }
                    n += 1;
                }
            }
            if n > 0 {
                *cell = sum.map(|v| ((v + n / 2) / n) as u8);
            }
        }
    }
}

/// Précalcule le ciel vu dans la zone `[x0, z0, x1, z1]`. Réparti sur tous les cœurs.
pub fn bake(blocks: &[Block], trees: &[[f32; 2]], area: [f32; 4]) -> SkyVolume {
    let min = [area[0], area[1]];
    let cells = |a: f32, b: f32| ((b - a) / CELL).ceil().max(1.0) as usize;
    let (w, h) = (cells(area[0], area[2]), cells(area[1], area[3]));
    let mut heights = Grid::new(min, w * 2, h * 2);
    for b in blocks {
        heights.fill(b);
    }
    let mut leaves = Grid::new(min, w * 2, h * 2);
    for t in trees {
        leaves.stamp(*t, CROWN_RADIUS);
    }
    let rays: Vec<[f32; 2]> = (0..DIRECTIONS)
        .map(|k| {
            let t = (k as f32 + 0.5) / DIRECTIONS as f32 * TAU;
            [t.cos(), t.sin()]
        })
        .collect();
    let steps = steps();

    // Une colonne de la ville par élément, rangées par lignes ; chaque cœur prend un lot de lignes.
    let mut columns = vec![[BLOCKED; LAYERS]; w * h];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        for (part, rows) in columns.chunks_mut(w * h.div_ceil(threads)).enumerate() {
            let (heights, leaves, rays, steps) = (&heights, &leaves, &rays, &steps);
            let first = part * h.div_ceil(threads);
            scope.spawn(move || {
                for (i, column) in rows.iter_mut().enumerate() {
                    let p = [
                        min[0] + ((i % w) as f32 + 0.5) * CELL,
                        min[1] + ((first + i / w) as f32 + 0.5) * CELL,
                    ];
                    let mut seen = look_up(heights, p, rays, steps);
                    // Sous un arbre : une partie du ciel est derrière les feuilles.
                    let quarter = FINE / 2.0;
                    let cover: f32 = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
                        .iter()
                        .map(|(x, z)| leaves.at([p[0] + x * quarter, p[1] + z * quarter]))
                        .sum::<f32>()
                        / 4.0;
                    if cover > 0.0 {
                        for (k, s) in seen.iter_mut().enumerate() {
                            if let Some(s) = s
                                && FIRST_LAYER + k as f32 * LAYER < CROWN_BOTTOM
                            {
                                let keep = 1.0 - CROWN_SHADE * cover;
                                s.a *= keep;
                                s.b = s.b.map(|v| v * keep);
                            }
                        }
                    }
                    *column = seen.map(|s| s.map_or(BLOCKED, |s| s.pack()));
                }
            });
        }
    });

    let mut texels = Vec::with_capacity(w * h * LAYERS);
    for k in 0..LAYERS {
        let mut layer: Vec<Texel> = columns.iter().map(|c| c[k]).collect();
        spread(&mut layer, w);
        let dark = Sight::default().pack();
        texels.extend(layer.iter().map(|&t| if t == BLOCKED { dark } else { t }));
    }
    SkyVolume {
        size: [w, h, LAYERS],
        min: [min[0], FIRST_LAYER - LAYER / 2.0, min[1]],
        texels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f32, z0: f32, x1: f32, z1: f32) -> Vec<[f32; 2]> {
        vec![[x0, z0], [x0, z1], [x1, z1], [x1, z0]]
    }

    fn read(v: &SkyVolume, p: [f32; 3]) -> Sight {
        let ix = ((p[0] - v.min[0]) / CELL) as usize;
        let iz = ((p[2] - v.min[2]) / CELL) as usize;
        let iy = ((p[1] - v.min[1]) / LAYER) as usize;
        let t = v.texels[(iy * v.size[1] + iz) * v.size[0] + ix].map(|c| c as f32 / 255.0);
        Sight {
            a: t[3],
            b: [t[0] * 2.0 - 1.0, t[1], t[2] * 2.0 - 1.0],
        }
    }

    /// Une rue nord-sud de 10 m de large, entre deux immeubles de 20 m.
    fn street() -> SkyVolume {
        let (left, right) = (rect(-40.0, -60.0, -5.0, 60.0), rect(5.0, -60.0, 40.0, 60.0));
        let block = |outer| Block {
            outer,
            holes: &[],
            top: 20.0,
        };
        bake(
            &[block(&left), block(&right)],
            &[],
            [-100.0, -100.0, 100.0, 100.0],
        )
    }

    #[test]
    fn open_ground_sees_the_whole_sky() {
        let v = bake(&[], &[], [0.0, 0.0, 50.0, 40.0]);
        let cells = |m: f32| (m / CELL).ceil() as usize;
        assert_eq!(v.size, [cells(50.0), cells(40.0), LAYERS]);
        let s = read(&v, [25.0, 0.4, 20.0]);
        assert!((s.sky_light([0.0, 1.0, 0.0]) - 1.0).abs() < 0.02);
        for n in [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0]] {
            assert!(
                (s.sky_light(n) - 0.5).abs() < 0.02,
                "mur isolé : la moitié du ciel"
            );
        }
        assert!(s.sky_light([0.0, -1.0, 0.0]) < 0.02, "rien par-dessous");
    }

    #[test]
    fn a_street_is_darker_at_its_foot_than_near_the_roofs() {
        let v = street();
        let up = [0.0, 1.0, 0.0];
        let (low, high) = (
            read(&v, [0.0, 0.4, 0.0]).sky_light(up),
            read(&v, [0.0, 17.0, 0.0]).sky_light(up),
        );
        // Au milieu d'une rue de 10 m entre deux murs de 20 m, la théorie donne sin(atan(5/20)).
        assert!((low - 0.243).abs() < 0.08, "pied de la rue : {low}");
        assert!(high > 2.0 * low, "haut de la rue : {high}");
        assert!(
            read(&v, [0.0, 0.4, 85.0]).sky_light(up) > 0.8,
            "place dégagée"
        );
    }

    #[test]
    fn a_wall_looks_away_from_its_building_and_never_reads_black() {
        let v = street();
        let s = read(&v, [48.0, 4.0, 0.0]);
        assert!(s.b[0] > 0.2, "le ciel est du côté dégagé : {s:?}");
        assert!(s.sky_light([1.0, 0.0, 0.0]) > s.sky_light([-1.0, 0.0, 0.0]) + 0.2);
        // Juste derrière la façade : la valeur de la rue, pas zéro.
        assert!(read(&v, [-6.0, 4.0, 0.0]).a > 0.05);
    }

    #[test]
    fn leaves_shade_the_ground_but_not_the_upper_floors() {
        let v = bake(&[], &[[25.0, 25.0]], [0.0, 0.0, 50.0, 50.0]);
        assert!(read(&v, [25.0, 0.4, 25.0]).a < 0.65);
        assert!(read(&v, [25.0, 8.0, 25.0]).a > 0.98);
        assert!(read(&v, [40.0, 0.4, 40.0]).a > 0.98);
    }

    #[test]
    fn courtyards_stay_open_in_the_height_map() {
        let outer = rect(0.0, 0.0, 40.0, 40.0);
        let holes = vec![rect(15.0, 15.0, 25.0, 25.0)];
        let mut g = Grid::new([-10.0, -10.0], 48, 48);
        g.fill(&Block {
            outer: &outer,
            holes: &holes,
            top: 18.0,
        });
        assert_eq!(g.at([5.0, 5.0]), 18.0);
        assert_eq!(g.at([20.0, 20.0]), 0.0);
        assert_eq!(g.at([-5.0, 20.0]), 0.0);
    }

    #[test]
    fn packing_keeps_the_values() {
        assert_eq!(Sight::OPEN.pack(), [128, 255, 128, 255]);
    }
}
