//! La coque des avions de ligne, percée à la porte avant droite, et le panneau de cette porte.
//! Sans Bevy : des maillages dans le repère de l'avion (nez vers -Z, sol à 0).

use std::f32::consts::TAU;

use bevy::math::Vec3;

use super::models::{Rgb, block};
use crate::map::MeshData;

const WHITE: Rgb = [0.78, 0.79, 0.80];
const STEEL: Rgb = [0.32, 0.34, 0.36];
const GLASS: Rgb = [0.03, 0.055, 0.075];

/// Points du tour du fuselage.
const SEG: usize = 28;
/// Bords de l'ouverture : le long de l'avion (z), et en pas du tour (0 : le flanc droit).
const DOOR_Z: [f32; 2] = [-14.1, -13.1];
const DOOR_K: [i32; 2] = [-2, 3];
/// Sections elliptiques : z, hauteur du centre, demi-largeur, demi-hauteur.
const ROWS: [[f32; 4]; 11] = [
    [-18.4, 3.55, 0.12, 0.12],
    [-18.0, 3.65, 0.75, 0.7],
    [-17.0, 3.82, 1.3, 1.25],
    [-15.4, 4.0, 1.78, 1.78],
    [DOOR_Z[0], 4.09, 1.97, 1.97],
    [DOOR_Z[1], 4.1, 1.98, 1.98],
    [6.0, 4.1, 1.98, 1.98],
    [11.0, 4.5, 1.6, 1.6],
    [16.0, 5.05, 0.85, 0.95],
    [18.3, 5.32, 0.32, 0.4],
    [18.6, 5.35, 0.1, 0.12],
];

fn point(row: usize, k: i32, out: f32) -> Vec3 {
    let [z, y, rx, ry] = ROWS[row];
    let a = TAU * k as f32 / SEG as f32;
    Vec3::new((rx + out) * a.cos(), y + (ry + out) * a.sin(), z)
}

fn normal(row: usize, k: i32) -> Vec3 {
    let (a, b) = (row.saturating_sub(1), (row + 1).min(ROWS.len() - 1));
    let along = point(b, k, 0.0) - point(a, k, 0.0);
    let around = point(row, k + 1, 0.0) - point(row, k - 1, 0.0);
    let n = around.cross(along).normalize_or(Vec3::Y);
    let [z, y, ..] = ROWS[row];
    if n.dot(point(row, k, 0.0) - Vec3::new(0.0, y, z)) < 0.0 {
        -n
    } else {
        n
    }
}

/// Un quart de peau entre les sections `row` et `row + 1`, décollé de `out` m.
fn patch(m: &mut MeshData, row: usize, k: i32, out: f32) {
    let ids = [(row, k), (row, k + 1), (row + 1, k + 1), (row + 1, k)];
    let p = ids.map(|(r, k)| point(r, k, out));
    let n = ids.map(|(r, k)| normal(r, k));
    let face = n.iter().sum::<Vec3>().normalize_or(Vec3::Y).to_array();
    for t in [[0, 1, 2], [0, 2, 3]] {
        let from = m.normals.len();
        m.push_triangle(t.map(|j: usize| p[j].to_array()), face);
        // `push_triangle` a pu échanger deux sommets : on retrouve chacun par sa place.
        for s in from..from + 3 {
            let at = Vec3::from(m.positions[s]);
            if let Some(j) = (0..4).find(|&j| p[j] == at) {
                m.normals[s] = n[j].to_array();
            }
        }
    }
}

fn paint(m: &mut MeshData, c: Rgb) {
    m.colors.resize(m.positions.len(), [c[0], c[1], c[2], 1.0]);
}

fn in_door(row: usize, k: i32) -> bool {
    let k = if k > SEG as i32 / 2 {
        k - SEG as i32
    } else {
        k
    };
    ROWS[row][0] == DOOR_Z[0] && (DOOR_K[0]..DOOR_K[1]).contains(&k)
}

/// Le fuselage, avec un trou à la place de la porte avant droite et son encadrement.
pub fn skin(m: &mut MeshData) {
    for row in 0..ROWS.len() - 1 {
        for k in 0..SEG as i32 {
            if !in_door(row, k) {
                patch(m, row, k, 0.0);
            }
        }
    }
    for (row, out) in [(0, Vec3::NEG_Z), (ROWS.len() - 1, Vec3::Z)] {
        let [z, y, ..] = ROWS[row];
        for k in 0..SEG as i32 {
            let tip = [0.0, y, z];
            let rim = [point(row, k, 0.0), point(row, k + 1, 0.0)].map(|p| p.to_array());
            m.push_triangle([tip, rim[0], rim[1]], out.to_array());
        }
    }
    paint(m, WHITE);
    // Encadrement : montants, seuil et linteau, dans l'épaisseur entre coque et habillage.
    let [z0, z1] = DOOR_Z;
    let mid = (z0 + z1) / 2.0;
    for z in [z0 - 0.02, z1 + 0.02] {
        block(m, [1.80, 3.32, z], [0.36, 1.35, 0.07], STEEL);
        block(m, [1.70, 4.60, z], [0.30, 0.78, 0.07], STEEL);
    }
    block(m, [1.82, 3.24, mid], [0.40, 0.15, z1 - z0], STEEL);
    block(m, [1.62, 5.32, mid], [0.30, 0.08, z1 - z0], STEEL);
}

/// La porte fermée : la peau qui manque, son joint et son hublot.
pub fn hatch() -> MeshData {
    let mut m = MeshData::default();
    let row = ROWS
        .iter()
        .position(|r| r[0] == DOOR_Z[0])
        .unwrap_or_default();
    for k in DOOR_K[0]..DOOR_K[1] {
        patch(&mut m, row, k, 0.015);
    }
    paint(&mut m, WHITE);
    let mid = (DOOR_Z[0] + DOOR_Z[1]) / 2.0;
    block(&mut m, [1.985, 4.0, mid], [0.03, 0.10, 0.34], STEEL);
    block(&mut m, [1.93, 4.62, mid], [0.05, 0.30, 0.22], GLASS);
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covers(m: &MeshData, y: f32, z: f32) -> bool {
        // Un rayon vers +X depuis l'axe rencontre-t-il la peau du flanc droit ?
        m.indices.chunks(3).any(|t| {
            let p = t
                .iter()
                .map(|&i| Vec3::from(m.positions[i as usize]))
                .collect::<Vec<_>>();
            if p.iter().any(|p| p.x < 0.5) {
                return false;
            }
            let side = |a: Vec3, b: Vec3| (b.y - a.y) * (z - a.z) - (b.z - a.z) * (y - a.y);
            let s = [side(p[0], p[1]), side(p[1], p[2]), side(p[2], p[0])];
            s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0)
        })
    }

    #[test]
    fn the_door_is_a_hole_and_the_hatch_fills_it() {
        let mut m = MeshData::default();
        skin(&mut m);
        let panel = hatch();
        for (y, z) in [(3.6, -13.6), (4.5, -13.9), (5.1, -13.3)] {
            assert!(!covers(&m, y, z), "peau devant la porte en {y}, {z}");
            assert!(covers(&panel, y, z), "trou dans la porte en {y}, {z}");
        }
        for (y, z) in [(3.6, -10.0), (4.5, -14.6), (4.5, 3.0)] {
            assert!(covers(&m, y, z), "trou dans la coque en {y}, {z}");
        }
        assert_eq!(m.colors.len(), m.positions.len());
        assert_eq!(panel.colors.len(), panel.positions.len());
    }
}
