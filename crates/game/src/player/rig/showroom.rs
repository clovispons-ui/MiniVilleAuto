//! Mode `--characters` : les personnages, alignés sur un plateau, pour les juger à l'œil.
//! Pas de monde ni de physique, comme `--showroom` pour les voitures.
//!
//! Rangée 1 : tenues du joueur, agents, voyou, commerçant, soldat. Rangée 2 : passants. Rangée 3 : la même
//! personne à six vitesses, sur place (le sol défile). Rangée 4 : les actions.
//! `--shot=<dossier>` capture tout et quitte (`--only=visage,marche` : une partie).

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use super::look::{Look, Role};
use super::pose::Act;
use super::{Humanoid, RigFactory};
use crate::combat::model::{WeaponKind, render::spawn_weapon_model};

const SPACING: f32 = 1.5;
const ROWS_Z: [f32; 4] = [0.0, -6.0, -12.0, -18.0];
const SPEEDS: [f32; 6] = [0.9, 1.4, 1.9, 3.4, 4.6, 6.4];
/// Allers-retours des marcheurs (m).
const TRACK: f32 = 5.0;
/// Les marcheurs sont à part, pour que rien ne les cache.
const TRACK_X: f32 = 40.0;

#[derive(Component)]
struct Walker {
    speed: f32,
    lane: f32,
}

#[derive(Resource)]
struct Shots {
    dir: PathBuf,
    queue: Vec<(Vec3, Vec3, String)>,
    wait: u32,
}

pub fn run(args: &[String], asset_root: String) {
    let shots = args
        .iter()
        .find_map(|a| a.strip_prefix("--shot="))
        .map(|dir| {
            let at = |row: usize, x: f32, dist: f32, up: f32, name: &str| {
                let target = Vec3::new(x, 0.95, ROWS_Z[row]);
                (
                    target + Vec3::new(0.35 * dist, up, dist),
                    target,
                    name.to_string(),
                )
            };
            let mut queue = vec![
                at(0, -5.2, 5.2, 0.6, "tenues"),
                at(0, 4.6, 5.2, 0.6, "metiers"),
                at(1, -4.5, 5.2, 0.6, "passants_a"),
                at(1, 4.5, 5.2, 0.6, "passants_b"),
                at(3, -4.5, 5.2, 0.6, "actions_a"),
                at(3, 4.5, 5.2, 0.6, "actions_b"),
                (
                    Vec3::new(-6.4, 1.66, ROWS_Z[0] + 1.5),
                    Vec3::new(-6.75, 1.55, ROWS_Z[0]),
                    "visage".to_string(),
                ),
            ];
            // Marcheurs vus de profil, huit instants successifs.
            for k in 0..8 {
                let target = Vec3::new(TRACK_X, 0.9, ROWS_Z[2]);
                queue.push((
                    target + Vec3::new(0.0, 0.9, 9.5),
                    target,
                    format!("marche_{k}"),
                ));
            }
            // `--only=visage,marche` : seulement les captures dont le nom commence ainsi.
            if let Some(only) = args.iter().find_map(|a| a.strip_prefix("--only=")) {
                queue.retain(|(_, _, name)| only.split(',').any(|o| name.starts_with(o)));
            }
            Shots {
                dir: PathBuf::from(dir),
                queue,
                wait: 40,
            }
        });
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(AssetPlugin {
        file_path: asset_root,
        ..default()
    }))
    .insert_resource(ClearColor(Color::srgb(0.62, 0.74, 0.88)))
    .insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.75, 0.82, 1.0),
        brightness: 550.0,
        ..default()
    })
    .add_systems(Startup, setup)
    .add_systems(Update, (walkers, camera));
    super::plugin(&mut app);
    if let Some(s) = shots {
        // Pas de temps fixe : les captures ne dépendent pas de la vitesse de la machine.
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 60.0),
        ))
        .insert_resource(s)
        .add_systems(Update, take_shots.after(camera));
    }
    app.run();
}

fn column(i: usize, count: usize) -> f32 {
    (i as f32 - (count as f32 - 1.0) / 2.0) * SPACING
}

fn setup(mut commands: Commands, mut factory: RigFactory) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(3.0, 2.2, 12.0).looking_at(Vec3::new(0.0, 0.9, -4.0), Vec3::Y),
        Projection::Perspective(PerspectiveProjection {
            fov: 40f32.to_radians(),
            ..default()
        }),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 10_500.0,
            color: Color::srgb(1.0, 0.96, 0.9),
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-9.0, 16.0, 14.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let floor = factory
        .meshes
        .add(Plane3d::default().mesh().size(80.0, 80.0));
    let floor_mat = factory.materials.add(StandardMaterial {
        base_color: Color::srgb(0.40, 0.41, 0.42),
        perceptual_roughness: 0.92,
        ..default()
    });
    commands.spawn((Mesh3d(floor), MeshMaterial3d(floor_mat)));
    // Repères au sol tous les 50 cm : un pied qui glisse se voit tout de suite.
    let line = factory.meshes.add(Cuboid::new(0.03, 0.004, 1.4));
    let line_mat = factory.materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.82, 0.55),
        ..default()
    });
    for k in -14..=14 {
        commands.spawn((
            Mesh3d(line.clone()),
            MeshMaterial3d(line_mat.clone()),
            Transform::from_xyz(TRACK_X + k as f32 * 0.5, 0.002, ROWS_Z[2]),
        ));
    }

    let people: Vec<Look> = (0..5)
        .map(Look::player)
        .chain([
            Look::officer(false, 1),
            Look::officer(false, 2),
            Look::officer(true, 3),
            Look::thug(4),
            Look::shopkeeper(5, [0.2, 0.45, 0.3]),
        ])
        .collect();
    let count = people.len();
    for (i, look) in people.into_iter().enumerate() {
        let at = Vec3::new(column(i, count), 0.0, ROWS_Z[0]);
        factory.spawn(
            &mut commands,
            look,
            i as f32 * 0.37,
            Transform::from_translation(at),
        );
    }
    // Un soldat, au bout de la première rangée.
    let soldier = Look {
        role: Role::Soldier,
        ..Look::officer(true, 1)
    };
    factory.spawn(
        &mut commands,
        soldier,
        0.7,
        Transform::from_xyz(column(count, count), 0.0, ROWS_Z[0]),
    );
    for i in 0..12 {
        let at = Vec3::new(column(i, 12), 0.0, ROWS_Z[1]);
        factory.spawn(
            &mut commands,
            Look::civilian(i as u64),
            i as f32 * 0.21,
            Transform::from_translation(at),
        );
    }
    for (i, speed) in SPEEDS.into_iter().enumerate() {
        let person = factory.spawn(
            &mut commands,
            Look::civilian(20 + i as u64),
            0.0,
            Transform::from_xyz(TRACK_X, 0.0, ROWS_Z[2]),
        );
        commands.entity(person).insert(Walker {
            speed,
            lane: column(i, SPEEDS.len()) * 1.35,
        });
    }
    let acts = [
        Act::Aim { long: false },
        Act::Aim { long: true },
        Act::PunchRight,
        Act::Carry,
        Act::Kick,
        Act::HandsUp,
        Act::Cuffed,
        Act::Phone,
        Act::Film,
        Act::Talk,
        Act::Cower,
        Act::Drive,
        Act::Down { face_down: false },
        Act::Down { face_down: true },
    ];
    for (i, act) in acts.into_iter().enumerate() {
        let at = Vec3::new(column(i, acts.len()), 0.0, ROWS_Z[3]);
        let person = factory.spawn(
            &mut commands,
            if i % 2 == 0 {
                Look::player(0)
            } else {
                Look::civilian(40 + i as u64)
            },
            0.3,
            Transform::from_translation(at),
        );
        commands.entity(person).insert(Demo(act));
    }
}

/// Action montrée en boucle.
#[derive(Component)]
struct Demo(Act);

/// Les marcheurs vont et viennent le long de X, chacun autour de sa place ; les actions courtes
/// se répètent.
fn walkers(
    time: Res<Time>,
    mut commands: Commands,
    mut walkers: Query<(&Walker, &mut Transform)>,
    mut demos: Query<(&Demo, &mut Humanoid)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut armed: Local<bool>,
) {
    let t = time.elapsed_secs();
    for (walker, mut tf) in &mut walkers {
        let x = (t * walker.speed).rem_euclid(2.0 * TRACK) - TRACK;
        tf.translation.x = TRACK_X + x;
        tf.translation.z = ROWS_Z[2] + walker.lane * 0.8;
        tf.rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    }
    for (demo, mut person) in &mut demos {
        let short = matches!(demo.0, Act::PunchRight | Act::Kick);
        // Les coups se rejouent chaque seconde.
        person.act = if short && t.fract() > 0.75 {
            Act::Free
        } else {
            demo.0
        };
    }
    if !*armed {
        for (demo, person) in &demos {
            let kind = match demo.0 {
                Act::Aim { long: false } => WeaponKind::Pistol,
                Act::Aim { long: true } | Act::Carry => WeaponKind::AssaultRifle,
                _ => continue,
            };
            let gun = spawn_weapon_model(
                &mut commands,
                &mut meshes,
                &mut materials,
                kind,
                Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                Visibility::Inherited,
            );
            commands.entity(gun).insert(ChildOf(person.hand()));
            *armed = true;
        }
    }
}

/// Souris absente : flèches pour glisser d'un personnage à l'autre, haut et bas pour la rangée.
fn camera(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut cam: Single<&mut Transform, crate::core::MainCamera>,
) {
    let axis = |plus: KeyCode, minus: KeyCode| {
        f32::from(u8::from(keys.pressed(plus))) - f32::from(u8::from(keys.pressed(minus)))
    };
    let dt = time.delta_secs();
    cam.translation.x += axis(KeyCode::ArrowRight, KeyCode::ArrowLeft) * 4.0 * dt;
    cam.translation.z += axis(KeyCode::ArrowDown, KeyCode::ArrowUp) * 6.0 * dt;
}

fn take_shots(
    mut commands: Commands,
    mut shots: ResMut<Shots>,
    mut cam: Single<&mut Transform, crate::core::MainCamera>,
    mut exit: MessageWriter<AppExit>,
    mut placed: Local<bool>,
) {
    if shots.wait > 0 {
        shots.wait -= 1;
        return;
    }
    if shots.queue.is_empty() {
        exit.write(AppExit::Success);
        return;
    }
    if !*placed {
        let (eye, target, _) = &shots.queue[0];
        **cam = Transform::from_translation(*eye).looking_at(*target, Vec3::Y);
        *placed = true;
        shots.wait = 4;
        return;
    }
    let (_, _, name) = shots.queue.remove(0);
    let path = shots.dir.join(format!("{name}.png"));
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path));
    *placed = false;
    shots.wait = if shots.queue.is_empty() { 30 } else { 2 };
}
