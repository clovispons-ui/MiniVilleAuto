//! Sauvegarde de la partie : un fichier par ville dans `$HOME/.local/share/minivilleauto/`
//! (positions et planques n'ont de sens que dans leur ville). Même principe que
//! `hud/settings.rs` : `parse` accepte n'importe quel texte (fichier absent ou abîmé = pas de
//! sauvegarde), chaque valeur est bornée, `to_json` écrit le fichier.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::estate::Gear;
use crate::combat::rules::WEAPONS;

/// Version du format ; un fichier d'une autre version est ignoré.
pub const VERSION: u32 = 1;

/// Plafond d'argent (€) : évite un débordement si le fichier est trafiqué.
pub const MAX_MONEY: u32 = 999_999_999;

/// Ce qu'on retrouve en cliquant sur « Continuer ».
#[derive(Debug, Clone, PartialEq)]
pub struct SaveData {
    pub money: u32,
    /// Position `[x, z]` du joueur (ou de sa voiture) à la sauvegarde.
    pub pos: [f32; 2],
    /// Heure du jeu, de 0 à 24.
    pub hours: f32,
    /// Propriétés achetées (P40) : identifiants.
    pub properties: Vec<String>,
    /// Véhicules rangés au garage (P39) : `planque:modèle:peinture`.
    pub garage: Vec<String>,
    /// Objets et tenue (P40).
    pub gear: Gear,
    /// Missions terminées : identifiants. Absentes d'une sauvegarde plus ancienne : aucune.
    pub missions: Vec<String>,
}

/// Lit le JSON. `None` si le texte n'est pas une sauvegarde de cette version.
pub fn parse(text: &str) -> Option<SaveData> {
    let v: Value = serde_json::from_str(text).ok()?;
    if v.get("version")?.as_u64()? != u64::from(VERSION) {
        return None;
    }
    let num = |key: &str| v.get(key).and_then(Value::as_f64);
    let pos = v.get("pos")?.as_array()?;
    let coord = |i: usize| {
        pos.get(i)
            .and_then(Value::as_f64)
            .filter(|c| c.is_finite() && c.abs() < 1e6)
    };
    let list = |key: &str| -> Vec<String> {
        v.get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let count = |key: &str| {
        num(key)
            .filter(|n| n.is_finite())
            .map_or(0, |n| n.clamp(0.0, 1e9) as u32)
    };
    let ammo = {
        let a = v.get("ammo").and_then(Value::as_array);
        std::array::from_fn(|i| {
            a.and_then(|a| a.get(i))
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
                .map_or(0, |n| n.clamp(0.0, 1e9) as u32)
        })
    };
    let has_loaded = v.get("loaded").and_then(Value::as_array).is_some();
    let loaded = if has_loaded {
        let a = v.get("loaded").and_then(Value::as_array);
        std::array::from_fn(|i| {
            a.and_then(|a| a.get(i))
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
                .map_or(0, |n| n.clamp(0.0, 1e9) as u32)
        })
    } else {
        std::array::from_fn(|i| ammo[i].min(WEAPONS[i].magazine_size))
    };
    let gear = Gear {
        medkits: count("medkits"),
        snacks: count("snacks"),
        wardrobe: if v.get("wardrobe").is_some() {
            count("wardrobe")
        } else {
            1
        },
        outfit: count("outfit") as usize,
        arms: count("arms"),
        trunk: count("trunk"),
        ammo,
        loaded,
        mask: v.get("mask").and_then(Value::as_bool).unwrap_or(false),
        masked: false,
        picks: count("picks"),
        views: count("views"),
        manners: v
            .get("manners")
            .and_then(Value::as_i64)
            .map_or(0, |m| m.clamp(-100, 100) as i32),
        range: count("range"),
    }
    .sanitized();
    Some(SaveData {
        money: num("money")?.clamp(0.0, f64::from(MAX_MONEY)) as u32,
        pos: [coord(0)? as f32, coord(1)? as f32],
        // Trop grand pour un `f32`, le nombre devient infini puis NaN : heure du matin par défaut.
        hours: Some((num("hours")? as f32).rem_euclid(24.0))
            .filter(|h| h.is_finite())
            .unwrap_or(crate::core::TimeOfDay::default().hours),
        properties: list("properties"),
        garage: list("garage"),
        gear,
        missions: list("missions"),
    })
}

pub fn to_json(s: &SaveData) -> String {
    let v = json!({
        "version": VERSION,
        "money": s.money,
        "pos": s.pos,
        "hours": s.hours,
        "properties": s.properties,
        "garage": s.garage,
        "medkits": s.gear.medkits,
        "snacks": s.gear.snacks,
        "wardrobe": s.gear.wardrobe,
        "outfit": s.gear.outfit,
        "arms": s.gear.arms,
        "trunk": s.gear.trunk,
        "ammo": s.gear.ammo,
        "loaded": s.gear.loaded,
        "mask": s.gear.mask,
        "picks": s.gear.picks,
        "views": s.gear.views,
        "manners": s.gear.manners,
        "range": s.gear.range,
        "missions": s.missions,
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// Fichier de données `stem` d'une ville : `save_<id>.json`, ou `save.json` si `legacy`.
fn file_name(stem: &str, id: &str, legacy: bool) -> String {
    if legacy {
        format!("{stem}.json")
    } else {
        format!("{stem}_{id}.json")
    }
}

/// Chemin du fichier `stem` (`save`, `records`) de la ville en cours.
pub fn city_file(stem: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let city = crate::city::profile();
    Some(
        PathBuf::from(home)
            .join(".local/share/minivilleauto")
            .join(file_name(stem, &city.id, city.legacy_save)),
    )
}

pub fn path() -> Option<PathBuf> {
    city_file("save")
}

pub fn read(path: &Path) -> Option<SaveData> {
    parse(&std::fs::read_to_string(path).ok()?)
}

/// Écrit dans un fichier temporaire puis le renomme : une coupure en pleine écriture ne laisse
/// jamais une sauvegarde à moitié écrite.
pub fn write(path: &Path, s: &SaveData) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, to_json(s))?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SaveData {
        SaveData {
            money: 4200,
            pos: [-138.5, 12.25],
            hours: 17.5,
            properties: vec!["flat_cours_tourny".into()],
            garage: vec!["sedan".into(), "race".into()],
            gear: Gear {
                medkits: 2,
                snacks: 5,
                wardrobe: 0b11,
                outfit: 1,
                arms: 0b101,
                trunk: 0b100,
                ammo: [12, 0, 7, 0, 0, 0, 0, 0],
                loaded: [6, 0, 4, 0, 0, 0, 0, 0],
                mask: true,
                masked: false,
                picks: 2,
                views: 41_000,
                manners: -12,
                range: 96,
            },
            missions: vec!["colis_du_quai".into()],
        }
    }

    #[test]
    fn json_roundtrip() {
        let s = sample();
        assert_eq!(parse(&to_json(&s)), Some(s));
    }

    #[test]
    fn garbage_is_not_a_save() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("n'importe quoi"), None);
        assert_eq!(parse("{}"), None);
        assert_eq!(
            parse(r#"{"version": 99, "money": 1, "pos": [0,0], "hours": 1}"#),
            None
        );
        assert_eq!(
            parse(r#"{"version": 1, "money": 1, "pos": [0], "hours": 1}"#),
            None
        );
        assert_eq!(
            parse(r#"{"version": 1, "money": "x", "pos": [0,0], "hours": 1}"#),
            None
        );
    }

    #[test]
    fn old_three_weapon_save_loads_the_existing_ammo_into_magazines() {
        let save =
            parse(r#"{"version":1,"money":0,"pos":[0,0],"hours":12,"arms":7,"ammo":[24,60,16]}"#)
                .expect("ancienne sauvegarde");
        assert_eq!(save.gear.ammo, [24, 60, 16, 0, 0, 0, 0, 0]);
        assert_eq!(save.gear.loaded, [12, 30, 8, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn each_city_has_its_own_file_and_the_first_one_keeps_the_old_name() {
        assert_eq!(file_name("save", "a", true), "save.json");
        assert_eq!(file_name("save", "b", false), "save_b.json");
        assert_eq!(file_name("records", "b", false), "records_b.json");
    }

    #[test]
    fn values_are_clamped() {
        let s = parse(
            r#"{"version": 1, "money": -50, "pos": [1, 2], "hours": 49.0, "garage": ["a", 3, "b"]}"#,
        )
        .expect("lisible");
        assert_eq!(s.money, 0);
        assert!((s.hours - 1.0).abs() < 1e-4, "{}", s.hours);
        assert_eq!(
            s.garage,
            vec!["a", "b"],
            "les éléments illisibles sont ignorés"
        );
        assert!(s.properties.is_empty());
        assert_eq!(
            s.gear,
            Gear::default(),
            "un ancien fichier n'a pas d'objets"
        );
        let rich =
            parse(r#"{"version": 1, "money": 1e15, "pos": [1, 2], "hours": 1}"#).expect("lisible");
        assert_eq!(rich.money, MAX_MONEY);
    }

    #[test]
    fn file_roundtrip_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("mva-save-{}", std::process::id()));
        let path = dir.join("sub/save.json");
        assert_eq!(read(&path), None, "absent");
        write(&path, &sample()).expect("écriture");
        assert_eq!(read(&path), Some(sample()));
        assert!(!path.with_extension("json.tmp").exists());
        std::fs::write(&path, "{ cassé").expect("écriture");
        assert_eq!(read(&path), None, "abîmé");
        let _ = std::fs::remove_dir_all(dir);
    }
}
