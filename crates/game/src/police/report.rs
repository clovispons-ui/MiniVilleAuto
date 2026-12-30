//! Témoins et signalement, comme dans GTA VI : un crime que personne n'a vu ne donne pas d'étoile.
//!
//! 1. Un crime commis hors de la vue de la police, sans alarme, devient une affaire (`Case`).
//! 2. Un passant qui l'a vu (ou entendu, pour un coup de feu) s'éloigne et appelle : voir
//!    `npc::witness`. On peut l'en empêcher jusqu'à la fin de l'appel.
//! 3. L'appel (`WitnessCall`) donne à la police un lieu et un **signalement** (`Description`) :
//!    tenue, visage, voiture. Elle ne reconnaît le joueur que s'il y ressemble encore.
//! 4. Une fois semée, la police laisse la zone **chaude** (`HotZone`) : une patrouille y tourne, et
//!    reprend la chasse si elle reconnaît le joueur.
//!
//! Les règles (`Description`, `Glance`, `HotZone`) sont pures et testées en bas du fichier.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::core::{CrimeKind, DrivenBy, Model, Player};
use crate::player::VehicleTransition;
use crate::session::estate::Gear;

// --- Réglages -------------------------------------------------------------------------------

/// Temps (s) entre un crime et le choix de son témoin : on a vu ce que le joueur a fait ensuite
/// (la voiture où il est monté).
pub const CASE_DELAY: f32 = 1.2;
/// Une affaire sans témoin après ce temps (s) est oubliée.
pub const CASE_LIFE: f32 = 4.0;
/// Temps (s) entre la fin d'un appel et l'arrivée des premières voitures.
pub const CALL_DELAY: f32 = 11.0;
/// Reconnaître quelqu'un qui a changé quelque chose : portée (m) et temps passé à le regarder (s).
const FACE_GLANCE: Glance = Glance {
    range: 12.0,
    secs: 1.6,
};
/// Mêmes vêtements, mais la cagoule a été mise ou retirée.
const CLOTHES_GLANCE: Glance = Glance {
    range: 26.0,
    secs: 1.2,
};
/// Une cagoule attire l'œil quand on cherche quelqu'un.
const MASK_GLANCE: Glance = Glance {
    range: 20.0,
    secs: 1.4,
};
/// Au volant d'une voiture inconnue : il faut distinguer le conducteur.
const DRIVER_GLANCE: Glance = Glance {
    range: 9.0,
    secs: 1.8,
};
/// Le doute retombe `DOUBT_FADE` fois moins vite qu'il ne monte.
const DOUBT_FADE: f32 = 0.35;
/// Durée (s) de la zone chaude, de 1 à 5 étoiles perdues, et rayon en plus de la recherche (m).
const HOT_SECS: [f32; 5] = [50.0, 75.0, 110.0, 150.0, 200.0];
const HOT_MARGIN: f32 = 20.0;
/// En zone chaude, même un signalement exact demande un instant (s) à une patrouille.
const HOT_SECS_TO_SEE: f32 = 0.9;

// --- Règles pures ---------------------------------------------------------------------------

/// Une voiture telle qu'on la décrit : laquelle (bits de l'entité) et sa peinture. Repeinte, ce
/// n'est plus la même.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarLook {
    pub id: u64,
    pub paint: usize,
}

/// De quoi le joueur a l'air en ce moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Appearance {
    pub outfit: usize,
    pub masked: bool,
    pub car: Option<CarLook>,
}

/// À quelle distance (m) et en combien de temps (s) une police reconnaît le joueur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glance {
    pub range: f32,
    pub secs: f32,
}

impl Glance {
    /// Du premier coup d'œil, aussi loin que porte la vue.
    pub const SURE: Glance = Glance {
        range: f32::INFINITY,
        secs: 0.0,
    };

    /// Avance le doute (0 à 1) de `dt` secondes ; `dist` : distance de la police la plus proche qui
    /// voit le joueur, `None` si aucune ne le voit. De près, on reconnaît jusqu'à deux fois plus vite.
    pub fn doubt(self, doubt: f32, dt: f32, dist: Option<f32>) -> f32 {
        let Some(d) = dist.filter(|d| *d <= self.range) else {
            return (doubt - DOUBT_FADE * dt / self.secs.max(1.0)).max(0.0);
        };
        if self.secs <= 0.0 {
            return 1.0;
        }
        let close = if self.range.is_finite() {
            1.0 + (1.0 - d / self.range).clamp(0.0, 1.0)
        } else {
            1.0
        };
        (doubt + dt / self.secs * close).min(1.0)
    }
}

/// Ce que la police sait de celui qu'elle cherche.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct Description {
    /// Une affaire est ouverte : quelqu'un a donné un signalement, même vide.
    pub active: bool,
    pub outfit: Option<usize>,
    /// Il portait une cagoule quand on l'a vu.
    pub masked: bool,
    pub face: bool,
    pub car: Option<CarLook>,
    /// Une alarme de voiture a sonné : temps (s) pendant lequel la voiture où monte le joueur est
    /// celle qu'on cherche.
    pub alarm_car: f32,
    /// Étoiles dont la police connaît la raison. S'il y en a plus, elles viennent d'ailleurs
    /// (braquage, mission, base militaire), et l'ancien signalement ne vaut plus rien.
    pub stars: u8,
}

/// Où en est un des trois indices, pour le HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clue {
    Unknown,
    /// La police le connaît, et il est encore bon.
    Matches,
    /// Elle le connaît, mais il ne correspond plus.
    Stale,
}

impl Description {
    /// La police a le joueur sous les yeux : elle apprend tout ce qui se voit.
    pub fn learn(&mut self, me: &Appearance) {
        self.active = true;
        self.outfit = Some(me.outfit);
        self.masked = me.masked;
        self.face |= !me.masked;
        self.car = me.car.or(self.car);
        self.alarm_car = 0.0;
    }

    /// Le niveau est passé de `before` à `now` pour une raison connue de la police.
    pub fn follow(&mut self, before: u8, now: u8) {
        if self.stars == before {
            self.stars = now;
        }
    }

    /// Un témoin raconte : ce qu'il a vu, ou rien s'il a seulement entendu.
    pub fn report(&mut self, seen: Option<&Appearance>) {
        self.active = true;
        if let Some(seen) = seen {
            self.learn(seen);
        }
    }

    /// Comment une police reconnaît-elle le joueur tel qu'il est ? `armed` : il a une arme sortie,
    /// ou vient de tirer. `None` : elle ne fait pas le lien.
    pub fn glance(&self, me: &Appearance, armed: bool) -> Option<Glance> {
        if armed || !self.active {
            return Some(Glance::SURE);
        }
        if let Some(car) = me.car {
            if self.car == Some(car) {
                return Some(Glance::SURE);
            }
            let known = self.face && !me.masked || self.outfit == Some(me.outfit);
            return known.then_some(DRIVER_GLANCE);
        }
        let clothes = self.outfit == Some(me.outfit);
        if clothes && self.masked == me.masked {
            Some(Glance::SURE)
        } else if clothes {
            Some(CLOTHES_GLANCE)
        } else if self.face && !me.masked {
            Some(FACE_GLANCE)
        } else if me.masked {
            Some(MASK_GLANCE)
        } else {
            None
        }
    }

    /// Les trois indices : tenue, visage, voiture.
    pub fn clues(&self, me: &Appearance) -> [Clue; 3] {
        let clue = |known: bool, good: bool| match (self.active && known, good) {
            (false, _) => Clue::Unknown,
            (true, true) => Clue::Matches,
            (true, false) => Clue::Stale,
        };
        [
            clue(self.outfit.is_some(), self.outfit == Some(me.outfit)),
            clue(self.face, !me.masked),
            clue(self.car.is_some(), self.car == me.car),
        ]
    }

    /// Ce qu'un appel vient d'apprendre à la police, en clair.
    pub fn summary(&self) -> String {
        let parts: Vec<&str> = [
            (self.outfit.is_some(), "TENUE"),
            (self.face, "VISAGE"),
            (self.car.is_some(), "VOITURE"),
        ]
        .into_iter()
        .filter_map(|(known, name)| known.then_some(name))
        .collect();
        if parts.is_empty() {
            "SIGNALÉ, SANS DESCRIPTION".to_owned()
        } else {
            format!("SIGNALÉ : {}", parts.join(", "))
        }
    }
}

/// Le quartier où la police vient de perdre le joueur : elle y patrouille encore un moment.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct HotZone {
    pub center: Vec2,
    pub radius: f32,
    /// Temps restant (s) ; 0 : le quartier est calme.
    pub left: f32,
    /// Étoiles qu'avait le joueur.
    pub stars: u8,
}

impl HotZone {
    pub fn after(center: Vec2, stars: u8) -> Self {
        Self {
            center,
            radius: super::rules::search_radius(stars) + HOT_MARGIN,
            left: HOT_SECS[usize::from(stars.clamp(1, 5) - 1)],
            stars,
        }
    }

    pub fn active(&self) -> bool {
        self.left > 0.0
    }

    pub fn holds(&self, p: Vec2) -> bool {
        self.active() && self.center.distance(p) <= self.radius
    }

    /// Étoiles rendues si une patrouille reconnaît le joueur : une de moins qu'avant.
    pub fn comeback(&self) -> u8 {
        self.stars.saturating_sub(1).max(1)
    }

    /// Voitures qui patrouillent dans la zone.
    pub fn patrols(&self) -> usize {
        match self.stars {
            _ if !self.active() => 0,
            0..=2 => 1,
            _ => 2,
        }
    }

    /// Une patrouille ne reconnaît jamais quelqu'un d'instinct.
    pub fn glance(glance: Glance) -> Glance {
        Glance {
            range: glance.range.min(45.0),
            secs: glance.secs.max(HOT_SECS_TO_SEE),
        }
    }
}

/// Distance (m) à laquelle un passant voit un crime, et à laquelle il l'entend.
pub fn witness_range(kind: CrimeKind) -> (f32, f32) {
    match kind {
        CrimeKind::CarTheft => (13.0, 0.0),
        CrimeKind::Assault => (20.0, 4.0),
        CrimeKind::CarJack | CrimeKind::RunOver => (32.0, 8.0),
        CrimeKind::Murder => (32.0, 5.0),
        CrimeKind::Shooting => (40.0, 55.0),
        // La police les a toujours vus.
        CrimeKind::PoliceCollision | CrimeKind::OfficerHit | CrimeKind::OfficerDown => (0.0, 0.0),
    }
}

/// Témoins qui appellent pour un même crime.
pub fn witnesses(kind: CrimeKind) -> usize {
    match kind {
        CrimeKind::Murder | CrimeKind::Shooting | CrimeKind::RunOver => 2,
        _ => 1,
    }
}

/// Un crime si grave que le joueur doit savoir que personne n'appelle.
pub fn worth_telling(kind: CrimeKind) -> bool {
    !matches!(kind, CrimeKind::CarTheft)
}

// --- Contrat avec les passants --------------------------------------------------------------

/// Un crime que la police n'a pas vu : il attend un témoin.
#[derive(Debug, Clone, Copy)]
pub struct Case {
    pub kind: CrimeKind,
    pub pos: Vec2,
    pub age: f32,
    /// L'allure du joueur à cet instant : se masquer après coup ne trompe pas le témoin.
    pub look: Appearance,
}

/// Les affaires sans témoin pour l'instant. Rempli par la police, vidé par `npc::witness`.
#[derive(Resource, Debug, Default)]
pub struct Cases(pub Vec<Case>);

/// Un témoin a fini son appel.
#[derive(Message, Debug, Clone)]
pub struct WitnessCall {
    pub crimes: Vec<CrimeKind>,
    pub pos: Vec2,
    /// Ce qu'il a vu du joueur ; `None` : il a seulement entendu.
    pub seen: Option<Appearance>,
}

/// Un témoin au téléphone : où flotte son pictogramme, et où en est l'appel (0 à 1).
#[derive(Debug, Clone, Copy)]
pub struct CallerMark {
    pub pos: Vec3,
    pub progress: f32,
}

/// Les témoins qui appellent en ce moment, pour le HUD. Écrit par `npc::witness`.
#[derive(Resource, Debug, Default)]
pub struct Callers(pub Vec<CallerMark>);

/// L'allure du joueur, lue par la police, les témoins et le HUD.
#[derive(SystemParam)]
pub struct PlayerLook<'w, 's> {
    gear: Option<Res<'w, Gear>>,
    player: Query<'w, 's, Entity, With<Player>>,
    cars: Query<'w, 's, (Entity, &'static DrivenBy, Option<&'static Model>)>,
    models: Query<'w, 's, &'static Model>,
    transition: Option<Res<'w, VehicleTransition>>,
}

impl PlayerLook<'_, '_> {
    /// La voiture qu'il conduit, ou celle où il est en train de monter : un témoin voit laquelle
    /// il prend bien avant qu'il soit assis.
    pub fn car(&self) -> Option<CarLook> {
        self.now().car.or_else(|| {
            let car = self.transition.as_ref()?.boarding()?;
            Some(CarLook {
                id: car.to_bits(),
                paint: self.models.get(car).map_or(0, |m| m.paint),
            })
        })
    }

    pub fn now(&self) -> Appearance {
        let me = self.player.single().ok();
        let car = self
            .cars
            .iter()
            .find(|(_, d, _)| Some(d.0) == me)
            .map(|(e, _, model)| CarLook {
                id: e.to_bits(),
                paint: model.map_or(0, |m| m.paint),
            });
        let (outfit, masked) = self
            .gear
            .as_ref()
            .map_or((0, false), |g| (g.outfit, g.masked));
        Appearance {
            outfit,
            masked,
            car,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAR: CarLook = CarLook { id: 7, paint: 2 };

    fn dressed(outfit: usize, masked: bool) -> Appearance {
        Appearance {
            outfit,
            masked,
            car: None,
        }
    }

    fn known(me: &Appearance) -> Description {
        let mut d = Description::default();
        d.learn(me);
        d
    }

    /// Des étoiles venues d'un braquage se voient à ce que `follow` ne les a pas suivies.
    #[test]
    fn stars_from_elsewhere_are_told_apart() {
        let mut d = Description::default();
        d.follow(0, 2);
        assert_eq!(d.stars, 2, "un crime connu");
        // Une mission monte à 4 ; puis un témoin raconte un autre crime.
        d.follow(4, 5);
        assert_eq!(d.stars, 2, "la hausse reste à expliquer");
    }

    #[test]
    fn the_same_look_is_recognised_at_once() {
        let me = dressed(0, false);
        assert_eq!(known(&me).glance(&me, false), Some(Glance::SURE));
    }

    /// Changer de tenue ne suffit pas de près si on a vu son visage ; sans visage, si.
    #[test]
    fn new_clothes_only_fool_those_who_never_saw_the_face() {
        let seen = known(&dressed(0, false));
        assert_eq!(seen.glance(&dressed(2, false), false), Some(FACE_GLANCE));
        let hooded = known(&dressed(0, true));
        assert!(!hooded.face);
        assert_eq!(hooded.glance(&dressed(2, false), false), None);
        assert_eq!(
            hooded.glance(&dressed(0, false), false),
            Some(CLOTHES_GLANCE),
            "la cagoule ne sert à rien si on garde les mêmes vêtements"
        );
    }

    #[test]
    fn a_hood_in_a_hunted_street_is_suspicious() {
        let seen = known(&dressed(0, false));
        assert_eq!(seen.glance(&dressed(2, true), false), Some(MASK_GLANCE));
    }

    #[test]
    fn a_drawn_gun_gives_everyone_away() {
        let hooded = known(&dressed(0, true));
        assert_eq!(hooded.glance(&dressed(2, false), true), Some(Glance::SURE));
    }

    /// La voiture vue est reconnue de loin ; repeinte ou changée, il faut voir le conducteur.
    #[test]
    fn a_new_car_or_a_new_paint_breaks_the_trail() {
        let driving = |car| Appearance {
            car: Some(car),
            ..dressed(0, false)
        };
        let seen = known(&driving(CAR));
        assert_eq!(seen.glance(&driving(CAR), false), Some(Glance::SURE));
        let repainted = CarLook { paint: 5, ..CAR };
        assert_eq!(seen.glance(&driving(repainted), false), Some(DRIVER_GLANCE));
        let changed = Appearance {
            outfit: 3,
            masked: true,
            car: Some(repainted),
        };
        assert_eq!(seen.glance(&changed, false), None, "tout a changé");
    }

    /// Un coup de feu seulement entendu : la police vient, mais ne sait pas qui chercher.
    #[test]
    fn a_heard_shot_describes_nobody() {
        let mut d = Description::default();
        d.report(None);
        assert_eq!(d.glance(&dressed(0, false), false), None);
        assert_eq!(d.glance(&dressed(0, false), true), Some(Glance::SURE));
        assert_eq!(d.summary(), "SIGNALÉ, SANS DESCRIPTION");
        d.report(Some(&dressed(0, false)));
        assert_eq!(d.summary(), "SIGNALÉ : TENUE, VISAGE");
    }

    #[test]
    fn clues_go_stale_when_the_player_changes() {
        let mut d = known(&Appearance {
            car: Some(CAR),
            ..dressed(0, false)
        });
        d.report(None); // un appel de plus n'efface rien
        let me = dressed(1, true);
        assert_eq!(d.clues(&me), [Clue::Stale; 3]);
        assert_eq!(
            d.clues(&dressed(0, false)),
            [Clue::Matches, Clue::Matches, Clue::Stale]
        );
        assert_eq!(Description::default().clues(&me), [Clue::Unknown; 3]);
    }

    #[test]
    fn doubt_grows_in_sight_faster_up_close_and_fades_out_of_sight() {
        let run = |dist| {
            let (mut doubt, mut t) = (0.0, 0.0);
            while doubt < 1.0 && t < 20.0 {
                doubt = FACE_GLANCE.doubt(doubt, 0.05, Some(dist));
                t += 0.05;
            }
            t
        };
        assert!(run(2.0) < run(10.0));
        assert!((0.7..1.1).contains(&run(1.0)), "{}", run(1.0));
        assert!(run(20.0) >= 20.0, "trop loin pour voir son visage");
        assert!(FACE_GLANCE.doubt(0.5, 0.5, None) < 0.5);
        assert_eq!(Glance::SURE.doubt(0.0, 0.01, Some(50.0)), 1.0);
        assert_eq!(Glance::SURE.doubt(0.0, 0.01, None), 0.0);
    }

    #[test]
    fn the_quarter_stays_hot_longer_after_a_bigger_chase() {
        let zone = |stars| HotZone::after(Vec2::ZERO, stars);
        for stars in 2..=5 {
            assert!(zone(stars).left > zone(stars - 1).left);
            assert!(zone(stars).radius > zone(stars - 1).radius);
            assert_eq!(zone(stars).comeback(), stars - 1);
        }
        assert_eq!(zone(1).comeback(), 1);
        assert_eq!((zone(1).patrols(), zone(4).patrols()), (1, 2));
        assert_eq!(HotZone::default().patrols(), 0);
        assert!(!HotZone::default().holds(Vec2::ZERO));
        assert!(zone(1).holds(Vec2::new(50.0, 0.0)));
        // Même un signalement exact laisse le temps de tourner au coin de la rue.
        assert!(HotZone::glance(Glance::SURE).secs > 0.5);
    }

    #[test]
    fn a_shot_carries_further_than_a_punch() {
        assert!(witness_range(CrimeKind::Shooting).1 > witness_range(CrimeKind::Assault).0);
        assert!(witness_range(CrimeKind::CarTheft).0 < witness_range(CrimeKind::CarJack).0);
        assert_eq!(witness_range(CrimeKind::OfficerDown), (0.0, 0.0));
    }
}
