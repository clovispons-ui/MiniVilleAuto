//! Records et compteurs des activités annexes (P49), dans `records.json` à côté de la sauvegarde
//! (`$HOME/.local/share/minivilleauto/`). Fichier séparé : la sauvegarde de la partie ne change pas.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use serde_json::{Value, json};

/// Meilleur temps de la course de rue et nombre de réussites de chaque activité.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct Records {
    pub race_best: Option<f32>,
    pub races: u32,
    pub deliveries: u32,
    pub fares: u32,
    /// Poissons pêchés, et le plus gros (kg).
    pub fish: u32,
    pub fish_best: Option<f32>,
    /// Séries au stand de tir, et le meilleur score.
    pub range_runs: u32,
    pub range_best: u32,
}

impl Records {
    /// Un poisson de plus ; vrai si c'est le plus gros.
    pub fn land(&mut self, kg: f32) -> bool {
        self.fish = self.fish.saturating_add(1);
        let best = self.fish_best.is_none_or(|b| kg > b);
        if best {
            self.fish_best = Some(kg);
        }
        best
    }

    /// Une série de tir de plus ; vrai si c'est la meilleure.
    pub fn shoot(&mut self, points: i32) -> bool {
        self.range_runs = self.range_runs.saturating_add(1);
        let points = u32::try_from(points).unwrap_or(0);
        let best = points > self.range_best;
        self.range_best = self.range_best.max(points);
        best
    }
}

pub fn parse(text: &str) -> Records {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Records::default();
    };
    let count = |k: &str| {
        v.get(k)
            .and_then(Value::as_u64)
            .map_or(0, |n| n.min(u64::from(u32::MAX)) as u32)
    };
    let best = |k: &str| {
        v.get(k)
            .and_then(Value::as_f64)
            .map(|s| s as f32)
            .filter(|s| s.is_finite() && *s > 0.0)
    };
    Records {
        race_best: best("race_best"),
        races: count("races"),
        deliveries: count("deliveries"),
        fares: count("fares"),
        fish: count("fish"),
        fish_best: best("fish_best"),
        range_runs: count("range_runs"),
        range_best: count("range_best"),
    }
}

pub fn to_json(r: &Records) -> String {
    let v = json!({
        "version": 1,
        "race_best": r.race_best,
        "races": r.races,
        "deliveries": r.deliveries,
        "fares": r.fares,
        "fish": r.fish,
        "fish_best": r.fish_best,
        "range_runs": r.range_runs,
        "range_best": r.range_best,
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// Les records de la ville en cours, à côté de sa sauvegarde.
pub fn path() -> Option<PathBuf> {
    crate::session::save::city_file("records")
}

pub fn read(path: &Path) -> Records {
    std::fs::read_to_string(path).map_or_else(|_| Records::default(), |t| parse(&t))
}

pub fn write(path: &Path, r: &Records) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, to_json(r))?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_survive_a_round_trip_and_a_missing_best_stays_missing() {
        let r = Records {
            race_best: Some(101.5),
            races: 3,
            deliveries: 2,
            fares: 1,
            fish: 4,
            fish_best: Some(12.5),
            range_runs: 3,
            range_best: 140,
        };
        assert_eq!(parse(&to_json(&r)), r);
        let none = Records::default();
        assert_eq!(parse(&to_json(&none)), none);
    }

    #[test]
    fn only_a_bigger_fish_is_a_record() {
        let mut r = Records::default();
        assert!(r.land(2.0));
        assert!(!r.land(1.5));
        assert!(r.land(9.0));
        assert_eq!((r.fish, r.fish_best), (3, Some(9.0)));
    }

    #[test]
    fn only_a_better_series_is_a_record() {
        let mut r = Records::default();
        assert!(!r.shoot(-15), "un passant touché, rien de plus");
        assert!(r.shoot(80));
        assert!(!r.shoot(80));
        assert_eq!((r.range_runs, r.range_best), (3, 80));
    }

    #[test]
    fn garbage_gives_empty_records_and_bad_values_are_dropped() {
        assert_eq!(parse("pas du json"), Records::default());
        assert_eq!(parse("{}"), Records::default());
        let r = parse(r#"{"race_best": -5, "races": "beaucoup", "deliveries": 7}"#);
        assert_eq!(r.race_best, None);
        assert_eq!((r.races, r.deliveries), (0, 7));
    }

    #[test]
    fn a_file_is_written_and_read_back() {
        let dir = std::env::temp_dir().join(format!("miniville-records-{}", std::process::id()));
        let path = dir.join("records.json");
        let r = Records {
            race_best: Some(88.0),
            races: 1,
            ..default()
        };
        write(&path, &r).expect("écriture");
        assert_eq!(read(&path), r);
        assert_eq!(read(&dir.join("absent.json")), Records::default());
        let _ = std::fs::remove_dir_all(dir);
    }
}
