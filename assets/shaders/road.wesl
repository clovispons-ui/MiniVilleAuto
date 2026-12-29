// Sols (P84) : chaussée, trottoirs, places, herbe et bordures. Le matériau standard de Bevy, plus une
// texture projetée en mètres du monde (couleur, relief, rugosité), des taches à grande échelle qui
// cassent la répétition, et l'eau de pluie avec ses flaques (P63).
// Le masque de flaques est le même que `puddle_amount` dans `crates/game/src/map/puddles.rs` :
// toute modification ici doit être refaite là-bas (un test Rust vérifie les valeurs de référence).
// Base : exemple `extended_material` de Bevy 0.20.1 (MIT / Apache-2.0).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::{view, globals},
    pbr_ambient::ambient_light,
};
import super::light::{Baked, baked_light};

struct Road {
    // x = humidité du sol (0 sec, 1 détrempé), y = flaques (0 ou 1), z = force du relief,
    // w = force des taches à grande échelle.
    wet: vec4<f32>,
    // rgb = ciel à l'horizon (reflets du sol mouillé), w = côté d'une répétition de texture (m).
    sky_low: vec4<f32>,
    // rgb = ciel au zénith, w = 1 si l'image du miroir montre la chaussée (Cinéma, sol mouillé).
    sky_high: vec4<f32>,
    // x = 1 : deux prises décalées de la texture, choisies par un bruit large (plus de répétition).
    look: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> road: Road;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var colour_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var colour_sampler: sampler;
// R, V = relief (normale OpenGL), B = rugosité, A = couleur en gris.
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var relief_texture: texture_2d<f32>;
// Reflet de la rue vu par la caméra miroir (`crates/game/src/map/mirror.rs`).
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var mirror_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var mirror_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> baked: Baked;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var sky_volume: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var sky_volume_sampler: sampler;

// Distance (m) à laquelle on suppose les objets reflétés, et flou du bitume mouillé sans flaque.
const REFLECT_AT: f32 = 9.0;
const WET_BLUR: f32 = 0.16;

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

// Gravillon : une pierre claire ou sombre par cellule de `size` mètres, qui s'efface dès qu'un pixel
// (`px` mètres au sol) ne peut plus la montrer. Rend un écart de couleur entre -1 et 1.
fn gravel(at: vec2<f32>, size: f32, px: f32) -> f32 {
    let q = at / size;
    let cell = floor(q);
    let salt = hash12(cell + vec2<f32>(3.7, 9.1));
    let middle = vec2<f32>(0.5) + (vec2<f32>(salt, hash12(cell + vec2<f32>(17.3, 1.9))) - 0.5) * 0.5;
    let stone = 1.0 - smoothstep(0.28, 0.56, distance(q - cell, middle));
    let tone = mix(-0.45, (hash12(cell) - 0.4) * 1.9, stone);
    return tone * (1.0 - smoothstep(0.3, 0.95, px / size));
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

    let world = in.world_position.xyz;
    let flat_ground = in.world_normal.y > 0.5;
    // Bordures (faces verticales) : la texture court le long du mur.
    let at = select(vec2<f32>(world.x + world.z, world.y), world.xz, flat_ground);
    let uv = at / road.sky_low.w;
    var texel = textureSample(colour_texture, colour_sampler, uv);
    var relief = textureSample(relief_texture, colour_sampler, uv);
    if road.look.x > 0.5 {
        // Chaque palier d'un bruit large lit la texture ailleurs ; entre deux paliers, on fond l'un
        // dans l'autre (d'après la « texture repetition » d'Inigo Quilez). Les dérivées viennent de
        // `uv`, sinon le changement de palier se verrait comme un trait flou.
        let dx = dpdx(uv);
        let dy = dpdy(uv);
        let level = value_noise(at / 4.7 + vec2<f32>(5.0, 2.0)) * 8.0;
        let near = floor(level);
        let shift_a = sin(vec2<f32>(3.0, 7.0) * near);
        let shift_b = sin(vec2<f32>(3.0, 7.0) * (near + 1.0));
        let colour_a = textureSampleGrad(colour_texture, colour_sampler, uv + shift_a, dx, dy);
        let colour_b = textureSampleGrad(colour_texture, colour_sampler, uv + shift_b, dx, dy);
        let gap = dot(colour_a.rgb - colour_b.rgb, vec3<f32>(1.0));
        let blend = smoothstep(0.2, 0.8, fract(level) - 0.1 * gap);
        texel = mix(colour_a, colour_b, blend);
        relief = mix(
            textureSampleGrad(relief_texture, colour_sampler, uv + shift_a, dx, dy),
            textureSampleGrad(relief_texture, colour_sampler, uv + shift_b, dx, dy),
            blend,
        );
    }
    let to_eye = world - view.world_position.xyz;
    let dist = length(to_eye);
    let dir = to_eye / dist;

    // Taches larges (usure, rapiéçages, poussière) : la répétition de la texture ne se voit plus.
    let large = value_noise(at / 11.0) * 0.6 + value_noise(at / 3.3 + vec2<f32>(7.7, 3.1)) * 0.4;
    let stain = 1.0 + (large - 0.5) * road.wet.w;
    var colour = pbr_input.material.base_color.rgb * texel.rgb * stain;
    if road.look.x > 0.5 {
        let px = max(length(dpdx(at)), length(dpdy(at)));
        colour *= 1.0 + 0.42 * gravel(at, 0.012, px) + 0.20 * gravel(at + 0.7, 0.037, px);
    }

    // Relief : la texture est à plat, x vers l'est et le haut de l'image vers le nord. Il s'efface
    // au loin, où il ne ferait que scintiller.
    let p = puddle_amount(world.xz, road.wet.x) * road.wet.y;
    if flat_ground {
        let strength = road.wet.z * (1.0 - smoothstep(14.0, 55.0, dist)) * (1.0 - p);
        let t = (relief.rg * 2.0 - 1.0) * strength;
        pbr_input.N = normalize(vec3<f32>(t.x, 1.0, -t.y));
    }

    // Pluie : sol plus sombre et plus lisse ; flaque : presque un miroir.
    let wet = road.wet.x;
    colour *= (1.0 - 0.55 * wet) * (1.0 - 0.45 * p);
    var rough = mix(relief.b, 1.0, 0.25) * mix(1.0, 0.42, wet);
    rough = mix(rough, 0.04, p);
    pbr_input.material.base_color = vec4<f32>(colour, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = rough;
    pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(1.0), p);
    pbr_input.diffuse_occlusion *= baked_light(sky_volume, sky_volume_sampler, baked, world, pbr_input.N);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    // Reflet du ciel et des façades sur le sol mouillé (pas de carte d'environnement ici).
    let shine = max(p, 0.35 * wet);
    if shine > 0.01 {
        // L'ambiante de Bevy a déjà son reflet, uniforme : le sol mouillé pâlirait. On le retire (la
        // différence avec un spéculaire nul), le ciel et la rue le remplacent. Les lampes restent.
        let v = pbr_input.V;
        let n_v = max(dot(pbr_input.N, v), 0.0001);
        let f0 = 0.16 * pbr_input.material.reflectance * pbr_input.material.reflectance;
        let uniform_shine = ambient_light(in.world_position, pbr_input.N, v, n_v, vec3<f32>(0.0), f0, rough, pbr_input.diffuse_occlusion)
            - ambient_light(in.world_position, pbr_input.N, v, n_v, vec3<f32>(0.0), vec3<f32>(0.0), rough, pbr_input.diffuse_occlusion);
        out.color = vec4<f32>(max(out.color.rgb - uniform_shine * view.exposure * smoothstep(0.01, 0.3, shine), vec3<f32>(0.0)), out.color.a);
        let r = reflect(dir, pbr_input.N);
        let sky = mix(road.sky_low.rgb, road.sky_high.rgb, 1.0 - exp(-3.2 * max(r.y, 0.0)));
        let street = road.sky_low.rgb * vec3<f32>(0.42, 0.38, 0.32);
        var seen = mix(street, sky, smoothstep(0.12, 0.5, r.y));
        if road.sky_high.w > 0.5 && flat_ground {
            // Vrai reflet. Le grain du bitume disperse les rayons, surtout en hauteur : une prise
            // tirée au sort par pixel et par image, que l'anti-crénelage temporel lisse.
            let salt = f32(globals.frame_count % 64u) * 5.588;
            let blur = WET_BLUR * (1.0 - p);
            let jolt = vec2<f32>(hash12(in.position.xy + salt), hash12(in.position.yx + salt + 31.7)) - 0.5;
            var q = r;
            q.y = max(q.y * (1.0 + jolt.x * blur * 5.0) + jolt.x * blur, 0.01);
            q.x += jolt.y * blur * 0.35;
            q.z -= jolt.y * blur * 0.35;
            let reach = REFLECT_AT + dist * 0.5;
            let clip = view.clip_from_world * vec4<f32>(world.x + q.x * reach, world.y - q.y * reach, world.z + q.z * reach, 1.0);
            let at_screen = clip.xy / max(clip.w, 0.001) * vec2<f32>(0.5, -0.5) + 0.5;
            let edge = max(abs(at_screen.x - 0.5), abs(at_screen.y - 0.5));
            let image = textureSampleLevel(mirror_texture, mirror_sampler, clamp(at_screen, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb;
            seen = mix(image, seen, smoothstep(0.5, 0.58, edge));
        }
        let f = 0.03 + 0.97 * pow(1.0 - clamp(dot(-dir, pbr_input.N), 0.0, 1.0), 5.0);
        out.color = vec4<f32>(mix(out.color.rgb, seen, f * shine), out.color.a);
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
