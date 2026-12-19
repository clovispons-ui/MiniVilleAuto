// Chaussée mouillée (P63) : le matériau standard de Bevy, plus des flaques.
// Le masque de flaques est le même que `puddle_amount` dans `crates/game/src/map/puddles.rs` :
// toute modification ici doit être refaite là-bas (un test Rust vérifie les valeurs de référence).
// Base : exemple `extended_material` de Bevy 0.20.1 (MIT / Apache-2.0).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct Road {
    // x = humidité du sol (0 sec, 1 détrempé). Les trois autres valeurs complètent les 16 octets.
    wet: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> road: Road;

// Bruit blanc pseudo-aléatoire entre 0 et 1 (hash de Dave Hoskins).
fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

// Bruit de valeur : hash aux coins de la cellule, interpolation lissée.
fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn puddle_amount(xz: vec2<f32>, wet: f32) -> f32 {
    let n = 0.62 * value_noise(xz / 7.0) + 0.38 * value_noise(xz / 2.7 + vec2<f32>(31.4, 17.9));
    let threshold = 0.80 - 0.22 * wet;
    return smoothstep(threshold, threshold + 0.06, n) * smoothstep(0.05, 0.3, wet);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

    // Flaque : plus sombre, presque un miroir (rugosité très basse, réflectance forte).
    let p = puddle_amount(in.world_position.xz, road.wet.x);
    pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * (1.0 - 0.45 * p), pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.04, p);
    pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(1.0), p);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
