//! Règles pures des braquages (P45) : butin, alarme, étoiles. Sans Bevy, testées.

use crate::interior::shop::Stock;

/// Le joueur doit viser le comptoir cette durée (s) pour déclencher le braquage.
pub const AIM_HOLD: f32 = 0.6;
/// La caisse se remplit pendant `FILL_SECS` secondes, puis elle est vide.
pub const FILL_SECS: f32 = 20.0;
/// Butin de base (€ par seconde) ; chaque catégorie de commerce le multiplie.
pub const LOOT_PER_SEC: f32 = 40.0;
/// L'alarme sonne entre ces deux instants (s depuis le début) : au moins 480 € déjà dans le sac
/// dans un commerce ordinaire.
pub const ALARM_RANGE: (f32, f32) = (12.0, 20.0);
/// Une fois l'alarme donnée, les premières voitures de police mettent ce temps à arriver (s).
/// C'est le délai qu'a le joueur pour filer ; le HUD le décompte.
pub const POLICE_DELAY: f32 = 18.0;
/// Étoiles selon le temps écoulé depuis l'alarme : 1 tout de suite, 2 après `SECOND_STAR` s
/// (la police est sur place), 3 après `THIRD_STAR` s.
pub const SECOND_STAR: f32 = 20.0;
pub const THIRD_STAR: f32 = 45.0;
/// Un commerce braqué est « vide » pendant ce temps (s).
pub const COOLDOWN_SECS: f32 = 240.0;

/// Multiplicateur du butin selon ce que vend le commerce.
pub fn loot_factor(stock: Option<Stock>) -> f32 {
    match stock {
        Some(Stock::Dealer) => 2.5,
        Some(Stock::Arms) => 1.8,
        Some(Stock::Paint) => 1.4,
        Some(Stock::Clothes) => 1.2,
        Some(Stock::General) | None => 1.0,
        Some(Stock::Care) => 0.8,
    }
}

/// Un braquage en cours. `t` : secondes depuis le début.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heist {
    pub t: f32,
    pub rate: f32,
    pub alarm_at: f32,
    pub alarmed: bool,
}

impl Heist {
    /// `roll` : un tirage entre 0 et 1 qui fixe l'instant de l'alarme.
    pub fn new(stock: Option<Stock>, roll: f32) -> Self {
        let (lo, hi) = ALARM_RANGE;
        Self {
            t: 0.0,
            rate: LOOT_PER_SEC * loot_factor(stock),
            alarm_at: lo + (hi - lo) * roll.clamp(0.0, 1.0),
            alarmed: false,
        }
    }

    /// Avance de `dt` ; vrai à l'instant où l'alarme se déclenche (une seule fois).
    pub fn step(&mut self, dt: f32) -> bool {
        self.t += dt;
        if !self.alarmed && self.t >= self.alarm_at {
            self.alarmed = true;
            return true;
        }
        false
    }

    /// Butin déjà dans le sac (€, arrondi à 10).
    pub fn loot(&self) -> u32 {
        (self.t.min(FILL_SECS) * self.rate / 10.0).round() as u32 * 10
    }

    /// La caisse est vide : il est temps de fuir.
    pub fn empty(&self) -> bool {
        self.t >= FILL_SECS
    }

    /// Secondes depuis l'alarme (0 tant qu'elle n'a pas sonné).
    pub fn since_alarm(&self) -> f32 {
        if self.alarmed {
            self.t - self.alarm_at
        } else {
            0.0
        }
    }

    /// Secondes avant l'arrivée des premières voitures de police, `None` avant l'alarme.
    pub fn police_in(&self) -> Option<f32> {
        self.alarmed
            .then(|| (POLICE_DELAY - self.since_alarm()).max(0.0))
    }

    /// Étoiles que la police met sur le joueur. Sorti avant l'alarme, il en a une : le caissier
    /// appelle dès qu'il a le dos tourné. Ensuite, plus il traîne, plus elle vient nombreuse.
    pub fn stars(&self) -> u8 {
        stars_after(self.since_alarm())
    }
}

/// Étoiles `t` secondes après l'alarme.
pub fn stars_after(t: f32) -> u8 {
    if t < SECOND_STAR {
        1
    } else if t < THIRD_STAR {
        2
    } else {
        3
    }
}

// --- Braquage de banque (P46) ----------------------------------------------------------------

/// Maîtriser les otages : viser la salle pendant `SECURE_SECS` ; si on baisse l'arme plus de
/// `PANIC_SECS` de suite, quelqu'un déclenche l'alarme.
pub const SECURE_SECS: f32 = 20.0;
pub const PANIC_SECS: f32 = 4.0;
/// Percer le coffre demande `DRILL_SECS` secondes passées devant lui (le progrès est gardé si on
/// s'éloigne). L'alarme discrète sonne entre ces deux instants du perçage.
pub const DRILL_SECS: f32 = 150.0;
pub const DRILL_ALARM: (f32, f32) = (40.0, 90.0);
/// Les forces d'intervention entrent `SWAT_SECS` secondes après l'alarme : échec.
pub const SWAT_SECS: f32 = 130.0;
/// Recherche : 3 étoiles à l'alarme, 4 après `FOURTH_STAR_AFTER` secondes.
pub const BANK_STARS: u8 = 3;
pub const FOURTH_STAR_AFTER: f32 = 60.0;
/// Butin du coffre (€), tiré entre ces bornes.
pub const BANK_LOOT: (u32, u32) = (6000, 10000);
/// Amende (€) quand les forces d'intervention sortent le joueur.
pub const SWAT_FINE: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Otages à maîtriser.
    Hostages,
    /// Coffre en cours de perçage.
    Drilling,
    /// Coffre ouvert : il faut ressortir avec le butin.
    Open,
    /// Les forces d'intervention sont entrées.
    Failed,
}

/// Ce qui vient de se passer pendant un pas de la machine à états.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Secured,
    Alarm,
    VaultOpen,
    Swat,
}

/// Un braquage de banque : la machine à états, sans Bevy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BankHeist {
    pub phase: Phase,
    pub secure: f32,
    pub unaimed: f32,
    pub progress: f32,
    pub alarm_at: f32,
    /// Secondes depuis l'alarme, `None` tant qu'elle n'a pas sonné.
    pub since_alarm: Option<f32>,
    pub loot: u32,
}

impl BankHeist {
    /// `roll_alarm` et `roll_loot` : deux tirages entre 0 et 1.
    pub fn new(roll_alarm: f32, roll_loot: f32) -> Self {
        let lerp = |lo: f32, hi: f32, t: f32| lo + (hi - lo) * t.clamp(0.0, 1.0);
        Self {
            phase: Phase::Hostages,
            secure: 0.0,
            unaimed: 0.0,
            progress: 0.0,
            alarm_at: lerp(DRILL_ALARM.0, DRILL_ALARM.1, roll_alarm),
            since_alarm: None,
            loot: (lerp(BANK_LOOT.0 as f32, BANK_LOOT.1 as f32, roll_loot) / 100.0).round() as u32
                * 100,
        }
    }

    fn ring(&mut self, events: &mut Vec<Event>) {
        if self.since_alarm.is_none() {
            self.since_alarm = Some(0.0);
            events.push(Event::Alarm);
        }
    }

    /// Avance de `dt`. `aiming` : le joueur vise (arme en main) ; `at_vault` : il est devant le coffre.
    pub fn step(&mut self, dt: f32, aiming: bool, at_vault: bool) -> Vec<Event> {
        let mut events = Vec::new();
        if self.phase == Phase::Failed {
            return events;
        }
        if let Some(s) = &mut self.since_alarm {
            *s += dt;
            if *s >= SWAT_SECS {
                self.phase = Phase::Failed;
                events.push(Event::Swat);
                return events;
            }
        }
        match self.phase {
            Phase::Hostages => {
                if aiming {
                    self.secure += dt;
                    self.unaimed = 0.0;
                } else {
                    self.unaimed += dt;
                    if self.unaimed >= PANIC_SECS {
                        self.ring(&mut events);
                    }
                }
                if self.secure >= SECURE_SECS {
                    self.phase = Phase::Drilling;
                    events.push(Event::Secured);
                }
            }
            Phase::Drilling => {
                if at_vault {
                    self.progress += dt;
                }
                if self.progress >= self.alarm_at {
                    self.ring(&mut events);
                }
                if self.progress >= DRILL_SECS {
                    self.phase = Phase::Open;
                    events.push(Event::VaultOpen);
                }
            }
            Phase::Open | Phase::Failed => {}
        }
        events
    }

    /// Étoiles à imposer au joueur : rien avant l'alarme, puis 3, puis 4.
    pub fn stars(&self) -> u8 {
        match self.since_alarm {
            None => 0,
            Some(s) if s < FOURTH_STAR_AFTER => BANK_STARS,
            Some(_) => BANK_STARS + 1,
        }
    }

    /// Butin touché si le joueur ressort maintenant (rien tant que le coffre est fermé).
    pub fn payout(&self) -> u32 {
        if self.phase == Phase::Open {
            self.loot
        } else {
            0
        }
    }

    /// Progression du perçage, de 0 à 1.
    pub fn drill_fraction(&self) -> f32 {
        (self.progress / DRILL_SECS).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loot_grows_with_time_then_stops_when_the_till_is_empty() {
        let mut h = Heist::new(Some(Stock::General), 0.5);
        assert_eq!(h.loot(), 0);
        h.step(10.0);
        let at_10 = h.loot();
        h.step(10.0);
        assert!(h.loot() > at_10);
        h.step(100.0);
        let full = h.loot();
        h.step(100.0);
        assert_eq!(h.loot(), full, "la caisse ne se remplit plus");
        assert!(h.empty());
        assert!((600..=900).contains(&full), "butin plausible : {full}");
        assert_eq!(full % 10, 0);
    }

    #[test]
    fn alarm_rings_once_inside_the_window() {
        for roll in [0.0, 0.5, 1.0, 7.0] {
            let mut h = Heist::new(None, roll);
            assert!((ALARM_RANGE.0..=ALARM_RANGE.1).contains(&h.alarm_at));
            let mut rings = 0;
            for _ in 0..4000 {
                rings += usize::from(h.step(0.01));
            }
            assert_eq!(rings, 1, "tirage {roll}");
        }
    }

    /// Le défaut signalé par l'humain : la police tombait sur lui vers 100 €. Prendre la caisse
    /// jusqu'à l'alarme laisse un vrai butin, une seule étoile et le temps de sortir.
    #[test]
    fn the_alarm_leaves_time_to_get_away_with_a_real_loot() {
        assert_eq!(stars_after(0.0), 1);
        assert_eq!(stars_after(SECOND_STAR), 2);
        assert_eq!(stars_after(THIRD_STAR), 3);
        let mut h = Heist::new(None, 0.0); // alarme au plus tôt
        h.step(ALARM_RANGE.0 - 0.1);
        assert_eq!((h.stars(), h.police_in()), (1, None), "pas encore sonnée");
        h.step(0.2);
        assert!(h.loot() >= 450, "butin à l'alarme : {} €", h.loot());
        assert_eq!(h.stars(), 1);
        assert!(h.police_in().is_some_and(|s| s > POLICE_DELAY - 0.5));
        h.step(FILL_SECS - h.t);
        assert!(h.empty());
        assert_eq!(h.stars(), 1, "caisse pleine sans deuxième étoile");
        assert!(h.police_in().is_some_and(|s| s > 5.0), "le temps de sortir");
        h.step(60.0);
        assert_eq!((h.stars(), h.police_in()), (3, Some(0.0)));
    }

    #[test]
    fn richer_shops_pay_more() {
        assert!(loot_factor(Some(Stock::Dealer)) > loot_factor(Some(Stock::General)));
        assert!(loot_factor(Some(Stock::Care)) < loot_factor(Some(Stock::General)));
        let rich = Heist::new(Some(Stock::Dealer), 0.0);
        let poor = Heist::new(Some(Stock::Care), 0.0);
        assert!(rich.rate > poor.rate);
    }

    /// Joue le braquage idéal : on vise tout le temps et on reste devant le coffre.
    fn run(h: &mut BankHeist, secs: f32, aiming: bool, at_vault: bool) -> Vec<Event> {
        let mut all = Vec::new();
        let mut t = 0.0;
        while t < secs {
            all.extend(h.step(0.1, aiming, at_vault));
            t += 0.1;
        }
        all
    }

    #[test]
    fn a_clean_bank_heist_goes_through_every_phase_in_about_three_minutes() {
        let mut h = BankHeist::new(0.5, 0.5);
        let mut events = run(&mut h, SECURE_SECS + 1.0, true, false);
        assert_eq!(events, vec![Event::Secured]);
        assert_eq!(h.phase, Phase::Drilling);
        assert_eq!(h.payout(), 0, "coffre fermé");
        events = run(&mut h, DRILL_SECS + 1.0, true, true);
        assert_eq!(events, vec![Event::Alarm, Event::VaultOpen]);
        assert_eq!(h.phase, Phase::Open);
        assert!(h.stars() >= BANK_STARS, "3 étoiles au moins à la fuite");
        assert!((6000..=10000).contains(&h.payout()));
        assert_eq!(h.payout() % 100, 0);
        // Durée minimale : maîtriser puis percer (hors trajets) entre 2,5 et 4 minutes.
        const { assert!(SECURE_SECS + DRILL_SECS >= 150.0 && SECURE_SECS + DRILL_SECS < 240.0) }
    }

    #[test]
    fn lowering_the_gun_lets_a_hostage_raise_the_alarm_early() {
        let mut h = BankHeist::new(0.0, 0.0);
        let events = run(&mut h, PANIC_SECS + 0.5, false, false);
        assert_eq!(events, vec![Event::Alarm]);
        assert_eq!(h.stars(), BANK_STARS);
        // Reprendre la salle en joue ne l'éteint pas.
        let again = run(&mut h, 1.0, true, false);
        assert!(!again.contains(&Event::Alarm), "une seule alarme");
        assert_eq!(h.phase, Phase::Hostages);
    }

    #[test]
    fn drilling_only_advances_in_front_of_the_vault_and_keeps_its_progress() {
        let mut h = BankHeist::new(1.0, 0.0);
        run(&mut h, SECURE_SECS + 0.5, true, false);
        run(&mut h, 30.0, true, true);
        let p = h.progress;
        run(&mut h, 20.0, true, false);
        assert_eq!(h.progress, p, "loin du coffre, rien ne perce");
        run(&mut h, 10.0, true, true);
        assert!(h.progress > p);
    }

    #[test]
    fn the_swat_storms_in_if_the_vault_is_not_open_in_time() {
        let mut h = BankHeist::new(0.0, 0.0);
        // Alarme tout de suite (otages non maîtrisés) : impossible de finir à temps.
        run(&mut h, PANIC_SECS + 0.5, false, false);
        let events = run(&mut h, SWAT_SECS, true, false);
        assert!(events.contains(&Event::Swat));
        assert_eq!(h.phase, Phase::Failed);
        assert_eq!(h.payout(), 0);
        assert!(
            run(&mut h, 10.0, true, true).is_empty(),
            "plus rien après l'échec"
        );
    }

    #[test]
    fn staying_long_after_the_alarm_brings_a_fourth_star() {
        let mut h = BankHeist::new(0.0, 0.0);
        run(&mut h, SECURE_SECS + 0.5, true, false);
        run(&mut h, DRILL_ALARM.0 + 1.0, true, true);
        assert_eq!(h.stars(), BANK_STARS);
        run(&mut h, FOURTH_STAR_AFTER, true, true);
        assert_eq!(h.stars(), BANK_STARS + 1);
        const {
            assert!(FOURTH_STAR_AFTER < SWAT_SECS);
        }
    }

    #[test]
    fn a_normal_bank_heist_can_always_finish_before_the_swat() {
        // Pire alarme de perçage : il reste DRILL_SECS - 90 s à percer, moins que le délai.
        const {
            assert!(DRILL_SECS - DRILL_ALARM.1 < SWAT_SECS);
        }
        // Meilleure : on a encore le temps de finir.
        const {
            assert!(DRILL_SECS - DRILL_ALARM.0 < SWAT_SECS);
        }
    }
}
