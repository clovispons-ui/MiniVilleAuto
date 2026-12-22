//! Logique pure de la conduite arcade (sans Bevy ECS) : vitesses longitudinale, latérale, rotation.

use bevy::prelude::*;

/// Réglages de conduite, éditables dans l'inspecteur (m, s, rad).
#[derive(Resource, Reflect, Debug, Clone)]
#[reflect(Resource)]
pub struct VehicleTuning {
    /// Vitesse maximale en avant (m/s).
    pub max_speed: f32,
    /// Vitesse maximale en arrière (m/s).
    pub max_reverse: f32,
    /// Accélération moteur en avant (m/s²).
    pub engine_accel: f32,
    /// Accélération moteur en arrière (m/s²).
    pub reverse_accel: f32,
    /// Décélération au freinage (m/s²).
    pub brake_decel: f32,
    /// Décélération quand on lâche tout (m/s²).
    pub rolling_decel: f32,
    /// Traînée : fraction de la vitesse perdue par seconde.
    pub drag: f32,
    /// Adhérence latérale : fraction de la vitesse latérale retirée par seconde.
    pub grip: f32,
    /// Idem avec le frein à main (beaucoup plus faible : la voiture glisse).
    pub grip_handbrake: f32,
    /// Décélération supplémentaire du frein à main (m/s²).
    pub handbrake_decel: f32,
    /// Vitesse de rotation maximale (rad/s).
    pub max_yaw_rate: f32,
    /// Vitesse (m/s) à partir de laquelle on tourne à plein régime.
    pub steer_ref_speed: f32,
    /// Part de braquage perdue à vitesse max (0 = aucune).
    pub high_speed_steer_loss: f32,
    /// Le frein à main fait tourner plus vite (multiplicateur).
    pub handbrake_yaw_mult: f32,
    /// Empattement de la voiture de référence (m).
    pub wheelbase: f32,
    /// Masse de la voiture de référence (kg).
    pub mass: f32,
    /// Angle maximal des roues avant (rad).
    pub max_steering_angle: f32,
}

impl Default for VehicleTuning {
    fn default() -> Self {
        Self {
            max_speed: 22.0,
            max_reverse: 8.0,
            engine_accel: 9.0,
            reverse_accel: 6.0,
            brake_decel: 25.0,
            rolling_decel: 3.0,
            drag: 0.1,
            grip: 0.9,
            grip_handbrake: 0.36,
            handbrake_decel: 4.0,
            max_yaw_rate: 2.0,
            steer_ref_speed: 6.0,
            high_speed_steer_loss: 0.4,
            handbrake_yaw_mult: 1.6,
            wheelbase: 2.6,
            mass: 1300.0,
            max_steering_angle: 0.55,
        }
    }
}

/// Caractère d'un modèle de voiture : multiplicateurs appliqués aux réglages de base
/// (`VehicleTuning`). Tout à 1 = la voiture de référence (citadine). Une voiture sans
/// `Handling` (la police) conduit comme la référence.
#[derive(Component, Reflect, Debug, Clone, Copy, PartialEq)]
#[reflect(Component)]
pub struct Handling {
    /// Vitesse maximale (avant et arrière).
    pub speed: f32,
    /// Accélération du moteur.
    pub accel: f32,
    /// Puissance de freinage.
    pub brake: f32,
    /// Adhérence latérale.
    pub grip: f32,
    /// Vitesse de rotation maximale (maniabilité).
    pub steer: f32,
}

impl Default for Handling {
    fn default() -> Self {
        Self {
            speed: 1.0,
            accel: 1.0,
            brake: 1.0,
            grip: 1.0,
            steer: 1.0,
        }
    }
}

impl VehicleTuning {
    /// Réglages d'une voiture précise : les réglages de base multipliés par son `Handling`.
    pub fn with(&self, h: &Handling) -> Self {
        Self {
            max_speed: self.max_speed * h.speed,
            max_reverse: self.max_reverse * h.speed,
            engine_accel: self.engine_accel * h.accel,
            reverse_accel: self.reverse_accel * h.accel,
            brake_decel: self.brake_decel * h.brake,
            grip: self.grip * h.grip,
            max_yaw_rate: self.max_yaw_rate * h.steer,
            ..self.clone()
        }
    }
}

#[derive(Component, Default, Clone, Copy)]
pub(super) struct SteeringAngle(pub f32);

/// En dessous de cette vitesse (m/s), on considère la voiture à l'arrêt : pas de « freinage ».
const STOP_EPS: f32 = 0.3;
const STEERING_STOP_RESPONSE: f32 = 0.17;
const STEERING_RESPONSE_AT_150_KMH: f32 = 0.75;
const SPEED_150_KMH: f32 = 150.0 / 3.6;
const GRAVITY: f32 = 9.81;
const MAX_LATERAL_SLIP: f32 = 20.0_f32.to_radians();
const YAW_ASSIST_START: f32 = 5.0_f32.to_radians();

/// Rapproche `v` de zéro de `amount`, sans jamais passer de l'autre côté.
fn toward_zero(v: f32, amount: f32) -> f32 {
    v - v.clamp(-amount, amount)
}

/// Nouvelle vitesse le long de la voiture (`vf` > 0 = avant) après un pas `dt`.
pub fn step_speed(vf: f32, throttle: f32, handbrake: bool, dt: f32, t: &VehicleTuning) -> f32 {
    let throttle = throttle.clamp(-1.0, 1.0);
    let mut v = if throttle * vf < 0.0 && vf.abs() > STOP_EPS {
        toward_zero(vf, t.brake_decel * dt) // on pousse à contresens : freinage d'abord
    } else if throttle > 0.0 {
        vf + t.engine_accel * throttle * dt
    } else if throttle < 0.0 {
        vf + t.reverse_accel * throttle * dt // marche arrière une fois arrêté
    } else {
        toward_zero(vf, t.rolling_decel * dt)
    };
    v -= v * (t.drag * dt).min(1.0);
    if handbrake {
        v = toward_zero(v, t.handbrake_decel * dt);
    }
    v.clamp(-t.max_reverse, t.max_speed)
}

/// Vitesse de lacet attendue par le modèle bicyclette pour l'angle des roues avant.
pub fn bicycle_yaw_rate(forward_speed: f32, steering_angle: f32, t: &VehicleTuning) -> f32 {
    (-forward_speed / t.wheelbase * steering_angle.tan()).clamp(-t.max_yaw_rate, t.max_yaw_rate)
}

/// Réduit la poussée quand la vitesse latérale révèle une perte d'adhérence.
pub fn traction_control(throttle: f32, forward_speed: f32, lateral_speed: f32) -> f32 {
    let throttle = throttle.clamp(-1.0, 1.0);
    if throttle <= 0.0 {
        return throttle;
    }
    let slip = lateral_speed.abs().atan2(forward_speed.abs().max(1.0));
    let cut = ((slip - YAW_ASSIST_START) / (MAX_LATERAL_SLIP - YAW_ASSIST_START)).clamp(0.0, 0.65);
    throttle * (1.0 - cut)
}

/// Adhérence pneumatique selon la courbe Pacejka simplifiée du contrôleur.
pub fn tire_force(peak: f32, slip_angle: f32) -> f32 {
    peak * (1.4 * (14.0 * slip_angle).atan()).sin()
}

/// Charge verticale sur les essieux avant et arrière après transfert longitudinal.
pub fn axle_loads(mass: f32, acceleration: f32, wheelbase: f32) -> (f32, f32) {
    let total = mass * GRAVITY;
    let front =
        (total * 0.52 - mass * acceleration * 0.55 / wheelbase).clamp(total * 0.15, total * 0.85);
    (front, total - front)
}

/// Braque progressivement : 0,17 s à l'arrêt, 0,75 s à 150 km/h pour aller de butée à butée.
pub fn step_steering(
    current: f32,
    steer: f32,
    forward_speed: f32,
    dt: f32,
    t: &VehicleTuning,
) -> f32 {
    let speed_ratio = (forward_speed.abs() / SPEED_150_KMH).clamp(0.0, 1.0);
    let response = STEERING_STOP_RESPONSE
        + (STEERING_RESPONSE_AT_150_KMH - STEERING_STOP_RESPONSE) * speed_ratio;
    let target = steer.clamp(-1.0, 1.0) * t.max_steering_angle;
    let step = t.max_steering_angle * dt / response;
    current + (target - current).clamp(-step, step)
}

/// Force latérale résultante du modèle bicyclette, avec transfert de charge et frein à main.
pub fn bicycle_lateral_accel(
    forward_speed: f32,
    lateral_speed: f32,
    yaw_rate: f32,
    steering_angle: f32,
    handbrake: bool,
    front_load: f32,
    rear_load: f32,
    t: &VehicleTuning,
) -> f32 {
    let speed = forward_speed.abs().max(1.0);
    let half_wheelbase = t.wheelbase * 0.5;
    let front_slip = steering_angle - ((lateral_speed - yaw_rate * half_wheelbase) / speed).atan();
    let rear_slip = -((lateral_speed + yaw_rate * half_wheelbase) / speed).atan();
    let rear_grip = if handbrake { 0.4 } else { 1.0 };
    let front_force = tire_force(front_load * t.grip, front_slip);
    let rear_force = tire_force(rear_load * t.grip * rear_grip, rear_slip);
    (front_force + rear_force) / t.mass
}

/// Assistance de lacet au-delà de 5° de dérive, bornée par le taux de rotation du véhicule.
pub fn assisted_yaw_rate(
    target_rate: f32,
    forward_speed: f32,
    lateral_speed: f32,
    t: &VehicleTuning,
) -> f32 {
    let slip = lateral_speed.atan2(forward_speed.abs().max(1.0));
    let excess = (slip.abs() - YAW_ASSIST_START).max(0.0);
    (target_rate - slip.signum() * excess * 2.5).clamp(-t.max_yaw_rate, t.max_yaw_rate)
}

/// Nouvelle vitesse latérale : on en retire une fraction à chaque pas.
#[cfg(test)]
pub fn step_lateral(vl: f32, handbrake: bool, dt: f32, t: &VehicleTuning) -> f32 {
    let grip = if handbrake { t.grip_handbrake } else { t.grip };
    vl * (1.0 - (grip * dt).min(1.0))
}

/// Vitesse de rotation (rad/s, positive = vers la gauche vu de dessus) pour un braquage `steer`
/// (positif = droite). Proportionnelle à la vitesse, bornée par `max_yaw_rate` (× frein à main).
#[cfg(test)]
pub fn yaw_rate(steer: f32, vf: f32, handbrake: bool, t: &VehicleTuning) -> f32 {
    let speed_factor = (vf / t.steer_ref_speed).clamp(-1.0, 1.0)
        * (1.0 - t.high_speed_steer_loss * (vf.abs() / t.max_speed).min(1.0));
    let mult = if handbrake { t.handbrake_yaw_mult } else { 1.0 };
    -steer.clamp(-1.0, 1.0) * t.max_yaw_rate * mult * speed_factor
}

/// Point le plus proche de `p` sur la polyligne `points`, parmi les points que `accept` garde.
/// Renvoie `(distance², point, direction unitaire du segment)`.
pub fn closest_on_polyline(
    points: &[[f32; 2]],
    p: [f32; 2],
    accept: &impl Fn([f32; 2]) -> bool,
) -> Option<(f32, [f32; 2], [f32; 2])> {
    let mut best: Option<(f32, [f32; 2], [f32; 2])> = None;
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dz * dz;
        if len2 < 1e-6 {
            continue;
        }
        let s = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / len2).clamp(0.0, 1.0);
        let q = [a[0] + s * dx, a[1] + s * dz];
        let d2 = (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2);
        if best.is_none_or(|(bd, ..)| d2 < bd) && accept(q) {
            let len = len2.sqrt();
            best = Some((d2, q, [dx / len, dz / len]));
        }
    }
    best
}

/// Point `[x, z]` et direction de la route la plus proche de `p`, parmi les points acceptés.
pub fn nearest_road_point(
    roads: &[mapgen::types::Road],
    p: [f32; 2],
    accept: &impl Fn([f32; 2]) -> bool,
) -> Option<([f32; 2], [f32; 2])> {
    roads
        .iter()
        .filter_map(|r| closest_on_polyline(&r.points, p, accept))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, q, d)| (q, d))
}

/// Direction `[x, z]` de la route la plus proche de `p` (`None` si aucune route).
pub fn nearest_road_dir(roads: &[mapgen::types::Road], p: [f32; 2]) -> Option<[f32; 2]> {
    nearest_road_point(roads, p, &|_| true).map(|(_, d)| d)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 64.0;

    fn t() -> VehicleTuning {
        VehicleTuning::default()
    }

    #[test]
    fn default_handling_changes_nothing() {
        let base = t();
        let same = base.with(&Handling::default());
        assert_eq!(format!("{base:?}"), format!("{same:?}"));
    }

    /// Une sportive atteint 18 m/s en quelques secondes ; un camion plafonné à 16,5 m/s n’y arrive jamais.
    #[test]
    fn handling_separates_fast_and_slow_cars() {
        let fast = t().with(&Handling {
            speed: 1.6,
            accel: 1.9,
            ..default()
        });
        let slow = t().with(&Handling {
            speed: 0.75,
            accel: 0.55,
            ..default()
        });
        let time_to = |t: &VehicleTuning| {
            let mut v = 0.0;
            for i in 0..64 * 60 {
                v = step_speed(v, 1.0, false, DT, t);
                if v >= 18.0 {
                    return Some(i);
                }
            }
            None
        };
        assert!(time_to(&fast).unwrap() < 64 * 4);
        assert!(time_to(&slow).is_none(), "le camion ne dépasse pas 18 m/s");
        assert!(fast.max_speed > t().max_speed && slow.max_speed < t().max_speed);
    }

    #[test]
    fn full_throttle_reaches_but_never_exceeds_max_speed() {
        let (mut v, t) = (0.0, t());
        for _ in 0..64 * 30 {
            v = step_speed(v, 1.0, false, DT, &t);
            assert!(v <= t.max_speed);
        }
        assert!(v > t.max_speed * 0.8, "v = {v}");
    }

    #[test]
    fn reverse_is_capped_and_braking_comes_first() {
        let t = t();
        let mut v = 0.0;
        for _ in 0..64 * 30 {
            v = step_speed(v, -1.0, false, DT, &t);
        }
        assert!(v >= -t.max_reverse && v < -t.max_reverse * 0.5, "v = {v}");
        // Roulant en avant, S freine (vitesse décroît) sans passer directement en marche arrière.
        let v1 = step_speed(10.0, -1.0, false, DT, &t);
        assert!(v1 < 10.0 && v1 > 0.0);
    }

    #[test]
    fn coasting_stops_without_overshoot() {
        let t = t();
        for start in [5.0, -5.0] {
            let mut v = start;
            for _ in 0..64 * 10 {
                v = step_speed(v, 0.0, false, DT, &t);
                assert!(v * start >= 0.0, "a changé de signe : {v}");
            }
            assert_eq!(v, 0.0);
        }
    }

    #[test]
    fn handbrake_keeps_more_lateral_speed() {
        let t = t();
        assert!(step_lateral(5.0, true, DT, &t) > step_lateral(5.0, false, DT, &t));
        assert!(step_lateral(5.0, false, DT, &t) < 5.0);
        assert_eq!(step_lateral(0.0, false, DT, &t), 0.0);
    }

    #[test]
    fn tyre_curve_is_zero_at_zero_slip_and_saturates_with_the_requested_shape() {
        assert_eq!(tire_force(900.0, 0.0), 0.0);
        let slip = 0.12;
        let expected = 900.0 * (1.4 * (14.0_f32 * slip).atan()).sin();
        assert!((tire_force(900.0, slip) - expected).abs() < 1e-4);
        assert!(tire_force(900.0, 0.3) < 900.0);
    }

    #[test]
    fn steering_reaches_both_lock_times() {
        let tuning = t();
        let reach_lock = |speed, response| {
            let mut angle = 0.0;
            for _ in 0..(response * 1000.0) as usize {
                angle = step_steering(angle, 1.0, speed, 0.001, &tuning);
            }
            angle
        };
        assert!((reach_lock(0.0, 0.17) - tuning.max_steering_angle).abs() < 0.005);
        assert!((reach_lock(SPEED_150_KMH, 0.75) - tuning.max_steering_angle).abs() < 0.005);
    }

    #[test]
    fn load_transfer_and_handbrake_reduce_rear_tyre_force() {
        let tuning = t();
        let (front, rear) = axle_loads(tuning.mass, 4.0, tuning.wheelbase);
        assert!(front < tuning.mass * GRAVITY * 0.52);
        assert!((front + rear - tuning.mass * GRAVITY).abs() < 0.01);
        assert!(tire_force(rear * tuning.grip * 0.4, 0.1) < tire_force(rear * tuning.grip, 0.1));
    }

    #[test]
    fn yaw_is_zero_at_rest_signed_and_bounded() {
        let t = t();
        assert_eq!(yaw_rate(1.0, 0.0, false, &t), 0.0);
        assert!(yaw_rate(1.0, 10.0, false, &t) < 0.0); // droite = rotation horaire
        assert!(yaw_rate(1.0, -10.0, false, &t) > 0.0); // marche arrière : braquage inversé
        for v in [-8.0, 3.0, 22.0] {
            assert!(yaw_rate(1.0, v, true, &t).abs() <= t.max_yaw_rate * t.handbrake_yaw_mult);
        }
    }

    #[test]
    fn nearest_road_dir_follows_closest_segment() {
        let road = |points: Vec<[f32; 2]>| mapgen::types::Road {
            id: 1,
            nodes: vec![],
            points,
            class: String::new(),
            name: None,
            oneway: false,
            width: 6.0,
        };
        let roads = [
            road(vec![[0.0, 0.0], [100.0, 0.0]]),
            road(vec![[50.0, 20.0], [50.0, 120.0]]),
        ];
        assert_eq!(nearest_road_dir(&roads, [30.0, 3.0]), Some([1.0, 0.0]));
        assert_eq!(nearest_road_dir(&roads, [52.0, 60.0]), Some([0.0, 1.0]));
        assert_eq!(nearest_road_dir(&[], [0.0, 0.0]), None);
    }

    #[test]
    fn closest_point_on_polyline_and_filter() {
        let line = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        let all = |_| true;
        let (d2, q, dir) = closest_on_polyline(&line, [4.0, 3.0], &all).unwrap();
        assert_eq!((d2, q, dir), (9.0, [4.0, 0.0], [1.0, 0.0]));
        // Au-delà du bout : on s'arrête au dernier sommet.
        let (_, q, dir) = closest_on_polyline(&line, [12.0, 15.0], &all).unwrap();
        assert_eq!((q, dir), ([10.0, 10.0], [0.0, 1.0]));
        // Point refusé (ex. dans l'eau) : on prend le meilleur segment restant.
        let not_first = |q: [f32; 2]| q[1] > 0.5;
        let (_, q, _) = closest_on_polyline(&line, [4.0, 3.0], &not_first).unwrap();
        assert_eq!(q, [10.0, 3.0]);
        assert!(closest_on_polyline(&line, [4.0, 3.0], &|_| false).is_none());
        assert!(closest_on_polyline(&[[1.0, 1.0]], [0.0, 0.0], &all).is_none());
    }
}
