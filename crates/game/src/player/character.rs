//! Orientation des personnages : le squelette de `rig` regarde vers +Z.

use bevy::prelude::*;

/// Demi-tour autour de Y à appliquer au modèle : il regarde vers +Z, alors que le jeu (comme
/// Bevy) prend -Z comme avant. Sans lui, les personnages marcheraient à reculons.
pub(crate) const MODEL_FACING: Quat = Quat::from_xyzw(0.0, 1.0, 0.0, 0.0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_facing_turns_the_model_front_to_the_game_front() {
        assert!((MODEL_FACING * Vec3::Z).distance(Vec3::NEG_Z) < 1e-6);
        assert!((MODEL_FACING * Vec3::Y).distance(Vec3::Y) < 1e-6);
    }
}
