//! Maths pures du joueur et de la caméra (sans Bevy ECS), testées.

use std::f32::consts::{PI, TAU};

use bevy::math::{Quat, Vec2, Vec3};

use super::rig::pose::DRIVE_PELVIS;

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

/// Cap et inclinaison (`yaw`, `pitch` de la caméra) pour que `point` soit au centre de l'écran,
/// quand la caméra vise depuis `from` décalé de `side` mètres sur sa droite (0 : œil du joueur).
pub fn look_at_angles(from: Vec3, point: Vec3, side: f32) -> (f32, f32) {
    let to = point - from;
    let flat = to.x.hypot(to.z).max(1e-3);
    let turn = (side / flat).clamp(-0.9, 0.9).asin();
    let ahead = (flat * flat - side * side).max(1e-6).sqrt();
    ((-to.x).atan2(-to.z) + turn, (-to.y).atan2(ahead))
}

/// Ramène en douceur `value` dans `[min, max]` : pas de saut quand les bornes changent.
pub fn settle(value: f32, min: f32, max: f32, rate: f32, dt: f32) -> f32 {
    let goal = value.clamp(min, max);
    goal + (value - goal) * (-rate * dt).exp()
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

/// Pose de conduite de `rig::pose` (pieds à l'origine, avant +Z) : sommet du crâne et yeux d'un
/// adulte de 1,80 m. Un test vérifie que la pose les respecte.
pub(crate) const DRIVE_HEAD_TOP: f32 = 1.36;
pub(crate) const DRIVE_EYE: Vec3 = Vec3::new(0.0, 1.24, -0.28);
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

/// Hauteur (m, au-dessus du centre du corps) du point que la caméra regarde : `wanted`, ou moins
/// sous un plafond à `headroom` m.
pub fn focus_height(wanted: f32, headroom: f32) -> f32 {
    wanted.min((headroom - 0.35).max(0.3))
}

/// Inclinaison maximale (rad) d'une perche de `dist` m qui n'a que `clear` m au-dessus d'elle.
pub fn flat_pitch(clear: f32, dist: f32) -> f32 {
    ((clear - 0.05) / dist.max(0.1)).clamp(0.0, 1.0).asin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_stays_under_a_low_ceiling() {
        let dist = 4.0;
        // Avion : 2,28 m sous plafond, sphère de 0,2 m, corps centré à 0,9 m.
        for ceiling in [2.0_f32, 2.28, 3.0, 4.5] {
            let headroom = ceiling - 0.9 - 0.2;
            let up = focus_height(1.2, headroom);
            let top = up + flat_pitch(headroom - up, dist).sin() * dist;
            assert!(top < headroom, "{ceiling} m : {top} > {headroom}");
        }
        assert_eq!(focus_height(1.2, 6.0), 1.2);
        assert!(flat_pitch(6.0 - 1.2, dist) > 1.2, "dehors, rien ne change");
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
            let pelvis = fit.origin + Vec3::new(0.0, DRIVE_PELVIS.y, -DRIVE_PELVIS.z) * fit.scale;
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

    #[test]
    fn look_at_angles_puts_the_point_in_the_middle() {
        let from = Vec3::new(3.0, 2.0, -5.0);
        for point in [
            Vec3::new(20.0, 6.0, -40.0),
            Vec3::new(-9.0, 0.0, 12.0),
            Vec3::new(3.0, 1.0, 30.0),
        ] {
            for side in [0.0, 0.55] {
                let (yaw, pitch) = look_at_angles(from, point, side);
                let turn = Quat::from_rotation_y(yaw);
                let eye = from + turn * Vec3::X * side;
                let forward = turn * Quat::from_rotation_x(-pitch) * Vec3::NEG_Z;
                let off = (point - eye).normalize().dot(forward);
                assert!(off > 0.99999, "{point} décalé de {side} : {off}");
            }
        }
    }

    #[test]
    fn settle_returns_to_the_range_without_a_jump() {
        assert_eq!(settle(0.2, -0.5, 1.0, 10.0, 0.1), 0.2);
        let once = settle(-1.0, -0.5, 1.0, 10.0, 0.016);
        assert!(once > -1.0 && once < -0.9);
        assert!((settle(-1.0, -0.5, 1.0, 10.0, 2.0) + 0.5).abs() < 1e-3);
    }
}
