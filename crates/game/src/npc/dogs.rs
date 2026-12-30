//! Chiens en laisse (GTA VI) : certains passants promènent un chien. Il trotte à côté de son
//! maître, s'assoit quand il s'arrête, et se laisse caresser (E). Le corps est fait de quelques
//! maillages rigides, les pattes balancent selon la vitesse réelle.
//!
//! Le pas (`leg_swing`) et la place du chien (`heel`) sont des fonctions pures, testées en bas.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};

use super::*;
use crate::map::Kerb;
use crate::player::Gesture;

// --- Réglages -------------------------------------------------------------------------------

/// Part des passants seuls qui ont un chien, et chiens en ville en même temps.
const DOG_SHARE: f32 = 0.12;
const DOGS: usize = 4;
/// Place du chien par rapport à son maître (m) : à sa droite, et un peu devant.
const HEEL: Vec2 = Vec2::new(0.62, 0.35);
/// Vitesse la plus rapide (m/s), et vivacité avec laquelle il rejoint sa place (1/s).
const DOG_SPEED: f32 = 6.0;
const FOLLOW: f32 = 3.2;
/// En dessous (m/s), il est arrêté ; assis après `SIT_AFTER` s sans bouger.
const STILL: f32 = 0.12;
const SIT_AFTER: f32 = 1.1;
/// Longueur d'une foulée (m) et amplitude des pattes (rad).
const STRIDE: f32 = 0.62;
const LEG_SWING: f32 = 0.62;
/// Caresser : portée (m), durée (s), et temps (s) avant de pouvoir recommencer.
const PET_RANGE: f32 = 1.9;
const PET_SECS: f32 = 2.6;
const PET_AGAIN: f32 = 8.0;
/// Remuer la queue : battements par seconde, au repos et quand on le caresse.
const WAG_HZ: (f32, f32) = (1.1, 4.5);
/// Hauteur (m) de la main du maître, où commence la laisse.
const HAND: f32 = 0.86;

/// Tailles et robes : échelle, pelage, museau et pattes.
const BREEDS: [(f32, Color, Color); 4] = [
    (
        0.95,
        Color::srgb(0.62, 0.42, 0.22),
        Color::srgb(0.86, 0.76, 0.62),
    ),
    (
        1.05,
        Color::srgb(0.09, 0.08, 0.08),
        Color::srgb(0.45, 0.26, 0.12),
    ),
    (
        0.62,
        Color::srgb(0.88, 0.86, 0.82),
        Color::srgb(0.70, 0.55, 0.40),
    ),
    (
        0.80,
        Color::srgb(0.42, 0.41, 0.42),
        Color::srgb(0.85, 0.84, 0.82),
    ),
];

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Où se tient le chien d'un maître en `at`, de cap `yaw`.
fn heel(at: Vec2, yaw: f32) -> Vec2 {
    let forward = Vec2::new(-yaw.sin(), -yaw.cos());
    at + right_of(yaw) * HEEL.x + forward * HEEL.y
}

/// Angle (rad) de la patte `leg` (avant gauche, avant droite, arrière gauche, arrière droite) à la
/// phase `phase` d'une foulée : au trot, les diagonales vont ensemble.
fn leg_swing(phase: f32, leg: usize, effort: f32) -> f32 {
    let shift = if matches!(leg, 0 | 3) { 0.0 } else { 0.5 };
    ((phase + shift) * TAU).sin() * LEG_SWING * effort.clamp(0.0, 1.0)
}

// --- Données --------------------------------------------------------------------------------

#[derive(Component)]
pub(crate) struct Dog {
    owner: Entity,
    breed: usize,
    yaw: f32,
    phase: f32,
    /// Temps passé sans bouger (s) et part assise (0 à 1).
    still: f32,
    sat: f32,
    petted: f32,
    /// Temps (s) avant de se laisser caresser à nouveau.
    enough: f32,
    parts: Parts,
}

#[derive(Clone, Copy)]
struct Parts {
    torso: Entity,
    head: Entity,
    tail: Entity,
    legs: [Entity; 4],
    leash: Entity,
}

/// Part des passants seuls qui ont un chien (un scénario peut la forcer).
#[derive(Resource)]
pub(crate) struct DogShare(pub(crate) f32);

/// Un passant à qui on a déjà demandé s'il avait un chien.
#[derive(Component)]
struct Asked;

#[derive(Component)]
struct DogPart;

#[derive(Resource)]
struct DogAssets {
    torso: Vec<Handle<Mesh>>,
    head: Vec<Handle<Mesh>>,
    tail: Vec<Handle<Mesh>>,
    leg: Vec<Handle<Mesh>>,
    leash: Handle<Mesh>,
    fur: Handle<StandardMaterial>,
    strap: Handle<StandardMaterial>,
}

pub(super) fn plugin(app: &mut App) {
    app.insert_resource(DogShare(DOG_SHARE))
        .add_systems(OnEnter(AppState::Playing), build)
        .add_systems(OnEnter(AppState::MainMenu), clear)
        .add_systems(
            Update,
            pet_dog
                .in_set(GameSet::Input)
                .after(InteractSet)
                .before(crate::player::BoardSet)
                .run_if(in_state(AppState::Playing).and_then(in_state(PlayerMode::OnFoot))),
        )
        .add_systems(
            Update,
            (adopt, follow)
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

fn clear(mut commands: Commands, dogs: Query<Entity, With<Dog>>) {
    for dog in &dogs {
        commands.entity(dog).despawn();
    }
}

// --- Maillage -------------------------------------------------------------------------------

/// Boule étirée le long d'un axe : `from` → `to`, rayons aux deux bouts. Sert à tout le corps.
fn limb(s: &mut super::pigeons::Shape, from: Vec3, to: Vec3, r: (f32, f32), color: Color) {
    const BEADS: usize = 5;
    for i in 0..BEADS {
        let t = i as f32 / (BEADS - 1) as f32;
        let radius = r.0 + (r.1 - r.0) * t;
        s.blob(from.lerp(to, t), Vec3::splat(radius), 0.0, |_| color);
    }
}

/// Les quatre morceaux d'un chien de 60 cm au garrot, museau vers -Z. Chacun a son articulation à
/// l'origine.
fn dog_meshes(coat: Color, light: Color) -> [Mesh; 4] {
    use super::pigeons::Shape;
    let nose = Color::srgb(0.05, 0.045, 0.045);
    let mut torso = Shape::default();
    let v = Vec3::new;
    limb(
        &mut torso,
        v(0.0, 0.46, -0.20),
        v(0.0, 0.47, 0.22),
        (0.125, 0.105),
        coat,
    );
    torso.blob(v(0.0, 0.42, -0.19), v(0.105, 0.125, 0.12), 0.0, |d| {
        if d.y < -0.35 { light } else { coat }
    });
    limb(
        &mut torso,
        v(0.0, 0.50, -0.25),
        v(0.0, 0.62, -0.35),
        (0.085, 0.065),
        coat,
    );
    // Collier.
    torso.blob(v(0.0, 0.575, -0.315), v(0.080, 0.020, 0.080), -0.7, |_| {
        Color::srgb(0.65, 0.12, 0.10)
    });

    let mut head = Shape::default();
    head.blob(v(0.0, 0.045, -0.03), v(0.072, 0.070, 0.085), 0.0, |_| coat);
    limb(
        &mut head,
        v(0.0, 0.02, -0.09),
        v(0.0, 0.008, -0.17),
        (0.044, 0.030),
        light,
    );
    head.blob(v(0.0, 0.020, -0.200), v(0.016, 0.013, 0.013), 0.0, |_| nose);
    for side in [-1.0, 1.0] {
        head.blob(
            v(side * 0.068, 0.052, 0.005),
            v(0.014, 0.058, 0.034),
            0.25,
            |_| coat,
        );
        head.blob(
            v(side * 0.034, 0.066, -0.099),
            v(0.011, 0.012, 0.010),
            0.0,
            |_| nose,
        );
    }

    let mut tail = Shape::default();
    limb(
        &mut tail,
        v(0.0, 0.0, 0.0),
        v(0.0, 0.17, 0.16),
        (0.030, 0.016),
        coat,
    );

    let mut leg = Shape::default();
    limb(
        &mut leg,
        v(0.0, 0.0, 0.0),
        v(0.0, -0.20, 0.0),
        (0.056, 0.033),
        coat,
    );
    limb(
        &mut leg,
        v(0.0, -0.20, 0.0),
        v(0.0, -0.385, 0.0),
        (0.030, 0.024),
        light,
    );
    leg.blob(v(0.0, -0.400, -0.018), v(0.030, 0.020, 0.042), 0.0, |_| {
        light
    });
    [torso.mesh(), head.mesh(), tail.mesh(), leg.mesh()]
}

/// Articulations sur le corps : tête, queue, puis les pattes (avant gauche, avant droite, arrière
/// gauche, arrière droite).
const NECK_AT: Vec3 = Vec3::new(0.0, 0.64, -0.37);
const TAIL_AT: Vec3 = Vec3::new(0.0, 0.52, 0.31);
const LEGS_AT: [Vec3; 4] = [
    Vec3::new(-0.075, 0.42, -0.21),
    Vec3::new(0.075, 0.42, -0.21),
    Vec3::new(-0.075, 0.42, 0.23),
    Vec3::new(0.075, 0.42, 0.23),
];

/// Laisse : un cylindre fin de 1 m vers +Y, l'origine au bas.
fn leash_mesh() -> Mesh {
    const SIDES: u32 = 6;
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    for i in 0..=SIDES {
        let a = i as f32 / SIDES as f32 * TAU;
        for y in [0.0, 1.0] {
            positions.push([a.cos() * 0.006, y, a.sin() * 0.006]);
            normals.push([a.cos(), 0.0, a.sin()]);
        }
        if i < SIDES {
            let k = i * 2;
            indices.extend([k, k + 1, k + 2, k + 1, k + 3, k + 2]);
        }
    }
    let uvs = vec![[0.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    built: Option<Res<DogAssets>>,
) {
    if built.is_some() {
        return;
    }
    let mut parts: [Vec<Handle<Mesh>>; 4] = default();
    for (_, coat, light) in BREEDS {
        for (list, mesh) in parts.iter_mut().zip(dog_meshes(coat, light)) {
            list.push(meshes.add(mesh));
        }
    }
    let [torso, head, tail, leg] = parts;
    commands.insert_resource(DogAssets {
        torso,
        head,
        tail,
        leg,
        leash: meshes.add(leash_mesh()),
        fur: materials.add(StandardMaterial {
            perceptual_roughness: 0.92,
            reflectance: 0.2,
            ..default()
        }),
        strap: materials.add(StandardMaterial {
            base_color: Color::srgb(0.20, 0.07, 0.06),
            perceptual_roughness: 0.7,
            cull_mode: None,
            ..default()
        }),
    });
}

// --- En ville -------------------------------------------------------------------------------

/// Les nouveaux passants seuls qui marchent ont parfois un chien.
fn adopt(
    mut commands: Commands,
    assets: Option<Res<DogAssets>>,
    peds: Query<(Entity, &Ped, &Transform), Without<Asked>>,
    dogs: Query<(), With<Dog>>,
    share: Res<DogShare>,
    mut rng: ResMut<GameRng>,
) {
    let Some(assets) = assets else { return };
    let mut count = dogs.iter().count();
    for (owner, ped, tf) in &peds {
        commands.entity(owner).insert(Asked);
        let alone = ped.state == State::Walk && ped.habit == Act::Free && ped.lane.abs() < 0.3;
        if !alone || count >= DOGS || !rng.0.chance(share.0) {
            continue;
        }
        count += 1;
        let breed = rng.0.below(BREEDS.len());
        let at = heel(tf.translation.xz(), ped.yaw);
        spawn_dog(&mut commands, &assets, owner, breed, at, ped.yaw);
    }
}

fn spawn_dog(
    commands: &mut Commands,
    assets: &DogAssets,
    owner: Entity,
    breed: usize,
    at: Vec2,
    yaw: f32,
) {
    let mut part = |mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>, at: Vec3| {
        commands
            .spawn((
                DogPart,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(at),
                Visibility::Inherited,
            ))
            .id()
    };
    let parts = Parts {
        torso: part(&assets.torso[breed], &assets.fur, Vec3::ZERO),
        head: part(&assets.head[breed], &assets.fur, NECK_AT),
        tail: part(&assets.tail[breed], &assets.fur, TAIL_AT),
        legs: LEGS_AT.map(|at| part(&assets.leg[breed], &assets.fur, at)),
        leash: part(&assets.leash, &assets.strap, Vec3::ZERO),
    };
    let children: Vec<Entity> = [parts.torso, parts.head, parts.tail, parts.leash]
        .into_iter()
        .chain(parts.legs)
        .collect();
    commands
        .spawn((
            Name::new("Chien"),
            Dog {
                owner,
                breed,
                yaw,
                phase: 0.0,
                still: 0.0,
                sat: 0.0,
                petted: 0.0,
                enough: 0.0,
                parts,
            },
            ped_transform(at, 0.0, yaw).with_scale(Vec3::splat(BREEDS[breed].0)),
            Visibility::Inherited,
        ))
        .add_children(&children);
}

/// Le chien suit son maître, trotte, s'assoit, remue la queue.
#[allow(clippy::type_complexity)] // système Bevy
fn follow(
    mut commands: Commands,
    time: Res<Time>,
    kerb: Option<Res<Kerb>>,
    owners: Query<(&Transform, &Ped), Without<Dog>>,
    player: Query<&Transform, (With<Player>, Without<Dog>, Without<Ped>)>,
    mut dogs: Query<(Entity, &mut Dog, &mut Transform), (Without<Ped>, Without<Player>)>,
    mut parts: Query<
        (&mut Transform, &mut Visibility),
        (With<DogPart>, Without<Dog>, Without<Ped>, Without<Player>),
    >,
) {
    let (dt, now) = (time.delta_secs(), time.elapsed_secs());
    if dt <= 0.0 {
        return;
    }
    for (e, mut dog, mut tf) in &mut dogs {
        let dog = &mut *dog;
        let Ok((owner, ped)) = owners.get(dog.owner) else {
            commands.entity(e).despawn(); // son maître est rentré
            continue;
        };
        dog.enough = (dog.enough - dt).max(0.0);
        dog.petted = (dog.petted - dt).max(0.0);
        let at = tf.translation.xz();
        // Son maître est à terre : il reste là, sans laisse.
        let held = ped.alive();
        let want = if held && dog.petted <= 0.0 {
            heel(owner.translation.xz(), ped.yaw)
        } else {
            at
        };
        let step = ((want - at) * FOLLOW).clamp_length_max(DOG_SPEED);
        let speed = step.length();
        let moving = speed > STILL;
        if moving {
            tf.translation.x += step.x * dt;
            tf.translation.z += step.y * dt;
            dog.yaw = ease_angle(dog.yaw, yaw_of(step / speed), 7.0, dt);
            dog.still = 0.0;
        } else {
            dog.still += dt;
        }
        let size = BREEDS[dog.breed].0;
        dog.phase = (dog.phase + speed * dt / (STRIDE * size)).fract();
        let sits = dog.still > SIT_AFTER && dog.petted <= 0.0;
        dog.sat += (f32::from(sits) - dog.sat) * (1.0 - (-5.0 * dt).exp());
        if dog.petted > 0.0
            && let Ok(me) = player.single()
        {
            let to = me.translation.xz() - at;
            dog.yaw = ease_angle(dog.yaw, yaw_of(to.normalize_or(Vec2::Y)), 6.0, dt);
        }
        let ground = |p: Vec3| kerb.as_ref().map_or(0.0, |k| k.height([p.x, p.z]));
        tf.translation.y = ground(tf.translation);
        tf.rotation = Quat::from_rotation_y(dog.yaw);

        // Assis : l'arrière-train descend, les pattes arrière se replient.
        let lean = 0.62 * dog.sat;
        let hip = Vec3::new(0.0, 0.42, -0.21);
        let bend = |p: Vec3| hip + Quat::from_rotation_x(lean) * (p - hip);
        let effort = (speed / 1.2).min(1.0);
        let bob = 0.012 * effort * (dog.phase * 2.0 * TAU).sin();
        let mut set = |part: Entity, at: Vec3, turn: Quat| {
            if let Ok((mut tf, _)) = parts.get_mut(part) {
                (tf.translation, tf.rotation) = (at + Vec3::Y * bob, turn);
            }
        };
        let p = dog.parts;
        set(p.torso, bend(Vec3::ZERO), Quat::from_rotation_x(lean));
        // Il regarde autour de lui ; caressé, il lève la tête.
        let look = 0.35 * (now * 0.7 + dog.phase).sin() * (1.0 - effort);
        let up = if dog.petted > 0.0 { 0.35 } else { 0.0 };
        set(
            p.head,
            bend(NECK_AT),
            Quat::from_rotation_y(look) * Quat::from_rotation_x(up + 0.06 * bob * 80.0),
        );
        let hz = if dog.petted > 0.0 { WAG_HZ.1 } else { WAG_HZ.0 };
        let wag = 0.55 * (now * hz * TAU).sin();
        set(
            p.tail,
            bend(TAIL_AT),
            Quat::from_rotation_y(wag) * Quat::from_rotation_x(lean * 1.2),
        );
        for (i, (&leg, at)) in p.legs.iter().zip(LEGS_AT).enumerate() {
            let swing = leg_swing(dog.phase, i, effort);
            // Pattes avant droites, pattes arrière ramenées sous lui.
            let tuck = if i >= 2 { -1.25 * dog.sat } else { 0.0 };
            set(leg, bend(at), Quat::from_rotation_x(swing + tuck));
        }
        // La laisse va du collier à la main du maître, dans le repère du chien.
        if let Ok((mut leash, mut shown)) = parts.get_mut(p.leash) {
            let collar = bend(Vec3::new(0.0, 0.60, -0.30));
            let hand = owner.translation + owner.rotation * Vec3::new(0.24, HAND, -0.12);
            let local = tf.rotation.inverse() * (hand - tf.translation) / size;
            let line = local - collar;
            let length = line.length();
            *leash = Transform::from_translation(collar)
                .with_rotation(Quat::from_rotation_arc(Vec3::Y, line.normalize_or(Vec3::Y)))
                .with_scale(Vec3::new(1.0, length, 1.0));
            shown.set_if_neq(if held && length < 3.0 / size {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

/// E près d'un chien : le joueur s'accroupit et le caresse, le maître attend.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn pet_dog(
    mut keys: ResMut<ButtonInput<Action>>,
    (action, hands): (Res<PlayerAction>, crate::player::Occupied),
    riding: Res<crate::player::bike::Riding>,
    player: Single<&Transform, With<Player>>,
    mut dogs: Query<(&mut Dog, &Transform), Without<Player>>,
    mut owners: Query<&mut Ped>,
    mut gesture: ResMut<Gesture>,
    mut offers: ResMut<Offers>,
    mut prompt: ResMut<Prompt>,
    mut notices: MessageWriter<Notice>,
) {
    if action.aiming || hands.busy() || riding.0.is_some() || gesture.active() {
        return;
    }
    let me = player.translation.xz();
    let near = dogs
        .iter_mut()
        .filter(|(dog, _)| dog.enough <= 0.0 && owners.get(dog.owner).is_ok_and(|o| o.calm()))
        .filter(|(_, tf)| super::same_floor(tf.translation, player.translation))
        .map(|(dog, tf)| (tf.translation.xz(), dog))
        .filter(|(at, _)| at.distance(me) < PET_RANGE)
        .min_by(|a, b| a.0.distance(me).total_cmp(&b.0.distance(me)));
    let Some((at, mut dog)) = near else { return };
    offers.offer(Action::Interact, PRIORITY_PLACE, "Caresser le chien");
    prompt.invite("E : caresser le chien");
    if !keys.just_pressed(Action::Interact) {
        return;
    }
    keys.clear_just_pressed(Action::Interact);
    (dog.petted, dog.enough) = (PET_SECS, PET_SECS + PET_AGAIN);
    if let Ok(mut owner) = owners.get_mut(dog.owner) {
        owner.state = State::Idle {
            left: PET_SECS + 1.5,
            act: Act::Talk,
            face: Some(me),
        };
    }
    gesture.start(Act::Grab, PET_SECS, at - me);
    notices.write(Notice("BON CHIEN !".into()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dog_walks_on_the_right_and_a_little_ahead() {
        // Cap 0 : le maître regarde vers -Z, sa droite est +X.
        let p = heel(Vec2::ZERO, 0.0);
        assert!(p.x > 0.5 && p.y < -0.2, "{p}");
        let turned = heel(Vec2::ZERO, std::f32::consts::PI);
        assert!((turned + p).length() < 1e-4);
    }

    #[test]
    fn diagonal_legs_move_together_and_stop_with_the_dog() {
        for i in 0..20 {
            let phase = i as f32 / 20.0;
            let l: Vec<f32> = (0..4).map(|k| leg_swing(phase, k, 1.0)).collect();
            assert!((l[0] - l[3]).abs() < 1e-5 && (l[1] - l[2]).abs() < 1e-5);
            assert!((l[0] + l[1]).abs() < 1e-5, "en opposition");
            assert_eq!(leg_swing(phase, 1, 0.0).abs(), 0.0);
        }
    }

    #[test]
    fn paws_touch_the_ground() {
        for at in LEGS_AT {
            assert!((at.y - 0.42).abs() < 1e-5, "patte de 42 cm");
        }
    }
}
