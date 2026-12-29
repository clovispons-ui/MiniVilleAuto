//! Personnages : squelette, corps, vêtements et animation.
//!
//! Le corps est un modèle importé (`avatar`) quand le catalogue en a un pour ce rôle, sinon il est
//! généré par le code (`mesh`). Les deux ont le même squelette et les mêmes animations.
//!
//! `skeleton` (os), `look` (apparence), `mesh` (géométrie habillée) et `pose` (animation) sont
//! purs. Ce fichier les relie à Bevy : il fabrique le mesh lié aux os (« skinning »), pose les
//! entités et, à chaque image, mesure le déplacement réel du personnage pour faire avancer ses pas
//! d'autant. C'est ce qui empêche les pieds de glisser, quelle que soit la vitesse.

mod avatar;
pub mod look;
mod mesh;
pub mod pose;
pub mod showroom;
pub mod skeleton;

use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::DynamicSkinnedMeshBounds;
use bevy::ecs::system::SystemParam;
use bevy::image::{ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use avatar::Avatar;
use look::Look;
use pose::{Act, Pose, PoseInput};
use skeleton::{JOINTS, NAMES, PARENT, Skeleton, j};

use crate::map::{FineKind, FineLooks};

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
/// Modèles importés : transparence sous laquelle une mèche disparaît, et netteté des textures vues
/// de biais.
const HAIR_CUTOFF: f32 = 0.4;
const ANISOTROPY: u16 = 8;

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
    /// Accroupi (0 à 1).
    pub crouch: f32,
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

    /// L'os de la tête, pour ce qui se porte dessus.
    pub fn head(&self) -> Entity {
        self.joints[j::HEAD]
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

/// Ce qui habille un squelette : maillages, matrices des os, matériau.
#[derive(Clone)]
struct Body {
    meshes: Bodies,
    bind: Handle<SkinnedMeshInverseBindposes>,
    material: Handle<StandardMaterial>,
}

/// Corps déjà fabriqués (partagés entre personnages identiques) et matériaux.
#[derive(Resource, Default)]
pub struct RigCache {
    /// Catalogue des modèles importés (vide : tout le monde est généré par le code).
    people: Vec<Avatar>,
    /// Corps importés, par rang dans le catalogue et taille (mm).
    avatars: Vec<((usize, u32), Body)>,
    bodies: Vec<(Look, Body)>,
    material: Option<Handle<StandardMaterial>>,
    /// Matériaux à inscrire pour la qualité Cinéma.
    looks: Vec<(Handle<StandardMaterial>, FineKind)>,
}

impl RigCache {
    /// Lit le catalogue des modèles importés ; `--old-people` garde les personnages d'avant.
    fn with_people() -> Self {
        let path = crate::map::asset_file(&format!("{}/people.json", avatar::DIR));
        let people = if std::env::args().any(|a| a == "--old-people") {
            Vec::new()
        } else {
            std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| avatar::parse(&text).map_err(|e| e.to_string()))
                .unwrap_or_else(|e| {
                    warn!("catalogue des personnages ({}) : {e}", path.display());
                    Vec::new()
                })
        };
        Self {
            people,
            ..default()
        }
    }
}

/// Tout ce qu'il faut pour créer ou rhabiller un personnage.
#[derive(SystemParam)]
pub struct RigFactory<'w> {
    pub meshes: ResMut<'w, Assets<Mesh>>,
    pub materials: ResMut<'w, Assets<StandardMaterial>>,
    bind: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    cache: ResMut<'w, RigCache>,
    assets: Option<Res<'w, AssetServer>>,
}

/// Texture d'un personnage importé ; `srgb` : couleur, sinon données.
fn avatar_texture(assets: &AssetServer, id: &str, name: &str, srgb: bool) -> Handle<Image> {
    assets
        .load_builder()
        .with_settings(move |s: &mut ImageLoaderSettings| {
            s.is_srgb = srgb;
            let mut sampler = ImageSamplerDescriptor::linear();
            sampler.set_anisotropic_filter(ANISOTROPY);
            s.sampler = ImageSampler::Descriptor(sampler);
        })
        .load(format!("{}/{id}_{name}.ktx2", avatar::DIR))
}

impl RigFactory<'_> {
    /// Squelette et corps de `look` : modèle importé si possible, sinon généré.
    fn body(&mut self, look: &Look) -> (Skeleton, Body) {
        if let Some(assets) = self.assets.as_deref()
            && let Some(i) = avatar::cast(&self.cache.people, look)
        {
            let person = &self.cache.people[i];
            let skeleton = person.skeleton(&look.build);
            let key = (i, (skeleton.build.stature * 1000.0).round() as u32);
            if let Some((_, body)) = self.cache.avatars.iter().find(|(k, _)| *k == key) {
                return (skeleton, body.clone());
            }
            let bind = self.bind.add(SkinnedMeshInverseBindposes::from(
                person.inverse_bind(&look.build),
            ));
            // Autre taille du même modèle : seules les matrices changent.
            let same = self.cache.avatars.iter().find(|((k, _), _)| *k == i);
            let body = if let Some((_, b)) = same {
                Body { bind, ..b.clone() }
            } else {
                let id = &person.id;
                let material = self.materials.add(StandardMaterial {
                    base_color_texture: Some(avatar_texture(assets, id, "color", true)),
                    normal_map_texture: Some(avatar_texture(assets, id, "normal", false)),
                    metallic_roughness_texture: Some(avatar_texture(assets, id, "surface", false)),
                    perceptual_roughness: 1.0,
                    metallic: 0.0,
                    reflectance: 0.35,
                    // Mèches de cheveux et franges découpées dans la texture.
                    alpha_mode: AlphaMode::Mask(HAIR_CUTOFF),
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                });
                let mesh = GltfAssetLabel::Primitive {
                    mesh: 0,
                    primitive: 0,
                }
                .from_asset(format!("{}/{id}.glb", avatar::DIR));
                // Pas encore de silhouette allégée pour les modèles importés.
                let near = assets.load(mesh);
                Body {
                    meshes: Bodies {
                        far: near.clone(),
                        near,
                    },
                    bind,
                    material,
                }
            };
            if !self.cache.looks.iter().any(|(m, _)| *m == body.material) {
                self.cache
                    .looks
                    .push((body.material.clone(), FineKind::Avatar));
            }
            self.cache.avatars.push((key, body.clone()));
            return (skeleton, body);
        }
        let skeleton = Skeleton::new(look.build);
        if let Some((_, b)) = self.cache.bodies.iter().find(|(l, _)| l == look) {
            return (skeleton, b.clone());
        }
        let body = mesh::sculpt(look, &skeleton);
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
        let body = Body {
            meshes,
            bind,
            material: self.material(),
        };
        self.cache.bodies.push((*look, body.clone()));
        (skeleton, body)
    }

    /// Matériau commun des personnages générés.
    fn material(&mut self) -> Handle<StandardMaterial> {
        if let Some(m) = &self.cache.material {
            return m.clone();
        }
        let m = self.materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.82,
            reflectance: 0.28,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        self.cache.material = Some(m.clone());
        self.cache.looks.push((m.clone(), FineKind::Person));
        m
    }

    /// Crée un personnage et renvoie sa racine (à placer avec `transform`, pieds à l'origine).
    pub fn spawn(
        &mut self,
        commands: &mut Commands,
        look: Look,
        seed: f32,
        transform: Transform,
    ) -> Entity {
        let (skeleton, body) = self.body(&look);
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
                Transform::from_translation(GRIP * (skeleton.build.stature / 1.8)),
                Visibility::Inherited,
                ChildOf(joints[j::HAND_R]),
            ))
            .id();
        let skin = commands
            .spawn((
                Name::new("Corps"),
                Mesh3d(body.meshes.pick(false)),
                MeshMaterial3d(body.material),
                SkinnedMesh {
                    inverse_bindposes: body.bind,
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
            crouch: 0.0,
            steer: 0.0,
            look,
            skeleton,
            joints,
            skin,
            bodies: body.meshes,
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

    /// Change de tenue, à carrure égale.
    pub fn dress(&mut self, commands: &mut Commands, person: &mut Humanoid, look: Look) {
        if person.look == look {
            return;
        }
        let look = Look {
            build: person.look.build,
            ..look
        };
        let (skeleton, body) = self.body(&look);
        commands.entity(person.skin).insert((
            Mesh3d(body.meshes.pick(person.far)),
            MeshMaterial3d(body.material),
            SkinnedMesh {
                inverse_bindposes: body.bind,
                joints: person.joints.to_vec(),
            },
        ));
        // Un autre modèle peut avoir d'autres proportions : les os se replacent.
        if skeleton.rest != person.skeleton.rest {
            for (joint, rest) in person.joints.iter().zip(skeleton.rest) {
                commands
                    .entity(*joint)
                    .insert(Transform::from_translation(rest));
            }
        }
        person.skeleton = skeleton;
        person.bodies = body.meshes;
        person.look = look;
    }
}

fn skinned_mesh(g: mesh::BodyGeometry) -> Mesh {
    // Position de repos dans les UV : le shader de Cinéma y accroche plis, trame et pores, qui
    // suivent ainsi le corps au lieu de glisser dessus.
    let rest_xy: Vec<_> = g.positions.iter().map(|p| [p[0], p[1]]).collect();
    let rest_z: Vec<_> = g.positions.iter().map(|p| [p[2], 0.0]).collect();
    let mut m = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, g.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, g.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, rest_xy)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, rest_z)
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
    app.insert_resource(RigCache::with_people())
        .add_systems(PostUpdate, animate.before(TransformSystems::Propagate))
        .add_systems(Update, refine_skin.run_if(resource_changed::<RigCache>));
}

/// Inscrit les matériaux des personnages : en Cinéma, ils gagnent peau, tissu et contre-jour.
fn refine_skin(cache: Res<RigCache>, looks: Option<ResMut<FineLooks>>, mut done: Local<usize>) {
    let Some(mut looks) = looks else {
        return;
    };
    if *done < cache.looks.len() {
        for (material, kind) in &cache.looks[*done..] {
            looks.register(material, *kind);
        }
        *done = cache.looks.len();
    }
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
    camera: Query<(&GlobalTransform, &Projection), crate::core::MainCamera>,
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
        crouch: person.crouch,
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
