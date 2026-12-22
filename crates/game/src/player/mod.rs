//! Joueur à pied : capsule (personnage Quaternius animé), monter/descendre d'un véhicule, caméra 3e personne à la souris.

pub(crate) mod character;
mod cutscene;
mod entry;
mod feel;
pub(crate) mod procedural;
pub(crate) use cutscene::{Cutscene, Shot};
pub mod logic;

use std::{f32::consts::PI, time::Duration};

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use bevy::world_serialization::WorldInstanceReady;
use bevy::{app::AnimationSystems, transform::TransformSystems};
use logic::{
    Gait, critically_damped, critically_damped_angle, critically_damped_vec3, ease_angle,
    fit_driver, gait_for_speed, orbit_position, playback_rate, walk_velocity,
};
use serde::Deserialize;

use crate::core::{
    AppState, Damage, DrivenBy, EnterVehicleRequest, ExitVehicleRequest, GameLayer, GameSet,
    MapData, Player, PlayerAction, PlayerBusted, PlayerMode, Pose, RoadGraph, Stolen, Traffic,
    Vehicle,
};
use crate::input::{Action, Axes};
use crate::interior::shop::OUTFITS;
use crate::session::estate::Gear;
use crate::traffic::CarJackRequest;
use crate::vehicle::doors::DoorIntent;
use crate::vehicle::fleet::DriverSeat;
use character::CharacterLibrary;
use entry::{Phase as EntryPhase, Timeline as EntryTimeline};
use procedural::ProceduralLegs;

// --- Réglages ---
const RADIUS: f32 = 0.35;
const HEIGHT: f32 = 1.8;
/// Taille maximale du conducteur ; plus petit si le toit de la voiture est bas (`fit_driver`).
const DRIVER_SCALE: f32 = 0.72;
/// Place de secours (berline) si la voiture n'a pas de `DriverSeat`.
const FALLBACK_SEAT: DriverSeat = DriverSeat {
    hip: Vec3::new(-0.37, -0.07, -0.24),
    roof: 0.63,
};
const WALK_SPEED: f32 = 1.5;
const TROT_SPEED: f32 = 3.4;
const SPRINT_SPEED: f32 = 6.4;
const SPRINT_HOLD_SECS: f32 = 0.2;
const STARTLE_UPWARD_SPEED: f32 = 1.8;
/// Distance max (centre à centre, en plan) pour monter ; vitesse max du véhicule pour descendre.
const ENTER_RANGE: f32 = 3.0;
pub(crate) const EXIT_MAX_SPEED: f32 = 3.0;
/// Écart latéral du joueur au centre du véhicule à la sortie (demi-largeur 0,9 + rayon + marge).
const EXIT_SIDE: f32 = 1.6;
const ENTRY_WALK_SPEED: f32 = 3.4;
// Caméra.
const CAM_DIST_FOOT: f32 = 4.0;
const CAM_DIST_CAR: f32 = 7.0;
/// Écart de distance sous accélération ou freinage (m).
const CAM_DIST_ACCEL: f32 = 0.3;
const CAM_DIST_BRAKE: f32 = 0.5;

#[derive(Resource, Default)]
struct VehicleTransition {
    active: Option<ActiveTransition>,
    preserve_enter_pose: bool,
}

#[derive(Clone, Copy)]
enum TransitionKind {
    Enter,
    Exit,
}

struct ActiveTransition {
    vehicle: Entity,
    kind: TransitionKind,
    approach: Vec3,
    exit_position: Vec3,
    timeline: EntryTimeline,
    skip_armed: bool,
}
/// Caméra de visée (P69), décalée par-dessus l'épaule droite (m).
const CAM_DIST_AIM: f32 = 2.3;
const FOOT_SHIFT: f32 = 0.55;
const AIM_SHIFT: f32 = 0.9;
const CAM_FOCUS_UP: f32 = 1.2;
const CAM_SENSITIVITY: f32 = 0.0025;
const PITCH_MIN: f32 = -0.1;
const PITCH_MAX: f32 = 1.2;
/// Pulsations des ressorts de suivi, de recentrage et de contournement (rad/s).
const CAM_SPRING_OMEGA: f32 = 10.0;
const CAM_RECENTER_OMEGA: f32 = 8.0;
const CAM_WALL_OMEGA: f32 = 8.0;
const CAM_RECENTER_DELAY: f32 = 1.0;
/// Anti-murs : rayon de la sphère lancée, marge laissée devant le mur et distance minimale.
const CAM_PROBE_RADIUS: f32 = 0.2;
const CAM_WALL_MARGIN: f32 = 0.1;
const CAM_MIN_DIST: f32 = 0.5;
const CAM_WALL_SWEEP: [f32; 5] = [-0.8, -0.4, 0.0, 0.4, 0.8];
const CAM_WALL_ANGLE_COST: f32 = 0.25;
/// Hauteur native des personnages Quaternius, mesurée des pieds au sommet du crâne.
const MODEL_UNITS: f32 = 1.81;
const MODEL_SCALE: f32 = HEIGHT / MODEL_UNITS;
/// Vitesse « naturelle » : 4·L·sin(θ)/T. Les durées T viennent des clips UAL (marche 1,333 s,
/// trot 0,933 s, sprint 0,667 s) ; `playback_rate` les cale sur la vitesse réelle.
const WALK_CYCLE_SECS: f32 = 1.333_333_4;
const TROT_CYCLE_SECS: f32 = 0.933_333_34;
const SPRINT_CYCLE_SECS: f32 = 0.666_666_7;
const WALK_CLIP_SPEED: f32 = 4.0 * MODEL_SCALE * 0.866 / WALK_CYCLE_SECS;
const TROT_CLIP_SPEED: f32 = 4.0 * MODEL_SCALE * 0.866 / TROT_CYCLE_SECS;
const SPRINT_CLIP_SPEED: f32 = 4.0 * MODEL_SCALE / SPRINT_CYCLE_SECS;
/// Sous cette vitesse : immobile ; les autres seuils séparent les trois allures.
const IDLE_BELOW: f32 = 0.2;
const WALK_TROT_ABOVE: f32 = (WALK_SPEED + TROT_SPEED) / 2.0;
const TROT_SPRINT_ABOVE: f32 = (TROT_SPEED + SPRINT_SPEED) / 2.0;
/// Durée du fondu entre deux animations.
const ANIM_BLEND: Duration = Duration::from_millis(200);
/// Vivacité de la rotation du modèle vers sa direction de déplacement (1/s).
const TURN_RATE: f32 = 12.0;
/// Filtre : la voiture conduite (ni caméra ni joueur, pour ne pas chevaucher leurs `Transform`).
type DrivenCar = (With<DrivenBy>, Without<Camera3d>, Without<Player>);

/// État de la caméra orbitale (éditable dans l'inspecteur).
#[derive(Resource, Debug, Reflect)]
#[reflect(Resource)]
pub(crate) struct OrbitCamera {
    /// Cap de la caméra : 0 regarde vers -Z ; `atan2(-x, -z)` pour regarder vers (x, z).
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    dist: f32,
    /// Distance réelle après l'anti-murs (≤ `dist`).
    boom: f32,
    boom_velocity: f32,
    focus: Vec3,
    focus_velocity: Vec3,
    dist_velocity: f32,
    yaw_velocity: f32,
    wall_offset: f32,
    wall_offset_velocity: f32,
    look_idle: f32,
    view: CameraView,
}

#[derive(Deserialize)]
struct TitleShot {
    eye_from: [f32; 3],
    eye_to: [f32; 3],
    target: [f32; 3],
}

#[derive(Resource, Default)]
struct TitleTour {
    shots: Vec<TitleShot>,
    elapsed: f32,
}

const TITLE_SHOT_SECS: f32 = 10.5;

impl OrbitCamera {
    pub(crate) fn apply_weapon_recoil(&mut self, amount: f32) {
        self.pitch = (self.pitch + amount).clamp(PITCH_MIN, PITCH_MAX);
    }

    pub(crate) fn is_first_person(&self) -> bool {
        self.view == CameraView::FirstPerson
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
enum CameraView {
    #[default]
    ThirdPerson,
    FirstPerson,
    Rear,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.35,
            dist: CAM_DIST_FOOT,
            boom: CAM_DIST_FOOT,
            boom_velocity: 0.0,
            focus: Vec3::ZERO,
            focus_velocity: Vec3::ZERO,
            dist_velocity: 0.0,
            yaw_velocity: 0.0,
            wall_offset: 0.0,
            wall_offset_velocity: 0.0,
            look_idle: 0.0,
            view: CameraView::ThirdPerson,
        }
    }
}

/// Graphe d'animation du personnage : clips idle, walk, trot, sprint (dans l'ordre de `Gait`).
#[derive(Resource)]
struct PlayerAnims {
    graph: Handle<AnimationGraph>,
    nodes: [AnimationNodeIndex; 4],
    /// Clips d'action (P41) : poings, substitut au coup de pied, mort, visée et tirs.
    actions: [AnimationNodeIndex; 8],
    driving: AnimationNodeIndex,
}

impl PlayerAnims {
    fn node(&self, gait: Gait) -> AnimationNodeIndex {
        self.nodes[gait as usize]
    }

    /// Clip d'une pose de combat (`None` pour la pose libre).
    fn action(&self, pose: Pose, two_handed: bool) -> Option<AnimationNodeIndex> {
        let i = match pose {
            Pose::Free => return None,
            Pose::PunchRight => 0,
            Pose::PunchLeft => 1,
            Pose::Kick => 2,
            Pose::Down => 3,
            Pose::Aim => 4 + usize::from(two_handed),
            Pose::Shoot => 6 + usize::from(two_handed),
        };
        Some(self.actions[i])
    }
}

/// Modèle visuel du joueur, déplacé dans le véhicule pendant la conduite.
#[derive(Component)]
struct PlayerModel {
    yaw: f32,
    lean: f32,
    recoil: f32,
    recoil_side: f32,
    fall_roll: f32,
    fall_pitch: f32,
    jump_height: f32,
    jump_velocity: f32,
    gait: Gait,
    pose: Pose,
    two_handed: bool,
}

#[derive(Resource, Default)]
struct GaitIntent {
    held_for: f32,
    trot: bool,
    sprinting: bool,
}

/// Marque l'entité de la scène qui porte l'`AnimationPlayer` du personnage.
#[derive(Component)]
struct PlayerAnimator;

/// Multiplicateur de la sensibilité de la souris (menu d'options, P23) : 1 = réglage d'origine.
#[derive(Resource, Debug, Clone, Copy, Reflect)]
#[reflect(Resource)]
pub struct MouseSensitivity(pub f32);

impl Default for MouseSensitivity {
    fn default() -> Self {
        Self(1.0)
    }
}

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OrbitCamera>()
            .init_resource::<VehicleTransition>()
            .init_resource::<GaitIntent>()
            .init_resource::<feel::CameraShake>()
            .init_resource::<MouseSensitivity>()
            .register_type::<MouseSensitivity>()
            .register_type::<OrbitCamera>()
            .register_type::<Player>()
            .add_systems(
                Startup,
                (
                    spawn_camera,
                    setup_title_tour,
                    character::load_character_library,
                ),
            )
            .add_systems(Update, title_camera)
            .add_systems(
                OnEnter(AppState::Playing),
                (spawn_player, capture_cursor).chain(),
            )
            .add_systems(
                Update,
                (
                    cursor_toggle,
                    update_gait_intent,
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
                (
                    advance_vehicle_transition,
                    on_enter_request,
                    on_exit_request,
                    on_busted,
                    orbit_camera,
                    feel::camera_feel,
                    cutscene::drive,
                )
                    .chain()
                    .in_set(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (animate_player, apply_outfit)
                    .after(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                PostUpdate,
                procedural::apply_ik
                    .after(AnimationSystems)
                    .before(TransformSystems::Propagate),
            )
            .add_systems(
                FixedUpdate,
                walk.run_if(in_state(AppState::Playing))
                    .run_if(in_state(PlayerMode::OnFoot))
                    .run_if(|scene: Res<Cutscene>| !scene.freezes()),
            );
        cutscene::plugin(app);
    }
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Name::new("Camera"),
        Camera3d::default(),
        Transform::from_xyz(0.0, 50.0, 0.0).looking_to(Vec3::NEG_Z, Vec3::Y),
    ));
}

fn setup_title_tour(mut commands: Commands) {
    let shots = crate::city::profile()
        .title_shots
        .iter()
        .cloned()
        .map(|shot| {
            serde_json::from_value(shot)
                .expect("plan de caméra du titre invalide dans le profil de ville")
        })
        .collect();
    commands.insert_resource(TitleTour {
        shots,
        elapsed: 0.0,
    });
}

fn title_camera(
    state: Res<State<AppState>>,
    time: Res<Time<Real>>,
    mut tour: ResMut<TitleTour>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
) {
    if !matches!(*state.get(), AppState::Loading | AppState::MainMenu) || tour.shots.is_empty() {
        return;
    }
    let cycle = TITLE_SHOT_SECS * tour.shots.len() as f32;
    tour.elapsed = (tour.elapsed + time.delta_secs()).rem_euclid(cycle);
    let shot_index = (tour.elapsed / TITLE_SHOT_SECS) as usize;
    let amount = (tour.elapsed / TITLE_SHOT_SECS).fract();
    let amount = amount * amount * (3.0 - 2.0 * amount);
    let shot = &tour.shots[shot_index];
    let start = Vec3::from_array(shot.eye_from);
    let end = Vec3::from_array(shot.eye_to);
    camera.translation = start.lerp(end, amount);
    camera.look_at(Vec3::from_array(shot.target), Vec3::Y);
}

/// Le joueur apparaît à pied au point `spawn` de la map, tourné dans le sens de la route.
fn spawn_player(
    mut commands: Commands,
    map: Res<MapData>,
    characters: Res<CharacterLibrary>,
    mut cam: ResMut<OrbitCamera>,
) {
    let [x, z] = map.spawn;
    let [dx, dz] = crate::vehicle::road_dir_near(&map, [x, z]);
    let pos = Vec3::new(x, HEIGHT / 2.0, z);
    // La caméra regarde dans le sens de la route (lacet de -Z vers (dx, dz)).
    cam.yaw = (-dx).atan2(-dz);
    cam.dist = CAM_DIST_FOOT;
    cam.boom = CAM_DIST_FOOT;
    cam.focus = pos;
    cam.focus_velocity = Vec3::ZERO;
    cam.dist_velocity = 0.0;
    cam.boom_velocity = 0.0;
    cam.yaw_velocity = 0.0;
    cam.wall_offset = 0.0;
    cam.wall_offset_velocity = 0.0;
    cam.look_idle = 0.0;
    cam.view = CameraView::ThirdPerson;
    commands.insert_resource(PlayerAnims {
        graph: characters.graph.clone(),
        nodes: [
            characters.idle,
            characters.walk,
            characters.jog,
            characters.sprint,
        ],
        actions: [
            characters.punch_jab,
            characters.punch_cross,
            characters.sword_attack,
            characters.death,
            characters.pistol_aim,
            characters.pistol_aim,
            characters.pistol_shoot,
            characters.pistol_shoot,
        ],
        driving: characters.driving,
    });
    let yaw = cam.yaw;
    let model = (
        Name::new("PlayerModel"),
        PlayerModel {
            yaw,
            lean: 0.0,
            recoil: 0.0,
            recoil_side: 0.0,
            fall_roll: 0.0,
            fall_pitch: 0.0,
            jump_height: 0.0,
            jump_velocity: 0.0,
            gait: Gait::Idle,
            pose: Pose::Free,
            two_handed: false,
        },
        Visibility::Inherited,
        WorldAssetRoot(characters.male.clone()),
        model_transform(yaw),
    );
    commands
        .spawn((
            Name::new("Player"),
            Player,
            Visibility::Inherited,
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
        ))
        .with_children(|p| {
            p.spawn(model).observe(start_animation);
        });
}

/// Modèle posé au bas du collider ; son avant tourne avec `yaw` (lacet 0 = -Z, comme la caméra).
fn model_transform(yaw: f32) -> Transform {
    Transform::from_xyz(0.0, -HEIGHT / 2.0, 0.0)
        .with_rotation(Quat::from_rotation_y(yaw) * character::MODEL_FACING)
        .with_scale(Vec3::splat(MODEL_SCALE))
}

/// Conducteur assis à sa place, tête sous le toit (enfant de la voiture).
fn driver_transform(seat: Option<&DriverSeat>) -> Transform {
    let seat = seat.unwrap_or(&FALLBACK_SEAT);
    let fit = fit_driver(seat.hip, seat.roof, DRIVER_SCALE);
    Transform::from_translation(fit.origin)
        .with_rotation(character::MODEL_FACING)
        .with_scale(Vec3::splat(fit.scale))
}

fn body_rotation(yaw: f32, lean: f32, recoil: f32, recoil_side: f32, fall: Vec2) -> Quat {
    Quat::from_rotation_y(yaw)
        * Quat::from_rotation_z(lean + recoil_side * recoil * 0.12 + fall.x)
        * Quat::from_rotation_x(-recoil * 0.16 + fall.y)
        * character::MODEL_FACING
}

/// Scène chargée : le fichier de personnage contient un rig, mais pas de clips intégrés.
fn start_animation(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    anims: Res<PlayerAnims>,
) {
    let Some(animator) =
        character::add_animation_targets(ready.entity, &mut commands, &children, &names)
    else {
        error!("Impossible de trouver le squelette Armature du joueur");
        return;
    };
    if let Some(actor) = parents.get(ready.entity).ok().map(ChildOf::parent) {
        procedural::attach(
            ready.entity,
            actor,
            animator,
            0.0,
            &mut commands,
            &children,
            &names,
        );
    }
    commands.entity(animator).insert((
        AnimationGraphHandle(anims.graph.clone()),
        AnimationTransitions::new(),
        PlayerAnimator,
    ));
}

/// Allure selon la vitesse réelle (fondu de `ANIM_BLEND`), lecture calée sur la vitesse pour
/// ne pas glisser, et rotation du modèle vers sa direction de déplacement.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn animate_player(
    time: Res<Time>,
    mode: Res<State<PlayerMode>>,
    transition: Res<VehicleTransition>,
    keys: Res<ButtonInput<Action>>,
    anims: Option<Res<PlayerAnims>>,
    action: Res<PlayerAction>,
    cam: Res<OrbitCamera>,
    mut hits: MessageReader<Damage>,
    body: Single<(Entity, &LinearVelocity), With<Player>>,
    model: Single<(&mut Transform, &mut PlayerModel, Option<&ChildOf>)>,
    seats: Query<&DriverSeat>,
    mut animators: Query<
        (
            &mut AnimationPlayer,
            &mut AnimationTransitions,
            Option<&mut ProceduralLegs>,
        ),
        With<PlayerAnimator>,
    >,
) {
    let Some(anims) = anims else { return };
    let (mut tf, mut model, parent) = model.into_inner();
    let dt = time.delta_secs();
    if transition.preserve_enter_pose
        || transition.active.as_ref().is_some_and(|active| {
            matches!(active.kind, TransitionKind::Enter)
                && matches!(active.timeline.phase(), EntryPhase::Sit | EntryPhase::Close)
        })
    {
        // tant que le modèle n'est pas encore rattaché à la voiture, on ne le déplace pas
        if let Some(seat) = parent.and_then(|p| seats.get(p.parent()).ok()) {
            *tf = driver_transform(Some(seat));
        }
        for (mut player, mut transitions, _) in &mut animators {
            if player.animation(anims.driving).is_none() {
                transitions
                    .play(&mut player, anims.driving, ANIM_BLEND)
                    .repeat();
            }
        }
        return;
    }
    for hit in hits.read().filter(|hit| hit.target == body.0) {
        let local = Quat::from_rotation_y(-model.yaw) * Vec3::new(hit.dir.x, 0.0, hit.dir.y);
        model.recoil = 1.0;
        model.recoil_side = -local.x.signum();
        model.fall_roll = -local.x.signum() * 1.0;
        model.fall_pitch = local.z.signum() * 1.0;
        if model.jump_height <= 0.0 && action.pose != Pose::Down {
            model.jump_velocity = STARTLE_UPWARD_SPEED;
        }
    }
    model.recoil = (model.recoil - dt * 2.8).max(0.0);
    if *mode.get() != PlayerMode::OnFoot {
        model.jump_height = 0.0;
        model.jump_velocity = 0.0;
        for (mut player, mut transitions, rig) in &mut animators {
            if let Some(mut rig) = rig {
                rig.speed = 0.0;
                rig.stride_distance = 4.0 * MODEL_SCALE * 0.866;
                rig.airborne = false;
                rig.torso_pitch = 0.0;
            }
            if player.animation(anims.driving).is_none() {
                transitions
                    .play(&mut player, anims.driving, ANIM_BLEND)
                    .repeat();
            }
        }
        model.gait = Gait::Sprint;
        model.pose = Pose::Free;
        return;
    }
    if action.pose == Pose::Free && keys.just_pressed(Action::Jump) && model.jump_height <= 0.0 {
        model.jump_velocity = (2.0_f32 * 24.0 * 0.5).sqrt();
    }
    if action.pose == Pose::Down {
        model.jump_height = 0.0;
        model.jump_velocity = 0.0;
    } else if model.jump_height > 0.0 || model.jump_velocity > 0.0 {
        model.jump_height += model.jump_velocity * dt - 12.0 * dt * dt;
        model.jump_velocity -= 24.0 * dt;
        model.jump_height = model.jump_height.max(0.0);
        if model.jump_height == 0.0 {
            model.jump_velocity = 0.0;
        }
    }
    tf.translation.y = -HEIGHT / 2.0 + model.jump_height / MODEL_SCALE;
    // Coup, chute ou arme brandie (P41, P42) : le clip d'action remplace la marche ; il joue
    // une fois (en boucle pour la visée), et le modèle regarde où regarde la caméra.
    if action.pose != Pose::Free {
        for (_, _, rig) in &mut animators {
            if let Some(mut rig) = rig {
                rig.speed = 0.0;
                rig.stride_distance = 4.0 * MODEL_SCALE * 0.866;
                rig.airborne = model.jump_height > 0.02 || action.pose == Pose::Down;
                rig.torso_pitch = if action.pose == Pose::Aim {
                    -cam.pitch * 0.35
                } else if action.pose == Pose::Shoot {
                    0.06
                } else {
                    0.0
                } + model.recoil * 0.12;
            }
        }
        if !matches!(action.pose, Pose::Down) {
            model.yaw = ease_angle(model.yaw, cam.yaw, TURN_RATE * 2.0, time.delta_secs());
        }
        tf.rotation = body_rotation(
            model.yaw,
            model.lean,
            model.recoil,
            model.recoil_side,
            if action.pose == Pose::Down {
                Vec2::new(model.fall_roll, model.fall_pitch)
            } else {
                Vec2::ZERO
            },
        );
        if (model.pose, model.two_handed) != (action.pose, action.two_handed)
            && let Some(node) = anims.action(action.pose, action.two_handed)
        {
            for (mut player, mut transitions, _) in &mut animators {
                let a = transitions.play(&mut player, node, ANIM_BLEND / 2);
                if action.pose == Pose::Aim {
                    a.repeat();
                } else {
                    a.set_speed(1.4);
                }
            }
        }
        model.pose = action.pose;
        model.two_handed = action.two_handed;
        return;
    }
    let from_action = model.pose != Pose::Free;
    model.pose = Pose::Free;
    let v = body.1.0.with_y(0.0);
    let speed = v.length();
    let gait = gait_for_speed(speed, IDLE_BELOW, WALK_TROT_ABOVE, TROT_SPRINT_ABOVE);
    if speed >= IDLE_BELOW {
        let target = (-v.x).atan2(-v.z);
        let yaw_delta = (target - model.yaw + PI).rem_euclid(2.0 * PI) - PI;
        model.yaw = ease_angle(model.yaw, target, TURN_RATE, time.delta_secs());
        let target_lean = (-(yaw_delta / dt.max(1e-4)) * 0.035).clamp(-0.26, 0.26);
        model.lean += (target_lean - model.lean) * (1.0 - (-8.0 * dt).exp());
    } else {
        model.lean += (0.0 - model.lean) * (1.0 - (-8.0 * dt).exp());
    }
    tf.rotation = body_rotation(
        model.yaw,
        model.lean,
        model.recoil,
        model.recoil_side,
        Vec2::ZERO,
    );
    let rate = match gait {
        Gait::Idle => 1.0,
        Gait::Walk => playback_rate(speed, WALK_CLIP_SPEED),
        Gait::Trot => playback_rate(speed, TROT_CLIP_SPEED),
        Gait::Sprint => playback_rate(speed, SPRINT_CLIP_SPEED),
    };
    for (mut player, mut transitions, rig) in &mut animators {
        if let Some(mut rig) = rig {
            rig.speed = speed;
            rig.stride_distance = if gait == Gait::Sprint {
                4.0 * MODEL_SCALE
            } else {
                4.0 * MODEL_SCALE * 0.866
            };
            rig.airborne = model.jump_height > 0.02;
            rig.torso_pitch = 0.0;
        }
        if gait != model.gait || from_action || player.animation(anims.node(gait)).is_none() {
            transitions
                .play(&mut player, anims.node(gait), ANIM_BLEND)
                .repeat();
        }
        if let Some(active) = player.animation_mut(anims.node(gait)) {
            active.set_speed(rate);
        }
    }
    model.gait = gait;
}

/// Tenue (P40) : la teinte de la tenue portée multiplie la texture du personnage. S'applique
/// dès que la scène est chargée, puis à chaque changement de tenue.
fn apply_outfit(
    gear: Option<Res<Gear>>,
    model: Single<Entity, With<PlayerModel>>,
    children: Query<&Children>,
    names: Query<&Name>,
    handles: Query<&MeshMaterial3d<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut applied: Local<Option<usize>>,
) {
    let Some(gear) = gear else { return };
    if *applied == Some(gear.outfit) {
        return;
    }
    let tint = OUTFITS[gear.outfit.min(OUTFITS.len() - 1)].tint;
    let mut found = false;
    for e in children.iter_descendants(*model) {
        let Ok(name) = names.get(e) else { continue };
        if !(name.as_str().starts_with("Superhero") || name.as_str().starts_with("SuperHero")) {
            continue;
        }
        if let Ok(h) = handles.get(e)
            && let Some(mut m) = materials.get_mut(&h.0)
        {
            let alpha = m.base_color.alpha();
            m.base_color = Color::srgba(tint[0], tint[1], tint[2], alpha);
            found = true;
        }
    }
    if found {
        *applied = Some(gear.outfit);
    }
}

fn capture_cursor(mut cursor: Single<&mut CursorOptions>) {
    cursor.visible = false;
    cursor.grab_mode = CursorGrabMode::Locked;
}

/// Échap libère le curseur (et ouvre la pause, voir `hud::menu`) ; un clic gauche le recapture.
fn cursor_toggle(keys: Res<ButtonInput<Action>>, mut cursor: Single<&mut CursorOptions>) {
    if keys.just_pressed(Action::Pause) {
        cursor.visible = true;
        cursor.grab_mode = CursorGrabMode::None;
    } else if keys.just_pressed(Action::Pick) || keys.just_pressed(Action::Fire) {
        cursor.visible = false;
        cursor.grab_mode = CursorGrabMode::Locked;
    }
}

/// Un appui bref sur Shift bascule le trot; maintenir Shift déclenche le sprint.
fn update_gait_intent(
    time: Res<Time>,
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    mut intent: ResMut<GaitIntent>,
) {
    if *mode.get() != PlayerMode::OnFoot {
        intent.held_for = 0.0;
        intent.sprinting = false;
        return;
    }
    if keys.just_pressed(Action::Sprint) {
        intent.held_for = 0.0;
        intent.sprinting = false;
    }
    if keys.pressed(Action::Sprint) {
        intent.held_for += time.delta_secs();
        intent.sprinting = intent.held_for >= SPRINT_HOLD_SECS;
    } else {
        if keys.just_released(Action::Sprint) && !intent.sprinting {
            intent.trot = !intent.trot;
        }
        intent.held_for = 0.0;
        intent.sprinting = false;
    }
}

/// Marche relative à la caméra : on écrit directement la vitesse (pas de force).
fn walk(
    axes: Res<Axes>,
    keys: Res<ButtonInput<Action>>,
    intent: Res<GaitIntent>,
    cam: Res<OrbitCamera>,
    action: Res<PlayerAction>,
    mut player: Single<&mut LinearVelocity, With<Player>>,
) {
    if action.pose == Pose::Down {
        player.0 = Vec3::ZERO; // hors service : on ne bouge plus
        return;
    }
    let speed = if intent.sprinting && keys.pressed(Action::Sprint) {
        SPRINT_SPEED
    } else if intent.trot {
        TROT_SPEED
    } else {
        WALK_SPEED
    };
    // Stick incliné à moitié : on marche à moitié de la vitesse.
    player.0 = walk_velocity(
        axes.movement,
        cam.yaw,
        speed * axes.movement.length().min(1.0),
    );
}

/// Point au sol, à `dist` du flanc gauche de la voiture, à hauteur de la portière conducteur.
fn driver_door_point(car: &Transform, seat: Option<&DriverSeat>, dist: f32) -> Vec3 {
    let z = seat.unwrap_or(&FALLBACK_SEAT).hip.z;
    car.translation + car.rotation * Vec3::new(-dist, 0.0, z)
}

/// E à pied : commence la séquence de montée du véhicule le plus proche, à moins de `ENTER_RANGE`.
/// On monte toujours par la portière conducteur, à gauche.
fn request_enter(
    keys: Res<ButtonInput<Action>>,
    player: Single<(Entity, &Transform), With<Player>>,
    cars: Query<(Entity, &Transform, &LinearVelocity, Has<Traffic>), With<Vehicle>>,
    seats: Query<&DriverSeat>,
    mut transition: ResMut<VehicleTransition>,
    mut carjack: MessageWriter<CarJackRequest>,
    mut commands: Commands,
) {
    if transition.active.is_some() || !keys.just_pressed(Action::Interact) {
        return;
    }
    let Some(vehicle) = nearest_enterable(player.1.translation, cars.iter()) else {
        return;
    };
    let Ok((_, car_transform, _, is_traffic)) = cars.get(vehicle) else {
        return;
    };
    // côté +1 = gauche, celui du conducteur (voir `vehicle::body::loft::Door`)
    let side = 1.0;
    let approach = driver_door_point(car_transform, seats.get(vehicle).ok(), EXIT_SIDE - 0.3);
    transition.active = Some(ActiveTransition {
        vehicle,
        kind: TransitionKind::Enter,
        approach: approach.with_y(player.1.translation.y),
        exit_position: Vec3::ZERO,
        timeline: EntryTimeline::default(),
        skip_armed: false,
    });
    commands.entity(vehicle).insert(DoorIntent {
        side,
        open: false,
        busy: true,
    });
    if is_traffic {
        carjack.write(CarJackRequest {
            vehicle,
            attacker: player.1.translation,
        });
    }
}

/// La voiture la plus proche où le joueur peut monter (à moins de `ENTER_RANGE`). Une voiture du
/// trafic ne se vole qu'à l'arrêt (car-jacking, P34). Sert aussi à allumer « Monter » sur le
/// téléphone.
pub(crate) fn nearest_enterable<'a>(
    player: Vec3,
    cars: impl Iterator<Item = (Entity, &'a Transform, &'a LinearVelocity, bool)>,
) -> Option<Entity> {
    let flat = |p: Vec3| p.with_y(0.0);
    cars.filter(|(_, _, v, traffic)| !traffic || v.length() < crate::traffic::JACK_MAX_SPEED)
        .map(|(e, t, _, _)| (e, flat(t.translation).distance(flat(player))))
        .filter(|(_, d)| *d <= ENTER_RANGE)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(e, _)| e)
}

/// E en voiture : commence la séquence de sortie sous `EXIT_MAX_SPEED`, du côté libre.
fn request_exit(
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    cars: Query<(Entity, &DrivenBy, &Transform, &LinearVelocity), Without<Player>>,
    seats: Query<&DriverSeat>,
    player: Single<(Entity, &Transform), With<Player>>,
    spatial: SpatialQuery,
    mut transition: ResMut<VehicleTransition>,
    mut commands: Commands,
) {
    if *mode.get() != PlayerMode::Driving
        || transition.active.is_some()
        || !keys.just_pressed(Action::Interact)
    {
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
    // portière conducteur (gauche) d'abord ; à droite seulement si un mur bloque la gauche
    let seat = seats.get(car).ok();
    for (dist, side) in [(EXIT_SIDE, 1.0), (-EXIT_SIDE, -1.0)] {
        let pos = driver_door_point(tf, seat, dist).with_y(HEIGHT / 2.0);
        if spatial
            .shape_intersections(&capsule, pos, Quat::IDENTITY, &filter)
            .is_empty()
        {
            transition.active = Some(ActiveTransition {
                vehicle: car,
                kind: TransitionKind::Exit,
                approach: Vec3::ZERO,
                exit_position: pos,
                timeline: EntryTimeline::default(),
                skip_armed: false,
            });
            commands.entity(car).insert(DoorIntent {
                side,
                open: false,
                busy: true,
            });
            return;
        }
    }
    info!("Sortie refusée : pas de place libre à gauche ni à droite");
}

/// Fait avancer la séquence pure, anime le déplacement et n'émet la demande finale qu'à la fin.
fn advance_vehicle_transition(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    mut transition: ResMut<VehicleTransition>,
    mut player: Single<
        (Entity, &mut Transform, Option<&mut LinearVelocity>),
        (With<Player>, Without<Vehicle>),
    >,
    mut models: Query<(Entity, &PlayerModel, &mut Transform), (Without<Player>, Without<Vehicle>)>,
    cars: Query<&Transform, (With<Vehicle>, Without<Player>)>,
    seats: Query<&DriverSeat>,
    mut doors: Query<&mut DoorIntent>,
    mut enter: MessageWriter<EnterVehicleRequest>,
    mut exit: MessageWriter<ExitVehicleRequest>,
) {
    let Some(active) = transition.active.as_mut() else {
        if *mode.get() != PlayerMode::OnFoot {
            transition.preserve_enter_pose = false;
        }
        return;
    };
    let previous = active.timeline.phase();
    let shorten = active.skip_armed && keys.just_pressed(Action::Interact);
    active.skip_armed = true;
    let finished = active.timeline.advance(time.delta_secs(), shorten);
    let phase = active.timeline.phase();

    if matches!(active.kind, TransitionKind::Enter) && phase == EntryPhase::Approach {
        let delta = active.approach - player.1.translation;
        if let Some(velocity) = player.2.as_deref_mut() {
            velocity.0 = delta.with_y(0.0).normalize_or_zero() * ENTRY_WALK_SPEED;
        }
    } else if let Some(velocity) = player.2.as_deref_mut() {
        velocity.0 = Vec3::ZERO;
    }

    if let Ok(mut door) = doors.get_mut(active.vehicle) {
        door.open = matches!(phase, EntryPhase::Open | EntryPhase::Sit);
        door.busy = true;
    }

    if phase != previous {
        match (active.kind, phase) {
            (TransitionKind::Enter, EntryPhase::Sit) => {
                if let Ok((model, _, _)) = models.single_mut() {
                    commands.entity(model).insert((
                        ChildOf(active.vehicle),
                        driver_transform(seats.get(active.vehicle).ok()),
                    ));
                }
            }
            (TransitionKind::Exit, EntryPhase::Sit) => {
                if let (Ok((_, _, mut model_transform)), Ok(car_transform)) =
                    (models.single_mut(), cars.get(active.vehicle))
                {
                    let local = car_transform.rotation.inverse()
                        * (active.exit_position - car_transform.translation);
                    model_transform.translation = local;
                }
            }
            _ => {}
        }
    }

    if finished {
        if let Some(velocity) = player.2.as_deref_mut() {
            velocity.0 = Vec3::ZERO;
        }
        if let Ok(mut door) = doors.get_mut(active.vehicle) {
            door.open = false;
            door.busy = false;
        }
        let vehicle = active.vehicle;
        let kind = active.kind;
        let exit_position = active.exit_position;
        match kind {
            TransitionKind::Enter => {
                enter.write(EnterVehicleRequest { vehicle });
            }
            TransitionKind::Exit => {
                player.1.translation = exit_position;
                exit.write(ExitVehicleRequest);
            }
        }
        transition.active = None;
        transition.preserve_enter_pose = matches!(kind, TransitionKind::Enter);
    }
}

/// Monter : désactive le corps à pied et attache son modèle à la place conducteur.
fn on_enter_request(
    mut commands: Commands,
    mut requests: MessageReader<EnterVehicleRequest>,
    player: Single<Entity, With<Player>>,
    model: Single<Entity, With<PlayerModel>>,
    seats: Query<&DriverSeat>,
    mut next: ResMut<NextState<PlayerMode>>,
) {
    let Some(request) = requests.read().next() else {
        return;
    };
    commands.entity(*player).insert(RigidBodyDisabled);
    commands.entity(*model).insert((
        ChildOf(request.vehicle),
        driver_transform(seats.get(request.vehicle).ok()),
    ));
    next.set(PlayerMode::Driving);
}

/// Descendre : le joueur réapparaît là où la séquence de sortie l'a placé (on recopie le Transform
/// dans la Position avian, car un corps désactivé n'est pas synchronisé).
fn on_exit_request(
    mut commands: Commands,
    mut requests: MessageReader<ExitVehicleRequest>,
    mut player: Single<(Entity, &Transform, &mut Position), With<Player>>,
    model: Single<(Entity, &PlayerModel), With<PlayerModel>>,
    mut next: ResMut<NextState<PlayerMode>>,
) {
    if requests.read().next().is_some() {
        player.2.0 = player.1.translation;
        commands
            .entity(model.0)
            .insert((ChildOf(player.0), model_transform(model.1.yaw)));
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
    model: Single<(Entity, &PlayerModel), With<PlayerModel>>,
    mut cam: ResMut<OrbitCamera>,
    mut next: ResMut<NextState<PlayerMode>>,
) {
    if busted.read().count() == 0 {
        return;
    }
    commands
        .entity(model.0)
        .insert((ChildOf(player.0), model_transform(model.1.yaw)));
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
    cam.dist = CAM_DIST_FOOT;
    cam.boom = CAM_DIST_FOOT;
    cam.focus = pos;
    cam.focus_velocity = Vec3::ZERO;
    cam.dist_velocity = 0.0;
    cam.boom_velocity = 0.0;
    cam.yaw_velocity = 0.0;
    cam.wall_offset = 0.0;
    cam.wall_offset_velocity = 0.0;
    cam.look_idle = 0.0;
}

/// Caméra orbitale, première personne, vue arrière et contournement des murs.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn orbit_camera(
    time: Res<Time>,
    axes: Res<Axes>,
    sensitivity: Res<MouseSensitivity>,
    equipped: Res<crate::combat::guns::Equipped>,
    recoil: Res<crate::combat::guns::Fire>,
    cursor: Single<&CursorOptions>,
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    mut orbit: ResMut<OrbitCamera>,
    action: Res<PlayerAction>,
    player: Single<&Transform, (With<Player>, Without<Camera3d>)>,
    mut avatar: Single<&mut Visibility, With<PlayerModel>>,
    car: Query<(&Transform, Option<&DriverSeat>), DrivenCar>,
    mut cam: Single<&mut Transform, With<Camera3d>>,
    spatial: SpatialQuery,
    boundaries: Query<Entity, With<crate::map::Boundary>>,
) {
    let dt = time.delta_secs();
    if keys.just_pressed(Action::View) {
        orbit.view = match (*mode.get(), orbit.view) {
            (PlayerMode::OnFoot, CameraView::FirstPerson) => CameraView::ThirdPerson,
            (PlayerMode::OnFoot, _) => CameraView::FirstPerson,
            (PlayerMode::Driving, CameraView::ThirdPerson) => CameraView::FirstPerson,
            (PlayerMode::Driving, CameraView::FirstPerson) => CameraView::Rear,
            (PlayerMode::Driving, CameraView::Rear) => CameraView::ThirdPerson,
        };
    }
    if *mode.get() != PlayerMode::Driving && orbit.view == CameraView::Rear {
        orbit.view = CameraView::ThirdPerson;
    }
    **avatar = if orbit.view == CameraView::FirstPerson {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };

    let captured = cursor.grab_mode != CursorGrabMode::None;
    let mouse = if captured {
        axes.look_mouse
    } else {
        Vec2::ZERO
    };
    let delta = mouse + axes.look_pad;
    let sniper_scope = action.aiming && *mode.get() == PlayerMode::OnFoot && equipped.0 == Some(5);
    let k = CAM_SENSITIVITY * sensitivity.0 * if sniper_scope { 0.2 } else { 1.0 };
    if delta.length_squared() > 0.0 {
        orbit.look_idle = 0.0;
        orbit.yaw -= delta.x * k;
        orbit.yaw_velocity = 0.0;
        orbit.wall_offset_velocity = 0.0;
    } else {
        orbit.look_idle += dt;
    }
    orbit.pitch = (orbit.pitch + delta.y * k).clamp(PITCH_MIN, PITCH_MAX);
    let pitch = (orbit.pitch + recoil.kick).clamp(PITCH_MIN, PITCH_MAX);

    let (driving, seat) = car.single().ok().unzip();
    let recenter_rear = orbit.view == CameraView::Rear && delta == Vec2::ZERO;
    if let Some(car_tf) = driving
        && (recenter_rear || orbit.look_idle >= CAM_RECENTER_DELAY)
    {
        let back = car_tf.back();
        let rear_offset = if orbit.view == CameraView::Rear {
            PI
        } else {
            0.0
        };
        let target_yaw = back.x.atan2(back.z) + rear_offset;
        (orbit.yaw, orbit.yaw_velocity) = critically_damped_angle(
            orbit.yaw,
            orbit.yaw_velocity,
            target_yaw,
            CAM_RECENTER_OMEGA,
            dt,
        );
    }

    let is_first_person = orbit.view == CameraView::FirstPerson;
    let (target_focus, target_dist, shoulder) = match driving {
        Some(car_tf) => {
            let adjustment = if axes.throttle > 0.0 {
                CAM_DIST_ACCEL * axes.throttle
            } else {
                -CAM_DIST_BRAKE * axes.brake
            };
            (
                car_tf.translation + Vec3::Y * CAM_FOCUS_UP,
                CAM_DIST_CAR + adjustment,
                Vec3::ZERO,
            )
        }
        None => {
            let shift = if action.aiming { AIM_SHIFT } else { FOOT_SHIFT };
            (
                player.translation + Vec3::Y * CAM_FOCUS_UP,
                if action.aiming {
                    CAM_DIST_AIM
                } else {
                    CAM_DIST_FOOT
                },
                Vec3::new(orbit.yaw.cos(), 0.0, -orbit.yaw.sin()) * shift,
            )
        }
    };
    (orbit.focus, orbit.focus_velocity) = critically_damped_vec3(
        orbit.focus,
        orbit.focus_velocity,
        target_focus + shoulder,
        CAM_SPRING_OMEGA,
        dt,
    );
    (orbit.dist, orbit.dist_velocity) = critically_damped(
        orbit.dist,
        orbit.dist_velocity,
        target_dist,
        CAM_SPRING_OMEGA,
        dt,
    );

    if is_first_person {
        let camera_pos = driving.map_or(player.translation + Vec3::Y * 0.68, |car_tf| {
            let seat = seat.flatten().unwrap_or(&FALLBACK_SEAT);
            car_tf.transform_point(fit_driver(seat.hip, seat.roof, DRIVER_SCALE).eye)
        });
        cam.translation = camera_pos;
        cam.rotation = Quat::from_rotation_y(orbit.yaw) * Quat::from_rotation_x(-pitch);
        return;
    }

    // Anti-murs : une petite sphère part du point visé vers la position voulue ; seuls les
    // bâtiments l'arrêtent (pas les murs invisibles des bords). Cinq rayons permettent de
    // chercher une sortie latérale jusqu'à ±0,8 rad sans faire tourner la caméra brutalement.
    let filter = SpatialQueryFilter::from_mask(GameLayer::Building)
        .with_excluded_entities(boundaries.iter());
    let focus = orbit.focus;
    let distance = orbit.dist;
    let clear_distance = |yaw: f32| {
        let direction = orbit_position(Vec3::ZERO, yaw, pitch, 1.0);
        spatial
            .cast_shape(
                &Collider::sphere(CAM_PROBE_RADIUS),
                focus,
                Quat::IDENTITY,
                Dir3::new(direction).unwrap_or(Dir3::Z),
                &ShapeCastConfig::from_max_distance(distance),
                &filter,
            )
            .map_or(distance, |hit| {
                (hit.distance - CAM_WALL_MARGIN).clamp(CAM_MIN_DIST, distance)
            })
    };
    let (target_offset, _) = CAM_WALL_SWEEP
        .into_iter()
        .map(|offset| {
            let distance = clear_distance(orbit.yaw + offset);
            (offset, distance - offset.abs() * CAM_WALL_ANGLE_COST)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0.0, orbit.dist));
    (orbit.wall_offset, orbit.wall_offset_velocity) = critically_damped(
        orbit.wall_offset,
        orbit.wall_offset_velocity,
        target_offset,
        CAM_WALL_OMEGA,
        dt,
    );
    let yaw = orbit.yaw + orbit.wall_offset;
    let wall_distance = clear_distance(yaw);
    if wall_distance < orbit.boom {
        orbit.boom = wall_distance;
        orbit.boom_velocity = 0.0;
    } else {
        (orbit.boom, orbit.boom_velocity) = critically_damped(
            orbit.boom,
            orbit.boom_velocity,
            wall_distance.min(orbit.dist),
            CAM_WALL_OMEGA,
            dt,
        );
    }
    let dir = orbit_position(Vec3::ZERO, yaw, pitch, 1.0);
    cam.translation = orbit.focus + dir * orbit.boom;
    cam.look_at(orbit.focus, Vec3::Y);
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;

    /// Les indices utilisés désignent bien les clips attendus dans la bibliothèque glTF.
    #[test]
    fn animation_indices_match_file() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/");
        let glb = std::fs::read(format!("{path}models/characters/UAL1_Standard.glb"))
            .expect("GLB des animations");
        let len = u32::from_le_bytes(glb[12..16].try_into().expect("en-tête GLB")) as usize;
        let json: serde_json::Value =
            serde_json::from_slice(&glb[20..20 + len]).expect("JSON du GLB");
        let name = |i: usize| json["animations"][i]["name"].as_str().map(str::to_owned);
        assert_eq!(name(9).as_deref(), Some("Idle_Loop"));
        assert_eq!(name(42).as_deref(), Some("Walk_Loop"));
        assert_eq!(name(13).as_deref(), Some("Jog_Fwd_Loop"));
        assert_eq!(name(36).as_deref(), Some("Sprint_Loop"));
        assert_eq!(name(4).as_deref(), Some("Death01"));
        assert_eq!(name(25).as_deref(), Some("Punch_Jab"));
        assert_eq!(name(24).as_deref(), Some("Punch_Cross"));
        assert_eq!(name(39).as_deref(), Some("Sword_Attack"));
        assert_eq!(name(19).as_deref(), Some("Pistol_Aim_Neutral"));
        assert_eq!(name(23).as_deref(), Some("Pistol_Shoot"));
        assert_eq!(name(5).as_deref(), Some("Driving_Loop"));
        assert_eq!(name(10).as_deref(), Some("Idle_Talking_Loop"));
        assert_eq!(name(7).as_deref(), Some("Hit_Chest"));
        assert_eq!(name(8).as_deref(), Some("Hit_Head"));
    }

    fn press_e(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
        keys.clear();
        keys.press(Action::Interact);
        app.update(); // `just_pressed` ne vaut que pour cette image (comme en jeu)
        let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
        keys.release(Action::Interact);
        keys.clear();
        for _ in 0..(3 * 64) {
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
        .add_message::<CarJackRequest>()
        .init_resource::<VehicleTransition>()
        .init_resource::<ButtonInput<Action>>()
        .add_systems(
            Update,
            (
                request_enter.run_if(in_state(PlayerMode::OnFoot)),
                request_exit,
                advance_vehicle_transition,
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
                LinearVelocity::ZERO,
                RigidBody::Dynamic,
                Collider::capsule(RADIUS, HEIGHT - 2.0 * RADIUS),
            ))
            .id();
        app.world_mut().spawn((
            PlayerModel {
                yaw: 0.0,
                lean: 0.0,
                recoil: 0.0,
                recoil_side: 0.0,
                fall_roll: 0.0,
                fall_pitch: 0.0,
                jump_height: 0.0,
                jump_velocity: 0.0,
                gait: Gait::Idle,
                pose: Pose::Free,
                two_handed: false,
            },
            Transform::from_xyz(0.0, -HEIGHT / 2.0, 0.0),
            ChildOf(player),
        ));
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
