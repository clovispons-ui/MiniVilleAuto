//! Sensations visuelles de la voiture (P32) : roues qui tournent et braquent, roulis et tangage
//! de la carrosserie, traces de pneus, fumée au dérapage, fumée et feu d'une voiture abîmée.
//! Tout est visuel : le corps physique reste verrouillé (terrain plat).

use std::collections::VecDeque;

use avian3d::prelude::{AngularVelocity, LinearVelocity};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::health::{self, Condition};
use crate::combat::particles::{ParticleEmitter, ParticleKind, ParticleSlot};
use crate::core::{GameRng, VehicleHealth, VehicleInput};

// --- Réglages -------------------------------------------------------------------------------

/// Braquage visuel maximal des roues avant (rad) et rapidité du volant (1/s).
const MAX_WHEEL_STEER: f32 = 0.5;
const STEER_RATE: f32 = 10.0;
/// Inclinaison maximale de la carrosserie (rad) et gains (rad par m/s²).
const MAX_PITCH: f32 = 0.05;
const MAX_ROLL: f32 = 0.07;
const PITCH_GAIN: f32 = 0.004;
const ROLL_GAIN: f32 = 0.0016;
/// Rapidité de lissage de l'inclinaison (1/s) et durée de mesure de l'accélération (s).
const TILT_RATE: f32 = 9.0;
const ACCEL_WINDOW: f32 = 0.06;
/// Dérapage : frein à main au-dessus de cette vitesse (m/s), ou vitesse latérale au-dessus de celle-ci.
const SKID_MIN_SPEED: f32 = 4.0;
const SKID_LATERAL: f32 = 3.0;
/// Distance entre deux traces d'une même roue (m), nombre maximal de traces dans le monde.
const MARK_SPACING: f32 = 0.45;
const MAX_MARKS: usize = 240;
const MARK_Y: f32 = 0.045;
/// Bouffées : nombre maximal vivant en même temps.
const MAX_PUFFS: usize = 90;

// --- Logique pure ---------------------------------------------------------------------------

/// Tangage et roulis (rad) de la carrosserie : `a_long` > 0 accélère (le nez se cabre),
/// < 0 freine (le nez plonge) ; `a_right` > 0 tourne à droite (la caisse penche vers la gauche,
/// côté droit plus haut). Accélérations en m/s².
pub fn hull_tilt(a_long: f32, a_right: f32) -> (f32, f32) {
    (
        (a_long * PITCH_GAIN).clamp(-MAX_PITCH, MAX_PITCH),
        (a_right * ROLL_GAIN).clamp(-MAX_ROLL, MAX_ROLL),
    )
}

/// Vrai si les pneus laissent des traces : frein à main à vitesse, ou glissement latéral fort.
pub fn is_skidding(forward: f32, lateral: f32, handbrake: bool) -> bool {
    (handbrake && forward.abs() > SKID_MIN_SPEED) || lateral.abs() > SKID_LATERAL
}

/// Angle visuel des roues avant pour une commande de direction (-1 gauche, 1 droite) :
/// l'avant du modèle est +Z, donc tourner à droite = rotation négative autour de Y.
pub fn wheel_steer_target(steer: f32) -> f32 {
    -steer.clamp(-1.0, 1.0) * MAX_WHEEL_STEER
}

// --- Composants -----------------------------------------------------------------------------

/// Marque la scène visuelle d'une voiture (enfant du corps physique).
#[derive(Component)]
pub(super) struct CarScene;

/// Carrosserie : mesure l'accélération, incline la scène, mémorise les points d'émission.
#[derive(Component)]
pub(super) struct Rig {
    car: Entity,
    base: Transform,
    pitch: f32,
    roll: f32,
    window: f32,
    prev: Vec2,
    a_long: f32,
    a_right: f32,
    /// Points de contact des roues arrière avec le sol, dans le repère de la voiture.
    rear: [Vec3; 2],
    last_mark: [Option<Vec3>; 2],
    /// Capot, dans le repère de la voiture.
    hood: Vec3,
    smoke: f32,
    damage_smoke: f32,
    fire: f32,
    /// Minuterie des gerbes d'eau des roues arrière (route mouillée).
    spray: f32,
}

impl Rig {
    pub(super) fn car(&self) -> Entity {
        self.car
    }

    pub(super) fn new(car: Entity, base: Transform, rear: [Vec3; 2], hood: Vec3) -> Self {
        Self {
            car,
            base,
            pitch: 0.0,
            roll: 0.0,
            window: 0.0,
            prev: Vec2::ZERO,
            a_long: 0.0,
            a_right: 0.0,
            rear,
            last_mark: [None; 2],
            hood,
            smoke: 0.0,
            damage_smoke: 0.0,
            fire: 0.0,
            spray: 0.0,
        }
    }
}

#[derive(Component)]
pub(super) struct Wheel {
    car: Entity,
    front: bool,
    radius: f32,
    spin: f32,
    angle: f32,
    rest: Quat,
}

impl Wheel {
    pub(super) fn new(car: Entity, front: bool, radius: f32, rest: Quat) -> Self {
        Self {
            car,
            front,
            radius,
            spin: 0.0,
            angle: 0.0,
            rest,
        }
    }
}

/// Bouffée de fumée ou de feu : montée, grossissement puis disparition (taille → 0).
#[derive(Component)]
pub(super) struct Puff {
    life: f32,
    max_life: f32,
    velocity: Vec3,
    from: f32,
    to: f32,
}

/// Matériaux et mesh partagés par tous les effets, et la file des traces au sol.
#[derive(Resource)]
pub(super) struct FxAssets {
    puff: Handle<Mesh>,
    white: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    fire: Handle<StandardMaterial>,
    mark: Handle<Mesh>,
    mark_material: Handle<StandardMaterial>,
    marks: VecDeque<Entity>,
}

pub(super) fn setup_fx(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut unlit = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        })
    };
    let white = unlit(Color::srgba(0.95, 0.95, 0.95, 0.4));
    let dark = unlit(Color::srgba(0.12, 0.12, 0.12, 0.55));
    let fire = unlit(Color::srgba(1.0, 0.45, 0.08, 0.85));
    let mark_material = unlit(Color::srgba(0.02, 0.02, 0.02, 0.5));
    commands.insert_resource(FxAssets {
        puff: meshes.add(Sphere::new(0.5).mesh().ico(1).expect("sphère de fumée")),
        white,
        dark,
        fire,
        mark: meshes.add(Plane3d::default().mesh().size(0.26, 0.6)),
        mark_material,
        marks: VecDeque::new(),
    });
}

// --- Animation ------------------------------------------------------------------------------

type CarData<'a> = (
    &'a Transform,
    &'a LinearVelocity,
    &'a AngularVelocity,
    &'a VehicleInput,
);

/// Roues : rotation selon la vitesse (bloquées par le frein à main à l'arrière), braquage à l'avant.
pub(super) fn animate_wheels(
    time: Res<Time>,
    cars: Query<CarData, Without<Wheel>>,
    mut wheels: Query<(&mut Wheel, &mut Transform)>,
) {
    let dt = time.delta_secs();
    let k = 1.0 - (-STEER_RATE * dt).exp();
    for (mut wheel, mut tf) in &mut wheels {
        let Ok((car_tf, lin, _, input)) = cars.get(wheel.car) else {
            continue;
        };
        if !(input.handbrake && !wheel.front) {
            wheel.spin += lin.dot(*car_tf.forward()) / wheel.radius * dt;
            wheel.spin = wheel.spin.rem_euclid(std::f32::consts::TAU);
        }
        if wheel.front {
            let target = wheel_steer_target(input.steer);
            wheel.angle += (target - wheel.angle) * k;
        }
        tf.rotation =
            Quat::from_rotation_y(wheel.angle) * Quat::from_rotation_x(wheel.spin) * wheel.rest;
    }
}

/// Carrosserie : mesure l'accélération sur de courtes fenêtres, puis incline la scène (lissé).
pub(super) fn tilt_hulls(
    time: Res<Time>,
    cars: Query<CarData, Without<CarScene>>,
    mut rigs: Query<(&mut Rig, &mut Transform), With<CarScene>>,
) {
    let dt = time.delta_secs();
    let k = 1.0 - (-TILT_RATE * dt).exp();
    for (mut rig, mut tf) in &mut rigs {
        let Ok((car_tf, lin, ang, _)) = cars.get(rig.car) else {
            continue;
        };
        let (vf, vl) = (lin.dot(*car_tf.forward()), lin.dot(*car_tf.right()));
        rig.window += dt;
        if rig.window >= ACCEL_WINDOW {
            rig.a_long = (vf - rig.prev.x) / rig.window;
            rig.window = 0.0;
            rig.prev = Vec2::new(vf, vl);
        }
        // Virage : accélération centripète = vitesse × rotation (un lacet positif tourne à gauche).
        rig.a_right = -ang.y * vf;
        let (pitch, roll) = hull_tilt(rig.a_long, rig.a_right);
        rig.pitch += (pitch - rig.pitch) * k;
        rig.roll += (roll - rig.roll) * k;
        tf.rotation = Quat::from_euler(EulerRot::XYZ, rig.pitch, 0.0, rig.roll) * rig.base.rotation;
    }
}

// --- Traces, fumée, feu ---------------------------------------------------------------------

fn spawn_puff(
    commands: &mut Commands,
    fx: &FxAssets,
    material: Handle<StandardMaterial>,
    at: Vec3,
    puff: Puff,
) {
    commands.spawn((
        Mesh3d(fx.puff.clone()),
        MeshMaterial3d(material),
        Transform::from_translation(at).with_scale(Vec3::splat(puff.from)),
        NotShadowCaster,
        puff,
        DespawnOnExit(crate::core::AppState::Playing),
    ));
}

/// Vitesse (m/s) au-delà de laquelle une voiture lève des gerbes sur sol mouillé : 40 km/h.
const SPRAY_SPEED: f32 = 40.0 / 3.6;
/// Humidité du sol minimale, et délai entre deux gerbes (s).
const SPRAY_MIN_WET: f32 = 0.3;
const SPRAY_EVERY: f32 = 0.07;

/// Vrai si une voiture à la vitesse longitudinale `vf` lève des gerbes sur un sol d'humidité `wet`.
pub fn spray_wanted(vf: f32, wet: f32) -> bool {
    vf.abs() > SPRAY_SPEED && wet > SPRAY_MIN_WET
}

/// Traces des roues arrière et fumée de dérapage ; fumée et feu d'une voiture abîmée.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn emit_fx(
    mut commands: Commands,
    time: Res<Time>,
    mut fx: ResMut<FxAssets>,
    mut rng: ResMut<GameRng>,
    weather: Res<crate::world::Weather>,
    cars: Query<(CarData, Option<&VehicleHealth>), (Without<CarScene>, Without<ParticleSlot>)>,
    mut rigs: Query<&mut Rig, With<CarScene>>,
    live: Query<(), With<Puff>>,
    mut particle_fx: ParticleEmitter,
) {
    let dt = time.delta_secs();
    let mut puffs = live.iter().len();
    for mut rig in &mut rigs {
        let Ok(((car_tf, lin, _, input), hp)) = cars.get(rig.car) else {
            continue;
        };
        let (vf, vl) = (lin.dot(*car_tf.forward()), lin.dot(*car_tf.right()));
        let skidding = is_skidding(vf, vl, input.handbrake);
        let yaw = Quat::from_rotation_y(car_tf.rotation.to_euler(EulerRot::YXZ).0);
        // Traces et fumée des pneus.
        rig.smoke -= dt;
        for i in 0..2 {
            let mut p = car_tf.transform_point(rig.rear[i]);
            p.y = MARK_Y;
            if !skidding {
                rig.last_mark[i] = None;
                continue;
            }
            if rig.last_mark[i].is_none_or(|q| q.distance(p) >= MARK_SPACING) {
                rig.last_mark[i] = Some(p);
                let mark = commands
                    .spawn((
                        Mesh3d(fx.mark.clone()),
                        MeshMaterial3d(fx.mark_material.clone()),
                        Transform::from_translation(p).with_rotation(yaw),
                        NotShadowCaster,
                        DespawnOnExit(crate::core::AppState::Playing),
                    ))
                    .id();
                fx.marks.push_back(mark);
                if fx.marks.len() > MAX_MARKS
                    && let Some(old) = fx.marks.pop_front()
                {
                    commands.entity(old).try_despawn(); // déjà retirée si on est repassé par le menu
                }
            }
            if rig.smoke <= 0.0 && puffs < MAX_PUFFS {
                puffs += 1;
                let drift = Vec3::new(rng.0.next_f32() - 0.5, 0.0, rng.0.next_f32() - 0.5) * 0.6;
                spawn_puff(
                    &mut commands,
                    &fx,
                    fx.white.clone(),
                    p + Vec3::Y * 0.1,
                    Puff {
                        life: 0.9,
                        max_life: 0.9,
                        velocity: Vec3::Y * 0.8 + drift,
                        from: 0.25,
                        to: 1.1,
                    },
                );
                particle_fx.emit(
                    ParticleKind::Asphalt,
                    p + Vec3::Y * 0.07,
                    drift + Vec3::Y * 0.45,
                    0.28,
                    Vec3::splat(0.08),
                    Vec3::splat(0.28),
                    0.5,
                    1.4,
                );
            }
        }
        if rig.smoke <= 0.0 {
            rig.smoke = 0.05;
        }
        // Route mouillée : gerbes d'eau derrière les roues arrière au-delà de 40 km/h.
        rig.spray -= dt;
        if spray_wanted(vf, weather.wet) && rig.spray <= 0.0 {
            rig.spray = SPRAY_EVERY;
            for (i, rear) in rig.rear.into_iter().enumerate() {
                if puffs >= MAX_PUFFS {
                    break;
                }
                puffs += 1;
                let mut p = car_tf.transform_point(rear);
                p.y = MARK_Y + 0.1;
                let back = -*car_tf.forward() * vf.signum();
                let side = *car_tf.right() * (if i == 0 { -1.0 } else { 1.0 });
                let jitter = Vec3::new(rng.0.next_f32() - 0.5, 0.0, rng.0.next_f32() - 0.5) * 0.5;
                spawn_puff(
                    &mut commands,
                    &fx,
                    fx.white.clone(),
                    p,
                    Puff {
                        life: 0.55,
                        max_life: 0.55,
                        velocity: Vec3::Y * 1.1 + back * (vf.abs() * 0.12) + side * 0.5 + jitter,
                        from: 0.15,
                        to: 0.6,
                    },
                );
            }
        }
        // Voiture abîmée : fumée sombre au capot, puis flammes.
        let condition = hp.map_or(Condition::Sound, |h| health::condition(h.hp));
        let hood = car_tf.transform_point(rig.hood);
        rig.damage_smoke -= dt;
        rig.fire -= dt;
        if condition != Condition::Sound && rig.damage_smoke <= 0.0 && puffs < MAX_PUFFS {
            puffs += 1;
            rig.damage_smoke = if condition == Condition::Smoking {
                0.12
            } else {
                0.07
            };
            let drift = Vec3::new(rng.0.next_f32() - 0.5, 0.0, rng.0.next_f32() - 0.5) * 0.8;
            spawn_puff(
                &mut commands,
                &fx,
                fx.dark.clone(),
                hood,
                Puff {
                    life: 1.6,
                    max_life: 1.6,
                    velocity: Vec3::Y * 1.6 + drift,
                    from: 0.3,
                    to: 1.3,
                },
            );
        }
        if matches!(condition, Condition::Burning | Condition::Wrecked)
            && rig.fire <= 0.0
            && puffs < MAX_PUFFS
        {
            puffs += 1;
            rig.fire = 0.06;
            let drift = Vec3::new(rng.0.next_f32() - 0.5, 0.0, rng.0.next_f32() - 0.5) * 0.5;
            spawn_puff(
                &mut commands,
                &fx,
                fx.fire.clone(),
                hood + Vec3::Y * 0.1 + drift * 0.4,
                Puff {
                    life: 0.55,
                    max_life: 0.55,
                    velocity: Vec3::Y * 1.8 + drift,
                    from: 0.45,
                    to: 0.05,
                },
            );
        }
    }
}

/// Fait vivre les bouffées : elles montent, changent de taille, puis disparaissent.
pub(super) fn update_puffs(
    mut commands: Commands,
    time: Res<Time>,
    mut puffs: Query<(Entity, &mut Puff, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (e, mut puff, mut tf) in &mut puffs {
        puff.life -= dt;
        if puff.life <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        let t = 1.0 - puff.life / puff.max_life;
        tf.translation += puff.velocity * dt;
        // Grossit jusqu'à `to` ; la fumée s'efface en rétrécissant sur la fin de sa vie.
        let size = puff.from + (puff.to - puff.from) * t;
        let fade = ((1.0 - t) * 3.0).min(1.0);
        tf.scale = Vec3::splat(size * fade.max(0.05));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spray_needs_speed_and_a_wet_road() {
        use super::spray_wanted;
        assert!(
            spray_wanted(12.0, 0.8) && spray_wanted(-12.0, 0.8),
            "aussi en marche arrière"
        );
        assert!(!spray_wanted(10.0, 0.8), "moins de 40 km/h");
        assert!(!spray_wanted(20.0, 0.1), "sol presque sec");
    }

    use super::*;

    #[test]
    fn braking_dips_the_nose_and_turning_leans_the_body() {
        let (pitch_brake, _) = hull_tilt(-20.0, 0.0);
        let (pitch_gas, _) = hull_tilt(8.0, 0.0);
        assert!(pitch_brake < 0.0 && pitch_gas > 0.0);
        let (_, roll_right) = hull_tilt(0.0, 40.0);
        let (_, roll_left) = hull_tilt(0.0, -40.0);
        assert!(roll_right > 0.0 && roll_left < 0.0);
        // Toujours borné, même à une accélération absurde.
        let (p, r) = hull_tilt(1e6, -1e6);
        assert!(p <= MAX_PITCH && r >= -MAX_ROLL);
        assert_eq!(hull_tilt(0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn skid_needs_handbrake_at_speed_or_real_slip() {
        assert!(!is_skidding(10.0, 0.5, false));
        assert!(is_skidding(10.0, 0.5, true));
        assert!(
            !is_skidding(1.0, 0.0, true),
            "frein à main à l'arrêt : pas de trace"
        );
        assert!(is_skidding(10.0, 4.0, false));
        assert!(is_skidding(-10.0, 0.0, true));
    }

    #[test]
    fn right_steer_turns_front_wheels_negative_yaw() {
        assert!(wheel_steer_target(1.0) < 0.0 && wheel_steer_target(-1.0) > 0.0);
        assert_eq!(wheel_steer_target(0.0), 0.0);
        assert_eq!(wheel_steer_target(9.0), -MAX_WHEEL_STEER);
    }
}
