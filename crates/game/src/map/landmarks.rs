//! Repères : clocher et flèche de l'église Saint-Jean-Baptiste, pierre claire de l'hôtel de
//! ville et de la gare (teinte appliquée par `spawn_map`), horloge de la gare.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::prelude::*;
use mapgen::types::{Building, MapFile};

use super::bounds::in_ring;
use super::geometry::{MeshData, ring_centroid};
use super::roof::min_area_rect;
use crate::core::MapData;

const CHURCH_NAME: &str = "Église Saint-Jean-Baptiste";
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
fn church_mesh(map: &MapFile) -> Option<MeshData> {
    let pos = landmark_pos(map, |l| l.name.as_deref() == Some(CHURCH_NAME))?;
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
) {
    if let Some(d) = church_mesh(&map) {
        commands.spawn((
            Name::new("Church spire"),
            Mesh3d(meshes.add(super::to_mesh(d))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: STONE,
                perceptual_roughness: 0.95,
                // Repère : reste net au loin, au-delà du début du brouillard.
                fog_enabled: false,
                ..default()
            })),
            // Projection infinie : seul le tri par `far` (230 m) la cacherait depuis la place.
            NoFrustumCulling,
        ));
    } else {
        warn!("repère : église « {CHURCH_NAME} » ou clocher introuvable");
    }

    let station =
        landmark_pos(&map, |l| l.kind == "station").and_then(|p| containing(&map.buildings, p));
    let Some((b, (m, n))) = station.and_then(|b| {
        let road = nearest_road_vertex(&map, ring_centroid(&b.outer))?;
        Some((b, facade_facing(&b.outer, road)?))
    }) else {
        warn!("repère : façade de la gare introuvable, pas d'horloge");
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

    #[test]
    fn real_map_landmarks_are_found() {
        let text = std::fs::read_to_string(super::super::asset_file("map/libourne.json"))
            .expect("map générée");
        let map: MapFile = serde_json::from_str(&text).expect("map lisible");
        assert_eq!(stone_buildings(&map).len(), 2, "hôtel de ville et gare");
        let d = church_mesh(&map).expect("clocher");
        let top = d.positions.iter().map(|p| p[1]).fold(0.0, f32::max);
        assert_eq!(top, SPIRE_TOP);
        // Le clocher (24,9 m + toit) dépasse nettement les toits voisins.
        let base = d.positions.iter().map(|p| p[1]).filter(|&y| y < SPIRE_TOP);
        assert!(base.fold(0.0, f32::max) > 24.0);
    }
}
