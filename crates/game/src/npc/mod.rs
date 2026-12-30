//! Piétons (P35, refaits après P85) : une quarantaine de passants autour du joueur. Ils marchent
//! sur les trottoirs, seuls ou à deux, téléphonent, discutent, s'évitent, attendent aux feux.
//!
//! Ils n'ont peur que de ce qui les menace vraiment. Un véhicule qui va leur passer dessus : ils
//! font un pas de côté, sans plus. Un coup de feu, quelqu'un à terre, la police qui poursuit le
//! joueur tout près : une alerte (`alert::Alerts`) dit à toute la rue où est le danger et par où
//! partir. Ils courent alors **le long des trottoirs** (`walk::WalkMap`) jusqu'à être à l'abri, et
//! personne n'y revient tant que ça dure ; plus loin, des curieux s'arrêtent pour regarder. Aucun déplacement ne traverse un mur, et personne ne disparaît sous les yeux du joueur.
//! Pas de corps physique : tout est calculé à la main.

pub mod alert;
pub(crate) mod beat;
pub(crate) mod breakdown;
pub(crate) mod busker;
pub(crate) mod chat;
pub(crate) mod dogs;
pub(crate) mod extras;
mod film;
mod haunts;
pub(crate) mod pigeons;
pub mod rules;
pub(crate) mod scuffle;
pub(crate) mod snatch;
pub mod walk;
mod witness;

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::combat::GunShot;
use crate::combat::rules::{PED_HP, after_hit};
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, DrivenBy, GameRng, GameSet, Health, MapData,
    Money, Player, PlayerAction, PlayerMode, Police, RoadGraph, TimeOfDay, TrafficLights, Vehicle,
    WantedLevel,
};
use crate::input::actions::Action;
use crate::input::feedback::Notice;
use crate::input::offers::{Offers, PRIORITY_PLACE};
use crate::interior::{InTown, Inside, InteractSet, Prompt};
use crate::player::OrbitCamera;
use crate::player::character::MODEL_FACING;
use crate::player::logic::ease_angle;
use crate::player::rig::{Humanoid, RigFactory, look::Look, pose::Act};
use crate::police::beat::OnBeat;
use crate::traffic::CarJackRequest;
use crate::traffic::density::{
    Motion, PEDS_MAX, Pieces, View, crowd_ok, crowded, ped_target, quiet_spot, spawn_center,
};
use crate::traffic::rules::{WallGrid, offset_polyline, path_clearance, point_along};
use crate::world::Weather;
use alert::{Alerts, Danger};
use haunts::Settled;
use mapgen::types::{MapFile, RoadGraph as Graph};
use rules::{
    WALL_MARGIN, aimed_at, flee_dir, impact_damage, in_danger, launch_height, launch_velocity,
    path_from, sidestep, sidewalk_offset, struck, walkable_class,
};
use walk::{Strip, WalkMap, look_ahead, turn_back};

// --- Réglages -------------------------------------------------------------------------------

/// Anneau d'apparition (m) autour d'un centre qui avance devant le joueur quand il roule ; une
/// apparition n'a lieu que hors de la vue de la caméra (`density::View`). Le nombre de piétons
/// suit la longueur de trottoir à moins de `SPAWN_MAX` du joueur (`density::ped_target`).
pub(crate) const SPAWN_MIN: f32 = 30.0;
const SPAWN_MAX: f32 = 85.0;
/// Jamais plus près que ça du joueur lui-même (m), même caché.
const SPAWN_NEAR: f32 = 25.0;
/// Avance du centre de l'anneau : secondes de marche ou de route, au plus tant de mètres.
const LEAD_SECS: f32 = 3.0;
const LEAD_MAX: f32 = 40.0;
/// Disparition : plus loin que ça du centre (m), et hors de vue.
const DESPAWN_DIST: f32 = 110.0;
/// Au-delà du nombre visé plus cette marge, un piéton hors de vue et à plus de `SPAWN_MIN` du
/// joueur s'en va (on arrive d'une rue animée dans un coin calme).
pub(crate) const EXCESS_SLACK: usize = 4;
/// Hauteur de caméra (m) au-dessus de laquelle la foule n'est plus renouvelée.
const CROWD_CEILING: f32 = 90.0;
/// Délai entre deux apparitions groupées (s) et essais de lieu par groupe.
pub(crate) const SPAWN_TICK: f32 = 0.25;
const SPAWN_TRIES: usize = 10;
/// Part des groupes : deux personnes qui discutent sur place, deux qui marchent côte à côte.
pub(crate) const CHAT_SHARE: f32 = 0.14;
pub(crate) const PAIR_SHARE: f32 = 0.30;
/// Écart entre deux personnes côte à côte (m, de part et d'autre du milieu du trottoir).
const PAIR_SIDE: f32 = 0.38;
/// Nombre d'apparences différentes (les corps sont gardés en mémoire et réutilisés).
const LOOKS: usize = 56;
/// Vitesse de marche (m/s).
pub(crate) const WALK_RANGE: (f32, f32) = (1.05, 1.65);
/// Part des passants qui téléphonent en marchant, et qui ont pensé au parapluie.
const PHONE_SHARE: f32 = 0.13;
/// Les gens à poste fixe (aérogare) sont là quand le joueur est à moins de cette distance (m).
const POST_DIST: f32 = 85.0;
const UMBRELLA_SHARE: f32 = 0.65;
/// Pauses : probabilité par seconde de s'arrêter, durée (s).
pub(crate) const PAUSE_RATE: f32 = 0.012;
pub(crate) const PAUSE_RANGE: (f32, f32) = (4.0, 13.0);
pub(crate) const CHAT_RANGE: (f32, f32) = (18.0, 60.0);
/// Au-delà de cette distance (m), les ombres de la carte n'atteignent plus les piétons : une
/// tache sous leurs pieds les remplace.
const CONTACT_SHADOW_DISTANCE: f32 = 22.0;
/// Fuite : vitesse de course (m/s).
const FLEE_SPEED: f32 = 4.3;
/// Écart d'un pas de côté devant un véhicule : vitesse (m/s), durée (s), distance libre exigée (m).
const DODGE_SPEED: f32 = 3.6;
const DODGE_SECS: f32 = 0.65;
const DODGE_ROOM: f32 = 0.7;
/// Vitesse minimale (m/s) d'un véhicule qui fait s'écarter.
const DANGER_MIN_SPEED: f32 = 4.0;
/// Alertes : rayon (m) et durée (s) d'un coup de feu, d'une agression ou d'un accident, et d'une
/// poursuite à pied sous les yeux des passants.
const SHOT_ALERT: (f32, f32) = (32.0, 14.0);
const HURT_ALERT: (f32, f32) = (13.0, 7.0);
const CHASE_ALERT: (f32, f32) = (24.0, 4.0);
/// La police fait fuir à partir de tant d'étoiles, quand une de ses voitures est à moins de
/// `CHASE_NEAR` m du joueur et que lui va à moins de `CHASE_SPEED` m/s (une poursuite qui passe
/// en trombe se regarde). Avec moins d'étoiles, l'arrestation attire seulement les curieux.
const CHASE_STARS: u8 = 2;
const CHASE_NEAR: f32 = 38.0;
const CHASE_SPEED: f32 = 8.0;
const ARREST_ALERT: (f32, f32) = (5.0, 3.0);
/// En fuite, on ne s'arrête qu'à tant de mètres hors du rayon.
const SAFE_MARGIN: f32 = 10.0;
/// Au-delà du rayon, sur cette largeur (m), on voit ce qui se passe : une part des passants
/// s'arrête pour regarder ou appeler, les autres n'avancent pas vers le danger.
const ONLOOK: f32 = 24.0;
const ONLOOK_SHARE: f32 = 0.45;
const ONLOOK_RANGE: (f32, f32) = (6.0, 12.0);
/// Temps de réaction : chances par seconde de se mettre à courir. À moins de `CLOSE` m, aussitôt.
const REACT_RATE: f32 = 4.0;
const CLOSE: f32 = 9.0;
/// Sans issue : durée (s) pendant laquelle on reste accroupi.
const COWER_SECS: f32 = 5.0;
/// Le passant qu'une voiture a failli renverser s'arrête et proteste : part et durée (s).
const PROTEST_SHARE: f32 = 0.6;
const PROTEST_SECS: f32 = 2.6;
/// Arme pointée : portée (m), demi-angle (rad), durée (s) des mains en l'air avant la fuite.
const GUN_RANGE: f32 = 13.0;
const GUN_ANGLE: f32 = 0.16;
const SURRENDER_SECS: f32 = 2.2;
/// Vider ses poches : portée (m) et demi-angle de visée (rad).
const ROB_RANGE: f32 = 3.2;
const ROB_ANGLE: f32 = 0.45;
/// Impact : vitesse minimale de la voiture (m/s), demi-dimensions de sa boîte (m), rayon du piéton.
const HIT_MIN_SPEED: f32 = 2.5;
const CAR_HALF_LEN: f32 = 2.3;
const CAR_HALF_WID: f32 = 0.95;
const PED_RADIUS: f32 = 0.3;
/// Projection : vitesse verticale maximale (m/s), gravité (m/s²), frottement (1/s).
const LAUNCH_UP: f32 = 4.0;
const LAUNCH_GRAVITY: f32 = 14.0;
const LAUNCH_DRAG: f32 = 2.0;
/// Un blessé se relève après ce temps (s). Un mort reste au moins `BODY_SECS`, puis disparaît dès
/// qu'on ne le regarde plus (au plus tard après `BODY_MAX_SECS` de plus).
const KNOCKED_SECS: f32 = 4.5;
const BODY_SECS: f32 = 20.0;
const BODY_MAX_SECS: f32 = 60.0;
/// Un piéton frappé recule de cette distance (m) dans le sens du coup.
const KNOCK_BACK: f32 = 0.6;
/// Vivacité de la rotation du corps et des pas de côté (1/s).
const TURN_RATE: f32 = 8.0;
const SIDE_RATE: f32 = 2.5;

// --- Données --------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Walk,
    /// Arrêté : regarde son téléphone, discute avec quelqu'un (`face`).
    Idle {
        left: f32,
        act: Act,
        face: Option<Vec2>,
    },
    /// S'écarte d'un véhicule ; `driver` : là où est le joueur, si c'est lui qui conduit ; `fear` :
    /// ce qu'il fuyait déjà.
    Dodge {
        dir: Vec2,
        left: f32,
        driver: Option<Vec2>,
        fear: Option<Danger>,
    },
    /// Court le long des trottoirs, loin du danger.
    Flee {
        from: Danger,
        left: f32,
    },
    /// Sans issue : accroupi, les mains sur la tête.
    Cower {
        left: f32,
    },
    /// Mains en l'air devant `from`, puis fuite.
    Surrender {
        from: Vec2,
        left: f32,
    },
    Flying {
        vel: Vec2,
        up: f32,
        t: f32,
    },
    Down {
        left: f32,
    },
}

#[derive(Component)]
pub(crate) struct Ped {
    state: State,
    /// Vitesse de marche (m/s).
    speed: f32,
    /// Fait en marchant : rien, ou téléphoner.
    habit: Act,
    umbrella: bool,
    /// Trajet en cours et tronçon d'où il vient.
    path: Vec<Vec2>,
    idx: usize,
    seg: usize,
    /// Position sur le trajet ; le corps est à `side` mètres sur sa droite.
    at: Vec2,
    side: f32,
    /// Écart habituel (deux personnes côte à côte).
    lane: f32,
    yaw: f32,
    face_down: bool,
    /// Dernière alerte vue de loin : on ne s'arrête pour regarder qu'une fois.
    noticed: u32,
    /// Ses poches sont déjà vides.
    robbed: bool,
    /// Au téléphone avec la police (`witness`).
    calling: bool,
}

impl Ped {
    fn new(state: State, at: Vec2, yaw: f32) -> Self {
        Self {
            state,
            speed: 1.35,
            habit: Act::Free,
            umbrella: false,
            path: Vec::new(),
            idx: 0,
            seg: usize::MAX,
            at,
            side: 0.0,
            lane: 0.0,
            yaw,
            face_down: false,
            noticed: 0,
            robbed: false,
            calling: false,
        }
    }

    fn alive(&self) -> bool {
        !matches!(self.state, State::Down { .. } | State::Flying { .. })
    }

    /// Tient une place pour toujours (employé, voyageur de l'aérogare).
    fn posted(&self) -> bool {
        matches!(self.state, State::Idle { left, .. } if left.is_infinite())
    }

    /// Occupé à marcher ou arrêté : quelque chose peut encore lui faire peur.
    fn calm(&self) -> bool {
        matches!(self.state, State::Walk | State::Idle { .. })
    }

    /// Prend la fuite : demi-tour si le trajet mène au danger.
    fn flee(&mut self, pos: Vec2, from: Danger, left: f32) {
        self.head_away(pos, from);
        self.state = State::Flee { from, left };
    }

    /// Fait demi-tour si l'autre sens du trottoir éloigne mieux du danger.
    fn head_away(&mut self, pos: Vec2, from: Danger) {
        if self.idx == 0 || self.idx >= self.path.len() {
            return;
        }
        let back = turn_back(&self.path, self.idx, self.at);
        let score = |path: &[Vec2], idx: usize| from.safety(look_ahead(path, idx, pos));
        if score(&back, 1) > score(&self.path, self.idx) + 1.0 {
            self.path = back;
            self.idx = 1;
            // `side` rejoint `lane` en marchant : l'inverser d'un coup le ferait sauter de côté.
            self.lane = -self.lane;
        }
    }

    /// Le trottoir qu'il suit mène-t-il vers le danger ?
    fn heads_into(&self, pos: Vec2, danger: Danger) -> bool {
        danger.safety(look_ahead(&self.path, self.idx, pos)) < danger.safety(pos) - 2.0
    }

    /// Reprend sa route depuis `pos`, où une esquive ou une chute l'a amené.
    fn resume(&mut self, pos: Vec2) {
        // On repasse d'abord par l'endroit quitté : la ligne droite vers la suite du trajet
        // pourrait couper l'angle d'un bâtiment.
        self.idx = self.idx.min(self.path.len());
        self.path.insert(self.idx, self.at);
        self.at = pos;
        self.side = 0.0;
        self.state = State::Walk;
    }
}

/// Les entités qui dessinent un piéton.
#[derive(Component)]
struct PedVisual {
    model: Entity,
    shadow: Entity,
    umbrella: Option<Entity>,
}

#[derive(Component)]
struct PedContactShadow;

#[derive(Component)]
struct PedUmbrella;

/// Une place tenue par quelqu'un : employé, voyageur assis, client dans une file.
pub(crate) struct Post {
    pub at: Vec2,
    /// Direction du regard.
    pub face: Vec2,
    pub act: Act,
    pub look: Look,
}

/// Les postes de la ville. Leurs occupants sont des piétons comme les autres : ils fuient, ils se
/// font arrêter dans leur élan par une arme ; la place reste vide jusqu'à ce que le joueur
/// regarde ailleurs.
#[derive(Resource)]
pub(crate) struct Posts(pub Vec<Post>);

#[derive(Resource)]
struct CrowdAssets {
    shadow_mesh: Handle<Mesh>,
    shadow_material: Handle<StandardMaterial>,
    umbrella_mesh: Handle<Mesh>,
    umbrella_shaft: Handle<Mesh>,
    umbrella_materials: [Handle<StandardMaterial>; 4],
    umbrella_shaft_material: Handle<StandardMaterial>,
}

#[derive(Resource)]
struct SpawnTimer(Timer);

pub struct NpcPlugin;

impl Plugin for NpcPlugin {
    fn build(&self, app: &mut App) {
        extras::plugin(app);
        pigeons::plugin(app);
        dogs::plugin(app);
        snatch::plugin(app);
        chat::plugin(app);
        beat::plugin(app);
        scuffle::plugin(app);
        breakdown::plugin(app);
        busker::plugin(app);
        app.insert_resource(SpawnTimer(Timer::from_seconds(
            SPAWN_TICK,
            TimerMode::Repeating,
        )))
        .init_resource::<Alerts>()
        .init_resource::<PostHolders>()
        .init_resource::<haunts::Hosts>()
        .add_systems(OnEnter(AppState::MainMenu), clear_peds)
        .add_systems(OnEnter(AppState::Playing), build_sidewalks)
        .add_systems(
            Update,
            (
                spawn_carjack_drivers,
                fill_posts,
                haunts::fill_haunts,
                manage_peds,
                react_to_vehicles,
                ped_damage,
                (hear_gunshots, see_violence, see_the_police, feel_alerts).chain(),
                fear_the_gun,
                (witness::find_witnesses, witness::make_calls).chain(),
                (film::film_crimes, film::film_the_star),
                move_peds,
                animate_peds,
            )
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            rob_ped
                .in_set(GameSet::Input)
                .after(InteractSet)
                .before(crate::player::BoardSet)
                .run_if(in_state(AppState::Playing).and_then(in_state(PlayerMode::OnFoot))),
        );
    }
}

fn v2(p: [f32; 2]) -> Vec2 {
    Vec2::from(p)
}

/// Retour au menu : la foule de la partie précédente s'en va.
fn clear_peds(
    mut commands: Commands,
    peds: Query<Entity, With<Ped>>,
    mut alerts: ResMut<Alerts>,
    mut posts: ResMut<PostHolders>,
    mut hosts: ResMut<haunts::Hosts>,
    mut callers: ResMut<crate::police::report::Callers>,
) {
    callers.0.clear();
    alerts.clear();
    posts.0.clear();
    hosts.forget();
    for ped in &peds {
        commands.entity(ped).despawn();
    }
}

/// Le réseau des trottoirs, sans ECS. Un trottoir trop près d'un mur est rapproché de la
/// chaussée, puis abandonné s'il n'y a vraiment pas de place.
pub(crate) fn sidewalk_map(graph: &Graph, map: &MapFile) -> WalkMap {
    let walls = WallGrid::new(
        map.buildings
            .iter()
            .flat_map(|b| std::iter::once(&b.outer).chain(b.holes.iter()))
            .flat_map(|ring| {
                (0..ring.len()).map(move |i| (v2(ring[i]), v2(ring[(i + 1) % ring.len()])))
            })
            .chain(crate::airfield::walls()),
        20.0,
    );
    // Place libre au bord d'un chemin, mesurée jusqu'à 1,1 m.
    let strip = |points: Vec<Vec2>, margin: f32| {
        let clear = path_clearance(&walls, &points, 1.5, 1.1);
        (clear >= margin).then(|| Strip {
            points,
            room: (clear - PED_RADIUS).max(0.0),
        })
    };
    let mut strips: Vec<Strip> = Vec::new();
    for e in graph.edges.iter().filter(|e| walkable_class(&e.class)) {
        let pts: Vec<Vec2> = e.points.iter().copied().map(v2).collect();
        if pts.len() < 2 {
            continue;
        }
        let half = e.width / 2.0;
        let offsets = [sidewalk_offset(e.width), half + 0.3, half - 0.6, half - 1.4];
        for side in [1.0_f32, -1.0] {
            strips.extend(
                offsets
                    .iter()
                    .find_map(|o| strip(offset_polyline(&pts, side * o), WALL_MARGIN)),
            );
        }
    }
    for f in &map.footways {
        let pts: Vec<Vec2> = f.iter().copied().map(v2).collect();
        if pts.len() >= 2 {
            strips.extend(strip(pts, 0.25));
        }
    }
    for lane in crate::airfield::strips() {
        strips.extend(strip(lane, 0.25));
    }
    let signals = map
        .crossings
        .iter()
        .filter(|c| map.traffic_signals.iter().any(|s| s.node == c.node))
        .filter_map(|c| crossing(graph, v2(c.pos), c.node))
        .collect();
    let roads = graph
        .edges
        .iter()
        .map(|e| (e.points.iter().copied().map(v2).collect(), e.width / 2.0))
        .collect();
    WalkMap::new(strips, walls, signals).with_roads(roads)
}

/// Trottoirs le long des routes (des deux côtés) et chemins piétons de la map, puis les
/// ressources de la foule.
fn build_sidewalks(
    mut commands: Commands,
    graph: Res<RoadGraph>,
    map: Res<MapData>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let walks = sidewalk_map(&graph, &map);
    info!("piétons : {} tronçons de trottoir", walks.segs.len());
    commands.insert_resource(walks);

    let mut plain = |r: f32, g: f32, b: f32| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(r, g, b),
            perceptual_roughness: 0.8,
            ..default()
        })
    };
    let umbrella_materials = [
        plain(0.16, 0.30, 0.52),
        plain(0.58, 0.15, 0.12),
        plain(0.18, 0.42, 0.24),
        plain(0.10, 0.10, 0.11),
    ];
    let umbrella_shaft_material = plain(0.12, 0.12, 0.13);
    commands.insert_resource(CrowdAssets {
        shadow_mesh: meshes.add(Circle::new(0.5).mesh().resolution(20)),
        shadow_material: materials.add(StandardMaterial {
            base_color: Color::srgba(0.01, 0.015, 0.02, 0.34),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        }),
        umbrella_mesh: meshes.add(umbrella_mesh()),
        umbrella_shaft: meshes.add(Cylinder::new(0.012, 0.86)),
        umbrella_materials,
        umbrella_shaft_material,
    });
}

/// Toile de parapluie : huit pans tendus, bord festonné, vus des deux côtés.
fn umbrella_mesh() -> Mesh {
    const RIBS: usize = 8;
    const ROWS: usize = 4;
    let mut d = crate::map::MeshData::default();
    let point = |r: usize, k: usize| -> Vec3 {
        let t = r as f32 / ROWS as f32;
        // Entre deux baleines, la toile rentre un peu.
        let sag = if k % 2 == 1 { 1.0 - 0.10 * t } else { 1.0 };
        let a = std::f32::consts::TAU * k as f32 / (2 * RIBS) as f32;
        let radius = 0.56 * (t * 1.35).sin() / 1.35_f32.sin() * sag;
        Vec3::new(a.cos() * radius, 0.24 * (1.0 - t * t), a.sin() * radius)
    };
    for r in 0..ROWS {
        for k in 0..2 * RIBS {
            let (a, b) = (point(r, k), point(r, k + 1));
            let (c, e) = (point(r + 1, k + 1), point(r + 1, k));
            for [p, q, s] in [[a, b, c], [a, c, e]] {
                let n = (s - p).cross(q - p).normalize_or_zero();
                if n == Vec3::ZERO {
                    continue; // au sommet, un triangle sur deux est plat
                }
                d.push_triangle([p.into(), s.into(), q.into()], n.into());
                d.push_triangle([p.into(), q.into(), s.into()], (-n).into());
            }
        }
    }
    crate::map::to_mesh(d)
}

// --- Apparition -----------------------------------------------------------------------------

/// Cap du modèle (lacet 0 = vers -Z) pour avancer dans la direction `d` du plan XZ.
fn yaw_of(d: Vec2) -> f32 {
    (-d.x).atan2(-d.y)
}

fn ped_transform(pos: Vec2, y: f32, yaw: f32) -> Transform {
    Transform::from_xyz(pos.x, y, pos.y).with_rotation(Quat::from_rotation_y(yaw))
}

fn range(rng: &mut GameRng, (lo, hi): (f32, f32)) -> f32 {
    lo + (hi - lo) * rng.0.next_f32()
}

fn spawn_ped(
    commands: &mut Commands,
    people: &mut RigFactory,
    crowd: &CrowdAssets,
    (look, seed): (Look, u64),
    name: &'static str,
    ped: Ped,
) -> Entity {
    let pos = ped.at + right_of(ped.yaw) * ped.side;
    let model = people.spawn(
        commands,
        look,
        (seed as f32 * 0.618).fract(),
        Transform::from_rotation(MODEL_FACING),
    );
    let shadow = commands
        .spawn((
            PedContactShadow,
            Mesh3d(crowd.shadow_mesh.clone()),
            MeshMaterial3d(crowd.shadow_material.clone()),
            Transform::from_xyz(0.0, 0.03, 0.0)
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
                .with_scale(Vec3::new(0.72, 0.5, 1.0)),
            Visibility::Hidden,
        ))
        .id();
    commands
        .spawn((
            Name::new(name),
            Health::full(PED_HP),
            ped_transform(pos, 0.0, ped.yaw),
            Visibility::Inherited,
            ped,
            PedVisual {
                model,
                shadow,
                umbrella: None,
            },
        ))
        .add_children(&[model, shadow])
        .id()
}

/// Parapluie ouvert, tenu dans la main droite (`hand` : doigts vers le haut).
fn spawn_umbrella(
    commands: &mut Commands,
    hand: Entity,
    variant: usize,
    crowd: &CrowdAssets,
) -> Entity {
    commands
        .spawn((
            PedUmbrella,
            Transform::from_rotation(Quat::from_rotation_z(std::f32::consts::PI)),
            Visibility::Inherited,
            ChildOf(hand),
            children![
                (
                    Mesh3d(crowd.umbrella_mesh.clone()),
                    MeshMaterial3d(
                        crowd.umbrella_materials[variant % crowd.umbrella_materials.len()].clone()
                    ),
                    Transform::from_xyz(0.0, 0.58, 0.0),
                ),
                (
                    Mesh3d(crowd.umbrella_shaft.clone()),
                    MeshMaterial3d(crowd.umbrella_shaft_material.clone()),
                    Transform::from_xyz(0.0, 0.36, 0.0),
                ),
            ],
        ))
        .id()
}

/// Le conducteur sorti de sa voiture lève les mains, puis s'enfuit par le trottoir.
fn spawn_carjack_drivers(
    mut commands: Commands,
    mut requests: MessageReader<CarJackRequest>,
    // En panne, son conducteur est déjà dehors (`breakdown`).
    cars: Query<&Transform, Without<crate::traffic::Stalled>>,
    walks: Option<Res<WalkMap>>,
    mut people: RigFactory,
    crowd: Option<Res<CrowdAssets>>,
    mut rng: ResMut<GameRng>,
) {
    let (Some(walks), Some(crowd)) = (walks, crowd) else {
        return;
    };
    for request in requests.read() {
        let Ok(car) = cars.get(request.vehicle) else {
            continue;
        };
        let attacker = request.attacker.xz();
        // Côté conducteur, sinon de l'autre côté si un mur le bloque.
        let left = car.left().xz();
        let center = car.translation.xz();
        let at = [left, -left]
            .map(|d| center + d * (CAR_HALF_WID + 0.75))
            .into_iter()
            .find(|p| walks.clear(center, *p))
            .unwrap_or(center + left * (CAR_HALF_WID + 0.3));
        let mut ped = Ped::new(
            State::Surrender {
                from: attacker,
                left: 1.1,
            },
            at,
            yaw_of((attacker - at).normalize_or(Vec2::NEG_Y)),
        );
        if let Some((seg, path)) = walks.join(at, Danger::at(attacker)) {
            (ped.seg, ped.path, ped.idx) = (seg, path, 1);
        }
        let look = rng.0.below(LOOKS) as u64;
        spawn_ped(
            &mut commands,
            &mut people,
            &crowd,
            (Look::civilian(look), look),
            "Conducteur éjecté",
            ped,
        );
    }
}

/// Le passage à feux posé en `at` sur une des rues qui arrivent au nœud `node`.
fn crossing(graph: &Graph, at: Vec2, node: u32) -> Option<rules::Crossing> {
    let (edge, a, b, _) = graph
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.a == node || e.b == node)
        .flat_map(|(i, e)| {
            e.points.windows(2).map(move |w| {
                let (a, b) = (v2(w[0]), v2(w[1]));
                let d = crate::traffic::rules::closest(a, b, at).distance(at);
                (i, a, b, d)
            })
        })
        .min_by(|x, y| x.3.total_cmp(&y.3))?;
    Some(rules::Crossing {
        at,
        dir: (b - a).normalize_or(Vec2::X),
        half: graph.edges[edge].width / 2.0,
        node,
        group: crate::traffic::rules::arm_group(graph, node, edge),
    })
}

// --- Règles d'apparition, pures (partagées avec la simulation du lot 2, `traffic::sim`) ----

/// Centre de l'anneau d'apparition des piétons.
pub(crate) fn ped_center(me: Vec2, vel: Vec2) -> Vec2 {
    spawn_center(me, vel, LEAD_SECS, LEAD_MAX)
}

/// Nombre de piétons visé : selon la longueur de trottoir à moins de `SPAWN_MAX` du joueur.
pub(crate) fn ped_goal(walks: &WalkMap, me: Vec2) -> usize {
    ped_target(Pieces::in_ring(walks.lines(), me, 0.0, SPAWN_MAX).total())
}

/// Trottoirs de l'anneau d'apparition, pour un tirage au mètre.
pub(crate) fn ped_pieces(walks: &WalkMap, center: Vec2) -> Pieces {
    Pieces::in_ring(walks.lines(), center, SPAWN_MIN, SPAWN_MAX)
}

/// Un groupe peut-il apparaître en `pos` : pas trop près du joueur, hors de vue, pas dans une
/// foule (`people` : les passants déjà là).
pub(crate) fn ped_spawn_ok(
    view: &View,
    walks: &WalkMap,
    me: Vec2,
    people: &[Vec2],
    pos: Vec2,
) -> bool {
    pos.distance(me) >= SPAWN_NEAR && !view.sees_ped(walks.walls(), pos) && crowd_ok(people, pos)
}

/// Un passant en `pos` s'en va-t-il : loin du centre, et hors de vue (`unseen`) ?
pub(crate) fn ped_leaves(center: Vec2, pos: Vec2, unseen: bool) -> bool {
    pos.distance(center) > DESPAWN_DIST && unseen
}

/// Un passant hors de vue, au milieu d'un attroupement (hors aérogare), entre dans un immeuble
/// (`people` : tout le monde). Un seul à la fois : l'attroupement se défait peu à peu.
pub(crate) fn ped_thins_out(me: Vec2, pos: Vec2, unseen: bool, people: &[Vec2]) -> bool {
    unseen
        && pos.distance(me) > SPAWN_MIN
        && !crate::airfield::under_roof(pos)
        && crowded(pos, people)
}

/// Où en est la foule : vitesse du joueur, nombre visé.
#[derive(Default)]
struct Crowd {
    motion: Motion,
    target: usize,
}

/// Fait apparaître des piétons hors de vue et retire ceux qui s'éloignent.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn manage_peds(
    mut commands: Commands,
    time: Res<Time>,
    mut timer: ResMut<SpawnTimer>,
    walks: Option<Res<WalkMap>>,
    mut people: RigFactory,
    crowd: Option<Res<CrowdAssets>>,
    weather: Res<Weather>,
    (mut rng, alerts, snatch): (ResMut<GameRng>, Res<Alerts>, Res<snatch::Snatch>),
    town: InTown,
    cam: Query<&Transform, crate::core::MainCamera>,
    mut peds: Query<(
        Entity,
        &Transform,
        &Ped,
        &mut PedVisual,
        Has<Settled>,
        (Has<witness::Caller>, Has<scuffle::OnStage>),
    )>,
    models: Query<&Humanoid>,
    mut shadows: Query<&mut Visibility, With<PedContactShadow>>,
    mut state: Local<Crowd>,
) {
    let (Some(walks), Some(crowd), Some(me)) = (walks, crowd, town.pos()) else {
        return;
    };
    let tick = timer.0.tick(time.delta()).just_finished();
    if tick {
        state.motion.update(me, SPAWN_TICK);
        // D'avion, un passant ne fait que quelques pixels : la foule attend le retour au sol.
        let aloft = cam.iter().any(|c| c.translation.y > CROWD_CEILING);
        state.target = if aloft { 0 } else { ped_goal(&walks, me) };
    }
    let center = ped_center(me, state.motion.vel);
    let view = crate::traffic::camera_view(&cam, me, town.indoors());
    // Les gens installés (`haunts`) ne comptent pas comme passants, mais le total reste borné.
    let settled = peds.iter().filter(|p| p.4).count();
    let target = state.target.min(PEDS_MAX - settled.min(PEDS_MAX));
    let alive_now = peds.iter().filter(|p| p.2.alive() && !p.4).count();
    let mut excess = alive_now.saturating_sub(target + EXCESS_SLACK);
    let everyone: Vec<Vec2> = peds
        .iter()
        .filter(|p| !p.4)
        .map(|p| p.1.translation.xz())
        .collect();
    let mut thinned = false;
    let mut alive = 0;
    let mut spots: Vec<Vec2> = Vec::new();
    for (e, tf, ped, mut visual, settled, (caller, actor)) in &mut peds {
        let pos = tf.translation.xz();
        let distance = pos.distance(me);
        let unseen = !view.sees_ped(walks.walls(), pos);
        let gone = match ped.state {
            State::Down { left } if left <= 0.0 => unseen || left < -BODY_MAX_SECS,
            _ => false,
        };
        let far = ped_leaves(center, pos, unseen);
        let extra = excess > 0 && unseen && distance > SPAWN_MIN && ped.calm() && !ped.posted();
        let thin = tick
            && !thinned
            && ped.calm()
            && !ped.posted()
            && ped_thins_out(me, pos, unseen, &everyone);
        // Un témoin va au bout de son appel, même si le joueur est déjà loin ; un voleur et sa
        // victime, ou deux bagarreurs, au bout de leur scène.
        if (far || gone || extra || thin) && !caller && !actor && !snatch.casts(e) {
            excess = excess.saturating_sub(usize::from(extra && !far && !gone));
            thinned |= thin && !far && !gone && !extra;
            commands.entity(e).despawn();
            continue;
        }
        if !settled {
            spots.push(pos);
            alive += usize::from(ped.alive());
        }
        if let Ok(mut shadow) = shadows.get_mut(visual.shadow) {
            shadow.set_if_neq(if distance > CONTACT_SHADOW_DISTANCE {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
        let open = weather.rain > 0.15
            && ped.umbrella
            && matches!(ped.state, State::Walk)
            && !crate::airfield::under_roof(pos);
        match (open, visual.umbrella) {
            (true, None) => {
                if let Ok(model) = models.get(visual.model) {
                    let variant = e.index_u32() as usize;
                    visual.umbrella =
                        Some(spawn_umbrella(&mut commands, model.hand(), variant, &crowd));
                }
            }
            (false, Some(u)) => {
                commands.entity(u).despawn();
                visual.umbrella = None;
            }
            _ => {}
        }
    }
    if !tick || alive + 2 > target {
        return;
    }
    let pieces = ped_pieces(&walks, center);
    for _ in 0..SPAWN_TRIES {
        let Some((seg, along)) = pieces.pick(rng.0.next_f32()) else {
            return;
        };
        let Some((pos, _)) = point_along(&walks.segs[seg], along) else {
            continue;
        };
        // Personne n'arrive tranquillement au milieu d'une fusillade.
        if !ped_spawn_ok(&view, &walks, me, &spots, pos) || alerts.around(pos, 8.0).is_some() {
            continue;
        }
        spawn_group(
            &mut commands,
            &mut people,
            &crowd,
            &walks,
            seg,
            pos,
            &mut rng,
        );
        return;
    }
}

/// Qui tient chaque poste. Vidé avec la foule : la partie suivante les regarnit tous.
#[derive(Resource, Default)]
struct PostHolders(Vec<Option<Entity>>);

/// Remplit les postes proches du joueur. Une place quittée n'est reprise que hors de sa vue.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn fill_posts(
    mut commands: Commands,
    timer: Res<SpawnTimer>,
    posts: Option<Res<Posts>>,
    mut people: RigFactory,
    crowd: Option<Res<CrowdAssets>>,
    town: InTown,
    walks: Option<Res<WalkMap>>,
    cam: Query<&Transform, crate::core::MainCamera>,
    peds: Query<(), With<Ped>>,
    mut taken: ResMut<PostHolders>,
) {
    let (Some(posts), Some(crowd), Some(me), Some(walks)) = (posts, crowd, town.pos(), walks)
    else {
        return;
    };
    if !timer.0.just_finished() || town.indoors() {
        return;
    }
    let view = crate::traffic::camera_view(&cam, me, false);
    taken.0.resize(posts.0.len(), None);
    for (i, (post, holder)) in posts.0.iter().zip(taken.0.iter_mut()).enumerate() {
        if post.at.distance(me) > POST_DIST || holder.is_some_and(|e| peds.contains(e)) {
            continue;
        }
        if holder.is_some() && view.sees_ped(walks.walls(), post.at) {
            continue;
        }
        let idle = State::Idle {
            left: f32::INFINITY,
            act: post.act,
            face: None,
        };
        let ped = Ped::new(idle, post.at, yaw_of(post.face));
        let look = (post.look, i as u64);
        *holder = Some(spawn_ped(
            &mut commands,
            &mut people,
            &crowd,
            look,
            "Personne à son poste",
            ped,
        ));
    }
}

/// Une à deux personnes sur le tronçon `seg`, près de `pos`.
fn spawn_group(
    commands: &mut Commands,
    people: &mut RigFactory,
    crowd: &CrowdAssets,
    walks: &WalkMap,
    seg: usize,
    pos: Vec2,
    rng: &mut GameRng,
) {
    let pts = &walks.segs[seg];
    let along: f32 = {
        // Distance de `pos` au début du tronçon.
        let mut total = 0.0;
        let mut best = (f32::INFINITY, 0.0);
        for w in pts.windows(2) {
            let p = crate::traffic::rules::closest(w[0], w[1], pos);
            if p.distance(pos) < best.0 {
                best = (p.distance(pos), total + w[0].distance(p));
            }
            total += w[0].distance(w[1]);
        }
        best.1
    };
    let forward = rng.0.chance(0.5);
    let path = path_from(pts, along, forward);
    let Some((&start, &second)) = path.first().zip(path.get(1)) else {
        return;
    };
    let dir = (second - start).normalize_or(Vec2::NEG_Y);
    let room = walks.room[seg].min(PAIR_SIDE);
    let kind = rng.0.next_f32();
    let mut add = |rng: &mut GameRng, mut ped: Ped| {
        ped.path.clone_from(&path);
        ped.idx = 1;
        ped.seg = seg;
        ped.umbrella = rng.0.chance(UMBRELLA_SHARE);
        let look = rng.0.below(LOOKS) as u64;
        let look = (Look::civilian(look), look);
        spawn_ped(commands, people, crowd, look, "Pedestrian", ped);
    };
    if kind < CHAT_SHARE && !walks.on_road(start) {
        // Face à face, un pas d'écart, dans l'axe du trottoir.
        let left = range(rng, CHAT_RANGE);
        for s in [-1.0_f32, 1.0] {
            let at = start + dir * 0.48 * s;
            let face = start - dir * 0.48 * s;
            let mut ped = Ped::new(
                State::Idle {
                    left: left + s,
                    act: Act::Talk,
                    face: Some(face),
                },
                at,
                yaw_of((face - at).normalize_or(dir)),
            );
            ped.speed = range(rng, WALK_RANGE);
            add(rng, ped);
        }
    } else if kind < CHAT_SHARE + PAIR_SHARE && room > 0.2 {
        let speed = range(rng, WALK_RANGE) * 0.92;
        for s in [-1.0_f32, 1.0] {
            let mut ped = Ped::new(State::Walk, start, yaw_of(dir));
            (ped.speed, ped.lane, ped.side) = (speed, s * room, s * room);
            add(rng, ped);
        }
    } else {
        let mut ped = Ped::new(State::Walk, start, yaw_of(dir));
        ped.speed = range(rng, WALK_RANGE);
        ped.lane = (rng.0.next_f32() * 2.0 - 1.0) * room * 0.6;
        ped.side = ped.lane;
        if rng.0.chance(PHONE_SHARE) {
            ped.habit = Act::Phone;
        }
        add(rng, ped);
    }
}

// --- Ce qui fait peur -----------------------------------------------------------------------

/// Véhicules en mouvement : position, avant, vitesse vectorielle, et conduit par le joueur.
/// Seulement des voitures : le joueur à pied a aussi une vitesse, mais il ne renverse personne.
type Movers<'w, 's> = Query<
    'w,
    's,
    (&'static Transform, &'static LinearVelocity, Has<DrivenBy>),
    Or<(With<Vehicle>, With<Police>)>,
>;

/// Un piéton s'écarte du véhicule qui va lui passer dessus, et il est renversé s'il se fait
/// toucher (crime si c'est le joueur qui conduit). La circulation normale le laisse indifférent.
fn react_to_vehicles(
    mut peds: Query<(&Transform, &mut Ped, &mut Health, Has<OnBeat>)>,
    cars: Movers,
    walks: Option<Res<WalkMap>>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    let movers: Vec<(Vec2, Vec2, Vec2, bool)> = cars
        .iter()
        .filter_map(|(tf, vel, driven)| {
            let v = vel.0.xz();
            (v.length() > HIT_MIN_SPEED).then(|| {
                (
                    tf.translation.xz(),
                    tf.forward().xz().normalize_or(v.normalize_or(Vec2::X)),
                    v,
                    driven,
                )
            })
        })
        .collect();
    if movers.is_empty() {
        return;
    }
    for (tf, mut ped, mut health, officer) in &mut peds {
        if !ped.alive() {
            continue;
        }
        let pos = tf.translation.xz();
        for &(car, fwd, vel, driven) in &movers {
            if struck(car, fwd, CAR_HALF_LEN, CAR_HALF_WID, pos, PED_RADIUS) {
                let speed = vel.length();
                health.hp = after_hit(health.hp, impact_damage(speed));
                let launch = launch_velocity(vel);
                // Renversé vers l'avant s'il tournait le dos à la voiture.
                let facing = Vec2::new(-ped.yaw.sin(), -ped.yaw.cos());
                ped.face_down = facing.dot(launch) > 0.0;
                ped.state = State::Flying {
                    vel: launch,
                    up: LAUNCH_UP * (speed / 12.0).min(1.0),
                    t: 0.0,
                };
                if driven {
                    crimes.write(CrimeCommitted {
                        kind: if officer {
                            CrimeKind::OfficerHit
                        } else {
                            CrimeKind::RunOver
                        },
                        pos: tf.translation,
                        alarm: false,
                    });
                }
                break;
            }
            if matches!(ped.state, State::Dodge { .. })
                || !in_danger(car, vel, pos, DANGER_MIN_SPEED)
            {
                continue;
            }
            // Du côté libre le plus proche ; coincé entre un mur et la voiture, il se fige.
            let away = flee_dir(car, vel, pos);
            let open = |d: Vec2| {
                walks
                    .as_ref()
                    .is_none_or(|w| w.open_distance(pos, d, DODGE_ROOM) >= DODGE_ROOM)
            };
            if let Some(dir) = [away, -away].into_iter().find(|d| open(*d)) {
                let fear = match ped.state {
                    State::Flee { from, .. } => Some(from),
                    _ => None,
                };
                if ped.calm() || fear.is_some() {
                    ped.at = pos;
                    ped.side = 0.0;
                }
                ped.state = State::Dodge {
                    dir,
                    left: DODGE_SECS,
                    driver: driven.then_some(car),
                    fear,
                };
                break;
            }
        }
    }
}

/// Coups reçus (P41) : un piéton blessé s'enfuit, à 0 PV il tombe, poussé par le coup.
fn ped_damage(
    mut hits: MessageReader<Damage>,
    mut peds: Query<(
        &mut Transform,
        &mut Ped,
        &PedVisual,
        &mut Health,
        Has<OnBeat>,
    )>,
    mut models: Query<&mut Humanoid>,
    walks: Option<Res<WalkMap>>,
    mut crimes: MessageWriter<CrimeCommitted>,
    mut rng: ResMut<GameRng>,
) {
    for hit in hits.read() {
        let Ok((mut tf, mut ped, visual, mut health, officer)) = peds.get_mut(hit.target) else {
            continue;
        };
        if !ped.alive() {
            continue;
        }
        let pos = tf.translation.xz();
        let push = hit.dir.normalize_or(Vec2::NEG_Y);
        if let Ok(mut model) = models.get_mut(visual.model) {
            model.hit(push);
        }
        health.hp = after_hit(health.hp, hit.amount);
        if health.hp <= 0.0 {
            let room = walks
                .as_ref()
                .map_or(KNOCK_BACK, |w| w.open_distance(pos, push, KNOCK_BACK));
            tf.translation.x += push.x * room;
            tf.translation.z += push.y * room;
            let facing = Vec2::new(-ped.yaw.sin(), -ped.yaw.cos());
            ped.face_down = facing.dot(push) > 0.0;
            ped.state = State::Down { left: BODY_SECS };
            crimes.write(CrimeCommitted {
                kind: if officer {
                    CrimeKind::OfficerDown
                } else {
                    CrimeKind::Murder
                },
                pos: tf.translation,
                alarm: false,
            });
        } else if officer {
            // Il ne fuit pas : l'étoile qui tombe le fait passer à la poursuite.
            crimes.write(CrimeCommitted {
                kind: CrimeKind::OfficerHit,
                pos: tf.translation,
                alarm: false,
            });
        } else {
            let left = flee_duration(&mut rng);
            ped.flee(pos, Danger::at(pos - push * 2.0), left);
        }
    }
}

/// Un coup de feu (le joueur, la police, une explosion) alerte la rue. Tiré dans une boutique, il
/// s'entend devant sa porte ; au stand de tir, insonorisé, personne n'entend rien.
fn hear_gunshots(
    mut shots: MessageReader<GunShot>,
    inside: Option<Res<Inside>>,
    mut alerts: ResMut<Alerts>,
) {
    if inside.as_ref().is_some_and(|i| i.range()) {
        shots.clear();
        return;
    }
    for shot in shots.read() {
        let pos = inside.as_ref().map_or(shot.pos, |i| i.street(shot.pos));
        alerts.raise(pos.xz(), SHOT_ALERT.0, SHOT_ALERT.1, Vec2::ZERO);
    }
}

/// Quelqu'un frappé, renversé ou tué : ceux qui sont tout près s'éloignent.
fn see_violence(mut crimes: MessageReader<CrimeCommitted>, mut alerts: ResMut<Alerts>) {
    for crime in crimes.read() {
        if matches!(
            crime.kind,
            CrimeKind::RunOver
                | CrimeKind::Assault
                | CrimeKind::Murder
                | CrimeKind::OfficerHit
                | CrimeKind::OfficerDown
        ) {
            alerts.raise(crime.pos.xz(), HURT_ALERT.0, HURT_ALERT.1, Vec2::ZERO);
        }
    }
}

/// La police serre le joueur de près : la foule part, dans le sens opposé aux voitures qui
/// arrivent. Pour une simple arrestation, elle regarde.
fn see_the_police(
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    town: InTown,
    police: Query<&Transform, With<Police>>,
    mut alerts: ResMut<Alerts>,
    mut last: Local<Option<Vec2>>,
) {
    let Some(me) = town.pos() else { return };
    let dt = time.delta_secs();
    let speed = last.map_or(0.0, |l| l.distance(me) / dt.max(1e-3));
    *last = Some(me);
    if wanted.stars == 0 || town.indoors() || speed > CHASE_SPEED {
        return;
    }
    let nearest = police
        .iter()
        .map(|t| t.translation.xz())
        .min_by(|a, b| a.distance(me).total_cmp(&b.distance(me)));
    let Some(cop) = nearest.filter(|c| c.distance(me) < CHASE_NEAR) else {
        return;
    };
    let (radius, secs) = if wanted.stars >= CHASE_STARS {
        CHASE_ALERT
    } else {
        ARREST_ALERT
    };
    alerts.raise(me, radius, secs, (me - cop).normalize_or_zero());
}

/// Ce que chacun fait d'une alerte : fuir s'il est dedans ; un peu plus loin, regarder ou
/// s'écarter ; ne jamais marcher vers le danger.
fn feel_alerts(
    time: Res<Time>,
    mut alerts: ResMut<Alerts>,
    walks: Option<Res<WalkMap>>,
    mut peds: Query<(&Transform, &mut Ped), Without<OnBeat>>,
    mut rng: ResMut<GameRng>,
) {
    let dt = time.delta_secs();
    alerts.tick(dt);
    for (tf, mut ped) in &mut peds {
        let pos = tf.translation.xz();
        if let State::Flee { from, left } = ped.state {
            if let Some(alert) = alerts.around(pos, SAFE_MARGIN) {
                let left = left.max(rules::FLEE_DURATION_MIN * 0.5);
                if alert.danger == from {
                    ped.state = State::Flee { from, left };
                } else {
                    ped.flee(pos, alert.danger, left); // le danger s'est déplacé
                }
            }
            continue;
        }
        if !ped.calm() {
            continue;
        }
        if let Some(alert) = alerts.around(pos, 0.0) {
            if pos.distance(alert.danger.at) < CLOSE || rng.0.chance(REACT_RATE * dt) {
                let left = flee_duration(&mut rng);
                ped.flee(pos, alert.danger, left);
            }
            continue;
        }
        let Some(alert) = alerts.around(pos, ONLOOK) else {
            continue;
        };
        if ped.posted() {
            continue;
        }
        let walking = ped.state == State::Walk;
        if ped.noticed != alert.id {
            ped.noticed = alert.id;
            let at = alert.danger.at;
            let sees = walks.as_ref().is_none_or(|w| w.clear(pos, at));
            if walking
                && sees
                && rng.0.chance(ONLOOK_SHARE)
                && walks.as_ref().is_none_or(|w| !w.on_road(pos))
            {
                ped.state = State::Idle {
                    left: range(&mut rng, ONLOOK_RANGE),
                    act: if rng.0.chance(0.5) {
                        Act::Film
                    } else {
                        Act::Free
                    },
                    face: Some(at),
                };
                continue;
            }
        }
        if walking && ped.heads_into(pos, alert.danger) {
            ped.head_away(pos, alert.danger);
        }
    }
}

/// Un piéton (`feet`, ses pieds) est-il au même étage que le joueur (`me`, son milieu) ? À
/// l'aérogare, on ne tient pas en joue les gens du rez-de-chaussée à travers le plancher.
fn same_floor(feet: Vec3, me: Vec3) -> bool {
    (feet.y - (me.y - crate::player::HEIGHT / 2.0)).abs() < 1.2
}

/// Le joueur pointe une arme sur un passant proche : mains en l'air.
fn fear_the_gun(
    action: Res<PlayerAction>,
    mode: Res<bevy::prelude::State<PlayerMode>>,
    cam: Res<OrbitCamera>,
    walks: Option<Res<WalkMap>>,
    player: Single<&Transform, With<Player>>,
    snatch: Option<Res<snatch::Snatch>>,
    mut peds: Query<
        (
            Entity,
            &Transform,
            &mut Ped,
            Has<witness::Caller>,
            Has<chat::Brawler>,
        ),
        Without<OnBeat>, // un agent ne lève pas les mains : `beat::stop_the_armed`
    >,
) {
    let Some(walks) = walks else { return };
    let thief = snatch.and_then(|s| s.thief());
    if !action.aiming || *mode.get() != PlayerMode::OnFoot {
        return;
    }
    let from = player.translation.xz();
    let aim = Vec2::new(-cam.yaw.sin(), -cam.yaw.cos());
    for (e, tf, mut ped, caller, brawler) in &mut peds {
        let pos = tf.translation.xz();
        // Un témoin qui s'enfuit pour appeler, un voleur en fuite ou quelqu'un qui vient se battre
        // s'arrêtent aussi.
        let running = matches!(ped.state, State::Flee { .. });
        let holdable = ped.calm()
            || running && (caller || brawler || thief == Some(e))
            || matches!(ped.state, State::Surrender { .. });
        if !holdable
            || !aimed_at(from, aim, pos, GUN_RANGE, GUN_ANGLE)
            || !same_floor(tf.translation, player.translation)
            || !walks.clear(from, pos)
        {
            continue;
        }
        ped.state = State::Surrender {
            from,
            left: SURRENDER_SECS,
        };
    }
}

/// Tenu en joue de près, un passant vide ses poches (E), une seule fois ; puis il s'enfuit.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn rob_ped(
    mut keys: ResMut<ButtonInput<Action>>,
    action: Res<PlayerAction>,
    cam: Res<OrbitCamera>,
    player: Single<&Transform, With<Player>>,
    mut peds: Query<(&Transform, &mut Ped)>,
    mut money: ResMut<Money>,
    mut rng: ResMut<GameRng>,
    mut crimes: MessageWriter<CrimeCommitted>,
    mut notices: MessageWriter<Notice>,
    mut offers: ResMut<Offers>,
    mut prompt: ResMut<Prompt>,
) {
    if !action.aiming {
        return;
    }
    let from = player.translation.xz();
    let aim = Vec2::new(-cam.yaw.sin(), -cam.yaw.cos());
    let held = peds
        .iter_mut()
        .filter(|(_, ped)| matches!(ped.state, State::Surrender { .. }) && !ped.robbed)
        .map(|(tf, ped)| (tf.translation, ped))
        .filter(|(at, _)| {
            aimed_at(from, aim, at.xz(), ROB_RANGE, ROB_ANGLE)
                && same_floor(*at, player.translation)
        })
        .min_by(|a, b| {
            let d = |p: &Vec3| p.xz().distance(from);
            d(&a.0).total_cmp(&d(&b.0))
        });
    let Some((at, mut ped)) = held else { return };
    offers.offer(Action::Interact, PRIORITY_PLACE, "Vider ses poches");
    prompt.invite("E : vider ses poches");
    if !keys.just_pressed(Action::Interact) {
        return;
    }
    keys.clear_just_pressed(Action::Interact);
    ped.robbed = true;
    let loot = rules::pocket_money(rng.0.next_f32());
    money.0 += loot;
    notices.write(Notice(format!("+{loot} €")));
    crimes.write(CrimeCommitted {
        kind: CrimeKind::Assault,
        pos: at,
        alarm: false,
    });
}

fn flee_duration(rng: &mut GameRng) -> f32 {
    rules::flee_duration(rng.0.next_f32())
}

// --- Déplacement ----------------------------------------------------------------------------

/// Direction à la droite d'un personnage de cap `yaw` (plan XZ).
fn right_of(yaw: f32) -> Vec2 {
    Vec2::new(yaw.cos(), -yaw.sin())
}

/// Prend la suite du trajet : tronçon voisin, sinon demi-tour.
///
/// `threat` : ce qu'on fuit (`fleeing`) ou ce qu'on évite en marchant.
fn continue_path(
    ped: &mut Ped,
    walks: &WalkMap,
    threat: Option<Danger>,
    fleeing: bool,
    people: &[Vec2],
    rng: &mut GameRng,
) {
    let from = (ped.seg != usize::MAX).then_some(ped.seg);
    if let Some((seg, path)) = walks.next(ped.at, from, threat, people, &mut rng.0) {
        (ped.seg, ped.path, ped.idx) = (seg, path, 1);
    } else if let Some(danger) = threat {
        // Cul-de-sac, ou tous les chemins ramènent au danger : on attend là, et on repartira par
        // le trottoir le plus proche.
        if let Some((seg, path)) = walks.join(ped.at, danger) {
            (ped.seg, ped.path, ped.idx) = (seg, path, 1);
            // Il était installé là, loin d'un bout de trottoir : il se lève et court, dans le
            // sens qui éloigne du danger.
            if fleeing && from.is_none() {
                return;
            }
        }
        ped.state = if fleeing {
            State::Cower { left: COWER_SECS }
        } else {
            State::Idle {
                left: range(rng, ONLOOK_RANGE),
                act: Act::Free,
                face: Some(danger.at),
            }
        };
    } else if ped.path.len() >= 2 {
        ped.path = turn_back(&ped.path, ped.path.len() - 1, ped.at);
        ped.idx = 1;
    } else if let Some((seg, path)) = walks.join(ped.at, Danger::at(ped.at)) {
        (ped.seg, ped.path, ped.idx) = (seg, path, 1);
    } else {
        // Enfermé : il reste sur place.
        ped.state = State::Idle {
            left: 20.0,
            act: Act::Free,
            face: None,
        };
    }
}

/// Avance de `dist` mètres sur le trajet. Renvoie la direction suivie (nulle : fin du trajet).
fn follow_path(ped: &mut Ped, dist: f32) -> Vec2 {
    let mut left = dist;
    let mut dir = Vec2::ZERO;
    while let Some(&target) = ped.path.get(ped.idx) {
        let to = target - ped.at;
        let d = to.length();
        if d > left {
            dir = to / d;
            ped.at += dir * left;
            break;
        }
        dir = to.normalize_or(dir);
        ped.at = target;
        ped.idx += 1;
        left -= d;
    }
    dir
}

/// Le joueur à pied : au volant, son corps est désactivé et reste là où il est monté.
type OnFoot = (With<Player>, Without<Ped>, Without<RigidBodyDisabled>);

/// Marche, pauses, esquive, fuite, vol plané et chute.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn move_peds(
    time: Res<Time>,
    walks: Option<Res<WalkMap>>,
    lights: Res<TrafficLights>,
    mut rng: ResMut<GameRng>,
    player: Query<&Transform, OnFoot>,
    kerb: Option<Res<crate::map::Kerb>>,
    solids: Option<Res<crate::map::StreetSolids>>,
    (alerts, weather): (Res<Alerts>, Option<Res<crate::world::Weather>>),
    mut peds: Query<(Entity, &mut Transform, &mut Ped, &mut Health)>,
) {
    let rain = weather.map_or(0.0, |w| w.rain);
    let Some(walks) = walks else { return };
    let dt = time.delta_secs();
    let later = TrafficLights {
        time: lights.time + rules::CROSSING_SECS,
    };
    // Positions de tout le monde, pour s'éviter.
    let mut bodies: Vec<(Entity, Vec2)> = peds
        .iter()
        .filter(|(_, _, p, _)| p.alive())
        .map(|(e, tf, ..)| (e, tf.translation.xz()))
        .collect();
    let passers: Vec<Vec2> = bodies.iter().map(|b| b.1).collect();
    if let Ok(me) = player.single() {
        bodies.push((Entity::PLACEHOLDER, me.translation.xz()));
    }
    for (entity, mut tf, mut ped, mut health) in &mut peds {
        let ped = &mut *ped;
        let pos = tf.translation.xz();
        match ped.state {
            State::Walk | State::Flee { .. } => {
                let threat = match ped.state {
                    State::Flee { from, .. } => Some(from),
                    _ => None,
                };
                let Some(&target) = ped.path.get(ped.idx) else {
                    let avoid = threat.or(alerts.around(pos, ONLOOK).map(|a| a.danger));
                    continue_path(ped, &walks, avoid, threat.is_some(), &passers, &mut rng);
                    continue;
                };
                if threat.is_none() {
                    let waiting = walks.signals.iter().any(|c| {
                        rules::about_to_cross(c, pos, target)
                            && rules::must_wait(
                                lights.phase(c.node, c.group),
                                later.phase(c.node, c.group),
                            )
                    });
                    if waiting {
                        continue;
                    }
                    if ped.lane.abs() < 0.3
                        && rng.0.chance(PAUSE_RATE * dt)
                        && quiet_spot(pos, &passers)
                        && !walks.on_road(pos)
                    {
                        ped.state = State::Idle {
                            left: range(&mut rng, PAUSE_RANGE),
                            act: if rng.0.chance(0.6) {
                                Act::Phone
                            } else {
                                Act::Free
                            },
                            face: None,
                        };
                        continue;
                    }
                }
                let speed = if threat.is_some() {
                    // Le plus lent à la marche court aussi moins vite.
                    let pace = (ped.speed - WALK_RANGE.0) / (WALK_RANGE.1 - WALK_RANGE.0);
                    FLEE_SPEED * (0.9 + 0.2 * pace.clamp(0.0, 1.0))
                } else {
                    ped.speed * rules::rain_pace(rain, ped.umbrella)
                };
                let dir = follow_path(ped, speed * dt);
                if dir != Vec2::ZERO {
                    ped.yaw = ease_angle(ped.yaw, yaw_of(dir), TURN_RATE, dt);
                }
                // Pas de côté devant quelqu'un, dans la largeur du trottoir.
                let heading = Vec2::new(-ped.yaw.sin(), -ped.yaw.cos());
                let push: f32 = bodies
                    .iter()
                    .filter(|(e, _)| *e != entity)
                    .map(|(_, at)| sidestep(pos, heading, *at))
                    .find(|s| *s != 0.0)
                    .unwrap_or(0.0);
                let full_room = walks.room.get(ped.seg).copied().unwrap_or(0.0);
                let room = full_room.min(0.6);
                // `sidestep` compte vers `heading.perp()`, qui est la droite du personnage.
                let want = if push == 0.0 { ped.lane } else { push * 0.55 };
                let mut want = want.clamp(-room, room);
                // Poteau, tronc, banc ou chaise devant : on passe à côté, dans toute la largeur
                // du trottoir.
                let right = right_of(ped.yaw);
                let dodge = solids
                    .iter()
                    .flat_map(|s| s.0.near(pos.into(), 2.5))
                    .filter_map(|s| {
                        let c = Vec2::from(s.at);
                        let ahead = (c - pos).dot(heading);
                        // Un banc dans le sens de la marche se longe jusqu'à son bout.
                        let long = s.half_along(heading.into());
                        if !(-long..rules::DODGE_AHEAD + long).contains(&ahead) {
                            return None;
                        }
                        let lateral = (c - ped.at).dot(right);
                        let r = s.half_along(right.into());
                        rules::pass_beside(ped.side, lateral, r, full_room)
                            .map(|w| (ahead.abs(), w))
                    });
                if let Some((_, w)) = dodge.min_by(|a, b| a.0.total_cmp(&b.0)) {
                    want = w;
                }
                ped.side += (want - ped.side) * (1.0 - (-SIDE_RATE * dt).exp());
                let mut at = ped.at + right_of(ped.yaw) * ped.side;
                if !walks.clear_step(pos, at) {
                    ped.side *= 0.5; // trop près d'un mur : on revient au milieu
                    at = ped.at + right_of(ped.yaw) * ped.side;
                }
                *tf = ped_transform(at, 0.0, ped.yaw);
                if let State::Flee { from, left } = ped.state {
                    ped.state = if left > dt {
                        State::Flee {
                            from,
                            left: left - dt,
                        }
                    } else {
                        State::Walk
                    };
                }
            }
            State::Idle { left, act, face } => {
                if let Some(face) = face {
                    let dir = (face - pos).normalize_or(Vec2::NEG_Y);
                    ped.yaw = ease_angle(ped.yaw, yaw_of(dir), TURN_RATE, dt);
                    tf.rotation = Quat::from_rotation_y(ped.yaw);
                }
                // La place se remplit : celui qui était arrêté tout seul repart.
                let crowded = face.is_none() && left.is_finite() && !quiet_spot(pos, &passers);
                ped.state = if left > dt && !crowded {
                    State::Idle {
                        left: left - dt,
                        act,
                        face,
                    }
                } else {
                    State::Walk
                };
            }
            State::Cower { left } => {
                ped.state = if left > dt {
                    State::Cower { left: left - dt }
                } else {
                    State::Walk
                };
            }
            State::Dodge {
                dir,
                left,
                driver,
                fear,
            } => {
                let new = pos + dir * DODGE_SPEED * dt;
                let new = if walks.clear_step(pos, new) { new } else { pos };
                ped.yaw = ease_angle(ped.yaw, yaw_of(dir), TURN_RATE * 1.5, dt);
                *tf = ped_transform(new, 0.0, ped.yaw);
                if left > dt {
                    ped.state = State::Dodge {
                        dir,
                        left: left - dt,
                        driver,
                        fear,
                    };
                } else {
                    ped.resume(new);
                    if let Some(from) = fear {
                        let left = flee_duration(&mut rng);
                        ped.flee(new, from, left);
                    } else if driver.is_some() && rng.0.chance(PROTEST_SHARE) {
                        // « Non mais ça va pas ? »
                        ped.state = State::Idle {
                            left: PROTEST_SECS,
                            act: Act::Talk,
                            face: driver,
                        };
                    }
                }
            }
            State::Surrender { from, left } => {
                let dir = (from - pos).normalize_or(Vec2::NEG_Y);
                ped.yaw = ease_angle(ped.yaw, yaw_of(dir), TURN_RATE, dt);
                tf.rotation = Quat::from_rotation_y(ped.yaw);
                if left > dt {
                    ped.state = State::Surrender {
                        from,
                        left: left - dt,
                    };
                } else {
                    let left = flee_duration(&mut rng);
                    ped.flee(pos, Danger::at(from), left);
                }
            }
            State::Flying { vel, up, t } => {
                let t = t + dt;
                let new = pos + vel * dt;
                // Contre un mur, il retombe à son pied au lieu de le traverser.
                let (new, vel) = if walks.clear_step(pos, new) {
                    (new, vel * (1.0 - (LAUNCH_DRAG * dt).min(1.0)))
                } else {
                    (pos, Vec2::ZERO)
                };
                let y = launch_height(t, up, LAUNCH_GRAVITY);
                *tf = ped_transform(new, y, ped.yaw);
                ped.state = if y <= 0.0 && t > 0.1 {
                    State::Down {
                        left: if health.hp > 0.0 {
                            KNOCKED_SECS
                        } else {
                            BODY_SECS
                        },
                    }
                } else {
                    State::Flying { vel, up, t }
                };
            }
            State::Down { left } => {
                ped.state = State::Down { left: left - dt };
                if left <= dt && health.hp > 0.0 {
                    // Sonné mais vivant : il se relève et s'en va.
                    health.hp = health.hp.max(PED_HP * 0.5);
                    let fell_at = pos;
                    if walks.clear(pos, ped.at) {
                        ped.resume(fell_at);
                    } else if let Some((seg, path)) = walks.join(pos, Danger::at(pos)) {
                        (ped.at, ped.side) = (pos, 0.0);
                        (ped.seg, ped.path, ped.idx) = (seg, path, 1);
                        ped.state = State::Walk;
                    }
                }
            }
        }
        // Sur un trottoir, les pieds sont sur la dalle ; en vol, la hauteur s'y ajoute.
        let ground = kerb
            .as_ref()
            .map_or(0.0, |k| k.height([tf.translation.x, tf.translation.z]));
        tf.translation.y = if matches!(ped.state, State::Flying { .. }) {
            tf.translation.y + ground
        } else {
            ground
        };
    }
}

/// Ce que fait le corps pour chaque état.
fn act_of(ped: &Ped, umbrella: bool) -> Act {
    match ped.state {
        State::Walk if ped.calling => Act::Phone,
        State::Walk if umbrella => Act::Umbrella,
        State::Walk => ped.habit,
        State::Idle { act, .. } => act,
        State::Dodge { .. } | State::Flee { .. } if ped.calling => Act::Phone,
        State::Dodge { .. } | State::Flee { .. } => Act::Free,
        State::Cower { .. } => Act::Cower,
        State::Surrender { .. } => Act::HandsUp,
        State::Flying { .. } | State::Down { .. } => Act::Down {
            face_down: ped.face_down,
        },
    }
}

fn animate_peds(peds: Query<(&Ped, &PedVisual)>, mut models: Query<&mut Humanoid>) {
    for (ped, visual) in &peds {
        if let Ok(mut model) = models.get_mut(visual.model) {
            model.act = act_of(ped, visual.umbrella.is_some());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(a: [f32; 2], b: [f32; 2]) -> Strip {
        Strip {
            points: vec![v2(a), v2(b)],
            room: 0.4,
        }
    }

    const SOME_CAR: Vehicle = Vehicle {
        kind: crate::core::VehicleKind::Sedan,
        value: 1,
    };

    fn visual() -> PedVisual {
        PedVisual {
            model: Entity::PLACEHOLDER,
            shadow: Entity::PLACEHOLDER,
            umbrella: None,
        }
    }

    /// Monde minimal : un piéton en (10, 0) qui marche, une voiture qui roule vers +X.
    fn world(car: [f32; 2], speed: f32, driven: bool) -> (App, Entity) {
        let mut app = App::new();
        app.add_message::<CrimeCommitted>()
            .add_systems(Update, react_to_vehicles);
        let ped = app
            .world_mut()
            .spawn((
                Transform::from_xyz(10.0, 0.0, 0.0),
                Health::full(PED_HP),
                Ped::new(State::Walk, Vec2::new(10.0, 0.0), 0.0),
            ))
            .id();
        // Une voiture tournée vers +X : `forward()` = -Z local, donc lacet de -90°.
        let car = app
            .world_mut()
            .spawn((
                Transform::from_xyz(car[0], 0.0, car[1])
                    .with_rotation(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2)),
                LinearVelocity(Vec3::new(speed, 0.0, 0.0)),
                SOME_CAR,
            ))
            .id();
        if driven {
            app.world_mut().entity_mut(car).insert(DrivenBy(ped));
        }
        (app, ped)
    }

    fn state(app: &App, e: Entity) -> State {
        app.world().get::<Ped>(e).expect("piéton").state
    }

    fn crimes(app: &mut App) -> usize {
        app.world_mut()
            .resource_mut::<Messages<CrimeCommitted>>()
            .drain()
            .filter(|c| c.kind == CrimeKind::RunOver)
            .count()
    }

    /// Un passant mains en l'air donne son argent une fois, et une seule.
    #[test]
    fn a_pedestrian_held_at_gunpoint_is_robbed_once() {
        let mut app = App::new();
        app.add_message::<CrimeCommitted>()
            .add_message::<Notice>()
            .init_resource::<ButtonInput<Action>>()
            .init_resource::<Offers>()
            .init_resource::<Prompt>()
            .init_resource::<Money>()
            .insert_resource(OrbitCamera::default())
            .insert_resource(GameRng(mapgen::rng::XorShift64::new(7)))
            .insert_resource(PlayerAction {
                aiming: true,
                ..default()
            })
            .add_systems(Update, rob_ped);
        app.world_mut().spawn((Player, Transform::default()));
        // La caméra regarde vers -Z : c'est là qu'il se tient.
        let at = Vec3::new(0.0, 0.0, -2.0);
        let hands_up = State::Surrender {
            from: Vec2::ZERO,
            left: 2.0,
        };
        let ped = app
            .world_mut()
            .spawn((
                Transform::from_translation(at),
                Ped::new(State::Walk, at.xz(), 0.0),
            ))
            .id();
        let press = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
            keys.reset_all();
            keys.press(Action::Interact);
            app.update();
            app.world().resource::<Money>().0
        };
        let start = app.world().resource::<Money>().0;
        assert_eq!(press(&mut app), start, "il marche : rien à prendre");
        app.world_mut()
            .entity_mut(ped)
            .get_mut::<Ped>()
            .expect("passant")
            .state = hands_up;
        let loot = press(&mut app);
        assert!(loot > start);
        assert_eq!(press(&mut app), loot, "poches déjà vides");
        let crimes = app.world_mut().resource_mut::<Messages<CrimeCommitted>>();
        assert!(!crimes.is_empty(), "un vol est un délit");
    }

    #[test]
    fn a_car_about_to_hit_makes_the_pedestrian_step_aside() {
        let (mut app, ped) = world([-2.0, 0.4], 12.0, true);
        app.update();
        // La voiture est décalée vers +Z : il s'écarte vers -Z.
        assert!(
            matches!(state(&app, ped), State::Dodge { dir, .. } if dir.y < -0.9),
            "{:?}",
            state(&app, ped)
        );
        assert_eq!(crimes(&mut app), 0);
    }

    /// Le bug d'origine : chaque voiture qui passait faisait courir les passants du trottoir.
    #[test]
    fn passing_traffic_leaves_pedestrians_alone() {
        for x in [-10.0, 0.0, 5.0, 8.0, 12.0] {
            let (mut app, ped) = world([x, 3.2], 13.0, false);
            app.update();
            assert_eq!(state(&app, ped), State::Walk, "voiture en x = {x}");
        }
    }

    #[test]
    fn car_driven_by_the_player_runs_a_pedestrian_over() {
        let (mut app, ped) = world([8.5, 0.0], 12.0, true);
        app.update();
        assert!(matches!(state(&app, ped), State::Flying { .. }));
        assert_eq!(app.world().get::<Health>(ped).map(|h| h.hp), Some(0.0));
        assert_eq!(crimes(&mut app), 1);
    }

    /// Le joueur qui court a une vitesse, comme une voiture : il ne doit renverser personne.
    #[test]
    fn a_running_player_does_not_knock_pedestrians_over() {
        let (mut app, ped) = world([200.0, 0.0], 0.0, false);
        app.world_mut().spawn((
            Player,
            Transform::from_xyz(8.5, 0.9, 0.0),
            LinearVelocity(Vec3::new(6.0, 0.0, 0.0)),
        ));
        app.update();
        assert_eq!(state(&app, ped), State::Walk);
    }

    #[test]
    fn traffic_hit_is_not_a_crime_and_slow_cars_are_harmless() {
        let (mut app, ped) = world([8.5, 0.0], 12.0, false);
        app.update();
        assert!(matches!(state(&app, ped), State::Flying { .. }));
        assert_eq!(crimes(&mut app), 0);
        let (mut slow, ped) = world([8.5, 0.0], 1.0, true);
        slow.update();
        assert_eq!(state(&slow, ped), State::Walk);
    }

    /// Un coup fait fuir le piéton, un second le met à terre (à 0 PV, poussé dans le sens du coup).
    #[test]
    fn punches_scare_then_knock_down() {
        let mut app = App::new();
        app.add_message::<Damage>()
            .add_message::<CrimeCommitted>()
            .insert_resource(GameRng(mapgen::rng::XorShift64::new(7)))
            .add_systems(Update, ped_damage);
        let ped = app
            .world_mut()
            .spawn((
                Transform::from_xyz(0.0, 0.0, 0.0),
                Health::full(PED_HP),
                Ped::new(State::Walk, Vec2::ZERO, 0.0),
                visual(),
            ))
            .id();
        let hit = |app: &mut App| {
            app.world_mut().write_message(Damage {
                target: ped,
                amount: crate::combat::rules::PUNCH.damage,
                dir: Vec2::new(0.0, -1.0),
            });
            app.update();
        };
        hit(&mut app);
        assert!(matches!(state(&app, ped), State::Flee { .. }));
        hit(&mut app);
        assert!(matches!(state(&app, ped), State::Down { .. }));
        let z = app.world().get::<Transform>(ped).expect("tf").translation.z;
        assert!(z < -0.5, "poussé vers -Z : {z}");
        hit(&mut app); // à terre : plus de coups pris
        assert_eq!(app.world().get::<Health>(ped).map(|h| h.hp), Some(0.0));
    }

    /// Un coup de feu fait fuir les piétons proches, pas ceux qui sont loin.
    #[test]
    fn gunshots_scare_nearby_pedestrians_only() {
        let mut app = App::new();
        app.add_message::<GunShot>()
            .insert_resource(GameRng(mapgen::rng::XorShift64::new(7)))
            .insert_resource(Time::<()>::default())
            .init_resource::<Alerts>()
            .add_systems(Update, (hear_gunshots, feel_alerts).chain());
        let spawn = |app: &mut App, x: f32| {
            let at = Vec2::new(x, 0.0);
            app.world_mut()
                .spawn((
                    Transform::from_xyz(x, 0.0, 0.0),
                    Ped::new(State::Walk, at, 0.0),
                ))
                .id()
        };
        let (near, far) = (spawn(&mut app, 20.0), spawn(&mut app, 200.0));
        app.world_mut().write_message(GunShot { pos: Vec3::ZERO });
        // Le temps de réagir : une seconde au plus.
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(1));
        app.update();
        assert!(matches!(state(&app, near), State::Flee { from, .. } if from.at == Vec2::ZERO));
        assert_eq!(state(&app, far), State::Walk);
    }

    /// Dans la vraie ville : un coup de feu, puis trois autres pas loin. Toute la rue s'éloigne,
    /// presque sans jamais se rapprocher du danger, et personne n'est encore à portée à la fin.
    #[test]
    fn a_shot_empties_the_street_in_good_order() {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let map: MapFile = serde_json::from_str(&text).expect("map lisible");
        let walks = sidewalk_map(&map.graph, &map);
        let at = Vec2::from(map.spawn);
        let mut rng = mapgen::rng::XorShift64::new(5);
        let pieces = Pieces::in_ring(walks.lines(), at, 0.0, 30.0);
        let mut app = App::new();
        app.add_message::<GunShot>()
            .insert_resource(Time::<()>::default())
            .insert_resource(GameRng(mapgen::rng::XorShift64::new(11)))
            .insert_resource(TrafficLights::default())
            .init_resource::<Alerts>()
            .add_systems(Update, (hear_gunshots, feel_alerts, move_peds).chain());
        let mut peds = Vec::new();
        while peds.len() < 40 {
            let (seg, along) = pieces.pick(rng.next_f32()).expect("trottoir");
            let path = path_from(&walks.segs[seg], along, rng.chance(0.5));
            let Some(&start) = path.first() else { continue };
            let mut ped = Ped::new(State::Walk, start, 0.0);
            (ped.path, ped.idx, ped.seg) = (path, 1, seg);
            let tf = Transform::from_xyz(start.x, 0.0, start.y);
            peds.push(app.world_mut().spawn((tf, Health::full(PED_HP), ped)).id());
        }
        app.insert_resource(walks);
        let dt = 1.0 / 60.0;
        let (mut away, mut closer) = (0.0_f32, 0.0_f32);
        for frame in 0..60 * 16 {
            if [30, 200, 340, 460].contains(&frame) {
                let step = (frame / 100) as f32;
                app.world_mut().write_message(GunShot {
                    pos: Vec3::new(at.x + step, 1.0, at.y + step),
                });
            }
            let before: Vec<f32> = peds.iter().map(|p| distance_to(&app, *p, at)).collect();
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(dt));
            app.update();
            for (ped, before) in peds.iter().zip(before) {
                if matches!(state(&app, *ped), State::Flee { .. }) {
                    let moved = distance_to(&app, *ped, at) - before;
                    away += moved.max(0.0);
                    closer += (-moved).max(0.0);
                }
            }
        }
        let left_behind = peds
            .iter()
            .filter(|p| distance_to(&app, **p, at) < SHOT_ALERT.0)
            .count();
        println!(
            "fuite : {away:.0} m loin du danger, {closer:.0} m vers lui ; {left_behind} restés"
        );
        assert!(
            closer < 0.08 * away,
            "{closer} m vers le danger, {away} m loin de lui"
        );
        assert!(left_behind <= 4, "{left_behind} encore à portée");
    }

    fn distance_to(app: &App, ped: Entity, at: Vec2) -> f32 {
        let tf = app.world().get::<Transform>(ped).expect("piéton");
        tf.translation.xz().distance(at)
    }

    /// Une foule enfermée entre deux murs, qui fuit, esquive et vole : personne ne traverse un
    /// mur, personne ne disparaît, et tout le monde finit par se remettre à marcher.
    #[test]
    fn nobody_ever_crosses_a_wall() {
        let walls = [
            ([-5.0, -3.0], [65.0, -3.0]),
            ([-5.0, 3.0], [65.0, 3.0]),
            ([-5.0, -3.0], [-5.0, 3.0]),
            ([65.0, -3.0], [65.0, 3.0]),
        ];
        let grid = WallGrid::new(walls.map(|(a, b)| (v2(a), v2(b))), 20.0);
        let strips = vec![seg([0.0, 0.0], [30.0, 0.0]), seg([31.0, 0.5], [60.0, 0.5])];
        let mut app = App::new();
        app.add_message::<GunShot>()
            .add_message::<CrimeCommitted>()
            .insert_resource(Time::<()>::default())
            .insert_resource(GameRng(mapgen::rng::XorShift64::new(11)))
            .insert_resource(TrafficLights::default())
            .init_resource::<Alerts>()
            .insert_resource(WalkMap::new(strips, grid, Vec::new()))
            .add_systems(
                Update,
                (react_to_vehicles, hear_gunshots, feel_alerts, move_peds).chain(),
            );
        let peds: Vec<Entity> = (0..12)
            .map(|i| {
                let at = Vec2::new(2.0 + 4.5 * i as f32, 0.2);
                let mut ped = Ped::new(State::Walk, at, 0.0);
                ped.lane = 0.3 * (i as f32).sin();
                (ped.path, ped.seg, ped.idx) = (vec![at, Vec2::new(30.0, 0.0)], 0, 1);
                if at.x > 30.0 {
                    (ped.path, ped.seg) = (vec![at, Vec2::new(60.0, 0.5)], 1);
                }
                app.world_mut()
                    .spawn((
                        Transform::from_xyz(at.x, 0.0, at.y),
                        Health::full(PED_HP),
                        ped,
                    ))
                    .id()
            })
            .collect();
        // Une voiture folle fait des allers-retours dans la rue.
        let car = app
            .world_mut()
            .spawn((Transform::default(), LinearVelocity::ZERO, SOME_CAR))
            .id();
        let dt = 1.0 / 60.0;
        for frame in 0..3600 {
            let t = frame as f32 * dt;
            let way = if (t / 5.0) as i32 % 2 == 0 { 1.0 } else { -1.0 };
            let x = if way > 0.0 { t % 5.0 } else { 5.0 - t % 5.0 } * 12.0;
            // Les vingt dernières secondes, elle s'arrête.
            let speed = if t < 40.0 { 12.0 * way } else { 0.0 };
            *app.world_mut().get_mut::<Transform>(car).expect("voiture") =
                Transform::from_xyz(x, 0.0, 0.6 * (t * 0.7).sin())
                    .looking_to(Vec3::X * way, Vec3::Y);
            app.world_mut()
                .get_mut::<LinearVelocity>(car)
                .expect("voiture")
                .0 = Vec3::X * speed;
            if frame % 400 == 0 && t < 40.0 {
                app.world_mut().write_message(GunShot {
                    pos: Vec3::new(30.0, 1.0, 0.0),
                });
            }
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(dt));
            app.update();
            for &p in &peds {
                let tf = app.world().get::<Transform>(p).expect("jamais effacé");
                let (x, z) = (tf.translation.x, tf.translation.z);
                assert!(
                    z.abs() < 2.95 && (-4.95..64.95).contains(&x),
                    "piéton hors de la rue en ({x:.2}, {z:.2}), {:?}",
                    state(&app, p)
                );
            }
        }
        for &p in &peds {
            let hp = app.world().get::<Health>(p).expect("santé").hp;
            assert!(
                hp <= 0.0 || matches!(state(&app, p), State::Walk | State::Idle { .. }),
                "encore en panique : {:?}",
                state(&app, p)
            );
        }
    }
}
