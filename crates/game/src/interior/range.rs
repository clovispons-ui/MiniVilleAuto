//! Le stand de tir derrière l'armurerie (P95). Une porte dans la boutique y mène ; au pas de tir, E
//! paie une série : des silhouettes de tôle pivotent face au tireur, de plus en plus vite, et
//! certaines sont des passants à épargner. Le stand fournit les balles.
//!
//! La série (`Run`, `Figure`, `zone`, `prize`) est sans ECS, testée en bas. Le reste pose les
//! silhouettes, lit les impacts de `combat::guns` et paie.

use avian3d::prelude::*;
use bevy::audio::Volume;
use bevy::prelude::*;

use super::layout::{FIRING, SLOT_Z, SLOTS};
use super::{Inside, InteractSet, InteriorPart, Prompt, world_of};
use crate::combat::GunShot;
use crate::combat::guns::{BulletImpact, Equipped, ShootingSet};
use crate::combat::rules::{WEAPONS, WeaponMode};
use crate::core::{AppState, GameLayer, GameRng, GameSet, Money, Player};
use crate::input::feedback::Notice;
use crate::input::offers::PRIORITY_PLACE;
use crate::input::{Action, Offers};
use crate::mission::{Records, RecordsFile};
use crate::npc::pigeons::Shape;
use crate::player::Occupied;
use crate::session::estate::Gear;

// --- Réglages -------------------------------------------------------------------------------

/// Durée d'une série (s), compte à rebours compris à part, et son prix (€).
pub(crate) const SERIES: f32 = 45.0;
const READY: f32 = 3.0;
const FEE: u32 = 15;
/// On paie à cette distance (m) du pas de tir, en profondeur.
const LINE_REACH: f32 = 1.6;
/// Le temps qu'une silhouette met à pivoter (s), et le répit entre deux apparitions au même rail.
const TURN: f32 = 0.16;
/// Rythme : jusqu'à telle heure (s), une silhouette toutes les tant de secondes, visible tant de
/// secondes, qui va et vient de tant de mètres, avec telle part de passants.
struct Pace {
    until: f32,
    every: f32,
    stay: f32,
    sway: f32,
    friends: f32,
}
const PACES: [Pace; 3] = [
    Pace {
        until: 14.0,
        every: 1.7,
        stay: 3.0,
        sway: 0.0,
        friends: 0.0,
    },
    Pace {
        until: 30.0,
        every: 1.35,
        stay: 2.7,
        sway: 0.9,
        friends: 0.2,
    },
    Pace {
        until: SERIES,
        every: 1.0,
        stay: 2.2,
        sway: 1.5,
        friends: 0.25,
    },
];
/// Les silhouettes restent dans cette demi-largeur (m) et vont et viennent à cette allure (rad/s).
const HALF_WIDE: f32 = 3.1;
const SWAY_RATE: (f32, f32) = (0.9, 1.7);
/// Points : tête, cœur, corps ; et ce que coûte un passant.
const HEAD: i32 = 10;
const HEART: i32 = 8;
const BODY: i32 = 5;
const FRIEND: i32 = -15;
/// Médailles : points, prime (€) versée la première fois seulement, nom.
const MEDALS: [(i32, u32, &str); 3] = [(90, 60, "BRONZE"), (150, 150, "ARGENT"), (190, 400, "OR")];
/// Le résultat reste affiché (s), et les points d'une touche (s).
const SHOW_SECS: f32 = 6.0;
pub(crate) const GAIN_SECS: f32 = 0.9;
/// La silhouette : hauteur de son centre (m) ; tête et cœur (centre au-dessus, demi-axes).
const CENTER_Y: f32 = 1.28;
const HEAD_AT: (f32, [f32; 2]) = (0.50, [0.125, 0.165]);
const HEART_AT: (f32, f32) = (0.08, 0.12);
const TRUNK: (f32, [f32; 2]) = (-0.08, [0.25, 0.44]);
const SHOULDERS: (f32, [f32; 2]) = (0.16, [0.27, 0.17]);
const DING_VOLUME: f32 = 0.55;

// --- La série, sans ECS ---------------------------------------------------------------------

/// Une silhouette sur son rail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Figure {
    x: f32,
    sway: f32,
    rate: f32,
    pub(crate) friend: bool,
    age: f32,
    stay: f32,
    hit: bool,
}

impl Figure {
    /// Tirée au sort pour l'heure `t` de la série.
    fn draw(t: f32, rolls: [f32; 4]) -> Self {
        let pace = pace(t);
        let sway = pace.sway * (0.4 + 0.6 * rolls[0]);
        let wide = HALF_WIDE - sway;
        Self {
            x: (rolls[1] * 2.0 - 1.0) * wide,
            sway,
            rate: SWAY_RATE.0 + (SWAY_RATE.1 - SWAY_RATE.0) * rolls[2],
            friend: rolls[3] < pace.friends,
            age: 0.0,
            stay: pace.stay,
            hit: false,
        }
    }

    pub(crate) fn x(&self) -> f32 {
        self.x + self.sway * (self.rate * self.age).sin()
    }

    /// 0 : de profil, invisible du tireur ; 1 : de face.
    pub(crate) fn shown(&self) -> f32 {
        (self.age / TURN)
            .min((self.stay - self.age) / TURN)
            .clamp(0.0, 1.0)
    }
}

fn pace(t: f32) -> &'static Pace {
    PACES
        .iter()
        .find(|p| t < p.until)
        .unwrap_or(&PACES[PACES.len() - 1])
}

/// Points d'une balle arrivée à `x`, `y` du centre de la silhouette.
fn zone(x: f32, y: f32) -> i32 {
    let (up, [a, b]) = HEAD_AT;
    if (x / a).hypot((y - up) / b) <= 1.05 {
        HEAD
    } else if x.hypot(y - HEART_AT.0) <= HEART_AT.1 {
        HEART
    } else {
        BODY
    }
}

/// Le nom de la médaille gagnée avec `points`.
pub(crate) fn medal(points: i32) -> Option<&'static str> {
    MEDALS.iter().rfind(|m| points >= m.0).map(|m| m.2)
}

/// Points à atteindre pour la médaille suivante.
pub(crate) fn next_medal(points: i32) -> Option<(i32, &'static str)> {
    MEDALS.iter().find(|m| points < m.0).map(|m| (m.0, m.2))
}

/// Primes gagnées : celles des médailles que `points` atteint et que `best`, la meilleure série de la
/// partie, n'avait pas.
fn prize(points: i32, best: u32) -> u32 {
    let had = i32::try_from(best).unwrap_or(i32::MAX);
    MEDALS
        .iter()
        .filter(|m| points >= m.0 && had < m.0)
        .map(|m| m.1)
        .sum()
}

/// Une série en cours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Run {
    /// Compte à rebours, puis heure de la série (s).
    pub(crate) ready: f32,
    t: f32,
    next: f32,
    pub(crate) rails: [Option<Figure>; SLOTS],
    pub(crate) points: i32,
    pub(crate) shots: u32,
    pub(crate) hits: u32,
    /// La dernière touche : ses points, et depuis quand (s).
    pub(crate) gain: Option<(i32, f32)>,
}

impl Run {
    fn new() -> Self {
        Self {
            ready: READY,
            t: 0.0,
            next: 0.0,
            rails: [None; SLOTS],
            points: 0,
            shots: 0,
            hits: 0,
            gain: None,
        }
    }

    pub(crate) fn left(&self) -> f32 {
        (SERIES - self.t).max(0.0)
    }

    /// Avance de `dt` ; `roll` donne un nombre de 0 à 1. Vrai quand la série est finie.
    fn step(&mut self, dt: f32, mut roll: impl FnMut() -> f32) -> bool {
        self.gain = self
            .gain
            .map(|(g, age)| (g, age + dt))
            .filter(|g| g.1 < GAIN_SECS);
        if self.ready > 0.0 {
            self.ready -= dt;
            return false;
        }
        self.t += dt;
        for rail in &mut self.rails {
            if let Some(f) = rail {
                f.age += dt;
                if f.age >= f.stay {
                    *rail = None;
                }
            }
        }
        self.next -= dt;
        let free = self.rails.iter().filter(|r| r.is_none()).count();
        // Les dernières ont le temps de se montrer.
        if self.next <= 0.0 && free > 0 && self.left() > 1.0 {
            self.next = pace(self.t).every;
            let pick = ((roll() * free as f32) as usize).min(free - 1);
            let t = self.t;
            if let Some(rail) = self.rails.iter_mut().filter(|r| r.is_none()).nth(pick) {
                *rail = Some(Figure::draw(t, [(); 4].map(|()| roll())));
            }
        }
        self.left() <= 0.0
    }

    /// Une salve a touché la silhouette du rail `i` : `best` points au mieux. Elle ne compte
    /// qu'une fois, puis se retourne.
    fn strike(&mut self, i: usize, best: i32) -> Option<i32> {
        let f = self.rails.get_mut(i)?.as_mut().filter(|f| !f.hit)?;
        f.hit = true;
        f.stay = f.stay.min(f.age + 2.0 * TURN);
        let gain = if f.friend { FRIEND } else { best };
        self.points += gain;
        self.hits += u32::from(!f.friend);
        self.gain = Some((gain, 0.0));
        Some(gain)
    }
}

/// Une fois la série finie.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Score {
    pub(crate) points: i32,
    /// Touches pour cent tirs.
    pub(crate) accuracy: u32,
    pub(crate) best: u32,
    pub(crate) record: bool,
}

#[derive(Resource, Default)]
pub(crate) struct Range {
    pub(crate) run: Option<Run>,
    /// Le dernier résultat, et le temps d'affichage qui lui reste (s).
    pub(crate) score: Option<(Score, f32)>,
}

impl Range {
    /// Où viser (monde) : la plus vieille silhouette de face qui n'est pas un passant.
    pub(crate) fn mark(&self) -> Option<Vec3> {
        let run = self.run.as_ref()?;
        let (i, f) = run
            .rails
            .iter()
            .enumerate()
            .filter_map(|(i, r)| Some((i, r.as_ref()?)))
            .filter(|(_, f)| !f.friend && !f.hit && f.shown() >= 1.0)
            .max_by(|a, b| a.1.age.total_cmp(&b.1.age))?;
        Some(world_of([f.x(), SLOT_Z[i]]) + Vec3::Y * (CENTER_Y + HEART_AT.0))
    }
}

// --- Systèmes -------------------------------------------------------------------------------

/// La silhouette du rail n° `i`.
#[derive(Component)]
struct Rail(usize);

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Range>()
        .add_systems(
            Update,
            at_the_line
                .in_set(GameSet::Input)
                .after(InteractSet)
                .before(crate::player::BoardSet)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (hang, play)
                .chain()
                .after(ShootingSet)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

/// Pend les silhouettes en entrant, de profil, et remet tout à zéro en sortant.
fn hang(
    mut commands: Commands,
    inside: Res<Inside>,
    rails: Query<(), With<Rail>>,
    mut range: ResMut<Range>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if !inside.range() {
        if range.run.is_some() || range.score.is_some() {
            *range = Range::default();
        }
        return;
    }
    if !rails.is_empty() {
        return;
    }
    let steel = materials.add(StandardMaterial {
        perceptual_roughness: 0.55,
        metallic: 0.2,
        ..default()
    });
    let looks = [false, true].map(|friend| meshes.add(figure_mesh(friend)));
    for (i, z) in SLOT_Z.into_iter().enumerate() {
        let part = |half: [f32; 2], y: f32| {
            (
                Vec3::Y * y,
                Quat::IDENTITY,
                Collider::cuboid(half[0] * 1.8, half[1] * 1.9, 0.03),
            )
        };
        commands
            .spawn((
                Name::new("Cible en tôle"),
                InteriorPart,
                Rail(i),
                RigidBody::Kinematic,
                Collider::compound(vec![part(TRUNK.1, TRUNK.0), part(HEAD_AT.1, HEAD_AT.0)]),
                CollisionLayers::new(GameLayer::Prop, LayerMask::NONE),
                Transform::from_translation(world_of([0.0, z]) + Vec3::Y * CENTER_Y)
                    .with_rotation(turned(0.0)),
                Visibility::default(),
            ))
            .with_children(|figure| {
                for (friend, mesh) in looks.iter().enumerate() {
                    figure.spawn((
                        Side(friend == 1),
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(steel.clone()),
                        Visibility::Hidden,
                    ));
                }
            });
    }
}

/// Le dessin d'une silhouette : adversaire (`false`) ou passant (`true`).
#[derive(Component)]
struct Side(bool);

/// De profil (0) ou de face (1).
fn turned(shown: f32) -> Quat {
    Quat::from_rotation_y((1.0 - shown) * std::f32::consts::FRAC_PI_2)
}

/// Une plaque peinte, face vers +Z : noire avec tête et cœur marqués, ou claire, les mains levées.
fn figure_mesh(friend: bool) -> Mesh {
    let (skin, mark) = if friend {
        (Color::srgb(0.16, 0.50, 0.78), Color::srgb(0.95, 0.95, 0.92))
    } else {
        (Color::srgb(0.10, 0.10, 0.11), Color::srgb(0.90, 0.20, 0.12))
    };
    let mut shape = Shape::default();
    let mut plate = |x: f32, y: f32, z: f32, half: [f32; 2], color: Color| {
        shape.blob(
            Vec3::new(x, y, z),
            Vec3::new(half[0], half[1], 0.012),
            0.0,
            |_| color,
        );
    };
    // Un liseré clair derrière : la silhouette se détache du piège à balles.
    let edge = Color::srgb(0.93, 0.90, 0.80);
    for (y, half) in [
        (TRUNK.0, TRUNK.1),
        (SHOULDERS.0, SHOULDERS.1),
        (HEAD_AT.0, HEAD_AT.1),
    ] {
        plate(0.0, y, -0.010, half.map(|r| r + 0.035), edge);
        plate(0.0, y, 0.004, half, skin);
    }
    // La tige, jusqu'au rail du plafond.
    plate(
        0.0,
        1.22,
        -0.012,
        [0.012, 0.62],
        Color::srgb(0.4, 0.4, 0.42),
    );
    if friend {
        for side in [-1.0_f32, 1.0] {
            plate(side * 0.31, 0.36, -0.010, [0.085, 0.27], edge);
            plate(side * 0.31, 0.36, 0.004, [0.055, 0.24], skin);
            plate(side * 0.31, 0.62, 0.010, [0.06, 0.075], mark);
        }
        plate(0.0, HEAD_AT.0, 0.012, [0.08, 0.10], mark);
    } else {
        plate(0.0, HEART_AT.0, 0.012, [HEART_AT.1; 2], mark);
        plate(0.0, HEART_AT.0, 0.018, [0.045; 2], Color::WHITE);
        plate(0.0, HEAD_AT.0, 0.012, [0.07, 0.09], mark);
    }
    shape.mesh()
}

/// L'arme qu'il prend au pas de tir : la sienne si elle tire des balles, sinon la première.
fn gun_for(gear: &Gear, held: Option<usize>) -> Option<usize> {
    let fits = |i: &usize| {
        let w = &WEAPONS[*i];
        w.mode == WeaponMode::Hitscan && gear.carries(*i) && gear.ammo[*i] > 0
    };
    held.filter(fits).or_else(|| (0..WEAPONS.len()).find(fits))
}

/// E au pas de tir : paie une série.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn at_the_line(
    mut keys: ResMut<ButtonInput<Action>>,
    (inside, unrest): (Res<Inside>, Res<super::panic::Unrest>),
    hands: Occupied,
    player: Single<&Transform, With<Player>>,
    (gear, mut equipped, mut money): (Res<Gear>, ResMut<Equipped>, ResMut<Money>),
    mut range: ResMut<Range>,
    (mut offers, mut prompt): (ResMut<Offers>, ResMut<Prompt>),
    mut notices: MessageWriter<Notice>,
) {
    let line = world_of([0.0, FIRING[1]]).z;
    let near = (player.translation.z - line).abs() < LINE_REACH;
    if !inside.range() || unrest.closed() || range.run.is_some() || !near || hands.busy() {
        return;
    }
    offers.offer(Action::Interact, PRIORITY_PLACE, "Tirer une série");
    prompt.invite(&format!("E : série de {SERIES:.0} s ({FEE} €)"));
    if !keys.just_pressed(Action::Interact) {
        return;
    }
    keys.clear_just_pressed(Action::Interact);
    let refusal = match (gun_for(&gear, equipped.0), money.0.checked_sub(FEE)) {
        (None, _) => "IL TE FAUT UNE ARME À BALLES, CHARGÉE",
        (_, None) => "PAS ASSEZ D'ARGENT",
        (Some(gun), Some(rest)) => {
            equipped.0 = Some(gun);
            money.0 = rest;
            *range = Range {
                run: Some(Run::new()),
                score: None,
            };
            info!("STAND : série payée, {}", WEAPONS[gun].name);
            return;
        }
    };
    notices.write(Notice(refusal.into()));
}

/// Fait avancer la série : impacts, silhouettes, résultat.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn play(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    mut range: ResMut<Range>,
    mut rng: ResMut<GameRng>,
    (mut impacts, mut fired): (MessageReader<BulletImpact>, MessageReader<GunShot>),
    mut rails: Query<(&Rail, &mut Transform, &Children)>,
    mut sides: Query<(&Side, &mut Visibility)>,
    (mut money, mut gear): (ResMut<Money>, ResMut<Gear>),
    (mut records, file): (ResMut<Records>, Res<RecordsFile>),
    mut notices: MessageWriter<Notice>,
) {
    let dt = time.delta_secs();
    range.score = range
        .score
        .map(|(s, left)| (s, left - dt))
        .filter(|s| s.1 > 0.0);
    // La meilleure balle de chaque salve compte.
    let mut struck: [Option<i32>; SLOTS] = [None; SLOTS];
    for hit in impacts.read() {
        let Ok((rail, tf, _)) = rails.get(hit.entity) else {
            continue;
        };
        let at = tf.rotation.inverse() * (hit.pos - tf.translation);
        let points = zone(at.x, at.y);
        struck[rail.0] = struck[rail.0].max(Some(points));
    }
    let shots = fired.read().count() as u32;
    let mut over = None;
    if let Some(run) = &mut range.run {
        run.shots += if run.ready > 0.0 { 0 } else { shots };
        for (i, best) in struck.iter().enumerate() {
            let Some(gain) = best.and_then(|b| run.strike(i, b)) else {
                continue;
            };
            info!("STAND : rail {i}, {gain:+} points");
            commands.spawn((
                AudioPlayer::new(assets.load("sounds/ding.ogg")),
                PlaybackSettings::DESPAWN
                    .with_volume(Volume::Linear(DING_VOLUME))
                    .with_speed(if gain < 0 {
                        0.6
                    } else {
                        0.9 + 0.02 * gain as f32
                    }),
            ));
        }
        if run.step(dt, || rng.0.next_f32()) {
            over = Some(*run);
        }
    }
    if let Some(run) = over {
        let prize = prize(run.points, gear.range);
        money.0 = money.0.saturating_add(prize);
        gear.range = gear.range.max(run.points.max(0) as u32);
        let record = records.shoot(run.points);
        let score = Score {
            points: run.points,
            accuracy: 100 * run.hits.min(run.shots) / run.shots.max(1),
            best: records.range_best,
            record,
        };
        file.save(&records);
        if prize > 0 {
            let name = medal(run.points).unwrap_or("");
            notices.write(Notice(format!("MÉDAILLE {name} : +{prize} €")));
        }
        info!(
            "STAND : {score:?}, {} touches sur {} tirs",
            run.hits, run.shots
        );
        *range = Range {
            run: None,
            score: Some((score, SHOW_SECS)),
        };
    }
    for (rail, mut tf, children) in &mut rails {
        let figure = range.run.and_then(|r| r.rails[rail.0]);
        let (x, shown) = figure.map_or((tf.translation.x, 0.0), |f| {
            (world_of([f.x(), 0.0]).x, f.shown())
        });
        tf.set_if_neq(Transform {
            translation: tf.translation.with_x(x),
            rotation: turned(shown),
            ..*tf
        });
        for child in children.iter() {
            if let Ok((side, mut seen)) = sides.get_mut(child) {
                seen.set_if_neq(match figure {
                    Some(f) if f.friend == side.0 => Visibility::Inherited,
                    _ => Visibility::Hidden,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::rng::XorShift64 as Rng;

    /// Joue une série ; `aim` rend les points visés sur chaque silhouette, ou rien.
    fn series(seed: u64, mut aim: impl FnMut(&Figure) -> Option<i32>) -> Run {
        let mut rng = Rng::new(seed);
        let mut run = Run::new();
        for _ in 0..10_000 {
            for i in 0..SLOTS {
                let wants = run.rails[i].filter(|f| !f.hit && f.age > 0.8);
                if let Some(best) = wants.and_then(|f| aim(&f)) {
                    run.shots += 1;
                    run.strike(i, best);
                }
            }
            if run.step(1.0 / 60.0, || rng.next_f32()) {
                return run;
            }
        }
        panic!("la série ne finit pas");
    }

    #[test]
    fn a_perfect_run_gets_gold_and_a_wild_one_nothing() {
        for seed in 0..40 {
            let best = series(seed, |f| (!f.friend).then_some(HEAD));
            assert_eq!(medal(best.points), Some("OR"), "{} points", best.points);
            let fair = series(seed, |f| (!f.friend).then_some(BODY));
            assert!(medal(fair.points).is_some(), "{} points", fair.points);
            assert!(fair.points < best.points);
            let idle = series(seed, |_| None);
            assert_eq!((idle.points, idle.hits), (0, 0));
        }
    }

    /// Tirer sur tout ce qui bouge rapporte moins que d'épargner les passants.
    #[test]
    fn sparing_the_bystanders_pays() {
        let sum = |spare: bool| -> i32 {
            (0..40)
                .map(|s| series(s, |f| (!spare || !f.friend).then_some(HEART)).points)
                .sum()
        };
        assert!(sum(true) > sum(false) + 40 * 20);
    }

    #[test]
    fn figures_stay_between_the_walls_and_count_once() {
        let mut rng = Rng::new(3);
        for k in 0..400 {
            let t = SERIES * k as f32 / 400.0;
            let mut f = Figure::draw(t, [(); 4].map(|()| rng.next_f32()));
            assert_eq!(f.shown(), 0.0);
            while f.age < f.stay {
                assert!(f.x().abs() <= HALF_WIDE + 1e-3);
                f.age += 0.05;
            }
        }
        let mut run = Run::new();
        run.rails[2] = Some(Figure::draw(0.0, [0.5; 4]));
        assert_eq!(run.strike(2, HEAD), Some(HEAD));
        assert_eq!(run.strike(2, HEAD), None, "déjà touchée");
        assert_eq!(run.strike(1, HEAD), None, "rail vide");
        assert_eq!(run.points, HEAD);
    }

    #[test]
    fn the_head_and_the_heart_are_worth_more() {
        assert_eq!(zone(0.0, HEAD_AT.0), HEAD);
        assert_eq!(zone(0.02, HEART_AT.0), HEART);
        assert_eq!(zone(0.2, -0.3), BODY);
    }

    #[test]
    fn a_medal_pays_once() {
        assert_eq!(prize(10, 0), 0);
        assert_eq!(prize(MEDALS[0].0, 0), MEDALS[0].1);
        let all = MEDALS.iter().map(|m| m.1).sum::<u32>();
        assert_eq!(prize(500, 0), all);
        assert_eq!(prize(500, MEDALS[1].0 as u32), MEDALS[2].1);
        assert_eq!(prize(500, 500), 0);
        assert_eq!(next_medal(0), Some((MEDALS[0].0, "BRONZE")));
        assert_eq!(next_medal(500), None);
    }

    #[test]
    fn he_takes_a_gun_that_fires_bullets() {
        let mut gear = Gear::default();
        assert_eq!(gun_for(&gear, None), None);
        for (i, w) in WEAPONS.iter().enumerate() {
            gear.arms |= 1 << i;
            gear.ammo[i] = if w.uses_ammo { 10 } else { 0 };
        }
        let gun = gun_for(&gear, None).expect("une arme");
        assert_eq!(WEAPONS[gun].mode, WeaponMode::Hitscan);
        assert_eq!(gun_for(&gear, Some(gun)), Some(gun));
        let launcher = WEAPONS
            .iter()
            .position(|w| w.mode == WeaponMode::Rocket)
            .expect("lance-roquettes");
        assert_eq!(gun_for(&gear, Some(launcher)), Some(gun));
    }
}
