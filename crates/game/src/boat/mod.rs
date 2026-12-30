//! Bateaux pilotables sur la rivière : vedettes et bateaux-mouches amarrés le long des quais
//! (profil de ville, champ `boats`). E depuis le quai ou depuis l'eau pour monter, E à l'arrêt
//! contre un quai pour remonter à terre, ou au milieu de l'eau pour s'y jeter (`player::swim`). L'eau, les quais et les ponts sont dans `hull`, sans Bevy.
//!
//! Corps cinématique à plat (Y fixé à la surface de l'eau) ; tangage, gîte et houle ne touchent
//! que le maillage enfant `Afloat`.

pub(crate) mod hull;
mod models;

use avian3d::prelude::*;
use bevy::audio::Volume;
use bevy::prelude::*;
use mapgen::city::BoatKind;

use crate::audio::AudioSettings;
use crate::combat::LifeCinematic;
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, DrivenBy, EnterVehicleRequest, GameLayer, GameSet,
    MapData, Pause, Player, PlayerMode, PulledOut, Traffic, Vehicle, VehicleHealth,
};
use crate::input::offers::PRIORITY_CRAFT;
use crate::input::{Action, Axes, LastDevice, Offers, feedback::Notice};
use crate::interior::{InTown, InteractSet, Prompt};
use crate::map::{BridgePlan, to_mesh};
use crate::player::rig::Humanoid;
use crate::player::swim;
use crate::player::{HEIGHT, Occupied, StepOut, nearest_enterable};
use crate::vehicle::fleet::DriverSeat;
use hull::{Berth, Helm, Hull, IMPACT_SAFE, Motion, Waterway, advance, attitude};

/// Portée pour monter (m) : du joueur, sur le quai, au bord de la coque.
pub(crate) const BOARD_REACH: f32 = 3.5;
/// Sous cette vitesse (m/s), on peut descendre ; le quai doit être à moins de `LEAVE_REACH` (m)
/// du bord de la coque.
const LEAVE_SPEED: f32 = 1.5;
const LEAVE_REACH: f32 = 7.0;
/// Dégâts par m/s de choc au-dessus de `IMPACT_SAFE`.
const CRASH_DAMAGE: f32 = 7.0;
/// Une épave coule (m/s) puis disparaît après ce temps (s).
const SINK_SPEED: f32 = 0.3;
const WRECK_SECS: f32 = 25.0;
/// Un amarrage vide se regarnit loin du joueur (m) ; un bateau abandonné ailleurs disparaît
/// encore plus loin.
const RESTOCK_EVERY: f32 = 5.0;
const RESTOCK_DIST: f32 = 220.0;
const ABANDON_DIST: f32 = 700.0;
/// Un bateau à plus de cette distance (m) de son amarrage l'a quitté.
const AWAY: f32 = 25.0;
const ENGINE_VOLUME: f32 = 0.45;

/// Un bateau : son modèle, sa coque, sa marche, son amarrage d'origine.
#[derive(Component)]
pub struct Boat {
    pub kind: BoatKind,
    pub hull: Hull,
    motion: Motion,
    /// Décalage de la houle, pour que deux bateaux voisins ne dansent pas ensemble.
    phase: f32,
    mooring: Option<usize>,
    /// Temps depuis le naufrage (s).
    wreck: Option<f32>,
    /// Le joueur l'a déjà volé : y remonter n'est pas un nouveau vol.
    stolen: bool,
}

impl Boat {
    /// Il flotte encore.
    pub(crate) fn sound(&self) -> bool {
        self.wreck.is_none()
    }
}

/// Le maillage du bateau, qui porte l'assiette visible.
#[derive(Component)]
struct Afloat;

/// L'eau navigable de la ville, calculée en entrant en jeu.
#[derive(Resource)]
pub(crate) struct River(pub(crate) Waterway);

#[derive(Resource)]
struct BoatAssets {
    speedboat: Handle<Mesh>,
    cruiser: Handle<Mesh>,
    paint: Handle<StandardMaterial>,
    burnt: Handle<StandardMaterial>,
}

/// Le bateau de chaque amarrage du profil, et l'horloge du regarnissage.
#[derive(Resource, Default)]
struct Moorings {
    boat: Vec<Option<Entity>>,
    timer: f32,
}

#[derive(Component)]
struct EngineSound;

pub struct BoatPlugin;

impl Plugin for BoatPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Moorings>()
            .init_resource::<Offers>()
            .add_systems(OnEnter(AppState::Playing), setup)
            .add_systems(
                Update,
                (board, leave)
                    .in_set(GameSet::Input)
                    .in_set(crate::player::BoardSet)
                    .after(InteractSet)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (afloat, wrecks, restock)
                    .in_set(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(Update, engine_sound.run_if(in_state(AppState::Playing)))
            .add_systems(FixedUpdate, steer.run_if(in_state(AppState::Playing)));
    }
}

/// La rivière, les ponts qui l'enjambent, les maillages, puis un bateau par amarrage.
fn setup(
    mut commands: Commands,
    map: Res<MapData>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut moorings: ResMut<Moorings>,
) {
    let profile = crate::city::profile();
    let water_y = crate::map::water_y();
    let river = &crate::map::river(&map);
    let bridges = profile
        .districts
        .iter()
        .flat_map(|d| &d.bridges)
        .map(|b| BridgePlan::new(b, water_y, river))
        .collect();
    commands.insert_resource(River(Waterway::new(river, bridges, water_y)));
    let assets = BoatAssets {
        speedboat: meshes.add(to_mesh(models::speedboat())),
        cruiser: meshes.add(to_mesh(models::river_cruiser())),
        paint: materials.add(StandardMaterial {
            perceptual_roughness: 0.32,
            metallic: 0.1,
            clearcoat: 0.6,
            clearcoat_perceptual_roughness: 0.2,
            ..default()
        }),
        burnt: materials.add(StandardMaterial {
            base_color: Color::srgb(0.1, 0.09, 0.08),
            perceptual_roughness: 0.95,
            ..default()
        }),
    };
    moorings.boat = vec![None; profile.boats.len()];
    moorings.timer = 0.0;
    for (i, m) in profile.boats.iter().enumerate() {
        let e = spawn(
            &mut commands,
            &assets,
            m.kind,
            m.at,
            m.yaw.to_radians(),
            Some(i),
            water_y,
        );
        moorings.boat[i] = Some(e);
    }
    if !profile.boats.is_empty() {
        info!("rivière : {} bateaux amarrés", profile.boats.len());
    }
    commands.insert_resource(assets);
}

fn spawn(
    commands: &mut Commands,
    assets: &BoatAssets,
    kind: BoatKind,
    at: [f32; 2],
    yaw: f32,
    mooring: Option<usize>,
    water_y: f32,
) -> Entity {
    let h = hull::hull(kind);
    let mesh = match kind {
        BoatKind::Speedboat => assets.speedboat.clone(),
        BoatKind::RiverCruiser => assets.cruiser.clone(),
    };
    let name = boat_name(kind);
    let pos = Vec3::new(at[0], water_y, at[1]);
    let rotation = Quat::from_rotation_y(yaw);
    commands
        .spawn((
            Name::new(name),
            Boat {
                kind,
                hull: h,
                motion: Motion {
                    yaw,
                    ..Motion::default()
                },
                phase: at[0] * 0.37 + at[1] * 0.11,
                mooring,
                wreck: None,
                stolen: false,
            },
            VehicleHealth { hp: h.hp },
            DriverSeat {
                hip: h.seat,
                roof: h.roof,
            },
            RigidBody::Kinematic,
            Collider::compound(vec![(
                Vec3::Y * (h.air_draft / 2.0),
                Quat::IDENTITY,
                Collider::cuboid(h.half.x * 2.0, h.air_draft, h.half.y * 2.0),
            )]),
            CollisionLayers::new(
                GameLayer::Vehicle,
                [GameLayer::Vehicle, GameLayer::Player, GameLayer::Police],
            ),
            LinearVelocity::ZERO,
            TransformInterpolation,
            Transform::from_translation(pos).with_rotation(rotation),
            Visibility::Inherited,
            DespawnOnExit(AppState::Playing),
        ))
        .with_children(|parent| {
            parent.spawn((
                Afloat,
                Mesh3d(mesh),
                MeshMaterial3d(assets.paint.clone()),
                Transform::default(),
            ));
        })
        .id()
}

/// Distance du point `p` (monde, à plat) au bord de la coque.
pub(crate) fn gap_to_hull(tf: &Transform, h: &Hull, p: Vec2) -> f32 {
    let local = tf.rotation.inverse() * (Vec3::new(p.x, 0.0, p.y) - tf.translation.with_y(0.0));
    (Vec2::new(local.x, local.z).abs() - h.half)
        .max(Vec2::ZERO)
        .length()
}

/// Ce que `nearest_enterable` regarde d'une voiture.
type Enterable = (
    Entity,
    &'static Transform,
    &'static LinearVelocity,
    Has<Traffic>,
    Option<&'static VehicleHealth>,
);

/// E à pied sur le quai, près d'un bateau : on monte à la barre. Tant qu'un bateau est à portée,
/// la manette téléphone montre le bouton « Monter · … ».
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn board(
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    hands: Occupied,
    player: Single<&Transform, With<Player>>,
    mut boats: Query<(Entity, &Transform, &mut Boat, &VehicleHealth), Without<Player>>,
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
    let me = player.translation.xz();
    // Une voiture où monter garde la touche E.
    if nearest_enterable(player.translation, cars.iter()).is_some() {
        return;
    }
    let Some((vehicle, _)) = boats
        .iter()
        .filter(|(_, _, b, hp)| hp.hp > 0.0 && b.wreck.is_none())
        .map(|(e, tf, b, _)| (e, gap_to_hull(tf, &b.hull, me)))
        .filter(|(_, gap)| *gap < BOARD_REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
    else {
        return;
    };
    if let Ok((_, _, b, _)) = boats.get(vehicle) {
        offers.offer(
            Action::Interact,
            PRIORITY_CRAFT,
            format!("Monter · {}", boat_name(b.kind)),
        );
        prompt.invite(&format!("E : monter · {}", boat_name(b.kind)));
    }
    if !keys.just_pressed(Action::Interact) {
        return;
    }
    enter.write(EnterVehicleRequest { vehicle });
    if let Ok((_, _, mut b, _)) = boats.get_mut(vehicle)
        && !std::mem::replace(&mut b.stolen, true)
    {
        crimes.write(CrimeCommitted {
            kind: CrimeKind::CarTheft,
            pos: player.translation,
            alarm: false,
        });
    }
    notices.write(Notice(
        match *device {
            LastDevice::Keyboard => {
                "AVANCER / RECULER : GAZ · GAUCHE / DROITE : BARRE\nE À QUAI : DESCENDRE"
            }
            LastDevice::Gamepad => "RT : GAZ · LT : MARCHE ARRIÈRE · STICK : BARRE",
        }
        .to_owned(),
    ));
}

/// Nom d'un bateau (entité, bouton du téléphone).
fn boat_name(kind: BoatKind) -> &'static str {
    match kind {
        BoatKind::Speedboat => "Vedette",
        BoatKind::RiverCruiser => "Bateau-mouche",
    }
}

/// E à la barre (ou la police qui le sort) : à l'arrêt, on saute sur le quai le plus proche, ou à
/// l'eau s'il n'y en a pas.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn leave(
    mut commands: Commands,
    keys: Res<ButtonInput<Action>>,
    map: Res<MapData>,
    mut pulled: MessageReader<PulledOut>,
    boats: Query<(Entity, &Transform, &Boat, &DrivenBy), Without<Player>>,
    player: Single<Entity, With<Player>>,
    // Lire les collisions et déplacer le joueur touchent les mêmes composants : à tour de rôle.
    mut physics: ParamSet<(SpatialQuery, StepOut)>,
    mut notices: MessageWriter<Notice>,
    river: Option<Res<River>>,
    mut boarded: Local<Option<Entity>>,
) {
    let forced = pulled.read().count() > 0;
    let me = *player;
    let Some((e, tf, b, _)) = boats.iter().find(|(.., d)| d.0 == me) else {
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
    if !forced && b.motion.speed.abs() > LEAVE_SPEED {
        notices.write(Notice("RALENTIS POUR DESCENDRE".into()));
        return;
    }
    let capsule = Collider::capsule(0.35, HEIGHT - 0.7);
    let filter = SpatialQueryFilter::from_mask([
        GameLayer::Building,
        GameLayer::Vehicle,
        GameLayer::Police,
        GameLayer::Prop,
    ])
    .with_excluded_entities([e]);
    let spatial = physics.p0();
    let seat = tf.translation + tf.rotation * b.hull.seat;
    let spot = quay_spots(tf, &b.hull)
        .into_iter()
        .filter(|p| crate::map::is_playable(&map, [p.x, p.z], 0.8))
        .filter(|p| {
            spatial
                .shape_intersections(&capsule, *p, Quat::IDENTITY, &filter)
                .is_empty()
        })
        .min_by(|a, b| a.distance(seat).total_cmp(&b.distance(seat)));
    let Some(spot) = spot else {
        let overboard = river.and_then(|r| swim::overboard(&r.0, tf, b.hull.half));
        if let Some(spot) = overboard {
            commands.entity(e).remove::<DrivenBy>();
            physics.p1().to(&mut commands, spot); // `swim` prend la suite
        } else if !forced {
            notices.write(Notice("APPROCHE-TOI DU QUAI POUR DESCENDRE".into()));
        }
        return;
    };
    commands.entity(e).remove::<DrivenBy>();
    physics.p1().to(&mut commands, spot);
}

/// Places sur le quai autour de la coque (centre du joueur), à moins de `LEAVE_REACH` du bord.
fn quay_spots(tf: &Transform, h: &Hull) -> Vec<Vec3> {
    let (w, l) = (h.half.x, h.half.y);
    let rows = 7;
    let mut out = Vec::new();
    for step in 1..=(LEAVE_REACH * 2.0) as usize {
        let reach = step as f32 * 0.5;
        for k in 0..rows {
            let z = -l * 0.8 + 1.6 * l * k as f32 / (rows - 1) as f32;
            out.push(Vec3::new(-w - reach, 0.0, z));
            out.push(Vec3::new(w + reach, 0.0, z));
        }
        out.push(Vec3::new(0.0, 0.0, -l - reach));
        out.push(Vec3::new(0.0, 0.0, l + reach));
    }
    out.into_iter()
        .map(|p| (tf.translation + tf.rotation * p).with_y(HEIGHT / 2.0))
        .collect()
}

/// Un pas de navigation pour chaque bateau qui bouge : ordres, quais, ponts, chocs.
fn steer(
    time: Res<Time>,
    axes: Res<Axes>,
    river: Option<Res<River>>,
    mut boats: Query<(
        Entity,
        &mut Boat,
        &Position,
        &mut Rotation,
        &mut LinearVelocity,
        &mut VehicleHealth,
        Has<DrivenBy>,
    )>,
) {
    let Some(river) = river else { return };
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let water_y = river.0.water_y();
    let berths: Vec<(Entity, Berth)> = boats
        .iter()
        .map(|(e, b, pos, ..)| {
            let berth = Berth {
                pos: pos.0.xz(),
                yaw: b.motion.yaw,
                half: b.hull.half,
            };
            (e, berth)
        })
        .collect();
    for (e, mut b, pos, mut rot, mut vel, mut hp, driven) in &mut boats {
        if hp.hp <= 0.0 || b.wreck.is_some() {
            vel.0 = Vec3::ZERO;
            continue;
        }
        let m = b.motion;
        let helm = if driven {
            Helm {
                throttle: axes.throttle - axes.brake,
                steer: axes.steer,
            }
        } else {
            Helm::default()
        };
        let still = m.speed.abs() < 0.01 && m.drift.abs() < 0.01 && m.yaw_rate.abs() < 1e-3;
        if !driven && still {
            vel.0 = Vec3::ZERO;
            continue; // amarré : rien à calculer
        }
        let p = pos.0.xz();
        let near = b.hull.half.length() + 40.0;
        let others: Vec<Berth> = berths
            .iter()
            .filter(|(o, berth)| *o != e && berth.pos.distance(p) < near)
            .map(|(_, berth)| *berth)
            .collect();
        let s = advance(&river.0, &others, &b.hull, p, m, helm, dt);
        b.motion = s.motion;
        rot.0 = Quat::from_rotation_y(s.motion.yaw);
        let v = (s.pos - p) / dt;
        vel.0 = Vec3::new(v.x, (water_y - pos.0.y) / dt, v.y);
        if s.impact > IMPACT_SAFE {
            hp.hp -= (s.impact - IMPACT_SAFE) * CRASH_DAMAGE;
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

/// Assiette visible : nez levé au planing, gîte en virage, houle ; une épave s'enfonce.
fn afloat(
    time: Res<Time>,
    boats: Query<(&Boat, &Children)>,
    mut hulls: Query<&mut Transform, With<Afloat>>,
) {
    let t = time.elapsed_secs();
    for (b, children) in &boats {
        let (pitch, roll, heave) = attitude(&b.hull, &b.motion, t, b.phase);
        let (pitch, roll, heave) = match b.wreck {
            Some(w) => (
                pitch + (0.04 * w).min(0.35),
                roll + (0.02 * w).min(0.2),
                heave - SINK_SPEED * w,
            ),
            None => (pitch, roll, heave),
        };
        for child in children {
            if let Ok(mut tf) = hulls.get_mut(*child) {
                tf.translation = Vec3::Y * heave;
                tf.rotation = Quat::from_euler(EulerRot::YXZ, 0.0, pitch, roll);
            }
        }
    }
}

/// Bateau détruit : coque brûlée, son pilote meurt, il coule, puis disparaît (jamais avec le
/// joueur à bord).
fn wrecks(
    mut commands: Commands,
    time: Res<Time>,
    assets: Option<Res<BoatAssets>>,
    mut boats: Query<(
        Entity,
        &mut Boat,
        &VehicleHealth,
        Option<&DrivenBy>,
        &Children,
    )>,
    mut damage: MessageWriter<Damage>,
    mut parts: Query<&mut MeshMaterial3d<StandardMaterial>, (With<Afloat>, Without<Humanoid>)>,
) {
    let Some(assets) = assets else { return };
    for (e, mut b, hp, driver, children) in &mut boats {
        if hp.hp > 0.0 {
            continue;
        }
        if b.wreck.is_none() {
            for part in children {
                if let Ok(mut paint) = parts.get_mut(*part) {
                    paint.0 = assets.burnt.clone();
                }
            }
            b.motion.speed = 0.0;
            b.motion.yaw_rate = 0.0;
            if let Some(d) = driver {
                damage.write(lethal(d.0));
            }
        }
        let t = b.wreck.unwrap_or(0.0) + time.delta_secs();
        b.wreck = Some(t);
        if t > WRECK_SECS && driver.is_none() {
            commands.entity(e).despawn();
        }
    }
}

/// Regarnit les amarrages vidés (volés, coulés) loin du joueur, et retire les bateaux
/// abandonnés très loin.
fn restock(
    mut commands: Commands,
    time: Res<Time>,
    assets: Option<Res<BoatAssets>>,
    mut moorings: ResMut<Moorings>,
    town: InTown,
    boats: Query<(Entity, &Transform, &Boat, Has<DrivenBy>), Without<Player>>,
) {
    let (Some(assets), Some(me)) = (assets, town.pos()) else {
        return;
    };
    moorings.timer += time.delta_secs();
    if moorings.timer < RESTOCK_EVERY {
        return;
    }
    moorings.timer = 0.0;
    let profile = crate::city::profile();
    for (e, tf, b, driven) in &boats {
        let home = b.mooring.and_then(|i| profile.boats.get(i));
        let at_home = home.is_some_and(|m| tf.translation.xz().distance(Vec2::from(m.at)) < AWAY);
        if !driven && !at_home && tf.translation.xz().distance(me) > ABANDON_DIST {
            commands.entity(e).despawn();
        }
    }
    let water_y = crate::map::water_y();
    for (i, m) in profile.boats.iter().enumerate() {
        let home = Vec2::from(m.at);
        let kept = moorings.boat.get(i).copied().flatten().is_some_and(|e| {
            boats.get(e).is_ok_and(|(_, tf, b, _)| {
                b.wreck.is_none() && tf.translation.xz().distance(home) < AWAY
            })
        });
        if kept || home.distance(me) < RESTOCK_DIST {
            continue;
        }
        // Pas sur un autre bateau resté là.
        let blocked = boats
            .iter()
            .any(|(_, tf, b, _)| tf.translation.xz().distance(home) < b.hull.half.y + 6.0);
        if blocked {
            continue;
        }
        let e = spawn(
            &mut commands,
            &assets,
            m.kind,
            m.at,
            m.yaw.to_radians(),
            Some(i),
            water_y,
        );
        if let Some(slot) = moorings.boat.get_mut(i) {
            *slot = Some(e);
        }
    }
}

/// Moteur du bateau piloté : plus aigu et plus fort avec les gaz.
fn engine_sound(
    mut commands: Commands,
    assets: Res<AssetServer>,
    settings: Res<AudioSettings>,
    axes: Res<Axes>,
    cinematic: Res<LifeCinematic>,
    pause: Option<Res<State<Pause>>>,
    boats: Query<(&Boat, &VehicleHealth), With<DrivenBy>>,
    mut sound: Query<(Entity, Option<&mut AudioSink>), With<EngineSound>>,
) {
    let Some((b, _)) = boats
        .iter()
        .find(|(b, hp)| hp.hp > 0.0 && b.wreck.is_none())
    else {
        for (e, _) in &sound {
            commands.entity(e).despawn();
        }
        return;
    };
    if sound.is_empty() {
        commands.spawn((
            Name::new("Moteur de bateau"),
            EngineSound,
            DespawnOnExit(AppState::Playing),
            AudioPlayer::new(assets.load("sounds/engine_loop.ogg")),
            PlaybackSettings::LOOP.with_volume(Volume::SILENT),
        ));
        return;
    }
    let running = pause.is_none_or(|p| *p.get() == Pause::Running);
    let share = (b.motion.speed.abs() / b.hull.max_speed).clamp(0.0, 1.0);
    let gas = (axes.throttle + axes.brake).clamp(0.0, 1.0);
    let base = match b.kind {
        BoatKind::Speedboat => 0.8,
        BoatKind::RiverCruiser => 0.45,
    };
    for (_, sink) in &mut sound {
        let Some(mut sink) = sink else { continue };
        sink.set_speed(base + 0.5 * share + 0.15 * gas);
        let level = if running {
            ENGINE_VOLUME * (0.45 + 0.55 * gas.max(share)) * cinematic.0.audio_gain()
        } else {
            0.0
        };
        sink.set_volume(settings.volume(level));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::types::MapFile;

    /// Sur la vraie carte : chaque bateau amarré flotte, a un quai où descendre, et chaque pont
    /// laisse passer les deux modèles sous au moins une arche.
    #[test]
    fn real_moorings_float_and_every_bridge_lets_boats_through() {
        let root = mapgen::city::repo_root();
        let mut checked = 0;
        for file in std::fs::read_dir(root.join("assets/cities")).expect("assets/cities") {
            let path = file.expect("fichier").path();
            let id = path.file_stem().and_then(|s| s.to_str()).expect("nom");
            let city = mapgen::city::load_from_repo(id).expect("profil");
            if city.boats.is_empty() {
                continue;
            }
            let text = std::fs::read_to_string(root.join(city.map_path())).expect("map générée");
            let map = MapData(serde_json::from_str::<MapFile>(&text).expect("map lisible"));
            let water_y = -city.quay_height;
            let river = &crate::map::river(&map);
            assert!(
                !map.river.is_empty(),
                "{id} : la rivière non découpée est écrite"
            );
            let plans: Vec<BridgePlan> = city
                .districts
                .iter()
                .flat_map(|d| &d.bridges)
                .map(|b| BridgePlan::new(b, water_y, river))
                .collect();
            let w = Waterway::new(river, plans, water_y);
            for (i, m) in city.boats.iter().enumerate() {
                let h = hull::hull(m.kind);
                let yaw = m.yaw.to_radians();
                assert!(
                    w.fits(&h, Vec2::from(m.at), yaw),
                    "{id} : bateau {i} hors de l'eau"
                );
                let tf = Transform::from_xyz(m.at[0], water_y, m.at[1])
                    .with_rotation(Quat::from_rotation_y(yaw));
                let quay = quay_spots(&tf, &h)
                    .into_iter()
                    .any(|p| crate::map::is_playable(&map, [p.x, p.z], 0.8));
                assert!(quay, "{id} : bateau {i} sans quai où descendre");
            }
            // Le parcours de démonstration passe partout, aux deux modèles.
            for leg in city.boat_route.windows(2) {
                let (a, e) = (Vec2::from(leg[0]), Vec2::from(leg[1]));
                let d = (e - a).normalize();
                let yaw = (-d.x).atan2(-d.y);
                for kind in [BoatKind::Speedboat, BoatKind::RiverCruiser] {
                    let h = hull::hull(kind);
                    let steps = (a.distance(e) / 2.0) as usize;
                    let blocked = (0..=steps)
                        .map(|k| a.lerp(e, k as f32 / steps.max(1) as f32))
                        .find(|p| !w.fits(&h, *p, yaw));
                    assert!(
                        blocked.is_none(),
                        "{id} : parcours bloqué au {kind:?} en {blocked:?}"
                    );
                }
            }
            for b in city.districts.iter().flat_map(|d| &d.bridges) {
                let (a, e) = (Vec2::from(b.from), Vec2::from(b.to));
                let t = (e - a).normalize();
                let flow = Vec2::new(-t.y, t.x);
                let yaw = (-flow.x).atan2(-flow.y);
                for kind in [BoatKind::Speedboat, BoatKind::RiverCruiser] {
                    let h = hull::hull(kind);
                    let len = a.distance(e);
                    let open = (0..len as usize).any(|s| w.fits(&h, a + t * s as f32, yaw));
                    assert!(open, "{id} : « {} » ferme la rivière au {kind:?}", b.name);
                }
            }
            checked += 1;
        }
        assert!(checked > 0, "au moins une ville a des bateaux");
    }
}
