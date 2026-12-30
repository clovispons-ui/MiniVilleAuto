//! Retour du jeu vers le téléphone et la manette physique (P54).
//!
//! - L'état (mode, vie, étoiles, vitesse…) part en UDP vers le relais, qui le renvoie au téléphone
//!   dans la réponse à son POST. Au plus un message toutes les 60 ms, au moins un par seconde.
//! - Les vibrations (choc, mort, tir, gros dégâts) partent au téléphone (`navigator.vibrate`,
//!   Android seulement) et à la manette physique (`GamepadRumbleRequest`).
//! - Les messages « Téléphone connecté / déconnecté » arrivent dans le HUD par `Notice`.
//! - Le mode dit au téléphone quels boutons montrer (à pied, voiture, bateau, avion, carte,
//!   comptoir, menu…), et `acts` les boutons d'action du moment (`offers`) : « Entrer · PHARMACIE ».

use std::time::Duration;

use avian3d::prelude::LinearVelocity;
use bevy::input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest};
use bevy::prelude::*;
use serde::Serialize;

use super::offers::{self, Offers, PRIORITY_ALONE, PRIORITY_CAR};
use super::remote::{Link, Remote};
use super::{Action, offers::Offer};
use crate::airfield::{Aircraft, Tank};
use crate::boat::Boat;
use crate::combat::GunShot;
use crate::combat::guns::Equipped;
use crate::combat::rules::WEAPONS;
use crate::combat::{LifeCinematic, rules::LifeOutcome};
use crate::core::{
    AppState, Damage, DrivenBy, Health, Model, Pause, Player, PlayerAction, PlayerMode, Pose,
    Traffic, Vehicle, VehicleCrash, VehicleHealth, WantedLevel,
};
use crate::hud::minimap::{MAP_ASPECT, MapOpen};
use crate::hud::phone::{Phone, choices};
use crate::interior::shop::ShopMenu;
use crate::mission::PhoneInfo;
use crate::player::Cutscene;
use crate::session::estate::Gear;
use crate::vehicle::catalog::SPECS;

/// Délai minimal entre deux états différents, et maximal entre deux états (battement de cœur).
pub const MIN_INTERVAL_S: f32 = 0.06;
pub const MAX_INTERVAL_S: f32 = 1.0;
/// Choc : vibration de 20 ms plus 1 ms par km/h, au plus 140 ms, au-dessus de 8 km/h seulement.
const SHOCK_MIN_KMH: f32 = 8.0;
const SHOCK_BASE_MS: u32 = 20;
const SHOCK_MAX_MS: u32 = 140;
/// Mort : vibre, pause, vibre (ms).
pub const DEATH_PATTERN: [u32; 3] = [180, 70, 180];
/// Un tir.
pub const SHOT_MS: u32 = 12;
/// Un coup de feu parti à moins de ça du joueur (m) est le sien : à pied, la bouche du canon est à
/// un mètre ; aux commandes d'un char ou d'un avion, à six ou sept.
const OWN_SHOT: f32 = 3.0;
const OWN_SHOT_RIDING: f32 = 10.0;
/// Plus de dégâts que ça fait vibrer (PV).
pub const HURT_MIN: f32 = 3.0;
pub const HURT_MS: u32 = 35;
/// Intensité des deux moteurs de la manette physique.
const RUMBLE_STRENGTH: f32 = 0.7;
/// Mot affiché à la mort (même que le bandeau du jeu).
pub const DEAD_WORD: &str = "HORS SERVICE";

/// Message à afficher dans le HUD (connexion du téléphone…).
#[derive(Message, Debug, Clone)]
pub struct Notice(pub String);

/// L'état envoyé au téléphone. Les champs qui ne servent pas au mode sont omis.
#[derive(Serialize, Debug, Clone, PartialEq, Default)]
pub struct PhoneState {
    /// `title`, `menu`, `shop`, `map`, `foot`, `car`, `boat`, `air` ou `dead` (`mode_name`).
    pub mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hp: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hpmax: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stars: Option<u8>,
    /// En voiture : vitesse (km/h).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kmh: Option<u32>,
    /// En voiture : on peut descendre (vitesse assez basse).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit: Option<bool>,
    /// À pied : nom de l'arme et munitions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weapon: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ammo: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reserve: Option<u32>,
    /// À pied : une voiture est à portée.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enter: Option<bool>,
    /// À la mort : le mot affiché.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word: Option<&'static str>,
    /// En vol : un hélicoptère (monter et avancer ne se commandent pas comme en avion).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heli: Option<bool>,
    /// Aux commandes d'un engin armé (char, appareil militaire) : bouton de tir.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guns: Option<bool>,
    /// Carte : largeur / hauteur de l'image, et l'action qui la ferme (`map`, ou `back` quand elle
    /// est ouverte depuis le menu pause).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close: Option<&'static str>,
    /// Boutons proposés par le jeu à cet instant : `[nom d'action, libellé]`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub acts: Vec<(&'static str, String)>,
    /// Téléphone du jeu ouvert : ses choix, `[nom d'action, libellé]`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<(&'static str, String)>,
}

/// Message du jeu au relais : `{"state":{…}}` ou `{"vibrate":[ms,…]}`.
pub fn encode_state(state: &PhoneState) -> String {
    serde_json::json!({ "state": state }).to_string()
}

pub fn encode_vibration(pattern: &[u32]) -> String {
    serde_json::json!({ "vibrate": pattern }).to_string()
}

/// Limiteur de débit : renvoie vrai quand il faut envoyer `payload` à la date `now`.
#[derive(Default)]
pub struct Gate {
    last_at: f32,
    last: String,
}

impl Gate {
    pub fn allow(&mut self, now: f32, payload: &str) -> bool {
        let since = now - self.last_at;
        let changed = payload != self.last;
        if (changed && since >= MIN_INTERVAL_S) || since >= MAX_INTERVAL_S {
            self.last_at = now;
            self.last = payload.to_owned();
            true
        } else {
            false
        }
    }
}

/// Vibration d'un choc de voiture à `kmh` km/h.
pub fn shock_pattern(kmh: f32) -> Option<Vec<u32>> {
    (kmh > SHOCK_MIN_KMH).then(|| vec![(SHOCK_BASE_MS + kmh as u32).min(SHOCK_MAX_MS)])
}

/// Vibration quand le joueur perd `amount` PV.
pub fn hurt_pattern(amount: f32) -> Option<Vec<u32>> {
    (amount > HURT_MIN).then(|| vec![HURT_MS])
}

/// Ce que le joueur pilote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ride {
    Car,
    Boat,
    Air,
}

/// Ce qui décide de la disposition du téléphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Situation {
    pub playing: bool,
    pub paused: bool,
    pub dead: bool,
    /// Comptoir ou carrosserie ouverts.
    pub shop: bool,
    /// Carte entière ouverte (aussi depuis le menu pause).
    pub map: bool,
    pub ride: Option<Ride>,
}

/// Mode annoncé au téléphone. La mort passe avant tout ; la carte avant la pause, pour pouvoir y
/// poser une destination ; la pause avant le comptoir et la conduite.
pub fn mode_name(s: Situation) -> &'static str {
    if !s.playing {
        "title"
    } else if s.dead {
        "dead"
    } else if s.map {
        "map"
    } else if s.paused {
        "menu"
    } else if s.shop {
        "shop"
    } else {
        match s.ride {
            Some(Ride::Car) => "car",
            Some(Ride::Boat) => "boat",
            Some(Ride::Air) => "air",
            None => "foot",
        }
    }
}

/// Un motif de vibration (vibre, pause, vibre…, en ms) en créneaux `(attente en s, durée en s)`
/// pour la manette physique : seuls les rangs pairs vibrent.
pub fn rumble_slots(pattern: &[u32]) -> Vec<(f32, f32)> {
    let mut at = 0.0;
    let mut slots = Vec::new();
    for (i, ms) in pattern.iter().enumerate() {
        let secs = *ms as f32 / 1000.0;
        if i % 2 == 0 && secs > 0.0 {
            slots.push((at, secs));
        }
        at += secs;
    }
    slots
}

/// Vibrations de la manette physique en attente de leur heure.
#[derive(Resource, Default)]
pub struct Haptics {
    queue: Vec<(f32, f32)>,
}

impl Haptics {
    pub fn push(&mut self, pattern: &[u32]) {
        self.queue.extend(rumble_slots(pattern));
    }
}

/// Une vibration : au téléphone (via le relais) et à la manette physique.
fn vibrate(remote: &Remote, haptics: &mut Haptics, pattern: &[u32]) {
    remote.send_to_relay(encode_vibration(pattern).as_bytes());
    haptics.push(pattern);
}

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par évènement du jeu
pub fn vibration_events(
    player: Query<(Entity, &Transform), With<Player>>,
    rides: Query<(&DrivenBy, &LinearVelocity, &Transform), Without<Player>>,
    action: Res<PlayerAction>,
    mut crashes: MessageReader<VehicleCrash>,
    mut damage: MessageReader<Damage>,
    mut shots: MessageReader<GunShot>,
    remote: Res<Remote>,
    mut haptics: ResMut<Haptics>,
    mut was_dead: Local<bool>,
) {
    let Ok((me, body)) = player.single() else {
        return;
    };
    let ride = rides.iter().find(|(d, ..)| d.0 == me);
    // Au volant ou aux commandes, son corps reste là où il est monté.
    let (hand, reach) = ride.map_or((body.translation, OWN_SHOT), |(.., t)| {
        (t.translation, OWN_SHOT_RIDING)
    });
    for crash in crashes.read() {
        let speed = ride.map_or(0.0, |(_, v, _)| v.length());
        if let Some(p) = shock_pattern((speed + crash.dv) * 3.6) {
            vibrate(&remote, &mut haptics, &p);
        }
    }
    for hit in damage.read() {
        if hit.target == me
            && let Some(p) = hurt_pattern(hit.amount)
        {
            vibrate(&remote, &mut haptics, &p);
        }
    }
    // Les tirs des autres passent par le même message : seule son arme vibre.
    for shot in shots.read() {
        if shot.pos.distance(hand) < reach {
            vibrate(&remote, &mut haptics, &[SHOT_MS]);
        }
    }
    let dead = action.pose == Pose::Down;
    if dead && !*was_dead {
        vibrate(&remote, &mut haptics, &DEATH_PATTERN);
    }
    *was_dead = dead;
}

/// Sort les vibrations dont l'heure est venue vers toutes les manettes physiques.
pub fn rumble_pads(
    time: Res<Time<Real>>,
    mut haptics: ResMut<Haptics>,
    pads: Query<Entity, With<Gamepad>>,
    mut out: MessageWriter<GamepadRumbleRequest>,
) {
    let dt = time.delta_secs();
    let mut due = Vec::new();
    haptics.queue.retain_mut(|(wait, len)| {
        *wait -= dt;
        if *wait <= 0.0 {
            due.push(*len);
            false
        } else {
            true
        }
    });
    for secs in due {
        for gamepad in &pads {
            out.write(GamepadRumbleRequest::Add {
                gamepad,
                intensity: GamepadRumbleIntensity {
                    strong_motor: RUMBLE_STRENGTH,
                    weak_motor: RUMBLE_STRENGTH,
                },
                duration: Duration::from_secs_f32(secs),
            });
        }
    }
}

/// Messages du HUD pour la connexion du téléphone.
pub fn link_notices(mut remote: ResMut<Remote>, mut notices: MessageWriter<Notice>) {
    match remote.take_link() {
        Some(Link::Connected) => {
            notices.write(Notice("Téléphone connecté".into()));
        }
        Some(Link::Disconnected) => {
            notices.write(Notice("Téléphone déconnecté".into()));
        }
        None => {}
    }
}

/// Une voiture : entité, position, vitesse, conducteur, voiture du trafic ?, santé, modèle.
type CarRow = (
    Entity,
    &'static Transform,
    &'static LinearVelocity,
    Option<&'static DrivenBy>,
    Has<Traffic>,
    Option<&'static VehicleHealth>,
    Option<&'static Model>,
);

/// Ce qui est lu pour fabriquer l'état envoyé.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Snapshot<'w, 's> {
    app: Res<'w, State<AppState>>,
    pause: Option<Res<'w, State<Pause>>>,
    mode: Res<'w, State<PlayerMode>>,
    action: Res<'w, PlayerAction>,
    life: Res<'w, LifeCinematic>,
    wanted: Res<'w, WantedLevel>,
    equipped: Res<'w, Equipped>,
    gear: Res<'w, Gear>,
    player: Query<'w, 's, (Entity, &'static Health, &'static Transform), With<Player>>,
    cars: Query<'w, 's, CarRow, (With<Vehicle>, Without<crate::traffic::Broken>)>,
    locks: Query<'w, 's, (), With<crate::vehicle::lock::Lock>>,
    aircraft: Query<
        'w,
        's,
        (
            &'static DrivenBy,
            &'static Aircraft,
            &'static LinearVelocity,
        ),
    >,
    boats: Query<'w, 's, (&'static DrivenBy, Option<&'static LinearVelocity>), With<Boat>>,
    tanks: Query<'w, 's, &'static DrivenBy, With<Tank>>,
    map: Option<Res<'w, MapOpen>>,
    shop: Option<Res<'w, ShopMenu>>,
    phone: Option<Res<'w, Phone>>,
    info: Option<Res<'w, PhoneInfo>>,
    cutscene: Option<Res<'w, Cutscene>>,
    offers: Res<'w, Offers>,
}

impl Snapshot<'_, '_> {
    fn state(&self) -> PhoneState {
        let paused = self
            .pause
            .as_ref()
            .is_some_and(|p| *p.get() == Pause::Paused);
        let outcome = self.life.0.outcome();
        let dead = self.action.pose == Pose::Down || outcome.is_some();
        let driving = *self.mode.get() == PlayerMode::Driving;
        let playing = *self.app.get() == AppState::Playing;
        let player = self.player.single().ok();
        let me = player.map(|p| p.0);
        let mine = |d: &DrivenBy| Some(d.0) == me;
        let flying = self.aircraft.iter().find(|a| mine(a.0));
        let sailing = self.boats.iter().find(|b| mine(b.0));
        let ride = driving.then(|| {
            if flying.is_some() {
                Ride::Air
            } else if sailing.is_some() {
                Ride::Boat
            } else {
                Ride::Car
            }
        });
        let map = self.map.as_ref().is_some_and(|m| m.0);
        let situation = Situation {
            playing,
            paused,
            dead,
            shop: self.shop.as_ref().is_some_and(|m| m.open.is_some()),
            map,
            ride,
        };
        let mut s = PhoneState {
            mode: mode_name(situation),
            ..default()
        };
        let Some((_, health, at)) = player.filter(|_| playing) else {
            return s;
        };
        s.hp = Some(health.hp.max(0.0).round() as u32);
        s.hpmax = Some(health.max.round() as u32);
        s.stars = Some(self.wanted.stars);
        if map {
            s.aspect = Some(MAP_ASPECT);
            s.close = Some(if paused { "back" } else { "map" });
        }
        let mut offers: Vec<Offer> = self.offers.list().to_vec();
        if self.cutscene.as_ref().is_some_and(|c| c.playing()) {
            offers.push(Offer {
                action: Action::Confirm,
                priority: PRIORITY_ALONE,
                label: "Passer".into(),
            });
        }
        if self.phone.as_ref().is_some_and(|p| p.open)
            && let Some(info) = &self.info
        {
            s.list = choices(info)
                .into_iter()
                .filter_map(|(slot, text)| Some((slot.phone_name()?, text)))
                .collect();
        }
        if dead {
            s.word = Some(outcome.map(LifeOutcome::word).unwrap_or(DEAD_WORD));
        } else if let (Some(Ride::Air), Some((_, craft, vel))) = (ride, flying) {
            s.kmh = Some((vel.length() * 3.6).round() as u32);
            s.heli = Some(craft.hovers());
            s.guns = Some(craft.armed());
        } else if let (Some(Ride::Boat), Some((_, vel))) = (ride, sailing) {
            s.kmh = Some((vel.map_or(0.0, |v| v.length()) * 3.6).round() as u32);
        } else if driving {
            let own = self.cars.iter().find(|c| c.3.is_some_and(mine));
            let speed = own.map_or(0.0, |c| c.2.length());
            s.kmh = Some((speed * 3.6).round() as u32);
            s.exit = Some(speed < crate::player::EXIT_MAX_SPEED);
            s.guns = Some(self.tanks.iter().any(mine));
        } else {
            let weapon = self.equipped.0.filter(|&i| self.gear.owns_weapon(i));
            s.weapon = Some(weapon.map_or("Mains nues", |i| WEAPONS[i].name));
            s.ammo = weapon
                .filter(|&i| WEAPONS[i].uses_ammo)
                .map(|i| self.gear.loaded[i]);
            s.reserve = weapon
                .filter(|&i| WEAPONS[i].uses_ammo)
                .map(|i| self.gear.ammo[i].saturating_sub(self.gear.loaded[i]));
            let near = crate::player::nearest_enterable(
                at.translation,
                self.cars.iter().map(|c| (c.0, c.1, c.2, c.4, c.5)),
            );
            s.enter = Some(near.is_some());
            if let Some(car) = near.and_then(|e| self.cars.get(e).ok()) {
                offers.push(Offer {
                    action: Action::Interact,
                    priority: PRIORITY_CAR,
                    label: car_label(car.6, self.locks.contains(car.0)),
                });
            }
        }
        s.acts = merged_buttons(offers);
        s
    }
}

/// Libellé du bouton pour monter dans une voiture, ou en forcer la portière.
fn car_label(model: Option<&Model>, locked: bool) -> String {
    let verb = if locked { "Forcer" } else { "Monter" };
    model.and_then(|m| SPECS.get(m.spec)).map_or_else(
        || verb.to_owned(),
        |spec| format!("{verb} · {}", spec.full_name()),
    )
}

/// Les offres des modules, plus celles du téléphone lui-même (voiture, scène), en boutons : une
/// par action, la plus prioritaire.
fn merged_buttons(list: Vec<Offer>) -> Vec<(&'static str, String)> {
    let mut all = Offers::default();
    for o in list {
        all.offer(o.action, o.priority, o.label);
    }
    offers::buttons(all.list())
}

/// Envoie l'état au relais, dans les limites du débit.
pub fn send_state(
    time: Res<Time<Real>>,
    snap: Snapshot,
    remote: Res<Remote>,
    mut gate: Local<Gate>,
) {
    let payload = encode_state(&snap.state());
    if gate.allow(time.elapsed_secs(), &payload) {
        remote.send_to_relay(payload.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_is_compact_json_per_mode() {
        let foot = PhoneState {
            mode: "foot",
            hp: Some(80),
            hpmax: Some(100),
            stars: Some(2),
            weapon: Some("Pistolet"),
            ammo: Some(12),
            enter: Some(true),
            ..default()
        };
        let v: serde_json::Value = serde_json::from_str(&encode_state(&foot)).expect("json");
        assert_eq!(v["state"]["mode"], "foot");
        assert_eq!(v["state"]["ammo"], 12);
        assert!(v["state"].get("kmh").is_none(), "pas de vitesse à pied");
        assert!(v["state"].get("word").is_none());
        let title = encode_state(&PhoneState {
            mode: "title",
            ..default()
        });
        assert_eq!(title, r#"{"state":{"mode":"title"}}"#);
        assert_eq!(
            encode_vibration(&[180, 70, 180]),
            r#"{"vibrate":[180,70,180]}"#
        );
    }

    #[test]
    fn offers_become_buttons_and_lists_go_as_pairs() {
        let state = PhoneState {
            mode: "foot",
            acts: merged_buttons(vec![
                Offer {
                    action: Action::Interact,
                    priority: PRIORITY_CAR,
                    label: "Monter · Berline".into(),
                },
                Offer {
                    action: Action::Interact,
                    priority: offers::PRIORITY_PLACE,
                    label: "Entrer · PHARMACIE".into(),
                },
            ]),
            list: vec![("slot2", "Course de rue".into())],
            ..default()
        };
        let v: serde_json::Value = serde_json::from_str(&encode_state(&state)).expect("json");
        assert_eq!(
            v["state"],
            serde_json::json!({
                "mode": "foot",
                "acts": [["interact", "Entrer · PHARMACIE"]],
                "list": [["slot2", "Course de rue"]]
            }),
            "la porte passe avant la voiture"
        );
        assert_eq!(car_label(None, false), "Monter");
        assert_eq!(car_label(None, true), "Forcer");
    }

    #[test]
    fn gate_limits_rate_and_beats_heart() {
        let mut g = Gate::default();
        assert!(g.allow(1.0, "a"), "premier envoi");
        assert!(!g.allow(1.02, "b"), "trop tôt");
        assert!(g.allow(1.07, "b"), "changé et assez tard");
        assert!(!g.allow(1.5, "b"), "inchangé");
        assert!(
            g.allow(2.08, "b"),
            "battement : une fois par seconde au moins"
        );
    }

    #[test]
    fn vibration_rules() {
        assert_eq!(shock_pattern(8.0), None, "pas au-dessus de 8 km/h");
        assert_eq!(shock_pattern(30.0), Some(vec![50]));
        assert_eq!(shock_pattern(300.0), Some(vec![140]), "plafonné");
        assert_eq!(hurt_pattern(3.0), None);
        assert_eq!(hurt_pattern(10.0), Some(vec![35]));
    }

    #[test]
    fn modes_and_rumble_slots() {
        let play = Situation {
            playing: true,
            ..default()
        };
        assert_eq!(mode_name(Situation::default()), "title");
        assert_eq!(mode_name(play), "foot");
        let ride = |r| Situation {
            ride: Some(r),
            ..play
        };
        assert_eq!(mode_name(ride(Ride::Car)), "car");
        assert_eq!(mode_name(ride(Ride::Boat)), "boat");
        assert_eq!(mode_name(ride(Ride::Air)), "air");
        let paused = Situation {
            paused: true,
            ..ride(Ride::Car)
        };
        assert_eq!(mode_name(paused), "menu");
        assert_eq!(
            mode_name(Situation {
                dead: true,
                ..paused
            }),
            "dead"
        );
        assert_eq!(
            mode_name(Situation {
                map: true,
                ..paused
            }),
            "map",
            "la carte du menu pause se touche aussi"
        );
        assert_eq!(mode_name(Situation { shop: true, ..play }), "shop");
        assert_eq!(
            mode_name(Situation {
                shop: true,
                ..paused
            }),
            "menu",
            "la pause passe devant le comptoir"
        );
        // [180, 70, 180] : vibre à 0 s pendant 0,18 s, puis à 0,25 s pendant 0,18 s.
        let s = rumble_slots(&DEATH_PATTERN);
        assert_eq!(s.len(), 2);
        assert!((s[1].0 - 0.25).abs() < 1e-6 && (s[1].1 - 0.18).abs() < 1e-6);
    }
}
