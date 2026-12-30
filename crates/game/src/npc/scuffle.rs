//! Bagarre de rue (scène, P90) : deux passants s'insultent, puis en viennent aux mains. Les autres
//! s'arrêtent et filment. Le joueur peut les séparer (E) : c'est bien vu, mais l'un des deux peut
//! s'en prendre à lui. Un agent en ronde les sépare aussi. Sinon, l'un finit par terre et l'autre
//! s'en va.
//!
//! Les acteurs portent `OnStage` : les autres scènes les laissent tranquilles, et ils ne
//! disparaissent pas au coin de la rue. Le déroulé (`Bout`) est une fonction pure, testée en bas.

use super::*;
use crate::core::WantedLevel as Wanted;
use crate::hud::feed::{Filmed, Story};
use crate::mission::PhoneInfo;
use crate::player::Cutscene;
use crate::session::estate::Gear;
use chat::{Brawler, Speech, pick};

// --- Réglages -------------------------------------------------------------------------------

/// Temps entre deux bagarres (s), et entre deux essais quand personne ne convient.
const EVERY: (f32, f32) = (150.0, 320.0);
const RETRY: f32 = 4.0;
/// Distance au joueur (m), et entre les deux passants au départ (m).
const DIST: (f32, f32) = (9.0, 30.0);
const APART: (f32, f32) = (1.5, 14.0);
/// Distance entre eux quand ils se battent (m), et temps au plus pour en arriver là (s).
const REACH: f32 = 0.95;
const APPROACH_SECS: f32 = 9.0;
/// Ils s'insultent, puis se battent (s).
const WORDS_SECS: f32 = 3.2;
const BOUT_SECS: f32 = 15.0;
/// Un coup part toutes les tant de secondes ; il porte à la fin de l'élan (s).
const BLOW_EVERY: f32 = 0.85;
const BLOW_SECS: f32 = 0.30;
/// Séparer : portée (m), effet sur la conduite, et chances que l'un d'eux s'en prenne au joueur.
const PART_REACH: f32 = 2.0;
const PEACEMAKER: i32 = 8;
const TURNS_ON_HIM: f32 = 0.3;
/// Répliques : la réponse à l'insulte, puis ce qu'ils disent une fois séparés, l'un après l'autre (s).
const RETORT_AFTER: f32 = 1.5;
const CALM_AFTER: f32 = 0.4;
const CALM_GAP: f32 = 0.9;
/// Les curieux arrivent après ce temps (s).
const FILMED_AFTER: f32 = 1.5;
/// Pas de bagarre à moins de tant de mètres d'un danger.
const QUIET_DIST: f32 = 30.0;
/// Trop loin (m), la scène se termine sans témoin.
const LOST: f32 = 85.0;

const INSULTS: &[&str] = &[
    "Tu m'as bousculé !",
    "C'est ma place, ça !",
    "Regarde où tu marches !",
    "T'as rayé mon vélo !",
];
const RETORTS: &[&str] = &[
    "Et alors ?",
    "Redis-le pour voir !",
    "T'avais qu'à te pousser !",
];
const CALMED: &[&str] = &[
    "C'est bon, c'est bon !",
    "Il a commencé !",
    "Ça va, je m'en vais.",
];
const TURNED: &[&str] = &["De quoi tu te mêles ?", "Toi, tu dégages !"];

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Où en est la scène.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    /// L'un marche sur l'autre.
    Approach,
    Words,
    Fight,
}

/// Ce que chacun fait à cet instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    Guard,
    Strike,
    /// Il vient de prendre un coup.
    Reel,
}

/// Le combat : `t` secondes depuis le début. Ils frappent à tour de rôle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Bout {
    t: f32,
}

impl Bout {
    /// À qui le tour (0 ou 1), et depuis combien de temps (s).
    fn turn(self) -> (usize, f32) {
        let n = (self.t / BLOW_EVERY).floor();
        (n as usize % 2, self.t - n * BLOW_EVERY)
    }

    fn moves(self) -> [Move; 2] {
        let (who, since) = self.turn();
        let mut both = [Move::Guard; 2];
        if since < BLOW_SECS {
            both[who] = Move::Strike;
        } else if since < BLOW_SECS * 2.0 {
            both[1 - who] = Move::Reel;
        }
        both
    }

    /// Avance ; renvoie celui (0 ou 1) qui prend un coup à cet instant.
    fn step(&mut self, dt: f32) -> Option<usize> {
        let (who, before) = self.turn();
        self.t += dt;
        let (same, after) = self.turn();
        let lands = before < BLOW_SECS && (after >= BLOW_SECS || same != who);
        lands.then_some(1 - who)
    }

    fn over(self) -> bool {
        self.t >= BOUT_SECS
    }
}

/// Deux passants proches l'un de l'autre et bien en vue du joueur : le couple le plus serré.
fn cast<T: Copy + PartialEq>(
    me: Vec2,
    people: &[(T, Vec2)],
    clear: impl Fn(Vec2, Vec2) -> bool,
) -> Option<[T; 2]> {
    let within = |d: f32, (lo, hi): (f32, f32)| (lo..=hi).contains(&d);
    let mut pairs: Vec<(f32, [T; 2])> = Vec::new();
    for (i, (a, at)) in people.iter().enumerate() {
        if !within(at.distance(me), DIST) || !clear(me, *at) {
            continue;
        }
        for (b, bt) in &people[i + 1..] {
            let d = at.distance(*bt);
            if within(d, APART) && clear(*at, *bt) {
                pairs.push((d, [*a, *b]));
            }
        }
    }
    pairs
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|p| p.1)
}

// --- Dans le jeu ----------------------------------------------------------------------------

/// Joue dans une scène.
#[derive(Component)]
pub(super) struct OnStage;

struct Scene {
    who: [Entity; 2],
    step: Step,
    t: f32,
    bout: Bout,
    /// Coups portés : la main change de temps en temps.
    blows: u32,
    filmed: bool,
}

/// La bagarre en cours, et l'attente avant la prochaine.
#[derive(Resource)]
pub(crate) struct Scuffle {
    scene: Option<Scene>,
    pub(crate) next: f32,
    /// Quelqu'un leur a dit d'arrêter ; `angry` : celui (0 ou 1) qui s'en prend au joueur.
    stopped: bool,
    angry: Option<usize>,
}

impl Default for Scuffle {
    fn default() -> Self {
        Self {
            scene: None,
            next: EVERY.0,
            stopped: false,
            angry: None,
        }
    }
}

impl Scuffle {
    /// Pour le journal des scénarios.
    pub(crate) fn status(&self) -> String {
        self.scene.as_ref().map_or_else(
            || format!("prochaine dans {:.0} s", self.next),
            |s| format!("{:?} {:.1} s", s.step, s.t),
        )
    }

    pub(crate) fn running(&self) -> bool {
        self.scene.is_some()
    }

    /// Les acteurs de la scène en cours.
    pub(crate) fn cast(&self) -> Option<[Entity; 2]> {
        self.scene.as_ref().map(|s| s.who)
    }

    /// Les deux qui se battent, une fois les coups échangés.
    pub(crate) fn fighters(&self) -> Option<[Entity; 2]> {
        self.scene
            .as_ref()
            .filter(|s| s.step == Step::Fight)
            .map(|s| s.who)
    }

    /// Pour les scénarios : une fois séparés, le premier s'en prendra au joueur.
    pub(crate) fn provoke(&mut self) {
        self.angry = Some(0);
    }

    /// La police les sépare.
    pub(super) fn stop(&mut self) {
        self.stopped = self.scene.is_some();
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Scuffle>()
        .add_systems(OnEnter(AppState::MainMenu), |mut s: ResMut<Scuffle>| {
            *s = Scuffle::default();
        })
        .add_systems(
            Update,
            separate
                .in_set(GameSet::Input)
                .after(InteractSet)
                .before(crate::player::BoardSet)
                .run_if(in_state(AppState::Playing).and_then(in_state(PlayerMode::OnFoot))),
        )
        .add_systems(
            Update,
            (start, run)
                .chain()
                .after(fear_the_gun)
                .before(move_peds)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

/// De temps en temps, quand le joueur se promène.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn start(
    mut commands: Commands,
    time: Res<Time>,
    mode: Res<bevy::prelude::State<PlayerMode>>,
    (wanted, info, cutscene, alerts): (Res<Wanted>, Res<PhoneInfo>, Res<Cutscene>, Res<Alerts>),
    walks: Option<Res<WalkMap>>,
    town: InTown,
    cam: Query<&Transform, crate::core::MainCamera>,
    peds: Query<
        (Entity, &Transform, &Ped),
        (
            Without<OnBeat>,
            Without<Settled>,
            Without<Brawler>,
            Without<witness::Caller>,
        ),
    >,
    snatch: Res<snatch::Snatch>,
    mut scuffle: ResMut<Scuffle>,
) {
    if scuffle.scene.is_some() {
        return;
    }
    scuffle.next -= time.delta_secs();
    let (Some(walks), Some(me)) = (walks, town.pos()) else {
        return;
    };
    if scuffle.next > 0.0 {
        return;
    }
    scuffle.next = RETRY;
    let quiet = *mode.get() == PlayerMode::OnFoot
        && wanted.stars == 0
        && !town.indoors()
        && !cutscene.playing()
        && !info.mission_busy
        && !info.job_running
        && !snatch.running()
        && alerts.around(me, QUIET_DIST).is_none();
    if !quiet {
        return;
    }
    let view = crate::traffic::camera_view(&cam, me, false);
    let people: Vec<(Entity, Vec2)> = peds
        .iter()
        .filter(|(_, _, p)| p.state == State::Walk && p.habit == Act::Free)
        .map(|(e, tf, _)| (e, tf.translation.xz()))
        .filter(|(_, at)| !walks.on_road(*at) && view.sees_ped(walks.walls(), *at))
        .collect();
    let Some(who) = cast(me, &people, |a, b| walks.clear(a, b)) else {
        return;
    };
    for e in who {
        commands.entity(e).insert(OnStage);
    }
    (scuffle.stopped, scuffle.angry) = (false, None);
    scuffle.scene = Some(Scene {
        who,
        step: Step::Approach,
        t: 0.0,
        bout: Bout::default(),
        blows: 0,
        filmed: false,
    });
    info!("BAGARRE : deux passants se cherchent");
}

/// Fait avancer la scène.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run(
    mut commands: Commands,
    time: Res<Time>,
    walks: Option<Res<WalkMap>>,
    town: InTown,
    mut peds: Query<(&Transform, &mut Ped, &PedVisual)>,
    (mut models, mut healths): (Query<&mut Humanoid>, Query<&mut Health, With<Ped>>),
    mut scuffle: ResMut<Scuffle>,
    (mut speech, mut rng, mut alerts): (ResMut<Speech>, ResMut<GameRng>, ResMut<Alerts>),
    mut films: MessageWriter<Filmed>,
) {
    let dt = time.delta_secs();
    let (Some(walks), Some(me)) = (walks, town.pos()) else {
        return;
    };
    let (stopped, angry) = (scuffle.stopped, scuffle.angry);
    let Some(scene) = scuffle.scene.as_mut() else {
        return;
    };
    scene.t += dt;
    let who = scene.who;
    // Toujours là, debout, et ni en fuite ni les mains en l'air ?
    let at = |e: Entity, peds: &Query<(&Transform, &mut Ped, &PedVisual)>| {
        let (tf, ped, _) = peds.get(e).ok()?;
        let running = scene.step == Step::Approach && matches!(ped.state, State::Flee { .. });
        (ped.calm() || running).then(|| tf.translation.xz())
    };
    let places = (at(who[0], &peds), at(who[1], &peds));
    let (Some(a), Some(b)) = places else {
        // L'autre est parti ou tombé : celui qui marchait sur lui reprend son chemin.
        if let (Step::Approach, Some(a)) = (scene.step, places.0) {
            leave(&mut peds, &walks, who[0], a, a);
        }
        end(&mut commands, &mut scuffle, &mut rng);
        info!("BAGARRE : interrompue");
        return;
    };
    let middle = (a + b) / 2.0;
    if stopped || middle.distance(me) > LOST {
        let first = rng.0.below(CALMED.len());
        for (k, (e, pos, other)) in [(who[0], a, b), (who[1], b, a)].into_iter().enumerate() {
            leave(&mut peds, &walks, e, pos, other);
            let mut line = CALMED[(first + k) % CALMED.len()];
            if stopped && angry == Some(k) {
                line = pick(TURNED, rng.0.next_f32());
                if let Ok(mut health) = healths.get_mut(e) {
                    *health = Health::full(chat::STAMINA);
                }
                commands.entity(e).insert(Brawler::angry());
                info!("BAGARRE : l'un des deux s'en prend au joueur");
            }
            speech.say(e, line, CALM_AFTER + CALM_GAP * k as f32);
        }
        end(&mut commands, &mut scuffle, &mut rng);
        info!("BAGARRE : séparée");
        return;
    }
    let mut hold = |e: Entity, act: Act, face: Vec2| {
        if let Ok((_, mut ped, _)) = peds.get_mut(e) {
            ped.state = State::Idle {
                left: 0.5,
                act,
                face: Some(face),
            };
        }
    };
    match scene.step {
        Step::Approach => {
            hold(who[1], Act::Free, a);
            if a.distance(b) <= REACH {
                (scene.step, scene.t) = (Step::Words, 0.0);
                speech.say(who[0], pick(INSULTS, rng.0.next_f32()), 0.0);
                speech.say(who[1], pick(RETORTS, rng.0.next_f32()), RETORT_AFTER);
                hold(who[0], Act::Talk, b);
            } else if scene.t > APPROACH_SECS {
                leave(&mut peds, &walks, who[0], a, b);
                end(&mut commands, &mut scuffle, &mut rng);
            } else if let Ok((_, mut ped, _)) = peds.get_mut(who[0]) {
                // La « fuite », dont le trajet mène à l'autre.
                ped.state = State::Flee {
                    from: Danger::at(a + (a - b).normalize_or(Vec2::X) * 10.0),
                    left: 1.0,
                };
                (ped.at, ped.side, ped.lane) = (a, 0.0, 0.0);
                (ped.path, ped.idx) = (vec![a, b], 1);
            }
        }
        Step::Words => {
            hold(who[0], Act::Talk, b);
            hold(who[1], Act::Talk, a);
            if scene.t > WORDS_SECS {
                (scene.step, scene.t) = (Step::Fight, 0.0);
                info!("BAGARRE : premiers coups");
            }
        }
        Step::Fight => {
            if let Some(hit) = scene.bout.step(dt) {
                scene.blows += 1;
                let dir = if hit == 0 { a - b } else { b - a };
                if let Ok((_, _, visual)) = peds.get(who[hit])
                    && let Ok(mut model) = models.get_mut(visual.model)
                {
                    model.hit(dir);
                }
            }
            let right = scene.blows / 2 % 2 == 0;
            let moves = scene.bout.moves();
            let mut hold = |e: Entity, m: Move, face: Vec2| {
                if let Ok((_, mut ped, _)) = peds.get_mut(e) {
                    ped.state = State::Idle {
                        left: 0.5,
                        act: match m {
                            Move::Strike if right => Act::PunchRight,
                            Move::Strike => Act::PunchLeft,
                            Move::Guard => Act::Grab,
                            Move::Reel => Act::Free,
                        },
                        face: Some(face),
                    };
                }
            };
            hold(who[0], moves[0], b);
            hold(who[1], moves[1], a);
            if !scene.filmed && scene.t > FILMED_AFTER {
                scene.filmed = true;
                // Un rayon minuscule : personne ne fuit, les curieux s'arrêtent pour regarder.
                alerts.raise(middle, 0.1, BOUT_SECS, Vec2::ZERO);
                films.write(Filmed {
                    story: Story::Scuffle,
                    at: middle,
                    watchers: 2,
                });
            }
            if scene.bout.over() {
                let loser = usize::from(rng.0.chance(0.5));
                let (down, winner) = (who[loser], who[1 - loser]);
                let (pos, other) = if loser == 0 { (b, a) } else { (a, b) };
                if let Ok((_, mut ped, _)) = peds.get_mut(down) {
                    ped.face_down = false;
                    ped.state = State::Down { left: KNOCKED_SECS };
                }
                leave(&mut peds, &walks, winner, pos, other);
                end(&mut commands, &mut scuffle, &mut rng);
                info!("BAGARRE : l'un des deux est à terre");
            }
        }
    }
}

/// Il s'en va, dos à l'autre.
fn leave(
    peds: &mut Query<(&Transform, &mut Ped, &PedVisual)>,
    walks: &WalkMap,
    who: Entity,
    pos: Vec2,
    other: Vec2,
) {
    let Ok((_, mut ped, _)) = peds.get_mut(who) else {
        return;
    };
    let from = Danger::at(other);
    if let Some((seg, path)) = walks.join(pos, from) {
        (ped.at, ped.side) = (pos, 0.0);
        (ped.seg, ped.path, ped.idx) = (seg, path, 1);
    }
    ped.state = State::Walk;
}

fn end(commands: &mut Commands, scuffle: &mut Scuffle, rng: &mut GameRng) {
    if let Some(scene) = scuffle.scene.take() {
        for e in scene.who {
            commands.entity(e).try_remove::<OnStage>();
        }
    }
    (scuffle.stopped, scuffle.angry) = (false, None);
    scuffle.next = range(rng, EVERY);
}

/// E entre les deux : il les sépare.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn separate(
    mut keys: ResMut<ButtonInput<Action>>,
    hands: crate::player::Occupied,
    riding: Res<crate::player::bike::Riding>,
    player: Single<&Transform, (With<Player>, Without<Ped>)>,
    peds: Query<&Transform, With<Ped>>,
    mut scuffle: ResMut<Scuffle>,
    (mut gear, mut rng): (ResMut<Gear>, ResMut<GameRng>),
    mut gesture: ResMut<crate::player::Gesture>,
    (mut offers, mut prompt): (ResMut<Offers>, ResMut<Prompt>),
    mut notices: MessageWriter<Notice>,
) {
    let Some(who) = scuffle.fighters() else {
        return;
    };
    let me = player.translation;
    let near = |e: Entity| {
        peds.get(e).is_ok_and(|tf| {
            tf.translation.xz().distance(me.xz()) < PART_REACH && same_floor(tf.translation, me)
        })
    };
    if hands.busy() || riding.0.is_some() || !who.into_iter().any(near) {
        return;
    }
    offers.offer(Action::Interact, PRIORITY_PLACE, "Les séparer");
    prompt.invite("E : les séparer");
    if !keys.just_pressed(Action::Interact) {
        return;
    }
    keys.clear_just_pressed(Action::Interact);
    scuffle.stop();
    gear.manners = (gear.manners + PEACEMAKER).clamp(-100, 100);
    if let Ok(tf) = peds.get(who[0]) {
        gesture.lunge(tf.translation.xz() - me.xz());
    }
    notices.write(Notice("BAGARRE ARRÊTÉE".into()));
    if rng.0.chance(TURNS_ON_HIM) {
        scuffle.angry = Some(usize::from(rng.0.chance(0.5))); // `run` s'en charge
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_strike_in_turn_and_each_blow_lands_once() {
        let mut bout = Bout::default();
        let mut taken = [0, 0];
        while !bout.over() {
            if let Some(hit) = bout.step(1.0 / 40.0) {
                taken[hit] += 1;
            }
        }
        let expected = (BOUT_SECS / BLOW_EVERY / 2.0) as i32;
        assert!(taken.iter().all(|t| (t - expected).abs() <= 1), "{taken:?}");
    }

    #[test]
    fn one_guards_while_the_other_strikes() {
        assert_eq!(Bout { t: 0.1 }.moves(), [Move::Strike, Move::Guard]);
        assert_eq!(
            Bout {
                t: BLOW_SECS + 0.05
            }
            .moves()[1],
            Move::Reel
        );
        assert_eq!(
            Bout {
                t: BLOW_EVERY + 0.1
            }
            .moves(),
            [Move::Guard, Move::Strike]
        );
    }

    #[test]
    fn a_slow_frame_does_not_skip_a_blow() {
        let mut bout = Bout::default();
        assert_eq!(bout.step(BLOW_EVERY * 1.05), Some(1));
    }

    #[test]
    fn the_closest_pair_in_sight_fights() {
        let at = |x: f32| Vec2::new(x, 0.0);
        let people = [(1, at(4.0)), (2, at(12.0)), (3, at(16.0)), (4, at(19.0))];
        let open = |_: Vec2, _: Vec2| true;
        assert_eq!(cast(Vec2::ZERO, &people, open), Some([3, 4]));
        // Un mur entre eux, ou personne à la bonne distance.
        assert_eq!(cast(Vec2::ZERO, &people, |_, _| false), None);
        assert_eq!(cast(at(200.0), &people, open), None);
    }

    #[test]
    fn every_line_fits_a_bubble() {
        for lines in [INSULTS, RETORTS, CALMED, TURNED] {
            assert!(lines.iter().all(|l| l.chars().count() <= 44));
        }
    }
}
