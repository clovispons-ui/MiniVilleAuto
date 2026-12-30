//! Animation procédurale des personnages : chaque pose est calculée à partir de la vitesse
//! réelle et d'un compteur de pas. Aucune animation enregistrée.
//!
//! Principe de la marche : pendant l'appui, le talon (puis la pointe) reste fixé au sol — il
//! recule exactement à la vitesse du corps — donc le pied ne glisse jamais. Pendant le balancé,
//! le pied se lève, passe devant et se pose talon d'abord. Les jambes sont résolues par une
//! cinématique inverse à deux os, et le bassin, le buste et les bras suivent le rythme
//! (rotation du bassin, bras opposés aux jambes, léger balancement).
//!
//! Tout est pur : rotations et positions dans le repère du modèle (+Z devant, +X à gauche).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::math::{Mat3, Quat, Vec2, Vec3};

use super::skeleton::{JOINTS, PARENT, Skeleton, j};

/// Au-dessous de cette vitesse (m/s), le personnage est à l'arrêt.
pub const STILL: f32 = 0.12;
/// Durée de la chute au sol (s).
pub const FALL_SECS: f32 = 0.7;

/// Rotations de chaque articulation et position du bassin, dans le repère du modèle.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    pub pelvis: Vec3,
    pub rot: [Quat; JOINTS],
}

impl Pose {
    pub fn rest(sk: &Skeleton) -> Self {
        Self {
            pelvis: sk.rest[j::PELVIS],
            rot: [Quat::IDENTITY; JOINTS],
        }
    }

    /// Position de chaque articulation (repère du modèle).
    pub fn positions(&self, sk: &Skeleton) -> [Vec3; JOINTS] {
        let mut out = [Vec3::ZERO; JOINTS];
        for i in 0..JOINTS {
            out[i] = match PARENT[i] {
                Some(p) => out[p] + self.rot[p] * sk.rest[i],
                None => self.pelvis,
            };
        }
        out
    }

    /// Rotations locales (par rapport au parent), à écrire dans les `Transform`.
    pub fn local(&self) -> [Quat; JOINTS] {
        let mut out = self.rot;
        for i in 0..JOINTS {
            if let Some(p) = PARENT[i] {
                out[i] = (self.rot[p].inverse() * self.rot[i]).normalize();
            }
        }
        out
    }

    /// Mélange : 0 = `self`, 1 = `other`.
    pub fn blend(&self, other: &Self, w: f32) -> Self {
        if w <= 0.0 {
            return self.clone();
        }
        if w >= 1.0 {
            return other.clone();
        }
        let mut out = self.clone();
        out.pelvis = self.pelvis.lerp(other.pelvis, w);
        for i in 0..JOINTS {
            out.rot[i] = self.rot[i].slerp(other.rot[i], w);
        }
        out
    }
}

/// Ce que fait le personnage en plus de marcher.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Act {
    #[default]
    Free,
    /// Vise, arme de poing à deux mains, ou arme longue (`long`) épaulée.
    Aim {
        long: bool,
    },
    /// Arme longue tenue à deux mains devant soi, canon vers le bas.
    Carry,
    PunchRight,
    PunchLeft,
    Kick,
    /// À terre : tombe puis reste allongé, sur le dos ou face contre terre.
    Down {
        face_down: bool,
    },
    /// Au volant.
    Drive,
    /// À vélo ou en scooter, mains au guidon.
    Ride {
        scooter: bool,
    },
    /// En chute libre (0), puis pendu sous une voile (1).
    Skydive {
        canopy: f32,
    },
    /// Dans l'eau : debout en pédalant, ou crawl (selon la vitesse) quand le corps est à plat.
    Swim,
    /// Monte une échelle, un bras puis l'autre.
    Climb,
    /// Assis sur un siège, mains sur les cuisses.
    Sit,
    /// Parle avec les mains.
    Talk,
    /// Mains en l'air.
    HandsUp,
    /// Menotté, mains dans le dos.
    Cuffed,
    /// Téléphone à l'oreille.
    Phone,
    /// Filme avec son téléphone, tenu à deux mains devant le visage.
    Film,
    /// Parapluie tenu devant soi.
    Umbrella,
    /// Empoigne quelqu'un, les deux mains devant soi.
    Grab,
    /// Hèle un taxi, un bras levé.
    Hail,
    /// Joue de la guitare, debout.
    Strum,
    /// Accroupi, les mains sur la tête.
    Cower,
}

impl Act {
    /// Durée du fondu vers cette action (s).
    pub fn blend_secs(self) -> f32 {
        match self {
            Act::PunchRight | Act::PunchLeft | Act::Kick => 0.06,
            Act::Down { .. } => 0.12,
            Act::Aim { .. } => 0.14,
            _ => 0.22,
        }
    }
}

/// Tout ce qui décide de la pose à une image donnée.
#[derive(Debug, Clone, Copy)]
pub struct PoseInput {
    /// Avancement du cycle (deux pas), dans [0, 1[ : pied gauche posé à 0, droit à 0,5.
    pub phase: f32,
    /// Vitesse au sol (m/s) et sa direction dans le repère du modèle (plan XZ, unitaire).
    pub speed: f32,
    pub dir: Vec2,
    /// 0 = immobile, 1 = pleine marche (adouci, pour les départs et les arrêts).
    pub moving: f32,
    /// Temps écoulé (s), pour la respiration et les gestes, et graine du personnage.
    pub time: f32,
    pub seed: f32,
    pub act: Act,
    /// Secondes depuis le début de l'action en cours.
    pub act_time: f32,
    /// Hauteur (rad) de la visée, positive vers le haut.
    pub aim_pitch: f32,
    /// Coup de recul de l'arme (1 au tir, retombe à 0).
    pub recoil: f32,
    /// Coup reçu : direction de la poussée dans le repère du modèle, longueur = intensité.
    pub flinch: Vec2,
    /// En l'air (saut) : 0 au sol, 1 jambes repliées.
    pub airborne: f32,
    /// Accroupi : 0 debout, 1 au plus bas.
    pub crouch: f32,
    /// Volant (−1 à 1), pour les mains du conducteur.
    pub steer: f32,
}

impl Default for PoseInput {
    fn default() -> Self {
        Self {
            phase: 0.0,
            speed: 0.0,
            dir: Vec2::Y,
            moving: 0.0,
            time: 0.0,
            seed: 0.0,
            act: Act::Free,
            act_time: 0.0,
            aim_pitch: 0.0,
            recoil: 0.0,
            flinch: Vec2::ZERO,
            airborne: 0.0,
            crouch: 0.0,
            steer: 0.0,
        }
    }
}

// --- Petites fonctions ---------------------------------------------------------------------------

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Rotation autour de X : positive, le haut penche vers l'avant (+Z).
fn pitch(a: f32) -> Quat {
    Quat::from_rotation_x(a)
}

fn yaw(a: f32) -> Quat {
    Quat::from_rotation_y(a)
}

fn roll(a: f32) -> Quat {
    Quat::from_rotation_z(a)
}

/// Articulation intermédiaire (genou, coude) d'une chaîne à deux os vers `target`, pliée du
/// côté `pole`. Renvoie l'articulation et l'extrémité réellement atteinte.
pub fn two_bone(root: Vec3, target: Vec3, upper: f32, lower: f32, pole: Vec3) -> (Vec3, Vec3) {
    let delta = target - root;
    let dir = delta.normalize_or(Vec3::NEG_Y);
    let dist = delta
        .length()
        .clamp((upper - lower).abs() + 1e-3, upper + lower - 1e-3);
    let along = (upper * upper - lower * lower + dist * dist) / (2.0 * dist);
    let height = (upper * upper - along * along).max(0.0).sqrt();
    let bend = (pole - dir * pole.dot(dir)).normalize_or(dir.any_orthonormal_vector());
    (root + dir * along + bend * height, root + dir * dist)
}

/// Rotation la plus courte qui amène la direction de repos (−Y) sur `dir`, appliquée après
/// `base` : garde l'orientation de `base` autour de l'os.
fn swing_to(base: Quat, dir: Vec3) -> Quat {
    let current = base * Vec3::NEG_Y;
    Quat::from_rotation_arc(current, dir.normalize_or(current)) * base
}

// --- Allure --------------------------------------------------------------------------------------

/// 0 = marche, 1 = course.
pub fn run_blend(speed: f32) -> f32 {
    smoothstep(2.0, 2.9, speed)
}

/// Pas par seconde à cette vitesse, pour un adulte de `stature` m.
pub fn cadence(speed: f32, stature: f32) -> f32 {
    let walk = 0.95 + 0.62 * speed;
    let run = 2.45 + 0.12 * speed;
    lerp(walk.clamp(1.0, 2.35), run, run_blend(speed)) * (1.8 / stature.max(1.0)).sqrt()
}

/// Longueur d'un cycle (deux pas, m).
pub fn stride(speed: f32, stature: f32) -> f32 {
    2.0 * speed / cadence(speed, stature)
}

/// Avance du compteur de pas pour `dt` secondes à `speed`.
#[cfg(test)]
pub fn phase_step(speed: f32, stature: f32, dt: f32) -> f32 {
    cadence(speed, stature) * 0.5 * dt
}

/// Part du cycle où le pied touche le sol.
fn duty(speed: f32) -> f32 {
    let run = lerp(0.40, 0.31, smoothstep(3.4, 6.5, speed));
    lerp(0.62, run, run_blend(speed))
}

/// Cible d'un pied : cheville, inclinaison (positive : pointe relevée), orteils, au sol ou non.
#[derive(Debug, Clone, Copy)]
struct Foot {
    ankle: Vec3,
    pitch: f32,
    toe: f32,
    stance: bool,
}

/// Pied `side` (+1 gauche, −1 droit) à l'instant `p` de son propre cycle (0 = pose du talon).
fn foot_path(sk: &Skeleton, p: f32, side: f32, speed: f32, dir: Vec3) -> Foot {
    let s = sk.build.stature;
    let run = run_blend(speed);
    let d = duty(speed);
    let travel = d * stride(speed, s);
    let ahead = lerp(0.42, 0.34, run) * travel;
    let track = lerp(0.047, 0.026, run) * s * if sk.build.female { 0.85 } else { 1.0 };
    // Les mouvements de cheville sont ceux de la marche avant ; moins marqués de côté.
    let forward = dir.z.max(0.0);
    let heel = sk.heel_from_ankle();
    let ball = sk.ball_from_ankle();
    let base = Vec3::X * side * track;

    let strike_pitch = lerp(0.28, 0.06, run) * forward;
    let toe_off = lerp(-0.72, -0.95, run) * forward;
    // Pied posé : le talon est fixe au sol, puis, talon levé, la plante l'est.
    let planted = |t: f32| -> (Vec3, f32) {
        let heel_at = base + dir * (ahead - travel * t);
        let landing = lerp(0.14, 0.07, run);
        let heel_off = lerp(0.48, 0.30, run);
        let pitch = if t < landing {
            strike_pitch * (1.0 - t / landing).powi(2)
        } else if t > heel_off {
            toe_off * ((t - heel_off) / (1.0 - heel_off)).powf(1.9)
        } else {
            0.0
        };
        let r = Quat::from_rotation_x(-pitch);
        let ankle = if pitch >= 0.0 {
            heel_at + r * -heel
        } else {
            heel_at + (ball - heel) + r * -ball
        };
        (ankle, pitch)
    };
    if p < d {
        let (ankle, pitch) = planted(p / d);
        return Foot {
            ankle,
            pitch,
            toe: pitch.max(0.0),
            stance: true,
        };
    }
    let t = (p - d) / (1.0 - d);
    let (from, from_pitch) = planted(1.0);
    let (to, to_pitch) = planted(0.0);
    // Le pied quitte et retrouve le sol à la vitesse de celui-ci (tangentes `m`), donc il ne le
    // frotte pas. En course, il traîne derrière en montant (talon vers la fesse) puis file devant.
    let m = -((1.0 - d) / d).min(0.9);
    let u = lerp(t, smoothstep(-0.1, 1.0, t) * t.powf(0.35), run * 0.6);
    let slide =
        u * u * (3.0 - 2.0 * u) + m * (u * u * u - 2.0 * u * u + u) + m * (u * u * u - u * u);
    let lift = lerp(0.045 + 0.028 * speed, 0.10 + 0.07 * speed, run) * (s / 1.8);
    let peak = lerp(0.80, 0.62, run);
    let height =
        lerp(from.y, to.y, slide.clamp(0.0, 1.0)) + lift * (PI * t.powf(peak)).sin().max(0.0);
    let at = from.lerp(to, slide);
    let drag = lerp(0.0, -0.35, run) * (PI * t).sin();
    let pitch = lerp(from_pitch, to_pitch, smoothstep(0.0, 0.8, t)) + drag * forward;
    Foot {
        ankle: Vec3::new(at.x, height, at.z),
        pitch,
        toe: pitch * 0.5,
        stance: false,
    }
}

/// Résout une jambe : cuisse, tibia, pied, orteils.
fn solve_leg(
    pose: &mut Pose,
    sk: &Skeleton,
    joints: [usize; 4],
    hip: Vec3,
    foot: Foot,
    foot_yaw: f32,
    pole: Vec3,
) {
    let [thigh, shin, foot_j, toe_j] = joints;
    let (knee, end) = two_bone(hip, foot.ankle, sk.thigh(), sk.shin(), pole);
    let up = swing_to(yaw(foot_yaw * 0.5), knee - hip);
    let low = swing_to(up, end - knee);
    pose.rot[thigh] = up;
    pose.rot[shin] = low;
    pose.rot[foot_j] = yaw(foot_yaw) * pitch(-foot.pitch);
    pose.rot[toe_j] = yaw(foot_yaw) * pitch(-foot.toe);
}

const LEG_L: [usize; 4] = [j::THIGH_L, j::SHIN_L, j::FOOT_L, j::TOE_L];
const LEG_R: [usize; 4] = [j::THIGH_R, j::SHIN_R, j::FOOT_R, j::TOE_R];
const ARM_L: [usize; 3] = [j::UPPER_ARM_L, j::FOREARM_L, j::HAND_L];
const ARM_R: [usize; 3] = [j::UPPER_ARM_R, j::FOREARM_R, j::HAND_R];

/// Angles d'un bras par rapport au buste : flexion de l'épaule (vers l'avant), écart du corps,
/// flexion du coude, rotation de l'avant-bras vers l'intérieur.
#[derive(Clone, Copy)]
struct ArmAngles {
    flex: f32,
    spread: f32,
    elbow: f32,
    inward: f32,
}

fn pose_arm(pose: &mut Pose, joints: [usize; 3], side: f32, a: ArmAngles) {
    let chest = pose.rot[j::CHEST];
    let upper = chest * roll(side * a.spread) * pitch(-a.flex);
    let lower = upper * yaw(-side * a.inward) * pitch(-a.elbow);
    pose.rot[joints[0]] = upper;
    pose.rot[joints[1]] = lower;
    // Main détendue : un peu fermée vers l'intérieur.
    pose.rot[joints[2]] = lower * roll(-side * 0.06) * pitch(-0.12);
}

/// Bras tendu vers `target` (repère du modèle), coude du côté `pole`.
fn reach_arm(pose: &mut Pose, sk: &Skeleton, joints: [usize; 3], target: Vec3, pole: Vec3) -> Vec3 {
    let positions = pose.positions(sk);
    let shoulder = positions[joints[0]];
    let (elbow, end) = two_bone(shoulder, target, sk.upper_arm(), sk.forearm(), pole);
    let upper = swing_to(pose.rot[j::CHEST], elbow - shoulder);
    let lower = swing_to(upper, end - elbow);
    pose.rot[joints[0]] = upper;
    pose.rot[joints[1]] = lower;
    pose.rot[joints[2]] = lower;
    end
}

/// Orientation d'une main qui pointe les doigts vers `dir`, pouce vers le haut.
fn hand_facing(dir: Vec3) -> Quat {
    let y = -dir.normalize_or(Vec3::Z);
    let up = Vec3::Y - y * y.dot(Vec3::Y);
    let z = up.normalize_or(Vec3::Z);
    let x = y.cross(z);
    Quat::from_mat3(&Mat3::from_cols(x, y, z)).normalize()
}

/// Accroupi, le bassin descend d'autant (m, pour 1,80 m).
const CROUCH_DROP: f32 = 0.42;

// --- Pose de base : marche, course, repos --------------------------------------------------------

/// Marche, course ou station debout.
fn locomotion(sk: &Skeleton, i: &PoseInput) -> Pose {
    let s = sk.build.stature;
    let k = s / 1.8;
    let run = run_blend(i.speed);
    let w = i.moving.clamp(0.0, 1.0);
    let ph = i.phase.rem_euclid(1.0);
    let dir = Vec3::new(i.dir.x, 0.0, i.dir.y).normalize_or(Vec3::Z);
    let low = i.crouch.clamp(0.0, 1.0);

    let mut pose = Pose::rest(sk);
    // Station debout : appui qui passe lentement d'une jambe à l'autre, respiration.
    let sway = (TAU * 0.11 * i.time + i.seed * TAU).sin();
    let breath = (TAU * 0.27 * i.time + i.seed * 3.0).sin();
    let bob_walk = (0.012 + 0.009 * i.speed) * -(2.0 * TAU * (ph - 0.06)).cos();
    let bob_run = (0.030 + 0.005 * i.speed) * -(2.0 * TAU * (ph - 0.18)).cos();
    let crouch = lerp(0.014, 0.050 + 0.008 * i.speed, run);
    let bob = lerp(bob_walk, bob_run, run) - crouch;
    let lateral = lerp(0.022, 0.010, run) * (TAU * (ph - 0.06)).sin();
    pose.pelvis = sk.rest[j::PELVIS]
        + Vec3::new(
            lerp(0.012 * sway, lateral, w) * k,
            (lerp(-0.008 + 0.001 * breath, bob, w) - CROUCH_DROP * low) * k,
            -0.06 * low * k,
        );

    let hip_yaw = -lerp(0.10, 0.14, run) * (TAU * ph).cos() * w;
    let hip_roll = lerp(0.035 * sway, 0.05 * (TAU * (ph - 0.06)).sin(), w);
    let tilt = lerp(0.02, lerp(0.05, 0.16, run), w) + 0.30 * low;
    pose.rot[j::PELVIS] = yaw(hip_yaw) * pitch(tilt) * roll(hip_roll);

    // Buste : penché dans la course, tourné à l'opposé du bassin, tête stable.
    let lean = lerp(
        0.03 + 0.012 * breath,
        lerp(0.05, 0.12 + 0.018 * i.speed, run),
        w,
    );
    let chest_yaw = lerp(0.0, lerp(0.09, 0.20, run) * (TAU * ph).cos(), w);
    let chest = yaw(chest_yaw)
        * pitch(lean + 0.50 * low + i.flinch.y * 0.45)
        * roll(-hip_roll * 0.6 - i.flinch.x * 0.45);
    pose.rot[j::CHEST] = chest;
    pose.rot[j::SPINE] = pose.rot[j::PELVIS].slerp(chest, 0.5);
    let look = 0.38 * (TAU * 0.06 * i.time + i.seed * 11.0).sin() * (1.0 - w);
    let head = yaw(look) * pitch(lean * 0.35 + 0.02 * (TAU * 2.0 * ph).cos() * w);
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = chest.slerp(head, 0.5);

    // Pieds.
    let ankle = sk.ankle_height();
    let mut feet = [0.0_f32, 0.5].map(|offset| {
        let side = if offset == 0.0 { 1.0 } else { -1.0 };
        let gait = foot_path(
            sk,
            (ph + offset).rem_euclid(1.0),
            side,
            i.speed.max(0.3),
            dir,
        );
        // Accroupi, un pied devant l'autre.
        let apart = lerp(0.018, 0.12, low);
        let still = Vec3::new(side * lerp(0.058, 0.075, low) * s, ankle, side * apart * s);
        Foot {
            ankle: still.lerp(gait.ankle, w),
            pitch: gait.pitch * w,
            toe: gait.toe * w,
            stance: gait.stance || w < 0.5,
        }
    });
    if i.airborne > 0.0 {
        let a = i.airborne.clamp(0.0, 1.0);
        for (foot, side) in feet.iter_mut().zip([1.0_f32, -1.0]) {
            let tucked = Vec3::new(
                side * 0.05 * s,
                pose.pelvis.y - 0.62 * (sk.thigh() + sk.shin()),
                0.10 * s + side * 0.05 * s,
            );
            foot.ankle = foot.ankle.lerp(tucked, a);
            foot.pitch = lerp(foot.pitch, -0.5, a);
            foot.toe = lerp(foot.toe, -0.2, a);
            foot.stance = false;
        }
    }
    // Le bassin ne monte jamais plus haut que ce que permettent les jambes en appui.
    let reach = (sk.thigh() + sk.shin()) * 0.997;
    for (foot, thigh) in feet.iter().zip([j::THIGH_L, j::THIGH_R]) {
        if !foot.stance {
            continue;
        }
        let hip = pose.pelvis + pose.rot[j::PELVIS] * sk.rest[thigh];
        let flat = Vec2::new(hip.x - foot.ankle.x, hip.z - foot.ankle.z).length();
        let max_up = foot.ankle.y + (reach * reach - flat * flat).max(0.04).sqrt();
        if hip.y > max_up {
            pose.pelvis.y -= hip.y - max_up;
        }
    }
    let toe_out = lerp(0.16, 0.10, w);
    for (foot, joints, side) in [(feet[0], LEG_L, 1.0), (feet[1], LEG_R, -1.0)] {
        let hip = pose.pelvis + pose.rot[j::PELVIS] * sk.rest[joints[0]];
        let pole = (Vec3::Z * 1.0 + Vec3::X * side * 0.12).normalize();
        solve_leg(&mut pose, sk, joints, hip, foot, side * toe_out, pole);
    }

    // Bras : à l'opposé des jambes, coudes pliés en course.
    let amp = lerp(0.08 + 0.15 * i.speed, 0.52 + 0.03 * i.speed, run);
    let girth = (sk.build.girth - 1.0).max(0.0) * 0.6;
    for (joints, side, offset) in [(ARM_L, 1.0_f32, 0.5), (ARM_R, -1.0, 0.0)] {
        let swing = (TAU * (ph - offset - 0.04)).cos();
        let gait = ArmAngles {
            flex: lerp(0.03, 0.12, run) + amp * swing,
            spread: lerp(0.07, 0.11, run) + girth,
            elbow: lerp(0.20 + 0.20 * swing.max(0.0), 1.55 + 0.18 * swing, run),
            inward: lerp(0.05, 0.30, run),
        };
        let still = ArmAngles {
            flex: 0.04 + 0.015 * breath,
            spread: 0.08 + girth + 0.01 * side * sway,
            elbow: 0.20 + 0.02 * breath,
            inward: 0.12,
        };
        let jump = i.airborne.clamp(0.0, 1.0);
        let a = ArmAngles {
            flex: lerp(lerp(still.flex, gait.flex, w), 0.5, jump) - i.flinch.y * 0.3 + 0.35 * low,
            spread: lerp(lerp(still.spread, gait.spread, w), 0.7, jump),
            elbow: lerp(lerp(still.elbow, gait.elbow, w), 0.8, jump)
                + i.flinch.length() * 0.6
                + 0.55 * low,
            inward: lerp(still.inward, gait.inward, w),
        };
        pose_arm(&mut pose, joints, side, a);
    }
    pose
}

// --- Actions -------------------------------------------------------------------------------------

/// Hauteur des yeux et du menton au repos (m).
fn eye_height(sk: &Skeleton) -> f32 {
    0.935 * sk.build.stature
}

fn aim(base: Pose, sk: &Skeleton, i: &PoseInput, long: bool) -> Pose {
    let mut pose = base;
    let k = sk.build.stature / 1.8;
    let kick = i.recoil.clamp(0.0, 1.0);
    let elevation = i.aim_pitch + 0.10 * kick;
    let dir = Vec3::new(0.0, elevation.sin(), elevation.cos());
    // Arme longue : épaule gauche en avant ; arme de poing : de face.
    let turn = if long { -0.45 } else { 0.0 };
    let chest = yaw(turn) * pitch(0.06 - 0.35 * elevation - 0.06 * kick);
    pose.rot[j::CHEST] = chest;
    pose.rot[j::SPINE] = pose.rot[j::PELVIS].slerp(chest, 0.6);
    let head = pitch(-elevation * 0.8 + if long { 0.12 } else { 0.03 })
        * roll(if long { -0.12 } else { 0.0 });
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = chest.slerp(head, 0.6);
    let positions = pose.positions(sk);
    let shoulder = positions[j::UPPER_ARM_R];
    let back = -dir * 0.035 * kick;
    if long {
        let grip = shoulder + dir * 0.25 * k + Vec3::new(0.05, 0.025, 0.0) * k + back;
        let support = grip + dir * 0.21 * k + Vec3::new(0.02, 0.015, 0.0) * k;
        reach_arm(&mut pose, sk, ARM_R, grip, Vec3::new(-0.7, -0.6, -0.2));
        reach_arm(&mut pose, sk, ARM_L, support, Vec3::new(0.5, -1.0, 0.0));
        pose.rot[j::HAND_R] = hand_facing(dir);
        pose.rot[j::HAND_L] = hand_facing(dir) * roll(FRAC_PI_2 * 0.8);
    } else {
        let eyes =
            Vec3::new(0.0, eye_height(sk) - 0.07 * k, 0.0) + pose.pelvis - sk.rest[j::PELVIS];
        let grip = eyes + dir * 0.50 * k + Vec3::new(-0.02, 0.0, 0.0) * k + back;
        let support = grip + Vec3::new(0.035, -0.02, -0.01) * k;
        reach_arm(&mut pose, sk, ARM_R, grip, Vec3::new(-1.0, -0.8, 0.0));
        reach_arm(&mut pose, sk, ARM_L, support, Vec3::new(1.0, -0.8, 0.0));
        pose.rot[j::HAND_R] = hand_facing(dir);
        pose.rot[j::HAND_L] = hand_facing(dir) * roll(0.7);
    }
    pose
}

/// Arme longue en marche : crosse contre la hanche droite, canon vers le sol à gauche.
fn carry(base: Pose, sk: &Skeleton) -> Pose {
    let mut pose = base;
    let k = sk.build.stature / 1.8;
    let origin = pose.pelvis - sk.rest[j::PELVIS];
    let turn = pose.rot[j::CHEST];
    let dir = (turn * Vec3::new(0.55, -0.42, 0.72)).normalize();
    let grip = origin + turn * (Vec3::new(-0.14, 1.12, 0.20) * k);
    let support = grip + dir * 0.21 * k + Vec3::Y * 0.01 * k;
    reach_arm(&mut pose, sk, ARM_R, grip, Vec3::new(-0.8, -0.8, -0.6));
    reach_arm(&mut pose, sk, ARM_L, support, Vec3::new(0.9, -0.8, -0.2));
    pose.rot[j::HAND_R] = hand_facing(dir);
    pose.rot[j::HAND_L] = hand_facing(dir) * roll(FRAC_PI_2 * 0.8);
    pose
}

/// Avancement 0 → 1 → 0 d'un coup : départ, impact, retour.
fn strike_curve(t: f32, start: f32, impact: f32, hold: f32, end: f32) -> f32 {
    if t < start {
        0.0
    } else if t < impact {
        smoothstep(start, impact, t)
    } else if t < hold {
        1.0
    } else {
        1.0 - smoothstep(hold, end, t)
    }
}

fn punch(base: Pose, sk: &Skeleton, i: &PoseInput, right: bool) -> Pose {
    let mut pose = base;
    let k = sk.build.stature / 1.8;
    let side = if right { -1.0 } else { 1.0 };
    let e = strike_curve(i.act_time, 0.05, 0.15, 0.20, 0.42);
    // Épaule qui frappe en avant.
    let turn = -side * lerp(-0.25, 0.65, e);
    let chest = yaw(turn) * pitch(0.12 + 0.05 * e);
    pose.rot[j::CHEST] = chest;
    pose.rot[j::SPINE] = pose.rot[j::PELVIS].slerp(chest, 0.5);
    let head = pitch(0.1);
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = chest.slerp(head, 0.5);
    let chin = pose.pelvis - sk.rest[j::PELVIS] + Vec3::new(0.0, 0.86 * sk.build.stature, 0.0);
    let guard = |s: f32| chin + Vec3::new(s * 0.09, -0.02, 0.20) * k;
    let hit = chin + Vec3::new(-side * 0.02, -0.06, 0.62) * k;
    let (strike, rest) = if right {
        (ARM_R, ARM_L)
    } else {
        (ARM_L, ARM_R)
    };
    let target = guard(side).lerp(hit, e);
    reach_arm(&mut pose, sk, strike, target, Vec3::new(side, -0.8, -0.2));
    reach_arm(
        &mut pose,
        sk,
        rest,
        guard(-side),
        Vec3::new(-side, -0.9, -0.1),
    );
    pose
}

fn kick(base: Pose, sk: &Skeleton, i: &PoseInput) -> Pose {
    let mut pose = base;
    let k = sk.build.stature / 1.8;
    let raise = strike_curve(i.act_time, 0.0, 0.13, 0.35, 0.65);
    let extend = strike_curve(i.act_time, 0.13, 0.25, 0.30, 0.45);
    pose.pelvis += Vec3::new(0.02, -0.03, -0.05) * raise * k;
    let hips = pitch(-0.25 * raise) * yaw(0.25 * raise);
    pose.rot[j::PELVIS] = hips;
    let chest = pitch(-0.22 * raise) * yaw(-0.15 * raise);
    pose.rot[j::CHEST] = chest;
    pose.rot[j::SPINE] = hips.slerp(chest, 0.5);
    let head = pitch(0.05);
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = chest.slerp(head, 0.5);
    // Jambe d'appui (gauche).
    let ankle = sk.ankle_height();
    let hip_l = pose.pelvis + hips * sk.rest[j::THIGH_L];
    let foot = Foot {
        ankle: Vec3::new(0.055 * sk.build.stature, ankle, 0.0),
        pitch: 0.0,
        toe: 0.0,
        stance: true,
    };
    solve_leg(&mut pose, sk, LEG_L, hip_l, foot, 0.4, Vec3::Z);
    let hip_r = pose.pelvis + hips * sk.rest[j::THIGH_R];
    let up = hip_r + Vec3::new(0.0, -0.38, 0.40) * k;
    let out = hip_r + Vec3::new(0.02, 0.02, 0.86) * k;
    let start = Vec3::new(-0.055 * sk.build.stature, ankle, -0.05);
    let foot = Foot {
        ankle: start.lerp(up, raise).lerp(out, extend),
        pitch: lerp(-0.4 * raise, 1.2, extend),
        toe: 0.0,
        stance: false,
    };
    solve_leg(
        &mut pose,
        sk,
        LEG_R,
        hip_r,
        foot,
        -0.05,
        Vec3::Z + Vec3::Y * 0.4,
    );
    pose_arm(
        &mut pose,
        ARM_L,
        1.0,
        ArmAngles {
            flex: 0.7,
            spread: 0.35,
            elbow: 1.5,
            inward: 0.4,
        },
    );
    pose_arm(
        &mut pose,
        ARM_R,
        -1.0,
        ArmAngles {
            flex: -0.2,
            spread: 0.4,
            elbow: 1.1,
            inward: 0.2,
        },
    );
    pose
}

/// Chute, puis gisant. Le corps entier bascule autour du bassin, qui tombe au sol.
fn down(base: Pose, sk: &Skeleton, i: &PoseInput, face_down: bool) -> Pose {
    let s = sk.build.stature;
    let u = (i.act_time / FALL_SECS).clamp(0.0, 1.0);
    let fall = u * u;
    // Pose allongée, d'abord décrite debout puis basculée.
    let mut lying = Pose::rest(sk);
    let r = i.seed * 7.0;
    // Bras posés à plat : ils restent dans le plan du corps, l'un replié vers la tête.
    for (joints, side, spread, elbow) in [
        (ARM_L, 1.0_f32, 0.85 + 0.25 * r.cos(), 1.0 + 0.3 * r.sin()),
        (ARM_R, -1.0, 0.45 + 0.25 * (r * 2.3).cos().abs(), -0.35),
    ] {
        // Un peu décollés du sol, qui est derrière (sur le dos) ou devant (sur le ventre), que le
        // bras pointe vers les pieds ou vers la tête.
        let front = if face_down { 0.2 } else { -0.2 };
        let flat = |angle: f32| pitch(front * angle.cos()) * roll(side * angle);
        lying.rot[joints[0]] = flat(spread);
        lying.rot[joints[1]] = flat(spread + elbow);
        lying.rot[joints[2]] = lying.rot[joints[1]];
    }
    let knees = if face_down { 0.08 } else { 0.30 };
    for (thigh, shin, foot, toe, side, bend) in [
        (j::THIGH_L, j::SHIN_L, j::FOOT_L, j::TOE_L, 1.0, knees),
        (j::THIGH_R, j::SHIN_R, j::FOOT_R, j::TOE_R, -1.0, 0.06),
    ] {
        let up = roll(side * 0.16) * pitch(-bend);
        lying.rot[thigh] = up;
        lying.rot[shin] = up * pitch(bend * 1.8);
        lying.rot[foot] = lying.rot[shin] * yaw(side * 0.7) * pitch(0.5);
        lying.rot[toe] = lying.rot[foot];
    }
    let over = if face_down { FRAC_PI_2 } else { -FRAC_PI_2 };
    let tip = yaw(0.25 * (r * 0.7).sin() * fall) * pitch(over * fall);
    let mut out = base.blend(&lying, smoothstep(0.2, 1.0, u));
    for q in &mut out.rot {
        *q = tip * *q;
    }
    // Genoux qui cèdent au début de la chute.
    let buckle = (PI * u).sin() * 0.5;
    for (thigh, shin) in [(j::THIGH_L, j::SHIN_L), (j::THIGH_R, j::SHIN_R)] {
        out.rot[thigh] *= pitch(-buckle);
        out.rot[shin] *= pitch(buckle * 1.2);
    }
    let thickness = 0.062 * s * sk.build.girth;
    out.pelvis = base.pelvis.lerp(
        Vec3::new(0.0, thickness, if face_down { 0.1 } else { -0.1 }),
        fall,
    );
    out
}

/// Assis au volant. Bassin et yeux aux positions de `player::logic` (`DRIVE_*`).
pub const DRIVE_PELVIS: Vec3 = Vec3::new(0.0, 0.540, -0.310);

fn drive(sk: &Skeleton, i: &PoseInput) -> Pose {
    let k = sk.build.stature / 1.8;
    let mut pose = Pose::rest(sk);
    pose.pelvis = DRIVE_PELVIS * k;
    let recline = -0.22;
    pose.rot[j::PELVIS] = pitch(recline * 1.2);
    let chest = pitch(recline) * roll(i.steer * 0.05);
    pose.rot[j::CHEST] = chest;
    pose.rot[j::SPINE] = pose.rot[j::PELVIS].slerp(chest, 0.5);
    let head = yaw(i.steer * 0.3) * pitch(0.05);
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = chest.slerp(head, 0.5);
    let floor = 0.14 * k;
    for (joints, side, z) in [(LEG_L, 1.0_f32, 0.40), (LEG_R, -1.0, 0.44)] {
        let hip = pose.pelvis + pose.rot[j::PELVIS] * sk.rest[joints[0]];
        let foot = Foot {
            ankle: Vec3::new(side * 0.12 * k, floor + sk.ankle_height(), z * k),
            pitch: 0.55,
            toe: 0.55,
            stance: true,
        };
        solve_leg(
            &mut pose,
            sk,
            joints,
            hip,
            foot,
            side * 0.1,
            Vec3::Y + Vec3::Z * 0.6,
        );
    }
    let positions = pose.positions(sk);
    let shoulders = (positions[j::UPPER_ARM_L] + positions[j::UPPER_ARM_R]) * 0.5;
    let wheel = shoulders + Vec3::new(0.0, -0.26, 0.42) * k;
    let turn = -i.steer * 1.4;
    for (joints, side) in [(ARM_L, 1.0_f32), (ARM_R, -1.0)] {
        // Axe de la colonne : du conducteur vers l'avant, en descendant.
        let around = Quat::from_axis_angle(Vec3::new(0.0, -0.5, 0.87).normalize(), turn);
        let hand = wheel + around * (Vec3::new(side * 0.17, 0.03, -0.01) * k);
        reach_arm(
            &mut pose,
            sk,
            joints,
            hand,
            Vec3::new(side * 0.6, -1.0, 0.0),
        );
        pose.rot[joints[2]] = hand_facing(Vec3::new(0.0, 0.35, 0.94)) * roll(-side * 0.5);
    }
    pose
}

/// Chute libre : bras et jambes écartés, un peu pliés. Sous la voile : pendu, les mains aux
/// commandes au-dessus des épaules. Le corps entier est incliné par `skydive::pose_dive`.
fn skydive(sk: &Skeleton, i: &PoseInput, canopy: f32) -> Pose {
    let k = sk.build.stature / 1.8;
    let mut pose = Pose::rest(sk);
    // Cambré à plat ventre.
    pose.rot[j::CHEST] = pitch(-0.22 * (1.0 - canopy));
    pose.rot[j::SPINE] = pose.rot[j::PELVIS].slerp(pose.rot[j::CHEST], 0.5);
    let head = pitch(-0.45 * (1.0 - canopy)) * yaw(i.steer * 0.25);
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = pose.rot[j::CHEST].slerp(head, 0.6);
    for (joints, side) in [(LEG_L, 1.0_f32), (LEG_R, -1.0)] {
        let hip = pose.pelvis + pose.rot[j::PELVIS] * sk.rest[joints[0]];
        let free = hip + Vec3::new(side * 0.26, -0.62, -0.40) * k;
        let hung = hip + Vec3::new(side * 0.07, -0.78, 0.16) * k;
        let foot = Foot {
            ankle: free.lerp(hung, canopy),
            pitch: -0.5,
            toe: 0.0,
            stance: false,
        };
        let pole = Vec3::Z + Vec3::X * side * 0.3;
        solve_leg(&mut pose, sk, joints, hip, foot, side * 0.12, pole);
    }
    for (joints, side) in [(ARM_L, 1.0_f32), (ARM_R, -1.0)] {
        // Tirer une commande fait tourner de ce côté.
        let pull = (i.steer * side).max(0.0) * 0.28;
        let free = Vec3::new(side * 0.62, 1.62, 0.12) * k;
        let hung = Vec3::new(side * 0.27, 1.86 - pull, 0.16) * k;
        let pole = Vec3::new(side, -0.6 * canopy, -0.4);
        reach_arm(&mut pose, sk, joints, free.lerp(hung, canopy), pole);
    }
    pose
}

/// Dans l'eau. `swim::pose_swim` couche le corps : « haut » du squelette devient « devant », et
/// l'avant du torse regarde le fond. À l'arrêt, il pédale et godille des mains.
fn swim(sk: &Skeleton, i: &PoseInput) -> Pose {
    use std::f32::consts::TAU;
    let k = sk.build.stature / 1.8;
    let crawl = i.moving.clamp(0.0, 1.0);
    let mut pose = Pose::rest(sk);
    let cycle = i.phase * TAU;
    // Le buste roule vers le bras qui tire.
    let sway = 0.30 * crawl * cycle.sin();
    pose.rot[j::CHEST] = yaw(sway) * pitch(0.10 * (1.0 - crawl));
    pose.rot[j::SPINE] = pose.rot[j::PELVIS].slerp(pose.rot[j::CHEST], 0.5);
    // Le visage hors de l'eau, tourné d'un côté pour respirer.
    let head = pitch(-0.85 * crawl) * yaw(0.45 * crawl * cycle.sin().max(0.0));
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = pose.rot[j::CHEST].slerp(head, 0.6);
    let tread = i.time * 4.2;
    for (joints, side) in [(LEG_L, 1.0_f32), (LEG_R, -1.0)] {
        let hip = pose.pelvis + pose.rot[j::PELVIS] * sk.rest[joints[0]];
        let kick = (cycle * 3.0 + side * TAU / 4.0).sin();
        let beat = hip + Vec3::new(side * 0.03, -0.84, 0.14 * kick) * k;
        let a = tread + side * TAU / 4.0;
        let pedal = hip + Vec3::new(side * 0.10, -0.62 + 0.10 * a.sin(), 0.10 + 0.20 * a.cos()) * k;
        let foot = Foot {
            ankle: pedal.lerp(beat, crawl),
            pitch: -0.9 * crawl - 0.3,
            toe: 0.0,
            stance: false,
        };
        solve_leg(&mut pose, sk, joints, hip, foot, side * 0.06, Vec3::Z);
    }
    let positions = pose.positions(sk);
    for (joints, side) in [(ARM_L, 1.0_f32), (ARM_R, -1.0)] {
        let shoulder = positions[joints[0]];
        // Un bras à l'opposé de l'autre : devant, tire sous le corps, revient par-dessus.
        let a = cycle + if side > 0.0 { 0.0 } else { TAU / 2.0 };
        let (up, out) = (a.cos(), a.sin());
        let above = (-out).max(0.0);
        let pull = Vec3::new(
            side * (0.10 + 0.16 * above),
            0.54 * up,
            0.50 * out.max(0.0) - 0.26 * above,
        );
        let scull = Vec3::new(
            side * (0.36 + 0.12 * (i.time * 3.0).sin()),
            -0.20,
            0.30 + 0.05 * (i.time * 3.0).cos(),
        );
        let hand = shoulder + scull.lerp(pull, crawl) * k;
        let pole = Vec3::new(side, 0.0, -0.8 * above * crawl - 0.2);
        reach_arm(&mut pose, sk, joints, hand, pole);
    }
    pose
}

/// Le long d'une échelle : la main et le pied opposés montent ensemble.
fn climb(sk: &Skeleton, i: &PoseInput) -> Pose {
    let k = sk.build.stature / 1.8;
    let mut pose = Pose::rest(sk);
    let beat = (i.act_time * 5.5).sin();
    pose.rot[j::CHEST] = pitch(0.10) * roll(0.06 * beat);
    pose.rot[j::SPINE] = pose.rot[j::PELVIS].slerp(pose.rot[j::CHEST], 0.5);
    pose.rot[j::HEAD] = pitch(-0.35);
    pose.rot[j::NECK] = pose.rot[j::CHEST].slerp(pose.rot[j::HEAD], 0.6);
    for (joints, side) in [(LEG_L, 1.0_f32), (LEG_R, -1.0)] {
        let hip = pose.pelvis + pose.rot[j::PELVIS] * sk.rest[joints[0]];
        let foot = Foot {
            ankle: hip + Vec3::new(side * 0.06, -0.62 - 0.17 * beat * side, 0.20) * k,
            pitch: 0.0,
            toe: 0.0,
            stance: false,
        };
        solve_leg(&mut pose, sk, joints, hip, foot, side * 0.18, Vec3::Z);
    }
    let positions = pose.positions(sk);
    for (joints, side) in [(ARM_L, 1.0_f32), (ARM_R, -1.0)] {
        let hand =
            positions[joints[0]] + Vec3::new(-side * 0.02, 0.24 + 0.20 * beat * side, 0.34) * k;
        reach_arm(&mut pose, sk, joints, hand, Vec3::new(side, -1.0, -0.2));
    }
    pose
}

/// Selle, poignées et pédales des deux-roues de `map/clutter.rs`, depuis le sol (m).
const SADDLE: [(f32, f32); 2] = [(0.95, -0.20), (0.76, -0.20)];
const GRIP: [(f32, f32, f32); 2] = [(0.24, 1.01, 0.42), (0.27, 1.03, 0.40)];
const CRANK: (f32, f32, f32) = (0.30, -0.05, 0.16);
const FLOOR: (f32, f32) = (0.31, 0.20);

/// À vélo : penché, les jambes tournent. En scooter : droit, les pieds sur le plancher. À l'arrêt,
/// le pied gauche touche le sol.
fn ride(sk: &Skeleton, i: &PoseInput, scooter: bool) -> Pose {
    let k = sk.build.stature / 1.8;
    let model = usize::from(scooter);
    let mut pose = Pose::rest(sk);
    let (high, back) = SADDLE[model];
    pose.pelvis = Vec3::new(0.0, high + 0.10 * k, back);
    let bend = if scooter { 0.24 } else { 0.58 };
    pose.rot[j::PELVIS] = pitch(bend * 0.6);
    let chest = pitch(bend) * roll(i.steer * 0.06);
    pose.rot[j::CHEST] = chest;
    pose.rot[j::SPINE] = pose.rot[j::PELVIS].slerp(chest, 0.5);
    let head = yaw(i.steer * 0.30) * pitch(0.04);
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = chest.slerp(head, 0.6);
    let rolling = i.moving.clamp(0.0, 1.0);
    for (joints, side, turn) in [(LEG_L, 1.0_f32, 0.0), (LEG_R, -1.0, 0.5)] {
        let hip = pose.pelvis + pose.rot[j::PELVIS] * sk.rest[joints[0]];
        let on = if scooter {
            Vec3::new(side * 0.11 * k, FLOOR.0 + sk.ankle_height(), FLOOR.1)
        } else {
            let a = (i.phase + turn) * std::f32::consts::TAU;
            let (up, ahead, r) = CRANK;
            Vec3::new(
                side * 0.10 * k,
                up + r * a.cos() + sk.ankle_height(),
                ahead + r * a.sin() - 0.05,
            )
        };
        let down = Vec3::new(side * 0.30 * k, sk.ankle_height(), 0.08);
        let ankle = if side > 0.0 {
            down.lerp(on, rolling)
        } else {
            on
        };
        let foot = Foot {
            ankle,
            pitch: 0.12,
            toe: 0.0,
            stance: true,
        };
        solve_leg(
            &mut pose,
            sk,
            joints,
            hip,
            foot,
            side * 0.08,
            Vec3::Z + Vec3::Y * 0.4 + Vec3::X * side * 0.15,
        );
    }
    let (wide, up, ahead) = GRIP[model];
    for (joints, side) in [(ARM_L, 1.0_f32), (ARM_R, -1.0)] {
        let bar = Quat::from_rotation_y(i.steer * 0.35) * Vec3::X * side * wide;
        // Le poignet reste derrière la poignée, d'une main.
        let hand = Vec3::new(bar.x, up + 0.04, ahead + bar.z - 0.08);
        reach_arm(
            &mut pose,
            sk,
            joints,
            hand,
            Vec3::new(side * 0.8, -0.8, -0.3),
        );
        pose.rot[joints[2]] = hand_facing(Vec3::new(-side * 0.15, -0.15, 1.0));
    }
    pose
}

/// Bassin d'une personne assise : `SEAT_TOP` est le dessus du siège, un peu derrière les pieds.
pub const SEAT_TOP: f32 = 0.43;
const SIT_BACK: f32 = 0.10;

fn sit(sk: &Skeleton, i: &PoseInput) -> Pose {
    let k = sk.build.stature / 1.8;
    let mut pose = Pose::rest(sk);
    pose.pelvis = Vec3::new(0.0, SEAT_TOP + 0.11 * k, -SIT_BACK);
    // Chacun se tient à sa façon : plus ou moins affalé, tête penchée ou tournée.
    let slump = -0.05 - 0.13 * i.seed;
    let breath = 0.012 * (i.time * 1.5 + i.seed * 9.0).sin();
    pose.rot[j::PELVIS] = pitch(slump * 1.4);
    let chest = pitch(slump * 0.4 + breath);
    pose.rot[j::CHEST] = chest;
    pose.rot[j::SPINE] = pose.rot[j::PELVIS].slerp(chest, 0.5);
    let look = 0.45 * (i.time * 0.23 + i.seed * 20.0).sin().powi(3);
    let head = yaw(look) * pitch(0.10 + 0.25 * (i.seed * 7.0).fract());
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = chest.slerp(head, 0.5);
    for (joints, side) in [(LEG_L, 1.0_f32), (LEG_R, -1.0)] {
        let hip = pose.pelvis + pose.rot[j::PELVIS] * sk.rest[joints[0]];
        let ahead = 0.36 + 0.07 * (i.seed * 11.0 + side).sin();
        let foot = Foot {
            ankle: Vec3::new(side * 0.12 * k, sk.ankle_height(), ahead * k),
            pitch: 0.0,
            toe: 0.0,
            stance: true,
        };
        let pole = Vec3::Y + Vec3::Z * 0.8;
        solve_leg(&mut pose, sk, joints, hip, foot, side * 0.12, pole);
    }
    for (joints, side) in [(ARM_L, 1.0_f32), (ARM_R, -1.0)] {
        let hand = pose.pelvis + Vec3::new(side * 0.10, 0.13, 0.27) * k;
        let pole = Vec3::new(side * 0.9, -0.6, -0.5);
        reach_arm(&mut pose, sk, joints, hand, pole);
        pose.rot[joints[2]] = hand_facing(Vec3::new(-side * 0.25, -0.15, 1.0));
    }
    pose
}

fn talk(base: Pose, sk: &Skeleton, i: &PoseInput) -> Pose {
    let mut pose = base;
    let k = sk.build.stature / 1.8;
    let t = i.time * 1.1 + i.seed * 5.0;
    let origin = pose.pelvis - sk.rest[j::PELVIS];
    for (joints, side) in [(ARM_L, 1.0_f32), (ARM_R, -1.0)] {
        let phase = t * 2.1 + side * 0.9;
        let lively = (0.5 + 0.5 * (t * 0.37 + side).sin()).powi(2);
        let hand = origin
            + Vec3::new(
                side * (0.16 + 0.05 * (phase * 1.3).sin() * lively),
                1.08 + 0.09 * phase.sin() * lively,
                0.27 + 0.05 * (phase * 0.8).cos() * lively,
            ) * k;
        reach_arm(
            &mut pose,
            sk,
            joints,
            hand,
            Vec3::new(side * 0.8, -1.0, -0.2),
        );
        pose.rot[joints[2]] = hand_facing(Vec3::new(side * 0.2, 0.2, 1.0)) * roll(side * 0.7);
    }
    let nod = pitch(0.05 * (t * 3.1).sin()) * yaw(0.15 * (t * 0.9).sin());
    pose.rot[j::HEAD] = nod;
    pose.rot[j::NECK] = pose.rot[j::CHEST].slerp(nod, 0.5);
    pose
}

fn hands_up(base: Pose, sk: &Skeleton, i: &PoseInput) -> Pose {
    let mut pose = base;
    let s = sk.build.stature;
    let origin = pose.pelvis - sk.rest[j::PELVIS];
    let shake = 0.01 * (i.time * 5.0 + i.seed).sin();
    for (joints, side) in [(ARM_L, 1.0_f32), (ARM_R, -1.0)] {
        let hand = origin + Vec3::new(side * 0.17 * s, 1.01 * s + shake * side, 0.04 * s);
        reach_arm(&mut pose, sk, joints, hand, Vec3::new(side, 0.1, -0.2));
        pose.rot[joints[2]] = pose.rot[joints[1]] * pitch(0.2);
    }
    pose
}

fn cuffed(base: Pose, sk: &Skeleton) -> Pose {
    let mut pose = base;
    let chest = pose.rot[j::CHEST] * pitch(0.18);
    pose.rot[j::CHEST] = chest;
    let head = pitch(0.45);
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = chest.slerp(head, 0.6);
    let positions = pose.positions(sk);
    let hips = (positions[j::THIGH_L] + positions[j::THIGH_R]) * 0.5;
    let s = sk.build.stature;
    let facing = pose.rot[j::PELVIS];
    for (joints, side) in [(ARM_L, 1.0_f32), (ARM_R, -1.0)] {
        let hand = hips + facing * (Vec3::new(side * 0.022, 0.07, -0.10) * s);
        reach_arm(
            &mut pose,
            sk,
            joints,
            hand,
            facing * Vec3::new(side, 0.0, -0.4),
        );
        pose.rot[joints[2]] = facing * hand_facing(Vec3::new(0.0, -0.9, -0.2));
    }
    pose
}

fn phone(base: Pose, sk: &Skeleton) -> Pose {
    let mut pose = base;
    let k = sk.build.stature / 1.8;
    let positions = pose.positions(sk);
    // Le poignet est devant la joue, le coude vers le bas ; la main remonte jusqu'à l'oreille.
    let cheek = positions[j::HEAD] + Vec3::new(-0.095, -0.035, 0.085) * k;
    reach_arm(&mut pose, sk, ARM_R, cheek, Vec3::new(-0.45, -1.0, 0.1));
    pose.rot[j::HAND_R] = hand_facing(Vec3::new(0.05, 0.85, -0.5));
    let head = pose.rot[j::HEAD] * roll(0.10);
    pose.rot[j::HEAD] = head;
    pose
}

/// Les deux mains à hauteur des yeux, à un avant-bras du visage.
fn film(base: Pose, sk: &Skeleton) -> Pose {
    let mut pose = base;
    let k = sk.build.stature / 1.8;
    let eyes = pose.positions(sk)[j::HEAD] + Vec3::new(0.0, 0.01, 0.34) * k;
    for (arm, hand, side) in [(ARM_L, j::HAND_L, 1.0), (ARM_R, j::HAND_R, -1.0)] {
        let at = eyes + Vec3::new(0.055 * side, -0.05, 0.0) * k;
        reach_arm(&mut pose, sk, arm, at, Vec3::new(0.5 * side, -1.0, 0.0));
        pose.rot[hand] = hand_facing(Vec3::new(-0.25 * side, 0.95, 0.15));
    }
    pose
}

fn umbrella(base: Pose, sk: &Skeleton) -> Pose {
    let mut pose = base;
    let k = sk.build.stature / 1.8;
    let positions = pose.positions(sk);
    let grip = positions[j::UPPER_ARM_R] + pose.rot[j::CHEST] * (Vec3::new(0.06, -0.22, 0.22) * k);
    reach_arm(&mut pose, sk, ARM_R, grip, Vec3::new(-0.6, -1.0, -0.2));
    pose.rot[j::HAND_R] = hand_facing(Vec3::Y);
    pose
}

/// Coups sur les cordes par seconde : un par temps de la valse (`tools/noises.py`).
const STRUM_RATE: f32 = 1.0 / 0.44;

/// Un bras levé, la main qui s'agite un peu.
fn hail(base: Pose, sk: &Skeleton, i: &PoseInput) -> Pose {
    let mut pose = base;
    let k = sk.build.stature / 1.8;
    let wave = (i.time * 5.0 + i.seed * 9.0).sin() * 0.05;
    let shoulder = pose.positions(sk)[ARM_R[0]];
    let hand = shoulder + Vec3::new(-0.16 + wave, 0.46, 0.12) * k;
    reach_arm(&mut pose, sk, ARM_R, hand, Vec3::new(-1.0, 0.0, -0.3));
    pose
}

/// Guitare en travers du ventre (`npc::busker`) : la main gauche va et vient sur le manche, la droite
/// gratte les cordes ; la tête suit la mesure.
fn strum(base: Pose, sk: &Skeleton, i: &PoseInput) -> Pose {
    let mut pose = base;
    let beat = i.time * STRUM_RATE * std::f32::consts::TAU;
    pose.rot[j::HEAD] *= pitch(0.20 + 0.05 * beat.sin());
    let slide = 0.06 * (i.time * 0.9).sin().signum() * (i.time * 0.9).sin().abs().sqrt();
    // La guitare ne change pas de taille avec le musicien : ses mains non plus.
    let neck = Vec3::new(0.34 + slide, 1.15 + 0.3 * slide, 0.14);
    reach_arm(&mut pose, sk, ARM_L, neck, Vec3::new(0.6, -1.0, -0.1));
    let strings = Vec3::new(-0.15, 1.08 + 0.05 * beat.sin(), 0.265);
    reach_arm(&mut pose, sk, ARM_R, strings, Vec3::new(-1.0, -0.2, -0.2));
    pose
}

/// Recroquevillé au sol, un genou presque à terre, les mains sur la tête ; il tremble.
fn cower(sk: &Skeleton, i: &PoseInput) -> Pose {
    let k = sk.build.stature / 1.8;
    let mut pose = Pose::rest(sk);
    let shiver = 0.006 * (i.time * 21.0 + i.seed * 9.0).sin();
    pose.pelvis += Vec3::new(shiver, -0.50, -0.12) * k;
    pose.rot[j::PELVIS] = pitch(0.40);
    let chest = pitch(0.85) * yaw(0.2 * (i.seed * 13.0).sin());
    pose.rot[j::CHEST] = chest;
    pose.rot[j::SPINE] = pose.rot[j::PELVIS].slerp(chest, 0.5);
    let head = pitch(1.05);
    pose.rot[j::HEAD] = head;
    pose.rot[j::NECK] = chest.slerp(head, 0.6);
    for (joints, side, ahead, heel) in [(LEG_L, 1.0_f32, 0.17, 0.0), (LEG_R, -1.0, -0.16, 0.08)] {
        let hip = pose.pelvis + pose.rot[j::PELVIS] * sk.rest[joints[0]];
        let foot = Foot {
            ankle: Vec3::new(side * 0.11 * k, sk.ankle_height() + heel, ahead * k),
            pitch: -heel * 7.0,
            toe: 0.0,
            stance: true,
        };
        let pole = Vec3::Z + Vec3::X * side * 0.25;
        solve_leg(&mut pose, sk, joints, hip, foot, side * 0.12, pole);
    }
    let top = pose.positions(sk)[j::HEAD] + head * Vec3::new(0.0, 0.16, -0.03) * k;
    for (joints, side) in [(ARM_L, 1.0_f32), (ARM_R, -1.0)] {
        let hand = top + Vec3::new(side * 0.07, 0.0, 0.0) * k;
        reach_arm(
            &mut pose,
            sk,
            joints,
            hand,
            Vec3::new(side * 0.8, -0.3, 0.7),
        );
        pose.rot[joints[2]] = hand_facing(Vec3::new(-side * 0.7, 0.1, -0.6));
    }
    pose
}

/// Penché vers l'avant, les deux mains à hauteur de poitrine de l'autre.
fn grab(base: Pose, sk: &Skeleton) -> Pose {
    let mut pose = base;
    let k = sk.build.stature / 1.8;
    pose.rot[j::SPINE] *= pitch(0.16);
    let positions = pose.positions(sk);
    for (arm, side) in [(ARM_L, 1.0), (ARM_R, -1.0)] {
        let hand = positions[arm[0]] + Vec3::new(-0.07 * side, -0.16, 0.44) * k;
        reach_arm(&mut pose, sk, arm, hand, Vec3::new(0.7 * side, -1.0, 0.0));
    }
    pose
}

/// Pose complète pour cette image.
pub fn evaluate(sk: &Skeleton, i: &PoseInput) -> Pose {
    match i.act {
        Act::Drive => return drive(sk, i),
        Act::Sit => return sit(sk, i),
        Act::Ride { scooter } => return ride(sk, i, scooter),
        Act::Skydive { canopy } => return skydive(sk, i, canopy),
        Act::Swim => return swim(sk, i),
        Act::Climb => return climb(sk, i),
        Act::Down { face_down } => {
            let standing = locomotion(
                sk,
                &PoseInput {
                    moving: i.moving * (1.0 - smoothstep(0.0, 0.3, i.act_time)),
                    ..*i
                },
            );
            return down(standing, sk, i, face_down);
        }
        _ => {}
    }
    let base = locomotion(sk, i);
    match i.act {
        Act::Free
        | Act::Drive
        | Act::Sit
        | Act::Ride { .. }
        | Act::Skydive { .. }
        | Act::Swim
        | Act::Climb
        | Act::Down { .. } => base,
        Act::Aim { long } => aim(base, sk, i, long),
        Act::Carry => carry(base, sk),
        Act::PunchRight => punch(base, sk, i, true),
        Act::PunchLeft => punch(base, sk, i, false),
        Act::Kick => kick(base, sk, i),
        Act::Talk => talk(base, sk, i),
        Act::HandsUp => hands_up(base, sk, i),
        Act::Cuffed => cuffed(base, sk),
        Act::Phone => phone(base, sk),
        Act::Film => film(base, sk),
        Act::Umbrella => umbrella(base, sk),
        Act::Grab => grab(base, sk),
        Act::Hail => hail(base, sk, i),
        Act::Strum => strum(base, sk, i),
        Act::Cower => cower(sk, i),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::logic::{DRIVE_EYE, DRIVE_HEAD_TOP};
    use crate::player::rig::skeleton::Build;

    fn sk() -> Skeleton {
        Skeleton::new(Build::default())
    }

    fn walk_input(phase: f32, speed: f32) -> PoseInput {
        PoseInput {
            phase,
            speed,
            moving: 1.0,
            ..Default::default()
        }
    }

    /// Les deux mains sont devant le ventre, sur la guitare, et la droite monte et descend.
    #[test]
    fn a_guitarist_keeps_both_hands_on_the_instrument() {
        let sk = sk();
        let mut span = (f32::MAX, f32::MIN);
        for step in 0..400 {
            let input = PoseInput {
                act: Act::Strum,
                time: step as f32 * 0.05,
                ..Default::default()
            };
            let p = evaluate(&sk, &input).positions(&sk);
            let (left, right) = (p[j::HAND_L], p[j::HAND_R]);
            assert!(left.x > 0.2 && right.x < 0.05, "{left} {right}");
            assert!(
                left.z > 0.1 && right.z > 0.15,
                "devant lui : {left} {right}"
            );
            assert!((0.9..1.35).contains(&left.y), "{left}");
            span = (span.0.min(right.y), span.1.max(right.y));
        }
        assert!((0.05..0.16).contains(&(span.1 - span.0)), "{span:?}");
    }

    /// Accroupi, la tête descend d'au moins 40 cm, et les pieds restent où ils étaient.
    #[test]
    fn crouching_lowers_the_head_and_keeps_the_feet_on_the_ground() {
        let sk = sk();
        for moving in [0.0, 1.0] {
            for phase in [0.0, 0.3, 0.6] {
                let up = PoseInput {
                    moving,
                    ..walk_input(phase, 1.3)
                };
                let low = PoseInput { crouch: 1.0, ..up };
                let [a, b] = [up, low].map(|i| evaluate(&sk, &i).positions(&sk));
                let drop = a[j::HEAD].y - b[j::HEAD].y;
                assert!((0.40..0.75).contains(&drop), "{drop} m");
                for foot in [j::FOOT_L, j::FOOT_R] {
                    assert!((a[foot].y - b[foot].y).abs() < 0.02);
                }
            }
        }
    }

    /// Pendant l'appui, le pied est immobile dans le monde (le corps avance de `speed·dt`).
    #[test]
    fn planted_foot_does_not_slide() {
        let sk = sk();
        for speed in [0.8, 1.4, 1.9, 3.4, 4.6, 6.4] {
            let dt = 1.0 / 240.0;
            let step = phase_step(speed, 1.8, dt);
            let mut phase = 0.0;
            let mut body = 0.0;
            let mut last: Option<(f32, bool)> = None;
            let mut checked = 0;
            for _ in 0..2000 {
                let pose = evaluate(&sk, &walk_input(phase, speed));
                let foot = pose.positions(&sk)[j::FOOT_L];
                let heel = foot + pose.rot[j::FOOT_L] * sk.heel_from_ankle();
                let ball = foot + pose.rot[j::FOOT_L] * sk.ball_from_ankle();
                let on_ground = heel.y.min(ball.y);
                // Le contact passe du talon à la plante : on ne compare que le même point.
                let on_heel = heel.y < ball.y - 1e-4;
                let contact = if on_heel { heel } else { ball };
                let world = body + contact.z;
                if on_ground < 0.005
                    && let Some((prev, was_heel)) = last
                    && was_heel == on_heel
                {
                    let slip = (world - prev).abs() / dt;
                    assert!(
                        slip < speed * 0.35 + 0.2,
                        "v={speed} : glisse {slip:.2} m/s"
                    );
                    checked += 1;
                }
                last = (on_ground < 0.005).then_some((world, on_heel));
                phase = (phase + step).fract();
                body += speed * dt;
            }
            assert!(checked > 200, "v={speed} : appui trop court ({checked})");
        }
    }

    #[test]
    fn feet_stay_above_the_ground_and_knees_bend_forward() {
        let sk = sk();
        for speed in [0.6, 1.4, 2.5, 4.6, 6.4] {
            for n in 0..64 {
                let pose = evaluate(&sk, &walk_input(n as f32 / 64.0, speed));
                let p = pose.positions(&sk);
                for (foot, toe) in [(j::FOOT_L, j::TOE_L), (j::FOOT_R, j::TOE_R)] {
                    let heel = p[foot] + pose.rot[foot] * sk.heel_from_ankle();
                    let ball = p[foot] + pose.rot[foot] * sk.ball_from_ankle();
                    assert!(heel.y > -0.03 && ball.y > -0.03, "v={speed} n={n}");
                    let _ = toe;
                }
                for (hip, knee, foot) in [
                    (j::THIGH_L, j::SHIN_L, j::FOOT_L),
                    (j::THIGH_R, j::SHIN_R, j::FOOT_R),
                ] {
                    let leg = (p[foot] - p[hip]).normalize();
                    let forward = Vec3::Z - leg * leg.z;
                    let bend = (p[knee] - p[hip]) - leg * (p[knee] - p[hip]).dot(leg);
                    assert!(
                        bend.dot(forward) > -0.01,
                        "genou à l'envers v={speed} n={n}"
                    );
                }
                assert!(p[j::PELVIS].y > 0.75 && p[j::PELVIS].y < 1.0);
            }
        }
    }

    #[test]
    fn a_cowering_person_is_low_with_hands_on_the_head() {
        let sk = sk();
        let input = PoseInput {
            act: Act::Cower,
            ..Default::default()
        };
        let p = evaluate(&sk, &input).positions(&sk);
        assert!(p[j::HEAD].y < 1.05, "{:?}", p[j::HEAD]);
        assert!(p[j::PELVIS].y > 0.3);
        for (foot, hand) in [(j::FOOT_L, j::HAND_L), (j::FOOT_R, j::HAND_R)] {
            assert!(p[foot].y > 0.0 && p[foot].y < 0.25, "{:?}", p[foot]);
            assert!(p[hand].distance(p[j::HEAD]) < 0.32, "{:?}", p[hand]);
        }
    }

    #[test]
    fn arms_swing_against_the_legs() {
        let sk = sk();
        // Pied gauche posé devant : la main droite est devant la gauche.
        let p = evaluate(&sk, &walk_input(0.0, 1.4)).positions(&sk);
        assert!(p[j::FOOT_L].z > p[j::FOOT_R].z);
        assert!(p[j::HAND_R].z > p[j::HAND_L].z);
        let p = evaluate(&sk, &walk_input(0.5, 4.6)).positions(&sk);
        assert!(p[j::FOOT_R].z > p[j::FOOT_L].z);
        assert!(p[j::HAND_L].z > p[j::HAND_R].z);
    }

    #[test]
    fn standing_pose_is_upright_and_symmetric_enough() {
        let sk = sk();
        let p = evaluate(&sk, &PoseInput::default()).positions(&sk);
        assert!(p[j::HEAD].y > 1.5);
        assert!((p[j::FOOT_L].y - sk.ankle_height()).abs() < 0.01);
        assert!(p[j::HAND_L].x > 0.15 && p[j::HAND_R].x < -0.15);
        assert!(
            p[j::HAND_L].y < p[j::PELVIS].y + 0.05,
            "bras le long du corps"
        );
    }

    #[test]
    fn aiming_puts_the_right_hand_in_front_at_eye_level() {
        let sk = sk();
        let pose = evaluate(
            &sk,
            &PoseInput {
                act: Act::Aim { long: false },
                ..Default::default()
            },
        );
        let p = pose.positions(&sk);
        assert!(p[j::HAND_R].z > 0.4, "{:?}", p[j::HAND_R]);
        assert!((p[j::HAND_R].y - 1.6).abs() < 0.12, "{:?}", p[j::HAND_R]);
        // Le canon suit les doigts : −Y de la main pointe devant, +Z vers le haut.
        let barrel = pose.rot[j::HAND_R] * Vec3::NEG_Y;
        assert!(barrel.z > 0.95, "{barrel:?}");
        assert!((pose.rot[j::HAND_R] * Vec3::Z).y > 0.9);
    }

    #[test]
    fn fallen_body_lies_on_the_ground() {
        let sk = sk();
        for face_down in [false, true] {
            let pose = evaluate(
                &sk,
                &PoseInput {
                    act: Act::Down { face_down },
                    act_time: 2.0,
                    ..Default::default()
                },
            );
            let p = pose.positions(&sk);
            for joint in [j::PELVIS, j::CHEST, j::HEAD, j::FOOT_L, j::HAND_R] {
                assert!(p[joint].y < 0.35, "articulation {joint} à {}", p[joint].y);
            }
            let up = pose.rot[j::CHEST] * Vec3::Z;
            assert_eq!(up.y > 0.0, !face_down);
        }
    }

    #[test]
    fn driver_sits_where_the_seat_logic_expects() {
        let sk = sk();
        let p = evaluate(
            &sk,
            &PoseInput {
                act: Act::Drive,
                ..Default::default()
            },
        )
        .positions(&sk);
        assert!(p[j::PELVIS].distance(DRIVE_PELVIS) < 1e-4);
        assert!(p[j::SHIN_L].y > p[j::FOOT_L].y + 0.2, "genoux relevés");
        assert!(p[j::HAND_L].z > p[j::CHEST].z + 0.25, "mains au volant");
        // Le sommet du crâne et les yeux là où la caméra intérieure et le toit les attendent.
        let standing = Pose::rest(&sk).positions(&sk)[j::HEAD].y;
        let crown = p[j::HEAD].y + sk.build.stature - standing;
        assert!((crown - DRIVE_HEAD_TOP).abs() < 0.03, "sommet à {crown}");
        let eye = p[j::HEAD] + Vec3::new(0.0, 0.10, 0.09);
        assert!(eye.distance(DRIVE_EYE) < 0.08, "yeux vers {eye}");
    }

    /// Assis : pieds au sol, bassin sur le siège, buste au-dessus, mains sur les cuisses.
    #[test]
    fn a_seated_person_rests_on_the_seat() {
        let sk = sk();
        for k in 0..8 {
            let input = PoseInput {
                act: Act::Sit,
                seed: k as f32 / 8.0,
                time: k as f32,
                ..Default::default()
            };
            let p = evaluate(&sk, &input).positions(&sk);
            assert!((p[j::PELVIS].y - SEAT_TOP).abs() < 0.2, "{}", p[j::PELVIS]);
            assert!(
                p[j::FOOT_L].y < sk.ankle_height() + 0.03,
                "{}",
                p[j::FOOT_L]
            );
            assert!(p[j::SHIN_L].z > p[j::PELVIS].z + 0.3, "genou devant");
            assert!(p[j::HEAD].y > p[j::PELVIS].y + 0.5);
            assert!(p[j::HAND_R].y < p[j::CHEST].y && p[j::HAND_R].y > SEAT_TOP);
        }
    }

    #[test]
    fn blending_reaches_both_ends() {
        let sk = sk();
        let a = evaluate(&sk, &PoseInput::default());
        let b = evaluate(&sk, &walk_input(0.3, 1.4));
        assert_eq!(a.blend(&b, 0.0), a);
        assert_eq!(a.blend(&b, 1.0), b);
    }

    #[test]
    fn stride_grows_with_speed() {
        let mut last = 0.0;
        for speed in [0.5, 1.0, 1.4, 2.0, 3.0, 4.6, 6.4] {
            let s = stride(speed, 1.8);
            assert!(s > last, "{speed} : {s}");
            last = s;
        }
        let steps_per_minute = cadence(1.4, 1.8) * 60.0;
        assert!(
            (100.0..125.0).contains(&steps_per_minute),
            "{steps_per_minute}"
        );
    }

    #[test]
    fn a_body_on_the_ground_does_not_sink_into_it() {
        let sk = sk();
        for face_down in [false, true] {
            for k in 0..12 {
                let input = PoseInput {
                    act: Act::Down { face_down },
                    act_time: 5.0,
                    seed: k as f32 / 12.0,
                    ..PoseInput::default()
                };
                let pose = evaluate(&sk, &input);
                for (joint, p) in pose.positions(&sk).iter().enumerate() {
                    assert!(
                        (0.01..0.5).contains(&p.y),
                        "articulation {joint}, graine {k}, ventre {face_down} : {p}"
                    );
                }
            }
        }
    }
}
