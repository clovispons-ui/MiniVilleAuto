//! Dégâts des voitures (P32) : fonctions pures. Un choc (variation de vitesse brutale `dv`, m/s)
//! retire des points de santé ; la santé détermine l'état visible (fumée, feu, épave).

use crate::core::VEHICLE_MAX_HP;

/// En dessous de cette variation de vitesse (m/s), un choc ne fait aucun dégât (rangement, trottoir).
pub const MIN_DV: f32 = 4.0;
/// Points de santé perdus par m/s au-dessus de `MIN_DV` : un mur à pleine vitesse (22 m/s)
/// retire 63 points, deux murs suffisent à détruire la voiture.
pub const DAMAGE_PER_MS: f32 = 3.5;
/// La fumée commence sous cette part de santé, le feu sous la seconde.
pub const SMOKE_BELOW: f32 = 0.5;
pub const FIRE_BELOW: f32 = 0.2;

/// Points de santé perdus pour un choc de `dv` m/s.
pub fn crash_damage(dv: f32) -> f32 {
    (dv - MIN_DV).max(0.0) * DAMAGE_PER_MS
}

/// État visible d'une voiture selon sa santé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    Sound,
    Smoking,
    Burning,
    /// Épave : plus de commandes.
    Wrecked,
}

pub fn condition(hp: f32) -> Condition {
    let part = hp / VEHICLE_MAX_HP;
    if hp <= 0.0 {
        Condition::Wrecked
    } else if part < FIRE_BELOW {
        Condition::Burning
    } else if part < SMOKE_BELOW {
        Condition::Smoking
    } else {
        Condition::Sound
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_bumps_do_nothing_and_damage_grows_with_speed() {
        assert_eq!(crash_damage(0.0), 0.0);
        assert_eq!(crash_damage(MIN_DV), 0.0);
        assert!(crash_damage(10.0) > 0.0);
        assert!(crash_damage(20.0) > crash_damage(10.0));
        // Un mur à pleine vitesse ne tue pas d'un coup, mais deux oui.
        let wall = crash_damage(22.0);
        assert!(wall > 50.0 && wall < VEHICLE_MAX_HP, "{wall}");
        assert!(2.0 * wall > VEHICLE_MAX_HP);
    }

    #[test]
    fn condition_follows_health() {
        assert_eq!(condition(VEHICLE_MAX_HP), Condition::Sound);
        assert_eq!(condition(51.0), Condition::Sound);
        assert_eq!(condition(49.0), Condition::Smoking);
        assert_eq!(condition(19.0), Condition::Burning);
        assert_eq!(condition(0.1), Condition::Burning);
        assert_eq!(condition(0.0), Condition::Wrecked);
        assert_eq!(condition(-30.0), Condition::Wrecked);
    }
}
