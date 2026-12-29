//! Téléphone simplifié (P49). La touche P l'ouvre ou le ferme ; les chiffres choisissent :
//! 1 = situer la prochaine mission (destination sur la carte), 2 = course de rue, 3 = livraison,
//! 4 = taxi, 5 = annuler l'activité en cours. Le contenu vient de `mission::PhoneInfo`.
//! Les choix sont des fonctions pures (`lines`, `choice`), testées.

use bevy::prelude::*;

use super::minimap::Waypoint;
use crate::core::{AppState, GameSet};
use crate::input::Action;
use crate::interior::Inside;
use crate::mission::{ActivityRequest, Kind, PhoneInfo, jobs};
use crate::player::Cutscene;
use crate::session::estate::Gear;

const PANEL_COLOR: Color = Color::srgba(0.05, 0.07, 0.12, 0.88);
const TEXT_COLOR: Color = Color::srgb(0.9, 0.95, 1.0);

/// Ce qu'un chiffre du téléphone déclenche.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Choice {
    /// Poser la destination sur la position du donneur de la prochaine mission.
    Locate([f32; 2]),
    Start(Kind),
    Cancel,
}

/// Les lignes affichées, de haut en bas.
pub(super) fn lines(info: &PhoneInfo) -> Vec<String> {
    let mut out = vec!["TÉLÉPHONE".to_owned(), String::new()];
    let busy = info.mission_busy || info.job_running;
    out.push(match &info.next_mission {
        _ if busy => "1  Mission : termine d'abord ce que tu fais".to_owned(),
        Some((title, giver, _)) => format!("1  Mission : {title} (chez {giver})"),
        None => "1  Mission : aucune pour l'instant".to_owned(),
    });
    let hint = if info.mission_busy {
        " (mission en cours)"
    } else if info.job_running {
        " (déjà en cours)"
    } else {
        ""
    };
    let record = info.race_best.map_or(String::new(), |b| {
        format!(" · record {}", jobs::format_time(b))
    });
    out.push(if busy {
        format!("2  Course de rue{hint}")
    } else {
        format!("2  Course de rue{record}")
    });
    out.push(format!("3  Livraison{hint}"));
    out.push(format!("4  Taxi{hint}"));
    if info.job_running {
        out.push("5  Annuler l'activité en cours".to_owned());
    }
    out.push(String::new());
    out.push("P  Fermer".to_owned());
    out
}

/// Les choix numérotés, pour la manette téléphone : (action du chiffre, texte sans le chiffre).
pub(crate) fn choices(info: &PhoneInfo) -> Vec<(Action, String)> {
    lines(info)
        .into_iter()
        .filter_map(|line| {
            let (digit, text) = line.split_once("  ")?;
            let (key, _) = DIGITS.iter().find(|(_, d)| d.to_string() == digit)?;
            Some((*key, text.to_owned()))
        })
        .collect()
}

/// Ce que déclenche le chiffre `digit` (1 à 5), ou `None` s'il est sans effet à cet instant.
pub(super) fn choice(info: &PhoneInfo, digit: u8) -> Option<Choice> {
    let free = !info.mission_busy && !info.job_running;
    match digit {
        1 => info
            .next_mission
            .as_ref()
            .filter(|_| free) // sinon la destination de l'activité la remplacerait aussitôt
            .map(|(_, _, at)| Choice::Locate(*at)),
        2 => free.then_some(Choice::Start(Kind::Race)),
        3 => free.then_some(Choice::Start(Kind::Delivery)),
        4 => free.then_some(Choice::Start(Kind::Taxi)),
        5 => info.job_running.then_some(Choice::Cancel),
        _ => None,
    }
}

#[derive(Resource, Default)]
pub(crate) struct Phone {
    pub(crate) open: bool,
}

#[derive(Component)]
struct PhonePanel;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Phone>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            use_phone
                .in_set(GameSet::Input)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            show_phone
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(mut commands: Commands, mut phone: ResMut<Phone>) {
    phone.open = false;
    commands.spawn((
        Name::new("Téléphone"),
        PhonePanel,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(25),
        Node {
            position_type: PositionType::Absolute,
            right: percent(3),
            top: percent(28),
            width: Val::Vw(36.0),
            padding: UiRect::all(Val::Vh(1.4)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(PANEL_COLOR),
        Text::new(""),
        TextFont {
            font_size: FontSize::Vh(1.8),
            ..default()
        },
        TextColor(TEXT_COLOR),
    ));
}

const DIGITS: [(Action, u8); 5] = [
    (Action::Slot1, 1),
    (Action::Slot2, 2),
    (Action::Slot3, 3),
    (Action::Slot4, 4),
    (Action::Slot5, 5),
];

/// P ouvre ou ferme ; un chiffre valide fait son effet puis referme.
pub(crate) fn use_phone(
    keys: Res<ButtonInput<Action>>,
    inside: Res<Inside>,
    cutscene: Res<Cutscene>,
    info: Res<PhoneInfo>,
    mut phone: ResMut<Phone>,
    mut waypoint: ResMut<Waypoint>,
    mut requests: MessageWriter<ActivityRequest>,
) {
    if inside.0.is_some() || cutscene.playing() {
        phone.open = false;
        return;
    }
    if keys.just_pressed(Action::Phone) {
        phone.open = !phone.open;
        return;
    }
    if !phone.open {
        return;
    }
    for (key, digit) in DIGITS {
        if !keys.just_pressed(key) {
            continue;
        }
        match choice(&info, digit) {
            Some(Choice::Locate(at)) => waypoint.0 = Some(at),
            Some(Choice::Start(kind)) => {
                requests.write(ActivityRequest::Start(kind));
            }
            Some(Choice::Cancel) => {
                requests.write(ActivityRequest::Cancel);
            }
            None => continue,
        }
        phone.open = false;
    }
}

fn show_phone(
    phone: Res<Phone>,
    (info, feed, gear): (Res<PhoneInfo>, Res<super::feed::Feed>, Res<Gear>),
    mut panel: Single<(&mut Text, &mut Node), With<PhonePanel>>,
) {
    let display = if phone.open {
        Display::Flex
    } else {
        Display::None
    };
    if panel.1.display != display {
        panel.1.display = display;
    }
    if phone.open {
        let mut text = lines(&info);
        text.extend(feed.lines(gear.views));
        let profile = crate::npc::chat::profile(gear.manners);
        text.push(format!("PROFIL : {profile}"));
        let text = text.join("\n");
        if panel.0.0 != text {
            panel.0.0 = text;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> PhoneInfo {
        PhoneInfo {
            next_mission: Some((
                "Le colis du quai".into(),
                "Mireille Castan".into(),
                [-120.0, 5.0],
            )),
            race_best: Some(101.5),
            job_running: false,
            mission_busy: false,
        }
    }

    #[test]
    fn a_free_player_can_pick_the_mission_or_any_activity() {
        let i = info();
        assert_eq!(choice(&i, 1), Some(Choice::Locate([-120.0, 5.0])));
        assert_eq!(choice(&i, 2), Some(Choice::Start(Kind::Race)));
        assert_eq!(choice(&i, 3), Some(Choice::Start(Kind::Delivery)));
        assert_eq!(choice(&i, 4), Some(Choice::Start(Kind::Taxi)));
        assert_eq!(choice(&i, 5), None, "rien à annuler");
        assert_eq!(choice(&i, 9), None);
    }

    #[test]
    fn a_running_activity_can_only_be_cancelled_and_a_mission_blocks_activities() {
        let running = PhoneInfo {
            job_running: true,
            ..info()
        };
        assert_eq!(choice(&running, 2), None);
        assert_eq!(choice(&running, 5), Some(Choice::Cancel));
        assert_eq!(
            choice(&running, 1),
            None,
            "la destination de l'activité remplacerait la mission aussitôt"
        );
        let mission = PhoneInfo {
            mission_busy: true,
            ..info()
        };
        assert!((2..=4).all(|d| choice(&mission, d).is_none()));
        let none = PhoneInfo {
            next_mission: None,
            ..info()
        };
        assert_eq!(choice(&none, 1), None);
    }

    #[test]
    fn the_phone_pad_gets_the_numbered_choices_only() {
        let c = choices(&info());
        assert_eq!(c.len(), 4, "1 à 4, sans titre ni « Fermer »");
        assert_eq!(c[0].0, Action::Slot1);
        assert!(c[0].1.starts_with("Mission : Le colis du quai"));
        assert_eq!(c[3], (Action::Slot4, "Taxi".to_owned()));
        let running = choices(&PhoneInfo {
            job_running: true,
            ..info()
        });
        assert_eq!(running.last().map(|c| c.0), Some(Action::Slot5));
    }

    #[test]
    fn the_listing_shows_the_mission_the_record_and_the_cancel_line_only_when_useful() {
        let text = lines(&info()).join("\n");
        assert!(text.contains("Le colis du quai") && text.contains("Mireille Castan"));
        assert!(text.contains("record 1:41,5"), "{text}");
        assert!(!text.contains("Annuler"));
        let running = lines(&PhoneInfo {
            job_running: true,
            ..info()
        })
        .join("\n");
        assert!(running.contains("5  Annuler") && running.contains("déjà en cours"));
        assert!(
            !running.contains("record"),
            "le record s'efface pendant une activité"
        );
        let empty = lines(&PhoneInfo {
            next_mission: None,
            race_best: None,
            ..info()
        })
        .join("\n");
        assert!(empty.contains("aucune pour l'instant") && !empty.contains("record"));
    }
}
