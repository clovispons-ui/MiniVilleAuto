//! Deux-roues : les vélos et les scooters garés sur les trottoirs (`map::pieces`) se prennent avec
//! E, se conduisent, et se reposent où l'on veut.
//!
//! Pour le reste du jeu, le joueur est toujours à pied : sa capsule garde ses collisions, la police
//! le poursuit et l'attrape comme un piéton rapide. Seule sa façon d'avancer change : `ride`
//! remplace `walk`. Le deux-roues est l'objet du trottoir lui-même (son maillage), accroché au
//! joueur.
//!
//! La conduite (`Motion::step`), la chute (`crash`) sont des fonctions pures, testées en bas.

use super::*;
use crate::combat::rules::after_hit;
use crate::core::{CrimeCommitted, CrimeKind, GameRng, Health};
use crate::input::offers::{Offers, PRIORITY_CAR, PRIORITY_PLACE};
use crate::interior::Prompt;
use crate::map::Kerb;
use crate::map::pieces::{Loose, LooseIndex, PieceKind};
use crate::police::Custody;

// --- Réglages -------------------------------------------------------------------------------

/// Portée (m) pour prendre un deux-roues.
const TAKE_RANGE: f32 = 1.9;
/// Un choc fait perdre d'un coup plus de `CRASH_DV` m/s : chute de `CRASH_SECS` s, et tant de
/// dégâts par m/s au-dessus du seuil.
const CRASH_DV: f32 = 5.0;
const CRASH_SECS: f32 = 1.7;
const CRASH_DAMAGE: f32 = 3.2;
/// Marche arrière au pied (m/s).
const REVERSE: f32 = 1.2;
/// Inclinaison dans les virages : par m/s² de force latérale (rad), et maximum.
const LEAN_GAIN_BIKE: f32 = 0.085;
const LEAN_MAX: f32 = 0.55;
const LEAN_RATE: f32 = 7.0;
/// Vent de travers (par m/s) : cap perdu (rad/s) une fois lancé, et inclinaison pour y résister (rad).
const WIND_TURN: f32 = 0.014;
const WIND_LEAN: f32 = 0.018;
/// Posé sur sa béquille, il penche de tant (rad).
const STAND_LEAN: f32 = 0.10;
/// La caméra revient derrière lui après ce temps sans regarder ailleurs (s), à cette vivacité (1/s).
const LOOK_REST: f32 = 0.9;
const FOLLOW_RATE: f32 = 2.4;
/// Renverser quelqu'un : portée (m), vitesse minimale (m/s), dégâts par m/s, vitesse gardée, et
/// temps (s) avant de pouvoir toucher de nouveau.
const BUMP_RANGE: f32 = 0.95;
const BUMP_SPEED: f32 = 4.0;
const BUMP_DAMAGE: f32 = 3.0;
const BUMP_KEEP: f32 = 0.5;
const BUMP_AGAIN: f32 = 1.2;
/// Mobilier léger renversé : demi-longueur et demi-largeur (m) de la machine, vitesse minimale du
/// choc (m/s), et part de vitesse perdue, en plus de celle d'une voiture.
const SHOVE_HALF: (f32, f32) = (0.95, 0.35);
const SHOVE_SPEED: f32 = 1.8;
const SHOVE_DRAG: f32 = 3.0;
/// Un deux-roues abandonné disparaît à cette distance (m).
const FORGET: f32 = 170.0;

/// Comment roule un deux-roues : vitesses (m/s), accélérations (m/s²), braquage (rad/s).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Specs {
    pub cruise: f32,
    /// En maintenant Maj : debout sur les pédales.
    pub top: f32,
    accel: f32,
    brake: f32,
    /// Sans accélérer (m/s²).
    coast: f32,
    turn: f32,
}

const BICYCLE: Specs = Specs {
    cruise: 6.5,
    top: 9.5,
    accel: 3.2,
    brake: 8.0,
    coast: 0.9,
    turn: 2.5,
};
const SCOOTER: Specs = Specs {
    cruise: 18.0,
    top: 18.0,
    accel: 5.5,
    brake: 11.0,
    coast: 2.2,
    turn: 2.1,
};

// --- Règles, sans ECS -----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BikeKind {
    Bicycle,
    Scooter,
}

impl BikeKind {
    fn of(piece: PieceKind) -> Option<Self> {
        match piece {
            PieceKind::Bicycle => Some(Self::Bicycle),
            PieceKind::Scooter => Some(Self::Scooter),
            _ => None,
        }
    }

    pub fn specs(self) -> Specs {
        match self {
            Self::Bicycle => BICYCLE,
            Self::Scooter => SCOOTER,
        }
    }

    fn take_label(self) -> &'static str {
        match self {
            Self::Bicycle => "Prendre le vélo",
            Self::Scooter => "Voler le scooter",
        }
    }

    fn leave_label(self) -> &'static str {
        match self {
            Self::Bicycle => "Descendre du vélo",
            Self::Scooter => "Descendre du scooter",
        }
    }
}

/// Vitesse, cap (0 = -Z) et inclinaison (positive : vers la gauche).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Motion {
    pub speed: f32,
    pub yaw: f32,
    pub lean: f32,
}

impl Motion {
    pub fn forward(&self) -> Vec2 {
        Vec2::new(-self.yaw.sin(), -self.yaw.cos())
    }

    /// Un pas de conduite. `throttle` et `steer` (positif : à droite) entre -1 et 1.
    pub fn step(&mut self, specs: &Specs, throttle: f32, steer: f32, sprint: bool, dt: f32) {
        let top = if sprint { specs.top } else { specs.cruise };
        let gas = throttle.max(0.0);
        // L'accélération faiblit près de la vitesse de pointe.
        let push =
            specs.accel * (1.0 - (self.speed / (top * gas).max(0.1)).clamp(0.0, 1.0).powi(2));
        self.speed = if throttle < -0.1 {
            (self.speed - specs.brake * dt).max(-REVERSE)
        } else if gas > 0.1 && self.speed < top * gas {
            self.speed + push * dt
        } else if self.speed > 0.0 {
            (self.speed - specs.coast * dt).max(0.0)
        } else {
            (self.speed + specs.brake * dt).min(0.0)
        };
        // À l'arrêt il ne tourne pas ; vite, il tourne plus large.
        let grip = (self.speed / 2.0).clamp(-1.0, 1.0) / (1.0 + self.speed.abs() * 0.16);
        let rate = -steer * specs.turn * grip;
        self.yaw += rate * dt;
        let lean = (rate * self.speed * LEAN_GAIN_BIKE).clamp(-LEAN_MAX, LEAN_MAX);
        self.lean += (lean - self.lean) * (1.0 - (-LEAN_RATE * dt).exp());
    }

    /// Le vent de travers le fait dévier sous le vent ; il se penche contre lui. À l'arrêt, rien.
    pub fn blow(&mut self, wind: Vec2, dt: f32) {
        let right = Vec2::new(self.yaw.cos(), -self.yaw.sin());
        let across = wind.dot(right) * (self.speed / 4.0).clamp(0.0, 1.0);
        self.yaw -= across * WIND_TURN * dt;
        self.lean += across * WIND_LEAN * LEAN_RATE * dt;
    }
}

/// Dégâts d'un choc qui fait passer de `planned` à `actual` m/s ; `None` : il tient debout.
fn crash(planned: f32, actual: f32) -> Option<f32> {
    let lost = planned - actual;
    (lost > CRASH_DV).then_some((lost - CRASH_DV) * CRASH_DAMAGE)
}

// --- Dans le jeu ----------------------------------------------------------------------------

/// Le deux-roues que conduit le joueur.
#[derive(Resource, Debug, Default)]
pub(crate) struct Riding(pub(crate) Option<Ride>);

#[derive(Debug, Clone, Copy)]
pub(crate) struct Ride {
    pub(crate) kind: BikeKind,
    pub(crate) motion: Motion,
    pub(crate) steer: f32,
    /// Gaz, de 0 à 1 (son du moteur).
    pub(crate) gas: f32,
    bike: Entity,
    /// Temps depuis le dernier regard ailleurs (s).
    rest: f32,
}

/// Un deux-roues sorti de son trottoir : celui du joueur, ou un autre laissé quelque part.
#[derive(Component)]
struct Bike {
    kind: BikeKind,
    /// Hauteur (m) du milieu du maillage au-dessus du sol.
    middle: f32,
    /// Cap du maillage tel que la carte l'a dessiné.
    baked: f32,
}

impl Bike {
    /// Sa place dans un repère dont l'origine est au sol.
    fn place(&self, ground: Vec3, yaw: f32, lean: f32) -> Transform {
        let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_z(lean);
        Transform::from_translation(ground + turn * Vec3::Y * self.middle)
            .with_rotation(turn * Quat::from_rotation_y(-self.baked))
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Riding>()
        .add_systems(OnEnter(AppState::MainMenu), clear)
        .add_systems(
            Update,
            hold_keys
                .before(GameSet::Input)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            take.in_set(GameSet::Input)
                .in_set(BoardSet)
                .after(InteractSet)
                .before(request_enter)
                .run_if(in_state(AppState::Playing).and_then(in_state(PlayerMode::OnFoot))),
        )
        .add_systems(
            Update,
            (get_off, bump)
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (follow_ride.before(orbit_camera).in_set(GameSet::Simulation),)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            pose_bike
                .after(animate_player)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            (shove, ride)
                .chain()
                .run_if(in_state(AppState::Playing))
                .run_if(in_state(PlayerMode::OnFoot)),
        );
}

fn clear(mut commands: Commands, bikes: Query<Entity, With<Bike>>, mut riding: ResMut<Riding>) {
    riding.0 = None;
    for bike in &bikes {
        commands.entity(bike).try_despawn();
    }
}

/// Les deux mains au guidon : ni tir, ni coup, ni saut, ni accroupi. E et Espace font descendre.
fn hold_keys(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<Action>>,
    pause: Res<State<crate::core::Pause>>,
    mut riding: ResMut<Riding>,
    mut offers: ResMut<Offers>,
    mut player: Single<(&Transform, &mut LinearVelocity), With<Player>>,
    kerb: Option<Res<Kerb>>,
    bikes: Query<&Bike>,
) {
    let Some(ride) = riding.0 else { return };
    if *pause.get() != crate::core::Pause::Running {
        return;
    }
    offers.offer(Action::Interact, PRIORITY_PLACE, ride.kind.leave_label());
    let off = keys.just_pressed(Action::Interact) || keys.just_pressed(Action::Jump);
    for busy in [
        Action::Fire,
        Action::Aim,
        Action::Melee,
        Action::Kick,
        Action::Jump,
        Action::Crouch,
    ] {
        keys.release(busy);
        keys.clear_just_pressed(busy);
    }
    if off {
        keys.clear_just_pressed(Action::Interact);
        leave(
            &mut commands,
            &ride,
            player.0.translation,
            kerb.as_deref(),
            &bikes,
        );
        player.1.0 = Vec3::ZERO;
        riding.0 = None;
    }
}

/// Le deux-roues reste là, sur sa béquille.
fn leave(
    commands: &mut Commands,
    ride: &Ride,
    at: Vec3,
    kerb: Option<&Kerb>,
    bikes: &Query<&Bike>,
) {
    let Ok(bike) = bikes.get(ride.bike) else {
        return;
    };
    // À côté de lui, pas dans ses jambes.
    let side = ride.motion.forward().perp() * 0.55;
    let (x, z) = (at.x + side.x, at.z + side.y);
    let ground = Vec3::new(x, kerb.map_or(0.0, |k| k.height([x, z])), z);
    commands
        .entity(ride.bike)
        .remove::<ChildOf>()
        .insert(bike.place(ground, ride.motion.yaw, STAND_LEAN));
}

/// E près d'un vélo ou d'un scooter : le joueur monte dessus.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn take(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<Action>>,
    action: Res<PlayerAction>,
    (transition, inside, dive, swim, hands): (
        Res<VehicleTransition>,
        Res<crate::interior::Inside>,
        Res<skydive::Skydive>,
        Res<swim::Swim>,
        Occupied,
    ),
    index: Option<Res<LooseIndex>>,
    player: Single<(Entity, &Transform), With<Player>>,
    cars: Query<&Transform, With<Vehicle>>,
    mut pieces: Query<
        (
            &mut Loose,
            &mut Transform,
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
        ),
        (Without<Player>, Without<Vehicle>, Without<Bike>),
    >,
    left: Query<(Entity, &Bike, &GlobalTransform), Without<ChildOf>>,
    mut riding: ResMut<Riding>,
    cam: Res<OrbitCamera>,
    (mut offers, mut prompt): (ResMut<Offers>, ResMut<Prompt>),
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    if riding.0.is_some()
        || transition.active.is_some()
        || hands.busy()
        || inside.0.is_some()
        || dive.aloft()
        || swim.wet()
        || action.pose != Pose::Free
        || action.aiming
        || action.held > 0.0
    {
        return;
    }
    let (me, body) = (player.1.translation.xz(), player.0);
    // Le plus proche : sur son trottoir, ou laissé là.
    let parked = index
        .iter()
        .flat_map(|i| i.near(me, TAKE_RANGE))
        .filter_map(|e| {
            let (loose, ..) = pieces.get(e).ok()?;
            let kind = BikeKind::of(loose.kind()).filter(|_| loose.standing())?;
            Some((e, kind, loose.home().xz().distance(me), true))
        });
    let found = left
        .iter()
        .map(|(e, b, tf)| (e, b.kind, tf.translation().xz().distance(me), false));
    let Some((e, kind, dist, on_kerb)) = parked
        .chain(found)
        .filter(|(_, _, d, _)| *d < TAKE_RANGE)
        .min_by(|a, b| a.2.total_cmp(&b.2))
    else {
        return;
    };
    // Une portière plus proche garde la touche E.
    if cars
        .iter()
        .any(|c| c.translation.xz().distance(me) - 1.0 < dist)
    {
        return;
    }
    offers.offer(Action::Interact, PRIORITY_CAR, kind.take_label());
    prompt.invite(&format!("E : {}", kind.take_label().to_lowercase()));
    if !keys.just_pressed(Action::Interact) {
        return;
    }
    keys.clear_just_pressed(Action::Interact);
    let mut yaw = cam.yaw;
    let bike = if on_kerb {
        let Ok((mut loose, mut tf, mesh, material)) = pieces.get_mut(e) else {
            return;
        };
        let bike = Bike {
            kind,
            middle: loose.half_height(),
            baked: yaw_of(loose.heading()),
        };
        yaw = bike.baked;
        let (mesh, material) = (mesh.clone(), material.clone());
        loose.take(&mut tf);
        commands
            .entity(e)
            .remove::<(RigidBody, Collider, CollisionLayers)>();
        if kind == BikeKind::Scooter {
            crimes.write(CrimeCommitted {
                kind: CrimeKind::CarTheft,
                pos: player.1.translation,
                alarm: false,
            });
        }
        commands
            .spawn((
                Name::new("Deux-roues"),
                bike,
                mesh,
                material,
                Transform::default(),
                Visibility::Inherited,
            ))
            .id()
    } else {
        if let Ok((_, bike, tf)) = left.get(e) {
            let ahead = tf.rotation() * Quat::from_rotation_y(bike.baked) * Vec3::NEG_Z;
            yaw = yaw_of(ahead.xz());
        }
        e
    };
    commands.entity(bike).insert(ChildOf(body));
    riding.0 = Some(Ride {
        kind,
        motion: Motion { yaw, ..default() },
        steer: 0.0,
        gas: 0.0,
        bike,
        rest: 0.0,
    });
    info!("DEUX-ROUES : {kind:?}");
}

fn yaw_of(d: Vec2) -> f32 {
    (-d.x).atan2(-d.y)
}

/// La conduite, à la place de la marche.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
/// Les deux-roues d'à côté, les chaises et les poubelles tombent quand on les pousse : garé au
/// milieu d'une rangée, on en sort. Horodateurs et panneaux, scellés, arrêtent net.
fn shove(
    mut commands: Commands,
    index: Option<Res<LooseIndex>>,
    mut riding: ResMut<Riding>,
    player: Single<&Transform, With<Player>>,
    mut pieces: Query<&mut Loose>,
    mut rng: ResMut<GameRng>,
) {
    let (Some(index), Some(ride)) = (index, riding.0.as_mut()) else {
        return;
    };
    if ride.gas < 0.2 && ride.motion.speed < 1.0 {
        return;
    }
    let me = player.translation.xz();
    let ahead = ride.motion.forward();
    let (long, wide) = SHOVE_HALF;
    for e in index.near(me, long + 0.2) {
        let Ok(mut piece) = pieces.get_mut(e) else {
            continue;
        };
        let at = piece.home().xz();
        let sealed = matches!(piece.kind(), PieceKind::Meter | PieceKind::Sign);
        let reach = piece.radius() + 0.12;
        if sealed
            || !piece.standing()
            || (at - me).dot(ahead) < -0.2
            || !crate::npc::rules::struck(me, ahead, long, wide, at, reach)
        {
            continue;
        }
        let jitter = [0; 3].map(|_| rng.0.next_f32());
        let push = ahead * ride.motion.speed.max(SHOVE_SPEED);
        piece.throw(me, push, jitter);
        ride.motion.speed *= 1.0 - (piece.kind().drag() * SHOVE_DRAG).min(0.6);
        commands
            .entity(e)
            .remove::<(RigidBody, Collider, CollisionLayers)>();
    }
}

fn ride(
    time: Res<Time>,
    axes: Res<Axes>,
    keys: Res<ButtonInput<Action>>,
    scene: Res<Cutscene>,
    shop: Res<ShopMenu>,
    weather: Res<crate::world::Weather>,
    mut riding: ResMut<Riding>,
    mut custody: ResMut<Custody>,
    mut damage: MessageWriter<Damage>,
    mut player: Single<(Entity, &mut LinearVelocity), With<Player>>,
) {
    let Some(ride) = riding.0.as_mut() else {
        return;
    };
    if scene.freezes() || shop.open.is_some() {
        player.1.0 = Vec3::ZERO;
        ride.motion.speed = 0.0;
        return;
    }
    let ahead = ride.motion.forward();
    let actual = player.1.0.xz().dot(ahead);
    if let Some(amount) = crash(ride.motion.speed, actual) {
        damage.write(Damage {
            target: player.0,
            amount,
            dir: ahead,
        });
        custody.knock_down(CRASH_SECS);
        info!("DEUX-ROUES : chute, {amount:.0} de dégâts");
    }
    // Un frottement contre un mur ralentit ; rien d'autre que la conduite n'accélère.
    if ride.motion.speed > 0.0 {
        ride.motion.speed = ride.motion.speed.min(actual.max(0.0) + 0.4);
    }
    let input = axes.movement.clamp_length_max(1.0);
    (ride.steer, ride.gas) = (input.x, input.y.max(0.0));
    let sprint = keys.pressed(Action::Sprint);
    ride.motion.step(
        &ride.kind.specs(),
        input.y,
        input.x,
        sprint,
        time.delta_secs(),
    );
    let wind = crate::world::wind(&weather, &time);
    ride.motion.blow(wind, time.delta_secs());
    let v = ride.motion.forward() * ride.motion.speed;
    player.1.0 = Vec3::new(v.x, 0.0, v.y);
}

/// Tombé, arrêté, entré quelque part ou monté en voiture : il n'est plus dessus. Les deux-roues
/// abandonnés au loin disparaissent.
fn get_off(
    mut commands: Commands,
    action: Res<PlayerAction>,
    mode: Res<State<PlayerMode>>,
    inside: Res<crate::interior::Inside>,
    mut riding: ResMut<Riding>,
    player: Single<&Transform, With<Player>>,
    kerb: Option<Res<Kerb>>,
    bikes: Query<&Bike>,
    left: Query<(Entity, &Transform), (With<Bike>, Without<ChildOf>, Without<Player>)>,
) {
    let me = player.translation;
    for (e, tf) in &left {
        if tf.translation.distance(me) > FORGET {
            commands.entity(e).try_despawn();
        }
    }
    let Some(ride) = riding.0 else { return };
    let thrown = action.pose.incapacitated() || action.pose == Pose::HandsUp || action.held > 0.0;
    if thrown || *mode.get() != PlayerMode::OnFoot || inside.0.is_some() {
        leave(&mut commands, &ride, me, kerb.as_deref(), &bikes);
        riding.0 = None;
    }
}

/// Il renverse les gens qu'il percute.
fn bump(
    time: Res<Time>,
    mut riding: ResMut<Riding>,
    player: Single<(Entity, &Transform), With<Player>>,
    people: Query<(Entity, &Transform, &Health), (Without<Player>, Without<Vehicle>)>,
    mut damage: MessageWriter<Damage>,
    mut crimes: MessageWriter<CrimeCommitted>,
    mut wait: Local<f32>,
) {
    *wait = (*wait - time.delta_secs()).max(0.0);
    let Some(ride) = riding.0.as_mut() else {
        return;
    };
    if ride.motion.speed < BUMP_SPEED || *wait > 0.0 {
        return;
    }
    let me = player.1.translation.xz();
    let dir = ride.motion.forward();
    let hit = people.iter().find(|(_, tf, hp)| {
        let to = tf.translation.xz() - me;
        hp.hp > 0.0 && to.length() < BUMP_RANGE && to.dot(dir) > 0.0 && tf.translation.y < 1.5
    });
    let Some((target, tf, health)) = hit else {
        return;
    };
    let amount = ride.motion.speed * BUMP_DAMAGE;
    damage.write(Damage {
        target,
        amount,
        dir,
    });
    // À zéro point de vie, `npc` signale déjà un meurtre.
    if after_hit(health.hp, amount) > 0.0 {
        crimes.write(CrimeCommitted {
            kind: CrimeKind::RunOver,
            pos: tf.translation,
            alarm: false,
        });
    }
    ride.motion.speed *= BUMP_KEEP;
    *wait = BUMP_AGAIN;
}

/// Sans regard ailleurs, la caméra revient derrière lui.
fn follow_ride(
    time: Res<Time>,
    axes: Res<Axes>,
    mut riding: ResMut<Riding>,
    mut cam: ResMut<OrbitCamera>,
) {
    let Some(ride) = riding.0.as_mut() else {
        return;
    };
    if ride.motion.speed > 1.0 {
        settle_behind(&mut cam, &mut ride.rest, &axes, ride.motion.yaw, &time);
    }
}

/// Ramène la caméra derrière quelqu'un de cap `yaw` quand on ne regarde plus ailleurs ; `rest` :
/// depuis combien de temps.
pub(super) fn settle_behind(
    cam: &mut OrbitCamera,
    rest: &mut f32,
    axes: &Axes,
    yaw: f32,
    time: &Time,
) {
    let looking = (axes.look_mouse + axes.look_pad).length() > 0.5;
    *rest = if looking {
        0.0
    } else {
        *rest + time.delta_secs()
    };
    if *rest > LOOK_REST {
        cam.yaw = ease_angle(cam.yaw, yaw, FOLLOW_RATE, time.delta_secs());
    }
}

/// Le corps et la machine penchent ensemble.
fn pose_bike(
    riding: Res<Riding>,
    model: Single<(&mut Transform, &mut PlayerModel, &mut Humanoid), Without<Bike>>,
    mut bikes: Query<(&Bike, &mut Transform), Without<PlayerModel>>,
) {
    let Some(ride) = riding.0 else { return };
    let (mut tf, mut model, mut person) = model.into_inner();
    let ground = Vec3::new(0.0, -HEIGHT / 2.0 + model.kerb, 0.0);
    let Motion { yaw, lean, .. } = ride.motion;
    model.yaw = yaw;
    (model.jump_height, model.jump_velocity) = (0.0, 0.0);
    *tf = Transform::from_translation(ground).with_rotation(
        Quat::from_rotation_y(yaw) * Quat::from_rotation_z(lean) * character::MODEL_FACING,
    );
    person.act = Act::Ride {
        scooter: ride.kind == BikeKind::Scooter,
    };
    (person.crouch, person.airborne) = (0.0, 0.0);
    person.steer = -ride.steer;
    if let Ok((bike, mut at)) = bikes.get_mut(ride.bike) {
        *at = bike.place(ground, yaw, lean);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 64.0;

    fn run(kind: BikeKind, throttle: f32, steer: f32, sprint: bool, secs: f32) -> Motion {
        let mut m = Motion::default();
        for _ in 0..(secs / DT) as usize {
            m.step(&kind.specs(), throttle, steer, sprint, DT);
        }
        m
    }

    #[test]
    fn a_scooter_is_faster_than_a_bicycle_and_a_bicycle_than_a_sprint() {
        let bicycle = run(BikeKind::Bicycle, 1.0, 0.0, false, 12.0).speed;
        let hard = run(BikeKind::Bicycle, 1.0, 0.0, true, 12.0).speed;
        let scooter = run(BikeKind::Scooter, 1.0, 0.0, false, 20.0).speed;
        assert!(bicycle > 6.0 && bicycle <= BICYCLE.cruise, "{bicycle}");
        assert!(hard > SPRINT_SPEED + 2.0 && hard <= BICYCLE.top, "{hard}");
        assert!(scooter > 16.0 && scooter <= SCOOTER.top, "{scooter}");
    }

    #[test]
    fn it_brakes_then_backs_up_slowly_and_coasts_to_a_stop() {
        let mut m = run(BikeKind::Scooter, 1.0, 0.0, false, 10.0);
        for _ in 0..(3.0 / DT) as usize {
            m.step(&SCOOTER, -1.0, 0.0, false, DT);
        }
        assert_eq!(m.speed, -REVERSE);
        let mut m = run(BikeKind::Bicycle, 1.0, 0.0, false, 10.0);
        for _ in 0..(12.0 / DT) as usize {
            m.step(&BICYCLE, 0.0, 0.0, false, DT);
        }
        assert_eq!(m.speed, 0.0);
    }

    #[test]
    fn steering_right_turns_right_and_leans_right_but_not_when_stopped() {
        let still = run(BikeKind::Scooter, 0.0, 1.0, false, 2.0);
        assert_eq!(still.yaw, 0.0);
        let m = run(BikeKind::Scooter, 1.0, 1.0, false, 1.2);
        assert!(m.forward().x > 0.1, "à droite : +X quand on part vers -Z");
        assert!(m.lean < -0.05 && m.lean >= -LEAN_MAX);
    }

    /// Un scooter lancé doit pouvoir prendre un carrefour (rayon d'environ 12 m) en ralentissant.
    #[test]
    fn a_scooter_can_take_a_street_corner() {
        let mut m = Motion {
            speed: 8.0,
            ..default()
        };
        let mut t = 0.0;
        while m.yaw > -PI / 2.0 && t < 10.0 {
            m.step(&SCOOTER, 0.45, 1.0, false, DT);
            t += DT;
        }
        assert!(
            t * 8.0 / (PI / 2.0) < 12.0,
            "rayon {}",
            t * 8.0 / (PI / 2.0)
        );
    }

    /// Une rafale d'orage venue de la gauche pousse vers la droite, sans jamais le retourner ; on
    /// la corrige en braquant un peu.
    #[test]
    fn a_gust_from_the_left_pushes_right() {
        let ridden = |steer: f32| {
            let mut m = Motion {
                speed: 9.0,
                ..default()
            };
            for _ in 0..(5.0 / DT) as usize {
                m.step(&SCOOTER, 0.5, steer, false, DT);
                m.blow(Vec2::X * 8.0, DT);
            }
            m
        };
        let free = ridden(0.0);
        assert!((-0.8..-0.3).contains(&free.yaw), "{}", free.yaw);
        assert!((0.08..0.25).contains(&free.lean), "{}", free.lean);
        assert!(ridden(-0.15).yaw > free.yaw + 0.3, "il corrige");
        let mut still = Motion::default();
        still.blow(Vec2::X * 8.0, DT);
        assert_eq!(still, Motion::default());
    }

    #[test]
    fn a_scrape_is_not_a_crash_but_a_wall_is() {
        assert_eq!(crash(17.0, 14.0), None);
        assert!(crash(17.0, 0.0).is_some_and(|d| (20.0..60.0).contains(&d)));
        assert_eq!(crash(4.0, 0.0), None, "à l'allure d'un trot");
    }
}
