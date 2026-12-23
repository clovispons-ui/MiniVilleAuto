//! Balcons en fer forgé (P65), posés à l'étage devant les fenêtres.
//!
//! Un balcon = une dalle (dessus, dessous, tranches) et un garde-corps sur trois côtés. Le
//! garde-corps est un simple quad dont les barreaux viennent d'une texture à transparence
//! (`AlphaMode::Mask`) : pas de géométrie par barreau, et l'ombre suit les barreaux. Tout est
//! fusionné par chunk, comme les murs.

use super::facade::mip_chain;
use super::geometry::MeshData;

/// Largeur d'un balcon (m, le long du mur) et saillie (m).
pub const WIDTH: f32 = 2.0;
pub const DEPTH: f32 = 0.65;
/// Dessus de la dalle (m) : le plancher de l'étage est à 3 m, la dalle le dépasse un peu.
pub const SLAB_TOP: f32 = 3.08;
const SLAB_THICK: f32 = 0.12;
/// Hauteur du garde-corps au-dessus de la dalle (m).
pub const RAIL_H: f32 = 0.95;
/// Un balcon n'est posé que sur un mur au moins aussi haut (m) : deux étages et la corniche.
pub const MIN_WALL_H: f32 = 6.6;

/// Côté de la texture (pixels) et nombre de barreaux sur la largeur d'un balcon.
pub const SIZE: usize = 256;
const BARS: usize = 12;
/// Part d'un pas de barreau occupée par le fer.
const BAR_SHARE: f32 = 0.22;
/// Lignes de la texture (de haut en bas) : lisse haute, frise de petits anneaux, lisse, barreaux
/// et grands anneaux, lisse, barreaux, lisse basse, puis une bande pleine qui sert à la dalle.
const TOP_RAIL: std::ops::Range<usize> = 0..12;
const RAILS: [std::ops::Range<usize>; 2] = [42..47, 152..157];
const BOTTOM_RAIL: std::ops::Range<usize> = 192..204;
const SOLID_START: usize = 224;
const SOLID_V: f32 = 0.94;
/// Anneaux du fer forgé, entre deux barreaux : ligne du centre et demi-hauteur (px),
/// pour la frise du haut et pour la rangée du milieu. Rayon horizontal : calé sur le vide entre
/// deux barreaux.
const SMALL_RINGS: (f32, f32) = (27.0, 11.0);
const BIG_RINGS: (f32, f32) = (99.5, 15.5);
const RING_THICK: f32 = 2.6;
/// v de la lisse basse : le garde-corps s'arrête là.
pub const RAIL_V: f32 = BOTTOM_RAIL.end as f32 / SIZE as f32;
/// Part de la texture que couvre un côté (0,65 m sur 2 m de façade, barreaux de même pas).
const SIDE_U: f32 = DEPTH / WIDTH;

/// Texture du fer forgé : RGBA, niveaux de mipmap à la suite. Alpha 0 entre les barreaux.
pub fn atlas() -> (Vec<u8>, u32) {
    let mut level = Vec::with_capacity(SIZE * SIZE * 4);
    let pitch = SIZE as f32 / BARS as f32;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let t = (x as f32 + 0.5) / pitch;
            let bar = t.fract() < BAR_SHARE;
            let rail = TOP_RAIL.contains(&y)
                || BOTTOM_RAIL.contains(&y)
                || RAILS.iter().any(|r| r.contains(&y));
            // Anneau centré dans le vide entre deux barreaux (ellipse en pixels : la texture est
            // étirée en hauteur sur le mur, l'anneau y redevient rond).
            let gap = (t.fract() - (1.0 + BAR_SHARE) / 2.0) * pitch;
            let rx = (1.0 - BAR_SHARE) * pitch / 2.0;
            let ring = [SMALL_RINGS, BIG_RINGS].iter().any(|&(cy, ry)| {
                let r = (gap / rx).hypot((y as f32 + 0.5 - cy) / ry);
                (r - 1.0).abs() * rx.min(ry) < RING_THICK / 2.0
            });
            // Les grands anneaux remplacent les barreaux entre les deux lisses du milieu.
            let solid = y >= SOLID_START;
            let opaque = solid || rail || ring || (bar && y < BOTTOM_RAIL.start);
            level.extend([22, 22, 24, if opaque { 255 } else { 0 }]);
        }
    }
    mip_chain(level, SIZE)
}

/// Ajoute un balcon de centre `s` (m le long du mur) sur le mur qui part de `a` dans la
/// direction `dir`, face sortante `n`. `y` : hauteur du dessus de la dalle.
pub fn add_balcony(d: &mut MeshData, a: [f32; 2], dir: [f32; 2], n: [f32; 2], s: f32, y: f32) {
    let at = |s: f32, o: f32, y: f32| {
        [
            a[0] + dir[0] * s + n[0] * o,
            y,
            a[1] + dir[1] * s + n[1] * o,
        ]
    };
    let (s0, s1) = (s - WIDTH / 2.0, s + WIDTH / 2.0);
    let (top, bottom) = (y, y - SLAB_THICK);
    let white = [1.0; 4];
    let out = [n[0], 0.0, n[1]];
    let along = [dir[0], 0.0, dir[1]];
    let back = [-dir[0], 0.0, -dir[1]];
    let solid = [[0.5, SOLID_V]; 4];

    d.push_quad(
        [
            at(s0, 0.0, top),
            at(s1, 0.0, top),
            at(s1, DEPTH, top),
            at(s0, DEPTH, top),
        ],
        solid,
        [0.0, 1.0, 0.0],
        white,
    );
    d.push_quad(
        [
            at(s0, 0.0, bottom),
            at(s1, 0.0, bottom),
            at(s1, DEPTH, bottom),
            at(s0, DEPTH, bottom),
        ],
        solid,
        [0.0, -1.0, 0.0],
        white,
    );
    d.push_quad(
        [
            at(s0, DEPTH, bottom),
            at(s1, DEPTH, bottom),
            at(s1, DEPTH, top),
            at(s0, DEPTH, top),
        ],
        solid,
        out,
        white,
    );
    for (edge, normal) in [(s0, back), (s1, along)] {
        d.push_quad(
            [
                at(edge, 0.0, bottom),
                at(edge, DEPTH, bottom),
                at(edge, DEPTH, top),
                at(edge, 0.0, top),
            ],
            solid,
            normal,
            white,
        );
    }

    // Garde-corps : face avant, puis les deux côtés. Les quads sont vus des deux faces.
    let (rail_y, inset) = (top + RAIL_H, 0.03);
    let front = DEPTH - inset;
    d.push_quad(
        [
            at(s0, front, top),
            at(s1, front, top),
            at(s1, front, rail_y),
            at(s0, front, rail_y),
        ],
        [[0.0, RAIL_V], [1.0, RAIL_V], [1.0, 0.0], [0.0, 0.0]],
        out,
        white,
    );
    for (edge, normal) in [(s0 + inset, back), (s1 - inset, along)] {
        d.push_quad(
            [
                at(edge, 0.0, top),
                at(edge, front, top),
                at(edge, front, rail_y),
                at(edge, 0.0, rail_y),
            ],
            [[0.0, RAIL_V], [SIDE_U, RAIL_V], [SIDE_U, 0.0], [0.0, 0.0]],
            normal,
            white,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_has_open_gaps_and_solid_strip() {
        let (data, levels) = atlas();
        assert_eq!(levels, 9); // 256 → 1
        let alpha = |x: usize, y: usize| data[(y * SIZE + x) * 4 + 3];
        assert_eq!(alpha(64, 3), 255, "lisse haute");
        assert_eq!(alpha(1, 170), 255, "barreau");
        assert_eq!(alpha(13, 170), 0, "vide entre deux barreaux");
        assert_eq!(alpha(13, BIG_RINGS.0 as usize), 0, "centre d'un anneau");
        let top = (BIG_RINGS.0 - BIG_RINGS.1) as usize;
        assert_eq!(alpha(13, top), 255, "haut d'un anneau");
        assert_eq!(alpha(64, 240), 255, "bande pleine de la dalle");
        let v = (SOLID_V * SIZE as f32) as usize;
        assert_eq!(
            alpha(64, v),
            255,
            "le v de la dalle tombe sur la bande pleine"
        );
    }

    #[test]
    fn balcony_sticks_out_on_the_outer_side_only() {
        // Mur le long de +x, face sortante vers +z (n = [-dz, dx] avec dir = [1, 0] → [0, 1]).
        let mut d = MeshData::default();
        add_balcony(&mut d, [0.0, 0.0], [1.0, 0.0], [0.0, 1.0], 4.0, 3.08);
        assert_eq!(
            d.positions.len(),
            8 * 4,
            "5 quads de dalle + 3 de garde-corps"
        );
        let zs = d.positions.iter().map(|p| p[2]);
        assert!(zs.clone().all(|z| (0.0..=DEPTH + 1e-5).contains(&z)));
        assert!(zs.fold(0.0f32, f32::max) > DEPTH - 0.05);
        let xs: Vec<f32> = d.positions.iter().map(|p| p[0]).collect();
        let (lo, hi) = xs
            .iter()
            .fold((9e9f32, -9e9f32), |(a, b), &x| (a.min(x), b.max(x)));
        assert!((lo - 3.0).abs() < 1e-5 && (hi - 5.0).abs() < 1e-5);
        assert!(d.positions.iter().all(|p| p[1] >= 3.08 - SLAB_THICK - 1e-5));
    }
}
