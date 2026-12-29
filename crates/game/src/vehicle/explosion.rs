//! Explosion d'une voiture (P43) : à 0 PV, elle explose une seule fois (`Exploded`). Le souffle
//! blesse les gens proches (piétons, agents, joueur), abîme et pousse les autres voitures (une
//! voiture voisine peut exploser à son tour), et fait fuir les piétons. La carcasse reste sur
//! place et brûle (`visual`).

use avian3d::prelude::*;
use bevy::audio::{SpatialScale, Volume};
use bevy::prelude::*;

use super::health::{
    BLAST_DAMAGE_CAR, BLAST_DAMAGE_DRIVER, BLAST_DAMAGE_PEOPLE, BLAST_PUSH, blast_falloff,
};
use crate::combat::ground::Ground;
use crate::combat::{
    GunShot,
    particles::{self, ParticleEmitter, ParticleSlot},
};
use crate::core::{Damage, DrivenBy, GameRng, Health, Player, VehicleHealth};

/// Durée de la boule de feu (s) et sa taille maximale (rayon, m).
const FIREBALL_SECS: f32 = 0.6;
const FIREBALL_RADIUS: f32 = 4.0;
const BANG_VOLUME: f32 = 1.0;
const BANG_PITCH: f32 = 0.5;

/// Posé sur une voiture qui a déjà explosé.
#[derive(Component)]
pub(super) struct Exploded;

/// Boule de feu qui grossit puis disparaît.
#[derive(Component)]
pub(super) struct Fireball {
    left: f32,
}

type Cars = (
    Entity,
    &'static Transform,
    &'static mut VehicleHealth,
    Option<&'static mut LinearVelocity>,
    Option<&'static mut super::Intended>,
    Option<&'static DrivenBy>,
    Has<Exploded>,
);

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn explode_wrecks(
    mut commands: Commands,
    mut cars: Query<Cars, Without<ParticleSlot>>,
    people: Query<(Entity, &Transform), (With<Health>, Without<ParticleSlot>)>,
    player: Single<Entity, With<Player>>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut cache: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
    mut damage: MessageWriter<Damage>,
    mut shots: MessageWriter<GunShot>,
    mut particle_fx: ParticleEmitter,
    (mut rng, ground): (ResMut<GameRng>, Ground),
) {
    let wrecks: Vec<(Entity, Vec3, Option<Entity>)> = cars
        .iter()
        .filter(|(_, _, hp, .., done)| hp.hp <= 0.0 && !done)
        .map(|(e, tf, _, _, _, driver, _)| (e, tf.translation, driver.map(|d| d.0)))
        .collect();
    if wrecks.is_empty() {
        return;
    }
    // Le joueur au volant garde son `Transform` d'avant la montée : on le place à sa voiture.
    let driving: Option<(Entity, Vec3)> = cars
        .iter()
        .find(|(.., driver, _)| driver.is_some_and(|d| d.0 == *player))
        .map(|(_, tf, ..)| (*player, tf.translation));
    let (mesh, mat) = cache.get_or_insert_with(|| {
        (
            meshes.add(Sphere::new(1.0)),
            materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.55, 0.12),
                emissive: LinearRgba::new(6.0, 2.2, 0.4, 1.0),
                unlit: true,
                ..default()
            }),
        )
    });
    for (car, at, driver) in wrecks {
        commands.entity(car).insert(Exploded);
        for (e, tf) in &people {
            if Some(e) == driver {
                continue;
            }
            let pos = match driving {
                Some((p, car_pos)) if p == e => car_pos,
                _ => tf.translation,
            };
            let force = blast_falloff(pos.distance(at));
            if force > 0.0 {
                let dir = (pos - at).xz().normalize_or(Vec2::X);
                damage.write(Damage {
                    target: e,
                    amount: BLAST_DAMAGE_PEOPLE * force,
                    dir,
                });
            }
        }
        if let Some(d) = driver {
            damage.write(Damage {
                target: d,
                amount: BLAST_DAMAGE_DRIVER,
                dir: Vec2::ZERO,
            });
        }
        for (other, tf, mut hp, vel, intended, _, _) in &mut cars {
            if other == car {
                continue;
            }
            let force = blast_falloff(tf.translation.distance(at));
            if force <= 0.0 {
                continue;
            }
            hp.hp = (hp.hp - BLAST_DAMAGE_CAR * force).max(0.0);
            if let Some(mut v) = vel {
                let away = (tf.translation - at).with_y(0.0).normalize_or(Vec3::X);
                v.0 += away * BLAST_PUSH * force;
                if let Some(mut intended) = intended {
                    intended.shove(away * BLAST_PUSH * force); // le souffle n'est pas un choc
                }
            }
        }
        shots.write(GunShot { pos: at });
        particles::explosion(
            &mut particle_fx,
            &mut commands,
            &mut rng,
            at,
            ground.below(at),
        );
        commands.spawn((
            Name::new("Boule de feu"),
            Fireball {
                left: FIREBALL_SECS,
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(at + Vec3::Y).with_scale(Vec3::splat(0.5)),
            bevy::light::NotShadowCaster,
            DespawnOnExit(crate::core::AppState::Playing),
        ));
        commands.spawn((
            AudioPlayer::new(assets.load("sounds/crash.ogg")),
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(crate::audio::SPATIAL_SCALE))
                .with_volume(Volume::Linear(BANG_VOLUME))
                .with_speed(BANG_PITCH),
            Transform::from_translation(at),
        ));
    }
}

/// La boule de feu grossit vite puis rétrécit.
pub(super) fn tick_fireballs(
    mut commands: Commands,
    time: Res<Time>,
    mut balls: Query<(Entity, &mut Fireball, &mut Transform)>,
) {
    for (e, mut ball, mut tf) in &mut balls {
        ball.left -= time.delta_secs();
        if ball.left <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        let t = 1.0 - ball.left / FIREBALL_SECS; // 0 → 1
        let size = if t < 0.3 {
            t / 0.3
        } else {
            1.0 - (t - 0.3) / 0.7
        };
        tf.scale = Vec3::splat(0.5 + FIREBALL_RADIUS * size.clamp(0.0, 1.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            AssetPlugin::default(),
        ))
        .init_state::<crate::core::AppState>()
        .init_asset::<bevy::audio::AudioSource>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .add_message::<Damage>()
        .add_message::<GunShot>()
        .insert_resource(GameRng(crate::core::XorShift64::new(1)));
        particles::plugin(&mut app);
        app.add_systems(Update, explode_wrecks);
        app.world_mut()
            .spawn((Player, Health::full(100.0), Transform::default()));
        app
    }

    fn car(app: &mut App, x: f32, hp: f32) -> Entity {
        app.world_mut()
            .spawn((Transform::from_xyz(x, 0.0, 0.0), VehicleHealth { hp }))
            .id()
    }

    /// Une voiture détruite explose une fois : elle blesse le voisin proche, abîme la voiture
    /// à côté, épargne la voiture lointaine.
    #[test]
    fn wreck_explodes_once_and_hurts_what_is_near() {
        let mut app = world();
        let wreck = car(&mut app, 20.0, 0.0);
        let near = car(&mut app, 24.0, 100.0);
        let far = car(&mut app, 60.0, 100.0);
        let walker = app
            .world_mut()
            .spawn((Transform::from_xyz(20.0, 0.0, 3.0), Health::full(30.0)))
            .id();
        app.update();
        assert!(app.world().get::<Exploded>(wreck).is_some());
        let hp = |app: &App, e: Entity| app.world().get::<VehicleHealth>(e).expect("hp").hp;
        assert!(hp(&app, near) < 100.0, "voisin abîmé");
        assert_eq!(hp(&app, far), 100.0, "voiture lointaine intacte");
        let hits: Vec<Damage> = app
            .world_mut()
            .resource_mut::<Messages<Damage>>()
            .drain()
            .collect();
        assert!(hits.iter().any(|h| h.target == walker && h.amount > 10.0));
        // Deuxième passage : plus d'explosion.
        app.update();
        let again = app
            .world_mut()
            .resource_mut::<Messages<Damage>>()
            .drain()
            .count();
        assert_eq!(again, 0, "une seule explosion par voiture");
    }
}
