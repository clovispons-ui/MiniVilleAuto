//! La pêche (`player::fishing`) : la consigne du moment, et la tension de la ligne pendant le
//! combat.

use bevy::prelude::*;

use crate::input::{Action, LastDevice, actions::binding_hint};
use crate::player::fishing::{Fishing, Stage};

const WIDTH_VH: f32 = 34.0;
const HEIGHT_VH: f32 = 1.8;
const BOTTOM_VH: f32 = 20.0;
const BAR: Color = Color::srgba(0.03, 0.035, 0.045, 0.82);
const SAFE: Color = Color::srgb(0.35, 0.92, 0.5);
const TIGHT: Color = Color::srgb(0.98, 0.76, 0.18);
const RED: Color = Color::srgb(0.95, 0.24, 0.16);

#[derive(Component)]
pub(super) struct FishRoot;
#[derive(Component)]
pub(super) struct FishBar;
#[derive(Component)]
pub(super) struct FishFill;
#[derive(Component)]
pub(super) struct FishText;

pub(super) fn spawn(commands: &mut Commands) {
    commands
        .spawn((
            Name::new("Pêche"),
            FishRoot,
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
            root.spawn((
                FishBar,
                Node {
                    width: Val::Vh(WIDTH_VH),
                    height: Val::Vh(HEIGHT_VH),
                    ..default()
                },
                BackgroundColor(BAR),
                children![(
                    FishFill,
                    Node {
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(SAFE),
                )],
            ));
            root.spawn((
                FishText,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Vh(1.8),
                    ..default()
                },
                TextColor(Color::WHITE),
                super::SHADOW,
            ));
        });
}

/// Couleur de la ligne selon sa tension.
fn strain(tension: f32) -> Color {
    match tension {
        t if t < 0.55 => SAFE,
        t if t < 0.8 => TIGHT,
        _ => RED,
    }
}

fn advice(stage: &Stage, key: &str) -> String {
    match stage {
        Stage::Cast => String::new(),
        Stage::Wait { .. } => {
            format!("Attends que le bouchon plonge  ·  {key} : remonter la ligne")
        }
        Stage::Bite { .. } => format!("ÇA MORD ! {key} : FERRER"),
        Stage::Fight(f) => format!(
            "Maintiens {key} : mouliner, relâche quand ça tire  ·  {:.0} m",
            f.line
        ),
        Stage::Show(c) => c.name().to_string(),
    }
}

pub(super) fn update(
    fishing: Res<Fishing>,
    last: Res<LastDevice>,
    mut nodes: ParamSet<(
        Single<&mut Node, With<FishRoot>>,
        Single<&mut Node, With<FishBar>>,
        Single<(&mut Node, &mut BackgroundColor), With<FishFill>>,
    )>,
    mut text: Single<&mut Text, With<FishText>>,
) {
    super::set_shown(&mut nodes.p0(), fishing.active());
    let Some(run) = fishing.session else { return };
    let tension = match run.stage {
        Stage::Fight(f) => Some(f.tension),
        _ => None,
    };
    super::set_shown(&mut nodes.p1(), tension.is_some());
    if let Some(t) = tension {
        let mut fill = nodes.p2();
        fill.0.width = Val::Percent(t.clamp(0.0, 1.0) * 100.0);
        fill.1.set_if_neq(BackgroundColor(strain(t)));
    }
    let key = binding_hint(Action::Interact, *last).unwrap_or("Agir");
    let label = advice(&run.stage, key);
    if text.0 != label {
        text.0 = label;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_warns_before_it_snaps() {
        assert_eq!(strain(0.2), SAFE);
        assert_eq!(strain(0.7), TIGHT);
        assert_eq!(strain(0.95), RED);
        assert!(advice(&Stage::Bite { left: 1.0 }, "E").contains("E : FERRER"));
    }
}
