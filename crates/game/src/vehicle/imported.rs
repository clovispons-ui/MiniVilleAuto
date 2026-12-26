//! Voitures importées : le catalogue `assets/models/cars/cars.json`, fabriqué par
//! `tools/cars_mesh.py` à partir du lot « Generic passenger car pack » de Comrade1280 (CC BY 4.0).
//!
//! Chaque modèle a son maillage (`<id>.glb`, voir `Piece`) et son atlas de textures. Dans l'atlas,
//! la peinture n'est qu'un ombrage gris repéré par l'alpha : la teinte de chaque voiture voyage
//! dans son `MeshTag` (voir `tag`), un seul matériau par modèle suffit pour toutes les couleurs.
//! Tout est pur ici ; `fleet.rs` charge et assemble.
//!
//! Repère : celui des fiches (avant +Z, gauche +X, origine au sol au centre de l'empreinte).

use bevy::math::{Quat, Vec3};
use serde::Deserialize;

use super::body::wheel::WheelMount;
use super::lamps::LampPoints;

/// Dossier des modèles, sous `assets/`.
pub const DIR: &str = "models/cars";
const CATALOG: &str = include_str!("../../../../assets/models/cars/cars.json");

/// Indices des modèles dans le catalogue (le test `indices_name_the_right_models` les vérifie).
pub const COMPACT: usize = 0;
pub const HATCHBACK: usize = 1;
pub const SEDAN: usize = 2;
pub const WAGON: usize = 3;
pub const COUPE: usize = 4;
pub const SPORT: usize = 5;
pub const SUV: usize = 6;
pub const OFFROAD: usize = 7;
pub const MINIVAN: usize = 8;
pub const PICKUP: usize = 9;

/// Maillages d'un fichier `.glb`, dans l'ordre où l'outil les écrit (`MESHES`).
#[derive(Clone, Copy, Debug)]
pub enum Piece {
    /// Voiture entière à un niveau de détail (0 simple, 1 moyen, 2 détaillé sans portes ni roues).
    Body(usize),
    Glass(usize),
    /// Portière avant : 0 gauche, 1 droite.
    Door(usize),
    DoorGlass(usize),
    Wheel,
    Plates,
}

impl Piece {
    pub fn index(self) -> usize {
        match self {
            Piece::Body(lvl) => 2 * lvl,
            Piece::Glass(lvl) => 2 * lvl + 1,
            Piece::Door(i) => 6 + 2 * i,
            Piece::DoorGlass(i) => 7 + 2 * i,
            Piece::Wheel => 10,
            Piece::Plates => 11,
        }
    }
}

/// Feux d'une voiture : [gauche, droite] pour chacun.
#[derive(Debug, Clone, Deserialize)]
struct Lamps {
    head: [Vec3; 2],
    tail: [Vec3; 2],
    brake: [Vec3; 2],
    reverse: [Vec3; 2],
    ind_front: [Vec3; 2],
    ind_rear: [Vec3; 2],
}

/// Une voiture importée.
#[derive(Debug, Clone, Deserialize)]
pub struct Import {
    pub id: String,
    /// Largeur (sans les rétroviseurs), hauteur, longueur (m).
    pub size: Vec3,
    pub wheel_radius: f32,
    /// Avant gauche, avant droite, arrière gauche, arrière droite : centre et agrandissement.
    wheels: [[f32; 4]; 4],
    /// Bassin du conducteur et hauteur intérieure du toit.
    pub hip: Vec3,
    pub roof: f32,
    /// Hauteur du capot au-dessus de l'essieu avant.
    pub hood: f32,
    /// Charnières des portières avant, gauche puis droite.
    pub hinges: [Vec3; 2],
    lamps: Lamps,
}

/// Lit le catalogue embarqué.
pub fn catalog() -> Result<Vec<Import>, serde_json::Error> {
    serde_json::from_str(CATALOG)
}

impl Import {
    pub fn mounts(&self) -> [WheelMount; 4] {
        std::array::from_fn(|i| {
            let [x, y, z, _] = self.wheels[i];
            WheelMount {
                pos: Vec3::new(x, y, z),
                flip: i % 2 == 1,
            }
        })
    }

    /// Agrandissement de chaque roue (la sportive a de plus grandes roues à l'arrière).
    pub fn wheel_scales(&self) -> [f32; 4] {
        self.wheels.map(|w| w[3])
    }

    pub fn lamps(&self) -> LampPoints {
        let l = &self.lamps;
        LampPoints {
            head: l.head,
            tail: l.tail,
            brake: l.brake,
            reverse: l.reverse,
            ind_front: l.ind_front,
            ind_rear: l.ind_rear,
            siren: [Vec3::ZERO; 2],
        }
    }
}

/// Étiquette d'une voiture, lue par `car_skin.wesl` : teinte sRGB (24 bits), salissure (2 bits),
/// peinture métallisée (1 bit).
pub fn tag(rgb: [u8; 3], dirt: usize, metallic: bool) -> u32 {
    let [r, g, b] = rgb.map(u32::from);
    r | g << 8 | b << 16 | (dirt.min(2) as u32) << 24 | u32::from(metallic) << 26
}

/// Rotation de repos d'une roue : un demi-tour à droite.
pub fn wheel_rest(mount: &WheelMount) -> Quat {
    if mount.flip {
        Quat::from_rotation_y(std::f32::consts::PI)
    } else {
        Quat::IDENTITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indices_name_the_right_models() {
        let cars = catalog().unwrap();
        for (i, id) in [
            (COMPACT, "compact"),
            (HATCHBACK, "hatchback"),
            (SEDAN, "sedan"),
            (WAGON, "wagon"),
            (COUPE, "coupe"),
            (SPORT, "sport"),
            (SUV, "suv"),
            (OFFROAD, "offroad"),
            (MINIVAN, "minivan"),
            (PICKUP, "pickup"),
        ] {
            assert_eq!(cars[i].id, id);
        }
        assert_eq!(cars.len(), 10);
    }

    /// Maillage et textures présents, et les douze pièces dans l'ordre de `Piece`.
    #[test]
    fn files_hold_the_expected_pieces() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(DIR);
        for car in catalog().unwrap() {
            for name in ["color", "surface"] {
                let file = root.join(format!("{}_{name}.ktx2", car.id));
                assert!(file.exists(), "{}", file.display());
            }
            let glb = std::fs::read(root.join(format!("{}.glb", car.id))).unwrap();
            let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
            let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
            let name = |p: Piece| {
                doc["meshes"][p.index()]["name"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            };
            assert_eq!(name(Piece::Body(0)), "far");
            assert_eq!(name(Piece::Glass(1)), "mid_glass");
            assert_eq!(name(Piece::Body(2)), "near");
            assert_eq!(name(Piece::Door(0)), "door_l");
            assert_eq!(name(Piece::DoorGlass(1)), "door_r_glass");
            assert_eq!(name(Piece::Wheel), "wheel");
            assert_eq!(name(Piece::Plates), "plates");
        }
    }

    /// Roues au sol et sous la caisse, conducteur à gauche sous le toit, feux du bon côté,
    /// charnière devant le conducteur : ce qu'il faut pour monter et conduire.
    #[test]
    fn every_import_can_be_driven() {
        for car in catalog().unwrap() {
            let id = &car.id;
            let half = car.size / 2.0;
            assert!((1.4..2.0).contains(&car.size.x), "{id} largeur");
            assert!((3.4..5.6).contains(&car.size.z), "{id} longueur");
            for (i, (m, k)) in car.mounts().iter().zip(car.wheel_scales()).enumerate() {
                assert!(
                    (m.pos.y - car.wheel_radius * k).abs() < 0.03,
                    "{id} roue {i}"
                );
                assert_eq!(m.pos.x > 0.0, i % 2 == 0, "{id} roue {i}");
                assert_eq!(m.pos.z > 0.0, i < 2, "{id} roue {i}");
                assert!(m.pos.x.abs() < half.x && m.pos.z.abs() < half.z);
            }
            assert!(car.hip.x > 0.2 && car.hip.x < half.x - 0.2, "{id} siège");
            assert!(car.roof - car.hip.y > 0.5, "{id} : pas la place d'une tête");
            assert!(car.roof < car.size.y, "{id} toit");
            for (hinge, side) in car.hinges.iter().zip([1.0, -1.0]) {
                assert!(hinge.x * side > 0.55 && hinge.z > car.hip.z, "{id}");
            }
            let l = car.lamps();
            for (pair, front) in [
                (l.head, true),
                (l.ind_front, true),
                (l.tail, false),
                (l.brake, false),
                (l.reverse, false),
                (l.ind_rear, false),
            ] {
                assert!(pair[0].x > 0.2 && pair[1].x < -0.2, "{id} feux");
                assert!(pair.iter().all(|p| (p.z > 0.0) == front), "{id} feux");
                assert!(pair.iter().all(|p| p.y > 0.3 && p.y < car.size.y));
            }
        }
    }

    #[test]
    fn tag_packs_colour_dirt_and_metal() {
        let t = tag([1, 2, 3], 2, true);
        assert_eq!((t & 255, t >> 8 & 255, t >> 16 & 255), (1, 2, 3));
        assert_eq!((t >> 24 & 3, t >> 26 & 1), (2, 1));
        assert_ne!(tag([200, 0, 0], 0, false), tag([0, 0, 200], 0, false));
    }
}
