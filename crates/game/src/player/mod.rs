//! Joueur à pied : capsule (modèle Kenney animé), monter/descendre d'un véhicule, caméra 3e personne à la souris.

mod cutscene;
mod feel;
pub(crate) use cutscene::{Cutscene, Shot};
pub mod logic;

use std::time::Duration;

use avian3d::prelude::*;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use bevy::world_serialization::WorldInstanceReady;
use logic::{
    Gait, ease_angle, gait_for_speed, orbit_position, playback_rate, spring_dist, walk_velocity,
};

use crate::core::{
    AppState, DrivenBy, EnterVehicleRequest, ExitVehicleRequest, GameLayer, GameSet, MapData,
    Player, PlayerAction, PlayerBusted, PlayerMode, Pose, RoadGraph, Stolen, Traffic, Vehicle,
};
use crate::interior::shop::OUTFITS;
use crate::session::estate::Gear;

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
/// Caméra de visée (P42) : plus près, et décalée par-dessus l'épaule droite (m).
const CAM_DIST_AIM: f32 = 2.4;
const AIM_SHIFT: f32 = 0.7;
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
// Personnage (Kenney Blocky Characters, CC0).
const MODEL_PATH: &str = "models/character/character.glb";
/// Indices des clips dans le fichier (vérifiés par un test).
const CLIP_IDLE: usize = 1;
const CLIP_WALK: usize = 2;
const CLIP_RUN: usize = 3;
const CLIP_DIE: usize = 6;
const CLIP_PUNCH_RIGHT: usize = 16;
const CLIP_PUNCH_LEFT: usize = 17;
const CLIP_KICK: usize = 18;
const CLIP_HOLD_RIGHT: usize = 10;
const CLIP_HOLD_BOTH: usize = 12;
const CLIP_SHOOT_RIGHT: usize = 13;
const CLIP_SHOOT_BOTH: usize = 15;
/// Le modèle mesure 2,7 unités (pieds à 0, haut de la tête à 2,7) : mis à la hauteur du collider.
const MODEL_SCALE: f32 = HEIGHT / 2.7;
/// Vitesse « naturelle » d'un cycle (m/s) : un pied posé balaie 2·L·sin(θ) par demi-cycle,
/// avec L = jambe (1 unité × échelle), θ = amplitude, T = durée du cycle → 4·L·sin(θ)/T.
/// Marche : θ = 60°, T = 0,667 s (≈ 3,5 m/s) ; sprint : θ = 90°, T = 0,5 s (≈ 5,3 m/s).
const WALK_CLIP_SPEED: f32 = 4.0 * MODEL_SCALE * 0.866 / 0.667;
const RUN_CLIP_SPEED: f32 = 4.0 * MODEL_SCALE / 0.5;
/// Sous cette vitesse : immobile ; au-dessus du milieu marche/sprint : course.
const IDLE_BELOW: f32 = 0.2;
const RUN_ABOVE: f32 = (WALK_SPEED + SPRINT_SPEED) / 2.0;
/// Durée du fondu entre deux animations.
const ANIM_BLEND: Duration = Duration::from_millis(200);
/// Vivacité de la rotation du modèle vers sa direction de déplacement (1/s).
const TURN_RATE: f32 = 12.0;
/// Durée du fondu (transparence) en montant et en descendant d'un véhicule.
const FADE_TIME: f32 = 0.15;

/// Filtre : la voiture conduite (ni caméra ni joueur, pour ne pas chevaucher leurs `Transform`).
type DrivenCar = (With<DrivenBy>, Without<Camera3d>, Without<Player>);

/// État de la caméra orbitale (éditable dans l'inspecteur).
#[derive(Resource, Debug, Reflect)]
#[reflect(Resource)]
pub(crate) struct OrbitCamera {
    /// Cap de la caméra : 0 regarde vers -Z ; `atan2(-x, -z)` pour regarder vers (x, z).
    pub(crate) yaw: f32,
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

/// Graphe d'animation du personnage : clips idle, walk, run (dans l'ordre de `Gait`).
#[derive(Resource)]
struct PlayerAnims {
    graph: Handle<AnimationGraph>,
    nodes: [AnimationNodeIndex; 3],
    /// Clips d'action (P41) : poing droit, poing gauche, coup de pied, mort.
    actions: [AnimationNodeIndex; 8],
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

/// Le modèle visuel, enfant du corps physique : orientation, allure jouée, opacité.
#[derive(Component)]
struct PlayerModel {
    yaw: f32,
    gait: Gait,
    alpha: f32,
    pose: Pose,
    two_handed: bool,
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
            .init_resource::<feel::CameraShake>()
            .init_resource::<MouseSensitivity>()
            .register_type::<MouseSensitivity>()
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
                (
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
                (animate_player, fade_player, apply_outfit)
                    .after(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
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

/// Le joueur apparaît à pied au point `spawn` de la map, tourné dans le sens de la route.
fn spawn_player(
    mut commands: Commands,
    map: Res<MapData>,
    assets: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut cam: ResMut<OrbitCamera>,
) {
    let [x, z] = map.spawn;
    let [dx, dz] = crate::vehicle::road_dir_near(&map, [x, z]);
    let pos = Vec3::new(x, HEIGHT / 2.0, z);
    // La caméra regarde dans le sens de la route (lacet de -Z vers (dx, dz)).
    cam.yaw = (-dx).atan2(-dz);
    cam.focus = pos;
    let clip = |i| assets.load(GltfAssetLabel::Animation(i).from_asset(MODEL_PATH));
    let (graph, nodes) = AnimationGraph::from_clips([
        clip(CLIP_IDLE),
        clip(CLIP_WALK),
        clip(CLIP_RUN),
        clip(CLIP_PUNCH_RIGHT),
        clip(CLIP_PUNCH_LEFT),
        clip(CLIP_KICK),
        clip(CLIP_DIE),
        clip(CLIP_HOLD_RIGHT),
        clip(CLIP_HOLD_BOTH),
        clip(CLIP_SHOOT_RIGHT),
        clip(CLIP_SHOOT_BOTH),
    ]);
    commands.insert_resource(PlayerAnims {
        graph: graphs.add(graph),
        nodes: [nodes[0], nodes[1], nodes[2]],
        actions: [
            nodes[3], nodes[4], nodes[5], nodes[6], nodes[7], nodes[8], nodes[9], nodes[10],
        ],
    });
    let yaw = cam.yaw;
    let model = (
        Name::new("PlayerModel"),
        PlayerModel {
            yaw,
            gait: Gait::Idle,
            alpha: 1.0,
            pose: Pose::Free,
            two_handed: false,
        },
        WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(MODEL_PATH))),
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

/// Modèle posé au bas du collider ; son avant tourné vers le lacet `yaw` (lacet 0 = -Z, comme
/// la caméra). L'avant du fichier est déjà -Z : assis ou en coup de pied, les jambes y pointent.
fn model_transform(yaw: f32) -> Transform {
    Transform::from_xyz(0.0, -HEIGHT / 2.0, 0.0)
        .with_rotation(Quat::from_rotation_y(yaw))
        .with_scale(Vec3::splat(MODEL_SCALE))
}

/// Scène chargée : branche le graphe sur l'`AnimationPlayer` créé par le loader glTF.
fn start_animation(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
    anims: Res<PlayerAnims>,
) {
    for e in children.iter_descendants(ready.entity) {
        if let Ok(mut player) = players.get_mut(e) {
            let mut transitions = AnimationTransitions::new();
            transitions
                .play(&mut player, anims.node(Gait::Idle), Duration::ZERO)
                .repeat();
            commands.entity(e).insert((
                AnimationGraphHandle(anims.graph.clone()),
                transitions,
                PlayerAnimator,
            ));
        }
    }
}

/// Allure selon la vitesse réelle (fondu de `ANIM_BLEND`), lecture calée sur la vitesse pour
/// ne pas glisser, et rotation du modèle vers sa direction de déplacement.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn animate_player(
    time: Res<Time>,
    mode: Res<State<PlayerMode>>,
    anims: Option<Res<PlayerAnims>>,
    action: Res<PlayerAction>,
    cam: Res<OrbitCamera>,
    body: Single<&LinearVelocity, With<Player>>,
    model: Single<(&mut Transform, &mut PlayerModel)>,
    mut animators: Query<(&mut AnimationPlayer, &mut AnimationTransitions), With<PlayerAnimator>>,
) {
    let Some(anims) = anims else { return };
    let (mut tf, mut model) = model.into_inner();
    // Coup, chute ou arme brandie (P41, P42) : le clip d'action remplace la marche ; il joue
    // une fois (en boucle pour la visée), et le modèle regarde où regarde la caméra.
    if action.pose != Pose::Free {
        if !matches!(action.pose, Pose::Down) {
            model.yaw = ease_angle(model.yaw, cam.yaw, TURN_RATE * 2.0, time.delta_secs());
            tf.rotation = model_transform(model.yaw).rotation;
        }
        if (model.pose, model.two_handed) != (action.pose, action.two_handed)
            && let Some(node) = anims.action(action.pose, action.two_handed)
        {
            for (mut player, mut transitions) in &mut animators {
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
    // En voiture, le corps désactivé garde sa dernière vitesse : on la compte nulle.
    let v = if *mode.get() == PlayerMode::OnFoot {
        body.0.with_y(0.0)
    } else {
        Vec3::ZERO
    };
    let speed = v.length();
    let gait = gait_for_speed(speed, IDLE_BELOW, RUN_ABOVE);
    if speed >= IDLE_BELOW {
        let target = (-v.x).atan2(-v.z);
        model.yaw = ease_angle(model.yaw, target, TURN_RATE, time.delta_secs());
        tf.rotation = model_transform(model.yaw).rotation;
    }
    let rate = match gait {
        Gait::Idle => 1.0,
        Gait::Walk => playback_rate(speed, WALK_CLIP_SPEED),
        Gait::Run => playback_rate(speed, RUN_CLIP_SPEED),
    };
    for (mut player, mut transitions) in &mut animators {
        if gait != model.gait || from_action {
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
        if let Ok(h) = handles.get(e)
            && let Some(mut m) = materials.get_mut(&h.0)
        {
            // Le fondu (`fade_player`) ne touche que l'alpha : on garde le sien.
            let alpha = m.base_color.alpha();
            m.base_color = Color::srgba(tint[0], tint[1], tint[2], alpha);
            found = true;
        }
    }
    if found {
        *applied = Some(gear.outfit);
    }
}

/// Fondu rapide : le modèle devient transparent en montant, réapparaît en descendant.
/// Opaque hors fondu (rendu moins cher, ombres normales).
fn fade_player(
    time: Res<Time>,
    mode: Res<State<PlayerMode>>,
    model: Single<(Entity, &mut PlayerModel, &mut Visibility)>,
    children: Query<&Children>,
    handles: Query<&MeshMaterial3d<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (entity, mut model, mut vis) = model.into_inner();
    let target = if *mode.get() == PlayerMode::OnFoot {
        1.0
    } else {
        0.0
    };
    if model.alpha == target {
        return;
    }
    let step = time.delta_secs() / FADE_TIME;
    model.alpha = (model.alpha + (target - model.alpha).clamp(-step, step)).clamp(0.0, 1.0);
    // shortcut: modifie le matériau partagé du fichier glTF, utilisé par le seul joueur.
    for e in children.iter_descendants(entity) {
        if let Ok(h) = handles.get(e)
            && let Some(mut m) = materials.get_mut(&h.0)
        {
            m.base_color.set_alpha(model.alpha);
            m.alpha_mode = if model.alpha < 1.0 {
                AlphaMode::Blend
            } else {
                AlphaMode::Opaque
            };
        }
    }
    *vis = if model.alpha <= 0.0 {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
}

fn capture_cursor(mut cursor: Single<&mut CursorOptions>) {
    cursor.visible = false;
    cursor.grab_mode = CursorGrabMode::Locked;
}

/// Échap libère le curseur (et ouvre la pause, voir `hud::menu`) ; un clic gauche le recapture.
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
    action: Res<PlayerAction>,
    mut player: Single<&mut LinearVelocity, With<Player>>,
) {
    if action.pose == Pose::Down {
        player.0 = Vec3::ZERO; // hors service : on ne bouge plus
        return;
    }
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
    cars: Query<(Entity, &Transform, &LinearVelocity, Has<Traffic>), With<Vehicle>>,
    mut out: MessageWriter<EnterVehicleRequest>,
) {
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let flat = |t: &Transform| t.translation.with_y(0.0);
    let nearest = cars
        .iter()
        // Une voiture du trafic ne se vole qu'à l'arrêt (car-jacking, P34).
        .filter(|(_, _, v, traffic)| !traffic || v.length() < crate::traffic::JACK_MAX_SPEED)
        .map(|(e, t, _, _)| (e, flat(t).distance(flat(&player))))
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

/// Monter : le joueur sort de la simulation (corps désactivé) ; `fade_player` l'efface.
fn on_enter_request(
    mut commands: Commands,
    mut requests: MessageReader<EnterVehicleRequest>,
    player: Single<Entity, With<Player>>,
    mut next: ResMut<NextState<PlayerMode>>,
) {
    if requests.read().next().is_some() {
        commands.entity(*player).insert(RigidBodyDisabled);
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
    sensitivity: Res<MouseSensitivity>,
    cursor: Single<&CursorOptions>,
    mut orbit: ResMut<OrbitCamera>,
    action: Res<PlayerAction>,
    player: Single<&Transform, (With<Player>, Without<Camera3d>)>,
    car: Query<&Transform, DrivenCar>,
    mut cam: Single<&mut Transform, With<Camera3d>>,
    spatial: SpatialQuery,
    boundaries: Query<Entity, With<crate::map::Boundary>>,
) {
    let dt = time.delta_secs();
    let captured = cursor.grab_mode != CursorGrabMode::None;
    let delta = if captured { mouse.delta } else { Vec2::ZERO };
    let k = CAM_SENSITIVITY * sensitivity.0;
    orbit.yaw -= delta.x * k;
    orbit.pitch = (orbit.pitch + delta.y * k).clamp(PITCH_MIN, PITCH_MAX);

    let (target, dist) = match car.single() {
        Ok(c) => {
            if delta == Vec2::ZERO {
                let back = c.back();
                orbit.yaw = ease_angle(orbit.yaw, back.x.atan2(back.z), CAM_RECENTER, dt);
            }
            (c.translation, CAM_DIST_CAR)
        }
        Err(_) if action.aiming => (player.translation, CAM_DIST_AIM),
        Err(_) => (player.translation, CAM_DIST_FOOT),
    };
    // Visée : le point regardé est décalé à droite, le joueur passe à gauche de l'écran.
    let shoulder = if action.aiming && car.is_empty() {
        Vec3::new(orbit.yaw.cos(), 0.0, -orbit.yaw.sin()) * AIM_SHIFT
    } else {
        Vec3::ZERO
    };
    let k = 1.0 - (-CAM_FOLLOW * dt).exp();
    orbit.focus = orbit
        .focus
        .lerp(target + Vec3::Y * CAM_FOCUS_UP + shoulder, k);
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

    /// Les indices `CLIP_*` désignent bien idle, walk et sprint dans le GLB (lu dans son
    /// bloc JSON : en-tête de 12 octets, puis longueur du bloc sur 4 octets, type, données).
    #[test]
    fn clip_indices_match_file() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/");
        let glb = std::fs::read(format!("{path}{MODEL_PATH}")).expect("GLB du personnage");
        let len = u32::from_le_bytes(glb[12..16].try_into().expect("en-tête GLB")) as usize;
        let json: serde_json::Value =
            serde_json::from_slice(&glb[20..20 + len]).expect("JSON du GLB");
        let name = |i: usize| json["animations"][i]["name"].as_str().map(str::to_owned);
        assert_eq!(name(CLIP_IDLE).as_deref(), Some("idle"));
        assert_eq!(name(CLIP_WALK).as_deref(), Some("walk"));
        assert_eq!(name(CLIP_RUN).as_deref(), Some("sprint"));
        assert_eq!(name(CLIP_DIE).as_deref(), Some("die"));
        assert_eq!(
            name(CLIP_PUNCH_RIGHT).as_deref(),
            Some("attack-melee-right")
        );
        assert_eq!(name(CLIP_PUNCH_LEFT).as_deref(), Some("attack-melee-left"));
        assert_eq!(name(CLIP_KICK).as_deref(), Some("attack-kick-right"));
        assert_eq!(name(CLIP_HOLD_RIGHT).as_deref(), Some("holding-right"));
        assert_eq!(name(CLIP_HOLD_BOTH).as_deref(), Some("holding-both"));
        assert_eq!(
            name(CLIP_SHOOT_RIGHT).as_deref(),
            Some("holding-right-shoot")
        );
        assert_eq!(name(CLIP_SHOOT_BOTH).as_deref(), Some("holding-both-shoot"));
    }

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
