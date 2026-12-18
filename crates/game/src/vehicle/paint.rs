//! Peinture des voitures (P31) : copies de `colormap.png` dont seules les cases de carrosserie
//! sont recolorées. Le modèle glTF est partagé ; chaque voiture reçoit le matériau de sa couleur.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageSamplerDescriptor, ImageType};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::world_serialization::WorldInstanceReady;

use super::catalog;
use crate::map::mip_chain;

/// Palette d'origine du Car Kit, embarquée comme la police : lue au démarrage, pas de disque.
const COLORMAP: &[u8] = include_bytes!("../../../../assets/models/cars/Textures/colormap.png");

/// Cases de 64 px de la palette où vit la peinture des modèles : colonnes (3 vert, 4 jaune,
/// 6 rouge, 7 bleu), lignes 2 et 3. Le reste (gris, vitres, pneus, feux, blanc de la police)
/// ne bouge jamais.
const PAINT_COLUMNS: [usize; 4] = [3, 4, 6, 7];
const BLOCK: usize = 64;
const PAINT_ROWS: std::ops::Range<usize> = 2 * BLOCK..4 * BLOCK;

fn luma(p: &[u8]) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}

/// Recolore les cases de peinture de `rgba` (carré `size` × `size`, 4 octets par pixel) vers
/// `color` (sRGB). Chaque pixel garde son éclairage d'origine : on multiplie la couleur par le
/// rapport entre sa luminance et la luminance moyenne de la colonne (le dégradé est conservé).
pub fn repaint(rgba: &mut [u8], size: usize, color: [u8; 3]) {
    assert_eq!(size, 8 * BLOCK, "palette Kenney de 512 px attendue");
    for col in PAINT_COLUMNS {
        let xs = col * BLOCK..(col + 1) * BLOCK;
        let ys = PAINT_ROWS;
        let at = |x: usize, y: usize| (y * size + x) * 4;
        let (mut sum, mut n) = (0.0, 0.0);
        for y in ys.clone() {
            for x in xs.clone() {
                sum += luma(&rgba[at(x, y)..]);
                n += 1.0;
            }
        }
        let mean = (sum / n).max(1.0);
        for y in ys {
            for x in xs.clone() {
                let i = at(x, y);
                let k = luma(&rgba[i..]) / mean;
                for c in 0..3 {
                    rgba[i + c] = (color[c] as f32 * k).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

/// Peinture choisie pour une voiture : indice dans `catalog::palette()`.
#[derive(Component, Clone, Copy)]
pub(super) struct Paint(pub usize);

/// Images et matériaux déjà fabriqués : un seul matériau par (matériau d'origine, peinture).
#[derive(Resource, Default)]
pub(super) struct PaintCache {
    base: Option<(Vec<u8>, usize)>,
    images: HashMap<usize, Handle<Image>>,
    materials: HashMap<(AssetId<StandardMaterial>, usize), Handle<StandardMaterial>>,
}

impl PaintCache {
    fn image(&mut self, paint: usize, images: &mut Assets<Image>) -> Handle<Image> {
        let (base, size) = self.base.get_or_insert_with(|| {
            let mut img = Image::from_buffer(
                COLORMAP,
                ImageType::Extension("png"),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::Default,
                RenderAssetUsages::RENDER_WORLD,
            )
            .expect("colormap.png illisible")
            .convert(TextureFormat::Rgba8UnormSrgb)
            .expect("colormap.png non convertible en RGBA 8 bits");
            let size = img.width() as usize;
            (img.data.take().expect("colormap.png sans pixels"), size)
        });
        let size = *size;
        self.images
            .entry(paint)
            .or_insert_with(|| {
                let mut px = base.clone();
                repaint(&mut px, size, catalog::palette()[paint]);
                let (data, levels) = mip_chain(px, size);
                let mut image = Image::new_uninit(
                    Extent3d {
                        width: size as u32,
                        height: size as u32,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::RENDER_WORLD,
                );
                image.data = Some(data);
                image.texture_descriptor.mip_level_count = levels;
                image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
                images.add(image)
            })
            .clone()
    }
}

/// Scène de voiture chargée : ses matériaux passent à la peinture demandée.
pub(super) fn apply_paint(
    ready: On<WorldInstanceReady>,
    paints: Query<&Paint>,
    children: Query<&Children>,
    mut meshes: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut cache: ResMut<PaintCache>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Ok(&Paint(paint)) = paints.get(ready.entity) else {
        return;
    };
    for e in children.iter_descendants(ready.entity) {
        let Ok(mut slot) = meshes.get_mut(e) else {
            continue;
        };
        let key = (slot.0.id(), paint);
        let painted = match cache.materials.get(&key) {
            Some(h) => h.clone(),
            None => {
                let Some(mut mat) = materials.get(&slot.0).cloned() else {
                    continue;
                };
                mat.base_color_texture = Some(cache.image(paint, &mut images));
                let h = materials.add(mat);
                cache.materials.insert(key, h.clone());
                h
            }
        };
        slot.0 = painted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette_pixels() -> (Vec<u8>, usize) {
        let mut img = Image::from_buffer(
            COLORMAP,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::Default,
            RenderAssetUsages::RENDER_WORLD,
        )
        .unwrap()
        .convert(TextureFormat::Rgba8UnormSrgb)
        .unwrap();
        let size = img.width() as usize;
        (img.data.take().unwrap(), size)
    }

    fn px(d: &[u8], size: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * size + x) * 4;
        [d[i], d[i + 1], d[i + 2], d[i + 3]]
    }

    #[test]
    fn repaint_changes_paint_only_and_keeps_gradient() {
        let (orig, size) = palette_pixels();
        assert_eq!(size, 512);
        let mut d = orig.clone();
        repaint(&mut d, size, [40, 140, 90]);
        // Rouge de la carrosserie de la sportive (colonne 6) : il devient vert.
        let [r, g, b, _] = px(&d, size, 432, 140);
        assert!(g > r && g > b, "{r} {g} {b}");
        // Les blocs gris (pneus, vitres), le jaune des phares, le blanc de la police ne bougent pas.
        for (x, y) in [(240, 300), (176, 268), (112, 499), (432, 340), (48, 396)] {
            assert_eq!(px(&d, size, x, y), px(&orig, size, x, y), "{x},{y}");
        }
        // Le dégradé vertical est conservé : le bas de la colonne reste plus sombre que le haut.
        let top = luma(&px(&d, size, 432, 130));
        let bottom = luma(&px(&d, size, 432, 250));
        assert_eq!(
            top > bottom,
            luma(&px(&orig, size, 432, 130)) > luma(&px(&orig, size, 432, 250))
        );
    }

    #[test]
    fn white_and_black_paints_are_neutral() {
        let (orig, size) = palette_pixels();
        for color in [[236, 236, 238], [36, 37, 42]] {
            let mut d = orig.clone();
            repaint(&mut d, size, color);
            let [r, g, b, _] = px(&d, size, 304, 150);
            assert!(r.abs_diff(b) < 12 && g.abs_diff(b) < 12, "{r} {g} {b}");
        }
    }
}
