use bevy::prelude::*;

use crate::combat::{guns::Equipped, rules::WEAPONS};
use crate::core::{Pause, PlayerMode};
use crate::session::estate::Gear;

#[derive(Component)]
pub(super) struct WeaponInfo;
#[derive(Component)]
pub(super) struct WeaponText;

pub(super) fn spawn(commands: &mut Commands) {
    commands.spawn((
        Name::new("Arme et munitions"),
        WeaponInfo,
        Visibility::Inherited,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Vh(1.8),
            top: Val::Vh(12.5),
            padding: UiRect {
                left: Val::Vh(1.0),
                right: Val::Vh(1.0),
                top: Val::Vh(0.6),
                bottom: Val::Vh(0.6),
            },
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.03, 0.05, 0.6)),
        children![(
            WeaponText,
            Text::new(""),
            TextFont {
                font_size: FontSize::Vh(2.0),
                ..default()
            },
            TextColor(Color::WHITE),
        )],
    ));
}

pub(super) fn update(
    mode: Res<State<PlayerMode>>,
    pause: Res<State<Pause>>,
    equipped: Res<Equipped>,
    gear: Res<Gear>,
    mut panel: Single<&mut Visibility, With<WeaponInfo>>,
    mut text: Single<&mut Text, With<WeaponText>>,
) {
    let visible = *mode.get() == PlayerMode::OnFoot && *pause.get() == Pause::Running;
    panel.set_if_neq(if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !visible {
        return;
    }
    let value = equipped
        .0
        .and_then(|index| WEAPONS.get(index).map(|weapon| (index, weapon)));
    let label = match value {
        Some((index, weapon)) if weapon.uses_ammo => {
            let reserve = gear.ammo[index].saturating_sub(gear.loaded[index]);
            format!("{}\n{} / {}", weapon.name, gear.loaded[index], reserve)
        }
        Some((_, weapon)) => weapon.name.to_owned(),
        None => "Mains nues".to_owned(),
    };
    if text.0 != label {
        text.0 = label;
    }
}
