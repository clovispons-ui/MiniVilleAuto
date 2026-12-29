//! Ciel, soleil et lune selon l'heure et la pluie (P30) : fonctions pures, sans Bevy.
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Équinoxe : le soleil se lève plein
//! est à 6 h, culmine au sud à 12 h (53° de hauteur) et se couche plein ouest à 18 h.

use std::f32::consts::PI;

/// État du ciel à un instant donné.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sky {
    /// Direction unitaire vers la lumière qui projette les ombres (soleil, ou lune la nuit),
    /// toujours au-dessus de l'horizon.
    pub light_dir: [f32; 3],
    pub light_color: [f32; 3],
    /// Éclairement de la lumière directionnelle (lux).
    pub lux: f32,
    pub ambient_color: [f32; 3],
    pub ambient: f32,
    /// Couleur du ciel à l'horizon, reprise par le brouillard.
    pub sky: [f32; 3],
    /// Couleur du ciel au zénith (dôme de `dome.rs`).
    pub zenith: [f32; 3],
    /// 0 en plein jour, 1 en pleine nuit : pilote les fenêtres, enseignes et phares.
    pub night: f32,
    /// Multiplicateur de la distance du brouillard (la pluie raccourcit la vue).
    pub fog_scale: f32,
    /// Éclat du disque (soleil ou lune) : 0 au moment où l'un remplace l'autre.
    pub disc: f32,
}

struct Stop {
    /// Hauteur du soleil (sinus de l'élévation).
    y: f32,
    sky: [f32; 3],
    zenith: [f32; 3],
    light: [f32; 3],
    lux: f32,
    amb: [f32; 3],
    amb_b: f32,
    night: f32,
}

const MOON: [f32; 3] = [0.55, 0.65, 1.0];
/// Sous cette hauteur du soleil, c'est la lune (côté opposé du ciel) qui éclaire.
const MOON_BELOW: f32 = -0.10;
/// La lumière s'éteint et revient sur cette hauteur, de part et d'autre du relais.
const RELAY: f32 = 0.06;
/// Hauteur minimale de la lumière : évite des ombres rasantes infinies et un éclairage par-dessous.
const MIN_LIGHT_Y: f32 = 0.05;

/// La nuit est une nuit de cinéma, bien plus claire que la vraie : les lampadaires ne bordent que les
/// rues, et sans cette ambiante les places, les jardins et les quais seraient noirs.
const STOPS: [Stop; 8] = [
    Stop {
        y: -0.30,
        sky: [0.125, 0.125, 0.175],
        zenith: [0.030, 0.045, 0.105],
        light: MOON,
        lux: 1300.0,
        amb: [0.60, 0.66, 0.90],
        amb_b: 500.0,
        night: 1.0,
    },
    Stop {
        y: -0.10,
        sky: [0.150, 0.140, 0.200],
        zenith: [0.035, 0.050, 0.125],
        light: MOON,
        lux: 1300.0,
        amb: [0.62, 0.65, 0.88],
        amb_b: 500.0,
        night: 0.95,
    },
    Stop {
        y: -0.05,
        sky: [0.36, 0.24, 0.27],
        zenith: [0.07, 0.09, 0.22],
        light: [1.0, 0.45, 0.25],
        lux: 1400.0,
        amb: [0.68, 0.63, 0.82],
        amb_b: 500.0,
        night: 0.7,
    },
    Stop {
        y: 0.0,
        sky: [0.86, 0.54, 0.38],
        zenith: [0.17, 0.23, 0.42],
        light: [1.0, 0.55, 0.25],
        lux: 2500.0,
        amb: [0.80, 0.70, 0.82],
        amb_b: 500.0,
        night: 0.35,
    },
    Stop {
        y: 0.12,
        sky: [0.84, 0.74, 0.64],
        zenith: [0.25, 0.40, 0.64],
        light: [1.0, 0.76, 0.52],
        lux: 6000.0,
        amb: [0.80, 0.81, 0.92],
        amb_b: 540.0,
        night: 0.05,
    },
    Stop {
        y: 0.45,
        sky: [0.70, 0.79, 0.88],
        zenith: [0.19, 0.39, 0.70],
        light: [1.0, 0.94, 0.83],
        lux: 10000.0,
        amb: [0.91, 0.94, 1.0],
        amb_b: 640.0,
        night: 0.0,
    },
    Stop {
        y: 0.8,
        sky: [0.70, 0.79, 0.88],
        zenith: [0.19, 0.39, 0.70],
        light: [1.0, 0.94, 0.83],
        lux: 10000.0,
        amb: [0.91, 0.94, 1.0],
        amb_b: 640.0,
        night: 0.0,
    },
    Stop {
        y: 1.0,
        sky: [0.70, 0.79, 0.88],
        zenith: [0.19, 0.39, 0.70],
        light: [1.0, 0.94, 0.83],
        lux: 10000.0,
        amb: [0.91, 0.94, 1.0],
        amb_b: 640.0,
        night: 0.0,
    },
];

/// Direction unitaire vers le soleil à l'heure `hours` (peut passer sous l'horizon).
pub fn sun_dir(hours: f32) -> [f32; 3] {
    let t = (hours - 6.0) / 12.0 * PI;
    [t.cos(), t.sin() * 0.8, t.sin() * 0.6]
}

/// Courbe douce de 0 à 1, bornée.
fn smoothstep(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// Ciel à l'heure `hours`, avec une pluie d'intensité `rain` (0 à 1).
pub fn sky_at(hours: f32, rain: f32) -> Sky {
    let rain = rain.clamp(0.0, 1.0);
    let sun = sun_dir(hours);
    let y = sun[1];
    let k = STOPS
        .windows(2)
        .position(|w| y < w[1].y)
        .unwrap_or(STOPS.len() - 2);
    let (a, b) = (&STOPS[k], &STOPS[k + 1]);
    let t = ((y - a.y) / (b.y - a.y)).clamp(0.0, 1.0);
    let mut sky = lerp3(a.sky, b.sky, t);
    let mut lux = a.lux + (b.lux - a.lux) * t;
    let mut ambient = a.amb_b + (b.amb_b - a.amb_b) * t;
    let night = a.night + (b.night - a.night) * t;
    // Pluie : ciel gris et plus sombre, soleil voilé, ambiante un peu relevée (lumière diffuse).
    // La nuit, c'est l'inverse : les nuages renvoient les lumières de la ville. Le sol mouillé, plus
    // sombre, a besoin de cette lumière pour rester visible.
    let grey = (sky[0] + sky[1] + sky[2]) / 3.0 * (0.75 + 0.55 * night);
    sky = lerp3(sky, [grey; 3], 0.75 * rain);
    let zenith = lerp3(lerp3(a.zenith, b.zenith, t), [grey * 0.8; 3], 0.85 * rain);
    lux *= 1.0 - (0.9 - 0.3 * night) * rain;
    ambient *= 1.0 + (0.35 + 0.75 * night) * rain;

    // Soleil et lune se relaient d'un horizon à l'autre : la lumière s'éteint au passage.
    let relay = smoothstep((y - MOON_BELOW).abs() / RELAY);
    lux *= relay;
    let dir = if y > MOON_BELOW { sun } else { sun.map(|c| -c) };
    let mut d = [dir[0], dir[1].max(MIN_LIGHT_Y), dir[2]];
    let len = d.iter().map(|c| c * c).sum::<f32>().sqrt();
    d = d.map(|c| c / len);
    Sky {
        light_dir: d,
        light_color: lerp3(a.light, b.light, t),
        lux,
        ambient_color: lerp3(a.amb, b.amb, t),
        ambient,
        sky,
        zenith,
        night,
        fog_scale: 1.0 - 0.4 * rain,
        disc: relay,
    }
}

/// Part d'heure dorée (0 à 1) : 1 quand le soleil frôle l'horizon, 0 en plein jour et la nuit.
pub fn golden_hour(hours: f32) -> f32 {
    let ramp = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let y = sun_dir(hours)[1];
    ramp(-0.10, 0.02, y) * (1.0 - ramp(0.12, 0.42, y))
}

/// Le ciel de `sky_at`, avec en Cinéma une heure dorée plus marquée : horizon orangé, zénith
/// violet, soleil bas plus fort et plus chaud. Midi et la nuit ne changent pas.
pub fn sky_for(hours: f32, rain: f32, cinema: bool) -> Sky {
    let mut s = sky_at(hours, rain);
    if !cinema {
        return s;
    }
    let g = golden_hour(hours) * (1.0 - rain.clamp(0.0, 1.0));
    s.sky = lerp3(s.sky, [1.0, 0.58, 0.36], 0.55 * g);
    s.zenith = lerp3(s.zenith, [0.26, 0.26, 0.50], 0.55 * g);
    // Jamais plus froid que le soleil de `sky_at`, déjà très orangé à l'horizon.
    let warm = [1.0, s.light_color[1].min(0.56), s.light_color[2].min(0.26)];
    s.light_color = lerp3(s.light_color, warm, 0.45 * g);
    s.ambient_color = lerp3(s.ambient_color, [0.78, 0.68, 0.88], 0.45 * g);
    s.lux *= 1.0 + 0.6 * g;
    s.ambient *= 1.0 - 0.15 * g;
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: [f32; 3]) -> f32 {
        0.3 * c[0] + 0.6 * c[1] + 0.1 * c[2]
    }

    #[test]
    fn sun_follows_the_day() {
        let (rise, noon, set, mid) = (sun_dir(6.0), sun_dir(12.0), sun_dir(18.0), sun_dir(0.0));
        assert!(
            rise[0] > 0.99 && rise[1].abs() < 1e-5,
            "lever plein est : {rise:?}"
        );
        assert!(
            set[0] < -0.99 && set[1].abs() < 1e-5,
            "coucher plein ouest : {set:?}"
        );
        assert!(noon[1] > 0.79 && noon[2] > 0.5, "culmine au sud : {noon:?}");
        assert!(mid[1] < -0.79);
        for h in [0.0, 3.3, 9.0, 15.5, 21.7] {
            let d = sun_dir(h);
            assert!((d.iter().map(|c| c * c).sum::<f32>() - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn the_golden_hour_only_touches_sunrise_and_sunset() {
        assert!(golden_hour(18.0) > 0.9 && golden_hour(6.0) > 0.9);
        assert!(golden_hour(12.0) == 0.0 && golden_hour(0.0) == 0.0);
        for h in [12.0, 0.0, 22.0] {
            assert_eq!(sky_for(h, 0.0, true), sky_at(h, 0.0), "{h} h");
        }
        let (plain, gold) = (sky_for(18.0, 0.0, false), sky_for(18.0, 0.0, true));
        assert_eq!(plain, sky_at(18.0, 0.0));
        let warmth = |s: &Sky| s.light_color[0] / s.light_color[2];
        assert!(gold.lux > plain.lux && warmth(&gold) >= warmth(&plain));
        // Sous la pluie, pas de coucher de soleil.
        assert_eq!(sky_for(18.0, 1.0, true), sky_at(18.0, 1.0));
        // Pas de saut d'une minute à l'autre.
        for i in 0..1440 {
            let (a, b) = (
                golden_hour(i as f32 / 60.0),
                golden_hour((i + 1) as f32 / 60.0),
            );
            assert!((a - b).abs() < 0.05, "saut à la minute {i}");
        }
    }

    #[test]
    fn day_is_bright_blue_night_is_dark_and_dusk_is_orange() {
        let (noon, night, dusk) = (sky_at(12.0, 0.0), sky_at(0.0, 0.0), sky_at(18.0, 0.0));
        assert!(noon.lux > 9000.0 && noon.night == 0.0);
        assert!(noon.sky[2] > noon.sky[0], "ciel bleu à midi");
        assert!(night.lux < 0.2 * noon.lux && night.night > 0.99);
        assert!(lum(night.sky) < 0.15 && lum(noon.sky) > 0.5);
        assert!(
            dusk.sky[0] > dusk.sky[2],
            "ciel orangé au coucher : {:?}",
            dusk.sky
        );
        assert!(dusk.night > 0.2 && dusk.night < 0.5);
    }

    /// Loin de tout lampadaire, il reste de quoi voir où l'on marche, à toute heure.
    #[test]
    fn no_hour_is_too_dark_to_play() {
        for i in 0..=240 {
            for rain in [0.0, 1.0] {
                let s = sky_at(i as f32 * 0.1, rain);
                assert!(s.ambient >= 450.0, "{} h : {}", i as f32 * 0.1, s.ambient);
            }
        }
    }

    #[test]
    fn light_is_always_above_the_horizon_and_unit() {
        for i in 0..=240 {
            let s = sky_at(i as f32 * 0.1, 0.0);
            assert!(s.light_dir[1] >= MIN_LIGHT_Y / 1.01);
            let len = s.light_dir.iter().map(|c| c * c).sum::<f32>().sqrt();
            assert!((len - 1.0).abs() < 1e-4);
            assert!((0.0..=1.0).contains(&s.night));
        }
    }

    #[test]
    fn sky_is_continuous_across_the_day_and_midnight() {
        let mut prev = sky_at(0.0, 0.0);
        let mut h = 0.0;
        while h < 24.0 {
            h += 0.02; // 1,2 min de jeu
            let s = sky_at(h, 0.0);
            assert!(
                (lum(s.sky) - lum(prev.sky)).abs() < 0.03,
                "saut du ciel à {h} h"
            );
            assert!((s.lux - prev.lux).abs() < 500.0, "saut de lumière à {h} h");
            prev = s;
        }
        let (a, b) = (sky_at(23.999, 0.0), sky_at(0.0, 0.0));
        assert!((a.lux - b.lux).abs() < 1.0 && (lum(a.sky) - lum(b.sky)).abs() < 1e-3);
    }

    #[test]
    fn rain_dims_greys_and_shortens_the_view() {
        let (dry, wet) = (sky_at(12.0, 0.0), sky_at(12.0, 1.0));
        assert!(wet.lux < dry.lux * 0.5);
        assert!(
            wet.sky[2] - wet.sky[0] < dry.sky[2] - dry.sky[0],
            "moins bleu"
        );
        assert!(wet.fog_scale < 0.7 && dry.fog_scale == 1.0);
        assert_eq!(sky_at(12.0, 7.0), wet, "pluie bornée à 1");
    }
}
