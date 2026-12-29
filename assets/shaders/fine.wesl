// Surfaces fines (qualité Cinéma) : le matériau standard de Bevy, plus un traitement par genre.
//  0 pierre (quais, ponts, monuments) : grain projeté sur les trois axes (relief, rugosité,
//    couleur), coulures et patine, et les reflets de l'eau qui dansent près de la rivière ;
//  1 métal (zinc des toits, bronze, fer) : oxydation, coulures, rugosité inégale ;
//  2 décor de rue : usure légère ; la toile des stores et des parasols laisse passer le soleil ;
//  3 personnages : peau où la lumière diffuse, tissu froissé et tramé, contre-jour ;
//  4 personnages importés : leurs textures donnent déjà plis et couleurs ; ici, grain de la peau
//    et du tissu vu de près, lumière dans la peau, contre-jour.
// La pluie (`look.w`) fonce et lisse la pierre et le métal.
// `noised` et `caustics` sont copiés de `water.wesl` : garder les deux pareils.
// Base : exemple `extended_material` de Bevy 0.20.1 (MIT / Apache-2.0).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::{view, lights, globals},
    shadows::fetch_directional_shadow,
};
import super::light::{Baked, baked_light};
import super::haze::through_haze;

struct Fine {
    // x = côté du grain (m), y = force du relief, z = force des taches, w = variation de rugosité.
    detail: vec4<f32>,
    // x = genre, y = hauteur de l'eau, z = force des caustiques, w = humidité.
    look: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> fine: Fine;
// R, V = relief (normale OpenGL), B = rugosité, A = couleur en gris. Genre 4 : R = peau.
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var grain_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var grain_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<uniform> baked: Baked;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var sky_volume: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var sky_volume_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var<uniform> haze: vec4<f32>;

const PI: f32 = 3.14159265;
// Lumière qui a traversé la peau (rougie par le sang), et sa force.
const FLESH: vec3<f32> = vec3<f32>(1.0, 0.30, 0.16);
const FLESH_GAIN: f32 = 0.75;
// Part du soleil qui traverse la toile, et force du contre-jour.
const CLOTH_THROUGH: f32 = 0.55;
const RIM_GAIN: f32 = 3.2;

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash13(p: vec3<f32>) -> f32 {
    var p3 = fract(p * 0.1031);
    p3 += dot(p3, p3.zyx + 31.32);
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

// Bruit de valeur en volume, de 0 à 1.
fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let e = vec2<f32>(0.0, 1.0);
    let low = mix(mix(hash13(i + e.xxx), hash13(i + e.yxx), u.x), mix(hash13(i + e.xyx), hash13(i + e.yyx), u.x), u.y);
    let high = mix(mix(hash13(i + e.xxy), hash13(i + e.yxy), u.x), mix(hash13(i + e.xyy), hash13(i + e.yyy), u.x), u.y);
    return mix(low, high, u.z);
}

// Caustiques : voir `water.wesl`.
fn caustics(p: vec2<f32>, t: f32) -> f32 {
    let bend = noised(p * 0.9 + vec2<f32>(t * 0.21, -t * 0.17));
    let q = p + bend.xy * 0.22;
    let a = 1.0 - abs(noised(q * 1.7 + vec2<f32>(t * 0.33, t * 0.21)).z * 2.0 - 1.0);
    let b = 1.0 - abs(noised(q * 2.3 + vec2<f32>(-t * 0.27, t * 0.31) + 17.0).z * 2.0 - 1.0);
    let line = a * b;
    return 0.35 + 3.2 * line * line * line * line;
}

// Part du soleil qui arrive au point `p` (0 à l'ombre, 1 en plein soleil).
fn sun_at(p: vec3<f32>, n: vec3<f32>, frag: vec2<f32>) -> f32 {
    let row = vec4<f32>(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z, view.view_from_world[3].z);
    let q = vec4<f32>(p, 1.0);
    return fetch_directional_shadow(0u, q, n, dot(row, q), frag);
}

// Relief d'une hauteur `h` (m) calculée par pixel, sans tangentes (Mikkelsen, « Bump Mapping
// Unparametrized Surfaces on the GPU »).
fn bumped(p: vec3<f32>, n: vec3<f32>, h: f32) -> vec3<f32> {
    let px = dpdx(p);
    let py = dpdy(p);
    let r1 = cross(py, n);
    let r2 = cross(n, px);
    let det = dot(px, r1);
    let slope = sign(det) * (dpdx(h) * r1 + dpdy(h) * r2);
    return normalize(abs(det) * n - slope + n * 1e-9);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    // L'alpha des sommets marque la toile (décor) ou la peau (personnages).
    @if(VERTEX_COLORS)
    var marked = 1.0 - smoothstep(0.6, 0.9, in.color.a);
    @else
    var marked = 0.0;
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    let kind = i32(fine.look.x + 0.5);
    let wet = fine.look.w;
    let p = in.world_position.xyz;
    let v = pbr_input.V;
    let face = pbr_input.N;
    let dist = length(view.world_position.xyz - p);
    var colour = pbr_input.material.base_color.rgb;
    var rough = pbr_input.material.perceptual_roughness;

    if kind <= 2 {
        // Grain projeté sur les trois axes du monde. Le relief s'efface au loin.
        var w = pow(abs(face), vec3<f32>(4.0));
        w = w / (w.x + w.y + w.z);
        let q = p / fine.detail.x;
        let gx = textureSample(grain_texture, grain_sampler, vec2<f32>(q.z, -q.y));
        let gy = textureSample(grain_texture, grain_sampler, q.xz);
        let gz = textureSample(grain_texture, grain_sampler, vec2<f32>(q.x, -q.y));
        let g = gx * w.x + gy * w.y + gz * w.z;
        let tx = gx.rg * 2.0 - 1.0;
        let ty = gy.rg * 2.0 - 1.0;
        let tz = gz.rg * 2.0 - 1.0;
        let push = vec3<f32>(0.0, tx.y, tx.x) * w.x + vec3<f32>(ty.x, 0.0, -ty.y) * w.y + vec3<f32>(tz.x, tz.y, 0.0) * w.z;
        let near = 1.0 - smoothstep(20.0, 90.0, dist);
        pbr_input.N = normalize(face + push * fine.detail.y * near);

        // Patine : grandes plages plus claires ou plus sombres ; coulures de pluie sur les murs.
        let wall = 1.0 - smoothstep(0.3, 0.7, abs(face.y));
        let patch_ = noise3(p * 0.21) * 0.6 + noise3(p * 0.9 + 7.0) * 0.4;
        // Bruit très étiré en hauteur : continu d'une facette à l'autre d'un objet rond.
        // Les axes tournés et le léger flottement cachent la grille du bruit.
        let s = vec2<f32>(p.x * 0.8 + p.z * 0.6, p.z * 0.8 - p.x * 0.6) + (noise3(p * 1.3) - 0.5) * 0.25;
        let streak = noise3(vec3<f32>(s.x * 3.1, p.y * 0.35, s.y * 3.1)) * 0.6 * (noise3(vec3<f32>(s.x * 9.0, p.y * 0.5, s.y * 9.0)) + 0.6) * noise3(vec3<f32>(s.x * 0.37, p.y * 0.3 + 9.0, s.y * 0.37)) * 1.8;
        var stain = 1.0 + (patch_ - 0.5) * fine.detail.z + (g.a - 0.5) * 0.35 * near;
        stain *= 1.0 - wall * fine.detail.z * 0.55 * smoothstep(0.15, 0.6, streak);
        colour *= clamp(stain, 0.35, 1.5);
        rough = clamp(rough + (g.b - 0.6) * fine.detail.w + (patch_ - 0.5) * fine.detail.w, 0.08, 1.0);
        // Zinc et bronze : des plages polies par la pluie à côté de plages oxydées, plus claires.
        if kind == 1 {
            let oxide = smoothstep(0.45, 0.75, noised(p.xz * 0.55 + vec2<f32>(p.y, 3.0)).z);
            colour = mix(colour, colour * 1.12 + 0.012, oxide);
            rough = clamp(rough + oxide * 0.22, 0.08, 1.0);
        }
        // Pluie.
        let soaked = wet * (1.0 - marked);
        colour *= 1.0 - 0.38 * soaked;
        rough = mix(rough, rough * 0.45, soaked);
    }

    if kind == 3 {
        // Position dans la pose de repos : les plis et la trame suivent le corps sans glisser.
        @if(VERTEX_UVS_A && VERTEX_UVS_B)
        let at = vec3<f32>(in.uv, in.uv_b.x);
        @else
        let at = p;
        let close = 1.0 - smoothstep(3.0, 14.0, dist);
        let macro_ = 1.0 - smoothstep(0.8, 2.6, dist);
        // Plis : des crêtes étirées en biais, que le poids du tissu tire vers le bas.
        let hang = at + vec3<f32>(at.y * 0.35, 0.0, at.y * -0.25);
        let f1 = 1.0 - abs(noise3(hang * vec3<f32>(13.0, 5.0, 13.0)) * 2.0 - 1.0);
        let f2 = 1.0 - abs(noise3(hang * vec3<f32>(29.0, 14.0, 29.0) + 5.0) * 2.0 - 1.0);
        let folds = f1 * f1 + 0.4 * f2 * f2;
        let weave = sin((at.x + at.z) * 1900.0) * sin(at.y * 1900.0);
        let pores = noise3(at * 900.0);
        let cloth_h = folds * 0.016 * close + weave * 0.00012 * macro_;
        let height = mix(cloth_h, pores * 0.00015 * macro_, marked);
        pbr_input.N = bumped(p, face, height * fine.detail.y);
        colour *= mix(0.84 + 0.20 * folds, 0.97 + 0.06 * noise3(at * 60.0), marked);
        rough = mix(clamp(rough + 0.06, 0.0, 1.0), 0.48, marked);
        pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(0.42), marked);
    }

    if kind == 4 {
        @if(VERTEX_UVS_A)
        let uv = in.uv;
        @else
        let uv = p.xy;
        marked = textureSample(grain_texture, grain_sampler, uv).r;
        let macro_ = 1.0 - smoothstep(0.7, 2.4, dist);
        // Le corps occupe les deux tiers de l'atlas : environ 1,5 texel par millimètre.
        let q = uv * vec2<f32>(1.5, 1.0);
        let weave = sin(q.x * 3800.0) * sin(q.y * 3800.0);
        let pores = noised(q * 1500.0).z;
        pbr_input.N = bumped(p, face, mix(weave * 0.00010, pores * 0.00012, marked) * macro_);
        pbr_input.material.reflectance = mix(pbr_input.material.reflectance, vec3<f32>(0.42), marked);
    }

    pbr_input.material.base_color = vec4<f32>(colour, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = rough;
    pbr_input.diffuse_occlusion *= baked_light(sky_volume, sky_volume_sampler, baked, p, pbr_input.N);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);

    if lights.n_directional_lights > 0u {
        let l = lights.directional_lights[0].direction_to_light;
        let sun = lights.directional_lights[0].color.rgb * view.exposure / PI;
        let n = pbr_input.N;
        var extra = vec3<f32>(0.0);

        // Toile : on voit par-dessous le soleil qui tape sur l'autre face.
        if kind == 2 && marked > 0.5 {
            let through = max(-dot(face, l), 0.0);
            if through > 0.0 {
                extra += colour * sun * CLOTH_THROUGH * through * sun_at(p + l * 0.4, l, in.position.xy);
            }
        }

        if kind >= 3 {
            // Soleil derrière la limite de l'ombre du corps lui-même.
            let lit = sun_at(p + face * 0.05 + l * 0.5, l, in.position.xy);
            let n_l = dot(face, l);
            // Peau : la lumière déborde de l'autre côté de l'ombre, rougie.
            let wrap = clamp((n_l + 0.4) / 1.4, 0.0, 1.0) - clamp(n_l, 0.0, 1.0);
            extra += colour * FLESH * sun * wrap * FLESH_GAIN * marked * lit;
            // Contre-jour : seulement face au soleil, sur le bord de la silhouette.
            let grazing = pow(1.0 - clamp(dot(n, v), 0.0, 1.0), 2.8);
            let facing = pow(clamp(dot(-v, l), 0.0, 1.0), 1.5);
            // Personnage importé : liseré plus discret, presque de la couleur de la matière ; rien au
            // dos des mèches de cheveux, de simples feuilles qui brilleraient en blanc.
            let imported = f32(kind == 4);
            let tint = mix(colour, vec3<f32>(0.6), mix(0.45, 0.10, imported));
            let gain = RIM_GAIN * mix(1.0, 0.65 * f32(is_front), imported);
            extra += sun * tint * grazing * facing * smoothstep(-0.35, 0.4, n_l) * gain * lit;
        }

        // Près de la rivière : le soleil renvoyé par les vagues. On remonte le rayon jusqu'à l'eau ;
        // il n'éclaire que si l'eau, là-bas, est elle-même au soleil.
        let up = p.y - fine.look.y;
        let from_water = vec3<f32>(l.x, -l.y, l.z);
        let hit = dot(n, from_water);
        if fine.look.z > 0.0 && up > 0.0 && up < 7.0 && hit > 0.0 && l.y > 0.04 {
            let reach = min(up / l.y, 40.0);
            let source = p + from_water * reach;
            let glare = 0.10 + 0.90 * pow(1.0 - l.y, 5.0);
            let spread = caustics(source.xz * 0.55, globals.time * 0.8);
            extra += colour * sun * hit * glare * spread * fine.look.z * 4.0 * exp(-up * 0.28)
                * sun_at(source + vec3<f32>(0.0, 0.15, 0.0), vec3<f32>(0.0, 1.0, 0.0), in.position.xy);
        }
        out.color = vec4<f32>(out.color.rgb + extra, out.color.a);
    }
    pbr_input.world_position = through_haze(pbr_input.world_position, haze);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
