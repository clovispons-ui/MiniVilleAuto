//! Étoiles de recherche en haut à droite, comme dans GTA VI : blanches quand la police voit le
//! joueur, rouges quand il est caché dans la zone de recherche, blanches clignotantes une fois
//! sorti de la zone. Le clignotement accélère à l'approche de la fin de la recherche. À gauche des
//! étoiles : le temps avant l'arrivée des premières voitures après une alarme.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::core::WantedLevel;
use crate::police::Dispatch;

const STAR_VH: f32 = 2.9;
const STAR_GAP_VH: f32 = 0.5;
const STAR_COLOR: Color = Color::WHITE;
const EMPTY_COLOR: Color = Color::srgba(0.75, 0.78, 0.82, 0.55);
const SEARCH_COLOR: Color = Color::srgb(0.95, 0.22, 0.2);
/// Compte à rebours de la police : taille du texte et couleur, puis la couleur des dernières
/// secondes.
const ETA_VH: f32 = 1.8;
const ETA_COLOR: Color = Color::srgb(1.0, 0.8, 0.15);
const ETA_SOON: f32 = 5.0;
/// Clignotement après une hausse : durée (s) et nombre d'allumages par seconde.
const BLINK_SECS: f32 = 2.0;
const BLINK_HZ: f32 = 4.0;
/// Hors de la zone : allumages par seconde au début de la recherche, et en plus à la fin.
const OUT_BLINK_HZ: f32 = 1.5;
const OUT_BLINK_GAIN: f32 = 4.0;
/// Dans la zone, les étoiles rouges clignotent passé cette part de la recherche.
const SEARCH_BLINK_FROM: f32 = 0.7;

/// Image d'une étoile : côté (px), rayon du creux entre deux branches (part du rayon) et
/// épaisseur du contour (part du rayon).
const STAR_PX: usize = 64;
const STAR_NOTCH: f32 = 0.46;
const STAR_LINE: f32 = 0.13;

/// Images de l'étoile pleine et de son contour, blanches : la couleur vient de `ImageNode`.
#[derive(Resource)]
pub(super) struct StarImages {
    full: Handle<Image>,
    outline: Handle<Image>,
}

/// La i-ème étoile (0, 1, 2).
#[derive(Component)]
pub(super) struct Star(u8);

#[derive(Component)]
pub(super) struct Eta;

/// Distance signée au bord d'une étoile à cinq branches, pointe en haut, de rayon 1 : négative
/// dedans.
fn star_distance(p: Vec2) -> f32 {
    // Par symétrie, une demi-branche suffit : l'angle est replié entre une pointe et un creux.
    let half = std::f32::consts::PI / 5.0;
    let turn = p.x.atan2(p.y).rem_euclid(2.0 * half);
    let folded = Vec2::from_angle(turn.min(2.0 * half - turn)) * p.length();
    let (tip, notch) = (Vec2::X, Vec2::from_angle(half) * STAR_NOTCH);
    let edge = notch - tip;
    let along = ((folded - tip).dot(edge) / edge.length_squared()).clamp(0.0, 1.0);
    let gap = folded.distance(tip + edge * along);
    if edge.perp_dot(folded - tip) > 0.0 {
        -gap
    } else {
        gap
    }
}

/// Étoile blanche, pleine ou réduite à son contour, au bord adouci d'un pixel.
fn star_image(full: bool) -> Image {
    let scale = 2.2 / STAR_PX as f32;
    let mut data = Vec::with_capacity(STAR_PX * STAR_PX * 4);
    for y in 0..STAR_PX {
        for x in 0..STAR_PX {
            let at = |i: usize| (i as f32 + 0.5 - STAR_PX as f32 / 2.0) * scale;
            let d = star_distance(Vec2::new(at(x), -at(y) - 0.05));
            let inside = (0.5 - d / scale).clamp(0.0, 1.0);
            let hole = (0.5 - (d + STAR_LINE) / scale).clamp(0.0, 1.0);
            let alpha = if full { inside } else { inside - hole };
            data.extend([255, 255, 255, (alpha * 255.0) as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: STAR_PX as u32,
            height: STAR_PX as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

pub(super) fn spawn_stars(commands: &mut Commands, images: &mut Assets<Image>, margin_vh: f32) {
    let shapes = StarImages {
        full: images.add(star_image(true)),
        outline: images.add(star_image(false)),
    };
    commands
        .spawn((
            Name::new("Wanted stars"),
            super::HudRoot::Panel,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Vh(margin_vh),
                top: Val::Vh(margin_vh * 0.7),
                column_gap: Val::Vh(STAR_GAP_VH),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Eta,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Vh(ETA_VH),
                    ..default()
                },
                TextColor(ETA_COLOR),
                super::SHADOW,
                Node {
                    margin: UiRect::right(Val::Vh(1.0)),
                    ..default()
                },
            ));
            for i in 0..crate::police::rules::MAX_STARS {
                root.spawn((
                    Star(i),
                    Node {
                        width: Val::Vh(STAR_VH),
                        height: Val::Vh(STAR_VH),
                        ..default()
                    },
                    ImageNode::new(shapes.outline.clone()).with_color(Color::NONE),
                ));
            }
        });
    commands.insert_resource(shapes);
}

/// Texte du compte à rebours, vide si aucune voiture n'est en route.
fn eta_text(eta: f32) -> String {
    if eta > 0.0 {
        format!("POLICE DANS {:.0} s", eta.ceil())
    } else {
        String::new()
    }
}

pub(super) fn update_eta(
    dispatch: Res<Dispatch>,
    mut text: Single<(&mut Text, &mut TextColor), With<Eta>>,
) {
    let (text, color) = &mut *text;
    let label = eta_text(dispatch.eta);
    if text.0 != label {
        text.0 = label;
    }
    color.set_if_neq(TextColor(if dispatch.eta < ETA_SOON {
        SEARCH_COLOR
    } else {
        ETA_COLOR
    }));
}

/// Remplit les étoiles selon le niveau ; après une hausse, les étoiles pleines clignotent. Leur
/// couleur dit si la police voit le joueur (`SearchZone`). Sans recherche, elles disparaissent.
pub(super) fn update_stars(
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    zone: Res<crate::police::SearchZone>,
    images: Res<StarImages>,
    // Étoiles de l'image d'avant, temps restant du clignotement, phase du clignotement.
    mut state: Local<(u8, f32, f32)>,
    mut stars: Query<(&Star, &mut ImageNode)>,
) {
    let (prev, blink, phase) = &mut *state;
    if wanted.stars > *prev {
        *blink = BLINK_SECS;
    }
    *prev = wanted.stars;
    *blink = (*blink - time.delta_secs()).max(0.0);
    // La cadence change : la phase s'accumule, sinon un petit changement la ferait sauter.
    let speed_up = OUT_BLINK_HZ + OUT_BLINK_GAIN * zone.progress;
    *phase = if zone.zone.is_none() {
        0.0
    } else {
        (*phase + speed_up * 2.0 * time.delta_secs()) % 2.0
    };
    let flash = *phase >= 1.0;
    let (lit, off) = if zone.zone.is_none() {
        (
            STAR_COLOR,
            *blink > 0.0 && (*blink * BLINK_HZ * 2.0) as u32 % 2 == 1,
        )
    } else if zone.outside {
        (STAR_COLOR, flash)
    } else {
        (SEARCH_COLOR, zone.progress > SEARCH_BLINK_FROM && flash)
    };
    for (star, mut node) in &mut stars {
        let (shape, color) = if wanted.stars == 0 {
            (&images.outline, Color::NONE)
        } else if star.0 >= wanted.stars || off {
            (&images.outline, EMPTY_COLOR)
        } else {
            (&images.full, lit)
        };
        if node.color != color || node.image != *shape {
            node.color = color;
            node.image = shape.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_star_has_five_equal_points_and_the_first_one_is_up() {
        let fifth = std::f32::consts::TAU / 5.0;
        for i in 0..5 {
            let tip = Vec2::from_angle(i as f32 * fifth).rotate(Vec2::Y);
            assert!(star_distance(tip).abs() < 1e-3, "branche {i}");
            assert!(star_distance(tip * 1.05) > 0.0 && star_distance(tip * 0.9) < 0.0);
            let notch = Vec2::from_angle((i as f32 + 0.5) * fifth).rotate(Vec2::Y);
            assert!(star_distance(notch * 0.6) > 0.0 && star_distance(notch * 0.4) < 0.0);
        }
        assert!(star_distance(Vec2::ZERO) < -0.3);
    }

    #[test]
    fn the_countdown_rounds_up_and_vanishes_at_zero() {
        assert_eq!(eta_text(12.2), "POLICE DANS 13 s");
        assert_eq!(eta_text(0.1), "POLICE DANS 1 s");
        assert_eq!(eta_text(0.0), "");
    }
}
