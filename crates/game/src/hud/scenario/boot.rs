//! Scénarios du coffre et du butin (`trunk:N`).

use avian3d::prelude::Position;
use bevy::prelude::*;

use super::{SETUP, Script};
use crate::combat::guns::Equipped;
use crate::combat::rules::WEAPONS;
use crate::core::{Health, MapData, Money, Parked, Player, Vehicle, WantedLevel};
use crate::input::{Action, Axes};
use crate::mission::Haul;
use crate::player::OrbitCamera;
use crate::player::trunk::Trunk;
use crate::session::estate::Gear;

pub(super) const TRUNK_LENGTH: f32 = 26.0;

/// `trunk:N` : N = 0 : derrière une voiture à lui, avec toutes les armes, il échange deux armes
/// longues ; 1 : il court avec le butin d'une banque, la police le perd, l'argent est à lui ; 2 : il
/// est abattu avant.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn trunk(
    (script, map): (Res<Script>, Res<MapData>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut axes: ResMut<Axes>,
    mut cam: ResMut<OrbitCamera>,
    (mut boot, mut haul): (ResMut<Trunk>, ResMut<Haul>),
    (mut gear, mut equipped, mut wanted): (ResMut<Gear>, ResMut<Equipped>, ResMut<WantedLevel>),
    money: Res<Money>,
    mut player: Single<(&Transform, &mut Position, &mut Health), With<Player>>,
    cars: Query<(Entity, &Transform, Has<Parked>), (With<Vehicle>, Without<Player>)>,
    mut last: Local<Option<f32>>,
) {
    if script.name != "trunk" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let now = |at: f32| t >= at && before.is_none_or(|b| b < at);
    let used = [
        Action::Garage,
        Action::MoveDown,
        Action::MoveUp,
        Action::Confirm,
        Action::Sprint,
        Action::Slot3,
        Action::Slot5,
    ];
    let mut tap = |action: Action, times: &[f32]| {
        if times.iter().any(|&at| now(at)) {
            keys.press(action);
        } else if !(action == Action::Sprint && t < 14.0) {
            keys.release(action);
        }
    };
    let me = player.0.translation.xz();
    if script.stars == 0 {
        if now(0.0) {
            gear.arms = (1 << WEAPONS.len()) - 1;
            gear.ammo = [60; 8];
            equipped.0 = None;
            let rear = |tf: &Transform| (tf.translation + tf.rotation * Vec3::Z * 3.0).xz();
            let free = |e: Entity, at: Vec2| {
                cars.iter()
                    .all(|(o, tf, _)| o == e || tf.translation.xz().distance(at) > 3.4)
                    && crate::map::is_playable(&map, at.into(), 0.5)
            };
            let car = cars
                .iter()
                .filter(|(.., parked)| *parked)
                .map(|(e, tf, _)| (e, rear(tf), tf.translation.xz()))
                .filter(|(e, at, _)| free(*e, *at))
                .min_by(|a, b| a.1.distance(me).total_cmp(&b.1.distance(me)));
            if let Some((e, at, middle)) = car {
                boot.car = Some(e);
                (player.1.0.x, player.1.0.z) = (at.x, at.y);
                let to = middle - at;
                (cam.yaw, cam.pitch) = ((-to.x).atan2(-to.y) + 0.5, 0.2);
            }
        }
        // Ouvre ; veut une troisième arme longue (refusée) ; range le fusil de précision, prend le
        // fusil à pompe ; ferme et le sort. Le fusil d'assaut, resté au coffre, ne sort pas.
        tap(Action::Garage, &[4.0, 16.0]);
        tap(Action::MoveDown, &[7.0, 7.5, 8.0]);
        tap(Action::MoveUp, &[10.0, 11.0]);
        tap(Action::Confirm, &[6.0, 9.0, 13.0]);
        tap(Action::Slot3, &[18.0]);
        tap(Action::Slot5, &[21.0]);
    } else {
        if now(0.0) {
            haul.add(8400);
            wanted.stars = 1;
            wanted.seen_timer = 0.0;
        }
        cam.pitch = 0.15;
        tap(Action::Sprint, &[2.0]);
        axes.movement = if (2.0..14.0).contains(&t) {
            Vec2::Y
        } else {
            Vec2::ZERO
        };
        if script.stars == 2 && now(9.0) {
            player.2.hp = 0.0;
        } else if script.stars == 1 && now(12.0) {
            wanted.stars = 0;
        }
    }
    if used.iter().any(|&a| keys.just_pressed(a)) || t as u32 != before.unwrap_or(-1.0) as u32 {
        let of = |f: &dyn Fn(usize) -> bool| {
            (0..WEAPONS.len())
                .filter(|&i| f(i))
                .map(|i| WEAPONS[i].name)
                .collect::<Vec<_>>()
        };
        info!(
            "COFFRE {t:4.1} s : ligne {:?}, sur lui {:?}, au coffre {:?}, en main {:?}, sac {:?}, {} €, étoiles {}",
            boot.line,
            of(&|i| WEAPONS[i].two_handed && gear.carries(i)),
            of(&|i| gear.owns_weapon(i) && !gear.carries(i)),
            equipped.0.map(|i| WEAPONS[i].name),
            haul.carried(),
            money.0,
            wanted.stars,
        );
    }
}
