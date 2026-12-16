//! Contrat partagé entre les plugins (voir `docs/PLAN.md` §6). N'évolue que par ajouts.

use avian3d::prelude::PhysicsLayer;
use bevy::prelude::*;
/// Générateur pseudo-aléatoire xorshift64 (défini dans `mapgen`, qui s'en sert pour le stationnement).
pub use mapgen::rng::XorShift64;
use mapgen::types::MapFile;

/// États de l'application : chargement, menu principal, partie, écran de fin.
#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppState {
    /// Chargement de `libourne.json`.
    #[default]
    Loading,
    /// Menu principal (P23) : la map est chargée, aucune session en cours.
    MainMenu,
    /// La map est prête, le jeu tourne. Chaque entrée dans cet état démarre une session.
    Playing,
    /// Chrono écoulé : écran de fin (Entrée relance une session).
    SessionEnd,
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

/// La map complète, telle que lue dans `assets/map/libourne.json`.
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
            .add_message::<CarDelivered>()
            .init_resource::<SessionClock>()
            .init_resource::<SessionScore>()
            .init_resource::<WantedLevel>()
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

/// Voiture volée par le joueur (à livrer au garage, P15).
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Stolen;

/// Nature d'un crime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrimeKind {
    CarTheft,
    PoliceCollision,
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

/// Voiture (ou agent) de police.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Police;

/// Niveau de recherche du joueur (règles : `police::rules`).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct WantedLevel {
    /// 0 à 3 étoiles.
    pub stars: u8,
    /// Temps passé hors de vue de toute police (s) : fait baisser le niveau.
    pub seen_timer: f32,
    /// Temps cumulé en vue d'une police pendant la recherche (s) : fait monter le niveau.
    pub escalate_timer: f32,
}

/// Temps restant de la session (s).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct SessionClock {
    pub remaining: f32,
}

/// Score de la session en cours.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SessionScore {
    /// Butin (€).
    pub loot: u32,
    pub deliveries: u32,
    pub busts: u32,
    pub escapes: u32,
}

/// Une voiture volée vient d'être livrée au garage de recel ; `value` = prix touché (€).
#[derive(Message, Debug, Clone, Copy)]
pub struct CarDelivered {
    pub value: u32,
}
