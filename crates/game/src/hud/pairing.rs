//! Touche K : panneau d'appairage de la manette téléphone. L'adresse et le code viennent du relais
//! (`tools/phone_pad.py`), qui les annonce au jeu en UDP. Texte seul : un QR code demanderait le
//! crate `qrcode`, à ajouter avec l'accord de l'humain (le relais affiche déjà un QR dans le
//! terminal si `qrencode` est installé).

use bevy::prelude::*;

use crate::input::{Action, remote::Remote};

#[derive(Component)]
pub(super) struct PairingPanel;

#[derive(Component)]
pub(super) struct PairingText;

const PANEL_VH: f32 = 1.8;

pub(super) fn spawn_pairing(commands: &mut Commands) {
    commands.spawn((
        Name::new("Pairing panel"),
        PairingPanel,
        GlobalZIndex(60), // lisible aussi par-dessus un menu
        Pickable::IGNORE,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Percent(30.0),
            margin: UiRect::left(Val::Vh(-27.0)),
            width: Val::Vh(54.0),
            padding: UiRect::all(Val::Vh(1.6)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.05, 0.04, 0.03, 0.92)),
        children![(
            PairingText,
            Text::new(""),
            TextFont {
                font_size: FontSize::Vh(PANEL_VH),
                ..default()
            },
            TextColor(Color::srgb(0.95, 0.9, 0.8)),
        )],
    ));
}

/// Le texte du panneau, selon ce que le relais a annoncé.
pub fn panel_text(pair: Option<&crate::input::remote::PairInfo>) -> String {
    match pair {
        Some(p) => format!(
            "MANETTE TÉLÉPHONE\n\nSur le téléphone (même Wi-Fi), ouvre :\n{}\n\nCode d'appairage : {}\n\nK pour fermer",
            p.url, p.code
        ),
        None => "MANETTE TÉLÉPHONE\n\nLe relais n'est pas lancé. Dans un terminal :\npython3 tools/phone_pad.py\n\nK pour fermer".to_string(),
    }
}

pub(super) fn toggle_pairing(
    keys: Res<ButtonInput<Action>>,
    remote: Res<Remote>,
    mut panel: Single<&mut Visibility, With<PairingPanel>>,
    mut text: Single<&mut Text, With<PairingText>>,
) {
    if keys.just_pressed(Action::Pairing) {
        let show = **panel == Visibility::Hidden;
        **panel = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if **panel != Visibility::Hidden {
        let wanted = panel_text(remote.pair.as_ref());
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::remote::PairInfo;

    #[test]
    fn panel_shows_url_and_code_or_help() {
        let p = PairInfo {
            url: "https://192.168.1.2:8765/?c=ABCD2345".into(),
            code: "ABCD2345".into(),
        };
        let t = panel_text(Some(&p));
        assert!(t.contains(&p.url) && t.contains("ABCD2345"));
        assert!(panel_text(None).contains("phone_pad.py"));
    }
}
