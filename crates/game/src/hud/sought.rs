//! Ce que la police sait du joueur (GTA VI), sous les étoiles : tenue, visage, voiture. Rouge et
//! souligné, l'indice est encore bon ; vert, il ne correspond plus ; pâle, elle ne le connaît pas.
//! Une barre se remplit quand une police dévisage le joueur, et un compte à rebours dit combien de
//! temps le quartier reste surveillé. Au-dessus d'un témoin au téléphone flotte un pictogramme,
//! avec l'avancement de son appel.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::core::WantedLevel;
use crate::police::SearchZone;
use crate::police::report::{Callers, Clue, Description, HotZone, PlayerLook};

const ICON_VH: f32 = 2.5;
const GAP_VH: f32 = 0.7;
/// Le trait sous un indice encore bon, et la barre de doute.
const LINE_VH: f32 = 0.35;
const DOUBT_VH: f32 = 0.55;
const TEXT_VH: f32 = 1.5;
/// Sous les étoiles, à gauche de l'argent (largeur gardée pour lui).
const TOP_VH: f32 = 4.2;
const MONEY_VH: f32 = 15.0;
const UNKNOWN: Color = Color::srgba(0.75, 0.78, 0.82, 0.35);
const MATCHES: Color = Color::srgb(0.97, 0.33, 0.28);
const STALE: Color = Color::srgb(0.35, 0.92, 0.5);
const DOUBT: Color = Color::srgb(1.0, 0.8, 0.15);
const HOT: Color = Color::srgb(1.0, 0.62, 0.25);

/// Pictogramme d'un témoin : taille, et témoins montrés en même temps.
const CALL_VH: f32 = 3.6;
const CALLS: usize = 3;
/// Au-delà (m), le pictogramme rapetisse ; il ne passe jamais sous `CALL_MIN` de sa taille.
const CALL_NEAR: f32 = 12.0;
const CALL_MIN: f32 = 0.55;
/// Côté d'une icône (px).
const ICON_PX: usize = 64;

#[derive(Component)]
pub(super) struct SoughtRoot;
/// Icône (et son trait) de l'indice 0, 1 ou 2.
#[derive(Component)]
pub(super) struct ClueIcon(usize);
#[derive(Component)]
pub(super) struct ClueLine(usize);
#[derive(Component)]
pub(super) struct DoubtBar;
#[derive(Component)]
pub(super) struct HotText;
/// Le i-ème pictogramme de témoin, son image et son avancement.
#[derive(Component)]
pub(super) struct CallMark(usize);
#[derive(Component)]
pub(super) struct CallFill(usize);

// --- Icônes, dessinées par des distances signées --------------------------------------------

/// Distance au bord d'un rectangle aux coins arrondis `r`, centré en `c`, tourné de `turn`.
fn slab(p: Vec2, c: Vec2, half: Vec2, r: f32, turn: f32) -> f32 {
    let q = Vec2::from_angle(-turn).rotate(p - c).abs() - half + r;
    q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - r
}

fn disc(p: Vec2, c: Vec2, r: f32) -> f32 {
    p.distance(c) - r
}

/// Tee-shirt : le corps, deux manches, l'encolure.
fn shirt(p: Vec2) -> f32 {
    let p = Vec2::new(p.x.abs(), p.y);
    let body = slab(p, Vec2::new(0.0, -0.12), Vec2::new(0.48, 0.74), 0.08, 0.0);
    let sleeve = slab(p, Vec2::new(0.62, 0.36), Vec2::new(0.36, 0.21), 0.06, -0.75);
    let collar = disc(p, Vec2::new(0.0, 0.74), 0.27);
    body.min(sleeve).max(-collar)
}

/// Buste : une tête et des épaules.
fn face(p: Vec2) -> f32 {
    let head = disc(p * Vec2::new(1.12, 1.0), Vec2::new(0.0, 0.36), 0.46);
    let shoulders = disc(p, Vec2::new(0.0, -1.02), 0.84).max(-0.88 - p.y);
    head.min(shoulders)
}

/// Voiture vue de face : toit, pare-brise, capot, phares, roues.
fn car(p: Vec2) -> f32 {
    let p = Vec2::new(p.x.abs(), p.y);
    let roof = slab(p, Vec2::new(0.0, 0.28), Vec2::new(0.56, 0.42), 0.18, 0.0);
    let body = slab(p, Vec2::new(0.0, -0.18), Vec2::new(0.84, 0.32), 0.14, 0.0);
    let wheel = slab(p, Vec2::new(0.62, -0.58), Vec2::new(0.17, 0.2), 0.06, 0.0);
    let glass = slab(p, Vec2::new(0.0, 0.34), Vec2::new(0.42, 0.21), 0.08, 0.0);
    let lamp = disc(p, Vec2::new(0.55, -0.16), 0.13);
    roof.min(body).min(wheel).max(-glass).max(-lamp)
}

/// Combiné de téléphone, penché.
fn handset(p: Vec2) -> f32 {
    let p = Vec2::from_angle(-0.75).rotate(p);
    let p = Vec2::new(p.x.abs(), p.y);
    let grip = slab(p, Vec2::new(0.0, 0.2), Vec2::new(0.72, 0.17), 0.14, 0.0);
    let end = slab(p, Vec2::new(0.6, -0.06), Vec2::new(0.26, 0.34), 0.13, 0.0);
    grip.min(end)
}

/// Image blanche d'une forme donnée par sa distance signée, au bord adouci d'un pixel.
fn icon(shape: fn(Vec2) -> f32) -> Image {
    let scale = 2.2 / ICON_PX as f32;
    let mut data = Vec::with_capacity(ICON_PX * ICON_PX * 4);
    for y in 0..ICON_PX {
        for x in 0..ICON_PX {
            let at = |i: usize| (i as f32 + 0.5 - ICON_PX as f32 / 2.0) * scale;
            let alpha = (0.5 - shape(Vec2::new(at(x), -at(y))) / scale).clamp(0.0, 1.0);
            data.extend([255, 255, 255, (alpha * 255.0) as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: ICON_PX as u32,
            height: ICON_PX as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

// --- Panneau sous les étoiles ---------------------------------------------------------------

pub(super) fn spawn(commands: &mut Commands, images: &mut Assets<Image>, margin_vh: f32) {
    commands
        .spawn((
            Name::new("Signalement"),
            SoughtRoot,
            super::HudRoot::Panel,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Vh(margin_vh + MONEY_VH),
                top: Val::Vh(TOP_VH),
                // De droite à gauche : les icônes, la barre de doute, le compte à rebours.
                flex_direction: FlexDirection::RowReverse,
                align_items: AlignItems::Center,
                column_gap: Val::Vh(1.0),
                display: Display::None,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn(Node {
                column_gap: Val::Vh(GAP_VH),
                ..default()
            })
            .with_children(|row| {
                for (i, shape) in [shirt, face, car].into_iter().enumerate() {
                    row.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Vh(0.2),
                        ..default()
                    })
                    .with_children(|cell| {
                        cell.spawn((
                            ClueIcon(i),
                            Node {
                                width: Val::Vh(ICON_VH),
                                height: Val::Vh(ICON_VH),
                                ..default()
                            },
                            ImageNode::new(images.add(icon(shape))).with_color(UNKNOWN),
                        ));
                        cell.spawn((
                            ClueLine(i),
                            Node {
                                width: Val::Vh(ICON_VH),
                                height: Val::Vh(LINE_VH),
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                        ));
                    });
                }
            });
            root.spawn((
                DoubtBar,
                Node {
                    width: Val::Vh(0.0),
                    height: Val::Vh(DOUBT_VH),
                    ..default()
                },
                BackgroundColor(DOUBT),
            ));
            root.spawn((
                HotText,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Vh(TEXT_VH),
                    ..default()
                },
                TextColor(HOT),
                super::SHADOW,
            ));
        });
    spawn_calls(commands, images.add(icon(handset)));
}

fn clue_color(clue: Clue) -> Color {
    match clue {
        Clue::Unknown => UNKNOWN,
        Clue::Matches => MATCHES,
        Clue::Stale => STALE,
    }
}

/// Ce que dit le panneau de la zone chaude ; vide si le quartier est calme.
fn hot_text(hot: &HotZone, at: Vec2) -> String {
    if !hot.active() {
        String::new()
    } else if hot.holds(at) {
        format!("QUARTIER SURVEILLÉ : {:.0} s", hot.left.ceil())
    } else {
        "HORS DU QUARTIER SURVEILLÉ".to_owned()
    }
}

/// Largeur de la barre de doute, en part de la rangée d'icônes. Reconnu, elle disparaît.
fn doubt_share(doubt: f32) -> f32 {
    if doubt < 1.0 { doubt.max(0.0) } else { 0.0 }
}

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn update(
    wanted: Res<WantedLevel>,
    zone: Res<SearchZone>,
    known: Res<Description>,
    hot: Res<HotZone>,
    look: PlayerLook,
    town: crate::interior::InTown,
    mut root: Single<&mut Node, (With<SoughtRoot>, Without<DoubtBar>)>,
    mut icons: Query<(&ClueIcon, &mut ImageNode)>,
    mut lines: Query<(&ClueLine, &mut BackgroundColor)>,
    mut bar: Single<&mut Node, (With<DoubtBar>, Without<SoughtRoot>)>,
    mut text: Single<&mut Text, With<HotText>>,
) {
    let shown = known.active && (wanted.stars > 0 || hot.active());
    super::set_shown(&mut root, shown);
    if !shown {
        return;
    }
    let clues = known.clues(&look.now());
    for (slot, mut image) in &mut icons {
        let color = clue_color(clues[slot.0]);
        if image.color != color {
            image.color = color;
        }
    }
    for (slot, mut line) in &mut lines {
        line.set_if_neq(BackgroundColor(if clues[slot.0] == Clue::Matches {
            MATCHES
        } else {
            Color::NONE
        }));
    }
    let row = 3.0 * ICON_VH + 2.0 * GAP_VH;
    let width = Val::Vh(row * doubt_share(zone.doubt));
    if bar.width != width {
        bar.width = width;
    }
    let label = town.pos().map(|at| hot_text(&hot, at)).unwrap_or_default();
    if text.0 != label {
        text.0 = label;
    }
}

// --- Témoins au téléphone -------------------------------------------------------------------

fn spawn_calls(commands: &mut Commands, phone: Handle<Image>) {
    commands
        .spawn((
            Name::new("Témoins"),
            super::HudRoot::Panel,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .with_children(|root| {
            for i in 0..CALLS {
                root.spawn((
                    CallMark(i),
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Vh(CALL_VH),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: Val::Vh(0.3),
                        display: Display::None,
                        ..default()
                    },
                ))
                .with_children(|mark| {
                    mark.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            aspect_ratio: Some(1.0),
                            ..default()
                        },
                        ImageNode::new(phone.clone()).with_color(MATCHES),
                    ));
                    mark.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Vh(0.6),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
                    ))
                    .with_children(|bar| {
                        bar.spawn((
                            CallFill(i),
                            Node {
                                width: Val::Percent(0.0),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                            BackgroundColor(MATCHES),
                        ));
                    });
                });
            }
        });
}

/// Place à l'écran (parts de la largeur et de la hauteur) d'un point projeté ; `None` s'il est
/// derrière la caméra ou hors du cadre.
pub(super) fn on_screen(ndc: Vec3) -> Option<Vec2> {
    let inside = ndc.x.abs() < 1.05 && ndc.y.abs() < 1.05 && ndc.z > 0.0;
    inside.then(|| Vec2::new(0.5 + ndc.x / 2.0, 0.5 - ndc.y / 2.0))
}

/// Taille du pictogramme d'un témoin à `dist` mètres, en part de sa taille normale.
fn call_scale(dist: f32) -> f32 {
    (CALL_NEAR / dist.max(CALL_NEAR)).max(CALL_MIN)
}

/// Les pictogrammes suivent les témoins, à travers les murs : on sait qui faire taire.
pub(super) fn update_calls(
    callers: Res<Callers>,
    cam: Query<(&Camera, &GlobalTransform), crate::core::MainCamera>,
    mut marks: Query<(&CallMark, &mut Node), Without<CallFill>>,
    mut fills: Query<(&CallFill, &mut Node), Without<CallMark>>,
) {
    let Some((camera, eye)) = cam.iter().next() else {
        return;
    };
    for (slot, mut node) in &mut marks {
        let spot = callers.0.get(slot.0).and_then(|c| {
            let at = on_screen(camera.world_to_ndc(eye, c.pos)?)?;
            Some((at, eye.translation().distance(c.pos)))
        });
        super::set_shown(&mut node, spot.is_some());
        let Some((at, dist)) = spot else { continue };
        let size = CALL_VH * call_scale(dist);
        node.left = Val::Percent(at.x * 100.0);
        node.top = Val::Percent(at.y * 100.0);
        node.width = Val::Vh(size);
        // Centré sur le témoin, posé au-dessus de sa tête.
        node.margin = UiRect {
            left: Val::Vh(-size / 2.0),
            top: Val::Vh(-size - 0.9),
            ..default()
        };
    }
    for (slot, mut node) in &mut fills {
        let share = callers.0.get(slot.0).map_or(0.0, |c| c.progress);
        node.width = Val::Percent(share * 100.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_fill_their_frame_without_touching_it() {
        for (name, shape) in [
            ("tenue", shirt as fn(Vec2) -> f32),
            ("visage", face),
            ("voiture", car),
            ("téléphone", handset),
        ] {
            let n = 60;
            let at = |i: usize| (i as f32 + 0.5) / n as f32 * 2.2 - 1.1;
            let mut ink = 0;
            for y in 0..n {
                for x in 0..n {
                    let p = Vec2::new(at(x), at(y));
                    let inside = shape(p) < 0.0;
                    ink += usize::from(inside);
                    let edge = x == 0 || y == 0 || x == n - 1 || y == n - 1;
                    assert!(!(inside && edge), "{name} : touche le bord en {p}");
                }
            }
            let share = ink as f32 / (n * n) as f32;
            assert!((0.12..0.7).contains(&share), "{name} : {share}");
        }
    }

    #[test]
    fn a_witness_behind_the_camera_has_no_mark() {
        assert_eq!(
            on_screen(Vec3::new(0.0, 0.0, 0.5)),
            Some(Vec2::new(0.5, 0.5))
        );
        assert_eq!(on_screen(Vec3::new(0.0, 0.0, -0.5)), None);
        assert_eq!(on_screen(Vec3::new(2.0, 0.0, 0.5)), None);
        assert!(call_scale(5.0) == 1.0 && call_scale(1000.0) == CALL_MIN);
    }

    #[test]
    fn the_hot_zone_text_follows_the_player() {
        let hot = HotZone {
            center: Vec2::ZERO,
            radius: 50.0,
            left: 12.3,
            stars: 2,
        };
        assert_eq!(hot_text(&hot, Vec2::ZERO), "QUARTIER SURVEILLÉ : 13 s");
        assert_eq!(hot_text(&hot, Vec2::X * 90.0), "HORS DU QUARTIER SURVEILLÉ");
        assert_eq!(hot_text(&HotZone::default(), Vec2::ZERO), "");
        assert!(doubt_share(1.0) == 0.0 && doubt_share(0.5) == 0.5);
    }
}
