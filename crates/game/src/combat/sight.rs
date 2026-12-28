//! Ce que le joueur a dans son viseur : la croix rougit sur une personne à portée, la manette et
//! le téléphone reçoivent une aide à la visée, et le clic droit vise aussi depuis la voiture.
//!
//! L'aide imite celle des consoles : à l'appui sur « viser », la vue glisse vers la personne la
//! plus proche du centre ; ensuite le stick freine quand il passe sur une cible et la vue la suit
//! doucement. À la souris, rien ne change.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};

use super::guns::{BODY_HEIGHT, BODY_RADIUS, Equipped, SOLID};
use super::rules::{self, WEAPONS, WeaponMode};
use crate::core::{
    AppState, DrivenBy, GameSet, Health, MainCamera, Pause, Player, PlayerAction, PlayerMode,
    Vehicle,
};
use crate::input::{Action, Axes, LastDevice};
use crate::map::Boundary;
use crate::player::{OrbitCamera, look_at_angles};
use crate::session::estate::Gear;

/// Aide à la manette : écart (rad) où l'appui sur « viser » accroche une cible, durée de
/// l'accroche (s) et vivacité (1/s).
const LOCK_CONE: f32 = 0.2;
const LOCK_SECS: f32 = 0.3;
const LOCK_RATE: f32 = 16.0;
/// Près d'une cible (rad), le stick tourne moins vite (facteur) et la vue la suit (1/s).
const STICKY_CONE: f32 = 0.06;
const STICKY_SLOW: f32 = 0.5;
const FOLLOW_RATE: f32 = 2.2;
/// Au-delà (m), aucune aide.
const ASSIST_RANGE: f32 = 60.0;
/// Hauteur visée au-dessus des pieds : la poitrine (m).
const CHEST: f32 = 1.2;

#[derive(Resource, Default, Debug)]
pub(crate) struct Sight {
    /// Une personne vivante est sous la croix, à portée et sans mur devant.
    pub(crate) on_target: bool,
    /// Clic droit maintenu au volant, arme en main.
    pub(crate) from_car: bool,
    /// Temps d'accroche restant (s).
    lock: f32,
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Sight>().add_systems(
        Update,
        look.in_set(GameSet::Input)
            .run_if(in_state(AppState::Playing))
            .run_if(in_state(Pause::Running)),
    );
}

/// Écart (cap, inclinaison) entre la direction regardée et `point`, vu depuis `eye` (rad).
fn offset(eye: Vec3, forward: Vec3, point: Vec3) -> Vec2 {
    let (yaw, pitch) = look_at_angles(eye, eye + forward, 0.0);
    let (to_yaw, to_pitch) = look_at_angles(eye, point, 0.0);
    let turn = (to_yaw - yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    Vec2::new(turn, to_pitch - pitch)
}

/// Rotation à ajouter à la vue et facteur de vitesse du stick, pour une cible à `offset` du centre.
/// `busy` : le joueur bouge ou tourne (à l'arrêt complet, la vue ne part pas toute seule).
fn assist(offset: Vec2, locking: bool, busy: bool, dt: f32) -> (Vec2, f32) {
    let ease = |rate: f32| offset * (1.0 - (-rate * dt).exp());
    if locking && offset.length() < LOCK_CONE {
        (ease(LOCK_RATE), STICKY_SLOW)
    } else if offset.length() < STICKY_CONE {
        let follow = if busy { ease(FOLLOW_RATE) } else { Vec2::ZERO };
        (follow, STICKY_SLOW)
    } else {
        (Vec2::ZERO, 1.0)
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
fn look(
    time: Res<Time>,
    input: Res<ButtonInput<Action>>,
    device: Res<LastDevice>,
    cursor: Single<&CursorOptions>,
    held: (
        Res<State<PlayerMode>>,
        Res<PlayerAction>,
        Res<Equipped>,
        Res<Gear>,
    ),
    cam: Single<&Transform, MainCamera>,
    player: Single<(Entity, &Transform), With<Player>>,
    cars: Query<(Entity, &DrivenBy, &Transform), (With<Vehicle>, Without<crate::airfield::Tank>)>,
    people: Query<(&Transform, &Health), (Without<Player>, Without<Camera3d>)>,
    boundaries: Query<Entity, With<Boundary>>,
    spatial: SpatialQuery,
    mut sight: ResMut<Sight>,
    mut axes: ResMut<Axes>,
    mut orbit: ResMut<OrbitCamera>,
) {
    let (mode, action, equipped, gear) = held;
    let dt = time.delta_secs();
    let lock = (sight.lock - dt).max(0.0);
    *sight = Sight::default();
    let on_foot = *mode.get() == PlayerMode::OnFoot && !action.pose.incapacitated();
    let own_car = cars.iter().find(|(_, driver, _)| driver.0 == player.0);
    let Some(weapon) = equipped
        .0
        .filter(|&i| gear.owns_weapon(i))
        .map(|i| &WEAPONS[i])
        .filter(|w| w.mode != WeaponMode::Melee && (on_foot || own_car.is_some()))
    else {
        return;
    };
    let aim = cursor.grab_mode == CursorGrabMode::Locked && input.pressed(Action::Aim);
    sight.from_car = aim && own_car.is_some();
    if sight.from_car {
        orbit.hold_view();
    }

    let forward = *cam.forward();
    let me = own_car.map_or(player.1.translation, |(_, _, tf)| tf.translation);
    // Comme le tir : ce qui se trouve entre la caméra et le joueur ne compte pas.
    let eye = cam.translation + forward * (me - cam.translation).dot(forward).max(0.0);
    let filter = SpatialQueryFilter::from_mask(SOLID).with_excluded_entities(
        boundaries
            .iter()
            .chain(own_car.map(|(car, ..)| car))
            .collect::<Vec<_>>(),
    );
    let clear = |dir: Vec3, distance: f32| {
        Dir3::new(dir).is_ok_and(|dir| {
            spatial
                .cast_ray(eye, dir, (distance - 0.3).max(0.0), true, &filter)
                .is_none()
        })
    };
    let alive = || people.iter().filter(|(_, health)| health.hp > 0.0);
    let ahead = alive()
        .filter_map(|(tf, _)| {
            rules::ray_vs_cylinder(
                eye.to_array(),
                forward.to_array(),
                tf.translation.to_array(),
                BODY_RADIUS,
                BODY_HEIGHT,
            )
        })
        .fold(f32::MAX, f32::min);
    sight.on_target = ahead < weapon.range && clear(forward, ahead);

    if *device != LastDevice::Gamepad || !(aim || action.aiming) {
        return;
    }
    sight.lock = if input.just_pressed(Action::Aim) {
        LOCK_SECS
    } else {
        lock
    };
    let nearest = alive()
        .map(|(tf, _)| tf.translation + Vec3::Y * CHEST)
        .filter(|chest| chest.distance(eye) < weapon.range.min(ASSIST_RANGE))
        .map(|chest| (chest, offset(cam.translation, forward, chest)))
        .min_by(|a, b| a.1.length().total_cmp(&b.1.length()))
        .filter(|(chest, off)| {
            off.length() < LOCK_CONE && clear(*chest - eye, chest.distance(eye))
        });
    if let Some((_, off)) = nearest {
        let busy = axes.look_pad != Vec2::ZERO || axes.movement != Vec2::ZERO || !on_foot;
        let (turn, slow) = assist(off, sight.lock > 0.0, busy, dt);
        orbit.yaw += turn.x;
        orbit.pitch += turn.y;
        axes.look_pad *= slow;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offset_is_zero_on_the_target_and_takes_the_short_way() {
        let eye = Vec3::new(3.0, 1.6, -2.0);
        let ahead = Vec3::new(0.2, -0.1, -1.0).normalize();
        assert!(offset(eye, ahead, eye + ahead * 12.0).length() < 1e-4);
        // De part et d'autre du demi-tour (cap ±π) : quelques degrés, pas un tour complet.
        let back = |x: f32| Vec3::new(x, 0.0, 1.0).normalize();
        assert!(offset(eye, back(0.05), eye + back(-0.05) * 9.0).length() < 0.2);
    }

    #[test]
    fn locking_reaches_the_target_without_passing_it() {
        let mut off = Vec2::new(0.15, -0.08);
        for _ in 0..(LOCK_SECS * 60.0) as u32 {
            let (turn, _) = assist(off, true, false, 1.0 / 60.0);
            assert!(turn.dot(off) >= 0.0 && turn.length() <= off.length());
            off -= turn;
        }
        assert!(off.length() < 0.005, "{off}");
    }

    #[test]
    fn the_stick_slows_near_a_target_and_is_free_elsewhere() {
        let near = assist(Vec2::new(0.02, 0.0), false, false, 0.016);
        assert_eq!(near, (Vec2::ZERO, STICKY_SLOW));
        assert!(assist(Vec2::new(0.02, 0.0), false, true, 0.016).0.x > 0.0);
        let far = Vec2::new(LOCK_CONE + 0.01, 0.0);
        assert_eq!(assist(far, true, true, 0.016), (Vec2::ZERO, 1.0));
        assert_eq!(
            assist(Vec2::new(0.1, 0.0), false, true, 0.016),
            (Vec2::ZERO, 1.0)
        );
    }
}
