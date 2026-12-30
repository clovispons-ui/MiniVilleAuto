//! Bruitages de la rue (P36) : pas du joueur, klaxons du trafic, portières forcées.

use avian3d::prelude::LinearVelocity;
use bevy::audio::{SpatialScale, Volume};
use bevy::prelude::*;

use super::SPATIAL_SCALE;
use crate::core::{AppState, GameRng, GameSet, Player, PlayerMode};
use crate::player::breakin::BreakInNoise;
use crate::player::rig::Humanoid;
use crate::player::swim::{Swim, WaterNoise};
use crate::traffic::Honk;

const STEP_VOLUME: f32 = 0.3;
const HONK_VOLUME: f32 = 0.5;
const SPLASH_VOLUME: f32 = 0.7;
const STROKE_VOLUME: f32 = 0.22;
const PLOP_VOLUME: f32 = 0.3;
/// Pas : vitesse minimale pour marcher (m/s), longueur d'une enjambée (m), bornes de l'intervalle (s).
const STEP_MIN_SPEED: f32 = 0.6;
const STRIDE: f32 = 1.15;
const STEP_INTERVAL: (f32, f32) = (0.25, 0.6);
/// Au plus ce nombre de klaxons en même temps, et portée au-delà de laquelle on ne les joue pas (m).
const MAX_HONKS: usize = 2;
const HONK_RANGE: f32 = 130.0;
const HONK_INTERVAL: (f32, f32) = (14.0, 38.0);
/// Portière forcée : le choc de tôle joué vite fait une vitre, un pas joué vite fait un déclic.
/// Volume et vitesse de lecture.
const GLASS: (f32, f32) = (0.4, 2.3);
const CLICK: (f32, f32) = (0.35, 2.6);
const SNAP: (f32, f32) = (0.5, 1.7);

/// Intervalle entre deux pas pour une vitesse donnée : plus on va vite, plus ils se rapprochent.
pub fn step_interval(speed: f32) -> f32 {
    (STRIDE / speed.max(0.1)).clamp(STEP_INTERVAL.0, STEP_INTERVAL.1)
}

#[derive(Resource)]
struct Foley {
    steps: Vec<Handle<AudioSource>>,
    honk: Handle<AudioSource>,
    crash: Handle<AudioSource>,
    splash: Handle<AudioSource>,
    stroke: Handle<AudioSource>,
}

#[derive(Component)]
struct HonkSound;

pub struct FoleyPlugin;

impl Plugin for FoleyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load).add_systems(
            Update,
            (footsteps, water, honks, break_ins).in_set(GameSet::Ui),
        );
    }
}

fn load(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(Foley {
        steps: (1..=4)
            .map(|i| assets.load(format!("sounds/step_{i}.ogg")))
            .collect(),
        honk: assets.load("sounds/honk.ogg"),
        crash: assets.load("sounds/crash.ogg"),
        splash: assets.load("sounds/splash.ogg"),
        stroke: assets.load("sounds/stroke.ogg"),
    });
}

/// Un pas à intervalle régulier quand le joueur marche, légèrement différent à chaque fois.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn footsteps(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<State<AppState>>,
    mode: Res<State<PlayerMode>>,
    (foley, swim): (Res<Foley>, Res<Swim>),
    mut rng: ResMut<GameRng>,
    player: Query<(&LinearVelocity, Option<&Humanoid>), With<Player>>,
    mut left: Local<f32>,
) {
    let speed = match (player.single(), mode.get(), state.get()) {
        // En l'air, pas de pas : le suivant attend l'atterrissage.
        (Ok((_, Some(h))), _, AppState::Playing) if h.airborne > 0.0 => return,
        _ if swim.wet() => return, // `water` s'en charge
        (Ok((v, _)), PlayerMode::OnFoot, AppState::Playing) => Vec3::new(v.x, 0.0, v.z).length(),
        _ => 0.0,
    };
    if speed < STEP_MIN_SPEED {
        *left = 0.0; // le prochain pas part tout de suite au démarrage
        return;
    }
    *left -= time.delta_secs();
    if *left > 0.0 {
        return;
    }
    *left = step_interval(speed);
    let pick = (rng.next_f32() * foley.steps.len() as f32) as usize % foley.steps.len();
    commands.spawn((
        AudioPlayer::new(foley.steps[pick].clone()),
        PlaybackSettings::DESPAWN
            .with_volume(Volume::Linear(STEP_VOLUME))
            .with_speed(0.9 + 0.2 * rng.next_f32()),
    ));
}

/// Il tombe à l'eau, il nage.
fn water(
    mut commands: Commands,
    foley: Res<Foley>,
    mut rng: ResMut<GameRng>,
    mut noises: MessageReader<WaterNoise>,
) {
    for noise in noises.read() {
        let (source, volume) = match *noise {
            WaterNoise::Splash(force) => (&foley.splash, SPLASH_VOLUME * (0.4 + 0.6 * force)),
            WaterNoise::Stroke => (&foley.stroke, STROKE_VOLUME),
            WaterNoise::Plop(_) => (&foley.stroke, PLOP_VOLUME),
        };
        commands.spawn((
            AudioPlayer::new(source.clone()),
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(volume))
                .with_speed(0.88 + 0.24 * rng.next_f32()),
        ));
    }
}

/// Klaxon d'une voiture du trafic, spatialisé là où elle se trouve.
fn honks(
    mut commands: Commands,
    time: Res<Time>,
    mut requests: MessageReader<Honk>,
    foley: Res<Foley>,
    mut rng: ResMut<GameRng>,
    cam: Query<&Transform, crate::core::MainCamera>,
    playing: Query<(), With<HonkSound>>,
    mut next_honk: Local<f32>,
) {
    *next_honk = (*next_honk - time.delta_secs()).max(0.0);
    let me = cam.single().map(|c| c.translation).ok();
    let mut busy = playing.iter().count();
    for Honk(pos) in requests.read() {
        if *next_honk > 0.0 || busy >= MAX_HONKS || me.is_none_or(|m| m.distance(*pos) > HONK_RANGE)
        {
            continue;
        }
        busy += 1;
        *next_honk = HONK_INTERVAL.0 + (HONK_INTERVAL.1 - HONK_INTERVAL.0) * rng.next_f32();
        commands.spawn((
            HonkSound,
            AudioPlayer::new(foley.honk.clone()),
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(SPATIAL_SCALE))
                .with_volume(Volume::Linear(HONK_VOLUME))
                .with_speed(0.85 + 0.3 * rng.next_f32()),
            Transform::from_translation(*pos),
        ));
    }
}

/// Vitre cassée, goupille en place, crochet cassé.
fn break_ins(mut commands: Commands, foley: Res<Foley>, mut noises: MessageReader<BreakInNoise>) {
    for noise in noises.read() {
        let (source, (volume, speed), at) = match *noise {
            BreakInNoise::Glass(at) => (&foley.crash, GLASS, Some(at)),
            BreakInNoise::Click => (&foley.steps[0], CLICK, None),
            BreakInNoise::Snap => (&foley.steps[1], SNAP, None),
        };
        let mut sound = commands.spawn((
            AudioPlayer::new(source.clone()),
            PlaybackSettings::DESPAWN
                .with_spatial(at.is_some())
                .with_spatial_scale(SpatialScale::new(SPATIAL_SCALE))
                .with_volume(Volume::Linear(volume))
                .with_speed(speed),
        ));
        if let Some(at) = at {
            sound.insert(Transform::from_translation(at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_come_faster_when_running_and_stay_bounded() {
        assert!(step_interval(5.0) < step_interval(2.0));
        assert_eq!(step_interval(100.0), STEP_INTERVAL.0);
        assert_eq!(step_interval(0.0), STEP_INTERVAL.1);
    }
}
