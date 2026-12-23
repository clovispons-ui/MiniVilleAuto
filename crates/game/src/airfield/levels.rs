//! Étage de l'aérogare (hors plan) : une salle d'embarquement à l'étage par porte, son escalier,
//! la passerelle et sa cabine jusqu'à la porte de l'avion.
//!
//! Le joueur a la translation Y verrouillée (terrain plat) : c'est ce module qui pose sa hauteur
//! selon l'endroit où il marche. Sur un escalier, elle suit la pente ; sur un plancher de l'étage,
//! elle reste à `FLOOR_Y` tant qu'on y est arrivé par le haut ; partout ailleurs, c'est le sol.
//! Le plan est en mètres du plan du terrain (`u` vers l'est, `v` vers le sud), sans Bevy, testé ;
//! le système Bevy est en bas.

use avian3d::prelude::Position;
use bevy::prelude::*;
use mapgen::airfield::{self as plan, Block};

use crate::core::{AppState, Player, PlayerMode};
use crate::player::HEIGHT;

/// Plancher des salles d'embarquement et des passerelles (m) : le seuil des portes de l'avion.
pub const FLOOR_Y: f32 = 3.4;
/// Hauteur libre d'une passerelle (m).
pub const BRIDGE_H: f32 = 2.8;
/// Au-dessus de cette hauteur (m), on est à l'étage.
const UPPER: f32 = 1.5;
/// Le haut d'un escalier déborde un peu sur le palier : pas de trou entre les deux (m).
const STAIR_SLACK: f32 = 0.4;
/// Le système ne touche au joueur qu'à cette distance (m) des étages.
const REACH: f32 = 4.0;
/// Décalage de la passerelle par rapport à l'axe de l'avion (m), vers l'ouest.
const ARM: f32 = 6.0;
/// Porte avant droite d'un avion de ligne, dans son repère (nez vers -Z) : on y monte.
pub const AIRLINER_DOOR: Vec3 = Vec3::new(1.95, FLOOR_Y, -13.6);
/// Distance (m) à la porte d'où l'on peut monter à bord.
pub const DOOR_REACH: f32 = 2.6;

/// Un escalier droit : du pied à la tête, de `width` m de large, qui monte de `rise` m.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stair {
    pub foot: [f32; 2],
    pub head: [f32; 2],
    pub width: f32,
    pub rise: f32,
}

impl Stair {
    /// Hauteur des marches sous `p`, si `p` est sur l'escalier.
    fn height_at(&self, p: [f32; 2]) -> Option<f32> {
        let (foot, head, p) = (Vec2::from(self.foot), Vec2::from(self.head), Vec2::from(p));
        let len = foot.distance(head).max(1e-3);
        let dir = (head - foot) / len;
        let along = (p - foot).dot(dir);
        let side = (p - foot).perp_dot(dir).abs();
        let on = (0.0..=len + STAIR_SLACK).contains(&along) && side <= self.width / 2.0;
        on.then(|| self.rise * (along / len).clamp(0.0, 1.0))
    }
}

/// Planchers de l'étage et escaliers qui y mènent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Levels {
    pub decks: Vec<Block>,
    pub stairs: Vec<Stair>,
}

fn inside(b: &Block, p: [f32; 2]) -> bool {
    (b[0]..=b[2]).contains(&p[0]) && (b[1]..=b[3]).contains(&p[1])
}

impl Levels {
    /// Hauteur du sol sous les pieds en `p`, pour quelqu'un qui était à `current` m.
    pub fn floor(&self, current: f32, p: [f32; 2]) -> f32 {
        if let Some(y) = self.stairs.iter().find_map(|s| s.height_at(p)) {
            return y;
        }
        if current > UPPER && self.decks.iter().any(|b| inside(b, p)) {
            return FLOOR_Y;
        }
        0.0
    }

    /// Le rectangle qui contient tout l'étage, élargi de `margin` m.
    pub fn extent(&self, margin: f32) -> Block {
        let corners = self.decks.iter().flat_map(|b| [[b[0], b[1]], [b[2], b[3]]]);
        let ends = self.stairs.iter().flat_map(|s| [s.foot, s.head]);
        corners
            .chain(ends)
            .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, p| {
                [
                    r[0].min(p[0] - margin),
                    r[1].min(p[1] - margin),
                    r[2].max(p[0] + margin),
                    r[3].max(p[1] + margin),
                ]
            })
    }
}

/// Axe (u) de la passerelle de la porte `i`.
pub fn arm(i: usize) -> f32 {
    plan::GATES[i] - ARM
}

/// Salle d'embarquement de l'étage, contre la façade nord de l'aérogare.
pub fn platform(i: usize) -> Block {
    let (a, v0) = (arm(i), plan::TERMINAL[1]);
    [a - 7.0, v0 + 0.3, a + 5.0, v0 + 6.5]
}

/// Escalier de la salle `i` : il descend vers le sud, à l'est de la salle.
pub fn stair(i: usize) -> Stair {
    let (a, v0) = (arm(i), plan::TERMINAL[1]);
    Stair {
        foot: [a + 3.8, v0 + 13.5],
        head: [a + 3.8, v0 + 6.5],
        width: 2.4,
        rise: FLOOR_Y,
    }
}

/// Couloir de la passerelle : de la façade jusqu'à la cabine.
pub fn corridor(i: usize) -> Block {
    let a = arm(i);
    [
        a - 1.6,
        plan::GATE_NOSE_V - 6.0,
        a + 1.6,
        plan::TERMINAL[1] + 0.6,
    ]
}

/// Cabine au bout de la passerelle, collée au fuselage.
pub fn cab(i: usize) -> Block {
    let a = arm(i);
    let v = plan::GATE_NOSE_V;
    [a - 1.6, v - 6.0, plan::GATES[i] - 1.9, v - 3.0]
}

/// Où se trouve la porte d'un avion garé à la porte `i` (plan).
pub fn door(i: usize) -> [f32; 2] {
    [
        plan::GATES[i] - AIRLINER_DOOR.x,
        plan::GATE_NOSE_V - 18.4 - AIRLINER_DOOR.z,
    ]
}

/// L'étage de l'aérogare.
pub fn terminal_levels() -> Levels {
    let gates = 0..plan::GATES.len();
    Levels {
        decks: gates
            .clone()
            .flat_map(|i| [platform(i), corridor(i), cab(i)])
            .collect(),
        stairs: gates.map(stair).collect(),
    }
}

// --- Bevy ------------------------------------------------------------------------------------

/// L'étage, et où le plan se pose dans le monde.
#[derive(Resource)]
struct TerminalLevels {
    levels: Levels,
    offset: Vec2,
    extent: Block,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            FixedUpdate,
            stand_on_floor
                .run_if(in_state(AppState::Playing))
                .run_if(in_state(PlayerMode::OnFoot))
                .run_if(resource_exists::<TerminalLevels>),
        );
}

fn setup(mut commands: Commands) {
    let Some(p) = super::profile() else { return };
    let levels = terminal_levels();
    let extent = levels.extent(REACH);
    commands.insert_resource(TerminalLevels {
        offset: Vec2::from(p.at([0.0, 0.0])),
        extent,
        levels,
    });
}

/// Pose le joueur sur la marche ou le plancher où il marche (près de l'aérogare seulement).
fn stand_on_floor(levels: Res<TerminalLevels>, mut player: Single<&mut Position, With<Player>>) {
    let p = player.0;
    let at = [p.x - levels.offset.x, p.z - levels.offset.y];
    if !inside(&levels.extent, at) {
        return;
    }
    let y = levels.levels.floor(p.y - HEIGHT / 2.0, at) + HEIGHT / 2.0;
    if (y - p.y).abs() > 1e-4 {
        player.0.y = y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stairs_climb_to_the_deck_and_the_ground_stays_below() {
        let l = terminal_levels();
        let s = stair(1);
        // Au pied : le sol. À mi-pente : la moitié. En haut : l'étage, et on y reste.
        assert_eq!(l.floor(0.0, s.foot), 0.0);
        let mid = [s.foot[0], (s.foot[1] + s.head[1]) / 2.0];
        assert!((l.floor(0.0, mid) - FLOOR_Y / 2.0).abs() < 1e-4);
        assert_eq!(l.floor(3.0, s.head), FLOOR_Y);
        let deck = platform(1);
        let inside_deck = [(deck[0] + deck[2]) / 2.0, (deck[1] + deck[3]) / 2.0];
        assert_eq!(l.floor(FLOOR_Y, inside_deck), FLOOR_Y, "on reste à l'étage");
        // Sous la salle, au rez-de-chaussée : on reste au sol.
        assert_eq!(l.floor(0.0, inside_deck), 0.0);
        // Hors de l'étage, on retombe au sol.
        assert_eq!(l.floor(FLOOR_Y, [0.0, 0.0]), 0.0);
    }

    #[test]
    fn the_stair_head_touches_the_deck_and_the_bridge_reaches_the_door() {
        for i in 0..plan::GATES.len() {
            let (s, deck) = (stair(i), platform(i));
            // La tête de l'escalier est sur le bord sud de la salle, dans sa largeur.
            assert!((s.head[1] - deck[3]).abs() < 1e-4);
            assert!(s.head[0] - s.width / 2.0 >= deck[0] && s.head[0] + s.width / 2.0 <= deck[2]);
            // Le couloir part de la salle et rejoint la cabine ; la cabine touche la porte.
            let (c, k) = (corridor(i), cab(i));
            assert!(c[3] > deck[1] && c[0] >= deck[0] && c[2] <= deck[2]);
            assert!(k[1] <= c[1] + 1e-4 && k[0] <= c[0] + 1e-4);
            let d = door(i);
            assert!((d[0] - k[2]).abs() < 0.2, "porte {d:?} cabine {k:?}");
            assert!(d[1] > k[1] && d[1] < k[3]);
            // On marche à l'étage de la salle à la porte sans retomber.
            let l = terminal_levels();
            let mut y = FLOOR_Y;
            let path = [
                [arm(i), deck[1] + 1.0],
                [arm(i), c[1] + 10.0],
                [arm(i), (k[1] + k[3]) / 2.0],
                [d[0] - 0.5, d[1]],
            ];
            for w in path.windows(2) {
                for t in 0..=20 {
                    let t = t as f32 / 20.0;
                    let p = [
                        w[0][0] + (w[1][0] - w[0][0]) * t,
                        w[0][1] + (w[1][1] - w[0][1]) * t,
                    ];
                    y = l.floor(y, p);
                    assert_eq!(y, FLOOR_Y, "chute en {p:?}");
                }
            }
        }
    }
}
