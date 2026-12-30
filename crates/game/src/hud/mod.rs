//! HUD : étoiles de recherche, chrono, butin, garage, nom de rue, écran de fin, fondu et bandeaux (arrêté,
//! semé, livraison), overlay fps (F3), attribution permanente, et bascule de l'inspecteur (F1,
//! feature `dev`), menus et options (P23).

mod banner;
mod bench;
pub(crate) mod feed;
mod fishing;
mod fps;
mod health;
mod hints;
mod lockpick;
mod menu;
pub(crate) mod minimap;
mod pairing;
pub(crate) mod phone;
mod range;
mod scenario;
mod session;
mod settings;
mod sought;
mod speech;
mod stars;
mod street;
mod trunk;
mod vignette;
mod weapon;

pub use bench::BenchPlugin;
pub(crate) use fps::FpsWindow;
pub(crate) use scenario::staged;
pub(crate) use scenario::{ScenarioPlugin, requested};

use bevy::prelude::*;

use crate::input::Action;

/// Attribution obligatoire (ODbL, Licence Ouverte 2.0), affichée en permanence en jeu (cachée
/// dans les menus, dont l'écran de crédits la détaille). Elle vient du profil de ville.
fn attribution() -> &'static str {
    &crate::city::profile().attribution
}
const FPS_FONT_VH: f32 = 1.3;
const MARGIN_VH: f32 = 1.2;

/// Racine de l'overlay fps (cachée par F3).
#[derive(Component)]
struct FpsRoot;

#[derive(Component)]
struct FpsText;

#[derive(Component)]
struct Attribution;

/// Racine d'un élément du HUD de la partie : caché au menu principal, et pendant une scène filmée
/// (sauf le voile noir et les bandeaux).
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum HudRoot {
    Panel,
    Overlay,
}

/// Montre ou retire un panneau qui a ses propres raisons d'être caché : `Visibility` est à
/// `show_hud`.
fn set_shown(node: &mut Mut<Node>, shown: bool) {
    let display = if shown { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

fn show_hud(
    playing: Res<State<crate::core::AppState>>,
    scene: Res<crate::player::Cutscene>,
    mut roots: Query<(&HudRoot, &mut Visibility)>,
) {
    let playing = *playing.get() == crate::core::AppState::Playing;
    for (root, mut vis) in &mut roots {
        let shown = playing && (*root == HudRoot::Overlay || !scene.freezes());
        vis.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Fenêtre de mesure des fps (moyenne et 1 % bas).
#[derive(Resource, Default)]
pub(super) struct FpsStats {
    window: FpsWindow,
    latest: Option<(f32, f32)>,
}

#[derive(Resource, Default)]
pub(crate) struct LoadingProgress {
    pub(crate) map_ready: bool,
    pub(crate) scene_ready: bool,
    pub(crate) vehicles_ready: bool,
    pub(crate) shader_warmup: f32,
}

impl LoadingProgress {
    pub(crate) fn label(&self) -> &'static str {
        if !self.map_ready {
            "Lecture de la carte"
        } else if !self.scene_ready {
            "Construction du monde"
        } else if !self.vehicles_ready {
            "Génération des voitures"
        } else {
            "Compilation des shaders"
        }
    }

    pub(crate) fn fraction(&self) -> f32 {
        if !self.map_ready {
            0.08
        } else if !self.scene_ready {
            0.36
        } else if !self.vehicles_ready {
            0.62
        } else {
            0.62 + 0.38 * (self.shader_warmup / 1.5).clamp(0.0, 1.0)
        }
    }
}

/// Inspecteur visible ou non (basculé par F1, utilisé seulement avec la feature `dev`).
#[cfg(feature = "dev")]
#[derive(Resource)]
pub struct ShowInspector(pub bool);

#[cfg(feature = "dev")]
impl Default for ShowInspector {
    fn default() -> Self {
        Self(true)
    }
}

/// Ombre des textes posés à même l'image : lisibles devant une façade claire.
const SHADOW: TextShadow = TextShadow {
    offset: Vec2::splat(1.5),
    color: Color::srgba(0.0, 0.0, 0.0, 0.75),
};

pub struct HudPlugin;

/// Police du jeu (Kenney, CC0), embarquée dans le binaire.
const UI_FONT: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/kenney_future_narrow.ttf"
));

/// Remplace la police par défaut de Bevy (ASCII seulement) : tout le HUD s'en sert, accents compris.
fn set_ui_font(mut fonts: ResMut<Assets<Font>>) {
    if fonts
        .insert(AssetId::default(), Font::from_bytes(UI_FONT.to_vec()))
        .is_err()
    {
        warn!("police du HUD non remplacée");
    }
}

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        settings::insert(app);
        app.init_resource::<LoadingProgress>();
        menu::plugin(app);
        minimap::plugin(app);
        phone::plugin(app);
        feed::plugin(app);
        app.init_resource::<FpsStats>()
            .init_resource::<session::MoneyDelta>()
            .add_systems(
                OnEnter(crate::core::AppState::Playing),
                session::forget_money,
            )
            .add_systems(Update, show_hud.before(crate::core::GameSet::Ui))
            .add_systems(
                Startup,
                (set_ui_font, spawn_hud, menu::spawn_loading).chain(),
            )
            .add_systems(Update, pairing::toggle_pairing)
            .add_systems(
                Update,
                (
                    update_fps,
                    toggle_fps,
                    stars::update_stars,
                    show_attribution,
                ),
            )
            .add_systems(
                Update,
                (
                    banner::update_banner,
                    session::update_session_hud,
                    session::update_money_delta,
                    stars::update_eta,
                    health::update_health,
                    weapon::update,
                    hints::update,
                    vignette::update,
                    street::update_street,
                    sought::update,
                    sought::update_calls,
                    (
                        lockpick::update,
                        fishing::update,
                        range::update,
                        trunk::update,
                    ),
                    speech::update,
                )
                    .in_set(crate::core::GameSet::Ui)
                    .run_if(in_state(crate::core::AppState::Playing)),
            );
        #[cfg(feature = "dev")]
        app.init_resource::<ShowInspector>()
            .add_systems(Update, toggle_inspector);
    }
}

/// Overlay fps en haut à gauche, étoiles en haut à droite, attribution en bas à gauche.
fn spawn_hud(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    vignette::spawn(&mut commands);
    stars::spawn_stars(&mut commands, &mut images, MARGIN_VH);
    sought::spawn(&mut commands, &mut images, MARGIN_VH);
    banner::spawn_banner(&mut commands);
    session::spawn_session_hud(&mut commands, MARGIN_VH);
    health::spawn_health(&mut commands, 1.8);
    street::spawn_street(&mut commands);
    hints::spawn(&mut commands);
    lockpick::spawn(&mut commands);
    fishing::spawn(&mut commands);
    range::spawn(&mut commands);
    trunk::spawn(&mut commands);
    speech::spawn(&mut commands);
    weapon::spawn(&mut commands);
    pairing::spawn_pairing(&mut commands);
    let font = TextFont {
        font_size: FontSize::Vh(FPS_FONT_VH),
        ..default()
    };
    commands.spawn((
        Name::new("Fps overlay"),
        FpsRoot,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Vh(MARGIN_VH),
            top: Val::Vh(MARGIN_VH),
            ..default()
        },
        children![(
            FpsText,
            Text::new("fps : --"),
            font.clone(),
            TextColor(Color::WHITE)
        )],
    ));
    commands.spawn((
        Name::new("Attribution"),
        Attribution,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Vh(MARGIN_VH),
            top: Val::Vh(MARGIN_VH * 3.0),
            ..default()
        },
        children![(
            Text::new(attribution()),
            TextFont {
                font_size: FontSize::Vh(1.0),
                ..default()
            },
            TextColor(Color::srgba(1.0, 1.0, 1.0, 0.6)),
        )],
    ));
}

/// Attribution visible hors des menus.
fn show_attribution(menu: Res<menu::Menu>, mut roots: Query<&mut Visibility, With<Attribution>>) {
    let wanted = if menu.is_open() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut vis in &mut roots {
        vis.set_if_neq(wanted);
    }
}

/// Met à jour le texte une fois par seconde (temps réel : le temps virtuel est figé en pause).
fn update_fps(
    time: Res<Time<Real>>,
    mut stats: ResMut<FpsStats>,
    mut texts: Query<&mut Text, With<FpsText>>,
) {
    if let Some((avg, low)) = stats.window.push(time.delta_secs()) {
        stats.latest = Some((avg, low));
        for mut text in &mut texts {
            text.0 = format!("fps : moy {avg:.0} · 1 % bas {low:.0}");
        }
    }
}

/// F3 : affiche ou cache l'overlay fps.
fn toggle_fps(keys: Res<ButtonInput<Action>>, mut roots: Query<&mut Visibility, With<FpsRoot>>) {
    if keys.just_pressed(Action::DebugFps) {
        for mut vis in &mut roots {
            *vis = match *vis {
                Visibility::Hidden => Visibility::Inherited,
                _ => Visibility::Hidden,
            };
        }
    }
}

/// F1 : affiche ou cache l'inspecteur (feature `dev`).
#[cfg(feature = "dev")]
fn toggle_inspector(keys: Res<ButtonInput<Action>>, mut show: ResMut<ShowInspector>) {
    if keys.just_pressed(Action::DebugInspector) {
        show.0 = !show.0;
    }
}
