//! HUD de la partie : argent en haut à droite sous les étoiles, commande du receleur dessous.
//! Police Kenney : accents et « € ».

use bevy::prelude::*;

use crate::core::Money;
use crate::session::FenceOrder;
use crate::session::estate::Gear;
use crate::session::logic::{format_money, model_name};

const INFO_PX: f32 = 22.0;
const ORDER_PX: f32 = 16.0;
/// L'argent est sous les étoiles (en px depuis le haut), la commande sous l'argent.
const MONEY_TOP: f32 = 52.0;
const ORDER_TOP: f32 = 82.0;

#[derive(Component)]
pub(super) struct MoneyText;

#[derive(Component)]
pub(super) struct OrderText;

fn font(px: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(px),
        ..default()
    }
}

pub(super) fn spawn_session_hud(commands: &mut Commands, margin: f32) {
    commands.spawn((
        Name::new("Money"),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(margin),
            top: Val::Px(MONEY_TOP),
            ..default()
        },
        children![(
            MoneyText,
            Text::new(""),
            font(INFO_PX),
            TextColor(Color::WHITE)
        )],
    ));
    commands.spawn((
        Name::new("Fence order"),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(margin),
            top: Val::Px(ORDER_TOP),
            ..default()
        },
        children![(
            OrderText,
            Text::new(""),
            font(ORDER_PX),
            TextColor(Color::srgb(1.0, 0.8, 0.15))
        )],
    ));
}

/// Argent et commande du receleur.
pub(super) fn update_session_hud(
    money: Res<Money>,
    order: Res<FenceOrder>,
    gear: Res<Gear>,
    mut money_text: Single<&mut Text, (With<MoneyText>, Without<OrderText>)>,
    mut order_text: Single<&mut Text, With<OrderText>>,
) {
    money_text.0 = format!("{} €", format_money(money.0));
    order_text.0 = order.0.map_or_else(String::new, |o| {
        format!(
            "Receleur : {} · prime {} €",
            model_name(o.kind),
            format_money(o.bonus)
        )
    });
    if gear.medkits + gear.snacks > 0 {
        order_text.0 += &format!("\nSoins {} · Vivres {}", gear.medkits, gear.snacks);
    }
}
