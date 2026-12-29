//! Menus (P23) : menu principal, pause (Échap), options et crédits. Une seule mécanique de liste
//! pour tous les écrans : flèches (ou ZQSD) pour choisir, Entrée pour valider, gauche/droite pour
//! régler une option, Échap pour revenir ; la souris survole et clique les mêmes lignes.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bevy::audio::AudioSinkPlayback;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::ui::RelativeCursorPosition;
use bevy::window::{CursorGrabMode, CursorOptions};

use super::minimap::MapOpen;
use super::settings::{self, SENSITIVITY_MAX, SENSITIVITY_MIN, SENSITIVITY_STEP, VOLUME_STEP};
use super::street::fix_glyphs;
use super::{FpsStats, LoadingProgress};
use crate::audio::AudioSettings;
use crate::audio::voices::PausedByVoiceBudget;
use crate::core::{AppState, Pause, Player, Police, Vehicle};
use crate::input::actions::{Binding, Context, TABLE};
use crate::input::{Action as Key, LastDevice};
use crate::map::Quality;
use crate::player::MouseSensitivity;
use crate::world::ScreenBlur;

/// Compilation des shaders au chargement (s) : attente minimale, calme exigé sans shader en
/// attente, et attente maximale.
const WARMUP_MIN: f32 = 1.5;
const WARMUP_QUIET: f32 = 0.5;
const WARMUP_MAX: f32 = 30.0;

const TITLE_VH: f32 = 3.8;
const ITEM_VH: f32 = 2.5;
const SMALL_VH: f32 = 1.4;
const SELECTED_BG: Color = Color::srgb(1.0, 0.8, 0.15);
const OSM_LINE: &str = "Données cartographiques © contributeurs OpenStreetMap, licence ODbL : \
                        https://www.openstreetmap.org/copyright";
const IGN_LINE: &str = "Bâtiments et cours d'eau : BD TOPO® IGN, Licence Ouverte 2.0";
const AUTHORS_LINE: &str = "Auteurs : Clovis Pons (conception, tests) avec Claude (code)";
const HINT: &str = "Flèches : choisir · Entrée : valider · Gauche/Droite : régler · Échap : retour";
const HINT_PAD: &str = "Croix : choisir et régler · A : valider · B : retour";
/// Au-dessus de tout ce que le jeu affiche (fondus de la mort et des intérieurs compris, qui
/// arrêteraient la souris), sous l'écran de chargement.
const MENU_Z: i32 = 50;
/// Longues listes (commandes, crédits) : hauteur avant de passer à la colonne suivante, largeur
/// d'une colonne et taille du texte.
const LIST_VH: f32 = 62.0;
const LIST_COLUMN_VW: f32 = 46.0;
const LIST_FONT_VH: f32 = 1.35;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Main,
    Pause,
    Map,
    Options,
    Controls,
    Credits,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    /// Reprend la sauvegarde (grisé sans sauvegarde).
    Continue,
    NewGame,
    Resume,
    Map,
    Options,
    Controls,
    Credits,
    Quit,
    MainMenu,
    Quality,
    Volume,
    Sensitivity,
    Back,
}

/// Lignes de chaque écran, dans l'ordre.
pub fn actions(screen: Screen) -> &'static [Action] {
    match screen {
        Screen::Main => &[
            Action::Continue,
            Action::NewGame,
            Action::Options,
            Action::Credits,
            Action::Quit,
        ],
        Screen::Pause => &[
            Action::Resume,
            Action::Map,
            Action::Options,
            Action::Controls,
            Action::MainMenu,
        ],
        Screen::Map | Screen::Controls => &[Action::Back],
        Screen::Options => &[
            Action::Quality,
            Action::Volume,
            Action::Sensitivity,
            Action::Back,
        ],
        Screen::Credits => &[Action::Back],
    }
}

/// Écrans ouverts (le dernier est affiché ; vide = pas de menu) et ligne choisie.
#[derive(Resource, Default)]
pub struct Menu {
    stack: Vec<Screen>,
    selected: usize,
    /// Ligne cliquée à la souris, traitée par `navigate`.
    clicked: Option<usize>,
    /// Une sauvegarde existe (relevé à l'ouverture du menu principal).
    has_save: bool,
    pause_blur: Option<f32>,
}

impl Menu {
    pub fn is_open(&self) -> bool {
        !self.stack.is_empty()
    }

    fn open(&mut self, screen: Screen) {
        self.stack = vec![screen];
        self.selected = 0;
    }
}

/// Ligne suivante (`delta` = 1) ou précédente (-1), en bouclant.
pub fn wrap_index(i: usize, len: usize, delta: i32) -> usize {
    (i as i32 + delta).rem_euclid(len.max(1) as i32) as usize
}

fn label(a: Action, s: &settings::Settings, has_save: bool) -> String {
    match a {
        Action::Continue if has_save => "Continuer".into(),
        Action::Continue => "Continuer (aucune sauvegarde)".into(),
        Action::NewGame => "Nouvelle partie".into(),
        Action::Resume => "Reprendre".into(),
        Action::Map => "Carte".into(),
        Action::Options => "Réglages".into(),
        Action::Controls => "Commandes".into(),
        Action::Credits => "Crédits".into(),
        Action::Quit => "Quitter".into(),
        Action::MainMenu => "Menu principal".into(),
        Action::Quality => format!("Qualité : < {} >", s.quality.label()),
        Action::Volume => format!("Volume : < {:.0} % >", s.volume * 100.0),
        Action::Sensitivity => format!("Sensibilité souris : < {:.2} >", s.sensitivity),
        Action::Back => "Retour".into(),
    }
}

fn title(screen: Screen) -> &'static str {
    match screen {
        Screen::Main => "MINIVILLEAUTO",
        Screen::Pause => "PAUSE",
        Screen::Map => "CARTE",
        Screen::Options => "RÉGLAGES",
        Screen::Controls => "COMMANDES",
        Screen::Credits => "CRÉDITS",
    }
}

fn key_label(key: KeyCode) -> String {
    match key {
        KeyCode::Escape => "Échap".into(),
        KeyCode::Space => "Espace".into(),
        KeyCode::Enter => "Entrée".into(),
        KeyCode::NumpadEnter => "Entrée pavé".into(),
        KeyCode::Backspace => "Retour arrière".into(),
        // La police n'a pas de flèches.
        KeyCode::ArrowUp => "Haut".into(),
        KeyCode::ArrowDown => "Bas".into(),
        KeyCode::ArrowLeft => "Gauche".into(),
        KeyCode::ArrowRight => "Droite".into(),
        // Touches lues par leur place : la lettre dépend du clavier (AZERTY / QWERTY).
        KeyCode::KeyW => "Z/W".into(),
        KeyCode::KeyA => "Q/A".into(),
        KeyCode::KeyQ => "A/Q".into(),
        KeyCode::ShiftLeft | KeyCode::ShiftRight => "Maj".into(),
        _ => {
            let debug = format!("{key:?}");
            debug
                .strip_prefix("Key")
                .or_else(|| debug.strip_prefix("Digit"))
                .unwrap_or(&debug)
                .to_owned()
        }
    }
}

fn pad_label(button: GamepadButton) -> String {
    match button {
        GamepadButton::South => "A".into(),
        GamepadButton::East => "B".into(),
        GamepadButton::West => "X".into(),
        GamepadButton::North => "Y".into(),
        GamepadButton::Start => "Menu".into(),
        GamepadButton::Select => "View".into(),
        GamepadButton::LeftThumb => "L3".into(),
        GamepadButton::RightThumb => "R3".into(),
        GamepadButton::RightTrigger2 => "RT".into(),
        GamepadButton::LeftTrigger2 => "LT".into(),
        GamepadButton::RightTrigger => "RB".into(),
        GamepadButton::LeftTrigger => "LB".into(),
        GamepadButton::DPadUp => "Croix haut".into(),
        GamepadButton::DPadDown => "Croix bas".into(),
        GamepadButton::DPadLeft => "Croix gauche".into(),
        GamepadButton::DPadRight => "Croix droite".into(),
        _ => format!("{button:?}"),
    }
}

fn binding_line(binding: &Binding, device: LastDevice) -> String {
    let mut buttons: Vec<String> = match device {
        LastDevice::Keyboard => binding
            .keys
            .iter()
            .copied()
            .map(key_label)
            .chain(binding.mouse.iter().map(|button| match button {
                MouseButton::Left => "Souris gauche".into(),
                MouseButton::Right => "Souris droite".into(),
                MouseButton::Middle => "Souris milieu".into(),
                other => format!("Souris {other:?}"),
            }))
            .collect(),
        LastDevice::Gamepad => binding.pad.iter().copied().map(pad_label).collect(),
    };
    buttons.dedup(); // « Maj » : la gauche et la droite
    let binding_text = if buttons.is_empty() {
        "Non attribué".to_owned()
    } else {
        buttons.join(" / ")
    };
    let context = match binding_context_label(binding.context) {
        Some(context) => format!(" · {context}"),
        None => String::new(),
    };
    format!("{} · {}{}", binding.label, binding_text, context)
}

fn binding_context_label(context: Context) -> Option<&'static str> {
    match context {
        Context::Any => None,
        Context::Foot => Some("à pied"),
        Context::Vehicle => Some("en voiture"),
        Context::Menu => Some("menus"),
    }
}

fn controls_lines(device: LastDevice) -> Vec<String> {
    TABLE
        .iter()
        .filter(|binding| !binding.label.ends_with("(dev)"))
        .map(|binding| binding_line(binding, device))
        .collect()
}

/// Lignes « asset - auteur - licence - URL » tirées du tableau de `assets/CREDITS.md`.
pub fn credit_lines(md: &str) -> Vec<String> {
    md.lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Asset ") && !l.starts_with("|-"))
        .filter_map(|l| {
            let cells: Vec<&str> = l.split('|').map(str::trim).collect();
            // cells[0] est vide (avant le premier |) ; colonnes : asset, auteur, URL, licence.
            let [_, asset, author, url, licence, ..] = cells.as_slice() else {
                return None;
            };
            Some(fix_glyphs(&format!(
                "{asset} - {author} - {licence} - {url}"
            )))
        })
        .collect()
}

#[derive(Component)]
struct MenuRoot;

#[derive(Component)]
pub(super) struct MenuItem(usize);

#[derive(Component)]
struct ControlsLine;

#[derive(Component)]
struct PauseStats;

#[derive(Component)]
struct LoadingRoot;

#[derive(Component)]
struct LoadingLabel;

#[derive(Component)]
struct LoadingFill;

/// Les ressources réglées dans l'écran d'options.
#[derive(SystemParam)]
struct Options<'w> {
    quality: ResMut<'w, Quality>,
    saved: ResMut<'w, settings::SavedQuality>,
    audio: ResMut<'w, AudioSettings>,
    sensitivity: ResMut<'w, MouseSensitivity>,
}

impl Options<'_> {
    fn current(&self) -> settings::Settings {
        settings::current(*self.quality, &self.audio, *self.sensitivity)
    }

    /// Règle une option : `dir` = ±1 (gauche/droite) ; `wrap` pour Entrée et clic (on boucle).
    fn adjust(&mut self, a: Action, dir: i32, wrap: bool) {
        match a {
            Action::Quality => {
                *self.quality = self.quality.step(dir, crate::map::city_has_cinema());
                self.saved.0 = *self.quality;
            }
            Action::Volume => {
                self.audio.master =
                    settings::step(self.audio.master, dir, VOLUME_STEP, 0.0, 1.0, wrap)
            }
            Action::Sensitivity => {
                self.sensitivity.0 = settings::step(
                    self.sensitivity.0,
                    dir,
                    SENSITIVITY_STEP,
                    SENSITIVITY_MIN,
                    SENSITIVITY_MAX,
                    wrap,
                )
            }
            _ => {}
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    let pending = PendingShaders::default();
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .insert_resource(pending.clone())
            .add_systems(Render, count_pending.in_set(RenderSystems::Cleanup));
    }
    app.insert_resource(pending);
    app.init_resource::<Menu>()
        .add_systems(OnEnter(AppState::MainMenu), (open_main, free_cursor))
        .add_systems(OnExit(AppState::MainMenu), close)
        .add_systems(OnEnter(Pause::Paused), (open_pause, free_cursor))
        .add_systems(OnExit(Pause::Paused), (close, resume))
        .add_systems(OnExit(AppState::Loading), remove_loading)
        .add_systems(
            OnTransition {
                exited: Pause::Paused,
                entered: Pause::Running,
            },
            capture_cursor,
        )
        .add_systems(
            Update,
            (
                esc_to_pause
                    .after(crate::hud::minimap::toggle_map)
                    .run_if(in_state(Pause::Running)),
                navigate,
                rebuild,
                refresh,
                refresh_pause_stats,
                refresh_loading.run_if(in_state(AppState::Loading)),
            )
                .chain(),
        )
        .add_systems(Update, finish_loading.run_if(in_state(AppState::Loading)));
}

/// Menu principal : on vide le monde de la session précédente (le joueur et les voitures sont
/// recréés par `OnEnter(Playing)`).
fn open_main(mut commands: Commands, mut menu: ResMut<Menu>) {
    commands.despawn_all::<Or<(With<Player>, With<Vehicle>, With<Police>)>>();
    menu.has_save =
        crate::session::save::path().is_some_and(|p| crate::session::save::read(&p).is_some());
    menu.open(Screen::Main);
    // On propose de continuer s'il y a de quoi ; sinon, la nouvelle partie.
    menu.selected = usize::from(!menu.has_save);
}

/// Pause : temps virtuel figé (physique, chrono, animations) et sons suspendus.
fn open_pause(
    mut menu: ResMut<Menu>,
    mut time: ResMut<Time<Virtual>>,
    mut blur: Option<ResMut<ScreenBlur>>,
    mut map_open: Option<ResMut<MapOpen>>,
    sinks: Query<&AudioSink>,
    spatial: Query<&SpatialAudioSink>,
) {
    menu.open(Screen::Pause);
    if let Some(blur) = &mut blur {
        menu.pause_blur = Some(blur.0);
        blur.0 = 8.0;
    }
    if let Some(map_open) = &mut map_open {
        map_open.0 = false;
    }
    time.pause();
    sinks.iter().for_each(AudioSink::pause);
    spatial.iter().for_each(SpatialAudioSink::pause);
}

fn resume(
    mut menu: ResMut<Menu>,
    mut time: ResMut<Time<Virtual>>,
    mut blur: Option<ResMut<ScreenBlur>>,
    // Les voix coupées parce qu'il y en a trop (`audio::voices`) le restent.
    sinks: Query<&AudioSink, Without<PausedByVoiceBudget>>,
    spatial: Query<&SpatialAudioSink, Without<PausedByVoiceBudget>>,
) {
    if let (Some(blur), Some(previous)) = (&mut blur, menu.pause_blur.take()) {
        blur.0 = previous;
    }
    time.unpause();
    sinks.iter().for_each(AudioSink::play);
    spatial.iter().for_each(SpatialAudioSink::play);
}

fn close(mut menu: ResMut<Menu>) {
    menu.stack.clear();
}

fn free_cursor(mut cursor: Single<&mut CursorOptions>) {
    cursor.visible = true;
    cursor.grab_mode = CursorGrabMode::None;
}

fn capture_cursor(mut cursor: Single<&mut CursorOptions>) {
    cursor.visible = false;
    cursor.grab_mode = CursorGrabMode::Locked;
}

fn esc_to_pause(keys: Res<ButtonInput<Key>>, mut next: ResMut<NextState<Pause>>) {
    if keys.just_pressed(Key::Pause) {
        next.set(Pause::Paused);
    }
}

/// Clavier et clic : change de ligne, valide, règle ou revient en arrière.
fn navigate(
    keys: Res<ButtonInput<Key>>,
    mut menu: ResMut<Menu>,
    mut opts: Options,
    mut app_next: ResMut<NextState<AppState>>,
    mut pause_next: ResMut<NextState<Pause>>,
    mut exit: MessageWriter<AppExit>,
    mut start: ResMut<crate::session::StartMode>,
    mut map_open: Option<ResMut<MapOpen>>,
) {
    let Some(&screen) = menu.stack.last() else {
        return;
    };
    let items = actions(screen);
    let pressed = |k: &[Key]| keys.any_just_pressed(k.iter().copied());
    if pressed(&[Key::MoveUp]) {
        menu.selected = wrap_index(menu.selected, items.len(), -1);
    }
    if pressed(&[Key::MoveDown]) {
        menu.selected = wrap_index(menu.selected, items.len(), 1);
    }
    let clicked = menu.clicked.take();
    if let Some(i) = clicked {
        menu.selected = i;
    }
    menu.selected = menu.selected.min(items.len() - 1);
    let leave_map = screen == Screen::Map && pressed(&[Key::Map]);
    let action = if leave_map || pressed(&[Key::Pause, Key::Back]) {
        Action::Back
    } else if clicked.is_some() || pressed(&[Key::Confirm]) {
        items[menu.selected]
    } else {
        let dir = i32::from(pressed(&[Key::MoveRight])) - i32::from(pressed(&[Key::MoveLeft]));
        if dir != 0 {
            opts.adjust(items[menu.selected], dir, false);
        }
        return;
    };
    match action {
        Action::Continue => {
            let data = crate::session::save::path().and_then(|p| crate::session::save::read(&p));
            if let Some(data) = data {
                *start = crate::session::StartMode::Continue(data);
                app_next.set(AppState::Playing);
            }
        }
        Action::NewGame => {
            *start = crate::session::StartMode::New;
            app_next.set(AppState::Playing);
        }
        Action::Resume => pause_next.set(Pause::Running),
        Action::MainMenu => app_next.set(AppState::MainMenu),
        Action::Quit => {
            exit.write(AppExit::Success);
        }
        Action::Map | Action::Options | Action::Controls | Action::Credits => {
            let next = if action == Action::Map {
                Screen::Map
            } else if action == Action::Options {
                Screen::Options
            } else if action == Action::Controls {
                Screen::Controls
            } else {
                Screen::Credits
            };
            if next == Screen::Map
                && let Some(map_open) = &mut map_open
            {
                map_open.0 = true;
            }
            menu.stack.push(next);
            menu.selected = 0;
        }
        Action::Quality | Action::Volume | Action::Sensitivity => opts.adjust(action, 1, true),
        Action::Back => {
            if menu.stack.len() > 1 {
                if screen == Screen::Map
                    && let Some(map_open) = &mut map_open
                {
                    map_open.0 = false;
                }
                if screen == Screen::Options {
                    settings::save(&settings::Settings {
                        quality: opts.saved.0,
                        ..opts.current()
                    });
                }
                menu.stack.pop();
                let back_to = if screen == Screen::Options {
                    Action::Options
                } else if screen == Screen::Controls {
                    Action::Controls
                } else if screen == Screen::Map {
                    Action::Map
                } else {
                    Action::Credits
                };
                let parent = menu.stack.last().copied().unwrap_or(Screen::Main);
                menu.selected = actions(parent)
                    .iter()
                    .position(|a| *a == back_to)
                    .unwrap_or(0);
            } else if screen == Screen::Pause {
                pause_next.set(Pause::Running);
            }
        }
    }
}

/// Reconstruit l'écran quand il change (pas à chaque changement de ligne : la souris immobile
/// au-dessus d'une ligne neuve la sélectionnerait et contredirait le clavier).
fn rebuild(
    mut commands: Commands,
    menu: Res<Menu>,
    device: Option<Res<LastDevice>>,
    fps: Option<Res<FpsStats>>,
    roots: Query<Entity, With<MenuRoot>>,
    mut built: Local<Option<(Screen, LastDevice)>>,
) {
    let top = menu.stack.last().copied();
    let Some(screen) = top else {
        *built = None;
        roots.iter().for_each(|e| commands.entity(e).despawn());
        return;
    };
    let device = device.map_or(LastDevice::Keyboard, |device| *device);
    if *built == Some((screen, device)) {
        return;
    }
    *built = Some((screen, device));
    roots.iter().for_each(|e| commands.entity(e).despawn());
    let font = |vh: f32| TextFont {
        font_size: FontSize::Vh(vh),
        ..default()
    };
    let mut root = commands.spawn((
        Name::new("Menu"),
        MenuRoot,
        GlobalZIndex(MENU_Z),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            // Sur la carte, titre et « Retour » restent au bord : la carte se clique au milieu.
            justify_content: if screen == Screen::Map {
                JustifyContent::SpaceBetween
            } else {
                JustifyContent::Center
            },
            align_items: AlignItems::Center,
            row_gap: Val::Vh(0.9),
            ..default()
        },
        BackgroundColor(match screen {
            Screen::Pause => Color::BLACK.with_alpha(0.42),
            Screen::Map => Color::NONE,
            _ => Color::BLACK.with_alpha(0.85),
        }),
    ));
    root.with_children(|r| {
        r.spawn((
            Text::new(fix_glyphs(title(screen))),
            font(TITLE_VH),
            TextColor(SELECTED_BG),
        ));
        if screen == Screen::Main {
            r.spawn((
                Text::new("PRÉSENTÉ PAR CLOVIS PONS"),
                font(SMALL_VH),
                TextColor(Color::WHITE),
            ));
        }
        if screen == Screen::Pause {
            let stats = fps.and_then(|fps| fps.latest).map_or_else(
                || "FPS moyen : -- · 1 % bas : --".to_owned(),
                |(average, low)| format!("FPS moyen : {average:.0} · 1 % bas : {low:.0}"),
            );
            r.spawn((
                PauseStats,
                Text::new(stats),
                font(SMALL_VH),
                TextColor(Color::WHITE),
            ));
        }
        if screen == Screen::Controls {
            r.spawn(columns()).with_children(|list| {
                for line in controls_lines(device) {
                    list.spawn((ControlsLine, list_line(line)));
                }
            });
        }
        if screen == Screen::Credits {
            for line in [OSM_LINE, IGN_LINE, AUTHORS_LINE, "Assets :"] {
                r.spawn((Text::new(line), font(SMALL_VH), TextColor(Color::WHITE)));
            }
            r.spawn(columns()).with_children(|list| {
                for line in credit_lines(include_str!("../../../../assets/CREDITS.md")) {
                    list.spawn(list_line(line));
                }
            });
        }
        for i in 0..actions(screen).len() {
            r.spawn((
                MenuItem(i),
                RelativeCursorPosition::default(),
                Text::default(),
                font(ITEM_VH),
                TextColor(Color::WHITE),
                Node {
                    padding: UiRect::axes(Val::Vh(1.5), Val::Vh(0.4)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
            ))
            .observe(
                move |_: On<PointerOver>,
                      device: Option<Res<LastDevice>>,
                      mut menu: ResMut<Menu>| {
                    // L'écran refait pour la manette passe des lignes neuves sous une souris
                    // immobile : elle n'a rien choisi.
                    let pad = device.is_some_and(|d| *d == LastDevice::Gamepad);
                    if !pad && menu.selected != i {
                        menu.selected = i;
                    }
                },
            )
            .observe(move |click: On<PointerClick>, mut menu: ResMut<Menu>| {
                if click.button == PointerButton::Primary {
                    menu.clicked = Some(i);
                }
            });
        }
        let hint = match device {
            LastDevice::Keyboard => HINT,
            LastDevice::Gamepad => HINT_PAD,
        };
        r.spawn((Text::new(hint), font(SMALL_VH), TextColor(Color::WHITE)));
    });
}

/// Longue liste sur plusieurs colonnes : tout tient dans la fenêtre, titre et « Retour » compris.
fn columns() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        flex_wrap: FlexWrap::Wrap,
        height: Val::Vh(LIST_VH),
        column_gap: Val::Vw(2.0),
        row_gap: Val::Vh(0.45),
        ..default()
    }
}

fn list_line(line: String) -> impl Bundle {
    (
        Text::new(line),
        TextFont {
            font_size: FontSize::Vh(LIST_FONT_VH),
            ..default()
        },
        TextColor(Color::WHITE),
        Node {
            width: Val::Vw(LIST_COLUMN_VW),
            ..default()
        },
    )
}

/// Textes (valeurs des options) et surlignage de la ligne choisie.
fn refresh(
    menu: Res<Menu>,
    quality: Res<Quality>,
    audio: Res<AudioSettings>,
    sensitivity: Res<MouseSensitivity>,
    mut items: Query<(&MenuItem, &mut Text, &mut TextColor, &mut BackgroundColor)>,
) {
    let Some(&screen) = menu.stack.last() else {
        return;
    };
    let s = settings::current(*quality, &audio, *sensitivity);
    for (item, mut text, mut color, mut bg) in &mut items {
        let Some(&action) = actions(screen).get(item.0) else {
            continue;
        };
        let wanted = fix_glyphs(&label(action, &s, menu.has_save));
        if text.0 != wanted {
            text.0 = wanted;
        }
        let selected = item.0 == menu.selected;
        let (fg, back) = if selected {
            (Color::BLACK, SELECTED_BG)
        } else {
            (Color::WHITE, Color::NONE)
        };
        color.set_if_neq(TextColor(fg));
        bg.set_if_neq(BackgroundColor(back));
    }
}

fn refresh_pause_stats(fps: Option<Res<FpsStats>>, mut texts: Query<&mut Text, With<PauseStats>>) {
    let value = fps.and_then(|fps| fps.latest).map_or_else(
        || "FPS moyen : -- · 1 % bas : --".to_owned(),
        |(average, low)| format!("FPS moyen : {average:.0} · 1 % bas : {low:.0}"),
    );
    for mut text in &mut texts {
        text.0.clone_from(&value);
    }
}

pub(super) fn spawn_loading(mut commands: Commands) {
    commands
        .spawn((
            Name::new("Loading screen"),
            LoadingRoot,
            GlobalZIndex(100),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Vh(1.0),
                ..default()
            },
            BackgroundColor(Color::BLACK),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("MINIVILLEAUTO"),
                TextFont {
                    font_size: FontSize::Vh(TITLE_VH),
                    ..default()
                },
                TextColor(SELECTED_BG),
            ));
            root.spawn((
                LoadingLabel,
                Text::new("Préparation"),
                TextFont {
                    font_size: FontSize::Vh(SMALL_VH),
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
            root.spawn((
                Node {
                    width: Val::Vh(42.0),
                    height: Val::Vh(1.0),
                    ..default()
                },
                BackgroundColor(Color::WHITE.with_alpha(0.22)),
                children![(
                    LoadingFill,
                    Node {
                        width: Val::Percent(8.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(SELECTED_BG),
                )],
            ));
        });
}

fn refresh_loading(
    progress: Res<LoadingProgress>,
    mut label: Single<&mut Text, With<LoadingLabel>>,
    mut fill: Single<&mut Node, With<LoadingFill>>,
) {
    label.0 = format!(
        "{} · {:.0} %",
        progress.label(),
        progress.fraction() * 100.0
    );
    fill.width = Val::Percent(progress.fraction() * 100.0);
}

/// Shaders en cours de compilation, comptés par le monde de rendu à chaque image.
#[derive(Resource, Clone, Default)]
struct PendingShaders(Arc<AtomicUsize>);

fn count_pending(cache: Res<PipelineCache>, pending: Res<PendingShaders>) {
    pending
        .0
        .store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}

/// Fin du chargement : `elapsed` secondes depuis que la scène est prête, dont `quiet` sans aucun
/// shader en attente. Au-delà de `WARMUP_MAX`, le jeu s'ouvre quand même.
fn warmup_done(elapsed: f32, quiet: f32) -> bool {
    (elapsed >= WARMUP_MIN && quiet >= WARMUP_QUIET) || elapsed >= WARMUP_MAX
}

fn finish_loading(
    time: Res<Time<Real>>,
    pending: Res<PendingShaders>,
    mut quiet: Local<f32>,
    mut progress: ResMut<LoadingProgress>,
    mut next: ResMut<NextState<AppState>>,
) {
    if !progress.vehicles_ready {
        return;
    }
    progress.shader_warmup += time.delta_secs();
    *quiet = if pending.0.load(Ordering::Relaxed) == 0 {
        *quiet + time.delta_secs()
    } else {
        0.0
    };
    if warmup_done(progress.shader_warmup, *quiet) {
        next.set(AppState::MainMenu);
    }
}

fn remove_loading(mut commands: Commands, roots: Query<Entity, With<LoadingRoot>>) {
    roots
        .iter()
        .for_each(|root| commands.entity(root).despawn());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_waits_for_shaders_but_not_forever() {
        assert!(!warmup_done(0.5, 0.5), "trop tôt");
        assert!(!warmup_done(10.0, 0.0), "un shader compile encore");
        assert!(warmup_done(2.0, 1.0));
        assert!(warmup_done(WARMUP_MAX, 0.0), "jamais bloqué");
    }

    #[test]
    fn selection_wraps_both_ways() {
        assert_eq!(wrap_index(0, 4, -1), 3);
        assert_eq!(wrap_index(3, 4, 1), 0);
        assert_eq!(wrap_index(1, 4, 1), 2);
        assert_eq!(wrap_index(0, 1, 1), 0);
    }

    #[test]
    fn every_screen_has_a_way_out() {
        for s in [
            Screen::Main,
            Screen::Pause,
            Screen::Map,
            Screen::Options,
            Screen::Controls,
            Screen::Credits,
        ] {
            let a = actions(s);
            assert!(!a.is_empty());
            assert!(
                a.iter()
                    .any(|x| matches!(x, Action::Back | Action::Quit | Action::MainMenu)),
                "{s:?}"
            );
        }
    }

    #[test]
    fn commands_follow_the_last_used_device() {
        let keyboard = controls_lines(LastDevice::Keyboard);
        let gamepad = controls_lines(LastDevice::Gamepad);
        assert!(keyboard.iter().any(|line| line == "Avancer · Z/W / Haut"));
        assert!(gamepad.iter().any(|line| line == "Avancer · Croix haut"));
        assert!(gamepad.iter().any(|line| line.contains("· LB")));
        for line in keyboard.iter().chain(&gamepad) {
            for raw in ["Digit", "Trigger", "Maj / Maj", "↑", "↓", "←", "→"] {
                assert!(!line.contains(raw), "{line}");
            }
        }
    }

    /// App minimale (sans fenêtre ni rendu) avec le menu branché, ouverte sur le menu principal.
    fn menu_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .init_resource::<ButtonInput<Key>>()
            .init_resource::<Quality>()
            .init_resource::<settings::SavedQuality>()
            .init_resource::<AudioSettings>()
            .init_resource::<MouseSensitivity>()
            .init_resource::<crate::session::StartMode>()
            .init_state::<AppState>()
            .add_sub_state::<Pause>();
        plugin(&mut app);
        app.world_mut().spawn(CursorOptions::default());
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::MainMenu);
        app.update();
        no_save(&mut app);
        app
    }

    /// Le test ne doit pas dépendre d'une vraie sauvegarde dans `$HOME` : pas de sauvegarde,
    /// la ligne choisie est « Nouvelle partie ».
    fn no_save(app: &mut App) {
        let mut menu = app.world_mut().resource_mut::<Menu>();
        menu.has_save = false;
        menu.selected = 1;
    }

    /// Appuie sur une touche pendant une image, puis laisse passer une image (changement d'état).
    fn press(app: &mut App, key: Key) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<Key>>();
        keys.press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<Key>>();
        keys.release_all();
        keys.clear();
        app.update();
    }

    fn top(app: &App) -> Option<Screen> {
        app.world().resource::<Menu>().stack.last().copied()
    }

    #[test]
    fn keyboard_only_path_menu_game_pause_credits_quit() {
        let mut app = menu_app();
        assert_eq!(top(&app), Some(Screen::Main));
        press(&mut app, Key::Confirm); // Jouer
        assert_eq!(
            *app.world().resource::<State<AppState>>(),
            AppState::Playing
        );
        assert_eq!(top(&app), None);
        press(&mut app, Key::Pause);
        assert_eq!(*app.world().resource::<State<Pause>>(), Pause::Paused);
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(top(&app), Some(Screen::Pause));
        press(&mut app, Key::Pause); // Échap reprend
        assert_eq!(*app.world().resource::<State<Pause>>(), Pause::Running);
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        press(&mut app, Key::Pause);
        press(&mut app, Key::MoveUp); // boucle sur « Menu principal »
        press(&mut app, Key::Confirm);
        assert_eq!(
            *app.world().resource::<State<AppState>>(),
            AppState::MainMenu
        );
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        no_save(&mut app);
        press(&mut app, Key::MoveDown);
        press(&mut app, Key::MoveDown);
        press(&mut app, Key::Confirm);
        assert_eq!(top(&app), Some(Screen::Credits));
        press(&mut app, Key::Pause);
        assert_eq!(top(&app), Some(Screen::Main));
        assert_eq!(app.world().resource::<Menu>().selected, 3); // retour sur « Crédits »
        press(&mut app, Key::MoveDown);
        press(&mut app, Key::Confirm);
        assert!(app.should_exit().is_some());
    }

    #[test]
    fn options_are_adjusted_with_arrows() {
        let mut app = menu_app();
        press(&mut app, Key::MoveDown);
        press(&mut app, Key::Confirm);
        assert_eq!(top(&app), Some(Screen::Options));
        press(&mut app, Key::MoveRight);
        assert_eq!(*app.world().resource::<Quality>(), Quality::Ultra);
        press(&mut app, Key::MoveDown);
        press(&mut app, Key::MoveLeft);
        let master = app.world().resource::<AudioSettings>().master;
        assert!((master - 0.7).abs() < 1e-5, "{master}");
        press(&mut app, Key::MoveDown);
        press(&mut app, Key::Confirm);
        assert_eq!(app.world().resource::<MouseSensitivity>().0, 1.25);
    }

    #[test]
    fn credits_list_every_asset_with_supported_glyphs() {
        let md = include_str!("../../../../assets/CREDITS.md");
        let lines = credit_lines(md);
        let rows = md
            .lines()
            .filter(|l| {
                ["| CC0", "| MIT |", "| CC BY"]
                    .iter()
                    .any(|k| l.contains(k))
            })
            .count();
        assert_eq!(lines.len(), rows);
        // La police Kenney n'a ni « ★ » ni « œ » (ce dernier est réécrit par `fix_glyphs`).
        assert!(
            lines.iter().all(|l| !l.contains(['★', 'œ', 'Œ'])),
            "{lines:?}"
        );
        assert!(lines[0].starts_with("Blocky Characters"), "{}", lines[0]);
    }
}
