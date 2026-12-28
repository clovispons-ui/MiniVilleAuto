//! La cabine des avions de ligne (hors plan) : on entre par la porte, on remonte l'allée entre les
//! passagers, et c'est au siège du commandant qu'on prend les commandes.
//!
//! La cabine est une pièce posée dans l'avion : décor, volumes pleins et plancher sont dans le
//! repère de l'appareil (nez vers -Z). Elle n'existe pour le joueur qu'à l'arrêt : la porte est
//! alors ouverte, et le corps de l'avion ne l'arrête plus (`open_cabins`). En vol, l'appareil
//! redevient un bloc.
//!
//! On monte par la passerelle, ou depuis le sol avec E quand l'avion est posé ailleurs.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::aircraft::{Aircraft, Craft, docked};
use super::hull;
use super::levels::{AIRLINER_DOOR, FLOOR_Y, TerminalLevels};
use crate::core::{AppState, DrivenBy, GameLayer, GameSet, Player, PlayerMode, VehicleHealth};
use crate::interior::Decorator;
use crate::interior::furniture::{BLACK, STEEL, WHITE};
use crate::interior::print;
use crate::interior::set::{Rgb, Set, Skin};
use crate::map::to_mesh;
use crate::npc::extras::{Role, Stage, close_stage};
use crate::player::HEIGHT;
use crate::player::rig::{look::Look, pose::Act};

/// Bouts de la cabine, et cloison du poste de pilotage (z, repère de l'avion).
const TAIL: f32 = 7.4;
const COCKPIT: f32 = -14.55;
const NOSE: f32 = -16.35;
/// Demi-largeur du plancher et hauteur sous plafond (m).
const HALF: f32 = 1.72;
const TALL: f32 = 2.28;
/// Rangées : première, pas, nombre ; les premières sont en classe affaires, à quatre par rang.
const FIRST_ROW: f32 = -11.1;
const PITCH: f32 = 0.86;
const ROWS: usize = 21;
const BUSINESS: usize = 3;
/// Milieu des sièges de chaque côté de l'allée.
const ECONOMY: [f32; 3] = [0.68, 1.09, 1.50];
const COMFORT: [f32; 2] = [0.80, 1.36];
/// Hublots de la coque (voir `models::airliner`) : premier, pas, demi-largeur, bas et haut.
const PANE_Z: f32 = -12.6;
const PANE_STEP: f32 = 0.95;
const PANE_HALF: f32 = 0.16;
const PANE_Y: [f32; 2] = [4.32, 4.78];
/// Demi-largeur de la porte avant droite.
const HATCH_HALF: f32 = 0.5;

/// Le joueur prend les commandes d'ici (repère de l'avion), à cette distance (m).
const HELM: Vec3 = Vec3::new(0.0, FLOOR_Y, -15.0);
const HELM_REACH: f32 = 0.95;
/// Où il se retrouve en montant du sol, ou en quittant les commandes.
const VESTIBULE: Vec3 = Vec3::new(0.0, FLOOR_Y, -13.6);
/// La cabine est dessinée à moins de cette distance (m) de la porte, ses passagers à moins de :
const SHOW: f32 = 34.0;
const SEATED: f32 = 17.0;
const EMPTIED: f32 = 45.0;

const SEAT_BLUE: Rgb = [0.13, 0.19, 0.31];
const LEATHER: Rgb = [0.34, 0.25, 0.17];
const LINING: Rgb = [0.80, 0.81, 0.82];
const CARPET: Rgb = [0.16, 0.18, 0.24];
const WARM: Rgb = [1.25, 1.12, 0.92];

/// Marque la racine de la cabine d'un avion.
#[derive(Component)]
struct Cabin;

/// La porte avant droite, visible quand elle est fermée.
#[derive(Component)]
struct Hatch;

/// Les passagers à bord de l'avion `plane`.
#[derive(Component)]
struct Aboard {
    plane: Entity,
}

/// La cabine, construite une fois et partagée par tous les avions de ligne.
#[derive(Resource)]
pub(super) struct CabinKit {
    parts: Vec<(Handle<Mesh>, Handle<StandardMaterial>)>,
    solids: Collider,
    hatch: Handle<Mesh>,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(OnExit(AppState::Loading), build_kit)
        .add_systems(
            Update,
            (fit_out, open_cabins, fill_seats)
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

// --- Décor ----------------------------------------------------------------------------------

fn seat_columns(row: usize) -> &'static [f32] {
    if row < BUSINESS { &COMFORT } else { &ECONOMY }
}

fn row_z(row: usize) -> f32 {
    FIRST_ROW
        + PITCH * row as f32
        + if row >= BUSINESS {
            0.45
        } else {
            0.1 * row as f32
        }
}

/// Toute la cabine, plancher à `FLOOR_Y`.
fn cabin() -> Set {
    let mut s = Set::new(3_207);
    let y = FLOOR_Y;
    lining(&mut s);
    // Plancher : on marche dessus (`TerminalLevels`), le volume n'est là que pour la caméra.
    s.slab(
        Skin::Matte,
        [-HALF - 0.1, y - 0.06, NOSE],
        [HALF + 0.1, y, TAIL],
        CARPET,
    );
    s.solid([-HALF, y - 0.4, NOSE], [HALF, y - 0.22, TAIL]);
    s.solid([-HALF, y + TALL, NOSE], [HALF, y + TALL + 0.3, TAIL]);
    // Flancs : pleins, sauf la porte.
    let (a, b) = (AIRLINER_DOOR.z - HATCH_HALF, AIRLINER_DOOR.z + HATCH_HALF);
    s.solid([-HALF - 0.3, y, NOSE], [-HALF, y + TALL, TAIL]);
    s.solid([HALF, y, NOSE], [HALF + 0.3, y + TALL, a]);
    s.solid([HALF, y, b], [HALF + 0.3, y + TALL, TAIL]);
    for row in 0..ROWS {
        for side in [-1.0_f32, 1.0] {
            seats(&mut s, row, side);
        }
    }
    galley(&mut s);
    cockpit(&mut s);
    // Bandes lumineuses au plafond, balisage au sol.
    for x in [-0.55_f32, 0.55] {
        s.cube(
            Skin::Glow,
            [x, y + TALL - 0.05, (FIRST_ROW + TAIL) / 2.0],
            [0.10, 0.03, TAIL - FIRST_ROW],
            WARM,
        );
    }
    for k in 0..24 {
        for x in [-0.41_f32, 0.41] {
            s.cube(
                Skin::Glow,
                [x, y + 0.004, -11.6 + 0.8 * k as f32],
                [0.03, 0.006, 0.12],
                [0.9, 0.8, 0.4],
            );
        }
    }
    s
}

/// L'habillage courbe : flancs percés de hublots, coffres à bagages, plafond.
fn lining(s: &mut Set) {
    let y = FLOOR_Y;
    // Profil d'un côté, du plancher au milieu du plafond (x, y).
    let profile = [
        [1.76, y],
        [1.86, y + 0.5],
        [1.88, PANE_Y[0]],
        [1.85, PANE_Y[1]],
        [1.70, y + 1.66],
        [1.18, y + 1.72],
        [1.02, y + 2.12],
        [0.62, y + TALL],
        [0.0, y + TALL],
    ];
    let shade = [0.98, 1.0, 1.0, 1.0, 0.92, 1.04, 0.96, 1.0];
    // Coupes le long de l'avion : aux bords des hublots et de la porte.
    let mut cuts = vec![COCKPIT, TAIL];
    let panes = ((TAIL - PANE_Z) / PANE_STEP) as usize;
    let pane = |k: usize| PANE_Z + PANE_STEP * k as f32;
    for k in 0..=panes {
        cuts.extend([pane(k) - PANE_HALF, pane(k) + PANE_HALF]);
    }
    let door = [AIRLINER_DOOR.z - HATCH_HALF, AIRLINER_DOOR.z + HATCH_HALF];
    cuts.extend(door);
    cuts.retain(|z| (COCKPIT..=TAIL).contains(z));
    cuts.sort_by(f32::total_cmp);
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let mid = (a + b) / 2.0;
        if b - a < 1e-3 {
            continue;
        }
        let glazed = (0..=panes).any(|k| (mid - pane(k)).abs() < PANE_HALF);
        for side in [-1.0_f32, 1.0] {
            let open = side > 0.0 && (door[0]..door[1]).contains(&mid);
            for (i, p) in profile.windows(2).enumerate() {
                let ([x0, y0], [x1, y1]) = (p[0], p[1]);
                if (glazed && i == 2) || (open && i < 5) {
                    continue;
                }
                let inward = [y0 - y1, x1 - x0];
                let len = inward[0].hypot(inward[1]).max(1e-4);
                let mut n = [inward[0] / len * side, inward[1] / len, 0.0];
                // Vers l'axe de la cabine : contre les flancs, sous le plafond.
                if n[0] * side > 0.0 || n[1] > 0.0 && i > 4 {
                    n = n.map(|v| -v);
                }
                s.face(
                    Skin::Satin,
                    [
                        [side * x0, y0, a],
                        [side * x0, y0, b],
                        [side * x1, y1, b],
                        [side * x1, y1, a],
                    ],
                    n,
                    LINING.map(|c| c * shade[i]),
                );
            }
        }
    }
    // Encadrement des hublots, store baissé sur l'un d'eux de temps en temps.
    for k in 0..=panes {
        let z = pane(k);
        if z < COCKPIT + 0.3 || z > TAIL - 0.3 {
            continue;
        }
        for side in [-1.0_f32, 1.0] {
            let x = side * 1.865;
            let (lo, hi) = (PANE_Y[0], PANE_Y[1]);
            for (at, size) in [
                ([x, lo - 0.03, z], [0.05, 0.04, 0.40]),
                ([x, hi - 0.01, z], [0.05, 0.04, 0.40]),
                ([x, lo, z - 0.18], [0.05, hi - lo, 0.04]),
                ([x, lo, z + 0.18], [0.05, hi - lo, 0.04]),
            ] {
                s.cube(Skin::Satin, at, size, WHITE);
            }
            if s.roll() < 0.12 {
                let h = 0.22;
                s.cube(Skin::Matte, [x, hi - h, z], [0.03, h, 0.32], WHITE);
            }
        }
    }
    // Portes des coffres : un joint tous les 1,7 m.
    for k in 0..11 {
        let z = FIRST_ROW - 0.4 + 1.72 * k as f32;
        for side in [-1.0_f32, 1.0] {
            s.bar(
                Skin::Satin,
                [side * 1.19, y + 1.71, z],
                [side * 1.02, y + 2.12, z],
                0.012,
                [0.45, 0.46, 0.48],
            );
            s.cube(
                Skin::Metal,
                [side * 1.10, y + 1.78, z + 0.86],
                [0.03, 0.03, 0.16],
                STEEL,
            );
        }
    }
    // Cloison du fond, avec ses toilettes.
    s.slab(
        Skin::Satin,
        [-1.9, y, TAIL],
        [1.9, y + TALL + 0.05, TAIL + 0.06],
        LINING.map(|c| c * 0.9),
    );
    s.solid([-1.9, y, TAIL - 0.02], [1.9, y + TALL, TAIL + 0.3]);
    for x in [-1.0_f32, 1.0] {
        s.cube(
            Skin::Satin,
            [x, y, TAIL - 0.02],
            [0.72, 1.95, 0.03],
            [0.62, 0.65, 0.69],
        );
        s.cube(
            Skin::Glow,
            [x, y + 1.98, TAIL - 0.02],
            [0.22, 0.07, 0.03],
            [0.25, 1.2, 0.45],
        );
    }
}

/// Les sièges d'un côté d'une rangée, tournés vers le nez.
fn seats(s: &mut Set, row: usize, side: f32) {
    let z = row_z(row);
    let y = FLOOR_Y;
    let (w, color) = if row < BUSINESS {
        (0.50, LEATHER)
    } else {
        (0.39, SEAT_BLUE)
    };
    let columns = seat_columns(row);
    for x in columns {
        let x = side * x;
        s.cube(Skin::Matte, [x, y + 0.30, z], [w, 0.14, 0.44], color);
        s.cube(Skin::Matte, [x, y + 0.44, z + 0.24], [w, 0.62, 0.11], color);
        s.cube(
            Skin::Matte,
            [x, y + 1.02, z + 0.25],
            [w * 0.74, 0.17, 0.09],
            color.map(|c| c * 1.25),
        );
        // Écran et tablette au dos.
        s.cube(
            Skin::Satin,
            [x, y + 0.80, z + 0.30],
            [w * 0.66, 0.18, 0.02],
            BLACK,
        );
        s.picture(
            Skin::Screen,
            [x, y + 0.89, z + 0.312],
            (w * 0.60, 0.15),
            if (row * 3 + (x * 10.0) as usize).is_multiple_of(3) {
                print::WORLD
            } else {
                print::FILM
            },
        );
        s.cube(
            Skin::Satin,
            [x, y + 0.56, z + 0.305],
            [w * 0.86, 0.20, 0.02],
            [0.60, 0.61, 0.63],
        );
    }
    let (near, far) = (columns[0], columns[columns.len() - 1]);
    let half = w / 2.0;
    // Accoudoirs et pieds.
    let mut rests = vec![near - half - 0.015, far + half + 0.015];
    rests.extend(columns.windows(2).map(|c| (c[0] + c[1]) / 2.0));
    for x in rests {
        s.cube(
            Skin::Satin,
            [side * x, y + 0.54, z + 0.04],
            [0.045, 0.05, 0.40],
            [0.25, 0.26, 0.28],
        );
    }
    for x in [near, far] {
        s.cube(
            Skin::Metal,
            [side * x, y, z + 0.06],
            [0.05, 0.30, 0.36],
            STEEL,
        );
    }
    let (a, b) = (side * (near - half - 0.03), side * (far + half + 0.05));
    s.solid([a.min(b), y, z - 0.10], [a.max(b), y + 1.05, z + 0.30]);
}

/// L'office, en face de la porte, et la cloison de la classe affaires.
fn galley(s: &mut Set) {
    let y = FLOOR_Y;
    // Chariots et fours, contre la porte gauche condamnée.
    let (a, b) = (-14.4, -12.7);
    s.slab(
        Skin::Metal,
        [-1.74, y, a],
        [-1.06, y + 1.02, b],
        [0.60, 0.62, 0.65],
    );
    s.slab(
        Skin::Satin,
        [-1.74, y + 1.02, a],
        [-1.02, y + 1.06, b],
        [0.30, 0.32, 0.35],
    );
    s.slab(
        Skin::Metal,
        [-1.74, y + 1.42, a],
        [-1.24, y + 2.0, b],
        [0.60, 0.62, 0.65],
    );
    s.solid([-1.74, y, a], [-1.02, y + 2.0, b]);
    for k in 0..4 {
        let z = a + 0.24 + 0.42 * k as f32;
        s.cube(
            Skin::Satin,
            [-1.05, y + 0.10, z],
            [0.02, 0.84, 0.36],
            [0.42, 0.45, 0.50],
        );
        s.cube(Skin::Metal, [-1.03, y + 0.74, z], [0.03, 0.03, 0.22], STEEL);
        s.cube(
            Skin::Satin,
            [-1.23, y + 1.50, z],
            [0.02, 0.40, 0.34],
            [0.36, 0.38, 0.42],
        );
    }
    for (k, c) in [[0.70, 0.18, 0.12], [0.86, 0.86, 0.84], [0.20, 0.32, 0.18]]
        .into_iter()
        .enumerate()
    {
        s.tube(
            Skin::Satin,
            [-1.35, y + 1.06, -14.1 + 0.22 * k as f32],
            0.05,
            0.2,
            c,
        );
    }
    // Cloisons basses entre l'entrée et la cabine.
    for side in [-1.0_f32, 1.0] {
        let (a, b) = (side * 0.52, side * 1.84);
        s.slab(
            Skin::Satin,
            [a.min(b), y, -12.28],
            [a.max(b), y + 1.66, -12.22],
            [0.56, 0.50, 0.42],
        );
        s.solid([a.min(b), y, -12.34], [a.max(b), y + 1.66, -12.16]);
    }
}

/// Le poste de pilotage : porte ouverte, deux sièges, planche de bord, plafonnier.
fn cockpit(s: &mut Set) {
    let y = FLOOR_Y;
    let wall = [0.52, 0.55, 0.57];
    for side in [-1.0_f32, 1.0] {
        let (a, b) = (side * 0.42, side * 1.9);
        for (z, n) in [(COCKPIT, 1.0), (COCKPIT - 0.08, -1.0)] {
            s.face(
                Skin::Satin,
                [[a, y, z], [b, y, z], [b, y + TALL, z], [a, y + TALL, z]],
                [0.0, 0.0, n],
                LINING.map(|c| c * 0.92),
            );
        }
        s.solid([a.min(b), y, COCKPIT - 0.1], [a.max(b), y + TALL, COCKPIT]);
        // Flancs bas du poste : la coque s'y resserre.
        s.face(
            Skin::Satin,
            [
                [side * 1.62, y, COCKPIT],
                [side * 1.18, y, NOSE],
                [side * 1.24, y + 0.86, NOSE],
                [side * 1.72, y + 0.86, COCKPIT],
            ],
            [-side, 0.0, 0.0],
            wall,
        );
        s.solid(
            [(side * 0.30).min(side * 1.7), y, -15.95],
            [(side * 0.30).max(side * 1.7), y + 1.1, -14.85],
        );
    }
    // Porte rabattue contre la cloison.
    s.slab(
        Skin::Satin,
        [0.44, y, COCKPIT + 0.01],
        [1.12, y + 1.95, COCKPIT + 0.05],
        [0.66, 0.68, 0.71],
    );
    s.slab(
        Skin::Satin,
        [-0.42, y + 1.98, COCKPIT - 0.08],
        [0.42, y + TALL, COCKPIT],
        LINING,
    );
    s.solid([-0.42, y + 1.98, COCKPIT - 0.1], [0.42, y + TALL, COCKPIT]);
    // Planche de bord, écrans, casquette, manettes.
    s.slab(
        Skin::Satin,
        [-1.16, y, NOSE],
        [1.16, y + 0.72, NOSE + 0.22],
        [0.22, 0.24, 0.26],
    );
    s.slab(
        Skin::Matte,
        [-1.2, y + 0.72, NOSE - 0.1],
        [1.2, y + 0.77, NOSE + 0.30],
        [0.08, 0.08, 0.09],
    );
    s.solid([-1.3, y, NOSE - 0.2], [1.3, y + 1.0, NOSE + 0.3]);
    for (k, x) in [-0.86_f32, -0.42, 0.0, 0.42, 0.86].into_iter().enumerate() {
        s.cube(
            Skin::Satin,
            [x, y + 0.38, NOSE + 0.225],
            [0.36, 0.30, 0.02],
            BLACK,
        );
        s.picture(
            Skin::Screen,
            [x, y + 0.53, NOSE + 0.24],
            (0.32, 0.26),
            if k == 2 {
                print::WORLD
            } else {
                print::LANDSCAPE
            },
        );
    }
    s.block(
        Skin::Satin,
        [0.0, y, -15.72],
        [0.34, 0.62, 0.9],
        [0.26, 0.28, 0.30],
    );
    for (k, x) in [-0.09_f32, -0.03, 0.03, 0.09].into_iter().enumerate() {
        s.bar(
            Skin::Metal,
            [x, y + 0.62, -15.9],
            [x, y + 0.78, -15.86 + 0.02 * k as f32],
            0.012,
            WHITE,
        );
    }
    for x in [-0.5_f32, 0.5] {
        // Siège, puis manche.
        s.cube(
            Skin::Matte,
            [x, y + 0.24, -15.2],
            [0.48, 0.14, 0.48],
            [0.20, 0.20, 0.22],
        );
        s.cube(
            Skin::Matte,
            [x, y + 0.38, -14.94],
            [0.48, 0.66, 0.12],
            [0.20, 0.20, 0.22],
        );
        s.cube(
            Skin::Matte,
            [x, y + 1.04, -14.94],
            [0.28, 0.16, 0.10],
            [0.20, 0.20, 0.22],
        );
        s.bar(
            Skin::Metal,
            [x, y + 0.1, -15.9],
            [x, y + 0.62, -15.74],
            0.025,
            BLACK,
        );
        s.cube(
            Skin::Satin,
            [x, y + 0.62, -15.72],
            [0.30, 0.05, 0.05],
            BLACK,
        );
    }
    // Panneau du plafond, ses voyants.
    s.slab(
        Skin::Satin,
        [-0.42, y + 1.86, -15.9],
        [0.42, y + 1.93, COCKPIT - 0.1],
        [0.24, 0.26, 0.28],
    );
    for i in 0..7 {
        for k in 0..5 {
            let at = [-0.33 + 0.11 * i as f32, y + 1.85, -15.75 + 0.22 * k as f32];
            let c = match (i * 5 + k * 3) % 7 {
                0 => [1.2, 0.5, 0.1],
                1 | 4 => [0.25, 1.1, 0.4],
                _ => [0.16, 0.17, 0.18],
            };
            s.cube(Skin::Glow, at, [0.04, 0.015, 0.05], c);
        }
    }
    // Montants du pare-brise, vus de l'intérieur.
    for x in [-1.28_f32, 0.0, 1.28] {
        s.bar(
            Skin::Satin,
            [x * 0.92, y + 0.78, NOSE - 0.12],
            [x * 0.62, y + 1.72, NOSE + 0.46],
            0.05,
            wall,
        );
    }
    s.face(
        Skin::Satin,
        [
            [-0.95, y + 1.68, NOSE + 0.44],
            [0.95, y + 1.68, NOSE + 0.44],
            [1.0, y + TALL, COCKPIT],
            [-1.0, y + TALL, COCKPIT],
        ],
        [0.0, -1.0, 0.2],
        LINING.map(|c| c * 0.8),
    );
}

// --- Bevy -----------------------------------------------------------------------------------

fn build_kit(
    mut commands: Commands,
    mut deco: Decorator,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let skins = deco.skins(&mut materials);
    let set = cabin();
    let boxes = set.solids.iter().map(|b| {
        let (min, max) = (Vec3::from(b.min), Vec3::from(b.max));
        let size = (max - min).max(Vec3::splat(0.01));
        let shape = Collider::cuboid(size.x, size.y, size.z);
        ((min + max) / 2.0, Quat::IDENTITY, shape)
    });
    let solids = Collider::compound(boxes.collect());
    let parts = Skin::ALL
        .into_iter()
        .zip(set.parts)
        .filter(|(_, data)| !data.is_empty())
        .map(|(skin, data)| {
            let mesh = meshes.add(to_mesh(data));
            (mesh, skins[skin as usize].clone())
        })
        .collect();
    commands.insert_resource(CabinKit {
        parts,
        solids,
        hatch: meshes.add(to_mesh(hull::hatch())),
    });
}

/// Pose sa cabine et sa porte dans chaque avion de ligne neuf.
#[allow(clippy::type_complexity)] // requête filtrée de Bevy
fn fit_out(
    mut commands: Commands,
    kit: Option<Res<CabinKit>>,
    paints: Option<Res<super::Paints>>,
    fresh: Query<(Entity, &Aircraft), Added<Aircraft>>,
) {
    let (Some(kit), Some(paints)) = (kit, paints) else {
        return;
    };
    for (plane, a) in &fresh {
        if !matches!(a.craft, Craft::Airliner(_)) {
            continue;
        }
        let root = commands
            .spawn((
                Name::new("Cabine"),
                Cabin,
                Visibility::Hidden,
                Transform::default(),
                kit.solids.clone(),
                ColliderDisabled,
                CollisionLayers::new(GameLayer::Building, [GameLayer::Player, GameLayer::Police]),
                ChildOf(plane),
            ))
            .id();
        for (mesh, material) in &kit.parts {
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                bevy::light::NotShadowCaster,
                ChildOf(root),
            ));
        }
        for z in [-13.0_f32, -6.0, 2.5] {
            commands.spawn((
                Name::new("Plafonnier de cabine"),
                PointLight {
                    color: Color::srgb(1.0, 0.94, 0.84),
                    intensity: 60_000.0,
                    range: 9.0,
                    ..default()
                },
                Transform::from_xyz(0.0, FLOOR_Y + 1.95, z),
                ChildOf(root),
            ));
        }
        commands.spawn((
            Name::new("Porte avant"),
            Hatch,
            Mesh3d(kit.hatch.clone()),
            MeshMaterial3d(paints.glossy.clone()),
            Transform::default(),
            Visibility::Inherited,
            ChildOf(plane),
        ));
    }
}

/// Dans quel avion à l'arrêt sont ces pieds, et où (repère de l'avion).
fn aboard(tf: &Transform, feet: Vec3) -> Option<Vec3> {
    let local = tf.rotation.inverse() * (feet - tf.translation);
    let inside = local.x.abs() < HALF + 0.35
        && (NOSE..TAIL + 0.1).contains(&local.z)
        && (local.y - FLOOR_Y).abs() < 1.2;
    inside.then_some(local)
}

/// Un avion de ligne entier, posé, à l'arrêt et sans pilote.
pub(super) fn boardable(tf: &Transform, a: &Aircraft, hp: &VehicleHealth, driven: bool) -> bool {
    matches!(a.craft, Craft::Airliner(_)) && !driven && hp.hp > 0.0 && a.at_rest(tf)
}

/// Ouvre les cabines des avions à l'arrêt : porte, plancher, volumes, décor. Un avion ouvert
/// n'arrête plus le joueur : ce sont les cloisons de sa cabine qui le font.
#[allow(clippy::type_complexity)] // requête filtrée de Bevy
fn open_cabins(
    mut commands: Commands,
    player: Single<&Transform, With<Player>>,
    levels: Option<ResMut<TerminalLevels>>,
    planes: Query<
        (
            Entity,
            &Transform,
            &Aircraft,
            &VehicleHealth,
            Has<DrivenBy>,
            &Children,
            &CollisionLayers,
        ),
        Without<Player>,
    >,
    mut cabins: Query<(&mut Visibility, Has<ColliderDisabled>), (With<Cabin>, Without<Hatch>)>,
    mut hatches: Query<&mut Visibility, (With<Hatch>, Without<Cabin>)>,
) {
    let Some(mut levels) = levels else { return };
    let me = player.translation;
    let mut floors = Vec::new();
    for (plane, tf, a, hp, driven, children, layers) in &planes {
        if !matches!(a.craft, Craft::Airliner(_)) {
            continue;
        }
        let open = boardable(tf, a, hp, driven);
        let door = tf.translation + tf.rotation * AIRLINER_DOOR;
        let near = open && door.distance(me) < SHOW;
        if open {
            floors.push((tf.translation, tf.rotation));
        }
        // À bord, il s'efface tout à fait : une balle tirée de l'intérieur le toucherait aussitôt.
        let feet = me - Vec3::Y * (HEIGHT / 2.0);
        let filter = if open && aboard(tf, feet).is_some() {
            CollisionLayers::NONE
        } else if open {
            CollisionLayers::new(GameLayer::Vehicle, [GameLayer::Vehicle, GameLayer::Police])
        } else {
            CollisionLayers::new(
                GameLayer::Vehicle,
                [GameLayer::Vehicle, GameLayer::Player, GameLayer::Police],
            )
        };
        if *layers != filter {
            commands.entity(plane).insert(filter);
        }
        let show = |yes: bool| {
            if yes {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            }
        };
        for &child in children {
            if let Ok((mut vis, disabled)) = cabins.get_mut(child) {
                vis.set_if_neq(show(near));
                if near && disabled {
                    commands.entity(child).remove::<ColliderDisabled>();
                } else if !near && !disabled {
                    commands.entity(child).insert(ColliderDisabled);
                }
            }
            if let Ok(mut vis) = hatches.get_mut(child) {
                vis.set_if_neq(show(!near));
            }
        }
    }
    levels.set_cabins(floors);
}

/// Les occupants : passagers, personnel, copilote. Places dans le repère de l'avion.
fn passengers(seed: u64) -> Vec<Role> {
    let ahead = Vec2::NEG_Y;
    let mut all = Vec::new();
    let mut n = seed;
    for row in 0..ROWS {
        for side in [-1.0_f32, 1.0] {
            for (k, x) in seat_columns(row).iter().enumerate() {
                n = n
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                // Une place sur quatre ou cinq : la cabine paraît remplie, sans cent personnes.
                if (n >> 33) % 9 >= 2 {
                    continue;
                }
                let at = Vec3::new(side * x, FLOOR_Y, row_z(row) + 0.02);
                let look = Look::civilian((seed + row as u64 * 7 + k as u64) % 56);
                all.push(Role::new(at, ahead, Act::Sit, look));
            }
        }
    }
    all.push(Role::new(
        Vec3::new(-0.62, FLOOR_Y, -13.1),
        Vec2::X,
        Act::Talk,
        Look::staff(580 + seed % 9, [0.10, 0.16, 0.27]),
    ));
    all.push(Role::new(
        Vec3::new(0.5, FLOOR_Y - 0.10, -15.12),
        ahead,
        Act::Sit,
        Look::staff(590 + seed % 5, [0.07, 0.08, 0.13]),
    ));
    for role in &mut all {
        role.cramped = true;
    }
    all
}

/// Fait asseoir les passagers quand le joueur arrive à la porte, et les efface quand il est loin
/// ou quand l'avion part.
fn fill_seats(
    mut commands: Commands,
    player: Single<&Transform, With<Player>>,
    mode: Res<State<PlayerMode>>,
    planes: Query<(Entity, &Transform, &Aircraft, &VehicleHealth, Has<DrivenBy>), Without<Player>>,
    stages: Query<(Entity, &Aboard, &Stage)>,
) {
    let me = player.translation;
    for (id, aboard, stage) in &stages {
        let stay = planes
            .get(aboard.plane)
            .is_ok_and(|(_, tf, a, hp, driven)| {
                let door = tf.translation + tf.rotation * AIRLINER_DOOR;
                boardable(tf, a, hp, driven) && door.distance(me) < EMPTIED
            });
        if !stay {
            close_stage(&mut commands, id, stage);
        }
    }
    if *mode.get() != PlayerMode::OnFoot {
        return;
    }
    for (plane, tf, a, hp, driven) in &planes {
        let door = tf.translation + tf.rotation * AIRLINER_DOOR;
        if !boardable(tf, a, hp, driven)
            || docked(tf).is_none()
            || door.distance(me) > SEATED
            || stages.iter().any(|(_, s, _)| s.plane == plane)
        {
            continue;
        }
        let roles = passengers(plane.to_bits())
            .into_iter()
            .map(|role| {
                let face = tf.rotation * Vec3::new(role.face.x, 0.0, role.face.y);
                Role {
                    at: tf.translation + tf.rotation * role.at,
                    face: face.xz(),
                    ..role
                }
            })
            .collect();
        commands.spawn((
            Name::new("Passagers"),
            Aboard { plane },
            Stage::new(roles),
            DespawnOnExit(AppState::Playing),
        ));
    }
}

/// Ce que E ferait ici, pour un avion de ligne ouvert.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Step {
    /// S'asseoir aux commandes.
    Fly,
    /// Monter depuis le sol ; descendre au sol. Le point d'arrivée, dans le monde (corps).
    ClimbIn(Vec3),
    ClimbOut(Vec3),
}

/// `feet` : les pieds du joueur ; `docked` : la passerelle est au contact.
pub(super) fn step_at(tf: &Transform, feet: Vec3, docked: bool) -> Option<Step> {
    let body = |local: Vec3| tf.translation + tf.rotation * local + Vec3::Y * (HEIGHT / 2.0);
    if let Some(local) = aboard(tf, feet) {
        if local.xz().distance(HELM.xz()) < HELM_REACH {
            return Some(Step::Fly);
        }
        let at_door = local.xz().distance(AIRLINER_DOOR.xz()) < 1.3;
        let down = AIRLINER_DOOR.with_y(0.0) + Vec3::X * 1.6;
        return (at_door && !docked).then(|| Step::ClimbOut(body(down)));
    }
    let local = tf.rotation.inverse() * (feet - tf.translation);
    let near = local.xz().distance(AIRLINER_DOOR.xz()) < super::levels::DOOR_REACH;
    (near && !docked && local.y.abs() < 1.0).then(|| Step::ClimbIn(body(VESTIBULE)))
}

/// Où se tient celui qui quitte les commandes : debout dans l'entrée (corps, monde).
pub(super) fn vestibule(tf: &Transform) -> Vec3 {
    tf.translation + tf.rotation * VESTIBULE + Vec3::Y * (HEIGHT / 2.0)
}

/// Le plancher de la cabine sous `at`, s'il y en a un (monde).
pub(super) fn floor_under(place: &(Vec3, Quat), at: Vec2) -> Option<f32> {
    let (origin, turn) = place;
    let local = turn.inverse() * (Vec3::new(at.x, origin.y, at.y) - *origin);
    let hall = local.x.abs() < HALF + 0.05 && (NOSE..TAIL).contains(&local.z);
    // Le seuil déborde jusqu'à la passerelle.
    let sill =
        (0.0..2.4).contains(&local.x) && (local.z - AIRLINER_DOOR.z).abs() < HATCH_HALF + 0.1;
    (hall || sill).then_some(origin.y + FLOOR_Y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Distance de `p` au premier volume à hauteur d'homme.
    fn room(set: &Set, p: Vec2) -> f32 {
        let (feet, head) = (FLOOR_Y + 0.2, FLOOR_Y + 1.7);
        set.solids
            .iter()
            .filter(|b| b.min[1] < head && b.max[1] > feet)
            .map(|b| {
                let (lo, hi) = (Vec2::new(b.min[0], b.min[2]), Vec2::new(b.max[0], b.max[2]));
                p.distance(p.clamp(lo, hi))
            })
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn one_walks_from_the_door_to_the_tail_and_to_the_helm() {
        let set = cabin();
        let door = AIRLINER_DOOR.xz();
        let paths = [
            [door + Vec2::X, Vec2::new(0.0, door.y)],
            [Vec2::new(0.0, door.y), Vec2::new(0.0, TAIL - 0.5)],
            [Vec2::new(0.0, door.y), HELM.xz() + Vec2::Y * 0.4],
        ];
        for [a, b] in paths {
            for k in 0..=80 {
                let p = a.lerp(b, k as f32 / 80.0);
                assert!(room(&set, p) > 0.355, "{p} : {} m", room(&set, p));
            }
        }
    }

    #[test]
    fn the_floor_joins_the_bridge() {
        let place = (Vec3::new(40.0, 0.0, -7.0), Quat::from_rotation_y(1.1));
        let at = |x: f32, z: f32| (place.0 + place.1 * Vec3::new(x, 0.0, z)).xz();
        for x in [0.0, 1.0, 1.7, 2.0, 2.3] {
            let floor = floor_under(&place, at(x, AIRLINER_DOOR.z));
            assert_eq!(floor, Some(FLOOR_Y), "à {x} m de l'axe");
        }
        assert_eq!(
            floor_under(&place, at(2.2, 0.0)),
            None,
            "à travers la coque"
        );
        assert_eq!(floor_under(&place, at(0.0, TAIL + 1.0)), None);
    }

    #[test]
    fn e_means_fly_at_the_helm_and_the_door_only_away_from_the_bridge() {
        let tf = Transform::from_xyz(5.0, 0.0, 9.0).with_rotation(Quat::from_rotation_y(2.0));
        let at = |p: Vec3| tf.translation + tf.rotation * p;
        assert_eq!(step_at(&tf, at(HELM), true), Some(Step::Fly));
        let sill = at(AIRLINER_DOOR - Vec3::X * 0.6);
        assert_eq!(step_at(&tf, sill, true), None);
        assert!(matches!(step_at(&tf, sill, false), Some(Step::ClimbOut(_))));
        let below = at(AIRLINER_DOOR.with_y(0.0) + Vec3::X);
        assert!(matches!(step_at(&tf, below, false), Some(Step::ClimbIn(_))));
        assert_eq!(step_at(&tf, below, true), None);
        assert_eq!(step_at(&tf, at(Vec3::new(0.0, FLOOR_Y, 0.0)), false), None);
    }

    #[test]
    fn passengers_sit_in_their_seats() {
        let all = passengers(7);
        assert!((14..45).contains(&all.len()), "{} personnes", all.len());
        for role in &all {
            assert!(role.cramped);
            assert!(role.at.x.abs() < HALF && (NOSE..TAIL).contains(&role.at.z));
        }
    }

    #[test]
    fn the_cabin_stays_within_budget() {
        let s = cabin();
        assert!(s.triangles() < 60_000, "{} triangles", s.triangles());
        assert!(s.solids.len() < 90, "{} volumes", s.solids.len());
    }
}
