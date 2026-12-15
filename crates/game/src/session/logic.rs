//! Règles pures de la session (sans Bevy ECS) : chrono, argent, évasion, garage, meilleur score.

use std::path::{Path, PathBuf};

use bevy::math::Vec2;

use crate::core::SessionScore;

/// Rayon de la zone du garage (m) et vitesse maximale pour y livrer (m/s).
pub const GARAGE_RADIUS: f32 = 6.0;
pub const DELIVERY_MAX_SPEED: f32 = 4.0;

/// Temps restant en `mm:ss`, arrondi à la seconde supérieure (720 s → `12:00`, 0,3 s → `00:01`).
pub fn format_clock(secs: f32) -> String {
    let s = secs.max(0.0).ceil() as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Montant avec une espace tous les 3 chiffres : 1500 → `1 500`.
pub fn format_money(value: u32) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Le joueur a semé la police : le niveau tombe à 0 sans arrestation (ni en cours, ni à l'instant).
pub fn escaped(prev_stars: u8, stars: u8, arresting: bool, busted: bool) -> bool {
    prev_stars > 0 && stars == 0 && !arresting && !busted
}

/// Arrestation : une de plus, la moitié du butin est perdue.
pub fn apply_bust(score: &mut SessionScore) {
    score.busts += 1;
    score.loot /= 2;
}

/// Voiture dans le cercle du garage et assez lente pour être livrée.
pub fn in_garage(car: Vec2, garage: Vec2, speed: f32) -> bool {
    car.distance(garage) < GARAGE_RADIUS && speed < DELIVERY_MAX_SPEED
}

/// `$HOME/.local/share/minivilleauto/best.txt`, ou `None` sans `HOME`.
pub fn best_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".local/share/minivilleauto/best.txt"))
}

/// Meilleur score enregistré ; 0 si le fichier manque ou est illisible.
pub fn read_best(path: &Path) -> u32 {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

/// Écrit le score (crée le dossier au besoin).
pub fn write_best(path: &Path, value: u32) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, format!("{value}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_format() {
        assert_eq!(format_clock(720.0), "12:00");
        assert_eq!(format_clock(0.0), "00:00");
        assert_eq!(format_clock(-1.0), "00:00");
        assert_eq!(format_clock(0.3), "00:01");
        assert_eq!(format_clock(61.0), "01:01");
    }

    #[test]
    fn money_format() {
        assert_eq!(format_money(0), "0");
        assert_eq!(format_money(800), "800");
        assert_eq!(format_money(1500), "1 500");
        assert_eq!(format_money(1_234_567), "1 234 567");
    }

    #[test]
    fn escape_edge() {
        assert!(escaped(2, 0, false, false));
        assert!(!escaped(0, 0, false, false));
        assert!(!escaped(2, 1, false, false));
        assert!(!escaped(2, 0, true, false), "arrestation en cours");
        assert!(!escaped(2, 0, false, true), "arrêté à l'instant");
    }

    #[test]
    fn bust_halves_loot() {
        let mut s = SessionScore {
            loot: 3100,
            ..Default::default()
        };
        apply_bust(&mut s);
        assert_eq!((s.loot, s.busts), (1550, 1));
    }

    #[test]
    fn garage_zone() {
        let g = Vec2::new(10.0, -5.0);
        assert!(in_garage(g + Vec2::new(5.0, 0.0), g, 3.0));
        assert!(
            !in_garage(g + Vec2::new(6.5, 0.0), g, 0.0),
            "hors du cercle"
        );
        assert!(!in_garage(g, g, 4.5), "trop rapide");
    }

    #[test]
    fn best_file_roundtrip() {
        let dir = std::env::temp_dir().join(format!("mva-best-{}", std::process::id()));
        let path = dir.join("sub/best.txt");
        assert_eq!(read_best(&path), 0, "fichier absent");
        write_best(&path, 4200).expect("écriture");
        assert_eq!(read_best(&path), 4200);
        std::fs::write(&path, "n'importe quoi").expect("écriture");
        assert_eq!(read_best(&path), 0, "fichier illisible");
        let _ = std::fs::remove_dir_all(dir);
    }
}
