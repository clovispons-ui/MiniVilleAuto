// Passe plein écran « look » (P56) : ombres teintées, hautes lumières chaudes, grain, flou.
// Elle tourne après le tonemapping (valeurs linéaires affichables, 0 à 1) ; les réglages se font
// en espace « gamma » (puissance 1/2,2), plus proche de ce que l'œil voit.
// Base : exemple `custom_post_processing` de Bevy 0.20.1 (MIT / Apache-2.0).

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct LookSettings {
    // Compteur d'images (pour changer le grain à chaque image).
    frame: f32,
    // Amplitude du grain (0 = aucun ; environ 0,03 est discret).
    grain: f32,
    // Rayon du flou en pixels (0 = aucun flou).
    blur: f32,
    // Contraste autour du gris moyen, en espace gamma (1 = aucun).
    contrast: f32,
    // Teinte des ombres et des hautes lumières : rgb = facteur de couleur, a = force (0 à 1).
    shadow_tint: vec4<f32>,
    highlight_tint: vec4<f32>,
}

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var texture_sampler: sampler;
@group(0) @binding(2) var<uniform> settings: LookSettings;

const GAMMA: f32 = 2.2;
// Angle d'or (rad) : répartit les prises du flou en spirale.
const GOLDEN_ANGLE: f32 = 2.39996323;
const BLUR_TAPS: i32 = 16;

// Bruit blanc pseudo-aléatoire entre 0 et 1 (hash de Dave Hoskins).
fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn sample_at(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(screen_texture, texture_sampler, uv, 0.0).rgb;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    var color = sample_at(in.uv);

    // Flou (pause de P77) : prises en spirale de Vogel, poids égaux.
    if (settings.blur > 0.01) {
        let texel = 1.0 / vec2<f32>(textureDimensions(screen_texture));
        var sum = vec3<f32>(0.0);
        for (var i = 0; i < BLUR_TAPS; i++) {
            let radius = sqrt((f32(i) + 0.5) / f32(BLUR_TAPS)) * settings.blur;
            let angle = f32(i) * GOLDEN_ANGLE;
            sum += sample_at(in.uv + vec2<f32>(cos(angle), sin(angle)) * radius * texel);
        }
        color = sum / f32(BLUR_TAPS);
    }

    var g = pow(max(color, vec3<f32>(0.0)), vec3<f32>(1.0 / GAMMA));
    let luma = dot(g, vec3<f32>(0.2126, 0.7152, 0.0722));

    // Teinte : ombres vers le bleu, hautes lumières vers le chaud.
    let shadow_w = (1.0 - smoothstep(0.0, 0.5, luma)) * settings.shadow_tint.a;
    let highlight_w = smoothstep(0.5, 1.0, luma) * settings.highlight_tint.a;
    g = g * mix(vec3<f32>(1.0), settings.shadow_tint.rgb, shadow_w);
    g = g * mix(vec3<f32>(1.0), settings.highlight_tint.rgb, highlight_w);

    // Contraste : pivot au gris moyen perceptuel (0,5 en gamma). Bevy en a un, mais son pivot est à
    // 0,5 en linéaire avant le tonemapping : il écrase les ombres.
    g = 0.5 + (g - 0.5) * settings.contrast;

    // Grain : bruit différent à chaque image, plus visible dans les ombres que dans les hautes lumières.
    let noise = hash12(in.position.xy + vec2<f32>(settings.frame * 17.0, settings.frame * 31.0)) - 0.5;
    g += noise * settings.grain * (1.0 - 0.6 * smoothstep(0.4, 1.0, luma));

    return vec4<f32>(pow(clamp(g, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(GAMMA)), 1.0);
}
