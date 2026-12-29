// Façades (P65) : le matériau standard de Bevy, plus
//  - des fenêtres « en profondeur » (interior mapping) : chaque vitre est une fenêtre sur une pièce
//    de 4 m de large, tirée au sort : papier peint, plafonnier, rideaux, télé qui clignote ;
//  - des volets dessinés ici (couleur choisie par bâtiment) ou absents.
// Les rectangles (fenêtre, volets, vitrines) sont ceux de l'atlas de `crates/game/src/map/facade.rs`
// (cellule de 4 m × 3 m) : toute modification de l'atlas doit être refaite ici.
// Le choix de volets du bâtiment arrive dans l'alpha de la couleur de sommet : `1 - L / 8`,
// L = 0 pas une façade, 1 sans volets, 2 à 5 volets de couleur d'indice L - 2.
// Façades en relief (qualité Cinéma, `crates/game/src/map/relief.rs`) : chambranles, appuis,
// corniches et bandeaux sont de la géométrie, les fenêtres sont creusées dans le mur. Le fond de
// chaque fenêtre porte `v + 2` : on y dessine la fenêtre sans refaire l'embrasure.
// Base : exemple `extended_material` de Bevy 0.20.1 (MIT / Apache-2.0).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::{view, globals},
};
import super::light::{Baked, baked_light};

struct Facade {
    // x = lampes allumées (0 à 1), y = lumière du jour (0 à 1), z = fenêtres en profondeur (0 ou 1),
    // w = part maximale de pièces allumées.
    light: vec4<f32>,
    // x = part de télés parmi les pièces allumées, y = part de rideaux, z = nombre de couleurs de
    // pièces, w = nombre de couleurs de volets.
    shares: vec4<f32>,
    shutters: array<vec4<f32>, 4>,
    rooms: array<vec4<f32>, 6>,
    // x = façades haussmanniennes (0 ou 1), y = largeur d'une travée d'étage (m), z = façades en
    // relief (0 ou 1), w = côté d'une répétition de la pierre scannée (Cinéma, m ; 0 : texture
    // normale de 2,4 m).
    style: vec4<f32>,
    // xyz = direction vers le soleil ou la lune ; w = rayon (m) garni de pièces modélisées autour de
    // la caméra (`kit.rs`, 0 : aucune).
    sun: vec4<f32>,
    // Ciel reflété par les vitres : horizon et zénith (rgb linéaire).
    sky_low: vec4<f32>,
    sky_high: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> facade: Facade;
// Pierre (P84) : R, V = relief, B = rugosité, A = variation de couleur (0,5 = neutre).
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var stone_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var stone_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> baked: Baked;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var sky_volume: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var sky_volume_sampler: sampler;

const STONE: vec3<f32> = vec3<f32>(0.96, 0.93, 0.86);
const JOINT: vec3<f32> = vec3<f32>(0.82, 0.78, 0.70);
const FRAME: vec3<f32> = vec3<f32>(0.90, 0.90, 0.86);
const GLASS: vec3<f32> = vec3<f32>(0.13, 0.16, 0.20);

// Les constantes ci-dessus sont des valeurs sRGB (comme dans l'atlas) : on les passe en linéaire.
fn s2l(c: vec3<f32>) -> vec3<f32> {
    return pow(c, vec3<f32>(2.2));
}

fn in_rect(x: f32, y: f32, x0: f32, x1: f32, y0: f32, y1: f32) -> bool {
    return x >= x0 && x < x1 && y >= y0 && y < y1;
}

// Hash de Dave Hoskins : un nombre de 0 à 1 pour un point 3D.
fn hash13(p: vec3<f32>) -> f32 {
    var p3 = fract(p * 0.1031);
    p3 += dot(p3, p3.zyx + 31.32);
    return fract((p3.x + p3.y) * p3.z);
}

// Pierre de taille : même dessin que `stone` de l'atlas (assises de 0,4 m, joints décalés).
fn stone_at(x: f32, y: f32) -> vec3<f32> {
    let row = floor(y / 0.4);
    let block = fract(x + 0.5 * (row % 2.0));
    if fract(y / 0.4) < 0.04 || block < 0.03 {
        return s2l(JOINT);
    }
    return s2l(STONE);
}

// 0 hors fenêtre, 1 cadre, 2 vitre : la fenêtre d'étage de l'atlas (cadre de 7 cm, meneaux).
fn upper_window(x: f32, y: f32) -> i32 {
    if !in_rect(x, y, 1.45, 2.55, 0.75, 2.55) {
        return 0;
    }
    let mullion = abs(x - 2.0) < 0.03 || fract((y - 0.75) / 0.6) < 0.05;
    if in_rect(x, y, 1.53, 2.47, 0.75, 2.47) && !mullion {
        return 2;
    }
    return 1;
}

// Persienne : lames horizontales.
fn slats(y: f32) -> f32 {
    return select(1.0, 0.8, fract((y - 0.75) / 0.08) < 0.25);
}

// Pièce vue par la vitre. `p` : point sur la vitre (x le long du mur de 0 à 4 m, y en hauteur de
// 0 à 3 m, dans la cellule), `d` : direction du regard dans le repère de la pièce (x le long du
// mur, y vers le haut, z vers l'intérieur). `key` : identifiant de la pièce. Renvoie la lumière
// sortante (même échelle que les émissifs : l'exposition de la caméra est déjà appliquée).
fn room_colour(p: vec2<f32>, d: vec3<f32>, key: vec3<f32>, win: vec2<f32>, shop: bool, dist: f32) -> vec3<f32> {
    let r1 = hash13(key + vec3<f32>(7.1, 1.3, 2.9));
    let r2 = hash13(key + vec3<f32>(13.7, 5.3, 1.1));
    let r3 = hash13(key + vec3<f32>(21.3, 9.7, 4.1));
    let r4 = hash13(key + vec3<f32>(3.3, 17.9, 6.7));
    let r5 = hash13(key + vec3<f32>(29.9, 2.1, 12.3));
    let r6 = hash13(key + vec3<f32>(5.5, 23.1, 8.8));
    let r7 = hash13(key + vec3<f32>(11.1, 4.4, 19.9));

    let depth = select(3.0 + 2.5 * r4, 2.2 + 1.8 * r4, shop);
    let night_on = facade.light.x;
    let day = facade.light.y;
    let lit = !shop && r1 < night_on * facade.light.w;
    let tv = lit && !shop && r2 < facade.shares.x;
    let curtains = !shop && r3 < facade.shares.y;
    let closed = curtains && r3 < facade.shares.y * 0.5;
    let n_rooms = max(i32(facade.shares.z), 1);
    let idx = min(i32(r5 * f32(n_rooms)), n_rooms - 1);
    let wall = s2l(facade.rooms[idx].rgb);

    let lamp_colour = mix(vec3<f32>(1.0, 0.72, 0.42), vec3<f32>(0.85, 0.92, 1.0), step(0.82, r6));
    let flicker = 0.5 + 0.5 * hash13(vec3<f32>(floor(globals.time * 6.0 + r7 * 50.0), r7 * 9.0, 1.0));
    let tv_colour = mix(vec3<f32>(0.30, 0.50, 1.0), vec3<f32>(1.0, 0.55, 0.35), step(0.7, hash13(vec3<f32>(floor(globals.time * 2.0 + r7 * 30.0), r7, 3.0)))) * (0.45 + 0.9 * flicker);

    // Rayon de la vitre jusqu'aux murs de la pièce (boîte de 4 m × 3 m × `depth`).
    let ex = select(d.x, 1.0e-4, abs(d.x) < 1.0e-4);
    let ey = select(d.y, 1.0e-4, abs(d.y) < 1.0e-4);
    let tx = select((0.0 - p.x) / ex, (4.0 - p.x) / ex, ex > 0.0);
    let ty = select((0.0 - p.y) / ey, (3.0 - p.y) / ey, ey > 0.0);
    let tz = depth / max(d.z, 1.0e-4);
    var t = tz;
    var face = 0; // 0 fond, 1 mur gauche, 2 mur droit, 3 sol, 4 plafond
    if tx < t {
        t = tx;
        face = select(1, 2, ex > 0.0);
    }
    if ty < t {
        t = ty;
        face = select(3, 4, ey > 0.0);
    }
    let h = vec3<f32>(p.x + d.x * t, p.y + d.y * t, d.z * t);

    var albedo = wall;
    var n = vec3<f32>(0.0, 0.0, -1.0);
    var emit = vec3<f32>(0.0);
    if face == 0 {
        // Fond : buffet bas, télé dessus, cadre au mur.
        if h.y < 0.85 && h.x > 0.4 && h.x < 3.6 {
            albedo = s2l(vec3<f32>(0.34, 0.22, 0.14));
        }
        if in_rect(h.x, h.y, 1.5, 2.5, 0.9, 1.5) {
            albedo = vec3<f32>(0.005);
            if tv {
                emit = tv_colour * 2.2;
            }
        } else if r7 > 0.4 && in_rect(h.x, h.y, 0.7, 1.3, 1.4, 2.1) {
            albedo = select(s2l(vec3<f32>(0.25, 0.18, 0.12)), s2l(vec3<f32>(0.75, 0.70, 0.60)), in_rect(h.x, h.y, 0.76, 1.24, 1.46, 2.04));
        }
    } else if face == 1 {
        n = vec3<f32>(1.0, 0.0, 0.0);
        albedo = wall * 0.9;
    } else if face == 2 {
        n = vec3<f32>(-1.0, 0.0, 0.0);
        albedo = wall * 0.9;
    } else if face == 3 {
        n = vec3<f32>(0.0, 1.0, 0.0);
        let plank = select(1.0, 0.7, fract(h.z * 3.0) < 0.05);
        albedo = s2l(vec3<f32>(0.46, 0.32, 0.20)) * plank;
    } else {
        n = vec3<f32>(0.0, -1.0, 0.0);
        albedo = vec3<f32>(0.78, 0.78, 0.76);
        if lit && !tv && length(h.xz - vec2<f32>(2.0, depth * 0.5)) < 0.22 {
            emit = lamp_colour * 4.0;
        }
    }

    // Lumière : plafonnier (pièce allumée), télé (pièce allumée de la télé), jour par la fenêtre.
    // Boutique : rayonnages garnis sur le fond et les côtés, comptoir de présentation.
    if shop && face <= 2 {
        let along = select(h.z, h.x, face == 0);
        let shelf = h.y / 0.46;
        // Articles de largeurs différentes d'une étagère à l'autre.
        let size = 0.12 + 0.22 * hash13(vec3<f32>(floor(shelf), r5 * 40.0, f32(face)));
        let slot = vec3<f32>(floor(along / size), floor(shelf), r5 * 40.0 + f32(face));
        let top = 0.35 + 0.5 * hash13(slot + 3.7);
        let inside = fract(along / size);
        if h.y > 0.25 && h.y < 2.3 {
            albedo = wall * 0.30;
            if fract(shelf) < 0.06 {
                albedo = vec3<f32>(0.16, 0.11, 0.07);
            } else if fract(shelf) < top && inside > 0.06 && inside < 0.94 && hash13(slot) > 0.35 {
                // Chaque boutique a sa dominante ; quelques articles s'en écartent.
                let own = vec3<f32>(hash13(key + 31.0), hash13(key + 37.0), hash13(key + 41.0));
                let hue = mix(own, vec3<f32>(hash13(slot + 11.0), hash13(slot + 17.0), hash13(slot + 23.0)), 0.35);
                let grey = vec3<f32>(dot(hue, vec3<f32>(0.33)));
                albedo = mix(grey, hue, 0.6) * (0.10 + 0.45 * hash13(slot + 29.0));
            }
        }
    }

    var light = vec3<f32>(0.01);
    if shop {
        // Les commerces laissent leurs spots allumés, de jour comme de nuit.
        light += vec3<f32>(1.0, 0.86, 0.68) * (0.16 + 0.42 * smoothstep(0.2, 2.6, h.y)) / (1.0 + 0.12 * h.z * h.z) * mix(1.0, 0.7, night_on);
    }
    if lit && !tv {
        let l = vec3<f32>(2.0, 2.75, depth * 0.5) - h;
        let d2 = dot(l, l);
        light += lamp_colour * (7.0 * max(dot(n, normalize(l)), 0.0) + 0.9) / (1.0 + 0.8 * d2);
    }
    if tv {
        let l = vec3<f32>(2.0, 1.2, 0.2) - h;
        let d2 = dot(l, l);
        light += tv_colour * (3.0 * max(dot(n, normalize(l)), 0.0) + 0.5) / (1.0 + 0.5 * d2);
    }
    light += day * vec3<f32>(0.95, 0.98, 1.0) * 0.17 / (1.0 + 0.25 * h.z * h.z);
    var col = albedo * light + emit;

    // Rideaux : tirés (toute la vitre) ou ouverts (deux bandes sur les côtés), tissu plissé.
    if curtains {
        let cloth = s2l(facade.rooms[(idx + 2) % n_rooms].rgb) * (0.85 + 0.15 * sin(win.x * 60.0));
        var glow = vec3<f32>(0.02) + day * 0.30;
        if lit {
            glow += lamp_colour * 0.9;
        }
        if tv {
            glow += tv_colour * 0.5;
        }
        if closed || win.x < 0.18 || win.x > 0.82 {
            col = cloth * glow;
        }
    }

    // De loin, la pièce se fond dans sa couleur moyenne (pas de scintillement).
    let far = smoothstep(35.0, 100.0, dist);
    let mean = wall * (vec3<f32>(0.02) + day * 0.12 + select(vec3<f32>(0.0), lamp_colour * 0.5, lit));
    return mix(col, mean, far);
}

// Couverture (0 à 1) d'une forme de distance signée `d` (négative dedans), lissée sur un pixel `w`.
fn cover(d: f32, w: f32) -> f32 {
    return clamp(0.5 - d / w, 0.0, 1.0);
}

fn box_sd(p: vec2<f32>, c: vec2<f32>, h: vec2<f32>) -> f32 {
    let q = abs(p - c) - h;
    return max(q.x, q.y);
}

fn smooth_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash13(vec3<f32>(i, 1.7));
    let b = hash13(vec3<f32>(i + vec2<f32>(1.0, 0.0), 1.7));
    let c = hash13(vec3<f32>(i + vec2<f32>(0.0, 1.0), 1.7));
    let d = hash13(vec3<f32>(i + vec2<f32>(1.0, 1.0), 1.7));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Ce que reflète une vitre dans la direction `r` : le ciel en haut, l'immeuble d'en face en bas.
fn reflected(r: vec3<f32>) -> vec3<f32> {
    let sky = mix(facade.sky_low.rgb, facade.sky_high.rgb, 1.0 - exp(-3.2 * max(r.y, 0.0)));
    let street = facade.sky_low.rgb * vec3<f32>(0.42, 0.38, 0.32);
    return mix(street, sky, smoothstep(0.18, 0.55, r.y));
}

// Une surface de mur : couleur, relief ajouté à la normale (x le long du mur, y vers le haut).
struct Surface {
    colour: vec3<f32>,
    tilt: vec2<f32>,
    rough: f32,
    // Position sur la vitre (x de 0 à 4 m dans la pièce, y de 0 à 3 m) et part de verre.
    glass_at: vec2<f32>,
    glass: f32,
    // Part de la vitre à l'ombre de l'embrasure.
    shade: f32,
}

// Pierre de taille : assises de 0,38 m, blocs décalés, joints fins et creux.
fn ashlar(p: vec2<f32>, tint: vec3<f32>, w: f32, course: f32, joint: f32) -> Surface {
    var s: Surface;
    let row = floor(p.y / course);
    let shift = hash13(vec3<f32>(row, 3.1, 0.7));
    let bx = p.x / 0.92 + shift;
    let dy = abs(fract(p.y / course) - 0.5) * course;
    let dx = abs(fract(bx) - 0.5) * 0.92;
    let edge = min(course * 0.5 - dy, 0.46 - dx);
    let line = cover(edge - joint, max(w, 0.004)) * clamp(joint * 2.5 / max(w, 0.004), 0.0, 1.0);
    let block = hash13(vec3<f32>(floor(bx), row, 5.0));
    s.colour = tint * (0.95 + 0.09 * block) * (1.0 - 0.42 * line);
    let up = select(-1.0, 1.0, fract(p.y / course) > 0.5);
    s.tilt = vec2<f32>(0.0, up * line * 0.7);
    s.rough = 0.9;
    return s;
}

// Côté d'une case de pièces modélisées (m) : le `CELL` de `dressing.rs`.
const KIT_CELL: f32 = 25.0;
// Hauteur de caméra (m) à partir de laquelle on s'éloigne des façades : le `TOP` de `dressing.rs`.
const KIT_TOP: f32 = 20.0;

// La fenêtre centrée en `c` (x, z) porte-t-elle ses pièces modélisées ? Même règle que `shown`.
fn kit_here(c: vec2<f32>) -> bool {
    let middle = (floor(c / KIT_CELL) + 0.5) * KIT_CELL;
    let eye = view.world_position;
    return length(vec3<f32>(middle - eye.xz, max(eye.y - KIT_TOP, 0.0))) < facade.sun.w;
}

// Étage haussmannien. `p` : x depuis le milieu de la travée, y depuis le plancher (étage de 3 m).
// `wall` : mètres le long du mur et en hauteur. `ld` : regard dans le repère du mur (x à droite,
// y en haut, z vers l'intérieur). `sun` : direction du soleil dans ce repère (z vers l'extérieur).
// `relief` : les bandeaux sont de la géométrie (pas d'ombre dessinée) ; `recessed` : ce fragment est
// au fond d'une fenêtre creusée (pas d'embrasure dessinée) ; `kit` : l'encadrement et le garde-corps
// sont des pièces modélisées, posées devant.
fn upper_storey(p: vec2<f32>, wall: vec2<f32>, ld: vec3<f32>, sun: vec3<f32>, tint: vec3<f32>, w: f32, floor_index: i32, shutters: i32, closed: bool, blank: bool, relief: bool, recessed: bool, kit: bool) -> Surface {
    var s = ashlar(wall, tint, w, 0.38, 0.006);
    let trim = tint * 1.07;

    // Bandeau d'étage : filet clair, ombre portée juste dessous (haut de l'étage inférieur).
    let band = cover(p.y - 0.13, w);
    s.colour = mix(s.colour, trim, band);
    s.tilt = mix(s.tilt, vec2<f32>(0.0, 0.8 * smoothstep(0.08, 0.13, p.y) - 0.6 * smoothstep(0.04, 0.0, p.y)), band);
    if !relief {
        s.colour *= 1.0 - 0.35 * smoothstep(2.88, 3.0, p.y);
    }
    if blank {
        return s;
    }

    // Baie : 1,12 m de large, presque du plancher au plafond.
    let centre = vec2<f32>(0.0, 1.40);
    let half = vec2<f32>(0.56, 1.14);
    let opening = box_sd(p, centre, half);

    // Chambranle mouluré de 17 cm, et corniche de fenêtre aux étages nobles.
    let surround = box_sd(p, vec2<f32>(0.0, 1.36), vec2<f32>(0.73, 1.36));
    let on = cover(surround, w) * (1.0 - band);
    s.colour = mix(s.colour, trim, on);
    let lip = smoothstep(-0.05, -0.01, surround) + 0.7 * smoothstep(0.05, 0.02, opening);
    let side = select(0.0, sign(p.x), abs(p.x) > 0.56);
    s.tilt = mix(s.tilt, vec2<f32>(side * lip * 0.7, 0.0), on);
    s.colour *= 1.0 - 0.22 * smoothstep(0.07, 0.0, abs(surround - 0.035)) * (1.0 - band);
    if floor_index <= 3 {
        let hood = box_sd(p, vec2<f32>(0.0, 2.80), vec2<f32>(0.86, 0.07));
        let under = box_sd(p, vec2<f32>(0.0, 2.64), vec2<f32>(0.82, 0.10));
        if !kit {
            s.colour *= 1.0 - 0.45 * cover(under, max(w, 0.05));
        }
        let h = cover(hood, w);
        s.colour = mix(s.colour, trim * 1.03, h);
        s.tilt = mix(s.tilt, vec2<f32>(0.0, select(-0.5, 0.7, p.y > 2.82)), h);
    }

    // Volets persiennes repliés de chaque côté, ou fermés.
    if shutters >= 0 {
        let paint = facade.shutters[shutters].rgb;
        let lame = fract(p.y / 0.055);
        let slat = mix(mix(0.62, 1.05, lame), 0.85, clamp(w / 0.04, 0.0, 1.0));
        // Un chambranle modélisé cacherait le bord des vantaux : on les écarte un peu.
        let leaf_x = select(vec2<f32>(0.87, 0.28), vec2<f32>(0.98, 0.24), kit);
        let leaf = box_sd(vec2<f32>(abs(p.x), p.y), vec2<f32>(leaf_x.x, 1.40), vec2<f32>(leaf_x.y, 1.12));
        let rail = step(-0.045, leaf);
        let c = cover(leaf, w);
        s.colour *= 1.0 - 0.3 * cover(leaf - 0.05, 0.06) * (1.0 - c);
        s.colour = mix(s.colour, paint * mix(slat, 1.0, rail), c);
        s.rough = mix(s.rough, 0.6, c);
        if closed {
            let o = cover(opening, w);
            let seam = 1.0 - 0.6 * cover(abs(p.x) - 0.008, w);
            s.colour = mix(s.colour, paint * slat * seam * 0.9, o);
            s.tilt *= 1.0 - o;
            return s;
        }
    }

    // Embrasure de 24 cm : on suit le regard jusqu'au plan de la fenêtre.
    let o = select(cover(opening, w), 1.0, recessed);
    if o > 0.0 && ld.z > 0.02 {
        // Au fond d'une fenêtre creusée, on y est déjà ; sinon on suit le regard sur 24 cm.
        let q = select(p + ld.xy / ld.z * 0.24, p, recessed);
        let inner = box_sd(q, centre, half);
        // Ombre du soleil dans l'embrasure (la vraie ombre suffit au fond d'une fenêtre creusée).
        var shade = 0.0;
        if sun.z > 0.02 && !recessed {
            shade = cover(-box_sd(q + sun.xy / sun.z * 0.24, centre, half), max(w, 0.02));
        }
        var c = tint * 0.62;
        var glass = 0.0;
        if inner < 0.0 {
            // Fenêtre à deux vantaux : dormant, montant central, traverse, petits bois, panneau bas.
            let leaf = vec2<f32>(abs(q.x), q.y);
            let border = -inner - 0.055;
            let stile = leaf.x - 0.045;
            let transom = abs(q.y - 2.02) - 0.032;
            let bars = min(abs(q.y - 1.48), abs(q.y - 0.98)) - 0.011;
            let panel = q.y - 0.62;
            let wood = min(min(border, stile), min(transom, min(bars, panel)));
            let wood_cover = cover(wood, w);
            let bead = 1.0 - 0.18 * smoothstep(0.02, 0.0, abs(wood));
            c = mix(vec3<f32>(0.012), vec3<f32>(0.66, 0.65, 0.61) * bead, wood_cover);
            // Le haut et les côtés du cadre sont dans l'ombre de la baie.
            c *= mix(0.55, 1.0, smoothstep(0.0, 0.35, -inner));
            glass = 1.0 - wood_cover;
        }
        s.colour = mix(s.colour, c * (1.0 - 0.72 * shade), o);
        s.tilt *= 1.0 - o;
        s.rough = mix(s.rough, mix(0.5, 0.06, glass), o);
        s.glass = o * glass;
        s.shade = shade;
        s.glass_at = vec2<f32>(q.x + 2.0, q.y);
    }

    // Garde-corps en fonte devant la fenêtre (loin de la caméra : de près, c'est une pièce du kit).
    let area = box_sd(p, vec2<f32>(0.0, 0.70), vec2<f32>(0.60, 0.44));
    if area < 0.0 && !kit {
        let bar = abs(fract(p.x / 0.10) - 0.5) * 0.10 - 0.007;
        let rails = min(abs(p.y - 1.11) - 0.022, min(abs(p.y - 0.97) - 0.009, abs(p.y - 0.30) - 0.012));
        let motif = vec2<f32>((fract(p.x / 0.20) - 0.5) * 0.20, p.y - 0.63);
        let ring = abs(length(motif) - 0.075) - 0.009;
        let diamond = abs(abs(motif.x) + abs(motif.y) * 0.45 - 0.10) - 0.007;
        let iron = min(min(bar, rails), min(ring, diamond));
        let width = max(w, 0.004);
        let k = mix(cover(iron, width), 0.38, clamp((w - 0.02) / 0.05, 0.0, 1.0));
        s.colour = mix(s.colour, vec3<f32>(0.018, 0.019, 0.021), k);
        s.glass *= 1.0 - k;
        s.rough = mix(s.rough, 0.45, k);
    }
    return s;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

    let level = i32(round((1.0 - in.color.a) * 8.0));
    let grand = facade.style.x > 0.5;
    let n = normalize(in.world_normal);
    // Tangente : le sens des u croissants, soit « la droite de celui qui regarde le mur ».
    let tangent = vec3<f32>(n.z, 0.0, -n.x);
    let to_eye = in.world_position.xyz - view.world_position.xyz;
    let dist = length(to_eye);
    let dir = to_eye / dist;
    let local = vec3<f32>(dot(dir, tangent), dir.y, dot(dir, -n));
    // Mètres le long du mur et en hauteur, et taille d'un pixel sur le mur.
    let wall = vec2<f32>(dot(in.world_position.xyz, tangent), in.world_position.y);
    let pixel = max(max(length(dpdx(wall)), length(dpdy(wall))) * 0.7, 0.0015);
    // Pierre scannée (Cinéma) : son grain se voit plus loin, et la même texture, agrandie et
    // tournée, donne une patine à grande échelle qui casse la répétition.
    let scanned = facade.style.w > 0.0;
    let stone_tile = select(2.4, facade.style.w, scanned);
    let grain = textureSample(stone_texture, stone_sampler, wall / stone_tile);
    let patina = textureSample(stone_texture, stone_sampler, vec2<f32>(wall.y, -wall.x) / (stone_tile * 7.3) + 0.37);
    let vertical = abs(in.world_normal.y) < 0.2;

    var glass = 0.0;
    var cell_x = 0.0;
    var cell_y = 0.0;
    var win = vec2<f32>(0.0);
    var shop = false;
    var key = vec3<f32>(0.0);
    var shade = 0.0;
    var stone_part = select(0.0, 1.0, vertical);
    if level > 0 && vertical {
        let ux = in.uv.x * 4.0;
        let cell = i32(floor(ux)) & 3;
        let x = fract(ux) * 4.0;
        var v = in.uv.y;
        // Fond d'une fenêtre creusée : v + 2 (voir l'en-tête).
        let recessed = v > 1.5;
        if recessed {
            v -= 2.0;
        }
        let relief = facade.style.z > 0.5;
        let tint = in.color.rgb;
        var base = pbr_input.material.base_color;
        if grand && v >= 0.5 && v < 0.985 {
            // Étage haussmannien : `u` = travée + 64 × étage + 1024 × tirage du mur.
            let u = in.uv.x;
            let y = 3.0 * (0.98 - v) / 0.48;
            let index = floor(u);
            key = vec3<f32>(index % 1024.0, floor(u / 1024.0), 7.0);
            let storey = i32(floor(u / 64.0)) & 15;
            let p = vec2<f32>((fract(u) - 0.5) * facade.style.y, y);
            let sun_dir = facade.sun.xyz;
            let sun = vec3<f32>(dot(sun_dir, tangent), sun_dir.y, dot(sun_dir, n));
            let closed = hash13(key + vec3<f32>(2.2, 8.4, 1.9)) < 0.14;
            // Milieu de la fenêtre, sur le mur : `metres` = largeur d'une travée.
            let metres = length(vec2<f32>(dpdx(wall.x), dpdy(wall.x))) / max(length(vec2<f32>(dpdx(u), dpdy(u))), 1.0e-7);
            let centre = in.world_position.xz - tangent.xz * ((fract(u) - 0.5) * metres) + select(vec2<f32>(0.0), n.xz * 0.24, recessed);
            // Étage 15 (`DORMER_STOREY`) : lucarnes, pignons et murs trop bas, où aucune pièce n'est posée.
            let kit = storey != 15 && kit_here(centre);
            let blank = fract(u) < 0.03 && abs(dpdx(in.uv.x)) + abs(dpdy(in.uv.x)) < 1.0e-6;
            let s = upper_storey(p, wall, local, sun, tint, pixel, storey, level - 2, closed, blank, relief, recessed, kit);
            base = vec4<f32>(s.colour, base.a);
            pbr_input.material.perceptual_roughness = s.rough;
            let relief = s.tilt * (1.0 - smoothstep(0.03, 0.12, pixel));
            pbr_input.N = normalize(n + tangent * relief.x + vec3<f32>(0.0, relief.y, 0.0));
            glass = s.glass;
            shade = s.shade;
            cell_x = s.glass_at.x;
            cell_y = s.glass_at.y;
            win = vec2<f32>((cell_x - 1.44) / 1.12, (cell_y - 0.26) / 2.28);
            stone_part = 1.0 - smoothstep(0.55, 0.7, 0.9 - s.rough + 0.55);
        } else if v >= 0.5 && v < 0.985 {
            // Étage : volets, fenêtre.
            let y = 6.0 * (1.0 - v);
            let shuttered = level >= 2;
            let shutter = facade.shutters[clamp(level - 2, 0, 3)].rgb;
            let side = in_rect(x, y, 0.9, 1.45, 0.75, 2.55) || in_rect(x, y, 2.55, 3.1, 0.75, 2.55);
            var kind = upper_window(x, y);
            if cell == 2 {
                if shuttered && kind != 0 {
                    // Persiennes fermées, avec la fente centrale.
                    let seam = select(1.0, 0.55, abs(x - 2.0) < 0.02);
                    base = vec4<f32>(shutter * slats(y) * seam, base.a);
                    kind = 0;
                } else if kind == 1 {
                    base = vec4<f32>(s2l(FRAME) * tint, base.a);
                } else if kind == 2 {
                    base = vec4<f32>(s2l(GLASS) * tint, base.a);
                }
            } else if side {
                base = select(
                    vec4<f32>(stone_at(x, y) * tint, base.a),
                    vec4<f32>(shutter * slats(y), base.a),
                    shuttered,
                );
            }
            if kind == 2 {
                glass = 1.0;
                cell_x = x;
                cell_y = y;
                win = vec2<f32>((x - 1.53) / 0.94, (y - 0.75) / 1.72);
            }
            stone_part = select(0.0, 1.0, kind == 0 && !(side && shuttered));
        } else if v < 0.5 {
            let y = 3.0 * (1.0 - 2.0 * v);
            let texel = pbr_input.material.base_color.rgb / max(tint, vec3<f32>(0.01));
            stone_part = smoothstep(0.42, 0.55, dot(texel, vec3<f32>(0.3, 0.6, 0.1)));
            if grand {
                // Rez-de-chaussée à refends : joints horizontaux larges et creux, tous les 50 cm.
                let s = ashlar(wall, tint * 0.97, pixel, 0.5, 0.014);
                base = vec4<f32>(mix(base.rgb, s.colour, stone_part), base.a);
                let relief = s.tilt * stone_part * (1.0 - smoothstep(0.03, 0.12, pixel));
                pbr_input.N = normalize(n + vec3<f32>(0.0, relief.y, 0.0));
            }
            // Vitrine (et porte vitrée de la cellule 3, qu'on laisse à l'atlas).
            let door = cell == 3 && x > 1.52 && x < 2.48;
            if (cell == 1 || cell == 3) && in_rect(x, y, 0.45, 3.55, 0.35, 2.35) && !door {
                glass = 1.0;
                shop = true;
                cell_x = x;
                cell_y = y;
                win = vec2<f32>((x - 0.45) / 3.1, (y - 0.35) / 2.0);
                key = vec3<f32>(floor(ux) % 1024.0, floor(ux / 1024.0), 3.0);
            }
        }
        if !grand {
            let centre = in.world_position.xyz - tangent * (cell_x - 2.0);
            key = vec3<f32>(round(centre.x), round((in.world_position.y - cell_y) / 3.0), round(centre.z));
        }
        pbr_input.material.base_color = base;
    }

    // Matière de la pierre : grain, coulures sous les bandeaux, salissure au pied du mur.
    if vertical {
        let near = 1.0 - smoothstep(select(12.0, 30.0, scanned), select(45.0, 120.0, scanned), dist);
        let bump = (grain.rg * 2.0 - 1.0) * select(0.45, 0.6, scanned) * near * stone_part;
        pbr_input.N = normalize(pbr_input.N + tangent * bump.x + vec3<f32>(0.0, bump.y, 0.0));
        let streak = smooth_noise(vec2<f32>(wall.x * 2.6, wall.y * 0.22)) * smooth_noise(vec2<f32>(wall.x * 0.31, wall.y * 0.13 + 9.0));
        let patches = smooth_noise(wall * 0.17 + 40.0);
        let foot = smoothstep(1.4, 0.0, wall.y);
        var dirt = 1.0 + (grain.a - 0.5) * select(0.5, 0.65, scanned) * near;
        if scanned {
            dirt *= 1.0 + (patina.a - 0.5) * 0.6;
            // Pierre poreuse : la rugosité suit la texture, un peu plus lisse où l'eau a coulé.
            let r = mix(0.72, 1.0, grain.b) * (1.0 - 0.12 * streak);
            pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, r, stone_part * near);
        }
        dirt *= 1.0 - 0.34 * streak - 0.10 * patches;
        dirt *= 1.0 - 0.30 * foot * (0.5 + 0.5 * smooth_noise(wall * vec2<f32>(1.7, 2.9)));
        let c = pbr_input.material.base_color.rgb;
        let soiled = c * dirt * mix(vec3<f32>(1.0), vec3<f32>(0.97, 0.98, 1.0), streak);
        pbr_input.material.base_color = vec4<f32>(mix(c, soiled, stone_part), pbr_input.material.base_color.a);
        // La rue étroite cache une partie du ciel : moins de lumière ambiante au pied des murs (sans
        // lumière précalculée, qui le sait déjà).
        if baked.min.w < 0.5 {
            pbr_input.diffuse_occlusion *= mix(0.66, 1.0, smoothstep(0.0, 9.0, wall.y));
        }
    }
    pbr_input.diffuse_occlusion *= baked_light(sky_volume, sky_volume_sampler, baked, in.world_position.xyz, pbr_input.N);

    var interior = vec3<f32>(0.0);
    var fresnel = 0.0;
    if glass > 0.0 && facade.light.z > 0.5 && is_front && local.z > 0.02 {
        interior = room_colour(vec2<f32>(cell_x, cell_y), local, key, win, shop, dist);
        // Chaque vantail est posé un peu de travers : les reflets changent d'une vitre à l'autre.
        let leaf = floor(win.x * 2.0);
        let a = hash13(key + vec3<f32>(leaf, 4.0, 1.0)) - 0.5;
        let b = hash13(key + vec3<f32>(leaf, 9.0, 2.0)) - 0.5;
        let gn = normalize(n + tangent * a * 0.05 + vec3<f32>(0.0, b * 0.05, 0.0));
        let grazing = 1.0 - clamp(dot(-dir, gn), 0.0, 1.0);
        fresnel = 0.10 + 0.90 * pow(grazing, 5.0);
        interior = mix(interior, reflected(reflect(dir, gn)) * (1.0 - 0.35 * shade), fresnel);
        pbr_input.N = normalize(mix(pbr_input.N, gn, glass));
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.07, glass);
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * (1.0 - glass), pbr_input.material.base_color.a);
    } else {
        glass = 0.0;
    }

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    // Le verre garde l'éclat du soleil (`out.color`) et laisse voir la pièce ou le reflet.
    out.color = vec4<f32>(out.color.rgb + interior * glass, out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
