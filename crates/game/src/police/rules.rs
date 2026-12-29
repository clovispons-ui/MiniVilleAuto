//! Règles de la police, sans Bevy : fonctions pures testées. Le modèle suit GTA (V et VI).
//!
//! **Les étoiles** ne montent qu'avec de nouveaux crimes, jamais parce que la police vous suit.
//! Chaque crime rapporte des points selon sa gravité (`crime_heat`) ; il en faut de plus en plus
//! pour l'étoile suivante (`STAR_COST`), deux étoiles sont séparées d'au moins `STAR_GAP` s, et
//! les points s'effacent peu à peu. Un accrochage ou un coup de poing ne vaut donc pas une étoile
//! de plus à lui seul.
//!
//! **Semer la police** : tant qu'aucune police ne voit le joueur, elle fouille une zone de
//! recherche (`search_radius`) autour de sa dernière position connue. Caché assez longtemps
//! (`evade_secs`, trois fois plus vite une fois sorti de la zone), il perd toutes ses étoiles
//! d'un coup. Être revu remet le compte à zéro. Changer de véhicule hors de vue aide.
//!
//! **S'échapper** reste toujours possible : la première patrouille met un moment à arriver
//! (`Dispatch` dans `mod`), les agents s'essoufflent (`run_factor`), et un joueur tenu se dégage en
//! se débattant (`struggle`), ce qui le met à l'abri d'une nouvelle prise un instant.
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
/// Points d'un crime perdus par seconde : en vue de la police, puis caché ou sans étoile.
pub const HEAT_COOL_SEEN: f32 = 1.0;
pub const HEAT_LOSS: f32 = 3.0;
/// Un crime commis sous les yeux de la police pèse plus lourd.
pub const WITNESS_FACTOR: f32 = 1.4;
/// Temps caché (s) dans la zone de recherche pour perdre toutes ses étoiles, de 1 à 5 étoiles.
pub const EVADE_SECS: [f32; 5] = [15.0, 22.0, 32.0, 45.0, 60.0];
/// Hors de la zone de recherche, le temps caché compte ce nombre de fois plus vite.
pub const OUTSIDE_RATE: f32 = 3.0;
/// Rayon (m) de la zone de recherche, de 1 à 5 étoiles.
pub const SEARCH_RADIUS: [f32; 5] = [80.0, 110.0, 150.0, 200.0, 260.0];
/// Après avoir perdu le joueur de vue, la police connaît encore sa position pendant ce temps (s) :
/// elle l'a vu tourner au coin de la rue.
pub const TRACK_GRACE: f32 = 1.5;
/// Changer de véhicule (ou en descendre) hors de vue : la police cherche celui qu'elle a vu.
/// Part du temps d'évasion offerte, une fois par recherche.
pub const SWAP_BONUS: f32 = 0.35;
/// Vue d'une police : tout autour jusqu'à `NEAR_SIGHT` (m), puis dans un cône de
/// ±`SIGHT_HALF_ANGLE_DEG` autour de son regard.
pub const NEAR_SIGHT: f32 = 15.0;
/// Un agent à pied ne suit plus des yeux, au-delà de cette distance (m), quelqu'un qui se fond dans
/// la foule. Une voiture de police voit plus loin.
pub const FOOT_SIGHT: f32 = 35.0;
pub const SIGHT_HALF_ANGLE_DEG: f32 = 65.0;
/// En fouille, une voiture de police roule à cette part de sa vitesse maximale.
pub const SEARCH_SPEED: f32 = 0.6;
/// Pareil quand elle se rend d'abord là où le joueur a été vu : elle répond à un appel.
pub const RESPONSE_SPEED: f32 = 0.85;
/// À moins de cette distance, la police ralentit pour éviter de percuter à 2 étoiles ou moins.
pub const NON_RAMMING_DIST: f32 = 10.0;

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

/// Une ligne de `RESPONSES` : seuls les champs qui changent d'un niveau à l'autre.
#[allow(clippy::too_many_arguments)]
const fn level(
    cars: usize,
    car_every: f32,
    officers: usize,
    shooters: usize,
    damage: f32,
    fire_every: f32,
    accuracy: f32,
    roadblocks: usize,
) -> Response {
    Response {
        cars,
        car_every,
        officers,
        shooters,
        damage,
        fire_every,
        accuracy,
        roadblocks,
        helicopter: false,
        elite: false,
    }
}

/// Une voiture de plus toutes les `car_every` s. À 1 étoile, une seule patrouille de deux agents :
/// on la sème en courant. Les renforts viennent avec la deuxième étoile.
const RESPONSES: [Response; 6] = [
    level(0, 12.0, 0, 0, 0.0, 2.0, 0.0, 0),
    level(1, 9.0, 2, 1, 5.0, 1.6, 0.7, 0),
    level(3, 6.5, 6, 2, 6.0, 1.4, 0.8, 0),
    level(4, 4.5, 8, 3, 7.0, 1.2, 0.95, 1),
    Response {
        helicopter: true,
        ..level(6, 3.0, 10, 4, 8.0, 1.05, 1.05, 2)
    },
    Response {
        helicopter: true,
        elite: true,
        ..level(8, 2.0, 12, 5, 9.0, 0.9, 1.2, 2)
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
pub const TASER_EVERY: f32 = 9.0;
pub const TASER_CHANCE: f32 = 0.35;
pub const TASER_STUN: f32 = 1.6;
/// Plaquage : distance (m), vitesse minimale du joueur (m/s) et temps au sol (s).
pub const TACKLE_DIST: f32 = 1.7;
pub const TACKLE_SPEED: f32 = 3.0;
pub const TACKLE_STUN: f32 = 1.3;
/// Une fois relevé, le joueur ne peut pas être remis à terre pendant ce temps (s).
pub const STUN_IMMUNITY: f32 = 9.0;
/// Souffle d'un agent : il court à fond pendant `WIND_SECS` (s), puis ralentit peu à peu en
/// `TIRE_SECS` (s) jusqu'à `TIRED_PACE` de sa vitesse. Le joueur qui sprinte prend le large.
pub const WIND_SECS: f32 = 7.0;
pub const TIRE_SECS: f32 = 8.0;
pub const TIRED_PACE: f32 = 0.76;
/// Matraque : dégâts et cadence (s), contre un joueur qui se débat à 2 étoiles ou plus.
pub const BATON_DAMAGE: f32 = 7.0;
pub const BATON_EVERY: f32 = 1.2;

/// Part de sa vitesse que garde un agent après `run_for` secondes de course.
pub fn run_factor(run_for: f32) -> f32 {
    let tired = ((run_for - WIND_SECS) / TIRE_SECS).clamp(0.0, 1.0);
    1.0 + (TIRED_PACE - 1.0) * tired
}

/// Points de vie d'un agent apparaissant à ce niveau.
pub fn officer_hp(stars: u8) -> f32 {
    if response(stars).elite {
        ELITE_HP
    } else {
        OFFICER_HP
    }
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
/// repère de sa cible : (vers l'avant, vers la droite), en mètres. À 1 étoile, les voitures le
/// suivent en file, sirène hurlante ; à 2, une seule vient se mettre à sa hauteur ; à 3 et plus,
/// la première percute et les suivantes visent l'aile arrière.
pub fn pursuit_slot(stars: u8, slot: usize) -> (f32, f32) {
    match (stars, slot % 4) {
        (_, 0) => (0.0, 0.0),
        (0..=1, 1) => (-9.0, 1.2),
        (0..=1, 2) => (-16.0, -1.2),
        (0..=1, _) => (-22.0, 0.0),
        (2, 1) => (1.0, 2.6),
        (2, 2) => (-8.0, -1.0),
        (2, _) => (-14.0, 0.0),
        (_, 1) => (-1.6, 1.2),
        (_, 2) => (-1.6, -1.2),
        _ => (5.0, 0.0),
    }
}

// --- Arrestation ----------------------------------------------------------------------------

/// Un agent tient le joueur à moins de cette distance (m) : de lui à pied, de la carrosserie s'il
/// est au volant.
pub const GRAB_DIST: f32 = 1.45;
pub const GRAB_CAR_DIST: f32 = 1.5;
/// Temps (s) qu'il faut à un agent seul pour menotter un joueur debout, ou pour le sortir d'une
/// voiture arrêtée. À terre ou mains en l'air, c'est `HELPLESS_FACTOR` fois plus rapide.
pub const CUFF_SECS: f32 = 4.0;
pub const PULL_SECS: f32 = 4.5;
pub const HELPLESS_FACTOR: f32 = 1.5;
/// Chaque agent de plus ajoute cette part de vitesse, jusqu'à `MAX_HANDS` agents.
pub const HELP_SHARE: f32 = 0.3;
pub const MAX_HANDS: usize = 3;
/// Se débattre : chaque appui (Espace) retire cette part de la prise, et ce temps au sol (s).
pub const STRUGGLE_STEP: f32 = 0.14;
pub const STRUGGLE_UP: f32 = 0.25;
/// Dégagé, le joueur ne peut pas être repris pendant ce temps (s), et les agents qui le tenaient
/// sont repoussés pendant `SHAKEN_SECS` (s).
pub const FREE_SECS: f32 = 3.5;
pub const SHAKEN_SECS: f32 = 1.6;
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
    let help = 1.0 + HELP_SHARE * (hands.min(MAX_HANDS) - 1) as f32;
    let ease = if helpless && !in_car {
        HELPLESS_FACTOR
    } else {
        1.0
    };
    (grab + dt / base * help * ease).min(1.0)
}

/// Un appui pour se dégager : la prise recule d'un cran. Rend la nouvelle prise, et vrai si le
/// joueur vient de s'arracher aux agents.
pub fn struggle(grab: f32) -> (f32, bool) {
    let left = grab - STRUGGLE_STEP;
    if grab > 0.0 && left <= 0.0 {
        (0.0, true)
    } else {
        (left.max(0.0), false)
    }
}

/// Distance (m) entre `pos` et le rectangle d'une voiture (demi-dimensions `half`).
pub fn gap_to_car(pos: [f32; 2], car: [f32; 2], fwd: [f32; 2], half: [f32; 2]) -> f32 {
    let d = [pos[0] - car[0], pos[1] - car[1]];
    let along = (d[0] * fwd[0] + d[1] * fwd[1]).abs() - half[1];
    let side = (d[1] * fwd[0] - d[0] * fwd[1]).abs() - half[0];
    along.max(0.0).hypot(side.max(0.0))
}

// --- Étoiles --------------------------------------------------------------------------------

/// Points d'un crime et étoiles qu'il vaut d'office (`0` : personne ne l'a signalé).
fn crime_heat(kind: CrimeKind, alarm: bool, police_saw: bool) -> (f32, u8) {
    match kind {
        CrimeKind::CarTheft => (10.0, u8::from(alarm || police_saw)),
        CrimeKind::PoliceCollision => (25.0, u8::from(police_saw)),
        CrimeKind::CarJack => (40.0, 1),
        CrimeKind::RunOver => (45.0, 1),
        CrimeKind::Assault => (30.0, u8::from(alarm || police_saw)),
        CrimeKind::Shooting => (20.0, 1),
        CrimeKind::Murder => (70.0, if police_saw { 2 } else { 1 }),
        CrimeKind::OfficerHit => (45.0, 1),
        CrimeKind::OfficerDown => (120.0, 2),
    }
}

/// Le crime est signalé à la police (témoin, alarme, ou police sur place) : il vaut au moins
/// une étoile et relance la recherche autour de son lieu.
pub fn reported(kind: CrimeKind, alarm: bool, police_saw: bool) -> bool {
    crime_heat(kind, alarm, police_saw).1 > 0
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

/// Points qu'il faut pour l'étoile suivante (`None` : déjà au maximum).
fn next_cost(stars: u8) -> Option<f32> {
    STAR_COST.get(usize::from(stars)).copied()
}

/// Donne l'étoile suivante si les points et le délai le permettent.
fn promote(mut s: WantedLevel) -> WantedLevel {
    let Some(cost) = next_cost(s.stars) else {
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

/// Efface `amount` points, sauf si une étoile est déjà acquise et n'attend que la fin du délai.
fn cool(mut s: WantedLevel, amount: f32) -> WantedLevel {
    if next_cost(s.stars).is_none_or(|cost| s.heat < cost) {
        s.heat = (s.heat - amount).max(0.0);
    }
    s
}

/// Niveau après un crime. `police_saw` : un agent ou une voiture de police a vu la scène.
pub fn apply_crime(
    state: WantedLevel,
    kind: CrimeKind,
    alarm: bool,
    police_saw: bool,
) -> WantedLevel {
    let (points, floor) = crime_heat(kind, alarm, police_saw);
    // Un vol de voiture discret ne regarde personne.
    if kind == CrimeKind::CarTheft && floor == 0 {
        return state;
    }
    if state.stars < floor {
        return WantedLevel {
            stars: floor,
            ..Default::default()
        };
    }
    let weight = if police_saw { WITNESS_FACTOR } else { 1.0 };
    let mut s = state;
    s.heat += points * weight;
    if floor > 0 {
        s.seen_timer = 0.0; // signalé : la recherche repart de zéro
    }
    promote(s)
}

/// Temps caché (s) dans la zone de recherche pour semer la police à `stars` étoiles.
pub fn evade_secs(stars: u8) -> f32 {
    EVADE_SECS[usize::from(stars.clamp(1, MAX_STARS) - 1)]
}

/// Rayon (m) de la zone de recherche à `stars` étoiles.
pub fn search_radius(stars: u8) -> f32 {
    SEARCH_RADIUS[usize::from(stars.clamp(1, MAX_STARS) - 1)]
}

/// Part de la recherche déjà écoulée, de 0 (vu à l'instant) à 1 (semée).
pub fn evade_progress(state: WantedLevel) -> f32 {
    if state.stars == 0 {
        return 0.0;
    }
    (state.seen_timer / evade_secs(state.stars)).clamp(0.0, 1.0)
}

/// Temps d'évasion offert quand le joueur change de véhicule hors de vue.
pub fn swap_bonus(stars: u8) -> f32 {
    evade_secs(stars) * SWAP_BONUS
}

/// Avance le temps de `dt` secondes. `seen` : une police connaît la position du joueur ;
/// `outside` : il est hors de la zone de recherche. Le temps passé en vue ne donne aucune étoile.
pub fn tick(state: WantedLevel, dt: f32, seen: bool, outside: bool) -> WantedLevel {
    let dt = dt.max(0.0);
    if state.stars == 0 {
        return WantedLevel {
            heat: (state.heat - HEAT_LOSS * dt).max(0.0),
            ..Default::default()
        };
    }
    let mut s = state;
    s.since_star += dt;
    if seen {
        s.seen_timer = 0.0;
        return promote(cool(s, HEAT_COOL_SEEN * dt));
    }
    s = cool(s, HEAT_LOSS * dt);
    s.seen_timer += dt * if outside { OUTSIDE_RATE } else { 1.0 };
    if s.seen_timer >= evade_secs(s.stars) {
        return WantedLevel::default();
    }
    promote(s)
}

/// Comme `tick` pour un joueur caché, mais la police appelée n'est pas encore arrivée : personne ne
/// le cherche, la recherche ne s'use donc pas.
pub fn await_police(state: WantedLevel, dt: f32) -> WantedLevel {
    let still = WantedLevel {
        seen_timer: 0.0,
        ..state
    };
    WantedLevel {
        seen_timer: state.seen_timer,
        ..tick(still, dt, false, false)
    }
}

/// Une police en `eye`, qui regarde vers `facing`, voit-elle `target` (plan XZ, sans les murs) ?
/// Tout autour jusqu'à `NEAR_SIGHT`, puis dans son cône de vue jusqu'à `range`.
pub fn in_view(eye: [f32; 2], facing: [f32; 2], target: [f32; 2], range: f32) -> bool {
    let d = [target[0] - eye[0], target[1] - eye[1]];
    let dist = d[0].hypot(d[1]);
    if dist <= NEAR_SIGHT {
        return true;
    }
    let look = facing[0].hypot(facing[1]);
    if dist > range || look < 1e-6 {
        return dist <= range;
    }
    let cos = (d[0] * facing[0] + d[1] * facing[1]) / (dist * look);
    cos >= SIGHT_HALF_ANGLE_DEG.to_radians().cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L'étoile du braquage s'effaçait pendant le trajet de la police : il suffisait d'attendre
    /// devant la boutique. Elle tient jusqu'à son arrivée, puis s'use, plus vite si on est loin.
    #[test]
    fn a_star_waits_for_the_police_to_arrive() {
        let mut s = WantedLevel {
            stars: 1,
            ..Default::default()
        };
        for _ in 0..180 {
            s = await_police(s, 0.1);
        }
        assert_eq!((s.stars, evade_progress(s)), (1, 0.0));
        let secs = |outside: bool| {
            let (mut s, mut t) = (s, 0.0);
            while s.stars > 0 {
                s = tick(s, 0.1, false, outside);
                t += 0.1;
            }
            t
        };
        assert!((14.0..16.0).contains(&secs(false)), "{}", secs(false));
        assert!((4.5..5.5).contains(&secs(true)), "{}", secs(true));
    }

    fn at(stars: u8) -> WantedLevel {
        WantedLevel {
            stars,
            ..Default::default()
        }
    }

    /// Fait avancer le temps par pas de 0,1 s, dans la zone de recherche.
    fn run(s: WantedLevel, secs: f32, seen: bool) -> WantedLevel {
        run_at(s, secs, seen, false)
    }

    fn run_at(mut s: WantedLevel, secs: f32, seen: bool, outside: bool) -> WantedLevel {
        for _ in 0..(secs * 10.0).round() as u32 {
            s = tick(s, 0.1, seen, outside);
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
        assert_eq!(s.stars, 1, "trois chocs en 12 s");
    }

    /// Le défaut signalé par l'humain : une police qui le suit à 1 étoile finissait toujours par
    /// en donner d'autres. Le temps passé en vue n'en donne plus aucune.
    #[test]
    fn a_long_chase_without_new_crime_stays_at_one_star() {
        let s = run(at(1), 600.0, true);
        assert_eq!(s.stars, 1);
        assert_eq!(run(at(3), 600.0, true).stars, 3);
        assert_eq!(run(at(0), 100.0, true), at(0), "sans crime, rien");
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
    fn crime_points_fade_away() {
        let s = apply_crime(at(1), CrimeKind::PoliceCollision, false, true);
        assert!(s.heat > 30.0);
        assert_eq!(run(s, 60.0, true).heat, 0.0, "une minute plus tard, oublié");
    }

    /// Un agent touché ou tué l'a toujours vu (`on_crimes` le force).
    #[test]
    fn hitting_an_officer_then_killing_one_escalates() {
        let cop = |s, kind| apply_crime(s, kind, false, true);
        assert_eq!(cop(at(0), CrimeKind::OfficerHit).stars, 1);
        let mut s = cop(at(0), CrimeKind::OfficerHit);
        s = run(s, STAR_GAP + 0.1, true);
        s = cop(s, CrimeKind::OfficerHit);
        assert_eq!(s.stars, 1, "un seul coup de plus");
        s = cop(s, CrimeKind::OfficerHit);
        assert_eq!(s.stars, 2, "on se bat avec la police");
        assert_eq!(cop(at(0), CrimeKind::OfficerDown).stars, 2);
        let s = run(cop(at(0), CrimeKind::OfficerDown), STAR_GAP + 0.1, true);
        assert_eq!(cop(s, CrimeKind::OfficerDown).stars, 3, "deux agents tués");
        assert_eq!(cop(at(4), CrimeKind::OfficerDown).stars, 4);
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
        assert!(!reported(CrimeKind::CarTheft, false, false));
        assert!(reported(CrimeKind::CarTheft, true, false));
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
        assert_eq!(
            apply_crime(at(0), CrimeKind::Murder, false, true).stars,
            2,
            "meurtre sous les yeux de la police"
        );
    }

    #[test]
    fn hiding_long_enough_clears_every_star_at_once() {
        for stars in 1..=MAX_STARS {
            let secs = evade_secs(stars);
            assert_eq!(run(at(stars), secs - 0.5, false).stars, stars, "{stars}");
            assert_eq!(run(at(stars), secs + 0.2, false), at(0), "{stars}");
        }
        assert!(evade_secs(5) > evade_secs(1));
    }

    #[test]
    fn leaving_the_search_zone_is_three_times_faster() {
        let secs = evade_secs(2) / OUTSIDE_RATE;
        assert_eq!(run_at(at(2), secs - 0.5, false, true).stars, 2);
        assert_eq!(run_at(at(2), secs + 0.2, false, true), at(0));
    }

    #[test]
    fn being_seen_again_restarts_the_search() {
        let s = run(at(1), evade_secs(1) - 1.0, false);
        assert!(evade_progress(s) > 0.9);
        let s = run(s, 0.1, true);
        assert_eq!(evade_progress(s), 0.0);
        assert_eq!(run(s, evade_secs(1) - 1.0, false).stars, 1);
        // Un crime signalé pendant la recherche la relance aussi.
        let s = run(at(1), evade_secs(1) - 1.0, false);
        assert_eq!(crime(s, CrimeKind::Shooting).seen_timer, 0.0);
    }

    #[test]
    fn a_pending_star_still_arrives_while_hidden() {
        let mut s = at(2);
        for _ in 0..3 {
            s = crime(s, CrimeKind::Murder);
        }
        assert_eq!(s.stars, 2);
        assert_eq!(run(s, STAR_GAP + 0.2, false).stars, 3);
    }

    #[test]
    fn the_search_zone_and_the_swap_bonus_follow_the_level() {
        for stars in 2..=MAX_STARS {
            assert!(search_radius(stars) > search_radius(stars - 1));
            assert!(swap_bonus(stars) > swap_bonus(stars - 1));
        }
        assert_eq!(search_radius(0), search_radius(1));
        assert_eq!(search_radius(9), search_radius(MAX_STARS));
        assert!(swap_bonus(1) < evade_secs(1));
    }

    #[test]
    fn police_see_ahead_and_close_by_but_not_behind() {
        let (eye, north) = ([0.0, 0.0], [0.0, -1.0]);
        assert!(in_view(eye, north, [0.0, -50.0], 60.0), "devant");
        assert!(!in_view(eye, north, [0.0, -70.0], 60.0), "trop loin");
        assert!(in_view(eye, north, [10.0, -40.0], 60.0), "de biais");
        assert!(!in_view(eye, north, [0.0, 40.0], 60.0), "dans son dos");
        assert!(!in_view(eye, north, [40.0, 0.0], 60.0), "sur le côté");
        assert!(
            in_view(eye, north, [0.0, 12.0], 60.0),
            "tout près, même dans le dos"
        );
        assert!(
            in_view(eye, [0.0, 0.0], [0.0, 40.0], 60.0),
            "regard inconnu"
        );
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
        assert!(arrest_time(2, false, false) < CUFF_SECS * 0.8);
        assert_eq!(
            arrest_time(9, false, false),
            arrest_time(MAX_HANDS, false, false),
            "pas de place pour plus de monde"
        );
        assert!(arrest_time(1, false, true) < CUFF_SECS * 0.7, "à terre");
        assert!((arrest_time(1, true, true) - PULL_SECS).abs() < 0.05);
        assert!(arrest_time(0, false, true) > 50.0, "personne au contact");
    }

    /// Temps (s) pour s'arracher à `hands` agents en appuyant `rate` fois par seconde, `None` s'il
    /// finit menotté.
    fn break_time(hands: usize, rate: f32, helpless: bool) -> Option<f32> {
        let (mut grab, mut t, mut next) = (0.3, 0.0, 0.0);
        while t < 30.0 {
            grab = grab_step(grab, 0.01, hands, false, helpless);
            if grab >= 1.0 {
                return None;
            }
            next -= 0.01;
            if next <= 0.0 {
                next = 1.0 / rate;
                let (left, free) = struggle(grab);
                grab = left;
                if free {
                    return Some(t);
                }
            }
            t += 0.01;
        }
        None
    }

    /// Le défaut signalé par l'humain : une fois rattrapé, impossible de s'enfuir.
    #[test]
    fn a_struggling_player_can_always_break_free() {
        for hands in 1..=6 {
            for helpless in [false, true] {
                let t = break_time(hands, 6.0, helpless);
                assert!(
                    t.is_some_and(|t| t < 6.0),
                    "{hands} agents, à terre {helpless} : {t:?}"
                );
            }
        }
        assert_eq!(break_time(2, 1.0, false), None, "sans insister, menotté");
        assert_eq!(struggle(0.0), (0.0, false), "rien à quoi s'arracher");
    }

    /// Même rattrapé d'un cheveu, le joueur qui sprinte (6,4 m/s) sème un agent à pied.
    #[test]
    fn officers_get_winded_and_a_sprinter_pulls_away() {
        assert_eq!(run_factor(0.0), 1.0);
        assert_eq!(run_factor(WIND_SECS), 1.0);
        assert!((run_factor(60.0) - TIRED_PACE).abs() < 1e-6);
        let mut gap = 2.0;
        for k in 0..300 {
            let t = k as f32 * 0.1;
            gap += (6.4 - 5.9 * run_factor(t)) * 0.1;
        }
        assert!(gap > 35.0, "30 s plus tard, {gap:.0} m d'avance");
    }

    #[test]
    fn breaking_contact_frees_the_player() {
        let grab = grab_step(0.0, 1.0, 1, false, false);
        assert!(grab > 0.2);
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
        // À 1 étoile, personne ne se met à sa hauteur : les voitures suivent derrière.
        assert!((1..4).all(|k| pursuit_slot(1, k).0 < -5.0));
        assert_eq!((1..4).filter(|&k| pursuit_slot(2, k).0 > 0.0).count(), 1);
        // Les voitures ne visent pas toutes le même point.
        for stars in [1, 2, 3] {
            let slots: Vec<_> = (0..4).map(|k| pursuit_slot(stars, k)).collect();
            for (i, a) in slots.iter().enumerate() {
                assert!(slots[i + 1..].iter().all(|b| a != b));
            }
        }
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
