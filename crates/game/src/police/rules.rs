//! Règles du niveau de recherche (`docs/PLAN.md` §2), sans Bevy : fonctions pures testées.

use crate::core::{CrimeKind, WantedLevel};

pub const MAX_STARS: u8 = 5;
/// En vue d'une police pendant la recherche : +1 étoile toutes les `ESCALATE_SECS` (cumulées).
pub const ESCALATE_SECS: f32 = 45.0;
/// Temps hors de vue avant la première étoile perdue, puis avant chaque étoile suivante.
pub const DECAY_FIRST_SECS: f32 = 9.0;
pub const DECAY_NEXT_SECS: f32 = 6.0;
/// À moins de cette distance, la police ralentit pour éviter de percuter à 2 étoiles ou moins.
pub const NON_RAMMING_DIST: f32 = 10.0;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DecayPhase {
    first_decay_done: bool,
}

/// Arrestation en voiture : roule à moins de `ARREST_CAR_SPEED` (m/s) avec une police à moins de
/// `ARREST_CAR_DIST` (m) pendant `ARREST_CAR_SECS` (s). À pied : une police à moins de
/// `ARREST_FOOT_DIST` (m).
pub const ARREST_CAR_SPEED: f32 = 2.0;
pub const ARREST_CAR_DIST: f32 = 5.0;
pub const ARREST_CAR_SECS: f32 = 2.0;
pub const ARREST_FOOT_DIST: f32 = 4.0;

/// Agents à pied (P43). À `DISMOUNT_STARS` étoiles ou plus, une voiture de police qui arrive à
/// moins de `DISMOUNT_DIST` (m) du joueur dépose `OFFICERS_PER_CAR` agents, dans la limite de
/// `MAX_OFFICERS` agents en même temps.
pub const DISMOUNT_STARS: u8 = 3;
/// Niveaux où apparaissent les barrages, l'hélicoptère et les unités d'élite (P44).
pub const ROADBLOCK_STARS: u8 = 3;
pub const HELI_STARS: u8 = 4;
pub const ELITE_STARS: u8 = 5;
pub const DISMOUNT_DIST: f32 = 35.0;
pub const OFFICERS_PER_CAR: usize = 2;
pub const MAX_OFFICERS: usize = 4;
/// À 5 étoiles, deux agents de plus sur le terrain.
pub const MAX_OFFICERS_ELITE: usize = 6;
/// Un agent a `OFFICER_HP` points de vie (le pistolet du joueur en retire 12 par balle).
pub const OFFICER_HP: f32 = 40.0;
/// Tir : portée (m), distance à laquelle l'agent cesse d'avancer (m), cadence (s entre deux
/// tirs), délai de visée avant le premier tir (s) et dégâts d'une balle qui touche.
pub const FIRE_RANGE: f32 = 32.0;
pub const STANDOFF: f32 = 12.0;
pub const FIRE_INTERVAL: f32 = 1.1;
pub const AIM_DELAY: f32 = 0.7;
pub const OFFICER_DAMAGE: f32 = 7.0;
/// Précision : probabilité de toucher à bout portant, puis à `FIRE_RANGE`. Une cible qui court
/// (plus de `MOVING_SPEED` m/s) est touchée `MOVING_PENALTY` fois moins souvent.
pub const HIT_CHANCE_CLOSE: f32 = 0.5;
pub const HIT_CHANCE_FAR: f32 = 0.1;
pub const MOVING_SPEED: f32 = 3.0;
pub const MOVING_PENALTY: f32 = 0.6;
/// Unités d'élite : plus de vie (×), plus de précision (×) et cadence plus rapide (×).
pub const ELITE_HP_FACTOR: f32 = 1.75;
pub const ELITE_ACCURACY: f32 = 1.25;
pub const ELITE_RATE: f32 = 0.85;
/// Une balle n'a jamais plus de chance de toucher que ça, même contre une cible immobile.
pub const MAX_HIT_CHANCE: f32 = 0.85;

/// Zone de recherche (rayon en m) : la dernière position connue du joueur, qui grandit tant que
/// la police ne le voit plus.
pub const SEARCH_RADIUS_MIN: f32 = 70.0;
pub const SEARCH_RADIUS_GROWTH: f32 = 2.0;
pub const SEARCH_RADIUS_MAX: f32 = 220.0;

/// Agents d'élite à ce niveau ?
pub fn elite(stars: u8) -> bool {
    stars >= ELITE_STARS
}

/// Nombre de barrages voulus sur la route du joueur : un à 3 étoiles, deux au-delà.
pub fn roadblocks_wanted(stars: u8) -> usize {
    match stars {
        0..ROADBLOCK_STARS => 0,
        ROADBLOCK_STARS => 1,
        _ => 2,
    }
}

/// L'hélicoptère est en l'air à partir de `HELI_STARS`.
pub fn helicopter_wanted(stars: u8) -> bool {
    stars >= HELI_STARS
}

/// Plafond d'agents à pied selon le niveau.
pub fn max_officers(stars: u8) -> usize {
    if elite(stars) {
        MAX_OFFICERS_ELITE
    } else {
        MAX_OFFICERS
    }
}

/// Points de vie d'un agent apparaissant à ce niveau.
pub fn officer_hp(stars: u8) -> f32 {
    if elite(stars) {
        OFFICER_HP * ELITE_HP_FACTOR
    } else {
        OFFICER_HP
    }
}

/// Rayon (m) de la zone de recherche après `hidden_secs` secondes hors de vue.
pub fn search_radius(hidden_secs: f32) -> f32 {
    (SEARCH_RADIUS_MIN + SEARCH_RADIUS_GROWTH * hidden_secs).min(SEARCH_RADIUS_MAX)
}

/// Une voiture de police à `dist` m du joueur doit-elle déposer ses agents ? `officers` : agents
/// déjà sur le terrain.
pub fn should_dismount(stars: u8, dist: f32, officers: usize) -> bool {
    stars >= DISMOUNT_STARS
        && dist <= DISMOUNT_DIST
        && officers + OFFICERS_PER_CAR <= max_officers(stars)
}

/// Probabilité qu'une balle d'agent touche une cible à `dist` m qui va à `speed` m/s, quand le
/// joueur a `stars` étoiles (les unités d'élite visent mieux).
pub fn hit_chance(dist: f32, speed: f32, stars: u8) -> f32 {
    let t = (dist / FIRE_RANGE).clamp(0.0, 1.0);
    let mut chance = HIT_CHANCE_CLOSE + (HIT_CHANCE_FAR - HIT_CHANCE_CLOSE) * t;
    if speed > MOVING_SPEED {
        chance *= MOVING_PENALTY;
    }
    if elite(stars) {
        chance *= ELITE_ACCURACY;
    }
    chance.min(MAX_HIT_CHANCE)
}

/// Temps entre deux tirs d'un agent.
pub fn fire_interval(stars: u8) -> f32 {
    if elite(stars) {
        FIRE_INTERVAL * ELITE_RATE
    } else {
        FIRE_INTERVAL
    }
}

/// Plafond de vitesse en poursuite : en dessous de 3 étoiles, approche prudente du joueur.
pub fn chase_speed_cap(stars: u8, dist: f32, max_speed: f32) -> f32 {
    if stars >= 3 {
        max_speed
    } else {
        max_speed * ((dist / NON_RAMMING_DIST).clamp(0.0, 1.0))
    }
}

/// Position visée par un tir anticipé.
pub fn lead_target(target: [f32; 2], velocity: [f32; 2], lead_secs: f32) -> [f32; 2] {
    [
        target[0] + velocity[0] * lead_secs.max(0.0),
        target[1] + velocity[1] * lead_secs.max(0.0),
    ]
}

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
pub fn tick(state: WantedLevel, dt: f32, seen: bool, decay: &mut DecayPhase) -> WantedLevel {
    if state.stars == 0 {
        *decay = DecayPhase::default();
        return WantedLevel::default();
    }
    let mut s = state;
    if seen {
        s.seen_timer = 0.0;
        *decay = DecayPhase::default();
        s.escalate_timer += dt;
        if s.escalate_timer >= ESCALATE_SECS {
            s.escalate_timer -= ESCALATE_SECS;
            s.stars = (s.stars + 1).min(MAX_STARS);
        }
    } else {
        s.seen_timer += dt.max(0.0);
        while s.stars > 0 {
            let threshold = if decay.first_decay_done {
                DECAY_NEXT_SECS
            } else {
                DECAY_FIRST_SECS
            };
            if s.seen_timer < threshold {
                break;
            }
            s.seen_timer -= threshold;
            s.stars -= 1;
            decay.first_decay_done = true;
        }
    }
    if s.stars == 0 {
        *decay = DecayPhase::default();
        WantedLevel::default()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn officers_get_out_only_at_high_level_and_close_by_and_within_the_cap() {
        assert!(should_dismount(3, 20.0, 0));
        assert!(!should_dismount(2, 20.0, 0), "pas assez d'étoiles");
        assert!(!should_dismount(3, 80.0, 0), "trop loin");
        assert!(should_dismount(3, 20.0, MAX_OFFICERS - OFFICERS_PER_CAR));
        assert!(
            !should_dismount(3, 20.0, MAX_OFFICERS - 1),
            "plafond d'agents"
        );
    }

    #[test]
    fn accuracy_drops_with_distance_and_against_a_runner() {
        assert_eq!(hit_chance(0.0, 0.0, 3), HIT_CHANCE_CLOSE);
        assert!((hit_chance(FIRE_RANGE, 0.0, 3) - HIT_CHANCE_FAR).abs() < 1e-6);
        assert!((hit_chance(FIRE_RANGE * 3.0, 0.0, 3) - HIT_CHANCE_FAR).abs() < 1e-6);
        assert!(hit_chance(10.0, 8.0, 3) < hit_chance(10.0, 0.0, 3));
        assert!(hit_chance(10.0, 0.0, 3) > hit_chance(25.0, 0.0, 3));
    }

    fn at(stars: u8) -> WantedLevel {
        WantedLevel {
            stars,
            ..Default::default()
        }
    }

    /// Fait avancer le temps par pas de 0,1 s.
    fn run(mut s: WantedLevel, secs: f32, seen: bool) -> WantedLevel {
        let mut decay = DecayPhase::default();
        for _ in 0..(secs * 10.0).round() as u32 {
            s = tick(s, 0.1, seen, &mut decay);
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
    fn police_collision_adds_a_star_up_to_the_max() {
        let hit = |s| apply_crime(s, CrimeKind::PoliceCollision, false, false).stars;
        assert_eq!(hit(at(0)), 1);
        assert_eq!(hit(at(1)), 2);
        assert_eq!(hit(at(3)), 4);
        assert_eq!(hit(at(MAX_STARS)), MAX_STARS);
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
        assert_eq!(run(at(3), 100.0, true).stars, MAX_STARS);
    }

    #[test]
    fn seen_without_crime_does_nothing() {
        assert_eq!(run(at(0), 100.0, true), at(0));
    }

    #[test]
    fn decay_waits_nine_seconds_then_six_seconds_per_star() {
        let mut s = at(2);
        let mut decay = DecayPhase::default();
        for _ in 0..89 {
            s = tick(s, 0.1, false, &mut decay);
        }
        assert_eq!(s.stars, 2);
        s = tick(s, 0.2, false, &mut decay);
        assert_eq!(s.stars, 1);
        for _ in 0..59 {
            s = tick(s, 0.1, false, &mut decay);
        }
        assert_eq!(s.stars, 1);
        s = tick(s, 0.2, false, &mut decay);
        assert_eq!(s, at(0));
    }

    #[test]
    fn being_seen_resets_decay() {
        let s = run(at(1), 8.0, false);
        let s = run(s, 0.1, true);
        assert_eq!(run(s, 8.9, false).stars, 1);
    }

    #[test]
    fn five_stars_are_reachable_and_capped() {
        assert_eq!(MAX_STARS, 5);
        let mut s = WantedLevel {
            stars: 4,
            ..Default::default()
        };
        let mut decay = DecayPhase::default();
        s = tick(s, ESCALATE_SECS, true, &mut decay);
        assert_eq!(s.stars, 5);
        s = tick(s, ESCALATE_SECS, true, &mut decay);
        assert_eq!(s.stars, 5, "pas de 6e étoile");
        let hit = apply_crime(s, CrimeKind::PoliceCollision, false, true);
        assert_eq!(hit.stars, 5);
    }

    #[test]
    fn large_hidden_steps_keep_the_remaining_decay_time() {
        let mut s = WantedLevel {
            stars: 5,
            ..Default::default()
        };
        let mut decay = DecayPhase::default();
        s = tick(s, 9.0 + 6.0 * 2.0, false, &mut decay);
        assert_eq!(s.stars, 2);
        assert_eq!(s.seen_timer, 0.0);
    }

    #[test]
    fn pursuit_is_cautious_until_three_stars_and_shots_lead_motion() {
        assert!(chase_speed_cap(2, 5.0, 20.0) < 20.0);
        assert_eq!(chase_speed_cap(3, 5.0, 20.0), 20.0);
        assert_eq!(lead_target([0.0, 0.0], [1.0, 0.0], 0.5), [0.5, 0.0]);
    }

    #[test]
    fn escalation_content_follows_the_level() {
        assert_eq!(roadblocks_wanted(2), 0);
        assert_eq!(roadblocks_wanted(3), 1);
        assert_eq!(roadblocks_wanted(5), 2);
        assert!(!helicopter_wanted(3));
        assert!(helicopter_wanted(4));
        assert!(!elite(4) && elite(5));
        assert_eq!(max_officers(4), MAX_OFFICERS);
        assert_eq!(max_officers(5), MAX_OFFICERS_ELITE);
        assert!(officer_hp(5) > officer_hp(4));
        assert!(hit_chance(5.0, 0.0, 5) > hit_chance(5.0, 0.0, 4));
        assert!(hit_chance(0.0, 0.0, 5) <= MAX_HIT_CHANCE);
        assert!(fire_interval(5) < fire_interval(4));
    }

    #[test]
    fn search_zone_grows_while_hidden_and_stops_at_the_max() {
        assert_eq!(search_radius(0.0), SEARCH_RADIUS_MIN);
        assert!(search_radius(30.0) > search_radius(10.0));
        assert_eq!(search_radius(10_000.0), SEARCH_RADIUS_MAX);
    }
}
