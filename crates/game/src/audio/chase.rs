use bevy::audio::Volume;
use bevy::prelude::*;

use super::AudioSettings;
use crate::combat::LifeCinematic;
use crate::core::{AppState, GameSet, WantedLevel};

const CHASE_MUSIC_VOLUME: f32 = 0.24;
const FADE_RATE: f32 = 1.8;

#[derive(Resource)]
struct ChaseTrack(Handle<AudioSource>);

#[derive(Component)]
struct ChaseMusic {
    gain: f32,
}

pub struct ChasePlugin;

impl Plugin for ChasePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_track)
            .add_systems(Update, update_chase.in_set(GameSet::Ui));
    }
}

fn load_track(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(ChaseTrack(assets.load("music/signal.ogg")));
}

fn update_chase(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<State<AppState>>,
    wanted: Res<WantedLevel>,
    settings: Res<AudioSettings>,
    cinematic: Res<LifeCinematic>,
    track: Res<ChaseTrack>,
    mut music: Query<(Entity, &mut ChaseMusic, Option<&mut AudioSink>)>,
) {
    let active = *state.get() == AppState::Playing && wanted.stars > 0;
    if active && music.is_empty() {
        commands.spawn((
            Name::new("Musique de poursuite"),
            ChaseMusic { gain: 0.0 },
            AudioPlayer::new(track.0.clone()),
            PlaybackSettings::LOOP.with_volume(Volume::SILENT),
        ));
    }

    let target = if active {
        chase_gain(wanted.stars)
    } else {
        0.0
    };
    for (entity, mut chase, sink) in &mut music {
        let k = 1.0 - (-FADE_RATE * time.delta_secs()).exp();
        chase.gain += (target - chase.gain) * k;
        if let Some(mut sink) = sink {
            sink.set_volume(
                settings.volume(CHASE_MUSIC_VOLUME * chase.gain * cinematic.0.audio_gain()),
            );
        }
        if !active && chase.gain < 0.001 {
            commands.entity(entity).despawn();
        }
    }
}

fn chase_gain(stars: u8) -> f32 {
    match stars {
        0 => 0.0,
        1 => 0.28,
        2 => 0.62,
        _ => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chase_music_intensity_rises_with_wanted_stars() {
        assert_eq!(chase_gain(0), 0.0);
        assert!(chase_gain(1) < chase_gain(2));
        assert!(chase_gain(2) < chase_gain(3));
        assert_eq!(chase_gain(u8::MAX), 1.0);
    }
}
