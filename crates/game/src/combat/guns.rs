//! Armes à feu (P42). 1, 2, 3 : pistolet, pistolet-mitrailleur, fusil à pompe (si achetés à
//! l'armurerie) ; 0 : ranger l'arme ; molette : arme suivante.
//!
//! À pied, viser passe en vue dans le viseur (première personne, zoom) et verrouille la personne
//! la plus proche du centre de l'écran, façon GTA ; un petit coup de souris affine (la tête),
//! un grand le lâche. Clic droit : viser seulement. Clic gauche : avec une arme à coup par coup
//! (pistolet, pompe, précision, roquette, grenade), maintenir vise et relâcher tire ; avec une
//! automatique (pistolet-mitrailleur, fusil d'assaut), tir continu tant qu'on tient, en visée.
//! Au volant, le clic gauche tire tout de suite, comme avant.
//!
//! Le tir est instantané. Un premier rayon part de la caméra pour trouver le point visé, puis
//! chaque plomb part de la poitrine du joueur (ou du toit de sa voiture) vers ce point, dévié
//! de la dispersion de l'arme. Les murs et les voitures arrêtent le rayon (avian `SpatialQuery`) ;
//! les piétons n'ont pas de collider : on teste le rayon contre un cylindre autour d'eux.

use avian3d::prelude::*;
use bevy::audio::Volume;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::time::Virtual;
use bevy::window::{CursorGrabMode, CursorOptions};

use super::GunShot;
use super::model::{
    PartNode, WeaponKind,
    render::{WeaponAnchors, WeaponPartNode, spawn_weapon_model},
};
use super::particles::{self, ParticleEmitter, ParticleKind, ParticleSlot};
use super::rules::{self, TriggerStyle, WEAPONS, Weapon, WeaponMode};
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, DrivenBy, GameLayer, GameRng, GameSet, Health,
    Player, PlayerAction, PlayerMode, Police, Pose, Vehicle, VehicleHealth,
};
use crate::input::{Action, Axes};
use crate::interior::Inside;
use crate::map::Boundary;
use crate::player::{EYE_UP, OrbitCamera};
use crate::session::estate::Gear;

/// Rayon (m) et hauteur (m) du cylindre qui représente un piéton pour les balles.
const BODY_RADIUS: f32 = 0.4;
/// Point visé au plus près (m) : contre un mur, le tir part quand même vers l'avant.
const AIM_MIN: f32 = 1.2;
/// Ce qui arrête un tir : murs, voitures, voitures de police.
const SOLID: [GameLayer; 3] = [GameLayer::Building, GameLayer::Vehicle, GameLayer::Police];
const BODY_HEIGHT: f32 = 1.8;
/// Le rayon de visée part de la caméra et porte jusqu'à cette distance (m).
const AIM_RANGE: f32 = 150.0;
/// Hauteur de la poitrine du joueur au-dessus de son centre, du toit d'une voiture au-dessus
/// de son centre (m).
const CHEST_UP: f32 = 0.4;
const ROOF_UP: f32 = 1.2;
/// Durée de la pose de tir (s).
const SHOOT_POSE: f32 = 0.18;
const SHOT_VOLUME: f32 = 0.7;
/// On ne dessine que les trois premières traces d'une salve (le fusil tire six plombs).
const MAX_TRACERS: usize = 3;
const WHEEL_SLOT_COUNT: usize = WEAPONS.len() + 1;
/// Indice du fusil de précision dans `WEAPONS` : sa visée passe par la lunette.
pub(crate) const SNIPER: usize = 5;
/// Durée (s) de la montée de l'arme à l'œil, et de sa descente.
const ADS_SECS: f32 = 0.15;
/// Après un tir au relâché, la vue reste dans le viseur ce temps (s) : tirer plusieurs fois de
/// suite ne fait pas sortir et rentrer la caméra à chaque coup.
const AIM_LINGER: f32 = 0.35;
/// Un relâché arrivé pendant la cadence de l'arme attend ce temps au plus (s) avant d'être perdu.
const SHOT_QUEUE_SECS: f32 = 0.35;
/// En visée complète, la dispersion des balles est multipliée par ce facteur.
const ADS_SPREAD: f32 = 0.6;
/// Une cible cachée plus longtemps que ça (s) n'est plus verrouillée.
const LOCK_LOST_SECS: f32 = 0.5;
/// On teste la ligne de vue des quelques meilleures cibles seulement.
const LOCK_CANDIDATES: usize = 6;
/// Distance (m) entre l'œil et le point de visée arrière de chaque arme, dans l'ordre de
/// `WEAPONS` : le pistolet se tient bras tendu, les fusils s'épaulent. Sans elle, l'arrière de
/// l'arme touche la caméra et bouche l'écran.
const ADS_EYE_RELIEF: [f32; 8] = [0.32, 0.18, 0.12, 0.0, 0.1, 0.06, 0.08, 0.0];
/// À l'œil, l'arme descend de cet angle (rad, ≈ 2°) sous la ligne de visée : la cible reste
/// visible au-dessus du guidon, et le point de visée montre où part la balle.
const ADS_DROP: f32 = 0.04;
/// Lunette : diamètre du cercle (part de la hauteur de l'écran) et visée où elle s'affiche.
const SCOPE_SIZE: f32 = 84.0;
const SCOPE_FROM_ADS: f32 = 0.9;

/// L'arme en main (indice dans `WEAPONS`), `None` : à mains nues.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct Equipped(pub Option<usize>);

#[derive(Resource, Default)]
pub(crate) struct Fire {
    cooldown: f32,
    shoot_t: f32,
    reload_t: f32,
    reload_weapon: Option<usize>,
    pub(crate) kick: f32,
    hit_marker_t: f32,
    /// Arme dont la détente est tenue (tir au relâché) : la visée dure tant qu'on tient.
    armed: Option<usize>,
    /// Temps restant (s) d'un tir au relâché qui attend la fin de la cadence ; 0 : aucun.
    queued: f32,
    /// Temps restant (s) dans le viseur après un tir.
    linger: f32,
    /// Arme montée à l'œil : 0 à la hanche, 1 dans le viseur.
    pub(crate) ads: f32,
}

/// Verrouillage de la visée sur une personne (façon GTA). `update_aim` choisit la cible et suit
/// sa poitrine ; la caméra (`player`) s'y cale et y ajoute le coup de souris du joueur.
#[derive(Resource, Default, Debug)]
pub(crate) struct AimLock {
    pub(crate) target: Option<Entity>,
    /// Poitrine de la cible, mise à jour à chaque image.
    pub(crate) point: Vec3,
    /// Nouvelle cible : la caméra n'a pas encore noté d'où elle part.
    pub(crate) fresh: bool,
    /// Écart d'arrivée de la caméra sur la cible (lacet, tangage), qui fond en ~0,15 s.
    pub(crate) snap: Vec2,
    /// Décalage choisi à la souris depuis le verrouillage (lacet, tangage).
    pub(crate) nudge: Vec2,
    /// Temps passé sans ligne de vue sur la cible (s).
    hidden_t: f32,
}

/// Visée puis tir du joueur : la caméra passe après (elle suit la cible verrouillée).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct AimSet;

#[derive(Resource, Default)]
pub(super) struct WeaponWheel {
    pub(super) open: bool,
    selection: usize,
}

#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct ExplosionShake {
    pub(crate) pos: Vec3,
}

#[derive(Component)]
struct Projectile {
    mode: WeaponMode,
    owner: Entity,
    /// La voiture d'où elle est partie : elle n'explose pas dessus.
    car: Option<Entity>,
    velocity: Vec3,
    left: f32,
    trail_t: f32,
    bounces: u8,
}

#[derive(Resource)]
pub(crate) struct FxAssets {
    cube: Handle<Mesh>,
    tracer: Handle<StandardMaterial>,
    flash: Handle<StandardMaterial>,
    blood: Handle<StandardMaterial>,
}

/// Effet très court (trace, éclair, impact) : rétrécit puis disparaît.
#[derive(Component)]
struct Fx {
    left: f32,
    total: f32,
    scale: Vec3,
}

#[derive(Component)]
pub(crate) struct GunModel {
    pub(crate) index: usize,
    pub(crate) first_person: bool,
}
#[derive(Component)]
struct Crosshair;
#[derive(Component)]
struct ScopeOverlay;
#[derive(Component)]
struct WeaponText;
#[derive(Component)]
struct HitMarker;
#[derive(Component)]
struct WheelRoot;
#[derive(Component)]
struct WheelText;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Equipped>()
        .init_resource::<Fire>()
        .init_resource::<AimLock>()
        .init_resource::<WeaponWheel>()
        .add_message::<ExplosionShake>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(OnExit(AppState::Playing), leave_playing)
        .add_systems(
            Update,
            (select_weapon, start_reload)
                .chain()
                // le téléphone ouvert garde les chiffres pour lui (il se referme après)
                .before(crate::hud::phone::use_phone)
                .in_set(GameSet::Input)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (
                (update_aim, fire_weapon).chain().in_set(AimSet),
                tick_projectiles,
                tick_fx,
            )
                .chain()
                .after(super::run_swing)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (
                attach_guns,
                show_guns,
                position_first_person_weapons,
                animate_weapon_parts,
                update_hud,
            )
                .chain()
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut equipped: ResMut<Equipped>,
    mut fire: ResMut<Fire>,
    mut lock: ResMut<AimLock>,
    mut wheel: ResMut<WeaponWheel>,
) {
    *equipped = Equipped::default();
    *fire = Fire::default();
    *lock = AimLock::default();
    *wheel = WeaponWheel::default();
    let mut unlit = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            unlit: true,
            ..default()
        })
    };
    commands.insert_resource(FxAssets {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        tracer: unlit(Color::srgb(1.0, 0.9, 0.5)),
        flash: unlit(Color::srgb(1.0, 0.75, 0.25)),
        blood: unlit(Color::srgb(0.75, 0.1, 0.1)),
    });
    commands.spawn((
        Name::new("Viseur"),
        Crosshair,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(20),
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            width: px(6),
            height: px(6),
            margin: UiRect::new(px(-3), px(0), px(-3), px(0)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.85)),
        Outline::new(px(1), px(0), Color::srgba(0.0, 0.0, 0.0, 0.6)),
        Visibility::Hidden,
    ));
    // Lunette du fusil de précision : un rond clair au milieu d'un écran noir (le contour très
    // épais du rond fait le noir), traversé d'une croix fine.
    let line = |horizontal: bool| {
        (
            Node {
                position_type: PositionType::Absolute,
                left: if horizontal { px(0) } else { percent(50) },
                top: if horizontal { percent(50) } else { px(0) },
                width: if horizontal { percent(100) } else { px(2) },
                height: if horizontal { px(2) } else { percent(100) },
                margin: if horizontal {
                    UiRect::top(px(-1))
                } else {
                    UiRect::left(px(-1))
                },
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.85)),
        )
    };
    commands
        .spawn((
            Name::new("Lunette"),
            ScopeOverlay,
            DespawnOnExit(AppState::Playing),
            GlobalZIndex(19),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    Node {
                        width: vh(SCOPE_SIZE),
                        height: vh(SCOPE_SIZE),
                        flex_shrink: 0.0,
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    Outline::new(px(4000), px(0), Color::BLACK),
                ))
                .with_children(|lens| {
                    lens.spawn(line(true));
                    lens.spawn(line(false));
                });
        });
    commands.spawn((
        Name::new("Marqueur de touche"),
        HitMarker,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(21),
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            width: px(24),
            height: px(24),
            margin: UiRect::new(px(-12), px(0), px(-12), px(0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        Text::new("×"),
        TextFont {
            font_size: FontSize::Px(24.0),
            ..default()
        },
        TextColor(Color::WHITE),
        Visibility::Hidden,
    ));
    commands.spawn((
        Name::new("Arme et munitions"),
        WeaponText,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(20),
        Node {
            position_type: PositionType::Absolute,
            left: px(10),
            bottom: px(70),
            ..default()
        },
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(20.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.9, 0.5)),
    ));
    commands
        .spawn((
            Name::new("Roue des armes"),
            WheelRoot,
            DespawnOnExit(AppState::Playing),
            GlobalZIndex(22),
            Node {
                position_type: PositionType::Absolute,
                left: percent(34),
                top: percent(34),
                width: px(420),
                padding: UiRect::all(px(14)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.04, 0.035, 0.03, 0.92)),
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent.spawn((
                WheelText,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(20.0),
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
        });
}

fn leave_playing(mut virtual_time: ResMut<Time<Virtual>>, mut wheel: ResMut<WeaponWheel>) {
    virtual_time.set_relative_speed(1.0);
    *wheel = WeaponWheel::default();
}

/// Choix direct ou roue tenue : la molette fait défiler les armes possédées.
fn select_weapon(
    keys: Res<ButtonInput<Action>>,
    axes: Res<Axes>,
    gear: Res<Gear>,
    mode: Res<State<PlayerMode>>,
    inside: Res<Inside>,
    mut equipped: ResMut<Equipped>,
    mut wheel: ResMut<WeaponWheel>,
    mut notices: MessageWriter<crate::input::feedback::Notice>,
    phone: Option<Res<crate::hud::phone::Phone>>,
) {
    let can_open = *mode.get() == PlayerMode::OnFoot && inside.0.is_none();
    if !can_open {
        wheel.open = false;
        return;
    }

    if keys.just_pressed(Action::WeaponWheel) {
        wheel.open = true;
        let current = equipped.0.map_or(0, |i| i + 1);
        wheel.selection = if slot_is_owned(current, &gear) {
            current
        } else {
            0
        };
    }
    if wheel.open {
        if axes.scroll != 0.0 {
            wheel.selection = cycle_slot(
                &gear,
                wheel.selection,
                if axes.scroll > 0.0 { 1 } else { -1 },
            );
        }
        for (slot, action) in slot_actions().into_iter().enumerate() {
            if keys.just_pressed(action) && slot_is_owned(slot, &gear) {
                wheel.selection = slot;
            }
        }
        if keys.just_released(Action::WeaponWheel) || !keys.pressed(Action::WeaponWheel) {
            if slot_is_owned(wheel.selection, &gear) {
                equipped.0 = weapon_for_slot(wheel.selection);
            }
            wheel.open = false;
        }
        return;
    }

    let phone_open = phone.is_some_and(|p| p.open);
    for (slot, action) in slot_actions()
        .into_iter()
        .enumerate()
        .filter(|_| !phone_open)
    {
        if keys.just_pressed(action)
            && let Some(i) = weapon_for_slot(slot)
            && !gear.owns_weapon(i)
        {
            notices.write(crate::input::feedback::Notice(format!(
                "{} : à acheter à l'armurerie",
                WEAPONS[i].name
            )));
        }
        if keys.just_pressed(action) && slot_is_owned(slot, &gear) {
            let selected = weapon_for_slot(slot);
            equipped.0 = if equipped.0 == selected {
                None
            } else {
                selected
            };
        }
    }
    if axes.scroll != 0.0 {
        let current = equipped.0.map_or(0, |i| i + 1);
        equipped.0 = weapon_for_slot(cycle_slot(
            &gear,
            current,
            if axes.scroll > 0.0 { 1 } else { -1 },
        ));
    }
}

fn slot_actions() -> [Action; WHEEL_SLOT_COUNT] {
    [
        Action::Slot0,
        Action::Slot1,
        Action::Slot2,
        Action::Slot3,
        Action::Slot4,
        Action::Slot5,
        Action::Slot6,
        Action::Slot7,
        Action::Slot8,
    ]
}

fn weapon_for_slot(slot: usize) -> Option<usize> {
    if slot > 0 && slot <= WEAPONS.len() {
        Some(slot - 1)
    } else {
        None
    }
}

fn slot_is_owned(slot: usize, gear: &Gear) -> bool {
    weapon_for_slot(slot).is_none_or(|i| gear.owns_weapon(i))
}

fn cycle_slot(gear: &Gear, current: usize, direction: i32) -> usize {
    let owned: Vec<usize> = (0..WHEEL_SLOT_COUNT)
        .filter(|&slot| slot_is_owned(slot, gear))
        .collect();
    let index = owned.iter().position(|&slot| slot == current).unwrap_or(0);
    let next = (index as i32 + direction).rem_euclid(owned.len() as i32) as usize;
    owned[next]
}

fn start_reload(
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    inside: Res<Inside>,
    equipped: Res<Equipped>,
    gear: Res<Gear>,
    mut fire: ResMut<Fire>,
) {
    if !keys.just_pressed(Action::Reload)
        || *mode.get() != PlayerMode::OnFoot
        || inside.0.is_some()
        || fire.reload_weapon.is_some()
    {
        return;
    }
    let Some(i) = equipped.0.filter(|&i| gear.owns_weapon(i)) else {
        return;
    };
    let weapon = WEAPONS[i];
    if weapon.uses_ammo && gear.loaded[i] < weapon.magazine_size && gear.ammo[i] > gear.loaded[i] {
        fire.reload_weapon = Some(i);
        fire.reload_t = weapon.reload_secs;
    }
}

/// Les armes se fixent à la main droite ; le modèle de première personne est enfant de la caméra.
fn attach_guns(
    mut commands: Commands,
    guns: Query<&GunModel>,
    arms: Query<(Entity, &Name)>,
    parents: Query<&ChildOf>,
    player: Query<Entity, With<Player>>,
    cameras: Query<Entity, With<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Une nouvelle partie recrée le joueur (et ses mains), pas la caméra.
    if guns.iter().any(|g| !g.first_person) {
        return;
    }
    let on_camera = guns.iter().any(|g| g.first_person);
    let Ok(me) = player.single() else { return };
    let Some(hand) = arms.iter().find_map(|(e, n)| {
        (n.as_str() == "hand_r" && parents.iter_ancestors(e).any(|a| a == me)).then_some(e)
    }) else {
        return;
    };
    let Ok(camera) = cameras.single() else {
        return;
    };
    let hand_rotation = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let mut hand_models = Vec::with_capacity(WeaponKind::PLAYER_WEAPONS.len());
    let mut first_person_models = Vec::with_capacity(WeaponKind::PLAYER_WEAPONS.len());
    for (index, kind) in WeaponKind::PLAYER_WEAPONS.into_iter().enumerate() {
        let entity = spawn_weapon_model(
            &mut commands,
            &mut meshes,
            &mut materials,
            kind,
            Transform::from_rotation(hand_rotation),
            Visibility::Hidden,
        );
        commands.entity(entity).insert(GunModel {
            index,
            first_person: false,
        });
        hand_models.push(entity);
        if on_camera {
            continue;
        }

        let entity = spawn_weapon_model(
            &mut commands,
            &mut meshes,
            &mut materials,
            kind,
            Transform {
                translation: Vec3::new(0.22, -0.17, -0.48),
                rotation: Quat::from_rotation_y(std::f32::consts::PI),
                ..default()
            },
            Visibility::Hidden,
        );
        commands.entity(entity).insert(GunModel {
            index,
            first_person: true,
        });
        first_person_models.push(entity);
    }
    commands.entity(hand).add_children(&hand_models);
    commands.entity(camera).add_children(&first_person_models);
}

/// Lunette affichée : fusil de précision monté à l'œil.
fn scoped(action: &PlayerAction, equipped: &Equipped, fire: &Fire) -> bool {
    action.aiming && equipped.0 == Some(SNIPER) && fire.ads >= SCOPE_FROM_ADS
}

fn show_guns(
    equipped: Res<Equipped>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    orbit: Res<OrbitCamera>,
    fire: Res<Fire>,
    mut guns: Query<(&GunModel, &mut Visibility)>,
) {
    let shown = (*mode.get() == PlayerMode::OnFoot && !action.pose.incapacitated())
        .then_some(equipped.0)
        .flatten();
    // Dans la lunette, le fusil lui-même boucherait la vue.
    let scope = scoped(&action, &equipped, &fire);
    for (gun, mut vis) in &mut guns {
        vis.set_if_neq(
            if shown == Some(gun.index)
                && gun.first_person == orbit.is_first_person()
                && !(scope && gun.first_person)
            {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        );
    }
}

fn update_hud(
    equipped: Res<Equipped>,
    gear: Res<Gear>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    wheel: Res<WeaponWheel>,
    time: Res<Time>,
    lock: Res<AimLock>,
    mut fire: ResMut<Fire>,
    mut cross: Single<(&mut Visibility, &mut BackgroundColor), With<Crosshair>>,
    mut scope: Single<
        &mut Visibility,
        (
            With<ScopeOverlay>,
            Without<Crosshair>,
            Without<HitMarker>,
            Without<WheelRoot>,
        ),
    >,
    mut text: Single<&mut Text, (With<WeaponText>, Without<WheelText>)>,
    mut marker: Single<
        &mut Visibility,
        (
            With<HitMarker>,
            Without<Crosshair>,
            Without<WheelRoot>,
            Without<ScopeOverlay>,
        ),
    >,
    mut wheel_root: Single<
        &mut Visibility,
        (
            With<WheelRoot>,
            Without<Crosshair>,
            Without<HitMarker>,
            Without<ScopeOverlay>,
        ),
    >,
    mut wheel_text: Single<&mut Text, (With<WheelText>, Without<WeaponText>)>,
) {
    let current = equipped.0.filter(|&i| gear.owns_weapon(i));
    let (cross_vis, cross_color) = &mut *cross;
    cross_vis.set_if_neq(
        if current.is_some() && (action.aiming || *mode.get() == PlayerMode::Driving) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        },
    );
    // Rouge : une personne est verrouillée.
    let color = if action.aiming && lock.target.is_some() {
        Color::srgba(1.0, 0.2, 0.15, 0.95)
    } else {
        Color::srgba(1.0, 1.0, 1.0, 0.85)
    };
    cross_color.set_if_neq(BackgroundColor(color));
    scope.set_if_neq(if scoped(&action, &equipped, &fire) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let s = current.map_or_else(String::new, |i| {
        let weapon = WEAPONS[i];
        if weapon.uses_ammo {
            format!(
                "{} · {}/{}",
                weapon.name.to_uppercase(),
                gear.loaded[i],
                gear.ammo[i].saturating_sub(gear.loaded[i])
            )
        } else {
            weapon.name.to_uppercase()
        }
    });
    if text.0 != s {
        text.0 = s;
    }
    fire.hit_marker_t = (fire.hit_marker_t - time.delta_secs()).max(0.0);
    marker.set_if_neq(if fire.hit_marker_t > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    wheel_root.set_if_neq(if wheel.open {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let mut list = String::from("ROUE DES ARMES\n");
    for slot in 0..WHEEL_SLOT_COUNT {
        let label = if slot == 0 {
            "Mains nues"
        } else {
            WEAPONS[slot - 1].name
        };
        let marker = if wheel.selection == slot { "> " } else { "  " };
        let locked = if slot_is_owned(slot, &gear) {
            ""
        } else {
            " (non possédée)"
        };
        list.push_str(&format!("{marker}{slot} · {label}{locked}\n"));
    }
    if wheel_text.0 != list {
        wheel_text.0 = list;
    }
}

/// Arme de première personne : à la hanche, ou montée à l'œil (organes de visée dans l'axe de
/// la caméra) ; `Fire::ads` glisse de l'une à l'autre.
fn position_first_person_weapons(
    fire: Res<Fire>,
    mut guns: Query<(&GunModel, &WeaponAnchors, &mut Transform)>,
) {
    let t = fire.ads * fire.ads * (3.0 - 2.0 * fire.ads);
    for (gun, anchors, mut transform) in &mut guns {
        if !gun.first_person {
            continue;
        }
        let grip = Vec3::from(anchors.0.right_grip);
        let hip_rotation = Quat::from_rotation_y(std::f32::consts::PI);
        let hip = Vec3::new(0.22, -0.17, -0.48) - hip_rotation * grip;
        let (rotation, translation) = match (anchors.0.eye, anchors.0.muzzle) {
            (Some(eye), Some(muzzle)) if t > 0.0 => {
                let eye = Vec3::from(eye);
                let direction = (Vec3::from(muzzle) - eye).normalize_or(-Vec3::Z);
                // Demi-tour autour de Y (comme à la hanche), puis le petit écart qui reste : un
                // seul arc de +Z vers -Z, presque opposés, tournerait autour de X et retournerait
                // l'arme tête en bas.
                let sight =
                    Quat::from_rotation_arc(hip_rotation * direction, Vec3::NEG_Z) * hip_rotation;
                let rotation = hip_rotation.slerp(sight, t);
                let relief = ADS_EYE_RELIEF.get(gun.index).copied().unwrap_or(0.1);
                let reach = relief + Vec3::from(muzzle).distance(eye);
                let at_eye = Vec3::new(0.0, -ADS_DROP * reach, -relief) - sight * eye;
                (rotation, hip.lerp(at_eye, t))
            }
            _ => (hip_rotation, hip),
        };
        transform.rotation = rotation;
        transform.translation = translation;
    }
}

fn animate_weapon_parts(
    fire: Res<Fire>,
    equipped: Res<Equipped>,
    guns: Query<&GunModel>,
    mut parts: Query<(&WeaponPartNode, &ChildOf, &mut Transform)>,
) {
    for (part, parent, mut transform) in &mut parts {
        let Ok(gun) = guns.get(parent.parent()) else {
            continue;
        };
        transform.translation = match part.0 {
            PartNode::Slide if equipped.0 == Some(gun.index) => {
                Vec3::new(0.0, 0.0, -fire.kick * 0.45)
            }
            PartNode::Magazine if fire.reload_weapon == Some(gun.index) => {
                let weapon = WEAPONS[gun.index];
                let progress = 1.0 - fire.reload_t / weapon.reload_secs;
                let pull = ((progress - 0.25) / 0.3).clamp(0.0, 1.0)
                    * ((0.75 - progress) / 0.3).clamp(0.0, 1.0);
                Vec3::new(0.0, -0.09 * pull, 0.0)
            }
            _ => Vec3::ZERO,
        };
    }
}

/// Position du tireur : poitrine du joueur à pied, toit de la voiture au volant.
fn muzzle_point(foot: Vec3, car: Option<Vec3>) -> Vec3 {
    car.map_or(foot + Vec3::Y * CHEST_UP, |c| c + Vec3::Y * ROOF_UP)
}

/// Pose du joueur selon l'arme : tir récent, visée (on peut viser en marchant), ou libre.
fn pose_for(shooting: bool, aiming: bool) -> Pose {
    if shooting {
        Pose::Shoot
    } else if aiming {
        Pose::Aim
    } else {
        Pose::Free
    }
}

/// Entrées et état du joueur lus par `fire_weapon` (regroupés : Bevy limite à 16 paramètres).
#[derive(SystemParam)]
struct Controls<'w, 's> {
    mouse: Res<'w, ButtonInput<Action>>,
    cursor: Single<'w, 's, &'static CursorOptions>,
    mode: Res<'w, State<PlayerMode>>,
    inside: Res<'w, Inside>,
    lock: Res<'w, AimLock>,
}

/// Sorties de `fire_weapon` : effets, son et messages.
#[derive(SystemParam)]
struct Output<'w, 's> {
    commands: Commands<'w, 's>,
    fx: Option<Res<'w, FxAssets>>,
    models: Query<
        'w,
        's,
        (
            &'static GunModel,
            &'static WeaponAnchors,
            &'static GlobalTransform,
        ),
    >,
    names: Query<'w, 's, &'static Name>,
    particles: ParticleEmitter<'w, 's>,
    assets: Res<'w, AssetServer>,
    damage: MessageWriter<'w, Damage>,
    crimes: MessageWriter<'w, CrimeCommitted>,
    shots: MessageWriter<'w, GunShot>,
}

/// Visée du joueur à pied : détente tenue ou bouton Viser, montée de l'arme à l'œil, et
/// verrouillage façon GTA de la personne la plus proche du centre de l'écran.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
fn update_aim(
    time: Res<Time>,
    keys: Res<ButtonInput<Action>>,
    cursor: Single<&CursorOptions>,
    mode: Res<State<PlayerMode>>,
    equipped: Res<Equipped>,
    gear: Res<Gear>,
    mut fire: ResMut<Fire>,
    mut lock: ResMut<AimLock>,
    mut action: ResMut<PlayerAction>,
    cam: Single<&Transform, (With<Camera3d>, Without<Player>)>,
    player: Single<&Transform, (With<Player>, Without<Camera3d>)>,
    targets: Query<(Entity, &Transform, &Health), (Without<Player>, Without<Camera3d>)>,
    boundaries: Query<Entity, With<Boundary>>,
    spatial: SpatialQuery,
) {
    let dt = time.delta_secs();
    let weapon_index = equipped.0.filter(|&i| gear.owns_weapon(i));
    let on_foot = *mode.get() == PlayerMode::OnFoot
        && !action.pose.incapacitated()
        && !matches!(action.pose, Pose::PunchRight | Pose::PunchLeft | Pose::Kick);
    let locked = cursor.grab_mode == CursorGrabMode::Locked;
    fire.queued = (fire.queued - dt).max(0.0);
    fire.linger = (fire.linger - dt).max(0.0);
    let aim_weapon = weapon_index.filter(|&w| WEAPONS[w].mode != WeaponMode::Melee);
    let style = weapon_index.map(|w| rules::trigger_style(&WEAPONS[w], on_foot));
    // Arme changée, rangée, voiture, menu ouvert : la détente tenue ne tirera pas.
    if fire.armed != weapon_index || !on_foot || !locked {
        fire.armed = None;
    }
    if style == Some(TriggerStyle::Release) && on_foot && locked && keys.just_pressed(Action::Fire)
    {
        fire.armed = weapon_index;
    }
    if fire.armed.is_some() && !keys.pressed(Action::Fire) {
        // Relâché : le coup part dès que l'arme est prête (`fire_weapon`).
        fire.armed = None;
        fire.queued = SHOT_QUEUE_SECS;
        fire.linger = AIM_LINGER;
    }
    if style == Some(TriggerStyle::Hold) && on_foot && keys.just_released(Action::Fire) {
        fire.linger = AIM_LINGER;
    }
    let holding = match style {
        Some(TriggerStyle::Release) => fire.armed.is_some(),
        Some(TriggerStyle::Hold) => keys.pressed(Action::Fire),
        Some(TriggerStyle::Press) | None => false,
    };
    action.aiming = on_foot
        && locked
        && aim_weapon.is_some()
        && (keys.pressed(Action::Aim) || holding || fire.linger > 0.0 || fire.queued > 0.0);
    let ads_goal = if action.aiming { 1.0 } else { 0.0 };
    fire.ads = move_toward(fire.ads, ads_goal, dt / ADS_SECS);
    let Some(w) = aim_weapon.filter(|_| action.aiming) else {
        lock.target = None;
        return;
    };

    // Verrouillage : ligne de vue depuis l'œil, que seuls murs et voitures coupent.
    let eye = player.translation + Vec3::Y * EYE_UP;
    let range = WEAPONS[w].range.min(rules::LOCK_MAX_RANGE);
    let filter = SpatialQueryFilter::from_mask(SOLID).with_excluded_entities(boundaries.iter());
    let visible = |point: Vec3| {
        let to = point - eye;
        let dist = to.length();
        Dir3::new(to).is_ok_and(|dir| {
            spatial
                .cast_ray(eye, dir, dist, true, &filter)
                .is_none_or(|hit| hit.distance > dist - BODY_RADIUS)
        })
    };
    if let Some(target) = lock.target {
        match targets.get(target) {
            Ok((_, tf, health))
                if health.hp > 0.0 && tf.translation.distance(eye) <= range * 1.3 =>
            {
                lock.point = tf.translation + Vec3::Y * rules::LOCK_CHEST;
                lock.hidden_t = if visible(lock.point) {
                    0.0
                } else {
                    lock.hidden_t + dt
                };
                if lock.hidden_t > LOCK_LOST_SECS {
                    lock.target = None;
                }
            }
            // Morte, partie ou trop loin : on vise librement (un nouvel appui verrouille).
            _ => lock.target = None,
        }
    }
    if lock.target.is_some() || !(keys.just_pressed(Action::Aim) || keys.just_pressed(Action::Fire))
    {
        return;
    }
    // La plus proche du centre de l'écran : l'angle se mesure depuis la caméra.
    let forward = cam.forward().to_array();
    let from = cam.translation.to_array();
    let reach = range + cam.translation.distance(eye);
    let mut candidates: Vec<(f32, Entity, Vec3)> = targets
        .iter()
        .filter(|(_, _, health)| health.hp > 0.0)
        .filter_map(|(entity, tf, _)| {
            let chest = tf.translation + Vec3::Y * rules::LOCK_CHEST;
            rules::lock_score(forward, from, chest.to_array(), rules::LOCK_CONE, reach)
                .map(|score| (score, entity, chest))
        })
        .collect();
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, entity, chest)) = candidates
        .into_iter()
        .take(LOCK_CANDIDATES)
        .find(|(_, _, chest)| chest.distance(eye) <= range && visible(*chest))
    {
        *lock = AimLock {
            target: Some(entity),
            point: chest,
            fresh: true,
            ..default()
        };
    }
}

/// Avance `from` vers `to` d'au plus `step`.
fn move_toward(from: f32, to: f32, step: f32) -> f32 {
    from + (to - from).clamp(-step, step)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
fn fire_weapon(
    time: Res<Time>,
    ctl: Controls,
    mut out: Output,
    equipped: Res<Equipped>,
    mut gear: ResMut<Gear>,
    mut fire: ResMut<Fire>,
    mut action: ResMut<PlayerAction>,
    mut orbit: ResMut<OrbitCamera>,
    cam: Single<&Transform, (With<Camera3d>, Without<ParticleSlot>)>,
    player: Single<
        (Entity, &Transform, &LinearVelocity),
        (With<Player>, Without<Camera3d>, Without<ParticleSlot>),
    >,
    cars: Query<
        (Entity, &DrivenBy, &Transform),
        (
            With<Vehicle>,
            Without<Player>,
            Without<ParticleSlot>,
            Without<crate::airfield::Tank>,
        ),
    >,
    targets: Query<
        (Entity, &Transform, &Health),
        (Without<Player>, Without<Camera3d>, Without<ParticleSlot>),
    >,
    boundaries: Query<Entity, With<Boundary>>,
    mut vehicles: Query<
        (
            Entity,
            &Transform,
            &mut VehicleHealth,
            Option<&mut LinearVelocity>,
            Has<Police>,
        ),
        (Without<Player>, Without<ParticleSlot>),
    >,
    spatial: SpatialQuery,
    mut rng: ResMut<GameRng>,
) {
    let Controls {
        mouse,
        cursor,
        mode,
        inside,
        lock,
    } = ctl;
    let Output {
        commands,
        fx,
        models: weapon_models,
        names,
        particles: particle_fx,
        assets,
        damage,
        crimes,
        shots,
    } = &mut out;
    let dt = time.delta_secs();
    let weapon_index = equipped.0.filter(|&i| gear.owns_weapon(i));
    // Le reste d'image est gardé (négatif) : la cadence ne dépend plus des images par seconde.
    fire.cooldown = (fire.cooldown - dt).max(-dt);
    fire.shoot_t = (fire.shoot_t - dt).max(0.0);
    let recovery = weapon_index.map_or(1.0, |i| WEAPONS[i].recoil_recovery);
    fire.kick = (fire.kick - dt * recovery).max(0.0);
    if fire.reload_weapon != weapon_index {
        fire.reload_weapon = None; // arme rangée : son rechargement est abandonné
    }
    if let Some(i) = fire.reload_weapon {
        fire.reload_t -= dt;
        if fire.reload_t <= 0.0 {
            gear.loaded[i] +=
                rules::reload_count(gear.ammo[i], gear.loaded[i], WEAPONS[i].magazine_size);
            fire.reload_weapon = None;
            fire.reload_t = 0.0;
        }
    }
    // Aux commandes d'un char ou d'un appareil, la détente sert à son armement (`airfield`).
    let driving = *mode.get() == PlayerMode::Driving && !cars.is_empty();
    // On peut viser dans un intérieur (braquage, P45) mais pas y tirer.
    let on_foot = *mode.get() == PlayerMode::OnFoot
        && !action.pose.incapacitated()
        && !matches!(action.pose, Pose::PunchRight | Pose::PunchLeft | Pose::Kick);
    let (Some(w), Some(fx)) = (weapon_index, fx) else {
        action.aiming = false;
        if matches!(action.pose, Pose::Aim | Pose::Shoot) {
            action.pose = Pose::Free;
        }
        return;
    };
    let weapon: &Weapon = &WEAPONS[w];
    let locked = cursor.grab_mode == CursorGrabMode::Locked;
    action.two_handed = weapon.two_handed;
    // `action.aiming` vient de `update_aim`.
    if on_foot {
        action.pose = pose_for(fire.shoot_t > 0.0, action.aiming);
    } else if matches!(action.pose, Pose::Aim | Pose::Shoot) {
        action.pose = Pose::Free;
    }
    let wants = match rules::trigger_style(weapon, on_foot) {
        TriggerStyle::Press => mouse.just_pressed(Action::Fire),
        TriggerStyle::Hold => mouse.pressed(Action::Fire),
        TriggerStyle::Release => fire.queued > 0.0,
    };
    let trigger = locked
        && inside.0.is_none()
        && (on_foot || (driving && weapon.mode != WeaponMode::Melee))
        && wants;
    if !trigger
        || fire.cooldown > 0.0
        || fire.reload_weapon.is_some()
        || (weapon.uses_ammo && gear.loaded[w] == 0)
    {
        return;
    }
    if weapon.uses_ammo {
        gear.ammo[w] -= 1;
        gear.loaded[w] -= 1;
    }
    fire.cooldown += weapon.interval;
    fire.queued = 0.0;
    if on_foot {
        fire.shoot_t = SHOOT_POSE;
    }
    orbit.apply_weapon_recoil(weapon.recoil);
    fire.kick = (fire.kick + weapon.kick).min(0.35);

    // Point visé : le rayon de la caméra, arrêté par le décor et les voitures (pas la sienne).
    let own_car = cars.iter().find(|(_, d, _)| d.0 == player.0);
    let mut excluded: Vec<Entity> = boundaries.iter().collect();
    excluded.extend(own_car.map(|(e, _, _)| e));
    let filter = SpatialQueryFilter::from_mask(SOLID).with_excluded_entities(excluded);
    // Au volant, le corps du joueur est resté là où il est monté : on part de la voiture.
    let me = own_car.map_or(player.1.translation, |(_, _, t)| t.translation);
    let cam_dir = cam.forward();
    // Le rayon part à hauteur du joueur, pas de la caméra : ce qui est derrière lui ne compte pas.
    let eye = cam.translation + *cam_dir * (me - cam.translation).dot(*cam_dir).max(0.0);
    let wall = spatial
        .cast_ray(eye, cam_dir, AIM_RANGE, true, &filter)
        .map_or(AIM_RANGE, |h| h.distance);
    // La personne sous la croix, ou le sol : sans eux, on viserait le mur derrière et la balle,
    // qui part de la main et non de la caméra, passerait à côté.
    let body = targets
        .iter()
        .filter(|(_, _, h)| h.hp > 0.0)
        .filter_map(|(_, t, _)| {
            rules::ray_vs_cylinder(
                eye.to_array(),
                cam_dir.to_array(),
                t.translation.to_array(),
                BODY_RADIUS,
                BODY_HEIGHT,
            )
        })
        .fold(f32::MAX, f32::min);
    let ground = rules::ground_hit(eye.y, cam_dir.y).unwrap_or(f32::MAX);
    let aim_dist = wall.min(body).min(ground).max(AIM_MIN);
    // Tant que la caméra arrive sur la cible verrouillée (un tir vite relâché), on tire sur elle.
    let arriving = lock.fresh || lock.snap.length() > 0.02;
    let aim_point = match lock.target {
        Some(_) if on_foot && arriving => lock.point,
        _ => eye + *cam_dir * aim_dist,
    };
    let first_person = on_foot && orbit.is_first_person();
    let muzzle = if on_foot {
        weapon_muzzle(w, first_person, weapon_models)
    } else {
        None
    }
    .unwrap_or_else(|| muzzle_point(player.1.translation, own_car.map(|(_, _, t)| t.translation)));
    let base = (aim_point - muzzle).normalize_or(*cam_dir);

    let mut hit_ids: Vec<(Entity, Vec3)> = Vec::new();
    let mut hit_cars: Vec<Vec3> = Vec::new();
    // Une grenade se lance : ni flamme, ni détonation au départ.
    let fired_weapon = !matches!(weapon.mode, WeaponMode::Melee | WeaponMode::Grenade);
    if weapon.mode == WeaponMode::Melee {
        let forward = cam.forward().xz().normalize_or_zero();
        let from = [me.x, me.z];
        let mut nearest: Option<(Entity, Vec3, f32)> = None;
        let blow = rules::Blow {
            damage: weapon.damage,
            range: weapon.range,
            half_angle: 0.75,
            cooldown: weapon.interval,
            impact_at: 0.0,
        };
        for (entity, tf, health) in &targets {
            if health.hp <= 0.0 {
                continue;
            }
            let at = [tf.translation.x, tf.translation.z];
            if rules::in_reach(from, forward.to_array(), at, &blow) {
                let distance = player.1.translation.distance(tf.translation);
                if nearest.is_none_or(|hit| distance < hit.2) {
                    nearest = Some((entity, tf.translation, distance));
                }
            }
        }
        if let Some((entity, pos, _)) = nearest {
            damage.write(Damage {
                target: entity,
                amount: weapon.damage,
                dir: forward,
            });
            hit_ids.push((entity, pos));
            fire.hit_marker_t = rules::HEADSHOT_MARKER_SECS;
        }
    } else if let Some(speed) = rules::projectile_speed(weapon.mode) {
        let direction = if weapon.mode == WeaponMode::Grenade {
            (base + Vec3::Y * 0.24).normalize_or(base)
        } else {
            base
        };
        let left = if weapon.mode == WeaponMode::Grenade {
            rules::GRENADE_FUSE
        } else {
            weapon.range / speed
        };
        let material = if weapon.mode == WeaponMode::Rocket {
            fx.flash.clone()
        } else {
            fx.tracer.clone()
        };
        let scale = if weapon.mode == WeaponMode::Rocket {
            Vec3::new(0.1, 0.1, 0.42)
        } else {
            Vec3::splat(0.14)
        };
        commands.spawn((
            Name::new(if weapon.mode == WeaponMode::Rocket {
                "Roquette en vol"
            } else {
                "Grenade en vol"
            }),
            Projectile {
                mode: weapon.mode,
                owner: player.0,
                car: own_car.map(|(e, _, _)| e),
                velocity: direction * speed,
                left,
                trail_t: 0.0,
                bounces: 0,
            },
            Mesh3d(fx.cube.clone()),
            MeshMaterial3d(material),
            Transform::from_translation(muzzle + direction * 0.25)
                .looking_to(direction, Vec3::Y)
                .with_scale(scale),
            DespawnOnExit(AppState::Playing),
            bevy::light::NotShadowCaster,
        ));
    } else {
        let mut tracers = 0;
        let spread = weapon.spread * (1.0 - (1.0 - ADS_SPREAD) * fire.ads);
        for _ in 0..weapon.pellets {
            let d = Vec3::from(rules::spread_dir(
                base.to_array(),
                spread,
                rng.next_f32(),
                rng.next_f32(),
            ));
            let Ok(dir) = Dir3::new(d) else { continue };
            let wall_hit = spatial.cast_ray(muzzle, dir, weapon.range, true, &filter);
            let ground = rules::ground_hit(muzzle.y, dir.y).unwrap_or(f32::MAX);
            let wall_d = wall_hit.map_or(weapon.range, |h| h.distance);
            let on_ground = ground < wall_d;
            let wall_d = wall_d.min(ground);
            let mut best: Option<(Entity, f32, Vec3, bool)> = None;
            for (e, tf, health) in &targets {
                if health.hp <= 0.0 {
                    continue;
                }
                if let Some(t) = rules::ray_vs_cylinder(
                    muzzle.to_array(),
                    d.to_array(),
                    tf.translation.to_array(),
                    BODY_RADIUS,
                    BODY_HEIGHT,
                ) && t < wall_d
                    && best.is_none_or(|b| t < b.1)
                {
                    let hit_y = muzzle.y + d.y * t;
                    best = Some((
                        e,
                        t,
                        tf.translation,
                        rules::is_headshot(hit_y, tf.translation.y),
                    ));
                }
            }
            let end = best.map_or(wall_d, |b| b.1);
            let end_point = muzzle + d * end;
            if tracers < MAX_TRACERS {
                tracers += 1;
                particle_fx.emit(
                    ParticleKind::Tracer,
                    muzzle,
                    d * 300.0,
                    (end / 300.0).max(0.015),
                    Vec3::new(0.025, 0.025, 0.42),
                    Vec3::new(0.015, 0.015, 0.28),
                    0.0,
                    0.0,
                );
            }
            if let Some((e, _, pos, headshot)) = best {
                damage.write(Damage {
                    target: e,
                    amount: rules::hit_damage(weapon.damage, headshot),
                    dir: d.xz().normalize_or_zero(),
                });
                if !hit_ids.iter().any(|(h, _)| *h == e) {
                    hit_ids.push((e, pos));
                }
                fire.hit_marker_t = rules::HEADSHOT_MARKER_SECS;
                spawn_fx(
                    commands,
                    fx,
                    &fx.blood,
                    end_point,
                    d,
                    Vec3::splat(0.16),
                    0.3,
                );
            } else if on_ground {
                particles::impact(
                    particle_fx,
                    ParticleKind::Asphalt,
                    end_point,
                    Vec3::Y,
                    &mut rng,
                );
            } else if let Some(hit) = wall_hit {
                let vehicle_hit =
                    if let Ok((_, _, mut car, _, police)) = vehicles.get_mut(hit.entity) {
                        car.hp = (car.hp - weapon.damage * rules::CAR_BULLET_FACTOR).max(0.0);
                        if police {
                            hit_cars.push(end_point);
                        }
                        true
                    } else {
                        false
                    };
                let kind = particles::impact_kind(names.get(hit.entity).ok(), vehicle_hit, false);
                particles::impact(particle_fx, kind, end_point, hit.normal, &mut rng);
            }
        }
    }
    for pos in hit_cars.into_iter().take(1) {
        crimes.write(CrimeCommitted {
            kind: CrimeKind::Assault,
            pos,
            alarm: false,
        });
    }
    if fired_weapon {
        let right = base.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(base).normalize_or(Vec3::Y);
        for i in 0..8 {
            let angle = i as f32 * std::f32::consts::TAU / 8.0;
            let direction =
                (base + right * angle.cos() * 0.32 + up * angle.sin() * 0.32).normalize_or(base);
            particle_fx.emit(
                ParticleKind::Muzzle,
                muzzle,
                direction * (8.0 + rng.next_f32() * 5.0),
                0.055 + rng.next_f32() * 0.025,
                Vec3::new(0.035, 0.035, 0.18),
                Vec3::splat(0.008),
                0.0,
                1.0,
            );
        }
        particles::light(
            commands,
            muzzle,
            Color::srgb(1.0, 0.62, 0.22),
            2_500.0,
            5.0,
            0.07,
        );
        shots.write(GunShot { pos: muzzle });
        crimes.write(CrimeCommitted {
            kind: CrimeKind::Shooting,
            pos: me,
            alarm: false,
        });
    }
    for (_, pos) in hit_ids {
        crimes.write(CrimeCommitted {
            kind: CrimeKind::Assault,
            pos,
            alarm: false,
        });
    }
    if fired_weapon {
        spawn_fx(
            commands,
            fx,
            &fx.flash,
            muzzle + base * 0.6,
            base,
            Vec3::splat(0.2),
            0.05,
        );
        commands.spawn((
            AudioPlayer::new(
                assets.load(if weapon.mode == WeaponMode::Hitscan && w == 2 {
                    "sounds/shot_shotgun.ogg"
                } else {
                    "sounds/shot_pistol.ogg"
                }),
            ),
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(SHOT_VOLUME))
                .with_speed(weapon.pitch * (0.95 + 0.1 * rng.next_f32())),
        ));
    }
}

/// Lanceur de roquettes des engins (char, avions, hélicoptères) : même projectile que l'arme.
#[derive(SystemParam)]
pub(crate) struct Rockets<'w, 's> {
    commands: Commands<'w, 's>,
    fx: Option<Res<'w, FxAssets>>,
    assets: Res<'w, AssetServer>,
    shots: MessageWriter<'w, GunShot>,
}

impl Rockets<'_, '_> {
    /// Tire depuis `muzzle` vers `dir` (unitaire). `owner` et `from` ne sont pas touchés.
    pub fn launch(&mut self, owner: Entity, from: Entity, muzzle: Vec3, dir: Vec3, speed: f32) {
        let Some(fx) = &self.fx else { return };
        self.commands.spawn((
            Name::new("Roquette en vol"),
            Projectile {
                mode: WeaponMode::Rocket,
                owner,
                car: Some(from),
                velocity: dir * speed,
                left: ENGINE_ROCKET_SECS,
                trail_t: 0.0,
                bounces: 0,
            },
            Mesh3d(fx.cube.clone()),
            MeshMaterial3d(fx.flash.clone()),
            Transform::from_translation(muzzle)
                .looking_to(dir, Vec3::Y)
                .with_scale(Vec3::new(0.14, 0.14, 0.7)),
            DespawnOnExit(AppState::Playing),
            bevy::light::NotShadowCaster,
        ));
        self.shots.write(GunShot { pos: muzzle });
        self.commands.spawn((
            AudioPlayer::new(self.assets.load("sounds/shot_shotgun.ogg")),
            PlaybackSettings::DESPAWN.with_speed(0.6),
        ));
    }
}

/// Durée de vol d'une roquette d'engin (s) avant qu'elle explose toute seule.
const ENGINE_ROCKET_SECS: f32 = 5.0;

fn weapon_muzzle(
    index: usize,
    first_person: bool,
    models: &Query<(&GunModel, &WeaponAnchors, &GlobalTransform)>,
) -> Option<Vec3> {
    models.iter().find_map(|(gun, anchors, transform)| {
        (gun.index == index && gun.first_person == first_person)
            .then(|| {
                anchors
                    .0
                    .muzzle
                    .map(|point| transform.transform_point(Vec3::from(point)))
            })
            .flatten()
    })
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn tick_projectiles(
    mut commands: Commands,
    time: Res<Time>,
    fx: Option<Res<FxAssets>>,
    boundaries: Query<Entity, With<Boundary>>,
    mut projectiles: Query<
        (Entity, &mut Projectile, &mut Transform),
        (With<Projectile>, Without<ParticleSlot>),
    >,
    mut fire: ResMut<Fire>,
    people: Query<(Entity, &Transform, &Health), (Without<ParticleSlot>, Without<Projectile>)>,
    mut cars: Query<
        (
            Entity,
            &Transform,
            &mut VehicleHealth,
            Option<&mut LinearVelocity>,
            Option<&DrivenBy>,
        ),
        (Without<Player>, Without<ParticleSlot>, Without<Projectile>),
    >,
    spatial: SpatialQuery,
    mut damage: MessageWriter<Damage>,
    mut crimes: MessageWriter<CrimeCommitted>,
    mut shots: MessageWriter<GunShot>,
    mut explosions: MessageWriter<ExplosionShake>,
    mut particle_fx: ParticleEmitter,
    mut rng: ResMut<GameRng>,
) {
    let dt = time.delta_secs();
    let boundary_entities: Vec<Entity> = boundaries.iter().collect();
    // Au volant, le corps du joueur est resté là où il est monté : il est là où est la voiture.
    let driver = cars
        .iter()
        .find_map(|c| c.4.map(|d| (d.0, c.1.translation)));
    let mut detonations = Vec::new();
    for (entity, mut projectile, mut transform) in &mut projectiles {
        projectile.left -= dt;
        if projectile.left <= 0.0 {
            detonations.push((entity, transform.translation));
            continue;
        }
        if projectile.mode == WeaponMode::Grenade {
            projectile.velocity.y -= rules::PROJECTILE_GRAVITY * dt;
        }
        let start = transform.translation;
        if projectile.mode == WeaponMode::Rocket {
            projectile.trail_t -= dt;
            if projectile.trail_t <= 0.0 {
                projectile.trail_t = 0.035;
                let back = -projectile.velocity.normalize_or_zero();
                particle_fx.emit(
                    ParticleKind::Smoke,
                    start,
                    back * 0.8 + Vec3::Y * 0.25,
                    0.55,
                    Vec3::splat(0.13),
                    Vec3::splat(0.42),
                    0.0,
                    0.25,
                );
                particle_fx.emit(
                    ParticleKind::Speed,
                    start,
                    back * 5.0,
                    0.08,
                    Vec3::new(0.015, 0.015, 0.35),
                    Vec3::splat(0.008),
                    0.0,
                    0.0,
                );
            }
        }
        let delta = projectile.velocity * dt;
        let distance = delta.length();
        let direction = (distance > 1e-4).then(|| delta / distance);
        let mut excluded = boundary_entities.clone();
        excluded.extend([projectile.owner, entity]);
        excluded.extend(projectile.car);
        let filter = SpatialQueryFilter::from_mask(SOLID).with_excluded_entities(excluded);
        let wall_hit = direction.and_then(|dir| {
            Dir3::new(dir)
                .ok()
                .and_then(|ray| spatial.cast_ray(start, ray, distance, true, &filter))
        });
        let mut person_hit: Option<(Entity, f32)> = None;
        if let Some(dir) = direction {
            for (target, target_tf, health) in &people {
                if target == projectile.owner || health.hp <= 0.0 {
                    continue;
                }
                if let Some(hit_distance) = rules::ray_vs_cylinder(
                    start.to_array(),
                    dir.to_array(),
                    target_tf.translation.to_array(),
                    BODY_RADIUS,
                    BODY_HEIGHT,
                ) && hit_distance <= distance
                    && wall_hit.is_none_or(|wall| hit_distance < wall.distance)
                    && person_hit.is_none_or(|hit| hit_distance < hit.1)
                {
                    person_hit = Some((target, hit_distance));
                }
            }
        }
        if let Some((_, hit_distance)) = person_hit {
            detonations.push((
                entity,
                start + direction.unwrap_or(Vec3::ZERO) * hit_distance,
            ));
            continue;
        }
        if let (Some(hit), Some(dir)) = (wall_hit, direction) {
            if projectile.mode == WeaponMode::Rocket {
                detonations.push((entity, start + dir * hit.distance));
            } else {
                let normal = hit.normal.normalize_or_zero();
                projectile.velocity = Vec3::from(rules::bounced_velocity(
                    projectile.velocity.to_array(),
                    normal.to_array(),
                    rules::GRENADE_RESTITUTION,
                )) * 0.82;
                projectile.bounces = projectile.bounces.saturating_add(1);
                transform.translation = start + dir * (hit.distance - 0.04).max(0.0);
                if projectile.bounces >= 8 || projectile.velocity.length() < 1.0 {
                    detonations.push((entity, transform.translation));
                } else {
                    transform.rotation = Transform::IDENTITY
                        .looking_to(projectile.velocity, Vec3::Y)
                        .rotation;
                }
            }
            continue;
        }
        let next = start + delta;
        if next.y <= 0.0 && projectile.mode == WeaponMode::Rocket {
            let dir = direction.unwrap_or(Vec3::NEG_Y);
            let left = rules::ground_hit(start.y, dir.y).unwrap_or(0.0);
            detonations.push((entity, start + dir * left));
        } else if next.y <= 0.0 && projectile.mode == WeaponMode::Grenade {
            let normal = Vec3::Y;
            projectile.velocity = Vec3::from(rules::bounced_velocity(
                projectile.velocity.to_array(),
                normal.to_array(),
                rules::GRENADE_RESTITUTION,
            ));
            let horizontal = projectile.velocity.xz() * 0.82;
            projectile.velocity.x = horizontal.x;
            projectile.velocity.z = horizontal.y;
            projectile.bounces = projectile.bounces.saturating_add(1);
            transform.translation = next.with_y(0.04);
            if projectile.bounces >= 8 || projectile.velocity.length() < 1.0 {
                detonations.push((entity, transform.translation));
            }
        } else {
            transform.translation = next;
            if let Some(dir) = direction {
                transform.rotation = Transform::IDENTITY.looking_to(dir, Vec3::Y).rotation;
            }
        }
    }

    let Some(fx) = fx else { return };
    for (entity, pos) in detonations {
        commands.entity(entity).despawn();
        particles::explosion(&mut particle_fx, &mut commands, &mut rng, pos);
        spawn_fx(
            &mut commands,
            &fx,
            &fx.flash,
            pos,
            Vec3::Y,
            Vec3::splat(1.2),
            0.24,
        );
        shots.write(GunShot { pos });
        crimes.write(CrimeCommitted {
            kind: CrimeKind::Assault,
            pos,
            alarm: false,
        });
        explosions.write(ExplosionShake { pos });
        for (target, transform, health) in &people {
            if health.hp <= 0.0 {
                continue;
            }
            let at = driver
                .filter(|(d, _)| *d == target)
                .map_or(transform.translation, |(_, car)| car);
            let force = rules::blast_falloff(pos.distance(at), rules::BLAST_RADIUS);
            if force > 0.0 {
                fire.hit_marker_t = rules::HEADSHOT_MARKER_SECS;
                let dir = (at - pos).xz().normalize_or_zero();
                damage.write(Damage {
                    target,
                    amount: rules::BLAST_DAMAGE * force,
                    dir,
                });
            }
        }
        for (_, transform, mut health, velocity, _) in &mut cars {
            let force =
                rules::blast_falloff(pos.distance(transform.translation), rules::BLAST_RADIUS);
            if force <= 0.0 {
                continue;
            }
            health.hp = (health.hp - rules::BLAST_DAMAGE * force).max(0.0);
            if let Some(mut velocity) = velocity {
                let away = (transform.translation - pos)
                    .with_y(0.0)
                    .normalize_or(Vec3::X);
                velocity.0 += away * rules::BLAST_CAR_PUSH * force;
            }
        }
    }
}

fn spawn_fx(
    commands: &mut Commands,
    fx: &FxAssets,
    material: &Handle<StandardMaterial>,
    at: Vec3,
    dir: Vec3,
    scale: Vec3,
    secs: f32,
) {
    commands.spawn((
        Name::new("Effet de tir"),
        Fx {
            left: secs,
            total: secs,
            scale,
        },
        Mesh3d(fx.cube.clone()),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(at)
            .looking_to(dir, Vec3::Y)
            .with_scale(scale),
        bevy::light::NotShadowCaster,
        DespawnOnExit(AppState::Playing),
    ));
}

/// Trace lumineuse d'un tir de `from` à `to` (aussi utilisée par la police).
pub(crate) fn spawn_tracer(commands: &mut Commands, fx: &FxAssets, from: Vec3, to: Vec3) {
    let d = to - from;
    let len = d.length();
    if len < 0.1 {
        return;
    }
    spawn_fx(
        commands,
        fx,
        &fx.tracer,
        (from + to) / 2.0,
        d / len,
        Vec3::new(0.03, 0.03, len),
        0.07,
    );
}

/// Les effets rétrécissent puis disparaissent.
fn tick_fx(
    mut commands: Commands,
    time: Res<Time>,
    mut fx: Query<(Entity, &mut Fx, &mut Transform)>,
) {
    for (e, mut f, mut tf) in &mut fx {
        f.left -= time.delta_secs();
        if f.left <= 0.0 {
            commands.entity(e).despawn();
        } else {
            tf.scale = f.scale * (f.left / f.total).clamp(0.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_follows_shooting_then_aiming() {
        assert_eq!(pose_for(true, true), Pose::Shoot);
        assert_eq!(pose_for(true, false), Pose::Shoot);
        assert_eq!(pose_for(false, true), Pose::Aim);
        assert_eq!(pose_for(false, false), Pose::Free);
    }

    /// Joueur au pistolet, caméra derrière lui vers -Z, une personne droit devant à 15 m et une
    /// autre loin sur le côté. Renvoie l'application, la personne de face et la seconde.
    fn aim_app(wall: bool) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            AssetPlugin::default(),
            TransformPlugin,
            PhysicsPlugins::default(),
            bevy::mesh::MeshPlugin,
            bevy::scene::ScenePlugin,
        ))
        .insert_resource(Gravity(Vec3::ZERO))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 64.0),
        ))
        .init_state::<PlayerMode>()
        .init_resource::<PlayerAction>()
        .init_resource::<ButtonInput<Action>>()
        .init_resource::<Fire>()
        .init_resource::<AimLock>()
        .insert_resource(Equipped(Some(0)))
        .insert_resource(Gear {
            arms: 1,
            ammo: [24, 0, 0, 0, 0, 0, 0, 0],
            ..default()
        })
        .add_systems(Update, update_aim);
        app.world_mut().spawn(CursorOptions {
            grab_mode: CursorGrabMode::Locked,
            ..default()
        });
        app.world_mut().spawn((
            Camera3d::default(),
            Transform::from_xyz(0.6, 2.1, 4.0).looking_to(Vec3::NEG_Z, Vec3::Y),
        ));
        app.world_mut()
            .spawn((Player, Transform::from_xyz(0.0, 0.9, 0.0)));
        let front = app
            .world_mut()
            .spawn((Transform::from_xyz(0.8, 0.0, -15.0), Health::full(30.0)))
            .id();
        let side = app
            .world_mut()
            .spawn((Transform::from_xyz(14.0, 0.0, -15.0), Health::full(30.0)))
            .id();
        if wall {
            app.world_mut().spawn((
                RigidBody::Static,
                Collider::cuboid(6.0, 6.0, 0.5),
                CollisionLayers::new(GameLayer::Building, LayerMask::ALL),
                Transform::from_xyz(0.0, 3.0, -7.0),
            ));
        }
        app.finish(); // ressources posées par les plugins d'avian à la fin de leur montage
        app.cleanup();
        for _ in 0..4 {
            app.update();
        }
        (app, front, side)
    }

    fn press(app: &mut App, action: Action, down: bool) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
        if down {
            keys.press(action);
        } else {
            keys.release(action);
        }
        app.update(); // `just_pressed` et `just_released` ne valent que pour cette image
        app.world_mut()
            .resource_mut::<ButtonInput<Action>>()
            .clear();
    }

    #[test]
    fn holding_fire_aims_and_locks_then_releasing_queues_the_shot() {
        let (mut app, front, _) = aim_app(false);
        press(&mut app, Action::Fire, true);
        let world = app.world();
        assert!(world.resource::<PlayerAction>().aiming);
        assert_eq!(world.resource::<Fire>().armed, Some(0));
        // La personne de face est verrouillée, pas celle sur le côté.
        assert_eq!(world.resource::<AimLock>().target, Some(front));
        assert!(world.resource::<AimLock>().fresh);
        for _ in 0..20 {
            app.update();
        }
        let world = app.world();
        assert!(world.resource::<PlayerAction>().aiming, "tenu : on vise");
        assert_eq!(world.resource::<Fire>().ads, 1.0, "arme montée à l'œil");
        assert_eq!(world.resource::<Fire>().queued, 0.0, "pas encore de tir");

        press(&mut app, Action::Fire, false);
        let world = app.world();
        let fire = world.resource::<Fire>();
        assert_eq!(fire.armed, None);
        assert!(fire.queued > 0.0, "relâché : le coup part");
        assert!(
            world.resource::<PlayerAction>().aiming,
            "la vue reste un instant"
        );
        for _ in 0..64 {
            app.update();
        }
        let world = app.world();
        assert!(!world.resource::<PlayerAction>().aiming);
        assert_eq!(world.resource::<AimLock>().target, None);
        assert_eq!(world.resource::<Fire>().queued, 0.0);
    }

    #[test]
    fn aim_button_only_aims_and_a_dead_target_is_released() {
        let (mut app, front, _) = aim_app(false);
        press(&mut app, Action::Aim, true);
        assert_eq!(app.world().resource::<AimLock>().target, Some(front));
        press(&mut app, Action::Aim, false);
        let world = app.world();
        assert!(!world.resource::<PlayerAction>().aiming);
        assert_eq!(world.resource::<Fire>().queued, 0.0, "viser ne tire pas");

        press(&mut app, Action::Aim, true);
        app.world_mut()
            .get_mut::<Health>(front)
            .expect("personne de face")
            .hp = 0.0;
        app.update();
        assert_eq!(app.world().resource::<AimLock>().target, None);
    }

    #[test]
    fn a_person_behind_a_wall_is_not_locked() {
        let (mut app, _, _) = aim_app(true);
        press(&mut app, Action::Aim, true);
        let world = app.world();
        assert!(world.resource::<PlayerAction>().aiming);
        assert_eq!(world.resource::<AimLock>().target, None);
    }

    #[test]
    fn switching_weapon_while_holding_fire_drops_the_shot() {
        let (mut app, _, _) = aim_app(false);
        press(&mut app, Action::Fire, true);
        app.world_mut().resource_mut::<Equipped>().0 = None;
        press(&mut app, Action::Fire, false);
        let fire = app.world().resource::<Fire>();
        assert_eq!(fire.armed, None);
        assert_eq!(fire.queued, 0.0);
    }

    /// Arme à l'œil : la ligne de visée part vers l'avant de la caméra et l'arme reste droite.
    #[test]
    fn sight_rotation_keeps_the_gun_upright() {
        let hip = Quat::from_rotation_y(std::f32::consts::PI);
        let (eye, muzzle) = (Vec3::new(0.0, 0.05, -0.07), Vec3::new(0.0, 0.03, 0.145));
        let direction = (muzzle - eye).normalize();
        let sight = Quat::from_rotation_arc(hip * direction, Vec3::NEG_Z) * hip;
        assert!((sight * direction).distance(Vec3::NEG_Z) < 1e-5);
        assert!(
            (sight * Vec3::Y).y > 0.99,
            "le haut de l'arme reste en haut"
        );
    }

    #[test]
    fn muzzle_is_the_chest_on_foot_and_the_roof_in_a_car() {
        let foot = Vec3::new(1.0, 0.9, 2.0);
        assert_eq!(muzzle_point(foot, None), foot + Vec3::Y * CHEST_UP);
        let car = Vec3::new(5.0, 0.7, 5.0);
        assert_eq!(muzzle_point(foot, Some(car)), car + Vec3::Y * ROOF_UP);
    }
}
