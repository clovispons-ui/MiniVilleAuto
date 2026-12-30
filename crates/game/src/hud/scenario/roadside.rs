//! Scénarios des scènes au bord de la route : `breakdown:N` (automobiliste en panne), `busker:N`
//! (musicien de rue), et du stand de tir : `range:N`.

use avian3d::prelude::Position;
use bevy::prelude::*;

use super::{SETUP, Script};
use crate::core::{MapData, Money, Player, PlayerAction, PlayerMode, Vehicle, WantedLevel};
use crate::input::Action;
use crate::interior::range::Range;
use crate::interior::{Inside, VisitRequest, layout::FIRING, layout::RANGE_DOOR, room_point};
use crate::npc::breakdown::Breakdown;
use crate::npc::busker::Busker;
use crate::npc::chat::Speech;
use crate::player::OrbitCamera;
use crate::session::estate::Gear;

pub(super) const LENGTH: f32 = 40.0;
pub(super) const RANGE_LENGTH: f32 = 68.0;

/// L'heure d'une visite : secondes depuis que la scène existe.
#[derive(Default)]
pub(super) struct Visit {
    start: Option<f32>,
    before: f32,
    now: f32,
    second: u32,
}

impl Visit {
    /// `t` : heure du scénario ; `on` : la scène est là. `true` une fois par seconde.
    fn tick(&mut self, t: f32, on: bool) -> bool {
        if on && self.start.is_none() && t > 3.0 {
            (self.start, self.before) = (Some(t), -1.0);
        } else {
            self.before = self.now;
        }
        self.now = self.start.map_or(-1.0, |s| t - s);
        let second = t.max(0.0) as u32;
        std::mem::replace(&mut self.second, second) != second
    }

    /// Vient-on de passer `at` ?
    fn at(&self, at: f32) -> bool {
        self.before < at && self.now >= at
    }
}

/// Regarde `p`, un peu de côté pour que le joueur ne le cache pas.
fn look_at(cam: &mut OrbitCamera, me: Vec2, p: Vec2) {
    let to = p - me;
    if to.length() > 0.3 {
        (cam.yaw, cam.pitch) = ((-to.x).atan2(-to.y) + 0.45, 0.16);
    }
}

/// `breakdown:N` : N = 0 : il répare la voiture ; 1 : il la répare et part avec ; 2 : il essaie de la
/// prendre encore en panne.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn breakdown(
    (script, map, mode): (Res<Script>, Res<MapData>, Res<State<PlayerMode>>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut cam: ResMut<OrbitCamera>,
    mut scene: ResMut<Breakdown>,
    (money, gear, wanted, speech): (Res<Money>, Res<Gear>, Res<WantedLevel>, Res<Speech>),
    mut player: Single<(&Transform, &mut Position), With<Player>>,
    cars: Query<&Transform, (With<Vehicle>, Without<Player>)>,
    (mut visit, mut stolen): (Local<Visit>, Local<bool>),
) {
    if script.name != "breakdown" || !script.ready {
        return;
    }
    let place = scene.place();
    let line = visit.tick(script.t - SETUP, place.is_some());
    if visit.start.is_none() {
        scene.next = scene.next.min(0.5);
    }
    keys.release(Action::Interact);
    let me = player.0.translation.xz();
    let mut go = |p: Vec2| {
        if crate::map::is_playable(&map, p.into(), 0.3) {
            (player.1.0.x, player.1.0.z) = (p.x, p.y);
        }
    };
    if let Some((car, nose, door)) = place
        && let Ok(car) = cars.get(car)
        && *mode.get() == PlayerMode::OnFoot
    {
        let fwd = car.forward().xz().normalize_or(Vec2::NEG_Y);
        let left = car.left().xz().normalize_or(Vec2::X);
        if visit.at(0.0) {
            go(nose + fwd * 6.0 + left * 1.5);
        }
        if visit.at(5.0) {
            go(if script.stars == 2 {
                door + left * 0.6
            } else {
                nose + fwd * 0.8 + left * 0.5
            });
        }
        if visit.at(7.0) {
            keys.press(Action::Interact);
        }
        if script.stars == 1 && scene.repaired() && !*stolen {
            *stolen = true;
            go(door + left * 0.6);
        } else if *stolen {
            keys.press(Action::Interact);
        }
        look_at(&mut cam, me, nose);
    }
    if line {
        info!(
            "PANNE {:2.0} s : {}, à {:.1} m, {:?}, {} €, conduite {}, recherche {}, {:?}",
            script.t - SETUP,
            scene.status(),
            place.map_or(-1.0, |(_, nose, _)| nose.distance(me)),
            mode.get(),
            money.0,
            gear.manners,
            wanted.stars,
            speech.shown().map(|l| l.text).collect::<Vec<_>>(),
        );
    }
}

/// `busker:N` : N = 0 : il écoute et laisse deux pièces ; 1 : il frappe le musicien et vide l'étui.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn busker(
    (script, map, action, haunts): (
        Res<Script>,
        Res<MapData>,
        Res<PlayerAction>,
        Option<Res<crate::map::Haunts>>,
    ),
    mut keys: ResMut<ButtonInput<Action>>,
    mut cam: ResMut<OrbitCamera>,
    mut scene: ResMut<Busker>,
    (mut money, gear, wanted, speech): (ResMut<Money>, Res<Gear>, Res<WantedLevel>, Res<Speech>),
    mut player: Single<(&Transform, &mut Position), With<Player>>,
    (mut visit, mut moved): (Local<Visit>, Local<bool>),
) {
    if script.name != "busker" || !script.ready {
        return;
    }
    let place = scene.place();
    let line = visit.tick(script.t - SETUP, place.is_some());
    if visit.start.is_none() {
        scene.next = scene.next.min(0.5);
        money.0 = 12;
    }
    for key in [Action::Interact, Action::Melee, Action::View] {
        keys.release(key);
    }
    let me = player.0.translation.xz();
    if line && script.t - SETUP > 1.0 && !*moved {
        // À une rue d'une place : le musicien s'installe hors de vue.
        *moved = true;
        let squares = haunts.as_ref().map_or(&[][..], |h| &h.squares);
        let near = squares
            .iter()
            .min_by(|a, b| a[0].distance(me).total_cmp(&b[0].distance(me)));
        let spot = near
            .into_iter()
            .flat_map(|[at, _]| (0..16).map(|k| *at + Vec2::from_angle(k as f32 * 0.4) * 45.0));
        if let Some(p) = spot
            .into_iter()
            .find(|p| crate::map::is_playable(&map, (*p).into(), 0.5))
        {
            (player.1.0.x, player.1.0.z) = (p.x, p.y);
            let away = p - near.map_or(me, |n| n[0]);
            cam.yaw = (-away.x).atan2(-away.y);
        }
        info!("MUSICIEN : {} places dans la ville", squares.len());
    }
    if let Some((at, face)) = place {
        let mut go = |p: Vec2| {
            if crate::map::is_playable(&map, p.into(), 0.3) {
                (player.1.0.x, player.1.0.z) = (p.x, p.y);
            }
        };
        if visit.at(0.0) {
            go(at + face * 6.0);
        }
        if visit.at(8.0) {
            go(at + face * 2.1 + face.perp() * 0.5);
        }
        if script.stars == 1 {
            if visit.at(12.0) {
                go(at + face * 0.9);
            }
            if [13.0, 14.0, 15.0].into_iter().any(|s| visit.at(s)) {
                keys.press(Action::Melee);
            }
            if visit.at(19.0) {
                go(at + face * 1.6);
            }
            if visit.at(21.0) {
                keys.press(Action::Interact);
            }
        } else if [11.0, 15.0, 19.0].into_iter().any(|s| visit.at(s)) {
            keys.press(Action::Interact); // la troisième fois, il n'a plus de quoi
        }
        look_at(&mut cam, me, at);
        // Pour finir, l'étui et la guitare de près.
        if script.stars == 0 {
            if visit.at(24.0) {
                keys.press(Action::View);
            }
            if visit.now > 24.0 {
                (cam.yaw, cam.pitch) = (cam.yaw - 0.45, if visit.now < 29.0 { 0.75 } else { 0.1 });
            }
        }
    }
    if line {
        info!(
            "MUSICIEN {:2.0} s : {}, à {:.1} m, son {}, {:?}, {} €, conduite {}, recherche {}, {:?}",
            script.t - SETUP,
            scene.status(),
            place.map_or(-1.0, |(at, _)| at.distance(me)),
            scene.playing().is_some(),
            action.pose,
            money.0,
            gear.manners,
            wanted.stars,
            speech.shown().map(|l| l.text).collect::<Vec<_>>(),
        );
    }
}

/// `range:N` : le stand de tir. Il entre à l'armurerie, passe la porte du stand et paie une série.
/// N = 0 : il vise à la première personne ; 1 : à la troisième ; 2 : il ne tire jamais, puis sort.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn range(
    (script, time, inside, stand): (Res<Script>, Res<Time>, Res<Inside>, Res<Range>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut cam: ResMut<OrbitCamera>,
    mut cursor: Single<&mut bevy::window::CursorOptions>,
    (mut money, mut gear, wanted): (ResMut<Money>, ResMut<Gear>, Res<WantedLevel>),
    mut visits: MessageWriter<VisitRequest>,
    mut player: Single<(&Transform, &mut Position), With<Player>>,
    eye: Single<&Transform, (crate::core::MainCamera, Without<Player>)>,
    (mut visit, mut fire): (Local<Visit>, Local<f32>),
) {
    if script.name != "range" || !script.ready {
        return;
    }
    let line = visit.tick(script.t - SETUP, true);
    for key in [Action::Interact, Action::Fire, Action::View, Action::Reload] {
        keys.release(key);
    }
    cursor.grab_mode = bevy::window::CursorGrabMode::Locked;
    let mut stand_at = |p: [f32; 2]| {
        let p = room_point(p);
        (player.1.0.x, player.1.0.z) = (p.x, p.y);
    };
    if visit.at(0.0) {
        money.0 = 100;
        gear.arms |= 1;
        gear.ammo[0] = 30;
        gear.loaded[0] = crate::combat::rules::WEAPONS[0].magazine_size;
        visits.write(VisitRequest {
            place: "armory".to_owned(),
            outside: false,
        });
    }
    if visit.at(3.0) {
        stand_at(RANGE_DOOR);
        cam.yaw = -std::f32::consts::FRAC_PI_2;
    }
    if visit.at(6.0) {
        keys.press(Action::Interact);
    }
    if visit.at(8.0) {
        stand_at(FIRING);
        cam.pitch = 0.05;
    }
    if visit.at(9.0) && script.stars == 0 {
        keys.press(Action::View);
    }
    if visit.at(10.0) {
        keys.press(Action::Interact);
    }
    let shoots = script.stars < 2;
    let playing = stand.run.is_some_and(|r| r.ready <= 0.0);
    if shoots && playing {
        keys.press(Action::Aim);
    } else {
        keys.release(Action::Aim);
    }
    *fire = (*fire - time.delta_secs()).max(0.0);
    if shoots && gear.loaded[0] == 0 {
        keys.press(Action::Reload);
    } else if shoots && let Some(mark) = stand.mark() {
        // La caméra tourne vers la cible, puis il tire quand la croix est dessus.
        let to = mark - eye.translation;
        let yaw = (-to.x).atan2(-to.z);
        let pitch = (-to.y).atan2(to.xz().length());
        (cam.yaw, cam.pitch) = (yaw, pitch);
        let aimed = eye.forward().angle_between(to) < 0.02;
        if aimed && *fire <= 0.0 {
            *fire = 0.5;
            keys.press(Action::Fire);
        }
    }
    if visit.at(64.0) {
        stand_at([0.0, 13.0]);
    }
    if visit.at(65.0) {
        keys.press(Action::Interact);
    }
    if line {
        let run = stand.run.map(|r| {
            let up: Vec<_> = r
                .rails
                .iter()
                .map(|f| f.map_or(0.0, |f| f.shown()))
                .collect();
            (r.left(), r.points, r.hits, r.shots, up)
        });
        info!(
            "STAND {:2.0} s : {:?}, {run:?}, résultat {:?}, {} balles, {} €, recherche {}",
            script.t - SETUP,
            inside.0.map(|p| p.kind),
            stand.score,
            gear.ammo[0],
            money.0,
            wanted.stars,
        );
    }
}
