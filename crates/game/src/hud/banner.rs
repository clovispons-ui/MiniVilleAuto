//! Fondu au noir de l'arrestation et bandeaux au centre de l'écran : « ARRÊTÉ »,
//! « SEMÉ ! » (police semée), « +1 500 € » (livraison) et refus du receleur.

use bevy::prelude::*;

use crate::combat::{LifeCinematic, rules::LifeStage};
use crate::core::{CarDelivered, PlayerBusted, SessionScore};
use crate::session::DeliveryRefused;
use crate::session::logic::format_money;

/// Durée d'affichage d'un bandeau (s), retour du noir après la réapparition (s).
const BANNER_SECS: f32 = 1.6;
const FADE_IN_SECS: f32 = 0.5;
const BANNER_VH: f32 = 5.2;
/// Messages du système (téléphone connecté, déconnecté).
const NOTICE_COLOR: Color = Color::srgb(0.95, 0.7, 0.25);
const BUSTED_COLOR: Color = Color::srgb(0.95, 0.2, 0.15);
const ESCAPED_COLOR: Color = Color::srgb(0.3, 0.95, 0.4);
const LOOT_COLOR: Color = Color::srgb(1.0, 0.8, 0.15);
const REFUSED_COLOR: Color = Color::srgb(1.0, 0.55, 0.1);

/// Voile noir plein écran (transparent hors fondu).
#[derive(Component)]
pub(super) struct Fade;

#[derive(Component)]
pub(super) struct Banner;

/// Évasions de l'image d'avant, temps restant du bandeau, du retour du noir.
#[derive(Default)]
pub(super) struct BannerState {
    escapes: u32,
    banner: f32,
    fade_in: f32,
    /// À terre à l'image précédente : au réveil à l'hôpital, l'écran revient du noir.
    down: bool,
}

pub(super) fn spawn_banner(commands: &mut Commands) {
    commands.spawn((
        Name::new("Fade"),
        Fade,
        super::HudRoot::Overlay,
        Pickable::IGNORE,
        GlobalZIndex(40), // couvre tout le HUD, pas le menu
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
        super::HudRoot::Overlay,
        GlobalZIndex(41), // au-dessus du voile noir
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
                font_size: FontSize::Vh(BANNER_VH),
                ..default()
            },
            TextColor(BUSTED_COLOR),
            TextLayout::justify(Justify::Center), // un long message tient sur deux lignes
            Visibility::Hidden,
        )],
    ));
}

/// Arrêté (`PlayerBusted`) : « ARRETE » et l'écran revient du noir. Une évasion de plus dans le
/// score : « SEMÉ ! ». Livraison : le prix ; refus : le message du receleur. Pendant
/// l'arrestation, l'écran s'assombrit (`police::Arrest`).
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn update_banner(
    time: Res<Time>,
    cinematic: Res<LifeCinematic>,
    score: Res<SessionScore>,
    mut busted: MessageReader<PlayerBusted>,
    mut delivered: MessageReader<CarDelivered>,
    mut refused: MessageReader<DeliveryRefused>,
    mut notices: MessageReader<crate::input::feedback::Notice>,
    mut state: Local<BannerState>,
    mut fade: Single<&mut BackgroundColor, With<Fade>>,
    mut banner: Single<(&mut Text, &mut TextColor, &mut Visibility), With<Banner>>,
) {
    let dt = time.delta_secs();
    let busted_now = busted.read().count() > 0;
    let life_banner = if cinematic.0.outcome().is_some_and(|o| {
        o == crate::combat::rules::LifeOutcome::Arrest
            && matches!(
                cinematic.0.stage(),
                Some(LifeStage::Reveal | LifeStage::Hold | LifeStage::Respawn)
            )
    }) {
        Some((
            crate::combat::rules::LifeOutcome::Arrest.word().to_string(),
            BUSTED_COLOR,
        ))
    } else {
        None
    };
    let shown = if let Some(message) = life_banner {
        Some(message)
    } else if busted_now {
        state.fade_in = FADE_IN_SECS;
        Some((
            crate::combat::rules::LifeOutcome::Arrest.word().to_string(),
            BUSTED_COLOR,
        ))
    } else if let Some(d) = delivered.read().last() {
        Some((format!("+{} €", format_money(d.value)), LOOT_COLOR))
    } else if refused.read().count() > 0 {
        Some((
            "Le receleur refuse : sème la police".to_string(),
            REFUSED_COLOR,
        ))
    } else if let Some(n) = notices.read().last() {
        Some((n.0.clone(), NOTICE_COLOR))
    } else if score.escapes > state.escapes {
        Some(("SEMÉ !".to_string(), ESCAPED_COLOR))
    } else {
        None
    };
    let down = cinematic.0.outcome() == Some(crate::combat::rules::LifeOutcome::Death);
    if state.down && !down {
        state.fade_in = FADE_IN_SECS;
    }
    state.down = down;
    if let Some((text, color)) = shown {
        banner.0.0 = text;
        banner.1.0 = color;
        state.banner = BANNER_SECS;
    }
    state.escapes = score.escapes;
    state.banner = (state.banner - dt).max(0.0);
    state.fade_in = (state.fade_in - dt).max(0.0);
    banner.2.set_if_neq(if state.banner > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let alpha = if cinematic.0.outcome().is_some() {
        cinematic.0.fade_alpha()
    } else {
        state.fade_in / FADE_IN_SECS
    };
    fade.set_if_neq(BackgroundColor(
        Color::BLACK.with_alpha(alpha.clamp(0.0, 1.0)),
    ));
}
