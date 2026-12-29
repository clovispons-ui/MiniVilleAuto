//! Braquage de magasin (P45). Dans un commerce, arme en main, vise le comptoir (clic droit) :
//! la caisse se remplit sur un chrono, l'alarme sonne au bout d'un délai aléatoire et la police
//! se met en route : le HUD compte les secondes avant son arrivée. Traîner ajoute des étoiles. Le
//! butin est à toi quand tu ressors, par la porte ou par la sortie de service ; un commerce braqué
//! reste « vide » quelques minutes. Règles : `rules`.

use bevy::audio::Volume;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};

use super::rules::{AIM_HOLD, COOLDOWN_SECS, Heist, POLICE_DELAY};
use crate::combat::guns::Equipped;
use crate::core::{
    AppState, GameRng, GameSet, Health, Money, Player, PlayerAction, PlayerMode, WantedLevel,
};
use crate::interior::Inside;
use crate::interior::layout::COUNTER_RANGE;
use crate::police::Dispatch;
use crate::session::estate::Gear;
use crate::session::{SaveNow, save::MAX_MONEY};

/// On peut braquer depuis un peu plus loin que la zone d'achat (m).
const REACH: f32 = COUNTER_RANGE + 1.0;
const RESULT_SECS: f32 = 5.0;
const ALARM_VOLUME: f32 = 0.7;

/// Le braquage en cours : l'état pur, le commerce (clé = devant sa porte) et son nom.
#[derive(Resource, Default)]
pub struct Active(Option<Running>);

struct Running {
    heist: Heist,
    key: [i32; 2],
    label: &'static str,
}

/// Commerces récemment braqués : clé et temps restant avant qu'ils aient de l'argent à nouveau.
#[derive(Resource, Default)]
struct Robbed(Vec<([i32; 2], f32)>);

/// Temps passé à viser le comptoir, et dernier résultat à afficher.
#[derive(Resource, Default)]
struct Hud {
    aim: f32,
    result: Option<(String, f32)>,
}

#[derive(Component)]
struct HeistText;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Active>()
        .init_resource::<Robbed>()
        .init_resource::<Hud>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            (start_heist, run_heist)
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
    mut robbed: ResMut<Robbed>,
) {
    *robbed = Robbed::default(); // une nouvelle partie retrouve des caisses pleines
    *active = Active::default();
    *hud = Hud::default();
    commands.spawn((
        Name::new("Texte de braquage"),
        HeistText,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(20),
        Node {
            position_type: PositionType::Absolute,
            top: percent(19), // sous un objectif de mission de deux lignes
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

/// Raise le niveau de recherche à `stars` au moins (jamais plus bas).
fn raise(wanted: &mut WantedLevel, stars: u8) {
    if stars > wanted.stars {
        wanted.stars = stars;
        wanted.seen_timer = 0.0;
    }
}

/// Dans un commerce, arme chargée en main, on vise le comptoir assez longtemps : début.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn start_heist(
    time: Res<Time>,
    inside: Res<Inside>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    equipped: Res<Equipped>,
    gear: Res<Gear>,
    robbed: Res<Robbed>,
    cursor: Single<&CursorOptions>,
    player: Single<&Transform, With<Player>>,
    mut rng: ResMut<GameRng>,
    mut active: ResMut<Active>,
    mut hud: ResMut<Hud>,
) {
    let armed = equipped
        .0
        .is_some_and(|w| gear.owns_weapon(w) && gear.ammo[w] > 0);
    let Some(p) = inside.0 else {
        hud.aim = 0.0;
        return;
    };
    let at_counter = crate::interior::counter_world()
        .distance(Vec2::new(player.translation.x, player.translation.z))
        <= REACH;
    let key = key_of(p.return_pos);
    let ready = active.0.is_none()
        && p.kind == crate::interior::layout::Kind::Shop
        && armed
        && at_counter
        && *mode.get() == PlayerMode::OnFoot
        && action.aiming
        && cursor.grab_mode == CursorGrabMode::Locked;
    if !ready {
        hud.aim = 0.0;
        return;
    }
    if robbed.0.iter().any(|(k, _)| *k == key) {
        hud.result = Some(("La caisse est vide, reviens plus tard".to_owned(), 0.5));
        hud.aim = 0.0;
        return;
    }
    hud.aim += time.delta_secs();
    if hud.aim >= AIM_HOLD {
        hud.aim = 0.0;
        active.0 = Some(Running {
            heist: Heist::new(p.stock, rng.next_f32()),
            key,
            label: p.label,
        });
        info!("braquage : {}", p.label);
    }
}

/// Fait avancer le braquage : alarme, étoiles, puis butin quand on ressort.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run_heist(
    mut commands: Commands,
    time: Res<Time>,
    inside: Res<Inside>,
    mut active: ResMut<Active>,
    mut robbed: ResMut<Robbed>,
    mut hud: ResMut<Hud>,
    mut wanted: ResMut<WantedLevel>,
    mut dispatch: ResMut<Dispatch>,
    mut money: ResMut<Money>,
    mut save: MessageWriter<SaveNow>,
    player: Single<&Health, With<Player>>,
    assets: Res<AssetServer>,
) {
    let dt = time.delta_secs();
    for (_, left) in &mut robbed.0 {
        *left -= dt;
    }
    robbed.0.retain(|(_, left)| *left > 0.0);
    if let Some((_, left)) = &mut hud.result {
        *left -= dt;
    }
    if hud.result.as_ref().is_some_and(|(_, left)| *left <= 0.0) {
        hud.result = None;
    }
    let Some(run) = &mut active.0 else { return };
    if player.hp <= 0.0 {
        // Abattu : pas de butin, et la boutique ne se braque pas deux fois de suite.
        robbed.0.push((run.key, COOLDOWN_SECS));
        active.0 = None;
        return;
    }
    if run.heist.step(dt) {
        commands.spawn((
            AudioPlayer::new(assets.load("sounds/car_alarm.ogg")),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(ALARM_VOLUME)),
        ));
        dispatch.call(wanted.stars, POLICE_DELAY);
        info!("braquage : l'alarme sonne");
    }
    if inside.0.is_some() {
        if run.heist.alarmed {
            raise(&mut wanted, run.heist.stars());
            wanted.seen_timer = 0.0; // la police sait qu'il est dedans : rien ne s'efface
        }
        return;
    }
    // Sorti du commerce : le caissier appelle la police si l'alarme n'a pas encore sonné.
    let loot = run.heist.loot();
    if !run.heist.alarmed {
        dispatch.call(wanted.stars, POLICE_DELAY);
    }
    raise(&mut wanted, run.heist.stars());
    money.0 = money.0.saturating_add(loot).min(MAX_MONEY);
    robbed.0.push((run.key, COOLDOWN_SECS));
    hud.result = Some((
        format!(
            "Braquage {} : {} € en {:.0} s",
            run.label,
            crate::session::logic::format_money(loot),
            run.heist.t
        ),
        RESULT_SECS,
    ));
    info!("braquage terminé : {loot} € en {:.0} s", run.heist.t);
    save.write(SaveNow);
    active.0 = None;
}

fn update_text(active: Res<Active>, hud: Res<Hud>, mut text: Single<&mut Text, With<HeistText>>) {
    let s = if let Some(run) = &active.0 {
        let h = &run.heist;
        let line = if h.empty() {
            format!(
                "CAISSE VIDE · {} € · FUIS !",
                crate::session::logic::format_money(h.loot())
            )
        } else if h.alarmed {
            format!(
                "ALARME ! BUTIN {} €",
                crate::session::logic::format_money(h.loot())
            )
        } else {
            format!(
                "BRAQUAGE · BUTIN {} €",
                crate::session::logic::format_money(h.loot())
            )
        };
        match h.police_in() {
            Some(s) if s > 0.0 => format!("{line}\nPOLICE DANS {} s", s.ceil()),
            Some(_) => format!("{line}\nLA POLICE EST LÀ"),
            None => line,
        }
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
    use crate::interior::layout::Kind;
    use crate::interior::shop::Stock;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn world() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<bevy::audio::AudioSource>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                500,
            )))
            .insert_resource(State::new(PlayerMode::OnFoot))
            .insert_resource(Inside(Some(Presence {
                kind: Kind::Shop,
                return_pos: Vec2::new(10.0, 20.0),
                return_dir: Vec2::Y,
                label: "ÉPICERIE",
                stock: Some(Stock::General),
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
            .insert_resource(GameRng(XorShift64::new(7)))
            .init_resource::<Active>()
            .init_resource::<Robbed>()
            .init_resource::<Hud>()
            .init_resource::<WantedLevel>()
            .init_resource::<Dispatch>()
            .insert_resource(Money(100))
            .add_message::<SaveNow>()
            .add_systems(Update, (start_heist, run_heist).chain());
        let at = crate::interior::counter_world();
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

    /// Viser le comptoir lance le braquage, l'alarme met des étoiles, sortir verse le butin, et le
    /// commerce braqué ne peut pas l'être tout de suite à nouveau.
    #[test]
    fn aiming_at_the_counter_starts_a_heist_that_pays_on_exit() {
        let mut app = world();
        // Le temps virtuel avance d'au plus 0,25 s par image.
        for _ in 0..6 {
            app.update();
        }
        assert!(
            app.world().resource::<Active>().0.is_some(),
            "braquage lancé"
        );
        // 30 s plus tard : alarme sonnée, une étoile, police en route, butin plein.
        for _ in 0..130 {
            app.update();
        }
        assert!(app.world().resource::<WantedLevel>().stars >= 1);
        assert!(
            app.world().resource::<Dispatch>().waiting(),
            "police en route"
        );
        let loot = app
            .world()
            .resource::<Active>()
            .0
            .as_ref()
            .expect("en cours")
            .heist
            .loot();
        assert!(loot >= 500, "butin : {loot}");
        // On sort : l'argent arrive.
        app.world_mut().resource_mut::<Inside>().0 = None;
        app.update();
        assert!(app.world().resource::<Active>().0.is_none());
        assert_eq!(app.world().resource::<Money>().0, 100 + loot);
        assert_eq!(app.world().resource::<Robbed>().0.len(), 1);
    }

    #[test]
    fn no_heist_without_ammo_or_when_not_aiming() {
        let mut app = world();
        app.world_mut().resource_mut::<Gear>().ammo[0] = 0;
        for _ in 0..4 {
            app.update();
        }
        assert!(
            app.world().resource::<Active>().0.is_none(),
            "sans munitions"
        );
        app.world_mut().resource_mut::<Gear>().ammo[0] = 5;
        app.world_mut().resource_mut::<PlayerAction>().aiming = false;
        for _ in 0..4 {
            app.update();
        }
        assert!(app.world().resource::<Active>().0.is_none(), "sans viser");
    }
}
