//! Sensations de caméra (P32, P69) : FOV dynamique et tremblement aux chocs.

use std::f32::consts::PI;

use avian3d::prelude::LinearVelocity;
use bevy::prelude::*;

use super::DrivenCar;
use super::logic::critically_damped;
use crate::combat::guns::{Equipped, ExplosionShake};
use crate::combat::rules::WEAPONS;
use crate::combat::sight::Sight;
use crate::core::{DrivenBy, Player, PlayerAction, VehicleCrash};
use crate::input::Axes;
use crate::session::estate::Gear;

/// FOV à pied, puis base voiture et élargissement maximal en ligne droite et en virage (rad). En
/// visée : celui de l'arme (`Weapon::aim_fov`), ou un zoom plus léger depuis une voiture.
const FOOT_FOV: f32 = super::FOOT_FOV_DEG * PI / 180.0;
const BASE_FOV: f32 = 57.0 * PI / 180.0;
const FOV_SPEED_GAIN: f32 = 9.0 * PI / 180.0;
const FOV_TURN_GAIN: f32 = 3.0 * PI / 180.0;
const CAR_AIM_FOV: f32 = 40.0 * PI / 180.0;
/// Le champ s'ouvre à partir de la première vitesse et atteint son maximum à la seconde (m/s) ;
/// pulsation du ressort.
const FOV_FROM_SPEED: f32 = 6.0;
const FOV_FULL_SPEED: f32 = 36.0;
const FOV_SPRING_OMEGA: f32 = 9.0;
/// Plus vif pour porter l'œil à l'optique et l'en retirer.
const AIM_SPRING_OMEGA: f32 = 24.0;
/// Tremblement : choc (m/s) qui donne le tremblement maximal, décroissance (1/s), amplitude (m).
const SHAKE_FULL_DV: f32 = 18.0;
const SHAKE_DECAY: f32 = 1.8;
const SHAKE_AMPLITUDE: f32 = 0.35;
const SHAKE_ROLL: f32 = 0.03;

/// Intensité du tremblement actuel, de 0 à 1.
#[derive(Resource, Default)]
pub(super) struct CameraShake {
    trauma: f32,
    fov_velocity: f32,
}

/// Champ de vision voiture : 57° en ville, jusqu'à 9° de plus à pleine vitesse en courbe en S
/// (la route défile plus vite sur les bords) et 3° de plus en virage.
pub fn fov_for_speed(speed: f32, steering: f32) -> f32 {
    let t = ((speed.abs() - FOV_FROM_SPEED) / (FOV_FULL_SPEED - FOV_FROM_SPEED)).clamp(0.0, 1.0);
    let open = t * t * (3.0 - 2.0 * t);
    BASE_FOV + open * (FOV_SPEED_GAIN + FOV_TURN_GAIN * steering.abs().clamp(0.0, 1.0))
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

/// Retour au menu : l'écran titre ne garde pas le zoom d'une lunette.
pub(super) fn reset_fov(
    mut shake: ResMut<CameraShake>,
    mut cam: Single<&mut Projection, crate::core::MainCamera>,
) {
    *shake = CameraShake::default();
    if let Projection::Perspective(p) = &mut **cam {
        p.fov = FOOT_FOV;
    }
}

pub(super) fn camera_feel(
    time: Res<Time>,
    axes: Res<Axes>,
    action: Res<PlayerAction>,
    equipped: Res<Equipped>,
    gear: Res<Gear>,
    orbit: Res<super::OrbitCamera>,
    sight: Res<Sight>,
    mut crashes: MessageReader<VehicleCrash>,
    mut explosions: MessageReader<ExplosionShake>,
    mut shake: ResMut<CameraShake>,
    car: Query<&LinearVelocity, DrivenCar>,
    car_positions: Query<(Entity, &Transform, &DrivenBy), DrivenCar>,
    player: Single<(Entity, &Transform), With<Player>>,
    mut cam: Single<(&mut Transform, &mut Projection), (crate::core::MainCamera, Without<Player>)>,
) {
    let dt = time.delta_secs();
    for crash in crashes.read() {
        shake.trauma = (shake.trauma + crash.dv / SHAKE_FULL_DV).min(1.0);
    }
    let player_pos = car_positions
        .iter()
        .find(|(_, _, driver)| driver.0 == player.0)
        .map_or(player.1.translation, |(_, tf, _)| tf.translation);
    for explosion in explosions.read() {
        let distance = player_pos.distance(explosion.pos);
        if distance < crate::combat::rules::BLAST_SHAKE_RADIUS {
            let strength = 1.0 - distance / crate::combat::rules::BLAST_SHAKE_RADIUS;
            shake.trauma = (shake.trauma + strength * 0.8).min(1.0);
        }
    }
    shake.trauma = (shake.trauma - SHAKE_DECAY * dt).max(0.0);
    let (tf, projection) = &mut *cam;
    if let Projection::Perspective(p) = &mut **projection {
        let target = match car.single() {
            Ok(_) if sight.from_car => CAR_AIM_FOV,
            Ok(velocity) => fov_for_speed(velocity.length(), axes.steer),
            Err(_) if action.aiming => equipped
                .0
                .filter(|&i| gear.owns_weapon(i))
                .map_or(FOOT_FOV, |i| WEAPONS[i].aim_fov.to_radians()),
            Err(_) => FOOT_FOV,
        };
        let omega = if action.aiming || sight.from_car || orbit.ads() > 0.0 {
            AIM_SPRING_OMEGA
        } else {
            FOV_SPRING_OMEGA
        };
        (p.fov, shake.fov_velocity) =
            critically_damped(p.fov, shake.fov_velocity, target, omega, dt);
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
    fn fov_widens_with_speed_a_bit_more_in_turns_and_is_bounded() {
        assert_eq!(fov_for_speed(0.0, 1.0), BASE_FOV);
        assert_eq!(fov_for_speed(FOV_FROM_SPEED, 0.0), BASE_FOV);
        assert!(fov_for_speed(20.0, 0.0) > BASE_FOV);
        assert!(fov_for_speed(35.0, 0.0) > fov_for_speed(20.0, 0.0));
        assert!(fov_for_speed(20.0, 1.0) > fov_for_speed(20.0, 0.0));
        assert_eq!(
            fov_for_speed(500.0, 1.0),
            BASE_FOV + FOV_SPEED_GAIN + FOV_TURN_GAIN
        );
        assert_eq!(fov_for_speed(-25.0, 1.0), fov_for_speed(25.0, -1.0));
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
