//! Intérieurs (P38) : une porte marquée sur la façade des commerces, E pour entrer, fondu au
//! noir, puis une pièce générique (boutique ou banque) construite loin de la carte. Ressortir
//! ramène devant la porte. Le niveau de recherche continue d'évoluer à l'intérieur (la police ne
//! peut simplement pas y venir). P39 ajoute les planques à acheter (maison, garage) : on dort
//! dans le lit d'une maison, on range et on sort ses voitures avec G (voir `garage`).
//!
//! Les pièces sont bâties à l'entrée et détruites à la sortie, à `ORIGIN` (6 km de la carte).
//! Le sol n'a pas de collider (terrain plat : Y verrouillé), les murs et les meubles solides si.

mod build;
pub(crate) mod furniture;
mod garage;
pub mod layout;
mod panic;
pub(crate) mod print;
pub mod props;
pub(crate) mod range;
pub mod set;
pub mod shop;
pub mod venues;

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::core::{
    AppState, DrivenBy, GameSet, Health, MapData, Money, Player, PlayerMode, TimeOfDay, Vehicle,
    WantedLevel,
};
use crate::input::offers::{PRIORITY_PLACE, from_prompt};
use crate::input::{Action, LastDevice, Offers, actions::binding_hint};
use crate::map::shops::{self, Icon, SIGNS, SignType};
use crate::map::{MeshData, atlas_image, shopfront, to_mesh};
use crate::player::OrbitCamera;
use crate::player::rig::{RigFactory, look::Look, pose::Act};
use crate::player::{Enterable, Occupied, nearest_enterable};
use crate::police::officers::facing;
use crate::session::SaveNow;
use crate::session::estate::Estate;
pub use build::Decorator;
use build::{RoomSkins, Show, showroom_cars};
pub use layout::stand;
use layout::{
    BACK_RANGE, BED, CASHIER, COUNTER, COUNTER_RANGE, EXIT_RANGE, HOSTAGES, Kind, RANGE_DOOR,
    SLEEP_RANGE, STAND_ASIDE, Size, Trade, VAULT, daylight, room, size_of,
};
use panic::{Temper, Unrest};
use props::PROPERTIES;
use shop::{Menu, ShopMenu, Stock, stock_for};
use venues::VENUES;

/// Coin de la zone où l'on bâtit les pièces : hors de la carte (±1 km) et du brouillard.
const ORIGIN: Vec3 = Vec3::new(6000.0, 0.0, 6000.0);
/// Distance à laquelle une porte propose d'entrer (m).
const ENTER_RANGE: f32 = 2.2;
/// Durée d'un demi-fondu (s).
const FADE_SECS: f32 = 0.3;
/// Le joueur ressort à cette distance devant la porte (m).
const OUT_OF_DOOR: f32 = 1.3;
/// Durée d'un message bref (s).
const FLASH_SECS: f32 = 3.0;
/// Vitesse à laquelle un client assis se lève et se rassoit (m/s).
const RISE_SPEED: f32 = 1.4;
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
pub struct Doors(Vec<Site>);

impl Doors {
    /// Une porte où l'on entre à pied est-elle à portée de `me`, et plus proche que `other` (m) ?
    /// La touche E est alors pour elle, pas pour une voiture.
    pub fn closer_than(&self, me: Vec2, other: f32) -> bool {
        nearest_door(&self.0, me).is_some_and(|(_, d)| d <= other)
    }
}

impl Site {
    /// Graine du lieu : les mêmes personnes à chaque visite, d'autres dans la boutique voisine.
    fn seed(&self) -> u64 {
        let at = self.pos.abs() * 10.0;
        seed_of(self.label) + at.x as u64 + at.y as u64
    }
}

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
    /// Sortie de service, si ce lieu en a une.
    pub back: Option<BackWay>,
}

/// La sortie de service d'un commerce : où elle est dans la pièce, et où elle débouche dehors.
/// De quoi filer pendant que la police surveille l'entrée.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackWay {
    /// Devant la porte, dans la pièce (repère de la pièce).
    pub spot: [f32; 2],
    /// Dehors : position, et direction du regard en sortant.
    pub out: Vec2,
    pub dir: Vec2,
}

/// Une cour débouche sur une autre façade : la porte la plus proche dans ces distances (m),
/// tournée de préférence vers une autre rue.
const BACK_OUT: (f32, f32) = (22.0, 110.0);

/// Où débouche la sortie de service de la porte `from` : devant une autre porte du pâté de
/// maisons, qui ne regarde pas la même rue si c'est possible.
fn back_way(doors: &[Site], from: usize) -> Option<(Vec2, Vec2)> {
    let here = doors[from];
    doors
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != from)
        .map(|(_, s)| (s, s.pos.distance(here.pos)))
        .filter(|(_, d)| (BACK_OUT.0..=BACK_OUT.1).contains(d))
        .min_by(|(a, da), (b, db)| {
            let same_street = |s: &Site| s.normal.dot(here.normal) > 0.5;
            same_street(a).cmp(&same_street(b)).then(da.total_cmp(db))
        })
        .map(|(s, _)| (s.pos + s.normal * OUT_OF_DOOR, s.normal))
}

impl Presence {
    /// Dimensions de la pièce où l'on est.
    fn size(&self) -> Size {
        size_of(self.kind, Trade::of(self.label, self.stock))
    }
}

/// Le joueur est dans un intérieur : `Some` tant qu'il y est. La sauvegarde et la minimap lisent
/// `return_pos` pour ne jamais enregistrer une position hors de la carte.
#[derive(Resource, Default)]
pub struct Inside(pub Option<Presence>);

impl Inside {
    /// Où la rue situe ce qui se passe en `pos` : devant la porte si c'est dans une pièce.
    pub fn street(&self, pos: Vec3) -> Vec3 {
        self.0.map_or(pos, |p| {
            Vec3::new(p.return_pos.x, pos.y - ORIGIN.y, p.return_pos.y)
        })
    }

    /// Au stand de tir : on peut y tirer, et les balles sont fournies.
    pub fn range(&self) -> bool {
        self.0.is_some_and(|p| p.kind == Kind::Range)
    }
}

/// Où se trouve le joueur dans la ville. Son propre `Transform` ne suffit pas : il reste figé là
/// où il est monté en voiture, et il est hors de la carte dans un intérieur.
#[derive(bevy::ecs::system::SystemParam)]
pub struct InTown<'w, 's> {
    inside: Option<Res<'w, Inside>>,
    player: Query<'w, 's, (Entity, &'static Transform), With<Player>>,
    driven: Query<'w, 's, (&'static DrivenBy, &'static Transform), Without<Player>>,
}

impl InTown<'_, '_> {
    /// Sa voiture s'il conduit, la porte par où il est entré s'il est à l'intérieur, sinon lui.
    pub fn pos(&self) -> Option<Vec2> {
        if let Some(p) = self.inside.as_ref().and_then(|i| i.0) {
            return Some(p.return_pos);
        }
        let (me, on_foot) = self.player.single().ok()?;
        let car = self.driven.iter().find(|(d, _)| d.0 == me);
        Some(car.map_or(on_foot, |(_, t)| t).translation.xz())
    }

    pub fn indoors(&self) -> bool {
        self.inside.as_ref().is_some_and(|i| i.0.is_some())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Goal {
    Enter(usize),
    Exit,
    /// Par la sortie de service.
    ExitBack,
    Sleep,
    /// De l'armurerie au stand de tir.
    Range,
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
pub(crate) struct Prompt(Option<String>);

impl Prompt {
    /// Propose une action hors des portes et des boutiques, si rien d'autre n'est proposé ; à
    /// appeler après `InteractSet`, qui vide l'invite à chaque image.
    pub fn invite(&mut self, text: &str) {
        self.0.get_or_insert_with(|| text.to_owned());
    }
}

#[derive(Component)]
struct InteriorPart;
#[derive(Component)]
struct FadeOverlay;
#[derive(Component)]
struct PromptText;

/// Portes, boutiques et conversations : elles passent avant les voitures et consomment la touche
/// E (`clear_just_pressed`), pour qu'une pression ne fasse jamais deux choses.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InteractSet;

/// Plus loin que ça du bloc des intérieurs (m), le joueur n'est plus dans une pièce.
const ROOM_REACH: f32 = 200.0;

pub struct InteriorPlugin;

impl Plugin for InteriorPlugin {
    fn build(&self, app: &mut App) {
        panic::plugin(app);
        range::plugin(app);
        app.init_resource::<Doors>()
            .init_resource::<Inside>()
            .init_resource::<Transition>()
            .init_resource::<Prompt>()
            .init_resource::<Flash>()
            .init_resource::<ShopMenu>()
            .init_resource::<PropertyMarks>()
            .init_resource::<RoomSkins>()
            .init_resource::<Offers>()
            .add_message::<ForceExit>()
            .add_message::<VisitRequest>()
            .add_systems(OnEnter(AppState::Playing), (build_doors, spawn_ui))
            .add_systems(
                OnExit(AppState::Playing),
                // La sauvegarde lit encore `Inside` : la porte, pas la pièce hors de la carte.
                leave_all.after(crate::session::save_on_leave),
            )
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
                    offer_prompt,
                )
                    .chain()
                    .in_set(InteractSet)
                    .in_set(GameSet::Input)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (
                    refresh_marks,
                    run_transition,
                    notice_absence,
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
    mut images: ResMut<Assets<Image>>,
    mut inside: ResMut<Inside>,
    mut transition: ResMut<Transition>,
) {
    *inside = Inside::default();
    *transition = Transition::default();
    let placed = shops::place(&map);
    let sites: Vec<Site> = shops::doors(&placed)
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
    // Les portes des commerces de rue sont dans leur devanture (`map::shopfront`). Restent celles
    // des planques et des lieux spéciaux, faites des mêmes pièces.
    let paint = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.65,
        ..default()
    });
    let signs = venue_signs();
    let sign_mat = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(atlas_image(shops::atlas_of(&signs)))),
        perceptual_roughness: 0.6,
        ..default()
    });
    for s in sites
        .iter()
        .filter(|s| s.prop.is_some() || s.venue.is_some())
    {
        let look = s.venue.map_or_else(
            || shopfront::house_door(s.kind),
            |v| shopfront::venue_front(VENUES[v].accent),
        );
        // Le repère de la porte a son +Z vers la rue : lacet = atan2(nx, nz).
        let place = Transform::from_xyz(s.pos.x, 0.0, s.pos.y)
            .with_rotation(Quat::from_rotation_y(s.normal.x.atan2(s.normal.y)));
        let mut door = commands.spawn((
            Name::new(format!("Porte {}", s.label)),
            DespawnOnExit(AppState::Playing),
            Mesh3d(meshes.add(to_mesh(look))),
            MeshMaterial3d(paint.clone()),
            place,
        ));
        if let Some(v) = s.venue {
            door.with_child((
                Name::new("Enseigne"),
                Mesh3d(meshes.add(to_mesh(venue_sign(v)))),
                MeshMaterial3d(sign_mat.clone()),
            ));
        }
    }
    info!("intérieurs : {} portes", sites.len());
    commands.insert_resource(Doors(sites));
}

/// Enseignes écrites des lieux spéciaux, dans l'ordre de `VENUES`.
fn venue_signs() -> Vec<SignType> {
    VENUES
        .iter()
        .map(|v| {
            let icon = match v.stock {
                Stock::Dealer => Icon::Gem,
                Stock::Paint => Icon::Flower,
                _ => Icon::Eyes,
            };
            let bg = v.accent.map(|c| (c * 200.0) as u8);
            shops::sign(v.name, bg, [245, 240, 226], icon)
        })
        .collect()
}

/// Panneau de l'enseigne n° `i`, dans le repère de la porte.
fn venue_sign(i: usize) -> MeshData {
    let (w, y, h, z) = shopfront::VENUE_SIGN;
    let [u0, v0, u1, v1] = shops::sign_uv(i);
    let x = w / 2.0;
    let mut m = MeshData::default();
    m.push_quad(
        [[-x, y, z], [x, y, z], [x, y + h, z], [-x, y + h, z]],
        [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
        [0.0, 0.0, 1.0],
        [1.0; 4],
    );
    m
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

/// Le joueur a quitté la pièce sans passer par la porte (hôpital, commissariat) : on n'est plus
/// « à l'intérieur ». Sans cela, plus aucune porte ni arme ne marcherait dehors.
fn notice_absence(
    mut commands: Commands,
    mut inside: ResMut<Inside>,
    transition: Res<Transition>,
    player: Single<&Transform, With<Player>>,
) {
    let away = player.translation.xz().distance(ORIGIN.xz()) > ROOM_REACH;
    if inside.0.is_some() && transition.goal.is_none() && away {
        commands.despawn_all::<With<InteriorPart>>();
        inside.0 = None;
    }
}

/// Retour au menu : les pièces disparaissent (le monde est vidé par le menu principal).
fn leave_all(
    mut commands: Commands,
    mut inside: ResMut<Inside>,
    mut transition: ResMut<Transition>,
    mut flash: ResMut<Flash>,
    mut prompt: ResMut<Prompt>,
    mut menu: ResMut<ShopMenu>,
) {
    commands.despawn_all::<With<InteriorPart>>();
    *inside = Inside::default();
    *transition = Transition::default();
    // La partie suivante ne reprend ni message, ni menu d'achat, ni peinture en attente.
    *flash = Flash::default();
    *prompt = Prompt::default();
    *menu = ShopMenu::default();
}

/// Pour `--bench` : bâtit une banque comme si on y était entré (mesure et capture).
pub fn bench_room(commands: &mut Commands, people: &mut RigFactory, decor: &mut Decorator) {
    let accent = accent_of(SIGNS[shops::BANK_FIRST].label);
    let plan = room(Kind::Bank, Trade::General, accent, 1.0);
    decor.build(commands, people, plan, 1, &[]);
    spawn_hostages(commands, people);
}

/// Bâtit l'intérieur d'une porte : la pièce, les gens, les voitures exposées ou rangées. Rend la
/// place de la sortie de service dans la pièce.
fn furnish(
    commands: &mut Commands,
    people: &mut RigFactory,
    decor: &mut Decorator,
    site: &Site,
    estate: &Estate,
    hours: f32,
) -> Option<[f32; 2]> {
    let trade = Trade::of(site.label, site.stock);
    let accent = site
        .venue
        .map_or_else(|| accent_of(site.label), |v| VENUES[v].accent);
    let shows: Vec<Show> = match (site.kind, trade) {
        (Kind::Shop, Trade::Dealer) => showroom_cars(),
        // Une voiture en cours de peinture.
        (Kind::Shop, Trade::Bodyshop) => vec![(1, 3)],
        // Les voitures rangées dans ce garage.
        (Kind::Garage, _) => site.prop.map_or_else(Vec::new, |i| {
            let id = PROPERTIES[i].id;
            let kept = estate.garage.iter().filter(|c| c.prop == id);
            kept.map(|c| (c.spec, c.paint)).collect()
        }),
        _ => Vec::new(),
    };
    let plan = room(site.kind, trade, accent, daylight(hours));
    let back = plan.back;
    let seed = site.seed();
    decor.build(commands, people, plan, seed, &shows);
    match site.kind {
        Kind::Shop => spawn_cashier(commands, people, seed, site.stock),
        Kind::Bank => spawn_hostages(commands, people),
        _ => {}
    }
    back
}

/// Entre directement dans un lieu, par son nom court, ou s'arrête devant sa porte (scénarios de
/// mise au point).
#[derive(Message, Debug, Clone)]
pub struct VisitRequest {
    pub place: String,
    pub outside: bool,
}

/// Recul devant la porte pour regarder une devanture (m).
const FACADE_VIEW: f32 = 4.5;
/// Et la devanture se regarde un peu de biais (rad).
pub const FACADE_TURN: f32 = 0.35;

fn visit(
    mut requests: MessageReader<VisitRequest>,
    doors: Res<Doors>,
    mut transition: ResMut<Transition>,
    mut cam: ResMut<OrbitCamera>,
    mut player: Single<&mut Position, With<Player>>,
) {
    let Some(request) = requests.read().last() else {
        return;
    };
    let wanted = |s: &Site| match request.place.as_str() {
        "shop" => s.kind == Kind::Shop && s.venue.is_none(),
        "bank" => s.kind == Kind::Bank,
        "house" => s.kind == Kind::Home,
        "garage" => s.kind == Kind::Garage,
        "dealer" => s.stock == Some(Stock::Dealer),
        "bodyshop" => s.stock == Some(Stock::Paint),
        "armory" => s.stock == Some(Stock::Arms),
        label => s.label.eq_ignore_ascii_case(label),
    };
    let Some(i) = doors.0.iter().position(wanted) else {
        return;
    };
    if request.outside {
        let site = doors.0[i];
        let at = site.pos + site.normal * FACADE_VIEW;
        (player.x, player.z) = (at.x, at.y);
        cam.yaw = site.normal.x.atan2(site.normal.y) + FACADE_TURN;
    } else {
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

/// Les personnes de la banque : des clients dans la salle, une personne au guichet, un vigile.
fn spawn_hostages(commands: &mut Commands, people: &mut RigFactory) {
    for (k, (at, yaw)) in HOSTAGES.into_iter().enumerate() {
        let look = match k {
            2 => Look::shopkeeper(61, [0.16, 0.20, 0.32]),
            4 => Look::officer(false, 2),
            k => Look::civilian(17 + 5 * k as u64),
        };
        let person = people.spawn(
            commands,
            look,
            0.23 * k as f32,
            Transform::from_translation(world_of(at)).with_rotation(facing(yaw)),
        );
        let temper = if k == HOSTAGES.len() - 1 {
            Temper::guard()
        } else {
            Temper::bystander()
        };
        commands
            .entity(person)
            .insert((Name::new("Otage"), InteriorPart, Hostage, temper));
    }
}

/// Ce que fait un client quand personne ne le menace et, s'il est assis, son siège et l'endroit
/// où il se lève (monde).
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct Calm {
    pub act: Act,
    pub seat: Option<[Vec3; 2]>,
}

/// Où se tient le client au comptoir (plan XZ monde) : le braquage s'y déclenche (P45).
pub fn counter_world() -> Vec2 {
    world_of(COUNTER).xz()
}

/// Devant la porte par où on ressort (plan XZ monde) : l'entrée, ou la sortie de service si
/// `back` et si le lieu en a une.
pub fn way_out(p: &Presence, back: bool) -> Vec2 {
    let spot = p.back.filter(|_| back).map(|b| b.spot);
    let door = p.size().door();
    world_of(spot.unwrap_or([door[0], door[1]])).xz()
}

/// Le même point, dans le plan XZ (scénarios de mise au point).
pub(crate) fn room_point(p: [f32; 2]) -> Vec2 {
    world_of(p).xz()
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
    mut keys: ResMut<ButtonInput<Action>>,
    hands: Occupied,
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
    vehicles: Query<
        Enterable,
        (
            With<Vehicle>,
            Without<Player>,
            Without<crate::traffic::Broken>,
        ),
    >,
    unrest: Res<Unrest>,
) {
    prompt.0 = None;
    if unrest.closed() && inside.0.is_some() {
        menu.open = None;
    }
    if menu.open.is_some() || hands.busy() {
        return;
    }
    let (Ok(tf), PlayerMode::OnFoot) = (player.single(), mode.get()) else {
        return;
    };
    if transition.goal.is_some() {
        // Pendant le fondu, E ne le fait pas aussi monter dans la voiture garée devant la porte.
        keys.clear_just_pressed(Action::Interact);
        return;
    }
    let me = Vec2::new(tf.translation.x, tf.translation.z);
    let go = keys.just_pressed(Action::Interact);
    if let Some(p) = inside.0 {
        let door = world_of(p.size().door());
        if Vec2::new(door.x, door.z).distance(me) <= EXIT_RANGE {
            prompt.0 = Some(format!("E : sortir · {}", p.label));
            if go {
                keys.clear_just_pressed(Action::Interact);
                *transition = Transition {
                    goal: Some(Goal::Exit),
                    ..default()
                };
            }
        } else if p
            .back
            .is_some_and(|b| world_of(b.spot).xz().distance(me) <= BACK_RANGE)
        {
            prompt.0 = Some("E : sortie de service".to_owned());
            if go {
                keys.clear_just_pressed(Action::Interact);
                *transition = Transition {
                    goal: Some(Goal::ExitBack),
                    ..default()
                };
            }
        } else if p.stock == Some(Stock::Arms)
            && world_of(RANGE_DOOR).xz().distance(me) <= BACK_RANGE
            && !unrest.at_gunpoint()
            && wanted.stars == 0
        // après un braquage, il reste la sortie de service
        {
            prompt.0 = Some("E : stand de tir".to_owned());
            if go {
                keys.clear_just_pressed(Action::Interact);
                *transition = Transition {
                    goal: Some(Goal::Range),
                    ..default()
                };
            }
        } else if let Some(stock) = p.stock.filter(|s| *s != Stock::Paint) // voir `bodyshop_open`
            && world_of(COUNTER).xz().distance(me) <= COUNTER_RANGE
            && !unrest.at_gunpoint()
        {
            prompt.0 = Some(if stock == Stock::Arms {
                "E : voir les armes".to_owned()
            } else {
                "E : acheter".to_owned()
            });
            if go && !menu.just_closed {
                keys.clear_just_pressed(Action::Interact);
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
                        keys.clear_just_pressed(Action::Interact);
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
    if hands.aloft() {
        return; // sur un toit : la porte est en bas
    }
    let Some((i, d)) = nearest_door(&doors.0, me) else {
        return;
    };
    // Une voiture plus proche que la porte garde la touche E, si on peut y monter.
    let car = nearest_enterable(tf.translation, vehicles.iter())
        .and_then(|e| vehicles.get(e).ok())
        .map(|(_, t, ..)| t.translation.xz().distance(me));
    if car.is_some_and(|c| c < d) {
        return;
    }
    let site = doors.0[i];
    let Some(def) = site.prop.map(|p| &PROPERTIES[p]) else {
        prompt.0 = Some(format!("E : entrer · {}", site.label));
        if go {
            keys.clear_just_pressed(Action::Interact);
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
            keys.clear_just_pressed(Action::Interact);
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
            keys.clear_just_pressed(Action::Interact);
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

/// L'invite à l'écran devient un bouton de la manette téléphone : « E : entrer · PHARMACIE » donne
/// le bouton Agir « Entrer · PHARMACIE », « G : ranger · … » le bouton Garage.
fn offer_prompt(prompt: Res<Prompt>, mut offers: ResMut<Offers>) {
    let Some(text) = &prompt.0 else { return };
    for (key, action) in [("E", Action::Interact), ("G", Action::Garage)] {
        if let Some(label) = from_prompt(text, key) {
            offers.offer(action, PRIORITY_PLACE, label);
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

/// L'invite telle qu'on l'affiche : à la manette, « E : » devient le nom du bouton.
fn shown_prompt(text: &str, device: LastDevice) -> String {
    match (
        text.strip_prefix("E : "),
        binding_hint(Action::Interact, device),
    ) {
        (Some(rest), Some(key)) => format!("{key} : {rest}"),
        _ => text.to_owned(),
    }
}

/// Affiche le dernier message bref tant qu'il dure, puis l'invite en cours : près d'une porte,
/// l'invite est toujours là, et elle cacherait la réponse à ce qu'on vient de faire.
fn show_prompt(
    time: Res<Time<Real>>,
    device: Option<Res<LastDevice>>,
    prompt: Res<Prompt>,
    mut flash: ResMut<Flash>,
    mut text: Single<(&mut Text, &mut Visibility), With<PromptText>>,
) {
    flash.left = (flash.left - time.delta_secs()).max(0.0);
    let device = device.map_or(LastDevice::Keyboard, |d| *d);
    let shown = if flash.left > 0.0 {
        Some(flash.text.clone())
    } else {
        prompt.0.as_deref().map(|s| shown_prompt(s, device))
    };
    match shown {
        Some(s) => {
            if text.0.0 != s {
                text.0.0 = s;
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
    mut decor: Decorator,
    estate: Res<Estate>,
    mut cam: ResMut<OrbitCamera>,
    mut tod: ResMut<TimeOfDay>,
    mut flash: ResMut<Flash>,
    mut save: MessageWriter<SaveNow>,
    mut fade: Single<&mut BackgroundColor, With<FadeOverlay>>,
    hands: Occupied,
    mut player: Single<
        (
            &mut Transform,
            &mut Position,
            &mut LinearVelocity,
            Option<&mut Health>,
        ),
        With<Player>,
    >,
) {
    let Some(goal) = transition.goal else {
        fade.set_if_neq(BackgroundColor(Color::NONE));
        return;
    };
    if !transition.done && hands.helpless() && !matches!(goal, Goal::Exit | Goal::ExitBack) {
        // Abattu ou arrêté pendant le fondu : il n'entre pas.
        *transition = Transition::default();
        return;
    }
    transition.t += time.delta_secs();
    if transition.t >= FADE_SECS && !transition.done {
        transition.done = true;
        let arrival: Option<(Vec3, Vec2)> = match goal {
            Goal::Enter(i) => {
                let site = doors.0[i];
                commands.despawn_all::<With<InteriorPart>>();
                let spot = furnish(
                    &mut commands,
                    &mut people,
                    &mut decor,
                    &site,
                    &estate,
                    tod.hours,
                );
                let back = spot
                    .zip(back_way(&doors.0, i))
                    .map(|(spot, (out, dir))| BackWay { spot, out, dir });
                inside.0 = Some(Presence {
                    kind: site.kind,
                    return_pos: site.pos + site.normal * OUT_OF_DOOR,
                    return_dir: site.normal,
                    label: site.label,
                    stock: site.stock,
                    back,
                });
                let size = size_of(site.kind, Trade::of(site.label, site.stock));
                Some((world_of(size.spawn()), Vec2::NEG_Y))
            }
            Goal::Exit | Goal::ExitBack => {
                let Some(p) = inside.0.take() else {
                    transition.goal = None;
                    return;
                };
                commands.despawn_all::<With<InteriorPart>>();
                let (out, dir) = p
                    .back
                    .filter(|_| goal == Goal::ExitBack)
                    .map_or((p.return_pos, p.return_dir), |b| (b.out, b.dir));
                Some((Vec3::new(out.x, 0.0, out.y), dir))
            }
            Goal::Range => {
                let Some(p) = inside.0.as_mut() else {
                    transition.goal = None;
                    return;
                };
                commands.despawn_all::<With<InteriorPart>>();
                (p.kind, p.stock, p.back) = (Kind::Range, None, None);
                let site = Site {
                    pos: p.return_pos,
                    normal: p.return_dir,
                    kind: p.kind,
                    label: p.label,
                    prop: None,
                    venue: None,
                    stock: None,
                };
                furnish(
                    &mut commands,
                    &mut people,
                    &mut decor,
                    &site,
                    &estate,
                    tod.hours,
                );
                Some((world_of(p.size().spawn()), Vec2::NEG_Y))
            }
            Goal::Sleep => {
                let slept = hours_slept(tod.hours);
                tod.hours = WAKE_HOUR;
                // Une nuit de sommeil soigne.
                if let Some(health) = player.3.as_deref_mut() {
                    health.hp = health.max;
                }
                // Le jour s'est levé derrière les fenêtres : la chambre est refaite.
                let site = inside.0.and_then(|p| {
                    let here = |s: &&Site| s.kind == p.kind && s.label == p.label;
                    doors.0.iter().find(here).copied()
                });
                if let Some(site) = site {
                    commands.despawn_all::<With<InteriorPart>>();
                    furnish(
                        &mut commands,
                        &mut people,
                        &mut decor,
                        &site,
                        &estate,
                        WAKE_HOUR,
                    );
                }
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

/// Part de la graine d'un lieu qui vient de son enseigne (voir `Site::seed`).
fn seed_of(label: &str) -> u64 {
    label
        .bytes()
        .fold(7_u64, |h, b| h * 31 % 9973 + u64::from(b))
}

/// La personne qui tient la caisse (P45) : debout derrière le comptoir, face à la porte. Effacée
/// avec le reste de la pièce (`InteriorPart`).
fn spawn_cashier(
    commands: &mut Commands,
    people: &mut RigFactory,
    seed: u64,
    stock: Option<Stock>,
) {
    let person = people.spawn(
        commands,
        Look::shopkeeper(seed, [0.85, 0.84, 0.80]),
        0.4,
        Transform::from_translation(world_of(CASHIER)).with_rotation(facing(std::f32::consts::PI)),
    );
    commands.entity(person).insert((
        Name::new("Caisse"),
        InteriorPart,
        Cashier,
        Temper::keeper(stock == Some(Stock::Arms), seed),
    ));
}

/// Couleur d'accent de la pièce : celle de l'enseigne du commerce.
fn accent_of(label: &str) -> [f32; 3] {
    SIGNS
        .iter()
        .find(|s| s.label == label)
        .map_or([0.4, 0.4, 0.45], |s| s.bg.map(|c| f32::from(c) / 255.0))
}

#[cfg(test)]
mod tests {
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;

    use super::*;
    use crate::core::Model;
    use crate::player::rig::RigCache;

    /// Deux boutiques de la même enseigne n'ont pas le même commerçant.
    #[test]
    fn two_shops_of_a_trade_have_their_own_people() {
        let site = |x: f32, z: f32| Site {
            pos: Vec2::new(x, z),
            normal: Vec2::Y,
            kind: Kind::Shop,
            label: "RESTAURANT",
            prop: None,
            venue: None,
            stock: Some(Stock::General),
        };
        assert_eq!(site(12.3, -40.0).seed(), site(12.3, -40.0).seed());
        let seeds: std::collections::HashSet<u64> =
            (0..40).map(|k| site(17.3 * k as f32, 5.0).seed()).collect();
        assert!(seeds.len() > 35, "{} graines", seeds.len());
    }

    #[test]
    fn the_prompt_names_the_pad_button() {
        let text = "E : entrer · PHARMACIE";
        assert_eq!(shown_prompt(text, LastDevice::Keyboard), text);
        let pad = shown_prompt(text, LastDevice::Gamepad);
        assert!(
            pad.ends_with(" : entrer · PHARMACIE") && pad != text,
            "{pad}"
        );
        let garage = "G : ranger · Berline";
        assert_eq!(shown_prompt(garage, LastDevice::Gamepad), garage);
    }

    #[test]
    fn fade_goes_up_then_down_and_ends_at_zero() {
        assert_eq!(fade_alpha(0.0), 0.0);
        assert!((fade_alpha(FADE_SECS) - 1.0).abs() < 1e-5, "noir au milieu");
        assert!(fade_alpha(FADE_SECS * 0.5) < fade_alpha(FADE_SECS * 0.9));
        assert!(fade_alpha(FADE_SECS * 1.5) < fade_alpha(FADE_SECS * 1.1));
        assert_eq!(fade_alpha(2.0 * FADE_SECS), 0.0);
        assert_eq!(fade_alpha(10.0), 0.0);
    }

    /// La sortie de service mène à une autre porte du quartier, de préférence vers une autre rue,
    /// ni juste à côté ni au bout de la ville.
    #[test]
    fn the_back_way_prefers_another_street() {
        let site = |x: f32, z: f32, normal: Vec2| Site {
            pos: Vec2::new(x, z),
            normal,
            kind: Kind::Shop,
            label: "BOUTIQUE",
            prop: None,
            venue: None,
            stock: None,
        };
        let doors = [
            site(0.0, 0.0, Vec2::Y),
            site(8.0, 0.0, Vec2::Y),
            site(30.0, 0.0, Vec2::Y),
            site(20.0, -40.0, Vec2::NEG_Y),
            site(0.0, -400.0, Vec2::NEG_Y),
        ];
        let (out, facing) = back_way(&doors, 0).expect("une issue");
        assert_eq!(facing, Vec2::NEG_Y);
        assert!(out.distance(doors[3].pos + Vec2::NEG_Y * OUT_OF_DOOR) < 1e-3);
        // Sans autre rue à portée, la même rue plus loin ; seul au monde, aucune issue.
        assert_eq!(back_way(&doors[..3], 0).map(|o| o.1), Some(Vec2::Y));
        assert!(back_way(&doors[..2], 0).is_none());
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
        let spawn = world_of(size_of(Kind::Bank, Trade::General).spawn());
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
            .init_resource::<Assets<Image>>()
            .init_resource::<RoomSkins>()
            .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
            .init_resource::<RigCache>()
            .init_resource::<OrbitCamera>()
            .init_resource::<Inside>()
            .init_resource::<Transition>()
            .init_resource::<Prompt>()
            .init_resource::<Flash>()
            .init_resource::<ShopMenu>()
            .init_resource::<Unrest>()
            .init_resource::<Estate>()
            .init_resource::<WantedLevel>()
            .init_resource::<TimeOfDay>()
            .insert_resource(Money(0))
            .add_message::<SaveNow>()
            .insert_resource(Doors(vec![site]))
            .init_resource::<Offers>()
            .add_systems(First, crate::input::offers::clear)
            .add_systems(
                Update,
                (interact, offer_prompt, run_transition, show_prompt).chain(),
            );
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
        let phone =
            |app: &App| crate::input::offers::buttons(app.world().resource::<Offers>().list());
        assert_eq!(
            phone(&app),
            vec![("interact", "Entrer · PHARMACIE".to_owned())],
            "le téléphone montre le bouton de la porte"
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
        let spawn = world_of(size_of(Kind::Shop, Trade::Pharmacy).spawn());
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
            Some("E : sortir · PHARMACIE")
        );
        assert_eq!(
            phone(&app),
            vec![("interact", "Sortir · PHARMACIE".to_owned())]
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
            .init_asset::<Mesh>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<crate::vehicle::skin::CarSkin>>()
            .init_asset::<Image>()
            .init_resource::<RoomSkins>()
            .init_resource::<Assets<SkinnedMeshInverseBindposes>>()
            .init_resource::<RigCache>()
            .init_resource::<OrbitCamera>()
            .init_resource::<Inside>()
            .init_resource::<Transition>()
            .init_resource::<Prompt>()
            .init_resource::<Flash>()
            .init_resource::<ShopMenu>()
            .init_resource::<Unrest>()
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

        // Sur la place même, la voiture ressortirait sur les pieds du joueur : elle attend.
        *app.world_mut().resource_mut::<State<PlayerMode>>() = State::new(PlayerMode::OnFoot);
        let mut e = app.world_mut().entity_mut(player);
        e.get_mut::<Transform>().expect("tf").translation = Vec3::new(44.0, 0.9, -15.0);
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
            .init_resource::<Unrest>()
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
            back: None,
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

    /// La carrosserie, à pied : sa porte s'ouvre avec E comme les autres. Au comptoir, on repeint la
    /// voiture qu'on a laissée dehors ; une voiture garée du décor n'intéresse pas le peintre.
    #[test]
    fn the_body_shop_is_open_to_people_on_foot() {
        let Some(venue) = VENUES.iter().position(|v| v.stock == Stock::Paint) else {
            return; // une ville sans carrosserie
        };
        let door = Vec2::new(40.0, -20.0);
        let site = Site {
            pos: door,
            normal: Vec2::Y,
            kind: Kind::Shop,
            label: VENUES[venue].name,
            prop: None,
            venue: Some(venue),
            stock: Some(Stock::Paint),
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(State::new(PlayerMode::OnFoot))
            .init_resource::<ButtonInput<Action>>()
            .init_resource::<Inside>()
            .init_resource::<Transition>()
            .init_resource::<Prompt>()
            .init_resource::<Flash>()
            .init_resource::<Estate>()
            .init_resource::<crate::session::estate::Gear>()
            .init_resource::<ShopMenu>()
            .init_resource::<Unrest>()
            .init_resource::<WantedLevel>()
            .insert_resource(Money(500))
            .add_message::<SaveNow>()
            .insert_resource(Doors(vec![site]))
            .add_systems(
                Update,
                (shop::menu_keys, interact, shop::bodyshop_open).chain(),
            );
        let player = app
            .world_mut()
            .spawn((Player, Transform::from_xyz(40.0, 0.9, -19.0)))
            .id();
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
        let open = |app: &App| app.world().resource::<ShopMenu>().open.is_some();

        // Devant la porte : on entre.
        app.update();
        let want = format!("E : entrer · {}", VENUES[venue].name);
        assert_eq!(prompt(&app), Some(want));
        press(&mut app, Action::Interact);
        let goal = app.world().resource::<Transition>().goal;
        assert_eq!(goal, Some(Goal::Enter(0)));

        // Au comptoir, sans voiture à soi dehors : rien à peindre.
        *app.world_mut().resource_mut::<Transition>() = Transition::default();
        app.world_mut().resource_mut::<Inside>().0 = Some(Presence {
            kind: Kind::Shop,
            return_pos: door + Vec2::Y * OUT_OF_DOOR,
            return_dir: Vec2::Y,
            label: VENUES[venue].name,
            stock: Some(Stock::Paint),
            back: None,
        });
        let counter = world_of(COUNTER).with_y(0.9);
        let mut e = app.world_mut().entity_mut(player);
        e.get_mut::<Transform>().expect("tf").translation = counter;
        let car = |x: f32| {
            (
                crate::core::Vehicle {
                    kind: crate::core::VehicleKind::City,
                    value: 100,
                },
                crate::core::Model { spec: 1, paint: 0 },
                crate::core::VehicleHealth::default(),
                LinearVelocity::ZERO,
                Transform::from_xyz(x, 0.5, -16.0),
            )
        };
        app.world_mut().spawn((car(41.0), crate::core::Parked));
        press(&mut app, Action::Interact);
        assert!(prompt(&app).is_some_and(|p| p.starts_with("Gare une voiture")));
        assert!(!open(&app));

        // La voiture qu'il a laissée un peu plus loin : le menu s'ouvre, et la peinture est commandée.
        let mine = app.world_mut().spawn(car(52.0)).id();
        app.update();
        assert_eq!(prompt(&app).as_deref(), Some("E : repeindre la voiture"));
        press(&mut app, Action::Interact);
        assert!(open(&app));
        press(&mut app, Action::MoveDown);
        assert!(open(&app), "le menu reste ouvert au comptoir");
        press(&mut app, Action::Confirm);
        let order = app.world().resource::<ShopMenu>().pending_paint;
        assert_eq!(order, Some((1, shop::REPAINT_PRICE)));

        // E referme ; une épave ou une voiture trop loin ne se repeint pas.
        press(&mut app, Action::Interact);
        assert!(!open(&app));
        for (x, hp) in [(52.0, 0.0), (90.0, 50.0)] {
            let mut e = app.world_mut().entity_mut(mine);
            e.get_mut::<Transform>().expect("tf").translation.x = x;
            e.get_mut::<crate::core::VehicleHealth>().expect("santé").hp = hp;
            press(&mut app, Action::Interact);
            assert!(!open(&app), "x = {x}, hp = {hp}");
        }
    }
}
