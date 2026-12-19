//! Règles pures des braquages (P45) : butin, alarme, étoiles. Sans Bevy, testées.

use crate::interior::shop::Stock;

/// Le joueur doit viser le comptoir cette durée (s) pour déclencher le braquage.
pub const AIM_HOLD: f32 = 0.6;
/// La caisse se remplit pendant `FILL_SECS` secondes, puis elle est vide.
pub const FILL_SECS: f32 = 30.0;
/// Butin de base (€ par seconde) ; chaque catégorie de commerce le multiplie.
pub const LOOT_PER_SEC: f32 = 24.0;
/// L'alarme sonne entre ces deux instants (s depuis le début).
pub const ALARM_RANGE: (f32, f32) = (8.0, 22.0);
/// Étoiles selon le temps passé : 1 en moins de `TWO_STARS_AT` s, 2 jusqu'à `THREE_STARS_AT`, 3 ensuite.
pub const TWO_STARS_AT: f32 = 8.0;
pub const THREE_STARS_AT: f32 = 18.0;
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

    /// Étoiles que la police met sur le joueur (au moins 2 une fois l'alarme sonnée).
    pub fn stars(&self) -> u8 {
        stars_for(self.t).max(if self.alarmed { 2 } else { 0 })
    }
}

/// Étoiles pour `t` secondes passées dans le commerce : plus on traîne, plus la police vient.
pub fn stars_for(t: f32) -> u8 {
    if t < TWO_STARS_AT {
        1
    } else if t < THREE_STARS_AT {
        2
    } else {
        3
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

    #[test]
    fn stars_depend_on_time_spent_and_alarm_sets_a_floor() {
        assert_eq!(stars_for(0.0), 1);
        assert_eq!(stars_for(TWO_STARS_AT), 2);
        assert_eq!(stars_for(THREE_STARS_AT), 3);
        let mut h = Heist::new(None, 0.0); // alarme à 8 s
        h.step(ALARM_RANGE.0 - 0.1);
        assert_eq!(h.stars(), 1, "alarme pas encore sonnée");
        h.step(0.2);
        assert_eq!(h.stars(), 2);
        h.step(20.0);
        assert_eq!(h.stars(), 3);
    }

    #[test]
    fn richer_shops_pay_more() {
        assert!(loot_factor(Some(Stock::Dealer)) > loot_factor(Some(Stock::General)));
        assert!(loot_factor(Some(Stock::Care)) < loot_factor(Some(Stock::General)));
        let rich = Heist::new(Some(Stock::Dealer), 0.0);
        let poor = Heist::new(Some(Stock::Care), 0.0);
        assert!(rich.rate > poor.rate);
    }
}
