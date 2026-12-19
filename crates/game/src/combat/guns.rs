//! Armes à feu (P42). 1, 2, 3 : pistolet, pistolet-mitrailleur, fusil à pompe (si achetés à
//! l'armurerie) ; 0 : ranger l'arme ; molette : arme suivante. Clic droit : viser (caméra
//! par-dessus l'épaule) ; clic gauche : tirer, à pied comme en voiture.
//!
//! Le tir est instantané. Un premier rayon part de la caméra pour trouver le point visé, puis
//! chaque plomb part de la poitrine du joueur (ou du toit de sa voiture) vers ce point, dévié
//! de la dispersion de l'arme. Les murs et les voitures arrêtent le rayon (avian `SpatialQuery`) ;
//! les piétons n'ont pas de collider : on teste le rayon contre un cylindre autour d'eux.

use avian3d::prelude::*;
use bevy::audio::Volume;
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};

use super::GunShot;
use super::rules::{self, WEAPONS, Weapon};
use crate::audio::AudioSettings;
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, DrivenBy, GameLayer, GameRng, GameSet, Health,
    Player, PlayerAction, PlayerMode, Police, Pose, Vehicle, VehicleHealth,
};
use crate::interior::Inside;
use crate::map::Boundary;
use crate::session::estate::Gear;

/// Rayon (m) et hauteur (m) du cylindre qui représente un piéton pour les balles.
const BODY_RADIUS: f32 = 0.4;
const BODY_HEIGHT: f32 = 1.8;
/// Le rayon de visée part de la caméra et porte jusqu'à cette distance (m).
const AIM_RANGE: f32 = 150.0;
/// Hauteur de la poitrine du joueur au-dessus de son centre, du toit d'une voiture au-dessus
/// de son centre (m).
const CHEST_UP: f32 = 0.4;
const ROOF_UP: f32 = 1.2;
/// Durée de la pose de tir (s).
const SHOOT_POSE: f32 = 0.18;
/// Vitesse sous laquelle le joueur est « immobile » et brandit l'arme à l'animation (m/s).
const STILL_BELOW: f32 = 0.5;
const SHOT_VOLUME: f32 = 0.7;
/// On ne dessine que les trois premières traces d'une salve (le fusil tire six plombs).
const MAX_TRACERS: usize = 3;

/// L'arme en main (indice dans `WEAPONS`), `None` : à mains nues.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct Equipped(pub Option<usize>);

#[derive(Resource, Default)]
struct Fire {
    cooldown: f32,
    shoot_t: f32,
}

#[derive(Resource)]
pub(crate) struct FxAssets {
    cube: Handle<Mesh>,
    tracer: Handle<StandardMaterial>,
    flash: Handle<StandardMaterial>,
    dust: Handle<StandardMaterial>,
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
struct GunModel(usize);
#[derive(Component)]
struct Crosshair;
#[derive(Component)]
struct WeaponText;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Equipped>()
        .init_resource::<Fire>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            select_weapon
                .in_set(GameSet::Input)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (fire_weapon, tick_fx)
                .chain()
                .after(super::run_swing)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (attach_guns, show_guns, update_hud)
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
) {
    *equipped = Equipped::default();
    *fire = Fire::default();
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
        dust: unlit(Color::srgb(0.7, 0.68, 0.62)),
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
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.85)),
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
}

/// Choix de l'arme : 1 à 3 (une seconde pression la range), 0 range, molette fait défiler.
fn select_weapon(
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    gear: Res<Gear>,
    mut equipped: ResMut<Equipped>,
) {
    for (i, key) in [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3]
        .into_iter()
        .enumerate()
    {
        if keys.just_pressed(key) && gear.owns_weapon(i) {
            equipped.0 = if equipped.0 == Some(i) { None } else { Some(i) };
        }
    }
    if keys.just_pressed(KeyCode::Digit0) {
        equipped.0 = None;
    }
    if scroll.delta.y != 0.0 {
        let owned: Vec<usize> = (0..WEAPONS.len())
            .filter(|&i| gear.owns_weapon(i))
            .collect();
        if owned.is_empty() {
            return;
        }
        // Cycle : mains nues, puis chaque arme possédée.
        let slots = owned.len() + 1;
        let now = equipped
            .0
            .and_then(|e| owned.iter().position(|&o| o == e))
            .map_or(0, |p| p + 1);
        let step = if scroll.delta.y > 0.0 { 1 } else { slots - 1 };
        let next = (now + step) % slots;
        equipped.0 = (next > 0).then(|| owned[next - 1]);
    }
}

/// Les armes en cuboïdes dans la main droite du personnage (os `arm-right`) : le bras pend
/// le long de -Y, le canon suit cet axe. Créées une fois, affichées selon l'arme en main.
fn attach_guns(
    mut commands: Commands,
    mut done: Local<bool>,
    arms: Query<(Entity, &Name)>,
    parents: Query<&ChildOf>,
    player: Query<Entity, With<Player>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if *done {
        return;
    }
    let Ok(me) = player.single() else { return };
    let Some(hand) = arms.iter().find_map(|(e, n)| {
        (n.as_str() == "arm-right" && parents.iter_ancestors(e).any(|a| a == me)).then_some(e)
    }) else {
        return;
    };
    *done = true;
    let mut mat = |c: [f32; 3]| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(c[0], c[1], c[2]),
            perceptual_roughness: 0.7,
            ..default()
        })
    };
    let (steel, dark, wood) = (
        mat([0.22, 0.23, 0.26]),
        mat([0.10, 0.10, 0.12]),
        mat([0.40, 0.26, 0.14]),
    );
    // (centre, taille, matière) dans le repère de l'os, en unités du modèle (2,7 de haut).
    type Part = (Vec3, Vec3, Handle<StandardMaterial>);
    let guns: [Vec<Part>; 3] = [
        vec![
            (
                Vec3::new(0.0, -0.75, 0.0),
                Vec3::new(0.12, 0.45, 0.16),
                steel.clone(),
            ),
            (
                Vec3::new(0.0, -0.55, 0.12),
                Vec3::new(0.1, 0.22, 0.12),
                dark.clone(),
            ),
        ],
        vec![
            (
                Vec3::new(0.0, -0.85, 0.0),
                Vec3::new(0.14, 0.7, 0.18),
                dark.clone(),
            ),
            (
                Vec3::new(0.0, -0.6, 0.18),
                Vec3::new(0.09, 0.3, 0.1),
                steel.clone(),
            ),
            (
                Vec3::new(0.0, -0.45, -0.05),
                Vec3::new(0.1, 0.2, 0.12),
                steel.clone(),
            ),
        ],
        vec![
            (Vec3::new(0.0, -1.0, 0.0), Vec3::new(0.1, 1.0, 0.1), steel),
            (
                Vec3::new(0.0, -0.7, 0.06),
                Vec3::new(0.16, 0.5, 0.14),
                wood.clone(),
            ),
            (
                Vec3::new(0.0, -0.4, -0.02),
                Vec3::new(0.14, 0.3, 0.16),
                wood,
            ),
        ],
    ];
    commands.entity(hand).with_children(|h| {
        for (i, parts) in guns.into_iter().enumerate() {
            h.spawn((
                Name::new(WEAPONS[i].name),
                GunModel(i),
                Transform::default(),
                Visibility::Hidden,
            ))
            .with_children(|g| {
                for (center, size, material) in parts {
                    g.spawn((
                        Mesh3d(meshes.add(Cuboid::new(size.x, size.y, size.z))),
                        MeshMaterial3d(material),
                        Transform::from_translation(center),
                    ));
                }
            });
        }
    });
}

fn show_guns(
    equipped: Res<Equipped>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    mut guns: Query<(&GunModel, &mut Visibility)>,
) {
    let shown = (*mode.get() == PlayerMode::OnFoot && action.pose != Pose::Down)
        .then_some(equipped.0)
        .flatten();
    for (gun, mut vis) in &mut guns {
        vis.set_if_neq(if shown == Some(gun.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

fn update_hud(
    equipped: Res<Equipped>,
    gear: Res<Gear>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    mut cross: Single<&mut Visibility, With<Crosshair>>,
    mut text: Single<&mut Text, With<WeaponText>>,
) {
    let current = equipped.0.filter(|&i| gear.owns_weapon(i));
    cross.set_if_neq(
        if current.is_some() && (action.aiming || *mode.get() == PlayerMode::Driving) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        },
    );
    let s = current.map_or_else(String::new, |i| {
        format!("{} · {}", WEAPONS[i].name.to_uppercase(), gear.ammo[i])
    });
    if text.0 != s {
        text.0 = s;
    }
}

/// Position du tireur : poitrine du joueur à pied, toit de la voiture au volant.
fn muzzle_point(foot: Vec3, car: Option<Vec3>) -> Vec3 {
    car.map_or(foot + Vec3::Y * CHEST_UP, |c| c + Vec3::Y * ROOF_UP)
}

/// Pose du joueur selon l'arme : tir récent, visée immobile, ou libre (la marche reprend).
fn pose_for(shooting: bool, aiming: bool, speed: f32) -> Pose {
    if shooting {
        Pose::Shoot
    } else if aiming && speed < STILL_BELOW {
        Pose::Aim
    } else {
        Pose::Free
    }
}

/// Entrées et état du joueur lus par `fire_weapon` (regroupés : Bevy limite à 16 paramètres).
#[derive(SystemParam)]
struct Controls<'w, 's> {
    mouse: Res<'w, ButtonInput<MouseButton>>,
    cursor: Single<'w, 's, &'static CursorOptions>,
    mode: Res<'w, State<PlayerMode>>,
    inside: Res<'w, Inside>,
}

/// Sorties de `fire_weapon` : effets, son et messages.
#[derive(SystemParam)]
struct Output<'w, 's> {
    commands: Commands<'w, 's>,
    fx: Option<Res<'w, FxAssets>>,
    assets: Res<'w, AssetServer>,
    settings: Option<Res<'w, AudioSettings>>,
    damage: MessageWriter<'w, Damage>,
    crimes: MessageWriter<'w, CrimeCommitted>,
    shots: MessageWriter<'w, GunShot>,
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
    cam: Single<&Transform, With<Camera3d>>,
    player: Single<(Entity, &Transform, &LinearVelocity), (With<Player>, Without<Camera3d>)>,
    cars: Query<(Entity, &DrivenBy, &Transform), (With<Vehicle>, Without<Player>)>,
    targets: Query<(Entity, &Transform, &Health), (Without<Player>, Without<Camera3d>)>,
    boundaries: Query<Entity, With<Boundary>>,
    mut vehicles: Query<(&mut VehicleHealth, Has<Police>)>,
    spatial: SpatialQuery,
    mut rng: ResMut<GameRng>,
) {
    let Controls {
        mouse,
        cursor,
        mode,
        inside,
    } = ctl;
    let Output {
        commands,
        fx,
        assets,
        settings,
        damage,
        crimes,
        shots,
    } = &mut out;
    let dt = time.delta_secs();
    fire.cooldown = (fire.cooldown - dt).max(0.0);
    fire.shoot_t = (fire.shoot_t - dt).max(0.0);
    let weapon_index = equipped.0.filter(|&i| gear.owns_weapon(i));
    let driving = *mode.get() == PlayerMode::Driving;
    // On peut viser dans un intérieur (braquage, P45) mais pas y tirer.
    let on_foot = *mode.get() == PlayerMode::OnFoot
        && action.pose != Pose::Down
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
    action.aiming = on_foot && locked && mouse.pressed(MouseButton::Right);
    if on_foot {
        action.pose = pose_for(fire.shoot_t > 0.0, action.aiming, player.2.0.xz().length());
    } else if matches!(action.pose, Pose::Aim | Pose::Shoot) {
        action.pose = Pose::Free;
    }
    let trigger = locked
        && inside.0.is_none()
        && (on_foot || driving)
        && if weapon.auto {
            mouse.pressed(MouseButton::Left)
        } else {
            mouse.just_pressed(MouseButton::Left)
        };
    if !trigger || fire.cooldown > 0.0 || gear.ammo[w] == 0 {
        return;
    }
    gear.ammo[w] -= 1;
    fire.cooldown = weapon.interval;
    if on_foot {
        fire.shoot_t = SHOOT_POSE;
    }

    // Point visé : le rayon de la caméra, arrêté par le décor et les voitures (pas la sienne).
    let own_car = cars.iter().find(|(_, d, _)| d.0 == player.0);
    let mut excluded: Vec<Entity> = boundaries.iter().collect();
    excluded.extend(own_car.map(|(e, _, _)| e));
    let filter = SpatialQueryFilter::from_mask([GameLayer::Building, GameLayer::Vehicle])
        .with_excluded_entities(excluded);
    let cam_dir = cam.forward();
    let aim_dist = spatial
        .cast_ray(cam.translation, cam_dir, AIM_RANGE, true, &filter)
        .map_or(AIM_RANGE, |h| h.distance);
    let aim_point = cam.translation + *cam_dir * aim_dist;
    let muzzle = muzzle_point(player.1.translation, own_car.map(|(_, _, t)| t.translation));
    let base = (aim_point - muzzle).normalize_or(*cam_dir);

    let mut hit_ids: Vec<(Entity, Vec3)> = Vec::new();
    let mut hit_cars: Vec<Vec3> = Vec::new();
    let mut tracers = 0;
    for _ in 0..weapon.pellets {
        let d = Vec3::from(rules::spread_dir(
            base.to_array(),
            weapon.spread,
            rng.next_f32(),
            rng.next_f32(),
        ));
        let Ok(dir) = Dir3::new(d) else { continue };
        let wall_hit = spatial.cast_ray(muzzle, dir, weapon.range, true, &filter);
        let wall = wall_hit.map(|h| h.distance);
        let wall_d = wall.unwrap_or(weapon.range);
        let mut best: Option<(Entity, f32, Vec3)> = None;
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
                best = Some((e, t, tf.translation));
            }
        }
        let end = best.map_or(wall_d, |b| b.1);
        let end_point = muzzle + d * end;
        if tracers < MAX_TRACERS {
            tracers += 1;
            spawn_fx(
                commands,
                fx,
                &fx.tracer,
                (muzzle + end_point) / 2.0,
                d,
                Vec3::new(0.03, 0.03, end),
                0.07,
            );
        }
        if let Some((e, _, pos)) = best {
            damage.write(Damage {
                target: e,
                amount: weapon.damage,
                dir: d.xz().normalize_or_zero(),
            });
            if !hit_ids.iter().any(|(h, _)| *h == e) {
                hit_ids.push((e, pos));
            }
            spawn_fx(
                commands,
                fx,
                &fx.blood,
                end_point,
                d,
                Vec3::splat(0.16),
                0.3,
            );
        } else if let Some(hit) = wall_hit {
            // Une balle abîme la voiture touchée (P43) ; sur une voiture de police, c'est un crime.
            if let Ok((mut car, police)) = vehicles.get_mut(hit.entity) {
                car.hp = (car.hp - weapon.damage * rules::CAR_BULLET_FACTOR).max(0.0);
                if police {
                    hit_cars.push(end_point);
                }
            }
            spawn_fx(commands, fx, &fx.dust, end_point, d, Vec3::splat(0.14), 0.3);
        }
    }
    for pos in hit_cars.into_iter().take(1) {
        crimes.write(CrimeCommitted {
            kind: CrimeKind::Assault,
            pos,
            alarm: false,
        });
    }
    shots.write(GunShot { pos: muzzle });
    for (_, pos) in hit_ids {
        crimes.write(CrimeCommitted {
            kind: CrimeKind::Assault,
            pos,
            alarm: false,
        });
    }
    spawn_fx(
        commands,
        fx,
        &fx.flash,
        muzzle + base * 0.6,
        base,
        Vec3::splat(0.2),
        0.05,
    );
    let master = settings.as_ref().map_or(0.8, |s| s.master);
    commands.spawn((
        AudioPlayer::new(assets.load(if w == 2 {
            "sounds/shot_shotgun.ogg"
        } else {
            "sounds/shot_pistol.ogg"
        })),
        PlaybackSettings::DESPAWN
            .with_volume(Volume::Linear(SHOT_VOLUME * master))
            .with_speed(weapon.pitch * (0.95 + 0.1 * rng.next_f32())),
    ));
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
    fn pose_follows_shooting_then_aiming_when_still() {
        assert_eq!(pose_for(true, true, 3.0), Pose::Shoot);
        assert_eq!(pose_for(false, true, 0.0), Pose::Aim);
        assert_eq!(
            pose_for(false, true, 2.0),
            Pose::Free,
            "on marche : jambes libres"
        );
        assert_eq!(pose_for(false, false, 0.0), Pose::Free);
    }

    #[test]
    fn muzzle_is_the_chest_on_foot_and_the_roof_in_a_car() {
        let foot = Vec3::new(1.0, 0.9, 2.0);
        assert_eq!(muzzle_point(foot, None), foot + Vec3::Y * CHEST_UP);
        let car = Vec3::new(5.0, 0.7, 5.0);
        assert_eq!(muzzle_point(foot, Some(car)), car + Vec3::Y * ROOF_UP);
    }
}
