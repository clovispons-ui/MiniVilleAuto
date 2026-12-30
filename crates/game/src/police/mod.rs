//! Police : niveau de recherche (`rules`), ligne de vue, collision avec la police,
//! apparition et poursuite (`ai`), agents à pied (`officers`), arrestation (`custody`), tirs
//! (`fire`), barrages, hélicoptère et déblocage de l'IA. Avec la feature `dev`, F4 pose une
//! voiture de police immobile devant le joueur et F2 dessine le chemin de chaque police.
//!
//! La police ne sait où est le joueur que si l'une d'elles le voit (`SearchZone::known`), comme
//! dans GTA. Sinon elle fouille la zone de recherche autour de sa dernière position connue.
//!
//! Un crime qu'elle n'a pas vu ne compte que si un témoin l'appelle, et elle ne reconnaît le joueur
//! que s'il ressemble encore au signalement (`report`).

pub mod ai;
mod air;
pub(crate) mod beat;
mod custody;
pub(crate) use custody::Custody;
pub(crate) mod fire;
pub(crate) mod officers;
pub mod report;
mod roadblock;
pub mod rules;

pub(crate) use officers::bench_squad;

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use mapgen::parking::{ParkingSpot, overlaps_building};

use crate::airfield::{OUT_OF_REACH, TerminalLevels};
use crate::combat::LifeCinematic;
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, DrivenBy, GameLayer, GameRng, GameSet, MapData, Player,
    PlayerAction, Police, RoadGraph, VehicleHealth, VehicleInput, WantedLevel,
};
#[cfg(feature = "dev")]
use crate::input::Action;
use crate::input::feedback::Notice;
use crate::interior::Inside;
use crate::map::streets::Streets;
use crate::vehicle::VehicleTuning;
use crate::vehicle::fleet::{self, Fleet};
use crate::vehicle::lock::TrackerPing;
use fire::{Gunfire, Shot, Target};
use report::{CALL_DELAY, Case, Cases, Description, Glance, HotZone, PlayerLook, WitnessCall};

/// Portée de la vue d'une police (m) : témoin d'un vol et « en vue » pour la recherche.
const SIGHT_RANGE: f32 = 60.0;
/// Hauteur des yeux et de la cible du rayon de vue (m).
const EYE_HEIGHT: f32 = 1.0;
/// Un joueur plus bas que cela (m) est sur la rivière : une voiture ne fonce pas droit sur lui.
const AFLOAT_BELOW: f32 = -2.0;
/// Hauteur (m) de la poitrine d'un joueur accroupi.
const LOW_BODY: f32 = 0.65;
/// Délai minimal entre deux collisions comptées avec la même police (s) : un choc qui rebondit
/// ne doit compter qu'une fois.
const RAM_COOLDOWN: f32 = 4.0;
/// Le joueur n'est fautif d'un choc que s'il fonce vers la police à plus de cette vitesse (m/s) :
/// se frotter à elle dans une rue étroite n'est pas une attaque.
const RAM_MIN_SPEED: f32 = 8.0;

/// Apparition : distance au joueur (m), angle minimal avec la vue de la caméra, délai entre deux
/// apparitions (dans `rules::Response`), écart minimal avec une autre police (m), distance aux
/// bords de la map (m).
const SPAWN_RANGE: (f32, f32) = (110.0, 200.0);
const SPAWN_MIN_ANGLE_DEG: f32 = 90.0;
const SPAWN_CLEARANCE: f32 = 10.0;
const SPAWN_EDGE_MARGIN: f32 = 3.0;
/// Après un appel, la première voiture apparaît ce temps (s) avant la fin du délai : c'est ce qu'il
/// lui faut pour venir de `SPAWN_RANGE`. Elle est donc sur place quand le décompte s'achève.
const DRIVE_IN: f32 = 8.0;
/// Patrouille d'un quartier encore chaud : part de la vitesse maximale, délai entre deux envois (s),
/// et distance du joueur à la zone au-delà de laquelle on n'en envoie plus (m).
const PATROL_SPEED: f32 = 0.3;
const PATROL_EVERY: f32 = 6.0;
const PATROL_REACH: f32 = 160.0;
/// Passé le délai, la recherche attend encore qu'une voiture entre dans la zone, au plus ce temps
/// (s) : elle peut être prise dans un embouteillage, ou n'avoir aucun chemin.
const LATE_MAX: f32 = 15.0;
/// Départs comparés pour chaque voiture : elle part de celui d'où la route est la plus courte.
const START_TRIES: usize = 5;
/// Disparition quand le niveau vaut 0 : plus loin que cette distance (m) et hors de vue.
const DESPAWN_DIST: f32 = 150.0;
/// Hors du champ de la caméra au-delà de cet angle avec sa direction de vue (°).
const VIEW_HALF_ANGLE_DEG: f32 = 60.0;

/// Poursuite : recalcul du chemin A* (s), visée devant soi sur le chemin (m), visée lointaine
/// pour freiner avant un virage (m, plus 1 s de trajet), poursuite directe (m), anticipation (s).
const REPATH_SECS: f32 = 1.5;
const AIM_AHEAD: f32 = 8.0;
const BRAKE_LOOKAHEAD: f32 = 10.0;
const DIRECT_RANGE: f32 = 40.0;
const LEAD_SECS: f32 = 0.5;
/// À moins de cette distance (m) d'un joueur à pied ou arrêté, une voiture s'arrête pour que ses
/// agents descendent.
const PULL_UP_DIST: f32 = 11.0;
/// Tir depuis une voiture : portée (m), précision par rapport à un agent à pied, délai par rapport
/// à lui, et nombre de voitures qui tirent en même temps.
const DRIVE_BY_RANGE: f32 = 26.0;
const DRIVE_BY_ACCURACY: f32 = 0.55;
const DRIVE_BY_DELAY: f32 = 1.7;
const DRIVE_BY_CARS: usize = 3;
/// Une voiture abandonnée ou détruite disparaît au-delà de cette distance (m), hors de vue.
const WRECK_DIST: f32 = 70.0;
/// Le joueur qui ressort d'un bâtiment n'est reconnu qu'après ce temps (s), sauf par une police à
/// moins de `DOORSTEP` (m) : le temps de voir où elle est et de partir de l'autre côté.
const EXIT_GRACE: f32 = 2.5;
const DOORSTEP: f32 = 6.0;
/// Fouille : une voiture qui arrive à moins de cette distance (m) de son point en choisit un autre.
const SEARCH_REACHED: f32 = 14.0;
/// Les premières secondes de recherche, la police sait encore dans quoi roule le joueur : changer
/// de véhicule trop tôt ne la trompe pas (s).
const SWAP_SETTLE: f32 = 3.0;
/// Une alarme a sonné : la voiture où le joueur monte dans ce délai (s) est celle qu'on cherche.
const ALARM_CAR: f32 = 8.0;
/// Temps (s) avant l'arrivée des voitures qu'un traceur GPS appelle.
const PING_DELAY: f32 = 8.0;
/// Hors du champ de la caméra, ou au-delà de cette distance (m) : une police peut y apparaître.
const SPAWN_UNSEEN_DIST: f32 = 250.0;

/// Une police bloquée depuis plus de `TELEPORT_AFTER` (s) et hors de vue saute plus loin sur
/// son chemin.
const TELEPORT_AFTER: f32 = 10.0;
/// Saut minimal (m) : assez loin pour quitter le coin où elle était coincée.
const TELEPORT_MIN_DIST: f32 = 12.0;

/// Voiture de police : dimensions du collider (m), celles de `assets/vehicles/police.json`
/// (un test le vérifie), et fréquence du gyrophare (Hz).
const POLICE_SIZE: Vec3 = Vec3::new(1.85, 1.46, 4.8);
const LIGHT_BLINK_HZ: f32 = 2.0;

/// Systèmes du niveau de recherche et des voitures ; les agents à pied passent après.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct PursuitSet;

pub struct PolicePlugin;

impl Plugin for PolicePlugin {
    fn build(&self, app: &mut App) {
        officers::plugin(app);
        officers::chain(app);
        air::plugin(app);
        roadblock::plugin(app);
        app.register_type::<Police>()
            .init_resource::<Arrest>()
            .init_resource::<custody::Custody>()
            .init_resource::<SearchZone>()
            .init_resource::<Dispatch>()
            .init_resource::<Description>()
            .init_resource::<HotZone>()
            .init_resource::<Cases>()
            .init_resource::<report::Callers>()
            .add_message::<WitnessCall>()
            .add_message::<beat::Defied>()
            .add_systems(
                OnEnter(AppState::Playing),
                (start_fresh, custody::spawn_struggle_ui),
            )
            .add_systems(
                Update,
                custody::show_struggle
                    .in_set(GameSet::Ui)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                ram_police
                    .in_set(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (
                    on_crimes,
                    on_calls,
                    on_pings,
                    beat::on_defiance,
                    update_wanted,
                    beat::join_the_chase,
                    spawn_police,
                    despawn_police,
                    chase,
                    drive_by,
                    blink_lights,
                )
                    .chain()
                    .in_set(PursuitSet)
                    .in_set(GameSet::Ai)
                    .run_if(in_state(AppState::Playing)),
            );
        #[cfg(feature = "dev")]
        app.add_systems(
            Update,
            spawn_test_police
                .in_set(GameSet::Input)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            draw_police_paths
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
    }
}

/// Police conduite par l'IA (les polices F4 n'en ont pas) : chemin suivi, prochain recalcul et
/// équipage. Une voiture dont les agents sont descendus reste sur place jusqu'à leur retour.
#[derive(Component, Debug)]
pub struct PoliceAi {
    /// Polyligne `(x, z)` du chemin A*, terminée par la position du joueur.
    path: Vec<Vec2>,
    /// Temps avant le prochain calcul du chemin (s).
    repath_in: f32,
    /// Déblocage : marche arrière, temps bloquée.
    stuck: ai::Stuck,
    /// Agents à bord, et agents descendus encore en état de revenir.
    aboard: u8,
    out: u8,
    /// Temps avant que le passager puisse tirer (s).
    shot_in: f32,
    /// Point de la zone de recherche qu'elle fouille quand plus personne ne voit le joueur.
    search: Option<Vec2>,
    /// Elle tourne dans un quartier encore chaud (`report::HotZone`), sans poursuivre personne.
    patrol: bool,
}

impl Default for PoliceAi {
    fn default() -> Self {
        Self {
            path: Vec::new(),
            repath_in: 0.0,
            stuck: ai::Stuck::default(),
            aboard: rules::OFFICERS_PER_CAR as u8,
            out: 0,
            shot_in: 1.0,
            search: None,
            patrol: false,
        }
    }
}

impl PoliceAi {
    /// Plus personne pour la conduire, ni maintenant ni plus tard.
    fn abandoned(&self) -> bool {
        self.aboard == 0 && self.out == 0
    }
}

/// Arrestation en cours : temps restant (s) avant la réapparition, pendant le fondu au noir.
/// Le HUD le lit pour assombrir l'écran.
#[derive(Resource, Debug, Default)]
pub struct Arrest(pub Option<f32>);

/// Police en route après un appel (alarme d'un commerce). Tant qu'elle n'est pas là, personne ne
/// cherche : la recherche n'avance pas, le joueur a ce temps pour s'éloigner. Un appel ne retarde
/// jamais une police déjà en chasse.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct Dispatch {
    /// Temps restant avant l'arrivée des premières voitures (s).
    pub eta: f32,
    /// Retard encore accepté après ce délai (s), tant qu'aucune voiture n'est dans la zone.
    late: f32,
}

impl Dispatch {
    /// `stars` : niveau de recherche avant l'appel ; `delay` : temps de trajet (s).
    pub fn call(&mut self, stars: u8, delay: f32) {
        if stars == 0 {
            (self.eta, self.late) = (delay, LATE_MAX);
        }
    }

    pub fn waiting(&self) -> bool {
        self.eta > 0.0
    }

    /// Trop tôt pour qu'une voiture soit dans le quartier.
    fn far(&self) -> bool {
        self.eta > DRIVE_IN
    }

    /// Avance de `dt` secondes ; `there` : une voiture est dans la zone de recherche. Rend vrai
    /// tant que personne ne cherche encore le joueur.
    fn step(&mut self, dt: f32, there: bool) -> bool {
        if self.eta > 0.0 {
            self.eta = (self.eta - dt).max(0.0);
        } else if there {
            self.late = 0.0;
        } else {
            self.late = (self.late - dt).max(0.0);
        }
        self.waiting() || self.late > 0.0
    }
}

/// Ce que la police sait du joueur, et la zone de recherche (minimap, HUD) : tant qu'aucune
/// police ne le voit, un cercle de rayon fixe (`rules::search_radius`) autour de sa dernière
/// position connue. C'est là que la police le cherche.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct SearchZone {
    /// Dernière position connue : là où une police l'a vu, ou le lieu d'un crime signalé.
    last_seen: Option<Vec2>,
    /// Temps (s) pendant lequel la police suit encore le joueur qu'elle vient de perdre de vue.
    track: f32,
    /// La police sait où il est : en vue, ou perdu de vue depuis moins de `rules::TRACK_GRACE`.
    pub known: bool,
    /// Caché et sorti de la zone : la recherche avance trois fois plus vite.
    pub outside: bool,
    /// Part de la recherche écoulée, de 0 à 1 (le HUD clignote plus vite à la fin).
    pub progress: f32,
    /// Une police dévisage le joueur : à 1, elle l'a reconnu.
    pub doubt: f32,
    /// Véhicule où la police l'a vu en dernier (`None` : à pied), et bonus de changement déjà donné.
    seen_in: Option<Entity>,
    swapped: bool,
    /// Centre (`[x, z]`) et rayon (m) à dessiner, `None` s'il est en vue ou sans recherche.
    pub zone: Option<([f32; 2], f32)>,
}

impl SearchZone {
    /// Où la police croit le joueur : sa position réelle si elle la connaît, sinon la dernière vue.
    pub(crate) fn believed(&self, actual: Vec2) -> Vec2 {
        match self.last_seen {
            Some(p) if !self.known => p,
            _ => actual,
        }
    }
}

/// Ce que lit la police sur une voiture conduite : conducteur, position, vitesse.
type DrivenCar = (
    &'static DrivenBy,
    &'static Transform,
    &'static LinearVelocity,
);

/// Ce que la police cherche, position et vitesse : la voiture conduite par le joueur, sinon le
/// joueur à pied (caché dans sa voiture, son `Transform` reste figé là où il est monté). Entré
/// dans un bâtiment, il est hors de la carte : la police se poste devant la porte.
fn target_state(
    player: (Entity, &Transform, &LinearVelocity),
    cars: &Query<DrivenCar>,
    inside: &Inside,
) -> (Vec3, Vec3) {
    if let Some(room) = inside.0 {
        let door = Vec3::new(room.return_pos.x, player.1.translation.y, room.return_pos.y);
        return (door, Vec3::ZERO);
    }
    cars.iter()
        .find(|(d, ..)| d.0 == player.0)
        .map_or((player.1.translation, player.2.0), |(_, t, v)| {
            (t.translation, v.0)
        })
}

/// Vitesse (m/s) prêtée à un joueur en vol, pour les agents au sol.
const FLYING_SPEED: f32 = 12.0;

/// Ce que la police sait du joueur : regroupé pour les systèmes des agents.
#[derive(SystemParam)]
struct Situation<'w, 's> {
    wanted: Res<'w, WantedLevel>,
    inside: Res<'w, Inside>,
    cinematic: Res<'w, LifeCinematic>,
    arrest: Res<'w, Arrest>,
    zone: Res<'w, SearchZone>,
    player: Single<'w, 's, (Entity, &'static Transform, &'static LinearVelocity), With<Player>>,
    driven: Query<'w, 's, DrivenCar>,
    levels: Option<Res<'w, TerminalLevels>>,
}

impl Situation<'_, '_> {
    /// Hauteur (m) du plancher sous le joueur : 0 partout, sauf à l'étage de l'aérogare.
    fn floor(&self) -> f32 {
        let at = self.player.1.translation;
        let feet = at.y - crate::player::HEIGHT / 2.0;
        if self.car().is_some() || self.inside.0.is_some() || feet < 0.3 {
            return 0.0;
        }
        self.levels
            .as_ref()
            .and_then(|l| l.floor(feet, xz(at)))
            .unwrap_or(0.0)
    }

    /// Par où passer pour changer d'étage, de `from` (plancher à `y` m) jusqu'à `to`.
    fn climb(&self, from: Vec2, y: f32, to: Vec2, to_y: f32) -> Option<Vec2> {
        self.levels.as_ref()?.detour(from, y, to, to_y)
    }

    fn car(&self) -> Option<(&DrivenBy, &Transform, &LinearVelocity)> {
        self.driven.iter().find(|(d, ..)| d.0 == self.player.0)
    }

    fn target(&self) -> Target {
        let (pos, mut velocity) = target_state(*self.player, &self.driven, &self.inside);
        if pos.y > OUT_OF_REACH && self.car().is_some() {
            // En vol, même en stationnaire : ni à l'arrêt, ni à portée de main.
            velocity = velocity.normalize_or(Vec3::X) * velocity.length().max(FLYING_SPEED);
        }
        Target {
            entity: self.player.0,
            pos,
            velocity,
            in_car: self.car().is_some(),
            low: false,
        }
    }

    /// Avant de la voiture conduite (plan XZ).
    fn car_forward(&self) -> Vec2 {
        self.car()
            .map_or(Vec2::NEG_Y, |(_, tf, _)| xz(*tf.forward()))
            .normalize_or(Vec2::NEG_Y)
    }

    /// Où la police croit le joueur (plan XZ) : sa vraie position, ou la dernière connue.
    fn believed(&self) -> Vec2 {
        self.zone.believed(xz(self.target().pos))
    }

    /// Le joueur est mort ou menotté : la scène se termine. L'arrestation peut durer une image de
    /// plus que sa séquence : sans elle, la police frapperait encore un joueur menotté.
    fn over(&self) -> bool {
        self.cinematic.0.outcome().is_some() || self.arrest.0.is_some()
    }
}

/// Une nouvelle partie commence sans traces de la précédente.
fn start_fresh(
    mut arrest: ResMut<Arrest>,
    mut custody: ResMut<custody::Custody>,
    mut zone: ResMut<SearchZone>,
    mut trail: ResMut<officers::Trail>,
    mut dispatch: ResMut<Dispatch>,
    (mut wanted_for, mut hot, mut cases): (ResMut<Description>, ResMut<HotZone>, ResMut<Cases>),
) {
    (*wanted_for, *hot) = (Description::default(), HotZone::default());
    cases.0.clear();
    *dispatch = Dispatch::default();
    *trail = officers::Trail::default();
    *arrest = Arrest::default();
    *custody = custody::Custody::default();
    *zone = SearchZone::default();
}

fn xz(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// Vrai si aucun bâtiment (ni mur invisible du bord de carte, même couche) ne coupe le segment. Les
/// murs invisibles des berges sont plus bas : on voit un nageur ou un bateau.
fn line_clear(spatial: &SpatialQuery, from: Vec3, to: Vec3) -> bool {
    let (a, b) = (from.with_y(EYE_HEIGHT), to.with_y(EYE_HEIGHT));
    let Ok(dir) = Dir3::new(b - a) else {
        return true; // même point
    };
    let filter = SpatialQueryFilter::from_mask(GameLayer::Building);
    spatial
        .cast_ray(a, dir, a.distance(b), true, &filter)
        .is_none()
}

/// Vrai si aucun mur ne coupe le segment, à sa vraie hauteur (étages de l'aérogare).
fn line_open(spatial: &SpatialQuery, from: Vec3, to: Vec3) -> bool {
    let filter = SpatialQueryFilter::from_mask(GameLayer::Building);
    Dir3::new(to - from).map_or(true, |dir| {
        spatial
            .cast_ray(from, dir, from.distance(to), true, &filter)
            .is_none()
    })
}

/// Vrai si rien n'abrite un joueur accroupi : ni mur, ni voiture, ni gros mobilier.
/// `eye` : celui qui regarde (une voiture ne se cache pas la vue à elle-même).
fn exposed(spatial: &SpatialQuery, eye: Entity, from: Vec3, to: Vec3) -> bool {
    let filter =
        SpatialQueryFilter::from_mask([GameLayer::Building, GameLayer::Vehicle, GameLayer::Prop])
            .with_excluded_entities([eye]);
    Dir3::new(to - from).map_or(true, |dir| {
        spatial
            .cast_ray(from, dir, from.distance(to), true, &filter)
            .is_none()
    })
}

/// Vrai si `to` est à moins de `SIGHT_RANGE` de `from` sans bâtiment entre les deux.
pub(crate) fn sees(spatial: &SpatialQuery, from: Vec3, to: Vec3) -> bool {
    from.with_y(0.0).distance(to.with_y(0.0)) <= SIGHT_RANGE && line_clear(spatial, from, to)
}

/// Percuter une police avec la voiture du joueur → `CrimeCommitted(PoliceCollision)`.
#[allow(clippy::too_many_arguments)]
fn ram_police(
    time: Res<Time>,
    mut hits: MessageReader<CollisionStart>,
    player: Single<Entity, With<Player>>,
    driven: Query<DrivenCar>,
    driven_vel: Query<(Entity, &LinearVelocity), With<DrivenBy>>,
    police: Query<(Entity, &Transform, Option<&LinearVelocity>), With<Police>>,
    mut last: Local<Vec<(Entity, f32)>>,
    mut before: Local<Vec<(Entity, Vec2)>>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    // Au moment du message, la physique a déjà annulé les vitesses du choc : on juge la faute
    // avec celles de l'image précédente (`before`), remplies à la fin du système.
    let vel_before = |e: Entity, now: Vec2| {
        before
            .iter()
            .find(|(b, _)| *b == e)
            .map_or(now, |(_, v)| *v)
    };
    let now = time.elapsed_secs();
    last.retain(|(_, t)| now - t < RAM_COOLDOWN);
    for hit in hits.read() {
        let a = hit.body1.unwrap_or(hit.collider1);
        let b = hit.body2.unwrap_or(hit.collider2);
        let (cop, car) = if police.contains(a) { (a, b) } else { (b, a) };
        if !police.contains(cop) || last.iter().any(|(e, _)| *e == cop) {
            continue;
        }
        let Ok((driver, tf, vel)) = driven.get(car) else {
            continue;
        };
        let Ok((_, cop_tf, cop_vel)) = police.get(cop) else {
            continue;
        };
        let cop_vel = cop_vel.map_or(Vec2::ZERO, |v| xz(v.0));
        let fault = ai::player_at_fault(
            xz(tf.translation),
            vel_before(car, xz(vel.0)),
            xz(cop_tf.translation),
            vel_before(cop, cop_vel),
            RAM_MIN_SPEED,
        );
        if driver.0 != *player || !fault {
            continue;
        }
        last.push((cop, now));
        crimes.write(CrimeCommitted {
            kind: CrimeKind::PoliceCollision,
            pos: tf.translation,
            alarm: false,
        });
        info!("crime: PoliceCollision");
    }
    before.clear();
    before.extend(
        police
            .iter()
            .map(|(e, _, v)| (e, v.map_or(Vec2::ZERO, |v| xz(v.0)))),
    );
    before.extend(driven_vel.iter().map(|(e, v)| (e, xz(v.0))));
}

/// Une police, et de quoi savoir si quelqu'un y regarde encore (voir `awake`).
type Lookout = (
    Entity,
    &'static Transform,
    Option<&'static officers::Officer>,
    Option<&'static VehicleHealth>,
    Option<&'static PoliceAi>,
    Has<roadblock::Roadblock>,
);

/// Y a-t-il quelqu'un pour voir ? Ni une épave, ni une voiture vide (ses agents ont leurs propres
/// yeux), ni une voiture de barrage, ni un agent à terre.
fn awake(
    officer: Option<&officers::Officer>,
    hp: Option<&VehicleHealth>,
    crew: Option<&PoliceAi>,
    roadblock: bool,
) -> bool {
    match officer {
        Some(o) => o.active(),
        None => !roadblock && hp.is_none_or(|h| h.hp > 0.0) && crew.is_none_or(|c| c.aboard > 0),
    }
}

/// Tous ceux qui peuvent voir le joueur : voitures, agents à pied et hélicoptère. La carrosserie
/// s'en sert : on ne se fait pas oublier sous les yeux de la police.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Watchers<'w, 's> {
    cops: Query<'w, 's, Lookout, Or<(With<Police>, With<officers::Officer>)>>,
    helis: Query<'w, 's, &'static Transform, With<air::Helicopter>>,
    spatial: SpatialQuery<'w, 's>,
}

impl Watchers<'_, '_> {
    pub fn see(&self, to: Vec3) -> bool {
        self.cops.iter().any(|(_, t, officer, hp, crew, block)| {
            awake(officer, hp, crew, block) && sees(&self.spatial, t.translation, to)
        }) || self
            .helis
            .iter()
            .any(|t| xz(t.translation).distance(xz(to)) <= air::SIGHT)
    }
}

/// Une police voit-elle `to` : dans son champ de vue (`rules::in_view`) et sans mur entre les
/// deux ? Une voiture regarde devant elle ; un agent (`on_foot`), là où il est tourné.
fn spots(spatial: &SpatialQuery, eye: &Transform, on_foot: bool, to: Vec3) -> bool {
    let (facing, range) = if on_foot {
        // Le modèle d'un personnage regarde vers +Z.
        (eye.rotation * Vec3::Z, rules::FOOT_SIGHT)
    } else {
        (*eye.forward(), SIGHT_RANGE)
    };
    rules::in_view(
        xz(eye.translation).into(),
        xz(facing).into(),
        xz(to).into(),
        range,
    ) && line_clear(spatial, eye.translation, to)
}

/// Applique les crimes de l'image au niveau de recherche. Témoin : une police qui voit le lieu
/// (tout autour d'elle : elle entend aussi). Un crime signalé sans police sur place recentre la
/// recherche sur son lieu. Une rafale de crimes du même type ne compte qu'une fois
/// (`rules::crime_cooldown`). Ce que ni la police, ni une alarme, ni une caméra (intérieurs,
/// aéroport) n'a vu attend un témoin (`report::Cases`).
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn on_crimes(
    time: Res<Time>,
    mut crimes: MessageReader<CrimeCommitted>,
    (cops, beats): (
        Query<Lookout, Or<(With<Police>, With<officers::Officer>)>>,
        Query<&Transform, With<beat::OnBeat>>,
    ),
    spatial: SpatialQuery,
    inside: Res<Inside>,
    mut wanted: ResMut<WantedLevel>,
    mut zone: ResMut<SearchZone>,
    (mut cases, mut sought): (ResMut<Cases>, ResMut<Description>),
    look: PlayerLook,
    mut recent: Local<Vec<(CrimeKind, f32)>>,
) {
    let now = time.elapsed_secs();
    recent.retain(|(kind, t)| (0.0..rules::crime_cooldown(*kind)).contains(&(now - t)));
    for c in crimes.read() {
        if recent.iter().any(|(kind, _)| *kind == c.kind) {
            continue;
        }
        recent.push((c.kind, now));
        let police_saw = matches!(
            c.kind,
            CrimeKind::PoliceCollision | CrimeKind::OfficerHit | CrimeKind::OfficerDown
        ) || cops.iter().any(|(_, t, officer, hp, crew, block)| {
            awake(officer, hp, crew, block) && sees(&spatial, t.translation, c.pos)
        }) || beat::beat_sees(&beats, &spatial, c.pos);
        let filmed = inside.0.is_some() || crate::airfield::under_roof(xz(c.pos));
        if !police_saw && !c.alarm && !filmed {
            cases.0.push(Case {
                kind: c.kind,
                pos: xz(c.pos),
                age: 0.0,
                look: look.now(),
            });
            info!(
                "{:?} : personne de la police ne l'a vu, au tour des témoins",
                c.kind
            );
            continue;
        }
        let before = *wanted;
        *wanted = rules::apply_crime(*wanted, c.kind, c.alarm, police_saw);
        let reported = rules::reported(c.kind, c.alarm, police_saw);
        if police_saw || filmed {
            // Vu tel qu'il est à l'instant : `update_wanted` complète le signalement. Un petit
            // délit sans étoile n'ouvre pas d'affaire, et ne change rien à celle d'avant.
            sought.active &= wanted.stars == 0;
        } else if c.kind == CrimeKind::CarTheft {
            // L'alarme décrit la voiture, pas le voleur.
            sought.active = true;
            sought.alarm_car = ALARM_CAR;
        }
        sought.follow(before.stars, wanted.stars);
        if wanted.stars > 0 && (reported || wanted.stars > before.stars) {
            zone.last_seen = Some(xz(c.pos));
            if police_saw {
                // Sur place : elle suit le joueur depuis le lieu du crime.
                zone.track = rules::TRACK_GRACE;
            }
        }
        info!(
            "{:?} (alarme {}, vu par la police {police_saw}) : recherche {} → {}, {:.0} points",
            c.kind, c.alarm, before.stars, wanted.stars, wanted.heat
        );
    }
}

/// Un témoin a fini son appel : les étoiles tombent, le signalement se complète, et les premières
/// voitures partent. Un appel n'indique que le lieu du crime, jamais où est le joueur maintenant.
fn on_calls(
    mut calls: MessageReader<WitnessCall>,
    mut wanted: ResMut<WantedLevel>,
    mut zone: ResMut<SearchZone>,
    mut dispatch: ResMut<Dispatch>,
    mut sought: ResMut<Description>,
    mut notices: MessageWriter<Notice>,
) {
    for call in calls.read() {
        let before = *wanted;
        for kind in &call.crimes {
            *wanted = rules::apply_crime(*wanted, *kind, true, false);
        }
        if wanted.stars == 0 {
            continue;
        }
        sought.report(call.seen.as_ref());
        sought.follow(before.stars, wanted.stars);
        dispatch.call(before.stars, CALL_DELAY);
        if !zone.known {
            zone.last_seen = Some(call.pos);
        }
        notices.write(Notice(sought.summary()));
        info!(
            "appel d'un témoin ({:?}, vu : {}) : recherche {} → {}",
            call.crimes,
            call.seen.is_some(),
            before.stars,
            wanted.stars
        );
    }
}

/// Le traceur GPS d'une voiture volée donne sa position : la recherche repart de là.
fn on_pings(
    mut pings: MessageReader<TrackerPing>,
    mut wanted: ResMut<WantedLevel>,
    mut zone: ResMut<SearchZone>,
    mut dispatch: ResMut<Dispatch>,
    mut sought: ResMut<Description>,
    mut notices: MessageWriter<Notice>,
) {
    for ping in pings.read() {
        let before = wanted.stars;
        wanted.stars = wanted.stars.max(1);
        wanted.seen_timer = 0.0;
        if before == 0 {
            *sought = Description::default();
            dispatch.call(0, PING_DELAY);
            notices.write(Notice("LE TRACEUR GPS TE SIGNALE".into()));
        }
        sought.active = true;
        sought.follow(before, wanted.stars);
        sought.car = Some(report::CarLook {
            id: ping.car.to_bits(),
            paint: ping.paint,
        });
        if !zone.known {
            zone.last_seen = Some(xz(ping.pos));
        }
        info!("traceur GPS : recherche {before} → {}", wanted.stars);
    }
}

/// Distance de la police éveillée la plus proche qui a `to` dans son champ de vue, sans mur entre
/// les deux, parmi celles à moins de `within` m. `low` : hauteur d'un joueur accroupi, qu'une
/// voiture suffit à cacher.
fn nearest_eye(
    cops: &Query<Lookout, Or<(With<Police>, With<officers::Officer>)>>,
    spatial: &SpatialQuery,
    to: Vec3,
    within: f32,
    low: Option<f32>,
) -> Option<f32> {
    cops.iter()
        .map(|(e, t, officer, hp, crew, block)| {
            let dist = xz(t.translation).distance(xz(to));
            (
                dist,
                e,
                t,
                officer.is_some(),
                awake(officer, hp, crew, block),
            )
        })
        .filter(|(dist, e, t, on_foot, awake)| {
            let eye = t.translation.with_y(1.5);
            *dist <= within
                && *awake
                && spots(spatial, t, *on_foot, to)
                && low.is_none_or(|y| exposed(spatial, *e, eye, to.with_y(y)))
        })
        .map(|(dist, ..)| dist)
        .min_by(f32::total_cmp)
}

/// Fait vivre le niveau : une police qui voit le joueur (champ de vue, ou hélicoptère proche) et le
/// reconnaît (`Description::glance`) le signale à toutes les autres ; caché, la recherche avance, plus vite hors de la zone, et prend
/// toutes les étoiles d'un coup à la fin. Changer de véhicule hors de vue l'abrège. Semée, elle garde
/// un moment le quartier à l'œil (`HotZone`).
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn update_wanted(
    time: Res<Time>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    rides: Query<(Entity, &DrivenBy)>,
    inside: Res<Inside>,
    cops: Query<Lookout, Or<(With<Police>, With<officers::Officer>)>>,
    action: Res<PlayerAction>,
    helis: Query<&Transform, With<air::Helicopter>>,
    spatial: SpatialQuery,
    mut dispatch: ResMut<Dispatch>,
    mut wanted: ResMut<WantedLevel>,
    mut zone: ResMut<SearchZone>,
    (mut sought, mut hot): (ResMut<Description>, ResMut<HotZone>),
    (look, custody, cinematic): (PlayerLook, Res<custody::Custody>, Res<LifeCinematic>),
    mut notices: MessageWriter<Notice>,
    mut hidden_for: Local<f32>,
) {
    let dt = time.delta_secs();
    *hidden_for = if inside.0.is_some() {
        EXIT_GRACE
    } else {
        (*hidden_for - dt).max(0.0)
    };
    let sight = if *hidden_for > 0.0 {
        DOORSTEP
    } else {
        f32::INFINITY
    };
    let (target, _) = target_state(*player, &cars, &inside);
    let at = xz(target);
    let vehicle = rides.iter().find(|(_, d)| d.0 == player.0).map(|(e, _)| e);
    // Accroupi derrière une voiture, il échappe aux regards ; pas à celui de l'hélicoptère, qui
    // voit même à travers les bâtiments, mais pas loin.
    let low = (action.crouched && vehicle.is_none()).then_some(LOW_BODY);
    let me = look.now();
    let armed = custody.threat > 0.0;
    if sought.alarm_car > 0.0 {
        sought.alarm_car -= dt;
        if me.car.is_some() {
            (sought.car, sought.alarm_car) = (me.car, 0.0);
        }
    }
    if wanted.stars > sought.stars {
        sought.active = false; // braquage, mission, base : la police sait qui elle veut
    }
    if wanted.stars != sought.stars {
        sought.stars = wanted.stars;
    }
    if wanted.stars == 0 {
        dispatch.step(dt, true);
        // Sans étoile, seuls les points des petits délits s'effacent peu à peu.
        let calmer = rules::tick(*wanted, dt, false, false);
        wanted.set_if_neq(calmer);
        if hot.active() {
            // Mort ou arrêté : à la sortie de l'hôpital, l'affaire est close.
            let closed = cinematic.0.outcome().is_some();
            hot.left = if closed {
                0.0
            } else {
                (hot.left - dt).max(0.0)
            };
        }
        if !hot.active() {
            // Quartier calme : l'affaire est classée.
            hot.set_if_neq(HotZone::default());
            sought.set_if_neq(Description::default());
            *zone = SearchZone::default();
            return;
        }
        let doubt = zone.doubt;
        *zone = SearchZone::default();
        let glance = sought.glance(&me, armed).map(HotZone::glance);
        if let Some(glance) = glance.filter(|_| hot.holds(at) && inside.0.is_none()) {
            let eye = nearest_eye(&cops, &spatial, target, sight.min(glance.range), low);
            zone.doubt = glance.doubt(doubt, dt, eye);
        }
        if zone.doubt >= 1.0 {
            wanted.stars = hot.comeback();
            zone.last_seen = Some(at);
            zone.track = rules::TRACK_GRACE;
            zone.seen_in = vehicle;
            *hot = HotZone::default();
            sought.learn(&me);
            sought.stars = wanted.stars;
            notices.write(Notice("RECONNU PAR UNE PATROUILLE".into()));
            info!("zone chaude : reconnu, recherche 0 → {}", wanted.stars);
        }
        return;
    }
    if hot.active() {
        *hot = HotZone::default();
    }
    if !sought.active {
        // Ni témoin ni alarme de voiture (braquage, mission, base) : la police sait qui elle veut.
        sought.learn(&me);
    }
    let glance = sought.glance(&me, armed).filter(|_| inside.0.is_none());
    let mut spotted = false;
    if let Some(glance) = glance {
        let eye = nearest_eye(&cops, &spatial, target, sight.min(glance.range), low);
        zone.doubt = glance.doubt(zone.doubt, dt, eye);
        let watched = *hidden_for <= 0.0
            && glance == Glance::SURE
            && helis
                .iter()
                .any(|t| xz(t.translation).distance(at) <= air::SIGHT);
        spotted = watched || (eye.is_some() && zone.doubt >= 1.0);
    } else {
        zone.doubt = 0.0;
    }
    if spotted {
        sought.learn(&me);
    }
    zone.track = if spotted {
        rules::TRACK_GRACE
    } else {
        (zone.track - dt).max(0.0)
    };
    let known = spotted || zone.track > 0.0;
    if known || zone.last_seen.is_none() {
        zone.last_seen = Some(at);
    }
    if known || wanted.seen_timer < SWAP_SETTLE {
        zone.seen_in = vehicle;
        zone.swapped = false;
    } else if !zone.swapped && vehicle != zone.seen_in {
        // Elle cherche la voiture qu'elle a vue, pas celle-ci (ou un piéton).
        zone.swapped = true;
        wanted.seen_timer += rules::swap_bonus(wanted.stars);
        info!("recherche : le joueur a changé de véhicule hors de vue");
    }
    let center = zone.last_seen.unwrap_or(at);
    let radius = rules::search_radius(wanted.stars);
    zone.outside = !known && center.distance(at) > radius;
    let before = wanted.stars;
    let there = cops
        .iter()
        .any(|(_, t, ..)| xz(t.translation).distance(center) < radius);
    *wanted = if dispatch.step(dt, there || known) && !known {
        rules::await_police(*wanted, dt)
    } else {
        rules::tick(*wanted, dt, known, zone.outside)
    };
    if wanted.stars == 0 {
        *zone = SearchZone::default();
        *hot = HotZone::after(center, before);
        info!(
            "recherche : {before} → 0, police semée ; quartier chaud pendant {:.0} s",
            hot.left
        );
        return;
    }
    zone.known = known;
    zone.progress = rules::evade_progress(*wanted);
    zone.zone = (!known).then_some((center.into(), radius));
    if wanted.stars != before {
        info!("recherche : {before} → {}", wanted.stars);
    }
}

/// Corps rigide d'une voiture de police : comme une voiture du joueur (voir
/// `vehicle::car_physics`), mais sur la couche `Police`, et elle signale ses chocs.
fn police_physics() -> impl Bundle {
    (
        RigidBody::Dynamic,
        Collider::cuboid(POLICE_SIZE.x, POLICE_SIZE.y, POLICE_SIZE.z),
        CollisionLayers::new(
            GameLayer::Police,
            [
                GameLayer::Building,
                GameLayer::Vehicle,
                GameLayer::Player,
                GameLayer::Police,
                GameLayer::Prop,
            ],
        ),
        LockedAxes::new()
            .lock_translation_y()
            .lock_rotation_x()
            .lock_rotation_z(),
        GravityScale(0.0),
        Friction::ZERO,
        Restitution::ZERO,
        SweptCcd::default(),
        TransformInterpolation,
        CollisionEventsEnabled,
    )
}

/// Envoie des voitures jusqu'au nombre voulu à ce niveau (`rules::response`), une à la fois, sur
/// un nœud du graphe hors de vue et relié à celui où la police croit le joueur. S'il est caché,
/// les renforts arrivent dans la zone de recherche, pas sur lui.
#[allow(clippy::too_many_arguments)]
fn spawn_police(
    mut commands: Commands,
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    (graph, streets): (Res<RoadGraph>, Res<Streets>),
    map: Res<MapData>,
    fleet: Res<Fleet>,
    mut rng: ResMut<GameRng>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    inside: Res<Inside>,
    cam: Single<&Transform, crate::core::MainCamera>,
    cops: Query<(&Transform, &VehicleHealth, &PoliceAi)>,
    zone: Res<SearchZone>,
    (dispatch, hot): (Res<Dispatch>, Res<HotZone>),
    spatial: SpatialQuery,
    mut wait: Local<f32>,
) {
    *wait -= time.delta_secs();
    let target = xz(target_state(*player, &cars, &inside).0);
    let patrol = wanted.stars == 0 && hot.active();
    if patrol && hot.center.distance(target) > hot.radius + PATROL_REACH {
        return; // il est loin : personne à surveiller
    }
    if dispatch.far() && wanted.stars > 0 && !zone.known {
        return; // alertée, encore loin (mais un appel ne retarde pas une police déjà en chasse)
    }
    // Une voiture détruite ou sans équipage ne compte plus : la police en envoie une autre.
    let active = cops
        .iter()
        .filter(|(_, hp, ai)| hp.hp > 0.0 && !ai.abandoned())
        .count();
    let plan = rules::response(wanted.stars);
    let (fleet_size, every) = if patrol {
        (hot.patrols(), PATROL_EVERY)
    } else {
        (plan.cars, plan.car_every)
    };
    if active >= fleet_size || *wait > 0.0 {
        return;
    }
    *wait = every;
    let (believed, radius) = if patrol {
        (hot.center, hot.radius)
    } else {
        (zone.believed(target), rules::search_radius(wanted.stars))
    };
    let view = xz(*cam.forward()).normalize_or(Vec2::NEG_Y);
    let nodes: Vec<Vec2> = graph.nodes.iter().map(|&p| Vec2::from(p)).collect();
    let usable = |i: &usize| {
        let n = nodes[*i];
        streets.reaches(*i)
            && crate::map::is_playable(&map, n.into(), SPAWN_EDGE_MARGIN)
            && cops
                .iter()
                .all(|(t, ..)| xz(t.translation).distance(n) > SPAWN_CLEARANCE)
    };
    let behind = SPAWN_MIN_ANGLE_DEG.to_radians();
    let mut candidates: Vec<usize> = if zone.known {
        ai::spawn_candidates(&nodes, target, view, SPAWN_RANGE, behind)
            .into_iter()
            .filter(usable)
            .collect()
    } else {
        // Autour de la zone aussi : à 1 étoile, elle est plus petite que la distance minimale
        // d'apparition, et les renforts y entrent par les rues.
        let area = (believed, radius + SPAWN_RANGE.0);
        ai::search_spawn_candidates(
            &nodes,
            target,
            view,
            area,
            SPAWN_RANGE.0,
            behind,
            SPAWN_UNSEEN_DIST,
        )
        .into_iter()
        .filter(usable)
        .collect()
    };
    if candidates.is_empty() && zone.known {
        // Dos au bord de la map : rien derrière la caméra, on accepte toutes les directions.
        candidates = ai::spawn_candidates(&nodes, target, view, SPAWN_RANGE, 0.0)
            .into_iter()
            .filter(usable)
            .collect();
    }
    // Quelques départs au hasard, et le plus proche par la route : à vol d'oiseau, une voiture peut
    // paraître proche et devoir faire le tour du quartier.
    let mut starts: Vec<(f32, usize, Vec2, Vec2)> = Vec::new();
    while !candidates.is_empty() && starts.len() < START_TRIES {
        let k = ((rng.next_f32() * candidates.len() as f32) as usize).min(candidates.len() - 1);
        let node = candidates.swap_remove(k);
        let pos = nodes[node];
        let Some(trip) = streets.route(pos, believed) else {
            return;
        };
        let dir = match trip.path.as_slice() {
            [first, second, ..] => *second - *first,
            _ => believed - pos,
        };
        // Quelques nœuds tombent dans une emprise de bâtiment (murs creux) : la police y
        // serait enfermée.
        let spot = ParkingSpot {
            pos: pos.into(),
            dir: dir.normalize_or(Vec2::NEG_Y).into(),
        };
        let half = [POLICE_SIZE.x / 2.0, POLICE_SIZE.z / 2.0];
        if !overlaps_building(&spot, half, &map.buildings)
            && lane_empty(&spatial, pos, Vec2::from(spot.dir))
        {
            starts.push((trip.cost, node, pos, dir));
        }
    }
    let nearest = starts.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((route, node, pos, dir)) = nearest {
        let at = Vec3::new(pos.x, POLICE_SIZE.y / 2.0, pos.y);
        let car = commands
            .spawn((
                Name::new("Police IA"),
                Police,
                PoliceAi {
                    patrol,
                    ..default()
                },
                VehicleHealth::default(),
                VehicleInput::default(),
                Transform::from_translation(at).looking_to(Vec3::new(dir.x, 0.0, dir.y), Vec3::Y),
                Visibility::default(),
                police_physics(),
            ))
            .id();
        fleet.attach(&mut commands, car, fleet::POLICE, 0);
        info!(
            "police : apparition au nœud {node} ({:.0}, {:.0}), à {:.0} m, {route:.0} m de route{}",
            pos.x,
            pos.y,
            pos.distance(target),
            if zone.known {
                ""
            } else {
                ", envoyée fouiller"
            }
        );
    }
}

/// Aucun véhicule ni personne là où l'on veut poser une voiture de police orientée vers `dir` ?
fn lane_empty(spatial: &SpatialQuery, pos: Vec2, dir: Vec2) -> bool {
    let body = Collider::cuboid(POLICE_SIZE.x, POLICE_SIZE.y, POLICE_SIZE.z);
    let at = Vec3::new(pos.x, POLICE_SIZE.y / 2.0, pos.y);
    let look = Transform::from_translation(at).looking_to(Vec3::new(dir.x, 0.0, dir.y), Vec3::Y);
    let filter =
        SpatialQueryFilter::from_mask([GameLayer::Vehicle, GameLayer::Police, GameLayer::Player]);
    spatial
        .shape_intersections(&body, at, look.rotation, &filter)
        .is_empty()
}

/// Niveau 0 : les polices IA s'arrêtent, puis disparaissent loin (> 150 m) et hors de vue
/// (hors du champ de la caméra ou derrière un bâtiment). Pendant la recherche, seules les
/// épaves et les voitures abandonnées s'effacent ainsi.
fn despawn_police(
    mut commands: Commands,
    wanted: Res<WantedLevel>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    inside: Res<Inside>,
    cam: Single<&Transform, crate::core::MainCamera>,
    spatial: SpatialQuery,
    hot: Res<HotZone>,
    mut cops: Query<(
        Entity,
        &Transform,
        &VehicleHealth,
        &mut PoliceAi,
        &mut VehicleInput,
    )>,
) {
    let target = target_state(*player, &cars, &inside).0;
    let view = xz(*cam.forward()).normalize_or(Vec2::NEG_Y);
    let mut patrols = if wanted.stars == 0 { hot.patrols() } else { 0 };
    for (cop, tf, hp, mut brain, mut input) in &mut cops {
        let useless = hp.hp <= 0.0 || brain.abandoned();
        if wanted.stars > 0 && !useless {
            brain.patrol = false;
            continue;
        }
        // Les premières voitures encore entières restent patrouiller dans le quartier.
        let near = xz(tf.translation).distance(hot.center) < hot.radius + DESPAWN_DIST;
        let stays = !useless && near && patrols > 0;
        if stays != brain.patrol {
            (brain.patrol, brain.search) = (stays, None);
        }
        if stays {
            patrols -= 1;
            continue;
        }
        *input = VehicleInput {
            handbrake: true,
            ..default()
        };
        let p = tf.translation;
        let off_screen =
            view.angle_to(xz(p - cam.translation)).abs() > VIEW_HALF_ANGLE_DEG.to_radians();
        let limit = if useless { WRECK_DIST } else { DESPAWN_DIST };
        let far = xz(p).distance(xz(target)) > limit;
        if far && (off_screen || !line_clear(&spatial, target, p)) {
            commands.entity(cop).despawn();
            info!("police : disparition ({:.0}, {:.0})", p.x, p.z);
        }
    }
}

/// Poursuite : chemin A* recalculé toutes les 1,5 s et suivi en visant 8 m devant ; de près et
/// en vue, chaque voiture vise sa place autour du joueur (`rules::pursuit_slot`). Quand plus
/// personne ne le voit, chaque voiture va à sa dernière position connue puis fouille des
/// carrefours tirés au hasard dans la zone de recherche, sans se presser. Une voiture dont
/// l'équipage est descendu ne bouge plus. L'IA ne remplit que `VehicleInput`.
#[allow(clippy::too_many_arguments)]
fn chase(
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    streets: Res<Streets>,
    tuning: Res<VehicleTuning>,
    spatial: SpatialQuery,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    inside: Res<Inside>,
    cam: Single<&Transform, crate::core::MainCamera>,
    mut cops: Query<(
        Entity,
        &Transform,
        &LinearVelocity,
        &VehicleHealth,
        &mut VehicleInput,
        &mut PoliceAi,
    )>,
    (cinematic, arrest): (Res<LifeCinematic>, Res<Arrest>),
    (zone, hot): (Res<SearchZone>, Res<HotZone>),
    mut rng: ResMut<GameRng>,
    mut commands: Commands,
) {
    let patrolling = wanted.stars == 0;
    if patrolling && !hot.active() {
        return;
    }
    let (actual, vel) = target_state(*player, &cars, &inside);
    let known = zone.known;
    // Caché : la police vise sa dernière position connue, immobile.
    let target = if patrolling {
        hot.center
    } else {
        zone.believed(xz(actual))
    };
    let target3 = Vec3::new(target.x, actual.y, target.y);
    let vel = if known { vel } else { Vec3::ZERO };
    let driving = cars.iter().any(|(d, ..)| d.0 == player.0);
    // À pied ou arrêté au volant : on vient à lui sans l'écraser. Arrêté ou mort : on se fige.
    let stopped = known && (!driving || xz(vel).length() < rules::CAR_STOPPED);
    let over = cinematic.0.outcome().is_some() || arrest.0.is_some();
    let heading = xz(vel).normalize_or_zero();
    let radius = if patrolling {
        hot.radius
    } else {
        rules::search_radius(wanted.stars)
    };
    // Là où on l'a vu, ramené à la rue : la voiture s'arrête devant, elle n'entre pas dans le mur.
    let scene = streets.nearest(target);
    let mut slot = 0;
    let view = xz(*cam.forward()).normalize_or(Vec2::NEG_Y);
    let dt = time.delta_secs();
    for (cop, tf, lin, hp, mut input, mut brain) in &mut cops {
        if hp.hp <= 0.0 || brain.abandoned() || (patrolling && !brain.patrol) {
            continue; // `despawn_police` s'en occupe
        }
        let pos = xz(tf.translation);
        if brain.out > 0 || brain.aboard == 0 || over {
            brain.stuck = ai::Stuck::default();
            *input = VehicleInput {
                handbrake: true,
                ..default()
            };
            continue;
        }
        // Où aller : sur le joueur, ou un point de la zone à fouiller.
        let goal = if known {
            brain.search = None;
            target
        } else {
            let lost = brain.search.is_none_or(|g| {
                pos.distance(g) < SEARCH_REACHED || g.distance(target) > radius + SEARCH_REACHED
            });
            if lost {
                let first = brain.search.is_none() && pos.distance(scene) > SEARCH_REACHED;
                let next = if first {
                    scene // d'abord là où on l'a vu
                } else {
                    let pick = rng.next_f32();
                    ai::search_point(streets.corners(), target, radius, pos, SEARCH_REACHED, pick)
                        .unwrap_or(scene)
                };
                brain.search = Some(next);
                // Bientôt, mais pas à chaque image si les points sont injoignables.
                brain.repath_in = brain.repath_in.min(0.3);
            }
            brain.search.unwrap_or(scene)
        };
        brain.repath_in -= time.delta_secs();
        if brain.repath_in <= 0.0 {
            brain.repath_in = REPATH_SECS;
            brain.path = streets.route(pos, goal).map_or_else(Vec::new, |t| t.path);
            if !brain.path.is_empty() {
                brain.path.push(goal); // dernier point : le joueur, ou le point fouillé
            } else if !known {
                brain.search = Some(pos); // injoignable : un autre point la prochaine fois
            }
        }
        // Le joueur bouge entre deux calculs : le dernier point le suit.
        if let Some(last) = brain.path.last_mut() {
            *last = goal;
        }
        let fwd = xz(*tf.forward()).normalize_or(Vec2::NEG_Y);
        let speed = lin.0.dot(*tf.forward());
        let direct = known
            && actual.y > AFLOAT_BELOW
            && pos.distance(target) < DIRECT_RANGE
            && sees(&spatial, tf.translation, target3);
        let (near, far) = if direct || brain.path.is_empty() {
            let (lead, lead_secs) = if known {
                let lead_secs = if wanted.stars >= 3 { LEAD_SECS } else { 0.1 };
                let (ahead, side) = rules::pursuit_slot(wanted.stars, slot);
                slot += 1;
                (heading * ahead + heading.perp() * side, lead_secs)
            } else {
                (Vec2::ZERO, 0.0)
            };
            let aim = goal + xz(vel) * lead_secs + lead;
            (aim, aim)
        } else {
            let ahead = BRAKE_LOOKAHEAD + speed.max(0.0);
            (
                ai::aim_point(&brain.path, pos, AIM_AHEAD).unwrap_or(goal),
                ai::aim_point(&brain.path, pos, ahead).unwrap_or(goal),
            )
        };
        let speed_cap = if known {
            rules::chase_speed_cap(wanted.stars, pos.distance(target), tuning.max_speed)
        } else if patrolling {
            tuning.max_speed * PATROL_SPEED
        } else if brain.search == Some(scene) {
            tuning.max_speed * rules::RESPONSE_SPEED
        } else {
            tuning.max_speed * rules::SEARCH_SPEED
        };
        let speed_cap = if stopped && direct {
            speed_cap.min(rules::approach_cap(pos.distance(target)))
        } else {
            speed_cap
        };
        let (steer, throttle) = ai::steer_throttle(fwd, pos, speed, speed_cap, near, far);
        // Encore en marche arrière : freiner à fond d'abord, le frein suit la pédale.
        let throttle = if speed < -0.5 && throttle > 0.0 {
            1.0
        } else {
            throttle
        };
        if direct && stopped && pos.distance(target) < PULL_UP_DIST {
            brain.stuck = ai::Stuck::default();
            *input = VehicleInput {
                steer,
                throttle: if speed > 1.0 { -1.0 } else { 0.0 },
                handbrake: true,
            };
            continue;
        }
        brain.stuck = ai::unstick(brain.stuck, dt, speed, throttle);
        *input = if brain.stuck.reverse > 0.0 {
            // Marche arrière, volant inversé : le nez s'écarte de l'obstacle.
            VehicleInput {
                steer: -steer,
                throttle: -1.0,
                handbrake: false,
            }
        } else {
            VehicleInput {
                steer,
                throttle,
                handbrake: false,
            }
        };
        if brain.stuck.blocked < TELEPORT_AFTER {
            continue;
        }
        let p = tf.translation;
        let off_screen =
            view.angle_to(xz(p - cam.translation)).abs() > VIEW_HALF_ANGLE_DEG.to_radians();
        if !off_screen && line_clear(&spatial, actual, p) {
            continue; // le joueur la verrait sauter
        }
        // Premier point du chemin, devant elle, où la voiture tient sans rien toucher.
        let body = Collider::cuboid(POLICE_SIZE.x, POLICE_SIZE.y, POLICE_SIZE.z);
        let filter = SpatialQueryFilter::from_mask([
            GameLayer::Building,
            GameLayer::Vehicle,
            GameLayer::Player,
            GameLayer::Police,
            GameLayer::Prop,
        ])
        .with_excluded_entities([cop]);
        let points = ai::teleport_points(&brain.path, pos, TELEPORT_MIN_DIST);
        let spot = points.iter().enumerate().find_map(|(i, &q)| {
            let next = points.get(i + 1).copied().unwrap_or(goal);
            let dir = (next - q).normalize_or(fwd);
            let at = Vec3::new(q.x, p.y, q.y);
            let look =
                Transform::from_translation(at).looking_to(Vec3::new(dir.x, 0.0, dir.y), Vec3::Y);
            spatial
                .shape_intersections(&body, at, look.rotation, &filter)
                .is_empty()
                .then_some(look)
        });
        let Some(look) = spot else {
            continue;
        };
        info!(
            "police : bloquée {:.0} s en ({:.0}, {:.0}), téléportée en ({:.0}, {:.0})",
            brain.stuck.blocked, p.x, p.z, look.translation.x, look.translation.z
        );
        // Comme la touche R : Transform + Position/Rotation pour que la physique suive. Par
        // `commands` : `SpatialQuery` lit déjà `Position` et `Rotation` dans ce système.
        commands.entity(cop).insert((
            look,
            Position(look.translation),
            Rotation(look.rotation),
            LinearVelocity::ZERO,
        ));
        brain.stuck = ai::Stuck::default();
        brain.repath_in = 0.0;
    }
}

/// À 3 étoiles et plus (ou contre un joueur armé), le passager d'une voiture proche tire, si la
/// police sait où est le joueur.
#[allow(clippy::type_complexity)] // requête filtrée de Bevy
fn drive_by(
    time: Res<Time>,
    here: Situation,
    custody: Res<custody::Custody>,
    spatial: SpatialQuery,
    mut cops: Query<(&Transform, &VehicleHealth, &mut PoliceAi), Without<DrivenBy>>,
    mut gun: Gunfire,
) {
    let stars = here.wanted.stars;
    let armed = custody.threat > 0.0;
    if stars == 0
        || here.over()
        || here.inside.0.is_some()
        || !here.zone.known
        || custody.helpless()
        || rules::force(stars, armed) != rules::Force::Gun
    {
        return;
    }
    let plan = rules::response(stars);
    let target = here.target();
    let speed = xz(target.velocity).length();
    let mut firing = 0;
    for (tf, hp, mut brain) in &mut cops {
        brain.shot_in = (brain.shot_in - time.delta_secs()).max(0.0);
        let dist = xz(tf.translation).distance(xz(target.pos));
        if hp.hp <= 0.0
            || brain.aboard == 0
            || dist > DRIVE_BY_RANGE
            || firing >= DRIVE_BY_CARS
            || !line_clear(&spatial, tf.translation, target.pos)
        {
            continue;
        }
        firing += 1;
        if brain.shot_in > 0.0 {
            continue;
        }
        brain.shot_in = plan.fire_every * DRIVE_BY_DELAY * (0.7 + 0.6 * gun.rng.next_f32());
        // Par la fenêtre du côté du joueur.
        let right = *tf.right();
        let side = right.dot(target.pos - tf.translation).signum();
        gun.shoot(
            Shot {
                muzzle: tf.translation + right * side * 1.0 + Vec3::Y * 0.55,
                chance: rules::hit_chance(dist, speed, plan.accuracy * DRIVE_BY_ACCURACY),
                damage: plan.damage,
                pitch: 1.0,
            },
            &target,
        );
    }
}

/// Gyrophare : rouge et bleu s'allument tour à tour. Les feux sont deux matériaux partagés par
/// toutes les polices (`Fleet`) : on ne les modifie que quand l'état change.
fn blink_lights(
    time: Res<Time>,
    fleet: Option<Res<Fleet>>,
    cars: Query<(), With<Police>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut last: Local<Option<bool>>,
) {
    let Some(fleet) = fleet else { return };
    if cars.is_empty() {
        return; // changer un matériau n'est pas gratuit : pas pour des voitures absentes
    }
    let red_on = ((time.elapsed_secs() * LIGHT_BLINK_HZ) as u32).is_multiple_of(2);
    if *last == Some(red_on) {
        return;
    }
    *last = Some(red_on);
    let glow = |on: bool, c: LinearRgba| if on { c * 4.0 } else { LinearRgba::BLACK };
    if let Some(mut m) = materials.get_mut(&fleet.siren_red) {
        m.emissive = glow(red_on, LinearRgba::new(1.0, 0.05, 0.05, 1.0));
    }
    if let Some(mut m) = materials.get_mut(&fleet.siren_blue) {
        m.emissive = glow(!red_on, LinearRgba::new(0.05, 0.15, 1.0, 1.0));
    }
}

/// F2 (dev) : dessine le chemin courant de chaque police IA (même touche que le graphe de `map`).
#[cfg(feature = "dev")]
fn draw_police_paths(
    keys: Res<ButtonInput<Action>>,
    cops: Query<&PoliceAi>,
    mut show: Local<bool>,
    mut gizmos: Gizmos,
) {
    const Y: f32 = 0.6;
    const COLOR: Color = Color::srgb(0.2, 0.6, 1.0);
    if keys.just_pressed(Action::DebugGraph) {
        *show = !*show;
    }
    if !*show {
        return;
    }
    for brain in &cops {
        gizmos.linestrip(brain.path.iter().map(|p| Vec3::new(p.x, Y, p.y)), COLOR);
    }
}

/// F4 (dev) : voiture de police (modèle seul), immobile, à 15 m devant la caméra.
#[cfg(feature = "dev")]
fn spawn_test_police(
    keys: Res<ButtonInput<Action>>,
    mut commands: Commands,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<DrivenCar>,
    inside: Res<Inside>,
    cam: Single<&Transform, crate::core::MainCamera>,
    fleet: Res<Fleet>,
) {
    const AHEAD: f32 = 15.0;
    const SIZE: Vec3 = POLICE_SIZE;
    if !keys.just_pressed(Action::DebugPolice) {
        return;
    }
    let fwd = cam.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
    let pos = target_state(*player, &cars, &inside).0.with_y(SIZE.y / 2.0) + fwd * AHEAD;
    let car = commands
        .spawn((
            Name::new("Police"),
            Police,
            Transform::from_translation(pos).looking_to(fwd, Vec3::Y),
            Visibility::default(),
            RigidBody::Static,
            Collider::cuboid(SIZE.x, SIZE.y, SIZE.z),
            CollisionLayers::new(
                GameLayer::Police,
                [
                    GameLayer::Building,
                    GameLayer::Vehicle,
                    GameLayer::Player,
                    GameLayer::Police,
                ],
            ),
            CollisionEventsEnabled,
        ))
        .id();
    fleet.attach(&mut commands, car, fleet::POLICE, 0);
    info!("F4 : police posée en ({:.1}, {:.1})", pos.x, pos.z);
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// Après un appel, la recherche attend la fin du délai puis une voiture sur place ; si aucune
    /// n'arrive, elle finit par commencer quand même. Sans appel, elle n'attend rien.
    #[test]
    fn the_search_starts_when_a_car_is_there() {
        let secs = |arrives: f32| {
            let mut d = Dispatch::default();
            d.call(0, 18.0);
            let mut t = 0.0;
            while d.step(0.1, t >= arrives) {
                t += 0.1;
            }
            t
        };
        assert!((17.5..18.5).contains(&secs(12.0)), "{}", secs(12.0));
        assert!((22.5..23.5).contains(&secs(23.0)), "{}", secs(23.0));
        let never = secs(f32::INFINITY);
        assert!((32.5..33.5).contains(&never), "{never}");
        assert!(!Dispatch::default().step(0.1, false));
    }

    /// La taille du collider de la police est celle de sa fiche.
    #[test]
    fn police_size_matches_the_sheet() {
        let text = include_str!("../../../../assets/vehicles/police.json");
        let spec = crate::vehicle::body::spec::BodySpec::parse(text).unwrap();
        assert_eq!(POLICE_SIZE, Vec3::new(spec.width, spec.top(), spec.length));
    }

    /// Un mur sur la couche `Building` coupe la vue ; une voiture non ; au-delà de 60 m, rien.
    #[test]
    fn line_of_sight() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            PhysicsPlugins::default(),
            bevy::mesh::MeshPlugin,
            bevy::scene::ScenePlugin,
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 64.0),
        ));
        let block = |layer| {
            (
                RigidBody::Static,
                Collider::cuboid(4.0, 4.0, 0.5),
                CollisionLayers::new(layer, LayerMask::ALL),
            )
        };
        let world = app.world_mut();
        world.spawn((
            block(GameLayer::Building),
            Transform::from_xyz(20.0, 2.0, -10.0),
        ));
        world.spawn((
            block(GameLayer::Vehicle),
            Transform::from_xyz(-20.0, 2.0, -10.0),
        ));
        app.finish();
        app.cleanup();
        for _ in 0..3 {
            app.update();
        }

        let seen = |app: &mut App, from: Vec3, to: Vec3| {
            app.world_mut()
                .run_system_once(move |spatial: SpatialQuery| sees(&spatial, from, to))
                .expect("système de test")
        };
        let at = |x, z| Vec3::new(x, 0.0, z);
        assert!(!seen(&mut app, at(20.0, 0.0), at(20.0, -20.0)), "mur");
        assert!(seen(&mut app, at(-20.0, 0.0), at(-20.0, -20.0)), "voiture");
        assert!(seen(&mut app, at(0.0, 0.0), at(0.0, -59.0)));
        assert!(!seen(&mut app, at(0.0, 0.0), at(0.0, -61.0)), "trop loin");
        assert!(seen(&mut app, at(5.0, 5.0), at(5.0, 5.0)), "même point");
    }

    /// Nombre de `PoliceCollision` en 1,5 s : voiture du joueur en z = 0 lancée à `car_vel`,
    /// police en z = -10 (statique, ou dynamique lancée à `cop_vel`).
    fn count_rams(car_vel: Vec3, cop_vel: Option<Vec3>) -> usize {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            PhysicsPlugins::default(),
            bevy::mesh::MeshPlugin,
            bevy::scene::ScenePlugin,
        ))
        .insert_resource(Gravity(Vec3::ZERO))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 64.0),
        ))
        .add_message::<CrimeCommitted>()
        .add_systems(Update, ram_police);
        let world = app.world_mut();
        let player = world.spawn((Player, Transform::default())).id();
        let body = || {
            (
                RigidBody::Dynamic,
                Collider::cuboid(1.8, 1.4, 4.5),
                LockedAxes::ROTATION_LOCKED.lock_translation_y(),
            )
        };
        world.spawn((
            DrivenBy(player),
            Transform::from_xyz(0.0, 0.7, 0.0),
            body(),
            LinearVelocity(car_vel),
        ));
        let cop = world
            .spawn((
                Police,
                Transform::from_xyz(0.0, 0.7, -10.0),
                Collider::cuboid(1.8, 1.4, 4.5),
                CollisionEventsEnabled,
            ))
            .id();
        match cop_vel {
            Some(v) => world.entity_mut(cop).insert((body(), LinearVelocity(v))),
            None => world.entity_mut(cop).insert(RigidBody::Static),
        };
        app.finish();
        app.cleanup();

        let mut crimes = 0;
        for _ in 0..96 {
            app.update();
            crimes += app
                .world_mut()
                .resource_mut::<Messages<CrimeCommitted>>()
                .drain()
                .filter(|c| c.kind == CrimeKind::PoliceCollision)
                .count();
        }
        crimes
    }

    /// Le joueur fonce sur une police statique : un seul crime, même si le choc rebondit.
    #[test]
    fn ramming_police_counts_once() {
        assert_eq!(count_rams(Vec3::NEG_Z * 15.0, None), 1);
    }

    /// Une police qui percute la voiture arrêtée du joueur : pas de crime.
    #[test]
    fn police_ramming_player_is_no_crime() {
        assert_eq!(count_rams(Vec3::ZERO, Some(Vec3::Z * 15.0)), 0);
    }
}
