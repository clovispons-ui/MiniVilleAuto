// Façades (P65) : le matériau standard de Bevy, plus
//  - des fenêtres « en profondeur » (interior mapping) : chaque vitre est une fenêtre sur une pièce
//    de 4 m de large, tirée au sort : papier peint, plafonnier, rideaux, télé qui clignote ;
//  - des volets dessinés ici (couleur choisie par bâtiment) ou absents.
// Les rectangles (fenêtre, volets, vitrines) sont ceux de l'atlas de `crates/game/src/map/facade.rs`
// (cellule de 4 m × 3 m) : toute modification de l'atlas doit être refaite ici.
// Le choix de volets du bâtiment arrive dans l'alpha de la couleur de sommet : `1 - L / 8`,
// L = 0 pas une façade, 1 sans volets, 2 à 5 volets de couleur d'indice L - 2.
// Base : exemple `extended_material` de Bevy 0.20.1 (MIT / Apache-2.0).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::{view, globals},
};

struct Facade {
    // x = lampes allumées (0 à 1), y = lumière du jour (0 à 1), z = fenêtres en profondeur (0 ou 1),
    // w = part maximale de pièces allumées.
    light: vec4<f32>,
    // x = part de télés parmi les pièces allumées, y = part de rideaux, z = nombre de couleurs de
    // pièces, w = nombre de couleurs de volets.
    shares: vec4<f32>,
    shutters: array<vec4<f32>, 4>,
    rooms: array<vec4<f32>, 6>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> facade: Facade;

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

    let depth = select(3.0 + 2.5 * r4, 4.0 + 3.0 * r4, shop);
    let night_on = facade.light.x;
    let day = facade.light.y;
    let lit = r1 < night_on * facade.light.w;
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
    var light = vec3<f32>(0.01);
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
    light += day * vec3<f32>(0.95, 0.98, 1.0) * 0.30 / (1.0 + 0.25 * h.z * h.z);
    var col = albedo * light + emit;

    // Rideaux : tirés (toute la vitre) ou ouverts (deux bandes sur les côtés), tissu plissé.
    if curtains {
        let cloth = s2l(facade.rooms[(idx + 2) % n_rooms].rgb) * (0.85 + 0.15 * sin(win.x * 60.0));
        var glow = vec3<f32>(0.02) + day * 0.22;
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

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

    let level = i32(round((1.0 - in.color.a) * 8.0));
    var glass = false;
    var cell_x = 0.0;
    var cell_y = 0.0;
    var win = vec2<f32>(0.0);
    var shop = false;
    if level > 0 && abs(in.world_normal.y) < 0.2 {
        let ux = in.uv.x * 4.0;
        let cell = i32(floor(ux)) & 3;
        let x = fract(ux) * 4.0;
        let v = in.uv.y;
        let tint = in.color.rgb;
        var base = pbr_input.material.base_color;
        if v >= 0.5 && v < 0.985 {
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
                glass = true;
                cell_x = x;
                cell_y = y;
                win = vec2<f32>((x - 1.53) / 0.94, (y - 0.75) / 1.72);
            }
        } else if v < 0.5 && (cell == 1 || cell == 3) {
            // Rez-de-chaussée : vitrine (et porte vitrée de la cellule 3, qu'on laisse à l'atlas).
            let y = 3.0 * (1.0 - 2.0 * v);
            let door = cell == 3 && x > 1.52 && x < 2.48;
            if in_rect(x, y, 0.45, 3.55, 0.35, 2.35) && !door {
                glass = true;
                shop = true;
                cell_x = x;
                cell_y = y;
                win = vec2<f32>((x - 0.45) / 3.1, (y - 0.35) / 2.0);
            }
        }
        pbr_input.material.base_color = base;
    }

    var interior = vec3<f32>(0.0);
    if glass && facade.light.z > 0.5 && is_front {
        let n = normalize(in.world_normal);
        // Tangente : le sens des u croissants, soit « la droite de celui qui regarde le mur ».
        let tangent = vec3<f32>(n.z, 0.0, -n.x);
        let eye = view.world_position.xyz;
        let dir = normalize(in.world_position.xyz - eye);
        let local = vec3<f32>(dot(dir, tangent), dir.y, dot(dir, -n));
        if local.z > 0.02 {
            let centre = in.world_position.xyz - tangent * (cell_x - 2.0);
            let floor_y = in.world_position.y - cell_y;
            let key = vec3<f32>(round(centre.x), round(floor_y / 3.0), round(centre.z));
            let dist = length(in.world_position.xyz - eye);
            interior = room_colour(vec2<f32>(cell_x, cell_y), local, key, win, shop, dist);
        } else {
            glass = false;
        }
    } else {
        glass = false;
    }

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    if glass {
        out.color = vec4<f32>(mix(out.color.rgb, interior, 0.92), out.color.a);
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
