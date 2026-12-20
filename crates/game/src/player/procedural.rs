use bevy::prelude::*;

use super::logic::{should_replant_foot, solve_two_bone_ik};

const STANCE_FRACTION: f32 = 0.62;
const STEP_CYCLE_DISTANCE: f32 = 4.0 * 0.866;

#[derive(Clone, Copy)]
struct LegBones {
    thigh: Entity,
    calf: Entity,
    foot: Entity,
}

#[derive(Clone, Copy)]
struct FootPlant {
    position: Vec3,
    yaw: f32,
}

#[derive(Component)]
pub(crate) struct ProceduralLegs {
    actor: Entity,
    model_root: Entity,
    left: LegBones,
    right: LegBones,
    spine: Entity,
    phase: f32,
    plants: [Option<FootPlant>; 2],
    pub(crate) speed: f32,
    pub(crate) stride_distance: f32,
    pub(crate) airborne: bool,
    pub(crate) torso_pitch: f32,
}

pub(crate) fn attach(
    root: Entity,
    actor: Entity,
    animator: Entity,
    phase: f32,
    commands: &mut Commands,
    children: &Query<&Children>,
    names: &Query<&Name>,
) {
    let find = |name: &str| {
        children
            .iter_descendants(root)
            .find(|&entity| names.get(entity).is_ok_and(|n| n.as_str() == name))
    };
    let (Some(left_thigh), Some(left_calf), Some(left_foot)) =
        (find("thigh_l"), find("calf_l"), find("foot_l"))
    else {
        warn!("IK désactivée : os de la jambe gauche absents du personnage");
        return;
    };
    let (Some(right_thigh), Some(right_calf), Some(right_foot)) =
        (find("thigh_r"), find("calf_r"), find("foot_r"))
    else {
        warn!("IK désactivée : os de la jambe droite absents du personnage");
        return;
    };
    let Some(spine) = find("spine_03") else {
        warn!("Suivi de visée désactivé : os spine_03 absent du personnage");
        return;
    };
    commands.entity(animator).insert(ProceduralLegs {
        actor,
        model_root: root,
        left: LegBones {
            thigh: left_thigh,
            calf: left_calf,
            foot: left_foot,
        },
        right: LegBones {
            thigh: right_thigh,
            calf: right_calf,
            foot: right_foot,
        },
        spine,
        phase: phase.fract(),
        plants: [None, None],
        speed: 0.0,
        stride_distance: STEP_CYCLE_DISTANCE,
        airborne: false,
        torso_pitch: 0.0,
    });
}

pub(crate) fn apply_ik(
    time: Res<Time>,
    mut rigs: Query<&mut ProceduralLegs>,
    parents: Query<&ChildOf>,
    mut transforms: Query<&mut Transform>,
) {
    let dt = time.delta_secs();
    for mut rig in &mut rigs {
        if let Ok(mut spine) = transforms.get_mut(rig.spine) {
            spine.rotation *= Quat::from_rotation_x(rig.torso_pitch);
        }
        if rig.airborne || rig.speed < 0.1 {
            rig.plants = [None, None];
            continue;
        }

        let Some(actor_tf) = transform_copy(rig.actor, &mut transforms) else {
            continue;
        };
        let Some(model_tf) = transform_copy(rig.model_root, &mut transforms) else {
            continue;
        };
        let model_world = actor_tf.to_matrix() * model_tf.to_matrix();
        let model_from_world = model_world.inverse();
        let forward = actor_tf.rotation * model_tf.rotation * Vec3::NEG_Z;
        let yaw = (-forward.x).atan2(-forward.z);

        let phase = rig.phase;
        for (i, bones) in [rig.left, rig.right].into_iter().enumerate() {
            let leg_phase = (phase + i as f32 * 0.5).fract();
            if leg_phase >= STANCE_FRACTION {
                rig.plants[i] = None;
                continue;
            }
            let Some(foot_tf) =
                relative_transform(rig.model_root, bones.foot, &parents, &mut transforms)
            else {
                continue;
            };
            let mut candidate = model_world.transform_point3(foot_tf.translation);
            candidate.y = 0.0;
            if rig.plants[i].is_none_or(|planted| {
                should_replant_foot(candidate, planted.position, angle_delta(yaw, planted.yaw))
            }) {
                rig.plants[i] = Some(FootPlant {
                    position: candidate,
                    yaw,
                });
            }
            let Some(planted) = rig.plants[i] else {
                continue;
            };
            let target = model_from_world.transform_point3(planted.position);
            solve_leg(rig.model_root, bones, target, &parents, &mut transforms);
        }
        rig.phase = (phase + rig.speed * dt / rig.stride_distance.max(0.1)).fract();
    }
}

fn angle_delta(current: f32, previous: f32) -> f32 {
    (current - previous + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI
}

fn transform_copy(entity: Entity, transforms: &mut Query<&mut Transform>) -> Option<Transform> {
    transforms.get_mut(entity).ok().map(|transform| *transform)
}

fn relative_transform(
    root: Entity,
    entity: Entity,
    parents: &Query<&ChildOf>,
    transforms: &mut Query<&mut Transform>,
) -> Option<Transform> {
    let mut path = Vec::new();
    let mut current = entity;
    while current != root {
        path.push(current);
        current = parents.get(current).ok()?.parent();
    }
    let mut result = Transform::IDENTITY;
    for child in path.iter().rev() {
        result = result.mul_transform(transform_copy(*child, transforms)?);
    }
    Some(result)
}

fn solve_leg(
    root: Entity,
    bones: LegBones,
    target: Vec3,
    parents: &Query<&ChildOf>,
    transforms: &mut Query<&mut Transform>,
) {
    let Some(thigh_parent) = parents.get(bones.thigh).ok().map(ChildOf::parent) else {
        return;
    };
    let Some(parent_tf) = relative_transform(root, thigh_parent, parents, transforms) else {
        return;
    };
    let Some(thigh_tf) = relative_transform(root, bones.thigh, parents, transforms) else {
        return;
    };
    let Some(calf_local) = transform_copy(bones.calf, transforms) else {
        return;
    };
    let Some(foot_local) = transform_copy(bones.foot, transforms) else {
        return;
    };

    let hip = Vec2::new(thigh_tf.translation.z, thigh_tf.translation.y);
    let ankle = Vec2::new(target.z, target.y);
    let Some(knee) = solve_two_bone_ik(
        hip,
        ankle,
        calf_local.translation.length(),
        foot_local.translation.length(),
        -1.0,
    ) else {
        return;
    };
    let upper = Vec3::new(0.0, knee.y - hip.y, knee.x - hip.x).normalize_or_zero();
    let lower = Vec3::new(0.0, ankle.y - knee.y, ankle.x - knee.x).normalize_or_zero();
    if upper == Vec3::ZERO || lower == Vec3::ZERO {
        return;
    }

    let parent_rotation = parent_tf.rotation;
    let desired_upper = parent_rotation.inverse() * upper;
    let Ok(mut thigh) = transforms.get_mut(bones.thigh) else {
        return;
    };
    thigh.rotation = Quat::from_rotation_arc(calf_local.translation.normalize(), desired_upper);
    let calf_parent_rotation = parent_rotation * thigh.rotation;
    let desired_lower = calf_parent_rotation.inverse() * lower;
    drop(thigh);
    if let Ok(mut calf) = transforms.get_mut(bones.calf) {
        calf.rotation = Quat::from_rotation_arc(foot_local.translation.normalize(), desired_lower);
    }
}
