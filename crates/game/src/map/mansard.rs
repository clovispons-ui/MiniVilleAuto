//! Relief des immeubles haussmanniens (P84), sans Bevy : murs mitoyens, corniches saillantes,
//! balcons filants, combles à la Mansart avec lucarnes et cheminées.
//!
//! Un anneau est anti-horaire vu de dessus pour un contour, horaire pour une cour : dans les deux
//! cas, l'extérieur du bâtiment est à droite du sens de parcours (comme `add_walls`).

use std::collections::HashMap;

use mapgen::types::Building;

use super::balcony;
use super::bounds::in_ring;
use super::dressing::{Cell, cell_of};
use super::facade::{Band, CORNICE_V, STOREY_H, UPPER_BAY_W, grand_bands, upper_bays};
use super::geometry::MeshData;

/// Retrait du haut du brisis (pente raide) et du terrasson (pente douce), et hauteur du terrasson (m).
const STEEP_INSET: f32 = 1.15;
const TOP_INSET: f32 = 2.2;
const TOP_RISE: f32 = 0.8;
/// Pas de combles sous cette hauteur de mur (m) : garages, appentis.
pub const MIN_WALL_H: f32 = 9.0;
/// Corniche : saillie, hauteur de la moulure et du larmier (m).
const CORNICE_OUT: f32 = 0.42;
const CORNICE_MOULD: f32 = 0.32;
const CORNICE_DRIP: f32 = 0.16;
/// Un mur est mitoyen si un autre bâtiment commence à moins de cette distance (m).
const PARTY_GAP: f32 = 0.45;
/// Balcon filant : saillie, épaisseur de la dalle, longueur de mur minimale (m).
pub const BALCONY_OUT: f32 = 0.72;
pub const SLAB: f32 = 0.16;
/// Retrait d'un balcon filant aux deux bouts du mur (m).
const BALCONY_END: f32 = 0.25;
pub const BALCONY_MIN_WALL: f32 = 5.0;
/// Lucarnes : largeur, hauteur, recul de la face, marge au bout du mur (m).
const DORMER_W: f32 = 1.42;
const DORMER_H: f32 = 2.15;
const DORMER_BACK: f32 = 0.12;
const DORMER_MARGIN: f32 = 1.3;
/// Souches de cheminée sur les murs mitoyens : longueur, épaisseur, dépassement du toit (m).
const STACK: (f32, f32, f32) = (2.4, 0.55, 1.5);
const STACK_MIN_WALL: f32 = 5.0;
const POT_COLOR: [f32; 4] = [0.42, 0.16, 0.08, 1.0];
/// Côté d'une maille de la grille qui range les bâtiments (m).
const GRID: f32 = 25.0;

type P2 = [f32; 2];

/// Une arête : début, direction unitaire, longueur, normale sortante.
#[derive(Clone, Copy)]
struct Edge {
    a: P2,
    dir: P2,
    len: f32,
    n: P2,
}

impl Edge {
    fn of(ring: &[P2], i: usize) -> Option<Edge> {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        (len > 1e-3).then(|| {
            let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            Edge {
                a,
                dir,
                len,
                n: [-dir[1], dir[0]],
            }
        })
    }

    /// Point à `s` m du début, `out` m devant le mur, à la hauteur `y`.
    fn at(&self, s: f32, out: f32, y: f32) -> [f32; 3] {
        [
            self.a[0] + self.dir[0] * s + self.n[0] * out,
            y,
            self.a[1] + self.dir[1] * s + self.n[1] * out,
        ]
    }

    fn normal(&self, out: f32, up: f32) -> [f32; 3] {
        let l = out.hypot(up);
        [self.n[0] * out / l, up / l, self.n[1] * out / l]
    }

    fn along(&self, sign: f32) -> [f32; 3] {
        [self.dir[0] * sign, 0.0, self.dir[1] * sign]
    }
}

/// Contour puis cours d'un bâtiment.
fn rings(b: &Building) -> impl Iterator<Item = &Vec<P2>> {
    std::iter::once(&b.outer).chain(&b.holes)
}

/// Pour chaque bâtiment, chaque anneau et chaque arête : l'indice du bâtiment mitoyen, ou `None`
/// si le mur donne sur la rue ou une cour. Un voisin beaucoup plus bas ne compte pas.
pub fn party_walls(buildings: &[Building]) -> Vec<Vec<Vec<Option<usize>>>> {
    let cell = |p: P2| ((p[0] / GRID).floor() as i32, (p[1] / GRID).floor() as i32);
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, b) in buildings.iter().enumerate() {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in &b.outer {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        let (c0, c1) = (cell(lo), cell(hi));
        for x in c0.0..=c1.0 {
            for z in c0.1..=c1.1 {
                grid.entry((x, z)).or_default().push(i);
            }
        }
    }
    let inside =
        |b: &Building, p: P2| in_ring(&b.outer, p) && !b.holes.iter().any(|h| in_ring(h, p));
    let neighbour = |me: usize, p: P2| {
        let near = grid.get(&cell(p))?;
        near.iter().copied().find(|&j| {
            j != me && buildings[j].wall_h > 0.5 * buildings[me].wall_h && inside(&buildings[j], p)
        })
    };
    buildings
        .iter()
        .enumerate()
        .map(|(bi, b)| {
            rings(b)
                .map(|ring| {
                    (0..ring.len())
                        .map(|i| {
                            let e = Edge::of(ring, i)?;
                            let hits = [0.25, 0.5, 0.75].map(|t| {
                                let p = e.at(e.len * t, PARTY_GAP, 0.0);
                                neighbour(bi, [p[0], p[2]])
                            });
                            // Mitoyen si au moins deux des trois points touchent un voisin.
                            (hits.iter().flatten().count() >= 2)
                                .then(|| hits.iter().flatten().next().copied())
                                .flatten()
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

/// Recule chaque arête `i` de `ring` de `d[i]` m vers l'intérieur du bâtiment (négatif : vers
/// l'extérieur). Un sommet donne un sommet, donc les pans se relient sans trou.
pub fn inset(ring: &[P2], d: &[f32]) -> Vec<P2> {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let p = ring[i];
            let j = (i + n - 1) % n;
            let (Some(e), Some(f)) = (Edge::of(ring, j), Edge::of(ring, i)) else {
                return p;
            };
            let (de, df) = (d[j], d[i]);
            let cross = e.dir[0] * f.dir[1] - e.dir[1] * f.dir[0];
            if cross.abs() < 0.08 {
                // Arêtes presque alignées : la plus petite des deux distances.
                let k = if de.abs() < df.abs() { de } else { df };
                return [p[0] - f.n[0] * k, p[1] - f.n[1] * k];
            }
            // Intersection des deux droites décalées : v·n_e = -de et v·n_f = -df.
            let v = [
                (-de * f.n[1] + df * e.n[1]) / cross,
                (-df * e.n[0] + de * f.n[0]) / cross,
            ];
            // Angle très aigu : pointe bornée.
            let (l, max) = (v[0].hypot(v[1]), 3.0 * de.abs().max(df.abs()));
            let k = if l > max { max / l } else { 1.0 };
            [p[0] + v[0] * k, p[1] + v[1] * k]
        })
        .collect()
}

fn segments_cross(a: P2, b: P2, c: P2, d: P2) -> bool {
    let side = |p: P2, q: P2, r: P2| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// Vrai si les anneaux reculés `to` restent un bâtiment sain : aucune arête retournée, aucun
/// croisement, ni dans un anneau ni entre deux anneaux.
fn sound(from: &[Vec<P2>], to: &[Vec<P2>]) -> bool {
    let flipped = from.iter().zip(to).any(|(r, q)| {
        (0..r.len()).any(|i| {
            let j = (i + 1) % r.len();
            Edge::of(r, i).is_some_and(|e| {
                (q[j][0] - q[i][0]) * e.dir[0] + (q[j][1] - q[i][1]) * e.dir[1] < 0.02
            })
        })
    });
    if flipped {
        return false;
    }
    let segs: Vec<(P2, P2)> = to
        .iter()
        .flat_map(|q| (0..q.len()).map(|i| (q[i], q[(i + 1) % q.len()])))
        .collect();
    !(0..segs.len()).any(|i| {
        (i + 1..segs.len()).any(|j| segments_cross(segs[i].0, segs[i].1, segs[j].0, segs[j].1))
    })
}

/// Anneaux reculés de `d` m sur les arêtes libres (0 sur les mitoyennes), ou `None` si le bâtiment
/// est trop étroit.
fn inset_free(from: &[Vec<P2>], party: &[Vec<Option<usize>>], d: f32) -> Option<Vec<Vec<P2>>> {
    let to: Vec<Vec<P2>> = from
        .iter()
        .zip(party)
        .map(|(r, p)| {
            let dist: Vec<f32> = p
                .iter()
                .map(|p| if p.is_some() { 0.0 } else { d })
                .collect();
            inset(r, &dist)
        })
        .collect();
    sound(from, &to).then_some(to)
}

/// Couleurs (linéaires) des combles.
#[derive(Clone, Copy)]
pub struct Colors {
    /// Pierre des murs et de la corniche (alpha 1 : le shader n'y dessine pas de fenêtre).
    pub stone: [f32; 4],
    /// Murs de façade : l'alpha porte l'option de volets (`facade::style_alpha`).
    pub window: [f32; 4],
    pub zinc: [f32; 4],
}

const PLAIN_UV: [[f32; 2]; 4] = [[0.0, CORNICE_V]; 4];

/// Corniche saillante en haut des murs libres.
pub fn add_cornice(
    walls: &mut MeshData,
    roofs: &mut MeshData,
    b: &Building,
    party: &[Vec<Option<usize>>],
    c: Colors,
) {
    let h = b.wall_h;
    for (ring, party) in rings(b).zip(party) {
        let dist: Vec<f32> = party
            .iter()
            .map(|p| if p.is_some() { 0.0 } else { -CORNICE_OUT })
            .collect();
        let out = inset(ring, &dist);
        for i in 0..ring.len() {
            let (Some(e), None) = (Edge::of(ring, i), party[i]) else {
                continue;
            };
            let j = (i + 1) % ring.len();
            let at = |p: P2, y: f32| [p[0], y, p[1]];
            let (y0, y1) = (h - CORNICE_DRIP - CORNICE_MOULD, h - CORNICE_DRIP);
            let (a, z, oa, oz) = (ring[i], ring[j], out[i], out[j]);
            walls.push_quad(
                [at(a, y0), at(z, y0), at(oz, y1), at(oa, y1)],
                PLAIN_UV,
                e.normal(CORNICE_MOULD, -CORNICE_OUT),
                c.stone,
            );
            walls.push_quad(
                [at(oa, y1), at(oz, y1), at(oz, h), at(oa, h)],
                PLAIN_UV,
                e.normal(1.0, 0.0),
                c.stone,
            );
            roofs.push_quad(
                [at(oa, h), at(oz, h), at(z, h), at(a, h)],
                [[0.0; 2]; 4],
                [0.0, 1.0, 0.0],
                c.zinc,
            );
        }
    }
}

/// Étages (indices de `grand_bands`, 0 = rez-de-chaussée) des balcons filants d'un mur de
/// hauteur `wall_h` : le deuxième, et le dernier si l'immeuble a au moins cinq étages.
pub fn long_balcony_floors(wall_h: f32) -> Vec<usize> {
    let storeys = grand_bands(wall_h).iter().filter(|b| !b.cornice).count() - 1;
    [Some(2), (storeys >= 5).then_some(storeys)]
        .into_iter()
        .flatten()
        .filter(|&k| k <= storeys)
        .collect()
}

/// Hauteur du dessus de la dalle d'un balcon filant, à l'étage `floor`.
pub fn long_balcony_top(bands: &[Band], floor: usize) -> f32 {
    bands[floor].y0 + 0.10
}

/// Travées du garde-corps d'un balcon filant sur un mur de `len` m : (milieu, largeur).
pub fn rail_spans(len: f32) -> Vec<(f32, f32)> {
    let total = len - 2.0 * BALCONY_END;
    let n = (total / UPPER_BAY_W).round().max(1.0);
    (0..n as usize)
        .map(|k| (BALCONY_END + (k as f32 + 0.5) * total / n, total / n))
        .collect()
}

/// Balcons filants : au deuxième étage, et au dernier si l'immeuble a au moins cinq étages. La
/// dalle est en pierre (`walls`). Le garde-corps (texture à barreaux répétée) est rangé par case de
/// `dressing.rs` : `kit.rs` cache les cases proches et y met des garde-corps modélisés.
pub fn add_long_balconies(
    walls: &mut MeshData,
    rails: &mut HashMap<Cell, MeshData>,
    b: &Building,
    party: &[Option<usize>],
    c: Colors,
) {
    let bands = grand_bands(b.wall_h);
    let floors = long_balcony_floors(b.wall_h);
    for (i, shared) in party.iter().enumerate() {
        let (Some(e), None) = (Edge::of(&b.outer, i), shared) else {
            continue;
        };
        if e.len < BALCONY_MIN_WALL {
            continue;
        }
        for &k in &floors {
            let top = long_balcony_top(&bands, k);
            let (s0, s1, o) = (BALCONY_END, e.len - BALCONY_END, BALCONY_OUT);
            let y0 = top - SLAB;
            let quads = [
                (
                    [
                        e.at(s0, 0.0, top),
                        e.at(s1, 0.0, top),
                        e.at(s1, o, top),
                        e.at(s0, o, top),
                    ],
                    [0.0, 1.0, 0.0],
                ),
                (
                    [
                        e.at(s0, 0.0, y0 - 0.12),
                        e.at(s1, 0.0, y0 - 0.12),
                        e.at(s1, o, y0),
                        e.at(s0, o, y0),
                    ],
                    e.normal(0.12, -o),
                ),
                (
                    [
                        e.at(s0, o, y0),
                        e.at(s1, o, y0),
                        e.at(s1, o, top),
                        e.at(s0, o, top),
                    ],
                    e.normal(1.0, 0.0),
                ),
                (
                    [
                        e.at(s0, 0.0, y0 - 0.12),
                        e.at(s0, o, y0),
                        e.at(s0, o, top),
                        e.at(s0, 0.0, top),
                    ],
                    e.along(-1.0),
                ),
                (
                    [
                        e.at(s1, 0.0, y0 - 0.12),
                        e.at(s1, o, y0),
                        e.at(s1, o, top),
                        e.at(s1, 0.0, top),
                    ],
                    e.along(1.0),
                ),
            ];
            for (q, n) in quads {
                walls.push_quad(q, PLAIN_UV, n, c.stone);
            }
            let (r, y1) = (o - 0.05, top + balcony::RAIL_H);
            let v = balcony::RAIL_V;
            let mut rail = |a: (f32, f32), z: (f32, f32), n| {
                let (len, middle) = ((z.0 - a.0).hypot(z.1 - a.1), (a.0 + z.0) / 2.0);
                let u = len / balcony::WIDTH;
                // Même case que la pièce du kit : le milieu de la travée, sur la rampe.
                let [x, _, y] = e.at(middle.clamp(s0, s1), (a.1 + z.1) / 2.0, 0.0);
                rails.entry(cell_of([x, y])).or_default().push_quad(
                    [
                        e.at(a.0, a.1, top),
                        e.at(z.0, z.1, top),
                        e.at(z.0, z.1, y1),
                        e.at(a.0, a.1, y1),
                    ],
                    [[0.0, v], [u, v], [u, 0.0], [0.0, 0.0]],
                    n,
                    [1.0; 4],
                );
            };
            for (centre, width) in rail_spans(e.len) {
                let half = width / 2.0;
                rail((centre - half, r), (centre + half, r), e.normal(1.0, 0.0));
            }
            rail((s0, 0.0), (s0, r), e.along(-1.0));
            rail((s1, 0.0), (s1, r), e.along(1.0));
        }
    }
}

/// Les étages des combles d'un bâtiment, du haut des murs au dessus : anneaux et hauteur (m).
pub struct Tiers {
    /// Recul (m) du haut du brisis.
    lean: f32,
    pub levels: Vec<(Vec<Vec<P2>>, f32)>,
}

/// Combles de hauteur `height` posés sur `b`, ou `None` s'il est trop étroit.
pub fn tiers(b: &Building, party: &[Vec<Option<usize>>], height: f32) -> Option<Tiers> {
    let base: Vec<Vec<P2>> = rings(b).cloned().collect();
    let (lean, steep) = [STEEP_INSET, STEEP_INSET * 0.5]
        .into_iter()
        .find_map(|d| Some((d, inset_free(&base, party, d)?)))?;
    let (y0, y1) = (b.wall_h, b.wall_h + height);
    // Terrasson : une seconde pente, douce, si la place le permet ; puis le dessus, plat.
    let inner = inset_free(&steep, party, TOP_INSET);
    let mut levels = vec![(base, y0), (steep, y1)];
    levels.extend(inner.map(|r| (r, y1 + TOP_RISE)));
    Some(Tiers { lean, levels })
}

/// Combles à la Mansart de hauteur `height` : brisis raide avec lucarnes, terrasson presque plat,
/// murs mitoyens droits avec leurs cheminées. `false` si le bâtiment est trop étroit : rien n'est
/// ajouté, et l'appelant pose un toit plat. Lucarnes et mitres vont dans `details`, un mesh sans ombre
/// portée : elles pèsent plus de triangles que tous les toits.
pub fn add_mansard(
    walls: &mut MeshData,
    roofs: &mut MeshData,
    details: &mut MeshData,
    b: &Building,
    index: usize,
    party: &[Vec<Option<usize>>],
    height: f32,
    seed: u32,
    c: Colors,
) -> bool {
    let Some(Tiers { lean: d, levels }) = tiers(b, party, height) else {
        return false;
    };
    let [(base, y0), (steep, y1), rest @ ..] = levels.as_slice() else {
        return false;
    };
    let (y0, y1) = (*y0, *y1);
    for (r, (ring, up)) in base.iter().zip(steep).enumerate() {
        for i in 0..ring.len() {
            let Some(e) = Edge::of(ring, i) else { continue };
            let j = (i + 1) % ring.len();
            let quad = [
                [ring[i][0], y0, ring[i][1]],
                [ring[j][0], y0, ring[j][1]],
                [up[j][0], y1, up[j][1]],
                [up[i][0], y1, up[i][1]],
            ];
            if let Some(other) = party[r][i] {
                walls.push_quad(quad, PLAIN_UV, e.normal(1.0, 0.0), c.stone);
                // Une seule souche par mur partagé : celle du premier des deux bâtiments.
                if index < other && e.len >= STACK_MIN_WALL {
                    add_stack(walls, details, &e, y0, y1 + STACK.2, c);
                }
                continue;
            }
            let slope = height.hypot(d);
            roofs.push_quad(
                quad,
                [[0.0, 0.0], [e.len, 0.0], [e.len, slope], [0.0, slope]],
                e.normal(height, d),
                c.zinc,
            );
            if r == 0 && height > DORMER_H + 0.5 {
                add_dormers(walls, details, &e, y0, d / height, seed + i as u32, c);
            }
        }
    }
    let mut top = (steep, y1);
    if let Some((inner, y2)) = rest.first() {
        let y2 = *y2;
        for (r, (ring, up)) in steep.iter().zip(inner).enumerate() {
            for i in 0..ring.len() {
                let Some(e) = Edge::of(ring, i) else { continue };
                let j = (i + 1) % ring.len();
                let quad = [
                    [ring[i][0], y1, ring[i][1]],
                    [ring[j][0], y1, ring[j][1]],
                    [up[j][0], y2, up[j][1]],
                    [up[i][0], y2, up[i][1]],
                ];
                if party[r][i].is_some() {
                    walls.push_quad(quad, PLAIN_UV, e.normal(1.0, 0.0), c.stone);
                } else {
                    roofs.push_quad(
                        quad,
                        [
                            [0.0, 0.0],
                            [e.len, 0.0],
                            [e.len, TOP_INSET],
                            [0.0, TOP_INSET],
                        ],
                        e.normal(TOP_RISE, TOP_INSET),
                        c.zinc,
                    );
                }
            }
        }
        top = (inner, y2);
    }
    let first = roofs.positions.len();
    roofs.add_flat_polygon(&top.0[0], &top.0[1..], top.1);
    let uvs: Vec<P2> = roofs.positions[first..]
        .iter()
        .map(|p| [p[0], p[2]])
        .collect();
    roofs.uvs.extend(uvs);
    roofs.colors.resize(roofs.positions.len(), c.zinc);
    true
}

/// Lucarnes d'un pan : une par fenêtre de l'étage, dans le même axe. `lean` : recul du brisis par
/// mètre de hauteur.
fn add_dormers(
    walls: &mut MeshData,
    roofs: &mut MeshData,
    e: &Edge,
    y0: f32,
    lean: f32,
    seed: u32,
    c: Colors,
) {
    let n = upper_bays(e.len);
    let bay = e.len / n.max(1) as f32;
    let (lo, hi) = (y0 + 0.2, y0 + 0.2 + DORMER_H);
    let back = |y: f32| -(y - y0) * lean;
    for k in 0..n {
        let s = (k as f32 + 0.5) * bay;
        if s < DORMER_MARGIN || s > e.len - DORMER_MARGIN {
            continue;
        }
        let (s0, s1, f) = (s - DORMER_W / 2.0, s + DORMER_W / 2.0, -DORMER_BACK);
        // Face : une fenêtre d'étage dessinée par le shader (étage `DORMER_STOREY`), réduite.
        let centre =
            (64 * super::facade::DORMER_STOREY + 1024 * (seed % 16)) as f32 + k as f32 + 0.5;
        let half = 0.72 / super::facade::UPPER_BAY_W;
        let v = |y: f32| 0.98 - 0.48 * y / STOREY_H;
        walls.push_quad(
            [
                e.at(s0, f, lo),
                e.at(s1, f, lo),
                e.at(s1, f, hi),
                e.at(s0, f, hi),
            ],
            [
                [centre - half, v(0.15)],
                [centre + half, v(0.15)],
                [centre + half, v(2.70)],
                [centre - half, v(2.70)],
            ],
            e.normal(1.0, 0.0),
            c.window,
        );
        for (x, sign) in [(s0, -1.0), (s1, 1.0)] {
            roofs.push_quad(
                [
                    // Le pied du brisis peut être devant la face : la joue s'arrête alors à elle.
                    e.at(x, f, lo),
                    e.at(x, f, hi),
                    e.at(x, back(hi) - 0.05, hi),
                    e.at(x, back(lo).min(f), lo),
                ],
                [[0.3, 0.0], [0.3, 1.0], [0.1, 1.0], [0.1, 0.0]],
                e.along(sign),
                c.zinc,
            );
        }
        // Petit toit débordant, avec son chant.
        let (w0, w1, o, t) = (s0 - 0.1, s1 + 0.1, f + 0.12, 0.13);
        let rear = back(hi + 0.35) - 0.1;
        roofs.push_quad(
            [
                e.at(w0, o, hi + t),
                e.at(w1, o, hi + t),
                e.at(w1, rear, hi + 0.35),
                e.at(w0, rear, hi + 0.35),
            ],
            [[0.0, 0.0], [1.6, 0.0], [1.6, 1.0], [0.0, 1.0]],
            e.normal(0.25, 1.0),
            c.zinc,
        );
        roofs.push_quad(
            [
                e.at(w0, o, hi),
                e.at(w1, o, hi),
                e.at(w1, o, hi + t),
                e.at(w0, o, hi + t),
            ],
            [[0.2; 2]; 4],
            e.normal(1.0, 0.0),
            c.zinc,
        );
    }
}

/// Souche de cheminée au milieu d'un mur mitoyen, avec ses mitrons en terre cuite.
fn add_stack(walls: &mut MeshData, roofs: &mut MeshData, e: &Edge, y0: f32, y1: f32, c: Colors) {
    let (len, thick, _) = STACK;
    let mid = e.len * 0.5;
    prism(
        walls,
        e,
        (mid - len / 2.0, mid + len / 2.0),
        (-thick, 0.02),
        (y0, y1),
        CORNICE_V,
        c.stone,
    );
    let pots = 6;
    for k in 0..pots {
        let s = mid - len / 2.0 + (k as f32 + 0.5) * len / pots as f32;
        let r = 0.11;
        let o = -thick / 2.0;
        prism(
            roofs,
            e,
            (s - r, s + r),
            (o - r, o + r),
            (y1, y1 + 0.45),
            0.2,
            POT_COLOR,
        );
    }
}

/// Boîte droite posée sur le repère d'une arête (cinq faces, sans dessous).
fn prism(
    d: &mut MeshData,
    e: &Edge,
    s: (f32, f32),
    o: (f32, f32),
    y: (f32, f32),
    v: f32,
    color: [f32; 4],
) {
    let uv = [[0.0, v]; 4];
    let side = |a: (f32, f32), b: (f32, f32)| {
        [
            e.at(a.0, a.1, y.0),
            e.at(b.0, b.1, y.0),
            e.at(b.0, b.1, y.1),
            e.at(a.0, a.1, y.1),
        ]
    };
    d.push_quad(side((s.0, o.1), (s.1, o.1)), uv, e.normal(1.0, 0.0), color);
    d.push_quad(side((s.0, o.0), (s.1, o.0)), uv, e.normal(-1.0, 0.0), color);
    d.push_quad(side((s.0, o.0), (s.0, o.1)), uv, e.along(-1.0), color);
    d.push_quad(side((s.1, o.0), (s.1, o.1)), uv, e.along(1.0), color);
    d.push_quad(
        [
            e.at(s.0, o.0, y.1),
            e.at(s.1, o.0, y.1),
            e.at(s.1, o.1, y.1),
            e.at(s.0, o.1, y.1),
        ],
        uv,
        [0.0, 1.0, 0.0],
        color,
    );
}

/// Côté de la texture de zinc (pixels) ; elle couvre 1 m × 1 m, avec un joint debout tous les 50 cm.
pub const ZINC_SIZE: usize = 128;

/// Zinc : feuilles grises presque blanches (la couleur vient des sommets), joints debout clairs avec
/// leur ombre, légères taches.
pub fn zinc_texture() -> (Vec<u8>, u32) {
    let mut level = Vec::with_capacity(ZINC_SIZE * ZINC_SIZE * 4);
    for y in 0..ZINC_SIZE {
        for x in 0..ZINC_SIZE {
            let t = (x % (ZINC_SIZE / 2)) as f32 / (ZINC_SIZE / 2) as f32;
            let seam = match t {
                t if t < 0.05 => 1.0,
                t if t < 0.13 => 0.62,
                _ => 0.86,
            };
            let a = std::f32::consts::TAU / ZINC_SIZE as f32;
            let stain = 0.03 * (y as f32 * a + 2.0 * (x as f32 * a).sin()).sin()
                + 0.02 * (3.0 * y as f32 * a + 1.3).sin();
            let v = ((seam + stain).clamp(0.0, 1.0) * 255.0) as u8;
            level.extend([v, v, v, 255]);
        }
    }
    super::facade::mip_chain(level, ZINC_SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rectangle de 20 × 12 m, anti-horaire vu de dessus, dont l'arête 0 regarde +z.
    fn block(x: f32) -> Building {
        Building {
            id: format!("B{x}"),
            outer: vec![[x, 0.0], [x + 20.0, 0.0], [x + 20.0, -12.0], [x, -12.0]],
            holes: vec![],
            wall_h: 18.0,
            roof_h: 2.0,
        }
    }

    const C: Colors = Colors {
        stone: [1.0; 4],
        window: [1.0; 4],
        zinc: [1.0; 4],
    };

    #[test]
    fn touching_buildings_share_a_party_wall() {
        let p = party_walls(&[block(0.0), block(20.0)]);
        assert_eq!(p[0][0], [None, Some(1), None, None]);
        assert_eq!(p[1][0], [None, None, None, Some(0)]);
    }

    #[test]
    fn inset_moves_only_the_free_edges() {
        let r = block(0.0).outer;
        let q = inset(&r, &[1.0, 0.0, 1.0, 1.0]);
        for (a, b) in q
            .iter()
            .zip([[1.0, -1.0], [20.0, -1.0], [20.0, -11.0], [1.0, -11.0]])
        {
            assert!(
                (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4,
                "{q:?}"
            );
        }
        // Distance négative : la corniche déborde vers l'extérieur.
        let out = inset(&r, &[-0.5; 4]);
        assert!((out[0][0] + 0.5).abs() < 1e-4 && (out[0][1] - 0.5).abs() < 1e-4);
    }

    #[test]
    fn mansard_covers_the_block_and_refuses_a_thin_one() {
        let b = block(0.0);
        let party = vec![vec![None; 4]];
        let (mut walls, mut roofs) = (MeshData::default(), MeshData::default());
        let mut details = MeshData::default();
        assert!(add_mansard(
            &mut walls,
            &mut roofs,
            &mut details,
            &b,
            0,
            &party,
            3.4,
            1,
            C
        ));
        assert_eq!(roofs.uvs.len(), roofs.positions.len());
        assert_eq!(roofs.colors.len(), roofs.positions.len());
        let top = roofs.positions.iter().map(|p| p[1]).fold(0.0, f32::max);
        assert!((top - (18.0 + 3.4 + TOP_RISE)).abs() < 1e-3);
        assert!(!walls.is_empty() && !details.is_empty(), "lucarnes");
        assert_eq!(details.colors.len(), details.positions.len());
        let mut thin = b;
        thin.outer = vec![[0.0, 0.0], [20.0, 0.0], [20.0, -0.9], [0.0, -0.9]];
        let (mut walls, mut roofs) = (MeshData::default(), MeshData::default());
        assert!(!add_mansard(
            &mut walls,
            &mut roofs,
            &mut details,
            &thin,
            0,
            &party,
            3.4,
            1,
            C
        ));
        assert!(walls.is_empty() && roofs.is_empty());
    }

    #[test]
    fn one_chimney_stack_per_shared_wall() {
        let pair = [block(0.0), block(20.0)];
        let party = party_walls(&pair);
        let highest = |i: usize| {
            let (mut w, mut r) = (MeshData::default(), MeshData::default());
            assert!(add_mansard(
                &mut w,
                &mut r,
                &mut MeshData::default(),
                &pair[i],
                i,
                &party[i],
                3.4,
                0,
                C
            ));
            w.positions.iter().map(|p| p[1]).fold(0.0, f32::max)
        };
        assert!(highest(0) > highest(1) + 0.5);
    }

    #[test]
    fn long_balconies_hang_on_street_walls_only() {
        let b = block(0.0);
        let (mut w, mut cells) = (MeshData::default(), HashMap::new());
        add_long_balconies(
            &mut w,
            &mut cells,
            &b,
            &[None, Some(1), Some(1), Some(1)],
            C,
        );
        let r: Vec<_> = cells.values().flat_map(|d| &d.positions).collect();
        // Un seul mur libre, deux étages de balcons : un quad par travée et deux retours au mur.
        let len = Edge::of(&b.outer, 0).expect("mur").len;
        assert_eq!(r.len(), 2 * (rail_spans(len).len() + 2) * 4);
        assert!(r.iter().all(|p| p[2] >= -1e-4), "du côté de la rue");
    }
}
