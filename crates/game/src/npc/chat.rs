//! Parler aux passants : les saluer (T) ou les provoquer (Y).
//!
//! La réponse dépend de leur caractère (le même tant qu'ils existent), de la notoriété du joueur et
//! de sa conduite : quelqu'un de poli se fait des amis, quelqu'un de violent fait fuir les gens. Un
//! passant au sang chaud qu'on provoque se bat à mains nues.
//!
//! Les règles (`Temper::of`, `react`, `drift`) sont pures, testées en bas. Les bulles sont affichées
//! par `hud/speech.rs`.

use super::*;
use crate::hud::feed::{self, Filmed, Story};
use crate::input::LastDevice;
use crate::input::offers::PRIORITY_PLACE;
use crate::session::estate::Gear;

// --- Réglages -------------------------------------------------------------------------------

/// À qui l'on parle : distance (m) et demi-angle (rad) devant la caméra.
const REACH: f32 = 3.4;
const ANGLE: f32 = 0.55;
/// L'invite n'apparaît qu'à l'arrêt : dans la foule, elle clignoterait.
const HINT_BELOW: f32 = 0.4;
/// On ne reparle pas à la même personne avant ce temps (s).
const AGAIN: f32 = 25.0;
/// Durée d'une bulle, d'une réponse, d'une photo (s).
const SAY_SECS: f32 = 2.8;
const ANSWER_SECS: f32 = 3.0;
const PHOTO_SECS: f32 = 5.0;
const REPLY_AFTER: f32 = 0.7;
/// Bagarre : durée, distance pour frapper et pour abandonner (m), temps entre deux coups et moment
/// où le coup porte (s), dégâts, et points de vie sous lesquels il laisse le joueur tranquille.
const BRAWL_SECS: f32 = 16.0;
const PUNCH_REACH: f32 = 1.15;
const GIVE_UP: f32 = 14.0;
const PUNCH_EVERY: f32 = 1.15;
const PUNCH_WINDUP: f32 = 0.28;
const PUNCH_DAMAGE: f32 = 6.0;
const MERCY: f32 = 25.0;
/// En se battant il encaisse plus qu'un passant surpris, et abandonne sous `YIELD` : des poings ne
/// tuent pas quelqu'un qui se défend.
pub(super) const STAMINA: f32 = 90.0;
const YIELD: f32 = 25.0;
const YIELD_LINES: &[&str] = &[
    "C'est bon, t'as gagné !",
    "Aïe ! J'arrête !",
    "Ça va, ça va !",
];
/// Conduite, de -100 à 100 : ce que chaque geste ajoute.
const POLITE: i32 = 2;
const RUDE: i32 = -3;
const HERO: i32 = 12;
const VIOLENT: i32 = -4;
const MURDER: i32 = -10;
/// Elle revient d'un point vers zéro toutes les tant de secondes.
const FORGET_EVERY: f32 = 15.0;
/// En dessous, il fait peur ; au-dessus, on l'aime bien.
const FEARED: i32 = -40;
const LIKED: i32 = 25;

// --- Règles, sans ECS -----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Approach {
    Greet,
    Taunt,
}

/// Le caractère d'un passant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Temper {
    Warm,
    Busy,
    Shy,
    Hot,
}

impl Temper {
    /// Tiré d'un nombre propre à la personne : quatre sur dix sont aimables, un et demi s'emporte.
    fn of(seed: u64) -> Self {
        // Mélange (splitmix64) : deux entités voisines n'ont pas le même caractère.
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        match (z ^ (z >> 31)) % 20 {
            0..=7 => Self::Warm,
            8..=12 => Self::Busy,
            13..=16 => Self::Shy,
            _ => Self::Hot,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reaction {
    Answer,
    /// Il reconnaît le joueur et le prend en photo.
    Photo,
    Ignore,
    Insult,
    Flee,
    Brawl,
    /// Un agent en ronde répond à un bonjour, ou prévient celui qui le provoque.
    Duty,
    Caution,
}

fn react(temper: Temper, approach: Approach, famous: bool, manners: i32) -> Reaction {
    let feared = manners <= FEARED;
    match (approach, temper) {
        (Approach::Greet, Temper::Hot) if manners < LIKED => Reaction::Insult,
        (Approach::Greet, _) if feared => Reaction::Flee,
        (Approach::Greet, Temper::Warm | Temper::Shy) if famous => Reaction::Photo,
        (Approach::Greet, Temper::Busy) if manners < LIKED => Reaction::Ignore,
        (Approach::Greet, _) => Reaction::Answer,
        (Approach::Taunt, Temper::Hot) => Reaction::Brawl,
        (Approach::Taunt, Temper::Shy) => Reaction::Flee,
        (Approach::Taunt, _) if feared => Reaction::Flee,
        (Approach::Taunt, _) => Reaction::Insult,
    }
}

impl Reaction {
    fn lines(self) -> &'static [&'static str] {
        match self {
            Reaction::Answer => &[
                "Bonjour !",
                "Salut, belle journée, non ?",
                "Ah, bonjour ! On se connaît ?",
                "Bonne journée à vous.",
                "Tiens, quelqu'un de poli.",
            ],
            Reaction::Photo => &[
                "Attends, c'est toi des vidéos ?",
                "Une photo ! Bouge pas !",
                "Ma sœur ne va jamais me croire.",
            ],
            Reaction::Ignore => &["Pas le temps.", "Mmh.", "Je suis en retard.", "Non merci."],
            Reaction::Insult => &[
                "Ça va pas, non ?",
                "Occupe-toi de tes affaires.",
                "Va jouer ailleurs.",
                "Quel malpoli !",
                "T'as un problème ?",
            ],
            Reaction::Flee => &["Laissez-moi tranquille !", "Au secours !", "C'est lui !"],
            Reaction::Brawl => &["Répète un peu ?", "Tu vas le regretter.", "Viens là, toi !"],
            Reaction::Duty => &[
                "Bonjour. Tout va bien ?",
                "Bonne journée. Attention aux sacs.",
                "Bonjour. Ouvrez l'œil, par ici.",
            ],
            Reaction::Caution => &[
                "Mesurez vos paroles.",
                "On en parle au poste ?",
                "Passez votre chemin.",
            ],
        }
    }
}

impl Approach {
    fn lines(self) -> &'static [&'static str] {
        match self {
            Approach::Greet => &["Bonjour !", "Salut !", "Ça va ?", "Belle ville, hein ?"],
            Approach::Taunt => &[
                "Qu'est-ce que tu regardes ?",
                "Dégage du trottoir.",
                "Jolie veste. Elle existe pour adultes ?",
                "Avance, l'escargot.",
            ],
        }
    }
}

pub(super) fn pick(lines: &[&'static str], roll: f32) -> &'static str {
    lines[((roll * lines.len() as f32) as usize).min(lines.len() - 1)]
}

fn shift(manners: i32, by: i32) -> i32 {
    (manners + by).clamp(-100, 100)
}

/// Le temps efface tout, d'un point à la fois.
fn drift(manners: i32) -> i32 {
    manners - manners.signum()
}

/// Ce que les gens pensent de lui (téléphone).
pub(crate) fn profile(manners: i32) -> &'static str {
    match manners {
        i32::MIN..=FEARED => "dangereux",
        -39..=-15 => "bagarreur",
        -14..=9 => "inconnu au quartier",
        10..=59 => "apprécié",
        _ => "héros du quartier",
    }
}

// --- Dans le jeu ----------------------------------------------------------------------------

/// Quelqu'un parle : une bulle le suit.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Line {
    pub(crate) who: Entity,
    pub(crate) text: &'static str,
    /// Temps avant qu'il parle, puis temps d'affichage restant (s).
    wait: f32,
    left: f32,
}

#[derive(Resource, Default)]
pub(crate) struct Speech(Vec<Line>);

impl Speech {
    pub(crate) fn say(&mut self, who: Entity, text: &'static str, wait: f32) {
        self.0.retain(|l| l.who != who);
        self.0.push(Line {
            who,
            text,
            wait,
            left: SAY_SECS,
        });
    }

    /// Les bulles visibles.
    pub(crate) fn shown(&self) -> impl Iterator<Item = &Line> {
        self.0.iter().filter(|l| l.wait <= 0.0)
    }
}

/// On lui a parlé il y a peu.
#[derive(Component)]
struct Spoken(f32);

/// Il se bat avec le joueur.
#[derive(Component)]
pub(crate) struct Brawler {
    left: f32,
    punch: f32,
    landed: bool,
    right: bool,
}

impl Brawler {
    /// Il vient de s'énerver : son premier coup part dans un instant.
    pub(super) fn angry() -> Self {
        Self {
            left: BRAWL_SECS,
            punch: 0.9,
            landed: false,
            right: true,
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Speech>()
        .add_systems(OnEnter(AppState::MainMenu), |mut s: ResMut<Speech>| {
            s.0.clear();
        })
        .add_systems(
            Update,
            talk.in_set(GameSet::Input)
                .after(InteractSet)
                .run_if(in_state(AppState::Playing).and_then(in_state(PlayerMode::OnFoot))),
        )
        .add_systems(
            Update,
            (brawl.after(feel_alerts).before(move_peds), tick, judge)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

/// T ou Y face à quelqu'un.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn talk(
    mut commands: Commands,
    keys: Res<ButtonInput<Action>>,
    (action, hands, cam): (Res<PlayerAction>, crate::player::Occupied, Res<OrbitCamera>),
    (riding, inside, device): (
        Res<crate::player::bike::Riding>,
        InTown,
        Option<Res<LastDevice>>,
    ),
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    mut peds: Query<
        (Entity, &Transform, &mut Ped, &mut Health, Has<OnBeat>),
        (
            Without<Spoken>,
            Without<Brawler>,
            Without<witness::Caller>,
            Without<scuffle::OnStage>,
        ),
    >,
    mut gear: ResMut<Gear>,
    mut speech: ResMut<Speech>,
    mut gesture: ResMut<crate::player::Gesture>,
    mut rng: ResMut<GameRng>,
    (mut offers, mut prompt): (ResMut<Offers>, ResMut<Prompt>),
    mut films: MessageWriter<Filmed>,
) {
    if hands.busy() || action.aiming || action.held > 0.0 || riding.0.is_some() || inside.indoors()
    {
        return;
    }
    let (me, body, vel) = *player;
    let from = body.translation.xz();
    let aim = Vec2::new(-cam.yaw.sin(), -cam.yaw.cos());
    let near = peds
        .iter_mut()
        .filter(|(_, tf, ped, ..)| {
            ped.calm()
                && aimed_at(from, aim, tf.translation.xz(), REACH, ANGLE)
                && same_floor(tf.translation, body.translation)
        })
        .min_by(|a, b| {
            let d = |t: &Transform| t.translation.xz().distance(from);
            d(a.1).total_cmp(&d(b.1))
        });
    let Some((who, tf, mut ped, mut health, officer)) = near else {
        return;
    };
    offers.offer(Action::Greet, PRIORITY_PLACE, "Saluer");
    offers.offer(Action::Taunt, PRIORITY_PLACE, "Provoquer");
    // La manette n'a plus de bouton libre pour parler : pas d'invite trompeuse (Y y prend une voiture).
    let spoken = device.is_none_or(|d| *d == LastDevice::Keyboard);
    if spoken && vel.0.xz().length() < HINT_BELOW {
        prompt.invite("T : saluer · Y : provoquer");
    }
    let approach = if keys.just_pressed(Action::Greet) {
        Approach::Greet
    } else if keys.just_pressed(Action::Taunt) {
        Approach::Taunt
    } else {
        return;
    };
    let at = tf.translation.xz();
    let known = feed::famous(gear.views) && !gear.masked;
    let reaction = match approach {
        Approach::Greet if officer => Reaction::Duty,
        Approach::Taunt if officer => Reaction::Caution,
        _ => react(Temper::of(who.to_bits()), approach, known, gear.manners),
    };
    let by = if approach == Approach::Greet {
        POLITE
    } else {
        RUDE
    };
    gear.manners = shift(gear.manners, by);
    speech.say(me, pick(approach.lines(), rng.0.next_f32()), 0.0);
    speech.say(who, pick(reaction.lines(), rng.0.next_f32()), REPLY_AFTER);
    let act = match approach {
        Approach::Greet => Act::Hail,
        Approach::Taunt => Act::Talk,
    };
    gesture.wave(act, 1.3, at - from);
    commands.entity(who).insert(Spoken(AGAIN));
    // Une personne à son poste (guichet, terrasse) répond sans quitter sa place.
    let posted = ped.posted();
    let stop = |act, left| State::Idle {
        left,
        act,
        face: Some(from),
    };
    match reaction {
        _ if posted => {}
        Reaction::Answer | Reaction::Duty | Reaction::Caution => {
            ped.state = stop(Act::Talk, ANSWER_SECS);
        }
        Reaction::Photo => ped.state = stop(Act::Film, PHOTO_SECS),
        Reaction::Insult => ped.state = stop(Act::Talk, ANSWER_SECS * 0.6),
        Reaction::Ignore => {}
        Reaction::Flee => ped.flee(at, Danger::at(from), 6.0),
        Reaction::Brawl => {
            *health = Health::full(STAMINA);
            commands.entity(who).insert(Brawler::angry());
            films.write(Filmed {
                story: Story::Crime(CrimeKind::Assault),
                at,
                watchers: 1,
            });
        }
    }
    info!(
        "PAROLE : {approach:?} → {reaction:?}, conduite {}",
        gear.manners
    );
}

/// Il va au contact et frappe, jusqu'à être à terre, tenu en joue, distancé ou calmé.
#[allow(clippy::type_complexity)] // requête filtrée de Bevy
fn brawl(
    mut commands: Commands,
    time: Res<Time>,
    mode: Res<bevy::prelude::State<PlayerMode>>,
    walks: Option<Res<WalkMap>>,
    player: Single<(Entity, &Transform, &Health), With<Player>>,
    mut peds: Query<(Entity, &Transform, &mut Ped, &mut Health, &mut Brawler), Without<Player>>,
    mut damage: MessageWriter<Damage>,
    (mut speech, mut rng): (ResMut<Speech>, ResMut<GameRng>),
) {
    let dt = time.delta_secs();
    let (me, body, own) = *player;
    let at = body.translation.xz();
    for (e, tf, mut ped, mut health, mut fight) in &mut peds {
        fight.left -= dt;
        let pos = tf.translation.xz();
        let gap = pos.distance(at);
        let fled = matches!(ped.state, State::Surrender { .. } | State::Cower { .. });
        let beaten = ped.alive() && health.hp <= YIELD;
        let done = beaten
            || fight.left <= 0.0
            || !ped.alive()
            || fled
            || gap > GIVE_UP
            || own.hp < MERCY
            || !same_floor(tf.translation, body.translation)
            || walks.as_ref().is_some_and(|w| !w.clear(pos, at))
            || *mode.get() != PlayerMode::OnFoot;
        if done {
            if ped.alive() {
                *health = Health {
                    hp: health.hp.min(PED_HP),
                    max: PED_HP,
                };
            }
            // Il courait droit sur le joueur : il lui faut de nouveau un trottoir.
            if ped.alive()
                && let Some((seg, path)) = walks.as_ref().and_then(|w| w.join(pos, Danger::at(at)))
            {
                (ped.at, ped.side) = (pos, 0.0);
                (ped.seg, ped.path, ped.idx) = (seg, path, 1);
            }
            if beaten {
                speech.say(e, pick(YIELD_LINES, rng.0.next_f32()), 0.0);
                ped.flee(pos, Danger::at(at), 8.0);
                info!("PAROLE : il abandonne");
            } else if ped.alive() && !fled {
                ped.head_away(pos, Danger::at(at));
                ped.state = State::Walk;
            }
            commands.entity(e).remove::<Brawler>();
            continue;
        }
        if gap > PUNCH_REACH {
            // Il court droit sur lui : la fuite, dont le trajet mène au joueur.
            ped.state = State::Flee {
                from: Danger::at(pos + (pos - at).normalize_or(Vec2::X) * 10.0),
                left: 1.0,
            };
            (ped.at, ped.side, ped.lane) = (pos, 0.0, 0.0);
            (ped.path, ped.idx) = (vec![pos, at], 1);
            fight.punch = fight.punch.max(PUNCH_WINDUP + 0.1);
            fight.landed = false;
            continue;
        }
        fight.punch -= dt;
        let swinging = fight.punch < PUNCH_WINDUP;
        if fight.punch <= 0.0 && !fight.landed {
            fight.landed = true;
            damage.write(Damage {
                target: me,
                amount: PUNCH_DAMAGE,
                dir: (at - pos).normalize_or_zero(),
            });
        }
        if fight.punch <= -0.2 {
            (fight.punch, fight.landed) = (PUNCH_EVERY, false);
            fight.right = !fight.right;
        }
        ped.state = State::Idle {
            left: 0.5,
            act: match (swinging, fight.right) {
                (false, _) => Act::Free,
                (true, true) => Act::PunchRight,
                (true, false) => Act::PunchLeft,
            },
            face: Some(at),
        };
    }
}

fn tick(
    mut commands: Commands,
    time: Res<Time>,
    mut speech: ResMut<Speech>,
    mut spoken: Query<(Entity, &mut Spoken)>,
) {
    let dt = time.delta_secs();
    if !speech.0.is_empty() {
        speech.0.retain_mut(|l| {
            if l.wait > 0.0 {
                l.wait -= dt;
            } else {
                l.left -= dt;
            }
            l.left > 0.0
        });
    }
    for (e, mut s) in &mut spoken {
        s.0 -= dt;
        if s.0 <= 0.0 {
            commands.entity(e).remove::<Spoken>();
        }
    }
}

/// Sa conduite suit ce qu'il fait, vu ou non, et s'oublie avec le temps.
fn judge(
    time: Res<Time>,
    mut crimes: MessageReader<CrimeCommitted>,
    mut films: MessageReader<Filmed>,
    mut gear: ResMut<Gear>,
    mut wait: Local<f32>,
) {
    let mut by = 0;
    for crime in crimes.read() {
        by += match crime.kind {
            CrimeKind::Murder | CrimeKind::OfficerDown => MURDER,
            CrimeKind::CarTheft | CrimeKind::PoliceCollision => -1,
            _ => VIOLENT,
        };
    }
    by += HERO * films.read().filter(|f| f.story == Story::Hero).count() as i32;
    *wait += time.delta_secs();
    if *wait > FORGET_EVERY {
        *wait = 0.0;
        by += drift(gear.manners) - gear.manners;
    }
    if by != 0 {
        gear.manners = shift(gear.manners, by);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_are_not_all_alike() {
        let count = |t| (0..2000).filter(|&i| Temper::of(i) == t).count();
        assert!((700..900).contains(&count(Temper::Warm)));
        assert!((200..400).contains(&count(Temper::Hot)));
        assert_eq!(Temper::of(42), Temper::of(42), "le même à chaque fois");
    }

    #[test]
    fn a_greeting_never_starts_a_fight() {
        for temper in [Temper::Warm, Temper::Busy, Temper::Shy, Temper::Hot] {
            for famous in [false, true] {
                for manners in [-100, 0, 100] {
                    let r = react(temper, Approach::Greet, famous, manners);
                    assert_ne!(r, Reaction::Brawl);
                    if manners == 100 {
                        assert!(
                            matches!(r, Reaction::Answer | Reaction::Photo),
                            "{temper:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn only_hot_heads_fight_and_a_feared_man_scares_the_others() {
        let taunt = |t, m| react(t, Approach::Taunt, false, m);
        assert_eq!(taunt(Temper::Hot, -100), Reaction::Brawl);
        assert_eq!(taunt(Temper::Warm, 0), Reaction::Insult);
        assert_eq!(taunt(Temper::Warm, -100), Reaction::Flee);
        assert_eq!(taunt(Temper::Shy, 0), Reaction::Flee);
    }

    /// Aucune suite de coups de poing et de pied ne le tue avant qu'il abandonne.
    #[test]
    fn fists_never_kill_a_brawler() {
        use crate::combat::rules::{KICK, PUNCH};
        let mut left = vec![STAMINA];
        while let Some(hp) = left.pop() {
            for blow in [PUNCH.damage, KICK.damage] {
                let after = hp - blow;
                assert!(after > 0.0, "{hp} puis {after}");
                if after > YIELD {
                    left.push(after);
                }
            }
        }
    }

    #[test]
    fn manners_are_bounded_and_forgotten() {
        assert_eq!(shift(99, HERO), 100);
        assert_eq!(shift(-95, MURDER), -100);
        assert_eq!((drift(3), drift(-3), drift(0)), (2, -2, 0));
        assert_eq!(profile(-100), "dangereux");
        assert_eq!(profile(0), "inconnu au quartier");
        assert_eq!(profile(100), "héros du quartier");
    }

    /// Une bulle tient sur deux lignes, et la police du jeu n'a pas les ligatures.
    #[test]
    fn lines_are_short_and_drawable() {
        let all = [
            Reaction::Answer,
            Reaction::Photo,
            Reaction::Ignore,
            Reaction::Insult,
            Reaction::Flee,
            Reaction::Brawl,
        ]
        .iter()
        .flat_map(|r| r.lines())
        .chain(Approach::Greet.lines())
        .chain(Approach::Taunt.lines());
        for line in all {
            assert!(line.chars().count() <= 42, "{line}");
            assert!(!line.contains(['Œ', '’', '…']), "{line}");
        }
    }
}
