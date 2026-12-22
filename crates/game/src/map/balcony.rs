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
const SIZE: usize = 128;
const BARS: usize = 12;
/// Lignes de la texture (de haut en bas) : lisse haute, barreaux, lisse basse, puis une bande
/// pleine qui sert à la dalle.
const TOP_RAIL: std::ops::Range<usize> = 0..6;
const BOTTOM_RAIL: std::ops::Range<usize> = 96..102;
const SOLID_V: f32 = 0.94;
/// v de la lisse basse : le garde-corps s'arrête là.
pub const RAIL_V: f32 = 102.0 / SIZE as f32;
/// Part de la texture que couvre un côté (0,65 m sur 2 m de façade, barreaux de même pas).
const SIDE_U: f32 = DEPTH / WIDTH;

/// Texture du fer forgé : RGBA, niveaux de mipmap à la suite. Alpha 0 entre les barreaux.
pub fn atlas() -> (Vec<u8>, u32) {
    let mut level = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let bar = (x as f32 / SIZE as f32 * BARS as f32).fract() < 0.3;
            let rail = TOP_RAIL.contains(&y) || BOTTOM_RAIL.contains(&y);
            let solid = y >= 112;
            let opaque = solid || rail || (bar && y < BOTTOM_RAIL.start);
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
        assert_eq!(levels, 8); // 128 → 1
        let alpha = |x: usize, y: usize| data[(y * SIZE + x) * 4 + 3];
        assert_eq!(alpha(64, 3), 255, "lisse haute");
        assert_eq!(alpha(1, 50), 255, "barreau");
        assert_eq!(alpha(7, 50), 0, "vide entre deux barreaux");
        assert_eq!(alpha(64, 120), 255, "bande pleine de la dalle");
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
