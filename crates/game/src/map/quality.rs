//! Qualité graphique : ombres, brouillard, plan lointain, et (Haute et Ultra, P56) la chaîne HDR :
//! tonemapping AgX, étalonnage, bloom, vignette, netteté et passe « look ».

use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
use bevy::camera::Hdr;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::post_process::bloom::Bloom;
use bevy::post_process::effect_stack::Vignette;
use bevy::prelude::*;
use bevy::render::view::{ColorGrading, Tonemapping};

use crate::world::{LookSettings, vignette};

/// Couleur du ciel et du brouillard (nuit tombante, bleu-gris).
pub const FOG_COLOR: Color = Color::srgb(0.16, 0.18, 0.27);
/// Lumière chaude de fin de journée.
const SUN_COLOR: Color = Color::srgb(1.0, 0.78, 0.52);
/// Ambiante bleutée.
const AMBIENT_COLOR: Color = Color::srgb(0.55, 0.65, 0.95);
/// Distance d'ombre (une seule cascade) en Medium.
const SHADOW_DISTANCE: f32 = 80.0;
/// Marge entre la fin du brouillard et le plan lointain de la caméra.
const FAR_MARGIN: f32 = 10.0;

/// Niveau de qualité, éditable dans l'inspecteur. Au lancement : `--low` ou
/// `--quality=low|medium|high|ultra`. Haute (par défaut) et Ultra ajoutent la chaîne HDR.
#[derive(Resource, Reflect, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[reflect(Resource)]
pub enum Quality {
    Low,
    Medium,
    #[default]
    High,
    Ultra,
}

impl Quality {
    pub const ALL: [Quality; 4] = [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra];

    /// Nom écrit dans `settings.json` (ne change jamais : les anciens fichiers restent lisibles).
    pub fn name(self) -> &'static str {
        match self {
            Quality::Low => "Low",
            Quality::Medium => "Medium",
            Quality::High => "High",
            Quality::Ultra => "Ultra",
        }
    }

    /// Nom affiché dans le menu.
    pub fn label(self) -> &'static str {
        match self {
            Quality::Low => "Basse",
            Quality::Medium => "Moyenne",
            Quality::High => "Haute",
            Quality::Ultra => "Ultra",
        }
    }

    /// Lit un nom, sans tenir compte de la casse (`--quality=`, `settings.json`).
    pub fn from_name(s: &str) -> Option<Quality> {
        Quality::ALL
            .into_iter()
            .find(|q| q.name().eq_ignore_ascii_case(s))
    }

    /// Le niveau suivant (`dir` > 0) ou précédent, en boucle.
    pub fn step(self, dir: i32) -> Quality {
        let n = Quality::ALL.len() as i32;
        let i = Quality::ALL.iter().position(|&q| q == self).unwrap_or(0) as i32;
        Quality::ALL[(i + dir.signum()).rem_euclid(n) as usize]
    }
}

/// Distance (m) à laquelle le brouillard atteint sa densité maximale.
pub fn fog_end(q: Quality) -> f32 {
    match q {
        Quality::Low => 150.0,
        Quality::Medium | Quality::High | Quality::Ultra => 220.0,
    }
}

/// Toutes les qualités sauf Basse projettent des ombres.
pub fn shadows_on(q: Quality) -> bool {
    q != Quality::Low
}

/// Haute et Ultra : caméra HDR, tonemapping AgX, étalonnage, bloom, vignette et passe « look ».
pub fn hdr_on(q: Quality) -> bool {
    q >= Quality::High
}

/// Ultra seulement : netteté adaptative au contraste (CAS).
pub fn sharpen_on(q: Quality) -> bool {
    q == Quality::Ultra
}

/// Plan lointain : juste après le brouillard, pour ne pas dessiner ce qu'on ne voit plus.
pub fn far_plane(q: Quality) -> f32 {
    fog_end(q) + FAR_MARGIN
}

/// Marqueur du soleil (lumière directionnelle).
#[derive(Component)]
pub struct Sun;

/// Lumière du soleil, ambiante et couleur du ciel (une fois au démarrage).
pub fn spawn_lights(mut commands: Commands) {
    commands.insert_resource(GlobalAmbientLight {
        color: AMBIENT_COLOR,
        brightness: 250.0,
        ..default()
    });
    commands.insert_resource(ClearColor(FOG_COLOR));
    commands.spawn((
        Name::new("Sun"),
        Sun,
        DirectionalLight {
            color: SUN_COLOR,
            illuminance: 7_000.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-1.0, 2.0, 1.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Applique la qualité au soleil et aux caméras, quand elle change ou qu'une caméra apparaît.
pub fn apply_quality(
    mut commands: Commands,
    quality: Res<Quality>,
    new_cameras: Query<(), Added<Camera3d>>,
    mut cameras: Query<(Entity, &mut Projection), With<Camera3d>>,
    mut suns: Query<(Entity, &mut DirectionalLight), With<Sun>>,
) {
    if !quality.is_changed() && new_cameras.is_empty() {
        return;
    }
    let q = *quality;
    for (sun, mut light) in &mut suns {
        light.shadow_maps_enabled = shadows_on(q);
        commands.entity(sun).insert(
            CascadeShadowConfigBuilder {
                num_cascades: 1,
                maximum_distance: SHADOW_DISTANCE,
                ..default()
            }
            .build(),
        );
    }
    for (camera, mut projection) in &mut cameras {
        if let Projection::Perspective(p) = projection.as_mut() {
            p.far = far_plane(q);
        }
        let mut cam = commands.entity(camera);
        cam.insert(DistanceFog {
            color: FOG_COLOR,
            falloff: FogFalloff::Linear {
                start: fog_end(q) * 0.5,
                end: fog_end(q),
            },
            ..default()
        });
        if hdr_on(q) {
            // `Bloom` exige déjà `Hdr`, on l'écrit quand même pour que ce soit lisible.
            cam.insert((
                Hdr,
                Tonemapping::AgX,
                Bloom::NATURAL,
                vignette(),
                LookSettings::new(),
            ));
        } else {
            // Rendu d'avant P56 : LDR, tonemapping par défaut de Bevy, aucun effet.
            cam.insert((Tonemapping::default(), ColorGrading::default()))
                .remove::<(Hdr, Bloom, Vignette, LookSettings)>();
        }
        if sharpen_on(q) {
            cam.insert(ContrastAdaptiveSharpening::default());
        } else {
            cam.remove::<ContrastAdaptiveSharpening>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_fog_is_closer_and_has_no_shadows() {
        assert_eq!(fog_end(Quality::Low), 150.0);
        assert_eq!(fog_end(Quality::Medium), 220.0);
        assert!(!shadows_on(Quality::Low));
        for q in [Quality::Medium, Quality::High, Quality::Ultra] {
            assert!(shadows_on(q), "{q:?}");
        }
    }

    #[test]
    fn high_is_the_default_and_only_high_and_ultra_use_hdr() {
        assert_eq!(Quality::default(), Quality::High);
        let hdr: Vec<_> = Quality::ALL.into_iter().filter(|&q| hdr_on(q)).collect();
        assert_eq!(hdr, [Quality::High, Quality::Ultra]);
        assert!(sharpen_on(Quality::Ultra) && !sharpen_on(Quality::High));
    }

    #[test]
    fn names_round_trip_and_stepping_wraps() {
        for q in Quality::ALL {
            assert_eq!(Quality::from_name(q.name()), Some(q));
            assert_eq!(q.step(1).step(-1), q);
        }
        assert_eq!(Quality::from_name("ultra"), Some(Quality::Ultra));
        assert_eq!(Quality::from_name("nope"), None);
        assert_eq!(Quality::Ultra.step(1), Quality::Low);
        assert_eq!(Quality::Low.step(-1), Quality::Ultra);
    }

    #[test]
    fn far_plane_is_just_past_fog() {
        for q in Quality::ALL {
            assert!(far_plane(q) > fog_end(q));
            assert!(far_plane(q) < fog_end(q) * 1.2);
        }
    }
}
