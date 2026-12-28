//! Intérieur de l'aérogare : on y entre à pied par la façade sud, on la traverse et on ressort au
//! nord, sur le tarmac. Pas d'écran de chargement : le hall est à sa place dans le monde.
//!
//! Repère local : origine au centre du bâtiment, X vers l'est, Z vers le sud (l'esplanade).
//!
//! - côté ville (z > 2) : bagages à l'ouest, enregistrement au centre, restauration à l'est ;
//! - contrôle de sûreté au milieu de la cloison ;
//! - côté pistes (z < 2) : boutiques, puis quatre salles d'embarquement et leurs portes ;
//! - au-dessus du côté pistes, tout un étage (`upper`) : passerelles, salles, boutiques, salons.

mod upper;

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use avian3d::prelude::*;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use mapgen::airfield::{self as plan, AirfieldProfile, Block, Names};

use super::checkpoint::{self, PortalLight, Tray};
use super::{Paints, levels, models, profile};
use crate::combat::model::WeaponKind;
use crate::core::GameLayer;
use crate::interior::Decorator;
use crate::interior::furniture::{self as furn, BLACK, Goods, STEEL, WALNUT, WHITE};
use crate::interior::print::{self, Floor};
use crate::interior::set::{P3, Rgb, Set, Skin, shade};
use crate::map::{LodCell, LodKind, MeshData, to_mesh};
use crate::npc::extras::{Role, Stage};
use crate::npc::{Post, Posts};
use crate::player::rig::look::Look;
use crate::player::rig::pose::Act;

/// Au-delà de cette distance (m) du bâtiment, mobilier et lampes sont cachés.
const SHOW_DIST: f32 = 190.0;
/// Lampes du hall : puissance (lm), portée (m) et hauteur (m).
const LAMP_POWER: f32 = 2_600_000.0;
const LAMP_REACH: f32 = 38.0;
const LAMP_Y: f32 = 9.0;
/// Vitesse du tapis à bagages (m/s).
const BELT_SPEED: f32 = 0.55;

/// Demi-dimensions du bâtiment (m).
pub(super) const HX: f32 = (plan::TERMINAL[2] - plan::TERMINAL[0]) / 2.0;
pub(super) const HZ: f32 = (plan::TERMINAL[3] - plan::TERMINAL[1]) / 2.0;
pub(super) const CENTER: [f32; 2] = [
    (plan::TERMINAL[0] + plan::TERMINAL[2]) / 2.0,
    (plan::TERMINAL[1] + plan::TERMINAL[3]) / 2.0,
];
/// Haut des vitres droites ; au-dessus, elles suivent l'ondulation du toit.
const EAVES: f32 = 14.2;
/// Portes de la façade sud (x), et leur largeur et hauteur.
pub const DOORS: [f32; 4] = [-104.0, -26.0, 52.0, 130.0];
const DOOR_W: f32 = 3.2;
/// Largeur de l'entrée d'une passerelle, à l'étage (m).
const BRIDGE_W: f32 = 3.2;
const DOOR_H: f32 = 2.9;
/// Cloison entre le côté ville et le côté pistes, et ses deux passages.
pub(super) const SPLIT_Z: f32 = 2.0;
const SPLIT_H: f32 = 4.6;
pub(super) const SECURITY: [f32; 2] = [-40.0, -12.0];
pub(super) const WAY_OUT: [f32; 2] = [50.0, 58.0];
/// Files du contrôle : position (x) du portique de chacune.
pub(super) const PORTALS: [f32; 5] = [-36.4, -30.8, -25.2, -19.6, -14.0];
pub(super) const PORTAL_Z: f32 = 1.0;
/// Devant la consigne à armes, dans le hall, juste avant le contrôle.
pub(super) const LOCKER: [f32; 2] = [-46.0, 3.9];
/// Allées des passants : côté ville, côté pistes, esplanade.
const HALL_Z: f32 = 16.0;
const CONCOURSE_Z: f32 = -8.6;
const FORECOURT_Z: f32 = 29.5;
/// Profondeur des boutiques, dos à la cloison.
const SHOP_D: f32 = 6.0;
/// Hauteur des boutiques : sous la dalle de l'étage côté pistes, plus haut dans le hall.
const SHOP_H: f32 = 2.7;
const HALL_SHOP_H: f32 = 3.7;
/// Tapis à bagages : milieu, demi-longueur droite, rayon des virages.
const CAROUSELS: [[f32; 2]; 2] = [[-131.0, 8.6], [-131.0, 20.0]];
const BELT_HALF: f32 = 6.0;
const BELT_R: f32 = 1.5;
/// Îlots d'enregistrement : milieu (x), et comptoirs de chacun.
const CHECK_IN: [f32; 2] = [-68.0, 14.0];
const DESKS: usize = 7;
const DESK_STEP: f32 = 6.0;
const DESK_Z: f32 = 6.2;

const PLASTER: Rgb = [0.86, 0.87, 0.88];
const NAVY: Rgb = [0.10, 0.16, 0.27];
const SIGN: Rgb = [0.09, 0.10, 0.12];
const AMBER: Rgb = [1.25, 0.92, 0.30];
const PALE_GLOW: Rgb = [1.3, 1.32, 1.35];
const GREEN: Rgb = [0.25, 1.2, 0.45];
const PADDING: Rgb = [0.13, 0.15, 0.19];

/// Porte d'embarquement côté tarmac (x), à côté de chaque avion.
fn gate_door(i: usize) -> f32 {
    plan::GATES[i] - CENTER[0] + 6.0
}

/// Dessous du toit ondulé (voir `site::airport`), à `x` m du centre.
pub fn roof_y(x: f32) -> f32 {
    let t = (x + HX) / (2.0 * HX);
    plan::TERMINAL_H - 2.4 + 1.9 * (t * PI * 5.0).sin().abs()
}

/// Ce point du monde est-il sous le toit de l'aérogare ?
pub(super) fn covers(p: &AirfieldProfile, at: Vec2) -> bool {
    let [u0, v0, u1, v1] = plan::TERMINAL;
    // Le toit déborde sur l'esplanade, où se trouve l'auvent.
    let roof: Block = [u0, v0, u1, v1 + 8.0];
    p.rect(roof).contains(at.into())
}

fn world(p: &AirfieldProfile, x: f32, z: f32) -> Vec2 {
    p.at([CENTER[0] + x, CENTER[1] + z]).into()
}

// --- Textes ---------------------------------------------------------------------------------

/// Texte lumineux ou peint, face vers +Z ; `at` : milieu bas. Un quad par suite de points allumés.
fn text(s: &mut Set, skin: Skin, at: P3, height: f32, line: &str, color: Rgb) {
    let px = height / 7.0;
    let width = (line.chars().count() as f32 * 6.0 - 1.0) * px;
    for (i, ch) in line.chars().enumerate() {
        let rows = match ch {
            ':' => [0, 4, 4, 0, 4, 4, 0],
            _ => crate::map::shops::glyph(ch),
        };
        for (row, bits) in rows.into_iter().enumerate() {
            let lit = |col: usize| col < 5 && bits >> (4 - col) & 1 == 1;
            let mut col = 0;
            while col < 5 {
                let from = col;
                while lit(col) {
                    col += 1;
                }
                if col > from {
                    let x = |c: usize| at[0] + (i * 6 + c) as f32 * px - width / 2.0;
                    let y1 = at[1] + height - row as f32 * px;
                    let (x0, x1, y0) = (x(from), x(col), y1 - px);
                    let z = at[2];
                    s.face(
                        skin,
                        [[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]],
                        [0.0, 0.0, 1.0],
                        color,
                    );
                }
                col += 1;
            }
        }
    }
}

/// Panneau suspendu à `ceiling` m, lisible des deux côtés ; `y` : bas du panneau.
fn hanging(s: &mut Set, x: f32, y: f32, z: f32, line: &str, ceiling: f32) {
    let w = line.chars().count() as f32 * 0.32 + 0.7;
    s.at([x, 0.0, z], 0.0, |s| {
        s.cube(Skin::Satin, [0.0, y, 0.0], [w, 0.72, 0.12], SIGN);
        for side in [-w * 0.4, w * 0.4] {
            s.bar(
                Skin::Metal,
                [side, y + 0.72, 0.0],
                [side, ceiling.max(y + 0.73), 0.0],
                0.015,
                STEEL,
            );
        }
        for yaw in [0.0, PI] {
            s.at([0.0; 3], yaw, |s| {
                text(s, Skin::Glow, [0.0, y + 0.19, 0.065], 0.36, line, AMBER)
            });
        }
    });
}

/// Tableau des vols, face vers +Z ; `at` : milieu bas.
fn board(s: &mut Set, at: P3, title: &str, names: &Names, first: usize) {
    const ROWS: usize = 7;
    let (w, h) = (13.0, 4.0);
    s.at(at, 0.0, |s| {
        s.cube(Skin::Satin, [0.0; 3], [w, h, 0.25], BLACK);
        text(s, Skin::Glow, [0.0, h - 0.62, 0.13], 0.42, title, PALE_GLOW);
        for k in 0..ROWS {
            let n = first + k;
            let y = h - 1.12 - k as f32 * 0.42;
            if k % 2 == 0 {
                s.cube(
                    Skin::Satin,
                    [0.0, y - 0.07, 0.12],
                    [w - 0.3, 0.40, 0.02],
                    [0.11, 0.12, 0.15],
                );
            }
            let time = format!("{:02}:{:02}", 6 + n * 17 % 16, n * 25 % 60);
            let city = match names.flights.as_slice() {
                [] => "",
                all => all[n % all.len()].as_str(),
            };
            let airline = &names.airlines[n % names.airlines.len()].0;
            let code: String = airline.chars().take(2).collect();
            let late = n % 5 == 3;
            let cells: [(f32, String, Rgb); 5] = [
                (-5.4, time, AMBER),
                (-2.2, city.to_string(), PALE_GLOW),
                (1.35, format!("{code}{}", 210 + n * 37), PALE_GLOW),
                (3.2, format!("{}", 1 + n % plan::GATES.len()), AMBER),
                if late {
                    (5.0, "RETARD".into(), [1.4, 0.35, 0.2])
                } else {
                    (5.0, "A L HEURE".into(), GREEN)
                },
            ];
            for (x, line, color) in cells {
                text(s, Skin::Glow, [x, y, 0.14], 0.26, &line, color);
            }
        }
    });
}

// --- Bâtiment -------------------------------------------------------------------------------

/// Murs vitrés, montants et portes. Visible de loin : c'est la façade de l'aérogare.
/// Ses volumes pleins servent au joueur, aux voitures et aux avions.
pub fn shell() -> Set {
    let mut s = Set::new(7);
    let north: Vec<f32> = (0..plan::GATES.len()).map(gate_door).collect();
    s.at([0.0, 0.0, HZ - 0.3], 0.0, |s| facade(s, HX, &DOORS, &[]));
    // Tourné d'un demi-tour, X change de signe. À l'étage : l'entrée des passerelles.
    let mirrored: Vec<f32> = north.iter().map(|x| -x).collect();
    let bridges: Vec<f32> = (0..plan::GATES.len())
        .map(|i| CENTER[0] - levels::arm(i))
        .collect();
    s.at([0.0, 0.0, -HZ + 0.3], PI, |s| {
        facade(s, HX, &mirrored, &bridges)
    });
    for (x, yaw) in [(HX - 0.3, FRAC_PI_2), (-HX + 0.3, -FRAC_PI_2)] {
        s.at([x, 0.0, 0.0], yaw, |s| facade(s, HZ, &[], &[]));
    }
    // Le toit, pour la caméra et pour ce qui vole.
    s.solid([-HX, EAVES, -HZ], [HX, plan::TERMINAL_H, HZ]);
    for x in DOORS {
        bollards(&mut s, x, HZ + 1.6);
    }
    for x in north {
        bollards(&mut s, x, -HZ - 1.6);
    }
    s
}

/// Deux bornes devant une porte : un piéton passe, une voiture non.
fn bollards(s: &mut Set, x: f32, z: f32) {
    for dx in [-0.65, 0.65] {
        s.tube(Skin::Metal, [x + dx, 0.0, z], 0.10, 0.95, STEEL);
        s.tube(Skin::Glow, [x + dx, 0.95, z], 0.09, 0.03, AMBER);
        s.solid([x + dx - 0.1, 0.0, z - 0.1], [x + dx + 0.1, 1.0, z + 0.1]);
    }
}

/// Un pan de façade de `2 × half` m, extérieur vers +Z, ouvert aux portes `doors` et, à l'étage,
/// aux passerelles `bridges`.
fn facade(s: &mut Set, half: f32, doors: &[f32], bridges: &[f32]) {
    const BAY: f32 = 5.0;
    let wavy = half > HZ + 1.0;
    let mut doors: Vec<f32> = doors.to_vec();
    doors.sort_by(f32::total_cmp);
    // Vitrage d'un seul tenant entre deux portes.
    let mut from = -half;
    for edge in doors.iter().copied().chain([f32::INFINITY]) {
        let to = (edge - DOOR_W / 2.0).min(half);
        s.slab(
            Skin::Satin,
            [from, 0.0, -0.12],
            [to, 0.32, 0.12],
            [0.36, 0.38, 0.41],
        );
        s.slab(
            Skin::Glass,
            [from, 0.32, -0.02],
            [to, DOOR_H, 0.02],
            furn::GLASS,
        );
        s.solid([from, 0.0, -0.15], [to, DOOR_H, 0.15]);
        from = to + DOOR_W;
    }
    // Vitrage au-dessus des portes, percé à l'étage là où arrive une passerelle.
    let mut bridges: Vec<f32> = bridges.to_vec();
    bridges.sort_by(f32::total_cmp);
    let (low, high) = (levels::FLOOR_Y, levels::FLOOR_Y + levels::BRIDGE_H);
    let mut from = -half;
    for edge in bridges.iter().copied().chain([f32::INFINITY]) {
        let to = (edge - BRIDGE_W / 2.0).min(half);
        s.slab(
            Skin::Glass,
            [from, DOOR_H, -0.02],
            [to, EAVES, 0.02],
            furn::GLASS,
        );
        s.solid([from, DOOR_H, -0.15], [to, EAVES, 0.15]);
        if edge.is_finite() {
            let (x0, x1) = (to, to + BRIDGE_W);
            // Le seuil reste sous les pieds : un bord à hauteur du plancher accroche.
            for (y0, y1, solid) in [(DOOR_H, low, low - 0.3), (high, EAVES, EAVES)] {
                s.slab(Skin::Glass, [x0, y0, -0.02], [x1, y1, 0.02], furn::GLASS);
                s.solid([x0, y0, -0.15], [x1, solid, 0.15]);
            }
            // Cadre de l'ouverture.
            for x in [x0, x1] {
                s.slab(
                    Skin::Metal,
                    [x - 0.08, low, -0.2],
                    [x + 0.08, high, 0.2],
                    STEEL,
                );
            }
            s.slab(Skin::Metal, [x0, high - 0.12, -0.2], [x1, high, 0.2], STEEL);
            s.slab(Skin::Metal, [x0, low - 0.1, -0.2], [x1, low, 0.2], STEEL);
        }
        from = to + BRIDGE_W;
    }
    // Traverses, puis montants (sauf en travers d'une porte).
    for (y, t) in [(DOOR_H, 0.16), (6.4, 0.10), (10.2, 0.10), (EAVES, 0.16)] {
        s.slab(Skin::Satin, [-half, y, -0.09], [half, y + t, 0.09], PLASTER);
    }
    let n = (2.0 * half / BAY).round() as usize;
    for i in 0..=n {
        let x = -half + BAY * i as f32;
        let blocked = doors.iter().any(|d| (d - x).abs() < DOOR_W / 2.0 + 0.1);
        let y0 = if blocked { DOOR_H } else { 0.0 };
        let top = if wavy { roof_y(x) } else { EAVES + 0.4 };
        // Un montant ne traverse pas l'entrée d'une passerelle.
        let opening = bridges.iter().any(|b| (b - x).abs() < BRIDGE_W / 2.0 + 0.1);
        let spans = if opening {
            vec![
                (y0, levels::FLOOR_Y - 0.1),
                (levels::FLOOR_Y + levels::BRIDGE_H, top),
            ]
        } else {
            vec![(y0, top)]
        };
        for (lo, hi) in spans {
            s.slab(
                Skin::Satin,
                [x - 0.09, lo, -0.16],
                [x + 0.09, hi, 0.16],
                PLASTER,
            );
        }
        if wavy && i < n {
            // Imposte sous l'ondulation du toit.
            let mid = roof_y(x + BAY / 2.0) - 0.1;
            s.slab(
                Skin::Glass,
                [x, EAVES, -0.02],
                [x + BAY, mid, 0.02],
                furn::GLASS,
            );
        }
    }
    // Portes coulissantes, ouvertes : vantaux rangés de part et d'autre, cadre, bandeau.
    for d in doors {
        for side in [-1.0_f32, 1.0] {
            let x = d + side * DOOR_W / 2.0;
            s.slab(
                Skin::Metal,
                [x - 0.07, 0.0, -0.18],
                [x + 0.07, DOOR_H, 0.18],
                STEEL,
            );
            let leaf = d + side * (DOOR_W / 2.0 + 0.8);
            s.cube(
                Skin::Glass,
                [leaf, 0.05, 0.18],
                [1.5, DOOR_H - 0.15, 0.03],
                furn::GLASS,
            );
            s.cube(
                Skin::Satin,
                [leaf, 1.05, 0.20],
                [1.4, 0.09, 0.01],
                [0.85, 0.35, 0.12],
            );
        }
        s.cube(
            Skin::Satin,
            [d, DOOR_H, 0.0],
            [DOOR_W + 0.5, 0.34, 0.42],
            SIGN,
        );
        for z in [0.0, PI] {
            s.at([d, DOOR_H + 0.07, 0.0], z, |s| {
                s.cube(Skin::Glow, [0.0, 0.0, 0.213], [1.3, 0.05, 0.006], GREEN)
            });
        }
    }
}

// --- Aménagement ----------------------------------------------------------------------------

/// Tout ce qui est sous le toit. Les volumes pleins arrêtent le joueur et guident les passants.
pub fn interior(names: &Names) -> Set {
    let mut s = Set::new(20_231);
    structure(&mut s);
    check_in(&mut s, names);
    security(&mut s);
    baggage(&mut s, names);
    food_court(&mut s);
    shops(&mut s);
    for i in 0..plan::GATES.len() {
        gate(&mut s, i, names);
    }
    upper::escalators(&mut s);
    signs(&mut s, names);
    s
}

/// Rectangle du plan, dans le repère local de l'aérogare : `[x0, z0, x1, z1]`.
fn local(b: Block) -> Block {
    [
        b[0] - CENTER[0],
        b[1] - CENTER[1],
        b[2] - CENTER[0],
        b[3] - CENTER[1],
    ]
}

/// Garde-corps vitré de `a` à `b` (au sol du repère, hauteur `y`), et son volume bloquant.
fn railing(s: &mut Set, a: [f32; 2], b: [f32; 2], y: f32) {
    let (lo, hi) = (
        [a[0].min(b[0]), a[1].min(b[1])],
        [a[0].max(b[0]), a[1].max(b[1])],
    );
    let t = 0.04;
    s.slab(
        Skin::Glass,
        [lo[0] - t, y, lo[1] - t],
        [hi[0] + t, y + 1.0, hi[1] + t],
        furn::GLASS,
    );
    s.slab(
        Skin::Metal,
        [lo[0] - 0.05, y + 1.0, lo[1] - 0.05],
        [hi[0] + 0.05, y + 1.08, hi[1] + 0.05],
        STEEL,
    );
    s.solid(
        [lo[0] - 0.1, y, lo[1] - 0.1],
        [hi[0] + 0.1, y + 1.2, hi[1] + 0.1],
    );
}

/// Piliers, cloison, rampes lumineuses.
fn structure(s: &mut Set) {
    for i in 0..9 {
        let x = -120.0 + 30.0 * i as f32;
        for z in [12.0, -12.2] {
            s.tube(Skin::Satin, [x, 0.0, z], 0.34, EAVES - 3.0, WHITE);
            s.lathe(
                Skin::Metal,
                [x, 0.0, z],
                &[(0.42, 0.0), (0.42, 0.25), (0.34, 0.27)],
                16,
                STEEL,
            );
            s.solid([x - 0.34, 0.0, z - 0.34], [x + 0.34, EAVES, z + 0.34]);
            // Les branches portent le toit.
            for (dx, dz) in [(5.0_f32, 3.5_f32), (-5.0, 3.5), (5.0, -3.5), (-5.0, -3.5)] {
                let top = roof_y(x + dx) - 0.15;
                s.bar(
                    Skin::Satin,
                    [x, EAVES - 3.2, z],
                    [x + dx, top, z + dz],
                    0.14,
                    WHITE,
                );
            }
        }
    }
    let mut from = -HX + 0.3;
    for (a, b) in [
        (SECURITY[0], SECURITY[1]),
        (WAY_OUT[0], WAY_OUT[1]),
        (HX - 0.3, f32::INFINITY),
    ] {
        s.slab(
            Skin::Matte,
            [from, 0.0, SPLIT_Z - 0.15],
            [a, SPLIT_H, SPLIT_Z + 0.15],
            PLASTER,
        );
        for (y, t, c) in [(0.0, 0.18, SIGN), (SPLIT_H, 0.10, STEEL)] {
            s.slab(
                Skin::Satin,
                [from, y, SPLIT_Z - 0.18],
                [a, y + t, SPLIT_Z + 0.18],
                c,
            );
        }
        s.solid([from, 0.0, SPLIT_Z - 0.15], [a, SPLIT_H, SPLIT_Z + 0.15]);
        from = b;
    }
    // Rampes suspendues.
    for i in 0..20 {
        let x = -142.5 + 15.0 * i as f32;
        for z in [-18.5, -6.0, 7.5, 19.5] {
            let y = 9.6;
            s.cube(Skin::Satin, [x, y, z], [9.0, 0.14, 0.34], WHITE);
            s.cube(
                Skin::Glow,
                [x, y - 0.02, z],
                [8.8, 0.02, 0.26],
                [1.75, 1.72, 1.62],
            );
            for dx in [-4.0, 4.0] {
                s.bar(
                    Skin::Metal,
                    [x + dx, y + 0.14, z],
                    [x + dx, roof_y(x + dx) - 0.15, z],
                    0.012,
                    STEEL,
                );
            }
        }
    }
}

/// Position (x) du comptoir `k` de l'îlot `i`.
fn desk_x(i: usize, k: usize) -> f32 {
    CHECK_IN[i] + (k as f32 - (DESKS - 1) as f32 / 2.0) * DESK_STEP
}

/// La compagnie d'un comptoir.
fn airline(names: &Names, i: usize, k: usize) -> &(String, [f32; 3]) {
    &names.airlines[(k / 3 + i) % names.airlines.len()]
}

fn check_in(s: &mut Set, names: &Names) {
    for (i, cx) in CHECK_IN.into_iter().enumerate() {
        let half = DESKS as f32 * DESK_STEP / 2.0;
        // Tapis collecteur, contre la cloison.
        s.block(
            Skin::Satin,
            [cx, 0.0, 3.0],
            [2.0 * half, 0.42, 1.0],
            [0.30, 0.32, 0.35],
        );
        s.cube(
            Skin::Matte,
            [cx, 0.42, 3.0],
            [2.0 * half - 0.1, 0.02, 0.8],
            BLACK,
        );
        for k in 0..DESKS * 2 {
            let x = cx - half + 1.4 + k as f32 * DESK_STEP / 2.0 + s.between(-0.5, 0.5);
            let turn = s.between(-0.4, 0.4) + FRAC_PI_2;
            s.at([x, 0.44, 3.0], turn, suitcase);
        }
        // Fronton continu au-dessus des comptoirs.
        s.cube(
            Skin::Satin,
            [cx, 3.1, DESK_Z - 0.6],
            [2.0 * half, 0.95, 0.22],
            SIGN,
        );
        for x in [cx - half + 0.2, cx + half - 0.2] {
            s.block(
                Skin::Metal,
                [x, 0.0, DESK_Z - 0.6],
                [0.18, 3.1, 0.18],
                STEEL,
            );
        }
        for k in 0..DESKS {
            let x = desk_x(i, k);
            let (name, color) = airline(names, i, k);
            s.at([x, 0.0, DESK_Z], 0.0, |s| {
                furn::counter(s, 1.9, 0.7, PLASTER, [0.30, 0.32, 0.36]);
                s.cube(Skin::Satin, [0.0, 0.25, 0.73], [1.7, 0.55, 0.02], *color);
                s.at([-0.45, furn::COUNTER_TOP, 0.25], 0.0, |s| {
                    s.cube(Skin::Satin, [0.0; 3], [0.24, 0.02, 0.18], BLACK);
                    s.cube(Skin::Satin, [0.0, 0.02, 0.0], [0.04, 0.2, 0.04], BLACK);
                    s.cube(Skin::Satin, [0.0, 0.2, 0.0], [0.46, 0.3, 0.03], BLACK);
                    s.at([0.0, 0.35, -0.017], PI, |s| {
                        s.picture(Skin::Screen, [0.0; 3], (0.42, 0.26), print::DESKTOP)
                    });
                });
                // Bascule : le bagage part de là vers le tapis.
                s.block(
                    Skin::Satin,
                    [1.65, 0.0, -0.05],
                    [1.0, 0.34, 1.5],
                    [0.42, 0.44, 0.47],
                );
                s.cube(Skin::Matte, [1.65, 0.34, -0.05], [0.86, 0.02, 1.4], BLACK);
                if k % 2 == 0 {
                    s.at([1.65, 0.36, 0.2], 0.3, suitcase);
                }
            });
            text(
                s,
                Skin::Glow,
                [x, 3.58, DESK_Z - 0.48],
                0.26,
                name,
                color.map(|c| 0.5 + c),
            );
            text(
                s,
                Skin::Glow,
                [x, 3.2, DESK_Z - 0.48],
                0.26,
                &format!("{}", 1 + i * DESKS + k),
                AMBER,
            );
        }
        // Files d'attente : des cordons entre les comptoirs.
        for k in 0..DESKS - 1 {
            if k % 2 == 1 {
                continue;
            }
            let x = desk_x(i, k) + DESK_STEP / 2.0;
            s.at([x, 0.0, 10.0], FRAC_PI_2, |s| furn::rope_line(s, 3));
        }
    }
    // Bornes libre-service, de part et d'autre des portes.
    for d in DOORS {
        for dx in [-8.0_f32, -6.4, 6.4, 8.0] {
            s.at([d + dx, 0.0, 20.8], PI, |s| {
                s.block(Skin::Satin, [0.0; 3], [0.55, 1.05, 0.40], NAVY);
                s.cube(Skin::Satin, [0.0, 1.05, -0.05], [0.62, 0.62, 0.10], BLACK);
                s.picture(
                    Skin::Screen,
                    [0.0, 1.37, 0.002],
                    (0.52, 0.48),
                    print::DESKTOP,
                );
            });
        }
    }
    // Point d'information, face à la porte principale.
    s.at([-6.0, 0.0, 21.0], 0.0, |s| {
        s.lathe(
            Skin::Satin,
            [0.0; 3],
            &[(1.5, 0.0), (1.5, 1.02), (1.62, 1.04), (1.62, 1.10)],
            28,
            NAVY,
        );
        s.lathe(
            Skin::Satin,
            [0.0; 3],
            &[(1.62, 1.10), (1.05, 1.10), (1.05, 0.0)],
            28,
            WHITE,
        );
        // Quatre pans, pour que l'agent tienne au milieu.
        for (a, b) in [
            ([-1.5, 0.0, 0.95], [1.5, 1.1, 1.5]),
            ([-1.5, 0.0, -1.5], [1.5, 1.1, -0.95]),
            ([0.95, 0.0, -0.95], [1.5, 1.1, 0.95]),
        ] {
            s.solid(a, b);
        }
        s.tube(Skin::Metal, [-0.95, 0.0, -0.8], 0.05, 3.0, STEEL);
        for yaw in [0.0, FRAC_PI_2, PI, -FRAC_PI_2] {
            s.at([0.0, 2.75, 0.0], yaw, |s| {
                s.cube(Skin::Satin, [0.0, 0.0, 1.0], [2.1, 0.5, 0.1], SIGN);
                text(s, Skin::Glow, [0.0, 0.12, 1.06], 0.26, "INFO", AMBER);
            });
        }
    });
}

/// Cinq files : tapis et appareil à rayons X, portique, séparations vitrées.
fn security(s: &mut Set) {
    for (n, px) in PORTALS.into_iter().enumerate() {
        let x = px - 2.6;
        s.at([x, 0.0, PORTAL_Z], 0.0, |s| {
            s.block(Skin::Satin, [0.0; 3], [1.15, 0.75, 8.4], STEEL);
            s.cube(Skin::Matte, [0.0, 0.75, 0.0], [0.8, 0.03, 8.3], BLACK);
            s.block(
                Skin::Satin,
                [0.0, 0.0, 0.0],
                [1.5, 1.6, 2.4],
                [0.74, 0.76, 0.79],
            );
            for z in [-1.21, 1.21] {
                s.cube(Skin::Matte, [0.0, 0.78, z], [0.82, 0.55, 0.02], BLACK);
            }
            s.cube(Skin::Satin, [0.0, 1.6, 0.0], [0.7, 0.45, 0.08], BLACK);
            s.picture(Skin::Screen, [0.0, 1.83, 0.042], (0.62, 0.38), print::WORLD);
        });
        // Portique.
        for side in [-0.55_f32, 0.55] {
            s.block(
                Skin::Satin,
                [px + side, 0.0, PORTAL_Z],
                [0.14, 2.15, 0.62],
                WHITE,
            );
        }
        s.cube(Skin::Satin, [px, 2.15, PORTAL_Z], [1.24, 0.24, 0.62], WHITE);
        // Vitre jusqu'à la file suivante, à hauteur du portique.
        let next = PORTALS.get(n + 1).map_or(SECURITY[1], |p| p - 2.6 - 0.75);
        let from = px + 0.62;
        s.slab(
            Skin::Glass,
            [from, 0.0, PORTAL_Z - 0.03],
            [next, 2.1, PORTAL_Z + 0.03],
            furn::GLASS,
        );
        s.solid([from, 0.0, PORTAL_Z - 0.06], [next, 2.1, PORTAL_Z + 0.06]);
        s.solid(
            [px - 2.0, 0.0, PORTAL_Z - 0.06],
            [px - 0.55, 1.1, PORTAL_Z + 0.06],
        );
        s.slab(
            Skin::Glass,
            [px - 1.85, 0.0, PORTAL_Z - 0.03],
            [px - 0.62, 1.1, PORTAL_Z + 0.03],
            furn::GLASS,
        );
    }
    // Plots à empreintes de pas devant chaque portique, et lignes d'attente.
    for px in PORTALS {
        s.slab(
            Skin::Matte,
            [px - 0.45, 0.022, PORTAL_Z + 1.5],
            [px + 0.45, 0.027, PORTAL_Z + 1.62],
            AMBER.map(|c| c * 0.7),
        );
    }
    locker(s);
    let first = PORTALS[0] - 2.6 - 0.75;
    s.slab(
        Skin::Glass,
        [SECURITY[0], 0.0, PORTAL_Z - 0.03],
        [first, 2.1, PORTAL_Z + 0.03],
        furn::GLASS,
    );
    s.solid(
        [SECURITY[0], 0.0, PORTAL_Z - 0.06],
        [first, 2.1, PORTAL_Z + 0.06],
    );
    // Portail au-dessus des files, qui porte le tableau des vols.
    s.slab(
        Skin::Satin,
        [SECURITY[0], SPLIT_H - 0.4, SPLIT_Z - 0.2],
        [SECURITY[1], SPLIT_H + 0.1, SPLIT_Z + 0.2],
        SIGN,
    );
    for yaw in [0.0, PI] {
        let mid = (SECURITY[0] + SECURITY[1]) / 2.0;
        s.at([mid, SPLIT_H - 0.3, SPLIT_Z], yaw, |s| {
            text(
                s,
                Skin::Glow,
                [0.0, 0.0, 0.21],
                0.28,
                if yaw == 0.0 {
                    "SURETE - PORTES 1 A 4"
                } else {
                    "BAGAGES - SORTIE"
                },
                AMBER,
            )
        });
    }
}

/// La consigne : un mur de casiers contre la cloison, à gauche du contrôle.
fn locker(s: &mut Set) {
    let [x, _] = LOCKER;
    s.at([x, 0.0, SPLIT_Z + 0.16], 0.0, |s| {
        s.block(Skin::Satin, [0.0, 0.0, 0.3], [5.2, 2.2, 0.6], NAVY);
        for i in 0..8 {
            for k in 0..4 {
                let at = [-2.24 + 0.64 * i as f32, 0.12 + 0.51 * k as f32, 0.61];
                s.cube(Skin::Satin, at, [0.58, 0.46, 0.03], [0.70, 0.72, 0.75]);
                let light = if (i * 3 + k * 5) % 4 == 0 {
                    AMBER
                } else {
                    GREEN
                };
                let lamp = [at[0] + 0.2, at[1] + 0.36, 0.63];
                s.cube(Skin::Glow, lamp, [0.05, 0.05, 0.01], light);
            }
        }
        s.cube(Skin::Satin, [0.0, 2.2, 0.35], [5.2, 0.5, 0.5], SIGN);
        text(
            s,
            Skin::Glow,
            [0.0, 2.33, 0.61],
            0.26,
            "CONSIGNE - ARMES",
            AMBER,
        );
    });
}

/// Une valise debout, large selon X.
fn suitcase(s: &mut Set) {
    let c = s.pick(&[
        [0.16, 0.20, 0.30],
        [0.55, 0.13, 0.14],
        [0.12, 0.12, 0.13],
        [0.20, 0.36, 0.32],
        [0.66, 0.52, 0.30],
        [0.42, 0.44, 0.48],
    ]);
    let (w, h, d) = (s.between(0.38, 0.5), s.between(0.52, 0.7), 0.25);
    s.cube(Skin::Satin, [0.0, 0.04, 0.0], [w, h, d], c);
    for x in [-w * 0.28, 0.0, w * 0.28] {
        s.cube(
            Skin::Satin,
            [x, 0.08, d / 2.0 + 0.004],
            [0.03, h - 0.08, 0.012],
            shade(c, 0.75),
        );
    }
    for x in [-w * 0.35, w * 0.35] {
        s.cube(Skin::Matte, [x, 0.0, 0.0], [0.05, 0.05, d * 0.9], BLACK);
    }
    s.cube(
        Skin::Matte,
        [0.0, h + 0.04, -0.06],
        [w * 0.45, 0.04, 0.03],
        BLACK,
    );
}

/// Arrivées : deux tapis (les bagages qui tournent sont des entités à part), chariots, agence.
fn baggage(s: &mut Set, names: &Names) {
    for (n, [cx, cz]) in CAROUSELS.into_iter().enumerate() {
        s.at([cx, 0.0, cz], 0.0, |s| {
            for (r, y, skin, c) in [
                (BELT_R + 0.55, 0.32, Skin::Satin, STEEL),
                (BELT_R + 0.45, 0.36, Skin::Matte, BLACK),
                (BELT_R - 0.45, 0.62, Skin::Satin, [0.34, 0.36, 0.40]),
            ] {
                stadium(s, skin, BELT_HALF, r, y, c);
            }
            let r = BELT_R + 0.55;
            s.solid([-BELT_HALF, 0.0, -r], [BELT_HALF, 0.62, r]);
            for x in [-BELT_HALF - r * 0.72, BELT_HALF] {
                s.solid([x, 0.0, -r * 0.72], [x + r * 0.72, 0.62, r * 0.72]);
            }
            // Totem lumineux au milieu.
            s.cube(Skin::Satin, [0.0, 0.6, 0.0], [0.5, 2.6, 0.3], NAVY);
            for yaw in [0.0, PI] {
                s.at([0.0; 3], yaw, |s| {
                    text(
                        s,
                        Skin::Glow,
                        [0.0, 2.3, 0.155],
                        0.6,
                        &format!("{}", n + 1),
                        AMBER,
                    )
                });
            }
        });
    }
    // Chariots emboîtés le long de la façade ouest.
    for k in 0..9 {
        s.at([-147.6, 0.0, 9.0 + k as f32 * 0.34], 0.0, |s| {
            for x in [-0.32_f32, 0.32] {
                s.bar(Skin::Metal, [x, 0.12, 0.6], [x, 0.16, -0.3], 0.018, STEEL);
                s.bar(Skin::Metal, [x, 0.16, -0.3], [x, 1.0, -0.45], 0.018, STEEL);
                s.cube(Skin::Matte, [x, 0.0, 0.45], [0.05, 0.12, 0.12], BLACK);
            }
            s.bar(
                Skin::Satin,
                [-0.34, 1.0, -0.45],
                [0.34, 1.0, -0.45],
                0.025,
                [0.75, 0.24, 0.10],
            );
            s.cube(Skin::Metal, [0.0, 0.14, 0.15], [0.6, 0.02, 0.8], STEEL);
        });
    }
    s.solid([-148.0, 0.0, 8.5], [-147.2, 1.0, 12.4]);
    board(s, [-131.0, 5.2, SPLIT_Z], "ARRIVEES", names, 11);
}

/// Plateau aux bouts ronds : bord et dessus, à la hauteur `y`.
fn stadium(s: &mut Set, skin: Skin, half: f32, r: f32, y: f32, c: Rgb) {
    s.slab(skin, [-half, 0.0, -r], [half, y, r], c);
    for x in [-half, half] {
        s.lathe(skin, [x, 0.0, 0.0], &[(r, 0.0), (r, y), (0.0, y)], 28, c);
    }
}

/// Restauration et location de voitures, à l'est du côté ville.
fn food_court(s: &mut Set) {
    let stands: [(f32, &str, Rgb, &[Goods]); 2] = [
        (80.0, "BOULANGERIE", [0.52, 0.30, 0.14], &[Goods::Bread]),
        (
            104.0,
            "BRASSERIE",
            [0.16, 0.30, 0.22],
            &[Goods::Boxes, Goods::Bottles],
        ),
    ];
    for (x, name, accent, goods) in stands {
        s.at([x, 0.0, SPLIT_Z + 0.15], 0.0, |s| {
            kiosk_frame(s, [17.0, HALL_SHOP_H, 4.6], name, accent);
            s.at([-5.2, 0.0, 0.1], 0.0, |s| {
                furn::shelf(s, [4.4, 2.3, 0.4], 4, WALNUT, goods)
            });
            s.at([3.2, 0.0, 0.1], 0.0, |s| furn::back_bar(s, 3.2));
            s.at([-3.4, 0.0, 2.9], 0.0, |s| {
                furn::display_case(s, 5.4, accent, goods)
            });
            s.at([2.6, 0.0, 2.9], 0.0, |s| {
                furn::counter(s, 5.6, 0.7, accent, [0.82, 0.80, 0.76]);
                s.at([1.4, furn::COUNTER_TOP, 0.35], 0.0, furn::till);
                s.at([-1.6, furn::COUNTER_TOP, 0.35], PI, furn::coffee_machine);
            });
            for (k, cell) in [print::MENU, print::PRICES, print::MENU]
                .into_iter()
                .enumerate()
            {
                s.picture(
                    Skin::Screen,
                    [-3.0 + 3.0 * k as f32, 2.72, 0.75],
                    (1.5, 0.8),
                    cell,
                );
            }
        });
    }
    let seat = [0.62, 0.22, 0.16];
    for i in 0..5 {
        for (j, z) in [10.4_f32, 19.6, 22.4].into_iter().enumerate() {
            let x = 74.0 + 9.0 * i as f32 + 2.0 * (j % 2) as f32;
            s.at([x, 0.0, z], i as f32 * 0.7 + j as f32, |s| {
                furn::bistro_table(s, 3, [0.80, 0.78, 0.74], seat)
            });
        }
    }
    // Agence de location, au bout.
    s.at([137.0, 0.0, SPLIT_Z + 0.15], 0.0, |s| {
        kiosk_frame(s, [18.0, HALL_SHOP_H, 4.0], "LOCATION", [0.12, 0.36, 0.42]);
        for x in [-4.5_f32, 0.0, 4.5] {
            s.at([x, 0.0, 2.4], 0.0, |s| {
                furn::counter(s, 2.8, 0.7, WHITE, [0.12, 0.36, 0.42]);
                s.at([-0.6, furn::COUNTER_TOP, 0.35], 0.0, furn::till);
            });
            s.at([x, 0.0, 0.05], 0.0, |s| {
                furn::wall_screen(s, 2.4, 1.3, print::CAR)
            });
        }
    });
    // Bancs et plantes le long de la façade sud.
    for x in [-88.0_f32, -56.0, 20.0, 34.0, 146.0] {
        s.at([x, 0.0, 22.6], PI, |s| {
            seats(s, if x > 140.0 { 5 } else { 9 })
        });
    }
    for x in [-94.0_f32, -50.0, -14.0, 14.0, 66.0, 118.0, 142.0] {
        s.at([x, 0.0, 22.9], 0.0, planter);
    }
}

fn planter(s: &mut Set) {
    s.block(Skin::Satin, [0.0; 3], [1.7, 0.55, 0.7], [0.80, 0.80, 0.78]);
    for x in [-0.5, 0.05, 0.55] {
        let h = s.between(1.2, 1.7);
        s.at([x, 0.4, 0.0], 0.0, |s| {
            // La plante est dans le bac : son propre volume ne sert pas.
            let n = s.solids.len();
            furn::plant(s, h);
            s.solids.truncate(n);
        });
    }
}

/// Coque d'une boutique ouverte vers +Z, dos en z = 0 : joues, dais, enseigne, éclairage.
fn kiosk_frame(s: &mut Set, [w, h, d]: P3, name: &str, accent: Rgb) {
    for x in [-w / 2.0, w / 2.0 - 0.2] {
        s.slab(
            Skin::Matte,
            [x, 0.0, 0.0],
            [x + 0.2, h, d],
            shade(accent, 0.9),
        );
        s.solid([x, 0.0, 0.0], [x + 0.2, h, d]);
        // Affiche sur la joue, vue de l'allée.
        let side = x.signum();
        let cell = s.pick(&[
            print::TRAVEL,
            print::LANDSCAPE,
            print::FILM,
            print::ABSTRACT,
        ]);
        s.at([side * w / 2.0, 0.0, d * 0.5], side * FRAC_PI_2, |s| {
            furn::framed(s, 1.9, 1.9, 0.9, cell, STEEL)
        });
    }
    s.slab(
        Skin::Matte,
        [-w / 2.0, h, 0.0],
        [w / 2.0, h + 0.2, d],
        WHITE,
    );
    s.slab(
        Skin::Satin,
        [-w / 2.0, h - 0.5, d - 0.1],
        [w / 2.0, h + 0.3, d + 0.06],
        accent,
    );
    text(
        s,
        Skin::Glow,
        [0.0, h - 0.32, d + 0.07],
        0.46,
        name,
        PALE_GLOW,
    );
    let n = (w / 3.0).round().max(1.0) as usize;
    for k in 0..n {
        let x = -w / 2.0 + w * (k as f32 + 0.5) / n as f32;
        s.at([x, 0.0, d * 0.5], 0.0, |s| {
            furn::light_panel(s, h, 1.2, 0.5)
        });
    }
}

/// Boutiques côté pistes : dos à la cloison, ouvertes sur la grande allée.
fn shops(s: &mut Set) {
    let back = SPLIT_Z - 0.15;
    // Hors taxes : la plus grande.
    s.at([-64.0, 0.0, back], PI, |s| {
        kiosk_frame(s, [38.0, SHOP_H, SHOP_D], "DUTY FREE", [0.42, 0.10, 0.20]);
        for k in 0..8 {
            let goods: &[Goods] = [
                &[Goods::Boxes, Goods::Boxes, Goods::Bottles][..],
                &[Goods::Boxes, Goods::Bags],
                &[Goods::Gadgets, Goods::Boxes],
                &[Goods::Bags],
            ][k % 4];
            s.at([-16.2 + 4.6 * k as f32, 0.0, 0.03], 0.0, |s| {
                furn::shelf(s, [4.2, 2.4, 0.42], 5, WHITE, goods)
            });
        }
        for (k, x) in [-14.0_f32, -8.5, 8.5, 14.0].into_iter().enumerate() {
            let goods: &[Goods] = if k % 2 == 0 {
                &[Goods::Boxes, Goods::Bags]
            } else {
                &[Goods::Bags, Goods::Boxes]
            };
            s.at([x, 0.0, 2.9], 0.0, |s| {
                furn::gondola(s, 3.2, 1.45, WHITE, goods)
            });
        }
        s.at([0.0, 0.0, 2.3], 0.0, |s| {
            furn::counter(s, 4.6, 0.7, [0.42, 0.10, 0.20], WHITE);
            for x in [-1.2, 1.2] {
                s.at([x, furn::COUNTER_TOP, 0.35], 0.0, furn::till);
            }
        });
    });
    s.at([2.0, 0.0, back], PI, |s| {
        kiosk_frame(s, [15.0, SHOP_H, SHOP_D], "PRESSE", [0.72, 0.44, 0.06]);
        for x in [-5.0_f32, -1.6, 1.8] {
            s.at([x, 0.0, 0.03], 0.0, |s| {
                furn::shelf(s, [3.2, 2.2, 0.36], 5, WHITE, &[Goods::Books])
            });
        }
        s.at([5.3, 0.0, 0.03], 0.0, |s| furn::fridges(s, 3));
        s.at([-2.5, 0.0, 2.9], 0.0, |s| {
            furn::gondola(s, 3.0, 1.3, WHITE, &[Goods::Books, Goods::Boxes])
        });
        s.at([3.6, 0.0, 2.6], 0.0, |s| {
            furn::counter(s, 2.6, 0.7, [0.72, 0.44, 0.06], WHITE);
            s.at([0.3, furn::COUNTER_TOP, 0.35], 0.0, furn::till);
        });
    });
    s.at([26.0, 0.0, back], PI, |s| {
        kiosk_frame(s, [21.0, SHOP_H, SHOP_D], "CAFE", [0.24, 0.16, 0.11]);
        s.at([-5.0, 0.0, 0.03], 0.0, |s| furn::back_bar(s, 4.0));
        s.at([-5.0, 0.0, 1.7], 0.0, |s| {
            furn::counter(s, 7.0, 0.7, WALNUT, [0.86, 0.83, 0.78]);
            s.at([2.4, furn::COUNTER_TOP, 0.35], 0.0, furn::till);
            s.at([-1.0, furn::COUNTER_TOP, 0.35], PI, furn::coffee_machine);
        });
        for x in [-7.4_f32, -6.0, -4.6] {
            s.at([x, 0.0, 2.9], 0.0, |s| furn::stool(s, [0.52, 0.24, 0.12]));
        }
        for (x, z) in [
            (2.0_f32, 1.6_f32),
            (5.0, 1.8),
            (8.0, 1.6),
            (3.5, 4.2),
            (6.8, 4.3),
        ] {
            s.at([x, 0.0, z], x, |s| {
                furn::bistro_table(s, 2, WHITE, [0.52, 0.24, 0.12])
            });
        }
    });
    s.at([80.0, 0.0, back], PI, |s| {
        kiosk_frame(s, [24.0, SHOP_H, SHOP_D], "MODE", [0.10, 0.11, 0.13]);
        for x in [-9.0_f32, -4.5, 0.0, 4.5, 9.0] {
            s.at([x, 0.0, 0.6], 0.0, |s| furn::clothes_rail(s, 3.4));
        }
        for x in [-8.0_f32, -3.0, 7.5] {
            s.at([x, 0.0, 4.6], 0.0, furn::mannequin);
        }
        s.at([3.0, 0.0, 2.6], 0.0, |s| {
            furn::counter(s, 2.8, 0.7, WHITE, WALNUT);
            s.at([0.3, furn::COUNTER_TOP, 0.35], 0.0, furn::till);
        });
    });
    s.at([106.0, 0.0, back], PI, |s| {
        kiosk_frame(s, [20.0, SHOP_H, SHOP_D], "HORLOGERIE", [0.08, 0.20, 0.17]);
        for x in [-6.0_f32, -2.0, 2.0, 6.0] {
            s.at([x, 0.0, 3.4], 0.0, |s| furn::jewel_case(s, 2.4));
            s.at([x, 0.0, 0.03], 0.0, |s| {
                furn::wall_screen(s, 2.2, 1.2, print::CLOCK)
            });
        }
    });
    // Salon, à l'est : fauteuils autour de tables basses.
    for (x, z) in [(126.0_f32, -2.4_f32), (134.0, -2.4), (142.0, -2.4)] {
        s.at([x, 0.0, z], 0.0, |s| {
            furn::rug(s, 5.4, 5.0, [0.22, 0.26, 0.34]);
            furn::coffee_table(s, 1.3, 0.7);
            for yaw in [0.0, PI] {
                s.at([0.0; 3], yaw, |s| {
                    s.at([0.0, 0.0, -2.1], 0.0, |s| {
                        furn::sofa(s, 2.3, [0.30, 0.34, 0.42])
                    })
                });
            }
        });
    }
    // Toilettes, à l'ouest : un bloc fermé, avec ses deux portes.
    s.at([-134.0, 0.0, back], PI, |s| {
        s.block(
            Skin::Matte,
            [0.0, 0.0, 2.2],
            [16.0, SHOP_H, 4.4],
            [0.74, 0.77, 0.79],
        );
        for (x, name) in [(-4.0_f32, "DAMES"), (4.0, "HOMMES")] {
            s.cube(Skin::Satin, [x, 0.0, 4.41], [1.1, 2.2, 0.04], NAVY);
            s.cube(
                Skin::Metal,
                [x + 0.42, 1.0, 4.45],
                [0.05, 0.22, 0.04],
                STEEL,
            );
            text(s, Skin::Glow, [x, 2.45, 4.42], 0.3, name, PALE_GLOW);
        }
        s.at([0.0, 0.0, 4.42], 0.0, |s| {
            furn::framed(s, 2.6, 1.6, 0.9, print::TRAVEL, STEEL)
        });
    });
}

/// Rangée de sièges d'attente, face vers +Z. Seul le dossier est plein : les jambes de qui s'assoit
/// restent dehors, et il peut se lever et partir.
fn seats(s: &mut Set, n: usize) {
    let w = n as f32 * SEAT_W;
    s.cube(Skin::Metal, [0.0, 0.30, -0.02], [w, 0.06, 0.08], STEEL);
    for k in [0, n / 2, n] {
        let x = (k as f32 * SEAT_W - w / 2.0).clamp(-w / 2.0 + 0.1, w / 2.0 - 0.1);
        s.cube(Skin::Metal, [x, 0.0, 0.0], [0.06, 0.32, 0.46], STEEL);
    }
    for k in 0..n {
        let x = seat_x(n, k);
        s.cube(Skin::Satin, [x, 0.36, 0.03], [0.54, 0.07, 0.48], PADDING);
        s.slab(
            Skin::Satin,
            [x - 0.27, 0.46, -0.25],
            [x + 0.27, 0.92, -0.18],
            PADDING,
        );
    }
    s.solid([-w / 2.0, 0.0, -0.26], [w / 2.0, 0.92, -0.14]);
}

const SEAT_W: f32 = 0.60;

fn seat_x(n: usize, k: usize) -> f32 {
    (k as f32 + 0.5 - n as f32 / 2.0) * SEAT_W
}

/// Sièges d'une salle d'embarquement : milieu de chaque double rangée, par rapport à l'avion.
const LOUNGE: [[f32; 2]; 6] = [
    [-16.0, -15.6],
    [-9.0, -15.6],
    [-16.0, -20.2],
    [-9.0, -20.2],
    [17.0, -15.6],
    [17.0, -20.2],
];
const ROW: usize = 9;
/// Demi-écart entre les deux rangées dos à dos.
const BACK: f32 = 0.28;

/// Salle d'embarquement `i` : moquette, sièges, comptoir, porte vers le tarmac.
fn gate(s: &mut Set, i: usize, names: &Names) {
    let x = plan::GATES[i] - CENTER[0];
    let door = gate_door(i);
    let number = i + 1;
    let (name, color) = &names.airlines[i % names.airlines.len()];
    for [dx, z] in LOUNGE {
        for (dz, yaw) in [(BACK, 0.0), (-BACK, PI)] {
            s.at([x + dx, 0.0, z + dz], yaw, |s| seats(s, ROW));
        }
        if s.roll() < 0.7 {
            let at = [x + dx + s.between(-2.0, 2.0), 0.0, z + 0.95];
            s.at(at, 0.2, suitcase);
        }
    }
    // Comptoir d'embarquement, à droite de la porte quand on sort.
    s.at([door - 4.4, 0.0, -21.2], 0.0, |s| {
        furn::counter(s, 2.6, 0.7, NAVY, WHITE);
        s.cube(Skin::Satin, [0.0, 0.3, 0.73], [2.4, 0.5, 0.02], *color);
        s.at([0.5, furn::COUNTER_TOP, 0.35], 0.0, furn::till);
    });
    // Portail : numéro et destination.
    s.at([door, 0.0, -22.6], 0.0, |s| {
        for side in [-2.6_f32, 2.6] {
            s.block(Skin::Metal, [side, 0.0, 0.0], [0.16, 3.0, 0.16], STEEL);
        }
        s.cube(Skin::Satin, [0.0, 2.15, 0.0], [5.4, 0.86, 0.2], SIGN);
        let city = names
            .flights
            .get(i * 2 % names.flights.len().max(1))
            .map_or("", String::as_str);
        let line = format!("PORTE {number}");
        text(s, Skin::Glow, [0.0, 2.62, 0.11], 0.30, &line, AMBER);
        text(s, Skin::Glow, [-1.1, 2.26, 0.11], 0.22, name, PALE_GLOW);
        text(s, Skin::Glow, [1.5, 2.26, 0.11], 0.22, city, PALE_GLOW);
    });
    s.at([door + 2.6, 0.0, -20.6], FRAC_PI_2, |s| {
        furn::rope_line(s, 2)
    });
    // Entre deux portes : distributeurs, plante.
    if i + 1 < plan::GATES.len() {
        s.at([x + 36.0, 0.0, -24.2], 0.0, |s| furn::fridges(s, 4));
        s.at([x + 36.0, 0.0, -14.8], 0.0, planter);
        s.at([x + 31.0, 0.0, -24.2], 0.0, |s| {
            furn::cash_machine(s, [0.10, 0.34, 0.52])
        });
    }
}

fn signs(s: &mut Set, names: &Names) {
    let mid = (SECURITY[0] + SECURITY[1]) / 2.0;
    board(s, [mid, 5.3, SPLIT_Z], "DEPARTS", names, 0);
    s.at([mid, 0.0, SPLIT_Z], PI, |s| {
        board(s, [0.0, 5.3, 0.0], "DEPARTS", names, 0)
    });
    board(s, [84.0, 5.3, SPLIT_Z], "DEPARTS", names, 0);
    s.at([84.0, 0.0, SPLIT_Z], PI, |s| {
        board(s, [0.0, 5.3, 0.0], "DEPARTS", names, 0)
    });
    for (x, z, line) in [
        (-104.0, 14.0, "BAGAGES - ARRIVEES"),
        (-46.0, 14.0, "ENREGISTREMENT"),
        (54.0, 11.0, "PORTES 1 A 4"),
        (92.0, 14.5, "RESTAURANTS"),
        (-74.0, CONCOURSE_Z, "PORTES 1 - 2"),
        (52.0, CONCOURSE_Z, "PORTES 3 - 4"),
        (54.0, -2.0, "BAGAGES - SORTIE"),
    ] {
        // Sous la dalle de l'étage, le panneau tient à son plafond.
        let low = z < SPLIT_Z;
        let (y, ceiling) = if low {
            (2.3, levels::FLOOR_Y - levels::SLAB)
        } else {
            (4.9, EAVES + 0.6)
        };
        hanging(s, x, y, z, line, ceiling);
    }
    // Affiches lumineuses sur la cloison, côté ville.
    for (x, cell) in [
        (-104.0, print::TRAVEL),
        (-97.0, print::LANDSCAPE),
        (-7.8 + 45.0, print::FILM),
        (45.0, print::TRAVEL),
        (68.0, print::WORLD),
        (120.0, print::ABSTRACT),
    ] {
        s.at([x, 0.0, SPLIT_Z + 0.16], 0.0, |s| {
            s.cube(Skin::Satin, [0.0, 0.9, 0.0], [3.3, 3.3, 0.08], BLACK);
            s.picture(Skin::Screen, [0.0, 2.55, 0.045], (3.1, 3.1), cell);
        });
    }
}

// --- Gens -----------------------------------------------------------------------------------

/// Un poste : place, direction du regard, geste, tenue.
type Spot = ([f32; 2], [f32; 2], Act, Look);

/// Ceux qui ont une raison d'être là : personnel, voyageurs assis ou dans la file.
fn people(names: &Names) -> Vec<Spot> {
    let (north, south) = ([0.0, -1.0], [0.0, 1.0]);
    let mut all: Vec<Spot> = Vec::new();
    let mut seed = 300;
    let mut traveller = || {
        seed += 1;
        Look::civilian(seed % 56)
    };
    let staff = |k: u64, color: Rgb| Look::staff(500 + k % 12, color);
    let seller = |k: u64, apron: Rgb| Look::shopkeeper(520 + k, apron);
    for i in 0..CHECK_IN.len() {
        for k in (0..DESKS).step_by(2) {
            let x = desk_x(i, k);
            let color = airline(names, i, k).1;
            all.push(([x, DESK_Z - 1.1], south, Act::Free, staff(k as u64, color)));
            all.push(([x, DESK_Z + 1.5], north, Act::Talk, traveller()));
            if k % 4 == 0 {
                all.push(([x, DESK_Z + 2.7], north, Act::Phone, traveller()));
            }
        }
    }
    for (k, x) in PORTALS.into_iter().enumerate() {
        let guard = staff(7 + k as u64, [0.08, 0.10, 0.16]);
        all.push(([x + 1.5, PORTAL_Z - 1.6], south, Act::Free, guard));
    }
    all.push(([-6.0, 21.0], south, Act::Talk, staff(3, NAVY)));
    // Derrière les comptoirs des boutiques.
    for (k, (x, z, face)) in [
        (82.6, 4.3, south),
        (106.6, 4.3, south),
        (132.5, 3.6, south),
        (-64.0, 0.2, north),
        (-1.6, 0.0, north),
        (31.0, 0.75, north),
        (77.0, 0.0, north),
    ]
    .into_iter()
    .enumerate()
    {
        let apron = [[0.52, 0.30, 0.14], [0.10, 0.11, 0.13]][k % 2];
        all.push(([x, z], face, Act::Free, seller(k as u64, apron)));
    }
    // Sous le tableau des vols.
    all.push(([-29.0, 11.0], north, Act::Free, traveller()));
    all.push(([-21.5, 12.6], north, Act::Phone, traveller()));
    // Assis : quelques places par salle, jamais les mêmes.
    for (i, gate) in plan::GATES.into_iter().enumerate() {
        let door = gate_door(i);
        let color = names.airlines[i % names.airlines.len()].1;
        all.push((
            [door - 4.4, -22.3],
            south,
            Act::Free,
            staff(i as u64, color),
        ));
        for (r, [dx, z]) in LOUNGE.into_iter().enumerate() {
            for (side, face) in [(1.0_f32, south), (-1.0, north)] {
                let k = (r * 5 + i * 3 + if side > 0.0 { 0 } else { 4 }) % ROW;
                if (r + i + k) % 4 == 3 {
                    continue;
                }
                let x = gate - CENTER[0] + dx + side * seat_x(ROW, k);
                all.push((
                    [x, z + side * (BACK + SIT_AHEAD)],
                    face,
                    Act::Sit,
                    traveller(),
                ));
            }
        }
    }
    all
}

/// Ceux de l'étage, et les agents armés de toute l'aérogare. `offset` : du repère local au monde.
fn cast(names: &Names, offset: Vec2) -> Vec<Role> {
    let (north, south) = (Vec2::NEG_Y, Vec2::Y);
    let up = levels::FLOOR_Y;
    let place = |[x, z]: [f32; 2], y: f32| Vec3::new(x + offset.x, y, z + offset.y);
    let mut seed = 700;
    let mut traveller = || {
        seed += 1;
        Look::civilian(seed % 56)
    };
    let mut all = Vec::new();
    for (i, _) in plan::GATES.iter().enumerate() {
        let a = upper::arm(i);
        let color = names.airlines[i % names.airlines.len()].1;
        all.push(Role::new(
            place([a + 4.6, -22.7], up),
            south,
            Act::Free,
            Look::staff(540 + i as u64, color),
        ));
        for (r, [dx, z]) in upper::LOUNGE.into_iter().enumerate() {
            for (side, face) in [(1.0_f32, south), (-1.0, north)] {
                let k = (r * 5 + i * 3 + if side > 0.0 { 1 } else { 5 }) % upper::ROW;
                if (r + i + k) % 3 == 2 {
                    continue;
                }
                let x = a + dx + side * seat_x(upper::ROW, k);
                let at = place([x, z + side * (BACK + SIT_AHEAD)], up);
                all.push(Role::new(at, face, Act::Sit, traveller()));
            }
        }
        // La file devant les portillons, et quelqu'un qui regarde les avions.
        for (k, z) in [-20.4_f32, -19.3, -18.1].into_iter().enumerate() {
            let act = if k == 1 { Act::Phone } else { Act::Free };
            all.push(Role::new(place([a + 0.75, z], up), north, act, traveller()));
        }
        all.push(Role::new(
            place([a - 5.0, -23.6], up),
            north,
            Act::Phone,
            traveller(),
        ));
    }
    for (k, (at, apron)) in upper::keepers().into_iter().enumerate() {
        all.push(Role::new(
            place(at, up),
            north,
            Act::Free,
            Look::shopkeeper(560 + k as u64, apron),
        ));
    }
    // Ceux qui vont et viennent le long des tapis roulants et devant les boutiques.
    for (a, b, z) in [
        (-140.0, -86.0, -9.3),
        (-60.0, -24.0, -9.3),
        (-40.0, 24.0, -9.4),
        (30.0, 66.0, -9.3),
        (84.0, 140.0, -9.3),
        (-136.0, -70.0, -4.3),
        (-66.0, -44.0, -4.0),
        (-8.0, 40.0, -4.3),
        (46.0, 96.0, -4.0),
        (100.0, 134.0, -4.3),
        (10.0, -9.0, -3.7),
        (120.0, 70.0, -3.5),
    ] {
        all.push(Role {
            walk_to: Some(place([b, z], up)),
            ..Role::new(place([a, z], up), north, Act::Phone, traveller())
        });
    }
    // Agents armés : deux au contrôle, trois en ronde à l'étage.
    let mut guard = |at: [f32; 2], y: f32, face: Vec2, beat: Option<[f32; 2]>| {
        all.push(Role {
            walk_to: beat.map(|b| place(b, y)),
            armed: Some(WeaponKind::Pistol),
            ..Role::new(
                place(at, y),
                face,
                Act::Free,
                Look::officer(false, 610 + all.len() as u64),
            )
        });
    };
    guard([-42.0, 4.4], 0.0, south, None);
    guard([-26.0, -5.6], 0.0, south, Some([-6.0, -5.6]));
    guard([-100.0, -9.8], up, south, Some([-64.0, -9.8]));
    guard([-8.0, -9.9], up, south, Some([26.0, -9.9]));
    guard([64.0, -5.0], up, south, Some([110.0, -5.0]));
    all
}

/// Un passant assis est posé un peu devant le dossier (m) : ses pieds restent libres.
const SIT_AHEAD: f32 = 0.16;

/// Allées suivies par les passants, dans le repère local.
fn lanes() -> Vec<Vec<[f32; 2]>> {
    let mut all = Vec::new();
    // Une ligne droite coupée à chaque carrefour : les passants y changent de direction.
    let mut line = |z: f32, stops: &[f32]| {
        for w in stops.windows(2) {
            all.push(vec![[w[0], z], [w[1], z]]);
        }
    };
    let way = (WAY_OUT[0] + WAY_OUT[1]) / 2.0;
    let [d0, d1, d2, d3] = DOORS;
    line(HALL_Z, &[-119.0, d0, -60.0, d1, 14.0, d2, 92.0, d3, 144.0]);
    line(FORECOURT_Z, &[-140.0, d0, d1, d2, d3, 146.0]);
    line(
        CONCOURSE_Z,
        &[-146.0, -104.0, -64.0, PORTALS[2], 6.0, way, 112.0, 146.0],
    );
    for d in DOORS {
        all.push(vec![[d, HALL_Z], [d, FORECOURT_Z]]);
    }
    for p in PORTALS {
        all.push(vec![[p, HALL_Z - 1.0], [p, CONCOURSE_Z + 1.0]]);
    }
    all.push(vec![[way, HALL_Z], [way, CONCOURSE_Z]]);
    // Vers les salles d'embarquement.
    for i in 0..plan::GATES.len() {
        let x = gate_door(i);
        all.push(vec![[x, CONCOURSE_Z], [x, -19.0]]);
    }
    all
}

/// Les allées, en coordonnées du monde.
pub(crate) fn strips() -> Vec<Vec<Vec2>> {
    let Some(p) = profile() else {
        return Vec::new();
    };
    let to_world = |lane: Vec<[f32; 2]>| lane.into_iter().map(|[x, z]| world(p, x, z)).collect();
    lanes().into_iter().map(to_world).collect()
}

// --- Bevy -----------------------------------------------------------------------------------

/// Racine du mobilier et des lampes.
#[derive(Component)]
struct Furnished {
    min: Vec2,
    max: Vec2,
}

/// Le lieu dont les agents armés obéissent au contrôle de sûreté.
#[derive(Component)]
pub(super) struct Staffed;

/// Marches ou tapis : glissent de `step` en boucle, à `speed` m/s (sens de `step`).
#[derive(Component)]
struct Rolling {
    home: Vec3,
    step: Vec3,
    speed: f32,
}

/// Bagage sur le tapis `belt`, à `at` m du début du tour.
#[derive(Component)]
struct OnBelt {
    belt: usize,
    at: f32,
}

pub fn plugin(app: &mut App) {
    app.add_systems(
        OnExit(crate::core::AppState::Loading),
        spawn.after(super::spawn_site),
    )
    .add_systems(Update, (show_when_near, run_belts, roll));
}

fn floor_quad([x0, z0, x1, z1]: Block, y: f32) -> MeshData {
    let mut m = MeshData::default();
    let uv = |x: f32, z: f32| [x / print::FLOOR_METRES, z / print::FLOOR_METRES];
    m.push_quad(
        [[x0, y, z1], [x1, y, z1], [x1, y, z0], [x0, y, z0]],
        [uv(x0, z1), uv(x1, z1), uv(x1, z0), uv(x0, z0)],
        [0.0, 1.0, 0.0],
        [1.0; 4],
    );
    m
}

fn spawn(
    mut commands: Commands,
    mut deco: Decorator,
    paints: Option<Res<Paints>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (Some(p), Some(paints)) = (profile(), paints) else {
        return;
    };
    let skins = deco.skins(&mut materials);
    let mid = world(p, 0.0, 0.0);
    let place = Transform::from_xyz(mid.x, 0.0, mid.y);
    let mut parts = |commands: &mut Commands, root: Entity, set: Set, shadows: bool| {
        for (skin, data) in Skin::ALL.into_iter().zip(set.parts) {
            if data.is_empty() {
                continue;
            }
            let mut part = commands.spawn((
                Name::new(format!("Aérogare {skin:?}")),
                Mesh3d(meshes.add(to_mesh(data))),
                MeshMaterial3d(skins[skin as usize].clone()),
                ChildOf(root),
            ));
            if !shadows || !matches!(skin, Skin::Satin) {
                part.insert(NotShadowCaster);
            }
        }
    };
    // La façade : ses volumes pleins sont déjà dans ceux du terrain (`site`).
    let outside = commands
        .spawn((
            Name::new("Façade de l'aérogare"),
            place,
            Visibility::Inherited,
            LodCell {
                center: mid,
                kind: LodKind::Buildings,
                visible: true,
            },
        ))
        .id();
    parts(&mut commands, outside, shell(), true);

    let set = interior(&p.names);
    let above = upper::upper(&p.names);
    for (name, set) in [
        ("Mobilier de l'aérogare", &set),
        ("Étage de l'aérogare", &above),
    ] {
        commands.spawn((
            Name::new(name),
            RigidBody::Static,
            solids_of(set),
            CollisionLayers::new(
                GameLayer::Building,
                [GameLayer::Vehicle, GameLayer::Player, GameLayer::Police],
            ),
            place,
        ));
    }
    let half = Vec2::new(HX, HZ);
    let root = commands
        .spawn((
            Name::new("Intérieur de l'aérogare"),
            Furnished {
                min: mid - half,
                max: mid + half,
            },
            place,
            Visibility::Hidden,
        ))
        .id();
    parts(&mut commands, root, set, false);
    parts(&mut commands, root, above, false);
    moving_floors(&mut commands, &mut parts, root);
    // Portiques : un voyant vert, un rouge, montrés tour à tour (`checkpoint`) ; bacs en route.
    for (portal, x) in PORTALS.into_iter().enumerate() {
        for (alarm, color) in [(false, GREEN), (true, [1.6, 0.10, 0.06])] {
            let mut s = Set::new(1);
            for z in [-0.32, 0.32] {
                s.cube(Skin::Glow, [0.0, 2.22, z], [0.9, 0.1, 0.02], color);
            }
            for side in [-0.47_f32, 0.47] {
                s.cube(Skin::Glow, [side, 0.5, 0.0], [0.02, 1.5, 0.05], color);
            }
            let light = commands
                .spawn((
                    Name::new("Voyant de portique"),
                    PortalLight { portal, alarm },
                    Transform::from_xyz(x, 0.0, PORTAL_Z),
                    if alarm {
                        Visibility::Hidden
                    } else {
                        Visibility::Inherited
                    },
                    ChildOf(root),
                ))
                .id();
            parts(&mut commands, light, s, false);
        }
        for k in 0..4 {
            let at = (k as f32 + 0.23 * portal as f32) * checkpoint::TRAY_RUN / 4.0;
            let tray = commands
                .spawn((
                    Name::new("Bac"),
                    Tray { portal, at },
                    Transform::from_translation(checkpoint::tray_at(portal, at)),
                    Visibility::Inherited,
                    ChildOf(root),
                ))
                .id();
            parts(&mut commands, tray, tray_set(portal * 7 + k), false);
        }
    }
    let (x, z) = (HX, HZ);
    let mut floors = vec![
        (Floor::Tiles, [-x, SPLIT_Z, x, z], 0.022),
        (Floor::Marble, [-x, -12.8, x, SPLIT_Z], 0.022),
        (Floor::Concrete, [-x, -z, x, -12.8], 0.022),
    ];
    for gate in plan::GATES {
        let x = gate - CENTER[0];
        floors.push((Floor::Carpet, [x - 20.0, -22.4, x + 21.0, -13.4], 0.03));
    }
    floors.extend(upper::floors());
    for (kind, area, y) in floors {
        let material = deco.floor(&mut materials, kind);
        commands.spawn((
            Name::new(format!("Sol {kind:?}")),
            Mesh3d(meshes.add(to_mesh(floor_quad(area, y)))),
            MeshMaterial3d(material),
            NotShadowCaster,
            ChildOf(root),
        ));
    }
    for i in 0..7 {
        for z in [-11.0, 11.0] {
            commands.spawn((
                Name::new("Lampe du hall"),
                PointLight {
                    color: Color::srgb(1.0, 0.96, 0.90),
                    intensity: LAMP_POWER,
                    range: LAMP_REACH,
                    ..default()
                },
                Transform::from_xyz(-135.0 + 45.0 * i as f32, LAMP_Y, z),
                ChildOf(root),
            ));
        }
    }
    // Un avion de collection accroché au plafond.
    commands.spawn((
        Name::new("Avion suspendu"),
        Mesh3d(meshes.add(to_mesh(models::prop_plane([0.62, 0.10, 0.08]).body))),
        MeshMaterial3d(paints.glossy.clone()),
        Transform::from_xyz(33.0, 7.4, 16.0)
            .with_rotation(Quat::from_rotation_y(0.7) * Quat::from_rotation_z(0.12)),
        ChildOf(root),
    ));
    // Bagages en circulation : quelques valises, partagées par tous.
    let mut rng = Set::new(91);
    let cases: Vec<Handle<Mesh>> = (0..5)
        .map(|_| {
            let mut s = Set::new((rng.roll() * 1e6) as u32);
            suitcase(&mut s);
            let mut all = MeshData::default();
            for part in &s.parts {
                crate::vehicle::body::mesh::append(&mut all, part, Mat4::IDENTITY, None);
            }
            meshes.add(to_mesh(all))
        })
        .collect();
    for belt in 0..CAROUSELS.len() {
        for k in 0..9 {
            commands.spawn((
                Name::new("Bagage"),
                Mesh3d(cases[(k * 2 + belt) % cases.len()].clone()),
                MeshMaterial3d(skins[Skin::Satin as usize].clone()),
                NotShadowCaster,
                OnBelt {
                    belt,
                    at: k as f32 * 2.3 + rng.between(0.0, 0.8),
                },
                ChildOf(root),
            ));
        }
    }
    commands.spawn((
        Name::new("Figurants de l'aérogare"),
        Staffed,
        Stage::new(cast(&p.names, mid)),
    ));
    commands.insert_resource(Posts(
        people(&p.names)
            .into_iter()
            .map(|([x, z], face, act, look)| Post {
                at: world(p, x, z),
                face: Vec2::from(face),
                act,
                look,
            })
            .collect(),
    ));
}

/// Les volumes pleins d'un décor, en un seul collider.
fn solids_of(set: &Set) -> Collider {
    let boxes = set.solids.iter().map(|b| {
        let (min, max) = (Vec3::from(b.min), Vec3::from(b.max));
        let size = (max - min).max(Vec3::splat(0.01));
        let shape = Collider::cuboid(size.x, size.y, size.z);
        ((min + max) / 2.0, Quat::IDENTITY, shape)
    });
    Collider::compound(boxes.collect())
}

/// Marches des escaliers mécaniques et surfaces des tapis roulants.
fn moving_floors(
    commands: &mut Commands,
    parts: &mut impl FnMut(&mut Commands, Entity, Set, bool),
    root: Entity,
) {
    let mut lay = |set: Set, home: Vec3, yaw: f32, step: Vec3, speed: f32| {
        let turn = Quat::from_rotation_y(yaw);
        let id = commands
            .spawn((
                Name::new("Sol roulant"),
                Rolling {
                    home,
                    step: turn * step,
                    speed,
                },
                Transform::from_translation(home).with_rotation(turn),
                Visibility::Inherited,
                ChildOf(root),
            ))
            .id();
        parts(commands, id, set, false);
    };
    for stair in (0..levels::CORES.len()).flat_map(levels::escalators) {
        let run = stair.head[0] - stair.foot[0];
        let rise = levels::FLOOR_Y * upper::TREAD / run.abs();
        lay(
            upper::treads(run.abs()),
            Vec3::new(stair.foot[0], 0.0, stair.foot[1]),
            if run > 0.0 { 0.0 } else { PI },
            Vec3::new(upper::TREAD, rise, 0.0),
            stair.drift,
        );
    }
    for way in (0..levels::WALKWAYS.len()).flat_map(levels::walkway) {
        let [x0, z0, x1, z1] = way.area;
        lay(
            upper::belt(x1 - x0),
            Vec3::new(x0, levels::FLOOR_Y + 0.004, (z0 + z1) / 2.0),
            0.0,
            Vec3::X * upper::RIB,
            way.push[0],
        );
    }
}

/// Un bac de contrôle et ce qu'on y a posé, posé sur le tapis.
fn tray_set(seed: usize) -> Set {
    let mut s = Set::new(1 + seed as u32);
    let grey = [0.45, 0.47, 0.5];
    s.cube(Skin::Matte, [0.0, 0.0, 0.0], [0.55, 0.03, 0.42], grey);
    for (at, size) in [
        ([0.0, 0.0, 0.2], [0.55, 0.12, 0.02]),
        ([0.0, 0.0, -0.2], [0.55, 0.12, 0.02]),
        ([0.265, 0.0, 0.0], [0.02, 0.12, 0.42]),
        ([-0.265, 0.0, 0.0], [0.02, 0.12, 0.42]),
    ] {
        s.cube(Skin::Matte, at, size, grey);
    }
    match seed % 3 {
        0 => s.cube(
            Skin::Matte,
            [0.0, 0.03, 0.0],
            [0.38, 0.20, 0.28],
            [0.24, 0.20, 0.32],
        ),
        1 => {
            // Ordinateur et chaussures.
            s.cube(Skin::Metal, [-0.08, 0.03, 0.0], [0.32, 0.025, 0.24], STEEL);
            s.cube(Skin::Satin, [0.18, 0.03, 0.05], [0.10, 0.10, 0.27], BLACK);
        }
        _ => s.cube(
            Skin::Satin,
            [0.05, 0.03, 0.0],
            [0.34, 0.11, 0.30],
            [0.16, 0.24, 0.36],
        ),
    }
    s
}

/// Fait glisser les marches et les tapis d'un motif, en boucle.
fn roll(
    time: Res<Time>,
    rooms: Query<&Visibility, With<Furnished>>,
    mut all: Query<(&Rolling, &mut Transform)>,
) {
    if rooms.iter().all(|v| *v == Visibility::Hidden) {
        return;
    }
    for (r, mut tf) in &mut all {
        let turns = r.speed * time.elapsed_secs() / r.step.xz().length().max(1e-3);
        tf.translation = r.home + r.step * turns.rem_euclid(1.0);
    }
}

/// Mobilier, lampes et bagages ne sont dessinés qu'aux abords du bâtiment.
fn show_when_near(
    cam: Query<&Transform, crate::core::MainCamera>,
    mut rooms: Query<(&Furnished, &mut Visibility)>,
) {
    let Ok(cam) = cam.single() else { return };
    let eye = cam.translation;
    for (room, mut vis) in &mut rooms {
        let near = eye.xz().clamp(room.min, room.max);
        let want = if near.extend(0.0).distance(eye.xzy()) < SHOW_DIST {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        vis.set_if_neq(want);
    }
}

/// Place et cap sur l'ovale du tapis, à `at` m du début.
fn on_belt(at: f32) -> (Vec2, f32) {
    let turn = PI * BELT_R;
    let side = 2.0 * BELT_HALF;
    let at = at.rem_euclid(2.0 * (side + turn));
    let (half, at) = if at < side + turn {
        (1.0, at)
    } else {
        (-1.0, at - side - turn)
    };
    let (p, heading) = if at < side {
        (Vec2::new(at - BELT_HALF, BELT_R), 0.0)
    } else {
        let a = (at - side) / BELT_R;
        (Vec2::new(BELT_HALF + BELT_R * a.sin(), BELT_R * a.cos()), a)
    };
    (p * half, heading + if half < 0.0 { PI } else { 0.0 })
}

fn run_belts(
    time: Res<Time>,
    rooms: Query<&Visibility, With<Furnished>>,
    mut bags: Query<(&mut OnBelt, &mut Transform)>,
) {
    if rooms.iter().all(|v| *v == Visibility::Hidden) {
        return;
    }
    let lap = 2.0 * (2.0 * BELT_HALF + PI * BELT_R);
    for (mut bag, mut tf) in &mut bags {
        bag.at = (bag.at + BELT_SPEED * time.delta_secs()).rem_euclid(lap);
        let (p, heading) = on_belt(bag.at);
        let [cx, cz] = CAROUSELS[bag.belt];
        tf.translation = Vec3::new(cx + p.x, 0.36, cz + p.y);
        tf.rotation = Quat::from_rotation_y(heading.rem_euclid(TAU));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::npc::walk::{BODY_MARGIN, WalkMap};
    use crate::traffic::rules::{WallGrid, path_clearance};

    fn names() -> Names {
        super::super::site::test_profile().names
    }

    /// Les murs du terrain tels que les passants les connaissent (auvent compris), ramenés dans le
    /// repère local.
    fn walls() -> WallGrid {
        let p = super::super::site::test_profile();
        let mid = world(&p, 0.0, 0.0);
        let all = super::super::walls_of(&p);
        WallGrid::new(all.into_iter().map(|(a, b)| (a - mid, b - mid)), 20.0)
    }

    /// On entre, on traverse le contrôle, on rejoint chaque porte et on sort sur le tarmac.
    #[test]
    fn every_lane_and_door_is_open() {
        let walls = walls();
        for lane in lanes() {
            let points: Vec<Vec2> = lane.iter().map(|p| Vec2::from(*p)).collect();
            let clear = path_clearance(&walls, &points, 0.3, 1.1);
            assert!(clear >= 0.32, "allée {lane:?} : {clear} m");
        }
        for i in 0..plan::GATES.len() {
            let x = gate_door(i);
            let out = [Vec2::new(x, -19.0), Vec2::new(x, -HZ - 4.0)];
            assert!(path_clearance(&walls, &out, 0.2, 1.1) > 0.4, "porte {i}");
        }
        // Une voiture, elle, ne passe pas entre les bornes.
        assert!(walls.clearance(Vec2::new(DOORS[0], HZ + 1.6), 2.0) < 0.9);
    }

    /// Chacun a la place de bouger : il doit pouvoir s'enfuir de son poste.
    #[test]
    fn nobody_stands_in_a_wall_or_in_someone_else() {
        let walls = walls();
        let all = people(&names());
        assert!((40..90).contains(&all.len()), "{} personnes", all.len());
        for (i, (at, ..)) in all.iter().enumerate() {
            let at = Vec2::from(*at);
            let clear = walls.clearance(at, 1.0);
            assert!(clear >= BODY_MARGIN, "{at} : {clear} m");
            for (other, ..) in &all[..i] {
                assert!(at.distance(Vec2::from(*other)) > 0.5, "deux en {at}");
            }
        }
    }

    /// Les allées se tiennent : aucun passant ne finit dans un cul-de-sac isolé.
    #[test]
    fn lanes_are_joined() {
        let strips: Vec<crate::npc::walk::Strip> = lanes()
            .into_iter()
            .map(|l| crate::npc::walk::Strip {
                points: l.into_iter().map(Vec2::from).collect(),
                room: 0.4,
            })
            .collect();
        let ends: Vec<(Vec2, usize)> = strips
            .iter()
            .enumerate()
            .flat_map(|(i, s)| [(s.points[0], i), (s.points[1], i)])
            .collect();
        let map = WalkMap::new(strips, walls(), Vec::new());
        let mut rng = mapgen::rng::XorShift64::new(3);
        let alone = ends
            .iter()
            .filter(|(p, i)| map.next(*p, Some(*i), None, &[], &mut rng).is_none())
            .count();
        // Seuls les bouts du hall, de l'esplanade et des salles d'embarquement finissent là.
        assert!(alone <= 12, "{alone} culs-de-sac");
    }

    #[test]
    fn the_hall_is_furnished_within_budget() {
        let s = interior(&names());
        assert!(
            (30_000..260_000).contains(&s.triangles()),
            "{} triangles",
            s.triangles()
        );
        assert!(s.solids.len() < 600, "{} volumes", s.solids.len());
        for (i, part) in s.parts.iter().enumerate() {
            assert_eq!(part.colors.len(), part.positions.len(), "matière {i}");
        }
    }

    #[test]
    fn the_upper_floor_is_furnished_within_budget() {
        let s = upper::upper(&names());
        assert!(
            (30_000..260_000).contains(&s.triangles()),
            "{} triangles",
            s.triangles()
        );
        assert!(s.solids.len() < 600, "{} volumes", s.solids.len());
        // Rien de l'étage ne gêne ceux d'en bas : la dalle commence au-dessus des têtes.
        for b in &s.solids {
            assert!(b.min[1] >= levels::FLOOR_Y - levels::SLAB - 0.01, "{b:?}");
        }
    }

    /// Distance de `p` au volume le plus proche qui barre le passage à quelqu'un de l'étage.
    fn room_upstairs(set: &Set, p: Vec2) -> f32 {
        let (feet, head) = (levels::FLOOR_Y + 0.3, levels::FLOOR_Y + 1.7);
        let barrier = set
            .solids
            .iter()
            .filter(|b| b.min[1] < head && b.max[1] > feet);
        barrier
            .map(|b| {
                let (lo, hi) = (Vec2::new(b.min[0], b.min[2]), Vec2::new(b.max[0], b.max[2]));
                p.distance(p.clamp(lo, hi))
            })
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn everyone_upstairs_has_room_and_a_floor() {
        let set = upper::upper(&names());
        let slabs = levels::slabs();
        let roles = cast(&names(), Vec2::ZERO);
        assert!((60..110).contains(&roles.len()), "{} rôles", roles.len());
        for role in roles.iter().filter(|r| r.at.y > 1.0) {
            let at = role.at.xz();
            let room = room_upstairs(&set, at);
            assert!(room > 0.12, "{:?} en {at} : {room} m", role.act);
            let end = role.walk_to.map_or(at, |w| w.xz());
            for k in 0..=100 {
                let p = at.lerp(end, k as f32 / 100.0);
                let held = slabs
                    .iter()
                    .any(|b| (b[0]..=b[2]).contains(&p.x) && (b[1]..=b[3]).contains(&p.y));
                assert!(held, "au-dessus du vide en {p}");
                assert!(k == 0 || room_upstairs(&set, p) > 0.2, "mur en {p}");
            }
        }
    }

    /// En haut des escaliers, on rejoint chaque passerelle sans enjamber un garde-corps.
    #[test]
    fn the_way_from_the_escalators_to_the_bridges_is_open() {
        let set = upper::upper(&names());
        for i in 0..plan::GATES.len() {
            let a = upper::arm(i);
            let path = [
                [a + 0.75, -9.4],
                [a + 0.75, -17.0],
                [a + 0.75, -23.0],
                [a, -24.6],
            ];
            for w in path.windows(2) {
                for k in 0..=40 {
                    let p = Vec2::from(w[0]).lerp(Vec2::from(w[1]), k as f32 / 40.0);
                    let room = room_upstairs(&set, p);
                    assert!(room > 0.32, "porte {i}, {p} : {room} m");
                }
            }
        }
        for k in 0..levels::CORES.len() {
            for stair in levels::escalators(k) {
                let way = (Vec2::from(stair.head) - Vec2::from(stair.foot)).normalize();
                let top = Vec2::from(stair.head) + way * 0.6;
                assert!(room_upstairs(&set, top) > 0.4, "sortie d'escalier {k}");
            }
        }
    }

    #[test]
    fn bags_go_round_without_jumping() {
        let lap = 2.0 * (2.0 * BELT_HALF + PI * BELT_R);
        let mut last = on_belt(0.0).0;
        for k in 1..=400 {
            let (p, _) = on_belt(lap * k as f32 / 400.0);
            let step = p.distance(last);
            assert!(step < lap / 400.0 * 1.05, "saut de {step} m");
            last = p;
        }
    }
}
