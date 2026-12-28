//! Jedna addytywna warstwa dla wszystkich świecących pocisków i osłon.
//! Nie rzuca cieni, nie bierze udziału w wybieraniu obiektów na stole.

use super::TAU;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::sync::LazyLock;

// Kierunki w lokalnej płaszczyźnie są wspólne dla wszystkich silników.
// Zachowujemy osobne podziały okręgów dyszy i poświaty.
fn ring<const N: usize>() -> [Vec3; N] {
    std::array::from_fn(|i| {
        let a = TAU * i as f32 / N as f32;
        Vec3::new(a.cos(), a.sin(), 0.)
    })
}

static JET_RING: LazyLock<[Vec3; 10]> = LazyLock::new(ring);
static FLARE_RING: LazyLock<[Vec3; 20]> = LazyLock::new(ring);

#[derive(Default)]
pub(in crate::table) struct LightMesh {
    view: Quat,
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl LightMesh {
    fn vertex(&mut self, p: Vec3, color: Color) -> u32 {
        let id = self.positions.len() as u32;
        self.positions.push(p.to_array());
        self.colors.push(color.to_linear().to_f32_array());
        id
    }

    /// Rdzeń i półprzezroczysty płaszcz. Cała eskadra współdzieli
    /// jedną siatkę. Kierunek dysz to tylna oś lokalna kadłuba.
    pub(super) fn jet(
        &mut self,
        port: Vec3,
        orientation: Quat,
        radius: f32,
        length: f32,
        tint: Color,
    ) {
        let axis = orientation * Vec3::Z;
        let hot = Color::linear_rgb(2.7, 2.35, 2.2);
        let directions = JET_RING.map(|d| orientation * d * radius);
        for (r, reach, color, alpha) in [
            (1.72, 0.97, tint, 0.067),
            (1.34, 1.08, tint, 0.138),
            (0.98, 0.78, tint, 0.29),
            (0.67, 0.55, hot, 0.68),
        ] {
            let cap = self.vertex(port + axis * 0.24, hot.with_alpha(alpha));
            let end = self.vertex(port + axis * length * reach, tint.with_alpha(0.));
            for (i, &dir) in directions.iter().enumerate() {
                let offset = dir * r;
                let v = self.vertex(port + offset + axis * 0.19, color.with_alpha(alpha));
                let next = if i + 1 == directions.len() {
                    end + 1
                } else {
                    v + 1
                };
                self.indices.extend([cap, v, next, end, next, v]);
            }
        }
    }

    /// Pas plazmy na rufie YT-1300. Kolejne przekroje łączymy
    /// wspólnymi ścianami, aby blask na łuku nie miał przerw.
    pub(super) fn drive_strip(
        &mut self,
        ports: &[Vec3],
        pose: Transform,
        pulse: f32,
        power: f32,
        blue: Color,
    ) {
        let back = pose.rotation * Vec3::Z;
        let up = pose.rotation * Vec3::Y;
        let hot = Color::linear_rgb(1.48, 2.38, 2.9);
        let height = (2.38 + power * 0.62) * pulse;
        let length = (6. + 20. * power) * pulse;
        for (i, p) in ports.iter().enumerate() {
            let at = pose.transform_point(*p) + back * 0.32;
            let v = self.vertex(at - up * height, blue.with_alpha(0.24));
            self.vertex(at, hot.with_alpha(0.85));
            self.vertex(at + up * height, blue.with_alpha(0.24));
            self.vertex(at + back * length, blue.with_alpha(0.));
            if i > 0 {
                for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
                    self.indices
                        .extend([v + a - 4, v + a, v + b, v + b, v + b - 4, v + a - 4]);
                }
            }
        }
        for p in ports.iter().skip(1).step_by(2) {
            self.flare(
                pose.transform_point(*p) + back,
                3.9 * height,
                blue,
                0.27 * pulse,
            );
        }
    }

    /// Wrzecionowaty pocisk z białym rdzeniem. Kierunek światła
    /// jest widoczny także przy obserwacji wzdłuż osi strzału.
    pub(super) fn bolt(&mut self, tail: Vec3, head: Vec3, radius: f32, tint: Color) {
        let Some(dir) = (head - tail).try_normalize() else {
            return;
        };
        let (u, v) = dir.any_orthonormal_pair();
        let core = Color::linear_rgb(3.4, 3.8, 4.);
        for (r, alpha, hot) in [(1.57, 0.18, tint), (0.54, 0.94, core)] {
            let from = self.vertex(tail, tint.with_alpha(0.));
            let to = self.vertex(head, hot.with_alpha(alpha));
            for i in 0..8 {
                let phi = i as f32 * TAU / 8.;
                let p = tail.lerp(head, 0.76) + (u * phi.sin() + v * phi.cos()) * radius * r;
                let id = self.vertex(p, hot.with_alpha(alpha));
                let next = if i == 7 { to + 1 } else { id + 1 };
                self.indices.extend([from, id, next, to, next, id]);
            }
        }
        self.flare(head, 4.6 * radius, tint, 0.58);
    }

    /// Ostra głowica i wydłużona, półprzezroczysta otoczka.
    pub(super) fn comet(&mut self, head: Vec3, dir: Vec3, size: f32, tint: Color) {
        let (x, y) = dir.any_orthonormal_pair();
        self.flare(head, 4.1 * size, tint, 0.4);
        let nose = self.vertex(head + dir * size, Color::linear_rgb(2., 2., 2.));
        let tail = self.vertex(head - dir * size * 5., tint.with_alpha(0.));
        for i in 0..10 {
            let a = TAU * i as f32 / 10.;
            let point = head + size * (x * a.sin() + y * a.cos() - dir * 0.75);
            let j = self.vertex(point, tint.with_alpha(0.52));
            let next = if i == 9 { tail + 1 } else { j + 1 };
            self.indices.extend([nose, j, next, tail, next, j]);
        }
    }

    /// Obracające się kanciaste odłamki z krawędzią rozgrzaną od tarcia.
    pub(super) fn fragment(&mut self, p: Vec3, rot: Quat, r: f32, alpha: f32) {
        let dirs = [
            vec3(-0.94, -0.47, 0.),
            vec3(0.51, -0.63, 0.82),
            vec3(0.19, 1.13, 0.03),
            vec3(0.3, -0.29, -0.89),
        ];
        let stone = Color::linear_rgba(0.38, 0.21, 0.11, alpha);
        let rim = Color::linear_rgba(1.38, 0.74, 0.25, alpha);
        let [a, b, c, d] =
            dirs.map(|v| self.vertex(p + rot * v * r, if v.y > 0. { rim } else { stone }));
        self.indices.extend([a, b, c, b, d, c, a, d, b, c, d, a]);
    }

    /// Miękka poświata w płaszczyźnie obrazu, także przy wyłączonym HDR.
    /// Zasłania ją kadłub, gdy uderzenie następuje po jego drugiej stronie.
    pub(in crate::table) fn flare(&mut self, at: Vec3, radius: f32, tint: Color, power: f32) {
        if power < 0.01 {
            return;
        }
        // Dolna część blasku nisko nad stołem nie może przejść pod
        // matę. Podnieś ją wzdłuż osi widoku, zachowując miękki kontur.
        let eye = self.view * Vec3::Z;
        let above = |p: Vec3| {
            let lift = (0.75 - p.y).max(0.);
            let mut q = p + eye * (lift / eye.y.max(0.4));
            q.y = q.y.max(0.75);
            q
        };
        let center = self.vertex(above(at), tint.with_alpha(power));
        for (i, &dir) in FLARE_RING.iter().enumerate() {
            let ray = self.view * (radius * dir);
            let j = self.vertex(above(at + 0.36 * ray), tint.with_alpha(power * 0.26));
            self.vertex(above(at + ray), tint.with_alpha(0.));
            let k = if i + 1 == FLARE_RING.len() {
                center + 1
            } else {
                j + 2
            };
            self.indices
                .extend([center, j, k, j, j + 1, k, k, j + 1, k + 1]);
        }
    }

    /// Ogień nad żetonem Blaze. Płomienie rosną w przestrzeni stołu,
    /// wywijając się na zewnątrz, aby zachować kształt także w rzucie z góry.
    pub(in crate::table) fn fire(&mut self, center: Vec3, scale: f32, time: f32) {
        if scale < 0.03 {
            return;
        }
        let eye = self.view * Vec3::Z;
        let glow = Color::linear_rgb(2.5, 0.24, 0.014);
        let ember = Color::linear_rgb(3.2, 1.24, 0.09);
        for i in 0..11 {
            // Przeplatające się niskie języki na obrzeżu i wyższe w środku.
            let a = i as f32 * 2.4;
            let out = vec3(a.sin(), 0., a.cos());
            let side = Vec3::Y.cross(out);
            let beat = a + time * (6.4 + 1.8 * a.cos());
            let pulse = 0.77 + 0.16 * beat.sin() + 0.09 * (2.31 * beat).sin();
            let r = 8. + (i % 3) as f32 * 4.7;
            let base = center + out * (r * scale);
            let rise = (34. - r) * pulse;
            let bend = 8. + 2.5 * (beat * 0.6).cos();
            let axis = Vec3::Y * rise + out * bend;
            // Obrót wstęgi względem oka nie obraca osi samego płomienia.
            let across = eye.cross(axis).try_normalize().unwrap_or(side);
            self.flare(
                base + Vec3::Y * (3. * scale),
                9. * scale,
                glow,
                0.25 * pulse * scale,
            );
            let mut last = None;
            for (j, w) in [0.6, 1., 0.84, 0.61, 0.46, 0.23, 0.01]
                .into_iter()
                .enumerate()
            {
                let t = j as f32 / 6.;
                let curl = (beat - t * 5.4).sin() * t * 3.8;
                let pos =
                    base + (Vec3::Y * (rise * t) + out * (bend * t * t) + side * curl) * scale;
                let half = across * (w * 5.9 * scale * pulse);
                let light = (1. - t * t) * scale;
                let hot = Color::linear_rgba(
                    3.5,
                    1.9 * (1. - t) + 0.14,
                    0.46 * (1. - t).powi(3),
                    0.86 * light,
                );
                let rim = Color::linear_rgba(2.9, 0.38 - 0.32 * t, 0.012, 0.6 * light);
                let edge = glow.with_alpha(0.);
                let row = self.vertex(pos - half, edge);
                self.vertex(pos - half * 0.51, rim);
                self.vertex(pos, hot);
                self.vertex(pos + half * 0.51, rim);
                self.vertex(pos + half, edge);
                if let Some(prev) = last {
                    for k in 0..4 {
                        let (u, v) = (prev + k, row + k);
                        self.indices.extend([u, v, v + 1, u, v + 1, u + 1]);
                    }
                }
                last = Some(row);
            }
            // Żar unosi się dłużej od płomieni. Gaśnie przed powrotem do źródła.
            for n in 0..2 {
                let phase = a + 1.83 * n as f32;
                let p = (time * (0.79 + 0.23 * phase.sin()) + phase).fract();
                let strength = 4. * p * (1. - p) * scale;
                let drift = out * (11. + 5. * phase.cos()) + Vec3::Y * (29. + 7. * phase.sin());
                let point = base + (drift * p + side * (p * 5. * (beat + phase).cos())) * scale;
                let d = self.view * Vec3::X * (0.29 * scale);
                let j = self.vertex(point - d, ember.with_alpha(strength));
                self.vertex(point + d, ember.with_alpha(strength));
                self.vertex(point - drift * (0.097 * scale), glow.with_alpha(0.));
                self.indices.extend([j, j + 1, j + 2]);
                self.flare(point, 1.62 * scale, ember, strength);
            }
        }
    }

    /// Sześciokątne pola są rzutowane na sferę względem miejsca uderzenia.
    /// Jasne krawędzie budzą się kolejno pod przechodzącym czołem fali.
    pub(super) fn shield(&mut self, center: Vec3, radius: f32, normal: Vec3, p: f32) {
        let (x, y) = normal.any_orthonormal_pair();
        let surface = |uv: Vec2| {
            let theta = uv.length();
            let dir = uv.normalize_or_zero();
            center + radius * (normal * theta.cos() + (x * dir.x + y * dir.y) * theta.sin())
        };
        let front = wave_angle(p);
        let size = 0.245;
        for q in -4..=4 {
            for r in -4..=4 {
                let uv = size * Vec2::new(1.5 * q as f32, 1.732 * (r as f32 + 0.5 * q as f32));
                let distance = uv.length();
                let lag = front - distance;
                if !(-0.19..1.45).contains(&lag) || distance > 1.65 {
                    continue;
                }
                let power =
                    (1. - p) * ((lag + 0.19) / 0.23).min(1.) * (1. - lag.max(0.) / 1.45).powi(2);
                let blue = Color::linear_rgb(0.04, 0.67, 1.9);
                let middle = self.vertex(surface(uv), blue.with_alpha(power * 0.04));
                for i in 0..6 {
                    let a = i as f32 * TAU / 6.;
                    let off = size * Vec2::new(a.cos(), a.sin());
                    let j = self.vertex(surface(uv + off * 0.82), blue.with_alpha(power * 0.17));
                    self.vertex(surface(uv + off * 0.965), blue.with_alpha(power * 0.65));
                    let k = if i == 5 { middle + 1 } else { j + 2 };
                    self.indices
                        .extend([middle, j, k, j, j + 1, k, k, j + 1, k + 1]);
                }
            }
        }
    }
}

pub(super) fn wave_angle(p: f32) -> f32 {
    0.12 + 1.83 * (1. - (1. - p).powi(3))
}

#[derive(Default)]
pub(in crate::table) struct LightLayer {
    active: Option<(Entity, Handle<Mesh>)>,
    material: Option<Handle<StandardMaterial>>,
    last_vertices: usize,
    last_indices: usize,
}

impl LightLayer {
    /// Siatka dysz zwykle zachowuje liczbę wierzchołków między klatkami.
    /// Przy zmianie efektów bufory nadal mogą rosnąć.
    pub(in crate::table) fn begin(&self, view: Quat) -> LightMesh {
        LightMesh {
            view,
            positions: Vec::with_capacity(self.last_vertices),
            colors: Vec::with_capacity(self.last_vertices),
            indices: Vec::with_capacity(self.last_indices),
        }
    }

    pub(in crate::table) fn clear(&mut self, commands: &mut Commands) {
        self.last_vertices = 0;
        self.last_indices = 0;
        if let Some((entity, _)) = self.active.take() {
            commands.entity(entity).despawn();
        }
    }

    pub(in crate::table) fn update(
        &mut self,
        frame: LightMesh,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
    ) {
        if frame.positions.is_empty() {
            self.clear(commands);
            return;
        }
        self.last_vertices = frame.positions.len();
        self.last_indices = frame.indices.len();
        let normals = vec![[0., 1., 0.]; self.last_vertices];
        // Podmieniamy całą siatkę przed kolejnym renderem. Bevy może przejąć
        // bufory zamiast kopiować je przy ekstrakcji każdej klatki.
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, frame.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, frame.colors)
        .with_inserted_indices(Indices::U32(frame.indices));
        if let Some((_, handle)) = &self.active {
            if let Some(mut slot) = meshes.get_mut(handle) {
                *slot = mesh;
            }
            return;
        }
        let material = self.material.get_or_insert_with(|| {
            materials.add(StandardMaterial {
                unlit: true,
                alpha_mode: AlphaMode::Add,
                cull_mode: None,
                fog_enabled: false,
                ..default()
            })
        });
        let handle = meshes.add(mesh);
        let entity = commands
            .spawn((
                Mesh3d(handle.clone()),
                MeshMaterial3d(material.clone()),
                NotShadowCaster,
                NoFrustumCulling,
                Pickable::IGNORE,
            ))
            .id();
        self.active = Some((entity, handle));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_mesh_can_be_replaced_after_extraction_without_growing_steady_frames() {
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut layer = LightLayer::default();
        let mut previous = None;
        for frame in 0..3 {
            let mut field = layer.begin(Quat::from_rotation_x(-0.74));
            let port = vec3(frame as f32, 30., 5.);
            if frame > 0 {
                assert!(field.positions.capacity() >= 89);
                assert!(field.colors.capacity() >= 89);
                assert!(field.indices.capacity() >= 420);
            }
            field.jet(port, Quat::IDENTITY, 1., 6., Color::WHITE);
            field.flare(port, 3.6, Color::WHITE, 0.43);
            assert_eq!(field.positions.len(), 89);
            assert_eq!(field.indices.len(), 420);
            assert!(field.indices.iter().all(|i| *i < 89));
            assert_eq!(field.positions[48], port.to_array());
            layer.update(field, &mut world.commands(), &mut meshes, &mut materials);
            world.flush();
            let (entity, handle) = layer.active.as_ref().unwrap();
            let key = (*entity, handle.id());
            assert_eq!(*previous.get_or_insert(key), key);
            let mut mesh = meshes.get_mut(handle).unwrap();
            assert_eq!(mesh.asset_usage, RenderAssetUsages::RENDER_WORLD);
            let extracted = mesh.take_gpu_data().unwrap();
            assert_eq!(extracted.count_vertices(), 89);
            assert_eq!(extracted.indices().unwrap().len(), 420);
            let points = extracted
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap();
            assert_eq!(points[48], port.to_array());
        }
        layer.clear(&mut world.commands());
        world.flush();
        assert!(layer.active.is_none());
        assert_eq!(layer.begin(Quat::IDENTITY).positions.capacity(), 0);
    }

    #[test]
    fn low_flash_fades_before_the_mat_can_clip_it() {
        for angle in [0., -0.6, -1.2] {
            let mut mesh = LightLayer::default().begin(Quat::from_rotation_x(angle));
            mesh.flare(Vec3::Y * 8., 55., Color::WHITE, 0.8);
            assert!(mesh.positions.len() > 20);
            assert!(mesh.positions.iter().all(|v| v[1] >= 0.75));
        }
    }

    #[test]
    fn flames_and_sparks_move_above_the_marker_and_fade_by_the_ship() {
        let fire = |t, scale| {
            let mut mesh = LightLayer::default().begin(Quat::from_rotation_x(-0.74));
            mesh.fire(vec3(0., 5., 0.), scale, t);
            mesh
        };
        let mesh = fire(0., 1.);
        assert_ne!(mesh.positions, fire(1., 1.).positions);
        assert!(mesh.positions.iter().any(|v| v[1] > 20.));
        assert!(
            mesh.indices
                .iter()
                .all(|i| (*i as usize) < mesh.positions.len())
        );
        assert!(fire(1., 0.).positions.is_empty());
    }

    #[test]
    fn shield_cells_follow_sphere_and_dissipate() {
        let center = Vec3::new(85., 33., -111.);
        let normal = Vec3::new(-1., 2., 1.).normalize();
        for p in [0., 0.25, 0.5, 0.9, 1.] {
            let mut field = LightMesh::default();
            field.shield(center, 28., normal, p);
            assert!(!field.indices.is_empty());
            assert!(
                field
                    .indices
                    .iter()
                    .all(|i| (*i as usize) < field.positions.len())
            );
            for (&xyz, rgba) in field.positions.iter().zip(field.colors) {
                assert!((Vec3::from(xyz).distance(center) - 28.).abs() < 0.001);
                assert!((0. ..=1.).contains(&rgba[3]));
                if p == 1. {
                    assert_eq!(rgba[3], 0.);
                }
            }
        }
    }
}
