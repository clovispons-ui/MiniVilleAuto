//! Carrosserie et vitres des voitures (P86) : le matériau standard de Bevy plus le shader
//! `car_skin.wesl`, qui ajoute les reflets du ciel et de la rue, les salissures et la pluie.
//!
//! Pourquoi pas la carte d'environnement de Bevy ? Elle fait planter le pilote de l'Iris Xe avec le
//! rendu HDR (voir `world/env.rs`) : on reflète un ciel calculé, comme les vitres des façades.
//! C'est un `ExtendedMaterial<StandardMaterial, SkinExt>`, comme `FacadeMaterial`.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// Le matériau de la peinture et des vitres.
pub type CarSkin = ExtendedMaterial<StandardMaterial, SkinExt>;

/// Salissure de chaque niveau : propre, poussiéreuse, sale.
pub const DIRT_LEVELS: [f32; 3] = [0.06, 0.38, 0.8];
/// Part des voitures propres et poussiéreuses (en %) ; le reste est sale.
const CLEAN_SHARE: u64 = 55;
const DUSTY_SHARE: u64 = 30;
/// Force des reflets du ciel (1 : Fresnel du vernis tel quel).
pub const REFLECT_GAIN: f32 = 1.0;

/// Réglages envoyés au shader : même disposition que `struct Skin` de `car_skin.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct SkinParams {
    /// Ciel reflété : horizon et zénith (linéaire). `sky_low.w` vaut 1 pour une voiture importée :
    /// teinte et salissure viennent alors du `MeshTag` (`imported::tag`).
    pub sky_low: Vec4,
    pub sky_high: Vec4,
    /// x : salissure (0 à 1) ; y : humidité (0 à 1) ; z : vitre (0 ou 1) ; w : force des reflets.
    pub look: Vec4,
}

/// Extension du matériau standard. Les emplacements 0 à 99 sont réservés au matériau de base.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct SkinExt {
    #[uniform(100)]
    pub params: SkinParams,
    /// Lumière précalculée de la ville (`light.rs`).
    #[uniform(110)]
    pub baked: crate::map::light::BakedParams,
    #[texture(111, dimension = "3d")]
    #[sampler(112)]
    pub sky_volume: Option<Handle<Image>>,
}

impl MaterialExtension for SkinExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/car_skin.wesl".into()
    }
}

/// Matériau de carrosserie (ou de vitre, `glass`) à partir d'un matériau standard, avec la
/// salissure `dirt`. Le ciel est un bleu de jour en attendant la première mise à jour.
pub fn skin(base: StandardMaterial, dirt: f32, glass: bool) -> CarSkin {
    ExtendedMaterial {
        base,
        extension: SkinExt {
            params: SkinParams {
                sky_low: Vec4::new(0.55, 0.62, 0.72, 0.0),
                sky_high: Vec4::new(0.18, 0.32, 0.6, 0.0),
                look: Vec4::new(dirt, 0.0, if glass { 1.0 } else { 0.0 }, REFLECT_GAIN),
            },
            ..default()
        },
    }
}

/// Matériau d'une voiture importée : le shader lit la teinte et la salissure dans son étiquette.
pub fn imported(base: StandardMaterial) -> CarSkin {
    let mut m = skin(base, DIRT_LEVELS[0], false);
    m.extension.params.sky_low.w = 1.0;
    m
}

pub fn is_imported(m: &CarSkin) -> bool {
    m.extension.params.sky_low.w > 0.5
}

/// Niveau de salissure (indice dans `DIRT_LEVELS`) d'une voiture, tiré de `seed` (stable) :
/// 55 % propres, 30 % poussiéreuses, 15 % sales.
pub fn dirt_level(seed: u64) -> usize {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    match (z ^ (z >> 31)) % 100 {
        r if r < CLEAN_SHARE => 0,
        r if r < CLEAN_SHARE + DUSTY_SHARE => 1,
        _ => 2,
    }
}

/// Met à jour le ciel reflété et l'humidité de tous les matériaux de carrosserie.
pub fn set_sky(skins: &mut Assets<CarSkin>, low: Vec3, high: Vec3, wet: f32) {
    for (_, m) in skins.iter_mut() {
        let p = &mut m.extension.params;
        p.sky_low = low.extend(p.sky_low.w);
        p.sky_high = high.extend(0.0);
        p.look.y = wet;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn most_cars_are_clean_some_are_dirty() {
        let mut count = [0usize; 3];
        for seed in 0..10_000u64 {
            count[dirt_level(seed * 7919)] += 1;
        }
        let share = |i: usize| count[i] as f32 / 10_000.0;
        assert!((share(0) - 0.55).abs() < 0.03, "{count:?}");
        assert!((share(1) - 0.30).abs() < 0.03, "{count:?}");
        assert!((share(2) - 0.15).abs() < 0.03, "{count:?}");
        // Stable : la même voiture garde sa salissure.
        assert_eq!(dirt_level(42), dirt_level(42));
    }

    /// Le ciel change, la voiture reste importée (ou générée).
    #[test]
    fn the_sky_keeps_the_imported_flag() {
        let mut skins = Assets::<CarSkin>::default();
        let made = skins.add(skin(StandardMaterial::default(), 0.0, false));
        let real = skins.add(imported(StandardMaterial::default()));
        set_sky(&mut skins, Vec3::ONE, Vec3::ZERO, 0.5);
        assert!(is_imported(skins.get(&real).unwrap()));
        assert!(!is_imported(skins.get(&made).unwrap()));
    }

    #[test]
    fn skin_carries_dirt_and_glass() {
        let m = skin(StandardMaterial::default(), DIRT_LEVELS[2], true);
        assert_eq!(m.extension.params.look.x, DIRT_LEVELS[2]);
        assert_eq!(m.extension.params.look.z, 1.0);
        let p = skin(StandardMaterial::default(), DIRT_LEVELS[0], false);
        assert_eq!(p.extension.params.look.z, 0.0);
        assert!(DIRT_LEVELS.windows(2).all(|w| w[0] < w[1]));
    }
}
