//! Chargement de la map et rendu : un mesh fusionné par chunk de 100 m et par matériau.
//! Avec la feature `dev`, F2 dessine le graphe routier (`debug`).

mod bounds;
#[cfg(feature = "dev")]
mod debug;
mod facade;
mod geometry;
mod landmarks;
mod quality;
mod roof;

pub use quality::Quality;
use quality::{apply_quality, spawn_lights};

use std::collections::HashMap;

use avian3d::prelude::{Collider, CollisionLayers, RigidBody};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use geometry::{MeshData, chunk_of, ring_centroid};
use mapgen::types::MapFile;

use crate::core::{AppState, GameLayer, MapData, RoadGraph};

/// Marque les murs invisibles des bords : la caméra les ignore (elle ne heurte que les bâtiments).
#[derive(Component)]
pub struct Boundary;

/// Fichier de map, lu une fois au démarrage.
const MAP_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/map/libourne.json"
);

const ROAD_Y: f32 = 0.02;
const WATER_Y: f32 = -1.5;
/// Retrait du mur invisible par rapport au bord de l'eau (côté terre), et sa hauteur.
const WATER_SETBACK: f32 = 0.5;
const BOUNDARY_H: f32 = 4.0;
/// Barrières : longueur d'une rayure, épaisseur, hauteur.
const BARRIER_STRIPE: f32 = 1.0;
const BARRIER_THICK: f32 = 0.3;
const BARRIER_H: f32 = 1.1;
/// Côtés des disques posés à chaque sommet de route (bouchent les joints).
const DISC_SIDES: u32 = 10;

const GROUND_COLOR: Color = Color::srgb(0.76, 0.70, 0.58);
const ROAD_COLOR: Color = Color::srgb(0.18, 0.18, 0.20);
const WATER_COLOR: Color = Color::srgb(0.12, 0.32, 0.60);
/// Teintes des façades (une par bâtiment, choisie par hash de l'id) : crème, ocres, gris clair.
const FACADE_TINTS: [Color; 5] = [
    Color::srgb(0.93, 0.87, 0.74),
    Color::srgb(0.90, 0.80, 0.62),
    Color::srgb(0.86, 0.72, 0.52),
    Color::srgb(0.80, 0.79, 0.76),
    Color::srgb(0.95, 0.91, 0.83),
];
/// Part de blanc mélangée à la teinte pour le bandeau de corniche.
const CORNICE_LIGHTEN: f32 = 0.45;
/// Filtrage anisotrope de l'atlas (façades vues en biais depuis la rue).
const FACADE_ANISOTROPY: u16 = 4;
/// Tuiles des toits à deux pans : une nuance par bâtiment (hash de l'id).
const TILE_COLORS: [Color; 4] = [
    Color::srgb(0.66, 0.31, 0.20),
    Color::srgb(0.72, 0.38, 0.25),
    Color::srgb(0.60, 0.29, 0.21),
    Color::srgb(0.70, 0.34, 0.24),
];
/// Toits plats : tuile foncée.
const FLAT_ROOF_COLOR: Color = Color::srgb(0.36, 0.22, 0.17);
const QUAY_COLOR: Color = Color::srgb(0.55, 0.50, 0.42);
const BARRIER_RED: Color = Color::srgb(0.80, 0.08, 0.08);
const BARRIER_WHITE: Color = Color::srgb(0.92, 0.92, 0.92);

/// Vrai si `p` est un endroit sûr pour poser le joueur ou une voiture : dans la zone jouable,
/// hors de l'eau, à plus de `margin` m des murs invisibles.
pub fn is_playable(map: &MapData, p: [f32; 2], margin: f32) -> bool {
    bounds::is_playable(&map.play_bbox, &map.water, WATER_SETBACK, margin, p)
}

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Quality>()
            .add_systems(Startup, (load_map, spawn_lights))
            .register_type::<Quality>()
            .add_systems(Update, apply_quality)
            // Une seule fois : revenir au menu ou dans `Playing` (nouvelle session) garde la map.
            .add_systems(
                OnTransition {
                    exited: AppState::Loading,
                    entered: AppState::MainMenu,
                },
                (spawn_map, landmarks::spawn_landmarks),
            );
        #[cfg(feature = "dev")]
        app.init_resource::<debug::ShowGraph>().add_systems(
            Update,
            (debug::toggle_graph, debug::draw_graph).run_if(in_state(AppState::Playing)),
        );
    }
}

/// Lit le fichier de map, l'insère comme ressource, puis passe au menu principal.
fn load_map(mut commands: Commands, mut next: ResMut<NextState<AppState>>) {
    // Archive de playtest : `assets/` à côté du binaire ; sinon le dépôt (`cargo run`).
    let packaged = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("assets/map/libourne.json")))
        .filter(|p| p.is_file());
    let path = packaged.unwrap_or_else(|| MAP_PATH.into());
    info!("Map lue dans {}", path.display());
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "map introuvable ({}) : {e}. Lance `cargo run -p mapgen --release`.",
            path.display()
        )
    });
    let map: MapFile =
        serde_json::from_str(&text).expect("libourne.json illisible : régénère la map avec mapgen");
    assert_eq!(
        map.version,
        mapgen::types::MAP_VERSION,
        "mauvaise version de map : régénère-la avec mapgen"
    );
    commands.insert_resource(RoadGraph(map.graph.clone()));
    commands.insert_resource(MapData(map));
    next.set(AppState::MainMenu);
}

/// Convertit un `MeshData` en `Mesh` Bevy.
fn to_mesh(d: MeshData) -> Mesh {
    let mut m = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, d.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, d.normals)
    .with_inserted_indices(Indices::U32(d.indices));
    if !d.uvs.is_empty() {
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, d.uvs);
    }
    if !d.colors.is_empty() {
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, d.colors);
    }
    m
}

/// Atlas de façade généré dans le code (avec ses mipmaps), répété horizontalement.
fn facade_image() -> Image {
    let (data, levels) = facade::facade_atlas();
    let size = Extent3d {
        width: facade::ATLAS_SIZE,
        height: facade::ATLAS_SIZE,
        depth_or_array_layers: 1,
    };
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    let mut sampler = ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    };
    sampler.set_anisotropic_filter(FACADE_ANISOTROPY);
    image.sampler = ImageSampler::Descriptor(sampler);
    image
}

/// Collider trimesh des murs d'un chunk (`None` si le mesh est vide ou refusé par avian).
fn wall_collider(d: &MeshData) -> Option<Collider> {
    let vertices = d.positions.iter().map(|&p| Vec3::from(p)).collect();
    let triangles = d.indices.as_chunks::<3>().0.to_vec();
    Collider::try_trimesh(vertices, triangles)
        .inspect_err(|e| warn!("collider de murs refusé : {e:?}"))
        .ok()
}

/// Construit tous les meshes de la ville.
fn spawn_map(
    mut commands: Commands,
    map: Res<MapData>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    // Murs : texture × couleur de sommet (teinte du bâtiment), base blanche.
    let wall = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(facade_image())),
        perceptual_roughness: 0.95,
        ..default()
    });
    let mut mat = |color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.95,
            ..default()
        })
    };
    let (ground, road, water, roof) = (
        mat(GROUND_COLOR),
        mat(ROAD_COLOR),
        mat(WATER_COLOR),
        mat(Color::WHITE), // toits : couleur de sommet (tuile)
    );
    let (quay, red, white) = (mat(QUAY_COLOR), mat(BARRIER_RED), mat(BARRIER_WHITE));

    // `casts_shadow = false` pour le sol, l'eau et les routes : rien à ombrer dessous.
    let mut spawn =
        |name: &str, data: MeshData, material: &Handle<StandardMaterial>, casts_shadow: bool| {
            if !data.is_empty() {
                let mut e = commands.spawn((
                    Name::new(name.to_string()),
                    Mesh3d(meshes.add(to_mesh(data))),
                    MeshMaterial3d(material.clone()),
                ));
                if !casts_shadow {
                    e.insert(NotShadowCaster);
                }
            }
        };

    // Sol et eau : quelques gros polygones, un mesh chacun (les trous sont gérés par earcut).
    let areas = |areas: &[mapgen::types::Area], y| {
        let mut d = MeshData::default();
        for a in areas {
            d.add_flat_polygon(&a.outer, &a.holes, y);
        }
        d
    };
    spawn("Ground", areas(&map.ground, 0.0), &ground, false);
    spawn("Water", areas(&map.water, WATER_Y), &water, false);

    // Parois de quai, de l'eau au sol. Anneaux inversés : la face visible regarde l'eau.
    let mut quays = MeshData::default();
    for a in &map.water {
        for ring in std::iter::once(&a.outer).chain(&a.holes) {
            let rev: Vec<_> = ring.iter().rev().copied().collect();
            quays.add_walls_between(&rev, WATER_Y, 0.0);
        }
    }
    spawn("Quays", quays, &quay, false);

    // Bords : murs invisibles (zone jouable + eau en retrait), barrières aux routes coupées.
    let rings = bounds::boundary_rings(&map.play_bbox, &map.water, WATER_SETBACK);
    let (mut reds, mut whites) = (MeshData::default(), MeshData::default());
    for b in bounds::barriers(&map.roads, &rings) {
        for (i, stripe) in bounds::barrier_stripes(&b, BARRIER_STRIPE, BARRIER_THICK)
            .iter()
            .enumerate()
        {
            let d = if i % 2 == 0 { &mut reds } else { &mut whites };
            d.add_walls(stripe, BARRIER_H);
            d.add_flat_polygon(stripe, &[], BARRIER_H);
        }
    }
    spawn("Barriers red", reds, &red, true);
    spawn("Barriers white", whites, &white, true);
    let mut walls = MeshData::default();
    for ring in &rings {
        walls.add_walls(ring, BOUNDARY_H);
    }
    let boundary = wall_collider(&walls);

    // Bâtiments : murs texturés, murs simples (collider) et toits fusionnés par chunk.
    // Teinte, décalage des travées et nuance de tuile tirés du hash de l'id.
    let linear = |c: Color| c.to_linear().to_f32_array();
    let light = linear(Color::WHITE);
    let mut buildings: HashMap<(i32, i32), [MeshData; 3]> = HashMap::new();
    let mut gabled = 0;
    let stone: Vec<&str> = landmarks::stone_buildings(&map)
        .iter()
        .map(|b| b.id.as_str())
        .collect();
    for b in &map.buildings {
        let [walls, plain, roofs] = buildings
            .entry(chunk_of(ring_centroid(&b.outer)))
            .or_default();
        let h = facade::building_hash(&b.id);
        let landmark = stone.contains(&b.id.as_str());
        let tint = linear(if landmark {
            landmarks::STONE
        } else {
            FACADE_TINTS[(h % FACADE_TINTS.len() as u64) as usize]
        });
        let cornice = std::array::from_fn(|i| tint[i] + (light[i] - tint[i]) * CORNICE_LIGHTEN);
        let offset = ((h >> 8) % facade::ATLAS_COLS as u64) as f32;
        for ring in std::iter::once(&b.outer).chain(&b.holes) {
            walls.add_facade(ring, b.wall_h, offset, tint, cornice);
            plain.add_walls(ring, b.wall_h);
        }
        let tile = linear(if landmark {
            landmarks::SLATE
        } else {
            TILE_COLORS[((h >> 16) % TILE_COLORS.len() as u64) as usize]
        });
        let colors = roof::RoofColors {
            tint,
            cornice,
            tile,
            flat: linear(FLAT_ROOF_COLOR),
        };
        gabled += usize::from(roof::add_roof(walls, roofs, b, colors));
    }
    info!("toits : {gabled} à deux pans sur {}", map.buildings.len());
    let mut wall_colliders = Vec::new();
    for ((cx, cz), [walls, plain, roofs]) in buildings {
        if let Some(c) = wall_collider(&plain) {
            wall_colliders.push((format!("Wall collider {cx},{cz}"), c));
        }
        spawn(&format!("Walls {cx},{cz}"), walls, &wall, true);
        spawn(&format!("Roofs {cx},{cz}"), roofs, &roof, true);
    }

    // Routes : un quad par segment, un disque par sommet, fusionnés par chunk.
    let mut roads: HashMap<(i32, i32), MeshData> = HashMap::new();
    for r in &map.roads {
        for w in r.points.windows(2) {
            let mid = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
            roads
                .entry(chunk_of(mid))
                .or_default()
                .add_road_segment(w[0], w[1], r.width, ROAD_Y);
        }
        for p in &r.points {
            roads
                .entry(chunk_of(*p))
                .or_default()
                .add_disc(*p, r.width / 2.0, DISC_SIDES, ROAD_Y);
        }
    }
    for ((cx, cz), data) in roads {
        spawn(&format!("Roads {cx},{cz}"), data, &road, false);
    }

    // Murs invisibles : couche Building (tout le monde s'y cogne), marqués `Boundary`.
    if let Some(c) = boundary {
        commands.spawn((
            Name::new("Boundary"),
            Boundary,
            RigidBody::Static,
            c,
            CollisionLayers::new(
                GameLayer::Building,
                [GameLayer::Vehicle, GameLayer::Player, GameLayer::Police],
            ),
        ));
    }

    // Un collider statique par chunk, murs seulement (les toits ne bloquent personne).
    for (name, collider) in wall_colliders {
        commands.spawn((
            Name::new(name),
            RigidBody::Static,
            collider,
            CollisionLayers::new(
                GameLayer::Building,
                [GameLayer::Vehicle, GameLayer::Player, GameLayer::Police],
            ),
        ));
    }
}
