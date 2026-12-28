//! Appareils et engins du terrain d'aviation, générés par le code : avion de ligne, avion léger,
//! avion d'affaires, chasseur, hélicoptère, char et camion bâché. Chaque modèle regarde vers -Z,
//! roues posées à `y = 0`. Sans système Bevy : des maillages, et des tests sur leurs dimensions.

use std::f32::consts::{PI, TAU};

use bevy::math::{Mat4, Vec3};

use super::hull;
use crate::map::MeshData;
use crate::vehicle::body::mesh::{append, cuboid, cylinder, torus, xf};

pub type Rgb = [f32; 3];

const GLASS: Rgb = [0.012, 0.02, 0.03];
const TYRE: Rgb = [0.015, 0.015, 0.016];
const STEEL: Rgb = [0.30, 0.31, 0.33];
const DARK: Rgb = [0.03, 0.03, 0.035];
const WHITE: Rgb = [0.80, 0.81, 0.82];
const OLIVE: Rgb = [0.085, 0.105, 0.055];
const OLIVE_DARK: Rgb = [0.045, 0.058, 0.032];
const CAMO_GREY: Rgb = [0.20, 0.22, 0.25];

/// Une pièce mobile (hélice, rotor) : son maillage, son moyeu, l'axe autour duquel elle tourne.
pub struct Spinner {
    pub mesh: MeshData,
    pub hub: Vec3,
    pub axis: Vec3,
}

/// Un appareil : la cellule, et ce qui tourne.
#[derive(Default)]
pub struct Airframe {
    pub body: MeshData,
    pub spinners: Vec<Spinner>,
}

pub(crate) fn part(m: &mut MeshData, p: [f32; 3], rot: [f32; 3], src: &MeshData, c: Rgb) {
    append(m, src, xf(p, rot, [1.0; 3]), Some(c));
}

pub(crate) fn block(m: &mut MeshData, p: [f32; 3], size: [f32; 3], c: Rgb) {
    part(m, p, [0.0; 3], &cuboid(size[0], size[1], size[2]), c);
}

/// Surface tendue entre des sections fermées de même nombre de points, bouchée aux deux bouts.
/// `smooth` : normales lissées (fuselage) ou à facettes (aile, blindage).
pub(crate) fn loft(m: &mut MeshData, sections: &[Vec<Vec3>], smooth: bool, c: Rgb) {
    let n = sections[0].len();
    let center = |s: &[Vec3]| s.iter().sum::<Vec3>() / s.len() as f32;
    let normal = |i: usize, k: usize| {
        let (a, b) = (i.saturating_sub(1), (i + 1).min(sections.len() - 1));
        let along = sections[b][k] - sections[a][k];
        let around = sections[i][(k + 1) % n] - sections[i][(k + n - 1) % n];
        let out = sections[i][k] - center(&sections[i]);
        let v = along.cross(around).normalize_or(out.normalize_or(Vec3::Y));
        if v.dot(out) < 0.0 { -v } else { v }
    };
    for i in 0..sections.len() - 1 {
        let mid = (center(&sections[i]) + center(&sections[i + 1])) / 2.0;
        for k in 0..n {
            let l = (k + 1) % n;
            let ids = [(i, k), (i, l), (i + 1, l), (i + 1, k)];
            let p = ids.map(|(i, k)| sections[i][k]);
            let mut face = (p[2] - p[0]).cross(p[3] - p[1]).normalize_or_zero();
            if face.dot(p.iter().sum::<Vec3>() / 4.0 - mid) < 0.0 {
                face = -face;
            }
            for t in [[0, 1, 2], [0, 2, 3]] {
                let from = m.normals.len();
                m.push_triangle(t.map(|j: usize| p[j].to_array()), face.to_array());
                if smooth {
                    // `push_triangle` a pu échanger deux sommets : on retrouve chacun par sa place.
                    for s in from..from + 3 {
                        let at = Vec3::from(m.positions[s]);
                        if let Some(j) = (0..4).find(|&j| p[j] == at) {
                            m.normals[s] = normal(ids[j].0, ids[j].1).to_array();
                        }
                    }
                }
            }
        }
    }
    for (end, other) in [(0, 1), (sections.len() - 1, sections.len() - 2)] {
        let (a, b) = (center(&sections[end]), center(&sections[other]));
        let out = (a - b).normalize_or(Vec3::Z).to_array();
        for k in 0..n {
            let (p, q) = (sections[end][k], sections[end][(k + 1) % n]);
            m.push_triangle([a.to_array(), p.to_array(), q.to_array()], out);
        }
    }
    m.colors.resize(m.positions.len(), [c[0], c[1], c[2], 1.0]);
}

/// Fuselage : sections elliptiques `[z, y du centre, demi-largeur, demi-hauteur]`, du nez à la
/// queue.
fn fuselage(m: &mut MeshData, rows: &[[f32; 4]], seg: usize, c: Rgb) {
    let sections: Vec<Vec<Vec3>> = rows
        .iter()
        .map(|&[z, y, rx, ry]| {
            (0..seg)
                .map(|k| {
                    let a = TAU * k as f32 / seg as f32;
                    Vec3::new(rx * a.cos(), y + ry * a.sin(), z)
                })
                .collect()
        })
        .collect();
    loft(m, &sections, true, c);
}

/// Plan porteur (aile, empennage) : un profil au pied, un au bout. `root` / `tip` : bord
/// d'attaque ; la corde part vers +Z. `up` : la normale du plan (Y pour une aile, X pour une dérive).
fn wing(
    m: &mut MeshData,
    (root, root_chord): ([f32; 3], f32),
    (tip, tip_chord): ([f32; 3], f32),
    thick: f32,
    up: Vec3,
    c: Rgb,
) {
    let section = |p: [f32; 3], chord: f32| {
        let k = thick * chord;
        [
            (0.0, 0.0),
            (0.12, 0.42),
            (0.38, 0.5),
            (1.0, 0.04),
            (1.0, -0.04),
            (0.38, -0.4),
            (0.12, -0.34),
        ]
        .map(|(z, y)| Vec3::from(p) + Vec3::Z * z * chord + up * y * k)
        .to_vec()
    };
    loft(
        m,
        &[section(root, root_chord), section(tip, tip_chord)],
        false,
        c,
    );
}

/// La même pièce à gauche et à droite.
fn both(mut f: impl FnMut(f32)) {
    f(-1.0);
    f(1.0);
}

fn wheel(m: &mut MeshData, p: [f32; 3], r: f32, w: f32) {
    part(m, p, [0.0, 0.0, PI / 2.0], &cylinder(r, r, w, 14), TYRE);
    part(
        m,
        p,
        [0.0, 0.0, PI / 2.0],
        &cylinder(r * 0.5, r * 0.5, w + 0.04, 10),
        STEEL,
    );
}

/// Réacteur : capot, entrée d'air sombre et tuyère. `r` : rayon, `l` : longueur, centré en `p`.
fn engine(m: &mut MeshData, p: [f32; 3], r: f32, l: f32, c: Rgb) {
    let [x, y, z] = p;
    let mut pod = MeshData::default();
    let h = l / 2.0;
    fuselage(
        &mut pod,
        &[
            [-h, 0.0, r * 0.86, r * 0.86],
            [-h + r * 0.25, 0.0, r, r],
            [h * 0.3, 0.0, r * 0.96, r * 0.96],
            [h, 0.0, r * 0.6, r * 0.6],
        ],
        18,
        c,
    );
    append(m, &pod, Mat4::from_translation(Vec3::from(p)), None);
    part(
        m,
        [x, y, z - h - 0.01],
        [PI / 2.0, 0.0, 0.0],
        &cylinder(r * 0.78, r * 0.78, 0.03, 18),
        DARK,
    );
    part(
        m,
        [x, y, z - h - 0.02],
        [0.0; 3],
        &torus(r * 0.82, r * 0.07, 18, 6),
        STEEL,
    );
    part(
        m,
        [x, y, z + h],
        [PI / 2.0, 0.0, 0.0],
        &cylinder(r * 0.34, r * 0.5, r * 0.8, 12),
        STEEL,
    );
}

/// Vitre vue du dehors seulement (face à -Z, large de `w`, haute de `h`) : de l'intérieur, on voit
/// au travers.
fn one_way_glass(w: f32, h: f32) -> MeshData {
    let mut m = MeshData::default();
    let (x, y) = (w / 2.0, h / 2.0);
    let p = [[-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0]];
    m.push_triangle([p[0], p[1], p[2]], [0.0, 0.0, -1.0]);
    m.push_triangle([p[0], p[2], p[3]], [0.0, 0.0, -1.0]);
    m
}

/// Hublots : une rangée de petites vitres de chaque côté, de `z0` à `z1`.
fn windows(m: &mut MeshData, x: f32, y: f32, (z0, z1): (f32, f32), step: f32, size: [f32; 2]) {
    let n = ((z1 - z0) / step) as usize;
    let pane = one_way_glass(size[0], size[1]);
    for i in 0..=n {
        both(|s| {
            let turn = [0.0, -s * std::f32::consts::FRAC_PI_2, 0.0];
            part(m, [s * x, y, z0 + i as f32 * step], turn, &pane, GLASS)
        });
    }
}

/// Avion de ligne : 37 m de long, 34 m d'envergure. `tail` : couleur de la compagnie.
pub fn airliner(tail: Rgb) -> Airframe {
    let mut m = MeshData::default();
    // La coque est percée à la porte avant droite ; son panneau est à part (`hull::hatch`).
    hull::skin(&mut m);
    // Bande de la compagnie le long des hublots, puis les hublots, le pare-brise et les portes.
    block(&mut m, [-1.955, 3.45, -4.0], [0.06, 0.24, 20.0], tail);
    block(&mut m, [1.955, 3.45, -2.5], [0.06, 0.24, 17.0], tail);
    windows(&mut m, 1.965, 4.55, (-12.6, 8.4), 0.95, [0.32, 0.46]);
    for (x, a) in [(-0.62, 0.42), (0.62, -0.42)] {
        part(
            &mut m,
            [x, 4.72, -16.55],
            [-0.62, a, 0.0],
            &one_way_glass(1.1, 0.72),
            GLASS,
        );
    }
    both(|s| {
        for z in [-13.6, 9.2] {
            if s > 0.0 && z < 0.0 {
                continue; // la porte où l'on monte
            }
            block(
                &mut m,
                [s * if z < 0.0 { 1.9 } else { 1.72 }, 4.3, z],
                [0.14, 1.9, 0.95],
                STEEL,
            );
            block(
                &mut m,
                [s * if z < 0.0 { 1.94 } else { 1.76 }, 4.3, z],
                [0.12, 1.75, 0.8],
                WHITE,
            );
        }
        wing(
            &mut m,
            ([s * 1.2, 3.1, -4.2], 7.4),
            ([s * 17.0, 4.3, 5.2], 1.7),
            0.11,
            Vec3::Y,
            [0.55, 0.57, 0.6],
        );
        wing(
            &mut m,
            ([s * 17.0, 4.3, 5.3], 1.5),
            ([s * 17.5, 6.1, 6.4], 0.7),
            0.1,
            Vec3::X * s,
            tail,
        );
        wing(
            &mut m,
            ([s * 0.5, 5.2, 13.4], 3.8),
            ([s * 6.4, 5.9, 16.9], 1.4),
            0.1,
            Vec3::Y,
            [0.55, 0.57, 0.6],
        );
        engine(&mut m, [s * 5.6, 2.0, -2.9], 1.12, 4.2, [0.62, 0.64, 0.67]);
        block(&mut m, [s * 5.6, 3.15, -1.6], [0.3, 0.7, 3.0], WHITE);
        block(&mut m, [s * 2.6, 1.6, 1.8], [0.22, 2.4, 0.22], STEEL);
        for dz in [-0.6, 0.6] {
            wheel(&mut m, [s * 2.6, 0.52, 1.8 + dz], 0.52, 0.7);
        }
    });
    wing(
        &mut m,
        ([0.0, 5.4, 11.4], 6.4),
        ([0.0, 11.6, 17.0], 2.3),
        0.09,
        Vec3::X,
        tail,
    );
    block(&mut m, [0.0, 1.4, -13.8], [0.18, 2.2, 0.18], STEEL);
    both(|s| wheel(&mut m, [s * 0.24, 0.4, -13.8], 0.4, 0.26));
    Airframe {
        body: m,
        spinners: vec![],
    }
}

/// Avion léger à aile haute et hélice : 8,2 m de long, 11 m d'envergure.
pub fn prop_plane(trim: Rgb) -> Airframe {
    let mut m = MeshData::default();
    fuselage(
        &mut m,
        &[
            [-3.55, 1.38, 0.32, 0.32],
            [-3.3, 1.4, 0.46, 0.44],
            [-2.2, 1.42, 0.56, 0.52],
            [-1.4, 1.6, 0.6, 0.74],
            [0.6, 1.62, 0.6, 0.74],
            [2.0, 1.6, 0.4, 0.46],
            [4.5, 1.72, 0.12, 0.18],
        ],
        18,
        WHITE,
    );
    both(|s| {
        block(&mut m, [s * 0.575, 1.42, -0.4], [0.05, 0.16, 3.2], trim);
        block(&mut m, [s * 0.565, 1.93, -0.35], [0.06, 0.46, 1.5], GLASS);
        block(&mut m, [s * 0.6, 1.93, -0.1], [0.03, 0.5, 0.07], WHITE);
        wing(
            &mut m,
            ([s * 0.1, 2.36, -1.35], 1.65),
            ([s * 5.5, 2.5, -1.2], 1.15),
            0.12,
            Vec3::Y,
            WHITE,
        );
        wing(
            &mut m,
            ([s * 4.9, 2.51, -1.24], 1.26),
            ([s * 5.55, 2.53, -1.19], 1.15),
            0.13,
            Vec3::Y,
            trim,
        );
        wing(
            &mut m,
            ([s * 0.05, 1.75, 3.5], 1.05),
            ([s * 1.75, 1.75, 3.75], 0.7),
            0.09,
            Vec3::Y,
            WHITE,
        );
        // Hauban de l'aile et jambe du train.
        part(
            &mut m,
            [s * 1.5, 1.85, -0.75],
            [0.0, 0.0, s * 1.14],
            &cuboid(0.05, 2.1, 0.12),
            WHITE,
        );
        part(
            &mut m,
            [s * 0.95, 0.72, -0.3],
            [0.0, 0.0, s * 0.85],
            &cuboid(0.07, 1.15, 0.16),
            STEEL,
        );
        wheel(&mut m, [s * 1.35, 0.24, -0.3], 0.24, 0.16);
    });
    part(
        &mut m,
        [0.0, 2.06, -1.5],
        [0.72, 0.0, 0.0],
        &cuboid(1.02, 0.62, 0.05),
        GLASS,
    );
    wing(
        &mut m,
        ([0.0, 1.75, 3.2], 1.4),
        ([0.0, 3.05, 4.1], 0.75),
        0.08,
        Vec3::X,
        trim,
    );
    block(&mut m, [0.0, 0.75, -2.7], [0.09, 0.8, 0.09], STEEL);
    wheel(&mut m, [0.0, 0.22, -2.7], 0.22, 0.14);
    let mut prop = MeshData::default();
    part(
        &mut prop,
        [0.0; 3],
        [-PI / 2.0, 0.0, 0.0],
        &cylinder(0.2, 0.05, 0.36, 12),
        trim,
    );
    for k in 0..2 {
        let a = PI * k as f32;
        part(
            &mut prop,
            [-a.sin() * 0.0, a.cos() * 0.5, 0.05],
            [0.0, 0.35, a],
            &cuboid(0.15, 0.95, 0.03),
            DARK,
        );
    }
    Airframe {
        body: m,
        spinners: vec![Spinner {
            mesh: prop,
            hub: Vec3::new(0.0, 1.38, -3.72),
            axis: Vec3::Z,
        }],
    }
}

/// Avion d'affaires biréacteur : 15 m de long, 14 m d'envergure.
pub fn business_jet(trim: Rgb) -> Airframe {
    let mut m = MeshData::default();
    fuselage(
        &mut m,
        &[
            [-7.6, 1.7, 0.06, 0.06],
            [-7.2, 1.74, 0.34, 0.3],
            [-6.3, 1.84, 0.66, 0.62],
            [-5.2, 1.98, 0.88, 0.9],
            [-4.0, 2.05, 0.95, 0.98],
            [2.6, 2.05, 0.95, 0.98],
            [5.2, 2.3, 0.6, 0.62],
            [7.3, 2.5, 0.16, 0.18],
        ],
        24,
        WHITE,
    );
    both(|s| {
        block(&mut m, [s * 0.935, 1.75, -0.6], [0.05, 0.14, 8.0], trim);
        wing(
            &mut m,
            ([s * 0.5, 1.35, -1.0], 3.0),
            ([s * 6.8, 1.8, 1.6], 1.1),
            0.1,
            Vec3::Y,
            [0.62, 0.64, 0.66],
        );
        wing(
            &mut m,
            ([s * 6.8, 1.8, 1.65], 1.0),
            ([s * 7.1, 2.7, 2.2], 0.45),
            0.09,
            Vec3::X * s,
            trim,
        );
        engine(&mut m, [s * 1.45, 2.55, 3.4], 0.5, 2.4, [0.62, 0.64, 0.67]);
        block(&mut m, [s * 0.95, 2.5, 3.5], [0.5, 0.12, 1.2], WHITE);
        wing(
            &mut m,
            ([s * 0.05, 4.5, 6.3], 1.6),
            ([s * 2.6, 4.6, 7.1], 0.8),
            0.09,
            Vec3::Y,
            WHITE,
        );
        wheel(&mut m, [s * 1.3, 0.34, 0.8], 0.34, 0.3);
        block(&mut m, [s * 1.3, 0.95, 0.8], [0.12, 1.1, 0.12], STEEL);
    });
    windows(&mut m, 0.945, 2.3, (-3.4, 2.0), 0.9, [0.36, 0.42]);
    for (x, a) in [(-0.33, 0.5), (0.33, -0.5)] {
        part(
            &mut m,
            [x, 2.45, -5.5],
            [-0.75, a, 0.0],
            &cuboid(0.62, 0.55, 0.05),
            GLASS,
        );
    }
    wing(
        &mut m,
        ([0.0, 2.6, 4.2], 2.8),
        ([0.0, 4.6, 6.3], 1.6),
        0.09,
        Vec3::X,
        trim,
    );
    block(&mut m, [0.0, 0.85, -5.2], [0.1, 1.1, 0.1], STEEL);
    wheel(&mut m, [0.0, 0.28, -5.2], 0.28, 0.2);
    Airframe {
        body: m,
        spinners: vec![],
    }
}

/// Avion de chasse monoréacteur à aile delta : 15 m de long, 10 m d'envergure.
pub fn fighter() -> Airframe {
    let mut m = MeshData::default();
    let (body, dark) = (CAMO_GREY, [0.11, 0.125, 0.15]);
    fuselage(
        &mut m,
        &[
            [-8.2, 1.95, 0.02, 0.02],
            [-7.4, 1.95, 0.18, 0.17],
            [-6.0, 1.98, 0.42, 0.4],
            [-4.4, 2.05, 0.62, 0.62],
            [-2.0, 2.05, 0.9, 0.74],
            [2.5, 2.05, 1.0, 0.76],
            [5.6, 2.05, 0.72, 0.68],
            [6.6, 2.05, 0.6, 0.6],
        ],
        20,
        body,
    );
    // Verrière, entrées d'air, tuyère.
    fuselage(
        &mut m,
        &[
            [-5.5, 2.36, 0.05, 0.05],
            [-4.8, 2.52, 0.34, 0.36],
            [-3.7, 2.62, 0.4, 0.46],
            [-2.6, 2.6, 0.34, 0.36],
            [-1.6, 2.55, 0.1, 0.12],
        ],
        14,
        GLASS,
    );
    part(
        &mut m,
        [0.0, 2.05, 6.8],
        [PI / 2.0, 0.0, 0.0],
        &cylinder(0.6, 0.46, 0.7, 16),
        DARK,
    );
    both(|s| {
        block(&mut m, [s * 0.98, 1.85, -1.6], [0.5, 0.85, 2.6], body);
        block(&mut m, [s * 0.98, 1.85, -2.92], [0.4, 0.72, 0.05], DARK);
        wing(
            &mut m,
            ([s * 0.7, 1.9, -1.8], 7.4),
            ([s * 5.0, 1.85, 3.9], 1.6),
            0.045,
            Vec3::Y,
            dark,
        );
        wing(
            &mut m,
            ([s * 0.6, 2.35, -4.0], 1.3),
            ([s * 2.1, 2.45, -2.9], 0.5),
            0.06,
            Vec3::Y,
            dark,
        );
        // Missile en bout d'aile et bidon sous l'aile.
        part(
            &mut m,
            [s * 5.08, 1.86, 3.9],
            [-PI / 2.0, 0.0, 0.0],
            &cylinder(0.08, 0.08, 2.8, 8),
            WHITE,
        );
        part(
            &mut m,
            [s * 2.6, 1.42, 1.6],
            [-PI / 2.0, 0.0, 0.0],
            &cylinder(0.24, 0.1, 3.6, 12),
            body,
        );
        wheel(&mut m, [s * 1.15, 0.36, 1.8], 0.36, 0.24);
        block(&mut m, [s * 1.15, 1.0, 1.8], [0.12, 1.2, 0.12], STEEL);
    });
    wing(
        &mut m,
        ([0.0, 2.6, 2.4], 3.9),
        ([0.0, 5.0, 5.4], 1.5),
        0.05,
        Vec3::X,
        dark,
    );
    block(&mut m, [0.0, 0.95, -4.2], [0.1, 1.4, 0.1], STEEL);
    wheel(&mut m, [0.0, 0.28, -4.2], 0.28, 0.18);
    Airframe {
        body: m,
        spinners: vec![],
    }
}

/// Hélicoptère : 12 m de long, rotor de 11 m. `army` : livrée kaki et paniers de roquettes.
pub fn helicopter(army: bool, trim: Rgb) -> Airframe {
    let mut m = MeshData::default();
    let body = if army { OLIVE } else { WHITE };
    let accent = if army { OLIVE_DARK } else { trim };
    fuselage(
        &mut m,
        &[
            [-3.6, 1.35, 0.1, 0.1],
            [-3.1, 1.42, 0.62, 0.58],
            [-2.2, 1.6, 0.98, 0.92],
            [-1.0, 1.72, 1.1, 1.05],
            [1.0, 1.75, 1.1, 1.05],
            [2.4, 1.95, 0.7, 0.72],
            [3.4, 2.15, 0.34, 0.36],
            [7.6, 2.45, 0.16, 0.18],
        ],
        20,
        body,
    );
    // Bulle vitrée : une coque un peu plus grosse que le nez, au-dessus de la ceinture.
    fuselage(
        &mut m,
        &[
            [-3.35, 1.72, 0.1, 0.1],
            [-2.9, 1.86, 0.62, 0.5],
            [-2.1, 2.02, 0.96, 0.66],
            [-1.3, 2.06, 1.07, 0.68],
        ],
        18,
        GLASS,
    );
    both(|s| {
        block(&mut m, [s * 1.09, 2.05, -0.1], [0.05, 0.62, 1.5], GLASS);
        block(&mut m, [s * 1.1, 1.35, 0.2], [0.05, 0.22, 3.0], accent);
        // Patins.
        part(
            &mut m,
            [s * 1.15, 0.08, -0.3],
            [PI / 2.0, 0.0, 0.0],
            &cylinder(0.07, 0.07, 4.2, 8),
            DARK,
        );
        for z in [-1.4, 0.9] {
            part(
                &mut m,
                [s * 0.95, 0.48, z],
                [0.0, 0.0, s * 0.45],
                &cylinder(0.05, 0.05, 0.95, 6),
                DARK,
            );
        }
        if army {
            block(&mut m, [s * 1.5, 1.2, 0.0], [0.9, 0.1, 0.5], accent);
            part(
                &mut m,
                [s * 1.8, 1.0, -0.1],
                [-PI / 2.0, 0.0, 0.0],
                &cylinder(0.22, 0.22, 1.5, 12),
                DARK,
            );
        }
        wing(
            &mut m,
            ([s * 0.1, 2.4, 6.2], 0.8),
            ([s * 1.3, 2.4, 6.4], 0.55),
            0.1,
            Vec3::Y,
            accent,
        );
    });
    block(&mut m, [0.0, 2.85, 0.4], [0.9, 0.42, 2.4], accent);
    part(
        &mut m,
        [0.0, 3.2, 0.0],
        [0.0; 3],
        &cylinder(0.12, 0.1, 0.6, 10),
        STEEL,
    );
    wing(
        &mut m,
        ([0.0, 2.4, 6.9], 1.2),
        ([0.0, 4.0, 7.9], 0.7),
        0.1,
        Vec3::X,
        accent,
    );
    let blades = |n: usize, len: f32, chord: f32| {
        let mut r = MeshData::default();
        part(
            &mut r,
            [0.0; 3],
            [0.0; 3],
            &cylinder(chord * 0.8, chord * 0.8, 0.12, 10),
            STEEL,
        );
        for k in 0..n {
            let a = TAU * k as f32 / n as f32;
            let at = Mat4::from_rotation_y(a) * Mat4::from_translation(Vec3::X * len / 2.0);
            append(&mut r, &cuboid(len, 0.04, chord), at, Some(DARK));
        }
        r
    };
    let mut tail = MeshData::default();
    append(
        &mut tail,
        &blades(3, 0.75, 0.14),
        Mat4::from_rotation_z(PI / 2.0),
        None,
    );
    Airframe {
        body: m,
        spinners: vec![
            Spinner {
                mesh: blades(4, 5.5, 0.32),
                hub: Vec3::new(0.0, 3.52, 0.0),
                axis: Vec3::Y,
            },
            Spinner {
                mesh: tail,
                hub: Vec3::new(0.28, 3.3, 7.5),
                axis: Vec3::X,
            },
        ],
    }
}

/// Axe de la tourelle du char, et bouche du canon dans le repère de la tourelle.
pub const TURRET_PIVOT: Vec3 = Vec3::new(0.0, 1.62, 0.3);
pub const MUZZLE: Vec3 = Vec3::new(0.0, 0.42, -6.2);

/// Char : la caisse (7 × 3,5 m), puis la tourelle dans son propre repère.
pub fn tank() -> (MeshData, MeshData) {
    let mut m = MeshData::default();
    // Caisse : profil latéral extrudé, plus étroit que les chenilles.
    let side = |x: f32| {
        [
            [-3.5, 1.05],
            [-2.7, 1.55],
            [3.3, 1.62],
            [3.5, 1.2],
            [3.1, 0.55],
            [-2.9, 0.5],
        ]
        .map(|[z, y]| Vec3::new(x, y, z))
        .to_vec()
    };
    loft(&mut m, &[side(-1.2), side(1.2)], false, OLIVE);
    both(|s| {
        // Chenille : un ruban sombre autour des galets, un garde-boue dessus.
        let track = |x: f32| {
            [
                [-3.45, 0.75],
                [-3.0, 1.12],
                [3.0, 1.12],
                [3.45, 0.75],
                [2.8, 0.02],
                [-2.8, 0.02],
            ]
            .map(|[z, y]| Vec3::new(x, y, z))
            .to_vec()
        };
        loft(&mut m, &[track(s * 1.2), track(s * 1.72)], false, TYRE);
        for i in 0..7 {
            let z = -2.55 + i as f32 * 0.85;
            part(
                &mut m,
                [s * 1.7, 0.42, z],
                [0.0, 0.0, PI / 2.0],
                &cylinder(0.36, 0.36, 0.14, 14),
                OLIVE_DARK,
            );
            part(
                &mut m,
                [s * 1.76, 0.42, z],
                [0.0, 0.0, PI / 2.0],
                &cylinder(0.14, 0.14, 0.1, 10),
                STEEL,
            );
        }
        block(&mut m, [s * 1.48, 1.2, 0.0], [0.66, 0.08, 6.9], OLIVE);
        block(&mut m, [s * 1.74, 0.98, 0.0], [0.05, 0.4, 5.8], OLIVE);
        for z in [-1.6, 0.0, 1.6] {
            block(&mut m, [s * 1.5, 1.38, z], [0.5, 0.3, 1.2], OLIVE_DARK);
        }
        block(&mut m, [s * 0.95, 1.18, -3.32], [0.24, 0.18, 0.12], WHITE);
    });
    for i in 0..6 {
        block(
            &mut m,
            [0.0, 1.66, 1.9 + i as f32 * 0.24],
            [1.8, 0.05, 0.12],
            DARK,
        );
    }

    let mut t = MeshData::default();
    let ring = |y: f32, k: f32| {
        [
            [-0.75, -1.75],
            [0.75, -1.75],
            [1.35, -0.7],
            [1.3, 1.4],
            [0.8, 1.8],
            [-0.8, 1.8],
            [-1.3, 1.4],
            [-1.35, -0.7],
        ]
        .map(|[x, z]| Vec3::new(x * k, y, z * k))
        .to_vec()
    };
    loft(
        &mut t,
        &[ring(0.0, 1.0), ring(0.45, 1.0), ring(0.82, 0.78)],
        false,
        OLIVE,
    );
    part(
        &mut t,
        [0.0, 0.42, -4.0],
        [PI / 2.0, 0.0, 0.0],
        &cylinder(0.1, 0.13, 4.4, 12),
        OLIVE_DARK,
    );
    part(
        &mut t,
        [0.0, 0.42, -3.9],
        [PI / 2.0, 0.0, 0.0],
        &cylinder(0.17, 0.17, 0.7, 12),
        OLIVE,
    );
    part(
        &mut t,
        [0.0, 0.42, -6.05],
        [PI / 2.0, 0.0, 0.0],
        &cylinder(0.16, 0.16, 0.36, 12),
        DARK,
    );
    block(&mut t, [0.0, 0.42, -1.75], [0.9, 0.55, 0.5], OLIVE_DARK);
    part(
        &mut t,
        [0.5, 0.9, 0.35],
        [0.0; 3],
        &cylinder(0.36, 0.33, 0.2, 14),
        OLIVE_DARK,
    );
    part(
        &mut t,
        [-0.5, 0.88, 0.25],
        [0.0; 3],
        &cylinder(0.32, 0.32, 0.12, 14),
        OLIVE_DARK,
    );
    block(&mut t, [0.5, 1.12, -0.1], [0.1, 0.12, 1.0], DARK);
    block(&mut t, [0.0, 0.5, 1.95], [2.0, 0.4, 0.4], OLIVE_DARK);
    part(
        &mut t,
        [-0.9, 1.7, 1.2],
        [0.0; 3],
        &cylinder(0.015, 0.01, 1.9, 5),
        DARK,
    );
    (m, t)
}

/// Camion bâché de l'armée, décor du parc : 7,5 m de long.
pub fn army_truck() -> MeshData {
    let mut m = MeshData::default();
    block(&mut m, [0.0, 0.95, 0.0], [2.2, 0.25, 7.2], DARK);
    block(&mut m, [0.0, 1.55, -2.7], [2.3, 1.0, 1.9], OLIVE);
    block(&mut m, [0.0, 2.35, -2.35], [2.2, 0.75, 1.2], OLIVE);
    part(
        &mut m,
        [0.0, 2.36, -3.0],
        [-0.18, 0.0, 0.0],
        &cuboid(2.0, 0.6, 0.06),
        GLASS,
    );
    both(|s| {
        block(&mut m, [s * 1.11, 2.38, -2.35], [0.04, 0.5, 0.8], GLASS);
        block(&mut m, [s * 0.85, 1.4, -3.68], [0.3, 0.24, 0.06], WHITE);
        for z in [-2.6, 1.3, 2.6] {
            wheel(&mut m, [s * 1.0, 0.55, z], 0.55, 0.4);
        }
    });
    block(&mut m, [0.0, 1.5, 1.2], [2.4, 0.9, 4.6], OLIVE);
    let hoop = |z: f32| {
        (0..=8)
            .map(|k| {
                let a = PI * k as f32 / 8.0;
                Vec3::new(1.2 * a.cos(), 1.95 + 1.25 * a.sin(), z)
            })
            .collect::<Vec<_>>()
    };
    loft(&mut m, &[hoop(-1.1), hoop(3.5)], false, OLIVE_DARK);
    m
}

/// Antenne de radar : un treillis incurvé sur son pied.
pub fn radar_dish(m: &mut MeshData) {
    part(
        m,
        [0.0, 0.5, 0.0],
        [0.0; 3],
        &cylinder(0.6, 0.5, 1.0, 12),
        STEEL,
    );
    for i in -6_i32..=6 {
        let a = i as f32 * 0.085;
        let p = [a.sin() * 9.0, 2.4, -a.cos() * 9.0 + 8.2];
        part(m, p, [0.0, -a, 0.0], &cuboid(0.12, 3.0, 0.16), WHITE);
        for y in [1.0, 1.9, 2.8, 3.7] {
            part(
                m,
                [p[0], y, p[2]],
                [0.0, -a, 0.0],
                &cuboid(0.8, 0.1, 0.1),
                WHITE,
            );
        }
    }
    block(m, [0.0, 1.6, -1.6], [0.2, 0.2, 2.4], STEEL);
    block(m, [0.0, 1.8, -2.8], [1.4, 0.5, 0.4], STEEL);
}

/// Dimensions `(largeur, hauteur, longueur)` d'un maillage, et son point le plus bas.
#[cfg(test)]
pub fn extent(m: &MeshData) -> (Vec3, f32) {
    let (lo, hi) = m.positions.iter().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
    );
    (hi - lo, lo.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_have_real_sizes_and_stand_on_the_ground() {
        let red = [0.5, 0.0, 0.0];
        for (name, m, size) in [
            ("ligne", airliner(red).body, [35.0, 11.6, 37.6]),
            ("léger", prop_plane(red).body, [11.1, 3.0, 8.4]),
            ("affaires", business_jet(red).body, [14.2, 4.6, 15.4]),
            ("chasseur", fighter().body, [10.3, 5.0, 15.3]),
            ("hélico", helicopter(true, red).body, [4.0, 4.0, 11.6]),
            ("char", tank().0, [3.6, 1.7, 7.0]),
            ("camion", army_truck(), [2.5, 3.2, 7.4]),
        ] {
            let (got, low) = extent(&m);
            assert!(
                (got - Vec3::from(size)).abs().max_element() < 0.8,
                "{name} : {got}"
            );
            assert!((-0.05..0.12).contains(&low), "{name} : bas à {low}");
            assert_eq!(m.colors.len(), m.positions.len(), "{name} : tout est peint");
            assert!(
                m.normals
                    .iter()
                    .all(|n| (Vec3::from(*n).length() - 1.0).abs() < 0.01),
                "{name}"
            );
        }
    }

    #[test]
    fn rotors_and_propellers_are_centred_on_their_hub() {
        for a in [prop_plane([0.0; 3]), helicopter(false, [0.0; 3])] {
            assert!(!a.spinners.is_empty());
            for s in &a.spinners {
                let c: Vec3 = s
                    .mesh
                    .positions
                    .iter()
                    .map(|p| Vec3::from(*p))
                    .sum::<Vec3>()
                    / s.mesh.positions.len() as f32;
                assert!((c - s.axis * c.dot(s.axis)).length() < 0.1, "balourd {c}");
            }
        }
    }
}
