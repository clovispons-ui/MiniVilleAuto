//! Ambiance de la ville (P36) : trafic le jour, nuit calme, pluie. Trois boucles tournent en
//! permanence ; seuls leurs volumes changent, selon l'heure (`TimeOfDay`) et la pluie (`Weather`).

use bevy::audio::Volume;
use bevy::prelude::*;

use super::AudioSettings;
use crate::combat::LifeCinematic;
use crate::core::{AppState, PlayerMode, TimeOfDay};
use crate::world::Weather;

/// Volumes de base (avant le volume général). Mesurés pour rester sous le moteur (0,25) et la
/// sirène : on entend la ville sans qu'elle couvre le reste.
const DAY_VOLUME: f32 = 0.35;
const NIGHT_VOLUME: f32 = 0.30;
const RAIN_VOLUME: f32 = 0.40;
/// Dans une voiture, les bruits de la rue sont étouffés.
const INSIDE_CAR: f32 = 0.55;
/// Sous un grand toit (aérogare, hangar), aussi.
const UNDER_ROOF: f32 = 0.4;
/// Rapidité du lissage des volumes (1/s) : un changement d'heure ou de météo ne claque pas.
const SMOOTHING: f32 = 1.5;
const DRIFT_AMOUNT: f32 = 0.035;

/// Les trois boucles et leur volume courant.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Bed {
    Day,
    Night,
    Rain,
}

/// Volume atteint (0 à 1) par chaque lit sonore ; lissé dans `Level`.
#[derive(Component, Default)]
struct Level(f32);

/// Jour (1) ou nuit (0) : passage progressif de 5 h à 8 h et de 19 h à 22 h.
pub fn daylight(hours: f32) -> f32 {
    let ramp = |a: f32, b: f32, h: f32| ((h - a) / (b - a)).clamp(0.0, 1.0);
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    smooth(ramp(5.0, 8.0, hours)) * (1.0 - smooth(ramp(19.0, 22.0, hours)))
}

/// Volume visé (0 à 1) de chaque lit : `(jour, nuit, pluie)`. La pluie couvre un peu la ville.
pub fn mix(hours: f32, rain: f32) -> (f32, f32, f32) {
    let rain = rain.clamp(0.0, 1.0);
    let day = daylight(hours);
    let cover = 1.0 - 0.45 * rain;
    (day * cover, (1.0 - day) * cover, rain.sqrt())
}

pub struct AmbiencePlugin;

impl Plugin for AmbiencePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_beds)
            .add_systems(Update, set_levels.in_set(crate::core::GameSet::Ui));
    }
}

fn spawn_beds(mut commands: Commands, assets: Res<AssetServer>) {
    for (bed, file) in [
        (Bed::Day, "sounds/ambience_day.ogg"),
        (Bed::Night, "sounds/ambience_night.ogg"),
        (Bed::Rain, "sounds/rain_loop.ogg"),
    ] {
        commands.spawn((
            Name::new(format!("Ambiance {bed:?}")),
            bed,
            Level::default(),
            AudioPlayer::new(assets.load(file)),
            PlaybackSettings::LOOP.with_volume(Volume::SILENT),
        ));
    }
}

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn set_levels(
    time: Res<Time>,
    state: Res<State<AppState>>,
    mode: Res<State<PlayerMode>>,
    tod: Res<TimeOfDay>,
    weather: Res<Weather>,
    settings: Res<AudioSettings>,
    cinematic: Res<LifeCinematic>,
    cam: Query<&Transform, crate::core::MainCamera>,
    room: Res<crate::interior::Inside>,
    mut beds: Query<(&Bed, &mut Level, &mut AudioSink)>,
) {
    let playing = *state.get() == AppState::Playing;
    let (day, night, rain) = mix(tod.hours, weather.rain);
    let inside = if *mode.get() == PlayerMode::Driving {
        INSIDE_CAR
    } else if room.0.is_some()
        || cam
            .single()
            .is_ok_and(|c| crate::airfield::sheltered(c.translation))
    {
        UNDER_ROOF
    } else {
        1.0
    };
    let k = 1.0 - (-SMOOTHING * time.delta_secs()).exp();
    for (bed, mut level, mut sink) in &mut beds {
        let (target, base) = match bed {
            Bed::Day => (day, DAY_VOLUME),
            Bed::Night => (night, NIGHT_VOLUME),
            Bed::Rain => (rain, RAIN_VOLUME),
        };
        let target = if playing {
            target * inside * ambience_drift(time.elapsed_secs())
        } else {
            0.0
        };
        level.0 += (target - level.0) * k;
        sink.set_volume(Volume::Linear(
            base * level.0 * settings.master.clamp(0.0, 1.0) * cinematic.0.audio_gain(),
        ));
    }
}

fn ambience_drift(seconds: f32) -> f32 {
    (1.0 + DRIFT_AMOUNT * (seconds * 0.13).sin()
        + DRIFT_AMOUNT * 0.45 * (seconds * 0.047 + 1.7).sin())
    .clamp(1.0 - DRIFT_AMOUNT * 1.45, 1.0 + DRIFT_AMOUNT * 1.45)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_is_loud_at_noon_and_night_at_midnight() {
        assert_eq!(daylight(12.0), 1.0);
        assert_eq!(daylight(0.0), 0.0);
        assert_eq!(daylight(3.0), 0.0);
        let (d, n, _) = mix(12.0, 0.0);
        assert_eq!((d, n), (1.0, 0.0));
        let (d, n, _) = mix(1.0, 0.0);
        assert_eq!((d, n), (0.0, 1.0));
    }

    #[test]
    fn dawn_and_dusk_crossfade_smoothly() {
        let mut last = daylight(5.0);
        for i in 1..=30 {
            let d = daylight(5.0 + i as f32 * 0.1);
            assert!(d >= last, "monte à l'aube");
            last = d;
        }
        assert!((daylight(6.5) - 0.5).abs() < 1e-5);
        assert!((daylight(20.5) - 0.5).abs() < 1e-5);
        let (d, n, _) = mix(6.5, 0.0);
        assert!((d + n - 1.0).abs() < 1e-5, "le total reste constant");
    }

    #[test]
    fn rain_adds_its_bed_and_dims_the_city() {
        let (d0, _, r0) = mix(12.0, 0.0);
        let (d1, _, r1) = mix(12.0, 1.0);
        assert_eq!(r0, 0.0);
        assert_eq!(r1, 1.0);
        assert!(d1 < d0);
        assert_eq!(mix(12.0, 7.0), mix(12.0, 1.0), "borné");
    }

    #[test]
    fn ambience_drift_stays_subtle_and_varies_over_time() {
        let start = ambience_drift(0.0);
        assert!((0.94..=1.06).contains(&start));
        assert!((0.94..=1.06).contains(&ambience_drift(37.0)));
        assert_ne!(start, ambience_drift(37.0));
    }
}
