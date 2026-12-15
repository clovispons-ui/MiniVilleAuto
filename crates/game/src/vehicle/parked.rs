//! Voitures garées le long des rues, vol (monter dans une voiture `Parked`) et alarme clignotante.

use avian3d::prelude::*;
use bevy::prelude::*;
use mapgen::parking::{self, overlaps_building, parking_spots};

use super::car_physics;
use crate::core::{
    CrimeCommitted, CrimeKind, EnterVehicleRequest, GameRng, MapData, Parked, RoadGraph, Stolen,
    Vehicle, VehicleInput, VehicleKind, XorShift64,
};

/// Un modèle de voiture-boîte.
struct Model {
    kind: VehicleKind,
    name: &'static str,
    value: u32,
    /// Largeur × hauteur × longueur (m).
    size: Vec3,
    color: Color,
    /// Part de ce modèle parmi les voitures garées.
    share: f32,
}

const MODELS: [Model; 3] = [
    Model {
        kind: VehicleKind::City,
        name: "Citadine",
        value: 800,
        size: Vec3::new(1.65, 1.45, 3.7),
        color: Color::srgb(0.95, 0.80, 0.20),
        share: 0.45,
    },
    Model {
        kind: VehicleKind::Sedan,
        name: "Berline",
        value: 1500,
        size: Vec3::new(1.8, 1.4, 4.5),
        color: Color::srgb(0.25, 0.30, 0.45),
        share: 0.35,
    },
    Model {
        kind: VehicleKind::Suv,
        name: "SUV",
        value: 2500,
        size: Vec3::new(2.0, 1.8, 4.8),
        color: Color::srgb(0.15, 0.40, 0.25),
        share: 0.20,
    },
];

/// Amortissement d'une voiture garée (1/s) : on la pousse, elle s'arrête vite.
const PARKED_LINEAR_DAMPING: f32 = 4.0;
const PARKED_ANGULAR_DAMPING: f32 = 6.0;
/// Pas de voiture garée à moins de cette distance du point d'apparition du joueur (m).
const SPAWN_CLEARANCE: f32 = 6.0;
/// Distance minimale aux murs invisibles (comme la touche R).
const EDGE_MARGIN: f32 = 2.5;
/// Probabilité qu'un vol déclenche l'alarme.
const ALARM_CHANCE: f32 = 0.5;
/// Durée du clignotement et nombre d'allumages par seconde.
const ALARM_SECS: f32 = 3.0;
const ALARM_BLINK_HZ: f32 = 4.0;
const ALARM_COLOR: Color = Color::srgb(1.0, 0.45, 0.0);

/// Matériau orange partagé par toutes les alarmes.
#[derive(Resource)]
pub(super) struct AlarmMaterial(Handle<StandardMaterial>);

/// Alarme en cours : temps restant et matériau normal de la voiture.
#[derive(Component)]
pub(super) struct Alarm {
    left: f32,
    base: Handle<StandardMaterial>,
}

/// Une voiture-boîte par place libre. Un mesh et un matériau par modèle, partagés.
pub(super) fn spawn_parked(
    mut commands: Commands,
    map: Res<MapData>,
    graph: Res<RoadGraph>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let looks: Vec<_> = MODELS
        .iter()
        .map(|m| {
            (
                meshes.add(Cuboid::new(m.size.x, m.size.y, m.size.z)),
                materials.add(m.color),
            )
        })
        .collect();
    commands.insert_resource(AlarmMaterial(materials.add(ALARM_COLOR)));

    // Modèles tirés avec une graine fixe : la même ville à chaque partie.
    let mut rng = XorShift64::new(parking::SEED ^ 0xCA75);
    let spots = parking_spots(&graph, parking::SEED);
    let total = spots.len();
    let mut spawned = 0;
    for spot in spots {
        let roll = rng.next_f32();
        let mut acc = 0.0;
        let i = MODELS
            .iter()
            .position(|m| {
                acc += m.share;
                roll < acc
            })
            .unwrap_or(MODELS.len() - 1);
        let m = &MODELS[i];
        let half = [m.size.x / 2.0, m.size.z / 2.0];
        let [x, z] = spot.pos;
        let near_spawn = Vec2::from(spot.pos).distance(Vec2::from(map.spawn)) < SPAWN_CLEARANCE;
        if near_spawn
            || !crate::map::is_playable(&map, spot.pos, EDGE_MARGIN)
            || overlaps_building(&spot, half, &map.buildings)
        {
            continue;
        }
        let [dx, dz] = spot.dir;
        commands.spawn((
            Name::new(m.name),
            Vehicle {
                kind: m.kind,
                value: m.value,
            },
            Parked,
            Mesh3d(looks[i].0.clone()),
            MeshMaterial3d(looks[i].1.clone()),
            Transform::from_xyz(x, m.size.y / 2.0, z).looking_to(Vec3::new(dx, 0.0, dz), Vec3::Y),
            car_physics(m.size),
            LinearDamping(PARKED_LINEAR_DAMPING),
            AngularDamping(PARKED_ANGULAR_DAMPING),
        ));
        spawned += 1;
    }
    info!(
        "{spawned} voitures garées ({} places retirées : bâtiment, bord ou apparition)",
        total - spawned
    );
}

/// Monter dans une voiture garée = vol : `Parked` → `Stolen`, `CrimeCommitted`, alarme 1 fois sur 2.
/// La voiture reçoit ses commandes et perd son amortissement (sinon sa vitesse serait bridée).
pub(super) fn steal(
    mut commands: Commands,
    mut requests: MessageReader<EnterVehicleRequest>,
    cars: Query<(&Transform, &MeshMaterial3d<StandardMaterial>), With<Parked>>,
    mut rng: ResMut<GameRng>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    for req in requests.read() {
        let Ok((tf, material)) = cars.get(req.vehicle) else {
            continue; // déjà volée : pas de nouveau crime
        };
        let alarm = rng.chance(ALARM_CHANCE);
        let mut car = commands.entity(req.vehicle);
        car.remove::<(Parked, LinearDamping, AngularDamping)>()
            .insert((Stolen, VehicleInput::default()));
        if alarm {
            car.insert(Alarm {
                left: ALARM_SECS,
                base: material.0.clone(),
            });
        }
        crimes.write(CrimeCommitted {
            kind: CrimeKind::CarTheft,
            pos: tf.translation,
            alarm,
        });
        info!("crime: CarTheft alarm={alarm}");
    }
}

/// Clignotement orange pendant `ALARM_SECS`, puis la voiture reprend sa couleur.
pub(super) fn blink_alarm(
    mut commands: Commands,
    time: Res<Time>,
    orange: Res<AlarmMaterial>,
    mut cars: Query<(Entity, &mut Alarm, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    for (car, mut alarm, mut material) in &mut cars {
        alarm.left -= time.delta_secs();
        let lit = alarm.left > 0.0 && (alarm.left * ALARM_BLINK_HZ * 2.0) as u32 % 2 == 1;
        let wanted = if lit { &orange.0 } else { &alarm.base };
        if material.0 != *wanted {
            material.0 = wanted.clone();
        }
        if alarm.left <= 0.0 {
            commands.entity(car).remove::<Alarm>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Premier E sur une voiture garée : vol et crime. Second E sur la même voiture : rien.
    #[test]
    fn stealing_twice_reports_one_crime() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<EnterVehicleRequest>()
            .add_message::<CrimeCommitted>()
            .insert_resource(GameRng(XorShift64::new(1)))
            .add_systems(Update, steal);
        let car = app
            .world_mut()
            .spawn((
                Parked,
                Transform::from_xyz(3.0, 0.7, -4.0),
                MeshMaterial3d::<StandardMaterial>(Handle::default()),
                LinearDamping(PARKED_LINEAR_DAMPING),
            ))
            .id();
        let crimes = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Messages<CrimeCommitted>>()
                .drain()
                .collect::<Vec<_>>()
        };

        app.world_mut()
            .write_message(EnterVehicleRequest { vehicle: car });
        app.update();
        let first = crimes(&mut app);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].kind, CrimeKind::CarTheft);
        assert_eq!(first[0].pos, Vec3::new(3.0, 0.7, -4.0));
        let e = app.world().entity(car);
        assert!(e.contains::<Stolen>() && e.contains::<VehicleInput>());
        assert!(!e.contains::<Parked>() && !e.contains::<LinearDamping>());
        assert_eq!(e.contains::<Alarm>(), first[0].alarm);

        app.world_mut()
            .write_message(EnterVehicleRequest { vehicle: car });
        app.update();
        assert!(crimes(&mut app).is_empty());
    }
}
