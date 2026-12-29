//! Carte de la ville dessinée sur CPU (P33) : sol, eau, bâtiments, routes et repères dans une
//! grille de pixels (1 pixel = `MPP` mètres), puis vues (minimap ronde qui tourne, carte entière)
//! rendues depuis cette grille. Fonctions pures, sans Bevy.

use mapgen::airfield::{self as plan, AirfieldProfile};
use mapgen::types::{MapFile, Road};

/// Mètres par pixel de la grille de base.
pub const MPP: f32 = 1.0;
/// Marge autour de la zone jouable (m).
const MARGIN: f32 = 12.0;

pub type Rgba = [u8; 4];

const GROUND: Rgba = [232, 228, 214, 255];
const WATER: Rgba = [122, 176, 214, 255];
const BUILDING: Rgba = [204, 191, 166, 255];
const CASING: Rgba = [150, 146, 136, 255];
const ROAD_MAJOR: Rgba = [250, 205, 115, 255];
const ROAD_MEDIUM: Rgba = [255, 238, 175, 255];
const ROAD_MINOR: Rgba = [255, 255, 255, 255];
pub const GARAGE: Rgba = [40, 200, 90, 255];
pub const STATION: Rgba = [60, 100, 230, 255];
const BANK: Rgba = [235, 180, 30, 255];
const SHOP: Rgba = [226, 120, 150, 255];
/// Aéroport : herbe, bitume et marquage de la piste. Base militaire : terrain rougi, interdit.
const GRASS: Rgba = [205, 218, 178, 255];
const AIRFIELD_TARMAC: Rgba = [168, 170, 182, 255];
const RUNWAY: Rgba = [110, 112, 126, 255];
const MILITARY: Rgba = [226, 186, 170, 255];
const DARK: Rgba = [30, 30, 36, 255];

/// Grille de pixels couvrant `[min, min + taille]` (x, z en mètres).
pub struct Grid {
    pub w: usize,
    pub h: usize,
    pub min: [f32; 2],
    pub mpp: f32,
    pub px: Vec<Rgba>,
}

impl Grid {
    pub fn new(min: [f32; 2], max: [f32; 2], mpp: f32, fill: Rgba) -> Self {
        let w = ((max[0] - min[0]) / mpp).ceil().max(1.0) as usize;
        let h = ((max[1] - min[1]) / mpp).ceil().max(1.0) as usize;
        Self {
            w,
            h,
            min,
            mpp,
            px: vec![fill; w * h],
        }
    }

    pub fn max(&self) -> [f32; 2] {
        [
            self.min[0] + self.w as f32 * self.mpp,
            self.min[1] + self.h as f32 * self.mpp,
        ]
    }

    /// Coordonnées pixel (flottantes) d'un point du monde.
    fn to_px(&self, p: [f32; 2]) -> (f32, f32) {
        (
            (p[0] - self.min[0]) / self.mpp,
            (p[1] - self.min[1]) / self.mpp,
        )
    }

    fn set(&mut self, x: i32, y: i32, c: Rgba) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = c;
        }
    }

    /// Couleur au point du monde `p` (le sol hors de la grille).
    pub fn sample(&self, p: [f32; 2]) -> Rgba {
        let (x, y) = self.to_px(p);
        if x < 0.0 || y < 0.0 {
            return GROUND;
        }
        let (x, y) = (x as usize, y as usize);
        if x >= self.w || y >= self.h {
            return GROUND;
        }
        self.px[y * self.w + x]
    }

    /// Remplit un polygone (anneau extérieur + trous, règle pair-impair) : lignes de balayage
    /// aux centres des pixels.
    pub fn fill_polygon(&mut self, rings: &[&[[f32; 2]]], c: Rgba) {
        let pts: Vec<Vec<(f32, f32)>> = rings
            .iter()
            .map(|r| r.iter().map(|&p| self.to_px(p)).collect())
            .collect();
        let (mut y0, mut y1) = (f32::INFINITY, f32::NEG_INFINITY);
        for &(_, y) in pts.iter().flatten() {
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
        if !y0.is_finite() {
            return;
        }
        let first = (y0 - 0.5).ceil().max(0.0) as i32;
        let last = ((y1 - 0.5).floor() as i32).min(self.h as i32 - 1);
        let mut xs: Vec<f32> = Vec::new();
        for row in first..=last {
            let yc = row as f32 + 0.5;
            xs.clear();
            for ring in &pts {
                for i in 0..ring.len() {
                    let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                    if (a.1 <= yc) != (b.1 <= yc) {
                        xs.push(a.0 + (yc - a.1) / (b.1 - a.1) * (b.0 - a.0));
                    }
                }
            }
            xs.sort_by(f32::total_cmp);
            for &[x_in, x_out] in xs.as_chunks::<2>().0 {
                let from = (x_in - 0.5).ceil() as i32;
                let to = (x_out - 0.5).floor() as i32;
                for x in from..=to {
                    self.set(x, row, c);
                }
            }
        }
    }

    /// Trait épais de `width` mètres (bouts arrondis) entre deux points du monde.
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, c: Rgba) {
        let (a, b) = (self.to_px(a), self.to_px(b));
        let r = (width / self.mpp / 2.0).max(0.5);
        let (x0, x1) = (a.0.min(b.0) - r, a.0.max(b.0) + r);
        let (y0, y1) = (a.1.min(b.1) - r, a.1.max(b.1) + r);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        for y in y0.floor().max(0.0) as i32..=(y1.ceil() as i32).min(self.h as i32 - 1) {
            for x in x0.floor().max(0.0) as i32..=(x1.ceil() as i32).min(self.w as i32 - 1) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = if len2 < 1e-9 {
                    0.0
                } else {
                    (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0)
                };
                let d = (px - a.0 - t * dx).hypot(py - a.1 - t * dy);
                if d <= r {
                    self.set(x, y, c);
                }
            }
        }
    }

    /// Disque de rayon `r` mètres.
    pub fn disc(&mut self, p: [f32; 2], r: f32, c: Rgba) {
        self.line(p, p, r * 2.0, c);
    }
}

fn road_style(class: &str) -> (Rgba, f32) {
    match class {
        "motorway" | "trunk" | "primary" | "secondary" => (ROAD_MAJOR, 3.0),
        "tertiary" => (ROAD_MEDIUM, 2.0),
        _ => (ROAD_MINOR, 1.0),
    }
}

/// Dessine toute la ville : sol, parcs, eau, bâtiments, routes (liseré gris, puis remplissage), puis les
/// repères fixes (commerces, banques, commissariat, garage).
pub fn build(map: &MapFile, airfield: Option<&AirfieldProfile>) -> Grid {
    let area = map.play_extent();
    let lo = area.min.map(|c| c - MARGIN);
    let hi = area.max.map(|c| c + MARGIN);
    let mut g = Grid::new(lo, hi, MPP, GROUND);
    if let Some(p) = airfield {
        draw_airfield(&mut g, p);
    }
    // Parcs et jardins, puis l'eau de leurs bassins.
    let parks = map.green.iter().map(|a| (a, GRASS));
    for (a, color) in parks.chain(map.water.iter().map(|a| (a, WATER))) {
        let rings: Vec<&[[f32; 2]]> = std::iter::once(a.outer.as_slice())
            .chain(a.holes.iter().map(Vec::as_slice))
            .collect();
        g.fill_polygon(&rings, color);
    }
    for b in &map.buildings {
        let rings: Vec<&[[f32; 2]]> = std::iter::once(b.outer.as_slice())
            .chain(b.holes.iter().map(Vec::as_slice))
            .collect();
        g.fill_polygon(&rings, BUILDING);
    }
    // Routes mineures d'abord, majeures par-dessus.
    let mut roads: Vec<&Road> = map.roads.iter().collect();
    roads.sort_by(|a, b| road_style(&a.class).1.total_cmp(&road_style(&b.class).1));
    for pass in 0..2 {
        for r in &roads {
            let (color, extra) = road_style(&r.class);
            let width = (r.width.max(3.0) + extra).min(14.0);
            for w in r.points.windows(2) {
                if pass == 0 {
                    g.line(w[0], w[1], width + 1.6, CASING);
                } else {
                    g.line(w[0], w[1], width, color);
                }
            }
        }
    }
    for p in &map.pois {
        match p.kind.as_str() {
            "bank" => g.disc(p.pos, 4.0, BANK),
            "shop" => g.disc(p.pos, 2.0, SHOP),
            _ => {}
        }
    }
    g.disc(map.police_station, 7.5, DARK);
    g.disc(map.police_station, 6.0, STATION);
    g.disc(map.garage, 8.0, DARK);
    g.disc(map.garage, 6.5, GARAGE);
    g
}

/// Le terrain d'aviation, sous les routes : sols, piste, bâtiments, et la base en rouge pâle.
fn draw_airfield(g: &mut Grid, p: &AirfieldProfile) {
    let mut fill = |r: mapgen::types::Rect, c: Rgba| {
        let (a, b) = (r.min, r.max);
        g.fill_polygon(&[&[a, [b[0], a[1]], b, [a[0], b[1]]]], c);
    };
    fill(p.zone(), GRASS);
    fill(p.rect(plan::BASE), MILITARY);
    for r in p.pavements() {
        fill(r, AIRFIELD_TARMAC);
    }
    fill(p.rect(plan::RUNWAY), RUNWAY);
    let [u0, v0, u1, v1] = plan::RUNWAY;
    let mid = (v0 + v1) / 2.0;
    fill(
        p.rect([u0 + 20.0, mid - 1.5, u1 - 20.0, mid + 1.5]),
        ROAD_MINOR,
    );
    for r in p.buildings() {
        fill(r, BUILDING);
    }
}

/// Cadre de dessin RGBA (la sortie d'une vue), avec les primitives des surcouches.
pub struct Canvas<'a> {
    pub w: usize,
    pub px: &'a mut [u8],
}

impl Canvas<'_> {
    pub fn set(&mut self, x: i32, y: i32, c: Rgba) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.px.len() / 4 / self.w {
            let i = (y as usize * self.w + x as usize) * 4;
            // Ne dessine pas hors du disque de la minimap (pixels transparents).
            if self.px[i + 3] != 0 {
                self.px[i..i + 4].copy_from_slice(&c);
            }
        }
    }

    pub fn disc(&mut self, p: (f32, f32), r: f32, c: Rgba) {
        for y in (p.1 - r).floor() as i32..=(p.1 + r).ceil() as i32 {
            for x in (p.0 - r).floor() as i32..=(p.0 + r).ceil() as i32 {
                if (x as f32 + 0.5 - p.0).hypot(y as f32 + 0.5 - p.1) <= r {
                    self.set(x, y, c);
                }
            }
        }
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Rgba) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let steps = (dx.hypot(dy) / (width * 0.4).max(0.5)).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            self.disc((a.0 + dx * t, a.1 + dy * t), width / 2.0, c);
        }
    }
}

/// Une vue de la grille : centre du monde, direction « vers le haut » de l'écran et dimensions.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub center: [f32; 2],
    /// Direction du monde (unitaire, `[x, z]`) qui pointe vers le haut de l'image.
    pub up: [f32; 2],
    /// Mètres par pixel de l'image produite.
    pub mpp: f32,
    /// Dimensions de l'image (pixels).
    pub width: usize,
    pub height: usize,
}

impl View {
    fn right(self) -> [f32; 2] {
        [-self.up[1], self.up[0]]
    }

    /// Position (en pixels de l'image, origine en haut à gauche) d'un point du monde.
    pub fn to_view(self, p: [f32; 2]) -> (f32, f32) {
        let (rel, right) = ([p[0] - self.center[0], p[1] - self.center[1]], self.right());
        let half_x = self.width as f32 / 2.0;
        let half_y = self.height as f32 / 2.0;
        (
            half_x + (rel[0] * right[0] + rel[1] * right[1]) / self.mpp,
            half_y - (rel[0] * self.up[0] + rel[1] * self.up[1]) / self.mpp,
        )
    }

    /// Point du monde sous un pixel de l'image (inverse de `to_view`).
    pub fn to_world(self, v: (f32, f32)) -> [f32; 2] {
        let half_x = self.width as f32 / 2.0;
        let half_y = self.height as f32 / 2.0;
        let (dx, dy) = ((v.0 - half_x) * self.mpp, -(v.1 - half_y) * self.mpp);
        let right = self.right();
        [
            self.center[0] + right[0] * dx + self.up[0] * dy,
            self.center[1] + right[1] * dx + self.up[1] * dy,
        ]
    }
}

/// Dessine la vue dans `out` (RGBA, `width` × `height`). Ronde : hors du disque, transparent.
pub fn render_view(grid: &Grid, v: &View, round: bool, out: &mut [u8]) {
    assert_eq!(
        out.len(),
        v.width * v.height * 4,
        "image de la vue mal dimensionnée"
    );
    let half_x = v.width as f32 / 2.0;
    let half_y = v.height as f32 / 2.0;
    let radius = half_x.min(half_y);
    for y in 0..v.height {
        for x in 0..v.width {
            let i = (y * v.width + x) * 4;
            let (dx, dy) = (x as f32 + 0.5 - half_x, y as f32 + 0.5 - half_y);
            let c = if round {
                let d = dx.hypot(dy);
                if d > radius {
                    [0, 0, 0, 0]
                } else if d > radius - 3.0 {
                    DARK
                } else {
                    grid.sample(v.to_world((x as f32 + 0.5, y as f32 + 0.5)))
                }
            } else {
                grid.sample(v.to_world((x as f32 + 0.5, y as f32 + 0.5)))
            };
            out[i..i + 4].copy_from_slice(&c);
        }
    }
}

impl Canvas<'_> {
    /// Triangle plein (coordonnées pixel), par coordonnées barycentriques.
    pub fn triangle(&mut self, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: Rgba) {
        let (x0, x1) = (
            a.0.min(b.0).min(c.0).floor() as i32,
            a.0.max(b.0).max(c.0).ceil() as i32,
        );
        let (y0, y1) = (
            a.1.min(b.1).min(c.1).floor() as i32,
            a.1.max(b.1).max(c.1).ceil() as i32,
        );
        let edge = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
            (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
        };
        for y in y0..=y1 {
            for x in x0..=x1 {
                let p = (x as f32 + 0.5, y as f32 + 0.5);
                let (w0, w1, w2) = (edge(b, c, p), edge(c, a, p), edge(a, b, p));
                if (w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0) || (w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0) {
                    self.set(x, y, color);
                }
            }
        }
    }
}

/// Ce qui se dessine par-dessus la carte.
pub struct Overlay<'a> {
    /// Itinéraire (points du monde) et sa couleur.
    pub route: &'a [[f32; 2]],
    pub route_color: Rgba,
    /// Destination : un point, sa couleur.
    pub marker: Option<([f32; 2], Rgba)>,
    /// Repère permanent (le garage), plus discret que la destination.
    pub beacon: Option<([f32; 2], Rgba)>,
    /// Voitures de police.
    pub cops: &'a [[f32; 2]],
    /// Zone de recherche de la police (P44) : centre et rayon en mètres.
    pub search: Option<([f32; 2], f32)>,
    /// Quartier encore surveillé une fois la police semée : le même cercle, en bleu.
    pub watched: Option<([f32; 2], f32)>,
    /// Témoins au téléphone avec la police.
    pub callers: &'a [[f32; 2]],
    /// Planques (P39) : position et couleur (or à vendre, vert à soi), dessinées en maisons.
    pub homes: &'a [([f32; 2], Rgba)],
    /// Donneurs de mission (P47) : un disque jaune, collé au bord de la minimap quand il est loin.
    pub givers: &'a [[f32; 2]],
    /// Le joueur : position et direction (unitaire, `[x, z]`).
    pub me: [f32; 2],
    pub forward: [f32; 2],
    /// Épaisseur de l'itinéraire (pixels de l'image).
    pub line_px: f32,
    /// Alterne le rouge et le bleu des gyrophares.
    pub blink: bool,
    /// Garde les marqueurs éloignés sur le bord de la minimap.
    pub clamp_markers: bool,
}

const ROUTE_CASING: Rgba = [30, 30, 36, 255];
const COP_RED: Rgba = [235, 50, 50, 255];
const SEARCH_COLOR: Rgba = [255, 170, 40, 255];
const WATCHED_COLOR: Rgba = [110, 170, 255, 255];
const CALLER_COLOR: Rgba = [255, 255, 255, 255];
/// La zone de recherche est un cercle en tirets : nombre de segments et largeur du trait.
const SEARCH_SEGMENTS: usize = 72;
const SEARCH_WIDTH: f32 = 3.0;
const GIVER_COLOR: Rgba = [255, 215, 40, 255];
const COP_BLUE: Rgba = [60, 110, 255, 255];
const ME: Rgba = [255, 255, 255, 255];

/// Dessine l'itinéraire, la destination, les policiers et le joueur dans l'image de la vue.
pub fn draw_overlay(c: &mut Canvas, v: &View, round: bool, o: &Overlay) {
    let pts: Vec<(f32, f32)> = o.route.iter().map(|&p| v.to_view(p)).collect();
    for w in pts.windows(2) {
        c.line(w[0], w[1], o.line_px + 2.0, ROUTE_CASING);
    }
    for w in pts.windows(2) {
        c.line(w[0], w[1], o.line_px, o.route_color);
    }
    // Le garage reste visible en bord de minimap même loin ; la destination par-dessus.
    for (marker, r) in [(o.beacon, 5.0), (o.marker, 7.0)] {
        let Some((p, color)) = marker else { continue };
        let mut m = v.to_view(p);
        if o.clamp_markers {
            m = clamp_marker(m, v, round);
        }
        c.disc(m, r, ROUTE_CASING);
        c.disc(m, r - 2.0, color);
    }
    for &p in o.givers {
        let mut m = v.to_view(p);
        if o.clamp_markers {
            m = clamp_marker(m, v, round);
        }
        c.disc(m, 6.0, ROUTE_CASING);
        c.disc(m, 4.0, GIVER_COLOR);
    }
    for &(p, color) in o.homes {
        let (m, r) = (v.to_view(p), 5.5);
        let m = if o.clamp_markers {
            clamp_marker(m, v, round)
        } else {
            m
        };
        // Maison : un toit triangulaire sur un corps carré, cerclés de sombre.
        let at = |x: f32, y: f32| (m.0 + x * r, m.1 + y * r);
        c.triangle(
            at(-1.35, -0.05),
            at(1.35, -0.05),
            at(0.0, -1.35),
            ROUTE_CASING,
        );
        c.triangle(at(-1.0, -0.15), at(1.0, -0.15), at(0.0, -1.0), color);
        c.disc(at(0.0, 0.6), r * 0.8, ROUTE_CASING);
        c.disc(at(0.0, 0.6), r * 0.55, color);
    }
    for (ring, color) in [(o.watched, WATCHED_COLOR), (o.search, SEARCH_COLOR)] {
        let Some((center, radius)) = ring else {
            continue;
        };
        let at = |k: usize| {
            let a = k as f32 / SEARCH_SEGMENTS as f32 * std::f32::consts::TAU;
            v.to_view([center[0] + radius * a.cos(), center[1] + radius * a.sin()])
        };
        // Un segment sur deux : un trait en tirets, qui ne cache pas la carte dessous.
        for k in (0..SEARCH_SEGMENTS).step_by(2) {
            c.line(at(k), at(k + 1), SEARCH_WIDTH, color);
        }
    }
    for (i, &p) in o.cops.iter().enumerate() {
        let m = v.to_view(p);
        let red = (i % 2 == 0) == o.blink;
        c.disc(m, 4.5, ROUTE_CASING);
        c.disc(m, 3.2, if red { COP_RED } else { COP_BLUE });
    }
    for &p in o.callers {
        let m = v.to_view(p);
        c.disc(m, 5.0, COP_RED);
        c.disc(m, 3.0, CALLER_COLOR);
    }
    let me = v.to_view(o.me);
    let tip = v.to_view([o.me[0] + o.forward[0], o.me[1] + o.forward[1]]);
    let (dx, dy) = (tip.0 - me.0, tip.1 - me.1);
    let n = dx.hypot(dy).max(1e-4);
    let (dir, perp) = ((dx / n, dy / n), (-dy / n, dx / n));
    let at = |f: f32, s: f32| (me.0 + dir.0 * f + perp.0 * s, me.1 + dir.1 * f + perp.1 * s);
    c.triangle(at(10.0, 0.0), at(-6.5, 6.5), at(-6.5, -6.5), ROUTE_CASING);
    c.triangle(at(8.0, 0.0), at(-4.5, 4.5), at(-4.5, -4.5), ME);
}

fn clamp_marker(m: (f32, f32), v: &View, round: bool) -> (f32, f32) {
    let (center_x, center_y) = (v.width as f32 / 2.0, v.height as f32 / 2.0);
    if round {
        let (dx, dy) = (m.0 - center_x, m.1 - center_y);
        let distance = dx.hypot(dy);
        let radius = v.width.min(v.height) as f32 / 2.0 - 9.0;
        if distance > radius {
            return (
                center_x + dx / distance * radius,
                center_y + dy / distance * radius,
            );
        }
        m
    } else {
        (
            m.0.clamp(9.0, v.width as f32 - 9.0),
            m.1.clamp(9.0, v.height as f32 - 9.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f32, z0: f32, x1: f32, z1: f32) -> Vec<[f32; 2]> {
        vec![[x0, z0], [x1, z0], [x1, z1], [x0, z1]]
    }

    #[test]
    fn polygon_fill_respects_holes() {
        let mut g = Grid::new([0.0, 0.0], [20.0, 20.0], 1.0, GROUND);
        let (outer, hole) = (square(2.0, 2.0, 18.0, 18.0), square(8.0, 8.0, 12.0, 12.0));
        g.fill_polygon(&[&outer, &hole], WATER);
        assert_eq!(g.sample([5.0, 5.0]), WATER);
        assert_eq!(g.sample([10.0, 10.0]), GROUND, "trou");
        assert_eq!(g.sample([1.0, 10.0]), GROUND, "hors du polygone");
        let filled = g.px.iter().filter(|&&p| p == WATER).count();
        assert!((filled as i32 - (16 * 16 - 4 * 4)).abs() <= 8, "{filled}");
    }

    #[test]
    fn thick_line_covers_its_width_only() {
        let mut g = Grid::new([0.0, 0.0], [30.0, 30.0], 1.0, GROUND);
        g.line([5.0, 15.0], [25.0, 15.0], 6.0, ROAD_MINOR);
        assert_eq!(g.sample([15.0, 15.0]), ROAD_MINOR);
        assert_eq!(g.sample([15.0, 17.5]), ROAD_MINOR);
        assert_eq!(g.sample([15.0, 19.5]), GROUND);
        assert_eq!(g.sample([29.0, 15.0]), GROUND);
    }

    #[test]
    fn view_maps_forward_up_and_round_trips() {
        // Orienté vers l'est (+X) : un point à l'est est au-dessus du centre.
        let v = View {
            center: [100.0, 50.0],
            up: [1.0, 0.0],
            mpp: 2.0,
            width: 100,
            height: 100,
        };
        let (x, y) = v.to_view([120.0, 50.0]);
        assert!(
            (x - 50.0).abs() < 1e-3 && (y - 40.0).abs() < 1e-3,
            "{x} {y}"
        );
        // Vers l'est, la droite de l'écran est le sud (+Z).
        let (x, _) = v.to_view([100.0, 60.0]);
        assert!(x > 50.0);
        for p in [[93.0, 71.0], [-20.0, 4.0]] {
            let back = v.to_world(v.to_view(p));
            assert!((back[0] - p[0]).abs() < 1e-3 && (back[1] - p[1]).abs() < 1e-3);
        }
        // Vers le nord (-Z) : le nord est en haut, l'est à droite.
        let n = View {
            up: [0.0, -1.0],
            ..v
        };
        let (x, y) = n.to_view([110.0, 40.0]);
        assert!(x > 50.0 && y < 50.0);
    }

    #[test]
    fn rectangular_view_centers_and_inverts_each_axis() {
        let view = View {
            center: [10.0, 20.0],
            up: [0.0, -1.0],
            mpp: 2.0,
            width: 80,
            height: 40,
        };
        assert_eq!(view.to_view([10.0, 20.0]), (40.0, 20.0));
        let world = view.to_world((60.0, 10.0));
        assert_eq!(world, [50.0, 0.0]);
    }

    #[test]
    fn round_view_is_transparent_outside_the_disc() {
        let g = Grid::new([0.0, 0.0], [50.0, 50.0], 1.0, WATER);
        let v = View {
            center: [25.0, 25.0],
            up: [0.0, -1.0],
            mpp: 1.0,
            width: 40,
            height: 40,
        };
        let mut out = vec![0u8; 40 * 40 * 4];
        render_view(&g, &v, true, &mut out);
        let at = |x: usize, y: usize| out[(y * 40 + x) * 4..(y * 40 + x) * 4 + 4].to_vec();
        assert_eq!(at(0, 0), vec![0, 0, 0, 0]);
        assert_eq!(at(20, 20), WATER.to_vec());
        assert_eq!(at(20, 0), DARK.to_vec(), "liseré en haut du disque");
        let mut square_out = vec![0u8; 40 * 40 * 4];
        render_view(&g, &v, false, &mut square_out);
        assert_eq!(&square_out[0..4], &WATER);
    }

    #[test]
    fn overlay_draws_player_route_and_clamps_marker() {
        let g = Grid::new([0.0, 0.0], [100.0, 100.0], 1.0, GROUND);
        let v = View {
            center: [50.0, 50.0],
            up: [0.0, -1.0],
            mpp: 1.0,
            width: 60,
            height: 60,
        };
        let mut out = vec![0u8; 60 * 60 * 4];
        render_view(&g, &v, true, &mut out);
        let mut canvas = Canvas {
            w: 60,
            px: &mut out,
        };
        let o = Overlay {
            route: &[[50.0, 50.0], [50.0, 30.0]],
            route_color: [1, 2, 3, 255],
            marker: Some(([50.0, -500.0], [9, 8, 7, 255])),
            beacon: None,
            cops: &[],
            search: None,
            watched: None,
            callers: &[],
            homes: &[],
            givers: &[],
            me: [50.0, 50.0],
            forward: [0.0, -1.0],
            line_px: 3.0,
            blink: true,
            clamp_markers: true,
        };
        draw_overlay(&mut canvas, &v, true, &o);
        let at = |x: usize, y: usize| out[(y * 60 + x) * 4..(y * 60 + x) * 4 + 3].to_vec();
        assert_eq!(
            at(30, 28),
            vec![255, 255, 255],
            "pointe de la flèche, vers le haut"
        );
        assert_eq!(at(30, 18), vec![1, 2, 3], "itinéraire devant le joueur");
        // Destination très loin au nord : collée en haut du disque.
        assert_eq!(at(30, 6), vec![9, 8, 7]);
    }

    /// La vraie ville : le garage et le commissariat sont dessinés, il y a des routes et des bâtiments.
    #[test]
    fn real_map_has_landmarks_roads_and_buildings() {
        let path = crate::city::map_file();
        let map: MapFile = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let airfield = crate::city::profile().airfield.as_ref();
        let g = build(&map, airfield);
        assert_eq!(g.sample(map.garage), GARAGE);
        assert_eq!(g.sample(map.police_station), STATION);
        let count = |c: Rgba| g.px.iter().filter(|&&p| p == c).count();
        assert!(count(BUILDING) > 20_000, "bâtiments : {}", count(BUILDING));
        assert!(count(WATER) > 20_000, "eau : {}", count(WATER));
        assert!(count(ROAD_MINOR) > 10_000, "rues : {}", count(ROAD_MINOR));
        // L'aéroport est au bout de la Grande-Armée, à 4,3 km à l'ouest : environ 4 900 px.
        assert!(g.w > 1000 && g.w < 6000, "{}", g.w);
        if let Some(p) = airfield {
            let [u0, v0, _, _] = plan::RUNWAY;
            assert_eq!(g.sample(p.at([u0 + 300.0, v0 + 8.0])), RUNWAY);
            assert_eq!(g.sample(p.at([300.0, 900.0])), MILITARY);
        }
    }

    /// La zone de recherche se dessine en cercle de tirets orange autour de son centre.
    #[test]
    fn search_zone_is_drawn_as_a_ring_around_its_center() {
        let v = View {
            center: [0.0, 0.0],
            up: [0.0, -1.0],
            mpp: 1.0,
            width: 80,
            height: 80,
        };
        let mut out = vec![255u8; 80 * 80 * 4];
        let mut canvas = Canvas {
            w: 80,
            px: &mut out,
        };
        let o = Overlay {
            route: &[],
            route_color: [0, 0, 0, 255],
            marker: None,
            beacon: None,
            cops: &[],
            search: Some(([0.0, 0.0], 25.0)),
            watched: None,
            callers: &[],
            homes: &[],
            givers: &[],
            me: [0.0, 0.0],
            forward: [0.0, -1.0],
            line_px: 3.0,
            blink: true,
            clamp_markers: false,
        };
        draw_overlay(&mut canvas, &v, false, &o);
        let orange =
            |x: usize, y: usize| out[(y * 80 + x) * 4..(y * 80 + x) * 4 + 3] == SEARCH_COLOR[..3];
        let found = (0..80)
            .flat_map(|y| (0..80).map(move |x| (x, y)))
            .filter(|&(x, y)| orange(x, y))
            .collect::<Vec<_>>();
        assert!(found.len() > 50, "anneau tracé : {} pixels", found.len());
        for (x, y) in found {
            let d = (x as f32 + 0.5 - 40.0).hypot(y as f32 + 0.5 - 40.0);
            assert!((d - 25.0).abs() < 3.0, "pixel hors de l'anneau : {d}");
        }
    }
}
