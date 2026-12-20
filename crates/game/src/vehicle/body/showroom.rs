//! Mode `--showroom` (P58) : les dix types de voitures côte à côte sur des plateaux qui tournent,
//! pour les juger à l'œil. Pas de monde, pas de physique : une application Bevy à part.
//!
//! Touches : ← → choisit une voiture ou une arme, W passe du parc auto au râtelier, Échap revient
//! à la vue d'ensemble. 1 2 3 changent le niveau de détail. `--shot=<dossier>` capture les voitures.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use super::details::build_car;
use super::loft::{BodyMesh, Slot};
use super::spec::{BodySpec, KINDS};
use crate::combat::model::{WeaponKind, render::spawn_weapon_model};
use crate::map::to_mesh;

/// Distance entre deux plateaux (m), et rayon d'un plateau.
const SPACING_X: f32 = 9.5;
const SPACING_Z: f32 = 11.0;
const PLATE_RADIUS: f32 = 4.4;
const PLATE_SPEED: f32 = 0.35;
/// Angle d'ouverture des portes (rad).
const DOOR_OPEN: f32 = 1.1;
/// Voiture choisie : la caméra se place à cette distance, en trois-quarts avant.
const FOCUS_OFFSET: Vec3 = Vec3::new(5.6, 2.3, 8.2);
const OVERVIEW: Vec3 = Vec3::new(0.0, 15.0, 27.0);
const WEAPON_RACK_CENTER: Vec3 = Vec3::new(0.0, 0.0, 43.0);
const WEAPON_OVERVIEW: Vec3 = Vec3::new(0.0, 8.0, 62.0);
/// Teinte de peinture par type, dans l'ordre de `KINDS`.
const PAINT: [[f32; 3]; 10] = [
    [0.70, 0.07, 0.08],
    [0.06, 0.14, 0.32],
    [0.55, 0.57, 0.60],
    [0.08, 0.26, 0.16],
    [0.02, 0.02, 0.025],
    [0.85, 0.30, 0.04],
    [0.85, 0.60, 0.02],
    [0.82, 0.84, 0.85],
    [0.80, 0.81, 0.78],
    [0.80, 0.82, 0.86],
];

#[derive(Resource)]
struct Showroom {
    specs: Vec<(String, BodySpec)>,
    lod: usize,
    /// Triangles de chaque voiture au niveau de détail courant (légende).
    tris: Vec<usize>,
    focus: Option<usize>,
    weapons_view: bool,
    weapon_focus: Option<usize>,
    doors_open: bool,
    /// Vrai : la caméra saute à sa place au lieu de glisser (captures).
    snap: bool,
    /// Angle imposé aux plateaux (captures) ; sinon ils tournent.
    fixed_angle: Option<f32>,
}

#[derive(Component)]
struct Plate(usize);

/// Les pièces à (re)construire quand le niveau de détail change.
#[derive(Component)]
struct CarBody;

#[derive(Component)]
struct Caption;

/// Série de captures : (voiture, angle du plateau, nom de fichier).
#[derive(Resource)]
struct Shots {
    dir: PathBuf,
    queue: Vec<(Option<usize>, f32, String)>,
    wait: u32,
}

pub fn run(args: &[String], asset_root: String) {
    let root = PathBuf::from(&asset_root);
    let mut specs = Vec::new();
    for id in KINDS {
        match BodySpec::load(&root, id) {
            Ok(s) => specs.push((id.to_string(), s)),
            Err(e) => eprintln!("Fiche refusée : {e}"),
        }
    }
    if specs.is_empty() {
        eprintln!("Aucune fiche valide dans {asset_root}/vehicles : showroom impossible.");
        return;
    }
    let lod = args
        .iter()
        .find_map(|a| a.strip_prefix("--lod="))
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(2)
        .min(2);
    let shots = args
        .iter()
        .find_map(|a| a.strip_prefix("--shot="))
        .map(|dir| {
            let mut queue = Vec::new();
            for (i, (id, _)) in specs.iter().enumerate() {
                // trois-quarts avant, profil, trois-quarts arrière
                for (tag, a) in [("avant", 0.0), ("profil", 1.35), ("arriere", 2.5)] {
                    queue.push((Some(i), a, format!("{id}_{tag}")));
                }
            }
            queue.push((None, 0.0, "overview".to_string()));
            Shots {
                dir: PathBuf::from(dir),
                queue,
                wait: 30,
            }
        });
    let mut app = App::new();
    let snap = shots.is_some();
    let present_mode = if snap {
        bevy::window::PresentMode::AutoNoVsync
    } else {
        bevy::window::PresentMode::AutoVsync
    };
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: asset_root,
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    present_mode,
                    ..default()
                }),
                ..default()
            }),
    )
    .insert_resource(Showroom {
        specs,
        lod,
        tris: Vec::new(),
        focus: None,
        weapons_view: false,
        weapon_focus: None,
        doors_open: args.iter().any(|a| a == "--open"),
        snap: shots.is_some(),
        fixed_angle: shots.as_ref().map(|_| 0.0),
    })
    .insert_resource(ClearColor(Color::srgb(0.62, 0.74, 0.88)))
    .insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.75, 0.82, 1.0),
        brightness: 550.0,
        ..default()
    })
    .add_systems(Startup, setup)
    .add_systems(
        Update,
        (input, rebuild, doors, spin, camera, caption).chain(),
    );
    if let Some(s) = shots {
        app.insert_resource(s).add_systems(Update, take_shots);
    }
    app.run();
}

fn plate_pos(i: usize) -> Vec3 {
    let (col, row) = ((i % 5) as f32, (i / 5) as f32);
    Vec3::new((col - 2.0) * SPACING_X, 0.0, (row - 0.5) * SPACING_Z)
}

fn weapon_pos(i: usize) -> Vec3 {
    Vec3::new((i as f32 - 3.5) * 1.6, 1.28, WEAPON_RACK_CENTER.z)
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    room: Res<Showroom>,
) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(OVERVIEW).looking_at(Vec3::new(0.0, 0.0, 0.0), Vec3::Y),
        Projection::Perspective(PerspectiveProjection {
            fov: 42f32.to_radians(),
            ..default()
        }),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 11_000.0,
            color: Color::srgb(1.0, 0.96, 0.9),
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-14.0, 22.0, 16.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 2_500.0,
            color: Color::srgb(0.8, 0.88, 1.0),
            ..default()
        },
        Transform::from_xyz(16.0, 8.0, -14.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // sol
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(160.0, 160.0))),
        MeshMaterial3d(mats.add(StandardMaterial {
            base_color: Color::srgb(0.32, 0.33, 0.35),
            perceptual_roughness: 0.92,
            ..default()
        })),
    ));
    let plate_mesh = meshes.add(Cylinder::new(PLATE_RADIUS, 0.12));
    let plate_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.78, 0.78, 0.76),
        perceptual_roughness: 0.55,
        ..default()
    });
    for i in 0..room.specs.len() {
        let mut pos = plate_pos(i);
        pos.y = 0.06;
        commands.spawn((
            Plate(i),
            Mesh3d(plate_mesh.clone()),
            MeshMaterial3d(plate_mat.clone()),
            Transform::from_translation(pos),
        ));
    }
    let rack_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.18, 0.19, 0.2),
        metallic: 0.35,
        perceptual_roughness: 0.48,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(14.2, 0.16, 1.2))),
        MeshMaterial3d(rack_mat.clone()),
        Transform::from_translation(WEAPON_RACK_CENTER + Vec3::new(0.0, 0.56, 0.0)),
    ));
    let stand_mesh = meshes.add(Cuboid::new(0.14, 0.65, 0.34));
    for (i, kind) in WeaponKind::ALL.into_iter().enumerate() {
        let pos = weapon_pos(i);
        commands.spawn((
            Mesh3d(stand_mesh.clone()),
            MeshMaterial3d(rack_mat.clone()),
            Transform::from_translation(pos - Vec3::new(0.0, 0.32, 0.0)),
        ));
        spawn_weapon_model(
            &mut commands,
            &mut meshes,
            &mut mats,
            kind,
            Transform::from_translation(pos)
                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
            Visibility::Visible,
        );
    }
    commands.spawn((
        Caption,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(20.0),
            ..default()
        },
        TextColor(Color::WHITE),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(14.0),
            top: Val::Px(10.0),
            ..default()
        },
    ));
}

fn input(keys: Res<ButtonInput<KeyCode>>, mut room: ResMut<Showroom>) {
    if keys.just_pressed(KeyCode::KeyW) {
        room.weapons_view = !room.weapons_view;
        room.focus = None;
        room.weapon_focus = None;
    }
    if room.weapons_view {
        let count = WeaponKind::ALL.len();
        if keys.just_pressed(KeyCode::ArrowRight) {
            room.weapon_focus = Some(room.weapon_focus.map_or(0, |i| (i + 1) % count));
        }
        if keys.just_pressed(KeyCode::ArrowLeft) {
            room.weapon_focus = Some(
                room.weapon_focus
                    .map_or(count - 1, |i| (i + count - 1) % count),
            );
        }
        if keys.just_pressed(KeyCode::Escape) {
            room.weapon_focus = None;
        }
        return;
    }
    let n = room.specs.len();
    if keys.just_pressed(KeyCode::ArrowRight) {
        room.focus = Some(room.focus.map_or(0, |f| (f + 1) % n));
    }
    if keys.just_pressed(KeyCode::ArrowLeft) {
        room.focus = Some(room.focus.map_or(n - 1, |f| (f + n - 1) % n));
    }
    if keys.just_pressed(KeyCode::Escape) {
        room.focus = None;
    }
    if keys.just_pressed(KeyCode::KeyO) {
        room.doors_open = !room.doors_open;
    }
    for (k, lod) in [
        (KeyCode::Digit1, 0),
        (KeyCode::Digit2, 1),
        (KeyCode::Digit3, 2),
    ] {
        if keys.just_pressed(k) && room.lod != lod {
            room.lod = lod;
        }
    }
}

/// Matériau de chaque emplacement (P60 en fera de vrais matériaux ; ici, de quoi juger les formes).
fn slot_materials(
    mats: &mut Assets<StandardMaterial>,
    paint: Color,
) -> Vec<Handle<StandardMaterial>> {
    let lit = |c: Color, e: LinearRgba, rough: f32| StandardMaterial {
        base_color: c,
        emissive: e,
        perceptual_roughness: rough,
        ..default()
    };
    Slot::ALL
        .iter()
        .map(|slot| {
            mats.add(match slot {
                Slot::Paint => StandardMaterial {
                    base_color: paint,
                    metallic: 0.45,
                    perceptual_roughness: 0.32,
                    clearcoat: 1.0,
                    clearcoat_perceptual_roughness: 0.08,
                    ..default()
                },
                Slot::Glass => StandardMaterial {
                    base_color: Color::srgba(0.05, 0.07, 0.1, 0.42),
                    perceptual_roughness: 0.05,
                    reflectance: 0.9,
                    alpha_mode: AlphaMode::Blend,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                },
                Slot::Trim => lit(Color::srgb(0.035, 0.035, 0.04), LinearRgba::BLACK, 0.8),
                Slot::Lens => lit(Color::srgb(0.1, 0.02, 0.02), LinearRgba::BLACK, 0.12),
                Slot::Head => lit(
                    Color::srgb(0.95, 0.93, 0.85),
                    LinearRgba::new(0.9, 0.85, 0.7, 1.0),
                    0.1,
                ),
                Slot::Drl => lit(Color::WHITE, LinearRgba::new(0.8, 0.8, 0.8, 1.0), 0.2),
                Slot::Tail => lit(
                    Color::srgb(0.7, 0.03, 0.03),
                    LinearRgba::new(0.7, 0.02, 0.02, 1.0),
                    0.2,
                ),
                Slot::Brake => lit(
                    Color::srgb(0.8, 0.05, 0.05),
                    LinearRgba::new(0.9, 0.03, 0.03, 1.0),
                    0.2,
                ),
                Slot::Reverse => lit(
                    Color::srgb(0.9, 0.9, 0.9),
                    LinearRgba::new(0.4, 0.4, 0.4, 1.0),
                    0.2,
                ),
                Slot::Indicator => lit(
                    Color::srgb(0.9, 0.5, 0.05),
                    LinearRgba::new(0.6, 0.3, 0.02, 1.0),
                    0.2,
                ),
                Slot::Chrome => StandardMaterial {
                    base_color: Color::srgb(0.8, 0.82, 0.85),
                    metallic: 0.9,
                    perceptual_roughness: 0.2,
                    ..default()
                },
                Slot::Matte => lit(Color::srgb(0.02, 0.02, 0.022), LinearRgba::BLACK, 0.7),
                Slot::Plate => lit(Color::srgb(0.9, 0.88, 0.8), LinearRgba::BLACK, 0.5),
                Slot::Decal => lit(Color::srgb(0.92, 0.92, 0.95), LinearRgba::BLACK, 0.6),
                Slot::Interior => lit(Color::WHITE, LinearRgba::BLACK, 0.85),
                Slot::SirenRed => lit(
                    Color::srgb(0.8, 0.05, 0.05),
                    LinearRgba::new(1.2, 0.05, 0.05, 1.0),
                    0.2,
                ),
                Slot::SirenBlue => lit(
                    Color::srgb(0.05, 0.1, 0.9),
                    LinearRgba::new(0.05, 0.15, 1.3, 1.0),
                    0.2,
                ),
                Slot::TaxiSign => lit(
                    Color::srgb(0.95, 0.85, 0.5),
                    LinearRgba::new(1.0, 0.85, 0.4, 1.0),
                    0.3,
                ),
            })
        })
        .collect()
}

/// Une porte : un pivot sur la charnière, qui tourne autour de Y.
#[derive(Component)]
struct DoorPivot {
    side: f32,
}

/// Reconstruit les voitures quand le niveau de détail change (et au premier tour).
fn rebuild(
    mut commands: Commands,
    mut room: ResMut<Showroom>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    plates: Query<(Entity, &Plate)>,
    old: Query<Entity, With<CarBody>>,
    mut built_lod: Local<Option<usize>>,
) {
    if *built_lod == Some(room.lod) {
        return;
    }
    *built_lod = Some(room.lod);
    for e in &old {
        commands.entity(e).despawn();
    }
    let tyre = mats.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.03, 0.03),
        perceptual_roughness: 0.9,
        ..default()
    });
    let rim = mats.add(StandardMaterial {
        base_color: Color::srgb(0.7, 0.72, 0.75),
        metallic: 0.9,
        perceptual_roughness: 0.3,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let brake = mats.add(StandardMaterial {
        base_color: Color::srgb(0.25, 0.25, 0.27),
        metallic: 0.8,
        perceptual_roughness: 0.5,
        ..default()
    });
    room.tris = vec![0; room.specs.len()];
    for (plate, Plate(i)) in &plates {
        let spec = room.specs[*i].1.clone();
        let car = build_car(&spec, room.lod);
        room.tris[*i] = car.body.triangle_count()
            + car
                .doors
                .iter()
                .map(|d| d.mesh.triangle_count())
                .sum::<usize>();
        let p = PAINT[*i % PAINT.len()];
        let slot_mats = slot_materials(&mut mats, Color::srgb(p[0], p[1], p[2]));
        let mut kids = Vec::new();
        let mut spawn_body =
            |commands: &mut Commands, body: BodyMesh, offset: Vec3| -> Vec<Entity> {
                let mut out = Vec::new();
                for (slot, data) in body.into_parts() {
                    if data.is_empty() {
                        continue;
                    }
                    out.push(
                        commands
                            .spawn((
                                CarBody,
                                Mesh3d(meshes.add(to_mesh(data))),
                                MeshMaterial3d(slot_mats[slot as usize].clone()),
                                Transform::from_translation(offset),
                            ))
                            .id(),
                    );
                }
                out
            };
        kids.extend(spawn_body(&mut commands, car.body, Vec3::ZERO));
        for door in car.doors {
            let hinge = Vec3::from(door.hinge);
            let pivot = commands
                .spawn((
                    CarBody,
                    DoorPivot { side: door.side },
                    Transform::from_translation(hinge),
                    Visibility::default(),
                ))
                .id();
            let parts = spawn_body(&mut commands, door.mesh, -hinge);
            commands.entity(pivot).add_children(&parts);
            kids.push(pivot);
        }
        let (m_tyre, m_rim, m_brake) = (
            meshes.add(to_mesh(car.wheel.tyre)),
            meshes.add(to_mesh(car.wheel.rim)),
            meshes.add(to_mesh(car.wheel.brake)),
        );
        for mount in car.mounts {
            let rot = if mount.flip {
                Quat::from_rotation_y(std::f32::consts::PI)
            } else {
                Quat::IDENTITY
            };
            let root = commands
                .spawn((
                    CarBody,
                    Transform::from_translation(mount.pos).with_rotation(rot),
                    Visibility::default(),
                ))
                .id();
            let parts: Vec<Entity> = [(&m_tyre, &tyre), (&m_rim, &rim), (&m_brake, &brake)]
                .into_iter()
                .map(|(m, mat)| {
                    commands
                        .spawn((
                            CarBody,
                            Mesh3d(m.clone()),
                            MeshMaterial3d(mat.clone()),
                            Transform::default(),
                        ))
                        .id()
                })
                .collect();
            commands.entity(root).add_children(&parts);
            kids.push(root);
        }
        commands.entity(plate).add_children(&kids);
        // la voiture est posée sur le dessus du plateau (0,12 m au-dessus de son centre)
        for k in &kids {
            commands
                .entity(*k)
                .entry::<Transform>()
                .and_modify(|mut t| t.translation.y += 0.06);
        }
    }
}

/// Les portes glissent vers leur angle (ouvert ou fermé).
fn doors(time: Res<Time>, room: Res<Showroom>, mut pivots: Query<(&DoorPivot, &mut Transform)>) {
    let target = if room.doors_open { DOOR_OPEN } else { 0.0 };
    for (d, mut t) in &mut pivots {
        let current = t.rotation.to_euler(EulerRot::YXZ).0;
        let want = -d.side * target;
        let k = if room.snap {
            1.0
        } else {
            1.0 - (-6.0 * time.delta_secs()).exp()
        };
        t.rotation = Quat::from_rotation_y(current + (want - current) * k);
    }
}

fn spin(time: Res<Time>, room: Res<Showroom>, mut plates: Query<&mut Transform, With<Plate>>) {
    for mut t in &mut plates {
        let angle = match room.fixed_angle {
            Some(a) => a,
            None => t.rotation.to_euler(EulerRot::YXZ).0 + PLATE_SPEED * time.delta_secs(),
        };
        t.rotation = Quat::from_rotation_y(angle);
    }
}

fn camera(time: Res<Time>, room: Res<Showroom>, mut cam: Single<&mut Transform, With<Camera3d>>) {
    let (eye, look) = if room.weapons_view {
        match room.weapon_focus {
            Some(i) => {
                let c = weapon_pos(i);
                (c + Vec3::new(3.2, 1.5, 5.2), c)
            }
            None => (
                WEAPON_OVERVIEW,
                WEAPON_RACK_CENTER + Vec3::new(0.0, 1.1, 0.0),
            ),
        }
    } else {
        match room.focus {
            Some(i) => {
                let c = plate_pos(i);
                (c + FOCUS_OFFSET, c + Vec3::new(0.0, 0.7, 0.0))
            }
            None => (OVERVIEW, Vec3::new(0.0, 0.0, 1.0)),
        }
    };
    let k = if room.snap {
        1.0
    } else {
        1.0 - (-4.0 * time.delta_secs()).exp()
    };
    let pos = cam.translation.lerp(eye, k);
    let target = look;
    cam.translation = pos;
    let desired = Transform::from_translation(pos).looking_at(target, Vec3::Y);
    cam.rotation = cam.rotation.slerp(desired.rotation, k);
}

fn caption(room: Res<Showroom>, mut text: Single<&mut Text, With<Caption>>) {
    if room.weapons_view {
        let head = room.weapon_focus.map_or_else(
            || "râtelier d'armes — vue d'ensemble".to_string(),
            |i| {
                format!(
                    "{} / {} · {}",
                    i + 1,
                    WeaponKind::ALL.len(),
                    WeaponKind::ALL[i].display_name()
                )
            },
        );
        **text = Text::new(format!(
            "{head}  |  gauche/droite : arme, Échap : râtelier, W : voitures"
        ));
        return;
    }
    let head = match room.focus {
        Some(i) => format!(
            "{} ({} triangles)",
            room.specs[i].0,
            room.tris.get(i).copied().unwrap_or(0)
        ),
        None => "vue d'ensemble".to_string(),
    };
    **text = Text::new(format!(
        "{head}  |  detail {}  |  gauche/droite : voiture, Echap : ensemble, 1 2 3 : détail, O : portes, W : armes",
        room.lod + 1
    ));
}

/// Prend les captures de la série, une à la fois, puis quitte.
fn take_shots(
    mut commands: Commands,
    mut shots: ResMut<Shots>,
    mut room: ResMut<Showroom>,
    mut exit: MessageWriter<AppExit>,
    mut stage: Local<u8>,
) {
    if shots.wait > 0 {
        shots.wait -= 1;
        return;
    }
    let Some((focus, angle, name)) = shots.queue.first().cloned() else {
        exit.write(AppExit::Success);
        return;
    };
    match *stage {
        0 => {
            room.focus = focus;
            room.fixed_angle = Some(angle);
            shots.wait = 8;
            *stage = 1;
        }
        _ => {
            let _ = std::fs::create_dir_all(&shots.dir);
            let file = shots.dir.join(format!("{name}.png"));
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(file));
            shots.queue.remove(0);
            shots.wait = 8;
            *stage = 0;
        }
    }
}
