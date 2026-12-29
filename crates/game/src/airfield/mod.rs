//! Terrain d'aviation : l'aéroport et la base militaire, à l'ouest de la ville. Le plan vient de
//! `mapgen::airfield` et sa place du profil de ville ; une ville sans `airfield` n'a rien ici.
//!
//! - `site` : le décor (maillages et boîtes solides), sans Bevy ;
//! - `models` : avions, hélicoptères, char, camion, générés par le code ;
//! - `flight` : règles de vol et obstacles, sans Bevy ;
//! - `aircraft` : monter, piloter, s'écraser, tirer ;
//! - `hull`, `cabin` : la coque d'un avion de ligne percée à sa porte, et sa cabine visitable ;
//! - `circuit` : l'avion de ligne qui atterrit, se gare et repart ;
//! - `base` : zone interdite, soldats, alerte, caisses ;
//! - `tank` : le char ;
//! - `terminal` : l'intérieur de l'aérogare, ses gens et ses allées ;
//! - `levels` : l'étage de l'aérogare, ses escaliers, ses tapis roulants et ses passerelles ;
//! - `checkpoint` : le contrôle de sûreté, ses portiques et la consigne.

mod aircraft;
mod base;
mod cabin;
mod checkpoint;
mod circuit;
mod flight;
mod hull;
mod levels;
pub(crate) mod models;
mod site;
mod tank;
mod terminal;

use avian3d::prelude::*;
use bevy::prelude::*;
use mapgen::airfield::{self as plan, AirfieldProfile};

use crate::core::{AppState, GameLayer, MapData};
use crate::map::{LampPosts, LodCell, LodKind, MeshData, NightLit, to_mesh};
use crate::world::Ambience;

pub(crate) use aircraft::{Aircraft, Airspace, OUT_OF_REACH, stand};
pub(crate) use levels::{TerminalLevels, UNDERSIDE};
pub(crate) use tank::Tank;
pub(crate) use terminal::strips;

/// Éclat des feux et enseignes : discrets le jour, vifs la nuit (HDR : le bloom fait le halo).
const GLOW_DAY: f32 = 0.55;
const GLOW_NIGHT: f32 = 3.2;
/// Bas et haut (m) des passerelles d'embarquement.
const BRIDGE_Y: [f32; 2] = [3.05, 6.5];
/// Tour d'antenne du radar (rad/s).
const RADAR_SPEED: f32 = 0.9;

/// Le terrain de la ville choisie, s'il y en a un.
pub(crate) fn profile() -> Option<&'static AirfieldProfile> {
    crate::city::profile().airfield.as_ref()
}

/// Murs du terrain vus du dessus, en segments : les passants et les agents, qui marchent sans
/// moteur physique, les contournent comme ceux de la ville.
pub(crate) fn walls() -> Vec<(Vec2, Vec2)> {
    profile().map(walls_of).unwrap_or_default()
}

fn walls_of(profile: &AirfieldProfile) -> Vec<(Vec2, Vec2)> {
    let mut solids = site::build(profile).solids;
    let mid: Vec2 = profile.at(terminal::CENTER).into();
    solids.extend(terminal::interior(&profile.names).solids.iter().map(|b| {
        let place = |p: [f32; 3]| Vec3::new(mid.x + p[0], p[1], mid.y + p[2]);
        site::Solid {
            min: place(b.min),
            max: place(b.max),
        }
    }));
    let low = solids.iter().filter(|b| b.min.y < 1.5 && b.max.y > 0.4);
    low.flat_map(|b| ring(b.min.xz(), b.max.xz())).collect()
}

/// Les quatre côtés d'un rectangle.
fn ring(a: Vec2, c: Vec2) -> impl Iterator<Item = (Vec2, Vec2)> {
    let ring = [a, Vec2::new(c.x, a.y), c, Vec2::new(a.x, c.y)];
    (0..4).map(move |i| (ring[i], ring[(i + 1) % 4]))
}

/// Ce point est-il à l'abri de la pluie : dans l'aérogare, sous son auvent ou dans un hangar ?
pub(crate) fn under_roof(at: Vec2) -> bool {
    let Some(p) = profile() else { return false };
    if !p.zone().contains(at.into()) {
        return false;
    }
    let hangars = plan::CIVIL_HANGARS.iter().chain(&plan::BASE_HANGARS);
    let sheds = plan::JET_SHELTERS.iter().chain(&plan::BUNKERS);
    terminal::covers(p, at) || hangars.chain(sheds).any(|b| p.rect(*b).contains(at.into()))
}

/// Et en hauteur ? Un avion qui passe au-dessus de l'aérogare est sous la pluie.
pub(crate) fn sheltered(at: Vec3) -> bool {
    at.y < plan::HANGAR_H && under_roof(at.xz())
}

/// Matériaux communs au décor et aux appareils.
#[derive(Resource)]
struct Paints {
    /// Couleurs de sommets, mat (bâtiments) et satiné (carlingues).
    matte: Handle<StandardMaterial>,
    glossy: Handle<StandardMaterial>,
    glow: Handle<StandardMaterial>,
    /// Carcasse brûlée.
    burnt: Handle<StandardMaterial>,
}

/// Une pièce qui tourne toute seule autour de Y.
#[derive(Component)]
struct Turning(f32);

pub struct AirfieldPlugin;

impl Plugin for AirfieldPlugin {
    fn build(&self, app: &mut App) {
        if profile().is_none() {
            return;
        }
        app.add_systems(OnExit(AppState::Loading), spawn_site)
            .add_systems(Update, (glow_at_night, turn_parts));
        aircraft::plugin(app);
        base::plugin(app);
        cabin::plugin(app);
        checkpoint::plugin(app);
        circuit::plugin(app);
        tank::plugin(app);
        terminal::plugin(app);
        levels::plugin(app);
    }
}

/// Construit le décor, une fois, à la fin du chargement.
fn spawn_site(
    mut commands: Commands,
    map: Res<MapData>,
    lit: Option<Res<NightLit>>,
    mut posts: Option<ResMut<LampPosts>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(profile) = profile() else { return };
    let start = std::time::Instant::now();
    let site = site::build(profile);
    let matte = materials.add(StandardMaterial {
        perceptual_roughness: 0.85,
        ..default()
    });
    let glossy = materials.add(StandardMaterial {
        perceptual_roughness: 0.38,
        metallic: 0.25,
        ..default()
    });
    let glow = materials.add(StandardMaterial {
        unlit: true,
        ..default()
    });
    let mut tris = 0;
    let mut add = |d: MeshData| {
        tris += d.indices.len() / 3;
        Mesh3d(meshes.add(to_mesh(d)))
    };

    // Sols : les matériaux de la ville, qui se mouillent avec elle.
    if let Some(lit) = &lit
        && let [asphalt, _, _, grass, _, concrete] = lit.grounds.as_slice()
    {
        for (name, mesh, material) in [
            ("Terrain : herbe", site.grass, grass),
            ("Terrain : dalles", site.slabs, concrete),
            ("Terrain : bitume", site.tarmac, asphalt),
        ] {
            commands.spawn((
                Name::new(name),
                add(mesh),
                MeshMaterial3d(material.clone()),
                bevy::light::NotShadowCaster,
            ));
        }
    }
    for ((cx, cz), cell) in site.cells {
        let center = Vec2::from(profile.at([
            (cx as f32 + 0.5) * site::CELL,
            (cz as f32 + 0.5) * site::CELL,
        ]));
        let mut root = commands.spawn((
            Name::new(format!("Terrain {cx},{cz}")),
            Transform::default(),
            Visibility::Inherited,
            LodCell {
                center,
                kind: LodKind::Buildings,
                visible: true,
            },
        ));
        root.with_children(|parent| {
            if !cell.solid.is_empty() {
                parent.spawn((add(cell.solid), MeshMaterial3d(matte.clone())));
            }
            if !cell.glow.is_empty() {
                parent.spawn((
                    add(cell.glow),
                    MeshMaterial3d(glow.clone()),
                    bevy::light::NotShadowCaster,
                ));
            }
        });
    }

    // Antenne du radar, au sommet de son bâtiment.
    let [x, z] = profile.at(plan::RADAR);
    let mut dish = MeshData::default();
    models::radar_dish(&mut dish);
    commands.spawn((
        Name::new("Antenne radar"),
        add(dish),
        MeshMaterial3d(matte.clone()),
        Transform::from_xyz(x, 11.0, z),
        Turning(RADAR_SPEED),
    ));

    // Une boîte fixe par solide, réunies par case : la physique ne teste que les voisines.
    let mut by_cell: std::collections::HashMap<(i32, i32), Vec<(Vec3, Quat, Collider)>> =
        std::collections::HashMap::new();
    for b in &site.solids {
        let (mid, size) = ((b.min + b.max) / 2.0, b.max - b.min);
        let key = ((mid.x / site::CELL).floor(), (mid.z / site::CELL).floor());
        by_cell
            .entry((key.0 as i32, key.1 as i32))
            .or_default()
            .push((
                mid,
                Quat::IDENTITY,
                Collider::cuboid(size.x, size.y, size.z),
            ));
    }
    for ((cx, cz), shapes) in by_cell {
        commands.spawn((
            Name::new(format!("Murs du terrain {cx},{cz}")),
            RigidBody::Static,
            Collider::compound(shapes),
            CollisionLayers::new(
                GameLayer::Building,
                [GameLayer::Vehicle, GameLayer::Player, GameLayer::Police],
            ),
        ));
    }
    if let Some(posts) = &mut posts {
        posts.0.extend(&site.lamps);
    }
    info!(
        "terrain d'aviation : {tris} triangles, {} boîtes, {} ms",
        site.solids.len(),
        start.elapsed().as_millis()
    );
    // Les passerelles d'embarquement sont bâties avec l'aérogare, pas avec le terrain.
    let bridges = (0..plan::GATES.len()).flat_map(|i| [levels::corridor(i), levels::cab(i)]);
    let mut solids = site.solids;
    solids.extend(bridges.map(|[u0, v0, u1, v1]| {
        let ([x0, z0], [x1, z1]) = (profile.at([u0, v0]), profile.at([u1, v1]));
        site::Solid {
            min: Vec3::new(x0, BRIDGE_Y[0], z0),
            max: Vec3::new(x1, BRIDGE_Y[1], z1),
        }
    }));
    commands.insert_resource(aircraft::Airspace::new(&map, profile, &solids));
    let burnt = materials.add(StandardMaterial {
        base_color: Color::srgb(0.12, 0.11, 0.10),
        perceptual_roughness: 0.95,
        ..default()
    });
    commands.insert_resource(Paints {
        matte,
        glossy,
        glow,
        burnt,
    });
}

fn glow_at_night(
    ambience: Res<Ambience>,
    paints: Option<Res<Paints>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut last: Local<Option<f32>>,
) {
    let Some(paints) = paints else { return };
    let night = ambience.night.clamp(0.0, 1.0);
    if last.is_some_and(|l| (l - night).abs() < 0.01) {
        return;
    }
    *last = Some(night);
    if let Some(mut m) = materials.get_mut(&paints.glow) {
        let k = GLOW_DAY + (GLOW_NIGHT - GLOW_DAY) * night;
        m.base_color = LinearRgba::rgb(k, k, k).into();
    }
}

fn turn_parts(time: Res<Time>, mut parts: Query<(&Turning, &mut Transform)>) {
    for (turning, mut tf) in &mut parts {
        tf.rotate_local_y(turning.0 * time.delta_secs());
    }
}
