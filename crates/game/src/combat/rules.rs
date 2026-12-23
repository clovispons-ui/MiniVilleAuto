//! Règles du combat (P41), pures : portée des coups, dégâts, soins, pénalité de mort.

/// Points de vie du joueur et d'un piéton.
pub const PLAYER_HP: f32 = 100.0;
pub const PED_HP: f32 = 30.0;

pub const LIFE_INTRO_SECS: f32 = 2.0;
pub const LIFE_REVEAL_SECS: f32 = 2.0;
pub const LIFE_HOLD_SECS: f32 = 6.0;
pub const LIFE_RESPAWN_SECS: f32 = 2.5;
pub const LIFE_RESPAWN_AT: f32 = LIFE_INTRO_SECS + LIFE_REVEAL_SECS + LIFE_HOLD_SECS;
pub const LIFE_SEQUENCE_SECS: f32 = LIFE_RESPAWN_AT + LIFE_RESPAWN_SECS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifeOutcome {
    Death,
    Arrest,
}

impl LifeOutcome {
    pub fn word(self) -> &'static str {
        match self {
            Self::Death => "HORS SERVICE",
            Self::Arrest => "ARRÊTÉ",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifeStage {
    Intro,
    Reveal,
    Hold,
    Respawn,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LifeSequence {
    outcome: Option<LifeOutcome>,
    elapsed: f32,
}

impl Default for LifeSequence {
    fn default() -> Self {
        Self {
            outcome: None,
            elapsed: 0.0,
        }
    }
}

impl LifeSequence {
    pub fn start(&mut self, outcome: LifeOutcome) {
        self.outcome = Some(outcome);
        self.elapsed = 0.0;
    }

    pub fn advance(&mut self, dt: f32) {
        if self.outcome.is_some() {
            self.elapsed = (self.elapsed + dt.max(0.0)).min(LIFE_SEQUENCE_SECS);
            if self.elapsed >= LIFE_SEQUENCE_SECS {
                self.outcome = None;
                self.elapsed = 0.0;
            }
        }
    }

    pub fn outcome(self) -> Option<LifeOutcome> {
        self.outcome
    }

    pub fn stage(self) -> Option<LifeStage> {
        self.outcome?;
        Some(if self.elapsed < LIFE_INTRO_SECS {
            LifeStage::Intro
        } else if self.elapsed < LIFE_INTRO_SECS + LIFE_REVEAL_SECS {
            LifeStage::Reveal
        } else if self.elapsed < LIFE_RESPAWN_AT {
            LifeStage::Hold
        } else {
            LifeStage::Respawn
        })
    }

    pub fn time_scale(self) -> f32 {
        if self.outcome.is_none() {
            1.0
        } else if self.elapsed < LIFE_INTRO_SECS {
            0.6
        } else if self.elapsed < LIFE_INTRO_SECS + LIFE_REVEAL_SECS {
            0.2
        } else {
            1.0
        }
    }

    pub fn audio_gain(self) -> f32 {
        if self.outcome.is_some() { 0.15 } else { 1.0 }
    }

    pub fn fade_alpha(self) -> f32 {
        if self.outcome.is_some() && self.elapsed >= LIFE_RESPAWN_AT {
            ((self.elapsed - LIFE_RESPAWN_AT) / LIFE_RESPAWN_SECS).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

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

/// Mode de fonctionnement d'une arme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponMode {
    Melee,
    Hitscan,
    Rocket,
    Grenade,
}

/// Une arme : dégâts, portée, cadence, munitions, prix, sensations et mode de tir.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weapon {
    pub name: &'static str,
    pub mode: WeaponMode,
    pub damage: f32,
    pub range: f32,
    pub spread: f32,
    pub interval: f32,
    pub pellets: u32,
    pub auto: bool,
    pub uses_ammo: bool,
    pub start_ammo: u32,
    pub price: u32,
    /// Taille du chargeur, durée de rechargement et munitions vendues par boîte.
    pub magazine_size: u32,
    pub reload_secs: f32,
    pub box_size: u32,
    pub box_price: u32,
    /// Hauteur du son (1 = d'origine).
    pub pitch: f32,
    /// À deux mains ?
    pub two_handed: bool,
    /// Recul permanent et à-coup initial (radians), puis récupération de l'à-coup (rad/s).
    pub recoil: f32,
    pub kick: f32,
    pub recoil_recovery: f32,
}

pub const WEAPONS: [Weapon; 8] = [
    Weapon {
        name: "Pistolet",
        mode: WeaponMode::Hitscan,
        damage: 12.0,
        range: 90.0,
        spread: 0.012,
        interval: 0.33,
        pellets: 1,
        auto: false,
        uses_ammo: true,
        start_ammo: 24,
        price: 600,
        magazine_size: 12,
        reload_secs: 1.35,
        box_size: 24,
        box_price: 60,
        pitch: 1.0,
        two_handed: false,
        recoil: 0.008,
        kick: 0.035,
        recoil_recovery: 0.9,
    },
    Weapon {
        name: "Pistolet-mitrailleur",
        mode: WeaponMode::Hitscan,
        damage: 9.0,
        range: 70.0,
        spread: 0.035,
        interval: 0.1,
        pellets: 1,
        auto: true,
        uses_ammo: true,
        start_ammo: 60,
        price: 1800,
        magazine_size: 30,
        reload_secs: 1.8,
        box_size: 60,
        box_price: 120,
        pitch: 1.35,
        two_handed: true,
        recoil: 0.002,
        kick: 0.012,
        recoil_recovery: 1.2,
    },
    Weapon {
        name: "Fusil à pompe",
        mode: WeaponMode::Hitscan,
        damage: 8.0,
        range: 35.0,
        spread: 0.09,
        interval: 0.85,
        pellets: 6,
        auto: false,
        uses_ammo: true,
        start_ammo: 16,
        price: 2500,
        magazine_size: 8,
        reload_secs: 2.4,
        box_size: 16,
        box_price: 80,
        pitch: 1.0,
        two_handed: true,
        recoil: 0.018,
        kick: 0.075,
        recoil_recovery: 0.75,
    },
    Weapon {
        name: "Couteau",
        mode: WeaponMode::Melee,
        damage: 35.0,
        range: 1.8,
        spread: 0.0,
        interval: 0.55,
        pellets: 1,
        auto: false,
        uses_ammo: false,
        start_ammo: 0,
        price: 350,
        magazine_size: 0,
        reload_secs: 0.0,
        box_size: 0,
        box_price: 0,
        pitch: 1.0,
        two_handed: false,
        recoil: 0.0,
        kick: 0.0,
        recoil_recovery: 1.0,
    },
    Weapon {
        name: "Fusil d'assaut",
        mode: WeaponMode::Hitscan,
        damage: 18.0,
        range: 120.0,
        spread: 0.018,
        interval: 0.105,
        pellets: 1,
        auto: true,
        uses_ammo: true,
        start_ammo: 120,
        price: 4200,
        magazine_size: 30,
        reload_secs: 2.1,
        box_size: 60,
        box_price: 240,
        pitch: 0.92,
        two_handed: true,
        recoil: 0.003,
        kick: 0.018,
        recoil_recovery: 1.1,
    },
    Weapon {
        name: "Fusil de précision",
        mode: WeaponMode::Hitscan,
        damage: 80.0,
        range: 250.0,
        spread: 0.001,
        interval: 1.15,
        pellets: 1,
        auto: false,
        uses_ammo: true,
        start_ammo: 20,
        price: 9000,
        magazine_size: 5,
        reload_secs: 2.8,
        box_size: 10,
        box_price: 800,
        pitch: 0.75,
        two_handed: true,
        recoil: 0.025,
        kick: 0.12,
        recoil_recovery: 0.6,
    },
    Weapon {
        name: "Lance-roquettes",
        mode: WeaponMode::Rocket,
        damage: 70.0,
        range: 160.0,
        spread: 0.0,
        interval: 1.1,
        pellets: 1,
        auto: false,
        uses_ammo: true,
        start_ammo: 6,
        price: 12_000,
        magazine_size: 1,
        reload_secs: 2.6,
        box_size: 4,
        box_price: 1200,
        pitch: 0.7,
        two_handed: true,
        recoil: 0.02,
        kick: 0.16,
        recoil_recovery: 0.55,
    },
    Weapon {
        name: "Grenade",
        mode: WeaponMode::Grenade,
        damage: 60.0,
        range: 80.0,
        spread: 0.0,
        interval: 0.7,
        pellets: 1,
        auto: false,
        uses_ammo: true,
        start_ammo: 6,
        price: 500,
        magazine_size: 1,
        reload_secs: 1.0,
        box_size: 4,
        box_price: 400,
        pitch: 1.0,
        two_handed: false,
        recoil: 0.0,
        kick: 0.025,
        recoil_recovery: 0.8,
    },
];

/// Vitesse des projectiles (m/s) et rayon de souffle (m), conformément à P71.
pub const ROCKET_SPEED: f32 = 39.0;
pub const GRENADE_SPEED: f32 = 15.0;
pub const GRENADE_FUSE: f32 = 2.6;
pub const BLAST_RADIUS: f32 = 8.0;
pub const BLAST_DAMAGE: f32 = 120.0;
pub const BLAST_CAR_PUSH: f32 = 22.0;
pub const GRENADE_RESTITUTION: f32 = 0.48;
pub const PROJECTILE_GRAVITY: f32 = 9.81;
pub const HEADSHOT_HEIGHT: f32 = 1.5;
pub const HEADSHOT_MULTIPLIER: f32 = 2.0;
pub const HEADSHOT_MARKER_SECS: f32 = 0.15;
pub const WHEEL_SLOWDOWN: f32 = 0.2;
pub const BLAST_SHAKE_RADIUS: f32 = 45.0;

pub fn projectile_speed(mode: WeaponMode) -> Option<f32> {
    match mode {
        WeaponMode::Rocket => Some(ROCKET_SPEED),
        WeaponMode::Grenade => Some(GRENADE_SPEED),
        WeaponMode::Melee | WeaponMode::Hitscan => None,
    }
}

pub fn blast_falloff(distance: f32, radius: f32) -> f32 {
    if radius <= 0.0 || distance >= radius {
        0.0
    } else {
        (1.0 - distance.max(0.0) / radius).powi(2)
    }
}

pub fn is_headshot(hit_y: f32, base_y: f32) -> bool {
    hit_y > base_y + HEADSHOT_HEIGHT
}

pub fn hit_damage(damage: f32, headshot: bool) -> f32 {
    damage * if headshot { HEADSHOT_MULTIPLIER } else { 1.0 }
}

pub fn reload_count(ammo_total: u32, loaded: u32, magazine_size: u32) -> u32 {
    magazine_size
        .saturating_sub(loaded)
        .min(ammo_total.saturating_sub(loaded))
}

pub fn bounced_velocity(velocity: [f32; 3], normal: [f32; 3], restitution: f32) -> [f32; 3] {
    let dot = velocity[0] * normal[0] + velocity[1] * normal[1] + velocity[2] * normal[2];
    if dot >= 0.0 {
        return velocity;
    }
    let factor = (1.0 + restitution.clamp(0.0, 1.0)) * dot;
    [
        velocity[0] - factor * normal[0],
        velocity[1] - factor * normal[1],
        velocity[2] - factor * normal[2],
    ]
}

/// Plafond de munitions par arme.
/// Part des dégâts d'une balle qui abîme une voiture (le reste est absorbé par la tôle).
pub const CAR_BULLET_FACTOR: f32 = 0.6;

pub const MAX_AMMO: u32 = 999;

/// Distance (m) à laquelle un tir parti à la hauteur `y` touche le sol (à zéro), s'il descend.
pub fn ground_hit(y: f32, dir_y: f32) -> Option<f32> {
    (dir_y < -1e-4).then(|| y.max(0.0) / -dir_y)
}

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

/// Quand part le coup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerStyle {
    /// Dès l'appui (couteau, tir depuis une voiture).
    Press,
    /// Tant que la détente est tenue (armes automatiques).
    Hold,
    /// Au relâché : maintenir vise, relâcher tire (armes à coup par coup, à pied).
    Release,
}

/// Style de détente d'une arme : à pied, les armes à coup par coup visent tant qu'on tient
/// Tir et tirent au relâché ; les automatiques tirent tant qu'on tient ; le couteau frappe tout
/// de suite. Au volant, rien ne change : le coup part à l'appui.
pub fn trigger_style(weapon: &Weapon, on_foot: bool) -> TriggerStyle {
    if weapon.auto {
        TriggerStyle::Hold
    } else if on_foot && weapon.mode != WeaponMode::Melee {
        TriggerStyle::Release
    } else {
        TriggerStyle::Press
    }
}

/// Verrouillage de la visée (façon GTA) : demi-angle du cône (rad) où l'on cherche une cible
/// autour du centre de l'écran, et portée maximale (m), bornée par celle de l'arme.
pub const LOCK_CONE: f32 = 0.35;
pub const LOCK_MAX_RANGE: f32 = 90.0;
/// À angle égal, la cible la plus proche gagne : pénalité (rad) par mètre de distance.
pub const LOCK_DISTANCE_WEIGHT: f32 = 0.002;
/// Hauteur visée sur la cible : la poitrine (m au-dessus des pieds).
pub const LOCK_CHEST: f32 = 1.25;
/// Décalage à la souris (rad) au-delà duquel le verrouillage lâche : on vise librement.
pub const LOCK_BREAK: f32 = 0.14;

/// Angles de vue `(lacet, tangage)` pour regarder de `from` vers `to`, dans la convention de la
/// caméra orbitale : lacet 0 vers -Z, `atan2(-x, -z)` ; tangage positif vers le bas.
pub fn view_angles(from: [f32; 3], to: [f32; 3]) -> (f32, f32) {
    let (dx, dy, dz) = (to[0] - from[0], to[1] - from[1], to[2] - from[2]);
    let flat = (dx * dx + dz * dz).sqrt();
    ((-dx).atan2(-dz), (-dy).atan2(flat))
}

/// Écart d'angle ramené dans [-π, π[ (pour aller d'un cap à l'autre par le plus court).
pub fn wrap_angle(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (angle + PI).rem_euclid(TAU) - PI
}

/// Note d'une cible possible pour le verrouillage (plus petite = meilleure) : l'angle entre le
/// regard `forward` (unitaire) et la cible vue de `from`, plus un peu de sa distance. `None` hors
/// du cône `cone`, au-delà de `range` ou collée au joueur.
pub fn lock_score(
    forward: [f32; 3],
    from: [f32; 3],
    to: [f32; 3],
    cone: f32,
    range: f32,
) -> Option<f32> {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if !(0.5..=range).contains(&dist) {
        return None;
    }
    let cos = (forward[0] * d[0] + forward[1] * d[1] + forward[2] * d[2]) / dist;
    let angle = cos.clamp(-1.0, 1.0).acos();
    (angle <= cone).then_some(angle + dist * LOCK_DISTANCE_WEIGHT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_style_follows_the_weapon_and_the_mode() {
        let style = |i: usize, on_foot| trigger_style(&WEAPONS[i], on_foot);
        // Pistolet, pompe, précision, roquette, grenade : viser puis tirer au relâché.
        for i in [0, 2, 5, 6, 7] {
            assert_eq!(style(i, true), TriggerStyle::Release, "{}", WEAPONS[i].name);
            assert_eq!(style(i, false), TriggerStyle::Press, "{}", WEAPONS[i].name);
        }
        // Pistolet-mitrailleur et fusil d'assaut : tir continu, à pied comme en voiture.
        for i in [1, 4] {
            assert_eq!(style(i, true), TriggerStyle::Hold, "{}", WEAPONS[i].name);
            assert_eq!(style(i, false), TriggerStyle::Hold, "{}", WEAPONS[i].name);
        }
        assert_eq!(style(3, true), TriggerStyle::Press, "couteau");
    }

    #[test]
    fn view_angles_match_the_orbit_camera_convention() {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-5;
        let (yaw, pitch) = view_angles([0.0; 3], [0.0, 0.0, -10.0]);
        assert!(close(yaw, 0.0) && close(pitch, 0.0));
        // Vers +X : lacet -π/2 (la caméra tourne de -90° autour de Y).
        let (yaw, _) = view_angles([0.0; 3], [5.0, 0.0, 0.0]);
        assert!(close(yaw, -std::f32::consts::FRAC_PI_2), "{yaw}");
        // Cible plus bas : tangage positif (on regarde vers le bas), 45° ici.
        let (_, pitch) = view_angles([0.0, 2.0, 0.0], [0.0, 0.0, -2.0]);
        assert!(close(pitch, std::f32::consts::FRAC_PI_4), "{pitch}");
        // Même regard que la caméra : rot_y(lacet) · rot_x(-tangage) · (-Z).
        let (from, to) = ([1.0, 1.6, 2.0], [-7.0, 0.4, 9.0]);
        let (yaw, pitch) = view_angles(from, to);
        let look = bevy::math::Quat::from_rotation_y(yaw)
            * bevy::math::Quat::from_rotation_x(-pitch)
            * bevy::math::Vec3::NEG_Z;
        let want = (bevy::math::Vec3::from(to) - bevy::math::Vec3::from(from)).normalize();
        assert!(look.distance(want) < 1e-4, "{look} {want}");
    }

    #[test]
    fn wrap_angle_takes_the_short_way() {
        use std::f32::consts::PI;
        assert!((wrap_angle(0.3) - 0.3).abs() < 1e-6);
        assert!((wrap_angle(2.0 * PI + 0.3) - 0.3).abs() < 1e-5);
        assert!((wrap_angle(PI + 0.2) - (-PI + 0.2)).abs() < 1e-5);
        assert!((wrap_angle(-PI - 0.2) - (PI - 0.2)).abs() < 1e-5);
    }

    #[test]
    fn lock_prefers_the_target_nearest_the_centre_then_the_closest() {
        let forward = [0.0, 0.0, -1.0];
        let eye = [0.0, 1.6, 0.0];
        let score = |to| lock_score(forward, eye, to, LOCK_CONE, LOCK_MAX_RANGE);
        // Pile au centre, à 20 m : bien noté.
        let centre = score([0.0, 1.6, -20.0]).expect("au centre");
        // Un peu sur le côté : moins bien.
        let side = score([4.0, 1.6, -20.0]).expect("dans le cône");
        assert!(centre < side);
        // Même angle, plus près : mieux.
        let near = score([0.0, 1.6, -8.0]).expect("devant");
        assert!(near < centre);
        // Hors du cône, derrière, trop loin ou collé au joueur : rien.
        assert_eq!(score([20.0, 1.6, -20.0]), None);
        assert_eq!(score([0.0, 1.6, 10.0]), None);
        assert_eq!(score([0.0, 1.6, -200.0]), None);
        assert_eq!(score([0.0, 1.6, -0.2]), None);
    }

    #[test]
    fn life_sequence_uses_real_time_stages_and_ends_after_respawn() {
        let mut sequence = LifeSequence::default();
        assert_eq!(sequence.time_scale(), 1.0);
        sequence.start(LifeOutcome::Arrest);
        assert_eq!(sequence.stage(), Some(LifeStage::Intro));
        assert_eq!(sequence.outcome().map(LifeOutcome::word), Some("ARRÊTÉ"));
        assert_eq!(sequence.time_scale(), 0.6);
        assert_eq!(sequence.audio_gain(), 0.15);

        sequence.advance(LIFE_INTRO_SECS);
        assert_eq!(sequence.stage(), Some(LifeStage::Reveal));
        assert_eq!(sequence.time_scale(), 0.2);
        sequence.advance(LIFE_REVEAL_SECS + LIFE_HOLD_SECS);
        assert_eq!(sequence.stage(), Some(LifeStage::Respawn));
        assert_eq!(sequence.fade_alpha(), 0.0);
        sequence.advance(LIFE_RESPAWN_SECS / 2.0);
        assert_eq!(sequence.fade_alpha(), 0.5);
        sequence.advance(LIFE_RESPAWN_SECS / 2.0);
        assert_eq!(sequence.stage(), None);
        assert_eq!(sequence.audio_gain(), 1.0);
    }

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
    fn shots_going_down_stop_on_the_ground() {
        assert_eq!(ground_hit(1.5, -0.5), Some(3.0));
        assert_eq!(ground_hit(1.5, 0.0), None);
        assert_eq!(ground_hit(1.5, 0.3), None);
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
        assert_eq!(WEAPONS.len(), 8);
        for w in WEAPONS {
            assert!(
                w.damage > 0.0 && w.interval > 0.0 && w.pellets >= 1,
                "{}",
                w.name
            );
            assert!(w.price > 0 && w.recoil >= 0.0 && w.kick >= 0.0);
            if w.uses_ammo {
                assert!(
                    w.start_ammo > 0
                        && w.box_size > 0
                        && w.magazine_size > 0
                        && w.reload_secs > 0.0
                        && w.price > w.box_price,
                    "{}",
                    w.name
                );
            } else {
                assert_eq!(w.mode, WeaponMode::Melee);
                assert_eq!(w.magazine_size, 0);
            }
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

    #[test]
    fn new_weapon_rules_match_projectile_and_headshot_requirements() {
        assert_eq!(projectile_speed(WeaponMode::Rocket), Some(39.0));
        assert_eq!(projectile_speed(WeaponMode::Grenade), Some(15.0));
        assert_eq!(projectile_speed(WeaponMode::Hitscan), None);
        assert_eq!(GRENADE_FUSE, 2.6);
        assert_eq!(BLAST_RADIUS, 8.0);
        assert_eq!(blast_falloff(0.0, BLAST_RADIUS), 1.0);
        assert!(blast_falloff(4.0, BLAST_RADIUS) > 0.0);
        assert_eq!(blast_falloff(BLAST_RADIUS, BLAST_RADIUS), 0.0);
        assert!(!is_headshot(1.5, 0.0));
        assert!(is_headshot(1.51, 0.0));
        assert_eq!(hit_damage(12.0, true), 24.0);
        assert_eq!(HEADSHOT_MARKER_SECS, 0.15);
        assert_eq!(reload_count(24, 4, 12), 8);
        assert_eq!(reload_count(12, 12, 12), 0);
        assert_eq!(reload_count(5, 5, 12), 0);
    }

    #[test]
    fn grenade_bounces_away_from_surfaces() {
        let bounced = bounced_velocity([1.0, -2.0, 0.0], [0.0, 1.0, 0.0], GRENADE_RESTITUTION);
        assert!(
            (bounced[0] - 1.0).abs() < 1e-5
                && (bounced[1] - 0.96).abs() < 1e-5
                && bounced[2] == 0.0,
            "{bounced:?}"
        );
        assert_eq!(
            bounced_velocity([1.0, 2.0, 0.0], [0.0, 1.0, 0.0], GRENADE_RESTITUTION),
            [1.0, 2.0, 0.0]
        );
    }
}
