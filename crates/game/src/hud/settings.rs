//! Options du joueur (qualité, volume, sensibilité de la souris), lues et écrites dans
//! `$HOME/.local/share/minivilleauto/settings.json`. Un fichier absent ou abîmé donne les valeurs
//! par défaut ; chaque valeur est bornée.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::audio::AudioSettings;
use crate::map::Quality;
use crate::player::MouseSensitivity;

pub const VOLUME_STEP: f32 = 0.1;
pub const SENSITIVITY_STEP: f32 = 0.25;
pub const SENSITIVITY_MIN: f32 = 0.25;
pub const SENSITIVITY_MAX: f32 = 3.0;

/// Les trois options, telles qu'enregistrées.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub quality: Quality,
    /// 0 à 1.
    pub volume: f32,
    /// Multiplicateur, de `SENSITIVITY_MIN` à `SENSITIVITY_MAX`.
    pub sensitivity: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            quality: Quality::default(),
            volume: AudioSettings::default().master,
            sensitivity: 1.0,
        }
    }
}

/// Lit le JSON ; chaque champ absent, illisible ou hors bornes prend sa valeur par défaut ou est borné.
pub fn parse(text: &str) -> Settings {
    let d = Settings::default();
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let num = |key: &str, default: f32, min: f32, max: f32| {
        v.get(key)
            .and_then(Value::as_f64)
            .map_or(default, |x| (x as f32).clamp(min, max))
    };
    Settings {
        quality: v
            .get("quality")
            .and_then(Value::as_str)
            .and_then(Quality::from_name)
            .unwrap_or(d.quality),
        volume: num("volume", d.volume, 0.0, 1.0),
        sensitivity: num(
            "mouse_sensitivity",
            d.sensitivity,
            SENSITIVITY_MIN,
            SENSITIVITY_MAX,
        ),
    }
}

pub fn to_json(s: &Settings) -> String {
    let v = json!({ "quality": s.quality.name(), "volume": s.volume, "mouse_sensitivity": s.sensitivity });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// Avance (`dir` = 1) ou recule (-1) d'un pas, borné ; `wrap` : au-delà d'un bord, on repart de l'autre.
pub fn step(value: f32, dir: i32, step: f32, min: f32, max: f32, wrap: bool) -> f32 {
    let next = ((value + dir as f32 * step) / step).round() * step;
    if wrap && next > max + 1e-3 {
        min
    } else if wrap && next < min - 1e-3 {
        max
    } else {
        next.clamp(min, max)
    }
}

fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".local/share/minivilleauto/settings.json"))
}

fn read(path: &Path) -> Settings {
    std::fs::read_to_string(path).map_or_else(|_| Settings::default(), |t| parse(&t))
}

fn write(path: &Path, s: &Settings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, to_json(s))
}

/// Qualité à enregistrer : celle du fichier, puis celle choisie dans les réglages. La qualité en
/// cours peut venir d'une option de lancement ou d'une ville sans Cinéma : elle ne s'enregistre pas.
#[derive(Resource, Default)]
pub struct SavedQuality(pub Quality);

/// Au lancement : options lues et posées dans les ressources des autres plugins
/// (`--low` passe après et garde la priorité).
pub fn insert(app: &mut App) {
    let s = path().as_deref().map_or_else(Settings::default, read);
    app.insert_resource(s.quality)
        .insert_resource(SavedQuality(s.quality))
        .insert_resource(AudioSettings { master: s.volume })
        .insert_resource(MouseSensitivity(s.sensitivity));
}

/// Options courantes, lues dans les ressources.
pub fn current(q: Quality, audio: &AudioSettings, sens: MouseSensitivity) -> Settings {
    Settings {
        quality: q,
        volume: audio.master,
        sensitivity: sens.0,
    }
}

pub fn save(s: &Settings) {
    match path() {
        Some(p) => {
            if let Err(e) = write(&p, s) {
                warn!("Options non enregistrées dans {}: {e}", p.display());
            }
        }
        None => warn!("HOME absent : options non enregistrées"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_broken_file_gives_defaults() {
        assert_eq!(parse(""), Settings::default());
        assert_eq!(parse("{ pas du json"), Settings::default());
        assert_eq!(parse("{\"volume\": \"fort\"}"), Settings::default());
    }

    #[test]
    fn every_quality_is_read_back_and_old_files_keep_working() {
        for q in Quality::ALL {
            let s = parse(&to_json(&Settings {
                quality: q,
                ..Settings::default()
            }));
            assert_eq!(s.quality, q);
        }
        // Un fichier d'avant P56 : « Medium » reste Moyenne ; une qualité inconnue prend la valeur par défaut.
        assert_eq!(parse(r#"{"quality":"Medium"}"#).quality, Quality::Medium);
        assert_eq!(parse(r#"{"quality":"???"}"#).quality, Quality::default());
    }

    #[test]
    fn values_are_clamped() {
        let s = parse(r#"{"quality":"Low","volume":4.0,"mouse_sensitivity":0.01}"#);
        assert_eq!(s.quality, Quality::Low);
        assert_eq!(s.volume, 1.0);
        assert_eq!(s.sensitivity, SENSITIVITY_MIN);
    }

    #[test]
    fn round_trip_through_a_file() {
        let dir = std::env::temp_dir().join(format!("mva-settings-{}", std::process::id()));
        let p = dir.join("sub/settings.json");
        let s = Settings {
            quality: Quality::Ultra,
            volume: 0.3,
            sensitivity: 1.75,
        };
        write(&p, &s).expect("écriture dans le dossier temporaire");
        assert_eq!(read(&p), s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn step_rounds_clamps_and_wraps() {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-5;
        assert!(close(step(0.8, 1, 0.1, 0.0, 1.0, false), 0.9));
        assert!(close(step(0.83, -1, 0.1, 0.0, 1.0, false), 0.7));
        assert!(close(step(1.0, 1, 0.1, 0.0, 1.0, false), 1.0));
        assert!(close(step(1.0, 1, 0.1, 0.0, 1.0, true), 0.0));
        assert!(close(step(0.0, -1, 0.1, 0.0, 1.0, true), 1.0));
        assert!(close(step(0.25, -1, 0.25, 0.25, 3.0, false), 0.25));
    }
}
