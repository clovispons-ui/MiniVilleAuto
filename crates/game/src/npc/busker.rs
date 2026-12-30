//! Musicien de rue (GTA VI) : sur une place, dans la journée et par temps sec, quelqu'un joue de la
//! guitare devant un étui ouvert, et des passants s'arrêtent pour l'écouter. Le joueur peut lui
//! laisser une pièce (E). S'il le fait fuir, la recette reste dans l'étui : à lui de voir.
//!
//! La valse vient de `tools/noises.py` et se joue dans `audio::busker`, là où est le musicien. Les
//! règles (`plays`, `circle`, `Purse`) sont pures, testées en bas.

use super::*;
use crate::map::{Haunts, Kerb};
use crate::player::Gesture;
use crate::session::estate::Gear;
use chat::{Speech, pick};
use pigeons::Shape;
use scuffle::OnStage;

// --- Réglages -------------------------------------------------------------------------------

/// Temps entre deux musiciens (s), et entre deux essais quand aucune place ne convient.
const EVERY: (f32, f32) = (70.0, 160.0);
const FIRST: f32 = 25.0;
const RETRY: f32 = 4.0;
/// La place est entre ces distances du joueur (m), hors de sa vue. Plus loin que `LOST`, il a
/// remballé.
const DIST: (f32, f32) = (25.0, 110.0);
const LOST: f32 = 150.0;
/// Heures où il joue, et pluie qui le fait remballer.
const HOURS: (f32, f32) = (9.5, 22.5);
const RAIN: f32 = 0.15;
/// L'étui est devant lui ; le public en arc de cercle, à cette distance (m) et sur cet angle (rad).
const CASE_AHEAD: f32 = 1.05;
const CROWD_DIST: (f32, f32) = (2.6, 3.4);
const CROWD_ARC: f32 = 1.9;
const CROWD: usize = 4;
/// Personne d'autre à moins de tant de mètres de lui.
pub(super) const ROOM: f32 = 4.5;
/// Portée de E autour de l'étui (m).
const REACH: f32 = 1.7;
/// Une pièce (€), et ce qu'elle change à la réputation, les premières fois seulement.
const COIN: u32 = 5;
const KIND: i32 = 2;
const KIND_TIMES: u32 = 3;
/// La recette au départ (€), et ce que coûte de la prendre.
const TAKINGS: (f32, f32) = (20.0, 65.0);
const THIEF: i32 = -15;
/// La guitare, dans le repère du piéton (avant -Z) : en travers du ventre, manche levé (rad).
const HELD_AT: Vec3 = Vec3::new(0.05, 1.06, -0.19);
const HELD_TILT: f32 = 0.30;
/// Le couvercle de l'étui, relevé de tant (rad) : 0 le poserait à plat derrière, PI / 2 le mettrait
/// debout.
const LID: f32 = -1.25;

const THANKS: &[&str] = &[
    "Merci, bonne journée !",
    "Merci ! Celle-là est pour vous.",
    "C'est gentil, merci !",
];

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Joue-t-il à cette heure et par ce temps ?
fn plays(hours: f32, rain: f32) -> bool {
    (HOURS.0..HOURS.1).contains(&hours) && rain <= RAIN
}

/// Places du public autour de `at`, face au musicien qui regarde vers `face`. Les tirages `rolls`
/// (0 à 1) décalent chacun un peu : pas de rang militaire.
fn circle(at: Vec2, face: Vec2, rolls: [f32; CROWD]) -> [Vec2; CROWD] {
    let mut k = 0.0;
    rolls.map(|r| {
        let share = (k + 0.5 + 0.5 * (r - 0.5)) / CROWD as f32 - 0.5;
        k += 1.0;
        let dist = CROWD_DIST.0 + (CROWD_DIST.1 - CROWD_DIST.0) * (r * 7.0).fract();
        at + Vec2::from_angle(share * CROWD_ARC).rotate(face) * dist
    })
}

/// L'étui ouvert : ce qu'il y a dedans, et les pièces données par le joueur.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Purse {
    euros: u32,
    gifts: u32,
}

impl Purse {
    /// Le joueur, qui a `money` €, laisse une pièce. Rend ce qui change à sa réputation, ou `None`
    /// s'il n'a pas de quoi.
    fn give(&mut self, money: &mut u32) -> Option<i32> {
        *money = money.checked_sub(COIN)?;
        self.euros += COIN;
        self.gifts += 1;
        Some(if self.gifts <= KIND_TIMES { KIND } else { 0 })
    }

    fn empty(&mut self) -> u32 {
        std::mem::take(&mut self.euros)
    }
}

struct Scene {
    who: Entity,
    guitar: Entity,
    case: Entity,
    crowd: Vec<Entity>,
    at: Vec2,
    face: Vec2,
    purse: Purse,
    /// Il joue ; sinon il s'est sauvé, et sa guitare est par terre.
    here: bool,
}

/// Le musicien du quartier, et l'attente avant le prochain.
#[derive(Resource)]
pub(crate) struct Busker {
    scene: Option<Scene>,
    pub(crate) next: f32,
    /// Où il joue en ce moment, pour le son.
    playing: Option<Vec3>,
}

impl Default for Busker {
    fn default() -> Self {
        Self {
            scene: None,
            next: FIRST,
            playing: None,
        }
    }
}

impl Busker {
    pub(crate) fn playing(&self) -> Option<Vec3> {
        self.playing
    }

    /// Là où il est installé, et vers où il regarde.
    pub(crate) fn place(&self) -> Option<(Vec2, Vec2)> {
        self.scene.as_ref().map(|s| (s.at, s.face))
    }

    /// Pour le journal des scénarios.
    pub(crate) fn status(&self) -> String {
        self.scene.as_ref().map_or_else(
            || format!("prochain dans {:.0} s", self.next),
            |s| {
                let what = if s.here { "joue" } else { "parti" };
                format!(
                    "{what}, {} auditeurs, {} € dans l'étui",
                    s.crowd.len(),
                    s.purse.euros
                )
            },
        )
    }
}

// --- Systèmes -------------------------------------------------------------------------------

#[derive(Resource)]
struct Gig {
    guitar: Handle<Mesh>,
    case: Handle<Mesh>,
    wood: Handle<StandardMaterial>,
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Busker>()
        .add_systems(OnEnter(AppState::Playing), build)
        .add_systems(
            OnEnter(AppState::MainMenu),
            |mut commands: Commands, mut busker: ResMut<Busker>| {
                if let Some(scene) = busker.scene.take() {
                    commands.entity(scene.guitar).try_despawn();
                    commands.entity(scene.case).try_despawn();
                }
                *busker = Busker::default();
            },
        )
        .add_systems(
            Update,
            at_the_case
                .in_set(GameSet::Input)
                .after(InteractSet)
                .before(crate::player::BoardSet)
                .run_if(in_state(AppState::Playing).and_then(in_state(PlayerMode::OnFoot))),
        )
        .add_systems(
            Update,
            (start, run)
                .chain()
                .after(fear_the_gun)
                .before(move_peds)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

/// Demi-largeur (m) d'une caisse de guitare le long de son axe, du bas vers le manche.
const BODY: [[f32; 2]; 11] = [
    [-0.355, 0.045],
    [-0.335, 0.095],
    [-0.29, 0.150],
    [-0.22, 0.188],
    [-0.14, 0.186],
    [-0.06, 0.146],
    [0.0, 0.124],
    [0.06, 0.132],
    [0.12, 0.142],
    [0.165, 0.118],
    [0.19, 0.055],
];

/// Contour fermé, symétrique autour de X, dans le sens direct ; agrandi de `grow` m, avec un manche
/// de demi-largeur `neck` jusqu'à `end` s'il y en a un.
fn outline(grow: f32, neck: Option<(f32, f32)>) -> Vec<Vec2> {
    let body = BODY.map(|[x, w]| {
        let out = if x < -0.3 { -grow } else { 0.0 };
        Vec2::new(x + out, w + grow)
    });
    let neck = neck.into_iter().flat_map(|(w, end)| {
        [
            Vec2::new(0.19 + 2.0 * grow, w),
            Vec2::new(end - 0.02, w),
            Vec2::new(end, w * 0.7),
        ]
    });
    let above: Vec<Vec2> = body.into_iter().chain(neck).collect();
    let below = above.iter().map(|p| Vec2::new(p.x, -p.y));
    // Le dessous de gauche à droite, puis le dessus de droite à gauche.
    below.chain(above.iter().rev().copied()).collect()
}

/// La guitare : manche vers +X, cordes vers +Z.
fn guitar_mesh() -> Mesh {
    let (spruce, rosewood, dark) = (
        Color::srgb(0.76, 0.50, 0.24),
        Color::srgb(0.27, 0.12, 0.06),
        Color::srgb(0.05, 0.035, 0.03),
    );
    let mut shape = Shape::default();
    let flat = Transform::IDENTITY;
    shape.plate(
        &outline(0.0, None),
        (-0.045, 0.045),
        flat,
        [spruce, rosewood],
    );
    let mut bar = |x: (f32, f32), half: f32, z: (f32, f32), color: Color| {
        let c = Vec2::new((x.0 + x.1) / 2.0, 0.0);
        let l = (x.1 - x.0) / 2.0;
        let corners = [[-l, -half], [l, -half], [l, half], [-l, half]].map(Vec2::from);
        let place = Transform::from_translation(c.extend(0.0));
        shape.plate(&corners, z, place, [color; 2]);
    };
    bar((0.10, 0.66), 0.026, (0.036, 0.056), rosewood);
    bar((0.66, 0.84), 0.038, (0.028, 0.046), dark);
    bar((-0.215, -0.19), 0.080, (0.045, 0.054), dark);
    // Six cordes, en trois brins.
    for y in [-0.016_f32, 0.0, 0.016] {
        let place = Transform::from_xyz(0.24, y, 0.0);
        let thin = [
            [-0.44, -0.001],
            [0.44, -0.001],
            [0.44, 0.001],
            [-0.44, 0.001],
        ]
        .map(Vec2::from);
        shape.plate(
            &thin,
            (0.058, 0.060),
            place,
            [Color::srgb(0.8, 0.8, 0.78); 2],
        );
    }
    // La rosace.
    let ring: Vec<Vec2> = (0..18)
        .map(|k| Vec2::from_angle(k as f32 * std::f32::consts::TAU / 18.0) * 0.045)
        .collect();
    let hole = Transform::from_xyz(0.03, 0.0, 0.0);
    shape.plate(&ring, (0.040, 0.0465), hole, [dark; 2]);
    shape.mesh()
}

/// L'étui ouvert, posé à plat : le couvercle est relevé vers +Z, et des pièces brillent au fond.
fn case_mesh() -> Mesh {
    let (shell, felt, gold, silver) = (
        Color::srgb(0.03, 0.03, 0.035),
        Color::srgb(0.32, 0.03, 0.05),
        Color::srgb(0.80, 0.60, 0.20),
        Color::srgb(0.70, 0.70, 0.72),
    );
    let outer = outline(0.05, Some((0.075, 0.90)));
    let inner = outline(0.03, Some((0.055, 0.88)));
    let mut shape = Shape::default();
    // À plat : le +Z de la plaque devient le haut.
    let lying = Transform::from_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
    shape.plate(&outer, (0.0, 0.09), lying, [shell; 2]);
    shape.plate(&inner, (0.09, 0.094), lying, [felt; 2]);
    // Le couvercle tourne autour de la charnière, au bord +Z de l'étui.
    let hinge = Vec3::new(0.0, 0.09, 0.24);
    let open = Quat::from_rotation_x(LID);
    let lid = Transform::from_translation(hinge + open * Vec3::Z * 0.24)
        .with_rotation(open * lying.rotation);
    shape.plate(&outer, (0.0, 0.05), lid, [shell; 2]);
    // Ouvert, son dedans regarde le public.
    shape.plate(&inner, (0.05, 0.054), lid, [felt; 2]);
    for k in 0..16 {
        let a = k as f32 * 2.4;
        let r = 0.036 * (k as f32).sqrt();
        shape.blob(
            Vec3::new(-0.16 + r * 1.5 * a.cos(), 0.097, r * a.sin()),
            Vec3::new(0.013, 0.003, 0.013),
            0.0,
            |_| if k % 3 == 0 { silver } else { gold },
        );
    }
    shape.mesh()
}

fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Gig {
        guitar: meshes.add(guitar_mesh()),
        case: meshes.add(case_mesh()),
        wood: materials.add(StandardMaterial {
            perceptual_roughness: 0.42,
            ..default()
        }),
    });
}

/// S'installe sur une place, hors de vue, avec son public.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn start(
    mut commands: Commands,
    time: Res<Time>,
    (tod, weather, alerts): (Res<TimeOfDay>, Res<Weather>, Res<Alerts>),
    (haunts, walks, crowd): (
        Option<Res<Haunts>>,
        Option<Res<WalkMap>>,
        Option<Res<CrowdAssets>>,
    ),
    (gig, kerb): (Option<Res<Gig>>, Option<Res<Kerb>>),
    town: InTown,
    cam: Query<&Transform, crate::core::MainCamera>,
    peds: Query<&Transform, With<Ped>>,
    mut people: RigFactory,
    mut rng: ResMut<GameRng>,
    mut busker: ResMut<Busker>,
) {
    if busker.scene.is_some() {
        return;
    }
    busker.next -= time.delta_secs();
    let (Some(haunts), Some(walks), Some(crowd), Some(gig), Some(me)) =
        (haunts, walks, crowd, gig, town.pos())
    else {
        return;
    };
    if busker.next > 0.0 {
        return;
    }
    busker.next = RETRY;
    if town.indoors() || !plays(tod.hours, weather.rain) {
        return;
    }
    let view = crate::traffic::camera_view(&cam, me, false);
    let unseen = |p: Vec2| !view.sees_ped(walks.walls(), p);
    let rolls = [(); CROWD].map(|()| rng.0.next_f32());
    let found = haunts
        .squares
        .iter()
        .filter(|[at, _]| (DIST.0..DIST.1).contains(&at.distance(me)) && unseen(*at))
        .filter(|[at, _]| alerts.around(*at, ONLOOK).is_none())
        .filter(|[at, _]| {
            peds.iter()
                .all(|tf| tf.translation.xz().distance(*at) > ROOM)
        })
        .filter_map(|&[at, face]| {
            let face = face.try_normalize()?;
            let free = |p: Vec2| walks.clear(at, p) && !walks.on_road(p);
            let spots: Vec<Vec2> = circle(at, face, rolls)
                .into_iter()
                .filter(|p| free(*p) && unseen(*p))
                .collect();
            (free(at + face * CASE_AHEAD) && spots.len() >= 2).then_some((at, face, spots))
        })
        .min_by(|a, b| a.0.distance(me).total_cmp(&b.0.distance(me)));
    let Some((at, face, spots)) = found else {
        return;
    };
    let mut person = |name: &'static str, at: Vec2, face: Vec2, act: Act| {
        let idle = State::Idle {
            left: f32::INFINITY,
            act,
            face: None,
        };
        let look = rng.0.below(LOOKS) as u64;
        let look = (Look::civilian(look), look);
        let ped = Ped::new(idle, at, yaw_of(face));
        let e = spawn_ped(&mut commands, &mut people, &crowd, look, name, ped);
        commands.entity(e).insert(OnStage);
        e
    };
    let who = person("Musicien de rue", at, face, Act::Strum);
    let crowd: Vec<Entity> = spots
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let act = [Act::Free, Act::Film, Act::Free, Act::Talk][k % CROWD];
            person("Auditeur", *p, (at - *p).normalize_or(face), act)
        })
        .collect();
    let floor = |p: Vec2| kerb.as_ref().map_or(0.0, |k| k.height(p.into()));
    let case_at = at + face * CASE_AHEAD;
    let look = |mesh: &Handle<Mesh>| (Mesh3d(mesh.clone()), MeshMaterial3d(gig.wood.clone()));
    let guitar = commands
        .spawn((
            Name::new("Guitare"),
            look(&gig.guitar),
            Transform::from_translation(HELD_AT).with_rotation(held()),
            ChildOf(who),
        ))
        .id();
    // Le couvercle est du côté du musicien.
    let case = commands
        .spawn((
            Name::new("Étui de guitare"),
            look(&gig.case),
            Transform::from_xyz(case_at.x, floor(case_at), case_at.y)
                .with_rotation(Quat::from_rotation_y(yaw_of(face))),
        ))
        .id();
    let purse = Purse {
        euros: snatch::amount(rng.0.next_f32(), TAKINGS),
        gifts: 0,
    };
    info!(
        "MUSICIEN : installé à {:.0} m, {} auditeurs",
        at.distance(me),
        crowd.len()
    );
    busker.scene = Some(Scene {
        who,
        guitar,
        case,
        crowd,
        at,
        face,
        purse,
        here: true,
    });
}

/// La guitare en travers du ventre : cordes devant, manche à gauche, un peu levé.
fn held() -> Quat {
    Quat::from_rotation_y(std::f32::consts::PI) * Quat::from_rotation_z(HELD_TILT)
}

/// Il joue tant que rien ne l'effraie. La pluie ou la nuit le font remballer.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run(
    mut commands: Commands,
    (tod, weather, kerb): (Res<TimeOfDay>, Res<Weather>, Option<Res<Kerb>>),
    town: InTown,
    walks: Option<Res<WalkMap>>,
    mut peds: Query<(&Transform, &mut Ped)>,
    mut rng: ResMut<GameRng>,
    mut busker: ResMut<Busker>,
) {
    let (Some(walks), Some(me)) = (walks, town.pos()) else {
        return;
    };
    let Busker {
        scene: slot,
        playing,
        next,
    } = &mut *busker;
    *playing = None;
    let Some(scene) = slot.as_mut() else { return };
    if scene.at.distance(me) > LOST {
        // S'il s'est sauvé, c'est un passant comme un autre : le joueur le suit peut-être.
        let who = scene.here.then_some(scene.who);
        let gone = scene.crowd.iter().copied().chain(who);
        for e in gone.chain([scene.guitar, scene.case]) {
            commands.entity(e).try_despawn();
        }
        *next = range(&mut rng, EVERY);
        *slot = None;
        return;
    }
    // Ceux qui sont partis d'eux-mêmes redeviennent des passants.
    let stays = |peds: &Query<(&Transform, &mut Ped)>, e: Entity| {
        peds.get(e).is_ok_and(|(_, p)| p.posted())
    };
    scene.crowd.retain(|&e| {
        let here = stays(&peds, e);
        if !here {
            commands.entity(e).try_remove::<OnStage>();
        }
        here
    });
    if !scene.here {
        return;
    }
    let state = peds.get(scene.who).map(|(_, p)| p.state);
    if let Ok(State::Surrender { .. } | State::Dodge { .. }) = state {
        return; // une arme pointée sur lui, ou une voiture : la musique s'arrête
    }
    let packs = !plays(tod.hours, weather.rain);
    let calm = matches!(state, Ok(State::Idle { .. } | State::Walk));
    if calm && !packs {
        if let Ok((tf, mut ped)) = peds.get_mut(scene.who) {
            ped.state = State::Idle {
                left: f32::INFINITY,
                act: Act::Strum,
                face: Some(ped.at + scene.face),
            };
            *playing = Some(tf.translation + Vec3::Y);
        }
        return;
    }
    let away = Danger::at(scene.at + scene.face * 0.5);
    if packs && calm {
        // Il range tout et s'en va, son public aussi.
        commands.entity(scene.guitar).try_despawn();
        commands.entity(scene.case).try_despawn();
        let all = scene.crowd.drain(..).chain([scene.who]);
        disperse(&mut commands, &mut peds, &walks, all, away);
        info!("MUSICIEN : il remballe");
        *next = range(&mut rng, EVERY);
        *slot = None;
        return;
    }
    // Il s'est sauvé, ou il est à terre : la guitare tombe à côté de l'étui, et le public s'en va.
    scene.here = false;
    disperse(
        &mut commands,
        &mut peds,
        &walks,
        scene.crowd.drain(..),
        away,
    );
    commands.entity(scene.who).try_remove::<OnStage>();
    let at = scene.at + scene.face * 0.35;
    let y = kerb.as_ref().map_or(0.0, |k| k.height(at.into()));
    commands
        .entity(scene.guitar)
        .try_remove::<ChildOf>()
        .try_insert(Transform::from_xyz(at.x, y + 0.06, at.y).with_rotation(
            Quat::from_rotation_y(yaw_of(scene.face) + 0.7)
                * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
        ));
    info!("MUSICIEN : il laisse tout sur place");
}

/// Ils redeviennent des passants, et s'en vont dos à `away`.
fn disperse(
    commands: &mut Commands,
    peds: &mut Query<(&Transform, &mut Ped)>,
    walks: &WalkMap,
    who: impl Iterator<Item = Entity>,
    away: Danger,
) {
    for e in who {
        commands.entity(e).try_remove::<OnStage>();
        let Ok((tf, mut ped)) = peds.get_mut(e) else {
            continue;
        };
        let at = tf.translation.xz();
        if let Some((seg, path)) = walks.join(at, away) {
            (ped.at, ped.side) = (at, 0.0);
            (ped.seg, ped.path, ped.idx) = (seg, path, 1);
        }
        ped.state = State::Walk;
    }
}

/// E devant l'étui : une pièce s'il joue, la recette s'il s'est sauvé.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn at_the_case(
    mut keys: ResMut<ButtonInput<Action>>,
    hands: crate::player::Occupied,
    riding: Res<crate::player::bike::Riding>,
    player: Single<&Transform, (With<Player>, Without<Ped>)>,
    mut busker: ResMut<Busker>,
    (mut money, mut gear): (ResMut<Money>, ResMut<Gear>),
    (mut speech, mut rng): (ResMut<Speech>, ResMut<GameRng>),
    mut gesture: ResMut<Gesture>,
    (mut offers, mut prompt): (ResMut<Offers>, ResMut<Prompt>),
    mut notices: MessageWriter<Notice>,
) {
    let playing = busker.playing.is_some();
    let Some(scene) = busker.scene.as_mut() else {
        return;
    };
    let me = player.translation;
    let case = scene.at + scene.face * CASE_AHEAD;
    let floor = scene.at.extend(0.0).xzy();
    let near = me.xz().distance(case) < REACH && same_floor(floor, me);
    if !near || hands.busy() || riding.0.is_some() {
        return;
    }
    let (label, invite) = if playing {
        ("Donner 5 €", "E : laisser 5 €")
    } else if !scene.here && scene.purse.euros > 0 {
        ("Prendre la recette", "E : prendre la recette")
    } else {
        return;
    };
    offers.offer(Action::Interact, PRIORITY_PLACE, label);
    prompt.invite(invite);
    if !keys.just_pressed(Action::Interact) {
        return;
    }
    keys.clear_just_pressed(Action::Interact);
    let to = case - me.xz();
    if playing {
        let Some(kind) = scene.purse.give(&mut money.0) else {
            notices.write(Notice("PAS ASSEZ D'ARGENT".into()));
            return;
        };
        gear.manners = (gear.manners + kind).clamp(-100, 100);
        gesture.start(Act::Grab, 0.9, to);
        speech.say(scene.who, pick(THANKS, rng.0.next_f32()), 0.5);
        info!("MUSICIEN : une pièce, {} € dans l'étui", scene.purse.euros);
    } else {
        let euros = scene.purse.empty();
        money.0 = money.0.saturating_add(euros);
        gear.manners = (gear.manners + THIEF).clamp(-100, 100);
        gesture.start(Act::Grab, 1.2, to);
        notices.write(Notice(format!("RECETTE DU MUSICIEN : +{euros} €")));
        info!("MUSICIEN : recette volée, {euros} €");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn he_plays_by_day_and_in_the_dry() {
        assert!(plays(14.0, 0.0));
        assert!(plays(21.0, 0.1));
        assert!(!plays(14.0, 0.6), "sous la pluie");
        assert!(!plays(3.0, 0.0), "la nuit");
    }

    /// Les plaques sont remplies en éventail depuis l'origine : leur contour doit en faire le tour.
    #[test]
    fn the_guitar_outline_turns_once_around_its_centre() {
        for shape in [outline(0.0, None), outline(0.05, Some((0.075, 0.90)))] {
            let mut turned = 0.0;
            for (k, a) in shape.iter().enumerate() {
                let step = a.angle_to(shape[(k + 1) % shape.len()]);
                assert!(step > 0.0, "{a:?}");
                turned += step;
            }
            assert!((turned - std::f32::consts::TAU).abs() < 1e-3, "{turned}");
        }
    }

    #[test]
    fn the_audience_faces_him_and_leaves_room() {
        let (at, face) = (Vec2::new(10.0, -4.0), Vec2::new(0.6, 0.8));
        for seed in 0..50 {
            let roll = |k: usize| ((seed * 31 + k * 17) % 100) as f32 / 100.0;
            let spots = circle(at, face, [roll(0), roll(1), roll(2), roll(3)]);
            for (i, p) in spots.iter().enumerate() {
                let to = (*p - at).normalize();
                assert!(to.dot(face) > 0.4, "devant lui : {to:?}");
                assert!((CROWD_DIST.0 - 0.01..=CROWD_DIST.1 + 0.01).contains(&p.distance(at)));
                assert!(p.distance(at + face * CASE_AHEAD) > 1.2, "pas dans l'étui");
                for q in &spots[i + 1..] {
                    assert!(p.distance(*q) > 0.6, "{p:?} {q:?}");
                }
            }
        }
    }

    #[test]
    fn a_coin_costs_and_the_first_ones_are_noticed() {
        let mut purse = Purse {
            euros: 20,
            gifts: 0,
        };
        let mut money = COIN * (KIND_TIMES + 1) + 2;
        let kindness: Vec<i32> = std::iter::from_fn(|| purse.give(&mut money)).collect();
        assert_eq!(kindness.len() as u32, KIND_TIMES + 1);
        assert_eq!(kindness.iter().sum::<i32>(), KIND * KIND_TIMES as i32);
        assert_eq!(money, 2, "trop peu pour une pièce de plus");
        assert_eq!(purse.empty(), 20 + COIN * (KIND_TIMES + 1));
        assert_eq!(purse.empty(), 0, "une seule fois");
    }
}
