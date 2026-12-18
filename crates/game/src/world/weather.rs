//! Météo (P30) : pluie aléatoire, sans Bevy. L'intensité glisse vers une cible tirée au hasard.

use bevy::prelude::*;

/// Vitesse de variation de l'intensité (par seconde) : ≈ 20 s de 0 à 1.
pub const RAIN_RATE: f32 = 0.05;
/// Probabilité qu'une nouvelle période soit pluvieuse.
pub const RAIN_CHANCE: f32 = 0.3;
/// Durée d'une période de météo stable : de 90 à 240 s.
pub const PERIOD_MIN: f32 = 90.0;
pub const PERIOD_SPAN: f32 = 150.0;

#[derive(Resource, Reflect, Debug, Clone, Copy, Default, PartialEq)]
#[reflect(Resource)]
pub struct Weather {
    /// Intensité de la pluie actuelle, de 0 à 1.
    pub rain: f32,
    /// Intensité visée pour la période en cours.
    pub target: f32,
    /// Secondes avant le prochain tirage.
    pub timer: f32,
}

/// Avance la météo de `dt` secondes. `r1` et `r2` sont deux tirages uniformes dans [0, 1[ :
/// `r1` décide s'il pleut et avec quelle force, `r2` la durée de la période.
pub fn step(w: &mut Weather, dt: f32, r1: f32, r2: f32) {
    w.timer -= dt;
    if w.timer <= 0.0 {
        w.target = if r1 < RAIN_CHANCE {
            0.5 + 0.5 * r1 / RAIN_CHANCE
        } else {
            0.0
        };
        w.timer = PERIOD_MIN + PERIOD_SPAN * r2;
    }
    let max = RAIN_RATE * dt;
    w.rain = (w.rain + (w.target - w.rain).clamp(-max, max)).clamp(0.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_glides_toward_a_random_target() {
        let mut w = Weather::default();
        step(&mut w, 1.0, 0.1, 0.5); // 0,1 < 0,3 : pluie, cible 0,67
        assert!((w.target - 0.667).abs() < 0.01 && w.timer > 90.0);
        assert!((w.rain - RAIN_RATE).abs() < 1e-6, "monte doucement");
        for _ in 0..60 {
            step(&mut w, 1.0, 0.9, 0.9);
        }
        assert!((w.rain - w.target).abs() < 1e-5, "cible atteinte");
        w.timer = 0.0;
        step(&mut w, 1.0, 0.9, 0.0); // 0,9 ≥ 0,3 : beau temps
        assert_eq!(w.target, 0.0);
        for _ in 0..60 {
            step(&mut w, 1.0, 0.9, 0.9);
        }
        assert_eq!(w.rain, 0.0);
    }

    #[test]
    fn rain_stays_in_range_whatever_the_draws() {
        let mut w = Weather::default();
        for i in 0..5000 {
            let r = (i as f32 * 0.6180339).fract();
            step(&mut w, 0.5, r, 1.0 - r);
            assert!((0.0..=1.0).contains(&w.rain) && (0.0..=1.0).contains(&w.target));
        }
    }
}
