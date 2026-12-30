//! Trafic civil (P34) : des voitures qui apparaissent et disparaissent hors de vue autour du
//! joueur, roulent à droite sur le graphe routier, respectent sens uniques, feux et distance de
//! sécurité, et qu'on peut voler à l'arrêt (car-jacking). Elles conduisent via `VehicleInput`
//! et les fonctions pures de `police::ai`.
//!
//! Dans une rue à plusieurs voies (`mapgen::lanes`), elles les occupent toutes : chacune se place
//! dans la voie de son prochain virage, passe dans la file la plus courte et double un véhicule
//! arrêté. Dans une rue à une seule voie, elles contournent l'obstacle si personne n'arrive.

pub mod density;
#[cfg(test)]
mod road_test;
pub mod rules;
#[cfg(test)]
mod sim;

use std::collections::HashSet;

use avian3d::prelude::*;
use bevy::prelude::*;
use mapgen::lanes::stop_line;
use mapgen::types::{MapFile, RoadGraph as Graph};

use crate::core::{
    AppState, CrimeCommitted, CrimeKind, GameRng, GameSet, Health, MapData, Model, Parked, Police,
    RoadGraph, Stolen, Traffic, TrafficLights, Vehicle, VehicleHealth, VehicleInput, WantedLevel,
};
use crate::interior::InTown;
use crate::police::ai::{Stuck, aim_point, steer_throttle, unstick};
use crate::vehicle::catalog::SPECS;
use crate::vehicle::civilian;
use density::{Motion, Pieces, View, spawn_center};
use rules::{
    JUNCTION_SPEED, LaneRule, Neighbour, Route, STOP_GAP, TWO_WAY_CLEAR, Turn, WallGrid, arm_group,
    arms, better_lane, choose_turn, entry_lane, first_heading, follow_speed, gap_on_track,
    junction_path, lane_free, lane_rule, last_heading, must_stop, offset_polyline, path_clearance,
    point_along, remaining, road_speed, room_ahead, stop_speed, turn_of,
};

// --- Réglages -------------------------------------------------------------------------------

/// Nombre de voitures civiles visé autour du joueur.
const TARGET_CARS: usize = 36;
/// Anneau d'apparition (m), autour d'un centre qui avance devant le joueur quand il roule
/// (`density::spawn_center`). Une voiture n'apparaît que là où la caméra ne la voit pas
/// (`density::View`) : derrière elle, trop loin, ou cachée par un immeuble.
const SPAWN_MIN: f32 = 70.0;
const SPAWN_MAX: f32 = 230.0;
/// Jamais plus près que ça du joueur lui-même (m), même cachée.
const SPAWN_NEAR: f32 = 50.0;
/// Avance du centre de l'anneau : secondes de route, au plus tant de mètres.
const LEAD_SECS: f32 = 8.0;
const LEAD_MAX: f32 = 120.0;
/// Disparition : plus loin que ça du centre de l'anneau (m), et hors de vue.
const DESPAWN_DIST: f32 = 260.0;
/// Caméra plus haute que ça (m) : elle voit par-dessus les toits.
const ABOVE_ROOFS: f32 = 15.0;
/// Distance de rangement à l'approche d'une voiture de police avec sirène.
const SIREN_RANGE: f32 = 55.0;
/// Rangée, la voiture est décalée vers le trottoir (m) d'autant que les murs le permettent, et
/// attend. Une police plus lente que ça (m/s) n'arrive pas : on passe à côté d'elle.
const PULL_OVER_OFFSET: f32 = 1.2;
const PULL_OVER_SPEED: f32 = 2.0;
const SIREN_MOVING: f32 = 3.0;
const WARNING_DURATION: f32 = 12.0;
/// Une voiture qui repart après une panne éteint ses feux après ce temps (s).
const STALLED_WARNING: f32 = 1.0;
/// Délai entre deux décisions d'apparition (s) et essais de lieu par décision.
const SPAWN_TICK: f32 = 0.35;
const SPAWN_TRIES: usize = 24;
/// Distance minimale à toute autre voiture à l'apparition (m).
const SPAWN_CLEARANCE: f32 = 9.0;
/// Routes trop courtes pour y apparaître (m).
const MIN_EDGE: f32 = 20.0;
/// Changer de voie : vitesse latérale au plus (m/s) et part de la vitesse, délai entre deux
/// changements (s), distance au carrefour sous laquelle on se place pour son virage (m), distance
/// au virage sous laquelle on ne change plus du tout (m), et portée du regard dans chaque voie (m).
const LANE_SIDE_SPEED: f32 = 1.5;
const LANE_SIDE_SHARE: f32 = 0.22;
const LANE_EVERY: f32 = 3.0;
const LANE_LOOK_EVERY: f32 = 0.5;
const TURN_LANE_DIST: f32 = 110.0;
const LANE_LOCK_DIST: f32 = 12.0;
const LANE_VIEW: f32 = 60.0;
/// Contourner un véhicule immobile dans une rue à une voie : écart (m), délai avant de se lancer
/// (s), distance pendant laquelle on reste déporté (m), rue libre exigée en face (m), place gardée
/// derrière lui pour se déporter (m), part de la vitesse qui part de côté, et distance au
/// carrefour (m) au-delà de laquelle on n'attend pas : il ne fait pas la queue au feu.
const DETOUR_SIDE: f32 = 2.7;
const DETOUR_AFTER: f32 = 2.0;
const DETOUR_LENGTH: f32 = 15.0;
const DETOUR_VIEW: f32 = 45.0;
const DETOUR_ROOM: f32 = 5.0;
const DETOUR_SHARE: f32 = 0.4;
const DETOUR_CLEAR: f32 = 30.0;
/// Un bout de rue plus court que ça (m) fait partie du carrefour ; longueur traversée au plus (m).
const CROSSING_EDGE: f32 = 16.0;
const CROSSING_MAX: f32 = 45.0;
/// Priorités aux carrefours : retard (s) de celui qui tourne à gauche ou à droite, portée (m) où
/// on compare deux trajectoires, attente (s) après laquelle on s'avance au pas (m/s) quand même.
const LEFT_LATE: f32 = 1.5;
const RIGHT_LATE: f32 = 0.4;
const MEET_RANGE: f32 = 45.0;
const MEET_PATIENCE: f32 = 4.0;
const MEET_CREEP: f32 = 2.2;
/// On commence à ralentir pour un carrefour sans feux à cette distance (m).
const JUNCTION_APPROACH: f32 = 28.0;
/// Détection de la voiture de devant : portée du balayage (m).
const LOOK_AHEAD: f32 = 24.0;
/// Une voiture qui n'avance plus depuis ce temps (s) disparaît dès qu'on ne la voit plus : pas de
/// bouchon permanent.
const BLOCKED_DESPAWN: f32 = 30.0;
/// Couloir devant la voiture où une personne la fait freiner : portée et demi-largeur (m), et
/// distance (m) entre le centre de la voiture et son pare-chocs.
const PERSON_AHEAD: f32 = 14.0;
const PERSON_SIDE: f32 = 1.15;
const HALF_CAR: f32 = 2.2;
/// Une panne n'arrive qu'à tant de mètres au moins du prochain carrefour.
const STALL_CLEAR: f32 = 30.0;
/// Distance (m) laissée entre le pare-chocs et la personne.
const PERSON_GAP: f32 = 1.6;
/// Vitesse (m/s) en dessous de laquelle une voiture civile peut être volée.
pub const JACK_MAX_SPEED: f32 = 2.5;

// --- Données --------------------------------------------------------------------------------

/// Le réseau vu par le trafic, calculé une fois : sorties de chaque nœud, nœuds à feux, routes
/// où l'on peut apparaître.
#[derive(Resource)]
struct Net {
    arms: Vec<Vec<rules::Arm>>,
    signals: HashSet<u32>,
    spawnable: Vec<usize>,
    /// Où s'arrête une voiture à l'approche de chaque nœud à feux (m avant le nœud).
    stops: Vec<f32>,
    /// Règle de voie de chaque arête (décalage, sens imposé, interdite).
    lanes: Vec<LaneRule>,
    /// Une voiture est garée le long de cette arête : il n'y a pas la place de se ranger.
    parked: Vec<bool>,
    /// Murs des bâtiments : voies trop étroites, et ce qui cache une voiture à la caméra.
    walls: WallGrid,
}

/// Un tronçon à suivre : l'axe de la rue dans le sens de marche, ses voies, la trajectoire de la
/// voie suivie, nœud d'arrivée, groupe de feux.
struct Leg {
    axis: Vec<Vec2>,
    /// Milieu de chaque voie, de gauche à droite (m à droite de l'axe).
    offsets: Vec<f32>,
    lane: usize,
    path: Vec<Vec2>,
    edge: usize,
    arrive: u32,
    cruise: f32,
    /// Feu à respecter avant de s'y engager : nœud et groupe.
    gate: Option<(u32, u8)>,
}

impl Leg {
    /// Décale la trajectoire à `side` mètres à droite de l'axe (changement de voie en cours).
    fn slide_to(&mut self, side: f32) {
        self.path = offset_polyline(&self.axis, side);
    }
}

/// En panne (`npc::breakdown`) : elle ne bouge plus, feux de détresse allumés, et les autres la
/// contournent.
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct Stalled {
    /// Quelqu'un s'en occupe : elle ne disparaît pas.
    pub held: bool,
}

/// Son moteur ne démarre pas : personne ne peut partir avec.
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct Broken;

#[derive(Component)]
pub(crate) struct TrafficAi {
    /// Pourquoi la voiture est limitée (pour le journal de debug).
    why: &'static str,
    cur: Leg,
    next: Option<Leg>,
    /// Virage au bout de `cur`.
    turn: Turn,
    /// Trajectoire suivie : `cur`, le virage, puis `next`.
    route: Route,
    /// La sortie est décidée : on ne change plus ni de voie ni d'avis avant le carrefour.
    settled: bool,
    /// Les points devant la voiture (`rules::track`), lus par les autres aux carrefours.
    track: Vec<(Vec2, Vec2)>,
    /// Où en est la voiture, en travers de la rue (m à droite de l'axe).
    side: f32,
    /// Temps avant de pouvoir changer de voie (s), et contournement en cours : écart à la voie et
    /// distance restante (m).
    lane_in: f32,
    /// Temps passé à laisser passer les autres, à l'arrêt (s).
    waited: f32,
    /// À l'arrêt depuis (s), quelle qu'en soit la raison.
    stopped: f32,
    detour: Option<(f32, f32)>,
    stuck: Stuck,
    /// Secondes avant de pouvoir klaxonner de nouveau.
    honk: f32,
    /// Rangée devant une sirène : décalage vers le trottoir (m).
    pull_over: Option<f32>,
}

impl TrafficAi {
    fn new(cur: Leg, next: Option<Leg>) -> Self {
        let mut ai = Self {
            why: "libre",
            side: cur.offsets[cur.lane],
            cur,
            next: None,
            turn: Turn::Straight,
            route: Route::default(),
            settled: false,
            track: Vec::new(),
            lane_in: LANE_EVERY,
            waited: 0.0,
            stopped: 0.0,
            detour: None,
            stuck: Stuck::default(),
            honk: HONK_EVERY,
            pull_over: None,
        };
        ai.set_next(next);
        ai
    }

    /// Peut-elle tomber en panne ici sans boucher la rue ? Dans la file de droite, loin du
    /// carrefour, et il reste de quoi la doubler : une autre file, ou la voie d'en face.
    pub(crate) fn can_stall(&self, pos: Vec2) -> bool {
        let lanes = self.cur.offsets.len();
        self.detour.is_none()
            && self.pull_over.is_none()
            && self.cur.lane + 1 == lanes
            && (lanes > 1 || self.cur.offsets[0] > 1.0)
            && remaining(&self.cur.path, pos) > STALL_CLEAR
    }

    /// Le tronçon suivant change : nouveau virage, nouvelle trajectoire.
    fn set_next(&mut self, next: Option<Leg>) {
        self.turn = next.as_ref().map_or(Turn::Straight, |n| {
            turn_of(last_heading(&self.cur.axis), first_heading(&n.axis))
        });
        self.next = next;
        self.trace();
    }

    /// Recalcule la trajectoire à partir des deux tronçons.
    fn trace(&mut self) {
        self.route = match &self.next {
            Some(next) => {
                let radius = rules::turn_radius(self.cur.cruise, next.cruise);
                junction_path(&self.cur.path, &next.path, radius)
            }
            None => Route {
                path: self.cur.path.clone(),
                ..default()
            },
        };
    }

    /// Le virage est fini : `next` devient le tronçon en cours.
    fn advance(&mut self) -> bool {
        let Some(next) = self.next.take() else {
            return false;
        };
        self.side = next.offsets[next.lane];
        self.cur = next;
        self.detour = None;
        self.pull_over = None;
        self.settled = false;
        self.lane_in = self.lane_in.max(1.0);
        true
    }

    /// Où la voiture veut rouler (m à droite de l'axe) : milieu de sa voie, plus l'écart d'un
    /// contournement ou d'un rangement.
    fn goal(&self) -> f32 {
        let shift = self.pull_over.or(self.detour.map(|d| d.0)).unwrap_or(0.0);
        self.cur.offsets[self.cur.lane] + shift
    }

    /// Glisse vers le milieu de la voie visée (ou vers l'écart d'un contournement).
    fn slide(&mut self, speed: f32, dt: f32) {
        if let Some((_, left)) = &mut self.detour {
            *left -= speed.max(0.0) * dt;
            if *left <= 0.0 {
                self.detour = None;
            }
        }
        let goal = self.goal();
        let share = if self.detour.is_some() || self.pull_over.is_some() {
            DETOUR_SHARE
        } else {
            LANE_SIDE_SHARE
        };
        let step = (speed.max(0.0) * share).min(LANE_SIDE_SPEED) * dt;
        let moved = (goal - self.side).clamp(-step, step);
        if moved != 0.0 {
            self.side += moved;
            self.cur.slide_to(self.side);
            self.trace();
        }
    }
}

#[derive(Component)]
struct WarningState {
    remaining: f32,
}

#[derive(Component)]
struct WarningLamp(Entity);

#[derive(Resource)]
struct WarningAssets {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

/// Une voiture du trafic klaxonne en `pos` (jouée par `audio`).
#[derive(Message, Debug, Clone, Copy)]
pub struct Honk(pub Vec3);

#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct CarJackRequest {
    pub vehicle: Entity,
    pub attacker: Vec3,
}

/// Une voiture bloquée derrière une autre klaxonne après ce délai (s), puis toutes les 6 à 12 s.
const HONK_AFTER: f32 = 3.0;
const HONK_EVERY: f32 = 6.0;

#[derive(Resource)]
struct SpawnTimer(Timer);

pub struct TrafficPlugin;

impl Plugin for TrafficPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Honk>()
            .add_message::<CarJackRequest>()
            .add_systems(Startup, build_warning_assets)
            .insert_resource(SpawnTimer(Timer::from_seconds(
                SPAWN_TICK,
                TimerMode::Repeating,
            )))
            .add_systems(OnEnter(AppState::Playing), build_net)
            .add_systems(
                Update,
                (
                    (manage_traffic, carjack).in_set(GameSet::Simulation),
                    drive_traffic.in_set(GameSet::Ai),
                )
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                // Après : une voiture retirée à cette image n'est plus là pour recevoir ses feux.
                update_warning_lights
                    .after(manage_traffic)
                    .after(carjack)
                    .in_set(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            );
    }
}

fn build_warning_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(WarningAssets {
        mesh: meshes.add(Cuboid::new(0.24, 0.1, 0.1)),
        material: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.32, 0.04),
            emissive: LinearRgba::rgb(3.0, 0.8, 0.05),
            unlit: true,
            ..default()
        }),
    });
}

fn to_v2(p: [f32; 2]) -> Vec2 {
    Vec2::from(p)
}

/// Le tronçon qui suit l'arête `edge` dans le sens `forward` (de `a` vers `b`), sur la voie `lane`
/// (la dernière s'il n'y en a pas autant).
fn leg(graph: &Graph, net_lanes: &[LaneRule], edge: usize, forward: bool, lane: usize) -> Leg {
    let e = &graph.edges[edge];
    let mut axis: Vec<Vec2> = e.points.iter().copied().map(to_v2).collect();
    if !forward {
        axis.reverse();
    }
    let arrive = if forward { e.b } else { e.a };
    let offsets = net_lanes[edge].offsets.clone();
    let lane = lane.min(offsets.len() - 1);
    Leg {
        path: offset_polyline(&axis, offsets[lane]),
        axis,
        offsets,
        lane,
        edge,
        arrive,
        cruise: road_speed(&e.class),
        gate: None,
    }
}

/// Une façon de quitter un carrefour : la rue prise, son cap, et le premier feu rencontré.
struct Exit {
    arm: rules::Arm,
    gate: Option<(u32, u8)>,
}

/// Les sorties du carrefour au bout de `from`. Un grand carrefour est dessiné en plusieurs nœuds
/// reliés par des bouts de rue de quelques mètres : on les traverse d'une traite, au lieu de
/// tourner à chaque nœud.
fn exits(graph: &Graph, net: &Net, from: &Leg) -> Vec<Exit> {
    let signal = |node: u32, edge: usize| {
        net.signals
            .contains(&node)
            .then(|| (node, arm_group(graph, node, edge)))
    };
    let mut out = Vec::new();
    let mut inside = vec![from.arrive];
    let mut todo = vec![(from.arrive, from.edge, 0.0, signal(from.arrive, from.edge))];
    while let Some((node, came, crossed, gate)) = todo.pop() {
        for arm in &net.arms[node as usize] {
            // Pas de demi-tour sur place : il y a toujours une autre sortie (`prune_dead_ends`).
            if arm.edge == came {
                continue;
            }
            let e = &graph.edges[arm.edge];
            let far = if arm.forward { e.b } else { e.a };
            let crossed = crossed + e.length;
            let goes_on = net.arms[far as usize].iter().any(|a| a.edge != arm.edge);
            if e.length < CROSSING_EDGE && crossed < CROSSING_MAX && goes_on {
                if !inside.contains(&far) {
                    inside.push(far);
                    todo.push((
                        far,
                        arm.edge,
                        crossed,
                        gate.or_else(|| signal(far, arm.edge)),
                    ));
                }
                continue;
            }
            let mut pts: Vec<Vec2> = e.points.iter().copied().map(to_v2).collect();
            if !arm.forward {
                pts.reverse();
            }
            out.push(Exit {
                arm: rules::Arm {
                    edge: arm.edge,
                    forward: arm.forward,
                    dir: first_heading(&pts),
                },
                gate,
            });
        }
    }
    out
}

/// Tronçon suivant, tiré au hasard à l'arrivée de `from` selon les règles de `choose_turn`, sur la
/// voie qui convient à ce virage. `strict` : seulement un virage permis depuis la voie de `from`
/// (trop tard pour en changer).
fn pick_next(graph: &Graph, net: &Net, from: &Leg, roll: f32, strict: bool) -> Option<Leg> {
    let heading = last_heading(&from.axis);
    let mut outs = exits(graph, net, from);
    if strict {
        let lanes = from.offsets.len();
        outs.retain(|x| turn_of(heading, x.arm.dir).allowed_from(from.lane, lanes));
    }
    let dirs: Vec<Vec2> = outs.iter().map(|x| x.arm.dir).collect();
    let Exit { arm, gate } = &outs[choose_turn(heading, &dirs, roll)?];
    let mut next = leg(graph, &net.lanes, arm.edge, arm.forward, 0);
    next.gate = *gate;
    let end = from.path.last().copied().unwrap_or_default();
    let lane = entry_lane(
        turn_of(heading, arm.dir),
        end,
        next.axis[0],
        arm.dir,
        &next.offsets,
    );
    if lane != 0 {
        next.lane = lane;
        next.slide_to(next.offsets[lane]);
    }
    Some(next)
}

fn build_net(mut commands: Commands, graph: Res<RoadGraph>, map: Res<MapData>) {
    commands.insert_resource(Net::new(&graph, &map));
}

/// Murs des bâtiments de la carte (contours et cours intérieures).
pub(crate) fn building_walls(map: &MapFile) -> WallGrid {
    WallGrid::new(
        map.buildings
            .iter()
            .flat_map(|b| std::iter::once(&b.outer).chain(b.holes.iter()))
            .flat_map(|ring| {
                (0..ring.len()).map(move |i| (to_v2(ring[i]), to_v2(ring[(i + 1) % ring.len()])))
            }),
        20.0,
    )
}

/// Les rues où une voiture est garée : le trafic y laisse la file de droite libre.
fn parked_edges(graph: &Graph) -> Vec<bool> {
    let spots = mapgen::parking::parking_spots(graph, mapgen::parking::SEED);
    graph
        .edges
        .iter()
        .map(|e| {
            mapgen::lanes::parks(&e.class, e.width, e.oneway)
                && spots.iter().any(|s| {
                    e.points.windows(2).any(|w| {
                        let near = rules::closest(to_v2(w[0]), to_v2(w[1]), to_v2(s.pos));
                        near.distance(to_v2(s.pos)) < e.width / 2.0
                    })
                })
        })
        .collect()
}

/// Pour chaque nœud, distance (m) à laquelle s'arrête le centre d'une voiture : juste avant la
/// ligne peinte (`map::roads::stop_lines`).
fn stop_distances(graph: &Graph) -> Vec<f32> {
    let mut widest = vec![0.0_f32; graph.nodes.len()];
    for e in &graph.edges {
        for n in [e.a, e.b] {
            widest[n as usize] = widest[n as usize].max(e.width);
        }
    }
    widest
        .into_iter()
        .map(|w| stop_line(w) + STOP_GAP)
        .collect()
}

/// Retire les rues d'où une voiture ne pourrait sortir qu'en faisant demi-tour (impasse, sens
/// unique qui quitte la carte), de proche en proche : au bout, elle tournerait en rond.
fn prune_dead_ends(graph: &Graph, arms: &mut [Vec<rules::Arm>]) {
    loop {
        let exits: Vec<Vec<usize>> = arms
            .iter()
            .map(|v| v.iter().map(|a| a.edge).collect())
            .collect();
        let mut removed = false;
        for v in arms.iter_mut() {
            v.retain(|a| {
                let e = &graph.edges[a.edge];
                let far = if a.forward { e.b } else { e.a };
                let goes_on = exits[far as usize].iter().any(|x| *x != a.edge);
                removed |= !goes_on;
                goes_on
            });
        }
        if !removed {
            return;
        }
    }
}

impl Net {
    fn new(graph: &Graph, map: &MapFile) -> Self {
        let n = graph.nodes.len() as u32;
        // Murs des bâtiments : une route trop proche d'un mur est interdite ou à sens imposé,
        // sinon la voiture s'y coince.
        let walls = building_walls(map);
        let parked = parked_edges(graph);
        let mut lanes: Vec<LaneRule> = graph
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let pts: Vec<Vec2> = e.points.iter().copied().map(to_v2).collect();
                let far = (e.width / 2.0 + 2.0).max(TWO_WAY_CLEAR + 1.0);
                let clear = path_clearance(&walls, &pts, 3.0, far);
                lane_rule(clear, e.width, e.oneway, parked[i], i)
            })
            .collect();
        let allowed = |a: &rules::Arm| {
            let lane = &lanes[a.edge];
            !lane.banned && lane.only.is_none_or(|fwd| fwd == a.forward)
        };
        let mut arms: Vec<Vec<rules::Arm>> = (0..n)
            .map(|node| {
                let mut v = arms(graph, node);
                v.retain(|a| allowed(a));
                v
            })
            .collect();
        prune_dead_ends(graph, &mut arms);
        // Un seul sens reste ouvert dans certaines rues : le trafic n'y naît que dans celui-là.
        let usable: HashSet<(usize, bool)> =
            arms.iter().flatten().map(|a| (a.edge, a.forward)).collect();
        for (i, lane) in lanes.iter_mut().enumerate() {
            match (usable.contains(&(i, true)), usable.contains(&(i, false))) {
                (true, true) => {}
                (false, false) => lane.banned = true,
                (fwd, _) => lane.only = Some(fwd),
            }
        }
        Net {
            arms,
            signals: map.traffic_signals.iter().map(|s| s.node).collect(),
            stops: stop_distances(graph),
            spawnable: graph
                .edges
                .iter()
                .enumerate()
                .filter(|(i, e)| e.points.len() >= 2 && e.length >= MIN_EDGE && !lanes[*i].banned)
                .map(|(i, _)| i)
                .collect(),
            lanes,
            parked,
            walls,
        }
    }

    /// Morceaux des routes ouvertes qui tombent dans l'anneau autour de `center`.
    fn pieces(&self, graph: &Graph, center: Vec2) -> Pieces {
        let lines: Vec<(usize, Vec<Vec2>)> = self
            .spawnable
            .iter()
            .map(|&i| {
                (
                    i,
                    graph.edges[i].points.iter().copied().map(to_v2).collect(),
                )
            })
            .collect();
        Pieces::in_ring(
            lines.iter().map(|(i, p)| (*i, p.as_slice())),
            center,
            SPAWN_MIN,
            SPAWN_MAX,
        )
    }

    /// Une voiture à faire apparaître : tronçon de départ, position et cap, tirés au mètre dans
    /// l'anneau autour de `center`, loin du joueur `me` et hors de la vue de la caméra.
    #[allow(clippy::too_many_arguments)]
    fn spawn_spot(
        &self,
        graph: &Graph,
        pieces: &Pieces,
        me: Vec2,
        view: &View,
        rolls: [f32; 2],
        taken: &[Vec2],
    ) -> Option<(Leg, Vec2, Vec2)> {
        let (edge, along) = pieces.pick(rolls[0])?;
        let e = &graph.edges[edge];
        let forward = self.lanes[edge].only.unwrap_or(e.oneway || rolls[1] < 0.5);
        // Le même tirage donne le sens (sa moitié), puis la voie (sa place dans la moitié).
        let lanes = self.lanes[edge].offsets.len();
        let lane = ((rolls[1] * 2.0).fract() * lanes as f32) as usize;
        let first = leg(graph, &self.lanes, edge, forward, lane);
        let total: f32 = first.path.windows(2).map(|w| w[0].distance(w[1])).sum();
        // `along` est compté depuis `a` sur l'axe ; la voie peut aller dans l'autre sens.
        let frac = (along / e.length.max(1.0)).clamp(0.0, 1.0);
        let frac = if forward { frac } else { 1.0 - frac };
        let (pos, dir) = point_along(&first.path, frac * total)?;
        let ok = pos.distance(me) >= SPAWN_NEAR
            && !view.sees_car(&self.walls, pos, dir)
            && taken.iter().all(|t| t.distance(pos) >= SPAWN_CLEARANCE);
        ok.then_some((first, pos, dir))
    }

    /// Faut-il retirer cette voiture ? Loin du centre de l'anneau ou bloquée depuis longtemps,
    /// et jamais sous les yeux du joueur.
    fn retire(&self, view: &View, center: Vec2, pos: Vec2, dir: Vec2, blocked: f32) -> bool {
        let far = pos.distance(center) > DESPAWN_DIST;
        let stuck = blocked > BLOCKED_DESPAWN;
        (far || stuck) && !view.sees_car(&self.walls, pos, dir)
    }
}

// --- Systèmes -------------------------------------------------------------------------------

/// Fait apparaître des voitures dans l'anneau (hors de vue) et retire celles qui s'éloignent
/// ou qui ne bougent plus depuis trop longtemps.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn manage_traffic(
    mut commands: Commands,
    time: Res<Time>,
    mut timer: ResMut<SpawnTimer>,
    graph: Res<RoadGraph>,
    net: Res<Net>,
    map: Res<MapData>,
    fleet: Res<crate::vehicle::fleet::Fleet>,
    mut rng: ResMut<GameRng>,
    town: InTown,
    cam: Query<&Transform, crate::core::MainCamera>,
    traffic: Query<(Entity, &Transform, &TrafficAi, Option<&Stalled>), With<Traffic>>,
    vehicles: Query<&Transform, Or<(With<Vehicle>, With<Police>)>>,
    mut chic: Local<Option<crate::vehicle::civilian::Chic>>,
    mut motion: Local<Motion>,
) {
    if !timer.0.tick(time.delta()).just_finished() {
        return;
    }
    let Some(me) = town.pos() else {
        return;
    };
    let vel = motion.update(me, SPAWN_TICK);
    let center = spawn_center(me, vel, LEAD_SECS, LEAD_MAX);
    let view = camera_view(&cam, me, town.indoors());
    let mut count = 0;
    let (mut slow, mut blocked) = (0, 0);
    for (e, tf, ai, stalled) in &traffic {
        blocked += usize::from(ai.stuck.blocked > 10.0);
        if ai.stuck.blocked > 25.0 {
            debug!(
                "trafic bloqué {:.0} s en ({:.0}, {:.0}) : {} (fin de voie {:.0} m, voisin {:.1} m)",
                ai.stuck.blocked,
                tf.translation.x,
                tf.translation.z,
                ai.why,
                remaining(&ai.cur.path, Vec2::new(tf.translation.x, tf.translation.z)),
                vehicles
                    .iter()
                    .map(|o| o.translation.distance(tf.translation))
                    .filter(|d| *d > 0.01)
                    .fold(f32::MAX, f32::min)
            );
        }
        slow += usize::from(ai.stuck.blocked > 25.0);
        let pos = tf.translation.xz();
        let dir = tf.forward().xz().normalize_or(Vec2::NEG_Y);
        // `blocked` ne compte que celles qui accélèrent sans avancer ; dans un bouchon, elles
        // freinent toutes derrière la première.
        let halted = ai.stuck.blocked.max(ai.stopped);
        let held = stalled.is_some_and(|s| s.held);
        if !held && net.retire(&view, center, pos, dir, halted) {
            commands.entity(e).despawn();
        } else {
            count += 1;
        }
    }
    debug!("trafic : {count} voitures, {blocked} sans repartir depuis 10 s, {slow} depuis 25 s");
    if count >= TARGET_CARS || net.spawnable.is_empty() {
        return;
    }
    let chic = chic.get_or_insert_with(|| civilian::chic(&map));
    let pieces = net.pieces(&graph, center);
    let taken: Vec<Vec2> = vehicles.iter().map(|t| t.translation.xz()).collect();
    for _ in 0..SPAWN_TRIES {
        let rolls = [rng.next_f32(), rng.next_f32()];
        let Some((first, pos, dir)) = net.spawn_spot(&graph, &pieces, me, &view, rolls, &taken)
        else {
            continue;
        };
        if !crate::map::is_playable(&map, pos.into(), 4.0) {
            continue;
        }
        let (spec, paint) = civilian::random_car(chic, pos.into(), &mut rng);
        let next = pick_next(&graph, &net, &first, rng.next_f32(), false);
        let car = civilian::spawn(&mut commands, &fleet, spec, paint, pos, dir);
        commands.entity(car).insert((
            Traffic,
            TrafficAi::new(first, next),
            CollisionEventsEnabled, // pour les feux de détresse après un choc
        ));
        return; // une voiture par décision : l'anneau se remplit en quelques secondes
    }
}

/// La vue de la caméra, à plat. Sans caméra, on regarde vers le nord depuis le joueur.
pub(crate) fn camera_view(
    cam: &Query<&Transform, crate::core::MainCamera>,
    me: Vec2,
    indoors: bool,
) -> View {
    let mut view = cam.single().map_or(View::new(me, Vec2::NEG_Y), |c| {
        let mut v = View::new(c.translation.xz(), c.forward().xz());
        v.above_roofs = c.translation.y > ABOVE_ROOFS;
        v
    });
    view.indoors = indoors;
    view
}

fn update_warning_lights(
    mut commands: Commands,
    time: Res<Time>,
    mut hits: MessageReader<CollisionStart>,
    assets: Res<WarningAssets>,
    fleet: Res<crate::vehicle::fleet::Fleet>,
    mut cars: Query<(Entity, &Model, Option<&mut WarningState>), With<Traffic>>,
    stalled: Query<Entity, (With<Stalled>, With<Traffic>)>,
    lamps: Query<(Entity, &WarningLamp)>,
    mut visibility: Query<&mut Visibility, With<WarningLamp>>,
) {
    let mut initialized = HashSet::new();
    // Les deux voitures d'un choc, si ce sont des civiles, et celles qui sont en panne.
    let shocked = hits.read().flat_map(|hit| {
        [
            hit.body1.unwrap_or(hit.collider1),
            hit.body2.unwrap_or(hit.collider2),
        ]
    });
    let alight = shocked
        .map(|car| (car, WARNING_DURATION))
        .chain(stalled.iter().map(|car| (car, STALLED_WARNING)));
    for (car, secs) in alight {
        let Ok((_, model, warning)) = cars.get_mut(car) else {
            continue;
        };
        if let Some(mut warning) = warning {
            warning.remaining = warning.remaining.max(secs);
            continue;
        }
        if !initialized.insert(car) {
            continue;
        }
        commands
            .entity(car)
            .try_insert(WarningState { remaining: secs });
        // Aux quatre coins, à hauteur des phares, au ras de la carrosserie.
        let size = fleet.size(SPECS[model.spec].body());
        let (x, z) = (size.x * 0.36, size.z / 2.0 + 0.02);
        for x in [-x, x] {
            for z in [-z, z] {
                commands.spawn((
                    WarningLamp(car),
                    Mesh3d(assets.mesh.clone()),
                    MeshMaterial3d(assets.material.clone()),
                    Transform::from_xyz(x, -0.05 * size.y, z),
                    Visibility::Hidden,
                    ChildOf(car),
                ));
            }
        }
    }

    let dt = time.delta_secs();
    for (car, _, warning) in &mut cars {
        let Some(mut warning) = warning else { continue };
        warning.remaining -= dt;
        if warning.remaining <= 0.0 {
            commands.entity(car).remove::<WarningState>();
        }
    }

    let blink_on = ((time.elapsed_secs() * 4.0).floor() as u32).is_multiple_of(2);
    for (lamp_entity, lamp) in &lamps {
        let active = cars
            .get_mut(lamp.0)
            .is_ok_and(|(.., warning)| warning.is_some_and(|warning| warning.remaining > 0.0));
        if active {
            if let Ok(mut visible) = visibility.get_mut(lamp_entity) {
                visible.set_if_neq(if blink_on {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        } else {
            commands.entity(lamp_entity).despawn();
        }
    }
}

/// Les véhicules qui tiennent de la place sur la chaussée : trafic, police, voiture du joueur ou
/// abandonnée en pleine rue, mais pas les voitures garées le long du trottoir.
type RollingBody = (Or<(With<Vehicle>, With<Police>)>, Without<Parked>);

/// Les personnes à pied : ni voiture, ni joueur au volant (son corps est désactivé).
type Walking = (
    Without<Vehicle>,
    Without<Police>,
    Without<RigidBodyDisabled>,
);

/// Conduite des voitures civiles : suit sa voie, en change quand il faut, ralentit selon les
/// feux, les carrefours et la voiture de devant, puis écrit ses ordres dans `VehicleInput`.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn drive_traffic(
    time: Res<Time>,
    graph: Res<RoadGraph>,
    net: Res<Net>,
    lights: Res<TrafficLights>,
    wanted: Res<WantedLevel>,
    mut rng: ResMut<GameRng>,
    mut honks: MessageWriter<Honk>,
    police: Query<(&Transform, &LinearVelocity, &VehicleHealth), With<Police>>,
    others: Query<
        (
            Entity,
            &Transform,
            &LinearVelocity,
            Has<Traffic>,
            Option<&VehicleHealth>,
            Has<Stalled>,
        ),
        RollingBody,
    >,
    walkers: Query<(&Transform, &Health), Walking>,
    mut cars: Query<
        (
            Entity,
            &Transform,
            &LinearVelocity,
            &mut VehicleInput,
            &mut TrafficAi,
            Option<&VehicleHealth>,
            Has<Stalled>,
        ),
        With<Traffic>,
    >,
) {
    let dt = time.delta_secs();
    let people: Vec<Vec2> = walkers
        .iter()
        .filter(|(_, h)| h.hp > 0.0)
        .map(|(t, _)| t.translation.xz())
        .collect();
    let rolling: Vec<Rolling> = others
        .iter()
        .map(|(car, t, v, traffic, hp, stalled)| Rolling {
            car,
            seen: Neighbour {
                pos: t.translation.xz(),
                vel: v.0.xz(),
            },
            fwd: t.forward().xz().normalize_or(Vec2::NEG_Y),
            // Une épave ou une voiture en panne ne repartira pas : on la contourne comme une
            // voiture abandonnée.
            traffic: traffic && !wrecked(hp) && !stalled,
        })
        .collect();
    // Les sirènes qui approchent : ni épave, ni barrage, ni voiture arrêtée.
    let sirens: Vec<Vec2> = police
        .iter()
        .filter(|(_, v, hp)| hp.hp > 0.0 && v.0.xz().length() > SIREN_MOVING)
        .map(|(t, ..)| t.translation.xz())
        .collect();
    // Où va chacun : les voitures du trafic annoncent leur trajectoire, les autres (joueur,
    // police) sont prolongées tout droit.
    let mut plans: Vec<Plan> = Vec::with_capacity(rolling.len());
    for (car, tf, lin, _, mut ai, hp, stalled) in &mut cars {
        if wrecked(hp) || stalled {
            continue;
        }
        ai.track = rules::track(&ai.route.path, tf.translation.xz());
        plans.push(Plan {
            car,
            track: ai.track.clone(),
            speed: lin.0.xz().length(),
            late: match ai.turn {
                _ if remaining(&ai.cur.path, tf.translation.xz()) < 1.0 => 0.0,
                Turn::Left | Turn::Back => LEFT_LATE,
                Turn::Right => RIGHT_LATE,
                Turn::Straight => 0.0,
            },
            waits: !may_go(&ai, &lights, &net, tf.translation.xz()),
        });
    }
    for o in rolling.iter().filter(|o| !o.traffic) {
        let speed = o.seen.vel.length();
        if speed > 1.5 {
            let dir = o.seen.vel / speed;
            let reach = (speed * 1.8).min(26.0);
            plans.push(Plan {
                car: o.car,
                track: rules::track(&[o.seen.pos, o.seen.pos + dir * reach], o.seen.pos),
                speed,
                late: -1.0, // il ne nous laissera pas passer
                waits: false,
            });
        }
    }
    let mut near: Vec<Neighbour> = Vec::new();
    for (car, tf, lin, mut input, mut ai, hp, stalled) in &mut cars {
        let ai = &mut *ai;
        let pos = Vec2::new(tf.translation.x, tf.translation.z);
        let fwd3 = *tf.forward();
        let fwd = Vec2::new(fwd3.x, fwd3.z).normalize_or(Vec2::NEG_Y);
        let speed = lin.dot(fwd3);
        ai.stopped = if speed.abs() < 0.5 {
            ai.stopped + dt
        } else {
            0.0
        };
        if wrecked(hp) {
            *input = VehicleInput::default();
            continue;
        }
        if stalled {
            *input = VehicleInput {
                throttle: pedal(speed, 0.0),
                ..default()
            };
            continue;
        }
        let siren_near =
            wanted.stars > 0 && sirens.iter().any(|cop| cop.distance(pos) <= SIREN_RANGE);
        // On ne se range que depuis la file de droite, et pas dans un carrefour ; les autres
        // files ralentissent.
        let curb_lane = ai.cur.lane + 1 == ai.cur.offsets.len();
        if !siren_near {
            ai.pull_over = None;
        } else if curb_lane
            && ai.pull_over.is_none()
            && remaining(&ai.cur.path, pos) > LANE_LOCK_DIST
        {
            ai.pull_over = Some(if net.parked[ai.cur.edge] {
                0.0
            } else {
                curb_room(&net.walls, pos, fwd)
            });
            ai.detour = None;
        }

        // Virage terminé : on passe au tronçon suivant et on tire celui d'après.
        if remaining(&ai.route.path, pos) <= ai.route.after && ai.advance() {
            let next = pick_next(&graph, &net, &ai.cur, rng.next_f32(), false);
            ai.set_next(next);
        }
        let left = remaining(&ai.cur.path, pos);
        near.clear();
        near.extend(
            rolling
                .iter()
                .filter(|o| o.car != car)
                .map(|o| o.seen)
                .filter(|o| o.pos.distance_squared(pos) < LANE_VIEW * LANE_VIEW),
        );
        // Mètres avant le début du virage : c'est là que tout doit être décidé.
        let to_curve = remaining(&ai.route.path, pos) - ai.route.curve;
        if to_curve > LANE_LOCK_DIST {
            change_lane(ai, pos, lin.0.xz(), left, &near, dt);
        } else if !ai.settled {
            ai.settled = true;
            // Pas arrivé dans la bonne voie à temps : on prend une autre rue.
            if to_curve > 1.0
                && !ai.turn.allowed_from(ai.cur.lane, ai.cur.offsets.len())
                && let Some(next) = pick_next(&graph, &net, &ai.cur, rng.next_f32(), true)
            {
                ai.set_next(Some(next));
            }
        }
        ai.slide(speed, dt);

        // Vitesse maximale permise : croisière, carrefour, feu, voiture devant.
        let mut cap = ai.cur.cruise;
        let mut why = "libre";
        cap = cap.min(rules::curve_speed(&ai.track));
        let gate = ai.next.as_ref().and_then(|n| n.gate);
        let signaled = gate.is_some();
        if left < JUNCTION_APPROACH && net.arms[ai.cur.arrive as usize].len() >= 3 && !signaled {
            cap = cap.min(JUNCTION_SPEED);
            why = "carrefour";
        }
        if let Some((node, group)) = gate {
            let phase = lights.phase(node, group);
            let to_line = left - net.stops[ai.cur.arrive as usize];
            if must_stop(phase, to_line, speed) {
                cap = cap.min(stop_speed(to_line));
                why = "feu";
            }
        }
        if siren_near {
            // Rangée, elle attend que la sirène soit passée. Sans place pour se ranger, s'arrêter
            // boucherait la rue : elle continue jusqu'à la suivante.
            let there = (ai.goal() - ai.side).abs() < 0.1;
            cap = cap.min(match ai.pull_over {
                Some(0.0) => f32::INFINITY,
                Some(_) if there => 0.0,
                _ => PULL_OVER_SPEED,
            });
            why = "sirène";
        }
        // Le véhicule devant nous, le long de la trajectoire (et pas tout droit : dans un virage,
        // la file d'en face n'est pas un obstacle).
        let lead = rolling
            .iter()
            .filter(|o| o.car != car && o.seen.pos.distance_squared(pos) < LOOK_AHEAD * LOOK_AHEAD)
            .filter_map(|o| gap_on_track(&ai.track, o.seen.pos, o.fwd).map(|gap| (gap, o)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((gap, o)) = lead {
            // Un véhicule arrêté qui n'est pas dans la file : on le contourne. On s'arrête assez
            // loin de lui pour avoir la place de se déporter.
            let halted = !o.traffic && o.seen.vel.length() < 0.5;
            let follow = follow_speed(gap + 1.0 - if halted { DETOUR_ROOM } else { 0.0 });
            if halted
                && ai.detour.is_none()
                && (ai.stopped > DETOUR_AFTER || left - gap > DETOUR_CLEAR)
                && left > LANE_LOCK_DIST
                && let Some(side) = detour_side(ai, pos, lin.0.xz(), fwd, &near)
            {
                ai.detour = Some((side, gap + DETOUR_LENGTH));
            }
            if follow < cap {
                why = "devant";
            }
            // Déporté, on passe à côté de lui au pas.
            cap = cap.min(if ai.detour.is_some() && gap > 1.0 {
                follow.max(2.5)
            } else {
                follow
            });
        }
        // Celles dont la trajectoire croise la nôtre : le premier arrivé passe.
        if let Some(me) = plans.iter().find(|p| p.car == car) {
            for o in plans.iter().filter(|o| o.car != car && !o.waits) {
                let far = |t: &[(Vec2, Vec2)]| {
                    t.first()
                        .is_none_or(|(p, _)| p.distance_squared(pos) > MEET_RANGE * MEET_RANGE)
                };
                if far(&o.track) || lead.is_some_and(|(_, l)| l.car == o.car) {
                    continue;
                }
                let Some(m) = rules::meeting(&me.track, &o.track) else {
                    continue;
                };
                let give =
                    rules::yield_speed(&m, (me.speed, me.late), (o.speed, o.late), me.car < o.car);
                if let Some(mut give) = give {
                    if ai.waited > MEET_PATIENCE {
                        give = give.max(MEET_CREEP);
                    }
                    if give < cap {
                        why = "priorité";
                        cap = give;
                    }
                }
            }
        }
        // Les passants et les agents n'ont pas de collider : on les cherche dans le couloir.
        if let Some(gap) = rules::person_ahead(pos, fwd, &people, PERSON_AHEAD, PERSON_SIDE) {
            let stop = stop_speed(gap - HALF_CAR - PERSON_GAP);
            if stop < cap {
                why = "piéton";
            }
            cap = cap.min(stop);
        }
        ai.why = why;
        if why == "priorité" && speed < 0.5 {
            ai.waited += dt;
        } else if speed > 3.0 || why != "priorité" && cap > 1.0 {
            ai.waited = 0.0;
        }
        ai.honk -= dt;
        if matches!(why, "devant" | "piéton") && ai.stopped > HONK_AFTER && ai.honk <= 0.0 {
            honks.write(Honk(tf.translation));
            ai.honk = HONK_EVERY * (1.0 + rng.next_f32());
        }

        // Volant : la fonction de la police. L'accélérateur, lui, tient notre vitesse permise.
        let path: &[Vec2] = &ai.route.path;
        let ahead = (2.5 + 0.38 * speed.max(0.0)).clamp(3.5, 8.0);
        let (Some(aim), Some(far)) = (
            aim_point(path, pos, ahead),
            aim_point(path, pos, ahead * 1.6),
        ) else {
            continue;
        };
        let (mut steer, _) = steer_throttle(fwd, pos, speed, cap, aim, far);
        let mut throttle = pedal(speed, cap);
        ai.stuck = unstick(ai.stuck, dt, speed, throttle);
        if ai.stuck.reverse > 0.0 {
            throttle = -1.0;
            steer = -steer;
        }
        *input = VehicleInput {
            throttle,
            steer,
            handbrake: false,
        };
    }
}

/// Une voiture à 0 PV ne roule plus.
fn wrecked(hp: Option<&VehicleHealth>) -> bool {
    hp.is_some_and(|h| h.hp <= 0.0)
}

/// De combien (m) une voiture en `pos` peut se serrer à droite sans toucher un mur (0 : pas de
/// place).
fn curb_room(walls: &WallGrid, pos: Vec2, fwd: Vec2) -> f32 {
    let right = Vec2::new(-fwd.y, fwd.x);
    let steps = [PULL_OVER_OFFSET, PULL_OVER_OFFSET * 0.5];
    steps
        .into_iter()
        .find(|d| {
            let ahead = [pos + right * *d, pos + right * *d + fwd * 8.0];
            path_clearance(walls, &ahead, 1.0, 2.0 * rules::MIN_CLEAR) >= rules::MIN_CLEAR
        })
        .unwrap_or(0.0)
}

/// Accélérateur (1), roue libre (0) ou frein (-1) pour tenir la vitesse permise `cap`.
fn pedal(speed: f32, cap: f32) -> f32 {
    if cap < 0.5 {
        return if speed > 0.3 { -1.0 } else { 0.0 };
    }
    if speed > cap + 0.8 {
        -1.0
    } else if speed > cap {
        0.0
    } else {
        ((cap - speed) * 0.6).clamp(0.25, 1.0)
    }
}

/// Un véhicule sur la chaussée, vu par les conducteurs.
struct Rolling {
    car: Entity,
    seen: Neighbour,
    fwd: Vec2,
    traffic: bool,
}

/// Ce qu'un véhicule compte faire : les points de sa trajectoire, sa vitesse, son retard de
/// priorité (s), et s'il attend à un feu.
struct Plan {
    car: Entity,
    track: Vec<(Vec2, Vec2)>,
    speed: f32,
    late: f32,
    waits: bool,
}

/// Le feu permet-il à cette voiture d'entrer dans le carrefour (ou y est-elle déjà) ?
fn may_go(ai: &TrafficAi, lights: &TrafficLights, net: &Net, pos: Vec2) -> bool {
    let Some((node, group)) = ai.next.as_ref().and_then(|n| n.gate) else {
        return true;
    };
    let to_line = remaining(&ai.cur.path, pos) - net.stops[ai.cur.arrive as usize];
    to_line < -0.5 || lights.phase(node, group) != crate::core::SignalPhase::Red
}

/// Décide de la voie : celle du prochain virage à l'approche du carrefour, sinon la plus dégagée.
fn change_lane(ai: &mut TrafficAi, pos: Vec2, vel: Vec2, left: f32, near: &[Neighbour], dt: f32) {
    ai.lane_in -= dt;
    let lanes = ai.cur.offsets.len();
    if lanes < 2 || ai.lane_in > 0.0 || ai.detour.is_some() {
        return;
    }
    ai.lane_in = LANE_LOOK_EVERY;
    // Le cap de la rue, pas celui de la voiture : elle est parfois de biais.
    let Some(along) = aim_point(&ai.cur.path, pos, 2.0) else {
        return;
    };
    let fwd = aim_point(&ai.cur.path, pos, 5.0)
        .map_or(Vec2::NEG_Y, |p| (p - along).normalize_or(Vec2::NEG_Y));
    let needed = (left < TURN_LANE_DIST)
        .then(|| ai.turn.lane(lanes))
        .flatten();
    let rooms: Vec<f32> = ai
        .cur
        .offsets
        .iter()
        .map(|o| room_ahead(pos, fwd, o - ai.side, near, LANE_VIEW))
        .collect();
    let Some(lane) = better_lane(ai.cur.lane, needed, &rooms) else {
        return;
    };
    let shift = ai.cur.offsets[lane] - ai.side;
    if lane_free(pos, vel, fwd, shift, near) {
        ai.cur.lane = lane;
        ai.lane_in = LANE_EVERY;
        // Tout droit, on ressort du carrefour dans la même file.
        if ai.turn == Turn::Straight
            && let Some(next) = &mut ai.next
        {
            let end = ai.cur.axis.last().copied().unwrap_or(pos);
            let right = last_heading(&ai.cur.axis).perp();
            let from = end + right * ai.cur.offsets[lane];
            let dir = first_heading(&next.axis);
            next.lane = entry_lane(Turn::Straight, from, next.axis[0], dir, &next.offsets);
            next.slide_to(next.offsets[next.lane]);
        }
    }
}

/// De quel côté contourner un véhicule arrêté dans une rue à une voie : à gauche si personne
/// n'arrive en face, `None` sinon ou s'il y a d'autres voies (on en change plutôt).
fn detour_side(ai: &TrafficAi, pos: Vec2, vel: Vec2, fwd: Vec2, near: &[Neighbour]) -> Option<f32> {
    if ai.cur.offsets.len() > 1 {
        return None;
    }
    let side = -DETOUR_SIDE;
    let clear = room_ahead(pos, fwd, side, near, DETOUR_VIEW) >= DETOUR_VIEW;
    (clear && lane_free(pos, vel, fwd, side, near)).then_some(side)
}

/// E près d'une voiture civile à l'arrêt : le conducteur sort, la voiture est volée, crime
/// `CarJack`. (`player::request_enter` ne propose déjà que les voitures civiles à l'arrêt.)
fn carjack(
    mut commands: Commands,
    mut requests: MessageReader<CarJackRequest>,
    cars: Query<&Transform, With<Traffic>>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    for req in requests.read() {
        let Ok(tf) = cars.get(req.vehicle) else {
            continue;
        };
        commands
            .entity(req.vehicle)
            .remove::<(Traffic, TrafficAi)>()
            .insert((Stolen, VehicleInput::default()));
        crimes.write(CrimeCommitted {
            kind: CrimeKind::CarJack,
            pos: tf.translation,
            alarm: false,
        });
        info!("crime: CarJack");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::types::RoadEdge;

    fn edge(a: u32, b: u32, pts: &[[f32; 2]], oneway: bool) -> RoadEdge {
        RoadEdge {
            a,
            b,
            points: pts.to_vec(),
            length: 100.0,
            name: None,
            oneway,
            width: 6.0,
            class: "tertiary".into(),
        }
    }

    /// Une impasse au bout d'une autre impasse : on n'entre dans aucune des deux.
    #[test]
    fn traffic_stays_out_of_dead_ends() {
        let square = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
        let mut nodes = square.to_vec();
        nodes.extend([[200.0, 0.0], [300.0, 0.0]]);
        let mut edges: Vec<RoadEdge> = (0..4)
            .map(|i| {
                let j = (i + 1) % 4;
                edge(i as u32, j as u32, &[square[i], square[j]], false)
            })
            .collect();
        edges.push(edge(1, 4, &[[100.0, 0.0], [200.0, 0.0]], false));
        edges.push(edge(4, 5, &[[200.0, 0.0], [300.0, 0.0]], false));
        let g = Graph { nodes, edges };
        let mut open: Vec<Vec<rules::Arm>> = (0..6).map(|n| arms(&g, n)).collect();
        prune_dead_ends(&g, &mut open);
        assert_eq!(open[1].len(), 2, "la place, pas l'impasse");
        assert!(open[4].iter().all(|a| a.edge == 4), "on en sort");
        assert_eq!(open[0].len(), 2);
    }

    /// Un « T » : 0 — 1 — 2 en ligne, et 3 au sud de 1.
    fn tee() -> (Graph, Net) {
        let nodes = vec![[-100.0, 0.0], [0.0, 0.0], [100.0, 0.0], [0.0, 100.0]];
        let graph = Graph {
            edges: vec![
                edge(0, 1, &[[-100.0, 0.0], [0.0, 0.0]], false),
                edge(1, 2, &[[0.0, 0.0], [100.0, 0.0]], false),
                edge(1, 3, &[[0.0, 0.0], [0.0, 100.0]], true),
            ],
            nodes,
        };
        let net = Net {
            arms: (0..4).map(|n| arms(&graph, n)).collect(),
            signals: HashSet::new(),
            spawnable: vec![0, 1, 2],
            stops: stop_distances(&graph),
            lanes: graph
                .edges
                .iter()
                .enumerate()
                .map(|(i, e)| lane_rule(20.0, e.width, e.oneway, false, i))
                .collect(),
            parked: vec![false; graph.edges.len()],
            walls: WallGrid::new([], 20.0),
        };
        (graph, net)
    }

    #[test]
    fn leg_runs_on_the_right_and_knows_its_arrival() {
        let (g, net) = tee();
        // Vers l'est : voie au sud de l'axe (z > 0). Vers l'ouest : au nord.
        let east = leg(&g, &net.lanes, 0, true, 0);
        assert!(east.path[0].y > 0.5 && east.arrive == 1);
        let west = leg(&g, &net.lanes, 0, false, 0);
        assert!(west.path[0].y < -0.5 && west.arrive == 0);
        assert!((east.cruise - 10.0).abs() < 1e-5, "tertiaire");
    }

    /// Une panne n'arrive ni près d'un carrefour, ni là où personne ne pourrait passer.
    #[test]
    fn a_breakdown_leaves_room_to_pass() {
        let (g, net) = tee();
        let ai = TrafficAi::new(leg(&g, &net.lanes, 0, true, 0), None);
        let lane = ai.cur.offsets[0];
        assert!(ai.can_stall(Vec2::new(-80.0, lane)));
        assert!(!ai.can_stall(Vec2::new(-10.0, lane)), "au carrefour");
        // Sens unique à une seule file : la rue serait bouchée.
        let mut narrow = leg(&g, &net.lanes, 0, true, 0);
        narrow.offsets = vec![0.0];
        assert!(!TrafficAi::new(narrow, None).can_stall(Vec2::new(-80.0, 0.0)));
    }

    #[test]
    fn junction_choice_never_enters_a_one_way_street_backwards() {
        let (g, net) = tee();
        let from = leg(&g, &net.lanes, 0, true, 0); // arrive en 1 en roulant vers l'est
        // La rue 1→3 est à sens unique de 1 vers 3 : permise depuis 1 ; le retour 3→1 ne l'est pas.
        let seen: HashSet<u32> = (10..200)
            .filter_map(|i| pick_next(&g, &net, &from, i as f32 / 200.0, false))
            .map(|l| l.arrive)
            .collect();
        assert!(seen.contains(&2), "tout droit, vers l'est");
        assert!(seen.contains(&3), "à droite, vers le sud");
        assert!(
            !seen.contains(&0),
            "demi-tour quasi jamais s'il y a d'autres sorties (poids 0,02)"
        );
        // Arrivé en 3 par la rue à sens unique, la seule sortie est le demi-tour interdit : aucune.
        let at_three = leg(&g, &net.lanes, 2, true, 0);
        assert!(pick_next(&g, &net, &at_three, 0.5, false).is_none());
    }
}
