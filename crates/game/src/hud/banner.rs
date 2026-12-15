//! Fondu au noir de l'arrestation et bandeaux au centre de l'écran : « ARRETE » (arrêté) et
//! « SEME ! » (police semée). La police par défaut de Bevy n'a que l'ASCII : pas d'accents.

use bevy::prelude::*;

use crate::core::{PlayerBusted, WantedLevel};
use crate::police::{Arrest, BUST_FADE_SECS};

/// Durée d'affichage d'un bandeau (s), retour du noir après la réapparition (s).
const BANNER_SECS: f32 = 2.0;
const FADE_IN_SECS: f32 = 0.5;
const BANNER_PX: f32 = 56.0;
const BUSTED_COLOR: Color = Color::srgb(0.95, 0.2, 0.15);
const ESCAPED_COLOR: Color = Color::srgb(0.3, 0.95, 0.4);

/// Voile noir plein écran (transparent hors fondu).
#[derive(Component)]
pub(super) struct Fade;

#[derive(Component)]
pub(super) struct Banner;

/// Étoiles de l'image d'avant, temps restant du bandeau, du retour du noir.
#[derive(Default)]
pub(super) struct BannerState {
    stars: u8,
    banner: f32,
    fade_in: f32,
}

pub(super) fn spawn_banner(commands: &mut Commands) {
    commands.spawn((
        Name::new("Fade"),
        Fade,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(Color::NONE),
    ));
    commands.spawn((
        Name::new("Banner"),
        GlobalZIndex(1), // au-dessus du voile noir
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            top: Val::Percent(30.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            Banner,
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(BANNER_PX),
                ..default()
            },
            TextColor(BUSTED_COLOR),
            Visibility::Hidden,
        )],
    ));
}

/// Arrêté (`PlayerBusted`) : « ARRETE » et l'écran revient du noir. Le niveau tombe à 0 sans
/// arrestation : « SEME ! ». Pendant l'arrestation, l'écran s'assombrit (`police::Arrest`).
pub(super) fn update_banner(
    time: Res<Time>,
    arrest: Res<Arrest>,
    wanted: Res<WantedLevel>,
    mut busted: MessageReader<PlayerBusted>,
    mut state: Local<BannerState>,
    mut fade: Single<&mut BackgroundColor, With<Fade>>,
    mut banner: Single<(&mut Text, &mut TextColor, &mut Visibility), With<Banner>>,
) {
    let dt = time.delta_secs();
    let shown = if busted.read().count() > 0 {
        state.fade_in = FADE_IN_SECS;
        Some(("ARRETE", BUSTED_COLOR))
    } else if state.stars > 0 && wanted.stars == 0 && arrest.0.is_none() {
        Some(("SEME !", ESCAPED_COLOR))
    } else {
        None
    };
    if let Some((text, color)) = shown {
        banner.0.0 = text.into();
        banner.1.0 = color;
        state.banner = BANNER_SECS;
    }
    state.stars = wanted.stars;
    state.banner = (state.banner - dt).max(0.0);
    state.fade_in = (state.fade_in - dt).max(0.0);
    banner.2.set_if_neq(if state.banner > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let alpha = match arrest.0 {
        Some(left) => 1.0 - left / BUST_FADE_SECS,
        None => state.fade_in / FADE_IN_SECS,
    };
    fade.set_if_neq(BackgroundColor(
        Color::BLACK.with_alpha(alpha.clamp(0.0, 1.0)),
    ));
}
