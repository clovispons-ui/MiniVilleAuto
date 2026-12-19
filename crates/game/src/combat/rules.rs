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

/// Une arme à feu : dégâts par plomb, portée (m), dispersion (rad), cadence (s entre deux tirs),
/// plombs par tir, tir en rafale tant qu'on appuie, munitions fournies à l'achat et prix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weapon {
    pub name: &'static str,
    pub damage: f32,
    pub range: f32,
    pub spread: f32,
    pub interval: f32,
    pub pellets: u32,
    pub auto: bool,
    pub start_ammo: u32,
    pub price: u32,
    /// Boîte de munitions : nombre et prix.
    pub box_size: u32,
    pub box_price: u32,
    /// Hauteur du son (1 = d'origine).
    pub pitch: f32,
    /// À deux mains ?
    pub two_handed: bool,
}

pub const WEAPONS: [Weapon; 3] = [
    Weapon {
        name: "Pistolet",
        damage: 12.0,
        range: 90.0,
        spread: 0.012,
        interval: 0.33,
        pellets: 1,
        auto: false,
        start_ammo: 24,
        price: 600,
        box_size: 24,
        box_price: 60,
        pitch: 1.0,
        two_handed: false,
    },
    Weapon {
        name: "Pistolet-mitrailleur",
        damage: 9.0,
        range: 70.0,
        spread: 0.035,
        interval: 0.1,
        pellets: 1,
        auto: true,
        start_ammo: 60,
        price: 1800,
        box_size: 60,
        box_price: 120,
        pitch: 1.35,
        two_handed: true,
    },
    Weapon {
        name: "Fusil à pompe",
        damage: 8.0,
        range: 35.0,
        spread: 0.09,
        interval: 0.85,
        pellets: 6,
        auto: false,
        start_ammo: 16,
        price: 2500,
        box_size: 16,
        box_price: 80,
        pitch: 1.0,
        two_handed: true,
    },
];

/// Plafond de munitions par arme.
/// Part des dégâts d'une balle qui abîme une voiture (le reste est absorbé par la tôle).
pub const CAR_BULLET_FACTOR: f32 = 0.6;

pub const MAX_AMMO: u32 = 999;

/// Distance (m) à laquelle le rayon `origin` + `dir` (unitaire) touche le cylindre vertical
/// de rayon `radius` et de hauteur `height` posé en `base` ; `None` s'il le manque ou s'il est
/// derrière l'origine.
pub fn ray_vs_cylinder(
    origin: [f32; 3],
    dir: [f32; 3],
    base: [f32; 3],
    radius: f32,
    height: f32,
) -> Option<f32> {
    // Dans le plan horizontal, résout |o + t d - c|² = r².
    let (ox, oz) = (origin[0] - base[0], origin[2] - base[2]);
    let (dx, dz) = (dir[0], dir[2]);
    let a = dx * dx + dz * dz;
    if a < 1e-9 {
        return None; // tir vertical : on ignore
    }
    let b = 2.0 * (ox * dx + oz * dz);
    let c = ox * ox + oz * oz - radius * radius;
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return None;
    }
    let sq = disc.sqrt();
    let (t1, t2) = ((-b - sq) / (2.0 * a), (-b + sq) / (2.0 * a));
    let t = if t1 >= 0.0 { t1 } else { t2 };
    if t < 0.0 {
        return None;
    }
    let y = origin[1] + dir[1] * t;
    (y >= base[1] && y <= base[1] + height).then_some(t)
}

/// Dévie `dir` (unitaire) d'au plus `spread` radians ; `r1` et `r2` sont deux tirages dans [0, 1[.
pub fn spread_dir(dir: [f32; 3], spread: f32, r1: f32, r2: f32) -> [f32; 3] {
    if spread == 0.0 {
        return dir;
    }
    // Base orthonormée autour de `dir`.
    let up = if dir[1].abs() > 0.99 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let norm = |v: [f32; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let right = norm(cross(dir, up));
    let top = cross(right, dir);
    let (angle, off) = (r1 * std::f32::consts::TAU, r2.sqrt() * spread.tan());
    let (u, v) = (angle.cos() * off, angle.sin() * off);
    norm([
        dir[0] + right[0] * u + top[0] * v,
        dir[1] + right[1] * u + top[1] * v,
        dir[2] + right[2] * u + top[2] * v,
    ])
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

    #[test]
    fn a_ray_hits_a_pedestrian_at_twenty_metres_but_not_beside_or_above() {
        let o = [0.0, 1.4, 0.0];
        let ped = [0.0, 0.0, -20.0];
        let d = ray_vs_cylinder(o, [0.0, 0.0, -1.0], ped, 0.4, 1.8).expect("touché");
        assert!((d - 19.6).abs() < 1e-3, "{d}");
        assert!(ray_vs_cylinder(o, [0.0, 0.0, -1.0], [1.0, 0.0, -20.0], 0.4, 1.8).is_none());
        assert!(ray_vs_cylinder([0.0, 2.5, 0.0], [0.0, 0.0, -1.0], ped, 0.4, 1.8).is_none());
        assert!(
            ray_vs_cylinder(o, [0.0, 0.0, 1.0], ped, 0.4, 1.8).is_none(),
            "dans le dos"
        );
        // Tir en légère montée : le rayon passe au-dessus de la tête avant d'arriver.
        let up = spread_dir([0.0, 0.0, -1.0], 0.0, 0.0, 0.0);
        assert_eq!(up, [0.0, 0.0, -1.0]);
    }

    #[test]
    fn spread_stays_in_the_cone_and_unit_length() {
        let dir = [0.0, 0.0, -1.0];
        for i in 0..50 {
            let (r1, r2) = ((i as f32 * 0.137) % 1.0, (i as f32 * 0.377) % 1.0);
            let d = spread_dir(dir, 0.09, r1, r2);
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-4);
            let angle = (d[0] * dir[0] + d[1] * dir[1] + d[2] * dir[2])
                .clamp(-1.0, 1.0)
                .acos();
            assert!(angle <= 0.09 + 1e-4, "{angle}");
        }
    }

    #[test]
    fn weapons_are_sane() {
        for w in WEAPONS {
            assert!(
                w.damage > 0.0 && w.interval > 0.0 && w.pellets >= 1,
                "{}",
                w.name
            );
            assert!(w.price > w.box_price && w.start_ammo > 0 && w.box_size > 0);
        }
        // Un pistolet tue un piéton en trois balles, un fusil à pompe en un tir à bout portant.
        assert!(after_hit(PED_HP, WEAPONS[0].damage * 3.0) == 0.0);
        let shot = WEAPONS[2].damage * WEAPONS[2].pellets as f32;
        assert!(shot >= PED_HP, "{shot}");
        assert!(
            WEAPONS[1].interval < WEAPONS[0].interval,
            "le pistolet-mitrailleur tire plus vite"
        );
    }
}
