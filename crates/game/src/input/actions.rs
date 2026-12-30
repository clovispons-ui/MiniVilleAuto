//! Table des actions : le seul endroit où l'on dit quelle touche, quel bouton de souris ou de
//! manette fait quoi. Une nouvelle action = une variante + une ligne de `TABLE`.

use bevy::prelude::*;

use super::LastDevice;

/// Ce que le joueur peut demander. Les modules lisent `ButtonInput<Action>`, jamais `KeyCode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    Sprint,
    Jump,
    Crouch,
    View,
    Interact,
    Confirm,
    Pause,
    Back,
    Map,
    Phone,
    Fire,
    Aim,
    /// Clic gauche : recapturer le curseur, choisir un point sur la carte.
    Pick,
    /// Clic droit : effacer la destination sur la carte.
    Clear,
    Melee,
    Kick,
    Medkit,
    Snack,
    /// Mettre ou retirer la cagoule.
    Mask,
    /// Saluer ou provoquer la personne en face.
    Greet,
    Taunt,
    Reload,
    WeaponWheel,
    Slot0,
    Slot1,
    Slot2,
    Slot3,
    Slot4,
    Slot5,
    Slot6,
    Slot7,
    Slot8,
    Handbrake,
    Horn,
    Rescue,
    Garage,
    Radio,
    /// Panneau d'appairage du téléphone (adresse et code).
    Pairing,
    DebugInspector,
    DebugGraph,
    DebugFps,
    DebugPolice,
}

/// Noms des actions dans les paquets du téléphone (liste blanche : tout autre nom est ignoré).
/// Même liste que `BUTTONS` dans `tools/phone_pad.py`. Les touches de dev et l'appairage n'y
/// sont pas : le téléphone n'en a pas besoin.
const PHONE_NAMES: &[(&str, Action)] = &[
    ("move_up", Action::MoveUp),
    ("move_down", Action::MoveDown),
    ("move_left", Action::MoveLeft),
    ("move_right", Action::MoveRight),
    ("sprint", Action::Sprint),
    ("jump", Action::Jump),
    ("crouch", Action::Crouch),
    ("view", Action::View),
    ("interact", Action::Interact),
    ("confirm", Action::Confirm),
    ("pause", Action::Pause),
    ("back", Action::Back),
    ("map", Action::Map),
    ("phone", Action::Phone),
    ("fire", Action::Fire),
    ("aim", Action::Aim),
    // Carte ouverte : poser la destination au point touché, ou l'effacer.
    ("pick", Action::Pick),
    ("clear", Action::Clear),
    ("melee", Action::Melee),
    ("kick", Action::Kick),
    ("medkit", Action::Medkit),
    ("snack", Action::Snack),
    ("mask", Action::Mask),
    ("greet", Action::Greet),
    ("taunt", Action::Taunt),
    ("reload", Action::Reload),
    ("weapon_wheel", Action::WeaponWheel),
    ("slot0", Action::Slot0),
    ("slot1", Action::Slot1),
    ("slot2", Action::Slot2),
    ("slot3", Action::Slot3),
    ("slot4", Action::Slot4),
    ("slot5", Action::Slot5),
    ("slot6", Action::Slot6),
    ("slot7", Action::Slot7),
    ("slot8", Action::Slot8),
    ("handbrake", Action::Handbrake),
    ("horn", Action::Horn),
    ("rescue", Action::Rescue),
    ("garage", Action::Garage),
    ("radio", Action::Radio),
];

impl Action {
    /// Nom d'une action dans un paquet du téléphone (liste blanche : tout autre nom est ignoré).
    pub fn from_name(name: &str) -> Option<Action> {
        PHONE_NAMES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, action)| *action)
    }

    /// Nom de l'action pour le téléphone, s'il peut l'envoyer (boutons proposés par le jeu).
    pub fn phone_name(self) -> Option<&'static str> {
        PHONE_NAMES
            .iter()
            .find(|(_, action)| *action == self)
            .map(|(name, _)| *name)
    }
}

/// Quand une liaison compte. Sert à repérer les conflits, et à ne lire les boutons de manette
/// que dans le bon mode (la gâchette droite accélère en voiture mais tire à pied).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// Toujours active.
    Any,
    /// À pied.
    Foot,
    /// Au volant.
    Vehicle,
    /// Menus, dialogues et confirmations.
    Menu,
}

/// Une ligne de la table.
pub struct Binding {
    pub action: Action,
    pub context: Context,
    #[allow(dead_code)] // lu par l'aide et le menu des commandes (P75, P77)
    pub label: &'static str,
    pub keys: &'static [KeyCode],
    pub mouse: &'static [MouseButton],
    pub pad: &'static [GamepadButton],
}

const fn b(
    action: Action,
    context: Context,
    label: &'static str,
    keys: &'static [KeyCode],
    mouse: &'static [MouseButton],
    pad: &'static [GamepadButton],
) -> Binding {
    Binding {
        action,
        context,
        label,
        keys,
        mouse,
        pad,
    }
}

use Action as A;
use Context::{Any, Foot, Menu, Vehicle};
use GamepadButton as G;
use KeyCode as K;

/// Toutes les liaisons. Les touches sont physiques (ZQSD et WASD occupent les mêmes places).
pub const TABLE: &[Binding] = &[
    b(
        A::MoveUp,
        Any,
        "Avancer",
        &[K::KeyW, K::ArrowUp],
        &[],
        &[G::DPadUp],
    ),
    b(
        A::MoveDown,
        Any,
        "Reculer",
        &[K::KeyS, K::ArrowDown],
        &[],
        &[G::DPadDown],
    ),
    b(
        A::MoveLeft,
        Any,
        "Gauche",
        &[K::KeyA, K::ArrowLeft],
        &[],
        &[G::DPadLeft],
    ),
    b(
        A::MoveRight,
        Any,
        "Droite",
        &[K::KeyD, K::ArrowRight],
        &[],
        &[G::DPadRight],
    ),
    b(
        A::Sprint,
        Foot,
        "Trot / sprint",
        &[K::ShiftLeft, K::ShiftRight],
        &[],
        &[G::LeftThumb],
    ),
    b(A::Jump, Foot, "Sauter", &[K::Space], &[], &[G::South]),
    b(A::Crouch, Foot, "S'accroupir", &[K::KeyC], &[], &[]),
    b(A::View, Any, "Changer de vue", &[K::KeyV], &[], &[]),
    b(
        A::Interact,
        Any,
        "Monter / descendre / agir",
        &[K::KeyE],
        &[],
        &[G::North],
    ),
    b(
        A::Confirm,
        Menu,
        "Valider",
        &[K::Enter, K::NumpadEnter, K::Space],
        &[],
        &[G::South],
    ),
    b(A::Pause, Any, "Pause", &[K::Escape], &[], &[G::Start]),
    b(A::Back, Menu, "Retour", &[K::Backspace], &[], &[G::East]),
    b(A::Map, Any, "Carte", &[K::KeyM], &[], &[G::Select]),
    b(A::Phone, Any, "Téléphone", &[K::KeyP], &[], &[]),
    b(
        A::Fire,
        Foot,
        "Tirer",
        &[],
        &[MouseButton::Left],
        &[G::RightTrigger2],
    ),
    b(
        A::Aim,
        Foot,
        "Viser",
        &[],
        &[MouseButton::Right],
        &[G::LeftTrigger2],
    ),
    b(A::Pick, Menu, "Choisir", &[], &[MouseButton::Left], &[]),
    b(A::Clear, Menu, "Effacer", &[], &[MouseButton::Right], &[]),
    b(A::Melee, Foot, "Frapper", &[K::KeyF], &[], &[G::West]),
    b(A::Kick, Foot, "Coup de pied", &[K::KeyX], &[], &[G::East]),
    b(
        A::Medkit,
        Foot,
        "Trousse de soins",
        &[K::KeyH],
        &[],
        &[G::LeftTrigger],
    ),
    b(
        A::Snack,
        Foot,
        "Manger",
        &[K::KeyJ],
        &[],
        &[G::RightTrigger],
    ),
    b(A::Mask, Any, "Cagoule", &[K::KeyB], &[], &[]),
    b(A::Greet, Foot, "Saluer", &[K::KeyT], &[], &[]),
    b(A::Taunt, Foot, "Provoquer", &[K::KeyY], &[], &[]),
    b(A::Reload, Foot, "Recharger", &[K::KeyR], &[], &[]),
    b(A::WeaponWheel, Foot, "Roue des armes", &[K::KeyQ], &[], &[]),
    b(A::Slot0, Foot, "Mains nues", &[K::Digit0], &[], &[]),
    b(A::Slot1, Foot, "Arme 1 / choix 1", &[K::Digit1], &[], &[]),
    b(A::Slot2, Foot, "Arme 2 / choix 2", &[K::Digit2], &[], &[]),
    b(A::Slot3, Foot, "Arme 3 / choix 3", &[K::Digit3], &[], &[]),
    b(A::Slot4, Foot, "Arme 4 / choix 4", &[K::Digit4], &[], &[]),
    b(A::Slot5, Foot, "Arme 5 / choix 5", &[K::Digit5], &[], &[]),
    b(A::Slot6, Foot, "Arme 6", &[K::Digit6], &[], &[]),
    b(A::Slot7, Foot, "Arme 7", &[K::Digit7], &[], &[]),
    b(A::Slot8, Foot, "Arme 8", &[K::Digit8], &[], &[]),
    b(
        A::Handbrake,
        Vehicle,
        "Frein à main",
        &[K::Space],
        &[],
        &[G::South],
    ),
    b(A::Horn, Vehicle, "Klaxon", &[K::KeyH], &[], &[G::LeftThumb]),
    b(
        A::Rescue,
        Any,
        "Se replacer sur la route",
        &[K::KeyU],
        &[],
        &[G::RightThumb],
    ),
    b(A::Garage, Any, "Garage, coffre", &[K::KeyG], &[], &[]),
    b(A::Radio, Vehicle, "Radio", &[K::KeyQ], &[], &[]),
    b(
        A::Pairing,
        Any,
        "Appairer le téléphone",
        &[K::KeyK],
        &[],
        &[],
    ),
    b(
        A::DebugInspector,
        Any,
        "Inspecteur (dev)",
        &[K::F1],
        &[],
        &[],
    ),
    b(
        A::DebugGraph,
        Any,
        "Graphe routier (dev)",
        &[K::F2],
        &[],
        &[],
    ),
    b(A::DebugFps, Any, "Fps", &[K::F3], &[], &[]),
    b(
        A::DebugPolice,
        Any,
        "Police de test (dev)",
        &[K::F4],
        &[],
        &[],
    ),
];

/// Touches lues par leur lettre (selon la disposition du clavier) en plus de leur position
/// physique : en AZERTY, la touche M n'est pas à la place du M QWERTY. Les lettres de ZQSD/WASD
/// restent physiques, sinon elles se marcheraient dessus entre les deux dispositions.
pub const LETTERS: [(Action, &str); 1] = [(Action::Map, "m")];

/// Affichage concis de la liaison d'une action pour le dernier appareil utilisé.
pub fn binding_hint(action: Action, device: LastDevice) -> Option<&'static str> {
    let binding = TABLE.iter().find(|row| row.action == action)?;
    match device {
        LastDevice::Keyboard => binding.keys.first().copied().map(key_hint),
        LastDevice::Gamepad => binding.pad.first().copied().map(pad_hint),
    }
}

fn key_hint(key: KeyCode) -> &'static str {
    match key {
        KeyCode::KeyB => "B",
        KeyCode::KeyE => "E",
        KeyCode::KeyM => "M",
        KeyCode::KeyP => "P",
        KeyCode::Escape => "Échap",
        KeyCode::Space => "Espace",
        _ => "…",
    }
}

fn pad_hint(button: GamepadButton) -> &'static str {
    match button {
        GamepadButton::North => "Y",
        GamepadButton::East => "B",
        GamepadButton::South => "A",
        GamepadButton::West => "X",
        GamepadButton::Select => "View",
        GamepadButton::Start => "Menu",
        GamepadButton::RightTrigger2 => "RT",
        GamepadButton::LeftThumb => "L3",
        _ => "Pad",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deux liaisons se gênent si elles partagent une touche (ou un bouton) dans des contextes
    /// qui se recouvrent : le même, ou `Any` face à n'importe lequel.
    fn overlaps(a: Context, b: Context) -> bool {
        a == b || a == Context::Any || b == Context::Any
    }

    #[test]
    fn no_shared_input_in_overlapping_contexts() {
        for (i, x) in TABLE.iter().enumerate() {
            for y in &TABLE[i + 1..] {
                if !overlaps(x.context, y.context) {
                    continue;
                }
                let clash = x.keys.iter().any(|k| y.keys.contains(k))
                    || x.mouse.iter().any(|m| y.mouse.contains(m))
                    || x.pad.iter().any(|p| y.pad.contains(p));
                assert!(!clash, "conflit entre {:?} et {:?}", x.action, y.action);
            }
        }
    }

    #[test]
    fn every_bound_gameplay_action_has_a_phone_name() {
        let named = |n: &str| Action::from_name(n);
        assert_eq!(named("fire"), Some(Action::Fire));
        assert_eq!(named("jump"), Some(Action::Jump));
        assert_eq!(named("slot5"), Some(Action::Slot5));
        assert_eq!(named("reload"), Some(Action::Reload));
        assert_eq!(named("weapon_wheel"), Some(Action::WeaponWheel));
        assert_eq!(named("slot8"), Some(Action::Slot8));
        assert_eq!(
            named("debug_fps"),
            None,
            "les touches de dev ne passent pas par le téléphone"
        );
        assert_eq!(named("Fire"), None);
        assert_eq!(named("pick"), Some(Action::Pick));
        assert_eq!(named("pairing"), None, "le téléphone est déjà appairé");
    }

    #[test]
    fn phone_names_go_both_ways_and_are_unique() {
        for (i, (name, action)) in PHONE_NAMES.iter().enumerate() {
            assert_eq!(Action::from_name(name), Some(*action));
            assert_eq!(action.phone_name(), Some(*name));
            assert!(
                PHONE_NAMES[i + 1..]
                    .iter()
                    .all(|(n, a)| n != name && a != action),
                "{name} deux fois"
            );
        }
        assert_eq!(Action::DebugFps.phone_name(), None);
    }

    #[test]
    fn one_row_per_action_and_every_row_bound() {
        for (i, x) in TABLE.iter().enumerate() {
            assert!(
                TABLE[i + 1..].iter().all(|y| y.action != x.action),
                "{:?} deux fois",
                x.action
            );
            assert!(
                !(x.keys.is_empty() && x.mouse.is_empty() && x.pad.is_empty()),
                "{:?} sans liaison",
                x.action
            );
        }
    }

    #[test]
    fn r_is_free_for_reload_and_rescue_moved() {
        assert!(
            TABLE
                .iter()
                .all(|x| !x.keys.contains(&KeyCode::KeyR) || x.action != Action::Rescue)
        );
        assert!(
            TABLE
                .iter()
                .any(|x| x.action == Action::Rescue && x.keys == [KeyCode::KeyU])
        );
    }

    #[test]
    fn help_hints_follow_the_last_input_device() {
        assert_eq!(
            binding_hint(Action::Interact, LastDevice::Keyboard),
            Some("E")
        );
        assert_eq!(
            binding_hint(Action::Interact, LastDevice::Gamepad),
            Some("Y")
        );
        assert_eq!(binding_hint(Action::Map, LastDevice::Gamepad), Some("View"));
    }
}
