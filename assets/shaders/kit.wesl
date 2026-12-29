// Pièces de façade modélisées dans Blender (voir `crates/game/src/map/kit.rs`) : pierre, fonte et
// dorure dans un seul matériau.
//  - couleur de sommet : blanc = pierre, à teinter ; sinon la couleur du métal ;
//  - alpha de sommet : occlusion ambiante des creux, cuite par Cycles ;
//  - `MeshTag` : teinte sRGB de la pierre de l'immeuble (24 bits).
// Base : exemple `extended_material` de Bevy 0.20.1 (MIT / Apache-2.0).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_functions::get_tag,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::view,
};
import super::light::{Baked, baked_light};

@group(constants::MATERIAL_BIND_GROUP) @binding(101) var stone_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var stone_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> baked: Baked;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var sky_volume: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var sky_volume_sampler: sampler;

// Côté d'une répétition du grain (m), comme sur les murs.
const TILE: f32 = 2.4;
// Lumière qui reste au fond d'un creux : l'occlusion cuite ignore la lumière renvoyée.
const CREASE: f32 = 0.30;
// Suie dans les creux et poussière sur le dessus des moulures.
const SOOT: f32 = 0.30;
const DUST: f32 = 0.22;

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let paint = in.color.rgb;
    let ao = in.color.a;
    let stone = step(0.9, min(paint.r, min(paint.g, paint.b)));
    let gilt = (1.0 - stone) * step(0.1, paint.r);

    let tag = get_tag(in.instance_index);
    let tint = to_linear(vec3<f32>(f32(tag & 255u), f32((tag >> 8u) & 255u), f32((tag >> 16u) & 255u)) / 255.0);
    var colour = mix(paint, tint, stone);
    var rough = mix(mix(0.42, 0.30, gilt), 0.88, stone);

    // Grain de la pierre, projeté selon la face la plus proche (mur, dessus ou côté).
    let p = in.world_position.xyz;
    let n = pbr_input.N;
    let a = abs(n);
    var uv = p.xy;
    if a.y > max(a.x, a.z) {
        uv = p.xz;
    } else if a.x > a.z {
        uv = p.zy;
    }
    let near = 1.0 - smoothstep(10.0, 45.0, distance(p, view.world_position.xyz));
    let grain = textureSample(stone_texture, stone_sampler, uv / TILE);
    let weather = mix(1.0 - SOOT, 1.0, smoothstep(0.0, 0.7, ao)) * (1.0 - DUST * smoothstep(0.5, 0.95, n.y));
    colour *= mix(1.0, (1.0 + (grain.a - 0.5) * 0.5 * near) * weather, stone);

    pbr_input.material.base_color = vec4<f32>(colour, 1.0);
    pbr_input.material.perceptual_roughness = rough;
    pbr_input.material.metallic = 0.7 * gilt;
    pbr_input.diffuse_occlusion *= mix(CREASE, 1.0, ao);
    pbr_input.diffuse_occlusion *= baked_light(sky_volume, sky_volume_sampler, baked, p, n);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
