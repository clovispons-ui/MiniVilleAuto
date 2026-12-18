//! Règles du niveau de recherche (`docs/PLAN.md` §2), sans Bevy : fonctions pures testées.

use crate::core::{CrimeKind, WantedLevel};

pub const MAX_STARS: u8 = 3;
/// En vue d'une police pendant la recherche : +1 étoile toutes les `ESCALATE_SECS` (cumulées).
pub const ESCALATE_SECS: f32 = 45.0;
/// Hors de vue pendant `DECAY_SECS_PER_STAR × étoiles` : -1 étoile.
pub const DECAY_SECS_PER_STAR: f32 = 15.0;

/// Arrestation en voiture : roule à moins de `ARREST_CAR_SPEED` (m/s) avec une police à moins de
/// `ARREST_CAR_DIST` (m) pendant `ARREST_CAR_SECS` (s). À pied : une police à moins de
/// `ARREST_FOOT_DIST` (m).
pub const ARREST_CAR_SPEED: f32 = 2.0;
pub const ARREST_CAR_DIST: f32 = 5.0;
pub const ARREST_CAR_SECS: f32 = 2.0;
pub const ARREST_FOOT_DIST: f32 = 4.0;

/// Avance le compteur d'arrestation de `dt`. `car_speed` : vitesse de la voiture conduite, `None`
/// à pied ; `cop_dist` : distance à la police la plus proche. Renvoie `(compteur, arrêté)`.
pub fn arrest_step(timer: f32, dt: f32, car_speed: Option<f32>, cop_dist: f32) -> (f32, bool) {
    match car_speed {
        None => (0.0, cop_dist < ARREST_FOOT_DIST),
        Some(v) if v < ARREST_CAR_SPEED && cop_dist < ARREST_CAR_DIST => {
            let t = timer + dt;
            (t, t >= ARREST_CAR_SECS)
        }
        Some(_) => (0.0, false),
    }
}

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
        // Un car-jacking est violent et vu de tous : toujours 1 étoile au moins.
        CrimeKind::CarJack => state.stars.max(1),
        // Renverser un piéton : 1 étoile, et la 2e si on est déjà recherché.
        CrimeKind::RunOver => (state.stars + 1).clamp(1, 2).max(state.stars),
        // Frapper un piéton : 1 étoile au moins, sans escalade.
        CrimeKind::Assault => state.stars.max(1),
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

    /// Fait avancer le compteur d'arrestation par pas de 0,1 s ; vrai si arrêté.
    fn arrest_after(secs: f32, car_speed: Option<f32>, cop_dist: f32) -> bool {
        let mut t = 0.0;
        (0..(secs * 10.0).round() as u32).any(|_| {
            let (next, busted) = arrest_step(t, 0.1, car_speed, cop_dist);
            t = next;
            busted
        })
    }

    #[test]
    fn assault_gives_one_star_without_escalating() {
        let stars = |s| apply_crime(at(s), CrimeKind::Assault, false, false).stars;
        assert_eq!(stars(0), 1);
        assert_eq!(stars(2), 2);
    }

    #[test]
    fn arrest_in_car_needs_2_s_slow_and_close() {
        assert!(!arrest_after(1.8, Some(1.0), 4.0));
        assert!(arrest_after(2.1, Some(1.0), 4.0));
        assert!(!arrest_after(10.0, Some(3.0), 4.0), "roule trop vite");
        assert!(!arrest_after(10.0, Some(1.0), 6.0), "police trop loin");
    }

    #[test]
    fn arrest_timer_restarts_when_player_escapes() {
        let (t, _) = arrest_step(1.9, 0.1, Some(5.0), 3.0);
        assert_eq!(t, 0.0);
        assert!(!arrest_step(t, 0.1, Some(0.0), 3.0).1);
    }

    #[test]
    fn arrest_on_foot_is_immediate_within_4_m() {
        assert!(arrest_step(0.0, 0.016, None, 3.9).1);
        assert!(!arrest_step(0.0, 0.016, None, 4.1).1);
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
    fn car_jack_always_gives_at_least_one_star() {
        assert_eq!(
            apply_crime(at(0), CrimeKind::CarJack, false, false).stars,
            1
        );
        assert_eq!(
            apply_crime(at(2), CrimeKind::CarJack, false, false).stars,
            2
        );
    }

    #[test]
    fn running_over_a_pedestrian_gives_one_then_two_stars() {
        let stars = |s| apply_crime(at(s), CrimeKind::RunOver, false, false).stars;
        assert_eq!((stars(0), stars(1), stars(2), stars(3)), (1, 2, 2, 3));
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
