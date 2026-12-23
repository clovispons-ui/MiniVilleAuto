//! Entrées unifiées (P51) : clavier, souris et manette physique passent par une table d'actions
//! (`actions::TABLE`). Les modules lisent `ButtonInput<Action>` (appuyé, vient d'être appuyé…)
//! et la ressource `Axes` (déplacement, regard, braquage, accélérateur, frein).
//!
//! Clavier au repos et manette absente : le jeu se comporte comme avant P51.

pub mod actions;
pub mod feedback;
pub mod offers;
pub mod remote;
pub mod rules;

use std::collections::{HashMap, HashSet};

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;

pub use actions::{Action, Context};
use actions::{Binding, LETTERS, TABLE};
use bevy::input::keyboard::{Key, KeyboardFocusLost, KeyboardInput};
pub use offers::Offers;
use rules::{key_axis, merge_move};

use crate::core::PlayerMode;

/// Axes analogiques de l'image courante.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct Axes {
    /// Déplacement à pied : x = droite, y = avant, longueur ≤ 1 (stick gauche, sinon touches).
    pub movement: Vec2,
    /// Regard à la souris, en pixels.
    pub look_mouse: Vec2,
    /// Regard au stick droit, converti en pixels de souris équivalents pour l'image.
    pub look_pad: Vec2,
    /// Molette de la souris : positif = vers le haut.
    pub scroll: f32,
    /// Braquage de -1 (gauche) à 1 (droite).
    pub steer: f32,
    /// Accélérateur de 0 à 1 (gâchette droite, ou touche avant).
    pub throttle: f32,
    /// Frein et marche arrière de 0 à 1 (gâchette gauche, ou touche arrière).
    pub brake: f32,
    /// Carte ouverte : point touché sur la carte du téléphone, de 0 à 1 depuis le coin en haut à
    /// gauche. `None` sans téléphone ou hors de la carte.
    pub point: Option<Vec2>,
}

/// Dernier appareil touché : choisit les icônes d'aide (P75).
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastDevice {
    #[default]
    Keyboard,
    Gamepad,
}

/// Touches physiques enfoncées qui portaient une lettre suivie (`LETTERS`). On retient la touche et
/// non la lettre : Maj+M puis relâcher Maj donne « M » à l'appui et « m » au relâchement, et la carte
/// resterait appuyée pour toujours.
#[derive(Resource, Default)]
struct LetterKeys(HashMap<KeyCode, Action>);

/// Tient `LetterKeys` à jour ; tout est relâché quand la fenêtre perd le clavier.
fn track_letters(
    mut events: MessageReader<KeyboardInput>,
    mut lost: MessageReader<KeyboardFocusLost>,
    mut down: ResMut<LetterKeys>,
) {
    for event in events.read() {
        if !event.state.is_pressed() {
            down.0.remove(&event.key_code);
        } else if let Key::Character(c) = &event.logical_key
            && let Some((action, _)) = LETTERS.iter().find(|(_, l)| c.eq_ignore_ascii_case(l))
        {
            down.0.insert(event.key_code, *action);
        }
    }
    if lost.read().count() > 0 {
        down.0.clear();
    }
}

/// Boutons de manette tenus au moment où l'on change de mode (à pied, au volant) : ils ne comptent
/// plus tant qu'ils ne sont pas relâchés, sinon l'accélérateur tenu en descendant ferait tirer.
#[derive(Default)]
struct Stale {
    mode: Option<PlayerMode>,
    buttons: HashSet<GamepadButton>,
}

impl Stale {
    fn update(&mut self, mode: PlayerMode, pads: &Query<&Gamepad>) {
        let down = |b: GamepadButton| pads.iter().any(|p| pad_down(p, b));
        if self.mode.is_some_and(|m| m != mode) {
            self.buttons = TABLE
                .iter()
                .flat_map(|row| row.pad.iter().copied())
                .filter(|&b| down(b))
                .collect();
        }
        self.mode = Some(mode);
        self.buttons.retain(|&b| down(b));
    }
}

/// Actions tenues à l'image précédente par un vrai appareil. Les appuis injectés à la main
/// (banc, tests) ne sont ainsi jamais relâchés par erreur.
#[derive(Resource, Default)]
struct Held(HashSet<Action>);

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ButtonInput<Action>>()
            .init_resource::<Axes>()
            .init_resource::<LastDevice>()
            .init_resource::<Held>()
            .init_resource::<LetterKeys>()
            .init_resource::<remote::Remote>()
            .init_resource::<feedback::Haptics>()
            .init_resource::<Offers>()
            .add_message::<feedback::Notice>()
            .add_systems(Startup, remote::open_socket)
            .add_systems(First, offers::clear)
            .add_systems(
                Update,
                (
                    feedback::vibration_events,
                    feedback::rumble_pads,
                    feedback::link_notices,
                ),
            )
            // Après `Update` : les boutons proposés pendant l'image sont tous connus.
            .add_systems(PostUpdate, feedback::send_state)
            .add_systems(
                PreUpdate,
                (remote::poll, track_letters, read_devices)
                    .chain()
                    .after(bevy::input::InputSystems),
            );
    }
}

/// Lecture d'une gâchette ou d'un bouton de manette : les gâchettes sont analogiques.
fn pad_down(pad: &Gamepad, button: GamepadButton) -> bool {
    match button {
        GamepadButton::LeftTrigger2 | GamepadButton::RightTrigger2 => {
            rules::trigger_value(pad.get(button).unwrap_or(0.0)) > rules::TRIGGER_PRESS
        }
        b => pad.pressed(b),
    }
}

fn binding_down(
    row: &Binding,
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
    pads: &Query<&Gamepad>,
    mode: PlayerMode,
    stale: &HashSet<GamepadButton>,
) -> bool {
    let pad_active = match row.context {
        Context::Foot => mode == PlayerMode::OnFoot,
        Context::Vehicle => mode == PlayerMode::Driving,
        Context::Any | Context::Menu => true,
    };
    keys.any_pressed(row.keys.iter().copied())
        || mouse.any_pressed(row.mouse.iter().copied())
        || (pad_active
            && pads.iter().any(|p| {
                row.pad
                    .iter()
                    .any(|&b| !stale.contains(&b) && pad_down(p, b))
            }))
}

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par appareil
fn read_devices(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    letters: Res<LetterKeys>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    wheel: Res<AccumulatedMouseScroll>,
    pads: Query<&Gamepad>,
    mode: Res<State<PlayerMode>>,
    mut actions: ResMut<ButtonInput<Action>>,
    mut held: ResMut<Held>,
    mut axes: ResMut<Axes>,
    mut last: ResMut<LastDevice>,
    mut remote: ResMut<remote::Remote>,
    mut stale: Local<Stale>,
) {
    let mode = *mode.get();
    actions.clear();
    stale.update(mode, &pads);

    // Stick gauche (le premier qui bouge) et gâchettes, zones mortes appliquées.
    let (mut stick, mut right_stick, mut rt, mut lt) = (Vec2::ZERO, Vec2::ZERO, 0.0_f32, 0.0_f32);
    for p in &pads {
        let l = rules::radial_deadzone(p.left_stick(), rules::STICK_DEADZONE);
        if l.length() > stick.length() {
            stick = l;
        }
        let r = p.right_stick();
        if r.length() > right_stick.length() {
            right_stick = r;
        }
        rt = rt.max(rules::trigger_value(
            p.get(GamepadButton::RightTrigger2).unwrap_or(0.0),
        ));
        lt = lt.max(rules::trigger_value(
            p.get(GamepadButton::LeftTrigger2).unwrap_or(0.0),
        ));
    }

    // Le téléphone se comporte comme une manette de plus (paquets UDP, voir `remote`).
    let (phone_look, phone_scroll) = remote.take_deltas();
    let phone_buttons = remote.take_buttons();
    let phone = &remote.state;
    if phone.movement.length() > stick.length() {
        stick = phone.movement;
    }
    rt = rt.max(phone.throttle);
    lt = lt.max(phone.brake);

    // Actions : les appareils d'abord, puis le stick gauche vu comme quatre flèches (menus).
    let mut now: HashSet<Action> = TABLE
        .iter()
        .filter(|row| binding_down(row, &keys, &mouse, &pads, mode, &stale.buttons))
        .map(|row| row.action)
        .collect();
    now.extend(phone_buttons);
    now.extend(letters.0.values().copied());
    let [up, down, left, right] = rules::stick_arrows(stick);
    for (on, action) in [
        (up, Action::MoveUp),
        (down, Action::MoveDown),
        (left, Action::MoveLeft),
        (right, Action::MoveRight),
    ] {
        if on {
            now.insert(action);
        }
    }
    for &a in now.difference(&held.0) {
        actions.press(a);
    }
    for &a in held.0.difference(&now) {
        actions.release(a);
    }

    // Axes : le stick l'emporte sur les touches ; les touches valent -1, 0 ou 1.
    let kb = |a: Action| {
        TABLE
            .iter()
            .filter(|r| r.action == a)
            .any(|r| keys.any_pressed(r.keys.iter().copied()))
    };
    let key_move = Vec2::new(
        key_axis(kb(Action::MoveRight), kb(Action::MoveLeft)),
        key_axis(kb(Action::MoveUp), kb(Action::MoveDown)),
    );
    axes.movement = merge_move(stick, key_move);
    axes.look_mouse = motion.delta;
    axes.scroll = wheel.delta.y + phone_scroll;
    axes.look_pad = rules::look_from_stick(right_stick, time.delta_secs()) + phone_look;
    axes.point = phone.point;
    axes.steer = if phone.steer != 0.0 {
        phone.steer
    } else if stick.x == 0.0 {
        key_move.x
    } else {
        rules::steering_curve(stick.x)
    };
    axes.throttle = if rt > 0.0 {
        rt
    } else {
        f32::from(u8::from(kb(Action::MoveUp)))
    };
    axes.brake = if lt > 0.0 {
        lt
    } else {
        f32::from(u8::from(kb(Action::MoveDown)))
    };

    // Dernier appareil utilisé.
    let pad_used = pads.iter().any(|p| p.get_pressed().next().is_some())
        || stick != Vec2::ZERO
        || right_stick.length() > rules::STICK_DEADZONE
        || rt > 0.0
        || lt > 0.0
        || *phone != remote::RemoteState::default();
    let kb_used = keys.get_just_pressed().next().is_some()
        || mouse.get_just_pressed().next().is_some()
        || motion.delta != Vec2::ZERO;
    if kb_used {
        *last = LastDevice::Keyboard;
    } else if pad_used {
        *last = LastDevice::Gamepad;
    }
    held.0 = now;
}

#[cfg(test)]
mod tests {
    use bevy::input::ButtonState;
    use bevy::state::app::StatesPlugin;

    use super::*;

    /// Un paquet du téléphone arrive dans `Axes` et `ButtonInput<Action>`, puis le silence relâche tout.
    #[test]
    fn phone_drives_axes_and_buttons() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<PlayerMode>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<LetterKeys>()
            .add_message::<KeyboardInput>()
            .add_message::<KeyboardFocusLost>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<ButtonInput<Action>>()
            .init_resource::<Axes>()
            .init_resource::<LastDevice>()
            .init_resource::<Held>()
            .init_resource::<remote::Remote>()
            .add_systems(PreUpdate, (track_letters, read_devices).chain());
        let (_, state) = remote::decode(
            br#"{"seq":1,"mx":0.25,"my":1,"steer":-0.5,"throttle":0.8,"lx":12,"scroll":1,"btn":["fire"],"pt":[0.25,0.75]}"#,
        )
        .expect("paquet valide");
        app.world_mut()
            .resource_mut::<remote::Remote>()
            .accept(1, state, 0.0);
        app.update();
        let axes = *app.world().resource::<Axes>();
        assert!(axes.movement.x > 0.2 && axes.movement.y > 0.9);
        assert_eq!(
            (axes.steer, axes.throttle, axes.look_pad.x),
            (-0.5, 0.8, 12.0)
        );
        assert_eq!(axes.scroll, 1.0);
        assert_eq!(axes.point, Some(Vec2::new(0.25, 0.75)), "point de la carte");
        assert!(
            app.world()
                .resource::<ButtonInput<Action>>()
                .just_pressed(Action::Fire)
        );
        assert_eq!(*app.world().resource::<LastDevice>(), LastDevice::Gamepad);

        app.update();
        let again = *app.world().resource::<Axes>();
        assert_eq!(
            (again.look_pad.x, again.scroll),
            (0.0, 0.0),
            "lus une seule fois"
        );
        app.world_mut().resource_mut::<remote::Remote>().expire(1.0);
        app.update();
        assert_eq!(app.world().resource::<Axes>().movement, Vec2::ZERO);
        assert_eq!(app.world().resource::<Axes>().point, None);
        assert!(
            app.world()
                .resource::<ButtonInput<Action>>()
                .just_released(Action::Fire)
        );

        // AZERTY : la lettre M (touche physique « ; » en QWERTY) ouvre aussi la carte.
        let mut key = |letter: &str, state: ButtonState| {
            let window = app.world_mut().spawn_empty().id();
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::Semicolon,
                logical_key: Key::Character(letter.into()),
                state,
                text: None,
                repeat: false,
                window,
            });
            app.update();
            app.world()
                .resource::<ButtonInput<Action>>()
                .pressed(Action::Map)
        };
        // Appuyée avec Maj, relâchée sans : elle est bien relâchée.
        assert!(key("M", ButtonState::Pressed));
        assert!(!key("m", ButtonState::Released));
    }
}
