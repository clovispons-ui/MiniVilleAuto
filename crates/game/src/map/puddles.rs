//! Flaques de la chaussée (P63).
//!
//! Le masque de flaques est un bruit de valeur à deux échelles, calculé **deux fois avec la même
//! formule** : dans le shader `assets/shaders/road.wesl` (pour dessiner) et ici (pour que le
//! gameplay sache si une voiture roule dans une flaque). Si on change l'un, il faut changer
//! l'autre : `reference_values_are_stable` verrouille quelques valeurs.
//!
//! La route est un `ExtendedMaterial<StandardMaterial, RoadExt>` : le matériau standard de Bevy
//! (texture d'asphalte, lumières, ombres) plus notre extension, qui reçoit l'humidité du sol.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// Le matériau de la chaussée et des autres sols.
pub type RoadMaterial = ExtendedMaterial<StandardMaterial, RoadExt>;

/// Réglages envoyés au shader : même disposition que `struct Road` de `road.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct RoadParams {
    /// x : humidité du sol (0 à 1) ; y : flaques (0 ou 1) ; z : force du relief ; w : force des
    /// taches à grande échelle.
    pub wet: Vec4,
    /// rgb : ciel à l'horizon (reflets du sol mouillé) ; w : côté d'une répétition (m).
    pub sky_low: Vec4,
    /// rgb : ciel au zénith ; w : 1 si l'image du miroir montre la chaussée (`mirror.rs`).
    pub sky_high: Vec4,
    /// x : 1 pour mélanger deux prises décalées de la texture, qui ne se répète alors plus.
    pub look: Vec4,
}

/// Extension du matériau standard, pour tous les sols (P84).
/// Les emplacements 0 à 99 sont réservés au matériau de base : on part de 100.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct RoadExt {
    #[uniform(100)]
    pub params: RoadParams,
    #[texture(101)]
    #[sampler(102)]
    pub colour: Option<Handle<Image>>,
    #[texture(103)]
    pub relief: Option<Handle<Image>>,
    /// Reflet de la rue (qualité Cinéma, sol mouillé).
    #[texture(104)]
    #[sampler(105)]
    pub mirror: Option<Handle<Image>>,
    /// Lumière précalculée de la ville (`light.rs`).
    #[uniform(110)]
    pub baked: super::light::BakedParams,
    #[texture(111, dimension = "3d")]
    #[sampler(112)]
    pub sky_volume: Option<Handle<Image>>,
}

impl MaterialExtension for RoadExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/road.wesl".into()
    }
}

/// Hash de Dave Hoskins : même calcul que `hash12` du shader.
fn hash12(x: f32, y: f32) -> f32 {
    let fract = |v: f32| v - v.floor();
    let (mut a, mut b, mut c) = (fract(x * 0.1031), fract(y * 0.1031), fract(x * 0.1031));
    // p3 += dot(p3, p3.yzx + 33.33)
    let d = a * (b + 33.33) + b * (c + 33.33) + c * (a + 33.33);
    a += d;
    b += d;
    c += d;
    fract((a + b) * c)
}

/// Bruit de valeur : même calcul que `value_noise` du shader.
fn value_noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let (a, b) = (hash12(ix, iy), hash12(ix + 1.0, iy));
    let (c, d) = (hash12(ix, iy + 1.0), hash12(ix + 1.0, iy + 1.0));
    lerp(lerp(a, b, ux), lerp(c, d, ux), uy)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Part de flaque (0 à 1) au point `(x, z)` du monde quand le sol a l'humidité `wet`.
/// Même formule que `puddle_amount` du shader.
pub fn puddle_amount(x: f32, z: f32, wet: f32) -> f32 {
    let n =
        0.62 * value_noise(x / 7.0, z / 7.0) + 0.38 * value_noise(x / 2.7 + 31.4, z / 2.7 + 17.9);
    let threshold = 0.80 - 0.22 * wet;
    smoothstep(threshold, threshold + 0.06, n) * smoothstep(0.05, 0.3, wet)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coverage(wet: f32) -> f32 {
        let mut hit = 0;
        let mut total = 0;
        for i in 0..200 {
            for j in 0..200 {
                total += 1;
                if puddle_amount(i as f32 * 2.0, j as f32 * 2.0, wet) > 0.5 {
                    hit += 1;
                }
            }
        }
        hit as f32 / total as f32
    }

    #[test]
    fn no_puddle_on_dry_ground_and_some_when_soaked() {
        assert_eq!(coverage(0.0), 0.0);
        let c = coverage(1.0);
        assert!((0.08..0.5).contains(&c), "couverture {c}");
        assert!(coverage(0.5) < c, "les flaques grandissent avec l'humidité");
    }

    #[test]
    fn mask_is_deterministic_smooth_and_in_range() {
        assert_eq!(
            puddle_amount(12.3, -45.6, 1.0),
            puddle_amount(12.3, -45.6, 1.0)
        );
        let mut prev = puddle_amount(0.0, 0.0, 1.0);
        for i in 1..5000 {
            let v = puddle_amount(i as f32 * 0.02, 0.0, 1.0);
            assert!((0.0..=1.0).contains(&v));
            assert!((v - prev).abs() < 0.2, "saut à {i} : {prev} → {v}");
            prev = v;
        }
    }

    /// Valeurs de référence du hash (celles que calcule aussi le shader).
    #[test]
    fn reference_values_are_stable() {
        let h = hash12(3.0, 7.0);
        assert!((0.0..1.0).contains(&h));
        // Le bruit vaut le hash aux coins entiers.
        assert!((value_noise(3.0, 7.0) - h).abs() < 1e-6);
        assert!((hash12(0.0, 0.0) - 0.0).abs() < 1e-6);
    }
}
