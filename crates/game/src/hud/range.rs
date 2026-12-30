//! Le stand de tir (`interior::range`) : temps et points pendant la série, ce que rapporte chaque
//! touche, puis le résultat.

use bevy::prelude::*;

use crate::interior::range::{GAIN_SECS, Range, medal, next_medal};

const TOP_VH: f32 = 9.0;
/// Les points d'une touche s'affichent un peu sous la mire (% de la hauteur).
const GAIN_TOP: f32 = 56.0;
const BACK: Color = Color::srgba(0.03, 0.035, 0.045, 0.78);
const GOOD: Color = Color::srgb(0.55, 0.95, 0.60);
const BAD: Color = Color::srgb(1.0, 0.36, 0.28);

#[derive(Component)]
pub(super) struct RangeRoot;
#[derive(Component)]
pub(super) struct RangeText;
#[derive(Component)]
pub(super) struct GainText;

pub(super) fn spawn(commands: &mut Commands) {
    let line = |vh: f32| {
        (
            Text::new(""),
            TextFont {
                font_size: FontSize::Vh(vh),
                ..default()
            },
            TextLayout::justify(Justify::Center),
            super::SHADOW,
        )
    };
    let row = |top: Val| Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top,
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands
        .spawn((
            Name::new("Stand de tir"),
            RangeRoot,
            super::HudRoot::Panel,
            Node {
                display: Display::None,
                ..row(Val::Vh(TOP_VH))
            },
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    padding: UiRect::axes(Val::Vh(2.0), Val::Vh(1.0)),
                    ..default()
                },
                BackgroundColor(BACK),
            ))
            .with_child((RangeText, line(2.2), TextColor(Color::WHITE)));
        });
    commands
        .spawn((
            Name::new("Points d'une touche"),
            super::HudRoot::Panel,
            row(percent(GAIN_TOP)),
        ))
        .with_child((GainText, line(2.8), TextColor(GOOD)));
}

/// Ce que dit le panneau.
fn label(range: &Range) -> Option<String> {
    if let Some(run) = &range.run {
        if run.ready > 0.0 {
            return Some(format!(
                "{:.0}\nTire sur les noires, épargne les bleues",
                run.ready.ceil()
            ));
        }
        let goal = next_medal(run.points)
            .map_or_else(String::new, |(at, name)| format!("  ·  {name} à {at}"));
        return Some(format!(
            "{:.0} s  ·  {} points{goal}",
            run.left().ceil(),
            run.points
        ));
    }
    let (score, _) = range.score?;
    let medal = medal(score.points).unwrap_or("PAS DE MÉDAILLE");
    let best = if score.record {
        "RECORD".to_owned()
    } else {
        format!("record {}", score.best)
    };
    Some(format!(
        "{medal}  ·  {} points  ·  {best}\nPrécision : {} %",
        score.points, score.accuracy
    ))
}

pub(super) fn update(
    range: Res<Range>,
    mut root: Single<&mut Node, With<RangeRoot>>,
    mut texts: ParamSet<(
        Single<&mut Text, With<RangeText>>,
        Single<(&mut Text, &mut TextColor), With<GainText>>,
    )>,
) {
    let text = label(&range);
    super::set_shown(&mut root, text.is_some());
    if let Some(text) = text {
        let mut shown = texts.p0();
        if shown.0 != text {
            shown.0 = text;
        }
    }
    let gain = range.run.and_then(|r| r.gain);
    let (text, color) = gain.map_or_else(
        || (String::new(), GOOD),
        |(points, age)| {
            let color = if points > 0 { GOOD } else { BAD };
            let alpha = (2.0 * (1.0 - age / GAIN_SECS)).clamp(0.0, 1.0);
            (format!("{points:+}"), color.with_alpha(alpha))
        },
    );
    let mut shown = texts.p1();
    if shown.0.0 != text {
        shown.0.0 = text;
    }
    shown.1.set_if_neq(TextColor(color));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_is_there_only_while_shooting() {
        assert_eq!(label(&Range::default()), None);
        let done = Range {
            score: Some((
                crate::interior::range::Score {
                    points: 170,
                    accuracy: 62,
                    best: 190,
                    record: false,
                },
                1.0,
            )),
            ..default()
        };
        let text = label(&done).expect("un résultat");
        assert!(text.contains("ARGENT") && text.contains("record 190") && text.contains("62 %"));
    }
}
