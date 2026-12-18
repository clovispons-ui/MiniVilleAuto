//! Modèles glTF de voitures (Kenney Car Kit, CC0) : boîte englobante, échelle, et placement
//! de la scène visuelle sous le corps physique.

use bevy::prelude::*;

/// Un modèle glTF et sa boîte englobante dans le repère du fichier (avant vers +Z, roues à y = 0).
/// Les bornes sont lues dans les accesseurs `POSITION` du fichier (nœuds compris).
pub struct CarModel {
    pub path: &'static str,
    pub min: Vec3,
    pub max: Vec3,
    /// Échelle uniforme (les modèles Kenney sont plus petits et plus trapus que des vraies voitures).
    pub scale: f32,
}

pub const HATCHBACK: CarModel = CarModel {
    path: "models/cars/hatchback-sports.glb",
    min: Vec3::new(-0.65, 0.0, -1.45),
    max: Vec3::new(0.65, 1.1, 1.4),
    scale: 1.15,
};
pub const SEDAN: CarModel = CarModel {
    path: "models/cars/sedan.glb",
    min: Vec3::new(-0.75, 0.0, -1.3),
    max: Vec3::new(0.75, 1.3, 1.25),
    scale: 1.3,
};
pub const SUV: CarModel = CarModel {
    path: "models/cars/suv.glb",
    min: Vec3::new(-0.75, 0.0, -1.35),
    max: Vec3::new(0.75, 1.3, 1.35),
    scale: 1.4,
};
pub const POLICE: CarModel = CarModel {
    path: "models/cars/police.glb",
    min: Vec3::new(-0.75, 0.0, -1.55),
    max: Vec3::new(0.75, 1.3, 1.55),
    scale: 1.3,
};

pub const SPORTS: CarModel = CarModel {
    path: "models/cars/sedan-sports.glb",
    min: Vec3::new(-0.65, 0.0, -1.3),
    max: Vec3::new(0.65, 1.1, 1.25),
    scale: 1.2,
};
pub const LUXURY_SUV: CarModel = CarModel {
    path: "models/cars/suv-luxury.glb",
    min: Vec3::new(-0.75, 0.0, -1.4),
    max: Vec3::new(0.75, 1.3, 1.45),
    scale: 1.45,
};
pub const RACE: CarModel = CarModel {
    path: "models/cars/race.glb",
    min: Vec3::new(-0.65, 0.0, -1.28),
    max: Vec3::new(0.65, 0.73, 1.28),
    scale: 1.3,
};
pub const TAXI: CarModel = CarModel {
    path: "models/cars/taxi.glb",
    min: Vec3::new(-0.75, 0.0, -1.4),
    max: Vec3::new(0.75, 1.5, 1.35),
    scale: 1.3,
};
pub const VAN: CarModel = CarModel {
    path: "models/cars/van.glb",
    min: Vec3::new(-0.75, 0.0, -1.4),
    max: Vec3::new(0.75, 1.35, 1.35),
    scale: 1.5,
};
pub const TRUCK: CarModel = CarModel {
    path: "models/cars/truck.glb",
    min: Vec3::new(-0.75, 0.0, -1.5),
    max: Vec3::new(0.75, 1.3, 1.45),
    scale: 1.55,
};

impl CarModel {
    /// Dimensions du collider cuboïde (largeur × hauteur × longueur, m) = boîte du modèle à l'échelle.
    pub const fn size(&self) -> Vec3 {
        Vec3::new(
            (self.max.x - self.min.x) * self.scale,
            (self.max.y - self.min.y) * self.scale,
            (self.max.z - self.min.z) * self.scale,
        )
    }

    /// Transform de la scène, enfant du corps (centré sur le collider) : demi-tour pour que
    /// l'avant du modèle (+Z) regarde vers -Z, boîte recentrée, roues au ras du sol (bas du collider).
    pub fn local_transform(&self) -> Transform {
        let rot = Quat::from_rotation_y(std::f32::consts::PI);
        let center = (self.min + self.max) / 2.0 * self.scale;
        let bottom = Vec3::new(center.x, self.min.y * self.scale, center.z);
        Transform {
            translation: -(rot * bottom) - Vec3::Y * self.size().y / 2.0,
            rotation: rot,
            scale: Vec3::splat(self.scale),
        }
    }

    /// Scène visuelle à mettre en enfant du corps physique.
    pub fn scene(&self, assets: &AssetServer) -> impl Bundle {
        (
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(self.path))),
            self.local_transform(),
            super::visual::CarScene,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La boîte du modèle, placée par `local_transform`, coïncide avec le collider centré :
    /// roues sur le bas du collider, avant du modèle (+Z fichier) vers -Z.
    #[test]
    fn model_box_matches_collider() {
        for m in [
            HATCHBACK, SEDAN, SUV, POLICE, SPORTS, LUXURY_SUV, RACE, TAXI, VAN, TRUCK,
        ] {
            let tf = m.local_transform();
            let half = m.size() / 2.0;
            let lo = tf.transform_point(m.min);
            let hi = tf.transform_point(m.max);
            let (a, b) = (lo.min(hi), lo.max(hi));
            assert!(a.abs_diff_eq(-half, 1e-4), "{}: {a} != {}", m.path, -half);
            assert!(b.abs_diff_eq(half, 1e-4), "{}: {b} != {half}", m.path);
            let front = tf.transform_point(Vec3::new(0.0, 0.0, m.max.z));
            assert!(
                front.z < 0.0 && (front.y + half.y).abs() < 1e-4,
                "{}",
                m.path
            );
        }
    }
}
