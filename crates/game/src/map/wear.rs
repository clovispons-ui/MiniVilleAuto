//! Usure de la chaussée (hors plan) : la couche qui donne au bitume ce qu'une texture répétée ne
//! peut pas montrer. Une texture ignore où passent les voitures ; ici, chaque rue porte une bande
//! dans son propre repère (mètres en travers, mètres le long), et le shader `road_wear.wesl` y
//! dessine les traces de roues polies, la bande grasse au milieu des voies, la crasse le long des
//! trottoirs, les joints entre deux passes d'enrobé, les fissures, les ponts de goudron et les
//! tranchées rebouchées.
//!
//! La bande se multiplie à la chaussée déjà éclairée : ni lumière ni ombre à recalculer.
//!
//! Géométrie pure, testée. Repère : Y vers le haut, X vers l'est, Z vers le sud ; points `[x, z]`.

use std::collections::HashMap;

use bevy::pbr::{Material, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use mapgen::lanes::{lanes, parks};
use mapgen::types::Road;

use super::geometry::MeshData;
use super::roads::{ROAD_Y, dist, road_chunk_of};

/// Hauteur de la bande : entre la chaussée et les marquages.
const WEAR_Y: f32 = ROAD_Y + 0.006;
/// Un sommet au moins tous les tant de mètres le long de la rue.
const STEP: f32 = 5.0;
/// Dans un carrefour, les traces des rues qui se croisent s'effacent jusqu'à cette force.
const JUNCTION_WEAR: f32 = 0.25;
/// Le raccord entre la rue et le carrefour (m).
const JUNCTION_FADE: f32 = 6.0;
/// Un virage serré n'étire pas la bande au-delà de ce facteur.
const MITRE_MAX: f32 = 1.6;

/// Réglages envoyés au shader.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct WearMaterial {
    /// x : humidité du sol (0 à 1) ; les autres sont libres.
    #[uniform(0)]
    pub params: Vec4,
}

impl Material for WearMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/road_wear.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Multiply
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// La bande d'usure de toute la ville : un seul matériau.
#[derive(Resource)]
pub struct WearLook(pub Handle<WearMaterial>);

pub fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<WearMaterial>::default())
        .add_systems(Update, soak);
}

/// Sous la pluie, l'eau uniformise la chaussée : l'usure se voit moins.
fn soak(
    weather: Option<Res<crate::world::Weather>>,
    look: Option<Res<WearLook>>,
    mut materials: ResMut<Assets<WearMaterial>>,
) {
    let (Some(weather), Some(look)) = (weather, look) else {
        return;
    };
    let stale = |m: &WearMaterial| (m.params.x - weather.wet).abs() > 0.01;
    if materials.get(&look.0).is_some_and(stale)
        && let Some(mut m) = materials.get_mut(&look.0)
    {
        m.params.x = weather.wet;
    }
}

/// Ce que le shader sait d'une rue, rangé dans la couleur des sommets.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Street {
    /// Milieu de la première voie (m) et écart entre deux voies.
    first: f32,
    spacing: f32,
    lanes: usize,
    /// Les voies se lisent des deux côtés de l'axe.
    mirrored: bool,
    /// De 0 (enrobé neuf) à 1 (vieille chaussée).
    age: f32,
}

/// Âge du revêtement d'une rue : le même à chaque partie. Les grands axes sont refaits plus souvent.
fn age_of(id: u64, class: &str) -> f32 {
    let mut h = id.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    let r = (h & 0xFFFF) as f32 / 65535.0;
    match class {
        "primary" | "secondary" | "trunk" => 0.15 + 0.65 * r,
        _ => 0.25 + 0.75 * r,
    }
}

fn street(r: &Road) -> Street {
    let l = lanes(r.width, r.oneway, parks(&r.class, r.width, r.oneway));
    Street {
        first: l.offsets.first().copied().unwrap_or(0.0),
        spacing: l.width,
        lanes: l.offsets.len().max(1),
        mirrored: !r.oneway,
        age: age_of(r.id, &r.class),
    }
}

impl Street {
    /// Rouge : première voie ; vert : écart, négatif si les voies se répètent de l'autre côté ;
    /// bleu : nombre de voies, plus l'âge en partie décimale ; alpha : force de l'usure ici.
    fn color(&self, strength: f32) -> [f32; 4] {
        [
            self.first,
            if self.mirrored {
                -self.spacing
            } else {
                self.spacing
            },
            self.lanes as f32 + self.age.clamp(0.0, 0.96),
            strength,
        ]
    }
}

/// Points de la ligne, à `STEP` m au plus les uns des autres, avec la distance parcourue.
fn resample(points: &[[f32; 2]]) -> Vec<([f32; 2], f32)> {
    let mut out: Vec<([f32; 2], f32)> = Vec::new();
    let mut s = 0.0;
    for w in points.windows(2) {
        let len = dist(w[0], w[1]);
        if len < 0.05 {
            continue;
        }
        if out.is_empty() {
            out.push((w[0], 0.0));
        }
        let n = (len / STEP).ceil().max(1.0) as usize;
        for k in 1..=n {
            let t = k as f32 / n as f32;
            out.push((
                [
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                ],
                s + len * t,
            ));
        }
        s += len;
    }
    out
}

/// Vecteur vers la droite de la rue en chaque point, allongé dans les virages pour que la bande
/// garde sa largeur.
fn sides(line: &[([f32; 2], f32)]) -> Vec<[f32; 2]> {
    let right = |a: [f32; 2], b: [f32; 2]| {
        let len = dist(a, b).max(1e-6);
        [-(b[1] - a[1]) / len, (b[0] - a[0]) / len]
    };
    (0..line.len())
        .map(|i| {
            let before = (i > 0).then(|| right(line[i - 1].0, line[i].0));
            let after = (i + 1 < line.len()).then(|| right(line[i].0, line[i + 1].0));
            match (before, after) {
                (Some(a), Some(b)) => {
                    let sum = [a[0] + b[0], a[1] + b[1]];
                    let len = sum[0].hypot(sum[1]);
                    if len < 1e-3 {
                        return a; // demi-tour
                    }
                    let n = [sum[0] / len, sum[1] / len];
                    let k = (1.0 / (n[0] * a[0] + n[1] * a[1]).max(0.1)).min(MITRE_MAX);
                    [n[0] * k, n[1] * k]
                }
                (Some(n), None) | (None, Some(n)) => n,
                (None, None) => [1.0, 0.0],
            }
        })
        .collect()
}

/// Force de l'usure en `p` : pleine dans la rue, faible dans un carrefour.
fn strength(p: [f32; 2], junctions: &[([f32; 2], f32)]) -> f32 {
    junctions.iter().fold(1.0_f32, |s, &(j, r)| {
        let t = ((dist(p, j) - r) / JUNCTION_FADE).clamp(0.0, 1.0);
        s.min(JUNCTION_WEAR + (1.0 - JUNCTION_WEAR) * t * t * (3.0 - 2.0 * t))
    })
}

/// Bandes d'usure de toutes les rues, par chunk. UV en mètres : en travers (positif à droite) et le
/// long, décalé d'une rue à l'autre pour que deux rues ne portent pas les mêmes fissures.
pub fn strips(roads: &[Road], junctions: &[([f32; 2], f32)]) -> HashMap<(i32, i32), MeshData> {
    let mut out: HashMap<(i32, i32), MeshData> = HashMap::new();
    for r in roads {
        let line = resample(&r.points);
        if line.len() < 2 {
            continue;
        }
        let look = street(r);
        let half = r.width / 2.0;
        let reach = r.width + JUNCTION_FADE + STEP;
        let around: Vec<_> = {
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            for (p, _) in &line {
                lo = [lo[0].min(p[0]), lo[1].min(p[1])];
                hi = [hi[0].max(p[0]), hi[1].max(p[1])];
            }
            junctions
                .iter()
                .copied()
                .filter(|(j, k)| {
                    let m = reach + k;
                    j[0] > lo[0] - m && j[0] < hi[0] + m && j[1] > lo[1] - m && j[1] < hi[1] + m
                })
                .collect()
        };
        let side = sides(&line);
        let shift = (r.id % 997) as f32 * 3.7;
        let force: Vec<f32> = line.iter().map(|(p, _)| strength(*p, &around)).collect();
        for i in 0..line.len() - 1 {
            let edge = |k: usize, u: f32| {
                let ((p, _), n) = (line[k], side[k]);
                [p[0] + n[0] * u, WEAR_Y, p[1] + n[1] * u]
            };
            let (a, b) = (line[i], line[i + 1]);
            let mid = [(a.0[0] + b.0[0]) / 2.0, (a.0[1] + b.0[1]) / 2.0];
            let d = out.entry(road_chunk_of(mid)).or_default();
            let first = d.positions.len() as u32;
            for (k, s) in [(i, a.1), (i + 1, b.1)] {
                for u in [-half, half] {
                    d.positions.push(edge(k, u));
                    d.normals.push([0.0, 1.0, 0.0]);
                    d.uvs.push([u, s + shift]);
                    d.colors.push(look.color(force[k]));
                }
            }
            // Gauche et droite du départ, gauche et droite de l'arrivée : face visible au-dessus.
            d.indices.extend([0, 1, 3, 0, 3, 2].map(|k| first + k));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(points: Vec<[f32; 2]>, width: f32, oneway: bool) -> Road {
        Road {
            id: 7,
            nodes: vec![],
            points,
            class: "secondary".into(),
            name: None,
            oneway,
            width,
        }
    }

    fn all(d: &HashMap<(i32, i32), MeshData>) -> Vec<&MeshData> {
        d.values().collect()
    }

    #[test]
    fn a_strip_covers_the_whole_street_and_faces_up() {
        let r = road(vec![[10.0, 10.0], [90.0, 10.0]], 8.0, true);
        let out = strips(&[r], &[]);
        let mut area = 0.0;
        for d in all(&out) {
            assert_eq!(d.positions.len(), d.uvs.len());
            assert_eq!(d.positions.len(), d.colors.len());
            for t in d.indices.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(d.positions[t[k] as usize]));
                let n = (b - a).cross(c - a);
                assert!(n.y > 0.0, "face tournée vers le sol");
                area += n.y / 2.0;
            }
        }
        assert!((area - 80.0 * 8.0).abs() < 1.0, "{area} m²");
    }

    /// En travers, l'UV vaut la distance à l'axe : les traces de roues suivent les voies.
    #[test]
    fn lateral_uv_is_the_distance_to_the_axis() {
        let r = road(vec![[0.0, 0.0], [60.0, 0.0], [60.0, 60.0]], 9.0, true);
        for d in all(&strips(&[r], &[])) {
            for (p, uv) in d.positions.iter().zip(&d.uvs) {
                assert!((uv[0].abs() - 4.5).abs() < 1e-3);
                // Avant le coude, la droite d'une rue vers l'est est au sud (+Z).
                if p[0] < 50.0 && p[2].abs() < 5.0 {
                    assert!((p[2] - uv[0]).abs() < 1e-3, "{p:?} {uv:?}");
                }
            }
        }
    }

    #[test]
    fn wear_fades_inside_junctions() {
        let r = road(vec![[0.0, 0.0], [100.0, 0.0]], 8.0, true);
        let j = [([50.0, 0.0], 5.0)];
        let out = strips(&[r], &j);
        let (mut near, mut far) = (1.0_f32, 0.0_f32);
        for d in all(&out) {
            for (p, c) in d.positions.iter().zip(&d.colors) {
                if (p[0] - 50.0).abs() < 1.0 {
                    near = near.min(c[3]);
                }
                if p[0] < 20.0 {
                    far = far.max(c[3]);
                }
            }
        }
        assert!(near < 0.3 && far > 0.99, "{near} {far}");
    }

    #[test]
    fn street_codes_its_lanes() {
        let two_way = street(&road(vec![], 12.0, false));
        assert!(two_way.mirrored && two_way.lanes == 2);
        assert!(two_way.color(1.0)[1] < 0.0);
        let one_way = street(&road(vec![], 9.0, true));
        assert_eq!(one_way.lanes, 3);
        let c = one_way.color(0.5);
        assert!((c[2].floor() - 3.0).abs() < 1e-6 && c[2].fract() < 0.97);
        for id in 0..200 {
            let a = age_of(id, "residential");
            assert!((0.0..=1.0).contains(&a));
        }
    }
}
