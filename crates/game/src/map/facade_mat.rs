//! Matériau des façades (P65) : le matériau standard de Bevy plus le shader `facade.wesl`, qui
//! dessine des pièces derrière les vitres et les volets. Le style (volets, couleurs de pièces,
//! parts de télés et de rideaux) vient du `facade_style` du profil de ville.
//!
//! Comme `RoadMaterial`, c'est un `ExtendedMaterial<StandardMaterial, FacadeExt>` : on garde la
//! texture, les lumières et les ombres de Bevy, et on ajoute notre extension.

use super::facade::UPPER_BAY_W;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use mapgen::city::{FacadeStyle, MAX_ROOM_COLORS, MAX_SHUTTER_COLORS};

/// Le matériau des murs.
pub type FacadeMaterial = ExtendedMaterial<StandardMaterial, FacadeExt>;

/// Réglages envoyés au shader : même disposition que `struct Facade` de `facade.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct FacadeParams {
    /// x : lampes allumées (0 à 1) ; y : lumière du jour (0 à 1) ; z : fenêtres en profondeur
    /// (0 ou 1) ; w : part maximale de pièces allumées.
    pub light: Vec4,
    /// x : part de télés ; y : part de rideaux ; z : nombre de couleurs de pièces ; w : nombre de
    /// couleurs de volets.
    pub shares: Vec4,
    /// Couleurs de volets (linéaires).
    pub shutters: [Vec4; MAX_SHUTTER_COLORS],
    /// Couleurs des murs des pièces (sRGB : le shader les convertit).
    pub rooms: [Vec4; MAX_ROOM_COLORS],
    /// x : façades haussmanniennes (0 ou 1) ; y : largeur d'une travée d'étage (m) ; z : façades en
    /// relief (Cinéma, 0 ou 1) : moulures et embrasures sont de la géométrie, le shader ne dessine
    /// plus leurs ombres.
    pub style: Vec4,
    /// xyz : direction vers le soleil ou la lune (ombre dans les embrasures) ; w : rayon garni de
    /// pièces modélisées (m, `kit.rs`).
    pub sun: Vec4,
    /// Ciel reflété par les vitres : horizon et zénith (linéaire).
    pub sky_low: Vec4,
    pub sky_high: Vec4,
}

/// Extension du matériau standard. Les emplacements 0 à 99 sont réservés au matériau de base.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct FacadeExt {
    #[uniform(100)]
    pub params: FacadeParams,
    /// Relief, rugosité et variations de la pierre (P84).
    #[texture(101)]
    #[sampler(102)]
    pub stone: Option<Handle<Image>>,
    /// Lumière précalculée de la ville (`light.rs`).
    #[uniform(110)]
    pub baked: super::light::BakedParams,
    #[texture(111, dimension = "3d")]
    #[sampler(112)]
    pub sky_volume: Option<Handle<Image>>,
}

impl MaterialExtension for FacadeExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/facade.wesl".into()
    }
}

impl FacadeExt {
    /// Extension réglée d'après le style de la ville ; de jour, lampes éteintes. `relief` : les
    /// façades sont en relief (`map/relief.rs`).
    pub fn from_style(style: &FacadeStyle, stone: Option<Handle<Image>>, relief: bool) -> Self {
        let mut p = FacadeParams {
            light: Vec4::new(
                0.0,
                1.0,
                f32::from(u8::from(style.interior_windows)),
                style.lit_share,
            ),
            shares: Vec4::new(
                style.tv_share,
                style.curtain_share,
                style.room_colors.len() as f32,
                style.shutter_colors.len() as f32,
            ),
            style: Vec4::new(
                f32::from(u8::from(style.haussmann)),
                UPPER_BAY_W,
                f32::from(u8::from(relief)),
                0.0,
            ),
            ..default()
        };
        for (slot, c) in p.shutters.iter_mut().zip(&style.shutter_colors) {
            let l = Color::srgb(c[0], c[1], c[2]).to_linear();
            *slot = Vec4::new(l.red, l.green, l.blue, 1.0);
        }
        for (slot, c) in p.rooms.iter_mut().zip(&style.room_colors) {
            *slot = Vec4::new(c[0], c[1], c[2], 1.0);
        }
        Self {
            params: p,
            stone,
            ..default()
        }
    }

    /// Lampes allumées (`lamps`, 0 à 1) et lumière du jour (`day`, 0 à 1) ; appelé par `world/`.
    pub fn set_light(&mut self, lamps: f32, day: f32) {
        self.params.light.x = lamps;
        self.params.light.y = day;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_fills_the_uniform() {
        let style = FacadeStyle {
            shutter_colors: vec![[1.0, 1.0, 1.0], [0.0, 0.0, 0.0]],
            room_colors: vec![[0.5, 0.25, 0.1]],
            ..default()
        };
        let ext = FacadeExt::from_style(&style, None, false);
        let p = ext.params;
        assert_eq!(p.light.z, 1.0);
        assert_eq!(p.style.z, 0.0);
        assert_eq!(
            FacadeExt::from_style(&style, None, true).params.style.z,
            1.0
        );
        assert_eq!((p.shares.z, p.shares.w), (1.0, 2.0));
        assert!((p.shutters[0].x - 1.0).abs() < 1e-5 && p.shutters[1].x == 0.0);
        assert_eq!(p.rooms[0].truncate(), Vec3::new(0.5, 0.25, 0.1));
        let off = FacadeExt::from_style(
            &FacadeStyle {
                interior_windows: false,
                ..default()
            },
            None,
            false,
        );
        assert_eq!(off.params.light.z, 0.0);
    }
}
