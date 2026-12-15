//! Police : niveau de recherche (`rules`), ligne de vue, collision avec la police.
//! Avec la feature `dev`, F4 pose une voiture de police immobile devant le joueur.

pub mod rules;

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::core::{
    AppState, CrimeCommitted, CrimeKind, DrivenBy, GameLayer, GameSet, Player, Police, WantedLevel,
};

/// Portée de la vue d'une police (m) : témoin d'un vol et « en vue » pour la recherche.
const SIGHT_RANGE: f32 = 60.0;
/// Hauteur des yeux et de la cible du rayon de vue (m).
const EYE_HEIGHT: f32 = 1.0;
/// Délai minimal entre deux collisions comptées avec la même police (s) : un choc qui rebondit
/// ne doit compter qu'une fois.
const RAM_COOLDOWN: f32 = 2.0;

pub struct PolicePlugin;

impl Plugin for PolicePlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<Police>()
            .add_systems(
                Update,
                ram_police
                    .in_set(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (on_crimes, update_wanted)
                    .chain()
                    .in_set(GameSet::Ai)
                    .run_if(in_state(AppState::Playing)),
            );
        #[cfg(feature = "dev")]
        app.add_systems(
            Update,
            spawn_test_police
                .in_set(GameSet::Input)
                .run_if(in_state(AppState::Playing)),
        );
    }
}

/// Ce que la police cherche : la voiture conduite par le joueur, sinon le joueur à pied
/// (caché dans sa voiture, son `Transform` reste figé là où il est monté).
fn target_pos(player: (Entity, &Transform), cars: &Query<(&DrivenBy, &Transform)>) -> Vec3 {
    cars.iter()
        .find(|(d, _)| d.0 == player.0)
        .map_or(player.1.translation, |(_, t)| t.translation)
}

/// Vrai si `to` est à moins de `SIGHT_RANGE` de `from` sans bâtiment entre les deux
/// (les murs invisibles des bords, sur la même couche, bloquent aussi).
fn sees(spatial: &SpatialQuery, from: Vec3, to: Vec3) -> bool {
    let (a, b) = (from.with_y(EYE_HEIGHT), to.with_y(EYE_HEIGHT));
    let dist = a.distance(b);
    if dist > SIGHT_RANGE {
        return false;
    }
    let Ok(dir) = Dir3::new(b - a) else {
        return true; // même point
    };
    let filter = SpatialQueryFilter::from_mask(GameLayer::Building);
    spatial.cast_ray(a, dir, dist, true, &filter).is_none()
}

/// Percuter une police avec la voiture du joueur → `CrimeCommitted(PoliceCollision)`.
fn ram_police(
    time: Res<Time>,
    mut hits: MessageReader<CollisionStart>,
    player: Single<Entity, With<Player>>,
    driven: Query<(&DrivenBy, &Transform)>,
    police: Query<(), With<Police>>,
    mut last: Local<Vec<(Entity, f32)>>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    let now = time.elapsed_secs();
    last.retain(|(_, t)| now - t < RAM_COOLDOWN);
    for hit in hits.read() {
        let a = hit.body1.unwrap_or(hit.collider1);
        let b = hit.body2.unwrap_or(hit.collider2);
        let (cop, car) = if police.contains(a) { (a, b) } else { (b, a) };
        if !police.contains(cop) || last.iter().any(|(e, _)| *e == cop) {
            continue;
        }
        let Ok((driver, tf)) = driven.get(car) else {
            continue;
        };
        if driver.0 != *player {
            continue;
        }
        last.push((cop, now));
        crimes.write(CrimeCommitted {
            kind: CrimeKind::PoliceCollision,
            pos: tf.translation,
            alarm: false,
        });
        info!("crime: PoliceCollision");
    }
}

/// Applique les crimes de l'image au niveau de recherche. Témoin : une police qui voit le lieu.
fn on_crimes(
    mut crimes: MessageReader<CrimeCommitted>,
    cops: Query<&Transform, With<Police>>,
    spatial: SpatialQuery,
    mut wanted: ResMut<WantedLevel>,
) {
    for c in crimes.read() {
        let police_saw = cops.iter().any(|t| sees(&spatial, t.translation, c.pos));
        let before = wanted.stars;
        *wanted = rules::apply_crime(*wanted, c.kind, c.alarm, police_saw);
        info!(
            "{:?} (alarme {}, vu par la police {police_saw}) : recherche {before} → {}",
            c.kind, c.alarm, wanted.stars
        );
    }
}

/// Fait vivre le niveau : monte en vue d'une police, redescend hors de vue.
fn update_wanted(
    time: Res<Time>,
    player: Single<(Entity, &Transform), With<Player>>,
    cars: Query<(&DrivenBy, &Transform)>,
    cops: Query<&Transform, With<Police>>,
    spatial: SpatialQuery,
    mut wanted: ResMut<WantedLevel>,
) {
    if wanted.stars == 0 {
        return;
    }
    let target = target_pos(*player, &cars);
    let seen = cops.iter().any(|t| sees(&spatial, t.translation, target));
    let before = wanted.stars;
    *wanted = rules::tick(*wanted, time.delta_secs(), seen);
    if wanted.stars != before {
        info!("recherche : {before} → {}", wanted.stars);
    }
}

/// F4 (dev) : voiture-boîte bleue « Police », immobile, à 15 m devant la caméra.
#[cfg(feature = "dev")]
fn spawn_test_police(
    keys: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    player: Single<(Entity, &Transform), With<Player>>,
    cars: Query<(&DrivenBy, &Transform)>,
    cam: Single<&Transform, With<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    const AHEAD: f32 = 15.0;
    const SIZE: Vec3 = Vec3::new(1.8, 1.5, 4.6);
    if !keys.just_pressed(KeyCode::F4) {
        return;
    }
    let fwd = cam.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
    let pos = target_pos(*player, &cars).with_y(SIZE.y / 2.0) + fwd * AHEAD;
    commands.spawn((
        Name::new("Police"),
        Police,
        Mesh3d(meshes.add(Cuboid::new(SIZE.x, SIZE.y, SIZE.z))),
        MeshMaterial3d(materials.add(Color::srgb(0.1, 0.25, 0.9))),
        Transform::from_translation(pos).looking_to(fwd, Vec3::Y),
        RigidBody::Static,
        Collider::cuboid(SIZE.x, SIZE.y, SIZE.z),
        CollisionLayers::new(
            GameLayer::Police,
            [
                GameLayer::Building,
                GameLayer::Vehicle,
                GameLayer::Player,
                GameLayer::Police,
            ],
        ),
        CollisionEventsEnabled,
    ));
    info!("F4 : police posée en ({:.1}, {:.1})", pos.x, pos.z);
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// Un mur sur la couche `Building` coupe la vue ; une voiture non ; au-delà de 60 m, rien.
    #[test]
    fn line_of_sight() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            PhysicsPlugins::default(),
            bevy::mesh::MeshPlugin,
            bevy::scene::ScenePlugin,
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 64.0),
        ));
        let block = |layer| {
            (
                RigidBody::Static,
                Collider::cuboid(4.0, 4.0, 0.5),
                CollisionLayers::new(layer, LayerMask::ALL),
            )
        };
        let world = app.world_mut();
        world.spawn((
            block(GameLayer::Building),
            Transform::from_xyz(20.0, 2.0, -10.0),
        ));
        world.spawn((
            block(GameLayer::Vehicle),
            Transform::from_xyz(-20.0, 2.0, -10.0),
        ));
        app.finish();
        app.cleanup();
        for _ in 0..3 {
            app.update();
        }

        let seen = |app: &mut App, from: Vec3, to: Vec3| {
            app.world_mut()
                .run_system_once(move |spatial: SpatialQuery| sees(&spatial, from, to))
                .expect("système de test")
        };
        let at = |x, z| Vec3::new(x, 0.0, z);
        assert!(!seen(&mut app, at(20.0, 0.0), at(20.0, -20.0)), "mur");
        assert!(seen(&mut app, at(-20.0, 0.0), at(-20.0, -20.0)), "voiture");
        assert!(seen(&mut app, at(0.0, 0.0), at(0.0, -59.0)));
        assert!(!seen(&mut app, at(0.0, 0.0), at(0.0, -61.0)), "trop loin");
        assert!(seen(&mut app, at(5.0, 5.0), at(5.0, 5.0)), "même point");
    }

    /// Une voiture conduite par le joueur fonce sur une police statique : un seul crime.
    #[test]
    fn ramming_police_counts_once() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            PhysicsPlugins::default(),
            bevy::mesh::MeshPlugin,
            bevy::scene::ScenePlugin,
        ))
        .insert_resource(Gravity(Vec3::ZERO))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 64.0),
        ))
        .add_message::<CrimeCommitted>()
        .add_systems(Update, ram_police);
        let world = app.world_mut();
        let player = world.spawn((Player, Transform::default())).id();
        world.spawn((
            DrivenBy(player),
            Transform::from_xyz(0.0, 0.7, 0.0),
            RigidBody::Dynamic,
            Collider::cuboid(1.8, 1.4, 4.5),
            LinearVelocity(Vec3::NEG_Z * 15.0),
            LockedAxes::ROTATION_LOCKED.lock_translation_y(),
        ));
        world.spawn((
            Police,
            Transform::from_xyz(0.0, 0.7, -10.0),
            RigidBody::Static,
            Collider::cuboid(1.8, 1.4, 4.5),
            CollisionEventsEnabled,
        ));
        app.finish();
        app.cleanup();

        let mut crimes = 0;
        for _ in 0..96 {
            app.update();
            crimes += app
                .world_mut()
                .resource_mut::<Messages<CrimeCommitted>>()
                .drain()
                .filter(|c| c.kind == CrimeKind::PoliceCollision)
                .count();
        }
        assert_eq!(crimes, 1);
    }
}
