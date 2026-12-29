//! Klaxon (P32) : touche H tenue pendant qu'on conduit. Deux notes sinusoïdales (Bevy `Pitch`,
//! aucun fichier son) jouées ensemble en boucle ; elles s'arrêtent quand on relâche la touche.

use bevy::audio::{AudioPlayer, Pitch, PlaybackSettings, Volume};
use bevy::prelude::*;

use crate::combat::LifeCinematic;
use crate::core::DrivenBy;
use crate::input::Action;

/// Les deux notes du klaxon (Hz) : une tierce à peu près, comme un klaxon de voiture.
const NOTES: [f32; 2] = [420.0, 520.0];
const VOLUME: f32 = 0.09;
/// Durée d'une note avant bouclage (s) : sans importance, la boucle la rejoue.
const NOTE_SECS: f32 = 1.0;

#[derive(Component)]
pub(super) struct Horn;

/// Pause ou menu : plus personne n'appuie, le klaxon se tait.
pub(super) fn hush(mut commands: Commands, horns: Query<Entity, With<Horn>>) {
    for e in &horns {
        commands.entity(e).despawn();
    }
}

/// Démarre le klaxon à l'appui sur H dans une voiture, l'arrête au relâchement ou en descendant.
pub(super) fn honk(
    mut commands: Commands,
    keys: Res<ButtonInput<Action>>,
    // Un avion n'a pas de klaxon ; le bateau et le char, si.
    driving: Query<(), (With<DrivenBy>, Without<crate::airfield::Aircraft>)>,
    horns: Query<Entity, With<Horn>>,
    mut pitches: ResMut<Assets<Pitch>>,
    cinematic: Res<LifeCinematic>,
) {
    // Mort ou arrêté, on ne klaxonne plus.
    let free = cinematic.0.outcome().is_none();
    let want = free && !driving.is_empty() && keys.pressed(Action::Horn);
    if want && horns.is_empty() {
        for hz in NOTES {
            commands.spawn((
                Name::new("Klaxon"),
                Horn,
                AudioPlayer(pitches.add(Pitch::new(
                    hz,
                    std::time::Duration::from_secs_f32(NOTE_SECS),
                ))),
                PlaybackSettings::LOOP.with_volume(Volume::Linear(VOLUME)),
            ));
        }
    } else if !want {
        for e in &horns {
            commands.entity(e).despawn();
        }
    }
}
