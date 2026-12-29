use avian3d::prelude::LinearVelocity;
use bevy::audio::{SpatialScale, Volume};
use bevy::prelude::*;

use super::SPATIAL_SCALE;
use crate::core::{AppState, GameRng, GameSet, Police, VehicleHealth};

const RADIO_RANGE: f32 = 55.0;
const STOPPED_SPEED: f32 = 0.25;
const RADIO_VOLUME: f32 = 0.08;
const RADIO_SPEED: f32 = 2.6;
const RADIO_INTERVAL: (f32, f32) = (14.0, 38.0);

#[derive(Resource)]
struct RadioSignal(Handle<AudioSource>);

#[derive(Component)]
struct RadioTimer(Timer);

pub struct PoliceRadioPlugin;

impl Plugin for PoliceRadioPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_signal)
            .add_systems(Update, police_radio.in_set(GameSet::Ui));
    }
}

fn load_signal(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(RadioSignal(assets.load("sounds/car_alarm.ogg")));
}

fn police_radio(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<State<AppState>>,
    camera: Query<&Transform, crate::core::MainCamera>,
    signal: Res<RadioSignal>,
    mut rng: ResMut<GameRng>,
    mut police: Query<
        (
            Entity,
            &Transform,
            &LinearVelocity,
            Option<&VehicleHealth>,
            Option<&mut RadioTimer>,
        ),
        With<Police>,
    >,
) {
    if *state.get() != AppState::Playing {
        return;
    }
    let Some(listener) = camera.iter().next().map(|camera| camera.translation) else {
        return;
    };
    for (entity, transform, velocity, hp, timer) in &mut police {
        if hp.is_some_and(|h| h.hp <= 0.0) {
            continue; // une épave n'a plus de radio
        }
        if velocity.length() > STOPPED_SPEED
            || transform.translation.distance(listener) > RADIO_RANGE
        {
            continue;
        }
        let Some(mut timer) = timer else {
            commands
                .entity(entity)
                .insert(RadioTimer(Timer::from_seconds(
                    radio_interval(rng.next_f32()),
                    TimerMode::Once,
                )));
            continue;
        };
        if !timer.0.tick(time.delta()).is_finished() {
            continue;
        }
        let volume = Volume::Linear(RADIO_VOLUME);
        commands.spawn((
            Name::new("Signal radio police"),
            AudioPlayer::new(signal.0.clone()),
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(SPATIAL_SCALE))
                .with_volume(volume)
                .with_speed(RADIO_SPEED),
            Transform::from_translation(transform.translation),
        ));
        timer.0 = Timer::from_seconds(radio_interval(rng.next_f32()), TimerMode::Once);
    }
}

fn radio_interval(roll: f32) -> f32 {
    RADIO_INTERVAL.0 + (RADIO_INTERVAL.1 - RADIO_INTERVAL.0) * roll.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn police_radio_waits_between_fourteen_and_thirty_eight_seconds() {
        assert_eq!(radio_interval(0.0), RADIO_INTERVAL.0);
        assert_eq!(radio_interval(1.0), RADIO_INTERVAL.1);
        assert_eq!(radio_interval(0.5), 26.0);
        assert_eq!(radio_interval(2.0), RADIO_INTERVAL.1);
    }
}
