//! Étage de l'aérogare (hors plan) : tout le côté pistes est couvert d'un plancher, avec des vides
//! au-dessus du contrôle et des escaliers mécaniques, des tapis roulants, et une passerelle par
//! porte jusqu'à l'avion.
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

/// Plancher de l'étage et des passerelles (m) : le seuil des portes de l'avion.
pub const FLOOR_Y: f32 = 3.4;
/// Épaisseur de la dalle (m).
pub const SLAB: f32 = 0.35;
/// Dessous du plancher de l'étage : le plafond du rez-de-chaussée (m).
pub const UNDERSIDE: f32 = FLOOR_Y - SLAB;
/// Hauteur libre d'une passerelle (m).
pub const BRIDGE_H: f32 = 2.8;
/// Au-dessus de cette hauteur (m), on est à l'étage.
pub const UPPER: f32 = 1.5;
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

/// Vitesse d'un escalier mécanique et d'un tapis roulant (m/s, au sol).
pub const ESCALATOR_SPEED: f32 = 0.6;
pub const WALKWAY_SPEED: f32 = 1.0;
/// Groupes de deux escaliers mécaniques : leur milieu, à l'est du centre de l'aérogare (m). Ils
/// tiennent entre deux piliers, au nord de la grande allée, loin des accès aux portes.
pub const CORES: [f32; 3] = [-75.0, -15.0, 75.0];
/// Vide au-dessus d'un groupe : demi-longueur, et bords nord et sud (m du centre de l'aérogare).
const CORE_HALF: f32 = 6.0;
const CORE_Z: [f32; 2] = [-13.4, -10.2];
/// Escaliers d'un groupe : longueur au sol, largeur, et axe de celui qui monte, de celui qui
/// descend.
const RUN: f32 = 7.0;
pub const TREAD_W: f32 = 1.1;
const UP_Z: f32 = -10.95;
const DOWN_Z: f32 = -12.65;
/// Vide au-dessus du contrôle de sûreté : `[x0, z0, x1, z1]`.
pub const ATRIUM: Block = [-40.0, -5.2, -12.0, 2.0];
/// Bords du plancher.
const DECK: Block = [-149.7, -24.7, 149.7, 1.85];
/// Tapis roulants, par paires : début et fin (x) ; axe de celui qui va vers l'est, vers l'ouest.
pub const WALKWAYS: [[f32; 2]; 5] = [
    [-108.0, -84.0],
    [-62.0, -28.0],
    [-3.0, 24.0],
    [33.0, 64.0],
    [87.0, 112.0],
];
pub const EAST_Z: f32 = -6.6;
pub const WEST_Z: f32 = -7.9;

/// Un escalier droit : du pied à la tête, de `width` m de large, qui monte de `rise` m. `drift` :
/// vitesse des marches (m/s) vers la tête, négative si elles descendent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stair {
    pub foot: [f32; 2],
    pub head: [f32; 2],
    pub width: f32,
    pub rise: f32,
    pub drift: f32,
}

impl Stair {
    fn dir(&self) -> Vec2 {
        (Vec2::from(self.head) - Vec2::from(self.foot)).normalize_or_zero()
    }

    /// Hauteur des marches sous `p`, si `p` est sur l'escalier.
    fn height_at(&self, p: [f32; 2]) -> Option<f32> {
        let (foot, p) = (Vec2::from(self.foot), Vec2::from(p));
        let len = foot.distance(Vec2::from(self.head)).max(1e-3);
        let dir = self.dir();
        let along = (p - foot).dot(dir);
        let side = (p - foot).perp_dot(dir).abs();
        let on = (0.0..=len + STAIR_SLACK).contains(&along) && side <= self.width / 2.0;
        on.then(|| self.rise * (along / len).clamp(0.0, 1.0))
    }
}

/// Un tapis roulant de l'étage, et la vitesse (m/s) qu'il donne.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walkway {
    pub area: Block,
    pub push: [f32; 2],
}

/// Planchers de l'étage, escaliers qui y mènent et tapis roulants.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Levels {
    pub decks: Vec<Block>,
    pub stairs: Vec<Stair>,
    pub walkways: Vec<Walkway>,
}

fn inside(b: &Block, p: [f32; 2]) -> bool {
    (b[0]..=b[2]).contains(&p[0]) && (b[1]..=b[3]).contains(&p[1])
}

/// Ce qui reste du rectangle `b` une fois le trou `hole` retiré.
fn cut(b: Block, hole: Block) -> Vec<Block> {
    let h = [
        hole[0].clamp(b[0], b[2]),
        hole[1].clamp(b[1], b[3]),
        hole[2].clamp(b[0], b[2]),
        hole[3].clamp(b[1], b[3]),
    ];
    if h[0] >= h[2] || h[1] >= h[3] {
        return vec![b];
    }
    [
        [b[0], b[1], h[0], b[3]],
        [h[2], b[1], b[2], b[3]],
        [h[0], b[1], h[2], h[1]],
        [h[0], h[3], h[2], b[3]],
    ]
    .into_iter()
    .filter(|r| r[2] - r[0] > 1e-3 && r[3] - r[1] > 1e-3)
    .collect()
}

impl Levels {
    /// Hauteur du sol sous les pieds en `p`, pour quelqu'un qui était à `current` m.
    pub fn floor(&self, current: f32, p: [f32; 2]) -> f32 {
        if let Some(y) = self.stairs.iter().find_map(|s| s.height_at(p)) {
            // Sous le haut d'un escalier, on est au sol ; au-dessus de son pied, à l'étage.
            if (y - current).abs() < 1.2 {
                return y;
            }
        }
        if current > UPPER && self.covered(p) {
            return FLOOR_Y;
        }
        0.0
    }

    /// Vrai si le plancher de l'étage (ou d'une passerelle) passe au-dessus de `p`.
    pub fn covered(&self, p: [f32; 2]) -> bool {
        self.decks.iter().any(|b| inside(b, p))
    }

    /// Vitesse (m/s) que l'escalier ou le tapis sous les pieds donne à quelqu'un à `y` m.
    pub fn carry(&self, y: f32, p: [f32; 2]) -> Vec2 {
        let step = self.stairs.iter().find(|s| {
            s.height_at(p)
                .is_some_and(|h| (h - y).abs() < 0.6 && h > 0.0 && h < s.rise)
        });
        if let Some(s) = step {
            return s.dir() * s.drift;
        }
        let belt = self
            .walkways
            .iter()
            .find(|w| y > UPPER && inside(&w.area, p));
        belt.map_or(Vec2::ZERO, |w| Vec2::from(w.push))
    }

    /// Par où passer pour rejoindre `to` (à `to_y` m) depuis `from` (à `y` m) quand l'étage n'est
    /// pas le même : le bout d'un escalier. `None` : même étage, on y va droit.
    pub fn detour(&self, from: [f32; 2], y: f32, to: [f32; 2], to_y: f32) -> Option<[f32; 2]> {
        let (up, climb) = (y > UPPER, to_y > UPPER);
        let on = self.stairs.iter().find(|s| {
            s.height_at(from)
                .is_some_and(|h| (h - y).abs() < 0.6 && h > 0.05 && h < s.rise - 0.05)
        });
        if let Some(s) = on {
            // Déjà sur les marches : jusqu'au bout, un pas plus loin.
            let (end, way) = if climb {
                (s.head, s.dir())
            } else {
                (s.foot, -s.dir())
            };
            return Some((Vec2::from(end) + way * 0.8).into());
        }
        if up == climb {
            return None;
        }
        let ends = |s: &Stair| {
            if climb {
                (s.foot, s.head)
            } else {
                (s.head, s.foot)
            }
        };
        let far = |a: [f32; 2], b: [f32; 2]| Vec2::from(a).distance(Vec2::from(b));
        let best = self.stairs.iter().min_by(|a, b| {
            let cost = |s: &Stair| {
                let (enter, leave) = ends(s);
                // Prendre l'escalier à contresens coûte quelques mètres.
                let against = if (s.drift > 0.0) == climb { 0.0 } else { 8.0 };
                far(from, enter) + far(leave, to) + against
            };
            cost(a).total_cmp(&cost(b))
        })?;
        let (enter, leave) = ends(best);
        // Arrivé devant la première marche, on vise l'autre bout.
        Some(if far(from, enter) < 0.5 { leave } else { enter })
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

/// Rectangle du repère de l'aérogare (origine en son centre) vers le plan du terrain.
fn on_plan(b: Block) -> Block {
    let [cx, cz] = super::terminal::CENTER;
    [b[0] + cx, b[1] + cz, b[2] + cx, b[3] + cz]
}

fn point_on_plan(p: [f32; 2]) -> [f32; 2] {
    let [cx, cz] = super::terminal::CENTER;
    [p[0] + cx, p[1] + cz]
}

/// Axe (u) de la passerelle de la porte `i`.
pub fn arm(i: usize) -> f32 {
    plan::GATES[i] - ARM
}

/// Vide au-dessus du groupe d'escaliers `k` (repère de l'aérogare).
pub fn well(k: usize) -> Block {
    [
        CORES[k] - CORE_HALF,
        CORE_Z[0],
        CORES[k] + CORE_HALF,
        CORE_Z[1],
    ]
}

/// Les deux escaliers mécaniques du groupe `k` : celui qui monte, celui qui descend. Croisés : on
/// monte vers l'est, on redescend vers l'est (repère de l'aérogare).
pub fn escalators(k: usize) -> [Stair; 2] {
    let c = CORES[k];
    let stair = |foot: f32, head: f32, z: f32, drift: f32| Stair {
        foot: [foot, z],
        head: [head, z],
        width: TREAD_W,
        rise: FLOOR_Y,
        drift,
    };
    [
        stair(c + CORE_HALF - RUN, c + CORE_HALF, UP_Z, ESCALATOR_SPEED),
        stair(c - CORE_HALF + RUN, c - CORE_HALF, DOWN_Z, -ESCALATOR_SPEED),
    ]
}

/// Le plancher de l'étage sans ses vides, en rectangles qui se touchent (repère de l'aérogare).
pub fn slabs() -> Vec<Block> {
    let mut all = vec![DECK];
    for hole in (0..CORES.len()).map(well).chain([ATRIUM]) {
        all = all.into_iter().flat_map(|b| cut(b, hole)).collect();
    }
    all
}

/// Les deux tapis de la paire `k` : vers l'est, vers l'ouest (repère de l'aérogare).
pub fn walkway(k: usize) -> [Walkway; 2] {
    let [x0, x1] = WALKWAYS[k];
    let half = TREAD_W / 2.0;
    [(EAST_Z, WALKWAY_SPEED), (WEST_Z, -WALKWAY_SPEED)].map(|(z, v)| Walkway {
        area: [x0, z - half, x1, z + half],
        push: [v, 0.0],
    })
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

/// L'étage de l'aérogare, dans le plan du terrain.
pub fn terminal_levels() -> Levels {
    let gates = 0..plan::GATES.len();
    let bridges = gates.flat_map(|i| [corridor(i), cab(i)]);
    let stairs = (0..CORES.len()).flat_map(escalators).map(|s| Stair {
        foot: point_on_plan(s.foot),
        head: point_on_plan(s.head),
        ..s
    });
    let walkways = (0..WALKWAYS.len()).flat_map(walkway).map(|w| Walkway {
        area: on_plan(w.area),
        ..w
    });
    Levels {
        decks: slabs().into_iter().map(on_plan).chain(bridges).collect(),
        stairs: stairs.collect(),
        walkways: walkways.collect(),
    }
}

// --- Bevy ------------------------------------------------------------------------------------

/// L'étage, et où le plan se pose dans le monde.
#[derive(Resource)]
pub(crate) struct TerminalLevels {
    levels: Levels,
    offset: Vec2,
    extent: Block,
    /// Cabines d'avion ouvertes : place et rotation de chaque appareil (`cabin`).
    cabins: Vec<(Vec3, Quat)>,
}

impl TerminalLevels {
    pub(super) fn set_cabins(&mut self, cabins: Vec<(Vec3, Quat)>) {
        self.cabins = cabins;
    }

    fn plan(&self, at: Vec2) -> Option<[f32; 2]> {
        let p = (at - self.offset).to_array();
        inside(&self.extent, p).then_some(p)
    }

    /// Hauteur du sol (m) sous quelqu'un en `at` qui avait les pieds à `current` m. `None` : loin de
    /// l'aérogare, tout est plat.
    pub fn floor(&self, current: f32, at: Vec2) -> Option<f32> {
        if current > UPPER
            && let Some(y) = self
                .cabins
                .iter()
                .find_map(|c| super::cabin::floor_under(c, at))
        {
            return Some(y);
        }
        self.plan(at).map(|p| self.levels.floor(current, p))
    }

    /// Vrai si le plancher de l'étage passe au-dessus de `at`.
    pub fn covered(&self, at: Vec2) -> bool {
        self.plan(at).is_some_and(|p| self.levels.covered(p))
    }

    /// Prochain point à rejoindre pour changer d'étage (voir `Levels::detour`).
    pub fn detour(&self, from: Vec2, y: f32, to: Vec2, to_y: f32) -> Option<Vec2> {
        let from = self.plan(from)?;
        let to = (to - self.offset).to_array();
        let via = self.levels.detour(from, y, to, to_y)?;
        Some(Vec2::from(via) + self.offset)
    }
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
        cabins: Vec::new(),
    });
}

/// Accélération (m/s²) d'une chute du haut d'un plancher : une passerelle sans avion, une porte
/// d'avion loin de l'aérogare.
const FALL: f32 = 14.0;

/// Pose le joueur sur la marche ou le plancher où il marche (près de l'aérogare et dans les avions
/// seulement), et l'emmène avec l'escalier mécanique ou le tapis roulant.
fn stand_on_floor(
    time: Res<Time>,
    levels: Res<TerminalLevels>,
    dive: Option<Res<crate::player::skydive::Skydive>>,
    mut player: Single<&mut Position, With<Player>>,
    mut falling: Local<f32>,
    mut aloft: Local<bool>,
) {
    // En parachute ou sur le toit de l'aérogare : la hauteur n'est pas l'affaire des étages.
    if dive.is_some_and(|d| d.aloft()) {
        (*falling, *aloft) = (0.0, false);
        return;
    }
    let dt = time.delta_secs();
    let p = player.0;
    let feet = p.y - HEIGHT / 2.0;
    let floor = match levels.floor(feet, p.xz()) {
        Some(y) => y,
        // Sorti par la porte d'un avion garé loin de l'aérogare : plus rien dessous, il tombe.
        None if *aloft && feet > 0.01 => 0.0,
        None => {
            *falling = 0.0;
            *aloft = false;
            return;
        }
    };
    if let Some(at) = levels.plan(p.xz()) {
        let push = levels.levels.carry(feet, at) * dt;
        if push != Vec2::ZERO {
            player.0.x += push.x;
            player.0.z += push.y;
        }
    }
    // Une marche se descend d'un pas ; plus haut, on tombe.
    let y = if feet - floor > 0.6 {
        *falling += FALL * dt;
        (feet - *falling * dt).max(floor)
    } else {
        *falling = 0.0;
        floor
    };
    *aloft = y > 0.01;
    if (y - feet).abs() > 1e-4 {
        player.0.y = y + HEIGHT / 2.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Marche de `path[0]` à `path[..]` et rend la hauteur finale ; `check` voit chaque pas.
    fn walk(
        l: &Levels,
        mut y: f32,
        path: &[[f32; 2]],
        mut check: impl FnMut([f32; 2], f32),
    ) -> f32 {
        for w in path.windows(2) {
            let (a, b) = (Vec2::from(w[0]), Vec2::from(w[1]));
            let n = (a.distance(b) / 0.08).ceil().max(1.0) as usize;
            for k in 0..=n {
                let p = a.lerp(b, k as f32 / n as f32).to_array();
                let next = l.floor(y, p);
                assert!((next - y).abs() < 0.2, "saut de {y} à {next} en {p:?}");
                y = next;
                check(p, y);
            }
        }
        y
    }

    #[test]
    fn every_escalator_joins_the_two_floors_both_ways() {
        let l = terminal_levels();
        for s in &l.stairs {
            let (foot, head) = (Vec2::from(s.foot), Vec2::from(s.head));
            let dir = (head - foot).normalize();
            let (below, above) = ((foot - dir * 2.0).into(), (head + dir * 2.0).into());
            assert_eq!(walk(&l, 0.0, &[below, above], |_, _| {}), FLOOR_Y);
            assert_eq!(walk(&l, FLOOR_Y, &[above, below], |_, _| {}), 0.0);
            // Il emmène dans son sens, et seulement sur les marches.
            let mid = ((foot + head) / 2.0).to_array();
            let push = l.carry(FLOOR_Y / 2.0, mid);
            assert!((push.dot(dir) - s.drift).abs() < 1e-4);
            assert_eq!(l.carry(0.0, below), Vec2::ZERO);
        }
    }

    #[test]
    fn under_the_floor_one_stays_on_the_ground() {
        let l = terminal_levels();
        let p = point_on_plan([40.0, -9.0]);
        assert_eq!(l.floor(0.0, p), 0.0);
        assert_eq!(l.floor(FLOOR_Y, p), FLOOR_Y);
        assert!(l.covered(p), "le rez-de-chaussée a un plafond");
        // Sous le haut d'un escalier, on ne monte pas d'un coup.
        let s = l.stairs[0];
        let near_top = Vec2::from(s.head) - (Vec2::from(s.head) - Vec2::from(s.foot)) * 0.1;
        assert_eq!(l.floor(0.0, near_top.into()), 0.0);
        assert_eq!(l.floor(FLOOR_Y, [0.0, 0.0]), 0.0, "hors de l'étage");
        assert!(!l.covered([0.0, 0.0]));
    }

    /// Les morceaux couvrent tout sauf les vides, sans se chevaucher.
    #[test]
    fn slabs_cover_the_deck_except_the_wells() {
        let slabs = slabs();
        let holes: Vec<Block> = (0..CORES.len()).map(well).chain([ATRIUM]).collect();
        let mut x = DECK[0] + 0.21;
        while x < DECK[2] {
            let mut z = DECK[1] + 0.13;
            while z < DECK[3] {
                let n = slabs.iter().filter(|b| inside(b, [x, z])).count();
                let hole = holes.iter().any(|h| inside(h, [x, z]));
                assert_eq!(n, usize::from(!hole), "{x} {z}");
                z += 0.7;
            }
            x += 1.3;
        }
    }

    /// Du haut des escaliers à la porte de l'avion, on marche à l'étage sans retomber.
    #[test]
    fn the_floor_leads_to_every_aircraft_door() {
        let l = terminal_levels();
        let start = Vec2::from(l.stairs[2].head) + Vec2::X * 1.5;
        for i in 0..plan::GATES.len() {
            let (c, k, d) = (corridor(i), cab(i), door(i));
            assert!((d[0] - k[2]).abs() < 0.2, "porte {d:?} cabine {k:?}");
            assert!(d[1] > k[1] && d[1] < k[3]);
            let hall = point_on_plan([0.0, -9.4])[1];
            let path = [
                start.to_array(),
                [start.x, hall],
                [arm(i), hall],
                [arm(i), c[1] + 10.0],
                [arm(i), (k[1] + k[3]) / 2.0],
                [d[0] - 0.5, d[1]],
            ];
            walk(&l, FLOOR_Y, &path, |p, y| {
                assert_eq!(y, FLOOR_Y, "chute en {p:?}")
            });
        }
    }

    /// Quelqu'un qui suit `detour` rejoint l'autre étage.
    #[test]
    fn the_detour_leads_upstairs_and_back() {
        let l = terminal_levels();
        for (to_y, y0) in [(FLOOR_Y, 0.0), (0.0, FLOOR_Y)] {
            let to = point_on_plan([60.0, -8.0]);
            let mut p = Vec2::from(point_on_plan([-30.0, -8.0]));
            let mut y = y0;
            for _ in 0..4000 {
                let Some(via) = l.detour(p.into(), y, to, to_y) else {
                    break;
                };
                let step = (Vec2::from(via) - p).clamp_length_max(0.06);
                p += step;
                y = l.floor(y, p.into());
            }
            assert!((y - to_y).abs() < 0.1, "resté à {y} m en {p}");
            assert!(l.detour(p.into(), y, to, to_y).is_none());
        }
    }

    #[test]
    fn walkways_carry_only_upstairs() {
        let l = terminal_levels();
        let mid = point_on_plan([(WALKWAYS[1][0] + WALKWAYS[1][1]) / 2.0, EAST_Z]);
        assert_eq!(l.carry(FLOOR_Y, mid), Vec2::new(WALKWAY_SPEED, 0.0));
        assert_eq!(l.carry(0.0, mid), Vec2::ZERO);
    }

    /// Un avion garé en rase campagne : on marche dans sa cabine, puis on tombe en sortant.
    #[test]
    fn walking_out_of_a_plane_far_from_the_bridges_ends_on_the_ground() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_systems(Update, stand_on_floor);
        let plane = (Vec3::new(5000.0, 0.0, 0.0), Quat::IDENTITY);
        app.insert_resource(TerminalLevels {
            levels: terminal_levels(),
            offset: Vec2::ZERO,
            extent: [0.0, 0.0, 1.0, 1.0],
            cabins: vec![plane],
        });
        let at = |x: f32| plane.0 + Vec3::new(x, FLOOR_Y + HEIGHT / 2.0, AIRLINER_DOOR.z);
        let player = app.world_mut().spawn((Player, Position(at(0.0)))).id();
        let step = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(16));
            app.update();
            let feet = app.world().get::<Position>(player).map(|p| p.0.y);
            feet.unwrap_or_default() - HEIGHT / 2.0
        };
        assert!((step(&mut app) - FLOOR_Y).abs() < 1e-3);
        app.world_mut().entity_mut(player).insert(Position(at(4.0)));
        let first = step(&mut app);
        assert!(first > 1.0 && first < FLOOR_Y, "il tombe : {first} m");
        for _ in 0..80 {
            step(&mut app);
        }
        assert!(step(&mut app).abs() < 1e-3);
    }
}
