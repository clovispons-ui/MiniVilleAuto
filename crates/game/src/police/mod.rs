//! Police : niveau de recherche (`rules`), ligne de vue, collision avec la police,
//! apparition et poursuite (`ai`), arrestation et déblocage de l'IA. Avec la feature `dev`, F4 pose une voiture de police immobile
//! devant le joueur et F2 dessine le chemin de chaque police.

pub mod ai;
mod air;
mod livery;
mod officers;
mod roadblock;
pub mod rules;

pub(crate) use officers::{OfficerAssets, bench_squad};

use avian3d::prelude::*;
use bevy::prelude::*;
use mapgen::parking::{ParkingSpot, overlaps_building};

use crate::core::{
    AppState, CrimeCommitted, CrimeKind, DrivenBy, GameLayer, GameRng, GameSet, MapData, Player,
    PlayerBusted, Police, RoadGraph, VehicleHealth, VehicleInput, WantedLevel,
};
#[cfg(feature = "dev")]
use crate::input::Action;
use crate::vehicle::VehicleTuning;
use crate::vehicle::model::POLICE as MODEL;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Portée de la vue d'une police (m) : témoin d'un vol et « en vue » pour la recherche.
const SIGHT_RANGE: f32 = 60.0;
/// Hauteur des yeux et de la cible du rayon de vue (m).
const EYE_HEIGHT: f32 = 1.0;
/// Délai minimal entre deux collisions comptées avec la même police (s) : un choc qui rebondit
/// ne doit compter qu'une fois.
const RAM_COOLDOWN: f32 = 2.0;
/// Le joueur n'est fautif d'un choc que s'il fonce vers la police à plus de cette vitesse (m/s).
const RAM_MIN_SPEED: f32 = 2.0;

/// Apparition : distance au joueur (m), angle minimal avec la vue de la caméra, délai entre deux
/// apparitions (s), écart minimal avec une autre police (m), distance aux bords de la map (m).
const SPAWN_RANGE: (f32, f32) = (120.0, 220.0);
const SPAWN_MIN_ANGLE_DEG: f32 = 100.0;
const SPAWN_INTERVAL: f32 = 1.0;
const SPAWN_CLEARANCE: f32 = 10.0;
const SPAWN_EDGE_MARGIN: f32 = 3.0;
/// Disparition quand le niveau vaut 0 : plus loin que cette distance (m) et hors de vue.
const DESPAWN_DIST: f32 = 150.0;
/// Hors du champ de la caméra au-delà de cet angle avec sa direction de vue (°).
const VIEW_HALF_ANGLE_DEG: f32 = 60.0;

/// Poursuite : recalcul du chemin A* (s), visée devant soi sur le chemin (m), visée lointaine
/// pour freiner avant un virage (m, plus 1 s de trajet), poursuite directe (m), anticipation (s).
const REPATH_SECS: f32 = 1.5;
const AIM_AHEAD: f32 = 8.0;
const BRAKE_LOOKAHEAD: f32 = 10.0;
const DIRECT_RANGE: f32 = 40.0;
const LEAD_SECS: f32 = 0.5;

/// Fondu au noir entre l'arrestation et la réapparition au commissariat (s).
pub const BUST_FADE_SECS: f32 = 1.0;
/// Une police bloquée depuis plus de `TELEPORT_AFTER` (s) et hors de vue saute plus loin sur
/// son chemin.
const TELEPORT_AFTER: f32 = 10.0;
/// Saut minimal (m) : assez loin pour quitter le coin où elle était coincée.
const TELEPORT_MIN_DIST: f32 = 12.0;

/// Voiture de police : dimensions (m), gyrophare (taille d'un feu, fréquence en Hz).
const POLICE_SIZE: Vec3 = MODEL.size();
const LIGHT_SIZE: Vec3 = Vec3::new(0.5, 0.2, 0.3);
/// Bandeau « POLICE » sur chaque flanc : longueur (m), hauteur du centre (au-dessus du centre du corps).
const LABEL_LEN: f32 = 1.6;
const LABEL_Y: f32 = 0.05;
const LIGHT_BLINK_HZ: f32 = 2.0;

pub struct PolicePlugin;

impl Plugin for PolicePlugin {
    fn build(&self, app: &mut App) {
        officers::plugin(app);
        air::plugin(app);
        roadblock::plugin(app);
        app.register_type::<Police>()
            .init_resource::<Arrest>()
            .init_resource::<SearchZone>()
            .add_systems(OnEnter(AppState::Playing), setup_police_assets)
            .add_systems(
                Update,
                ram_police
                    .in_set(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (
                    on_crimes,
                    update_wanted,
                    spawn_police,
                    despawn_police,
                    chase,
                    arrest,
                    blink_lights,
                )
                    .chain()
                    .in_set(GameSet::Ai)
                    .run_if(in_state(AppState::Playing)),
            );
        #[cfg(feature = "dev")]
        app.add_systems(
            Update,
            spawn_test_police
                .in_set(GameSet::Input)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            draw_police_paths
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
    }
}

/// Police conduite par l'IA (les polices F4 n'en ont pas) : chemin suivi et prochain recalcul.
#[derive(Component, Debug, Default)]
pub struct PoliceAi {
    /// Polyligne `(x, z)` du chemin A*, terminée par la position du joueur.
    path: Vec<Vec2>,
    /// Temps avant le prochain calcul du chemin (s).
    repath_in: f32,
    /// Déblocage : marche arrière, temps bloquée.
    stuck: ai::Stuck,
}

/// Arrestation en cours : temps restant (s) avant la réapparition, pendant le fondu au noir.
/// Le HUD le lit pour assombrir l'écran.
#[derive(Resource, Debug, Default)]
pub struct Arrest(pub Option<f32>);

/// Zone de recherche (P44), pour la minimap : tant qu'aucune police ne voit le joueur, un cercle
/// autour de sa dernière position connue, qui grandit avec le temps passé caché.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct SearchZone {
    /// Dernière position où une police l'a vu.
    last_seen: Option<Vec2>,
    /// Centre (`[x, z]`) et rayon (m) à dessiner, `None` s'il est en vue ou sans recherche.
    pub zone: Option<([f32; 2], f32)>,
}

/// Feu du gyrophare : `true` = rouge, `false` = bleu.
#[derive(Component)]
struct LightBar(bool);

/// Mesh et matériaux partagés par toutes les voitures de police.
#[derive(Resource)]
struct PoliceAssets {
    scene: Handle<WorldAsset>,
    label: Handle<Mesh>,
    label_mat: Handle<StandardMaterial>,
    light: Handle<Mesh>,
    red: Handle<StandardMaterial>,
    blue: Handle<StandardMaterial>,
}

/// Ce que lit la police sur une voiture conduite : conducteur, position, vitesse.
type DrivenCar = (
    &'static DrivenBy,
    &'static Transform,
    &'static LinearVelocity,
);

/// Ce que la police cherche, position et vitesse : la voiture conduite par le joueur, sinon le
/// joueur à pied (caché dans sa voiture, son `Transform` reste figé là où il est monté).
fn target_state(
    player: (Entity, &Transform, &LinearVelocity),
    cars: &Query<DrivenCar>,
) -> (Vec3, Vec3) {
    cars.iter()
        .find(|(d, ..)| d.0 == player.0)
        .map_or((player.1.translation, player.2.0), |(_, t, v)| {
            (t.translation, v.0)
        })
}

fn xz(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// Vrai si aucun bâtiment (ni mur invisible des bords, même couche) ne coupe le segment.
fn line_clear(spatial: &SpatialQuery, from: Vec3, to: Vec3) -> bool {
    let (a, b) = (from.with_y(EYE_HEIGHT), to.with_y(EYE_HEIGHT));
    let Ok(dir) = Dir3::new(b - a) else {
        return true; // même point
    };
    let filter = SpatialQueryFilter::from_mask(GameLayer::Building);
    spatial
        .cast_ray(a, dir, a.distance(b), true, &filter)
        .is_none()
}

/// Vrai si `to` est à moins de `SIGHT_RANGE` de `from` sans bâtiment entre les deux.
pub(crate) fn sees(spatial: &SpatialQuery, from: Vec3, to: Vec3) -> bool {
    from.with_y(0.0).distance(to.with_y(0.0)) <= SIGHT_RANGE && line_clear(spatial, from, to)
}

/// Percuter une police avec la voiture du joueur → `CrimeCommitted(PoliceCollision)`.
#[allow(clippy::too_many_arguments)]
fn ram_police(
    time: Res<Time>,
    mut hits: MessageReader<CollisionStart>,
    player: Single<Entity, With<Player>>,
    driven: Query<DrivenCar>,
    driven_vel: Query<(Entity, &LinearVelocity), With<DrivenBy>>,
    police: Query<(Entity, &Transform, Option<&LinearVelocity>), With<Police>>,
    mut last: Local<Vec<(Entity, f32)>>,
    mut before: Local<Vec<(Entity, Vec2)>>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    // Au moment du message, la physique a déjà annulé les vitesses du choc : on juge la faute
    // avec celles de l'image précédente (`before`), remplies à la fin du système.
    let vel_before = |e: Entity, now: Vec2| {
        before
            .iter()
            .find(|(b, _)| *b == e)
            .map_or(now, |(_, v)| *v)
    };
    let now = time.elapsed_secs();
    last.retain(|(_, t)| now - t < RAM_COOLDOWN);
    for hit in hits.read() {
        let a = hit.body1.unwrap_or(hit.collider1);
        let b = hit.body2.unwrap_or(hit.collider2);
        let (cop, car) = if police.contains(a) { (a, b) } else { (b, a) };
        if !police.contains(cop) || last.iter().any(|(e, _)| *e == cop) {
            continue;
        }
        let Ok((driver, tf, vel)) = driven.get(car) else {
            continue;
        };
        let Ok((_, cop_tf, cop_vel)) = police.get(cop) else {
            continue;
        };
        let cop_vel = cop_vel.map_or(Vec2::ZERO, |v| xz(v.0));
        let fault = ai::player_at_fault(
            xz(tf.translation),
            vel_before(car, xz(vel.0)),
            xz(cop_tf.translation),
            vel_before(cop, cop_vel),
            RAM_MIN_SPEED,
        );
        if driver.0 != *player || !fault {
            continue;
        }
        last.push((cop, now));
        crimes.write(CrimeCommitted {
            kind: CrimeKind::PoliceCollision,
            pos: tf.translation,
            alarm: false,
        });
        info!("crime: PoliceCollision");
    }
    before.clear();
    before.extend(
        police
            .iter()
            .map(|(e, _, v)| (e, v.map_or(Vec2::ZERO, |v| xz(v.0)))),
    );
    before.extend(driven_vel.iter().map(|(e, v)| (e, xz(v.0))));
}

/// Applique les crimes de l'image au niveau de recherche. Témoin : une police qui voit le lieu.
fn on_crimes(
    mut crimes: MessageReader<CrimeCommitted>,
    cops: Query<&Transform, With<Police>>,
    spatial: SpatialQuery,
    mut wanted: ResMut<WantedLevel>,
) {
    for c in crimes.read() {
        let police_saw = cops.iter().any(|t| sees(&spatial, t.translation, c.pos));
        let before = wanted.stars;
        *wanted = rules::apply_crime(*wanted, c.kind, c.alarm, police_saw);
        info!(
            "{:?} (alarme {}, vu par la police {police_saw}) : recherche {before} → {}",
            c.kind, c.alarm, wanted.stars
        );
    }
}

/// Fait vivre le niveau : monte en vue d'une police, redescend hors de vue.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn update_wanted(
    time: Res<Time>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    cops: Query<&Transform, With<Police>>,
    helis: Query<&Transform, With<air::Helicopter>>,
    spatial: SpatialQuery,
    mut wanted: ResMut<WantedLevel>,
    mut zone: ResMut<SearchZone>,
) {
    if wanted.stars == 0 {
        *zone = SearchZone::default();
        return;
    }
    let (target, _) = target_state(*player, &cars);
    // L'hélicoptère voit à travers les bâtiments, mais pas loin.
    let seen = cops.iter().any(|t| sees(&spatial, t.translation, target))
        || helis
            .iter()
            .any(|t| xz(t.translation).distance(xz(target)) <= air::SIGHT);
    let before = wanted.stars;
    *wanted = rules::tick(*wanted, time.delta_secs(), seen);
    let last = *zone.last_seen.get_or_insert(xz(target));
    if seen {
        zone.last_seen = Some(xz(target));
        zone.zone = None;
    } else {
        zone.zone = Some((last.into(), rules::search_radius(wanted.seen_timer)));
    }
    if wanted.stars != before {
        info!("recherche : {before} → {}", wanted.stars);
    }
}

/// Modèle, bandeau et matériaux de la police, créés une fois. Les feux sont émissifs (pas de vraie lumière).
fn setup_police_assets(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut light = |c: LinearRgba| {
        materials.add(StandardMaterial {
            base_color: Color::from(c),
            emissive: c * 4.0,
            unlit: true,
            ..default()
        })
    };
    let (red, blue) = (light(LinearRgba::RED), light(LinearRgba::BLUE));
    commands.insert_resource(PoliceAssets {
        scene: server.load(GltfAssetLabel::Scene(0).from_asset(MODEL.path)),
        label: meshes.add(Rectangle::new(
            LABEL_LEN,
            LABEL_LEN * livery::HEIGHT as f32 / livery::WIDTH as f32,
        )),
        label_mat: materials.add(StandardMaterial {
            base_color_texture: Some(images.add(label_image())),
            ..default()
        }),
        light: meshes.add(Cuboid::from_size(LIGHT_SIZE)),
        red,
        blue,
    });
}

/// Texture du bandeau « POLICE », en pixels nets (filtrage au plus proche).
fn label_image() -> Image {
    let mut image = Image::new(
        Extent3d {
            width: livery::WIDTH,
            height: livery::HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        livery::label_pixels(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    image
}

/// Corps rigide d'une voiture de police : comme une voiture du joueur (voir
/// `vehicle::car_physics`), mais sur la couche `Police`, et elle signale ses chocs.
fn police_physics() -> impl Bundle {
    (
        RigidBody::Dynamic,
        Collider::cuboid(POLICE_SIZE.x, POLICE_SIZE.y, POLICE_SIZE.z),
        CollisionLayers::new(
            GameLayer::Police,
            [
                GameLayer::Building,
                GameLayer::Vehicle,
                GameLayer::Player,
                GameLayer::Police,
            ],
        ),
        LockedAxes::new()
            .lock_translation_y()
            .lock_rotation_x()
            .lock_rotation_z(),
        GravityScale(0.0),
        Friction::ZERO,
        Restitution::ZERO,
        SweptCcd::default(),
        TransformInterpolation,
        CollisionEventsEnabled,
    )
}

/// Caisse, gyrophares et bandeaux « POLICE » d'une voiture de police (IA ou barrage).
fn car_parts(assets: &PoliceAssets) -> impl Bundle {
    let light = |red: bool, x: f32| {
        (
            LightBar(red),
            Mesh3d(assets.light.clone()),
            MeshMaterial3d(if red {
                assets.red.clone()
            } else {
                assets.blue.clone()
            }),
            Transform::from_xyz(x, POLICE_SIZE.y / 2.0, 0.0),
        )
    };
    // Un bandeau par flanc, face vers l'extérieur : vu de côté, le texte se lit à l'endroit.
    let label = |side: f32| {
        (
            Mesh3d(assets.label.clone()),
            MeshMaterial3d(assets.label_mat.clone()),
            Transform::from_xyz(side * (POLICE_SIZE.x / 2.0 + 0.01), LABEL_Y, 0.0)
                .with_rotation(Quat::from_rotation_y(side * std::f32::consts::FRAC_PI_2)),
        )
    };
    children![
        (
            WorldAssetRoot(assets.scene.clone()),
            MODEL.local_transform()
        ),
        light(true, -0.3),
        light(false, 0.3),
        label(1.0),
        label(-1.0),
    ]
}

/// Autant de polices IA que d'étoiles : une nouvelle au plus chaque `SPAWN_INTERVAL`, sur un nœud
/// du graphe entre 120 et 220 m, derrière la caméra, relié au nœud du joueur.
#[allow(clippy::too_many_arguments)]
fn spawn_police(
    mut commands: Commands,
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    graph: Res<RoadGraph>,
    map: Res<MapData>,
    assets: Res<PoliceAssets>,
    mut rng: ResMut<GameRng>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    cam: Single<&Transform, With<Camera3d>>,
    cops: Query<(&Transform, &VehicleHealth), With<PoliceAi>>,
    mut wait: Local<f32>,
) {
    *wait -= time.delta_secs();
    // Une voiture détruite ne compte plus : la police en envoie une autre.
    let active = cops.iter().filter(|(_, hp)| hp.hp > 0.0).count();
    if active >= wanted.stars as usize || *wait > 0.0 {
        return;
    }
    *wait = SPAWN_INTERVAL;
    let target = xz(target_state(*player, &cars).0);
    let view = xz(*cam.forward()).normalize_or(Vec2::NEG_Y);
    let nodes: Vec<Vec2> = graph.nodes.iter().map(|&p| Vec2::from(p)).collect();
    let usable = |i: &usize| {
        let n = nodes[*i];
        crate::map::is_playable(&map, n.into(), SPAWN_EDGE_MARGIN)
            && cops
                .iter()
                .all(|(t, _)| xz(t.translation).distance(n) > SPAWN_CLEARANCE)
    };
    let behind = SPAWN_MIN_ANGLE_DEG.to_radians();
    let mut candidates: Vec<usize> =
        ai::spawn_candidates(&nodes, target, view, SPAWN_RANGE, behind)
            .into_iter()
            .filter(usable)
            .collect();
    if candidates.is_empty() {
        // Dos au bord de la map : rien derrière la caméra, on accepte toutes les directions.
        candidates = ai::spawn_candidates(&nodes, target, view, SPAWN_RANGE, 0.0)
            .into_iter()
            .filter(usable)
            .collect();
    }
    let Some(goal) = graph.nearest_node(target.into()) else {
        return;
    };
    // Tirage au hasard ; on écarte les nœuds d'une autre composante du graphe (jamais arrivés).
    // shortcut: un A* par essai ; à remplacer par les composantes connexes si l'apparition rame.
    while !candidates.is_empty() {
        let k = ((rng.next_f32() * candidates.len() as f32) as usize).min(candidates.len() - 1);
        let node = candidates.swap_remove(k) as u32;
        if graph.astar(node, goal).is_none() {
            continue;
        }
        let pos = nodes[node as usize];
        let dir = ai::spawn_heading(&graph, node, target).unwrap_or(target - pos);
        // Quelques nœuds tombent dans une emprise de bâtiment (murs creux) : la police y
        // serait enfermée.
        let spot = ParkingSpot {
            pos: pos.into(),
            dir: dir.normalize_or(Vec2::NEG_Y).into(),
        };
        let half = [POLICE_SIZE.x / 2.0, POLICE_SIZE.z / 2.0];
        if overlaps_building(&spot, half, &map.buildings) {
            continue;
        }
        let at = Vec3::new(pos.x, POLICE_SIZE.y / 2.0, pos.y);
        commands.spawn((
            Name::new("Police IA"),
            Police,
            PoliceAi::default(),
            VehicleHealth::default(),
            VehicleInput::default(),
            Transform::from_translation(at).looking_to(Vec3::new(dir.x, 0.0, dir.y), Vec3::Y),
            Visibility::default(),
            police_physics(),
            car_parts(&assets),
        ));
        info!(
            "police : apparition au nœud {node} ({:.0}, {:.0}), à {:.0} m",
            pos.x,
            pos.y,
            pos.distance(target)
        );
        return;
    }
}

/// Niveau 0 : les polices IA s'arrêtent, puis disparaissent loin (> 150 m) et hors de vue
/// (hors du champ de la caméra ou derrière un bâtiment).
fn despawn_police(
    mut commands: Commands,
    wanted: Res<WantedLevel>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    cam: Single<&Transform, With<Camera3d>>,
    spatial: SpatialQuery,
    mut cops: Query<(Entity, &Transform, &mut VehicleInput), With<PoliceAi>>,
) {
    if wanted.stars > 0 {
        return;
    }
    let target = target_state(*player, &cars).0;
    let view = xz(*cam.forward()).normalize_or(Vec2::NEG_Y);
    for (cop, tf, mut input) in &mut cops {
        *input = VehicleInput::default();
        let p = tf.translation;
        let off_screen =
            view.angle_to(xz(p - cam.translation)).abs() > VIEW_HALF_ANGLE_DEG.to_radians();
        let far = xz(p).distance(xz(target)) > DESPAWN_DIST;
        if far && (off_screen || !line_clear(&spatial, target, p)) {
            commands.entity(cop).despawn();
            info!("police : disparition ({:.0}, {:.0})", p.x, p.z);
        }
    }
}

/// Poursuite : chemin A* recalculé toutes les 1,5 s et suivi en visant 8 m devant ; de près et
/// en vue, droit sur la position prédite du joueur. L'IA ne remplit que `VehicleInput`.
#[allow(clippy::too_many_arguments)]
fn chase(
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    graph: Res<RoadGraph>,
    tuning: Res<VehicleTuning>,
    spatial: SpatialQuery,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    cam: Single<&Transform, With<Camera3d>>,
    mut cops: Query<(
        Entity,
        &Transform,
        &LinearVelocity,
        &mut VehicleInput,
        &mut PoliceAi,
    )>,
    mut commands: Commands,
) {
    if wanted.stars == 0 {
        return;
    }
    let (target3, vel) = target_state(*player, &cars);
    let target = xz(target3);
    let goal = graph.nearest_node(target.into());
    let view = xz(*cam.forward()).normalize_or(Vec2::NEG_Y);
    let dt = time.delta_secs();
    for (cop, tf, lin, mut input, mut brain) in &mut cops {
        let pos = xz(tf.translation);
        brain.repath_in -= time.delta_secs();
        if brain.repath_in <= 0.0 {
            brain.repath_in = REPATH_SECS;
            let start = graph.nearest_node(pos.into());
            brain.path = start
                .zip(goal)
                .and_then(|(a, b)| graph.astar(a, b))
                .map_or_else(Vec::new, |n| {
                    graph
                        .path_polyline(&n)
                        .into_iter()
                        .map(Vec2::from)
                        .collect()
                });
            if !brain.path.is_empty() {
                brain.path.push(target); // dernier point : le joueur lui-même
            }
        }
        // Le joueur bouge entre deux calculs : le dernier point le suit.
        if let Some(last) = brain.path.last_mut() {
            *last = target;
        }
        let fwd = xz(*tf.forward()).normalize_or(Vec2::NEG_Y);
        let speed = lin.0.dot(*tf.forward());
        let direct = pos.distance(target) < DIRECT_RANGE && sees(&spatial, tf.translation, target3);
        let (near, far) = if direct || brain.path.is_empty() {
            let lead = target + xz(vel) * LEAD_SECS;
            (lead, lead)
        } else {
            let ahead = BRAKE_LOOKAHEAD + speed.max(0.0);
            (
                ai::aim_point(&brain.path, pos, AIM_AHEAD).unwrap_or(target),
                ai::aim_point(&brain.path, pos, ahead).unwrap_or(target),
            )
        };
        let (steer, throttle) = ai::steer_throttle(fwd, pos, speed, tuning.max_speed, near, far);
        brain.stuck = ai::unstick(brain.stuck, dt, speed, throttle);
        *input = if brain.stuck.reverse > 0.0 {
            // Marche arrière, volant inversé : le nez s'écarte de l'obstacle.
            VehicleInput {
                steer: -steer,
                throttle: -1.0,
                handbrake: false,
            }
        } else {
            VehicleInput {
                steer,
                throttle,
                handbrake: false,
            }
        };
        if brain.stuck.blocked < TELEPORT_AFTER {
            continue;
        }
        let p = tf.translation;
        let off_screen =
            view.angle_to(xz(p - cam.translation)).abs() > VIEW_HALF_ANGLE_DEG.to_radians();
        if !off_screen && line_clear(&spatial, target3, p) {
            continue; // le joueur la verrait sauter
        }
        // Premier point du chemin, devant elle, où la voiture tient sans rien toucher.
        let body = Collider::cuboid(POLICE_SIZE.x, POLICE_SIZE.y, POLICE_SIZE.z);
        let filter = SpatialQueryFilter::from_mask([
            GameLayer::Building,
            GameLayer::Vehicle,
            GameLayer::Player,
            GameLayer::Police,
        ])
        .with_excluded_entities([cop]);
        let points = ai::teleport_points(&brain.path, pos, TELEPORT_MIN_DIST);
        let spot = points.iter().enumerate().find_map(|(i, &q)| {
            let next = points.get(i + 1).copied().unwrap_or(target);
            let dir = (next - q).normalize_or(fwd);
            let at = Vec3::new(q.x, p.y, q.y);
            let look =
                Transform::from_translation(at).looking_to(Vec3::new(dir.x, 0.0, dir.y), Vec3::Y);
            spatial
                .shape_intersections(&body, at, look.rotation, &filter)
                .is_empty()
                .then_some(look)
        });
        let Some(look) = spot else {
            continue;
        };
        info!(
            "police : bloquée {:.0} s en ({:.0}, {:.0}), téléportée en ({:.0}, {:.0})",
            brain.stuck.blocked, p.x, p.z, look.translation.x, look.translation.z
        );
        // Comme la touche R : Transform + Position/Rotation pour que la physique suive. Par
        // `commands` : `SpatialQuery` lit déjà `Position` et `Rotation` dans ce système.
        commands.entity(cop).insert((
            look,
            Position(look.translation),
            Rotation(look.rotation),
            LinearVelocity::ZERO,
        ));
        brain.stuck = ai::Stuck::default();
        brain.repath_in = 0.0;
    }
}

/// Arrestation (règles : `rules::arrest_step`) : lance un fondu au noir de `BUST_FADE_SECS`,
/// puis supprime les polices, remet les étoiles à 0 et envoie `PlayerBusted`.
#[allow(clippy::too_many_arguments)]
fn arrest(
    mut commands: Commands,
    time: Res<Time>,
    mut state: ResMut<Arrest>,
    mut wanted: ResMut<WantedLevel>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    cops: Query<(Entity, &Transform), With<Police>>,
    mut timer: Local<f32>,
    mut busted: MessageWriter<PlayerBusted>,
) {
    let dt = time.delta_secs();
    if let Some(left) = state.0 {
        state.0 = Some(left - dt).filter(|l| *l > 0.0);
        if state.0.is_none() {
            *wanted = WantedLevel::default();
            for (cop, _) in &cops {
                commands.entity(cop).despawn();
            }
            busted.write(PlayerBusted);
            info!("arrestation : retour au commissariat");
        }
        return;
    }
    if wanted.stars == 0 {
        *timer = 0.0;
        return;
    }
    let car_speed = cars
        .iter()
        .find(|(d, ..)| d.0 == player.0)
        .map(|(.., v)| xz(v.0).length());
    let target = xz(target_state(*player, &cars).0);
    let cop_dist = cops
        .iter()
        .map(|(_, t)| xz(t.translation).distance(target))
        .fold(f32::INFINITY, f32::min);
    let (t, caught) = rules::arrest_step(*timer, dt, car_speed, cop_dist);
    *timer = t;
    if caught {
        *timer = 0.0;
        state.0 = Some(BUST_FADE_SECS);
        info!("arrestation ({:.1} m de la police)", cop_dist);
    }
}

/// Gyrophare : rouge et bleu s'allument tour à tour.
fn blink_lights(time: Res<Time>, mut lights: Query<(&LightBar, &mut Visibility)>) {
    let red_on = ((time.elapsed_secs() * LIGHT_BLINK_HZ) as u32).is_multiple_of(2);
    for (bar, mut vis) in &mut lights {
        *vis = if bar.0 == red_on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

/// F2 (dev) : dessine le chemin courant de chaque police IA (même touche que le graphe de `map`).
#[cfg(feature = "dev")]
fn draw_police_paths(
    keys: Res<ButtonInput<Action>>,
    cops: Query<&PoliceAi>,
    mut show: Local<bool>,
    mut gizmos: Gizmos,
) {
    const Y: f32 = 0.6;
    const COLOR: Color = Color::srgb(0.2, 0.6, 1.0);
    if keys.just_pressed(Action::DebugGraph) {
        *show = !*show;
    }
    if !*show {
        return;
    }
    for brain in &cops {
        gizmos.linestrip(brain.path.iter().map(|p| Vec3::new(p.x, Y, p.y)), COLOR);
    }
}

/// F4 (dev) : voiture de police (modèle seul), immobile, à 15 m devant la caméra.
#[cfg(feature = "dev")]
fn spawn_test_police(
    keys: Res<ButtonInput<Action>>,
    mut commands: Commands,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    cam: Single<&Transform, With<Camera3d>>,
    assets: Res<PoliceAssets>,
) {
    const AHEAD: f32 = 15.0;
    const SIZE: Vec3 = POLICE_SIZE;
    if !keys.just_pressed(Action::DebugPolice) {
        return;
    }
    let fwd = cam.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
    let pos = target_state(*player, &cars).0.with_y(SIZE.y / 2.0) + fwd * AHEAD;
    commands.spawn((
        Name::new("Police"),
        Police,
        Transform::from_translation(pos).looking_to(fwd, Vec3::Y),
        Visibility::default(),
        children![(
            WorldAssetRoot(assets.scene.clone()),
            MODEL.local_transform()
        )],
        RigidBody::Static,
        Collider::cuboid(SIZE.x, SIZE.y, SIZE.z),
        CollisionLayers::new(
            GameLayer::Police,
            [
                GameLayer::Building,
                GameLayer::Vehicle,
                GameLayer::Player,
                GameLayer::Police,
            ],
        ),
        CollisionEventsEnabled,
    ));
    info!("F4 : police posée en ({:.1}, {:.1})", pos.x, pos.z);
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// Un mur sur la couche `Building` coupe la vue ; une voiture non ; au-delà de 60 m, rien.
    #[test]
    fn line_of_sight() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            PhysicsPlugins::default(),
            bevy::mesh::MeshPlugin,
            bevy::scene::ScenePlugin,
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 64.0),
        ));
        let block = |layer| {
            (
                RigidBody::Static,
                Collider::cuboid(4.0, 4.0, 0.5),
                CollisionLayers::new(layer, LayerMask::ALL),
            )
        };
        let world = app.world_mut();
        world.spawn((
            block(GameLayer::Building),
            Transform::from_xyz(20.0, 2.0, -10.0),
        ));
        world.spawn((
            block(GameLayer::Vehicle),
            Transform::from_xyz(-20.0, 2.0, -10.0),
        ));
        app.finish();
        app.cleanup();
        for _ in 0..3 {
            app.update();
        }

        let seen = |app: &mut App, from: Vec3, to: Vec3| {
            app.world_mut()
                .run_system_once(move |spatial: SpatialQuery| sees(&spatial, from, to))
                .expect("système de test")
        };
        let at = |x, z| Vec3::new(x, 0.0, z);
        assert!(!seen(&mut app, at(20.0, 0.0), at(20.0, -20.0)), "mur");
        assert!(seen(&mut app, at(-20.0, 0.0), at(-20.0, -20.0)), "voiture");
        assert!(seen(&mut app, at(0.0, 0.0), at(0.0, -59.0)));
        assert!(!seen(&mut app, at(0.0, 0.0), at(0.0, -61.0)), "trop loin");
        assert!(seen(&mut app, at(5.0, 5.0), at(5.0, 5.0)), "même point");
    }

    /// Nombre de `PoliceCollision` en 1,5 s : voiture du joueur en z = 0 lancée à `car_vel`,
    /// police en z = -10 (statique, ou dynamique lancée à `cop_vel`).
    fn count_rams(car_vel: Vec3, cop_vel: Option<Vec3>) -> usize {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            PhysicsPlugins::default(),
            bevy::mesh::MeshPlugin,
            bevy::scene::ScenePlugin,
        ))
        .insert_resource(Gravity(Vec3::ZERO))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 64.0),
        ))
        .add_message::<CrimeCommitted>()
        .add_systems(Update, ram_police);
        let world = app.world_mut();
        let player = world.spawn((Player, Transform::default())).id();
        let body = || {
            (
                RigidBody::Dynamic,
                Collider::cuboid(1.8, 1.4, 4.5),
                LockedAxes::ROTATION_LOCKED.lock_translation_y(),
            )
        };
        world.spawn((
            DrivenBy(player),
            Transform::from_xyz(0.0, 0.7, 0.0),
            body(),
            LinearVelocity(car_vel),
        ));
        let cop = world
            .spawn((
                Police,
                Transform::from_xyz(0.0, 0.7, -10.0),
                Collider::cuboid(1.8, 1.4, 4.5),
                CollisionEventsEnabled,
            ))
            .id();
        match cop_vel {
            Some(v) => world.entity_mut(cop).insert((body(), LinearVelocity(v))),
            None => world.entity_mut(cop).insert(RigidBody::Static),
        };
        app.finish();
        app.cleanup();

        let mut crimes = 0;
        for _ in 0..96 {
            app.update();
            crimes += app
                .world_mut()
                .resource_mut::<Messages<CrimeCommitted>>()
                .drain()
                .filter(|c| c.kind == CrimeKind::PoliceCollision)
                .count();
        }
        crimes
    }

    /// À pied à 3 m d'une police avec 1 étoile : fondu de 1 s, puis `PlayerBusted`, étoiles à 0
    /// et police supprimée.
    #[test]
    fn busted_on_foot_after_fade() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f64(0.1),
            ))
            .insert_resource(WantedLevel {
                stars: 1,
                ..default()
            })
            .init_resource::<Arrest>()
            .add_message::<PlayerBusted>()
            .add_systems(Update, arrest);
        let world = app.world_mut();
        world.spawn((Player, Transform::default(), LinearVelocity::ZERO));
        let cop = world
            .spawn((Police, Transform::from_xyz(3.0, 0.0, 0.0)))
            .id();
        let busted = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Messages<PlayerBusted>>()
                .drain()
                .count()
        };
        app.update(); // première image : temps nul
        app.update();
        assert!(app.world().resource::<Arrest>().0.is_some(), "fondu lancé");
        let mut total = 0;
        for _ in 0..8 {
            app.update();
            total += busted(&mut app);
        }
        assert_eq!(total, 0, "pas avant la fin du fondu");
        for _ in 0..4 {
            app.update();
            total += busted(&mut app);
        }
        assert_eq!(total, 1);
        assert_eq!(app.world().resource::<WantedLevel>().stars, 0);
        assert!(app.world().get_entity(cop).is_err(), "police supprimée");
    }

    /// Le joueur fonce sur une police statique : un seul crime, même si le choc rebondit.
    #[test]
    fn ramming_police_counts_once() {
        assert_eq!(count_rams(Vec3::NEG_Z * 15.0, None), 1);
    }

    /// Une police qui percute la voiture arrêtée du joueur : pas de crime.
    #[test]
    fn police_ramming_player_is_no_crime() {
        assert_eq!(count_rams(Vec3::ZERO, Some(Vec3::Z * 15.0)), 0);
    }
}
