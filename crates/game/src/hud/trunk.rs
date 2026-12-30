//! Le coffre ouvert : les armes longues du joueur, sur lui ou rangées.

use bevy::prelude::*;

use crate::combat::rules::WEAPONS;
use crate::input::LastDevice;
use crate::player::trunk::{LONG_ON_BODY, Trunk, long_arms};
use crate::session::estate::Gear;

/// À droite du joueur, sous les messages.
const LEFT: f32 = 58.0;
const TOP_VH: f32 = 40.0;
const WIDTH_VH: f32 = 60.0;
const TEXT_VH: f32 = 2.2;
const PAPER: Color = Color::srgba(0.04, 0.05, 0.08, 0.88);

#[derive(Component)]
pub(super) struct TrunkPanel;
#[derive(Component)]
pub(super) struct TrunkText;

pub(super) fn spawn(commands: &mut Commands) {
    commands
        .spawn((
            Name::new("Coffre"),
            TrunkPanel,
            super::HudRoot::Panel,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(LEFT),
                top: Val::Vh(TOP_VH),
                width: Val::Vh(WIDTH_VH),
                padding: UiRect::all(Val::Vh(1.8)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(PAPER),
        ))
        .with_child((
            TrunkText,
            Text::new(""),
            TextFont {
                font_size: FontSize::Vh(TEXT_VH),
                ..default()
            },
            TextColor(Color::WHITE),
        ));
}

/// Titre, une ligne par arme longue, aide.
fn panel_text(gear: &Gear, line: usize, device: LastDevice) -> String {
    let all = long_arms(gear);
    let worn = all.iter().filter(|&&i| gear.carries(i)).count();
    let mut out = format!("COFFRE   ·   {worn} / {LONG_ON_BODY} sur toi\n\n");
    for (k, &i) in all.iter().enumerate() {
        let mark = if k == line { ">" } else { " " };
        let place = if gear.carries(i) {
            "sur toi"
        } else {
            "au coffre"
        };
        out.push_str(&format!("{mark} {} · {place}\n", WEAPONS[i].name));
    }
    out.push_str(match device {
        LastDevice::Keyboard => "\nHaut / Bas choisir · Entrée échanger · G fermer",
        LastDevice::Gamepad => "\nCroix choisir · A échanger · B fermer",
    });
    out
}

pub(super) fn update(
    trunk: Res<Trunk>,
    gear: Option<Res<Gear>>,
    last: Res<LastDevice>,
    mut panel: Single<&mut Node, With<TrunkPanel>>,
    mut text: Single<&mut Text, With<TrunkText>>,
) {
    let open = trunk.line.zip(gear);
    super::set_shown(&mut panel, open.is_some());
    if let Some((line, gear)) = open {
        let s = panel_text(&gear, line, *last);
        if text.0 != s {
            text.0 = s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_says_where_each_long_arm_is() {
        let long = (0..WEAPONS.len()).filter(|&i| WEAPONS[i].two_handed);
        let first = long.clone().next().expect("une arme longue");
        let gear = Gear {
            arms: (1 << WEAPONS.len()) - 1,
            trunk: 1 << first,
            ..Gear::default()
        };
        let s = panel_text(&gear, 0, LastDevice::Keyboard);
        assert!(s.contains(&format!("> {} · au coffre", WEAPONS[first].name)));
        assert_eq!(s.matches(" · ").count(), long.count() + 2 + 1, "{s}");
        assert!(!s.contains("Couteau"));
    }
}
