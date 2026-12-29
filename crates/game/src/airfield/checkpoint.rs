//! Contrôle de sûreté de l'aérogare (hors plan) : les portiques sonnent vraiment.
//!
//! - Passer un portique sans arme : voyant vert. Avec une arme sur soi, même rangée : alarme, et
//!   quelques secondes pour revenir en arrière ou la laisser à la consigne ;
//! - passer par la sortie à contresens, ou se promener l'arme à la main : même sommation ;
//! - la sommation ignorée : deux étoiles, et les agents armés de l'aérogare tirent ;
//! - la consigne garde les armes (rien n'est perdu) et les rend au même endroit. Quitter
//!   l'aéroport les rend aussi.
//!
//! La règle (`Watch::step`) est pure et testée ; le reste branche les voyants, les bacs et le son.

use std::time::Duration;

use bevy::audio::{Pitch, Volume};
use bevy::prelude::*;

use super::terminal::{self, HX, HZ, LOCKER, PORTAL_Z, PORTALS, SECURITY, SPLIT_Z, WAY_OUT};
use crate::combat::guns::Equipped;
use crate::core::{AppState, GameSet, Player, PlayerBusted, WantedLevel};
use crate::input::{Action, feedback::Notice};
use crate::interior::{InteractSet, Prompt};
use crate::npc::extras::Stage;
use crate::player::HEIGHT;
use crate::session::estate::Gear;

/// Temps (s) laissé pour obéir, selon la faute.
const WEAPON_SECS: f32 = 9.0;
const WRONG_WAY_SECS: f32 = 7.0;
const DRAWN_SECS: f32 = 5.0;
/// Étoiles quand la sommation est ignorée.
const RAID_STARS: u8 = 2;
/// L'arme à la main se voit à cette distance (m) du contrôle, dans le hall.
const EYES: f32 = 22.0;
/// L'alerte retombe après ce temps (s) hors de l'aérogare.
const CALM_SECS: f32 = 20.0;
/// Distance (m) à la consigne pour s'en servir.
const LOCKER_REACH: f32 = 2.0;
/// Plus loin que ça (m) de l'aérogare, la consigne rend tout.
const FAR: f32 = 140.0;
/// Le voyant d'un portique reste allumé ce temps (s) après un passage.
const LIGHT_SECS: f32 = 2.5;
/// Vitesse des bacs (m/s) et longueur du tapis (m).
const TRAY_SPEED: f32 = 0.35;
pub(super) const TRAY_RUN: f32 = 7.6;

/// Pourquoi on rappelle le joueur à l'ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    Weapon,
    WrongWay,
    Drawn,
}

impl Why {
    fn secs(self) -> f32 {
        match self {
            Why::Weapon => WEAPON_SECS,
            Why::WrongWay => WRONG_WAY_SECS,
            Why::Drawn => DRAWN_SECS,
        }
    }

    fn text(self) -> &'static str {
        match self {
            Why::Weapon => "ARME DÉTECTÉE : RESSORS DU CONTRÔLE OU LAISSE-LA À LA CONSIGNE",
            Why::WrongWay => "SENS INTERDIT : FAIS DEMI-TOUR ET PASSE PAR LE CONTRÔLE",
            Why::Drawn => "SÛRETÉ : RANGE TON ARME !",
        }
    }
}

/// De quel côté du contrôle est le joueur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Hall,
    Airside,
}

/// Ce que le contrôle voit à une image donnée.
#[derive(Debug, Clone, Copy)]
struct Sight {
    /// Place dans le repère de l'aérogare, et à l'étage ou non.
    at: Vec2,
    upstairs: bool,
    /// Une arme sur lui, rangée ou non ; et à la main.
    armed: bool,
    drawn: bool,
}

/// Ce qui vient de se passer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    /// Portique franchi : rang, et sonnerie ou non.
    Gate(usize, bool),
    Order(Why),
    Obeyed,
    Raid,
}

/// Mémoire du contrôle.
#[derive(Resource, Debug, Default, Clone, Copy)]
struct Watch {
    side: Option<Side>,
    order: Option<(Why, f32)>,
    hostile: bool,
    outside: f32,
}

/// Côté où l'on est ; `None` : hors de l'aérogare.
fn side_of(s: &Sight) -> Option<Side> {
    if s.at.x.abs() > HX || s.at.y.abs() > HZ + 6.0 {
        return None;
    }
    if s.upstairs {
        return Some(Side::Airside);
    }
    let within = |[a, b]: [f32; 2]| (a..=b).contains(&s.at.x);
    let line = if within(SECURITY) { PORTAL_Z } else { SPLIT_Z };
    Some(if s.at.y > line {
        Side::Hall
    } else {
        Side::Airside
    })
}

impl Watch {
    /// Avance de `dt` secondes. Le franchissement d'un portique passe avant la sommation qu'il
    /// déclenche : elle part à l'image suivante, `side` étant déjà à jour.
    fn step(&mut self, dt: f32, s: &Sight) -> [Option<Event>; 2] {
        let now = side_of(s);
        let before = std::mem::replace(&mut self.side, now);
        if self.hostile {
            self.outside = if now.is_some() {
                0.0
            } else {
                self.outside + dt
            };
            if self.outside > CALM_SECS {
                *self = Self::default();
            }
            return [None, None];
        }
        let mut out = [None, None];
        if (before, now) == (Some(Side::Hall), Some(Side::Airside)) {
            if (WAY_OUT[0]..=WAY_OUT[1]).contains(&s.at.x) {
                self.order = Some((Why::WrongWay, WRONG_WAY_SECS));
                out[1] = Some(Event::Order(Why::WrongWay));
            } else if (SECURITY[0]..=SECURITY[1]).contains(&s.at.x) {
                out[0] = Some(Event::Gate(portal_at(s.at.x), s.armed));
                if s.armed {
                    self.order = Some((Why::Weapon, WEAPON_SECS));
                    out[1] = Some(Event::Order(Why::Weapon));
                }
            }
            if out[1].is_some() {
                return out;
            }
        }
        let seen = match now {
            Some(Side::Airside) => true,
            Some(Side::Hall) => {
                let mid = Vec2::new((SECURITY[0] + SECURITY[1]) / 2.0, PORTAL_Z);
                s.at.distance(mid) < EYES
            }
            None => false,
        };
        let Some((why, left)) = self.order else {
            if s.drawn && seen {
                self.order = Some((Why::Drawn, DRAWN_SECS));
                out[1] = Some(Event::Order(Why::Drawn));
            }
            return out;
        };
        let obeyed = match why {
            Why::Weapon => now != Some(Side::Airside) || !s.armed,
            Why::WrongWay => now != Some(Side::Airside),
            Why::Drawn => !s.drawn || !seen,
        };
        if obeyed {
            self.order = None;
            out[1] = Some(Event::Obeyed);
        } else if left <= dt {
            self.order = None;
            self.hostile = true;
            self.outside = 0.0;
            out[1] = Some(Event::Raid);
        } else {
            self.order = Some((why, left - dt));
        }
        out
    }
}

/// Le portique le plus proche de `x`.
fn portal_at(x: f32) -> usize {
    let far = |i: &usize| (PORTALS[*i] - x).abs();
    (0..PORTALS.len())
        .min_by(|a, b| far(a).total_cmp(&far(b)))
        .unwrap_or(0)
}

/// Les armes du joueur sont à la consigne : il les garde dans son inventaire, mais ne peut pas
/// les sortir.
#[derive(Resource, Debug, Default)]
pub(crate) struct Deposit(pub bool);

/// Voyant d'un portique : rang, et couleur allumée quand ça sonne.
#[derive(Component)]
pub(super) struct PortalLight {
    pub portal: usize,
    pub alarm: bool,
}

/// Dernier passage à chaque portique : temps restant (s) et sonnerie.
#[derive(Resource, Default)]
struct Lights([(f32, bool); PORTALS.len()]);

/// Bac sur le tapis du portique, à `at` m du début.
#[derive(Component)]
pub(super) struct Tray {
    pub portal: usize,
    pub at: f32,
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Watch>()
        .init_resource::<Deposit>()
        .init_resource::<Lights>()
        .add_systems(OnEnter(AppState::Playing), reset)
        .add_systems(
            Update,
            use_locker
                .in_set(GameSet::Input)
                .after(InteractSet)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            // L'arme est rangée avant de pouvoir tirer.
            (hold_weapons.before(crate::combat::guns::ShootingSet), watch)
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (shine, roll_trays)
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

fn reset(mut watch: ResMut<Watch>, mut deposit: ResMut<Deposit>) {
    *watch = Watch::default();
    *deposit = Deposit::default();
}

/// Place du joueur dans le repère de l'aérogare, et hauteur de ses pieds.
fn local(player: &Transform) -> Option<(Vec2, f32)> {
    let p = super::profile()?;
    let mid = Vec2::from(p.at(terminal::CENTER));
    let at = player.translation.xz() - mid;
    Some((at, player.translation.y - HEIGHT / 2.0))
}

/// E devant la consigne : déposer ou reprendre ses armes.
fn use_locker(
    mut keys: ResMut<ButtonInput<Action>>,
    player: Single<&Transform, With<Player>>,
    gear: Res<Gear>,
    wanted: Res<WantedLevel>,
    mut deposit: ResMut<Deposit>,
    mut prompt: ResMut<Prompt>,
    mut notices: MessageWriter<Notice>,
    mut busted: MessageReader<PlayerBusted>,
) {
    let Some((at, feet)) = local(&player) else {
        return;
    };
    if deposit.0 && (at.length() > FAR + HX || busted.read().count() > 0) {
        deposit.0 = false;
        notices.write(Notice("LA CONSIGNE T'A RENDU TES ARMES".into()));
        return;
    }
    if feet > 1.0 || at.distance(Vec2::from(LOCKER)) > LOCKER_REACH {
        return;
    }
    if !deposit.0 && (gear.arms == 0 || wanted.stars > 0) {
        return;
    }
    let text = if deposit.0 {
        "E : reprendre tes armes"
    } else {
        "E : laisser tes armes à la consigne"
    };
    prompt.invite(text);
    if keys.just_pressed(Action::Interact) {
        keys.clear_just_pressed(Action::Interact);
        deposit.0 = !deposit.0;
        let text = if deposit.0 {
            "ARMES À LA CONSIGNE : TU PEUX PASSER LE CONTRÔLE"
        } else {
            "ARMES REPRISES"
        };
        notices.write(Notice(text.into()));
    }
}

/// Armes à la consigne : les mains restent vides.
fn hold_weapons(
    deposit: Res<Deposit>,
    mut equipped: ResMut<Equipped>,
    mut notices: MessageWriter<Notice>,
) {
    if deposit.0 && equipped.0.is_some() {
        equipped.0 = None;
        notices.write(Notice("TES ARMES SONT À LA CONSIGNE".into()));
    }
}

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn watch(
    mut commands: Commands,
    time: Res<Time>,
    player: Single<&Transform, With<Player>>,
    mode: Res<State<crate::core::PlayerMode>>,
    (gear, equipped, deposit): (Res<Gear>, Res<Equipped>, Res<Deposit>),
    mut watch: ResMut<Watch>,
    mut lights: ResMut<Lights>,
    mut wanted: ResMut<WantedLevel>,
    mut stages: Query<&mut Stage, With<terminal::Staffed>>,
    mut busted: MessageReader<PlayerBusted>,
    mut pitches: ResMut<Assets<Pitch>>,
    mut notices: MessageWriter<Notice>,
) {
    let dt = time.delta_secs();
    for light in &mut lights.0 {
        light.0 = (light.0 - dt).max(0.0);
    }
    // Arrêté : l'affaire est close, avant même qu'il ne soit emmené hors de l'aérogare.
    if busted.read().count() > 0 {
        *watch = Watch::default();
        return;
    }
    let Some((at, feet)) = local(&player) else {
        return;
    };
    if *mode.get() != crate::core::PlayerMode::OnFoot || feet > 8.0 {
        // En fuite dans un véhicule, il est dehors : l'alerte retombe comme à pied.
        if watch.hostile {
            watch.outside += dt;
            if watch.outside > CALM_SECS {
                *watch = Watch::default();
            }
        }
        watch.side = None;
        watch.order = None;
        return;
    }
    let sight = Sight {
        at,
        upstairs: feet > super::levels::UPPER,
        armed: gear.arms != 0 && !deposit.0,
        drawn: equipped.0.is_some(),
    };
    if watch.hostile && side_of(&sight).is_some() {
        if wanted.stars < RAID_STARS {
            *wanted = WantedLevel {
                stars: RAID_STARS,
                ..default()
            };
        }
        for mut stage in &mut stages {
            stage.provoke();
        }
    }
    if wanted.stars > 0 && !watch.hostile {
        watch.side = side_of(&sight); // la police s'occupe déjà de lui
        watch.order = None;
        return;
    }
    let mut beep = |hz: f32, secs: f32, volume: f32| {
        commands.spawn((
            Name::new("Portique"),
            AudioPlayer(pitches.add(Pitch::new(hz, Duration::from_secs_f32(secs)))),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume)),
        ));
    };
    for event in watch.step(dt, &sight).into_iter().flatten() {
        match event {
            Event::Gate(i, alarm) => {
                lights.0[i] = (LIGHT_SECS, alarm);
                if alarm {
                    beep(1450.0, 0.9, 0.10);
                    beep(1810.0, 0.9, 0.08);
                } else {
                    beep(880.0, 0.12, 0.05);
                }
            }
            Event::Order(why) => {
                info!("contrôle de sûreté : {why:?}, {} s", why.secs());
                notices.write(Notice(why.text().into()));
            }
            Event::Obeyed => {
                notices.write(Notice("SÛRETÉ : MERCI, CIRCULEZ".into()));
            }
            Event::Raid => {
                info!("contrôle de sûreté : alerte");
                beep(620.0, 1.6, 0.12);
                notices.write(Notice("ALERTE SÛRETÉ : LA POLICE INTERVIENT".into()));
            }
        }
    }
}

/// Vert au repos ; rouge ou vert franc quelques secondes après un passage.
fn shine(lights: Res<Lights>, mut all: Query<(&PortalLight, &mut Visibility)>) {
    for (light, mut vis) in &mut all {
        let (left, alarm) = lights.0[light.portal];
        let red = left > 0.0 && alarm;
        vis.set_if_neq(if light.alarm == red {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// Place d'un bac dans le repère de l'aérogare : du hall vers les pistes, à travers l'appareil.
pub(super) fn tray_at(portal: usize, at: f32) -> Vec3 {
    let z = PORTAL_Z + TRAY_RUN / 2.0 - at.rem_euclid(TRAY_RUN);
    Vec3::new(PORTALS[portal] - 2.6, 0.78, z)
}

fn roll_trays(time: Res<Time>, mut trays: Query<(&mut Tray, &mut Transform)>) {
    for (mut tray, mut tf) in &mut trays {
        tray.at = (tray.at + TRAY_SPEED * time.delta_secs()).rem_euclid(TRAY_RUN);
        tf.translation = tray_at(tray.portal, tray.at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.05;

    fn sight(x: f32, z: f32, armed: bool, drawn: bool) -> Sight {
        Sight {
            at: Vec2::new(x, z),
            upstairs: false,
            armed,
            drawn,
        }
    }

    /// Avance vers les pistes par le portique `i` et rend les évènements.
    fn pass(w: &mut Watch, x: f32, armed: bool) -> Vec<Event> {
        let mut all = Vec::new();
        for k in 0..40 {
            let z = 4.0 - k as f32 * 0.2;
            all.extend(w.step(DT, &sight(x, z, armed, false)).into_iter().flatten());
        }
        all
    }

    #[test]
    fn an_empty_handed_traveller_goes_through() {
        for (i, x) in PORTALS.into_iter().enumerate() {
            let mut w = Watch::default();
            assert_eq!(pass(&mut w, x, false), [Event::Gate(i, false)]);
            assert!(w.order.is_none() && !w.hostile);
        }
    }

    #[test]
    fn a_weapon_rings_and_leaves_time_to_go_back() {
        let mut w = Watch::default();
        let events = pass(&mut w, PORTALS[1], true);
        assert_eq!(
            events,
            [Event::Gate(1, true), Event::Order(Why::Weapon)],
            "{events:?}"
        );
        // Il ressort : on le laisse tranquille.
        let back = w.step(DT, &sight(PORTALS[1], 3.0, true, false));
        assert_eq!(back[1], Some(Event::Obeyed));
        assert!(w.order.is_none());
    }

    #[test]
    fn ignoring_the_order_brings_the_police_until_one_leaves() {
        let mut w = Watch::default();
        pass(&mut w, PORTALS[0], true);
        let deep = sight(0.0, -9.0, true, false);
        let raid = (0..400).any(|_| w.step(DT, &deep)[1] == Some(Event::Raid));
        assert!(raid && w.hostile);
        let gone = sight(HX + 50.0, 0.0, true, false);
        for _ in 0..((CALM_SECS / DT) as usize + 5) {
            w.step(DT, &gone);
        }
        assert!(!w.hostile, "l'alerte retombe dehors");
    }

    #[test]
    fn the_exit_is_one_way() {
        let way = (WAY_OUT[0] + WAY_OUT[1]) / 2.0;
        let mut w = Watch::default();
        let events = pass(&mut w, way, false);
        assert_eq!(events, [Event::Order(Why::WrongWay)]);
        // Dans l'autre sens, rien.
        let mut w = Watch::default();
        for k in 0..60 {
            let out = w.step(DT, &sight(way, -4.0 + k as f32 * 0.2, false, false));
            assert_eq!(out, [None, None]);
        }
    }

    #[test]
    fn a_drawn_gun_is_challenged_only_near_the_checkpoint() {
        let mut w = Watch::default();
        assert_eq!(w.step(DT, &sight(100.0, 12.0, true, true)), [None, None]);
        let near = w.step(DT, &sight(-26.0, 10.0, true, true));
        assert_eq!(near[1], Some(Event::Order(Why::Drawn)));
        let put_away = w.step(DT, &sight(-26.0, 10.0, true, false));
        assert_eq!(put_away[1], Some(Event::Obeyed));
        // Hors de l'aérogare, personne ne regarde.
        assert_eq!(side_of(&sight(-26.0, HZ + 20.0, true, true)), None);
    }

    #[test]
    fn upstairs_is_past_the_checkpoint() {
        let mut up = sight(-60.0, 0.0, false, false);
        up.upstairs = true;
        assert_eq!(side_of(&up), Some(Side::Airside));
    }

    #[test]
    fn trays_stay_on_their_belt() {
        for k in 0..100 {
            let p = tray_at(2, k as f32 * 0.31);
            assert!((p.z - PORTAL_Z).abs() <= TRAY_RUN / 2.0 + 1e-3);
            assert!((p.x - (PORTALS[2] - 2.6)).abs() < 1e-4);
        }
    }
}
