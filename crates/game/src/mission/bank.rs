//! Braquage de banque (P46). Dans une banque, arme en main, vise la salle (clic droit) : le
//! braquage commence. Phases (machine à états `rules::BankHeist`) : maîtriser les otages en les
//! tenant en joue, percer le coffre en restant devant lui, fuir avec le butin. L'alarme sonne en
//! cours de route (3 étoiles au moins) ; si le coffre n'est pas ouvert à temps, les forces
//! d'intervention sortent le joueur, avec une amende. Une banque ne se braque qu'une fois par jour
//! de jeu.

use bevy::audio::Volume;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};

use super::Haul;
use super::rules::{BankHeist, Event, Phase, SECURE_SECS, SWAT_FINE, SWAT_SECS};
use crate::combat::guns::Equipped;
use crate::core::{
    AppState, GameRng, GameSet, Health, Money, Player, PlayerAction, PlayerMode, TimeOfDay,
    WantedLevel,
};
use crate::interior::layout::{Kind, VAULT_RANGE};
use crate::interior::{ForceExit, Hostage, Inside, vault_world};
use crate::player::rig::{Humanoid, pose::Act};
use crate::police::Dispatch;
use crate::session::SaveNow;
use crate::session::estate::Gear;

const RESULT_SECS: f32 = 6.0;
const ALARM_VOLUME: f32 = 0.7;
/// Une banque est reliée à la police : les premières voitures arrivent plus vite que dans un
/// commerce (s).
const POLICE_DELAY: f32 = 12.0;

struct Running {
    heist: BankHeist,
    key: [i32; 2],
    label: &'static str,
}

#[derive(Resource, Default)]
pub struct Active(Option<Running>);

/// Jour de jeu en cours (il s'incrémente à chaque passage de minuit, ou en dormant jusqu'au matin).
#[derive(Resource, Default)]
struct GameDay {
    day: u32,
    last_hours: f32,
}

/// Banques déjà braquées : clé (devant la porte) et jour de jeu.
#[derive(Resource, Default)]
struct Done(Vec<([i32; 2], u32)>);

#[derive(Resource, Default)]
struct Hud {
    result: Option<(String, f32)>,
}

#[derive(Component)]
struct BankText;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Active>()
        .init_resource::<GameDay>()
        .init_resource::<Done>()
        .init_resource::<Hud>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            (count_days, start_bank, run_bank, pose_hostages)
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            update_text
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(
    mut commands: Commands,
    mut active: ResMut<Active>,
    mut hud: ResMut<Hud>,
    mut done: ResMut<Done>,
    mut day: ResMut<GameDay>,
) {
    // Nouvelle partie ou reprise : coffres pleins, et l'heure chargée n'est pas un nouveau jour.
    *done = Done::default();
    *day = GameDay::default();
    *active = Active::default();
    *hud = Hud::default();
    commands.spawn((
        Name::new("Texte de braquage de banque"),
        BankText,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(20),
        Node {
            position_type: PositionType::Absolute,
            top: percent(22),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(26.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.45, 0.35)),
        TextLayout::justify(Justify::Center),
    ));
}

fn key_of(p: Vec2) -> [i32; 2] {
    [p.x.round() as i32, p.y.round() as i32]
}

/// Compte les jours de jeu : l'heure qui repart de 24 vers 0 (ou saute en arrière au réveil)
/// ouvre un nouveau jour.
fn count_days(tod: Res<TimeOfDay>, mut day: ResMut<GameDay>) {
    if tod.hours + 0.01 < day.last_hours {
        day.day += 1;
    }
    day.last_hours = tod.hours;
}

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn start_bank(
    inside: Res<Inside>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    equipped: Res<Equipped>,
    gear: Res<Gear>,
    day: Res<GameDay>,
    done: Res<Done>,
    cursor: Single<&CursorOptions>,
    mut rng: ResMut<GameRng>,
    mut active: ResMut<Active>,
    mut hud: ResMut<Hud>,
) {
    let Some(p) = inside.0 else { return };
    let armed = equipped
        .0
        .is_some_and(|w| gear.owns_weapon(w) && gear.ammo[w] > 0);
    if active.0.is_some()
        || p.kind != Kind::Bank
        || !armed
        || *mode.get() != PlayerMode::OnFoot
        || !action.aiming
        || cursor.grab_mode != CursorGrabMode::Locked
    {
        return;
    }
    let key = key_of(p.return_pos);
    if done.0.iter().any(|&(k, d)| k == key && d == day.day) {
        hud.result = Some((
            "Le coffre est vide : cette banque a déjà été braquée aujourd'hui".to_owned(),
            0.5,
        ));
        return;
    }
    active.0 = Some(Running {
        heist: BankHeist::new(rng.next_f32(), rng.next_f32()),
        key,
        label: p.label,
    });
    info!("braquage de banque : {}", p.label);
}

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run_bank(
    mut commands: Commands,
    time: Res<Time>,
    inside: Res<Inside>,
    day: Res<GameDay>,
    action: Res<PlayerAction>,
    equipped: Res<Equipped>,
    mut active: ResMut<Active>,
    mut done: ResMut<Done>,
    mut hud: ResMut<Hud>,
    mut wanted: ResMut<WantedLevel>,
    mut dispatch: ResMut<Dispatch>,
    (mut money, mut haul): (ResMut<Money>, ResMut<Haul>),
    mut save: MessageWriter<SaveNow>,
    mut exit: MessageWriter<ForceExit>,
    player: Single<(&Transform, &Health), With<Player>>,
    assets: Res<AssetServer>,
) {
    let dt = time.delta_secs();
    if let Some((_, left)) = &mut hud.result {
        *left -= dt;
    }
    if hud.result.as_ref().is_some_and(|(_, left)| *left <= 0.0) {
        hud.result = None;
    }
    let Some(run) = &mut active.0 else { return };
    let (tf, health) = *player;
    if health.hp <= 0.0 {
        done.0.push((run.key, day.day));
        active.0 = None; // abattu : pas de butin
        return;
    }
    if inside.0.is_some() {
        let me = Vec2::new(tf.translation.x, tf.translation.z);
        let at_vault = vault_world().distance(me) <= VAULT_RANGE;
        let aiming = action.aiming && equipped.0.is_some();
        for event in run.heist.step(dt, aiming, at_vault) {
            match event {
                Event::Alarm => {
                    commands.spawn((
                        AudioPlayer::new(assets.load("sounds/car_alarm.ogg")),
                        PlaybackSettings::DESPAWN.with_volume(Volume::Linear(ALARM_VOLUME)),
                    ));
                    dispatch.call(wanted.stars, POLICE_DELAY);
                    info!("braquage de banque : l'alarme sonne");
                }
                Event::Swat => {
                    exit.write(ForceExit);
                    info!("braquage de banque : forces d'intervention");
                }
                Event::Secured | Event::VaultOpen => {}
            }
        }
        let stars = run.heist.stars();
        if stars > wanted.stars {
            wanted.stars = stars;
            wanted.seen_timer = 0.0;
        }
        return;
    }
    // Ressorti de la banque : butin si le coffre est ouvert, amende si les forces d'intervention
    // sont entrées. La banque est « faite » pour aujourd'hui dans tous les cas.
    let payout = run.heist.payout();
    let failed = run.heist.phase == Phase::Failed;
    haul.add(payout); // il sera à lui une fois la police semée
    let fine = if failed { SWAT_FINE.min(money.0) } else { 0 };
    money.0 -= fine;
    let text = if payout > 0 {
        format!(
            "{} : {} € dans le sac · sème la police",
            run.label,
            crate::session::logic::format_money(payout)
        )
    } else if failed {
        format!("Forces d'intervention : amende de {fine} €, butin perdu")
    } else {
        "Braquage abandonné : le coffre est resté fermé".to_owned()
    };
    hud.result = Some((text, RESULT_SECS));
    info!("braquage de banque terminé : +{payout} €, amende {fine} €");
    done.0.push((run.key, day.day));
    save.write(SaveNow);
    active.0 = None;
}

/// Les otages sont debout tant qu'on ne les a pas maîtrisés, puis couchés.
fn pose_hostages(active: Res<Active>, mut hostages: Query<&mut Humanoid, With<Hostage>>) {
    let lying = active
        .0
        .as_ref()
        .is_some_and(|r| r.heist.phase != Phase::Hostages);
    if lying {
        for mut person in &mut hostages {
            // Quelqu'un d'abattu garde sa position.
            if !matches!(person.act, Act::Down { .. }) {
                person.act = Act::Down { face_down: true };
            }
        }
    }
}

fn update_text(
    active: Res<Active>,
    hud: Res<Hud>,
    player: Single<&Transform, With<Player>>,
    mut text: Single<&mut Text, With<BankText>>,
) {
    let s = if let Some(run) = &active.0 {
        let h = &run.heist;
        let mut line = match h.phase {
            Phase::Hostages => {
                if h.unaimed > 0.5 {
                    "NE BAISSE PAS L'ARME !".to_owned()
                } else {
                    format!(
                        "BANQUE · OTAGES MAÎTRISÉS À {:.0} %",
                        (h.secure / SECURE_SECS * 100.0).min(100.0)
                    )
                }
            }
            Phase::Drilling => {
                let me = Vec2::new(player.translation.x, player.translation.z);
                if vault_world().distance(me) <= VAULT_RANGE {
                    format!("PERÇAGE DU COFFRE · {:.0} %", h.drill_fraction() * 100.0)
                } else {
                    format!(
                        "VA DEVANT LE COFFRE · PERÇAGE {:.0} %",
                        h.drill_fraction() * 100.0
                    )
                }
            }
            Phase::Open => format!(
                "COFFRE OUVERT · {} € · SORS !",
                crate::session::logic::format_money(h.loot)
            ),
            Phase::Failed => "FORCES D'INTERVENTION !".to_owned(),
        };
        if let Some(since) = h.since_alarm
            && h.phase != Phase::Failed
        {
            line.push_str(&format!(
                " · ALARME : {:.0} s",
                (SWAT_SECS - since).max(0.0)
            ));
        }
        line
    } else if let Some((msg, _)) = &hud.result {
        msg.clone()
    } else {
        String::new()
    };
    if text.0 != s {
        text.0 = s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::XorShift64;
    use crate::interior::Presence;
    use crate::interior::shop::Stock;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn world() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<bevy::audio::AudioSource>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                250,
            )))
            .insert_resource(State::new(PlayerMode::OnFoot))
            .insert_resource(Inside(Some(Presence {
                kind: Kind::Bank,
                return_pos: Vec2::new(30.0, 40.0),
                return_dir: Vec2::Y,
                label: crate::map::shops::SIGNS[crate::map::shops::BANK_FIRST].label,
                stock: None::<Stock>,
                back: None,
            })))
            .insert_resource(PlayerAction {
                aiming: true,
                ..default()
            })
            .insert_resource(Equipped(Some(0)))
            .insert_resource(Gear {
                arms: 1,
                ammo: [10, 0, 0, 0, 0, 0, 0, 0],
                ..default()
            })
            .insert_resource(GameRng(XorShift64::new(11)))
            .insert_resource(TimeOfDay::default())
            .init_resource::<Active>()
            .init_resource::<GameDay>()
            .init_resource::<Done>()
            .init_resource::<Hud>()
            .init_resource::<WantedLevel>()
            .init_resource::<Dispatch>()
            .insert_resource(Money(1000))
            .init_resource::<Haul>()
            .add_message::<SaveNow>()
            .add_message::<ForceExit>()
            .add_systems(Update, (count_days, start_bank, run_bank).chain());
        let at = vault_world();
        app.world_mut().spawn((
            Player,
            Health::full(100.0),
            Transform::from_xyz(at.x, 0.9, at.y),
        ));
        app.world_mut().spawn(CursorOptions {
            grab_mode: CursorGrabMode::Locked,
            ..default()
        });
        app
    }

    fn updates(app: &mut App, secs: f32) {
        for _ in 0..(secs / 0.25) as usize {
            app.update();
        }
    }

    /// Du début à la fuite : otages, perçage devant le coffre, alarme (3 étoiles), butin à la
    /// sortie, puis une seconde tentative le même jour refusée.
    #[test]
    fn a_full_bank_heist_pays_and_cannot_be_repeated_the_same_day() {
        let mut app = world();
        updates(&mut app, 1.0);
        assert!(app.world().resource::<Active>().0.is_some(), "commencé");
        updates(
            &mut app,
            SECURE_SECS + super::super::rules::DRILL_SECS + 5.0,
        );
        let phase = app
            .world()
            .resource::<Active>()
            .0
            .as_ref()
            .map(|r| r.heist.phase);
        assert_eq!(phase, Some(Phase::Open));
        assert!(app.world().resource::<WantedLevel>().stars >= 3);
        app.world_mut().resource_mut::<Inside>().0 = None;
        app.update();
        assert_eq!(app.world().resource::<Money>().0, 1000, "pas encore à lui");
        let loot = app.world().resource::<Haul>().carried();
        assert!(
            loot.is_some_and(|l| (6000..=10000).contains(&l)),
            "dans le sac : {loot:?}"
        );
        // Même jour : refusé.
        app.world_mut().insert_resource(Inside(Some(Presence {
            kind: Kind::Bank,
            return_pos: Vec2::new(30.0, 40.0),
            return_dir: Vec2::Y,
            label: crate::map::shops::SIGNS[crate::map::shops::BANK_FIRST].label,
            stock: None,
            back: None,
        })));
        updates(&mut app, 1.0);
        assert!(app.world().resource::<Active>().0.is_none(), "déjà braquée");
        // Le lendemain (minuit passé) : possible.
        app.world_mut().resource_mut::<TimeOfDay>().hours = 23.9;
        app.update();
        app.world_mut().resource_mut::<TimeOfDay>().hours = 0.1;
        updates(&mut app, 1.0);
        assert!(app.world().resource::<Active>().0.is_some(), "nouveau jour");
    }

    /// Baisser l'arme déclenche l'alarme ; sans le temps de finir, les forces d'intervention
    /// sortent le joueur et lui retirent une amende.
    #[test]
    fn failing_gets_the_player_thrown_out_with_a_fine() {
        let mut app = world();
        updates(&mut app, 1.0);
        app.world_mut().resource_mut::<PlayerAction>().aiming = false;
        // Les messages ne vivent que deux images : on les relève à chaque image.
        let mut exits = 0;
        for _ in 0..((SWAT_SECS + 10.0) / 0.25) as usize {
            app.update();
            exits += app
                .world_mut()
                .resource_mut::<Messages<ForceExit>>()
                .drain()
                .count();
        }
        let phase = app
            .world()
            .resource::<Active>()
            .0
            .as_ref()
            .map(|r| r.heist.phase);
        assert_eq!(phase, Some(Phase::Failed));
        assert!(exits >= 1, "sortie forcée demandée");
        app.world_mut().resource_mut::<Inside>().0 = None;
        app.update();
        assert_eq!(app.world().resource::<Money>().0, 1000 - SWAT_FINE);
        assert!(app.world().resource::<Active>().0.is_none());
    }
}
