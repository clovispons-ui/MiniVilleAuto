//! Carte d'environnement (P57) : un ciel HDRI (Poly Haven, CC0) converti en cubemap puis
//! pré-filtré une seule fois sur le CPU au chargement (lumière diffuse 32 × 32 et reflets flous
//! par niveau de rugosité). Il donne les reflets du ciel sur les vitres et les carrosseries, et
//! une lumière ambiante qui vient d'en haut. En Cinéma, elle est allumée d'office, sauf sur une carte
//! Intel (voir `EnvGate` : bug du pilote sur l'Iris Xe). En Haute et Ultra, seulement avec `--env`.
//!
//! Pourquoi pas `GeneratedEnvironmentMapLight` de Bevy ? Il refiltre la carte sur le GPU à chaque
//! image (il est fait pour des sondes de reflet temps réel) : -4 fps sur l'Iris Xe, et la carte
//! graphique a fini par « perdre le périphérique » (DeviceLost) pendant le banc.
//!
//! Notre ciel de P30 (`sky_at`) reste le maître : la carte ne fait que s'allumer et s'éteindre
//! avec lui (`intensity` suit la luminosité ambiante). Les conversions sont des fonctions pures,
//! testées.

use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::light::EnvironmentMapLight;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::renderer::RenderAdapterInfo;

use super::Weather;
use super::sky::sky_for;
use crate::core::TimeOfDay;
use crate::map::{Quality, cinema_on, hdr_on};

/// Le ciel HDRI (image panoramique 2:1, valeurs linéaires).
const SKY_PATH: &str = "hdri/kloofendal_48d_partly_cloudy_puresky_1k.hdr";
/// Côté de la face la plus fine des reflets (puissance de deux) : 64, 32, 16, 8, 4, 2, 1 donnent
/// 7 niveaux de rugosité. Le ciel est doux : 64 suffit.
const SPECULAR_SIZE: u32 = 64;
/// Côté de la carte de lumière diffuse.
const DIFFUSE_SIZE: u32 = 32;
/// Côté des faces servant d'échantillons au filtrage (1536 directions).
const SAMPLE_FACE: u32 = 16;
/// Les valeurs plus fortes sont rabotées : sans cela, le disque du soleil du panorama créerait un
/// faux reflet de soleil, à une position qui n'est pas celle de notre soleil.
const MAX_RADIANCE: f32 = 6.0;
/// Intensité de la carte = ce facteur × luminosité ambiante du ciel de P30 (cd/m²).
const ENV_GAIN: f32 = 3.0;
/// En Cinéma, la carte éclaire moins : dans une rue, les immeubles cachent la moitié du ciel, ce que
/// la carte ignore. Plus fort, les murs à l'ombre deviennent blancs.
const ENV_GAIN_CINEMA: f32 = 1.2;
/// Part de cette carte retirée en pleine nuit : l'ambiante du jeu y est déjà relevée, et les deux
/// ensemble feraient de la nuit un jour gris.
const ENV_NIGHT_CUT: f32 = 0.6;
/// Part de la couleur du ciel dans la teinte de la carte (le reste est neutre) : à 1, les murs à
/// l'ombre virent au bleu.
const TINT_SHARE: f32 = 0.55;
/// Avec la carte, la lumière ambiante plate de P30 est réduite d'autant en Haute et Ultra.
pub const AMBIENT_SCALE: f32 = 0.5;

/// Écart de teinte à partir duquel les cubemaps sont recolorées (l'heure dorée dure des minutes).
const TINT_STEP: f32 = 0.03;
/// Identifiant du fabricant Intel sur le bus PCI.
const INTEL: u32 = 0x8086;

/// Poignée du panorama, puis (une fois filtrées) des deux cubemaps.
#[derive(Resource)]
struct SkyImages {
    panorama: Handle<Image>,
    maps: Option<(Handle<Image>, Handle<Image>)>,
    /// Valeurs filtrées (diffuse, reflets) et couleur moyenne du ciel, avant la teinte de l'heure.
    raw: Option<(Vec<f32>, Vec<f32>, Vec3)>,
    /// Teinte déjà appliquée.
    tint: Vec3,
    /// Le chargement a échoué : on n'essaie plus.
    failed: bool,
}

/// Dit si la carte d'environnement est permise. Sur l'Iris Xe (Mesa), un `EnvironmentMapLight` combiné à
/// la cible HDR (`Hdr`, donc Haute et Ultra) fait « perdre le périphérique » (DeviceLost) en
/// quelques secondes. Le plantage ne dépend ni de la carte, ni de son intensité, ni de SSAO, du
/// bloom ou de la passe look : `Hdr` seul avec la carte suffit. Sans `Hdr` (Moyenne), ça passe.
///
/// Donc : `--env` force la carte partout, `--no-env` la coupe, et sans option elle ne s'allume qu'en
/// Cinéma, sur une carte graphique connue qui n'est pas d'Intel.
#[derive(Resource, Default, Clone, Copy)]
pub struct EnvGate {
    forced: bool,
    cinema: bool,
}

impl EnvGate {
    fn new(forced: bool, refused: bool, vendor: Option<u32>) -> Self {
        Self {
            forced: forced && !refused,
            cinema: !refused && vendor.is_some_and(|v| v != INTEL),
        }
    }

    pub fn on(self, q: Quality) -> bool {
        hdr_on(q) && (self.forced || (self.cinema && cinema_on(q)))
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<EnvGate>()
        .add_systems(Startup, open_gate)
        .add_systems(
            Update,
            (load_panorama, build_cubemaps, tint_cubemaps, apply_env).chain(),
        );
}

fn open_gate(mut gate: ResMut<EnvGate>, adapter: Option<Res<RenderAdapterInfo>>) {
    let has = |flag: &str| std::env::args().any(|a| a == flag);
    *gate = EnvGate::new(has("--env"), has("--no-env"), adapter.map(|a| a.vendor));
}

/// Charge le panorama la première fois qu'on en a besoin.
fn load_panorama(
    mut commands: Commands,
    assets: Res<AssetServer>,
    (gate, quality): (Res<EnvGate>, Res<Quality>),
    sky: Option<Res<SkyImages>>,
) {
    if sky.is_some() || !gate.on(*quality) {
        return;
    }
    commands.insert_resource(SkyImages {
        raw: None,
        tint: Vec3::ONE,
        panorama: assets.load(SKY_PATH),
        maps: None,
        failed: false,
    });
}

/// Direction (non normalisée) du texel `(x, y)` de la face `face`, dans la convention des
/// cubemaps de Vulkan et wgpu : faces +X, -X, +Y, -Y, +Z, -Z ; `u` vers la droite, `v` vers le bas.
pub fn face_direction(face: usize, x: u32, y: u32, size: u32) -> Vec3 {
    let u = (x as f32 + 0.5) / size as f32 * 2.0 - 1.0;
    let v = (y as f32 + 0.5) / size as f32 * 2.0 - 1.0;
    match face {
        0 => Vec3::new(1.0, -v, -u),
        1 => Vec3::new(-1.0, -v, u),
        2 => Vec3::new(u, 1.0, v),
        3 => Vec3::new(u, -1.0, -v),
        4 => Vec3::new(u, -v, 1.0),
        _ => Vec3::new(-u, -v, -1.0),
    }
}

/// Coordonnées `(u, v)` dans un panorama équirectangulaire (0 à 1) de la direction `d` : le haut
/// de l'image est le zénith (+Y), le milieu est l'horizon.
pub fn equirect_uv(d: Vec3) -> (f32, f32) {
    let d = d.normalize_or(Vec3::Y);
    let lon = d.x.atan2(-d.z); // -PI à PI, 0 vers -Z
    let lat = d.y.clamp(-1.0, 1.0).acos(); // 0 au zénith, PI au nadir
    (lon / TAU + 0.5, lat / PI)
}

/// Échantillon (plus proche voisin, longitude bouclée) du panorama `rgb` de `w` × `h` pixels.
fn sample(rgb: &[[f32; 3]], w: usize, h: usize, uv: (f32, f32)) -> [f32; 3] {
    let x = ((uv.0 * w as f32) as usize).min(w - 1);
    let y = ((uv.1 * h as f32) as usize).min(h - 1);
    rgb[y * w + x]
}

/// Convertit un panorama équirectangulaire en cubemap : 6 faces de `size` × `size` pixels en
/// RGBA `f32` (alpha 1), chaque valeur bornée à `max`.
pub fn equirect_to_cube(rgb: &[[f32; 3]], w: usize, h: usize, size: u32, max: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(6 * (size * size) as usize * 4);
    for face in 0..6 {
        for y in 0..size {
            for x in 0..size {
                let c = sample(rgb, w, h, equirect_uv(face_direction(face, x, y, size)));
                out.extend([c[0].min(max), c[1].min(max), c[2].min(max), 1.0]);
            }
        }
    }
    out
}

/// Nombre flottant 16 bits (IEEE 754 demi-précision) de `x`. Valeurs trop grandes : le plus grand
/// fini ; trop petites : zéro (le ciel n'a ni l'un ni l'autre, car `equirect_to_cube` borne tout).
pub fn f32_to_f16(x: f32) -> u16 {
    let b = x.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    if exp >= 31 {
        return sign | 0x7bff;
    }
    if exp <= 0 {
        return sign;
    }
    sign | ((exp as u16) << 10) | ((b & 0x7f_ffff) >> 13) as u16
}

/// Un échantillon du ciel : direction unitaire, couleur, angle solide relatif.
struct Texel {
    dir: Vec3,
    rgb: [f32; 3],
    weight: f32,
}

/// Le ciel en basse résolution (6 faces de `face` × `face`), avec l'angle solide de chaque texel.
fn sky_samples(rgb: &[[f32; 3]], w: usize, h: usize, face: u32, max: f32) -> Vec<Texel> {
    let cube = equirect_to_cube(rgb, w, h, face, max);
    let mut out = Vec::with_capacity(cube.len() / 4);
    for (i, p) in cube.as_chunks::<4>().0.iter().enumerate() {
        let (f, rest) = (i / (face * face) as usize, i % (face * face) as usize);
        let (x, y) = ((rest % face as usize) as u32, (rest / face as usize) as u32);
        let d = face_direction(f, x, y, face);
        // Un texel d'un cube voit un angle solide proportionnel à (1 + u² + v²)^-1,5 = 1 / |d|³.
        out.push(Texel {
            dir: d.normalize(),
            rgb: [p[0], p[1], p[2]],
            weight: d.length().powi(-3),
        });
    }
    out
}

/// Moyenne du ciel autour de `n`, pondérée par `max(0, n·l)^k` (k = 1 : cosinus, la lumière
/// diffuse ; k grand : un lobe étroit, un reflet net).
fn lobe(samples: &[Texel], n: Vec3, k: f32) -> [f32; 3] {
    let (mut sum, mut total) = ([0.0f32; 3], 0.0f32);
    for t in samples {
        let c = n.dot(t.dir).max(0.0);
        if c > 0.0 {
            let w = t.weight * if k == 1.0 { c } else { c.powf(k) };
            for (s, rgb) in sum.iter_mut().zip(t.rgb) {
                *s += rgb * w;
            }
            total += w;
        }
    }
    if total > 0.0 {
        sum.map(|v| v / total)
    } else {
        [0.0; 3]
    }
}

/// Lumière diffuse : cubemap `size` × `size`, 6 faces, RGBA `f32`.
fn diffuse_cube(samples: &[Texel], size: u32) -> Vec<f32> {
    let mut out = Vec::new();
    for face in 0..6 {
        for y in 0..size {
            for x in 0..size {
                let c = lobe(samples, face_direction(face, x, y, size).normalize(), 1.0);
                out.extend([c[0], c[1], c[2], 1.0]);
            }
        }
    }
    out
}

/// Nombre de niveaux de la chaîne de reflets : de `base` à 1 pixel.
pub fn mip_count(base: u32) -> u32 {
    base.ilog2() + 1
}

/// Exposant du lobe pour la rugosité perceptuelle `r` (0 à 1) : GGX `alpha = r²`, approché par un
/// lobe `cos^k` de même largeur (`k = 2 / alpha² - 2`).
pub fn lobe_exponent(r: f32) -> f32 {
    let alpha = (r * r).max(0.02);
    (2.0 / (alpha * alpha) - 2.0).max(1.0)
}

/// Reflets : toutes les faces, tous les niveaux, dans l'ordre d'envoi au GPU (face par face, et
/// pour chaque face du niveau le plus fin au plus grossier), RGBA `f32`. Le niveau `i` a la
/// rugosité perceptuelle `i / (niveaux - 1)`, comme le filtrage de Bevy.
fn specular_chain(
    rgb: &[[f32; 3]],
    w: usize,
    h: usize,
    samples: &[Texel],
    base: u32,
    max: f32,
) -> Vec<f32> {
    let levels = mip_count(base);
    let mut out = Vec::new();
    for face in 0..6 {
        for level in 0..levels {
            let size = base >> level;
            let r = level as f32 / (levels - 1).max(1) as f32;
            let k = lobe_exponent(r);
            for y in 0..size {
                for x in 0..size {
                    let d = face_direction(face, x, y, size).normalize();
                    let c = if level == 0 {
                        let c = sample(rgb, w, h, equirect_uv(d));
                        [c[0].min(max), c[1].min(max), c[2].min(max)]
                    } else {
                        lobe(samples, d, k)
                    };
                    out.extend([c[0], c[1], c[2], 1.0]);
                }
            }
        }
    }
    out
}

fn half_bytes(data: &[f32]) -> Vec<u8> {
    data.iter()
        .flat_map(|&f| f32_to_f16(f).to_le_bytes())
        .collect()
}

/// Une cubemap RGBA 16 bits flottants de `size` × `size`, `mips` niveaux, avec ses données.
fn cube_image(size: u32, mips: u32, data: &[f32]) -> Image {
    let first = (size * size * 6) as usize * 4;
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        // Un seul niveau ici (l'assertion de `Image::new` compte un seul niveau) ; la chaîne
        // complète est posée juste après.
        half_bytes(&data[..first.min(data.len())]),
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(half_bytes(data));
    image.texture_descriptor.mip_level_count = mips;
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        mip_level_count: Some(mips),
        ..default()
    });
    image
}

/// Quand le panorama est chargé, calcule une fois les deux cubemaps filtrées.
fn build_cubemaps(sky: Option<ResMut<SkyImages>>, mut images: ResMut<Assets<Image>>) {
    let Some(mut sky) = sky else { return };
    if sky.maps.is_some() || sky.failed {
        return;
    }
    let Some(pano) = images.get(&sky.panorama) else {
        return;
    };
    let (w, h) = (pano.width() as usize, pano.height() as usize);
    let floats: Vec<f32> = pano
        .data
        .as_deref()
        .unwrap_or_default()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    // Le chargeur HDR de Bevy donne du RGBA en 32 bits flottants.
    if floats.len() != w * h * 4 {
        warn!("ciel HDRI illisible : pas de carte d'environnement");
        sky.failed = true;
        return;
    }
    let rgb: Vec<[f32; 3]> = floats
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let samples = sky_samples(&rgb, w, h, SAMPLE_FACE, MAX_RADIANCE);
    let soft = diffuse_cube(&samples, DIFFUSE_SIZE);
    let diffuse = cube_image(DIFFUSE_SIZE, 1, &soft);
    let chain = specular_chain(&rgb, w, h, &samples, SPECULAR_SIZE, MAX_RADIANCE);
    let specular = cube_image(SPECULAR_SIZE, mip_count(SPECULAR_SIZE), &chain);
    sky.maps = Some((images.add(diffuse), images.add(specular)));
    let mean = Vec3::from(lobe(&samples, Vec3::Y, 1.0));
    sky.raw = Some((soft, chain, mean));
}

fn luma(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722)).max(1e-4)
}

/// Facteur qui donne à un ciel de couleur moyenne `mean` la teinte `hue`, à luminosité égale.
fn tint_for(mean: Vec3, hue: Vec3) -> Vec3 {
    (hue / luma(hue)) * (luma(mean) / mean.max(Vec3::splat(1e-3)))
}

/// Recolore les cubemaps selon le ciel de l'heure : bleu à midi, orangé au couchant.
fn tint_cubemaps(
    sky: Option<ResMut<SkyImages>>,
    mut images: ResMut<Assets<Image>>,
    (gate, quality): (Res<EnvGate>, Res<Quality>),
    (tod, weather): (Res<TimeOfDay>, Res<Weather>),
) {
    let Some(mut sky) = sky.filter(|_| gate.on(*quality)) else {
        return;
    };
    let s = sky_for(tod.hours, weather.rain, cinema_on(*quality));
    let linear = |c: [f32; 3]| Color::srgb(c[0], c[1], c[2]).to_linear().to_vec3();
    let hue = linear(s.sky).lerp(linear(s.zenith), 0.5);
    let hue = Vec3::splat(luma(hue)).lerp(hue, TINT_SHARE);
    let sky = sky.bypass_change_detection();
    let (Some((soft, chain, mean)), Some((diffuse, specular))) = (&sky.raw, &sky.maps) else {
        return;
    };
    let tint = tint_for(*mean, hue);
    if (tint - sky.tint).abs().max_element() < TINT_STEP {
        return;
    }
    let paint = |data: &[f32]| -> Vec<f32> {
        data.as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0] * tint.x, p[1] * tint.y, p[2] * tint.z, 1.0])
            .collect()
    };
    let soft = cube_image(DIFFUSE_SIZE, 1, &paint(soft));
    let sharp = cube_image(SPECULAR_SIZE, mip_count(SPECULAR_SIZE), &paint(chain));
    for (handle, image) in [(diffuse, soft), (specular, sharp)] {
        if images.insert(handle.id(), image).is_err() {
            return;
        }
    }
    sky.tint = tint;
}

/// Pose, règle ou retire la carte d'environnement sur la caméra selon la qualité et l'heure.
fn apply_env(
    mut commands: Commands,
    sky: Option<Res<SkyImages>>,
    (gate, quality): (Res<EnvGate>, Res<Quality>),
    tod: Res<TimeOfDay>,
    weather: Res<Weather>,
    mut cameras: Query<(Entity, Option<&mut EnvironmentMapLight>), crate::core::MainCamera>,
) {
    let Some(sky) = sky else { return };
    let gain = if cinema_on(*quality) {
        ENV_GAIN_CINEMA
    } else {
        ENV_GAIN
    };
    let s = sky_for(tod.hours, weather.rain, cinema_on(*quality));
    let intensity = gain * s.ambient * (1.0 - ENV_NIGHT_CUT * s.night);
    for (camera, env) in &mut cameras {
        let on = gate.on(*quality);
        match (on, sky.maps.as_ref(), env) {
            (true, Some(_), Some(mut env)) => env.intensity = intensity,
            (true, Some((diffuse, specular)), None) => {
                commands.entity(camera).insert(EnvironmentMapLight {
                    diffuse_map: diffuse.clone(),
                    specular_map: specular.clone(),
                    intensity,
                    ..default()
                });
            }
            (false, _, Some(_)) => {
                commands.entity(camera).remove::<EnvironmentMapLight>();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Panorama 8 × 4 : ciel rouge en haut (zénith), vert à l'horizon, bleu en bas.
    fn pano() -> Vec<[f32; 3]> {
        let mut v = Vec::new();
        for y in 0..4 {
            for _ in 0..8 {
                v.push(match y {
                    0 => [1.0, 0.0, 0.0],
                    1 | 2 => [0.0, 1.0, 0.0],
                    _ => [0.0, 0.0, 1.0],
                });
            }
        }
        v
    }

    #[test]
    fn the_gate_refuses_intel_in_cinema() {
        let nvidia = EnvGate::new(false, false, Some(0x10de));
        assert!(nvidia.on(Quality::Cinema) && !nvidia.on(Quality::High));
        assert!(!EnvGate::new(false, false, Some(INTEL)).on(Quality::Cinema));
        assert!(!EnvGate::new(false, false, None).on(Quality::Cinema));
        assert!(EnvGate::new(true, false, Some(INTEL)).on(Quality::High));
        assert!(!EnvGate::new(true, true, Some(0x10de)).on(Quality::Cinema));
    }

    #[test]
    fn the_tint_changes_the_hue_not_the_brightness() {
        let mean = Vec3::new(0.4, 0.6, 1.0);
        let hue = Vec3::new(1.0, 0.5, 0.2);
        let out = mean * tint_for(mean, hue);
        assert!((luma(out) - luma(mean)).abs() < 1e-3);
        assert!((out / luma(out) - hue / luma(hue)).abs().max_element() < 1e-3);
    }

    #[test]
    fn equirect_poles_and_horizon() {
        assert!(equirect_uv(Vec3::Y).1 < 0.01, "zénith en haut de l'image");
        assert!(equirect_uv(Vec3::NEG_Y).1 > 0.99, "nadir en bas");
        assert!(
            (equirect_uv(Vec3::X).1 - 0.5).abs() < 1e-4,
            "horizon au milieu"
        );
        // Le tour complet de l'horizon couvre toute la largeur.
        let (a, b) = (equirect_uv(Vec3::NEG_Z).0, equirect_uv(Vec3::Z).0);
        assert!((a - 0.5).abs() < 1e-4 && (b - 0.0).abs().min((b - 1.0).abs()) < 1e-3);
    }

    #[test]
    fn face_centers_look_along_their_axis() {
        let s = 4;
        for (face, axis) in [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ]
        .into_iter()
        .enumerate()
        {
            let d = face_direction(face, s / 2, s / 2, s).normalize();
            assert!(d.dot(axis) > 0.9, "face {face} : {d:?}");
        }
    }

    #[test]
    fn cube_has_sky_above_and_ground_below() {
        let size = 8;
        let cube = equirect_to_cube(&pano(), 8, 4, size, 6.0);
        assert_eq!(cube.len(), 6 * 64 * 4);
        let px = |face: usize, x: usize, y: usize| {
            let i = ((face * 64) + y * 8 + x) * 4;
            [cube[i], cube[i + 1], cube[i + 2], cube[i + 3]]
        };
        // Face +Y (indice 2) : le ciel, rouge ; face -Y (indice 3) : le sol, bleu.
        assert_eq!(px(2, 4, 4), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(px(3, 4, 4), [0.0, 0.0, 1.0, 1.0]);
        // Les quatre faces latérales, au milieu : l'horizon, vert.
        for face in [0, 1, 4, 5] {
            assert_eq!(px(face, 4, 3), [0.0, 1.0, 0.0, 1.0], "face {face}");
        }
    }

    #[test]
    fn half_floats_match_ieee() {
        for (x, bits) in [
            (0.0, 0x0000),
            (1.0, 0x3c00),
            (0.5, 0x3800),
            (6.0, 0x4600),
            (-2.0, 0xc000),
            (1.5, 0x3e00),
        ] {
            assert_eq!(f32_to_f16(x), bits, "{x}");
        }
        assert_eq!(f32_to_f16(1.0e9), 0x7bff, "trop grand : plus grand fini");
        assert_eq!(f32_to_f16(1.0e-9), 0, "trop petit : zéro");
    }

    fn uniform(rgb: [f32; 3]) -> (Vec<[f32; 3]>, Vec<Texel>) {
        let pano = vec![rgb; 32 * 16];
        let samples = sky_samples(&pano, 32, 16, 8, 6.0);
        (pano, samples)
    }

    #[test]
    fn a_uniform_sky_stays_uniform_after_filtering() {
        let (pano, samples) = uniform([0.5, 0.25, 1.0]);
        let diffuse = diffuse_cube(&samples, 4);
        assert_eq!(diffuse.len(), 6 * 16 * 4);
        for p in diffuse.as_chunks::<4>().0.iter() {
            assert!(
                (p[0] - 0.5).abs() < 1e-3
                    && (p[1] - 0.25).abs() < 1e-3
                    && (p[2] - 1.0).abs() < 1e-3
            );
        }
        let chain = specular_chain(&pano, 32, 16, &samples, 8, 6.0);
        // 8 + 4 + 2 + 1 niveaux : 64 + 16 + 4 + 1 texels par face, 6 faces, 4 valeurs chacun.
        assert_eq!(mip_count(8), 4);
        assert_eq!(chain.len(), 6 * (64 + 16 + 4 + 1) * 4);
        assert!(
            chain
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| (p[0] - 0.5).abs() < 1e-3)
        );
    }

    #[test]
    fn diffuse_light_comes_from_the_bright_half_of_the_sky() {
        // Panorama : ciel clair en haut, sol noir en bas.
        let mut pano = Vec::new();
        for y in 0..16 {
            for _ in 0..32 {
                pano.push(if y < 8 { [1.0; 3] } else { [0.0; 3] });
            }
        }
        let samples = sky_samples(&pano, 32, 16, 8, 6.0);
        let up = lobe(&samples, Vec3::Y, 1.0)[0];
        let down = lobe(&samples, Vec3::NEG_Y, 1.0)[0];
        assert!(up > 0.95 && down < 0.05, "haut {up}, bas {down}");
    }

    #[test]
    fn rougher_means_a_wider_lobe() {
        let mut prev = f32::MAX;
        for i in 0..=10 {
            let k = lobe_exponent(i as f32 / 10.0);
            assert!(k <= prev && k >= 1.0, "{i} : {k}");
            prev = k;
        }
        assert_eq!(mip_count(64), 7);
    }

    #[test]
    fn bright_values_are_clamped() {
        let bright = vec![[1000.0, 2.0, 0.5]; 32];
        let cube = equirect_to_cube(&bright, 8, 4, 2, 6.0);
        assert!(
            cube.as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[0] == 6.0 && p[1] == 2.0 && p[3] == 1.0)
        );
    }
}
