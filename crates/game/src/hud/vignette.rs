use bevy::prelude::*;

use crate::core::{Damage, Player};

const FADE_SECS: f32 = 0.8;
const RED: Color = Color::srgb(0.72, 0.02, 0.025);
const BANDS: [(f32, f32); 3] = [(2.0, 0.12), (4.5, 0.2), (7.5, 0.3)];

#[derive(Component)]
pub(super) struct DamageEdge(f32);

pub(super) fn spawn(commands: &mut Commands) {
    for (height, strength) in BANDS {
        for top in [true, false] {
            commands.spawn((
                Name::new("Vignette dégâts"),
                super::HudRoot::Panel,
                Pickable::IGNORE,
                DamageEdge(strength),
                GlobalZIndex(0),
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: Val::Vh(height),
                    top: if top { Val::Vh(0.0) } else { Val::Auto },
                    bottom: if top { Val::Auto } else { Val::Vh(0.0) },
                    ..default()
                },
                BackgroundColor(Color::NONE),
            ));
        }
        for left in [true, false] {
            commands.spawn((
                Name::new("Vignette dégâts"),
                super::HudRoot::Panel,
                Pickable::IGNORE,
                DamageEdge(strength),
                GlobalZIndex(0),
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Vw(height),
                    height: percent(100),
                    left: if left { Val::Vh(0.0) } else { Val::Auto },
                    right: if left { Val::Auto } else { Val::Vh(0.0) },
                    ..default()
                },
                BackgroundColor(Color::NONE),
            ));
        }
    }
}

pub(super) fn update(
    time: Res<Time>,
    player: Single<Entity, With<Player>>,
    mut damage: MessageReader<Damage>,
    mut pulse: Local<f32>,
    mut edges: Query<(&DamageEdge, &mut BackgroundColor)>,
) {
    let damaged = damage.read().any(|hit| hit.target == *player);
    if damaged {
        *pulse = FADE_SECS;
    }
    *pulse = (*pulse - time.delta_secs()).max(0.0);
    let intensity = *pulse / FADE_SECS;
    for (edge, mut color) in &mut edges {
        color.set_if_neq(BackgroundColor(RED.with_alpha(intensity * edge.0)));
    }
}
