//! Vol à l'arraché (scène de rue, GTA VI) : un passant arrache le sac d'un autre et s'enfuit. Le
//! joueur peut le rattraper et le plaquer (E), le frapper ou le tenir en joue : le sac tombe. Il le
//! rend contre une récompense, ou le garde et vide le contenu.
//!
//! La police n'a rien à y voir : plaquer un voleur n'est pas un crime. Le blesser en reste un.
//!
//! Les choix (`cast`, `outcome`) sont des fonctions pures, testées en bas.

use super::*;
use crate::core::WantedLevel as Wanted;
use crate::hud::feed::{Filmed, Story};
use crate::hud::minimap::StreetMarks;
use crate::map::Kerb;
use crate::mission::PhoneInfo;
use crate::player::Cutscene;

// --- Réglages -------------------------------------------------------------------------------

/// Temps entre deux scènes (s), et entre deux essais quand personne ne convient.
const EVERY: (f32, f32) = (100.0, 210.0);
const RETRY: f32 = 4.0;
/// La victime est entre ces distances du joueur (m), le voleur entre celles-ci d'elle.
const VICTIM_DIST: (f32, f32) = (9.0, 32.0);
const THIEF_DIST: (f32, f32) = (3.0, 25.0);
/// Il arrache le sac à cette distance (m) ; il renonce s'il met plus longtemps (s).
const SNATCH_RANGE: f32 = 0.95;
const APPROACH_SECS: f32 = 9.0;
/// Portée (m) d'un plaquage ; vitesse (m/s) à laquelle le voleur tombe.
const TACKLE_RANGE: f32 = 1.9;
const TACKLE_PUSH: f32 = 2.6;
const TACKLE_UP: f32 = 1.7;
/// Au-delà de cette distance (m) du joueur, ou après ce temps (s), le voleur a disparu.
const LOST_DIST: f32 = 80.0;
const CHASE_SECS: f32 = 75.0;
/// Ramasser le sac, puis le rendre : portées (m). Sans nouvelles après `KEEP_SECS` s, ou s'il
/// s'éloigne de `KEEP_DIST` m de la victime, le joueur l'a gardé.
const PICK_RANGE: f32 = 1.4;
const GIVE_RANGE: f32 = 2.4;
const KEEP_SECS: f32 = 60.0;
const KEEP_DIST: f32 = 75.0;
/// Récompense (€), et contenu du sac (€) si on le garde : garder rapporte un peu plus.
const REWARD: (f32, f32) = (40.0, 110.0);
const CONTENTS: (f32, f32) = (60.0, 160.0);
/// Flèche au-dessus de la tête de celui qu'il faut trouver : hauteur (m) et tours par seconde.
const ARROW_HEIGHT: f32 = 2.2;
const ARROW_SPIN: f32 = 0.35;

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Un passant tranquille, qui peut tenir un rôle.
#[derive(Debug, Clone, Copy)]
struct Walker<T> {
    who: T,
    at: Vec2,
    /// Le joueur le voit : il peut être la victime. Le voleur, lui, arrive de n'importe où.
    seen: bool,
    /// Rien dans les mains : il peut être le voleur.
    free: bool,
}

/// Parmi eux, une victime près du joueur et un voleur près d'elle : le couple le plus serré.
/// `clear` : rien entre deux points.
fn cast<T: Copy + PartialEq>(
    me: Vec2,
    people: &[Walker<T>],
    clear: impl Fn(Vec2, Vec2) -> bool,
) -> Option<(T, T)> {
    let within = |d: f32, (lo, hi): (f32, f32)| (lo..=hi).contains(&d);
    let mut pairs: Vec<(f32, T, T)> = Vec::new();
    for v in people.iter().filter(|p| p.seen) {
        if !within(v.at.distance(me), VICTIM_DIST) || !clear(me, v.at) {
            continue;
        }
        for t in people.iter().filter(|p| p.free) {
            let d = t.at.distance(v.at);
            if t.who != v.who && within(d, THIEF_DIST) && clear(t.at, v.at) {
                pairs.push((d, v.who, t.who));
            }
        }
    }
    pairs
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, victim, thief)| (victim, thief))
}

/// Montant arrondi à 5 €, selon un tirage `roll` entre 0 et 1.
pub(super) fn amount(roll: f32, (lo, hi): (f32, f32)) -> u32 {
    ((lo + (hi - lo) * roll.clamp(0.0, 1.0)) / 5.0).round() as u32 * 5
}

/// Où en est la scène.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    /// Le voleur court vers sa victime.
    Approach,
    /// Il s'enfuit avec le sac.
    Chase,
    /// Le sac est par terre.
    Dropped(Vec2),
    /// Le joueur a le sac.
    Held,
}

struct Scene {
    victim: Entity,
    thief: Entity,
    bag: Entity,
    arrow: Entity,
    step: Step,
    /// Temps passé dans cette étape (s).
    t: f32,
    /// Le plus près (m) que le joueur, sac en main, a été de la victime.
    near: f32,
    /// Un agent en ronde a attrapé le voleur (`beat`).
    nabbed: bool,
}

/// La scène en cours, et l'attente avant la prochaine.
#[derive(Resource)]
pub(crate) struct Snatch {
    scene: Option<Scene>,
    pub(crate) next: f32,
}

impl Default for Snatch {
    fn default() -> Self {
        Self {
            scene: None,
            next: EVERY.0,
        }
    }
}

impl Snatch {
    /// Étape en cours et temps écoulé, pour le journal des scénarios.
    pub(crate) fn status(&self) -> String {
        self.scene.as_ref().map_or_else(
            || format!("prochaine dans {:.0} s", self.next),
            |s| format!("{:?} {:.1} s", s.step, s.t),
        )
    }

    pub(super) fn running(&self) -> bool {
        self.scene.is_some()
    }

    /// Joue-t-il dans la scène en cours ?
    pub(super) fn casts(&self, who: Entity) -> bool {
        self.scene
            .as_ref()
            .is_some_and(|s| s.victim == who || s.thief == who)
    }

    /// Le voleur en fuite.
    pub(crate) fn thief(&self) -> Option<Entity> {
        self.scene
            .as_ref()
            .filter(|s| s.step == Step::Chase)
            .map(|s| s.thief)
    }

    /// La police tient le voleur : la scène se termine sans le joueur.
    pub(super) fn nab(&mut self) {
        if let Some(scene) = &mut self.scene {
            scene.nabbed = true;
        }
    }

    /// Là où il faut aller maintenant : le sac à terre, ou la victime (`None` : pas encore).
    pub(crate) fn errand(&self) -> Option<(Option<Vec2>, Entity)> {
        let s = self.scene.as_ref()?;
        match s.step {
            Step::Dropped(at) => Some((Some(at), s.victim)),
            Step::Held => Some((None, s.victim)),
            _ => None,
        }
    }
}

#[derive(Resource)]
struct SnatchAssets {
    bag: Handle<Mesh>,
    arrow: Handle<Mesh>,
    leather: Handle<StandardMaterial>,
    glow: Handle<StandardMaterial>,
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Snatch>()
        .add_systems(OnEnter(AppState::Playing), build)
        .add_systems(OnEnter(AppState::MainMenu), reset)
        .add_systems(
            Update,
            hands_on
                .in_set(GameSet::Input)
                .after(InteractSet)
                .before(crate::player::BoardSet)
                .run_if(in_state(AppState::Playing).and_then(in_state(PlayerMode::OnFoot))),
        )
        .add_systems(
            Update,
            (start, run_scene, show)
                .chain()
                .before(move_peds)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

fn reset(mut commands: Commands, mut snatch: ResMut<Snatch>, mut marks: ResMut<StreetMarks>) {
    if let Some(scene) = snatch.scene.take() {
        commands.entity(scene.bag).try_despawn();
        commands.entity(scene.arrow).try_despawn();
    }
    *snatch = Snatch::default();
    marks.0.clear();
}

/// Sac à main : une besace arrondie et sa bandoulière. Flèche : un cône pointé vers le bas.
fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    built: Option<Res<SnatchAssets>>,
) {
    if built.is_some() {
        return;
    }
    let mut bag = pigeons::Shape::default();
    let (tan, dark) = (Color::srgb(0.47, 0.20, 0.10), Color::srgb(0.16, 0.08, 0.05));
    bag.blob(
        Vec3::new(0.0, 0.11, 0.0),
        Vec3::new(0.15, 0.11, 0.055),
        0.0,
        |d| if d.y > 0.35 { dark } else { tan },
    );
    bag.blob(
        Vec3::new(0.0, 0.10, -0.052),
        Vec3::new(0.018, 0.018, 0.008),
        0.0,
        |_| Color::srgb(0.85, 0.68, 0.30),
    );
    for i in 0..=12 {
        let a = std::f32::consts::PI * i as f32 / 12.0;
        bag.blob(
            Vec3::new(a.cos() * 0.10, 0.18 + a.sin() * 0.15, 0.0),
            Vec3::new(0.022, 0.022, 0.007),
            0.0,
            |_| dark,
        );
    }
    commands.insert_resource(SnatchAssets {
        bag: meshes.add(bag.mesh()),
        arrow: meshes.add(Cone::new(0.13, 0.26)),
        leather: materials.add(StandardMaterial {
            perceptual_roughness: 0.6,
            ..default()
        }),
        glow: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.78, 0.12),
            unlit: true,
            ..default()
        }),
    });
}

/// De temps en temps, quand le joueur se promène sans rien faire de spécial.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn start(
    mut commands: Commands,
    time: Res<Time>,
    mode: Res<bevy::prelude::State<PlayerMode>>,
    (wanted, info, cutscene, alerts): (Res<Wanted>, Res<PhoneInfo>, Res<Cutscene>, Res<Alerts>),
    (walks, assets): (Option<Res<WalkMap>>, Option<Res<SnatchAssets>>),
    town: InTown,
    cam: Query<&Transform, crate::core::MainCamera>,
    mut peds: Query<(Entity, &Transform, &mut Ped), (Without<OnBeat>, Without<scuffle::OnStage>)>,
    mut snatch: ResMut<Snatch>,
) {
    if snatch.scene.is_some() {
        return;
    }
    snatch.next -= time.delta_secs();
    let (Some(walks), Some(assets), Some(me)) = (walks, assets, town.pos()) else {
        return;
    };
    if snatch.next > 0.0 {
        return;
    }
    snatch.next = RETRY;
    let quiet = *mode.get() == PlayerMode::OnFoot
        && wanted.stars == 0
        && !town.indoors()
        && !cutscene.playing()
        && !info.mission_busy
        && !info.job_running
        && alerts.around(me, 30.0).is_none();
    if !quiet {
        return;
    }
    let view = crate::traffic::camera_view(&cam, me, false);
    let people: Vec<Walker<Entity>> = peds
        .iter()
        .filter(|(_, tf, p)| {
            p.state == State::Walk
                && !p.calling
                && tf.translation.xz().distance(me) < VICTIM_DIST.1 + THIEF_DIST.1
        })
        .map(|(who, tf, p)| (who, tf.translation.xz(), p.habit == Act::Free))
        .filter(|&(_, at, _)| !walks.on_road(at))
        .map(|(who, at, free)| Walker {
            who,
            at,
            free,
            seen: view.sees_ped(walks.walls(), at),
        })
        .collect();
    let Some((victim, thief)) = cast(me, &people, |a, b| walks.clear(a, b)) else {
        return;
    };
    let Ok([(_, v, _), (_, t, mut runner)]) = peds.get_many_mut([victim, thief]) else {
        return;
    };
    let (v, t) = (v.translation.xz(), t.translation.xz());
    // Il court : la fuite, dont le trajet mène à sa victime.
    let behind = t + (t - v).normalize_or(Vec2::X) * 10.0;
    runner.state = State::Flee {
        from: Danger::at(behind),
        left: APPROACH_SECS,
    };
    let mut prop = |name: &'static str, mesh: &Handle<Mesh>, material: &Handle<_>| {
        commands
            .spawn((
                Name::new(name),
                Mesh3d(mesh.clone()),
                MeshMaterial3d::<StandardMaterial>(material.clone()),
                Transform::default(),
                Visibility::Hidden,
            ))
            .id()
    };
    snatch.scene = Some(Scene {
        victim,
        thief,
        bag: prop("Sac volé", &assets.bag, &assets.leather),
        arrow: prop("Flèche", &assets.arrow, &assets.glow),
        step: Step::Approach,
        t: 0.0,
        near: f32::INFINITY,
        nabbed: false,
    });
    info!("ARRACHÉ : un voleur à {:.0} m du joueur", t.distance(me));
}

/// Fait avancer la scène.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run_scene(
    mut commands: Commands,
    time: Res<Time>,
    walks: Option<Res<WalkMap>>,
    town: InTown,
    cinematic: Res<crate::combat::LifeCinematic>,
    mut peds: Query<(&Transform, &mut Ped)>,
    mut snatch: ResMut<Snatch>,
    mut money: ResMut<Money>,
    mut rng: ResMut<GameRng>,
    mut notices: MessageWriter<Notice>,
) {
    let dt = time.delta_secs();
    let (Some(walks), Some(me)) = (walks, town.pos()) else {
        return;
    };
    let Some(scene) = snatch.scene.as_mut() else {
        return;
    };
    scene.t += dt;
    if scene.nabbed {
        notices.write(Notice("LA POLICE A ARRÊTÉ LE VOLEUR".into()));
        info!("ARRACHÉ : voleur arrêté par la police");
    }
    // Mort ou arrêté : le sac est rendu sans lui.
    if scene.nabbed || cinematic.0.outcome().is_some() {
        close(&mut commands, &mut snatch, &mut peds, &mut rng);
        return;
    }
    let at = |e: Entity, peds: &Query<(&Transform, &mut Ped)>| {
        peds.get(e)
            .ok()
            .map(|(tf, p)| (tf.translation.xz(), p.alive()))
    };
    let victim = at(scene.victim, &peds);
    let thief = at(scene.thief, &peds);
    let mut over = false;
    match scene.step {
        Step::Approach => match (victim, thief) {
            (Some((v, true)), Some((t, true))) if scene.t < APPROACH_SECS => {
                let Ok((_, mut runner)) = peds.get_mut(scene.thief) else {
                    return;
                };
                if !matches!(runner.state, State::Flee { .. }) {
                    over = true; // mis en joue ou bousculé avant d'agir
                } else if t.distance(v) > SNATCH_RANGE {
                    (runner.at, runner.side, runner.lane) = (t, 0.0, 0.0);
                    (runner.path, runner.idx) = (vec![t, v], 1);
                } else {
                    let away = Danger::at(v);
                    if let Some((seg, path)) = walks.join(t, away) {
                        (runner.at, runner.side) = (t, 0.0);
                        (runner.seg, runner.path, runner.idx) = (seg, path, 1);
                    }
                    runner.flee(t, away, CHASE_SECS);
                    if let Ok((_, mut robbed)) = peds.get_mut(scene.victim) {
                        robbed.state = shouting(t);
                    }
                    (scene.step, scene.t) = (Step::Chase, 0.0);
                    notices.write(Notice("AU VOLEUR ! MON SAC !".into()));
                    info!("ARRACHÉ : le sac est volé");
                }
            }
            _ => over = true,
        },
        Step::Chase => match thief {
            Some((t, true)) => {
                let Ok((_, mut runner)) = peds.get_mut(scene.thief) else {
                    return;
                };
                if matches!(runner.state, State::Surrender { .. }) {
                    (scene.step, scene.t) = (Step::Dropped(t), 0.0);
                    notices.write(Notice("IL A LÂCHÉ LE SAC".into()));
                } else if t.distance(me) > LOST_DIST || scene.t > CHASE_SECS {
                    notices.write(Notice("LE VOLEUR S'EST ENFUI".into()));
                    over = true;
                } else if runner.calm() || matches!(runner.state, State::Flee { .. }) {
                    // Il fuit le joueur s'il est près, sinon l'endroit du vol.
                    let from = if t.distance(me) < 25.0 {
                        Danger::at(me)
                    } else {
                        victim.map_or(Danger::at(me), |(v, _)| Danger::at(v))
                    };
                    runner.state = State::Flee {
                        from,
                        left: CHASE_SECS,
                    };
                }
            }
            // Plaqué, assommé ou tué : le sac tombe à ses pieds.
            Some((t, false)) => (scene.step, scene.t) = (Step::Dropped(t), 0.0),
            None => over = true,
        },
        Step::Dropped(bag) => {
            if bag.distance(me) < PICK_RANGE && !town.indoors() {
                (scene.step, scene.t) = (Step::Held, 0.0);
                notices.write(Notice("SAC RÉCUPÉRÉ : RENDS-LE, OU GARDE-LE".into()));
            } else if bag.distance(me) > LOST_DIST || scene.t > KEEP_SECS {
                over = true;
            }
        }
        Step::Held => {
            // Une longue poursuite l'a peut-être mené loin d'elle : garder le sac, c'est s'en
            // éloigner encore.
            let gone = victim.is_none_or(|(v, alive)| {
                let d = v.distance(me);
                scene.near = scene.near.min(d);
                !alive || d > scene.near + KEEP_DIST
            });
            if gone || scene.t > KEEP_SECS {
                let loot = amount(rng.0.next_f32(), CONTENTS);
                money.0 += loot;
                notices.write(Notice(format!("TU GARDES LE SAC : +{loot} €")));
                info!("ARRACHÉ : sac gardé, {loot} €");
                over = true;
            }
        }
    }
    // La victime reste là et suit le voleur, puis le sac, des yeux.
    if !over
        && scene.step != Step::Approach
        && let Ok((_, mut robbed)) = peds.get_mut(scene.victim)
        && robbed.calm()
    {
        let look = match scene.step {
            Step::Held => me,
            _ => thief.map_or(me, |(t, _)| t),
        };
        robbed.state = shouting(look);
    }
    if over {
        close(&mut commands, &mut snatch, &mut peds, &mut rng);
    }
}

/// Elle appelle à l'aide, tournée vers `face`.
fn shouting(face: Vec2) -> State {
    State::Idle {
        left: 3.0,
        act: Act::Talk,
        face: Some(face),
    }
}

fn close(
    commands: &mut Commands,
    snatch: &mut Snatch,
    peds: &mut Query<(&Transform, &mut Ped)>,
    rng: &mut GameRng,
) {
    let Some(scene) = snatch.scene.take() else {
        return;
    };
    commands.entity(scene.bag).try_despawn();
    commands.entity(scene.arrow).try_despawn();
    // Un voleur qui n'a rien pris, ou qui s'est échappé, redevient un passant.
    if let Ok((_, mut thief)) = peds.get_mut(scene.thief)
        && let State::Flee { from, .. } = thief.state
    {
        thief.state = State::Flee { from, left: 4.0 };
    }
    snatch.next = range(rng, EVERY);
}

/// Le sac suit celui qui le porte, la flèche montre qui rattraper puis à qui le rendre, et la
/// minimap le montre aussi.
pub(super) fn show(
    time: Res<Time>,
    kerb: Option<Res<Kerb>>,
    snatch: Res<Snatch>,
    people: Query<&Transform, With<Ped>>,
    player: Query<&Transform, super::OnFoot>,
    mut props: Query<(&mut Transform, &mut Visibility), (Without<Ped>, Without<Player>)>,
    mut marks: ResMut<StreetMarks>,
) {
    if !marks.0.is_empty() {
        marks.0.clear();
    }
    let Some(scene) = &snatch.scene else { return };
    // Porté à la main droite, le long de la cuisse.
    let carried = |tf: &Transform, hand: f32| {
        Transform::from_translation(tf.translation + tf.rotation * Vec3::new(0.30, hand, -0.05))
            .with_rotation(tf.rotation * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))
    };
    let feet = |p: Vec2| Vec3::new(p.x, kerb.as_ref().map_or(0.0, |k| k.height(p.into())), p.y);
    let who = |e: Entity| people.get(e).ok();
    let (bag, target) = match scene.step {
        Step::Approach => (who(scene.victim).map(|tf| carried(tf, 0.52)), None),
        Step::Chase => {
            let thief = who(scene.thief);
            (
                thief.map(|tf| carried(tf, 0.62)),
                thief.map(|tf| tf.translation),
            )
        }
        Step::Dropped(at) => (
            Some(
                Transform::from_translation(feet(at) + Vec3::Y * 0.055)
                    .with_rotation(Quat::from_rotation_x(-1.45)),
            ),
            Some(feet(at) - Vec3::Y * 1.3),
        ),
        Step::Held => (
            // Le `Transform` du joueur est au milieu de son corps.
            player
                .single()
                .ok()
                .map(|tf| carried(tf, 0.58 - crate::player::HEIGHT / 2.0)),
            who(scene.victim).map(|tf| tf.translation),
        ),
    };
    if let Some(target) = target {
        marks.0.push(target.xz().into());
    }
    let turn = Quat::from_rotation_y(time.elapsed_secs() * ARROW_SPIN * std::f32::consts::TAU)
        * Quat::from_rotation_x(std::f32::consts::PI);
    let bob = 0.05 * (time.elapsed_secs() * 4.0).sin();
    let arrow = target.map(|t| {
        Transform::from_translation(t + Vec3::Y * (ARROW_HEIGHT + bob)).with_rotation(turn)
    });
    for (prop, place) in [(scene.bag, bag), (scene.arrow, arrow)] {
        let Ok((mut tf, mut shown)) = props.get_mut(prop) else {
            continue;
        };
        shown.set_if_neq(if place.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if let Some(place) = place {
            *tf = place;
        }
    }
}

/// E : plaquer le voleur, puis rendre le sac.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn hands_on(
    mut keys: ResMut<ButtonInput<Action>>,
    hands: crate::player::Occupied,
    riding: Res<crate::player::bike::Riding>,
    player: Single<&Transform, (With<Player>, Without<Ped>)>,
    mut peds: Query<(&Transform, &mut Ped)>,
    mut snatch: ResMut<Snatch>,
    mut commands: Commands,
    mut gesture: ResMut<crate::player::Gesture>,
    mut money: ResMut<Money>,
    mut rng: ResMut<GameRng>,
    (mut offers, mut prompt): (ResMut<Offers>, ResMut<Prompt>),
    (mut notices, mut filmed): (MessageWriter<Notice>, MessageWriter<Filmed>),
) {
    let Some(scene) = snatch.scene.as_mut() else {
        return;
    };
    if hands.busy() || riding.0.is_some() {
        return;
    }
    let me = player.translation.xz();
    let (who, reach, label, line) = match scene.step {
        Step::Chase => (
            scene.thief,
            TACKLE_RANGE,
            "Plaquer le voleur",
            "E : plaquer le voleur",
        ),
        Step::Held => (
            scene.victim,
            GIVE_RANGE,
            "Rendre le sac",
            "E : rendre le sac",
        ),
        _ => return,
    };
    let Ok((tf, mut ped)) = peds.get_mut(who) else {
        return;
    };
    let at = tf.translation.xz();
    if !ped.alive()
        || at.distance(me) > reach
        || !super::same_floor(tf.translation, player.translation)
    {
        return;
    }
    offers.offer(Action::Interact, PRIORITY_PLACE, label);
    prompt.invite(line);
    if !keys.just_pressed(Action::Interact) {
        return;
    }
    keys.clear_just_pressed(Action::Interact);
    let dir = (at - me).normalize_or(Vec2::NEG_Y);
    if scene.step == Step::Chase {
        let facing = Vec2::new(-ped.yaw.sin(), -ped.yaw.cos());
        ped.face_down = facing.dot(dir) > 0.0;
        ped.state = State::Flying {
            vel: dir * TACKLE_PUSH,
            up: TACKLE_UP,
            t: 0.0,
        };
        gesture.lunge(dir);
        notices.write(Notice("VOLEUR PLAQUÉ".into()));
        filmed.write(Filmed {
            story: Story::Hero,
            at,
            watchers: 3,
        });
        info!("ARRACHÉ : voleur plaqué");
        return;
    }
    let thanks = amount(rng.0.next_f32(), REWARD);
    money.0 += thanks;
    ped.state = State::Idle {
        left: 4.0,
        act: Act::Talk,
        face: Some(me),
    };
    gesture.start(Act::Grab, 0.8, dir);
    notices.write(Notice(format!("MERCI ! +{thanks} €")));
    info!("ARRACHÉ : sac rendu, {thanks} €");
    close(&mut commands, &mut snatch, &mut peds, &mut rng);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thief_is_the_closest_passer_by_and_the_victim_is_near_the_player() {
        let people = [(1, 20.0), (2, 26.0), (3, 200.0), (4, 204.0)].map(|(who, x)| Walker {
            who,
            at: Vec2::new(x, 0.0),
            seen: true,
            free: true,
        });
        assert_eq!(cast(Vec2::ZERO, &people, |_, _| true), Some((1, 2)));
        assert_eq!(cast(Vec2::ZERO, &people, |_, _| false), None, "des murs");
        assert_eq!(
            cast(Vec2::ZERO, &people[2..], |_, _| true),
            None,
            "trop loin"
        );
        assert_eq!(cast(Vec2::ZERO, &people[..1], |_, _| true), None, "seul");
    }

    #[test]
    fn the_victim_must_be_seen_and_the_thief_must_have_free_hands() {
        let walker = |who, x, seen, free| Walker {
            who,
            at: Vec2::new(x, 0.0),
            seen,
            free,
        };
        // 1 téléphone sous nos yeux, 2 arrive de hors-champ.
        let people = [walker(1, 15.0, true, false), walker(2, 24.0, false, true)];
        assert_eq!(cast(Vec2::ZERO, &people, |_, _| true), Some((1, 2)));
        let blind = people.map(|p| Walker { seen: false, ..p });
        assert_eq!(cast(Vec2::ZERO, &blind, |_, _| true), None);
        let busy = people.map(|p| Walker { free: false, ..p });
        assert_eq!(cast(Vec2::ZERO, &busy, |_, _| true), None);
    }

    #[test]
    fn keeping_the_bag_pays_more_than_giving_it_back() {
        for i in 0..=10 {
            let roll = i as f32 / 10.0;
            let (thanks, loot) = (amount(roll, REWARD), amount(roll, CONTENTS));
            assert!(thanks < loot && thanks % 5 == 0 && loot % 5 == 0);
        }
        assert_eq!(amount(0.0, REWARD), 40);
        assert_eq!(amount(9.0, REWARD), 110);
    }

    /// Une boucle entière à la course : un sprint rattrape toujours le voleur.
    #[test]
    fn a_sprinting_player_catches_the_thief_before_he_is_lost() {
        let gain = 6.4 - FLEE_SPEED * 1.1;
        assert!(VICTIM_DIST.1 / gain < CHASE_SECS * 0.6);
    }
}
