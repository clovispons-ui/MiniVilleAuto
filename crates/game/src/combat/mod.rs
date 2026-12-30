//! Corps à corps, santé et mort du joueur (P41).
//!
//! F ou clic gauche : coup de poing (droit puis gauche). X : coup de pied. H : trousse de soins,
//! J : un vivre. Frapper un piéton est un crime (`CrimeKind::Assault`). À 0 PV : le joueur
//! tombe, bandeau « HORS SERVICE », fondu au noir, réapparition à l'hôpital avec des frais.
//! Les dégâts qui touchent le joueur viennent des chocs de voiture (conducteur) et des voitures
//! lancées sur lui à pied.

pub(crate) mod ground;
pub(crate) mod guns;
mod holes;
pub mod model;
pub(crate) mod particles;
pub mod rules;
pub(crate) mod sight;
mod viewmodel;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};

use crate::airfield::Aircraft;
use crate::boat::Boat;
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, DrivenBy, GameLayer, GameSet, Health, MapData,
    Money, Pause, Player, PlayerAction, PlayerBusted, PlayerMode, Police, Pose, Vehicle,
    VehicleCrash, VehicleInput, WantedLevel,
};
use crate::input::Action;
use crate::interior::Inside;
use crate::interior::shop::ShopMenu;
use crate::npc::rules::struck;
use crate::player::{Cutscene, HEIGHT, OrbitCamera, VehicleTransition};
use crate::session::estate::Gear;
use rules::{Blow, KICK, MEDKIT_HEAL, PLAYER_HP, PUNCH, SNACK_HEAL};

/// Place prise par le joueur à pied autour de son centre, pour savoir si une voiture le percute (m).
const CAR_HIT_MARGIN: f32 = 0.5;
/// … et à moins de cette différence de hauteur (m).
const CAR_HIT_LEVEL: f32 = 2.5;

/// Coup en cours : lequel, depuis combien de temps, déjà touché ou pas.
#[derive(Resource, Default, Debug)]
struct Swing {
    blow: Option<Blow>,
    t: f32,
    hit_done: bool,
    /// Dernier poing donné : le suivant est de l'autre main.
    left_last: bool,
}

/// Mort en cours : secondes depuis la chute (`None` : en vie).
#[derive(Resource, Default, Debug)]
struct Death(Option<f32>);

#[derive(Resource, Default)]
pub(crate) struct LifeCinematic(pub rules::LifeSequence);

#[derive(Component)]
struct DeathBanner;
#[derive(Component)]
struct DeathFade;

/// Un coup de feu (joueur ou police) à `pos` : les piétons proches s'enfuient.
#[derive(Message, Debug, Clone, Copy)]
pub struct GunShot {
    pub pos: Vec3,
}

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        guns::plugin(app);
        holes::plugin(app);
        viewmodel::plugin(app);
        sight::plugin(app);
        particles::plugin(app);
        app.add_message::<GunShot>()
            .init_resource::<Swing>()
            .init_resource::<Death>()
            .init_resource::<LifeCinematic>()
            .add_systems(OnEnter(AppState::Playing), (reset, spawn_death_ui))
            .add_systems(
                Update,
                update_life_cinematic
                    .in_set(GameSet::Ui)
                    .run_if(in_state(Pause::Running)),
            )
            .add_systems(
                Update,
                (give_health, start_swing, use_items)
                    .chain()
                    .in_set(GameSet::Input)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                (
                    run_swing,
                    player_damage,
                    car_hits_player,
                    check_death,
                    run_death,
                )
                    .chain()
                    .in_set(GameSet::Simulation)
                    .run_if(in_state(AppState::Playing)),
            );
    }
}

fn reset(
    mut swing: ResMut<Swing>,
    mut death: ResMut<Death>,
    mut cinematic: ResMut<LifeCinematic>,
    mut action: ResMut<PlayerAction>,
    mut virtual_time: ResMut<Time<Virtual>>,
    mut health: Query<&mut Health, With<Player>>,
) {
    *swing = Swing::default();
    *death = Death::default();
    *cinematic = LifeCinematic::default();
    *action = PlayerAction::default();
    virtual_time.set_relative_speed(1.0);
    for mut h in &mut health {
        *h = Health::full(PLAYER_HP);
    }
}

/// Seul système qui règle la vitesse du temps pendant la partie : ralenti de la mort et de
/// l'arrestation, sinon celui de la roue des armes.
fn update_life_cinematic(
    time: Res<Time<Real>>,
    mut cinematic: ResMut<LifeCinematic>,
    mut virtual_time: ResMut<Time<Virtual>>,
    mut action: ResMut<PlayerAction>,
    mut busted: MessageReader<PlayerBusted>,
    wheel: Res<guns::WeaponWheel>,
) {
    cinematic.0.advance(time.delta_secs());
    virtual_time.set_relative_speed(if cinematic.0.outcome().is_some() {
        cinematic.0.time_scale()
    } else if wheel.open {
        rules::WHEEL_SLOWDOWN
    } else {
        1.0
    });
    let busted_now = busted.read().count() > 0;
    if cinematic.0.outcome() == Some(rules::LifeOutcome::Arrest) && !busted_now {
        action.pose = Pose::Cuffed;
    } else if busted_now {
        action.pose = Pose::Free;
    }
}

fn spawn_death_ui(mut commands: Commands) {
    commands.spawn((
        Name::new("Fondu de la mort"),
        DeathFade,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(40),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::NONE),
        children![(
            DeathBanner,
            Text::new("HORS SERVICE"),
            TextFont {
                font_size: FontSize::Px(72.0),
                ..default()
            },
            TextColor(Color::srgb(0.9, 0.12, 0.12)),
            Visibility::Hidden,
        )],
    ));
}

/// Le joueur apparaît sans `Health` (créé dans `player`) : on la lui donne.
fn give_health(mut commands: Commands, player: Query<Entity, (With<Player>, Without<Health>)>) {
    for e in &player {
        commands.entity(e).insert(Health::full(PLAYER_HP));
    }
}

/// Le joueur achète, force une voiture, ou regarde une scène : ses touches ne frappent pas et ne tirent pas.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct HandsBusy<'w> {
    shop: Option<Res<'w, ShopMenu>>,
    scene: Option<Res<'w, Cutscene>>,
    boarding: Option<Res<'w, VehicleTransition>>,
    trunk: Option<Res<'w, crate::player::trunk::Trunk>>,
    fishing: Option<Res<'w, crate::player::fishing::Fishing>>,
}

impl HandsBusy<'_> {
    pub fn yes(&self) -> bool {
        self.shop
            .as_ref()
            .is_some_and(|s| s.open.is_some() || s.just_closed)
            || self.scene.as_ref().is_some_and(|s| s.freezes())
            // Le coup qui casse la vitre d'une voiture (`player::breakin`) ne tire pas aussi.
            || self.boarding.as_ref().is_some_and(|t| t.running())
            || self.trunk.as_ref().is_some_and(|t| t.open())
            || self.fishing.as_ref().is_some_and(|f| f.active())
    }
}

/// Avant de frapper : à pied, vivant, curseur capturé pour le clic.
fn start_swing(
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    cursor: Single<&CursorOptions>,
    equipped: Res<guns::Equipped>,
    busy: HandsBusy,
    mut swing: ResMut<Swing>,
    mut action: ResMut<PlayerAction>,
) {
    if *mode.get() != PlayerMode::OnFoot
        || swing.blow.is_some()
        || action.pose.incapacitated()
        || busy.yes()
    {
        return;
    }
    // Avec une arme en main, le clic gauche tire (voir `guns`) : on frappe à la touche F.
    let click = keys.just_pressed(Action::Fire)
        && cursor.grab_mode == CursorGrabMode::Locked
        && equipped.0.is_none();
    let (blow, pose) = if keys.just_pressed(Action::Kick) {
        (KICK, Pose::Kick)
    } else if keys.just_pressed(Action::Melee) || click {
        let left = rules::next_punch(swing.left_last);
        swing.left_last = left;
        (
            PUNCH,
            if left {
                Pose::PunchLeft
            } else {
                Pose::PunchRight
            },
        )
    } else {
        return;
    };
    swing.blow = Some(blow);
    swing.t = 0.0;
    swing.hit_done = false;
    action.pose = pose;
}

/// H : trousse de soins ; J : un vivre. Seulement à pied, vivant et blessé.
fn use_items(
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    mut gear: ResMut<Gear>,
    mut health: Single<&mut Health, With<Player>>,
) {
    if *mode.get() != PlayerMode::OnFoot || action.pose.incapacitated() || health.hp >= health.max {
        return;
    }
    if keys.just_pressed(Action::Medkit) && gear.medkits > 0 {
        gear.medkits -= 1;
        health.hp = rules::healed(health.hp, health.max, MEDKIT_HEAL);
    } else if keys.just_pressed(Action::Snack) && gear.snacks > 0 {
        gear.snacks -= 1;
        health.hp = rules::healed(health.hp, health.max, SNACK_HEAL);
    }
}

/// Un coup ne traverse ni un plancher ni un mur. `me` : le milieu du joueur ; `feet` : les pieds
/// de sa cible.
fn within_arms(spatial: &SpatialQuery, me: Vec3, feet: Vec3) -> bool {
    if (feet.y - (me.y - HEIGHT / 2.0)).abs() > SAME_FLOOR {
        return false;
    }
    let (from, to) = (me + Vec3::Y * 0.4, feet + Vec3::Y * 1.3);
    let Ok((dir, far)) = Dir3::new_and_length(to - from) else {
        return true;
    };
    let walls = SpatialQueryFilter::from_mask(GameLayer::Building);
    spatial.cast_ray(from, dir, far, true, &walls).is_none()
}

/// Écart de hauteur (m) des pieds au-delà duquel on n'est plus au même étage.
const SAME_FLOOR: f32 = 1.2;

/// Avance le coup ; à l'instant d'impact, touche tout ce qui est dans le cône devant le joueur.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run_swing(
    time: Res<Time>,
    cam: Res<OrbitCamera>,
    mut swing: ResMut<Swing>,
    mut action: ResMut<PlayerAction>,
    player: Single<&Transform, With<Player>>,
    targets: Query<(Entity, &Transform, &Health), Without<Player>>,
    spatial: SpatialQuery,
    mut damage: MessageWriter<Damage>,
    mut crimes: MessageWriter<CrimeCommitted>,
    inside: Res<Inside>,
    brawlers: Query<(), With<crate::npc::chat::Brawler>>,
) {
    let Some(blow) = swing.blow else { return };
    swing.t += time.delta_secs();
    if !swing.hit_done && swing.t >= blow.impact_at {
        swing.hit_done = true;
        let forward = [-cam.yaw.sin(), -cam.yaw.cos()];
        let from = [player.translation.x, player.translation.z];
        for (target, tf, health) in &targets {
            let at = [tf.translation.x, tf.translation.z];
            if health.hp > 0.0
                && rules::in_reach(from, forward, at, &blow)
                && within_arms(&spatial, player.translation, tf.translation)
            {
                damage.write(Damage {
                    target,
                    amount: blow.damage,
                    dir: Vec2::from(forward),
                });
                if brawlers.contains(target) {
                    continue; // il se bat aussi : ce n'est pas une agression
                }
                crimes.write(CrimeCommitted {
                    kind: CrimeKind::Assault,
                    pos: inside.street(tf.translation),
                    alarm: false,
                });
            }
        }
    }
    if swing.t >= blow.cooldown {
        swing.blow = None;
        if !action.pose.incapacitated() {
            action.pose = Pose::Free;
        }
    }
}

/// Dégâts reçus par le joueur (messages `Damage`), sauf une fois mort ou menotté.
fn player_damage(
    mut hits: MessageReader<Damage>,
    cinematic: Res<LifeCinematic>,
    mut health: Single<(Entity, &mut Health), With<Player>>,
) {
    for hit in hits.read() {
        if hit.target == health.0 && cinematic.0.outcome().is_none() {
            health.1.hp = rules::after_hit(health.1.hp, hit.amount);
        }
    }
}

/// Chocs de voiture : le conducteur est blessé ; à pied, une voiture lancée blesse le joueur.
#[allow(clippy::type_complexity)] // requête filtrée de Bevy
fn car_hits_player(
    time: Res<Time>,
    mode: Res<State<PlayerMode>>,
    mut crashes: MessageReader<VehicleCrash>,
    player: Single<(Entity, &Transform), With<Player>>,
    cars: Query<
        (
            &Transform,
            &LinearVelocity,
            Option<&Collider>,
            Has<DrivenBy>,
        ),
        Or<(With<Vehicle>, With<Police>)>,
    >,
    mut damage: MessageWriter<Damage>,
    mut cooldown: Local<f32>,
) {
    *cooldown = (*cooldown - time.delta_secs()).max(0.0);
    for crash in crashes.read() {
        if *mode.get() == PlayerMode::Driving {
            let amount = rules::crash_damage(crash.dv);
            if amount > 0.0 {
                damage.write(Damage {
                    target: player.0,
                    amount,
                    dir: Vec2::ZERO,
                });
            }
        }
    }
    if *mode.get() != PlayerMode::OnFoot || *cooldown > 0.0 {
        return;
    }
    let me = player.1.translation.xz();
    for (tf, vel, body, driven) in &cars {
        let speed = vel.0.xz().length();
        // Le vrai rectangle de la voiture : son centre reste à plus de 2 m quand elle percute.
        let half = body.map_or(Vec3::new(0.9, 0.7, 2.2), |b| {
            b.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0).size() / 2.0
        });
        let fwd = tf.forward().xz().normalize_or(Vec2::NEG_Y);
        // Sous un parachute, sur un toit, ou à la nage sous le pont où passe la voiture.
        let level = (player.1.translation.y - tf.translation.y).abs() < CAR_HIT_LEVEL;
        let touched = level && struck(tf.translation.xz(), fwd, half.z, half.x, me, CAR_HIT_MARGIN);
        if !driven && touched {
            let amount = rules::car_hit_damage(speed);
            if amount > 0.0 {
                damage.write(Damage {
                    target: player.0,
                    amount,
                    dir: vel.0.xz().normalize_or_zero(),
                });
                *cooldown = 1.0;
                break;
            }
        }
    }
}

/// 0 PV : le joueur tombe. S'il conduisait, il est éjecté à la place de la voiture.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
fn check_death(
    mut commands: Commands,
    mut death: ResMut<Death>,
    mut cinematic: ResMut<LifeCinematic>,
    mut action: ResMut<PlayerAction>,
    mut swing: ResMut<Swing>,
    mut mode: ResMut<NextState<PlayerMode>>,
    mut player: Single<(Entity, &Health, &mut Transform, &mut Position), With<Player>>,
    cars: Query<
        (
            Entity,
            &DrivenBy,
            &Transform,
            Has<VehicleInput>,
            Has<Aircraft>,
        ),
        (
            Or<(With<Vehicle>, With<Aircraft>, With<Boat>)>,
            Without<Player>,
        ),
    >,
) {
    if death.0.is_some() || player.1.hp > 0.0 {
        return;
    }
    death.0 = Some(0.0);
    cinematic.0.start(rules::LifeOutcome::Death);
    swing.blow = None;
    action.pose = Pose::Down;
    if let Some((car, _, tf, on_wheels, flies)) = cars.iter().find(|(_, d, ..)| d.0 == player.0) {
        // Aux commandes d'un appareil, il est là où est l'appareil, pas là où il a embarqué.
        let y = if flies {
            tf.translation.y.max(HEIGHT / 2.0)
        } else {
            player.2.translation.y
        };
        let pos = tf.translation.with_y(y);
        commands.entity(car).remove::<DrivenBy>();
        if on_wheels {
            // Sans conducteur, la voiture garderait sinon le pied au plancher.
            commands.entity(car).insert(VehicleInput::default());
        }
        player.2.translation = pos;
        player.3.0 = pos;
        commands
            .entity(player.0)
            .remove::<RigidBodyDisabled>()
            .insert((Visibility::Inherited, LinearVelocity::ZERO));
        mode.set(PlayerMode::OnFoot);
    }
}

/// Chronologie de la mort : bandeau, fondu, réapparition à l'hôpital (frais, étoiles effacées).
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run_death(
    time: Res<Time<Real>>,
    map: Res<MapData>,
    mut death: ResMut<Death>,
    mut action: ResMut<PlayerAction>,
    mut money: ResMut<Money>,
    mut wanted: ResMut<WantedLevel>,
    mut player: Single<
        (
            &mut Health,
            &mut Transform,
            &mut Position,
            &mut LinearVelocity,
        ),
        With<Player>,
    >,
    mut fade: Single<&mut BackgroundColor, With<DeathFade>>,
    mut banner: Single<&mut Visibility, With<DeathBanner>>,
) {
    let Some(t) = death.0 else {
        fade.set_if_neq(BackgroundColor(Color::NONE));
        banner.set_if_neq(Visibility::Hidden);
        return;
    };
    let t = t + time.delta_secs();
    banner.set_if_neq(if t >= rules::LIFE_INTRO_SECS {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    player.3.0 = Vec3::ZERO;
    if t >= rules::LIFE_SEQUENCE_SECS && player.0.hp <= 0.0 {
        let [x, z] = map.hospital;
        // Mort sur un toit ou dans la rivière : l'hôpital, lui, est au niveau de la rue.
        let y = HEIGHT / 2.0;
        player.1.translation = Vec3::new(x, y, z);
        player.2.0 = Vec3::new(x, y, z);
        *player.0 = Health::full(PLAYER_HP);
        money.0 -= rules::hospital_fee(money.0);
        *wanted = WantedLevel::default();
    }
    let alpha = ((t - rules::LIFE_RESPAWN_AT) / rules::LIFE_RESPAWN_SECS).clamp(0.0, 1.0);
    fade.set_if_neq(BackgroundColor(Color::BLACK.with_alpha(alpha)));
    if t >= rules::LIFE_SEQUENCE_SECS {
        action.pose = Pose::Free;
    }
    death.0 = (t < rules::LIFE_SEQUENCE_SECS).then_some(t);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sans `Health`, le joueur en reçoit une pleine ; 0 PV lance la mort, puis la réapparition
    /// à l'hôpital rend toute la vie, prélève les frais et efface les étoiles.
    #[test]
    fn dying_respawns_at_the_hospital_with_a_fee() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        let map = {
            let path = crate::city::map_file();
            let text = std::fs::read_to_string(path).expect("map présente");
            MapData(serde_json::from_str(&text).expect("map lisible"))
        };
        let hospital = map.hospital;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .insert_resource(map)
            .insert_resource(State::new(PlayerMode::OnFoot))
            .init_resource::<NextState<PlayerMode>>()
            .init_resource::<Swing>()
            .init_resource::<Death>()
            .init_resource::<LifeCinematic>()
            .init_resource::<PlayerAction>()
            .insert_resource(Money(1000))
            .insert_resource(WantedLevel {
                stars: 2,
                ..default()
            })
            .add_systems(Update, (give_health, check_death, run_death).chain());
        let player = app
            .world_mut()
            .spawn((
                Player,
                Transform::from_xyz(5.0, 0.9, 5.0),
                Position(Vec3::new(5.0, 0.9, 5.0)),
                LinearVelocity::ZERO,
            ))
            .id();
        app.world_mut().spawn((
            DeathFade,
            BackgroundColor(Color::NONE),
            children![(DeathBanner, Visibility::Hidden)],
        ));
        app.update();
        assert_eq!(
            app.world().get::<Health>(player).map(|h| h.hp),
            Some(PLAYER_HP)
        );
        app.world_mut().get_mut::<Health>(player).expect("pv").hp = 0.0;
        app.update();
        assert_eq!(app.world().resource::<PlayerAction>().pose, Pose::Down);
        assert!(app.world().resource::<Death>().0.is_some());
        for _ in 0..135 {
            app.update();
        }
        let tf = app.world().get::<Transform>(player).expect("tf");
        assert_eq!(
            (tf.translation.x, tf.translation.z),
            (hospital[0], hospital[1])
        );
        assert_eq!(
            app.world().get::<Health>(player).map(|h| h.hp),
            Some(PLAYER_HP)
        );
        assert_eq!(app.world().resource::<Money>().0, 800, "un cinquième");
        assert_eq!(app.world().resource::<WantedLevel>().stars, 0);
        assert_eq!(app.world().resource::<PlayerAction>().pose, Pose::Free);
        assert!(app.world().resource::<Death>().0.is_none(), "fini");
    }

    /// Un poing touche ce qui est devant (cible à 1,2 m dans l'axe de la caméra), pas ce qui est
    /// derrière, et chaque coup touché est une agression.
    #[test]
    fn a_punch_hits_in_front_only_and_is_a_crime() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        // Avec la physique : un mur arrêterait le coup.
        let mut app = crate::vehicle::headless_app();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .init_resource::<OrbitCamera>() // lacet 0 : regarde vers -Z
        .init_resource::<Inside>()
        .init_resource::<Swing>()
        .init_resource::<PlayerAction>()
        .add_message::<Damage>()
        .add_message::<CrimeCommitted>()
        .add_systems(Update, run_swing);
        app.finish();
        app.world_mut()
            .spawn((Player, Transform::from_xyz(0.0, 0.9, 0.0)));
        let front = app
            .world_mut()
            .spawn((Transform::from_xyz(0.0, 0.0, -1.2), Health::full(30.0)))
            .id();
        app.world_mut()
            .spawn((Transform::from_xyz(0.0, 0.0, 1.2), Health::full(30.0)));
        {
            let mut swing = app.world_mut().resource_mut::<Swing>();
            swing.blow = Some(PUNCH);
        }
        app.world_mut().resource_mut::<PlayerAction>().pose = Pose::PunchRight;
        let (mut hits, mut crimes) = (Vec::new(), 0);
        for _ in 0..6 {
            app.update();
            hits.extend(app.world_mut().resource_mut::<Messages<Damage>>().drain());
            crimes += app
                .world_mut()
                .resource_mut::<Messages<CrimeCommitted>>()
                .drain()
                .count();
        }
        assert_eq!(hits.len(), 1, "un seul touché, une seule fois");
        assert_eq!(hits[0].target, front);
        assert_eq!(hits[0].amount, PUNCH.damage);
        assert_eq!(crimes, 1);
        assert!(
            app.world().resource::<Swing>().blow.is_none(),
            "coup terminé"
        );
        assert_eq!(app.world().resource::<PlayerAction>().pose, Pose::Free);
    }

    /// Soins : H consomme une trousse, J un vivre, jamais plus que le maximum ni sans stock.
    #[test]
    fn items_heal_and_are_consumed() {
        let mut app = App::new();
        app.insert_resource(ButtonInput::<Action>::default())
            .insert_resource(State::new(PlayerMode::OnFoot))
            .init_resource::<PlayerAction>()
            .insert_resource(Gear {
                medkits: 1,
                snacks: 1,
                ..Gear::default()
            })
            .add_systems(Update, use_items);
        let player = app
            .world_mut()
            .spawn((
                Player,
                Health {
                    hp: 20.0,
                    max: 100.0,
                },
            ))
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
        press(&mut app, Action::Medkit);
        assert_eq!(app.world().get::<Health>(player).map(|h| h.hp), Some(80.0));
        assert_eq!(app.world().resource::<Gear>().medkits, 0);
        press(&mut app, Action::Medkit);
        assert_eq!(
            app.world().get::<Health>(player).map(|h| h.hp),
            Some(80.0),
            "plus de trousse"
        );
        press(&mut app, Action::Snack);
        assert_eq!(app.world().get::<Health>(player).map(|h| h.hp), Some(95.0));
        assert_eq!(app.world().resource::<Gear>().snacks, 0);
    }
}
