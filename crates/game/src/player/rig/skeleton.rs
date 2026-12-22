//! Squelette des personnages générés par le code : 19 articulations, proportions tirées de la
//! taille et de la carrure. Repère du modèle : Y en haut, +Z devant, +X à gauche du personnage
//! (comme les modèles glTF d'avant, d'où `MODEL_FACING`). Toutes les articulations ont une
//! rotation nulle au repos : bras le long du corps, jambes droites.

use bevy::math::Vec3;

pub const JOINTS: usize = 19;

/// Indices des articulations (dans `SkinnedMesh::joints` et dans les poses).
pub mod j {
    pub const PELVIS: usize = 0;
    pub const SPINE: usize = 1;
    pub const CHEST: usize = 2;
    pub const NECK: usize = 3;
    pub const HEAD: usize = 4;
    pub const UPPER_ARM_L: usize = 5;
    pub const FOREARM_L: usize = 6;
    pub const HAND_L: usize = 7;
    pub const UPPER_ARM_R: usize = 8;
    pub const FOREARM_R: usize = 9;
    pub const HAND_R: usize = 10;
    pub const THIGH_L: usize = 11;
    pub const SHIN_L: usize = 12;
    pub const FOOT_L: usize = 13;
    pub const TOE_L: usize = 14;
    pub const THIGH_R: usize = 15;
    pub const SHIN_R: usize = 16;
    pub const FOOT_R: usize = 17;
    pub const TOE_R: usize = 18;
}

/// Parent de chaque articulation (`None` : le bassin, enfant direct du modèle).
pub const PARENT: [Option<usize>; JOINTS] = [
    None,
    Some(j::PELVIS),
    Some(j::SPINE),
    Some(j::CHEST),
    Some(j::NECK),
    Some(j::CHEST),
    Some(j::UPPER_ARM_L),
    Some(j::FOREARM_L),
    Some(j::CHEST),
    Some(j::UPPER_ARM_R),
    Some(j::FOREARM_R),
    Some(j::PELVIS),
    Some(j::THIGH_L),
    Some(j::SHIN_L),
    Some(j::FOOT_L),
    Some(j::PELVIS),
    Some(j::THIGH_R),
    Some(j::SHIN_R),
    Some(j::FOOT_R),
];

/// Noms des entités d'articulation. La main droite s'appelle `wrist_r` : l'entité `hand_r`
/// est la prise de l'arme, enfant du poignet (voir `combat::guns::attach_guns`).
pub const NAMES: [&str; JOINTS] = [
    "pelvis",
    "spine_01",
    "spine_03",
    "neck_01",
    "head",
    "upperarm_l",
    "lowerarm_l",
    "hand_l",
    "upperarm_r",
    "lowerarm_r",
    "wrist_r",
    "thigh_l",
    "calf_l",
    "foot_l",
    "ball_l",
    "thigh_r",
    "calf_r",
    "foot_r",
    "ball_r",
];

/// Carrure d'un personnage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Build {
    /// Taille, des talons au sommet du crâne (m).
    pub stature: f32,
    pub female: bool,
    /// Embonpoint : 0,9 (mince) à 1,25 (fort).
    pub girth: f32,
}

impl Default for Build {
    fn default() -> Self {
        Self {
            stature: 1.80,
            female: false,
            girth: 1.0,
        }
    }
}

/// Squelette au repos : position de chaque articulation par rapport à son parent.
#[derive(Debug, Clone)]
pub struct Skeleton {
    pub build: Build,
    pub rest: [Vec3; JOINTS],
}

impl Skeleton {
    pub fn new(build: Build) -> Self {
        let s = build.stature;
        let shoulder = if build.female { 0.091 } else { 0.101 } * s;
        let hip = if build.female { 0.058 } else { 0.052 } * s;
        // Hauteurs des articulations (fractions de la taille, anthropométrie usuelle).
        let pelvis_y = 0.535 * s;
        let hip_y = 0.505 * s;
        let knee_y = 0.277 * s;
        let ankle_y = 0.047 * s;
        let spine_y = 0.600 * s;
        let chest_y = 0.700 * s;
        let neck_y = 0.830 * s;
        let head_y = 0.875 * s;
        let shoulder_y = 0.815 * s;
        let upper_arm = 0.172 * s;
        let forearm = 0.146 * s;
        let mut rest = [Vec3::ZERO; JOINTS];
        rest[j::PELVIS] = Vec3::new(0.0, pelvis_y, 0.0);
        rest[j::SPINE] = Vec3::new(0.0, spine_y - pelvis_y, -0.004 * s);
        rest[j::CHEST] = Vec3::new(0.0, chest_y - spine_y, 0.0);
        rest[j::NECK] = Vec3::new(0.0, neck_y - chest_y, -0.006 * s);
        rest[j::HEAD] = Vec3::new(0.0, head_y - neck_y, 0.008 * s);
        for (upper, fore, hand, side) in [
            (j::UPPER_ARM_L, j::FOREARM_L, j::HAND_L, 1.0),
            (j::UPPER_ARM_R, j::FOREARM_R, j::HAND_R, -1.0),
        ] {
            rest[upper] = Vec3::new(side * shoulder, shoulder_y - chest_y, -0.008 * s);
            rest[fore] = Vec3::new(0.0, -upper_arm, 0.0);
            rest[hand] = Vec3::new(0.0, -forearm, 0.0);
        }
        for (thigh, shin, foot, toe, side) in [
            (j::THIGH_L, j::SHIN_L, j::FOOT_L, j::TOE_L, 1.0),
            (j::THIGH_R, j::SHIN_R, j::FOOT_R, j::TOE_R, -1.0),
        ] {
            rest[thigh] = Vec3::new(side * hip, hip_y - pelvis_y, 0.0);
            rest[shin] = Vec3::new(0.0, knee_y - hip_y, 0.0);
            rest[foot] = Vec3::new(0.0, ankle_y - knee_y, 0.0);
            rest[toe] = Vec3::new(0.0, -0.033 * s, 0.08 * s);
        }
        Self { build, rest }
    }

    /// Position de chaque articulation dans le repère du modèle, au repos.
    pub fn model_rest(&self) -> [Vec3; JOINTS] {
        let mut out = [Vec3::ZERO; JOINTS];
        for i in 0..JOINTS {
            out[i] = match PARENT[i] {
                Some(p) => out[p] + self.rest[i],
                None => self.rest[i],
            };
        }
        out
    }

    pub fn thigh(&self) -> f32 {
        self.rest[j::SHIN_L].length()
    }

    pub fn shin(&self) -> f32 {
        self.rest[j::FOOT_L].length()
    }

    pub fn upper_arm(&self) -> f32 {
        self.rest[j::FOREARM_L].length()
    }

    pub fn forearm(&self) -> f32 {
        self.rest[j::HAND_L].length()
    }

    /// Hauteur de la cheville au repos (m).
    pub fn ankle_height(&self) -> f32 {
        self.model_rest()[j::FOOT_L].y
    }

    /// Talon et plante du pied par rapport à la cheville (au sol, pied à plat).
    pub fn heel_from_ankle(&self) -> Vec3 {
        Vec3::new(0.0, -self.ankle_height(), -0.035 * self.build.stature)
    }

    pub fn ball_from_ankle(&self) -> Vec3 {
        Vec3::new(0.0, -self.ankle_height(), 0.08 * self.build.stature)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parents_come_before_children() {
        for (i, parent) in PARENT.iter().enumerate() {
            if let Some(p) = parent {
                assert!(*p < i, "articulation {i} avant son parent {p}");
            }
        }
    }

    #[test]
    fn proportions_follow_the_stature() {
        for stature in [1.6, 1.8, 1.95] {
            let sk = Skeleton::new(Build {
                stature,
                ..Default::default()
            });
            let rest = sk.model_rest();
            assert!((rest[j::HEAD].y / stature - 0.875).abs() < 0.01);
            assert!(rest[j::FOOT_L].y > 0.0 && rest[j::TOE_L].y > 0.0);
            assert!(
                rest[j::THIGH_L].x > 0.0 && rest[j::THIGH_R].x < 0.0,
                "gauche = +X"
            );
            assert!(rest[j::HAND_L].y > rest[j::FOOT_L].y + 0.5 * stature * 0.5);
            let leg = sk.thigh() + sk.shin();
            assert!((leg / stature - 0.458).abs() < 0.01, "jambe {leg}");
        }
    }
}
