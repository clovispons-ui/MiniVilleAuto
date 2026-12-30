//! Avions et hélicoptères : ils attendent à leur place, le joueur monte (E), pilote, se pose ou
//! s'écrase. Les règles de vol sont dans `flight` ; ici, le lien avec Bevy et la physique.
//!
//! Un appareil est un corps **cinématique** : c'est nous qui donnons sa vitesse, avian le déplace
//! et il pousse les voitures. Les murs et les toits passent par `Airspace`, pas par des collisions.

use avian3d::prelude::*;
use bevy::audio::Volume;
use bevy::prelude::*;
use std::f32::consts::PI;

use mapgen::airfield::{self as plan, AirfieldProfile};

use super::cabin::{self, Step};
use super::flight::{Contact, Flight, Obstacles, Perf, Stick, turn_back};
use super::levels;
use super::models::{self, Airframe, Rgb};
use super::site::Solid;
use super::{Paints, profile};
use crate::audio::AudioSettings;
use crate::combat::LifeCinematic;
use crate::combat::guns::Rockets;
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, DrivenBy, EnterVehicleRequest, GameLayer, GameSet,
    MapData, Pause, Player, PlayerMode, PulledOut, Traffic, Vehicle, VehicleHealth,
};
use crate::input::offers::PRIORITY_CRAFT;
use crate::input::{Action, Axes, LastDevice, Offers, feedback::Notice};
use crate::interior::{InTown, InteractSet, Prompt};
use crate::map::to_mesh;
use crate::player::rig::Humanoid;
use crate::player::skydive::{self, Skydive};
use crate::player::{HEIGHT, Occupied, StepOut, nearest_enterable};
use crate::vehicle::fleet::DriverSeat;

/// Sous cette vitesse (m/s), au sol, on peut descendre.
const EXIT_SPEED: f32 = 2.0;
/// Sauter en vol : à quelle distance sous l'appareil (m), et part de sa vitesse gardée.
const JUMP_UNDER: f32 = 3.5;
const JUMP_CARRY: f32 = 0.6;
/// Un choc au sol sous cette vitesse arrête l'appareil au lieu de le détruire.
const BUMP_SPEED: f32 = 7.0;
/// Vitesse (m/s) à laquelle il s'écarte alors du mur.
const RECOIL_SPEED: f32 = 1.2;
/// Au-dessus de cette hauteur (m), la police ne peut ni l'arrêter ni le toucher facilement.
pub(crate) const OUT_OF_REACH: f32 = 3.0;
/// Une épave disparaît après ce temps (s) ; une place vide se regarnit loin du joueur (m).
const WRECK_SECS: f32 = 30.0;
const RESTOCK_EVERY: f32 = 5.0;
const RESTOCK_DIST: f32 = 260.0;
const STAND_RADIUS: f32 = 30.0;
/// Roquettes : délai entre deux tirs (s) et vitesse ajoutée à celle de l'appareil (m/s).
const ROCKET_EVERY: f32 = 0.45;
const ROCKET_SPEED: f32 = 90.0;
const ENGINE_VOLUME: f32 = 0.55;
/// Vitesse des hélices et rotors à plein régime (rad/s) : assez lent pour rester lisible.
const SPIN: f32 = 26.0;

const RED: Rgb = [0.55, 0.05, 0.04];
const BLUE: Rgb = [0.05, 0.13, 0.42];
const GOLD: Rgb = [0.45, 0.30, 0.06];

/// Type d'appareil pilotable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Craft {
    Prop,
    Business,
    Fighter,
    Heli,
    ArmyHeli,
    /// Avion de ligne aux couleurs de la compagnie `n` du profil ; on y monte par la passerelle.
    Airliner(u8),
}

impl Craft {
    fn perf(self) -> Perf {
        let plane = Perf {
            hovers: false,
            max_speed: 62.0,
            stall: 24.0,
            accel: 6.5,
            brake: 7.0,
            max_pitch: 0.42,
            max_roll: 0.85,
            agility: 2.6,
            turn: 0.62,
            lift: 0.0,
        };
        let heli = Perf {
            hovers: true,
            max_speed: 48.0,
            stall: 0.0,
            accel: 11.0,
            brake: 11.0,
            max_pitch: 0.42,
            max_roll: 0.45,
            agility: 3.0,
            turn: 1.15,
            lift: 10.0,
        };
        match self {
            Craft::Prop => plane,
            Craft::Business => Perf {
                max_speed: 92.0,
                stall: 34.0,
                accel: 9.0,
                turn: 0.5,
                ..plane
            },
            Craft::Fighter => Perf {
                max_speed: 135.0,
                stall: 42.0,
                accel: 18.0,
                brake: 16.0,
                max_pitch: 0.75,
                max_roll: 1.25,
                agility: 3.4,
                turn: 0.72,
                ..plane
            },
            Craft::Heli => heli,
            Craft::ArmyHeli => Perf {
                max_speed: 58.0,
                accel: 14.0,
                lift: 12.0,
                ..heli
            },
            // Lourd et lent à réagir : long à lancer, large en virage.
            Craft::Airliner(_) => Perf {
                max_speed: 82.0,
                stall: 36.0,
                accel: 4.2,
                brake: 4.5,
                max_pitch: 0.3,
                max_roll: 0.5,
                agility: 1.3,
                turn: 0.32,
                ..plane
            },
        }
    }

    fn frame(self) -> Airframe {
        match self {
            Craft::Prop => models::prop_plane(RED),
            Craft::Business => models::business_jet(GOLD),
            Craft::Fighter => models::fighter(),
            Craft::Heli => models::helicopter(false, BLUE),
            Craft::ArmyHeli => models::helicopter(true, BLUE),
            Craft::Airliner(n) => {
                let tail = profile()
                    .and_then(|p| {
                        p.names
                            .airlines
                            .get(n as usize % p.names.airlines.len().max(1))
                    })
                    .map_or(BLUE, |a| a.1);
                models::airliner(tail)
            }
        }
    }

    fn name(self) -> &'static str {
        match self {
            Craft::Prop => "Avion léger",
            Craft::Business => "Jet d'affaires",
            Craft::Fighter => "Avion de chasse",
            Craft::Heli => "Hélicoptère",
            Craft::ArmyHeli => "Hélicoptère d'attaque",
            Craft::Airliner(_) => "Avion de ligne",
        }
    }

    /// Demi-dimensions du fuselage (largeur, hauteur, longueur) et demi-envergure.
    fn size(self) -> (Vec3, f32) {
        match self {
            Craft::Prop => (Vec3::new(0.7, 1.2, 4.0), 5.3),
            Craft::Business => (Vec3::new(1.0, 1.5, 7.3), 6.8),
            Craft::Fighter => (Vec3::new(1.2, 1.4, 7.2), 4.8),
            Craft::Heli | Craft::ArmyHeli => (Vec3::new(1.2, 1.5, 4.2), 3.0),
            // Le fuselage monte jusqu'à 6 m : la boîte couvre le bas, jusqu'au seuil des portes.
            Craft::Airliner(_) => (Vec3::new(2.0, 2.4, 18.4), 17.5),
        }
    }

    /// Bassin du pilote, et hauteur de cabine au-dessus.
    fn seat(self) -> DriverSeat {
        let (hip, roof) = match self {
            Craft::Prop => (Vec3::new(-0.25, 1.35, -0.55), 0.85),
            Craft::Business => (Vec3::new(-0.35, 1.75, -4.6), 0.95),
            Craft::Fighter => (Vec3::new(0.0, 2.0, -3.4), 0.9),
            Craft::Heli | Craft::ArmyHeli => (Vec3::new(-0.45, 1.45, -1.7), 1.0),
            Craft::Airliner(_) => (Vec3::new(-0.5, 3.75, -15.2), 1.0),
        };
        DriverSeat { hip, roof }
    }

    /// Recul de la caméra (m).
    pub(crate) fn camera(self) -> f32 {
        match self {
            Craft::Prop | Craft::Heli | Craft::ArmyHeli => 14.0,
            Craft::Business | Craft::Fighter => 19.0,
            Craft::Airliner(_) => 38.0,
        }
    }

    fn military(self) -> bool {
        matches!(self, Craft::Fighter | Craft::ArmyHeli)
    }

    /// Hauteur du son du moteur, à l'arrêt.
    fn pitch(self) -> f32 {
        match self {
            Craft::Prop => 1.0,
            Craft::Heli | Craft::ArmyHeli => 0.62,
            Craft::Business | Craft::Fighter => 1.9,
            Craft::Airliner(_) => 1.45,
        }
    }
}

/// Un appareil pilotable. Ce n'est pas un `Vehicle` : ni recel, ni garage, ni conduite de voiture.
#[derive(Component)]
pub(crate) struct Aircraft {
    pub(crate) craft: Craft,
    flight: Flight,
    reload: f32,
    /// Aile d'où part la prochaine roquette (-1 ou 1).
    side: f32,
    /// Temps depuis sa destruction.
    wreck: Option<f32>,
    /// Le joueur l'a déjà volé : y remonter n'est pas un nouveau vol.
    stolen: bool,
    /// Contre un mur, à petite vitesse : le sens du recul, gardé tant que le contact dure.
    recoil: Option<f32>,
}

/// Pièce qui tourne avec le moteur.
#[derive(Component)]
struct Spinning(Vec3);

#[derive(Component)]
struct EngineSound;

/// Panneau de vol du HUD.
#[derive(Component)]
struct FlightPanel;

/// Une place de stationnement : quel appareil, où, tourné vers où.
struct Stand {
    craft: Craft,
    at: Vec2,
    yaw: f32,
    holds: Option<Entity>,
}

#[derive(Resource, Default)]
struct Stands(Vec<Stand>, f32);

/// Ce qui vole doit éviter ça, et ne pas aller trop loin.
#[derive(Resource)]
pub(crate) struct Airspace {
    obstacles: Obstacles,
    home: Vec2,
    half: Vec2,
}

impl Airspace {
    pub(super) fn new(map: &MapData, profile: &AirfieldProfile, solids: &[Solid]) -> Self {
        let area = map.play_extent();
        let (lo, hi) = (Vec2::from(area.min), Vec2::from(area.max));
        let mut all: Vec<Solid> = solids.to_vec();
        for m in &crate::city::profile().monuments {
            let foot = Vec3::new(m.at[0], 0.0, m.at[1]);
            for w in m.parts.iter().flat_map(|p| p.windows(2)) {
                let mid = (Vec3::new(w[0][0], w[0][1], w[0][2])
                    + Vec3::new(w[1][0], w[1][1], w[1][2]))
                    / 2.0;
                let r = (w[0][3] + w[1][3]) / 2.0;
                let h = (w[1][1] - w[0][1]).abs() / 2.0;
                let turn = Quat::from_rotation_y(m.yaw_deg.to_radians());
                let (c, half) = (foot + turn * mid, Vec3::new(r, h, r));
                all.push(Solid {
                    min: c - half,
                    max: c + half,
                });
            }
        }
        debug_assert!(profile.zone().min[0] >= lo.x);
        Self {
            obstacles: Obstacles::new(map, &all),
            home: (lo + hi) / 2.0,
            half: (hi - lo) / 2.0,
        }
    }

    /// En allant à `way` (m/s) depuis `p`, entre-t-il dans un toit ou un mur ?
    pub(crate) fn wall(&self, p: Vec3, way: Vec2, dt: f32) -> bool {
        self.obstacles.wall(p, way, dt)
    }

    /// Hauteur du toit ou du sol sous ce point.
    pub(crate) fn floor(&self, p: Vec3) -> f32 {
        self.obstacles.floor(p)
    }

    /// Ce point est-il dans un bâtiment ou un obstacle ?
    pub(crate) fn inside(&self, p: Vec3) -> bool {
        self.obstacles.inside(p)
    }
}

/// Place numéro `n` dans le monde (scénarios de mise au point).
pub(crate) fn stand(n: usize) -> Option<Vec2> {
    let &(_, u, v, _) = STANDS.get(n)?;
    profile().map(|p| p.at([u, v]).into())
}

impl Aircraft {
    pub(crate) fn hovers(&self) -> bool {
        self.craft.perf().hovers
    }

    /// Il tire des roquettes (Tir) : chasseur et hélicoptère d'attaque.
    pub(crate) fn armed(&self) -> bool {
        self.craft.military()
    }

    /// Posé et arrêté.
    pub(super) fn at_rest(&self, tf: &Transform) -> bool {
        self.wreck.is_none()
            && !self.flight.airborne
            && self.flight.speed.abs() < 0.2
            && tf.translation.y < 0.6
    }

    /// Tourne l'appareil au sol (scénarios : alignement en bout de piste).
    pub(crate) fn face(&mut self, yaw: f32) {
        self.flight.yaw = yaw;
    }

    /// Déjà en vol, à pleine vitesse, vers `yaw` (scénarios).
    pub(crate) fn in_flight(&mut self, yaw: f32) {
        self.flight = Flight {
            yaw,
            speed: self.craft.perf().max_speed,
            spool: 1.0,
            airborne: true,
            ..Default::default()
        };
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Offers>()
        .init_resource::<Stands>()
        .add_systems(OnEnter(AppState::Playing), (stock_stands, spawn_panel))
        .add_systems(
            Update,
            (board, use_door, leave)
                .chain()
                .in_set(GameSet::Input)
                .in_set(crate::player::BoardSet)
                .after(InteractSet)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (shoot, spin, clear_wrecks, restock)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (show_panel, engine_sound).run_if(in_state(AppState::Playing)),
        )
        .add_systems(FixedUpdate, pilot.run_if(in_state(AppState::Playing)));
}

/// Les places, en mètres du plan : `(appareil, u, v, cap)` ; cap 0 regarde au nord (la piste).
const STANDS: [(Craft, f32, f32, f32); 14] = [
    (Craft::Prop, 1122.0, 398.0, 0.0),
    (Craft::Prop, 1174.0, 398.0, 0.0),
    (Craft::Business, 1278.0, 394.0, 0.0),
    (Craft::Business, 1240.0, 330.0, 0.6),
    (Craft::Heli, 1130.0, 340.0, 0.0),
    (Craft::Heli, 660.0, 360.0, -0.8),
    (Craft::Fighter, 73.0, 346.0, 0.0),
    (Craft::Fighter, 145.0, 346.0, 0.0),
    (Craft::ArmyHeli, 410.0, 318.0, 0.0),
    (Craft::ArmyHeli, 460.0, 318.0, 0.0),
    (Craft::ArmyHeli, 510.0, 318.0, 0.0),
    // Avions de ligne aux portes 1, 2 et 4, nez vers l'aérogare (la porte 3 reste aux arrivées).
    (
        Craft::Airliner(0),
        plan::GATES[0],
        plan::GATE_NOSE_V - 18.4,
        PI,
    ),
    (
        Craft::Airliner(1),
        plan::GATES[1],
        plan::GATE_NOSE_V - 18.4,
        PI,
    ),
    (
        Craft::Airliner(3),
        plan::GATES[3],
        plan::GATE_NOSE_V - 18.4,
        PI,
    ),
];

/// Une nouvelle partie : toutes les places sont vides, `restock` les remplit.
fn stock_stands(mut stands: ResMut<Stands>) {
    let Some(p) = profile() else { return };
    stands.0 = STANDS
        .iter()
        .map(|&(craft, u, v, yaw)| Stand {
            craft,
            at: p.at([u, v]).into(),
            yaw,
            holds: None,
        })
        .collect();
    stands.1 = 0.0;
}

/// Remet un appareil sur chaque place libre, loin des yeux du joueur (tous, au début).
fn restock(
    mut commands: Commands,
    time: Res<Time>,
    mut stands: ResMut<Stands>,
    paints: Option<Res<Paints>>,
    mut meshes: ResMut<Assets<Mesh>>,
    parked: Query<(&Transform, &Aircraft, Has<DrivenBy>)>,
    town: InTown,
    mut cache: Local<Vec<(Craft, FrameMeshes)>>,
) {
    let (Some(paints), Some(me)) = (paints, town.pos()) else {
        return;
    };
    let first = stands.1 == 0.0;
    stands.1 -= time.delta_secs();
    if !first && stands.1 > 0.0 {
        return;
    }
    stands.1 = RESTOCK_EVERY;
    for stand in &mut stands.0 {
        // Occupée tant que son appareil est là, entier.
        let old = stand.holds.and_then(|e| Some((e, parked.get(e).ok()?)));
        let here = old.is_some_and(|(_, (tf, a, _))| {
            a.wreck.is_none() && tf.translation.xz().distance(stand.at) < STAND_RADIUS
        });
        let busy = parked
            .iter()
            .any(|(tf, ..)| tf.translation.xz().distance(stand.at) < 12.0);
        if here || busy || (!first && me.distance(stand.at) < RESTOCK_DIST) {
            continue;
        }
        // L'appareil parti d'ici existe encore : il s'en va d'abord, si personne ne le voit.
        if let Some((e, (tf, _, driven))) = old {
            if driven || tf.translation.xz().distance(me) < RESTOCK_DIST {
                continue;
            }
            commands.entity(e).despawn();
        }
        if !cache.iter().any(|(c, _)| *c == stand.craft) {
            cache.push((stand.craft, FrameMeshes::new(stand.craft, &mut meshes)));
        }
        let Some((_, frame)) = cache.iter().find(|(c, _)| *c == stand.craft) else {
            continue;
        };
        let pos = Vec3::new(stand.at.x, 0.0, stand.at.y);
        stand.holds = Some(spawn(
            &mut commands,
            frame,
            &paints,
            stand.craft,
            pos,
            stand.yaw,
        ));
    }
}

/// Maillages d'un type d'appareil, partagés par tous ses exemplaires.
struct FrameMeshes {
    body: Handle<Mesh>,
    spinners: Vec<(Handle<Mesh>, Vec3, Vec3)>,
}

impl FrameMeshes {
    fn new(craft: Craft, meshes: &mut Assets<Mesh>) -> Self {
        let frame = craft.frame();
        Self {
            body: meshes.add(to_mesh(frame.body)),
            spinners: frame
                .spinners
                .into_iter()
                .map(|s| (meshes.add(to_mesh(s.mesh)), s.hub, s.axis))
                .collect(),
        }
    }
}

fn spawn(
    commands: &mut Commands,
    frame: &FrameMeshes,
    paints: &Paints,
    craft: Craft,
    pos: Vec3,
    yaw: f32,
) -> Entity {
    let (half, _) = craft.size();
    let flight = Flight {
        yaw,
        ..Flight::default()
    };
    commands
        .spawn((
            Name::new(craft.name()),
            Aircraft {
                craft,
                flight,
                reload: 0.0,
                side: 1.0,
                wreck: None,
                stolen: false,
                recoil: None,
            },
            VehicleHealth::default(),
            craft.seat(),
            RigidBody::Kinematic,
            Collider::compound(vec![(
                Vec3::Y * (half.y + 0.4),
                Quat::IDENTITY,
                Collider::cuboid(half.x * 2.0, half.y * 2.0, half.z * 2.0),
            )]),
            CollisionLayers::new(
                GameLayer::Vehicle,
                [GameLayer::Vehicle, GameLayer::Player, GameLayer::Police],
            ),
            LinearVelocity::ZERO,
            TransformInterpolation,
            Transform::from_translation(pos).with_rotation(flight.rotation()),
            Visibility::Inherited,
            DespawnOnExit(AppState::Playing),
        ))
        .with_children(|parent| {
            parent.spawn((
                Mesh3d(frame.body.clone()),
                MeshMaterial3d(paints.glossy.clone()),
            ));
            for (mesh, hub, axis) in &frame.spinners {
                parent.spawn((
                    Spinning(*axis),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(paints.matte.clone()),
                    Transform::from_translation(*hub),
                ));
            }
        })
        .id()
}

/// L'appareil que le joueur peut prendre d'ici, s'il y en a un. `me` : ses pieds.
fn within_reach<'a>(
    me: Vec3,
    all: impl Iterator<Item = (Entity, &'a Transform, &'a Aircraft, &'a VehicleHealth)>,
) -> Option<Entity> {
    all.filter(|(_, _, a, hp)| hp.hp > 0.0 && a.wreck.is_none())
        .filter_map(|(e, tf, a, _)| {
            if let Craft::Airliner(_) = a.craft {
                // Avion de ligne : on y monte à pied, et c'est au poste de pilotage qu'on agit.
                let feet = me;
                let helm = matches!(cabin::step_at(tf, feet, false), Some(Step::Fly));
                return helm.then_some((e, 0.0));
            }
            // Distance au fuselage, pas au centre : on monte aussi par l'arrière d'un jet.
            let (half, _) = a.craft.size();
            let local = tf.rotation.inverse() * (me - tf.translation);
            let gap = (Vec2::new(local.x, local.z).abs() - Vec2::new(half.x, half.z))
                .max(Vec2::ZERO)
                .length();
            (gap < 2.6 && local.y.abs() < 3.0).then_some((e, gap))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(e, _)| e)
}

/// Porte avant d'un avion de ligne, dans le monde.
fn door_of(tf: &Transform) -> Vec3 {
    tf.translation + tf.rotation * levels::AIRLINER_DOOR
}

/// La porte d'embarquement contre laquelle cet avion de ligne est garé, s'il y en a une.
pub(super) fn docked(tf: &Transform) -> Option<usize> {
    let p = profile()?;
    let door = door_of(tf).xz();
    (0..plan::GATES.len()).find(|&i| Vec2::from(p.at(levels::door(i))).distance(door) < 1.0)
}

/// Ce que `nearest_enterable` regarde d'une voiture.
type Enterable = (
    Entity,
    &'static Transform,
    &'static LinearVelocity,
    Has<Traffic>,
    Option<&'static VehicleHealth>,
);

/// E à pied, près d'un appareil : on monte directement au poste de pilotage. Tant qu'un appareil
/// est à portée, la manette téléphone montre le bouton « Monter · … ».
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn board(
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    hands: Occupied,
    player: Single<&Transform, With<Player>>,
    mut aircraft: Query<(Entity, &Transform, &mut Aircraft, &VehicleHealth), Without<Player>>,
    cars: Query<
        Enterable,
        (
            With<Vehicle>,
            Without<Player>,
            Without<crate::traffic::Broken>,
        ),
    >,
    device: Res<LastDevice>,
    (mut offers, mut prompt): (ResMut<Offers>, ResMut<Prompt>),
    mut enter: MessageWriter<EnterVehicleRequest>,
    mut crimes: MessageWriter<CrimeCommitted>,
    mut notices: MessageWriter<Notice>,
) {
    if *mode.get() != PlayerMode::OnFoot || hands.busy() {
        return;
    }
    let feet = player.translation - Vec3::Y * (HEIGHT / 2.0);
    // Une voiture où monter garde la touche E (pas depuis l'étage ou la cabine, au-dessus d'elle).
    if feet.y < levels::UPPER && nearest_enterable(player.translation, cars.iter()).is_some() {
        return;
    }
    let Some(vehicle) = within_reach(feet, aircraft.iter()) else {
        return;
    };
    if let Ok((_, _, a, _)) = aircraft.get(vehicle) {
        let (label, text) = if let Craft::Airliner(_) = a.craft {
            let label = "Prendre les commandes".to_owned();
            (label, "E : prendre les commandes".to_owned())
        } else {
            let name = a.craft.name();
            (format!("Monter · {name}"), format!("E : monter · {name}"))
        };
        offers.offer(Action::Interact, PRIORITY_CRAFT, label);
        prompt.invite(&text);
    }
    if !keys.just_pressed(Action::Interact) {
        return;
    }
    enter.write(EnterVehicleRequest { vehicle });
    let Ok((_, _, mut a, _)) = aircraft.get_mut(vehicle) else {
        return;
    };
    if !std::mem::replace(&mut a.stolen, true) {
        crimes.write(CrimeCommitted {
            kind: CrimeKind::CarTheft,
            pos: player.translation,
            alarm: true,
        });
    }
    notices.write(Notice(controls(a.craft, *device).to_owned()));
}

/// Avion de ligne posé loin d'une passerelle : E à la porte pour monter du sol, ou en descendre.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn use_door(
    mut keys: ResMut<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    hands: Occupied,
    map: Res<MapData>,
    aircraft: Query<(&Transform, &Aircraft, &VehicleHealth, Has<DrivenBy>), Without<Player>>,
    // Lire les collisions et déplacer le joueur touchent les mêmes composants : à tour de rôle.
    mut physics: ParamSet<(
        SpatialQuery,
        Single<(&mut Transform, &mut Position), With<Player>>,
    )>,
    mut offers: ResMut<Offers>,
    mut prompt: ResMut<Prompt>,
    mut notices: MessageWriter<Notice>,
) {
    if *mode.get() != PlayerMode::OnFoot || hands.busy() {
        return;
    }
    let feet = physics.p1().0.translation - Vec3::Y * (HEIGHT / 2.0);
    let step = aircraft
        .iter()
        .filter(|(tf, a, hp, driven)| cabin::boardable(tf, a, hp, *driven))
        .find_map(|(tf, ..)| cabin::step_at(tf, feet, docked(tf).is_some()));
    let (label, to) = match step {
        Some(Step::ClimbIn(to)) => ("Monter à bord", to),
        Some(Step::ClimbOut(to)) => ("Descendre de l'avion", to),
        _ => return,
    };
    offers.offer(Action::Interact, PRIORITY_CRAFT, label);
    prompt.invite(if matches!(step, Some(Step::ClimbIn(_))) {
        "E : monter à bord"
    } else {
        "E : descendre de l'avion"
    });
    if !keys.just_pressed(Action::Interact) {
        return;
    }
    keys.clear_just_pressed(Action::Interact);
    // Posé dans un champ ou contre un mur : on reste à bord, l'avion peut redécoller.
    if matches!(step, Some(Step::ClimbOut(_))) && !free_ground(&physics.p0(), &map, to, None) {
        notices.write(Notice("PAS DE PLACE POUR DESCENDRE ICI".into()));
        return;
    }
    let mut player = physics.p1();
    player.0.translation = to;
    player.1.0 = to;
}

/// Le joueur (centre en `at`) tient là : dans la zone jouable, hors des murs et des véhicules.
fn free_ground(spatial: &SpatialQuery, map: &MapData, at: Vec3, except: Option<Entity>) -> bool {
    let filter = SpatialQueryFilter::from_mask([
        GameLayer::Building,
        GameLayer::Vehicle,
        GameLayer::Police,
        GameLayer::Prop,
    ])
    .with_excluded_entities(except);
    let capsule = Collider::capsule(0.35, HEIGHT - 0.7);
    crate::map::is_playable(map, [at.x, at.z], 0.8)
        && spatial
            .shape_intersections(&capsule, at, Quat::IDENTITY, &filter)
            .is_empty()
}

/// Rappel des commandes, affiché en montant.
fn controls(craft: Craft, device: LastDevice) -> &'static str {
    let hovers = craft.perf().hovers;
    if let Craft::Airliner(_) = craft {
        // Garé nez contre l'aérogare : il faut d'abord reculer.
        return match device {
            LastDevice::Keyboard => {
                "À L'ARRÊT, FREINER POUR RECULER\nAVANCER POUR ACCÉLÉRER · ESPACE DÉCOLLER"
            }
            LastDevice::Gamepad => {
                "À L'ARRÊT, LT POUR RECULER\nRT ACCÉLÉRER · STICK EN ARRIÈRE DÉCOLLER"
            }
        };
    }
    match (device, hovers) {
        (LastDevice::Keyboard, true) => "ESPACE MONTER · MAJ DESCENDRE",
        (LastDevice::Keyboard, false) => "AVANCER POUR ACCÉLÉRER · ESPACE DÉCOLLER",
        (LastDevice::Gamepad, true) => "RT MONTER · LT DESCENDRE",
        (LastDevice::Gamepad, false) => "RT ACCÉLÉRER · STICK EN ARRIÈRE DÉCOLLER",
    }
}

/// E aux commandes (ou la police qui le sort) : descendre, au sol et à l'arrêt seulement.
fn leave(
    mut commands: Commands,
    keys: Res<ButtonInput<Action>>,
    (map, airspace): (Res<MapData>, Option<Res<Airspace>>),
    mut dive: ResMut<Skydive>,
    mut pulled: MessageReader<PulledOut>,
    mut aircraft: Query<
        (
            Entity,
            &Transform,
            &mut Aircraft,
            &LinearVelocity,
            &DrivenBy,
        ),
        Without<Player>,
    >,
    player: Single<Entity, With<Player>>,
    // Lire les collisions et déplacer le joueur touchent les mêmes composants : à tour de rôle.
    mut physics: ParamSet<(SpatialQuery, StepOut)>,
    mut notices: MessageWriter<Notice>,
    mut boarded: Local<Option<Entity>>,
) {
    let forced = pulled.read().count() > 0;
    let me = *player;
    let Some((e, tf, mut a, vel, _)) = aircraft.iter_mut().find(|(.., d)| d.0 == me) else {
        *boarded = None;
        return;
    };
    // L'appui qui vient de le faire monter ne le fait pas redescendre.
    if boarded.replace(e) != Some(e) && !forced {
        return;
    }
    if !(forced || keys.just_pressed(Action::Interact)) {
        return;
    }
    let floor = airspace.map_or(0.0, |s| s.floor(tf.translation));
    // En vol, assez haut : il saute, avec un parachute.
    if !forced && a.flight.airborne && tf.translation.y - floor > skydive::MIN_JUMP {
        commands.entity(e).remove::<DrivenBy>();
        physics
            .p1()
            .to(&mut commands, tf.translation - Vec3::Y * JUMP_UNDER);
        *dive = Skydive::leap(vel.0 * JUMP_CARRY, tf.translation.y - floor);
        notices.write(Notice("ESPACE : OUVRIR LE PARACHUTE".into()));
        return;
    }
    let grounded = !a.flight.airborne && tf.translation.y < 0.6;
    // Un hélicoptère se pose aussi sur un toit : on en descend, et on peut sauter du bord.
    let roof = !a.flight.airborne && floor > 1.0 && (tf.translation.y - floor).abs() < 0.6;
    // La cabine d'un avion de ligne n'a de plancher qu'à l'arrêt complet.
    let stopped = match a.craft {
        Craft::Airliner(_) => a.wreck.is_some() || a.at_rest(tf),
        _ => vel.length() <= EXIT_SPEED,
    };
    if !forced && !((grounded || roof) && stopped) {
        let what = if grounded || roof {
            "ARRÊTE-TOI POUR DESCENDRE"
        } else {
            "MONTE PLUS HAUT POUR SAUTER, OU POSE-TOI"
        };
        notices.write(Notice(what.into()));
        return;
    }
    // Avion de ligne : on se lève du siège, et on se retrouve dans l'entrée de la cabine.
    if matches!(a.craft, Craft::Airliner(_)) && a.wreck.is_none() {
        commands.entity(e).remove::<DrivenBy>();
        a.flight.speed = 0.0;
        physics.p1().to(&mut commands, cabin::vestibule(tf));
        return;
    }
    if roof {
        commands.entity(e).remove::<DrivenBy>();
        physics
            .p1()
            .to(&mut commands, tf.translation.with_y(floor + HEIGHT / 2.0));
        *dive = Skydive::Roof(floor);
        return;
    }
    let (half, _) = a.craft.size();
    let flat = Quat::from_rotation_y(a.flight.yaw);
    let spatial = physics.p0();
    let spot = [
        Vec3::new(-half.x - 1.0, 0.0, -half.z * 0.4),
        Vec3::new(half.x + 1.0, 0.0, -half.z * 0.4),
        Vec3::new(0.0, 0.0, -half.z - 1.4),
        Vec3::new(0.0, 0.0, half.z + 1.4),
    ]
    .map(|p| (tf.translation + flat * p).with_y(HEIGHT / 2.0))
    .into_iter()
    .find(|p| free_ground(&spatial, &map, *p, Some(e)));
    let Some(spot) = spot.or(forced.then_some(tf.translation.with_y(HEIGHT / 2.0))) else {
        notices.write(Notice("PAS DE PLACE POUR DESCENDRE ICI".into()));
        return;
    };
    commands.entity(e).remove::<DrivenBy>();
    physics.p1().to(&mut commands, spot);
}

/// Ce que demande le joueur, selon l'appareil et la manette ou le clavier.
fn read_stick(hovers: bool, axes: &Axes, keys: &ButtonInput<Action>, device: LastDevice) -> Stick {
    let held = |a: Action| f32::from(u8::from(keys.pressed(a)));
    let gas = axes.throttle - axes.brake;
    match (device, hovers) {
        (LastDevice::Keyboard, _) => Stick {
            throttle: gas,
            turn: axes.steer,
            climb: held(Action::Handbrake).max(held(Action::Jump)) - held(Action::Sprint),
        },
        // Manette, hélicoptère : gâchettes pour monter et descendre, stick pour avancer.
        (LastDevice::Gamepad, true) => Stick {
            throttle: axes.movement.y,
            turn: axes.steer,
            climb: gas,
        },
        // Avion : gâchettes pour les gaz, stick tiré vers soi pour cabrer.
        (LastDevice::Gamepad, false) => Stick {
            throttle: gas,
            turn: axes.steer,
            climb: -axes.movement.y,
        },
    }
}

type Flown = (
    &'static mut Aircraft,
    &'static Position,
    &'static mut Rotation,
    &'static mut LinearVelocity,
    &'static mut VehicleHealth,
    Option<&'static DrivenBy>,
);

/// Un pas de vol pour chaque appareil : ordres, vitesse, obstacles, sol. Un choc le détruit, et
/// son pilote avec.
fn pilot(
    time: Res<Time>,
    axes: Res<Axes>,
    keys: Res<ButtonInput<Action>>,
    device: Res<LastDevice>,
    airspace: Option<Res<Airspace>>,
    mut aircraft: Query<Flown>,
    mut damage: MessageWriter<Damage>,
) {
    let Some(airspace) = airspace else { return };
    let dt = time.delta_secs();
    for (mut a, pos, mut rot, mut vel, mut hp, driver) in &mut aircraft {
        // Tant que l'hélice tourne encore, elle ralentit : c'est un pas de vol qui le fait.
        let idle = driver.is_none()
            && !a.flight.airborne
            && a.flight.speed.abs() < 0.01
            && a.flight.spool <= 0.0;
        if idle && vel.0 == Vec3::ZERO {
            continue; // garé : rien à calculer
        }
        let perf = a.craft.perf();
        let p = pos.0;
        let floor = airspace.obstacles.floor(p);
        let altitude = p.y - floor;
        if hp.hp <= 0.0 {
            // Épave : elle tombe et reste là.
            let fall = if altitude > 0.05 {
                vel.0.y - 9.8 * dt
            } else {
                0.0
            };
            let slow = if altitude > 0.05 {
                1.0
            } else {
                (1.0 - 4.0 * dt).max(0.0)
            };
            vel.0 = Vec3::new(vel.0.x * slow, fall.max(-p.y / dt), vel.0.z * slow);
            if vel.0.length() < 0.2 {
                vel.0 = Vec3::ZERO;
            }
            a.flight.speed = 0.0;
            a.flight.airborne = altitude > 0.05;
            if let (Some(d), false) = (driver, altitude > 0.05) {
                damage.write(lethal(d.0));
            }
            continue;
        }
        let mut stick = driver.map_or_else(Stick::default, |_| {
            read_stick(perf.hovers, &axes, &keys, *device)
        });
        if a.flight.airborne
            && let Some(turn) = turn_back(p.xz(), a.flight.yaw, airspace.home, airspace.half)
        {
            stick.turn = turn;
            stick.throttle = stick.throttle.max(0.4);
        }
        let v = a
            .flight
            .step(&perf, stick, (altitude, p.y), driver.is_some(), dt);
        rot.0 = a.flight.rotation();
        let contact = a.flight.touch(&perf, altitude, v.y);
        // Points de contact du fuselage et des ailes.
        let (half, span) = a.craft.size();
        let hit = [
            Vec3::new(0.0, half.y, -half.z),
            Vec3::new(0.0, half.y, half.z),
            Vec3::new(-span, half.y, 0.5),
            Vec3::new(span, half.y, 0.5),
            Vec3::new(0.0, 0.8, 0.0),
            Vec3::new(0.0, half.y, -half.z) + Vec3::NEG_Z * a.flight.speed.max(0.0) * dt,
        ]
        .iter()
        .any(|q| airspace.obstacles.inside(p + rot.0 * *q));
        let mut v = v;
        let mut crashed = contact == Contact::Crashed;
        if hit {
            if v.length() > BUMP_SPEED {
                crashed = true;
            } else {
                // Il recule, et du même côté tant que ça touche : sinon il oscillerait dans le mur.
                let speed = a.flight.speed;
                let back = *a.recoil.get_or_insert(-speed.signum());
                a.flight.speed = back * RECOIL_SPEED;
                let along = Quat::from_rotation_y(a.flight.yaw) * Vec3::NEG_Z;
                v = (along * a.flight.speed).with_y(v.y);
            }
        } else {
            a.recoil = None;
        }
        if !a.flight.airborne {
            // Posé : la vitesse verticale le ramène exactement sur le sol au pas suivant.
            v.y = (floor - p.y) / dt;
        } else {
            v.y = v.y.max((floor - p.y - 0.01) / dt);
        }
        vel.0 = v;
        if crashed {
            hp.hp = 0.0; // `vehicle::explosion` fait le reste
            if let Some(d) = driver {
                damage.write(lethal(d.0));
            }
        }
    }
}

fn lethal(target: Entity) -> Damage {
    Damage {
        target,
        amount: 1000.0,
        dir: Vec2::ZERO,
    }
}

/// Clic gauche dans un appareil armé : roquettes, une aile après l'autre.
fn shoot(
    time: Res<Time>,
    keys: Res<ButtonInput<Action>>,
    mut aircraft: Query<(
        Entity,
        &Transform,
        &LinearVelocity,
        &mut Aircraft,
        &VehicleHealth,
        &DrivenBy,
    )>,
    mut rockets: Rockets,
) {
    let dt = time.delta_secs();
    for (e, tf, vel, mut a, hp, driver) in &mut aircraft {
        a.reload = (a.reload - dt).max(0.0);
        let ready = a.craft.military() && a.reload <= 0.0 && hp.hp > 0.0;
        if !ready || !keys.pressed(Action::Fire) {
            continue;
        }
        a.reload = ROCKET_EVERY;
        a.side = -a.side;
        let (half, _) = a.craft.size();
        let muzzle = tf.transform_point(Vec3::new(a.side * 2.0, 1.1, -half.z * 0.4));
        // Un hélicoptère tire un peu vers le bas, pour toucher le sol devant lui.
        let dip = if a.craft == Craft::ArmyHeli {
            0.12
        } else {
            0.03
        };
        let dir = tf.rotation * Vec3::new(0.0, -dip, -1.0).normalize();
        let speed = vel.0.dot(dir).max(0.0) + ROCKET_SPEED;
        rockets.launch(driver.0, e, muzzle, dir, speed);
    }
}

fn spin(
    time: Res<Time>,
    aircraft: Query<&Aircraft>,
    mut parts: Query<(&Spinning, &ChildOf, &mut Transform)>,
) {
    for (axis, parent, mut tf) in &mut parts {
        let Ok(a) = aircraft.get(parent.parent()) else {
            continue;
        };
        if a.flight.spool > 0.0 && a.wreck.is_none() {
            tf.rotate_local(Quat::from_axis_angle(
                axis.0,
                a.flight.spool * SPIN * time.delta_secs(),
            ));
        }
    }
}

fn clear_wrecks(
    mut commands: Commands,
    time: Res<Time>,
    paints: Res<Paints>,
    mut aircraft: Query<(
        Entity,
        &mut Aircraft,
        &VehicleHealth,
        Has<DrivenBy>,
        &Children,
    )>,
    // Pas le modèle du joueur, encore assis dedans.
    mut parts: Query<&mut MeshMaterial3d<StandardMaterial>, Without<Humanoid>>,
) {
    for (e, mut a, hp, driven, children) in &mut aircraft {
        if hp.hp > 0.0 {
            continue;
        }
        if a.wreck.is_none() {
            for part in children {
                if let Ok(mut paint) = parts.get_mut(*part) {
                    paint.0 = paints.burnt.clone();
                }
            }
        }
        let t = a.wreck.unwrap_or(0.0) + time.delta_secs();
        a.wreck = Some(t);
        // Jamais avec le joueur dedans : son modèle disparaîtrait avec l'épave.
        if t > WRECK_SECS && !driven {
            commands.entity(e).despawn();
        }
    }
}

fn spawn_panel(mut commands: Commands) {
    commands.spawn((
        Name::new("Panneau de vol"),
        DespawnOnExit(AppState::Playing),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            bottom: Val::Vh(6.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            FlightPanel,
            Text::new(""),
            TextFont {
                font_size: FontSize::Vh(2.4),
                ..default()
            },
            TextColor(Color::srgba(0.75, 1.0, 0.8, 0.95)),
            Visibility::Hidden,
        )],
    ));
}

/// Vitesse, altitude, et l'alarme de décrochage.
fn show_panel(
    pause: Option<Res<State<Pause>>>,
    aircraft: Query<(&Aircraft, &Transform), With<DrivenBy>>,
    airspace: Option<Res<Airspace>>,
    mut panel: Single<(&mut Text, &mut Visibility), With<FlightPanel>>,
) {
    let running = pause.is_none_or(|p| *p.get() == Pause::Running);
    let (Some((a, tf)), true) = (aircraft.iter().next(), running) else {
        panel.1.set_if_neq(Visibility::Hidden);
        return;
    };
    panel.1.set_if_neq(Visibility::Inherited);
    let perf = a.craft.perf();
    let far = airspace
        .is_some_and(|s| turn_back(tf.translation.xz(), a.flight.yaw, s.home, s.half).is_some());
    let warning = if far {
        "  ·  DEMI-TOUR AUTOMATIQUE"
    } else if !perf.hovers && a.flight.airborne && a.flight.speed < perf.stall {
        "  ·  DÉCROCHAGE"
    } else {
        ""
    };
    let text = format!(
        "{:.0} KM/H  ·  {:.0} M{warning}",
        a.flight.speed.abs() * 3.6,
        tf.translation.y.max(0.0)
    );
    if panel.0.0 != text {
        panel.0.0 = text;
    }
}

/// Le moteur de l'appareil piloté : une boucle dont la hauteur suit le régime et la vitesse.
fn engine_sound(
    mut commands: Commands,
    assets: Res<AssetServer>,
    settings: Res<AudioSettings>,
    cinematic: Res<LifeCinematic>,
    pause: Option<Res<State<Pause>>>,
    aircraft: Query<(&Aircraft, &VehicleHealth), With<DrivenBy>>,
    mut sound: Query<(Entity, Option<&mut AudioSink>), With<EngineSound>>,
) {
    let flown = aircraft.iter().find(|(_, hp)| hp.hp > 0.0);
    let Some((a, _)) = flown else {
        for (e, _) in &sound {
            commands.entity(e).despawn();
        }
        return;
    };
    if sound.is_empty() {
        commands.spawn((
            Name::new("Moteur d'avion"),
            EngineSound,
            DespawnOnExit(AppState::Playing),
            AudioPlayer::new(assets.load("sounds/engine_loop.ogg")),
            PlaybackSettings::LOOP.with_volume(Volume::SILENT),
        ));
        return;
    }
    let running = pause.is_none_or(|p| *p.get() == Pause::Running);
    let share = (a.flight.speed / a.craft.perf().max_speed).clamp(0.0, 1.0);
    for (_, sink) in &mut sound {
        let Some(mut sink) = sink else { continue };
        sink.set_speed(a.craft.pitch() * (0.5 + 0.5 * a.flight.spool) + 0.5 * share);
        let level = if running {
            ENGINE_VOLUME * a.flight.spool * cinematic.0.audio_gain()
        } else {
            0.0
        };
        sink.set_volume(settings.volume(level));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::airfield as plan;

    #[test]
    fn every_stand_is_clear_of_walls_and_of_its_neighbours() {
        let p = super::super::site::test_profile();
        let site = super::super::site::build(&p);
        let ground = Obstacles::new(&crate::map::test_map(), &site.solids);
        for (i, &(craft, u, v, yaw)) in STANDS.iter().enumerate() {
            let [x, z] = p.at([u, v]);
            let (half, span) = craft.size();
            for q in [
                Vec3::new(0.0, half.y, -half.z),
                Vec3::new(0.0, half.y, half.z),
                Vec3::new(span, half.y, 0.5),
                Vec3::new(-span, half.y, 0.5),
            ] {
                let at = Vec3::new(x, 0.0, z) + Quat::from_rotation_y(yaw) * q;
                assert!(!ground.inside(at), "{craft:?} en ({u}, {v}) touche un mur");
            }
            for &(_, u2, v2, _) in &STANDS[i + 1..] {
                assert!((u - u2).hypot(v - v2) > 24.0, "trop près : {u} {v}");
            }
            assert_eq!(craft.military(), u < plan::BASE[2], "{craft:?} du bon côté");
        }
    }

    #[test]
    fn every_craft_can_take_off_within_the_runway() {
        let length = plan::RUNWAY[2] - plan::RUNWAY[0];
        for craft in [
            Craft::Prop,
            Craft::Business,
            Craft::Fighter,
            Craft::Airliner(0),
        ] {
            let perf = craft.perf();
            let mut f = Flight::default();
            let (mut run, dt) = (0.0, 1.0 / 64.0);
            while !f.airborne && run < 3000.0 {
                let stick = Stick {
                    throttle: 1.0,
                    turn: 0.0,
                    climb: 1.0,
                };
                run += f.step(&perf, stick, (0.0, 0.0), true, dt).length() * dt;
            }
            assert!(run < length * 0.6, "{craft:?} : {run:.0} m");
        }
    }

    #[test]
    fn pad_and_keyboard_give_the_same_orders() {
        let mut keys = ButtonInput::<Action>::default();
        keys.press(Action::Handbrake);
        let axes = Axes {
            throttle: 1.0,
            ..default()
        };
        let s = read_stick(true, &axes, &keys, LastDevice::Keyboard);
        assert_eq!((s.throttle, s.climb), (1.0, 1.0));
        // Manette, avion : stick tiré vers soi, il cabre ; hélicoptère : la gâchette le fait monter.
        let axes = Axes {
            movement: Vec2::NEG_Y,
            throttle: 1.0,
            ..default()
        };
        let none = ButtonInput::<Action>::default();
        assert_eq!(
            read_stick(false, &axes, &none, LastDevice::Gamepad).climb,
            1.0
        );
        assert_eq!(
            read_stick(true, &axes, &none, LastDevice::Gamepad).climb,
            1.0
        );
    }
}
