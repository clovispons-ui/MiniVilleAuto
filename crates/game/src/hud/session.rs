//! HUD de la partie : argent en haut à droite sous les étoiles, commande du receleur dessous.
//! Police Kenney : accents et « € ».

use bevy::prelude::*;

use crate::core::Money;
use crate::session::FenceOrder;
use crate::session::estate::Gear;
use crate::session::logic::{format_money, model_name};

const INFO_VH: f32 = 2.0;
const ORDER_VH: f32 = 1.5;
const MONEY_TOP_VH: f32 = 4.6;
const ORDER_TOP_VH: f32 = 7.2;
const MONEY_COLOR: Color = Color::srgb(0.45, 0.85, 0.45);
const SPENT_COLOR: Color = Color::srgb(0.95, 0.35, 0.3);
/// Durée d'affichage d'un gain ou d'une dépense (s), dont l'effacement.
const DELTA_SECS: f32 = 3.0;
const DELTA_FADE: f32 = 0.6;

#[derive(Component)]
pub(super) struct MoneyText;

/// Gain ou dépense du moment, à gauche de l'argent.
#[derive(Component)]
pub(super) struct DeltaText;

#[derive(Component)]
pub(super) struct OrderText;

/// Cumul des gains et des dépenses rapprochés : une caisse vidée billet par billet n'affiche
/// qu'une seule somme qui monte.
#[derive(Resource, Default)]
pub(super) struct MoneyDelta {
    known: Option<u32>,
    sum: i64,
    left: f32,
}

impl MoneyDelta {
    fn update(&mut self, money: u32, dt: f32) {
        self.left = (self.left - dt).max(0.0);
        if self.left == 0.0 {
            self.sum = 0;
        }
        let change = self
            .known
            .replace(money)
            .map_or(0, |before| i64::from(money) - i64::from(before));
        if change != 0 {
            // Une dépense après un gain (ou l'inverse) repart de zéro : on lit la dernière.
            self.sum = if self.sum.signum() == -change.signum() {
                change
            } else {
                self.sum + change
            };
            self.left = DELTA_SECS;
        }
    }
}

fn font(vh: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Vh(vh),
        ..default()
    }
}

pub(super) fn spawn_session_hud(commands: &mut Commands, margin_vh: f32) {
    commands.spawn((
        Name::new("Money"),
        super::HudRoot::Panel,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Vh(margin_vh),
            top: Val::Vh(MONEY_TOP_VH),
            column_gap: Val::Vh(1.0),
            ..default()
        },
        children![
            (
                DeltaText,
                Text::new(""),
                font(INFO_VH),
                TextColor(Color::NONE),
                super::SHADOW
            ),
            (
                MoneyText,
                Text::new(""),
                font(INFO_VH),
                TextColor(MONEY_COLOR),
                super::SHADOW
            )
        ],
    ));
    commands.spawn((
        Name::new("Fence order"),
        super::HudRoot::Panel,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Vh(margin_vh),
            top: Val::Vh(ORDER_TOP_VH),
            ..default()
        },
        children![(
            OrderText,
            Text::new(""),
            font(ORDER_VH),
            TextColor(Color::srgb(1.0, 0.8, 0.15)),
            super::SHADOW
        )],
    ));
}

/// Nouvelle partie ou partie reprise : l'argent retrouvé n'est pas un gain.
pub(super) fn forget_money(mut delta: ResMut<MoneyDelta>) {
    *delta = MoneyDelta::default();
}

/// Affiche « + 120 € » ou « - 40 € » à chaque variation de l'argent.
pub(super) fn update_money_delta(
    time: Res<Time>,
    money: Res<Money>,
    mut delta: ResMut<MoneyDelta>,
    mut text: Single<(&mut Text, &mut TextColor), With<DeltaText>>,
) {
    delta.update(money.0, time.delta_secs());
    let (text, color) = &mut *text;
    if delta.sum == 0 {
        color.set_if_neq(TextColor(Color::NONE));
        return;
    }
    let sign = if delta.sum > 0 { "+" } else { "-" };
    let label = format!("{sign} {} €", format_money(delta.sum.unsigned_abs() as u32));
    if text.0 != label {
        text.0 = label;
    }
    let paint = if delta.sum > 0 {
        MONEY_COLOR
    } else {
        SPENT_COLOR
    };
    color.0 = paint.with_alpha((delta.left / DELTA_FADE).min(1.0));
}

/// Argent et commande du receleur.
pub(super) fn update_session_hud(
    money: Res<Money>,
    order: Res<FenceOrder>,
    gear: Res<Gear>,
    haul: Res<crate::mission::Haul>,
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
    if let Some(euros) = haul.carried() {
        order_text.0 = format!("Dans le sac : {} €\n{}", format_money(euros), order_text.0);
    }
    if gear.medkits + gear.snacks > 0 {
        order_text.0 += &format!("\nSoins {} · Vivres {}", gear.medkits, gear.snacks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_gains_add_up_and_fade_out() {
        let mut delta = MoneyDelta::default();
        delta.update(500, 0.1);
        assert_eq!(delta.sum, 0, "l'argent de départ n'est pas un gain");
        delta.update(520, 0.1);
        delta.update(550, 0.1);
        assert_eq!(delta.sum, 50);
        delta.update(550, DELTA_SECS + 0.1);
        assert_eq!(delta.sum, 0);
    }

    #[test]
    fn a_purchase_after_a_gain_shows_the_purchase_alone() {
        let mut delta = MoneyDelta::default();
        delta.update(100, 0.1);
        delta.update(300, 0.1);
        delta.update(260, 0.1);
        assert_eq!(delta.sum, -40);
    }
}
