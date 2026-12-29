use bevy::prelude::*;

use crate::core::PlayerMode;
use crate::input::{Action, LastDevice, actions::binding_hint};

#[derive(Component)]
pub(super) struct HelpHints;

pub(super) fn spawn(commands: &mut Commands) {
    commands.spawn((
        Name::new("Aides de commande"),
        super::HudRoot::Panel,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Vh(31.0),
            bottom: Val::Vh(1.6),
            ..default()
        },
        children![(
            HelpHints,
            Text::new(""),
            TextFont {
                font_size: FontSize::Vh(1.4),
                ..default()
            },
            TextColor(Color::srgba(1.0, 1.0, 1.0, 0.72)),
        )],
    ));
}

pub(super) fn update(
    last: Res<LastDevice>,
    mode: Res<State<PlayerMode>>,
    mut text: Single<&mut Text, With<HelpHints>>,
) {
    if !last.is_changed() && !mode.is_changed() {
        return;
    }
    // Au volant, RT est l'accélérateur ; à la souris, on tire par la fenêtre.
    let shoots = *mode.get() == PlayerMode::OnFoot || *last == LastDevice::Keyboard;
    let hint = |action, label| binding_hint(action, *last).map(|key| format!("{key} {label}"));
    let mut parts = [
        hint(Action::Interact, "AGIR"),
        hint(Action::Map, "CARTE"),
        shoots.then(|| hint(Action::Fire, "TIRER")).flatten(),
    ]
    .into_iter()
    .flatten();
    let value = parts
        .next()
        .map(|first| parts.fold(first, |text, next| format!("{text}  ·  {next}")));
    text.0 = value.unwrap_or_default();
}
