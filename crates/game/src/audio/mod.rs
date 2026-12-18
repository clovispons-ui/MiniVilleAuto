//! Sons : moteur de la voiture du joueur, sirènes de police spatialisées, chocs, alarmes de vol.
//!
//! API de `bevy_audio` 0.20.1 (vérifiée dans la source) :
//! - `AudioPlayer` + `PlaybackSettings` lancent un son ; une fois l'asset chargé, Bevy ajoute
//!   `AudioSink` (son normal) ou `SpatialAudioSink` (son spatial) sur la même entité.
//! - `AudioSinkPlayback::set_speed` change la vitesse de lecture, donc la hauteur du son.
//! - Spatial : un seul `SpatialListener` (posé sur la caméra). rodio atténue en 1/d², d étant la
//!   distance multipliée par `spatial_scale`, et répartit gauche/droite selon les oreilles.
//! - `GlobalVolume` ne s'applique qu'aux sons qui démarrent : les boucles (moteur, sirènes)
//!   recalculent donc leur volume à chaque image avec [`AudioSettings::master`].

mod ambience;
mod foley;
mod radio;

use avian3d::prelude::{Collisions, ComputedMass, LinearVelocity};
use bevy::audio::{SpatialScale, Volume};
use bevy::prelude::*;

use crate::core::{AppState, CrimeCommitted, DrivenBy, GameSet, Player, Police, VehicleInput};

/// Volume du moteur (avant le volume général).
const ENGINE_VOLUME: f32 = 0.25;
/// Vitesse de lecture du moteur à l'arrêt et à la vitesse maximale (1 = son d'origine).
const ENGINE_PITCH_IDLE: f32 = 0.75;
const ENGINE_PITCH_MAX: f32 = 2.0;
/// Vitesse (m/s) à laquelle le moteur atteint `ENGINE_PITCH_MAX` (`VehicleTuning::max_speed`).
const ENGINE_TOP_SPEED: f32 = 22.0;
/// Rapidité du lissage de la hauteur du moteur (1/s).
const ENGINE_SMOOTHING: f32 = 6.0;
/// Volume de l'ensemble des sirènes, partagé entre les voitures de police (3 au plus) : même
/// toutes proches, elles ne dépassent pas ce total.
const SIRENS_TOTAL_VOLUME: f32 = 0.35;
/// Échelle spatiale : plein volume à moins de 80 m, puis 1/d² en amplitude (-6 dB à 113 m,
/// -12 dB à 160 m, -18 dB à 226 m). La police apparaît entre 120 et 220 m.
const SPATIAL_SCALE: f32 = 1.0 / 80.0;
/// Écart entre les deux oreilles du `SpatialListener` (m).
const EAR_GAP: f32 = 2.0;
/// Choc : variation de vitesse minimale (m/s) dans une image (impulsion / masse).
const CRASH_MIN_DV: f32 = 3.0;
/// Variation de vitesse (m/s) qui donne le choc au volume maximal.
const CRASH_FULL_DV: f32 = 10.0;
const CRASH_VOLUME: f32 = 0.45;
/// Délai minimal entre deux chocs (s) : évite la mitraille contre un mur.
const CRASH_COOLDOWN: f32 = 0.6;
const ALARM_VOLUME: f32 = 0.3;
/// Durée de l'alarme d'une voiture volée (s).
const ALARM_SECONDS: f32 = 8.0;

/// Réglages audio, modifiables dans l'inspecteur (et plus tard dans le menu d'options, P23).
#[derive(Resource, Debug, Clone, Copy, Reflect)]
#[reflect(Resource)]
pub struct AudioSettings {
    /// Volume général, de 0 (muet) à 1.
    pub master: f32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self { master: 0.8 }
    }
}

impl AudioSettings {
    fn volume(&self, base: f32) -> Volume {
        Volume::Linear(base * self.master.clamp(0.0, 1.0))
    }
}

/// Sons chargés une fois au démarrage.
#[derive(Resource)]
struct Sounds {
    siren: Handle<AudioSource>,
    crash: Handle<AudioSource>,
    alarm: Handle<AudioSource>,
}

#[derive(Component)]
struct Engine;

#[derive(Component)]
struct Siren;

/// Alarme en cours : elle s'arrête à la fin du chrono.
#[derive(Component)]
struct Alarm(Timer);

/// Nommé `SoundPlugin` pour ne pas se confondre avec `bevy::audio::AudioPlugin`.
pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AudioSettings>()
            .register_type::<AudioSettings>()
            .add_plugins((
                ambience::AmbiencePlugin,
                foley::FoleyPlugin,
                radio::RadioPlugin,
            ))
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    sync_global_volume,
                    add_listener,
                    add_sirens,
                    siren_volume,
                    engine,
                    crash.run_if(in_state(AppState::Playing)),
                    alarms,
                )
                    .in_set(GameSet::Ui),
            );
    }
}

fn setup(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(Sounds {
        siren: assets.load("sounds/siren_loop.ogg"),
        crash: assets.load("sounds/crash.ogg"),
        alarm: assets.load("sounds/car_alarm.ogg"),
    });
    // Le moteur tourne en boucle tout le temps, muet quand le joueur est à pied.
    commands.spawn((
        Name::new("Son moteur"),
        Engine,
        AudioPlayer::new(assets.load("sounds/engine_loop.ogg")),
        PlaybackSettings::LOOP.with_volume(Volume::SILENT),
    ));
}

fn spatial() -> PlaybackSettings {
    PlaybackSettings::LOOP
        .with_spatial(true)
        .with_spatial_scale(SpatialScale::new(SPATIAL_SCALE))
}

/// Les sons ponctuels (chocs, alarmes) prennent le volume général au démarrage.
fn sync_global_volume(settings: Res<AudioSettings>, mut global: ResMut<GlobalVolume>) {
    if settings.is_changed() {
        global.volume = settings.volume(1.0);
    }
}

/// Les oreilles du joueur sont sur la caméra : on entend ce qu'on voit, à gauche comme à droite.
fn add_listener(mut commands: Commands, cameras: Query<Entity, Added<Camera3d>>) {
    for cam in &cameras {
        commands.entity(cam).insert(SpatialListener::new(EAR_GAP));
    }
}

/// Chaque voiture de police reçoit une sirène en boucle, enfant de la voiture (elle la suit et
/// disparaît avec elle).
fn add_sirens(
    mut commands: Commands,
    sounds: Res<Sounds>,
    cops: Query<Entity, (Added<Police>, With<VehicleInput>)>,
) {
    for cop in &cops {
        commands.entity(cop).with_child((
            Siren,
            AudioPlayer::new(sounds.siren.clone()),
            spatial().with_volume(Volume::SILENT), // réglé par `siren_volume`
            Transform::default(),
        ));
    }
}

fn siren_volume(
    settings: Res<AudioSettings>,
    mut sirens: Query<&mut SpatialAudioSink, With<Siren>>,
) {
    let n = sirens.iter().count().max(1) as f32;
    for mut sink in &mut sirens {
        sink.set_volume(settings.volume(SIRENS_TOTAL_VOLUME / n));
    }
}

/// Hauteur du moteur selon la vitesse (m/s) : ralenti à l'arrêt, aigu à pleine vitesse.
fn engine_pitch(speed: f32) -> f32 {
    let t = (speed.abs() / ENGINE_TOP_SPEED).clamp(0.0, 1.0);
    ENGINE_PITCH_IDLE + (ENGINE_PITCH_MAX - ENGINE_PITCH_IDLE) * t
}

/// Le moteur suit la voiture conduite par le joueur ; muet à pied ou hors partie.
fn engine(
    time: Res<Time>,
    state: Res<State<AppState>>,
    settings: Res<AudioSettings>,
    player: Query<Entity, With<Player>>,
    cars: Query<(&DrivenBy, &LinearVelocity, &VehicleInput)>,
    mut sink: Query<&mut AudioSink, With<Engine>>,
) {
    let Ok(mut sink) = sink.single_mut() else {
        return; // son pas encore chargé
    };
    let car = player.single().ok().and_then(|p| {
        cars.iter()
            .find(|(by, ..)| by.0 == p)
            .map(|(_, v, input)| (v.length(), input.throttle.abs()))
    });
    let Some((speed, throttle)) = car.filter(|_| *state.get() == AppState::Playing) else {
        sink.set_volume(Volume::SILENT);
        return;
    };
    // Accélérer fait monter un peu le régime et le volume, même à vitesse égale.
    let target = engine_pitch(speed) + 0.15 * throttle;
    let k = 1.0 - (-ENGINE_SMOOTHING * time.delta_secs()).exp();
    let pitch = sink.speed() + (target - sink.speed()) * k;
    sink.set_speed(pitch);
    sink.set_volume(settings.volume(ENGINE_VOLUME * (0.7 + 0.3 * throttle)));
}

/// Volume relatif d'un choc selon la variation de vitesse (m/s) ; `None` sous le seuil.
fn crash_loudness(dv: f32) -> Option<f32> {
    (dv >= CRASH_MIN_DV).then(|| (dv / CRASH_FULL_DV).clamp(0.3, 1.0))
}

/// Choc si l'impulsion d'un contact de la voiture du joueur, rapportée à sa masse, est forte.
fn crash(
    mut commands: Commands,
    time: Res<Time>,
    sounds: Res<Sounds>,
    collisions: Collisions,
    player: Query<Entity, With<Player>>,
    cars: Query<(Entity, &DrivenBy, &ComputedMass)>,
    mut last: Local<Option<f32>>,
) {
    let now = time.elapsed_secs();
    if last.is_some_and(|t| now - t < CRASH_COOLDOWN) {
        return;
    }
    let Ok(p) = player.single() else {
        return;
    };
    let Some((car, _, mass)) = cars.iter().find(|(_, by, _)| by.0 == p) else {
        return;
    };
    let impulse = collisions
        .collisions_with(car)
        .map(|pair| pair.total_normal_impulse_magnitude())
        .fold(0.0, f32::max);
    let Some(loudness) = crash_loudness(impulse * mass.inverse()) else {
        return;
    };
    *last = Some(now);
    commands.spawn((
        AudioPlayer::new(sounds.crash.clone()),
        PlaybackSettings::DESPAWN.with_volume(Volume::Linear(CRASH_VOLUME * loudness)),
    ));
}

/// Vol avec alarme : l'alarme hurle quelques secondes là où la voiture a été volée.
fn alarms(
    mut commands: Commands,
    time: Res<Time>,
    sounds: Res<Sounds>,
    mut crimes: MessageReader<CrimeCommitted>,
    mut running: Query<(Entity, &mut Alarm)>,
) {
    for crime in crimes.read().filter(|c| c.alarm) {
        commands.spawn((
            Name::new("Alarme"),
            Alarm(Timer::from_seconds(ALARM_SECONDS, TimerMode::Once)),
            AudioPlayer::new(sounds.alarm.clone()),
            spatial().with_volume(Volume::Linear(ALARM_VOLUME)),
            Transform::from_translation(crime.pos),
        ));
    }
    for (e, mut alarm) in &mut running {
        if alarm.0.tick(time.delta()).is_finished() {
            commands.entity(e).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_pitch_rises_with_speed_and_saturates() {
        assert_eq!(engine_pitch(0.0), ENGINE_PITCH_IDLE);
        assert!(engine_pitch(10.0) > engine_pitch(5.0));
        assert_eq!(engine_pitch(ENGINE_TOP_SPEED * 2.0), ENGINE_PITCH_MAX);
        assert_eq!(engine_pitch(-5.0), engine_pitch(5.0), "marche arrière");
    }

    #[test]
    fn crash_needs_a_real_hit_and_never_exceeds_full_volume() {
        assert_eq!(crash_loudness(CRASH_MIN_DV - 0.1), None);
        assert_eq!(crash_loudness(CRASH_MIN_DV), Some(0.3));
        assert_eq!(crash_loudness(100.0), Some(1.0));
    }

    #[test]
    fn master_volume_is_clamped() {
        let s = AudioSettings { master: 2.0 };
        assert!(matches!(s.volume(0.5), Volume::Linear(v) if v == 0.5));
    }

    /// Chaque son se décode en entier (Bevy fait `unwrap()` au premier `play` : un fichier
    /// illisible planterait le jeu à la première sirène). Les pics servent au calcul de saturation.
    #[test]
    fn every_sound_decodes() {
        use bevy::audio::Decodable;
        for name in [
            "engine_loop",
            "siren_loop",
            "car_alarm",
            "crash",
            "ambience_day",
            "ambience_night",
            "rain_loop",
            "honk",
            "step_1",
            "step_2",
            "step_3",
            "step_4",
        ] {
            let path = format!(
                "{}/../../assets/sounds/{name}.ogg",
                env!("CARGO_MANIFEST_DIR")
            );
            let bytes = std::fs::read(&path).expect("son présent dans assets/sounds");
            let source = AudioSource {
                bytes: bytes.into(),
            };
            let (n, peak) = source
                .decoder()
                .fold((0usize, 0f32), |(n, p), x| (n + 1, p.max(x.abs())));
            println!("{name}: {n} échantillons, pic {peak:.2}");
            assert!(n > 10_000 && peak > 0.0, "{name}");
        }
    }
}
