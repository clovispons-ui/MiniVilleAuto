//! Pêcher depuis un quai (P95) : E au bord de la rivière. Le bouchon part au loin, on attend qu'il
//! plonge, on ferre avec E, puis on mouline : maintenir E ramène le poisson mais tend la ligne,
//! relâcher la détend mais lui rend du fil. La prise est vendue aussitôt ; le plus gros poisson
//! reste dans les records.
//!
//! Tout le jeu (`Session::step`, `Fight`, `draw`) est sans ECS, testé en bas. Le reste dessine la
//! canne, la ligne, le bouchon et la prise.

use std::f32::consts::FRAC_PI_2;

use super::swim::{Shore, WaterNoise};
use super::*;
use crate::boat::River;
use crate::core::{GameRng, Money, WantedLevel};
use crate::input::feedback::Notice;
use crate::interior::InteractSet;
use crate::mission::{Records, RecordsFile};
use crate::npc::pigeons::Shape;

// --- Réglages -------------------------------------------------------------------------------

/// Longueur du lancer (m) : la plus grande possible entre ces bornes. De plus près, le quai cache
/// le bouchon.
const CAST: (f32, f32) = (24.0, 10.0);
/// Le geste : canne en arrière, puis vol du bouchon (s).
const WIND_UP: f32 = 0.55;
const FLIGHT: f32 = 0.95;
/// Attente d'une touche (s), et temps pour ferrer (s).
const WAIT: (f32, f32) = (5.0, 15.0);
const STRIKE_SECS: f32 = 1.25;
/// Petites secousses du bouchon avant la vraie : temps entre deux (s), durée (s).
const NIBBLE_EVERY: (f32, f32) = (1.6, 4.0);
const NIBBLE_SECS: f32 = 0.35;
/// Combat : fil ramené par seconde (m/s), fil repris par le poisson (m/s) ; tension gagnée en
/// moulinant (à vide, puis avec la force du poisson) et perdue en relâchant (1/s).
const REEL: f32 = 4.2;
const RUN_OUT: f32 = 3.4;
const TENSE: (f32, f32) = (0.05, 0.62);
const EASE: f32 = 0.75;
/// Le poisson change d'humeur toutes les tant de secondes.
const MOOD: (f32, f32) = (0.7, 2.0);
/// Fil mou plus longtemps que ça (s) : il se décroche. Il part aussi s'il prend tant de mètres.
const SLACK_SECS: f32 = 3.0;
const SPOOL: f32 = 18.0;
/// Prise en main : il est au pied du quai (m de fil), puis on la montre (s).
const LANDED: f32 = 1.0;
const SHOW_SECS: f32 = 3.4;
/// Pousser le stick à ce point, plus longtemps que ça (s), range la canne ; être déplacé de tant de
/// mètres aussi.
const LEAVE_STICK: f32 = 0.5;
const LEAVE_SECS: f32 = 0.3;
const LEAVE_DIST: f32 = 1.0;
/// Remous d'un poisson ferré, par seconde.
const SPLASHES: f32 = 0.8;
/// Canne : longueur des deux brins (m) et courbure sous pleine tension (rad).
const BUTT: f32 = 1.25;
const TIP: f32 = 1.45;
const BEND: f32 = 1.1;
/// Bouchon : rayon (m).
const BOBBER: f32 = 0.11;

/// Ce qui mord : nom, poids (kg), prix (€/kg, ou prix fixe pour une trouvaille), chances sur cent.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Kind {
    pub name: &'static str,
    kg: (f32, f32),
    price: Price,
    share: u32,
    /// Dos et ventre, et demi-hauteur du corps pour une longueur de 1.
    back: [f32; 3],
    belly: [f32; 3],
    height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Price {
    PerKilo(f32),
    Flat(u32),
}

const fn fish(
    name: &'static str,
    kg: (f32, f32),
    per_kilo: f32,
    share: u32,
    back: [f32; 3],
    belly: [f32; 3],
    height: f32,
) -> Kind {
    Kind {
        name,
        kg,
        price: Price::PerKilo(per_kilo),
        share,
        back,
        belly,
        height,
    }
}

const SILVER: [f32; 3] = [0.74, 0.76, 0.74];

pub(crate) const KINDS: [Kind; 8] = [
    fish(
        "GARDON",
        (0.15, 0.9),
        14.0,
        27,
        [0.30, 0.36, 0.38],
        SILVER,
        0.16,
    ),
    fish(
        "PERCHE",
        (0.2, 1.6),
        20.0,
        20,
        [0.25, 0.33, 0.16],
        [0.80, 0.74, 0.52],
        0.17,
    ),
    fish(
        "BRÈME",
        (0.6, 3.4),
        9.0,
        16,
        [0.40, 0.34, 0.22],
        [0.76, 0.70, 0.52],
        0.24,
    ),
    fish(
        "SANDRE",
        (1.0, 7.5),
        13.0,
        12,
        [0.33, 0.36, 0.24],
        SILVER,
        0.12,
    ),
    fish(
        "BROCHET",
        (1.5, 12.0),
        10.0,
        9,
        [0.24, 0.33, 0.14],
        [0.78, 0.76, 0.56],
        0.10,
    ),
    fish(
        "SILURE",
        (8.0, 62.0),
        3.0,
        5,
        [0.14, 0.15, 0.13],
        [0.58, 0.56, 0.48],
        0.11,
    ),
    Kind {
        name: "VIEILLE BOTTE",
        kg: (1.1, 1.1),
        price: Price::Flat(0),
        share: 8,
        back: [0.13, 0.10, 0.07],
        belly: [0.13, 0.10, 0.07],
        height: 0.0,
    },
    Kind {
        name: "SAC ÉTANCHE",
        kg: (2.4, 2.4),
        price: Price::Flat(280),
        share: 3,
        back: [0.85, 0.36, 0.05],
        belly: [0.85, 0.36, 0.05],
        height: 0.0,
    },
];

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Une prise : l'espèce (indice dans `KINDS`) et son poids (kg).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Catch {
    pub kind: usize,
    pub kg: f32,
}

impl Catch {
    pub fn name(self) -> &'static str {
        KINDS[self.kind].name
    }

    /// Une trouvaille ne compte pas parmi les poissons.
    pub fn is_fish(self) -> bool {
        matches!(KINDS[self.kind].price, Price::PerKilo(_))
    }

    /// Prix de vente (€).
    pub fn euros(self) -> u32 {
        match KINDS[self.kind].price {
            Price::PerKilo(p) => (self.kg * p).round().max(1.0) as u32,
            Price::Flat(p) => p,
        }
    }

    /// Longueur (m) : le poids suit le cube de la longueur.
    fn length(self) -> f32 {
        if self.is_fish() {
            (self.kg / 9.0).cbrt()
        } else {
            0.42
        }
    }

    /// Force, de 0 à 1. Une botte ne se débat pas.
    fn strength(self) -> f32 {
        if self.is_fish() {
            (self.kg / 45.0).sqrt().clamp(0.1, 1.0)
        } else {
            0.12
        }
    }
}

/// Tire une prise : `which` et `size` entre 0 et 1. Les gros sont rares.
pub(crate) fn draw(which: f32, size: f32) -> Catch {
    let total: u32 = KINDS.iter().map(|k| k.share).sum();
    let mut left = which.clamp(0.0, 0.9999) * total as f32;
    let kind = KINDS
        .iter()
        .position(|k| {
            left -= k.share as f32;
            left < 0.0
        })
        .unwrap_or(0);
    let (lo, hi) = KINDS[kind].kg;
    Catch {
        kind,
        kg: lo + (hi - lo) * size.clamp(0.0, 1.0).powf(2.2),
    }
}

/// Le poisson au bout de la ligne.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fight {
    pub catch: Catch,
    /// Fil dehors (m), et au moment de ferrer.
    pub line: f32,
    start: f32,
    /// De 0 (mou) à 1 (il casse).
    pub tension: f32,
    /// Combien il tire en ce moment, de 0 à 1, et jusqu'à quand (s).
    pull: f32,
    mood: f32,
    slack: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum End {
    Landed(Catch),
    Snapped,
    Escaped,
}

impl Fight {
    pub(crate) fn new(catch: Catch, line: f32) -> Self {
        Self {
            catch,
            line,
            start: line,
            tension: 0.25,
            pull: 0.5,
            mood: MOOD.0,
            slack: 0.0,
        }
    }

    /// Avance d'un pas ; `rolls` : hasard de son humeur, entre 0 et 1.
    pub(crate) fn step(&mut self, reeling: bool, rolls: [f32; 2], dt: f32) -> Option<End> {
        self.mood -= dt;
        if self.mood <= 0.0 {
            self.pull = if rolls[0] < 0.4 {
                0.15
            } else {
                0.3 + 0.7 * rolls[0]
            };
            self.mood = MOOD.0 + (MOOD.1 - MOOD.0) * rolls[1];
        }
        let force = self.catch.strength() * self.pull;
        if reeling {
            self.line -= REEL * (1.0 - 0.7 * force) * dt;
            self.tension += (TENSE.0 + TENSE.1 * force) * dt;
        } else {
            self.line += RUN_OUT * force * dt;
            self.tension = (self.tension - EASE * dt).max(0.0);
        }
        self.slack = if self.tension <= 0.0 {
            self.slack + dt
        } else {
            0.0
        };
        if self.tension >= 1.0 {
            Some(End::Snapped)
        } else if self.line <= LANDED {
            Some(End::Landed(self.catch))
        } else if self.slack > SLACK_SECS || self.line > self.start + SPOOL {
            Some(End::Escaped)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Stage {
    Cast,
    /// Attend une touche ; `nibble` : la prochaine petite secousse (négatif : en cours).
    Wait {
        left: f32,
        nibble: f32,
    },
    Bite {
        left: f32,
    },
    Fight(Fight),
    Show(Catch),
}

/// Ce que l'étape vient de produire.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Event {
    /// Le bouchon touche l'eau, ou plonge.
    Plop,
    Hooked,
    /// Ferré trop tôt : la ligne est remontée à vide.
    TooSoon,
    TooLate,
    Over(End),
    /// La prise est rangée.
    Done,
}

/// Une partie de pêche.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Session {
    pub stage: Stage,
    /// Temps dans l'étape (s).
    t: f32,
    /// Sa place, la direction du lancer et là où flotte le bouchon.
    stand: Vec2,
    dir: Vec2,
    spot: Vec2,
    leaving: f32,
}

impl Session {
    fn new(stand: Vec2, dir: Vec2, reach: f32) -> Self {
        Self {
            stage: Stage::Cast,
            t: 0.0,
            stand,
            dir,
            spot: stand + dir * reach,
            leaving: 0.0,
        }
    }

    fn go(&mut self, stage: Stage) {
        (self.stage, self.t) = (stage, 0.0);
    }

    fn wait(rolls: [f32; 4]) -> Stage {
        let span = |(lo, hi): (f32, f32), r: f32| lo + (hi - lo) * r;
        Stage::Wait {
            left: span(WAIT, rolls[0]),
            nibble: span(NIBBLE_EVERY, rolls[1]),
        }
    }

    /// Avance d'un pas. `press` : E vient d'être pressé ; `hold` : E est maintenu.
    fn step(&mut self, press: bool, hold: bool, rolls: [f32; 4], dt: f32) -> Option<Event> {
        self.t += dt;
        match self.stage {
            Stage::Cast => {
                if self.t < WIND_UP + FLIGHT {
                    return None;
                }
                self.go(Self::wait(rolls));
                Some(Event::Plop)
            }
            Stage::Wait { left, nibble } => {
                if press {
                    return Some(Event::TooSoon);
                }
                let left = left - dt;
                if left <= 0.0 {
                    self.go(Stage::Bite { left: STRIKE_SECS });
                    return Some(Event::Plop);
                }
                let mut nibble = nibble - dt;
                if nibble < -NIBBLE_SECS {
                    nibble = NIBBLE_EVERY.0 + (NIBBLE_EVERY.1 - NIBBLE_EVERY.0) * rolls[1];
                }
                self.stage = Stage::Wait { left, nibble };
                None
            }
            Stage::Bite { left } => {
                if press {
                    let line = self.spot.distance(self.stand);
                    self.go(Stage::Fight(Fight::new(draw(rolls[2], rolls[3]), line)));
                    return Some(Event::Hooked);
                }
                if left - dt <= 0.0 {
                    self.go(Self::wait(rolls));
                    return Some(Event::TooLate);
                }
                self.stage = Stage::Bite { left: left - dt };
                None
            }
            Stage::Fight(mut fight) => {
                let end = fight.step(hold, [rolls[0], rolls[1]], dt);
                self.stage = Stage::Fight(fight);
                if let Some(End::Landed(catch)) = end {
                    self.go(Stage::Show(catch));
                }
                end.map(Event::Over)
            }
            Stage::Show(_) => (self.t > SHOW_SECS).then_some(Event::Done),
        }
    }

    /// Angle de la canne (rad, au-dessus de l'horizon) et sa courbure.
    fn rod(&self) -> (f32, f32) {
        let mix = |a: f32, b: f32, k: f32| a + (b - a) * k.clamp(0.0, 1.0);
        match self.stage {
            Stage::Cast if self.t < WIND_UP => (mix(0.7, 2.2, self.t / WIND_UP), 0.0),
            Stage::Cast => (mix(2.2, 0.55, (self.t - WIND_UP) / 0.18), 0.12),
            Stage::Wait { .. } => (0.6, 0.06),
            Stage::Bite { .. } => (0.55, 0.35),
            Stage::Fight(f) => (0.95, 0.15 + (BEND - 0.15) * f.tension),
            Stage::Show(c) => (1.05, 0.25 + 0.5 * c.strength()),
        }
    }
}

/// Le lancer le plus long possible depuis `from` : là où le bouchon tombe dans l'eau.
pub(super) fn reach(from: Vec2, dir: Vec2, wet: impl Fn(Vec2) -> bool) -> Option<f32> {
    let steps = (CAST.0 - CAST.1) as usize;
    (0..=steps)
        .map(|i| CAST.0 - i as f32)
        .find(|d| wet(from + dir * *d))
}

/// Un poids à la française : « 4,2 KG ».
fn weight(kg: f32) -> String {
    format!("{kg:.1} KG").replace('.', ",")
}

// --- Dans le jeu ----------------------------------------------------------------------------

/// On ne sort pas une canne en visant, tenu par un agent, à terre ou recherché.
pub(super) fn allowed(action: &PlayerAction, wanted: &WantedLevel) -> bool {
    !action.pose.incapacitated() && !action.aiming && action.held <= 0.0 && wanted.stars == 0
}

/// La partie en cours. `force` et `hurry` : prise imposée et attente courte, pour les scénarios.
#[derive(Resource, Default)]
pub(crate) struct Fishing {
    pub(crate) session: Option<Session>,
    pub(crate) force: Option<usize>,
    pub(crate) hurry: bool,
}

impl Fishing {
    pub(crate) fn active(&self) -> bool {
        self.session.is_some()
    }
}

#[derive(Component, Clone, Copy, PartialEq)]
enum Tackle {
    Butt,
    Tip,
    Line,
    Bobber,
    Prey(usize),
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Fishing>()
        .add_systems(OnEnter(AppState::MainMenu), |mut f: ResMut<Fishing>| {
            f.session = None;
        })
        .add_systems(OnEnter(AppState::Playing), build)
        .add_systems(
            Update,
            angle
                .in_set(GameSet::Input)
                .after(InteractSet)
                .after(super::swim::look_ashore)
                // Un vélo, une portière ou un chien à portée prennent la touche E d'abord.
                .after(BoardSet)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            show.after(animate_player)
                .run_if(in_state(AppState::Playing)),
        );
}

/// E au bord de l'eau, puis toute la partie.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn angle(
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<Action>>,
    axes: Res<Axes>,
    (mode, action, transition, scene, wanted): (
        Res<State<PlayerMode>>,
        Res<PlayerAction>,
        Res<VehicleTransition>,
        Res<Cutscene>,
        Res<WantedLevel>,
    ),
    (cam, shore, river): (Res<OrbitCamera>, Res<Shore>, Option<Res<River>>),
    player: Single<&Transform, With<Player>>,
    mut fishing: ResMut<Fishing>,
    mut gesture: ResMut<Gesture>,
    mut rng: ResMut<GameRng>,
    (mut money, mut records, file): (ResMut<Money>, ResMut<Records>, Res<RecordsFile>),
    mut notices: MessageWriter<Notice>,
    mut noises: MessageWriter<WaterNoise>,
) {
    let dt = time.delta_secs();
    let me = player.translation.xz();
    let idle = *mode.get() == PlayerMode::OnFoot
        && allowed(&action, &wanted)
        && !transition.running()
        && !scene.freezes();
    let press = keys.just_pressed(Action::Interact);
    let Some(mut run) = fishing.session else {
        if !(press && idle && shore.fish) {
            return;
        }
        let dir = Vec2::new(-cam.yaw.sin(), -cam.yaw.cos());
        let Some(far) = river.as_ref().and_then(|r| reach(me, dir, |p| r.0.wet(p))) else {
            return;
        };
        keys.clear_just_pressed(Action::Interact);
        fishing.session = Some(Session::new(me, dir, far));
        info!("PÊCHE : lancer à {far:.0} m");
        return;
    };
    run.leaving = if axes.movement.length() > LEAVE_STICK {
        run.leaving + dt
    } else {
        0.0
    };
    if !idle || run.leaving > LEAVE_SECS || me.distance(run.stand) > LEAVE_DIST {
        fishing.session = None;
        info!("PÊCHE : canne rangée");
        return;
    }
    gesture.wave(Act::Grab, 0.3, run.dir);
    let hold = keys.pressed(Action::Interact);
    keys.clear_just_pressed(Action::Interact);
    let rolls = [(); 4].map(|()| rng.0.next_f32());
    let event = run.step(press, hold, rolls, dt);
    if fishing.hurry
        && let Stage::Wait { left, .. } = &mut run.stage
    {
        *left = left.min(3.0);
    }
    if let (Some(kind), Some(Event::Hooked), Stage::Fight(f)) =
        (fishing.force, event, &mut run.stage)
    {
        let (lo, hi) = KINDS[kind].kg;
        f.catch = Catch {
            kind,
            kg: lo + (hi - lo) * 0.6,
        };
    }
    fishing.session = Some(run);
    // Un poisson ferré remue l'eau de temps en temps.
    let splashes = matches!(run.stage, Stage::Fight(_)) && rng.0.chance(SPLASHES * dt);
    if splashes {
        noises.write(WaterNoise::Plop(prey_at(&run)));
    }
    let Some(event) = event else { return };
    let mut say = |text: String| {
        notices.write(Notice(text));
    };
    match event {
        Event::Plop => {
            noises.write(WaterNoise::Plop(run.spot));
        }
        Event::Hooked => {}
        Event::TooSoon => {
            say("LIGNE REMONTÉE".into());
            fishing.session = None;
        }
        Event::TooLate => say("TROP TARD, IL A MANGÉ L'APPÂT".into()),
        Event::Over(End::Snapped) => {
            say("LA LIGNE A CASSÉ".into());
            fishing.session = None;
        }
        Event::Over(End::Escaped) => {
            say("IL S'EST DÉCROCHÉ".into());
            fishing.session = None;
        }
        Event::Over(End::Landed(catch)) => {
            let euros = catch.euros();
            money.0 = money.0.saturating_add(euros);
            let mut text = if catch.is_fish() {
                format!("{} DE {} : +{euros} €", catch.name(), weight(catch.kg))
            } else {
                format!("{} : +{euros} €", catch.name())
            };
            if catch.is_fish() && records.land(catch.kg) {
                text.push_str(" · RECORD");
            }
            file.save(&records);
            noises.write(WaterNoise::Plop(run.stand + run.dir * 2.5));
            say(text);
        }
        Event::Done => fishing.session = None,
    }
    info!("PÊCHE : {event:?}");
}

/// Où est le poisson ferré : il file à droite et à gauche.
fn prey_at(run: &Session) -> Vec2 {
    let Stage::Fight(fight) = run.stage else {
        return run.spot;
    };
    let line = fight.line.max(3.0);
    let sway = (run.t * 1.3).sin() * 0.16 + (run.t * 0.47).sin() * 0.12;
    run.stand + Vec2::from_angle(sway).rotate(run.dir) * line
}

/// Un petit maillage par prise : un poisson de longueur 1 (nez vers +Z), une botte, un sac.
fn prey_mesh(kind: usize) -> Mesh {
    let k = &KINDS[kind];
    let rgb = |c: [f32; 3]| Color::srgb(c[0], c[1], c[2]);
    let (back, belly) = (rgb(k.back), rgb(k.belly));
    let mut s = Shape::default();
    let mut add = |c: [f32; 3], half: [f32; 3], pitch: f32, up: Color, low: Color| {
        s.blob(Vec3::from(c), Vec3::from(half), pitch, |d| {
            if d.y > -0.15 { up } else { low }
        });
    };
    if matches!(k.price, Price::PerKilo(_)) {
        let h = k.height;
        add([0.0; 3], [h * 0.45, h, 0.44], 0.0, back, belly);
        add([0.0, 0.0, -0.45], [0.012, h * 0.9, 0.07], 0.0, back, back);
        add(
            [0.0, h * 0.9, -0.05],
            [0.010, h * 0.4, 0.13],
            0.0,
            back,
            back,
        );
        add(
            [0.0, -h * 0.85, -0.14],
            [0.010, h * 0.35, 0.07],
            0.0,
            back,
            back,
        );
        let eye = Color::srgb(0.03, 0.03, 0.03);
        for side in [-1.0, 1.0] {
            let at = [side * h * 0.24, h * 0.22, 0.33];
            add(at, [0.014, 0.018, 0.018], 0.0, eye, eye);
        }
    } else if matches!(k.price, Price::Flat(0)) {
        let sole = Color::srgb(0.05, 0.05, 0.05);
        add([0.0, 0.15, -0.12], [0.15, 0.42, 0.17], 0.0, back, back);
        add([0.0, -0.22, 0.10], [0.15, 0.14, 0.34], 0.0, back, sole);
    } else {
        let strap = Color::srgb(0.06, 0.06, 0.07);
        add([0.0; 3], [0.24, 0.42, 0.24], 0.0, back, back);
        add([0.0, 0.42, 0.0], [0.10, 0.10, 0.10], 0.0, strap, strap);
        add([0.0, 0.05, 0.0], [0.25, 0.03, 0.25], 0.0, strap, strap);
    }
    s.mesh()
}

fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut matte = |color: Color, rough: f32| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: rough,
            ..default()
        })
    };
    let carbon = matte(Color::srgb(0.06, 0.07, 0.09), 0.35);
    let nylon = matte(Color::srgb(0.86, 0.90, 0.92), 0.4);
    let red = matte(Color::srgb(0.90, 0.10, 0.06), 0.45);
    let skin = matte(Color::WHITE, 0.32);
    // Un cylindre de hauteur 1, étiré entre deux points (`span`).
    let stick = |r: f32| Cylinder::new(r, 1.0);
    let mut parts = vec![
        (Tackle::Butt, meshes.add(stick(0.013)), carbon.clone()),
        (Tackle::Tip, meshes.add(stick(0.007)), carbon),
        (Tackle::Line, meshes.add(stick(0.004)), nylon),
        (Tackle::Bobber, meshes.add(Sphere::new(BOBBER)), red),
    ];
    for kind in 0..KINDS.len() {
        parts.push((
            Tackle::Prey(kind),
            meshes.add(prey_mesh(kind)),
            skin.clone(),
        ));
    }
    for (part, mesh, material) in parts {
        commands.spawn((
            Name::new("Pêche"),
            part,
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::default(),
            Visibility::Hidden,
            DespawnOnExit(AppState::Playing),
        ));
    }
}

/// Étire un cylindre de hauteur 1 de `a` à `b`.
fn span(a: Vec3, b: Vec3) -> Transform {
    let d = b - a;
    let len = d.length().max(1e-3);
    Transform::from_translation((a + b) / 2.0)
        .with_rotation(Quat::from_rotation_arc(Vec3::Y, d / len))
        .with_scale(Vec3::new(1.0, len, 1.0))
}

/// Place la canne dans ses mains, la ligne, le bouchon et la prise.
fn show(
    time: Res<Time>,
    fishing: Res<Fishing>,
    river: Option<Res<River>>,
    player: Single<&Transform, (With<Player>, Without<Tackle>)>,
    mut parts: Query<(&Tackle, &mut Transform, &mut Visibility)>,
) {
    let (Some(run), Some(river)) = (fishing.session, river) else {
        for (.., mut seen) in &mut parts {
            seen.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    let water = river.0.water_y();
    let clock = time.elapsed_secs();
    let flat = Vec3::new(run.dir.x, 0.0, run.dir.y);
    let (pitch, bend) = run.rod();
    let along = |p: f32| flat * p.cos() + Vec3::Y * p.sin();
    let hand = player.translation + Vec3::Y * 0.26 + flat * 0.36;
    let mid = hand + along(pitch) * BUTT;
    let tip = mid + along(pitch - bend) * TIP;
    let on_water = |p: Vec2, y: f32| Vec3::new(p.x, water + y, p.y);
    let mut prey = None;
    let hook = match run.stage {
        Stage::Cast => {
            let k = ((run.t - WIND_UP) / FLIGHT).clamp(0.0, 1.0);
            if k > 0.0 {
                let up = Vec3::Y * 4.0 * k * (1.0 - k) * 2.6;
                tip.lerp(on_water(run.spot, 0.0), k) + up
            } else {
                tip - Vec3::Y * 0.5
            }
        }
        Stage::Wait { nibble, .. } => {
            let dip = if nibble < 0.0 { 0.10 } else { 0.0 };
            on_water(run.spot, 0.05 + 0.025 * (clock * 1.9).sin() - dip)
        }
        Stage::Bite { .. } => on_water(run.spot, -0.16 + 0.09 * (clock * 13.0).sin()),
        Stage::Fight(_) => on_water(prey_at(&run), 0.0),
        Stage::Show(catch) => {
            let size = catch.length();
            let swing = 0.10 * (run.t * 4.0).sin() * (-run.t * 0.8).exp();
            let mouth = tip - Vec3::Y * 0.45 + flat * swing;
            // Pendu par la bouche, le flanc tourné vers le joueur.
            let hang = Quat::from_rotation_arc(Vec3::Z, Vec3::Y);
            let turn = Quat::from_rotation_y((-run.dir.x).atan2(-run.dir.y) + FRAC_PI_2);
            prey = Some((
                catch.kind,
                Transform::from_translation(mouth - Vec3::Y * size * 0.45)
                    .with_rotation(turn * hang)
                    .with_scale(Vec3::splat(size)),
            ));
            mouth
        }
    };
    for (part, mut tf, mut seen) in &mut parts {
        let place = match *part {
            Tackle::Butt => Some(span(hand - along(pitch) * 0.35, mid)),
            Tackle::Tip => Some(span(mid, tip)),
            Tackle::Line => Some(span(tip, hook)),
            Tackle::Bobber => (!matches!(run.stage, Stage::Fight(_) | Stage::Show(_)))
                .then(|| Transform::from_translation(hook)),
            Tackle::Prey(kind) => prey.filter(|p| p.0 == kind).map(|p| p.1),
        };
        seen.set_if_neq(if place.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if let Some(place) = place {
            *tf = place;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::XorShift64;

    const DT: f32 = 1.0 / 30.0;

    /// Un combat mené par `reel(tension)`.
    fn land(catch: Catch, seed: u64, mut reel: impl FnMut(f32) -> bool) -> Option<End> {
        let mut rng = XorShift64::new(seed);
        let mut fight = Fight::new(catch, CAST.0);
        (0..(120.0 / DT) as usize).find_map(|_| {
            let rolls = [rng.next_f32(), rng.next_f32()];
            fight.step(reel(fight.tension), rolls, DT)
        })
    }

    fn biggest(kind: usize) -> Catch {
        Catch {
            kind,
            kg: KINDS[kind].kg.1,
        }
    }

    #[test]
    fn a_careful_angler_lands_every_fish() {
        for (kind, Kind { name, .. }) in KINDS.iter().enumerate() {
            for seed in 1..=20 {
                let mut pulling = true;
                let end = land(biggest(kind), seed, |tension| {
                    pulling = if pulling {
                        tension < 0.75
                    } else {
                        tension < 0.35
                    };
                    pulling
                });
                assert_eq!(end, Some(End::Landed(biggest(kind))), "{name}, {seed}");
            }
        }
    }

    #[test]
    fn holding_on_works_for_small_fry_and_snaps_on_a_monster() {
        let held = |kind| land(biggest(kind), 7, |_| true);
        assert!(matches!(held(0), Some(End::Landed(_))));
        assert_eq!(held(5), Some(End::Snapped));
    }

    #[test]
    fn doing_nothing_loses_it() {
        for kind in [0, 3, 5] {
            assert_eq!(land(biggest(kind), 3, |_| false), Some(End::Escaped));
        }
    }

    #[test]
    fn small_ones_bite_more_often_and_big_ones_pay_more() {
        let n = 400;
        let all: Vec<Catch> = (0..n)
            .flat_map(|i| (0..5).map(move |j| (i, j)))
            .map(|(i, j)| draw(i as f32 / n as f32, j as f32 / 4.0))
            .collect();
        let count = |kind| all.iter().filter(|c| c.kind == kind).count();
        assert!((0..KINDS.len()).all(|k| count(k) > 0));
        assert!(count(0) > count(5) * 3);
        assert!(biggest(5).euros() > biggest(0).euros() * 5);
        assert_eq!(draw(0.0, 0.0).kind, 0);
        assert_eq!(draw(1.0, 1.0).kind, KINDS.len() - 1);
    }

    #[test]
    fn a_whole_session_from_cast_to_catch() {
        let mut run = Session::new(Vec2::ZERO, Vec2::X, 20.0);
        let rolls = [0.5; 4];
        let mut events = Vec::new();
        for _ in 0..(90.0 / DT) as usize {
            let biting = matches!(run.stage, Stage::Bite { .. });
            let hold = matches!(run.stage, Stage::Fight(f) if f.tension < 0.6);
            if let Some(e) = run.step(biting, hold, rolls, DT) {
                events.push(e);
            }
            if events.last() == Some(&Event::Done) {
                break;
            }
        }
        assert!(
            matches!(
                events[..],
                [
                    Event::Plop,
                    Event::Plop,
                    Event::Hooked,
                    Event::Over(End::Landed(_)),
                    Event::Done
                ]
            ),
            "{events:?}"
        );
    }

    #[test]
    fn striking_too_soon_or_too_late() {
        let mut run = Session::new(Vec2::ZERO, Vec2::X, 20.0);
        run.go(Session::wait([0.5; 4]));
        assert_eq!(run.step(true, true, [0.5; 4], DT), Some(Event::TooSoon));
        run.go(Stage::Bite { left: 0.01 });
        assert_eq!(run.step(false, false, [0.5; 4], DT), Some(Event::TooLate));
        assert!(matches!(run.stage, Stage::Wait { .. }));
    }

    #[test]
    fn the_cast_lands_in_the_water() {
        assert_eq!(reach(Vec2::ZERO, Vec2::X, |p| p.x > 2.0), Some(CAST.0));
        let narrow = reach(Vec2::ZERO, Vec2::X, |p| (2.0..15.5).contains(&p.x));
        assert_eq!(narrow, Some(15.0));
        assert_eq!(reach(Vec2::ZERO, Vec2::X, |p| p.x < 5.0), None);
    }

    #[test]
    fn weights_read_like_french() {
        assert_eq!(weight(4.25), "4,2 KG");
    }
}
