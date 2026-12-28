//! Contrat partagé entre les plugins (voir `docs/PLAN.md` §6). Évolue par petits changements signalés ; une suppression n'est permise que si le plan la prévoit (P37 : chrono et écran de fin).

use avian3d::prelude::PhysicsLayer;
use bevy::prelude::*;
/// Générateur pseudo-aléatoire xorshift64 (défini dans `mapgen`, qui s'en sert pour le stationnement).
pub use mapgen::rng::XorShift64;
use mapgen::types::MapFile;

/// États de l'application : chargement, menu principal, partie (monde libre, sans fin).
#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppState {
    /// Chargement de la carte de la ville.
    #[default]
    Loading,
    /// Menu principal (P23) : la map est chargée, aucune session en cours.
    MainMenu,
    /// La map est prête, le jeu tourne. Chaque entrée dans cet état démarre une session.
    Playing,
}

/// Pause (P23), sous-état de `Playing` : reprendre ne redémarre pas la session (les
/// `OnEnter(Playing)` ne sont pas rejoués). En pause, le temps virtuel est figé (physique comprise)
/// et les ensembles `Input`, `Simulation` et `Ai` ne tournent plus.
#[derive(SubStates, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[source(AppState = AppState::Playing)]
pub enum Pause {
    #[default]
    Running,
    Paused,
}

/// Ordre d'exécution des systèmes de jeu dans `Update` : entrées, simulation, IA, interface.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameSet {
    /// Lecture des entrées du joueur.
    Input,
    /// Déplacements, physique, règles.
    Simulation,
    /// Décisions de l'IA (police).
    Ai,
    /// HUD et menus.
    Ui,
}

/// La map complète, telle que lue dans `assets/map/<ville>.json`.
#[derive(Resource, Deref)]
pub struct MapData(pub MapFile);

/// Graphe routier de la zone jouable (copie de `MapData::graph`) : A* pour la police.
#[derive(Resource, Deref)]
pub struct RoadGraph(pub mapgen::types::RoadGraph);

/// Branche l'état `AppState` et l'ordre des `GameSet`.
pub struct CorePlugin;

impl Plugin for CorePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppState>()
            .add_sub_state::<Pause>()
            .init_state::<PlayerMode>()
            .add_message::<EnterVehicleRequest>()
            .add_message::<ExitVehicleRequest>()
            .add_message::<CrimeCommitted>()
            .add_message::<PlayerBusted>()
            .add_message::<PulledOut>()
            .add_message::<CarDelivered>()
            .add_message::<VehicleCrash>()
            .add_message::<Damage>()
            .init_resource::<PlayerAction>()
            .register_type::<Health>()
            .register_type::<VehicleHealth>()
            .register_type::<Traffic>()
            .init_resource::<Money>()
            .register_type::<Money>()
            .init_resource::<SessionScore>()
            .init_resource::<WantedLevel>()
            .init_resource::<TrafficLights>()
            .init_resource::<TimeOfDay>()
            .register_type::<TimeOfDay>()
            .add_systems(Update, |time: Res<Time>, mut l: ResMut<TrafficLights>| {
                l.time += time.delta_secs();
            })
            .register_type::<WantedLevel>()
            .insert_resource(GameRng::from_clock())
            .configure_sets(
                Update,
                (
                    (GameSet::Input, GameSet::Simulation, GameSet::Ai)
                        .chain()
                        .run_if(in_state(Pause::Running)),
                    GameSet::Ui,
                )
                    .chain(),
            );
    }
}

/// Heure de la journée. Avance dans `world/` ; lue par le ciel, la nuit et (plus tard) le trafic.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct TimeOfDay {
    /// Heure, de 0 (minuit) à 24 exclu.
    pub hours: f32,
    /// Heures de jeu par seconde réelle : 1/60 donne une journée de 24 minutes. 0 fige l'heure.
    pub speed: f32,
}

impl Default for TimeOfDay {
    fn default() -> Self {
        Self {
            hours: 8.0,
            speed: 1.0 / 60.0,
        }
    }
}

impl TimeOfDay {
    pub fn advance(&mut self, dt: f32) {
        self.hours = (self.hours + self.speed * dt).rem_euclid(24.0);
    }
}

/// Couleur d'un feu tricolore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalPhase {
    Green,
    Orange,
    Red,
}

/// Cycle d'un carrefour (s) : groupe 0 vert, orange, tout rouge, groupe 1 vert, orange, tout rouge.
pub const SIGNAL_GREEN: f32 = 16.0;
pub const SIGNAL_ORANGE: f32 = 3.0;
pub const SIGNAL_ALL_RED: f32 = 1.0;
pub const SIGNAL_PERIOD: f32 = 2.0 * (SIGNAL_GREEN + SIGNAL_ORANGE + SIGNAL_ALL_RED);

/// Couleur du feu du groupe d'approches `group` (0 ou 1) à l'instant `t`.
/// Deux groupes qui se croisent ne sont jamais verts en même temps.
pub fn signal_phase(t: f32, group: u8) -> SignalPhase {
    let half = SIGNAL_GREEN + SIGNAL_ORANGE + SIGNAL_ALL_RED;
    let local = (t + f32::from(group) * half).rem_euclid(SIGNAL_PERIOD);
    if local < SIGNAL_GREEN {
        SignalPhase::Green
    } else if local < SIGNAL_GREEN + SIGNAL_ORANGE {
        SignalPhase::Orange
    } else {
        SignalPhase::Red
    }
}

/// Horloge des feux, lue par le décor (P28) et par le trafic (P34). Chaque nœud a un
/// décalage propre pour que les carrefours ne changent pas tous en même temps.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct TrafficLights {
    pub time: f32,
}

impl TrafficLights {
    /// Couleur du feu d'un carrefour (`node` : nœud du graphe) pour un groupe d'approches.
    pub fn phase(&self, node: u32, group: u8) -> SignalPhase {
        signal_phase(self.time + node as f32 * 7.3, group)
    }
}

/// Caméra miroir (`map/mirror.rs`) : elle dessine le reflet de l'eau et des flaques.
#[derive(Component)]
pub struct MirrorCamera;

/// Filtre de requête : la caméra du joueur, jamais la caméra miroir. À utiliser partout à la place
/// de `With<Camera3d>`.
pub type MainCamera = (With<Camera3d>, Without<MirrorCamera>);

/// Couches de collision avian : qui touche quoi (voir `CollisionLayers`).
#[derive(PhysicsLayer, Default, Clone, Copy, Debug)]
pub enum GameLayer {
    #[default]
    Default,
    /// Murs des bâtiments (statiques).
    Building,
    /// Voitures civiles et volées.
    Vehicle,
    /// Joueur à pied.
    Player,
    /// Voitures et agents de police.
    Police,
    /// Décor de la rue (arbres, poteaux, bancs, mobilier) : la caméra l'ignore.
    Prop,
}

/// Type de voiture. Complété par les prompts suivants (voitures CC0, police).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub enum VehicleKind {
    /// Citadine.
    City,
    /// Berline.
    Sedan,
    Suv,
    Police,
    /// Berline sportive.
    Sports,
    /// SUV de luxe.
    LuxurySuv,
    /// Voiture de course (la plus rare et la plus chère).
    Race,
    Taxi,
    /// Camionnette.
    Van,
    Truck,
}

/// Une voiture ; `value` = prix de recel (utilisé par la session, P15).
#[derive(Component, Debug, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Vehicle {
    pub kind: VehicleKind,
    pub value: u32,
}

/// Ordres donnés à une voiture, remplis par le joueur ou par l'IA. Le contrôleur ne lit QUE ça.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct VehicleInput {
    /// -1 (marche arrière / frein) à 1 (accélérateur).
    pub throttle: f32,
    /// -1 (gauche) à 1 (droite).
    pub steer: f32,
    pub handbrake: bool,
}

/// Le joueur (capsule à pied). Un seul dans le monde.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Player;

/// Ce que fait le joueur : marche ou conduit.
#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlayerMode {
    #[default]
    OnFoot,
    Driving,
}

/// Santé d'une voiture (P32) : de `VEHICLE_MAX_HP` à 0 (épave inutilisable). Les paliers de
/// dégâts (fumée, feu) sont dans `vehicle::health`.
#[derive(Component, Debug, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct VehicleHealth {
    pub hp: f32,
}

pub const VEHICLE_MAX_HP: f32 = 100.0;

impl Default for VehicleHealth {
    fn default() -> Self {
        Self { hp: VEHICLE_MAX_HP }
    }
}

/// Un choc de la voiture conduite : `dv` = variation de vitesse brutale (m/s). Lu par la
/// caméra (tremblement) ; les dégâts sont déjà appliqués par `vehicle`.
#[derive(Message, Debug, Clone, Copy)]
pub struct VehicleCrash {
    pub dv: f32,
}

/// Posé sur un véhicule conduit ; contient l'entité du conducteur (le joueur, plus tard l'IA).
#[derive(Component, Debug, Clone, Copy)]
pub struct DrivenBy(pub Entity);

/// Le joueur veut monter dans ce véhicule.
#[derive(Message, Debug, Clone, Copy)]
pub struct EnterVehicleRequest {
    pub vehicle: Entity,
}

/// Le joueur descend du véhicule qu'il conduit (la place libre est déjà vérifiée).
#[derive(Message, Debug, Clone, Copy)]
pub struct ExitVehicleRequest;

/// Voiture garée : volable, immobile tant que personne ne la pousse.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Parked;

/// Points de vie (P41) : le joueur et les piétons. À 0, ils tombent.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Health {
    pub hp: f32,
    pub max: f32,
}

impl Health {
    pub fn full(max: f32) -> Self {
        Self { hp: max, max }
    }

    /// Part de vie restante, de 0 à 1.
    pub fn fraction(&self) -> f32 {
        (self.hp / self.max).clamp(0.0, 1.0)
    }
}

/// Un coup reçu : à qui, combien, et dans quelle direction (plan `[x, z]`, unitaire) il pousse.
#[derive(Message, Debug, Clone, Copy)]
pub struct Damage {
    pub target: Entity,
    pub amount: f32,
    pub dir: Vec2,
}

/// Ce que fait le joueur à pied en dehors de la marche : écrit par `combat`, lu par `player`
/// pour jouer le bon clip d'animation.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    #[default]
    Free,
    PunchRight,
    PunchLeft,
    Kick,
    /// Arme brandie, à l'arrêt ou en marchant (P42).
    Aim,
    /// Un tir vient de partir.
    Shoot,
    /// Hors service : le joueur est à terre jusqu'à la réapparition.
    Down,
    /// Mis à terre par la police (pistolet électrique, plaquage) : il se relève ensuite.
    Stunned,
    /// Mains en l'air : il se rend, désarmé et immobile. Bouger annule.
    HandsUp,
    /// Menotté.
    Cuffed,
}

impl Pose {
    /// Le joueur ne peut plus ni marcher, ni frapper, ni tirer.
    pub fn incapacitated(self) -> bool {
        matches!(self, Self::Down | Self::Stunned | Self::Cuffed)
    }
}

#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct PlayerAction {
    pub pose: Pose,
    /// Le joueur vise (clic droit, arme équipée) : l'œil passe dans l'optique de l'arme.
    pub aiming: bool,
    /// Accroupi (C) : plus lent, plus bas, et à l'abri derrière une voiture.
    pub crouched: bool,
    /// L'arme tenue se porte à deux mains (pistolet-mitrailleur, fusil à pompe).
    pub two_handed: bool,
    /// Un agent le tient : part de sa vitesse qu'il perd, de 0 à 1.
    pub held: f32,
}

/// Modèle et peinture d'une voiture du catalogue : indices dans `SPECS` et dans la palette.
/// Sert à ranger la voiture au garage d'une planque et à la refaire apparaître à l'identique.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    pub spec: usize,
    pub paint: usize,
}

/// Voiture volée par le joueur (à livrer au garage, P15).
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Stolen;

/// Nature d'un crime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrimeKind {
    CarTheft,
    PoliceCollision,
    /// Voiture volée à son conducteur (P34).
    CarJack,
    /// Piéton renversé (P35).
    RunOver,
    /// Coup porté à quelqu'un, ou explosion (P41).
    Assault,
    /// Coup de feu tiré en pleine rue.
    Shooting,
    /// Passant tué d'un coup ou d'une balle.
    Murder,
    /// Agent blessé, puis agent tué.
    OfficerHit,
    OfficerDown,
}

/// Un crime vient d'être commis à `pos` ; `alarm` : une alarme s'est déclenchée.
#[derive(Message, Debug, Clone, Copy)]
pub struct CrimeCommitted {
    pub kind: CrimeKind,
    pub pos: Vec3,
    pub alarm: bool,
}

/// Le joueur vient d'être arrêté (après le fondu au noir) : chaque plugin remet sa part à zéro
/// (police supprimée, étoiles à 0, joueur à pied devant le commissariat, voiture volée supprimée).
#[derive(Message, Debug, Clone, Copy)]
pub struct PlayerBusted;

/// La police sort le joueur de la voiture qu'il conduit (`player` joue la descente).
#[derive(Message, Debug, Clone, Copy)]
pub struct PulledOut;

/// Hasard du jeu (alarmes…), graine tirée de l'horloge au lancement.
#[derive(Resource, Debug, Deref, DerefMut)]
pub struct GameRng(pub XorShift64);

impl GameRng {
    fn from_clock() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        Self(XorShift64::new(nanos))
    }
}

/// Voiture civile du trafic (P34), conduite par `traffic`. Disparaît quand on la vole.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Traffic;

/// Voiture (ou agent) de police.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Police;

/// Niveau de recherche du joueur (règles : `police::rules`).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct WantedLevel {
    /// 0 à 5 étoiles.
    pub stars: u8,
    /// Temps passé hors de vue de toute police (s) : fait baisser le niveau.
    pub seen_timer: f32,
    /// Gravité accumulée depuis la dernière étoile (points, voir `police::rules`) : les crimes et
    /// le temps passé en vue la font monter, une étoile de plus la remet à zéro.
    pub heat: f32,
    /// Temps depuis la dernière étoile gagnée (s) : deux étoiles ne s'enchaînent jamais.
    pub since_star: f32,
}

/// Argent du joueur (€). Persistant : sauvegardé avec la partie (P37).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
pub struct Money(pub u32);

/// Statistiques de la partie en cours (pas sauvegardées).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SessionScore {
    pub deliveries: u32,
    pub busts: u32,
    pub escapes: u32,
}

/// Une voiture volée vient d'être livrée au garage de recel ; `value` = prix touché (€).
#[derive(Message, Debug, Clone, Copy)]
pub struct CarDelivered {
    pub value: u32,
}

#[cfg(test)]
mod signal_tests {
    use super::*;

    #[test]
    fn time_of_day_wraps_and_a_day_lasts_24_minutes() {
        let mut t = TimeOfDay {
            hours: 23.9,
            ..default()
        };
        t.advance(12.0); // 12 s = 0,2 h
        assert!((t.hours - 0.1).abs() < 1e-3, "{}", t.hours);
        let mut day = TimeOfDay::default();
        let start = day.hours;
        for _ in 0..1440 {
            day.advance(1.0);
        }
        assert!((day.hours - start).abs() < 1e-2);
        day.speed = 0.0;
        day.advance(100.0);
        assert!((day.hours - start).abs() < 1e-2);
    }

    #[test]
    fn signal_cycle_is_exclusive_and_periodic() {
        let mut t = 0.0;
        while t < 3.0 * SIGNAL_PERIOD {
            let (a, b) = (signal_phase(t, 0), signal_phase(t, 1));
            assert!(
                !(a == SignalPhase::Green && b != SignalPhase::Red),
                "vert contre non-rouge à t = {t}"
            );
            assert!(!(b == SignalPhase::Green && a != SignalPhase::Red));
            assert_eq!(a, signal_phase(t + SIGNAL_PERIOD, 0));
            t += 0.25;
        }
        assert_eq!(signal_phase(0.0, 0), SignalPhase::Green);
        assert_eq!(signal_phase(SIGNAL_GREEN + 0.5, 0), SignalPhase::Orange);
        assert_eq!(
            signal_phase(SIGNAL_GREEN + SIGNAL_ORANGE + 0.5, 0),
            SignalPhase::Red
        );
        assert_eq!(signal_phase(SIGNAL_PERIOD / 2.0, 1), SignalPhase::Green);
    }
}
