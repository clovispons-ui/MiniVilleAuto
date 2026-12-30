//! Activités annexes (P49) : course de rue chronométrée, livraison, taxi. Elles se lancent par le
//! téléphone (`hud::phone` envoie un `ActivityRequest`) et se rejouent à volonté. Les règles de
//! paiement et de temps sont dans `jobs` ; ici, le déroulement dans le monde Bevy : destination
//! sur la minimap, colonne lumineuse au point visé, client du taxi, textes, gains et records.
//!
//! Une activité ne se lance pas pendant une mission (ni l'inverse). Tant qu'elle dure, le
//! joueur peut l'annuler depuis le téléphone ; quitter la voiture trop longtemps, mourir ou
//! dépasser le temps limite l'arrête aussi.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::jobs::{
    self, CHECKPOINT_RADIUS, ON_FOOT_GRACE, PICKUP_RANGE, RACE_LIMIT_SECS, STOP_RADIUS, STOP_SPEED,
    TRIP_RANGE, race_rough,
};
use super::records::{self, Records};
use super::runner::{Current, Defs, Done, Pending, Points};
use super::script;
use crate::core::{
    AppState, DrivenBy, GameRng, GameSet, Health, MapData, Money, Player, VehicleHealth,
};
use crate::hud::minimap::Waypoint;
use crate::map::{Kerb, streets::Streets};
use crate::npc::walk::WalkMap;
use crate::player::Cutscene;
use crate::player::rig::{Humanoid, RigFactory, look::Look, pose::Act};
use crate::session::{SaveNow, save::MAX_MONEY};
use avian3d::prelude::LinearVelocity;

const NOTICE_SECS: f32 = 7.0;
/// Hauteur et largeur (m) de la colonne lumineuse qui marque le point visé.
const BEACON_HEIGHT: f32 = 40.0;
const BEACON_WIDTH: f32 = 1.4;
/// Marge (m) aux bords de la zone jouable pour les points de ramassage et de dépôt.
const EDGE_MARGIN: f32 = 12.0;
/// Le client du taxi attend sur le trottoir à moins de cette distance (m) du carrefour.
const WAIT_REACH: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Race,
    Delivery,
    Taxi,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Race => "COURSE",
            Self::Delivery => "LIVRAISON",
            Self::Taxi => "TAXI",
        }
    }

    /// Le nom dans une phrase au féminin (« … annulée », « … abandonnée »).
    fn phrase(self) -> &'static str {
        match self {
            Self::Taxi => "COURSE DE TAXI",
            other => other.name(),
        }
    }
}

/// Demande venue du téléphone.
#[derive(Message, Debug, Clone, Copy)]
pub enum ActivityRequest {
    Start(Kind),
    Cancel,
}

/// Ce que le téléphone affiche : mise à jour chaque image par `mission`.
#[derive(Resource, Default, Debug, Clone)]
pub struct PhoneInfo {
    /// Prochaine mission disponible : titre, nom du donneur, position du donneur.
    pub next_mission: Option<(String, String, [f32; 2])>,
    pub race_best: Option<f32>,
    /// Une activité est en cours (on peut l'annuler).
    pub job_running: bool,
    /// Une mission est en cours ou commence : pas d'activité.
    pub mission_busy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Rejoindre la ligne de départ ou le client/colis.
    Approach,
    /// Le chrono tourne.
    Run,
}

pub(super) struct Job {
    kind: Kind,
    phase: Phase,
    /// Course : le circuit (départ en premier). Livraison et taxi : ramassage puis dépôt.
    points: Vec<Vec2>,
    /// Indice du point visé (course : `points[target % len]`, l'arrivée étant à `len`).
    target: usize,
    t: f32,
    off_car: f32,
    start_hp: f32,
    passenger: Option<Entity>,
    /// Distance (m) du ramassage au dépôt.
    trip: f32,
    /// Message à montrer au joueur à la prochaine image (départ, colis récupéré…).
    say: Option<String>,
}

impl Job {
    fn aim(&self) -> Vec2 {
        self.points[self.target % self.points.len()]
    }
}

#[derive(Resource, Default)]
pub(super) struct Activity(pub Option<Job>);

/// Message de fin ou de refus, avec son temps restant d'affichage.
#[derive(Resource, Default)]
struct Notice(Option<(String, f32)>);

/// Où écrire `records.json` (rien pendant `--bench` : il ne doit jamais toucher aux vraies données).
#[derive(Resource, Default)]
pub(crate) struct RecordsFile(Option<std::path::PathBuf>);

impl RecordsFile {
    pub(crate) fn save(&self, records: &Records) {
        if let Some(path) = &self.0
            && let Err(e) = records::write(path, records)
        {
            warn!("records non enregistrés dans {} : {e}", path.display());
        }
    }
}

#[derive(Component)]
struct Beacon;

#[derive(Component)]
struct JobText;

#[derive(Component)]
struct NoticeText;

pub(super) fn plugin(app: &mut App) {
    app.add_message::<ActivityRequest>()
        .init_resource::<Activity>()
        .init_resource::<Records>()
        .init_resource::<RecordsFile>()
        .init_resource::<PhoneInfo>()
        .init_resource::<Notice>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            (handle_requests, hail, run_job, phone_info)
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (move_beacon, update_text)
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(
    mut commands: Commands,
    mut activity: ResMut<Activity>,
    mut records: ResMut<Records>,
    mut file: ResMut<RecordsFile>,
    mut notice: ResMut<Notice>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    *activity = Activity::default();
    *notice = Notice::default();
    file.0 = if crate::hud::staged() {
        None
    } else {
        records::path()
    };
    *records = file.0.as_deref().map(records::read).unwrap_or_default();

    commands.spawn((
        Name::new("Colonne d'activité"),
        Beacon,
        NotShadowCaster,
        DespawnOnExit(AppState::Playing),
        Mesh3d(meshes.add(Cuboid::new(BEACON_WIDTH, BEACON_HEIGHT, BEACON_WIDTH))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(0.2, 0.9, 1.0, 0.35),
            emissive: LinearRgba::rgb(0.3, 2.0, 2.6),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })),
        Transform::from_xyz(0.0, BEACON_HEIGHT / 2.0, 0.0),
        Visibility::Hidden,
    ));
    let base = |top: Val, bottom: Val| Node {
        position_type: PositionType::Absolute,
        top,
        bottom,
        width: percent(100),
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands.spawn((
        Name::new("Texte d'activité"),
        JobText,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(19),
        base(percent(10), auto()),
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(21.0),
            ..default()
        },
        TextColor(Color::srgb(0.6, 0.95, 1.0)),
        TextLayout::justify(Justify::Center),
    ));
    commands.spawn((
        Name::new("Résultat d'activité"),
        NoticeText,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(19),
        base(auto(), percent(20)),
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(24.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.9, 0.45)),
        TextLayout::justify(Justify::Center),
    ));
}

/// Position du joueur (ou de sa voiture) et, s'il conduit, vitesse et santé de la voiture.
struct Me {
    pos: Vec2,
    in_car: bool,
    speed: f32,
    car_hp: f32,
}

fn locate(
    player: (Entity, &Transform),
    driven: &Query<(&DrivenBy, &Transform, &LinearVelocity, &VehicleHealth), Without<Player>>,
) -> Me {
    match driven.iter().find(|(d, ..)| d.0 == player.0) {
        Some((_, t, v, hp)) => Me {
            pos: Vec2::new(t.translation.x, t.translation.z),
            in_car: true,
            speed: Vec2::new(v.0.x, v.0.z).length(),
            car_hp: hp.hp,
        },
        None => Me {
            pos: Vec2::new(player.1.translation.x, player.1.translation.z),
            in_car: false,
            speed: 0.0,
            car_hp: 0.0,
        },
    }
}

type DrivenQ<'w, 's> = Query<
    'w,
    's,
    (
        &'static DrivenBy,
        &'static Transform,
        &'static LinearVelocity,
        &'static VehicleHealth,
    ),
    Without<Player>,
>;

/// Prend en compte les demandes du téléphone : annulation, ou préparation d'une activité.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn handle_requests(
    mut commands: Commands,
    mut requests: MessageReader<ActivityRequest>,
    mut activity: ResMut<Activity>,
    mut notice: ResMut<Notice>,
    mut waypoint: ResMut<Waypoint>,
    map: Res<MapData>,
    (streets, walks, kerb): (Res<Streets>, Option<Res<WalkMap>>, Option<Res<Kerb>>),
    mut rng: ResMut<GameRng>,
    current: Res<Current>,
    pending: Res<Pending>,
    cutscene: Res<Cutscene>,
    player: Single<(Entity, &Transform), With<Player>>,
    driven: DrivenQ,
    mut people: RigFactory,
) {
    for req in requests.read() {
        match *req {
            ActivityRequest::Cancel => {
                if let Some(job) = activity.0.take() {
                    if let Some(p) = job.passenger {
                        commands.entity(p).try_despawn();
                    }
                    waypoint.0 = None;
                    notice.0 = Some((format!("{} annulée.", job.kind.phrase()), NOTICE_SECS));
                }
            }
            ActivityRequest::Start(kind) => {
                if activity.0.is_some() || current.0.is_some() || pending.0.is_some() {
                    notice.0 = Some(("Termine d'abord ce que tu fais.".to_owned(), NOTICE_SECS));
                    continue;
                }
                if cutscene.playing() {
                    continue;
                }
                let me = locate((player.0, player.1), &driven).pos;
                // Le client attend sur le trottoir, tourné vers le carrefour.
                let stand = |corner: Vec2| {
                    let height = |p: Vec2| kerb.as_ref().map_or(0.0, |k| k.height(p.into()));
                    let at = walks
                        .as_ref()
                        .and_then(|w| w.nearest(corner, WAIT_REACH, |p| height(p) > 0.0))
                        .unwrap_or(corner);
                    let y = height(at);
                    let look = (corner - at).normalize_or(Vec2::NEG_Y);
                    // Un personnage regarde vers son +Z.
                    Transform::from_xyz(at.x, y, at.y)
                        .looking_to(Vec3::new(-look.x, 0.0, -look.y), Vec3::Y)
                };
                let Some(job) = prepare(
                    kind,
                    me,
                    &map,
                    &streets,
                    stand,
                    &mut rng,
                    &mut commands,
                    &mut people,
                ) else {
                    notice.0 = Some((
                        "Aucun client pour l'instant, reviens plus tard.".to_owned(),
                        NOTICE_SECS,
                    ));
                    continue;
                };
                waypoint.0 = Some(job.aim().to_array());
                activity.0 = Some(job);
            }
        }
    }
}

/// Choisit les points de l'activité (et pose le client du taxi).
#[allow(clippy::too_many_arguments)]
fn prepare(
    kind: Kind,
    me: Vec2,
    map: &MapData,
    streets: &Streets,
    stand: impl Fn(Vec2) -> Transform,
    rng: &mut GameRng,
    commands: &mut Commands,
    people: &mut RigFactory,
) -> Option<Job> {
    let mut job = Job {
        kind,
        phase: Phase::Approach,
        points: Vec::new(),
        target: 0,
        t: 0.0,
        off_car: 0.0,
        start_hp: 0.0,
        passenger: None,
        trip: 0.0,
        say: None,
    };
    match kind {
        Kind::Race => {
            // Le circuit approximatif est calé sur la route la plus proche de chaque point.
            for &rough in race_rough() {
                let snapped = crate::vehicle::nearest_road_point(&map.roads, rough, &|_| true)
                    .map_or(rough, |(p, _)| p);
                job.points.push(Vec2::from(snapped));
            }
        }
        Kind::Delivery | Kind::Taxi => {
            // Des carrefours où une voiture arrive : pas le fond d'un passage muré.
            let nodes: Vec<[f32; 2]> = streets
                .corners()
                .iter()
                .map(|p| p.to_array())
                .filter(|p| crate::map::is_playable(map, *p, EDGE_MARGIN))
                .collect();
            let pickup = jobs::pick_between(&nodes, me.to_array(), PICKUP_RANGE, rng.next_f32())?;
            let drop = jobs::pick_between(&nodes, pickup, TRIP_RANGE, rng.next_f32())?;
            job.points = vec![Vec2::from(pickup), Vec2::from(drop)];
            job.trip = job.points[0].distance(job.points[1]);
            if kind == Kind::Taxi {
                job.passenger = Some(spawn_passenger(
                    commands,
                    people,
                    stand(job.points[0]),
                    rng.next_f32(),
                ));
            }
        }
    }
    Some(job)
}

/// Le client du taxi : quelqu'un qui attend au bord de la rue, un bras levé.
fn spawn_passenger(
    commands: &mut Commands,
    people: &mut RigFactory,
    at: Transform,
    roll: f32,
) -> Entity {
    let client = people.spawn(commands, Look::civilian((roll * 1000.0) as u64), roll, at);
    commands
        .entity(client)
        .insert((
            Name::new("Client du taxi"),
            Hailing,
            DespawnOnExit(AppState::Playing),
        ))
        .id()
}

/// Quelqu'un qui hèle un taxi.
#[derive(Component)]
struct Hailing;

fn hail(mut people: Query<&mut Humanoid, Added<Hailing>>) {
    for mut person in &mut people {
        person.act = Act::Hail;
    }
}

/// Ce que devient l'activité après un pas de simulation.
#[derive(Debug, PartialEq)]
enum Outcome {
    Going,
    /// Arrêtée sans gain.
    Abandoned(String),
    /// Réussie : gain et message.
    Done {
        pay: u32,
        msg: String,
    },
}

/// Un pas de l'activité : transitions, chrono, abandon, gain. Pure (sans Bevy), testée.
fn step(job: &mut Job, me: &Me, dt: f32, alive: bool, records: &mut Records) -> Outcome {
    let name = job.kind.phrase();
    if !alive {
        return Outcome::Abandoned(format!("{name} abandonnée : tu es à terre."));
    }
    // Course et taxi se font en voiture : à pied trop longtemps, on abandonne.
    if matches!(job.kind, Kind::Race | Kind::Taxi) && job.phase == Phase::Run {
        job.off_car = if me.in_car { 0.0 } else { job.off_car + dt };
        if job.off_car > ON_FOOT_GRACE {
            return Outcome::Abandoned(format!("{name} abandonnée : tu as quitté ta voiture."));
        }
    }
    let near = |job: &Job, radius: f32| me.pos.distance(job.aim()) <= radius;
    let stopped = me.in_car && me.speed < STOP_SPEED;
    match (job.kind, job.phase) {
        (Kind::Race, Phase::Approach) => {
            if near(job, CHECKPOINT_RADIUS) && me.in_car {
                job.phase = Phase::Run;
                job.t = 0.0;
                job.target = 1;
                job.say = Some("TOP DÉPART !".to_owned());
            }
        }
        (Kind::Race, Phase::Run) => {
            job.t += dt;
            if job.t > RACE_LIMIT_SECS {
                return Outcome::Abandoned("COURSE abandonnée : temps limite dépassé.".to_owned());
            }
            if near(job, CHECKPOINT_RADIUS) {
                job.target += 1;
                if job.target > job.points.len() {
                    return finish_race(job, records);
                }
            }
        }
        (Kind::Delivery, Phase::Approach) => {
            if near(job, STOP_RADIUS) {
                job.phase = Phase::Run;
                job.t = 0.0;
                job.target = 1;
                job.say = Some("Colis récupéré : livre-le avant la fin du temps.".to_owned());
            }
        }
        (Kind::Delivery, Phase::Run) => {
            job.t += dt;
            let limit = jobs::delivery_limit(job.trip);
            if job.t > limit {
                return Outcome::Abandoned("LIVRAISON ratée : trop tard.".to_owned());
            }
            if near(job, STOP_RADIUS) {
                let pay = jobs::delivery_payout(job.trip, limit - job.t, limit);
                records.deliveries += 1;
                return Outcome::Done {
                    pay,
                    msg: format!(
                        "LIVRAISON TERMINÉE · +{} €",
                        crate::session::logic::format_money(pay)
                    ),
                };
            }
        }
        (Kind::Taxi, Phase::Approach) => {
            if near(job, STOP_RADIUS) && stopped {
                job.phase = Phase::Run;
                job.t = 0.0;
                job.target = 1;
                job.start_hp = me.car_hp;
                job.say = Some("Client à bord : conduis-le sans casse.".to_owned());
            }
        }
        (Kind::Taxi, Phase::Run) => {
            job.t += dt;
            if near(job, STOP_RADIUS) && stopped {
                let pay = jobs::taxi_fare(job.trip, job.t, job.start_hp - me.car_hp);
                records.fares += 1;
                return Outcome::Done {
                    pay,
                    msg: format!(
                        "COURSE DE TAXI · +{} €",
                        crate::session::logic::format_money(pay)
                    ),
                };
            }
        }
    }
    Outcome::Going
}

fn finish_race(job: &Job, records: &mut Records) -> Outcome {
    let points: Vec<[f32; 2]> = job.points.iter().map(|p| p.to_array()).collect();
    let par = jobs::par_secs(jobs::route_length(&points, true));
    let medal = jobs::medal(job.t, par);
    let pay = jobs::race_payout(medal);
    let record = jobs::is_record(records.race_best, job.t);
    if record {
        records.race_best = Some(job.t);
    }
    records.races += 1;
    Outcome::Done {
        pay,
        msg: format!(
            "COURSE TERMINÉE · {} · {} · +{} €{}",
            jobs::format_time(job.t),
            medal.label(),
            crate::session::logic::format_money(pay),
            if record { " · NOUVEAU RECORD !" } else { "" }
        ),
    }
}

/// Fait avancer l'activité en cours.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run_job(
    mut commands: Commands,
    time: Res<Time>,
    mut activity: ResMut<Activity>,
    mut notice: ResMut<Notice>,
    mut waypoint: ResMut<Waypoint>,
    mut money: ResMut<Money>,
    mut records: ResMut<Records>,
    file: Res<RecordsFile>,
    mut save: MessageWriter<SaveNow>,
    player: Single<(Entity, &Transform, &Health), With<Player>>,
    driven: DrivenQ,
) {
    let dt = time.delta_secs();
    if let Some((_, left)) = notice.0.as_mut() {
        *left -= dt;
        if *left <= 0.0 {
            notice.0 = None;
        }
    }
    let Some(job) = activity.0.as_mut() else {
        return;
    };
    let me = locate((player.0, player.1), &driven);
    let outcome = step(job, &me, dt, player.2.hp > 0.0, &mut records);
    if let Some(say) = job.say.take() {
        notice.0 = Some((say, NOTICE_SECS));
    }
    let msg = match outcome {
        Outcome::Going => {
            // Le client du taxi s'efface une fois à bord (`step` ne touche pas aux entités).
            if job.kind == Kind::Taxi
                && job.phase == Phase::Run
                && let Some(p) = job.passenger.take()
            {
                commands.entity(p).try_despawn();
            }
            waypoint.0 = Some(job.aim().to_array());
            return;
        }
        Outcome::Abandoned(msg) => msg,
        Outcome::Done { pay, msg } => {
            money.0 = money.0.saturating_add(pay).min(MAX_MONEY);
            file.save(&records);
            save.write(SaveNow);
            msg
        }
    };
    if let Some(p) = job.passenger.take() {
        commands.entity(p).try_despawn();
    }
    activity.0 = None;
    waypoint.0 = None;
    notice.0 = Some((msg, NOTICE_SECS));
}

/// Tient à jour ce que le téléphone affiche.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource
fn phone_info(
    defs: Res<Defs>,
    done: Res<Done>,
    points: Res<Points>,
    current: Res<Current>,
    pending: Res<Pending>,
    activity: Res<Activity>,
    records: Res<Records>,
    mut info: ResMut<PhoneInfo>,
) {
    info.next_mission = script::available(&defs.0, &done.0).first().map(|d| {
        (
            d.title.clone(),
            d.giver.name.clone(),
            points.resolve(&d.giver.at).to_array(),
        )
    });
    info.race_best = records.race_best;
    info.job_running = activity.0.is_some();
    info.mission_busy = current.0.is_some() || pending.0.is_some();
}

/// La colonne lumineuse suit le point visé.
fn move_beacon(
    activity: Res<Activity>,
    mut beacon: Single<(&mut Transform, &mut Visibility), With<Beacon>>,
) {
    match activity.0.as_ref() {
        Some(job) => {
            let at = job.aim();
            beacon.0.translation = Vec3::new(at.x, BEACON_HEIGHT / 2.0, at.y);
            beacon.1.set_if_neq(Visibility::Inherited);
        }
        None => {
            beacon.1.set_if_neq(Visibility::Hidden);
        }
    }
}

#[allow(clippy::type_complexity)] // requêtes filtrées de Bevy
fn update_text(
    activity: Res<Activity>,
    records: Res<Records>,
    notice: Res<Notice>,
    mut job_text: Single<&mut Text, (With<JobText>, Without<NoticeText>)>,
    mut notice_text: Single<&mut Text, (With<NoticeText>, Without<JobText>)>,
) {
    let line = activity.0.as_ref().map(|j| {
        let name = j.kind.name();
        match (j.kind, j.phase) {
            (Kind::Race, Phase::Approach) => {
                format!("{name} · rejoins la ligne de départ en voiture")
            }
            (Kind::Race, Phase::Run) => {
                let best = records.race_best.map_or(String::new(), |b| {
                    format!(" · record {}", jobs::format_time(b))
                });
                format!(
                    "{name} · point {}/{} · {}{best}",
                    j.target.min(j.points.len()),
                    j.points.len(),
                    jobs::format_time(j.t)
                )
            }
            (Kind::Delivery, Phase::Approach) => format!("{name} · va chercher le colis"),
            (Kind::Delivery, Phase::Run) => {
                let left = jobs::delivery_limit(j.trip) - j.t;
                format!("{name} · temps restant {}", jobs::format_time(left))
            }
            (Kind::Taxi, Phase::Approach) => {
                format!("{name} · prends ton client, voiture à l'arrêt")
            }
            (Kind::Taxi, Phase::Run) => {
                format!("{name} · dépose ton client · {}", jobs::format_time(j.t))
            }
        }
    });
    let line = line.unwrap_or_default();
    if job_text.0 != line {
        job_text.0 = line;
    }
    let msg = notice.0.as_ref().map_or("", |(m, _)| m.as_str());
    if notice_text.0 != msg {
        notice_text.0 = msg.to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(kind: Kind, points: &[[f32; 2]]) -> Job {
        let points: Vec<Vec2> = points.iter().map(|p| Vec2::from(*p)).collect();
        Job {
            kind,
            phase: Phase::Approach,
            trip: points
                .first()
                .zip(points.last())
                .map_or(0.0, |(a, b)| a.distance(*b)),
            points,
            target: 0,
            t: 0.0,
            off_car: 0.0,
            start_hp: 0.0,
            passenger: None,
            say: None,
        }
    }

    fn at(pos: [f32; 2], in_car: bool, speed: f32, hp: f32) -> Me {
        Me {
            pos: Vec2::from(pos),
            in_car,
            speed,
            car_hp: hp,
        }
    }

    const SQUARE: [[f32; 2]; 4] = [[0.0, 0.0], [300.0, 0.0], [300.0, 300.0], [0.0, 300.0]];

    /// Fait passer le coureur par tous les points d'un circuit `secs` secondes au total.
    fn drive_race(job: &mut Job, records: &mut Records, secs: f32) -> Outcome {
        let car = |p: [f32; 2]| at(p, true, 20.0, 100.0);
        assert_eq!(
            step(job, &car([0.0, 0.0]), 0.1, true, records),
            Outcome::Going
        );
        assert_eq!(job.phase, Phase::Run, "le départ est franchi en voiture");
        let n = job.points.len();
        let leg = secs / n as f32;
        for i in 1..=n {
            let p = job.points[i % n].to_array();
            // Une grosse image : le temps de la portion s'ajoute d'un coup.
            let out = step(job, &car(p), leg, true, records);
            if i == n {
                return out;
            }
            assert_eq!(out, Outcome::Going);
        }
        unreachable!()
    }

    #[test]
    fn a_fast_race_wins_gold_and_sets_a_record_a_slow_one_does_not_beat_it() {
        let mut records = Records::default();
        let par = jobs::par_secs(jobs::route_length(&SQUARE, true));
        let mut first = job(Kind::Race, &SQUARE);
        let Outcome::Done { pay, msg } = drive_race(&mut first, &mut records, par * 0.8) else {
            panic!("la course doit finir");
        };
        assert_eq!(pay, jobs::race_payout(jobs::Medal::Gold));
        assert!(
            msg.contains("OR") && msg.contains("NOUVEAU RECORD"),
            "{msg}"
        );
        assert_eq!((records.races, records.race_best.is_some()), (1, true));
        let best = records.race_best;
        let mut second = job(Kind::Race, &SQUARE);
        let Outcome::Done { pay, msg } = drive_race(&mut second, &mut records, par * 1.3) else {
            panic!("la course doit finir");
        };
        assert_eq!(pay, jobs::race_payout(jobs::Medal::Bronze));
        assert!(!msg.contains("RECORD"), "{msg}");
        assert_eq!(
            (records.races, records.race_best),
            (2, best),
            "le record reste"
        );
    }

    #[test]
    fn the_race_waits_for_a_car_at_the_start_and_gives_up_on_foot_or_late() {
        let mut records = Records::default();
        let mut j = job(Kind::Race, &SQUARE);
        step(
            &mut j,
            &at([0.0, 0.0], false, 0.0, 0.0),
            0.1,
            true,
            &mut records,
        );
        assert_eq!(j.phase, Phase::Approach, "à pied : pas de départ");
        step(
            &mut j,
            &at([0.0, 0.0], true, 5.0, 100.0),
            0.1,
            true,
            &mut records,
        );
        assert_eq!(j.phase, Phase::Run);
        assert_eq!(j.say.as_deref(), Some("TOP DÉPART !"));
        // Quelques secondes à pied passent ; trop longtemps, la course est abandonnée.
        let walk = at([10.0, 0.0], false, 0.0, 0.0);
        assert_eq!(
            step(&mut j, &walk, ON_FOOT_GRACE - 1.0, true, &mut records),
            Outcome::Going
        );
        let out = step(&mut j, &walk, 2.0, true, &mut records);
        assert!(
            matches!(out, Outcome::Abandoned(ref m) if m.contains("quitté")),
            "{out:?}"
        );
        // Retour en voiture : le compteur repart de zéro.
        let mut j = job(Kind::Race, &SQUARE);
        j.phase = Phase::Run;
        j.target = 1;
        step(&mut j, &walk, ON_FOOT_GRACE - 1.0, true, &mut records);
        step(
            &mut j,
            &at([10.0, 0.0], true, 9.0, 100.0),
            0.1,
            true,
            &mut records,
        );
        assert_eq!(j.off_car, 0.0);
        // Temps limite.
        let out = step(
            &mut j,
            &at([10.0, 0.0], true, 9.0, 100.0),
            RACE_LIMIT_SECS + 1.0,
            true,
            &mut records,
        );
        assert!(
            matches!(out, Outcome::Abandoned(ref m) if m.contains("temps limite")),
            "{out:?}"
        );
        // Joueur à terre.
        let mut j = job(Kind::Race, &SQUARE);
        assert!(matches!(
            step(
                &mut j,
                &at([0.0, 0.0], true, 0.0, 100.0),
                0.1,
                false,
                &mut records
            ),
            Outcome::Abandoned(_)
        ));
    }

    #[test]
    fn a_delivery_pays_on_time_and_fails_when_late_even_on_foot() {
        let mut records = Records::default();
        let route = [[0.0, 0.0], [400.0, 0.0]];
        let foot = |p: [f32; 2]| at(p, false, 0.0, 0.0);
        let mut j = job(Kind::Delivery, &route);
        assert_eq!(
            step(&mut j, &foot([200.0, 0.0]), 0.1, true, &mut records),
            Outcome::Going
        );
        assert_eq!(j.phase, Phase::Approach, "loin du colis");
        step(&mut j, &foot([3.0, 0.0]), 0.1, true, &mut records);
        assert_eq!(j.phase, Phase::Run, "colis récupéré à pied");
        let Outcome::Done { pay, .. } = step(&mut j, &foot([398.0, 0.0]), 20.0, true, &mut records)
        else {
            panic!("livré");
        };
        assert!(pay >= 360, "{pay}");
        assert_eq!(records.deliveries, 1);
        // En retard.
        let mut late = job(Kind::Delivery, &route);
        step(&mut late, &foot([0.0, 0.0]), 0.1, true, &mut records);
        let out = step(
            &mut late,
            &foot([100.0, 0.0]),
            jobs::delivery_limit(400.0) + 1.0,
            true,
            &mut records,
        );
        assert!(
            matches!(out, Outcome::Abandoned(ref m) if m.contains("trop tard")),
            "{out:?}"
        );
        assert_eq!(records.deliveries, 1, "pas de compteur pour un échec");
    }

    #[test]
    fn the_taxi_only_boards_and_drops_when_stopped_and_the_tip_shrinks_with_damage() {
        let mut records = Records::default();
        let route = [[0.0, 0.0], [400.0, 0.0]];
        let mut j = job(Kind::Taxi, &route);
        step(
            &mut j,
            &at([2.0, 0.0], true, 12.0, 100.0),
            0.1,
            true,
            &mut records,
        );
        assert_eq!(j.phase, Phase::Approach, "trop vite pour embarquer");
        step(
            &mut j,
            &at([2.0, 0.0], false, 0.0, 0.0),
            0.1,
            true,
            &mut records,
        );
        assert_eq!(j.phase, Phase::Approach, "à pied : le taxi n'embarque pas");
        step(
            &mut j,
            &at([2.0, 0.0], true, 0.5, 100.0),
            0.1,
            true,
            &mut records,
        );
        assert_eq!(j.phase, Phase::Run);
        assert_eq!(j.start_hp, 100.0);
        // Arrivée trop vite : pas de dépose.
        assert_eq!(
            step(
                &mut j,
                &at([398.0, 0.0], true, 10.0, 100.0),
                30.0,
                true,
                &mut records
            ),
            Outcome::Going
        );
        // Arrêté, sans casse : le pourboire de la course vive est gardé.
        let mut clean = job(Kind::Taxi, &route);
        clean.phase = Phase::Run;
        clean.start_hp = 100.0;
        clean.target = 1;
        let Outcome::Done { pay: tip, .. } = step(
            &mut clean,
            &at([398.0, 0.0], true, 0.5, 100.0),
            40.0,
            true,
            &mut records,
        ) else {
            panic!("déposé");
        };
        let mut wrecked = job(Kind::Taxi, &route);
        wrecked.phase = Phase::Run;
        wrecked.start_hp = 100.0;
        wrecked.target = 1;
        let Outcome::Done { pay: no_tip, .. } = step(
            &mut wrecked,
            &at([398.0, 0.0], true, 0.5, 20.0),
            40.0,
            true,
            &mut records,
        ) else {
            panic!("déposé");
        };
        assert!(tip > no_tip, "{tip} > {no_tip}");
        assert_eq!(records.fares, 2);
    }
}
