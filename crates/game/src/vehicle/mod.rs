//! Voitures : contrôleur arcade sur un corps rigide avian, voitures garées et vol (`parked`).

pub mod body;
pub(crate) mod catalog;
pub mod civilian;
mod control;
mod dents;
pub(crate) mod doors;
mod explosion;
pub mod fleet;
mod health;
mod horn;
pub mod imported;
mod lamps;
pub mod lock;
mod parked;
pub mod skin;
mod visual;

use avian3d::prelude::*;
use bevy::prelude::*;
pub use control::{Handling, VehicleTuning, nearest_road_point};
use control::{Motion, SteeringAngle, nearest_road_dir, step_car};
pub use parked::Alarm;

use crate::core::{
    AppState, DrivenBy, EnterVehicleRequest, ExitVehicleRequest, GameLayer, GameSet, MapData,
    Pause, Player, PlayerAction, Vehicle, VehicleCrash, VehicleHealth, VehicleInput,
};
use crate::hud::LoadingProgress;
use crate::input::{Action, Axes};
use crate::interior::Inside;
use crate::interior::shop::ShopMenu;
use crate::player::Occupied;

/// Touche U : distance minimale du point d'arrivée aux murs invisibles (demi-longueur de
/// voiture + marge), pour ne jamais atterrir sur un pont fermé ou contre le bord.
const RESCUE_MARGIN: f32 = 2.5;
pub struct VehiclePlugin;

impl Plugin for VehiclePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VehicleTuning>()
            .add_message::<dents::Impact>()
            .add_message::<lock::TrackerPing>()
            .add_plugins(bevy::pbr::MaterialPlugin::<skin::CarSkin>::default())
            .add_systems(Startup, visual::setup_fx)
            .add_systems(Update, prepare_fleet.run_if(in_state(AppState::Loading)))
            .add_systems(
                Update,
                (
                    civilian::apply_repaint,
                    fleet::update_detail,
                    fleet::scope_ranges,
                    wet_paint,
                    (dents::record, dents::crumple)
                        .chain()
                        .after(GameSet::Simulation),
                )
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (
                    visual::animate_wheels,
                    visual::tilt_hulls,
                    doors::animate,
                    visual::emit_fx,
                    visual::update_puffs,
                    horn::honk.run_if(in_state(Pause::Running)),
                )
                    .chain()
                    .after(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(OnExit(Pause::Running), horn::hush)
            .register_type::<VehicleTuning>()
            .register_type::<Handling>()
            .register_type::<Vehicle>()
            .register_type::<VehicleInput>()
            // Pas de gravité : terrain plat, tout est verrouillé en Y.
            .insert_resource(Gravity(Vec3::ZERO))
            .add_systems(OnEnter(AppState::Playing), parked::spawn_parked)
            .add_systems(
                Update,
                (driver_input, rescue)
                    .in_set(GameSet::Input)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (
                    on_enter_request,
                    on_exit_request,
                    parked::steal,
                    parked::blink_alarm,
                    lock::track,
                )
                    .in_set(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (explosion::explode_wrecks, explosion::tick_fireballs)
                    .chain()
                    .in_set(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(FixedUpdate, drive.run_if(in_state(AppState::Playing)));
    }
}

fn prepare_fleet(
    commands: Commands,
    meshes: ResMut<Assets<Mesh>>,
    materials: ResMut<Assets<StandardMaterial>>,
    skins: ResMut<Assets<skin::CarSkin>>,
    images: ResMut<Assets<Image>>,
    assets: Option<Res<AssetServer>>,
    mut loading: ResMut<LoadingProgress>,
) {
    if !loading.scene_ready || loading.vehicles_ready {
        return;
    }
    fleet::setup_fleet(commands, meshes, materials, skins, images, assets);
    loading.vehicles_ready = true;
}

/// Direction `[x, z]` de la route la plus proche de `p` (vers -Z si la map n'a pas de route).
pub fn road_dir_near(map: &MapData, p: [f32; 2]) -> [f32; 2] {
    nearest_road_dir(&map.roads, p).unwrap_or([0.0, -1.0])
}

/// Corps rigide d'une voiture de dimensions `size` (largeur × hauteur × longueur, avant vers -Z) :
/// dynamique, collisions, axes verrouillés, CCD.
pub(crate) fn car_physics(size: Vec3) -> impl Bundle {
    (
        RigidBody::Dynamic,
        Collider::cuboid(size.x, size.y, size.z),
        CollisionLayers::new(
            GameLayer::Vehicle,
            [
                GameLayer::Building,
                GameLayer::Vehicle,
                GameLayer::Player,
                GameLayer::Police,
                GameLayer::Prop,
            ],
        ),
        LockedAxes::new()
            .lock_translation_y()
            .lock_rotation_x()
            .lock_rotation_z(),
        Intended::default(),
        GravityScale(0.0),
        Friction::ZERO, // glisse le long des murs au lieu de s'y coller
        Restitution::ZERO,
        SweptCcd::default(), // pas de tunnel à pleine vitesse contre un mur fin
        TransformInterpolation, // rendu fluide malgré le pas fixe
        SteeringAngle::default(),
    )
}

/// Axes de la table d'actions (`input`) → `VehicleInput`. Clavier : -1, 0 ou 1 ; manette : stick
/// gauche pour le braquage, gâchettes pour l'accélérateur et le frein, en analogique.
fn driver_input(
    axes: Res<Axes>,
    keys: Res<ButtonInput<Action>>,
    action: Option<Res<PlayerAction>>,
    shop: Option<Res<ShopMenu>>,
    mut cars: Query<(&mut VehicleInput, Option<&doors::DoorIntent>), With<DrivenBy>>,
) {
    // Dans le menu des peintures, les flèches choisissent : la voiture reste freinée. De même si
    // le conducteur est menotté sans avoir pu être sorti (portières bloquées).
    let choosing =
        shop.is_some_and(|s| s.open.is_some()) || action.is_some_and(|a| a.pose.incapacitated());
    for (mut input, door) in &mut cars {
        if choosing || door.is_some_and(|door| door.busy) {
            *input = VehicleInput {
                handbrake: true,
                ..default()
            };
            continue;
        }
        input.throttle = (axes.throttle - axes.brake).clamp(-1.0, 1.0);
        input.steer = axes.steer;
        input.handbrake = keys.pressed(Action::Handbrake);
    }
}

/// Ce que la touche de dépannage (U) lit et remet à zéro sur un corps (joueur ou voiture).
type RescueBody = (
    Entity,
    Option<&'static DrivenBy>,
    &'static mut Transform,
    &'static mut Position,
    &'static mut Rotation,
    &'static mut LinearVelocity,
    &'static mut AngularVelocity,
    Option<&'static mut Intended>,
);

/// Pose ce qui bouge (joueur ou voiture conduite) sur le point de route jouable le plus proche,
/// orienté selon la route, vitesses à zéro. Écrire le `Transform` hors du pas fixe vaut
/// téléportation pour avian (pas d'interpolation à travers la map) ; on écrit aussi
/// `Position`/`Rotation` pour que la physique le voie tout de suite.
fn rescue(
    keys: Res<ButtonInput<Action>>,
    map: Res<MapData>,
    inside: Res<Inside>,
    hands: Occupied,
    player: Single<Entity, With<Player>>,
    off_road: Query<(), Or<(With<crate::airfield::Aircraft>, With<crate::boat::Boat>)>>,
    mut bodies: Query<RescueBody>,
) {
    // Dans une pièce, elle bloquerait la partie : dehors, mais toujours « à l'intérieur ».
    if !keys.just_pressed(Action::Rescue) || inside.0.is_some() || hands.busy() {
        return;
    }
    // La voiture conduite par le joueur, sinon le joueur à pied.
    let target = bodies
        .iter()
        .find(|b| b.1.is_some_and(|d| d.0 == *player))
        .map_or(*player, |b| b.0);
    if off_road.contains(target) {
        return; // on ne pose ni un avion ni un bateau sur une rue
    }
    let Ok((_, driven, mut tf, mut pos, mut rot, mut lin, mut ang, intended)) =
        bodies.get_mut(target)
    else {
        return;
    };
    let here = [tf.translation.x, tf.translation.z];
    let accept = |q| crate::map::is_playable(&map, q, RESCUE_MARGIN);
    let Some(([x, z], [dx, dz])) = nearest_road_point(&map.roads, here, &accept) else {
        warn!("Touche de dépannage : aucun point de route jouable trouvé");
        return;
    };
    tf.translation = Vec3::new(x, tf.translation.y, z);
    if driven.is_some() {
        tf.look_to(Vec3::new(dx, 0.0, dz), Vec3::Y);
    }
    pos.0 = tf.translation;
    *rot = Rotation(tf.rotation);
    lin.0 = Vec3::ZERO;
    ang.0 = Vec3::ZERO;
    if let Some(mut intended) = intended {
        // Arrêtée net, mais pas contre un mur : sans cela, `drive` compterait un choc.
        *intended = Intended {
            velocity: Vec3::ZERO,
            position: tf.translation,
        };
    }
    info!("U : replacé sur la route en ({x:.1}, {z:.1})");
}

/// Ce que `drive` lit et écrit sur une voiture.
type DriveData = (
    Entity,
    &'static Transform,
    &'static VehicleInput,
    Option<&'static Handling>,
    Has<DrivenBy>,
    Option<&'static mut Intended>,
    Option<&'static mut VehicleHealth>,
    &'static mut LinearVelocity,
    &'static mut AngularVelocity,
    Option<&'static mut SteeringAngle>,
);

/// Ce que le contrôleur a demandé au dernier pas (vitesse et position). Au pas suivant, l'écart
/// entre cette vitesse et la vitesse réelle vient forcément d'un contact : c'est le choc.
#[derive(Component, Default, Clone, Copy)]
pub(crate) struct Intended {
    velocity: Vec3,
    position: Vec3,
}

impl Intended {
    /// La voiture vient d'être poussée par autre chose qu'un contact (souffle d'une explosion).
    pub(crate) fn shove(&mut self, push: Vec3) {
        self.velocity += push;
    }
}

/// Un déplacement plus grand que ça en un pas est une téléportation (touche U, police) : pas un choc.
const TELEPORT_DIST: f32 = 2.0;

/// Peinture mouillée et ciel reflété (P86) : met à jour les matériaux de carrosserie quand
/// l'humidité du sol ou la couleur du ciel changent assez pour que ça se voie.
fn wet_paint(
    weather: Res<crate::world::Weather>,
    tod: Option<Res<crate::core::TimeOfDay>>,
    quality: Option<Res<crate::map::Quality>>,
    fleet: Option<Res<fleet::Fleet>>,
    skins: Option<ResMut<Assets<skin::CarSkin>>>,
    mut last: Local<Option<[Vec4; 2]>>,
) {
    let (Some(fleet), Some(tod), Some(mut skins)) = (fleet, tod, skins) else {
        return;
    };
    let cinema = quality.is_some_and(|q| crate::map::cinema_on(*q));
    let s = crate::world::sky_for(tod.hours, weather.rain, cinema);
    let linear = |c: [f32; 3]| Color::srgb(c[0], c[1], c[2]).to_linear().to_vec3();
    let (low, high) = (linear(s.sky), linear(s.zenith));
    let now = [low.extend(weather.wet), high.extend(0.0)];
    if last.is_some_and(|l| (0..2).all(|i| (l[i] - now[i]).abs().max_element() < 0.005)) {
        return;
    }
    *last = Some(now);
    fleet.apply_wet(&mut skins, weather.wet);
    skin::set_sky(&mut skins, low, high, weather.wet);
}

/// Contrôleur : lit `VehicleInput` et écrit les vitesses du corps rigide (pas fixe). Mesure aussi
/// les chocs de la voiture conduite : dégâts (`VehicleHealth`) et message `VehicleCrash`.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn drive(
    mut commands: Commands,
    time: Res<Time>,
    tuning: Res<VehicleTuning>,
    weather: Option<Res<crate::world::Weather>>,
    mut crashes: MessageWriter<VehicleCrash>,
    mut impacts: MessageWriter<dents::Impact>,
    collisions: Collisions,
    mut cars: Query<DriveData>,
) {
    let dt = time.delta_secs();
    let wet = weather.map_or(0.0, |w| w.wet);
    for (
        car,
        tf,
        input,
        handling,
        driven,
        mut intended,
        mut health,
        mut lin,
        mut ang,
        mut steering,
    ) in &mut cars
    {
        if let Some(prev) = intended.as_deref() {
            let dv = (lin.0 - prev.velocity).length();
            let teleported = tf.translation.distance(prev.position) > TELEPORT_DIST;
            if !teleported
                && dv >= dents::MIN_DV
                && let Some((at, width, other)) = dents::contact(&collisions, car)
            {
                let push = lin.0 - prev.velocity;
                for (car, push) in [(car, push), (other, -push)] {
                    impacts.write(dents::Impact {
                        car,
                        at,
                        push,
                        width,
                    });
                }
            }
            if driven && !teleported && dv >= health::MIN_DV {
                if let Some(h) = health.as_deref_mut() {
                    h.hp = (h.hp - health::crash_damage(dv)).max(0.0);
                }
                crashes.write(VehicleCrash { dv });
            }
        }
        // Une épave n'a plus de commandes : elle s'arrête frein à main serré.
        let wrecked = health
            .as_deref()
            .is_some_and(|h| health::condition(h.hp) == health::Condition::Wrecked);
        let input = if wrecked {
            VehicleInput {
                handbrake: true,
                ..default()
            }
        } else {
            *input
        };
        let mut tuning = tuning.with(&handling.copied().unwrap_or_default());
        // Sol mouillé : adhérence ×0,85, un peu moins encore dans une flaque (même masque que le shader).
        let puddle = crate::map::puddle_amount(tf.translation.x, tf.translation.z, wet);
        tuning.grip *= crate::world::grip_factor(wet, puddle);
        let (fwd, right) = (*tf.forward(), *tf.right());
        let next = step_car(
            Motion {
                forward: lin.dot(fwd),
                lateral: lin.dot(right),
                yaw_rate: ang.y,
                steering: steering.as_ref().map_or(0.0, |angle| angle.0),
            },
            input.throttle,
            input.steer,
            input.handbrake,
            dt,
            &tuning,
        );
        if let Some(angle) = steering.as_deref_mut() {
            angle.0 = next.steering;
        } else {
            commands.entity(car).insert(SteeringAngle(next.steering));
        }
        lin.0 = (fwd * next.forward + right * next.lateral).with_y(0.0);
        ang.0 = Vec3::Y * next.yaw_rate;
        if let Some(prev) = intended.as_deref_mut() {
            *prev = Intended {
                velocity: lin.0,
                position: tf.translation,
            };
        }
    }
}

/// Le joueur monte : le véhicule reçoit son conducteur et lit désormais le clavier.
fn on_enter_request(
    mut commands: Commands,
    mut requests: MessageReader<EnterVehicleRequest>,
    player: Single<Entity, With<Player>>,
) {
    for req in requests.read() {
        commands.entity(req.vehicle).insert(DrivenBy(*player));
    }
}

/// Le joueur descend : plus de conducteur, ordres remis à zéro (la voiture roule jusqu'à l'arrêt).
fn on_exit_request(
    mut commands: Commands,
    mut requests: MessageReader<ExitVehicleRequest>,
    mut cars: Query<(Entity, &mut VehicleInput), With<DrivenBy>>,
) {
    if requests.read().next().is_none() {
        return;
    }
    for (car, mut input) in &mut cars {
        *input = VehicleInput::default();
        commands.entity(car).remove::<DrivenBy>();
    }
}

/// Une partie sans image, pour les tests : la physique et la conduite, à 64 pas par seconde.
#[cfg(test)]
pub(crate) fn headless_app() -> App {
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
    .init_resource::<VehicleTuning>()
    .add_message::<VehicleCrash>()
    .add_message::<dents::Impact>()
    .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_secs_f64(1.0 / 64.0),
    ))
    .add_systems(FixedUpdate, drive);
    app
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAR_SIZE: Vec3 = Vec3::new(1.8, 1.4, 4.5);

    /// Voiture lancée plein gaz sur un mur fin (deux triangles, comme ceux de la map) :
    /// elle ne le traverse pas, ne se retourne pas et finit à l'arrêt sans trembler.
    #[test]
    fn car_stops_at_thin_wall_and_stays_upright() {
        let mut app = headless_app();

        let wall = Collider::trimesh(
            vec![
                Vec3::new(-20.0, 0.0, -60.0),
                Vec3::new(20.0, 0.0, -60.0),
                Vec3::new(20.0, 5.0, -60.0),
                Vec3::new(-20.0, 5.0, -60.0),
            ],
            vec![[0, 1, 2], [0, 2, 3]],
        );
        app.world_mut().spawn((
            RigidBody::Static,
            wall,
            CollisionLayers::new(GameLayer::Building, [GameLayer::Vehicle]),
        ));
        let car = app
            .world_mut()
            .spawn((
                VehicleInput {
                    throttle: 1.0,
                    ..default()
                },
                Transform::from_xyz(0.0, CAR_SIZE.y / 2.0, 0.0),
                car_physics(CAR_SIZE),
                DrivenBy(Entity::PLACEHOLDER),
                VehicleHealth::default(),
            ))
            .id();

        // Les plugins avian créent certaines ressources dans `finish`, normalement appelé par `run`.
        app.finish();
        app.cleanup();

        let mut top_speed = 0.0_f32;
        let mut hits = Vec::new();
        for step in 0..64 * 12 {
            app.update();
            hits.extend(
                app.world()
                    .resource::<Messages<dents::Impact>>()
                    .iter_current_update_messages()
                    .copied(),
            );
            let e = app.world().entity(car);
            top_speed = top_speed.max(e.get::<LinearVelocity>().map_or(0.0, |v| v.length()));
            let z = e.get::<Transform>().map_or(0.0, |t| t.translation.z);
            assert!(z > -60.0, "mur traversé au pas {step} (z = {z})");
        }
        let e = app.world().entity(car);
        let (tf, v) = (
            e.get::<Transform>().unwrap(),
            e.get::<LinearVelocity>().unwrap(),
        );
        assert!(
            top_speed > 20.0,
            "n'a pas atteint la vitesse max : {top_speed}"
        );
        assert!(
            tf.translation.z < -55.0,
            "n'a pas atteint le mur : {}",
            tf.translation
        );
        assert!((tf.translation.y - CAR_SIZE.y / 2.0).abs() < 1e-3);
        assert!(tf.up().y > 0.999, "retournée : {:?}", tf.up());
        assert!(v.length() < 0.5, "tremble contre le mur : {v:?}");
        // Le choc à pleine vitesse a coûté de la santé, sans détruire la voiture d'un coup ;
        // rester collé au mur ensuite n'a rien ajouté de fou.
        let hp = e.get::<VehicleHealth>().unwrap().hp;
        assert!(hp < 60.0 && hp > 20.0, "santé après le mur : {hp}");
        // La tôle est marquée à l'avant, sur toute la largeur, et poussée vers l'arrière.
        let hit = hits.iter().find(|h| h.car == car).expect("un choc relevé");
        assert!(
            hit.at.x.abs() < 0.2 && (hit.at.z + 60.0).abs() < 0.6,
            "{hit:?}"
        );
        assert!(hit.push.z > 15.0 && hit.width > 1.5, "{hit:?}");
    }
}
