use crate::map::MeshData;

use super::{
    Optic, PartNode, Surface, WeaponKind, WeaponModel, WeaponPart, WeaponPoints,
    geometry::{self, append},
};

struct Builder {
    parts: Vec<WeaponPart>,
}

impl Builder {
    fn new() -> Self {
        Self { parts: Vec::new() }
    }

    fn add(&mut self, node: PartNode, surface: Surface, mesh: MeshData) {
        if mesh.is_empty() {
            return;
        }
        if let Some(part) = self
            .parts
            .iter_mut()
            .find(|part| part.node == node && part.surface == surface)
        {
            append(&mut part.mesh, mesh);
        } else {
            self.parts.push(WeaponPart {
                node,
                surface,
                mesh,
            });
        }
    }

    fn finish(self, kind: WeaponKind, points: WeaponPoints) -> WeaponModel {
        WeaponModel {
            kind,
            parts: self.parts,
            points,
        }
    }
}

/// Construit l'un des huit modèles sans système ECS ni ressource Bevy.
pub fn build_weapon(kind: WeaponKind) -> WeaponModel {
    let mut builder = Builder::new();
    let points = match kind {
        WeaponKind::Knife => build_knife(&mut builder),
        WeaponKind::Pistol => build_pistol(&mut builder),
        WeaponKind::SubmachineGun => build_submachine_gun(&mut builder),
        WeaponKind::Shotgun => build_shotgun(&mut builder),
        WeaponKind::AssaultRifle => build_assault_rifle(&mut builder),
        WeaponKind::SniperRifle => build_sniper_rifle(&mut builder),
        WeaponKind::RocketLauncher => build_rocket_launcher(&mut builder),
        WeaponKind::Grenade => build_grenade(&mut builder),
    };
    builder.finish(kind, points)
}

fn build_knife(builder: &mut Builder) -> WeaponPoints {
    add_profile(
        builder,
        PartNode::Root,
        Surface::Blade,
        &[[-0.006, 0.0], [0.026, 0.0], [0.032, 0.18], [0.0, 0.235]],
        0.006,
        0.001,
    );
    add_box(
        builder,
        PartNode::Root,
        Surface::DarkSteel,
        [0.031, 0.012, 0.009],
        [0.0, 0.0, 0.006],
        0.001,
    );
    add_box(
        builder,
        PartNode::Root,
        Surface::Rubber,
        [0.027, 0.025, 0.075],
        [0.0, -0.026, -0.035],
        0.003,
    );
    add_box(
        builder,
        PartNode::Root,
        Surface::Steel,
        [0.05, 0.008, 0.01],
        [0.0, -0.003, 0.012],
        0.001,
    );
    WeaponPoints {
        right_grip: [0.0; 3],
        trigger: [0.0, -0.025, 0.035],
        left_hand: None,
        muzzle: None,
        eye: None,
        optic: None,
    }
}

fn build_pistol(builder: &mut Builder) -> WeaponPoints {
    add_handle(builder, Surface::Polymer);
    add_box(
        builder,
        PartNode::Root,
        Surface::DarkSteel,
        [0.031, 0.028, 0.15],
        [0.0, 0.015, 0.005],
        0.003,
    );
    add_section(
        builder,
        PartNode::Slide,
        Surface::Steel,
        &[
            [-0.014, 0.018],
            [0.014, 0.018],
            [0.014, 0.039],
            [0.009, 0.046],
            [-0.009, 0.046],
            [-0.014, 0.039],
        ],
        -0.085,
        0.115,
        0.0015,
    );
    add_tube(
        builder,
        PartNode::Slide,
        Surface::Aluminum,
        0.006,
        0.085,
        0.145,
        [0.0, 0.03, 0.0],
        14,
    );
    add_box(
        builder,
        PartNode::Magazine,
        Surface::DarkSteel,
        [0.021, 0.083, 0.028],
        [0.0, -0.076, -0.025],
        0.002,
    );
    add_sights(builder, -0.03, 0.105, 0.05);
    let optic = add_optic(builder, 0.074, -0.06, 0.018, 0.046, false);
    WeaponPoints {
        right_grip: [0.0; 3],
        trigger: [0.0, -0.025, 0.035],
        left_hand: Some([0.0, 0.01, 0.09]),
        muzzle: Some([0.0, 0.03, 0.145]),
        eye: Some(behind(optic, 0.17)),
        optic: Some(optic),
    }
}

fn build_submachine_gun(builder: &mut Builder) -> WeaponPoints {
    add_handle(builder, Surface::Polymer);
    add_box(
        builder,
        PartNode::Root,
        Surface::Polymer,
        [0.048, 0.06, 0.22],
        [0.0, 0.025, 0.055],
        0.006,
    );
    add_section(
        builder,
        PartNode::Slide,
        Surface::DarkSteel,
        &[
            [-0.024, 0.0],
            [0.024, 0.0],
            [0.024, 0.047],
            [0.016, 0.057],
            [-0.016, 0.057],
            [-0.024, 0.047],
        ],
        -0.045,
        0.2,
        0.002,
    );
    add_tube(
        builder,
        PartNode::Slide,
        Surface::Steel,
        0.008,
        0.17,
        0.34,
        [0.0, 0.03, 0.0],
        16,
    );
    add_box(
        builder,
        PartNode::Magazine,
        Surface::Polymer,
        [0.029, 0.16, 0.047],
        [0.0, -0.105, 0.08],
        0.004,
    );
    add_box(
        builder,
        PartNode::Root,
        Surface::Rubber,
        [0.04, 0.044, 0.12],
        [0.0, 0.025, -0.105],
        0.006,
    );
    add_rail(builder, 0.01, 0.16, 0.062, 0.018);
    add_sights(builder, -0.09, 0.29, 0.056);
    let optic = add_optic(builder, 0.112, 0.045, 0.027, 0.07, true);
    WeaponPoints {
        right_grip: [0.0; 3],
        trigger: [0.0, -0.025, 0.035],
        left_hand: Some([0.0, 0.025, 0.18]),
        muzzle: Some([0.0, 0.03, 0.34]),
        eye: Some(behind(optic, 0.145)),
        optic: Some(optic),
    }
}

fn build_shotgun(builder: &mut Builder) -> WeaponPoints {
    add_handle(builder, Surface::Wood);
    add_box(
        builder,
        PartNode::Root,
        Surface::Wood,
        [0.065, 0.105, 0.24],
        [0.0, -0.01, -0.22],
        0.012,
    );
    add_box(
        builder,
        PartNode::Root,
        Surface::Steel,
        [0.045, 0.055, 0.17],
        [0.0, 0.027, 0.015],
        0.006,
    );
    add_section(
        builder,
        PartNode::Slide,
        Surface::Steel,
        &[
            [-0.02, 0.0],
            [0.02, 0.0],
            [0.02, 0.046],
            [0.014, 0.054],
            [-0.014, 0.054],
            [-0.02, 0.046],
        ],
        -0.055,
        0.12,
        0.002,
    );
    add_box(
        builder,
        PartNode::Slide,
        Surface::Wood,
        [0.05, 0.047, 0.14],
        [0.0, 0.027, 0.18],
        0.009,
    );
    add_tube(
        builder,
        PartNode::Barrel,
        Surface::Steel,
        0.009,
        0.09,
        0.56,
        [0.0, 0.042, 0.0],
        18,
    );
    add_tube(
        builder,
        PartNode::Barrel,
        Surface::DarkSteel,
        0.011,
        0.08,
        0.36,
        [0.0, 0.011, 0.0],
        16,
    );
    // Cartouches de réserve, sur le flanc gauche.
    for i in 0..4 {
        add_box(
            builder,
            PartNode::Magazine,
            Surface::Brass,
            [0.012, 0.05, 0.016],
            [0.029, 0.025, -0.045 + i as f32 * 0.02],
            0.002,
        );
    }
    add_sights(builder, -0.07, 0.51, 0.055);
    let optic = add_optic(builder, 0.106, 0.04, 0.029, 0.054, false);
    WeaponPoints {
        right_grip: [0.0; 3],
        trigger: [0.0, -0.025, 0.035],
        left_hand: Some([0.0, 0.025, 0.2]),
        muzzle: Some([0.0, 0.042, 0.56]),
        eye: Some(behind(optic, 0.15)),
        optic: Some(optic),
    }
}

fn build_assault_rifle(builder: &mut Builder) -> WeaponPoints {
    add_handle(builder, Surface::Polymer);
    add_box(
        builder,
        PartNode::Root,
        Surface::Polymer,
        [0.07, 0.105, 0.23],
        [0.0, -0.012, -0.22],
        0.009,
    );
    add_box(
        builder,
        PartNode::Root,
        Surface::Sand,
        [0.045, 0.055, 0.19],
        [0.0, 0.026, 0.025],
        0.004,
    );
    add_section(
        builder,
        PartNode::Slide,
        Surface::Steel,
        &[[-0.022, 0.0], [0.022, 0.0], [0.022, 0.044], [-0.022, 0.044]],
        -0.07,
        0.18,
        0.0015,
    );
    builder.add(
        PartNode::Root,
        Surface::Sand,
        geometry::rail(-0.08, 0.18, 0.048, 0.024),
    );
    add_tube(
        builder,
        PartNode::Barrel,
        Surface::Steel,
        0.009,
        0.14,
        0.61,
        [0.0, 0.023, 0.0],
        18,
    );
    add_box(
        builder,
        PartNode::Magazine,
        Surface::Polymer,
        [0.037, 0.15, 0.06],
        [0.0, -0.09, 0.055],
        0.006,
    );
    // Garde-main : la main gauche s'y pose.
    add_box(
        builder,
        PartNode::Root,
        Surface::Sand,
        [0.046, 0.046, 0.18],
        [0.0, 0.009, 0.27],
        0.006,
    );
    add_sights(builder, -0.08, 0.45, 0.045);
    let optic = add_optic(builder, 0.108, 0.05, 0.03, 0.057, true);
    WeaponPoints {
        right_grip: [0.0; 3],
        trigger: [0.0, -0.025, 0.035],
        left_hand: Some([0.0, 0.004, 0.285]),
        muzzle: Some([0.0, 0.023, 0.61]),
        eye: Some(behind(optic, 0.145)),
        optic: Some(optic),
    }
}

fn build_sniper_rifle(builder: &mut Builder) -> WeaponPoints {
    add_handle(builder, Surface::OlivePolymer);
    add_box(
        builder,
        PartNode::Root,
        Surface::OlivePolymer,
        [0.078, 0.11, 0.32],
        [0.0, -0.004, -0.25],
        0.01,
    );
    add_box(
        builder,
        PartNode::Root,
        Surface::Steel,
        [0.045, 0.055, 0.22],
        [0.0, 0.027, 0.02],
        0.005,
    );
    add_section(
        builder,
        PartNode::Slide,
        Surface::Steel,
        &[[-0.02, 0.0], [0.02, 0.0], [0.02, 0.042], [-0.02, 0.042]],
        -0.095,
        0.18,
        0.0015,
    );
    add_tube(
        builder,
        PartNode::Root,
        Surface::Steel,
        0.009,
        0.15,
        0.83,
        [0.0, 0.023, 0.0],
        20,
    );
    add_tube(
        builder,
        PartNode::Root,
        Surface::Aluminum,
        0.018,
        -0.15,
        0.3,
        [0.0, 0.09, 0.0],
        20,
    );
    add_box(
        builder,
        PartNode::Magazine,
        Surface::Steel,
        [0.037, 0.11, 0.055],
        [0.0, -0.07, 0.05],
        0.004,
    );
    add_sights(builder, -0.1, 0.68, 0.05);
    // Oculaire, objectif et tourelles de la lunette.
    for (radius, z0, z1) in [(0.024, -0.15, -0.09), (0.029, 0.22, 0.31)] {
        add_tube(
            builder,
            PartNode::Optic,
            Surface::DarkSteel,
            radius,
            z0,
            z1,
            [0.0, 0.09, 0.0],
            24,
        );
    }
    add_turret(builder, [0.0, 0.108, 0.06], true, 0.012, 0.02);
    add_turret(builder, [0.018, 0.09, 0.06], false, 0.012, 0.018);
    let optic = Optic {
        lens: [0.0, 0.09, -0.15],
        radius: 0.024,
    };
    add_box(
        builder,
        PartNode::Root,
        Surface::Steel,
        [0.015, 0.06, 0.018],
        [0.0, -0.055, 0.34],
        0.002,
    );
    WeaponPoints {
        right_grip: [0.0; 3],
        trigger: [0.0, -0.025, 0.035],
        left_hand: Some([0.0, 0.0, 0.3]),
        muzzle: Some([0.0, 0.023, 0.83]),
        eye: Some(behind(optic, 0.11)),
        optic: Some(optic),
    }
}

fn build_rocket_launcher(builder: &mut Builder) -> WeaponPoints {
    add_handle(builder, Surface::Polymer);
    add_tube(
        builder,
        PartNode::Root,
        Surface::OlivePolymer,
        0.043,
        -0.31,
        0.47,
        [0.0, 0.07, 0.0],
        24,
    );
    add_tube(
        builder,
        PartNode::Root,
        Surface::DarkSteel,
        0.05,
        -0.3,
        -0.25,
        [0.0, 0.07, 0.0],
        24,
    );
    add_tube(
        builder,
        PartNode::Slide,
        Surface::Steel,
        0.046,
        0.36,
        0.43,
        [0.0, 0.07, 0.0],
        24,
    );
    add_tube(
        builder,
        PartNode::Magazine,
        Surface::DarkSteel,
        0.012,
        -0.08,
        -0.01,
        [0.0, -0.025, 0.0],
        14,
    );
    builder.add(
        PartNode::Rocket,
        Surface::OlivePolymer,
        geometry::translate(
            geometry::profile_extruded(
                &[[-0.013, 0.32], [0.013, 0.32], [0.011, 0.59], [0.0, 0.65]],
                0.026,
                0.002,
            ),
            [0.0, 0.07, 0.0],
        ),
    );
    add_box(
        builder,
        PartNode::Rocket,
        Surface::Brass,
        [0.031, 0.004, 0.024],
        [0.0, 0.07, 0.37],
        0.001,
    );
    add_sights(builder, -0.22, 0.33, 0.118);
    let optic = add_optic(builder, 0.209, -0.06, 0.026, 0.112, true);
    WeaponPoints {
        right_grip: [0.0; 3],
        trigger: [0.0, -0.025, 0.035],
        left_hand: Some([0.0, 0.065, 0.26]),
        muzzle: Some([0.0, 0.07, 0.47]),
        eye: Some(behind(optic, 0.15)),
        optic: Some(optic),
    }
}

fn build_grenade(builder: &mut Builder) -> WeaponPoints {
    builder.add(
        PartNode::Root,
        Surface::OlivePolymer,
        geometry::translate(
            geometry::rotate_x(
                geometry::lathe(
                    &[
                        [-0.037, 0.0],
                        [-0.032, 0.025],
                        [-0.018, 0.034],
                        [0.012, 0.034],
                        [0.029, 0.025],
                        [0.034, 0.012],
                    ],
                    20,
                ),
                -std::f32::consts::FRAC_PI_2,
            ),
            [0.0, -0.04, 0.0],
        ),
    );
    builder.add(
        PartNode::Root,
        Surface::DarkSteel,
        geometry::translate(
            geometry::rotate_x(
                geometry::ribbed_ring(0.035, -0.005, 0.047, 8, 20),
                -std::f32::consts::FRAC_PI_2,
            ),
            [0.0, -0.04, 0.0],
        ),
    );
    add_box(
        builder,
        PartNode::Root,
        Surface::Steel,
        [0.025, 0.012, 0.061],
        [0.0, 0.025, -0.002],
        0.002,
    );
    add_box(
        builder,
        PartNode::Root,
        Surface::Aluminum,
        [0.012, 0.012, 0.05],
        [0.0, 0.018, -0.01],
        0.001,
    );
    WeaponPoints {
        right_grip: [0.0; 3],
        trigger: [0.0, -0.025, 0.035],
        left_hand: None,
        muzzle: None,
        eye: None,
        optic: None,
    }
}

fn add_handle(builder: &mut Builder, grip_surface: Surface) {
    add_profile(
        builder,
        PartNode::Root,
        grip_surface,
        &[
            [-0.13, -0.055],
            [-0.025, -0.075],
            [-0.005, 0.005],
            [-0.035, 0.035],
        ],
        0.034,
        0.003,
    );
    add_profile(
        builder,
        PartNode::Root,
        Surface::Rubber,
        &[
            [-0.112, -0.043],
            [-0.043, -0.058],
            [-0.03, -0.005],
            [-0.094, 0.013],
        ],
        0.036,
        0.001,
    );
    for i in 0..5 {
        add_box(
            builder,
            PartNode::Root,
            Surface::DarkSteel,
            [0.034, 0.002, 0.003],
            [0.0, -0.045 - i as f32 * 0.012, -0.018],
            0.0005,
        );
    }
    add_box(
        builder,
        PartNode::Root,
        Surface::Steel,
        [0.004, 0.022, 0.004],
        [0.0, -0.025, 0.035],
        0.001,
    );
    add_profile(
        builder,
        PartNode::Root,
        Surface::DarkSteel,
        &[
            [-0.018, 0.022],
            [-0.018, 0.06],
            [-0.056, 0.06],
            [-0.063, 0.05],
            [-0.061, 0.03],
        ],
        0.012,
        0.001,
    );
}

fn add_sights(builder: &mut Builder, rear_z: f32, front_z: f32, y: f32) {
    add_box(
        builder,
        PartNode::RearSight,
        Surface::Steel,
        [0.02, 0.014, 0.01],
        [0.0, y, rear_z],
        0.001,
    );
    add_box(
        builder,
        PartNode::FrontSight,
        Surface::Steel,
        [0.004, 0.018, 0.008],
        [0.0, y, front_z],
        0.001,
    );
}

/// Position de l'œil, à `distance` derrière le verre.
fn behind(optic: Optic, distance: f32) -> [f32; 3] {
    let [x, y, z] = optic.lens;
    [x, y, z - distance]
}

/// Optique ronde à travers laquelle on voit : une bague creuse, évasée vers l'avant pour ne pas
/// montrer ses parois, posée sur un pied qui part de `base` (le dessus de l'arme). `turrets`
/// ajoute les molettes de réglage, au-dessus et sur le flanc gauche.
fn add_optic(
    builder: &mut Builder,
    height: f32,
    rear: f32,
    radius: f32,
    base: f32,
    turrets: bool,
) -> Optic {
    const SIDES: usize = 48;
    let wall = radius * 0.13;
    let front = rear + radius * 1.5;
    let wide = radius * 1.22;
    let outer = wide + wall;
    let at = [0.0, height, 0.0];
    let ring = |outline: &[[f32; 2]]| geometry::translate(geometry::hollow(outline, SIDES), at);
    // Lèvre arrière, claire : c'est elle qui dessine le cercle autour de la cible.
    builder.add(
        PartNode::Optic,
        Surface::Aluminum,
        ring(&[
            [rear, radius],
            [rear + wall * 1.4, radius],
            [rear + wall * 1.4, radius + wall],
            [rear + wall * 0.4, radius + wall],
            [rear, radius + wall * 0.6],
        ]),
    );
    builder.add(
        PartNode::Optic,
        Surface::DarkSteel,
        ring(&[
            [rear + wall * 1.4, radius + wall * 0.1],
            [front, wide],
            [front, outer],
            [rear + wall * 1.4, radius + wall * 0.9],
        ]),
    );
    // Sous la bague, qui s'évase : plus haut ou plus loin, le pied se verrait dans le verre.
    let foot = height - outer.min(radius * 1.14);
    add_section(
        builder,
        PartNode::Optic,
        Surface::DarkSteel,
        &[
            [-radius * 0.55, base],
            [radius * 0.55, base],
            [radius * 0.36, foot],
            [-radius * 0.36, foot],
        ],
        rear + wall,
        rear + radius * 0.75,
        0.0008,
    );
    if turrets {
        let mid = (rear + front) * 0.5;
        let side = outer - wall * 0.3;
        add_turret(
            builder,
            [0.0, height + side, mid],
            true,
            radius * 0.42,
            radius * 0.55,
        );
        add_turret(
            builder,
            [side, height, mid],
            false,
            radius * 0.42,
            radius * 0.6,
        );
        add_box(
            builder,
            PartNode::Optic,
            Surface::DarkSteel,
            [radius * 0.3, radius * 0.6, radius * 0.7],
            [-side - radius * 0.12, height, mid],
            radius * 0.08,
        );
    }
    Optic {
        lens: [0.0, height, rear],
        radius,
    }
}

/// Molette crantée posée en `at`, vers le haut (`up`) ou vers la gauche de l'arme.
fn add_turret(builder: &mut Builder, at: [f32; 3], up: bool, radius: f32, height: f32) {
    let stand = |mesh| {
        let mesh = if up {
            geometry::rotate_x(mesh, -std::f32::consts::FRAC_PI_2)
        } else {
            geometry::rotate_y(mesh, std::f32::consts::FRAC_PI_2)
        };
        geometry::translate(mesh, at)
    };
    let neck = geometry::tube(radius * 0.7, 0.0, height * 0.3, 20);
    builder.add(PartNode::Optic, Surface::DarkSteel, stand(neck));
    let mut knob = geometry::tube(radius * 0.94, height * 0.25, height * 1.25, 20);
    for i in 0..20 {
        let (sin, cos) = (std::f32::consts::TAU * i as f32 / 20.0).sin_cos();
        let notch = geometry::cuboid(
            [radius * 0.14, radius * 0.14, height * 0.8],
            [cos * radius * 0.95, sin * radius * 0.95, height * 0.75],
            0.0,
        );
        append(&mut knob, notch);
    }
    builder.add(PartNode::Optic, Surface::Polymer, stand(knob));
}

fn add_rail(builder: &mut Builder, z0: f32, z1: f32, y: f32, width: f32) {
    builder.add(
        PartNode::Root,
        Surface::Aluminum,
        geometry::rail(z0, z1, y, width),
    );
}

fn add_profile(
    builder: &mut Builder,
    node: PartNode,
    surface: Surface,
    points: &[[f32; 2]],
    width: f32,
    bevel: f32,
) {
    builder.add(
        node,
        surface,
        geometry::profile_extruded(points, width, bevel),
    );
}

fn add_section(
    builder: &mut Builder,
    node: PartNode,
    surface: Surface,
    points: &[[f32; 2]],
    z0: f32,
    z1: f32,
    bevel: f32,
) {
    builder.add(
        node,
        surface,
        geometry::section_extruded(points, z0, z1, bevel),
    );
}

fn add_tube(
    builder: &mut Builder,
    node: PartNode,
    surface: Surface,
    radius: f32,
    z0: f32,
    z1: f32,
    offset: [f32; 3],
    sides: usize,
) {
    builder.add(
        node,
        surface,
        geometry::translate(geometry::tube(radius, z0, z1, sides), offset),
    );
}

fn add_box(
    builder: &mut Builder,
    node: PartNode,
    surface: Surface,
    size: [f32; 3],
    center: [f32; 3],
    bevel: f32,
) {
    builder.add(node, surface, geometry::cuboid(size, center, bevel));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_weapon_uses_the_same_right_hand_grip_and_trigger() {
        for kind in WeaponKind::ALL {
            let points = build_weapon(kind).points;
            assert_eq!(points.right_grip, [0.0; 3]);
            assert_eq!(points.trigger, [0.0, -0.025, 0.035]);
        }
    }

    #[test]
    fn firearms_have_forward_muzzles_and_separate_reload_and_sight_parts() {
        for kind in WeaponKind::ALL.into_iter().filter(|kind| kind.is_firearm()) {
            let model = build_weapon(kind);
            let muzzle = model.points.muzzle.expect("une arme à feu a une bouche");
            assert!(muzzle[2] > model.points.right_grip[2]);
            assert!(model.points.left_hand.is_some());
            let eye = model.points.eye.expect("une arme à feu se vise");
            let optic = model.points.optic.expect("une arme à feu a une optique");
            assert_eq!([eye[0], eye[1]], [optic.lens[0], optic.lens[1]]);
            assert!(eye[2] < optic.lens[2]);
            for node in [
                PartNode::Root,
                PartNode::Slide,
                PartNode::Magazine,
                PartNode::FrontSight,
                PartNode::RearSight,
            ] {
                assert!(model.parts.iter().any(|part| part.node == node));
            }
        }
    }

    #[test]
    fn all_models_stay_bounded_and_have_only_valid_triangles() {
        for kind in WeaponKind::ALL {
            let model = build_weapon(kind);
            let triangles: usize = model
                .parts
                .iter()
                .map(|part| part.mesh.indices.len() / 3)
                .sum();
            assert!(triangles > 0 && triangles < 6_000, "{kind:?}: {triangles}");
            for part in model.parts {
                assert_eq!(part.mesh.positions.len(), part.mesh.normals.len());
                assert_eq!(part.mesh.positions.len(), part.mesh.colors.len());
                for indices in part.mesh.indices.as_chunks::<3>().0 {
                    let a = part.mesh.positions[indices[0] as usize];
                    let b = part.mesh.positions[indices[1] as usize];
                    let c = part.mesh.positions[indices[2] as usize];
                    assert!(triangle_area_squared(a, b, c) > 1e-14);
                }
            }
        }
    }

    /// Rien ne bouche le verre : seul le canon et les visées mécaniques peuvent y passer, et le
    /// jeu les cache pendant la visée.
    #[test]
    fn the_lens_is_clear() {
        for kind in WeaponKind::ALL
            .into_iter()
            .filter(|kind| kind.is_firearm() && !matches!(kind, WeaponKind::SniperRifle))
        {
            let model = build_weapon(kind);
            let eye = model.points.eye.expect("œil");
            let optic = model.points.optic.expect("optique");
            let clear = optic.radius / (optic.lens[2] - eye[2]) * 0.8;
            for part in model.parts.iter().filter(|part| {
                !matches!(
                    part.node,
                    PartNode::Barrel | PartNode::FrontSight | PartNode::RearSight
                )
            }) {
                for p in &part.mesh.positions {
                    let ahead = p[2] - eye[2];
                    if ahead < 0.05 {
                        continue;
                    }
                    let off = (p[0] - eye[0]).hypot(p[1] - eye[1]) / ahead;
                    assert!(off > clear, "{kind:?} {:?} : {off} < {clear}", part.node);
                }
            }
        }
    }

    fn triangle_area_squared(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]
    }
}
