//! Minimap, carte plein écran et GPS (P33). La ville est dessinée une fois sur CPU
//! (`raster::build`) ; chaque image de la minimap est rendue sur CPU depuis cette grille dans une
//! `Image` affichée par un `ImageNode` (pas de seconde caméra). Touche M : carte entière, clic
//! gauche pour poser une destination, clic droit pour l'effacer. L'itinéraire suit les rues (A*).
//! Avec la manette téléphone, le doigt sur la carte du téléphone promène une croix sur la carte
//! entière, et lever le doigt pose la destination (`Axes::point`, action `Pick`).

pub mod raster;
pub mod route;

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::RelativeCursorPosition;
use bevy::window::{CursorGrabMode, CursorOptions};

use crate::core::{
    AppState, DrivenBy, GameSet, MapData, Pause, Player, Police, Stolen, VehicleHealth, WantedLevel,
};
use crate::input::{Action, Axes};
use crate::interior::{Inside, Mark, PropertyMarks};
use crate::map::streets::Streets;
use crate::police::report::{Callers, HotZone};
use raster::{Canvas, Grid, Overlay, Rgba, View};
use route::Route;

/// Côté de la minimap (px) et mètres par pixel : rayon visible ≈ 115 m.
const MINI_WIDTH_PX: usize = 320;
const MINI_HEIGHT_PX: usize = 200;
const MINI_MPP: f32 = 1.1;
/// Carte entière : image (px, 16:9 comme la ville et son aéroport) et place dans la fenêtre : hauteur
/// (% de la hauteur), largeur au plus (% de la largeur).
const FULL_W: usize = 1360;
const FULL_H: usize = 765;
/// Largeur / hauteur de la carte entière : le téléphone dessine un cadre de mêmes proportions.
pub(crate) const MAP_ASPECT: f32 = FULL_W as f32 / FULL_H as f32;
/// Croix du téléphone sur la carte entière : taille et épaisseur (% de la hauteur de la fenêtre).
const CURSOR_VH: f32 = 3.2;
const CURSOR_LINE_VH: f32 = 0.35;
/// Intervalle (s) entre deux redessins de la carte entière.
const FULL_MAP_PERIOD: f32 = 0.1;
const FULL_VH: f32 = 86.0;
const FULL_MAX_VW: f32 = 96.0;
const MARGIN_VH: f32 = 1.8;
/// Gyrophares : alternance rouge / bleu (Hz).
const BLINK_HZ: f32 = 3.0;
/// Le GPS recalcule l'itinéraire chaque fois que le joueur a avancé de cette distance (m).
const REROUTE_DIST: f32 = 6.0;
/// À cette distance (m) de la destination posée, on y est : elle s'efface.
const ARRIVED_DIST: f32 = 12.0;
const WAYPOINT_COLOR: Rgba = [255, 205, 0, 255];
const GARAGE_COLOR: Rgba = raster::GARAGE;
const HOME_OWNED: Rgba = [70, 220, 120, 255];
const HOME_FOR_SALE: Rgba = [255, 200, 40, 255];
const VENUE_COLOR: Rgba = [90, 200, 255, 255];

/// La ville dessinée, une fois pour toutes.
#[derive(Resource)]
struct CityGrid(Grid);

/// Positions des donneurs de mission à afficher sur la minimap et la carte (P47).
#[derive(Resource, Default)]
pub struct MissionMarks(pub Vec<[f32; 2]>);

/// Scènes de rue en cours (voleur à rattraper, sac à rendre), montrées comme les missions.
#[derive(Resource, Default)]
pub struct StreetMarks(pub Vec<[f32; 2]>);

/// Destination posée par le joueur sur la carte entière.
#[derive(Resource, Default)]
pub struct Waypoint(pub Option<[f32; 2]>);

/// La carte entière est ouverte.
#[derive(Resource, Default)]
pub(crate) struct MapOpen(pub(crate) bool);

/// Itinéraire courant, recalculé tous les `REROUTE_DIST` mètres ou quand la destination change.
#[derive(Resource, Default)]
struct Nav {
    start: Option<Vec2>,
    target: Option<[f32; 2]>,
    route: Option<Route>,
    color: Rgba,
}

#[derive(Resource)]
pub(super) struct MapImages {
    mini: Handle<Image>,
    full: Handle<Image>,
}

#[derive(Component)]
struct RouteText;

#[derive(Component)]
pub(super) struct FullMapRoot;

#[derive(Component)]
struct FullMapImage;

/// Croix qui suit le doigt sur la carte du téléphone.
#[derive(Component)]
struct PhoneCursor;

pub fn plugin(app: &mut App) {
    app.init_resource::<Waypoint>()
        .init_resource::<MissionMarks>()
        .init_resource::<StreetMarks>()
        .init_resource::<MapOpen>()
        .init_resource::<Nav>()
        .add_systems(Startup, setup_images)
        .add_systems(OnEnter(AppState::MainMenu), build_grid)
        .add_systems(OnEnter(AppState::Playing), spawn_minimap)
        .add_systems(
            Update,
            (
                toggle_map,
                navigate,
                click_map,
                phone_cursor,
                draw_minimap,
                draw_full_map,
            )
                .chain()
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

fn blank_image(width: usize, height: usize) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        // Données gardées côté CPU : l'image est réécrite à chaque image.
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    image
}

fn setup_images(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(MapImages {
        mini: images.add(blank_image(MINI_WIDTH_PX, MINI_HEIGHT_PX)),
        full: images.add(blank_image(FULL_W, FULL_H)),
    });
}

/// Dessine la ville dès que la map est chargée (au menu principal), pas pendant la partie.
fn build_grid(mut commands: Commands, map: Res<MapData>, grid: Option<Res<CityGrid>>) {
    if grid.is_some() {
        return;
    }
    let start = std::time::Instant::now();
    let grid = raster::build(&map.0, crate::airfield::profile());
    info!(
        "minimap : carte {}×{} dessinée en {} ms",
        grid.w,
        grid.h,
        start.elapsed().as_millis()
    );
    commands.insert_resource(CityGrid(grid));
}

fn spawn_minimap(
    mut commands: Commands,
    images: Res<MapImages>,
    mut waypoint: ResMut<Waypoint>,
    mut open: ResMut<MapOpen>,
    mut nav: ResMut<Nav>,
) {
    // Ni destination ni carte ouverte de la partie précédente.
    waypoint.0 = None;
    open.0 = false;
    *nav = Nav::default();
    commands.spawn((
        Name::new("Minimap"),
        super::HudRoot::Panel,
        DespawnOnExit(AppState::Playing),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Vh(MARGIN_VH),
            bottom: Val::Vh(5.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            row_gap: Val::Vh(0.35),
            ..default()
        },
        children![
            (
                ImageNode::new(images.mini.clone()),
                Node {
                    width: Val::Vh(27.0),
                    height: Val::Vh(17.0),
                    ..default()
                },
            ),
            (
                RouteText,
                Text::new("M : carte"),
                TextFont {
                    font_size: FontSize::Vh(1.4),
                    ..default()
                },
                TextColor(Color::WHITE),
            ),
        ],
    ));
}

// --- Logique pure ---------------------------------------------------------------------------

/// Destination à suivre : celle que le joueur a posée, sinon le garage quand il conduit une
/// voiture volée.
fn pick_target(
    waypoint: Option<[f32; 2]>,
    garage: [f32; 2],
    stolen_car: bool,
) -> Option<([f32; 2], Rgba)> {
    waypoint
        .map(|p| (p, WAYPOINT_COLOR))
        .or_else(|| stolen_car.then_some((garage, GARAGE_COLOR)))
}

fn arrived(me: [f32; 2], to: [f32; 2]) -> bool {
    Vec2::from(me).distance(Vec2::from(to)) < ARRIVED_DIST
}

/// Point du monde sous un clic sur la carte entière : `normalized` va de (-0.5, -0.5) en haut à
/// gauche à (0.5, 0.5) en bas à droite de l'image.
fn click_to_world(view: &View, normalized: Vec2) -> [f32; 2] {
    view.to_world((
        (normalized.x + 0.5) * view.width as f32,
        (normalized.y + 0.5) * view.height as f32,
    ))
}

fn full_view(grid: &Grid) -> View {
    let extent = grid.max();
    View {
        center: [
            (grid.min[0] + extent[0]) / 2.0,
            (grid.min[1] + extent[1]) / 2.0,
        ],
        up: [0.0, -1.0],
        mpp: ((extent[0] - grid.min[0]) / FULL_W as f32)
            .max((extent[1] - grid.min[1]) / FULL_H as f32),
        width: FULL_W,
        height: FULL_H,
    }
}

// --- Systèmes -------------------------------------------------------------------------------

/// Où est le joueur (sa voiture s'il conduit) et vers où il regarde (la caméra).
struct Me {
    pos: [f32; 2],
    forward: [f32; 2],
    stolen_car: bool,
}

type PlayerQuery<'w, 's> =
    Query<'w, 's, (Entity, &'static Transform), (With<Player>, Without<Camera3d>)>;

type DrivenQuery<'w, 's> =
    Query<'w, 's, (&'static DrivenBy, &'static Transform, Has<Stolen>), Without<Camera3d>>;

/// Tout ce qu'il faut pour situer le joueur sur la carte.
#[derive(bevy::ecs::system::SystemParam)]
struct Locator<'w, 's> {
    player: PlayerQuery<'w, 's>,
    cars: DrivenQuery<'w, 's>,
    cam: Query<'w, 's, &'static Transform, crate::core::MainCamera>,
    inside: Res<'w, Inside>,
}

impl Locator<'_, '_> {
    fn me(&self) -> Option<Me> {
        locate(&self.player, &self.cars, &self.cam, &self.inside)
    }
}

fn locate(
    player: &PlayerQuery,
    cars: &DrivenQuery,
    cam: &Query<&Transform, crate::core::MainCamera>,
    inside: &Inside,
) -> Option<Me> {
    let (me, on_foot) = player.single().ok()?;
    let car = cars.iter().find(|(d, _, _)| d.0 == me);
    let tf = car.map_or(on_foot, |(_, t, _)| t);
    // Les pièces sont bâties hors de la carte : on montre la porte par où il est entré.
    let at = inside.0.map_or(tf.translation.xz(), |p| p.return_pos);
    let f = cam.single().map_or(Vec3::NEG_Z, |c| *c.forward());
    let forward = Vec2::new(f.x, f.z).normalize_or(Vec2::NEG_Y);
    Some(Me {
        pos: at.to_array(),
        forward: [forward.x, forward.y],
        stolen_car: car.is_some_and(|(_, _, s)| s),
    })
}

/// Les poursuivants à montrer : ni les épaves, ni les voitures laissées là une fois la police semée.
#[derive(SystemParam)]
#[allow(clippy::type_complexity)] // requête filtrée de Bevy
struct Patrols<'w, 's> {
    wanted: Res<'w, WantedLevel>,
    zone: Res<'w, crate::police::SearchZone>,
    hot: Res<'w, HotZone>,
    callers: Res<'w, Callers>,
    police: Query<
        'w,
        's,
        (&'static Transform, Option<&'static VehicleHealth>),
        (With<Police>, Without<Camera3d>),
    >,
}

impl Patrols<'_, '_> {
    fn chasing(&self) -> Vec<[f32; 2]> {
        if self.wanted.stars == 0 && !self.hot.active() {
            return Vec::new();
        }
        self.police
            .iter()
            .filter(|(_, hp)| hp.is_none_or(|h| h.hp > 0.0))
            .map(|(t, _)| [t.translation.x, t.translation.z])
            .collect()
    }

    /// Le quartier encore surveillé, une fois la police semée.
    fn watched(&self) -> Option<([f32; 2], f32)> {
        self.hot
            .active()
            .then(|| (self.hot.center.into(), self.hot.radius))
    }

    /// Les témoins au téléphone.
    fn callers(&self) -> Vec<[f32; 2]> {
        self.callers.0.iter().map(|c| c.pos.xz().into()).collect()
    }
}

/// M ouvre et ferme la carte entière (Échap la ferme). Ouverte, le curseur reste libre.
pub(super) fn toggle_map(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<Action>>,
    mut open: ResMut<MapOpen>,
    images: Res<MapImages>,
    root: Query<Entity, With<FullMapRoot>>,
    mut cursor: Single<&mut CursorOptions>,
    pause: Res<State<Pause>>,
) {
    // En pause, c'est le menu qui ouvre et ferme la carte.
    let running = *pause.get() == Pause::Running;
    let want = if running && keys.just_pressed(Action::Map) {
        !open.0
    } else if open.0 && running && keys.just_pressed(Action::Pause) {
        // Échap ferme la carte, et seulement la carte : pas de menu pause en plus.
        keys.clear_just_pressed(Action::Pause);
        false
    } else {
        open.0
    };
    // On regarde ce qui est affiché, pas `open` : le menu pause l'écrit aussi (« Carte »).
    if want && root.is_empty() {
        commands
            .spawn((
                Name::new("Full map"),
                FullMapRoot,
                DespawnOnExit(AppState::Playing),
                GlobalZIndex(1),
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    row_gap: Val::Vh(0.5),
                    ..default()
                },
                BackgroundColor(Color::BLACK.with_alpha(0.7)),
            ))
            .with_children(|p| {
                p.spawn((
                    FullMapImage,
                    RelativeCursorPosition::default(),
                    ImageNode::new(images.full.clone()),
                    Node {
                        width: Val::Vh(FULL_VH * FULL_W as f32 / FULL_H as f32),
                        max_width: Val::Vw(FULL_MAX_VW),
                        aspect_ratio: Some(FULL_W as f32 / FULL_H as f32),
                        ..default()
                    },
                ))
                .with_children(|image| {
                    // Un point sans taille placé au doigt, et deux traits centrés dessus.
                    let line = |w: f32, h: f32| {
                        (
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Vh(-w / 2.0),
                                top: Val::Vh(-h / 2.0),
                                width: Val::Vh(w),
                                height: Val::Vh(h),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(1.0, 0.85, 0.1)),
                        )
                    };
                    image.spawn((
                        PhoneCursor,
                        Visibility::Hidden,
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        children![
                            line(CURSOR_VH, CURSOR_LINE_VH),
                            line(CURSOR_LINE_VH, CURSOR_VH)
                        ],
                    ));
                });
                p.spawn((
                    Text::new("Clic gauche : destination · Clic droit : l'effacer · M : fermer"),
                    TextFont {
                        font_size: FontSize::Vh(1.7),
                        ..default()
                    },
                    TextColor(Color::WHITE),
                ));
            });
    } else if !want && !root.is_empty() {
        for e in &root {
            commands.entity(e).despawn();
        }
        if *pause.get() == Pause::Running {
            cursor.visible = false;
            cursor.grab_mode = CursorGrabMode::Locked;
        }
    }
    open.0 = want;
    if want {
        // Le clic gauche du joueur recapture le curseur : ici il sert à poser la destination.
        cursor.visible = true;
        cursor.grab_mode = CursorGrabMode::None;
    }
}

/// Recalcule l'itinéraire quand le joueur avance ou change de destination : le tracé s'efface
/// derrière lui.
fn navigate(
    map: Res<MapData>,
    streets: Res<Streets>,
    mut waypoint: ResMut<Waypoint>,
    job: Option<Res<crate::mission::PhoneInfo>>,
    mut nav: ResMut<Nav>,
    locator: Locator,
) {
    let Some(me) = locator.me() else {
        return;
    };
    // Arrivé : le repère s'efface. Celui d'une mission ou d'une activité est à elle.
    let busy = job.is_some_and(|j| j.mission_busy || j.job_running);
    if !busy && waypoint.0.is_some_and(|to| arrived(me.pos, to)) {
        waypoint.0 = None;
    }
    let target = pick_target(waypoint.0, map.garage, me.stolen_car);
    let at = Vec2::from(me.pos);
    let target_pos = target.map(|(p, _)| p);
    let still = nav.start.is_some_and(|p| p.distance(at) < REROUTE_DIST);
    if target_pos == nav.target && (still || target_pos.is_none()) {
        return;
    }
    nav.start = Some(at);
    nav.target = target_pos;
    nav.color = target.map_or(WAYPOINT_COLOR, |(_, c)| c);
    nav.route = target_pos.and_then(|to| route::plan(&streets, me.pos, to));
}

/// Clic gauche sur la carte entière : destination ; clic droit : effacer. Le doigt levé sur la carte
/// du téléphone pose la destination au point touché.
fn click_map(
    mouse: Res<ButtonInput<Action>>,
    axes: Res<Axes>,
    grid: Option<Res<CityGrid>>,
    open: Res<MapOpen>,
    image: Query<&RelativeCursorPosition, With<FullMapImage>>,
    buttons: Query<&RelativeCursorPosition, With<super::menu::MenuItem>>,
    mut waypoint: ResMut<Waypoint>,
) {
    if !open.0 {
        return;
    }
    if mouse.just_pressed(Action::Clear) {
        waypoint.0 = None;
    }
    let (Some(grid), Ok(rel)) = (grid, image.single()) else {
        return;
    };
    if !mouse.just_pressed(Action::Pick) {
        return;
    }
    if let Some(p) = axes.point {
        waypoint.0 = Some(click_to_world(&full_view(&grid.0), p - Vec2::splat(0.5)));
    } else if rel.cursor_over
        && !buttons.iter().any(|b| b.cursor_over) // « Retour » est posé sur la carte
        && let Some(n) = rel.normalized
    {
        waypoint.0 = Some(click_to_world(&full_view(&grid.0), n));
    }
}

/// La croix suit le doigt posé sur la carte du téléphone ; cachée sans doigt.
fn phone_cursor(
    axes: Res<Axes>,
    mut cursor: Query<(&mut Node, &mut Visibility), With<PhoneCursor>>,
) {
    for (mut node, mut shown) in &mut cursor {
        let Some(p) = axes.point else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        shown.set_if_neq(Visibility::Inherited);
        let (left, top) = (Val::Percent(p.x * 100.0), Val::Percent(p.y * 100.0));
        if node.left != left || node.top != top {
            node.left = left;
            node.top = top;
        }
    }
}

#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn draw_minimap(
    time: Res<Time>,
    map: Res<MapData>,
    grid: Option<Res<CityGrid>>,
    nav: Res<Nav>,
    images: Res<MapImages>,
    mut assets: ResMut<Assets<Image>>,
    locator: Locator,
    police: Patrols,
    marks: Res<PropertyMarks>,
    (givers, scenes): (Res<MissionMarks>, Res<StreetMarks>),
    mut text: Single<&mut Text, With<RouteText>>,
) {
    let (Some(grid), Some(me)) = (grid, locator.me()) else {
        return;
    };
    text.0 = match (&nav.route, nav.target) {
        (Some(r), _) => format!("Itinéraire : {:.0} m", r.length),
        (None, Some(_)) => "Aucun itinéraire".to_string(),
        (None, None) => "M : carte".to_string(),
    };
    let view = View {
        center: me.pos,
        up: me.forward,
        mpp: MINI_MPP,
        width: MINI_WIDTH_PX,
        height: MINI_HEIGHT_PX,
    };
    let (cops, callers) = (police.chasing(), police.callers());
    let givers = [&givers.0[..], &scenes.0[..]].concat();
    let homes = home_icons(&marks);
    let overlay = overlay_for(
        map.garage,
        &nav,
        &cops,
        &homes,
        &me,
        3.0,
        time.elapsed_secs(),
        true,
    );
    let overlay = Overlay {
        search: police.zone.zone,
        watched: police.watched(),
        callers: &callers,
        givers: &givers,
        ..overlay
    };
    if let Some(mut image) = assets.get_mut(&images.mini) {
        draw(&grid.0, &mut image, &view, false, &overlay);
    }
}

/// Carte entière (si ouverte) : redessinée 10 fois par seconde (P50 : à chaque image, elle coûtait
/// jusqu'à 30 fps sur l'Iris Xe), puisque le joueur et la police bougent.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn draw_full_map(
    time: Res<Time<Real>>, // la carte s'ouvre aussi depuis la pause, où le temps du jeu est figé
    map: Res<MapData>,
    open: Res<MapOpen>,
    grid: Option<Res<CityGrid>>,
    nav: Res<Nav>,
    images: Res<MapImages>,
    mut assets: ResMut<Assets<Image>>,
    locator: Locator,
    police: Patrols,
    marks: Res<PropertyMarks>,
    (givers, scenes): (Res<MissionMarks>, Res<StreetMarks>),
    mut base: Local<Option<Vec<u8>>>,
    mut last_draw: Local<f32>,
) {
    if !open.0 {
        *base = None;
        return;
    }
    if time.elapsed_secs() - *last_draw < FULL_MAP_PERIOD {
        return;
    }
    *last_draw = time.elapsed_secs();
    let (Some(grid), Some(me)) = (grid, locator.me()) else {
        return;
    };
    let (cops, callers) = (police.chasing(), police.callers());
    let givers = [&givers.0[..], &scenes.0[..]].concat();
    let homes = home_icons(&marks);
    let overlay = overlay_for(
        map.garage,
        &nav,
        &cops,
        &homes,
        &me,
        4.0,
        time.elapsed_secs(),
        false,
    );
    let overlay = Overlay {
        search: police.zone.zone,
        watched: police.watched(),
        callers: &callers,
        givers: &givers,
        ..overlay
    };
    if let Some(mut image) = assets.get_mut(&images.full)
        && let Some(data) = image.data.as_mut()
    {
        // La carte seule est rendue une fois par ouverture ; chaque image n'ajoute que les surcouches.
        let view = full_view(&grid.0);
        let base = base.get_or_insert_with(|| {
            let mut px = vec![0u8; FULL_W * FULL_H * 4];
            raster::render_view(&grid.0, &view, false, &mut px);
            px
        });
        data.copy_from_slice(base);
        let mut canvas = Canvas {
            w: FULL_W,
            px: data,
        };
        raster::draw_overlay(&mut canvas, &view, false, &overlay);
    }
}

/// Une icône par planque : or si elle est à vendre, vert si elle est au joueur.
fn home_icons(marks: &PropertyMarks) -> Vec<([f32; 2], Rgba)> {
    marks
        .0
        .iter()
        .map(|&(p, mark)| {
            let color = match mark {
                Mark::Owned => HOME_OWNED,
                Mark::ForSale => HOME_FOR_SALE,
                Mark::Venue => VENUE_COLOR,
            };
            (p, color)
        })
        .collect()
}

fn overlay_for<'a>(
    garage: [f32; 2],
    nav: &'a Nav,
    cops: &'a [[f32; 2]],
    homes: &'a [([f32; 2], Rgba)],
    me: &Me,
    line_px: f32,
    t: f32,
    clamp_markers: bool,
) -> Overlay<'a> {
    Overlay {
        route: nav.route.as_ref().map_or(&[], |r| r.points.as_slice()),
        route_color: nav.color,
        marker: nav.target.map(|p| (p, nav.color)),
        beacon: Some((garage, GARAGE_COLOR)),
        cops,
        search: None,
        watched: None,
        callers: &[],
        homes,
        givers: &[],
        me: me.pos,
        forward: me.forward,
        line_px,
        blink: ((t * BLINK_HZ * 2.0) as u32).is_multiple_of(2),
        clamp_markers,
    }
}

fn draw(grid: &Grid, image: &mut Image, view: &View, round: bool, overlay: &Overlay) {
    let Some(data) = image.data.as_mut() else {
        return;
    };
    raster::render_view(grid, view, round, data);
    let mut canvas = Canvas {
        w: view.width,
        px: data,
    };
    raster::draw_overlay(&mut canvas, view, round, overlay);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waypoint_wins_over_garage_and_garage_needs_a_stolen_car() {
        let garage = [10.0, 20.0];
        let wp = Some([1.0, 2.0]);
        assert_eq!(pick_target(wp, garage, true).map(|t| t.0), wp);
        assert_eq!(pick_target(wp, garage, false).map(|t| t.0), wp);
        assert_eq!(pick_target(None, garage, true).map(|t| t.0), Some(garage));
        assert_eq!(pick_target(None, garage, false), None);
    }

    #[test]
    fn clicking_the_image_center_gives_the_view_center_and_corners_the_corners() {
        let g = Grid::new([-100.0, -200.0], [300.0, 200.0], 1.0, [0, 0, 0, 255]);
        let v = full_view(&g);
        let c = click_to_world(&v, Vec2::ZERO);
        assert!((c[0] - 100.0).abs() < 0.5 && c[1].abs() < 0.5, "{c:?}");
        // Grille carrée dans une image 16:9 : elle touche le haut et le bas, centrée en largeur.
        let half = 200.0 * FULL_W as f32 / FULL_H as f32;
        let tl = click_to_world(&v, Vec2::splat(-0.5));
        assert!(
            (tl[0] - 100.0 + half).abs() < 0.5 && (tl[1] + 200.0).abs() < 0.5,
            "{tl:?}"
        );
        let br = click_to_world(&v, Vec2::splat(0.5));
        assert!(
            (br[0] - 100.0 - half).abs() < 0.5 && (br[1] - 200.0).abs() < 0.5,
            "{br:?}"
        );
    }
}
