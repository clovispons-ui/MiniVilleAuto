//! Session de jeu : chrono de 12 min, garage de recel, score, meilleur score et relance.
//!
//! Entrer dans `AppState::Playing` démarre une session. Le chrono écoulé mène à
//! `AppState::SessionEnd` ; Entrée y relance : joueur, voitures et police sont supprimés à la
//! sortie de l'écran de fin, puis recréés par les `OnEnter(Playing)` de leurs plugins.

pub mod logic;
mod telemetry;

use avian3d::prelude::*;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::core::{
    AppState, CarDelivered, DrivenBy, GameSet, MapData, Player, PlayerBusted, PlayerMode, Police,
    SessionClock, SessionScore, Stolen, Vehicle, WantedLevel,
};
use crate::police::Arrest;
use logic::{GARAGE_RADIUS, apply_bust, best_path, escaped, in_garage, read_best, write_best};

/// Durée d'une session (s).
pub const SESSION_SECS: f32 = 12.0 * 60.0;
/// Cylindre du garage : hauteur (m) et couleur semi-transparente.
const GARAGE_HEIGHT: f32 = 4.0;
const GARAGE_COLOR: Color = Color::srgba(0.2, 1.0, 0.45, 0.25);

/// Le receleur refuse la voiture : le joueur est encore recherché.
#[derive(Message, Debug, Clone, Copy)]
pub struct DeliveryRefused;

/// Meilleur score (butin), lu et mis à jour à la fin du chrono.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct BestScore(pub u32);

/// Mémoire d'une image à l'autre, remise à zéro à chaque session.
#[derive(Resource, Debug, Default)]
struct Tracker {
    prev_stars: u8,
    /// Déjà refusé pour cette entrée dans la zone (le bandeau ne part qu'une fois).
    refused: bool,
}

pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<DeliveryRefused>()
            .add_plugins(telemetry::TelemetryPlugin)
            .init_resource::<BestScore>()
            .init_resource::<Tracker>()
            .add_systems(OnEnter(AppState::Playing), start_session)
            .add_systems(OnExit(AppState::SessionEnd), clear_world)
            .add_systems(
                Update,
                deliver
                    .in_set(GameSet::Input)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (track_score, tick_clock)
                    .chain()
                    .in_set(GameSet::Ui)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(Update, restart.run_if(in_state(AppState::SessionEnd)));
    }
}

/// Nouvelle session : chrono plein, score et recherche à zéro, cylindre du garage.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource
fn start_session(
    mut commands: Commands,
    map: Res<MapData>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut clock: ResMut<SessionClock>,
    mut score: ResMut<SessionScore>,
    mut wanted: ResMut<WantedLevel>,
    mut arrest: ResMut<Arrest>,
    mut tracker: ResMut<Tracker>,
    mut mode: ResMut<NextState<PlayerMode>>,
) {
    clock.remaining = SESSION_SECS;
    *score = SessionScore::default();
    *wanted = WantedLevel::default();
    *arrest = Arrest::default();
    *tracker = Tracker::default();
    // Le chrono a pu finir pendant qu'on conduisait.
    mode.set_if_different(PlayerMode::OnFoot);
    let [x, z] = map.garage;
    commands.spawn((
        Name::new("Garage"),
        DespawnOnExit(AppState::Playing),
        Mesh3d(meshes.add(Cylinder::new(GARAGE_RADIUS, GARAGE_HEIGHT))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: GARAGE_COLOR,
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })),
        Transform::from_xyz(x, GARAGE_HEIGHT / 2.0, z),
        NotShadowCaster,
    ));
}

/// Voiture volée conduite par le joueur, lente dans le cercle du garage : livrée si personne ne
/// le recherche (la voiture disparaît, le joueur est à pied à sa place), sinon refusée.
/// Le joueur est remis à pied comme dans `player::on_busted` (pas d'`ExitVehicleRequest` : la
/// voiture n'existe plus quand le plugin véhicule le lirait).
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
fn deliver(
    mut commands: Commands,
    map: Res<MapData>,
    wanted: Res<WantedLevel>,
    mut tracker: ResMut<Tracker>,
    mut score: ResMut<SessionScore>,
    cars: Query<
        (Entity, &Vehicle, &DrivenBy, &Transform, &LinearVelocity),
        (With<Stolen>, Without<Player>),
    >,
    mut player: Single<(Entity, &mut Transform, &mut Position), With<Player>>,
    mut mode: ResMut<NextState<PlayerMode>>,
    mut delivered: MessageWriter<CarDelivered>,
    mut refused: MessageWriter<DeliveryRefused>,
) {
    let garage = Vec2::from(map.garage);
    let Some((car, vehicle, _, tf, _)) = cars.iter().find(|(_, _, d, tf, v)| {
        d.0 == player.0 && in_garage(tf.translation.xz(), garage, v.length())
    }) else {
        tracker.refused = false;
        return;
    };
    if wanted.stars > 0 {
        if !tracker.refused {
            refused.write(DeliveryRefused);
        }
        tracker.refused = true;
        return;
    }
    let pos = tf.translation.with_y(player.1.translation.y);
    commands.entity(car).despawn();
    player.1.translation = pos;
    player.2.0 = pos;
    commands
        .entity(player.0)
        .remove::<RigidBodyDisabled>()
        .insert((Visibility::Inherited, LinearVelocity::ZERO));
    mode.set(PlayerMode::OnFoot);
    score.loot += vehicle.value;
    score.deliveries += 1;
    delivered.write(CarDelivered {
        value: vehicle.value,
    });
}

/// Arrestations (moitié du butin perdue) et évasions.
fn track_score(
    mut busted: MessageReader<PlayerBusted>,
    wanted: Res<WantedLevel>,
    arrest: Res<Arrest>,
    mut tracker: ResMut<Tracker>,
    mut score: ResMut<SessionScore>,
) {
    let was_busted = busted.read().count() > 0;
    if was_busted {
        apply_bust(&mut score);
    }
    if escaped(
        tracker.prev_stars,
        wanted.stars,
        arrest.0.is_some(),
        was_busted,
    ) {
        score.escapes += 1;
    }
    tracker.prev_stars = wanted.stars;
}

/// Chrono ; à 0, enregistre le meilleur score et passe à l'écran de fin.
fn tick_clock(
    time: Res<Time>,
    score: Res<SessionScore>,
    mut clock: ResMut<SessionClock>,
    mut best: ResMut<BestScore>,
    mut next: ResMut<NextState<AppState>>,
) {
    clock.remaining = (clock.remaining - time.delta_secs()).max(0.0);
    if clock.remaining > 0.0 {
        return;
    }
    let path = best_path();
    let old = path.as_deref().map_or(0, read_best);
    best.0 = old.max(score.loot);
    if score.loot > old {
        match path {
            Some(p) => {
                if let Err(e) = write_best(&p, score.loot) {
                    warn!("Meilleur score non enregistré dans {}: {e}", p.display());
                }
            }
            None => warn!("HOME absent : meilleur score non enregistré"),
        }
    }
    next.set(AppState::SessionEnd);
}

/// Écran de fin : Entrée relance une session.
fn restart(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) {
        next.set(AppState::Playing);
    }
}

/// Avant la nouvelle session : joueur, voitures (garées, volées) et police supprimés ; les
/// plugins joueur et véhicule les recréent dans `OnEnter(Playing)`.
fn clear_world(mut commands: Commands) {
    commands.despawn_all::<Or<(With<Player>, With<Vehicle>, With<Police>)>>();
}
