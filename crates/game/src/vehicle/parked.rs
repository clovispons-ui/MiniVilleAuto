//! Voitures garées le long des rues, vol (monter dans une voiture `Parked`) et alarme clignotante.

use avian3d::prelude::*;
use bevy::prelude::*;
use mapgen::parking::{self, overlaps_building, parking_spots};

use super::car_physics;
use super::catalog::{self, SPECS};
use super::fleet::Fleet;
use crate::core::{
    CrimeCommitted, CrimeKind, EnterVehicleRequest, GameRng, MapData, Model, Parked, RoadGraph,
    Stolen, Vehicle, VehicleHealth, VehicleInput, XorShift64,
};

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
/// Feux de détresse : barre orange à l'avant et à l'arrière, à cette hauteur (part de la carrosserie).
const HAZARD_HEIGHT: f32 = 0.45;

/// Alarme en cours : temps restant.
#[derive(Component)]
pub struct Alarm {
    left: f32,
}

/// Feux de détresse cachés d'une voiture garée (entité enfant, affichée pendant l'alarme).
#[derive(Component)]
pub(super) struct Hazard(Entity);

/// Une voiture glTF par place libre, tirée dans le catalogue selon le chic du quartier.
pub(super) fn spawn_parked(
    mut commands: Commands,
    map: Res<MapData>,
    graph: Res<RoadGraph>,
    fleet: Res<Fleet>,
    solids: Option<Res<crate::map::StreetSolids>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let bar = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let orange = materials.add(StandardMaterial {
        base_color: ALARM_COLOR,
        emissive: ALARM_COLOR.to_linear() * 4.0,
        ..default()
    });

    // Modèles tirés avec une graine fixe : la même ville à chaque partie.
    let mut rng = XorShift64::new(parking::SEED ^ 0xCA75);
    let chic = super::civilian::chic(&map);
    let spots = parking_spots(&graph, parking::SEED);
    let total = spots.len();
    let mut spawned = 0;
    let mut kinds = std::collections::BTreeMap::<String, usize>::new();
    for spot in spots {
        let chic = chic.at(spot.pos);
        let spec = catalog::pick_spec(&SPECS, chic, rng.next_f32());
        let m = &SPECS[spec];
        let paint = catalog::pick_paint(m.brand, rng.next_f32(), rng.next_f32());
        let size = fleet.size(m.body());
        let half = [size.x / 2.0, size.z / 2.0];
        let [x, z] = spot.pos;
        let near_spawn = Vec2::from(spot.pos).distance(Vec2::from(map.spawn)) < SPAWN_CLEARANCE;
        // Ni dans un lampadaire, un arbre, un banc ou une chaise de terrasse.
        let on_props = solids
            .as_ref()
            .is_some_and(|s| s.0.hits_rect(spot.pos, spot.dir, half));
        if near_spawn
            || !crate::map::is_playable(&map, spot.pos, EDGE_MARGIN)
            || overlaps_building(&spot, half, &map.buildings)
            || on_props
        {
            continue;
        }
        *kinds.entry(m.full_name()).or_default() += 1;
        let [dx, dz] = spot.dir;
        let y = (HAZARD_HEIGHT - 0.5) * size.y;
        let hazard =
            commands
                .spawn((Transform::default(), Visibility::Hidden))
                .with_children(|h| {
                    for end in [-0.5, 0.5] {
                        h.spawn((
                            Mesh3d(bar.clone()),
                            MeshMaterial3d(orange.clone()),
                            Transform::from_xyz(0.0, y, end * (size.z + 0.04))
                                .with_scale(Vec3::new(size.x * 0.8, 0.12, 0.06)),
                        ));
                    }
                })
                .id();
        let car = commands
            .spawn((
                Name::new(m.full_name()),
                Vehicle {
                    kind: m.kind,
                    value: m.value,
                },
                m.handling,
                Model { spec, paint },
                VehicleHealth::default(),
                Parked,
                Transform::from_xyz(x, size.y / 2.0, z).looking_to(Vec3::new(dx, 0.0, dz), Vec3::Y),
                Visibility::default(),
                car_physics(size),
                LinearDamping(PARKED_LINEAR_DAMPING),
                AngularDamping(PARKED_ANGULAR_DAMPING),
                Hazard(hazard),
            ))
            .add_child(hazard)
            .id();
        fleet.attach(&mut commands, car, m.body(), paint);
        spawned += 1;
    }
    info!("catalogue : {kinds:?}");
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
    cars: Query<&Transform, With<Parked>>,
    mut rng: ResMut<GameRng>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    for req in requests.read() {
        let Ok(tf) = cars.get(req.vehicle) else {
            continue; // déjà volée : pas de nouveau crime
        };
        let alarm = rng.chance(ALARM_CHANCE);
        let mut car = commands.entity(req.vehicle);
        car.remove::<(Parked, LinearDamping, AngularDamping)>()
            .insert((Stolen, VehicleInput::default()));
        if alarm {
            car.insert(Alarm { left: ALARM_SECS });
        }
        crimes.write(CrimeCommitted {
            kind: CrimeKind::CarTheft,
            pos: tf.translation,
            alarm,
        });
        info!("crime: CarTheft alarm={alarm}");
    }
}

/// Feux de détresse clignotants pendant `ALARM_SECS`, puis éteints.
pub(super) fn blink_alarm(
    mut commands: Commands,
    time: Res<Time>,
    mut cars: Query<(Entity, &mut Alarm, Option<&Hazard>)>,
    mut lights: Query<&mut Visibility>,
) {
    for (car, mut alarm, hazard) in &mut cars {
        alarm.left -= time.delta_secs();
        let lit = alarm.left > 0.0 && (alarm.left * ALARM_BLINK_HZ * 2.0) as u32 % 2 == 1;
        // Une voiture de mission n'a pas ce cube : son alarme s'arrête quand même.
        if let Some(mut vis) = hazard.and_then(|h| lights.get_mut(h.0).ok()) {
            vis.set_if_neq(if lit {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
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
