//! Mode `--showroom` (P58) : les dix types de voitures côte à côte sur des plateaux qui tournent,
//! pour les juger à l'œil. Pas de monde, pas de physique : une application Bevy à part.
//!
//! Touches : ← → choisit une voiture, Échap revient à la vue d'ensemble, 1 2 3 changent le niveau
//! de détail. `--shot=<dossier>` prend une série de captures puis quitte (essais automatiques).

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use super::loft::{BodyMesh, build_body};
use super::spec::{BodySpec, KINDS};
use crate::map::to_mesh;

/// Distance entre deux plateaux (m), et rayon d'un plateau.
const SPACING_X: f32 = 9.5;
const SPACING_Z: f32 = 11.0;
const PLATE_RADIUS: f32 = 4.4;
const PLATE_SPEED: f32 = 0.35;
/// Voiture choisie : la caméra se place à cette distance, en trois-quarts avant.
const FOCUS_OFFSET: Vec3 = Vec3::new(5.6, 2.3, 8.2);
const OVERVIEW: Vec3 = Vec3::new(0.0, 15.0, 27.0);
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
    .add_systems(Update, (input, rebuild, spin, camera, caption).chain());
    if let Some(s) = shots {
        app.insert_resource(s).add_systems(Update, take_shots);
    }
    app.run();
}

fn plate_pos(i: usize) -> Vec3 {
    let (col, row) = ((i % 5) as f32, (i / 5) as f32);
    Vec3::new((col - 2.0) * SPACING_X, 0.0, (row - 0.5) * SPACING_Z)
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
    let glass = mats.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.05, 0.08),
        perceptual_roughness: 0.06,
        reflectance: 0.9,
        ..default()
    });
    let trim = mats.add(StandardMaterial {
        base_color: Color::srgb(0.035, 0.035, 0.04),
        perceptual_roughness: 0.8,
        ..default()
    });
    let lamp_front = mats.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.93, 0.85),
        emissive: LinearRgba::new(0.9, 0.85, 0.7, 1.0),
        perceptual_roughness: 0.15,
        ..default()
    });
    let lamp_rear = mats.add(StandardMaterial {
        base_color: Color::srgb(0.7, 0.04, 0.04),
        emissive: LinearRgba::new(1.4, 0.05, 0.05, 1.0),
        perceptual_roughness: 0.2,
        ..default()
    });
    let tyre = mats.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.03, 0.03),
        perceptual_roughness: 0.9,
        ..default()
    });
    let rim = mats.add(StandardMaterial {
        base_color: Color::srgb(0.7, 0.72, 0.75),
        metallic: 0.9,
        perceptual_roughness: 0.3,
        ..default()
    });
    room.tris = vec![0; room.specs.len()];
    for (plate, Plate(i)) in &plates {
        let (_, spec) = &room.specs[*i];
        let body: BodyMesh = build_body(spec, room.lod);
        let tris = body.triangle_count();
        let spec = spec.clone();
        room.tris[*i] = tris;
        let p = PAINT[*i % PAINT.len()];
        let paint = mats.add(StandardMaterial {
            base_color: Color::srgb(p[0], p[1], p[2]),
            metallic: 0.45,
            perceptual_roughness: 0.32,
            clearcoat: 1.0,
            clearcoat_perceptual_roughness: 0.08,
            ..default()
        });
        let BodyMesh {
            paint: m_paint,
            glass: m_glass,
            trim: m_trim,
            lamps_front,
            lamps_rear,
        } = body;
        let mut kids = Vec::new();
        for (data, mat) in [
            (m_paint, paint),
            (m_glass, glass.clone()),
            (m_trim, trim.clone()),
            (lamps_front, lamp_front.clone()),
            (lamps_rear, lamp_rear.clone()),
        ] {
            if data.is_empty() {
                continue;
            }
            kids.push(
                commands
                    .spawn((
                        CarBody,
                        Mesh3d(meshes.add(to_mesh(data))),
                        MeshMaterial3d(mat),
                        Transform::default(),
                    ))
                    .id(),
            );
        }
        // roues provisoires (P59 en fait de vraies) : un pneu et une jante
        let (zf, zr) = spec.axles();
        let x = spec.width / 2.0 - spec.tyre_width / 2.0 - 0.04;
        for z in [zf, zr] {
            for sx in [1.0, -1.0] {
                let t = Transform::from_xyz(sx * x, spec.wheel_radius + 0.005, z)
                    .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
                kids.push(
                    commands
                        .spawn((
                            CarBody,
                            Mesh3d(meshes.add(Cylinder::new(spec.wheel_radius, spec.tyre_width))),
                            MeshMaterial3d(tyre.clone()),
                            t,
                        ))
                        .id(),
                );
                let t = Transform::from_xyz(
                    sx * (x + sx * spec.tyre_width * 0.5),
                    spec.wheel_radius + 0.005,
                    z,
                )
                .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
                kids.push(
                    commands
                        .spawn((
                            CarBody,
                            Mesh3d(meshes.add(Cylinder::new(spec.wheel_radius * 0.62, 0.02))),
                            MeshMaterial3d(rim.clone()),
                            t,
                        ))
                        .id(),
                );
            }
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
    let (eye, look) = match room.focus {
        Some(i) => {
            let c = plate_pos(i);
            (c + FOCUS_OFFSET, c + Vec3::new(0.0, 0.7, 0.0))
        }
        None => (OVERVIEW, Vec3::new(0.0, 0.0, 1.0)),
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
    let head = match room.focus {
        Some(i) => format!(
            "{} ({} triangles)",
            room.specs[i].0,
            room.tris.get(i).copied().unwrap_or(0)
        ),
        None => "vue d'ensemble".to_string(),
    };
    **text = Text::new(format!(
        "{head}  |  detail {}  |  gauche/droite : voiture, Echap : ensemble, 1 2 3 : detail",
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
