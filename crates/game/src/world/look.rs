//! Le « look » de l'image (P56) : étalonnage selon l'heure (exposition, saturation, contraste,
//! bloom), vignette, et une passe plein écran à nous (`assets/shaders/look.wesl`) pour ce que
//! Bevy ne fait pas : ombres teintées bleu, hautes lumières chaudes, grain et flou.
//!
//! Tout ceci ne vit que sur la caméra en qualité Haute ou Ultra (voir `map::quality`). Les
//! courbes d'étalonnage sont pures (sans Bevy) et testées.
//!
//! Portage depuis `pattssun/GTA-Times-Square` (MIT) : les trois points clés (nuit, coucher, jour)
//! viennent de son réglage du moteur de rendu ; ses valeurs d'exposition sont des multiplicateurs,
//! que l'on convertit en EV (`log2`) pour `ColorGrading`.

use bevy::core_pipeline::Core3dSystems;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::post_process::bloom::Bloom;
use bevy::post_process::effect_stack::Vignette;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::render::view::{ColorGrading, Tonemapping};
use bevy::shader::ShaderRef;

use super::sky::{golden_hour, sun_dir};
use crate::core::TimeOfDay;
use crate::map::{Quality, cinema_on};

/// Un point clé d'étalonnage. `exposure` est un multiplicateur (1 = neutre).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grade {
    pub exposure: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub bloom: f32,
    /// Calibration (EV) ajoutée à `log2(exposure)` : les multiplicateurs du tableau viennent d'un
    /// autre moteur, et AgX éclaire trop à midi mais écrase les ombres la nuit.
    pub ev_bias: f32,
}

/// Points clés, avec la hauteur du soleil (même axe que `sky::STOPS`) : nuit, coucher, jour.
/// Le lever du soleil réutilise le point « coucher » (même hauteur).
const NIGHT: (f32, Grade) = (
    -0.30,
    Grade {
        exposure: 1.06,
        saturation: 1.16,
        // Presque neutre : plus haut, les zones loin des lampadaires virent au noir.
        contrast: 1.05,
        bloom: 0.32,
        ev_bias: 0.6,
    },
);
const DUSK: (f32, Grade) = (
    0.0,
    Grade {
        exposure: 1.13,
        saturation: 1.12,
        contrast: 1.12,
        bloom: 0.28,
        ev_bias: 0.25,
    },
);
const DAY: (f32, Grade) = (
    0.45,
    Grade {
        exposure: 1.30,
        saturation: 1.10,
        contrast: 1.12,
        bloom: 0.15,
        ev_bias: -0.35,
    },
);

fn mix(a: Grade, b: Grade, t: f32) -> Grade {
    let l = |x: f32, y: f32| x * (1.0 - t) + y * t;
    Grade {
        exposure: l(a.exposure, b.exposure),
        saturation: l(a.saturation, b.saturation),
        contrast: l(a.contrast, b.contrast),
        bloom: l(a.bloom, b.bloom),
        ev_bias: l(a.ev_bias, b.ev_bias),
    }
}

/// Étalonnage à l'heure `hours` : trois points clés interpolés linéairement selon la hauteur du
/// soleil, bornés aux extrémités (nuit profonde et plein jour).
pub fn grade_at(hours: f32) -> Grade {
    let y = sun_dir(hours)[1];
    let ((y0, a), (y1, b)) = if y < DUSK.0 {
        (NIGHT, DUSK)
    } else {
        (DUSK, DAY)
    };
    mix(a, b, ((y - y0) / (y1 - y0)).clamp(0.0, 1.0))
}

/// AgX désature naturellement : on compense la saturation du tableau.
const SATURATION_BOOST: f32 = 1.15;

// --- Réglages de la vignette et de la passe « look » -------------------------------------------

const VIGNETTE_INTENSITY: f32 = 0.25;
const VIGNETTE_RADIUS: f32 = 1.1;
const VIGNETTE_SMOOTHNESS: f32 = 2.5;
/// Ombres : facteur de couleur bleuté et force ; hautes lumières : chaud.
const SHADOW_TINT: [f32; 4] = [0.96, 0.99, 1.04, 0.6];
const HIGHLIGHT_TINT: [f32; 4] = [1.03, 1.01, 0.97, 0.6];
/// Cinéma : image plus contrastée et plus colorée, ombres plus froides et hautes lumières plus
/// chaudes, surtout à l'heure dorée.
const CINEMA_CONTRAST: f32 = 1.10;
const CINEMA_SATURATION: f32 = 1.07;
const CINEMA_SHADOWS: [f32; 4] = [0.93, 0.99, 1.07, 0.7];
const CINEMA_HIGHLIGHTS: [f32; 4] = [1.05, 1.01, 0.94, 0.7];
const GOLDEN_HIGHLIGHTS: [f32; 4] = [1.10, 1.00, 0.88, 0.8];
/// `--aces` : la courbe est déjà contrastée, et plus sombre qu'AgX : on compense.
const ACES_CONTRAST: f32 = 0.88;
const ACES_EV: f32 = 0.35;
/// Amplitude du grain.
const GRAIN: f32 = 0.010;
/// Le compteur d'images revient à zéro après ce nombre (précision des flottants du shader).
const FRAME_WRAP: u32 = 4096;

/// Flou de l'écran en pixels (0 = aucun). La pause (P77) le monte ; `--blur=<px>` le force.
#[derive(Resource, Default, Clone, Copy)]
pub struct ScreenBlur(pub f32);

/// Données de la passe plein écran, posées sur la caméra en qualité Haute et Ultra.
/// L'agencement (16 octets par ligne) doit rester le même que `LookSettings` dans `look.wesl`.
#[derive(Component, Clone, Copy, ShaderType, ExtractComponent, Default)]
#[extract_app(RenderApp)]
pub struct LookSettings {
    pub frame: f32,
    pub grain: f32,
    pub blur: f32,
    pub contrast: f32,
    pub shadow_tint: Vec4,
    pub highlight_tint: Vec4,
}

impl LookSettings {
    pub fn new() -> Self {
        Self {
            grain: GRAIN,
            contrast: 1.0,
            shadow_tint: Vec4::from(SHADOW_TINT),
            highlight_tint: Vec4::from(HIGHLIGHT_TINT),
            ..default()
        }
    }
}

impl FullscreenMaterial for LookSettings {
    fn fragment_shader() -> ShaderRef {
        "shaders/look.wesl".into()
    }

    /// Après le tonemapping : le grain et les teintes agissent sur l'image finale.
    fn schedule_configs(
        system: bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::BoxedSystem>,
    ) -> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::BoxedSystem> {
        system.in_set(Core3dSystems::PostProcess).after(tonemapping)
    }
}

/// La vignette que l'on pose sur la caméra en Haute et Ultra.
pub fn vignette() -> Vignette {
    Vignette {
        intensity: VIGNETTE_INTENSITY,
        radius: VIGNETTE_RADIUS,
        smoothness: VIGNETTE_SMOOTHNESS,
        ..default()
    }
}

pub fn plugin(app: &mut App) {
    let args: Vec<String> = std::env::args().collect();
    let blur = args
        .iter()
        .find_map(|a| a.strip_prefix("--blur="))
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(0.0);
    app.insert_resource(ScreenBlur(blur.max(0.0)))
        .add_plugins(FullscreenMaterialPlugin::<LookSettings>::default())
        .add_systems(Update, (apply_grade, update_look));
}

/// `--aces` : courbe ACES au lieu d'AgX, pour comparer. ACES est plus contrastée, mais vire les
/// couleurs vives (gyrophares, néons).
fn aces() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::args().any(|a| a == "--aces"))
}

/// La courbe qui ramène les intensités réelles à celles de l'écran (Haute, Ultra et Cinéma).
pub fn tonemapper() -> Tonemapping {
    if aces() {
        Tonemapping::AcesFitted
    } else {
        Tonemapping::AgX
    }
}

/// Étalonnage et bloom de la caméra selon l'heure.
fn apply_grade(
    tod: Res<TimeOfDay>,
    quality: Res<Quality>,
    mut cameras: Query<(&mut ColorGrading, &mut Bloom, &mut LookSettings), crate::core::MainCamera>,
) {
    let mut g = grade_at(tod.hours);
    let (mut shadow_tint, mut highlight_tint) =
        (Vec4::from(SHADOW_TINT), Vec4::from(HIGHLIGHT_TINT));
    if cinema_on(*quality) {
        // La nuit, plus de contraste boucherait les noirs.
        let day = ((sun_dir(tod.hours)[1] + 0.1) / 0.3).clamp(0.0, 1.0);
        g.contrast *= 1.0 + (CINEMA_CONTRAST - 1.0) * day;
        g.saturation *= CINEMA_SATURATION;
        shadow_tint = Vec4::from(CINEMA_SHADOWS);
        highlight_tint = Vec4::from(CINEMA_HIGHLIGHTS)
            .lerp(Vec4::from(GOLDEN_HIGHLIGHTS), golden_hour(tod.hours));
    }
    if aces() {
        g.contrast *= ACES_CONTRAST;
        g.ev_bias += ACES_EV;
    }
    for (mut grading, mut bloom, mut look) in &mut cameras {
        let grading = &mut *grading;
        grading.global.exposure = g.exposure.log2() + g.ev_bias;
        for section in [
            &mut grading.shadows,
            &mut grading.midtones,
            &mut grading.highlights,
        ] {
            section.saturation = g.saturation * SATURATION_BOOST;
        }
        // Le contraste se règle dans notre passe (voir `look.wesl`), pas dans `ColorGrading`.
        look.contrast = g.contrast;
        look.shadow_tint = shadow_tint;
        look.highlight_tint = highlight_tint;
        bloom.intensity = g.bloom;
    }
}

/// Compteur d'images (grain) et flou, copiés vers la passe.
fn update_look(blur: Res<ScreenBlur>, mut frame: Local<u32>, mut looks: Query<&mut LookSettings>) {
    *frame = (*frame + 1) % FRAME_WRAP;
    for mut look in &mut looks {
        look.frame = *frame as f32;
        look.blur = blur.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_points_are_hit_exactly() {
        assert_eq!(grade_at(0.0), NIGHT.1, "minuit : nuit");
        assert_eq!(grade_at(12.0), DAY.1, "midi : jour");
        let dusk = grade_at(18.0);
        let d = DUSK.1;
        for (a, b) in [
            (dusk.exposure, d.exposure),
            (dusk.saturation, d.saturation),
            (dusk.contrast, d.contrast),
            (dusk.bloom, d.bloom),
        ] {
            assert!((a - b).abs() < 1e-4, "coucher : {a} contre {b}");
        }
    }

    #[test]
    fn dawn_looks_like_dusk() {
        let (dawn, dusk) = (grade_at(6.0), grade_at(18.0));
        assert!((dawn.exposure - dusk.exposure).abs() < 1e-4);
        assert!((dawn.bloom - dusk.bloom).abs() < 1e-4);
    }

    #[test]
    fn grade_moves_smoothly_between_the_key_points() {
        // Du coucher à la nuit, le bloom monte sans saut et l'exposition baisse.
        let mut prev = grade_at(18.0);
        for step in 1..=60 {
            let g = grade_at(18.0 + step as f32 * 0.1);
            assert!(
                (g.bloom - prev.bloom).abs() < 0.02,
                "saut de bloom à {step}"
            );
            assert!((g.exposure - prev.exposure).abs() < 0.02);
            assert!((g.ev_bias - prev.ev_bias).abs() < 0.05);
            prev = g;
        }
        assert!(grade_at(21.0).bloom > grade_at(18.0).bloom);
        assert!(grade_at(21.0).exposure < grade_at(18.0).exposure);
        // De l'aube à midi : l'exposition monte, le bloom baisse.
        assert!(grade_at(9.0).exposure > grade_at(6.0).exposure);
        assert!(grade_at(9.0).bloom < grade_at(6.0).bloom);
    }

    #[test]
    fn every_hour_stays_between_the_extremes() {
        for h in 0..240 {
            let g = grade_at(h as f32 * 0.1);
            assert!(
                (1.06 - 1e-4..=1.30 + 1e-4).contains(&g.exposure),
                "{h} : {g:?}"
            );
            assert!(
                (0.15 - 1e-4..=0.32 + 1e-4).contains(&g.bloom),
                "{h} : {g:?}"
            );
            assert!(
                (1.10 - 1e-4..=1.16 + 1e-4).contains(&g.saturation),
                "{h} : {g:?}"
            );
        }
    }

    #[test]
    fn look_settings_default_tint_is_neutral() {
        let l = LookSettings::default();
        assert_eq!((l.grain, l.blur), (0.0, 0.0));
        assert_eq!(
            LookSettings::new().contrast,
            1.0,
            "contraste neutre tant que l'heure n'a pas joué"
        );
        assert_eq!(l.shadow_tint.w, 0.0, "force nulle = pas de teinte");
        assert!(LookSettings::new().grain > 0.0);
    }
}
