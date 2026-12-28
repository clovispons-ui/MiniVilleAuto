//! Qualité graphique : ombres, brouillard, plan lointain, et (Haute et Ultra, P56) la chaîne HDR :
//! tonemapping AgX, étalonnage, bloom, vignette, netteté et passe « look ».
//!
//! Cinéma (hors plan, 23/12/2026) : le rendu réaliste, pour une vraie carte graphique. Il ajoute à
//! Ultra des ombres plus nettes et plus loin, des ombres de contact, le flou de mouvement, une vue
//! plus longue, et (au lancement seulement) des façades en relief et une rue plus dense. Il n'existe
//! que pour les villes dont le profil a un bloc `cinema` ; ailleurs, il retombe sur Ultra.

use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
use bevy::anti_alias::smaa::Smaa;
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::Hdr;
use bevy::core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass, NormalPrepass};
use bevy::light::{
    CascadeShadowConfigBuilder, DirectionalLightShadowMap, FogVolume, ShadowFilteringMethod,
    VolumetricFog, VolumetricLight,
};
use bevy::pbr::{
    ContactShadows, DistanceFog, FogFalloff, ScreenSpaceAmbientOcclusion,
    ScreenSpaceAmbientOcclusionQualityLevel,
};
use bevy::post_process::bloom::Bloom;
use bevy::post_process::effect_stack::Vignette;
use bevy::post_process::motion_blur::MotionBlur;
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
use bevy::render::occlusion_culling::OcclusionCulling;
use bevy::render::view::{ColorGrading, Msaa, Tonemapping};

use crate::combat::LifeCinematic;
use crate::core::{MainCamera, TimeOfDay};
use crate::world::{LookSettings, golden_hour, tonemapper, vignette};

/// Couleur du ciel et du brouillard (nuit tombante, bleu-gris).
pub const FOG_COLOR: Color = Color::srgb(0.16, 0.18, 0.27);
/// Lumière chaude de fin de journée.
const SUN_COLOR: Color = Color::srgb(1.0, 0.78, 0.52);
/// Ambiante bleutée.
const AMBIENT_COLOR: Color = Color::srgb(0.55, 0.65, 0.95);
/// Ombres : Moyenne garde une cascade jusqu'à 80 m ; Haute et Ultra en ont 3 et 4 jusqu'à 230 m.
const SHADOW_DISTANCE_MEDIUM: f32 = 80.0;
const SHADOW_DISTANCE_HIGH: f32 = 230.0;
/// Cinéma : 4 cascades jusqu'à 320 m, la première serrée sur les 9 premiers mètres (ombres nettes
/// des personnages, des balcons et des fenêtres proches).
const SHADOW_DISTANCE_CINEMA: f32 = 320.0;
const FIRST_CASCADE_CINEMA: f32 = 9.0;
/// Cinéma : flou de mouvement d'une caméra de cinéma (obturateur à 180°), 7 échantillons.
const MOTION_BLUR_SHUTTER: f32 = 0.5;
const MOTION_BLUR_SAMPLES: u32 = 3;
/// Cinéma : ombres de contact (pieds, roues, mobilier posé au sol), rayon court.
const CONTACT_SHADOW_STEPS: u32 = 24;
const CONTACT_SHADOW_LENGTH: f32 = 0.45;
/// Cinéma : largeur du soleil pour les ombres (réglage de Bevy, sans unité). L'ombre est nette au
/// contact de l'objet et s'adoucit en s'éloignant (PCSS), comme sous un vrai soleil.
const SUN_SOFTNESS: f32 = 6.0;
/// Haute et Ultra : le brouillard s'éclaire de la couleur du soleil quand on le regarde en face
/// (halo chaud), concentré par l'exposant.
/// L'alpha dose le halo : le dôme du ciel (`world/dome.rs`) applique la même formule, pour que le
/// brouillard se fonde dans le ciel.
pub const SUN_GLOW: Color = Color::srgba(1.0, 0.88, 0.70, 0.05);
pub const SUN_GLOW_EXPONENT: f32 = 12.0;
/// Début du brouillard, en part de sa fin. Vue longue : une brume légère dès le bout de la rue. Vue
/// courte : plus tard, sinon les façades proches pâlissent.
pub fn fog_start(q: Quality) -> f32 {
    if fog_end(q) > 300.0 { 0.2 } else { 0.5 }
}
/// Marge entre la fin du brouillard et le plan lointain de la caméra.
const FAR_MARGIN: f32 = 10.0;

/// Niveau de qualité, éditable dans l'inspecteur. Au lancement : `--low` ou
/// `--quality=low|medium|high|ultra|cinema`. Haute (par défaut), Ultra et Cinéma ajoutent la chaîne
/// HDR. Cinéma n'existe que dans les villes qui le déclarent (`CityProfile::cinema`).
#[derive(Resource, Reflect, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[reflect(Resource)]
pub enum Quality {
    Low,
    Medium,
    #[default]
    High,
    Ultra,
    Cinema,
}

impl Quality {
    pub const ALL: [Quality; 5] = [
        Quality::Low,
        Quality::Medium,
        Quality::High,
        Quality::Ultra,
        Quality::Cinema,
    ];

    /// Nom écrit dans `settings.json` (ne change jamais : les anciens fichiers restent lisibles).
    pub fn name(self) -> &'static str {
        match self {
            Quality::Low => "Low",
            Quality::Medium => "Medium",
            Quality::High => "High",
            Quality::Ultra => "Ultra",
            Quality::Cinema => "Cinema",
        }
    }

    /// Nom affiché dans le menu.
    pub fn label(self) -> &'static str {
        match self {
            Quality::Low => "Basse",
            Quality::Medium => "Moyenne",
            Quality::High => "Haute",
            Quality::Ultra => "Ultra",
            Quality::Cinema => "Cinéma",
        }
    }

    /// Lit un nom, sans tenir compte de la casse (`--quality=`, `settings.json`).
    pub fn from_name(s: &str) -> Option<Quality> {
        Quality::ALL
            .into_iter()
            .find(|q| q.name().eq_ignore_ascii_case(s))
    }

    /// Le niveau suivant (`dir` > 0) ou précédent, en boucle. `cinema` : la ville a le rendu
    /// réaliste ; sinon on saute Cinéma.
    pub fn step(self, dir: i32, cinema: bool) -> Quality {
        let levels = Quality::available(cinema);
        let n = levels.len() as i32;
        let i = levels.iter().position(|&q| q == self).unwrap_or(0) as i32;
        levels[(i + dir.signum()).rem_euclid(n) as usize]
    }

    /// Les niveaux proposés : tous, sauf Cinéma si la ville ne l'a pas.
    pub fn available(cinema: bool) -> &'static [Quality] {
        if cinema {
            &Quality::ALL
        } else {
            &Quality::ALL[..4]
        }
    }

    /// Cinéma devient Ultra dans une ville sans rendu réaliste ; les autres niveaux ne changent pas.
    pub fn for_city(self, cinema: bool) -> Quality {
        if self == Quality::Cinema && !cinema {
            Quality::Ultra
        } else {
            self
        }
    }
}

/// La ville courante a-t-elle le rendu réaliste (bloc `cinema` du profil) ?
pub fn city_has_cinema() -> bool {
    crate::city::profile().cinema.is_some()
}

/// Au démarrage : Cinéma lu dans les options ou sur la ligne de commande retombe sur Ultra dans
/// une ville qui ne l'a pas.
pub fn clamp_to_city(mut quality: ResMut<Quality>) {
    let q = quality.for_city(city_has_cinema());
    if q != *quality {
        info!("qualité Cinéma réservée aux villes qui l'ont : Ultra à la place");
        *quality = q;
    }
}

/// Cinéma : rendu réaliste (effets en plus d'Ultra, façades en relief, rue dense).
pub fn cinema_on(q: Quality) -> bool {
    q == Quality::Cinema
}

/// Mobilier de rue dense (potelets, corbeilles, horodateurs, deux-roues, panneaux, colonnes),
/// platanes à vrai feuillage et enseignes fines : Haute, Ultra et Cinéma (24/12/2026 : les rues
/// paraissaient vides en Haute ; P85). Les platanes sont allégés hors Cinéma.
pub fn street_clutter_on(q: Quality) -> bool {
    matches!(q, Quality::High | Quality::Ultra | Quality::Cinema)
}

/// Distance (m) à laquelle le brouillard atteint sa densité maximale.
pub fn fog_end(q: Quality) -> f32 {
    match q {
        Quality::Low => 150.0,
        Quality::Medium => 220.0,
        Quality::High | Quality::Ultra => 600.0,
        Quality::Cinema => 900.0,
    }
}

/// En altitude (avion, hélicoptère), on voit plus loin : la vue s'allonge entre ces deux hauteurs (m).
const RISE_FROM: f32 = 12.0;
const RISE_TO: f32 = 90.0;

/// Portée de vue à `height` m du sol. Les qualités à brouillard court gagnent le plus : à 200 km/h,
/// 150 m de visibilité ne laissent pas le temps d'éviter un immeuble.
pub fn view_reach(q: Quality, height: f32) -> f32 {
    let gain = if hdr_on(q) { 0.5 } else { 2.0 };
    let t = ((height - RISE_FROM) / (RISE_TO - RISE_FROM)).clamp(0.0, 1.0);
    fog_end(q) * (1.0 + gain * t * t * (3.0 - 2.0 * t))
}

/// Portée de vue du moment (m) : fin du brouillard et limite d'affichage des cellules.
#[derive(Resource)]
pub struct ViewReach(pub f32);

impl Default for ViewReach {
    fn default() -> Self {
        Self(fog_end(Quality::default()))
    }
}

/// Suit la hauteur de la caméra : portée de vue, et plan lointain qui reste derrière le brouillard.
pub fn follow_height(
    quality: Res<Quality>,
    mut reach: ResMut<ViewReach>,
    mut camera: Single<(&Transform, &mut Projection), MainCamera>,
) {
    let now = view_reach(*quality, camera.0.translation.y);
    if (now - reach.0).abs() < 0.5 {
        return;
    }
    reach.0 = now;
    if let Projection::Perspective(p) = camera.1.as_mut() {
        p.far = far_plane(*quality).max(now + FAR_MARGIN);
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

/// Ultra et Cinéma : netteté adaptative au contraste (CAS).
pub fn sharpen_on(q: Quality) -> bool {
    q >= Quality::Ultra
}

/// Avec `--occlusion`, en Haute et au-delà : la carte graphique saute les objets cachés derrière les
/// immeubles (occlusion culling, deux passes de profondeur). Il faut la prépasse de profondeur, que
/// la SSAO apporte, et pas de MSAA : Basse et Moyenne ne l'ont donc pas. Coupé par défaut : aucun
/// gain mesurable en rendu logiciel (PROGRESS, 26/12/2026), à juger sur la vraie carte graphique.
pub fn occlusion_on(q: Quality) -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    hdr_on(q) && *ON.get_or_init(|| std::env::args().any(|a| a == "--occlusion"))
}

/// Nombre de cascades d'ombre du soleil.
pub fn shadow_cascades(q: Quality) -> usize {
    match q {
        Quality::Low | Quality::Medium => 1,
        Quality::High => 3,
        Quality::Ultra | Quality::Cinema => 4,
    }
}

/// Distance (m) jusqu'où le soleil projette des ombres.
pub fn shadow_distance(q: Quality) -> f32 {
    if cinema_on(q) {
        SHADOW_DISTANCE_CINEMA
    } else if hdr_on(q) {
        SHADOW_DISTANCE_HIGH
    } else {
        SHADOW_DISTANCE_MEDIUM
    }
}

/// Taille de la carte d'ombre, par cascade (puissance de deux) : 4096 en Ultra et Cinéma.
pub fn shadow_map_size(q: Quality) -> usize {
    if q >= Quality::Ultra { 4096 } else { 2048 }
}

/// Ultra et Cinéma : anti-crénelage temporel (TAA). Haute : SMAA. Les deux exigent `Msaa::Off`,
/// comme la SSAO ; Basse et Moyenne gardent le MSAA 4x.
pub fn taa_on(q: Quality) -> bool {
    q >= Quality::Ultra
}

/// Ultra et Cinéma : brouillard volumétrique, rayons du soleil dans l'air (surtout au coucher).
pub fn volumetric_on(q: Quality) -> bool {
    q >= Quality::Ultra
}

/// Pas de raymarching du brouillard volumétrique (Bevy en met 64 par défaut : trop pour l'Iris Xe).
/// Cinéma en met deux fois plus : les rayons ne crénellent plus.
const VOLUMETRIC_STEPS: u32 = 24;
const VOLUMETRIC_STEPS_CINEMA: u32 = 48;
/// Densité de l'air chargé de poussière : assez pour voir les rayons, pas pour noyer la rue.
const VOLUMETRIC_DENSITY: f32 = 0.006;
/// Boîte de brouillard autour de la caméra : large dans le plan, haute comme les toits.
const VOLUMETRIC_BOX: Vec3 = Vec3::new(400.0, 60.0, 400.0);

/// Cinéma : densité de l'air en plein jour (part de `VOLUMETRIC_DENSITY`), et ce qui s'y ajoute au
/// lever et au coucher du soleil, quand les rayons prennent sa couleur.
const CINEMA_HAZE: f32 = 0.65;
const GOLDEN_HAZE: f32 = 1.0;

/// Boîte de brouillard volumétrique, recentrée sur la caméra à chaque image.
#[derive(Component)]
pub struct SunFogVolume;

/// Plan lointain : juste après le brouillard en Basse/Moyenne ; repoussé à 6 km en
/// Haute/Ultra pour inclure le relief de l'horizon (les bâtiments restent bornés par les cellules LOD).
pub fn far_plane(q: Quality) -> f32 {
    if hdr_on(q) {
        6000.0
    } else {
        fog_end(q) + FAR_MARGIN
    }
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
    new_cameras: Query<(), (Added<Camera3d>, MainCamera)>,
    mut cameras: Query<(Entity, &mut Projection), MainCamera>,
    mut suns: Query<(Entity, &mut DirectionalLight), With<Sun>>,
    volumes: Query<Entity, With<SunFogVolume>>,
) {
    if !quality.is_changed() && new_cameras.is_empty() {
        return;
    }
    let q = *quality;
    if volumetric_on(q) {
        if volumes.is_empty() {
            commands.spawn((
                Name::new("Brouillard volumétrique"),
                SunFogVolume,
                FogVolume {
                    density_factor: VOLUMETRIC_DENSITY,
                    // Pas d'absorption : elle assombrirait toute la rue au lieu d'ajouter des rayons.
                    absorption: 0.0,
                    ..default()
                },
                Transform::from_scale(VOLUMETRIC_BOX),
            ));
        }
    } else {
        for v in &volumes {
            commands.entity(v).despawn();
        }
    }
    for (sun, mut light) in &mut suns {
        light.shadow_maps_enabled = shadows_on(q);
        light.contact_shadows_enabled = cinema_on(q);
        light.soft_shadow_size = cinema_on(q).then_some(SUN_SOFTNESS);
        if volumetric_on(q) {
            commands.entity(sun).insert(VolumetricLight);
        } else {
            commands.entity(sun).remove::<VolumetricLight>();
        }
        commands.entity(sun).insert(
            CascadeShadowConfigBuilder {
                num_cascades: shadow_cascades(q),
                maximum_distance: shadow_distance(q),
                first_cascade_far_bound: if cinema_on(q) {
                    FIRST_CASCADE_CINEMA
                } else {
                    CascadeShadowConfigBuilder::default().first_cascade_far_bound
                },
                ..default()
            }
            .build(),
        );
    }
    commands.insert_resource(DirectionalLightShadowMap {
        size: shadow_map_size(q),
    });
    for (camera, mut projection) in &mut cameras {
        if let Projection::Perspective(p) = projection.as_mut() {
            p.far = far_plane(q);
        }
        let mut cam = commands.entity(camera);
        cam.insert(DistanceFog {
            color: FOG_COLOR,
            directional_light_color: if hdr_on(q) { SUN_GLOW } else { Color::NONE },
            directional_light_exponent: SUN_GLOW_EXPONENT,
            falloff: FogFalloff::Linear {
                start: fog_end(q) * fog_start(q),
                end: fog_end(q),
            },
        });
        if hdr_on(q) {
            // `Bloom` exige déjà `Hdr`, on l'écrit quand même pour que ce soit lisible.
            cam.insert((
                Hdr,
                tonemapper(),
                Bloom::NATURAL,
                vignette(),
                LookSettings::new(),
                // SSAO : DepthPrepass et NormalPrepass viennent avec (`#[require]`) ; Bevy
                // l'ignore avec le MSAA, d'où `Msaa::Off` et un anti-crénelage en post-traitement.
                Msaa::Off,
                ScreenSpaceAmbientOcclusion {
                    quality_level: if cinema_on(q) {
                        ScreenSpaceAmbientOcclusionQualityLevel::Ultra
                    } else if taa_on(q) {
                        ScreenSpaceAmbientOcclusionQualityLevel::High
                    } else {
                        ScreenSpaceAmbientOcclusionQualityLevel::Medium
                    },
                    ..default()
                },
            ));
            if taa_on(q) {
                cam.remove::<Smaa>().insert(TemporalAntiAliasing::default());
            } else {
                cam.remove::<(
                    TemporalAntiAliasing,
                    TemporalJitter,
                    MipBias,
                    MotionVectorPrepass,
                )>()
                .insert(Smaa::default());
            }
        } else {
            // Rendu d'avant P56 : LDR, tonemapping par défaut de Bevy, aucun effet.
            cam.insert((
                Tonemapping::default(),
                ColorGrading::default(),
                Msaa::Sample4,
            ))
            .remove::<(
                Hdr,
                Bloom,
                Vignette,
                LookSettings,
                ScreenSpaceAmbientOcclusion,
                Smaa,
                TemporalAntiAliasing,
                TemporalJitter,
                MipBias,
                MotionVectorPrepass,
                DepthPrepass,
                NormalPrepass,
            )>();
        }
        if occlusion_on(q) {
            cam.insert(OcclusionCulling);
        } else {
            cam.remove::<OcclusionCulling>();
        }
        if cinema_on(q) {
            // Filtrage des ombres qui varie d'une image à l'autre : le TAA le lisse en pénombre douce.
            cam.insert((
                ShadowFilteringMethod::Temporal,
                ContactShadows {
                    linear_steps: CONTACT_SHADOW_STEPS,
                    length: CONTACT_SHADOW_LENGTH,
                    ..default()
                },
                MotionBlur {
                    shutter_angle: MOTION_BLUR_SHUTTER,
                    samples: MOTION_BLUR_SAMPLES,
                },
            ));
        } else {
            cam.insert(ShadowFilteringMethod::default())
                .remove::<(ContactShadows, MotionBlur)>();
        }
        if volumetric_on(q) {
            cam.insert(VolumetricFog {
                step_count: if cinema_on(q) {
                    VOLUMETRIC_STEPS_CINEMA
                } else {
                    VOLUMETRIC_STEPS
                },
                ..default()
            });
        } else {
            cam.remove::<VolumetricFog>();
        }
        if sharpen_on(q) {
            cam.insert(ContrastAdaptiveSharpening::default());
        } else {
            cam.remove::<ContrastAdaptiveSharpening>();
        }
    }
}

/// Densité de l'air selon l'heure (Cinéma) : rayons marqués à l'heure dorée, discrets à midi.
pub fn thicken_haze(
    quality: Res<Quality>,
    tod: Res<TimeOfDay>,
    mut volumes: Query<&mut FogVolume, With<SunFogVolume>>,
) {
    let haze = if cinema_on(*quality) {
        CINEMA_HAZE + GOLDEN_HAZE * golden_hour(tod.hours)
    } else {
        1.0
    };
    let density = VOLUMETRIC_DENSITY * haze;
    for mut v in &mut volumes {
        if (v.density_factor - density).abs() > VOLUMETRIC_DENSITY * 0.02 {
            v.density_factor = density;
        }
    }
}

/// La mort et l'arrestation passent en noir et blanc via l'étalonnage global existant.
pub fn sync_life_grading(
    cinematic: Res<LifeCinematic>,
    mut cameras: Query<&mut ColorGrading, MainCamera>,
) {
    let saturation = if cinematic.0.outcome().is_some() {
        0.0
    } else {
        1.0
    };
    for mut grading in &mut cameras {
        if grading.global.post_saturation != saturation {
            grading.global.post_saturation = saturation;
        }
    }
}

/// Garde la boîte de brouillard centrée sur la caméra (Y = mi-hauteur de la boîte).
pub fn follow_camera(
    camera: Single<&GlobalTransform, MainCamera>,
    mut volumes: Query<&mut Transform, With<SunFogVolume>>,
) {
    let c = camera.translation();
    for mut t in &mut volumes {
        t.translation = Vec3::new(c.x, VOLUMETRIC_BOX.y * 0.5, c.z);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_fog_is_closer_and_has_no_shadows() {
        assert_eq!(fog_end(Quality::Low), 150.0);
        assert_eq!(fog_end(Quality::Medium), 220.0);
        assert_eq!(fog_end(Quality::High), 600.0);
        assert_eq!(fog_end(Quality::Ultra), 600.0);
        assert_eq!(fog_end(Quality::Cinema), 900.0);
        assert!(!shadows_on(Quality::Low));
        for q in [
            Quality::Medium,
            Quality::High,
            Quality::Ultra,
            Quality::Cinema,
        ] {
            assert!(shadows_on(q), "{q:?}");
        }
    }

    #[test]
    fn high_is_the_default_and_only_high_ultra_and_cinema_use_hdr() {
        assert_eq!(Quality::default(), Quality::High);
        let hdr: Vec<_> = Quality::ALL.into_iter().filter(|&q| hdr_on(q)).collect();
        assert_eq!(hdr, [Quality::High, Quality::Ultra, Quality::Cinema]);
        assert!(sharpen_on(Quality::Ultra) && !sharpen_on(Quality::High));
        assert!(sharpen_on(Quality::Cinema) && taa_on(Quality::Cinema));
        assert!(volumetric_on(Quality::Cinema));
        let cinema: Vec<_> = Quality::ALL.into_iter().filter(|&q| cinema_on(q)).collect();
        assert_eq!(cinema, [Quality::Cinema]);
        let dense: Vec<_> = Quality::ALL
            .into_iter()
            .filter(|&q| street_clutter_on(q))
            .collect();
        assert_eq!(dense, [Quality::High, Quality::Ultra, Quality::Cinema]);
    }

    #[test]
    fn cinema_only_exists_in_cities_that_have_it() {
        assert_eq!(Quality::Cinema.for_city(false), Quality::Ultra);
        assert_eq!(Quality::Cinema.for_city(true), Quality::Cinema);
        for q in &Quality::ALL[..4] {
            assert_eq!(q.for_city(false), *q);
        }
        assert!(!Quality::available(false).contains(&Quality::Cinema));
        assert!(Quality::available(true).contains(&Quality::Cinema));
        // Le menu saute Cinéma dans une ville qui ne l'a pas.
        assert_eq!(Quality::Ultra.step(1, false), Quality::Low);
        assert_eq!(Quality::Ultra.step(1, true), Quality::Cinema);
        assert_eq!(Quality::Low.step(-1, true), Quality::Cinema);
        assert_eq!(Quality::from_name("cinema"), Some(Quality::Cinema));
    }

    #[test]
    fn shadows_reach_further_and_sharper_with_quality() {
        assert_eq!(shadow_cascades(Quality::Medium), 1);
        assert_eq!(shadow_distance(Quality::Medium), 80.0);
        assert_eq!(shadow_cascades(Quality::High), 3);
        assert_eq!(shadow_cascades(Quality::Ultra), 4);
        for q in [Quality::High, Quality::Ultra] {
            assert_eq!(shadow_distance(q), 230.0);
        }
        assert!(shadow_distance(Quality::Cinema) > 300.0);
        assert_eq!(shadow_cascades(Quality::Cinema), 4);
        for q in Quality::ALL {
            assert!(shadow_map_size(q).is_power_of_two());
        }
        assert_eq!(shadow_map_size(Quality::Ultra), 4096);
        assert_eq!(shadow_map_size(Quality::High), 2048);
        assert!(taa_on(Quality::Ultra) && !taa_on(Quality::High));
    }

    #[test]
    fn names_round_trip_and_stepping_wraps() {
        for q in Quality::ALL {
            assert_eq!(Quality::from_name(q.name()), Some(q));
            assert_eq!(q.step(1, true).step(-1, true), q);
        }
        for &q in Quality::available(false) {
            assert_eq!(q.step(1, false).step(-1, false), q);
        }
        assert_eq!(Quality::from_name("ultra"), Some(Quality::Ultra));
        assert_eq!(Quality::from_name("nope"), None);
        assert_eq!(Quality::Ultra.step(1, false), Quality::Low);
        assert_eq!(Quality::Low.step(-1, false), Quality::Ultra);
    }

    #[test]
    fn the_view_opens_up_with_height_only() {
        for q in Quality::ALL {
            assert_eq!(view_reach(q, 1.8), fog_end(q), "au sol, rien ne change");
            assert!(view_reach(q, 40.0) > fog_end(q));
            assert_eq!(view_reach(q, 90.0), view_reach(q, 400.0));
        }
        assert!(view_reach(Quality::Low, 100.0) >= 450.0);
    }

    #[test]
    fn far_plane_is_just_past_fog() {
        for q in Quality::ALL {
            assert!(far_plane(q) > fog_end(q));
            if !hdr_on(q) {
                assert!(far_plane(q) < fog_end(q) * 1.2);
            }
        }
    }
}
