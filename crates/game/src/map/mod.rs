//! Chargement de la map et rendu : un mesh fusionné par chunk de 100 m et par matériau.
//! Avec la feature `dev`, F2 dessine le graphe routier (`debug`).

mod balcony;
mod bounds;
#[cfg(feature = "dev")]
mod debug;
mod decals;
mod dynres;
mod facade;
mod facade_mat;
mod geometry;
mod horizon;
mod landmarks;
mod neon;
mod props;
mod puddles;
mod quality;
mod roads;
mod roof;
pub(crate) mod shops;

pub use horizon::{DistantLights, HorizonVisuals, update_lod_cells};
pub use quality::{Quality, Sun, fog_end, hdr_on};
use quality::{apply_quality, follow_camera, spawn_lights, sync_life_grading};

use std::collections::HashMap;
use std::path::PathBuf;

use avian3d::prelude::{Collider, CollisionLayers, RigidBody};
use bevy::asset::RenderAssetUsages;
use bevy::image::{
    CompressedImageFormats, ImageAddressMode, ImageSampler, ImageSamplerDescriptor, ImageType,
};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
pub(crate) use geometry::MeshData;
use geometry::{chunk_of, ring_centroid};
use mapgen::types::MapFile;

use crate::core::{AppState, GameLayer, MapData, RoadGraph, SignalPhase, TrafficLights};
use crate::hud::LoadingProgress;

/// Marque les murs invisibles des bords : la caméra les ignore (elle ne heurte que les bâtiments).
#[derive(Component)]
pub struct Boundary;

/// Dossier `assets/` du dépôt (utilisé par `cargo run`).
const REPO_ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets");

const WATER_Y: f32 = -1.5;
/// Retrait du mur invisible par rapport au bord de l'eau (côté terre), et sa hauteur.
const WATER_SETBACK: f32 = 0.5;
const BOUNDARY_H: f32 = 4.0;
/// Barrières : longueur d'une rayure, épaisseur, hauteur.
const BARRIER_STRIPE: f32 = 1.0;
const BARRIER_THICK: f32 = 0.3;
const BARRIER_H: f32 = 1.1;

/// Sol (dalles de pierre, teinte multipliée à la texture), côté d'une répétition (m).
const GROUND_TINT: Color = Color::srgb(0.80, 0.78, 0.74);
const GROUND_TILE: f32 = 4.0;
/// Espaces verts OSM : herbe unie, juste au-dessus du sol (sous l'asphalte).
const GRASS_COLOR: Color = Color::srgb(0.30, 0.45, 0.20);
const GRASS_Y: f32 = 0.01;
/// Teintes multipliées aux textures : asphalte un peu assombri, dalles de trottoir.
/// Côté (m) d'une répétition du masque des marquages usés.
const WORN_TILE: f32 = 3.0;
pub const ASPHALT_TINT: Color = Color::srgb(0.55, 0.55, 0.57);
const SIDEWALK_TINT: Color = Color::srgb(0.85, 0.83, 0.80);
const CURB_COLOR: Color = Color::srgb(0.72, 0.71, 0.68);
const MARKING_COLOR: Color = Color::srgb(0.92, 0.92, 0.90);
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
/// Banques : façade de pierre claire un peu froide, qui les distingue des autres bâtiments.
const BANK_TINT: Color = Color::srgb(0.86, 0.88, 0.92);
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
            .add_systems(
                Update,
                (
                    apply_quality,
                    follow_camera,
                    sync_life_grading,
                    update_lenses,
                ),
            )
            .add_systems(
                PostUpdate,
                (horizon::update_lod_cells, horizon::update_relief_visibility)
                    .before(TransformSystems::Propagate),
            )
            .add_plugins((neon::plugin, dynres::DynResPlugin))
            .add_plugins(MaterialPlugin::<RoadMaterial>::default())
            .add_plugins(MaterialPlugin::<FacadeMaterial>::default())
            .add_systems(
                Update,
                (spawn_map, landmarks::spawn_landmarks, mark_scene_ready)
                    .chain()
                    .run_if(in_state(AppState::Loading))
                    .run_if(|loading: Res<LoadingProgress>| {
                        loading.map_ready && !loading.scene_ready
                    }),
            );
        #[cfg(feature = "dev")]
        app.init_resource::<debug::ShowGraph>().add_systems(
            Update,
            (debug::toggle_graph, debug::draw_graph).run_if(in_state(AppState::Playing)),
        );
    }
}

pub use facade_mat::FacadeMaterial;
pub use puddles::{RoadMaterial, puddle_amount};

/// Un matériau qu'on peut poser sur une entité de mesh : standard, ou celui de la chaussée.
trait Paint {
    fn put(&self, e: &mut EntityCommands);
}

impl Paint for Handle<StandardMaterial> {
    fn put(&self, e: &mut EntityCommands) {
        e.insert(MeshMaterial3d(self.clone()));
    }
}

impl Paint for Handle<FacadeMaterial> {
    fn put(&self, e: &mut EntityCommands) {
        e.insert(MeshMaterial3d(self.clone()));
    }
}

impl Paint for Handle<RoadMaterial> {
    fn put(&self, e: &mut EntityCommands) {
        e.insert(MeshMaterial3d(self.clone()));
    }
}

/// Position de chaque tête de lampadaire (m) : lue par `world/lights.rs` pour poser les lumières de la nuit.
#[derive(Resource, Default)]
pub struct LampPosts(pub Vec<Vec3>);

/// Matériaux que `world/` fait varier : émissifs de nuit (fenêtres, enseignes, lampadaires) et
/// matériaux du sol qui se mouillent sous la pluie (avec leur couleur sèche).
#[derive(Resource)]
pub struct NightLit {
    /// Les murs : matériau étendu (fenêtres en profondeur), allumé par `world/` la nuit.
    pub walls: Handle<FacadeMaterial>,
    pub shops: Handle<StandardMaterial>,
    pub lamps: Handle<StandardMaterial>,
    pub wet: Vec<(Handle<StandardMaterial>, Color)>,
    /// La chaussée : matériau étendu, mouillé comme `wet` plus l'humidité envoyée au shader.
    pub road: Handle<RoadMaterial>,
}

/// Lentille d'un feu tricolore : sa couleur suit `TrafficLights` (nœud et groupe d'approches).
#[derive(Component)]
struct SignalLens {
    node: u32,
    group: u8,
}

/// Les trois matériaux d'une lentille (rouge, orange, vert), sans éclairage.
#[derive(Resource)]
struct LensMaterials([Handle<StandardMaterial>; 3]);

fn lens_index(p: SignalPhase) -> usize {
    match p {
        SignalPhase::Red => 0,
        SignalPhase::Orange => 1,
        SignalPhase::Green => 2,
    }
}

fn update_lenses(
    lights: Res<TrafficLights>,
    mats: Option<Res<LensMaterials>>,
    mut lenses: Query<(&SignalLens, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let Some(mats) = mats else { return };
    for (lens, mut m) in &mut lenses {
        let want = &mats.0[lens_index(lights.phase(lens.node, lens.group))];
        if m.0 != *want {
            m.0 = want.clone();
        }
    }
}

/// Chemin d'un fichier d'assets lu sans l'`AssetServer` : `assets/` à côté du binaire
/// (archive de playtest), sinon celui du dépôt (`cargo run`).
pub(crate) fn asset_file(rel: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("assets").join(rel)))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(REPO_ASSETS).join(rel))
}

/// Lit le fichier de map, l'insère comme ressource, puis passe au menu principal.
fn load_map(mut commands: Commands, mut loading: ResMut<LoadingProgress>) {
    let path = crate::city::map_file();
    info!("Map lue dans {}", path.display());
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "map introuvable ({}) : {e}. Lance `cargo run -p mapgen --release`.",
            path.display()
        )
    });
    let map: MapFile =
        serde_json::from_str(&text).expect("fichier de map illisible : régénère-le avec mapgen");
    assert!(
        map.version == mapgen::types::MAP_VERSION
            || (map.version == mapgen::types::LEGACY_MAP_VERSION && map.neighborhoods.is_empty()),
        "mauvaise version de map : régénère-la avec mapgen"
    );
    commands.insert_resource(RoadGraph(map.graph.clone()));
    commands.insert_resource(MapData(map));
    loading.map_ready = true;
}

fn mark_scene_ready(mut loading: ResMut<LoadingProgress>) {
    loading.scene_ready = true;
}

/// Convertit un `MeshData` en `Mesh` Bevy.
pub(crate) fn to_mesh(mut d: MeshData) -> Mesh {
    // Les attributs d'un mesh doivent tous avoir autant de sommets que les positions. Les voitures
    // fusionnent des pièces dont certaines ont des UV (plaque) et d'autres non : sans ce remplissage,
    // Bevy tronque les attributs mais pas les indices, et le GPU lit hors tableau (triangles géants
    // qui traversent l'écran, au hasard).
    let n = d.positions.len();
    if !d.uvs.is_empty() {
        d.uvs.resize(n, [0.0; 2]);
    }
    if !d.colors.is_empty() {
        d.colors.resize(n, [1.0; 4]);
    }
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

/// Texture PNG répétée (sol), lue au démarrage avec ses mipmaps calculées sur CPU :
/// l'`AssetServer` n'en génère pas, et un asphalte sans mipmaps scintille au loin.
fn tiled_texture(rel: &str) -> Image {
    let path = asset_file(rel);
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("texture introuvable ({}) : {e}", path.display()));
    let mut image = Image::from_buffer(
        &bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::Default,
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("texture PNG illisible")
    .convert(TextureFormat::Rgba8UnormSrgb)
    .expect("texture PNG non convertible en RGBA 8 bits");
    let size = image.width();
    assert!(
        size.is_power_of_two() && image.height() == size,
        "{rel} : texture carrée en puissance de 2 attendue"
    );
    let level0 = image.data.take().expect("texture PNG sans pixels");
    let (data, levels) = facade::mip_chain(level0, size as usize);
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    // Anisotropie comme les façades : le sol est vu en biais. Mesuré à l'A/B (PROGRESS, P27) :
    // aucun écart de fps mesurable sur cette machine.
    let mut sampler = ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    };
    sampler.set_anisotropic_filter(FACADE_ANISOTROPY);
    image.sampler = ImageSampler::Descriptor(sampler);
    image
}

/// Atlas émissif des façades : seules les vitres allumées brillent la nuit.
fn facade_emissive_image() -> Image {
    let (data, levels) = facade::emissive_atlas();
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

/// Image d'un atlas généré dans le code (enseignes, affiches, fer forgé), avec ses mipmaps.
/// Le côté se déduit des niveaux : une chaîne complète va de `2^(niveaux - 1)` à 1 pixel.
fn atlas_image((data, levels): (Vec<u8>, u32)) -> Image {
    let side = 1 << (levels - 1);
    let size = Extent3d {
        width: side,
        height: side,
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
    let mut sampler = ImageSamplerDescriptor::linear();
    sampler.set_anisotropic_filter(FACADE_ANISOTROPY);
    image.sampler = ImageSampler::Descriptor(sampler);
    image
}

/// Masque d'alpha carré de côté `size`, répété (marquages usés) : sampler en répétition.
fn repeat_mask_image((data, levels): (Vec<u8>, u32), size: u32) -> Image {
    let mut image = Image::new_uninit(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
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

/// Pose les balcons d'un bâtiment sur son plus long mur, devant les fenêtres de l'étage, sauf
/// devant une enseigne de commerce (le balcon cacherait le haut de l'enseigne et son néon).
fn add_balconies(
    out: &mut HashMap<(i32, i32), MeshData>,
    b: &mapgen::types::Building,
    bi: usize,
    offset: f32,
    placed: &[shops::Placed],
) {
    let ring = &b.outer;
    let edge = |i: usize| (ring[i], ring[(i + 1) % ring.len()]);
    let length = |i: usize| (edge(i).1[0] - edge(i).0[0]).hypot(edge(i).1[1] - edge(i).0[1]);
    let Some(ei) = (0..ring.len()).max_by(|&i, &j| length(i).total_cmp(&length(j))) else {
        return;
    };
    let (a, e) = edge(ei);
    let len = length(ei);
    if len < 2.0 * facade::BALCONY_MARGIN {
        return;
    }
    let dir = [(e[0] - a[0]) / len, (e[1] - a[1]) / len];
    let n = [-dir[1], dir[0]];
    // La travée de décalage `offset` est celle des murs de ce bâtiment (`add_facade`).
    for s in facade::balcony_bays(len, offset) {
        let under_sign = placed.iter().any(|p| {
            p.edge == (bi, ei) && (p.along - s).abs() < p.width / 2.0 + balcony::WIDTH / 2.0
        });
        if under_sign {
            continue;
        }
        let at = [a[0] + dir[0] * s, a[1] + dir[1] * s];
        balcony::add_balcony(
            out.entry(chunk_of(at)).or_default(),
            a,
            dir,
            n,
            s,
            balcony::SLAB_TOP,
        );
    }
}

/// Construit tous les meshes de la ville.
fn spawn_map(
    mut commands: Commands,
    map: Res<MapData>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut road_materials: ResMut<Assets<RoadMaterial>>,
    mut facade_materials: ResMut<Assets<FacadeMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    // Murs : texture × couleur de sommet (teinte du bâtiment), base blanche. Le style des façades
    // (volets, pièces derrière les vitres) vient du profil de ville. Sans fenêtres en profondeur,
    // les vitres s'allument par l'atlas émissif, comme avant P65.
    let style = &crate::city::profile().facade_style;
    let wall = facade_materials.add(FacadeMaterial {
        base: StandardMaterial {
            base_color_texture: Some(images.add(facade_image())),
            emissive_texture: (!style.interior_windows)
                .then(|| images.add(facade_emissive_image())),
            emissive: LinearRgba::BLACK, // `world/` l'allume la nuit
            perceptual_roughness: 0.95,
            ..default()
        },
        extension: facade_mat::FacadeExt::from_style(style),
    });
    // Balcons : fer forgé, barreaux découpés par la transparence de la texture.
    let balcony_material = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(atlas_image(balcony::atlas()))),
        alpha_mode: AlphaMode::Mask(0.5),
        double_sided: true,
        cull_mode: None,
        perceptual_roughness: 0.55,
        metallic: 0.4,
        ..default()
    });
    let mut mat = |color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.95,
            ..default()
        })
    };
    let (grass, water, roof) = (
        mat(GRASS_COLOR),
        mat(WATER_COLOR),
        mat(Color::WHITE), // toits : couleur de sommet (tuile)
    );
    let (quay, red, white) = (mat(QUAY_COLOR), mat(BARRIER_RED), mat(BARRIER_WHITE));
    let curb = mat(CURB_COLOR);
    let decor = mat(Color::WHITE); // décor : couleurs de sommet
    let mut textured = |rel: &str, tint| {
        materials.add(StandardMaterial {
            base_color: tint,
            base_color_texture: Some(images.add(tiled_texture(rel))),
            perceptual_roughness: 0.95,
            ..default()
        })
    };
    let sidewalk = textured("textures/sidewalk.png", SIDEWALK_TINT);
    let ground = textured("textures/ground.png", GROUND_TINT);
    // Marquages usés (P64) : la peinture blanche est trouée par un masque répété tous les 3 m.
    let marking = images.add(repeat_mask_image(decals::worn_mask(), 128));
    let marking = materials.add(StandardMaterial {
        base_color: MARKING_COLOR,
        base_color_texture: Some(marking),
        alpha_mode: AlphaMode::Mask(0.5),
        perceptual_roughness: 0.85,
        ..default()
    });
    // La chaussée est un matériau étendu (flaques, P63) : même texture, même teinte.
    let asphalt = road_materials.add(RoadMaterial {
        base: StandardMaterial {
            base_color: ASPHALT_TINT,
            base_color_texture: Some(images.add(tiled_texture("textures/asphalt.png"))),
            perceptual_roughness: 0.95,
            ..default()
        },
        extension: puddles::RoadExt::default(),
    });

    // `casts_shadow = false` pour le sol, l'eau et les routes : rien à ombrer dessous.
    let mut spawn_lod = |name: &str,
                         data: MeshData,
                         material: &dyn Paint,
                         casts_shadow: bool,
                         lod: Option<((i32, i32), f32, horizon::LodKind)>| {
        if !data.is_empty() {
            let mut e = commands.spawn((
                Name::new(name.to_string()),
                Mesh3d(meshes.add(to_mesh(data))),
                Visibility::Visible,
            ));
            material.put(&mut e);
            if !casts_shadow {
                e.insert(NotShadowCaster);
            }
            if let Some(((cx, cz), cell_size, kind)) = lod {
                e.insert(horizon::LodCell {
                    center: horizon::cell_center(cx, cz, cell_size),
                    kind,
                    visible: true,
                });
            }
        }
    };
    let mut spawn = |name: &str, data: MeshData, material: &dyn Paint, casts_shadow: bool| {
        spawn_lod(name, data, material, casts_shadow, None);
    };

    // Sol et eau : quelques gros polygones, un mesh chacun (les trous sont gérés par earcut).
    let areas = |areas: &[mapgen::types::Area], y| {
        let mut d = MeshData::default();
        for a in areas {
            d.add_flat_polygon(&a.outer, &a.holes, y);
        }
        d
    };
    let mut floor = areas(&map.ground, 0.0);
    roads::planar_uvs(&mut floor, GROUND_TILE);
    spawn("Ground", floor, &ground, false);
    spawn("Green", areas(&map.green, GRASS_Y), &grass, false);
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
    // Commerces (P29) : enseignes et vitrines ; les bâtiments de banque changent de teinte.
    let mut placed = shops::place(&map);
    let stone: Vec<&str> = landmarks::stone_buildings(&map)
        .iter()
        .map(|b| b.id.as_str())
        .collect();
    // Options de façade (P65) : choisies par bâtiment d'après son hash et le profil de ville.
    let styles: HashMap<&str, facade::BuildingStyle> = map
        .buildings
        .iter()
        .map(|b| {
            (
                b.id.as_str(),
                facade::style_for(facade::building_hash(&b.id), style),
            )
        })
        .collect();
    // Vitrines en retrait : le mur est percé à la place de la vitrine, qui recule au fond.
    let mut recesses: HashMap<usize, Vec<geometry::Recess>> = HashMap::new();
    for p in placed.iter_mut() {
        let (Some(glass), true) = (p.glass.as_mut(), styles[p.building.as_str()].recessed) else {
            continue;
        };
        let depth = style.recess_depth;
        let (bi, ei) = p.edge;
        let ring = &map.buildings[bi].outer;
        let (a, e) = (ring[ei], ring[(ei + 1) % ring.len()]);
        let len = (e[0] - a[0]).hypot(e[1] - a[1]);
        let dir = [(e[0] - a[0]) / len, (e[1] - a[1]) / len];
        let s_of = |c: [f32; 3]| (c[0] - a[0]) * dir[0] + (c[2] - a[1]) * dir[1];
        recesses.entry(bi).or_default().push(geometry::Recess {
            edge: ei,
            s0: s_of(glass[0]),
            s1: s_of(glass[1]),
            y0: glass[0][1],
            y1: glass[3][1],
            depth,
        });
        for c in glass.iter_mut() {
            c[0] -= p.normal[0] * depth;
            c[2] -= p.normal[2] * depth;
        }
    }
    let banks: Vec<&str> = placed
        .iter()
        .filter(|p| p.bank)
        .map(|p| p.building.as_str())
        .collect();
    let mut balconies: HashMap<(i32, i32), MeshData> = HashMap::new();
    for (bi, b) in map.buildings.iter().enumerate() {
        let [walls, plain, roofs] = buildings
            .entry(chunk_of(ring_centroid(&b.outer)))
            .or_default();
        let h = facade::building_hash(&b.id);
        let landmark = stone.contains(&b.id.as_str());
        let tint = linear(if landmark {
            landmarks::STONE
        } else if banks.contains(&b.id.as_str()) {
            BANK_TINT
        } else {
            FACADE_TINTS[(h % FACADE_TINTS.len() as u64) as usize]
        });
        let cornice = std::array::from_fn(|i| tint[i] + (light[i] - tint[i]) * CORNICE_LIGHTEN);
        let offset = ((h >> 8) % facade::ATLAS_COLS as u64) as f32;
        let option = styles[b.id.as_str()];
        // L'alpha de la couleur de sommet porte le choix de volets au shader des façades.
        let mut wall_tint = tint;
        wall_tint[3] = facade::style_alpha(option.shutters);
        let holes = recesses.get(&bi).map_or(&[][..], Vec::as_slice);
        for (k, ring) in std::iter::once(&b.outer).chain(&b.holes).enumerate() {
            walls.add_facade(
                ring,
                b.wall_h,
                offset,
                wall_tint,
                cornice,
                if k == 0 { holes } else { &[] },
            );
            plain.add_walls(ring, b.wall_h);
        }
        if option.balcony && b.wall_h >= balcony::MIN_WALL_H {
            add_balconies(&mut balconies, b, bi, offset, &placed);
        }
        let pick = |n: usize| ((h >> 16) % n as u64) as usize;
        let city_roof = (!style.roof_colors.is_empty()).then(|| {
            let [r, g, b] = style.roof_colors[pick(style.roof_colors.len())];
            Color::srgb(r, g, b)
        });
        let tile = linear(if landmark {
            landmarks::SLATE
        } else {
            city_roof.unwrap_or(TILE_COLORS[pick(TILE_COLORS.len())])
        });
        let colors = roof::RoofColors {
            tint,
            cornice,
            tile,
            flat: linear(city_roof.unwrap_or(FLAT_ROOF_COLOR)),
        };
        gabled += usize::from(roof::add_roof(walls, roofs, b, colors));
    }
    info!("toits : {gabled} à deux pans sur {}", map.buildings.len());
    let mut wall_colliders = Vec::new();
    for ((cx, cz), d) in balconies {
        spawn_lod(
            &format!("Balconies {cx},{cz}"),
            d,
            &balcony_material,
            true,
            Some(((cx, cz), geometry::CHUNK_SIZE, horizon::LodKind::Detail)),
        );
    }
    for ((cx, cz), [walls, plain, roofs]) in buildings {
        if let Some(c) = wall_collider(&plain) {
            wall_colliders.push((format!("Wall collider {cx},{cz}"), c));
        }
        spawn_lod(
            &format!("Walls {cx},{cz}"),
            walls,
            &wall,
            true,
            Some(((cx, cz), geometry::CHUNK_SIZE, horizon::LodKind::Buildings)),
        );
        spawn_lod(
            &format!("Roofs {cx},{cz}"),
            roofs,
            &roof,
            true,
            Some(((cx, cz), geometry::CHUNK_SIZE, horizon::LodKind::Buildings)),
        );
    }

    // Routes (P27) : chaussée, trottoirs surélevés avec bordure, marquages. Par chunk.
    let started = std::time::Instant::now();
    let mut road_tris = 0;
    for ((cx, cz), (road, side)) in roads::areas_by_chunk(&map.roads, &map.footways, &map.water) {
        let (mut flat, mut top, mut curbs) = Default::default();
        roads::add_area(&mut flat, &road, roads::ROAD_Y);
        roads::planar_uvs(&mut flat, roads::ASPHALT_TILE);
        roads::add_area(&mut top, &side, roads::CURB_H);
        roads::planar_uvs(&mut top, roads::SIDEWALK_TILE);
        roads::add_curbs(&mut curbs, &side, roads::CURB_H);
        road_tris += (flat.indices.len() + top.indices.len() + curbs.indices.len()) / 3;
        spawn_lod(
            &format!("Asphalt {cx},{cz}"),
            flat,
            &asphalt,
            false,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Buildings)),
        );
        spawn_lod(
            &format!("Sidewalk {cx},{cz}"),
            top,
            &sidewalk,
            false,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Buildings)),
        );
        spawn_lod(
            &format!("Curb {cx},{cz}"),
            curbs,
            &curb,
            false,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Buildings)),
        );
    }
    let junctions = roads::junctions(&map.graph);
    let mut quads = roads::road_lines(&map.roads, &junctions);
    let lines = quads.len();
    for c in &map.crossings {
        quads.extend(roads::zebra(&map.roads, c.pos));
    }
    let stripes = quads.len() - lines;
    quads.extend(roads::stop_lines(&map.graph, &map.traffic_signals));
    let mut marks: HashMap<(i32, i32), MeshData> = HashMap::new();
    for q in &quads {
        roads::add_quad(
            marks
                .entry(roads::road_chunk_of(roads::quad_center(q)))
                .or_default(),
            q,
            roads::MARK_Y,
        );
    }
    for ((cx, cz), mut d) in marks {
        roads::planar_uvs(&mut d, WORN_TILE);
        spawn_lod(
            &format!("Markings {cx},{cz}"),
            d,
            &marking,
            false,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
        );
    }
    // Décalques de chaussée (P64) : fissures, rustines, taches, plaques et grilles, en quads à plat.
    let decal_list = decals::place(&map);
    let decal_atlas = images.add(atlas_image(decals::atlas()));
    let decal_material = materials.add(StandardMaterial {
        base_color_texture: Some(decal_atlas),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.9,
        ..default()
    });
    for ((cx, cz), d) in decals::meshes(&decal_list) {
        spawn_lod(
            &format!("Decals {cx},{cz}"),
            d,
            &decal_material,
            false,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
        );
    }
    info!(
        "routes : {road_tris} triangles, {lines} morceaux de ligne, {stripes} bandes de zébra, \
         {} lignes d'arrêt, {:.0} ms",
        quads.len() - lines - stripes,
        started.elapsed().as_secs_f64() * 1000.0
    );

    let shop_image = images.add(atlas_image(shops::atlas()));
    let shop_material = materials.add(StandardMaterial {
        base_color_texture: Some(shop_image.clone()),
        emissive_texture: Some(shop_image),
        emissive: LinearRgba::BLACK,
        perceptual_roughness: 0.6,
        ..default()
    });
    let signs = placed.len();
    for ((cx, cz), d) in shops::meshes(&placed) {
        spawn_lod(
            &format!("Shopfronts {cx},{cz}"),
            d,
            &shop_material,
            false,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
        );
    }
    info!("commerces : {signs} enseignes");

    // Décor (P28) : arbres, lampadaires, bancs, abribus, mâts de feux, fusionnés par chunk
    // (couleurs de sommet, un seul matériau). Les lentilles des feux sont des entités à part.
    let props = props::build(&map);
    let tris: usize = props.chunks.values().map(|d| d.indices.len() / 3).sum();
    for ((cx, cz), d) in props.chunks {
        spawn_lod(
            &format!("Props {cx},{cz}"),
            d,
            &decor,
            true,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
        );
    }
    let lamp_material = materials.add(StandardMaterial {
        emissive: LinearRgba::BLACK,
        ..default()
    });
    for ((cx, cz), d) in props.heads {
        spawn_lod(
            &format!("Lamp heads {cx},{cz}"),
            d,
            &lamp_material,
            false,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
        );
    }
    // Néons, affiches d'abribus et taches de lumière des vitrines (P62).
    let ads_image = images.add(atlas_image(neon::ads_atlas()));
    let neon_mats = neon::materials(&mut materials, &mut images, ads_image.clone());
    // Affiches fixes sur les murs (P64) : les mêmes six affiches que les abribus, sans animation.
    let poster_material = materials.add(StandardMaterial {
        base_color_texture: Some(ads_image),
        perceptual_roughness: 0.75,
        ..default()
    });
    let posters = decals::posters(&map, &placed);
    for ((cx, cz), d) in decals::poster_meshes(&posters) {
        spawn_lod(
            &format!("Posters {cx},{cz}"),
            d,
            &poster_material,
            false,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
        );
    }
    // Terrasses des cafés et restaurants, sacs-poubelles devant les commerces (P64).
    for ((cx, cz), d) in props::street_furniture(&placed) {
        spawn_lod(
            &format!("Terraces {cx},{cz}"),
            d,
            &decor,
            true,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
        );
    }
    let neon = neon::build(&placed, &props.ads);
    for ((cx, cz), groups) in neon.tubes {
        for (g, d) in groups.into_iter().enumerate() {
            spawn_lod(
                &format!("Neon {cx},{cz} #{g}"),
                d,
                &neon_mats.tubes[g],
                false,
                Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
            );
        }
    }
    for ((cx, cz), groups) in neon.ads {
        for (m, d) in groups.into_iter().enumerate() {
            spawn_lod(
                &format!("Ads {cx},{cz} #{m}"),
                d,
                &neon_mats.ads[m],
                false,
                Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
            );
        }
    }
    for ((cx, cz), d) in neon.patches {
        spawn_lod(
            &format!("Shop light {cx},{cz}"),
            d,
            &neon_mats.patch,
            false,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
        );
    }
    commands.insert_resource(neon_mats);
    commands.insert_resource(neon::AdState::new());
    let lens_mats = ["#e02020", "#f0a000", "#20d040"].map(|hex| {
        let c = Srgba::hex(hex).expect("couleur de feu");
        materials.add(StandardMaterial {
            base_color: c.into(),
            emissive: LinearRgba::from(c) * 2.0,
            unlit: true,
            ..default()
        })
    });
    let lens_mesh = meshes.add(Cuboid::new(0.2, 0.2, 0.04));
    for l in &props.lenses {
        commands.spawn((
            Name::new("Signal lens"),
            SignalLens {
                node: l.node,
                group: l.group,
            },
            Mesh3d(lens_mesh.clone()),
            MeshMaterial3d(lens_mats[0].clone()),
            Transform::from_translation(Vec3::from(l.pos))
                .with_rotation(Quat::from_rotation_y(l.yaw)),
            NotShadowCaster,
        ));
    }
    commands.insert_resource(LampPosts(
        props.lamps.iter().map(|p| Vec3::from(*p)).collect(),
    ));
    commands.insert_resource(LensMaterials(lens_mats));
    commands.insert_resource(NightLit {
        walls: wall.clone(),
        shops: shop_material.clone(),
        lamps: lamp_material.clone(),
        wet: vec![
            (sidewalk.clone(), SIDEWALK_TINT),
            (ground.clone(), GROUND_TINT),
            (curb.clone(), CURB_COLOR),
        ],
        road: asphalt.clone(),
    });
    // Horizon (P66) : bâtiments lointains en instances, relief en silhouette, nuage de lumières.
    let horizon_vis = horizon::spawn_horizon(
        &mut commands,
        &mut meshes,
        &mut materials,
        &map.data_bbox,
        &map.horizon_buildings,
        crate::city::profile().horizon.as_ref(),
    );
    commands.insert_resource(horizon_vis);
    info!(
        "décor : {tris} triangles, {} feux ; horizon : {} boîtes",
        props.lenses.len(),
        map.horizon_buildings.len()
    );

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

#[cfg(test)]
mod mesh_tests {
    use super::*;

    /// Un `MeshData` dont les UV sont plus courts que les positions (pièces fusionnées, dont une
    /// seule a des UV) donne un mesh aux attributs de même longueur.
    #[test]
    fn to_mesh_pads_short_attributes() {
        let mut d = MeshData::default();
        d.push_quad(
            [[0.0; 3], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
            [[0.0; 2]; 4],
            [0.0, 1.0, 0.0],
            [1.0; 4],
        );
        // Deux triangles sans UV ni couleur, fusionnés après.
        d.push_triangle(
            [[2.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 0.0, 1.0]],
            [0.0, 1.0, 0.0],
        );
        assert!(d.uvs.len() < d.positions.len());
        let m = to_mesh(d);
        let count = |a| m.attribute(a).map(|v| v.len());
        let n = count(Mesh::ATTRIBUTE_POSITION);
        assert_eq!(count(Mesh::ATTRIBUTE_UV_0), n);
        assert_eq!(count(Mesh::ATTRIBUTE_COLOR), n);
        assert_eq!(count(Mesh::ATTRIBUTE_NORMAL), n);
    }
}
