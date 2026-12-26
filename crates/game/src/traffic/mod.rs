//! Trafic civil (P34) : des voitures qui apparaissent et disparaissent hors de vue autour du
//! joueur, roulent à droite sur le graphe routier, respectent sens uniques, feux et distance de
//! sécurité, et qu'on peut voler à l'arrêt (car-jacking). Elles conduisent via `VehicleInput`
//! et les fonctions pures de `police::ai`.

pub mod density;
pub mod rules;
#[cfg(test)]
mod sim;

use std::collections::HashSet;

use avian3d::prelude::*;
use bevy::prelude::*;
use mapgen::types::{MapFile, RoadGraph as Graph};

use crate::core::{
    AppState, CrimeCommitted, CrimeKind, GameLayer, GameRng, GameSet, Health, MapData, Model,
    Parked, Police, RoadGraph, Stolen, Traffic, TrafficLights, Vehicle, VehicleInput, WantedLevel,
};
use crate::interior::InTown;
use crate::police::ai::{Stuck, aim_point, steer_throttle, unstick};
use crate::vehicle::catalog::SPECS;
use crate::vehicle::civilian;
use density::{Motion, Pieces, View, spawn_center};
use rules::{
    JUNCTION_SPEED, LaneRule, STOP_BEFORE_NODE, TWO_WAY_CLEAR, WallGrid, arm_group, arms,
    choose_turn, follow_speed, lane_rule, must_stop, offset_polyline, path_clearance, point_along,
    remaining, road_speed, stop_speed,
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
const PULL_OVER_OFFSET: f32 = 2.0;
const PULL_OVER_SPEED: f32 = 2.0;
const WARNING_DURATION: f32 = 12.0;
/// Délai entre deux décisions d'apparition (s) et essais de lieu par décision.
const SPAWN_TICK: f32 = 0.35;
const SPAWN_TRIES: usize = 24;
/// Distance minimale à toute autre voiture à l'apparition (m).
const SPAWN_CLEARANCE: f32 = 9.0;
/// Routes trop courtes pour y apparaître (m).
const MIN_EDGE: f32 = 20.0;
/// Changement d'arête après le sommet (m), pour laisser se terminer le virage de Bézier.
const SWITCH_DIST: f32 = 1.0;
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
    /// Règle de voie de chaque arête (décalage, sens imposé, interdite).
    lanes: Vec<LaneRule>,
    /// Murs des bâtiments : voies trop étroites, et ce qui cache une voiture à la caméra.
    walls: WallGrid,
}

/// Un tronçon à suivre : arête, sens, trajectoire de la voie, nœud d'arrivée, groupe de feux.
struct Leg {
    path: Vec<Vec2>,
    arrive: u32,
    group: u8,
    cruise: f32,
}

#[derive(Component)]
struct TrafficAi {
    /// Pourquoi la voiture est limitée (pour le journal de debug).
    why: &'static str,
    cur: Leg,
    next: Option<Leg>,
    stuck: Stuck,
    /// Secondes avant de pouvoir klaxonner de nouveau.
    honk: f32,
    pull_over: Option<Vec2>,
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
                update_warning_lights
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

/// Le tronçon qui suit l'arête `edge` dans le sens `forward` (de `a` vers `b`).
fn leg(graph: &Graph, net_lanes: &[LaneRule], edge: usize, forward: bool) -> Leg {
    let e = &graph.edges[edge];
    let mut pts: Vec<Vec2> = e.points.iter().copied().map(to_v2).collect();
    if !forward {
        pts.reverse();
    }
    let arrive = if forward { e.b } else { e.a };
    Leg {
        path: offset_polyline(&pts, net_lanes[edge].offset),
        arrive,
        group: arm_group(graph, arrive, edge),
        cruise: road_speed(&e.class),
    }
}

/// Dernier cap d'un tronçon (direction de son dernier segment).
fn exit_dir(path: &[Vec2]) -> Vec2 {
    match path {
        [.., a, b] => (*b - *a).normalize_or(Vec2::NEG_Y),
        _ => Vec2::NEG_Y,
    }
}

/// Tronçon suivant, tiré au hasard à l'arrivée de `from` selon les règles de `choose_turn`.
fn pick_next(graph: &Graph, net: &Net, from: &Leg, roll: f32) -> Option<Leg> {
    let outs = &net.arms[from.arrive as usize];
    let dirs: Vec<Vec2> = outs.iter().map(|a| a.dir).collect();
    let arm = outs[choose_turn(exit_dir(&from.path), &dirs, roll)?];
    Some(leg(graph, &net.lanes, arm.edge, arm.forward))
}

fn build_net(mut commands: Commands, graph: Res<RoadGraph>, map: Res<MapData>) {
    commands.insert_resource(Net::new(&graph, &map));
}

/// Murs des bâtiments de la carte (contours et cours intérieures).
fn building_walls(map: &MapFile) -> WallGrid {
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

impl Net {
    fn new(graph: &Graph, map: &MapFile) -> Self {
        let n = graph.nodes.len() as u32;
        // Murs des bâtiments : une route trop proche d'un mur est interdite ou à sens imposé,
        // sinon la voiture s'y coince.
        let walls = building_walls(map);
        let lanes: Vec<LaneRule> = graph
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let pts: Vec<Vec2> = e.points.iter().copied().map(to_v2).collect();
                let clear = path_clearance(&walls, &pts, 3.0, TWO_WAY_CLEAR + 1.0);
                lane_rule(clear, e.width, e.oneway, i)
            })
            .collect();
        let allowed = |a: &rules::Arm| {
            let lane = lanes[a.edge];
            !lane.banned && lane.only.is_none_or(|fwd| fwd == a.forward)
        };
        Net {
            arms: (0..n)
                .map(|node| {
                    let mut v = arms(graph, node);
                    v.retain(|a| allowed(a));
                    v
                })
                .collect(),
            signals: map.traffic_signals.iter().map(|s| s.node).collect(),
            spawnable: graph
                .edges
                .iter()
                .enumerate()
                .filter(|(i, e)| e.points.len() >= 2 && e.length >= MIN_EDGE && !lanes[*i].banned)
                .map(|(i, _)| i)
                .collect(),
            lanes,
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
        let first = leg(graph, &self.lanes, edge, forward);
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
    traffic: Query<(Entity, &Transform, &TrafficAi), With<Traffic>>,
    vehicles: Query<&Transform, With<Vehicle>>,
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
    for (e, tf, ai) in &traffic {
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
        if net.retire(&view, center, pos, dir, ai.stuck.blocked) {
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
        let next = pick_next(&graph, &net, &first, rng.next_f32());
        let car = civilian::spawn(&mut commands, &fleet, spec, paint, pos, dir);
        commands.entity(car).insert((
            Traffic,
            TrafficAi {
                why: "libre",
                cur: first,
                next,
                stuck: Stuck::default(),
                honk: HONK_EVERY,
                pull_over: None,
            },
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
    lamps: Query<(Entity, &WarningLamp)>,
    mut visibility: Query<&mut Visibility, With<WarningLamp>>,
) {
    let mut initialized = HashSet::new();
    for hit in hits.read() {
        let car = [
            hit.body1,
            Some(hit.collider1),
            hit.body2,
            Some(hit.collider2),
        ]
        .into_iter()
        .flatten()
        .find(|candidate| cars.get_mut(*candidate).is_ok());
        let Some(car) = car else { continue };
        let Ok((_, model, warning)) = cars.get_mut(car) else {
            continue;
        };
        if let Some(mut warning) = warning {
            warning.remaining = WARNING_DURATION;
            continue;
        }
        if !initialized.insert(car) {
            continue;
        }
        commands.entity(car).insert(WarningState {
            remaining: WARNING_DURATION,
        });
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

/// Les personnes à pied : ni voiture, ni joueur au volant (son corps est désactivé).
type Walking = (
    Without<Vehicle>,
    Without<Police>,
    Without<RigidBodyDisabled>,
);

/// Conduite des voitures civiles : suit sa voie, ralentit selon les feux, les carrefours et la
/// voiture de devant, puis écrit ses ordres dans `VehicleInput`.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn drive_traffic(
    time: Res<Time>,
    graph: Res<RoadGraph>,
    net: Res<Net>,
    lights: Res<TrafficLights>,
    wanted: Res<WantedLevel>,
    spatial: SpatialQuery,
    mut rng: ResMut<GameRng>,
    mut honks: MessageWriter<Honk>,
    police: Query<&Transform, With<Police>>,
    parked: Query<Entity, With<Parked>>,
    walkers: Query<(&Transform, &Health), Walking>,
    mut cars: Query<
        (
            Entity,
            &Transform,
            &LinearVelocity,
            &mut VehicleInput,
            &mut TrafficAi,
        ),
        With<Traffic>,
    >,
) {
    let dt = time.delta_secs();
    let ignored: Vec<Entity> = parked.iter().collect();
    let probe = Collider::cuboid(1.5, 0.7, 0.3);
    let people: Vec<Vec2> = walkers
        .iter()
        .filter(|(_, h)| h.hp > 0.0)
        .map(|(t, _)| t.translation.xz())
        .collect();
    for (car, tf, lin, mut input, mut ai) in &mut cars {
        let pos = Vec2::new(tf.translation.x, tf.translation.z);
        let fwd3 = *tf.forward();
        let fwd = Vec2::new(fwd3.x, fwd3.z).normalize_or(Vec2::NEG_Y);
        let speed = lin.dot(fwd3);
        let siren_near = wanted.stars > 0
            && police.iter().any(|cop| {
                Vec2::new(cop.translation.x, cop.translation.z).distance(pos) <= SIREN_RANGE
            });
        if siren_near && ai.pull_over.is_none() {
            if let Some(lane_pos) = aim_point(&ai.cur.path, pos, 0.0) {
                let right = Vec2::new(-fwd.y, fwd.x);
                ai.pull_over = Some(lane_pos + right * PULL_OVER_OFFSET);
            }
        } else if !siren_near {
            ai.pull_over = None;
        }
        if let Some(target) = ai.pull_over
            && pos.distance(target) <= 0.6
        {
            *input = VehicleInput {
                throttle: if speed.abs() > 0.3 { -1.0 } else { 0.0 },
                steer: 0.0,
                handbrake: false,
            };
            continue;
        }

        // Fin de la voie : on passe à la suivante et on tire la suivante encore.
        if remaining(&ai.cur.path, pos) < SWITCH_DIST
            && let Some(next) = ai.next.take()
        {
            ai.cur = next;
            ai.next = pick_next(&graph, &net, &ai.cur, rng.next_f32());
        }
        let left = remaining(&ai.cur.path, pos);

        // Vitesse maximale permise : croisière, carrefour, feu, voiture devant.
        let mut cap = ai.cur.cruise;
        let mut why = "libre";
        let signaled = net.signals.contains(&ai.cur.arrive);
        if left < JUNCTION_APPROACH && net.arms[ai.cur.arrive as usize].len() >= 3 && !signaled {
            cap = cap.min(JUNCTION_SPEED);
            why = "carrefour";
        }
        if signaled {
            let phase = lights.phase(ai.cur.arrive, ai.cur.group);
            let to_line = left - STOP_BEFORE_NODE;
            if must_stop(phase, to_line, speed) {
                cap = cap.min(stop_speed(to_line));
                why = "feu";
            }
        }
        if siren_near {
            let pull_over_cap = ai.pull_over.map_or(PULL_OVER_SPEED, |target| {
                PULL_OVER_SPEED * (pos.distance(target) / PULL_OVER_OFFSET).clamp(0.0, 1.0)
            });
            cap = cap.min(pull_over_cap);
            why = "sirène";
        }
        let origin = tf.translation + fwd3 * 2.3;
        let filter = SpatialQueryFilter::from_mask([
            GameLayer::Vehicle,
            GameLayer::Player,
            GameLayer::Police,
        ])
        .with_excluded_entities(ignored.iter().copied().chain([car]));
        if let Some(hit) = spatial.cast_shape(
            &probe,
            origin,
            tf.rotation,
            Dir3::new(fwd3).unwrap_or(Dir3::NEG_Z),
            &ShapeCastConfig::from_max_distance(LOOK_AHEAD),
            &filter,
        ) {
            let follow = follow_speed(hit.distance + 1.0);
            if follow < cap {
                why = "devant";
            }
            cap = cap.min(follow);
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
        ai.honk -= dt;
        if matches!(why, "devant" | "piéton") && ai.stuck.blocked > HONK_AFTER && ai.honk <= 0.0 {
            honks.write(Honk(tf.translation));
            ai.honk = HONK_EVERY * (1.0 + rng.next_f32());
        }

        // Volant et accélérateur : les fonctions de la police, avec notre plafond de vitesse.
        let path = if let Some(target) = ai.pull_over {
            vec![pos, target]
        } else if left < 30.0
            && let Some(next) = &ai.next
        {
            let radius = rules::turn_radius(ai.cur.cruise, next.cruise);
            rules::bezier_turn(&ai.cur.path, &next.path, radius)
        } else {
            ai.cur.path.clone()
        };
        let ahead = (2.5 + 0.38 * speed.max(0.0)).clamp(3.5, 8.0);
        let (Some(aim), Some(far)) = (
            aim_point(&path, pos, ahead),
            aim_point(&path, pos, ahead * 1.6),
        ) else {
            continue;
        };
        let (mut steer, mut throttle) = steer_throttle(fwd, pos, speed, cap, aim, far);
        if cap < 0.5 {
            throttle = if speed > 0.3 { -1.0 } else { 0.0 };
        }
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
            lanes: graph
                .edges
                .iter()
                .enumerate()
                .map(|(i, e)| lane_rule(20.0, e.width, e.oneway, i))
                .collect(),
            walls: WallGrid::new([], 20.0),
        };
        (graph, net)
    }

    #[test]
    fn leg_runs_on_the_right_and_knows_its_arrival() {
        let (g, net) = tee();
        // Vers l'est : voie au sud de l'axe (z > 0). Vers l'ouest : au nord.
        let east = leg(&g, &net.lanes, 0, true);
        assert!(east.path[0].y > 0.5 && east.arrive == 1);
        let west = leg(&g, &net.lanes, 0, false);
        assert!(west.path[0].y < -0.5 && west.arrive == 0);
        assert!((east.cruise - 10.0).abs() < 1e-5, "tertiaire");
    }

    #[test]
    fn junction_choice_never_enters_a_one_way_street_backwards() {
        let (g, net) = tee();
        let from = leg(&g, &net.lanes, 0, true); // arrive en 1 en roulant vers l'est
        // La rue 1→3 est à sens unique de 1 vers 3 : permise depuis 1 ; le retour 3→1 ne l'est pas.
        let seen: HashSet<u32> = (10..200)
            .filter_map(|i| pick_next(&g, &net, &from, i as f32 / 200.0))
            .map(|l| l.arrive)
            .collect();
        assert!(seen.contains(&2), "tout droit, vers l'est");
        assert!(seen.contains(&3), "à droite, vers le sud");
        assert!(
            !seen.contains(&0),
            "demi-tour quasi jamais s'il y a d'autres sorties (poids 0,02)"
        );
        // Arrivé en 3 par la rue à sens unique, la seule sortie est le demi-tour interdit : aucune.
        let at_three = leg(&g, &net.lanes, 2, true);
        assert!(pick_next(&g, &net, &at_three, 0.5).is_none());
    }
}
