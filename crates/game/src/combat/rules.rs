//! Règles du combat (P41), pures : portée des coups, dégâts, soins, pénalité de mort.

/// Points de vie du joueur et d'un piéton.
pub const PLAYER_HP: f32 = 100.0;
pub const PED_HP: f32 = 30.0;

/// Les deux coups du joueur : dégâts, portée (m), demi-angle du cône d'attaque (rad), délai
/// avant de pouvoir frapper à nouveau (s) et instant du coup dans l'animation (s).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blow {
    pub damage: f32,
    pub range: f32,
    pub half_angle: f32,
    pub cooldown: f32,
    pub impact_at: f32,
}

pub const PUNCH: Blow = Blow {
    damage: 15.0,
    range: 1.7,
    half_angle: 0.9,
    cooldown: 0.45,
    impact_at: 0.15,
};
pub const KICK: Blow = Blow {
    damage: 25.0,
    range: 2.0,
    half_angle: 0.8,
    cooldown: 0.8,
    impact_at: 0.25,
};

/// Soin d'une trousse et d'un vivre (PV), vie rendue par la réanimation à l'hôpital.
pub const MEDKIT_HEAL: f32 = 60.0;
pub const SNACK_HEAL: f32 = 15.0;
/// Un choc de voiture (variation de vitesse, m/s) en dessous de ce seuil ne blesse pas le conducteur.
pub const CRASH_SAFE_DV: f32 = 9.0;
pub const CRASH_DAMAGE_PER_MS: f32 = 4.5;
/// Au corps à corps avec une voiture lancée à pied : seuil de vitesse (m/s) et dégâts par m/s.
pub const RUN_OVER_MIN_SPEED: f32 = 5.0;
pub const RUN_OVER_DAMAGE_PER_MS: f32 = 4.0;

/// Le `target` (plan `[x, z]`) est-il dans le cône devant `from` (direction `forward`, unitaire) ?
pub fn in_reach(from: [f32; 2], forward: [f32; 2], target: [f32; 2], blow: &Blow) -> bool {
    let (dx, dz) = (target[0] - from[0], target[1] - from[1]);
    let dist = dx.hypot(dz);
    if dist > blow.range {
        return false;
    }
    if dist < 0.3 {
        return true; // collé à nous
    }
    let cos = (dx * forward[0] + dz * forward[1]) / dist;
    cos >= blow.half_angle.cos()
}

/// Vie restante après un coup (jamais sous 0).
pub fn after_hit(hp: f32, amount: f32) -> f32 {
    (hp - amount).max(0.0)
}

pub fn healed(hp: f32, max: f32, amount: f32) -> f32 {
    (hp + amount).min(max)
}

/// Dégâts d'un choc de voiture sur son conducteur.
pub fn crash_damage(dv: f32) -> f32 {
    ((dv - CRASH_SAFE_DV) * CRASH_DAMAGE_PER_MS).max(0.0)
}

/// Dégâts d'une voiture qui percute un piéton à pied.
pub fn car_hit_damage(speed: f32) -> f32 {
    if speed < RUN_OVER_MIN_SPEED {
        0.0
    } else {
        speed * RUN_OVER_DAMAGE_PER_MS
    }
}

/// Frais d'hôpital : un cinquième de l'argent, au moins 100 €, jamais plus que ce qu'on a.
pub fn hospital_fee(money: u32) -> u32 {
    (money / 5).max(100).min(money)
}

/// Coup suivant du combo : poing droit, poing gauche, puis rebelote.
pub fn next_punch(left_last: bool) -> bool {
    !left_last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reach_is_a_cone_in_front() {
        let f = [0.0, 1.0];
        assert!(in_reach([0.0, 0.0], f, [0.0, 1.5], &PUNCH));
        assert!(in_reach([0.0, 0.0], f, [0.8, 1.2], &PUNCH), "de biais");
        assert!(!in_reach([0.0, 0.0], f, [0.0, 2.5], &PUNCH), "trop loin");
        assert!(!in_reach([0.0, 0.0], f, [0.0, -1.0], &PUNCH), "derrière");
        assert!(!in_reach([0.0, 0.0], f, [1.5, 0.2], &PUNCH), "sur le côté");
        assert!(in_reach([0.0, 0.0], f, [0.0, 0.1], &PUNCH), "collé");
        assert!(
            in_reach([0.0, 0.0], f, [0.0, 1.9], &KICK),
            "la jambe porte plus loin"
        );
    }

    #[test]
    fn damage_and_healing_stay_in_bounds() {
        assert_eq!(after_hit(30.0, 15.0), 15.0);
        assert_eq!(after_hit(10.0, 50.0), 0.0);
        assert_eq!(healed(80.0, 100.0, MEDKIT_HEAL), 100.0);
        assert_eq!(healed(10.0, 100.0, SNACK_HEAL), 25.0);
    }

    #[test]
    fn two_punches_or_a_punch_and_a_kick_drop_a_pedestrian() {
        let hp = after_hit(after_hit(PED_HP, PUNCH.damage), PUNCH.damage);
        assert_eq!(hp, 0.0);
        assert_eq!(after_hit(after_hit(PED_HP, PUNCH.damage), KICK.damage), 0.0);
        assert!(
            after_hit(PED_HP, PUNCH.damage) > 0.0,
            "un seul poing ne suffit pas"
        );
        assert_eq!(after_hit(PED_HP, KICK.damage), 5.0);
    }

    #[test]
    fn car_damage_scales_with_speed() {
        assert_eq!(crash_damage(5.0), 0.0);
        assert!(crash_damage(20.0) > crash_damage(12.0));
        assert!(
            crash_damage(30.0) > PLAYER_HP * 0.9,
            "un choc violent tue presque"
        );
        assert_eq!(car_hit_damage(3.0), 0.0);
        assert!(car_hit_damage(15.0) > car_hit_damage(8.0));
        assert!(car_hit_damage(25.0) >= PLAYER_HP);
    }

    #[test]
    fn hospital_fee_is_a_fifth_with_a_floor() {
        assert_eq!(hospital_fee(10_000), 2000);
        assert_eq!(hospital_fee(300), 100);
        assert_eq!(hospital_fee(40), 40, "jamais plus que ce qu'on a");
        assert_eq!(hospital_fee(0), 0);
    }

    #[test]
    fn punches_alternate() {
        assert!(next_punch(false));
        assert!(!next_punch(true));
    }
}
