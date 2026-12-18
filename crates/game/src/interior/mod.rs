//! Intérieurs (P38) : une porte marquée sur la façade des commerces, E pour entrer, fondu au
//! noir, puis une pièce générique (boutique ou banque) construite loin de la carte. Ressortir
//! ramène devant la porte. Le niveau de recherche continue d'évoluer à l'intérieur (la police ne
//! peut simplement pas y venir). Maison et garage sont prêts pour P39.
//!
//! Les pièces sont bâties à l'entrée et détruites à la sortie, à `ORIGIN` (6 km de la carte).
//! Le sol n'a pas de collider (terrain plat : Y verrouillé), les murs et les meubles solides si.

pub mod layout;

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::core::{AppState, GameLayer, GameSet, MapData, Player, PlayerMode, Vehicle};
use crate::map::shops::{self, SIGNS};
use crate::player::OrbitCamera;
use layout::{EXIT_RANGE, Kind, Room, room};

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

/// Une porte sur une façade : pied de porte, normale vers la rue, type, nom d'enseigne.
#[derive(Debug, Clone, Copy)]
pub struct Site {
    pub pos: Vec2,
    pub normal: Vec2,
    pub kind: Kind,
    pub label: &'static str,
}

#[derive(Resource, Default)]
struct Doors(Vec<Site>);

/// Où le joueur reviendra en sortant.
#[derive(Debug, Clone, Copy)]
pub struct Presence {
    pub kind: Kind,
    /// Devant la porte, dehors.
    pub return_pos: Vec2,
    /// Direction du regard en ressortant (le dos au mur).
    pub return_dir: Vec2,
}

/// Le joueur est dans un intérieur : `Some` tant qu'il y est. La sauvegarde et la minimap lisent
/// `return_pos` pour ne jamais enregistrer une position hors de la carte.
#[derive(Resource, Default)]
pub struct Inside(pub Option<Presence>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Goal {
    Enter(usize),
    Exit,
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
            .add_systems(OnEnter(AppState::Playing), (build_doors, spawn_ui))
            .add_systems(OnExit(AppState::Playing), leave_all)
            .add_systems(
                Update,
                interact
                    .in_set(GameSet::Input)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (run_transition, show_prompt)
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
        })
        .collect();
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
            MeshMaterial3d(if s.kind == Kind::Bank {
                bank_mat.clone()
            } else {
                shop_mat.clone()
            }),
            at(0.08, 1.05),
        ));
    }
    info!("intérieurs : {} portes", sites.len());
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
            MeshMaterial3d(if s.kind == Kind::Bank {
                bank_mat.clone()
            } else {
                shop_mat.clone()
            }),
            at(0.08, 1.05),
        ));
    }
    info!("intérieurs : {} portes", sites.len());
    commands.insert_resource(Doors(sites));
}

fn spawn_ui(mut commands: Commands) {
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
pub fn bench_room(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    build_room(
        commands,
        meshes,
        materials,
        &room(Kind::Bank),
        accent_of("BANQUE BASTIDE"),
    );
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
/// ou ressortir quand on est près de la porte intérieure.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn interact(
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<State<PlayerMode>>,
    doors: Res<Doors>,
    inside: Res<Inside>,
    mut transition: ResMut<Transition>,
    mut prompt: ResMut<Prompt>,
    player: Query<&Transform, With<Player>>,
    vehicles: Query<&Transform, (With<Vehicle>, Without<Player>)>,
) {
    prompt.0 = None;
    let (Ok(tf), PlayerMode::OnFoot) = (player.single(), mode.get()) else {
        return;
    };
    if transition.goal.is_some() {
        return;
    }
    let me = Vec2::new(tf.translation.x, tf.translation.z);
    let go = keys.just_pressed(KeyCode::KeyE);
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
    prompt.0 = Some(format!("E : entrer · {}", doors.0[i].label));
    if go {
        *transition = Transition {
            goal: Some(Goal::Enter(i)),
            ..default()
        };
    }
}

fn show_prompt(
    prompt: Res<Prompt>,
    mut text: Single<(&mut Text, &mut Visibility), With<PromptText>>,
) {
    match &prompt.0 {
        Some(s) => {
            if text.0.0 != *s {
                text.0.0.clone_from(s);
            }
            text.1.set_if_neq(Visibility::Inherited);
        }
        None => {
            text.1.set_if_neq(Visibility::Hidden);
        }
    }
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
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut cam: ResMut<OrbitCamera>,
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
        let (dest, look): (Vec3, Vec2) = match goal {
            Goal::Enter(i) => {
                let site = doors.0[i];
                let r = room(site.kind);
                build_room(
                    &mut commands,
                    &mut meshes,
                    &mut materials,
                    &r,
                    accent_of(site.label),
                );
                inside.0 = Some(Presence {
                    kind: site.kind,
                    return_pos: site.pos + site.normal * OUT_OF_DOOR,
                    return_dir: site.normal,
                });
                (world_of(r.spawn()), Vec2::NEG_Y)
            }
            Goal::Exit => {
                let Some(p) = inside.0.take() else {
                    transition.goal = None;
                    return;
                };
                commands.despawn_all::<With<InteriorPart>>();
                (Vec3::new(p.return_pos.x, 0.0, p.return_pos.y), p.return_dir)
            }
        };
        let y = player.0.translation.y;
        player.0.translation = dest.with_y(y);
        player.1.0 = dest.with_y(y);
        player.2.0 = Vec3::ZERO;
        cam.yaw = (-look.x).atan2(-look.y);
    }
    let alpha = fade_alpha(transition.t);
    fade.set_if_neq(BackgroundColor(Color::BLACK.with_alpha(alpha)));
    if transition.t >= 2.0 * FADE_SECS {
        *transition = Transition::default();
    }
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
    use super::*;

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
        let bank = accent_of("BANQUE BASTIDE");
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
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .insert_resource(State::new(PlayerMode::OnFoot))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<OrbitCamera>()
            .init_resource::<Inside>()
            .init_resource::<Transition>()
            .init_resource::<Prompt>()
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
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyE);
            keys.clear();
            keys.press(KeyCode::KeyE);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyE);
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
}
