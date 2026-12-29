//! Portières verrouillées (GTA VI) : une voiture garée peut être ouverte, verrouillée, protégée par
//! une alarme, ou suivie par un traceur GPS. Plus elle vaut cher, mieux elle est gardée. Le joueur
//! crochète la serrure (`player::breakin`) ou casse la vitre ; ce fichier ne contient que les
//! règles, et ce que devient la voiture une fois forcée.

use bevy::prelude::*;

use crate::core::{DrivenBy, Model, Stolen, Vehicle, VehicleHealth};

// --- Réglages -------------------------------------------------------------------------------

/// Paliers de prix (€) : une citadine, une berline, puis tout ce qui vaut plus.
const CHEAP: u32 = 1200;
const FAMILY: u32 = 3200;
/// Par palier : part des voitures laissées ouvertes, part de celles qui ont une alarme, et
/// goupilles de la serrure.
const OPEN_SHARE: [f32; 3] = [0.45, 0.2, 0.0];
const ALARM_SHARE: [f32; 3] = [0.1, 0.45, 1.0];
const PINS: [u8; 3] = [2, 3, 4];
/// Au-dessus de ce prix (€), un traceur GPS est caché dans la voiture.
const TRACKED: u32 = 6000;
/// Une vitre cassée fait perdre cette part de la valeur.
const GLASS_COST: f32 = 0.1;
/// Le traceur donne sa première position après ce temps (s), puis toutes les `PING_EVERY` s, et sa
/// batterie tient `TRACKER_LIFE` s.
const FIRST_PING: f32 = 18.0;
const PING_EVERY: f32 = 9.0;
const TRACKER_LIFE: f32 = 150.0;

/// La serrure d'une voiture garée. Sans ce composant, la portière est ouverte.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lock {
    pub pins: u8,
    pub alarm: bool,
    pub tracked: bool,
}

/// La portière a été forcée.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Forced {
    /// L'alarme a sonné : le vol est déjà signalé.
    pub rang: bool,
    /// Traceur toujours en place : il n'a pas été trouvé (vitre cassée).
    pub tracked: bool,
}

/// Traceur GPS d'une voiture volée. Une nouvelle peinture passe par l'atelier, qui le retire.
#[derive(Component, Debug, Clone, Copy)]
pub struct Tracker {
    left: f32,
    next: f32,
    paint: usize,
}

impl Tracker {
    pub fn new(paint: usize) -> Self {
        Self {
            left: TRACKER_LIFE,
            next: FIRST_PING,
            paint,
        }
    }

    /// Avance de `dt` ; vrai quand il envoie sa position.
    fn tick(&mut self, dt: f32) -> bool {
        self.left -= dt;
        self.next -= dt;
        if self.next > 0.0 {
            return false;
        }
        self.next += PING_EVERY;
        true
    }
}

/// Une voiture volée vient de donner sa position à la police.
#[derive(Message, Debug, Clone, Copy)]
pub struct TrackerPing {
    pub car: Entity,
    pub pos: Vec3,
    pub paint: usize,
}

fn tier(value: u32) -> usize {
    if value <= CHEAP {
        0
    } else if value <= FAMILY {
        1
    } else {
        2
    }
}

/// Comment une voiture à ce prix est gardée. `roll` et `alarm_roll` : deux tirages dans [0, 1[.
/// `None` : son propriétaire l'a laissée ouverte.
pub fn lock_for(value: u32, roll: f32, alarm_roll: f32) -> Option<Lock> {
    let t = tier(value);
    (roll >= OPEN_SHARE[t]).then_some(Lock {
        pins: PINS[t],
        alarm: alarm_roll < ALARM_SHARE[t],
        tracked: value >= TRACKED,
    })
}

/// Valeur d'une voiture à la vitre cassée.
pub fn after_glass(value: u32) -> u32 {
    (value as f32 * (1.0 - GLASS_COST)).round() as u32
}

/// Le traceur d'une voiture volée envoie sa position tant que sa batterie tient, que la voiture
/// roule encore, et qu'elle n'est pas passée à la peinture.
pub(super) fn track(
    mut commands: Commands,
    time: Res<Time>,
    mut cars: Query<
        (
            Entity,
            &Transform,
            &mut Tracker,
            Option<&Model>,
            &VehicleHealth,
            Has<DrivenBy>,
        ),
        (With<Vehicle>, With<Stolen>),
    >,
    mut pings: MessageWriter<TrackerPing>,
) {
    for (car, tf, mut tracker, model, hp, driven) in &mut cars {
        let paint = model.map_or(tracker.paint, |m| m.paint);
        if paint != tracker.paint || hp.hp <= 0.0 || tracker.left <= 0.0 {
            commands.entity(car).remove::<Tracker>();
            continue;
        }
        // Abandonnée, elle ne mène plus à personne.
        if tracker.tick(time.delta_secs()) && driven {
            pings.write(TrackerPing {
                car,
                pos: tf.translation,
                paint,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dearer_the_car_the_better_it_is_guarded() {
        assert_eq!(
            lock_for(900, 0.3, 0.9),
            None,
            "une vieille citadine ouverte"
        );
        let city = lock_for(900, 0.9, 0.5).expect("verrouillée");
        let family = lock_for(2500, 0.9, 0.4).expect("verrouillée");
        let sport = lock_for(15000, 0.0, 0.99).expect("jamais ouverte");
        assert!(city.pins < family.pins && family.pins < sport.pins);
        assert!(!city.alarm && family.alarm && sport.alarm);
        assert!(!family.tracked && sport.tracked);
    }

    #[test]
    fn about_a_third_of_the_street_is_left_open() {
        let mut rng = crate::core::XorShift64::new(11);
        let values = [900, 1100, 1500, 1800, 2500, 6000];
        let n = 3000;
        let open = (0..n)
            .filter(|i| lock_for(values[i % values.len()], rng.next_f32(), 0.5).is_none())
            .count();
        let share = open as f32 / n as f32;
        assert!((0.18..0.35).contains(&share), "{share}");
    }

    #[test]
    fn a_tracker_pings_at_a_steady_pace() {
        let mut t = Tracker::new(0);
        let pings = (0..600).filter(|_| t.tick(0.1)).count();
        // 60 s : à 18, 27, 36, 45 et 54 s.
        assert_eq!(pings, 5);
    }

    #[test]
    fn a_broken_window_costs_a_tenth() {
        assert_eq!(after_glass(2000), 1800);
    }

    /// Repeinte, la voiture ne donne plus sa position.
    #[test]
    fn a_new_paint_removes_the_tracker() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<TrackerPing>()
            .add_systems(Update, track);
        let car = app
            .world_mut()
            .spawn((
                Vehicle {
                    kind: crate::core::VehicleKind::Sedan,
                    value: 9000,
                },
                Stolen,
                Transform::default(),
                Model { spec: 0, paint: 2 },
                VehicleHealth::default(),
                DrivenBy(Entity::PLACEHOLDER),
                Tracker::new(2),
            ))
            .id();
        let pings = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(FIRST_PING + 0.1));
            app.update();
            app.world_mut()
                .resource_mut::<Messages<TrackerPing>>()
                .drain()
                .count()
        };
        assert_eq!(pings(&mut app), 1);
        app.world_mut().get_mut::<Model>(car).expect("modèle").paint = 5;
        assert_eq!(pings(&mut app), 0);
        assert!(app.world().get::<Tracker>(car).is_none());
    }
}
