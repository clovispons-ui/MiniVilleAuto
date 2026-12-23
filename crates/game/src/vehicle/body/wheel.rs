//! Roues (P59) : pneu à flanc bombé, jante à 5, 6 ou 10 branches (ou roue en tôle), disque et
//! étrier de frein. Fonctions pures. D'après `buildWheel` de `src/vehicles/details.js` (dépôt
//! `pattssun/GTA-Times-Square`, MIT, voir `assets/CREDITS.md`).
//!
//! Repère d'une roue : l'axe est X, la face extérieure est vers +X, le centre est l'origine. Pour
//! une roue du côté droit (x < 0), on la retourne d'un demi-tour autour de Y (`WheelMount::flip`).

use bevy::math::{Mat4, Vec3};

use super::mesh::{Point, append, cylinder, lathe_x, pod, sheet, torus, xf};
use super::spec::{BodySpec, Face};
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

/// Une branche de jante : effilée du moyeu (`y0`) à la jante (`y1`), creusée en son milieu, avec
/// des chanfreins qui accrochent la lumière. `w0` et `w1` : demi-largeurs aux deux bouts.
fn spoke((y0, y1): (f32, f32), (w0, w1): (f32, f32), face: f32, lvl: usize) -> MeshData {
    let n = [1, 2, 5][lvl];
    // profil en travers : (décalage en largeur, recul, normale)
    let profile = [
        (-1.0, 0.034, Vec3::NEG_Z),
        (-1.0, 0.008, Vec3::NEG_Z),
        (-1.0, 0.008, Vec3::new(0.7, 0.0, -0.7)),
        (-0.62, 0.0, Vec3::new(0.7, 0.0, -0.7)),
        (-0.62, 0.0, Vec3::X),
        (0.62, 0.0, Vec3::X),
        (0.62, 0.0, Vec3::new(0.7, 0.0, 0.7)),
        (1.0, 0.008, Vec3::new(0.7, 0.0, 0.7)),
        (1.0, 0.008, Vec3::Z),
        (1.0, 0.034, Vec3::Z),
    ];
    let mut m = MeshData::default();
    for pair in profile.as_chunks::<2>().0 {
        let rows: Vec<Vec<Point>> = pair
            .iter()
            .map(|(k, back, normal)| {
                (0..=n)
                    .map(|i| {
                        let u = i as f32 / n as f32;
                        let bow = (std::f32::consts::PI * u).sin();
                        let half = (w0 + (w1 - w0) * u) * (1.0 - 0.18 * bow) + 0.008 * u.powi(6);
                        let x = face - 0.006 + 0.014 * u - 0.012 * bow - back;
                        (
                            Vec3::new(x, y0 + (y1 - y0) * u, k * half),
                            normal.normalize(),
                        )
                    })
                    .collect()
            })
            .collect();
        sheet(&mut m, &rows, false);
    }
    m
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
        if lvl == 2 {
            // trois rainures autour de la bande de roulement
            prof.push((r, -(h - 0.03)));
            for x in [-0.45_f32, 0.0, 0.45].map(|k| k * h) {
                prof.extend([
                    (r, x - 0.007),
                    (r - 0.008, x - 0.005),
                    (r - 0.008, x + 0.005),
                    (r, x + 0.007),
                ]);
            }
            prof.push((r, h - 0.03));
        } else {
            prof.extend([(r, -(h - 0.03)), (r, h - 0.03)]);
        }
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
            let width = match (twin, n) {
                (true, _) => (0.016, 0.012),
                (_, 5) => (0.036, 0.026),
                _ => (0.030, 0.020),
            };
            let blade = spoke((0.035, rr - 0.010), width, face, lvl);
            append(&mut w.rim, &blade, Mat4::from_rotation_x(ang), None);
        }
        if lvl == 2 {
            for k in 0..5 {
                let (y, z) = (k as f32 / 5.0 * std::f32::consts::TAU).sin_cos();
                let bolt = pod([0.010, 0.009, 0.009], 0.5, 3);
                let at = Vec3::new(face + 0.012, y * 0.045, z * 0.045);
                append(&mut w.rim, &bolt, Mat4::from_translation(at), None);
            }
            let cap = pod([0.012, 0.024, 0.024], 0.8, 5);
            let at = Vec3::new(face + 0.014, 0.0, 0.0);
            append(&mut w.rim, &cap, Mat4::from_translation(at), None);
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
    // frein : disque derrière la jante, étrier au sommet
    if lvl >= 1 {
        let along_x = |x: f32| {
            xf(
                [x, 0.0, 0.0],
                [0.0, 0.0, -std::f32::consts::FRAC_PI_2],
                [1.0; 3],
            )
        };
        let seg = [14, 28][lvl - 1];
        let steel = [0.34, 0.34, 0.36];
        append(
            &mut w.brake,
            &cylinder(rr * 0.8, rr * 0.8, 0.024, seg),
            along_x(face - 0.075),
            Some(steel),
        );
        // bol du disque, plus sombre
        append(
            &mut w.brake,
            &cylinder(rr * 0.42, rr * 0.40, 0.034, seg),
            along_x(face - 0.066),
            Some([0.12, 0.12, 0.13]),
        );
        let caliper = match s.face {
            Face::Sport => [0.60, 0.02, 0.02],
            Face::Luxe => [0.62, 0.44, 0.03],
            _ => [0.20, 0.20, 0.21],
        };
        append(
            &mut w.brake,
            &pod([0.030, 0.050, 0.095], 0.4, [3, 6][lvl - 1]),
            Mat4::from_translation(Vec3::new(face - 0.070, rr * 0.64, 0.0)),
            Some(caliper),
        );
    }
    w
}
