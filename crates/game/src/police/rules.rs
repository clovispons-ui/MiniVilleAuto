//! Règles de la police, sans Bevy : fonctions pures testées.
//!
//! **Les étoiles** montent par points. Chaque crime en rapporte selon sa gravité (`crime_heat`) ;
//! il en faut de plus en plus pour l'étoile suivante (`STAR_COST`), et deux étoiles sont toujours
//! séparées d'au moins `STAR_GAP` secondes. Un accrochage ou un coup de poing ne vaut donc plus
//! une étoile à lui seul.
//!
//! **La riposte** suit le niveau (`Response`) : voitures, agents, tireurs, barrages, hélicoptère.
//! À 1 étoile on veut menotter le joueur ; à 2, on ajoute le pistolet électrique et le plaquage ;
//! à 3 et plus, ou s'il sort une arme, les agents tirent.

use crate::core::{CrimeKind, WantedLevel};

pub const MAX_STARS: u8 = 5;
/// Points nécessaires pour passer de `n` à `n + 1` étoiles.
pub const STAR_COST: [f32; 5] = [60.0, 100.0, 150.0, 210.0, 280.0];
/// Temps minimal entre deux étoiles gagnées (s).
pub const STAR_GAP: f32 = 12.0;
/// Points gagnés par seconde en vue de la police, perdus par seconde une fois caché.
pub const HEAT_SEEN: f32 = 1.0;
pub const HEAT_LOSS: f32 = 3.0;
/// Un crime commis sous les yeux de la police pèse plus lourd.
pub const WITNESS_FACTOR: f32 = 1.4;
/// Temps hors de vue avant la première étoile perdue, puis avant chaque étoile suivante.
pub const DECAY_FIRST_SECS: f32 = 12.0;
pub const DECAY_NEXT_SECS: f32 = 8.0;
/// À moins de cette distance, la police ralentit pour éviter de percuter à 2 étoiles ou moins.
pub const NON_RAMMING_DIST: f32 = 10.0;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DecayPhase {
    first_decay_done: bool,
}

// --- Riposte selon le niveau ----------------------------------------------------------------

/// Ce que la police envoie à un niveau donné.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Response {
    /// Voitures en poursuite, et délai entre deux envois (s).
    pub cars: usize,
    pub car_every: f32,
    /// Agents à pied en même temps, et combien d'entre eux tirent à la fois.
    pub officers: usize,
    pub shooters: usize,
    /// Dégâts d'une balle, délai moyen entre deux tirs d'un agent (s), précision relative.
    pub damage: f32,
    pub fire_every: f32,
    pub accuracy: f32,
    pub roadblocks: usize,
    pub helicopter: bool,
    /// Unités d'élite : fusil d'assaut, casque et gilet lourd.
    pub elite: bool,
}

const RESPONSES: [Response; 6] = [
    Response {
        cars: 0,
        car_every: 5.0,
        officers: 0,
        shooters: 0,
        damage: 0.0,
        fire_every: 2.0,
        accuracy: 0.0,
        roadblocks: 0,
        helicopter: false,
        elite: false,
    },
    Response {
        cars: 2,
        car_every: 2.5,
        officers: 3,
        shooters: 1,
        damage: 6.0,
        fire_every: 1.5,
        accuracy: 0.8,
        roadblocks: 0,
        helicopter: false,
        elite: false,
    },
    Response {
        cars: 3,
        car_every: 2.0,
        officers: 5,
        shooters: 2,
        damage: 6.0,
        fire_every: 1.3,
        accuracy: 0.9,
        roadblocks: 0,
        helicopter: false,
        elite: false,
    },
    Response {
        cars: 5,
        car_every: 1.4,
        officers: 7,
        shooters: 3,
        damage: 7.0,
        fire_every: 1.1,
        accuracy: 1.0,
        roadblocks: 1,
        helicopter: false,
        elite: false,
    },
    Response {
        cars: 7,
        car_every: 1.0,
        officers: 9,
        shooters: 4,
        damage: 8.0,
        fire_every: 1.0,
        accuracy: 1.1,
        roadblocks: 2,
        helicopter: true,
        elite: false,
    },
    Response {
        cars: 9,
        car_every: 0.7,
        officers: 12,
        shooters: 5,
        damage: 9.0,
        fire_every: 0.85,
        accuracy: 1.25,
        roadblocks: 2,
        helicopter: true,
        elite: true,
    },
];

pub fn response(stars: u8) -> &'static Response {
    &RESPONSES[usize::from(stars.min(MAX_STARS))]
}

/// La force employée contre le joueur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Force {
    /// Courir après lui et le menotter.
    Cuff,
    /// Plus le pistolet électrique et le plaquage.
    Taser,
    /// Tirer.
    Gun,
}

/// `armed` : le joueur a menacé ou tiré il y a peu.
pub fn force(stars: u8, armed: bool) -> Force {
    match stars {
        _ if armed => Force::Gun,
        0..=1 => Force::Cuff,
        2 => Force::Taser,
        _ => Force::Gun,
    }
}

// --- Agents à pied --------------------------------------------------------------------------

/// Une voiture qui arrive à moins de `DISMOUNT_DIST` (m) d'un joueur à pied, ou arrêté au volant,
/// dépose ses agents dès qu'elle roule à moins de `DISMOUNT_SPEED` (m/s).
pub const DISMOUNT_DIST: f32 = 24.0;
pub const DISMOUNT_SPEED: f32 = 4.0;
pub const OFFICERS_PER_CAR: usize = 2;
/// Le joueur au volant sous cette vitesse (m/s) est considéré comme arrêté.
pub const CAR_STOPPED: f32 = 2.5;
/// Points de vie d'un agent (le pistolet du joueur en retire 12 par balle), élite comprise.
pub const OFFICER_HP: f32 = 40.0;
pub const ELITE_HP: f32 = 75.0;
/// Tir : portée (m), distance de combat (m) et délai de visée avant le premier tir (s).
pub const FIRE_RANGE: f32 = 32.0;
pub const STANDOFF: f32 = 10.0;
pub const AIM_DELAY: f32 = 0.7;
/// Précision : probabilité de toucher à bout portant, puis à `FIRE_RANGE`. Une cible qui court
/// (plus de `MOVING_SPEED` m/s) est touchée `MOVING_PENALTY` fois moins souvent.
pub const HIT_CHANCE_CLOSE: f32 = 0.5;
pub const HIT_CHANCE_FAR: f32 = 0.1;
pub const MOVING_SPEED: f32 = 3.0;
pub const MOVING_PENALTY: f32 = 0.55;
/// Une balle n'a jamais plus de chance de toucher que ça, même contre une cible immobile.
pub const MAX_HIT_CHANCE: f32 = 0.7;
/// Pistolet électrique : portée (m), recharge (s), chance de toucher, temps au sol (s).
pub const TASER_RANGE: f32 = 7.0;
pub const TASER_EVERY: f32 = 6.0;
pub const TASER_CHANCE: f32 = 0.55;
pub const TASER_STUN: f32 = 2.6;
/// Plaquage : distance (m), vitesse minimale du joueur (m/s) et temps au sol (s).
pub const TACKLE_DIST: f32 = 1.7;
pub const TACKLE_SPEED: f32 = 3.0;
pub const TACKLE_STUN: f32 = 1.9;
/// Une fois relevé, le joueur ne peut pas être remis à terre pendant ce temps (s).
pub const STUN_IMMUNITY: f32 = 4.5;
/// Matraque : dégâts et cadence (s), contre un joueur qui se débat à 2 étoiles ou plus.
pub const BATON_DAMAGE: f32 = 7.0;
pub const BATON_EVERY: f32 = 1.2;

/// Zone de recherche (rayon en m) : la dernière position connue du joueur, qui grandit tant que
/// la police ne le voit plus.
pub const SEARCH_RADIUS_MIN: f32 = 70.0;
pub const SEARCH_RADIUS_GROWTH: f32 = 2.0;
pub const SEARCH_RADIUS_MAX: f32 = 220.0;

/// Points de vie d'un agent apparaissant à ce niveau.
pub fn officer_hp(stars: u8) -> f32 {
    if response(stars).elite {
        ELITE_HP
    } else {
        OFFICER_HP
    }
}

/// Rayon (m) de la zone de recherche après `hidden_secs` secondes hors de vue.
pub fn search_radius(hidden_secs: f32) -> f32 {
    (SEARCH_RADIUS_MIN + SEARCH_RADIUS_GROWTH * hidden_secs).min(SEARCH_RADIUS_MAX)
}

/// Une voiture de police qui roule à `speed` à `dist` m du joueur doit-elle déposer ses agents ?
/// `stopped` : il est à pied ou arrêté au volant ; `officers` : agents déjà sur le terrain.
pub fn should_dismount(stars: u8, dist: f32, speed: f32, stopped: bool, officers: usize) -> bool {
    stars > 0
        && stopped
        && dist <= DISMOUNT_DIST
        && speed.abs() <= DISMOUNT_SPEED
        && officers < response(stars).officers
}

/// Probabilité qu'une balle touche une cible à `dist` m qui va à `speed` m/s ; `accuracy` : 1 pour
/// un tireur moyen.
pub fn hit_chance(dist: f32, speed: f32, accuracy: f32) -> f32 {
    let t = (dist / FIRE_RANGE).clamp(0.0, 1.0);
    let mut chance = HIT_CHANCE_CLOSE + (HIT_CHANCE_FAR - HIT_CHANCE_CLOSE) * t;
    if speed > MOVING_SPEED {
        chance *= MOVING_PENALTY;
    }
    (chance * accuracy).min(MAX_HIT_CHANCE)
}

/// Freinage compté pour l'approche (m/s²), et distance d'arrêt visée devant le joueur (m).
const APPROACH_BRAKING: f32 = 5.0;
const PARK_DIST: f32 = 8.0;

/// Plafond de vitesse en poursuite : en dessous de 3 étoiles, approche prudente du joueur.
pub fn chase_speed_cap(stars: u8, dist: f32, max_speed: f32) -> f32 {
    if stars >= 3 {
        max_speed
    } else {
        max_speed * ((dist / NON_RAMMING_DIST).clamp(0.0, 1.0))
    }
}

/// Vitesse (m/s) à laquelle s'approcher d'un joueur à pied ou arrêté, à `dist` m : celle qui
/// permet de s'arrêter à `PARK_DIST` de lui sans le renverser.
pub fn approach_cap(dist: f32) -> f32 {
    (2.0 * APPROACH_BRAKING * (dist - PARK_DIST).max(0.0)).sqrt() + 1.5
}

/// Place visée autour de la voiture du joueur par la voiture de police numéro `slot`, dans le
/// repère de sa cible : (vers l'avant, vers la droite), en mètres. À 3 étoiles et plus, la
/// première percute et les suivantes visent l'aile arrière ; en dessous, elles encadrent.
pub fn pursuit_slot(stars: u8, slot: usize) -> (f32, f32) {
    match (stars >= 3, slot % 4) {
        (_, 0) => (0.0, 0.0),
        (true, 1) => (-1.6, 1.2),
        (true, 2) => (-1.6, -1.2),
        (true, _) => (5.0, 0.0),
        (false, 1) => (1.0, 2.6),
        (false, 2) => (1.0, -2.6),
        (false, _) => (-7.0, 0.0),
    }
}

// --- Arrestation ----------------------------------------------------------------------------

/// Un agent tient le joueur à moins de cette distance (m) : de lui à pied, de la carrosserie s'il
/// est au volant.
pub const GRAB_DIST: f32 = 1.45;
pub const GRAB_CAR_DIST: f32 = 1.5;
/// Temps (s) qu'il faut à un agent seul pour menotter un joueur debout, ou pour le sortir d'une
/// voiture arrêtée. À terre ou mains en l'air, c'est `HELPLESS_FACTOR` fois plus rapide.
pub const CUFF_SECS: f32 = 1.8;
pub const PULL_SECS: f32 = 2.4;
pub const HELPLESS_FACTOR: f32 = 2.2;
/// Chaque agent de plus ajoute cette part de vitesse.
pub const HELP_SHARE: f32 = 0.5;
/// Lâché, le joueur se dégage en ce temps (s).
pub const RELEASE_SECS: f32 = 0.9;
/// Désarmé et immobile pendant ce temps (s) devant la police, le joueur se rend.
pub const SURRENDER_SECS: f32 = 2.0;

/// Avance la prise (0 : libre, 1 : arrêté) de `dt` secondes avec `hands` agents au contact.
pub fn grab_step(grab: f32, dt: f32, hands: usize, in_car: bool, helpless: bool) -> f32 {
    if hands == 0 {
        return (grab - dt / RELEASE_SECS).max(0.0);
    }
    let base = if in_car { PULL_SECS } else { CUFF_SECS };
    let help = 1.0 + HELP_SHARE * (hands - 1) as f32;
    let ease = if helpless && !in_car {
        HELPLESS_FACTOR
    } else {
        1.0
    };
    (grab + dt / base * help * ease).min(1.0)
}

/// Distance (m) entre `pos` et le rectangle d'une voiture (demi-dimensions `half`).
pub fn gap_to_car(pos: [f32; 2], car: [f32; 2], fwd: [f32; 2], half: [f32; 2]) -> f32 {
    let d = [pos[0] - car[0], pos[1] - car[1]];
    let along = (d[0] * fwd[0] + d[1] * fwd[1]).abs() - half[1];
    let side = (d[1] * fwd[0] - d[0] * fwd[1]).abs() - half[0];
    along.max(0.0).hypot(side.max(0.0))
}

// --- Étoiles --------------------------------------------------------------------------------

/// Points d'un crime et étoiles qu'il vaut d'office (`0` : aucune).
fn crime_heat(kind: CrimeKind, alarm: bool, police_saw: bool) -> (f32, u8) {
    match kind {
        CrimeKind::CarTheft => (10.0, u8::from(alarm || police_saw)),
        CrimeKind::PoliceCollision => (40.0, u8::from(police_saw)),
        CrimeKind::CarJack => (45.0, 1),
        CrimeKind::RunOver => (55.0, 1),
        CrimeKind::Assault => (32.0, u8::from(police_saw)),
        CrimeKind::Shooting => (14.0, 1),
        CrimeKind::Murder => (75.0, 1),
        CrimeKind::OfficerHit => (30.0, 2),
        CrimeKind::OfficerDown => (110.0, 2),
    }
}

/// Un crime du même type ne compte qu'une fois pendant ce temps (s) : une rafale ou une voiture
/// qui rebondit restent un seul fait.
pub fn crime_cooldown(kind: CrimeKind) -> f32 {
    match kind {
        CrimeKind::PoliceCollision => 4.0,
        CrimeKind::Shooting => 1.5,
        CrimeKind::Assault | CrimeKind::OfficerHit => 0.8,
        _ => 0.0,
    }
}

/// Donne l'étoile suivante si les points et le délai le permettent.
fn promote(mut s: WantedLevel) -> WantedLevel {
    let Some(&cost) = STAR_COST.get(usize::from(s.stars)) else {
        s.heat = 0.0;
        return s; // déjà au maximum
    };
    if s.heat < cost {
        return s;
    }
    if s.stars > 0 && s.since_star < STAR_GAP {
        s.heat = cost; // l'étoile viendra à la fin du délai
        return s;
    }
    WantedLevel {
        stars: s.stars + 1,
        ..Default::default()
    }
}

/// Niveau après un crime. `police_saw` : un agent ou une voiture de police a vu la scène.
pub fn apply_crime(
    state: WantedLevel,
    kind: CrimeKind,
    alarm: bool,
    police_saw: bool,
) -> WantedLevel {
    let (points, floor) = crime_heat(kind, alarm, police_saw);
    if state.stars < floor {
        return WantedLevel {
            stars: floor,
            ..Default::default()
        };
    }
    // Un vol de voiture discret ne regarde personne.
    if kind == CrimeKind::CarTheft && floor == 0 {
        return state;
    }
    let weight = if police_saw { WITNESS_FACTOR } else { 1.0 };
    let mut s = state;
    s.heat += points * weight;
    if police_saw && s.stars > 0 {
        s.seen_timer = 0.0;
    }
    promote(s)
}

/// Avance le temps de `dt` secondes. `seen` : une police a le joueur en ligne de vue.
pub fn tick(state: WantedLevel, dt: f32, seen: bool, decay: &mut DecayPhase) -> WantedLevel {
    let mut s = state;
    if s.stars == 0 {
        *decay = DecayPhase::default();
        return WantedLevel {
            heat: (s.heat - HEAT_LOSS * dt).max(0.0),
            ..Default::default()
        };
    }
    s.since_star += dt.max(0.0);
    if seen {
        s.seen_timer = 0.0;
        *decay = DecayPhase::default();
        s.heat += HEAT_SEEN * dt;
        return promote(s);
    }
    s.heat = (s.heat - HEAT_LOSS * dt).max(0.0);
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

    fn crime(s: WantedLevel, kind: CrimeKind) -> WantedLevel {
        apply_crime(s, kind, false, false)
    }

    #[test]
    fn each_star_sends_more_of_everything() {
        for stars in 1..=MAX_STARS {
            let (less, more) = (response(stars - 1), response(stars));
            assert!(more.cars > less.cars, "voitures à {stars} étoiles");
            assert!(more.officers > less.officers, "agents à {stars} étoiles");
            assert!(more.shooters > less.shooters);
            assert!(more.damage >= less.damage);
            assert!(more.car_every < less.car_every);
            assert!(more.fire_every < less.fire_every);
            assert!(more.roadblocks >= less.roadblocks);
        }
        assert_eq!(response(9), response(MAX_STARS), "borné");
        assert!(response(4).helicopter && !response(3).helicopter);
        assert!(response(5).elite && !response(4).elite);
        assert!(officer_hp(5) > officer_hp(4));
    }

    #[test]
    fn force_follows_the_level_and_the_threat() {
        assert_eq!(force(1, false), Force::Cuff);
        assert_eq!(force(2, false), Force::Taser);
        assert_eq!(force(3, false), Force::Gun);
        assert_eq!(force(1, true), Force::Gun, "arme sortie");
    }

    #[test]
    fn officers_get_out_near_a_stopped_player_within_the_cap() {
        assert!(should_dismount(1, 20.0, 1.0, true, 0), "dès 1 étoile");
        assert!(!should_dismount(0, 20.0, 1.0, true, 0));
        assert!(!should_dismount(1, 60.0, 1.0, true, 0), "trop loin");
        assert!(!should_dismount(1, 20.0, 12.0, true, 0), "en marche");
        assert!(!should_dismount(1, 20.0, 1.0, false, 0), "il roule");
        assert!(!should_dismount(1, 20.0, 1.0, true, response(1).officers));
    }

    #[test]
    fn accuracy_drops_with_distance_and_against_a_runner() {
        assert_eq!(hit_chance(0.0, 0.0, 1.0), HIT_CHANCE_CLOSE);
        assert!((hit_chance(FIRE_RANGE * 3.0, 0.0, 1.0) - HIT_CHANCE_FAR).abs() < 1e-6);
        assert!(hit_chance(10.0, 8.0, 1.0) < hit_chance(10.0, 0.0, 1.0));
        assert!(hit_chance(10.0, 0.0, 1.25) > hit_chance(10.0, 0.0, 1.0));
        assert!(hit_chance(0.0, 0.0, 9.0) <= MAX_HIT_CHANCE);
    }

    /// Le joueur qui court survit plusieurs secondes à tous les tireurs d'un niveau, mais pas
    /// indéfiniment.
    #[test]
    fn gunfire_is_dangerous_but_not_instant_death() {
        for stars in 3..=MAX_STARS {
            let r = response(stars);
            let dps =
                r.shooters as f32 * hit_chance(STANDOFF, 6.0, r.accuracy) * r.damage / r.fire_every;
            let secs = 100.0 / dps;
            assert!((5.0..35.0).contains(&secs), "{stars} étoiles : {secs:.1} s");
        }
    }

    // --- Étoiles ---

    #[test]
    fn small_offences_need_several_repeats() {
        let s = crime(at(0), CrimeKind::Assault);
        assert_eq!(s.stars, 0, "un coup de poing sans témoin");
        assert_eq!(crime(s, CrimeKind::Assault).stars, 1);
        assert_eq!(
            apply_crime(at(0), CrimeKind::Assault, false, true).stars,
            1,
            "devant la police"
        );
    }

    /// Le défaut d'origine : trois accrochages avec la police donnaient trois étoiles.
    #[test]
    fn bumping_police_cars_does_not_stack_stars() {
        let mut s = at(1);
        for _ in 0..3 {
            s = apply_crime(s, CrimeKind::PoliceCollision, false, true);
            s = run(s, crime_cooldown(CrimeKind::PoliceCollision), true);
        }
        assert!(s.stars <= 2, "{} étoiles en 12 s", s.stars);
    }

    #[test]
    fn two_stars_never_come_back_to_back() {
        let mut s = at(1);
        for _ in 0..10 {
            s = crime(s, CrimeKind::Murder);
        }
        assert_eq!(s.stars, 1, "délai pas écoulé");
        let s = run(s, STAR_GAP + 0.2, true);
        assert_eq!(s.stars, 2, "l'étoile en attente arrive");
        assert!(s.heat < 5.0, "les points repartent de zéro");
    }

    #[test]
    fn attacking_an_officer_is_worth_two_stars_at_once() {
        assert_eq!(crime(at(0), CrimeKind::OfficerHit).stars, 2);
        assert_eq!(crime(at(0), CrimeKind::OfficerDown).stars, 2);
        assert_eq!(crime(at(4), CrimeKind::OfficerDown).stars, 4);
    }

    #[test]
    fn quiet_theft_is_unnoticed_but_an_alarm_or_a_witness_is_not() {
        assert_eq!(crime(at(0), CrimeKind::CarTheft), at(0));
        assert_eq!(crime(at(3), CrimeKind::CarTheft), at(3));
        assert_eq!(
            apply_crime(at(0), CrimeKind::CarTheft, true, false).stars,
            1
        );
        assert_eq!(
            apply_crime(at(0), CrimeKind::CarTheft, false, true).stars,
            1
        );
        assert_eq!(apply_crime(at(2), CrimeKind::CarTheft, true, true).stars, 2);
    }

    #[test]
    fn violent_crimes_are_worth_one_star() {
        for kind in [
            CrimeKind::CarJack,
            CrimeKind::RunOver,
            CrimeKind::Murder,
            CrimeKind::Shooting,
        ] {
            assert_eq!(crime(at(0), kind).stars, 1, "{kind:?}");
            assert_eq!(crime(at(2), kind).stars, 2, "{kind:?}");
        }
    }

    #[test]
    fn staying_in_sight_adds_stars_slowly() {
        let s = run(at(1), STAR_COST[1] - 2.0, true);
        assert_eq!(s.stars, 1);
        assert_eq!(run(s, 4.0, true).stars, 2);
        assert_eq!(run(at(1), 2_000.0, true).stars, MAX_STARS, "plafond");
        assert_eq!(run(at(0), 100.0, true), at(0), "sans crime, rien");
    }

    #[test]
    fn decay_waits_then_drops_star_by_star() {
        let s = run(at(2), DECAY_FIRST_SECS - 0.5, false);
        assert_eq!(s.stars, 2);
        assert_eq!(run(at(2), DECAY_FIRST_SECS + 0.5, false).stars, 1);
        let all = DECAY_FIRST_SECS + DECAY_NEXT_SECS + 0.5;
        assert_eq!(run(at(2), all, false), at(0));
    }

    #[test]
    fn being_seen_resets_decay_and_large_steps_keep_the_rest() {
        let s = run(at(1), DECAY_FIRST_SECS - 1.0, false);
        let s = run(s, 0.1, true);
        assert_eq!(run(s, DECAY_FIRST_SECS - 1.0, false).stars, 1);
        let mut decay = DecayPhase::default();
        let s = tick(
            at(5),
            DECAY_FIRST_SECS + 2.0 * DECAY_NEXT_SECS,
            false,
            &mut decay,
        );
        assert_eq!((s.stars, s.seen_timer), (2, 0.0));
    }

    // --- Arrestation ---

    /// Temps (s) pour arrêter avec `hands` agents.
    fn arrest_time(hands: usize, in_car: bool, helpless: bool) -> f32 {
        let (mut grab, mut t) = (0.0, 0.0);
        while grab < 1.0 && t < 60.0 {
            grab = grab_step(grab, 0.01, hands, in_car, helpless);
            t += 0.01;
        }
        t
    }

    #[test]
    fn cuffing_takes_time_and_more_officers_are_faster() {
        assert!((arrest_time(1, false, false) - CUFF_SECS).abs() < 0.05);
        assert!(arrest_time(2, false, false) < CUFF_SECS * 0.75);
        assert!(arrest_time(1, false, true) < CUFF_SECS / 2.0, "à terre");
        assert!((arrest_time(1, true, true) - PULL_SECS).abs() < 0.05);
        assert!(arrest_time(0, false, true) > 50.0, "personne au contact");
    }

    #[test]
    fn breaking_contact_frees_the_player() {
        let grab = grab_step(0.0, 1.0, 1, false, false);
        assert!(grab > 0.4);
        assert_eq!(grab_step(grab, RELEASE_SECS, 0, false, false), 0.0);
    }

    #[test]
    fn gap_to_car_is_measured_from_the_bodywork() {
        let gap = |p| gap_to_car(p, [0.0, 0.0], [0.0, -1.0], [0.9, 2.2]);
        assert_eq!(gap([0.0, 0.0]), 0.0);
        assert!((gap([1.9, 0.0]) - 1.0).abs() < 1e-5, "côté");
        assert!((gap([0.0, 3.2]) - 1.0).abs() < 1e-5, "arrière");
    }

    #[test]
    fn pursuit_is_cautious_until_three_stars() {
        assert!(chase_speed_cap(2, 5.0, 20.0) < 20.0);
        assert_eq!(chase_speed_cap(3, 5.0, 20.0), 20.0);
        // Les voitures ne visent pas toutes le même point.
        for stars in [1, 3] {
            let slots: Vec<_> = (0..4).map(|k| pursuit_slot(stars, k)).collect();
            for (i, a) in slots.iter().enumerate() {
                assert!(slots[i + 1..].iter().all(|b| a != b));
            }
        }
    }

    #[test]
    fn search_zone_grows_while_hidden_and_stops_at_the_max() {
        assert_eq!(search_radius(0.0), SEARCH_RADIUS_MIN);
        assert!(search_radius(30.0) > search_radius(10.0));
        assert_eq!(search_radius(10_000.0), SEARCH_RADIUS_MAX);
    }

    #[test]
    fn a_car_can_stop_before_a_player_on_foot() {
        // Freinage à 5 m/s² en suivant le plafond : elle s'arrête sans atteindre le joueur.
        let (mut dist, mut v, dt) = (60.0_f32, 22.0_f32, 1.0 / 60.0);
        for _ in 0..1200 {
            v = v.min(approach_cap(dist)).max(0.0);
            dist -= v * dt;
            if dist < PARK_DIST {
                break;
            }
        }
        assert!(v < 3.0, "encore {v} m/s à {dist} m");
        assert!(approach_cap(80.0) > 25.0, "rapide de loin");
    }
}
