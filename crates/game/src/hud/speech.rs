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
/// Deux bulles plus proches que ça (part de la hauteur d'écran) se gênent : la plus ancienne monte.
const CLASH_VH: (f32, f32) = (22.0, 4.2);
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

/// Remonte les bulles qui se couvrent : la dernière réplique reste sur la tête, les précédentes
/// passent au-dessus, comme on lit un dialogue. `lines` : de la plus ancienne à la plus récente, en
/// parts de l'écran (y vers le bas) ; `aspect` : largeur / hauteur.
fn unstack(lines: &mut [Vec2], aspect: f32) {
    let (wide, high) = (CLASH_VH.0 / 100.0 / aspect, CLASH_VH.1 / 100.0);
    for i in (0..lines.len()).rev() {
        // Une bulle montée peut en gêner une autre : au plus un tour par bulle plus récente.
        for _ in i + 1..lines.len() {
            let me = lines[i];
            let below = lines[i + 1..]
                .iter()
                .find(|l| (l.x - me.x).abs() < wide && (l.y - me.y).abs() < high - 1e-4);
            if let Some(l) = below {
                lines[i].y = l.y - high;
            }
        }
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
    let (mut spots, lines): (Vec<Vec2>, Vec<&'static str>) = speech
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
        .unzip();
    let aspect = camera
        .logical_viewport_size()
        .map_or(1.78, |s| s.x / s.y.max(1.0));
    unstack(&mut spots, aspect);
    for (slot, mut node) in &mut bubbles {
        let spot = spots.get(slot.0);
        super::set_shown(&mut node, spot.is_some());
        let Some(at) = spot else { continue };
        node.left = Val::Percent(at.x * 100.0);
        // Le bas de la bulle est posé au-dessus de la tête.
        node.bottom = Val::Percent((1.0 - at.y) * 100.0);
        node.margin = UiRect::left(Val::Vh(-WIDTH_VH / 2.0));
    }
    for (slot, mut text) in &mut texts {
        let Some(line) = lines.get(slot.0) else {
            continue;
        };
        let line = fix_glyphs(line);
        if text.0 != line {
            text.0 = line;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_older_line_moves_up_and_the_last_one_stays() {
        let (high, near) = (CLASH_VH.1 / 100.0, Vec2::new(0.02, 0.005));
        let at = Vec2::new(0.5, 0.4);
        let mut lines = [at, at + near, at - near];
        unstack(&mut lines, 1.78);
        assert_eq!(lines[2], at - near, "la dernière ne bouge pas");
        assert!(lines[2].y - lines[1].y >= high - 1e-3);
        assert!(lines[1].y - lines[0].y >= high - 1e-3);
        assert!((lines[0].x - at.x).abs() < 1e-6, "seulement vers le haut");
        // Deux personnes éloignées gardent leur place.
        let mut apart = [at, at + Vec2::X * 0.3];
        unstack(&mut apart, 1.78);
        assert_eq!(apart, [at, at + Vec2::X * 0.3]);
    }
}
