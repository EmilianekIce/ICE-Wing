//! Niezależne od paczki modele w milimetrach. Detale składamy raz w jedną
//! indeksowaną siatkę z kolorami wierzchołków, bez osobnej encji na panel.
use super::{DeviceKind, Model, obstacle};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
};
use icewing_core::geometry::{Pose, obstacle::ObstacleKind};
use std::f32::consts::{FRAC_PI_2, TAU};

mod terrain;

const STEEL: Vec3 = vec3(0.35, 0.41, 0.46);
const DARK: Vec3 = vec3(0.046, 0.063, 0.084);
const IVORY: Vec3 = vec3(0.83, 0.80, 0.67);
const GOLD: Vec3 = vec3(0.93, 0.46, 0.082);
const CYAN: Vec3 = vec3(0.07, 2.2, 3.8);
const RED: Vec3 = vec3(3.9, 0.095, 0.019);

struct Kit(Mesh);

impl Kit {
    fn new() -> Self {
        Self(
            Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new())
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, Vec::<[f32; 4]>::new())
            .with_inserted_indices(Indices::U32(Vec::new())),
        )
    }

    fn part(&mut self, mesh: Mesh, pos: Vec3, rot: Quat, color: Vec3) {
        let mut mesh = mesh.transformed_by(Transform::from_translation(pos).with_rotation(rot));
        if mesh.attribute(Mesh::ATTRIBUTE_COLOR).is_none() {
            mesh.insert_attribute(
                Mesh::ATTRIBUTE_COLOR,
                vec![color.extend(1.).to_array(); mesh.count_vertices()],
            );
        }
        self.0
            .merge(&mesh)
            .expect("indeksowane trójkąty z tymi samymi atrybutami");
    }

    fn block(&mut self, pos: Vec3, size: Vec3, rot: Quat, color: Vec3) {
        self.part(Cuboid::from_size(size).into(), pos, rot, color);
    }

    fn drum(&mut self, pos: Vec3, r: f32, height: f32, color: Vec3) {
        self.part(
            Cylinder::new(r, height).mesh().resolution(16).build(),
            pos,
            Quat::IDENTITY,
            color,
        );
    }

    fn ring(&mut self, pos: Vec3, r: f32, width: f32, rot: Quat, color: Vec3) {
        let torus = Torus::new(r - width, r + width)
            .mesh()
            .minor_resolution(6)
            .major_resolution(24)
            .build();
        self.part(torus, pos, rot, color);
    }

    fn ball(&mut self, pos: Vec3, r: f32, color: Vec3) {
        self.part(
            Sphere::new(r).mesh().ico(2).unwrap(),
            pos,
            Quat::IDENTITY,
            color,
        );
    }
}

fn satellite(k: &mut Kit, accent: Vec3) {
    for (r, h, y, color) in [
        (3.45, 7., 0., IVORY),
        (3.7, 1.1, -3.2, DARK),
        (3.6, 0.8, 2.2, GOLD),
        (3.5, 0.45, 1.48, accent),
        (1.25, 2., 4., STEEL),
    ] {
        k.drum(Vec3::Y * y, r, h, color);
    }
    // Pochylona antena i odbiornik na wysięgniku.
    let dish = Quat::from_rotation_x(-0.49);
    for i in 0..4 {
        let s = i as f32;
        k.ring(
            Vec3::Y * 4.65 + dish * Vec3::Y * 0.093 * s * s,
            1. + s,
            0.53,
            dish,
            if i == 3 { STEEL } else { IVORY },
        );
    }
    k.block(
        Vec3::Y * 4.65 + dish * Vec3::Y * 1.55,
        vec3(0.36, 3.5, 0.36),
        dish,
        DARK,
    );
    k.ball(Vec3::Y * 4.65 + dish * Vec3::Y * 3.4, 0.68, accent);
    k.block(Vec3::ZERO, vec3(13., 1.2, 1.2), Quat::IDENTITY, GOLD);
    for side in [-1., 1.] {
        let slant = Quat::from_rotation_x(0.38);
        let center = Vec3::X * (side * 9.6);
        k.block(center, vec3(8.7, 0.55, 11.6), slant, STEEL);
        for col in [-1., 1.] {
            for row in -2..=2 {
                let at = center + slant * vec3(2.03 * col, 0., row as f32 * 2.18);
                let blue = vec3(0.028, 0.103, 0.305) * (1. + 0.14 * row as f32);
                k.block(at, vec3(3.8, 0.81, 1.92), slant, blue);
            }
        }
        k.block(
            center + Vec3::X * side * 4.1,
            vec3(0.53, 0.83, 11.6),
            slant,
            GOLD,
        );
    }
}

fn freight(k: &mut Kit) {
    let flat = Quat::IDENTITY;
    k.block(Vec3::ZERO, vec3(18., 9., 11.), flat, GOLD * 0.8);
    for s in [-1., 1.] {
        k.block(Vec3::X * 9.1 * s, vec3(1., 10.1, 12.), flat, IVORY);
        k.block(Vec3::X * 9.64 * s, vec3(0.3, 7., 9.), flat, DARK);
        k.block(Vec3::X * 5.2 * s, vec3(1.65, 10., 11.9), flat, DARK);
        k.block(Vec3::X * 5.2 * s, vec3(0.63, 10.2, 12.1), flat, STEEL);
        for i in -2..=2 {
            k.block(
                vec3(i as f32 * 3.6, 0., s * 5.55),
                vec3(0.75, 8.65, 0.5),
                flat,
                IVORY * 0.6,
            );
        }
    }
    k.block(Vec3::Y * 4.68, vec3(7.5, 0.75, 7.5), flat, DARK);
    k.ring(Vec3::Y * 5.1, 2.5, 0.37, flat, CYAN);
    k.drum(Vec3::Y * 5.1, 1.4, 0.55, IVORY);
}

/// Żetony noszone przez statek. Początek w środku krążka, tak jak przy
/// zwykłych żetonach. Wszystkie detale mieszczą się w jego obrysie.
pub(crate) fn supply_token() -> Mesh {
    let mut k = Kit::new();
    freight(&mut k);
    k.0.transformed_by(Transform::from_xyz(0., 2.55, 0.).with_scale(vec3(0.85, 0.65, 1.28)))
}

/// Turkusowy holokron na ciemnym krążku z jasno zaznaczoną krawędzią.
pub(crate) fn knowledge_token() -> Mesh {
    let mut k = Kit::new();
    let glow = vec3(0.035, 0.95, 0.85);
    k.drum(Vec3::ZERO, 9.5, 1.6, DARK * 0.4);
    k.ring(Vec3::Y * 0.82, 8.5, 0.76, Quat::IDENTITY, glow);
    let diamond = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
    for (side, y, color) in [
        (9.5, 1.1, glow),
        (6.6, 1.9, DARK),
        (4., 2.7, vec3(0.82, 1., 1.)),
    ] {
        k.block(Vec3::Y * y, vec3(side, 0.85, side), diamond, color);
    }
    k.0
}

fn explosive(k: &mut Kit, kind: DeviceKind) {
    use DeviceKind::*;
    let accent = match kind {
        IonBomb | ConnerNet => CYAN,
        ElectroProtonBomb => vec3(2.1, 0.25, 3.8),
        SeismicCharge => vec3(0.17, 0.65, 4.),
        ThermalDetonator | BlazerBomb => vec3(3.5, 1., 0.05),
        ConcussionBomb | Bomblet => vec3(0.28, 2.2, 1.2),
        _ => RED,
    };
    let flat = Quat::IDENTITY;
    if kind.is_mine() {
        let r = if kind == ProximityMine { 7.6 } else { 5. };
        k.drum(Vec3::ZERO, r, 3.7, DARK);
        k.ring(Vec3::Y * 0.51, r, 0.53, flat, GOLD);
        k.drum(Vec3::Y * 1.8, r * 0.7, 1.3, STEEL);
        k.drum(Vec3::Y * 2.58, r * 0.39, 0.45, DARK);
        k.ball(Vec3::Y * 2.69, 1.55, accent);
        let n = if kind == ConnerNet { 4 } else { 6 };
        for i in 0..n {
            let q = Quat::from_rotation_y(TAU * i as f32 / n as f32);
            let x = if kind == ConnerNet { 11. } else { r + 2. };
            k.block(q * Vec3::X * x * 0.7, vec3(x * 0.78, 2.25, 1.9), q, STEEL);
            k.ball(q * Vec3::X * x, 0.91, accent);
        }
    } else if kind == SeismicCharge {
        // Dwie połówki i wąska linia świetlna pomiędzy nimi.
        for side in [-1., 1.] {
            k.drum(Vec3::Y * 2.1 * side, 6.7, 2.86, STEEL);
            k.drum(Vec3::Y * 3.9 * side, 4., 1., DARK);
            k.drum(Vec3::Y * 4.63 * side, 1.65, 0.6, accent);
        }
        k.drum(Vec3::ZERO, 6., 1.46, accent);
    } else {
        let r = match kind {
            Bomblet => 3.55,
            ElectroProtonBomb => 6.83,
            _ => 5.34,
        };
        let shell = if kind == IonBomb || kind == ThermalDetonator {
            IVORY
        } else {
            STEEL
        };
        k.ball(Vec3::ZERO, r, shell);
        k.drum(Vec3::ZERO, r * 1.03, 1.86, DARK);
        k.drum(Vec3::ZERO, r * 1.05, 0.61, accent);
        k.drum(Vec3::Y * r * 0.94, r * 0.43, 1.23, DARK);
        k.drum(Vec3::Y * (r + 0.43), 1.06, 0.67, accent);
        if matches!(kind, IonBomb | ElectroProtonBomb | BlazerBomb) {
            for pitch in [-0.88, 0.88] {
                k.ring(
                    Vec3::ZERO,
                    r * 1.17,
                    0.39,
                    Quat::from_rotation_x(pitch),
                    GOLD,
                );
            }
        } else if !matches!(kind, ThermalDetonator | Bomblet) {
            for i in 0..4 {
                let q = Quat::from_rotation_y(FRAC_PI_2 * i as f32);
                k.block(
                    q * vec3(r * 0.87, -1.5, 0.),
                    vec3(1.65, r * 1.44, 1.45),
                    q,
                    GOLD,
                );
            }
        }
    }
}

fn device(k: &mut Kit, kind: DeviceKind) {
    use DeviceKind::*;
    match kind {
        RedBuoy | BlueBuoy => satellite(k, if kind == RedBuoy { RED } else { CYAN }),
        LooseCargo => freight(k),
        SpareParts => terrain::wreck(k, Vec3::ZERO, 10., 1),
        Blaze | ElectroChaff => terrain::plume(k, Vec3::ZERO, 12., kind == Blaze),
        BuzzSwarm | Commando(_) | Drk1 => {
            let count = if kind == Drk1 { 1 } else { 3 };
            let r = if count == 1 { 4.7 } else { 2.58 };
            for i in 0..count {
                let a = TAU * i as f32 / count as f32;
                let pos = if count == 1 {
                    Vec3::ZERO
                } else {
                    vec3(6. * a.cos(), a.sin(), 6. * a.sin())
                };
                k.ball(pos, r, DARK);
                k.ring(pos, r, 0.4, Quat::IDENTITY, STEEL);
                k.ball(
                    pos + vec3(0., r * 0.5, -r * 0.8),
                    r * 0.41,
                    if kind.is_team() { GOLD } else { RED },
                );
                for side in [-1., 1.] {
                    let q = Quat::from_rotation_z(-0.55 * side);
                    k.block(
                        pos + vec3(r * side, -r * 0.58, 0.),
                        vec3(r * 1.6, 0.85, 1.1),
                        q,
                        STEEL,
                    );
                }
            }
        }
        _ => explosive(k, kind),
    }
}

pub(super) fn build(model: Model) -> (Mesh, StandardMaterial) {
    let mut k = Kit::new();
    let mut material = StandardMaterial {
        metallic: 0.32,
        perceptual_roughness: 0.44,
        ..default()
    };
    match model {
        Model::Satellite => satellite(&mut k, CYAN),
        Model::Crate => freight(&mut k),
        Model::Device(kind) => device(&mut k, kind),
        Model::Obstacle(xws, flipped) => {
            let def = obstacle::lookup(xws).expect("przeszkoda z katalogu");
            terrain::field(&mut k, def);
            if flipped {
                // Odbijamy gotowe detale i normalne. Odwrócenie trójkątów
                // zachowuje zewnętrzną stronę także w przebiegu cieni.
                k.0.scale_by(vec3(-1., 1., 1.));
                k.0.invert_winding()
                    .expect("indeksowane trójkąty przeszkody");
            }
            if def.kind == ObstacleKind::Asteroid {
                material.metallic = 0.04;
                material.perceptual_roughness = 0.93;
            } else if def.kind == ObstacleKind::Gas {
                material.cull_mode = None;
                material.alpha_mode = AlphaMode::Blend;
                material.unlit = true;
            }
        }
    }
    if matches!(
        model,
        Model::Device(DeviceKind::Blaze | DeviceKind::ElectroChaff)
    ) {
        material.unlit = true;
        material.alpha_mode = AlphaMode::Blend;
    }
    (k.0, material)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_detail_batches_have_complete_vertices() {
        use DeviceKind::*;
        use icewing_core::geometry::device::Team;
        let kinds = [
            ProtonBomb,
            IonBomb,
            SeismicCharge,
            Bomblet,
            ThermalDetonator,
            ElectroProtonBomb,
            ConcussionBomb,
            ProximityMine,
            ConnerNet,
            ClusterMine,
            ClusterMineSide,
            BlazerBomb,
            Blaze,
            ElectroChaff,
            LooseCargo,
            SpareParts,
            Drk1,
            BuzzSwarm,
            RedBuoy,
            BlueBuoy,
            Commando(Team::Mandalorian),
        ];
        let models = [Model::Satellite, Model::Crate]
            .into_iter()
            .chain(kinds.into_iter().map(Model::Device))
            .chain(
                obstacle::CATALOG
                    .iter()
                    .map(|d| Model::Obstacle(d.xws, false)),
            );
        for model in models {
            let (mesh, _) = build(model);
            let points = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap();
            assert!(points.len() > 30 && points.len() < 15_000);
            assert!(points.iter().all(|&p| Vec3::from_array(p).is_finite()));
            for attribute in [Mesh::ATTRIBUTE_COLOR, Mesh::ATTRIBUTE_NORMAL] {
                assert_eq!(points.len(), mesh.attribute(attribute).unwrap().len());
            }
            let indices = mesh.indices().unwrap();
            assert!(indices.len() > 100 && indices.len().is_multiple_of(3));
            assert!(indices.iter().all(|i| i < points.len()));
        }
    }
}
