//! Caméra en voiture (P32) : champ de vision qui s'élargit avec la vitesse, tremblement aux chocs.

use std::f32::consts::FRAC_PI_4;

use avian3d::prelude::LinearVelocity;
use bevy::prelude::*;

use super::DrivenCar;
use crate::core::VehicleCrash;

/// Champ de vision de base (celui de Bevy) et gain maximal à pleine vitesse (rad).
const BASE_FOV: f32 = FRAC_PI_4;
const FOV_GAIN: f32 = 0.22;
/// Vitesse (m/s) du gain maximal, et rapidité du lissage (1/s).
const FOV_FULL_SPEED: f32 = 25.0;
const FOV_RATE: f32 = 4.0;
/// Tremblement : choc (m/s) qui donne le tremblement maximal, décroissance (1/s), amplitude (m).
const SHAKE_FULL_DV: f32 = 18.0;
const SHAKE_DECAY: f32 = 1.8;
const SHAKE_AMPLITUDE: f32 = 0.35;
const SHAKE_ROLL: f32 = 0.03;

/// Intensité du tremblement actuel, de 0 à 1.
#[derive(Resource, Default)]
pub(super) struct CameraShake {
    trauma: f32,
}

/// Champ de vision cible pour une vitesse (m/s) : base à l'arrêt, plus large en roulant vite.
pub fn fov_for_speed(speed: f32) -> f32 {
    BASE_FOV + FOV_GAIN * (speed.abs() / FOV_FULL_SPEED).clamp(0.0, 1.0)
}

/// Décalage `(x, y, roulis)` de la caméra pour une intensité `trauma` et un temps `t` (s) :
/// somme de sinus de fréquences distinctes, amplitude au carré (les petits chocs se voient peu).
pub fn shake_offset(trauma: f32, t: f32) -> (f32, f32, f32) {
    let a = trauma.clamp(0.0, 1.0).powi(2);
    (
        a * SHAKE_AMPLITUDE * (t * 47.0).sin(),
        a * SHAKE_AMPLITUDE * (t * 61.0 + 1.3).sin(),
        a * SHAKE_ROLL * (t * 39.0 + 2.1).sin(),
    )
}

pub(super) fn camera_feel(
    time: Res<Time>,
    mut crashes: MessageReader<VehicleCrash>,
    mut shake: ResMut<CameraShake>,
    car: Query<&LinearVelocity, DrivenCar>,
    mut cam: Single<(&mut Transform, &mut Projection), With<Camera3d>>,
) {
    let dt = time.delta_secs();
    for crash in crashes.read() {
        shake.trauma = (shake.trauma + crash.dv / SHAKE_FULL_DV).min(1.0);
    }
    shake.trauma = (shake.trauma - SHAKE_DECAY * dt).max(0.0);
    let (tf, projection) = &mut *cam;
    if let Projection::Perspective(p) = &mut **projection {
        let target = car.single().map_or(BASE_FOV, |v| fov_for_speed(v.length()));
        p.fov += (target - p.fov) * (1.0 - (-FOV_RATE * dt).exp());
    }
    if shake.trauma > 0.0 {
        let (x, y, roll) = shake_offset(shake.trauma, time.elapsed_secs());
        let (right, up) = (tf.right(), tf.up());
        tf.translation += right * x + up * y;
        tf.rotate_local_z(roll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fov_widens_with_speed_and_is_bounded() {
        assert_eq!(fov_for_speed(0.0), BASE_FOV);
        assert!(fov_for_speed(10.0) > BASE_FOV);
        assert!(fov_for_speed(25.0) > fov_for_speed(10.0));
        assert_eq!(fov_for_speed(500.0), BASE_FOV + FOV_GAIN);
        assert_eq!(fov_for_speed(-25.0), fov_for_speed(25.0));
    }

    #[test]
    fn shake_is_zero_at_rest_and_bounded() {
        assert_eq!(shake_offset(0.0, 3.0), (0.0, 0.0, 0.0));
        for i in 0..200 {
            let (x, y, r) = shake_offset(1.0, i as f32 * 0.013);
            assert!(
                x.abs() <= SHAKE_AMPLITUDE && y.abs() <= SHAKE_AMPLITUDE && r.abs() <= SHAKE_ROLL
            );
        }
        let small = shake_offset(0.3, 0.5).0.abs();
        let big = shake_offset(1.0, 0.5).0.abs();
        assert!(small < big);
    }
}
