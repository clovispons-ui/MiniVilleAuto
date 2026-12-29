//! Les bulles de ceux qui parlent (`npc::chat`), au-dessus de leur tête.

use bevy::prelude::*;

use super::street::fix_glyphs;
use crate::npc::chat::Speech;

/// Bulles affichées en même temps.
const LINES: usize = 3;
/// Au-dessus du pivot de la personne (m) : le joueur a le sien au milieu du corps.
const ABOVE_HEAD: f32 = 2.05;
/// Largeur (part de la hauteur d'écran) et taille du texte.
const WIDTH_VH: f32 = 30.0;
const TEXT_VH: f32 = 1.9;
/// Plus loin, on n'entend rien (m).
const HEARD: f32 = 25.0;

#[derive(Component)]
pub(super) struct Bubble(usize);
#[derive(Component)]
pub(super) struct BubbleText(usize);

pub(super) fn spawn(commands: &mut Commands) {
    for i in 0..LINES {
        commands.spawn((
            Name::new("Bulle"),
            Bubble(i),
            super::HudRoot::Panel,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Vh(WIDTH_VH),
                justify_content: JustifyContent::Center,
                display: Display::None,
                ..default()
            },
            children![(
                Node {
                    padding: UiRect::axes(Val::Vh(1.0), Val::Vh(0.6)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.97, 0.97, 0.95, 0.92)),
                children![(
                    BubbleText(i),
                    Text::new(""),
                    TextLayout::justify(Justify::Center),
                    TextFont {
                        font_size: FontSize::Vh(TEXT_VH),
                        ..default()
                    },
                    TextColor(Color::srgb(0.08, 0.08, 0.10)),
                )],
            )],
        ));
    }
}

pub(super) fn update(
    speech: Res<Speech>,
    cam: Query<(&Camera, &GlobalTransform), crate::core::MainCamera>,
    people: Query<(&GlobalTransform, Has<crate::core::Player>)>,
    mut bubbles: Query<(&Bubble, &mut Node)>,
    mut texts: Query<(&BubbleText, &mut Text)>,
) {
    let Some((camera, eye)) = cam.iter().next() else {
        return;
    };
    let lines: Vec<(Vec2, &'static str)> = speech
        .shown()
        .filter_map(|line| {
            let (tf, player) = people.get(line.who).ok()?;
            let feet = if player {
                crate::player::HEIGHT / 2.0
            } else {
                0.0
            };
            let head = tf.translation() + Vec3::Y * (ABOVE_HEAD - feet);
            let near = eye.translation().distance(head) < HEARD;
            let at = super::sought::on_screen(camera.world_to_ndc(eye, head)?)?;
            near.then_some((at, line.text))
        })
        .take(LINES)
        .collect();
    for (slot, mut node) in &mut bubbles {
        let line = lines.get(slot.0);
        super::set_shown(&mut node, line.is_some());
        let Some((at, _)) = line else { continue };
        node.left = Val::Percent(at.x * 100.0);
        // Le bas de la bulle est posé au-dessus de la tête.
        node.bottom = Val::Percent((1.0 - at.y) * 100.0);
        node.margin = UiRect::left(Val::Vh(-WIDTH_VH / 2.0));
    }
    for (slot, mut text) in &mut texts {
        let Some((_, line)) = lines.get(slot.0) else {
            continue;
        };
        let line = fix_glyphs(line);
        if text.0 != line {
            text.0 = line;
        }
    }
}
