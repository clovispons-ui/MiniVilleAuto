//! Scénarios du parachute (`dive:N`), de la nage (`swim:N`) et de la pêche (`fish:N`).

use avian3d::prelude::Position;
use bevy::prelude::*;

use super::{SETUP, Script};
use crate::airfield::Aircraft;
use crate::boat::Boat;
use crate::core::{EnterVehicleRequest, Health, MapData, Money, Player};
use crate::input::{Action, Axes};
use crate::player::fishing::{Fishing, KINDS, Stage};
use crate::player::skydive::Skydive;
use crate::player::swim::Swim;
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

pub(super) const SWIM_LENGTH: f32 = 34.0;
/// Il plonge, puis fait demi-tour vers le bord (s).
const PLUNGE: f32 = 1.5;
const BACK: f32 = 13.0;

/// Le bord de quai le plus proche de `me` où l'on tient debout, et la direction de l'eau.
fn quayside(map: &MapData, me: Vec2) -> Option<(Vec2, Vec2)> {
    map.water
        .iter()
        .flat_map(|w| {
            let n = w.outer.len();
            (0..n).map(move |i| (w.outer[i], w.outer[(i + 1) % n]))
        })
        .filter_map(|(a, b)| {
            let (a, b) = (Vec2::from(a), Vec2::from(b));
            let land = (b - a).perp().normalize_or_zero();
            let mid = (a + b) / 2.0;
            let stand = mid + land * 1.3;
            let deep = mid - land * 25.0;
            let ok = a.distance(b) > 3.0
                && crate::map::is_playable(map, stand.into(), 0.5)
                && crate::map::over_river(map, deep.into());
            ok.then_some((stand, -land))
        })
        .min_by(|a, b| a.0.distance(me).total_cmp(&b.0.distance(me)))
}

/// `swim:N` : N = 0 : il plonge d'un quai, nage, crawle, et remonte à terre ; 1 : il se jette d'une
/// vedette au milieu de la rivière, nage autour et remonte à bord.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn swim(
    (script, map): (Res<Script>, Res<MapData>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut axes: ResMut<Axes>,
    mut cam: ResMut<OrbitCamera>,
    swim: Res<Swim>,
    mut enter: MessageWriter<EnterVehicleRequest>,
    boats: Query<(Entity, &Transform, &Boat), Without<Player>>,
    mut player: Single<(&Transform, &mut Position, &Health), With<Player>>,
    mut last: Local<Option<f32>>,
) {
    if script.name != "swim" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let now = |at: f32| t >= at && before.is_none_or(|b| b < at);
    for key in [Action::Interact, Action::Jump, Action::Sprint] {
        keys.release(key);
    }
    let me = player.0.translation;
    cam.pitch = 0.28;
    let boat = boats.iter().filter(|b| b.2.sound()).min_by(|a, b| {
        a.1.translation
            .distance(me)
            .total_cmp(&b.1.translation.distance(me))
    });
    if script.stars == 1 {
        let Some((boat, at, _)) = boat else { return };
        if now(0.0) {
            enter.write(EnterVehicleRequest { vehicle: boat });
        }
        if (0.5..6.0).contains(&t) {
            // Loin du quai, puis à l'arrêt.
            axes.throttle = if t < 3.0 { 0.6 } else { 0.0 };
            axes.steer = -0.8;
            axes.brake = if (3.0..4.6).contains(&t) { 0.6 } else { 0.0 };
        }
        if now(9.0) {
            keys.press(Action::Interact);
        }
        if matches!(*swim, Swim::Afloat(_)) && t > 11.0 {
            let away = (me - at.translation).xz().normalize_or(Vec2::X);
            // Il s'éloigne, puis revient.
            let go = if t < 17.0 { away } else { -away };
            cam.yaw = (-go.x).atan2(-go.y);
            axes.movement = Vec2::Y;
            if t > 19.0 && (t * 2.0) as u32 != ((t - 0.05) * 2.0) as u32 {
                keys.press(Action::Interact);
            }
        }
    } else {
        if now(0.0) {
            let spot = quayside(&map, me.xz());
            if let Some((at, look)) = spot {
                player.1.0 = Vec3::new(at.x, HEIGHT / 2.0, at.y);
                cam.yaw = (-look.x).atan2(-look.y);
            } else {
                warn!("NAGE : aucun quai trouvé");
            }
        }
        if now(PLUNGE) {
            keys.press(Action::Jump);
        }
        if now(BACK) {
            cam.yaw += std::f32::consts::PI;
        }
        if matches!(*swim, Swim::Afloat(_)) && t > PLUNGE + 3.5 {
            axes.movement = Vec2::Y;
            if (8.0..20.0).contains(&t) {
                keys.press(Action::Sprint);
            }
            if t > BACK + 1.0 && (t * 2.0) as u32 != ((t - 0.05) * 2.0) as u32 {
                keys.press(Action::Interact);
            }
        }
    }
    if t as u32 != before.unwrap_or(-1.0) as u32 {
        info!(
            "NAGE {:2} s : ({:.1}, {:.1}, {:.1}), pv {:.0}, {:?}",
            t as u32, me.x, me.y, me.z, player.2.hp, *swim
        );
    }
}

pub(super) const FISH_LENGTH: f32 = 30.0;

/// `fish:N` : pêche depuis un quai la prise N (voir `fishing::KINDS`), avec soin ; `fish:9` : sans
/// jamais relâcher, un silure casse la ligne.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn fish(
    (script, map): (Res<Script>, Res<MapData>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut cam: ResMut<OrbitCamera>,
    mut fishing: ResMut<Fishing>,
    (money, records): (Res<Money>, Res<crate::mission::Records>),
    mut player: Single<(&Transform, &mut Position), With<Player>>,
    (mut last, mut reeling): (Local<Option<f32>>, Local<bool>),
) {
    if script.name != "fish" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let now = |at: f32| t >= at && before.is_none_or(|b| b < at);
    let n = usize::from(script.stars);
    if now(0.0) {
        if let Some((at, look)) = quayside(&map, player.0.translation.xz()) {
            player.1.0 = Vec3::new(at.x, HEIGHT / 2.0, at.y);
            cam.yaw = (-look.x).atan2(-look.y);
        }
        cam.pitch = 0.16;
        fishing.hurry = true;
        fishing.force = Some(if n < KINDS.len() { n } else { 5 });
    }
    let stage = fishing.session.map(|s| s.stage);
    let hold = match stage {
        None => now(3.0),
        Some(Stage::Bite { left }) => left < 0.9,
        Some(Stage::Fight(f)) => {
            *reeling = n > KINDS.len()
                || if *reeling {
                    f.tension < 0.75
                } else {
                    f.tension < 0.35
                };
            *reeling
        }
        _ => false,
    };
    if hold {
        keys.press(Action::Interact);
    } else {
        keys.release(Action::Interact);
    }
    if t as u32 != before.unwrap_or(-1.0) as u32 {
        info!(
            "PÊCHE {:2} s : {stage:?}, {} €, {:?}",
            t as u32, money.0, records.fish_best
        );
    }
}
