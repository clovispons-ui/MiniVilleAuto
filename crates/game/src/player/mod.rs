//! Joueur à pied : capsule, monter/descendre d'un véhicule, caméra 3e personne à la souris.

mod logic;

use avian3d::prelude::*;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use logic::{ease_angle, orbit_position, spring_dist, walk_velocity};

use crate::core::{
    AppState, DrivenBy, EnterVehicleRequest, ExitVehicleRequest, GameLayer, GameSet, MapData,
    Player, PlayerBusted, PlayerMode, RoadGraph, Stolen, Vehicle,
};

// --- Réglages ---
const RADIUS: f32 = 0.35;
const HEIGHT: f32 = 1.8;
const WALK_SPEED: f32 = 4.0;
const SPRINT_SPEED: f32 = 7.0;
/// Distance max (centre à centre, en plan) pour monter ; vitesse max du véhicule pour descendre.
const ENTER_RANGE: f32 = 3.0;
const EXIT_MAX_SPEED: f32 = 3.0;
/// Écart latéral du joueur au centre du véhicule à la sortie (demi-largeur 0,9 + rayon + marge).
const EXIT_SIDE: f32 = 1.6;
// Caméra.
const CAM_DIST_FOOT: f32 = 4.0;
const CAM_DIST_CAR: f32 = 7.0;
const CAM_FOCUS_UP: f32 = 1.2;
const CAM_FOLLOW: f32 = 10.0;
const CAM_SENSITIVITY: f32 = 0.0025;
const PITCH_MIN: f32 = -0.1;
const PITCH_MAX: f32 = 1.2;
/// En voiture, sans mouvement de souris, le lacet revient derrière la voiture à cette vivacité (1/s).
const CAM_RECENTER: f32 = 2.0;
/// Anti-murs : rayon de la sphère lancée, marge laissée devant le mur, distance minimale,
/// vivacité du retour quand la voie se libère (1/s).
const CAM_PROBE_RADIUS: f32 = 0.2;
const CAM_WALL_MARGIN: f32 = 0.1;
const CAM_MIN_DIST: f32 = 0.5;
const CAM_OUT_RATE: f32 = 2.0;

/// Filtre : la voiture conduite (ni caméra ni joueur, pour ne pas chevaucher leurs `Transform`).
type DrivenCar = (With<DrivenBy>, Without<Camera3d>, Without<Player>);

/// État de la caméra orbitale (éditable dans l'inspecteur).
#[derive(Resource, Debug, Reflect)]
#[reflect(Resource)]
struct OrbitCamera {
    yaw: f32,
    pitch: f32,
    dist: f32,
    /// Distance réelle après l'anti-murs (≤ `dist`).
    boom: f32,
    focus: Vec3,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.35,
            dist: CAM_DIST_FOOT,
            boom: CAM_DIST_FOOT,
            focus: Vec3::ZERO,
        }
    }
}

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OrbitCamera>()
            .register_type::<OrbitCamera>()
            .register_type::<Player>()
            .add_systems(Startup, spawn_camera)
            .add_systems(
                OnEnter(AppState::Playing),
                (spawn_player, capture_cursor).chain(),
            )
            .add_systems(
                Update,
                (
                    cursor_toggle,
                    (
                        request_enter.run_if(in_state(PlayerMode::OnFoot)),
                        request_exit,
                    )
                        .run_if(in_state(AppState::Playing)),
                )
                    .in_set(GameSet::Input),
            )
            .add_systems(
                Update,
                (on_enter_request, on_exit_request, on_busted, orbit_camera)
                    .chain()
                    .in_set(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                walk.run_if(in_state(AppState::Playing))
                    .run_if(in_state(PlayerMode::OnFoot)),
            );
    }
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Name::new("Camera"),
        Camera3d::default(),
        Transform::from_xyz(0.0, 50.0, 0.0).looking_to(Vec3::NEG_Z, Vec3::Y),
    ));
}

/// Le joueur apparaît à pied au point `spawn` de la map, tourné dans le sens de la route.
fn spawn_player(
    mut commands: Commands,
    map: Res<MapData>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut cam: ResMut<OrbitCamera>,
) {
    let [x, z] = map.spawn;
    let [dx, dz] = crate::vehicle::road_dir_near(&map, [x, z]);
    let pos = Vec3::new(x, HEIGHT / 2.0, z);
    // La caméra regarde dans le sens de la route (lacet de -Z vers (dx, dz)).
    cam.yaw = (-dx).atan2(-dz);
    cam.focus = pos;
    commands.spawn((
        Name::new("Player"),
        Player,
        Mesh3d(meshes.add(Capsule3d::new(RADIUS, HEIGHT - 2.0 * RADIUS))),
        MeshMaterial3d(materials.add(Color::srgb(0.2, 0.4, 0.9))),
        Transform::from_translation(pos),
        RigidBody::Dynamic,
        Collider::capsule(RADIUS, HEIGHT - 2.0 * RADIUS),
        CollisionLayers::new(
            GameLayer::Player,
            [GameLayer::Building, GameLayer::Vehicle, GameLayer::Police],
        ),
        LockedAxes::ROTATION_LOCKED.lock_translation_y(),
        GravityScale(0.0),
        Friction::ZERO,
        Restitution::ZERO,
        SweptCcd::default(),
        TransformInterpolation,
    ));
}

fn capture_cursor(mut cursor: Single<&mut CursorOptions>) {
    cursor.visible = false;
    cursor.grab_mode = CursorGrabMode::Locked;
}

/// Échap libère le curseur ; un clic gauche le recapture.
fn cursor_toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut cursor: Single<&mut CursorOptions>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        cursor.visible = true;
        cursor.grab_mode = CursorGrabMode::None;
    } else if mouse.just_pressed(MouseButton::Left) {
        cursor.visible = false;
        cursor.grab_mode = CursorGrabMode::Locked;
    }
}

/// Marche relative à la caméra : on écrit directement la vitesse (pas de force).
fn walk(
    keys: Res<ButtonInput<KeyCode>>,
    cam: Res<OrbitCamera>,
    mut player: Single<&mut LinearVelocity, With<Player>>,
) {
    let axis = |plus: &[KeyCode], minus: &[KeyCode]| {
        keys.any_pressed(plus.iter().copied()) as i8 as f32
            - keys.any_pressed(minus.iter().copied()) as i8 as f32
    };
    let input = Vec2::new(
        axis(
            &[KeyCode::KeyD, KeyCode::ArrowRight],
            &[KeyCode::KeyA, KeyCode::ArrowLeft],
        ),
        axis(
            &[KeyCode::KeyW, KeyCode::ArrowUp],
            &[KeyCode::KeyS, KeyCode::ArrowDown],
        ),
    );
    let speed = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
        SPRINT_SPEED
    } else {
        WALK_SPEED
    };
    player.0 = walk_velocity(input, cam.yaw, speed);
}

/// E à pied : demande à monter dans le véhicule le plus proche, à moins de `ENTER_RANGE`.
fn request_enter(
    keys: Res<ButtonInput<KeyCode>>,
    player: Single<&Transform, With<Player>>,
    cars: Query<(Entity, &Transform), With<Vehicle>>,
    mut out: MessageWriter<EnterVehicleRequest>,
) {
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let flat = |t: &Transform| t.translation.with_y(0.0);
    let nearest = cars
        .iter()
        .map(|(e, t)| (e, flat(t).distance(flat(&player))))
        .filter(|(_, d)| *d <= ENTER_RANGE)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((vehicle, _)) = nearest {
        out.write(EnterVehicleRequest { vehicle });
    }
}

/// E en voiture : si elle roule à moins de `EXIT_MAX_SPEED`, descend côté gauche, sinon droit,
/// si la place est libre (test de recouvrement de la capsule). Sinon refus dans le log.
fn request_exit(
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<State<PlayerMode>>,
    cars: Query<(Entity, &DrivenBy, &Transform, &LinearVelocity), Without<Player>>,
    mut player: Single<(Entity, &mut Transform), With<Player>>,
    spatial: SpatialQuery,
    mut out: MessageWriter<ExitVehicleRequest>,
) {
    if *mode.get() != PlayerMode::Driving || !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let Some((car, _, tf, vel)) = cars.iter().find(|(_, d, ..)| d.0 == player.0) else {
        return;
    };
    if vel.length() >= EXIT_MAX_SPEED {
        info!("Sortie refusée : roule trop vite ({:.1} m/s)", vel.length());
        return;
    }
    let capsule = Collider::capsule(RADIUS, HEIGHT - 2.0 * RADIUS);
    let filter =
        SpatialQueryFilter::from_mask([GameLayer::Building, GameLayer::Vehicle, GameLayer::Police])
            .with_excluded_entities([car]);
    for side in [tf.left(), tf.right()] {
        let pos = tf.translation.with_y(HEIGHT / 2.0) + *side * EXIT_SIDE;
        if spatial
            .shape_intersections(&capsule, pos, Quat::IDENTITY, &filter)
            .is_empty()
        {
            player.1.translation = pos;
            out.write(ExitVehicleRequest);
            return;
        }
    }
    info!("Sortie refusée : pas de place libre à gauche ni à droite");
}

/// Monter : le joueur disparaît et sort de la simulation (corps désactivé).
fn on_enter_request(
    mut commands: Commands,
    mut requests: MessageReader<EnterVehicleRequest>,
    player: Single<Entity, With<Player>>,
    mut next: ResMut<NextState<PlayerMode>>,
) {
    if requests.read().next().is_some() {
        commands
            .entity(*player)
            .insert((Visibility::Hidden, RigidBodyDisabled));
        next.set(PlayerMode::Driving);
    }
}

/// Descendre : le joueur réapparaît là où `request_exit` l'a posé (on recopie le Transform
/// dans la Position avian, car un corps désactivé n'est pas synchronisé).
fn on_exit_request(
    mut commands: Commands,
    mut requests: MessageReader<ExitVehicleRequest>,
    mut player: Single<(Entity, &Transform, &mut Position), With<Player>>,
    mut next: ResMut<NextState<PlayerMode>>,
) {
    if requests.read().next().is_some() {
        player.2.0 = player.1.translation;
        commands
            .entity(player.0)
            .remove::<RigidBodyDisabled>()
            .insert((Visibility::Inherited, LinearVelocity::ZERO));
        next.set(PlayerMode::OnFoot);
    }
}

/// Arrêté : la voiture conduite et les voitures volées disparaissent ; le joueur réapparaît à
/// pied sur le nœud routier le plus proche du commissariat, tourné vers lui.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn on_busted(
    mut commands: Commands,
    mut busted: MessageReader<PlayerBusted>,
    map: Res<MapData>,
    graph: Res<RoadGraph>,
    cars: Query<(Entity, Option<&DrivenBy>, Has<Stolen>)>,
    mut player: Single<(Entity, &mut Transform, &mut Position), With<Player>>,
    mut cam: ResMut<OrbitCamera>,
    mut next: ResMut<NextState<PlayerMode>>,
) {
    if busted.read().count() == 0 {
        return;
    }
    for (car, driver, stolen) in &cars {
        if stolen || driver.is_some_and(|d| d.0 == player.0) {
            commands.entity(car).despawn();
        }
    }
    let station = Vec2::from(map.police_station);
    let at = graph
        .nearest_node(map.police_station)
        .and_then(|n| graph.nodes.get(n as usize))
        .map_or(station, |&p| Vec2::from(p));
    let pos = Vec3::new(at.x, HEIGHT / 2.0, at.y);
    // Corps désactivé s'il conduisait : on écrit aussi la Position avian (voir `on_exit_request`).
    player.1.translation = pos;
    player.2.0 = pos;
    commands
        .entity(player.0)
        .remove::<RigidBodyDisabled>()
        .insert((Visibility::Inherited, LinearVelocity::ZERO));
    next.set(PlayerMode::OnFoot);
    let look = (station - at).normalize_or(Vec2::NEG_Y);
    cam.yaw = (-look.x).atan2(-look.y);
    cam.focus = pos;
}

/// Caméra à la souris autour du joueur (ou de la voiture conduite), suivi lissé.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn orbit_camera(
    time: Res<Time>,
    mouse: Res<AccumulatedMouseMotion>,
    cursor: Single<&CursorOptions>,
    mut orbit: ResMut<OrbitCamera>,
    player: Single<&Transform, (With<Player>, Without<Camera3d>)>,
    car: Query<&Transform, DrivenCar>,
    mut cam: Single<&mut Transform, With<Camera3d>>,
    spatial: SpatialQuery,
    boundaries: Query<Entity, With<crate::map::Boundary>>,
) {
    let dt = time.delta_secs();
    let captured = cursor.grab_mode != CursorGrabMode::None;
    let delta = if captured { mouse.delta } else { Vec2::ZERO };
    orbit.yaw -= delta.x * CAM_SENSITIVITY;
    orbit.pitch = (orbit.pitch + delta.y * CAM_SENSITIVITY).clamp(PITCH_MIN, PITCH_MAX);

    let (target, dist) = match car.single() {
        Ok(c) => {
            if delta == Vec2::ZERO {
                let back = c.back();
                orbit.yaw = ease_angle(orbit.yaw, back.x.atan2(back.z), CAM_RECENTER, dt);
            }
            (c.translation, CAM_DIST_CAR)
        }
        Err(_) => (player.translation, CAM_DIST_FOOT),
    };
    let k = 1.0 - (-CAM_FOLLOW * dt).exp();
    orbit.focus = orbit.focus.lerp(target + Vec3::Y * CAM_FOCUS_UP, k);
    orbit.dist += (dist - orbit.dist) * k;

    // Anti-murs : une petite sphère part du point visé vers la position voulue ; seuls les
    // bâtiments l'arrêtent (pas les murs invisibles des bords).
    let dir = orbit_position(Vec3::ZERO, orbit.yaw, orbit.pitch, 1.0);
    let filter = SpatialQueryFilter::from_mask(GameLayer::Building)
        .with_excluded_entities(boundaries.iter());
    let target = spatial
        .cast_shape(
            &Collider::sphere(CAM_PROBE_RADIUS),
            orbit.focus,
            Quat::IDENTITY,
            Dir3::new(dir).unwrap_or(Dir3::Z),
            &ShapeCastConfig::from_max_distance(orbit.dist),
            &filter,
        )
        .map_or(orbit.dist, |hit| {
            (hit.distance - CAM_WALL_MARGIN).clamp(CAM_MIN_DIST, orbit.dist)
        });
    orbit.boom = spring_dist(orbit.boom, target, CAM_OUT_RATE, dt);
    cam.translation = orbit.focus + dir * orbit.boom;
    cam.look_at(orbit.focus, Vec3::Y);
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;

    fn press_e(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.press(KeyCode::KeyE);
        app.update(); // `just_pressed` ne vaut que pour cette image (comme en jeu)
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::KeyE);
        keys.clear();
        for _ in 0..3 {
            app.update();
        }
    }

    /// À pied près d'une voiture : E monte ; en voiture, E refuse si les deux côtés sont murés,
    /// et descend côté gauche sinon.
    #[test]
    fn enter_then_exit_needs_free_side() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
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
        .init_state::<PlayerMode>()
        .add_message::<EnterVehicleRequest>()
        .add_message::<ExitVehicleRequest>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(
            Update,
            (
                request_enter.run_if(in_state(PlayerMode::OnFoot)),
                request_exit,
                on_enter_request,
                on_exit_request,
            )
                .chain(),
        );
        let player = app
            .world_mut()
            .spawn((
                Player,
                Transform::from_xyz(2.0, 0.9, 0.0),
                Position(Vec3::new(2.0, 0.9, 0.0)),
                RigidBody::Dynamic,
                Collider::capsule(RADIUS, HEIGHT - 2.0 * RADIUS),
            ))
            .id();
        let car = app
            .world_mut()
            .spawn((
                Vehicle {
                    kind: crate::core::VehicleKind::Sedan,
                    value: 1,
                },
                Transform::from_xyz(0.0, 0.7, 0.0),
                LinearVelocity::ZERO,
            ))
            .id();
        // Murs des deux côtés de la voiture (axe de marche = -Z, côtés = ±X).
        let walls: Vec<Entity> = [-1.6_f32, 1.6]
            .map(|x| {
                app.world_mut()
                    .spawn((
                        RigidBody::Static,
                        Collider::cuboid(0.4, 2.0, 4.0),
                        Transform::from_xyz(x, 1.0, 0.0),
                        CollisionLayers::new(GameLayer::Building, [GameLayer::Player]),
                    ))
                    .id()
            })
            .into();
        app.finish();
        app.cleanup();
        app.update();

        press_e(&mut app); // monte
        assert_eq!(
            *app.world().resource::<State<PlayerMode>>().get(),
            PlayerMode::Driving
        );
        assert!(app.world().entity(player).contains::<RigidBodyDisabled>());
        // Ce que fait `VehiclePlugin` à la réception du message.
        app.world_mut().entity_mut(car).insert(DrivenBy(player));

        press_e(&mut app); // refus : murs des deux côtés
        assert_eq!(
            *app.world().resource::<State<PlayerMode>>().get(),
            PlayerMode::Driving
        );

        for w in walls {
            app.world_mut().despawn(w);
        }
        for _ in 0..3 {
            app.update(); // laisse avian retirer les murs de son arbre de collision
        }
        press_e(&mut app); // descend
        let e = app.world().entity(player);
        assert_eq!(
            *app.world().resource::<State<PlayerMode>>().get(),
            PlayerMode::OnFoot
        );
        assert!(!e.contains::<RigidBodyDisabled>());
        // `left()` d'une voiture non tournée = -X.
        assert!((e.get::<Transform>().map_or(9.0, |t| t.translation.x) + EXIT_SIDE).abs() < 1e-3);
    }
}
