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
        let target = intents
            .get(pivot.car)
            .is_ok_and(|intent| intent.open && intent.side == pivot.side)
            .then_some(DOOR_ANGLE)
            .unwrap_or(0.0);
        let current = transform.rotation.to_euler(EulerRot::YXZ).0;
        let target = -pivot.side * target;
        let step = DOOR_SPEED * time.delta_secs();
        let angle = current + (target - current).clamp(-step, step);
        transform.rotation = Quat::from_rotation_y(angle);
    }
}
