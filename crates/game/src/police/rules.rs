//! Règles du niveau de recherche (`docs/PLAN.md` §2), sans Bevy : fonctions pures testées.

use crate::core::{CrimeKind, WantedLevel};

pub const MAX_STARS: u8 = 3;
/// En vue d'une police pendant la recherche : +1 étoile toutes les `ESCALATE_SECS` (cumulées).
pub const ESCALATE_SECS: f32 = 45.0;
/// Hors de vue pendant `DECAY_SECS_PER_STAR × étoiles` : -1 étoile.
pub const DECAY_SECS_PER_STAR: f32 = 15.0;

/// Niveau après un crime. Vol : 1 étoile au moins si l'alarme sonne ou si une police l'a vu
/// (ne s'ajoute pas à un niveau déjà atteint). Collision avec la police : 1 étoile, ou +1 si
/// déjà recherché.
pub fn apply_crime(
    state: WantedLevel,
    kind: CrimeKind,
    alarm: bool,
    police_saw: bool,
) -> WantedLevel {
    let stars = match kind {
        CrimeKind::CarTheft if alarm || police_saw => state.stars.max(1),
        CrimeKind::CarTheft => state.stars,
        CrimeKind::PoliceCollision => (state.stars + 1).min(MAX_STARS),
    };
    if stars > state.stars {
        // Le compte à rebours de décroissance repart du crime.
        WantedLevel {
            stars,
            seen_timer: 0.0,
            ..state
        }
    } else {
        state
    }
}

/// Avance le temps de `dt` secondes. `seen` : une police a le joueur en ligne de vue.
pub fn tick(state: WantedLevel, dt: f32, seen: bool) -> WantedLevel {
    if state.stars == 0 {
        return WantedLevel::default();
    }
    let mut s = state;
    if seen {
        s.seen_timer = 0.0;
        s.escalate_timer += dt;
        if s.escalate_timer >= ESCALATE_SECS {
            s.escalate_timer -= ESCALATE_SECS;
            s.stars = (s.stars + 1).min(MAX_STARS);
        }
    } else {
        s.seen_timer += dt;
        if s.seen_timer >= DECAY_SECS_PER_STAR * f32::from(s.stars) {
            s.seen_timer = 0.0;
            s.stars -= 1;
        }
    }
    if s.stars == 0 {
        WantedLevel::default()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(stars: u8) -> WantedLevel {
        WantedLevel {
            stars,
            ..Default::default()
        }
    }

    /// Fait avancer le temps par pas de 0,1 s.
    fn run(mut s: WantedLevel, secs: f32, seen: bool) -> WantedLevel {
        for _ in 0..(secs * 10.0).round() as u32 {
            s = tick(s, 0.1, seen);
        }
        s
    }

    #[test]
    fn theft_alone_is_unnoticed() {
        assert_eq!(apply_crime(at(0), CrimeKind::CarTheft, false, false), at(0));
    }

    #[test]
    fn theft_with_alarm_gives_one_star() {
        assert_eq!(
            apply_crime(at(0), CrimeKind::CarTheft, true, false).stars,
            1
        );
    }

    #[test]
    fn theft_seen_by_police_gives_one_star() {
        assert_eq!(
            apply_crime(at(0), CrimeKind::CarTheft, false, true).stars,
            1
        );
    }

    #[test]
    fn theft_does_not_stack() {
        assert_eq!(apply_crime(at(2), CrimeKind::CarTheft, true, true).stars, 2);
    }

    #[test]
    fn police_collision_adds_a_star_up_to_three() {
        let hit = |s| apply_crime(s, CrimeKind::PoliceCollision, false, false).stars;
        assert_eq!(hit(at(0)), 1);
        assert_eq!(hit(at(1)), 2);
        assert_eq!(hit(at(3)), 3);
    }

    #[test]
    fn crime_restarts_decay() {
        let s = WantedLevel {
            stars: 1,
            seen_timer: 14.0,
            escalate_timer: 0.0,
        };
        let s = apply_crime(s, CrimeKind::PoliceCollision, false, false);
        assert_eq!(s.seen_timer, 0.0);
    }

    #[test]
    fn seen_for_45_s_adds_a_star() {
        let s = run(at(1), 44.5, true);
        assert_eq!(s.stars, 1);
        let s = run(s, 1.0, true);
        assert_eq!(s.stars, 2);
        assert_eq!(run(at(3), 100.0, true).stars, 3);
    }

    #[test]
    fn seen_without_crime_does_nothing() {
        assert_eq!(run(at(0), 100.0, true), at(0));
    }

    #[test]
    fn decay_takes_15_s_per_star() {
        let s = run(at(2), 29.5, false);
        assert_eq!(s.stars, 2);
        let s = run(s, 1.0, false); // 30 s pour passer de 2 à 1
        assert_eq!(s.stars, 1);
        let s = run(s, 14.0, false);
        assert_eq!(s.stars, 1);
        let s = run(s, 1.5, false); // puis 15 s de 1 à 0
        assert_eq!(s, at(0));
    }

    #[test]
    fn being_seen_resets_decay() {
        let s = run(at(1), 14.0, false);
        let s = run(s, 0.1, true);
        assert_eq!(run(s, 14.0, false).stars, 1);
    }
}
