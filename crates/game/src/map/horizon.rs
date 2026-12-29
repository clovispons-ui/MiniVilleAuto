//! Horizon et lointain (P66) : bâtiments simplifiés en instances, relief en silhouette,
//! nuage de lumières la nuit et cellules LOD avec 24 m d'hystérésis.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use geo::BooleanOps;
use mapgen::city::HorizonConfig;
use mapgen::types::{Area, HorizonBox};

use super::geometry::MeshData;
use super::quality::{Quality, ViewReach, hdr_on};

/// Taille des cellules LOD pour les bâtiments de l'horizon (m).
pub const HORIZON_CELL_SIZE: f32 = 200.0;
/// Marge d'hystérésis des cellules LOD (m) : évite tout clignotement à la frontière.
pub const LOD_HYSTERESIS: f32 = 24.0;
/// Portée d'affichage du décor fin (balcons, mobilier, décalques, affiches, terrasses).
pub const DETAIL_LOD_DIST: f32 = 260.0;
/// Petit objet : distance d'affichage par mètre de hauteur. À 130 m par mètre, il s'efface quand il
/// ne fait plus que 7 ou 8 pixels de haut (image de 1080 lignes, champ de 58°).
pub const SMALL_LOD_PER_METRE: f32 = 130.0;
/// Même très bas, un objet reste affiché jusqu'à cette distance (m).
const SMALL_LOD_MIN: f32 = 80.0;
/// Distance (m) du centre d'un chunk au-delà de laquelle il prend son maillage allégé. Un chunk fait
/// 100 m de côté : son point le plus proche est alors à 60 m au moins.
pub const FAR_MESH_DIST: f32 = 131.0;
/// Côté des cases où les sommets se fondent (m) : moins de deux pixels à 60 m.
pub const FAR_MESH_CELL: f32 = 0.08;
/// Portée des cheminées, lucarnes et antennes : on les voit de plus loin que le décor de la rue,
/// mais à 450 m elles ne font plus que deux pixels.
pub const ROOF_DETAIL_DIST: f32 = 450.0;
/// En dessous de cette hauteur de caméra (m), rien ne change : on est dans la rue ou à une fenêtre.
const STREET_LEVEL: f32 = 15.0;
/// Marge au-delà du brouillard pour garder les cellules de bâtiments visibles avant disparition.
pub const BUILDING_LOD_MARGIN: f32 = 120.0;

/// Nombre de segments du ruban de relief autour de la ville.
const RELIEF_SEGMENTS: usize = 180;
/// Bas du ruban de relief (m, sous le niveau de l'eau).
const RELIEF_BOTTOM: f32 = -15.0;
/// Demi-côté du sol extérieur (m), autour de l'origine : au-delà de l'aéroport.
const OUTER_GROUND_EXTENT: f32 = 6500.0;
/// Hauteur du sol extérieur (m), sous celui de la carte.
const OUTER_GROUND_Y: f32 = -0.05;
/// Pas d'échantillonnage des lumières lointaines (1 bâtiment d'horizon sur N).
const LIGHT_STRIDE: usize = 4;
/// Demi-largeur d'un croisillon de lumière lointaine (m).
const LIGHT_HALF: f32 = 0.55;

/// Catégorie d'une cellule LOD.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LodKind {
    /// Détails de rue proches (balcons, mobilier, terrasses, décalques, affiches, vitrines).
    Detail,
    /// Comme `Detail`, avec un maillage allégé (`FarMesh`) au-delà de `FAR_MESH_DIST` : décor en
    /// couleurs de sommet, sans texture.
    DetailLight,
    /// Petit objet isolé (chaise, corbeille, vélo), de cette hauteur (m) : plus il est petit, plus
    /// il disparaît tôt, et son ombre avec lui.
    Small(f32),
    /// Garde-corps à plat d'une case de façade : comme `Detail`, mais caché quand la case est garnie
    /// de pièces modélisées (`kit.rs`).
    Rail(super::dressing::Cell),
    /// Cheminées, lucarnes, antennes : jusqu'à `ROOF_DETAIL_DIST`.
    RoofDetail,
    /// Murs et toits des bâtiments de la carte.
    Buildings,
    /// Boîtes simplifiées de l'anneau extérieur.
    Horizon,
}

/// Cellule LOD posée sur un nœud parent : contrôle `Visibility` avec hystérésis.
#[derive(Component, Debug)]
pub struct LodCell {
    pub center: Vec2,
    pub kind: LodKind,
    pub visible: bool,
}

/// Les deux maillages d'un chunk de décor : complet de près, allégé de loin.
#[derive(Component)]
pub struct FarMesh {
    pub near: Handle<Mesh>,
    pub far: Handle<Mesh>,
    /// Le maillage allégé est affiché.
    pub shown: bool,
}

/// Entité racine du nuage de lumières lointaines, basculée selon le niveau de nuit.
#[derive(Component)]
pub struct DistantLights;

/// Matériaux pilotés par l'heure (`world/mod.rs`) pour le relief et les lumières lointaines.
#[derive(Resource)]
pub struct HorizonVisuals {
    pub relief: Option<(Handle<StandardMaterial>, [f32; 3])>,
    pub lights: Option<Handle<StandardMaterial>>,
}

/// Règle pure d'hystérésis : devient visible sous `show_dist`, ne disparaît qu'au-delà de
/// `show_dist + hysteresis`.
pub fn step_lod_hysteresis(was_visible: bool, dist: f32, show_dist: f32, hysteresis: f32) -> bool {
    if was_visible {
        dist <= show_dist + hysteresis
    } else {
        dist < show_dist
    }
}

/// Champ de vision vertical (rad) pour lequel les distances de détail sont réglées : joueur à pied.
const LOD_FOV: f32 = 58.0 * std::f32::consts::PI / 180.0;

/// Rapprochement dû au zoom : 1 à l'œil nu, environ 0,17 dans la lunette du fusil de précision. Une
/// distance multipliée par ce facteur dit à quelle distance l'objet *paraît* être. Un champ plus
/// large que `LOD_FOV` ne change rien.
pub fn zoom_factor(fov: f32) -> f32 {
    ((fov / 2.0).tan() / (LOD_FOV / 2.0).tan()).min(1.0)
}

/// `zoom_factor` de la caméra du jeu (1 sans perspective).
pub fn camera_zoom(projection: &Projection) -> f32 {
    match projection {
        Projection::Perspective(p) => zoom_factor(p.fov),
        _ => 1.0,
    }
}

/// Distance (m) de l'œil à un chunk situé à `flat` m à l'horizontale, quand la caméra est à
/// `height` m du sol. En avion, le décor de la rue est loin même juste dessous : sans la hauteur,
/// les chaises de terrasse seraient dessinées depuis 400 m d'altitude.
pub fn eye_distance(flat: f32, height: f32) -> f32 {
    flat.hypot((height - STREET_LEVEL).max(0.0))
}

/// Distance d'affichage (m) d'un petit objet de hauteur `h`, jamais au-delà du décor fin.
pub fn small_reach(h: f32) -> f32 {
    (h * SMALL_LOD_PER_METRE).clamp(SMALL_LOD_MIN, DETAIL_LOD_DIST)
}

/// Centre `[x, z]` d'une cellule carrée `(cx, cz)` de côté `cell_size`.
pub fn cell_center(cx: i32, cz: i32, cell_size: f32) -> Vec2 {
    Vec2::new((cx as f32 + 0.5) * cell_size, (cz as f32 + 0.5) * cell_size)
}

/// Hauteur du relief à l'azimut `azimuth_rad` (0 = nord -Z, π/2 = est +X).
pub fn ridge_height_at(cfg: &HorizonConfig, azimuth_rad: f32) -> f32 {
    let mut h = cfg.base_height;
    for r in &cfg.ridges {
        let center = r.azimuth_deg.to_radians();
        let span = r.span_deg.to_radians().max(1e-3);
        let mut diff = (azimuth_rad - center + PI).rem_euclid(TAU) - PI;
        diff = diff.abs();
        if diff < span {
            let bump = 0.5 * (1.0 + (PI * diff / span).cos());
            h += r.height * bump;
        }
    }
    h
}

/// Anneau fermé du relief en silhouette autour du centre, normales tournées vers la ville.
pub fn build_relief_mesh(cfg: &HorizonConfig) -> MeshData {
    let mut d = MeshData::default();
    let r = cfg.distance;
    for i in 0..RELIEF_SEGMENTS {
        let a0 = (i as f32 / RELIEF_SEGMENTS as f32) * TAU;
        let a1 = ((i + 1) as f32 / RELIEF_SEGMENTS as f32) * TAU;
        let pt = |a: f32, y: f32| [r * a.sin(), y, -r * a.cos()];
        let h0 = ridge_height_at(cfg, a0);
        let h1 = ridge_height_at(cfg, a1);
        let mid = 0.5 * (a0 + a1);
        let n = [-mid.sin(), 0.0, mid.cos()];
        d.push_quad(
            [
                pt(a0, RELIEF_BOTTOM),
                pt(a1, RELIEF_BOTTOM),
                pt(a1, h1),
                pt(a0, h0),
            ],
            [[0.0, 0.0]; 4],
            n,
            [1.0; 4],
        );
    }
    d
}

/// Sol extérieur (à `y = -0.05`) : un grand carré moins le sol de la carte et l'eau, pour que les
/// bâtiments lointains reposent sur un sol et non sur le vide du ciel, et que l'eau des quartiers
/// ajoutés reste visible.
pub fn outer_ground_mesh(ground: &[Area], water: &[Area]) -> MeshData {
    let e = f64::from(OUTER_GROUND_EXTENT);
    let big = geo::Rect::new(geo::coord! { x: -e, y: -e }, geo::coord! { x: e, y: e }).to_polygon();
    let solid = super::roads::union_of(ground).union(&super::roads::union_of(water));
    let mut d = MeshData::default();
    super::roads::add_area(&mut d, &big.difference(&solid), OUTER_GROUND_Y);
    d
}

/// Boîtes d'une cellule, en un seul maillage : quatre murs et un toit chacune (le dessous ne se
/// voit jamais).
pub fn boxes_mesh(boxes: &[&HorizonBox]) -> MeshData {
    let mut d = MeshData::default();
    for b in boxes {
        let turn = Quat::from_rotation_y(b.yaw);
        let foot = Vec3::new(b.center[0], 0.0, b.center[1]);
        let (hx, hz) = (b.size[0] / 2.0, b.size[1] / 2.0);
        let corner = |x: f32, y: f32, z: f32| (foot + turn * Vec3::new(x, y, z)).to_array();
        let around = [[-hx, -hz], [hx, -hz], [hx, hz], [-hx, hz]];
        let mut face = |p: [[f32; 3]; 4], n: Vec3| {
            d.push_quad(p, [[0.0; 2]; 4], (turn * n).to_array(), [1.0; 4]);
        };
        for (i, n) in [Vec3::NEG_Z, Vec3::X, Vec3::Z, Vec3::NEG_X]
            .into_iter()
            .enumerate()
        {
            let ([ax, az], [bx, bz]) = (around[i], around[(i + 1) % 4]);
            face(
                [
                    corner(ax, 0.0, az),
                    corner(bx, 0.0, bz),
                    corner(bx, b.height, bz),
                    corner(ax, b.height, az),
                ],
                n,
            );
        }
        face(around.map(|[x, z]| corner(x, b.height, z)), Vec3::Y);
    }
    d
}

/// Nuage de points lumineux pour la nuit, posé sur un sous-ensemble des bâtiments lointains.
/// Chaque lumière est un croisillon de deux quads verticaux visible de partout, en un seul mesh.
pub fn distant_lights_mesh(boxes: &[HorizonBox]) -> MeshData {
    let mut d = MeshData::default();
    for (i, b) in boxes.iter().enumerate() {
        if i % LIGHT_STRIDE != 0 {
            continue;
        }
        // Couleur : majorité de sodium chaud, quelques blancs froids, balise rouge sur les tours.
        let (y, color) = if b.height >= 18.0 && i % (LIGHT_STRIDE * 3) == 0 {
            (b.height + 0.6, [1.0, 0.22, 0.18, 1.0])
        } else if i % (LIGHT_STRIDE * 5) == 0 {
            (5.5, [0.90, 0.95, 1.0, 1.0])
        } else {
            (5.5, [1.0, 0.72, 0.40, 1.0])
        };
        // Léger décalage devant la boîte pour ne pas être caché dedans.
        let off = 0.5 * b.size[1] + 1.2;
        let (s, c) = (b.yaw.sin(), b.yaw.cos());
        let x = b.center[0] + off * s;
        let z = b.center[1] + off * c;
        let r = LIGHT_HALF;
        d.push_quad(
            [
                [x - r, y - r, z],
                [x + r, y - r, z],
                [x + r, y + r, z],
                [x - r, y + r, z],
            ],
            [[0.0; 2]; 4],
            [0.0, 0.0, 1.0],
            color,
        );
        d.push_quad(
            [
                [x, y - r, z - r],
                [x, y - r, z + r],
                [x, y + r, z + r],
                [x, y + r, z - r],
            ],
            [[0.0; 2]; 4],
            [1.0, 0.0, 0.0],
            color,
        );
    }
    d
}

/// Fait naître le sol extérieur, les bâtiments lointains en instances (groupés par cellule LOD),
/// le relief en silhouette et le nuage de lumières de nuit.
pub fn spawn_horizon(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    ground: &[Area],
    water: &[Area],
    horizon_boxes: &[HorizonBox],
    relief_cfg: Option<&HorizonConfig>,
) -> HorizonVisuals {
    // Sol extérieur : teinte neutre proche du sol de la ville, sans ombres portées.
    let outer_ground_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.34, 0.30),
        perceptual_roughness: 0.98,
        ..default()
    });
    commands.spawn((
        Name::new("Outer Ground"),
        Mesh3d(meshes.add(super::to_mesh(outer_ground_mesh(ground, water)))),
        MeshMaterial3d(outer_ground_mat),
        NotShadowCaster,
    ));

    // Bâtiments lointains : un maillage par cellule. Une entité par boîte (près de 10 000) coûtait
    // plus cher au processeur que les triangles à la carte graphique, surtout vu d'avion.
    if !horizon_boxes.is_empty() {
        let box_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.76, 0.72, 0.65),
            perceptual_roughness: 0.95,
            ..default()
        });
        let mut cells: HashMap<(i32, i32), Vec<&HorizonBox>> = HashMap::new();
        for b in horizon_boxes {
            let cx = (b.center[0] / HORIZON_CELL_SIZE).floor() as i32;
            let cz = (b.center[1] / HORIZON_CELL_SIZE).floor() as i32;
            cells.entry((cx, cz)).or_default().push(b);
        }
        for ((cx, cz), list) in cells {
            let center = cell_center(cx, cz, HORIZON_CELL_SIZE);
            commands.spawn((
                Name::new(format!("Horizon Cell {cx},{cz}")),
                LodCell {
                    center,
                    kind: LodKind::Horizon,
                    visible: true,
                },
                Mesh3d(meshes.add(super::to_mesh(boxes_mesh(&list)))),
                MeshMaterial3d(box_mat.clone()),
                Visibility::Visible,
                NotShadowCaster,
            ));
        }
    }

    let relief = relief_cfg.map(|cfg| {
        let mat = materials.add(StandardMaterial {
            base_color: Color::srgb(cfg.color[0], cfg.color[1], cfg.color[2]),
            unlit: true,
            fog_enabled: false,
            ..default()
        });
        commands.spawn((
            Name::new("Horizon Relief"),
            HorizonReliefTag,
            Mesh3d(meshes.add(super::to_mesh(build_relief_mesh(cfg)))),
            MeshMaterial3d(mat.clone()),
            NotShadowCaster,
        ));
        (mat, cfg.color)
    });

    let lights_data = distant_lights_mesh(horizon_boxes);
    let lights = (!lights_data.is_empty()).then(|| {
        let mat = materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba::BLACK),
            unlit: true,
            fog_enabled: false,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        commands.spawn((
            Name::new("Distant Lights"),
            DistantLights,
            Mesh3d(meshes.add(super::to_mesh(lights_data))),
            MeshMaterial3d(mat.clone()),
            Visibility::Hidden,
            NotShadowCaster,
        ));
        mat
    });

    HorizonVisuals { relief, lights }
}

/// Met à jour la visibilité des cellules LOD d'après la distance à la caméra et la portée de vue,
/// avec 24 m d'hystérésis.
pub fn update_lod_cells(
    reach: Res<ViewReach>,
    kit: Res<super::kit::KitReach>,
    camera: Query<(&Transform, &Projection), crate::core::MainCamera>,
    mut cells: Query<(
        &mut LodCell,
        &mut Visibility,
        Option<(&mut FarMesh, &mut Mesh3d)>,
    )>,
) {
    let Ok((cam, projection)) = camera.single() else {
        return;
    };
    let zoom = camera_zoom(projection);
    let cam_xz = Vec2::new(cam.translation.x, cam.translation.z);
    let building_dist = reach.0 + BUILDING_LOD_MARGIN;
    let detail_dist = DETAIL_LOD_DIST.min(building_dist);
    let roof_dist = ROOF_DETAIL_DIST.min(building_dist);
    for (mut cell, mut vis, swap) in &mut cells {
        let flat = cam_xz.distance(cell.center);
        let eye = eye_distance(flat, cam.translation.y);
        let (dist, limit) = match cell.kind {
            LodKind::Detail | LodKind::DetailLight | LodKind::Rail(_) => (eye, detail_dist),
            LodKind::Small(h) => (eye, (small_reach(h) / zoom).min(detail_dist)),
            LodKind::RoofDetail => (eye, roof_dist),
            LodKind::Buildings | LodKind::Horizon => (flat, building_dist),
        };
        let mut want = step_lod_hysteresis(cell.visible, dist, limit, LOD_HYSTERESIS);
        if let LodKind::Rail(c) = cell.kind {
            want &= !super::dressing::shown(c, cam.translation.to_array(), kit.0);
        }
        if want != cell.visible {
            cell.visible = want;
            *vis = if want {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        }
        // `visible` de la règle d'hystérésis = « le maillage complet est affiché ».
        if let Some((mut swap, mut mesh)) = swap {
            let near = step_lod_hysteresis(!swap.shown, dist * zoom, FAR_MESH_DIST, LOD_HYSTERESIS);
            if near == swap.shown {
                swap.shown = !near;
                mesh.0 = if near { &swap.near } else { &swap.far }.clone();
            }
        }
    }
}

/// Cache le relief lointain en qualité Basse / Moyenne (brouillard plus proche), et le montre
/// en Haute / Ultra.
///
/// Vu d'en haut, son socle dessinerait un trait sombre au-dessus de la brume : il s'enfonce dans le
/// sol à mesure que la caméra monte, et seules les collines dépassent encore.
pub fn update_relief_visibility(
    quality: Res<Quality>,
    camera: Query<&Transform, (crate::core::MainCamera, Without<HorizonReliefTag>)>,
    mut reliefs: Query<(&mut Visibility, &mut Transform), With<HorizonReliefTag>>,
) {
    let height = camera.single().map_or(0.0, |c| c.translation.y);
    let base = crate::city::profile()
        .horizon
        .as_ref()
        .map_or(0.0, |h| h.base_height);
    let sunk = ((height - 8.0) / 30.0).clamp(0.0, 1.0) * -base;
    let want = if hdr_on(*quality) {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for (mut v, mut tf) in &mut reliefs {
        v.set_if_neq(want);
        if tf.translation.y != sunk {
            tf.translation.y = sunk;
        }
    }
}

/// Marqueur du ruban de relief (pour le masquer quand le brouillard est court).
#[derive(Component)]
pub struct HorizonReliefTag;

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::city::HorizonRidge;

    #[test]
    fn outer_ground_leaves_holes_for_the_map_ground_and_the_water() {
        let square = |x: f32, z: f32, side: f32| Area {
            outer: vec![[x, z], [x, z + side], [x + side, z + side], [x + side, z]],
            holes: vec![],
        };
        let d = outer_ground_mesh(
            &[square(-100.0, -100.0, 200.0)],
            &[square(500.0, 0.0, 100.0)],
        );
        let area: f32 = d
            .positions
            .chunks(3)
            .map(|t| {
                let (a, b, c) = (t[0], t[1], t[2]);
                ((b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2])).abs() / 2.0
            })
            .sum();
        let e = 2.0 * OUTER_GROUND_EXTENT;
        let expected = e * e - 200.0 * 200.0 - 100.0 * 100.0;
        assert!(
            (area - expected).abs() / expected < 1e-4,
            "{area} / {expected}"
        );
        assert!(d.positions.iter().all(|p| p[1] == OUTER_GROUND_Y));
    }

    #[test]
    fn street_details_are_far_away_from_a_plane() {
        assert_eq!(eye_distance(50.0, 1.8), 50.0, "dans la rue, rien ne change");
        assert_eq!(eye_distance(50.0, STREET_LEVEL), 50.0);
        assert!(eye_distance(0.0, 400.0) > DETAIL_LOD_DIST + LOD_HYSTERESIS);
        assert!(eye_distance(0.0, 400.0) < ROOF_DETAIL_DIST);
    }

    #[test]
    fn a_far_building_is_a_box_with_four_walls_and_a_roof() {
        let b = HorizonBox {
            center: [100.0, -40.0],
            size: [20.0, 8.0],
            yaw: 0.5,
            height: 12.0,
        };
        let d = boxes_mesh(&[&b, &b]);
        assert_eq!(d.triangle_count(), 2 * 10);
        for (p, n) in d.positions.iter().zip(&d.normals) {
            assert!(p[1] == 0.0 || p[1] == 12.0);
            // Chaque normale regarde vers le dehors.
            let out = Vec3::from(*p) - Vec3::new(100.0, 6.0, -40.0);
            assert!(out.dot(Vec3::from(*n)) > 0.0, "{p:?} {n:?}");
        }
        let reach = d.positions.iter().map(|p| {
            let q = Vec2::new(p[0] - 100.0, p[2] + 40.0);
            q.length()
        });
        let half = 10.0_f32.hypot(4.0);
        assert!(reach.into_iter().all(|r| (r - half).abs() < 1e-3));
    }

    #[test]
    fn hysteresis_prevents_oscillation_around_threshold() {
        let show = 230.0;
        let hyst = 24.0;
        assert!(!step_lod_hysteresis(false, 235.0, show, hyst));
        assert!(step_lod_hysteresis(false, 229.0, show, hyst));
        assert!(step_lod_hysteresis(true, 235.0, show, hyst));
        assert!(step_lod_hysteresis(true, 253.0, show, hyst));
        assert!(!step_lod_hysteresis(true, 255.0, show, hyst));
    }

    #[test]
    fn a_scope_brings_things_closer_but_a_wide_view_changes_nothing() {
        assert_eq!(zoom_factor(LOD_FOV), 1.0);
        assert_eq!(zoom_factor(64_f32.to_radians()), 1.0);
        let scope = zoom_factor(11_f32.to_radians());
        assert!((0.15..0.20).contains(&scope), "{scope}");
    }

    #[test]
    fn small_things_vanish_before_big_ones() {
        assert_eq!(
            small_reach(0.3),
            SMALL_LOD_MIN,
            "un sac reste visible de près"
        );
        assert!(small_reach(0.9) < small_reach(1.4));
        assert_eq!(
            small_reach(2.6),
            DETAIL_LOD_DIST,
            "un panneau suit le décor fin"
        );
        assert!(small_reach(1.05) + LOD_HYSTERESIS < DETAIL_LOD_DIST);
    }

    #[test]
    fn ridge_peaks_at_azimuth_and_drops_to_base_outside_span() {
        let cfg = HorizonConfig {
            distance: 1800.0,
            base_height: 10.0,
            color: [0.3; 3],
            ridges: vec![HorizonRidge {
                azimuth_deg: 90.0,
                span_deg: 30.0,
                height: 60.0,
            }],
        };
        assert!((ridge_height_at(&cfg, 90.0_f32.to_radians()) - 70.0).abs() < 1e-4);
        assert!((ridge_height_at(&cfg, 180.0_f32.to_radians()) - 10.0).abs() < 1e-4);
        let mesh = build_relief_mesh(&cfg);
        assert_eq!(mesh.triangle_count(), RELIEF_SEGMENTS * 2);
    }

    #[test]
    fn distant_lights_only_emit_at_stride_with_crossed_quads() {
        let boxes: Vec<HorizonBox> = (0..10)
            .map(|i| HorizonBox {
                center: [800.0 + i as f32 * 20.0, 0.0],
                size: [10.0, 8.0],
                yaw: 0.0,
                height: 9.0,
            })
            .collect();
        let mesh = distant_lights_mesh(&boxes);
        // 10 boîtes avec stride 4 → indices 0, 4, 8 (3 lumières × 2 quads = 6 quads = 12 triangles).
        assert_eq!(mesh.triangle_count(), 12);
        assert_eq!(mesh.colors.len(), mesh.positions.len());
    }
}
