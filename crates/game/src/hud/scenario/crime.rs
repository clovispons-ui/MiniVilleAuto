//! Scénarios des témoins et du vol de voiture : `witness:N` et `theft:N`.

use avian3d::prelude::Position;
use bevy::prelude::*;

use super::{SETUP, Script};
use crate::combat::GunShot;
use crate::combat::guns::Equipped;
use crate::core::{CrimeCommitted, CrimeKind, DrivenBy, Parked, Player, Vehicle};
use crate::input::{Action, Axes};
use crate::map::Haunts;
use crate::player::OrbitCamera;
use crate::player::breakin::{BreakIn, Method};
use crate::police::SearchZone;
use crate::police::report::{Callers, Description, HotZone, PlayerLook};
use crate::session::estate::Gear;
use crate::vehicle::lock::{Lock, Tracker};

/// Durée (s) de chacun.
pub(super) const WITNESS_LENGTH: f32 = 60.0;
pub(super) const THEFT_LENGTH: f32 = 34.0;
/// Heure du coup de feu, puis moment où l'on tient le témoin en joue (`witness:2`).
const BANG: f32 = 6.0;
const THREAT: f32 = 9.0;
const PISTOL: usize = 0;

/// `witness:N` : sur une place, un coup de feu, puis on attend. N = 0 à visage découvert, 1 avec la
/// cagoule, 2 en tenant les témoins en joue, 3 : la cagoule est mise après l'appel et l'on part.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn witness(
    (script, time, haunts): (Res<Script>, Res<Time>, Option<Res<Haunts>>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut axes: ResMut<Axes>,
    (mut cam, mut equipped): (ResMut<OrbitCamera>, ResMut<Equipped>),
    // L'allure du joueur se lit aussi dans `Gear` : l'un après l'autre.
    mut kit: ParamSet<(ResMut<Gear>, PlayerLook)>,
    mut player: Single<(&Transform, &mut Position), With<Player>>,
    (callers, known, hot, zone): (
        Res<Callers>,
        Res<Description>,
        Res<HotZone>,
        Res<SearchZone>,
    ),
    mut shots: MessageWriter<GunShot>,
    mut crimes: MessageWriter<CrimeCommitted>,
    mut last: Local<Option<f32>>,
) {
    if script.name != "witness" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let now = |at: f32| t >= at && before.is_none_or(|b| b < at);
    keys.release(Action::Mask);
    let me = player.0.translation;
    if now(0.0) {
        kit.p0().mask = true;
        // La place la plus proche : du monde, et des rues d'où la police peut arriver.
        let square = haunts.as_ref().and_then(|h| {
            let near = |s: &&[Vec2; 2]| s[0].distance(me.xz());
            h.squares.iter().min_by(|a, b| near(a).total_cmp(&near(b)))
        });
        if let Some([at, _]) = square {
            (player.1.0.x, player.1.0.z) = (at.x, at.y);
        }
    }
    if script.stars == 2 && now(1.0) {
        let mut gear = kit.p0();
        gear.arms |= 1 << PISTOL;
        gear.ammo[PISTOL] = 60;
        gear.loaded[PISTOL] = crate::combat::rules::WEAPONS[PISTOL].magazine_size;
        equipped.0 = Some(PISTOL);
    }
    if script.stars == 1 && now(2.0) || script.stars == 3 && now(28.0) {
        keys.press(Action::Mask);
    }
    if now(BANG) {
        shots.write(GunShot { pos: me });
        crimes.write(CrimeCommitted {
            kind: CrimeKind::Shooting,
            pos: me,
            alarm: false,
        });
    }
    // Le témoin reste à l'image, sauf quand on montre la cagoule de face.
    if let Some(caller) = callers.0.first() {
        let to = (caller.pos - me).xz();
        cam.yaw = (-to.x).atan2(-to.y);
        cam.pitch = 0.0;
        if script.stars == 2 && t > THREAT {
            if to.length() > 8.0 {
                keys.release(Action::Aim);
                keys.press(Action::Sprint);
                axes.movement = Vec2::Y;
            } else {
                keys.release(Action::Sprint);
                keys.press(Action::Aim);
            }
        }
    } else {
        keys.release(Action::Aim);
        cam.yaw += time.delta_secs() * 0.4;
    }
    if script.stars == 3 && t > 30.0 {
        axes.movement = Vec2::Y;
    }
    if t as u32 != before.unwrap_or(-1.0) as u32 {
        info!(
            "TÉMOIN {:2} s : {} au téléphone {:?}, signalement {:?}, doute {:.2}, zone chaude {:.0} s",
            t as u32,
            callers.0.len(),
            callers
                .0
                .iter()
                .map(|c| (c.progress * 100.0) as i32)
                .collect::<Vec<_>>(),
            known.clues(&kit.p1().now()),
            zone.doubt,
            hot.left,
        );
    }
}

/// `theft:N` : devant une voiture verrouillée. N = 0 : crochets, sans se tromper ; 1 : vitre cassée ;
/// 2 : une voiture chère, vitre cassée, puis on roule avec son traceur ; 3 : crochets, en ratant.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn theft(
    script: Res<Script>,
    mut keys: ResMut<ButtonInput<Action>>,
    mut axes: ResMut<Axes>,
    mut cam: ResMut<OrbitCamera>,
    mut gear: ResMut<Gear>,
    run: Res<BreakIn>,
    mut player: Single<&mut Position, With<Player>>,
    cars: Query<(&Transform, &Lock, &Vehicle), (With<Parked>, Without<Player>)>,
    driven: Query<(&Vehicle, Has<Tracker>), With<DrivenBy>>,
    mut last: Local<Option<f32>>,
) {
    if script.name != "theft" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let now = |at: f32| t >= at && before.is_none_or(|b| b < at);
    keys.release(Action::Interact);
    if now(0.0) {
        gear.picks = if matches!(script.stars, 0 | 3) { 3 } else { 0 };
        let me = player.0.xz();
        let car = cars
            .iter()
            .filter(|(_, lock, _)| lock.tracked == (script.stars == 2) && lock.alarm)
            .min_by(|a, b| {
                let d = |tf: &Transform| tf.translation.xz().distance(me);
                d(a.0).total_cmp(&d(b.0))
            });
        if let Some((tf, lock, v)) = car {
            info!("VOL : {lock:?}, {} €", v.value);
            let at = tf.translation + tf.rotation * Vec3::new(-2.2, 0.0, 0.8);
            (player.0.x, player.0.z) = (at.x, at.z);
            let look = tf.rotation * Vec3::new(1.0, 0.0, -0.35);
            cam.yaw = (-look.x).atan2(-look.z);
            cam.pitch = 0.1;
        }
    }
    if now(2.0) {
        keys.press(Action::Interact);
    }
    if let Some(Method::Pick(game)) = run.method {
        // Il laisse passer deux secondes par goupille, le temps d'une capture.
        let due = (t * 0.5).fract() < 0.2;
        if due && game.aligned() != (script.stars == 3) {
            keys.press(Action::Interact);
        }
    }
    if !driven.is_empty() && t > 10.0 {
        axes.throttle = 0.45;
    }
    if t as u32 != before.unwrap_or(-1.0) as u32 {
        info!(
            "VOL {:2} s : {:?}, crochets {}, au volant {:?}",
            t as u32,
            run.method,
            gear.picks,
            driven.iter().map(|(v, k)| (v.value, k)).next(),
        );
    }
}
