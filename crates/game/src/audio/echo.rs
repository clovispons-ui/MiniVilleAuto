use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::audio::SpatialScale;
use bevy::prelude::*;

use super::{AudioSettings, SPATIAL_SCALE};
use crate::combat::GunShot;
use crate::combat::LifeCinematic;
use crate::core::{GameLayer, GameSet};

const ECHO_RAY_RANGE: f32 = 420.0;
const ECHO_DELAY_MIN: f32 = 0.083;
const ECHO_DELAY_MAX: f32 = 0.470;
const ECHO_VOLUME: f32 = 0.28;
const ECHO_COPY_GAINS: [f32; 2] = [0.34, 0.16];
const ECHO_DIRECTIONS: [Vec3; 8] = [
    Vec3::X,
    Vec3::Z,
    Vec3::NEG_X,
    Vec3::NEG_Z,
    Vec3::new(0.707_106_77, 0.0, 0.707_106_77),
    Vec3::new(-0.707_106_77, 0.0, 0.707_106_77),
    Vec3::new(0.707_106_77, 0.0, -0.707_106_77),
    Vec3::new(-0.707_106_77, 0.0, -0.707_106_77),
];

#[derive(Resource)]
struct EchoSound(Handle<AudioSource>);

#[derive(Component)]
struct PendingEcho {
    timer: Timer,
    sound: Handle<AudioSource>,
    position: Vec3,
    gain: f32,
}

pub struct EchoPlugin;

impl Plugin for EchoPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_sound).add_systems(
            Update,
            (schedule_echoes, play_echoes).chain().in_set(GameSet::Ui),
        );
    }
}

fn load_sound(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(EchoSound(assets.load("sounds/shot_pistol.ogg")));
}

fn schedule_echoes(
    mut commands: Commands,
    mut shots: MessageReader<GunShot>,
    sound: Res<EchoSound>,
    spatial: SpatialQuery,
) {
    let filter = SpatialQueryFilter::from_mask(GameLayer::Building);
    for shot in shots.read() {
        let nearest_wall = ECHO_DIRECTIONS
            .iter()
            .filter_map(|&direction| {
                spatial
                    .cast_ray(
                        shot.pos,
                        Dir3::new(direction).unwrap_or(Dir3::X),
                        ECHO_RAY_RANGE,
                        true,
                        &filter,
                    )
                    .map(|hit| hit.distance)
            })
            .min_by(f32::total_cmp);
        let Some(distance) = nearest_wall else {
            continue;
        };
        let delay = echo_delay(distance);
        for (index, gain) in ECHO_COPY_GAINS.into_iter().enumerate() {
            let copy_delay = (delay * (1.0 + index as f32 * 0.65)).min(ECHO_DELAY_MAX);
            commands.spawn((
                Name::new("Écho de tir"),
                PendingEcho {
                    timer: Timer::from_seconds(copy_delay, TimerMode::Once),
                    sound: sound.0.clone(),
                    position: shot.pos,
                    gain: gain * echo_attenuation(distance),
                },
            ));
        }
    }
}

fn play_echoes(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<AudioSettings>,
    cinematic: Res<LifeCinematic>,
    mut echoes: Query<(Entity, &mut PendingEcho)>,
) {
    for (entity, mut echo) in &mut echoes {
        if !echo.timer.tick(time.delta()).is_finished() {
            continue;
        }
        let sound = echo.sound.clone();
        let position = echo.position;
        let volume = settings.volume(ECHO_VOLUME * echo.gain * cinematic.0.audio_gain());
        commands.entity(entity).despawn();
        commands.spawn((
            Name::new("Écho de tir"),
            AudioPlayer::new(sound),
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(SPATIAL_SCALE))
                .with_volume(volume),
            Transform::from_translation(position),
        ));
    }
}

fn echo_delay(wall_distance: f32) -> f32 {
    ECHO_DELAY_MIN
        + (ECHO_DELAY_MAX - ECHO_DELAY_MIN) * (wall_distance / ECHO_RAY_RANGE).clamp(0.0, 1.0)
}

fn echo_attenuation(wall_distance: f32) -> f32 {
    (1.0 - wall_distance / (ECHO_RAY_RANGE * 1.5)).clamp(0.55, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echoes_are_delayed_within_the_requested_range() {
        assert_eq!(echo_delay(0.0), ECHO_DELAY_MIN);
        assert_eq!(echo_delay(ECHO_RAY_RANGE), ECHO_DELAY_MAX);
        assert_eq!(echo_delay(ECHO_RAY_RANGE * 2.0), ECHO_DELAY_MAX);
        assert!(echo_delay(ECHO_RAY_RANGE / 2.0) > ECHO_DELAY_MIN);
    }

    #[test]
    fn echoes_lose_gain_as_the_facade_gets_farther() {
        assert_eq!(echo_attenuation(0.0), 1.0);
        assert!(echo_attenuation(200.0) < echo_attenuation(20.0));
        assert!(echo_attenuation(ECHO_RAY_RANGE * 2.0) >= 0.55);
    }
}
