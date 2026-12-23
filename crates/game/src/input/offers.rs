//! Boutons d'action du moment, pour le téléphone : « Entrer · PHARMACIE », « Monter · Hélicoptère ».
//!
//! Le module qui prendra la touche propose l'action quand elle ferait vraiment quelque chose
//! (`Offers::offer`). Le téléphone affiche alors un gros bouton avec ce texte, tant que l'offre
//! tient. La liste est vidée au début de chaque image (`clear`) et lue à la fin (`feedback`).

use bevy::prelude::*;

use super::Action;

/// Au plus autant de boutons proposés à la fois.
pub const MAX_OFFERS: usize = 3;
/// Longueur maximale d'un libellé (caractères) : le relais coupe aussi à cette longueur.
pub const MAX_LABEL: usize = 48;

/// Priorités, quand deux modules proposent la même action : celui qui consomme la touche en
/// premier gagne. Portes, comptoirs, lits et donneurs de mission passent avant les voitures
/// (`InteractSet`), une voiture à portée de main passe avant un avion ou un bateau.
pub const PRIORITY_PLACE: u8 = 3;
pub const PRIORITY_CAR: u8 = 2;
pub const PRIORITY_CRAFT: u8 = 1;
/// Passer une scène, ouvrir un menu : rien d'autre ne réclame ces touches.
pub const PRIORITY_ALONE: u8 = 0;

/// Une action proposée.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub action: Action,
    pub priority: u8,
    pub label: String,
}

/// Les actions proposées pendant cette image.
#[derive(Resource, Default, Debug)]
pub struct Offers(Vec<Offer>);

impl Offers {
    /// Propose `action` avec ce libellé. Pour une même action, la priorité la plus haute gagne ;
    /// à priorité égale, la première proposée.
    pub fn offer(&mut self, action: Action, priority: u8, label: impl Into<String>) {
        let label = label.into();
        match self.0.iter_mut().find(|o| o.action == action) {
            Some(o) if o.priority >= priority => {}
            Some(o) => {
                o.priority = priority;
                o.label = label;
            }
            None => self.0.push(Offer {
                action,
                priority,
                label,
            }),
        }
    }

    pub fn list(&self) -> &[Offer] {
        &self.0
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Vide les offres au début de l'image : chaque module les repropose tant qu'elles tiennent.
pub fn clear(mut offers: ResMut<Offers>) {
    offers.clear();
}

/// Les boutons à montrer : priorité décroissante, `MAX_OFFERS` au plus, libellés coupés, actions
/// que le téléphone sait envoyer seulement. Rend des paires (nom d'action, libellé).
pub fn buttons(offers: &[Offer]) -> Vec<(&'static str, String)> {
    let mut sorted: Vec<&Offer> = offers.iter().collect();
    sorted.sort_by_key(|o| std::cmp::Reverse(o.priority));
    sorted
        .into_iter()
        .filter_map(|o| Some((o.action.phone_name()?, short(&o.label))))
        .take(MAX_OFFERS)
        .collect()
}

/// Libellé d'écran (« E : entrer · PHARMACIE ») -> libellé de bouton (« Entrer · PHARMACIE »).
/// `None` si le texte ne commence pas par `key` suivi de « : ».
pub fn from_prompt(text: &str, key: &str) -> Option<String> {
    let rest = text.strip_prefix(key)?.strip_prefix(" : ")?;
    let mut chars = rest.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

fn short(label: &str) -> String {
    if label.chars().count() <= MAX_LABEL {
        return label.to_owned();
    }
    let mut out: String = label.chars().take(MAX_LABEL - 1).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_module_that_takes_the_key_wins() {
        let mut o = Offers::default();
        o.offer(Action::Interact, PRIORITY_CRAFT, "Monter · Hélicoptère");
        o.offer(Action::Interact, PRIORITY_CAR, "Monter · Berline");
        o.offer(Action::Interact, PRIORITY_CRAFT, "Monter · Vedette");
        o.offer(Action::Garage, PRIORITY_PLACE, "Ranger · Berline");
        assert_eq!(o.list().len(), 2, "une offre par action");
        assert_eq!(
            buttons(o.list()),
            vec![
                ("garage", "Ranger · Berline".to_owned()),
                ("interact", "Monter · Berline".to_owned()),
            ]
        );
        o.clear();
        assert!(buttons(o.list()).is_empty());
    }

    #[test]
    fn at_most_three_short_buttons_the_phone_can_send() {
        let mut o = Offers::default();
        for a in [Action::Confirm, Action::Phone, Action::Map, Action::Radio] {
            o.offer(a, PRIORITY_ALONE, "x".repeat(80));
        }
        o.offer(Action::DebugFps, PRIORITY_PLACE, "fps");
        let b = buttons(o.list());
        assert_eq!(b.len(), MAX_OFFERS);
        assert!(b.iter().all(|(n, _)| *n != "debug_fps"));
        assert_eq!(b[0].1.chars().count(), MAX_LABEL);
        assert!(b[0].1.ends_with('…'));
    }

    #[test]
    fn screen_prompts_become_button_labels() {
        assert_eq!(
            from_prompt("E : entrer · PHARMACIE", "E").as_deref(),
            Some("Entrer · PHARMACIE")
        );
        assert_eq!(
            from_prompt("G : ranger · Berline", "G").as_deref(),
            Some("Ranger · Berline")
        );
        assert_eq!(
            from_prompt("E : écouter", "E").as_deref(),
            Some("Écouter"),
            "accents"
        );
        assert_eq!(from_prompt("Trop recherché pour dormir", "E"), None);
        assert_eq!(from_prompt("G : ranger", "E"), None);
        assert_eq!(from_prompt("E : ", "E"), None);
    }
}
