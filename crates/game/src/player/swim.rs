//! Nager : plonger d'un quai, d'un pont ou d'un bateau, tomber du ciel dans la rivière, puis
//! remonter à terre ou à bord.
//!
//! La hauteur du joueur est verrouillée dans le reste du jeu ; ici, `paddle` la règle à chaque pas,
//! comme `skydive`. L'eau, les quais et les ponts sont ceux des bateaux (`boat::River`).
//!
//! La nage (`Stroke`), les sauts (`Hop`) et le choc à l'eau sont des fonctions pures, testées en
//! bas.

use std::f32::consts::{FRAC_PI_2, TAU};

use super::*;
use crate::boat::hull::Waterway;
use crate::boat::{BOARD_REACH, Boat, River, gap_to_hull};
use crate::core::{MapData, WantedLevel};
use crate::input::offers::{PRIORITY_ALONE, PRIORITY_PLACE};
use crate::input::{Offers, feedback::Notice};
use crate::interior::{InteractSet, Prompt};

// --- Réglages -------------------------------------------------------------------------------

/// Milieu du corps sous la surface (m) quand il flotte, tête hors de l'eau.
const FLOAT: f32 = 0.62;
/// Nage tranquille et crawl (m/s), et vivacité dans l'eau (1/s).
const CRUISE: f32 = 1.5;
const CRAWL: f32 = 2.7;
const DRIVE: f32 = 1.9;
const TURN: f32 = 4.0;
/// Flottaison : rappel (1/s²) et frottement (1/s), et part de la vitesse gardée sous la surface.
const BUOYANCY: f32 = 9.0;
const DRAG: f32 = 3.4;
const SINK_KEEP: f32 = 0.35;
const SINK_MAX: f32 = 5.0;
/// Clapot : hauteur (m) et rythme (rad/s).
const BOB: (f32, f32) = (0.04, 1.7);
/// Plonger : le bord de l'eau doit être à moins de tant (m) devant lui ; il tombe un peu plus loin.
const EDGE_REACH: f32 = 3.0;
const EDGE_CLEAR: f32 = 1.7;
/// Élan vers le haut (m) d'un plongeon.
const SPRING: f32 = 0.7;
const GRAVITY: f32 = 9.8;
/// Remonter : quai à moins de tant (m), vitesse (m/s) le long du mur, et temps pour enjamber (s).
const CLIMB_REACH: f32 = 3.0;
const CLIMB_SPEED: f32 = 2.9;
const CLIMB_OVER: f32 = 0.55;
/// Tomber à l'eau plus vite que `SAFE_ENTRY` (m/s) blesse, de tant de points par m/s.
const SAFE_ENTRY: f32 = 15.0;
const ENTRY_DAMAGE: f32 = 7.0;
/// Hauteur libre (m) sous une voûte pour passer.
const CLEARANCE: f32 = 1.2;
/// Temps entre deux recherches de la rive (s).
const LOOK_EVERY: f32 = 0.15;
/// La caméra ne descend pas sous l'eau.
const PITCH_MIN: f32 = 0.06;
/// Ronds dans l'eau : nombre, durée (s), rayon final (m), et temps entre deux.
const RINGS: usize = 10;
const RING_SECS: f32 = 1.7;
const RING_RADIUS: f32 = 1.9;
const RING_EVERY: (f32, f32) = (0.55, 1.6);

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Quelqu'un qui flotte. `yaw` : 0 regarde vers -Z.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Stroke {
    pub vel: Vec2,
    pub yaw: f32,
    /// Enfoncement (m) sous sa position de flottaison, et sa vitesse (m/s).
    pub depth: f32,
    pub sink: f32,
    /// À plat (1) ou debout dans l'eau (0).
    pub flat: f32,
}

impl Stroke {
    /// Entre dans l'eau à la vitesse `vel` (m/s).
    pub fn enter(vel: Vec3, yaw: f32) -> Self {
        Self {
            vel: vel.xz().clamp_length_max(CRAWL),
            yaw,
            sink: (-vel.y * SINK_KEEP).clamp(0.0, SINK_MAX),
            ..default()
        }
    }

    /// Avance d'un pas. `want` : vitesse voulue dans le plan.
    pub fn step(&mut self, want: Vec2, dt: f32) {
        let ease = |rate: f32| 1.0 - (-rate * dt).exp();
        self.vel += (want - self.vel) * ease(DRIVE);
        self.sink += (-self.depth * BUOYANCY - self.sink * DRAG) * dt;
        self.depth += self.sink * dt;
        let speed = self.vel.length();
        if speed > 0.3 {
            self.yaw = ease_angle(self.yaw, (-self.vel.x).atan2(-self.vel.y), TURN, dt);
        }
        let flat = ((speed - 0.35) / 0.8).clamp(0.0, 1.0);
        self.flat += (flat - self.flat) * ease(3.0);
    }
}

/// Un déplacement joué d'avance : le plongeon, ou la remontée le long du quai.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Hop {
    from: Vec3,
    to: Vec3,
    pub t: f32,
    pub secs: f32,
}

impl Hop {
    /// Saute de `from`, avec un peu d'élan, et touche l'eau en `to`.
    fn plunge(from: Vec3, to: Vec3) -> Self {
        let rise = (2.0 * SPRING / GRAVITY).sqrt();
        let drop = (2.0 * (from.y + SPRING - to.y).max(0.0) / GRAVITY).sqrt();
        Self {
            from,
            to,
            t: 0.0,
            secs: rise + drop,
        }
    }

    fn plunge_at(&self) -> Vec3 {
        let t = self.t.min(self.secs);
        let up = (2.0 * GRAVITY * SPRING).sqrt();
        self.from
            .lerp(self.to, t / self.secs)
            .with_y(self.from.y + up * t - GRAVITY / 2.0 * t * t)
    }

    /// Vitesse au moment de toucher l'eau.
    fn impact(&self) -> Vec3 {
        let up = (2.0 * GRAVITY * SPRING).sqrt();
        ((self.to - self.from) / self.secs).with_y(up - GRAVITY * self.secs)
    }

    /// Monte droit le long du quai, puis l'enjambe.
    fn climb(from: Vec3, to: Vec3) -> Self {
        let height = (to.y - from.y).max(0.0);
        Self {
            from,
            to,
            t: 0.0,
            secs: height / CLIMB_SPEED + CLIMB_OVER,
        }
    }

    fn climb_at(&self) -> Vec3 {
        let wall = self.secs - CLIMB_OVER;
        let up = if wall > 0.0 {
            (self.t / wall).min(1.0)
        } else {
            1.0
        };
        let over = ((self.t - wall) / CLIMB_OVER).clamp(0.0, 1.0);
        let over = over * over * (3.0 - 2.0 * over);
        // Le long du mur, il s'en approche un peu : les mains le touchent.
        let near = self.from.lerp(self.to, 0.25 * up + 0.75 * over);
        near.with_y(self.from.y + (self.to.y - self.from.y) * up)
    }

    fn yaw(&self) -> f32 {
        let d = self.to - self.from;
        (-d.x).atan2(-d.z)
    }

    fn done(&self) -> bool {
        self.t >= self.secs
    }
}

/// Dégâts en touchant l'eau à `fall` m/s.
pub(super) fn entry_damage(fall: f32) -> f32 {
    (fall - SAFE_ENTRY).max(0.0) * ENTRY_DAMAGE
}

/// Peut-on nager ici : de l'eau, et ni pile ni voûte basse ?
fn open(water: &Waterway, p: Vec2) -> bool {
    water.wet(p) && water.headroom(p).is_none_or(|room| room > CLEARANCE)
}

/// Vitesse possible en `p` : contre une pile ou un quai, il glisse le long.
fn slide(open: impl Fn(Vec2) -> bool, p: Vec2, vel: Vec2) -> Vec2 {
    let dir = vel.normalize_or_zero();
    if dir == Vec2::ZERO || !open(p) {
        return vel; // déjà coincé : qu'il puisse au moins en sortir
    }
    [0.0_f32, 25.0, -25.0, 50.0, -50.0, 75.0, -75.0]
        .into_iter()
        .map(|deg| {
            let turn = deg.to_radians();
            Vec2::from_angle(turn).rotate(vel) * turn.cos()
        })
        .find(|v| open(p + v.normalize_or_zero() * 0.5))
        .unwrap_or(Vec2::ZERO)
}

/// Le point le plus proche de `p` où `ok`, à moins de `reach` : des cercles de plus en plus grands.
fn nearest(p: Vec2, reach: f32, ok: impl Fn(Vec2) -> bool) -> Option<Vec2> {
    let rings = (reach / 0.4).ceil() as usize;
    (1..=rings).find_map(|r| {
        let radius = reach * r as f32 / rings as f32;
        (0..20)
            .map(|i| p + Vec2::from_angle(TAU * i as f32 / 20.0) * radius)
            .find(|q| ok(*q))
    })
}

// --- Dans le jeu ----------------------------------------------------------------------------

/// Le joueur dans l'eau, ou en train d'y aller ou d'en sortir.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub(crate) enum Swim {
    #[default]
    Dry,
    Plunge(Hop),
    Afloat(Stroke),
    Climb(Hop),
}

impl Swim {
    pub(crate) fn wet(&self) -> bool {
        *self != Self::Dry
    }

    /// Il tombe à l'eau à la vitesse `vel`.
    pub(crate) fn fall_in(vel: Vec3, yaw: f32) -> Self {
        Self::Afloat(Stroke::enter(vel, yaw))
    }
}

/// Hauteur du joueur (centre) qui flotte.
pub(crate) fn float_y(water: &Waterway) -> f32 {
    water.water_y() - FLOAT
}

/// Bruits d'eau, joués par `audio::foley`.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub(crate) enum WaterNoise {
    /// Il tombe à l'eau : force de 0 à 1.
    Splash(f32),
    /// Un mouvement de bras.
    Stroke,
    /// Un petit plouf là-bas : un bouchon, un poisson (plan XZ).
    Plop(Vec2),
}

/// Ce que la rive permet là où il est.
#[derive(Resource, Default)]
pub(super) struct Shore {
    /// Où il toucherait l'eau en plongeant.
    dive: Option<Vec2>,
    /// Où il reprendrait pied.
    land: Option<Vec2>,
    /// Un bateau à portée garde la touche E.
    boat: bool,
    /// Il peut lancer sa ligne ici.
    pub(super) fish: bool,
    timer: f32,
}

/// Un rond dans l'eau : son âge (s) et sa taille.
#[derive(Component)]
struct Ring {
    age: f32,
    size: f32,
}

#[derive(Resource)]
struct Rings {
    next: usize,
    pool: Vec<Entity>,
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Swim>()
        .init_resource::<Shore>()
        .init_resource::<Offers>()
        .add_message::<WaterNoise>()
        .add_systems(OnEnter(AppState::MainMenu), reset)
        .add_systems(OnEnter(AppState::Playing), spawn_rings)
        .add_systems(
            Update,
            hold_keys
                .before(GameSet::Input)
                .run_if(in_state(crate::core::Pause::Running)),
        )
        .add_systems(
            Update,
            look_ashore
                .in_set(GameSet::Input)
                .after(InteractSet)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (settle_state, keep_camera_dry)
                .chain()
                .before(orbit_camera)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (pose_swim.after(animate_player), ripple)
                .chain()
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            paddle
                .after(walk)
                .run_if(in_state(AppState::Playing))
                .run_if(in_state(PlayerMode::OnFoot)),
        );
}

fn reset(mut swim: ResMut<Swim>) {
    *swim = Swim::Dry;
}

/// Espace au bord de l'eau : il plonge. Dans l'eau, les mains sont prises : E sort de l'eau ou monte
/// à bord, le reste attend la terre ferme.
fn hold_keys(
    mut keys: ResMut<ButtonInput<Action>>,
    mut swim: ResMut<Swim>,
    shore: Res<Shore>,
    hands: Occupied,
    river: Option<Res<River>>,
    player: Single<&Transform, With<Player>>,
) {
    let Some(river) = river else { return };
    let me = player.translation;
    match *swim {
        Swim::Dry => {
            if let Some(at) = shore.dive
                && keys.just_pressed(Action::Jump)
                && !hands.busy()
            {
                keys.release(Action::Jump);
                keys.clear_just_pressed(Action::Jump);
                let to = Vec3::new(at.x, float_y(&river.0), at.y);
                *swim = Swim::Plunge(Hop::plunge(me, to));
                info!("NAGE : il plonge");
            }
            return;
        }
        Swim::Afloat(_) => {
            if let Some(at) = shore.land
                && !shore.boat
                && !hands.busy()
                && keys.just_pressed(Action::Interact)
            {
                let to = Vec3::new(at.x, HEIGHT / 2.0, at.y);
                *swim = Swim::Climb(Hop::climb(me, to));
                info!("NAGE : il remonte à terre");
            }
        }
        Swim::Plunge(_) | Swim::Climb(_) => {}
    }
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
    if !(shore.boat && matches!(*swim, Swim::Afloat(_))) {
        keys.clear_just_pressed(Action::Interact);
    }
}

/// Cherche l'eau devant lui, ou la terre autour de lui, et propose d'y aller.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn look_ashore(
    time: Res<Time>,
    (map, river): (Res<MapData>, Option<Res<River>>),
    (mode, swim, dive, riding): (
        Res<State<PlayerMode>>,
        Res<Swim>,
        Res<skydive::Skydive>,
        Res<bike::Riding>,
    ),
    (inside, fishing): (Res<crate::interior::Inside>, Res<fishing::Fishing>),
    cam: Res<OrbitCamera>,
    player: Single<&Transform, With<Player>>,
    (boats, cars): (
        Query<(&Transform, &Boat), Without<Player>>,
        Query<
            super::Enterable,
            (
                With<Vehicle>,
                Without<Player>,
                Without<crate::traffic::Broken>,
            ),
        >,
    ),
    (action, wanted): (Res<PlayerAction>, Res<WantedLevel>),
    mut shore: ResMut<Shore>,
    (mut prompt, mut offers): (ResMut<Prompt>, ResMut<Offers>),
) {
    let grounded = *mode.get() == PlayerMode::OnFoot
        && inside.0.is_none()
        && matches!(*dive, skydive::Skydive::Ground)
        && riding.0.is_none();
    // Une ligne à l'eau : ni plongeon, ni autre lancer.
    let (Some(river), true) = (river, grounded && !fishing.active()) else {
        *shore = Shore::default();
        return;
    };
    let me = player.translation.xz();
    let afloat = matches!(*swim, Swim::Afloat(_));
    let moored = boats
        .iter()
        .any(|(tf, b)| b.sound() && gap_to_hull(tf, &b.hull, me) < BOARD_REACH);
    shore.boat = afloat && moored;
    shore.timer -= time.delta_secs();
    if shore.timer <= 0.0 {
        shore.timer = LOOK_EVERY;
        shore.dive = (*swim == Swim::Dry)
            .then(|| {
                let ahead = Vec2::new(-cam.yaw.sin(), -cam.yaw.cos());
                let over = |p: Vec2| crate::map::over_river(&map, p.into());
                let steps = (EDGE_REACH / 0.2) as usize;
                let edge = (3..=steps)
                    .map(|i| me + ahead * 0.2 * i as f32)
                    .find(|p| over(*p))?;
                let at = edge + ahead * EDGE_CLEAR;
                (over(at) && open(&river.0, at)).then_some(at)
            })
            .flatten();
        shore.land = afloat
            .then(|| {
                // Loin de tout bord : inutile de chercher plus.
                let bank = (0..12)
                    .map(|i| me + Vec2::from_angle(TAU * i as f32 / 12.0) * CLIMB_REACH)
                    .any(|p| !river.0.wet(p));
                let dry = |p: Vec2| {
                    !river.0.wet(p) && crate::map::is_playable(&map, p.into(), RADIUS + 0.1)
                };
                bank.then(|| nearest(me, CLIMB_REACH, dry)).flatten()
            })
            .flatten();
    }
    // Un bateau à quai ou une voiture à portée garde la touche E.
    let ahead = Vec2::new(-cam.yaw.sin(), -cam.yaw.cos());
    shore.fish = shore.dive.is_some()
        && !moored
        && fishing::allowed(&action, &wanted)
        && fishing::reach(me, ahead, |p| river.0.wet(p)).is_some()
        && super::nearest_enterable(player.translation, cars.iter()).is_none();
    if shore.dive.is_some() {
        prompt.invite(if shore.fish {
            "ESPACE : PLONGER · E : PÊCHER"
        } else {
            "ESPACE : PLONGER"
        });
        offers.offer(Action::Jump, PRIORITY_ALONE, "Plonger");
        if shore.fish {
            offers.offer(Action::Interact, PRIORITY_ALONE, "Pêcher");
        }
    } else if shore.land.is_some() && !shore.boat {
        prompt.invite("E : SORTIR DE L'EAU");
        offers.offer(Action::Interact, PRIORITY_PLACE, "Sortir de l'eau");
    }
}

/// Un pas dans l'eau. La vitesse à plat passe par la physique (quais et bateaux l'arrêtent), la
/// hauteur est réglée ici.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn paddle(
    time: Res<Time>,
    axes: Res<Axes>,
    keys: Res<ButtonInput<Action>>,
    cam: Res<OrbitCamera>,
    action: Res<PlayerAction>,
    river: Option<Res<River>>,
    mut swim: ResMut<Swim>,
    mut player: Single<(&mut Position, &mut LinearVelocity), With<Player>>,
    mut noises: MessageWriter<WaterNoise>,
    mut reach: Local<f32>,
) {
    let Some(river) = river else { return };
    let dt = time.delta_secs();
    let (pos, vel) = &mut *player;
    match &mut *swim {
        Swim::Dry => {}
        Swim::Plunge(hop) => {
            hop.t += dt;
            (pos.0, vel.0) = (hop.plunge_at(), Vec3::ZERO);
            if hop.done() {
                let (hit, yaw) = (hop.impact(), hop.yaw());
                noises.write(WaterNoise::Splash((-hit.y / SAFE_ENTRY).clamp(0.2, 1.0)));
                *swim = Swim::fall_in(hit, yaw);
            }
        }
        Swim::Climb(hop) => {
            hop.t += dt;
            (pos.0, vel.0) = (hop.climb_at(), Vec3::ZERO);
            if hop.done() {
                pos.0.y = HEIGHT / 2.0;
                *swim = Swim::Dry;
            }
        }
        Swim::Afloat(stroke) => {
            let speed = if keys.pressed(Action::Sprint) {
                CRAWL
            } else {
                CRUISE
            };
            let push = axes.movement.clamp_length_max(1.0);
            let want = if action.pose.incapacitated() {
                Vec2::ZERO
            } else {
                walk_velocity(axes.movement, cam.yaw, speed * push.length()).xz()
            };
            stroke.step(want, dt);
            let go = slide(|p| open(&river.0, p), pos.0.xz(), stroke.vel);
            vel.0 = Vec3::new(go.x, 0.0, go.y);
            let bob = BOB.0 * (time.elapsed_secs() * BOB.1).sin();
            pos.0.y = float_y(&river.0) - stroke.depth + bob;
            // Un bruit de brassée tous les deux mètres environ.
            *reach += go.length() * dt;
            if *reach > 2.1 {
                *reach = 0.0;
                noises.write(WaterNoise::Stroke);
            }
        }
    }
}

/// Au niveau de l'eau, à pied : il nage, d'où qu'il vienne (jeté d'un bateau, par exemple). Monté à
/// bord, arrêté ou emmené à l'hôpital : il n'est plus dans l'eau.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn settle_state(
    mode: Res<State<PlayerMode>>,
    river: Option<Res<River>>,
    dive: Res<skydive::Skydive>,
    cam: Res<OrbitCamera>,
    mut swim: ResMut<Swim>,
    mut player: Single<(&mut Transform, &mut Position), With<Player>>,
    mut noises: MessageWriter<WaterNoise>,
    mut notices: MessageWriter<Notice>,
) {
    let Some(river) = river else { return };
    if *mode.get() != PlayerMode::OnFoot {
        swim.set_if_neq(Swim::Dry);
        return;
    }
    let here = player.0.translation;
    if *swim == Swim::Dry {
        let low = here.y < river.0.water_y() + 1.0;
        if low && !dive.falling() && river.0.wet(here.xz()) {
            *swim = Swim::Afloat(Stroke::enter(Vec3::NEG_Y * 6.0, cam.yaw));
            noises.write(WaterNoise::Splash(0.5));
            notices.write(swim_notice());
            info!("NAGE : à l'eau");
        }
        return;
    }
    if !matches!(*swim, Swim::Afloat(_)) {
        return;
    }
    // Collé au quai, il peut dépasser d'un cheveu : seul un vrai départ compte.
    let away = nearest(here.xz(), 1.0, |p| river.0.wet(p)).is_none() && !river.0.wet(here.xz());
    if away {
        *swim = Swim::Dry;
        player.0.translation.y = HEIGHT / 2.0;
        player.1.0 = here.with_y(HEIGHT / 2.0);
    }
}

/// Au ras de l'eau, la caméra regarde toujours un peu d'en haut.
fn keep_camera_dry(swim: Res<Swim>, mut cam: ResMut<OrbitCamera>) {
    if matches!(*swim, Swim::Afloat(_)) && !cam.is_first_person() && cam.pitch < PITCH_MIN {
        cam.pitch = PITCH_MIN;
    }
}

/// Saut de l'ange, crawl, ou montée à l'échelle.
fn pose_swim(
    swim: Res<Swim>,
    action: Res<PlayerAction>,
    model: Single<(&mut Transform, &mut PlayerModel, &mut Humanoid)>,
) {
    let (mut tf, mut model, mut person) = model.into_inner();
    let (yaw, tilt, lift, act) = match *swim {
        Swim::Dry => return,
        Swim::Plunge(hop) => {
            let k = (hop.t / hop.secs).clamp(0.0, 1.0);
            // Il bascule en avant et entre dans l'eau tête la première.
            (hop.yaw(), 0.2 + 2.3 * k, 0.0, Act::Skydive { canopy: 0.0 })
        }
        // Mort ou sonné : il flotte sur le dos ou sur le ventre.
        Swim::Afloat(s) if action.pose.incapacitated() => {
            tf.translation.y = -HEIGHT / 2.0 + FLOAT + s.depth;
            return;
        }
        Swim::Afloat(s) => (s.yaw, 1.40 * s.flat, 0.42 * s.flat, Act::Swim),
        Swim::Climb(hop) => (hop.yaw(), 0.0, 0.0, Act::Climb),
    };
    model.yaw = yaw;
    (model.jump_height, model.jump_velocity) = (0.0, 0.0);
    let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-tilt);
    // Le corps pivote autour du bassin.
    let pelvis = Vec3::Y * 0.95;
    let root = Vec3::NEG_Y * (HEIGHT / 2.0) + Vec3::Y * lift;
    *tf = Transform::from_translation(root + pelvis - turn * pelvis)
        .with_rotation(turn * character::MODEL_FACING);
    person.act = act;
    (person.airborne, person.crouch, person.steer) = (0.0, 0.0, 0.0);
}

fn spawn_rings(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mesh = meshes.add(Annulus::new(0.86, 1.0).mesh().resolution(40));
    let pool = (0..RINGS)
        .map(|_| {
            commands
                .spawn((
                    Name::new("Rond dans l'eau"),
                    Ring {
                        age: RING_SECS,
                        size: 1.0,
                    },
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(materials.add(StandardMaterial {
                        base_color: Color::srgba(0.90, 0.95, 0.97, 0.0),
                        alpha_mode: AlphaMode::Blend,
                        perceptual_roughness: 0.35,
                        ..default()
                    })),
                    Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
                    Visibility::Hidden,
                    bevy::light::NotShadowCaster,
                    DespawnOnExit(AppState::Playing),
                ))
                .id()
        })
        .collect();
    commands.insert_resource(Rings { next: 0, pool });
}

/// Des ronds s'élargissent autour du nageur, plus grands quand il tombe à l'eau.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn ripple(
    time: Res<Time>,
    swim: Res<Swim>,
    river: Option<Res<River>>,
    rings: Option<ResMut<Rings>>,
    player: Single<&Transform, (With<Player>, Without<Ring>)>,
    mut noises: MessageReader<WaterNoise>,
    mut shown: Query<(
        &mut Ring,
        &mut Transform,
        &mut Visibility,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut wait: Local<f32>,
) {
    let (Some(river), Some(mut rings)) = (river, rings) else {
        return;
    };
    let dt = time.delta_secs();
    let me = player.translation.xz();
    let mut born: Vec<(f32, Vec2)> = noises
        .read()
        .filter_map(|n| match n {
            WaterNoise::Splash(force) => Some((1.0 + 1.6 * force, me)),
            WaterNoise::Plop(at) => Some((0.9, *at)),
            WaterNoise::Stroke => None,
        })
        .collect();
    if let Swim::Afloat(stroke) = *swim {
        *wait -= dt;
        if *wait <= 0.0 {
            *wait = RING_EVERY.1 + (RING_EVERY.0 - RING_EVERY.1) * stroke.flat;
            born.push((0.8, me));
        }
    }
    for (size, at) in born {
        let next = rings.next;
        rings.next = (next + 1) % RINGS;
        if let Ok((mut ring, mut tf, ..)) = shown.get_mut(rings.pool[next]) {
            *ring = Ring { age: 0.0, size };
            tf.translation = Vec3::new(at.x, river.0.water_y() + 0.03, at.y);
        }
    }
    for (mut ring, mut tf, mut seen, material) in &mut shown {
        if ring.age >= RING_SECS {
            seen.set_if_neq(Visibility::Hidden);
            continue;
        }
        ring.age += dt;
        let k = (ring.age / RING_SECS).min(1.0);
        tf.scale = Vec3::splat((0.25 + 0.75 * k.sqrt()) * RING_RADIUS * ring.size);
        seen.set_if_neq(Visibility::Inherited);
        if let Some(mut m) = materials.get_mut(&material.0) {
            m.base_color.set_alpha(0.42 * (1.0 - k) * (1.0 - k));
        }
    }
}

/// Il n'y a pas de quai pour descendre du bateau : il saute à l'eau de ce côté.
pub(crate) fn overboard(water: &Waterway, tf: &Transform, half: Vec2) -> Option<Vec3> {
    let gap = RADIUS + 0.7;
    [
        Vec3::new(-half.x - gap, 0.0, 0.0),
        Vec3::new(half.x + gap, 0.0, 0.0),
        Vec3::new(0.0, 0.0, half.y + gap),
    ]
    .into_iter()
    .map(|p| (tf.translation + tf.rotation * p).with_y(float_y(water)))
    .find(|p| open(water, p.xz()))
}

/// Quelques mots la première fois.
pub(super) fn swim_notice() -> Notice {
    Notice("COURIR : CRAWL · E PRÈS DU QUAI : SORTIR".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn he_surfaces_after_a_dive() {
        let mut s = Stroke::enter(Vec3::new(2.0, -11.0, 0.0), 0.0);
        let mut deepest = 0.0_f32;
        for _ in 0..600 {
            s.step(Vec2::ZERO, DT);
            deepest = deepest.max(s.depth);
        }
        assert!((0.4..1.6).contains(&deepest), "{deepest}");
        assert!(s.depth.abs() < 0.01 && s.vel.length() < 0.01);
    }

    #[test]
    fn swimming_is_slower_than_running_and_lays_him_flat() {
        let mut s = Stroke::default();
        for _ in 0..240 {
            s.step(Vec2::new(0.0, -CRAWL), DT);
        }
        assert!((s.vel.y + CRAWL).abs() < 0.05 && CRAWL < SPRINT_SPEED);
        assert!(s.flat > 0.95 && s.yaw.abs() < 0.05, "{s:?}");
    }

    #[test]
    fn a_dive_ends_exactly_where_it_should() {
        let (from, to) = (Vec3::new(1.0, 0.9, 2.0), Vec3::new(4.0, -6.62, 2.0));
        let mut hop = Hop::plunge(from, to);
        assert!(hop.plunge_at().distance(from) < 1e-4);
        hop.t = 0.2;
        assert!(hop.plunge_at().y > from.y, "un peu d'élan");
        hop.t = hop.secs;
        assert!(hop.plunge_at().distance(to) < 1e-3, "{}", hop.plunge_at());
        // Du haut d'un quai, on ne se blesse pas ; tombé d'un avion, si.
        assert_eq!(entry_damage(-hop.impact().y), 0.0);
        assert!(entry_damage(48.0) > 200.0);
    }

    #[test]
    fn climbing_follows_the_wall_then_steps_over() {
        let (from, to) = (Vec3::new(0.0, -6.6, 0.0), Vec3::new(2.0, 0.9, 0.0));
        let mut hop = Hop::climb(from, to);
        assert!(hop.climb_at().distance(from) < 1e-4);
        hop.t = (hop.secs - CLIMB_OVER) * 0.99;
        let top = hop.climb_at();
        assert!(top.y > 0.7 && top.x < 0.6, "encore le long du mur : {top}");
        hop.t = hop.secs;
        assert!(hop.climb_at().distance(to) < 1e-4 && hop.done());
    }

    #[test]
    fn he_slides_along_a_bridge_pier() {
        // De l'eau partout, sauf à droite de x = 1.
        let open = |p: Vec2| p.x < 1.0;
        let (p, want) = (Vec2::new(0.8, 0.0), Vec2::new(1.0, 1.0));
        let v = slide(open, p, want);
        assert!(v.y > 0.5 && open(p + v.normalize() * 0.5), "{v}");
        assert!(v.length() < want.length(), "il n'y gagne pas de vitesse");
        let free = slide(open, Vec2::ZERO, Vec2::X);
        assert_eq!(free, Vec2::X);
    }

    #[test]
    fn the_nearest_bank_wins() {
        let land = |p: Vec2| p.x > 1.0 || p.x < -2.5;
        let at = nearest(Vec2::ZERO, CLIMB_REACH, land).expect("une rive");
        assert!(at.x > 1.0 && at.length() < 1.6, "{at}");
        assert_eq!(nearest(Vec2::ZERO, 0.8, land), None);
    }
}
