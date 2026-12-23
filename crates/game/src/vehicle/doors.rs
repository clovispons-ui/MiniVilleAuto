use bevy::prelude::*;

#[derive(Component, Clone, Copy)]
pub(crate) struct DoorIntent {
    pub side: f32,
    pub open: bool,
    pub busy: bool,
}

#[derive(Component)]
pub(super) struct DoorPivot {
    pub car: Entity,
    pub side: f32,
}

const DOOR_ANGLE: f32 = 0.9;
const DOOR_SPEED: f32 = 2.0;

pub(super) fn animate(
    time: Res<Time>,
    intents: Query<&DoorIntent>,
    mut pivots: Query<(&DoorPivot, &mut Transform)>,
) {
    for (pivot, mut transform) in &mut pivots {
        // Lire sans écrire : `Transform` modifié à chaque image coûterait pour toutes les voitures.
        let open = intents
            .get(pivot.car)
            .is_ok_and(|intent| intent.open && intent.side == pivot.side);
        let target = if open { DOOR_ANGLE } else { 0.0 };
        let current = transform.rotation.to_euler(EulerRot::YXZ).0;
        let target = -pivot.side * target;
        let step = DOOR_SPEED * time.delta_secs();
        if (target - current).abs() < 1e-4 {
            continue;
        }
        let angle = current + (target - current).clamp(-step, step);
        transform.rotation = Quat::from_rotation_y(angle);
    }
}
