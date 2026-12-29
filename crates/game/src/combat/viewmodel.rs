//! L'arme vue par les yeux du joueur : clic droit porte l'œil à l'optique, le verre rond et son
//! réticule viennent au centre de l'écran ; clic gauche tire, qu'on vise ou non.
//!
//! La caméra se déplace dans `player::orbit_camera` (`OrbitCamera::ads`, de 0 à 1). Ici, on place
//! l'arme devant elle (hanche, visée, recul, rechargement, pas), on dessine le réticule et le
//! viseur au jugé. Le fusil de précision remplit l'écran : sa lunette est une image de l'interface.

use avian3d::prelude::LinearVelocity;
use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;

use super::guns::{Equipped, Fire, GunModel};
use super::model::{
    PartNode, WeaponKind,
    render::{WeaponAnchors, WeaponPartNode},
};
use super::rules::{WEAPONS, Weapon, WeaponMode};
use super::sight::Sight;
use crate::core::{
    AppState, DrivenBy, GameSet, MainCamera, Player, PlayerAction, PlayerMode, Vehicle,
};
use crate::player::OrbitCamera;
use crate::session::estate::Gear;

/// Prise de l'arme tenue à la hanche, dans le repère de la caméra (m).
const HIP: Vec3 = Vec3::new(0.17, -0.17, -0.4);
/// Décalage de l'arme rangée, d'où elle monte quand on la sort (m), et durée (s).
const STOWED: Vec3 = Vec3::new(0.06, -0.32, 0.08);
const DRAW_SECS: f32 = 0.28;
/// Balancement au pas (m) et ses pas par mètre parcouru (rad/m).
const BOB: f32 = 0.009;
const BOB_PER_METRE: f32 = 2.6;
/// L'arme traîne derrière la tête qui tourne : angle maximal (rad) et retour (1/s).
const SWAY_MAX: f32 = 0.055;
const SWAY_RATE: f32 = 9.0;
/// Recul visible : l'arme rentre vers l'épaule (m par rad de recul, borné) et se cabre.
const KICK_BACK: f32 = 0.55;
const KICK_BACK_MAX: f32 = 0.035;
const KICK_UP: f32 = 0.8;
/// Au-delà de cette avancée, le canon est caché et le réticule s'allume.
const IN_THE_LENS: f32 = 0.8;
/// Réticule : épaisseur des fils et rayon du point rouge, en part du rayon du verre.
const WIRE: f32 = 0.0085;
const DOT: f32 = 0.014;
/// Point des optiques sans fils (pistolet, fusil à pompe), plus petites à l'écran.
const LONE_DOT: f32 = 0.045;
/// Viseur au jugé : longueur et épaisseur des traits (px), écart minimal au centre (px).
const TICK_LEN: f32 = 8.0;
const TICK_WIDE: f32 = 2.0;
const TICK_GAP: f32 = 4.0;
/// Croix au repos, et sur une personne à portée (aussi : marqueur d'une touche mortelle).
const TICK_COLOR: Color = Color::srgba(1.0, 1.0, 1.0, 0.8);
pub(super) const ON_TARGET: Color = Color::srgb(1.0, 0.16, 0.12);
/// Lunette de précision : côté de l'image (px) et rayon clair (part de la demi-hauteur).
const SCOPE_PX: usize = 512;
const SCOPE_CLEAR: f32 = 0.9;
const RED_DOT: Color = Color::srgb(1.0, 0.08, 0.05);

/// Le fusil de précision, dans `WEAPONS`.
const SNIPER: usize = 5;

/// État lissé de l'arme en main.
#[derive(Resource, Default)]
struct ViewModel {
    index: Option<usize>,
    /// Arme sortie : 0 rangée, 1 en main.
    drawn: f32,
    /// Œil réellement dans l'optique (0 pendant un rechargement).
    raised: f32,
    sway: Vec2,
    steps: f32,
    look: Vec2,
}

#[derive(Component)]
struct Reticle;
#[derive(Component)]
struct ReticleWire;
#[derive(Component)]
struct ReticleDot;
#[derive(Component)]
struct Crosshair;
/// Trait du viseur au jugé, et sa direction.
#[derive(Component)]
struct Tick(Vec2);
#[derive(Component)]
struct Scope;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<ViewModel>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            (
                no_shadow,
                pose_view_model,
                show_reticle,
                show_scope,
                crosshair,
            )
                .chain()
                .after(super::guns::show_guns)
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

/// Ce qui bouge l'arme à cet instant.
#[derive(Debug, Clone, Copy, Default)]
struct Motion {
    /// 0 à la hanche, 1 devant l'œil.
    raised: f32,
    drawn: f32,
    /// Avancée du rechargement, de 0 à 1.
    reload: Option<f32>,
    kick: f32,
    sway: Vec2,
    steps: f32,
    /// Allure, de 0 (arrêt) à 1 (course).
    pace: f32,
}

/// Montée puis descente douces entre 0 et 1.
fn hump(t: f32) -> f32 {
    let edge = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    edge(t / 0.2) * edge((1.0 - t) / 0.2)
}

/// Place de l'arme devant la caméra. `grip` et `eye` : poignée et œil, dans le repère de l'arme.
fn placement(grip: Vec3, eye: Option<Vec3>, m: Motion) -> Transform {
    let raised = if eye.is_some() { m.raised } else { 0.0 };
    let loose = 1.0 - raised;
    let base = Quat::from_rotation_y(std::f32::consts::PI);
    let reload = m.reload.map_or(0.0, hump);
    // Dans l'optique, l'arme reste collée à l'œil : presque plus de balancement.
    let sway = m.sway * (loose * 0.85 + 0.15);
    let tilt = Quat::from_euler(
        EulerRot::YXZ,
        sway.x + reload * 0.25,
        sway.y + m.kick * KICK_UP * (loose * 0.9 + 0.1) + reload * 0.35,
        reload * 0.55 - loose * raised * 0.5,
    );
    let rotation = tilt * base;
    let hip = HIP - rotation * grip;
    let aimed = eye.map_or(hip, |e| -(rotation * e));
    let bob = Vec3::new(
        m.steps.sin() * BOB,
        -(m.steps * 2.0).sin().abs() * BOB * 0.8,
        0.0,
    ) * m.pace
        * (loose * 0.94 + 0.06);
    let kick = Vec3::Z * (m.kick * KICK_BACK).min(KICK_BACK_MAX) * (loose * 0.4 + 0.6);
    let stow = STOWED * (1.0 - m.drawn) + Vec3::new(-0.03, -0.05, 0.03) * reload;
    Transform {
        translation: hip.lerp(aimed, raised) + bob + kick + stow,
        rotation,
        ..default()
    }
}

/// Les armes de première personne n'ont pas de corps autour : leur ombre flotterait au sol.
fn no_shadow(
    mut commands: Commands,
    parts: Query<(Entity, &ChildOf), Added<WeaponPartNode>>,
    guns: Query<&GunModel>,
) {
    for (part, parent) in &parts {
        if guns.get(parent.parent()).is_ok_and(|g| g.first_person) {
            commands.entity(part).insert(NotShadowCaster);
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
fn pose_view_model(
    time: Res<Time>,
    orbit: Res<OrbitCamera>,
    fire: Res<Fire>,
    equipped: Res<Equipped>,
    action: Res<PlayerAction>,
    player: Single<&LinearVelocity, With<Player>>,
    mut view: ResMut<ViewModel>,
    mut guns: Query<(&GunModel, &WeaponAnchors, &mut Transform, &mut Visibility)>,
    mut parts: Query<(&WeaponPartNode, &ChildOf, &mut Visibility), Without<GunModel>>,
) {
    let dt = time.delta_secs();
    if view.index != equipped.0 {
        view.index = equipped.0;
        view.drawn = 0.0;
    }
    view.drawn = (view.drawn + dt / DRAW_SECS).min(1.0);
    let reload = equipped.0.and_then(|i| fire.reload_progress(i));
    let ads = orbit.ads();
    let eased = ads * ads * (3.0 - 2.0 * ads);
    view.raised = eased * (1.0 - reload.map_or(0.0, hump));

    let look = Vec2::new(orbit.yaw, orbit.pitch);
    let turned = look - view.look;
    view.look = look;
    // Un tour complet ou une téléportation n'est pas un mouvement de tête.
    if turned.length() < 1.0 {
        view.sway -= Vec2::new(turned.x, -turned.y) * 0.35;
    }
    view.sway = (view.sway * (-SWAY_RATE * dt).exp()).clamp_length_max(SWAY_MAX);
    let speed = player.0.xz().length();
    view.steps = (view.steps + speed * BOB_PER_METRE * dt) % std::f32::consts::TAU;

    let motion = Motion {
        raised: view.raised,
        drawn: view.drawn,
        reload,
        kick: fire.kick,
        sway: view.sway,
        steps: view.steps,
        pace: (speed / 5.0).min(1.0),
    };
    let in_scope = view.raised > IN_THE_LENS && equipped.0 == Some(SNIPER);
    for (gun, anchors, mut transform, mut visible) in &mut guns {
        if !gun.first_person || equipped.0 != Some(gun.index) {
            continue;
        }
        let points = &anchors.0;
        *transform = placement(
            Vec3::from(points.right_grip),
            points.eye.map(Vec3::from),
            motion,
        );
        if in_scope {
            visible.set_if_neq(Visibility::Hidden);
        }
    }
    let clear = view.raised > IN_THE_LENS && action.aiming;
    for (part, parent, mut visible) in &mut parts {
        if !matches!(
            part.0,
            PartNode::Barrel | PartNode::FrontSight | PartNode::RearSight
        ) {
            continue;
        }
        let mine = guns
            .get(parent.parent())
            .is_ok_and(|(gun, ..)| gun.first_person && equipped.0 == Some(gun.index));
        visible.set_if_neq(if mine && clear {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

/// Verre légèrement bleuté, assombri au bord comme celui d'une vraie lunette.
fn lens_image() -> Image {
    disc_image(128, |r| {
        let edge = ((r - 0.72) / 0.28).clamp(0.0, 1.0);
        let alpha = if r > 1.0 {
            0.0
        } else {
            0.05 + edge * edge * 0.5
        };
        let light = 1.0 - edge;
        [110.0 * light, 150.0 * light, 165.0 * light, alpha * 255.0]
    })
}

/// Masque de la lunette de précision : noir autour d'un disque clair.
fn scope_image() -> Image {
    disc_image(SCOPE_PX, |r| {
        let shade = ((r - SCOPE_CLEAR * 0.86) / (SCOPE_CLEAR * 0.14)).clamp(0.0, 1.0);
        let alpha = if r >= SCOPE_CLEAR {
            1.0
        } else {
            shade * shade * 0.75
        };
        [0.0, 0.0, 0.0, alpha * 255.0]
    })
}

/// Image carrée dont la couleur ne dépend que de la distance au centre (1 au bord).
fn disc_image(side: usize, color: impl Fn(f32) -> [f32; 4]) -> Image {
    let mut data = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let at = |i: usize| (i as f32 + 0.5) / side as f32 * 2.0 - 1.0;
            data.extend(color(at(x).hypot(at(y))).map(|c| c as u8));
        }
    }
    Image::new(
        Extent3d {
            width: side as u32,
            height: side as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn setup(
    mut commands: Commands,
    camera: Single<Entity, MainCamera>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut view: ResMut<ViewModel>,
) {
    *view = ViewModel::default();
    let mut unlit = |base_color: Color| {
        materials.add(StandardMaterial {
            base_color,
            unlit: true,
            fog_enabled: false,
            ..default()
        })
    };
    let black = unlit(Color::srgb(0.01, 0.01, 0.012));
    let red = unlit(RED_DOT);
    let glass = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(lens_image())),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        fog_enabled: false,
        ..default()
    });
    // Un fil de chaque côté du centre : le point rouge reste dégagé.
    let wire = meshes.add(Rectangle::new(0.94, 1.0));
    let reticle = commands
        .spawn((
            Name::new("Réticule"),
            Reticle,
            DespawnOnExit(AppState::Playing),
            Transform::default(),
            Visibility::Hidden,
            ChildOf(*camera),
        ))
        .id();
    for quarter in 0..4 {
        let turn = Quat::from_rotation_z(quarter as f32 * std::f32::consts::FRAC_PI_2);
        commands.spawn((
            ReticleWire,
            Mesh3d(wire.clone()),
            MeshMaterial3d(black.clone()),
            NotShadowCaster,
            Transform {
                translation: turn * Vec3::X * 0.52,
                rotation: turn,
                scale: Vec3::new(1.0, WIRE * 2.0, 1.0),
            },
            ChildOf(reticle),
        ));
    }
    commands.spawn((
        ReticleDot,
        Mesh3d(meshes.add(Circle::new(1.0))),
        MeshMaterial3d(red),
        NotShadowCaster,
        Transform::from_xyz(0.0, 0.0, 0.01),
        ChildOf(reticle),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Rectangle::new(2.1, 2.1))),
        MeshMaterial3d(glass),
        NotShadowCaster,
        Transform::from_xyz(0.0, 0.0, 0.03),
        ChildOf(reticle),
    ));

    commands
        .spawn((
            Name::new("Viseur"),
            Crosshair,
            DespawnOnExit(AppState::Playing),
            GlobalZIndex(20),
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: percent(50),
                ..default()
            },
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            for dir in [Vec2::ZERO, Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
                let (width, height) = tick_size(dir);
                parent.spawn((
                    Tick(dir),
                    Node {
                        position_type: PositionType::Absolute,
                        width: px(width),
                        height: px(height),
                        ..default()
                    },
                    BackgroundColor(TICK_COLOR),
                ));
            }
        });

    let black = Color::BLACK;
    let line = |left: Val, top: Val, width: Val, height: Val, color: Color| {
        (
            Node {
                position_type: PositionType::Absolute,
                left,
                top,
                width,
                height,
                ..default()
            },
            BackgroundColor(color),
        )
    };
    commands.spawn((
        Name::new("Lunette de précision"),
        Scope,
        DespawnOnExit(AppState::Playing),
        // Sous le reste de l'interface : la mini-carte et les munitions restent lisibles.
        GlobalZIndex(-1),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Visibility::Hidden,
        children![
            (
                Node {
                    flex_grow: 1.0,
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(black),
            ),
            (
                Node {
                    height: percent(100),
                    aspect_ratio: Some(1.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ImageNode::new(images.add(scope_image())),
                children![
                    // Fils fins au centre, épais vers le bord.
                    line(percent(5), percent(50), percent(90), px(1), black),
                    line(percent(50), percent(5), px(1), percent(90), black),
                    line(percent(5), percent(49.7), percent(24), percent(0.6), black),
                    line(percent(71), percent(49.7), percent(24), percent(0.6), black),
                    line(percent(49.7), percent(71), percent(0.6), percent(24), black),
                    // Repères de chute de la balle.
                    line(percent(49), percent(55), percent(2), px(1), black),
                    line(percent(49), percent(60), percent(2), px(1), black),
                    line(percent(49), percent(65), percent(2), px(1), black),
                    line(
                        percent(49.8),
                        percent(49.8),
                        percent(0.4),
                        percent(0.4),
                        RED_DOT
                    ),
                ],
            ),
            (
                Node {
                    flex_grow: 1.0,
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(black),
            ),
        ],
    ));
}

/// Réticule de l'optique tenue : au centre exact de l'écran, là où part la balle, même quand
/// l'arme bouge (comme un vrai point rouge).
#[allow(clippy::type_complexity)] // système Bevy : requêtes filtrées
fn show_reticle(
    view: Res<ViewModel>,
    orbit: Res<OrbitCamera>,
    equipped: Res<Equipped>,
    guns: Query<(&GunModel, &WeaponAnchors)>,
    mut reticle: Single<(&mut Transform, &mut Visibility), With<Reticle>>,
    mut wires: Query<&mut Visibility, (With<ReticleWire>, Without<Reticle>)>,
    mut dot: Single<&mut Transform, (With<ReticleDot>, Without<Reticle>)>,
) {
    let optic = equipped
        .0
        .filter(|&i| i != SNIPER && orbit.is_first_person() && view.raised > IN_THE_LENS)
        .and_then(|i| {
            guns.iter()
                .find(|(g, _)| g.first_person && g.index == i)
                .and_then(|(_, a)| Some((i, a.0.optic?, a.0.eye?)))
        });
    let (place, visible) = &mut *reticle;
    let Some((index, optic, eye)) = optic else {
        visible.set_if_neq(Visibility::Hidden);
        return;
    };
    visible.set_if_neq(Visibility::Inherited);
    // Dans le tube, un peu après la lèvre arrière.
    let deep = optic.radius * 0.35;
    let distance = optic.lens[2] - eye[2] + deep;
    let radius = optic.radius * 1.05;
    let want = Transform::from_xyz(0.0, 0.0, -distance).with_scale(Vec3::splat(radius));
    place.set_if_neq(want);
    let wired = !matches!(
        WeaponKind::PLAYER_WEAPONS[index],
        WeaponKind::Pistol | WeaponKind::Shotgun
    );
    for mut wire in &mut wires {
        wire.set_if_neq(if wired {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let size = if wired { DOT } else { LONE_DOT };
    dot.set_if_neq(Transform::from_xyz(0.0, 0.0, 0.01).with_scale(Vec3::splat(size)));
}

fn show_scope(
    view: Res<ViewModel>,
    equipped: Res<Equipped>,
    orbit: Res<OrbitCamera>,
    mut scope: Single<&mut Visibility, With<Scope>>,
) {
    let on = equipped.0 == Some(SNIPER) && orbit.is_first_person() && view.raised > IN_THE_LENS;
    scope.set_if_neq(if on {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
}

/// Largeur et hauteur d'un trait du viseur (px) ; le point central est carré.
fn tick_size(dir: Vec2) -> (f32, f32) {
    match (dir.x != 0.0, dir.y != 0.0) {
        (true, _) => (TICK_LEN, TICK_WIDE),
        (_, true) => (TICK_WIDE, TICK_LEN),
        _ => (TICK_WIDE, TICK_WIDE),
    }
}

/// Écart des traits au centre (px) : la dispersion de l'arme, vue à l'écran.
fn tick_gap(spread: f32, fov: f32, height: f32) -> f32 {
    (TICK_GAP + spread.tan() / (fov * 0.5).tan() * height * 0.5).round()
}

/// Viseur au jugé : quatre traits qui s'écartent avec la dispersion. Il laisse la place au
/// réticule quand l'œil est dans l'optique.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
fn crosshair(
    equipped: Res<Equipped>,
    gear: Res<Gear>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    orbit: Res<OrbitCamera>,
    fire: Res<Fire>,
    sight: Res<Sight>,
    window: Single<&Window, With<PrimaryWindow>>,
    scale: Res<UiScale>,
    projection: Single<&Projection, MainCamera>,
    player: Single<&LinearVelocity, With<Player>>,
    // On ne tire à la main que d'une voiture : ni d'un bateau, ni d'un avion, ni d'un char.
    cars: Query<
        (),
        (
            With<DrivenBy>,
            With<Vehicle>,
            Without<crate::airfield::Tank>,
        ),
    >,
    mut cross: Single<&mut Visibility, With<Crosshair>>,
    mut ticks: Query<(&Tick, &mut Node, &mut BackgroundColor)>,
) {
    let on_foot = *mode.get() == PlayerMode::OnFoot;
    let weapon: Option<&Weapon> = equipped
        .0
        .filter(|&i| gear.owns_weapon(i))
        .map(|i| &WEAPONS[i])
        .filter(|w| w.mode != WeaponMode::Melee && !action.pose.incapacitated());
    let shown = if on_foot {
        orbit.ads() < 0.4
    } else {
        !cars.is_empty()
    };
    let Some(weapon) = weapon.filter(|_| shown) else {
        cross.set_if_neq(Visibility::Hidden);
        return;
    };
    cross.set_if_neq(Visibility::Inherited);
    let fov = match &**projection {
        Projection::Perspective(p) => p.fov,
        _ => 1.0,
    };
    let speed = if on_foot { player.0.xz().length() } else { 0.0 };
    let spread = weapon.spread_now(sight.from_car, speed) + fire.kick * 0.25;
    let gap = tick_gap(spread, fov, window.height() / scale.0.max(0.1));
    let color = if sight.on_target {
        ON_TARGET
    } else {
        TICK_COLOR
    };
    for (tick, mut node, mut paint) in &mut ticks {
        paint.set_if_neq(BackgroundColor(color));
        let (width, height) = tick_size(tick.0);
        let center = tick.0 * (gap + TICK_LEN / 2.0);
        let (left, top) = (px(center.x - width / 2.0), px(center.y - height / 2.0));
        if node.left != left || node.top != top {
            node.left = left;
            node.top = top;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::model::build_weapon;

    fn ready() -> Motion {
        Motion {
            drawn: 1.0,
            ..default()
        }
    }

    /// L'œil est exactement sur l'axe du verre : le réticule tombe au centre de l'écran.
    #[test]
    fn aiming_puts_the_lens_in_the_middle_of_the_screen() {
        for kind in WeaponKind::PLAYER_WEAPONS {
            let points = build_weapon(kind).points;
            let (Some(eye), Some(optic)) = (points.eye, points.optic) else {
                continue;
            };
            let aimed = Motion {
                raised: 1.0,
                ..ready()
            };
            let place = placement(Vec3::ZERO, Some(Vec3::from(eye)), aimed);
            let lens = place.transform_point(Vec3::from(optic.lens));
            assert!(
                lens.x.abs() < 1e-4 && lens.y.abs() < 1e-4,
                "{kind:?} {lens}"
            );
            assert!(lens.z < -0.1, "{kind:?} : devant le plan proche");
            let muzzle = Vec3::from(points.muzzle.expect("bouche"));
            let ahead = place.transform_point(muzzle) - lens;
            assert!(ahead.z < 0.0, "{kind:?} : le canon pointe devant");
        }
    }

    #[test]
    fn at_the_hip_the_weapon_sits_low_on_the_right() {
        let place = placement(Vec3::ZERO, None, ready());
        assert!(place.translation.abs_diff_eq(HIP, 1e-5));
        let stowed = placement(Vec3::ZERO, None, Motion::default());
        assert!(stowed.translation.y < HIP.y - 0.2);
    }

    #[test]
    fn recoil_pushes_back_and_up() {
        let still = placement(Vec3::ZERO, None, ready());
        let kicked = placement(
            Vec3::ZERO,
            None,
            Motion {
                kick: 0.1,
                ..ready()
            },
        );
        let forward = |t: &Transform| t.rotation * Vec3::Z; // le canon est vers +Z du modèle
        assert!(kicked.translation.z > still.translation.z);
        assert!(forward(&kicked).y > forward(&still).y);
    }

    #[test]
    fn a_wider_spread_opens_the_crosshair() {
        let fov = 58f32.to_radians();
        assert_eq!(tick_gap(0.0, fov, 1080.0), TICK_GAP);
        assert!(tick_gap(0.09, fov, 1080.0) > tick_gap(0.02, fov, 1080.0) + 40.0);
    }
}
