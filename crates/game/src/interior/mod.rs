//! Intérieurs (P38) : une porte marquée sur la façade des commerces, E pour entrer, fondu au
//! noir, puis une pièce générique (boutique ou banque) construite loin de la carte. Ressortir
//! ramène devant la porte. Le niveau de recherche continue d'évoluer à l'intérieur (la police ne
//! peut simplement pas y venir). P39 ajoute les planques à acheter (maison, garage) : on dort
//! dans le lit d'une maison, on range et on sort ses voitures avec G (voir `garage`).
//!
//! Les pièces sont bâties à l'entrée et détruites à la sortie, à `ORIGIN` (6 km de la carte).
//! Le sol n'a pas de collider (terrain plat : Y verrouillé), les murs et les meubles solides si.

mod garage;
pub mod layout;
pub mod props;
pub mod shop;
pub mod venues;

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::core::{
    AppState, GameLayer, GameSet, MapData, Money, Player, PlayerAction, PlayerMode, TimeOfDay,
    Vehicle, WantedLevel,
};
use crate::input::Action;
use crate::map::shops::{self, SIGNS};
use crate::player::OrbitCamera;
use crate::player::rig::{Humanoid, RigFactory, look::Look, pose::Act};
use crate::police::officers::facing;
use crate::session::SaveNow;
use crate::session::estate::Estate;
use layout::{BED, COUNTER, COUNTER_RANGE, EXIT_RANGE, Kind, Room, SLEEP_RANGE, VAULT, room};
use props::PROPERTIES;
use shop::{Menu, ShopMenu, Stock, stock_for};
use venues::VENUES;

/// Coin de la zone où l'on bâtit les pièces : hors de la carte (±1 km) et du brouillard.
const ORIGIN: Vec3 = Vec3::new(6000.0, 0.0, 6000.0);
/// Distance à laquelle une porte propose d'entrer (m).
const ENTER_RANGE: f32 = 2.2;
/// Durée d'un demi-fondu (s).
const FADE_SECS: f32 = 0.3;
const WALL_THICKNESS: f32 = 0.3;
/// Le joueur ressort à cette distance devant la porte (m).
const OUT_OF_DOOR: f32 = 1.3;
const LIGHT_INTENSITY: f32 = 220_000.0;
/// Durée d'un message bref (s).
const FLASH_SECS: f32 = 3.0;
/// Les personnes d'un intérieur gardent les mains en l'air ce temps (s) après la menace.
const SCARED_SECS: f32 = 6.0;
/// Place (locale) de la personne à la caisse, et places et caps des personnes de la banque.
const CASHIER: [f32; 2] = [0.0, -2.3];
const HOSTAGES: [([f32; 2], f32); 4] = [
    ([-3.5, 1.0], 2.4),
    ([3.2, 0.6], 0.6),
    ([-1.2, -0.9], 3.1),
    ([2.0, 2.6], 2.9),
];
/// Heure du réveil (h).
const WAKE_HOUR: f32 = 8.0;

/// Une porte sur une façade : pied de porte, normale vers la rue, type, nom d'enseigne.
#[derive(Debug, Clone, Copy)]
pub struct Site {
    pub pos: Vec2,
    pub normal: Vec2,
    pub kind: Kind,
    pub label: &'static str,
    /// Indice dans `PROPERTIES` pour la porte d'une planque (P39), `None` pour un commerce.
    pub prop: Option<usize>,
    /// Indice dans `VENUES` pour un lieu placé à la main (P40).
    pub venue: Option<usize>,
    /// Ce que vend la boutique (`None` : banque, maison, garage).
    pub stock: Option<Stock>,
}

#[derive(Resource, Default)]
struct Doors(Vec<Site>);

/// Icônes de la minimap : planques (à vendre ou achetées) et lieux spéciaux.
#[derive(Resource, Default)]
pub struct PropertyMarks(pub Vec<([f32; 2], Mark)>);

/// Nature d'une icône de lieu sur la minimap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// Planque à vendre.
    ForSale,
    /// Planque du joueur.
    Owned,
    /// Concession, carrosserie ou armurerie.
    Venue,
}

/// Message bref à l'écran (achat, refus, sommeil), qui s'efface seul.
#[derive(Resource, Default)]
struct Flash {
    text: String,
    left: f32,
}

impl Flash {
    fn say(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.left = FLASH_SECS;
    }
}

/// Où le joueur reviendra en sortant.
#[derive(Debug, Clone, Copy)]
pub struct Presence {
    pub kind: Kind,
    /// Devant la porte, dehors.
    pub return_pos: Vec2,
    /// Direction du regard en ressortant (le dos au mur).
    pub return_dir: Vec2,
    pub label: &'static str,
    pub stock: Option<Stock>,
}

/// Le joueur est dans un intérieur : `Some` tant qu'il y est. La sauvegarde et la minimap lisent
/// `return_pos` pour ne jamais enregistrer une position hors de la carte.
#[derive(Resource, Default)]
pub struct Inside(pub Option<Presence>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Goal {
    Enter(usize),
    Exit,
    Sleep,
}

/// Fondu en cours : noir qui monte, action, noir qui redescend.
#[derive(Resource, Default)]
struct Transition {
    goal: Option<Goal>,
    /// Secondes depuis le début ; la première moitié monte, la seconde descend.
    t: f32,
    done: bool,
}

/// Texte d'invite à l'écran (« E : entrer – PHARMACIE »).
#[derive(Resource, Default)]
struct Prompt(Option<String>);

#[derive(Component)]
struct InteriorPart;
#[derive(Component)]
struct FadeOverlay;
#[derive(Component)]
struct PromptText;

pub struct InteriorPlugin;

impl Plugin for InteriorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Doors>()
            .init_resource::<Inside>()
            .init_resource::<Transition>()
            .init_resource::<Prompt>()
            .init_resource::<Flash>()
            .init_resource::<ShopMenu>()
            .init_resource::<PropertyMarks>()
            .add_message::<ForceExit>()
            .add_message::<VisitRequest>()
            .add_systems(OnEnter(AppState::Playing), (build_doors, spawn_ui))
            .add_systems(OnExit(AppState::Playing), leave_all)
            .add_systems(
                Update,
                (
                    shop::menu_keys,
                    interact,
                    visit,
                    force_exit,
                    garage::garage_keys,
                    shop::bodyshop_open,
                    shop::bodyshop_apply,
                )
                    .chain()
                    .in_set(GameSet::Input)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (
                    refresh_marks,
                    react_to_the_gun,
                    run_transition,
                    shop::render_menu,
                    show_prompt,
                )
                    .chain()
                    .in_set(GameSet::Ui)
                    .run_if(in_state(AppState::Playing)),
            );
    }
}

fn kind_of(bank: bool) -> Kind {
    if bank { Kind::Bank } else { Kind::Shop }
}

/// Portes de tous les commerces marqués, avec un cadre et un battant sur la façade.
fn build_doors(
    mut commands: Commands,
    map: Res<MapData>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut inside: ResMut<Inside>,
    mut transition: ResMut<Transition>,
) {
    *inside = Inside::default();
    *transition = Transition::default();
    let placed = shops::place(&map);
    let sites: Vec<Site> = shops::doors(&map, &placed)
        .into_iter()
        .map(|d| Site {
            pos: Vec2::from(d.pos),
            normal: Vec2::from(d.normal),
            kind: kind_of(d.bank),
            label: SIGNS[d.slot].label,
            prop: None,
            venue: None,
            stock: (!d.bank).then(|| stock_for(SIGNS[d.slot].label)),
        })
        .collect();
    let mut taken: Vec<[f32; 2]> = sites.iter().map(|s| s.pos.into()).collect();
    let mut sites = sites;
    let found = props::place(&map, PROPERTIES.iter().map(|p| p.target), &mut taken);
    for (i, found) in found.into_iter().enumerate() {
        match found {
            Some(f) => sites.push(Site {
                pos: Vec2::from(f.pos),
                normal: Vec2::from(f.normal),
                kind: PROPERTIES[i].kind,
                label: PROPERTIES[i].name,
                prop: Some(i),
                venue: None,
                stock: None,
            }),
            None => warn!("planque {} : aucune façade trouvée", PROPERTIES[i].id),
        }
    }
    let found = props::place(&map, VENUES.iter().map(|v| v.target), &mut taken);
    for (i, found) in found.into_iter().enumerate() {
        match found {
            Some(f) => sites.push(Site {
                pos: Vec2::from(f.pos),
                normal: Vec2::from(f.normal),
                kind: Kind::Shop,
                label: VENUES[i].name,
                prop: None,
                venue: Some(i),
                stock: Some(VENUES[i].stock),
            }),
            None => warn!("lieu {} : aucune façade trouvée", VENUES[i].name),
        }
    }
    let frame = meshes.add(Cuboid::new(1.3, 2.35, 0.1));
    let leaf = meshes.add(Cuboid::new(1.0, 2.1, 0.16));
    let mut mat = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: 0.8,
            ..default()
        })
    };
    let frame_mat = mat(Color::srgb(0.80, 0.78, 0.72));
    let shop_mat = mat(Color::srgb(0.12, 0.32, 0.30));
    let bank_mat = mat(Color::srgb(0.10, 0.16, 0.38));
    let home_mat = mat(Color::srgb(0.45, 0.28, 0.14));
    let garage_mat = mat(Color::srgb(0.50, 0.52, 0.55));
    for s in &sites {
        // Le pavé a son +Z vers la normale : lacet = atan2(nx, nz).
        let rot = Quat::from_rotation_y(s.normal.x.atan2(s.normal.y));
        let at = |off: f32, y: f32| {
            Transform::from_xyz(s.pos.x + s.normal.x * off, y, s.pos.y + s.normal.y * off)
                .with_rotation(rot)
        };
        commands.spawn((
            Name::new("Porte (cadre)"),
            DespawnOnExit(AppState::Playing),
            Mesh3d(frame.clone()),
            MeshMaterial3d(frame_mat.clone()),
            at(0.05, 1.175),
        ));
        commands.spawn((
            Name::new(format!("Porte {}", s.label)),
            DespawnOnExit(AppState::Playing),
            Mesh3d(leaf.clone()),
            MeshMaterial3d(match s.kind {
                Kind::Bank => bank_mat.clone(),
                Kind::Home => home_mat.clone(),
                Kind::Garage => garage_mat.clone(),
                Kind::Shop => shop_mat.clone(),
            }),
            at(0.08, 1.05),
        ));
    }
    info!("intérieurs : {} portes", sites.len());
    commands.insert_resource(Doors(sites));
}

fn spawn_ui(mut commands: Commands) {
    shop::spawn_menu_ui(&mut commands);
    commands.spawn((
        Name::new("Fondu des intérieurs"),
        FadeOverlay,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(30),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::NONE),
    ));
    commands
        .spawn((
            Name::new("Invite des portes"),
            DespawnOnExit(AppState::Playing),
            GlobalZIndex(25),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                bottom: px(110),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_child((
            PromptText,
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(24.0),
                ..default()
            },
            TextColor(Color::WHITE),
            Visibility::Hidden,
        ));
}

/// Retour au menu : les pièces disparaissent (le monde est vidé par le menu principal).
fn leave_all(
    mut commands: Commands,
    mut inside: ResMut<Inside>,
    mut transition: ResMut<Transition>,
) {
    commands.despawn_all::<With<InteriorPart>>();
    *inside = Inside::default();
    *transition = Transition::default();
}

/// Pour `--bench` : bâtit une banque comme si on y était entré (mesure et capture).
pub fn bench_room(commands: &mut Commands, people: &mut RigFactory) {
    let RigFactory {
        meshes, materials, ..
    } = people;
    build_room(
        commands,
        meshes,
        materials,
        &room(Kind::Bank),
        accent_of(SIGNS[shops::BANK_FIRST].label),
    );
    spawn_hostages(commands, people);
}

/// Entre directement dans un lieu, par son nom court (scénarios de mise au point).
#[derive(Message, Debug, Clone)]
pub struct VisitRequest(pub String);

fn visit(
    mut requests: MessageReader<VisitRequest>,
    doors: Res<Doors>,
    mut transition: ResMut<Transition>,
) {
    let Some(VisitRequest(name)) = requests.read().last() else {
        return;
    };
    let wanted = |s: &Site| match name.as_str() {
        "shop" => s.kind == Kind::Shop && s.venue.is_none(),
        "bank" => s.kind == Kind::Bank,
        "house" => s.kind == Kind::Home,
        "garage" => s.kind == Kind::Garage,
        "dealer" => s.stock == Some(Stock::Dealer),
        "bodyshop" => s.stock == Some(Stock::Paint),
        "armory" => s.stock == Some(Stock::Arms),
        label => s.label.eq_ignore_ascii_case(label),
    };
    if let Some(i) = doors.0.iter().position(wanted) {
        *transition = Transition {
            goal: Some(Goal::Enter(i)),
            ..default()
        };
    }
}

/// Fait sortir le joueur de force d'un intérieur (les forces d'intervention entrent, P46).
#[derive(Message, Debug, Clone, Copy)]
pub struct ForceExit;

fn force_exit(
    mut requests: MessageReader<ForceExit>,
    inside: Res<Inside>,
    mut transition: ResMut<Transition>,
) {
    if requests.read().count() > 0 && inside.0.is_some() && transition.goal.is_none() {
        *transition = Transition {
            goal: Some(Goal::Exit),
            ..default()
        };
    }
}

/// Devant le coffre de la banque (plan XZ monde) : on y perce la porte (P46).
pub fn vault_world() -> Vec2 {
    world_of(VAULT).xz()
}

/// Un otage de la banque (P46) : debout tant que le braquage n'est pas maîtrisé, puis couché.
#[derive(Component)]
pub struct Hostage;

/// Les personnes de la banque : deux clients dans la salle, une personne au guichet, un vigile.
fn spawn_hostages(commands: &mut Commands, people: &mut RigFactory) {
    for (k, (at, yaw)) in HOSTAGES.into_iter().enumerate() {
        let look = match k {
            3 => Look::officer(false, 2),
            k => Look::civilian(17 + 5 * k as u64),
        };
        let person = people.spawn(
            commands,
            look,
            0.23 * k as f32,
            Transform::from_translation(world_of(at)).with_rotation(facing(yaw)),
        );
        commands
            .entity(person)
            .insert((Name::new("Otage"), InteriorPart, Hostage));
    }
}

/// Gestes des personnes d'un intérieur : elles lèvent les mains quand le joueur pointe une arme,
/// puis restent sur le qui-vive un moment.
fn react_to_the_gun(
    time: Res<Time>,
    action: Res<PlayerAction>,
    mut people: Query<(&mut Humanoid, Has<Cashier>), With<InteriorPart>>,
    mut scared: Local<f32>,
) {
    *scared = if action.aiming {
        SCARED_SECS
    } else {
        (*scared - time.delta_secs()).max(0.0)
    };
    for (mut person, cashier) in &mut people {
        if matches!(person.act, Act::Down { .. }) {
            continue; // otage couché
        }
        person.act = match (*scared > 0.0, cashier) {
            (true, _) => Act::HandsUp,
            (false, true) => Act::Talk,
            (false, false) => Act::Free,
        };
    }
}

/// Où se tient le client au comptoir (plan XZ monde) : le braquage s'y déclenche (P45).
pub fn counter_world() -> Vec2 {
    world_of(COUNTER).xz()
}

/// Position monde d'un point local `[x, z]` d'une pièce.
fn world_of(p: [f32; 2]) -> Vec3 {
    ORIGIN + Vec3::new(p[0], 0.0, p[1])
}

/// La porte la plus proche et sa distance, si une est à portée.
fn nearest_door(doors: &[Site], me: Vec2) -> Option<(usize, f32)> {
    doors
        .iter()
        .enumerate()
        .map(|(i, s)| (i, s.pos.distance(me)))
        .filter(|(_, d)| *d <= ENTER_RANGE)
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Invite et touche E : entrer par la porte la plus proche (si aucune voiture n'est plus proche),
/// acheter une planque à vendre, dormir dans un lit, ou ressortir près de la porte intérieure.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn interact(
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    doors: Res<Doors>,
    inside: Res<Inside>,
    wanted: Res<WantedLevel>,
    mut money: ResMut<Money>,
    mut estate: ResMut<Estate>,
    mut flash: ResMut<Flash>,
    mut save: MessageWriter<SaveNow>,
    mut transition: ResMut<Transition>,
    mut prompt: ResMut<Prompt>,
    mut menu: ResMut<ShopMenu>,
    player: Query<&Transform, With<Player>>,
    vehicles: Query<&Transform, (With<Vehicle>, Without<Player>)>,
) {
    prompt.0 = None;
    if menu.open.is_some() {
        return;
    }
    let (Ok(tf), PlayerMode::OnFoot) = (player.single(), mode.get()) else {
        return;
    };
    if transition.goal.is_some() {
        return;
    }
    let me = Vec2::new(tf.translation.x, tf.translation.z);
    let go = keys.just_pressed(Action::Interact);
    if let Some(p) = inside.0 {
        let door = world_of(room(p.kind).door());
        if Vec2::new(door.x, door.z).distance(me) <= EXIT_RANGE {
            prompt.0 = Some(format!("E : sortir ({})", p.kind.label()));
            if go {
                *transition = Transition {
                    goal: Some(Goal::Exit),
                    ..default()
                };
            }
        } else if let Some(stock) = p.stock
            && world_of(COUNTER).xz().distance(me) <= COUNTER_RANGE
        {
            prompt.0 = Some(if stock == Stock::Arms {
                "E : voir les armes".to_owned()
            } else {
                "E : acheter".to_owned()
            });
            if go && !menu.just_closed {
                menu.open = Some(Menu { stock, selected: 0 });
            }
        } else if p.kind == Kind::Home {
            let bed = world_of(BED);
            if Vec2::new(bed.x, bed.z).distance(me) <= SLEEP_RANGE {
                if wanted.stars > 0 {
                    prompt.0 = Some("Trop recherché pour dormir".to_owned());
                } else {
                    prompt.0 = Some(format!("E : dormir jusqu'à {WAKE_HOUR:.0} h"));
                    if go {
                        *transition = Transition {
                            goal: Some(Goal::Sleep),
                            ..default()
                        };
                    }
                }
            }
        }
        return;
    }
    let Some((i, d)) = nearest_door(&doors.0, me) else {
        return;
    };
    // Une voiture plus proche que la porte garde la touche E.
    let car = vehicles
        .iter()
        .map(|v| Vec2::new(v.translation.x, v.translation.z).distance(me))
        .fold(f32::MAX, f32::min);
    if car < d {
        return;
    }
    let site = doors.0[i];
    if site.venue.is_some_and(|v| VENUES[v].stock == Stock::Paint) {
        return; // la carrosserie se visite en voiture (voir `shop::bodyshop_open`)
    }
    let Some(def) = site.prop.map(|p| &PROPERTIES[p]) else {
        prompt.0 = Some(format!("E : entrer · {}", site.label));
        if go {
            *transition = Transition {
                goal: Some(Goal::Enter(i)),
                ..default()
            };
        }
        return;
    };
    if estate.owns(def.id) {
        prompt.0 = Some(format!("E : entrer · {}", def.name));
        if go {
            *transition = Transition {
                goal: Some(Goal::Enter(i)),
                ..default()
            };
        }
    } else {
        prompt.0 = Some(format!(
            "E : acheter · {} ({} €)",
            def.name,
            crate::session::logic::format_money(def.price)
        ));
        if go {
            match estate.buy(def.id, money.0) {
                Some(left) => {
                    money.0 = left;
                    flash.say(format!("{} est à toi", def.name));
                    save.write(SaveNow);
                }
                None => flash.say(format!(
                    "Il te faut {} € pour acheter ça",
                    crate::session::logic::format_money(def.price)
                )),
            }
        }
    }
}

/// Garde `PropertyMarks` à jour : une icône par planque, verte si elle est achetée.
fn refresh_marks(doors: Res<Doors>, estate: Res<Estate>, mut marks: ResMut<PropertyMarks>) {
    if !doors.is_changed() && !estate.is_changed() {
        return;
    }
    marks.0 = doors
        .0
        .iter()
        .filter_map(|s| match (s.prop, s.venue) {
            (Some(p), _) => {
                let owned = estate.owns(PROPERTIES[p].id);
                Some((
                    s.pos.into(),
                    if owned { Mark::Owned } else { Mark::ForSale },
                ))
            }
            (None, Some(_)) => Some((s.pos.into(), Mark::Venue)),
            _ => None,
        })
        .collect();
}

/// Affiche l'invite en cours ; sans invite, le dernier message bref tant qu'il dure.
fn show_prompt(
    time: Res<Time<Real>>,
    prompt: Res<Prompt>,
    mut flash: ResMut<Flash>,
    mut text: Single<(&mut Text, &mut Visibility), With<PromptText>>,
) {
    flash.left = (flash.left - time.delta_secs()).max(0.0);
    let shown = match &prompt.0 {
        Some(s) => Some(s.as_str()),
        None if flash.left > 0.0 => Some(flash.text.as_str()),
        None => None,
    };
    match shown {
        Some(s) => {
            if text.0.0 != s {
                text.0.0 = s.to_owned();
            }
            text.1.set_if_neq(Visibility::Inherited);
        }
        None => {
            text.1.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Heures de jeu écoulées entre `from` et le réveil de 8 h (de 0 à 24).
pub fn hours_slept(from: f32) -> f32 {
    (WAKE_HOUR - from).rem_euclid(24.0)
}

/// Noir (0 à 1) à l'instant `t` d'un fondu : monte pendant `FADE_SECS`, puis redescend.
pub fn fade_alpha(t: f32) -> f32 {
    if t < FADE_SECS {
        t / FADE_SECS
    } else {
        (1.0 - (t - FADE_SECS) / FADE_SECS).max(0.0)
    }
}

/// Fait avancer le fondu ; au plus noir, change de lieu.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run_transition(
    mut commands: Commands,
    time: Res<Time<Real>>,
    doors: Res<Doors>,
    mut transition: ResMut<Transition>,
    mut inside: ResMut<Inside>,
    mut people: RigFactory,
    mut cam: ResMut<OrbitCamera>,
    mut tod: ResMut<TimeOfDay>,
    mut flash: ResMut<Flash>,
    mut save: MessageWriter<SaveNow>,
    mut fade: Single<&mut BackgroundColor, With<FadeOverlay>>,
    mut player: Single<(&mut Transform, &mut Position, &mut LinearVelocity), With<Player>>,
) {
    let Some(goal) = transition.goal else {
        fade.set_if_neq(BackgroundColor(Color::NONE));
        return;
    };
    transition.t += time.delta_secs();
    if transition.t >= FADE_SECS && !transition.done {
        transition.done = true;
        let arrival: Option<(Vec3, Vec2)> = match goal {
            Goal::Enter(i) => {
                let site = doors.0[i];
                let r = room(site.kind);
                let RigFactory {
                    meshes, materials, ..
                } = &mut people;
                build_room(
                    &mut commands,
                    meshes,
                    materials,
                    &r,
                    site.venue
                        .map_or_else(|| accent_of(site.label), |v| VENUES[v].accent),
                );
                match site.kind {
                    Kind::Shop => spawn_cashier(&mut commands, &mut people, site.label),
                    Kind::Bank => spawn_hostages(&mut commands, &mut people),
                    _ => {}
                }
                inside.0 = Some(Presence {
                    kind: site.kind,
                    return_pos: site.pos + site.normal * OUT_OF_DOOR,
                    return_dir: site.normal,
                    label: site.label,
                    stock: site.stock,
                });
                Some((world_of(r.spawn()), Vec2::NEG_Y))
            }
            Goal::Exit => {
                let Some(p) = inside.0.take() else {
                    transition.goal = None;
                    return;
                };
                commands.despawn_all::<With<InteriorPart>>();
                Some((Vec3::new(p.return_pos.x, 0.0, p.return_pos.y), p.return_dir))
            }
            Goal::Sleep => {
                let slept = hours_slept(tod.hours);
                tod.hours = WAKE_HOUR;
                flash.say(format!(
                    "Réveil à {WAKE_HOUR:.0} h ({slept:.0} h de sommeil)"
                ));
                save.write(SaveNow);
                None
            }
        };
        if let Some((dest, look)) = arrival {
            let y = player.0.translation.y;
            player.0.translation = dest.with_y(y);
            player.1.0 = dest.with_y(y);
            player.2.0 = Vec3::ZERO;
            cam.yaw = (-look.x).atan2(-look.y);
        }
    }
    let alpha = fade_alpha(transition.t);
    fade.set_if_neq(BackgroundColor(Color::BLACK.with_alpha(alpha)));
    if transition.t >= 2.0 * FADE_SECS {
        *transition = Transition::default();
    }
}

/// La personne derrière le comptoir.
#[derive(Component)]
struct Cashier;

/// La personne qui tient la caisse (P45) : debout derrière le comptoir, face à la porte. Effacée
/// avec le reste de la pièce (`InteriorPart`).
fn spawn_cashier(commands: &mut Commands, people: &mut RigFactory, label: &str) {
    // La même personne à chaque visite du même commerce.
    let seed = label
        .bytes()
        .fold(7_u64, |h, b| h * 31 % 9973 + u64::from(b));
    let person = people.spawn(
        commands,
        Look::shopkeeper(seed, [0.85, 0.84, 0.80]),
        0.4,
        Transform::from_translation(world_of(CASHIER)).with_rotation(facing(std::f32::consts::PI)),
    );
    commands
        .entity(person)
        .insert((Name::new("Caisse"), InteriorPart, Cashier));
}

/// Couleur d'accent de la pièce : celle de l'enseigne du commerce.
fn accent_of(label: &str) -> [f32; 3] {
    SIGNS
        .iter()
        .find(|s| s.label == label)
        .map_or([0.4, 0.4, 0.45], |s| s.bg.map(|c| f32::from(c) / 255.0))
}

/// Bâtit la pièce : sol, plafond, quatre murs (colliders), mobilier, porte intérieure, lumières.
fn build_room(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    r: &Room,
    accent: [f32; 3],
) {
    let layers = CollisionLayers::new(
        GameLayer::Building,
        [GameLayer::Player, GameLayer::Vehicle, GameLayer::Police],
    );
    let mut part = |commands: &mut Commands,
                    name: &str,
                    center: Vec3,
                    size: Vec3,
                    color: [f32; 3],
                    solid: bool| {
        let material = materials.add(StandardMaterial {
            base_color: Color::srgb(color[0], color[1], color[2]),
            perceptual_roughness: 0.9,
            ..default()
        });
        let mut e = commands.spawn((
            Name::new(name.to_string()),
            InteriorPart,
            Mesh3d(meshes.add(Cuboid::new(size.x, size.y, size.z))),
            MeshMaterial3d(material),
            Transform::from_translation(ORIGIN + center),
        ));
        if solid {
            e.insert((
                RigidBody::Static,
                Collider::cuboid(size.x, size.y, size.z),
                layers,
            ));
        }
    };
    let (w, d, h) = (r.width, r.depth, r.height);
    let t = WALL_THICKNESS;
    part(
        commands,
        "Sol",
        Vec3::new(0.0, -0.05, 0.0),
        Vec3::new(w + 2.0 * t, 0.1, d + 2.0 * t),
        r.floor,
        false,
    );
    part(
        commands,
        "Plafond",
        Vec3::new(0.0, h + 0.05, 0.0),
        Vec3::new(w + 2.0 * t, 0.1, d + 2.0 * t),
        r.ceiling,
        false,
    );
    let wall_y = h / 2.0;
    part(
        commands,
        "Mur nord",
        Vec3::new(0.0, wall_y, -d / 2.0 - t / 2.0),
        Vec3::new(w + 2.0 * t, h, t),
        r.wall,
        true,
    );
    part(
        commands,
        "Mur sud",
        Vec3::new(0.0, wall_y, d / 2.0 + t / 2.0),
        Vec3::new(w + 2.0 * t, h, t),
        r.wall,
        true,
    );
    part(
        commands,
        "Mur ouest",
        Vec3::new(-w / 2.0 - t / 2.0, wall_y, 0.0),
        Vec3::new(t, h, d),
        r.wall,
        true,
    );
    part(
        commands,
        "Mur est",
        Vec3::new(w / 2.0 + t / 2.0, wall_y, 0.0),
        Vec3::new(t, h, d),
        r.wall,
        true,
    );
    // Porte intérieure : cadre clair et battant sombre contre le mur sud.
    part(
        commands,
        "Porte (cadre)",
        Vec3::new(0.0, 1.175, d / 2.0 - 0.03),
        Vec3::new(1.3, 2.35, 0.06),
        [0.80, 0.78, 0.72],
        false,
    );
    part(
        commands,
        "Porte (battant)",
        Vec3::new(0.0, 1.05, d / 2.0 - 0.08),
        Vec3::new(1.0, 2.1, 0.06),
        [0.30, 0.20, 0.12],
        false,
    );
    for (i, item) in r.items.iter().enumerate() {
        let min = Vec3::from(item.min);
        let max = Vec3::from(item.max);
        let color = if item.accent { accent } else { item.color };
        part(
            commands,
            &format!("Meuble {i}"),
            (min + max) / 2.0,
            max - min,
            color,
            item.solid,
        );
    }
    for (i, l) in r.lights.iter().enumerate() {
        commands.spawn((
            Name::new(format!("Lumière {i}")),
            InteriorPart,
            PointLight {
                color: Color::srgb(1.0, 0.93, 0.80),
                intensity: LIGHT_INTENSITY,
                range: 16.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(ORIGIN + Vec3::new(l[0], h - 0.4, l[1])),
        ));
    }
}

#[cfg(test)]
mod tests {
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;

    use super::*;
    use crate::core::{DrivenBy, Model};
    use crate::player::rig::RigCache;

    #[test]
    fn fade_goes_up_then_down_and_ends_at_zero() {
        assert_eq!(fade_alpha(0.0), 0.0);
        assert!((fade_alpha(FADE_SECS) - 1.0).abs() < 1e-5, "noir au milieu");
        assert!(fade_alpha(FADE_SECS * 0.5) < fade_alpha(FADE_SECS * 0.9));
        assert!(fade_alpha(FADE_SECS * 1.5) < fade_alpha(FADE_SECS * 1.1));
        assert_eq!(fade_alpha(2.0 * FADE_SECS), 0.0);
        assert_eq!(fade_alpha(10.0), 0.0);
    }

    #[test]
    fn nearest_door_respects_the_range() {
        let site = |x: f32| Site {
            pos: Vec2::new(x, 0.0),
            normal: Vec2::Y,
            kind: Kind::Shop,
            label: "BOUTIQUE",
            prop: None,
            venue: None,
            stock: Some(Stock::General),
        };
        let doors = [site(0.0), site(5.0), site(1.2)];
        assert_eq!(
            nearest_door(&doors, Vec2::new(1.0, 0.5)).map(|d| d.0),
            Some(2)
        );
        assert!(nearest_door(&doors, Vec2::new(20.0, 0.0)).is_none());
        assert!(nearest_door(&[], Vec2::ZERO).is_none());
    }

    #[test]
    fn interiors_are_far_from_the_map() {
        // La carte tient dans ±1 km ; les pièces aussi loin que possible du brouillard (250 m).
        const { assert!(ORIGIN.x > 3000.0 && ORIGIN.z > 3000.0) };
        let spawn = world_of(room(Kind::Bank).spawn());
        assert!(spawn.x > 5000.0);
    }

    #[test]
    fn accent_follows_the_shop_sign() {
        let bank = accent_of(SIGNS[shops::BANK_FIRST].label);
        assert!(bank[2] > bank[0], "bleu");
        assert_eq!(accent_of("INCONNU"), [0.4, 0.4, 0.45]);
    }

    /// Entrer par une porte puis ressortir : le joueur est téléporté dans la pièce, puis revient
    /// devant la porte, tourné vers la rue ; les pièces disparaissent à la sortie.
    #[test]
    fn enter_and_leave_a_shop_through_the_fade() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        let site = Site {
            pos: Vec2::new(40.0, -20.0),
            normal: Vec2::new(0.0, 1.0),
            kind: Kind::Shop,
            label: "PHARMACIE",
            prop: None,
            venue: None,
            stock: Some(Stock::Care),
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .insert_resource(State::new(PlayerMode::OnFoot))
            .init_resource::<ButtonInput<Action>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
            .init_resource::<RigCache>()
            .init_resource::<OrbitCamera>()
            .init_resource::<Inside>()
            .init_resource::<Transition>()
            .init_resource::<Prompt>()
            .init_resource::<Flash>()
            .init_resource::<ShopMenu>()
            .init_resource::<Estate>()
            .init_resource::<WantedLevel>()
            .init_resource::<TimeOfDay>()
            .insert_resource(Money(0))
            .add_message::<SaveNow>()
            .insert_resource(Doors(vec![site]))
            .add_systems(Update, (interact, run_transition, show_prompt).chain());
        let player = app
            .world_mut()
            .spawn((
                Player,
                Transform::from_xyz(40.0, 0.9, -19.0),
                Position(Vec3::new(40.0, 0.9, -19.0)),
                LinearVelocity(Vec3::new(2.0, 0.0, 0.0)),
            ))
            .id();
        app.world_mut()
            .spawn((FadeOverlay, BackgroundColor(Color::NONE)));
        app.world_mut()
            .spawn((PromptText, Text::new(""), Visibility::Hidden));
        let press = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
            keys.release(Action::Interact);
            keys.clear();
            keys.press(Action::Interact);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
            keys.release(Action::Interact);
            keys.clear();
        };
        let parts = |app: &mut App| {
            let w = app.world_mut();
            w.query::<&InteriorPart>().iter(w).count()
        };

        app.update();
        assert_eq!(
            app.world().resource::<Prompt>().0.as_deref(),
            Some("E : entrer · PHARMACIE")
        );
        press(&mut app);
        for _ in 0..8 {
            app.update();
        }
        let at = app
            .world()
            .get::<Transform>(player)
            .expect("joueur")
            .translation;
        let spawn = world_of(room(Kind::Shop).spawn());
        assert!(
            (at.x - spawn.x).abs() < 1e-3 && (at.z - spawn.z).abs() < 1e-3,
            "{at:?}"
        );
        assert_eq!(at.y, 0.9);
        assert_eq!(
            app.world()
                .get::<LinearVelocity>(player)
                .expect("vitesse")
                .0,
            Vec3::ZERO
        );
        assert_eq!(
            app.world().resource::<Inside>().0.map(|p| p.kind),
            Some(Kind::Shop)
        );
        assert!(parts(&mut app) > 10, "murs, meubles et lumières");
        assert!(
            app.world().resource::<Transition>().goal.is_none(),
            "fondu terminé"
        );

        // À l'intérieur, près de la porte : invite de sortie, puis retour dehors.
        assert_eq!(
            app.world().resource::<Prompt>().0.as_deref(),
            Some("E : sortir (Boutique)")
        );
        press(&mut app);
        for _ in 0..8 {
            app.update();
        }
        let back = app
            .world()
            .get::<Transform>(player)
            .expect("joueur")
            .translation;
        assert!(
            (back.x - 40.0).abs() < 1e-3 && (back.z - (-20.0 + OUT_OF_DOOR)).abs() < 1e-3,
            "{back:?}"
        );
        assert!(app.world().resource::<Inside>().0.is_none());
        assert_eq!(parts(&mut app), 0, "la pièce est détruite");
        let yaw = app.world().resource::<OrbitCamera>().yaw;
        assert!(
            (yaw - (-0.0f32).atan2(-1.0)).abs() < 1e-4,
            "caméra tournée vers la rue : {yaw}"
        );
    }

    #[test]
    fn sleeping_always_wakes_at_eight() {
        assert_eq!(hours_slept(23.0), 9.0);
        assert_eq!(hours_slept(2.5), 5.5);
        assert_eq!(hours_slept(8.0), 0.0);
        assert!((hours_slept(9.0) - 23.0).abs() < 1e-5);
    }

    /// Acheter une planque (argent insuffisant, puis suffisant), y entrer, dormir, ranger une
    /// voiture au garage puis la ressortir devant la porte.
    #[test]
    fn buy_sleep_and_garage_round_trip() {
        use std::time::Duration;

        use bevy::asset::AssetPlugin;
        use bevy::time::TimeUpdateStrategy;
        use bevy::world_serialization::WorldAsset;

        let site = Site {
            pos: Vec2::new(40.0, -20.0),
            normal: Vec2::new(0.0, 1.0),
            kind: Kind::Home,
            label: PROPERTIES[0].name,
            prop: Some(0),
            venue: None,
            stock: None,
        };
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<WorldAsset>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .insert_resource(State::new(PlayerMode::OnFoot))
            .init_resource::<NextState<PlayerMode>>()
            .init_resource::<ButtonInput<Action>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
            .init_resource::<RigCache>()
            .init_resource::<OrbitCamera>()
            .init_resource::<Inside>()
            .init_resource::<Transition>()
            .init_resource::<Prompt>()
            .init_resource::<Flash>()
            .init_resource::<ShopMenu>()
            .init_resource::<Estate>()
            .init_resource::<WantedLevel>()
            .insert_resource(TimeOfDay {
                hours: 23.0,
                speed: 0.0,
            })
            .insert_resource(Money(1000))
            .add_message::<SaveNow>()
            .insert_resource(Doors(vec![site]))
            .add_systems(Startup, crate::vehicle::fleet::setup_fleet)
            .add_systems(
                Update,
                (interact, garage::garage_keys, run_transition, show_prompt).chain(),
            );
        let player = app
            .world_mut()
            .spawn((
                Player,
                Transform::from_xyz(40.0, 0.9, -19.0),
                Position(Vec3::new(40.0, 0.9, -19.0)),
                LinearVelocity::ZERO,
            ))
            .id();
        app.world_mut()
            .spawn((FadeOverlay, BackgroundColor(Color::NONE)));
        app.world_mut()
            .spawn((PromptText, Text::new(""), Visibility::Hidden));
        let press = |app: &mut App, key: Action| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
            keys.release(key);
            keys.clear();
            keys.press(key);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
            keys.release(key);
            keys.clear();
        };
        let prompt = |app: &App| app.world().resource::<Prompt>().0.clone();

        // Trop cher : l'invite propose l'achat, mais l'argent ne bouge pas.
        app.update();
        assert_eq!(
            prompt(&app),
            Some(format!("E : acheter · {} (2 500 €)", PROPERTIES[0].name))
        );
        press(&mut app, Action::Interact);
        assert_eq!(app.world().resource::<Money>().0, 1000);
        assert!(!app.world().resource::<Estate>().owns(PROPERTIES[0].id));
        assert!(app.world().resource::<Flash>().text.contains("2 500"));

        // Assez d'argent : achat, débit, et la porte propose désormais d'entrer.
        app.world_mut().resource_mut::<Money>().0 = 3000;
        press(&mut app, Action::Interact);
        assert_eq!(app.world().resource::<Money>().0, 500);
        assert!(app.world().resource::<Estate>().owns(PROPERTIES[0].id));
        app.update();
        assert_eq!(
            prompt(&app),
            Some(format!("E : entrer · {}", PROPERTIES[0].name))
        );

        // Entrer, aller au lit, dormir : l'heure passe à 8 h.
        press(&mut app, Action::Interact);
        for _ in 0..8 {
            app.update();
        }
        assert_eq!(
            app.world().resource::<Inside>().0.map(|p| p.kind),
            Some(Kind::Home)
        );
        let bed = world_of(BED) + Vec3::new(1.2, 0.0, 0.0);
        let mut e = app.world_mut().entity_mut(player);
        e.get_mut::<Transform>().expect("tf").translation = bed.with_y(0.9);
        app.update();
        assert!(
            prompt(&app)
                .as_deref()
                .is_some_and(|p| p.starts_with("E : dormir")),
            "{:?}",
            prompt(&app)
        );
        press(&mut app, Action::Interact);
        for _ in 0..8 {
            app.update();
        }
        assert_eq!(app.world().resource::<TimeOfDay>().hours, WAKE_HOUR);
        assert!(
            app.world().resource::<Inside>().0.is_some(),
            "toujours dedans"
        );

        // Dehors, au volant : G range la voiture ; à pied : G la ressort devant la porte.
        app.world_mut().resource_mut::<Inside>().0 = None;
        let mut e = app.world_mut().entity_mut(player);
        e.get_mut::<Transform>().expect("tf").translation = Vec3::new(40.0, 0.9, -12.0);
        let car = app
            .world_mut()
            .spawn((
                Vehicle {
                    kind: crate::core::VehicleKind::Sports,
                    value: 100,
                },
                Model { spec: 3, paint: 2 },
                DrivenBy(player),
                Transform::from_xyz(40.0, 0.5, -14.0),
                LinearVelocity::ZERO,
            ))
            .id();
        *app.world_mut().resource_mut::<State<PlayerMode>>() = State::new(PlayerMode::Driving);
        press(&mut app, Action::Garage);
        assert!(app.world().get_entity(car).is_err(), "voiture rangée");
        let estate = app.world().resource::<Estate>();
        assert_eq!(estate.garage.len(), 1);
        assert_eq!((estate.garage[0].spec, estate.garage[0].paint), (3, 2));

        *app.world_mut().resource_mut::<State<PlayerMode>>() = State::new(PlayerMode::OnFoot);
        press(&mut app, Action::Garage);
        assert!(app.world().resource::<Estate>().garage.is_empty());
        let world = app.world_mut();
        let out: Vec<(Model, Vec3)> = world
            .query::<(&Model, &Transform)>()
            .iter(world)
            .map(|(m, t)| (*m, t.translation))
            .collect();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, Model { spec: 3, paint: 2 });
        assert!(
            (out[0].1.x - 40.0).abs() < 1e-3
                && (out[0].1.z - (-20.0 + garage::OUT_DISTANCE)).abs() < 1e-3,
            "{:?}",
            out[0].1
        );
    }

    /// À l'intérieur d'une pharmacie, au comptoir : E ouvre le menu, ↓ puis Entrée achètent le
    /// lot de trousses, l'argent baisse, E referme sans rouvrir. Loin du comptoir, le menu se ferme.
    #[test]
    fn counter_menu_buys_and_closes() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        use crate::session::estate::Gear;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .insert_resource(State::new(PlayerMode::OnFoot))
            .init_resource::<ButtonInput<Action>>()
            .init_resource::<Inside>()
            .init_resource::<Transition>()
            .init_resource::<Prompt>()
            .init_resource::<Flash>()
            .init_resource::<Estate>()
            .init_resource::<Gear>()
            .init_resource::<ShopMenu>()
            .init_resource::<WantedLevel>()
            .insert_resource(Money(500))
            .add_message::<SaveNow>()
            .insert_resource(Doors(Vec::new()))
            .add_systems(Update, (shop::menu_keys, interact).chain());
        let counter = world_of(COUNTER);
        let player = app
            .world_mut()
            .spawn((
                Player,
                Transform::from_translation(counter.with_y(0.9)),
                Position(counter),
                LinearVelocity::ZERO,
            ))
            .id();
        app.world_mut().resource_mut::<Inside>().0 = Some(Presence {
            kind: Kind::Shop,
            return_pos: Vec2::ZERO,
            return_dir: Vec2::Y,
            label: "PHARMACIE",
            stock: Some(Stock::Care),
        });
        let press = |app: &mut App, key: Action| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
            keys.release(key);
            keys.clear();
            keys.press(key);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
            keys.release(key);
            keys.clear();
        };
        app.update();
        assert_eq!(
            app.world().resource::<Prompt>().0.as_deref(),
            Some("E : acheter")
        );
        press(&mut app, Action::Interact);
        assert!(app.world().resource::<ShopMenu>().open.is_some());
        press(&mut app, Action::MoveDown);
        press(&mut app, Action::Confirm);
        assert_eq!(
            app.world().resource::<Money>().0,
            500 - shop::MEDKIT_PACK_PRICE
        );
        assert_eq!(app.world().resource::<Gear>().medkits, 3);
        assert!(app.world().resource::<Flash>().text.contains("Lot"));
        // Trop cher : refus, rien ne change.
        app.world_mut().resource_mut::<Money>().0 = 10;
        press(&mut app, Action::Confirm);
        assert_eq!(app.world().resource::<Money>().0, 10);
        assert_eq!(app.world().resource::<Gear>().medkits, 3);
        // E referme et ne rouvre pas dans la même image.
        press(&mut app, Action::Interact);
        assert!(app.world().resource::<ShopMenu>().open.is_none());
        // Rouvrir puis s'éloigner : le menu se ferme tout seul.
        press(&mut app, Action::Interact);
        assert!(app.world().resource::<ShopMenu>().open.is_some());
        let mut e = app.world_mut().entity_mut(player);
        e.get_mut::<Transform>().expect("tf").translation.x += 8.0;
        app.update();
        assert!(app.world().resource::<ShopMenu>().open.is_none());
    }
}
