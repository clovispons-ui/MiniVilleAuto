//! Néons, écrans publicitaires et lumière des vitrines (P62).
//!
//! - **Néons animés** posés sur l'enseigne des commerces : croix de pharmacie verte qui se
//!   remplit case par case, tube de bar qui grésille, marquise de cinéma aux ampoules qui
//!   chassent. Chaque néon est fait de quads très fins ; tous les quads d'une même « case »
//!   partagent un seul matériau sans éclairage (`unlit`) dont la couleur dépasse 1,0 : en HDR,
//!   le bloom les fait baver. Animer = changer la couleur d'un matériau, jamais le mesh.
//! - **Panneaux publicitaires** sur le fond des abribus : un atlas de 6 affiches inventées,
//!   dessiné sur CPU comme l'atlas des enseignes. Trois matériaux partagés changent d'affiche
//!   toutes les 4 à 9 s en décalant `uv_transform` (aucune texture n'est redessinée).
//! - **Taches de lumière** : un quad additif devant chaque vitrine, teinté par la couleur de
//!   l'enseigne, qui colore le trottoir la nuit.
//!
//! Toute marque des affiches est inventée.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::math::Affine2;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::facade::mip_chain;
use super::geometry::MeshData;
use super::roads::road_chunk_of;
use super::shops::{self, ATLAS_SIZE, BAR, CINEMA, Canvas, PHARMACY, Placed, SIGNS};
use crate::core::XorShift64;
use crate::world::{Ambience, lights_on};

/// Cases d'un néon : 5 de la croix (centre, haut, droite, bas, gauche), le tube de bar, 2 jeux
/// d'ampoules de marquise.
const CROSS: usize = 0;
const BAR_TUBE: usize = 5;
const BULBS: usize = 6;
pub const GROUPS: usize = 8;

/// Couleurs de base des néons (linéaires, avant le gain).
const GREEN: [f32; 3] = [0.0, 1.0, 0.2];
const MAGENTA: [f32; 3] = [1.0, 0.0, 0.5];
const WARM: [f32; 3] = [1.0, 0.6, 0.12];
/// Gain d'un néon allumé : de jour un tube éteint garde `GLOW_DAY`, la nuit `GLOW_NIGHT` (> 1 pour le bloom).
const GLOW_DAY: f32 = 0.15;
const GLOW_NIGHT: f32 = 2.0;
/// Part de lumière d'un élément éteint (case de croix pas encore allumée, ampoule de l'autre jeu).
const OFF: f32 = 0.1;
/// Un mur plus bas qu'ainsi (m) ne porte pas de croix au-dessus de l'enseigne.
const MIN_WALL_CROSS: f32 = 4.5;
const CROSS_CELL: f32 = 0.3;
/// Épaisseur du tube de bar, taille et espacement des ampoules (m).
const TUBE: f32 = 0.06;
const BULB: f32 = 0.11;
const BULB_STEP: f32 = 0.3;
/// Écart entre le mur et les tubes (m) : devant le caisson de l'enseigne, pas dedans.
const NEON_OFF: f32 = 0.13;

/// Taches de lumière : profondeur sur le trottoir (m), débord de chaque côté, hauteur, gain.
const PATCH_DEPTH: f32 = 2.6;
const PATCH_SIDE: f32 = 0.7;
const PATCH_Y: f32 = 0.17;
const PATCH_GAIN: f32 = 0.8;
/// Les néons éclairent plus fort le sol que les enseignes ordinaires.
const PATCH_NEON_BOOST: f32 = 1.7;
const PATCH_TEX: usize = 64;
/// Durée d'un état des néons (s), et hauteur de caméra (m) au-dessus de laquelle ils se figent.
const NEON_STEP: f32 = 0.35;
const BLINK_CEILING: f32 = 80.0;

/// Affiches : grille de 3 colonnes × 2 rangées de 170 × 256 px dans l'atlas de 512 px.
const AD_COLS: usize = 3;
const AD_ROWS: usize = 2;
const AD_COUNT: usize = AD_COLS * AD_ROWS;
const AD_CELL: (i32, i32) = (170, 256);
/// Nombre de matériaux d'affiche partagés (donc de panneaux qui changent à des moments différents).
const AD_MATS: usize = 3;
/// Délai entre deux changements d'affiche (s).
const AD_DELAY: (f32, f32) = (4.0, 9.0);
/// Taille d'un panneau sur le fond d'abribus (m), hauteur de son bas, et reculé par rapport au fond.
const AD_SIZE: (f32, f32) = (1.0, 1.5);
const AD_BOTTOM: f32 = 0.5;
/// Émissif d'une affiche : de jour (rétro-éclairage faible) et la nuit.
const AD_GLOW_DAY: f32 = 0.12;
const AD_GLOW_NIGHT: f32 = 2.0;

/// Panneau d'affichage sur un abribus : centre du panneau et normale (vers la rue), `[x, z]`.
#[derive(Debug, Clone, Copy)]
pub struct AdSpot {
    pub center: [f32; 2],
    pub normal: [f32; 2],
    /// Hauteur du sol sous l'abribus (m).
    pub base: f32,
}

/// Meshes de néons (par chunk, un par case), d'affiches (par chunk, un par matériau) et taches de lumière.
#[derive(Default)]
pub struct Neon {
    pub tubes: HashMap<(i32, i32), [MeshData; GROUPS]>,
    pub ads: HashMap<(i32, i32), [MeshData; AD_MATS]>,
    pub patches: HashMap<(i32, i32), MeshData>,
}

/// Matériaux partagés, créés au chargement de la map.
#[derive(Resource)]
pub struct NeonMats {
    pub tubes: [Handle<StandardMaterial>; GROUPS],
    pub ads: [Handle<StandardMaterial>; AD_MATS],
    pub patch: Handle<StandardMaterial>,
}

/// Affiche affichée par chaque matériau d'affiche et instant du prochain changement.
#[derive(Resource)]
pub struct AdState {
    cell: [usize; AD_MATS],
    next: [f32; AD_MATS],
    rng: XorShift64,
}

pub fn plugin(app: &mut App) {
    app.add_systems(Update, (animate_neon, rotate_ads, light_ads));
}

// ---------- fonctions pures ----------

/// Case `cell` de la croix allumée à la `step`-ième étape ? La croix se remplit du centre vers
/// les bras (étapes 0 à 4), reste pleine deux étapes, puis s'éteint une étape.
pub fn cross_lit(step: usize, cell: usize) -> bool {
    let step = step % 8;
    step < 7 && step >= cell
}

/// Étape de la croix à l'instant `t` (s) : une étape toutes les 0,35 s.
fn cross_step(t: f32) -> usize {
    (t / NEON_STEP).max(0.0) as usize % 8
}

/// Grésillement du tube de bar : 1,0 presque tout le temps, creux brefs et rares.
/// Déterministe : dépend seulement de l'instant (douzièmes de seconde).
pub fn flicker(t: f32) -> f32 {
    let k = (t.max(0.0) * 12.0) as u64;
    let h = k.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
    match h % 29 {
        0 => 0.1,
        1 | 2 => 0.55,
        _ => 1.0,
    }
}

/// Jeu d'ampoules (0 ou 1) allumé à l'instant `t` : elles s'alternent à chaque pas de néon.
pub fn bulbs_lit(t: f32, set: usize) -> bool {
    (t.max(0.0) / NEON_STEP) as usize % 2 == set
}

/// Gain d'un néon selon la part de nuit (`on` de 0 à 1).
fn glow(on: f32) -> f32 {
    GLOW_DAY + (GLOW_NIGHT - GLOW_DAY) * on
}

/// État de toutes les cases à un instant, comparé d'une image à l'autre pour ne pas toucher
/// aux matériaux quand rien ne change.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Levels {
    on: f32,
    cross: [bool; 5],
    bar: f32,
    bulbs: [bool; 2],
}

fn levels(t: f32, on: f32) -> Levels {
    let step = cross_step(t);
    Levels {
        // Arrondi : une variation de 1 % ne vaut pas une mise à jour de matériau.
        on: (on * 100.0).round() / 100.0,
        cross: std::array::from_fn(|c| cross_lit(step, c)),
        bar: flicker(t),
        bulbs: [bulbs_lit(t, 0), bulbs_lit(t, 1)],
    }
}

fn tube(base: [f32; 3], lit: f32, on: f32) -> Color {
    let k = glow(on) * lit;
    Color::LinearRgba(LinearRgba::rgb(base[0] * k, base[1] * k, base[2] * k))
}

/// Couleur des neuf matériaux de tube pour un état donné.
fn tube_colors(l: &Levels) -> [Color; GROUPS] {
    let lit = |b: bool| if b { 1.0 } else { OFF };
    std::array::from_fn(|g| match g {
        c if c < BAR_TUBE => tube(GREEN, lit(l.cross[c]), l.on),
        BAR_TUBE => tube(MAGENTA, l.bar, l.on),
        b => tube(WARM, lit(l.bulbs[b - BULBS]), l.on),
    })
}

/// Rectangle de l'affiche `cell` dans l'atlas en UV : `(échelle, décalage)`, avec une marge de
/// 1,5 px pour que le filtrage n'emprunte pas la voisine.
fn ad_uv(cell: usize) -> Affine2 {
    let (col, row) = ((cell % AD_COLS) as f32, (cell / AD_COLS) as f32);
    let size = ATLAS_SIZE as f32;
    let (w, h) = (AD_CELL.0 as f32, AD_CELL.1 as f32);
    let m = 1.5;
    Affine2::from_scale_angle_translation(
        Vec2::new((w - 2.0 * m) / size, (h - 2.0 * m) / size),
        0.0,
        Vec2::new((col * w + m) / size, (row * h + m) / size),
    )
}

/// Rectangle de l'affiche `cell` dans l'atlas, `[u0, v0, u1, v1]` (mêmes marges que `ad_uv`) :
/// pour les affiches fixes collées sur les murs (P64).
pub fn ad_uv_rect(cell: usize) -> [f32; 4] {
    let a = ad_uv(cell % AD_COUNT);
    let (lo, hi) = (a.translation, a.translation + a.matrix2 * Vec2::ONE);
    [lo.x, lo.y, hi.x, hi.y]
}

/// Délai avant le prochain changement d'affiche (s).
fn next_delay(rng: &mut XorShift64) -> f32 {
    AD_DELAY.0 + (AD_DELAY.1 - AD_DELAY.0) * rng.next_f32()
}

/// Couleur (linéaire) d'une tache de lumière : teinte de l'enseigne mêlée à un blanc chaud.
fn patch_color(bg: [u8; 3], neon: bool) -> [f32; 4] {
    let lin = |c: u8| (c as f32 / 255.0).powf(2.2);
    let warm = [1.0, 0.8, 0.55];
    let k = if neon { PATCH_NEON_BOOST } else { 1.0 };
    // Éclaircit la teinte : un fond d'enseigne sombre donnerait une tache noire.
    let boost = 2.2;
    let c = |i: usize| (lin(bg[i]) * boost * 0.65 + warm[i] * 0.35) * k;
    [c(0), c(1), c(2), 1.0]
}

/// Tache au sol devant l'enseigne `sign` (`[bas gauche, bas droite, …]`) : quad dont le côté
/// « mur » est sous l'enseigne, élargi de `PATCH_SIDE`, et qui s'avance de `PATCH_DEPTH`.
fn patch_quad(sign: &[[f32; 3]; 4], normal: [f32; 3]) -> [[f32; 3]; 4] {
    let (bl, br) = (sign[0], sign[1]);
    let len = (br[0] - bl[0]).hypot(br[2] - bl[2]).max(1e-6);
    let u = [(br[0] - bl[0]) / len, (br[2] - bl[2]) / len];
    let at = |p: [f32; 3], side: f32, depth: f32| {
        [
            p[0] + u[0] * side + normal[0] * depth,
            PATCH_Y,
            p[2] + u[1] * side + normal[2] * depth,
        ]
    };
    [
        at(bl, -PATCH_SIDE, 0.0),
        at(br, PATCH_SIDE, 0.0),
        at(br, PATCH_SIDE, PATCH_DEPTH),
        at(bl, -PATCH_SIDE, PATCH_DEPTH),
    ]
}

/// Quad fin `a → b` épaissi de `t` perpendiculairement (dans le plan du mur : `t` est un vecteur 3D).
fn strip(a: [f32; 3], b: [f32; 3], t: [f32; 3]) -> [[f32; 3]; 4] {
    let add = |p: [f32; 3]| [p[0] + t[0], p[1] + t[1], p[2] + t[2]];
    [a, b, add(b), add(a)]
}

fn shifted(p: [f32; 3], u: [f32; 3], s: f32, y: f32, n: [f32; 3], off: f32) -> [f32; 3] {
    [
        p[0] + u[0] * s + n[0] * off,
        p[1] + y,
        p[2] + u[2] * s + n[2] * off,
    ]
}

/// Carré centré en `c` (axes `u` horizontal, Y vertical), côté `2 * h`.
fn square(c: [f32; 3], u: [f32; 3], h: f32) -> [[f32; 3]; 4] {
    let p = |s: f32, y: f32| [c[0] + u[0] * s, c[1] + y, c[2] + u[2] * s];
    [p(-h, -h), p(h, -h), p(h, h), p(-h, h)]
}

/// Construit les quads de néons, d'affiches et de taches de lumière.
pub fn build(placed: &[Placed], ads: &[AdSpot]) -> Neon {
    let mut out = Neon::default();
    let uv = [[0.0; 2]; 4];
    let white = [1.0; 4];
    let mut rng = XorShift64::new(0x4E45_4F4E);
    for p in placed {
        let (bl, br, tr) = (p.sign[0], p.sign[1], p.sign[2]);
        let len = (br[0] - bl[0]).hypot(br[2] - bl[2]).max(1e-6);
        let u = [(br[0] - bl[0]) / len, 0.0, (br[2] - bl[2]) / len];
        let n = p.normal;
        let chunk = road_chunk_of([(bl[0] + br[0]) / 2.0, (bl[2] + br[2]) / 2.0]);
        let height = tr[1] - bl[1];

        // Tache de lumière sous la vitrine : UV 0 → 1 en largeur, 0 → 1 en profondeur.
        let neon = [PHARMACY, BAR, CINEMA].contains(&p.slot);
        let color = patch_color(SIGNS[p.slot].bg, neon);
        out.patches.entry(chunk).or_default().push_quad(
            patch_quad(&p.sign, n),
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            [0.0, 1.0, 0.0],
            color,
        );

        let tubes = out.tubes.entry(chunk).or_default();
        match p.slot {
            PHARMACY if p.wall_h >= MIN_WALL_CROSS => {
                // Croix au-dessus de l'enseigne, en 5 cases collées sur le mur.
                let mid = [
                    (bl[0] + br[0]) / 2.0,
                    bl[1] + height + 0.15 + 0.45,
                    (bl[2] + br[2]) / 2.0,
                ];
                let off = 0.05;
                let cells = [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)];
                for (i, (dx, dy)) in cells.into_iter().enumerate() {
                    let c = [
                        mid[0] + u[0] * dx * CROSS_CELL + n[0] * off,
                        mid[1] + dy * CROSS_CELL,
                        mid[2] + u[2] * dx * CROSS_CELL + n[2] * off,
                    ];
                    // Un jeu de 0,01 m entre les cases fait voir la grille du tube.
                    tubes[CROSS + i].push_quad(square(c, u, CROSS_CELL / 2.0 - 0.01), uv, n, white);
                }
            }
            BAR => {
                // Cadre de tube autour de l'enseigne : 4 bandes minces.
                let g = 0.07;
                let up = [0.0, TUBE, 0.0];
                let side = [u[0] * TUBE, 0.0, u[2] * TUBE];
                let a = shifted(bl, u, -g, -g, n, NEON_OFF);
                let b = shifted(br, u, g, -g, n, NEON_OFF);
                let c = shifted(br, u, g, height + g, n, NEON_OFF);
                let d = shifted(bl, u, -g, height + g, n, NEON_OFF);
                let neg = |v: [f32; 3]| [-v[0], -v[1], -v[2]];
                for q in [
                    strip(a, b, up),
                    strip(d, c, neg(up)),
                    strip(a, d, side),
                    strip(b, c, neg(side)),
                ] {
                    tubes[BAR_TUBE].push_quad(q, uv, n, white);
                }
            }
            CINEMA => {
                // Ampoules sur le haut et le bas de l'enseigne, un jeu sur deux.
                let count = (len / BULB_STEP) as usize;
                for i in 0..=count {
                    let s = i as f32 * BULB_STEP + (len - count as f32 * BULB_STEP) / 2.0;
                    for y in [-0.1, height + 0.1] {
                        let c = shifted(bl, u, s, y, n, NEON_OFF);
                        tubes[BULBS + i % 2].push_quad(square(c, u, BULB / 2.0), uv, n, white);
                    }
                }
            }
            _ => {}
        }
    }

    // Affiches : un matériau tiré au hasard (déterministe) par panneau.
    for a in ads {
        let (nx, nz) = (a.normal[0], a.normal[1]);
        // Droite d'un spectateur qui regarde le panneau : `[nz, -nx]` (voir `shops::place`).
        let r = [nz, 0.0, -nx];
        let n = [nx, 0.0, nz];
        let c = [a.center[0], a.base + AD_BOTTOM, a.center[1]];
        let p = |s: f32, y: f32| {
            [
                c[0] + r[0] * s * AD_SIZE.0 / 2.0,
                c[1] + y * AD_SIZE.1,
                c[2] + r[2] * s * AD_SIZE.0 / 2.0,
            ]
        };
        let m = (rng.next_f32() * AD_MATS as f32) as usize % AD_MATS;
        let chunk = road_chunk_of(a.center);
        out.ads.entry(chunk).or_default()[m].push_quad(
            [p(-1.0, 0.0), p(1.0, 0.0), p(1.0, 1.0), p(-1.0, 1.0)],
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
            n,
            white,
        );
    }
    out
}

// ---------- images ----------

/// Une affiche de l'atlas : marque inventée, accroche, couleur de fond et de motif.
struct Ad {
    brand: &'static str,
    tagline: &'static str,
    bg: [u8; 3],
    fg: [u8; 3],
    icon: shops::Icon,
}

/// Six affiches. Les marques n'existent pas.
const ADS: [Ad; AD_COUNT] = [
    Ad {
        brand: "QUILO",
        tagline: "TOUJOURS FRAIS",
        bg: [200, 50, 30],
        fg: [255, 235, 200],
        icon: shops::Icon::Glass,
    },
    Ad {
        brand: "VAMBRO",
        tagline: "ROULEZ LIBRE",
        bg: [25, 50, 130],
        fg: [250, 200, 80],
        icon: shops::Icon::Gem,
    },
    Ad {
        brand: "PLIMA",
        tagline: "TOUT EN UN",
        bg: [30, 140, 150],
        fg: [255, 255, 255],
        icon: shops::Icon::Screen,
    },
    Ad {
        brand: "ORVEA",
        tagline: "PURE ET LEGERE",
        bg: [60, 150, 60],
        fg: [255, 255, 230],
        icon: shops::Icon::Flower,
    },
    Ad {
        brand: "TIBAN",
        tagline: "LE TEMPS DU THE",
        bg: [120, 50, 110],
        fg: [255, 225, 170],
        icon: shops::Icon::Cup,
    },
    Ad {
        brand: "NELIO",
        tagline: "PARTEZ DEMAIN",
        bg: [230, 150, 30],
        fg: [40, 30, 60],
        icon: shops::Icon::Bag,
    },
];

/// Atlas des affiches (RGBA, mipmaps) : mêmes outils de dessin que les enseignes.
pub fn ads_atlas() -> (Vec<u8>, u32) {
    let mut c = Canvas::new();
    for (i, ad) in ADS.iter().enumerate() {
        let (ox, oy) = (
            (i % AD_COLS) as i32 * AD_CELL.0,
            (i / AD_COLS) as i32 * AD_CELL.1,
        );
        // Fond dégradé vers le bas.
        for y in 0..AD_CELL.1 {
            let k = 1.0 - 0.45 * y as f32 / AD_CELL.1 as f32;
            let col = ad.bg.map(|v| (v as f32 * k) as u8);
            c.rect(ox, oy + y, AD_CELL.0, 1, col);
        }
        c.rect(ox, oy, AD_CELL.0, 3, ad.fg);
        c.rect(ox, oy + AD_CELL.1 - 3, AD_CELL.0, 3, ad.fg);
        // Disque et pictogramme.
        let (cx, cy) = (ox as f32 + AD_CELL.0 as f32 / 2.0, oy as f32 + 84.0);
        c.ring(cx, cy, 52.0, 0.0, ad.fg);
        c.ring(cx, cy, 46.0, 0.0, ad.bg);
        c.icon(cx as i32 - 14, cy as i32 - 14, ad.icon, ad.fg, ad.bg);
        // Marque (échelle 4) et accroche (échelle 1 ou 2 selon la largeur).
        let text_x = |s: &str, scale: i32| {
            let w = s.chars().count() as i32 * 6 * scale - scale;
            ox + (AD_CELL.0 - w) / 2
        };
        c.text(text_x(ad.brand, 4), oy + 150, ad.brand, 4, ad.fg);
        let scale = if ad.tagline.chars().count() as i32 * 12 - 2 <= AD_CELL.0 - 8 {
            2
        } else {
            1
        };
        c.text(
            text_x(ad.tagline, scale),
            oy + 200,
            ad.tagline,
            scale,
            ad.fg,
        );
    }
    mip_chain(c.px, ATLAS_SIZE as usize)
}

/// Image de la tache de lumière : blanche, alpha maximal contre le mur, qui retombe avec la
/// distance et vers les côtés.
fn patch_image() -> Image {
    let n = PATCH_TEX;
    let mut data = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let (u, v) = ((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
            let across = (std::f32::consts::PI * u).sin().max(0.0).powf(0.6);
            let a = (1.0 - v).max(0.0).powf(1.7) * across;
            data.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = bevy::image::ImageSampler::linear();
    image
}

/// Crée les matériaux partagés. `atlas` est l'image des affiches (voir `ads_atlas`).
pub fn materials(
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    atlas: Handle<Image>,
) -> NeonMats {
    let l = levels(0.0, 0.0);
    let colors = tube_colors(&l);
    let tubes = std::array::from_fn(|g| {
        materials.add(StandardMaterial {
            base_color: colors[g],
            unlit: true,
            ..default()
        })
    });
    let ads = std::array::from_fn(|i| {
        materials.add(StandardMaterial {
            base_color_texture: Some(atlas.clone()),
            emissive_texture: Some(atlas.clone()),
            emissive: LinearRgba::gray(AD_GLOW_DAY),
            uv_transform: ad_uv(i * 2),
            perceptual_roughness: 0.35,
            ..default()
        })
    });
    let patch = materials.add(StandardMaterial {
        base_color: Color::LinearRgba(LinearRgba::gray(0.0)),
        base_color_texture: Some(images.add(patch_image())),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        ..default()
    });
    NeonMats { tubes, ads, patch }
}

impl AdState {
    pub fn new() -> Self {
        let mut rng = XorShift64::new(0x4144_5321);
        let next = std::array::from_fn(|i| 2.0 + i as f32 * 1.7 + next_delay(&mut rng) * 0.3);
        Self {
            cell: std::array::from_fn(|i| i * 2),
            next,
            rng,
        }
    }
}

// ---------- systèmes ----------

/// Anime les matériaux de néon et la tache de lumière quand l'état a changé.
fn animate_neon(
    time: Res<Time>,
    ambience: Option<Res<Ambience>>,
    mats: Option<Res<NeonMats>>,
    cam: Query<&GlobalTransform, crate::core::MainCamera>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut last: Local<Option<Levels>>,
) {
    let (Some(mats), Some(ambience)) = (mats, ambience) else {
        return;
    };
    // D'avion, on ne voit pas une enseigne clignoter, et chaque changement a un coût.
    let aloft = cam.iter().any(|c| c.translation().y > BLINK_CEILING);
    // Le jour et la nuit, eux, se voient de là-haut.
    let on = lights_on(ambience.night);
    if aloft && last.is_some_and(|l| (l.on - on).abs() < 0.02) {
        return;
    }
    // Tout change au même rythme : trois mises à jour par seconde au lieu d'une vingtaine.
    let t = (time.elapsed_secs() / NEON_STEP).floor() * NEON_STEP;
    let now = levels(t + 0.01, on);
    if *last == Some(now) {
        return;
    }
    let prev = *last;
    *last = Some(now);
    for (g, color) in tube_colors(&now).into_iter().enumerate() {
        if prev.is_none_or(|p| tube_colors(&p)[g] != color)
            && let Some(mut m) = materials.get_mut(&mats.tubes[g])
        {
            m.base_color = color;
        }
    }
    if prev.is_none_or(|p| p.on != now.on)
        && let Some(mut m) = materials.get_mut(&mats.patch)
    {
        m.base_color = Color::LinearRgba(LinearRgba::gray(PATCH_GAIN * now.on));
    }
}

/// Fait changer d'affiche chaque matériau d'affiche à son tour.
fn rotate_ads(
    time: Res<Time>,
    mats: Option<Res<NeonMats>>,
    state: Option<ResMut<AdState>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (Some(mats), Some(mut state)) = (mats, state) else {
        return;
    };
    let t = time.elapsed_secs();
    for i in 0..AD_MATS {
        if t >= state.next[i] {
            state.cell[i] = (state.cell[i] + 1) % AD_COUNT;
            let delay = next_delay(&mut state.rng);
            state.next[i] = t + delay;
            if let Some(mut m) = materials.get_mut(&mats.ads[i]) {
                m.uv_transform = ad_uv(state.cell[i]);
            }
        }
    }
}

/// Rétro-éclairage des affiches : faible de jour, fort la nuit.
fn light_ads(
    ambience: Option<Res<Ambience>>,
    mats: Option<Res<NeonMats>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut last: Local<f32>,
) {
    let (Some(mats), Some(ambience)) = (mats, ambience) else {
        return;
    };
    let on = lights_on(ambience.night);
    if (on - *last).abs() < 0.01 {
        return;
    }
    *last = on;
    let glow = AD_GLOW_DAY + (AD_GLOW_NIGHT - AD_GLOW_DAY) * on;
    for h in &mats.ads {
        if let Some(mut m) = materials.get_mut(h) {
            m.emissive = LinearRgba::gray(glow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_fills_then_blinks_off() {
        // Étape 0 : le centre seul ; étape 4 : croix pleine ; étape 7 : tout éteint.
        assert_eq!(
            [0, 1, 2, 3, 4].map(|c| cross_lit(0, c)),
            [true, false, false, false, false]
        );
        assert!((0..5).all(|c| cross_lit(4, c) && cross_lit(5, c) && cross_lit(6, c)));
        assert!((0..5).all(|c| !cross_lit(7, c)));
        // Ça tourne : l'étape 8 est l'étape 0.
        assert_eq!(cross_lit(8, 1), cross_lit(0, 1));
        // L'animation avance bien avec le temps.
        assert_ne!(cross_step(0.0), cross_step(1.0));
    }

    #[test]
    fn flicker_is_mostly_on_and_deterministic() {
        let samples: Vec<f32> = (0..2400).map(|i| flicker(i as f32 / 120.0)).collect();
        let on = samples.iter().filter(|&&v| v == 1.0).count();
        assert!(on > samples.len() * 8 / 10, "{on}");
        assert!(samples.iter().any(|&v| v < 1.0), "il faut des creux");
        assert_eq!(flicker(3.3), flicker(3.3));
    }

    #[test]
    fn bulbs_alternate() {
        for i in 0..20 {
            let t = i as f32 * 0.13;
            assert_ne!(bulbs_lit(t, 0), bulbs_lit(t, 1));
        }
        assert_ne!(bulbs_lit(0.0, 0), bulbs_lit(NEON_STEP * 1.5, 0));
    }

    #[test]
    fn neon_is_dim_by_day_and_blooms_at_night() {
        let day = tube_colors(&levels(0.0, 0.0));
        let night = tube_colors(&levels(0.0, 1.0));
        let g = |c: Color| c.to_linear().green;
        // Case allumée (centre de la croix) : > 1 la nuit (bloom), nettement plus sombre de jour.
        assert!(g(night[0]) > 1.5, "{}", g(night[0]));
        assert!(g(day[0]) < 0.3);
        // Case éteinte de la croix : bien plus sombre que l'allumée.
        assert!(g(night[4]) < g(night[0]) / 4.0);
    }

    #[test]
    fn ad_cells_are_distinct_and_inside_the_atlas() {
        let mut seen = Vec::new();
        for c in 0..AD_COUNT {
            let a = ad_uv(c);
            let (lo, hi) = (a.translation, a.translation + a.matrix2 * Vec2::ONE);
            assert!(
                lo.x >= 0.0 && lo.y >= 0.0 && hi.x <= 1.0 && hi.y <= 1.0,
                "{c}"
            );
            assert!(!seen.contains(&(lo.x.to_bits(), lo.y.to_bits())));
            seen.push((lo.x.to_bits(), lo.y.to_bits()));
        }
        assert!(AD_COLS as i32 * AD_CELL.0 <= ATLAS_SIZE as i32);
        assert!(AD_ROWS as i32 * AD_CELL.1 <= ATLAS_SIZE as i32);
    }

    #[test]
    fn ad_delays_stay_between_4_and_9_seconds() {
        let mut rng = XorShift64::new(7);
        for _ in 0..200 {
            let d = next_delay(&mut rng);
            assert!((AD_DELAY.0..=AD_DELAY.1).contains(&d), "{d}");
        }
    }

    #[test]
    fn ads_atlas_paints_every_cell_and_fits_the_text() {
        let (data, levels) = ads_atlas();
        assert_eq!(levels, 10);
        let at = |x: usize, y: usize| {
            let i = (y * ATLAS_SIZE as usize + x) * 4;
            [data[i], data[i + 1], data[i + 2]]
        };
        for (i, ad) in ADS.iter().enumerate() {
            let (ox, oy) = (
                (i % AD_COLS) * AD_CELL.0 as usize,
                (i / AD_COLS) * AD_CELL.1 as usize,
            );
            // Liseré du haut de la cellule dans la couleur de motif.
            assert_eq!(at(ox + 10, oy + 1), ad.fg, "{}", ad.brand);
            // Texte et marque : lettres A à Z et espaces, qui tiennent dans la cellule.
            for s in [ad.brand, ad.tagline] {
                assert!(s.chars().all(|c| c.is_ascii_uppercase() || c == ' '));
            }
            assert!(
                ad.brand.chars().count() as i32 * 24 - 4 <= AD_CELL.0,
                "{}",
                ad.brand
            );
        }
        // Les six marques sont différentes.
        let mut names: Vec<_> = ADS.iter().map(|a| a.brand).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), AD_COUNT);
    }

    #[test]
    fn patch_lies_in_front_of_the_wall_on_the_ground() {
        // Mur le long de +x, normale vers +z : la tache avance vers +z.
        let sign = [
            [0.0, 2.6, 0.04],
            [4.0, 2.6, 0.04],
            [4.0, 3.1, 0.04],
            [0.0, 3.1, 0.04],
        ];
        let q = patch_quad(&sign, [0.0, 0.0, 1.0]);
        assert!(q.iter().all(|p| p[1] == PATCH_Y));
        assert!((q[0][0] + PATCH_SIDE).abs() < 1e-5 && (q[1][0] - 4.0 - PATCH_SIDE).abs() < 1e-5);
        assert!((q[2][2] - q[1][2] - PATCH_DEPTH).abs() < 1e-5);
    }

    #[test]
    fn patch_color_follows_the_sign_and_neon_is_stronger() {
        let green = patch_color(SIGNS[PHARMACY].bg, false);
        assert!(green[1] > green[0] && green[1] > green[2], "{green:?}");
        let boosted = patch_color(SIGNS[PHARMACY].bg, true);
        assert!(boosted[1] > green[1]);
    }

    fn placed(slot: usize, wall_h: f32) -> Placed {
        Placed {
            building: "b".into(),
            bank: false,
            slot,
            sign: [
                [0.0, 2.6, 0.04],
                [4.0, 2.6, 0.04],
                [4.0, 3.1, 0.04],
                [0.0, 3.1, 0.04],
            ],
            glass: None,
            normal: [0.0, 0.0, 1.0],
            edge: (0, 0),
            along: 2.0,
            width: 4.0,
            door_at: 0.0,
            wall_h,
        }
    }

    #[test]
    fn builds_a_cross_a_frame_and_a_marquee() {
        let n = build(&[placed(PHARMACY, 8.0)], &[]);
        let t = n.tubes.values().next().expect("chunk");
        assert!(
            (CROSS..CROSS + 5).all(|c| !t[c].is_empty()),
            "5 cases de croix"
        );
        assert!(t[BAR_TUBE].is_empty() && t[BULBS].is_empty());
        // Mur trop bas : pas de croix, mais la tache de lumière reste.
        let low = build(&[placed(PHARMACY, 4.0)], &[]);
        assert!(
            low.tubes
                .values()
                .next()
                .is_some_and(|t| t.iter().all(|d| d.is_empty()))
        );
        assert_eq!(low.patches.len(), 1);

        let bar = build(&[placed(BAR, 8.0)], &[]);
        assert!(!bar.tubes.values().next().expect("chunk")[BAR_TUBE].is_empty());
        let cinema = build(&[placed(CINEMA, 8.0)], &[]);
        let t = cinema.tubes.values().next().expect("chunk");
        assert!(!t[BULBS].is_empty() && !t[BULBS + 1].is_empty());
    }

    #[test]
    fn ad_panel_faces_the_road_with_unmirrored_uv() {
        // Panneau en (10, 5), normale +x : le spectateur regarde vers -x.
        let spot = AdSpot {
            center: [10.0, 5.0],
            normal: [1.0, 0.0],
            base: 0.0,
        };
        let n = build(&[], &[spot]);
        let d = n
            .ads
            .values()
            .flatten()
            .find(|d| !d.is_empty())
            .expect("panneau");
        // Bas gauche (uv 0,1) et bas droit (uv 1,1) : à droite du spectateur = `[nz, -nx]` = -z.
        let (bl, br) = (d.positions[0], d.positions[1]);
        assert!(br[2] < bl[2], "la droite du spectateur est vers -z");
        assert!((br[1] - AD_BOTTOM).abs() < 1e-5);
    }
}
