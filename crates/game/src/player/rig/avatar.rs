//! Personnages réalistes importés : le catalogue `assets/models/people/people.json`, fabriqué par
//! `tools/people_mesh.py` à partir de Microsoft Rocketbox (licence MIT).
//!
//! Un modèle importé garde sa pose d'origine (bras écartés). Le catalogue donne, pour chacun de nos
//! 19 os, sa place dans cette pose, sa place dans notre pose de repos (bras le long du corps) et la
//! rotation qui passe de l'une à l'autre. Nos animations calculées marchent donc sans changement.
//! Tout est pur ici ; `rig/mod.rs` charge maillages et textures.

use bevy::math::{Mat4, Quat, Vec3};
use serde::Deserialize;

use super::look::{Look, Role};
use super::skeleton::{Build, JOINTS, PARENT, Skeleton};

/// Dossier des modèles, sous `assets/`.
pub const DIR: &str = "models/people";
/// Un modèle peut être agrandi ou réduit d'autant pour varier les tailles, pas plus.
const MAX_STRETCH: f32 = 0.06;

/// Un personnage importé.
#[derive(Debug, Clone, Deserialize)]
pub struct Avatar {
    /// Nom des fichiers : `<id>.glb`, `<id>_color.ktx2`…
    pub id: String,
    /// Rôles qu'il peut tenir (voir `role_name`).
    pub roles: Vec<String>,
    pub female: bool,
    /// Taille (m).
    pub stature: f32,
    /// Position de chaque os dans la pose d'origine du modèle.
    bind: [Vec3; JOINTS],
    /// Position de chaque os dans notre pose de repos.
    rest: [Vec3; JOINTS],
    /// Rotation de la pose d'origine vers notre pose de repos.
    align: [Quat; JOINTS],
}

/// Lit le catalogue.
pub fn parse(text: &str) -> Result<Vec<Avatar>, serde_json::Error> {
    serde_json::from_str(text)
}

/// Nom d'un rôle dans le catalogue.
fn role_name(role: Role) -> String {
    match role {
        Role::Player(outfit) => format!("player{outfit}"),
        Role::Civilian => "civilian".into(),
        Role::Officer => "officer".into(),
        Role::Elite => "elite".into(),
        Role::Soldier => "soldier".into(),
        Role::Thug => "thug".into(),
        Role::Staff => "staff".into(),
        Role::Shopkeeper => "shopkeeper".into(),
    }
}

/// Modèle de `look` : le rôle d'abord, puis le sexe s'il y a le choix, puis la graine. `None` : le
/// personnage est généré par le code.
pub fn cast(people: &[Avatar], look: &Look) -> Option<usize> {
    let role = role_name(look.role);
    let fits = |strict: bool| -> Vec<usize> {
        let keep =
            |a: &Avatar| a.roles.contains(&role) && (!strict || a.female == look.build.female);
        (0..people.len()).filter(|&i| keep(&people[i])).collect()
    };
    let mut choice = fits(true);
    if choice.is_empty() {
        choice = fits(false);
    }
    let pick = look.seed % choice.len().max(1) as u64;
    choice.get(pick as usize).copied()
}

impl Avatar {
    /// Agrandissement du modèle pour approcher la taille demandée.
    fn stretch(&self, build: &Build) -> f32 {
        (build.stature / self.stature).clamp(1.0 - MAX_STRETCH, 1.0 + MAX_STRETCH)
    }

    /// Squelette du modèle à la taille voulue.
    pub fn skeleton(&self, build: &Build) -> Skeleton {
        let k = self.stretch(build);
        let mut rest = self.rest;
        for i in 0..JOINTS {
            let from = PARENT[i].map_or(Vec3::ZERO, |p| self.rest[p]);
            rest[i] = (self.rest[i] - from) * k;
        }
        Skeleton {
            build: Build {
                stature: self.stature * k,
                female: self.female,
                girth: build.girth,
            },
            rest,
        }
    }

    /// Matrices qui ramènent un sommet du modèle dans le repère de chaque os.
    pub fn inverse_bind(&self, build: &Build) -> Vec<Mat4> {
        let k = self.stretch(build);
        (0..JOINTS)
            .map(|i| {
                Mat4::from_scale(Vec3::splat(k))
                    * Mat4::from_quat(self.align[i].normalize())
                    * Mat4::from_translation(-self.bind[i])
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::skeleton::j;
    use super::*;

    fn people() -> Vec<Avatar> {
        let path = crate::map::asset_file(&format!("{DIR}/people.json"));
        parse(&std::fs::read_to_string(path).expect("catalogue des personnages"))
            .expect("catalogue lisible")
    }

    #[test]
    fn every_avatar_has_its_files_and_a_human_skeleton() {
        for a in people() {
            for file in [".glb", "_color.ktx2", "_normal.ktx2", "_surface.ktx2"] {
                let rel = format!("{DIR}/{}{file}", a.id);
                assert!(crate::map::asset_file(&rel).is_file(), "{rel} manque");
            }
            assert!(
                (1.5..2.0).contains(&a.stature),
                "{} : {} m",
                a.id,
                a.stature
            );
            let build = Build {
                stature: a.stature,
                ..Default::default()
            };
            let sk = a.skeleton(&build);
            let rest = sk.model_rest();
            for (r, want) in rest.iter().zip(a.rest) {
                assert!(r.distance(want) < 1e-3);
            }
            // Bras et jambes droits le long de −Y : ce que supposent les animations.
            for (up, low) in [
                (j::UPPER_ARM_L, j::FOREARM_L),
                (j::FOREARM_R, j::HAND_R),
                (j::THIGH_L, j::SHIN_L),
                (j::SHIN_R, j::FOOT_R),
            ] {
                let d = (rest[low] - rest[up]).normalize();
                assert!(d.distance(Vec3::NEG_Y) < 1e-3, "{} : os {up} penché", a.id);
            }
            assert!(rest[j::THIGH_L].x > 0.0 && rest[j::HAND_R].x < 0.0);
            assert!((0.05..0.16).contains(&sk.ankle_height()), "{}", a.id);
        }
    }

    /// La matrice d'un os amène l'os suivant là où le squelette au repos l'attend.
    #[test]
    fn bind_matrices_straighten_the_limbs() {
        for a in people() {
            for stature in [a.stature, a.stature * 1.04] {
                let build = Build {
                    stature,
                    ..Default::default()
                };
                let (sk, bind) = (a.skeleton(&build), a.inverse_bind(&build));
                for (up, low) in [
                    (j::UPPER_ARM_L, j::FOREARM_L),
                    (j::FOREARM_L, j::HAND_L),
                    (j::UPPER_ARM_R, j::FOREARM_R),
                    (j::THIGH_R, j::SHIN_R),
                    (j::SHIN_L, j::FOOT_L),
                ] {
                    let got = bind[up].transform_point3(a.bind[low]);
                    assert!(
                        got.distance(sk.rest[low]) < 2e-3,
                        "{} os {up} : {got} au lieu de {}",
                        a.id,
                        sk.rest[low]
                    );
                }
            }
        }
    }

    #[test]
    fn roles_find_their_models() {
        let people = people();
        for outfit in 0..crate::interior::shop::OUTFITS.len() {
            let i = cast(&people, &Look::player(outfit)).expect("tenue du joueur");
            assert_eq!(people[i].roles, [format!("player{outfit}")]);
            // Se changer ne doit pas changer de squelette.
            let first = cast(&people, &Look::player(0)).expect("joueur");
            assert_eq!(people[i].rest, people[first].rest);
        }
        assert!(cast(&people, &Look::officer(false, 1)).is_some());
        assert!(cast(&people, &Look::civilian(3)).is_some());
        assert!(cast(&[], &Look::civilian(3)).is_none());
    }
}
