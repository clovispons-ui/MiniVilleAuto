//! Forcer une portière (GTA VI). Arrivé devant une voiture verrouillée, le joueur a deux façons
//! d'entrer :
//!
//! - avec un crochet, il aligne les goupilles : un curseur va et vient, on appuie quand il passe
//!   dans l'encoche. C'est silencieux, et on trouve le traceur GPS au passage. Raté : le crochet
//!   casse, et l'alarme sonne si la voiture en a une ;
//! - d'un coup de coude dans la vitre : rapide, mais l'alarme sonne et la voiture perd de sa valeur.
//!
//! S'éloigner abandonne. Le mini-jeu (`PickGame`) est une logique pure, testée en bas du fichier.

use bevy::prelude::*;

use super::{Act, ActiveTransition, EntryPhase, TransitionKind, VehicleTransition};
use crate::core::{CrimeCommitted, CrimeKind, GameRng, Player, PlayerAction, Vehicle, XorShift64};
use crate::input::feedback::Notice;
use crate::input::{Action, Axes};
use crate::session::estate::Gear;
use crate::vehicle::Alarm;
use crate::vehicle::doors::DoorIntent;
use crate::vehicle::lock::{Forced, Lock, after_glass};

// --- Réglages -------------------------------------------------------------------------------

/// Vitre cassée : durée du geste (s), et moment du choc.
const SMASH_SECS: f32 = 0.9;
const SMASH_HIT: f32 = 0.4;
/// Aller du curseur d'un bord à l'autre (s) à la première goupille, puis part de ce temps gagnée à
/// chaque goupille.
const SWEEP_SECS: f32 = 1.15;
const SWEEP_GAIN: f32 = 0.86;
/// Demi-largeur de l'encoche : première goupille, puis part gardée à chaque goupille.
const NOTCH: f32 = 0.115;
const NOTCH_GAIN: f32 = 0.84;
/// L'encoche reste à cette distance des bords.
const NOTCH_MARGIN: f32 = 0.18;
/// Une nouvelle encoche est au moins à cette distance du curseur : le temps de réagir.
const NOTCH_GAP: f32 = 0.25;
/// Pousser le stick (ou une touche) pendant ce temps (s) abandonne.
const GIVE_UP_SECS: f32 = 0.25;

// --- Mini-jeu, pur --------------------------------------------------------------------------

/// Ce que donne un appui.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Une goupille de plus.
    Set,
    Open,
    Missed,
}

/// La serrure en cours : goupilles, curseur (0 à 1) et encoche.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PickGame {
    pub pins: u8,
    pub solved: u8,
    pub needle: f32,
    /// Milieu et demi-largeur de l'encoche.
    pub notch: (f32, f32),
    dir: f32,
}

impl PickGame {
    pub fn new(pins: u8, rng: &mut XorShift64) -> Self {
        let mut game = Self {
            pins: pins.max(1),
            solved: 0,
            needle: 0.0,
            notch: (0.5, NOTCH),
            dir: 1.0,
        };
        game.cut(rng);
        game
    }

    /// Place l'encoche de la goupille en cours, assez loin du curseur pour laisser réagir.
    fn cut(&mut self, rng: &mut XorShift64) {
        let half = NOTCH * NOTCH_GAIN.powi(i32::from(self.solved));
        // Deux plages possibles, à gauche et à droite du curseur : on tire dans leur longueur.
        let left = (self.needle - NOTCH_GAP - NOTCH_MARGIN).max(0.0);
        let right = (1.0 - NOTCH_MARGIN - self.needle - NOTCH_GAP).max(0.0);
        let pick = rng.next_f32() * (left + right);
        let at = if pick < left {
            NOTCH_MARGIN + pick
        } else {
            1.0 - NOTCH_MARGIN - (left + right - pick)
        };
        self.notch = (at, half);
    }

    pub fn step(&mut self, dt: f32) {
        let sweep = SWEEP_SECS * SWEEP_GAIN.powi(i32::from(self.solved));
        self.needle += self.dir * dt / sweep;
        if self.needle >= 1.0 {
            (self.needle, self.dir) = (2.0 - self.needle, -1.0);
        } else if self.needle <= 0.0 {
            (self.needle, self.dir) = (-self.needle, 1.0);
        }
        self.needle = self.needle.clamp(0.0, 1.0);
    }

    /// Le curseur est-il dans l'encoche ?
    pub fn aligned(&self) -> bool {
        (self.needle - self.notch.0).abs() <= self.notch.1
    }

    pub fn press(&mut self, rng: &mut XorShift64) -> Press {
        if !self.aligned() {
            self.cut(rng);
            return Press::Missed;
        }
        self.solved += 1;
        if self.solved >= self.pins {
            return Press::Open;
        }
        self.cut(rng);
        Press::Set
    }
}

// --- Dans le jeu ----------------------------------------------------------------------------

/// Comment le joueur s'y prend.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Method {
    Smash { left: f32, broken: bool },
    Pick(PickGame),
}

/// La portière que le joueur est en train de forcer, lue par le HUD et le corps du joueur.
#[derive(Resource, Debug, Default)]
pub struct BreakIn {
    pub method: Option<Method>,
    /// Temps passé à pousser le stick pour partir (s).
    leaving: f32,
    /// L'alarme sonne déjà.
    rang: bool,
    /// Vers la voiture (plan XZ).
    pub(super) facing: Vec2,
}

impl BreakIn {
    /// Le geste du joueur devant la portière.
    pub(super) fn act(&self) -> Option<Act> {
        self.method.map(|m| match m {
            Method::Smash { .. } => Act::PunchRight,
            Method::Pick(_) => Act::Grab,
        })
    }
}

/// Un bruit de portière forcée, pour les sons.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub enum BreakInNoise {
    Glass(Vec3),
    /// Une goupille tombe en place.
    Click,
    /// Le crochet casse.
    Snap,
}

/// Les messages qu'envoie une portière forcée.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Told<'w> {
    crimes: MessageWriter<'w, CrimeCommitted>,
    noises: MessageWriter<'w, BreakInNoise>,
    notices: MessageWriter<'w, Notice>,
}

/// Fait avancer l'effraction pendant l'étape `Force` de la montée, puis ouvre la portière.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn force_door(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<Action>>,
    axes: Res<Axes>,
    action: Res<PlayerAction>,
    mut rng: ResMut<GameRng>,
    gear: Option<ResMut<Gear>>,
    mut transition: ResMut<VehicleTransition>,
    mut run: ResMut<BreakIn>,
    mut cars: Query<(&Transform, &Lock, &mut Vehicle), Without<Player>>,
    mut doors: Query<&mut DoorIntent>,
    mut told: Told,
) {
    let forcing = |a: &&mut ActiveTransition| {
        matches!(a.kind, TransitionKind::Enter) && a.timeline.phase() == EntryPhase::Force
    };
    let Some(active) = transition.active.as_mut().filter(forcing) else {
        if run.method.is_some() {
            *run = BreakIn::default();
        }
        return;
    };
    let Ok((car, lock, mut vehicle)) = cars.get_mut(active.vehicle) else {
        active.timeline.unlock(); // rien à forcer
        return;
    };
    let dt = time.delta_secs();
    run.facing = car.right().xz();
    let mut picks = gear.as_ref().map_or(0, |g| g.picks);
    let smash = Method::Smash {
        left: SMASH_SECS,
        broken: false,
    };
    let fresh = run.method.is_none();
    let method = *run.method.get_or_insert_with(|| {
        if picks > 0 {
            Method::Pick(PickGame::new(lock.pins, &mut rng.0))
        } else {
            smash
        }
    });
    let mut ring = false;
    let mut open = None;
    let next = match method {
        Method::Smash { left, broken } => {
            let left = left - dt;
            let hit = left <= SMASH_SECS - SMASH_HIT;
            if hit && !broken {
                vehicle.value = after_glass(vehicle.value);
                told.noises.write(BreakInNoise::Glass(car.translation));
                ring = lock.alarm;
            }
            if left <= 0.0 {
                open = Some(lock.tracked);
            }
            Method::Smash { left, broken: hit }
        }
        Method::Pick(mut game) => {
            // L'appui est jugé sur le curseur affiché : il n'avance qu'après. La touche qui a lancé la
            // montée ne compte pas.
            if keys.just_pressed(Action::Interact) && !fresh {
                match game.press(&mut rng.0) {
                    Press::Set => {
                        told.noises.write(BreakInNoise::Click);
                    }
                    Press::Open => {
                        told.noises.write(BreakInNoise::Click);
                        if lock.tracked {
                            told.notices.write(Notice("TRACEUR GPS RETIRÉ".into()));
                        }
                        open = Some(false);
                    }
                    Press::Missed => {
                        told.noises.write(BreakInNoise::Snap);
                        ring = lock.alarm;
                        picks -= 1;
                    }
                }
            }
            game.step(dt);
            let punch = [Action::Melee, Action::Kick, Action::Fire]
                .iter()
                .any(|a| keys.just_pressed(*a));
            if punch || (picks == 0 && open.is_none()) {
                smash
            } else {
                Method::Pick(game)
            }
        }
    };
    run.method = Some(next);
    if let Some(mut gear) = gear.filter(|g| g.picks != picks) {
        gear.picks = picks;
    }
    if ring && !run.rang {
        run.rang = true;
        commands.entity(active.vehicle).insert(Alarm::start());
        told.crimes.write(CrimeCommitted {
            kind: CrimeKind::CarTheft,
            pos: car.translation,
            alarm: true,
        });
    }
    if let Some(tracked) = open {
        commands
            .entity(active.vehicle)
            .remove::<Lock>()
            .insert(Forced {
                rang: run.rang,
                tracked,
            });
        active.timeline.unlock();
        active.skip_armed = false; // la touche qui ouvre la serrure n'abrège pas la montée
        *run = BreakIn::default();
        return;
    }
    // Il s'en va : la portière reste fermée.
    let picking = matches!(next, Method::Pick(_));
    run.leaving = if picking && axes.movement.length() > 0.5 {
        run.leaving + dt
    } else {
        0.0
    };
    if run.leaving > GIVE_UP_SECS || action.aiming || action.pose.incapacitated() {
        if let Ok(mut door) = doors.get_mut(active.vehicle) {
            (door.open, door.busy) = (false, false);
        }
        // La vitre est déjà cassée : la voiture reste ouverte.
        if matches!(next, Method::Smash { broken: true, .. }) {
            commands
                .entity(active.vehicle)
                .remove::<Lock>()
                .insert(Forced {
                    rang: run.rang,
                    tracked: lock.tracked,
                });
        }
        transition.active = None;
        *run = BreakIn::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(pins: u8) -> (PickGame, XorShift64) {
        let mut rng = XorShift64::new(5);
        (PickGame::new(pins, &mut rng), rng)
    }

    /// Un joueur parfait : il attend que le curseur soit dans l'encoche.
    #[test]
    fn a_patient_thief_opens_any_lock() {
        for pins in 1..=4 {
            let (mut g, mut rng) = game(pins);
            let mut presses = 0;
            for _ in 0..4000 {
                g.step(1.0 / 60.0);
                if g.aligned() {
                    presses += 1;
                    if g.press(&mut rng) == Press::Open {
                        break;
                    }
                }
            }
            assert_eq!(presses, pins, "{pins} goupilles");
        }
    }

    #[test]
    fn the_needle_stays_on_the_bar_and_each_pin_is_harder() {
        let (mut g, mut rng) = game(4);
        let mut width = g.notch.1;
        for _ in 0..3 {
            for _ in 0..600 {
                g.step(0.017);
                assert!((0.0..=1.0).contains(&g.needle));
                assert!(g.notch.0 - g.notch.1 >= 0.0 && g.notch.0 + g.notch.1 <= 1.0);
            }
            g.needle = g.notch.0;
            assert_eq!(g.press(&mut rng), Press::Set);
            assert!(g.notch.1 < width);
            width = g.notch.1;
        }
    }

    #[test]
    fn a_new_notch_never_starts_under_the_needle() {
        let mut rng = XorShift64::new(9);
        for i in 0..500 {
            let mut g = PickGame::new(4, &mut rng);
            g.needle = i as f32 / 500.0;
            g.cut(&mut rng);
            assert!(!g.aligned(), "curseur {} encoche {:?}", g.needle, g.notch);
        }
    }

    #[test]
    fn a_miss_keeps_the_pins_already_set() {
        let (mut g, mut rng) = game(3);
        g.needle = g.notch.0;
        assert_eq!(g.press(&mut rng), Press::Set);
        g.needle = if g.notch.0 > 0.5 { 0.0 } else { 1.0 };
        assert_eq!(g.press(&mut rng), Press::Missed);
        assert_eq!(g.solved, 1);
    }
}
