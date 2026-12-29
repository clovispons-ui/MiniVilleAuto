//! Lumières de la nuit (P61) : une réserve fixe de 24 lumières ponctuelles et de 32 spots,
//! réattribuée à chaque image aux sources les plus proches de la caméra, avec un fondu (aucune
//! lumière n'apparaît ni ne disparaît d'un coup). Des halos (cœur, halo, voile) en quads
//! additifs, réattribués de la même façon, habillent les lampadaires et les feux des voitures.
//!
//! Sources : lampadaires au sodium (`LampPosts`), phares, feux stop, de recul, clignotants et
//! warnings des voitures (emplacements lus sur les maillages de P59, `Fleet::lamps`), gyrophares
//! de la police. Les phares projettent un faisceau visible sous la pluie.
//!
//! Le choix des sources (`nearest`) et la réserve (`Pool`) sont des fonctions pures testées.

use avian3d::prelude::LinearVelocity;
use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::{Ambience, LIGHTS_ON_FROM, LIGHTS_RAMP, Weather};
use crate::core::{Model, Parked, Police, Vehicle, VehicleHealth, VehicleInput};
use crate::map::LampPosts;
use crate::vehicle::fleet::{self, Fleet};
use crate::vehicle::{Alarm, catalog::SPECS};

// --- Réglages -------------------------------------------------------------------------------

/// Taille des réserves.
pub const POINT_POOL: usize = 24;
pub const SPOT_POOL: usize = 32;
pub const HALO_POOL: usize = 96;
/// Durée d'un fondu complet (s).
const FADE_SECS: f32 = 0.35;
/// Portée de recherche des sources (m) : lampadaires, voitures.
const LAMP_CULL: f32 = 110.0;
const CAR_CULL: f32 = 110.0;
/// Un lampadaire pèse ce nombre de mètres de plus qu'un feu de voiture à distance égale : les
/// feux proches passent devant, sinon les lampadaires prendraient toute la réserve.
const LAMP_BIAS: f32 = 14.0;
/// Lampadaire : intensité (lm) et portée (m) ; sodium `0xffb469`.
const LAMP_INTENSITY: f32 = 1_400_000.0;
const LAMP_RANGE: f32 = 26.0;
/// Phare : intensité (lm), portée (m), demi-angles du cône (rad), inclinaison vers le sol (rad).
const HEAD_INTENSITY: f32 = 800_000.0;
const HEAD_RANGE: f32 = 45.0;
const HEAD_OUTER: f32 = 0.6;
const HEAD_INNER: f32 = 0.25;
const HEAD_PITCH: f32 = -0.08;
/// Feu stop : lumière rouge derrière la voiture.
const BRAKE_INTENSITY: f32 = 60_000.0;
const BRAKE_RANGE: f32 = 6.0;
/// Gyrophare : intensité (lm) et portée (m) ; rouge puis bleu, `SIREN_HZ` alternances par seconde.
const SIREN_INTENSITY: f32 = 1_600_000.0;
const SIREN_RANGE: f32 = 22.0;
const SIREN_HZ: f32 = 2.0;
/// Clignotants et warnings : fréquence (Hz) ; braquage au-delà duquel on signale.
const BLINK_HZ: f32 = 1.5;
const SIGNAL_STEER: f32 = 0.45;
/// Faisceau sous la pluie : longueur et demi-largeur à l'extrémité (m), opacité maximale.
const BEAM_LEN: f32 = 22.0;
const BEAM_HALF_WIDTH: f32 = 4.5;
const BEAM_ALPHA: f32 = 0.35;
/// Taille des halos (m) : cœur, halo, voile. Elle grossit avec la distance (lisibilité de loin).
const GLOW_DIST_GROWTH: f32 = 1.0 / 60.0;
/// Traînées de reflet sur route mouillée (P63) : hauteur au-dessus du sol (m), largeur de base (m),
/// longueur maximale (m), distance au-delà de laquelle elles s'estompent (m).
const STREAK_Y: f32 = 0.04;
const STREAK_WIDTH: f32 = 0.5;
const STREAK_MAX_LEN: f32 = 16.0;
const STREAK_FADE: f32 = 90.0;
/// Éclat des traînées (HDR : dépasse 1 pour le bloom).
const STREAK_GAIN: f32 = 2.4;
/// Le voile des lampadaires grossit avec la pluie (brouillard de gouttes).
const VEIL_RAIN_GROWTH: f32 = 0.4;
/// Les feux stop, de recul et clignotants restent visibles de jour, en plus discrets.
const DAY_GLOW: f32 = 0.35;

// --- Logique pure ---------------------------------------------------------------------------

/// Part allumée des lampadaires selon le niveau de nuit (0 de jour, 1 nuit pleine).
pub fn lights_on(night: f32) -> f32 {
    ((night - LIGHTS_ON_FROM) / LIGHTS_RAMP).clamp(0.0, 1.0)
}

/// Clignotant : vrai pendant la première moitié de chaque période de `1 / hz` secondes.
pub fn blink(time: f32, hz: f32) -> bool {
    (time * hz).fract() < 0.5
}

/// Visibilité d'un feu selon l'angle de vue : 1 quand la caméra est dans l'axe du feu, 0 quand
/// elle est de côté ou derrière. `out` : direction vers l'extérieur du feu, `to_cam` : du feu
/// vers la caméra (non normalisée).
pub fn facing(out: Vec3, to_cam: Vec3) -> f32 {
    (out.dot(to_cam.normalize_or_zero()) * 2.0).clamp(0.0, 1.0)
}

/// Les `n` éléments au meilleur (plus petit) score, du meilleur au pire.
pub fn nearest<T>(mut items: Vec<T>, n: usize, score: impl Fn(&T) -> f32) -> Vec<T> {
    items.sort_by(|a, b| score(a).total_cmp(&score(b)));
    items.truncate(n);
    items
}

/// Une place de la réserve : la source qui l'occupe, son niveau de fondu (0 à 1) et ses dernières
/// données connues (une source qui disparaît s'éteint doucement avec elles).
#[derive(Clone, Debug)]
pub struct Slot<I, D> {
    pub id: Option<I>,
    pub level: f32,
    pub data: Option<D>,
}

/// Réserve de lumières à nombre fixe, réattribuée à chaque image.
#[derive(Debug)]
pub struct Pool<I, D> {
    slots: Vec<Slot<I, D>>,
}

impl<I: Copy + PartialEq, D: Clone> Pool<I, D> {
    pub fn new(n: usize) -> Self {
        Self {
            slots: vec![
                Slot {
                    id: None,
                    level: 0.0,
                    data: None
                };
                n
            ],
        }
    }

    pub fn slots(&self) -> &[Slot<I, D>] {
        &self.slots
    }

    /// Met la réserve à jour avec les sources voulues. Une source déjà en place garde sa place et
    /// monte vers 1 ; une source qui n'est plus voulue descend vers 0 puis libère sa place ; une
    /// nouvelle source prend une place libre et démarre à 0 (elle ne peut pas apparaître d'un coup).
    pub fn update(&mut self, wanted: &[(I, D)], dt: f32, fade_secs: f32) {
        let step = dt / fade_secs.max(1e-3);
        for slot in &mut self.slots {
            let Some(id) = slot.id else { continue };
            if let Some((_, data)) = wanted.iter().find(|(w, _)| *w == id) {
                slot.data = Some(data.clone());
                slot.level = (slot.level + step).min(1.0);
            } else {
                slot.level -= step;
                if slot.level <= 0.0 {
                    *slot = Slot {
                        id: None,
                        level: 0.0,
                        data: None,
                    };
                }
            }
        }
        for (id, data) in wanted {
            if self.slots.iter().any(|s| s.id == Some(*id)) {
                continue;
            }
            if let Some(free) = self.slots.iter_mut().find(|s| s.id.is_none()) {
                *free = Slot {
                    id: Some(*id),
                    level: 0.0,
                    data: Some(data.clone()),
                };
            }
        }
    }
}

// --- Sources --------------------------------------------------------------------------------

/// Nature d'un feu.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    Lamp,
    HeadL,
    HeadR,
    /// Lumière rouge derrière la voiture qui freine (sans halo : les halos sont `BrakeL/R`).
    BrakeLight,
    TailL,
    TailR,
    BrakeL,
    BrakeR,
    ReverseL,
    ReverseR,
    SignalFL,
    SignalFR,
    SignalRL,
    SignalRR,
    SirenR,
    SirenB,
}

/// Identité d'une source : sa nature et son propriétaire (indice de lampadaire ou voiture).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Id {
    kind: Kind,
    owner: u64,
}

/// Teinte d'un halo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hue {
    Sodium,
    White,
    Red,
    Amber,
    Blue,
}

const HUES: [Hue; 5] = [Hue::Sodium, Hue::White, Hue::Red, Hue::Amber, Hue::Blue];

impl Hue {
    fn rgb(self) -> [f32; 3] {
        match self {
            Hue::Sodium => [1.0, 0.46, 0.14],
            Hue::White => [1.0, 0.92, 0.75],
            Hue::Red => [1.0, 0.03, 0.02],
            Hue::Amber => [1.0, 0.35, 0.02],
            Hue::Blue => [0.05, 0.2, 1.0],
        }
    }
}

/// Une vraie lumière à attribuer.
#[derive(Clone, Debug)]
struct Light {
    pos: Vec3,
    dir: Vec3,
    color: LinearRgba,
    intensity: f32,
    range: f32,
    score: f32,
}

/// Un halo à attribuer : position, teinte, taille du cœur (m), force (0 à 1), voile ou non.
#[derive(Clone, Debug)]
struct Glow {
    pos: Vec3,
    hue: Hue,
    size: f32,
    power: f32,
    veil: bool,
    score: f32,
}

/// Les sources de l'image, remplies par `gather`.
#[derive(Resource, Default)]
struct Sources {
    lights: Vec<(Id, Light)>,
    glows: Vec<(Id, Glow)>,
}

#[derive(Resource)]
struct Pools {
    point: Pool<Id, Light>,
    spot: Pool<Id, Light>,
    halo: Pool<Id, Glow>,
}

type CarQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static GlobalTransform,
        Option<&'static Model>,
        Option<&'static VehicleInput>,
        Option<&'static LinearVelocity>,
        Option<&'static VehicleHealth>,
        Has<Parked>,
        Has<Police>,
        Has<Alarm>,
    ),
    Or<(With<Vehicle>, With<Police>)>,
>;

/// Rassemble les sources de cette image : lampadaires, puis feux de voiture.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn gather(
    time: Res<Time>,
    ambience: Res<Ambience>,
    fleet: Option<Res<Fleet>>,
    posts: Option<Res<LampPosts>>,
    cam: Single<&GlobalTransform, crate::core::MainCamera>,
    cars: CarQuery,
    mut src: ResMut<Sources>,
) {
    src.lights.clear();
    src.glows.clear();
    let eye = cam.translation();
    let t = time.elapsed_secs();
    let night = ambience.night;
    let on = lights_on(night);
    let day = DAY_GLOW + (1.0 - DAY_GLOW) * night.clamp(0.0, 1.0);

    // Lampadaires au sodium.
    if on > 0.0
        && let Some(posts) = posts
    {
        let sodium = Hue::Sodium.rgb();
        for (i, p) in posts.0.iter().enumerate() {
            let d = p.distance(eye);
            if d > LAMP_CULL {
                continue;
            }
            let id = Id {
                kind: Kind::Lamp,
                owner: i as u64,
            };
            src.lights.push((
                id,
                Light {
                    pos: *p - Vec3::Y * 0.2,
                    dir: Vec3::NEG_Y,
                    color: LinearRgba::rgb(sodium[0], sodium[1], sodium[2]),
                    intensity: LAMP_INTENSITY * on,
                    range: LAMP_RANGE,
                    score: d + LAMP_BIAS,
                },
            ));
            src.glows.push((
                id,
                Glow {
                    pos: *p,
                    hue: Hue::Sodium,
                    size: 0.55,
                    power: on,
                    veil: true,
                    score: d + LAMP_BIAS,
                },
            ));
        }
    }

    let Some(fleet) = fleet else { return };
    for (car, tf, model, input, vel, hp, parked, police, alarm) in &cars {
        let body = match (model, police) {
            (Some(m), _) => SPECS[m.spec].body(),
            (None, true) => fleet::POLICE,
            _ => continue,
        };
        let d = tf.translation().distance(eye);
        if d > CAR_CULL {
            continue;
        }
        let alive = hp.is_none_or(|h| h.hp > 0.0);
        if !alive {
            continue;
        }
        let lamps = *fleet.lamps(body);
        let scene = fleet.scene_transform(body);
        // Repère de la fiche (avant +Z) vers le monde.
        let world = |p: Vec3| tf.transform_point(scene.transform_point(p));
        let fwd = *tf.forward();
        let owner = car.to_bits();
        let to_cam = |p: Vec3| eye - p;
        let vf = vel.map_or(0.0, |v| v.dot(fwd));
        let throttle = input.map_or(0.0, |i| i.throttle);
        let braking = !parked
            && ((throttle < -0.05 && vf > 0.5)
                || input.is_some_and(|i| i.handbrake && vf.abs() > 0.5));
        let reversing = !parked && throttle < -0.05 && vf < 0.3 && vel.is_some();
        let lit = on > 0.0 && !parked;
        let glow = |kind: Kind, p: Vec3, hue: Hue, size: f32, power: f32, out: Vec3| {
            (
                Id { kind, owner },
                Glow {
                    pos: p,
                    hue,
                    size,
                    power: power * facing(out, to_cam(p)),
                    veil: false,
                    score: d,
                },
            )
        };
        let (fwd_out, back_out) = (fwd, -fwd);

        // Phares : un spot et un halo par côté.
        if lit {
            for (side, kind) in [(0, Kind::HeadL), (1, Kind::HeadR)] {
                let p = world(lamps.head[side]);
                src.lights.push((
                    Id { kind, owner },
                    Light {
                        pos: p,
                        dir: (Quat::from_axis_angle(*tf.right(), HEAD_PITCH) * fwd).normalize(),
                        color: LinearRgba::rgb(1.0, 0.95, 0.82),
                        intensity: HEAD_INTENSITY * on,
                        range: HEAD_RANGE,
                        score: d,
                    },
                ));
                src.glows.push(glow(kind, p, Hue::White, 0.32, on, fwd_out));
            }
        }
        // Feux arrière : veilleuse la nuit, stop au freinage (plus grands, plus vifs).
        for (side, kind) in [(0, Kind::TailL), (1, Kind::TailR)] {
            if lit && !braking {
                src.glows.push(glow(
                    kind,
                    world(lamps.tail[side]),
                    Hue::Red,
                    0.22,
                    0.4 * on,
                    back_out,
                ));
            }
        }
        if braking {
            for (side, kind) in [(0, Kind::BrakeL), (1, Kind::BrakeR)] {
                src.glows.push(glow(
                    kind,
                    world(lamps.brake[side]),
                    Hue::Red,
                    0.36,
                    day,
                    back_out,
                ));
            }
            if on > 0.0 {
                let p = world((lamps.brake[0] + lamps.brake[1]) / 2.0);
                src.lights.push((
                    Id {
                        kind: Kind::BrakeLight,
                        owner,
                    },
                    Light {
                        pos: p - fwd * 0.3,
                        dir: back_out,
                        color: LinearRgba::rgb(1.0, 0.03, 0.02),
                        intensity: BRAKE_INTENSITY * on,
                        range: BRAKE_RANGE,
                        score: d,
                    },
                ));
            }
        }
        if reversing {
            for (side, kind) in [(0, Kind::ReverseL), (1, Kind::ReverseR)] {
                src.glows.push(glow(
                    kind,
                    world(lamps.reverse[side]),
                    Hue::White,
                    0.28,
                    day,
                    back_out,
                ));
            }
        }
        // Clignotants : du côté où l'on braque ; les deux (warnings) pendant une alarme.
        let steer = input.map_or(0.0, |i| i.steer);
        let (left, right) = if alarm {
            (true, true)
        } else {
            // Braquage négatif = à gauche, et la gauche de la fiche est +X.
            (steer < -SIGNAL_STEER, steer > SIGNAL_STEER)
        };
        if (left || right) && blink(t + (car.index_u32() % 64) as f32 * 0.137, BLINK_HZ) {
            for (side, on_side) in [(0, left), (1, right)] {
                if !on_side {
                    continue;
                }
                let kinds = [
                    (Kind::SignalFL, Kind::SignalRL),
                    (Kind::SignalFR, Kind::SignalRR),
                ][side];
                src.glows.push(glow(
                    kinds.0,
                    world(lamps.ind_front[side]),
                    Hue::Amber,
                    0.2,
                    day,
                    fwd_out,
                ));
                src.glows.push(glow(
                    kinds.1,
                    world(lamps.ind_rear[side]),
                    Hue::Amber,
                    0.2,
                    day,
                    back_out,
                ));
            }
        }
        // Gyrophare : rouge puis bleu, de jour comme de nuit.
        if police && !parked {
            let red_phase = ((t * SIREN_HZ) as u32).is_multiple_of(2);
            for (side, kind, hue, active) in [
                (0, Kind::SirenR, Hue::Red, red_phase),
                (1, Kind::SirenB, Hue::Blue, !red_phase),
            ] {
                if !active || lamps.siren[side] == Vec3::ZERO {
                    continue;
                }
                let p = world(lamps.siren[side]);
                let c = hue.rgb();
                src.lights.push((
                    Id { kind, owner },
                    Light {
                        pos: p + Vec3::Y * 0.3,
                        dir: Vec3::NEG_Y,
                        color: LinearRgba::rgb(c[0], c[1], c[2]),
                        intensity: SIREN_INTENSITY,
                        range: SIREN_RANGE,
                        score: d * 0.4,
                    },
                ));
                src.glows.push((
                    Id { kind, owner },
                    Glow {
                        pos: p + Vec3::Y * 0.12,
                        hue,
                        size: 0.5,
                        power: 1.0,
                        veil: false,
                        score: d * 0.4,
                    },
                ));
            }
        }
    }
}

/// Réattribue les réserves aux sources les plus proches.
fn update_pools(time: Res<Time>, src: Res<Sources>, mut pools: ResMut<Pools>) {
    let dt = time.delta_secs();
    let lights = |spot: bool, n: usize| {
        let all: Vec<(Id, Light)> = src
            .lights
            .iter()
            .filter(|(id, _)| matches!(id.kind, Kind::HeadL | Kind::HeadR) == spot)
            .cloned()
            .collect();
        nearest(all, n, |(_, l)| l.score)
    };
    let (points, spots) = (lights(false, POINT_POOL), lights(true, SPOT_POOL));
    let halos = nearest(src.glows.clone(), HALO_POOL, |(_, g)| g.score);
    pools.point.update(&points, dt, FADE_SECS);
    pools.spot.update(&spots, dt, FADE_SECS);
    pools.halo.update(&halos, dt, FADE_SECS);
}

// --- Entités de la réserve ------------------------------------------------------------------

#[derive(Component)]
struct PointSlot(usize);
#[derive(Component)]
struct SpotSlot(usize);
/// Faisceau d'un phare, enfant d'un spot.
#[derive(Component)]
struct Beam(usize);
#[derive(Component)]
struct HaloSlot {
    slot: usize,
    layer: usize,
}

/// Traînée de reflet au sol, une par halo de la réserve (P63).
#[derive(Component)]
struct Streak(usize);

#[derive(Resource)]
struct StreakAssets {
    /// Un matériau par teinte.
    mats: [Handle<StandardMaterial>; 5],
}

/// Longueur et largeur (m) de la traînée d'une source à la hauteur `light_h`, vue d'un œil à la
/// hauteur `eye_h` depuis `dist` mètres (horizontaux) : le reflet d'une source sur une route
/// mouillée s'étire du pied de la source vers l'observateur, de `dist * light_h / (eye_h + light_h)`.
fn streak_dims(dist: f32, light_h: f32, eye_h: f32) -> (f32, f32) {
    let len = (dist * light_h / (eye_h.max(0.3) + light_h)).clamp(0.0, STREAK_MAX_LEN);
    (len, STREAK_WIDTH * (0.6 + 0.12 * light_h.min(6.0)))
}

#[derive(Resource)]
struct HaloAssets {
    /// Par teinte puis par couche (cœur, halo, voile).
    mats: [[Handle<StandardMaterial>; 3]; 5],
}

/// Dégradé radial : blanc, opacité décroissante du centre au bord.
fn gradient_image() -> Image {
    const N: usize = 64;
    let mut data = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = (
                (x as f32 + 0.5) / N as f32 * 2.0 - 1.0,
                (y as f32 + 0.5) / N as f32 * 2.0 - 1.0,
            );
            let r = (dx * dx + dy * dy).sqrt().min(1.0);
            let a = (1.0 - r).powf(2.2);
            data.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: N as u32,
            height: N as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Texture du faisceau : opacité maximale au centre de la largeur et près du phare, nulle sur les
/// bords et au bout (`x` = travers, `y` = longueur).
fn beam_image() -> Image {
    const N: usize = 64;
    let mut data = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let across = 1.0 - ((x as f32 + 0.5) / N as f32 * 2.0 - 1.0).abs();
            let along = 1.0 - (y as f32 + 0.5) / N as f32;
            let a = across.powf(1.6) * along.powf(1.3);
            data.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: N as u32,
            height: N as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Faisceau : deux rubans en croix (un vertical, un horizontal), étroits au phare et larges au bout.
fn beam_mesh() -> Mesh {
    let (l, w, n) = (BEAM_LEN, BEAM_HALF_WIDTH, 0.12);
    let mut positions = Vec::new();
    for vertical in [true, false] {
        let at = |u: f32, z: f32| if vertical { [0.0, u, z] } else { [u, 0.0, z] };
        positions.extend([at(-n, 0.0), at(n, 0.0), at(w, -l), at(-w, -l)]);
    }
    let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 8])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, [uv, uv].concat())
    .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]))
}

fn spawn_pools(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    commands.insert_resource(Pools {
        point: Pool::new(POINT_POOL),
        spot: Pool::new(SPOT_POOL),
        halo: Pool::new(HALO_POOL),
    });
    commands.init_resource::<Sources>();
    for i in 0..POINT_POOL {
        commands.spawn((
            Name::new("Lumière ponctuelle"),
            PointSlot(i),
            PointLight {
                intensity: 0.0,
                range: 10.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::default(),
            Visibility::Hidden,
        ));
    }
    let beam = meshes.add(beam_mesh());
    let beam_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 0.95, 0.8, BEAM_ALPHA),
        base_color_texture: Some(images.add(beam_image())),
        fog_enabled: false,
        unlit: true,
        alpha_mode: AlphaMode::Add,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    for i in 0..SPOT_POOL {
        commands
            .spawn((
                Name::new("Spot"),
                SpotSlot(i),
                SpotLight {
                    intensity: 0.0,
                    range: HEAD_RANGE,
                    outer_angle: HEAD_OUTER,
                    inner_angle: HEAD_INNER,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::default(),
                Visibility::Hidden,
            ))
            .with_children(|spot| {
                spot.spawn((
                    Beam(i),
                    Mesh3d(beam.clone()),
                    MeshMaterial3d(beam_mat.clone()),
                    Transform::default(),
                    Visibility::Hidden,
                    NotShadowCaster,
                ));
            });
    }
    // Halos : un quad par couche, une teinte par matériau.
    let tex = images.add(gradient_image());
    let strength = [6.0, 1.3, 0.28]; // HDR : le cœur dépasse 1 et nourrit le bloom
    let mats = HUES.map(|h| {
        let c = h.rgb();
        strength.map(|k| {
            materials.add(StandardMaterial {
                base_color: Color::LinearRgba(LinearRgba::rgb(c[0] * k, c[1] * k, c[2] * k)),
                base_color_texture: Some(tex.clone()),
                unlit: true,
                alpha_mode: AlphaMode::Add,
                ..default()
            })
        })
    });
    let quad = meshes.add(Rectangle::new(1.0, 1.0));
    for slot in 0..HALO_POOL {
        for (layer, mat) in mats[0].iter().enumerate() {
            commands.spawn((
                Name::new("Halo"),
                HaloSlot { slot, layer },
                Mesh3d(quad.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::default(),
                Visibility::Hidden,
                NotShadowCaster,
            ));
        }
    }
    commands.insert_resource(HaloAssets { mats });

    // Traînées : un quad à plat par halo, texture de faisceau (opaque près de la source).
    let streak_tex = images.add(beam_image());
    let streak_mats = HUES.map(|h| {
        let c = h.rgb();
        materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba::rgb(
                c[0] * STREAK_GAIN,
                c[1] * STREAK_GAIN,
                c[2] * STREAK_GAIN,
            )),
            base_color_texture: Some(streak_tex.clone()),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            ..default()
        })
    });
    for slot in 0..HALO_POOL {
        commands.spawn((
            Name::new("Traînée de reflet"),
            Streak(slot),
            Mesh3d(quad.clone()),
            MeshMaterial3d(streak_mats[0].clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
    commands.insert_resource(StreakAssets { mats: streak_mats });
}

/// Lumière de la réserve → entité : position, couleur, intensité × fondu.
fn apply_points(
    pools: Res<Pools>,
    mut lights: Query<(&PointSlot, &mut PointLight, &mut Transform, &mut Visibility)>,
) {
    for (slot, mut light, mut tf, mut vis) in &mut lights {
        let s = &pools.point.slots()[slot.0];
        match (&s.data, s.level > 0.004) {
            (Some(d), true) => {
                light.intensity = d.intensity * smooth(s.level);
                light.color = Color::LinearRgba(d.color);
                light.range = d.range;
                tf.translation = d.pos;
                vis.set_if_neq(Visibility::Visible);
            }
            _ => {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

fn apply_spots(
    pools: Res<Pools>,
    mut lights: Query<(&SpotSlot, &mut SpotLight, &mut Transform, &mut Visibility)>,
) {
    for (slot, mut light, mut tf, mut vis) in &mut lights {
        let s = &pools.spot.slots()[slot.0];
        match (&s.data, s.level > 0.004) {
            (Some(d), true) => {
                light.intensity = d.intensity * smooth(s.level);
                light.color = Color::LinearRgba(d.color);
                tf.translation = d.pos;
                tf.look_to(d.dir, Vec3::Y);
                vis.set_if_neq(Visibility::Visible);
            }
            _ => {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// Faisceaux : visibles sous la pluie, à la mesure de la pluie et du fondu du phare.
fn apply_beams(
    pools: Res<Pools>,
    weather: Res<Weather>,
    mut beams: Query<(&Beam, &mut Transform, &mut Visibility)>,
) {
    for (beam, mut tf, mut vis) in &mut beams {
        let s = &pools.spot.slots()[beam.0];
        let k = weather.rain * smooth(s.level);
        // Seuls les phares ont un faisceau : le spot d'un gyrophare pointe vers le bas, son ruban
        // traverserait l'image.
        let headlight = s.data.as_ref().is_some_and(|d| d.range >= HEAD_RANGE - 1.0);
        if k > 0.03 && headlight {
            tf.scale = Vec3::new(k, k, 1.0);
            vis.set_if_neq(Visibility::Inherited);
        } else {
            vis.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Halos : quads tournés vers la caméra, un peu devant la source. La taille suit la force et le
/// fondu ; elle croît avec la distance, et le voile avec la pluie.
fn apply_halos(
    pools: Res<Pools>,
    assets: Res<HaloAssets>,
    weather: Res<Weather>,
    cam: Single<&GlobalTransform, crate::core::MainCamera>,
    mut halos: Query<(
        &HaloSlot,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let (eye, rot) = (cam.translation(), cam.rotation());
    for (h, mut tf, mut vis, mut mat) in &mut halos {
        let s = &pools.halo.slots()[h.slot];
        let Some(g) = s.data.as_ref().filter(|_| s.level > 0.004) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        if h.layer == 2 && !g.veil {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let d = g.pos.distance(eye);
        let strength = g.power * smooth(s.level);
        if strength < 0.01 {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let grow = 1.0 + d * GLOW_DIST_GROWTH;
        let base = g.size * [1.0, 5.0, 16.0][h.layer] * grow;
        let size = match h.layer {
            2 => base * (1.0 + VEIL_RAIN_GROWTH * weather.rain) * strength,
            _ => base * strength.sqrt(),
        };
        let hue = HUES.iter().position(|x| *x == g.hue).unwrap_or(0);
        let want = &assets.mats[hue][h.layer];
        if mat.0 != *want {
            mat.0 = want.clone();
        }
        tf.translation = g.pos + (eye - g.pos).normalize_or_zero() * 0.12;
        tf.rotation = rot;
        tf.scale = Vec3::splat(size);
        vis.set_if_neq(Visibility::Visible);
    }
}

/// Traînées de reflet sous chaque source quand le sol est mouillé : quads à plat, étirés du pied de
/// la source vers la caméra. Plus le sol est mouillé, plus elles sont larges et longues.
fn apply_streaks(
    pools: Res<Pools>,
    assets: Res<StreakAssets>,
    weather: Res<Weather>,
    cam: Single<&GlobalTransform, crate::core::MainCamera>,
    mut streaks: Query<(
        &Streak,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let eye = cam.translation();
    let wet = smooth(weather.wet.clamp(0.0, 1.0));
    for (st, mut tf, mut vis, mut mat) in &mut streaks {
        let s = &pools.halo.slots()[st.0];
        let Some(g) = s
            .data
            .as_ref()
            .filter(|g| s.level > 0.004 && g.pos.y > 0.2 && wet > 0.02)
        else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let foot = Vec3::new(g.pos.x, STREAK_Y, g.pos.z);
        let to_eye = Vec3::new(eye.x - foot.x, 0.0, eye.z - foot.z);
        let dist = to_eye.length();
        let strength = g.power * smooth(s.level) * wet * (1.0 - dist / STREAK_FADE).clamp(0.0, 1.0);
        if dist < 2.0 || strength < 0.03 {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let (len, width) = streak_dims(dist, g.pos.y, eye.y);
        let (len, width) = (
            len * (0.5 + 0.5 * strength.min(1.0)),
            width * strength.min(1.0).sqrt(),
        );
        if len < 0.2 {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let d = to_eye / dist;
        // Axes locaux : +Y vers la source (bout opaque de la texture), +Z vers le haut (face visible).
        let y = -d;
        let z = Vec3::Y;
        let x = y.cross(z);
        tf.rotation = Quat::from_mat3(&Mat3::from_cols(x, y, z));
        tf.translation = foot + d * (len / 2.0);
        tf.scale = Vec3::new(width, len, 1.0);
        let hue = HUES.iter().position(|h| *h == g.hue).unwrap_or(0);
        if mat.0 != assets.mats[hue] {
            mat.0 = assets.mats[hue].clone();
        }
        vis.set_if_neq(Visibility::Visible);
    }
}

/// Adoucit le fondu (démarrage et fin en douceur).
fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn_pools).add_systems(
        Update,
        (
            gather,
            update_pools,
            (
                apply_points,
                apply_spots,
                apply_beams,
                apply_halos,
                apply_streaks,
            ),
        )
            .chain()
            .after(super::apply_sky),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn level_of(p: &Pool<u32, ()>, id: u32) -> Option<f32> {
        p.slots().iter().find(|s| s.id == Some(id)).map(|s| s.level)
    }

    /// La traînée d'un reflet s'étire vers l'observateur, plus pour une source haute et lointaine.
    #[test]
    fn streak_stretches_with_height_and_distance() {
        let (near, _) = streak_dims(10.0, 6.0, 1.7);
        let (far, _) = streak_dims(40.0, 6.0, 1.7);
        let (low, _) = streak_dims(10.0, 0.7, 1.7);
        assert!(far > near && near > low, "{low} < {near} < {far}");
        // Borne : jamais plus de STREAK_MAX_LEN.
        assert!(streak_dims(500.0, 8.0, 1.7).0 <= STREAK_MAX_LEN);
        // Valeur géométrique : 10 × 6 / (1,7 + 6).
        assert!((near - 60.0 / 7.7).abs() < 1e-4);
    }

    /// Une source nouvelle démarre à 0 et monte progressivement : aucune ne s'allume d'un coup.
    #[test]
    fn new_source_fades_in() {
        let mut p = Pool::<u32, ()>::new(4);
        p.update(&[(7, ())], DT, 0.35);
        assert_eq!(level_of(&p, 7), Some(0.0));
        p.update(&[(7, ())], DT, 0.35);
        let l = level_of(&p, 7).unwrap();
        assert!(l > 0.0 && l < 0.1, "{l}");
        for _ in 0..30 {
            p.update(&[(7, ())], DT, 0.35);
        }
        assert_eq!(level_of(&p, 7), Some(1.0));
    }

    /// Une source qui n'est plus voulue s'éteint doucement, puis libère sa place.
    #[test]
    fn dropped_source_fades_out_then_frees_its_slot() {
        let mut p = Pool::<u32, ()>::new(2);
        for _ in 0..40 {
            p.update(&[(1, ())], DT, 0.35);
        }
        p.update(&[], DT, 0.35);
        let l = level_of(&p, 1).unwrap();
        assert!(l > 0.9 && l < 1.0, "{l}");
        for _ in 0..40 {
            p.update(&[], DT, 0.35);
        }
        assert_eq!(level_of(&p, 1), None);
    }

    /// Les sources en place gardent leur place : pas de saut d'une source à l'autre.
    #[test]
    fn sources_keep_their_slots() {
        let mut p = Pool::<u32, ()>::new(3);
        p.update(&[(1, ()), (2, ())], DT, 0.35);
        let first: Vec<_> = p.slots().iter().map(|s| s.id).collect();
        p.update(&[(2, ()), (1, ())], DT, 0.35);
        let second: Vec<_> = p.slots().iter().map(|s| s.id).collect();
        assert_eq!(first, second);
    }

    /// Quand tout est occupé, une nouvelle source attend qu'une place se libère.
    #[test]
    fn full_pool_makes_newcomers_wait() {
        let mut p = Pool::<u32, ()>::new(1);
        for _ in 0..40 {
            p.update(&[(1, ())], DT, 0.35);
        }
        p.update(&[(2, ())], DT, 0.35);
        assert_eq!(level_of(&p, 2), None, "pas de place tant que 1 s'éteint");
        for _ in 0..90 {
            p.update(&[(2, ())], DT, 0.35);
        }
        assert_eq!(level_of(&p, 2), Some(1.0));
    }

    #[test]
    fn nearest_keeps_the_best_scores_in_order() {
        let got = nearest(vec![5.0, 1.0, 9.0, 3.0, 7.0], 3, |x| *x);
        assert_eq!(got, vec![1.0, 3.0, 5.0]);
        assert_eq!(nearest(vec![2.0], 5, |x| *x), vec![2.0]);
    }

    #[test]
    fn lamps_ramp_up_with_the_night() {
        assert_eq!(lights_on(0.0), 0.0);
        assert_eq!(lights_on(LIGHTS_ON_FROM), 0.0);
        assert!((lights_on(LIGHTS_ON_FROM + LIGHTS_RAMP / 2.0) - 0.5).abs() < 1e-5);
        assert_eq!(lights_on(1.0), 1.0);
    }

    #[test]
    fn blink_alternates_every_half_period() {
        assert!(blink(0.0, 2.0) && !blink(0.3, 2.0) && blink(0.5, 2.0));
    }

    #[test]
    fn a_lamp_is_seen_head_on_not_from_behind() {
        let out = Vec3::NEG_Z;
        assert_eq!(facing(out, Vec3::new(0.0, 0.0, -10.0)), 1.0);
        assert_eq!(facing(out, Vec3::new(0.0, 0.0, 10.0)), 0.0);
        assert_eq!(facing(out, Vec3::new(10.0, 0.0, 0.0)), 0.0);
    }

    /// De nuit : un lampadaire, les phares et le feu stop d'une voiture qui freine, le gyrophare
    /// d'une police. Les feux stop se voient depuis l'arrière, pas depuis l'avant.
    #[test]
    fn night_sources_cover_lamps_cars_and_sirens() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<crate::vehicle::skin::CarSkin>>()
            .init_resource::<Assets<Image>>()
            .insert_resource(Ambience { night: 1.0 })
            .init_resource::<Sources>()
            .insert_resource(LampPosts(vec![Vec3::new(0.0, 6.0, -20.0)]))
            .add_systems(Startup, crate::vehicle::fleet::setup_fleet)
            .add_systems(Update, gather);
        let at = |x: f32, z: f32| GlobalTransform::from(Transform::from_xyz(x, 0.7, z));
        app.world_mut().spawn((Camera3d::default(), at(0.0, 0.0)));
        // Voiture qui freine : elle roule vers -Z (son avant) et le joueur recule la commande.
        app.world_mut().spawn((
            Vehicle {
                kind: crate::core::VehicleKind::Sedan,
                value: 0,
            },
            Model { spec: 2, paint: 0 },
            VehicleInput {
                throttle: -1.0,
                ..default()
            },
            LinearVelocity(Vec3::new(0.0, 0.0, -5.0)),
            VehicleHealth::default(),
            at(0.0, -10.0),
        ));
        app.world_mut().spawn((Police, at(8.0, -12.0)));
        app.update();
        let src = app.world().resource::<Sources>();
        let has_light = |k: Kind| src.lights.iter().any(|(id, _)| id.kind == k);
        let glow = |k: Kind| {
            src.glows
                .iter()
                .find(|(id, _)| id.kind == k)
                .map(|(_, g)| g.power)
        };
        assert!(has_light(Kind::Lamp) && has_light(Kind::HeadL) && has_light(Kind::HeadR));
        assert!(has_light(Kind::BrakeLight));
        assert!(
            has_light(Kind::SirenR) != has_light(Kind::SirenB),
            "un seul feu à la fois"
        );
        assert!(
            glow(Kind::BrakeL).is_some_and(|p| p > 0.5),
            "stop vu de l'arrière"
        );
        assert!(
            glow(Kind::HeadL).is_some_and(|p| p == 0.0),
            "phares vus de dos : invisibles"
        );
    }

    /// De jour : ni lampadaire ni phare, mais le gyrophare brille.
    #[test]
    fn day_keeps_only_the_siren() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<crate::vehicle::skin::CarSkin>>()
            .init_resource::<Assets<Image>>()
            .insert_resource(Ambience { night: 0.0 })
            .init_resource::<Sources>()
            .insert_resource(LampPosts(vec![Vec3::new(0.0, 6.0, -20.0)]))
            .add_systems(Startup, crate::vehicle::fleet::setup_fleet)
            .add_systems(Update, gather);
        let at = |x: f32, z: f32| GlobalTransform::from(Transform::from_xyz(x, 0.7, z));
        app.world_mut().spawn((Camera3d::default(), at(0.0, 0.0)));
        app.world_mut().spawn((Police, at(8.0, -12.0)));
        app.update();
        let src = app.world().resource::<Sources>();
        assert!(
            src.lights
                .iter()
                .all(|(id, _)| matches!(id.kind, Kind::SirenR | Kind::SirenB))
        );
        assert_eq!(src.lights.len(), 1);
    }

    #[test]
    fn pools_have_the_planned_size() {
        assert_eq!((POINT_POOL, SPOT_POOL), (24, 32));
    }
}
