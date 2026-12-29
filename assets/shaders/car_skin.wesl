// Carrosserie et vitres des voitures (P86) : le matériau standard de Bevy, plus
//  - les reflets du ciel et de la rue (le jeu n'a pas de carte d'environnement par défaut : sur
//    l'Iris Xe, elle fait planter le pilote avec le rendu HDR, voir `world/env.rs`) : ciel en haut,
//    rue et façades sombres en bas, dosés par Fresnel, comme les vitres des façades ;
//  - des salissures : poussière et boue grise montent du bas de caisse (le sol est plat à y = 0,
//    donc la hauteur du point suffit, et la salissure ne glisse pas quand la voiture roule), un
//    voile de poussière sur le capot et le toit des voitures sales ;
//  - la pluie : vernis plus lisse, salissure plus sombre.
//  - la teinte des voitures importées : un seul matériau par modèle, la couleur et la salissure de
//    chaque voiture sont dans son `MeshTag` (voir `vehicle/imported.rs`). L'alpha de la texture
//    marque la peinture, où la couleur n'est qu'un ombrage gris.
// Base : exemple `extended_material` de Bevy 0.20.1 (MIT / Apache-2.0).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_functions::get_tag,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};
import super::light::{Baked, baked_light};

struct Skin {
    // Ciel reflété : horizon et zénith (rgb linéaire). sky_low.w = 1 : voiture importée.
    sky_low: vec4<f32>,
    sky_high: vec4<f32>,
    // x = salissure (0 à 1), y = humidité (0 à 1), z = vitre (0 ou 1), w = force des reflets.
    look: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> skin: Skin;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> baked: Baked;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var sky_volume: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var sky_volume_sampler: sampler;

// Boue et poussière sèches (linéaire).
const GRIME: vec3<f32> = vec3<f32>(0.075, 0.066, 0.052);
const DUST: vec3<f32> = vec3<f32>(0.30, 0.27, 0.22);

// Salissure des trois niveaux (`DIRT_LEVELS` de `skin.rs`) et métal d'une peinture métallisée.
const DIRT: vec3<f32> = vec3<f32>(0.06, 0.38, 0.8);
const METALLIC_PAINT: f32 = 0.35;

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

// Ce que reflète la carrosserie dans la direction `r` : le ciel en haut, la rue en bas.
fn reflected(r: vec3<f32>) -> vec3<f32> {
    let sky = mix(skin.sky_low.rgb, skin.sky_high.rgb, 1.0 - exp(-3.2 * max(r.y, 0.0)));
    let street = skin.sky_low.rgb * vec3<f32>(0.30, 0.28, 0.25);
    return mix(street, sky, smoothstep(-0.08, 0.22, r.y));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var filth = skin.look.x;
    if skin.sky_low.w > 0.5 {
        let tag = get_tag(in.instance_index);
        let rgb = vec3<f32>(f32(tag & 255u), f32((tag >> 8u) & 255u), f32((tag >> 16u) & 255u)) / 255.0;
        let paint = pbr_input.material.base_color.a;
        let tint = mix(vec3<f32>(1.0), to_linear(rgb), paint);
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * tint, 1.0);
        pbr_input.material.metallic = mix(
            pbr_input.material.metallic,
            METALLIC_PAINT * f32((tag >> 26u) & 1u),
            paint,
        );
        // Le vernis ne couvre que la peinture : ni plastique, ni pneu, ni habitacle.
        pbr_input.material.clearcoat = pbr_input.material.clearcoat * paint;
        filth = DIRT[min((tag >> 24u) & 3u, 2u)];
    }
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    let n = pbr_input.N;
    let v = pbr_input.V;
    let glass = skin.look.z > 0.5;
    let wet = skin.look.y;
    let height = in.world_position.y;

    // Salissure : bas de caisse (plus sur les faces de côté et vers le bas), voile sur le dessus.
    let low = 1.0 - smoothstep(0.12, 0.75, height);
    let side = 1.0 - 0.6 * max(n.y, 0.0);
    var grime = filth * low * side;
    var dust = filth * 0.45 * smoothstep(0.55, 0.95, n.y);
    if glass {
        // Vitres : seulement le voile, plus léger (les essuie-glaces passent).
        grime = 0.0;
        dust = dust * 0.5;
    }
    let dirt = clamp(grime + dust, 0.0, 1.0);
    let muck = mix(DUST, GRIME, clamp(grime / max(dirt, 1e-3), 0.0, 1.0)) * (1.0 - 0.45 * wet);
    let base = pbr_input.material.base_color;
    pbr_input.material.base_color = vec4<f32>(mix(base.rgb, muck, dirt * 0.85), max(base.a, dirt * 0.6));
    pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.9, dirt);
    pbr_input.material.clearcoat = pbr_input.material.clearcoat * (1.0 - dirt);
    pbr_input.material.metallic = pbr_input.material.metallic * (1.0 - dirt);

    pbr_input.diffuse_occlusion *= baked_light(sky_volume, sky_volume_sampler, baked, in.world_position.xyz, n);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);

    // Reflet du ciel : Fresnel de Schlick sur le vernis (ou le verre), éteint par la salissure.
    let ndv = clamp(dot(n, v), 0.0, 1.0);
    let f0 = select(0.04, 0.05, glass);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - ndv, 5.0);
    let gloss = (1.0 - dirt) * skin.look.w * (1.0 + 0.5 * wet);
    let mirror = reflected(reflect(-v, n)) * fresnel * gloss;
    out.color = vec4<f32>(out.color.rgb + mirror, min(out.color.a + fresnel * gloss * 0.5, 1.0));
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
