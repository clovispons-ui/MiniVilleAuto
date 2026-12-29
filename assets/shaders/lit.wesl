// Matériau standard de Bevy, plus la lumière indirecte de la ville (`light.wesl`) : décor, arbres,
// toits, monuments et personnages, hors qualité Cinéma où `fine.wesl` prend le relais.
// Base : exemple `extended_material` de Bevy 0.20.1 (MIT / Apache-2.0).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};
import super::light::{Baked, baked_light};
import super::haze::through_haze;

@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> baked: Baked;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var sky_volume: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var sky_volume_sampler: sampler;
// Brume au pied des monuments et des collines (`haze.wesl`) ; w = 1 : sans la lumière de la ville.
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var<uniform> haze: vec4<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    if haze.w < 0.5 {
        pbr_input.diffuse_occlusion *= baked_light(sky_volume, sky_volume_sampler, baked, in.world_position.xyz, pbr_input.N);
    }
    var out: FragmentOutput;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color; // collines de l'horizon
    }
    pbr_input.world_position = through_haze(pbr_input.world_position, haze);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
