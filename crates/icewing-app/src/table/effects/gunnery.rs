//! Ruchome części lokalnych modeli GLB. Zakresy opisują odrębne grupy
//! trójkątów na szwach UV. Przed rozdzieleniem kontrolujemy topologię
//! oraz położenie wylotów, żeby nie rozciągać kadłuba z innej paczki.
use super::{Hull, HullPivot, Recoil};
use crate::table::{Ship, TableClock, configuration::Variant, turrets::Turret};
use bevy::prelude::*;

pub(super) const AIM_TIME: f32 = 0.235;
const SCALE: f32 = 17.2945;

#[derive(Clone, Copy, PartialEq)]
enum Orientation {
    Forward,
    Reverse,
    Pitch,
}

#[derive(Clone, Copy)]
pub(super) struct Mount {
    indices: &'static [(usize, usize)],
    pivot: Vec3,
    tips: &'static [Vec3],
    orientation: Orientation,
}

impl Mount {
    pub fn axis(self, model: Transform) -> Vec3 {
        model.transform_point(self.pivot / SCALE)
    }

    fn rest(self) -> Quat {
        if self.orientation == Orientation::Reverse {
            let mean =
                self.tips.iter().copied().sum::<Vec3>() / self.tips.len() as f32 - self.pivot;
            Quat::from_rotation_y((-mean.x).atan2(-mean.z))
        } else {
            Quat::IDENTITY
        }
    }

    fn sector(self, heading: Quat) -> Quat {
        // Między panelem a kabiną TIE/rb moduł obraca się wokół osi X.
        if self.orientation == Orientation::Pitch {
            Quat::from_rotation_x((heading * Vec3::Z).z.clamp(-1., 1.).acos())
        } else {
            heading
        }
    }

    pub fn aim(self, heading: Quat) -> Quat {
        // Po obrocie ograniczenie wychyłu na boki chroni przed
        // przeciągnięciem luf przez kabinę przy celowaniu w skraj łuku.
        if self.orientation == Orientation::Pitch {
            let dir = heading * Vec3::NEG_Z;
            let sweep = if dir.z > 0. { std::f32::consts::PI } else { 0. };
            let yaw = (-dir.x).clamp(-0.15, 0.15).asin();
            Quat::from_rotation_x(sweep) * Quat::from_rotation_y(yaw)
        } else {
            heading
        }
    }

    fn pose(self, heading: Quat, kick: f32) -> Transform {
        let rotation = heading * self.rest().inverse();
        let delta = heading * Vec3::Z * kick;
        Transform::from_translation((self.pivot - rotation * self.pivot + delta) / SCALE)
            .with_rotation(rotation)
    }
}

mod mounts;
use mounts::catalog;

pub(super) fn verified(key: &str, mesh: &Mesh) -> &'static [Mount] {
    let Some(points) = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(|a| a.as_float3())
    else {
        return &[];
    };
    let parts = catalog(key, points.len());
    if parts.is_empty()
        || mesh
            .attribute(Mesh::ATTRIBUTE_NORMAL)
            .and_then(|a| a.as_float3())
            .is_none_or(|a| a.len() != points.len())
    {
        return &[];
    }
    let Some(indices) = mesh.indices() else {
        return &[];
    };
    let mut group = vec![0; points.len()];
    for (i, m) in parts.iter().enumerate() {
        for &(lo, hi) in m.indices {
            if hi > points.len() || lo >= hi {
                return &[];
            }
            group[lo..hi].fill(i + 1);
        }
        if !m.tips.iter().all(|tip| {
            m.indices.iter().any(|&(lo, hi)| {
                points[lo..hi]
                    .iter()
                    .any(|&p| (Vec3::from_array(p) * SCALE).distance_squared(*tip) < 2.25)
            })
        }) {
            return &[];
        }
    }
    let mut id = 0;
    for (i, j) in indices.iter().enumerate() {
        let Some(&next) = group.get(j) else {
            return &[];
        };
        if i % 3 == 0 {
            id = next;
        } else if next != id {
            return &[];
        }
    }
    parts
}

#[derive(Clone, Copy)]
pub(super) struct Aim {
    pub entity: Entity,
    pub index: usize,
    pub heading: Quat,
    pub weight: f32,
    pub kick: f32,
}

pub(super) fn bearing(local: Vec3, fallback: Quat) -> Quat {
    local.with_y(0.).try_normalize().map_or(fallback, |dir| {
        Quat::from_rotation_y((-dir.x).atan2(-dir.z))
    })
}
impl Aim {
    pub fn at(entity: Entity, count: usize, local: Vec3, facing: Quat) -> Self {
        let dir = local
            .with_y(0.)
            .try_normalize()
            .unwrap_or(facing * Vec3::NEG_Z);
        let opposite = dir.dot(facing * Vec3::NEG_Z) < 0.;
        let index = usize::from(count > 1 && opposite);
        let heading = Quat::from_rotation_y((-dir.x).atan2(-dir.z));
        Self {
            entity,
            index,
            heading,
            weight: 0.,
            kick: 0.,
        }
    }
}

/// Po wczytaniu raz rozdzielamy indeksy, zachowując teksturę, normalne
/// i oryginalną pozycję. W ruchu zmienia się tylko transformacja dziecka.
#[derive(Component)]
pub(in crate::table) struct Battery {
    guns: Vec<Entity>,
    original: Handle<Mesh>,
}

type HullModel = (With<crate::scene::HullGloss>, Without<Variant>);
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(in crate::table) fn track(
    mut commands: Commands,
    clock: TableClock,
    recoil: Res<Recoil>,
    mut meshes: ResMut<Assets<Mesh>>,
    pivots: Query<&ChildOf, With<HullPivot>>,
    roots: Query<(&Hull, &Children), With<Ship>>,
    mut models: Query<
        (
            Entity,
            &ChildOf,
            &mut Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
            Option<&Battery>,
        ),
        HullModel,
    >,
    pointers: Query<(&Turret, &Transform)>,
    mut joints: Query<&mut Transform, (With<Joint>, Without<Turret>)>,
) {
    for (body, parent, mut model, material, battery) in &mut models {
        let Ok(parent) = pivots.get(parent.parent()) else {
            continue;
        };
        let id = parent.parent();
        let Ok((hull, children)) = roots.get(id) else {
            continue;
        };
        if hull.mounts.is_empty() {
            continue;
        }
        let pointer = children
            .iter()
            .find_map(|e| pointers.get(e).ok())
            .filter(|_| clock.ui.enabled);
        let Some((sector, pose)) = pointer else {
            if let Some(b) = battery {
                for &e in &b.guns {
                    commands.entity(e).despawn();
                }
                model.0 = b.original.clone();
                commands.entity(body).remove::<Battery>();
            }
            continue;
        };
        let orientations = hull.mounts.iter().enumerate().map(|(i, m)| {
            let rest = if sector.double && i == 1 {
                pose.rotation * Quat::from_rotation_y(std::f32::consts::PI)
            } else {
                pose.rotation
            };
            let aim = recoil
                .1
                .iter()
                .rev()
                .find(|a| a.entity == id && a.index == i);
            let rest = m.sector(rest);
            let heading = aim.map_or(rest, |a| rest.slerp(m.aim(a.heading), a.weight));
            m.pose(heading, aim.map_or(0., |a| a.kick))
        });
        if let Some(b) = battery {
            for (&gun, pose) in b.guns.iter().zip(orientations) {
                if let Ok(mut tr) = joints.get_mut(gun) {
                    tr.set_if_neq(pose);
                }
            }
            continue;
        }
        let Some(source) = meshes.get(&model.0) else {
            continue;
        };
        let mut group = vec![0; source.count_vertices()];
        for (i, m) in hull.mounts.iter().enumerate() {
            for &(lo, hi) in m.indices {
                group[lo..hi].fill(i + 1);
            }
        }
        let mut parts = vec![Vec::<u32>::new(); hull.mounts.len() + 1];
        for index in source.indices().expect("sprawdzona siatka").iter() {
            parts[group[index]].push(index as u32);
        }
        let mut shapes = parts
            .into_iter()
            .map(|indices| {
                source
                    .clone()
                    .with_inserted_indices(bevy::mesh::Indices::U32(indices))
            })
            .collect::<Vec<_>>()
            .into_iter();
        let original = model.0.clone();
        model.0 = meshes.add(shapes.next().unwrap());
        let guns = shapes
            .zip(orientations)
            .map(|(mesh, pose)| {
                commands
                    .spawn((
                        Joint,
                        Mesh3d(meshes.add(mesh)),
                        material.clone(),
                        pose,
                        ChildOf(body),
                    ))
                    .id()
            })
            .collect();
        commands.entity(body).insert(Battery { guns, original });
    }
}
#[derive(Component)]
pub(in crate::table) struct Joint;

pub(super) fn origin(m: Mount, direction: Quat, index: usize, model: Transform) -> Vec3 {
    let v = m.tips[index % m.tips.len()];
    model.transform_point(m.pose(m.aim(direction), 0.).transform_point(v / SCALE))
}

pub(super) fn muzzle_points(
    key: &str,
    data: &[[f32; 3]],
    pose: Transform,
    center: Vec3,
) -> Vec<Vec3> {
    let pair = |x: f32, y, z| {
        vec![
            pose.transform_point(vec3(-x, y, z) / SCALE),
            pose.transform_point(vec3(x, y, z) / SCALE),
        ]
    };
    match key {
        "t65xwing" | "t70xwing" => {
            // Lufy zmieniają pozycję razem z płatami S-foils.
            let mut out = Vec::with_capacity(4);
            for (sx, sy) in [(-1., 1.), (1., -1.), (1., 1.), (-1., -1.)] {
                let p = data
                    .iter()
                    .map(|p| pose.transform_point(Vec3::from_array(*p)))
                    .filter(|p| (p.x - center.x) * sx > 13. && (p.y - center.y) * sy > 0.)
                    .min_by(|a, b| a.z.total_cmp(&b.z));
                if let Some(v) = p {
                    out.push(v);
                }
            }
            out
        }
        "btla4ywing" | "btlbywing" | "btanr2ywing" | "btanr2ywing-wartime" => {
            pair(1.75, 0.82, -35.44)
        }
        "tiefofighter" => pair(1.69, 0.7, -5.7),
        "tielnfighter" => pair(1.72, 2.1, -5.9),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::{Indices, PrimitiveTopology};

    #[test]
    fn heavy_pod_turns_between_the_wing_and_cockpit() {
        let mount = catalog("firstordertierbheavy", 21524)[0];
        let scale = Transform::from_scale(Vec3::splat(SCALE));
        for i in 0..=20 {
            let facing = Quat::from_rotation_y(std::f32::consts::PI * i as f32 / 20.);
            let pose = mount.pose(mount.sector(facing), 0.);
            let tip = scale.transform_point(pose.transform_point(mount.tips[0] / SCALE));
            assert!((tip.x - mount.pivot.x).abs() < 0.001);
            if i == 10 {
                assert!(tip.y > 15.);
            }
            if i == 20 {
                assert!(tip.z > 15.);
            }
        }
        let front = origin(mount, Quat::from_rotation_y(0.52), 0, scale);
        assert!(front.z < -14. && (front.y + 4.6).abs() < 0.01);
    }

    #[test]
    fn double_arc_uses_the_opposite_gun_and_turns_about_the_actual_socket() {
        let right = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
        let id = Entity::PLACEHOLDER;
        let dorsal = Aim::at(id, 2, Vec3::X, right);
        let ventral = Aim::at(id, 2, Vec3::NEG_X, right);
        assert_eq!((dorsal.index, ventral.index), (0, 1));
        assert_eq!(Aim::at(id, 1, Vec3::NEG_X, right).index, 0);
        let ship = Transform::from_scale(Vec3::splat(SCALE));
        let pair = catalog("modifiedyt1300lightfreighter", 2601);
        for aim in [dorsal, ventral] {
            let mount = pair[aim.index];
            let pivot = mount.axis(ship);
            let dir = aim.heading * Vec3::NEG_Z;
            let turn = mount.pose(aim.heading, 0.);
            assert!(
                ship.transform_point(turn.transform_point(pivot / SCALE))
                    .abs_diff_eq(pivot, 0.001)
            );
            let ports: Vec<_> = (0..4)
                .map(|i| origin(mount, aim.heading, i, ship))
                .collect();
            for (i, p) in ports.iter().enumerate() {
                assert!((*p - pivot).dot(dir) > 7.);
                assert!(!ports[..i].contains(p));
            }
        }
        assert!(catalog("modifiedyt1300lightfreighter", 2600).is_empty());
    }
    #[test]
    #[ignore = "wymaga ICEWING_TEST_PACK z siatkami statków"]
    fn check_every_moving_turret_against_its_pack_mesh() {
        let dir = std::path::PathBuf::from(std::env::var_os("ICEWING_TEST_PACK").unwrap())
            .join("media/ships");
        for (ship, count) in [
            ("modifiedyt1300lightfreighter", 2),
            ("scavengedyt1300", 2),
            ("customizedyt1300lightfreighter", 2),
            ("yt2400lightfreighter", 2),
            ("yt2400lightfreighter2023", 2),
            ("mg100starfortress", 2),
            ("vt49decimator", 2),
            ("btla4ywing", 1),
            ("btlbywing", 1),
            ("btanr2ywing", 1),
            ("btanr2ywing-wartime", 1),
            ("hwk290lightfreighter", 1),
            ("vcx100lightfreighter", 1),
            ("scurrgh6bomber", 1),
            ("jumpmaster5000", 1),
            ("tiesffighter", 1),
        ] {
            let bytes = std::fs::read(dir.join(ship).join("model.glb")).expect(ship);
            let glb = crate::dice3d::read_glb(&bytes).unwrap();
            let mesh = Mesh::new(PrimitiveTopology::TriangleList, default())
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, glb.positions)
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, glb.normals)
                .with_inserted_indices(Indices::U32(glb.indices));
            let guns = verified(ship, &mesh);
            assert_eq!(guns.len(), count, "{ship}");
            for &m in guns {
                let pose = Transform::from_scale(Vec3::splat(SCALE));
                let pivot = m.axis(pose);
                for i in 0..m.tips.len() {
                    let tip = origin(m, Quat::IDENTITY, i, pose);
                    assert!(tip.z < pivot.z, "{ship}");
                    assert!(
                        tip.distance(m.tips[i]) < 0.001 || m.orientation == Orientation::Reverse
                    );
                }
            }
        }
    }
}
