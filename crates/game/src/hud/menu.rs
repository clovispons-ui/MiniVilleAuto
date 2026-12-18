//! Menus (P23) : menu principal, pause (Échap), options et crédits. Une seule mécanique de liste
//! pour tous les écrans : flèches (ou ZQSD) pour choisir, Entrée pour valider, gauche/droite pour
//! régler une option, Échap pour revenir ; la souris survole et clique les mêmes lignes.

use bevy::audio::AudioSinkPlayback;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};

use super::settings::{self, SENSITIVITY_MAX, SENSITIVITY_MIN, SENSITIVITY_STEP, VOLUME_STEP};
use super::street::fix_glyphs;
use crate::audio::AudioSettings;
use crate::core::{AppState, Pause, Player, Police, Vehicle};
use crate::map::Quality;
use crate::player::MouseSensitivity;

const TITLE_PX: f32 = 40.0;
const ITEM_PX: f32 = 26.0;
const SMALL_PX: f32 = 14.0;
const SELECTED_BG: Color = Color::srgb(1.0, 0.8, 0.15);
const OSM_LINE: &str = "Donnees cartographiques (c) contributeurs OpenStreetMap, licence ODbL : \
                        https://www.openstreetmap.org/copyright";
const IGN_LINE: &str = "Batiments et cours d'eau : BD TOPO(R) IGN, Licence Ouverte 2.0";
const AUTHORS_LINE: &str = "Auteurs : Clovis Pons (conception, tests) avec Claude (code)";
const HINT: &str = "Flèches : choisir · Entrée : valider · Gauche/Droite : régler · Échap : retour";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Main,
    Pause,
    Options,
    Credits,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    /// Reprend la sauvegarde (grisé sans sauvegarde).
    Continue,
    NewGame,
    Resume,
    Options,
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
        Screen::Pause => &[Action::Resume, Action::Options, Action::MainMenu],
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
        Action::Options => "Options".into(),
        Action::Credits => "Crédits".into(),
        Action::Quit => "Quitter".into(),
        Action::MainMenu => "Menu principal".into(),
        Action::Quality => format!("Qualité : < {} >", if s.low { "Low" } else { "Medium" }),
        Action::Volume => format!("Volume : < {:.0} % >", s.volume * 100.0),
        Action::Sensitivity => format!("Sensibilité souris : < {:.2} >", s.sensitivity),
        Action::Back => "Retour".into(),
    }
}

fn title(screen: Screen) -> &'static str {
    match screen {
        Screen::Main => "MINIVILLEAUTO",
        Screen::Pause => "PAUSE",
        Screen::Options => "OPTIONS",
        Screen::Credits => "CRÉDITS",
    }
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
struct MenuItem(usize);

/// Les ressources réglées dans l'écran d'options.
#[derive(SystemParam)]
struct Options<'w> {
    quality: ResMut<'w, Quality>,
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
                *self.quality = match *self.quality {
                    Quality::Low => Quality::Medium,
                    Quality::Medium => Quality::Low,
                }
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
    app.init_resource::<Menu>()
        .add_systems(OnEnter(AppState::MainMenu), (open_main, free_cursor))
        .add_systems(OnExit(AppState::MainMenu), close)
        .add_systems(OnEnter(Pause::Paused), (open_pause, free_cursor))
        .add_systems(OnExit(Pause::Paused), (close, resume))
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
                esc_to_pause.run_if(in_state(Pause::Running)),
                navigate,
                rebuild,
                refresh,
            )
                .chain(),
        );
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
    sinks: Query<&AudioSink>,
    spatial: Query<&SpatialAudioSink>,
) {
    menu.open(Screen::Pause);
    time.pause();
    sinks.iter().for_each(AudioSink::pause);
    spatial.iter().for_each(SpatialAudioSink::pause);
}

fn resume(
    mut time: ResMut<Time<Virtual>>,
    sinks: Query<&AudioSink>,
    spatial: Query<&SpatialAudioSink>,
) {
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

fn esc_to_pause(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<Pause>>) {
    if keys.just_pressed(KeyCode::Escape) {
        next.set(Pause::Paused);
    }
}

/// Clavier et clic : change de ligne, valide, règle ou revient en arrière.
fn navigate(
    keys: Res<ButtonInput<KeyCode>>,
    mut menu: ResMut<Menu>,
    mut opts: Options,
    mut app_next: ResMut<NextState<AppState>>,
    mut pause_next: ResMut<NextState<Pause>>,
    mut exit: MessageWriter<AppExit>,
    mut start: ResMut<crate::session::StartMode>,
) {
    let Some(&screen) = menu.stack.last() else {
        return;
    };
    let items = actions(screen);
    let pressed = |k: &[KeyCode]| keys.any_just_pressed(k.iter().copied());
    if pressed(&[KeyCode::ArrowUp, KeyCode::KeyW]) {
        menu.selected = wrap_index(menu.selected, items.len(), -1);
    }
    if pressed(&[KeyCode::ArrowDown, KeyCode::KeyS]) {
        menu.selected = wrap_index(menu.selected, items.len(), 1);
    }
    let clicked = menu.clicked.take();
    if let Some(i) = clicked {
        menu.selected = i;
    }
    menu.selected = menu.selected.min(items.len() - 1);
    let action = if pressed(&[KeyCode::Escape]) {
        Action::Back
    } else if clicked.is_some() || pressed(&[KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space])
    {
        items[menu.selected]
    } else {
        let dir = i32::from(pressed(&[KeyCode::ArrowRight, KeyCode::KeyD]))
            - i32::from(pressed(&[KeyCode::ArrowLeft, KeyCode::KeyA]));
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
        Action::Options | Action::Credits => {
            let next = if action == Action::Options {
                Screen::Options
            } else {
                Screen::Credits
            };
            menu.stack.push(next);
            menu.selected = 0;
        }
        Action::Quality | Action::Volume | Action::Sensitivity => opts.adjust(action, 1, true),
        Action::Back => {
            if menu.stack.len() > 1 {
                if screen == Screen::Options {
                    settings::save(&opts.current());
                }
                menu.stack.pop();
                let back_to = if screen == Screen::Options {
                    Action::Options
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
    roots: Query<Entity, With<MenuRoot>>,
    mut built: Local<Option<Screen>>,
) {
    let top = menu.stack.last().copied();
    if top == *built {
        return;
    }
    *built = top;
    roots.iter().for_each(|e| commands.entity(e).despawn());
    let Some(screen) = top else {
        return;
    };
    let font = |px: f32| TextFont {
        font_size: FontSize::Px(px),
        ..default()
    };
    let mut root = commands.spawn((
        Name::new("Menu"),
        MenuRoot,
        GlobalZIndex(10),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: Val::Px(10.0),
            ..default()
        },
        BackgroundColor(Color::BLACK.with_alpha(0.85)),
    ));
    root.with_children(|r| {
        r.spawn((
            Text::new(fix_glyphs(title(screen))),
            font(TITLE_PX),
            TextColor(SELECTED_BG),
        ));
        if screen == Screen::Credits {
            let assets = credit_lines(include_str!("../../../../assets/CREDITS.md"));
            let lines = [OSM_LINE, IGN_LINE, "Assets (CC0) :"]
                .into_iter()
                .map(String::from)
                .chain(assets)
                .chain([AUTHORS_LINE.to_string()]);
            for line in lines {
                r.spawn((Text::new(line), font(SMALL_PX), TextColor(Color::WHITE)));
            }
        }
        for i in 0..actions(screen).len() {
            r.spawn((
                MenuItem(i),
                Text::default(),
                font(ITEM_PX),
                TextColor(Color::WHITE),
                Node {
                    padding: UiRect::axes(Val::Px(16.0), Val::Px(4.0)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
            ))
            .observe(move |_: On<PointerOver>, mut menu: ResMut<Menu>| {
                if menu.selected != i {
                    menu.selected = i;
                }
            })
            .observe(move |click: On<PointerClick>, mut menu: ResMut<Menu>| {
                if click.button == PointerButton::Primary {
                    menu.clicked = Some(i);
                }
            });
        }
        r.spawn((Text::new(HINT), font(SMALL_PX), TextColor(Color::WHITE)));
    });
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

#[cfg(test)]
mod tests {
    use super::*;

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
            Screen::Options,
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

    /// App minimale (sans fenêtre ni rendu) avec le menu branché, ouverte sur le menu principal.
    fn menu_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Quality>()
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
    fn press(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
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
        press(&mut app, KeyCode::Enter); // Jouer
        assert_eq!(
            *app.world().resource::<State<AppState>>(),
            AppState::Playing
        );
        assert_eq!(top(&app), None);
        press(&mut app, KeyCode::Escape);
        assert_eq!(*app.world().resource::<State<Pause>>(), Pause::Paused);
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(top(&app), Some(Screen::Pause));
        press(&mut app, KeyCode::Escape); // Échap reprend
        assert_eq!(*app.world().resource::<State<Pause>>(), Pause::Running);
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        press(&mut app, KeyCode::Escape);
        press(&mut app, KeyCode::ArrowUp); // boucle sur « Menu principal »
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            *app.world().resource::<State<AppState>>(),
            AppState::MainMenu
        );
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        no_save(&mut app);
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Enter);
        assert_eq!(top(&app), Some(Screen::Credits));
        press(&mut app, KeyCode::Escape);
        assert_eq!(top(&app), Some(Screen::Main));
        assert_eq!(app.world().resource::<Menu>().selected, 3); // retour sur « Crédits »
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Enter);
        assert!(app.should_exit().is_some());
    }

    #[test]
    fn options_are_adjusted_with_arrows() {
        let mut app = menu_app();
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Enter);
        assert_eq!(top(&app), Some(Screen::Options));
        press(&mut app, KeyCode::ArrowRight);
        assert_eq!(*app.world().resource::<Quality>(), Quality::Low);
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::ArrowLeft);
        let master = app.world().resource::<AudioSettings>().master;
        assert!((master - 0.7).abs() < 1e-5, "{master}");
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.world().resource::<MouseSensitivity>().0, 1.25);
    }

    #[test]
    fn credits_list_every_asset_with_supported_glyphs() {
        let md = include_str!("../../../../assets/CREDITS.md");
        let lines = credit_lines(md);
        let rows = md.lines().filter(|l| l.contains("| CC0")).count();
        assert_eq!(lines.len(), rows);
        // La police Kenney n'a ni « ★ » ni « œ » (ce dernier est réécrit par `fix_glyphs`).
        assert!(
            lines.iter().all(|l| !l.contains(['★', 'œ', 'Œ'])),
            "{lines:?}"
        );
        assert!(lines[0].starts_with("Car Kit 3.1"), "{}", lines[0]);
    }
}
