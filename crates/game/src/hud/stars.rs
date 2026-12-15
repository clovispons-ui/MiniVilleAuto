//! Étoiles de recherche en haut à droite : 3 losanges, pleins ou vides, qui clignotent quand
//! le niveau monte. (La police par défaut de Bevy n'a pas de glyphe « ★ ».)

use bevy::prelude::*;

use crate::core::WantedLevel;

const STAR_PX: f32 = 20.0;
const STAR_GAP: f32 = 14.0;
const STAR_BORDER: f32 = 2.0;
const STAR_COLOR: Color = Color::srgb(1.0, 0.8, 0.15);
const EMPTY_COLOR: Color = Color::srgba(0.0, 0.0, 0.0, 0.35);
/// Clignotement après une hausse : durée (s) et nombre d'allumages par seconde.
const BLINK_SECS: f32 = 2.0;
const BLINK_HZ: f32 = 4.0;

/// La i-ème étoile (0, 1, 2).
#[derive(Component)]
pub(super) struct Star(u8);

pub(super) fn spawn_stars(commands: &mut Commands, margin: f32) {
    commands
        .spawn((
            Name::new("Wanted stars"),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(margin + STAR_PX / 2.0),
                top: Val::Px(margin + STAR_PX / 2.0),
                column_gap: Val::Px(STAR_GAP),
                ..default()
            },
        ))
        .with_children(|root| {
            for i in 0..crate::police::rules::MAX_STARS {
                root.spawn((
                    Star(i),
                    Node {
                        width: Val::Px(STAR_PX),
                        height: Val::Px(STAR_PX),
                        border: UiRect::all(Val::Px(STAR_BORDER)),
                        ..default()
                    },
                    UiTransform::from_rotation(Rot2::degrees(45.0)),
                    BorderColor::all(STAR_COLOR),
                    BackgroundColor(EMPTY_COLOR),
                ));
            }
        });
}

/// Remplit les étoiles selon le niveau ; après une hausse, les étoiles pleines clignotent.
pub(super) fn update_stars(
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    mut state: Local<(u8, f32)>,
    mut stars: Query<(&Star, &mut BackgroundColor)>,
) {
    let (prev, blink) = &mut *state;
    if wanted.stars > *prev {
        *blink = BLINK_SECS;
    }
    *prev = wanted.stars;
    *blink = (*blink - time.delta_secs()).max(0.0);
    let off = *blink > 0.0 && (*blink * BLINK_HZ * 2.0) as u32 % 2 == 1;
    for (star, mut bg) in &mut stars {
        let lit = star.0 < wanted.stars && !off;
        bg.set_if_neq(BackgroundColor(if lit { STAR_COLOR } else { EMPTY_COLOR }));
    }
}
