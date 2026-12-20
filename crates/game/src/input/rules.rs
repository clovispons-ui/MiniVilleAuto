//! Maths pures des entrées : zones mortes, courbes, conversion en directions. Sans Bevy ECS.

use bevy::math::Vec2;

/// Zone morte radiale d'un stick (0,16) : sous ce rayon, rien ; au-dessus, remise à l'échelle.
pub const STICK_DEADZONE: f32 = 0.16;
/// Zone morte d'une gâchette.
pub const TRIGGER_DEADZONE: f32 = 0.06;
/// Une gâchette compte comme un bouton appuyé à partir de cette valeur.
pub const TRIGGER_PRESS: f32 = 0.3;
/// Vitesse du regard au stick droit, en pixels de souris par seconde, à fond.
pub const LOOK_SPEED: f32 = 1000.0;
/// Le stick droit tourne moins vite vers le haut et le bas.
pub const LOOK_Y_SCALE: f32 = 0.68;
/// Courbe du regard : la sensibilité monte plus vite qu'une droite vers le bord.
pub const LOOK_CURVE: f32 = 1.8;
/// Le stick gauche simule une flèche à partir de cette inclinaison (menus).
pub const STICK_PRESS: f32 = 0.5;

/// Zone morte radiale : la longueur utile part de 0 au bord de la zone et monte à 1.
pub fn radial_deadzone(v: Vec2, dead: f32) -> Vec2 {
    let len = v.length();
    if len <= dead {
        return Vec2::ZERO;
    }
    v / len * ((len - dead) / (1.0 - dead)).min(1.0)
}

/// Gâchette : zone morte puis remise à l'échelle sur 0..=1.
pub fn trigger_value(v: f32) -> f32 {
    if v <= TRIGGER_DEADZONE {
        0.0
    } else {
        ((v - TRIGGER_DEADZONE) / (1.0 - TRIGGER_DEADZONE)).min(1.0)
    }
}

/// Déplacement du regard (en pixels de souris) pour une image, depuis le stick droit.
pub fn look_from_stick(stick: Vec2, dt: f32) -> Vec2 {
    let v = radial_deadzone(stick, STICK_DEADZONE);
    let len = v.length();
    if len == 0.0 {
        return Vec2::ZERO;
    }
    let shaped = v / len * len.powf(LOOK_CURVE);
    // Stick vers le haut (+y) = regarder en haut = delta souris négatif.
    Vec2::new(shaped.x, -shaped.y * LOOK_Y_SCALE) * LOOK_SPEED * dt
}

/// Axe clavier : +1 si `plus`, -1 si `minus`, 0 si les deux ou aucun.
pub fn key_axis(plus: bool, minus: bool) -> f32 {
    f32::from(u8::from(plus)) - f32::from(u8::from(minus))
}

/// Courbe analogique du volant : conserve la précision près du centre sans réduire la butée.
pub fn steering_curve(value: f32) -> f32 {
    value.signum() * value.abs().clamp(0.0, 1.0).powf(1.5)
}

/// Le stick, s'il est incliné, l'emporte sur le clavier. Longueur limitée à 1.
pub fn merge_move(stick: Vec2, keys: Vec2) -> Vec2 {
    if stick == Vec2::ZERO {
        keys.clamp_length_max(1.0)
    } else {
        stick.clamp_length_max(1.0)
    }
}

/// Le stick vu comme quatre flèches : [haut, bas, gauche, droite].
pub fn stick_arrows(stick: Vec2) -> [bool; 4] {
    [
        stick.y > STICK_PRESS,
        stick.y < -STICK_PRESS,
        stick.x < -STICK_PRESS,
        stick.x > STICK_PRESS,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_cuts_then_rescales() {
        assert_eq!(
            radial_deadzone(Vec2::new(0.1, 0.1), STICK_DEADZONE),
            Vec2::ZERO
        );
        let full = radial_deadzone(Vec2::new(1.0, 0.0), STICK_DEADZONE);
        assert!((full.x - 1.0).abs() < 1e-6);
        let just_out = radial_deadzone(Vec2::new(STICK_DEADZONE + 0.001, 0.0), STICK_DEADZONE);
        assert!(just_out.x > 0.0 && just_out.x < 0.01, "pas de saut au bord");
        // La diagonale pleine (longueur > 1 sur un stick carré) reste limitée à 1.
        assert!(radial_deadzone(Vec2::new(1.0, 1.0), STICK_DEADZONE).length() <= 1.0);
    }

    #[test]
    fn trigger_deadzone_and_press() {
        assert_eq!(trigger_value(0.05), 0.0);
        assert!((trigger_value(1.0) - 1.0).abs() < 1e-6);
        assert!(trigger_value(0.5) > 0.4 && trigger_value(0.5) < 0.5);
        assert!(trigger_value(TRIGGER_PRESS) < TRIGGER_PRESS);
    }

    #[test]
    fn look_curve_y_scale_and_direction() {
        let dt = 0.01;
        assert_eq!(look_from_stick(Vec2::new(0.1, 0.0), dt), Vec2::ZERO);
        let right = look_from_stick(Vec2::new(1.0, 0.0), dt);
        assert!(
            (right.x - LOOK_SPEED * dt).abs() < 1e-4,
            "à fond : 1000 px/s"
        );
        let up = look_from_stick(Vec2::new(0.0, 1.0), dt);
        assert!(up.y < 0.0, "stick vers le haut = delta souris vers le haut");
        assert!((up.y.abs() - LOOK_SPEED * LOOK_Y_SCALE * dt).abs() < 1e-4);
        // Courbe 1,8 : à mi-course, moins de la moitié de la vitesse maximale.
        let mid = radial_deadzone(Vec2::new(0.58, 0.0), STICK_DEADZONE).x;
        let half = look_from_stick(Vec2::new(0.58, 0.0), dt).x;
        assert!(half < LOOK_SPEED * dt * mid);
    }

    #[test]
    fn stick_beats_keys_and_arrows() {
        assert!((merge_move(Vec2::ZERO, Vec2::new(1.0, 1.0)).length() - 1.0).abs() < 1e-6);
        assert_eq!(
            merge_move(Vec2::new(0.3, 0.0), Vec2::Y),
            Vec2::new(0.3, 0.0)
        );
        assert_eq!(key_axis(true, true), 0.0);
        assert_eq!(key_axis(false, true), -1.0);
        assert_eq!(
            stick_arrows(Vec2::new(0.9, 0.2)),
            [false, false, false, true]
        );
        assert_eq!(stick_arrows(Vec2::new(0.4, -0.4)), [false; 4]);
    }

    #[test]
    fn steering_curve_keeps_sign_and_softens_the_center() {
        assert_eq!(steering_curve(1.0), 1.0);
        assert_eq!(steering_curve(-1.0), -1.0);
        assert!((steering_curve(0.5) - 0.5_f32.powf(1.5)).abs() < 1e-6);
        assert_eq!(steering_curve(0.0), 0.0);
    }
}
