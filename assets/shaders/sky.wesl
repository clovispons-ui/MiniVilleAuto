// Ciel (P84) : dégradé horizon-zénith, soleil ou lune, nuages, étoiles. Dessiné sur le dôme de
// `crates/game/src/world/dome.rs`, qui remplit `Sky`. Les couleurs sont linéaires, à la même échelle
// que le brouillard : l'horizon du ciel et la fin du brouillard ont exactement la même couleur.

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::{view, globals},
};
@if(TONEMAP_IN_SHADER)
import bevy_core_pipeline::tonemapping::tone_mapping;

struct Sky {
    // rgb = horizon, w = pluie.
    horizon: vec4<f32>,
    // rgb = zénith, w = nuit.
    zenith: vec4<f32>,
    // xyz = direction de la lumière, w = part de nuages.
    light_dir: vec4<f32>,
    // rgb = couleur de la lumière, w = éclat du disque.
    light: vec4<f32>,
    // rgb = halo du soleil, w = exposant.
    glow: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> sky: Sky;

// Hauteur des nuages (en unités de projection) et vitesse du vent.
const CLOUD_SCALE: f32 = 1.35;
const WIND: vec2<f32> = vec2<f32>(0.006, 0.0025);

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash12(i), hash12(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash12(i + vec2<f32>(0.0, 1.0)), hash12(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

// Bruit fractal : chaque octave est tournée, pour cacher la grille.
fn fbm(p0: vec2<f32>, octaves: i32) -> f32 {
    var p = p0;
    var sum = 0.0;
    var amp = 0.5;
    var total = 0.0;
    for (var i = 0; i < octaves; i++) {
        sum += amp * value_noise(p);
        total += amp;
        p = vec2<f32>(0.8 * p.x - 0.6 * p.y, 0.6 * p.x + 0.8 * p.y) * 2.13 + 17.3;
        amp *= 0.52;
    }
    return sum / total;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let dir = normalize(in.world_position.xyz - view.world_position.xyz);
    let up = max(dir.y, 0.0);
    let night = sky.zenith.w;
    let rain = sky.horizon.w;
    let l = sky.light_dir.xyz;
    let toward = max(dot(dir, l), 0.0);

    // Dégradé : la brume de l'horizon s'efface vite, le bleu se creuse vers le zénith.
    var color = mix(sky.horizon.rgb, sky.zenith.rgb, 1.0 - exp(-3.2 * up));

    // Étoiles : une par cellule tirée au sort, seulement la nuit et par temps clair.
    if night > 0.5 && dir.y > 0.02 {
        let q = dir.xz / (dir.y + 0.35) * 90.0;
        let cell = floor(q);
        let r = hash12(cell);
        let d = length(fract(q) - 0.5);
        let star = step(0.965, r) * smoothstep(0.22, 0.0, d) * (0.3 + 0.7 * hash12(cell + 9.1));
        color += vec3<f32>(0.75, 0.82, 1.0) * star * (night - 0.5) * 1.2 * (1.0 - rain) * smoothstep(0.02, 0.3, dir.y);
    }

    // Disque (soleil : un peu plus d'un demi-degré, élargi par le bloom).
    let disc = smoothstep(0.99990, 0.99996, toward) * sky.light.w * (1.0 - rain);
    // Couronne serrée autour du soleil.
    let corona = pow(toward, 350.0) * 1.4 * (1.0 - night) * (1.0 - rain);
    var sun = sky.light.rgb * (disc + corona);

    // Nuages : bruit fractal projeté sur un plan, éclairé par une seconde prise vers le soleil.
    if dir.y > 0.01 {
        let p = dir.xz / (dir.y + 0.16) * CLOUD_SCALE + WIND * globals.time;
        let warp = value_noise(p * 0.7 + 4.0);
        let n = fbm(p + warp * 0.6, 5);
        let cover = sky.light_dir.w;
        let edge = 0.80 - 0.50 * cover;
        let density = smoothstep(edge, edge + 0.24, n);
        if density > 0.001 {
            let toward_sun = fbm(p + warp * 0.6 + l.xz * 0.22, 3);
            let lit = clamp(0.62 + (n - toward_sun) * 2.4, 0.0, 1.0);
            // Dessous gris-bleu, bords éclairés par le soleil ; liseré brillant face à lui.
            let day = 1.0 - night;
            let shade = mix(sky.horizon.rgb, sky.zenith.rgb, 0.35) * mix(0.80, 0.62, rain);
            let bright = sky.light.rgb * (0.95 * day + 0.03) * (1.0 - 0.75 * rain) + sky.horizon.rgb * 0.30;
            var cloud = mix(shade, bright, lit * (1.0 - 0.55 * density * density));
            cloud += sky.light.rgb * pow(toward, 24.0) * (1.0 - density) * 0.8 * day * (1.0 - rain);
            // Près de l'horizon, les nuages se perdent dans la brume.
            let fade = density * smoothstep(0.01, 0.22, dir.y);
            color = mix(color, cloud, fade * 0.95);
            sun *= 1.0 - fade;
        }
    }
    color += sun;
    // Halo large : la même formule que le brouillard de Bevy (voir `SUN_GLOW`).
    color += sky.glow.rgb * pow(toward, sky.glow.w);

    var out = vec4<f32>(color, 1.0);
    @if(TONEMAP_IN_SHADER)
    out = tone_mapping(out, view.color_grading);
    return out;
}
