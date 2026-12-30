//! Chargement de la map et rendu : un mesh fusionné par chunk de 100 m et par matériau.
//! Avec la feature `dev`, F2 dessine le graphe routier (`debug`).

mod baked;
mod balcony;
mod bounds;
mod clutter;
#[cfg(feature = "dev")]
mod debug;
mod decals;
mod dressing;
mod dynres;
mod facade;
mod facade_mat;
mod fine;
mod geometry;
mod haze;
mod horizon;
pub(crate) mod kerb;
mod kit;
mod landmarks;
mod lettering;
pub(crate) mod light;
mod mansard;
mod mirror;
mod monuments;
mod neon;
pub(crate) mod pieces;
mod pond;
pub(crate) mod props;
mod puddles;
mod quality;
mod quay;
mod relief;
mod roads;
mod roof;
pub(crate) mod rooftop;
pub(crate) mod shopfront;
pub(crate) mod shops;
mod smooth;
pub(crate) mod solids;
mod squares;
pub(crate) mod streets;
mod wear;

pub use fine::{FLAG, FineLooks, Kind as FineKind};
pub use horizon::{DistantLights, HorizonVisuals, LodCell, LodKind, camera_zoom, update_lod_cells};
pub use kerb::{Kerb, feet_on_kerb};
pub use quality::{
    Quality, SUN_GLOW, SUN_GLOW_EXPONENT, Sun, ViewReach, cinema_on, city_has_cinema, fog_start,
    hdr_on,
};
use quality::{apply_quality, clamp_to_city, follow_camera, spawn_lights, sync_life_grading};

use std::collections::HashMap;
use std::path::PathBuf;

use avian3d::prelude::{Collider, CollisionLayers, RigidBody};
use bevy::asset::RenderAssetUsages;
use bevy::image::{
    CompressedImageFormats, ImageAddressMode, ImageSampler, ImageSamplerDescriptor, ImageType,
};
use bevy::light::NotShadowCaster;
use bevy::mesh::{AttributeQuantization, Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
pub(crate) use facade::mip_chain;
pub(crate) use geometry::MeshData;
use geometry::{chunk_of, ring_centroid};
use mapgen::city::CinemaMaterials;
use mapgen::types::MapFile;
pub(crate) use monuments::BridgePlan;

use crate::core::{AppState, GameLayer, MapData, RoadGraph, TrafficLights};
use crate::hud::LoadingProgress;

/// Marque les murs invisibles des bords : la caméra les ignore (elle ne heurte que les bâtiments).
#[derive(Component)]
pub struct Boundary;

/// Le décor de la rue, en dur (troncs, mâts, bancs, abribus, bacs, potelets, colonnes) et
/// arrachable (mobilier léger, à sa place d'origine) : les piétons le contournent, les voitures
/// garées ne s'y posent pas.
#[derive(Resource, Default)]
pub struct StreetSolids(pub solids::SolidGrid);

/// Couches du décor en dur : il arrête voitures, joueur et police ; la caméra l'ignore.
fn prop_layers() -> CollisionLayers {
    CollisionLayers::new(
        GameLayer::Prop,
        [GameLayer::Vehicle, GameLayer::Player, GameLayer::Police],
    )
}

/// Dossier `assets/` du dépôt (utilisé par `cargo run`).
const REPO_ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets");

/// Niveau de l'eau : la hauteur des quais du profil de ville, sous le sol (y = 0).
pub(crate) fn water_y() -> f32 {
    -crate::city::profile().quay_height
}

/// Haut du mur de quai vu par la caméra (sous le sol : ni voiture ni piéton ne le touche).
const QUAY_SOLID_TOP: f32 = -0.3;
/// Hauteur (m) des murs invisibles au bord de la zone jouable.
const BOUNDARY_H: f32 = 4.0;
/// Au bord de l'eau : retrait du mur vers la terre et hauteur (m). Il arrête les gens et les
/// voitures, pas les regards : plus bas que les yeux d'une police (`police::EYE_HEIGHT`).
const WATER_SETBACK: f32 = 0.5;
const WATER_WALL_H: f32 = 0.9;
/// Barrières : longueur d'une rayure, épaisseur, hauteur.
const BARRIER_STRIPE: f32 = 1.0;
const BARRIER_THICK: f32 = 0.3;
const BARRIER_H: f32 = 1.1;

/// Sol (dalles de pierre, teinte multipliée à la texture), côté d'une répétition (m).
const GROUND_TINT: Color = Color::srgb(0.92, 0.91, 0.90);
const GROUND_TILE: f32 = 1.9;
/// Espaces verts OSM : herbe, juste au-dessus du sol (sous l'asphalte).
const GRASS_TINT: Color = Color::srgb(0.95, 0.97, 0.90);
const GRASS_TILE: f32 = 2.6;
const GRASS_Y: f32 = 0.01;
/// Teintes multipliées aux textures : asphalte un peu assombri, dalles de trottoir.
/// Côté (m) d'une répétition du masque des marquages usés.
const WORN_TILE: f32 = 3.0;
const ASPHALT_TINT: Color = Color::srgb(0.70, 0.70, 0.70);
const SIDEWALK_TINT: Color = Color::srgb(0.93, 0.92, 0.90);
/// Dalles de béton des aires d'avions : l'enrobé, éclairci.
const CONCRETE_TINT: Color = Color::srgb(1.08, 1.08, 1.06);
const CONCRETE_TILE: f32 = 4.5;
const CURB_TINT: Color = Color::srgb(1.0, 0.99, 0.97);
/// Agrandissement de l'atlas des enseignes en qualité Cinéma (512 px de côté × 4).
const SIGN_ATLAS_SCALE: usize = 4;
/// Côté d'une répétition du grain de la pierre des façades (m), texture normale.
const STONE_TILE: f32 = 2.4;
const MARKING_COLOR: Color = Color::srgb(0.92, 0.92, 0.90);
const WATER_COLOR: Color = Color::srgb(0.12, 0.32, 0.60);
const POND_COLOR: Color = Color::srgb(0.16, 0.27, 0.31);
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
/// Bandeaux d'étage en relief (Cinéma) : un peu plus clairs que le mur, moins que la corniche.
const TRIM_LIGHTEN: f32 = 0.18;
/// Pièces modélisées (`kit.rs`) : même teinte que les moulures dessinées par `facade.wesl`.
const KIT_LIGHTEN: f32 = 1.07;
/// Feuillage des platanes (Cinéma) : seuil de transparence et part de lumière qui traverse.
const LEAF_ALPHA_CUTOFF: f32 = 0.4;
const LEAF_TRANSMISSION: f32 = 0.35;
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
const QUAY_COLOR: Color = Color::srgb(0.70, 0.65, 0.56);
const BARRIER_RED: Color = Color::srgb(0.80, 0.08, 0.08);
const BARRIER_WHITE: Color = Color::srgb(0.92, 0.92, 0.92);

/// Vrai si `p` est un endroit sûr pour poser le joueur ou une voiture : dans la zone jouable,
/// hors de l'eau, à plus de `margin` m des murs invisibles.
pub fn is_playable(map: &MapData, p: [f32; 2], margin: f32) -> bool {
    bounds::is_playable(&map.play_ring(), &map.water, WATER_SETBACK, margin, p)
}

/// Hauteur de l'eau en `p`, s'il y en a : la rivière est `water_y` plus bas que la rue, un bassin de
/// jardin au ras du sol. Un tablier de pont est découpé dans l'eau, on y est au sec.
pub(crate) fn water_level(map: &MapData, p: [f32; 2]) -> Option<f32> {
    map.water
        .iter()
        .find(|w| bounds::in_ring(&w.outer, p) && !w.holes.iter().any(|h| bounds::in_ring(h, p)))
        .map(|w| {
            if pond::is_pond(w) {
                pond::POND_Y
            } else {
                water_y()
            }
        })
}

/// Vrai si `p` est au-dessus de la rivière.
pub(crate) fn over_river(map: &MapData, p: [f32; 2]) -> bool {
    water_level(map, p).is_some_and(|y| y < 0.0)
}

/// L'eau où l'on navigue et où l'on nage : la rivière, sans les bassins.
pub(crate) fn river(map: &MapData) -> Vec<mapgen::types::Area> {
    pond::rivers(map.navigable()).cloned().collect()
}

/// Les vitrines des commerces, pour qu'une balle y laisse des éclats de verre.
#[derive(Resource, Default)]
pub(crate) struct Panes(Vec<[Vec3; 4]>);

impl Panes {
    /// La vitrine touchée en `at`, sur un mur de normale `n` : le point sur le verre, qui est au
    /// fond d'une niche derrière le nu du mur.
    pub fn struck(&self, at: Vec3, n: Vec3) -> Option<Vec3> {
        self.0.iter().find_map(|pane| on_pane(pane, at, n))
    }
}

/// Écart toléré (m) entre le mur touché et le verre au fond de sa niche.
const PANE_DEPTH: f32 = 0.8;

fn on_pane(pane: &[Vec3; 4], at: Vec3, n: Vec3) -> Option<Vec3> {
    let along = pane[1] - pane[0];
    let gap = (at - pane[0]).dot(n);
    let s = (at - pane[0]).dot(along) / along.length_squared().max(1e-6);
    let level = (pane[0].y..=pane[3].y).contains(&at.y);
    (level
        && gap.abs() < PANE_DEPTH
        && (0.0..=1.0).contains(&s)
        && along.normalize_or_zero().dot(n).abs() < 0.1)
        .then(|| at - n * gap)
}

pub struct MapPlugin;

/// Ce qui pose la caméra en `PostUpdate` (banc, vues fixes) : la caméra miroir passe après.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraPlaced;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Quality>()
            .init_resource::<ViewReach>()
            .add_systems(Startup, (load_map, spawn_lights, clamp_to_city))
            .register_type::<Quality>()
            .add_systems(
                Update,
                (
                    apply_quality,
                    follow_camera,
                    quality::thicken_haze,
                    quality::follow_height.after(apply_quality),
                    sync_life_grading,
                    update_lenses,
                ),
            )
            // Au rythme de la physique : une voiture rapide ne saute pas par-dessus un objet entre
            // deux images.
            .add_systems(
                FixedUpdate,
                pieces::knock_pieces.run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                pieces::fly_pieces.run_if(in_state(AppState::Playing)),
            )
            .add_systems(OnExit(AppState::Playing), pieces::tidy_up)
            .add_systems(
                PostUpdate,
                (horizon::update_lod_cells, horizon::update_relief_visibility)
                    .after(CameraPlaced)
                    .before(TransformSystems::Propagate),
            )
            .add_plugins((
                neon::plugin,
                dynres::DynResPlugin,
                fine::plugin,
                light::plugin,
                kit::plugin,
                smooth::plugin,
                mirror::plugin,
                wear::plugin,
            ))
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
            )
            .add_systems(
                Update,
                landmarks::spare_far_landmarks.run_if(in_state(AppState::Playing)),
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

impl Paint for Handle<wear::WearMaterial> {
    fn put(&self, e: &mut EntityCommands) {
        e.insert(MeshMaterial3d(self.clone()));
    }
}

/// Position de chaque tête de lampadaire (m) : lue par `world/lights.rs` pour poser les lumières de la nuit.
#[derive(Resource, Default)]
pub struct LampPosts(pub Vec<Vec3>);

/// Là où les passants s'assoient ou s'arrêtent : place `[x, z]` et direction du regard. Lu par
/// `npc/haunts.rs`.
#[derive(Resource, Default)]
pub struct Haunts {
    /// Tables des terrasses : leurs deux chaises (milieu de l'assise).
    pub tables: Vec<[[Vec2; 2]; 2]>,
    /// Bancs (milieu de l'assise).
    pub benches: Vec<[Vec2; 2]>,
    /// Points des places où l'on discute, tournés vers le centre.
    pub squares: Vec<[Vec2; 2]>,
}

impl Haunts {
    /// Seulement dans la zone jouable : au-delà, le mobilier de rue n'est pas posé.
    fn new(map: &MapFile, placed: &[shops::Placed], props: &props::Props) -> Self {
        let play = map.play_ring();
        let within = |p: [f32; 2]| props::point_in_ring(p, &play);
        let look = |list: &[props::Frame]| {
            list.iter()
                .filter(|f| within(f.origin))
                .map(|f| [Vec2::from(f.origin), Vec2::from(f.z)])
                .collect()
        };
        Self {
            tables: props::terrace_seats(placed, &props::Blocked::new(map))
                .into_iter()
                .filter(|table| table.iter().all(|seat| within(seat[0])))
                .map(|table| table.map(|seat| seat.map(Vec2::from)))
                .collect(),
            benches: look(&props.benches),
            squares: look(&props.meets),
        }
    }
}

/// Matériaux que `world/` fait varier : émissifs de nuit (fenêtres, enseignes, lampadaires) et
/// matériaux du sol qui se mouillent sous la pluie.
#[derive(Resource)]
pub struct NightLit {
    /// Les murs : matériau étendu (fenêtres en profondeur), allumé par `world/` la nuit.
    pub walls: Handle<FacadeMaterial>,
    pub shops: Handle<StandardMaterial>,
    pub lamps: Handle<StandardMaterial>,
    /// Tous les sols (chaussée, trottoirs, places, herbe, bordures) : la pluie les mouille.
    pub grounds: Vec<Handle<RoadMaterial>>,
}

/// Lentille d'un feu : allumée ou éteinte selon `TrafficLights` (nœud et groupe d'approches).
#[derive(Component)]
struct SignalLens {
    node: u32,
    group: u8,
    bulb: props::Bulb,
}

/// Matériaux des lentilles, dans l'ordre de `Bulb::ALL` : allumée (émissive, sans éclairage) et
/// éteinte (verre teinté sombre).
#[derive(Resource)]
struct LensMaterials {
    lit: [Handle<StandardMaterial>; 5],
    dark: [Handle<StandardMaterial>; 5],
}

/// Couleur d'une lentille : rouge, jaune-orangé, vert (feux et bonshommes).
fn bulb_color(b: props::Bulb) -> Srgba {
    use props::Bulb;
    match b {
        Bulb::Red | Bulb::WalkStop => Srgba::rgb(0.88, 0.10, 0.08),
        Bulb::Amber => Srgba::rgb(0.95, 0.60, 0.02),
        Bulb::Green | Bulb::WalkGo => Srgba::rgb(0.10, 0.85, 0.35),
    }
}

fn update_lenses(
    lights: Res<TrafficLights>,
    mats: Option<Res<LensMaterials>>,
    mut lenses: Query<(&SignalLens, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let Some(mats) = mats else { return };
    let later = TrafficLights {
        time: lights.time + crate::npc::rules::CROSSING_SECS,
    };
    for (lens, mut m) in &mut lenses {
        let i = props::Bulb::ALL
            .iter()
            .position(|b| *b == lens.bulb)
            .unwrap_or(0);
        let on = lens.bulb.lit(
            lights.phase(lens.node, lens.group),
            later.phase(lens.node, lens.group),
        );
        let want = if on { &mats.lit[i] } else { &mats.dark[i] };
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
    commands.insert_resource(streets::Streets::of_map(&map));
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
    compact(&mut m);
    m
}

/// Allège les sommets d'un maillage fini : normale sur 4 octets au lieu de 12, couleur et poids des
/// os sur 8 au lieu de 16 (un sommet de façade passe de 48 à 32 octets). La carte graphique relit
/// chaque sommet dans la prépasse, l'image et chaque cascade d'ombre, dans la mémoire vive que
/// l'Iris Xe partage avec le processeur.
///
/// Positions et UV restent en 32 bits : en 16 bits, le sol de 13 km se poserait à 20 cm près et
/// les marquages, à quelques millimètres de la chaussée, clignoteraient.
pub(crate) fn compact(m: &mut Mesh) {
    let report = |r: Result<_, _>| {
        if let Err(e) = r {
            warn!("sommets non allégés : {e}");
        }
    };
    if m.contains_attribute(Mesh::ATTRIBUTE_NORMAL) {
        report(m.compress_normals().map(|_| ()));
    }
    if m.contains_attribute(Mesh::ATTRIBUTE_COLOR) {
        report(
            m.quantize_colors(AttributeQuantization::Float16)
                .map(|_| ()),
        );
    }
    if m.contains_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT) {
        report(
            m.quantize_joint_weights(AttributeQuantization::Unorm16)
                .map(|_| ()),
        );
    }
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
///
/// `srgb` : vrai pour une couleur, faux pour des données (relief, rugosité).
/// Dossier des textures normales, sous `assets/`.
const NORMAL_TEXTURES: &str = "textures";

/// Texture d'un sol ou de la pierre (`name` : `asphalt`, `sidewalk`, `ground`, `grass`, `stone`) :
/// celle du jeu Cinéma si le profil en donne un et que le fichier existe, sinon la normale. Rend
/// le dossier sous `assets/` et le côté d'une répétition (m), `tile` pour la texture normale.
fn texture_set(looks: Option<&CinemaMaterials>, name: &str, tile: f32) -> (String, f32) {
    let Some(m) = looks.filter(|m| asset_file(&format!("{}/{name}_nrm.png", m.dir)).is_file())
    else {
        return (NORMAL_TEXTURES.into(), tile);
    };
    let (base, real) = match name {
        "asphalt" => (roads::ASPHALT_TILE, m.asphalt_tile),
        "sidewalk" => (roads::SIDEWALK_TILE, m.sidewalk_tile),
        "ground" => (GROUND_TILE, m.ground_tile),
        "grass" => (GRASS_TILE, m.grass_tile),
        _ => (STONE_TILE, m.stone_tile),
    };
    (m.dir.clone(), scaled_tile(tile, base, real))
}

/// Côté d'une répétition avec une autre texture : `tile` est réglé pour une texture de côté réel
/// `base` ; la nouvelle mesure `real` (0 : inconnue, on garde `tile`). Les sols qui partagent une
/// texture avec un autre réglage (béton, bordures) gardent ainsi leur rapport.
fn scaled_tile(tile: f32, base: f32, real: f32) -> f32 {
    if real > 0.0 && base > 0.0 {
        tile * real / base
    } else {
        tile
    }
}

fn tiled_texture(rel: &str, srgb: bool) -> Image {
    let path = asset_file(rel);
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("texture introuvable ({}) : {e}", path.display()));
    let mut image = Image::from_buffer(
        &bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        srgb,
        ImageSampler::Default,
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("texture PNG illisible");
    let format = if srgb {
        TextureFormat::Rgba8UnormSrgb
    } else {
        TextureFormat::Rgba8Unorm
    };
    // `convert` refuse le format linéaire, que le PNG à quatre canaux donne déjà.
    if image.texture_descriptor.format != format {
        image = image
            .convert(format)
            .expect("texture PNG non convertible en RGBA 8 bits");
    }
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
pub(crate) fn atlas_image((data, levels): (Vec<u8>, u32)) -> Image {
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

/// Rue dense (`clutter.rs`, qualité Haute et au-delà) : le solide avec le matériau du décor, et le
/// feuillage des platanes (`trees`) avec des cartes de feuilles à transparence, qui laissent un
/// peu passer le soleil.
fn spawn_clutter(
    (map, kerb): (&MapData, &Kerb),
    trees: clutter::Trees,
    decor: &Handle<StandardMaterial>,
    (materials, fine): (&mut Assets<StandardMaterial>, &mut FineLooks),
    images: &mut Assets<Image>,
    spawn_lod: &mut impl FnMut(
        &str,
        MeshData,
        &dyn Paint,
        bool,
        Option<((i32, i32), f32, horizon::LodKind)>,
    ),
) -> (Vec<solids::Solid>, Vec<pieces::Piece>) {
    let started = std::time::Instant::now();
    let clutter = clutter::build(map, kerb, trees);
    let count = |m: &HashMap<(i32, i32), MeshData>| -> usize {
        m.values().map(|d| d.indices.len() / 3).sum()
    };
    let (solid_tris, leaf_tris) = (count(&clutter.solid), count(&clutter.leaves));
    // Sans platanes (ville sans arbres ronds), le petit mobilier ne projette pas d'ombre.
    let shade = trees != clutter::Trees::Off;
    for ((cx, cz), d) in clutter.solid {
        spawn_lod(
            &format!("Clutter {cx},{cz}"),
            d,
            decor,
            shade,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::DetailLight)),
        );
    }
    if shade {
        let leaf_material = materials.add(StandardMaterial {
            base_color_texture: Some(images.add(repeat_mask_image(
                clutter::leaf_atlas(),
                clutter::LEAF_ATLAS as u32,
            ))),
            alpha_mode: AlphaMode::Mask(LEAF_ALPHA_CUTOFF),
            // Vues des deux faces, sans retourner la normale : le houppier s'éclaire comme un volume.
            cull_mode: None,
            double_sided: false,
            perceptual_roughness: 0.7,
            diffuse_transmission: LEAF_TRANSMISSION,
            ..default()
        });
        fine.register(&leaf_material, FineKind::Lit);
        for ((cx, cz), d) in clutter.leaves {
            spawn_lod(
                &format!("Leaves {cx},{cz}"),
                d,
                &leaf_material,
                true,
                Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
            );
        }
    }
    info!(
        "rue dense : {:?}, {solid_tris} triangles pleins, {leaf_tris} de feuillage, {:.0} ms",
        clutter.counts,
        started.elapsed().as_secs_f64() * 1000.0
    );
    (clutter.solids, clutter.pieces)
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
    (mut images, mut fine): (ResMut<Assets<Image>>, ResMut<FineLooks>),
    (mut wear_materials, mut lits): (
        ResMut<Assets<wear::WearMaterial>>,
        ResMut<Assets<light::LitMaterial>>,
    ),
    (assets, mut kit_materials): (Res<AssetServer>, ResMut<Assets<kit::KitMaterial>>),
    quality: Res<Quality>,
) {
    // Murs : texture × couleur de sommet (teinte du bâtiment), base blanche. Le style des façades
    // (volets, pièces derrière les vitres) vient du profil de ville. Sans fenêtres en profondeur,
    // les vitres s'allument par l'atlas émissif, comme avant P65.
    let style = &crate::city::profile().facade_style;
    // Cinéma : façades en relief et rue dense, si la ville les demande (lu une fois au chargement).
    let cinema = crate::city::profile()
        .cinema
        .as_ref()
        .filter(|_| quality::cinema_on(*quality));
    let relief_on = style.haussmann && cinema.is_some_and(|c| c.facade_relief);
    // Matières scannées (Cinéma) : un dossier de textures 2K à la place de `textures/`.
    let looks = cinema.and_then(|c| c.materials.as_ref());
    let (stone_dir, stone_tile) = texture_set(looks, "stone", STONE_TILE);
    let stone_grain = images.add(tiled_texture(&format!("{stone_dir}/stone_nrm.png"), false));
    fine.set_grain(stone_grain.clone());
    let mut facade_ext =
        facade_mat::FacadeExt::from_style(style, Some(stone_grain.clone()), relief_on);
    if stone_dir != NORMAL_TEXTURES {
        facade_ext.params.style.w = stone_tile;
    }
    let wall = facade_materials.add(FacadeMaterial {
        base: StandardMaterial {
            base_color_texture: Some(images.add(facade_image())),
            emissive_texture: (!style.interior_windows)
                .then(|| images.add(facade_emissive_image())),
            emissive: LinearRgba::BLACK, // `world/` l'allume la nuit
            perceptual_roughness: 0.95,
            ..default()
        },
        extension: facade_ext,
    });
    // Balcons : fer forgé, barreaux découpés par la transparence de la texture.
    let balcony_material = materials.add(StandardMaterial {
        base_color_texture: Some(
            images.add(repeat_mask_image(balcony::atlas(), balcony::SIZE as u32)),
        ),
        // Seuil bas : au loin, les mipmaps moyennent les barreaux et le vide.
        alpha_mode: AlphaMode::Mask(0.35),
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
    let water = mat(WATER_COLOR);
    let (red, white) = (mat(BARRIER_RED), mat(BARRIER_WHITE));
    let decor = mat(Color::WHITE); // décor : couleurs de sommet
    let basin = materials.add(StandardMaterial {
        base_color: POND_COLOR,
        perceptual_roughness: 0.06,
        reflectance: 0.6,
        ..default()
    });
    // Quais : pierre de taille en assises, salie au pied par l'eau (couleurs de sommet).
    let quay = materials.add(StandardMaterial {
        base_color: QUAY_COLOR,
        base_color_texture: Some(images.add(repeat_mask_image(
            quay::ashlar_texture(),
            quay::ASHLAR_SIZE as u32,
        ))),
        perceptual_roughness: 0.9,
        ..default()
    });
    // Toits : feuilles de zinc à joints debout, colorées par sommet.
    let roof = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(repeat_mask_image(
            mansard::zinc_texture(),
            mansard::ZINC_SIZE as u32,
        ))),
        perceptual_roughness: 0.55,
        ..default()
    });
    // En Cinéma, ces matériaux reçoivent leur version fine (`fine.rs`).
    fine.register(&water, FineKind::River);
    fine.register(&basin, FineKind::Basin);
    fine.register(&quay, FineKind::Stone { tile: 1.8 });
    fine.register(&roof, FineKind::Metal);
    fine.register(&decor, FineKind::Decor);
    fine.register(&balcony_material, FineKind::Lit);
    // Sols (P84) : un seul shader, une texture de couleur et une de relief par matière.
    let mut ground_material = |name: &str, tint, tile: f32, puddles, relief, stains| {
        // Le bitume couvre de longues lignes droites : sa texture ne doit jamais se répéter.
        let untiled = if name == "asphalt" { 1.0 } else { 0.0 };
        let (dir, tile) = texture_set(looks, name, tile);
        let mut texture = |suffix: &str, srgb| {
            images.add(tiled_texture(&format!("{dir}/{name}{suffix}.png"), srgb))
        };
        road_materials.add(RoadMaterial {
            base: StandardMaterial {
                base_color: tint,
                ..default()
            },
            extension: puddles::RoadExt {
                params: puddles::RoadParams {
                    wet: Vec4::new(0.0, puddles, relief, stains),
                    sky_low: Vec4::new(0.0, 0.0, 0.0, tile),
                    sky_high: Vec4::ZERO,
                    look: Vec4::new(untiled, 0.0, 0.0, 0.0),
                },
                colour: Some(texture("", true)),
                relief: Some(texture("_nrm", false)),
                ..default()
            },
        })
    };
    let asphalt = ground_material("asphalt", ASPHALT_TINT, roads::ASPHALT_TILE, 1.0, 0.8, 0.45);
    let sidewalk = ground_material(
        "sidewalk",
        SIDEWALK_TINT,
        roads::SIDEWALK_TILE,
        0.0,
        0.9,
        0.30,
    );
    let ground = ground_material("ground", GROUND_TINT, GROUND_TILE, 0.0, 1.0, 0.35);
    let grass = ground_material("grass", GRASS_TINT, GRASS_TILE, 0.0, 1.0, 0.60);
    let curb = ground_material("sidewalk", CURB_TINT, roads::SIDEWALK_TILE, 0.0, 0.6, 0.30);
    let concrete = ground_material("asphalt", CONCRETE_TINT, CONCRETE_TILE, 0.7, 0.5, 0.40);
    let wear = wear_materials.add(wear::WearMaterial::default());
    // Marquages usés (P64) : la peinture blanche est trouée par un masque répété tous les 3 m.
    let marking = images.add(repeat_mask_image(decals::worn_mask(), 128));
    let marking = materials.add(StandardMaterial {
        base_color: MARKING_COLOR,
        base_color_texture: Some(marking),
        alpha_mode: AlphaMode::Mask(0.5),
        perceptual_roughness: 0.85,
        ..default()
    });
    fine.register(&marking, FineKind::Lit);
    // `casts_shadow = false` pour le sol, l'eau et les routes : rien à ombrer dessous.
    // Lumière du ciel précalculée pour toute la ville.
    if let Some(baked) = light::build(&map, &map.trees, style.mansard_height, &mut images) {
        commands.insert_resource(baked);
    }

    let mut spawn_lod = |name: &str,
                         data: MeshData,
                         material: &dyn Paint,
                         casts_shadow: bool,
                         lod: Option<((i32, i32), f32, horizon::LodKind)>| {
        if !data.is_empty() {
            let light = matches!(lod, Some((_, _, horizon::LodKind::DetailLight)))
                .then(|| data.simplified(horizon::FAR_MESH_CELL));
            let near = meshes.add(to_mesh(data));
            let mut e = commands.spawn((
                Name::new(name.to_string()),
                Mesh3d(near.clone()),
                Visibility::Visible,
            ));
            if let Some(light) = light.filter(|l| !l.is_empty()) {
                e.insert(horizon::FarMesh {
                    near,
                    far: meshes.add(to_mesh(light)),
                    shown: false,
                });
            }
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
    let floor = areas(&map.ground, 0.0);
    spawn("Ground", floor, &ground, false);
    spawn("Green", areas(&map.green, GRASS_Y), &grass, false);
    // L'eau navigable passe sous les tabliers des ponts (la découpe ne sert qu'à la terre).
    let river = &river(&map);
    spawn("Water", areas(river, water_y()), &water, false);
    // Les bassins : de l'eau au ras du sol, et leur margelle.
    let basins: Vec<_> = pond::ponds(&map.water).cloned().collect();
    let mut rims = MeshData::default();
    for basin in &basins {
        pond::rim(&mut rims, basin);
    }
    spawn("Ponds", areas(&basins, pond::POND_Y), &basin, false);
    spawn("Pond rims", rims, &decor, true);

    // Parois de quai, de l'eau au sol. Anneaux inversés : la face visible regarde l'eau. Une
    // copie arrêtée sous le sol sert de mur à la caméra d'un bateau (rien d'autre ne la touche).
    let (mut quays, mut quay_solid) = (MeshData::default(), MeshData::default());
    for a in river {
        for ring in std::iter::once(&a.outer).chain(&a.holes) {
            let rev: Vec<_> = ring.iter().rev().copied().collect();
            quay::add_quay(&mut quays, &rev, water_y(), 0.0);
            quay_solid.add_walls_between(&rev, water_y(), QUAY_SOLID_TOP);
        }
    }
    spawn("Quays", quays, &quay, false);
    let quay_solid = wall_collider(&quay_solid);

    // Bords : murs invisibles (zone jouable + eau en retrait), barrières aux routes coupées.
    let wide: Vec<_> = pond::rivers(&map.water).cloned().collect();
    let rings = bounds::boundary_rings(&map.play_ring(), &wide, WATER_SETBACK);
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
    walls.add_walls(&map.play_ring(), BOUNDARY_H);
    for ring in &bounds::water_rings(&map.water, WATER_SETBACK) {
        walls.add_walls(ring, WATER_WALL_H);
    }
    let boundary = wall_collider(&walls);

    // Bâtiments : murs texturés, murs simples (collider) et toits fusionnés par chunk.
    // Teinte, décalage des travées et nuance de tuile tirés du hash de l'id.
    let linear = |c: Color| c.to_linear().to_f32_array();
    let light = linear(Color::WHITE);
    let mut buildings: HashMap<(i32, i32), [MeshData; 4]> = HashMap::new();
    let (mut gabled, mut mansards) = (0, 0);
    // Murs mitoyens : ni corniche ni balcon ni pente de toit de ce côté (P84).
    let party = mansard::party_walls(&map.buildings);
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
    let panes: Vec<[Vec3; 4]> = placed
        .iter()
        .filter_map(|p| p.glass.map(|g| g.map(Vec3::from)))
        .collect();
    let banks: Vec<&str> = placed
        .iter()
        .filter(|p| p.bank)
        .map(|p| p.building.as_str())
        .collect();
    let mut balconies: HashMap<(i32, i32), MeshData> = HashMap::new();
    // Balcons filants, et poses des pièces modélisées (`kit.rs`), par cases plus petites.
    let mut long_rails: HashMap<dressing::Cell, MeshData> = HashMap::new();
    let mut spots = dressing::Spots::default();
    for (bi, b) in map.buildings.iter().enumerate() {
        let [walls, plain, roofs, details] = buildings
            .entry(chunk_of(ring_centroid(&b.outer)))
            .or_default();
        let h = facade::building_hash(&b.id);
        let landmark = stone.contains(&b.id.as_str());
        let tint = linear(if landmark {
            landmarks::STONE
        } else if banks.contains(&b.id.as_str()) {
            BANK_TINT
        } else if style.wall_colors.is_empty() {
            FACADE_TINTS[(h % FACADE_TINTS.len() as u64) as usize]
        } else {
            let [r, g, b] = style.wall_colors[(h % style.wall_colors.len() as u64) as usize];
            Color::srgb(r, g, b)
        });
        let cornice = std::array::from_fn(|i| tint[i] + (light[i] - tint[i]) * CORNICE_LIGHTEN);
        let offset = ((h >> 8) % facade::ATLAS_COLS as u64) as f32;
        let option = styles[b.id.as_str()];
        // L'alpha de la couleur de sommet porte le choix de volets au shader des façades.
        let mut wall_tint = tint;
        wall_tint[3] = facade::style_alpha(option.shutters);
        let tall = b.wall_h >= mansard::MIN_WALL_H;
        for (k, ring) in std::iter::once(&b.outer).chain(&b.holes).enumerate() {
            let seed = (h >> 24) as u32 % 16 + k as u32;
            let shared: Vec<bool> = party[bi][k].iter().map(Option::is_some).collect();
            // Façade en relief (Cinéma) : la rue seulement, ni les murs mitoyens ni les cours.
            let relief_party = (relief_on && k == 0).then_some(&shared);
            if style.haussmann {
                dressing::dress(
                    &mut spots,
                    &dressing::Front {
                        ring,
                        party: &shared,
                        wall_h: b.wall_h,
                        hash: h,
                        balconies: option.balcony && tall && k == 0,
                        cornice: tall,
                        trim: tint.map(|c| c * KIT_LIGHTEN),
                    },
                );
            }
            let mut holes: Vec<geometry::Recess> = if k == 0 {
                recesses.get(&bi).cloned().unwrap_or_default()
            } else {
                Vec::new()
            };
            if let Some(flags) = relief_party {
                holes.extend(relief::window_recesses(ring, b.wall_h, flags));
            }
            walls.add_facade(
                ring,
                b.wall_h,
                geometry::WallLayout {
                    offset,
                    grand: style.haussmann,
                    seed,
                },
                wall_tint,
                cornice,
                &holes,
                &shared,
            );
            if let Some(flags) = relief_party {
                let trim = std::array::from_fn(|i| tint[i] + (light[i] - tint[i]) * TRIM_LIGHTEN);
                relief::add_relief(
                    walls,
                    ring,
                    b.wall_h,
                    flags,
                    &relief::Dressing {
                        seed,
                        tint: wall_tint,
                        trim,
                        long_balconies: option.balcony && tall,
                    },
                );
            }
            plain.add_walls(ring, b.wall_h);
        }
        if !style.haussmann && option.balcony && b.wall_h >= balcony::MIN_WALL_H {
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
        let relief = mansard::Colors {
            stone: cornice,
            window: wall_tint,
            zinc: tile,
        };
        if style.haussmann && tall {
            mansard::add_cornice(walls, roofs, b, &party[bi], relief);
            if option.balcony {
                mansard::add_long_balconies(walls, &mut long_rails, b, &party[bi][0], relief);
            }
        }
        // Combles à la Mansart ; un bâtiment trop bas ou trop étroit garde l'ancien toit.
        let height = style.mansard_height;
        if height > 0.0
            && tall
            && mansard::add_mansard(
                walls,
                roofs,
                details,
                b,
                bi,
                &party[bi],
                height,
                (h >> 24) as u32 % 16,
                relief,
            )
        {
            mansards += 1;
            continue;
        }
        gabled += usize::from(roof::add_roof(walls, roofs, b, colors));
    }
    // Vitrines des commerces placés : une fenêtre sur boutique, dessinée par le shader des murs.
    if style.interior_windows {
        for (i, p) in placed.iter().enumerate() {
            let Some(g) = p.glass else { continue };
            let chunk = chunk_of(ring_centroid(&map.buildings[p.edge.0].outer));
            let [walls, ..] = buildings.entry(chunk).or_default();
            let mut color = light;
            color[3] = facade::style_alpha(None);
            walls.push_quad(g, facade::shop_window_uv(i), p.normal, color);
        }
    }
    info!(
        "toits : {gabled} à deux pans, {mansards} combles à la Mansart sur {}",
        map.buildings.len()
    );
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
    for (cell, d) in long_rails {
        spawn_lod(
            &format!("Long balconies {},{}", cell.0, cell.1),
            d,
            &balcony_material,
            true,
            Some((cell, dressing::CELL, horizon::LodKind::Rail(cell))),
        );
    }
    for ((cx, cz), [walls, plain, roofs, details]) in buildings {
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
        spawn_lod(
            &format!("Roof details {cx},{cz}"),
            details,
            &roof,
            false,
            Some(((cx, cz), geometry::CHUNK_SIZE, horizon::LodKind::RoofDetail)),
        );
    }

    // Routes (P27) : chaussée, trottoirs surélevés avec bordure, marquages. Par chunk.
    let started = std::time::Instant::now();
    let mut road_tris = 0;
    let mut kerb = Kerb::default();
    for ((cx, cz), (road, side)) in
        roads::areas_by_chunk(&map.roads, &map.footways, &map.plazas, &map.water)
    {
        kerb.add_chunk((cx, cz), &side);
        let (mut flat, mut top, mut curbs) = Default::default();
        roads::add_area(&mut flat, &road, roads::ROAD_Y);
        roads::add_area(&mut top, &side, roads::CURB_H);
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
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Detail)),
        );
    }
    let junctions = roads::junctions(&map.graph);
    // Usure de la chaussée, dans le repère de chaque rue (traces de roues, joints, fissures).
    for ((cx, cz), d) in wear::strips(&map.roads, &junctions) {
        spawn_lod(
            &format!("Road wear {cx},{cz}"),
            d,
            &wear,
            false,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::Buildings)),
        );
    }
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
    fine.register(&decal_material, FineKind::Lit);
    info!(
        "routes : {road_tris} triangles, {lines} morceaux de ligne, {stripes} bandes de zébra, \
         {} lignes d'arrêt, {:.0} ms",
        quads.len() - lines - stripes,
        started.elapsed().as_secs_f64() * 1000.0
    );

    // Enseignes 4 fois plus fines, noms en capitales à empattements : dès la qualité Haute (P85),
    // si la ville les demande. Elles ne coûtent qu'une texture plus grande.
    let fine_signs = crate::city::profile()
        .cinema
        .as_ref()
        .is_some_and(|c| c.fine_signs)
        && quality::street_clutter_on(*quality);
    let shop_image = images.add(atlas_image(if fine_signs {
        shops::atlas_hd(SIGN_ATLAS_SCALE)
    } else {
        shops::atlas()
    }));
    let shop_material = materials.add(StandardMaterial {
        base_color_texture: Some(shop_image.clone()),
        emissive_texture: Some(shop_image),
        emissive: LinearRgba::BLACK,
        perceptual_roughness: 0.6,
        ..default()
    });
    let signs = placed.len();
    for ((cx, cz), d) in shops::meshes(&placed, style.interior_windows) {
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
    // Rue dense (`clutter.rs`) si la ville la prévoit : son mobilier dès la qualité Haute ; en
    // Cinéma, ses platanes à vrai feuillage remplacent aussi les arbres du décor de base, si la
    // ville a des arbres à couronne ronde.
    let city_clutter = crate::city::profile()
        .cinema
        .as_ref()
        .is_some_and(|c| c.street_clutter);
    let clutter_on = city_clutter && quality::street_clutter_on(*quality);
    let round = crate::city::profile().round_trees;
    // Platanes à vrai feuillage (P85) : allégés en Haute et Ultra, complets en Cinéma.
    let plane_trees = match (clutter_on && round, cinema.is_some()) {
        (false, _) => clutter::Trees::Off,
        (true, false) => clutter::Trees::Light,
        (true, true) => clutter::Trees::Full,
    };
    let mut props = props::build(&map, &kerb, plane_trees == clutter::Trees::Off);
    let haunts = Haunts::new(&map, &placed, &props);
    let mut street_solids = std::mem::take(&mut props.solids);
    let mut loose = Vec::new();
    let tris: usize = props.chunks.values().map(|d| d.indices.len() / 3).sum();
    for ((cx, cz), d) in props.chunks {
        spawn_lod(
            &format!("Props {cx},{cz}"),
            d,
            &decor,
            true,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::DetailLight)),
        );
    }
    if clutter_on {
        let (solids, pieces) = spawn_clutter(
            (&map, &kerb),
            plane_trees,
            &decor,
            (&mut materials, &mut fine),
            &mut images,
            &mut spawn_lod,
        );
        street_solids.extend(solids);
        loose.extend(pieces);
    } else {
        // Les deux-roues se conduisent (`player::bike`) : ils existent dans toutes les qualités et
        // toutes les villes, même quand le reste de la rue dense est coupé.
        let bikes = clutter::build(&map, &kerb, clutter::Trees::Off).pieces;
        loose.extend(bikes.into_iter().filter(|p| p.kind.rideable()));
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
    fine.register(&poster_material, FineKind::Lit);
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
    // Terrasses des cafés et restaurants, sacs-poubelles (P64) et devantures des commerces.
    loose.extend(props::street_furniture(
        &placed,
        &props::Blocked::new(&map),
        &kerb,
    ));
    let mut street = HashMap::new();
    shopfront::build(&placed, &mut street);
    for ((cx, cz), d) in street {
        spawn_lod(
            &format!("Terraces {cx},{cz}"),
            d,
            &decor,
            true,
            Some(((cx, cz), roads::ROAD_CHUNK, horizon::LodKind::DetailLight)),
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
    kit::install(
        &mut commands,
        &assets,
        &mut kit_materials,
        spots,
        Some(stone_grain),
        wall.clone(),
    );
    commands.insert_resource(neon_mats);
    commands.insert_resource(neon::AdState::new());
    // Feux : une entité par lentille (disque ou bonhomme), allumée ou éteinte.
    let lens_mats = LensMaterials {
        lit: props::Bulb::ALL.map(|b| {
            let c = bulb_color(b);
            materials.add(StandardMaterial {
                base_color: c.into(),
                emissive: LinearRgba::from(c) * 2.5,
                unlit: true,
                ..default()
            })
        }),
        dark: props::Bulb::ALL.map(|b| {
            let c = bulb_color(b);
            materials.add(StandardMaterial {
                base_color: Color::srgb(c.red * 0.12, c.green * 0.12, c.blue * 0.12),
                perceptual_roughness: 0.15,
                reflectance: 0.6,
                ..default()
            })
        }),
    };
    let disc = meshes.add(Circle::new(0.5));
    let stand = meshes.add(to_mesh(props::walk_figure(false)));
    let walk = meshes.add(to_mesh(props::walk_figure(true)));
    for l in &props.lenses {
        let mesh = match l.bulb {
            props::Bulb::WalkStop => stand.clone(),
            props::Bulb::WalkGo => walk.clone(),
            _ => disc.clone(),
        };
        commands.spawn((
            Name::new("Signal lens"),
            SignalLens {
                node: l.node,
                group: l.group,
                bulb: l.bulb,
            },
            Mesh3d(mesh),
            MeshMaterial3d(lens_mats.dark[0].clone()),
            Transform::from_translation(Vec3::from(l.pos))
                .with_rotation(Quat::from_rotation_y(l.yaw))
                .with_scale(Vec3::splat(l.size)),
            NotShadowCaster,
            // Une lentille de 20 cm ne fait plus qu'un pixel à cette distance.
            Visibility::Visible,
            horizon::LodCell {
                center: Vec2::new(l.pos[0], l.pos[2]),
                kind: horizon::LodKind::Detail,
                visible: true,
            },
        ));
    }
    commands.insert_resource(haunts);
    commands.insert_resource(LampPosts(
        props.lamps.iter().map(|p| Vec3::from(*p)).collect(),
    ));
    commands.insert_resource(lens_mats);
    commands.insert_resource(wear::WearLook(wear));
    commands.insert_resource(NightLit {
        walls: wall.clone(),
        shops: shop_material.clone(),
        lamps: lamp_material.clone(),
        grounds: vec![asphalt, sidewalk, ground, grass, curb, concrete],
    });
    // Horizon (P66) : bâtiments lointains en instances, relief en silhouette, nuage de lumières.
    let horizon_vis = horizon::spawn_horizon(
        &mut commands,
        &mut meshes,
        &mut materials,
        &mut lits,
        &map.ground,
        &map.water,
        &map.horizon_buildings,
        crate::city::profile().horizon.as_ref(),
    );
    commands.insert_resource(horizon_vis);
    info!(
        "décor : {tris} triangles, {} feux ; horizon : {} boîtes",
        props.lenses.len(),
        map.horizon_buildings.len()
    );

    if let Some(c) = quay_solid {
        commands.spawn((
            Name::new("Quay walls"),
            RigidBody::Static,
            c,
            CollisionLayers::new(GameLayer::Building, avian3d::prelude::LayerMask::NONE),
        ));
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

    // Décor en dur : un collider composé par case (troncs et mâts ronds, bancs et abribus en
    // pavés). Seuls ceux de la zone jouable : au-delà, les murs invisibles arrêtent tout.
    let play = map.play_ring();
    street_solids.retain(|s| props::point_in_ring(s.at, &play));
    for ((cx, cz), cell) in solids::by_cell(&street_solids) {
        let shapes = cell
            .iter()
            .map(|s| {
                let at = Vec3::new(s.at[0], s.h / 2.0, s.at[1]);
                match s.shape {
                    solids::Shape::Round(r) => (at, Quat::IDENTITY, Collider::cylinder(r, s.h)),
                    solids::Shape::Box { half, yaw } => (
                        at,
                        Quat::from_rotation_y(yaw),
                        Collider::cuboid(2.0 * half[0], s.h, 2.0 * half[1]),
                    ),
                }
            })
            .collect();
        commands.spawn((
            Name::new(format!("Street solids {cx},{cz}")),
            RigidBody::Static,
            Collider::compound(shapes),
            prop_layers(),
        ));
    }
    loose.retain(|p| props::point_in_ring(p.at, &play));
    let (solid_count, loose_count) = (street_solids.len(), loose.len());
    // Les piétons contournent aussi le mobilier arrachable, à sa place d'origine.
    street_solids.extend(loose.iter().map(|p| solids::Solid::round(p.at, p.r, p.h)));
    let index = pieces::spawn_pieces(&mut commands, &mut meshes, &decor, loose);
    commands.insert_resource(index);
    commands.insert_resource(StreetSolids(solids::SolidGrid::new(street_solids)));
    commands.insert_resource(kerb);
    commands.insert_resource(Panes(panes));
    info!("décor en dur : {solid_count} solides, {loose_count} objets arrachables");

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

/// La carte de la ville choisie, lue comme le jeu la lit.
#[cfg(test)]
pub(crate) fn test_map() -> MapFile {
    let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
    serde_json::from_str(&text).expect("map lisible")
}

/// Les places où s'installer dans la ville choisie.
#[cfg(test)]
pub(crate) fn haunts_of_the_real_map() -> Haunts {
    let map = test_map();
    let props = props::build(&map, &Kerb::default(), false);
    Haunts::new(&map, &shops::place(&map), &props)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cinema_tiles_keep_the_ratio_between_grounds() {
        // Bordure réglée à 1,8 m pour une texture de 1,8 m ; la texture Cinéma mesure 2 m.
        assert!((scaled_tile(1.8, 1.8, 2.0) - 2.0).abs() < 1e-6);
        // Béton à 4,5 m sur l'asphalte de 3,2 m : même rapport avec un asphalte de 3 m.
        assert!((scaled_tile(4.5, 3.2, 3.0) - 4.5 * 3.0 / 3.2).abs() < 1e-6);
        // Côté inconnu : on garde le réglage.
        assert_eq!(scaled_tile(2.6, 2.6, 0.0), 2.6);
    }

    #[test]
    fn missing_cinema_texture_falls_back_to_the_normal_one() {
        let m = CinemaMaterials {
            dir: "textures/absent".into(),
            asphalt_tile: 3.0,
            ..default()
        };
        assert_eq!(
            texture_set(Some(&m), "asphalt", 3.2),
            (NORMAL_TEXTURES.to_string(), 3.2)
        );
        assert_eq!(
            texture_set(None, "stone", STONE_TILE),
            (NORMAL_TEXTURES.to_string(), STONE_TILE)
        );
    }
}
