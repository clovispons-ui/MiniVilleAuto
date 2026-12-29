// Brume au pied des monuments et des collines (voir `crates/game/src/map/haze.rs`). Le brouillard de
// Bevy ne dépend que de la distance : il efface un monument lointain, ou, coupé, le laisse net
// au-dessus d'un sol déjà effacé. Ici, ce qui est plus bas que l'œil, donc vu devant le sol, reçoit
// le brouillard du sol ; ce qui dépasse l'horizon en sort peu à peu.

import bevy_pbr::render::mesh_view_bindings::{view, fog};

// Le point à donner au brouillard à la place de `p` : même direction, mais plus près de l'œil quand
// `p` dépasse l'horizon. `haze` : x = hauteur au-dessus de l'horizon où la brume est levée (m, 0 :
// brouillard ordinaire), y = part de brouillard qui reste au-dessus, z = hauteur du monument (m).
// Même formule que `haze::fog_distance`.
fn through_haze(p: vec4<f32>, haze: vec4<f32>) -> vec4<f32> {
    if haze.x <= 0.0 {
        return p;
    }
    let eye = view.world_position.xyz;
    let away = p.xyz - eye;
    let far = max(length(away), 1.0e-3);
    let dist = min(far, fog.be.y);
    let veil = min(dist, mix(fog.be.x, fog.be.y, haze.y));
    let above = max(eye.y, 0.0);
    // Vu de plus haut, il ne dépasse plus de l'horizon qu'un bout de toit : on l'efface aussi. De
    // même si le vide entre le sol visible et l'horizon est aussi haut que lui à l'écran.
    let gap = above * far / (fog.be.y * haze.z);
    let stands_out = smoothstep(0.35, 0.75, 1.0 - above / haze.z) * (1.0 - smoothstep(0.8, 1.6, gap));
    let lifted = mix(dist, veil, smoothstep(0.0, haze.x, p.y - above) * stands_out);
    return vec4<f32>(eye + away * (lifted / far), p.w);
}
