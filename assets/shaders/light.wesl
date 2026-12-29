// Lumière indirecte de la ville, commune à tous les matériaux (voir `crates/game/src/map/light.rs`
// et `baked.rs`) : la part de ciel vue par ce point, lue dans un volume précalculé, et la lumière
// renvoyée par la rue. Le résultat multiplie l'ambiante de Bevy (`diffuse_occlusion`).

struct Baked {
    // xyz = coin bas du volume (m), w = 1 si le volume est prêt.
    min: vec4<f32>,
    // xyz = 1 / taille du volume (1/m), w = 1 si une carte du ciel éclaire déjà la scène.
    scale: vec4<f32>,
    // Lumière du ciel, puis lumière renvoyée par la rue, par rapport à l'ambiante du jeu.
    sky: vec4<f32>,
    bounce: vec4<f32>,
}

// On lit le volume un peu devant la surface : la case d'une façade est à moitié dans le mur.
const STEP_OUT: f32 = 1.6;
// Au-delà (m), on est dans un intérieur (ils sont construits à 6 km de la ville) : rien ne change.
const INDOORS: f32 = 5000.0;
// Lumière renvoyée au fond d'une cour, par rapport à une place dégagée.
const BOUNCE_FLOOR: f32 = 0.22;
// Contraste gardé entre une ruelle et une place (1 : celui de la physique).
const ADAPT: f32 = 0.6;

// `p` : point du monde ; `n` : normale de la surface.
fn baked_light(volume: texture_3d<f32>, volume_sampler: sampler, b: Baked, p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    if b.min.w < 0.5 || max(abs(p.x), abs(p.z)) > INDOORS {
        return vec3<f32>(1.0);
    }
    let at = (p + n * STEP_OUT - b.min.xyz) * b.scale.xyz;
    let t = textureSampleLevel(volume, volume_sampler, clamp(at.xzy, vec3<f32>(0.0), vec3<f32>(1.0)), 0.0);
    // Hors du volume (monuments lointains, aéroport) : terrain nu.
    let border = min(min(at.x, 1.0 - at.x), min(at.z, 1.0 - at.z));
    let inside = smoothstep(0.0, 0.02, border);
    let a = mix(1.0, t.a, inside);
    let d = mix(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(t.r * 2.0 - 1.0, t.g, t.b * 2.0 - 1.0), inside);
    let sky = clamp(0.5 * (a + dot(d, n)), 0.0, 1.0);
    // La carte du ciel sait déjà qu'un mur ne voit que la moitié du ciel : on ne le compte pas deux
    // fois.
    let open = clamp(0.5 + 0.5 * n.y, 0.25, 1.0);
    let seen = select(sky, min(sky / open, 1.0), b.scale.w > 0.5);
    let light = b.sky.rgb * seen + b.bounce.rgb * (1.0 - sky) * mix(BOUNCE_FLOOR, 1.0, a);
    // L'œil s'habitue à la pénombre, pas le jeu (l'exposition est fixe) : on resserre les écarts,
    // sans toucher à la teinte.
    let level = max(dot(light, vec3<f32>(0.2126, 0.7152, 0.0722)), 1.0e-3);
    return light * pow(level, ADAPT - 1.0);
}
