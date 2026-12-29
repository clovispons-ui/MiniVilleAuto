//! Barre de vie du joueur (P41), en bas à gauche : verte, puis orange, puis rouge.

use bevy::prelude::*;

use crate::core::{Health, Player};

const WIDTH_VH: f32 = 27.0;
const HEIGHT_VH: f32 = 1.3;
const BOTTOM_VH: f32 = 2.1;

#[derive(Component)]
pub(super) struct HealthBar;
#[derive(Component)]
pub(super) struct HealthFill;
#[derive(Component)]
pub(super) struct HealthText;

pub(super) fn spawn_health(commands: &mut Commands, margin_vh: f32) {
    commands
        .spawn((
            Name::new("Barre de vie"),
            super::HudRoot::Panel,
            HealthBar,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Vh(margin_vh),
                bottom: Val::Vh(BOTTOM_VH),
                width: Val::Vh(WIDTH_VH),
                height: Val::Vh(HEIGHT_VH),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            Visibility::Hidden,
        ))
        .with_children(|bar| {
            bar.spawn((
                HealthFill,
                Node {
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.2, 0.8, 0.3)),
            ));
            bar.spawn((
                HealthText,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Vh(1.2),
                    ..default()
                },
                TextColor(Color::WHITE),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Vh(0.7),
                    top: Val::Vh(-0.1),
                    ..default()
                },
            ));
        });
}

/// Couleur de la barre selon la vie restante (de 0 à 1).
pub fn bar_color(fraction: f32) -> Color {
    if fraction > 0.5 {
        Color::srgb(0.2, 0.8, 0.3)
    } else if fraction > 0.25 {
        Color::srgb(0.95, 0.6, 0.1)
    } else {
        Color::srgb(0.9, 0.15, 0.15)
    }
}

pub(super) fn update_health(
    player: Query<&Health, With<Player>>,
    // `Visibility` est réglée par `show_hud`, pour tout le HUD.
    mut bar: Single<&mut Node, (With<HealthBar>, Without<HealthFill>)>,
    mut fill: Single<(&mut Node, &mut BackgroundColor), With<HealthFill>>,
    mut text: Single<&mut Text, With<HealthText>>,
) {
    let Ok(health) = player.single() else {
        super::set_shown(&mut bar, false);
        return;
    };
    super::set_shown(&mut bar, true);
    let f = health.fraction();
    fill.0.width = percent(f * 100.0);
    fill.1.set_if_neq(BackgroundColor(bar_color(f)));
    let s = format!("PV {:.0}", health.hp.ceil());
    if text.0 != s {
        text.0 = s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_goes_from_green_to_red() {
        assert_eq!(bar_color(1.0), Color::srgb(0.2, 0.8, 0.3));
        assert_eq!(bar_color(0.4), Color::srgb(0.95, 0.6, 0.1));
        assert_eq!(bar_color(0.1), Color::srgb(0.9, 0.15, 0.15));
    }

    #[test]
    fn fraction_is_clamped() {
        assert_eq!(Health::full(100.0).fraction(), 1.0);
        assert_eq!(
            Health {
                hp: -5.0,
                max: 100.0
            }
            .fraction(),
            0.0
        );
        assert_eq!(
            Health {
                hp: 25.0,
                max: 100.0
            }
            .fraction(),
            0.25
        );
    }
}
