//! Lumière indirecte de la ville : relie le volume précalculé (`baked.rs`) aux matériaux.
//!
//! Avant, la lumière ambiante était la même partout : une cour profonde était aussi claire qu'une
//! grande place. Ici, chaque point reçoit la part de ciel qu'il voit vraiment (bleutée, d'en haut)
//! et la lumière renvoyée par la rue (chaude, plus forte quand le soleil tape). Le shader commun
//! est `assets/shaders/light.wesl`.
//!
//! Un matériau qui veut cette lumière implante `Lit` et s'inscrit avec `follow::<M>`. Les
//! matériaux standard (décor, arbres, toits…) passent par `LitMaterial`, voir `fine.rs`.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use mapgen::types::MapFile;

use super::baked::{Block, CELL, LAYER, bake};
use super::mansard;
use super::quality::{Quality, cinema_on};
use crate::core::TimeOfDay;
use crate::world::{Sky, Weather, env, sky_for};

/// Part de lumière renvoyée par la pierre et le bitume (linéaire) : le mélange est chaud.
const REFLECTED: [f32; 3] = [0.50, 0.44, 0.37];
/// Part des murs et du sol d'une rue que le soleil éclaire, quand il est haut.
const SUNLIT: f32 = 0.30;
/// Lumière renvoyée au plus, par rapport à l'ambiante du jeu.
const BOUNCE_MAX: f32 = 1.5;
/// Teinte du ciel : 0 = celle de l'ambiante du jeu, 1 = celle du dôme (bien plus bleue).
const SKY_HUE: f32 = 0.5;
/// Lueur de la ville la nuit : les lampadaires éclairent la brume, qui éclaire les rues et les places
/// (couleur sRGB, force par rapport à l'ambiante de la nuit, part que renvoient les murs).
const CITY_GLOW: [f32; 3] = [1.0, 0.80, 0.60];
const GLOW: f32 = 0.4;
const GLOW_BOUNCE: f32 = 0.3;
/// Écart à partir duquel les matériaux sont renvoyés à la carte graphique.
const VISIBLE: f32 = 0.012;
/// Côté maximal d'une texture 3D que toute carte graphique accepte (cases).
const MAX_SIDE: usize = 2048;
/// Part de la hauteur des combles qui cache le ciel (ils sont en pente).
const ROOF_SHARE: f32 = 0.6;

/// Réglages de `light.wesl` (même disposition que `struct Baked`).
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct BakedParams {
    /// xyz : coin bas du volume (m) ; w : 1 si le volume est prêt.
    pub min: Vec4,
    /// xyz : 1 / taille du volume (1/m) ; w : 1 si une carte du ciel éclaire déjà la scène.
    pub scale: Vec4,
    /// Lumière du ciel, puis lumière renvoyée par la rue, par rapport à l'ambiante du jeu.
    pub sky: Vec4,
    pub bounce: Vec4,
}

/// Le volume précalculé et ses réglages du moment.
#[derive(Resource, Clone)]
pub struct BakedLight {
    volume: Handle<Image>,
    params: BakedParams,
}

/// Un matériau éclairé par le volume.
pub trait Lit: Asset {
    fn light(&mut self) -> (&mut BakedParams, &mut Option<Handle<Image>>);
}

/// Matériau standard de Bevy, plus la lumière précalculée.
pub type LitMaterial = ExtendedMaterial<StandardMaterial, LitExt>;

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct LitExt {
    #[uniform(110)]
    pub baked: BakedParams,
    #[texture(111, dimension = "3d")]
    #[sampler(112)]
    pub sky_volume: Option<Handle<Image>>,
    /// Brume au pied des monuments (`Haze::uniform`), nulle pour le reste du décor.
    #[uniform(113)]
    pub haze: Vec4,
}

impl MaterialExtension for LitExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/lit.wesl".into()
    }
}

/// Implante `Lit` pour les matériaux dont l'extension a les champs `baked` et `sky_volume`.
macro_rules! lit {
    ($($material:ty),*) => {
        $(impl Lit for $material {
            fn light(&mut self) -> (&mut BakedParams, &mut Option<Handle<Image>>) {
                (&mut self.extension.baked, &mut self.extension.sky_volume)
            }
        })*
    };
}
lit!(
    LitMaterial,
    super::FacadeMaterial,
    super::RoadMaterial,
    super::fine::SurfaceMaterial,
    super::kit::KitMaterial,
    crate::vehicle::skin::CarSkin
);

pub fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<LitMaterial>::default())
        .add_systems(
            Update,
            (
                track_sky,
                (
                    follow::<LitMaterial>,
                    follow::<super::FacadeMaterial>,
                    follow::<super::RoadMaterial>,
                    follow::<super::fine::SurfaceMaterial>,
                    follow::<super::kit::KitMaterial>,
                    follow::<crate::vehicle::skin::CarSkin>,
                ),
            )
                .chain(),
        );
}

/// `--no-baked` : l'ancienne ambiante uniforme, pour comparer.
fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::args().any(|a| a == "--no-baked"))
}

/// Précalcule la lumière du ciel de la ville. `trees` : les arbres qui font de l'ombre au sol.
pub fn build(
    map: &MapFile,
    trees: &[[f32; 2]],
    mansard_height: f32,
    images: &mut Assets<Image>,
) -> Option<BakedLight> {
    if !enabled() {
        return None;
    }
    let started = std::time::Instant::now();
    let blocks: Vec<Block> = map
        .buildings
        .iter()
        .map(|b| {
            let tall = mansard_height > 0.0 && b.wall_h >= mansard::MIN_WALL_H;
            let roof = if tall { mansard_height } else { b.roof_h };
            Block {
                outer: &b.outer,
                holes: &b.holes,
                top: b.wall_h + ROOF_SHARE * roof,
            }
        })
        .collect();
    let r = &map.data_bbox;
    let v = bake(&blocks, trees, [r.min[0], r.min[1], r.max[0], r.max[1]]);
    let [w, h, layers] = v.size;
    if w.max(h) > MAX_SIDE {
        warn!("lumière du ciel : ville trop grande ({w} × {h} cases), ambiante uniforme");
        return None;
    }
    info!(
        "lumière du ciel : {w} × {h} × {layers} cases, {} Mo, {:.0} ms",
        v.texels.len() * 4 / 1_000_000,
        started.elapsed().as_secs_f64() * 1000.0
    );
    let mut image = Image::new(
        Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: layers as u32,
        },
        TextureDimension::D3,
        v.texels.into_iter().flatten().collect(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        ..ImageSamplerDescriptor::linear()
    });
    let size = Vec3::new(w as f32 * CELL, layers as f32 * LAYER, h as f32 * CELL);
    Some(BakedLight {
        volume: images.add(image),
        params: BakedParams {
            min: Vec3::from(v.min).extend(1.0),
            scale: size.recip().extend(0.0),
            sky: Vec4::ONE,
            bounce: Vec4::ZERO,
        },
    })
}

fn linear(c: [f32; 3]) -> Vec3 {
    Color::srgb(c[0], c[1], c[2]).to_linear().to_vec3()
}

fn luminance(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// Lumière du ciel et lumière renvoyée par la rue, toutes deux par rapport à l'ambiante du jeu
/// (couleur × intensité), que le shader leur multiplie ensuite.
pub fn indirect(s: &Sky) -> (Vec3, Vec3) {
    let ambient = linear(s.ambient_color);
    let dome = (linear(s.sky) + linear(s.zenith)) * 0.5;
    let hue = |c: Vec3| c / luminance(c).max(1e-4);
    let sky = Vec3::ONE.lerp(hue(dome) / hue(ambient), SKY_HUE);
    // Le soleil, en éclairement moyen sur les murs et le sol de la rue.
    let lit = SUNLIT * (1.2 * s.light_dir[1]).clamp(0.05, 1.0);
    let sun = linear(s.light_color) * s.lux / std::f32::consts::PI * lit;
    let level = Vec3::ONE + sun / (ambient * s.ambient).max(Vec3::splat(1e-3));
    let bounce = (Vec3::from(REFLECTED) * level).min(Vec3::splat(BOUNCE_MAX));
    let glow = hue(linear(CITY_GLOW)) / hue(ambient) * GLOW * s.night;
    (sky + glow, bounce + glow * GLOW_BOUNCE)
}

/// Suit l'heure et la pluie. La ressource n'est touchée que si le changement se voit : modifier un
/// matériau fait revérifier toute la ville au moteur.
fn track_sky(
    tod: Res<TimeOfDay>,
    weather: Res<Weather>,
    (quality, gate): (Res<Quality>, Res<env::EnvGate>),
    baked: Option<ResMut<BakedLight>>,
) {
    let Some(mut baked) = baked else { return };
    let (sky, bounce) = indirect(&sky_for(tod.hours, weather.rain, cinema_on(*quality)));
    let mut next = baked.params;
    next.sky = sky.extend(0.0);
    next.bounce = bounce.extend(0.0);
    next.scale.w = f32::from(u8::from(gate.on(*quality)));
    let now = &baked.params;
    let gap = (next.sky - now.sky)
        .abs()
        .max((next.bounce - now.bounce).abs())
        .max_element();
    if gap > VISIBLE || next.scale.w != now.scale.w {
        baked.params = next;
    }
}

/// Donne la lumière du moment à tous les matériaux `M`, ou seulement aux nouveaux venus.
fn follow<M: Lit>(
    baked: Option<Res<BakedLight>>,
    mut events: MessageReader<AssetEvent<M>>,
    mut materials: ResMut<Assets<M>>,
) {
    let fresh: Vec<AssetId<M>> = events
        .read()
        .filter_map(|e| match e {
            AssetEvent::Added { id } => Some(*id),
            _ => None,
        })
        .collect();
    let Some(baked) = baked else { return };
    let give = |m: &mut M| {
        let (params, volume) = m.light();
        *params = baked.params;
        if volume.is_none() {
            *volume = Some(baked.volume.clone());
        }
    };
    if baked.is_changed() {
        for (_, m) in materials.iter_mut() {
            give(m);
        }
    } else {
        for id in fresh {
            if let Some(mut m) = materials.get_mut(id) {
                give(&mut m);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::sky_for;

    #[test]
    fn noon_has_a_blue_sky_and_a_warm_street() {
        let (sky, bounce) = indirect(&sky_for(13.0, 0.0, false));
        assert!(sky.z > sky.x * 1.2, "ciel bleu : {sky}");
        assert!(bounce.x > bounce.z * 1.2, "pierre chaude : {bounce}");
        assert!(bounce.max_element() <= BOUNCE_MAX);
        // Le ciel change de teinte, pas de force.
        assert!((luminance(sky) - 1.0).abs() < 0.12, "{sky}");
    }

    #[test]
    fn rain_and_night_kill_the_bounce() {
        let level = |s: &Sky| luminance(indirect(s).1);
        let (noon, rain, night) = (
            sky_for(13.0, 0.0, false),
            sky_for(13.0, 1.0, false),
            sky_for(0.0, 0.0, false),
        );
        assert!(level(&noon) > 1.4 * level(&rain));
        // En lumière absolue : l'ambiante de la nuit est forte (il faut y voir), mais la rue ne
        // renvoie presque plus rien.
        assert!(level(&noon) * noon.ambient > 2.0 * level(&night) * night.ambient);
    }

    #[test]
    fn the_city_glows_at_night_only() {
        let sky = |h| indirect(&sky_for(h, 0.0, false)).0;
        assert!(luminance(sky(0.0)) > 1.25 * luminance(sky(13.0)));
        assert!(sky(0.0).x > 1.4 * sky(13.0).x, "lueur chaude");
    }

    #[test]
    fn the_light_never_jumps_from_one_minute_to_the_next() {
        for i in 0..1440 {
            let at = |i: i32| indirect(&sky_for(i as f32 / 60.0, 0.0, true));
            let (a, b) = (at(i), at(i + 1));
            let gap = (a.0 - b.0).abs().max((a.1 - b.1).abs()).max_element();
            assert!(gap < 0.12, "saut de {gap} à la minute {i}");
        }
    }
}
