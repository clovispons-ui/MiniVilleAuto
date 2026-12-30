//! Patrimoine du joueur (P39) : planques achetées et véhicules rangés dans leurs garages.
//! Tout est pur : le format texte `planque:modèle:peinture` va dans `save.json`, et une entrée
//! illisible (planque ou modèle inconnu, peinture hors palette) est simplement ignorée.

use bevy::prelude::*;

use super::save::SaveData;
use crate::combat::rules::{MAX_AMMO, WEAPONS};
use crate::core::VEHICLE_MAX_HP;
use crate::interior::props::{PROPERTIES, index_of};
use crate::interior::shop::OUTFITS;
use crate::vehicle::catalog::{SPECS, palette};

/// Une voiture rangée : où, quel modèle (indice dans `SPECS`), quelle peinture (dans la palette).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub prop: String,
    pub spec: usize,
    pub paint: usize,
    /// Points de vie quand on l'a rangée (absents des vieilles sauvegardes : voiture neuve).
    pub hp: u32,
}

impl Stored {
    pub fn encode(&self) -> String {
        format!("{}:{}:{}:{}", self.prop, self.spec, self.paint, self.hp)
    }

    pub fn decode(text: &str) -> Option<Stored> {
        let mut parts = text.split(':');
        let (prop, spec, paint) = (parts.next()?, parts.next()?, parts.next()?);
        let hp = match parts.next() {
            Some(hp) => hp.parse::<u32>().ok()?.clamp(1, FULL_HP),
            None => FULL_HP,
        };
        if parts.next().is_some() {
            return None;
        }
        let (spec, paint) = (spec.parse::<usize>().ok()?, paint.parse::<usize>().ok()?);
        (index_of(prop).is_some() && spec < SPECS.len() && paint < palette().len()).then(|| {
            Stored {
                prop: prop.to_owned(),
                spec,
                paint,
                hp,
            }
        })
    }
}

/// Points de vie d'une voiture neuve.
const FULL_HP: u32 = VEHICLE_MAX_HP as u32;

/// Plafond d'un stock d'objets consommables.
pub const MAX_ITEMS: u32 = 99;

/// Objets et tenue du joueur (P40) : trousses de soins et vivres (utilisés dès P41), tenues
/// achetées (masque de bits sur `OUTFITS`, la tenue 0 est toujours possédée) et tenue portée.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gear {
    pub medkits: u32,
    pub snacks: u32,
    pub wardrobe: u32,
    pub outfit: usize,
    /// Armes possédées et nombre total de munitions (P42/P71).
    pub arms: u32,
    /// Parmi elles, celles laissées dans le coffre de la voiture (`player::trunk`).
    pub trunk: u32,
    pub ammo: [u32; 8],
    /// Cartouches déjà chargées dans le chargeur.
    pub loaded: [u32; 8],
    /// Cagoule : possédée, et portée en ce moment (jamais au chargement d'une partie).
    pub mask: bool,
    pub masked: bool,
    /// Crochets pour les serrures de voiture.
    pub picks: u32,
    /// Vues cumulées sur le fil : la notoriété du joueur.
    pub views: u32,
    /// Conduite, de -100 (redouté) à 100 (héros du quartier) : voir `npc::chat`.
    pub manners: i32,
    /// Meilleure série au stand de tir dans cette partie : ses médailles sont déjà payées.
    pub range: u32,
}

impl Default for Gear {
    fn default() -> Self {
        Gear {
            medkits: 0,
            snacks: 0,
            wardrobe: 1,
            outfit: 0,
            arms: 0,
            trunk: 0,
            ammo: [0; 8],
            loaded: [0; 8],
            mask: false,
            masked: false,
            picks: 0,
            views: 0,
            manners: 0,
            range: 0,
        }
    }
}

/// Armes données au début d'une nouvelle partie (indices dans `WEAPONS`) : pistolet et couteau.
/// L'argent de départ est nul : sans elles, aucune arme avant le premier achat à l'armurerie.
const STARTER_WEAPONS: [usize; 2] = [0, 3];

impl Gear {
    /// Équipement d'une nouvelle partie : pistolet chargé avec ses munitions de départ, couteau.
    pub fn new_game() -> Gear {
        let mut gear = Gear::default();
        for i in STARTER_WEAPONS {
            gear.arms |= 1 << i;
            gear.ammo[i] = WEAPONS[i].start_ammo.min(MAX_AMMO);
            gear.loaded[i] = WEAPONS[i].start_ammo.min(WEAPONS[i].magazine_size);
        }
        gear
    }

    /// Remet des valeurs lisibles : bornes, tenue 0 possédée, tenue portée possédée.
    pub fn sanitized(mut self) -> Gear {
        self.medkits = self.medkits.min(MAX_ITEMS);
        self.snacks = self.snacks.min(MAX_ITEMS);
        self.wardrobe = (self.wardrobe | 1) & ((1 << OUTFITS.len()) - 1);
        if self.outfit >= OUTFITS.len() || self.wardrobe & (1 << self.outfit) == 0 {
            self.outfit = 0;
        }
        self.masked &= self.mask;
        self.picks = self.picks.min(crate::interior::shop::PICKS_MAX);
        self.arms &= (1 << WEAPONS.len()) - 1;
        self.trunk &= self.arms;
        for (i, weapon) in WEAPONS.iter().enumerate() {
            if !weapon.two_handed {
                self.trunk &= !(1 << i); // les petites armes restent en poche
            }
        }
        self.ammo = self.ammo.map(|a| a.min(MAX_AMMO));
        self.loaded = std::array::from_fn(|i| {
            self.loaded[i]
                .min(WEAPONS[i].magazine_size)
                .min(self.ammo[i])
        });
        self
    }

    pub fn owns_weapon(&self, i: usize) -> bool {
        i < WEAPONS.len() && self.arms & (1 << i) != 0
    }

    /// L'a-t-il sur lui ? Une arme possédée peut être restée au coffre.
    pub fn carries(&self, i: usize) -> bool {
        self.owns_weapon(i) && self.trunk & (1 << i) == 0
    }

    pub fn owns_outfit(&self, i: usize) -> bool {
        i < OUTFITS.len() && self.wardrobe & (1 << i) != 0
    }
}

/// Ce que le joueur possède. Rempli au démarrage de la partie, écrit dans la sauvegarde.
#[derive(Resource, Default, Debug, Clone, PartialEq, Eq)]
pub struct Estate {
    /// Identifiants des planques achetées.
    pub owned: Vec<String>,
    pub garage: Vec<Stored>,
}

impl Estate {
    pub fn from_save(save: &SaveData) -> Estate {
        let owned: Vec<String> = save
            .properties
            .iter()
            .filter(|id| index_of(id).is_some())
            .fold(Vec::new(), |mut acc, id| {
                if !acc.contains(id) {
                    acc.push(id.clone());
                }
                acc
            });
        let garage = save
            .garage
            .iter()
            .filter_map(|s| Stored::decode(s))
            .filter(|s| owned.contains(&s.prop))
            .collect();
        Estate { owned, garage }
    }

    pub fn owns(&self, id: &str) -> bool {
        self.owned.iter().any(|o| o == id)
    }

    /// Voitures rangées dans la planque `id`.
    pub fn stored_in(&self, id: &str) -> usize {
        self.garage.iter().filter(|s| s.prop == id).count()
    }

    /// Reste-t-il de la place dans la planque `id` (propriété achetée, garage pas plein) ?
    pub fn has_room(&self, id: &str) -> bool {
        self.owns(id) && index_of(id).is_some_and(|i| self.stored_in(id) < PROPERTIES[i].capacity)
    }

    /// Rend l'achat si l'argent suffit : débite et ajoute la planque.
    pub fn buy(&mut self, id: &str, money: u32) -> Option<u32> {
        let price = PROPERTIES[index_of(id)?].price;
        (!self.owns(id) && money >= price).then(|| {
            self.owned.push(id.to_owned());
            money - price
        })
    }

    pub fn store(&mut self, prop: &str, spec: usize, paint: usize, hp: f32) -> bool {
        if !self.has_room(prop) {
            return false;
        }
        self.garage.push(Stored {
            prop: prop.to_owned(),
            spec,
            paint,
            hp: (hp.ceil() as u32).clamp(1, FULL_HP),
        });
        true
    }

    /// Sort la dernière voiture rangée dans `prop`.
    pub fn take(&mut self, prop: &str) -> Option<Stored> {
        let i = self.garage.iter().rposition(|s| s.prop == prop)?;
        Some(self.garage.remove(i))
    }

    pub fn write_into(&self, save: &mut SaveData) {
        save.properties.clone_from(&self.owned);
        save.garage = self.garage.iter().map(Stored::encode).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save(properties: &[&str], garage: &[&str]) -> SaveData {
        SaveData {
            missions: Vec::new(),
            money: 0,
            pos: [0.0, 0.0],
            hours: 8.0,
            properties: properties.iter().map(|s| (*s).to_owned()).collect(),
            garage: garage.iter().map(|s| (*s).to_owned()).collect(),
            gear: Gear::default(),
        }
    }

    #[test]
    fn gear_is_sanitized() {
        let g = Gear {
            medkits: 500,
            snacks: 3,
            wardrobe: 0b1111_1110_0000_0000,
            outfit: 7,
            arms: 0b1_0000_1111,
            trunk: 0b1_0001_1001,
            ammo: [5, 5000, 0, 0, 0, 0, 0, 0],
            loaded: [5, 5000, 0, 0, 0, 0, 0, 0],
            mask: false,
            masked: true,
            picks: 999,
            views: 12,
            manners: 0,
            range: 0,
        }
        .sanitized();
        assert!(!g.masked, "cagoule portée sans l'avoir");
        assert_eq!(g.picks, crate::interior::shop::PICKS_MAX);
        assert_eq!((g.medkits, g.snacks), (MAX_ITEMS, 3));
        assert_eq!(g.wardrobe, 1, "bits inconnus retirés, tenue 0 toujours là");
        assert_eq!(g.outfit, 0);
        assert_eq!(g.arms, 0b1111, "bits d'armes inconnus retirés");
        assert_eq!(g.trunk, 0, "ni petite arme, ni arme inconnue au coffre");
        assert_eq!(g.ammo, [5, MAX_AMMO, 0, 0, 0, 0, 0, 0]);
        assert_eq!(g.loaded, [5, 30, 0, 0, 0, 0, 0, 0]);
        assert!(g.owns_weapon(2) && g.owns_weapon(3) && !g.owns_weapon(8));
        let worn = Gear {
            wardrobe: 0b101,
            outfit: 2,
            ..Gear::default()
        }
        .sanitized();
        assert_eq!(worn.outfit, 2);
        assert!(worn.owns_outfit(2) && !worn.owns_outfit(1));
        let not_owned = Gear {
            outfit: 3,
            ..Gear::default()
        }
        .sanitized();
        assert_eq!(not_owned.outfit, 0, "on ne porte pas ce qu'on n'a pas");
    }

    #[test]
    fn a_new_game_starts_with_a_loaded_pistol_and_a_knife() {
        let g = Gear::new_game();
        assert_eq!(WEAPONS[0].name, "Pistolet");
        assert_eq!(WEAPONS[3].name, "Couteau");
        assert!(g.owns_weapon(0) && g.owns_weapon(3) && !g.owns_weapon(1));
        assert!(g.loaded[0] > 0 && g.loaded[0] <= g.ammo[0]);
        assert_eq!(g.sanitized(), g, "déjà dans les bornes");
    }

    /// Identifiant et prix de la planque `i` du profil de ville (aucun nom en dur dans les tests).
    fn prop(i: usize) -> (&'static str, u32) {
        (PROPERTIES[i].id, PROPERTIES[i].price)
    }

    #[test]
    fn stored_codec_roundtrip_and_rejects_garbage() {
        let (id, _) = prop(1);
        let s = Stored {
            prop: id.into(),
            spec: SPECS.len() - 1,
            paint: palette().len() - 1,
            hp: 37,
        };
        assert_eq!(Stored::decode(&s.encode()), Some(s));
        // Sauvegarde d'avant l'état des voitures rangées.
        let old = Stored::decode(&format!("{id}:1:2")).expect("ancien format");
        assert_eq!(old.hp, FULL_HP);
        for bad in [
            String::new(),
            id.to_string(),
            format!("{id}:1"),
            format!("{id}:1:2:3:4"),
            format!("{id}:1:2:neuf"),
            "inconnu:1:2".to_string(),
            format!("{id}:99:0"),
            format!("{id}:0:99"),
            format!("{id}:-1:0"),
            format!("{id}:a:0"),
        ] {
            assert_eq!(Stored::decode(&bad), None, "{bad}");
        }
    }

    #[test]
    fn save_roundtrip_through_estate() {
        let (id, price) = prop(1);
        let mut e = Estate::default();
        assert_eq!(e.buy(id, price + 1000), Some(1000));
        assert!(e.store(id, 3, 1, 100.0));
        let mut out = save(&[], &[]);
        e.write_into(&mut out);
        assert_eq!(Estate::from_save(&out), e);
    }

    #[test]
    fn unknown_or_orphan_entries_are_dropped() {
        let ((first, _), (second, _)) = (prop(0), prop(1));
        let e = Estate::from_save(&save(
            &[first, first, "chateau"],
            &[
                &format!("{first}:0:0"),
                &format!("{second}:0:0"), // planque non achetée
                "n'importe quoi",
            ],
        ));
        assert_eq!(e.owned, vec![first]);
        assert_eq!(e.garage.len(), 1);
    }

    #[test]
    fn buying_needs_money_and_only_once() {
        let (id, price) = prop(2);
        let mut e = Estate::default();
        assert_eq!(e.buy(id, price - 1), None);
        assert_eq!(e.buy(id, price), Some(0));
        assert_eq!(e.buy(id, price + 3999), None, "déjà achetée");
        assert_eq!(e.buy("inconnue", 9999), None);
    }

    #[test]
    fn garage_capacity_is_enforced_and_take_is_lifo() {
        let (a, b) = (prop(0).0, prop(1).0);
        let cap = PROPERTIES[0].capacity;
        let mut e = Estate::default();
        assert!(!e.store(a, 0, 0, 100.0), "pas achetée");
        e.buy(a, 99_999);
        for i in 0..cap {
            assert!(e.store(a, i, 0, 100.0));
        }
        assert!(!e.store(a, cap, 0, 100.0), "capacité atteinte");
        assert_eq!(
            e.take(a).map(|s| s.spec),
            Some(cap - 1),
            "dernier entré, premier sorti"
        );
        assert_eq!(e.stored_in(a), cap - 1);
        assert_eq!(e.take(b), None);
    }
}
