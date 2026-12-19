//! Roues (P59) : pneu à flanc bombé, jante à 5, 6 ou 10 branches (ou roue en tôle), disque et
//! étrier de frein. Fonctions pures. Port de `buildWheel` de `src/vehicles/details.js` (dépôt
//! `pattssun/GTA-Times-Square`, MIT, voir `assets/CREDITS.md`).
//!
//! Repère d'une roue : l'axe est X, la face extérieure est vers +X, le centre est l'origine. Pour
//! une roue du côté droit (x < 0), on la retourne d'un demi-tour autour de Y (`WheelMount::flip`).

use bevy::math::{Mat4, Vec3};

use super::mesh::{append, cuboid, cylinder, lathe_x, torus, xf};
use super::spec::BodySpec;
use crate::map::MeshData;

/// Les trois pièces d'une roue, chacune avec son matériau.
#[derive(Debug, Default)]
pub struct WheelMesh {
    pub tyre: MeshData,
    pub rim: MeshData,
    pub brake: MeshData,
}

/// Où poser une roue sur la voiture.
#[derive(Clone, Copy, Debug)]
pub struct WheelMount {
    pub pos: Vec3,
    /// Roue du côté droit : à tourner d'un demi-tour autour de Y.
    pub flip: bool,
}

/// Les quatre roues : avant gauche, avant droit, arrière gauche, arrière droit.
pub fn wheel_mounts(s: &BodySpec) -> [WheelMount; 4] {
    let (zf, zr) = s.axles();
    let x = s.width / 2.0 - s.tyre_width / 2.0 - 0.04;
    let y = s.wheel_radius + 0.005;
    [
        WheelMount {
            pos: Vec3::new(x, y, zf),
            flip: false,
        },
        WheelMount {
            pos: Vec3::new(-x, y, zf),
            flip: true,
        },
        WheelMount {
            pos: Vec3::new(x, y, zr),
            flip: false,
        },
        WheelMount {
            pos: Vec3::new(-x, y, zr),
            flip: true,
        },
    ]
}

pub fn build_wheel(s: &BodySpec, lvl: usize) -> WheelMesh {
    let lvl = lvl.min(2);
    let r = s.wheel_radius;
    let h = s.tyre_width / 2.0;
    let alloy = s.spokes != 0;
    let rr = r * if alloy { 0.66 } else { 0.6 };
    let sw = r - rr;
    let seg = [10, 24, 48][lvl];
    let mut w = WheelMesh::default();

    // pneu : talon, flanc bombé, épaule, bande de roulement, et retour
    let mut prof: Vec<(f32, f32)> = Vec::new();
    if lvl == 0 {
        prof.extend([
            (rr, -h + 0.01),
            (r - 0.02, -h),
            (r, -(h - 0.03)),
            (r, h - 0.03),
            (r - 0.02, h),
            (rr, h - 0.01),
        ]);
    } else {
        let side = |sg: f32| -> Vec<(f32, f32)> {
            vec![
                (rr - 0.004, sg * (h - 0.022)),
                (rr + 0.012, sg * (h - 0.004)),
                (rr + sw * 0.2, sg * (h + 0.001)),
                (rr + sw * 0.38, sg * (h + 0.004)),
                (rr + sw * 0.62, sg * (h + 0.005)),
                (r - 0.022, sg * (h - 0.003)),
                (r - 0.006, sg * (h - 0.018)),
            ]
        };
        prof.extend(side(-1.0));
        prof.extend([(r, -(h - 0.03)), (r, h - 0.03)]);
        let mut back = side(1.0);
        back.reverse();
        prof.extend(back);
    }
    w.tyre = lathe_x(&prof, seg);
    // fond noir pour qu'on ne voie pas à travers, derrière la jante
    append(
        &mut w.tyre,
        &cylinder(rr - 0.02, rr - 0.02, 0.012, [8, 14, 24][lvl]),
        xf(
            [-0.02, 0.0, 0.0],
            [0.0, 0.0, -std::f32::consts::FRAC_PI_2],
            [1.0; 3],
        ),
        None,
    );

    // jante : fût, lèvre, et disque ou branches
    let face = h - 0.035;
    let to_x = xf([0.0; 3], [0.0, 0.0, -std::f32::consts::FRAC_PI_2], [1.0; 3]);
    let barrel = [
        (rr - 0.004, -h + 0.02),
        (rr - 0.03, -h + 0.03),
        (rr - 0.02, face - 0.01),
        (rr - 0.012, h - 0.03),
        (rr + 0.002, h - 0.012),
        (rr - 0.004, h - 0.02),
    ];
    w.rim = lathe_x(&barrel, seg);
    append(
        &mut w.rim,
        &torus(rr - 0.003, 0.0065, [8, 20, 40][lvl], 6),
        xf(
            [h - 0.017, 0.0, 0.0],
            [0.0, std::f32::consts::FRAC_PI_2, 0.0],
            [1.0; 3],
        ),
        None,
    );
    if alloy {
        let n = s.spokes as usize;
        let twin = n >= 10;
        for k in 0..n {
            let ang = k as f32 / n as f32 * std::f32::consts::TAU
                + if twin {
                    if k % 2 == 1 { 0.1 } else { -0.1 }
                } else {
                    0.0
                };
            let len = rr - 0.045;
            let spoke = cuboid(0.022, len, if twin { 0.026 } else { 0.05 });
            let m = Mat4::from_rotation_x(ang)
                * Mat4::from_translation(Vec3::new(face - 0.012, 0.035 + len / 2.0, 0.0));
            append(&mut w.rim, &spoke, m, None);
        }
        let hub = cylinder(0.062, 0.07, 0.03, [6, 10, 20][lvl]);
        append(
            &mut w.rim,
            &hub,
            xf(
                [face - 0.002, 0.0, 0.0],
                [0.0, 0.0, -std::f32::consts::FRAC_PI_2],
                [1.0; 3],
            ),
            None,
        );
    } else {
        // roue en tôle : un disque embouti avec un capuchon central
        let dish = [
            (rr - 0.02, face - 0.018),
            (rr * 0.8, face - 0.012),
            (rr * 0.55, face - 0.03),
            (0.085, face - 0.005),
            (0.07, face + 0.02),
            (0.001, face + 0.02),
        ];
        w.rim = {
            let mut m = w.rim;
            append(
                &mut m,
                &lathe_x(&dish, [8, 16, 32][lvl]),
                Mat4::IDENTITY,
                None,
            );
            m
        };
        let cap = cylinder(0.052, 0.06, 0.02, 16);
        append(
            &mut w.rim,
            &cap,
            xf(
                [face + 0.03, 0.0, 0.0],
                [0.0, 0.0, -std::f32::consts::FRAC_PI_2],
                [1.0; 3],
            ),
            None,
        );
    }
    let _ = to_x;
    // frein : disque derrière la jante, étrier au sommet
    if lvl >= 1 {
        let disc = cylinder(rr * 0.8, rr * 0.8, 0.024, [14, 28][lvl - 1]);
        append(
            &mut w.brake,
            &disc,
            xf(
                [face - 0.075, 0.0, 0.0],
                [0.0, 0.0, -std::f32::consts::FRAC_PI_2],
                [1.0; 3],
            ),
            None,
        );
        let caliper = cuboid(0.05, 0.1, 0.16);
        append(
            &mut w.brake,
            &caliper,
            Mat4::from_translation(Vec3::new(face - 0.075, rr * 0.62, 0.0)),
            None,
        );
    }
    w
}
