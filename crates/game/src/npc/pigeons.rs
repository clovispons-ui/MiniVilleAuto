//! Pigeons : des groupes qui picorent sur les places et devant les terrasses, et s'envolent d'un
//! coup quand on leur marche dessus, qu'une voiture arrive ou qu'on tire. Aucun corps physique : un
//! oiseau est un petit maillage et deux ailes, montrées seulement en vol.
//!
//! Les décisions (`frightened`, `way_up`, `flap`) sont des fonctions pures, testées en bas.

use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};

use super::*;
use crate::map::{Haunts, Kerb};
use crate::world::Weather;

// --- Réglages -------------------------------------------------------------------------------

/// Groupes autour du joueur, oiseaux par groupe, et rayon (m) où ils se tiennent.
const FLOCKS: usize = 3;
const FLOCK_SIZE: (usize, usize) = (6, 13);
const FLOCK_RADIUS: f32 = 2.4;
/// Un groupe se pose à cette distance du joueur (m), hors de sa vue ou au moins à `POP_DIST`, et
/// loin des autres groupes. Au-delà de `LEAVE_DIST`, il disparaît.
const NEAR: f32 = 16.0;
const FAR: f32 = 75.0;
const POP_DIST: f32 = 45.0;
const APART: f32 = 28.0;
const LEAVE_DIST: f32 = 110.0;
/// Un essai de placement toutes les tant de secondes. Un lieu quitté reste vide `SHY_SECS` s.
const TRY_EVERY: f32 = 1.0;
const SHY_SECS: f32 = 50.0;
/// Heures où ils sont au sol, et pluie qui les chasse.
const DAY: (f32, f32) = (7.0, 20.5);
const RAIN_MAX: f32 = 0.35;
/// Ils s'envolent si quelqu'un est à moins de `STEP_RANGE` m, à moins de `RUN_RANGE` m en courant
/// (plus de `RUN_SPEED` m/s), une voiture en marche à moins de `CAR_RANGE` m, ou un tir à moins de
/// `SHOT_RANGE` m. Les passants ne les dérangent que de très près.
const STEP_RANGE: f32 = 2.6;
const RUN_RANGE: f32 = 5.5;
const RUN_SPEED: f32 = 2.6;
const CAR_RANGE: f32 = 8.0;
const CAR_SPEED: f32 = 1.5;
const PASSER_RANGE: f32 = 0.9;
const SHOT_RANGE: f32 = 75.0;
/// Le groupe part en désordre : retard maximal d'un oiseau (s).
const SCATTER: f32 = 0.4;
/// Vol : vitesses horizontale et verticale (m/s), éventail (rad), et durée (s) avant de disparaître.
const FLY_SPEED: f32 = 6.5;
const CLIMB: f32 = 4.2;
const FAN: f32 = 0.7;
const FLY_SECS: f32 = 7.0;
/// Battements d'ailes par seconde et amplitude (rad).
const FLAP_HZ: f32 = 7.0;
const FLAP_ANGLE: f32 = 1.05;
/// Au sol : vitesse (m/s), et temps passé à picorer (s).
const WADDLE: f32 = 0.33;
const PECK_RANGE: (f32, f32) = (0.8, 3.2);
/// Coups de bec par seconde.
const PECK_HZ: f32 = 1.7;

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Ce qui peut faire peur : où, à quelle vitesse (m/s), et quoi.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Threat {
    at: Vec2,
    speed: f32,
    kind: ThreatKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThreatKind {
    Player,
    Passer,
    Car,
    Shot,
}

impl Threat {
    fn reach(&self) -> f32 {
        match self.kind {
            ThreatKind::Player if self.speed > RUN_SPEED => RUN_RANGE,
            ThreatKind::Player => STEP_RANGE,
            ThreatKind::Passer => PASSER_RANGE,
            ThreatKind::Car if self.speed > CAR_SPEED => CAR_RANGE,
            ThreatKind::Car => 0.0,
            ThreatKind::Shot => SHOT_RANGE,
        }
    }
}

/// Ce qui fait s'envoler un oiseau en `at`, s'il y a de quoi.
fn frightened(at: Vec2, threats: &[Threat]) -> Option<Threat> {
    threats
        .iter()
        .copied()
        .find(|t| t.at.distance(at) < t.reach())
}

/// Par où s'envoler de `at` : loin du danger, là où la place est la plus dégagée. `open` : distance
/// libre (m) dans une direction, jusqu'à `reach`.
fn way_up(at: Vec2, danger: Vec2, reach: f32, open: impl Fn(Vec2) -> f32) -> Vec2 {
    let away = (at - danger).normalize_or(Vec2::NEG_Y);
    let score = |d: Vec2| d.dot(away) + 1.8 * open(d) / reach;
    (0..12)
        .map(|i| Vec2::from_angle(i as f32 * TAU / 12.0).rotate(away))
        .max_by(|a, b| score(*a).total_cmp(&score(*b)))
        .unwrap_or(away)
}

/// Angle des ailes (rad) `t` secondes après l'envol : elles battent fort, puis planent un peu.
fn flap(t: f32, seed: f32) -> f32 {
    let beat = (t * FLAP_HZ * TAU + seed * TAU).sin();
    let glide = ((t * 0.6 + seed).fract() > 0.75 && t > 2.0) as u8 as f32;
    beat * FLAP_ANGLE * (1.0 - glide) + 0.25 * glide
}

/// Les oiseaux sont-ils dehors à cette heure et par ce temps ?
fn out(hours: f32, rain: f32) -> bool {
    (DAY.0..DAY.1).contains(&hours) && rain < RAIN_MAX
}

// --- Données --------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Doing {
    Peck {
        left: f32,
    },
    Walk {
        to: Vec2,
    },
    /// Va s'envoler dans `wait` s.
    Startled {
        wait: f32,
        vel: Vec3,
    },
    Fly {
        vel: Vec3,
        t: f32,
    },
}

#[derive(Component)]
pub(crate) struct Pigeon {
    flock: usize,
    home: Vec2,
    doing: Doing,
    seed: f32,
    yaw: f32,
    wings: [Entity; 2],
}

/// Aile gauche (−1) ou droite (1).
#[derive(Component)]
struct Wing(f32);

#[derive(Resource)]
struct PigeonAssets {
    body: Handle<Mesh>,
    wing: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

/// Groupes posés : leur lieu, `None` si la place est libre ; et lieux récemment quittés.
#[derive(Resource, Default)]
struct Flocks {
    places: [Option<Vec2>; FLOCKS],
    shy: Vec<(Vec2, f32)>,
    next_try: f32,
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Flocks>()
        .add_systems(OnEnter(AppState::Playing), build)
        .add_systems(OnEnter(AppState::MainMenu), clear)
        .add_systems(
            Update,
            (settle, startle, live)
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

fn clear(mut commands: Commands, birds: Query<Entity, With<Pigeon>>, mut flocks: ResMut<Flocks>) {
    *flocks = Flocks::default();
    for bird in &birds {
        commands.entity(bird).despawn();
    }
}

// --- Maillage -------------------------------------------------------------------------------

/// Un petit maillage fait d'ellipsoïdes coloriés par sommet (sert aussi aux chiens).
#[derive(Default)]
pub(crate) struct Shape {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Shape {
    /// Ellipsoïde de demi-axes `half`, penché de `pitch` (rad, nez en l'air), colorié par sommet.
    pub(crate) fn blob(
        &mut self,
        center: Vec3,
        half: Vec3,
        pitch: f32,
        color: impl Fn(Vec3) -> Color,
    ) {
        const RINGS: usize = 8;
        const SLICES: usize = 12;
        let turn = Quat::from_rotation_x(pitch);
        let base = self.positions.len() as u32;
        for r in 0..=RINGS {
            for s in 0..=SLICES {
                let (down, around) = (r as f32 / RINGS as f32 * PI, s as f32 / SLICES as f32 * TAU);
                let d = Vec3::new(
                    down.sin() * around.cos(),
                    down.cos(),
                    down.sin() * around.sin(),
                );
                self.positions.push((center + turn * (d * half)).into());
                self.normals
                    .push((turn * (d / half)).normalize_or(Vec3::Y).into());
                self.colors.push(color(d).to_linear().to_f32_array());
            }
        }
        for r in 0..RINGS as u32 {
            for s in 0..SLICES as u32 {
                let i = base + r * (SLICES as u32 + 1) + s;
                let below = i + SLICES as u32 + 1;
                self.indices
                    .extend([i, i + 1, below, i + 1, below + 1, below]);
            }
        }
    }

    /// Plaque épaisse : le contour `outline` (étoilé autour de l'origine) entre `z.0` et `z.1`,
    /// posé par `place`. `face` colore l'avant et l'arrière, `side` la tranche.
    pub(crate) fn plate(
        &mut self,
        outline: &[Vec2],
        z: (f32, f32),
        place: Transform,
        [face, side]: [Color; 2],
    ) {
        let mut push = |p: Vec3, n: Vec3, color: Color| {
            self.positions.push(place.transform_point(p).into());
            self.normals.push((place.rotation * n).into());
            self.colors.push(color.to_linear().to_f32_array());
            self.positions.len() as u32 - 1
        };
        let n = outline.len();
        for (depth, normal) in [(z.1, Vec3::Z), (z.0, Vec3::NEG_Z)] {
            let hub = push(Vec3::Z * depth, normal, face);
            for p in outline {
                push(p.extend(depth), normal, face);
            }
            for k in 0..n as u32 {
                let (a, b) = (hub + 1 + k, hub + 1 + (k + 1) % n as u32);
                let turn = if normal.z > 0.0 {
                    [hub, a, b]
                } else {
                    [hub, b, a]
                };
                self.indices.extend(turn);
            }
        }
        for k in 0..n {
            let (a, b) = (outline[k], outline[(k + 1) % n]);
            let out = -(b - a).perp().normalize_or(Vec2::Y).extend(0.0);
            let i = push(a.extend(z.0), out, side);
            push(b.extend(z.0), out, side);
            push(b.extend(z.1), out, side);
            push(a.extend(z.1), out, side);
            self.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
        }
    }

    pub(crate) fn mesh(self) -> Mesh {
        let uvs: Vec<[f32; 2]> = self.positions.iter().map(|p| [p[0], p[2]]).collect();
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

const GREY: Color = Color::srgb(0.50, 0.53, 0.58);
const DARK: Color = Color::srgb(0.20, 0.21, 0.25);
const NECK: Color = Color::srgb(0.17, 0.36, 0.31);
const CHEST: Color = Color::srgb(0.42, 0.30, 0.42);
const FEET: Color = Color::srgb(0.72, 0.30, 0.24);

/// Corps, tête, queue, pattes et ailes repliées ; le bec est vers -Z, les pattes à l'origine.
fn body_mesh() -> Mesh {
    let mut s = Shape::default();
    s.blob(
        Vec3::new(0.0, 0.115, 0.01),
        Vec3::new(0.056, 0.058, 0.115),
        0.32,
        |d| if d.z < -0.55 { CHEST } else { GREY },
    );
    // Cou irisé puis tête.
    s.blob(
        Vec3::new(0.0, 0.178, -0.085),
        Vec3::new(0.030, 0.058, 0.034),
        -0.25,
        |_| NECK,
    );
    s.blob(
        Vec3::new(0.0, 0.226, -0.108),
        Vec3::new(0.025, 0.025, 0.031),
        0.0,
        |_| GREY,
    );
    s.blob(
        Vec3::new(0.0, 0.220, -0.146),
        Vec3::new(0.006, 0.006, 0.016),
        -0.2,
        |_| DARK,
    );
    s.blob(
        Vec3::new(0.0, 0.080, 0.155),
        Vec3::new(0.034, 0.008, 0.068),
        0.3,
        |d| if d.z > 0.45 { DARK } else { GREY },
    );
    for side in [-1.0, 1.0] {
        // Aile repliée, à deux barres sombres.
        s.blob(
            Vec3::new(side * 0.050, 0.122, 0.035),
            Vec3::new(0.013, 0.040, 0.102),
            0.30,
            |d| {
                if d.z > 0.72 || (0.18..0.36).contains(&d.z) {
                    DARK
                } else {
                    GREY
                }
            },
        );
        s.blob(
            Vec3::new(side * 0.022, 0.036, 0.0),
            Vec3::new(0.005, 0.036, 0.005),
            0.0,
            |_| FEET,
        );
        s.blob(
            Vec3::new(side * 0.022, 0.004, -0.012),
            Vec3::new(0.012, 0.004, 0.022),
            0.0,
            |_| FEET,
        );
    }
    s.mesh()
}

/// Aile déployée vers +X, l'épaule à l'origine ; le bout est sombre.
fn wing_mesh() -> Mesh {
    let mut s = Shape::default();
    s.blob(
        Vec3::new(0.10, 0.0, 0.01),
        Vec3::new(0.115, 0.007, 0.062),
        0.0,
        |d| if d.z > 0.6 { DARK } else { GREY },
    );
    s.blob(
        Vec3::new(0.215, 0.0, 0.035),
        Vec3::new(0.105, 0.005, 0.042),
        0.0,
        |_| DARK,
    );
    s.mesh()
}

fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    built: Option<Res<PigeonAssets>>,
) {
    if built.is_some() {
        return;
    }
    commands.insert_resource(PigeonAssets {
        body: meshes.add(body_mesh()),
        wing: meshes.add(wing_mesh()),
        material: materials.add(StandardMaterial {
            perceptual_roughness: 0.75,
            reflectance: 0.3,
            ..default()
        }),
    });
}

// --- Au sol ---------------------------------------------------------------------------------

/// Pose un groupe sur une place ou devant une terrasse, hors de vue.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn settle(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<TimeOfDay>,
    weather: Res<Weather>,
    (haunts, walks, assets): (
        Option<Res<Haunts>>,
        Option<Res<WalkMap>>,
        Option<Res<PigeonAssets>>,
    ),
    alerts: Res<Alerts>,
    town: InTown,
    cam: Query<&Transform, crate::core::MainCamera>,
    birds: Query<(Entity, &Pigeon, &Transform), Without<Camera3d>>,
    mut flocks: ResMut<Flocks>,
    mut rng: ResMut<GameRng>,
) {
    let dt = time.delta_secs();
    flocks.shy.retain_mut(|(_, left)| {
        *left -= dt;
        *left > 0.0
    });
    let (Some(haunts), Some(walks), Some(assets), Some(me)) = (haunts, walks, assets, town.pos())
    else {
        return;
    };
    for (i, place) in flocks.places.iter_mut().enumerate() {
        if place.is_some_and(|p| p.distance(me) > LEAVE_DIST) {
            *place = None;
            for (e, ..) in birds.iter().filter(|(_, b, _)| b.flock == i) {
                commands.entity(e).despawn();
            }
        }
    }
    flocks.next_try -= dt;
    let free = (0..FLOCKS).find(|&i| flocks.places[i].is_none());
    let Some(slot) = free.filter(|_| flocks.next_try <= 0.0) else {
        return;
    };
    flocks.next_try = TRY_EVERY;
    if town.indoors() || !out(clock.hours, weather.rain) {
        return;
    }
    let view = crate::traffic::camera_view(&cam, me, false);
    let good = |at: Vec2| {
        let d = at.distance(me);
        (NEAR..FAR).contains(&d)
            && flocks
                .places
                .iter()
                .flatten()
                .all(|p| p.distance(at) > APART)
            && flocks.shy.iter().all(|(p, _)| p.distance(at) > APART)
            && (d > POP_DIST || !view.sees_ped(walks.walls(), at))
            && !walks.on_road(at)
            && alerts.around(at, 10.0).is_none()
    };
    // Sur les places, et à deux pas des tables, là où tombent les miettes.
    let spots: Vec<Vec2> = haunts
        .squares
        .iter()
        .map(|s| s[0] + s[1] * 2.5)
        .chain(haunts.tables.iter().map(|t| t[0][0] + t[0][1] * 2.6))
        .filter(|&at| good(at))
        .collect();
    if spots.is_empty() {
        return;
    }
    let home = spots[rng.0.below(spots.len())];
    flocks.places[slot] = Some(home);
    let n = FLOCK_SIZE.0 + rng.0.below(FLOCK_SIZE.1 - FLOCK_SIZE.0 + 1);
    for _ in 0..n {
        let at = around(home, &walks, &mut rng);
        let seed = rng.0.next_f32();
        let wings = [-1.0, 1.0].map(|side| {
            commands
                .spawn((
                    Wing(side),
                    Mesh3d(assets.wing.clone()),
                    MeshMaterial3d(assets.material.clone()),
                    Transform::default(),
                    Visibility::Hidden,
                ))
                .id()
        });
        commands
            .spawn((
                Name::new("Pigeon"),
                Pigeon {
                    flock: slot,
                    home,
                    doing: Doing::Peck {
                        left: range(&mut rng, PECK_RANGE),
                    },
                    seed,
                    yaw: seed * TAU,
                    wings,
                },
                Mesh3d(assets.body.clone()),
                MeshMaterial3d(assets.material.clone()),
                ped_transform(at, 0.0, seed * TAU).with_scale(Vec3::splat(0.95 + 0.2 * seed)),
                Visibility::Inherited,
            ))
            .add_children(&wings);
    }
}

/// Un point libre près de `home`.
fn around(home: Vec2, walks: &WalkMap, rng: &mut GameRng) -> Vec2 {
    let dir = Vec2::from_angle(rng.0.next_f32() * TAU);
    let reach = FLOCK_RADIUS * rng.0.next_f32().sqrt();
    home + dir * walks.open_distance(home, dir, reach)
}

/// Un danger tout près d'un oiseau fait partir tout le groupe.
#[allow(clippy::type_complexity)] // système Bevy
fn startle(
    mut shots: MessageReader<GunShot>,
    (clock, weather): (Res<TimeOfDay>, Res<Weather>),
    town: InTown,
    walks: Option<Res<WalkMap>>,
    peds: Query<&Transform, (With<Ped>, Without<Pigeon>)>,
    cars: Query<
        (&Transform, &LinearVelocity),
        (Or<(With<Vehicle>, With<Police>)>, Without<Pigeon>),
    >,
    walker: Query<&LinearVelocity, (With<Player>, Without<Vehicle>)>,
    mut birds: Query<(&Transform, &mut Pigeon)>,
    mut flocks: ResMut<Flocks>,
    mut rng: ResMut<GameRng>,
) {
    let mut threats: Vec<Threat> = shots
        .read()
        .map(|s| Threat {
            at: s.pos.xz(),
            speed: 0.0,
            kind: ThreatKind::Shot,
        })
        .collect();
    let (Some(walks), Some(me)) = (walks, town.pos()) else {
        return;
    };
    if flocks.places.iter().all(Option::is_none) || town.indoors() {
        return;
    }
    let near = |at: Vec2| {
        flocks
            .places
            .iter()
            .flatten()
            .any(|p| p.distance(at) < CAR_RANGE + FLOCK_RADIUS)
    };
    let mut add = |at: Vec2, speed: f32, kind| {
        if near(at) {
            threats.push(Threat { at, speed, kind });
        }
    };
    let speed = walker.iter().next().map_or(0.0, |v| v.xz().length());
    add(me, speed, ThreatKind::Player);
    for tf in &peds {
        add(tf.translation.xz(), 0.0, ThreatKind::Passer);
    }
    for (tf, vel) in &cars {
        add(tf.translation.xz(), vel.xz().length(), ThreatKind::Car);
    }
    let home_time = !out(clock.hours, weather.rain);
    let mut fleeing: [Option<Vec2>; FLOCKS] = [None; FLOCKS];
    for (tf, bird) in &birds {
        let grounded = matches!(bird.doing, Doing::Peck { .. } | Doing::Walk { .. });
        if !grounded || fleeing[bird.flock].is_some() {
            continue;
        }
        // La nuit ou l'averse les fait partir aussi, chacun de son côté.
        let threat = frightened(tf.translation.xz(), &threats)
            .map(|t| t.at)
            .or_else(|| home_time.then(|| tf.translation.xz()));
        if let Some(from) = threat {
            let open = |d: Vec2| walks.open_distance(bird.home, d, 40.0);
            fleeing[bird.flock] = Some(way_up(bird.home, from, 40.0, open));
        }
    }
    for (_, mut bird) in &mut birds {
        // Un groupe d'avant peut encore voler sous le même numéro : lui ne redescend pas.
        let grounded = matches!(bird.doing, Doing::Peck { .. } | Doing::Walk { .. });
        let Some(dir) = fleeing[bird.flock].filter(|_| grounded) else {
            continue;
        };
        let fan = (rng.0.next_f32() - 0.5) * 2.0 * FAN;
        let dir = Vec2::from_angle(fan).rotate(dir) * FLY_SPEED * (0.8 + 0.4 * bird.seed);
        bird.doing = Doing::Startled {
            wait: rng.0.next_f32() * SCATTER,
            vel: Vec3::new(dir.x, CLIMB * (0.8 + 0.5 * rng.0.next_f32()), dir.y),
        };
    }
    for (i, dir) in fleeing.iter().enumerate() {
        if dir.is_some()
            && let Some(place) = flocks.places[i].take()
        {
            flocks.shy.push((place, SHY_SECS));
        }
    }
}

/// Picorer, trottiner, voler.
fn live(
    mut commands: Commands,
    time: Res<Time>,
    kerb: Option<Res<Kerb>>,
    walks: Option<Res<WalkMap>>,
    mut birds: Query<(Entity, &mut Transform, &mut Pigeon), Without<Wing>>,
    mut wings: Query<(&Wing, &mut Transform, &mut Visibility)>,
    mut rng: ResMut<GameRng>,
) {
    let Some(walks) = walks else { return };
    let (dt, now) = (time.delta_secs(), time.elapsed_secs());
    for (e, mut tf, mut bird) in &mut birds {
        let bird = &mut *bird;
        let at = tf.translation.xz();
        let mut pitch = 0.0;
        match bird.doing {
            Doing::Peck { left } => {
                // Bec au sol, relevé un instant entre deux coups.
                let beat = (now * PECK_HZ + bird.seed).fract();
                pitch = -0.75 * (1.0 - (beat * 2.0 - 1.0).abs()).powf(0.6) * f32::from(beat < 0.8);
                bird.doing = if left > dt {
                    Doing::Peck { left: left - dt }
                } else {
                    Doing::Walk {
                        to: around(bird.home, &walks, &mut rng),
                    }
                };
            }
            Doing::Walk { to } => {
                let way = to - at;
                if way.length() < 0.08 {
                    bird.doing = Doing::Peck {
                        left: range(&mut rng, PECK_RANGE),
                    };
                } else {
                    let step = way.clamp_length_max(WADDLE * dt);
                    tf.translation.x += step.x;
                    tf.translation.z += step.y;
                    bird.yaw = ease_angle(bird.yaw, yaw_of(way.normalize()), 6.0, dt);
                }
                pitch = 0.09 * (now * 15.0 + bird.seed * TAU).sin();
            }
            Doing::Startled { wait, vel } => {
                bird.doing = if wait > dt {
                    Doing::Startled {
                        wait: wait - dt,
                        vel,
                    }
                } else {
                    Doing::Fly { vel, t: 0.0 }
                };
            }
            Doing::Fly { vel, t } => {
                // Il décolle raide, puis file.
                let lift = (t * 3.0).min(1.0);
                tf.translation += Vec3::new(vel.x * lift, vel.y, vel.z * lift) * dt;
                bird.yaw = ease_angle(bird.yaw, yaw_of(vel.xz().normalize_or(Vec2::Y)), 9.0, dt);
                pitch = 0.35 * (1.0 - lift * 0.6);
                bird.doing = Doing::Fly { vel, t: t + dt };
                if t > FLY_SECS {
                    commands.entity(e).despawn();
                    continue;
                }
            }
        }
        let flying = match bird.doing {
            Doing::Fly { t, .. } => Some(t),
            _ => None,
        };
        if flying.is_none() {
            let p = tf.translation;
            tf.translation.y = kerb.as_ref().map_or(0.0, |k| k.height([p.x, p.z]));
        }
        tf.rotation = Quat::from_rotation_y(bird.yaw) * Quat::from_rotation_x(pitch);
        for wing in bird.wings {
            let Ok((side, mut wing, mut shown)) = wings.get_mut(wing) else {
                continue;
            };
            shown.set_if_neq(if flying.is_some() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            if let Some(t) = flying {
                let turn = if side.0 > 0.0 { 0.0 } else { PI };
                *wing = Transform::from_xyz(side.0 * 0.035, 0.150, -0.01).with_rotation(
                    Quat::from_rotation_z(side.0 * flap(t, bird.seed))
                        * Quat::from_rotation_z(turn)
                        * Quat::from_rotation_x(turn),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn threat(kind: ThreatKind, x: f32, speed: f32) -> Threat {
        Threat {
            at: Vec2::new(x, 0.0),
            speed,
            kind,
        }
    }

    #[test]
    fn a_runner_scares_them_from_further_than_a_walker() {
        let scared = |t| frightened(Vec2::ZERO, &[t]).is_some();
        assert!(!scared(threat(ThreatKind::Player, 4.0, 1.4)));
        assert!(scared(threat(ThreatKind::Player, 4.0, 4.5)));
        assert!(scared(threat(ThreatKind::Player, 2.0, 0.0)));
        assert!(!scared(threat(ThreatKind::Passer, 2.0, 1.4)));
        assert!(!scared(threat(ThreatKind::Car, 3.0, 0.0)), "garée");
        assert!(scared(threat(ThreatKind::Car, 7.0, 10.0)));
        assert!(scared(threat(ThreatKind::Shot, 60.0, 0.0)));
    }

    #[test]
    fn they_fly_away_from_danger_unless_a_wall_blocks_the_way() {
        let danger = Vec2::new(-2.0, 0.0);
        let free = way_up(Vec2::ZERO, danger, 40.0, |_| 40.0);
        assert!(free.dot(Vec2::X) > 0.99, "{free}");
        let walled = way_up(
            Vec2::ZERO,
            danger,
            40.0,
            |d| if d.x > 0.3 { 2.0 } else { 40.0 },
        );
        assert!(walled.x <= 0.31 && walled.x > -0.6, "de côté : {walled}");
    }

    #[test]
    fn wings_beat_both_ways_and_stay_in_range() {
        let angles: Vec<f32> = (0..400).map(|i| flap(i as f32 * 0.01, 0.3)).collect();
        let (lo, hi) = angles
            .iter()
            .fold((0.0_f32, 0.0_f32), |(l, h), a| (l.min(*a), h.max(*a)));
        assert!(lo < -0.9 && hi > 0.9 && lo >= -FLAP_ANGLE && hi <= FLAP_ANGLE);
    }

    #[test]
    fn they_sleep_at_night_and_hide_from_the_rain() {
        assert!(out(12.0, 0.0) && !out(2.0, 0.0) && !out(12.0, 0.9));
    }

    #[test]
    fn a_pigeon_is_as_big_as_a_pigeon() {
        let mesh = body_mesh();
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(points)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("positions");
        };
        let max = |axis: usize| points.iter().map(|p| p[axis]).fold(f32::MIN, f32::max);
        let min = |axis: usize| points.iter().map(|p| p[axis]).fold(f32::MAX, f32::min);
        let length = max(2) - min(2);
        assert!((0.28..0.42).contains(&length), "longueur {length}");
        assert!(min(1) >= -0.001 && (0.2..0.3).contains(&max(1)), "debout");
    }
}
