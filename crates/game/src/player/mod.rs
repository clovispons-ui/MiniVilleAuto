//! Joueur à pied : capsule (personnage généré par le code, voir `rig`), monter/descendre d'un véhicule, caméra 3e personne à la souris.

pub(crate) mod bike;
pub(crate) mod breakin;
pub(crate) mod character;
mod cutscene;
mod entry;
mod feel;
pub(crate) mod fishing;
mod hood;
pub(crate) mod skydive;
pub(crate) mod swim;
pub(crate) mod trunk;
pub(crate) use cutscene::{Cutscene, Shot};
pub mod logic;
pub(crate) mod rig;

use std::f32::consts::PI;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
pub(crate) use logic::look_at_angles;
use logic::{
    critically_damped, critically_damped_angle, critically_damped_vec3, ease_angle, fit_driver,
    flat_pitch, focus_height, orbit_position, settle, walk_velocity,
};
use serde::Deserialize;

use crate::airfield::{Aircraft, Tank};
use crate::boat::Boat;
use crate::combat::guns::{Equipped, Fire};
use crate::core::{
    AppState, Damage, DrivenBy, EnterVehicleRequest, ExitVehicleRequest, GameLayer, GameSet,
    MapData, Player, PlayerAction, PlayerBusted, PlayerMode, Pose, PulledOut, RoadGraph, Stolen,
    Traffic, Vehicle, VehicleHealth,
};
use crate::hud::minimap::MapOpen;
use crate::input::{Action, Axes};
use crate::interior::shop::ShopMenu;
use crate::interior::{Doors, InteractSet};
use crate::session::estate::Gear;
use crate::traffic::CarJackRequest;
use crate::vehicle::doors::DoorIntent;
use crate::vehicle::fleet::DriverSeat;
use crate::vehicle::lock::Lock;
use entry::{Phase as EntryPhase, Timeline as EntryTimeline};
use rig::{Humanoid, RigFactory, look::Look, pose::Act};

// --- Réglages ---
const RADIUS: f32 = 0.35;
pub(crate) const HEIGHT: f32 = 1.8;
/// Taille maximale du conducteur ; plus petit si le toit de la voiture est bas (`fit_driver`).
const DRIVER_SCALE: f32 = 0.92;
/// Place de secours (berline) si la voiture n'a pas de `DriverSeat`.
const FALLBACK_SEAT: DriverSeat = DriverSeat {
    hip: Vec3::new(-0.37, -0.07, -0.05),
    roof: 0.63,
};
const WALK_SPEED: f32 = 1.5;
const TROT_SPEED: f32 = 3.4;
const SPRINT_SPEED: f32 = 6.4;
const SPRINT_HOLD_SECS: f32 = 0.2;
/// Distance max (centre à centre, en plan) pour monter ; vitesse max du véhicule pour descendre.
const ENTER_RANGE: f32 = 3.0;
/// Durée (s) d'un plaquage, bras tendus.
const LUNGE_SECS: f32 = 0.45;
pub(crate) const EXIT_MAX_SPEED: f32 = 3.0;
/// Écart latéral du joueur au centre du véhicule à la sortie (demi-largeur 0,9 + rayon + marge).
const EXIT_SIDE: f32 = 1.6;
const ENTRY_WALK_SPEED: f32 = 3.4;
/// Le joueur est à la portière à moins de cette distance (m), et demi-dimensions d'une voiture
/// sans collider connu.
const ARRIVED: f32 = 0.25;
const FALLBACK_HALF: Vec3 = Vec3::new(0.9, 0.7, 2.25);
// Caméra.
const CAM_DIST_FOOT: f32 = 4.0;
const CAM_DIST_CAR: f32 = 7.0;
/// Char : plus gros, et sa tourelle ne doit pas cacher ce qu'il vise.
const CAM_DIST_TANK: f32 = 11.0;
const CAM_FOCUS_UP_TANK: f32 = 2.4;
/// Au-delà de cet écart (m) avec ce qu'elle suit, la caméra saute au lieu de glisser : à pleine
/// vitesse, le ressort ne traîne que d'une douzaine de mètres.
const CAM_JUMP: f32 = 25.0;
/// Écart de distance sous accélération ou freinage (m).
const CAM_DIST_ACCEL: f32 = 0.3;
const CAM_DIST_BRAKE: f32 = 0.5;

#[derive(Resource, Default)]
pub(crate) struct VehicleTransition {
    active: Option<ActiveTransition>,
}

impl VehicleTransition {
    /// En train de monter en voiture ou d'en descendre.
    pub fn running(&self) -> bool {
        self.active.is_some()
    }

    /// La voiture où il est en train de monter.
    pub fn boarding(&self) -> Option<Entity> {
        self.active
            .as_ref()
            .filter(|a| matches!(a.kind, TransitionKind::Enter))
            .map(|a| a.vehicle)
    }
}

/// Le joueur a-t-il les mains prises ? À terre ou menotté, en train de monter en voiture, ou dans
/// une scène : la touche E ne doit alors ouvrir ni porte, ni boutique, ni conversation.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Occupied<'w> {
    action: Option<Res<'w, PlayerAction>>,
    boarding: Option<Res<'w, VehicleTransition>>,
    scene: Option<Res<'w, Cutscene>>,
    dive: Option<Res<'w, skydive::Skydive>>,
    fishing: Option<Res<'w, fishing::Fishing>>,
    trunk: Option<Res<'w, trunk::Trunk>>,
}

impl Occupied<'_> {
    pub fn busy(&self) -> bool {
        self.helpless()
            || self.boarding.as_ref().is_some_and(|t| t.running())
            || self.scene.as_ref().is_some_and(|s| s.freezes())
            || self.dive.as_ref().is_some_and(|d| d.falling())
            || self.fishing.as_ref().is_some_and(|f| f.active())
            || self.trunk.as_ref().is_some_and(|t| t.open())
    }

    /// En l'air ou sur un toit : les portes de la rue sont hors d'atteinte.
    pub fn aloft(&self) -> bool {
        self.dive.as_ref().is_some_and(|d| d.aloft())
    }

    /// À terre, sonné ou menotté.
    pub fn helpless(&self) -> bool {
        self.action.as_ref().is_some_and(|a| a.pose.incapacitated())
    }
}

/// Un geste du joueur à pied que son corps joue à la place de sa pose normale (caresser un chien).
/// Marcher, viser ou frapper l'interrompt.
#[derive(Resource, Default)]
pub(crate) struct Gesture {
    act: Act,
    left: f32,
    /// Vers quoi il se tourne (plan XZ).
    face: Vec2,
    /// Se fait en courant ; sinon, sur place, accroupi (caresser un chien) ou debout (saluer).
    moving: bool,
    standing: bool,
}

impl Gesture {
    pub fn start(&mut self, act: Act, secs: f32, face: Vec2) {
        *self = Self {
            act,
            left: secs,
            face: face.normalize_or(Vec2::NEG_Y),
            moving: false,
            standing: false,
        };
    }

    /// Un bras tendu en pleine course (plaquer quelqu'un) : ne s'arrête pas en marchant.
    pub fn lunge(&mut self, face: Vec2) {
        self.start(Act::Grab, LUNGE_SECS, face);
        self.moving = true;
    }

    /// Un geste debout (saluer) : contrairement à `start`, il ne s'accroupit pas.
    pub fn wave(&mut self, act: Act, secs: f32, face: Vec2) {
        self.start(act, secs, face);
        self.standing = true;
    }

    pub fn active(&self) -> bool {
        self.left > 0.0
    }

    pub fn doing(&self, act: Act) -> bool {
        self.active() && self.act == act
    }

    pub fn stop(&mut self) {
        self.left = 0.0;
    }
}

/// Une nouvelle partie commence sans montée en cours ni allure gardée de la précédente.
fn forget_last_session(
    mut transition: ResMut<VehicleTransition>,
    mut intent: ResMut<GaitIntent>,
    mut shake: ResMut<feel::CameraShake>,
) {
    *transition = VehicleTransition::default();
    *intent = GaitIntent::default();
    *shake = feel::CameraShake::default();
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
/// Au-dessus des roues d'un avion ou d'un hélicoptère.
const CAM_FOCUS_UP_PLANE: f32 = 3.0;
const CAM_SENSITIVITY: f32 = 0.0025;
/// Inclinaison de la caméra (rad, positive vers le bas) : en voiture, à pied, et dans les yeux du
/// joueur, d'où l'on peut viser un toit ou un hélicoptère.
const PITCH_MIN: f32 = -0.1;
const PITCH_MIN_FOOT: f32 = -0.6;
const PITCH_MAX: f32 = 1.2;
const PITCH_EYE: f32 = 1.4;
/// La caméra à pied reste à cette hauteur du sol (m) quand on regarde vers le haut.
const CAM_GROUND: f32 = 0.3;
/// Yeux du joueur au-dessus de son centre (m).
const EYE_UP: f32 = 0.68;
/// Temps (s) pour porter l'œil à l'optique, et part du trajet où le corps laisse place aux mains.
const ADS_SECS: f32 = 0.2;
const ADS_SWAP: f32 = 0.5;
/// Portée du point gardé au centre de l'écran quand la vue passe de l'épaule à l'optique (m).
const ADS_HOLD_RANGE: f32 = 150.0;
/// Champ de vision à pied (degrés), référence de la sensibilité en visée.
pub(crate) const FOOT_FOV_DEG: f32 = 58.0;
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
/// Sous cette vitesse (m/s), le joueur est immobile et garde son cap.
const IDLE_BELOW: f32 = 0.2;
/// Durée (s) du glissement entre le trottoir et le siège, à la montée et à la descente.
const SEAT_SLIDE_SECS: f32 = 0.55;
/// Saut : hauteur (m) et gravité (m/s²).
const JUMP_HEIGHT: f32 = 0.5;
const JUMP_GRAVITY: f32 = 24.0;
/// Au-delà de cette hauteur (m), les jambes sont repliées.
const TUCK_HEIGHT: f32 = 0.22;
/// Rapidité (1/s) avec laquelle les pieds montent sur le trottoir ou en descendent.
const KERB_STEP_RATE: f32 = 18.0;
/// Plafond cherché jusqu'à cette hauteur (m) au-dessus du centre du corps, et rapidité avec
/// laquelle la caméra s'y plie (1/s).
const HEADROOM: f32 = 6.0;
const HEADROOM_RATE: f32 = 7.0;
/// Accroupi : vitesse (m/s), de combien l'œil descend (m), rapidité du mouvement (1/s).
const CROUCH_SPEED: f32 = 1.4;
const CROUCH_EYE_DROP: f32 = 0.52;
const CROUCH_RATE: f32 = 9.0;
/// Il se redresse d'autant pour viser par-dessus son abri.
const CROUCH_AIMING: f32 = 0.55;
/// Vivacité de la rotation du modèle vers sa direction de déplacement (1/s).
const TURN_RATE: f32 = 12.0;
/// Inclinaison en virage (rad par m/s et rad/s) et recul visible dans les bras.
const LEAN_GAIN: f32 = 0.006;
const RECOIL_POSE: f32 = 6.0;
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
    /// Accroupi : 0 debout, 1 en bas ; suivi par l'œil et par le corps.
    crouch: f32,
    /// Place libre au-dessus du centre du corps, sous un plafond (m, adoucie).
    headroom: f32,
    /// Œil dans l'optique : 0 à l'épaule, 1 dans la lunette.
    ads: f32,
    scoping: bool,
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
        self.pitch -= amount;
    }

    /// Le joueur vise depuis la voiture : la caméra ne revient pas derrière elle.
    pub(crate) fn hold_view(&mut self) {
        self.look_idle = 0.0;
    }

    /// Vue par les yeux du joueur : au choix (V), ou le temps de viser.
    pub(crate) fn is_first_person(&self) -> bool {
        self.view == CameraView::FirstPerson || self.ads >= ADS_SWAP
    }

    /// Avancée de l'œil vers l'optique, de 0 à 1.
    pub(crate) fn ads(&self) -> f32 {
        self.ads
    }

    /// Bornes de l'inclinaison : (vers le haut, vers le bas).
    fn pitch_range(&self, on_foot: bool) -> (f32, f32) {
        match (on_foot, self.view) {
            (true, CameraView::FirstPerson) => (-PITCH_EYE, PITCH_EYE),
            (true, _) if self.ads > 0.0 => (-PITCH_EYE, PITCH_EYE),
            (true, _) => (PITCH_MIN_FOOT, PITCH_MAX),
            (false, CameraView::FirstPerson) => (PITCH_MIN_FOOT, PITCH_MAX),
            (false, _) => (PITCH_MIN, PITCH_MAX),
        }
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
            crouch: 0.0,
            headroom: HEADROOM,
            ads: 0.0,
            scoping: false,
        }
    }
}

/// Modèle visuel du joueur, déplacé dans le véhicule pendant la conduite.
#[derive(Component, Default)]
struct PlayerModel {
    yaw: f32,
    /// Penché dans les virages (rad).
    lean: f32,
    jump_height: f32,
    jump_velocity: f32,
    /// La prochaine chute se fait face contre terre.
    face_down: bool,
    slide: Option<Slide>,
    /// Hauteur du sol sous les pieds (m) : celle de la bordure sur un trottoir, lissée.
    kerb: f32,
}

/// Le modèle passe d'une place à l'autre (siège, trottoir) au lieu de sauter.
#[derive(Clone, Copy)]
struct Slide {
    from: Transform,
    to: Transform,
    t: f32,
    act: Act,
}

impl Slide {
    fn at(&self) -> Transform {
        let u = (self.t / SEAT_SLIDE_SECS).clamp(0.0, 1.0);
        let u = u * u * (3.0 - 2.0 * u);
        Transform {
            translation: self.from.translation.lerp(self.to.translation, u),
            rotation: self.from.rotation.slerp(self.to.rotation, u),
            scale: self.from.scale.lerp(self.to.scale, u),
        }
    }
}

#[derive(Resource, Default)]
struct GaitIntent {
    held_for: f32,
    trot: bool,
    sprinting: bool,
}

/// Multiplicateur de la sensibilité de la souris (menu d'options, P23) : 1 = réglage d'origine.
#[derive(Resource, Debug, Clone, Copy, Reflect)]
#[reflect(Resource)]
pub struct MouseSensitivity(pub f32);

impl Default for MouseSensitivity {
    fn default() -> Self {
        Self(1.0)
    }
}

/// Monter dans une voiture, un bateau ou un appareil avec E. Ce qui se fait à portée de main
/// (caresser un chien, plaquer un voleur) prend la touche avant : `.before(BoardSet)`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct BoardSet;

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
            .add_systems(Startup, (spawn_camera, setup_title_tour))
            .add_systems(Update, title_camera)
            .add_systems(
                OnEnter(AppState::Playing),
                (forget_last_session, spawn_player, capture_cursor).chain(),
            )
            .add_systems(
                Update,
                (
                    cursor_toggle,
                    update_gait_intent,
                    // Après les portes et les conversations, qui prennent la touche E d'abord.
                    (
                        request_enter.run_if(in_state(PlayerMode::OnFoot)),
                        request_exit,
                    )
                        .in_set(BoardSet)
                        .after(InteractSet)
                        .run_if(in_state(AppState::Playing)),
                )
                    .in_set(GameSet::Input),
            )
            .init_resource::<breakin::BreakIn>()
            .init_resource::<Gesture>()
            .add_message::<breakin::BreakInNoise>()
            .add_systems(
                Update,
                (
                    (breakin::force_door, advance_vehicle_transition).chain(),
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
                (rejoin_body, animate_player, apply_outfit)
                    .chain()
                    .after(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                walk.run_if(in_state(AppState::Playing))
                    .run_if(in_state(PlayerMode::OnFoot)),
            );
        app.add_systems(OnExit(AppState::Playing), feel::reset_fov);
        cutscene::plugin(app);
        hood::plugin(app);
        bike::plugin(app);
        skydive::plugin(app);
        swim::plugin(app);
        fishing::plugin(app);
        trunk::plugin(app);
        rig::plugin(app);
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
    mut camera: Single<&mut Transform, crate::core::MainCamera>,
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
    mut people: RigFactory,
    mut cam: ResMut<OrbitCamera>,
) {
    let [x, z] = map.spawn;
    let [dx, dz] = crate::vehicle::road_dir_near(&map, [x, z]);
    let pos = Vec3::new(x, HEIGHT / 2.0, z);
    // La caméra regarde dans le sens de la route (lacet de -Z vers (dx, dz)).
    *cam = OrbitCamera {
        yaw: (-dx).atan2(-dz),
        dist: CAM_DIST_FOOT,
        boom: CAM_DIST_FOOT,
        focus: pos,
        ..default()
    };
    let yaw = cam.yaw;
    let model = people.spawn(&mut commands, Look::player(0), 0.3, model_transform(yaw));
    commands
        .entity(model)
        .insert((Name::new("PlayerModel"), PlayerModel { yaw, ..default() }));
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
                [
                    GameLayer::Building,
                    GameLayer::Vehicle,
                    GameLayer::Police,
                    GameLayer::Prop,
                ],
            ),
            LockedAxes::ROTATION_LOCKED.lock_translation_y(),
            GravityScale(0.0),
            Friction::ZERO,
            Restitution::ZERO,
            SweptCcd::default(),
            TransformInterpolation,
        ))
        .add_child(model);
}

/// Modèle posé au bas du collider ; son avant tourne avec `yaw` (lacet 0 = -Z, comme la caméra).
fn model_transform(yaw: f32) -> Transform {
    Transform::from_xyz(0.0, -HEIGHT / 2.0, 0.0)
        .with_rotation(Quat::from_rotation_y(yaw) * character::MODEL_FACING)
}

/// Conducteur assis à sa place, tête sous le toit (enfant de la voiture).
fn driver_transform(seat: Option<&DriverSeat>) -> Transform {
    let seat = seat.unwrap_or(&FALLBACK_SEAT);
    let fit = fit_driver(seat.hip, seat.roof, DRIVER_SCALE);
    Transform::from_translation(fit.origin)
        .with_rotation(character::MODEL_FACING)
        .with_scale(Vec3::splat(fit.scale))
}

/// Pose du joueur (`rig`) selon ce qu'il fait, rotation du modèle vers sa direction, saut et
/// passage de la portière au siège.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn animate_player(
    time: Res<Time>,
    keys: Res<ButtonInput<Action>>,
    axes: Res<Axes>,
    action: Res<PlayerAction>,
    cam: Res<OrbitCamera>,
    equipped: Res<Equipped>,
    fire: Res<Fire>,
    (shop, scene, run, mut gesture): (
        Res<ShopMenu>,
        Res<Cutscene>,
        Res<breakin::BreakIn>,
        ResMut<Gesture>,
    ),
    (trunk, fishing): (Res<trunk::Trunk>, Res<fishing::Fishing>),
    mut hits: MessageReader<Damage>,
    kerb: Option<Res<crate::map::Kerb>>,
    body: Single<(Entity, &LinearVelocity, &Transform), With<Player>>,
    model: Single<
        (
            &mut Transform,
            &mut PlayerModel,
            &mut Humanoid,
            Option<&ChildOf>,
        ),
        Without<Player>,
    >,
) {
    let (mut tf, mut model, mut person, parent) = model.into_inner();
    let dt = time.delta_secs();
    if let Some(mut slide) = model.slide {
        slide.t += dt;
        *tf = slide.at();
        person.act = slide.act;
        // Sorti de la voiture, il reste debout à côté le temps que la portière se referme.
        let hold = slide.t < SEAT_SLIDE_SECS || slide.act == Act::Free;
        model.slide = hold.then_some(slide);
    }
    for hit in hits.read().filter(|hit| hit.target == body.0) {
        person.hit(hit.dir);
        // Poussé dans le dos : la chute se fait vers l'avant.
        let facing = Quat::from_rotation_y(model.yaw) * Vec3::NEG_Z;
        model.face_down = hit.dir.dot(Vec2::new(facing.x, facing.z)) > 0.0;
    }
    if parent.is_none_or(|p| p.parent() != body.0) {
        // Dans la voiture : la place est tenue par le glissement ou par `on_enter_request`.
        model.jump_height = 0.0;
        model.jump_velocity = 0.0;
        person.airborne = 0.0;
        person.crouch = 0.0;
        person.steer = -axes.steer;
        if model.slide.is_none() {
            person.act = Act::Drive;
        }
        return;
    }

    if action.pose == Pose::Free
        && action.held <= 0.0 // tenu par un agent, Espace sert à se débattre
        && keys.just_pressed(Action::Jump)
        // Espace et A valident aussi un achat et passent une scène.
        && shop.open.is_none()
        && !shop.just_closed
        && !trunk.open()
        && !fishing.active()
        && !scene.freezes()
        && model.jump_height <= 0.0
    {
        model.jump_velocity = (2.0 * JUMP_GRAVITY * JUMP_HEIGHT).sqrt();
    }
    if action.pose.incapacitated() {
        model.jump_height = 0.0;
        model.jump_velocity = 0.0;
    } else if model.jump_height > 0.0 || model.jump_velocity > 0.0 {
        model.jump_height += model.jump_velocity * dt - 0.5 * JUMP_GRAVITY * dt * dt;
        model.jump_velocity -= JUMP_GRAVITY * dt;
        if model.jump_height <= 0.0 {
            model.jump_height = 0.0;
            model.jump_velocity = 0.0;
        }
    }
    // Sur un trottoir, les pieds sont sur la dalle (le corps physique reste à hauteur fixe).
    let at = body.2.translation;
    let ground = kerb.as_ref().map_or(0.0, |k| k.height([at.x, at.z]));
    model.kerb += (ground - model.kerb) * (1.0 - (-KERB_STEP_RATE * dt).exp());
    tf.translation = Vec3::new(0.0, -HEIGHT / 2.0 + model.kerb + model.jump_height, 0.0);
    tf.scale = Vec3::ONE;
    person.airborne = (model.jump_height / TUCK_HEIGHT).min(1.0);
    person.crouch = cam.crouch * (1.0 - person.airborne);

    let long = equipped
        .0
        .and_then(|i| crate::combat::rules::WEAPONS.get(i))
        .is_some_and(|w| w.two_handed);
    let act = match action.pose {
        Pose::Free if long => Act::Carry,
        Pose::Free => Act::Free,
        Pose::PunchRight => Act::PunchRight,
        Pose::PunchLeft => Act::PunchLeft,
        Pose::Kick => Act::Kick,
        Pose::Aim | Pose::Shoot => Act::Aim {
            long: action.two_handed,
        },
        Pose::Down | Pose::Stunned => Act::Down {
            face_down: model.face_down,
        },
        Pose::HandsUp => Act::HandsUp,
        Pose::Cuffed => Act::Cuffed,
    };
    // Bouger ou se battre met fin au geste.
    let walks = body.1.0.xz().length() > IDLE_BELOW && !gesture.moving;
    let busy = action.pose != Pose::Free || walks;
    gesture.left = if busy {
        0.0
    } else {
        (gesture.left - dt).max(0.0)
    };
    let doing = gesture.active().then_some((gesture.act, gesture.face));
    let forcing = run.act().map(|act| (act, run.facing));
    let doing = forcing.or(doing);
    if gesture.active() && !gesture.moving && !gesture.standing {
        person.crouch = 1.0 - person.airborne;
    }
    person.act = doing.map_or(act, |d| d.0);
    person.aim_pitch = -cam.pitch;
    person.kick((fire.kick * RECOIL_POSE).min(1.0));

    let v = body.1.0.with_y(0.0);
    let old = model.yaw;
    if let Some((_, face)) = doing {
        // Tourné vers la portière qu'il force, ou le chien qu'il caresse.
        model.yaw = ease_angle(old, (-face.x).atan2(-face.y), TURN_RATE, dt);
    } else if matches!(action.pose, Pose::Free | Pose::HandsUp) {
        // Le corps se tourne vers sa direction de déplacement.
        if v.length() >= IDLE_BELOW {
            model.yaw = ease_angle(old, (-v.x).atan2(-v.z), TURN_RATE, dt);
        }
    } else if !action.pose.incapacitated() {
        // Coup ou arme brandie : le corps suit la caméra, les jambes marchent de côté.
        model.yaw = ease_angle(old, cam.yaw, TURN_RATE * 2.0, dt);
    }
    let spin = ((model.yaw - old + PI).rem_euclid(2.0 * PI) - PI) / dt.max(1e-4);
    let lean = (spin * v.length() * LEAN_GAIN).clamp(-0.2, 0.2);
    model.lean += (lean - model.lean) * (1.0 - (-8.0 * dt).exp());
    tf.rotation = Quat::from_rotation_y(model.yaw)
        * Quat::from_rotation_z(model.lean)
        * character::MODEL_FACING;
}

/// Tenue portée (P40) : le personnage est rhabillé à chaque changement.
fn apply_outfit(
    mut commands: Commands,
    gear: Option<Res<Gear>>,
    mut person: Single<&mut Humanoid, With<PlayerModel>>,
    mut people: RigFactory,
) {
    let Some(gear) = gear else { return };
    let look = Look::player(gear.outfit);
    if *person.look() != look {
        people.dress(&mut commands, &mut person, look);
    }
}

/// À pied, le modèle est toujours celui du corps : si une autre voie que la descente normale
/// (mort au volant, voiture détruite) l'a laissé dans une voiture, il revient sur le joueur.
fn rejoin_body(
    mut commands: Commands,
    mode: Res<State<PlayerMode>>,
    next: Res<NextState<PlayerMode>>,
    transition: Res<VehicleTransition>,
    player: Single<Entity, With<Player>>,
    mut model: Single<(Entity, &mut PlayerModel, Option<&ChildOf>)>,
) {
    // Changement d'état en attente : `on_enter_request` vient d'asseoir le modèle, mais « au
    // volant » ne vaudra qu'à l'image suivante.
    let changing = !matches!(*next, NextState::Unchanged);
    if *mode.get() != PlayerMode::OnFoot || changing || transition.active.is_some() {
        return;
    }
    if model.2.is_none_or(|p| p.parent() != *player) {
        model.1.slide = None;
        commands
            .entity(model.0)
            .insert((ChildOf(*player), model_transform(model.1.yaw)));
    }
}

fn capture_cursor(mut cursor: Single<&mut CursorOptions>) {
    cursor.visible = false;
    cursor.grab_mode = CursorGrabMode::Locked;
}

/// Échap libère le curseur (et ouvre la pause, voir `hud::menu`) ; un clic gauche le recapture.
/// Sur la carte ouverte, le clic pose une destination : le curseur reste libre, et l'arme se tait.
fn cursor_toggle(
    keys: Res<ButtonInput<Action>>,
    map: Option<Res<MapOpen>>,
    mut cursor: Single<&mut CursorOptions>,
) {
    if map.is_some_and(|m| m.0) {
        return;
    }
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
    mut action: ResMut<PlayerAction>,
) {
    if *mode.get() != PlayerMode::OnFoot || action.pose.incapacitated() {
        intent.held_for = 0.0;
        intent.sprinting = false;
        action.crouched = false;
        return;
    }
    if keys.just_pressed(Action::Crouch) {
        action.crouched = !action.crouched;
        intent.trot = false;
    } else if action.crouched
        && (intent.sprinting || keys.just_pressed(Action::Jump) || action.held > 0.0)
    {
        action.crouched = false; // courir ou sauter relève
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
    transition: Res<VehicleTransition>,
    shop: Res<ShopMenu>,
    (scene, riding): (Res<Cutscene>, Res<bike::Riding>),
    (dive, swim): (Res<skydive::Skydive>, Res<swim::Swim>),
    (trunk, haul): (Res<trunk::Trunk>, Res<crate::mission::Haul>),
    mut player: Single<&mut LinearVelocity, With<Player>>,
) {
    if riding.0.is_some() || dive.falling() || swim.wet() {
        return; // `bike::ride`, `skydive::fall` ou `swim::paddle` le fait avancer
    }
    if transition.active.is_some() {
        return; // `advance_vehicle_transition` le mène à la portière
    }
    // À terre, menotté ou dans une scène : on ne bouge plus (sans frottement, il faut annuler la
    // vitesse, pas seulement cesser de l'écrire). Dans une boutique ou au coffre, les flèches
    // choisissent.
    let menu = shop.open.is_some() || trunk.open();
    if action.pose.incapacitated() || menu || scene.freezes() {
        player.0 = Vec3::ZERO;
        return;
    }
    let speed = if action.crouched {
        CROUCH_SPEED
    } else if action.aiming {
        WALK_SPEED // on ne court pas l'œil dans la lunette
    } else if intent.sprinting && keys.pressed(Action::Sprint) {
        SPRINT_SPEED * haul.pace()
    } else if intent.trot {
        TROT_SPEED
    } else {
        WALK_SPEED
    };
    // Stick incliné à moitié : on marche à moitié de la vitesse.
    player.0 = walk_velocity(
        axes.movement,
        cam.yaw,
        speed * axes.movement.length().min(1.0) * (1.0 - action.held),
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
    (cars, broken): (
        Query<Enterable, (With<Vehicle>, Without<crate::traffic::Broken>)>,
        Query<Enterable, (With<Vehicle>, With<crate::traffic::Broken>)>,
    ),
    (seats, locks): (Query<&DriverSeat>, Query<(), With<Lock>>),
    bodies: Query<&Collider>,
    doors: Option<Res<Doors>>,
    action: Res<PlayerAction>,
    (scene, fishing): (Option<Res<Cutscene>>, Option<Res<fishing::Fishing>>),
    mut transition: ResMut<VehicleTransition>,
    mut carjack: MessageWriter<CarJackRequest>,
    mut notices: MessageWriter<crate::input::feedback::Notice>,
    mut commands: Commands,
) {
    if transition.active.is_some()
        || action.pose.incapacitated()
        || scene.is_some_and(|s| s.freezes())
        || fishing.is_some_and(|f| f.active()) // E mouline
        || !keys.just_pressed(Action::Interact)
    {
        return;
    }
    let me = player.1.translation.xz();
    // Une porte plus proche que la voiture garde la touche E.
    let door_first = |car: &Transform| {
        let dist = car.translation.xz().distance(me);
        doors.as_ref().is_some_and(|d| d.closer_than(me, dist))
    };
    let Some(vehicle) = nearest_enterable(player.1.translation, cars.iter()) else {
        // Rien d'autre à portée qu'une voiture en panne : on dit pourquoi il ne se passe rien.
        let dead =
            nearest_enterable(player.1.translation, broken.iter()).and_then(|e| broken.get(e).ok());
        if dead.is_some_and(|(_, tf, ..)| !door_first(tf)) {
            notices.write(crate::input::feedback::Notice(
                "LE MOTEUR NE DÉMARRE PAS".into(),
            ));
        }
        return;
    };
    let Ok((_, car_transform, _, is_traffic, _)) = cars.get(vehicle) else {
        return;
    };
    if door_first(car_transform) {
        return;
    }
    // côté +1 = gauche, celui du conducteur (voir `vehicle::body::loft::Door`)
    let side = 1.0;
    let half = half_size(bodies.get(vehicle).ok());
    let approach = driver_door_point(
        car_transform,
        seats.get(vehicle).ok(),
        half.x + RADIUS + 0.06,
    );
    transition.active = Some(ActiveTransition {
        vehicle,
        kind: TransitionKind::Enter,
        approach: approach.with_y(player.1.translation.y),
        exit_position: Vec3::ZERO,
        timeline: if locks.contains(vehicle) {
            EntryTimeline::locked()
        } else {
            EntryTimeline::default()
        },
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

/// Ce qu'on lit d'une voiture pour savoir si le joueur peut y monter : entité, position, vitesse,
/// voiture du trafic ?, santé.
pub(crate) type Enterable = (
    Entity,
    &'static Transform,
    &'static LinearVelocity,
    Has<Traffic>,
    Option<&'static VehicleHealth>,
);

/// La voiture la plus proche où le joueur peut monter (à moins de `ENTER_RANGE`) : pas une épave,
/// et une voiture du trafic ne se vole qu'à l'arrêt (car-jacking, P34). Sert aussi à allumer
/// « Monter » sur le téléphone.
pub(crate) fn nearest_enterable<'a>(
    player: Vec3,
    cars: impl Iterator<
        Item = (
            Entity,
            &'a Transform,
            &'a LinearVelocity,
            bool,
            Option<&'a VehicleHealth>,
        ),
    >,
) -> Option<Entity> {
    let flat = |p: Vec3| p.with_y(0.0);
    // Pas depuis un toit ou sous un parachute.
    cars.filter(|(_, t, ..)| (t.translation.y - player.y).abs() < 3.0)
        .filter(|(_, _, v, traffic, _)| !traffic || v.length() < crate::traffic::JACK_MAX_SPEED)
        .filter(|(.., hp)| hp.is_none_or(|h| h.hp > 0.0))
        .map(|(e, t, ..)| (e, flat(t.translation).distance(flat(player))))
        .filter(|(_, d)| *d <= ENTER_RANGE)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(e, _)| e)
}

/// E en voiture, ou agents qui l'en sortent (`PulledOut`) : commence la séquence de sortie sous `EXIT_MAX_SPEED`, du côté libre.
fn request_exit(
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    cars: Query<
        (
            Entity,
            &DrivenBy,
            &Transform,
            &LinearVelocity,
            Option<&Collider>,
        ),
        (Without<Player>, Without<Aircraft>, Without<Boat>),
    >,
    seats: Query<&DriverSeat>,
    player: Single<(Entity, &Transform), With<Player>>,
    spatial: SpatialQuery,
    mut pulled: MessageReader<PulledOut>,
    mut transition: ResMut<VehicleTransition>,
    mut commands: Commands,
) {
    // Sorti de force par la police : pas de touche à presser.
    let forced = pulled.read().count() > 0;
    if *mode.get() != PlayerMode::Driving
        || transition.active.is_some()
        || !(forced || keys.just_pressed(Action::Interact))
    {
        return;
    }
    let Some((car, _, tf, vel, body)) = cars.iter().find(|(_, d, ..)| d.0 == player.0) else {
        return;
    };
    if !forced && vel.length() >= EXIT_MAX_SPEED {
        info!("Sortie refusée : roule trop vite ({:.1} m/s)", vel.length());
        return;
    }
    let capsule = Collider::capsule(RADIUS, HEIGHT - 2.0 * RADIUS);
    // Le décor compte : on ne descend pas dans un lampadaire ni dans une chaise de terrasse.
    let filter = SpatialQueryFilter::from_mask([
        GameLayer::Building,
        GameLayer::Vehicle,
        GameLayer::Police,
        GameLayer::Prop,
    ])
    .with_excluded_entities([car]);
    // portière conducteur (gauche) d'abord ; à droite seulement si un mur bloque la gauche
    let seat = seats.get(car).ok();
    let reach = EXIT_SIDE.max(half_size(body).x + RADIUS + 0.2);
    for (dist, side) in [(reach, 1.0), (-reach, -1.0)] {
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

/// Demi-dimensions d'une voiture, lues sur son collider.
fn half_size(body: Option<&Collider>) -> Vec3 {
    body.map_or(FALLBACK_HALF, |b| {
        b.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0).size() / 2.0
    })
}

/// Prochain point à rejoindre pour aller de `from` à `to` sans traverser la voiture, dans son
/// repère (x : droite, y : arrière ; `half` : demi-dimensions, rayon du corps compris). S'il faut
/// en faire le tour, on passe par le coin de l'extrémité la plus proche.
fn around_car(from: Vec2, to: Vec2, half: Vec2) -> Vec2 {
    let side = to.x.signum();
    if from.x * side >= half.x - 0.05 {
        return to; // déjà du bon côté
    }
    let end = if from.y >= 0.0 { 1.0 } else { -1.0 };
    let corner = half + Vec2::splat(0.12);
    if from.y.abs() < half.y {
        // De l'autre côté : d'abord longer la voiture jusqu'au bout.
        Vec2::new(from.x.signum() * corner.x.max(from.x.abs()), end * corner.y)
    } else {
        Vec2::new(side * corner.x, end * corner.y)
    }
}

/// `world` exprimé dans le repère de la voiture `car` (à l'échelle 1).
fn local_to(car: &Transform, world: &Transform) -> Transform {
    let inverse = car.rotation.inverse();
    Transform {
        translation: inverse * (world.translation - car.translation),
        rotation: inverse * world.rotation,
        scale: world.scale,
    }
}

/// Fait avancer la séquence pure, anime le déplacement et n'émet la demande finale qu'à la fin.
fn advance_vehicle_transition(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<Action>>,
    action: Res<PlayerAction>,
    mut transition: ResMut<VehicleTransition>,
    mut player: Single<
        (Entity, &mut Transform, Option<&mut LinearVelocity>),
        (With<Player>, Without<Vehicle>),
    >,
    mut models: Query<
        (Entity, &mut PlayerModel, &GlobalTransform, &Transform),
        (Without<Player>, Without<Vehicle>),
    >,
    cars: Query<(&Transform, Option<&Collider>), (With<Vehicle>, Without<Player>)>,
    seats: Query<&DriverSeat>,
    mut doors: Query<&mut DoorIntent>,
    mut enter: MessageWriter<EnterVehicleRequest>,
    mut exit: MessageWriter<ExitVehicleRequest>,
) {
    let Some(active) = transition.active.as_mut() else {
        return;
    };
    // Tué, sonné ou menotté pendant la montée (ou tué pendant la descente) : la séquence s'arrête
    // là, `rejoin_body` ramène le modèle sur le corps.
    // Même chose si la voiture a disparu entre-temps.
    let entering = matches!(active.kind, TransitionKind::Enter);
    let car = cars.get(active.vehicle).ok();
    if car.is_none() || action.pose == Pose::Down || (entering && action.pose.incapacitated()) {
        if let Ok(mut door) = doors.get_mut(active.vehicle) {
            door.open = false;
            door.busy = false;
        }
        transition.active = None;
        return;
    }
    let previous = active.timeline.phase();
    let shorten = active.skip_armed && keys.just_pressed(Action::Interact);
    active.skip_armed = true;
    // Il marche jusqu'à la portière, en contournant la voiture s'il est du mauvais côté.
    let mut walk_to = Vec3::ZERO;
    if let (true, EntryPhase::Approach, Some((car, body))) = (entering, previous, car) {
        let half = half_size(body);
        let flat = |world: Vec3| (car.rotation.inverse() * (world - car.translation)).xz();
        let next = around_car(
            flat(player.1.translation),
            flat(active.approach),
            half.xz() + Vec2::splat(RADIUS),
        );
        walk_to = (car.rotation * Vec3::new(next.x, 0.0, next.y) + car.translation
            - player.1.translation)
            .with_y(0.0);
    }
    let arrived = !entering || {
        let left = active.approach - player.1.translation;
        left.with_y(0.0).length() < ARRIVED
    };
    let finished = active.timeline.advance(time.delta_secs(), shorten, arrived);
    let phase = active.timeline.phase();

    if entering && phase == EntryPhase::Approach {
        if let Some(velocity) = player.2.as_deref_mut() {
            // Ralentit sur la fin au lieu d'osciller autour du but.
            velocity.0 = (walk_to * 8.0).clamp_length_max(ENTRY_WALK_SPEED);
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
                if let (Ok((model, mut state, global, _)), Some((car, _))) =
                    (models.single_mut(), car)
                {
                    let from = local_to(car, &global.compute_transform());
                    state.slide = Some(Slide {
                        from,
                        to: driver_transform(seats.get(active.vehicle).ok()),
                        t: 0.0,
                        act: Act::Drive,
                    });
                    commands
                        .entity(model)
                        .insert((ChildOf(active.vehicle), from));
                }
            }
            (TransitionKind::Exit, EntryPhase::Sit) => {
                if let (Ok((_, mut state, _, seated)), Some((car, _))) = (models.single_mut(), car)
                {
                    // Debout à côté de la voiture, tourné comme elle.
                    let forward = car.forward();
                    state.yaw = (-forward.x).atan2(-forward.z);
                    let standing = Transform::from_translation(active.exit_position.with_y(0.0))
                        .with_rotation(Quat::from_rotation_y(state.yaw) * character::MODEL_FACING);
                    state.slide = Some(Slide {
                        from: *seated,
                        to: local_to(car, &standing),
                        t: 0.0,
                        act: Act::Free,
                    });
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
                // Descente raccourcie : l'étape qui le tourne comme la voiture a pu être sautée.
                if let (Ok((_, mut state, ..)), Some((car, _))) = (models.single_mut(), car) {
                    let forward = car.forward();
                    state.yaw = (-forward.x).atan2(-forward.z);
                }
                player.1.translation = exit_position;
                exit.write(ExitVehicleRequest);
            }
        }
        transition.active = None;
    }
}

/// Fait descendre le joueur sans séquence, à `pos` : voiture livrée, rangée au garage, arrestation,
/// mort au volant. À appeler AVANT de supprimer la voiture : le modèle du joueur en est l'enfant
/// et disparaîtrait avec elle.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct StepOut<'w, 's> {
    pub player:
        Single<'w, 's, (Entity, &'static mut Transform, &'static mut Position), With<Player>>,
    model: Query<'w, 's, (Entity, &'static mut PlayerModel)>,
    mode: ResMut<'w, NextState<PlayerMode>>,
}

impl StepOut<'_, '_> {
    pub fn to(&mut self, commands: &mut Commands, pos: Vec3) {
        // Corps désactivé au volant : on écrit aussi la Position avian (voir `on_exit_request`).
        self.player.1.translation = pos;
        self.player.2.0 = pos;
        let player = self.player.0;
        for (model, mut state) in &mut self.model {
            state.slide = None;
            commands
                .entity(model)
                .insert((ChildOf(player), model_transform(state.yaw)));
        }
        commands
            .entity(player)
            .remove::<RigidBodyDisabled>()
            .insert((Visibility::Inherited, LinearVelocity::ZERO));
        self.mode.set(PlayerMode::OnFoot);
    }
}

/// Monter : désactive le corps à pied et attache son modèle à la place conducteur.
fn on_enter_request(
    mut commands: Commands,
    mut requests: MessageReader<EnterVehicleRequest>,
    player: Single<Entity, With<Player>>,
    mut model: Single<(Entity, &mut PlayerModel)>,
    seats: Query<&DriverSeat>,
    mut next: ResMut<NextState<PlayerMode>>,
) {
    let Some(request) = requests.read().next() else {
        return;
    };
    commands.entity(*player).insert(RigidBodyDisabled);
    model.1.slide = None;
    commands.entity(model.0).insert((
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
    mut model: Single<(Entity, &mut PlayerModel)>,
    mut next: ResMut<NextState<PlayerMode>>,
) {
    if requests.read().next().is_some() {
        player.2.0 = player.1.translation;
        model.1.slide = None;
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
    mut step_out: StepOut,
    mut cam: ResMut<OrbitCamera>,
) {
    if busted.read().count() == 0 {
        return;
    }
    let station = Vec2::from(map.police_station);
    let at = graph
        .nearest_node(map.police_station)
        .and_then(|n| graph.nodes.get(n as usize))
        .map_or(station, |&p| Vec2::from(p));
    let pos = Vec3::new(at.x, HEIGHT / 2.0, at.y);
    step_out.to(&mut commands, pos);
    let player = step_out.player.0;
    for (car, driver, stolen) in &cars {
        if stolen || driver.is_some_and(|d| d.0 == player) {
            commands.entity(car).despawn();
        }
    }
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
    (equipped, recoil): (
        Res<crate::combat::guns::Equipped>,
        Res<crate::combat::guns::Fire>,
    ),
    cursor: Single<&CursorOptions>,
    keys: Res<ButtonInput<Action>>,
    (mode, scene, dive): (Res<State<PlayerMode>>, Res<Cutscene>, Res<skydive::Skydive>),
    mut orbit: ResMut<OrbitCamera>,
    action: Res<PlayerAction>,
    player: Single<&Transform, (With<Player>, Without<Camera3d>)>,
    mut avatar: Single<&mut Visibility, With<PlayerModel>>,
    car: Query<
        (
            &Transform,
            Option<&DriverSeat>,
            Option<&Aircraft>,
            Has<Tank>,
            Option<&Boat>,
        ),
        DrivenCar,
    >,
    mut cam: Single<&mut Transform, crate::core::MainCamera>,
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
    let on_foot = *mode.get() == PlayerMode::OnFoot;
    let low = match (on_foot && action.crouched, action.aiming) {
        (false, _) => 0.0,
        (true, true) => CROUCH_AIMING,
        (true, false) => 1.0,
    };
    orbit.crouch += (low - orbit.crouch) * (1.0 - (-CROUCH_RATE * dt).exp());
    let drop = CROUCH_EYE_DROP * orbit.crouch;
    let weapon = equipped
        .0
        .and_then(|i| crate::combat::rules::WEAPONS.get(i))
        .filter(|w| w.has_optic());
    let scoping = on_foot && action.aiming && weapon.is_some();
    let blend = if scoping { 1.0 } else { -1.0 };
    let before = orbit.ads;
    orbit.ads = (orbit.ads + blend * dt / ADS_SECS).clamp(0.0, 1.0);
    // Passer de l'épaule à l'œil décale la vue d'un demi-mètre : on tourne la tête pour que ce qui
    // était au centre de l'écran y reste.
    let eye = player.translation + Vec3::Y * (EYE_UP - drop);
    let probe = Collider::sphere(CAM_PROBE_RADIUS);
    let walls = SpatialQueryFilter::from_mask(GameLayer::Building)
        .with_excluded_entities(boundaries.iter());
    let headroom = spatial
        .cast_shape(
            &probe,
            player.translation,
            Quat::IDENTITY,
            Dir3::Y,
            &ShapeCastConfig::from_max_distance(HEADROOM),
            &walls,
        )
        .map_or(HEADROOM, |hit| hit.distance);
    orbit.headroom += (headroom - orbit.headroom) * (1.0 - (-HEADROOM_RATE * dt).exp());
    let focus_up = focus_height(CAM_FOCUS_UP - drop, orbit.headroom);
    if orbit.view == CameraView::ThirdPerson
        && on_foot
        && scoping != orbit.scoping
        && (before == 0.0 || before == 1.0)
    {
        let forward = cam.forward();
        let start = cam.translation + *forward * (eye - cam.translation).dot(*forward).max(0.0);
        let solid = SpatialQueryFilter::from_mask([
            GameLayer::Building,
            GameLayer::Vehicle,
            GameLayer::Police,
            GameLayer::Prop,
        ])
        .with_excluded_entities(boundaries.iter());
        let wall = spatial
            .cast_ray(start, forward, ADS_HOLD_RANGE, true, &solid)
            .map_or(ADS_HOLD_RANGE, |hit| hit.distance);
        let ground = crate::combat::rules::ground_hit(start.y, forward.y).unwrap_or(f32::MAX);
        let point = start + *forward * wall.min(ground).max(2.0);
        (orbit.yaw, orbit.pitch) = if scoping {
            look_at_angles(eye, point, 0.0)
        } else {
            look_at_angles(player.translation + Vec3::Y * focus_up, point, FOOT_SHIFT)
        };
    }
    orbit.scoping = scoping;
    // Dans une scène, la caméra est ailleurs : on le voit, même en vue à la première personne.
    avatar.set_if_neq(if orbit.is_first_person() && !scene.freezes() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });

    let captured = cursor.grab_mode != CursorGrabMode::None;
    let mouse = if captured {
        axes.look_mouse
    } else {
        Vec2::ZERO
    };
    let delta = mouse + axes.look_pad;
    // Plus l'optique grossit, plus la main doit être fine.
    let zoom = weapon.map_or(1.0, |w| w.aim_fov / FOOT_FOV_DEG);
    let k = CAM_SENSITIVITY * sensitivity.0 * (1.0 + (zoom - 1.0) * orbit.ads);
    if delta.length_squared() > 0.0 {
        orbit.look_idle = 0.0;
        orbit.yaw -= delta.x * k;
        orbit.yaw_velocity = 0.0;
        orbit.wall_offset_velocity = 0.0;
    } else {
        orbit.look_idle += dt;
    }
    let (up, down) = orbit.pitch_range(on_foot);
    let turned = orbit.pitch + delta.y * k;
    // Rentrer dans les bornes se fait en douceur, sauf si c'est la souris qui pousse dehors.
    orbit.pitch = if (up..=down).contains(&orbit.pitch) {
        turned.clamp(up, down)
    } else {
        settle(turned, up, down, 10.0, dt)
    };
    // Le recul lève le canon.
    let pitch = orbit.pitch - recoil.kick;
    let boom_pitch = pitch.clamp(PITCH_MIN_FOOT, PITCH_MAX);

    let driven = car.single().ok();
    let driving = driven.map(|(tf, ..)| tf);
    let seat = driven.map(|(_, seat, ..)| seat);
    let plane = driven.and_then(|(_, _, plane, ..)| plane);
    let tank = driven.is_some_and(|(_, _, _, tank, _)| tank);
    let boat = driven.and_then(|(.., boat)| boat);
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

    let (target_focus, target_dist, shoulder) = match driving {
        Some(car_tf) => {
            let adjustment = if axes.throttle > 0.0 {
                CAM_DIST_ACCEL * axes.throttle
            } else {
                -CAM_DIST_BRAKE * axes.brake
            };
            let ground = if tank {
                (CAM_FOCUS_UP_TANK, CAM_DIST_TANK)
            } else {
                (CAM_FOCUS_UP, CAM_DIST_CAR)
            };
            let (up, dist) = plane.map_or(ground, |a| (CAM_FOCUS_UP_PLANE, a.craft.camera()));
            let (up, dist) = boat.map_or((up, dist), |b| b.hull.camera);
            (
                car_tf.translation + Vec3::Y * up,
                dist + adjustment,
                Vec3::ZERO,
            )
        }
        None => {
            // Une grenade se vise par-dessus l'épaule.
            let shoulder = action.aiming && !scoping;
            let shift = if shoulder { AIM_SHIFT } else { FOOT_SHIFT };
            (
                player.translation + Vec3::Y * focus_up,
                if shoulder {
                    CAM_DIST_AIM
                } else {
                    CAM_DIST_FOOT + dive.pull_back()
                },
                Vec3::new(orbit.yaw.cos(), 0.0, -orbit.yaw.sin()) * shift,
            )
        }
    };
    // Contre un mur, l'épaule tomberait derrière lui et la caméra verrait à travers : on la
    // rapproche du joueur d'autant.
    let filter = walls;
    let shoulder = match Dir3::new(shoulder) {
        Ok(side) => {
            let max = shoulder.length();
            let free = spatial
                .cast_shape(
                    &probe,
                    target_focus,
                    Quat::IDENTITY,
                    side,
                    &ShapeCastConfig::from_max_distance(max),
                    &filter,
                )
                .map_or(max, |hit| (hit.distance - 0.02).max(0.0));
            side * free
        }
        Err(_) => shoulder,
    };
    if orbit.focus.distance(target_focus + shoulder) > CAM_JUMP {
        // Téléporté (porte, hôpital, partie reprise) : la caméra ne traverse pas la carte.
        orbit.focus = target_focus + shoulder;
        orbit.focus_velocity = Vec3::ZERO;
        orbit.boom = orbit.dist;
    }
    (orbit.focus, orbit.focus_velocity) = critically_damped_vec3(
        orbit.focus,
        orbit.focus_velocity,
        target_focus + shoulder,
        CAM_SPRING_OMEGA,
        dt,
    );
    if plane.is_some() || (on_foot && dive.falling()) {
        // À 100 m/s, le ressort traînerait 20 m derrière l'appareil : la caméra y reste fixée.
        orbit.focus = target_focus;
        orbit.focus_velocity = Vec3::ZERO;
    }
    (orbit.dist, orbit.dist_velocity) = critically_damped(
        orbit.dist,
        orbit.dist_velocity,
        target_dist,
        CAM_SPRING_OMEGA,
        dt,
    );

    if orbit.view == CameraView::FirstPerson {
        let camera_pos = driving.map_or(eye, |car_tf| {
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
    let focus = orbit.focus;
    let distance = orbit.dist;
    // Sous un plafond bas (avion, passerelle), elle recule à plat au lieu de monter le toucher.
    let boom_pitch = if on_foot {
        boom_pitch.min(flat_pitch(orbit.headroom - focus_up, distance))
    } else {
        boom_pitch
    };
    let clear_distance = |yaw: f32| {
        let direction = orbit_position(Vec3::ZERO, yaw, boom_pitch, 1.0);
        spatial
            .cast_shape(
                &probe,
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
    let dir = orbit_position(Vec3::ZERO, yaw, boom_pitch, 1.0);
    // Regard vers le haut : la caméra descend, mais jamais sous le trottoir.
    let boom = if on_foot && dir.y < 0.0 {
        let floor = player.translation.y - HEIGHT / 2.0 + CAM_GROUND;
        orbit.boom.min((orbit.focus.y - floor) / -dir.y)
    } else {
        orbit.boom
    };
    cam.translation = orbit.focus + dir * boom;
    if on_foot {
        cam.rotation = Quat::from_rotation_y(yaw)
            * Quat::from_rotation_x(-pitch.clamp(PITCH_MIN_FOOT, PITCH_MAX));
    } else {
        cam.look_at(orbit.focus, Vec3::Y);
    }
    if orbit.ads > 0.0 {
        let t = orbit.ads * orbit.ads * (3.0 - 2.0 * orbit.ads);
        let look = Quat::from_rotation_y(orbit.yaw) * Quat::from_rotation_x(-pitch);
        cam.translation = cam.translation.lerp(eye, t);
        cam.rotation = cam.rotation.slerp(look, t);
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;

    fn press_e(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
        keys.clear();
        keys.press(Action::Interact);
        app.update(); // `just_pressed` ne vaut que pour cette image (comme en jeu)
        let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
        keys.release(Action::Interact);
        keys.clear();
        for _ in 0..(5 * 64) {
            app.update();
        }
    }

    /// Le tour de la voiture passe par un bout, jamais au travers.
    #[test]
    fn walking_to_the_door_goes_around_the_car() {
        let half = Vec2::new(1.25, 2.6);
        let door = Vec2::new(-1.3, -0.3);
        assert_eq!(around_car(Vec2::new(-2.0, 1.0), door, half), door);
        for start in [
            Vec2::new(2.0, 1.0),
            Vec2::new(1.4, -1.5),
            Vec2::new(0.2, 3.0),
            Vec2::new(-0.5, -3.1),
        ] {
            let mut at = start;
            for _ in 0..2000 {
                let to = around_car(at, door, half);
                at += (to - at).clamp_length_max(0.01);
                assert!(
                    at.x.abs() > half.x - 0.1 || at.y.abs() > half.y - 0.1,
                    "dans la voiture en {at} depuis {start}"
                );
            }
            assert!(at.distance(door) < 0.05, "arrivé en {at} depuis {start}");
        }
    }

    #[test]
    fn wrecks_and_moving_traffic_cannot_be_entered() {
        let tf = Transform::from_xyz(1.0, 0.7, 0.0);
        let (still, fast) = (LinearVelocity::ZERO, LinearVelocity(Vec3::X * 9.0));
        let (ok, wreck) = (VehicleHealth { hp: 40.0 }, VehicleHealth { hp: 0.0 });
        let e = Entity::PLACEHOLDER;
        let near = |v, traffic, hp| {
            nearest_enterable(Vec3::ZERO, [(e, &tf, v, traffic, hp)].into_iter()).is_some()
        };
        assert!(near(&still, true, Some(&ok)));
        assert!(near(&still, false, None));
        assert!(!near(&fast, true, Some(&ok)), "elle roule");
        assert!(!near(&still, false, Some(&wreck)), "épave");
    }

    /// Une voiture conduite qu'on supprime (livrée, rangée) ne doit pas emporter le modèle du
    /// joueur, qui est assis dedans.
    #[test]
    fn stepping_out_saves_the_model_from_a_removed_car() {
        fn sell(mut commands: Commands, mut out: StepOut, car: Single<Entity, With<Vehicle>>) {
            out.to(&mut commands, Vec3::new(3.0, 0.9, 1.0));
            commands.entity(*car).despawn();
        }
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<PlayerMode>()
            .add_systems(Update, sell.run_if(run_once));
        let player = app
            .world_mut()
            .spawn((
                Player,
                Transform::default(),
                Position::default(),
                RigidBodyDisabled,
                Visibility::Hidden,
            ))
            .id();
        let car = app
            .world_mut()
            .spawn((
                Vehicle {
                    kind: crate::core::VehicleKind::Sedan,
                    value: 1,
                },
                DrivenBy(player),
            ))
            .id();
        let model = app
            .world_mut()
            .spawn((PlayerModel::default(), Transform::default(), ChildOf(car)))
            .id();
        app.update();
        assert!(app.world().get_entity(car).is_err());
        assert_eq!(
            app.world().get::<ChildOf>(model).map(ChildOf::parent),
            Some(player)
        );
        let body = app.world().entity(player);
        assert!(!body.contains::<RigidBodyDisabled>());
        assert_eq!(body.get::<Position>().map(|p| p.x), Some(3.0));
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
        .add_message::<PulledOut>()
        .add_message::<crate::input::feedback::Notice>()
        .init_resource::<PlayerAction>()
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
                rejoin_body,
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
        let model = app
            .world_mut()
            .spawn((
                PlayerModel::default(),
                Transform::from_xyz(0.0, -HEIGHT / 2.0, 0.0),
                ChildOf(player),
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
        assert_eq!(
            app.world().get::<ChildOf>(model).map(ChildOf::parent),
            Some(car),
            "le modèle est assis dans la voiture"
        );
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
        assert_eq!(
            app.world().get::<ChildOf>(model).map(ChildOf::parent),
            Some(player),
            "le modèle est revenu sur le corps"
        );
        // `left()` d'une voiture non tournée = -X.
        assert!((e.get::<Transform>().map_or(9.0, |t| t.translation.x) + EXIT_SIDE).abs() < 1e-3);
    }
}
