// Usure de la chaussée (`crates/game/src/map/wear.rs`). La sortie se multiplie à la chaussée déjà
// éclairée : 1 ne change rien, 0,8 assombrit d'un cinquième. Tout est dessiné dans le repère de la
// rue : `u` en travers (m, 0 sur l'axe, positif à droite), `v` le long (m).

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::{view, lights, fog},
};

// x = humidité du sol (0 à 1).
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> params: vec4<f32>;

// Demi-voie d'une voiture : les roues passent à cette distance du milieu de la voie (m).
const WHEEL: f32 = 0.76;
// Au-delà, les fissures ne feraient que scintiller ; plus loin, toute la couche s'efface.
const FINE_FAR: f32 = 70.0;
const FADE_FROM: f32 = 160.0;
const FADE_TO: f32 = 320.0;

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Trait d'épaisseur `w` (m) à la distance `d`, lissé sur un pixel (`px` m). Plus fin qu'un pixel, il
// pâlit au lieu de scintiller.
fn stroke(d: f32, w: f32, px: f32) -> f32 {
    let wide = max(w, px);
    return (1.0 - smoothstep(wide * 0.5, wide * 0.5 + px, abs(d))) * min(w / wide, 1.0);
}

// Trajet tortueux d'une fissure : trois échelles de bruit autour de zéro (m).
fn wander(t: f32, seed: f32) -> f32 {
    return (noise(vec2<f32>(t * 0.45, seed)) - 0.5) * 0.9
        + (noise(vec2<f32>(t * 1.9, seed + 7.0)) - 0.5) * 0.28
        + (noise(vec2<f32>(t * 9.0, seed + 13.0)) - 0.5) * 0.07;
}

// Craquelure en écailles : distance au bord des cellules d'un pavage irrégulier.
fn scales(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    var first = 8.0;
    var second = 8.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let g = vec2<f32>(f32(x), f32(y));
            let h = vec2<f32>(hash12(i + g), hash12(i + g + 41.3));
            let d = length(g + h - f);
            if d < first {
                second = first;
                first = d;
            } else if d < second {
                second = d;
            }
        }
    }
    return second - first;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let u = in.uv.x;
    let v = in.uv.y;
    let first = in.color.r;
    let spacing = abs(in.color.g);
    let count = floor(in.color.b);
    let age = fract(in.color.b);
    let force = in.color.a;

    let to_eye = in.world_position.xyz - view.world_position.xyz;
    let dist = length(to_eye);
    // La chaussée se fond dans le brouillard (linéaire : `be` = début et fin) : son usure aussi.
    let clear = clamp((fog.be.y - dist) / max(fog.be.y - fog.be.x, 1.0), 0.0, 1.0);
    let shown = (1.0 - smoothstep(FADE_FROM, FADE_TO, dist)) * clear;
    if shown <= 0.0 {
        return vec4<f32>(1.0);
    }
    // Taille d'un pixel au sol (m), en travers et le long. Lue avant tout branchement.
    let px_u = max(fwidth(u), 0.0005);
    let px_v = max(fwidth(v), 0.0005);

    // Voie la plus proche, et distance à son milieu.
    let across = select(u, abs(u), in.color.g < 0.0);
    let lane = clamp(round((across - first) / spacing), 0.0, count - 1.0);
    let off = across - (first + lane * spacing);
    let half_road = max(abs(first), abs(first + (count - 1.0) * spacing)) + spacing * 0.5;

    // Teinte de l'enrobé : sombre quand il est neuf, délavée ensuite, jamais uniforme.
    let broad = noise(vec2<f32>(u * 0.12 + 3.0, v * 0.045));
    let blotch = noise(vec2<f32>(u * 0.7, v * 0.35) + 19.0);
    var m = mix(0.80, 1.10, age) * (0.93 + 0.14 * broad) * (0.965 + 0.07 * blotch);

    // Traces de roues : la gomme polit et noircit deux bandes par voie.
    let sway = (noise(vec2<f32>(v * 0.06, lane + 5.0)) - 0.5) * 0.25;
    let rut = (abs(off + sway) - WHEEL) / 0.23;
    let track = exp(-rut * rut) * force;
    let streaks = 0.75 + 0.5 * noise(vec2<f32>(u * 9.0, v * 0.25));
    m *= 1.0 - 0.17 * track * streaks;
    // Goutte à goutte d'huile au milieu de la voie.
    let drip = off + sway;
    m *= 1.0 - 0.12 * exp(-drip * drip / 0.09) * force * (0.5 + noise(vec2<f32>(u * 2.0, v * 0.5)));
    // Entre les traces, la poussière éclaircit un peu.
    m *= 1.0 + 0.05 * (1.0 - track) * force * age;

    // Crasse du caniveau et des places de stationnement, où personne ne roule.
    let past = abs(u) - half_road;
    let gutter = smoothstep(-0.55, 0.5, past + 0.35 * (noise(vec2<f32>(v * 0.8, 2.0)) - 0.5));
    m *= 1.0 - 0.20 * gutter * (0.6 + 0.8 * noise(vec2<f32>(u * 1.7, v * 0.9) + 51.0));

    let fine = 1.0 - smoothstep(FINE_FAR * 0.45, FINE_FAR, dist);
    if fine > 0.0 {
        var dark = 0.0;
        // Joint entre deux passes du finisseur, au bord des voies : ouvert par endroits.
        let seam = spacing * 0.5 - abs(off) + wander(v * 0.6, 31.0 + lane) * 0.10;
        let open = smoothstep(0.52, 0.66, noise(vec2<f32>(v * 0.11, 71.0 + lane)) + 0.16 * age);
        dark = max(dark, stroke(seam, 0.016, px_u) * open * 0.75);

        // Fissures transversales : une par tronçon au plus, plus fréquentes sur un vieil enrobé.
        let cell = floor(v / 7.0);
        let pick = hash12(vec2<f32>(cell, 3.0));
        if pick < 0.12 + 0.62 * age {
            let at = (cell + 0.25 + 0.5 * hash12(vec2<f32>(cell, 9.0))) * 7.0;
            let reach = smoothstep(0.0, 0.3, noise(vec2<f32>(u * 0.33, cell)) - 0.30);
            let d = v - at - wander(u, cell * 1.7);
            // Une sur trois est pontée : un ruban de goudron lisse posé dessus.
            if hash12(vec2<f32>(cell, 17.0)) < 0.34 {
                dark = max(dark, stroke(d, 0.075, px_v) * 0.55);
            } else {
                dark = max(dark, stroke(d, 0.014, px_v) * 0.80 * reach);
            }
        }
        // Fissure en long, qui suit une trace de roue.
        let stretch = floor(v / 19.0);
        if hash12(vec2<f32>(stretch, 23.0 + lane)) < 0.15 + 0.45 * age {
            let ends = smoothstep(0.0, 3.0, v - stretch * 19.0) * smoothstep(0.0, 3.0, (stretch + 1.0) * 19.0 - v);
            let d = off - 0.5 - wander(v * 0.7, stretch + lane * 5.0) * 0.55;
            dark = max(dark, stroke(d, 0.013, px_u) * 0.75 * ends);
        }
        // Faïençage : la chaussée fatiguée s'écaille sous les roues.
        let tired = noise(vec2<f32>(v * 0.055, 91.0 + lane)) * age;
        if tired > 0.46 && fine > 0.35 {
            let zone = smoothstep(0.46, 0.58, tired) * smoothstep(0.55, 0.15, abs(abs(off) - WHEEL));
            let edge = scales(vec2<f32>(u, v) * 5.5) / 5.5;
            dark = max(dark, stroke(edge, 0.012, max(px_u, px_v)) * zone * 0.7);
        }
        m *= 1.0 - dark * fine;

        // Tranchée rebouchée d'un bord à l'autre : enrobé plus récent, bords scellés au goudron.
        let block = floor(v / 47.0);
        if hash12(vec2<f32>(block, 37.0)) < 0.42 {
            let at = (block + 0.2 + 0.6 * hash12(vec2<f32>(block, 43.0))) * 47.0;
            let wide = 0.45 + 0.5 * hash12(vec2<f32>(block, 47.0));
            let d = abs(v - at - u * 0.05) - wide;
            let inside = 1.0 - smoothstep(-px_v, px_v, d);
            m *= 1.0 - 0.16 * inside * fine;
            m *= 1.0 - 0.45 * stroke(d, 0.05, px_v) * fine;
        }
    }

    // Face au soleil bas, les traces polies brillent.
    let to_sun = lights.directional_lights[0].direction_to_light;
    let mirror = reflect(to_eye / max(dist, 0.001), vec3<f32>(0.0, 1.0, 0.0));
    let glare = pow(max(dot(mirror, to_sun), 0.0), 10.0) * smoothstep(0.02, 0.25, to_sun.y);
    m *= 1.0 + glare * (0.10 + 0.45 * track);

    // Sol mouillé : l'eau uniformise.
    let seen = shown * (1.0 - 0.55 * params.x);
    return vec4<f32>(vec3<f32>(mix(1.0, m, seen)), 1.0);
}
