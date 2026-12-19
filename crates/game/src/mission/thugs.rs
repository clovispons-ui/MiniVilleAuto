//! Les voyous des missions « éliminer » (P47) : des figures en boîtes qui attendent, puis
//! s'approchent du joueur et lui tirent dessus. Le joueur les abat comme les agents de police
//! (ils ont des points de vie) ; l'avancement de la mission les compte (`runner`).

use avian3d::prelude::*;
use bevy::audio::Volume;
use bevy::prelude::*;

use crate::audio::AudioSettings;
use crate::combat::GunShot;
use crate::combat::guns::{FxAssets, spawn_tracer};
use crate::combat::rules::after_hit;
use crate::core::{AppState, Damage, DrivenBy, GameRng, GameSet, Health, Player, VehicleHealth};
use crate::interior::Inside;
use crate::police::rules::{AIM_DELAY, FIRE_RANGE, OFFICER_DAMAGE, STANDOFF, hit_chance};

const THUG_HP: f32 = 45.0;
const WALK_SPEED: f32 = 3.0;
/// Les voyous restent calmes tant que le joueur est plus loin (m).
const ALERT_DIST: f32 = 38.0;
const FIRE_INTERVAL: f32 = 1.7;
/// Précision calculée comme à 2 étoiles de police.
const ACCURACY_STARS: u8 = 2;
const CORPSE_SECS: f32 = 8.0;
const EYE: f32 = 1.4;
const MUZZLE_FWD: f32 = 0.7;
/// Dans une voiture, le joueur ne prend que cette part des dégâts ; la voiture prend `CAR_DAMAGE`.
const DRIVER_SHARE: f32 = 0.4;
const CAR_DAMAGE: f32 = 4.0;
const MISS_SPREAD: f32 = 1.8;
const SHOT_VOLUME: f32 = 0.6;
const HEAR_DIST: f32 = 90.0;

#[derive(Component)]
pub(super) struct Thug {
    cooldown: f32,
    aim: f32,
    /// Temps restant avant de disparaître, une fois à terre.
    down: Option<f32>,
}

impl Thug {
    /// Le voyou est hors de combat.
    pub(super) fn is_down(&self) -> bool {
        self.down.is_some()
    }
}

#[derive(Resource)]
pub(crate) struct ThugAssets {
    cube: Handle<Mesh>,
    jacket: Handle<StandardMaterial>,
    skin: Handle<StandardMaterial>,
    gun: Handle<StandardMaterial>,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            (thug_damage, thug_ai)
                .chain()
                .in_set(GameSet::Ai)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut mat = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: 0.8,
            ..default()
        })
    };
    commands.insert_resource(ThugAssets {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        jacket: mat(Color::srgb(0.45, 0.1, 0.1)),
        skin: mat(Color::srgb(0.8, 0.6, 0.48)),
        gun: mat(Color::srgb(0.08, 0.08, 0.1)),
    });
}

/// Un voyou debout à `pos` (pieds au sol).
pub(crate) fn spawn_thug(commands: &mut Commands, assets: &ThugAssets, pos: Vec3) -> Entity {
    let part = |mat: &Handle<StandardMaterial>, center: Vec3, size: Vec3| {
        (
            Mesh3d(assets.cube.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(center).with_scale(size),
        )
    };
    commands
        .spawn((
            Name::new("Voyou"),
            Thug {
                cooldown: FIRE_INTERVAL,
                aim: 0.0,
                down: None,
            },
            Health::full(THUG_HP),
            DespawnOnExit(AppState::Playing),
            Transform::from_translation(pos),
            Visibility::default(),
            children![
                part(
                    &assets.jacket,
                    Vec3::new(0.0, 0.42, 0.0),
                    Vec3::new(0.4, 0.84, 0.28)
                ),
                part(
                    &assets.jacket,
                    Vec3::new(0.0, 1.175, 0.0),
                    Vec3::new(0.5, 0.65, 0.3)
                ),
                part(
                    &assets.skin,
                    Vec3::new(0.0, 1.62, 0.0),
                    Vec3::new(0.24, 0.26, 0.24)
                ),
                part(
                    &assets.gun,
                    Vec3::new(0.0, 1.78, 0.0),
                    Vec3::new(0.28, 0.08, 0.3)
                ),
                part(
                    &assets.jacket,
                    Vec3::new(0.2, 1.35, -0.3),
                    Vec3::new(0.12, 0.12, 0.55)
                ),
                part(
                    &assets.jacket,
                    Vec3::new(-0.2, 1.35, -0.3),
                    Vec3::new(0.12, 0.12, 0.55)
                ),
                part(
                    &assets.gun,
                    Vec3::new(0.0, 1.38, -0.68),
                    Vec3::new(0.08, 0.12, 0.25)
                ),
            ],
        ))
        .id()
}

/// Un voyou à 0 PV tombe à plat et disparaîtra.
fn thug_damage(
    mut hits: MessageReader<Damage>,
    mut thugs: Query<(&mut Thug, &mut Health, &mut Transform)>,
) {
    for hit in hits.read() {
        let Ok((mut thug, mut health, mut tf)) = thugs.get_mut(hit.target) else {
            continue;
        };
        if thug.down.is_some() {
            continue;
        }
        health.hp = after_hit(health.hp, hit.amount);
        if health.hp <= 0.0 {
            thug.down = Some(CORPSE_SECS);
            tf.rotation *= Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
            tf.translation.y = 0.15;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn thug_ai(
    mut commands: Commands,
    time: Res<Time>,
    inside: Res<Inside>,
    mut thugs: Query<(Entity, &mut Transform, &mut Thug), (Without<Player>, Without<DrivenBy>)>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<(&DrivenBy, &Transform, &LinearVelocity), Without<Thug>>,
    mut car_hp: Query<&mut VehicleHealth, With<DrivenBy>>,
    spatial: SpatialQuery,
    mut rng: ResMut<GameRng>,
    fx: Option<Res<FxAssets>>,
    assets: Res<AssetServer>,
    settings: Option<Res<AudioSettings>>,
    mut damage: MessageWriter<Damage>,
    mut shots: MessageWriter<GunShot>,
) {
    let dt = time.delta_secs();
    let in_car = cars.iter().find(|(d, ..)| d.0 == player.0);
    let (target3, velocity) = in_car.map_or((player.1.translation, player.2.0), |(_, t, v)| {
        (t.translation, v.0)
    });
    let target = Vec2::new(target3.x, target3.z);
    let speed = Vec2::new(velocity.x, velocity.z).length();
    let master = settings.map_or(0.8, |s| s.master);
    for (e, mut tf, mut thug) in &mut thugs {
        if let Some(left) = thug.down {
            thug.down = Some(left - dt);
            if left - dt <= 0.0 {
                commands.entity(e).despawn();
            }
            continue;
        }
        let pos = Vec2::new(tf.translation.x, tf.translation.z);
        let to = target - pos;
        let dist = to.length();
        if dist > ALERT_DIST || inside.0.is_some() {
            thug.aim = 0.0;
            continue;
        }
        let dir = to.normalize_or(Vec2::NEG_Y);
        tf.look_to(Vec3::new(dir.x, 0.0, dir.y), Vec3::Y);
        let eye = tf.translation + Vec3::Y * EYE;
        let sees = dist <= FIRE_RANGE && crate::police::sees(&spatial, eye, target3);
        if dist > STANDOFF || !sees {
            let step = WALK_SPEED * dt;
            let ahead = Dir3::new(Vec3::new(dir.x, 0.0, dir.y)).ok();
            let blocked = ahead.is_some_and(|d| {
                let filter = SpatialQueryFilter::from_mask(crate::core::GameLayer::Building);
                spatial
                    .cast_ray(tf.translation.with_y(0.9), d, step + 0.6, true, &filter)
                    .is_some()
            });
            if !blocked {
                tf.translation.x += dir.x * step;
                tf.translation.z += dir.y * step;
            }
        }
        if sees {
            thug.aim += dt;
        } else {
            thug.aim = 0.0;
        }
        thug.cooldown = (thug.cooldown - dt).max(0.0);
        if !sees || thug.aim < AIM_DELAY || thug.cooldown > 0.0 {
            continue;
        }
        thug.cooldown = FIRE_INTERVAL;
        let hit = rng.chance(hit_chance(dist, speed, ACCURACY_STARS));
        let muzzle = eye + Vec3::new(dir.x, 0.0, dir.y) * MUZZLE_FWD;
        let aimed = target3 + Vec3::Y * 0.9;
        let end = if hit {
            aimed
        } else {
            let side = Vec3::new(-dir.y, 0.0, dir.x);
            aimed + side * (rng.next_f32() * 2.0 - 1.0) * MISS_SPREAD
        };
        if let Some(fx) = &fx {
            spawn_tracer(&mut commands, fx, muzzle, end);
        }
        if hit {
            damage.write(Damage {
                target: player.0,
                amount: OFFICER_DAMAGE * if in_car.is_some() { DRIVER_SHARE } else { 1.0 },
                dir,
            });
            if in_car.is_some() {
                for mut hp in &mut car_hp {
                    hp.hp = (hp.hp - CAR_DAMAGE).max(0.0);
                }
            }
        }
        shots.write(GunShot { pos: muzzle });
        let volume = SHOT_VOLUME * master * (1.0 - dist / HEAR_DIST).clamp(0.0, 1.0);
        commands.spawn((
            AudioPlayer::new(assets.load("sounds/shot_pistol.ogg")),
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(volume))
                .with_speed(0.9 + 0.2 * rng.next_f32()),
        ));
    }
}
