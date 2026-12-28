//! Construction d'une pièce dans le monde : un maillage par matière, un sol texturé, un seul
//! collider composé (murs, plafond, meubles), les lumières, les gens, les voitures et les armes
//! exposées. Les images et les matériaux sont faits une fois, puis réutilisés.

use std::collections::HashMap;

use avian3d::prelude::*;
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::image::{Image, ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::layout::{CarSpot, Doing, Room};
use super::panic::Temper;
use super::print::{self, Floor};
use super::set::Skin;
use super::{Calm, InteriorPart, ORIGIN};
use crate::combat::model::{WeaponKind, render::spawn_weapon_model};
use crate::core::{GameLayer, VehicleKind};
use crate::map::{MeshData, to_mesh};
use crate::player::rig::{RigFactory, look::Look, pose::Act};
use crate::police::officers::facing;
use crate::vehicle::catalog::SPECS;
use crate::vehicle::fleet::Fleet;

/// Puissance d'une lumière de pièce (lm), et portée (m) : une lampe par moitié de pièce.
const LIGHT_INTENSITY: f32 = 260_000.0;
const LIGHT_RANGE: f32 = 20.0;
/// Une arme exposée est agrandie : on la voit depuis l'autre côté du comptoir.
const RACK_SCALE: f32 = 1.7;

/// Matériaux des pièces, créés à la première visite.
#[derive(Resource, Default)]
pub struct RoomSkins {
    skins: Vec<Handle<StandardMaterial>>,
    floors: HashMap<Floor, Handle<StandardMaterial>>,
}

/// Ce qu'il faut pour bâtir une pièce, en plus de l'atelier des personnages.
#[derive(SystemParam)]
pub struct Decorator<'w> {
    images: ResMut<'w, Assets<Image>>,
    cache: ResMut<'w, RoomSkins>,
    /// Absent dans les tests : les voitures ne sont alors pas exposées.
    fleet: Option<Res<'w, Fleet>>,
}

/// Une voiture à exposer : modèle et peinture du catalogue.
pub type Show = (usize, usize);

fn image((data, levels): (Vec<u8>, u32), side: usize, repeat: bool) -> Image {
    let mut image = Image::new_uninit(
        Extent3d {
            width: side as u32,
            height: side as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    let mode = if repeat {
        ImageAddressMode::Repeat
    } else {
        ImageAddressMode::ClampToEdge
    };
    let mut sampler = ImageSamplerDescriptor {
        address_mode_u: mode,
        address_mode_v: mode,
        mipmap_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    };
    sampler.set_anisotropic_filter(8);
    image.sampler = ImageSampler::Descriptor(sampler);
    image
}

/// Matériau d'une matière ; la couleur vient des sommets.
fn skin_material(skin: Skin, atlas: &Handle<Image>) -> StandardMaterial {
    let plain = |metallic: f32, rough: f32| StandardMaterial {
        base_color: Color::WHITE,
        metallic,
        perceptual_roughness: rough,
        ..default()
    };
    match skin {
        Skin::Matte => plain(0.0, 0.92),
        Skin::Satin => plain(0.0, 0.42),
        Skin::Metal => plain(0.55, 0.36),
        Skin::Mirror => plain(0.75, 0.08),
        Skin::Glass => StandardMaterial {
            base_color: Color::srgba(1.0, 1.0, 1.0, 0.16),
            alpha_mode: AlphaMode::Blend,
            reflectance: 0.7,
            double_sided: true,
            cull_mode: None,
            ..plain(0.0, 0.06)
        },
        Skin::Glow => StandardMaterial {
            unlit: true,
            ..plain(0.0, 1.0)
        },
        Skin::Print => StandardMaterial {
            base_color_texture: Some(atlas.clone()),
            ..plain(0.0, 0.7)
        },
        Skin::Screen => StandardMaterial {
            base_color_texture: Some(atlas.clone()),
            unlit: true,
            ..plain(0.0, 1.0)
        },
    }
}

fn floor_roughness(floor: Floor) -> f32 {
    match floor {
        Floor::Marble => 0.22,
        Floor::Checker | Floor::Tiles => 0.32,
        Floor::Parquet | Floor::Chevron => 0.45,
        Floor::Concrete => 0.75,
        Floor::Carpet => 1.0,
    }
}

impl Decorator<'_> {
    /// Matériaux des matières, dans l'ordre de `Skin::ALL`.
    pub(crate) fn skins(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
    ) -> Vec<Handle<StandardMaterial>> {
        if self.cache.skins.is_empty() {
            let atlas = self.images.add(crate::map::atlas_image(print::atlas()));
            self.cache.skins = Skin::ALL
                .into_iter()
                .map(|s| materials.add(skin_material(s, &atlas)))
                .collect();
        }
        self.cache.skins.clone()
    }

    pub(crate) fn floor(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        floor: Floor,
    ) -> Handle<StandardMaterial> {
        if let Some(h) = self.cache.floors.get(&floor) {
            return h.clone();
        }
        let texture = self
            .images
            .add(image(print::floor(floor), print::FLOOR_SIZE, true));
        let handle = materials.add(StandardMaterial {
            base_color_texture: Some(texture),
            perceptual_roughness: floor_roughness(floor),
            ..default()
        });
        self.cache.floors.insert(floor, handle.clone());
        handle
    }

    /// Bâtit la pièce à `ORIGIN`. `seed` : choisit les clients ; `shows` : voitures à placer, dans
    /// l'ordre des places.
    pub fn build(
        &mut self,
        commands: &mut Commands,
        people: &mut RigFactory,
        room: Room,
        seed: u64,
        shows: &[Show],
    ) {
        let skins = self.skins(&mut people.materials);
        let floor = self.floor(&mut people.materials, room.floor);
        for (skin, data) in Skin::ALL.into_iter().zip(room.set.parts) {
            if data.is_empty() {
                continue;
            }
            let mut part = commands.spawn((
                Name::new(format!("Décor {skin:?}")),
                InteriorPart,
                Mesh3d(people.meshes.add(to_mesh(data))),
                MeshMaterial3d(skins[skin as usize].clone()),
                Transform::from_translation(ORIGIN),
            ));
            if !matches!(skin, Skin::Matte | Skin::Satin) {
                part.insert(NotShadowCaster);
            }
        }
        commands.spawn((
            Name::new("Sol"),
            InteriorPart,
            Mesh3d(
                people
                    .meshes
                    .add(to_mesh(floor_mesh(room.size.width, room.size.depth))),
            ),
            MeshMaterial3d(floor),
            Transform::from_translation(ORIGIN),
        ));
        let blocks: Vec<(Vec3, Quat, Collider)> = room
            .set
            .solids
            .iter()
            .map(|b| {
                let (min, max) = (Vec3::from(b.min), Vec3::from(b.max));
                let size = (max - min).max(Vec3::splat(0.01));
                (
                    (min + max) / 2.0,
                    Quat::IDENTITY,
                    Collider::cuboid(size.x, size.y, size.z),
                )
            })
            .collect();
        commands.spawn((
            Name::new("Murs et meubles"),
            InteriorPart,
            RigidBody::Static,
            Collider::compound(blocks),
            CollisionLayers::new(
                GameLayer::Building,
                [GameLayer::Player, GameLayer::Vehicle, GameLayer::Police],
            ),
            Transform::from_translation(ORIGIN),
        ));
        for (i, at) in room.lights.iter().enumerate() {
            let [r, g, b] = room.glow;
            commands.spawn((
                Name::new(format!("Lumière {i}")),
                InteriorPart,
                PointLight {
                    color: Color::srgb(r, g, b),
                    intensity: LIGHT_INTENSITY * room.size.height / 3.8,
                    range: LIGHT_RANGE,
                    shadow_maps_enabled: i == 0,
                    ..default()
                },
                Transform::from_translation(ORIGIN + Vec3::from(*at)),
            ));
        }
        for (i, p) in room.people.iter().enumerate() {
            let look = Look::civilian(seed + 13 * i as u64);
            let place = |at: [f32; 2]| ORIGIN + Vec3::new(at[0], 0.0, at[1]);
            let client = people.spawn(
                commands,
                look,
                0.31 * i as f32,
                Transform::from_translation(place(p.at)).with_rotation(facing(p.yaw)),
            );
            let calm = Calm {
                act: match p.doing {
                    Doing::Stand => Act::Free,
                    Doing::Sit => Act::Sit,
                    Doing::Talk => Act::Talk,
                    Doing::Phone => Act::Phone,
                },
                seat: (p.doing == Doing::Sit).then(|| [place(p.at), place(p.standing())]),
            };
            commands.entity(client).insert((
                Name::new("Client"),
                InteriorPart,
                calm,
                Temper::bystander(),
            ));
        }
        self.racks(commands, people, &room.racks);
        for (spot, show) in room.cars.iter().zip(shows) {
            self.car(commands, spot, *show);
        }
    }

    /// Armes au râtelier : canon vers la droite, une par crochet.
    fn racks(&self, commands: &mut Commands, people: &mut RigFactory, racks: &[([f32; 3], f32)]) {
        const SHOWN: [WeaponKind; 8] = [
            WeaponKind::AssaultRifle,
            WeaponKind::SniperRifle,
            WeaponKind::Shotgun,
            WeaponKind::RocketLauncher,
            WeaponKind::Pistol,
            WeaponKind::SubmachineGun,
            WeaponKind::Knife,
            WeaponKind::Pistol,
        ];
        for (([x, y, z], yaw), kind) in racks.iter().zip(SHOWN) {
            let gun = spawn_weapon_model(
                commands,
                &mut people.meshes,
                &mut people.materials,
                kind,
                Transform::from_translation(ORIGIN + Vec3::new(*x, *y, *z))
                    .with_rotation(
                        Quat::from_rotation_y(*yaw)
                            * Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2),
                    )
                    .with_scale(Vec3::splat(RACK_SCALE)),
                Visibility::default(),
            );
            commands.entity(gun).insert(InteriorPart);
        }
    }

    /// Voiture de décor : la carrosserie du jeu et un collider fixe, sans composant `Vehicle`
    /// (on ne peut ni la prendre ni la voler).
    fn car(&self, commands: &mut Commands, spot: &CarSpot, (spec, paint): Show) {
        let (Some(fleet), Some(spec)) = (&self.fleet, SPECS.get(spec)) else {
            return;
        };
        let size = fleet.size(spec.body());
        let car = commands
            .spawn((
                Name::new(format!("{} (exposée)", spec.full_name())),
                InteriorPart,
                RigidBody::Static,
                Collider::cuboid(size.x, size.y, size.z),
                CollisionLayers::new(GameLayer::Building, [GameLayer::Player]),
                Transform::from_translation(
                    ORIGIN + Vec3::new(spot.at[0], spot.lift + size.y / 2.0, spot.at[1]),
                )
                .with_rotation(facing(spot.yaw)),
                Visibility::default(),
            ))
            .id();
        fleet.attach(commands, car, spec.body(), paint);
    }
}

/// Les modèles vedettes d'une concession : les plus chers du catalogue, de types différents.
pub fn showroom_cars() -> Vec<Show> {
    [
        VehicleKind::Race,
        VehicleKind::Sports,
        VehicleKind::LuxurySuv,
    ]
    .into_iter()
    .enumerate()
    .filter_map(|(i, kind)| {
        let best = SPECS
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind == kind)
            .max_by_key(|(_, s)| s.value)?;
        Some((best.0, best.1.brand + 2 * i))
    })
    .collect()
}

/// Sol de `w` × `d` m, dont la texture se répète tous les `FLOOR_METRES`.
fn floor_mesh(w: f32, d: f32) -> MeshData {
    let (x, z) = (w / 2.0 + 0.3, d / 2.0 + 0.3);
    let mut m = MeshData::default();
    let uv = |x: f32, z: f32| [x / print::FLOOR_METRES, z / print::FLOOR_METRES];
    m.push_quad(
        [[-x, 0.0, z], [x, 0.0, z], [x, 0.0, -z], [-x, 0.0, -z]],
        [uv(-x, z), uv(x, z), uv(x, -z), uv(-x, -z)],
        [0.0, 1.0, 0.0],
        [1.0; 4],
    );
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dealer_shows_three_different_cars() {
        let cars = showroom_cars();
        assert_eq!(cars.len(), 3);
        let kinds: std::collections::HashSet<_> =
            cars.iter().map(|c| SPECS[c.0].kind as usize).collect();
        assert_eq!(kinds.len(), 3);
    }

    #[test]
    fn the_floor_repeats_every_three_metres() {
        let m = floor_mesh(12.0, 9.0);
        let u: Vec<f32> = m.uvs.iter().map(|u| u[0]).collect();
        let span =
            u.iter().copied().fold(f32::MIN, f32::max) - u.iter().copied().fold(f32::MAX, f32::min);
        assert!((span - 12.6 / print::FLOOR_METRES).abs() < 1e-4);
    }
}
