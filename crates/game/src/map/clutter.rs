//! Rue dense (qualité Cinéma, hors plan 23/12/2026), géométrie pure sans Bevy.
//!
//! Ce que le décor de base (`props.rs`) n'a pas, et qui fait une vraie rue : platanes à vrai
//! feuillage (cartes de feuilles à transparence) sur leur grille, potelets aux carrefours et aux
//! passages piétons, corbeilles, horodateurs, deux-roues garés, panneaux de circulation et colonnes
//! d'affichage. Tout est généré (aucun modèle téléchargé), en couleurs de sommet, fusionné par
//! chunk de route : un mesh pour le solide (matériau du décor), un pour le feuillage.
//!
//! Placement : le long des bordures (à `width / 2 + décalage` du milieu de la chaussée, côté
//! trottoir), hors des bâtiments, des chaussées, des carrefours, et à l'écart de ce qui est déjà
//! posé (lampadaires, arbres, bancs, abribus, et les objets de ce module entre eux).
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Les points 2D sont `[x, z]`.

use std::collections::HashMap;

use mapgen::types::{MapFile, Road};

use super::facade::mip_chain;
use super::geometry::MeshData;
use super::kerb::Kerb;
use super::pieces::{Piece, PieceKind};
use super::props::{
    Blocked, Frame, NO_LAMPS, add_box, add_frustum, along, lamp_spots, spot_hash, tree_spots,
};
use super::roads::{CURB_H, dist, junctions, point_at, project, road_chunk_of};
use super::solids::Solid;

/// Tout le décor dense : solide (couleurs de sommet) et feuillage (cartes à transparence).
#[derive(Default)]
pub struct Clutter {
    pub solid: HashMap<(i32, i32), MeshData>,
    pub leaves: HashMap<(i32, i32), MeshData>,
    /// Emprise de ce qui arrête voitures et piétons : troncs, potelets, colonnes.
    pub solids: Vec<Solid>,
    /// Mobilier arrachable : corbeilles, horodateurs, panneaux, deux-roues.
    pub pieces: Vec<Piece>,
    /// Nombre d'objets posés, par sorte (pour le journal).
    pub counts: Counts,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub trees: usize,
    pub bollards: usize,
    pub bins: usize,
    pub meters: usize,
    pub two_wheelers: usize,
    pub signs: usize,
    pub columns: usize,
}

// --- Réglages -----------------------------------------------------------------------------------

/// Platane : hauteur (m) de base et écart tiré par arbre.
const TREE_H: f32 = 10.5;
const TREE_H_SPREAD: f32 = 3.5;
/// Cartes de feuilles par arbre et leur taille (m).
const LEAF_CARDS: usize = 72;
const LEAF_CARD: f32 = 2.3;
/// Platane allégé (qualités Haute et Ultra) : moins de cartes, plus grandes, et pas de rameaux.
const LIGHT_LEAF_CARDS: usize = 44;
const LIGHT_LEAF_CARD: f32 = 2.9;
/// Grille d'arbre en fonte au pied (rayon, m).
const GRATE_R: f32 = 0.75;
/// Potelets : rangée de `BOLLARD_ROW` à chaque bras de carrefour, tous les `BOLLARD_STEP` m.
const BOLLARD_ROW: usize = 4;
const BOLLARD_STEP: f32 = 1.3;
const BOLLARD_OFF: f32 = 0.3;
const BOLLARD_H: f32 = 0.75;
/// Corbeilles : une tous les `BIN_STEP` m, d'un côté puis de l'autre.
const BIN_STEP: f32 = 40.0;
const BIN_OFF: f32 = 0.45;
/// Horodateurs : rues d'au moins `METER_MIN_W` m de chaussée (stationnement).
const METER_STEP: f32 = 55.0;
const METER_OFF: f32 = 0.5;
const METER_MIN_W: f32 = 6.0;
/// Deux-roues garés : un groupe tous les `BIKES_STEP` m, en biais sur le trottoir.
const BIKES_STEP: f32 = 85.0;
const BIKES_OFF: f32 = 1.15;
const BIKES_GAP: f32 = 0.9;
const BIKES_ANGLE: f32 = 0.6;
/// Panneaux de circulation : un bras de carrefour sur `SIGN_ONE_IN`.
const SIGN_ONE_IN: u64 = 2;
const SIGN_OFF: f32 = 0.35;
const SIGN_POLE_H: f32 = 2.3;
/// Colonnes d'affichage : un carrefour sur `COLUMN_ONE_IN`.
const COLUMN_ONE_IN: u64 = 4;
const COLUMN_OFF: f32 = 1.1;
/// Marge autour des carrefours (m, en plus de leur rayon) où l'on ne pose que les potelets.
const JUNCTION_CLEAR: f32 = 2.0;
/// Classes de rue sans trottoir garni.
const BARE: [&str; 2] = ["service", "pedestrian"];

const IRON: [f32; 4] = [0.025, 0.028, 0.03, 1.0];
const DARK_GREEN: [f32; 4] = [0.025, 0.06, 0.04, 1.0];
const POLE_GREY: [f32; 4] = [0.30, 0.31, 0.32, 1.0];
const BARK: [f32; 4] = [0.30, 0.28, 0.20, 1.0];
const BARK_LIGHT: [f32; 4] = [0.42, 0.40, 0.30, 1.0];
const TYRE: [f32; 4] = [0.015, 0.015, 0.015, 1.0];
const BAG: [f32; 4] = [0.33, 0.37, 0.32, 1.0];
const PAPER: [f32; 4] = [0.55, 0.52, 0.44, 1.0];
/// Feuillage d'été (linéaire) : la texture des feuilles le module.
const LEAF_GREENS: [[f32; 4]; 4] = [
    [0.075, 0.150, 0.030, 1.0],
    [0.090, 0.170, 0.035, 1.0],
    [0.110, 0.180, 0.040, 1.0],
    [0.070, 0.135, 0.040, 1.0],
];
const PAINTS: [[f32; 4]; 6] = [
    [0.80, 0.80, 0.78, 1.0],
    [0.02, 0.02, 0.025, 1.0],
    [0.45, 0.04, 0.03, 1.0],
    [0.30, 0.32, 0.34, 1.0],
    [0.05, 0.12, 0.30, 1.0],
    [0.55, 0.45, 0.30, 1.0],
];
const SIGN_RED: [f32; 4] = [0.55, 0.02, 0.02, 1.0];
const SIGN_BLUE: [f32; 4] = [0.02, 0.10, 0.45, 1.0];
const SIGN_WHITE: [f32; 4] = [0.85, 0.85, 0.85, 1.0];
/// Bandes d'affiches des colonnes.
const POSTERS: [[f32; 4]; 5] = [
    [0.60, 0.20, 0.10, 1.0],
    [0.15, 0.30, 0.55, 1.0],
    [0.75, 0.62, 0.20, 1.0],
    [0.20, 0.45, 0.25, 1.0],
    [0.70, 0.70, 0.65, 1.0],
];

// --- Petite géométrie 3D ------------------------------------------------------------------------

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(a: V3) -> V3 {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-9);
    mul(a, 1.0 / l)
}

/// Deux vecteurs unitaires perpendiculaires à `w` (et entre eux).
fn basis(w: V3) -> (V3, V3) {
    let up = if w[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = normalize(cross(w, up));
    (u, cross(w, u))
}

fn fill(d: &mut MeshData, color: [f32; 4]) {
    d.colors.resize(d.positions.len(), color);
}

/// Tube de `a` à `b`, rayons `ra` puis `rb`, `sides` côtés, bouché aux deux bouts si `caps`.
fn add_tube(
    d: &mut MeshData,
    a: V3,
    b: V3,
    (ra, rb): (f32, f32),
    sides: u32,
    caps: bool,
    c: [f32; 4],
) {
    let w = normalize(sub(b, a));
    let (u, v) = basis(w);
    let ring = |centre: V3, r: f32, i: u32| {
        let t = std::f32::consts::TAU * i as f32 / sides as f32;
        add3(centre, add3(mul(u, r * t.cos()), mul(v, r * t.sin())))
    };
    for i in 0..sides {
        let t = std::f32::consts::TAU * (i as f32 + 0.5) / sides as f32;
        let n = add3(mul(u, t.cos()), mul(v, t.sin()));
        let (a0, a1, b0, b1) = (
            ring(a, ra, i),
            ring(a, ra, i + 1),
            ring(b, rb, i),
            ring(b, rb, i + 1),
        );
        d.push_triangle([a0, a1, b1], n);
        d.push_triangle([a0, b1, b0], n);
        if caps {
            d.push_triangle([b, b0, b1], w);
            d.push_triangle([a, a1, a0], mul(w, -1.0));
        }
    }
    fill(d, c);
}

/// Anneau (pneu, cerceau) de centre `c`, d'axe `axis`, de rayon `r`, en `segments` tubes fins.
fn add_ring(d: &mut MeshData, c: V3, axis: V3, r: f32, thick: f32, segments: u32, col: [f32; 4]) {
    let (u, v) = basis(normalize(axis));
    let at = |i: u32| {
        let t = std::f32::consts::TAU * i as f32 / segments as f32;
        add3(c, add3(mul(u, r * t.cos()), mul(v, r * t.sin())))
    };
    for i in 0..segments {
        add_tube(d, at(i), at(i + 1), (thick, thick), 4, false, col);
    }
}

/// Nombre dans [0, 1) tiré du hash `h` et d'un sel (SplitMix64).
fn rnd(h: u64, salt: u64) -> f32 {
    let mut z = h.wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

// --- Les objets -----------------------------------------------------------------------------------

/// Détail des platanes de la rue dense.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trees {
    /// Pas de platanes : `props.rs` garde ses arbres simples.
    Off,
    /// Haute et Ultra : 44 cartes de feuilles, sans rameaux (environ 40 % de triangles en moins).
    Light,
    /// Cinéma : 72 cartes et deux rameaux par charpentière.
    Full,
}

/// Platane : tronc, charpentières et rameaux, puis le houppier en cartes de feuilles. Les normales
/// des feuilles partent du centre du houppier : il s'éclaire comme un volume, pas carte par carte.
/// `full` : rameaux et 72 cartes ; sinon la version allégée.
/// `grate` : sur un trottoir, une grille de fonte entoure le pied ; pas dans l'herbe.
fn add_plane_tree(
    wood: &mut MeshData,
    leaves: &mut MeshData,
    p: [f32; 2],
    h: u64,
    full: bool,
    grate: bool,
) {
    let height = TREE_H + TREE_H_SPREAD * rnd(h, 1);
    let base = [p[0], 0.0, p[1]];
    let lean = [(rnd(h, 2) - 0.5) * 0.5, 0.0, (rnd(h, 3) - 0.5) * 0.5];
    let fork = add3(add3(base, [0.0, 0.38 * height, 0.0]), lean);
    // Version allégée : moins de facettes sur le tronc, les branches et la grille.
    let (trunk_sides, branch_sides, grate_sides) = if full { (9, 6, 14) } else { (7, 4, 8) };
    add_tube(wood, base, fork, (0.24, 0.17), trunk_sides, true, BARK);
    // Charpentières : 4 ou 5 grosses branches qui montent en biais, deux rameaux chacune.
    let main = 4 + (h % 2) as usize;
    for i in 0..main {
        let az = std::f32::consts::TAU * (i as f32 + 0.3 * rnd(h, 10 + i as u64)) / main as f32;
        let el = 0.85 + 0.3 * rnd(h, 20 + i as u64);
        let dir = [az.cos() * el.cos(), el.sin(), az.sin() * el.cos()];
        let len = 0.30 * height * (0.85 + 0.3 * rnd(h, 30 + i as u64));
        let end = add3(fork, mul(dir, len));
        add_tube(
            wood,
            fork,
            end,
            (0.12, 0.06),
            branch_sides,
            false,
            BARK_LIGHT,
        );
        if !full {
            continue;
        }
        let mid = add3(fork, mul(dir, len * 0.6));
        for (k, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let a2 = az + side * 0.45;
            let e2 = el + 0.2;
            let d2 = [a2.cos() * e2.cos(), e2.sin(), a2.sin() * e2.cos()];
            let l2 = 0.18 * height * (0.8 + 0.4 * rnd(h, 40 + 2 * i as u64 + k as u64));
            add_tube(
                wood,
                mid,
                add3(mid, mul(d2, l2)),
                (0.05, 0.025),
                5,
                false,
                BARK_LIGHT,
            );
        }
    }
    // Houppier : ellipsoïde garni de cartes, plus dense vers la surface.
    let centre = [p[0] + lean[0], 0.68 * height, p[1] + lean[2]];
    let radii = [
        0.31 * height * (0.9 + 0.2 * rnd(h, 4)),
        0.25 * height,
        0.31 * height * (0.9 + 0.2 * rnd(h, 5)),
    ];
    let green = LEAF_GREENS[(h >> 7) as usize % LEAF_GREENS.len()];
    let (cards, card) = if full {
        (LEAF_CARDS, LEAF_CARD)
    } else {
        (LIGHT_LEAF_CARDS, LIGHT_LEAF_CARD)
    };
    for k in 0..cards as u64 {
        let (r1, r2, r3) = (
            rnd(h, 100 + 5 * k),
            rnd(h, 101 + 5 * k),
            rnd(h, 102 + 5 * k),
        );
        let theta = std::f32::consts::TAU * r1;
        let y = 2.0 * r2 - 1.0;
        let ring = (1.0 - y * y).sqrt();
        let unit = [ring * theta.cos(), y, ring * theta.sin()];
        let depth = 0.55 + 0.45 * r3.sqrt();
        let at = add3(
            centre,
            [
                unit[0] * radii[0] * depth,
                unit[1] * radii[1] * depth,
                unit[2] * radii[2] * depth,
            ],
        );
        // Carte tournée au hasard, plutôt face à l'extérieur.
        let facing = normalize(add3(
            unit,
            [rnd(h, 103 + 5 * k) - 0.5, 0.3, rnd(h, 104 + 5 * k) - 0.5],
        ));
        let (u, v) = basis(facing);
        let size = card * (0.75 + 0.5 * rnd(h, 105 + 5 * k));
        let (u, v) = (mul(u, size / 2.0), mul(v, size / 2.0));
        let corners = [
            sub(sub(at, u), v),
            sub(add3(at, u), v),
            add3(add3(at, u), v),
            add3(sub(at, u), v),
        ];
        // Une des quatre grappes de l'atlas.
        let cell = (k % 4) as f32;
        let (u0, v0) = ((cell % 2.0) * 0.5, (cell / 2.0).floor() * 0.5);
        let uvs = [
            [u0, v0 + 0.5],
            [u0 + 0.5, v0 + 0.5],
            [u0 + 0.5, v0],
            [u0, v0],
        ];
        // Plus sombre au cœur du houppier.
        let shade = 0.7 + 0.45 * depth;
        let colour = [green[0] * shade, green[1] * shade, green[2] * shade, 1.0];
        let first = leaves.positions.len() as u32;
        for (c, uv) in corners.into_iter().zip(uvs) {
            let out = sub(c, centre);
            let n = normalize([
                out[0] / radii[0],
                out[1] / radii[1] + 0.35,
                out[2] / radii[2],
            ]);
            leaves.positions.push(c);
            leaves.normals.push(n);
            leaves.uvs.push(uv);
            leaves.colors.push(colour);
        }
        leaves.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    // Grille d'arbre au ras du trottoir.
    if grate {
        add_frustum(
            wood,
            p,
            CURB_H,
            (GRATE_R, GRATE_R, 0.012),
            grate_sides,
            IRON,
        );
    }
}

/// Potelet : fût, bague et tête arrondie.
fn add_bollard(d: &mut MeshData, p: [f32; 2]) {
    let y = CURB_H;
    add_tube(
        d,
        [p[0], y, p[1]],
        [p[0], y + BOLLARD_H, p[1]],
        (0.055, 0.05),
        8,
        false,
        DARK_GREEN,
    );
    add_frustum(
        d,
        p,
        y + BOLLARD_H - 0.12,
        (0.065, 0.065, 0.04),
        8,
        DARK_GREEN,
    );
    add_frustum(d, p, y + BOLLARD_H, (0.05, 0.015, 0.07), 8, DARK_GREEN);
}

/// Corbeille : poteau, cerceau et sac.
fn add_bin(d: &mut MeshData, f: Frame) {
    let p = f.origin;
    let y = CURB_H;
    add_tube(
        d,
        [p[0], y, p[1]],
        [p[0], y + 1.05, p[1]],
        (0.035, 0.035),
        6,
        true,
        DARK_GREEN,
    );
    let hoop = f.at(0.0, 0.24);
    add_ring(
        d,
        [hoop[0], y + 0.86, hoop[1]],
        [0.0, 1.0, 0.0],
        0.21,
        0.014,
        12,
        DARK_GREEN,
    );
    add_frustum(d, hoop, y + 0.40, (0.15, 0.20, 0.46), 10, BAG);
}

/// Horodateur : borne, tête et écran, face au trottoir.
fn add_meter(d: &mut MeshData, f: Frame) {
    let y = CURB_H;
    add_box(
        d,
        f,
        (0.0, 0.0),
        y,
        (0.30, 1.40, 0.22),
        [0.03, 0.035, 0.04, 1.0],
    );
    add_box(
        d,
        f,
        (0.0, 0.0),
        y + 1.15,
        (0.31, 0.22, 0.23),
        [0.10, 0.16, 0.22, 1.0],
    );
    add_box(
        d,
        f,
        (0.0, 0.11),
        y + 0.95,
        (0.17, 0.11, 0.012),
        [0.35, 0.42, 0.36, 1.0],
    );
}

/// Scooter (`x` local : du feu arrière au guidon).
fn add_scooter(d: &mut MeshData, f: Frame, paint: [f32; 4]) {
    let y = CURB_H;
    let at = |x: f32, h: f32, z: f32| {
        let q = f.at(x, z);
        [q[0], y + h, q[1]]
    };
    for x in [-0.62, 0.62] {
        add_tube(
            d,
            at(x, 0.22, -0.055),
            at(x, 0.22, 0.055),
            (0.22, 0.22),
            12,
            true,
            TYRE,
        );
    }
    let seat = [0.02, 0.02, 0.02, 1.0];
    // Coque arrière arrondie, garde-boue et feu.
    add_tube(
        d,
        at(-0.70, 0.52, 0.0),
        at(-0.02, 0.46, 0.0),
        (0.11, 0.19),
        10,
        true,
        paint,
    );
    add_tube(
        d,
        at(-0.05, 0.30, 0.0),
        at(-0.05, 0.62, 0.0),
        (0.15, 0.15),
        8,
        true,
        paint,
    );
    add_box(d, f, (-0.72, 0.0), y + 0.50, (0.03, 0.07, 0.14), SIGN_RED);
    // Selle : longue, un peu relevée derrière.
    add_tube(
        d,
        at(-0.62, 0.68, 0.0),
        at(0.0, 0.64, 0.0),
        (0.10, 0.12),
        8,
        true,
        seat,
    );
    // Plancher où l'on pose les pieds.
    add_box(d, f, (0.17, 0.0), y + 0.26, (0.44, 0.05, 0.34), paint);
    // Tablier et fourche, du plancher au guidon.
    add_tube(
        d,
        at(0.36, 0.28, 0.0),
        at(0.44, 0.90, 0.0),
        (0.17, 0.12),
        8,
        true,
        paint,
    );
    add_tube(
        d,
        at(0.46, 0.80, 0.0),
        at(0.62, 0.24, 0.0),
        (0.035, 0.03),
        6,
        false,
        IRON,
    );
    // Garde-boue avant, phare, guidon et rétroviseurs.
    add_box(d, f, (0.62, 0.0), y + 0.43, (0.34, 0.03, 0.13), paint);
    add_tube(
        d,
        at(0.50, 0.88, 0.0),
        at(0.57, 0.88, 0.0),
        (0.075, 0.065),
        10,
        true,
        [0.85, 0.85, 0.80, 1.0],
    );
    add_tube(
        d,
        at(0.42, 0.88, 0.0),
        at(0.40, 1.02, 0.0),
        (0.05, 0.03),
        6,
        false,
        paint,
    );
    add_tube(
        d,
        at(0.40, 1.02, -0.32),
        at(0.40, 1.02, 0.32),
        (0.016, 0.016),
        6,
        true,
        IRON,
    );
    for side in [-1.0, 1.0] {
        add_tube(
            d,
            at(0.40, 1.02, side * 0.21),
            at(0.45, 1.17, side * 0.29),
            (0.006, 0.006),
            4,
            false,
            IRON,
        );
        add_tube(
            d,
            at(0.44, 1.19, side * 0.30),
            at(0.46, 1.19, side * 0.30),
            (0.05, 0.05),
            8,
            true,
            IRON,
        );
    }
}

/// Vélo : deux roues en anneau, cadre en tubes, selle et guidon.
fn add_bicycle(d: &mut MeshData, f: Frame, paint: [f32; 4]) {
    let y = CURB_H;
    let at = |x: f32, h: f32, z: f32| {
        let q = f.at(x, z);
        [q[0], y + h, q[1]]
    };
    let axis = {
        let z = f.at(0.0, 1.0);
        [z[0] - f.origin[0], 0.0, z[1] - f.origin[1]]
    };
    // Moyeux à 36 cm : la roue (33 cm et le pneu) touche le trottoir sans le traverser.
    let (rear, front) = (at(-0.52, 0.36, 0.0), at(0.52, 0.36, 0.0));
    for c in [rear, front] {
        add_ring(d, c, axis, 0.33, 0.02, 14, TYRE);
        add_tube(
            d,
            sub(c, mul(axis, 0.03)),
            add3(c, mul(axis, 0.03)),
            (0.03, 0.03),
            5,
            true,
            IRON,
        );
    }
    let (crank, seat, head) = (
        at(-0.05, 0.30, 0.0),
        at(-0.18, 0.88, 0.0),
        at(0.40, 0.92, 0.0),
    );
    for (a, b) in [
        (rear, crank),
        (rear, seat),
        (crank, seat),
        (crank, head),
        (seat, head),
        (head, front),
    ] {
        add_tube(d, a, b, (0.018, 0.018), 4, false, paint);
    }
    add_box(
        d,
        f,
        (-0.20, 0.0),
        y + 0.90,
        (0.24, 0.05, 0.11),
        [0.02, 0.02, 0.02, 1.0],
    );
    add_tube(
        d,
        add3(head, [0.0, 0.08, 0.0]),
        head,
        (0.015, 0.015),
        4,
        false,
        IRON,
    );
    add_tube(
        d,
        at(0.42, 1.0, -0.28),
        at(0.42, 1.0, 0.28),
        (0.013, 0.013),
        4,
        true,
        IRON,
    );
}

/// Panneau rond au bout d'un mât, tourné vers `facing` (les voitures qui arrivent).
fn add_sign(d: &mut MeshData, p: [f32; 2], facing: [f32; 2], h: u64) {
    let y = CURB_H;
    add_tube(
        d,
        [p[0], y, p[1]],
        [p[0], y + SIGN_POLE_H + 0.35, p[1]],
        (0.03, 0.03),
        6,
        true,
        POLE_GREY,
    );
    let c = [
        p[0] + facing[0] * 0.04,
        y + SIGN_POLE_H,
        p[1] + facing[1] * 0.04,
    ];
    let n = [facing[0], 0.0, facing[1]];
    let red = h.is_multiple_of(2);
    add_tube(
        d,
        sub(c, mul(n, 0.01)),
        add3(c, mul(n, 0.01)),
        (0.32, 0.32),
        18,
        true,
        if red { SIGN_RED } else { SIGN_BLUE },
    );
    // Barre blanche du sens interdit, flèche blanche (une barre verticale) de l'obligation.
    let f = Frame {
        origin: [c[0], c[2]],
        x: [-facing[1], facing[0]],
        z: facing,
    };
    if red {
        add_box(
            d,
            f,
            (0.0, 0.012),
            c[1] - 0.05,
            (0.42, 0.10, 0.006),
            SIGN_WHITE,
        );
    } else {
        add_box(
            d,
            f,
            (0.0, 0.012),
            c[1] - 0.18,
            (0.07, 0.30, 0.006),
            SIGN_WHITE,
        );
        add_box(
            d,
            f,
            (0.0, 0.012),
            c[1] + 0.06,
            (0.20, 0.07, 0.006),
            SIGN_WHITE,
        );
    }
}

/// Colonne d'affichage : socle, fût couvert d'affiches, dôme et épi.
fn add_column(d: &mut MeshData, p: [f32; 2], h: u64) {
    let y = CURB_H;
    add_frustum(d, p, y, (0.66, 0.62, 0.30), 16, DARK_GREEN);
    add_frustum(d, p, y + 0.30, (0.58, 0.58, 2.10), 16, PAPER);
    for k in 0..3u64 {
        let colour = POSTERS[((h >> (4 * k)) % POSTERS.len() as u64) as usize];
        add_frustum(
            d,
            p,
            y + 0.45 + 0.62 * k as f32,
            (0.585, 0.585, 0.50),
            16,
            colour,
        );
    }
    add_frustum(d, p, y + 2.40, (0.68, 0.68, 0.10), 16, DARK_GREEN);
    add_frustum(d, p, y + 2.50, (0.66, 0.18, 0.55), 16, DARK_GREEN);
    add_frustum(d, p, y + 3.05, (0.10, 0.0, 0.35), 8, DARK_GREEN);
}

// --- Placement ------------------------------------------------------------------------------------

/// Points déjà occupés, rangés par case de 8 m, chacun avec son rayon.
#[derive(Default)]
struct Taken(HashMap<(i32, i32), Vec<([f32; 2], f32)>>);

impl Taken {
    const CELL: f32 = 8.0;

    fn cell(p: [f32; 2]) -> (i32, i32) {
        (
            (p[0] / Self::CELL).floor() as i32,
            (p[1] / Self::CELL).floor() as i32,
        )
    }

    fn add(&mut self, p: [f32; 2], r: f32) {
        self.0.entry(Self::cell(p)).or_default().push((p, r));
    }

    fn free(&self, p: [f32; 2], r: f32) -> bool {
        let (cx, cz) = Self::cell(p);
        (cx - 1..=cx + 1).all(|x| {
            (cz - 1..=cz + 1).all(|z| {
                self.0
                    .get(&(x, z))
                    .is_none_or(|v| v.iter().all(|&(q, rq)| dist(p, q) >= r + rq))
            })
        })
    }
}

/// Un point de bordure : position (côté trottoir, à `off` m du bord de la chaussée), tangente de la
/// rue et direction de la chaussée vers le trottoir.
#[derive(Debug, Clone, Copy)]
struct Curb {
    p: [f32; 2],
    t: [f32; 2],
    out: [f32; 2],
}

/// Point à `s` m du début de `road`, du côté `side` (+1 : droite du sens des points), à `off` m du
/// bord de la chaussée.
fn curb_at(road: &Road, s: f32, side: f32, off: f32) -> Option<Curb> {
    let (q, t) = point_at(&road.points, s)?;
    let out = [t[1] * side, -t[0] * side];
    let k = road.width / 2.0 + off;
    Some(Curb {
        p: [q[0] + out[0] * k, q[1] + out[1] * k],
        t,
        out,
    })
}

/// Longueur d'une polyligne.
fn length(points: &[[f32; 2]]) -> f32 {
    points.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// Toute la rue dense de la map. `trees` : détail des platanes (`Off` : `props.rs` garde ses arbres).
pub fn build(map: &MapFile, kerb: &Kerb, trees: Trees) -> Clutter {
    let blocked = Blocked::new(map);
    let junctions = junctions(&map.graph);
    let mut out = Clutter::default();
    let mut taken = Taken::default();
    let lit: Vec<&Road> = map
        .roads
        .iter()
        .filter(|r| !NO_LAMPS.contains(&r.class.as_str()))
        .collect();
    for (p, _) in lamp_spots(&map.roads, &junctions) {
        taken.add(p, 0.5);
    }
    for &p in map.benches.iter().chain(&map.bus_stops) {
        taken.add(p, 1.8);
    }
    let extra = super::squares::furnish(map, &blocked);
    let tree_list = tree_spots(map, &blocked, &extra.trees);
    // Le mobilier arrachable projette une ombre comme le reste de la rue dense (`spawn_clutter`).
    let shade = trees != Trees::Off;
    for p in extra
        .planters
        .iter()
        .chain(extra.benches.iter().map(|f| &f.origin))
    {
        taken.add(*p, 1.5);
    }
    for k in &extra.kiosks {
        taken.add(k.origin, 2.5);
    }
    for &p in &tree_list {
        taken.add(p, GRATE_R);
    }
    if trees != Trees::Off {
        for &p in &tree_list {
            let c = road_chunk_of(p);
            let mut wood = std::mem::take(out.solid.entry(c).or_default());
            let leaves = out.leaves.entry(c).or_default();
            let full = trees == Trees::Full;
            add_plane_tree(&mut wood, leaves, p, spot_hash(p), full, kerb.raised(p));
            out.solid.insert(c, wood);
            out.solids.push(Solid::round(p, 0.24, 4.0));
            out.counts.trees += 1;
        }
    }
    let near_junction = |p: [f32; 2]| {
        junctions
            .iter()
            .any(|&(j, r)| dist(p, j) < r + JUNCTION_CLEAR)
    };
    let ok = |p: [f32; 2]| !blocked.in_building(p) && !blocked.on_road(p);

    // Potelets et panneaux au début et à la fin de chaque rue qui touche un carrefour.
    for road in &lit {
        if BARE.contains(&road.class.as_str()) {
            continue;
        }
        let len = length(&road.points);
        let rev: Road = Road {
            points: road.points.iter().rev().copied().collect(),
            ..(*road).clone()
        };
        for (end, r) in [
            (road.points[0], *road),
            (road.points[road.points.len() - 1], &rev),
        ] {
            let Some(&(_, rad)) = junctions.iter().find(|&&(j, rad)| dist(end, j) < rad + 0.5)
            else {
                continue;
            };
            for side in [-1.0, 1.0] {
                for k in 0..BOLLARD_ROW {
                    let s = rad + 1.2 + k as f32 * BOLLARD_STEP;
                    if s > len / 2.0 {
                        break;
                    }
                    let Some(c) = curb_at(r, s, side, BOLLARD_OFF) else {
                        continue;
                    };
                    if ok(c.p) && taken.free(c.p, 0.1) {
                        add_bollard(out.solid.entry(road_chunk_of(c.p)).or_default(), c.p);
                        out.solids
                            .push(Solid::round(c.p, 0.065, CURB_H + BOLLARD_H));
                        taken.add(c.p, 0.1);
                        out.counts.bollards += 1;
                    }
                }
            }
            // Panneau à droite de la voie qui part du carrefour, tourné vers qui arrive, juste
            // après la rangée de potelets.
            let h = spot_hash(end) ^ road.id;
            let s = rad + 2.0 + BOLLARD_ROW as f32 * BOLLARD_STEP;
            if h.is_multiple_of(SIGN_ONE_IN)
                && s < len / 2.0
                && let Some(c) = curb_at(r, s, 1.0, SIGN_OFF)
                && ok(c.p)
                && taken.free(c.p, 0.4)
            {
                let facing = [c.t[0], c.t[1]];
                out.pieces.push(Piece::new(
                    PieceKind::Sign,
                    c.p,
                    CURB_H,
                    (0.15, SIGN_POLE_H + 0.35),
                    shade,
                    |d| add_sign(d, c.p, facing, h >> 3),
                ));
                taken.add(c.p, 0.4);
                out.counts.signs += 1;
            }
        }
    }
    // Potelets de part et d'autre des passages piétons.
    for crossing in &map.crossings {
        let best = lit
            .iter()
            .filter(|r| !BARE.contains(&r.class.as_str()))
            .flat_map(|r| r.points.windows(2).map(move |w| (r, w[0], w[1])))
            .map(|(r, a, b)| (project(crossing.pos, a, b).1, r, a, b))
            .min_by(|x, y| x.0.total_cmp(&y.0));
        let Some((d, road, a, b)) = best else {
            continue;
        };
        if d > road.width {
            continue;
        }
        let l = dist(a, b).max(1e-6);
        let t = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        for side in [-1.0f32, 1.0] {
            let out_dir = [t[1] * side, -t[0] * side];
            let k = road.width / 2.0 + BOLLARD_OFF;
            for along_s in [-3.1f32, -1.9, 1.9, 3.1] {
                let p = [
                    crossing.pos[0] + t[0] * along_s + out_dir[0] * k,
                    crossing.pos[1] + t[1] * along_s + out_dir[1] * k,
                ];
                if ok(p) && taken.free(p, 0.1) {
                    add_bollard(out.solid.entry(road_chunk_of(p)).or_default(), p);
                    out.solids.push(Solid::round(p, 0.065, CURB_H + BOLLARD_H));
                    taken.add(p, 0.1);
                    out.counts.bollards += 1;
                }
            }
        }
    }

    // Le long des rues : corbeilles, horodateurs, deux-roues.
    for road in &lit {
        if BARE.contains(&road.class.as_str()) {
            continue;
        }
        for (i, (q, _)) in along(&road.points, BIN_STEP).into_iter().enumerate() {
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            let s = arc_length_at(&road.points, q);
            let Some(c) = curb_at(road, s, side, BIN_OFF) else {
                continue;
            };
            if ok(c.p) && !near_junction(c.p) && taken.free(c.p, 0.35) {
                let f = Frame {
                    origin: c.p,
                    x: c.t,
                    z: c.out,
                };
                out.pieces.push(Piece::new(
                    PieceKind::Bin,
                    f.at(0.0, 0.15),
                    CURB_H,
                    (0.3, 1.05),
                    shade,
                    |d| add_bin(d, f),
                ));
                taken.add(c.p, 0.35);
                out.counts.bins += 1;
            }
        }
        if road.width >= METER_MIN_W {
            for (i, (q, _)) in along(&road.points, METER_STEP).into_iter().enumerate() {
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let s = arc_length_at(&road.points, q) + 9.0;
                let Some(c) = curb_at(road, s, side, METER_OFF) else {
                    continue;
                };
                if ok(c.p) && !near_junction(c.p) && taken.free(c.p, 0.3) {
                    let f = Frame {
                        origin: c.p,
                        x: [-c.out[1], c.out[0]],
                        z: c.out,
                    };
                    out.pieces.push(Piece::new(
                        PieceKind::Meter,
                        c.p,
                        CURB_H,
                        (0.2, 1.4),
                        shade,
                        |d| add_meter(d, f),
                    ));
                    taken.add(c.p, 0.3);
                    out.counts.meters += 1;
                }
            }
        }
        for (i, (q, _)) in along(&road.points, BIKES_STEP).into_iter().enumerate() {
            let s0 = arc_length_at(&road.points, q);
            let h = spot_hash(q) ^ road.id;
            let side = if (h >> 5) & 1 == 0 { -1.0 } else { 1.0 };
            let count = 3 + (h % 3) as usize + (i % 2);
            let spots: Vec<Curb> = (0..count)
                .filter_map(|k| curb_at(road, s0 + k as f32 * BIKES_GAP, side, BIKES_OFF))
                .collect();
            if spots.len() < count
                || !spots
                    .iter()
                    .all(|c| ok(c.p) && !near_junction(c.p) && taken.free(c.p, 0.6))
            {
                continue;
            }
            let scooters = rnd(h, 7) < 0.55;
            for (k, c) in spots.iter().enumerate() {
                // En biais : l'avant vers la rue, pour tenir sur le trottoir.
                let (ca, sa) = (BIKES_ANGLE.cos(), BIKES_ANGLE.sin());
                let x = [c.t[0] * ca - c.out[0] * sa, c.t[1] * ca - c.out[1] * sa];
                let f = Frame {
                    origin: c.p,
                    x,
                    z: [-x[1], x[0]],
                };
                let paint = PAINTS[((h >> (8 + 3 * k)) % PAINTS.len() as u64) as usize];
                out.pieces.push(if scooters {
                    Piece::new(PieceKind::Scooter, c.p, CURB_H, (0.55, 1.1), shade, |d| {
                        add_scooter(d, f, paint)
                    })
                    .headed(x)
                } else {
                    Piece::new(PieceKind::Bicycle, c.p, CURB_H, (0.5, 1.05), shade, |d| {
                        add_bicycle(d, f, paint)
                    })
                    .headed(x)
                });
                taken.add(c.p, 0.6);
                out.counts.two_wheelers += 1;
            }
        }
    }

    // Colonnes d'affichage près d'un carrefour sur quelques-uns.
    for &(j, rad) in &junctions {
        let h = spot_hash(j);
        if !h.is_multiple_of(COLUMN_ONE_IN) {
            continue;
        }
        let side = if (h >> 4) & 1 == 0 { -1.0 } else { 1.0 };
        // Le premier coin libre, en essayant chaque rue qui part du carrefour et ses deux côtés.
        let spot = lit
            .iter()
            .filter_map(|r| {
                let (first, last) = (r.points[0], r.points[r.points.len() - 1]);
                let len = length(&r.points);
                let s = if dist(first, j) < rad + 0.5 {
                    rad + 4.5
                } else if dist(last, j) < rad + 0.5 {
                    len - rad - 4.5
                } else {
                    return None;
                };
                (s > 0.0 && s < len).then_some((r, s))
            })
            .flat_map(|(r, s)| [side, -side].map(|sd| curb_at(r, s, sd, COLUMN_OFF)))
            .flatten()
            .find(|c| ok(c.p) && taken.free(c.p, 0.9));
        if let Some(c) = spot {
            add_column(
                out.solid.entry(road_chunk_of(c.p)).or_default(),
                c.p,
                h >> 6,
            );
            out.solids.push(Solid::round(c.p, 0.66, CURB_H + 3.4));
            taken.add(c.p, 0.9);
            out.counts.columns += 1;
        }
    }
    out
}

/// Abscisse curviligne (m depuis le début) du point de la polyligne le plus proche de `q`.
fn arc_length_at(points: &[[f32; 2]], q: [f32; 2]) -> f32 {
    let mut best = (f32::MAX, 0.0);
    let mut s = 0.0;
    for w in points.windows(2) {
        let (c, d) = project(q, w[0], w[1]);
        if d < best.0 {
            best = (d, s + dist(w[0], c));
        }
        s += dist(w[0], w[1]);
    }
    best.1
}

/// Atlas des feuilles : 2 × 2 grappes de feuilles (alpha 255 dans les feuilles, 0 entre elles),
/// en sRGB clair (la couleur de sommet donne le vert), avec ses niveaux de mipmap.
pub const LEAF_ATLAS: usize = 512;
const LEAVES_PER_CLUSTER: u64 = 220;

pub fn leaf_atlas() -> (Vec<u8>, u32) {
    let s = LEAF_ATLAS;
    let mut px = vec![0u8; s * s * 4];
    let half = s / 2;
    for cell in 0..4u64 {
        let (ox, oy) = ((cell % 2) as usize * half, (cell / 2) as usize * half);
        for k in 0..LEAVES_PER_CLUSTER {
            let h = cell * 7919 + k;
            // Plus dense au centre de la grappe.
            let r = 0.40 * rnd(h, 1).sqrt() * half as f32;
            let a = std::f32::consts::TAU * rnd(h, 2);
            let (cx, cy) = (
                half as f32 / 2.0 + r * a.cos(),
                half as f32 / 2.0 + r * a.sin(),
            );
            let rot = std::f32::consts::TAU * rnd(h, 3);
            let (len, wid) = (12.0 + 8.0 * rnd(h, 4), 7.0 + 4.0 * rnd(h, 5));
            let tone = 0.70 + 0.35 * rnd(h, 6);
            let (c, sn) = (rot.cos(), rot.sin());
            let reach = len.ceil() as i32 + 1;
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let (x, y) = (dx as f32, dy as f32);
                    let (lx, ly) = (x * c + y * sn, -x * sn + y * c);
                    if (lx / len).powi(2) + (ly / wid).powi(2) > 1.0 {
                        continue;
                    }
                    let (gx, gy) = ((cx + x) as i32, (cy + y) as i32);
                    if gx < 0 || gy < 0 || gx >= half as i32 || gy >= half as i32 {
                        continue;
                    }
                    let i = ((oy + gy as usize) * s + ox + gx as usize) * 4;
                    // Nervure centrale un peu plus claire, bord plus sombre.
                    let edge = 1.0 - 0.25 * ((lx / len).powi(2) + (ly / wid).powi(2));
                    let vein = if ly.abs() < 0.8 { 1.12 } else { 1.0 };
                    let v = (tone * edge * vein * 235.0).clamp(0.0, 255.0) as u8;
                    px[i..i + 4].copy_from_slice(&[v, v, (v as f32 * 0.85) as u8, 255]);
                }
            }
        }
    }
    mip_chain(px, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(points: Vec<[f32; 2]>, width: f32) -> Road {
        Road {
            id: 7,
            nodes: Vec::new(),
            points,
            class: "residential".into(),
            name: None,
            oneway: false,
            width,
        }
    }

    #[test]
    fn curb_points_sit_on_the_sidewalk_side() {
        let r = road(vec![[0.0, 0.0], [100.0, 0.0]], 8.0);
        let right = curb_at(&r, 30.0, 1.0, 0.5).expect("point");
        let left = curb_at(&r, 30.0, -1.0, 0.5).expect("point");
        assert!((right.p[0] - 30.0).abs() < 1e-4 && (left.p[0] - 30.0).abs() < 1e-4);
        assert!((right.p[1].abs() - 4.5).abs() < 1e-4 && (left.p[1].abs() - 4.5).abs() < 1e-4);
        assert!(right.p[1] * left.p[1] < 0.0, "un de chaque côté");
        // `out` va de la chaussée vers le trottoir.
        assert!(right.out[1] * right.p[1] > 0.0);
        assert!(curb_at(&r, 130.0, 1.0, 0.5).is_none());
        assert!((arc_length_at(&r.points, [42.0, 3.0]) - 42.0).abs() < 1e-4);
    }

    #[test]
    fn taken_spots_keep_their_distance() {
        let mut t = Taken::default();
        t.add([0.0, 0.0], 0.5);
        assert!(!t.free([0.6, 0.0], 0.2));
        assert!(t.free([0.8, 0.0], 0.2));
        // D'une case à l'autre aussi.
        t.add([7.9, 7.9], 0.5);
        assert!(!t.free([8.1, 8.1], 0.3));
    }

    #[test]
    fn tube_normals_point_away_from_the_axis() {
        let mut d = MeshData::default();
        add_tube(
            &mut d,
            [0.0, 0.0, 0.0],
            [0.0, 2.0, 0.0],
            (0.3, 0.2),
            8,
            false,
            IRON,
        );
        assert_eq!(d.colors.len(), d.positions.len());
        for (p, n) in d.positions.iter().zip(&d.normals) {
            let radial = [p[0], 0.0, p[2]];
            assert!(radial[0] * n[0] + radial[2] * n[2] > 0.0, "{p:?} {n:?}");
        }
        let mut ring = MeshData::default();
        add_ring(
            &mut ring,
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            0.33,
            0.02,
            14,
            TYRE,
        );
        assert!(
            ring.positions
                .iter()
                .all(|p| (p[1] - 1.0).hypot(p[2]) < 0.36)
        );
    }

    #[test]
    fn plane_tree_has_a_trunk_a_crown_and_a_grate() {
        let (mut wood, mut leaves) = (MeshData::default(), MeshData::default());
        add_plane_tree(&mut wood, &mut leaves, [10.0, 20.0], 12345, true, true);
        assert_eq!(leaves.positions.len(), 4 * LEAF_CARDS);
        // La version allégée garde le même houppier avec moins de triangles.
        let (mut wood_l, mut leaves_l) = (MeshData::default(), MeshData::default());
        add_plane_tree(&mut wood_l, &mut leaves_l, [10.0, 20.0], 12345, false, true);
        assert_eq!(leaves_l.positions.len(), 4 * LIGHT_LEAF_CARDS);
        let tris = |w: &MeshData, l: &MeshData| (w.indices.len() + l.indices.len()) / 3;
        let (full, light) = (tris(&wood, &leaves), tris(&wood_l, &leaves_l));
        assert!(
            light * 10 < full * 7,
            "allégé : {light} triangles, complet : {full}"
        );
        let reach = |l: &MeshData| {
            l.positions
                .iter()
                .map(|p| dist([p[0], p[2]], [10.0, 20.0]))
                .fold(0.0f32, f32::max)
        };
        assert!(
            reach(&leaves_l) > reach(&leaves) * 0.9,
            "même largeur de houppier"
        );
        assert_eq!(leaves.uvs.len(), leaves.positions.len());
        assert_eq!(leaves.colors.len(), leaves.positions.len());
        let top = leaves.positions.iter().map(|p| p[1]).fold(0.0f32, f32::max);
        let low = leaves
            .positions
            .iter()
            .map(|p| p[1])
            .fold(f32::MAX, f32::min);
        assert!(
            top > TREE_H * 0.8 && top < (TREE_H + TREE_H_SPREAD) * 1.1,
            "{top}"
        );
        assert!(
            low > 2.5,
            "le houppier ne descend pas sur le trottoir ({low})"
        );
        // Les normales des feuilles sont unitaires et plutôt tournées vers le haut en haut.
        for n in &leaves.normals {
            assert!((n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0).abs() < 1e-3);
        }
        assert!(wood.positions.iter().any(|p| p[1] < 0.05), "tronc au sol");
        assert!(
            wood.positions
                .iter()
                .any(|p| (p[1] - CURB_H - 0.012).abs() < 1e-4
                    && dist([p[0], p[2]], [10.0, 20.0]) > GRATE_R - 0.05),
            "grille au ras du trottoir"
        );
    }

    #[test]
    fn street_objects_stay_on_the_ground_and_compact() {
        let f = Frame {
            origin: [0.0, 0.0],
            x: [1.0, 0.0],
            z: [0.0, 1.0],
        };
        let mut d = MeshData::default();
        add_bin(&mut d, f);
        add_meter(&mut d, f);
        add_scooter(&mut d, f, PAINTS[0]);
        add_bicycle(&mut d, f, PAINTS[1]);
        add_bollard(&mut d, [0.0, 0.0]);
        add_sign(&mut d, [0.0, 0.0], [0.0, 1.0], 3);
        add_column(&mut d, [0.0, 0.0], 9);
        assert_eq!(d.colors.len(), d.positions.len());
        for p in &d.positions {
            assert!(p[1] >= CURB_H - 1e-3 && p[1] < 3.6, "{p:?}");
            assert!(p[0].abs() < 1.2 && p[2].abs() < 1.2, "{p:?}");
        }
    }

    #[test]
    fn real_map_gets_a_dense_street() {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let map: MapFile = serde_json::from_str(&text).expect("map lisible");
        let kerb = Kerb::default();
        let c = build(&map, &kerb, Trees::Full);
        let n = c.counts;
        assert!(n.trees > 50 && n.bollards > 100 && n.bins > 50, "{n:?}");
        assert!(
            n.two_wheelers > 20 && n.signs > 20 && n.columns > 3,
            "{n:?}"
        );
        let tris = |m: &HashMap<(i32, i32), MeshData>| -> usize {
            m.values().map(|d| d.indices.len() / 3).sum()
        };
        // Tout ce qui est posé est soit en dur, soit arrachable.
        assert_eq!(c.solids.len(), n.trees + n.bollards + n.columns);
        assert_eq!(c.pieces.len(), n.bins + n.meters + n.two_wheelers + n.signs);
        assert!(c.pieces.iter().all(|p| !p.mesh.is_empty()));
        let (solid, leaves) = (tris(&c.solid), tris(&c.leaves));
        assert!(
            solid < 3_500_000 && leaves < 1_600_000,
            "{solid} pleins, {leaves} feuilles"
        );
        // Sans platanes, aucune feuille.
        let bare = build(&map, &kerb, Trees::Off);
        assert!(bare.leaves.values().all(MeshData::is_empty));
        println!(
            "rue dense : {solid} pleins, {leaves} feuilles ; sans platanes {} pleins, {:?}",
            tris(&bare.solid),
            bare.counts
        );
    }

    #[test]
    fn leaf_atlas_has_leaves_and_gaps() {
        let (data, levels) = leaf_atlas();
        assert_eq!(levels, LEAF_ATLAS.ilog2() + 1);
        let top = &data[..LEAF_ATLAS * LEAF_ATLAS * 4];
        let opaque = top.chunks(4).filter(|p| p[3] == 255).count();
        let share = opaque as f32 / (LEAF_ATLAS * LEAF_ATLAS) as f32;
        assert!(share > 0.2 && share < 0.8, "part de feuilles {share}");
        // Coins des grappes : vides.
        assert_eq!(top[3], 0);
    }
}
