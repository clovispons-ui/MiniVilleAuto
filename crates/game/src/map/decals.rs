//! Détails de chaussée et de mur (P64), dessinés et posés par le code, sans Bevy dans la logique.
//!
//! - **Décalques** : fissures, rustines, taches d'huile, plaques d'égout et grilles d'avaloir,
//!   dessinés dans un atlas RGBA de 512 × 512 (8 cellules de 128 px) et posés en quads à plat juste
//!   au-dessus du bitume, le long des routes, avec une graine déterministe (aucun hasard : la même
//!   carte donne toujours les mêmes décalques).
//! - **Marquages usés** : une texture de masque (alpha) qui troue les lignes blanches par endroits.
//! - **Affiches** sur les murs, tirées des six affiches inventées de P62.
//!
//! Choix : le plan proposait `ForwardDecal`, qui exige un `DepthPrepass` sur la caméra (absent en
//! Basse et Moyenne). Le terrain étant plat, de simples quads à plat font le même travail partout.

use std::collections::HashMap;

use mapgen::types::MapFile;

use super::facade::mip_chain;
use super::geometry::MeshData;
use super::neon::ad_uv_rect;
use super::roads::{MARK_Y, road_chunk_of};
use super::shops::Placed;

pub const ATLAS_SIZE: usize = 512;
const CELL: usize = 128;
const COLS: usize = ATLAS_SIZE / CELL;

/// Les huit cellules de l'atlas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    CrackA = 0,
    CrackB = 1,
    Patch = 2,
    Oil = 3,
    Manhole = 4,
    Grate = 5,
    Trench = 6,
    OilB = 7,
}

/// Hauteur des décalques : au-dessus des marquages (`MARK_Y`), sous les roues.
const DECAL_Y: f32 = MARK_Y + 0.004;
/// Distance moyenne entre deux emplacements candidats le long d'une route (m), et jitter.
const STEP: f32 = 17.0;
const STEP_JITTER: f32 = 10.0;
/// Routes sans décalque : chemins piétons, escaliers.
const SKIP_CLASSES: [&str; 5] = ["footway", "path", "pedestrian", "steps", "cycleway"];
/// Une chaussée plus étroite (m) n'a pas de décalque (impasses, allées).
const MIN_ROAD_W: f32 = 3.5;

/// Un décalque posé : centre `[x, z]`, axe `u` (unitaire, `[x, z]`) et tailles `(le long de u, en travers)`.
#[derive(Debug, Clone, Copy)]
pub struct Decal {
    pub kind: Kind,
    pub center: [f32; 2],
    pub u: [f32; 2],
    pub size: (f32, f32),
}

/// Hash 64 bits d'un entier (SplitMix64) : tout le « hasard » des décalques en vient.
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Nombre dans [0, 1[ tiré de `h`.
fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Le type de décalque et sa taille d'après un tirage `r` dans [0, 1[ : 38 % fissures, 17 %
/// rustines, 8 % tranchées, 14 % taches, 13 % plaques, 10 % grilles.
fn kind_for(r: f32) -> Kind {
    match r {
        r if r < 0.20 => Kind::CrackA,
        r if r < 0.38 => Kind::CrackB,
        r if r < 0.55 => Kind::Patch,
        r if r < 0.63 => Kind::Trench,
        r if r < 0.72 => Kind::Oil,
        r if r < 0.77 => Kind::OilB,
        r if r < 0.90 => Kind::Manhole,
        _ => Kind::Grate,
    }
}

/// Taille (m) d'un décalque (le long de l'axe, en travers) pour un tirage `r` de variation.
fn size_of(kind: Kind, r: f32) -> (f32, f32) {
    let k = 0.8 + 0.5 * r;
    match kind {
        Kind::CrackA | Kind::CrackB => (3.2 * k, 3.2 * k),
        Kind::Patch => (2.4 * k, 1.8 * k),
        Kind::Trench => (4.0 * k, 0.9 * k),
        Kind::Oil | Kind::OilB => (1.5 * k, 1.5 * k),
        Kind::Manhole => (0.9, 0.9),
        Kind::Grate => (0.8, 0.45),
    }
}

/// Pose les décalques le long de toutes les routes de la carte.
pub fn place(map: &MapFile) -> Vec<Decal> {
    let mut out = Vec::new();
    for (ri, road) in map.roads.iter().enumerate() {
        if SKIP_CLASSES.contains(&road.class.as_str()) || road.width < MIN_ROAD_W {
            continue;
        }
        let seed = mix(road.id ^ (ri as u64).wrapping_mul(0x1000_0000_01B3));
        let mut next = STEP * unit(mix(seed));
        let mut walked = 0.0f32;
        let mut k = 0u64;
        for w in road.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if len < 1e-3 {
                continue;
            }
            let t = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let n = [-t[1], t[0]];
            while next < walked + len {
                k += 1;
                let h = mix(seed ^ k.wrapping_mul(0x2545_F491_4F6C_DD1D));
                let (r_kind, r_pos, r_var, r_yaw) = (
                    unit(h),
                    unit(mix(h ^ 1)),
                    unit(mix(h ^ 2)),
                    unit(mix(h ^ 3)),
                );
                let kind = kind_for(r_kind);
                let s = next - walked;
                let half = road.width / 2.0;
                // Où en travers : plaques et taches vers le milieu d'une voie, grilles au bord,
                // fissures et rustines n'importe où sur la chaussée.
                let across = match kind {
                    Kind::Manhole | Kind::Oil | Kind::OilB => (r_pos - 0.5) * half * 1.0,
                    Kind::Grate => (if r_pos < 0.5 { -1.0 } else { 1.0 }) * (half - 0.4),
                    _ => (r_pos - 0.5) * 2.0 * (half - 0.6).max(0.0),
                };
                let center = [
                    a[0] + t[0] * s + n[0] * across,
                    a[1] + t[1] * s + n[1] * across,
                ];
                // Axe : le long de la route, avec un écart pour les fissures et les taches.
                let wobble = match kind {
                    Kind::CrackA | Kind::CrackB | Kind::OilB => (r_yaw - 0.5) * 2.4,
                    Kind::Patch | Kind::Trench => (r_yaw - 0.5) * 0.3,
                    Kind::Grate => 0.0, // une bouche d'égout suit le caniveau
                    _ => (r_yaw - 0.5) * std::f32::consts::TAU,
                };
                let (sn, cs) = wobble.sin_cos();
                let u = [t[0] * cs - t[1] * sn, t[0] * sn + t[1] * cs];
                // Le caniveau de cette rue peut traverser une autre chaussée, au carrefour.
                if kind != Kind::Grate || !in_another_road(map, ri, center) {
                    out.push(Decal {
                        kind,
                        center,
                        u,
                        size: size_of(kind, r_var),
                    });
                }
                next += STEP + STEP_JITTER * (unit(mix(h ^ 4)) - 0.5) * 2.0;
            }
            walked += len;
        }
    }
    out
}

/// `p` est nettement dans la chaussée d'une autre route que la `ri`-ème.
fn in_another_road(map: &MapFile, ri: usize, p: [f32; 2]) -> bool {
    map.roads.iter().enumerate().any(|(i, r)| {
        i != ri
            && r.points
                .windows(2)
                .any(|w| super::roads::project(p, w[0], w[1]).1 < r.width / 2.0 - 0.6)
    })
}

/// UV `[u0, v0, u1, v1]` du motif dans sa cellule de l'atlas. Les motifs allongés n'en remplissent
/// que le milieu : `size_of` donne la taille du motif, pas celle de la cellule.
fn cell_uv(kind: Kind) -> [f32; 4] {
    let i = kind as usize;
    let (cx, cy) = ((i % COLS) * CELL, (i / COLS) * CELL);
    let s = ATLAS_SIZE as f32;
    let [x0, y0, x1, y1] = match kind {
        Kind::Patch => [14.0, 26.0, 114.0, 102.0],
        Kind::Trench => [2.0, 51.0, 126.0, 77.0],
        Kind::Grate => [8.0, 32.0, 120.0, 96.0],
        _ => [1.0, 1.0, CELL as f32 - 1.0, CELL as f32 - 1.0],
    };
    let (cx, cy) = (cx as f32, cy as f32);
    [(cx + x0) / s, (cy + y0) / s, (cx + x1) / s, (cy + y1) / s]
}

/// Quads à plat des décalques, un mesh par chunk de route.
pub fn meshes(decals: &[Decal]) -> HashMap<(i32, i32), MeshData> {
    let mut out: HashMap<(i32, i32), MeshData> = HashMap::new();
    let white = [1.0; 4];
    for d in decals {
        let (u, v) = (d.u, [-d.u[1], d.u[0]]);
        let (hw, hh) = (d.size.0 / 2.0, d.size.1 / 2.0);
        let p = |a: f32, b: f32| {
            [
                d.center[0] + u[0] * a * hw + v[0] * b * hh,
                DECAL_Y,
                d.center[1] + u[1] * a * hw + v[1] * b * hh,
            ]
        };
        let r = cell_uv(d.kind);
        out.entry(road_chunk_of(d.center)).or_default().push_quad(
            [p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)],
            [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]],
            [0.0, 1.0, 0.0],
            white,
        );
    }
    out
}

// ---------- dessin ----------

struct Img {
    px: Vec<u8>,
    size: usize,
}

impl Img {
    fn new(size: usize) -> Self {
        Self {
            px: vec![0; size * size * 4],
            size,
        }
    }

    /// Mélange (alpha « par-dessus ») la couleur `c` d'opacité `a` au pixel `(x, y)`.
    fn blend(&mut self, x: i32, y: i32, c: [u8; 3], a: f32) {
        if x < 0 || y < 0 || x >= self.size as i32 || y >= self.size as i32 {
            return;
        }
        let i = (y as usize * self.size + x as usize) * 4;
        let old = self.px[i + 3] as f32 / 255.0;
        let out = a + old * (1.0 - a);
        if out <= 0.0 {
            return;
        }
        for (k, &ck) in c.iter().enumerate() {
            let mixed = (ck as f32 * a + self.px[i + k] as f32 * old * (1.0 - a)) / out;
            self.px[i + k] = mixed.round() as u8;
        }
        self.px[i + 3] = (out * 255.0).round() as u8;
    }

    fn disc(&mut self, cx: f32, cy: f32, r: f32, c: [u8; 3], a: f32) {
        let m = r.ceil() as i32 + 1;
        for dy in -m..=m {
            for dx in -m..=m {
                let d = ((dx as f32).hypot(dy as f32) - r).max(0.0);
                // Bord adouci sur 1 px.
                let cover = (1.0 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(cx as i32 + dx, cy as i32 + dy, c, a * cover);
                }
            }
        }
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), w: f32, c: [u8; 3], alpha: f32) {
        let n = ((b.0 - a.0).hypot(b.1 - a.1) * 2.0).ceil().max(1.0) as i32;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            self.disc(
                a.0 + (b.0 - a.0) * t,
                a.1 + (b.1 - a.1) * t,
                w / 2.0,
                c,
                alpha,
            );
        }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 3], a: f32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.blend(xx, yy, c, a);
            }
        }
    }
}

/// Bruit de valeur sur la grille entière (pour les bords irréguliers et les taches).
fn vnoise(x: f32, y: f32, seed: u64) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let h = |a: f32, b: f32| {
        unit(mix(
            seed ^ mix((a as i64 as u64) ^ ((b as i64 as u64) << 32))
        ))
    };
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    l(
        l(h(ix, iy), h(ix + 1.0, iy), ux),
        l(h(ix, iy + 1.0), h(ix + 1.0, iy + 1.0), ux),
        uy,
    )
}

/// Fissure : une ligne principale en zigzag d'un bord à l'autre de la cellule, et des branches.
fn draw_crack(img: &mut Img, ox: i32, oy: i32, seed: u64) {
    let dark = [14, 14, 16];
    let (ox, oy) = (ox as f32, oy as f32);
    let mut rng = seed;
    let mut next = || {
        rng = mix(rng);
        unit(rng)
    };
    let mut p = (ox + 4.0, oy + 40.0 + next() * 48.0);
    let mut branches = Vec::new();
    while p.0 < ox + CELL as f32 - 6.0 {
        let q = (
            p.0 + 6.0 + next() * 8.0,
            (p.1 + (next() - 0.5) * 16.0).clamp(oy + 8.0, oy + CELL as f32 - 8.0),
        );
        img.line(p, q, 1.8 + next(), dark, 0.85);
        if next() < 0.3 {
            branches.push((q, if next() < 0.5 { -1.0 } else { 1.0 }));
        }
        p = q;
    }
    for (start, dir) in branches {
        let mut b = start;
        for _ in 0..(2 + (next() * 3.0) as i32) {
            let e = (b.0 + 3.0 + next() * 6.0, b.1 + dir * (4.0 + next() * 7.0));
            img.line(b, e, 1.2, dark, 0.8);
            b = e;
        }
    }
}

/// Rectangle aux bords irréguliers : une rustine de bitume neuf, plus sombre et plus lisse.
fn draw_patch(img: &mut Img, ox: i32, oy: i32, w: i32, h: i32, shade: u8, seed: u64) {
    let (x0, y0) = (ox + (CELL as i32 - w) / 2, oy + (CELL as i32 - h) / 2);
    for y in 0..h {
        for x in 0..w {
            // Bord ébréché : le rectangle recule de 0 à 3 px selon un bruit.
            let edge = (x.min(w - 1 - x)).min(y.min(h - 1 - y)) as f32;
            let jag = vnoise(x as f32 / 5.0, y as f32 / 5.0, seed) * 3.5;
            if edge < jag {
                continue;
            }
            let grain = 0.9 + 0.2 * vnoise(x as f32 / 1.5, y as f32 / 1.5, seed ^ 7);
            let c = (shade as f32 * grain).clamp(0.0, 255.0) as u8;
            img.blend(x0 + x, y0 + y, [c, c, c + 3], 0.92);
        }
    }
    // Joint de bitume noir tout autour.
    for x in 0..w {
        img.blend(x0 + x, y0, [12, 12, 12], 0.7);
        img.blend(x0 + x, y0 + h - 1, [12, 12, 12], 0.7);
    }
    for y in 0..h {
        img.blend(x0, y0 + y, [12, 12, 12], 0.7);
        img.blend(x0 + w - 1, y0 + y, [12, 12, 12], 0.7);
    }
}

/// Tache d'huile : un disque très sombre aux bords en bruit, qui s'efface vers l'extérieur.
fn draw_oil(img: &mut Img, ox: i32, oy: i32, seed: u64, stretch: f32) {
    let c = CELL as f32 / 2.0;
    for y in 0..CELL as i32 {
        for x in 0..CELL as i32 {
            let (dx, dy) = ((x as f32 - c) / (c * stretch), (y as f32 - c) / c);
            let r = dx.hypot(dy);
            let wobble = 0.62 + 0.30 * (vnoise(x as f32 / 9.0, y as f32 / 9.0, seed) - 0.5) * 2.0;
            let a = ((wobble - r) / 0.25).clamp(0.0, 1.0);
            if a > 0.0 {
                img.blend(ox + x, oy + y, [8, 8, 10], 0.72 * a);
            }
        }
    }
}

/// Plaque d'égout : disque de fonte avec un anneau clair et un quadrillage en relief.
fn draw_manhole(img: &mut Img, ox: i32, oy: i32) {
    let c = (ox as f32 + 64.0, oy as f32 + 64.0);
    img.disc(c.0, c.1, 58.0, [30, 30, 33], 1.0);
    img.disc(c.0, c.1, 52.0, [62, 62, 66], 1.0);
    img.disc(c.0, c.1, 46.0, [40, 40, 44], 1.0);
    for k in -3..=3 {
        let o = k as f32 * 11.0;
        img.line(
            (c.0 - 40.0, c.1 + o),
            (c.0 + 40.0, c.1 + o),
            2.5,
            [70, 70, 76],
            0.9,
        );
        img.line(
            (c.0 + o, c.1 - 40.0),
            (c.0 + o, c.1 + 40.0),
            2.5,
            [70, 70, 76],
            0.9,
        );
    }
    img.disc(c.0, c.1, 8.0, [78, 78, 84], 1.0);
}

/// Grille d'avaloir : cadre de fonte, barres claires sur fond noir.
fn draw_grate(img: &mut Img, ox: i32, oy: i32) {
    let (w, h) = (112, 64);
    let (x0, y0) = (ox + (CELL as i32 - w) / 2, oy + (CELL as i32 - h) / 2);
    img.rect(x0, y0, w, h, [26, 26, 28], 1.0);
    img.rect(x0 + 5, y0 + 5, w - 10, h - 10, [4, 4, 5], 1.0);
    let mut x = x0 + 9;
    while x < x0 + w - 9 {
        img.rect(x, y0 + 5, 6, h - 10, [72, 72, 78], 1.0);
        x += 13;
    }
}

/// Atlas RGBA (avec mipmaps) des décalques.
pub fn atlas() -> (Vec<u8>, u32) {
    let mut img = Img::new(ATLAS_SIZE);
    let o = |k: Kind| {
        (
            ((k as usize % COLS) * CELL) as i32,
            ((k as usize / COLS) * CELL) as i32,
        )
    };
    let (x, y) = o(Kind::CrackA);
    draw_crack(&mut img, x, y, 11);
    let (x, y) = o(Kind::CrackB);
    draw_crack(&mut img, x, y, 4242);
    let (x, y) = o(Kind::Patch);
    draw_patch(&mut img, x, y, 100, 76, 58, 3);
    let (x, y) = o(Kind::Oil);
    draw_oil(&mut img, x, y, 5, 1.0);
    let (x, y) = o(Kind::Manhole);
    draw_manhole(&mut img, x, y);
    let (x, y) = o(Kind::Grate);
    draw_grate(&mut img, x, y);
    let (x, y) = o(Kind::Trench);
    draw_patch(&mut img, x, y, 124, 26, 50, 9);
    let (x, y) = o(Kind::OilB);
    draw_oil(&mut img, x, y, 77, 0.55);
    mip_chain(img.px, ATLAS_SIZE)
}

/// Masque des marquages usés : blanc partout, avec des trous irréguliers (alpha). Texture de
/// 128 px répétée tous les 3 m. Les trous couvrent environ le quart de la surface.
pub fn worn_mask() -> (Vec<u8>, u32) {
    const N: usize = 128;
    let mut img = Img::new(N);
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32, y as f32);
            // Bruit périodique : on replie les coordonnées pour que la texture se raccorde.
            let big = vnoise_tile(fx / 21.0, fy / 21.0, 6, 31);
            let fine = vnoise_tile(fx / 4.0, fy / 4.0, 32, 77);
            let worn = big * 0.75 + fine * 0.25;
            let alpha = if worn > 0.62 { 0 } else { 255 };
            img.px[(y * N + x) * 4..(y * N + x) * 4 + 4].copy_from_slice(&[255, 255, 255, alpha]);
        }
    }
    mip_chain(img.px, N)
}

/// Bruit de valeur de période `period` cellules (raccord parfait en répétant la texture).
fn vnoise_tile(x: f32, y: f32, period: i32, seed: u64) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let h = |a: i32, b: i32| {
        unit(mix(seed
            ^ mix(
                a.rem_euclid(period) as u64 | ((b.rem_euclid(period) as u64) << 32)
            )))
    };
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    l(
        l(h(ix, iy), h(ix + 1, iy), ux),
        l(h(ix, iy + 1), h(ix + 1, iy + 1), ux),
        uy,
    )
}

// ---------- affiches ----------

/// Affiche sur un mur : taille (m) et hauteur du bas.
const POSTER_SIZE: (f32, f32) = (0.8, 1.1);
const POSTER_BOTTOM: f32 = 1.3;
const POSTER_OFF: f32 = 0.03;
/// Un mur sur `POSTER_ONE_IN` porte une affiche ; mur minimal (m).
const POSTER_ONE_IN: u64 = 9;
const POSTER_MIN_WALL: f32 = 5.0;
const POSTER_MIN_WALL_H: f32 = 3.4;
const POSTER_COUNT: usize = 6;

/// Une affiche posée : les quatre coins (`bas gauche, bas droite, haut droite, haut gauche`) vus de
/// la rue, la normale et l'affiche choisie.
#[derive(Debug, Clone, Copy)]
pub struct Poster {
    pub quad: [[f32; 3]; 4],
    pub normal: [f32; 3],
    pub ad: usize,
}

/// Pose des affiches sur les murs des bâtiments, loin des enseignes de commerce.
pub fn posters(map: &MapFile, placed: &[Placed]) -> Vec<Poster> {
    let mut out = Vec::new();
    for (bi, b) in map.buildings.iter().enumerate() {
        if b.wall_h < POSTER_MIN_WALL_H {
            continue;
        }
        let n_pts = b.outer.len();
        for ei in 0..n_pts {
            let (a, e) = (b.outer[ei], b.outer[(ei + 1) % n_pts]);
            let len = (e[0] - a[0]).hypot(e[1] - a[1]);
            if len < POSTER_MIN_WALL {
                continue;
            }
            let h = mix(super::facade::building_hash(&b.id) ^ (ei as u64).wrapping_mul(0x9E37));
            if !h.is_multiple_of(POSTER_ONE_IN) {
                continue;
            }
            let dir = [(e[0] - a[0]) / len, (e[1] - a[1]) / len];
            let n = [-dir[1], dir[0]];
            let s = len * (0.3 + 0.4 * unit(mix(h ^ 5)));
            // Pas devant une enseigne ou une vitrine du même mur.
            if placed
                .iter()
                .any(|p| p.edge == (bi, ei) && (p.along - s).abs() < p.width / 2.0 + POSTER_SIZE.0)
            {
                continue;
            }
            let at = |ds: f32, y: f32| {
                [
                    a[0] + dir[0] * (s + ds) + n[0] * POSTER_OFF,
                    y,
                    a[1] + dir[1] * (s + ds) + n[1] * POSTER_OFF,
                ]
            };
            let (hw, y0) = (POSTER_SIZE.0 / 2.0, POSTER_BOTTOM);
            out.push(Poster {
                quad: [
                    at(-hw, y0),
                    at(hw, y0),
                    at(hw, y0 + POSTER_SIZE.1),
                    at(-hw, y0 + POSTER_SIZE.1),
                ],
                normal: [n[0], 0.0, n[1]],
                ad: (mix(h ^ 9) % POSTER_COUNT as u64) as usize,
            });
        }
    }
    out
}

/// Meshes des affiches par chunk de route : UV dans l'atlas des affiches de P62.
pub fn poster_meshes(posters: &[Poster]) -> HashMap<(i32, i32), MeshData> {
    let mut out: HashMap<(i32, i32), MeshData> = HashMap::new();
    let white = [1.0; 4];
    for p in posters {
        let c = [
            (p.quad[0][0] + p.quad[2][0]) / 2.0,
            (p.quad[0][2] + p.quad[2][2]) / 2.0,
        ];
        let r = ad_uv_rect(p.ad);
        out.entry(road_chunk_of(c)).or_default().push_quad(
            p.quad,
            [[r[0], r[3]], [r[2], r[3]], [r[2], r[1]], [r[0], r[1]]],
            p.normal,
            white,
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::types::Road;

    fn road(points: Vec<[f32; 2]>, width: f32, class: &str) -> Road {
        Road {
            id: 7,
            nodes: Vec::new(),
            points,
            class: class.into(),
            name: None,
            oneway: false,
            width,
        }
    }

    fn map_with_roads(roads: Vec<Road>) -> MapFile {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let mut m: MapFile = serde_json::from_str(&text).expect("map lisible");
        m.roads = roads;
        m.buildings.clear();
        m
    }

    #[test]
    fn decals_follow_the_road_and_stay_on_it() {
        let m = map_with_roads(vec![road(
            vec![[0.0, 0.0], [400.0, 0.0]],
            8.0,
            "residential",
        )]);
        let d = place(&m);
        // Environ un décalque tous les 17 m sur 400 m.
        assert!((12..=40).contains(&d.len()), "{}", d.len());
        for x in &d {
            assert!(x.center[0] >= -0.01 && x.center[0] <= 400.01);
            assert!(
                x.center[1].abs() <= 4.0 + 1e-3,
                "sur la chaussée : {:?}",
                x.center
            );
            assert!((x.u[0].hypot(x.u[1]) - 1.0).abs() < 1e-3);
        }
        // Plusieurs types différents.
        let mut kinds: Vec<_> = d.iter().map(|x| x.kind as usize).collect();
        kinds.sort_unstable();
        kinds.dedup();
        assert!(kinds.len() >= 4, "{kinds:?}");
    }

    #[test]
    fn placement_is_deterministic_and_skips_footways_and_alleys() {
        let m = map_with_roads(vec![
            road(vec![[0.0, 0.0], [200.0, 0.0]], 7.0, "residential"),
            road(vec![[0.0, 50.0], [200.0, 50.0]], 7.0, "footway"),
            road(vec![[0.0, 90.0], [200.0, 90.0]], 2.5, "service"),
        ]);
        let a = place(&m);
        let b = place(&m);
        assert_eq!(a.len(), b.len());
        assert!(
            a.iter()
                .zip(&b)
                .all(|(x, y)| x.center == y.center && x.kind == y.kind)
        );
        assert!(
            a.iter().all(|d| d.center[1].abs() < 5.0),
            "rien sur le chemin ni l'allée"
        );
    }

    #[test]
    fn manholes_sit_in_the_lane_and_grates_at_the_curb() {
        let m = map_with_roads(vec![road(
            vec![[0.0, 0.0], [3000.0, 0.0]],
            8.0,
            "residential",
        )]);
        let d = place(&m);
        for x in &d {
            match x.kind {
                Kind::Manhole => assert!(x.center[1].abs() <= 2.0 + 1e-3),
                Kind::Grate => assert!((x.center[1].abs() - 3.6).abs() < 1e-3),
                _ => {}
            }
        }
        assert!(
            d.iter().any(|x| x.kind == Kind::Grate) && d.iter().any(|x| x.kind == Kind::Manhole)
        );
    }

    #[test]
    fn meshes_are_flat_quads_above_the_markings() {
        let m = map_with_roads(vec![road(
            vec![[0.0, 0.0], [100.0, 0.0]],
            8.0,
            "residential",
        )]);
        let d = place(&m);
        let meshes = meshes(&d);
        let quads: usize = meshes.values().map(|m| m.positions.len() / 4).sum();
        assert_eq!(quads, d.len());
        for mesh in meshes.values() {
            assert!(mesh.positions.iter().all(|p| p[1] > MARK_Y));
            assert!(
                mesh.uvs
                    .iter()
                    .all(|u| (0.0..=1.0).contains(&u[0]) && (0.0..=1.0).contains(&u[1]))
            );
        }
    }

    #[test]
    fn atlas_cells_are_drawn_and_leave_the_rest_clear() {
        let (data, levels) = atlas();
        assert_eq!(levels, 10);
        let alpha_in = |k: Kind| {
            let (cx, cy) = ((k as usize % COLS) * CELL, (k as usize / COLS) * CELL);
            let mut sum = 0u32;
            for y in cy..cy + CELL {
                for x in cx..cx + CELL {
                    sum += data[(y * ATLAS_SIZE + x) * 4 + 3] as u32;
                }
            }
            sum as f32 / (CELL * CELL) as f32
        };
        for k in [
            Kind::CrackA,
            Kind::CrackB,
            Kind::Patch,
            Kind::Oil,
            Kind::Manhole,
            Kind::Grate,
            Kind::Trench,
            Kind::OilB,
        ] {
            assert!(alpha_in(k) > 2.0, "{k:?} est vide");
        }
        // Une fissure est mince : bien plus transparente qu'une plaque.
        assert!(alpha_in(Kind::CrackA) < alpha_in(Kind::Manhole));
        // Les huit cellules sont à l'écart du bord de leur voisine : le coin reste transparent.
        assert_eq!(data[3], 0, "coin haut gauche de la cellule 0");
    }

    #[test]
    fn worn_mask_has_holes_but_mostly_paint_and_tiles() {
        let (data, levels) = worn_mask();
        assert_eq!(levels, 8);
        let holes = data[..128 * 128 * 4]
            .chunks(4)
            .filter(|p| p[3] == 0)
            .count();
        let share = holes as f32 / (128 * 128) as f32;
        assert!((0.05..0.45).contains(&share), "trous : {share}");
        // Raccord : le bord droit continue le bord gauche (bruit périodique).
        assert!((vnoise_tile(0.3, 0.3, 6, 31) - vnoise_tile(6.3, 6.3, 6, 31)).abs() < 1e-5);
    }

    #[test]
    fn posters_avoid_signs_and_face_outward() {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map");
        let m: MapFile = serde_json::from_str(&text).expect("map");
        let placed = super::super::shops::place(&m);
        let p = posters(&m, &placed);
        assert!(p.len() > 50, "{} affiches", p.len());
        for x in &p {
            assert!(x.ad < POSTER_COUNT);
            assert!((x.normal[0].hypot(x.normal[2]) - 1.0).abs() < 1e-3);
            assert!(x.quad[0][1] < x.quad[3][1]);
        }
        let meshes = poster_meshes(&p);
        assert_eq!(
            meshes
                .values()
                .map(|m| m.positions.len() / 4)
                .sum::<usize>(),
            p.len()
        );
    }
}
