//! Mobilier léger arrachable (hors plan, 24/12/2026) : chaises et tables de terrasse, sacs,
//! corbeilles, horodateurs, panneaux, vélos et scooters.
//!
//! À pied, chaque objet est un obstacle (collider fixe sur la couche `Prop`, qui n'arrête que le
//! joueur). Une voiture qui le touche ne s'y arrête pas : l'objet est projeté (vol balistique,
//! rebonds, puis il reste couché) et la voiture perd un peu de vitesse selon ce qu'elle a
//! percuté. Loin de la caméra, l'objet revient à sa place.
//!
//! Chaque objet est une entité à son propre maillage (recentré sur son pivot) : la géométrie vient
//! des mêmes fonctions qu'avant (`clutter.rs`, `props.rs`). Les règles (perte de vitesse, envol,
//! rebonds, retour) sont des fonctions pures, testées.
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Les points 2D sont `[x, z]`.

use std::collections::HashMap;

use avian3d::prelude::{Collider, CollisionLayers, LinearVelocity, RigidBody, SimpleCollider};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::geometry::MeshData;
use super::horizon::{LodCell, LodKind};
use super::kerb::Kerb;
use crate::core::{GameLayer, GameRng, Police, Vehicle};

// --- Réglages -------------------------------------------------------------------------------

/// En dessous de cette vitesse (m/s), une voiture n'arrache rien (elle est presque arrêtée).
pub const KNOCK_MIN_SPEED: f32 = 0.6;
/// Marge ajoutée au rectangle de la voiture pour toucher un objet (m).
const KNOCK_MARGIN: f32 = 0.05;
/// Pesanteur des débris (m/s²).
const GRAVITY: f32 = 9.8;
/// Rebond : part de la vitesse verticale rendue, part de la vitesse horizontale gardée, part de
/// la rotation gardée.
const BOUNCE: f32 = 0.32;
const SKID: f32 = 0.6;
const SPIN_KEEP: f32 = 0.55;
/// Glissement au sol : fraction de vitesse perdue par seconde.
const GROUND_DRAG: f32 = 3.0;
/// Sous ces vitesses (m/s et rad/s), au sol, l'objet s'immobilise.
const REST_SPEED: f32 = 0.5;
const REST_SPIN: f32 = 1.2;
/// Au-delà de cette durée de vol (s), l'objet s'immobilise où il est.
const MAX_FLIGHT: f32 = 8.0;
/// Montée de l'objet percuté : base (m/s), part de la vitesse de la voiture, plafond.
const LIFT_BASE: f32 = 1.2;
const LIFT_PER_SPEED: f32 = 0.18;
const LIFT_MAX: f32 = 6.5;
/// Écart latéral : part de la vitesse de la voiture qui chasse l'objet vers le côté où il était.
const SIDE_KICK: f32 = 0.25;
/// Rotation maximale donnée à l'impact (rad/s) pour un objet léger.
const SPIN_MAX: f32 = 9.0;
/// Retour en place : âge minimal (s) et distance minimale de la caméra, à la place d'origine
/// comme à l'endroit où l'objet est tombé (m). Au-delà de la portée du détail (260 m + 24).
const RESTORE_AFTER: f32 = 20.0;
const RESTORE_DIST: f32 = 300.0;
/// Un objet emporté attend sous le sol, à cette hauteur (m).
const TAKEN_DEPTH: f32 = -60.0;
/// Côté d'une case de l'index des objets (m).
const INDEX_CELL: f32 = 8.0;

// --- Logique pure ---------------------------------------------------------------------------

/// Sorte d'objet arrachable : son poids décide de ce que perd la voiture et de la portée du vol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PieceKind {
    Chair,
    Table,
    Bag,
    Bin,
    Meter,
    Sign,
    Bicycle,
    Scooter,
}

impl PieceKind {
    /// Un deux-roues, que le joueur peut prendre.
    pub fn rideable(self) -> bool {
        matches!(self, Self::Bicycle | Self::Scooter)
    }

    /// Part de sa vitesse que perd la voiture qui l'arrache.
    pub fn drag(self) -> f32 {
        match self {
            Self::Bag => 0.01,
            Self::Chair => 0.02,
            Self::Table | Self::Bin => 0.04,
            Self::Bicycle => 0.05,
            Self::Sign => 0.06,
            Self::Meter => 0.10,
            Self::Scooter => 0.12,
        }
    }

    /// Vitesse donnée à l'objet, en part de celle de la voiture : un objet léger part plus vite.
    pub fn throw(self) -> f32 {
        match self {
            Self::Bag | Self::Chair => 1.35,
            Self::Table | Self::Bin | Self::Bicycle => 1.2,
            Self::Sign => 1.05,
            Self::Meter | Self::Scooter => 0.9,
        }
    }

    /// Part de `SPIN_MAX` : un objet lourd tourne moins.
    fn spin(self) -> f32 {
        match self {
            Self::Bag | Self::Chair => 1.0,
            Self::Table | Self::Bin | Self::Bicycle => 0.8,
            Self::Sign => 0.6,
            Self::Meter | Self::Scooter => 0.45,
        }
    }
}

/// Un objet arrachable tel que la carte le pose : maillage en coordonnées du monde.
pub struct Piece {
    pub kind: PieceKind,
    /// Pied de l'objet, au sol `[x, z]`.
    pub at: [f32; 2],
    /// Hauteur de son socle (m) : celle du trottoir.
    pub base: f32,
    /// Rayon de son emprise et hauteur (m).
    pub r: f32,
    pub h: f32,
    /// Vers où regarde l'avant d'un deux-roues.
    pub heading: [f32; 2],
    /// Projette une ombre (terrasses ; mobilier de la rue dense seulement en Cinéma).
    pub shadow: bool,
    pub mesh: MeshData,
}

impl Piece {
    /// Pose un objet : `draw` le dessine en coordonnées du monde.
    pub fn new(
        kind: PieceKind,
        at: [f32; 2],
        base: f32,
        (r, h): (f32, f32),
        shadow: bool,
        draw: impl FnOnce(&mut MeshData),
    ) -> Self {
        let mut mesh = MeshData::default();
        draw(&mut mesh);
        Self {
            kind,
            at,
            base,
            r,
            h,
            heading: [1.0, 0.0],
            shadow,
            mesh,
        }
    }

    /// Précise vers où regarde l'avant.
    pub fn headed(self, heading: [f32; 2]) -> Self {
        Self { heading, ..self }
    }

    /// Pivot de l'objet : le milieu de sa hauteur, au-dessus de son pied.
    pub fn pivot(&self) -> [f32; 3] {
        [self.at[0], self.base + self.h / 2.0, self.at[1]]
    }

    /// Son maillage recentré sur le pivot.
    pub fn local_mesh(&self) -> MeshData {
        let c = self.pivot();
        MeshData {
            positions: self
                .mesh
                .positions
                .iter()
                .map(|p| [p[0] - c[0], p[1] - c[1], p[2] - c[2]])
                .collect(),
            normals: self.mesh.normals.clone(),
            indices: self.mesh.indices.clone(),
            uvs: self.mesh.uvs.clone(),
            colors: self.mesh.colors.clone(),
        }
    }
}

/// Vol d'un objet arraché : pivot, vitesse, orientation, rotation (rad/s, axe × vitesse).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flight {
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot: Quat,
    pub spin: Vec3,
    pub resting: bool,
    pub age: f32,
}

/// Envol d'un objet en `piece` percuté par une voiture en `car` qui roule à `car_vel` : vitesse
/// et rotation de départ. `jitter` : trois tirages dans [0, 1).
pub fn launch(
    car: Vec2,
    car_vel: Vec2,
    piece: Vec2,
    kind: PieceKind,
    jitter: [f32; 3],
) -> (Vec3, Vec3) {
    let speed = car_vel.length();
    let fwd = car_vel.normalize_or(Vec2::NEG_Y);
    // Chassé du côté où il était par rapport à l'axe de la voiture.
    let lateral = (piece - car).dot(fwd.perp());
    let side = fwd.perp() * lateral.signum() * speed * SIDE_KICK * (0.6 + 0.8 * jitter[0]);
    let flat = car_vel * kind.throw() * (0.85 + 0.3 * jitter[1]) + side;
    let up = (LIFT_BASE + speed * LIFT_PER_SPEED).min(LIFT_MAX) * (0.8 + 0.4 * jitter[2]);
    // Il bascule vers l'avant de la voiture : axe horizontal perpendiculaire à la marche.
    let tip = Vec3::new(-fwd.y, 0.0, fwd.x);
    let strength = (speed / 10.0).min(1.0) * SPIN_MAX * kind.spin();
    let twist = Vec3::Y * (jitter[0] - 0.5) * strength;
    (
        Vec3::new(flat.x, up, flat.y),
        -tip * strength * (0.7 + 0.6 * jitter[1]) + twist,
    )
}

/// Distance (m) du pivot au point le plus bas de l'objet, de demi-boîte `half`, quand il est tourné
/// de `rot` : debout, sa demi-hauteur ; couché, sa demi-largeur.
pub fn reach_down(rot: Quat, half: Vec3) -> f32 {
    (rot * Vec3::X).y.abs() * half.x
        + (rot * Vec3::Y).y.abs() * half.y
        + (rot * Vec3::Z).y.abs() * half.z
}

/// Demi-boîte d'un maillage centré sur son pivot.
fn half_box(mesh: &MeshData) -> Vec3 {
    mesh.positions
        .iter()
        .fold(Vec3::ZERO, |m, p| m.max(Vec3::from(*p).abs()))
}

/// Orientation stable la plus proche : debout (ou à l'envers) si l'objet est presque droit,
/// sinon couché sur le flanc, sans changer son cap.
pub fn settle(rot: Quat) -> Quat {
    let up = rot * Vec3::Y;
    let target = if up.y.abs() > 0.7 {
        Vec3::Y * up.y.signum()
    } else {
        Vec3::new(up.x, 0.0, up.z).normalize_or(Vec3::X)
    };
    Quat::from_rotation_arc(up, target) * rot
}

/// Un pas de vol : pesanteur, rebonds sur le sol à `ground` (m), glissade puis repos.
pub fn step(f: &mut Flight, dt: f32, ground: f32, half: Vec3) {
    f.age += dt;
    if f.resting {
        return;
    }
    f.vel.y -= GRAVITY * dt;
    f.pos += f.vel * dt;
    let turn = f.spin * dt;
    if turn.length_squared() > 0.0 {
        f.rot = (Quat::from_scaled_axis(turn) * f.rot).normalize();
    }
    let floor = ground + reach_down(f.rot, half);
    if f.pos.y > floor {
        return;
    }
    f.pos.y = floor;
    if f.vel.y < 0.0 {
        let hard = f.vel.y < -1.5;
        f.vel.y = if hard { -f.vel.y * BOUNCE } else { 0.0 };
        if hard {
            f.vel.x *= SKID;
            f.vel.z *= SKID;
            f.spin *= SPIN_KEEP;
        }
    }
    let k = (-GROUND_DRAG * dt).exp();
    f.vel.x *= k;
    f.vel.z *= k;
    f.spin *= k;
    let slow = f.vel.length() < REST_SPEED && f.spin.length() < REST_SPIN;
    if slow || f.age > MAX_FLIGHT {
        f.rot = settle(f.rot);
        f.pos.y = ground + reach_down(f.rot, half);
        f.vel = Vec3::ZERO;
        f.spin = Vec3::ZERO;
        f.resting = true;
    }
}

/// Un objet tombé revient à sa place quand personne ne peut le voir faire.
pub fn may_restore(age: f32, cam_to_home: f32, cam_to_debris: f32) -> bool {
    age >= RESTORE_AFTER && cam_to_home > RESTORE_DIST && cam_to_debris > RESTORE_DIST
}

/// Vitesse de la voiture après avoir arraché `kind`.
pub fn after_knock(vel: Vec2, kind: PieceKind) -> Vec2 {
    vel * (1.0 - kind.drag())
}

/// Ce qu'une rangée entière peut prendre d'un coup (m/s) : au-delà, la voiture croirait avoir
/// heurté un mur (`vehicle::health::MIN_DV`).
const MAX_LOSS: f32 = 3.4;

/// Vitesse `now` après une rangée d'objets, partie de `before` : la perte est bornée.
pub fn after_row(before: Vec2, now: Vec2) -> Vec2 {
    before - (before - now).clamp_length_max(MAX_LOSS)
}

// --- ECS ------------------------------------------------------------------------------------

/// Un objet arrachable posé dans la ville.
#[derive(Component)]
pub struct Loose {
    kind: PieceKind,
    home: Vec3,
    r: f32,
    h: f32,
    /// Vers où regarde l'avant d'un deux-roues.
    heading: Vec2,
    /// Demi-boîte de son maillage : un parasol dépasse beaucoup de l'emprise de son pied.
    half: Vec3,
    flight: Option<Flight>,
}

impl Loose {
    /// Vrai tant qu'il est à sa place.
    pub fn standing(&self) -> bool {
        self.flight.is_none()
    }

    /// Sa place (pivot).
    pub fn home(&self) -> Vec3 {
        self.home
    }

    pub fn kind(&self) -> PieceKind {
        self.kind
    }

    pub fn heading(&self) -> Vec2 {
        self.heading
    }

    /// Hauteur (m) de son pivot au-dessus du sol.
    pub fn half_height(&self) -> f32 {
        self.h / 2.0
    }

    /// Quelqu'un l'emporte : sa place reste vide jusqu'à ce que personne ne la voie. L'appelant
    /// retire son collider.
    pub fn take(&mut self, tf: &mut Transform) {
        let away = self.home.with_y(TAKEN_DEPTH);
        tf.translation = away;
        self.flight = Some(Flight {
            pos: away,
            vel: Vec3::ZERO,
            rot: Quat::IDENTITY,
            spin: Vec3::ZERO,
            resting: true,
            age: 0.0,
        });
    }

    /// Percuté depuis `from` à la vitesse `vel` : il s'envole ou bascule. L'appelant retire son
    /// collider. `jitter` : trois tirages entre 0 et 1.
    pub fn throw(&mut self, from: Vec2, vel: Vec2, jitter: [f32; 3]) {
        let (vel, spin) = launch(from, vel, self.home.xz(), self.kind, jitter);
        self.flight = Some(Flight {
            pos: self.home,
            vel,
            rot: Quat::IDENTITY,
            spin,
            resting: false,
            age: 0.0,
        });
    }

    /// Son rayon d'emprise (m).
    pub fn radius(&self) -> f32 {
        self.r
    }
}

/// Les objets arrachables rangés par case de `INDEX_CELL` m autour de leur place d'origine.
#[derive(Resource, Default)]
pub struct LooseIndex {
    cells: HashMap<(i32, i32), Vec<Entity>>,
    /// Plus grand rayon d'emprise.
    widest: f32,
}

impl LooseIndex {
    fn cell(p: Vec2) -> (i32, i32) {
        (
            (p.x / INDEX_CELL).floor() as i32,
            (p.y / INDEX_CELL).floor() as i32,
        )
    }

    /// Les objets dont la place est à moins de `r` m (plus leur rayon) de `p`.
    pub fn near(&self, p: Vec2, r: f32) -> impl Iterator<Item = Entity> + '_ {
        let reach = r + self.widest;
        let lo = Self::cell(p - Vec2::splat(reach));
        let hi = Self::cell(p + Vec2::splat(reach));
        (lo.0..=hi.0)
            .flat_map(move |x| (lo.1..=hi.1).map(move |z| (x, z)))
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .copied()
    }
}

/// Collider d'un objet debout : il n'arrête que le joueur à pied (les voitures l'arrachent).
fn standing_body(r: f32, h: f32) -> impl Bundle {
    (
        RigidBody::Static,
        Collider::cylinder(r, h),
        CollisionLayers::new(GameLayer::Prop, [GameLayer::Player]),
    )
}

/// Crée une entité par objet (maillage recentré, matériau du décor) et l'index des places.
pub(super) fn spawn_pieces(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: &Handle<StandardMaterial>,
    pieces: Vec<Piece>,
) -> LooseIndex {
    let mut index = LooseIndex::default();
    for p in pieces {
        if p.mesh.is_empty() {
            continue;
        }
        let pivot = Vec3::from(p.pivot());
        let local = p.local_mesh();
        let half = half_box(&local);
        let mesh = meshes.add(super::to_mesh(local));
        let mut e = commands.spawn((
            Name::new(format!("{:?}", p.kind)),
            Mesh3d(mesh),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(pivot),
            Visibility::Visible,
            LodCell {
                center: Vec2::new(p.at[0], p.at[1]),
                kind: LodKind::Small(p.h),
                visible: true,
            },
            Loose {
                kind: p.kind,
                home: pivot,
                r: p.r,
                h: p.h,
                heading: p.heading.into(),
                half,
                flight: None,
            },
            standing_body(p.r, p.h),
        ));
        if !p.shadow {
            e.insert(NotShadowCaster);
        }
        index.widest = index.widest.max(p.r);
        index
            .cells
            .entry(LooseIndex::cell(Vec2::new(p.at[0], p.at[1])))
            .or_default()
            .push(e.id());
    }
    index
}

/// Ce qu'une voiture qui roule lit pour arracher les objets.
type Knocker = (
    &'static Transform,
    &'static mut LinearVelocity,
    Option<&'static Collider>,
);

/// Une voiture (civile, volée, de police) qui roule sur un objet l'arrache et ralentit un peu.
pub(super) fn knock_pieces(
    mut commands: Commands,
    index: Option<Res<LooseIndex>>,
    mut rng: ResMut<GameRng>,
    mut cars: Query<Knocker, (Or<(With<Vehicle>, With<Police>)>, Without<Loose>)>,
    mut pieces: Query<&mut Loose>,
) {
    let Some(index) = index else { return };
    for (tf, mut lin, body) in &mut cars {
        let vel = lin.0.xz();
        if vel.length() < KNOCK_MIN_SPEED {
            continue;
        }
        let half = body.map_or(Vec3::new(0.9, 0.7, 2.2), |b| {
            b.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0).size() / 2.0
        });
        let car = tf.translation.xz();
        let fwd = tf.forward().xz().normalize_or(Vec2::NEG_Y);
        for e in index.near(car, half.xz().length() + KNOCK_MARGIN) {
            let Ok(mut loose) = pieces.get_mut(e) else {
                continue;
            };
            let at = loose.home.xz();
            if !loose.standing()
                || !crate::npc::rules::struck(car, fwd, half.z, half.x, at, loose.r + KNOCK_MARGIN)
            {
                continue;
            }
            let jitter = [rng.0.next_f32(), rng.0.next_f32(), rng.0.next_f32()];
            let now = lin.0.xz();
            loose.throw(car, now, jitter);
            let slowed = after_knock(now, loose.kind);
            lin.0.x = slowed.x;
            lin.0.z = slowed.y;
            commands
                .entity(e)
                .remove::<(RigidBody, Collider, CollisionLayers)>();
        }
        let now = after_row(vel, lin.0.xz());
        if now != lin.0.xz() {
            lin.0.x = now.x;
            lin.0.z = now.y;
        }
    }
}

/// Vol des objets arrachés, et retour à leur place quand la caméra est loin.
pub(super) fn fly_pieces(
    mut commands: Commands,
    time: Res<Time>,
    kerb: Option<Res<Kerb>>,
    camera: Query<&Transform, (crate::core::MainCamera, Without<Loose>)>,
    mut pieces: Query<(Entity, &mut Loose, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    let cam = camera.single().map(|c| c.translation.xz()).ok();
    for (e, mut loose, mut tf) in &mut pieces {
        let (r, h, half, home) = (loose.r, loose.h, loose.half, loose.home);
        let Some(f) = &mut loose.flight else {
            continue;
        };
        if !f.resting {
            let ground = kerb.as_ref().map_or(0.0, |k| k.height([f.pos.x, f.pos.z]));
            step(f, dt, ground, half);
            tf.translation = f.pos;
            tf.rotation = f.rot;
            continue;
        }
        f.age += dt;
        let far =
            cam.is_some_and(|c| may_restore(f.age, c.distance(home.xz()), c.distance(f.pos.xz())));
        if far {
            loose.flight = None;
            *tf = Transform::from_translation(home);
            commands.entity(e).insert(standing_body(r, h));
        }
    }
}

/// Fin de partie : ce qui a été renversé retrouve sa place.
pub(super) fn tidy_up(
    mut commands: Commands,
    mut pieces: Query<(Entity, &mut Loose, &mut Transform)>,
) {
    for (e, mut loose, mut tf) in &mut pieces {
        if loose.flight.take().is_some() {
            *tf = Transform::from_translation(loose.home);
            commands.entity(e).insert(standing_body(loose.r, loose.h));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flight(v: Vec3, spin: Vec3) -> Flight {
        Flight {
            pos: Vec3::new(0.0, 0.6, 0.0),
            vel: v,
            rot: Quat::IDENTITY,
            spin,
            resting: false,
            age: 0.0,
        }
    }

    #[test]
    fn heavier_things_slow_the_car_more() {
        let v = Vec2::new(0.0, -20.0);
        let chair = after_knock(v, PieceKind::Chair).length();
        let meter = after_knock(v, PieceKind::Meter).length();
        let scooter = after_knock(v, PieceKind::Scooter).length();
        assert!(chair > meter && meter > scooter);
        // Jamais assez pour compter comme un choc (`vehicle::health::MIN_DV`, 4 m/s) à 80 km/h,
        // même trois scooters au même pas.
        assert!(20.0 - scooter < 4.0);
        let row = (0..3).fold(v, |v, _| after_knock(v, PieceKind::Scooter));
        assert!(20.0 - after_row(v, row).length() < 4.0);
        assert_eq!(after_row(v, v), v);
    }

    /// Demi-boîte d'une chaise de terrasse.
    const CHAIR: Vec3 = Vec3::new(0.3, 0.45, 0.3);

    #[test]
    fn a_knocked_chair_flies_ahead_and_up_then_lies_down() {
        let car = Vec2::ZERO;
        let car_vel = Vec2::new(0.0, -15.0);
        // Chaise un peu à droite (+x) de l'axe d'une voiture qui file vers −z.
        let piece = Vec2::new(0.6, -2.0);
        let (v, spin) = launch(car, car_vel, piece, PieceKind::Chair, [0.5; 3]);
        assert!(v.z < -15.0, "devant la voiture, plus vite qu'elle : {v:?}");
        assert!(v.x > 0.0, "chassée vers la droite : {v:?}");
        assert!(v.y > 2.0);
        assert!(spin.length() > 1.0);
        let mut f = flight(v, spin);
        let mut top: f32 = 0.0;
        for _ in 0..600 {
            step(&mut f, 1.0 / 60.0, 0.15, CHAIR);
            top = top.max(f.pos.y);
            if f.resting {
                break;
            }
        }
        assert!(f.resting, "toujours en vol après 10 s : {f:?}");
        assert!(top > 1.0, "elle a décollé : {top}");
        assert!(
            f.pos.z < -8.0,
            "elle est retombée loin devant : {:?}",
            f.pos
        );
        // Posée sur le trottoir, sans s'y enfoncer.
        let down = reach_down(f.rot, CHAIR);
        assert!((f.pos.y - down - 0.15).abs() < 1e-4);
    }

    #[test]
    fn a_slow_bump_only_tips_it_over_nearby() {
        let (v, spin) = launch(
            Vec2::ZERO,
            Vec2::new(0.0, -1.0),
            Vec2::new(0.0, -2.0),
            PieceKind::Bin,
            [0.5; 3],
        );
        let mut f = flight(v, spin);
        for _ in 0..600 {
            step(&mut f, 1.0 / 60.0, 0.0, Vec3::new(0.25, 0.6, 0.25));
        }
        assert!(f.resting);
        assert!(f.pos.xz().length() < 3.0, "{:?}", f.pos);
    }

    #[test]
    fn resting_poses_are_upright_or_on_the_side() {
        let leaning = Quat::from_rotation_x(0.4);
        let up = settle(leaning) * Vec3::Y;
        assert!((up - Vec3::Y).length() < 1e-4);
        let tipped = Quat::from_rotation_z(1.1);
        let up = settle(tipped) * Vec3::Y;
        assert!(up.y.abs() < 1e-4);
        // Couchée, une chaise de 0,9 m tombe à sa demi-largeur au-dessus du sol.
        let lying = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        assert!((reach_down(lying, CHAIR) - 0.3).abs() < 1e-4);
        assert!((reach_down(Quat::IDENTITY, CHAIR) - 0.45).abs() < 1e-4);
        // Le parasol d'une table la porte bien plus haut que son pied.
        let parasol = Vec3::new(1.3, 1.17, 1.3);
        assert!((reach_down(lying, parasol) - 1.3).abs() < 1e-4);
    }

    #[test]
    fn debris_comes_back_only_out_of_sight() {
        assert!(!may_restore(5.0, 500.0, 500.0), "trop tôt");
        assert!(!may_restore(60.0, 100.0, 500.0), "on voit sa place");
        assert!(!may_restore(60.0, 500.0, 100.0), "on voit l'objet tombé");
        assert!(may_restore(60.0, 500.0, 500.0));
    }

    #[test]
    fn local_mesh_is_centered_on_the_pivot() {
        let p = Piece::new(PieceKind::Bin, [10.0, 5.0], 0.15, (0.25, 1.0), false, |d| {
            d.positions.push([10.0, 0.15, 5.0]);
            d.positions.push([10.0, 1.15, 5.0]);
        });
        let c = p.pivot();
        assert!((Vec3::from(c) - Vec3::new(10.0, 0.65, 5.0)).length() < 1e-5);
        let l = p.local_mesh();
        assert_eq!(l.positions.len(), 2);
        assert!((Vec3::from(l.positions[0]) - Vec3::new(0.0, -0.5, 0.0)).length() < 1e-5);
        assert!((Vec3::from(l.positions[1]) - Vec3::new(0.0, 0.5, 0.0)).length() < 1e-5);
    }
}
