//! Moteur de missions (P47) : donneurs, déroulement des étapes, chrono, échec et récompense.
//! Les missions viennent de `script` (JSON) ; ici, tout ce qui touche au monde Bevy.
//!
//! Un donneur est une figure en boîtes avec un « ! » jaune qui tourne au-dessus de la tête et un
//! disque jaune sur la minimap. À pied, à moins de `TALK_RANGE` mètres, la touche E lance la
//! mission. Une étape qui échoue (temps écoulé, joueur à terre, voiture détruite) recommence
//! après `RETRY_SECS`. Les missions terminées sont enregistrées avec la partie (`Done`).

use avian3d::prelude::*;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::script::{self, Clock, Goal, MissionDef, Place};
use super::thugs::{Thug, spawn_thug};
use crate::core::{
    AppState, DrivenBy, GameRng, GameSet, Health, MapData, Model, Money, Parked, Player,
    PlayerAction, PlayerBusted, PlayerMode, VehicleHealth, WantedLevel,
};
use crate::hud::minimap::{MissionMarks, Waypoint};
use crate::input::offers::PRIORITY_PLACE;
use crate::input::{Action, Offers};
use crate::interior::{Inside, InteractSet};
use crate::player::rig::{Humanoid, RigFactory, look::Look, pose::Act};
use crate::player::{Cutscene, Shot, VehicleTransition};
use crate::session::{SaveNow, StartMode, save::MAX_MONEY};
use crate::vehicle::catalog::{self, SPECS};
use crate::vehicle::doors::DoorIntent;

/// On parle à un donneur à moins de cette distance (m).
const TALK_RANGE: f32 = 3.5;
/// Durée du bandeau d'une mission échouée (s).
const FAILED_SECS: f32 = 6.0;
/// Pause après un échec, avant de recommencer l'étape (s).
const RETRY_SECS: f32 = 3.0;
/// Une voiture à voler est cherchée parmi les voitures garées à cette distance du point (m).
const CAR_SEARCH: f32 = 60.0;
/// Les voyous apparaissent à ce rapport du rayon de l'étape, face au centre.
const THUG_RING: f32 = 0.7;
/// Un donneur se tourne vers le joueur à moins de cette distance (m).
const FACE_RANGE: f32 = 14.0;
/// Le personnage à retrouver se tient au plus à cette distance du point de l'étape (m).
const MEET_RANGE: f32 = 25.0;
const MARK_HEIGHT: f32 = 2.7;
const MARK_BOB: f32 = 0.12;
const MARK_SPIN: f32 = 1.6;
/// Amortissement d'une voiture garée, comme celles de `vehicle::parked`.
const PARKED_LINEAR_DAMPING: f32 = 4.0;
const PARKED_ANGULAR_DAMPING: f32 = 6.0;

/// Les missions du jeu.
#[derive(Resource, Default)]
pub(super) struct Defs(pub Vec<MissionDef>);

/// Identifiants des missions terminées dans cette partie (enregistrés par `session`).
#[derive(Resource, Default)]
pub(crate) struct Done(pub Vec<String>);

/// Points nommés des fichiers JSON (`"garage"`, `"hospital"`, `"spawn"`).
#[derive(Resource, Default)]
pub(super) struct Points {
    garage: Vec2,
    hospital: Vec2,
    spawn: Vec2,
}

impl Points {
    pub(super) fn resolve(&self, place: &Place) -> Vec2 {
        match place {
            Place::Xz([x, z]) => Vec2::new(*x, *z),
            Place::Named(name) => match name.as_str() {
                "garage" => self.garage,
                "hospital" => self.hospital,
                "spawn" => self.spawn,
                other => {
                    warn!("mission : lieu inconnu « {other} », le point d'apparition est utilisé");
                    self.spawn
                }
            },
        }
    }
}

/// La mission en cours.
#[derive(Resource, Default)]
pub(crate) struct Current(pub(super) Option<Run>);

impl Current {
    pub(crate) fn running(&self) -> bool {
        self.0.is_some()
    }
}

pub(super) struct Run {
    def: usize,
    step: usize,
    /// Temps passé sur l'étape (s).
    t: f32,
    attempts: u32,
    /// L'étape a été mise en place (voiture posée, voyous apparus…).
    entered: bool,
    /// Pause avant de recommencer (décomptée quand le joueur est debout).
    retry: f32,
    car: Option<Entity>,
    thugs: Vec<Entity>,
}

/// Messages à l'écran : bandeau d'échec et invite « E : parler ».
/// Mission dont la scène d'introduction est en cours (elle démarre quand la scène se termine).
#[derive(Resource, Default)]
pub(super) struct Pending(pub Option<usize>);

#[derive(Resource, Default)]
struct Screen {
    banner: Option<(String, f32)>,
    prompt: Option<String>,
}

/// Un donneur de mission : l'indice de sa mission, s'il est disponible, et si l'étape en cours
/// demande d'aller le voir (il est là, sans « ! »).
#[derive(Component)]
struct Giver {
    def: usize,
    active: bool,
    present: bool,
}

/// Le « ! » qui tourne au-dessus d'un donneur.
#[derive(Component)]
struct GiverMark;

/// La voiture que le joueur doit voler puis livrer.
#[derive(Component)]
pub(crate) struct MissionCar;

#[derive(Component)]
struct ObjectiveText;

#[derive(Component)]
struct BannerText;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Defs>()
        .init_resource::<Offers>()
        .init_resource::<Done>()
        .init_resource::<Points>()
        .init_resource::<Current>()
        .init_resource::<Pending>()
        .init_resource::<Screen>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            (
                refresh_givers,
                face_player,
                crate::map::feet_on_kerb::<Giver>,
                begin_run,
                enter_step,
                run_mission,
            )
                .chain()
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            talk.in_set(InteractSet)
                .in_set(GameSet::Input)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (spin_marks, update_text)
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource
fn setup(
    mut commands: Commands,
    map: Res<MapData>,
    mut defs: ResMut<Defs>,
    mut done: ResMut<Done>,
    mut points: ResMut<Points>,
    mut current: ResMut<Current>,
    mut pending: ResMut<Pending>,
    mut screen: ResMut<Screen>,
    mut people: RigFactory,
    start: Res<StartMode>,
) {
    defs.0 = script::load_all();
    done.0 = match &*start {
        StartMode::New => Vec::new(),
        StartMode::Continue(save) => save.missions.clone(),
    };
    *current = Current::default();
    *pending = Pending::default();
    *screen = Screen::default();
    *points = Points {
        garage: Vec2::from(map.garage),
        hospital: Vec2::from(map.hospital),
        spawn: Vec2::from(map.spawn),
    };

    let cube = people.meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let gold = people.materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.85, 0.15),
        emissive: LinearRgba::rgb(3.0, 2.2, 0.2),
        ..default()
    });
    for (i, def) in defs.0.iter().enumerate() {
        let at = points.resolve(&def.giver.at);
        let part = |c: Vec3, size: Vec3| {
            (
                Mesh3d(cube.clone()),
                MeshMaterial3d(gold.clone()),
                Transform::from_translation(c).with_scale(size),
            )
        };
        let giver = people.spawn(
            &mut commands,
            Look::civilian(101 + 13 * i as u64),
            0.37 * i as f32,
            Transform::from_xyz(at.x, 0.0, at.y),
        );
        commands.entity(giver).insert((
            Name::new(format!("Donneur : {}", def.giver.name)),
            Giver {
                def: i,
                active: false,
                present: false,
            },
            DespawnOnExit(AppState::Playing),
            Visibility::Hidden,
        ));
        commands.spawn((
            GiverMark,
            Transform::from_xyz(0.0, MARK_HEIGHT, 0.0),
            Visibility::default(),
            ChildOf(giver),
            children![
                part(Vec3::new(0.0, 0.2, 0.0), Vec3::new(0.16, 0.5, 0.16)),
                part(Vec3::new(0.0, -0.18, 0.0), Vec3::new(0.16, 0.16, 0.16)),
            ],
        ));
    }

    let base = |top: Val, bottom: Val| Node {
        position_type: PositionType::Absolute,
        top,
        bottom,
        width: percent(100),
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands.spawn((
        Name::new("Texte de mission"),
        ObjectiveText,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(19),
        base(percent(10), auto()),
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(21.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.9, 0.45)),
        TextLayout::justify(Justify::Center),
    ));
    commands.spawn((
        Name::new("Bandeau de mission"),
        BannerText,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(19),
        base(auto(), percent(14)),
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(23.0),
            ..default()
        },
        TextColor(Color::WHITE),
        TextLayout::justify(Justify::Center),
    ));
}

/// Un donneur est visible tant que sa mission est disponible et que rien n'est en cours (mission
/// ou activité), ou quand l'étape en cours envoie le joueur le voir (« Retrouve Mireille »).
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
fn refresh_givers(
    defs: Res<Defs>,
    done: Res<Done>,
    points: Res<Points>,
    current: Res<Current>,
    pending: Res<Pending>,
    activity: Res<super::activity::Activity>,
    cutscene: Res<Cutscene>,
    mut marks: ResMut<MissionMarks>,
    mut givers: Query<(&mut Giver, &mut Visibility, &Transform)>,
    mut exclamations: Query<(&ChildOf, &mut Visibility), (With<GiverMark>, Without<Giver>)>,
) {
    let free = current.0.is_none() && pending.0.is_none() && activity.0.is_none();
    let open = script::available(&defs.0, &done.0);
    let step = current
        .0
        .as_ref()
        .and_then(|run| defs.0.get(run.def)?.steps.get(run.step));
    marks.0.clear();
    let mut met: Option<String> = None;
    for (mut giver, mut vis, tf) in &mut givers {
        let name = defs.0.get(giver.def).map_or("", |d| d.giver.name.as_str());
        let expected = step.is_some_and(|s| {
            let at = Vec2::new(tf.translation.x, tf.translation.z);
            awaits(s, points.as_ref(), name, at)
        });
        // Il reste là pendant la scène de fin ; un même personnage donne plusieurs missions, un
        // seul de ses corps se montre.
        let lingers = giver.present && current.0.is_none() && cutscene.playing();
        let present = (expected || lingers) && met.as_deref() != Some(name);
        if present {
            met = Some(name.to_owned());
        }
        if giver.present != present {
            giver.present = present;
        }
        let active = free
            && defs
                .0
                .get(giver.def)
                .is_some_and(|d| open.iter().any(|o| o.id == d.id));
        if giver.active != active {
            giver.active = active;
        }
        vis.set_if_neq(if active || present {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if active {
            marks.0.push([tf.translation.x, tf.translation.z]);
        }
    }
    for (parent, mut vis) in &mut exclamations {
        let on = givers.get(parent.parent()).is_ok_and(|(g, ..)| g.active);
        vis.set_if_neq(if on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// L'étape envoie-t-elle le joueur voir ce personnage, qui se tient en `at` ? Son prénom est dans
/// la consigne et le point visé est à côté de lui.
fn awaits(step: &script::Step, points: &Points, name: &str, at: Vec2) -> bool {
    let (Goal::Goto { at: place, .. } | Goal::Deliver { at: place, .. }) = &step.goal else {
        return false;
    };
    let first = name.split_whitespace().next().unwrap_or_default();
    !first.is_empty()
        && step.text.contains(first)
        && points.resolve(place).distance(at) <= MEET_RANGE
}

/// Un donneur proche se tourne vers le joueur (à pied ou en voiture : sa position gelée suffit).
fn face_player(
    player: Single<&Transform, With<Player>>,
    mut givers: Query<(&Giver, &mut Transform, &mut Humanoid), Without<Player>>,
) {
    for (giver, mut tf, mut person) in &mut givers {
        let to = player.translation - tf.translation;
        let flat = Vec3::new(to.x, 0.0, to.z);
        let near = (giver.active || giver.present) && flat.length() < FACE_RANGE;
        if near && flat.length() > 0.1 {
            tf.look_to(-flat, Vec3::Y); // le modèle regarde vers +Z
        }
        person.act = if near { Act::Talk } else { Act::Free };
    }
}

/// À pied, près d'un donneur disponible : invite, puis E lance la mission.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource
fn talk(
    mut keys: ResMut<ButtonInput<Action>>,
    action: Res<PlayerAction>,
    boarding: Res<VehicleTransition>,
    inside: Res<Inside>,
    mode: Res<State<PlayerMode>>,
    defs: Res<Defs>,
    player: Single<&Transform, With<Player>>,
    givers: Query<(&Giver, &Transform), Without<Player>>,
    current: Res<Current>,
    activity: Res<super::activity::Activity>,
    mut pending: ResMut<Pending>,
    mut cutscene: ResMut<Cutscene>,
    mut screen: ResMut<Screen>,
    mut offers: ResMut<Offers>,
) {
    screen.prompt = None;
    if current.0.is_some()
        || pending.0.is_some()
        || activity.0.is_some()
        || cutscene.playing()
        || inside.0.is_some()
        || action.pose.incapacitated()
        || boarding.running()
        || *mode.get() != PlayerMode::OnFoot
    {
        return;
    }
    let me = Vec2::new(player.translation.x, player.translation.z);
    let near = givers
        .iter()
        .filter(|(g, _)| g.active)
        .map(|(g, tf)| {
            (
                (g, tf),
                Vec2::new(tf.translation.x, tf.translation.z).distance(me),
            )
        })
        .filter(|(_, d)| *d <= TALK_RANGE)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let Some(((giver, giver_tf), _)) = near else {
        return;
    };
    let Some(def) = defs.0.get(giver.def) else {
        return;
    };
    screen.prompt = Some(format!(
        "E : parler à {} ({})",
        def.giver.name, def.giver.role
    ));
    offers.offer(
        Action::Interact,
        PRIORITY_PLACE,
        format!("Parler à {}", def.giver.name),
    );
    if keys.just_pressed(Action::Interact) {
        keys.clear_just_pressed(Action::Interact);
        screen.prompt = None;
        let shot = Shot::around(giver_tf.translation.with_y(0.0), 0.5);
        cutscene.play(&script::lines(&def.intro), Some(shot));
        pending.0 = Some(giver.def);
    }
}

/// L'introduction est finie : la mission commence.
fn begin_run(cutscene: Res<Cutscene>, mut pending: ResMut<Pending>, mut current: ResMut<Current>) {
    let Some(def) = pending.0 else { return };
    if cutscene.playing() {
        return;
    }
    pending.0 = None;
    current.0 = Some(Run {
        def,
        step: 0,
        t: 0.0,
        attempts: 0,
        entered: false,
        retry: 0.0,
        car: None,
        thugs: Vec::new(),
    });
}

/// Met en place l'étape qui commence : voiture à voler, voyous, recherche de police.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn enter_step(
    mut commands: Commands,
    defs: Res<Defs>,
    points: Res<Points>,
    mut current: ResMut<Current>,
    parked: Query<
        (
            Entity,
            &Transform,
            &Model,
            &VehicleHealth,
            Option<&DoorIntent>,
        ),
        With<Parked>,
    >,
    old_cars: Query<Entity, With<MissionCar>>,
    fleet: Res<crate::vehicle::fleet::Fleet>,
    mut people: RigFactory,
    spatial: SpatialQuery,
    mut rng: ResMut<GameRng>,
    mut wanted: ResMut<WantedLevel>,
) {
    let Some(run) = current.0.as_mut() else {
        return;
    };
    if run.entered || run.retry > 0.0 {
        return;
    }
    let Some(step) = defs.0.get(run.def).and_then(|d| d.steps.get(run.step)) else {
        return;
    };
    match &step.goal {
        Goal::Steal { model, near } => {
            for e in &old_cars {
                commands.entity(e).remove::<MissionCar>();
            }
            let near = points.resolve(near);
            let wanted_name = model.to_lowercase();
            // Une épave se ferait « détruire » aussitôt : la mission échouerait sans fin.
            let matching = parked
                .iter()
                .filter(|(_, _, m, hp, _)| {
                    hp.hp > 0.0
                        && SPECS[m.spec]
                            .full_name()
                            .to_lowercase()
                            .contains(&wanted_name)
                })
                .map(|(e, tf, ..)| (e, Vec2::new(tf.translation.x, tf.translation.z)))
                .map(|(e, p)| (e, p.distance(near)))
                .filter(|(_, d)| *d <= CAR_SEARCH)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((e, _)) = matching {
                commands.entity(e).insert(MissionCar);
                run.car = Some(e);
            } else if let Some(spec) = script::spec_index(model) {
                // Aucune voiture du bon modèle près du point : on remplace la plus proche, mais
                // jamais celle où le joueur est en train de monter (il disparaîtrait avec elle).
                let spot = parked
                    .iter()
                    .filter(|(.., door)| door.is_none_or(|d| !d.busy))
                    .map(|(e, tf, ..)| {
                        let p = Vec2::new(tf.translation.x, tf.translation.z);
                        let f = tf.forward();
                        (e, p, Vec2::new(f.x, f.z))
                    })
                    .min_by(|a, b| a.1.distance(near).total_cmp(&b.1.distance(near)));
                let (pos, dir) = match spot {
                    Some((e, p, d)) if p.distance(near) <= CAR_SEARCH => {
                        commands.entity(e).despawn();
                        (p, d)
                    }
                    _ => (near, Vec2::X),
                };
                let paint = catalog::pick_paint(SPECS[spec].brand, rng.next_f32(), rng.next_f32());
                let car =
                    crate::vehicle::civilian::spawn(&mut commands, &fleet, spec, paint, pos, dir);
                commands.entity(car).insert((
                    Parked,
                    MissionCar,
                    LinearDamping(PARKED_LINEAR_DAMPING),
                    AngularDamping(PARKED_ANGULAR_DAMPING),
                ));
                run.car = Some(car);
            }
        }
        Goal::Eliminate { count, at, radius } => {
            let center = points.resolve(at);
            let filter = SpatialQueryFilter::from_mask(crate::core::GameLayer::Building);
            run.thugs.clear();
            for k in 0..*count {
                let angle = std::f32::consts::TAU * (k as f32 + 0.5) / *count as f32;
                let dir = Vec2::from_angle(angle);
                let mut reach = radius * THUG_RING;
                // Un mur entre le centre et le point : on s'arrête avant lui.
                if let Ok(ray) = Dir3::new(Vec3::new(dir.x, 0.0, dir.y))
                    && let Some(hit) = spatial.cast_ray(
                        Vec3::new(center.x, 1.0, center.y),
                        ray,
                        reach,
                        true,
                        &filter,
                    )
                {
                    reach = (hit.distance - 1.5).max(0.0);
                }
                let p = center + dir * reach;
                let e = spawn_thug(&mut commands, &mut people, Vec3::new(p.x, 0.0, p.y));
                run.thugs.push(e);
            }
        }
        Goal::LoseCops { stars } => {
            if *stars > wanted.stars {
                wanted.stars = *stars;
                wanted.seen_timer = 0.0;
            }
        }
        Goal::Goto { .. } | Goal::Deliver { .. } => {}
    }
    run.entered = true;
    run.t = 0.0;
}

/// Raison d'abandonner toute la mission : pris ou abattu alors qu'il fallait semer la police.
fn lost_to_cops(goal: &Goal, alive: bool, caught: bool) -> Option<&'static str> {
    if !matches!(goal, Goal::LoseCops { .. }) {
        None
    } else if caught {
        Some("la police t'a arrêté")
    } else {
        (!alive).then_some("la police t'a eu")
    }
}

/// Ce qu'est devenue la voiture de la mission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CarState {
    Fine,
    /// Épave.
    Wrecked,
    /// Elle n'existe plus : saisie à l'arrestation, par exemple.
    Gone,
}

/// Raison d'un échec d'étape, ou `None` si tout va bien.
fn failure(
    alive: bool,
    clock: Clock,
    goal: &Goal,
    car: CarState,
    waited: f32,
) -> Option<&'static str> {
    if !alive {
        return Some("tu es à terre");
    }
    if clock == Clock::Over {
        return Some("le temps est écoulé");
    }
    let needs_car = matches!(goal, Goal::Steal { .. } | Goal::Deliver { .. });
    // La voiture posée à l'instant n'est visible des requêtes qu'à l'image suivante.
    if !needs_car || waited <= 0.5 {
        return None;
    }
    match car {
        CarState::Fine => None,
        CarState::Wrecked => Some("la voiture est détruite"),
        CarState::Gone => Some("la voiture est perdue"),
    }
}

/// Fait avancer la mission : réussite d'étape, échec (on recommence), fin et récompense.
/// Ce que `run_mission` montre au joueur : bandeau d'échec, scène de fin, mode de déplacement.
#[derive(SystemParam)]
struct Presentation<'w> {
    screen: ResMut<'w, Screen>,
    cutscene: ResMut<'w, Cutscene>,
    mode: Res<'w, State<PlayerMode>>,
    boarding: Res<'w, VehicleTransition>,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn run_mission(
    mut commands: Commands,
    time: Res<Time>,
    defs: Res<Defs>,
    points: Res<Points>,
    mut done: ResMut<Done>,
    mut current: ResMut<Current>,
    mut ui: Presentation,
    player: Single<(Entity, &Transform, &Health), With<Player>>,
    driven: Query<(&DrivenBy, &Transform), Without<Player>>,
    mission_cars: Query<
        (&Transform, &VehicleHealth, Option<&DrivenBy>),
        (With<MissionCar>, Without<Player>),
    >,
    thugs: Query<(&Thug, &Transform), Without<Player>>,
    wanted: Res<WantedLevel>,
    mut money: ResMut<Money>,
    mut save: MessageWriter<SaveNow>,
    mut waypoint: ResMut<Waypoint>,
    mut busted: MessageReader<PlayerBusted>,
) {
    let caught = busted.read().count() > 0;
    let Some(run) = current.0.as_mut() else {
        return;
    };
    let Some(def) = defs.0.get(run.def) else {
        current.0 = None;
        return;
    };
    let dt = time.delta_secs();
    let alive = player.2.hp > 0.0;
    // La mort et l'arrestation effacent les étoiles : ce n'est pas « semer la police ».
    if let Some(reason) = lost_to_cops(&def.steps[run.step].goal, alive, caught) {
        for e in run.thugs.drain(..) {
            commands.entity(e).try_despawn();
        }
        ui.screen.banner = Some((
            format!(
                "Mission échouée : {reason}. Retourne voir {}.",
                def.giver.name
            ),
            FAILED_SECS,
        ));
        // La voiture redevient une voiture volée comme une autre : le receleur la prend.
        if let Some(car) = run.car {
            commands.entity(car).try_remove::<MissionCar>();
        }
        waypoint.0 = None;
        current.0 = None;
        return;
    }
    if run.retry > 0.0 {
        if alive {
            run.retry -= dt;
        }
        return;
    }
    if !run.entered {
        return;
    }
    let first_frame = run.t == 0.0;
    run.t += dt;
    let step = &def.steps[run.step];
    let me3 = driven
        .iter()
        .find(|(d, _)| d.0 == player.0)
        .map_or(player.1.translation, |(_, t)| t.translation);
    let me = Vec2::new(me3.x, me3.z);
    let car = run.car.and_then(|c| mission_cars.get(c).ok());
    let car_state = match car {
        None => CarState::Gone,
        Some((_, hp, _)) if hp.hp <= 0.0 => CarState::Wrecked,
        Some(_) => CarState::Fine,
    };
    let car_driven = car.is_some_and(|(_, _, d)| d.is_some_and(|d| d.0 == player.0));
    let car_pos = car.map(|(t, ..)| Vec2::new(t.translation.x, t.translation.z));

    if let Some(reason) = failure(
        alive,
        script::clock(step.limit_secs, run.t),
        &step.goal,
        car_state,
        run.t,
    ) {
        for e in run.thugs.drain(..) {
            commands.entity(e).try_despawn();
        }
        let car_alive = car_state == CarState::Fine;
        run.step = script::restart_index(&def.steps, run.step, car_alive);
        run.t = 0.0;
        run.entered = false;
        run.attempts += 1;
        run.retry = RETRY_SECS;
        ui.screen.banner = Some((
            format!("Échec : {reason}. L'étape recommence."),
            RETRY_SECS + 1.0,
        ));
        waypoint.0 = None;
        return;
    }

    let dead_thugs = run
        .thugs
        .iter()
        .filter(|e| !thugs.get(**e).is_ok_and(|(t, _)| !t.is_down()))
        .count();
    let reached = match &step.goal {
        Goal::Goto { at, radius } => {
            let c = points.resolve(at);
            script::reached(me.to_array(), c.to_array(), *radius)
        }
        Goal::Steal { .. } => car_driven,
        Goal::Deliver { at, radius } => {
            let c = points.resolve(at);
            car_driven
                && car_pos.is_some_and(|p| script::reached(p.to_array(), c.to_array(), *radius))
        }
        Goal::Eliminate { .. } => dead_thugs >= run.thugs.len(),
        Goal::LoseCops { .. } => wanted.stars == 0 && run.t > 1.0,
    };

    // Destination affichée sur la minimap et la carte.
    let aim = match &step.goal {
        Goal::Goto { at, .. } | Goal::Deliver { at, .. } => {
            if matches!(step.goal, Goal::Deliver { .. }) && !car_driven {
                car_pos
            } else {
                Some(points.resolve(at))
            }
        }
        Goal::Steal { .. } => car_pos,
        Goal::Eliminate { at, .. } => thugs
            .iter()
            .filter(|(t, _)| !t.is_down())
            .map(|(_, tf)| Vec2::new(tf.translation.x, tf.translation.z))
            .min_by(|a, b| a.distance(me).total_cmp(&b.distance(me)))
            .or(Some(points.resolve(at))),
        Goal::LoseCops { .. } => None,
    };
    // Semer la police n'a pas de but : la destination que le joueur pose sur la carte reste.
    if !matches!(step.goal, Goal::LoseCops { .. }) || first_frame {
        waypoint.0 = aim.map(|v| v.to_array());
    }

    if !reached {
        return;
    }
    run.step += 1;
    run.t = 0.0;
    run.entered = false;
    run.thugs.clear();
    if run.step < def.steps.len() {
        return;
    }
    // Mission accomplie.
    money.0 = money.0.saturating_add(def.reward).min(MAX_MONEY);
    save.write(SaveNow);
    let mut lines = script::lines(&def.outro);
    lines.push(format!(
        "MISSION RÉUSSIE · +{} €",
        crate::session::logic::format_money(def.reward)
    ));
    // En voiture, on ne fige pas le jeu : sous-titres seuls.
    // En train de monter en voiture, il conduirait sans rien voir.
    let shot = (*ui.mode.get() == PlayerMode::OnFoot && !ui.boarding.running())
        .then(|| Shot::around(player.1.translation.with_y(0.0), -0.5));
    ui.cutscene.play(&lines, shot);
    done.0.push(def.id.clone());
    waypoint.0 = None;
    current.0 = None;
}

fn spin_marks(time: Res<Time>, mut marks: Query<&mut Transform, With<GiverMark>>) {
    let t = time.elapsed_secs();
    for mut tf in &mut marks {
        tf.translation.y = MARK_HEIGHT + (t * 2.0).sin() * MARK_BOB;
        tf.rotation = Quat::from_rotation_y(t * MARK_SPIN);
    }
}

fn clock_text(secs: f32) -> String {
    let s = secs.ceil().max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

#[allow(clippy::type_complexity)] // requêtes filtrées de Bevy
fn update_text(
    time: Res<Time>,
    defs: Res<Defs>,
    current: Res<Current>,
    mut screen: ResMut<Screen>,
    thugs: Query<&Thug>,
    mut objective: Single<&mut Text, (With<ObjectiveText>, Without<BannerText>)>,
    mut banner: Single<(&mut Text, &mut Node), (With<BannerText>, Without<ObjectiveText>)>,
) {
    if let Some((_, left)) = screen.banner.as_mut() {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            screen.banner = None;
        }
    }
    let line = current.0.as_ref().and_then(|run| {
        let def = defs.0.get(run.def)?;
        let step = def.steps.get(run.step)?;
        let mut s = format!(
            "MISSION · {}  ({}/{})\n{}",
            def.title,
            run.step + 1,
            def.steps.len(),
            step.text
        );
        if let Goal::Eliminate { count, .. } = &step.goal {
            let down = run
                .thugs
                .iter()
                // Un corps qui a disparu compte toujours.
                .filter(|e| !thugs.get(**e).is_ok_and(|t| !t.is_down()))
                .count();
            s += &format!(" · {}/{count}", down.min(*count as usize));
        }
        match script::clock(step.limit_secs, run.t) {
            Clock::Left(left) => s += &format!(" · {}", clock_text(left)),
            Clock::Over | Clock::Free => {}
        }
        Some(s)
    });
    let line = line.unwrap_or_default();
    if objective.0 != line {
        objective.0 = line;
    }
    let msg = screen
        .banner
        .as_ref()
        .map(|(m, _)| m.clone())
        .or_else(|| screen.prompt.clone())
        .unwrap_or_default();
    if banner.0.0 != msg {
        banner.0.0 = msg;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    #[test]
    fn being_caught_is_not_losing_the_police() {
        let lose = Goal::LoseCops { stars: 3 };
        assert_eq!(lost_to_cops(&lose, true, false), None);
        assert!(lost_to_cops(&lose, true, true).is_some(), "arrêté");
        assert!(lost_to_cops(&lose, false, false).is_some(), "abattu");
        let goto = Goal::Goto {
            at: Place::Xz([0.0, 0.0]),
            radius: 5.0,
        };
        assert_eq!(lost_to_cops(&goto, false, true), None, "l'étape se rejoue");
    }

    #[test]
    fn failure_reasons_come_in_priority_order() {
        let goto = Goal::Goto {
            at: Place::Xz([0.0, 0.0]),
            radius: 5.0,
        };
        let deliver = Goal::Deliver {
            at: Place::Xz([0.0, 0.0]),
            radius: 5.0,
        };
        let (fine, wreck) = (CarState::Fine, CarState::Wrecked);
        assert_eq!(failure(true, Clock::Free, &goto, fine, 3.0), None);
        assert_eq!(
            failure(false, Clock::Over, &goto, fine, 3.0),
            Some("tu es à terre")
        );
        assert_eq!(
            failure(true, Clock::Over, &goto, fine, 3.0),
            Some("le temps est écoulé")
        );
        // La voiture ne compte que pour le vol et la livraison, et pas dans la première demi-seconde.
        assert_eq!(failure(true, Clock::Free, &goto, wreck, 3.0), None);
        assert_eq!(failure(true, Clock::Free, &deliver, wreck, 0.1), None);
        assert_eq!(
            failure(true, Clock::Free, &deliver, wreck, 3.0),
            Some("la voiture est détruite")
        );
        assert_eq!(
            failure(true, Clock::Free, &deliver, CarState::Gone, 3.0),
            Some("la voiture est perdue"),
            "saisie à l'arrestation : elle n'est pas détruite"
        );
    }

    /// « Retrouve Mireille » : elle est au point de l'étape. « Rends-toi à… » n'attend personne.
    #[test]
    fn the_person_to_meet_is_there() {
        let step = |text: &str| script::Step {
            text: text.to_owned(),
            goal: Goal::Goto {
                at: Place::Xz([10.0, 0.0]),
                radius: 5.0,
            },
            limit_secs: None,
        };
        let points = Points::default();
        let name = "Mireille Castan";
        let near = Vec2::new(16.0, 0.0);
        assert!(awaits(&step("Retrouve Mireille"), &points, name, near));
        assert!(!awaits(&step("Rends-toi au quai"), &points, name, near));
        assert!(!awaits(
            &step("Retrouve Mireille"),
            &points,
            name,
            Vec2::new(300.0, 0.0)
        ));
    }

    #[test]
    fn clock_is_shown_as_minutes_and_seconds() {
        assert_eq!(clock_text(125.2), "2:06");
        assert_eq!(clock_text(0.0), "0:00");
    }

    fn app_with(json: &str) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<SaveNow>()
            .add_message::<PlayerBusted>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                250,
            )))
            .insert_resource(Defs(vec![script::parse(json).expect("mission de test")]))
            .init_resource::<Done>()
            .init_resource::<Points>()
            .init_resource::<Current>()
            .init_resource::<Screen>()
            .init_resource::<Pending>()
            .init_resource::<Cutscene>()
            .insert_resource(State::new(PlayerMode::OnFoot))
            .init_resource::<Money>()
            .init_resource::<WantedLevel>()
            .init_resource::<Waypoint>()
            .init_resource::<VehicleTransition>()
            .add_systems(Update, run_mission);
        let player = app
            .world_mut()
            .spawn((Player, Transform::default(), Health::full(100.0)))
            .id();
        app.world_mut().resource_mut::<Current>().0 = Some(Run {
            def: 0,
            step: 0,
            t: 0.0,
            attempts: 0,
            entered: true,
            retry: 0.0,
            car: None,
            thugs: Vec::new(),
        });
        (app, player)
    }

    const TWO_GOTOS: &str = r#"{"id":"t","title":"T","giver":{"name":"A","role":"B","at":[0,0]},
        "intro":"i","outro":"fini","reward":250,"steps":[
        {"kind":"goto","text":"a","at":[100,0],"radius":5,"limit_secs":2},
        {"kind":"goto","text":"b","at":[0,100],"radius":5}]}"#;

    fn tick(app: &mut App, n: usize) {
        for _ in 0..n {
            app.update();
        }
    }

    #[test]
    fn a_mission_pays_once_its_last_step_is_reached() {
        let (mut app, player) = app_with(TWO_GOTOS);
        tick(&mut app, 2);
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation = Vec3::new(100.0, 0.9, 2.0);
        tick(&mut app, 2); // étape 1 réussie
        {
            let run = app.world().resource::<Current>();
            let run = run.0.as_ref().expect("encore en cours");
            assert_eq!(run.step, 1);
            assert!(!run.entered, "la deuxième étape attend sa mise en place");
        }
        app.world_mut()
            .resource_mut::<Current>()
            .0
            .as_mut()
            .unwrap()
            .entered = true;
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation = Vec3::new(1.0, 0.9, 100.0);
        tick(&mut app, 2);
        assert!(app.world().resource::<Current>().0.is_none());
        assert_eq!(app.world().resource::<Money>().0, 250);
        assert_eq!(app.world().resource::<Done>().0, vec!["t".to_owned()]);
        // La scène de fin : une ligne du texte, puis la récompense ; le joueur à pied est figé.
        let scene = app.world().resource::<Cutscene>();
        assert!(scene.playing() && scene.freezes());
        assert_eq!(scene.line_count(), 2);
    }

    #[test]
    fn the_run_only_begins_when_the_introduction_scene_is_over() {
        let (mut app, _) = app_with(TWO_GOTOS);
        app.world_mut().resource_mut::<Current>().0 = None;
        app.world_mut().resource_mut::<Pending>().0 = Some(0);
        app.world_mut()
            .resource_mut::<Cutscene>()
            .play(&["Bonjour.".to_owned()], None);
        app.add_systems(
            Update,
            (
                |time: Res<Time>, mut scene: ResMut<Cutscene>| scene.advance(time.delta_secs()),
                begin_run,
            )
                .chain(),
        );
        tick(&mut app, 4);
        assert!(
            app.world().resource::<Current>().0.is_none(),
            "scène en cours"
        );
        tick(&mut app, 14); // 3,5 s > 2,6 s de lecture minimale
        let current = app.world().resource::<Current>();
        let run = current.0.as_ref().expect("la mission a commencé");
        assert_eq!((run.def, run.step), (0, 0));
        assert!(app.world().resource::<Pending>().0.is_none());
    }

    #[test]
    fn running_out_of_time_restarts_the_same_step_after_a_pause() {
        let (mut app, _) = app_with(TWO_GOTOS);
        tick(&mut app, 12); // 3 s > limite de 2 s
        let current = app.world().resource::<Current>();
        let run = current.0.as_ref().expect("la mission continue");
        assert_eq!(run.step, 0, "même étape");
        assert_eq!(run.attempts, 1);
        assert!(!run.entered && run.retry > 0.0);
        assert_eq!(app.world().resource::<Money>().0, 0, "pas de récompense");
    }

    #[test]
    fn dying_fails_the_step_and_the_pause_waits_for_the_player_to_get_up() {
        let (mut app, player) = app_with(TWO_GOTOS);
        app.world_mut().get_mut::<Health>(player).unwrap().hp = 0.0;
        tick(&mut app, 3);
        assert_eq!(
            app.world()
                .resource::<Current>()
                .0
                .as_ref()
                .unwrap()
                .attempts,
            1
        );
        tick(&mut app, 20);
        let retry = app.world().resource::<Current>().0.as_ref().unwrap().retry;
        assert!(
            retry >= RETRY_SECS - 0.3,
            "le décompte attend que le joueur se relève"
        );
        app.world_mut().get_mut::<Health>(player).unwrap().hp = 100.0;
        tick(&mut app, 16);
        assert!(app.world().resource::<Current>().0.as_ref().unwrap().retry <= 0.0);
    }
}
