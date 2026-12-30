//! Réserve bornée de particules partagées (maillage commun, matériau commun par famille).

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::light::NotShadowCaster;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

use crate::core::{AppState, GameRng, GameSet};
use crate::interior::Inside;

const PARTICLES_PER_KIND: usize = 48;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParticleKind {
    Metal,
    Glass,
    Crack,
    Concrete,
    Asphalt,
    Muzzle,
    Tracer,
    Fire,
    Smoke,
    Debris,
    Speed,
    Burn,
}

impl ParticleKind {
    const ALL: [Self; 12] = [
        Self::Metal,
        Self::Glass,
        Self::Crack,
        Self::Concrete,
        Self::Asphalt,
        Self::Muzzle,
        Self::Tracer,
        Self::Fire,
        Self::Smoke,
        Self::Debris,
        Self::Speed,
        Self::Burn,
    ];
}

#[derive(Resource, Default)]
struct ParticlePool {
    slots: [Vec<Entity>; ParticleKind::ALL.len()],
    next: [usize; ParticleKind::ALL.len()],
}

#[derive(Component, Default)]
struct Particle {
    life: f32,
    total: f32,
    velocity: Vec3,
    gravity: f32,
    drag: f32,
    from: Vec3,
    to: Vec3,
    linger: bool,
}

#[derive(Component)]
pub(crate) struct ParticleSlot;

#[derive(Component)]
struct TimedLight {
    left: f32,
    total: f32,
    intensity: f32,
}

#[derive(SystemParam)]
pub(crate) struct ParticleEmitter<'w, 's> {
    pool: ResMut<'w, ParticlePool>,
    slots: Query<
        'w,
        's,
        (
            &'static mut Particle,
            &'static mut Transform,
            &'static mut Visibility,
        ),
        With<ParticleSlot>,
    >,
}

impl ParticleEmitter<'_, '_> {
    pub(crate) fn emit(
        &mut self,
        kind: ParticleKind,
        at: Vec3,
        velocity: Vec3,
        life: f32,
        from: Vec3,
        to: Vec3,
        gravity: f32,
        drag: f32,
    ) {
        self.emit_rotated(kind, at, velocity, life, from, to, gravity, drag, None);
    }

    fn emit_rotated(
        &mut self,
        kind: ParticleKind,
        at: Vec3,
        velocity: Vec3,
        life: f32,
        from: Vec3,
        to: Vec3,
        gravity: f32,
        drag: f32,
        rotation: Option<Quat>,
    ) {
        let pool = &mut *self.pool;
        let slots = &mut self.slots;
        let index = kind as usize;
        let entries = &pool.slots[index];
        if entries.is_empty() {
            return;
        }
        let start = pool.next[index] % entries.len();
        for offset in 0..entries.len() {
            let slot = (start + offset) % entries.len();
            let Ok((mut particle, mut transform, mut visibility)) = slots.get_mut(entries[slot])
            else {
                continue;
            };
            if particle.life > 0.0 {
                continue;
            }
            particle.life = life;
            particle.total = life;
            particle.velocity = velocity;
            particle.gravity = gravity;
            particle.drag = drag;
            particle.from = from;
            particle.to = to;
            particle.linger = matches!(kind, ParticleKind::Burn | ParticleKind::Crack);
            transform.translation = at;
            transform.scale = from;
            transform.rotation = rotation.unwrap_or_else(|| {
                if velocity.length_squared() > 1e-5 {
                    Transform::IDENTITY.looking_to(velocity, Vec3::Y).rotation
                } else {
                    Quat::IDENTITY
                }
            });
            *visibility = Visibility::Inherited;
            pool.next[index] = (slot + 1) % entries.len();
            return;
        }
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(Startup, setup)
        .add_systems(OnExit(AppState::Playing), clear_particles)
        .add_systems(
            Update,
            clear_particles
                .in_set(GameSet::Ui)
                .before(update_particles)
                .run_if(
                    in_state(AppState::Playing).and_then(resource_exists_and_changed::<Inside>),
                ),
        )
        .add_systems(
            Update,
            (update_particles, update_lights)
                .chain()
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

/// Trace de brûlure à plat, de 1 m de large : un disque au bord irrégulier, qui s'efface vers
/// l'extérieur (opacité par sommet).
fn burn_mesh() -> Mesh {
    const SPOKES: usize = 28;
    // Rayon et opacité de chaque couronne.
    const RINGS: [(f32, f32); 4] = [(0.0, 1.0), (0.24, 0.95), (0.38, 0.6), (0.5, 0.0)];
    let point = |ring: usize, spoke: usize| {
        let a = (spoke % SPOKES) as f32 / SPOKES as f32 * std::f32::consts::TAU;
        let wobble = 1.0 - 0.12 * (0.5 + 0.5 * (a * 5.0).sin() * (a * 3.0 + 1.0).cos());
        let (r, alpha) = RINGS[ring];
        let r = r * wobble;
        ([r * a.cos(), 0.0, r * a.sin()], [1.0, 1.0, 1.0, alpha])
    };
    let corners = (1..RINGS.len()).flat_map(|ring| {
        (0..SPOKES).flat_map(move |s| {
            [
                (ring - 1, s),
                (ring, s + 1),
                (ring, s),
                (ring - 1, s),
                (ring - 1, s + 1),
                (ring, s + 1),
            ]
        })
    });
    let (positions, colors): (Vec<_>, Vec<_>) = corners.map(|(r, s)| point(r, s)).unzip();
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let chip = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let puff = meshes.add(
        Sphere::new(0.5)
            .mesh()
            .ico(2)
            .expect("sphère à 2 subdivisions"),
    );
    let burn = meshes.add(burn_mesh());
    let colors = [
        Color::srgb(1.0, 0.72, 0.2),
        Color::srgba(0.55, 0.88, 1.0, 0.7),
        Color::srgba(0.04, 0.12, 0.17, 0.9),
        Color::srgba(0.66, 0.56, 0.42, 0.75),
        Color::srgba(0.18, 0.17, 0.16, 0.7),
        Color::srgb(1.0, 0.64, 0.16),
        Color::srgb(1.0, 0.93, 0.62),
        Color::srgb(1.0, 0.24, 0.035),
        Color::srgba(0.19, 0.18, 0.17, 0.5),
        Color::srgb(0.45, 0.36, 0.27),
        Color::srgb(0.7, 0.9, 1.0),
        Color::srgba(0.035, 0.03, 0.025, 0.78),
    ];
    let mut pool = ParticlePool::default();
    for (index, color) in colors.into_iter().enumerate() {
        let material = materials.add(StandardMaterial {
            base_color: color,
            emissive: if matches!(
                ParticleKind::ALL[index],
                ParticleKind::Metal
                    | ParticleKind::Muzzle
                    | ParticleKind::Tracer
                    | ParticleKind::Fire
                    | ParticleKind::Speed
            ) {
                LinearRgba::new(2.0, 1.2, 0.3, 1.0)
            } else {
                LinearRgba::new(0.0, 0.0, 0.0, 0.0)
            },
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
        let mesh = match ParticleKind::ALL[index] {
            ParticleKind::Smoke | ParticleKind::Fire => &puff,
            ParticleKind::Burn => &burn,
            _ => &chip,
        };
        for _ in 0..PARTICLES_PER_KIND {
            let entity = commands
                .spawn((
                    Name::new("Particule réservée"),
                    ParticleSlot,
                    Particle::default(),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::default(),
                    Visibility::Hidden,
                    NotShadowCaster,
                ))
                .id();
            pool.slots[index].push(entity);
        }
    }
    commands.insert_resource(pool);
}

/// La réserve survit à la partie, et toutes les pièces sont bâties au même endroit : fumée et
/// brûlures ne suivent le joueur ni au menu ni d'une boutique à l'autre.
fn clear_particles(mut particles: Query<(&mut Particle, &mut Visibility), With<ParticleSlot>>) {
    for (mut particle, mut seen) in &mut particles {
        if particle.life > 0.0 {
            particle.life = 0.0;
            *seen = Visibility::Hidden;
        }
    }
}

fn update_particles(
    mut particles: Query<(&mut Particle, &mut Transform, &mut Visibility), With<ParticleSlot>>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();
    for (mut particle, mut transform, mut visibility) in &mut particles {
        if particle.life <= 0.0 {
            continue;
        }
        particle.life -= dt;
        if particle.life <= 0.0 {
            particle.life = 0.0;
            *visibility = Visibility::Hidden;
            continue;
        }
        particle.velocity.y -= particle.gravity * dt;
        let drag_factor = (-particle.drag * dt).exp();
        particle.velocity *= drag_factor;
        let above = transform.translation.y >= 0.02;
        transform.translation += particle.velocity * dt;
        let progress = 1.0 - particle.life / particle.total.max(1e-4);
        let fade = if particle.linger {
            ((1.0 - progress) * 10.0).clamp(0.05, 1.0)
        } else {
            ((1.0 - progress) * 3.0).clamp(0.05, 1.0)
        };
        transform.scale = particle.from.lerp(particle.to, progress) * fade;
        // Partie sous le niveau des rues (sur l'eau), elle n'y rebondit pas.
        if particle.gravity > 0.0 && above && transform.translation.y < 0.02 {
            transform.translation.y = 0.02;
            particle.velocity.y = particle.velocity.y.abs() * 0.25;
            let horizontal = particle.velocity.xz() * 0.82;
            particle.velocity.x = horizontal.x;
            particle.velocity.z = horizontal.y;
        }
    }
}

fn update_lights(
    mut commands: Commands,
    time: Res<Time>,
    mut lights: Query<(Entity, &mut TimedLight, &mut PointLight)>,
) {
    let dt = time.delta_secs();
    for (entity, mut lifetime, mut light) in &mut lights {
        lifetime.left -= dt;
        if lifetime.left <= 0.0 {
            commands.entity(entity).despawn();
        } else {
            light.intensity = lifetime.intensity * (lifetime.left / lifetime.total).clamp(0.0, 1.0);
        }
    }
}

pub(crate) fn light(
    commands: &mut Commands,
    at: Vec3,
    color: Color,
    intensity: f32,
    range: f32,
    life: f32,
) {
    commands.spawn((
        Name::new("Lueur temporaire"),
        TimedLight {
            left: life,
            total: life,
            intensity,
        },
        PointLight {
            color,
            intensity,
            range,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_translation(at),
        DespawnOnExit(crate::core::AppState::Playing),
    ));
}

/// Au-dessus de cette hauteur (m), une explosion ne noircit plus le sol.
const BURN_REACH: f32 = 1.5;

/// `ground` : le sol sous l'explosion (voir `Ground::at`).
pub(crate) fn explosion(
    particles: &mut ParticleEmitter,
    commands: &mut Commands,
    rng: &mut GameRng,
    at: Vec3,
    (floor, water): (f32, bool),
) {
    for _ in 0..34 {
        let direction = random_direction(rng);
        let speed = 3.0 + rng.0.next_f32() * 12.0;
        let size = 0.08 + rng.0.next_f32() * 0.2;
        particles.emit(
            ParticleKind::Fire,
            at,
            direction * speed + Vec3::Y * 2.0,
            0.35 + rng.0.next_f32() * 0.5,
            Vec3::splat(size),
            Vec3::splat(size * 0.1),
            2.0,
            1.8,
        );
    }
    for _ in 0..30 {
        let direction = random_direction(rng);
        let speed = 2.0 + rng.0.next_f32() * 8.0;
        let size = 0.035 + rng.0.next_f32() * 0.055;
        particles.emit(
            ParticleKind::Metal,
            at,
            direction * speed + Vec3::Y * 3.0,
            0.25 + rng.0.next_f32() * 0.45,
            Vec3::new(size * 0.4, size * 0.4, size * 3.0),
            Vec3::splat(0.01),
            7.0,
            0.6,
        );
    }
    for _ in 0..22 {
        let direction = random_direction(rng);
        let size = 0.12 + rng.0.next_f32() * 0.25;
        particles.emit(
            ParticleKind::Debris,
            at,
            direction * (2.0 + rng.0.next_f32() * 5.0) + Vec3::Y * 3.0,
            1.0 + rng.0.next_f32() * 0.8,
            Vec3::splat(size),
            Vec3::splat(size * 0.55),
            9.81,
            0.2,
        );
    }
    for _ in 0..18 {
        let direction = random_direction(rng);
        let size = 0.3 + rng.0.next_f32() * 0.4;
        particles.emit(
            ParticleKind::Smoke,
            at,
            direction * 1.4 + Vec3::Y * (1.5 + rng.0.next_f32() * 2.0),
            2.0 + rng.0.next_f32() * 1.2,
            Vec3::splat(size),
            Vec3::splat(size * 3.0),
            0.0,
            0.12,
        );
    }
    if !water && at.y - floor < BURN_REACH {
        particles.emit(
            ParticleKind::Burn,
            at.with_y(floor + 0.03),
            Vec3::ZERO,
            90.0,
            Vec3::new(6.0, 1.0, 6.0),
            Vec3::new(7.0, 1.0, 7.0),
            0.0,
            0.0,
        );
    }
    light(
        commands,
        at + Vec3::Y * 1.0,
        Color::srgb(1.0, 0.32, 0.06),
        45_000.0,
        20.0,
        0.18,
    );
}

fn random_direction(rng: &mut GameRng) -> Vec3 {
    let angle = rng.0.next_f32() * std::f32::consts::TAU;
    let y = rng.0.next_f32() * 1.6 - 0.3;
    Vec3::new(angle.cos(), y, angle.sin()).normalize_or_zero()
}

pub(crate) fn impact_kind(name: Option<&Name>, vehicle: bool, ground: bool) -> ParticleKind {
    if vehicle {
        return ParticleKind::Metal;
    }
    if ground {
        return ParticleKind::Asphalt;
    }
    let name = name.map_or("", Name::as_str).to_ascii_lowercase();
    if name.contains("glass")
        || name.contains("window")
        || name.contains("vitre")
        || name.contains("vitr")
    {
        ParticleKind::Glass
    } else if name.contains("cabine") || name.contains("cible") {
        // Un avion peut partir, une cible pivote : pas de trou de balle, il resterait en l'air.
        ParticleKind::Metal
    } else {
        ParticleKind::Concrete
    }
}

/// Gerbe d'une balle dans l'eau.
pub(crate) fn splash(particles: &mut ParticleEmitter, at: Vec3, rng: &mut GameRng) {
    for _ in 0..10 {
        let side = random_direction(rng) * (0.4 + rng.0.next_f32() * 0.9);
        let size = 0.03 + rng.0.next_f32() * 0.05;
        particles.emit(
            ParticleKind::Glass,
            at,
            Vec3::new(side.x, 2.5 + rng.0.next_f32() * 2.5, side.z),
            0.4 + rng.0.next_f32() * 0.4,
            Vec3::new(size, size, size * 3.0),
            Vec3::splat(0.01),
            9.81,
            0.3,
        );
    }
}

pub(crate) fn impact(
    particles: &mut ParticleEmitter,
    kind: ParticleKind,
    at: Vec3,
    normal: Vec3,
    rng: &mut GameRng,
) {
    let (count, gravity, drag) = match kind {
        ParticleKind::Metal => (10, 5.0, 1.4),
        ParticleKind::Glass => (14, 4.5, 0.8),
        ParticleKind::Concrete | ParticleKind::Asphalt => (8, 7.0, 1.8),
        _ => return,
    };
    if matches!(kind, ParticleKind::Glass) {
        for i in 0..5 {
            let angle = i as f32 * std::f32::consts::TAU / 5.0;
            let length = 0.35 + rng.0.next_f32() * 0.55;
            let rotation = Quat::from_axis_angle(normal.normalize_or(Vec3::Z), angle)
                * Transform::IDENTITY.looking_to(normal, Vec3::Y).rotation;
            particles.emit_rotated(
                ParticleKind::Crack,
                at + normal * 0.006,
                normal * 0.001,
                90.0,
                Vec3::new(length, 0.012, 0.006),
                Vec3::new(length, 0.012, 0.006),
                0.0,
                0.0,
                Some(rotation),
            );
        }
    }
    for _ in 0..count {
        let tangent = random_direction(rng);
        let speed = 1.5 + rng.0.next_f32() * 5.5;
        let size = 0.025 + rng.0.next_f32() * 0.055;
        particles.emit(
            kind,
            at,
            normal * (1.0 + rng.0.next_f32() * 2.5) + tangent * speed,
            0.22 + rng.0.next_f32() * 0.5,
            Vec3::new(size, size, size * 2.5),
            Vec3::splat(0.008),
            gravity,
            drag,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La brûlure se voit d'en haut et s'efface au bord.
    #[test]
    fn a_burn_faces_up_and_fades_out() {
        let mesh = burn_mesh();
        let pos = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|a| a.as_float3())
            .expect("positions");
        let mut area = 0.0;
        for t in pos.as_chunks::<3>().0 {
            let [a, b, c] = t.map(Vec3::from);
            let up = (b - a).cross(c - a).y;
            assert!(up >= -1e-7, "triangle retourné : {t:?}");
            area += up / 2.0;
        }
        assert!((0.55..0.78).contains(&area), "{area} m² pour 1 m de large");
        assert!(pos.iter().all(|p| p[0].hypot(p[2]) <= 0.5));
    }

    #[test]
    fn impacts_are_classified_by_target_surface() {
        assert!(matches!(
            impact_kind(Some(&Name::new("vehicle window")), true, false),
            ParticleKind::Metal
        ));
        assert!(matches!(
            impact_kind(Some(&Name::new("Glass window")), false, false),
            ParticleKind::Glass
        ));
        assert!(matches!(
            impact_kind(None, false, true),
            ParticleKind::Asphalt
        ));
        assert!(matches!(
            impact_kind(Some(&Name::new("building chunk")), false, false),
            ParticleKind::Concrete
        ));
    }
}
