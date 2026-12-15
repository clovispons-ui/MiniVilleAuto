//! Aperçu SVG de la map (`target/map_debug.svg`), écrit à la main en texte.
//!
//! Les coordonnées SVG sont directement `[x, z]` en mètres : l'axe y du SVG pointe vers le bas,
//! comme Z vers le sud. Le nord est donc en haut, sans retournement.

use std::fmt::Write;

use crate::types::{Area, MapFile};

/// Rend la map : sol, eau, bâtiments, routes (sens uniques en rouge), zone jouable, repères
/// et points de jeu.
pub fn render(map: &MapFile) -> String {
    let [x0, z0] = map.data_bbox.min;
    let [w, h] = [map.data_bbox.max[0] - x0, map.data_bbox.max[1] - z0];
    let mut s = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x0} {z0} {w} {h}" width="{w}" height="{h}" font-family="sans-serif">"#
    );
    // Un seul <path> par couche. Règle « nonzero » : les trous, tournés dans l'autre sens que
    // leur extérieur, restent vides. Un trou plein trahirait une erreur de sens des sommets.
    let areas = |v: &[Area]| -> Vec<Vec<[f32; 2]>> {
        v.iter()
            .flat_map(|a| std::iter::once(&a.outer).chain(&a.holes).cloned())
            .collect()
    };
    let buildings: Vec<_> = map
        .buildings
        .iter()
        .flat_map(|b| std::iter::once(&b.outer).chain(&b.holes).cloned())
        .collect();
    for (rings, fill) in [
        (areas(&map.ground), "#e8dcc0"),
        (areas(&map.water), "#6fa8dc"),
        (buildings, "#9a9a9a"),
    ] {
        let mut d = String::new();
        for ring in &rings {
            for (i, [x, z]) in ring.iter().enumerate() {
                let cmd = if i == 0 { "M" } else { " " };
                let _ = write!(d, "{cmd}{x:.1},{z:.1}");
            }
            d.push('Z');
        }
        let _ = write!(s, r#"<path fill="{fill}" d="{d}"/>"#);
    }
    for road in &map.roads {
        let pts: Vec<String> = road
            .points
            .iter()
            .map(|[x, z]| format!("{x:.1},{z:.1}"))
            .collect();
        let color = if road.oneway { "#c00000" } else { "#000000" };
        let _ = write!(
            s,
            r#"<polyline points="{}" fill="none" stroke="{color}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"/>"#,
            pts.join(" "),
            road.width
        );
    }
    let p = map.play_bbox;
    let _ = write!(
        s,
        r##"<rect x="{}" y="{}" width="{}" height="{}" fill="none" stroke="#333" stroke-width="2" stroke-dasharray="10 6"/>"##,
        p.min[0],
        p.min[1],
        p.max[0] - p.min[0],
        p.max[1] - p.min[1]
    );
    let mut points: Vec<_> = map
        .landmarks
        .iter()
        .map(|l| (l.pos, "#8e44ad", 4.0, l.name.as_deref().unwrap_or(&l.kind)))
        .collect();
    points.extend([
        (map.spawn, "#00a000", 10.0, "SPAWN"),
        (map.police_station, "#0030c0", 10.0, "POLICE"),
        (map.garage, "#ff8000", 10.0, "GARAGE"),
    ]);
    for ([x, z], color, r, label) in points {
        let _ = write!(
            s,
            r##"<circle cx="{x:.1}" cy="{z:.1}" r="{r}" fill="{color}" stroke="#fff"/><text x="{:.1}" y="{:.1}" font-size="{}" fill="{color}">{}</text>"##,
            x + r + 2.0,
            z + r / 2.0,
            r + 8.0,
            escape(label)
        );
    }
    s.push_str("</svg>\n");
    s
}

/// Échappe les caractères spéciaux du XML dans un texte.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
