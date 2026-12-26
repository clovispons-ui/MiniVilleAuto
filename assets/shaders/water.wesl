// Eau (qualité Cinéma) : la rivière et les bassins des fontaines.
//  - vagues : trois tailles de rides qui avancent, seulement dans la normale (la surface reste
//    plate, comme pour les bateaux) ;
//  - reflet miroir : l'image de la caméra miroir (`crates/game/src/map/mirror.rs`), déformée par les
//    vagues ; sans elle, un ciel et une rue calculés ;
//  - Fresnel : on voit l'eau sous ses pieds, et le reflet au loin ;
//  - éclat du soleil sur les vagues ;
//  - bassins : le fond de pierre et ses caustiques, vus à travers l'eau.
// `noised` et `caustics` sont copiés dans `fine.wesl` : garder les deux pareils.
// Base : exemples `extended_material` et `mirror` de Bevy 0.20.1 (MIT / Apache-2.0).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::{view, lights, globals},
    shadows::fetch_directional_shadow,
};

struct Water {
    // rgb = ciel à l'horizon, w = 1 si l'image du miroir montre cette eau.
    sky_low: vec4<f32>,
    // rgb = ciel au zénith, w = hauteur des vagues.
    sky_high: vec4<f32>,
    // rgb = couleur de l'eau, w = profondeur (m).
    body: vec4<f32>,
    // rgb = couleur du fond, w = 1 si on voit le fond.
    bottom: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> water: Water;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var mirror_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var mirror_sampler: sampler;

const PI: f32 = 3.14159265;
// Distance (m) à laquelle on suppose les objets reflétés : règle l'ampleur de la déformation.
const REFLECT_AT: f32 = 22.0;
// Reflet de l'eau vue de face (indice 1,33).
const WATER_F0: f32 = 0.02;

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

// Bruit de valeur et sa pente : (d/dx, d/dy, valeur de 0 à 1).
fn noised(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p);
    let f = p - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    let k = a - b - c + d;
    return vec3<f32>(
        du * (vec2<f32>(b - a, c - a) + k * u.yx),
        a + (b - a) * u.x + (c - a) * u.y + k * u.x * u.y,
    );
}

// Caustiques : le réseau de fines lignes claires que dessine la lumière à travers des vagues. Deux
// bruits qui glissent en sens contraire ; la lumière se concentre là où leurs crêtes se croisent.
// Moyenne proche de 1.
fn caustics(p: vec2<f32>, t: f32) -> f32 {
    let bend = noised(p * 0.9 + vec2<f32>(t * 0.21, -t * 0.17));
    let q = p + bend.xy * 0.22;
    let a = 1.0 - abs(noised(q * 1.7 + vec2<f32>(t * 0.33, t * 0.21)).z * 2.0 - 1.0);
    let b = 1.0 - abs(noised(q * 2.3 + vec2<f32>(-t * 0.27, t * 0.31) + 17.0).z * 2.0 - 1.0);
    let line = a * b;
    return 0.35 + 3.2 * line * line * line * line;
}

// Pente d'une houle de longueur `size` (m) et de creux `height` (m), qui avance selon `flow` (m/s).
// Elle s'efface quand un pixel couvre plus d'une ride, sinon elle scintillerait.
fn swell(p: vec2<f32>, size: f32, height: f32, flow: vec2<f32>, footprint: f32) -> vec2<f32> {
    let n = noised((p - flow * globals.time) / size);
    return n.xy * (height / size) * (1.0 - smoothstep(size * 0.2, size * 0.8, footprint));
}

// Ciel et berges, quand l'image du miroir ne peut pas répondre.
fn sky_and_banks(r: vec3<f32>) -> vec3<f32> {
    let sky = mix(water.sky_low.rgb, water.sky_high.rgb, 1.0 - exp(-3.2 * max(r.y, 0.0)));
    let banks = water.sky_low.rgb * vec3<f32>(0.34, 0.32, 0.28);
    return mix(banks, sky, smoothstep(0.05, 0.28, r.y));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    let p = in.world_position.xyz;
    let v = pbr_input.V;
    let dist = length(view.world_position.xyz - p);

    // Vagues.
    let footprint = dist * 0.0012 / max(v.y, 0.03);
    let h = water.sky_high.w;
    var slope = vec2<f32>(0.0);
    if water.bottom.w < 0.5 {
        slope += swell(p.xz, 7.0, 0.075, vec2<f32>(0.7, 0.25), footprint);
        slope += swell(p.zx + 40.0, 2.4, 0.026, vec2<f32>(-0.45, 0.5), footprint);
    }
    slope += swell(p.xz + 90.0, 0.85, 0.009, vec2<f32>(0.35, -0.3), footprint);
    slope += swell(p.zx + 11.0, 0.31, 0.0026, vec2<f32>(-0.16, -0.2), footprint);
    slope *= h;
    let n = normalize(vec3<f32>(-slope.x, 1.0, -slope.y));
    let n_v = max(dot(n, v), 0.02);
    let fresnel = WATER_F0 + (1.0 - WATER_F0) * pow(1.0 - n_v, 5.0);

    // Couleur propre de l'eau, éclairée et ombrée par le matériau standard ; un peu plus claire sur
    // les crêtes, où la lumière traverse la vague.
    pbr_input.N = n;
    let crest = clamp(length(slope) * 6.0, 0.0, 1.0);
    pbr_input.material.base_color = vec4<f32>(water.body.rgb * (0.85 + 0.6 * crest), 1.0);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);

    // Soleil (ou lune) à cet endroit, et son ombre.
    let l = lights.directional_lights[0].direction_to_light;
    var sun = vec3<f32>(0.0);
    if lights.n_directional_lights > 0u {
        let row = vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z);
        let shade = fetch_directional_shadow(0u, in.world_position, vec3<f32>(0.0, 1.0, 0.0), dot(row, in.world_position), in.position.xy);
        sun = lights.directional_lights[0].color.rgb * view.exposure * shade;
    }

    // Bassin : le regard se plie dans l'eau, touche le fond, et l'eau absorbe un peu de rouge.
    if water.bottom.w > 0.5 {
        let down = refract(-v, n, 0.75);
        let path = water.body.w / max(-down.y, 0.25);
        let at = p.xz + down.xz * path;
        let slab = fract(at / 0.9);
        let joint = min(min(slab.x, 1.0 - slab.x), min(slab.y, 1.0 - slab.y));
        let stone = water.bottom.rgb * (0.75 + 0.4 * noised(at * 3.1).z) * mix(0.6, 1.0, smoothstep(0.01, 0.035, joint));
        let light = sun * max(l.y, 0.0) / PI * caustics(at * 1.6, globals.time)
            + lights.ambient_color.rgb * view.exposure * 0.8;
        let clear = exp(-path * vec3<f32>(1.1, 0.45, 0.35));
        out.color = vec4<f32>(mix(out.color.rgb, stone * light, clear), 1.0);
    }

    // Reflet. Le point vu dans la direction réfléchie, à `REFLECT_AT` m, est replié sous l'eau puis
    // projeté à l'écran : sans vague, il tombe sur ce pixel même.
    var r = reflect(-v, n);
    r.y = max(r.y, 0.015);
    var seen = sky_and_banks(normalize(r));
    if water.sky_low.w > 0.5 {
        let reach = REFLECT_AT + dist * 0.35;
        let clip = view.clip_from_world * vec4<f32>(p.x + r.x * reach, p.y - r.y * reach, p.z + r.z * reach, 1.0);
        let uv = clip.xy / max(clip.w, 0.001) * vec2<f32>(0.5, -0.5) + 0.5;
        let edge = max(abs(uv.x - 0.5), abs(uv.y - 0.5));
        let image = textureSampleLevel(mirror_texture, mirror_sampler, clamp(uv, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb;
        seen = mix(image, seen, smoothstep(0.5, 0.58, edge));
    }
    var colour = mix(out.color.rgb, seen, fresnel);

    // Éclat du soleil (GGX) : les rides trop fines pour l'écran deviennent de la rugosité.
    let rough = mix(0.09, 0.22, smoothstep(0.05, 1.5, footprint));
    let half_way = normalize(l + v);
    let n_h = max(dot(n, half_way), 0.0);
    let a2 = rough * rough * rough * rough;
    let d = a2 / (PI * pow(n_h * n_h * (a2 - 1.0) + 1.0, 2.0));
    let f = WATER_F0 + (1.0 - WATER_F0) * pow(1.0 - max(dot(half_way, v), 0.0), 5.0);
    colour += sun * min(d * f * 0.11 / n_v, 16.0) * smoothstep(0.0, 0.04, l.y);

    out.color = main_pass_post_lighting_processing(pbr_input, vec4<f32>(colour, 1.0));
    return out;
}
