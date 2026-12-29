//! Monde libre (P37) : argent persistant, garage de recel avec commandes à prime, amende en cas
//! d'arrestation et sauvegarde de la partie.
//!
//! Entrer dans `AppState::Playing` démarre une partie : « Nouvelle partie » repart de zéro,
//! « Continuer » relit `save.json` (argent, heure, position). Il n'y a plus de chrono : la partie
//! s'enregistre toute seule (toutes les 30 s, à chaque gain ou amende, en quittant) .

pub mod estate;
pub mod logic;
pub mod save;
mod telemetry;

use avian3d::prelude::*;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::combat::LifeCinematic;
use crate::core::{
    AppState, CarDelivered, DrivenBy, GameRng, GameSet, MapData, Money, Player, PlayerBusted,
    PlayerMode, SessionScore, Stolen, TimeOfDay, Vehicle, WantedLevel,
};
use crate::input::feedback::Notice;
use crate::interior::Inside;
use crate::mission::{Done, MissionCar};
use crate::player::StepOut;
use crate::police::Arrest;
use estate::{Estate, Gear};
use logic::{GARAGE_RADIUS, Order, after_fine, escaped, in_garage, payout, pick_order};
use save::SaveData;

/// Cylindre du garage : hauteur (m) et couleur semi-transparente.
const GARAGE_HEIGHT: f32 = 4.0;
const GARAGE_COLOR: Color = Color::srgba(0.2, 1.0, 0.45, 0.25);
/// Sauvegarde automatique périodique (s).
const AUTOSAVE_SECS: f32 = 30.0;

/// Demande une sauvegarde immédiate (achat, sommeil, véhicule rangé ou sorti).
#[derive(Message, Debug, Clone, Copy)]
pub struct SaveNow;

/// Le receleur refuse la voiture : le joueur est encore recherché.
#[derive(Message, Debug, Clone, Copy)]
pub struct DeliveryRefused;

/// Comment démarre la prochaine partie : posé par le menu avant de passer à `Playing`.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub enum StartMode {
    /// Nouvelle partie : argent à zéro, point de départ de la map.
    #[default]
    New,
    /// Continuer : on reprend la sauvegarde.
    Continue(SaveData),
}

/// Commande en cours du receleur (`None` avant le début d'une partie).
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct FenceOrder(pub Option<Order>);

/// Mémoire d'une image à l'autre, remise à zéro à chaque partie.
#[derive(Resource, Debug, Default)]
pub(crate) struct Tracker {
    prev_stars: u8,
    /// Le joueur était à terre à l'image précédente, et `died` : la fin de la recherche vient de sa
    /// mort, pas d'une évasion.
    down: bool,
    died: bool,
    /// Déjà refusé pour cette entrée dans la zone (le bandeau ne part qu'une fois).
    refused: bool,
    /// Position à rejoindre dès que le joueur existe (« Continuer »).
    resume: Option<[f32; 2]>,
    /// Dernier argent enregistré : on sauvegarde quand il change.
    saved_money: u32,
}

pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<DeliveryRefused>()
            .add_message::<SaveNow>()
            .init_resource::<Estate>()
            .init_resource::<Gear>()
            .add_plugins(telemetry::TelemetryPlugin)
            .init_resource::<StartMode>()
            .init_resource::<FenceOrder>()
            .init_resource::<Tracker>()
            .add_systems(OnEnter(AppState::Playing), start_session)
            .add_systems(OnExit(AppState::Playing), save_on_leave)
            .add_systems(
                Update,
                (resume_position, deliver)
                    .in_set(GameSet::Input)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (track_score, autosave)
                    .chain()
                    .in_set(GameSet::Ui)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(Last, save_on_exit);
    }
}

/// Nouvelle partie ou reprise : argent et heure, étoiles à zéro, première commande, garage.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource
fn start_session(
    mut commands: Commands,
    map: Res<MapData>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mode: Res<StartMode>,
    mut money: ResMut<Money>,
    mut estate: ResMut<Estate>,
    mut gear: ResMut<Gear>,
    mut time_of_day: ResMut<TimeOfDay>,
    mut score: ResMut<SessionScore>,
    mut wanted: ResMut<WantedLevel>,
    mut arrest: ResMut<Arrest>,
    mut tracker: ResMut<Tracker>,
    mut order: ResMut<FenceOrder>,
    mut rng: ResMut<GameRng>,
    mut next_mode: ResMut<NextState<PlayerMode>>,
) {
    *score = SessionScore::default();
    *wanted = WantedLevel::default();
    *arrest = Arrest::default();
    *tracker = Tracker::default();
    match &*mode {
        StartMode::New => {
            money.0 = 0;
            *estate = Estate::default();
            *gear = Gear::new_game();
            // `--hour` fige l'heure (vitesse nulle) : on n'y touche pas.
            if time_of_day.speed > 0.0 {
                time_of_day.hours = TimeOfDay::default().hours;
            }
        }
        StartMode::Continue(save) => {
            money.0 = save.money;
            *estate = Estate::from_save(save);
            *gear = save.gear;
            if time_of_day.speed > 0.0 {
                time_of_day.hours = save.hours;
            }
            tracker.resume = Some(save.pos);
        }
    }
    tracker.saved_money = money.0;
    order.0 = Some(pick_order(rng.next_f32(), None));
    // On a pu quitter en conduisant : on repart à pied.
    next_mode.set_if_different(PlayerMode::OnFoot);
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

/// « Continuer » : dès que le joueur existe, on le pose là où la partie a été enregistrée
/// (borné à la zone jouable).
fn resume_position(
    map: Res<MapData>,
    mut tracker: ResMut<Tracker>,
    mut player: Query<(&mut Transform, &mut Position, &mut LinearVelocity), With<Player>>,
) {
    let (Some([x, z]), Ok((mut tf, mut pos, mut vel))) = (tracker.resume, player.single_mut())
    else {
        return;
    };
    tracker.resume = None;
    // Sauvegarde d'une carte plus grande, ou faite au-dessus de l'eau : ramené dans la ville.
    let (x, z) = if crate::map::is_playable(&map, [x, z], 0.0) {
        (x, z)
    } else if let Some([x, z]) = street_near(&map, [x, z]) {
        (x, z)
    } else {
        let bbox = map.play_bbox;
        (
            x.clamp(bbox.min[0], bbox.max[0]),
            z.clamp(bbox.min[1], bbox.max[1]),
        )
    };
    tf.translation.x = x;
    tf.translation.z = z;
    pos.0.x = x;
    pos.0.z = z;
    vel.0 = Vec3::ZERO;
}

/// Voiture volée conduite par le joueur, lente dans le cercle du garage : livrée si personne ne
/// le recherche (la voiture disparaît, le joueur est à pied à sa place), sinon refusée.
/// Le receleur paie le prix de la voiture, plus la prime si c'est le modèle qu'il a commandé ;
/// il passe alors une nouvelle commande.
/// Le joueur est remis à pied comme dans `player::on_busted` (pas d'`ExitVehicleRequest` : la
/// voiture n'existe plus quand le plugin véhicule le lirait).
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
fn deliver(
    mut commands: Commands,
    map: Res<MapData>,
    wanted: Res<WantedLevel>,
    mut tracker: ResMut<Tracker>,
    mut score: ResMut<SessionScore>,
    mut money: ResMut<Money>,
    mut order: ResMut<FenceOrder>,
    mut rng: ResMut<GameRng>,
    cars: Query<
        (
            Entity,
            &Vehicle,
            &DrivenBy,
            &Transform,
            &LinearVelocity,
            Has<MissionCar>,
        ),
        (With<Stolen>, Without<Player>),
    >,
    mission: Option<Res<crate::mission::Current>>,
    mut step_out: StepOut,
    mut delivered: MessageWriter<CarDelivered>,
    mut refused: MessageWriter<DeliveryRefused>,
    mut notices: MessageWriter<Notice>,
) {
    let garage = Vec2::from(map.garage);
    let Some((car, vehicle, _, tf, _, for_mission)) = cars.iter().find(|(_, _, d, tf, v, _)| {
        d.0 == step_out.player.0 && in_garage(tf.translation.xz(), garage, v.length())
    }) else {
        tracker.refused = false;
        return;
    };
    if for_mission {
        // Elle n'est pas à vendre : elle serait payée deux fois. Rien à dire pendant la mission,
        // qui se termine peut-être ici.
        if !tracker.refused && !mission.is_some_and(|m| m.running()) {
            notices.write(Notice(
                "Voiture de mission : le receleur n'en veut pas".into(),
            ));
        }
        tracker.refused = true;
        return;
    }
    if wanted.stars > 0 {
        if !tracker.refused {
            refused.write(DeliveryRefused);
        }
        tracker.refused = true;
        return;
    }
    let pos = tf.translation.with_y(step_out.player.1.translation.y);
    step_out.to(&mut commands, pos);
    commands.entity(car).despawn();
    let (total, bonus) = payout(vehicle.value, order.0, vehicle.kind);
    money.0 = money.0.saturating_add(total).min(save::MAX_MONEY);
    score.deliveries += 1;
    if bonus {
        order.0 = Some(pick_order(rng.next_f32(), Some(vehicle.kind)));
    }
    delivered.write(CarDelivered { value: total });
}

/// Arrestations (amende sur l'argent) et évasions.
fn track_score(
    mut busted: MessageReader<PlayerBusted>,
    wanted: Res<WantedLevel>,
    arrest: Res<Arrest>,
    cinematic: Res<LifeCinematic>,
    mut tracker: ResMut<Tracker>,
    mut score: ResMut<SessionScore>,
    mut money: ResMut<Money>,
) {
    let was_busted = busted.read().count() > 0;
    if was_busted {
        score.busts += 1;
        money.0 = after_fine(money.0);
    }
    let down = cinematic.0.outcome().is_some();
    tracker.died = down || tracker.down;
    tracker.down = down;
    if escaped(
        tracker.prev_stars,
        wanted.stars,
        arrest.0.is_some() || tracker.died,
        was_busted,
    ) {
        score.escapes += 1;
    }
    tracker.prev_stars = wanted.stars;
}

/// Au-dessus de cette hauteur (m), le joueur est à l'étage de l'aérogare ou en vol.
const OFF_THE_GROUND: f32 = 3.0;

/// Où est le joueur, pour la sauvegarde.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Whereabouts<'w, 's> {
    map: Res<'w, MapData>,
    player: Query<'w, 's, (Entity, &'static Transform), With<Player>>,
    /// Voiture, avion ou bateau : tout ce qui se conduit.
    rides: Query<'w, 's, (&'static DrivenBy, &'static Transform), Without<Player>>,
    inside: Res<'w, Inside>,
}

impl Whereabouts<'_, '_> {
    /// Position du joueur, ou de ce qu'il conduit. La sauvegarde ne garde qu'un point au sol :
    /// en vol, sur l'eau ou à l'étage, c'est le point de rue le plus proche.
    fn pos(&self) -> Option<[f32; 2]> {
        // Dans un intérieur (bâti hors de la carte), on enregistre la porte, dehors.
        if let Some(p) = self.inside.0 {
            return Some(p.return_pos.into());
        }
        let (me, tf) = self.player.single().ok()?;
        let at = self
            .rides
            .iter()
            .find(|(d, _)| d.0 == me)
            .map_or(tf.translation, |(_, t)| t.translation);
        let here = [at.x, at.z];
        if at.y < OFF_THE_GROUND && crate::map::is_playable(&self.map, here, 0.0) {
            return Some(here);
        }
        Some(street_near(&self.map, here).unwrap_or(here))
    }
}

/// Un point de rue jouable près de `p`. `is_playable` coûte cher et la sauvegarde passe souvent :
/// on trie d'abord les rues, puis la première qui convient est la bonne.
fn street_near(map: &MapData, p: [f32; 2]) -> Option<[f32; 2]> {
    let mut near: Vec<[f32; 2]> = map
        .roads
        .iter()
        .filter_map(|r| crate::vehicle::nearest_road_point(std::slice::from_ref(r), p, &|_| true))
        .map(|(q, _)| q)
        .collect();
    let dist = |q: &[f32; 2]| Vec2::from(*q).distance_squared(p.into());
    near.sort_by(|a, b| dist(a).total_cmp(&dist(b)));
    near.into_iter()
        .find(|q| crate::map::is_playable(map, *q, STREET_MARGIN))
}

/// Distance (m) aux bords de la ville d'un point de reprise.
const STREET_MARGIN: f32 = 2.0;

fn write_save(
    money: u32,
    hours: f32,
    pos: [f32; 2],
    estate: &Estate,
    gear: Gear,
    done: Option<&Done>,
) {
    let Some(path) = save::path() else {
        warn!("HOME absent : partie non enregistrée");
        return;
    };
    let mut data = SaveData {
        money,
        pos,
        hours,
        properties: Vec::new(),
        garage: Vec::new(),
        gear,
        missions: done.map(|d| d.0.clone()).unwrap_or_default(),
    };
    estate.write_into(&mut data);
    if let Err(e) = save::write(&path, &data) {
        warn!("Partie non enregistrée dans {} : {e}", path.display());
    }
}

/// Sauvegarde automatique : toutes les 30 s et dès que l'argent change. Pas pendant `--bench`
/// (qui ne doit jamais écraser la vraie partie).
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn autosave(
    time: Res<Time<Real>>,
    money: Res<Money>,
    tod: Res<TimeOfDay>,
    estate: Res<Estate>,
    gear: Res<Gear>,
    mut now: MessageReader<SaveNow>,
    mut tracker: ResMut<Tracker>,
    whereabouts: Whereabouts,
    done: Option<Res<Done>>,
    mut left: Local<f32>,
) {
    let asked = now.read().count() > 0;
    if tracker.resume.is_some() || crate::hud::staged() {
        return;
    }
    *left -= time.delta_secs();
    if *left > 0.0 && money.0 == tracker.saved_money && !asked {
        return;
    }
    *left = AUTOSAVE_SECS;
    if let Some(pos) = whereabouts.pos() {
        write_save(money.0, tod.hours, pos, &estate, *gear, done.as_deref());
        tracker.saved_money = money.0;
    }
}

/// Retour au menu principal : dernière sauvegarde avant que le monde ne soit vidé.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(crate) fn save_on_leave(
    money: Res<Money>,
    tod: Res<TimeOfDay>,
    estate: Res<Estate>,
    gear: Res<Gear>,
    tracker: Res<Tracker>,
    whereabouts: Whereabouts,
    done: Option<Res<Done>>,
) {
    if tracker.resume.is_some() || crate::hud::staged() {
        return;
    }
    if let Some(pos) = whereabouts.pos() {
        write_save(money.0, tod.hours, pos, &estate, *gear, done.as_deref());
    }
}

/// Fermeture de la fenêtre en pleine partie.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn save_on_exit(
    mut exit: MessageReader<AppExit>,
    state: Res<State<AppState>>,
    money: Res<Money>,
    tod: Res<TimeOfDay>,
    estate: Res<Estate>,
    gear: Res<Gear>,
    tracker: Res<Tracker>,
    whereabouts: Whereabouts,
    done: Option<Res<Done>>,
) {
    if exit.read().count() == 0
        || *state.get() != AppState::Playing
        || tracker.resume.is_some()
        || crate::hud::staged()
    {
        return;
    }
    if let Some(pos) = whereabouts.pos() {
        write_save(money.0, tod.hours, pos, &estate, *gear, done.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    fn map() -> MapData {
        let path = crate::city::map_file();
        let text = std::fs::read_to_string(path).expect("map présente");
        MapData(serde_json::from_str(&text).expect("map lisible"))
    }

    /// « Continuer » : l'argent de la sauvegarde, une commande du receleur, puis le joueur posé
    /// à la position enregistrée ; « Nouvelle partie » : argent à zéro.
    #[test]
    fn continue_restores_money_hours_and_position_new_game_resets() {
        let map = map();
        let home = crate::city::profile().estates[0].id.as_str();
        let save = SaveData {
            money: 4200,
            pos: [-138.0, 12.0],
            hours: 17.5,
            properties: vec![home.into()],
            garage: vec![format!("{home}:1:0")],
            gear: Gear {
                medkits: 3,
                ..Gear::default()
            },
            missions: Vec::new(),
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<DeliveryRefused>()
            .add_message::<Notice>()
            .insert_resource(map)
            .insert_resource(StartMode::Continue(save.clone()))
            .insert_resource(Money(999))
            .insert_resource(TimeOfDay::default())
            .insert_resource(GameRng(mapgen::rng::XorShift64::new(3)))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<SessionScore>()
            .init_resource::<WantedLevel>()
            .init_resource::<Arrest>()
            .init_resource::<Tracker>()
            .init_resource::<Estate>()
            .init_resource::<Gear>()
            .init_resource::<FenceOrder>()
            .init_resource::<NextState<PlayerMode>>()
            .add_systems(Update, (start_session, resume_position).chain());
        let player = app
            .world_mut()
            .spawn((
                Player,
                Transform::from_xyz(0.0, 0.9, 0.0),
                Position(Vec3::new(0.0, 0.9, 0.0)),
                LinearVelocity(Vec3::new(1.0, 0.0, 0.0)),
            ))
            .id();
        app.update();
        assert_eq!(app.world().resource::<Money>().0, 4200);
        assert_eq!(app.world().resource::<TimeOfDay>().hours, 17.5);
        assert!(app.world().resource::<FenceOrder>().0.is_some());
        let estate = app.world().resource::<Estate>();
        assert!(estate.owns(home), "planque retrouvée");
        assert_eq!(
            app.world().resource::<Gear>().medkits,
            3,
            "objets retrouvés"
        );
        assert_eq!(estate.garage.len(), 1, "voiture rangée retrouvée");
        let tf = app.world().get::<Transform>(player).expect("joueur");
        assert_eq!((tf.translation.x, tf.translation.z), (-138.0, 12.0));
        assert_eq!(tf.translation.y, 0.9, "la hauteur ne change pas");
        let vel = app.world().get::<LinearVelocity>(player).expect("vitesse");
        assert_eq!(vel.0, Vec3::ZERO);
        assert!(
            app.world().resource::<Tracker>().resume.is_none(),
            "une seule fois"
        );

        // Nouvelle partie : argent à zéro, joueur laissé au point de départ.
        *app.world_mut().resource_mut::<StartMode>() = StartMode::New;
        app.world_mut()
            .run_system_once(start_session)
            .expect("démarrage");
        assert_eq!(app.world().resource::<Money>().0, 0);
        assert!(app.world().resource::<Tracker>().resume.is_none());
        assert_eq!(*app.world().resource::<Estate>(), Estate::default());
        assert_eq!(*app.world().resource::<Gear>(), Gear::new_game());
    }
}
