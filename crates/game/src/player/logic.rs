//! Maths pures du joueur et de la caméra (sans Bevy ECS), testées.

use std::f32::consts::{PI, TAU};

use bevy::math::{Quat, Vec2, Vec3};

/// Vitesse au sol voulue : `input` = (droite, avant) dans [-1, 1], `yaw` = lacet de la caméra.
/// Un lacet de 0 regarde vers -Z ; la diagonale n'est pas plus rapide.
pub fn walk_velocity(input: Vec2, yaw: f32, speed: f32) -> Vec3 {
    let rot = Quat::from_rotation_y(yaw);
    let dir = rot * Vec3::new(input.x, 0.0, -input.y);
    dir.normalize_or_zero() * speed
}

/// Rapproche l'angle `current` de `target` par le plus court chemin, avec une vivacité `rate` (1/s).
pub fn ease_angle(current: f32, target: f32, rate: f32, dt: f32) -> f32 {
    let diff = (target - current + PI).rem_euclid(TAU) - PI;
    current + diff * (1.0 - (-rate * dt).exp())
}

/// Position de la caméra autour de `focus` : `yaw` autour de Y, `pitch` > 0 = au-dessus.
pub fn orbit_position(focus: Vec3, yaw: f32, pitch: f32, dist: f32) -> Vec3 {
    focus + Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch) * (Vec3::Z * dist)
}

/// Intégration exacte d'un ressort critiquement amorti à cible fixe pendant `dt`.
/// `omega` est sa pulsation en radians par seconde; le retour inclut la nouvelle vitesse.
pub fn critically_damped(
    current: f32,
    velocity: f32,
    target: f32,
    omega: f32,
    dt: f32,
) -> (f32, f32) {
    if dt <= 0.0 || omega <= 0.0 {
        return (current, velocity);
    }
    let offset = current - target;
    let decay = (-omega * dt).exp();
    let helper = (velocity + omega * offset) * dt;
    (
        target + (offset + helper) * decay,
        (velocity - omega * helper) * decay,
    )
}

/// Variante vectorielle du ressort critiquement amorti.
pub fn critically_damped_vec3(
    current: Vec3,
    velocity: Vec3,
    target: Vec3,
    omega: f32,
    dt: f32,
) -> (Vec3, Vec3) {
    let (x, vx) = critically_damped(current.x, velocity.x, target.x, omega, dt);
    let (y, vy) = critically_damped(current.y, velocity.y, target.y, omega, dt);
    let (z, vz) = critically_damped(current.z, velocity.z, target.z, omega, dt);
    (Vec3::new(x, y, z), Vec3::new(vx, vy, vz))
}

/// Ressort angulaire : choisit l'équivalent de `target` le plus proche de `current`.
pub fn critically_damped_angle(
    current: f32,
    velocity: f32,
    target: f32,
    omega: f32,
    dt: f32,
) -> (f32, f32) {
    let delta = (target - current + PI).rem_euclid(TAU) - PI;
    critically_damped(current, velocity, current + delta, omega, dt)
}

/// Allure du personnage, choisie d'après sa vitesse au sol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gait {
    Idle,
    Walk,
    Trot,
    Sprint,
}

/// Allure pour une vitesse (m/s), avec des seuils placés entre les vitesses de consigne.
pub fn gait_for_speed(speed: f32, idle_below: f32, walk_trot: f32, trot_sprint: f32) -> Gait {
    if speed < idle_below {
        Gait::Idle
    } else if speed < walk_trot {
        Gait::Walk
    } else if speed < trot_sprint {
        Gait::Trot
    } else {
        Gait::Sprint
    }
}

/// Genou dans le plan (avant, haut) pour deux os de longueur `upper` et `lower`.
/// `bend` choisit le côté du pli : -1 vers l'avant, +1 vers l'arrière.
pub fn solve_two_bone_ik(hip: Vec2, foot: Vec2, upper: f32, lower: f32, bend: f32) -> Option<Vec2> {
    if !upper.is_finite()
        || !lower.is_finite()
        || !bend.is_finite()
        || upper <= 0.0
        || lower <= 0.0
        || bend == 0.0
    {
        return None;
    }

    let delta = foot - hip;
    let distance = delta.length();
    if !distance.is_finite() || distance <= f32::EPSILON {
        return None;
    }
    let min = (upper - lower).abs() + 1e-4;
    let max = upper + lower - 1e-4;
    let distance = distance.clamp(min, max);
    let direction = delta / delta.length();
    let along = (upper * upper - lower * lower + distance * distance) / (2.0 * distance);
    let across = (upper * upper - along * along).max(0.0).sqrt();
    let perpendicular = Vec2::new(-direction.y, direction.x) * bend.signum();
    Some(hip + direction * along + perpendicular * across)
}

/// Le pied se replace si la cible a dérivé de 8,5 cm ou si le corps a tourné de 0,5 rad.
pub fn should_replant_foot(target: Vec3, planted: Vec3, yaw_delta: f32) -> bool {
    const DISTANCE: f32 = 0.085;
    const ANGLE: f32 = 0.5;
    (target - planted).length_squared() > DISTANCE * DISTANCE || yaw_delta.abs() > ANGLE
}

/// Vitesse de lecture de l'animation pour que les pieds ne glissent pas : vitesse réelle
/// divisée par la vitesse « naturelle » du cycle, bornée pour rester crédible.
pub fn playback_rate(speed: f32, clip_speed: f32) -> f32 {
    (speed / clip_speed).clamp(0.5, 2.0)
}

/// Pose du clip `Driving_Loop` (unités du modèle, pieds à l'origine, avant +Z), mesurée dans
/// `UAL1_Standard.glb` : bassin, sommet du crâne (articulation de la tête + 0,28) et yeux.
const DRIVE_PELVIS: Vec3 = Vec3::new(0.0, 0.539, -0.31);
const DRIVE_HEAD_TOP: f32 = 1.478;
const DRIVE_EYE: Vec3 = Vec3::new(0.0, 1.29, -0.25);
/// Jeu laissé entre le crâne et le toit.
const HEAD_CLEARANCE: f32 = 0.04;
/// En dessous, le conducteur aurait l'air d'un enfant : on accepte de frôler le toit.
const MIN_DRIVER_SCALE: f32 = 0.45;

/// Conducteur placé dans la voiture (repère de la voiture, avant -Z).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriverFit {
    /// Origine du modèle (ses pieds), à donner au Transform.
    pub origin: Vec3,
    pub scale: f32,
    /// Yeux, pour la caméra à la première personne.
    pub eye: Vec3,
}

/// Pose le bassin du conducteur sur `hip` et réduit sa taille (jusqu'à `max_scale`) pour que sa
/// tête reste sous `roof`. Le modèle est retourné d'un demi-tour (avant +Z vers -Z).
pub fn fit_driver(hip: Vec3, roof: f32, max_scale: f32) -> DriverFit {
    let room = roof - HEAD_CLEARANCE - hip.y;
    let scale = (room / (DRIVE_HEAD_TOP - DRIVE_PELVIS.y)).clamp(MIN_DRIVER_SCALE, max_scale);
    let turned = |v: Vec3| Vec3::new(-v.x, v.y, -v.z) * scale;
    let origin = hip - turned(DRIVE_PELVIS);
    DriverFit {
        origin,
        scale,
        eye: origin + turned(DRIVE_EYE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gait_thresholds() {
        assert_eq!(gait_for_speed(0.1, 0.2, 2.45, 4.9), Gait::Idle);
        assert_eq!(gait_for_speed(1.5, 0.2, 2.45, 4.9), Gait::Walk);
        assert_eq!(gait_for_speed(3.4, 0.2, 2.45, 4.9), Gait::Trot);
        assert_eq!(gait_for_speed(6.4, 0.2, 2.45, 4.9), Gait::Sprint);
    }

    #[test]
    fn two_bone_ik_reaches_the_foot_with_both_segments() {
        let hip = Vec2::new(0.0, 0.9);
        let foot = Vec2::new(0.18, 0.07);
        let knee = solve_two_bone_ik(hip, foot, 0.46, 0.46, -1.0).expect("solution");
        assert!(((knee - hip).length() - 0.46).abs() < 1e-4);
        assert!(((foot - knee).length() - 0.46).abs() < 1e-4);
        assert!(knee.x < 0.0, "le genou doit plier vers l'avant");
    }

    #[test]
    fn foot_replants_only_after_distance_or_turn_threshold() {
        let planted = Vec3::ZERO;
        assert!(!should_replant_foot(
            Vec3::new(0.08, 0.0, 0.0),
            planted,
            0.4
        ));
        assert!(should_replant_foot(
            Vec3::new(0.086, 0.0, 0.0),
            planted,
            0.0
        ));
        assert!(should_replant_foot(Vec3::ZERO, planted, 0.51));
    }

    #[test]
    fn playback_follows_speed() {
        assert!((playback_rate(3.0, 3.0) - 1.0).abs() < 1e-6);
        assert_eq!(playback_rate(0.3, 3.0), 0.5);
        assert_eq!(playback_rate(30.0, 3.0), 2.0);
    }

    #[test]
    fn walks_relative_to_camera() {
        let v = walk_velocity(Vec2::new(0.0, 1.0), 0.0, 4.0);
        assert!((v - Vec3::new(0.0, 0.0, -4.0)).length() < 1e-5);
        let v = walk_velocity(Vec2::new(0.0, 1.0), PI / 2.0, 4.0);
        assert!((v - Vec3::new(-4.0, 0.0, 0.0)).length() < 1e-5);
        let v = walk_velocity(Vec2::new(1.0, 1.0), 0.0, 4.0); // diagonale
        assert!((v.length() - 4.0).abs() < 1e-5);
        assert_eq!(walk_velocity(Vec2::ZERO, 1.0, 4.0), Vec3::ZERO);
    }

    #[test]
    fn eases_along_shortest_path() {
        // De 170° vers -170° : on passe par 180°, pas par 0°.
        let a = ease_angle(170f32.to_radians(), (-170f32).to_radians(), 5.0, 0.1);
        assert!(a > 170f32.to_radians());
        assert!((ease_angle(1.0, 1.0, 5.0, 0.1) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn driver_head_stays_under_the_roof() {
        let hip = Vec3::new(-0.37, -0.07, -0.24);
        for roof in [0.5, 0.63, 1.5] {
            let fit = fit_driver(hip, roof, 0.72);
            let pelvis = fit.origin + Vec3::new(0.0, 0.539, 0.31) * fit.scale;
            assert!(pelvis.distance(hip) < 1e-5, "bassin sur le siège");
            let head = fit.origin.y + DRIVE_HEAD_TOP * fit.scale;
            assert!(
                head <= roof - HEAD_CLEARANCE + 1e-5,
                "toit {roof} : tête à {head}"
            );
            assert!(
                fit.eye.y < head && fit.eye.z < pelvis.z,
                "yeux sous le crâne, devant"
            );
        }
        assert_eq!(fit_driver(hip, 9.0, 0.72).scale, 0.72);
    }

    #[test]
    fn critically_damped_spring_converges_without_overshoot() {
        let (mut value, mut velocity) = (0.0, 0.0);
        for _ in 0..120 {
            (value, velocity) = critically_damped(value, velocity, 10.0, 8.0, 1.0 / 60.0);
            assert!((0.0..=10.0).contains(&value));
        }
        assert!(value > 9.99);
        assert!(velocity.abs() < 0.01);
    }

    #[test]
    fn critically_damped_angle_uses_the_short_path() {
        let current = 170f32.to_radians();
        let target = (-170f32).to_radians();
        let (next, _) = critically_damped_angle(current, 0.0, target, 8.0, 0.1);
        assert!(next > current);
        assert!(next < PI + 0.01);
    }

    #[test]
    fn orbit_is_behind_and_above() {
        let p = orbit_position(Vec3::ZERO, 0.0, 0.5, 4.0);
        assert!(p.z > 0.0 && p.y > 0.0);
        assert!((p.length() - 4.0).abs() < 1e-5);
    }
}
