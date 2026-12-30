//! Témoins (GTA VI) : un passant qui a vu un crime s'éloigne, puis appelle la police. Tant qu'il
//! n'a pas raccroché, on peut l'en empêcher : le tenir en joue lui fait lâcher son téléphone, et à
//! terre il n'appelle plus. Un crime sans témoin ne donne pas d'étoile.
//!
//! La police dépose les crimes qu'elle n'a pas vus (`police::report::Cases`) ; ce fichier leur
//! cherche un témoin et répond par un `WitnessCall`. Les réglages de portée sont avec les règles,
//! dans `police::report`.

use super::*;
use crate::combat::LifeCinematic;
use crate::police::report::{
    self, Appearance, CASE_DELAY, CASE_LIFE, CallerMark, Callers, Case, Cases, WitnessCall,
};

// --- Réglages -------------------------------------------------------------------------------

/// Temps (s) avant de composer le numéro, puis durée (s) de l'appel.
const DIAL_RANGE: (f32, f32) = (1.6, 3.4);
const CALL_SECS: f32 = 7.0;
/// Témoins au téléphone en même temps, au plus.
const MAX_CALLERS: usize = 3;
/// Le pictogramme flotte à cette hauteur (m) au-dessus des pieds.
const MARK_HEIGHT: f32 = 2.15;

/// Un passant qui a vu un crime et appelle la police.
#[derive(Component, Debug, Clone)]
pub(super) struct Caller {
    crimes: Vec<CrimeKind>,
    /// Lieu du dernier crime.
    scene: Vec2,
    /// Ce qu'il a vu du joueur ; `None` : il a seulement entendu.
    seen: Option<Appearance>,
    /// Temps (s) avant de composer, puis avant de raccrocher.
    dial: f32,
    left: f32,
    /// Il avait déjà les mains en l'air quand il a tout vu : on ne l'a pas encore fait taire.
    held: bool,
}

impl Caller {
    /// Il raconte aussi ce crime-là, et complète son signalement.
    fn add(&mut self, case: &Case, seen: Option<Appearance>) {
        if !self.crimes.contains(&case.kind) {
            self.crimes.push(case.kind);
        }
        self.scene = case.pos;
        self.seen = seen.or(self.seen);
    }

    fn progress(&self) -> f32 {
        (1.0 - self.left / CALL_SECS).clamp(0.0, 1.0)
    }
}

/// Un passant qui pourrait témoigner : distance au crime (m), et rien entre les deux.
#[derive(Debug, Clone, Copy)]
struct Bystander<T> {
    who: T,
    dist: f32,
    clear: bool,
}

/// Les `n` meilleurs témoins d'un crime, avec ce qu'ils savent (`true` : il l'a vu ; `false` :
/// seulement entendu). Ceux qui ont vu d'abord, et le plus proche avant.
fn choose<T: Copy>(kind: CrimeKind, around: &[Bystander<T>], n: usize) -> Vec<(T, bool)> {
    let (sight, hearing) = report::witness_range(kind);
    let mut found: Vec<(T, bool, f32)> = around
        .iter()
        .filter_map(|b| {
            let saw = b.clear && b.dist <= sight;
            (saw || b.dist <= hearing).then_some((b.who, saw, b.dist))
        })
        .collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.total_cmp(&b.2)));
    found.into_iter().take(n).map(|(w, s, _)| (w, s)).collect()
}

/// Cherche un témoin à chaque crime que la police n'a pas vu.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn find_witnesses(
    mut commands: Commands,
    time: Res<Time>,
    mut cases: ResMut<Cases>,
    walks: Option<Res<WalkMap>>,
    look: report::PlayerLook,
    peds: Query<
        (Entity, &Transform, &Ped, Has<haunts::Settled>),
        (Without<Caller>, Without<OnBeat>, Without<scuffle::OnStage>),
    >,
    mut callers: Query<(Entity, &Transform, &mut Caller)>,
    mut rng: ResMut<GameRng>,
    mut notices: MessageWriter<Notice>,
) {
    let Some(walks) = walks else {
        cases.0.clear();
        return;
    };
    if cases.0.is_empty() {
        return;
    }
    let dt = time.delta_secs();
    let mut busy = callers.iter().count();
    let mut chosen: Vec<Entity> = Vec::new();
    cases.0.retain_mut(|case| {
        case.age += dt;
        if case.age < CASE_DELAY {
            return true;
        }
        // La voiture où il est monté juste après se voit aussi.
        let seen = Appearance {
            car: look.car().or(case.look.car),
            ..case.look
        };
        // La ligne de vue ne se calcule qu'à portée : elle coûte bien plus que la distance.
        let (sight, hearing) = report::witness_range(case.kind);
        let bystander = |who, at: &Transform| {
            let at = at.translation.xz();
            let dist = at.distance(case.pos);
            (dist <= sight.max(hearing)).then(|| Bystander {
                who,
                dist,
                clear: dist <= sight && walks.clear(at, case.pos),
            })
        };
        // Quelqu'un est déjà au téléphone : il le raconte aussi.
        let mut told = false;
        for (e, tf, mut caller) in &mut callers {
            let here: Vec<_> = bystander(e, tf).into_iter().collect();
            if let Some((_, saw)) = choose(case.kind, &here, 1).first() {
                caller.add(case, saw.then_some(seen));
                told = true;
            }
        }
        if told {
            return false;
        }
        let room = MAX_CALLERS.saturating_sub(busy);
        if room == 0 {
            case.age -= dt; // les autres ont le téléphone en main : l'affaire attend son tour
            return true;
        }
        // Un employé reste à son poste ; un client en terrasse, lui, peut appeler.
        let around: Vec<Bystander<Entity>> = peds
            .iter()
            .filter(|(e, _, ped, settled)| {
                ped.alive() && (*settled || !ped.posted()) && !chosen.contains(e)
            })
            .filter_map(|(e, tf, ..)| bystander(e, tf))
            .collect();
        let witnesses = choose(case.kind, &around, report::witnesses(case.kind).min(room));
        if witnesses.is_empty() {
            let over = case.age >= CASE_LIFE;
            if over && busy == 0 && report::worth_telling(case.kind) {
                notices.write(Notice("AUCUN TÉMOIN".into()));
                info!("{:?} : personne n'a rien vu", case.kind);
            }
            return !over;
        }
        for (who, saw) in witnesses {
            busy += 1;
            chosen.push(who);
            let held = peds
                .get(who)
                .is_ok_and(|(_, _, p, _)| matches!(p.state, State::Surrender { .. }));
            info!(
                "{:?} : un témoin appelle ({})",
                case.kind,
                if saw { "il l'a vu" } else { "il l'a entendu" }
            );
            commands.entity(who).insert(Caller {
                crimes: vec![case.kind],
                scene: case.pos,
                seen: saw.then_some(seen),
                dial: range(&mut rng, DIAL_RANGE),
                left: CALL_SECS,
                held,
            });
        }
        false
    });
}

/// L'appel avance ; tenu en joue ou à terre, le témoin se tait. Après une arrestation ou une mort,
/// plus personne n'appelle.
pub(super) fn make_calls(
    mut commands: Commands,
    time: Res<Time>,
    cinematic: Res<LifeCinematic>,
    mut cases: ResMut<Cases>,
    mut callers: Query<(Entity, &Transform, &mut Ped, &mut Caller)>,
    mut marks: ResMut<Callers>,
    mut calls: MessageWriter<WitnessCall>,
    mut notices: MessageWriter<Notice>,
) {
    let dt = time.delta_secs();
    let over = cinematic.0.outcome().is_some();
    if over {
        cases.0.clear();
    }
    marks.0.clear();
    for (e, tf, mut ped, mut caller) in &mut callers {
        let threatened = matches!(ped.state, State::Surrender { .. });
        let silenced = if !ped.alive() {
            Some("TÉMOIN RÉDUIT AU SILENCE")
        } else if threatened && !caller.held {
            Some("TÉMOIN INTIMIDÉ")
        } else {
            None
        };
        if over || silenced.is_some() {
            if let Some(why) = silenced.filter(|_| !over) {
                notices.write(Notice(why.into()));
                info!("{why} : {:?}", caller.crimes);
            }
            ped.calling = false;
            commands.entity(e).remove::<Caller>();
            continue;
        }
        caller.held &= threatened;
        if !threatened {
            if caller.dial > 0.0 {
                caller.dial -= dt;
            } else {
                caller.left -= dt;
                ped.calling = true;
                stop_to_phone(&mut ped, caller.left, caller.scene);
            }
        }
        if caller.left <= 0.0 {
            ped.calling = false;
            calls.write(WitnessCall {
                crimes: std::mem::take(&mut caller.crimes),
                pos: caller.scene,
                seen: caller.seen,
            });
            commands.entity(e).remove::<Caller>();
            continue;
        }
        marks.0.push(CallerMark {
            pos: tf.translation + Vec3::Y * MARK_HEIGHT,
            progress: caller.progress(),
        });
    }
}

/// S'il n'a rien à craindre là où il est, il s'arrête pour parler. En fuite, il court en
/// téléphonant ; assis à une terrasse, il reste assis.
fn stop_to_phone(ped: &mut Ped, left: f32, scene: Vec2) {
    let standing = match ped.state {
        State::Walk => true,
        State::Idle { act, .. } => matches!(act, Act::Free | Act::Talk),
        _ => false,
    };
    if standing {
        ped.state = State::Idle {
            left: left.max(0.1) + 1.0,
            act: Act::Phone,
            face: Some(scene),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn someone(who: u32, dist: f32, clear: bool) -> Bystander<u32> {
        Bystander { who, dist, clear }
    }

    #[test]
    fn who_saw_it_calls_before_who_heard_it() {
        let street = [
            someone(1, 6.0, false),
            someone(2, 25.0, true),
            someone(3, 12.0, true),
        ];
        let two = choose(CrimeKind::Shooting, &street, 2);
        assert_eq!(two, [(3, true), (2, true)]);
        let three = choose(CrimeKind::Shooting, &street, 3);
        assert_eq!(
            three[2],
            (1, false),
            "derrière un mur, il a entendu le coup"
        );
    }

    #[test]
    fn a_quiet_crime_behind_a_wall_has_no_witness() {
        let hidden = [someone(1, 10.0, false)];
        assert!(choose(CrimeKind::CarTheft, &hidden, 2).is_empty());
        let far = [someone(1, 80.0, true)];
        assert!(choose(CrimeKind::Murder, &far, 2).is_empty());
        assert!(choose(CrimeKind::Shooting, &far, 2).is_empty());
    }

    fn case(kind: CrimeKind) -> Case {
        Case {
            kind,
            pos: Vec2::ZERO,
            age: 0.0,
            look: Appearance::default(),
        }
    }

    fn caller() -> Caller {
        Caller {
            crimes: vec![CrimeKind::Shooting],
            scene: Vec2::ZERO,
            seen: None,
            dial: 0.0,
            left: 0.5,
            held: false,
        }
    }

    #[test]
    fn a_caller_tells_each_crime_once_and_keeps_what_was_seen() {
        let mut c = caller();
        c.add(&case(CrimeKind::Murder), Some(Appearance::default()));
        c.add(&case(CrimeKind::Murder), None);
        assert_eq!(c.crimes, [CrimeKind::Shooting, CrimeKind::Murder]);
        assert!(c.seen.is_some(), "ce qu'il a vu reste");
    }

    /// Monde minimal : un témoin au téléphone, dans l'état donné.
    fn world(state: State) -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<LifeCinematic>()
            .init_resource::<Cases>()
            .init_resource::<Callers>()
            .add_message::<WitnessCall>()
            .add_message::<Notice>()
            .add_systems(Update, make_calls);
        app.world_mut().spawn((
            Transform::default(),
            Ped::new(state, Vec2::ZERO, 0.0),
            caller(),
        ));
        app
    }

    fn run(app: &mut App, secs: f32) -> usize {
        let step = std::time::Duration::from_secs_f32(0.1);
        let mut calls = 0;
        for _ in 0..(secs / 0.1) as usize {
            app.world_mut().resource_mut::<Time>().advance_by(step);
            app.update();
            calls += app
                .world_mut()
                .resource_mut::<Messages<WitnessCall>>()
                .drain()
                .count();
        }
        calls
    }

    #[test]
    fn a_witness_left_alone_ends_the_call_once() {
        let mut app = world(State::Walk);
        assert_eq!(run(&mut app, 3.0), 1);
        assert!(app.world().resource::<Callers>().0.is_empty());
    }

    #[test]
    fn a_witness_on_the_ground_or_held_at_gunpoint_says_nothing() {
        for state in [
            State::Down { left: 20.0 },
            State::Surrender {
                from: Vec2::X,
                left: 5.0,
            },
        ] {
            let mut app = world(state);
            assert_eq!(run(&mut app, 3.0), 0, "{state:?}");
        }
    }
}
