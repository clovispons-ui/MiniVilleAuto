//! Police de quartier, côté rue (P100) : deux agents font leur ronde à pied, contrôlent un passant,
//! courent après un voleur à l'arraché et l'arrêtent. Une arme en main sous leurs yeux : une
//! sommation, puis une étoile si le joueur ne la range pas.
//!
//! Ce sont des piétons (`Ped`) : ils marchent, attendent aux feux et s'évitent comme les autres.
//! Quand le joueur est recherché tout près, `police::beat` les change en agents ordinaires.
//!
//! La sommation (`Warning`) est une fonction pure, testée en bas.

use super::*;
use crate::combat::guns::Equipped;
use crate::police::beat::{Defied, OnBeat};
use crate::session::estate::Gear;
use chat::Speech;
use scuffle::Scuffle;
use snatch::Snatch;

// --- Réglages -------------------------------------------------------------------------------

/// Temps (s) avant la première ronde d'une partie, puis entre deux rondes.
const FIRST: f32 = 15.0;
const EVERY: (f32, f32) = (30.0, 80.0);
const RETRY: f32 = 0.5;
/// Pas de ronde (m/s), et ce que gagne un agent qui court après un voleur (m/s).
const PACE: f32 = 1.12;
const SPRINT_BONUS: f32 = 1.1;
/// Contrôle d'un passant : temps entre deux (s), distance pour l'aborder (m), durée (s).
const CHECK_EVERY: (f32, f32) = (12.0, 32.0);
const CHECK_REACH: (f32, f32) = (0.8, 3.8);
const CHECK_SECS: f32 = 9.0;
/// Voleur : distance à laquelle un agent le voit, à laquelle il l'attrape (m), temps sans le voir
/// avant d'abandonner et temps passé à le garder menotté (s).
const THIEF_SIGHT: f32 = 28.0;
const GRAB: f32 = 1.1;
/// Largeur libre d'un trottoir pour marcher à deux (m).
const PAIR_ROOM: f32 = 0.2;
/// Le passant contrôlé répond après ce temps (s).
const GRUMBLE_AFTER: f32 = 2.6;
/// Il sépare des bagarreurs à cette distance (m).
const PART_REACH: f32 = 1.8;
const GIVE_UP: f32 = 6.0;
const CUFF_SECS: f32 = 14.0;
/// Le joueur armé : distance à laquelle on le remarque (m), demi-angle du regard (rad), distance à
/// laquelle on l'entend venir par-derrière (m), et temps laissé pour ranger l'arme (s).
const NOTICE_DIST: f32 = 17.0;
const NOTICE_ANGLE: f32 = 1.2;
const CLOSE_BY: f32 = 5.0;
const PATIENCE: f32 = 4.0;
/// Une cagoule en pleine rue : une remarque, pas plus souvent que ça (s).
const REMARK_EVERY: f32 = 40.0;
/// Le chef de patrouille attend son collègue resté à plus de tant de mètres.
const WAIT_FOR_MATE: f32 = 4.0;

const PAPERS: &[&str] = &[
    "Bonjour. Vos papiers, s'il vous plaît.",
    "Contrôle d'identité.",
    "Bonjour, une minute s'il vous plaît.",
];
const GRUMBLES: &[&str] = &[
    "Encore ?",
    "Voilà, voilà.",
    "J'ai rien fait.",
    "Oui, bien sûr.",
];
const CLEARED: &[&str] = &["C'est en ordre. Bonne journée.", "Merci, circulez."];
const HALTS: &[&str] = &["Halte ! Police !", "Arrêtez-vous !", "Police ! Stop !"];
const CALM_DOWN: &[&str] = &["Ça suffit, tous les deux !", "Police ! On se sépare !"];
const CAUGHT: &[&str] = &[
    "Vous êtes en état d'arrestation.",
    "C'est fini, on ne bouge plus.",
];
const ORDERS: &[&str] = &["Police ! Rangez cette arme !", "Lâchez ça, tout de suite !"];
const THANKS: &[&str] = &["Voilà. Doucement.", "Merci. Que je ne vous y reprenne pas."];
const MASKED: &[&str] = &["Il fait froid, sous la cagoule ?", "Retirez cette cagoule."];

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Ce que l'agent voit du joueur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sight {
    Hidden,
    Calm,
    Armed,
    /// L'arme est pointée sur l'agent.
    Aimed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    Order,
    Thanks,
    /// Il n'a pas obéi.
    Star,
}

/// Où en est la sommation (s depuis l'ordre ; 0 : aucune).
#[derive(Debug, Default)]
struct Warning(f32);

impl Warning {
    fn step(&mut self, sight: Sight, dt: f32) -> Option<Call> {
        match sight {
            Sight::Aimed => {
                self.0 = 0.0;
                Some(Call::Star)
            }
            Sight::Armed if self.0 <= 0.0 => {
                self.0 = dt.max(f32::EPSILON);
                Some(Call::Order)
            }
            Sight::Armed => {
                self.0 += dt;
                (self.0 >= PATIENCE).then(|| {
                    self.0 = 0.0;
                    Call::Star
                })
            }
            Sight::Calm if self.0 > 0.0 => {
                self.0 = 0.0;
                Some(Call::Thanks)
            }
            // Passé derrière un arbre : la sommation tient encore.
            Sight::Hidden | Sight::Calm => {
                self.0 = (self.0 - dt).max(0.0);
                None
            }
        }
    }
}

/// Un agent en `at`, tourné vers `facing`, remarque-t-il quelqu'un en `who` ?
fn notices(at: Vec2, facing: Vec2, who: Vec2) -> bool {
    let to = who - at;
    let d = to.length();
    d < CLOSE_BY || d < NOTICE_DIST && facing.angle_to(to).abs() < NOTICE_ANGLE
}

/// Vitesse de celui qui suit : il ralentit s'il a pris de l'avance (`ahead`, m), presse le pas sinon.
fn keep_up(ahead: f32) -> f32 {
    PACE * (1.0 - ahead * 0.5).clamp(0.6, 1.4)
}

// --- Dans le jeu ----------------------------------------------------------------------------

/// Ce que fait un agent en ronde.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Job {
    Stroll,
    /// Contrôle quelqu'un.
    Check {
        who: Entity,
        left: f32,
    },
    /// Court après un voleur, perdu de vue depuis `lost` s.
    Chase {
        who: Entity,
        lost: f32,
    },
    /// Court séparer deux bagarreurs.
    Part,
    /// Garde un voleur menotté.
    Guard {
        who: Entity,
        left: f32,
    },
}

#[derive(Component)]
pub(crate) struct Beat {
    mate: Entity,
    /// Il choisit le chemin ; l'autre suit.
    leads: bool,
    job: Job,
    check_in: f32,
    look: u64,
}

/// Quand part la prochaine ronde. `near` : où la faire partir (scénarios).
#[derive(Resource)]
pub(crate) struct Beats {
    pub(crate) next: f32,
    pub(crate) near: Option<Vec2>,
    /// Pour le journal des scénarios.
    pub(crate) last: &'static str,
}

impl Default for Beats {
    fn default() -> Self {
        Self {
            next: FIRST,
            near: None,
            last: "",
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Beats>()
        .add_systems(OnEnter(AppState::MainMenu), |mut b: ResMut<Beats>| {
            *b = Beats::default();
        })
        .add_systems(
            Update,
            (send_out, on_duty, stop_the_armed)
                .chain()
                .after(fear_the_gun)
                .before(move_peds)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

/// Une patrouille à la fois, partie d'un trottoir hors de vue, dans le sens qui la rapproche du
/// joueur.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn send_out(
    mut commands: Commands,
    time: Res<Time>,
    (wanted, alerts): (Res<WantedLevel>, Res<Alerts>),
    (walks, crowd): (Option<Res<WalkMap>>, Option<Res<CrowdAssets>>),
    town: InTown,
    cam: Query<&Transform, crate::core::MainCamera>,
    mut people: RigFactory,
    peds: Query<&Transform, With<Ped>>,
    on_beat: Query<(), With<Beat>>,
    mut beats: ResMut<Beats>,
    mut rng: ResMut<GameRng>,
) {
    if !on_beat.is_empty() || wanted.stars > 0 {
        return;
    }
    beats.next -= time.delta_secs();
    let (Some(walks), Some(crowd), Some(me)) = (walks, crowd, town.pos()) else {
        return;
    };
    let aloft = cam.iter().any(|c| c.translation.y > CROWD_CEILING);
    if beats.next > 0.0 || town.indoors() || aloft {
        return;
    }
    beats.next = RETRY;
    let start = if let Some(near) = beats.near.take() {
        walks.join(near, Danger::at(near))
    } else {
        let view = crate::traffic::camera_view(&cam, me, false);
        let spots: Vec<Vec2> = peds.iter().map(|t| t.translation.xz()).collect();
        let pieces = ped_pieces(&walks, me);
        (0..SPAWN_TRIES).find_map(|_| {
            let (seg, along) = pieces.pick(rng.0.next_f32())?;
            let (pos, _) = point_along(&walks.segs[seg], along)?;
            let fits = ped_spawn_ok(&view, &walks, me, &spots, pos)
                && walks.room[seg] > PAIR_ROOM
                && alerts.around(pos, ONLOOK).is_none();
            let end = |path: &[Vec2]| path.last().map_or(f32::MAX, |p| p.distance(me));
            fits.then(|| {
                [true, false]
                    .map(|forward| path_from(&walks.segs[seg], along, forward))
                    .into_iter()
                    .filter(|path| path.len() >= 2)
                    .min_by(|a, b| end(a).total_cmp(&end(b)))
            })
            .flatten()
            .map(|path| (seg, path))
        })
    };
    let Some((seg, path)) = start else { return };
    let dir = (path[1] - path[0]).normalize_or(Vec2::NEG_Y);
    let side = walks.room[seg].min(PAIR_SIDE);
    let seed = rng.0.below(6) as u64;
    let pair = [(0, -side), (1, side)].map(|(k, side)| {
        let mut ped = Ped::new(State::Walk, path[0], yaw_of(dir));
        (ped.speed, ped.lane, ped.side) = (PACE, side, side);
        (ped.path, ped.idx, ped.seg) = (path.clone(), 1, seg);
        let look = (seed + k) % 6;
        let who = (Look::officer(false, look), look);
        let e = spawn_ped(
            &mut commands,
            &mut people,
            &crowd,
            who,
            "Agent en ronde",
            ped,
        );
        (e, look)
    });
    for (k, (e, look)) in pair.into_iter().enumerate() {
        commands.entity(e).insert((
            OnBeat(look),
            Beat {
                mate: pair[1 - k].0,
                leads: k == 0,
                job: Job::Stroll,
                check_in: range(&mut rng, CHECK_EVERY),
                look,
            },
        ));
    }
    beats.next = range(&mut rng, EVERY);
    beats.last = "en ronde";
    info!("RONDE : deux agents à {:.0} m", path[0].distance(me));
}

/// Debout, tourné vers `face`, le temps d'une demi-seconde : à redire tant que ça dure.
fn stand(act: Act, face: Vec2) -> State {
    State::Idle {
        left: 0.5,
        act,
        face: Some(face),
    }
}

/// Reprend un trottoir depuis `pos`.
fn walk_on(ped: &mut Ped, walks: &WalkMap, pos: Vec2) {
    if let Some((seg, path)) = walks.join(pos, Danger::at(pos)) {
        (ped.at, ped.side) = (pos, 0.0);
        (ped.seg, ped.path, ped.idx) = (seg, path, 1);
    }
    ped.state = State::Walk;
}

/// Court vers `at` : la « fuite », dont le trajet mène là.
fn running(pos: Vec2, at: Vec2) -> State {
    State::Flee {
        from: Danger::at(pos + (pos - at).normalize_or(Vec2::X) * 10.0),
        left: 1.0,
    }
}

/// Droit sur ce qu'il voit en `at`, un peu plus vite qu'un passant qui fuit.
fn run_at(ped: &mut Ped, walks: &WalkMap, pos: Vec2, at: Vec2, dt: f32) {
    if matches!(ped.state, State::Dodge { .. }) {
        return;
    }
    let ahead = pos + (at - pos).normalize_or_zero() * SPRINT_BONUS * dt;
    let from = if walks.clear_step(pos, ahead) {
        ahead
    } else {
        pos
    };
    (ped.at, ped.side) = (from, 0.0);
    (ped.path, ped.idx) = (vec![from, at], 1);
    ped.state = running(pos, at);
}

/// La ronde, les contrôles et les arrestations.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn on_duty(
    mut commands: Commands,
    time: Res<Time>,
    walks: Option<Res<WalkMap>>,
    (cam, town): (Query<&Transform, crate::core::MainCamera>, InTown),
    mut officers: Query<(Entity, &mut Beat, &Health, Has<OnBeat>)>,
    busy: Query<
        (),
        Or<(
            With<OnBeat>,
            With<Settled>,
            With<witness::Caller>,
            With<scuffle::OnStage>,
        )>,
    >,
    mut peds: Query<(Entity, &Transform, &mut Ped)>,
    (mut snatch, mut scuffle): (ResMut<Snatch>, ResMut<Scuffle>),
    (mut speech, mut rng, mut beats): (ResMut<Speech>, ResMut<GameRng>, ResMut<Beats>),
) {
    let (Some(walks), Some(me)) = (walks, town.pos()) else {
        return;
    };
    let dt = time.delta_secs();
    let place = |e: Entity, peds: &Query<(Entity, &Transform, &mut Ped)>| {
        let (_, tf, ped) = peds.get(e).ok()?;
        ped.alive().then(|| tf.translation.xz())
    };
    let thief = snatch
        .thief()
        .and_then(|e| place(e, &peds).map(|at| (e, at)));
    let brawl = scuffle.fighters().and_then(|[a, b]| {
        let at = (place(a, &peds)? + place(b, &peds)?) / 2.0;
        Some(at)
    });
    // Ce que fait chacun, avant de bouger : le collègue s'y règle.
    let jobs: Vec<(Entity, Job)> = officers.iter().map(|(e, b, ..)| (e, b.job)).collect();
    for (e, mut beat, health, watching) in &mut officers {
        let Some(pos) = place(e, &peds) else {
            // À terre, il ne voit plus rien ; mort, sa ronde est finie.
            if health.hp <= 0.0 {
                commands.entity(e).remove::<(Beat, OnBeat)>();
            } else if watching {
                commands.entity(e).remove::<OnBeat>();
                beat.job = Job::Stroll;
            }
            continue;
        };
        if !watching {
            commands.entity(e).insert(OnBeat(beat.look)); // il s'est relevé
        }
        let mate = place(beat.mate, &peds);
        let mate_job = jobs
            .iter()
            .find(|(m, _)| *m == beat.mate && mate.is_some())
            .map(|(_, j)| *j);
        beat.leads |= mate_job.is_none();
        let say = |speech: &mut Speech, lines: &'static [&'static str], roll: f32, wait: f32| {
            speech.say(e, chat::pick(lines, roll), wait);
        };
        if matches!(beat.job, Job::Stroll | Job::Check { .. })
            && let Some((who, at)) = thief
            && at.distance(pos) < THIEF_SIGHT
            && walks.clear(pos, at)
        {
            if beat.leads {
                say(&mut speech, HALTS, rng.0.next_f32(), 0.0);
            }
            beat.job = Job::Chase { who, lost: 0.0 };
            beats.last = "poursuit le voleur";
            info!("RONDE : un agent court après le voleur");
        }
        if matches!(beat.job, Job::Stroll | Job::Check { .. })
            && brawl.is_some_and(|at| at.distance(pos) < THIEF_SIGHT && walks.clear(pos, at))
        {
            if beat.leads {
                say(&mut speech, CALM_DOWN, rng.0.next_f32(), 0.0);
            }
            beat.job = Job::Part;
            beats.last = "court séparer une bagarre";
            info!("RONDE : un agent court séparer une bagarre");
        }
        match beat.job {
            Job::Part => {
                let Ok((_, _, mut ped)) = peds.get_mut(e) else {
                    continue;
                };
                match brawl.filter(|at| walks.clear(pos, *at)) {
                    Some(at) if at.distance(pos) < PART_REACH => {
                        scuffle.stop();
                        ped.state = stand(Act::Grab, at);
                    }
                    Some(at) => run_at(&mut ped, &walks, pos, at, dt),
                    None => {
                        beat.job = Job::Stroll;
                        beats.last = "en ronde";
                        walk_on(&mut ped, &walks, pos);
                    }
                }
            }
            Job::Stroll => {
                beat.check_in -= dt;
                if beat.leads && beat.check_in <= 0.0 {
                    beat.check_in = 1.0;
                    let passer = peds
                        .iter()
                        .filter(|(p, _, ped)| {
                            ped.state == State::Walk && !busy.contains(*p) && !snatch.casts(*p)
                        })
                        .map(|(p, tf, _)| (p, tf.translation.xz()))
                        .filter(|(_, at)| {
                            (CHECK_REACH.0..CHECK_REACH.1).contains(&at.distance(pos))
                                && !walks.on_road(*at)
                                && walks.clear(pos, *at)
                        })
                        .min_by(|a, b| a.1.distance(pos).total_cmp(&b.1.distance(pos)));
                    if let Some((who, _)) = passer {
                        if let Ok((.., mut ped)) = peds.get_mut(who) {
                            ped.state = State::Idle {
                                left: CHECK_SECS,
                                act: Act::Talk,
                                face: Some(pos),
                            };
                        }
                        say(&mut speech, PAPERS, rng.0.next_f32(), 0.3);
                        speech.say(who, chat::pick(GRUMBLES, rng.0.next_f32()), GRUMBLE_AFTER);
                        beat.job = Job::Check {
                            who,
                            left: CHECK_SECS,
                        };
                        beat.check_in = range(&mut rng, CHECK_EVERY);
                        beats.last = "contrôle un passant";
                        info!("RONDE : contrôle d'un passant");
                        continue;
                    }
                }
                // Le collègue couvre celui qui contrôle ou qui garde quelqu'un.
                let cover = match mate_job {
                    Some(Job::Check { who, .. } | Job::Guard { who, .. }) => place(who, &peds),
                    _ => None,
                };
                let lead = mate_job
                    .filter(|_| !beat.leads)
                    .and_then(|_| peds.get(beat.mate).ok())
                    .map(|(_, tf, p)| {
                        let rest = p.path.get(p.idx..).unwrap_or_default().to_vec();
                        (tf.translation.xz(), p.seg, rest, p.state == State::Walk)
                    });
                let Ok((_, _, mut ped)) = peds.get_mut(e) else {
                    continue;
                };
                if !ped.calm() {
                    continue; // s'écarte d'une voiture
                }
                if let Some(at) = cover {
                    ped.state = stand(Act::Free, at);
                } else if beat.leads
                    && let Some(m) = mate.filter(|m| m.distance(pos) > WAIT_FOR_MATE)
                {
                    ped.state = stand(Act::Free, m);
                } else if let Some((at, seg, rest, walking)) = lead {
                    if !walking && at.distance(pos) < WAIT_FOR_MATE / 2.0 {
                        ped.state = stand(Act::Free, at);
                    } else if ped.state == State::Walk {
                        if ped.seg != seg && !rest.is_empty() {
                            ped.path = std::iter::once(ped.at).chain(rest).collect();
                            (ped.idx, ped.seg) = (1, seg);
                        }
                        let heading = Vec2::new(-ped.yaw.sin(), -ped.yaw.cos());
                        ped.speed = keep_up((pos - at).dot(heading));
                    }
                }
            }
            Job::Check { who, left } => {
                let at = place(who, &peds);
                let still = peds
                    .get(who)
                    .is_ok_and(|(.., p)| matches!(p.state, State::Idle { .. }));
                let Ok((_, _, mut ped)) = peds.get_mut(e) else {
                    continue;
                };
                match at {
                    Some(at) if still && left > 0.0 && ped.calm() => {
                        ped.state = stand(Act::Talk, at);
                        beat.job = Job::Check {
                            who,
                            left: left - dt,
                        };
                    }
                    _ => {
                        if left <= 0.0 {
                            say(&mut speech, CLEARED, rng.0.next_f32(), 0.0);
                        }
                        beat.job = Job::Stroll;
                        beats.last = "en ronde";
                    }
                }
            }
            Job::Chase { who, lost } => {
                let Ok((_, _, mut ped)) = peds.get_mut(e) else {
                    continue;
                };
                let Some((_, at)) = thief.filter(|t| t.0 == who && lost < GIVE_UP) else {
                    // Plaqué par le joueur, arrêté par le collègue, ou perdu.
                    beat.job = Job::Stroll;
                    beats.last = "en ronde";
                    walk_on(&mut ped, &walks, pos);
                    continue;
                };
                if at.distance(pos) < GRAB && walks.clear(pos, at) {
                    snatch.nab();
                    say(&mut speech, CAUGHT, rng.0.next_f32(), 0.4);
                    ped.state = stand(Act::Grab, at);
                    beat.job = Job::Guard {
                        who,
                        left: CUFF_SECS,
                    };
                    beats.last = "a arrêté le voleur";
                    info!("RONDE : voleur arrêté");
                    if let Ok((.., mut runner)) = peds.get_mut(who) {
                        runner.state = State::Cower { left: CUFF_SECS };
                    }
                    continue;
                }
                let seen = walks.clear(pos, at);
                beat.job = Job::Chase {
                    who,
                    lost: if seen { 0.0 } else { lost + dt },
                };
                if seen {
                    run_at(&mut ped, &walks, pos, at, dt);
                } else if !matches!(ped.state, State::Dodge { .. }) {
                    // Il finit sa course là où il l'a vu.
                    ped.state = running(pos, at);
                }
            }
            Job::Guard { who, left } => {
                let at = place(who, &peds);
                let view = crate::traffic::camera_view(&cam, me, town.indoors());
                let unseen = !view.sees_ped(walks.walls(), pos);
                if let (Some(_), Ok((.., mut held))) = (at, peds.get_mut(who)) {
                    held.state = State::Cower { left: 1.0 };
                }
                let Ok((_, _, mut ped)) = peds.get_mut(e) else {
                    continue;
                };
                let done = left <= 0.0 && unseen;
                match at {
                    Some(at) if !done => {
                        ped.state = stand(Act::Free, at);
                        beat.job = Job::Guard {
                            who,
                            left: left - dt,
                        };
                    }
                    _ => {
                        // Emmené pendant que personne ne regardait.
                        if done {
                            commands.entity(who).try_despawn();
                        }
                        beat.job = Job::Stroll;
                        beats.last = "en ronde";
                        walk_on(&mut ped, &walks, pos);
                    }
                }
            }
        }
    }
}

/// Le joueur à pied, arme en main ou cagoule sur la tête, sous les yeux d'un agent en ronde.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn stop_the_armed(
    time: Res<Time>,
    mode: Res<bevy::prelude::State<PlayerMode>>,
    (action, equipped, gear, cam): (
        Res<PlayerAction>,
        Res<Equipped>,
        Res<Gear>,
        Res<OrbitCamera>,
    ),
    (walks, town, wanted, scene): (
        Option<Res<WalkMap>>,
        InTown,
        Res<WantedLevel>,
        Res<crate::player::Cutscene>,
    ),
    player: Single<&Transform, With<Player>>,
    mut officers: Query<(Entity, &Transform, &mut Ped, &mut Beat), Without<Player>>,
    (mut speech, mut rng): (ResMut<Speech>, ResMut<GameRng>),
    (mut defied, mut beats): (MessageWriter<Defied>, ResMut<Beats>),
    (mut warning, mut remark): (Local<Warning>, Local<f32>),
) {
    let dt = time.delta_secs();
    *remark -= dt;
    let Some(walks) = walks else { return };
    if scene.freezes() {
        return; // il ne peut pas ranger son arme : la sommation attend
    }
    if officers.is_empty() || wanted.stars > 0 || action.pose.incapacitated() {
        *warning = Warning::default();
        return;
    }
    let me = player.translation.xz();
    let outside = *mode.get() == PlayerMode::OnFoot && !town.indoors();
    let watcher = officers
        .iter()
        .filter(|(_, tf, ped, beat)| {
            let facing = Vec2::new(-ped.yaw.sin(), -ped.yaw.cos());
            outside
                && ped.alive()
                && matches!(beat.job, Job::Stroll | Job::Check { .. })
                && notices(tf.translation.xz(), facing, me)
                && same_floor(tf.translation, player.translation)
                && walks.clear(tf.translation.xz(), me)
        })
        .map(|(e, tf, ..)| (e, tf.translation.xz()))
        .min_by(|a, b| a.1.distance(me).total_cmp(&b.1.distance(me)));
    let aim = Vec2::new(-cam.yaw.sin(), -cam.yaw.cos());
    let sight = match watcher {
        None => Sight::Hidden,
        Some((_, at)) if action.aiming && aimed_at(me, aim, at, GUN_RANGE, GUN_ANGLE) => {
            Sight::Aimed
        }
        Some(_) if equipped.0.is_some() => Sight::Armed,
        Some(_) => Sight::Calm,
    };
    let call = warning.step(sight, dt);
    if let Some((e, _)) = watcher {
        let line = match call {
            Some(Call::Order) => Some(ORDERS),
            Some(Call::Thanks) => Some(THANKS),
            None if sight == Sight::Calm && gear.masked && *remark <= 0.0 => {
                *remark = REMARK_EVERY;
                Some(MASKED)
            }
            _ => None,
        };
        if let Some(lines) = line {
            speech.say(e, chat::pick(lines, rng.0.next_f32()), 0.0);
        }
    }
    match call {
        Some(Call::Order) => {
            beats.last = "somme le joueur de ranger son arme";
            info!("RONDE : sommation");
        }
        Some(Call::Thanks) => {
            beats.last = "en ronde";
            info!("RONDE : le joueur a rangé son arme");
        }
        Some(Call::Star) => {
            defied.write(Defied(player.translation));
        }
        None => {}
    }
    // Tant qu'il est armé, ils s'arrêtent et ne le quittent pas des yeux.
    if warning.0 > 0.0 {
        for (_, tf, mut ped, mut beat) in &mut officers {
            let near = tf.translation.xz().distance(me) < NOTICE_DIST;
            if near && ped.calm() && matches!(beat.job, Job::Stroll | Job::Check { .. }) {
                beat.job = Job::Stroll;
                ped.state = stand(Act::Grab, me);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_officer_asks_once_then_acts() {
        let mut w = Warning::default();
        assert_eq!(w.step(Sight::Calm, 0.1), None);
        assert_eq!(w.step(Sight::Armed, 0.1), Some(Call::Order));
        let mut waited = 0.1;
        let last = loop {
            waited += 0.1;
            if let Some(call) = w.step(Sight::Armed, 0.1) {
                break call;
            }
            assert!(waited < 2.0 * PATIENCE);
        };
        assert_eq!(last, Call::Star);
        assert!((waited - PATIENCE).abs() < 0.25, "{waited}");
    }

    #[test]
    fn putting_the_gun_away_ends_it() {
        let mut w = Warning::default();
        w.step(Sight::Armed, 0.1);
        assert_eq!(w.step(Sight::Calm, 0.1), Some(Call::Thanks));
        assert_eq!(w.step(Sight::Calm, 0.1), None);
        // Un instant derrière un arbre ne fait pas répéter l'ordre.
        w.step(Sight::Armed, 0.1);
        w.step(Sight::Armed, 1.0);
        assert_eq!(w.step(Sight::Hidden, 0.2), None);
        assert_eq!(w.step(Sight::Armed, 0.1), None);
    }

    #[test]
    fn aiming_at_him_is_worth_a_star_at_once() {
        assert_eq!(Warning::default().step(Sight::Aimed, 0.1), Some(Call::Star));
    }

    #[test]
    fn he_notices_ahead_or_very_close() {
        let ahead = Vec2::NEG_Y;
        assert!(notices(Vec2::ZERO, ahead, Vec2::new(2.0, -12.0)));
        assert!(!notices(Vec2::ZERO, ahead, Vec2::new(0.0, 12.0)));
        assert!(notices(Vec2::ZERO, ahead, Vec2::new(0.0, 3.0)));
        assert!(!notices(Vec2::ZERO, ahead, Vec2::new(0.0, -30.0)));
    }

    #[test]
    fn the_second_officer_keeps_abreast() {
        assert!(keep_up(1.0) < PACE && keep_up(-1.0) > PACE);
        assert_eq!(keep_up(0.0), PACE);
        assert!(keep_up(-20.0) <= PACE * 1.4 + 1e-4);
    }

    #[test]
    fn every_line_fits_a_bubble() {
        for lines in [
            PAPERS, GRUMBLES, CLEARED, HALTS, CALM_DOWN, CAUGHT, ORDERS, THANKS, MASKED,
        ] {
            assert!(lines.iter().all(|l| l.chars().count() <= 44));
        }
    }
}
