//! Profil de ville du jeu (P55). Le profil `assets/cities/<id>.json` est lu une seule fois, au
//! premier besoin, puis partagé en lecture seule (`OnceLock`). La ville se choisit avec
//! `--city=<id>` ; sans option, c'est `DEFAULT_CITY`. Une table qui change d'une ville à l'autre
//! (endroits du banc, planques, enseignes de banque, attribution…) se lit ici, jamais en dur.
//!
//! Pourquoi une variable globale plutôt qu'une ressource Bevy ? Des constantes, des fonctions
//! pures et des tests ont besoin du profil sans passer par l'ECS.

use std::path::PathBuf;
use std::sync::OnceLock;

use mapgen::city::{self, CityProfile};

pub use mapgen::city::DEFAULT_CITY;

static CHOSEN: OnceLock<String> = OnceLock::new();
static PROFILE: OnceLock<CityProfile> = OnceLock::new();

/// Choisit la ville (à appeler au démarrage, avant tout accès au profil). Sans effet si une ville
/// est déjà choisie.
pub fn choose(id: &str) {
    let _ = CHOSEN.set(id.to_string());
}

/// Lit `--city=<id>` ou `--city <id>` dans les arguments du programme.
pub fn id_from_args(args: &[String]) -> Option<String> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if let Some(id) = a.strip_prefix("--city=") {
            return Some(id.to_string());
        }
        if a == "--city" {
            return it.next().cloned();
        }
    }
    None
}

/// Identifiant de la ville choisie.
pub fn id() -> &'static str {
    CHOSEN.get().map_or(DEFAULT_CITY, String::as_str)
}

/// Le profil de la ville choisie. Arrête le jeu avec un message clair si le fichier manque ou
/// si la zone est invalide.
pub fn profile() -> &'static CityProfile {
    PROFILE.get_or_init(|| {
        let rel = city::profile_path(id());
        let rel = rel.strip_prefix("assets/").unwrap_or(&rel);
        let path = crate::map::asset_file(rel);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "profil de ville introuvable ({}) : {e}. Voir docs/CHANGER_DE_VILLE.md.",
                path.display()
            )
        });
        city::parse(&text).unwrap_or_else(|e| panic!("profil {} refusé : {e}", path.display()))
    })
}

/// Le fichier de carte de la ville choisie : le seul endroit du jeu qui le nomme (code et tests).
pub fn map_file() -> PathBuf {
    let rel = city::map_path(id());
    crate::map::asset_file(rel.strip_prefix("assets/").unwrap_or(&rel))
}

/// Le dossier des missions de la ville choisie, dans le même `assets/` que sa carte.
pub fn missions_dir() -> PathBuf {
    let dir = &profile().missions_dir;
    let rel = dir.strip_prefix("assets/").unwrap_or(dir);
    let map = map_file();
    map.ancestors().nth(2).unwrap_or(&map).join(rel)
}

/// Une chaîne qui vit jusqu'à la fin du programme (les tables du profil sont lues une fois).
pub fn leak(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_profile_loads_and_names_its_map() {
        assert_eq!(id(), DEFAULT_CITY);
        assert_eq!(profile().id, DEFAULT_CITY);
        assert!(map_file().is_file(), "{}", map_file().display());
    }

    #[test]
    fn city_option_is_read_in_both_spellings() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(id_from_args(&a(&["g", "--city=test"])), Some("test".into()));
        assert_eq!(
            id_from_args(&a(&["g", "--city", "test"])),
            Some("test".into())
        );
        assert_eq!(id_from_args(&a(&["g", "--low"])), None);
    }
}
