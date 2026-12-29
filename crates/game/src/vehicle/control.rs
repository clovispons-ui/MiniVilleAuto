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
    /// Angle maximal des roues avant (rad), à basse vitesse.
    pub max_steering_angle: f32,
    /// Mordant des pneus : accélération latérale maximale, en g, pour une adhérence de 1.
    pub cornering: f32,
    /// Part de cette adhérence qu'un braquage à fond demande. Sous 1, la voiture tourne sans
    /// glisser ; il faut le frein à main pour décrocher l'arrière.
    pub steer_margin: f32,
}

impl Default for VehicleTuning {
    fn default() -> Self {
        Self {
            max_speed: 22.0,
            max_reverse: 8.0,
            engine_accel: 9.0,
            reverse_accel: 6.0,
            brake_decel: 18.0,
            rolling_decel: 3.0,
            drag: 0.1,
            grip: 0.9,
            grip_handbrake: 0.36,
            handbrake_decel: 4.0,
            max_yaw_rate: 2.0,
            steer_ref_speed: 6.0,
            high_speed_steer_loss: 0.4,
            handbrake_yaw_mult: 2.0,
            wheelbase: 2.6,
            mass: 1300.0,
            max_steering_angle: 0.55,
            cornering: 1.6,
            steer_margin: 0.88,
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
/// Part de la poussée perdue à vitesse maximale : la voiture pousse fort en bas, puis s'essouffle.
const THRUST_FADE: f32 = 0.6;
/// Le volant revient au centre plus vite qu'il ne braque.
const STEERING_RETURN: f32 = 1.6;
/// Adhérence arrière frein à main serré, et sur la glisse entretenue à l'accélérateur.
const HANDBRAKE_REAR: f32 = 0.4;
const POWER_SLIDE_REAR: f32 = 0.55;
/// La glisse s'entretient entre ces deux dérives (rad) : un virage normal reste en dessous.
const SLIDE_FROM: f32 = 9.0_f32.to_radians();
const SLIDE_FULL: f32 = 20.0_f32.to_radians();
/// Entre ces deux vitesses (m/s), on passe d'une voiture qui suit exactement ses roues au modèle de
/// pneus : à l'arrêt, des roues braquées ne poussent rien.
const ROLL_ONLY: (f32, f32) = (2.5, 6.0);

/// Rapproche `v` de zéro de `amount`, sans jamais passer de l'autre côté.
fn toward_zero(v: f32, amount: f32) -> f32 {
    v - v.clamp(-amount, amount)
}

/// Nouvelle vitesse le long de la voiture (`vf` > 0 = avant) après un pas `dt`.
pub fn step_speed(vf: f32, throttle: f32, handbrake: bool, dt: f32, t: &VehicleTuning) -> f32 {
    let throttle = throttle.clamp(-1.0, 1.0);
    let mut v = if throttle * vf < 0.0 && vf.abs() > STOP_EPS {
        // On pousse à contresens : freinage d'abord, aussi fort que la gâchette est enfoncée.
        toward_zero(
            vf,
            (t.brake_decel * throttle.abs()).max(t.rolling_decel) * dt,
        )
    } else if throttle > 0.0 {
        let fade = 1.0 - THRUST_FADE * (vf / t.max_speed).clamp(0.0, 1.0).powi(2);
        vf + t.engine_accel * fade * throttle * dt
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

/// Accélération latérale (m/s²) que les pneus tiennent au plus.
pub fn lateral_grip(t: &VehicleTuning) -> f32 {
    t.grip * t.cornering * GRAVITY
}

/// Butée de braquage (rad) à cette vitesse : celle des roues en manœuvre, puis juste ce que
/// l'adhérence permet. Tourner à fond suit donc la limite des pneus au lieu de la dépasser.
pub fn steering_lock(forward_speed: f32, t: &VehicleTuning) -> f32 {
    let curvature = lateral_grip(t) * t.steer_margin / forward_speed.powi(2).max(0.01);
    (t.wheelbase * curvature).atan().min(t.max_steering_angle)
}

/// Braque progressivement : 0,17 s à l'arrêt, 0,75 s à 150 km/h pour aller du centre à la butée.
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
    let lock = steering_lock(forward_speed, t);
    let target = steer.clamp(-1.0, 1.0) * lock;
    let easing = if target.abs() < current.abs() || target * current < 0.0 {
        STEERING_RETURN
    } else {
        1.0
    };
    // Un volant braqué en manœuvre se redresse aussi vite que la voiture accélère.
    let step = lock.max(current.abs()) * easing * dt / response;
    current + (target - current).clamp(-step, step)
}

/// Adhérence de l'essieu arrière (0 à 1) : réduite par le frein à main, ou par l'accélérateur quand
/// la voiture glisse déjà franchement. On entretient ainsi une dérive lancée au frein à main ; sans
/// elle, l'arrière reste collé.
pub fn rear_grip(slip: f32, throttle: f32, handbrake: bool) -> f32 {
    if handbrake {
        return HANDBRAKE_REAR;
    }
    let t = ((slip.abs() - SLIDE_FROM) / (SLIDE_FULL - SLIDE_FROM)).clamp(0.0, 1.0);
    1.0 - (1.0 - POWER_SLIDE_REAR) * t * throttle.clamp(0.0, 1.0)
}

/// Force latérale résultante du modèle bicyclette, avec transfert de charge et adhérence arrière.
pub fn bicycle_lateral_accel(
    forward_speed: f32,
    lateral_speed: f32,
    yaw_rate: f32,
    steering_angle: f32,
    rear_grip: f32,
    front_load: f32,
    rear_load: f32,
    t: &VehicleTuning,
) -> f32 {
    let speed = forward_speed.abs().max(1.0);
    let half_wheelbase = t.wheelbase * 0.5;
    // En marche arrière, une roue braquée à droite emmène le nez à gauche.
    let way = if forward_speed < 0.0 { -1.0 } else { 1.0 };
    let front_slip =
        steering_angle * way - ((lateral_speed - yaw_rate * half_wheelbase) / speed).atan();
    let rear_slip = -((lateral_speed + yaw_rate * half_wheelbase) / speed).atan();
    let grip = t.grip * t.cornering;
    let front_force = tire_force(front_load * grip, front_slip);
    let rear_force = tire_force(rear_load * grip * rear_grip, rear_slip);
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
    let way = if forward_speed < 0.0 { -1.0 } else { 1.0 };
    (target_rate - way * slip.signum() * excess * 2.5).clamp(-t.max_yaw_rate, t.max_yaw_rate)
}

/// Ce qui définit le mouvement d'une voiture dans son propre repère.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// Vitesse vers l'avant et vers la droite (m/s).
    pub forward: f32,
    pub lateral: f32,
    /// Rotation (rad/s, positive vers la gauche vue de dessus).
    pub yaw_rate: f32,
    /// Angle des roues avant (rad, positif vers la droite).
    pub steering: f32,
}

/// Un pas de conduite. `m.yaw_rate` en entrée ne sert pas : la rotation vient du braquage.
pub fn step_car(
    m: Motion,
    throttle: f32,
    steer: f32,
    handbrake: bool,
    dt: f32,
    t: &VehicleTuning,
) -> Motion {
    let steering = step_steering(m.steering, steer, m.forward, dt, t);
    let turn = if handbrake { t.handbrake_yaw_mult } else { 1.0 };
    let yaw = bicycle_yaw_rate(m.forward, steering, t) * turn;
    // La voiture pivote autour de son essieu arrière : son centre a donc une vitesse latérale même
    // sans glisser. La glisse est ce qui s'en écarte.
    let rest = -yaw * t.wheelbase * 0.5;
    let slide = m.lateral - rest;
    let push = traction_control(throttle, m.forward, slide);
    let forward = step_speed(m.forward, push, handbrake, dt, t);
    let acceleration = if dt > 0.0 {
        (forward - m.forward) / dt
    } else {
        0.0
    };
    let (front_load, rear_load) = axle_loads(t.mass, acceleration, t.wheelbase);
    let slip = slide.atan2(forward.abs().max(1.0));
    let accel = bicycle_lateral_accel(
        forward,
        m.lateral,
        yaw,
        steering,
        rear_grip(slip, throttle, handbrake),
        front_load,
        rear_load,
        t,
    );
    // Les pneus ramènent la voiture dans l'axe, sans jamais la pousser de l'autre côté : à très
    // basse vitesse, la courbe est si raide qu'elle ferait vibrer la voiture.
    let step = accel * dt;
    let lateral = if step * slide < 0.0 {
        m.lateral + step.clamp(-slide.abs(), slide.abs())
    } else {
        m.lateral + step
    };
    let hold = lateral_grip(t) * dt;
    let rolled = m.lateral - slide.clamp(-hold, hold);
    let speed = m.forward.hypot(m.lateral);
    let tyres = ((speed - ROLL_ONLY.0) / (ROLL_ONLY.1 - ROLL_ONLY.0)).clamp(0.0, 1.0);
    let lateral = rolled + (lateral - rolled) * tyres;
    Motion {
        forward,
        lateral,
        yaw_rate: assisted_yaw_rate(yaw, forward, lateral - rest, t),
        steering,
    }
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
        let fast_lock = steering_lock(SPEED_150_KMH, &tuning);
        assert!((reach_lock(SPEED_150_KMH, 0.75) - fast_lock).abs() < 0.005);
        assert!(reach_lock(SPEED_150_KMH, 0.4) < fast_lock * 0.6);
    }

    /// Ce que montre un virage joué pas à pas, comme en jeu.
    struct Turn {
        /// Plus forte glisse de l'essieu arrière (rad) et vitesse finale (m/s).
        slip: f32,
        speed: f32,
        /// Rayon moyen du virage (m) et cap parcouru (rad).
        radius: f32,
        heading: f32,
    }

    /// Lance la voiture à `speed`, braque à fond à droite pendant `secs`.
    fn play(speed: f32, throttle: f32, handbrake: bool, secs: f32, t: &VehicleTuning) -> Turn {
        let mut m = Motion {
            forward: speed,
            ..Default::default()
        };
        let (mut slip, mut heading, mut path) = (0.0_f32, 0.0_f32, 0.0_f32);
        for _ in 0..(secs / DT) as usize {
            m = step_car(m, throttle, 1.0, handbrake, DT, t);
            let rear = m.lateral + m.yaw_rate * t.wheelbase * 0.5;
            slip = slip.max(rear.atan2(m.forward.abs().max(1.0)).abs());
            // La caisse tourne, la vitesse garde sa direction : c'est là que naît la glisse.
            let turned = m.yaw_rate * DT;
            heading += turned.abs();
            path += m.forward.hypot(m.lateral) * DT;
            let (sin, cos) = turned.sin_cos();
            (m.forward, m.lateral) = (
                m.forward * cos - m.lateral * sin,
                m.forward * sin + m.lateral * cos,
            );
        }
        Turn {
            slip,
            speed: m.forward.hypot(m.lateral),
            radius: path / heading.max(1e-3),
            heading,
        }
    }

    #[test]
    fn a_normal_turn_never_slides() {
        for grip in [0.75, 1.0, 1.3] {
            let t = t().with(&Handling { grip, ..default() });
            for speed in [4.0, 8.0, 12.0, 16.0, 21.0] {
                for throttle in [0.0, 0.5, 1.0] {
                    let turn = play(speed, throttle, false, 2.0, &t);
                    let deg = turn.slip.to_degrees();
                    assert!(
                        deg < 6.0,
                        "{speed} m/s, gaz {throttle}, adhérence {grip} : {deg:.1}°"
                    );
                }
            }
        }
    }

    /// En marche arrière, les pneus suivent aussi les roues braquées : la voiture ne dérape pas.
    #[test]
    fn a_reverse_turn_never_slides() {
        for grip in [0.75, 1.0, 1.3] {
            let t = t().with(&Handling { grip, ..default() });
            for speed in [3.0_f32, 5.0, 7.0] {
                let mut m = Motion {
                    forward: -speed,
                    ..default()
                };
                let mut worst = 0.0_f32;
                for _ in 0..128 {
                    m = step_car(m, -0.2, 0.5, false, DT, &t);
                    let slide = m.lateral + m.yaw_rate * t.wheelbase * 0.5;
                    worst = worst.max(slide.atan2(m.forward.abs().max(1.0)).abs());
                }
                assert!(
                    m.yaw_rate > 0.0,
                    "reculer roues à droite tourne le nez à gauche"
                );
                let deg = worst.to_degrees();
                assert!(deg < 6.0, "{speed} m/s, adhérence {grip} : {deg:.1}°");
            }
        }
    }

    #[test]
    fn a_light_brake_pedal_brakes_lightly() {
        let t = t();
        let lost = |pedal: f32| 20.0 - step_speed(20.0, -pedal, false, DT, &t);
        assert!(lost(0.3) < lost(0.6) && lost(0.6) < lost(1.0));
        assert!(lost(0.02) >= 20.0 - step_speed(20.0, 0.0, false, DT, &t) - 1e-4);
    }

    #[test]
    fn turns_stay_tight_in_town_and_widen_with_speed() {
        let t = t();
        let slow = play(7.0, 0.35, false, 1.5, &t);
        assert!(slow.radius < 8.5, "coin de rue : {:.1} m", slow.radius);
        let fast = play(20.0, 0.6, false, 1.5, &t);
        assert!(
            fast.radius > 20.0 && fast.radius < 45.0,
            "{:.1} m",
            fast.radius
        );
        // Un virage ne casse pas la vitesse.
        assert!(fast.speed > 15.0, "{:.1} m/s", fast.speed);
    }

    #[test]
    fn the_handbrake_still_breaks_the_rear_loose() {
        let t = t();
        for speed in [12.0, 16.0, 20.0] {
            let slide = play(speed, 0.0, true, 0.9, &t);
            assert!(
                slide.slip.to_degrees() > 15.0,
                "{speed} m/s : {:.1}°",
                slide.slip.to_degrees()
            );
            let grip = play(speed, 0.0, false, 0.9, &t);
            assert!(
                slide.heading > grip.heading * 1.15,
                "le frein à main place la voiture"
            );
        }
    }

    #[test]
    fn a_slide_ends_by_itself_and_faster_off_the_throttle() {
        let t = t();
        let settle = |throttle: f32| {
            let mut m = Motion {
                forward: 14.0,
                lateral: -7.0,
                ..Default::default()
            };
            for i in 0..64 * 5 {
                m = step_car(m, throttle, 0.0, false, DT, &t);
                let (sin, cos) = (m.yaw_rate * DT).sin_cos();
                (m.forward, m.lateral) = (
                    m.forward * cos - m.lateral * sin,
                    m.forward * sin + m.lateral * cos,
                );
                if m.lateral.abs() < 0.5 {
                    return i as f32 * DT;
                }
            }
            f32::MAX
        };
        let (lift, power) = (settle(0.0), settle(1.0));
        assert!(lift < 0.8, "{lift} s");
        assert!(power > lift && power < 2.0, "{lift} puis {power} s");
    }

    #[test]
    fn a_parked_car_does_not_tremble() {
        let t = t();
        let mut m = Motion {
            forward: 0.6,
            ..Default::default()
        };
        let mut last = m.lateral;
        for i in 0..200 {
            m = step_car(m, 0.0, 1.0, false, DT, &t);
            if i > 40 {
                assert!(
                    (m.lateral - last).abs() < 0.05,
                    "{} puis {}",
                    last,
                    m.lateral
                );
            }
            last = m.lateral;
        }
        assert!(m.lateral.abs() < 0.01 && m.forward.abs() < 0.01, "{m:?}");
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
