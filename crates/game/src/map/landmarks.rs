//! Repères : clocher et flèche de l'église du profil de ville, monuments du profil, pierre claire de l'hôtel de
//! ville et de la gare (teinte appliquée par `spawn_map`), horloge de la gare.

use avian3d::prelude::{Collider, CollisionLayers, RigidBody};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use mapgen::city::{Monument, MonumentStyle, Section};
use mapgen::types::{Building, MapFile};

use super::bounds::in_ring;
use super::fine::{FineLooks, Kind as FineKind};
use super::geometry::{MeshData, ring_centroid};
use super::haze::Haze;
use super::monuments;
use super::roof::min_area_rect;
use crate::core::{GameLayer, MapData};

/// Rayon (m) autour du point OSM où chercher le clocher BD TOPO : le bâtiment le plus haut.
/// (C'est `BATIMENT0000000256774259`, nature « Eglise », hauteur 24,9 m, à 33 m du point.)
const TOWER_SEARCH: f32 = 50.0;
/// Haut de la flèche (m). La BD TOPO n'a pas `altitude_maximale_toit` pour l'église :
/// valeur de jeu, à valider par l'humain. 78 m : dépasse les toits vus depuis le point
/// d'apparition (place Abel-Surchamp, œil à 3 m : il faut 76 m).
const SPIRE_TOP: f32 = 78.0;
/// Le clocher carré déborde un peu du bâtiment BD TOPO (évite les faces confondues).
const TOWER_MARGIN: f32 = 0.3;
/// Pierre claire des repères : clocher, flèche, façades de l'hôtel de ville et de la gare.
pub const STONE: Color = Color::srgb(0.97, 0.95, 0.90);
/// Toit en ardoise de l'hôtel de ville et de la gare (les autres sont en tuile).
pub const SLATE: Color = Color::srgb(0.32, 0.35, 0.40);
/// Horloge de la gare : rayon, épaisseur, hauteur du centre sous la gouttière.
const CLOCK_RADIUS: f32 = 1.2;
const CLOCK_THICK: f32 = 0.15;
const CLOCK_BELOW_EAVE: f32 = 1.8;
const CLOCK_FACE: Color = Color::srgb(0.95, 0.95, 0.92);
const CLOCK_HANDS: Color = Color::srgb(0.08, 0.08, 0.10);
/// Hauteur (m) du collider d'un monument, centré au sol : plus haut que le joueur et les voitures.
const MONUMENT_COLLIDER_H: f32 = 12.0;
/// Pierre des ponts (calcaire clair, un peu plus gris que les façades).
const BRIDGE_STONE: [f32; 3] = [0.78, 0.75, 0.68];

/// L'ombre d'un repère compte jusqu'à la portée des ombres, plus tant de fois sa hauteur (le soleil
/// bas l'allonge).
const SHADOW_STRETCH: f32 = 3.0;

/// Un repère, visible de toute la ville : `NoFrustumCulling` l'exclut du tri de la caméra, mais aussi
/// de celui des ombres (voir `spare_far_landmarks`).
#[derive(Component)]
pub(super) struct Landmark {
    at: Vec2,
    top: f32,
}

/// Vrai si l'ombre d'un repère haut de `top`, à `dist` de la caméra, peut se voir.
fn casts(dist: f32, top: f32, shadow_reach: f32) -> bool {
    dist < shadow_reach + top * SHADOW_STRETCH
}

/// Un repère lointain ne projette pas d'ombre : sans ça, il est dessiné en entier dans chaque carte
/// d'ombre, même dans les six faces de la lampe d'une boutique. En intérieur, il est caché.
pub(super) fn spare_far_landmarks(
    mut commands: Commands,
    camera: Single<&GlobalTransform, crate::core::MainCamera>,
    quality: Res<super::Quality>,
    inside: Res<crate::interior::Inside>,
    mut marks: Query<(Entity, &Landmark, &mut Visibility, Has<NotShadowCaster>)>,
) {
    let eye = camera.translation().xz();
    let reach = super::quality::shadow_distance(*quality);
    for (e, mark, mut seen, dark) in &mut marks {
        let near = casts(eye.distance(mark.at), mark.top, reach);
        if near && dark {
            commands.entity(e).try_remove::<NotShadowCaster>();
        } else if !near && !dark {
            commands.entity(e).try_insert(NotShadowCaster);
        }
        seen.set_if_neq(if inside.0.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

/// Bâtiment dont l'emprise contient `p`.
fn containing(buildings: &[Building], p: [f32; 2]) -> Option<&Building> {
    buildings.iter().find(|b| in_ring(&b.outer, p))
}

/// Position OSM du premier repère de ce type (ou de ce nom).
fn landmark_pos(
    map: &MapFile,
    pred: impl Fn(&mapgen::types::Landmark) -> bool,
) -> Option<[f32; 2]> {
    map.landmarks.iter().find(|l| pred(l)).map(|l| l.pos)
}

/// Bâtiments BD TOPO de l'hôtel de ville et de la gare : ceux qui contiennent le point OSM.
pub fn stone_buildings(map: &MapFile) -> Vec<&Building> {
    ["townhall", "station"]
        .iter()
        .filter_map(|k| landmark_pos(map, |l| l.kind == *k))
        .filter_map(|p| containing(&map.buildings, p))
        .collect()
}

/// Clocher carré (aligné sur le bâtiment le plus haut près de l'église) et flèche pyramidale,
/// en un seul maillage.
fn church_mesh(map: &MapFile, church: &str) -> Option<MeshData> {
    let pos = landmark_pos(map, |l| l.name.as_deref() == Some(church))?;
    let dist = |b: &&Building| {
        let c = ring_centroid(&b.outer);
        (c[0] - pos[0]).hypot(c[1] - pos[1])
    };
    let tower = map
        .buildings
        .iter()
        .filter(|b| dist(b) < TOWER_SEARCH)
        .max_by(|a, b| a.wall_h.total_cmp(&b.wall_h))?;
    let r = min_area_rect(&tower.outer)?;
    let half = r.half_wid + TOWER_MARGIN;
    let top = tower.wall_h + tower.roof_h;
    let ring = square_ring(r.center, r.axis, half);
    let mut d = MeshData::default();
    d.add_walls(&ring, top);
    add_pyramid(&mut d, &ring, r.center, top, SPIRE_TOP);
    Some(d)
}

/// Carré de centre `c`, de demi-côté `half`, aligné sur `axis` (unitaire), anti-horaire vu de
/// dessus (même sens que `bounds::rect_ring`).
fn square_ring(c: [f32; 2], axis: [f32; 2], half: f32) -> Vec<[f32; 2]> {
    let p = [-axis[1], axis[0]];
    [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)]
        .iter()
        .map(|(sa, sp)| {
            let f = |i: usize| c[i] + (sa * axis[i] + sp * p[i]) * half;
            [f(0), f(1)]
        })
        .collect()
}

/// Pyramide : une face triangulaire par arête de `ring` (à `y0`) vers le sommet au-dessus de `c`.
fn add_pyramid(d: &mut MeshData, ring: &[[f32; 2]], c: [f32; 2], y0: f32, y1: f32) {
    let apex = Vec3::new(c[0], y1, c[1]);
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let (a, b) = (Vec3::new(a[0], y0, a[1]), Vec3::new(b[0], y0, b[1]));
        let mut n = (b - a).cross(apex - a).normalize();
        // Normale vers l'extérieur : du même côté que le milieu de l'arête vu du centre.
        if n.dot((a + b) / 2.0 - Vec3::new(c[0], y0, c[1])) < 0.0 {
            n = -n;
        }
        d.push_triangle([a.into(), b.into(), apex.into()], n.into());
    }
}

/// Milieu de l'arête de `ring` la plus proche de `target` (arêtes d'au moins 3 m) et normale
/// horizontale vers l'extérieur.
fn facade_facing(ring: &[[f32; 2]], target: [f32; 2]) -> Option<([f32; 2], [f32; 2])> {
    let c = ring_centroid(ring);
    (0..ring.len())
        .filter_map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let mut n = [(b[1] - a[1]) / len, -(b[0] - a[0]) / len];
            if n[0] * (m[0] - c[0]) + n[1] * (m[1] - c[1]) < 0.0 {
                n = [-n[0], -n[1]];
            }
            let d2 = (m[0] - target[0]).powi(2) + (m[1] - target[1]).powi(2);
            (len >= 3.0).then_some((d2, m, n))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, m, n)| (m, n))
}

/// Maillage d'un monument en troncs empilés, en mètres autour de son pied `at` : chaque morceau
/// relie ses sections, peint de sa couleur s'il en a une, et répété à chaque pied de `also_at`.
fn monument_mesh(m: &Monument) -> MeshData {
    let turn = m.yaw_deg.to_radians();
    let ring = |s: &Section, foot: Vec3| -> Vec<Vec3> {
        let foot = foot + Quat::from_rotation_y(turn) * Vec3::new(s[0], s[1], s[2]);
        (0..m.sides)
            .map(|k| {
                // Le demi-côté est l'apothème : un pilier carré a bien `2 × demi-côté` de large.
                let step = std::f32::consts::TAU / m.sides as f32;
                let r = s[3] / (step / 2.0).cos();
                let a = turn + step * (k as f32 + 0.5);
                foot + Vec3::new(a.cos(), 0.0, -a.sin()) * r
            })
            .collect()
    };
    let mut d = MeshData::default();
    for foot in m.feet() {
        let foot = Vec3::new(foot[0] - m.at[0], 0.0, foot[1] - m.at[1]);
        for (k, part) in m.parts.iter().enumerate() {
            let color = m.part_colors.get(k).copied().unwrap_or(m.color);
            monuments::paint(&mut d, color, |d| {
                for w in part.windows(2) {
                    let (low, high) = (ring(&w[0], foot), ring(&w[1], foot));
                    for i in 0..low.len() {
                        let j = (i + 1) % low.len();
                        for t in [[low[i], low[j], high[j]], [low[i], high[j], high[i]]] {
                            // Une section de taille nulle (pointe) donne un triangle vide.
                            let n = (t[1] - t[0]).cross(t[2] - t[0]);
                            if n.length_squared() > 1e-8 {
                                d.push_triangle(t.map(Into::into), n.normalize().into());
                            }
                        }
                    }
                }
            });
        }
    }
    if m.part_colors.is_empty() {
        d.colors.clear();
    }
    d
}

/// Collisions d'un monument dans son repère local : pavés `(centre, demi-taille)`, ou cylindre.
enum Solid {
    Boxes(Vec<(Vec3, Vec3)>),
    Round { radius: f32, height: f32 },
}

fn monument_solid(m: &Monument) -> Solid {
    match &m.style {
        Some(MonumentStyle::Lattice(l)) => Solid::Boxes(monuments::lattice_feet(l)),
        Some(MonumentStyle::Arch(a)) => Solid::Boxes(monuments::arch_piers(a)),
        Some(MonumentStyle::Column(c)) => Solid::Boxes(monuments::column_base(c)),
        Some(MonumentStyle::Fountain(f)) => Solid::Round {
            radius: f.basin + 0.6,
            height: 2.0 * f.rim,
        },
        None => {
            let radius = m.parts.iter().flatten().map(|s| s[3]).fold(0.0, f32::max);
            if m.sides == 4 {
                // Socle carré : `radius` est son demi-côté.
                let half = Vec3::new(radius, MONUMENT_COLLIDER_H / 2.0, radius);
                Solid::Boxes(vec![(Vec3::ZERO, half)])
            } else {
                Solid::Round {
                    radius,
                    height: MONUMENT_COLLIDER_H,
                }
            }
        }
    }
}

fn monument_layers() -> CollisionLayers {
    CollisionLayers::new(
        GameLayer::Building,
        [GameLayer::Vehicle, GameLayer::Player, GameLayer::Police],
    )
}

/// Monuments du profil, et ponts des quartiers ajoutés. Ceux de la zone jouable arrêtent joueur et
/// voitures.
fn spawn_monuments(
    commands: &mut Commands,
    play: &[[f32; 2]],
    river: &[mapgen::types::Area],
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    fine: &mut FineLooks,
) {
    let profile = crate::city::profile();
    for m in &profile.monuments {
        let turn = Quat::from_rotation_y(m.yaw_deg.to_radians());
        // Troncs empilés : un seul maillage pour tous les pieds. Formes générées : une entité
        // par pied, tournée de `yaw_deg`.
        let (feet, mesh, rotation): (Vec<[f32; 2]>, MeshData, Quat) = match &m.style {
            None => (vec![m.at], monument_mesh(m), Quat::IDENTITY),
            Some(MonumentStyle::Lattice(l)) => (
                m.feet().collect(),
                monuments::lattice_tower(l, m.color),
                turn,
            ),
            Some(MonumentStyle::Arch(a)) => (
                m.feet().collect(),
                monuments::triumphal_arch(a, m.color),
                turn,
            ),
            Some(MonumentStyle::Fountain(f)) => {
                (m.feet().collect(), monuments::fountain(f, m.color), turn)
            }
            Some(MonumentStyle::Column(c)) => {
                (m.feet().collect(), monuments::column(c, m.color), turn)
            }
        };
        let top = mesh.positions.iter().map(|p| p[1]).fold(0.0, f32::max);
        let painted = m.style.is_some() || !m.part_colors.is_empty();
        let [r, g, b] = if painted { [1.0; 3] } else { m.color };
        let material = materials.add(StandardMaterial {
            base_color: Color::srgb(r, g, b),
            metallic: m.metallic,
            perceptual_roughness: m.roughness,
            cull_mode: None,
            ..default()
        });
        // En Cinéma : grain de pierre, ou patine pour le bronze et le fer.
        let iron = m.metallic > 0.2 || matches!(m.style, Some(MonumentStyle::Lattice(_)));
        let kind = if iron {
            FineKind::Metal
        } else {
            FineKind::Stone { tile: 1.5 }
        };
        // Ce qui dépasse des toits se voit au-delà du brouillard, le pied dans la brume.
        match Haze::of(top) {
            Some(haze) => fine.register_landmark(&material, kind, haze),
            None => fine.register(&material, kind),
        }
        let handle = meshes.add(super::to_mesh(mesh));
        let solid = monument_solid(m);
        // Le maillage d'un monument simple est déjà tourné ; sa boîte, non.
        let box_turn = if m.style.is_none() {
            turn
        } else {
            Quat::IDENTITY
        };
        for foot in feet {
            let mut e = commands.spawn((
                Name::new(m.name.clone()),
                Mesh3d(handle.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_xyz(foot[0], 0.0, foot[1]).with_rotation(rotation),
                NoFrustumCulling,
                Landmark {
                    at: foot.into(),
                    top,
                },
            ));
            if let Some(MonumentStyle::Fountain(f)) = &m.style {
                let water = materials.add(StandardMaterial {
                    base_color: Color::srgb(0.16, 0.27, 0.31),
                    perceptual_roughness: 0.06,
                    reflectance: 0.6,
                    ..default()
                });
                fine.register(&water, FineKind::Basin);
                e.with_child((
                    Name::new("Fountain Water"),
                    Mesh3d(meshes.add(super::to_mesh(monuments::fountain_water(f)))),
                    MeshMaterial3d(water),
                    Transform::default(),
                    NotShadowCaster,
                ));
            }
            // Les pieds des troncs empilés sont dans le maillage : un collider par pied.
            let local: Vec<[f32; 2]> = if m.style.is_none() {
                m.feet().map(|p| [p[0] - m.at[0], p[1] - m.at[1]]).collect()
            } else {
                vec![[0.0, 0.0]]
            };
            for off in local {
                let world = [foot[0] + off[0], foot[1] + off[1]];
                if !in_ring(play, world) {
                    continue;
                }
                let at = Vec3::new(off[0], 0.0, off[1]);
                match &solid {
                    Solid::Round { radius, height } => {
                        e.with_child((
                            RigidBody::Static,
                            Collider::cylinder(*radius, *height),
                            monument_layers(),
                            Transform::from_translation(at),
                        ));
                    }
                    Solid::Boxes(boxes) => {
                        for (c, h) in boxes {
                            e.with_child((
                                RigidBody::Static,
                                Collider::cuboid(2.0 * h.x, 2.0 * h.y, 2.0 * h.z),
                                monument_layers(),
                                Transform::from_translation(at + *c).with_rotation(box_turn),
                            ));
                        }
                    }
                }
            }
        }
    }
    // Ponts : parapets, flancs et lampadaires (le tablier est la chaussée de la carte).
    let bridges = profile.districts.iter().flat_map(|d| &d.bridges);
    for b in bridges {
        let material = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.85,
            ..default()
        });
        fine.register(&material, FineKind::Stone { tile: 1.8 });
        let plan = monuments::BridgePlan::new(b, super::water_y(), river);
        let mesh = monuments::bridge(&plan, BRIDGE_STONE);
        commands.spawn((
            Name::new(b.name.clone()),
            Mesh3d(meshes.add(super::to_mesh(mesh))),
            MeshMaterial3d(material),
            Transform::default(),
        ));
        // Parapets solides : on ne tombe pas à l'eau depuis le pont.
        let (a, e) = (Vec2::from(b.from), Vec2::from(b.to));
        let t = (e - a).normalize_or_zero();
        let n = Vec2::new(-t.y, t.x);
        let yaw = Quat::from_rotation_arc(Vec3::X, Vec3::new(t.x, 0.0, t.y));
        for side in [1.0f32, -1.0] {
            let c = (a + e) / 2.0 + n * side * (b.width / 2.0 - 0.3);
            commands.spawn((
                Name::new("Bridge Parapet"),
                RigidBody::Static,
                Collider::cuboid(a.distance(e), 2.0, 0.6),
                monument_layers(),
                Transform::from_xyz(c.x, 1.0, c.y).with_rotation(yaw),
            ));
        }
        // Sous le tablier : la caméra d'un bateau s'y arrête au lieu de passer dans la chaussée.
        let mid = (a + e) / 2.0;
        commands.spawn((
            Name::new("Bridge Deck"),
            RigidBody::Static,
            Collider::cuboid(a.distance(e), 0.6, b.width),
            CollisionLayers::new(GameLayer::Building, avian3d::prelude::LayerMask::NONE),
            Transform::from_xyz(mid.x, -1.2, mid.y).with_rotation(yaw),
        ));
    }
}

/// Point de route le plus proche de `p` (sommets des routes : assez précis pour une façade).
fn nearest_road_vertex(map: &MapFile, p: [f32; 2]) -> Option<[f32; 2]> {
    map.roads
        .iter()
        .flat_map(|r| r.points.iter().copied())
        .min_by(|a, b| {
            let d = |q: &[f32; 2]| (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2);
            d(a).total_cmp(&d(b))
        })
}

/// Clocher et flèche de l'église, horloge de la gare.
pub(super) fn spawn_landmarks(
    mut commands: Commands,
    map: Res<MapData>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut fine: ResMut<FineLooks>,
) {
    spawn_monuments(
        &mut commands,
        &map.play_ring(),
        &super::river(&map),
        &mut meshes,
        &mut materials,
        &mut fine,
    );
    let church = crate::city::profile().church_spire.as_deref();
    if let Some(d) = church.and_then(|name| church_mesh(&map, name)) {
        let material = materials.add(StandardMaterial {
            base_color: STONE,
            perceptual_roughness: 0.95,
            ..default()
        });
        // Repère : se voit au-delà du brouillard, le pied dans la brume comme les toits voisins.
        if let Some(haze) = Haze::of(SPIRE_TOP) {
            fine.register_landmark(&material, FineKind::Lit, haze);
        }
        let at = d
            .positions
            .first()
            .map_or(Vec2::ZERO, |p| Vec2::new(p[0], p[2]));
        commands.spawn((
            Name::new("Church spire"),
            Landmark { at, top: SPIRE_TOP },
            Mesh3d(meshes.add(super::to_mesh(d))),
            MeshMaterial3d(material),
            // Projection infinie : seul le tri par `far` (230 m) la cacherait depuis la place.
            NoFrustumCulling,
        ));
    } else if let Some(name) = church {
        warn!("repère : église « {name} » ou clocher introuvable");
    }

    let station =
        landmark_pos(&map, |l| l.kind == "station").and_then(|p| containing(&map.buildings, p));
    let Some((b, (m, n))) = station.and_then(|b| {
        let road = nearest_road_vertex(&map, ring_centroid(&b.outer))?;
        Some((b, facade_facing(&b.outer, road)?))
    }) else {
        info!("repère : pas de façade de gare, donc pas d'horloge");
        return;
    };
    let normal = Vec3::new(n[0], 0.0, n[1]);
    let center = Vec3::new(m[0], b.wall_h - CLOCK_BELOW_EAVE, m[1]) + normal * CLOCK_THICK;
    let hands = materials.add(StandardMaterial::from_color(CLOCK_HANDS));
    // Repère local du cadran : Y = normale de la façade ; les aiguilles sont dans le plan XZ.
    let mut hand = |len: f32, angle: f32| {
        let rot = Quat::from_rotation_y(angle);
        (
            Mesh3d(meshes.add(Cuboid::new(0.12, 0.04, len))),
            MeshMaterial3d(hands.clone()),
            Transform::from_translation(rot * Vec3::new(0.0, CLOCK_THICK / 2.0, -len / 2.0))
                .with_rotation(rot),
        )
    };
    let (hour, minute) = (hand(0.6, 1.0), hand(1.0, -2.0));
    commands.spawn((
        Name::new("Station clock"),
        Mesh3d(meshes.add(Cylinder::new(CLOCK_RADIUS, CLOCK_THICK))),
        MeshMaterial3d(materials.add(StandardMaterial::from_color(CLOCK_FACE))),
        Transform::from_translation(center).with_rotation(Quat::from_rotation_arc(Vec3::Y, normal)),
        children![hour, minute],
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_landmark_casts_a_shadow_only_when_it_can_be_seen() {
        // Une tour de 330 m, à 500 m puis au bout de la ville ; une fontaine de 9 m.
        assert!(casts(500.0, 330.0, 80.0));
        assert!(!casts(1500.0, 330.0, 230.0));
        assert!(casts(60.0, 9.0, 80.0));
        assert!(!casts(300.0, 9.0, 230.0));
        assert!(!casts(8000.0, 330.0, 320.0), "depuis un intérieur");
    }

    #[test]
    fn square_ring_has_outward_walls() {
        let ring = square_ring([10.0, -5.0], [0.6, 0.8], 2.0);
        let mut d = MeshData::default();
        d.add_walls(&ring, 3.0);
        add_pyramid(&mut d, &ring, [10.0, -5.0], 3.0, 9.0);
        // Chaque normale s'éloigne de l'axe vertical du clocher.
        for (p, n) in d.positions.iter().zip(&d.normals) {
            let out = (p[0] - 10.0) * n[0] + (p[2] + 5.0) * n[2];
            assert!(out > -1e-3, "normale vers l'intérieur en {p:?}");
        }
        // 4 murs (2 triangles) + 4 faces de flèche, sommet à 9 m.
        assert_eq!(d.triangle_count(), 12);
        assert!(d.positions.iter().any(|p| (p[1] - 9.0).abs() < 1e-5));
    }

    #[test]
    fn clock_faces_the_road_side() {
        let ring = vec![[0.0, 10.0], [4.0, 10.0], [4.0, 0.0], [0.0, 0.0]];
        let (m, n) = facade_facing(&ring, [20.0, 5.0]).expect("une façade");
        assert_eq!(m, [4.0, 5.0]);
        assert!((n[0] - 1.0).abs() < 1e-6 && n[1].abs() < 1e-6);
    }

    /// Chaque ville qui nomme une église dans son profil a son clocher, sa mairie et sa gare.
    #[test]
    fn real_map_landmarks_are_found() {
        let root = mapgen::city::repo_root();
        let mut spires = 0;
        for file in std::fs::read_dir(root.join("assets/cities")).expect("assets/cities") {
            let path = file.expect("fichier").path();
            let id = path.file_stem().and_then(|s| s.to_str()).expect("nom");
            let city = mapgen::city::load_from_repo(id).expect("profil");
            let Some(church) = city.church_spire.as_deref() else {
                continue;
            };
            let text = std::fs::read_to_string(root.join(city.map_path())).expect("map générée");
            let map: MapFile = serde_json::from_str(&text).expect("map lisible");
            assert_eq!(stone_buildings(&map).len(), 2, "hôtel de ville et gare");
            let d = church_mesh(&map, church).expect("clocher");
            let top = d.positions.iter().map(|p| p[1]).fold(0.0, f32::max);
            assert_eq!(top, SPIRE_TOP);
            // Le clocher dépasse nettement les toits voisins.
            let base = d.positions.iter().map(|p| p[1]).filter(|&y| y < SPIRE_TOP);
            assert!(base.fold(0.0, f32::max) > 24.0);
            spires += 1;
        }
        assert!(spires > 0, "au moins une ville a une flèche");
    }

    #[test]
    fn monument_is_a_pillar_with_outward_walls_and_a_pointed_top() {
        let m = Monument {
            name: "Obélisque".into(),
            at: [50.0, 60.0],
            yaw_deg: 0.0,
            color: [1.0; 3],
            sides: 4,
            parts: vec![vec![
                [0.0, 0.0, 0.0, 2.0],
                [0.0, 9.0, 0.0, 1.0],
                [0.0, 10.0, 0.0, 0.0],
            ]],
            part_colors: vec![],
            also_at: vec![],
            metallic: 0.0,
            roughness: 0.9,
            style: None,
        };
        let d = monument_mesh(&m);
        // 4 côtés de 2 triangles, puis 4 faces de pointe.
        assert_eq!(d.triangle_count(), 12);
        let max = |k: usize| d.positions.iter().map(|p| p[k]).fold(f32::MIN, f32::max);
        assert!((max(0) - 2.0).abs() < 1e-4, "largeur {}", max(0));
        assert_eq!(max(1), 10.0);
        for (p, n) in d.positions.iter().zip(&d.normals) {
            assert!(p[0] * n[0] + p[2] * n[2] > -1e-3, "normale rentrante {p:?}");
        }
    }
}
