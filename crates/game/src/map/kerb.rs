//! Trottoirs surélevés (hors plan, 24/12/2026) : où le sol est à la hauteur de la bordure.
//!
//! Les trottoirs, chemins piétons et places sont dessinés `CURB_H` m au-dessus de la chaussée,
//! mais tout ce qui bouge reste à y = 0 (terrain plat, axe Y verrouillé) : les roues et les pieds
//! s'enfonçaient dans le trottoir. `Kerb` répond à « ce point est-il sur un trottoir ? » ; la
//! voiture soulève sa caisse roue par roue, les personnages posent les pieds dessus.
//!
//! Même découpage que le rendu (`roads::areas_by_chunk`) : par chunk de route, les contours des
//! trottoirs (bords et trous) rangés par bandes de `BAND` m. Un point est sur le trottoir si un
//! rayon vers +x croise un nombre impair de contours (règle pair-impair). Géométrie pure, testée.
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Les points 2D sont `[x, z]`.

use std::collections::HashMap;

use bevy::prelude::*;
use geo::MultiPolygon;

use super::roads::{CURB_H, ROAD_CHUNK, road_chunk_of};

/// Hauteur d'une bande de contours (m).
const BAND: f32 = 1.0;
/// Nombre de bandes d'un chunk.
const BANDS: usize = (ROAD_CHUNK / BAND) as usize;

/// Contours des trottoirs d'un chunk : segments `[x0, z0, x1, z1]`, rangés par bande.
#[derive(Default)]
struct Edges {
    z0: f32,
    segs: Vec<[f32; 4]>,
    bands: Vec<Vec<u32>>,
}

/// Où sont les trottoirs surélevés, chunk par chunk.
#[derive(Resource, Default)]
pub struct Kerb {
    chunks: HashMap<(i32, i32), Edges>,
}

impl Kerb {
    /// Ajoute les trottoirs du chunk `key` (déjà coupés au carré du chunk).
    pub fn add_chunk(&mut self, key: (i32, i32), side: &MultiPolygon<f64>) {
        let z0 = key.1 as f32 * ROAD_CHUNK;
        let mut e = Edges {
            z0,
            segs: Vec::new(),
            bands: vec![Vec::new(); BANDS],
        };
        for poly in side {
            let rings = std::iter::once(poly.exterior()).chain(poly.interiors().iter());
            for ring in rings {
                let pts: Vec<[f32; 2]> = ring.coords().map(|c| [c.x as f32, c.y as f32]).collect();
                for w in pts.windows(2) {
                    let s = [w[0][0], w[0][1], w[1][0], w[1][1]];
                    if s[1] == s[3] {
                        continue; // horizontal : ne croise jamais un rayon vers +x
                    }
                    let i = e.segs.len() as u32;
                    let band =
                        |z: f32| (((z - z0) / BAND).floor().max(0.0) as usize).min(BANDS - 1);
                    let (lo, hi) = (band(s[1].min(s[3])), band(s[1].max(s[3])));
                    for list in &mut e.bands[lo..=hi] {
                        list.push(i);
                    }
                    e.segs.push(s);
                }
            }
        }
        if !e.segs.is_empty() {
            self.chunks.insert(key, e);
        }
    }

    /// Vrai si `p` est sur un trottoir, un chemin piéton ou une place.
    pub fn raised(&self, p: [f32; 2]) -> bool {
        let Some(e) = self.chunks.get(&road_chunk_of(p)) else {
            return false;
        };
        let b = ((p[1] - e.z0) / BAND).floor();
        if !(0.0..BANDS as f32).contains(&b) {
            return false;
        }
        let mut inside = false;
        for &i in &e.bands[b as usize] {
            let [x0, z0, x1, z1] = e.segs[i as usize];
            if (z0 > p[1]) != (z1 > p[1]) {
                let x = x0 + (p[1] - z0) / (z1 - z0) * (x1 - x0);
                if x > p[0] {
                    inside = !inside;
                }
            }
        }
        inside
    }

    /// Hauteur du sol en `p` (m) : `CURB_H` sur un trottoir, 0 ailleurs.
    pub fn height(&self, p: [f32; 2]) -> f32 {
        if self.raised(p) { CURB_H } else { 0.0 }
    }
}

/// Pose sur la dalle du trottoir les personnages `T` dont l'origine est aux pieds (agents de
/// police, voyous) : ils ne bougent qu'en x et z, leur hauteur suit le sol.
pub fn feet_on_kerb<T: Component>(
    kerb: Option<Res<Kerb>>,
    mut people: Query<&mut Transform, With<T>>,
) {
    let Some(kerb) = kerb else { return };
    for mut tf in &mut people {
        let y = kerb.height([tf.translation.x, tf.translation.z]);
        if tf.translation.y != y {
            tf.translation.y = y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{LineString, Polygon};

    fn ring(pts: &[(f64, f64)]) -> LineString<f64> {
        let mut l: LineString<f64> = pts.iter().copied().collect();
        l.close();
        l
    }

    #[test]
    fn a_ring_with_a_hole() {
        // Une place de 20 m avec un bassin de 4 m au milieu (trou), dans le chunk (0, 0).
        let place = Polygon::new(
            ring(&[(10.0, 10.0), (30.0, 10.0), (30.0, 30.0), (10.0, 30.0)]),
            vec![ring(&[
                (18.0, 18.0),
                (22.0, 18.0),
                (22.0, 22.0),
                (18.0, 22.0),
            ])],
        );
        let mut k = Kerb::default();
        k.add_chunk((0, 0), &MultiPolygon(vec![place]));
        assert!(k.raised([12.0, 12.0]));
        assert!(k.raised([29.5, 25.3]));
        assert!(!k.raised([20.0, 20.0]), "le bassin est un trou");
        assert!(!k.raised([5.0, 12.0]));
        assert!(!k.raised([12.0, 31.0]));
        assert_eq!(k.height([12.0, 12.0]), CURB_H);
        assert_eq!(k.height([40.0, 40.0]), 0.0);
        // Autre chunk : rien.
        assert!(!k.raised([12.0 + ROAD_CHUNK, 12.0]));
    }

    #[test]
    fn a_slanted_strip_along_a_street() {
        // Trottoir en biais de 2 m de large, de (0, 50) à (100, 150).
        let strip = Polygon::new(
            ring(&[(0.0, 50.0), (100.0, 150.0), (101.4, 148.6), (1.4, 48.6)]),
            vec![],
        );
        let mut k = Kerb::default();
        k.add_chunk((0, 0), &MultiPolygon(vec![strip]));
        assert!(k.raised([50.7, 99.3]));
        assert!(!k.raised([49.0, 101.0]), "côté chaussée");
        assert!(!k.raised([52.5, 97.5]), "au-delà du trottoir");
    }

    #[test]
    fn real_sidewalks_lie_beside_real_roads() {
        let map = super::super::test_map();
        let mut k = Kerb::default();
        for (key, (_, side)) in
            super::super::roads::areas_by_chunk(&map.roads, &map.footways, &map.plazas, &map.water)
        {
            k.add_chunk(key, &side);
        }
        // Au milieu de chaque route large : chaussée. À 1 m au-delà de son bord : trottoir, le
        // plus souvent (sauf carrefours, routes de service, quais).
        let (mut beside, mut total) = (0, 0);
        for r in map
            .roads
            .iter()
            .filter(|r| r.class != "service" && r.width >= 6.0)
        {
            for w in r.points.windows(2) {
                let mid = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
                let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                if l < 20.0 {
                    continue;
                }
                assert!(!k.raised(mid), "milieu de chaussée surélevé en {mid:?}");
                let n = [-(w[1][1] - w[0][1]) / l, (w[1][0] - w[0][0]) / l];
                let off = r.width / 2.0 + 1.0;
                for s in [-1.0, 1.0] {
                    total += 1;
                    beside += k.raised([mid[0] + n[0] * off * s, mid[1] + n[1] * off * s]) as usize;
                }
            }
        }
        assert!(total > 200, "{total} points testés");
        assert!(beside * 10 >= total * 7, "{beside} trottoirs sur {total}");
    }
}
