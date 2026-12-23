//! Bateaux générés par le code : vedette à moteur hors-bord et bateau-mouche vitré. Nez vers
//! −Z, ligne de flottaison à `y = 0`. Sans système Bevy : des maillages et un test de taille.

use std::f32::consts::FRAC_PI_2;

use bevy::math::Vec3;

use crate::airfield::models::{Rgb, block, loft, part};
use crate::map::MeshData;
use crate::vehicle::body::mesh::{cylinder, torus};

const WHITE: Rgb = [0.78, 0.79, 0.80];
const CREAM: Rgb = [0.62, 0.57, 0.48];
const TEAK: Rgb = [0.24, 0.13, 0.06];
const NAVY: Rgb = [0.025, 0.04, 0.09];
const ANTIFOULING: Rgb = [0.20, 0.035, 0.03];
const CHARCOAL: Rgb = [0.05, 0.055, 0.06];
const GLASS: Rgb = [0.025, 0.04, 0.05];
const STEEL: Rgb = [0.42, 0.43, 0.45];
const BLACK: Rgb = [0.012, 0.012, 0.014];
const BENCH: Rgb = [0.06, 0.12, 0.30];
const FLAG: [Rgb; 3] = [[0.0, 0.08, 0.35], [0.8, 0.8, 0.8], [0.6, 0.03, 0.04]];

/// Une coque : couples `[z, demi-largeur, quille, pont]` de l'étrave au tableau. Œuvres vives
/// (sous `boot`) et œuvres mortes (au-dessus) en deux couleurs.
fn hull_shape(m: &mut MeshData, rows: &[[f32; 4]], boot: f32, bottom: Rgb, top: Rgb) {
    let chine = |w: f32| 0.86 * w;
    let below: Vec<Vec<Vec3>> = rows
        .iter()
        .map(|&[z, w, keel, _]| {
            let y = boot.max(keel + 0.02);
            vec![
                Vec3::new(0.0, keel, z),
                Vec3::new(chine(w), y, z),
                Vec3::new(-chine(w), y, z),
            ]
        })
        .collect();
    loft(m, &below, false, bottom);
    let above: Vec<Vec<Vec3>> = rows
        .iter()
        .map(|&[z, w, keel, deck]| {
            let y = boot.max(keel + 0.02);
            vec![
                Vec3::new(chine(w), y, z),
                Vec3::new(w, deck, z),
                Vec3::new(-w, deck, z),
                Vec3::new(-chine(w), y, z),
            ]
        })
        .collect();
    loft(m, &above, false, top);
}

/// Main courante en tubes : un poteau tous les `step` mètres le long de `pts`.
fn railing(m: &mut MeshData, pts: &[Vec3], high: f32, step: f32) {
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.distance(b);
        let mid = (a + b) / 2.0 + Vec3::Y * high;
        let yaw = (b.x - a.x).atan2(b.z - a.z);
        part(
            m,
            mid.to_array(),
            [FRAC_PI_2, yaw, 0.0],
            &cylinder(0.025, 0.025, len, 6),
            STEEL,
        );
        let n = (len / step).ceil().max(1.0) as usize;
        for k in 0..=n {
            let p = a.lerp(b, k as f32 / n as f32) + Vec3::Y * (high / 2.0);
            part(
                m,
                p.to_array(),
                [0.0; 3],
                &cylinder(0.02, 0.02, high, 5),
                STEEL,
            );
        }
    }
}

/// Vedette de 7,6 m : étrave relevée, pare-brise, deux sièges baquets, banquette, hors-bord.
pub fn speedboat() -> MeshData {
    let mut m = MeshData::default();
    let rows = [
        [-3.8, 0.04, 0.38, 0.84],
        [-3.35, 0.55, -0.02, 0.80],
        [-2.5, 0.94, -0.28, 0.76],
        [-1.3, 1.12, -0.38, 0.72],
        [0.5, 1.15, -0.40, 0.70],
        [2.6, 1.13, -0.40, 0.68],
        [3.65, 1.07, -0.38, 0.68],
    ];
    hull_shape(&mut m, &rows, 0.06, ANTIFOULING, WHITE);
    // Liston bleu le long du bordé.
    for side in [-1.0f32, 1.0] {
        for w in rows[1..].windows(2) {
            let (a, b) = (w[0], w[1]);
            let p = Vec3::new(
                side * (a[1] + b[1]) / 2.0 * 0.995,
                0.45,
                (a[0] + b[0]) / 2.0,
            );
            let yaw = side * ((b[1] - a[1]) / (b[0] - a[0])).atan();
            part(
                &mut m,
                p.to_array(),
                [0.0, yaw, 0.0],
                &crate::vehicle::body::mesh::cuboid(0.03, 0.12, (b[0] - a[0]).abs() + 0.05),
                NAVY,
            );
        }
    }
    // Cockpit : plancher en teck, hiloire, console, pare-brise.
    block(&mut m, [0.0, 0.705, 1.2], [1.95, 0.02, 4.6], TEAK);
    block(&mut m, [0.0, 0.70, -2.0], [1.6, 0.04, 1.9], WHITE);
    for side in [-1.0f32, 1.0] {
        block(&mut m, [side * 1.06, 0.86, 1.0], [0.1, 0.3, 5.2], WHITE);
    }
    block(&mut m, [0.42, 0.98, -0.55], [0.75, 0.56, 0.55], WHITE);
    block(&mut m, [-0.42, 0.98, -0.55], [0.75, 0.56, 0.55], WHITE);
    part(
        &mut m,
        [0.0, 1.38, -0.78],
        [-0.75, 0.0, 0.0],
        &crate::vehicle::body::mesh::cuboid(2.0, 0.5, 0.03),
        GLASS,
    );
    block(&mut m, [0.0, 1.15, -0.86], [2.0, 0.04, 0.05], STEEL);
    part(
        &mut m,
        [0.42, 1.36, -0.32],
        [-0.6, 0.0, 0.0],
        &torus(0.17, 0.02, 16, 6),
        BLACK,
    );
    // Sièges baquets, banquette arrière, bain de soleil.
    for x in [-0.42f32, 0.42] {
        block(&mut m, [x, 0.92, 0.35], [0.55, 0.42, 0.6], CREAM);
        block(&mut m, [x, 1.32, 0.66], [0.55, 0.55, 0.12], CREAM);
    }
    block(&mut m, [0.0, 0.92, 2.55], [2.0, 0.42, 0.7], CREAM);
    block(&mut m, [0.0, 1.3, 2.92], [2.0, 0.42, 0.14], CREAM);
    block(&mut m, [0.0, 0.84, 3.35], [1.9, 0.22, 0.55], CREAM);
    // Hors-bord : capot, embase, hélice.
    block(&mut m, [0.0, 1.05, 3.92], [0.52, 0.62, 0.62], BLACK);
    block(&mut m, [0.0, 0.25, 3.95], [0.16, 1.1, 0.32], CHARCOAL);
    part(
        &mut m,
        [0.0, -0.28, 4.08],
        [FRAC_PI_2, 0.0, 0.0],
        &cylinder(0.17, 0.17, 0.06, 10),
        STEEL,
    );
    // Balcon d'étrave et feux.
    let bow: Vec<Vec3> = [
        (-0.85, -2.0),
        (-0.45, -3.2),
        (0.0, -3.6),
        (0.45, -3.2),
        (0.85, -2.0),
    ]
    .iter()
    .map(|&(x, z)| Vec3::new(x, 0.8, z))
    .collect();
    railing(&mut m, &bow, 0.32, 0.8);
    block(
        &mut m,
        [0.0, 1.62, -0.85],
        [0.06, 0.12, 0.06],
        [0.9, 0.9, 0.85],
    );
    m
}

/// Bateau-mouche de 36 m : coque sombre, grand salon vitré, timonerie à l'avant, pont
/// supérieur découvert à l'arrière avec ses bancs.
pub fn river_cruiser() -> MeshData {
    let mut m = MeshData::default();
    let rows = [
        [-18.0, 0.35, 0.4, 1.3],
        [-16.6, 2.2, -0.5, 1.22],
        [-14.2, 3.2, -0.85, 1.15],
        [-10.0, 3.5, -1.0, 1.1],
        [10.0, 3.5, -1.0, 1.1],
        [15.0, 3.42, -0.9, 1.1],
        [17.2, 2.95, -0.7, 1.14],
        [18.0, 2.1, -0.45, 1.18],
    ];
    hull_shape(&mut m, &rows, 0.12, CHARCOAL, NAVY);
    // Liseré blanc et bourrelet de défense.
    for side in [-1.0f32, 1.0] {
        block(&mut m, [side * 3.52, 0.85, 0.0], [0.05, 0.1, 20.5], WHITE);
        block(&mut m, [side * 3.56, 0.4, 0.0], [0.14, 0.22, 21.0], BLACK);
    }
    // Pont : plancher clair.
    block(
        &mut m,
        [0.0, 1.12, 0.0],
        [6.7, 0.04, 30.0],
        [0.30, 0.29, 0.27],
    );
    // Salon vitré : soubassement blanc, vitres sombres, montants, toit.
    let (z0, z1, wide) = (-12.0f32, 13.0f32, 3.12f32);
    let (sill, top) = (1.6f32, 2.86f32);
    block(
        &mut m,
        [0.0, (1.12 + sill) / 2.0, (z0 + z1) / 2.0],
        [wide * 2.0, sill - 1.12, z1 - z0],
        WHITE,
    );
    block(
        &mut m,
        [0.0, (sill + top) / 2.0, (z0 + z1) / 2.0],
        [wide * 2.0 - 0.04, top - sill, z1 - z0 - 0.04],
        GLASS,
    );
    let mut z = z0;
    while z <= z1 + 0.01 {
        for side in [-1.0f32, 1.0] {
            block(
                &mut m,
                [side * wide, (sill + top) / 2.0, z],
                [0.06, top - sill, 0.09],
                WHITE,
            );
        }
        z += 1.25;
    }
    block(
        &mut m,
        [0.0, top + 0.06, (z0 + z1) / 2.0],
        [wide * 2.0 + 0.3, 0.12, z1 - z0 + 0.3],
        WHITE,
    );
    // Lumières du salon (bandeau chaud sous le toit).
    block(
        &mut m,
        [0.0, top - 0.06, (z0 + z1) / 2.0],
        [wide * 2.0 - 0.1, 0.04, z1 - z0 - 0.2],
        [0.9, 0.7, 0.4],
    );
    // Timonerie à l'avant du salon.
    let (t0, t1) = (-15.6f32, -12.0f32);
    block(
        &mut m,
        [0.0, 1.45, (t0 + t1) / 2.0],
        [3.0, 0.66, t1 - t0],
        WHITE,
    );
    block(
        &mut m,
        [0.0, 2.35, (t0 + t1) / 2.0],
        [2.96, 1.14, t1 - t0 - 0.04],
        GLASS,
    );
    block(
        &mut m,
        [0.0, 3.0, (t0 + t1) / 2.0 + 0.1],
        [3.3, 0.14, t1 - t0 + 0.4],
        WHITE,
    );
    part(
        &mut m,
        [0.0, 2.0, -15.0],
        [-0.9, 0.0, 0.0],
        &torus(0.28, 0.03, 18, 6),
        TEAK,
    );
    // Pont supérieur : bancs bleus et garde-corps.
    for k in 0..6 {
        let z = 2.0 + 1.75 * k as f32;
        for x in [-1.7f32, 1.7] {
            block(&mut m, [x, top + 0.32, z], [2.4, 0.42, 0.5], BENCH);
        }
    }
    let deck_rail = [
        Vec3::new(-wide, top + 0.12, 0.5),
        Vec3::new(-wide, top + 0.12, z1 + 0.1),
        Vec3::new(wide, top + 0.12, z1 + 0.1),
        Vec3::new(wide, top + 0.12, 0.5),
        Vec3::new(-wide, top + 0.12, 0.5),
    ];
    railing(&mut m, &deck_rail, 0.4, 1.5);
    // Plage avant : bittes d'amarrage et garde-corps.
    let bow: Vec<Vec3> = [
        (-3.1, -14.4),
        (-2.2, -16.4),
        (0.0, -17.7),
        (2.2, -16.4),
        (3.1, -14.4),
    ]
    .iter()
    .map(|&(x, z)| Vec3::new(x, 1.14, z))
    .collect();
    railing(&mut m, &bow, 0.9, 1.4);
    for x in [-1.2f32, 1.2] {
        part(
            &mut m,
            [x, 1.3, -16.0],
            [0.0; 3],
            &cylinder(0.12, 0.12, 0.32, 8),
            BLACK,
        );
    }
    // Plage arrière, garde-corps et pavillon.
    let stern: Vec<Vec3> = [
        (-3.3, 13.4),
        (-2.9, 16.6),
        (0.0, 17.8),
        (2.9, 16.6),
        (3.3, 13.4),
    ]
    .iter()
    .map(|&(x, z)| Vec3::new(x, 1.14, z))
    .collect();
    railing(&mut m, &stern, 0.9, 1.4);
    part(
        &mut m,
        [0.0, 2.1, 17.3],
        [0.0; 3],
        &cylinder(0.03, 0.03, 1.9, 6),
        STEEL,
    );
    for (k, c) in FLAG.iter().enumerate() {
        block(
            &mut m,
            [0.0, 2.75, 17.42 + 0.22 * k as f32],
            [0.02, 0.45, 0.22],
            *c,
        );
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airfield::models::extent;
    use crate::boat::hull::hull;
    use mapgen::city::BoatKind;

    #[test]
    fn boats_match_their_hull_and_stay_under_their_air_draft() {
        for (kind, mesh) in [
            (BoatKind::Speedboat, speedboat()),
            (BoatKind::RiverCruiser, river_cruiser()),
        ] {
            let h = hull(kind);
            let lo = mesh
                .positions
                .iter()
                .fold(Vec3::splat(f32::MAX), |a, p| a.min(Vec3::from(*p)));
            let hi = mesh
                .positions
                .iter()
                .fold(Vec3::splat(f32::MIN), |a, p| a.max(Vec3::from(*p)));
            // La coque tient dans son rectangle (à 0,4 m près : moteur et défenses débordent).
            assert!(
                hi.x <= h.half.x + 0.15 && lo.x >= -h.half.x - 0.15,
                "{kind:?} {lo} {hi}"
            );
            assert!(
                lo.z >= -h.half.y - 0.05 && hi.z <= h.half.y + 0.45,
                "{kind:?} {lo} {hi}"
            );
            assert!(hi.y <= h.air_draft + 0.05, "{kind:?} tirant d'air {}", hi.y);
            assert!(lo.y < -0.3, "{kind:?} la coque plonge dans l'eau");
            assert_eq!(mesh.colors.len(), mesh.positions.len());
            let (size, _) = extent(&mesh);
            assert!(size.z > h.half.y * 1.9, "{kind:?} {size}");
        }
    }
}
