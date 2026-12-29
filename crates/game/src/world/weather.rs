//! Météo (P30) : pluie aléatoire, sans Bevy. L'intensité glisse vers une cible tirée au hasard.

use bevy::prelude::*;

/// Vitesse de variation de l'intensité (par seconde) : la pluie arrive en 6 s.
pub const RAIN_RATE: f32 = 1.0 / 6.0;
/// Le sol mouille en 25 s et sèche en 60 s (variation de `wet` par seconde).
pub const WET_RATE: f32 = 1.0 / 25.0;
pub const DRY_RATE: f32 = 1.0 / 60.0;
/// En dessous de cette intensité de pluie, le sol ne se mouille plus : il sèche.
pub const WETTING_RAIN: f32 = 0.05;
/// Adhérence perdue sur sol entièrement mouillé (×0,85), et en plus dans une flaque.
pub const WET_GRIP_LOSS: f32 = 0.15;
pub const PUDDLE_GRIP_LOSS: f32 = 0.05;
/// Probabilité qu'une nouvelle période soit pluvieuse.
pub const RAIN_CHANCE: f32 = 0.3;
/// Une pluie au moins aussi forte est un orage : deux averses sur cinq.
pub const STORM_RAIN: f32 = 0.8;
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
    /// Humidité du sol, de 0 (sec) à 1 (détrempé) : en retard sur la pluie (`step_wet`).
    pub wet: f32,
    /// Cette pluie est un orage (`storm`).
    pub storm: bool,
}

impl Weather {
    /// L'orage gronde : une averse d'orage, une fois qu'elle est bien là.
    pub fn stormy(&self) -> bool {
        self.storm && self.rain > STORM_RAIN * 0.8
    }
}

/// Humidité du sol après `dt` secondes : monte en 25 s tant qu'il pleut, redescend en 60 s sinon.
pub fn step_wet(wet: f32, rain: f32, dt: f32) -> f32 {
    let next = if rain > WETTING_RAIN {
        wet + WET_RATE * dt
    } else {
        wet - DRY_RATE * dt
    };
    next.clamp(0.0, 1.0)
}

/// Multiplicateur d'adhérence : 1 sur sol sec, 0,85 sur sol détrempé, un peu moins dans une flaque
/// (`puddle` de 0 à 1).
pub fn grip_factor(wet: f32, puddle: f32) -> f32 {
    1.0 - WET_GRIP_LOSS * wet.clamp(0.0, 1.0) - PUDDLE_GRIP_LOSS * puddle.clamp(0.0, 1.0)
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
        w.storm = w.target >= STORM_RAIN;
        w.timer = PERIOD_MIN + PERIOD_SPAN * r2;
    }
    let max = RAIN_RATE * dt;
    w.rain = (w.rain + (w.target - w.rain).clamp(-max, max)).clamp(0.0, 1.0);
    w.wet = step_wet(w.wet, w.rain, dt);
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
        assert!(
            w.wet > 0.0 && w.wet < 0.05,
            "le sol, lui, mouille lentement"
        );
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
    fn only_the_heaviest_rain_is_a_storm() {
        let mut w = Weather::default();
        step(&mut w, 1.0, 0.05, 0.5);
        assert!(w.target > 0.5 && !w.storm, "une averse");
        w.timer = 0.0;
        step(&mut w, 1.0, 0.29, 0.5);
        assert!(w.storm && !w.stormy(), "il faut que la pluie arrive");
        for _ in 0..20 {
            step(&mut w, 0.5, 0.29, 0.5);
        }
        assert!(w.stormy());
    }

    #[test]
    fn rain_arrives_in_six_seconds() {
        let mut w = Weather {
            target: 1.0,
            timer: f32::MAX,
            ..default()
        };
        for _ in 0..60 {
            step(&mut w, 0.1, 0.5, 0.5);
        }
        assert!((w.rain - 1.0).abs() < 1e-4, "{}", w.rain);
    }

    #[test]
    fn ground_wets_in_25_seconds_and_dries_in_60() {
        let mut wet = 0.0;
        for _ in 0..250 {
            wet = step_wet(wet, 1.0, 0.1);
        }
        assert!((wet - 1.0).abs() < 1e-4, "{wet}");
        assert!(step_wet(0.5, 1.0, 1.0) > 0.5);
        // À 24 s de pluie, il reste un peu de sec ; à 26 s, c'est détrempé.
        const { assert!(WET_RATE * 24.0 < 1.0 && WET_RATE * 26.0 > 1.0) };
        for _ in 0..590 {
            wet = step_wet(wet, 0.0, 0.1);
        }
        assert!(wet > 0.0 && wet < 0.02, "{wet}");
        wet = step_wet(wet, 0.0, 1.0);
        assert!(wet < 1e-4, "{wet}");
        // Un crachin sous le seuil ne mouille pas.
        assert_eq!(step_wet(0.0, 0.04, 10.0), 0.0);
    }

    #[test]
    fn grip_drops_to_85_percent_when_soaked() {
        assert_eq!(grip_factor(0.0, 0.0), 1.0);
        assert!((grip_factor(1.0, 0.0) - 0.85).abs() < 1e-6);
        assert!(grip_factor(1.0, 1.0) < 0.85);
        assert!(grip_factor(5.0, 5.0) > 0.0, "valeurs hors plage bornées");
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
