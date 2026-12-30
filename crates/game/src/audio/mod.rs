//! Sons : moteurs proches, sirènes de police spatialisées, chocs, alarmes de vol.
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
mod busker;
mod chase;
mod echo;
mod foley;
mod police_radio;
mod radio;
pub(crate) mod voices;

use avian3d::prelude::{Collisions, ComputedMass, LinearVelocity};
use bevy::audio::{AudioSinkPlayback, SpatialAudioSink, SpatialScale, Volume};
use bevy::prelude::*;

use crate::combat::LifeCinematic;
use crate::core::{
    AppState, CrimeCommitted, DrivenBy, GameSet, Player, Police, Traffic, Vehicle, VehicleHealth,
    VehicleInput, WantedLevel,
};
use crate::vehicle::{Handling, VehicleTuning};

/// Volume du moteur (avant le volume général).
const ENGINE_VOLUME: f32 = 0.25;
/// Vitesse de lecture du moteur au ralenti et au régime maximal (1 = son d'origine).
const ENGINE_PITCH_IDLE: f32 = 0.75;
const ENGINE_PITCH_MAX: f32 = 2.0;
const ENGINE_GEAR_COUNT: u8 = 5;
const ENGINE_SHIFT_CUT: f32 = 0.085;
const ENGINE_VOICES: usize = 6;
/// Rapidité du lissage de la hauteur du moteur (1/s).
const ENGINE_SMOOTHING: f32 = 6.0;
/// Volume de l'ensemble des sirènes, partagé entre les voitures de police (3 au plus) : même
/// toutes proches, elles ne dépassent pas ce total.
const SIRENS_TOTAL_VOLUME: f32 = 0.35;
/// Échelle spatiale : plein volume à moins de 80 m, puis 1/d² en amplitude (-6 dB à 113 m,
/// -12 dB à 160 m, -18 dB à 226 m). La police apparaît entre 120 et 220 m.
pub(crate) const SPATIAL_SCALE: f32 = 1.0 / 80.0;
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
    pub(crate) fn volume(&self, base: f32) -> Volume {
        Volume::Linear(base * self.master.clamp(0.0, 1.0))
    }
}

/// Sons chargés une fois au démarrage.
#[derive(Resource)]
struct Sounds {
    engine: Handle<AudioSource>,
    siren: Handle<AudioSource>,
    crash: Handle<AudioSource>,
    alarm: Handle<AudioSource>,
}

#[derive(Component, Default)]
struct Engine {
    gear: u8,
    shift_cut: f32,
}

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
                busker::plugin,
                chase::ChasePlugin,
                echo::EchoPlugin,
                foley::FoleyPlugin,
                police_radio::PoliceRadioPlugin,
                radio::RadioPlugin,
                voices::VoiceBudgetPlugin,
            ))
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    sync_global_volume,
                    add_listener,
                    add_sirens,
                    siren_volume,
                    (engine, scooter),
                    crash.run_if(in_state(AppState::Playing)),
                    alarms,
                )
                    .in_set(GameSet::Ui),
            );
    }
}

fn setup(mut commands: Commands, assets: Res<AssetServer>) {
    // Les boucles spatiales ne sont créées que pour les six voitures les plus proches.
    let engine = assets.load("sounds/engine_loop.ogg");
    commands.insert_resource(Sounds {
        engine,
        siren: assets.load("sounds/siren_loop.ogg"),
        crash: assets.load("sounds/crash.ogg"),
        alarm: assets.load("sounds/car_alarm.ogg"),
    });
}

fn spatial() -> PlaybackSettings {
    PlaybackSettings::LOOP
        .with_spatial(true)
        .with_spatial_scale(SpatialScale::new(SPATIAL_SCALE))
}

/// Les sons ponctuels (chocs, tirs, alarmes) prennent le volume général au démarrage : ne pas le
/// remultiplier dans leur `PlaybackSettings`, il compterait deux fois.
fn sync_global_volume(
    settings: Res<AudioSettings>,
    cinematic: Res<LifeCinematic>,
    mut global: ResMut<GlobalVolume>,
) {
    if settings.is_changed() || cinematic.is_changed() {
        global.volume = settings.volume(cinematic.0.audio_gain());
    }
}

/// Les oreilles du joueur sont sur la caméra : on entend ce qu'on voit, à gauche comme à droite.
fn add_listener(
    mut commands: Commands,
    cameras: Query<Entity, (Added<Camera3d>, crate::core::MainCamera)>,
) {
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
    cinematic: Res<LifeCinematic>,
    wanted: Res<WantedLevel>,
    camera: Single<&Transform, crate::core::MainCamera>,
    police: Query<(&Transform, &LinearVelocity, Option<&VehicleHealth>), With<Police>>,
    mut sirens: Query<(&ChildOf, &mut SpatialAudioSink), With<Siren>>,
) {
    // Une épave, ou une voiture laissée là une fois la police semée, se tait.
    let on = |cop: Entity| {
        wanted.stars > 0
            && police
                .get(cop)
                .is_ok_and(|(.., hp)| hp.is_none_or(|h| h.hp > 0.0))
    };
    let n = sirens.iter().filter(|(c, _)| on(c.parent())).count().max(1) as f32;
    for (parent, mut sink) in &mut sirens {
        if !on(parent.parent()) {
            sink.set_volume(Volume::SILENT);
            continue;
        }
        sink.set_volume(settings.volume(SIRENS_TOTAL_VOLUME / n * cinematic.0.audio_gain()));
        if let Ok((transform, velocity, _)) = police.get(parent.parent()) {
            let toward_listener = camera.translation - transform.translation;
            sink.set_speed(doppler_ratio(
                velocity.0,
                toward_listener.normalize_or_zero(),
            ));
        }
    }
}

const SPEED_OF_SOUND: f32 = 343.0;
const DOPPLER_SPEED_RANGE: (f32, f32) = (0.88, 1.12);

fn doppler_ratio(source_velocity: Vec3, toward_listener: Vec3) -> f32 {
    let radial_speed = source_velocity.dot(toward_listener);
    (SPEED_OF_SOUND / (SPEED_OF_SOUND - radial_speed))
        .clamp(DOPPLER_SPEED_RANGE.0, DOPPLER_SPEED_RANGE.1)
}

/// Rapport virtuel (1 à 5) à partir de la vitesse maximale du modèle.
fn engine_gear(speed: f32, max_speed: f32) -> u8 {
    (((speed.abs() / max_speed.max(1.0)).clamp(0.0, 1.0) * f32::from(ENGINE_GEAR_COUNT)).floor()
        as u8)
        .saturating_add(1)
        .min(ENGINE_GEAR_COUNT)
}

/// Hauteur du moteur dans le rapport courant.
fn engine_pitch(speed: f32, max_speed: f32, gear: u8) -> f32 {
    let ratio = (speed.abs() / max_speed.max(1.0)).clamp(0.0, 1.0);
    let low = f32::from(gear.saturating_sub(1)) / f32::from(ENGINE_GEAR_COUNT);
    let high = f32::from(gear.min(ENGINE_GEAR_COUNT)) / f32::from(ENGINE_GEAR_COUNT);
    let progress = ((ratio - low) / (high - low).max(0.001)).clamp(0.0, 1.0);
    ENGINE_PITCH_IDLE + (ENGINE_PITCH_MAX - ENGINE_PITCH_IDLE) * progress
}

/// Gère des boucles moteur spatiales pour les six voitures actives les plus proches.
fn engine(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<State<AppState>>,
    settings: Res<AudioSettings>,
    cinematic: Res<LifeCinematic>,
    sounds: Res<Sounds>,
    tuning: Res<VehicleTuning>,
    player: Query<(Entity, &Transform), With<Player>>,
    cars: Query<
        (
            Entity,
            &Transform,
            &LinearVelocity,
            Option<&VehicleInput>,
            Option<&DrivenBy>,
            Option<&Handling>,
            Option<&VehicleHealth>,
            (Has<Traffic>, Has<Police>),
        ),
        Or<(With<Vehicle>, With<Police>)>,
    >,
    mut engines: Query<(Entity, &ChildOf, &mut Engine, Option<&mut SpatialAudioSink>)>,
) {
    let playing = *state.get() == AppState::Playing;
    let Ok((player_entity, player_transform)) = player.single() else {
        for (engine, ..) in &mut engines {
            commands.entity(engine).despawn();
        }
        return;
    };
    let cars_snapshot: Vec<_> = cars.iter().collect();
    let listener = cars_snapshot
        .iter()
        .find(|(_, _, _, _, driver, ..)| driver.is_some_and(|driver| driver.0 == player_entity))
        .map_or(player_transform.translation, |(_, tf, ..)| tf.translation);
    let mut selected: Vec<_> = if playing {
        cars_snapshot
            .iter()
            .filter(|(_, _, _, input, driver, _, health, (traffic, police))| {
                // Ni les voitures garées, ni les épaves : seulement un moteur qui tourne.
                let manned = driver.is_some() || *traffic || *police;
                input.is_some() && manned && health.is_none_or(|h| h.hp > 0.0)
            })
            .map(|(car, tf, ..)| (tf.translation.distance_squared(listener), *car))
            .collect()
    } else {
        Vec::new()
    };
    selected.sort_by(|a, b| a.0.total_cmp(&b.0));
    selected.truncate(ENGINE_VOICES);
    let selected_cars: Vec<Entity> = selected.iter().map(|(_, car)| *car).collect();
    let existing: Vec<Entity> = engines
        .iter()
        .map(|(_, parent, ..)| parent.parent())
        .collect();
    for car in &selected_cars {
        if !existing.contains(car) {
            commands.entity(*car).with_child((
                Engine::default(),
                AudioPlayer::new(sounds.engine.clone()),
                spatial().with_volume(Volume::SILENT),
                Transform::default(),
            ));
        }
    }

    for (entity, parent, mut engine, sink) in &mut engines {
        let car = parent.parent();
        if !selected_cars.contains(&car) || cars.get(car).is_err() {
            commands.entity(entity).despawn();
            continue;
        }
        let Some(mut sink) = sink else {
            continue;
        };
        let Ok((_, transform, velocity, input, _, handling, ..)) = cars.get(car) else {
            sink.set_volume(Volume::SILENT);
            continue;
        };
        let car_tuning = handling.map_or_else(|| tuning.clone(), |h| tuning.with(h));
        let speed = velocity.length();
        let gear = engine_gear(speed, car_tuning.max_speed);
        if engine.gear != 0 && engine.gear != gear {
            engine.shift_cut = ENGINE_SHIFT_CUT;
        }
        engine.gear = gear;
        engine.shift_cut = (engine.shift_cut - time.delta_secs()).max(0.0);
        if engine.shift_cut > 0.0 {
            sink.set_volume(Volume::SILENT);
            continue;
        }
        let throttle = input.map_or(0.0, |input| input.throttle.abs());
        let target = engine_pitch(speed, car_tuning.max_speed, gear) + 0.15 * throttle;
        let k = 1.0 - (-ENGINE_SMOOTHING * time.delta_secs()).exp();
        sink.set_speed(sink.speed() + (target - sink.speed()) * k);
        let distance = transform.translation.distance(listener);
        let distance_gain = (1.0 - distance / 180.0).clamp(0.0, 1.0);
        sink.set_volume(settings.volume(
            ENGINE_VOLUME * (0.7 + 0.3 * throttle) * distance_gain * cinematic.0.audio_gain(),
        ));
    }
}

/// Le moteur du scooter que conduit le joueur : la boucle des voitures, plus aiguë et plus discrète.
#[derive(Component)]
struct ScooterVoice;

/// Vitesse de lecture et volume du moteur d'un scooter, à l'arrêt puis à fond.
const SCOOTER_PITCH: (f32, f32) = (1.55, 2.7);
const SCOOTER_VOLUME: (f32, f32) = (0.25, 0.6);

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn scooter(
    mut commands: Commands,
    time: Res<Time>,
    state: Res<State<AppState>>,
    settings: Res<AudioSettings>,
    cinematic: Res<LifeCinematic>,
    sounds: Res<Sounds>,
    riding: Res<crate::player::bike::Riding>,
    mut voices: Query<(Entity, Option<&mut AudioSink>), With<ScooterVoice>>,
) {
    let ride = riding
        .0
        .filter(|r| r.kind == crate::player::bike::BikeKind::Scooter)
        .filter(|_| *state.get() == AppState::Playing);
    let Some(ride) = ride else {
        for (voice, _) in &voices {
            commands.entity(voice).despawn();
        }
        return;
    };
    if voices.is_empty() {
        commands.spawn((
            ScooterVoice,
            AudioPlayer::new(sounds.engine.clone()),
            PlaybackSettings::LOOP.with_volume(Volume::SILENT),
        ));
    }
    let rev = (ride.motion.speed.abs() / ride.kind.specs().top).clamp(0.0, 1.0);
    let loud = (0.6 * rev + 0.4 * ride.gas).min(1.0);
    let mix = |(lo, hi): (f32, f32), t: f32| lo + (hi - lo) * t;
    for (_, sink) in &mut voices {
        let Some(mut sink) = sink else { continue };
        let k = 1.0 - (-ENGINE_SMOOTHING * time.delta_secs()).exp();
        let target = mix(SCOOTER_PITCH, rev) + 0.2 * ride.gas;
        sink.set_speed(sink.speed() + (target - sink.speed()) * k);
        sink.set_volume(
            settings.volume(ENGINE_VOLUME * mix(SCOOTER_VOLUME, loud) * cinematic.0.audio_gain()),
        );
    }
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
    settings: Res<AudioSettings>,
    cinematic: Res<LifeCinematic>,
    mut crimes: MessageReader<CrimeCommitted>,
    mut running: Query<(Entity, &mut Alarm, Option<&mut SpatialAudioSink>)>,
) {
    for crime in crimes.read().filter(|c| c.alarm) {
        commands.spawn((
            Name::new("Alarme"),
            DespawnOnExit(AppState::Playing),
            Alarm(Timer::from_seconds(ALARM_SECONDS, TimerMode::Once)),
            AudioPlayer::new(sounds.alarm.clone()),
            spatial().with_volume(settings.volume(ALARM_VOLUME * cinematic.0.audio_gain())),
            Transform::from_translation(crime.pos),
        ));
    }
    for (e, mut alarm, sink) in &mut running {
        if let Some(mut sink) = sink {
            sink.set_volume(settings.volume(ALARM_VOLUME * cinematic.0.audio_gain()));
        }
        if alarm.0.tick(time.delta()).is_finished() {
            commands.entity(e).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_has_five_gears_and_each_has_a_pitch_range() {
        assert_eq!(engine_gear(0.0, 22.0), 1);
        assert_eq!(engine_gear(22.0, 22.0), 5);
        assert_eq!(engine_pitch(0.0, 22.0, 1), ENGINE_PITCH_IDLE);
        assert!(engine_pitch(22.0, 22.0, 5) > engine_pitch(18.0, 22.0, 5));
        assert_eq!(engine_pitch(22.0, 22.0, 5), engine_pitch(44.0, 22.0, 5));
        assert_eq!(
            engine_pitch(-5.0, 22.0, 2),
            engine_pitch(5.0, 22.0, 2),
            "marche arrière"
        );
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
            "thunder",
            "splash",
            "stroke",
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
