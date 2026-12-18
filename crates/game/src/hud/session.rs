//! HUD de la session : chrono en haut au centre (le garage est sur la minimap, voir `minimap`),
//! butin en haut à droite sous les étoiles, écran de fin. Police Kenney : accents et « € ».

use bevy::prelude::*;

use crate::core::{AppState, SessionClock, SessionScore};
use crate::session::BestScore;
use crate::session::logic::{format_clock, format_money};

const CLOCK_PX: f32 = 32.0;
const INFO_PX: f32 = 22.0;
const END_TITLE_PX: f32 = 56.0;
const END_LINE_PX: f32 = 30.0;
/// Le butin est sous les étoiles (en px depuis le haut).
const LOOT_TOP: f32 = 52.0;

#[derive(Component)]
pub(super) struct ClockText;

#[derive(Component)]
pub(super) struct LootText;

fn font(px: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(px),
        ..default()
    }
}

pub(super) fn spawn_session_hud(commands: &mut Commands, margin: f32) {
    commands.spawn((
        Name::new("Session clock"),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Px(margin),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..default()
        },
        children![(
            ClockText,
            Text::new(""),
            font(CLOCK_PX),
            TextColor(Color::WHITE)
        ),],
    ));
    commands.spawn((
        Name::new("Loot"),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(margin),
            top: Val::Px(LOOT_TOP),
            ..default()
        },
        children![(
            LootText,
            Text::new(""),
            font(INFO_PX),
            TextColor(Color::WHITE)
        )],
    ));
}

/// Chrono et butin.
pub(super) fn update_session_hud(
    clock: Res<SessionClock>,
    score: Res<SessionScore>,
    mut clock_text: Single<&mut Text, (With<ClockText>, Without<LootText>)>,
    mut loot_text: Single<&mut Text, With<LootText>>,
) {
    clock_text.0 = format_clock(clock.remaining);
    loot_text.0 = format!("{} €", format_money(score.loot));
}

/// Écran de fin : bilan de la session et meilleur score. Supprimé en quittant `SessionEnd`.
pub(super) fn spawn_end_screen(
    mut commands: Commands,
    score: Res<SessionScore>,
    best: Res<BestScore>,
) {
    let lines = [
        format!("Butin : {} €", format_money(score.loot)),
        format!("Livraisons : {}", score.deliveries),
        format!("Arrestations : {}", score.busts),
        format!("Évasions : {}", score.escapes),
        format!("Meilleur score : {} €", format_money(best.0)),
        String::new(),
        "Entrée : rejouer".to_string(),
    ];
    commands
        .spawn((
            Name::new("End screen"),
            DespawnOnExit(AppState::SessionEnd),
            GlobalZIndex(2),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(8.0),
                ..default()
            },
            BackgroundColor(Color::BLACK.with_alpha(0.75)),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("FIN DE LA SESSION"),
                font(END_TITLE_PX),
                TextColor(Color::srgb(1.0, 0.8, 0.15)),
            ));
            for line in lines {
                root.spawn((Text::new(line), font(END_LINE_PX), TextColor(Color::WHITE)));
            }
        });
}
