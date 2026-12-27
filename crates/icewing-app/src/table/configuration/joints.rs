//! Ruch części wokół osi zawiasów, bez kurczenia skrzydeł na zakręcie.
//! Wszystkie współrzędne pozostają w lokalnym układzie siatki z paczki.

use bevy::{mesh::VertexAttributeValues, prelude::*};

pub(super) struct Rig {
    pub mesh: Handle<Mesh>,
    joints: Vec<Joint>,
}

struct Joint {
    turn: Vec3,
    delay: f32,
    points: Vec<Point>,
}

/// Wektor od osi i normalna odnoszą się do drugiej siatki (t = 1).
struct Point {
    index: usize,
    pivot: Vec3,
    arm: Vec3,
    slide: Vec3,
    normal: Vec3,
}

impl Joint {
    fn add(&mut self, index: usize, from: Vec3, to: Vec3, normal: Vec3) {
        // Cięciwa i kąt wyznaczają promień łuku. Przesunięcie wzdłuż
        // osi dotyczy wysuwanych segmentów podpór droidów.
        let axis = self.turn.normalize();
        let slide = axis * axis.dot(to - from);
        let chord = to - from - slide;
        let arm = (chord - axis.cross(chord) / (self.turn.length() * 0.5).tan()) * 0.5;
        self.points.push(Point {
            index,
            pivot: to - arm,
            arm,
            slide,
            normal,
        });
    }

    fn sample(&self, t: f32) -> (Quat, f32) {
        let u = ((t - self.delay) / (1. - self.delay)).clamp(0., 1.);
        let offset = u * u * (3. - 2. * u) - 1.;
        (Quat::from_scaled_axis(self.turn * offset), offset)
    }
}

impl Rig {
    pub fn new(
        xws: &str,
        default: &Handle<Mesh>,
        alternate: &Handle<Mesh>,
        meshes: &mut Assets<Mesh>,
    ) -> Option<Self> {
        let a = meshes.get(default)?;
        let b = meshes.get(alternate)?;
        let pos = b.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
        let normals = b.attribute(Mesh::ATTRIBUTE_NORMAL)?.as_float3()?;
        if normals.len() != pos.len() {
            return None;
        }
        let joints = match xws {
            "t65xwing" | "t70xwing" | "asf01bwing" => wings(a, b, pos, normals, Vec3::Z)?,
            "ut60duwing" => wings(a, b, pos, normals, Vec3::Y)?,
            "gauntletfighter" => wings(a, b, pos, normals, Vec3::X)?,
            _ => droid(xws, a.count_vertices(), pos, normals)?,
        };
        Some(Self {
            mesh: meshes.add(b.clone()),
            joints,
        })
    }

    pub fn pose(&self, t: f32, meshes: &mut Assets<Mesh>) {
        let Some(mut mesh) = meshes.get_mut(&self.mesh) else {
            return;
        };
        for joint in &self.joints {
            let (rotation, offset) = joint.sample(t);
            if let Some(VertexAttributeValues::Float32x3(pos)) =
                mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
            {
                for p in &joint.points {
                    pos[p.index] = (p.pivot + rotation * p.arm + offset * p.slide).to_array();
                }
            }
            if let Some(VertexAttributeValues::Float32x3(normals)) =
                mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
            {
                for p in &joint.points {
                    normals[p.index] = (rotation * p.normal).to_array();
                }
            }
        }
    }
}

/// Warianty skrzydeł mają te same ściany i UV, ale różne indeksy na
/// szwach. Obrót najdłuższej krawędzi w rzucie na płaszczyznę ruchu
/// wskazuje kąt i kierunek danego płata (także przy obrocie U o 143°).
fn wings(
    a: &Mesh,
    b: &Mesh,
    pos: &[[f32; 3]],
    normals: &[[f32; 3]],
    axis: Vec3,
) -> Option<Vec<Joint>> {
    let start = a.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let VertexAttributeValues::Float32x2(uv_a) = a.attribute(Mesh::ATTRIBUTE_UV_0)? else {
        return None;
    };
    let VertexAttributeValues::Float32x2(uv_b) = b.attribute(Mesh::ATTRIBUTE_UV_0)? else {
        return None;
    };
    let (a, b) = (a.indices()?, b.indices()?);
    if a.len() != b.len() || !a.len().is_multiple_of(3) {
        return None;
    }
    let mut best = vec![(0., Vec3::ZERO, 0.); pos.len()];
    let mut corners = a.iter().zip(b.iter());
    while let Some(first) = corners.next() {
        let tri = [first, corners.next()?, corners.next()?];
        for (i, j) in tri {
            if uv_a.get(i)? != uv_b.get(j)? {
                return None;
            }
            let from = Vec3::from(*start.get(i)?);
            let to = Vec3::from(*pos.get(j)?);
            if from == to {
                continue;
            }
            for (k, l) in tri {
                let edge = (Vec3::from(*start.get(k)?) - from).reject_from_normalized(axis);
                let score = edge.length_squared();
                if score > best[j].0 {
                    let other = Vec3::from(*pos.get(l)?) - to;
                    let angle = axis.dot(edge.cross(other)).atan2(edge.dot(other));
                    best[j] = (score, from, angle);
                }
            }
        }
    }
    let mut joints: Vec<Joint> = vec![];
    for (i, (score, from, angle)) in best.into_iter().enumerate() {
        if score == 0. || angle.abs() < 0.001 {
            continue;
        }
        let turn = axis * angle;
        let part = match joints.iter_mut().find(|j| j.turn.abs_diff_eq(turn, 0.001)) {
            Some(j) => j,
            None => {
                joints.push(Joint {
                    turn,
                    delay: 0.,
                    points: vec![],
                });
                joints.last_mut()?
            }
        };
        part.add(i, from, pos[i].into(), normals[i].into());
    }
    (!joints.is_empty()).then_some(joints)
}

/// Droidy mają osobną topologię nóg w pozycji lądowania. Parametry
/// zmierzone na parach ścian o odpowiadających sobie UV w model.glb
/// i state1.glb. Każdy wiersz to zakres wierzchołków drugiej siatki,
/// obrót (wektor osi o długości w radianach), translacja i opóźnienie.
/// Dla innego układu siatek pozostawiamy zwykłe przełączanie stanów.
fn droid(xws: &str, count: usize, pos: &[[f32; 3]], normals: &[[f32; 3]]) -> Option<Vec<Joint>> {
    let mut joints = vec![];
    let mut hinge = |range: std::ops::Range<usize>, turn: [f32; 3], shift: [f32; 3], delay| {
        let turn = Vec3::from(turn);
        let inverse = Quat::from_scaled_axis(-turn);
        let mut joint = Joint {
            turn,
            delay,
            points: Vec::with_capacity(range.len()),
        };
        for i in range {
            let to = Vec3::from(pos[i]);
            let from = inverse * (to - Vec3::from(shift));
            joint.add(i, from, to, normals[i].into());
        }
        joints.push(joint);
    };
    match (xws, count, pos.len()) {
        ("hyenaclassdroidbomber", 7975, 9518) => {
            hinge(
                3385..4296,
                [-1.63212, -0.37782, -0.14456],
                [0.05650, -0.13091, -0.21141],
                0.08,
            );
            hinge(
                4296..4889,
                [-1.11561, 0.38822, 0.24732],
                [0.29004, -0.10660, 0.02403],
                0.20,
            );
            hinge(
                4889..5702,
                [-1.20128, 0.40210, 0.23215],
                [0.16034, -0.23037, 0.12074],
                0.14,
            );
            hinge(
                5702..6600,
                [-1.63212, 0.37782, 0.14456],
                [-0.05319, -0.12321, -0.19610],
                0.08,
            );
            hinge(
                6600..7374,
                [-1.20128, -0.40210, -0.23215],
                [-0.13740, -0.26287, 0.08771],
                0.14,
            );
            hinge(
                7374..7930,
                [-1.11561, -0.38822, -0.24732],
                [-0.27790, -0.10685, 0.00252],
                0.20,
            );
            hinge(
                7930..8467,
                [-0.19097, 0.05691, 0.03669],
                [-0.02647, 0.16048, 0.],
                0.,
            );
            hinge(
                8467..9350,
                [-0.13870, -0.04883, -0.00033],
                [-0.00973, -0.14914, -0.00056],
                0.,
            );
            // Sześć tłoczysk występuje tylko w rozłożonej konfiguracji.
            // Wysuwamy je równolegle do osi każdego z nich.
            let mut cylinders = Joint {
                turn: Vec3::ZERO,
                delay: 0.1,
                points: vec![],
            };
            for (range, mount, shaft) in [
                (9350..9402, [-0.86, -0.15, -0.57], [0.1, -0.25, 0.06]),
                (9402..9418, [0.26, 0.05, 0.15], [0., 0.26, 0.21]),
                (9418..9434, [-0.25, 0.05, 0.36], [0., -0.26, -0.21]),
                (9434..9450, [-0.84, 0.05, 0.05], [-0.02, -0.23, -0.43]),
                (9450..9466, [0.91, 0.05, 0.05], [0.02, -0.23, -0.43]),
                (9466..9518, [0.92, -0.15, -0.57], [-0.1, -0.22, 0.06]),
            ] {
                let axis = Vec3::from(shaft).normalize();
                for i in range {
                    let pivot = Vec3::from(pos[i]);
                    cylinders.points.push(Point {
                        index: i,
                        pivot,
                        arm: Vec3::ZERO,
                        slide: axis * axis.dot(pivot - Vec3::from(mount)),
                        normal: normals[i].into(),
                    });
                }
            }
            joints.push(cylinders);
        }
        ("vultureclassdroidfighter", 13835, 14744) => {
            hinge(0..2510, [-0.38618, 0., 0.], [0., 0.06394, 0.00459], 0.);
            hinge(
                2510..5053,
                [-1.06773, -0.02030, -0.07908],
                [-0.03996, -0.14170, -0.08606],
                0.12,
            );
            hinge(
                5053..7647,
                [-1.19242, -0.21048, 0.42126],
                [0.18154, -0.27723, -0.01723],
                0.12,
            );
            hinge(
                7647..9638,
                [0., 0.33171, 0.],
                [-0.09471, 0.28644, -0.09769],
                0.,
            );
            hinge(
                9638..12183,
                [-1.83672, -0.29226, -0.88468],
                [-0.14769, -0.17652, 0.36028],
                0.06,
            );
            hinge(
                12183..14744,
                [-2.00838, 0.25771, -0.06669],
                [0.01354, -0.02630, 0.08266],
                0.06,
            );
        }
        ("hmpdroidgunship", 44740, 59926) => {
            hinge(0..59926, [-0.33412, 0., 0.], [0., -0.01032, -0.08664], 0.)
        }
        _ => return None,
    }
    Some(joints)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::{Indices, PrimitiveTopology};
    use std::{collections::BTreeSet, path::PathBuf};

    #[test]
    fn hinge_keeps_the_radius_and_slides_along_its_axis() {
        let mut joint = Joint {
            turn: Vec3::Z * std::f32::consts::FRAC_PI_2,
            delay: 0.2,
            points: vec![],
        };
        let origin = Vec3::new(1., -3., 0.);
        joint.add(0, origin + Vec3::X, origin + Vec3::Y + Vec3::Z, Vec3::Y);
        let point = &joint.points[0];
        let sample = |t| {
            let (spin, dt) = joint.sample(t);
            point.pivot + spin * point.arm + point.slide * dt - origin
        };
        assert!(sample(0.1).abs_diff_eq(Vec3::X, 0.00001));
        assert!(sample(1.).abs_diff_eq(Vec3::Y + Vec3::Z, 0.00001));
        let mid = sample(0.6);
        assert!(mid.abs_diff_eq((Vec3::X + Vec3::Y).normalize() + 0.5 * Vec3::Z, 0.00001));
    }

    #[test]
    #[ignore = "wymaga ICEWING_TEST_PACK z modelami statków"]
    fn paired_models_move_without_changing_shared_meshes() {
        let dir = PathBuf::from(std::env::var_os("ICEWING_TEST_PACK").unwrap()).join("media/ships");
        for ship in [
            "t65xwing",
            "t70xwing",
            "asf01bwing",
            "ut60duwing",
            "gauntletfighter",
            "hyenaclassdroidbomber",
            "vultureclassdroidfighter",
            "hmpdroidgunship",
        ] {
            let mut meshes = Assets::<Mesh>::default();
            let [a, b] = ["model.glb", "state1.glb"].map(|file| {
                let bytes = std::fs::read(dir.join(ship).join(file)).unwrap();
                let glb = crate::dice3d::read_glb(&bytes).unwrap();
                meshes.add(
                    Mesh::new(PrimitiveTopology::TriangleList, default())
                        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, glb.positions)
                        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, glb.normals)
                        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, glb.uvs)
                        .with_inserted_indices(Indices::U32(glb.indices)),
                )
            });
            let rig = Rig::new(ship, &a, &b, &mut meshes).expect(ship);
            assert_ne!(rig.mesh, a);
            assert_ne!(rig.mesh, b);
            let positions = |meshes: &Assets<Mesh>, mesh: &Handle<Mesh>| {
                meshes
                    .get(mesh)
                    .unwrap()
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .unwrap()
                    .as_float3()
                    .unwrap()
                    .iter()
                    .copied()
                    .map(Vec3::from)
                    .collect::<Vec<_>>()
            };
            let other = positions(&meshes, &b);
            rig.pose(0.5, &mut meshes);
            let mid = positions(&meshes, &rig.mesh);
            assert!(mid.iter().all(|p| p.is_finite()));
            assert!(
                mid.iter().zip(&other).any(|(p, q)| p.distance(*q) > 0.05),
                "{ship}"
            );
            rig.pose(1., &mut meshes);
            assert!(
                positions(&meshes, &rig.mesh)
                    .iter()
                    .zip(&other)
                    .all(|(p, q)| p.abs_diff_eq(*q, 0.0001)),
                "{ship}"
            );
            // Droidy mają dodatkowe części po rozłożeniu. Mierzymy zgodność
            // z oryginałem poza nimi z dokładnością 0,001 jednostki OBJ.
            rig.pose(0., &mut meshes);
            let grid = |p: Vec3| (p * 1000.).round().as_ivec3().to_array();
            let original: BTreeSet<_> = positions(&meshes, &a).into_iter().map(grid).collect();
            let matches = positions(&meshes, &rig.mesh)
                .into_iter()
                .map(grid)
                .filter(|p| original.contains(p))
                .count();
            let required = if ship == "hyenaclassdroidbomber" {
                84
            } else {
                95
            };
            assert!(matches * 100 > other.len() * required, "{ship}: {matches}");
        }
    }
}
