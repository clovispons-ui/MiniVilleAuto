//! Missions décrites en JSON (dossier `missions_dir` du profil de ville, P47) : lecteur,
//! validation et règles pures de déroulement (sans Bevy, testées).

use std::path::Path;

use serde::Deserialize;

use crate::vehicle::catalog::SPECS;

/// Une position : des coordonnées `[x, z]`, ou un nom (`"garage"`, `"hospital"`, `"spawn"`) résolu
/// avec la map.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Place {
    Xz([f32; 2]),
    Named(String),
}

/// Le personnage qui donne la mission, debout près de `at`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Giver {
    pub name: String,
    pub role: String,
    pub at: Place,
}

/// Ce que le joueur doit faire à une étape.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Goal {
    /// Aller à un endroit (à pied ou en voiture).
    Goto { at: Place, radius: f32 },
    /// Voler une voiture dont la marque ou le nom contient `model`, la plus proche de `near`.
    Steal { model: String, near: Place },
    /// Amener la voiture volée à un endroit.
    Deliver { at: Place, radius: f32 },
    /// Abattre `count` hommes postés autour de `at`.
    Eliminate { count: u32, at: Place, radius: f32 },
    /// Atteindre 0 étoile ; à l'entrée de l'étape, la recherche monte à `stars` si elle est plus basse.
    LoseCops { stars: u8 },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Step {
    pub text: String,
    #[serde(flatten)]
    pub goal: Goal,
    /// Chrono de l'étape (s) : à zéro, l'étape échoue et recommence.
    #[serde(default)]
    pub limit_secs: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MissionDef {
    pub id: String,
    pub title: String,
    pub giver: Giver,
    pub intro: String,
    pub outro: String,
    pub reward: u32,
    /// Mission à terminer avant celle-ci.
    #[serde(default)]
    pub requires: Option<String>,
    pub steps: Vec<Step>,
}

/// Lit une mission et vérifie sa cohérence.
pub fn parse(text: &str) -> Result<MissionDef, String> {
    let def: MissionDef = serde_json::from_str(text).map_err(|e| e.to_string())?;
    validate(&def)?;
    Ok(def)
}

fn validate(def: &MissionDef) -> Result<(), String> {
    let id = &def.id;
    if def.steps.is_empty() {
        return Err(format!("{id} : aucune étape"));
    }
    let mut have_car = false;
    for (i, step) in def.steps.iter().enumerate() {
        let at = |what: &str| format!("{id}, étape {} : {what}", i + 1);
        if step.limit_secs.is_some_and(|l| l <= 0.0) {
            return Err(at("chrono négatif ou nul"));
        }
        match &step.goal {
            Goal::Goto { radius, .. } | Goal::Deliver { radius, .. } if *radius <= 0.0 => {
                return Err(at("rayon nul"));
            }
            Goal::Eliminate { count, radius, .. } if *count == 0 || *radius <= 0.0 => {
                return Err(at("rien à éliminer"));
            }
            Goal::LoseCops { stars } if *stars > 5 => return Err(at("plus de 5 étoiles")),
            Goal::Steal { model, .. } if model.trim().is_empty() => {
                return Err(at("modèle vide"));
            }
            _ => {}
        }
        match &step.goal {
            Goal::Steal { .. } => have_car = true,
            Goal::Deliver { .. } if !have_car => {
                return Err(at("livraison sans voiture volée avant"));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Les missions de la ville en cours (`missions_dir` du profil), dans l'ordre des noms de fichiers.
/// Arrête le jeu avec un message clair si une mission manque ou est illisible.
pub fn load_all() -> Vec<MissionDef> {
    load_dir(&crate::city::missions_dir())
}

fn load_dir(dir: &Path) -> Vec<MissionDef> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("missions introuvables ({}) : {e}", dir.display()))
        .filter_map(|f| Some(f.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "aucune mission dans {}", dir.display());
    files
        .iter()
        .map(|p| {
            std::fs::read_to_string(p)
                .map_err(|e| e.to_string())
                .and_then(|text| parse(&text))
                .unwrap_or_else(|e| panic!("mission {} illisible : {e}", p.display()))
        })
        .collect()
}

/// Les lignes de sous-titres d'un texte de mission (une par ligne du JSON, sans les vides).
pub fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Étape où l'on reprend après un échec à `step`. Une livraison dont la voiture est détruite ou
/// disparue repart du vol ; sinon (voiture intacte), l'étape recommence telle quelle.
pub fn restart_index(steps: &[Step], step: usize, car_alive: bool) -> usize {
    if !car_alive && matches!(steps.get(step).map(|s| &s.goal), Some(Goal::Deliver { .. })) {
        (0..step)
            .rev()
            .find(|&i| matches!(steps[i].goal, Goal::Steal { .. }))
            .unwrap_or(step)
    } else {
        step
    }
}

/// Indice dans `SPECS` du premier modèle dont « marque nom » contient `model` (sans la casse).
pub fn spec_index(model: &str) -> Option<usize> {
    let m = model.to_lowercase();
    SPECS
        .iter()
        .position(|s| s.full_name().to_lowercase().contains(&m))
}

/// Le point `p` est-il à moins de `radius` de `center` ? (plan XZ)
pub fn reached(p: [f32; 2], center: [f32; 2], radius: f32) -> bool {
    let (dx, dz) = (p[0] - center[0], p[1] - center[1]);
    dx * dx + dz * dz <= radius * radius
}

/// Ce que dit le chrono d'une étape après `elapsed` secondes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Clock {
    /// Pas de chrono.
    Free,
    /// Secondes restantes.
    Left(f32),
    /// Temps écoulé : échec.
    Over,
}

pub fn clock(limit: Option<f32>, elapsed: f32) -> Clock {
    match limit {
        None => Clock::Free,
        Some(l) if elapsed >= l => Clock::Over,
        Some(l) => Clock::Left(l - elapsed),
    }
}

/// Les missions dont le prérequis est fait (ou absent) et qui ne sont pas encore faites.
pub fn available<'a>(defs: &'a [MissionDef], done: &[String]) -> Vec<&'a MissionDef> {
    defs.iter()
        .filter(|d| !done.contains(&d.id))
        .filter(|d| d.requires.as_ref().is_none_or(|r| done.contains(r)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_missions_parse_and_chain_in_order() {
        let all = load_all();
        assert_eq!(all.len(), 6);
        let ids: Vec<&str> = all.iter().map(|d| d.id.as_str()).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "identifiants uniques");
        for def in &all {
            assert!(def.reward > 0 && !def.steps.is_empty(), "{}", def.id);
            if let Some(r) = &def.requires {
                assert!(ids.contains(&r.as_str()), "{} requiert {r}", def.id);
            }
        }
        // Une seule mission disponible au départ, puis la suivante.
        assert_eq!(available(&all, &[]).len(), 1);
        let after = available(&all, &["colis_du_quai".to_owned()]);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "corvane_lucien");
        // Chaque type d'étape est utilisé par au moins une mission.
        let kinds: Vec<&Goal> = all
            .iter()
            .flat_map(|d| d.steps.iter().map(|s| &s.goal))
            .collect();
        for has in [
            kinds.iter().any(|g| matches!(g, Goal::Goto { .. })),
            kinds.iter().any(|g| matches!(g, Goal::Steal { .. })),
            kinds.iter().any(|g| matches!(g, Goal::Deliver { .. })),
            kinds.iter().any(|g| matches!(g, Goal::Eliminate { .. })),
            kinds.iter().any(|g| matches!(g, Goal::LoseCops { .. })),
        ] {
            assert!(has);
        }
        assert!(
            all.iter()
                .flat_map(|d| &d.steps)
                .any(|s| s.limit_secs.is_some())
        );
    }

    /// Les autres villes ne sont pas chargées par les tests : on lit au moins leurs missions.
    /// Tout ce qu'une mission demande d'atteindre est près d'une rue où l'on peut aller : le graphe
    /// ne garde que les rues reliées au départ (100 m : une cour de dépôt, par ses allées).
    #[test]
    fn every_mission_place_is_near_a_playable_street() {
        let root = mapgen::city::repo_root();
        for file in std::fs::read_dir(root.join("assets/cities")).expect("assets/cities") {
            let path = file.expect("fichier").path();
            let id = path.file_stem().and_then(|s| s.to_str()).expect("nom");
            let city = mapgen::city::load_from_repo(id).expect("profil");
            let text = std::fs::read_to_string(root.join(city.map_path())).expect("carte");
            let map: mapgen::types::MapFile = serde_json::from_str(&text).expect("carte lisible");
            for def in load_dir(&root.join(&city.missions_dir)) {
                let places = def.steps.iter().filter_map(|s| match &s.goal {
                    Goal::Goto { at, .. } | Goal::Deliver { at, .. } => Some(at),
                    Goal::Eliminate { at, .. } => Some(at),
                    Goal::Steal { near, .. } => Some(near),
                    Goal::LoseCops { .. } => None,
                });
                for place in places.chain([&def.giver.at]) {
                    let Place::Xz([x, z]) = place else { continue };
                    let near = map
                        .graph
                        .edges
                        .iter()
                        .flat_map(|e| &e.points)
                        .map(|n| (n[0] - x).hypot(n[1] - z))
                        .fold(f32::MAX, f32::min);
                    assert!(near < 100.0, "{id}, {} : [{x}, {z}] à {near:.0} m", def.id);
                }
            }
        }
    }

    #[test]
    fn every_city_has_readable_missions() {
        let root = mapgen::city::repo_root();
        for file in std::fs::read_dir(root.join("assets/cities")).expect("assets/cities") {
            let path = file.expect("fichier").path();
            let id = path.file_stem().and_then(|s| s.to_str()).expect("nom");
            let city = mapgen::city::load_from_repo(id).expect("profil");
            assert_eq!(load_dir(&root.join(&city.missions_dir)).len(), 6, "{id}");
        }
    }

    #[test]
    fn broken_missions_are_rejected_with_a_clear_message() {
        let base = |steps: &str| {
            format!(
                r#"{{"id":"t","title":"T","giver":{{"name":"A","role":"B","at":[0,0]}},
                "intro":"i","outro":"o","reward":10,"steps":{steps}}}"#
            )
        };
        assert!(
            parse(&base(
                r#"[{"kind":"goto","text":"x","at":[1,2],"radius":5}]"#
            ))
            .is_ok()
        );
        assert!(parse(&base("[]")).unwrap_err().contains("aucune étape"));
        assert!(
            parse(&base(
                r#"[{"kind":"goto","text":"x","at":[1,2],"radius":0}]"#
            ))
            .unwrap_err()
            .contains("rayon")
        );
        assert!(
            parse(&base(
                r#"[{"kind":"deliver","text":"x","at":"garage","radius":5}]"#
            ))
            .unwrap_err()
            .contains("sans voiture volée")
        );
        assert!(
            parse(&base(r#"[{"kind":"fly","text":"x"}]"#)).is_err(),
            "type d'étape inconnu"
        );
        assert!(
            parse(&base(
                r#"[{"kind":"goto","text":"x","at":[0,0],"radius":3,"limit_secs":-1}]"#
            ))
            .unwrap_err()
            .contains("chrono")
        );
    }

    #[test]
    fn named_places_and_coordinates_both_parse() {
        let def = parse(
            r#"{"id":"p","title":"P","giver":{"name":"A","role":"B","at":"spawn"},
            "intro":"i","outro":"o","reward":1,
            "steps":[{"kind":"goto","text":"x","at":[3.5,-2],"radius":4}]}"#,
        )
        .expect("lisible");
        assert_eq!(def.giver.at, Place::Named("spawn".to_owned()));
        assert!(
            matches!(&def.steps[0].goal, Goal::Goto { at: Place::Xz([x, _]), .. } if *x == 3.5)
        );
    }

    #[test]
    fn failure_restarts_the_step_and_a_delivery_restarts_from_the_theft() {
        let def = &load_all()[1]; // vol, livraison, semer la police
        assert_eq!(restart_index(&def.steps, 0, true), 0);
        assert_eq!(
            restart_index(&def.steps, 1, false),
            0,
            "voiture perdue : retour au vol"
        );
        assert_eq!(
            restart_index(&def.steps, 1, true),
            1,
            "voiture intacte : même étape"
        );
        assert_eq!(restart_index(&def.steps, 2, false), 2);
    }

    #[test]
    fn the_six_missions_form_one_chain_with_growing_rewards() {
        let all = load_all();
        assert_eq!(all[0].requires, None);
        for pair in all.windows(2) {
            assert_eq!(
                pair[1].requires.as_deref(),
                Some(pair[0].id.as_str()),
                "{} suit {}",
                pair[1].id,
                pair[0].id
            );
            assert!(pair[1].reward > pair[0].reward, "{}", pair[1].id);
        }
        // Chaque mission se joue en un à quatre plans de texte : de quoi sous-titrer sans noyer.
        for def in &all {
            for text in [&def.intro, &def.outro] {
                let n = lines(text).len();
                assert!((1..=4).contains(&n), "{} : {n} lignes", def.id);
            }
        }
        // L'histoire nomme son méchant dans les trois premiers actes puis le poursuit.
        let story: String = all.iter().map(|d| d.intro.clone() + &d.outro).collect();
        assert!(story.matches("Valmont").count() >= 8);
    }

    #[test]
    fn subtitle_lines_skip_blanks_and_trim() {
        assert_eq!(lines(" a \n\n  b\n"), vec!["a", "b"]);
        assert!(lines("").is_empty());
    }

    #[test]
    fn every_stolen_model_exists_in_the_catalog() {
        for def in load_all() {
            for step in &def.steps {
                if let Goal::Steal { model, .. } = &step.goal {
                    assert!(spec_index(model).is_some(), "{} : modèle {model}", def.id);
                }
            }
        }
        assert!(spec_index("corvane").is_some(), "sans la casse");
        assert!(spec_index("Zorglub").is_none());
    }

    #[test]
    fn reaching_and_clock() {
        assert!(reached([3.0, 4.0], [0.0, 0.0], 5.0));
        assert!(!reached([3.0, 4.1], [0.0, 0.0], 5.0));
        assert_eq!(clock(None, 999.0), Clock::Free);
        assert_eq!(clock(Some(60.0), 10.0), Clock::Left(50.0));
        assert_eq!(clock(Some(60.0), 60.0), Clock::Over);
    }
}
