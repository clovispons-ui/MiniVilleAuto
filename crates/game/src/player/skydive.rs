//! Sauter d'un appareil en vol, tomber en chute libre, ouvrir le parachute, se poser dans la rue ou
//! sur un toit, et repartir d'un toit en sautant dans le vide.
//!
//! Le reste du jeu ne connaît que des gens au sol : la hauteur du joueur est verrouillée. Ici, `fall`
//! la règle lui-même à chaque pas, comme le font les avions, et lit ce qu'il y a dessous dans leur
//! carte des obstacles (`airfield::Airspace`).
//!
//! Le vol (`Glide::step`) et l'atterrissage (`landing_damage`) sont des fonctions pures, testées
//! en bas.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};

use super::swim::{self, Swim, WaterNoise};
use super::*;
use crate::airfield::Airspace;
use crate::boat::River;
use crate::core::{Health, MapData, Pause};
use crate::hud::feed::{Filmed, Story};
use crate::input::feedback::Notice;
use crate::map::streets::Streets;

// --- Réglages -------------------------------------------------------------------------------

/// Hauteur minimale (m) pour sauter d'un appareil.
pub(crate) const MIN_JUMP: f32 = 30.0;
const GRAVITY: f32 = 9.8;
/// Vitesse limite (m/s) en chute libre : à plat, et en piqué.
const TERMINAL: f32 = 48.0;
const TERMINAL_DIVE: f32 = 66.0;
/// Déplacement en chute libre (m/s), et vivacité (1/s).
const DRIFT: f32 = 15.0;
const DRIFT_RATE: f32 = 0.7;
/// Temps d'ouverture du parachute (s).
const OPEN_SECS: f32 = 0.7;
/// Sous la voile : descente et vitesse (m/s) au repos, en avant, en freinant.
const SINK: [f32; 3] = [4.6, 8.0, 2.4];
const SPEED: [f32; 3] = [9.5, 13.5, 4.5];
/// Virage (rad/s), et vivacité des commandes (1/s).
const TURN: f32 = 0.95;
const HANDLING: f32 = 2.6;
/// Toucher le sol plus vite que `SOFT` (m/s) blesse, de tant de points par m/s.
const SOFT: f32 = 9.5;
const LAND_DAMAGE: f32 = 9.0;
/// Un toit plus bas de tant (m) : il tombe au lieu de descendre une marche.
const LEDGE: f32 = 1.5;
/// Déplacé de plus que cela (m) entre deux pas de chute : l'hôpital, pas la chute.
const TELEPORTED: f32 = 2.0;
/// Au bord d'un toit, il saute : regard vers l'avant (m, plus que le recul d'un brisis) et vide
/// minimal (m). Sans cela, il descendrait à pic le long des combles.
const BRINK_AHEAD: f32 = 1.4;
const BRINK_DROP: f32 = 3.0;
/// Sauter du bord d'un toit : vitesse vers l'avant (m/s).
const LEAP: f32 = 3.0;
/// Une chute d'au moins cette hauteur (m) fait parler.
const WORTH_FILMING: f32 = 60.0;
/// Une cour fermée : des murs dans toutes les directions à moins de tant (m), et pas de rue à moins
/// de tant (m).
const YARD_REACH: f32 = 70.0;
const YARD_STREET: f32 = 14.0;
/// Hauteur de la voile au-dessus des pieds (m).
const CANOPY_UP: f32 = 6.4;

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Quelqu'un en l'air. `yaw` : 0 regarde vers -Z.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Glide {
    pub vel: Vec3,
    pub yaw: f32,
    /// Ouverture de la voile, de 0 à 1.
    pub canopy: f32,
    pub opened: bool,
    /// Virage en cours, de -1 (gauche) à 1.
    pub turn: f32,
    /// D'où il est parti (m).
    pub from: f32,
    /// Hauteur (m) où l'a laissé le dernier pas : s'il n'y est plus, on l'a téléporté.
    at: Option<f32>,
}

impl Glide {
    /// Avance d'un pas. `stick` : x à droite, y en avant ; `look` : cap de la caméra, que suit la
    /// chute libre.
    pub fn step(&mut self, stick: Vec2, look: f32, dt: f32) {
        let ease = |from: f32, to: f32, rate: f32| from + (to - from) * (1.0 - (-rate * dt).exp());
        let ahead = |yaw: f32| Vec2::new(-yaw.sin(), -yaw.cos());
        if self.opened {
            self.canopy = (self.canopy + dt / OPEN_SECS).min(1.0);
            self.turn = ease(self.turn, stick.x, HANDLING);
            self.yaw -= self.turn * TURN * self.canopy * dt;
            let pick = |[rest, fast, slow]: [f32; 3]| {
                rest + if stick.y > 0.0 {
                    (fast - rest) * stick.y
                } else {
                    (rest - slow) * stick.y
                }
            };
            // La voile qui se gonfle freine de plus en plus fort.
            let rate = HANDLING * (0.4 + 2.2 * self.canopy);
            self.vel.y = ease(self.vel.y, -pick(SINK), rate);
            let v = ahead(self.yaw) * pick(SPEED);
            self.vel.x = ease(self.vel.x, v.x, rate);
            self.vel.z = ease(self.vel.z, v.y, rate);
        } else {
            let dive = stick.y.max(0.0);
            let limit = TERMINAL + (TERMINAL_DIVE - TERMINAL) * dive;
            let drag = GRAVITY * (self.vel.y / limit).powi(2) * -self.vel.y.signum();
            self.vel.y += (drag - GRAVITY) * dt;
            self.turn = ease(self.turn, stick.x, HANDLING);
            self.yaw = ease_angle(self.yaw, look, 3.0, dt);
            let f = ahead(look);
            let v = (f * stick.y - f.perp() * -stick.x) * DRIFT;
            self.vel.x = ease(self.vel.x, v.x, DRIFT_RATE);
            self.vel.z = ease(self.vel.z, v.y, DRIFT_RATE);
        }
    }
}

/// Contourne ce qui dépasse : `way` si la voie est libre, sinon le cap libre le plus proche, moins
/// vite. Zéro : coincé.
fn slip(way: Vec2, blocked: impl Fn(Vec2) -> bool) -> Vec2 {
    if way == Vec2::ZERO {
        return way;
    }
    [0.0_f32, 0.5, -0.5, 1.0, -1.0, 1.4, -1.4]
        .into_iter()
        .map(|a| Vec2::from_angle(a).rotate(way) * a.cos())
        .find(|w| !blocked(*w))
        .unwrap_or(Vec2::ZERO)
}

/// Dégâts en touchant le sol à `fall` m/s.
fn landing_damage(fall: f32) -> f32 {
    (fall - SOFT).max(0.0) * LAND_DAMAGE
}

// --- Dans le jeu ----------------------------------------------------------------------------

/// Où est le joueur quand il n'est ni au sol, ni à l'étage d'un bâtiment, ni dans un véhicule.
#[derive(Resource, Debug, Default)]
pub(crate) enum Skydive {
    #[default]
    Ground,
    Falling(Glide),
    /// Debout sur un toit, à cette hauteur (m).
    Roof(f32),
}

impl Skydive {
    pub(crate) fn falling(&self) -> bool {
        matches!(self, Self::Falling(_))
    }

    /// Ni au sol, ni à l'étage d'un bâtiment.
    pub(crate) fn aloft(&self) -> bool {
        !matches!(self, Self::Ground)
    }

    /// Il saute à `height` m du sol, avec la vitesse `vel` de ce qu'il quitte.
    pub(crate) fn leap(vel: Vec3, height: f32) -> Self {
        Self::Falling(Glide {
            vel,
            yaw: (-vel.x).atan2(-vel.z),
            from: height,
            ..default()
        })
    }

    /// Recul de la caméra (m) : toute la voile à l'image.
    pub(super) fn pull_back(&self) -> f32 {
        match self {
            Self::Falling(g) => 1.5 + 5.5 * g.canopy,
            _ => 0.0,
        }
    }
}

/// La voile et ses suspentes.
#[derive(Component)]
struct Canopy;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Skydive>()
        .add_systems(OnEnter(AppState::MainMenu), reset)
        .add_systems(
            Update,
            // Avant les touches : sauter d'un appareil ne met le joueur à pied qu'à l'image
            // suivante, et `step_down` ne doit pas annuler ce saut entre-temps.
            (step_down, hold_keys.run_if(in_state(Pause::Running)))
                .chain()
                .before(GameSet::Input)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (pose_dive.after(animate_player), show_canopy)
                .chain()
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            follow_canopy
                .before(orbit_camera)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            FixedUpdate,
            fall.after(walk)
                .run_if(in_state(AppState::Playing))
                .run_if(in_state(PlayerMode::OnFoot)),
        );
}

fn reset(mut dive: ResMut<Skydive>) {
    *dive = Skydive::Ground;
}

/// En l'air, les mains sont prises : Espace ouvre la voile, le reste attend le sol. Sur un toit, E
/// ne sert qu'à remonter dans un appareil posé là, et Espace saute dans le vide au bord.
fn hold_keys(
    mut keys: ResMut<ButtonInput<Action>>,
    mut dive: ResMut<Skydive>,
    player: Single<&Transform, With<Player>>,
    crafts: Query<&Transform, With<Aircraft>>,
) {
    match &mut *dive {
        Skydive::Ground => {}
        Skydive::Roof(_) => {
            let me = player.translation;
            if !crafts.iter().any(|c| c.translation.distance(me) < 12.0) {
                keys.clear_just_pressed(Action::Interact);
            }
        }
        Skydive::Falling(glide) => {
            if keys.just_pressed(Action::Jump) && !glide.opened {
                glide.opened = true;
                info!("PARACHUTE : ouvert, {:.0} m/s", -glide.vel.y);
            }
            for busy in [
                Action::Fire,
                Action::Aim,
                Action::Melee,
                Action::Kick,
                Action::Jump,
                Action::Crouch,
                Action::Interact,
            ] {
                keys.release(busy);
                keys.clear_just_pressed(busy);
            }
        }
    }
}

/// Arrêté, entré dans un lieu, remonté dans un appareil ou ramené à la rue : il n'est plus en l'air.
/// L'atterrissage, lui, est l'affaire de `fall`.
fn step_down(
    mode: Res<State<PlayerMode>>,
    inside: Res<crate::interior::Inside>,
    map: Res<MapData>,
    player: Single<&Transform, With<Player>>,
    mut dive: ResMut<Skydive>,
) {
    let at = player.translation;
    // Au-dessus de la rivière, il tombe encore : l'eau est bien plus bas que la rue.
    let low = matches!(*dive, Skydive::Roof(_))
        && at.y < HEIGHT / 2.0 + 0.3
        && !crate::map::over_river(&map, [at.x, at.z]);
    let gone = *mode.get() != PlayerMode::OnFoot || inside.0.is_some();
    if !matches!(*dive, Skydive::Ground) && (gone || low) {
        *dive = Skydive::Ground;
    }
}

/// Un pas de chute : la vitesse à plat passe par la physique (les murs l'arrêtent), la hauteur est
/// réglée ici.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn fall(
    time: Res<Time>,
    axes: Res<Axes>,
    (cam, weather): (Res<OrbitCamera>, Res<crate::world::Weather>),
    airspace: Option<Res<Airspace>>,
    (map, streets, river): (Res<MapData>, Option<Res<Streets>>, Option<Res<River>>),
    (mut dive, mut swim): (ResMut<Skydive>, ResMut<Swim>),
    player: Single<Entity, With<Player>>,
    // `SpatialQuery` lit les positions que ce système écrit : l'un puis l'autre.
    mut physics: ParamSet<(
        Query<(&mut Position, &mut LinearVelocity), With<Player>>,
        SpatialQuery,
    )>,
    crowd: Query<&Transform, (With<Health>, Without<Player>)>,
    mut damage: MessageWriter<Damage>,
    mut notices: MessageWriter<Notice>,
    (mut films, mut splash): (MessageWriter<Filmed>, MessageWriter<WaterNoise>),
) {
    if matches!(*dive, Skydive::Ground) {
        return;
    }
    let Some(airspace) = airspace else { return };
    let mut bodies = physics.p0();
    let Ok((mut pos, mut vel)) = bodies.get_mut(*player) else {
        return;
    };
    let dt = time.delta_secs();
    let feet = |p: Vec3| p - Vec3::Y * (HEIGHT / 2.0);
    let landed = match *dive {
        Skydive::Ground => return,
        Skydive::Roof(height) => {
            let here = feet(pos.0) + Vec3::Y * 0.1;
            // Un toit voisin plus haut l'arrête : le collider des façades finit sous les combles.
            let stuck = airspace.inside(here);
            let flat = slip(vel.0.xz(), |way| !stuck && airspace.wall(here, way, dt));
            (vel.0.x, vel.0.z) = (flat.x, flat.y);
            let floor = if stuck { height } else { airspace.floor(here) };
            let walk = vel.0.with_y(0.0);
            let ahead = here + walk.normalize_or_zero() * BRINK_AHEAD;
            let brink = walk.length() > 0.5
                && !airspace.inside(ahead)
                && airspace.floor(ahead) < height - BRINK_DROP;
            if brink || floor < height - LEDGE {
                let below = airspace.floor(ahead).min(floor);
                *dive = Skydive::leap(walk + walk.normalize_or_zero() * LEAP, height - below);
                if height > MIN_JUMP / 2.0 {
                    notices.write(Notice("ESPACE : OUVRIR LE PARACHUTE".into()));
                }
            } else {
                pos.0.y = floor + HEIGHT / 2.0;
                *dive = Skydive::Roof(floor);
            }
            return;
        }
        Skydive::Falling(mut glide) => {
            if glide.at.is_some_and(|y| (y - pos.0.y).abs() > TELEPORTED) {
                *dive = Skydive::Ground;
                return;
            }
            // Sous la voile, l'orage le déporte.
            let drift = crate::world::wind(&weather, &time) * glide.canopy;
            // Un mur l'a arrêté.
            let actual = vel.0.xz();
            if actual.length() < (glide.vel.xz() + drift).length() - 1.0 {
                (glide.vel.x, glide.vel.z) = (actual.x, actual.y);
            }
            glide.step(axes.movement.clamp_length_max(1.0), cam.yaw, dt);
            // Le long d'un pignon ou de combles, il glisse au lieu d'entrer.
            let here = feet(pos.0) + Vec3::Y * 0.1;
            let stuck = airspace.inside(here);
            let way = glide.vel.xz() + drift;
            let flat = slip(way, |way| !stuck && airspace.wall(here, way, dt)) - drift;
            (glide.vel.x, glide.vel.z) = (flat.x, flat.y);
            let floor = airspace.floor(feet(pos.0));
            let next = pos.0.y + glide.vel.y * dt;
            // La rivière : il y tombe, 6 m sous la rue, et se met à nager.
            let water = river
                .filter(|_| floor <= 0.0 && crate::map::over_river(&map, pos.0.xz().into()))
                .map(|r| swim::float_y(&r.0));
            if let Some(y) = water
                && next <= y
            {
                let hurt = swim::entry_damage(-glide.vel.y);
                info!(
                    "PARACHUTE : à l'eau, {:.1} m/s, {hurt:.0} de dégâts",
                    -glide.vel.y
                );
                pos.0.y = y;
                *dive = Skydive::Ground;
                *swim = Swim::fall_in(glide.vel, glide.yaw);
                splash.write(WaterNoise::Splash((-glide.vel.y / 15.0).clamp(0.2, 1.0)));
                notices.write(swim::swim_notice());
                if hurt > 0.0 {
                    damage.write(Damage {
                        target: *player,
                        amount: hurt,
                        dir: glide.vel.xz().normalize_or_zero(),
                    });
                }
                return;
            }
            vel.0 = glide.vel.with_y(0.0) + Vec3::new(drift.x, 0.0, drift.y);
            if water.is_some() || next - HEIGHT / 2.0 > floor {
                pos.0.y = next;
                glide.at = Some(next);
                *dive = Skydive::Falling(glide);
                return;
            }
            // Le sol, ou un toit.
            let hurt = landing_damage(-glide.vel.y);
            info!(
                "PARACHUTE : posé à {floor:.1} m de haut, {:.1} m/s, {hurt:.0} de dégâts",
                -glide.vel.y
            );
            pos.0.y = floor + HEIGHT / 2.0;
            vel.0 = Vec3::ZERO;
            if hurt > 0.0 {
                damage.write(Damage {
                    target: *player,
                    amount: hurt,
                    dir: glide.vel.xz().normalize_or_zero(),
                });
            }
            let at = pos.0.xz();
            let watchers = crowd
                .iter()
                .filter(|t| t.translation.xz().distance(at) < 45.0)
                .count();
            if glide.from > WORTH_FILMING && glide.opened && watchers > 0 {
                films.write(Filmed {
                    story: Story::Parachute,
                    at,
                    watchers,
                });
            }
            if floor > 1.0 {
                *dive = Skydive::Roof(floor);
                return;
            }
            *dive = Skydive::Ground;
            pos.0
        }
    };
    // Dans l'eau, hors de la carte ou au fond d'une cour : retour à la rue la plus proche.
    let Some(streets) = streets else { return };
    let street = streets.nearest(landed.xz());
    let dry = crate::map::is_playable(&map, landed.xz().into(), 0.5);
    let far = landed.xz().distance(street) > YARD_STREET;
    let shut =
        (far || airspace.inside(feet(landed) + Vec3::Y * 0.1)) && walled_in(&physics.p1(), landed);
    if dry && !shut {
        return;
    }
    notices.write(Notice(
        if dry {
            "SORTI D'UNE COUR FERMÉE"
        } else {
            "REPÊCHÉ PAR LES SECOURS"
        }
        .into(),
    ));
    if let Ok((mut pos, _)) = physics.p0().get_mut(*player) {
        pos.0 = Vec3::new(street.x, HEIGHT / 2.0, street.y);
    }
}

/// Des murs tout autour ?
fn walled_in(spatial: &SpatialQuery, at: Vec3) -> bool {
    let walls = SpatialQueryFilter::from_mask(GameLayer::Building);
    (0..24).all(|i| {
        let dir = Quat::from_rotation_y(i as f32 / 24.0 * 2.0 * PI) * Vec3::X;
        Dir3::new(dir).is_ok_and(|d| spatial.cast_ray(at, d, YARD_REACH, true, &walls).is_some())
    })
}

/// Sous la voile, c'est elle qui donne le cap : la caméra revient derrière lui.
fn follow_canopy(
    time: Res<Time>,
    axes: Res<Axes>,
    dive: Res<Skydive>,
    mut rest: Local<f32>,
    mut cam: ResMut<OrbitCamera>,
) {
    match *dive {
        Skydive::Falling(g) if g.opened => {
            bike::settle_behind(&mut cam, &mut rest, &axes, g.yaw, &time);
        }
        _ => *rest = 0.0,
    }
}

/// À plat ventre dans le vide, puis pendu sous la voile.
fn pose_dive(dive: Res<Skydive>, model: Single<(&mut Transform, &mut PlayerModel, &mut Humanoid)>) {
    let Skydive::Falling(g) = *dive else { return };
    let (mut tf, mut model, mut person) = model.into_inner();
    model.yaw = g.yaw;
    (model.jump_height, model.jump_velocity) = (0.0, 0.0);
    let open = g.canopy * g.canopy * (3.0 - 2.0 * g.canopy);
    // Le corps pivote autour du bassin : ventre vers le sol, puis droit.
    let speed = (-g.vel.y / TERMINAL).clamp(0.0, 1.0);
    let flat = 1.35 * speed * (1.0 - open) - 0.16 * open;
    let bank = -g.turn * (0.35 + 0.1 * open);
    let turn =
        Quat::from_rotation_y(g.yaw) * Quat::from_rotation_z(bank) * Quat::from_rotation_x(-flat);
    let pelvis = Vec3::Y * 0.95;
    let root = Vec3::NEG_Y * (HEIGHT / 2.0);
    *tf = Transform::from_translation(root + pelvis - turn * pelvis)
        .with_rotation(turn * character::MODEL_FACING);
    person.act = Act::Skydive { canopy: open };
    (person.airborne, person.crouch, person.steer) = (0.0, 0.0, -g.turn);
}

/// La voile sort du sac, se gonfle, et disparaît une fois posé.
fn show_canopy(
    mut commands: Commands,
    dive: Res<Skydive>,
    player: Single<Entity, With<Player>>,
    mut shown: Query<(Entity, &mut Transform), With<Canopy>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let glide = match *dive {
        Skydive::Falling(g) if g.opened => g,
        _ => {
            for (e, _) in &shown {
                commands.entity(e).despawn();
            }
            return;
        }
    };
    let open = glide.canopy;
    let turn = Quat::from_rotation_y(glide.yaw) * Quat::from_rotation_z(-glide.turn * 0.45);
    let root = Vec3::NEG_Y * (HEIGHT / 2.0 - 1.0);
    let at = Transform {
        translation: root,
        rotation: turn,
        scale: Vec3::new(
            0.12 + 0.88 * open * open,
            0.35 + 0.65 * open,
            0.3 + 0.7 * open,
        ),
    };
    if let Some((_, mut tf)) = shown.iter_mut().next() {
        *tf = at;
        return;
    }
    commands.spawn((
        Name::new("Parachute"),
        Canopy,
        ChildOf(*player),
        Mesh3d(meshes.add(canopy_mesh())),
        MeshMaterial3d(materials.add(StandardMaterial {
            perceptual_roughness: 0.75,
            double_sided: true,
            cull_mode: None,
            ..default()
        })),
        at,
    ));
}

/// Une aile à caissons, courbée d'un bord à l'autre, et ses suspentes jusqu'aux épaules. L'origine
/// est à hauteur du bassin ; l'avant regarde vers -Z.
fn canopy_mesh() -> Mesh {
    const CELLS: usize = 9;
    const ROUND: f32 = 5.2;
    const SPAN: f32 = 1.75; // angle d'un bord à l'autre (rad)
    const CHORD: f32 = 2.7;
    let colors = [
        [0.90, 0.22, 0.10, 1.0],
        [0.95, 0.93, 0.88, 1.0],
        [0.10, 0.25, 0.55, 1.0],
    ];
    let mut d = Sheet::default();
    let top = CANOPY_UP - 1.0;
    // Profil d'un caisson, de l'avant vers l'arrière : (recul, hauteur du dessus, du dessous).
    let profile = [
        (0.0, 0.05, -0.12),
        (0.12, 0.26, -0.10),
        (0.4, 0.30, -0.04),
        (1.0, 0.0, 0.0),
    ];
    let point = |angle: f32, back: f32, up: f32| {
        let r = ROUND + up;
        Vec3::new(
            r * angle.sin(),
            top - ROUND + r * angle.cos(),
            (back - 0.35) * CHORD,
        )
    };
    for c in 0..CELLS {
        let (a, b) = (c as f32 / CELLS as f32, (c + 1) as f32 / CELLS as f32);
        // Le tissu se gonfle entre deux nervures.
        let steps = [a, (a + b) / 2.0, b];
        for (i, pair) in steps.windows(2).enumerate() {
            let bulge = |k: usize| if (i + k) == 1 { 0.10 } else { 0.0 };
            let angle = |t: f32| (t - 0.5) * SPAN;
            for p in profile.windows(2) {
                let color = colors[[0, 1, 2, 1][c % 4]];
                for (up, low) in [(true, 1.0), (false, 0.72)] {
                    let y = |q: (f32, f32, f32), k: usize| {
                        if up {
                            q.1 + bulge(k)
                        } else {
                            q.2 - bulge(k) * 0.4
                        }
                    };
                    let shade = color.map(|v| v * low);
                    d.quad(
                        [
                            point(angle(pair[0]), p[0].0, y(p[0], 0)),
                            point(angle(pair[1]), p[0].0, y(p[0], 1)),
                            point(angle(pair[1]), p[1].0, y(p[1], 1)),
                            point(angle(pair[0]), p[1].0, y(p[1], 0)),
                        ],
                        [shade[0], shade[1], shade[2], 1.0],
                    );
                }
            }
        }
    }
    // Suspentes : de chaque nervure, à l'avant et à l'arrière, jusqu'aux épaules.
    for c in 0..=CELLS {
        let angle = (c as f32 / CELLS as f32 - 0.5) * SPAN;
        let side = if angle < 0.0 { -1.0 } else { 1.0 };
        for back in [0.15, 0.75] {
            let hook = Vec3::new(side * 0.20, 0.62, 0.05);
            d.line(
                hook,
                point(angle, back, -0.05),
                0.012,
                [0.12, 0.12, 0.13, 1.0],
            );
        }
    }
    d.mesh()
}

/// Un maillage en facettes, coloré par sommet.
#[derive(Default)]
struct Sheet {
    points: Vec<Vec3>,
    normals: Vec<Vec3>,
    colors: Vec<[f32; 4]>,
}

impl Sheet {
    fn quad(&mut self, p: [Vec3; 4], color: [f32; 4]) {
        let n = (p[2] - p[0]).cross(p[1] - p[3]).normalize_or(Vec3::Y);
        for k in [0, 1, 2, 0, 2, 3] {
            self.points.push(p[k]);
            self.normals.push(n);
            self.colors.push(color);
        }
    }

    /// Deux rubans croisés.
    fn line(&mut self, a: Vec3, b: Vec3, width: f32, color: [f32; 4]) {
        for side in [Vec3::X, Vec3::Z] {
            let w = side * width / 2.0;
            self.quad([a - w, a + w, b + w, b - w], color);
        }
    }

    fn mesh(self) -> Mesh {
        let count = self.points.len() as u32;
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.points)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32((0..count).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 64.0;

    /// Tombe de `height` m, en ouvrant la voile après `wait` s ; rend la vitesse au sol et la durée.
    fn drop_from(height: f32, wait: f32, stick: Vec2) -> (f32, f32) {
        let (mut g, mut y, mut t) = (Glide::default(), height, 0.0);
        while y > 0.0 {
            g.opened |= t >= wait;
            g.step(stick, 0.0, DT);
            y += g.vel.y * DT;
            t += DT;
        }
        (-g.vel.y, t)
    }

    #[test]
    fn he_slides_along_what_stands_in_the_way() {
        let way = Vec2::new(4.0, 0.0);
        assert_eq!(slip(way, |_| false), way);
        assert_eq!(slip(way, |_| true), Vec2::ZERO);
        assert_eq!(slip(Vec2::ZERO, |_| true), Vec2::ZERO);
        // Un mur en biais : il passe à côté, sans prendre de vitesse.
        let slid = slip(way, |w| w.y < 0.5 * w.x);
        assert!(slid.y > 0.0 && slid.length() < way.length(), "{slid}");
    }

    #[test]
    fn without_a_canopy_the_fall_kills() {
        let (speed, _) = drop_from(300.0, f32::MAX, Vec2::ZERO);
        assert!(speed > 40.0 && speed <= TERMINAL + 0.5, "{speed}");
        assert!(landing_damage(speed) > 200.0);
        let (dive, _) = drop_from(400.0, f32::MAX, Vec2::Y);
        assert!(dive > speed + 5.0, "en piqué : {dive}");
    }

    #[test]
    fn under_the_canopy_he_lands_unhurt() {
        let (speed, secs) = drop_from(300.0, 3.0, Vec2::ZERO);
        assert!((4.0..5.5).contains(&speed), "{speed}");
        assert!(secs > 30.0, "le temps de regarder la ville : {secs} s");
        assert_eq!(landing_damage(speed), 0.0);
        let (fast, _) = drop_from(300.0, 3.0, Vec2::Y);
        assert!(fast > speed && landing_damage(fast) == 0.0);
    }

    /// D'un toit de six étages (deux secondes et quart de chute), ouvrir tout de suite sauve ;
    /// ouvrir juste avant le sol, non.
    #[test]
    fn a_roof_is_high_enough_if_he_opens_at_once() {
        assert_eq!(landing_damage(drop_from(25.0, 0.3, Vec2::ZERO).0), 0.0);
        assert!(landing_damage(drop_from(25.0, 2.1, Vec2::ZERO).0) > 30.0);
    }

    #[test]
    fn steering_right_turns_right() {
        let mut g = Glide {
            opened: true,
            ..default()
        };
        for _ in 0..192 {
            g.step(Vec2::new(1.0, 0.0), 0.0, DT);
        }
        assert!(g.yaw < -0.5, "{}", g.yaw);
        assert!(g.vel.x > 0.0, "vers l'est quand on partait au nord");
        let mut free = Glide::default();
        for _ in 0..192 {
            free.step(Vec2::new(1.0, 0.0), 0.0, DT);
        }
        assert!(free.vel.x > 5.0, "chute libre : {}", free.vel);
    }
}
