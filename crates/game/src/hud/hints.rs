use bevy::prelude::*;

use crate::input::{Action, LastDevice, actions::binding_hint};

#[derive(Component)]
pub(super) struct HelpHints;

pub(super) fn spawn(commands: &mut Commands) {
    commands.spawn((
        Name::new("Aides de commande"),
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

pub(super) fn update(last: Res<LastDevice>, mut text: Single<&mut Text, With<HelpHints>>) {
    if !last.is_changed() {
        return;
    }
    let hint = |action, label| binding_hint(action, *last).map(|key| format!("{key} {label}"));
    let mut parts = [
        hint(Action::Interact, "AGIR"),
        hint(Action::Map, "CARTE"),
        hint(Action::Fire, "TIRER"),
    ]
    .into_iter()
    .flatten();
    let value = parts
        .next()
        .map(|first| parts.fold(first, |text, next| format!("{text}  ·  {next}")));
    text.0 = value.unwrap_or_default();
}
