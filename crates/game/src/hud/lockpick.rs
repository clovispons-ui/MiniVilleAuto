//! La serrure à crocheter, au-dessus des aides de commande : une barre, l'encoche à viser, le
//! curseur qui va et vient, et une pastille par goupille.

use bevy::prelude::*;

use crate::input::{Action, LastDevice, actions::binding_hint};
use crate::player::breakin::{BreakIn, Method, PickGame};
use crate::session::estate::Gear;

const WIDTH_VH: f32 = 34.0;
const HEIGHT_VH: f32 = 2.2;
const BOTTOM_VH: f32 = 20.0;
const NEEDLE_VH: f32 = 0.5;
const PIN_VH: f32 = 1.4;
/// Goupilles au plus.
const PINS: usize = 4;
const BAR: Color = Color::srgba(0.03, 0.035, 0.045, 0.82);
const NOTCH: Color = Color::srgb(0.35, 0.92, 0.5);
const NEEDLE: Color = Color::WHITE;
const PIN_OFF: Color = Color::srgba(0.75, 0.78, 0.82, 0.35);

#[derive(Component)]
pub(super) struct LockRoot;
#[derive(Component)]
pub(super) struct LockNotch;
#[derive(Component)]
pub(super) struct LockNeedle;
#[derive(Component)]
pub(super) struct LockPin(usize);
#[derive(Component)]
pub(super) struct LockText;

pub(super) fn spawn(commands: &mut Commands) {
    commands
        .spawn((
            Name::new("Serrure"),
            LockRoot,
            super::HudRoot::Panel,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                bottom: Val::Vh(BOTTOM_VH),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Vh(1.0),
                display: Display::None,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn(Node {
                column_gap: Val::Vh(0.8),
                ..default()
            })
            .with_children(|row| {
                for i in 0..PINS {
                    row.spawn((
                        LockPin(i),
                        Node {
                            width: Val::Vh(PIN_VH),
                            height: Val::Vh(PIN_VH),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                        BackgroundColor(PIN_OFF),
                    ));
                }
            });
            root.spawn((
                Node {
                    width: Val::Vh(WIDTH_VH),
                    height: Val::Vh(HEIGHT_VH),
                    ..default()
                },
                BackgroundColor(BAR),
            ))
            .with_children(|bar| {
                bar.spawn((
                    LockNotch,
                    Node {
                        position_type: PositionType::Absolute,
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(NOTCH),
                ));
                bar.spawn((
                    LockNeedle,
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Vh(NEEDLE_VH),
                        height: Val::Percent(100.0),
                        margin: UiRect::left(Val::Vh(-NEEDLE_VH / 2.0)),
                        ..default()
                    },
                    BackgroundColor(NEEDLE),
                ));
            });
            root.spawn((
                LockText,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Vh(1.7),
                    ..default()
                },
                TextColor(Color::WHITE),
                super::SHADOW,
            ));
        });
}

/// Consigne sous la barre.
fn advice(key: &str, picks: u32) -> String {
    format!("{key} : dans l'encoche  ·  Coup : casser la vitre  ·  Crochets : {picks}")
}

/// Couleur de la i-ème goupille ; `None` : cette serrure n'en a pas autant.
fn pin_color(game: &PickGame, i: usize) -> Option<Color> {
    (i < usize::from(game.pins)).then_some(if i < usize::from(game.solved) {
        NOTCH
    } else {
        PIN_OFF
    })
}

pub(super) fn update(
    run: Res<BreakIn>,
    gear: Option<Res<Gear>>,
    last: Res<LastDevice>,
    mut nodes: ParamSet<(
        Single<&mut Node, With<LockRoot>>,
        Single<&mut Node, With<LockNotch>>,
        Single<&mut Node, With<LockNeedle>>,
        Query<(&LockPin, &mut Node, &mut BackgroundColor)>,
    )>,
    mut text: Single<&mut Text, With<LockText>>,
) {
    let game = match run.method {
        Some(Method::Pick(game)) => Some(game),
        _ => None,
    };
    super::set_shown(&mut nodes.p0(), game.is_some());
    let Some(game) = game else { return };
    let (at, half) = game.notch;
    {
        let mut notch = nodes.p1();
        notch.left = Val::Percent((at - half) * 100.0);
        notch.width = Val::Percent(half * 200.0);
    }
    nodes.p2().left = Val::Percent(game.needle * 100.0);
    for (pin, mut node, mut color) in &mut nodes.p3() {
        let look = pin_color(&game, pin.0);
        super::set_shown(&mut node, look.is_some());
        color.set_if_neq(BackgroundColor(look.unwrap_or(Color::NONE)));
    }
    let key = binding_hint(Action::Interact, *last).unwrap_or("Agir");
    let label = advice(key, gear.map_or(0, |g| g.picks));
    if text.0 != label {
        text.0 = label;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solved_pins_light_up_and_missing_ones_are_hidden() {
        let mut game = PickGame::new(3, &mut crate::core::XorShift64::new(4));
        game.solved = 1;
        assert_eq!(pin_color(&game, 0), Some(NOTCH));
        assert_eq!(pin_color(&game, 1), Some(PIN_OFF));
        assert_eq!(pin_color(&game, 3), None);
    }
}
