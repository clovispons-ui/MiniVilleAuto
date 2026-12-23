use bevy::audio::{AudioSink, AudioSinkPlayback, SpatialAudioSink};
use bevy::prelude::*;

use crate::core::GameSet;

const MAX_VOICES: usize = 28;

#[derive(Component)]
pub(crate) struct PausedByVoiceBudget;

pub struct VoiceBudgetPlugin;

impl Plugin for VoiceBudgetPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, limit_voices.in_set(GameSet::Ui));
    }
}

fn limit_voices(
    mut commands: Commands,
    listeners: Query<&GlobalTransform, With<SpatialListener>>,
    mut voices: ParamSet<(
        Query<
            (Entity, Option<&GlobalTransform>, Has<SpatialAudioSink>),
            Or<(With<AudioSink>, With<SpatialAudioSink>)>,
        >,
        Query<
            (
                Entity,
                Option<&mut AudioSink>,
                Option<&mut SpatialAudioSink>,
                Option<&PausedByVoiceBudget>,
            ),
            Or<(With<AudioSink>, With<SpatialAudioSink>)>,
        >,
    )>,
) {
    let listener = listeners.iter().next().map(GlobalTransform::translation);
    let candidates: Vec<_> = voices
        .p0()
        .iter()
        .map(|(entity, transform, spatial)| {
            let distance = if spatial {
                match (listener, transform) {
                    (Some(listener), Some(transform)) => {
                        transform.translation().distance_squared(listener)
                    }
                    _ => f32::INFINITY,
                }
            } else {
                0.0
            };
            (entity, distance)
        })
        .collect();
    let distances: Vec<_> = candidates.iter().map(|(_, distance)| *distance).collect();
    let keep: std::collections::HashSet<_> = nearest_voice_indices(&distances, MAX_VOICES)
        .into_iter()
        .map(|index| candidates[index].0)
        .collect();

    for (entity, sink, spatial_sink, paused) in &mut voices.p1() {
        if keep.contains(&entity) {
            if paused.is_some() {
                if let Some(sink) = sink {
                    sink.play();
                }
                if let Some(sink) = spatial_sink {
                    sink.play();
                }
                commands.entity(entity).remove::<PausedByVoiceBudget>();
            }
        } else if paused.is_none() {
            if let Some(sink) = sink {
                sink.pause();
            }
            if let Some(sink) = spatial_sink {
                sink.pause();
            }
            commands.entity(entity).insert(PausedByVoiceBudget);
        }
    }
}

fn nearest_voice_indices(distances: &[f32], limit: usize) -> Vec<usize> {
    let mut indices: Vec<_> = (0..distances.len()).collect();
    indices.sort_by(|&a, &b| {
        distances[a]
            .total_cmp(&distances[b])
            .then_with(|| a.cmp(&b))
    });
    indices.truncate(limit);
    indices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_budget_keeps_nearest_sources_first() {
        assert_eq!(nearest_voice_indices(&[9.0, 1.0, 4.0, 2.0], 2), [1, 3]);
        assert_eq!(
            nearest_voice_indices(&[3.0, 1.0, 2.0], MAX_VOICES),
            [1, 2, 0]
        );
        assert!(nearest_voice_indices(&[], MAX_VOICES).is_empty());
    }
}
