//! Armes à feu (P42). 1, 2, 3 : pistolet, pistolet-mitrailleur, fusil à pompe (si achetés à
//! l'armurerie) ; 0 : ranger l'arme ; molette : arme suivante. Clic droit : viser, l'œil dans
//! l'optique (`viewmodel`) ; clic gauche : tirer, en visant ou au jugé, à pied comme en voiture.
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
use super::ground::Ground;
use super::holes::BulletHole;
use super::model::{
    PartNode, WeaponKind,
    render::{WeaponAnchors, WeaponPartNode, add_arms, spawn_weapon_model},
};
use super::particles::{self, ParticleEmitter, ParticleKind, ParticleSlot};
use super::rules::{self, WEAPONS, Weapon, WeaponMode};
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, DrivenBy, GameLayer, GameRng, GameSet, Health,
    Player, PlayerAction, PlayerMode, Police, Pose, Vehicle, VehicleHealth,
};
use crate::input::{Action, Axes};
use crate::interior::Inside;
use crate::map::Boundary;
use crate::player::OrbitCamera;
use crate::session::estate::Gear;

/// Rayon (m) et hauteur (m) du cylindre qui représente un piéton pour les balles.
pub(super) const BODY_RADIUS: f32 = 0.4;
/// Point visé au plus près (m) : contre un mur, le tir part quand même vers l'avant.
const AIM_MIN: f32 = 1.2;
/// Ce qui arrête un tir : murs, voitures, voitures de police, et le décor de la rue (troncs,
/// mâts, bancs, abribus : on peut s'abriter derrière).
pub(super) const SOLID: [GameLayer; 4] = [
    GameLayer::Building,
    GameLayer::Vehicle,
    GameLayer::Police,
    GameLayer::Prop,
];
pub(super) const BODY_HEIGHT: f32 = 1.8;
/// Le rayon de visée part de la caméra et porte jusqu'à cette distance (m).
const AIM_RANGE: f32 = 150.0;
/// Hauteur de la poitrine du joueur au-dessus de son centre, du toit d'une voiture au-dessus
/// de son centre (m).
const CHEST_UP: f32 = 0.4;
/// Sous cette hauteur (m), un projectile regarde sur quoi il tombe ; hauteur du centre d'une
/// grenade posée.
const NEAR_GROUND: f32 = 4.5;
const GRENADE_REST: f32 = 0.07;
const ROOF_UP: f32 = 1.2;
/// Durée de la pose de tir (s).
const SHOOT_POSE: f32 = 0.18;
const SHOT_VOLUME: f32 = 0.7;
/// On ne dessine que les trois premières traces d'une salve (le fusil tire six plombs).
const MAX_TRACERS: usize = 3;
const WHEEL_SLOT_COUNT: usize = WEAPONS.len() + 1;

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
    /// La dernière touche était à la tête ou mortelle : marqueur rouge.
    hit_hard: bool,
}

impl Fire {
    /// Affiche le marqueur de touche ; `hard` : à la tête, ou mortelle.
    fn mark_hit(&mut self, hard: bool) {
        self.hit_hard = hard;
        self.hit_marker_t = if hard {
            rules::KILL_MARKER_SECS
        } else {
            rules::HIT_MARKER_SECS
        };
    }

    /// Avancée du rechargement de l'arme `index`, de 0 à 1 ; `None` : elle ne se recharge pas.
    pub(super) fn reload_progress(&self, index: usize) -> Option<f32> {
        (self.reload_weapon == Some(index))
            .then(|| 1.0 - (self.reload_t / WEAPONS[index].reload_secs).clamp(0.0, 1.0))
    }
}

#[derive(Resource, Default)]
pub(super) struct WeaponWheel {
    pub(super) open: bool,
    selection: usize,
}

/// Tirs du joueur et projectiles : ce qui réagit à un coup dans la même image passe après.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ShootingSet;

/// Une balle s'est arrêtée sur un objet du décor.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct BulletImpact {
    pub(crate) entity: Entity,
    pub(crate) pos: Vec3,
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
struct HitMarker;
#[derive(Component)]
struct WheelRoot;
#[derive(Component)]
struct WheelText;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Equipped>()
        .init_resource::<Fire>()
        .init_resource::<WeaponWheel>()
        .add_message::<ExplosionShake>()
        .add_message::<BulletImpact>()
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
            (fire_weapon, tick_projectiles, tick_fx)
                .chain()
                .after(super::run_swing)
                .in_set(ShootingSet)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (attach_guns, show_guns, animate_weapon_parts, update_hud)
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
    mut wheel: ResMut<WeaponWheel>,
) {
    *equipped = Equipped::default();
    *fire = Fire::default();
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

/// L'arme en vue à la première personne est fixée à la caméra, qui survit à la partie : elle se
/// cache, sinon elle reste devant le menu.
fn leave_playing(
    mut virtual_time: ResMut<Time<Virtual>>,
    mut wheel: ResMut<WeaponWheel>,
    mut models: Query<&mut Visibility, With<GunModel>>,
) {
    for mut seen in &mut models {
        *seen = Visibility::Hidden;
    }
    virtual_time.set_relative_speed(1.0);
    *wheel = WeaponWheel::default();
}

/// Choix direct ou roue tenue : la molette fait défiler les armes possédées.
fn select_weapon(
    keys: Res<ButtonInput<Action>>,
    axes: Res<Axes>,
    gear: Res<Gear>,
    mode: Res<State<PlayerMode>>,
    mut equipped: ResMut<Equipped>,
    mut wheel: ResMut<WeaponWheel>,
    mut notices: MessageWriter<crate::input::feedback::Notice>,
    phone: Option<Res<crate::hud::phone::Phone>>,
) {
    let can_open = *mode.get() == PlayerMode::OnFoot;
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
            && !gear.carries(i)
        {
            let where_is_it = if gear.owns_weapon(i) {
                "restée dans le coffre de ta voiture"
            } else {
                "à acheter à l'armurerie"
            };
            notices.write(crate::input::feedback::Notice(format!(
                "{} : {where_is_it}",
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
    weapon_for_slot(slot).is_none_or(|i| gear.carries(i))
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
    equipped: Res<Equipped>,
    gear: Res<Gear>,
    mut fire: ResMut<Fire>,
) {
    if !keys.just_pressed(Action::Reload)
        || *mode.get() != PlayerMode::OnFoot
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
    cameras: Query<Entity, crate::core::MainCamera>,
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
        add_arms(&mut commands, &mut meshes, &mut materials, kind, entity);
        first_person_models.push(entity);
    }
    commands.entity(hand).add_children(&hand_models);
    commands.entity(camera).add_children(&first_person_models);
}

pub(super) fn show_guns(
    equipped: Res<Equipped>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    orbit: Res<OrbitCamera>,
    mut guns: Query<(&GunModel, &mut Visibility)>,
) {
    let shown = (*mode.get() == PlayerMode::OnFoot && !action.pose.incapacitated())
        .then_some(equipped.0)
        .flatten();
    for (gun, mut vis) in &mut guns {
        vis.set_if_neq(
            if shown == Some(gun.index) && gun.first_person == orbit.is_first_person() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        );
    }
}

fn update_hud(
    gear: Res<Gear>,
    wheel: Res<WeaponWheel>,
    time: Res<Time>,
    mut fire: ResMut<Fire>,
    mut marker: Single<(&mut Visibility, &mut TextColor), (With<HitMarker>, Without<WheelRoot>)>,
    mut wheel_root: Single<&mut Visibility, (With<WheelRoot>, Without<HitMarker>)>,
    mut wheel_text: Single<&mut Text, With<WheelText>>,
) {
    fire.hit_marker_t = (fire.hit_marker_t - time.delta_secs()).max(0.0);
    let (visible, color) = &mut *marker;
    visible.set_if_neq(if fire.hit_marker_t > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    color.set_if_neq(TextColor(if fire.hit_hard {
        super::viewmodel::ON_TARGET
    } else {
        Color::WHITE
    }));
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
            match weapon_for_slot(slot) {
                Some(i) if gear.owns_weapon(i) => " (au coffre)",
                _ => " (non possédée)",
            }
        };
        list.push_str(&format!("{marker}{slot} · {label}{locked}\n"));
    }
    if wheel_text.0 != list {
        wheel_text.0 = list;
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
    busy: super::HandsBusy<'w>,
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
    holes: MessageWriter<'w, BulletHole>,
    impacts: MessageWriter<'w, BulletImpact>,
    floor: Ground<'w>,
    panes: Option<Res<'w, crate::map::Panes>>,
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
    cam: Single<&Transform, (crate::core::MainCamera, Without<ParticleSlot>)>,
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
        busy,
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
        holes,
        impacts,
        floor,
        panes,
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
    let on_foot = *mode.get() == PlayerMode::OnFoot
        && !action.pose.incapacitated()
        && !busy.yes()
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
    action.aiming =
        on_foot && weapon.mode != WeaponMode::Melee && locked && mouse.pressed(Action::Aim);
    if on_foot {
        action.pose = pose_for(fire.shoot_t > 0.0, action.aiming);
    } else if matches!(action.pose, Pose::Aim | Pose::Shoot) {
        action.pose = Pose::Free;
    }
    let trigger = locked
        && (on_foot || (driving && weapon.mode != WeaponMode::Melee))
        && if weapon.auto {
            mouse.pressed(Action::Fire)
        } else {
            mouse.just_pressed(Action::Fire)
        };
    if trigger
        && driving
        && weapon.uses_ammo
        && gear.loaded[w] == 0
        && gear.ammo[w] > 0
        && fire.reload_weapon.is_none()
    {
        // Au volant, la touche Recharger sert à autre chose : chargeur vide, il en remet un.
        fire.reload_weapon = Some(w);
        fire.reload_t = weapon.reload_secs;
        return;
    }
    // Au stand, on tire des balles : ni grenade ni roquette dans une pièce fermée.
    let range = inside.range();
    if !trigger
        || (range && rules::projectile_speed(weapon.mode).is_some())
        || fire.cooldown > 0.0
        || fire.reload_weapon.is_some()
        || (weapon.uses_ammo && gear.loaded[w] == 0)
    {
        return;
    }
    if weapon.uses_ammo {
        gear.ammo[w] -= u32::from(!range); // le stand fournit les balles
        gear.loaded[w] -= 1;
    }
    fire.cooldown += weapon.interval;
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
    let ground = floor.hit(eye, *cam_dir).map_or(f32::MAX, |g| g.dist);
    let aim_dist = wall.min(body).min(ground).max(AIM_MIN);
    let aim_point = eye + *cam_dir * aim_dist;
    let first_person = on_foot && orbit.is_first_person();
    let muzzle = if on_foot {
        weapon_muzzle(w, first_person, weapon_models)
    } else {
        None
    }
    .unwrap_or_else(|| muzzle_point(player.1.translation, own_car.map(|(_, _, t)| t.translation)));
    // Le nez contre un mur, le canon est de l'autre côté : la balle part de ce côté-ci.
    let muzzle = if on_foot {
        let chest = muzzle_point(player.1.translation, None);
        let hidden = Dir3::new_and_length(muzzle - chest)
            .ok()
            .and_then(|(dir, far)| Some((dir, spatial.cast_ray(chest, dir, far, true, &filter)?)));
        hidden.map_or(muzzle, |(dir, hit)| {
            chest + *dir * (hit.distance - 0.05).max(0.0)
        })
    } else {
        muzzle
    };
    let base = (aim_point - muzzle).normalize_or(*cam_dir);

    let mut hit_ids: Vec<(Entity, Vec3)> = Vec::new();
    let mut hit_cars: Vec<Vec3> = Vec::new();
    // Une grenade se lance : ni flamme, ni détonation au départ.
    let fired_weapon = !matches!(weapon.mode, WeaponMode::Melee | WeaponMode::Grenade);
    if weapon.mode == WeaponMode::Melee {
        let forward = cam.forward().xz().normalize_or_zero();
        let from = [me.x, me.z];
        let mut nearest: Option<(Entity, Vec3, f32, bool)> = None;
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
            if rules::in_reach(from, forward.to_array(), at, &blow)
                && super::within_arms(&spatial, me, tf.translation)
            {
                let distance = player.1.translation.distance(tf.translation);
                if nearest.is_none_or(|hit| distance < hit.2) {
                    nearest = Some((entity, tf.translation, distance, health.hp <= weapon.damage));
                }
            }
        }
        if let Some((entity, pos, _, fatal)) = nearest {
            damage.write(Damage {
                target: entity,
                amount: weapon.damage,
                dir: forward,
            });
            hit_ids.push((entity, pos));
            fire.mark_hit(fatal);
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
        // Un peu devant le canon, sans passer à travers un mur tout proche.
        let ahead = Dir3::new(direction)
            .ok()
            .and_then(|dir| spatial.cast_ray(muzzle, dir, 0.25, true, &filter))
            .map_or(0.25, |hit| (hit.distance - 0.02).max(0.0));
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
            Transform::from_translation(muzzle + direction * ahead)
                .looking_to(direction, Vec3::Y)
                .with_scale(scale),
            DespawnOnExit(AppState::Playing),
            bevy::light::NotShadowCaster,
        ));
    } else {
        let mut tracers = 0;
        // Dégâts de la salve par cible : les plombs s'additionnent pour savoir si elle est tombée.
        let mut wounds: Vec<(Entity, f32)> = Vec::new();
        let mut hard = false;
        let speed = if on_foot { player.2.xz().length() } else { 0.0 };
        let from_car = driving && mouse.pressed(Action::Aim);
        let spread = weapon.spread_now(action.aiming || from_car, speed);
        for _ in 0..weapon.pellets {
            let d = Vec3::from(rules::spread_dir(
                base.to_array(),
                spread,
                rng.next_f32(),
                rng.next_f32(),
            ));
            let Ok(dir) = Dir3::new(d) else { continue };
            let wall_hit = spatial.cast_ray(muzzle, dir, weapon.range, true, &filter);
            let under = floor.hit(muzzle, d);
            let ground = under.map_or(f32::MAX, |g| g.dist);
            let wall_d = wall_hit.map_or(weapon.range, |h| h.distance);
            let on_ground = ground < wall_d;
            let wall_d = wall_d.min(ground);
            let mut best: Option<(Entity, f32, Vec3, bool, f32)> = None;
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
                        health.hp,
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
            if let Some((e, _, pos, headshot, hp)) = best {
                let amount = rules::hit_damage(weapon.damage, headshot);
                let total = match wounds.iter_mut().find(|(hit, _)| *hit == e) {
                    Some((_, sum)) => {
                        *sum += amount;
                        *sum
                    }
                    None => {
                        wounds.push((e, amount));
                        amount
                    }
                };
                hard |= headshot || total >= hp;
                damage.write(Damage {
                    target: e,
                    amount,
                    dir: d.xz().normalize_or_zero(),
                });
                if !hit_ids.iter().any(|(h, _)| *h == e) {
                    hit_ids.push((e, pos));
                }
                fire.mark_hit(hard);
                spawn_fx(
                    commands,
                    fx,
                    &fx.blood,
                    end_point,
                    d,
                    Vec3::splat(0.16),
                    0.3,
                );
            } else if on_ground && under.is_some_and(|g| g.water) {
                particles::splash(particle_fx, end_point, &mut rng);
            } else if on_ground {
                let normal = under.map_or(Vec3::Y, |g| g.normal);
                particles::impact(
                    particle_fx,
                    ParticleKind::Asphalt,
                    end_point,
                    normal,
                    &mut rng,
                );
                holes.write(BulletHole {
                    pos: end_point,
                    normal,
                });
            } else if let Some(hit) = wall_hit {
                impacts.write(BulletImpact {
                    entity: hit.entity,
                    pos: end_point,
                });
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
                let pane = panes
                    .as_ref()
                    .filter(|_| !vehicle_hit)
                    .and_then(|p| p.struck(end_point, hit.normal));
                let kind = if pane.is_some() {
                    ParticleKind::Glass
                } else {
                    particles::impact_kind(names.get(hit.entity).ok(), vehicle_hit, false)
                };
                let at = pane.unwrap_or(end_point);
                particles::impact(particle_fx, kind, at, hit.normal, &mut rng);
                if kind == ParticleKind::Concrete {
                    holes.write(BulletHole {
                        pos: end_point,
                        normal: hit.normal,
                    });
                }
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
        if !range {
            crimes.write(CrimeCommitted {
                kind: CrimeKind::Shooting,
                pos: inside.street(me),
                alarm: false,
            });
        }
    }
    for (_, pos) in hit_ids {
        crimes.write(CrimeCommitted {
            kind: CrimeKind::Assault,
            pos: inside.street(pos),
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
            // Devant l'œil, un grand éclair cacherait la cible.
            Vec3::splat(if action.aiming && first_person {
                0.05
            } else {
                0.2
            }),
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
            Option<&mut crate::vehicle::Intended>,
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
    (mut rng, floor): (ResMut<GameRng>, Ground),
    inside: Res<Inside>,
) {
    let dt = time.delta_secs();
    let boundary_entities: Vec<Entity> = boundaries.iter().collect();
    // Au volant, le corps du joueur est resté là où il est monté : il est là où est la voiture.
    let driver = cars
        .iter()
        .find_map(|c| c.5.map(|d| (d.0, c.1.translation)));
    let mut detonations = Vec::new();
    for (entity, mut projectile, mut transform) in &mut projectiles {
        projectile.left -= dt;
        if projectile.left <= 0.0 {
            detonations.push((entity, transform.translation, projectile.owner));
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
        let wall_hit = wall_hit.map(|hit| (hit.distance, hit.normal));
        let ceiling = direction
            .and_then(|dir| floor.ceiling(start, dir))
            .filter(|d| *d <= distance && wall_hit.is_none_or(|wall| *d < wall.0));
        let wall_hit = ceiling.map(|d| (d, Vec3::NEG_Y)).or(wall_hit);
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
                    && wall_hit.is_none_or(|wall| hit_distance < wall.0)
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
                projectile.owner,
            ));
            continue;
        }
        if let (Some((at, normal)), Some(dir)) = (wall_hit, direction) {
            if projectile.mode == WeaponMode::Rocket {
                detonations.push((entity, start + dir * at, projectile.owner));
            } else {
                let normal = normal.normalize_or_zero();
                projectile.velocity = Vec3::from(rules::bounced_velocity(
                    projectile.velocity.to_array(),
                    normal.to_array(),
                    rules::GRENADE_RESTITUTION,
                )) * 0.82;
                projectile.bounces = projectile.bounces.saturating_add(1);
                transform.translation = start + dir * (at - 0.04).max(0.0);
                if projectile.bounces >= 8 || projectile.velocity.length() < 1.0 {
                    detonations.push((entity, transform.translation, projectile.owner));
                } else {
                    transform.rotation = Transform::IDENTITY
                        .looking_to(projectile.velocity, Vec3::Y)
                        .rotation;
                }
            }
            continue;
        }
        let next = start + delta;
        // Loin au-dessus du sol, inutile de chercher ce qu'il y a dessous.
        let (base, water) = if next.y < NEAR_GROUND {
            floor.below(next.with_y(start.y.max(next.y)))
        } else {
            (f32::MIN, false)
        };
        // Une grenade repose sur sa face, pas sur son centre.
        let rest = match projectile.mode {
            WeaponMode::Grenade => base + GRENADE_REST,
            _ => base,
        };
        if next.y <= rest && (water || projectile.mode == WeaponMode::Rocket) {
            let at = Vec3::new(next.x, rest.min(start.y), next.z);
            detonations.push((entity, at, projectile.owner));
        } else if next.y <= rest && projectile.mode == WeaponMode::Grenade {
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
            transform.translation = next.with_y(rest);
            if projectile.bounces >= 8 || projectile.velocity.length() < 1.0 {
                detonations.push((entity, transform.translation, projectile.owner));
            }
        } else {
            transform.translation = next;
            if let Some(dir) = direction {
                transform.rotation = Transform::IDENTITY.looking_to(dir, Vec3::Y).rotation;
            }
        }
    }

    let Some(fx) = fx else { return };
    for (entity, pos, owner) in detonations {
        commands.entity(entity).despawn();
        let under = floor.below(pos);
        particles::explosion(&mut particle_fx, &mut commands, &mut rng, pos, under);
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
            pos: inside.street(pos),
            alarm: false,
        });
        explosions.write(ExplosionShake { pos });
        // Touché, et touché à mort : une seule marque pour toute l'explosion, jamais pour soi.
        let (mut struck, mut killed) = (false, false);
        for (target, transform, health) in &people {
            if health.hp <= 0.0 {
                continue;
            }
            let at = driver
                .filter(|(d, _)| *d == target)
                .map_or(transform.translation, |(_, car)| car);
            let force = rules::blast_falloff(pos.distance(at), rules::BLAST_RADIUS);
            if force > 0.0 {
                if target != owner {
                    struck = true;
                    killed |= rules::BLAST_DAMAGE * force >= health.hp;
                }
                let dir = (at - pos).xz().normalize_or_zero();
                damage.write(Damage {
                    target,
                    amount: rules::BLAST_DAMAGE * force,
                    dir,
                });
            }
        }
        if struck {
            fire.mark_hit(killed);
        }
        for (_, transform, mut health, velocity, intended, _) in &mut cars {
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
                if let Some(mut intended) = intended {
                    // Le souffle n'est pas un choc : il a déjà fait ses dégâts.
                    intended.shove(away * rules::BLAST_CAR_PUSH * force);
                }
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

    #[test]
    fn muzzle_is_the_chest_on_foot_and_the_roof_in_a_car() {
        let foot = Vec3::new(1.0, 0.9, 2.0);
        assert_eq!(muzzle_point(foot, None), foot + Vec3::Y * CHEST_UP);
        let car = Vec3::new(5.0, 0.7, 5.0);
        assert_eq!(muzzle_point(foot, Some(car)), car + Vec3::Y * ROOF_UP);
    }
}
