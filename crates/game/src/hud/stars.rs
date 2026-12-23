//! Étoiles de recherche en haut à droite, comme dans GTA VI : blanches quand la police voit le
//! joueur, rouges quand il est caché dans la zone de recherche, blanches clignotantes une fois
//! sorti de la zone. Le clignotement accélère à l'approche de la fin de la recherche.

use bevy::prelude::*;

use crate::core::WantedLevel;

const STAR_VH: f32 = 2.0;
const STAR_GAP_VH: f32 = 1.4;
const STAR_BORDER_VH: f32 = 0.2;
const STAR_COLOR: Color = Color::WHITE;
const EMPTY_COLOR: Color = Color::srgba(0.55, 0.58, 0.62, 0.5);
const SEARCH_COLOR: Color = Color::srgb(0.95, 0.22, 0.2);
/// Clignotement après une hausse : durée (s) et nombre d'allumages par seconde.
const BLINK_SECS: f32 = 2.0;
const BLINK_HZ: f32 = 4.0;
/// Hors de la zone : allumages par seconde au début de la recherche, et en plus à la fin.
const OUT_BLINK_HZ: f32 = 1.5;
const OUT_BLINK_GAIN: f32 = 4.0;
/// Dans la zone, les étoiles rouges clignotent passé cette part de la recherche.
const SEARCH_BLINK_FROM: f32 = 0.7;

/// La i-ème étoile (0, 1, 2).
#[derive(Component)]
pub(super) struct Star(u8);

pub(super) fn spawn_stars(commands: &mut Commands, margin_vh: f32) {
    commands
        .spawn((
            Name::new("Wanted stars"),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Vh(margin_vh + STAR_VH / 2.0),
                top: Val::Vh(margin_vh + STAR_VH / 2.0),
                column_gap: Val::Vh(STAR_GAP_VH),
                ..default()
            },
        ))
        .with_children(|root| {
            for i in 0..crate::police::rules::MAX_STARS {
                root.spawn((
                    Star(i),
                    Node {
                        width: Val::Vh(STAR_VH),
                        height: Val::Vh(STAR_VH),
                        border: UiRect::all(Val::Vh(STAR_BORDER_VH)),
                        ..default()
                    },
                    UiTransform::from_rotation(Rot2::degrees(45.0)),
                    BorderColor::all(STAR_COLOR),
                    BackgroundColor(EMPTY_COLOR),
                ));
            }
        });
}

/// Remplit les étoiles selon le niveau ; après une hausse, les étoiles pleines clignotent. Leur
/// couleur dit si la police voit le joueur (`SearchZone`).
pub(super) fn update_stars(
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    zone: Res<crate::police::SearchZone>,
    mut state: Local<(u8, f32)>,
    mut stars: Query<(&Star, &mut BackgroundColor)>,
) {
    let (prev, blink) = &mut *state;
    if wanted.stars > *prev {
        *blink = BLINK_SECS;
    }
    *prev = wanted.stars;
    *blink = (*blink - time.delta_secs()).max(0.0);
    let flash = |hz: f32| (time.elapsed_secs() * hz * 2.0) as u32 % 2 == 1;
    let speed_up = OUT_BLINK_HZ + OUT_BLINK_GAIN * zone.progress;
    let (lit, off) = if zone.zone.is_none() {
        (
            STAR_COLOR,
            *blink > 0.0 && (*blink * BLINK_HZ * 2.0) as u32 % 2 == 1,
        )
    } else if zone.outside {
        (STAR_COLOR, flash(speed_up))
    } else {
        (
            SEARCH_COLOR,
            zone.progress > SEARCH_BLINK_FROM && flash(speed_up),
        )
    };
    for (star, mut bg) in &mut stars {
        let color = if star.0 >= wanted.stars {
            Color::NONE
        } else if off {
            EMPTY_COLOR
        } else {
            lit
        };
        bg.set_if_neq(BackgroundColor(color));
    }
}
