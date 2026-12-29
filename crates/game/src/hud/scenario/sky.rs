//! Scénario du parachute : `dive:N`.

use avian3d::prelude::Position;
use bevy::prelude::*;

use super::{SETUP, Script};
use crate::airfield::Aircraft;
use crate::core::{EnterVehicleRequest, Health, MapData, Player};
use crate::input::{Action, Axes};
use crate::player::skydive::Skydive;
use crate::player::{HEIGHT, OrbitCamera};

pub(super) const DIVE_LENGTH: f32 = 46.0;
/// Il monte dans l'avion, saute, puis ouvre (s).
const LEAVE: f32 = 6.0;
const OPEN: f32 = 10.5;

/// `dive:N` : N = 0 : il saute d'un avion au-dessus de la ville, ouvre et se pose ; 1 : du haut d'un
/// toit, il marche jusqu'au bord et ouvre aussitôt ; 2 : sans ouvrir.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn dive(
    (script, map): (Res<Script>, Res<MapData>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut axes: ResMut<Axes>,
    mut cam: ResMut<OrbitCamera>,
    mut dive: ResMut<Skydive>,
    mut enter: MessageWriter<EnterVehicleRequest>,
    mut planes: Query<(Entity, &mut Position, &mut Aircraft), Without<Player>>,
    mut player: Single<(&Transform, &mut Position, &Health), With<Player>>,
    mut last: Local<Option<f32>>,
    mut edge: Local<Option<f32>>,
) {
    if script.name != "dive" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let now = |at: f32| t >= at && before.is_none_or(|b| b < at);
    keys.release(Action::Interact);
    keys.release(Action::Jump);
    let me = player.0.translation;
    cam.pitch = 0.35;
    if script.stars == 1 {
        if now(0.0) {
            // Un immeuble de plus de 20 m, le plus proche.
            let roof = map
                .buildings
                .iter()
                .filter(|b| b.wall_h + b.roof_h > 20.0 && b.outer.len() > 3)
                .map(|b| {
                    let n = b.outer.len() as f32;
                    let mid = b.outer.iter().fold(Vec2::ZERO, |s, &p| s + Vec2::from(p)) / n;
                    (mid, b.wall_h + b.roof_h)
                })
                .min_by(|a, b| a.0.distance(me.xz()).total_cmp(&b.0.distance(me.xz())));
            if let Some((at, h)) = roof {
                player.1.0 = Vec3::new(at.x, h + HEIGHT / 2.0, at.y);
                *dive = Skydive::Roof(h);
            }
        }
        if t > 4.0 && matches!(*dive, Skydive::Roof(_)) {
            axes.movement = Vec2::Y;
        }
        if dive.falling() && edge.get_or_insert(t).max(0.0) + 0.3 < t {
            keys.press(Action::Jump);
        }
    } else {
        let plane = planes
            .iter_mut()
            .filter(|p| !p.2.hovers() && p.2.armed())
            .min_by_key(|p| p.0);
        if let Some((plane, mut pos, mut flight)) = plane {
            if now(0.2) {
                enter.write(EnterVehicleRequest { vehicle: plane });
            }
            if now(0.8) {
                pos.0 = Vec3::new(-400.0, 330.0, 60.0);
                flight.in_flight(-std::f32::consts::FRAC_PI_2);
            }
        }
        if t < LEAVE {
            axes.throttle = 0.5;
        }
        if now(LEAVE) {
            keys.press(Action::Interact);
        }
        if now(OPEN) && script.stars == 0 {
            keys.press(Action::Jump);
        }
        if dive.falling() && t > 14.0 {
            // Un virage, puis droit devant en plongeant.
            axes.movement = if t < 20.0 {
                Vec2::new(0.6, 0.0)
            } else {
                Vec2::Y
            };
        }
    }
    if t as u32 != before.unwrap_or(-1.0) as u32 {
        info!(
            "SAUT {:2} s : à {:.1} m, pv {:.0}, {:?}",
            t as u32, me.y, player.2.hp, *dive
        );
    }
}
