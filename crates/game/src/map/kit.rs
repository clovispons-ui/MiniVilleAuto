//! Kit de façade modélisé dans Blender (`tools/blender_kit.py`, `assets/models/kit/facade.glb`),
//! posé en instances autour de la caméra.
//!
//! Huit pièces suffisent pour toute la ville : quatre encadrements de fenêtre, deux garde-corps,
//! une console et des modillons. Chacune n'existe qu'une fois en mémoire ; la carte graphique la
//! redessine à chaque endroit noté par `dressing.rs`. La teinte de l'immeuble voyage dans le
//! `MeshTag` de l'instance, comme la peinture des voitures. L'occlusion des creux a été cuite par
//! Cycles dans l'alpha des couleurs de sommet.
//!
//! Seules les cases proches sont garnies (`reach`). Plus loin, `facade.wesl` dessine les mêmes
//! éléments à plat, avec la même règle de case (`dressing::shown`), donc jamais les deux.

use std::collections::HashMap;

use bevy::gltf::GltfAssetLabel;
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use super::dressing::{CELL, Cell, Piece, Spot, Spots, cell_of, shown};
use super::light::BakedParams;
use super::quality::Quality;
use super::{FacadeMaterial, horizon};
use crate::core::MainCamera;

const FILE: &str = "models/kit/facade.glb";
/// Écart entre l'aller et le retour d'un changement de niveau de détail (m).
const DETAIL_MARGIN: f32 = 2.0;

/// Matériau des pièces : pierre teintée, fonte et dorure dans un seul matériau.
pub type KitMaterial = ExtendedMaterial<StandardMaterial, KitExt>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct KitExt {
    /// Grain de la pierre, celui des murs.
    #[texture(101)]
    #[sampler(102)]
    pub stone: Option<Handle<Image>>,
    /// Lumière précalculée de la ville (`light.rs`).
    #[uniform(110)]
    pub baked: BakedParams,
    #[texture(111, dimension = "3d")]
    #[sampler(112)]
    pub sky_volume: Option<Handle<Image>>,
}

impl MaterialExtension for KitExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/kit.wesl".into()
    }
}

/// Rayon garni autour de la caméra (m), lu aussi par les garde-corps à plat (`horizon.rs`).
#[derive(Resource, Default)]
pub struct KitReach(pub f32);

#[derive(Resource)]
struct Kit {
    spots: Spots,
    live: HashMap<Cell, Vec<Entity>>,
    meshes: Vec<Handle<Mesh>>,
    material: Handle<KitMaterial>,
    wall: Handle<FacadeMaterial>,
}

/// Une pièce posée.
#[derive(Component)]
struct Placed {
    piece: Piece,
    far: bool,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<KitReach>()
        .add_plugins(MaterialPlugin::<KitMaterial>::default())
        .add_systems(
            PostUpdate,
            (follow_quality, stream, refine)
                .chain()
                .after(super::CameraPlaced)
                .before(horizon::update_lod_cells)
                .before(TransformSystems::Propagate)
                .run_if(resource_exists::<Kit>),
        );
}

/// `--no-kit` : façades dessinées à plat partout, pour comparer.
fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::args().any(|a| a == "--no-kit"))
}

/// Rayon garni (m) et distance des pièces complètes (m) ; au-delà, leur version allégée.
fn reach(q: Quality) -> (f32, f32) {
    match q {
        Quality::Low | Quality::Medium => (0.0, 0.0),
        Quality::High => (60.0, 13.0),
        Quality::Ultra => (85.0, 20.0),
        Quality::Cinema => (125.0, 34.0),
    }
}

/// Charge le kit et garde la liste des poses. Ne fait rien sans immeuble haussmannien.
pub fn install(
    commands: &mut Commands,
    assets: &AssetServer,
    materials: &mut Assets<KitMaterial>,
    spots: Spots,
    stone: Option<Handle<Image>>,
    wall: Handle<FacadeMaterial>,
) {
    if spots.0.is_empty() || !enabled() {
        return;
    }
    info!("kit de façade : {} pièces notées", spots.len());
    let meshes = (0..2 * Piece::ALL.len())
        .map(|mesh| assets.load(GltfAssetLabel::Primitive { mesh, primitive: 0 }.from_asset(FILE)))
        .collect();
    let material = materials.add(KitMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.9,
            ..default()
        },
        extension: KitExt { stone, ..default() },
    });
    commands.insert_resource(Kit {
        spots,
        live: HashMap::new(),
        meshes,
        material,
        wall,
    });
}

/// Donne au shader des murs le rayon où il ne dessine plus les garde-corps.
fn follow_quality(
    quality: Res<Quality>,
    kit: Res<Kit>,
    mut now: ResMut<KitReach>,
    mut walls: ResMut<Assets<FacadeMaterial>>,
) {
    let (wide, _) = reach(*quality);
    if now.0 == wide {
        return;
    }
    if let Some(mut m) = walls.get_mut(&kit.wall) {
        m.extension.params.sun.w = wide;
        now.0 = wide;
    }
}

/// Pose les cases qui arrivent dans le rayon, retire celles qui en sortent.
fn stream(
    mut commands: Commands,
    mut kit: ResMut<Kit>,
    reach: Res<KitReach>,
    quality: Res<Quality>,
    camera: Query<&Transform, MainCamera>,
) {
    let Ok(cam) = camera.single() else { return };
    let eye = cam.translation.to_array();
    let Kit {
        spots,
        live,
        meshes,
        material,
        ..
    } = &mut *kit;
    // Les ombres des fers dépendent de la qualité : on repose tout quand elle change.
    let refit = quality.is_changed();
    live.retain(|&cell, pieces| {
        let keep = !refit && shown(cell, eye, reach.0);
        if !keep {
            for &e in pieces.iter() {
                commands.entity(e).despawn();
            }
        }
        keep
    });
    let span = (reach.0 / CELL).ceil() as i32;
    let (cx, cz) = cell_of([eye[0], eye[2]]);
    // En Haute, les fers ne portent pas d'ombre : elle ne ferait qu'un pixel de la carte d'ombres.
    let fine_shadows = *quality > Quality::High;
    for x in cx - span..=cx + span {
        for z in cz - span..=cz + span {
            let cell = (x, z);
            if live.contains_key(&cell) || !shown(cell, eye, reach.0) {
                continue;
            }
            let Some(spots) = spots.0.get(&cell) else {
                continue;
            };
            let pieces = spots
                .iter()
                .map(|s| {
                    let iron = matches!(s.piece, Piece::Rail | Piece::LongRail);
                    let mut e = commands.spawn((
                        Name::new("Façade kit"),
                        Placed {
                            piece: s.piece,
                            far: true,
                        },
                        Mesh3d(meshes[s.piece.mesh(true)].clone()),
                        MeshMaterial3d(material.clone()),
                        MeshTag::new(s.tag),
                        pose(s),
                    ));
                    if iron && !fine_shadows {
                        e.insert(NotShadowCaster);
                    }
                    e.id()
                })
                .collect();
            live.insert(cell, pieces);
        }
    }
}

fn pose(s: &Spot) -> Transform {
    Transform {
        translation: Vec3::from(s.pos),
        rotation: Quat::from_rotation_y((-s.along[1]).atan2(s.along[0])),
        scale: Vec3::from(s.scale),
    }
}

/// Pièce complète de près, allégée plus loin.
fn refine(
    kit: Res<Kit>,
    quality: Res<Quality>,
    camera: Query<(&Transform, &Projection), MainCamera>,
    mut pieces: Query<(&mut Placed, &mut Mesh3d, &Transform), Without<Camera3d>>,
) {
    let Ok((cam, projection)) = camera.single() else {
        return;
    };
    let near = reach(*quality).1 / horizon::camera_zoom(projection);
    for (mut p, mut mesh, at) in &mut pieces {
        let d = at.translation.distance(cam.translation);
        let limit = if p.far { near } else { near + DETAIL_MARGIN };
        let far = d > limit;
        if far != p.far {
            p.far = far;
            mesh.0 = kit.meshes[p.piece.mesh(far)].clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_faces_the_street() {
        // Mur le long de -z : sa face sortante (« n = [-dz, dx] ») regarde +x.
        let t = pose(&Spot {
            piece: Piece::Rail,
            pos: [1.0, 2.0, 3.0],
            along: [0.0, -1.0],
            scale: [1.0; 3],
            tag: 0,
        });
        assert!((t.rotation * Vec3::X - Vec3::NEG_Z).length() < 1e-5);
        assert!((t.rotation * Vec3::Z - Vec3::X).length() < 1e-5);
    }

    #[test]
    fn only_hdr_levels_get_the_kit() {
        assert_eq!(reach(Quality::Low).0, 0.0);
        assert_eq!(reach(Quality::Medium).0, 0.0);
        let r = [Quality::High, Quality::Ultra, Quality::Cinema].map(reach);
        assert!(r.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1));
        assert!(r.iter().all(|&(wide, near)| near < wide));
    }
}
