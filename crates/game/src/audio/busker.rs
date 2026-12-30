//! La guitare du musicien de rue (`npc::busker`), entendue de là où il est.

use bevy::audio::{AudioSinkPlayback, SpatialAudioSink, SpatialScale, Volume};
use bevy::prelude::*;

use super::AudioSettings;
use crate::combat::LifeCinematic;
use crate::core::{AppState, GameSet, Pause, PlayerMode};
use crate::npc::busker::Busker;

const VOLUME: f32 = 0.75;
/// Le son garde toute sa force jusqu'à 1 / `SCALE` mètres, puis baisse avec le carré de la distance.
const SCALE: f32 = 1.0 / 9.0;
/// Vitres de la voiture fermées.
const IN_CAR: f32 = 0.35;

#[derive(Component)]
struct Waltz;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, play.in_set(GameSet::Ui));
}

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn play(
    mut commands: Commands,
    assets: Res<AssetServer>,
    (state, pause, mode): (
        Res<State<AppState>>,
        Option<Res<State<Pause>>>,
        Res<State<PlayerMode>>,
    ),
    busker: Res<Busker>,
    (settings, cinematic): (Res<AudioSettings>, Res<LifeCinematic>),
    room: Res<crate::interior::Inside>,
    mut music: Query<(Entity, &mut Transform, Option<&mut SpatialAudioSink>), With<Waltz>>,
) {
    let at = busker
        .playing()
        .filter(|_| *state.get() == AppState::Playing && room.0.is_none());
    let Some(at) = at else {
        for (e, ..) in &music {
            commands.entity(e).despawn();
        }
        return;
    };
    let Ok((_, mut tf, sink)) = music.single_mut() else {
        commands.spawn((
            Name::new("Valse du musicien"),
            Waltz,
            AudioPlayer::new(assets.load("sounds/waltz.ogg")),
            PlaybackSettings::LOOP
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(SCALE))
                .with_volume(Volume::SILENT),
            Transform::from_translation(at),
        ));
        return;
    };
    tf.set_if_neq(Transform::from_translation(at));
    if let Some(mut sink) = sink {
        let duck = match (pause.as_deref().map(State::get), mode.get()) {
            (Some(Pause::Running), PlayerMode::Driving) => IN_CAR,
            (Some(Pause::Running), _) => 1.0,
            _ => 0.0,
        };
        sink.set_volume(settings.volume(VOLUME * duck * cinematic.0.audio_gain()));
    }
}
