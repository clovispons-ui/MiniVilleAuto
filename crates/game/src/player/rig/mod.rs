//! Personnages générés par le code : squelette, corps, vêtements et animation.
//!
//! `skeleton` (os), `look` (apparence), `mesh` (géométrie habillée) et `pose` (animation) sont
//! purs. Ce fichier les relie à Bevy : il fabrique le mesh lié aux os (« skinning »), pose les
//! entités et, à chaque image, mesure le déplacement réel du personnage pour faire avancer ses pas
//! d'autant. C'est ce qui empêche les pieds de glisser, quelle que soit la vitesse.

pub mod look;
mod mesh;
pub mod pose;
pub mod showroom;
pub mod skeleton;

use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::DynamicSkinnedMeshBounds;
use bevy::ecs::system::SystemParam;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use look::Look;
use pose::{Act, Pose, PoseInput};
use skeleton::{JOINTS, NAMES, PARENT, Skeleton, j};

// --- Réglages ---
/// Vivacité (1/s) de la vitesse lissée et du passage marche ↔ arrêt.
const SPEED_RATE: f32 = 12.0;
const MOVING_RATE: f32 = 9.0;
/// Au-delà (m/s), ce n'est pas une course mais un déplacement instantané : les pas sont ignorés.
const TELEPORT_SPEED: f32 = 14.0;
/// Rotation sur place (rad/s) à partir de laquelle le personnage piétine, et cadence associée.
const PIVOT_RATE: f32 = 1.0;
const PIVOT_CADENCE: f32 = 0.9;
/// Le recul et le coup reçu s'effacent à ces vitesses (1/s).
const RECOIL_DECAY: f32 = 9.0;
const FLINCH_DECAY: f32 = 4.5;
/// Distance à la caméra (m) → images entre deux calculs de pose ; hors champ, `HIDDEN_STEP`.
const DETAIL: [(f32, u32); 3] = [(20.0, 1), (40.0, 2), (70.0, 3)];
const FAR_STEP: u32 = 5;
const HIDDEN_STEP: u32 = 8;
/// Silhouette allégée au-delà de cette distance (m) ; retour au corps complet `FAR_BODY_BACK` m
/// plus près, pour ne pas alterner à la limite.
const FAR_BODY: f32 = 30.0;
const FAR_BODY_BACK: f32 = 3.0;
/// Côté des cases où les sommets se fondent (m) : environ deux pixels à `FAR_BODY`.
const FAR_CELL: f32 = 0.05;
/// Prise de l'arme par rapport au poignet droit (m) : dans la paume.
const GRIP: Vec3 = Vec3::new(0.018, -0.085, 0.012);

/// Un personnage : posé sur la racine du modèle (pieds à l'origine, regard vers +Z).
#[derive(Component)]
pub struct Humanoid {
    /// Ce que fait le personnage en plus de se déplacer : écrit par le jeu.
    pub act: Act,
    /// Hauteur de la visée (rad, vers le haut).
    pub aim_pitch: f32,
    /// En l'air (0 à 1) et volant (−1 à 1).
    pub airborne: f32,
    pub steer: f32,
    look: Look,
    skeleton: Skeleton,
    joints: [Entity; JOINTS],
    skin: Entity,
    /// Corps complet et corps allégé, et lequel est affiché.
    bodies: Bodies,
    far: bool,
    hand: Entity,
    seed: f32,
    recoil: f32,
    /// Coup reçu, dans le repère du monde (plan XZ).
    flinch: Vec2,
    // État de l'animation.
    phase: f32,
    velocity: Vec2,
    moving: f32,
    last: Option<(Vec3, f32)>,
    clock: f32,
    /// Âge du personnage (s) : respiration et gestes.
    age: f32,
    playing: Act,
    act_time: f32,
    from: Option<Pose>,
    shown: Pose,
}

impl Humanoid {
    /// Recul de l'arme, de 0 à 1 (retombe tout seul).
    pub fn kick(&mut self, amount: f32) {
        self.recoil = self.recoil.max(amount);
    }

    /// Coup reçu, poussé dans la direction `dir` (monde, plan XZ).
    pub fn hit(&mut self, dir: Vec2) {
        self.flinch = dir.normalize_or(Vec2::Y);
    }

    /// Emplacement de l'arme, dans la main droite.
    pub fn hand(&self) -> Entity {
        self.hand
    }

    pub fn look(&self) -> &Look {
        &self.look
    }
}

/// Une articulation (os) d'un personnage.
#[derive(Component)]
pub struct Joint;

/// Les deux maillages d'un personnage : de près et de loin.
#[derive(Clone)]
struct Bodies {
    near: Handle<Mesh>,
    far: Handle<Mesh>,
}

impl Bodies {
    fn pick(&self, far: bool) -> Handle<Mesh> {
        if far { &self.far } else { &self.near }.clone()
    }
}

struct Body {
    look: Look,
    meshes: Bodies,
    bind: Handle<SkinnedMeshInverseBindposes>,
}

/// Corps déjà fabriqués (partagés entre personnages identiques) et matériau commun.
#[derive(Resource, Default)]
pub struct RigCache {
    bodies: Vec<Body>,
    material: Option<Handle<StandardMaterial>>,
}

/// Tout ce qu'il faut pour créer ou rhabiller un personnage.
#[derive(SystemParam)]
pub struct RigFactory<'w> {
    pub meshes: ResMut<'w, Assets<Mesh>>,
    pub materials: ResMut<'w, Assets<StandardMaterial>>,
    bind: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    cache: ResMut<'w, RigCache>,
}

impl RigFactory<'_> {
    fn body(
        &mut self,
        look: &Look,
        skeleton: &Skeleton,
    ) -> (Bodies, Handle<SkinnedMeshInverseBindposes>) {
        if let Some(b) = self.cache.bodies.iter().find(|b| b.look == *look) {
            return (b.meshes.clone(), b.bind.clone());
        }
        let body = mesh::sculpt(look, skeleton);
        let light = mesh::simplify(&body, FAR_CELL);
        let meshes = Bodies {
            near: self.meshes.add(skinned_mesh(body)),
            far: self.meshes.add(skinned_mesh(light)),
        };
        let bind = self.bind.add(SkinnedMeshInverseBindposes::from(
            skeleton
                .model_rest()
                .iter()
                .map(|p| Mat4::from_translation(-*p))
                .collect::<Vec<_>>(),
        ));
        self.cache.bodies.push(Body {
            look: *look,
            meshes: meshes.clone(),
            bind: bind.clone(),
        });
        (meshes, bind)
    }

    fn material(&mut self) -> Handle<StandardMaterial> {
        self.cache
            .material
            .get_or_insert_with(|| {
                self.materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    perceptual_roughness: 0.82,
                    reflectance: 0.28,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })
            })
            .clone()
    }

    /// Crée un personnage et renvoie sa racine (à placer avec `transform`, pieds à l'origine).
    pub fn spawn(
        &mut self,
        commands: &mut Commands,
        look: Look,
        seed: f32,
        transform: Transform,
    ) -> Entity {
        let skeleton = Skeleton::new(look.build);
        let (bodies, bind) = self.body(&look, &skeleton);
        let material = self.material();
        let root = commands
            .spawn((Name::new("Personnage"), transform, Visibility::Inherited))
            .id();
        let mut joints = [Entity::PLACEHOLDER; JOINTS];
        for i in 0..JOINTS {
            joints[i] = commands
                .spawn((
                    Name::new(NAMES[i]),
                    Joint,
                    Transform::from_translation(skeleton.rest[i]),
                    Visibility::Inherited,
                    ChildOf(PARENT[i].map_or(root, |p| joints[p])),
                ))
                .id();
        }
        let hand = commands
            .spawn((
                Name::new("hand_r"),
                Transform::from_translation(GRIP * (look.build.stature / 1.8)),
                Visibility::Inherited,
                ChildOf(joints[j::HAND_R]),
            ))
            .id();
        let skin = commands
            .spawn((
                Name::new("Corps"),
                Mesh3d(bodies.pick(false)),
                MeshMaterial3d(material),
                SkinnedMesh {
                    inverse_bindposes: bind,
                    joints: joints.to_vec(),
                },
                DynamicSkinnedMeshBounds,
                ChildOf(root),
            ))
            .id();
        let shown = Pose::rest(&skeleton);
        commands.entity(root).insert(Humanoid {
            act: Act::Free,
            aim_pitch: 0.0,
            airborne: 0.0,
            steer: 0.0,
            look,
            skeleton,
            joints,
            skin,
            bodies,
            far: false,
            hand,
            seed,
            recoil: 0.0,
            flinch: Vec2::ZERO,
            phase: seed.fract(),
            velocity: Vec2::ZERO,
            moving: 0.0,
            last: None,
            clock: 0.0,
            age: 0.0,
            playing: Act::Free,
            act_time: 0.0,
            from: None,
            shown,
        });
        root
    }

    /// Change de tenue (même carrure : les os ne bougent pas).
    pub fn dress(&mut self, commands: &mut Commands, person: &mut Humanoid, look: Look) {
        if person.look == look {
            return;
        }
        let look = Look {
            build: person.look.build,
            ..look
        };
        let (bodies, _) = self.body(&look, &person.skeleton);
        commands
            .entity(person.skin)
            .insert(Mesh3d(bodies.pick(person.far)));
        person.bodies = bodies;
        person.look = look;
    }
}

fn skinned_mesh(g: mesh::BodyGeometry) -> Mesh {
    let mut m = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, g.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, g.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, g.colors)
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_JOINT_INDEX,
        VertexAttributeValues::Uint16x4(g.joints),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, g.weights)
    .with_inserted_indices(Indices::U32(g.indices));
    if let Err(e) = m.generate_skinned_mesh_bounds() {
        warn!("boîte englobante d'un personnage impossible à calculer : {e}");
    }
    crate::map::compact(&mut m);
    m
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<RigCache>()
        .add_systems(PostUpdate, animate.before(TransformSystems::Propagate));
}

/// Écart d'angle ramené dans [−π, π].
fn turn(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// Faut-il la silhouette allégée à cette distance ? `far` : elle l'est déjà.
fn wants_far(distance: f32, far: bool) -> bool {
    distance > FAR_BODY - if far { FAR_BODY_BACK } else { 0.0 }
}

/// Images entre deux calculs de pose à cette distance de la caméra.
fn update_step(distance: f32) -> u32 {
    DETAIL
        .iter()
        .find(|(limit, _)| distance < *limit)
        .map_or(FAR_STEP, |&(_, step)| step)
}

/// Fait avancer les pas selon le déplacement réel, calcule la pose et l'écrit dans les os.
fn animate(
    time: Res<Time>,
    camera: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
    mut people: Query<(Entity, &mut Humanoid, &GlobalTransform)>,
    seen: Query<&ViewVisibility>,
    mut skins: Query<&mut Mesh3d>,
    mut joints: Query<&mut Transform, With<Joint>>,
    mut frame: Local<u32>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    *frame = frame.wrapping_add(1);
    // Dans la lunette, un passant lointain paraît proche : il garde son corps complet.
    let eye = camera
        .iter()
        .next()
        .map(|(tf, lens)| (tf.translation(), crate::map::camera_zoom(lens)));
    for (entity, mut person, global) in &mut people {
        let person = &mut *person;
        person.clock += dt;
        let at = global.translation();
        let distance = eye.map_or(0.0, |(e, zoom)| e.distance(at) * zoom);
        let mut step = update_step(distance);
        let far = wants_far(distance, person.far);
        if far != person.far
            && let Ok(mut skin) = skins.get_mut(person.skin)
        {
            skin.0 = person.bodies.pick(far);
            person.far = far;
        }
        if !seen.get(person.skin).is_ok_and(|v| v.get()) {
            step = step.max(HIDDEN_STEP);
        }
        // Une action qui commence se voit tout de suite, même de loin.
        let due = (*frame).wrapping_add(entity.index_u32()) % step == 0;
        if !due && person.act == person.playing {
            continue;
        }
        let elapsed = std::mem::take(&mut person.clock);
        advance(person, global, elapsed);
        let shown = &person.shown;
        let local = shown.local();
        for (i, (&joint, rotation)) in person.joints.iter().zip(local).enumerate() {
            let Ok(mut tf) = joints.get_mut(joint) else {
                continue;
            };
            tf.rotation = rotation;
            if i == j::PELVIS {
                tf.translation = shown.pelvis;
            }
        }
    }
}

/// Met à jour les pas et la pose de `person` après `dt` secondes.
fn advance(person: &mut Humanoid, global: &GlobalTransform, dt: f32) {
    let (scale, rotation, at) = global.to_scale_rotation_translation();
    let scale = scale.y.max(0.05);
    let forward = rotation * Vec3::Z;
    let heading = forward.x.atan2(forward.z);
    let stature = person.skeleton.build.stature;

    // Déplacement réel depuis le dernier calcul, dans le repère du modèle.
    let (mut moved, mut spin) = (Vec2::ZERO, 0.0);
    if let Some((from, old_heading)) = person.last {
        let local = rotation.inverse() * (at - from) / scale;
        moved = Vec2::new(local.x, local.z);
        spin = turn(old_heading, heading) / dt;
        if moved.length() > TELEPORT_SPEED * dt.max(0.02) || person.act == Act::Drive {
            moved = Vec2::ZERO;
            spin = 0.0;
        }
    }
    person.last = Some((at, heading));
    let raw = moved / dt;
    person.velocity += (raw - person.velocity) * (1.0 - (-SPEED_RATE * dt).exp());
    let speed = person.velocity.length();
    let pivot = speed < 0.3 && spin.abs() > PIVOT_RATE;
    let target = if pivot {
        0.5
    } else {
        ((speed - pose::STILL) / 0.35).clamp(0.0, 1.0)
    };
    person.moving += (target - person.moving) * (1.0 - (-MOVING_RATE * dt).exp());
    let walking = speed.max(0.3);
    person.phase = (person.phase
        + if pivot {
            PIVOT_CADENCE * dt
        } else {
            moved.length() / pose::stride(walking, stature)
        })
    .fract();

    // Changement d'action : fondu depuis la pose affichée.
    if person.act != person.playing {
        person.from = Some(person.shown.clone());
        person.playing = person.act;
        person.act_time = 0.0;
    } else {
        person.act_time += dt;
    }
    person.age += dt;
    person.recoil *= (-RECOIL_DECAY * dt).exp();
    person.flinch *= (-FLINCH_DECAY * dt).exp();
    let push = rotation.inverse() * Vec3::new(person.flinch.x, 0.0, person.flinch.y);
    let input = PoseInput {
        phase: person.phase,
        speed: if pivot { 0.35 } else { speed },
        dir: if pivot {
            Vec2::Y
        } else {
            person.velocity.normalize_or(Vec2::Y)
        },
        moving: person.moving,
        time: person.age,
        seed: person.seed,
        act: person.act,
        act_time: person.act_time,
        aim_pitch: person.aim_pitch,
        recoil: person.recoil,
        flinch: Vec2::new(push.x, push.z),
        airborne: person.airborne,
        steer: person.steer,
    };
    let goal = pose::evaluate(&person.skeleton, &input);
    let fade = person.act_time / person.playing.blend_secs();
    person.shown = match &person.from {
        Some(from) if fade < 1.0 => from.blend(&goal, fade * fade * (3.0 - 2.0 * fade)),
        _ => {
            person.from = None;
            goal
        }
    };
}
