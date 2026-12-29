//! Tests de la carrosserie, des roues, des portes et des détails (P58, P59).

use std::collections::HashSet;
use std::path::Path;

use bevy::math::Vec3;

use super::details::{Car, build_car, driver_seat};
use super::loft::{BodyMesh, Kit, Slot};
use super::spec::{BodySpec, Equipment, KINDS};
use crate::map::MeshData;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"))
}

fn all_specs() -> Vec<(&'static str, BodySpec)> {
    KINDS
        .iter()
        .map(|k| (*k, BodySpec::load(root(), k).expect("fiche valide")))
        .collect()
}

const SHELL: [Slot; 3] = [Slot::Paint, Slot::Glass, Slot::Trim];

/// La coque et ses portes, sans les détails posés dessus.
fn shell_vertices(spec: &BodySpec, lvl: usize) -> Vec<[f32; 3]> {
    let kit = Kit::build(spec, lvl);
    let mut v = Vec::new();
    let bodies = std::iter::once(&kit.body).chain(kit.doors.iter().map(|d| &d.mesh));
    for b in bodies {
        for s in SHELL {
            v.extend(b[s].positions.iter().copied());
        }
    }
    v
}

fn every_mesh(car: &Car) -> Vec<(&'static str, &MeshData)> {
    let mut out: Vec<(&'static str, &MeshData)> = Vec::new();
    let bodies: Vec<&BodyMesh> = std::iter::once(&car.body)
        .chain(car.doors.iter().map(|d| &d.mesh))
        .collect();
    for b in bodies {
        for (_, m) in b.iter() {
            out.push(("pièce", m));
        }
    }
    out.push(("pneu", &car.wheel.tyre));
    out.push(("jante", &car.wheel.rim));
    out.push(("frein", &car.wheel.brake));
    out
}

#[test]
fn measure_counts() {
    for (k, s) in all_specs() {
        let c: Vec<usize> = (0..3)
            .map(|l| {
                let car = build_car(&s, l);
                car.body.triangle_count()
                    + car
                        .doors
                        .iter()
                        .map(|d| d.mesh.triangle_count())
                        .sum::<usize>()
            })
            .collect();
        let w: Vec<usize> = (0..3)
            .map(|l| {
                let car = build_car(&s, l);
                [&car.wheel.tyre, &car.wheel.rim, &car.wheel.brake]
                    .iter()
                    .map(|m| m.indices.len() / 3)
                    .sum()
            })
            .collect();
        println!("{k}: voiture {c:?}, une roue {w:?}");
    }
}

#[test]
fn every_sheet_loads_and_validates() {
    assert_eq!(all_specs().len(), 10);
}

#[test]
fn shell_is_mirror_symmetric() {
    for (k, s) in all_specs() {
        let key = |p: [f32; 3]| {
            (
                (p[0] * 500.0).round() as i32,
                (p[1] * 500.0).round() as i32,
                (p[2] * 500.0).round() as i32,
            )
        };
        let v = shell_vertices(&s, 2);
        let set: HashSet<_> = v.iter().copied().map(key).collect();
        for p in &v {
            let m = key([-p[0], p[1], p[2]]);
            let near = [-1, 0, 1]
                .iter()
                .any(|d| set.contains(&(m.0 + d, m.1, m.2)));
            assert!(near, "{k}: pas de reflet pour {p:?}");
        }
    }
}

#[test]
fn sheet_dimensions_hold_to_one_centimetre() {
    for (k, s) in all_specs() {
        for lvl in 0..3 {
            let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
            let mut all = shell_vertices(&s, lvl);
            let mut kit = Kit::build(&s, lvl);
            kit.add_cargo();
            all.extend(kit.body[Slot::Paint].positions.iter());
            for p in all {
                lo = lo.min(p.into());
                hi = hi.max(p.into());
            }
            let cargo_w = s.cargo.map_or(0.0, |c| c.width);
            let width = s.width.max(cargo_w);
            assert!(
                (hi.x - lo.x - width).abs() < 0.01,
                "{k}/{lvl} largeur {}",
                hi.x - lo.x
            );
            assert!(
                (hi.z - lo.z - s.length).abs() < 0.01,
                "{k}/{lvl} longueur {}",
                hi.z - lo.z
            );
            assert!((hi.y - s.top()).abs() < 0.01, "{k}/{lvl} hauteur {}", hi.y);
            assert!((lo.z + hi.z).abs() < 0.01, "{k}/{lvl} décentrée");
        }
    }
}

#[test]
fn wheels_fit_in_their_arches_with_clearance() {
    for (k, s) in all_specs() {
        let (zf, zr) = s.axles();
        let yc = s.wheel_radius + 0.005;
        let x_in = s.width / 2.0 - s.tyre_width - 0.04;
        let x_out = s.width / 2.0 - 0.04;
        for lvl in 0..3 {
            for p in shell_vertices(&s, lvl) {
                let x = p[0].abs();
                if x < x_in || x > x_out {
                    continue;
                }
                for za in [zf, zr] {
                    let d = ((p[2] - za).powi(2) + (p[1] - yc).powi(2)).sqrt();
                    assert!(
                        d >= s.wheel_radius + 0.01,
                        "{k}/{lvl}: sommet {p:?} dans la roue (distance {d:.3} < {})",
                        s.wheel_radius
                    );
                }
            }
        }
    }
}

#[test]
fn every_car_has_four_wheels_of_the_sheet_size() {
    for (k, s) in all_specs() {
        for lvl in 0..3 {
            let car = build_car(&s, lvl);
            assert_eq!(car.mounts.len(), 4);
            let mut seen = HashSet::new();
            for m in car.mounts {
                assert!(
                    (m.pos.y - (s.wheel_radius + 0.005)).abs() < 1e-4,
                    "{k}: hauteur d'axe"
                );
                assert_eq!(
                    m.flip,
                    m.pos.x < 0.0,
                    "{k}: seules les roues de droite sont retournées"
                );
                seen.insert(((m.pos.x * 100.0) as i32, (m.pos.z * 100.0) as i32));
            }
            assert_eq!(seen.len(), 4, "{k}: quatre positions distinctes");
            // la roue : rayon et largeur de la fiche, à 1 cm près
            let (mut rmax, mut xmin, mut xmax) = (0.0_f32, f32::MAX, f32::MIN);
            for p in &car.wheel.tyre.positions {
                rmax = rmax.max((p[1] * p[1] + p[2] * p[2]).sqrt());
                xmin = xmin.min(p[0]);
                xmax = xmax.max(p[0]);
            }
            assert!(
                (rmax - s.wheel_radius).abs() < 0.01,
                "{k}/{lvl}: rayon {rmax}"
            );
            assert!(
                (xmax - xmin - s.tyre_width).abs() < 0.02,
                "{k}/{lvl}: largeur {}",
                xmax - xmin
            );
            assert!(!car.wheel.rim.is_empty(), "{k}/{lvl}: jante");
        }
    }
}

#[test]
fn doors_are_separate_parts_hinged_on_their_front_edge() {
    for (k, s) in all_specs() {
        let car = build_car(&s, 2);
        assert_eq!(car.doors.len(), 2, "{k}: deux portes avant");
        assert!(
            car.doors[0].side > 0.0 && car.doors[1].side < 0.0,
            "{k}: gauche puis droite"
        );
        for d in &car.doors {
            let (mut zmax, mut zmin, mut xmax) = (f32::MIN, f32::MAX, 0.0_f32);
            for s in SHELL {
                for p in &d.mesh[s].positions {
                    zmax = zmax.max(p[2]);
                    zmin = zmin.min(p[2]);
                    xmax = xmax.max(p[0].abs());
                }
            }
            assert!(
                (d.hinge[2] - zmax).abs() < 0.003,
                "{k}: charnière z = {} mais le bord avant est à {zmax}",
                d.hinge[2]
            );
            assert!(
                zmax - zmin > 0.5,
                "{k}: porte de {} m seulement",
                zmax - zmin
            );
            assert!(d.hinge[0].signum() == d.side, "{k}: charnière du bon côté");
            assert!(
                d.hinge[0].abs() > s.width / 2.0 * 0.7,
                "{k}: charnière sur la peau"
            );
            assert!(
                !d.mesh[Slot::Paint].is_empty() && !d.mesh[Slot::Glass].is_empty(),
                "{k}: peinture et vitre"
            );
        }
        // aux niveaux 0 et 1, les portes restent dans la coque
        for lvl in 0..2 {
            assert!(build_car(&s, lvl).doors.is_empty(), "{k}/{lvl}");
        }
    }
}

#[test]
fn every_lamp_slot_is_filled_on_every_type() {
    for (k, s) in all_specs() {
        for lvl in 0..3 {
            let car = build_car(&s, lvl);
            for slot in [
                Slot::Head,
                Slot::Drl,
                Slot::Tail,
                Slot::Brake,
                Slot::Reverse,
                Slot::Indicator,
                Slot::Lens,
            ] {
                assert!(
                    !car.body[slot].is_empty(),
                    "{k}/{lvl}: emplacement {slot:?} vide"
                );
            }
            assert!(!car.body[Slot::Plate].is_empty(), "{k}/{lvl}: plaques");
            assert!(
                lvl == 0 || !car.body[Slot::Chrome].is_empty(),
                "{k}/{lvl}: chrome"
            );
        }
    }
}

#[test]
fn police_and_taxi_carry_their_equipment_and_the_others_do_not() {
    for (k, s) in all_specs() {
        let car = build_car(&s, 2);
        let all_parts = |slot: Slot| {
            !car.body[slot].is_empty() || car.doors.iter().any(|d| !d.mesh[slot].is_empty())
        };
        let police = s.equipment == Equipment::Police;
        let taxi = s.equipment == Equipment::Taxi;
        assert_eq!(
            all_parts(Slot::SirenRed) && all_parts(Slot::SirenBlue),
            police,
            "{k}: gyrophare"
        );
        assert_eq!(all_parts(Slot::Decal), police, "{k}: lettres POLICE");
        assert_eq!(all_parts(Slot::TaxiSign), taxi, "{k}: enseigne");
        assert_eq!(
            !car.body[Slot::Paint].colors.is_empty(),
            police,
            "{k}: livrée par couleurs de sommet"
        );
    }
}

#[test]
fn the_driver_sits_on_the_left_inside_the_cabin() {
    for (k, s) in all_specs() {
        let (hip, roof) = driver_seat(&s);
        eprintln!(
            "{k}: bassin {hip:?}, toit {roof:.2}, place {:.2}",
            roof - hip.y
        );
        assert!(
            hip.x > 0.2,
            "{k}: le conducteur est côté volant (x > 0 dans la fiche)"
        );
        assert!(
            hip.y > s.ground_clearance,
            "{k}: bassin au-dessus du plancher"
        );
        assert!(
            roof < s.top() && roof - hip.y > 0.47,
            "{k}: toit {roof} trop bas"
        );
        assert!(
            hip.z > s.b_pillar_z - 0.3 && hip.z < s.cowl_z,
            "{k}: bassin entre le montant central et le tableau de bord"
        );
    }
}

#[test]
fn the_cabin_has_a_dashboard_a_wheel_and_seats() {
    for (k, s) in all_specs() {
        for lvl in 1..3 {
            let car = build_car(&s, lvl);
            let n = car.body[Slot::Interior].indices.len() / 3;
            assert!(n > 150, "{k}/{lvl}: habitacle trop vide ({n} triangles)");
        }
        // le volant est à gauche (x > 0), sur le tableau de bord
        let car = build_car(&s, 2);
        let drv = car.body[Slot::Interior]
            .positions
            .iter()
            .filter(|p| p[0] > 0.2 && p[1] > 0.7)
            .count();
        let pass = car.body[Slot::Interior]
            .positions
            .iter()
            .filter(|p| p[0] < -0.2 && p[1] > 0.7)
            .count();
        assert!(drv > pass, "{k}: le volant manque côté conducteur");
    }
}

#[test]
fn attributes_are_consistent_and_no_triangle_is_degenerate() {
    for (k, s) in all_specs() {
        for lvl in 0..3 {
            let car = build_car(&s, lvl);
            for (name, m) in every_mesh(&car) {
                let n = m.positions.len();
                assert_eq!(m.normals.len(), n, "{k}/{lvl} {name}");
                assert!(
                    m.colors.is_empty() || m.colors.len() == n,
                    "{k}/{lvl} {name}: couleurs"
                );
                assert!(m.uvs.is_empty() || m.uvs.len() == n, "{k}/{lvl} {name}: uv");
                for nn in &m.normals {
                    let l = Vec3::from(*nn).length();
                    assert!((l - 1.0).abs() < 1e-3, "{k}/{lvl} {name}: normale {nn:?}");
                }
                for t in m.indices.as_chunks::<3>().0.iter() {
                    assert!(
                        t.iter().all(|&i| (i as usize) < n),
                        "{k}/{lvl} {name}: indice hors limites"
                    );
                    let p = |i: u32| Vec3::from(m.positions[i as usize]);
                    let a = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).length() / 2.0;
                    assert!(a > 1e-8, "{k}/{lvl} {name}: triangle dégénéré");
                }
            }
        }
    }
}

#[test]
fn faces_point_outward() {
    for (k, s) in all_specs() {
        let car = build_car(&s, 2);
        let (mut good, mut total) = (0, 0);
        for slot in [Slot::Paint, Slot::Glass] {
            let m = &car.body[slot];
            for t in m.indices.as_chunks::<3>().0.iter() {
                let p = |i: u32| Vec3::from(m.positions[i as usize]);
                let n = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
                let vn: Vec3 = t.iter().map(|&i| Vec3::from(m.normals[i as usize])).sum();
                total += 1;
                if n.dot(vn) > 0.0 {
                    good += 1;
                }
            }
        }
        assert!(
            good as f32 / total as f32 > 0.97,
            "{k}: {good}/{total} faces vers l'extérieur"
        );
    }
}

/// Cercle du volant et lèvre de jante : vus de l'extérieur, pas de l'intérieur.
#[test]
fn a_torus_faces_outward() {
    let m = super::mesh::torus(0.175, 0.015, 14, 5);
    for t in m.indices.as_chunks::<3>().0.iter() {
        let p = |i: u32| Vec3::from(m.positions[i as usize]);
        let n = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
        let vn: Vec3 = t.iter().map(|&i| Vec3::from(m.normals[i as usize])).sum();
        assert!(n.dot(vn) > 0.0, "face retournée");
    }
}

#[test]
fn triangle_counts_are_bounded_per_level() {
    const BODY_MAX: [usize; 3] = [4_500, 14_000, 44_000];
    const WHEEL_MAX: [usize; 3] = [700, 2_600, 5_500];
    for (k, s) in all_specs() {
        let mut totals = Vec::new();
        for lvl in 0..3 {
            let car = build_car(&s, lvl);
            let body = car.body.triangle_count()
                + car
                    .doors
                    .iter()
                    .map(|d| d.mesh.triangle_count())
                    .sum::<usize>();
            let wheel: usize = [&car.wheel.tyre, &car.wheel.rim, &car.wheel.brake]
                .iter()
                .map(|m| m.indices.len() / 3)
                .sum();
            assert!(
                body <= BODY_MAX[lvl],
                "{k}: niveau {lvl}, coque {body} triangles (max {})",
                BODY_MAX[lvl]
            );
            assert!(
                wheel <= WHEEL_MAX[lvl],
                "{k}: niveau {lvl}, roue {wheel} triangles (max {})",
                WHEEL_MAX[lvl]
            );
            totals.push(body);
        }
        assert!(
            totals[0] < totals[1] && totals[1] < totals[2],
            "{k}: les niveaux doivent s'étoffer {totals:?}"
        );
    }
}

#[test]
fn a_value_out_of_range_is_refused_with_a_clear_message() {
    let text = std::fs::read_to_string(root().join("vehicles/berline.json")).expect("fiche");
    let bad = text.replace("\"wheel_radius\": 0.345", "\"wheel_radius\": 0.9");
    let err = BodySpec::parse(&bad).expect_err("refusée");
    assert!(
        err.contains("wheel_radius") && err.contains("hors de"),
        "{err}"
    );
    let unknown = text.replace("\"style\"", "\"stile\"");
    assert!(BodySpec::parse(&unknown).is_err());
    let spokes = text.replace("\"spokes\": 10", "\"spokes\": 7");
    assert!(
        BodySpec::parse(&spokes)
            .expect_err("refusée")
            .contains("spokes")
    );
}
