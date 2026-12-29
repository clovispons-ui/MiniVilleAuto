//! Le char : il se conduit comme une voiture (mêmes composants, même contrôleur), avec sa propre
//! carcasse, un canon qui suit la caméra et des chenilles qui écrasent les voitures.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::models::{self, MUZZLE, TURRET_PIVOT};
use super::{Paints, profile};
use crate::combat::guns::Rockets;
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, DrivenBy, EnterVehicleRequest, GameSet, Stolen, Vehicle,
    VehicleHealth, VehicleInput, VehicleKind,
};
use crate::input::Action;
use crate::interior::InTown;
use crate::map::to_mesh;
use crate::player::OrbitCamera;
use crate::vehicle::fleet::DriverSeat;
use crate::vehicle::{Handling, car_physics};

const SIZE: Vec3 = Vec3::new(3.5, 1.9, 7.0);
const HP: f32 = 700.0;
/// Prix de recel : le receleur aime les défis.
const VALUE: u32 = 15_000;
const RELOAD: f32 = 1.5;
const SHELL_SPEED: f32 = 120.0;
/// Rotation de la tourelle (rad/s).
const TURRET_RATE: f32 = 1.4;
/// Écraser une voiture : distance entre les deux centres (m), dégâts par seconde.
const CRUSH_DIST: f32 = 4.6;
const CRUSH_DAMAGE: f32 = 160.0;
const CRUSH_SPEED: f32 = 1.5;
const RESTOCK_DIST: f32 = 260.0;
/// Places dans le parc des blindés : `(u, v)`, nez au nord.
const STANDS: [[f32; 2]; 2] = [[120.0, 560.0], [140.0, 560.0]];

#[derive(Component)]
pub(crate) struct Tank {
    reload: f32,
    turret: Entity,
}

#[derive(Resource, Default)]
struct Pool([Option<Entity>; STANDS.len()]);

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Pool>()
        .add_systems(OnEnter(AppState::Playing), |mut pool: ResMut<Pool>| {
            *pool = Pool::default();
        })
        .add_systems(
            Update,
            (restock, steal, (aim, fire).chain(), crush)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

/// Monter dans le char le vole, une fois : l'alarme sonne, et le receleur peut l'acheter.
fn steal(
    mut commands: Commands,
    mut requests: MessageReader<EnterVehicleRequest>,
    tanks: Query<&Transform, (With<Tank>, Without<Stolen>)>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    for req in requests.read() {
        let Ok(tf) = tanks.get(req.vehicle) else {
            continue;
        };
        commands.entity(req.vehicle).insert(Stolen);
        crimes.write(CrimeCommitted {
            kind: CrimeKind::CarTheft,
            pos: tf.translation,
            alarm: true,
        });
    }
}

fn restock(
    mut commands: Commands,
    mut pool: ResMut<Pool>,
    paints: Option<Res<Paints>>,
    mut meshes: ResMut<Assets<Mesh>>,
    tanks: Query<(&VehicleHealth, &Transform, Has<DrivenBy>), With<Tank>>,
    town: InTown,
    mut cache: Local<Option<[Handle<Mesh>; 2]>>,
) {
    let (Some(paints), Some(p), Some(me)) = (paints, profile(), town.pos()) else {
        return;
    };
    for (slot, stand) in pool.0.iter_mut().zip(STANDS) {
        let [x, z] = p.at(stand);
        let far = me.distance(Vec2::new(x, z)) > RESTOCK_DIST;
        let ready = match slot.map(|e| tanks.get(e)) {
            None => true,
            Some(Ok((hp, tf, driven))) => {
                // Détruit ou abandonné loin : il est remplacé quand personne ne regarde.
                let at = tf.translation.xz();
                let lost = hp.hp <= 0.0 || (!driven && at.distance(Vec2::new(x, z)) > RESTOCK_DIST);
                if lost && far && at.distance(me) > RESTOCK_DIST {
                    commands
                        .entity(slot.take().unwrap_or(Entity::PLACEHOLDER))
                        .despawn();
                }
                false
            }
            Some(Err(_)) => far, // vendu au receleur
        };
        if !ready {
            continue;
        }
        let [hull, turret] = cache.get_or_insert_with(|| {
            let (hull, turret) = models::tank();
            [meshes.add(to_mesh(hull)), meshes.add(to_mesh(turret))]
        });
        let down = Vec3::Y * -SIZE.y / 2.0;
        let gun = commands
            .spawn((
                Name::new("Tourelle"),
                Mesh3d(turret.clone()),
                MeshMaterial3d(paints.matte.clone()),
                Transform::from_translation(down + TURRET_PIVOT),
            ))
            .id();
        let tank = commands
            .spawn((
                Name::new("Char"),
                Tank {
                    reload: 0.0,
                    turret: gun,
                },
                Vehicle {
                    kind: VehicleKind::Truck,
                    value: VALUE,
                },
                Handling {
                    speed: 0.62,
                    accel: 0.75,
                    brake: 1.3,
                    grip: 1.6,
                    steer: 0.8,
                },
                VehicleInput::default(),
                VehicleHealth { hp: HP },
                DriverSeat {
                    hip: Vec3::new(0.0, -0.2, 0.3),
                    roof: 1.2,
                },
                car_physics(SIZE),
                Transform::from_xyz(x, SIZE.y / 2.0, z),
                Visibility::Inherited,
                DespawnOnExit(AppState::Playing),
            ))
            .with_child((
                Mesh3d(hull.clone()),
                MeshMaterial3d(paints.matte.clone()),
                Transform::from_translation(down),
            ))
            .add_child(gun)
            .id();
        *slot = Some(tank);
    }
}

/// Angle le plus court de `from` à `to`, limité à `step`.
fn turn_toward(from: f32, to: f32, step: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let gap = (to - from + PI).rem_euclid(TAU) - PI;
    from + gap.clamp(-step, step)
}

/// La tourelle suit le regard du joueur.
fn aim(
    time: Res<Time>,
    cam: Res<OrbitCamera>,
    tanks: Query<(&Tank, &Transform), With<DrivenBy>>,
    mut turrets: Query<&mut Transform, Without<Tank>>,
) {
    for (tank, tf) in &tanks {
        let Ok(mut turret) = turrets.get_mut(tank.turret) else {
            continue;
        };
        let hull = tf.rotation.to_euler(EulerRot::YXZ).0;
        let now = turret.rotation.to_euler(EulerRot::YXZ).0;
        let yaw = turn_toward(now, cam.yaw - hull, TURRET_RATE * time.delta_secs());
        turret.rotation = Quat::from_rotation_y(yaw);
    }
}

fn fire(
    time: Res<Time>,
    keys: Res<ButtonInput<Action>>,
    mut tanks: Query<(
        Entity,
        &Transform,
        &VehicleHealth,
        &mut Tank,
        Option<&DrivenBy>,
    )>,
    turrets: Query<&Transform, Without<Tank>>,
    mut rockets: Rockets,
) {
    for (e, tf, hp, mut tank, driver) in &mut tanks {
        tank.reload = (tank.reload - time.delta_secs()).max(0.0);
        let Some(driver) = driver else { continue };
        if tank.reload > 0.0 || hp.hp <= 0.0 || !keys.pressed(Action::Fire) {
            continue;
        }
        let Ok(turret) = turrets.get(tank.turret) else {
            continue;
        };
        tank.reload = RELOAD;
        let gun = *tf * *turret;
        let dir = gun.rotation * Vec3::NEG_Z;
        rockets.launch(driver.0, e, gun.transform_point(MUZZLE), dir, SHELL_SPEED);
    }
}

/// Tout ce qui est sous les chenilles d'un char qui roule s'abîme vite.
fn crush(
    time: Res<Time>,
    tanks: Query<(Entity, &Transform, &LinearVelocity), (With<Tank>, With<DrivenBy>)>,
    mut cars: Query<(Entity, &Transform, &mut VehicleHealth)>,
) {
    for (tank, tf, vel) in &tanks {
        if vel.length() < CRUSH_SPEED {
            continue;
        }
        let ahead = tf.translation + vel.0.normalize_or_zero() * 1.5;
        for (e, car, mut hp) in &mut cars {
            if e != tank && hp.hp > 0.0 && car.translation.distance(ahead) < CRUSH_DIST {
                hp.hp = (hp.hp - CRUSH_DAMAGE * time.delta_secs()).max(0.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn the_turret_takes_the_short_way_round() {
        assert!((turn_toward(3.0, -3.0, 0.1) - 3.1).abs() < 1e-5);
        assert!((turn_toward(0.0, 0.05, 0.1) - 0.05).abs() < 1e-5);
        assert!((turn_toward(0.0, -PI / 2.0, 0.1) + 0.1).abs() < 1e-5);
    }

    #[test]
    fn the_hull_fits_its_collider() {
        let (size, _) = models::extent(&models::tank().0);
        assert!((size - SIZE).abs().max_element() < 0.35, "{size}");
    }
}
