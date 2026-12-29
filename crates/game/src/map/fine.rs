//! Matières fines de la qualité Cinéma : l'eau (`water.wesl`) et les surfaces (`fine.wesl` :
//! pierre, métal des toits, décor de rue, personnages).
//!
//! Le décor est construit avec le matériau standard de Bevy. En Cinéma, un système remplace ce
//! matériau, sur chaque entité qui le porte, par sa version fine. En Haute et Ultra, il pose une
//! version simple, qui ajoute seulement la lumière précalculée de la ville (`light.rs`) ; en Basse
//! et Moyenne, il remet l'original. On peut changer de qualité en jeu.

use std::collections::HashMap;

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use super::haze::Haze;
use super::light::{BakedLight, LitExt, LitMaterial};
use super::quality::{Quality, cinema_on, hdr_on};
use super::water_y;
use crate::core::TimeOfDay;
use crate::world::{Weather, sky_for};

pub type SurfaceMaterial = ExtendedMaterial<StandardMaterial, SurfaceExt>;
pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExt>;

/// Eau de la rivière : vert sombre, trouble (linéaire). Hauteur des vagues : 1 = rivière calme.
const RIVER_BODY: [f32; 3] = [0.030, 0.046, 0.036];
const RIVER_WAVES: f32 = 1.5;
/// Bassin de fontaine : eau claire, fond de pierre (linéaire) à `BASIN_DEPTH` m, petites rides.
const BASIN_BODY: [f32; 3] = [0.10, 0.22, 0.22];
const BASIN_BOTTOM: [f32; 3] = [0.42, 0.44, 0.40];
const BASIN_DEPTH: f32 = 0.4;
const BASIN_WAVES: f32 = 0.9;
/// Force des reflets de l'eau qui dansent sur les quais et sous les ponts.
const CAUSTICS: f32 = 1.0;

/// Ce que devient un matériau standard en Cinéma.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Pierre taillée : quais, ponts, monuments. `tile` : côté d'une répétition du grain (m).
    Stone { tile: f32 },
    /// Zinc des toits, bronze et fer des monuments.
    Metal,
    /// Décor de rue en couleurs de sommet. Un alpha de sommet de `FLAG` marque la toile (stores,
    /// parasols), que le soleil traverse.
    Decor,
    /// Personnages. Un alpha de sommet de `FLAG` marque la peau.
    Person,
    /// Personnages importés, texturés : la texture de rugosité du matériau porte la peau (rouge).
    Avatar,
    /// La rivière, avec son reflet miroir.
    River,
    /// Un bassin d'eau claire : on voit le fond et ses caustiques.
    Basin,
    /// Rien de plus que la lumière précalculée (feuillage, balcons, marquages).
    Lit,
}

/// Alpha de sommet qui marque la toile ou la peau. Le matériau standard, opaque, l'ignore.
pub const FLAG: f32 = 0.5;

/// Réglages de `fine.wesl` (même disposition que `struct Fine`).
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct SurfaceParams {
    /// x : côté du grain (m) ; y : force du relief ; z : force des taches ; w : variation de
    /// rugosité.
    pub detail: Vec4,
    /// x : genre (0 pierre, 1 métal, 2 décor, 3 personnage, 4 personnage
    /// importé) ; y : hauteur de l'eau ; z : force
    /// des caustiques ; w : humidité.
    pub look: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct SurfaceExt {
    #[uniform(100)]
    pub params: SurfaceParams,
    /// Grain de la pierre (R, V = relief, B = rugosité, A = couleur en gris). Personnage importé :
    /// sa texture de rugosité, dont le rouge marque la peau.
    #[texture(101)]
    #[sampler(102)]
    pub grain: Option<Handle<Image>>,
    /// Lumière précalculée de la ville (`light.rs`).
    #[uniform(110)]
    pub baked: super::light::BakedParams,
    #[texture(111, dimension = "3d")]
    #[sampler(112)]
    pub sky_volume: Option<Handle<Image>>,
    /// Brume au pied des monuments (`Haze::uniform`), nulle pour le reste du décor.
    #[uniform(113)]
    pub haze: Vec4,
}

impl MaterialExtension for SurfaceExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/fine.wesl".into()
    }
}

/// Réglages de `water.wesl` (même disposition que `struct Water`).
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct WaterParams {
    /// rgb : ciel à l'horizon ; w : 1 si l'image du miroir montre cette eau.
    pub sky_low: Vec4,
    /// rgb : ciel au zénith ; w : hauteur des vagues.
    pub sky_high: Vec4,
    /// rgb : couleur de l'eau ; w : profondeur (m).
    pub body: Vec4,
    /// rgb : couleur du fond ; w : 1 si on voit le fond (bassin), 0 sinon.
    pub bottom: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct WaterExt {
    #[uniform(100)]
    pub params: WaterParams,
    #[texture(101)]
    #[sampler(102)]
    pub mirror: Option<Handle<Image>>,
}

impl MaterialExtension for WaterExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/water.wesl".into()
    }
}

/// La version fine ou éclairée d'un matériau, fabriquée la première fois qu'il la faut.
#[derive(Clone, Debug)]
enum Upgrade {
    Surface(Handle<SurfaceMaterial>),
    Water(Handle<WaterMaterial>),
    Lit(Handle<LitMaterial>),
}

/// Version posée sur les matériaux inscrits, selon la qualité.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Level {
    /// Le matériau standard d'origine (sauf les repères, qui gardent leur brume).
    Plain,
    /// La lumière précalculée seulement (l'eau garde son matériau d'origine).
    Lit,
    /// La version fine de chaque genre.
    Fine,
}

/// `baked` : la lumière de la ville a été précalculée.
fn level_of(q: Quality, baked: bool) -> Level {
    if cinema_on(q) {
        Level::Fine
    } else if hdr_on(q) && baked {
        Level::Lit
    } else {
        Level::Plain
    }
}

/// Matériaux standard à remplacer. Le propriétaire d'un matériau l'inscrit une fois.
#[derive(Resource, Default)]
pub struct FineLooks {
    kinds: HashMap<AssetId<StandardMaterial>, (Handle<StandardMaterial>, Kind)>,
    /// Repères vus de loin : leur version éclairée sert à toutes les qualités, pour la brume.
    hazes: HashMap<AssetId<StandardMaterial>, Haze>,
    upgrades: HashMap<(AssetId<StandardMaterial>, Level), Upgrade>,
    grain: Option<Handle<Image>>,
}

impl FineLooks {
    pub fn register(&mut self, material: &Handle<StandardMaterial>, kind: Kind) {
        self.kinds.insert(material.id(), (material.clone(), kind));
    }

    /// Un repère, qu'on voit au-delà du brouillard : la brume cache son pied (voir `haze.rs`).
    pub fn register_landmark(
        &mut self,
        material: &Handle<StandardMaterial>,
        kind: Kind,
        haze: Haze,
    ) {
        self.register(material, kind);
        self.hazes.insert(material.id(), haze);
    }

    /// Texture du grain de la pierre.
    pub fn set_grain(&mut self, grain: Handle<Image>) {
        self.grain = Some(grain);
    }
}

/// Le matériau standard d'une entité passée en version fine, pour revenir en arrière.
#[derive(Component)]
struct Plain(Handle<StandardMaterial>, Level);

pub fn plugin(app: &mut App) {
    app.init_resource::<FineLooks>()
        .add_plugins((
            MaterialPlugin::<SurfaceMaterial>::default(),
            MaterialPlugin::<WaterMaterial>::default(),
        ))
        .add_systems(PostUpdate, dress_up)
        .add_systems(Update, follow_weather);
}

/// Réglages du shader des surfaces pour un genre donné (`None` : c'est de l'eau).
fn surface_params(kind: Kind) -> Option<SurfaceParams> {
    let (code, detail, caustics) = match kind {
        Kind::Stone { tile } => (0.0, Vec4::new(tile, 0.9, 0.55, 0.30), CAUSTICS),
        Kind::Metal => (1.0, Vec4::new(1.5, 0.12, 0.45, 0.35), 0.0),
        Kind::Decor => (2.0, Vec4::new(0.7, 0.25, 0.25, 0.20), 0.0),
        Kind::Person => (3.0, Vec4::new(1.0, 1.0, 0.0, 0.0), 0.0),
        Kind::Avatar => (4.0, Vec4::new(1.0, 1.0, 0.0, 0.0), 0.0),
        Kind::River | Kind::Basin | Kind::Lit => return None,
    };
    Some(SurfaceParams {
        detail,
        look: Vec4::new(code, water_y(), caustics, 0.0),
    })
}

fn water_params(kind: Kind) -> WaterParams {
    let rgb = |c: [f32; 3], w: f32| Vec3::from(c).extend(w);
    let (waves, body, bottom) = if kind == Kind::Basin {
        (
            BASIN_WAVES,
            rgb(BASIN_BODY, BASIN_DEPTH),
            rgb(BASIN_BOTTOM, 1.0),
        )
    } else {
        (RIVER_WAVES, rgb(RIVER_BODY, 0.0), Vec4::ZERO)
    };
    WaterParams {
        sky_low: Vec4::new(0.45, 0.55, 0.70, 0.0),
        sky_high: Vec4::new(0.05, 0.13, 0.40, waves),
        body,
        bottom,
    }
}

/// Remplace les matériaux inscrits par la version de la qualité en cours, et remet l'original quand
/// elle change.
#[allow(clippy::type_complexity, clippy::too_many_arguments)] // système Bevy
fn dress_up(
    mut commands: Commands,
    (quality, baked): (Res<Quality>, Option<Res<BakedLight>>),
    mut looks: ResMut<FineLooks>,
    standard: Res<Assets<StandardMaterial>>,
    mut surfaces: ResMut<Assets<SurfaceMaterial>>,
    mut waters: ResMut<Assets<WaterMaterial>>,
    mut lits: ResMut<Assets<LitMaterial>>,
    all: Query<(Entity, &MeshMaterial3d<StandardMaterial>)>,
    changed: Query<
        (Entity, &MeshMaterial3d<StandardMaterial>),
        Changed<MeshMaterial3d<StandardMaterial>>,
    >,
    dressed: Query<(Entity, &Plain)>,
) {
    let level = level_of(*quality, baked.is_some());
    // Habillés pour une autre qualité : l'original revient, et la bonne version le remplace à
    // l'image suivante (il compte alors comme un nouveau venu).
    if quality.is_changed() {
        for (e, plain) in &dressed {
            if plain.1 != level {
                commands
                    .entity(e)
                    .insert(MeshMaterial3d(plain.0.clone()))
                    .remove::<(
                        Plain,
                        MeshMaterial3d<SurfaceMaterial>,
                        MeshMaterial3d<WaterMaterial>,
                        MeshMaterial3d<LitMaterial>,
                    )>();
            }
        }
    }
    let mut dress = |looks: &mut FineLooks, e: Entity, m: &MeshMaterial3d<StandardMaterial>| {
        let Some((plain, kind)) = looks.kinds.get(&m.0.id()).cloned() else {
            return;
        };
        let haze = looks.hazes.get(&plain.id()).copied();
        if level == Level::Plain && haze.is_none()
            || level == Level::Lit && matches!(kind, Kind::River | Kind::Basin)
        {
            return;
        }
        let haze = haze.map_or(Vec4::ZERO, |h| h.uniform(level == Level::Plain));
        let upgrade = match looks.upgrades.get(&(plain.id(), level)) {
            Some(u) => u.clone(),
            None => {
                let Some(base) = standard.get(&plain) else {
                    return;
                };
                let u = if level != Level::Fine || kind == Kind::Lit {
                    Upgrade::Lit(lits.add(LitMaterial {
                        base: base.clone(),
                        extension: LitExt { haze, ..default() },
                    }))
                } else {
                    let grain = looks.grain.clone();
                    upgrade(base, kind, haze, grain, &mut surfaces, &mut waters)
                };
                looks.upgrades.insert((plain.id(), level), u.clone());
                u
            }
        };
        let mut e = commands.entity(e);
        e.remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(Plain(plain, level));
        match upgrade {
            Upgrade::Surface(h) => e.insert(MeshMaterial3d(h)),
            Upgrade::Water(h) => e.insert(MeshMaterial3d(h)),
            Upgrade::Lit(h) => e.insert(MeshMaterial3d(h)),
        };
    };
    // Tout revoir si la qualité ou la liste a changé ; sinon, seulement les nouveaux venus.
    let started = baked.is_some_and(|b| b.is_added());
    if quality.is_changed() || looks.is_changed() || started {
        let looks = looks.bypass_change_detection();
        for (e, m) in &all {
            dress(looks, e, m);
        }
    } else {
        let looks = looks.bypass_change_detection();
        for (e, m) in &changed {
            dress(looks, e, m);
        }
    }
}

fn upgrade(
    base: &StandardMaterial,
    kind: Kind,
    haze: Vec4,
    grain: Option<Handle<Image>>,
    surfaces: &mut Assets<SurfaceMaterial>,
    waters: &mut Assets<WaterMaterial>,
) -> Upgrade {
    match surface_params(kind) {
        Some(params) => Upgrade::Surface(surfaces.add(ExtendedMaterial {
            base: base.clone(),
            extension: SurfaceExt {
                params,
                grain: match kind {
                    Kind::Avatar => base.metallic_roughness_texture.clone(),
                    _ => grain,
                },
                haze,
                ..default()
            },
        })),
        None => {
            let params = water_params(kind);
            let [r, g, b, _] = params.body.to_array();
            Upgrade::Water(waters.add(ExtendedMaterial {
                base: StandardMaterial {
                    base_color: Color::linear_rgb(r, g, b),
                    // Le shader fait lui-même les reflets : le matériau ne garde que la couleur.
                    reflectance: 0.0,
                    perceptual_roughness: 1.0,
                    ..base.clone()
                },
                extension: WaterExt {
                    params,
                    mirror: None,
                },
            }))
        }
    }
}

/// Ciel reflété par l'eau et humidité des surfaces, envoyés seulement quand cela se voit.
fn follow_weather(
    tod: Res<TimeOfDay>,
    weather: Res<Weather>,
    quality: Res<Quality>,
    mut surfaces: ResMut<Assets<SurfaceMaterial>>,
    mut waters: ResMut<Assets<WaterMaterial>>,
    mut last: Local<Option<(Vec4, Vec3, usize)>>,
) {
    if !cinema_on(*quality) {
        return;
    }
    let s = sky_for(tod.hours, weather.rain, true);
    let linear = |c: [f32; 3]| Color::srgb(c[0], c[1], c[2]).to_linear().to_vec3();
    let (low, high) = (linear(s.sky), linear(s.zenith));
    let now = (low.extend(weather.wet), high, surfaces.len() + waters.len());
    if last.is_some_and(|l| {
        (l.0 - now.0).abs().max_element() < 0.005
            && (l.1 - now.1).abs().max_element() < 0.005
            && l.2 == now.2
    }) {
        return;
    }
    *last = Some(now);
    for (_, m) in surfaces.iter_mut() {
        m.extension.params.look.w = weather.wet;
    }
    for (_, m) in waters.iter_mut() {
        let p = &mut m.extension.params;
        p.sky_low = low.extend(p.sky_low.w);
        p.sky_high = high.extend(p.sky_high.w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource)]
    struct Two(Handle<StandardMaterial>, Handle<StandardMaterial>);

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>()
            .init_asset::<SurfaceMaterial>()
            .init_asset::<WaterMaterial>()
            .init_asset::<LitMaterial>()
            .insert_resource(Quality::Cinema)
            .init_resource::<FineLooks>()
            .add_systems(PostUpdate, dress_up);
        let mut mats = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        let two = Two(mats.add(Color::WHITE), mats.add(Color::BLACK));
        let mut looks = app.world_mut().resource_mut::<FineLooks>();
        looks.register(&two.0, Kind::Stone { tile: 2.0 });
        app.insert_resource(two);
        app
    }

    #[test]
    fn cinema_swaps_the_listed_materials_and_other_levels_put_them_back() {
        let mut app = app();
        let (a, b) = {
            let two = app.world().resource::<Two>();
            (two.0.clone(), two.1.clone())
        };
        let stone = app.world_mut().spawn(MeshMaterial3d(a.clone())).id();
        let other = app.world_mut().spawn(MeshMaterial3d(b)).id();
        app.update();
        // Un nouveau venu, une fois la liste établie.
        let late = app.world_mut().spawn(MeshMaterial3d(a.clone())).id();
        app.update();
        let fine = |app: &App, e| {
            app.world()
                .get::<MeshMaterial3d<SurfaceMaterial>>(e)
                .is_some()
        };
        let plain = |app: &App, e| {
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(e)
                .map(|m| m.0.clone())
        };
        assert!(fine(&app, stone) && fine(&app, late) && !fine(&app, other));
        assert!(plain(&app, stone).is_none() && plain(&app, other).is_some());
        assert_eq!(app.world().resource::<Assets<SurfaceMaterial>>().len(), 1);

        app.insert_resource(Quality::High);
        app.update();
        assert!(!fine(&app, stone));
        assert_eq!(plain(&app, stone), Some(a));
    }

    #[test]
    fn only_hdr_levels_with_a_baked_city_get_the_lit_version() {
        for (q, baked, want) in [
            (Quality::Low, true, Level::Plain),
            (Quality::Medium, true, Level::Plain),
            (Quality::High, true, Level::Lit),
            (Quality::High, false, Level::Plain),
            (Quality::Ultra, true, Level::Lit),
        ] {
            assert_eq!(level_of(q, baked), want, "{q:?}, {baked}");
        }
        assert!(surface_params(Kind::Lit).is_none());
    }

    #[test]
    fn water_is_not_a_surface_and_only_the_basin_shows_its_bottom() {
        assert!(surface_params(Kind::River).is_none() && surface_params(Kind::Basin).is_none());
        assert_eq!(water_params(Kind::River).bottom.w, 0.0);
        let basin = water_params(Kind::Basin);
        assert!(basin.bottom.w == 1.0 && basin.body.w > 0.0);
        let codes = [
            Kind::Stone { tile: 1.0 },
            Kind::Metal,
            Kind::Decor,
            Kind::Person,
            Kind::Avatar,
        ]
        .map(|k| surface_params(k).map(|p| p.look.x));
        assert_eq!(
            codes,
            [Some(0.0), Some(1.0), Some(2.0), Some(3.0), Some(4.0)]
        );
    }
}
