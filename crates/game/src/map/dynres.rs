//! Résolution dynamique (P80).
//!
//! `MainPassResolutionOverride` (Bevy 0.20.1) ne change que les passes principales : la SSAO, le
//! SMAA, le bloom et le tonemapping restent à pleine taille et liraient une texture à moitié vide.
//! On utilise donc le repli prévu : la caméra 3D dessine dans une image plus petite, qu'une
//! caméra 2D étire sur la fenêtre. L'interface (UI) passe par cette caméra 2D, donc elle reste
//! nette. À l'échelle 1,0 la caméra 3D dessine directement dans la fenêtre : aucun coût.
//!
//! Le réglage : on baisse à 0,75 sous 36 fps, à 0,5 sous 28,5 fps, et on remonte de 0,25 au-dessus
//! de 47 fps. Une remontée qui échoue double l'attente avant la suivante : chaque changement refait
//! les images de rendu, donc un petit à-coup.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::ui::IsDefaultUiCamera;
use bevy::window::PrimaryWindow;

use super::Quality;
use super::quality::hdr_on;
use crate::core::AppState;
use crate::hud::FpsWindow;

/// Pas d'échelle et bornes.
const STEP: f32 = 0.25;
const MIN_SCALE: f32 = 0.5;
/// Seuils (fps moyens sur une seconde).
///
/// Le premier palier (0,75) se voit à peine : on le prend tôt, avant que la conduite rapide ne
/// saccade. Le second se voit : on le garde pour les vrais ralentissements.
const LOW_FPS: f32 = 36.0;
const VERY_LOW_FPS: f32 = 28.5;
/// Sous 50, pour qu'un écran à 50 Hz puisse remonter.
const HIGH_FPS: f32 = 47.0;
/// Sous ce seuil, une seule seconde suffit pour baisser.
const EMERGENCY_FPS: f32 = 20.0;
/// Secondes consécutives sous le seuil bas / au-dessus du seuil haut avant de changer.
const DROP_AFTER: u32 = 2;
const RAISE_AFTER: u32 = 8;
/// Après une baisse, on attend avant de remonter (évite l'aller-retour 0,75 ↔ 1,0).
const RAISE_COOLDOWN: u32 = 30;
const RAISE_COOLDOWN_MAX: u32 = 240;
/// Une baisse moins de tant de secondes après une remontée : la remontée était une erreur.
const REGRET: u32 = 20;
/// Couche des éléments de la caméra d'affichage (le sprite), invisible pour la caméra 3D.
const BLIT_LAYER: usize = 31;
/// Format de l'image de rendu (celui qu'utilise Bevy pour la fenêtre).
const TARGET_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

/// Contrôleur pur : reçoit un fps moyen par seconde, renvoie l'échelle voulue.
#[derive(Clone, Debug, PartialEq)]
pub struct Controller {
    pub scale: f32,
    slow: u32,
    fast: u32,
    cooldown: u32,
    /// Attente après la prochaine baisse, et secondes depuis la dernière remontée.
    wait: u32,
    since_raise: u32,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            scale: 1.0,
            slow: 0,
            fast: 0,
            cooldown: 0,
            wait: RAISE_COOLDOWN,
            since_raise: REGRET,
        }
    }
}

impl Controller {
    /// À appeler une fois par seconde avec le fps moyen. Renvoie `true` si l'échelle change.
    pub fn tick(&mut self, avg_fps: f32) -> bool {
        self.cooldown = self.cooldown.saturating_sub(1);
        self.since_raise = self.since_raise.saturating_add(1);
        let low = if self.scale > 1.0 - STEP / 2.0 {
            LOW_FPS
        } else {
            VERY_LOW_FPS
        };
        self.slow = if avg_fps < EMERGENCY_FPS {
            self.slow + DROP_AFTER
        } else if avg_fps < low {
            self.slow + 1
        } else {
            0
        };
        self.fast = if avg_fps > HIGH_FPS { self.fast + 1 } else { 0 };
        if self.slow >= DROP_AFTER && self.scale > MIN_SCALE {
            self.scale = (self.scale - STEP).max(MIN_SCALE);
            self.slow = 0;
            self.wait = if self.since_raise < REGRET {
                (self.wait * 2).min(RAISE_COOLDOWN_MAX)
            } else {
                RAISE_COOLDOWN
            };
            self.cooldown = self.wait;
            return true;
        }
        if self.fast >= RAISE_AFTER && self.cooldown == 0 && self.scale < 1.0 {
            self.scale = (self.scale + STEP).min(1.0);
            self.fast = 0;
            self.since_raise = 0;
            return true;
        }
        false
    }
}

/// Taille de l'image de rendu pour une fenêtre `window` (pixels) et une échelle.
fn target_size(window: UVec2, scale: f32) -> UVec2 {
    (window.as_vec2() * scale)
        .round()
        .as_uvec2()
        .max(UVec2::ONE)
}

#[derive(Resource)]
struct DynamicResolution {
    enabled: bool,
    /// `--dynres-scale=` : échelle imposée, sans réglage automatique (essais de rendu).
    frozen: bool,
    controller: Controller,
    fps: FpsWindow,
    image: Option<Handle<Image>>,
}

/// Caméra 2D qui affiche l'image étirée et porte l'interface.
#[derive(Component)]
struct BlitCamera;

#[derive(Component)]
struct BlitSprite;

pub struct DynResPlugin;

impl Plugin for DynResPlugin {
    fn build(&self, app: &mut App) {
        let args: Vec<String> = std::env::args().collect();
        let has = |flag: &str| args.iter().any(|a| a == flag);
        // Le banc mesure la pleine résolution, sauf demande explicite avec `--dynres`.
        let enabled = !has("--no-dynres") && (!has("--bench") || has("--dynres"));
        let forced = args
            .iter()
            .find_map(|a| a.strip_prefix("--dynres-scale="))
            .and_then(|v| v.parse::<f32>().ok())
            .map(|v| v.clamp(MIN_SCALE, 1.0));
        app.insert_resource(DynamicResolution {
            enabled: enabled || forced.is_some(),
            frozen: forced.is_some(),
            controller: Controller {
                scale: forced.unwrap_or(1.0),
                ..default()
            },
            fps: FpsWindow::default(),
            image: None,
        })
        .add_systems(Startup, spawn_blit_camera)
        .add_systems(PostUpdate, (apply_scale, clear_overlay));
        app.add_systems(Update, measure);
    }
}

fn spawn_blit_camera(mut commands: Commands) {
    commands.spawn((
        Name::new("Caméra d'affichage"),
        BlitCamera,
        Camera2d,
        Camera {
            order: 10,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        IsDefaultUiCamera,
        RenderLayers::layer(BLIT_LAYER),
    ));
}

/// Fond de la caméra d'affichage. En Haute et Ultra, elle a sa propre image (la caméra 3D est
/// HDR, pas elle) : sans effacement, les restes du menu et un fond noir masquent la ville. En
/// Basse et Moyenne, les deux caméras partagent la même image : l'effacer cacherait la ville.
fn clear_overlay(quality: Res<Quality>, mut camera: Single<&mut Camera, With<BlitCamera>>) {
    if quality.is_changed() {
        camera.clear_color = if hdr_on(*quality) {
            ClearColorConfig::Custom(Color::NONE)
        } else {
            ClearColorConfig::None
        };
    }
}

/// Un fps moyen par seconde, seulement en jeu (le chargement et les menus ne comptent pas).
fn measure(
    time: Res<Time<Real>>,
    state: Res<State<AppState>>,
    quality: Res<Quality>,
    mut dynres: ResMut<DynamicResolution>,
) {
    if !dynres.enabled || dynres.frozen || !hdr_on(*quality) || *state.get() != AppState::Playing {
        return;
    }
    if let Some((avg, _)) = dynres.fps.push(time.delta_secs()) {
        let before = dynres.controller.scale;
        if dynres.controller.tick(avg) {
            info!(
                "Résolution dynamique : {:.2} → {:.2} ({avg:.1} fps)",
                before, dynres.controller.scale
            );
        }
    }
}

/// Branche la caméra 3D sur la fenêtre (échelle 1) ou sur une image plus petite, et recale le
/// sprite d'affichage. Revient à 1,0 quand la qualité ou le mode ne s'y prête plus.
fn apply_scale(
    mut commands: Commands,
    mut dynres: ResMut<DynamicResolution>,
    quality: Res<Quality>,
    mut images: ResMut<Assets<Image>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    camera: Option<Single<(Entity, &RenderTarget), crate::core::MainCamera>>,
    sprite: Option<Single<Entity, With<BlitSprite>>>,
) {
    let (Some(window), Some(camera)) = (window, camera) else {
        return;
    };
    if (!dynres.enabled || !hdr_on(*quality)) && dynres.controller.scale < 1.0 {
        dynres.controller = Controller::default();
    }
    let scale = dynres.controller.scale;
    let (camera_entity, current_target) = camera.into_inner();
    if scale >= 1.0 {
        if current_target.as_image().is_some() {
            commands
                .entity(camera_entity)
                .insert(RenderTarget::default());
        }
        if let Some(sprite) = sprite {
            commands.entity(*sprite).despawn();
        }
        return;
    }

    let size = target_size(window.physical_size(), scale);
    // Une image neuve à chaque taille : redimensionner celle qui est affichée figeait le monde
    // (le sprite gardait l'ancienne texture, la caméra dessinait dans la nouvelle).
    let current = dynres
        .image
        .clone()
        .filter(|h| images.get(h).is_some_and(|image| image.size() == size));
    let handle = current.unwrap_or_else(|| {
        let image = Image::new_target_texture(size.x, size.y, TARGET_FORMAT, None);
        let handle = images.add(image);
        dynres.image = Some(handle.clone());
        handle
    });
    if current_target.as_image() != Some(&handle) {
        commands
            .entity(camera_entity)
            .insert(RenderTarget::Image(handle.clone().into()));
    }
    let logical = Vec2::new(window.width(), window.height());
    match sprite {
        Some(sprite) => {
            commands.entity(*sprite).insert(Sprite {
                custom_size: Some(logical),
                ..Sprite::from_image(handle)
            });
        }
        None => {
            commands.spawn((
                Name::new("Image du monde"),
                BlitSprite,
                Sprite {
                    custom_size: Some(logical),
                    ..Sprite::from_image(handle)
                },
                RenderLayers::layer(BLIT_LAYER),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(c: &mut Controller, fps: f32, seconds: u32) {
        for _ in 0..seconds {
            c.tick(fps);
        }
    }

    #[test]
    fn drops_a_quarter_after_two_slow_seconds() {
        let mut c = Controller::default();
        assert!(!c.tick(30.0), "une seule seconde lente ne suffit pas");
        assert!(c.tick(30.0));
        assert_eq!(c.scale, 0.75);
        run(&mut c, 32.0, 10);
        assert_eq!(
            c.scale, 0.75,
            "le palier flou attend un vrai ralentissement"
        );
        run(&mut c, 25.0, 2);
        assert_eq!(c.scale, 0.5);
        run(&mut c, 10.0, 10);
        assert_eq!(c.scale, MIN_SCALE, "jamais sous la borne");
    }

    #[test]
    fn a_collapse_drops_at_once() {
        let mut c = Controller::default();
        assert!(c.tick(12.0));
        assert_eq!(c.scale, 0.75);
    }

    #[test]
    fn a_raise_that_fails_is_not_tried_again_soon() {
        let mut c = Controller::default();
        run(&mut c, 30.0, 2);
        run(&mut c, 60.0, RAISE_COOLDOWN + RAISE_AFTER);
        assert_eq!(c.scale, 1.0);
        run(&mut c, 30.0, 2);
        assert_eq!(c.scale, 0.75);
        run(&mut c, 60.0, RAISE_COOLDOWN + RAISE_AFTER);
        assert_eq!(c.scale, 0.75, "il attend deux fois plus longtemps");
        run(&mut c, 60.0, RAISE_COOLDOWN);
        assert_eq!(c.scale, 1.0);
    }

    #[test]
    fn a_good_second_resets_the_slow_count() {
        let mut c = Controller::default();
        c.tick(30.0);
        c.tick(40.0);
        c.tick(30.0);
        assert_eq!(c.scale, 1.0);
    }

    #[test]
    fn raises_only_after_cooldown_and_fast_seconds() {
        let mut c = Controller::default();
        run(&mut c, 30.0, 2);
        assert_eq!(c.scale, 0.75);
        run(&mut c, 60.0, RAISE_COOLDOWN - 1);
        assert_eq!(c.scale, 0.75, "encore en attente");
        run(&mut c, 60.0, RAISE_AFTER);
        assert_eq!(c.scale, 1.0);
        run(&mut c, 60.0, 20);
        assert_eq!(c.scale, 1.0, "jamais au-dessus de 1");
    }

    #[test]
    fn between_the_thresholds_nothing_changes() {
        let mut c = Controller::default();
        run(&mut c, 30.0, 2);
        run(&mut c, 45.0, 100);
        assert_eq!(c.scale, 0.75);
    }

    #[test]
    fn target_size_follows_the_scale() {
        assert_eq!(
            target_size(UVec2::new(1920, 1080), 0.75),
            UVec2::new(1440, 810)
        );
        assert_eq!(
            target_size(UVec2::new(1920, 1080), 0.5),
            UVec2::new(960, 540)
        );
        assert_eq!(target_size(UVec2::ZERO, 0.5), UVec2::ONE);
    }
}
