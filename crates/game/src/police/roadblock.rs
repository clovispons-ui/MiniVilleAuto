//! Barrages (P44). À 3 étoiles ou plus, la police coupe la route devant le joueur (seulement si
//! elle le voit : il faut connaître sa direction) : deux voitures
//! en travers d'une rue qui mène à lui (un nœud du graphe devant sa direction, relié au sien par
//! un chemin A*) et deux agents derrière. Un barrage est retiré quand il est trop loin ou quand la
//! recherche s'arrête ; un autre est posé plus loin devant le joueur.

use avian3d::prelude::*;
use bevy::prelude::*;
use mapgen::parking::{ParkingSpot, overlaps_building};

use super::officers::{Origin, spawn_officer, unseen, yaw_to};
use super::rules::response;
use super::{DrivenCar, POLICE_SIZE, SearchZone, ai, lane_empty, target_state, xz};
use crate::core::{
    GameLayer, GameRng, GameSet, MapData, Player, Police, RoadGraph, VehicleHealth, WantedLevel,
};
use crate::map::streets::Streets;
use crate::player::rig::RigFactory;
use crate::vehicle::fleet::{self, Fleet};

/// Distance (m) devant le joueur où l'on cherche un nœud, et demi-angle du cône (degrés).
const AHEAD_RANGE: (f32, f32) = (90.0, 220.0);
const CONE_DEG: f32 = 40.0;
/// Au-delà (m), un barrage est retiré.
const KEEP_DIST: f32 = 300.0;
/// Délai (s) entre deux tentatives de pose, et nombre d'essais par tentative.
const TRY_EVERY: f32 = 3.0;
const TRIES: usize = 8;
/// Les deux voitures se touchent en travers : chacune est à ce décalage (m) du centre.
const CAR_OFFSET: f32 = 2.4;
/// Distance minimale (m) entre deux barrages, et marge au bord de la map.
const SPACING: f32 = 60.0;
const EDGE_MARGIN: f32 = 3.0;
/// Les agents se tiennent derrière le barrage, à cette distance (m) du centre.
const OFFICER_BEHIND: f32 = 3.5;
/// Vitesse (m/s) au-dessus de laquelle on se fie à la direction de déplacement plutôt qu'à la caméra.
const HEADING_MIN_SPEED: f32 = 3.0;

#[derive(Component)]
pub(super) struct Roadblock;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        manage_roadblocks
            .in_set(GameSet::Ai)
            .run_if(in_state(crate::core::AppState::Playing)),
    );
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn manage_roadblocks(
    mut commands: Commands,
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    (graph, streets): (Res<RoadGraph>, Res<Streets>),
    map: Res<MapData>,
    fleet: Option<Res<Fleet>>,
    mut people: RigFactory,
    mut rng: ResMut<GameRng>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    driven: Query<DrivenCar>,
    inside: Res<crate::interior::Inside>,
    cam: Single<&Transform, (crate::core::MainCamera, Without<Roadblock>)>,
    blocks: Query<(Entity, &Transform, &VehicleHealth), With<Roadblock>>,
    spatial: SpatialQuery,
    zone: Res<SearchZone>,
    mut wait: Local<f32>,
) {
    let (target3, velocity) = target_state(*player, &driven, &inside);
    let target = xz(target3);
    let wanted_cars = response(wanted.stars).roadblocks * 2;
    let mut count = 0;
    for (e, tf, hp) in &blocks {
        // Une épave ne barre plus rien : elle ne compte plus. Rien ne s'efface à la vue du joueur.
        let useless = wanted_cars == 0 || hp.hp <= 0.0;
        let far = xz(tf.translation).distance(target) > KEEP_DIST;
        if far || (useless && unseen(&cam, &spatial, tf.translation)) {
            commands.entity(e).despawn();
        } else if !useless {
            count += 1;
        }
    }
    *wait -= time.delta_secs();
    let Some(fleet) = fleet else {
        return;
    };
    if count >= wanted_cars || *wait > 0.0 || !zone.known {
        return;
    }
    *wait = TRY_EVERY;
    let moving = xz(velocity);
    let heading = if moving.length() > HEADING_MIN_SPEED {
        moving.normalize()
    } else {
        xz(*cam.forward()).normalize_or(Vec2::NEG_Y)
    };
    let nodes: Vec<Vec2> = graph.nodes.iter().map(|&p| Vec2::from(p)).collect();
    // Devant : l'angle avec la direction opposée dépasse 180° - cône.
    let mut candidates = ai::spawn_candidates(
        &nodes,
        target,
        -heading,
        AHEAD_RANGE,
        (180.0 - CONE_DEG).to_radians(),
    );
    for _ in 0..TRIES {
        if candidates.is_empty() {
            return;
        }
        let k = ((rng.next_f32() * candidates.len() as f32) as usize).min(candidates.len() - 1);
        let node = candidates.swap_remove(k);
        let at = nodes[node];
        let free = blocks
            .iter()
            .all(|(_, t, _)| xz(t.translation).distance(at) > SPACING);
        if !free || !crate::map::is_playable(&map, at.into(), EDGE_MARGIN) {
            continue;
        }
        // Rien ne surgit à la vue du joueur : un carrefour caché, ou derrière lui.
        if !streets.reaches(node) || !unseen(&cam, &spatial, Vec3::new(at.x, 1.0, at.y)) {
            continue;
        }
        // Direction de la rue, vers le joueur ; les voitures se mettent en travers.
        let along = ai::spawn_heading(&graph, node as u32, target)
            .unwrap_or(target - at)
            .normalize_or(Vec2::NEG_Y);
        let across = Vec2::new(-along.y, along.x);
        let half = [POLICE_SIZE.z / 2.0, POLICE_SIZE.x / 2.0];
        let spots = [1.0_f32, -1.0].map(|side| {
            let pos = at + across * side * CAR_OFFSET;
            ParkingSpot {
                pos: pos.into(),
                dir: across.into(),
            }
        });
        if spots
            .iter()
            .any(|s| overlaps_building(s, half, &map.buildings))
            || spots
                .iter()
                .any(|s| !lane_empty(&spatial, Vec2::from(s.pos), across))
        {
            continue;
        }
        for spot in &spots {
            spawn_car(&mut commands, &fleet, Vec2::from(spot.pos), across);
        }
        for side in [-1.0_f32, 1.0] {
            spawn_officer(
                &mut commands,
                &mut people,
                at - along * OFFICER_BEHIND + across * side * CAR_OFFSET,
                yaw_to(along),
                wanted.stars,
                Origin::Post,
                rng.next_u64(),
            );
        }
        info!(
            "barrage posé au nœud {node} ({:.0}, {:.0}), à {:.0} m",
            at.x,
            at.y,
            at.distance(target)
        );
        return;
    }
}

/// Une voiture de barrage : immobile (corps statique), solide pour le joueur et les voitures.
fn spawn_car(commands: &mut Commands, fleet: &Fleet, pos: Vec2, facing: Vec2) {
    let car = commands
        .spawn((
            Name::new("Barrage"),
            Roadblock,
            Police,
            VehicleHealth::default(),
            Transform::from_xyz(pos.x, POLICE_SIZE.y / 2.0, pos.y)
                .looking_to(Vec3::new(facing.x, 0.0, facing.y), Vec3::Y),
            Visibility::default(),
            RigidBody::Static,
            Collider::cuboid(POLICE_SIZE.x, POLICE_SIZE.y, POLICE_SIZE.z),
            CollisionLayers::new(
                GameLayer::Police,
                [GameLayer::Player, GameLayer::Vehicle, GameLayer::Police],
            ),
            CollisionEventsEnabled,
        ))
        .id();
    fleet.attach(commands, car, fleet::POLICE, 0);
}
