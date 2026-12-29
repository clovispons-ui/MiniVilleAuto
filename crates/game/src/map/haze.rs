//! Brume au pied des monuments, des clochers et des collines de l'horizon.
//!
//! Un repère doit se voir de loin, bien au-delà du brouillard. Sans brouillard du tout, il restait
//! net jusqu'au sol alors que ce sol avait disparu : la tour semblait flotter dans le ciel. La règle
//! suit l'horizon. Ce qui est plus bas que l'œil se voit devant le sol, et s'efface avec lui ; ce
//! qui le dépasse se voit devant le ciel, et sort peu à peu de la brume, sous un léger voile. À
//! pied, on voit donc presque toute la tour. D'un avion, il n'en resterait qu'un bout de toit posé
//! sur la brume : le monument s'efface entièrement quand l'œil monte aux deux tiers de sa hauteur.
//! Il s'efface aussi quand le sol visible s'arrête bien avant l'horizon (brouillard court, œil un
//! peu haut) et que ce vide est plus grand à l'écran que le monument lui-même.
//! Le calcul est fait dans `assets/shaders/haze.wesl`.

use bevy::prelude::*;

/// Hauteur (m) à partir de laquelle un monument sert de repère au loin. Plus bas (statue, fontaine),
/// il s'efface dans le brouillard comme les maisons.
pub const LANDMARK_H: f32 = 40.0;
/// Part de la hauteur du monument où la brume se lève, et ses limites (m).
const LIFT_SHARE: f32 = 0.5;
const LIFT_MIN: f32 = 20.0;
const LIFT_MAX: f32 = 70.0;
/// Part de brouillard qui reste sur le sommet, si loin qu'il soit.
const VEIL: f32 = 0.35;
/// Collines de l'horizon : leur couleur est déjà celle de la brume, seul leur pied s'y fond (m).
/// Vues d'en haut, elles s'effacent comme un monument qui dépasserait la plaine d'autant (m).
const RELIEF_LIFT: f32 = 14.0;
const RELIEF_RISE: f32 = 30.0;

/// Réglage de la brume d'un monument, lu par les shaders.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Haze {
    /// Hauteur au-dessus de l'horizon où la brume est levée (m).
    lift: f32,
    /// Part de brouillard qui reste plus haut.
    veil: f32,
    /// Hauteur du monument (m).
    top: f32,
}

impl Haze {
    /// La brume d'un monument haut de `top` m, ou rien s'il est trop petit pour être un repère.
    pub fn of(top: f32) -> Option<Self> {
        (top >= LANDMARK_H).then(|| Self {
            lift: (top * LIFT_SHARE).clamp(LIFT_MIN, LIFT_MAX),
            veil: VEIL,
            top,
        })
    }

    /// La brume des collines de l'horizon, au-dessus d'une plaine haute de `base` m.
    pub fn relief(base: f32) -> Self {
        Self {
            lift: RELIEF_LIFT,
            veil: 0.0,
            top: base + RELIEF_RISE,
        }
    }

    /// Les réglages dans l'ordre du shader. `plain` : la qualité en cours n'a pas la lumière
    /// précalculée de la ville, le monument s'en passe aussi.
    pub fn uniform(self, plain: bool) -> Vec4 {
        Vec4::new(self.lift, self.veil, self.top, f32::from(u8::from(plain)))
    }
}

/// Distance (m) à laquelle le brouillard croit voir un point haut de `y` m, à `dist` m d'un œil haut
/// de `eye` m. `fog` : début et fin du brouillard. Même formule que `through_haze` dans `haze.wesl`.
#[cfg(test)]
fn fog_distance(haze: Haze, y: f32, eye: f32, dist: f32, fog: [f32; 2]) -> f32 {
    let u = haze.uniform(false);
    let near = dist.min(fog[1]);
    let veil = near.min(fog[0] + (fog[1] - fog[0]) * u.y);
    let smooth = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let above = eye.max(0.0);
    let gap = above * dist / (fog[1] * u.z);
    let stands_out = smooth(0.35, 0.75, 1.0 - above / u.z) * (1.0 - smooth(0.8, 1.6, gap));
    near + (veil - near) * smooth(0.0, u.x, y - above) * stands_out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOG: [f32; 2] = [120.0, 600.0];

    /// Part de brouillard (0 : net, 1 : effacé) à cette hauteur et cette distance.
    fn fogged(haze: Haze, y: f32, eye: f32, dist: f32) -> f32 {
        ((fog_distance(haze, y, eye, dist, FOG) - FOG[0]) / (FOG[1] - FOG[0])).clamp(0.0, 1.0)
    }

    #[test]
    fn only_tall_monuments_are_landmarks() {
        assert!(Haze::of(9.0).is_none() && Haze::of(LANDMARK_H - 0.1).is_none());
        assert_eq!(Haze::of(50.0).map(|h| h.lift), Some(25.0));
        assert_eq!(Haze::of(330.0).map(|h| h.lift), Some(LIFT_MAX));
    }

    #[test]
    fn far_away_the_foot_melts_into_the_ground_and_the_top_stays() {
        for top in [44.0, 50.0, 330.0] {
            let haze = Haze::of(top).expect("repère");
            for dist in [700.0, 2300.0, 5000.0] {
                assert_eq!(fogged(haze, 0.0, 3.0, dist), 1.0, "pied à {dist} m");
                let summit = fogged(haze, top, 3.0, dist);
                assert!(summit <= VEIL + 1e-4, "sommet à {dist} m : {summit}");
            }
        }
    }

    /// D'un avion, un monument plus bas que l'œil se voit devant le sol : il s'efface comme lui. Et
    /// d'une tour à peine plus haute, il ne reste pas un bout de toit en plein ciel.
    #[test]
    fn from_above_nothing_hangs_in_the_sky() {
        let hidden = |haze: Haze, top: i32, eye: f32| {
            (0..=top).all(|y| fogged(haze, y as f32, eye, 5500.0) == 1.0)
        };
        let arch = Haze::of(50.0).expect("repère");
        let tower = Haze::of(330.0).expect("repère");
        assert!(hidden(arch, 50, 40.0) && hidden(arch, 50, 150.0));
        assert!(hidden(tower, 330, 220.0) && fogged(tower, 330.0, 100.0, 1500.0) < 0.6);
        assert!(fogged(tower, 330.0, 60.0, 2000.0) <= VEIL + 1e-4);
        let hills = Haze::relief(35.0);
        assert!(hidden(hills, 245, 60.0));
        assert_eq!(fogged(hills, 35.0, 3.0, 5500.0), 0.0);
        assert_eq!(fogged(hills, 0.0, 3.0, 5500.0), 1.0);
    }

    /// Brouillard court (qualité Basse) : au bout de l'avenue, l'arche reste ; du poste de pilotage
    /// d'un avion au sol, le vide sous elle est plus haut qu'elle, et elle s'efface.
    #[test]
    fn a_short_fog_leaves_no_monument_above_a_void() {
        let arch = Haze::of(50.0).expect("repère");
        let summit = |eye: f32, dist: f32, end: f32| {
            let fog = [end * 0.5, end];
            fog_distance(arch, 50.0, eye, dist, fog) / end
        };
        assert!(summit(3.0, 1900.0, 150.0) < 0.75, "avenue, Basse");
        assert_eq!(summit(7.0, 2100.0, 150.0), 1.0, "piste, Basse");
        assert!(summit(7.0, 2100.0, 600.0) < 0.75, "piste, Haute");
    }

    #[test]
    fn haze_only_ever_lifts_with_height() {
        let haze = Haze::of(50.0).expect("repère");
        for dist in [50.0, 300.0, 2300.0] {
            let at = |y: i32| fogged(haze, y as f32, 3.0, dist);
            let steps: Vec<f32> = (0..=50).map(at).collect();
            assert!(steps.windows(2).all(|w| w[1] <= w[0] + 1e-5));
            // Pas de bord net entre la brume et le ciel clair.
            assert!(steps.windows(2).all(|w| w[0] - w[1] < 0.06), "{steps:?}");
        }
    }

    #[test]
    fn up_close_nothing_changes() {
        let haze = Haze::of(330.0).expect("repère");
        for y in [0.0, 20.0, 330.0] {
            assert_eq!(fog_distance(haze, y, 3.0, 200.0, FOG), 200.0);
        }
    }
}
