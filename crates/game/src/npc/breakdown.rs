//! Automobiliste en panne (scène de rue, GTA VI) : une voiture du trafic s'arrête, capot fumant et
//! feux de détresse allumés ; son conducteur attend devant et fait signe. Le joueur peut la réparer
//! (E, quelques secondes sans bouger) contre un billet. Le temps que le conducteur regagne sa
//! portière, il peut aussi partir avec : une voiture en panne, elle, ne démarre pas.
//!
//! La voiture porte `traffic::Stalled` : le trafic la contourne. Les règles (`spot`, `Work`) sont
//! pures, testées en bas.

use super::*;
use crate::core::WantedLevel as Wanted;
use crate::core::{Model, Traffic, VEHICLE_MAX_HP, VehicleHealth};
use crate::hud::feed::{Filmed, Story};
use crate::hud::minimap::StreetMarks;
use crate::mission::PhoneInfo;
use crate::player::{Cutscene, Gesture};
use crate::session::estate::Gear;
use crate::traffic::{Broken, Stalled, TrafficAi};
use crate::vehicle::catalog::SPECS;
use crate::vehicle::doors::DoorIntent;
use crate::vehicle::fleet::Fleet;
use chat::{Speech, pick};
use scuffle::OnStage;

// --- Réglages -------------------------------------------------------------------------------

/// Temps entre deux pannes (s), et entre deux essais quand aucune voiture ne convient.
const EVERY: (f32, f32) = (150.0, 300.0);
const RETRY: f32 = 3.0;
/// La voiture est entre ces distances du joueur (m), hors de sa vue.
const DIST: (f32, f32) = (35.0, 110.0);
/// Santé de la voiture en panne : elle fume, sans brûler.
const SMOKING_HP: f32 = 46.0;
/// Le conducteur attend devant son capot, à droite (m).
const AHEAD: f32 = 0.75;
const ASIDE: f32 = 0.95;
/// Il fait signe et parle au joueur à moins de tant de mètres, toutes les tant de secondes.
const HAIL_DIST: f32 = 16.0;
const HAIL_EVERY: f32 = 9.0;
/// Portée (m) de E autour du milieu du pare-chocs avant, et durée de la réparation (s).
const REACH: f32 = 1.9;
const REPAIR_SECS: f32 = 5.0;
/// Un geste refait avant sa fin reste continu (s).
const GESTURE_SECS: f32 = 0.6;
/// Merci d'abord, puis il regagne sa portière ; il y met au plus tant de secondes.
const THANKS_SECS: f32 = 2.4;
const WALK_SECS: f32 = 9.0;
/// À la portière (m), puis le temps de monter (s).
const AT_DOOR: f32 = 0.7;
const DOOR_SIDE: f32 = 0.45;
const BOARD_SECS: f32 = 0.7;
/// Sans aide après ce temps (s), il se débrouille. Plus loin que ça (m), la scène est finie.
const PATIENCE: f32 = 150.0;
const LOST: f32 = 170.0;
/// Billet (€), et ce que la scène change à la réputation du joueur.
const REWARD: (f32, f32) = (30.0, 90.0);
const HELPED: i32 = 8;
const ROBBED: i32 = -12;

const CALLS: &[&str] = &[
    "Vous vous y connaissez en moteurs ?",
    "Hé ! Elle vient de me lâcher, vous pouvez m'aider ?",
    "La dépanneuse, c'est deux heures d'attente...",
];
const THANKS: &[&str] = &[
    "Elle tourne ! Tenez, c'est pour vous.",
    "Vous me sauvez la journée. Merci !",
    "Sérieux ? Comme ça, en cinq secondes ?",
];
const OUTRAGE: &[&str] = &[
    "Ma voiture ! Revenez !",
    "Je rêve... Il me répare la voiture et il la vole !",
];
const ALONE: &str = "Ah ! C'est reparti.";

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Les endroits qui comptent autour d'une voiture de demi-dimensions `half` (largeur, longueur).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spots {
    /// Milieu du pare-chocs avant.
    nose: Vec2,
    /// Où attend le conducteur, et le coin qu'il contourne pour rejoindre sa portière.
    wait: Vec2,
    corner: Vec2,
    door: Vec2,
}

fn spots(at: Vec2, fwd: Vec2, half: Vec2) -> Spots {
    let left = Vec2::new(fwd.y, -fwd.x);
    let nose = at + fwd * half.y;
    Spots {
        nose,
        wait: nose + fwd * AHEAD - left * ASIDE,
        corner: nose + fwd * AHEAD + left * (half.x + DOOR_SIDE),
        door: at + left * (half.x + DOOR_SIDE),
    }
}

/// La réparation : elle avance tant que le geste dure, et garde ce qui est fait.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Work(f32);

impl Work {
    /// Avance d'une image. `true` : c'est réparé.
    fn step(&mut self, busy: bool, dt: f32) -> bool {
        if busy {
            self.0 += dt;
        }
        self.0 >= REPAIR_SECS
    }

    fn percent(self) -> u32 {
        (self.0 / REPAIR_SECS * 100.0).clamp(0.0, 99.0) as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    /// Il attend de l'aide.
    Waiting,
    /// Réparée : il remercie, puis regagne sa portière.
    Fixed,
    /// Il monte.
    Boarding,
}

struct Scene {
    car: Entity,
    driver: Entity,
    /// Demi-largeur et demi-longueur (m) de la voiture.
    half: Vec2,
    spots: Spots,
    step: Step,
    /// Temps passé dans cette étape (s), et avant le prochain appel.
    t: f32,
    hail: f32,
    work: Work,
    /// Le joueur a les mains dans le moteur : son geste vient d'ici, pas d'un coffre voisin.
    helping: bool,
}

/// La panne en cours, et l'attente avant la prochaine.
#[derive(Resource)]
pub(crate) struct Breakdown {
    scene: Option<Scene>,
    pub(crate) next: f32,
}

impl Default for Breakdown {
    fn default() -> Self {
        Self {
            scene: None,
            next: EVERY.0,
        }
    }
}

impl Breakdown {
    /// Pour le journal des scénarios.
    pub(crate) fn status(&self) -> String {
        self.scene.as_ref().map_or_else(
            || format!("prochaine dans {:.0} s", self.next),
            |s| {
                let done = s.work.percent();
                format!("{:?} {:.1} s, réparée à {done} %", s.step, s.t)
            },
        )
    }

    /// La voiture, le capot et la portière, tant qu'il attend ou qu'il n'est pas remonté.
    pub(crate) fn place(&self) -> Option<(Entity, Vec2, Vec2)> {
        self.scene
            .as_ref()
            .map(|s| (s.car, s.spots.nose, s.spots.door))
    }

    pub(crate) fn repaired(&self) -> bool {
        self.scene.as_ref().is_some_and(|s| s.step != Step::Waiting)
    }
}

// --- Systèmes -------------------------------------------------------------------------------

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Breakdown>()
        .add_systems(OnEnter(AppState::MainMenu), |mut b: ResMut<Breakdown>| {
            *b = Breakdown::default();
        })
        .add_systems(
            Update,
            repair
                .in_set(GameSet::Input)
                .after(InteractSet)
                .before(crate::player::BoardSet)
                .run_if(in_state(AppState::Playing).and_then(in_state(PlayerMode::OnFoot))),
        )
        .add_systems(
            Update,
            (start, run)
                .chain()
                // Un vol se lit sur la voiture avant que la scène ne se termine.
                .after(spawn_carjack_drivers)
                .after(fear_the_gun)
                .before(move_peds)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            mark.after(snatch::show)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

/// De temps en temps, une voiture tombe en panne hors de vue.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn start(
    mut commands: Commands,
    time: Res<Time>,
    (wanted, info, cutscene, alerts): (Res<Wanted>, Res<PhoneInfo>, Res<Cutscene>, Res<Alerts>),
    (walks, crowd, fleet): (Option<Res<WalkMap>>, Option<Res<CrowdAssets>>, Res<Fleet>),
    town: InTown,
    cam: Query<&Transform, crate::core::MainCamera>,
    mut cars: Query<
        (
            Entity,
            &Transform,
            &TrafficAi,
            &Model,
            &mut LinearVelocity,
            &mut VehicleHealth,
        ),
        (With<Traffic>, Without<Stalled>, Without<Camera3d>),
    >,
    mut people: RigFactory,
    mut rng: ResMut<GameRng>,
    mut breakdown: ResMut<Breakdown>,
) {
    if breakdown.scene.is_some() {
        return;
    }
    breakdown.next -= time.delta_secs();
    let (Some(walks), Some(crowd), Some(me)) = (walks, crowd, town.pos()) else {
        return;
    };
    if breakdown.next > 0.0 {
        return;
    }
    breakdown.next = RETRY;
    let quiet = wanted.stars == 0
        && !town.indoors()
        && !cutscene.playing()
        && !info.mission_busy
        && !info.job_running;
    if !quiet {
        return;
    }
    let view = crate::traffic::camera_view(&cam, me, false);
    let found = cars
        .iter()
        .filter_map(|(e, tf, ai, model, _, hp)| {
            let at = tf.translation.xz();
            let fwd = tf.forward().xz().normalize_or(Vec2::NEG_Y);
            let half = fleet.size(SPECS[model.spec].body()) / 2.0;
            let spots = spots(at, fwd, Vec2::new(half.x, half.z));
            let fits = (DIST.0..DIST.1).contains(&at.distance(me))
                && hp.hp > SMOKING_HP
                && ai.can_stall(at)
                && !view.sees_car(walks.walls(), at, fwd)
                && walks.clear(at, spots.wait)
                && walks.clear(spots.corner, spots.door)
                && alerts.around(at, ONLOOK).is_none();
            fits.then_some((e, at, fwd, Vec2::new(half.x, half.z), spots))
        })
        .min_by(|a, b| a.1.distance(me).total_cmp(&b.1.distance(me)));
    let Some((car, at, fwd, half, spots)) = found else {
        return;
    };
    if let Ok((.., mut speed, mut hp)) = cars.get_mut(car) {
        speed.0 = Vec3::ZERO;
        hp.hp = SMOKING_HP;
    }
    commands
        .entity(car)
        .insert((Stalled { held: true }, Broken));
    let idle = State::Idle {
        left: f32::INFINITY,
        act: Act::Phone,
        face: Some(at),
    };
    let ped = Ped::new(idle, spots.wait, yaw_of(-fwd));
    let look = rng.0.below(LOOKS) as u64;
    let look = (Look::civilian(look), look);
    let name = "Automobiliste en panne";
    let driver = spawn_ped(&mut commands, &mut people, &crowd, look, name, ped);
    commands.entity(driver).insert(OnStage);
    breakdown.scene = Some(Scene {
        car,
        driver,
        half,
        spots,
        step: Step::Waiting,
        t: 0.0,
        hail: 0.0,
        work: Work::default(),
        helping: false,
    });
    info!("PANNE : une voiture à {:.0} m", at.distance(me));
}

/// E devant le capot : il répare, tant qu'il ne bouge pas.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn repair(
    mut keys: ResMut<ButtonInput<Action>>,
    hands: crate::player::Occupied,
    riding: Res<crate::player::bike::Riding>,
    player: Single<&Transform, (With<Player>, Without<Ped>)>,
    mut breakdown: ResMut<Breakdown>,
    cars: Query<&Transform, With<Vehicle>>,
    mut gesture: ResMut<Gesture>,
    (mut offers, mut prompt): (ResMut<Offers>, ResMut<Prompt>),
) {
    let Some(scene) = breakdown.scene.as_mut() else {
        return;
    };
    scene.helping &= gesture.doing(Act::Grab);
    // Pendant les remerciements, un E de trop ne doit pas voler la voiture.
    let thanks = scene.step == Step::Fixed && scene.t < THANKS_SECS;
    if scene.step != Step::Waiting && !thanks {
        return;
    }
    let me = player.translation.xz();
    let level = cars
        .get(scene.car)
        .is_ok_and(|car| (car.translation.y - player.translation.y).abs() < 3.0);
    if hands.busy() || riding.0.is_some() || !level || me.distance(scene.spots.nose) > REACH {
        return;
    }
    if thanks || scene.helping {
        keys.clear_just_pressed(Action::Interact);
    }
    if thanks {
        return;
    }
    if scene.helping {
        prompt.invite(&format!("RÉPARATION : {} %", scene.work.percent()));
        return;
    }
    offers.offer(Action::Interact, PRIORITY_PLACE, "Réparer");
    prompt.invite("E : réparer la voiture");
    if keys.just_pressed(Action::Interact) {
        keys.clear_just_pressed(Action::Interact);
        gesture.wave(Act::Grab, REPAIR_SECS + GESTURE_SECS, scene.spots.nose - me);
        scene.helping = true;
    }
}

/// La panne, de l'appel à l'aide au départ.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn run(
    mut commands: Commands,
    time: Res<Time>,
    (town, walks, mode): (
        InTown,
        Option<Res<WalkMap>>,
        Res<bevy::prelude::State<PlayerMode>>,
    ),
    mut breakdown: ResMut<Breakdown>,
    mut cars: Query<(&Transform, &mut VehicleHealth, Has<Traffic>), With<Vehicle>>,
    mut peds: Query<(&Transform, &mut Ped, &PedVisual)>,
    mut gesture: ResMut<Gesture>,
    (mut speech, mut rng): (ResMut<Speech>, ResMut<GameRng>),
    (mut money, mut gear): (ResMut<Money>, ResMut<Gear>),
    mut notices: MessageWriter<Notice>,
    mut films: MessageWriter<Filmed>,
) {
    let dt = time.delta_secs();
    let (Some(walks), Some(me)) = (walks, town.pos()) else {
        return;
    };
    let Some(scene) = breakdown.scene.as_mut() else {
        return;
    };
    scene.t += dt;
    let (car, driver) = (scene.car, scene.driver);
    let on_foot = *mode.get() == PlayerMode::OnFoot && !town.indoors();
    let Ok((place, mut hp, on_the_road)) = cars.get_mut(car) else {
        // La voiture a disparu avec sa rue.
        commands.entity(driver).try_despawn();
        end(&mut commands, &mut breakdown, &mut rng, true);
        return;
    };
    // On peut la pousser : les repères la suivent.
    let fwd = place.forward().xz().normalize_or(Vec2::NEG_Y);
    scene.spots = self::spots(place.translation.xz(), fwd, scene.half);
    let spots = scene.spots;
    let near = me.distance(spots.nose);
    let calm = peds
        .get(driver)
        .ok()
        .filter(|(_, ped, _)| ped.alive() && !matches!(ped.state, State::Flee { .. }))
        .map(|(tf, ..)| tf.translation.xz());
    let scared = peds.get(driver).is_ok_and(|(_, ped, _)| {
        matches!(
            ped.state,
            State::Surrender { .. } | State::Cower { .. } | State::Dodge { .. }
        )
    });
    if !on_the_road {
        // Le joueur part avec.
        if let Some(at) = calm {
            leave(&mut peds, &walks, driver, at, spots.nose);
            speech.say(driver, pick(OUTRAGE, rng.0.next_f32()), 0.3);
        }
        gear.manners = (gear.manners + ROBBED).clamp(-100, 100);
        end(&mut commands, &mut breakdown, &mut rng, true);
        info!("PANNE : le joueur part avec la voiture");
        return;
    }
    let Some(at) = calm.filter(|_| hp.hp > 0.0) else {
        // Il a fui, il est tombé, ou la voiture a brûlé : elle reste là, abandonnée.
        end(&mut commands, &mut breakdown, &mut rng, false);
        info!("PANNE : abandonnée");
        return;
    };
    if near > LOST {
        commands.entity(driver).try_despawn();
        hp.hp = VEHICLE_MAX_HP;
        end(&mut commands, &mut breakdown, &mut rng, true);
        return;
    }
    if scared {
        return; // une arme pointée sur lui, ou une voiture : il ne pense plus à la sienne
    }
    let mut hold = |act: Act, face: Vec2| {
        if let Ok((_, mut ped, _)) = peds.get_mut(driver) {
            ped.state = State::Idle {
                left: 0.5,
                act,
                face: Some(face),
            };
        }
    };
    match scene.step {
        Step::Waiting => {
            scene.hail -= dt;
            let seen = on_foot && near < HAIL_DIST && walks.clear(at, me);
            if seen && scene.hail <= 0.0 && !gesture.active() {
                scene.hail = HAIL_EVERY;
                speech.say(driver, pick(CALLS, rng.0.next_f32()), 0.0);
            }
            let busy = on_foot && near < REACH && scene.helping && gesture.doing(Act::Grab);
            if busy {
                hold(Act::Free, spots.nose);
            } else if seen && scene.hail > HAIL_EVERY - 3.0 {
                hold(Act::Hail, me);
            } else {
                hold(Act::Phone, spots.nose);
            }
            let helped = scene.work.step(busy, dt);
            if helped || (scene.t > PATIENCE && !busy) {
                (scene.step, scene.t) = (Step::Fixed, 0.0);
                hp.hp = VEHICLE_MAX_HP;
                commands.entity(car).try_remove::<Broken>();
            }
            if helped {
                gesture.stop();
                let euros = snatch::amount(rng.0.next_f32(), REWARD);
                money.0 = money.0.saturating_add(euros);
                gear.manners = (gear.manners + HELPED).clamp(-100, 100);
                notices.write(Notice(format!("VOITURE RÉPARÉE : +{euros} €")));
                speech.say(driver, pick(THANKS, rng.0.next_f32()), 0.2);
                films.write(Filmed {
                    story: Story::Repair,
                    at,
                    watchers: 1,
                });
                info!("PANNE : réparée, {euros} €");
            } else if scene.step == Step::Fixed {
                speech.say(driver, ALONE, 0.0);
                info!("PANNE : repartie toute seule");
            }
        }
        Step::Fixed if scene.t < THANKS_SECS => {
            let face = if on_foot && near < HAIL_DIST {
                me
            } else {
                spots.nose
            };
            hold(Act::Talk, face);
        }
        Step::Fixed => {
            if at.distance(spots.door) < AT_DOOR || scene.t > THANKS_SECS + WALK_SECS {
                (scene.step, scene.t) = (Step::Boarding, 0.0);
                hold(Act::Grab, spots.door + (spots.door - spots.corner).perp());
                commands.entity(car).insert(DoorIntent {
                    side: 1.0,
                    open: true,
                    busy: false,
                });
            } else if let Ok((_, mut ped, _)) = peds.get_mut(driver)
                && !(ped.state == State::Walk
                    && ped
                        .path
                        .last()
                        .is_some_and(|p| p.distance(spots.door) < 0.3))
            {
                ped.state = State::Walk;
                (ped.at, ped.side, ped.lane) = (at, 0.0, 0.0);
                (ped.path, ped.idx) = (vec![at, spots.corner, spots.door], 1);
            }
        }
        Step::Boarding => {
            if scene.t > BOARD_SECS {
                commands.entity(driver).try_despawn();
                commands.entity(car).insert(DoorIntent {
                    side: 1.0,
                    open: false,
                    busy: false,
                });
                end(&mut commands, &mut breakdown, &mut rng, true);
                info!("PANNE : le conducteur est reparti");
            }
        }
    }
}

/// Il s'en va à pied, dos à `from`.
fn leave(
    peds: &mut Query<(&Transform, &mut Ped, &PedVisual)>,
    walks: &WalkMap,
    who: Entity,
    pos: Vec2,
    from: Vec2,
) {
    let Ok((_, mut ped, _)) = peds.get_mut(who) else {
        return;
    };
    if let Some((seg, path)) = walks.join(pos, Danger::at(from)) {
        (ped.at, ped.side) = (pos, 0.0);
        (ped.seg, ped.path, ped.idx) = (seg, path, 1);
    }
    ped.state = State::Walk;
}

/// La scène est finie. La voiture repart, ou reste là, abandonnée.
fn end(commands: &mut Commands, breakdown: &mut Breakdown, rng: &mut GameRng, goes: bool) {
    if let Some(scene) = breakdown.scene.take() {
        commands.entity(scene.driver).try_remove::<OnStage>();
        if goes {
            commands.entity(scene.car).try_remove::<(Stalled, Broken)>();
        } else {
            commands
                .entity(scene.car)
                .try_insert(Stalled { held: false });
        }
    }
    breakdown.next = range(rng, EVERY);
}

/// La panne sur la minimap.
fn mark(
    breakdown: Res<Breakdown>,
    player: Query<&Transform, With<Player>>,
    mut marks: ResMut<StreetMarks>,
) {
    let (Some(scene), Ok(me)) = (&breakdown.scene, player.single()) else {
        return;
    };
    let nose = scene.spots.nose;
    if scene.step == Step::Waiting && nose.distance(me.translation.xz()) < DIST.1 {
        marks.0.push(nose.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn he_waits_in_front_on_the_right_and_boards_on_the_left() {
        // Vers le nord (-Z) : la droite est vers l'est (+X).
        let half = Vec2::new(0.95, 2.3);
        let s = spots(Vec2::ZERO, Vec2::NEG_Y, half);
        assert!(s.nose.distance(Vec2::new(0.0, -2.3)) < 1e-5);
        assert!(s.wait.x > 0.5 && s.wait.y < -2.3 - 0.5, "{:?}", s.wait);
        assert!(s.door.x < -0.95 && s.door.y.abs() < 1e-5, "{:?}", s.door);
        // Du capot à la portière, il ne traverse pas la voiture.
        for (a, b) in [(s.wait, s.corner), (s.corner, s.door)] {
            for i in 0..=20 {
                let p = a.lerp(b, i as f32 / 20.0);
                assert!(p.x.abs() > half.x || p.y.abs() > half.y, "{p:?}");
            }
        }
    }

    #[test]
    fn letting_go_keeps_what_is_done() {
        let mut work = Work::default();
        let half = (REPAIR_SECS / 2.0 / 0.1) as usize;
        for _ in 0..half {
            assert!(!work.step(true, 0.1));
        }
        let done = work.percent();
        assert!((40..=60).contains(&done), "{done}");
        for _ in 0..1000 {
            assert!(!work.step(false, 0.1));
        }
        assert_eq!(work.percent(), done);
        assert!((0..=half + 1).any(|_| work.step(true, 0.1)));
    }
}
