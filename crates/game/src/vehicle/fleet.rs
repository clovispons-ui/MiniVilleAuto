//! Le parc de voitures générées par le code (P60) : à partir des dix fiches de `assets/vehicles/`,
//! les maillages de chaque type et de chaque niveau de détail sont construits **une fois** au
//! démarrage, puis partagés par toutes les voitures du jeu. Les matériaux (peinture vernie, vitre,
//! chrome, caoutchouc…) le sont aussi : Bevy regroupe en un seul lot les voitures qui ont le même
//! maillage et le même matériau, d'où une palette de peintures limitée.
//!
//! Repère : la voiture générée regarde vers +Z, son origine est au sol au centre de l'empreinte.
//! Dans le jeu l'avant est -Z et le corps physique est centré sur son collider : la scène reçoit
//! donc un demi-tour autour de Y et une descente de la demi-hauteur du collider.
//!
//! Les voitures importées (`imported.rs`) suivent les fiches dans le parc, avec les mêmes trois
//! niveaux de détail, portes et roues ; leur teinte est dans un `MeshTag` et non dans un matériau.

use bevy::camera::visibility::VisibilityRange;
use bevy::gltf::GltfAssetLabel;
use bevy::image::{ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::math::Affine2;
use bevy::mesh::MeshTag;
use bevy::prelude::*;

use super::body::details::{build_car, driver_seat};
use super::body::loft::{BodyMesh, Door, Slot};
use super::body::mesh::append;
use super::body::plate;
use super::body::spec::{BodySpec, KINDS};
use super::body::wheel::{WheelMount, wheel_mounts};
use super::catalog;
use super::dents::Crushable;
use super::doors::DoorPivot;
use super::imported::{self, Import, Piece};
use super::lamps::{self, LampPoints};
use super::skin::{self, CarSkin};
use super::visual::{CarScene, Rig, Wheel};
use crate::core::VehicleKind;
use crate::map::{MeshData, atlas_image, to_mesh};

// --- Réglages -------------------------------------------------------------------------------

/// Distances de changement de niveau de détail (m) : détaillé en dessous de `NEAR`, moyen
/// jusqu'à `FAR`, simple au-delà.
pub const LOD_NEAR: f32 = 20.0;
pub const LOD_FAR: f32 = 66.0;
/// Côté des cases où se fondent les sommets d'une voiture lointaine (m) : un pixel et demi à
/// `LOD_FAR`.
const FAR_CAR_CELL: f32 = 0.07;
/// Zoom (voir `map::camera_zoom`) sous lequel on regarde dans la lunette, et portée du niveau moyen
/// dans ce cas (m) : `LOD_FAR` divisé par le zoom de la lunette.
const SCOPE_ZOOM: f32 = 0.5;
const SCOPE_FAR: f32 = 380.0;
/// Les deux couches de vernis de la peinture : intensité et rugosité.
const CLEARCOAT: f32 = 1.0;
const CLEARCOAT_ROUGHNESS: f32 = 0.20;
/// Métal d'une peinture métallisée : modéré, car sans carte d'environnement le métal pur est noir.
const METALLIC_PAINT: f32 = 0.35;
/// Jaune du taxi (sRGB) et blanc de la police (la livrée noire et blanche vient des sommets).
const TAXI_YELLOW: [f32; 3] = [0.95, 0.72, 0.08];
/// Textures des voitures importées : filtrage des surfaces vues de biais.
const ANISOTROPY: u16 = 8;

/// Indices des fiches dans `KINDS` (même ordre que le showroom).
pub const CITY: usize = 0;
pub const SEDAN: usize = 1;
pub const SPORTS: usize = 2;
pub const SUV: usize = 3;
pub const LUXURY_SUV: usize = 4;
pub const RACE: usize = 5;
pub const TAXI: usize = 6;
pub const POLICE: usize = 7;
pub const VAN: usize = 8;
pub const TRUCK: usize = 9;
/// Première voiture importée : la fiche `IMPORTED + i` est le modèle `i` de `imported::catalog`.
pub const IMPORTED: usize = KINDS.len();

/// Les fiches sont embarquées dans le binaire, comme la police et la palette : rien à lire sur le
/// disque. Un test vérifie qu'elles sont identiques aux fichiers.
const SHEETS: [&str; 10] = [
    include_str!("../../../../assets/vehicles/citadine.json"),
    include_str!("../../../../assets/vehicles/berline.json"),
    include_str!("../../../../assets/vehicles/sportive.json"),
    include_str!("../../../../assets/vehicles/suv.json"),
    include_str!("../../../../assets/vehicles/suv_luxe.json"),
    include_str!("../../../../assets/vehicles/course.json"),
    include_str!("../../../../assets/vehicles/taxi.json"),
    include_str!("../../../../assets/vehicles/police.json"),
    include_str!("../../../../assets/vehicles/camionnette.json"),
    include_str!("../../../../assets/vehicles/camion.json"),
];

/// Fiche utilisée par un type de véhicule du catalogue.
pub const fn body_of(kind: VehicleKind) -> usize {
    match kind {
        VehicleKind::City => CITY,
        VehicleKind::Sedan => SEDAN,
        VehicleKind::Suv => SUV,
        VehicleKind::Police => POLICE,
        VehicleKind::Sports => SPORTS,
        VehicleKind::LuxurySuv => LUXURY_SUV,
        VehicleKind::Race => RACE,
        VehicleKind::Taxi => TAXI,
        VehicleKind::Van => VAN,
        VehicleKind::Truck => TRUCK,
    }
}

// --- Matériaux ------------------------------------------------------------------------------

/// Matériau d'un emplacement de la coque. La peinture (`Slot::Paint`) est traitée à part ; les
/// feux sont **éteints** (P61 les allumera).
pub fn slot_material(slot: Slot) -> StandardMaterial {
    let plain = |c: [f32; 3], rough: f32| StandardMaterial {
        base_color: Color::srgb(c[0], c[1], c[2]),
        perceptual_roughness: rough,
        ..default()
    };
    match slot {
        Slot::Paint => plain([1.0, 1.0, 1.0], 0.4),
        Slot::Glass => StandardMaterial {
            base_color: Color::srgba(0.05, 0.07, 0.1, 0.42),
            perceptual_roughness: 0.05,
            reflectance: 0.9,
            alpha_mode: AlphaMode::Blend,
            double_sided: true,
            cull_mode: None,
            ..default()
        },
        Slot::Trim => plain([0.035, 0.035, 0.04], 0.8),
        Slot::Lens => plain([0.30, 0.012, 0.018], 0.10),
        Slot::Gloss => StandardMaterial {
            reflectance: 0.7,
            ..plain([0.012, 0.012, 0.014], 0.12)
        },
        Slot::Head => plain([0.9, 0.9, 0.85], 0.1),
        Slot::Drl => plain([0.9, 0.9, 0.9], 0.2),
        Slot::Tail => plain([0.45, 0.03, 0.03], 0.2),
        Slot::Brake => plain([0.55, 0.04, 0.04], 0.2),
        Slot::Reverse => plain([0.75, 0.75, 0.75], 0.2),
        Slot::Indicator => plain([0.7, 0.38, 0.05], 0.2),
        Slot::Chrome => StandardMaterial {
            metallic: 0.9,
            ..plain([0.8, 0.82, 0.85], 0.2)
        },
        Slot::Matte => plain([0.02, 0.02, 0.022], 0.7),
        Slot::Plate => plain([0.9, 0.88, 0.8], 0.5),
        // Livrée et habitacle : la couleur vient des sommets.
        Slot::Decal => plain([1.0, 1.0, 1.0], 0.6),
        Slot::Interior => plain([1.0, 1.0, 1.0], 0.85),
        Slot::SirenRed => plain([0.8, 0.05, 0.05], 0.2),
        Slot::SirenBlue => plain([0.05, 0.1, 0.9], 0.2),
        Slot::TaxiSign => plain([0.95, 0.85, 0.5], 0.3),
    }
}

/// Peinture vernie de couleur `rgb` (sRGB 0-255), métallisée ou non.
pub fn paint_material(rgb: [u8; 3], metallic: bool) -> StandardMaterial {
    let c = rgb.map(|v| v as f32 / 255.0);
    StandardMaterial {
        base_color: Color::srgb(c[0], c[1], c[2]),
        metallic: if metallic { METALLIC_PAINT } else { 0.0 },
        perceptual_roughness: 0.35,
        clearcoat: CLEARCOAT,
        clearcoat_perceptual_roughness: CLEARCOAT_ROUGHNESS,
        ..default()
    }
}

/// Matériaux d'une roue : pneu, jante, frein (le frein a ses couleurs dans les sommets).
pub fn wheel_materials() -> [StandardMaterial; 3] {
    [
        StandardMaterial {
            base_color: Color::srgb(0.03, 0.03, 0.03),
            perceptual_roughness: 0.9,
            ..default()
        },
        StandardMaterial {
            base_color: Color::srgb(0.7, 0.72, 0.75),
            metallic: 0.9,
            perceptual_roughness: 0.3,
            double_sided: true,
            cull_mode: None,
            ..default()
        },
        StandardMaterial {
            metallic: 0.6,
            perceptual_roughness: 0.45,
            ..default()
        },
    ]
}

/// Matériaux des plaques d'immatriculation : une seule image, une case par matériau.
pub fn plate_materials(images: &mut Assets<Image>) -> Vec<StandardMaterial> {
    let atlas = images.add(atlas_image(plate::atlas()));
    (0..plate::COUNT)
        .map(|i| {
            let [u, v, w, h] = plate::cell(i);
            StandardMaterial {
                base_color_texture: Some(atlas.clone()),
                uv_transform: Affine2::from_scale_angle_translation(
                    Vec2::new(w, h),
                    0.0,
                    Vec2::new(u, v),
                ),
                perceptual_roughness: 0.4,
                ..default()
            }
        })
        .collect()
}

// --- Le parc --------------------------------------------------------------------------------

/// Mesures d'un type utiles en jeu.
struct Frame {
    /// Collider : largeur, hauteur, longueur (m).
    size: Vec3,
    metallic: bool,
    wheel_radius: f32,
    /// Hauteur du nez : d'où sort la fumée du capot.
    nose_height: f32,
}

/// Les trois niveaux de détail d'un type : 0 simple, 1 moyen, 2 détaillé.
struct Kind {
    frame: Frame,
    /// Matériau d'une voiture importée ; `None` pour une voiture générée.
    import: Option<Handle<CarSkin>>,
    /// Par niveau : les pièces de la coque. Les portes du niveau détaillé sont fondues dans la
    /// coque (P74 les détachera). Aux niveaux simple et moyen, les quatre roues sont fondues dans
    /// la pièce `Detail` : à plus de 20 m, on ne voit ni leur rotation ni leur braquage.
    body: [Vec<(Part, Handle<Mesh>)>; 3],
    /// Roues du niveau détaillé : (indice du matériau, maillage) du pneu, de la jante, du frein. Une
    /// voiture importée n'a qu'une pièce, avec le matériau de sa caisse.
    wheel: Vec<(usize, Handle<Mesh>)>,
    wheel_scales: [f32; 4],
    doors: Vec<DoorMeshes>,
    mounts: [WheelMount; 4],
    lamps: LampPoints,
    /// Bassin du conducteur et hauteur intérieure du toit (repère de la fiche).
    driver: (Vec3, f32),
}

/// Place du conducteur, dans le repère de la voiture (avant -Z, origine au centre du collider) :
/// bassin posé sur le siège avant gauche, et hauteur intérieure du toit au-dessus.
#[derive(Component, Clone, Copy, Debug)]
pub struct DriverSeat {
    pub hip: Vec3,
    pub roof: f32,
}

struct DoorMeshes {
    side: f32,
    hinge: [f32; 3],
    parts: Vec<(Part, Handle<Mesh>)>,
}

/// Une pièce de la coque. Aux niveaux simple et moyen, tout ce qui n'est ni peinture, ni vitre,
/// ni gyrophare ou enseigne est fondu en une seule pièce `Detail` aux couleurs de sommet : trois
/// maillages par voiture au lieu d'une quinzaine (le banc de P60 l'a montré : un maillage de
/// plus coûte un lot de dessin, deux fois avec les ombres).
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Slot(Slot),
    Detail,
    /// Tôle, optiques, habitacle et roues d'une voiture importée : un seul atlas de textures.
    Import,
}

/// Emplacements qui gardent leur propre maillage aux niveaux simple et moyen.
fn stays_apart(slot: Slot) -> bool {
    matches!(
        slot,
        Slot::Paint | Slot::Glass | Slot::SirenRed | Slot::SirenBlue | Slot::TaxiSign
    )
}

/// Couleur de sommet (linéaire) d'une couleur sRGB du matériau d'un emplacement.
fn vertex_color(c: Color) -> [f32; 3] {
    let l = c.to_linear();
    [l.red, l.green, l.blue]
}

/// Maillages et matériaux de toutes les voitures du jeu.
#[derive(Resource)]
pub struct Fleet {
    kinds: Vec<Kind>,
    slots: Vec<Handle<StandardMaterial>>,
    /// Par peinture de la palette, puis par niveau de salissure (`skin::DIRT_LEVELS`) : unie,
    /// métallisée (P86 : reflets du ciel et salissures, `skin.rs`).
    paints: Vec<[[Handle<CarSkin>; 2]; 3]>,
    /// Police et taxi, par niveau de salissure.
    police_paint: [Handle<CarSkin>; 3],
    taxi_paint: [Handle<CarSkin>; 3],
    /// Vitres, par niveau de salissure.
    glass: [Handle<CarSkin>; 3],
    /// Pneu, jante, frein (niveau détaillé).
    wheel_mats: [Handle<StandardMaterial>; 3],
    /// Plaques d'immatriculation (niveau détaillé) : une par matériau, tirée au sort par voiture.
    plates: Vec<Handle<StandardMaterial>>,
    /// Matériau des pièces fondues aux niveaux simple et moyen (couleurs de sommet).
    detail: Handle<StandardMaterial>,
    /// Feux du gyrophare, allumés tour à tour par la police.
    pub siren_red: Handle<StandardMaterial>,
    pub siren_blue: Handle<StandardMaterial>,
}

/// Peinture d'une voiture : à la repeinture (P40), on échange les matériaux de ces pièces.
#[derive(Component)]
pub(super) struct PaintPart;

/// Ce qu'il faut savoir d'une scène pour créer son niveau détaillé à la demande.
#[derive(Component)]
pub(super) struct SceneInfo {
    body: usize,
    pub(super) paintable: bool,
    pub(super) metallic: bool,
    /// Peinture courante (change à la repeinture).
    pub(super) paint: Handle<CarSkin>,
    /// Niveau de salissure (indice dans `skin::DIRT_LEVELS`), tiré une fois pour toutes.
    pub(super) dirt: usize,
    /// Numéro de la plaque d'immatriculation, dans `Fleet::plates`.
    plate: usize,
    /// Teinte et salissure d'une voiture importée (`imported::tag`), nulles pour les autres.
    pub(super) tag: u32,
    /// Entité qui porte le niveau détaillé, tant qu'il existe.
    detail: Option<Entity>,
}

/// Maillages d'un type à un niveau : coque (portes fondues) et roue.
fn build_level(
    spec: &BodySpec,
    lvl: usize,
) -> (BodyMesh, super::body::wheel::WheelMesh, Vec<Door>) {
    let car = build_car(spec, lvl);
    let mut body = car.body;
    let mut doors = Vec::new();
    for door in car.doors {
        if lvl == 2 {
            doors.push(door);
        } else {
            for (slot, data) in door.mesh.into_parts() {
                if !data.is_empty() {
                    append(&mut body[slot], &data, Mat4::IDENTITY, None);
                }
            }
        }
    }
    (body, car.wheel, doors)
}

/// Fond `parts` en un seul maillage ; chaque emplacement est teinté de la couleur de son
/// matériau, sauf ceux qui ont déjà leurs couleurs de sommet (l'habitacle).
fn merge_tinted(parts: impl Iterator<Item = (Slot, MeshData)>) -> MeshData {
    let mut out = MeshData::default();
    for (slot, data) in parts {
        let own = !data.colors.is_empty();
        let tint = vertex_color(slot_material(slot).base_color);
        append(&mut out, &data, Mat4::IDENTITY, (!own).then_some(tint));
    }
    out
}

fn build_kind(spec: BodySpec, meshes: &mut Assets<Mesh>) -> Kind {
    let mut body: [Vec<(Part, Handle<Mesh>)>; 3] = Default::default();
    let mut wheel = Vec::new();
    let mut doors = Vec::new();
    let mut lamps = LampPoints::default();
    let mounts = wheel_mounts(&spec);
    let driver = driver_seat(&spec);
    let tyre = Color::srgb(0.03, 0.03, 0.03);
    let rim = Color::srgb(0.7, 0.72, 0.75);
    let brake = Color::srgb(0.25, 0.25, 0.27);
    for (lvl, parts) in body.iter_mut().enumerate() {
        let (b, w, door_data) = build_level(&spec, lvl);
        if lvl == 1 {
            lamps = lamps::from_body(&b, &spec);
        }
        if lvl == 2 {
            for door in door_data {
                let parts = door
                    .mesh
                    .into_parts()
                    .filter(|(_, data)| !data.is_empty())
                    .map(|(slot, data)| (Part::Slot(slot), meshes.add(to_mesh(data))))
                    .collect();
                doors.push(DoorMeshes {
                    side: door.side,
                    hinge: door.hinge,
                    parts,
                });
            }
            for (slot, data) in b.into_parts() {
                add_mesh_part(parts, meshes, Part::Slot(slot), data);
            }
            wheel = [w.tyre, w.rim, w.brake]
                .into_iter()
                .enumerate()
                .filter(|(_, d)| !d.is_empty())
                .map(|(i, d)| (i, meshes.add(to_mesh(d))))
                .collect();
        } else {
            let (apart, rest): (Vec<_>, Vec<_>) =
                b.into_parts().partition(|(s, _)| stays_apart(*s));
            // Le niveau simple ne se voit qu'au-delà de `LOD_FAR` : ses détails de moins d'un pixel
            // ou deux se fondent.
            let light = |d: MeshData| {
                if lvl == 0 {
                    d.simplified(FAR_CAR_CELL)
                } else {
                    d
                }
            };
            for (slot, data) in apart {
                add_mesh_part(parts, meshes, Part::Slot(slot), light(data));
            }
            let mut detail = merge_tinted(rest.into_iter());
            for m in &mounts {
                let rot = if m.flip {
                    Quat::from_rotation_y(std::f32::consts::PI)
                } else {
                    Quat::IDENTITY
                };
                let at = Mat4::from_rotation_translation(rot, m.pos);
                for (d, c) in [(&w.tyre, tyre), (&w.rim, rim), (&w.brake, brake)] {
                    append(&mut detail, d, at, Some(vertex_color(c)));
                }
            }
            add_mesh_part(parts, meshes, Part::Detail, light(detail));
        }
    }
    Kind {
        frame: Frame {
            size: Vec3::new(spec.width, spec.top(), spec.length),
            metallic: spec.metallic,
            wheel_radius: spec.wheel_radius,
            nose_height: spec.nose_height,
        },
        import: None,
        body,
        wheel,
        wheel_scales: [1.0; 4],
        doors,
        mounts,
        lamps,
        driver,
    }
}

/// Texture `<id>_<name>.ktx2` d'une voiture importée.
fn import_texture(assets: &AssetServer, id: &str, name: &str, srgb: bool) -> Handle<Image> {
    assets
        .load_builder()
        .with_settings(move |s: &mut ImageLoaderSettings| {
            s.is_srgb = srgb;
            let mut sampler = ImageSamplerDescriptor::linear();
            sampler.set_anisotropic_filter(ANISOTROPY);
            s.sampler = ImageSampler::Descriptor(sampler);
        })
        .load(format!("{}/{id}_{name}.ktx2", imported::DIR))
}

/// Matériau d'une voiture importée : son atlas, et le vernis que le shader réserve à la peinture.
/// Sans serveur d'assets (tests), la voiture existe sans image.
fn import_material(car: &Import, assets: Option<&AssetServer>) -> StandardMaterial {
    let texture = |name: &str, srgb| assets.map(|a| import_texture(a, &car.id, name, srgb));
    StandardMaterial {
        base_color_texture: texture("color", true),
        metallic_roughness_texture: texture("surface", false),
        metallic: 1.0,
        perceptual_roughness: 1.0,
        clearcoat: CLEARCOAT,
        clearcoat_perceptual_roughness: CLEARCOAT_ROUGHNESS,
        ..default()
    }
}

/// Un modèle importé, rangé comme une voiture générée.
fn import_kind(car: &Import, material: Handle<CarSkin>, assets: Option<&AssetServer>) -> Kind {
    let mesh = |piece: Piece| {
        let label = GltfAssetLabel::Primitive {
            mesh: piece.index(),
            primitive: 0,
        };
        assets.map_or_else(Handle::default, |a| {
            a.load(label.from_asset(format!("{}/{}.glb", imported::DIR, car.id)))
        })
    };
    let glass = Part::Slot(Slot::Glass);
    let mut body = [0, 1, 2].map(|lvl| {
        vec![
            (Part::Import, mesh(Piece::Body(lvl))),
            (glass, mesh(Piece::Glass(lvl))),
        ]
    });
    body[2].push((Part::Slot(Slot::Plate), mesh(Piece::Plates)));
    Kind {
        frame: Frame {
            size: car.size,
            metallic: true,
            wheel_radius: car.wheel_radius,
            nose_height: car.hood,
        },
        import: Some(material),
        body,
        wheel: vec![(0, mesh(Piece::Wheel))],
        wheel_scales: car.wheel_scales(),
        doors: [1.0, -1.0]
            .into_iter()
            .enumerate()
            .map(|(i, side)| DoorMeshes {
                side,
                hinge: car.hinges[i].to_array(),
                parts: vec![
                    (Part::Import, mesh(Piece::Door(i))),
                    (glass, mesh(Piece::DoorGlass(i))),
                ],
            })
            .collect(),
        mounts: car.mounts(),
        lamps: car.lamps(),
        driver: (car.hip, car.roof),
    }
}

fn add_mesh_part(
    parts: &mut Vec<(Part, Handle<Mesh>)>,
    meshes: &mut Assets<Mesh>,
    part: Part,
    data: MeshData,
) {
    if !data.is_empty() {
        parts.push((part, meshes.add(to_mesh(data))));
    }
}

/// Matériau d'une pièce : standard, ou à reflets et salissures.
enum PartMaterial {
    Plain(Handle<StandardMaterial>),
    Skin(Handle<CarSkin>),
}

impl PartMaterial {
    fn insert(self, e: &mut EntityCommands) {
        match self {
            PartMaterial::Plain(h) => e.insert(MeshMaterial3d(h)),
            PartMaterial::Skin(h) => e.insert(MeshMaterial3d(h)),
        };
    }
}

/// Construit le parc au démarrage.
pub(crate) fn setup_fleet(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut skins: ResMut<Assets<CarSkin>>,
    mut images: ResMut<Assets<Image>>,
    assets: Option<Res<AssetServer>>,
) {
    let mut kinds: Vec<Kind> = SHEETS
        .iter()
        .zip(KINDS)
        .map(|(text, id)| {
            let spec = BodySpec::parse(text).unwrap_or_else(|e| panic!("fiche {id} : {e}"));
            build_kind(spec, &mut meshes)
        })
        .collect();
    let assets = assets.as_deref();
    kinds.extend(
        imported::catalog()
            .expect("catalogue des voitures importées (assets/models/cars/cars.json) illisible")
            .iter()
            .map(|car| {
                let material = skins.add(skin::imported(import_material(car, assets)));
                import_kind(car, material, assets)
            }),
    );
    let slots = Slot::ALL
        .iter()
        .map(|s| materials.add(slot_material(*s)))
        .collect();
    let mut skin_of =
        |base: StandardMaterial, dirt: f32, glass: bool| skins.add(skin::skin(base, dirt, glass));
    let paints = catalog::palette()
        .into_iter()
        .map(|rgb| {
            skin::DIRT_LEVELS
                .map(|dirt| [false, true].map(|m| skin_of(paint_material(rgb, m), dirt, false)))
        })
        .collect();
    let to_u8 = |c: [f32; 3]| c.map(|v| (v * 255.0).round() as u8);
    let police_paint =
        skin::DIRT_LEVELS.map(|dirt| skin_of(paint_material([255, 255, 255], false), dirt, false));
    let taxi_paint = skin::DIRT_LEVELS
        .map(|dirt| skin_of(paint_material(to_u8(TAXI_YELLOW), false), dirt, false));
    let glass = skin::DIRT_LEVELS.map(|dirt| skin_of(slot_material(Slot::Glass), dirt, true));
    let wheel_mats = wheel_materials().map(|m| materials.add(m));
    let plates = plate_materials(&mut images)
        .into_iter()
        .map(|m| materials.add(m))
        .collect();
    let detail = materials.add(StandardMaterial {
        perceptual_roughness: 0.6,
        ..default()
    });
    commands.insert_resource(Fleet {
        kinds,
        slots,
        paints,
        police_paint,
        taxi_paint,
        glass,
        wheel_mats,
        plates,
        detail,
        siren_red: materials.add(slot_material(Slot::SirenRed)),
        siren_blue: materials.add(slot_material(Slot::SirenBlue)),
    });
}

/// Niveau de détail (0 simple, 1 moyen) d'une pièce de coque, pour déplacer sa plage de visibilité.
#[derive(Component, Clone, Copy)]
pub(super) struct ShellLevel(usize);

/// Dans la lunette, le niveau moyen des voitures porte plus loin : sans cela, une voiture à 100 m
/// remplirait l'écran avec son maillage simple. Les plages ne sont réécrites qu'à l'entrée et à la
/// sortie de la visée, et pour les voitures créées pendant la visée.
pub(super) fn scope_ranges(
    camera: Query<&Projection, crate::core::MainCamera>,
    mut shells: Query<(Ref<ShellLevel>, &mut VisibilityRange)>,
    mut was_scoped: Local<bool>,
) {
    let scoped = camera
        .iter()
        .next()
        .is_some_and(|lens| crate::map::camera_zoom(lens) < SCOPE_ZOOM);
    let toggled = scoped != *was_scoped;
    *was_scoped = scoped;
    if !toggled && !scoped {
        return;
    }
    let far = if scoped { SCOPE_FAR } else { LOD_FAR };
    for (level, mut range) in &mut shells {
        if toggled || level.is_added() {
            *range = range_to(level.0, far);
        }
    }
}

/// Visibilité d'un niveau de détail (0 simple, 1 moyen, 2 détaillé) à l'œil nu.
fn range(lvl: usize) -> VisibilityRange {
    range_to(lvl, LOD_FAR)
}

/// Même règle, avec le niveau moyen affiché jusqu'à `far` (m).
fn range_to(lvl: usize, far: f32) -> VisibilityRange {
    match lvl {
        2 => VisibilityRange::abrupt(0.0, LOD_NEAR),
        1 => VisibilityRange::abrupt(LOD_NEAR, far),
        _ => VisibilityRange::abrupt(far, f32::MAX),
    }
}

impl Fleet {
    /// Dimensions du collider (largeur × hauteur × longueur, m) d'une fiche.
    pub fn size(&self, body: usize) -> Vec3 {
        self.kinds[body].frame.size
    }

    /// Emplacements des feux d'une fiche (repère de la fiche : avant +Z).
    pub fn lamps(&self, body: usize) -> &LampPoints {
        &self.kinds[body].lamps
    }

    /// Transform de la scène sous le corps physique : demi-tour (l'avant de la fiche est +Z, celui
    /// du jeu -Z) et descente de la demi-hauteur du collider (le corps est centré dessus).
    pub fn scene_transform(&self, body: usize) -> Transform {
        Transform::from_xyz(0.0, -self.size(body).y / 2.0, 0.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::PI))
    }

    fn paint_handle(&self, body: usize, paint: usize, dirt: usize) -> Handle<CarSkin> {
        if let Some(material) = &self.kinds[body].import {
            return material.clone();
        }
        match body {
            POLICE => self.police_paint[dirt].clone(),
            TAXI => self.taxi_paint[dirt].clone(),
            _ => {
                let metallic = self.kinds[body].frame.metallic;
                self.paints[paint % self.paints.len()][dirt][metallic as usize].clone()
            }
        }
    }

    /// Peinture mouillée (P63) : plus l'humidité `wet` monte, plus le vernis est brillant et lisse.
    pub fn apply_wet(&self, materials: &mut Assets<CarSkin>, wet: f32) {
        let wet = wet.clamp(0.0, 1.0);
        let all = self
            .paints
            .iter()
            .flatten()
            .flatten()
            .chain(self.police_paint.iter())
            .chain(self.taxi_paint.iter())
            .chain(self.kinds.iter().filter_map(|k| k.import.as_ref()));
        for h in all {
            if let Some(mut m) = materials.get_mut(h) {
                m.base.clearcoat_perceptual_roughness = CLEARCOAT_ROUGHNESS * (1.0 - 0.75 * wet);
                // Importée : la rugosité est dans la texture, ceci la multiplie.
                let dry = if skin::is_imported(&m) { 1.0 } else { 0.35 };
                m.base.perceptual_roughness = dry * (1.0 - 0.4 * wet);
            }
        }
    }

    /// Matériau de peinture `paint` (indice de la palette) pour une pièce de peinture existante.
    pub(super) fn repaint_material(
        &self,
        paint: usize,
        metallic: bool,
        dirt: usize,
    ) -> Handle<CarSkin> {
        self.paints[paint % self.paints.len()][dirt.min(2)][metallic as usize].clone()
    }

    /// Matériau d'une pièce de coque : peinture et vitres à reflets (`CarSkin`), le reste standard.
    fn part_material(&self, part: Part, info: &SceneInfo) -> PartMaterial {
        let slot = match part {
            Part::Detail => return PartMaterial::Plain(self.detail.clone()),
            Part::Import => return PartMaterial::Skin(info.paint.clone()),
            Part::Slot(s) => s,
        };
        match slot {
            Slot::Paint => PartMaterial::Skin(info.paint.clone()),
            Slot::Glass => PartMaterial::Skin(self.glass[info.dirt].clone()),
            Slot::SirenRed => PartMaterial::Plain(self.siren_red.clone()),
            Slot::SirenBlue => PartMaterial::Plain(self.siren_blue.clone()),
            Slot::Plate => PartMaterial::Plain(self.plates[info.plate].clone()),
            s => PartMaterial::Plain(self.slots[s as usize].clone()),
        }
    }

    /// Crée la scène de la voiture `car` (le corps physique) : coque aux niveaux simple et moyen
    /// (selon la distance), et le rig de carrosserie. Le niveau détaillé (portes, habitacle, quatre
    /// roues qui tournent et braquent) est ajouté par `update_detail` quand la caméra approche.
    /// À l'appelant de poser la scène en enfant de `car`. `paint` est l'indice dans
    /// `catalog::palette()` (ignoré par la police et le taxi).
    pub fn scene(&self, commands: &mut Commands, car: Entity, body: usize, paint: usize) -> Entity {
        let kind = &self.kinds[body];
        let frame = &kind.frame;
        let base = self.scene_transform(body);
        // Salissure tirée de l'entité : stable tant que la voiture existe. La police reste propre.
        let dirt = match body {
            POLICE => skin::dirt_level(car.to_bits()).min(1),
            _ => skin::dirt_level(car.to_bits()),
        };
        let info = SceneInfo {
            body,
            paintable: !matches!(body, POLICE | TAXI),
            metallic: frame.metallic,
            paint: self.paint_handle(body, paint, dirt),
            dirt,
            plate: car.to_bits() as usize % self.plates.len(),
            tag: self.tag(body, paint, dirt),
            detail: None,
        };
        // Points de contact des roues arrière avec le sol et capot, dans le repère de la voiture.
        let (z_front, z_rear) = (kind.mounts[0].pos.z, kind.mounts[2].pos.z);
        let rear = [kind.mounts[2], kind.mounts[3]]
            .map(|m| base.transform_point(Vec3::new(m.pos.x, 0.0, z_rear)));
        let front = [kind.mounts[0], kind.mounts[1]]
            .map(|m| base.transform_point(Vec3::new(m.pos.x, 0.0, z_front)));
        let hood = base.transform_point(Vec3::new(0.0, frame.nose_height, z_front + 0.3));
        let root = commands
            .spawn((
                Name::new("Carrosserie"),
                CarScene,
                Rig::new(car, base, (front, rear), hood),
                base,
                Visibility::default(),
            ))
            .id();
        commands.entity(root).with_children(|scene| {
            self.spawn_parts(scene, kind, 0, &info);
            self.spawn_parts(scene, kind, 1, &info);
        });
        commands.entity(root).insert(info);
        let (hip, roof) = kind.driver;
        commands.entity(car).insert(DriverSeat {
            hip: base.transform_point(hip),
            roof: roof + base.translation.y,
        });
        root
    }

    /// Matériau d'une pièce, repère de peinture et ombre portée.
    fn dress(&self, e: &mut EntityCommands, part: Part, info: &SceneInfo) {
        self.part_material(part, info).insert(e);
        if part == Part::Import {
            e.insert((MeshTag::new(info.tag), PaintPart));
        } else if part == Part::Slot(Slot::Paint) {
            if info.paintable {
                e.insert(PaintPart);
            }
        } else {
            // Seule la peinture projette l'ombre de la carrosserie : le reste coûterait un lot
            // de dessin de plus dans chaque cascade d'ombres.
            e.insert(NotShadowCaster);
        }
    }

    /// Étiquette d'une voiture importée peinte de la teinte `paint` ; 0 pour une voiture générée.
    pub(super) fn tag(&self, body: usize, paint: usize, dirt: usize) -> u32 {
        let kind = &self.kinds[body];
        if kind.import.is_none() {
            return 0;
        }
        let palette = catalog::palette();
        imported::tag(palette[paint % palette.len()], dirt, kind.frame.metallic)
    }

    /// Les pièces de la coque d'un niveau, chacune avec sa plage de visibilité.
    fn spawn_parts(
        &self,
        scene: &mut ChildSpawnerCommands,
        kind: &Kind,
        lvl: usize,
        info: &SceneInfo,
    ) {
        let vis = range(lvl);
        for (part, mesh) in &kind.body[lvl] {
            let mut e = scene.spawn((
                Mesh3d(mesh.clone()),
                Transform::default(),
                vis.clone(),
                ShellLevel(lvl),
            ));
            // Le niveau simple ne se voit que de loin : il garde sa tôle neuve.
            if lvl > 0 {
                e.insert(Crushable);
            }
            self.dress(&mut e, *part, info);
        }
    }

    /// Niveau détaillé d'une voiture : pièces de la coque et quatre roues (pivots `Wheel`).
    fn spawn_detail(
        &self,
        commands: &mut Commands,
        root: Entity,
        car: Entity,
        info: &SceneInfo,
    ) -> Entity {
        let kind = &self.kinds[info.body];
        let set = commands
            .spawn((
                Name::new("Détail"),
                Transform::default(),
                Visibility::default(),
            ))
            .id();
        commands.entity(root).add_child(set);
        commands.entity(set).with_children(|scene| {
            self.spawn_parts(scene, kind, 2, info);
            for door in &kind.doors {
                let hinge = Vec3::from(door.hinge);
                scene
                    .spawn((
                        Name::new("Porte"),
                        DoorPivot {
                            car,
                            side: door.side,
                        },
                        Transform::from_translation(hinge),
                        Visibility::default(),
                    ))
                    .with_children(|pivot| {
                        for (part, mesh) in &door.parts {
                            let mut e = pivot.spawn((
                                Mesh3d(mesh.clone()),
                                Transform::from_translation(-hinge),
                                range(2),
                                Crushable,
                            ));
                            self.dress(&mut e, *part, info);
                        }
                    });
            }
            for (i, mount) in kind.mounts.iter().enumerate() {
                let rest = imported::wheel_rest(mount);
                let scale = kind.wheel_scales[i];
                let hub = || Wheel::new(car, i < 2, kind.frame.wheel_radius * scale, rest);
                let place = Transform::from_translation(mount.pos)
                    .with_rotation(rest)
                    .with_scale(Vec3::splat(scale));
                // Le frein (disque et étrier) a son propre pivot : l'étrier reste en place.
                let brake = kind.wheel.iter().find(|(mat, _)| *mat == BRAKE);
                if let Some((mat, mesh)) = brake.filter(|_| kind.import.is_none()) {
                    scene
                        .spawn((
                            Name::new("Frein"),
                            hub().still(),
                            place,
                            Visibility::default(),
                        ))
                        .with_child((
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(self.wheel_mats[*mat].clone()),
                            range(2),
                            NotShadowCaster,
                        ));
                }
                scene
                    .spawn((Name::new("Roue"), hub(), place, Visibility::default()))
                    .with_children(|w| {
                        for (mat, mesh) in &kind.wheel {
                            if *mat == BRAKE && kind.import.is_none() {
                                continue; // sur son propre pivot
                            }
                            let mut e =
                                w.spawn((Mesh3d(mesh.clone()), Transform::default(), range(2)));
                            if kind.import.is_some() {
                                self.dress(&mut e, Part::Import, info);
                                continue;
                            }
                            e.insert(MeshMaterial3d(self.wheel_mats[*mat].clone()));
                            // Le pneu projette son ombre ; la jante non.
                            if *mat != 0 {
                                e.insert(NotShadowCaster);
                            }
                        }
                    });
            }
        });
        set
    }

    /// Crée la scène et l'accroche à `car`.
    pub fn attach(&self, commands: &mut Commands, car: Entity, body: usize, paint: usize) {
        let scene = self.scene(commands, car, body, paint);
        commands.entity(car).add_child(scene);
    }
}

/// Rang du frein dans `wheel_materials` (pneu, jante, frein).
const BRAKE: usize = 2;

/// Faut-il le niveau détaillé ? Il apparaît à `LOD_NEAR + DETAIL_ON` m et disparaît à
/// `LOD_NEAR + DETAIL_OFF` m (l'écart évite de le créer et le détruire à chaque image).
pub fn detail_wanted(distance: f32, has: bool) -> bool {
    distance < LOD_NEAR + if has { DETAIL_OFF } else { DETAIL_ON }
}
const DETAIL_ON: f32 = 4.0;
const DETAIL_OFF: f32 = 10.0;

/// Crée ou retire le niveau détaillé des voitures selon leur distance à la caméra.
pub(super) fn update_detail(
    mut commands: Commands,
    fleet: Res<Fleet>,
    cam: Single<&GlobalTransform, crate::core::MainCamera>,
    mut scenes: Query<(Entity, &GlobalTransform, &mut SceneInfo, &Rig)>,
) {
    let eye = cam.translation();
    for (root, tf, mut info, rig) in &mut scenes {
        if tf.translation() == Vec3::ZERO {
            continue; // pas encore propagée : la position n'est pas celle de la voiture
        }
        let has = info.detail.is_some();
        let wanted = detail_wanted(tf.translation().distance(eye), has);
        if wanted == has {
            continue;
        }
        if wanted {
            let set = fleet.spawn_detail(&mut commands, root, rig.car(), &info);
            info.detail = Some(set);
        } else if let Some(set) = info.detail.take() {
            commands.entity(set).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les fiches embarquées sont celles du disque, dans l'ordre de `KINDS`.
    #[test]
    fn the_scope_pushes_the_simple_level_back_and_releasing_it_restores_the_ranges() {
        let mut app = App::new();
        app.add_systems(Update, scope_ranges);
        let lens = |fov: f32| {
            Projection::Perspective(PerspectiveProjection {
                fov: fov.to_radians(),
                ..default()
            })
        };
        let cam = app
            .world_mut()
            .spawn((Camera3d::default(), lens(58.0)))
            .id();
        let shell = |app: &mut App, lvl| app.world_mut().spawn((ShellLevel(lvl), range(lvl))).id();
        let (simple, medium) = (shell(&mut app, 0), shell(&mut app, 1));
        let read = |app: &App, e| app.world().get::<VisibilityRange>(e).cloned();
        app.update();
        assert!(read(&app, simple) == Some(range(0)));

        app.world_mut().entity_mut(cam).insert(lens(11.0));
        app.update();
        assert!(read(&app, simple) == Some(range_to(0, SCOPE_FAR)));
        assert!(read(&app, medium) == Some(range_to(1, SCOPE_FAR)));
        // Une voiture créée pendant la visée suit la même règle.
        let late = shell(&mut app, 0);
        app.update();
        assert!(read(&app, late) == Some(range_to(0, SCOPE_FAR)));

        app.world_mut().entity_mut(cam).insert(lens(58.0));
        app.update();
        assert!(read(&app, simple) == Some(range(0)) && read(&app, medium) == Some(range(1)));
    }

    #[test]
    fn embedded_sheets_match_the_files() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/vehicles");
        for (text, id) in SHEETS.iter().zip(KINDS) {
            let disk = std::fs::read_to_string(root.join(format!("{id}.json"))).unwrap();
            assert_eq!(*text, disk, "{id}");
            BodySpec::parse(text).unwrap();
        }
    }

    /// Chaque type du catalogue a une fiche, et les indices nommés visent la bonne.
    #[test]
    fn body_indices_name_the_right_sheets() {
        for (i, id) in [
            (CITY, "citadine"),
            (SEDAN, "berline"),
            (SPORTS, "sportive"),
            (SUV, "suv"),
            (LUXURY_SUV, "suv_luxe"),
            (RACE, "course"),
            (TAXI, "taxi"),
            (POLICE, "police"),
            (VAN, "camionnette"),
            (TRUCK, "camion"),
        ] {
            assert_eq!(KINDS[i], id);
        }
        for spec in &catalog::SPECS {
            assert!(spec.body() < KINDS.len() + imported::catalog().unwrap().len());
        }
    }

    /// Le collider mesure la fiche ; la scène est tournée vers -Z, ses roues au bas du collider.
    #[test]
    fn scene_sits_on_the_collider_bottom_and_faces_forward() {
        let spec = BodySpec::parse(SHEETS[SEDAN]).unwrap();
        let size = Vec3::new(spec.width, spec.top(), spec.length);
        let tf = Transform::from_xyz(0.0, -size.y / 2.0, 0.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::PI));
        let nose = tf.transform_point(Vec3::new(0.0, 0.0, spec.z_front()));
        assert!(nose.z < 0.0 && (nose.z + size.z / 2.0).abs() < 1e-4);
        assert!((nose.y + size.y / 2.0).abs() < 1e-4);
    }

    /// Le niveau détaillé apparaît à 24 m et ne disparaît qu'à 30 m.
    #[test]
    fn detail_level_has_hysteresis() {
        assert!(detail_wanted(10.0, false) && detail_wanted(10.0, true));
        assert!(!detail_wanted(26.0, false) && detail_wanted(26.0, true));
        assert!(!detail_wanted(31.0, true) && !detail_wanted(31.0, false));
    }
}
