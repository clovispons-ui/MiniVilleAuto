//! Routes réalistes (P27), géométrie pure sans Bevy : chaussée, trottoirs, bordures, marquages.
//!
//! - La chaussée est l'union des routes élargies de leur demi-largeur (`geo::Buffer`).
//! - Les trottoirs sont une bande de `SIDEWALK_W` m autour de la chaussée, plus les chemins
//!   piétons OSM, moins la chaussée et l'eau. Ils ne traversent donc jamais une rue.
//! - Les marquages sont des quads blancs posés juste au-dessus de l'asphalte, coupés aux
//!   carrefours.
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Les points 2D sont `[x, z]`.

use std::collections::HashMap;

use geo::{BooleanOps, Buffer, LineString, MultiLineString, MultiPolygon, Polygon};
use mapgen::lanes::{lanes, parks, stop_line};
use mapgen::types::{Area, GraphPoint, Road, RoadGraph};

use super::geometry::MeshData;

/// Côté d'un chunk de route (m) : plus grand que celui des bâtiments, le sol plat se découpe
/// bien et on garde peu de meshes (4 par chunk : asphalte, trottoir, bordure, marquages).
pub const ROAD_CHUNK: f32 = 200.0;
/// Marge autour d'un chunk pour y garder les routes voisines (≥ demi-largeur max + trottoir).
const CHUNK_MARGIN: f32 = 12.0;

/// Hauteur de l'asphalte, des marquages et du dessus des trottoirs (m).
pub const ROAD_Y: f32 = 0.02;
pub const MARK_Y: f32 = 0.035;
pub const CURB_H: f32 = 0.15;
/// Largeur d'un trottoir le long d'une rue, et d'un chemin piéton OSM (m).
const SIDEWALK_W: f32 = 2.0;
const FOOTWAY_W: f32 = 2.5;
/// Côté d'une répétition de texture (m) : UV en mètres, comme les façades.
pub const ASPHALT_TILE: f32 = 2.4;
pub const SIDEWALK_TILE: f32 = 1.8;
/// Classes de route sans trottoir (allées de parking, voies d'accès).
const NO_SIDEWALK: [&str; 1] = ["service"];

/// Largeur d'une ligne (m), tirets de l'axe : 3 m tracés, 5 m vides.
const LINE_W: f32 = 0.12;
const DASH: f32 = 3.0;
const DASH_GAP: f32 = 5.0;
/// Axe tracé sur les routes à double sens d'au moins cette largeur (m).
const CENTER_LINE_MIN_W: f32 = 6.0;
/// Lignes de rive : classes concernées, largeur minimale, retrait depuis le bord (m).
const EDGE_LINE_CLASSES: [&str; 3] = ["primary", "secondary", "tertiary"];
const EDGE_LINE_MIN_W: f32 = 8.0;
const EDGE_INSET: f32 = 0.3;
/// Marge ajoutée à la demi-largeur de la plus large rue d'un carrefour : pas de marquage dedans.
const JUNCTION_MARGIN: f32 = 1.0;
/// Zébras : largeur d'une bande, écart, longueur dans le sens de la rue (m).
const ZEBRA_W: f32 = 0.5;
const ZEBRA_GAP: f32 = 0.5;
const ZEBRA_LEN: f32 = 3.0;
/// Un passage OSM plus loin que cela du bord de la chaussée est ignoré (m).
const ZEBRA_SNAP: f32 = 3.0;
/// Épaisseur de la ligne d'arrêt aux feux (m).
const STOP_W: f32 = 0.4;

/// Quad horizontal : 4 coins `[x, z]` dans l'ordre du contour.
pub type Quad = [[f32; 2]; 4];

fn line(points: &[[f32; 2]]) -> LineString<f64> {
    points.iter().map(|p| (p[0] as f64, p[1] as f64)).collect()
}

fn ring_f64(ring: &[[f32; 2]]) -> LineString<f64> {
    let mut l = line(ring);
    l.close();
    l
}

/// Union des polylignes élargies de `half(largeur)`, regroupées par largeur.
fn buffered<'a>(
    lines: impl Iterator<Item = (&'a [[f32; 2]], f32)>,
    half: impl Fn(f32) -> f32,
) -> MultiPolygon<f64> {
    let mut by_width: HashMap<u32, Vec<LineString<f64>>> = HashMap::new();
    for (points, width) in lines.filter(|(p, _)| p.len() >= 2) {
        by_width
            .entry(width.to_bits())
            .or_default()
            .push(line(points));
    }
    by_width
        .into_iter()
        .map(|(w, l)| MultiLineString(l).buffer(half(f32::from_bits(w)) as f64))
        .fold(MultiPolygon(Vec::new()), |acc, mp| acc.union(&mp))
}

/// Anneaux (avec trous) → polygones `geo`, unis un à un (deux qui se chevauchent restent pleins).
pub fn union_of(areas: &[Area]) -> MultiPolygon<f64> {
    areas
        .iter()
        .map(|a| {
            Polygon::new(
                ring_f64(&a.outer),
                a.holes.iter().map(|h| ring_f64(h)).collect(),
            )
        })
        .fold(MultiPolygon(Vec::new()), |acc, p| acc.union(&p))
}

/// Chaussée et trottoirs, en polygones 2D. `plazas` : places et trottoirs larges, pavés comme les
/// trottoirs.
pub fn road_areas(
    roads: &[Road],
    footways: &[Vec<[f32; 2]>],
    plazas: &[Area],
    water: &[Area],
) -> (MultiPolygon<f64>, MultiPolygon<f64>) {
    let asphalt = buffered(roads.iter().map(|r| (r.points.as_slice(), r.width)), |w| {
        w / 2.0
    });
    let outer = buffered(
        roads
            .iter()
            .filter(|r| !NO_SIDEWALK.contains(&r.class.as_str()))
            .map(|r| (r.points.as_slice(), r.width)),
        |w| w / 2.0 + SIDEWALK_W,
    );
    let paths = buffered(footways.iter().map(|f| (f.as_slice(), FOOTWAY_W)), |w| {
        w / 2.0
    });
    let water = MultiPolygon(
        water
            .iter()
            .map(|a| {
                Polygon::new(
                    ring_f64(&a.outer),
                    a.holes.iter().map(|h| ring_f64(h)).collect(),
                )
            })
            .collect(),
    );
    let sidewalk = outer
        .union(&paths)
        .union(&union_of(plazas))
        .difference(&asphalt)
        .difference(&water);
    (asphalt, sidewalk)
}

/// Chunk de route `(cx, cz)` qui contient `p` (grille de `ROAD_CHUNK` m).
pub fn road_chunk_of(p: [f32; 2]) -> (i32, i32) {
    (
        (p[0] / ROAD_CHUNK).floor() as i32,
        (p[1] / ROAD_CHUNK).floor() as i32,
    )
}

/// Vrai si la boîte englobante de `points` touche le carré `[x0, x1] × [z0, z1]`.
fn touches(points: &[[f32; 2]], x0: f32, x1: f32, z0: f32, z1: f32) -> bool {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in points {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    lo[0] <= x1 && hi[0] >= x0 && lo[1] <= z1 && hi[1] >= z0
}

/// Chaussée et trottoirs découpés par chunk de route. Chaque chunk est calculé avec les
/// seules routes qui le touchent (avec une marge), puis coupé au carré du chunk : beaucoup
/// plus rapide qu'une union de toute la ville découpée ensuite.
pub fn areas_by_chunk(
    roads: &[Road],
    footways: &[Vec<[f32; 2]>],
    plazas: &[Area],
    water: &[Area],
) -> HashMap<(i32, i32), (MultiPolygon<f64>, MultiPolygon<f64>)> {
    // Toutes les cellules couvertes par la boîte de chaque segment (un long segment peut
    // traverser un chunk sans y avoir de sommet).
    let mut cells: Vec<(i32, i32)> = Vec::new();
    let rings = plazas.iter().map(|a| {
        let mut r = a.outer.clone();
        r.extend(a.outer.first().copied());
        r
    });
    let plaza_lines: Vec<Vec<[f32; 2]>> = rings.collect();
    for line in roads
        .iter()
        .map(|r| &r.points)
        .chain(footways)
        .chain(&plaza_lines)
    {
        for w in line.windows(2) {
            let (lo, hi) = (road_chunk_of(w[0]), road_chunk_of(w[1]));
            for cx in lo.0.min(hi.0)..=lo.0.max(hi.0) {
                for cz in lo.1.min(hi.1)..=lo.1.max(hi.1) {
                    cells.push((cx, cz));
                }
            }
        }
    }
    cells.sort_unstable();
    cells.dedup();
    let mut out = HashMap::new();
    for (cx, cz) in cells {
        let (x0, z0) = (cx as f32 * ROAD_CHUNK, cz as f32 * ROAD_CHUNK);
        let (x1, z1) = (x0 + ROAD_CHUNK, z0 + ROAD_CHUNK);
        let m = CHUNK_MARGIN;
        let near = |pts: &[[f32; 2]]| touches(pts, x0 - m, x1 + m, z0 - m, z1 + m);
        let local_roads: Vec<Road> = roads.iter().filter(|r| near(&r.points)).cloned().collect();
        let local_paths: Vec<Vec<[f32; 2]>> =
            footways.iter().filter(|f| near(f)).cloned().collect();
        let local_water: Vec<Area> = water.iter().filter(|w| near(&w.outer)).cloned().collect();
        let local_plazas: Vec<Area> = plazas.iter().filter(|a| near(&a.outer)).cloned().collect();
        let (asphalt, sidewalk) =
            road_areas(&local_roads, &local_paths, &local_plazas, &local_water);
        let square = geo::Rect::new((x0 as f64, z0 as f64), (x1 as f64, z1 as f64)).to_polygon();
        out.insert(
            (cx, cz),
            (
                asphalt.intersection(&square),
                sidewalk.intersection(&square),
            ),
        );
    }
    out
}

/// Anneau `geo` (fermé) → points `[x, z]` sans le point de fermeture.
fn ring_points(l: &LineString<f64>) -> Vec<[f32; 2]> {
    let mut pts: Vec<[f32; 2]> = l.coords().map(|c| [c.x as f32, c.y as f32]).collect();
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    pts
}

/// Aire signée (formule du lacet) dans le plan `[x, z]`. Négative pour un anneau
/// anti-horaire vu de dessus (convention de `mapgen` et de `add_walls`).
fn signed_area(ring: &[[f32; 2]]) -> f32 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        / 2.0
}

/// Surfaces horizontales de `mp` à la hauteur `y` (triangulées par earcut, trous compris).
pub fn add_area(d: &mut MeshData, mp: &MultiPolygon<f64>, y: f32) {
    for p in mp {
        let holes: Vec<Vec<[f32; 2]>> = p.interiors().iter().map(ring_points).collect();
        d.add_flat_polygon(&ring_points(p.exterior()), &holes, y);
    }
}

/// Bordures : une paroi verticale de 0 à `h` sur chaque contour de `mp`, tournée vers
/// l'extérieur de la surface (vers la chaussée pour un trottoir).
pub fn add_curbs(d: &mut MeshData, mp: &MultiPolygon<f64>, h: f32) {
    for p in mp {
        // `add_walls` met la face visible à droite du sens de parcours : extérieur dans le
        // sens anti-horaire vu de dessus (aire < 0), trous dans l'autre sens (aire > 0).
        let rings =
            std::iter::once((p.exterior(), false)).chain(p.interiors().iter().map(|r| (r, true)));
        for (ring, hole) in rings {
            let mut pts = ring_points(ring);
            if (signed_area(&pts) > 0.0) != hole {
                pts.reverse();
            }
            d.add_walls_between(&pts, 0.0, h);
        }
    }
}

/// UV en mètres, projetés d'en haut : `[x, z] / tile`. Les morceaux qui se touchent
/// d'un chunk à l'autre tombent sur les mêmes texels (pas de couture visible).
pub fn planar_uvs(d: &mut MeshData, tile: f32) {
    d.uvs = d
        .positions
        .iter()
        .map(|p| [p[0] / tile, p[2] / tile])
        .collect();
}

/// Ajoute un quad horizontal à la hauteur `y`.
pub fn add_quad(d: &mut MeshData, q: &Quad, y: f32) {
    let p = |i: usize| [q[i][0], y, q[i][1]];
    let up = [0.0, 1.0, 0.0];
    d.push_triangle([p(0), p(1), p(2)], up);
    d.push_triangle([p(0), p(2), p(3)], up);
}

/// Carrefours (nœuds de degré ≥ 3) : position et rayon sans marquage.
pub fn junctions(graph: &RoadGraph) -> Vec<([f32; 2], f32)> {
    let mut deg = vec![(0u32, 0.0f32); graph.nodes.len()];
    for e in &graph.edges {
        for n in [e.a, e.b] {
            let d = &mut deg[n as usize];
            *d = (d.0 + 1, d.1.max(e.width));
        }
    }
    graph
        .nodes
        .iter()
        .zip(deg)
        .filter(|(_, (n, _))| *n >= 3)
        .map(|(p, (_, w))| (*p, w / 2.0 + JUNCTION_MARGIN))
        .collect()
}

pub(super) fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn lerp(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Morceaux d'une polyligne : `dash` m tracés puis `gap` m vides, la période suit la longueur
/// cumulée. Avec `gap = 0`, trait continu coupé en morceaux de `dash` m. Un morceau ne
/// déborde jamais d'un segment (il reste droit).
pub fn dash_pieces(points: &[[f32; 2]], dash: f32, gap: f32) -> Vec<([f32; 2], [f32; 2])> {
    let period = dash + gap;
    let mut out = Vec::new();
    let mut s0 = 0.0;
    for w in points.windows(2) {
        let len = dist(w[0], w[1]);
        if len < 1e-4 {
            continue;
        }
        let mut k = (s0 / period).floor();
        loop {
            let (p0, p1) = (k * period, k * period + dash);
            if p0 >= s0 + len {
                break;
            }
            let (t0, t1) = (p0.max(s0), p1.min(s0 + len));
            if t1 - t0 > 0.05 {
                out.push((
                    lerp(w[0], w[1], (t0 - s0) / len),
                    lerp(w[0], w[1], (t1 - s0) / len),
                ));
            }
            k += 1.0;
        }
        s0 += len;
    }
    out
}

/// Rectangle de largeur `w` autour du segment `a` → `b` décalé de `offset` m sur sa gauche
/// (normale `(-dz, dx)`).
fn offset_quad(a: [f32; 2], b: [f32; 2], offset: f32, w: f32) -> Quad {
    let len = dist(a, b).max(1e-6);
    let n = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
    let at = |p: [f32; 2], o: f32| [p[0] + n[0] * o, p[1] + n[1] * o];
    let (lo, hi) = (offset - w / 2.0, offset + w / 2.0);
    [at(a, lo), at(b, lo), at(b, hi), at(a, hi)]
}

/// Axe discontinu et lignes de rive de toutes les routes, coupés aux carrefours.
pub fn road_lines(roads: &[Road], junctions: &[([f32; 2], f32)]) -> Vec<Quad> {
    let clear = |a: [f32; 2], b: [f32; 2]| {
        junctions
            .iter()
            .all(|&(j, r)| dist(a, j) > r && dist(b, j) > r)
    };
    let mut out = Vec::new();
    for r in roads {
        // Les voies du trafic. Une rue où l'on se gare garde la place du stationnement.
        let plan = lanes(r.width, r.oneway, parks(&r.class, r.width, r.oneway));
        if !r.oneway && r.width >= CENTER_LINE_MIN_W {
            // Ligne continue entre deux sens à plusieurs voies : on double de son côté.
            let (dash, gap) = if plan.offsets.len() > 1 {
                (2.0, 0.0)
            } else {
                (DASH, DASH_GAP)
            };
            for (a, b) in dash_pieces(&r.points, dash, gap) {
                if clear(a, b) {
                    out.push(offset_quad(a, b, 0.0, LINE_W));
                }
            }
        }
        // Tirets entre deux voies de même sens, de chaque côté de l'axe à double sens.
        for off in plan.dividers() {
            for (a, b) in dash_pieces(&r.points, DASH, DASH_GAP) {
                if clear(a, b) {
                    out.push(offset_quad(a, b, off, LINE_W));
                    if !r.oneway {
                        out.push(offset_quad(a, b, -off, LINE_W));
                    }
                }
            }
        }
        if EDGE_LINE_CLASSES.contains(&r.class.as_str()) && r.width >= EDGE_LINE_MIN_W {
            let side = r.width / 2.0 - EDGE_INSET;
            for (a, b) in dash_pieces(&r.points, 2.0, 0.0) {
                if clear(a, b) {
                    out.push(offset_quad(a, b, side, LINE_W));
                    out.push(offset_quad(a, b, -side, LINE_W));
                }
            }
        }
    }
    out
}

/// Projection de `p` sur le segment `a` → `b` : (point, distance).
pub(super) fn project(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> ([f32; 2], f32) {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let l2 = (dx * dx + dz * dz).max(1e-9);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / l2).clamp(0.0, 1.0);
    let c = lerp(a, b, t);
    (c, dist(p, c))
}

/// Bandes d'un passage piéton en `p` : parallèles à la rue la plus proche, réparties sur
/// sa largeur. Vide si aucune chaussée n'est assez proche.
pub fn zebra(roads: &[Road], p: [f32; 2]) -> Vec<Quad> {
    let best = roads
        .iter()
        .flat_map(|r| r.points.windows(2).map(move |w| (w[0], w[1], r.width)))
        .map(|(a, b, w)| (project(p, a, b), a, b, w))
        .min_by(|x, y| x.0.1.total_cmp(&y.0.1));
    let Some(((c, d), a, b, width)) = best else {
        return Vec::new();
    };
    if d > width / 2.0 + ZEBRA_SNAP {
        return Vec::new();
    }
    let len = dist(a, b).max(1e-6);
    let t = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
    let usable = width - 2.0 * EDGE_INSET;
    let count = ((usable + ZEBRA_GAP) / (ZEBRA_W + ZEBRA_GAP))
        .floor()
        .max(0.0) as usize;
    let span = count as f32 * (ZEBRA_W + ZEBRA_GAP) - ZEBRA_GAP;
    let half = ZEBRA_LEN / 2.0;
    (0..count)
        .map(|i| {
            let off = -span / 2.0 + ZEBRA_W / 2.0 + i as f32 * (ZEBRA_W + ZEBRA_GAP);
            // Bande centrée sur l'axe décalé de `off`, longue de ZEBRA_LEN dans le sens de la rue.
            let s = [c[0] - t[0] * half, c[1] - t[1] * half];
            let e = [c[0] + t[0] * half, c[1] + t[1] * half];
            offset_quad(s, e, off, ZEBRA_W)
        })
        .collect()
}

/// Point et direction (unitaire) à la distance `s` le long de la polyligne.
pub(super) fn point_at(points: &[[f32; 2]], s: f32) -> Option<([f32; 2], [f32; 2])> {
    let mut left = s;
    for w in points.windows(2) {
        let len = dist(w[0], w[1]);
        if len < 1e-4 {
            continue;
        }
        if left <= len {
            let t = [(w[1][0] - w[0][0]) / len, (w[1][1] - w[0][1]) / len];
            return Some((lerp(w[0], w[1], left / len), t));
        }
        left -= len;
    }
    None
}

/// Lignes d'arrêt aux feux : sur chaque rue qui arrive au nœud du feu, en travers des voies
/// entrantes (à droite du sens de circulation), juste avant le carrefour.
pub fn stop_lines(graph: &RoadGraph, signals: &[GraphPoint]) -> Vec<Quad> {
    let mut out = Vec::new();
    for s in signals {
        let edges: Vec<_> = graph
            .edges
            .iter()
            .filter(|e| e.a == s.node || e.b == s.node)
            .collect();
        let widest = edges.iter().map(|e| e.width).fold(0.0, f32::max);
        for e in edges {
            // Sens unique a → b : personne n'arrive au nœud par `a`.
            if e.oneway && e.a == s.node {
                continue;
            }
            let mut pts = e.points.clone();
            if e.b == s.node {
                pts.reverse();
            }
            let back = stop_line(widest);
            let Some((q, t)) = point_at(&pts, back) else {
                continue;
            };
            // On roule vers le nœud (sens -t) : la droite de -t est (t.z, -t.x).
            let right = [t[1], -t[0]];
            let half = e.width / 2.0 - EDGE_INSET;
            let (o0, o1) = if e.oneway { (-half, half) } else { (0.0, half) };
            let at = |o: f32, l: f32| {
                [
                    q[0] + right[0] * o + t[0] * l,
                    q[1] + right[1] * o + t[1] * l,
                ]
            };
            let h = STOP_W / 2.0;
            out.push([at(o0, -h), at(o1, -h), at(o1, h), at(o0, h)]);
        }
    }
    out
}

/// Centre d'un quad (moyenne des coins), pour choisir son chunk.
pub fn quad_center(q: &Quad) -> [f32; 2] {
    let s = q.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
    [s[0] / 4.0, s[1] / 4.0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::Area as _;
    use mapgen::types::RoadEdge;

    fn road(points: Vec<[f32; 2]>, width: f32, class: &str, oneway: bool) -> Road {
        Road {
            id: 1,
            nodes: Vec::new(),
            points,
            class: class.to_string(),
            name: None,
            oneway,
            width,
        }
    }

    #[test]
    fn dashes_follow_arc_length_across_bends() {
        // L de 4 m + 6 m, tirets 3 / 5 : [0,3] puis [8,10] (sur le 2e segment).
        let pts = [[0.0, 0.0], [4.0, 0.0], [4.0, 6.0]];
        let d = dash_pieces(&pts, 3.0, 5.0);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0], ([0.0, 0.0], [3.0, 0.0]));
        assert_eq!(d[1], ([4.0, 4.0], [4.0, 6.0]));
        // Trait continu : la polyligne entière est couverte, coupée aux sommets.
        let total: f32 = dash_pieces(&pts, 2.0, 0.0)
            .iter()
            .map(|(a, b)| dist(*a, *b))
            .sum();
        assert!((total - 10.0).abs() < 1e-4);
    }

    #[test]
    fn lines_are_cut_at_junctions() {
        let r = road(vec![[0.0, 0.0], [40.0, 0.0]], 8.0, "primary", false);
        let free = road_lines(std::slice::from_ref(&r), &[]);
        let cut = road_lines(&[r], &[([0.0, 0.0], 5.0)]);
        assert!(cut.len() < free.len());
        for q in &cut {
            assert!(q.iter().all(|p| p[0] > 4.0), "marquage dans le carrefour");
        }
        // Axe + 2 rives sur une primaire de 8 m ; rien sur une rue à sens unique de 3 m.
        let narrow = road(vec![[0.0, 0.0], [40.0, 0.0]], 3.0, "residential", true);
        assert!(road_lines(&[narrow], &[]).is_empty());
    }

    /// Un tiret sépare chaque paire de voies de même sens, et l'axe devient continu.
    #[test]
    fn lanes_of_the_same_way_are_marked() {
        let line = vec![[0.0, 0.0], [80.0, 0.0]];
        let at = |r: Road, z: f32| {
            road_lines(&[r], &[])
                .iter()
                .filter(|q| (quad_center(q)[1] - z).abs() < 0.05)
                .count()
        };
        let avenue = || road(line.clone(), 12.0, "primary", false);
        assert_eq!(at(avenue(), 0.0), 40, "axe continu");
        for z in lanes(12.0, false, false).dividers() {
            assert_eq!(at(avenue(), z), 10, "tirets en {z}");
            assert_eq!(at(avenue(), -z), 10, "tirets en {}", -z);
        }
        assert_eq!(at(road(line.clone(), 6.0, "primary", true), 0.0), 10);
        // Rue résidentielle bordée de voitures garées : une seule file, rien à séparer.
        assert!(road_lines(&[road(line.clone(), 6.0, "residential", true)], &[]).is_empty());
    }

    #[test]
    fn zebra_stripes_run_along_the_road() {
        // Rue nord-sud de 6 m : bandes longues en z, réparties en x sur la chaussée.
        let r = road(vec![[0.0, -50.0], [0.0, 50.0]], 6.0, "residential", false);
        let z = zebra(std::slice::from_ref(&r), [1.0, 0.0]);
        assert_eq!(z.len(), 5); // (5,4 + 0,5) / 1,0
        for q in &z {
            let (dx, dz) = (q[1][0] - q[0][0], q[1][1] - q[0][1]);
            assert!(dx.abs() < 1e-4 && (dz.abs() - ZEBRA_LEN).abs() < 1e-4);
            assert!(q.iter().all(|p| p[0].abs() <= 3.0));
        }
        assert!(zebra(&[r], [20.0, 0.0]).is_empty(), "trop loin de la rue");
    }

    #[test]
    fn stop_line_sits_on_the_incoming_lane() {
        // Feu au nœud 0 (origine), rue vers l'est. On arrive en roulant vers l'ouest :
        // voie de droite = côté nord (z < 0).
        let graph = RoadGraph {
            nodes: vec![[0.0, 0.0], [50.0, 0.0]],
            edges: vec![RoadEdge {
                a: 0,
                b: 1,
                points: vec![[0.0, 0.0], [50.0, 0.0]],
                length: 50.0,
                name: None,
                oneway: false,
                width: 6.0,
                class: "residential".into(),
            }],
        };
        let lines = stop_lines(
            &graph,
            &[GraphPoint {
                pos: [0.0; 2],
                node: 0,
            }],
        );
        assert_eq!(lines.len(), 1);
        let c = quad_center(&lines[0]);
        assert!(c[0] > 3.0 && c[1] < 0.0, "ligne au mauvais endroit : {c:?}");
    }

    #[test]
    fn sidewalk_borders_the_road_without_covering_it() {
        let r = road(vec![[0.0, 0.0], [100.0, 0.0]], 6.0, "residential", false);
        let (asphalt, sidewalk) = road_areas(&[r], &[], &[], &[]);
        // 100 × 6 m de chaussée + 2 demi-disques aux bouts (rayon 3).
        let a = asphalt.unsigned_area();
        assert!(
            (a - (600.0 + 9.0 * std::f64::consts::PI)).abs() < 5.0,
            "{a}"
        );
        assert!(sidewalk.intersection(&asphalt).unsigned_area() < 1.0);
        // Deux bandes de 2 m sur 100 m, plus les bouts arrondis.
        assert!(sidewalk.unsigned_area() > 400.0);
        // Bordures : normales tournées vers l'extérieur du trottoir (vers la rue au bord
        // intérieur, à z = ±3).
        let mut d = MeshData::default();
        add_curbs(&mut d, &sidewalk, CURB_H);
        let mut inner = 0;
        for (t, n) in d.positions.chunks(3).zip(d.normals.chunks(3)) {
            let (x, z) = ((t[0][0] + t[1][0] + t[2][0]) / 3.0, t[0][2]);
            if x > 10.0 && x < 90.0 && (z.abs() - 3.0).abs() < 0.01 && t[1][2] == z {
                inner += 1;
                assert!(z * n[0][2] < 0.0, "bordure tournée vers le trottoir");
            }
        }
        assert!(inner > 0);
    }

    #[test]
    fn plazas_are_paved_like_sidewalks_but_not_over_the_road() {
        let r = road(vec![[10.0, 0.0], [90.0, 0.0]], 10.0, "primary", false);
        // Place de 100 × 60 m centrée sur la rue : trottoir partout sauf la chaussée.
        let plaza = Area {
            outer: vec![[0.0, -30.0], [0.0, 30.0], [100.0, 30.0], [100.0, -30.0]],
            holes: vec![],
        };
        let (asphalt, sidewalk) = road_areas(
            std::slice::from_ref(&r),
            &[],
            std::slice::from_ref(&plaza),
            &[],
        );
        assert!(sidewalk.intersection(&asphalt).unsigned_area() < 1.0);
        // Chaussée : 80 × 10 m et deux demi-disques de rayon 5 aux bouts.
        let a = sidewalk.unsigned_area();
        let road = 800.0 + 25.0 * std::f64::consts::PI;
        assert!((a - (6000.0 - road)).abs() < 5.0, "{a}");
        // Découpée par chunk, la place est entière.
        let parts = areas_by_chunk(&[r], &[], &[plaza], &[]);
        let sum: f64 = parts.values().map(|p| p.1.unsigned_area()).sum();
        assert!((sum - a).abs() < 1.0, "{sum} / {a}");
    }

    #[test]
    fn chunks_split_and_uvs_in_meters() {
        let r = road(vec![[-50.0, 10.0], [350.0, 10.0]], 6.0, "service", false);
        let (asphalt, sidewalk) = road_areas(std::slice::from_ref(&r), &[], &[], &[]);
        assert!(
            sidewalk.0.is_empty(),
            "pas de trottoir le long d'une voie de service"
        );
        let parts = areas_by_chunk(&[r], &[], &[], &[]);
        assert_eq!(parts.len(), 3); // x de -53 à 353 : chunks -1, 0 et 1 (200 m)
        let sum: f64 = parts.values().map(|p| p.0.unsigned_area()).sum();
        assert!((sum - asphalt.unsigned_area()).abs() < 1.0);
        let mut d = MeshData::default();
        add_area(&mut d, &parts[&(0, 0)].0, ROAD_Y);
        planar_uvs(&mut d, 5.0);
        assert_eq!(d.uvs.len(), d.positions.len());
        for (p, uv) in d.positions.iter().zip(&d.uvs) {
            assert!((uv[0] * 5.0 - p[0]).abs() < 1e-4 && (uv[1] * 5.0 - p[2]).abs() < 1e-4);
        }
    }

    #[test]
    fn real_map_has_sidewalks_lines_and_zebras() {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let map: mapgen::types::MapFile = serde_json::from_str(&text).expect("map lisible");
        let parts = areas_by_chunk(&map.roads, &map.footways, &map.plazas, &map.water);
        let (road, side): (f64, f64) = parts
            .values()
            .map(|(a, s)| (a.unsigned_area(), s.unsigned_area()))
            .fold((0.0, 0.0), |t, x| (t.0 + x.0, t.1 + x.1));
        assert!(
            road > 50_000.0 && side > 30_000.0,
            "chaussée {road} m², trottoirs {side} m²"
        );
        // Pas de trottoir sur la chaussée, même d'un chunk à l'autre.
        for (a, s) in parts.values() {
            assert!(a.intersection(s).unsigned_area() < 1.0);
        }
        let zebras = map
            .crossings
            .iter()
            .filter(|c| !zebra(&map.roads, c.pos).is_empty())
            .count();
        assert!(zebras * 2 > map.crossings.len(), "{zebras} zébras posés");
        assert!(!road_lines(&map.roads, &junctions(&map.graph)).is_empty());
        assert!(!stop_lines(&map.graph, &map.traffic_signals).is_empty());
    }
}
