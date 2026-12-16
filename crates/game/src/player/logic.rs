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

/// Distance « à ressort » de la caméra : saute tout de suite vers `target` si un mur la
/// rapproche, repart lentement (vivacité `out_rate`, 1/s) quand la voie se libère.
/// Cette asymétrie évite que la caméra clignote dans les ruelles.
pub fn spring_dist(current: f32, target: f32, out_rate: f32, dt: f32) -> f32 {
    if target <= current {
        target
    } else {
        current + (target - current) * (1.0 - (-out_rate * dt).exp())
    }
}

/// Allure du personnage, choisie d'après sa vitesse au sol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gait {
    Idle,
    Walk,
    Run,
}

/// Allure pour une vitesse (m/s) : arrêt sous `idle_below`, course au-delà de `run_above`.
pub fn gait_for_speed(speed: f32, idle_below: f32, run_above: f32) -> Gait {
    if speed < idle_below {
        Gait::Idle
    } else if speed > run_above {
        Gait::Run
    } else {
        Gait::Walk
    }
}

/// Vitesse de lecture de l'animation pour que les pieds ne glissent pas : vitesse réelle
/// divisée par la vitesse « naturelle » du cycle, bornée pour rester crédible.
pub fn playback_rate(speed: f32, clip_speed: f32) -> f32 {
    (speed / clip_speed).clamp(0.5, 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gait_thresholds() {
        assert_eq!(gait_for_speed(0.1, 0.2, 5.5), Gait::Idle);
        assert_eq!(gait_for_speed(4.0, 0.2, 5.5), Gait::Walk);
        assert_eq!(gait_for_speed(7.0, 0.2, 5.5), Gait::Run);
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
    fn spring_snaps_in_and_eases_out() {
        assert_eq!(spring_dist(4.0, 1.5, 2.0, 0.016), 1.5);
        let d = spring_dist(1.5, 4.0, 2.0, 0.016);
        assert!(d > 1.5 && d < 1.6, "repart trop vite : {d}");
        // Une seconde après, on est revenu de plus de 80 % (1 - e^-2).
        let mut d = 1.5;
        for _ in 0..60 {
            d = spring_dist(d, 4.0, 2.0, 1.0 / 60.0);
        }
        assert!(d > 3.5 && d < 4.0, "{d}");
    }

    #[test]
    fn orbit_is_behind_and_above() {
        let p = orbit_position(Vec3::ZERO, 0.0, 0.5, 4.0);
        assert!(p.z > 0.0 && p.y > 0.0);
        assert!((p.length() - 4.0).abs() < 1e-5);
    }
}
