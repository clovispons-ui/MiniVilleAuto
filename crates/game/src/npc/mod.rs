//! Piétons (P35) : une quarantaine de passants marchent sur les trottoirs et les chemins piétons
//! autour du joueur. Ils fuient un véhicule rapide ; un piéton renversé est projeté, tombe, et le
//! joueur commet un crime. Ils n'ont pas de corps physique : tout est calculé à la main.

pub mod rules;

use std::time::Duration;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::combat::GunShot;
use crate::combat::rules::PED_HP;
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, DrivenBy, GameRng, GameSet, Health, MapData,
    Player, RoadGraph, TrafficLights,
};
use crate::player::character::{self, CharacterLibrary};
use crate::player::procedural::{self, ProceduralLegs};
use crate::traffic::CarJackRequest;
use crate::traffic::rules::{WallGrid, offset_polyline, path_clearance, point_along, spawn_ok};
use crate::world::Weather;
use rules::{
    EndIndex, LINK_RADIUS, WALL_MARGIN, flee_dir, gunshot_flee, launch_height, launch_velocity,
    length, path_from, route_onto, should_flee, sidewalk_offset, struck, walkable_class,
};

// --- Réglages -------------------------------------------------------------------------------

/// Nombre de piétons visé autour du joueur.
const TARGET_PEDS: usize = 40;
/// Anneau d'apparition (m) ; en deçà de `UNSEEN_DIST`, seulement derrière le joueur.
const SPAWN_MIN: f32 = 30.0;
const SPAWN_MAX: f32 = 85.0;
const UNSEEN_DIST: f32 = 55.0;
const BEHIND_ANGLE: f32 = 1.2;
/// Disparition : plus loin que ça du joueur (m).
const DESPAWN_DIST: f32 = 110.0;
/// Délai entre deux apparitions groupées (s) et essais de lieu par groupe.
const SPAWN_TICK: f32 = 0.25;
const SPAWN_GROUP_MIN: usize = 2;
const SPAWN_GROUP_MAX: usize = 4;
const SPAWN_TRIES: usize = 10;
/// Échelle aléatoire du personnage et vitesse de marche (m/s).
const HEIGHT_SCALE_RANGE: (f32, f32) = (0.965, 1.035);
const WIDTH_SCALE_RANGE: (f32, f32) = (0.95, 1.05);
const WALK_RANGE: (f32, f32) = (1.1, 1.7);
/// Modèle complet jusqu'à cette distance ; au-delà, une silhouette partagée remplace le rig.
const DETAIL_DISTANCE: f32 = 46.0;
const CONTACT_SHADOW_DISTANCE: f32 = 22.0;
const MODEL_UNITS: f32 = 1.81;
const ANIMATION_STEP_1: f32 = 14.0;
const ANIMATION_STEP_2: f32 = 30.0;
/// Fuite : vitesse de course (m/s), durée (s), vitesse minimale de la voiture qui fait peur
/// (m/s) et portée de la peur (m).
const FLEE_SPEED: f32 = 4.6;
const FLEE_MIN_CAR_SPEED: f32 = 6.0;
const FLEE_RANGE: f32 = 22.0;
/// Distance (m) à laquelle un piéton entend un coup de feu.
const SHOT_HEARING: f32 = 45.0;
/// Impact : vitesse minimale de la voiture (m/s), demi-dimensions de sa boîte (m), rayon du piéton.
const HIT_MIN_SPEED: f32 = 2.5;
const CAR_HALF_LEN: f32 = 2.3;
const CAR_HALF_WID: f32 = 0.95;
const PED_RADIUS: f32 = 0.3;
/// Projection : vitesse verticale (m/s), gravité (m/s²), durée au sol avant de disparaître (s).
const LAUNCH_UP: f32 = 4.0;
const LAUNCH_GRAVITY: f32 = 14.0;
const LAUNCH_DRAG: f32 = 2.0;
const DOWN_TIME: f32 = 14.0;
/// Un piéton mis KO recule de cette distance (m) dans le sens du coup.
const KNOCK_BACK: f32 = 0.6;
/// Vivacité de la rotation du modèle (1/s) et fondu entre animations.
const TURN_RATE: f32 = 10.0;
const ANIM_BLEND: Duration = Duration::from_millis(200);
// --- Données --------------------------------------------------------------------------------

/// Les trottoirs et chemins piétons, calculés une fois.
#[derive(Resource)]
struct Sidewalks {
    segs: Vec<Vec<Vec2>>,
    /// Longueurs cumulées (pour tirer un tronçon au prorata de sa longueur).
    cum: Vec<f32>,
    ends: EndIndex,
}

impl Sidewalks {
    fn new(segs: Vec<Vec<Vec2>>) -> Self {
        let mut total = 0.0;
        let cum = segs
            .iter()
            .map(|s| {
                total += length(s);
                total
            })
            .collect();
        let ends = EndIndex::new(&segs);
        Self { segs, cum, ends }
    }

    /// Tronçon tiré au hasard (`roll` dans [0, 1[), au prorata de sa longueur.
    fn pick(&self, roll: f32) -> Option<usize> {
        let total = *self.cum.last()?;
        let i = self.cum.partition_point(|&c| c < roll * total);
        Some(i.min(self.segs.len() - 1))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Walk,
    Flee { dir: Vec2, left: f32 },
    Flying { vel: Vec2, t: f32 },
    Down { left: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anim {
    Walk,
    Run,
    Die,
}

#[derive(Component)]
struct Ped {
    state: State,
    /// Vitesse de marche (m/s), échelle de hauteur et variante du personnage.
    speed: f32,
    scale: f32,
    width_scale: f32,
    female: bool,
    variant: usize,
    animation_phase: u8,
    /// Trajet en cours et tronçon d'où il vient.
    path: Vec<Vec2>,
    idx: usize,
    seg: usize,
    yaw: f32,
    lean: f32,
    fall_pitch: f32,
    anim: Anim,
}

#[derive(Component)]
struct PedVisual {
    model: Entity,
    shadow: Entity,
    umbrella: Entity,
    detailed: bool,
}

#[derive(Component)]
struct PedContactShadow;

#[derive(Component)]
struct PedUmbrella;

/// Posé sur l'entité qui porte l'`AnimationPlayer` : pointe vers son piéton.
#[derive(Component)]
struct PedAnimator(Entity);

#[derive(Resource)]
struct PedAnims {
    graph: Handle<AnimationGraph>,
    walk: AnimationNodeIndex,
    run: AnimationNodeIndex,
    die: AnimationNodeIndex,
}

impl PedAnims {
    fn node(&self, a: Anim) -> AnimationNodeIndex {
        match a {
            Anim::Walk => self.walk,
            Anim::Run => self.run,
            Anim::Die => self.die,
        }
    }
}

/// Teintes de costume réutilisées par tous les piétons.
#[derive(Resource, Default)]
struct PedTints(
    std::collections::HashMap<(AssetId<StandardMaterial>, usize), Handle<StandardMaterial>>,
);

/// Palette de costumes : combinée aux deux modèles et aux échelles pour varier la foule.
const TINTS: [[f32; 3]; 12] = [
    [0.9, 0.9, 0.9],
    [0.7, 0.82, 1.0],
    [0.9, 0.72, 0.68],
    [0.68, 0.86, 0.72],
    [0.92, 0.82, 0.55],
    [0.74, 0.68, 0.9],
    [0.8, 0.78, 0.68],
    [0.55, 0.72, 0.8],
    [0.9, 0.62, 0.45],
    [0.63, 0.78, 0.62],
    [0.75, 0.68, 0.58],
    [0.86, 0.78, 0.9],
];

#[derive(Resource)]
struct CrowdAssets {
    mesh: Handle<Mesh>,
    materials: [Handle<StandardMaterial>; 2],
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
        app.insert_resource(SpawnTimer(Timer::from_seconds(
            SPAWN_TICK,
            TimerMode::Repeating,
        )))
        .init_resource::<PedTints>()
        .add_systems(OnEnter(AppState::Playing), build_sidewalks)
        .add_systems(
            Update,
            (
                spawn_carjack_drivers,
                manage_peds,
                react_to_vehicles,
                ped_damage,
                flee_gunshots,
                move_peds,
                orient_ped_visuals,
                animate_peds,
            )
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
    }
}

fn v2(p: [f32; 2]) -> Vec2 {
    Vec2::from(p)
}

/// Trottoirs le long des routes (des deux côtés) et chemins piétons de la map. Un trottoir trop
/// près d'un mur est rapproché de la chaussée, puis abandonné s'il n'y a vraiment pas de place.
fn build_sidewalks(
    mut commands: Commands,
    graph: Res<RoadGraph>,
    map: Res<MapData>,
    characters: Res<CharacterLibrary>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let walls = WallGrid::new(
        map.buildings
            .iter()
            .flat_map(|b| std::iter::once(&b.outer).chain(b.holes.iter()))
            .flat_map(|ring| {
                (0..ring.len()).map(move |i| (v2(ring[i]), v2(ring[(i + 1) % ring.len()])))
            }),
        20.0,
    );
    let clear =
        |path: &[Vec2], margin: f32| path_clearance(&walls, path, 3.0, margin + 0.5) >= margin;
    let mut segs: Vec<Vec<Vec2>> = Vec::new();
    for e in graph.edges.iter().filter(|e| walkable_class(&e.class)) {
        let pts: Vec<Vec2> = e.points.iter().copied().map(v2).collect();
        if pts.len() < 2 {
            continue;
        }
        let half = e.width / 2.0;
        let offsets = [sidewalk_offset(e.width), half + 0.3, half - 0.6, half - 1.4];
        for side in [1.0_f32, -1.0] {
            if let Some(path) = offsets
                .iter()
                .map(|o| offset_polyline(&pts, side * o))
                .find(|p| clear(p, WALL_MARGIN))
            {
                segs.push(path);
            }
        }
    }
    for f in &map.footways {
        let pts: Vec<Vec2> = f.iter().copied().map(v2).collect();
        if pts.len() >= 2 && clear(&pts, 0.25) {
            segs.push(pts);
        }
    }
    info!("piétons : {} tronçons de trottoir", segs.len());
    commands.insert_resource(Sidewalks::new(segs));

    commands.insert_resource(PedAnims {
        graph: characters.graph.clone(),
        walk: characters.walk,
        run: characters.jog,
        die: characters.death,
    });
    let mesh = meshes.add(
        Sphere::new(0.5)
            .mesh()
            .ico(2)
            .expect("silhouette basse résolution"),
    );
    let shadow_material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.01, 0.015, 0.02, 0.34),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let umbrella_mesh = meshes.add(
        Sphere::new(0.5)
            .mesh()
            .ico(2)
            .expect("parapluie basse résolution"),
    );
    let umbrella_shaft = meshes.add(Cylinder::new(0.025, 0.72));
    commands.insert_resource(CrowdAssets {
        mesh: mesh.clone(),
        materials: [
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.12, 0.15, 0.18),
                ..default()
            }),
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.2, 0.14, 0.13),
                ..default()
            }),
        ],
        shadow_mesh: mesh,
        shadow_material,
        umbrella_mesh,
        umbrella_shaft,
        umbrella_materials: [
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.16, 0.30, 0.52),
                ..default()
            }),
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.58, 0.15, 0.12),
                ..default()
            }),
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.18, 0.42, 0.24),
                ..default()
            }),
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.68, 0.54, 0.18),
                ..default()
            }),
        ],
        umbrella_shaft_material: materials.add(StandardMaterial {
            base_color: Color::srgb(0.12, 0.12, 0.13),
            ..default()
        }),
    });
}

// --- Systèmes -------------------------------------------------------------------------------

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

fn spawn_ped_visual(
    commands: &mut Commands,
    owner: Entity,
    detailed: bool,
    female: bool,
    height_scale: f32,
    width_scale: f32,
    characters: &CharacterLibrary,
    crowd: &CrowdAssets,
) -> Entity {
    if detailed {
        let entity = commands
            .spawn((
                Name::new("Modèle de piéton"),
                WorldAssetRoot(character::load_scene(female, characters)),
                Transform::from_scale(Vec3::new(width_scale, height_scale, width_scale))
                    .with_rotation(character::MODEL_FACING),
                ChildOf(owner),
            ))
            .id();
        commands.entity(entity).observe(start_animation);
        entity
    } else {
        commands
            .spawn((
                Name::new("Instance de foule lointaine"),
                Mesh3d(crowd.mesh.clone()),
                MeshMaterial3d(crowd.materials[usize::from(female)].clone()),
                Transform::from_xyz(0.0, MODEL_UNITS * height_scale * 0.5, 0.0).with_scale(
                    Vec3::new(
                        0.42 * width_scale,
                        MODEL_UNITS * height_scale,
                        0.34 * width_scale,
                    ),
                ),
                ChildOf(owner),
            ))
            .id()
    }
}

fn spawn_carjack_drivers(
    mut commands: Commands,
    mut requests: MessageReader<CarJackRequest>,
    cars: Query<&Transform>,
    characters: Res<CharacterLibrary>,
    crowd: Res<CrowdAssets>,
    mut rng: ResMut<GameRng>,
) {
    for request in requests.read() {
        let Ok(car) = cars.get(request.vehicle) else {
            continue;
        };
        let position = car.translation + *car.left() * (CAR_HALF_WID + 0.25);
        let position_2d = Vec2::new(position.x, position.z);
        let attacker = Vec2::new(request.attacker.x, request.attacker.z);
        let direction = (position_2d - attacker).normalize_or(Vec2::NEG_Y);
        let yaw = yaw_of(direction);
        let driver = commands
            .spawn((
                Name::new("Conducteur éjecté"),
                Health::full(PED_HP),
                Ped {
                    state: State::Flee {
                        dir: direction,
                        left: flee_duration(&mut rng),
                    },
                    speed: FLEE_SPEED,
                    scale: 1.0,
                    width_scale: 1.0,
                    female: false,
                    variant: 0,
                    animation_phase: 0,
                    path: Vec::new(),
                    idx: 0,
                    seg: 0,
                    yaw,
                    lean: 0.0,
                    fall_pitch: 0.0,
                    anim: Anim::Walk,
                },
                ped_transform(position_2d, 0.0, yaw),
            ))
            .id();
        let model = spawn_ped_visual(
            &mut commands,
            driver,
            true,
            false,
            1.0,
            1.0,
            &characters,
            &crowd,
        );
        let shadow = spawn_contact_shadow(&mut commands, driver, &crowd);
        let umbrella = spawn_umbrella(&mut commands, driver, MODEL_UNITS, 0, &crowd);
        commands.entity(driver).insert(PedVisual {
            model,
            shadow,
            umbrella,
            detailed: true,
        });
    }
}

fn spawn_contact_shadow(commands: &mut Commands, owner: Entity, crowd: &CrowdAssets) -> Entity {
    commands
        .spawn((
            PedContactShadow,
            Mesh3d(crowd.shadow_mesh.clone()),
            MeshMaterial3d(crowd.shadow_material.clone()),
            Transform::from_xyz(0.0, 0.025, 0.0).with_scale(Vec3::new(0.72, 0.025, 0.42)),
            Visibility::Hidden,
            ChildOf(owner),
        ))
        .id()
}

fn spawn_umbrella(
    commands: &mut Commands,
    owner: Entity,
    height: f32,
    variant: usize,
    crowd: &CrowdAssets,
) -> Entity {
    let umbrella = commands
        .spawn((
            PedUmbrella,
            Transform::from_xyz(0.0, height + 0.12, 0.0),
            Visibility::Hidden,
            ChildOf(owner),
        ))
        .id();
    commands.spawn((
        Mesh3d(crowd.umbrella_mesh.clone()),
        MeshMaterial3d(crowd.umbrella_materials[variant % crowd.umbrella_materials.len()].clone()),
        Transform::from_xyz(0.0, 0.12, 0.0).with_scale(Vec3::new(1.1, 0.28, 1.1)),
        ChildOf(umbrella),
    ));
    commands.spawn((
        Mesh3d(crowd.umbrella_shaft.clone()),
        MeshMaterial3d(crowd.umbrella_shaft_material.clone()),
        Transform::from_xyz(0.0, -0.22, 0.0),
        ChildOf(umbrella),
    ));
    umbrella
}

/// Fait apparaître des piétons hors de vue et retire ceux qui s'éloignent ou qui ont fini de
/// gésir.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn manage_peds(
    mut commands: Commands,
    time: Res<Time>,
    mut timer: ResMut<SpawnTimer>,
    walks: Option<Res<Sidewalks>>,
    characters: Res<CharacterLibrary>,
    crowd: Res<CrowdAssets>,
    weather: Res<Weather>,
    mut rng: ResMut<GameRng>,
    player: Query<&Transform, With<Player>>,
    cam: Query<&Transform, With<Camera3d>>,
    mut peds: Query<(Entity, &Transform, &Ped, &mut PedVisual)>,
    mut shadows: Query<&mut Visibility, With<PedContactShadow>>,
    mut umbrellas: Query<&mut Visibility, (With<PedUmbrella>, Without<PedContactShadow>)>,
) {
    let (Some(walks), Ok(me)) = (walks, player.single()) else {
        return;
    };
    let me = Vec2::new(me.translation.x, me.translation.z);
    let mut alive = 0;
    for (e, tf, ped, mut visual) in &mut peds {
        let distance = Vec2::new(tf.translation.x, tf.translation.z).distance(me);
        let far = distance > DESPAWN_DIST;
        if far || matches!(ped.state, State::Down { left } if left <= 0.0) {
            commands.entity(e).despawn();
        } else if matches!(ped.state, State::Walk | State::Flee { .. }) {
            alive += 1;
        }
        if far {
            continue;
        }
        if let Ok(mut shadow) = shadows.get_mut(visual.shadow) {
            shadow.set_if_neq(if distance > CONTACT_SHADOW_DISTANCE {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
        if let Ok(mut umbrella) = umbrellas.get_mut(visual.umbrella) {
            umbrella.set_if_neq(if weather.rain > 0.15 {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
        let detailed = distance <= DETAIL_DISTANCE;
        if detailed != visual.detailed {
            commands.entity(visual.model).despawn();
            visual.model = spawn_ped_visual(
                &mut commands,
                e,
                detailed,
                ped.female,
                ped.scale,
                ped.width_scale,
                &characters,
                &crowd,
            );
            visual.detailed = detailed;
        }
    }
    if !timer.0.tick(time.delta()).just_finished() {
        return;
    }
    let view = cam.single().map_or(Vec2::NEG_Y, |c| {
        let f = c.forward();
        Vec2::new(f.x, f.z).normalize_or(Vec2::NEG_Y)
    });
    debug!("piétons : {alive} en vie");
    let mut spawned = 0;
    for _ in 0..SPAWN_TRIES {
        let room = TARGET_PEDS.saturating_sub(alive + spawned);
        if room < SPAWN_GROUP_MIN {
            break;
        }
        let Some(seg) = walks.pick(rng.0.next_f32()) else {
            return;
        };
        let pts = &walks.segs[seg];
        let at = rng.0.next_f32() * length(pts);
        let Some((pos, _)) = point_along(pts, at) else {
            continue;
        };
        let to = pos - me;
        if !spawn_ok(
            to.length(),
            view.angle_to(to).abs(),
            SPAWN_MIN,
            SPAWN_MAX,
            UNSEEN_DIST,
            BEHIND_ANGLE,
        ) {
            continue;
        }
        let group_size = (SPAWN_GROUP_MIN
            + (rng.0.next_f32() * (SPAWN_GROUP_MAX - SPAWN_GROUP_MIN + 1) as f32) as usize)
            .min(SPAWN_GROUP_MAX)
            .min(room);
        let forward = rng.0.next_f32() < 0.5;
        let segment_length = length(pts);
        for member in 0..group_size {
            let offset = member as f32 * 1.25;
            let member_at = if forward {
                (at - offset).max(0.0)
            } else {
                (at + offset).min(segment_length)
            };
            let path = path_from(pts, member_at, forward);
            let Some((&pos, &second)) = path.first().zip(path.get(1)) else {
                continue;
            };
            let scale = range(&mut rng, HEIGHT_SCALE_RANGE);
            let width_scale = range(&mut rng, WIDTH_SCALE_RANGE);
            let female = rng.0.next_f32() < 0.5;
            let variant = (rng.0.next_f32() * TINTS.len() as f32) as usize;
            let yaw = yaw_of((second - pos).normalize_or(Vec2::NEG_Y));
            let entity = commands
                .spawn((
                    Name::new("Pedestrian"),
                    Health::full(PED_HP),
                    Ped {
                        state: State::Walk,
                        speed: range(&mut rng, WALK_RANGE),
                        scale,
                        width_scale,
                        female,
                        variant,
                        animation_phase: (rng.0.next_f32() * 3.0) as u8,
                        path,
                        idx: 1,
                        seg,
                        yaw,
                        lean: 0.0,
                        fall_pitch: 0.0,
                        anim: Anim::Walk,
                    },
                    ped_transform(pos, 0.0, yaw),
                ))
                .id();
            let detailed = to.length() <= DETAIL_DISTANCE;
            let model = spawn_ped_visual(
                &mut commands,
                entity,
                detailed,
                female,
                scale,
                width_scale,
                &characters,
                &crowd,
            );
            let shadow = spawn_contact_shadow(&mut commands, entity, &crowd);
            let umbrella =
                spawn_umbrella(&mut commands, entity, MODEL_UNITS * scale, variant, &crowd);
            commands.entity(entity).insert(PedVisual {
                model,
                shadow,
                umbrella,
                detailed,
            });
            spawned += 1;
        }
        if spawned > 0 {
            break;
        }
    }
}

/// Scène chargée : relie le rig aux clips externes et applique une teinte de costume réutilisable.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn start_animation(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    peds: Query<&Ped>,
    anims: Res<PedAnims>,
    mut tints: ResMut<PedTints>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    meshes: Query<&MeshMaterial3d<StandardMaterial>>,
) {
    let owner = parents
        .get(ready.entity)
        .map_or(ready.entity, ChildOf::parent);
    let pick = peds
        .get(owner)
        .map_or(0, |ped| ped.variant.min(TINTS.len() - 1));
    let phase = peds
        .get(owner)
        .map_or(0.0, |ped| f32::from(ped.animation_phase) / 3.0);
    for e in children.iter_descendants(ready.entity) {
        let Ok(name) = names.get(e) else { continue };
        if !(name.as_str().starts_with("Superhero") || name.as_str().starts_with("SuperHero")) {
            continue;
        }
        let Ok(MeshMaterial3d(original)) = meshes.get(e) else {
            continue;
        };
        let key = (original.id(), pick);
        let material = if let Some(handle) = tints.0.get(&key) {
            handle.clone()
        } else if let Some(base) = materials.get(original).cloned() {
            let mut variant = base;
            let alpha = variant.base_color.alpha();
            let [r, g, b] = TINTS[pick];
            variant.base_color = Color::srgba(r, g, b, alpha);
            let handle = materials.add(variant);
            tints.0.insert(key, handle.clone());
            handle
        } else {
            warn!("Matériau de piéton absent après le chargement de la scène");
            continue;
        };
        commands.entity(e).insert(MeshMaterial3d(material));
    }
    let Some(animator) =
        character::add_animation_targets(ready.entity, &mut commands, &children, &names)
    else {
        error!("Impossible de trouver le squelette Armature d’un piéton");
        return;
    };
    commands.entity(animator).insert((
        AnimationGraphHandle(anims.graph.clone()),
        AnimationTransitions::new(),
        PedAnimator(owner),
    ));
    procedural::attach(
        ready.entity,
        owner,
        animator,
        phase,
        &mut commands,
        &children,
        &names,
    );
}

/// Véhicules en mouvement : position, avant, vitesse vectorielle, et conduit par le joueur.
type Movers<'w, 's> = Query<'w, 's, (&'static Transform, &'static LinearVelocity, Has<DrivenBy>)>;

/// Un piéton qui marche regarde les véhicules : il fuit celui qui fonce sur lui, et il est
/// renversé s'il se fait toucher (crime si c'est le joueur qui conduit).
fn react_to_vehicles(
    mut peds: Query<(&Transform, &mut Ped)>,
    cars: Movers,
    mut rng: ResMut<GameRng>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    let movers: Vec<(Vec2, Vec2, Vec2, bool)> = cars
        .iter()
        .filter_map(|(tf, vel, driven)| {
            let v = Vec2::new(vel.0.x, vel.0.z);
            let f = tf.forward();
            (v.length() > HIT_MIN_SPEED).then(|| {
                (
                    Vec2::new(tf.translation.x, tf.translation.z),
                    Vec2::new(f.x, f.z).normalize_or(v.normalize_or(Vec2::X)),
                    v,
                    driven,
                )
            })
        })
        .collect();
    if movers.is_empty() {
        return;
    }
    for (tf, mut ped) in &mut peds {
        if !matches!(ped.state, State::Walk | State::Flee { .. }) {
            continue;
        }
        let pos = Vec2::new(tf.translation.x, tf.translation.z);
        for &(car, fwd, vel, driven) in &movers {
            if struck(car, fwd, CAR_HALF_LEN, CAR_HALF_WID, pos, PED_RADIUS) {
                ped.state = State::Flying {
                    vel: launch_velocity(vel),
                    t: 0.0,
                };
                if driven {
                    crimes.write(CrimeCommitted {
                        kind: CrimeKind::RunOver,
                        pos: tf.translation,
                        alarm: false,
                    });
                }
                break;
            }
            if matches!(ped.state, State::Walk)
                && should_flee(car, vel, pos, FLEE_MIN_CAR_SPEED, FLEE_RANGE)
            {
                ped.state = State::Flee {
                    dir: flee_dir(car, vel, pos),
                    left: flee_duration(&mut rng),
                };
            }
        }
    }
}

/// Coups reçus (P41) : un piéton blessé s'enfuit, à 0 PV il tombe sur place, poussé par le coup.
fn ped_damage(
    mut hits: MessageReader<Damage>,
    mut peds: Query<(&mut Transform, &mut Ped, &mut Health)>,
    mut rng: ResMut<GameRng>,
) {
    for hit in hits.read() {
        let Ok((mut tf, mut ped, mut health)) = peds.get_mut(hit.target) else {
            continue;
        };
        if matches!(ped.state, State::Down { .. } | State::Flying { .. }) {
            continue;
        }
        health.hp = crate::combat::rules::after_hit(health.hp, hit.amount);
        if health.hp <= 0.0 {
            tf.translation.x += hit.dir.x * KNOCK_BACK;
            tf.translation.z += hit.dir.y * KNOCK_BACK;
            let dir = if hit.dir == Vec2::ZERO {
                Vec2::NEG_Y
            } else {
                hit.dir.normalize()
            };
            ped.yaw = yaw_of(dir);
            ped.lean = 0.0;
            ped.fall_pitch = -0.9;
            ped.state = State::Down { left: DOWN_TIME };
        } else {
            ped.state = State::Flee {
                dir: if hit.dir == Vec2::ZERO {
                    Vec2::X
                } else {
                    hit.dir
                },
                left: flee_duration(&mut rng),
            };
        }
    }
}

/// Un coup de feu (le joueur, la police, une explosion) fait fuir les piétons qui l'entendent.
fn flee_gunshots(
    mut shots: MessageReader<GunShot>,
    mut peds: Query<(&Transform, &mut Ped)>,
    mut rng: ResMut<GameRng>,
) {
    for shot in shots.read() {
        let at = Vec2::new(shot.pos.x, shot.pos.z);
        for (tf, mut ped) in &mut peds {
            if !matches!(ped.state, State::Walk | State::Flee { .. }) {
                continue;
            }
            let pos = Vec2::new(tf.translation.x, tf.translation.z);
            if let Some(dir) = gunshot_flee(at, pos, SHOT_HEARING) {
                ped.state = State::Flee {
                    dir,
                    left: flee_duration(&mut rng),
                };
            }
        }
    }
}

fn flee_duration(rng: &mut GameRng) -> f32 {
    rules::flee_duration(rng.0.next_f32())
}

/// Tronçon suivant, tiré parmi ceux qui commencent ou finissent près de `pos` (de préférence pas
/// celui qu'on vient de finir : on évite les demi-tours).
fn next_path(
    walks: &Sidewalks,
    pos: Vec2,
    from: Option<usize>,
    rng: &mut GameRng,
) -> Option<(usize, Vec<Vec2>)> {
    let mut near = walks.ends.near(&walks.segs, pos, LINK_RADIUS);
    // Hors de portée de tout tronçon (après une fuite) : on élargit.
    if near.is_empty() {
        near = walks.ends.near(&walks.segs, pos, LINK_RADIUS * 3.0);
    }
    let others: Vec<_> = near.iter().filter(|(i, _, _)| Some(*i) != from).collect();
    let pool: Vec<_> = if others.is_empty() {
        near.iter().collect()
    } else {
        others
    };
    let &(i, start, _) =
        *pool.get((rng.0.next_f32() * pool.len() as f32) as usize % pool.len().max(1))?;
    Some((i, route_onto(pos, &walks.segs[i], start)))
}

/// Marche, fuite, vol plané et gisant.
fn move_peds(
    time: Res<Time>,
    walks: Option<Res<Sidewalks>>,
    map: Res<MapData>,
    lights: Res<TrafficLights>,
    mut rng: ResMut<GameRng>,
    mut peds: Query<(&mut Transform, &mut Ped)>,
) {
    let Some(walks) = walks else { return };
    let dt = time.delta_secs();
    for (mut tf, mut ped) in &mut peds {
        let pos = Vec2::new(tf.translation.x, tf.translation.z);
        match ped.state {
            State::Walk => {
                let Some(&target) = ped.path.get(ped.idx) else {
                    // Fin du trajet : on prend la suite.
                    if let Some((seg, path)) = next_path(&walks, pos, Some(ped.seg), &mut rng) {
                        ped.seg = seg;
                        ped.path = path;
                        ped.idx = 1;
                    } else {
                        ped.path = vec![pos];
                        ped.idx = 1;
                        ped.state = State::Down { left: 0.0 };
                    }
                    continue;
                };
                let waiting = map.0.crossings.iter().any(|crossing| {
                    map.0
                        .traffic_signals
                        .iter()
                        .any(|signal| signal.node == crossing.node)
                        && Vec2::from(crossing.pos).distance(pos) <= 5.5
                        && Vec2::from(crossing.pos).distance(target) <= 5.5
                        && rules::should_wait_at_crossing(
                            lights.phase(crossing.node, 0),
                            lights.phase(crossing.node, 1),
                        )
                });
                if waiting {
                    settle_lean(&mut ped, dt);
                    continue;
                }
                let to = target - pos;
                let step = ped.speed * dt;
                let dir = to.normalize_or_zero();
                let new = if to.length() <= step {
                    ped.idx += 1;
                    target
                } else {
                    pos + dir * step
                };
                if dir != Vec2::ZERO {
                    turn_ped(&mut ped, yaw_of(dir), TURN_RATE, dt);
                } else {
                    settle_lean(&mut ped, dt);
                }
                *tf = ped_transform(new, 0.0, ped.yaw);
            }
            State::Flee { dir, left } => {
                let new = pos + dir * FLEE_SPEED * dt;
                turn_ped(&mut ped, yaw_of(dir), TURN_RATE * 2.0, dt);
                *tf = ped_transform(new, 0.0, ped.yaw);
                if left - dt <= 0.0 {
                    // Calmé : on reprend un trottoir à proximité.
                    match next_path(&walks, new, None, &mut rng) {
                        Some((seg, path)) => {
                            ped.seg = seg;
                            ped.path = path;
                            ped.idx = 1;
                            ped.state = State::Walk;
                        }
                        None => ped.state = State::Down { left: 0.0 },
                    }
                } else {
                    ped.state = State::Flee {
                        dir,
                        left: left - dt,
                    };
                }
            }
            State::Flying { vel, t } => {
                let t = t + dt;
                let new = pos + vel * dt;
                let vel = vel * (1.0 - (LAUNCH_DRAG * dt).min(1.0));
                let y = launch_height(t, LAUNCH_UP, LAUNCH_GRAVITY);
                let dir = vel.normalize_or_zero();
                if dir != Vec2::ZERO {
                    ped.yaw = yaw_of(dir);
                    ped.fall_pitch = -0.9;
                }
                *tf = ped_transform(new, y, ped.yaw);
                ped.state = if y <= 0.0 && t > 0.1 {
                    State::Down { left: DOWN_TIME }
                } else {
                    State::Flying { vel, t }
                };
            }
            State::Down { left } => {
                ped.state = State::Down { left: left - dt };
            }
        }
    }
}

fn turn_ped(ped: &mut Ped, target: f32, rate: f32, dt: f32) {
    let previous = ped.yaw;
    ped.yaw = crate::player::logic::ease_angle(previous, target, rate, dt);
    let delta = (ped.yaw - previous + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    let target_lean = (-delta / dt.max(0.001) * 0.025).clamp(-0.22, 0.22);
    ped.lean += (target_lean - ped.lean) * (1.0 - (-8.0 * dt).exp());
}

fn settle_lean(ped: &mut Ped, dt: f32) {
    ped.lean += (0.0 - ped.lean) * (1.0 - (-8.0 * dt).exp());
}

fn orient_ped_visuals(peds: Query<(&Ped, &PedVisual)>, mut transforms: Query<&mut Transform>) {
    for (ped, visual) in &peds {
        let Ok(mut transform) = transforms.get_mut(visual.model) else {
            continue;
        };
        transform.rotation = Quat::from_rotation_z(ped.lean)
            * Quat::from_rotation_x(ped.fall_pitch)
            * character::MODEL_FACING;
    }
}

/// Allure jouée selon l'état, et cadence de lecture calée sur la vitesse pour ne pas glisser.
fn animate_peds(
    anims: Option<Res<PedAnims>>,
    mut peds: Query<(&Transform, &mut Ped)>,
    player_transform: Single<&Transform, With<Player>>,
    mut animators: Query<(
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &PedAnimator,
        Option<&mut ProceduralLegs>,
    )>,
    mut frame: Local<u32>,
) {
    let Some(anims) = anims else { return };
    let current_frame = *frame;
    *frame = current_frame.wrapping_add(1);
    for (mut anim_player, mut transitions, link, legs) in &mut animators {
        let Ok((transform, mut ped)) = peds.get_mut(link.0) else {
            continue;
        };
        if let Some(mut legs) = legs {
            match ped.state {
                State::Walk => {
                    legs.speed = ped.speed;
                    legs.stride_distance = 4.0 * ped.scale * 0.866;
                    legs.airborne = false;
                }
                State::Flee { .. } => {
                    legs.speed = FLEE_SPEED;
                    legs.stride_distance = 4.0 * ped.scale * 0.866;
                    legs.airborne = false;
                }
                State::Flying { .. } | State::Down { .. } => {
                    legs.speed = 0.0;
                    legs.airborne = true;
                }
            }
            legs.torso_pitch = 0.0;
        }
        let distance = transform.translation.distance(player_transform.translation);
        let cadence = if distance <= ANIMATION_STEP_1 {
            1
        } else if distance <= ANIMATION_STEP_2 {
            2
        } else {
            3
        };
        if current_frame.wrapping_add(u32::from(ped.animation_phase)) % cadence != 0 {
            anim_player.pause_all();
            continue;
        }
        anim_player.resume_all();
        let want = match ped.state {
            State::Walk => Anim::Walk,
            State::Flee { .. } => Anim::Run,
            State::Flying { .. } | State::Down { .. } => Anim::Die,
        };
        let node = anims.node(want);
        if want != ped.anim || anim_player.animation(node).is_none() {
            let a = transitions.play(&mut anim_player, node, ANIM_BLEND);
            if want != Anim::Die {
                a.repeat().seek_to(f32::from(ped.animation_phase) * 0.2);
            }
            ped.anim = want;
        }
        // Pieds posés : un cycle balaie 4·L·sin(θ)/T mètres (voir `player`), L = jambe × échelle.
        let rate = match want {
            Anim::Walk => ped.speed / (4.0 * ped.scale * 0.866 / 1.333_333_4),
            Anim::Run => FLEE_SPEED / (4.0 * ped.scale * 0.866 / 0.933_333_34),
            Anim::Die => 1.0,
        };
        if let Some(active) = anim_player.animation_mut(anims.node(want)) {
            active.set_speed(rate);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monde minimal : un piéton en (10, 0) qui marche, une voiture qui roule vers lui.
    fn world(car_x: f32, speed: f32, driven: bool) -> (App, Entity) {
        let mut app = App::new();
        app.add_message::<CrimeCommitted>()
            .insert_resource(GameRng(mapgen::rng::XorShift64::new(7)))
            .add_systems(Update, react_to_vehicles);
        let ped = app
            .world_mut()
            .spawn((
                Transform::from_xyz(10.0, 0.0, 0.0),
                Ped {
                    state: State::Walk,
                    speed: 1.4,
                    scale: 0.65,
                    width_scale: 1.0,
                    female: false,
                    variant: 0,
                    animation_phase: 0,
                    path: Vec::new(),
                    idx: 0,
                    seg: 0,
                    yaw: 0.0,
                    lean: 0.0,
                    fall_pitch: 0.0,
                    anim: Anim::Walk,
                },
            ))
            .id();
        // Un cube tourné vers +X : `forward()` = -Z local, donc lacet de -90°.
        let car = app
            .world_mut()
            .spawn((
                Transform::from_xyz(car_x, 0.0, 0.0)
                    .with_rotation(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2)),
                LinearVelocity(Vec3::new(speed, 0.0, 0.0)),
            ))
            .id();
        if driven {
            app.world_mut().entity_mut(car).insert(DrivenBy(ped));
        }
        (app, ped)
    }

    fn crimes(app: &mut App) -> usize {
        app.world_mut()
            .resource_mut::<Messages<CrimeCommitted>>()
            .drain()
            .filter(|c| c.kind == CrimeKind::RunOver)
            .count()
    }

    #[test]
    fn fast_car_far_away_scares_the_pedestrian_without_hitting() {
        let (mut app, ped) = world(-5.0, 12.0, true);
        app.update();
        assert!(matches!(
            app.world().get::<Ped>(ped).unwrap().state,
            State::Flee { .. }
        ));
        assert_eq!(crimes(&mut app), 0);
    }

    #[test]
    fn car_driven_by_the_player_runs_a_pedestrian_over() {
        let (mut app, ped) = world(8.5, 12.0, true);
        app.update();
        assert!(matches!(
            app.world().get::<Ped>(ped).unwrap().state,
            State::Flying { .. }
        ));
        assert_eq!(crimes(&mut app), 1);
    }

    #[test]
    fn traffic_hit_is_not_a_crime_and_slow_cars_are_harmless() {
        let (mut app, ped) = world(8.5, 12.0, false);
        app.update();
        assert!(matches!(
            app.world().get::<Ped>(ped).unwrap().state,
            State::Flying { .. }
        ));
        assert_eq!(crimes(&mut app), 0);
        let (mut slow, ped) = world(8.5, 1.0, true);
        slow.update();
        assert_eq!(slow.world().get::<Ped>(ped).unwrap().state, State::Walk);
    }

    /// Un coup fait fuir le piéton, un second le met à terre (à 0 PV, poussé dans le sens du coup).
    #[test]
    fn punches_scare_then_knock_down() {
        let mut app = App::new();
        app.add_message::<Damage>()
            .insert_resource(GameRng(mapgen::rng::XorShift64::new(7)))
            .add_systems(Update, ped_damage);
        let ped = app
            .world_mut()
            .spawn((
                Transform::from_xyz(0.0, 0.0, 0.0),
                Health::full(PED_HP),
                Ped {
                    state: State::Walk,
                    speed: 1.4,
                    scale: 0.65,
                    width_scale: 1.0,
                    female: false,
                    variant: 0,
                    animation_phase: 0,
                    path: Vec::new(),
                    idx: 0,
                    seg: 0,
                    yaw: 0.0,
                    lean: 0.0,
                    fall_pitch: 0.0,
                    anim: Anim::Walk,
                },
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
        let state = app.world().get::<Ped>(ped).expect("piéton").state;
        assert!(matches!(state, State::Flee { .. }), "{state:?}");
        hit(&mut app);
        let state = app.world().get::<Ped>(ped).expect("piéton").state;
        assert!(matches!(state, State::Down { .. }), "{state:?}");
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
            .add_systems(Update, flee_gunshots);
        let spawn = |app: &mut App, x: f32| {
            app.world_mut()
                .spawn((
                    Transform::from_xyz(x, 0.0, 0.0),
                    Ped {
                        state: State::Walk,
                        speed: 1.4,
                        scale: 0.65,
                        width_scale: 1.0,
                        female: false,
                        variant: 0,
                        animation_phase: 0,
                        path: Vec::new(),
                        idx: 0,
                        seg: 0,
                        yaw: 0.0,
                        lean: 0.0,
                        fall_pitch: 0.0,
                        anim: Anim::Walk,
                    },
                ))
                .id()
        };
        let (near, far) = (spawn(&mut app, 20.0), spawn(&mut app, 200.0));
        app.world_mut().write_message(GunShot { pos: Vec3::ZERO });
        app.update();
        let state = |app: &App, e: Entity| app.world().get::<Ped>(e).expect("piéton").state;
        assert!(matches!(state(&app, near), State::Flee { dir, .. } if dir.x > 0.9));
        assert_eq!(state(&app, far), State::Walk);
    }
}
