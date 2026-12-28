//! Rozmieszczenie skał i fragmentów wewnątrz rzeczywistego obrysu.
use super::*;
use icewing_core::geometry::{Vec2 as Point, obstacle::ObstacleDef};

/// Wstawiamy coraz mniejsze bryły w wolne miejsca żetonu. Dzięki temu
/// wklęsłe pola szczątków zachowują prześwity i kierunek także po obrocie.
fn clusters(def: &ObstacleDef) -> Vec<(Vec2, f32)> {
    let shape = def.shape(Pose::default());
    let (lo, hi) = shape.bounds();
    let edge = def
        .outline(Pose::default())
        .into_iter()
        .map(|p| vec2(p.x as f32, -p.y as f32))
        .collect::<Vec<_>>();
    let mut samples = Vec::new();
    for i in 1..16 {
        for j in 1..16 {
            let p = Point::new(
                lo.x + (hi.x - lo.x) * i as f64 / 16.,
                lo.y + (hi.y - lo.y) * j as f64 / 16.,
            );
            if shape.point_distance_um(p) != 0 {
                continue;
            }
            let at = vec2(p.x as f32, -p.y as f32);
            let r = edge
                .iter()
                .zip(edge.iter().cycle().skip(1))
                .map(|(&a, &b)| {
                    let d = b - a;
                    let t = (at - a).dot(d) / d.length_squared().max(f32::EPSILON);
                    at.distance_squared(a + t.clamp(0., 1.) * d)
                })
                .fold(f32::INFINITY, f32::min)
                .sqrt();
            samples.push((at, r));
        }
    }
    let mut out = Vec::new();
    for _ in 0..7 {
        let Some(&(center, clearance)) = samples.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else {
            break;
        };
        if clearance < 2.8 {
            break;
        }
        let r = 0.78 * clearance;
        out.push((center, r));
        for (pt, distance) in &mut samples {
            *distance = distance.min(pt.distance(center) - r);
        }
    }
    out
}

/// Podpisana odległość od wklęsłego obrysu, dodatnia wewnątrz żetonu.
/// Wspólna dla spodu i grzbietu. Ich krawędzie muszą schodzić się co do bitu.
fn clearance(edge: &[Vec2], p: Vec2) -> f32 {
    let mut inside = false;
    let mut distance = f32::INFINITY;
    for (&a, &b) in edge.iter().zip(edge.iter().cycle().skip(1)) {
        let d = b - a;
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * d.x / d.y {
            inside = !inside;
        }
        let t = (p - a).dot(d) / d.length_squared().max(f32::EPSILON);
        distance = distance.min(p.distance_squared(a + t.clamp(0., 1.) * d));
    }
    if inside {
        distance.sqrt()
    } else {
        -distance.sqrt()
    }
}

#[derive(Clone, Copy)]
struct Sample {
    p: Vec2,
    gap: f32,
}

struct Rock {
    height: f32,
    step: f32,
    phase: f32,
    pits: Vec<(Vec2, f32)>,
}

impl Rock {
    /// Profil obu połówek od wspólnej grani do wnętrza. Krawędź urywa
    /// się stromo, a szeroki grzbiet ma tylko niewysokie uskoki pod łapy.
    fn column(&self, s: Sample) -> [(Vec3, Vec3); 2] {
        let p = s.p / self.step;
        let f = self.phase;
        let bedding = (p.dot(vec2(0.39, -0.57)) + f).sin() * (p.dot(vec2(0.31, 0.26)) - f).cos();
        let grain = (p.dot(vec2(2.93, 1.57)) + f * 1.78).sin();
        let chips = (p.dot(vec2(-4.37, 5.29)) - f * 3.41).cos();
        let fault = (1. - 3.9 * (p.dot(vec2(0.12, 0.49)) + f + bedding * 0.81).sin().abs()).max(0.);
        let ridge = 0.67 * bedding + 0.4 * grain + 0.19 * chips - 0.61 * fault;
        let mut basin = 0.;
        let mut rim = 0.;
        for &(center, radius) in &self.pits {
            let d = s.p.distance(center) / radius + 0.07 * grain;
            basin += (1. - d * d).max(0.);
            rim += (1. - (d - 1.04).abs() * 4.7).max(0.);
        }
        let lip = self.height * (0.65 + 0.064 * ridge);
        let rise = (s.gap / (3.8 * self.step)).clamp(0., 1.);
        let slope = (rise * (2. - rise)).sqrt();
        let crown = self.height * 0.93 + 0.89 * ridge - 1.54 * basin + 0.41 * rim;
        let top = lip + (crown - lip) * slope;
        let fall = (s.gap / (6.2 * self.step)).clamp(0., 1.);
        let floor = 1.72 + 0.64 * grain - 0.46 * bedding + 0.2 * chips;
        let bottom = lip + (floor - lip) * (fall * (2. - fall)).sqrt();

        // Minerały odsłonięte na grani, ciemniejsza zwietrzelina w rysach
        // i na dnach kraterów. Barwy w liniowym RGB pod lampy stołu.
        let mineral = (0.48 + 0.38 * bedding + 0.2 * chips + 0.13 * f.cos()).clamp(0., 1.);
        let stone = vec3(0.033, 0.038, 0.049).lerp(vec3(0.121, 0.077, 0.041), mineral);
        let light =
            (0.83 + 0.35 * grain + 0.29 * chips + 0.33 * ridge - 0.37 * fault - 0.52 * basin
                + 0.83 * rim)
                .max(0.065);
        let at = |y| vec3(s.p.x, y, s.p.y);
        [
            (at(top), stone * light),
            (at(bottom), stone * (light * (0.86 - 0.41 * fall))),
        ]
    }
}

/// Siatka o przesuniętych węzłach usuwa regularne rzędy ścian. Przycinamy
/// trójkąty do poziomicy odległości od obrysu. Nie ma wachlarza ze środka,
/// który zamykałby wcięcia żetonu. Gęstość zależy od pola, nie rozmiaru bazy.
fn rock(def: &ObstacleDef, phase: f32) -> Mesh {
    let edge: Vec<_> = def
        .outline(Pose::default())
        .into_iter()
        .map(|p| vec2(p.x as f32, -p.y as f32))
        .collect();
    let mut area = 0.;
    let mut perimeter = 0.;
    for (&a, &b) in edge.iter().zip(edge.iter().cycle().skip(1)) {
        area += a.perp_dot(b);
        perimeter += a.distance(b);
    }
    let area = area.abs() * 0.5;
    // Na CPU większa część ścianek byłaby mniejsza od piksela. Uprość
    // jedynie dekoracyjną bryłę, żeton i obrys reguł pochodzą z def.
    let density = 765.;
    #[cfg(target_arch = "wasm32")]
    let density = if crate::web::software_renderer() {
        160.
    } else {
        density
    };
    let step = (area / density).sqrt();
    let inset = area * 0.052 / perimeter;
    let shape = Rock {
        step,
        phase,
        height: (15.8 + 0.126 * area.sqrt()).clamp(18.5, 23.45),
        pits: clusters(def)
            .into_iter()
            .enumerate()
            .filter_map(|(i, (p, r))| {
                let a = phase + 1.53 * i as f32;
                let size = (r * 0.44).min(4.21 * step);
                (size > 1.69 * step).then_some((p + Vec2::from_angle(a) * r * 0.34, size))
            })
            .collect(),
    };
    let lo = edge.iter().copied().fold(Vec2::INFINITY, Vec2::min) - Vec2::splat(step);
    let hi = edge.iter().copied().fold(Vec2::NEG_INFINITY, Vec2::max) + Vec2::splat(step);
    let dimensions = ((hi - lo) / step).ceil().as_uvec2() + UVec2::ONE;
    let w = dimensions.x as usize;
    let h = dimensions.y as usize;
    let samples: Vec<_> = (0..w * h)
        .map(|i| {
            let grid = vec2((i % w) as f32, (i / w) as f32);
            let jitter = vec2(
                (grid.dot(vec2(22.7, 37.51)) + phase).cos(),
                (grid.dot(vec2(-5.84, 11.23)) - phase).sin(),
            );
            let p = lo + step * (grid + 0.21 * jitter);
            let gap = clearance(&edge, p) - inset * (1. + 0.23 * jitter.x);
            // Unikamy trójkątów zerowych, gdy węzeł trafi w samą poziomicę.
            Sample {
                p,
                gap: if gap >= 0. {
                    gap.max(0.012)
                } else {
                    gap.min(-0.012)
                },
            }
        })
        .collect();
    let mut positions = Vec::with_capacity(12_000);
    let mut colors = Vec::with_capacity(12_000);
    let mut normals = Vec::with_capacity(12_000);
    let mut cut = |tri: [usize; 3]| {
        let mut polygon = [samples[tri[0]]; 4];
        let mut len = 0;
        for i in 0..3 {
            let a = samples[tri[i]];
            let b = samples[tri[(i + 1) % 3]];
            if a.gap > 0. {
                polygon[len] = a;
                len += 1;
            }
            if (a.gap > 0.) != (b.gap > 0.) {
                // Obie strony krawędzi interpolują od końca wewnętrznego.
                let (u, v) = if a.gap > 0. { (a, b) } else { (b, a) };
                polygon[len] = Sample {
                    p: u.p.lerp(v.p, u.gap / (u.gap - v.gap)),
                    gap: 0.,
                };
                len += 1;
            }
        }
        if len < 3 {
            return;
        }
        let columns = polygon.map(|s| shape.column(s));
        for j in 2..len {
            for (face, ids) in [(0, [0, j - 1, j]), (1, [0, j, j - 1])] {
                let [a, b, c] = ids.map(|id| columns[id][face].0);
                let normal = (b - a).cross(c - a).normalize_or_zero();
                for id in ids {
                    let (p, color) = columns[id][face];
                    positions.push(p.to_array());
                    colors.push(color.extend(1.).to_array());
                    normals.push(normal.to_array());
                }
            }
        }
    };
    for row in 0..h - 1 {
        for col in 0..w - 1 {
            let a = row * w + col;
            let (b, c, d) = (a + 1, a + w, a + w + 1);
            let len = |i: usize, j: usize| samples[i].p.distance_squared(samples[j].p);
            if len(a, d) < len(b, c) {
                cut([a, c, d]);
                cut([a, d, b]);
            } else {
                cut([a, c, b]);
                cut([b, c, d]);
            }
        }
    }
    let indices = Indices::U32((0..positions.len() as u32).collect());
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(indices)
}

pub(super) fn wreck(k: &mut Kit, pos: Vec3, r: f32, n: usize) {
    let q = Quat::from_rotation_y(1.93 * n as f32 + 0.51)
        * Quat::from_rotation_x(0.59)
        * Quat::from_rotation_z(0.21);
    if n == 0 {
        // Rozerwany kołnierz silnika z wystającymi żebrami.
        for (y, width, color) in [(0., 0.13, DARK), (0.21, 0.061, STEEL), (-0.17, 0.047, GOLD)] {
            let arc = Torus::new((0.6 - width) * r, (0.6 + width) * r)
                .mesh()
                .minor_resolution(6)
                .major_resolution(24)
                .angle_range(0.5..=5.82)
                .build();
            k.part(arc, pos + q * Vec3::Y * y * r, q, color);
        }
        for i in 0..9 {
            let rot = q * Quat::from_rotation_y(0.58 + 0.62 * i as f32);
            k.block(
                pos + rot * Vec3::X * r * 0.6,
                vec3(0.24, 0.67, 0.087) * r,
                rot,
                STEEL,
            );
        }
    } else {
        k.block(pos, vec3(1.51, 0.19, 0.93) * r, q, DARK);
        for i in -1_i32..=1 {
            let color = match (n + i.unsigned_abs() as usize) % 3 {
                0 => STEEL,
                1 => IVORY,
                _ => vec3(0.51, 0.089, 0.027),
            };
            k.block(
                pos + q * vec3(i as f32 * 0.49, 0.13, i as f32 * 0.11) * r,
                vec3(0.43, 0.19, 0.98) * r,
                q,
                color,
            );
        }
        k.block(
            pos - q * Vec3::Y * r * 0.12,
            vec3(1.85, 0.27, 0.2) * r,
            q,
            GOLD * 0.44,
        );
    }
}

pub(super) fn plume(k: &mut Kit, pos: Vec3, r: f32, hot: bool) {
    for i in 0..3 {
        let a = TAU * i as f32 / 3.;
        let mut mesh = Sphere::new(1.).mesh().ico(3).unwrap();
        let mut colors = Vec::new();
        if let Some(VertexAttributeValues::Float32x3(points)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
        {
            for v in points {
                let n = Vec3::from_array(*v);
                let noise = (a + n.x * 5. + n.z * 3.).sin() * (n.z * 7. + n.y * 4.).cos();
                let density = (0.57 + 0.33 * n.y + 0.29 * noise).clamp(0.03, 1.);
                let (dark, bright) = if hot {
                    (vec3(0.25, 0.011, 0.024), vec3(2.4, 0.38, 0.12))
                } else {
                    (vec3(0.13, 0.10, 0.54), vec3(0.41, 1.28, 1.42))
                };
                let tint = dark.lerp(bright, density * density);
                colors.push(tint.extend(0.035 + 0.34 * density).to_array());
                *v = (n * vec3(0.72, 0.58, 0.74) * (1. + 0.16 * noise) * r).to_array();
            }
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
        let offset = vec3(a.sin(), 0.38 * a.cos(), a.cos()) * 0.42 * r;
        k.part(mesh, pos + offset, Quat::from_rotation_y(a), CYAN);
    }
}

/// Przekroje gazu dzielą obrys, ale mają różną gęstość i wysokość.
/// Nierówności rosną przy szczycie chmury. Dolne warstwy zamykają
/// przerwy widoczne między pojedynczymi kłębami z niskiej kamery.
fn cloud(def: &ObstacleDef, phase: f32) -> Mesh {
    let edge: Vec<_> = def
        .outline(Pose::default())
        .into_iter()
        .map(|p| vec2(p.x as f32, -p.y as f32))
        .collect();
    let lo = edge.iter().copied().fold(Vec2::INFINITY, Vec2::min);
    let hi = edge.iter().copied().fold(Vec2::NEG_INFINITY, Vec2::max);
    let step = ((hi.x - lo.x) * (hi.y - lo.y) / 760.).sqrt();
    let dims = ((hi - lo) / step).ceil().as_uvec2() + UVec2::splat(3);
    let (w, h) = (dims.x as usize, dims.y as usize);
    let mut points = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    let mut columns = Vec::new();
    for i in 0..w * h {
        let grid = vec2((i % w) as f32, (i / w) as f32);
        let p = lo + (grid - Vec2::ONE) * step;
        let edge = clearance(&edge, p).max(0.);
        let wave = (0.21 * p.x + phase + (p.y * 0.15).sin()).cos();
        let pocket = (0.23 * p.y - 0.09 * p.x + phase).sin();
        let height = (edge * 1.94).sqrt() * (3.3 + 0.79 * wave + 0.87 * pocket);
        columns.push((p, edge, height, wave, pocket));
    }
    for layer in 0..11 {
        let t = layer as f32 / 10.;
        let weight = (1. - (2. * t - 1.).powi(2)).sqrt();
        for (i, &(p, gap, height, wave, pocket)) in columns.iter().enumerate() {
            let u = (p.x * 0.45 + p.y * 0.31 + 3. * t + phase).cos();
            let v = (0.36 * p.y - 1.6 * wave - 3. * t).sin();
            let noise = u * v;
            let density = (0.51 + 0.29 * wave + 0.18 * pocket + 0.33 * noise).clamp(0., 1.);
            let opacity = weight * (gap * 0.19).min(1.) * (0.039 + 0.16 * density);
            let tint =
                vec3(0.20, 0.011, 0.046).lerp(vec3(2.23, 0.41, 0.11), density * (0.3 + 0.7 * t));
            let y = 1.6 + height * t * (1. + 0.19 * noise);
            let idx = points.len() as u32;
            points.push([p.x, y, p.y]);
            colors.push(tint.extend(opacity).to_array());
            if i >= w
                && i % w != 0
                && [i, i - 1, i - w, i - w - 1]
                    .iter()
                    .any(|&j| columns[j].1 > 0.)
            {
                let b = idx - w as u32;
                indices.extend([b - 1, idx - 1, b, b, idx - 1, idx]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 1., 0.]; points.len()])
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

pub(super) fn field(k: &mut Kit, def: &ObstacleDef) {
    let phase = def.xws.bytes().map(u32::from).sum::<u32>() as f32;
    if def.kind == ObstacleKind::Asteroid {
        k.0 = rock(def, phase);
        return;
    }
    if def.kind == ObstacleKind::Gas {
        k.0 = cloud(def, phase);
        return;
    }
    for (i, (center, r)) in clusters(def).into_iter().enumerate() {
        let seed = phase + 1.97 * i as f32;
        let pos = vec3(center.x, r * 0.89 + 1.7 + seed.sin(), center.y);
        wreck(k, pos, r, i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asteroids_have_one_closed_surface_within_the_token_and_a_low_crown() {
        use std::collections::BTreeMap;

        for def in obstacle::CATALOG
            .iter()
            .filter(|o| o.kind == ObstacleKind::Asteroid)
        {
            let mut k = Kit::new();
            field(&mut k, def);
            let vertices =
                k.0.attribute(Mesh::ATTRIBUTE_POSITION)
                    .unwrap()
                    .as_float3()
                    .unwrap();
            let mut edges = BTreeMap::new();
            let mut projected = 0.;
            let mut peak = 0_f32;
            for triangle in vertices.as_chunks::<3>().0 {
                let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(triangle[i]));
                projected += (b - a).cross(c - a).y.max(0.) * 0.5;
                for i in 0..3 {
                    let p = triangle[i];
                    peak = peak.max(p[1]);
                    assert!(p[1] > 0., "{}", def.xws);
                    let a = p.map(f32::to_bits);
                    let b = triangle[(i + 1) % 3].map(f32::to_bits);
                    *edges.entry((a.min(b), a.max(b))).or_insert(0_u32) += 1;
                }
            }
            assert!(edges.values().all(|&count| count == 2), "{}", def.xws);
            assert!((17.0..=24.0).contains(&peak), "{} {peak}", def.xws);
            let edge: Vec<_> = def
                .outline(Pose::default())
                .into_iter()
                .map(|p| vec2(p.x as f32, -p.y as f32))
                .collect();
            let area = edge
                .iter()
                .zip(edge.iter().cycle().skip(1))
                .map(|(&a, &b)| a.perp_dot(b))
                .sum::<f32>()
                .abs()
                * 0.5;
            let cover = projected / area;
            assert!((0.93..=0.97).contains(&cover), "{} {cover}", def.xws);
            for &(v, _) in edges.keys() {
                let [x, _, z] = v.map(f32::from_bits);
                assert!(clearance(&edge, vec2(x, z)) >= -0.02, "{}", def.xws);
            }
        }
    }

    #[test]
    fn clusters_respect_rotated_concave_footprints() {
        let pose = Pose::new(41_000, -103_000, 61_000);
        let tr = crate::table::pose_transform(pose);
        for def in obstacle::CATALOG
            .iter()
            .filter(|o| o.kind != ObstacleKind::Asteroid)
        {
            let shape = def.shape(pose);
            let placed = clusters(def);
            assert!(!placed.is_empty(), "{}", def.xws);
            for (center, r) in placed {
                for j in 0..12 {
                    let p = center + Vec2::from_angle(TAU * j as f32 / 12.) * r;
                    let scene = tr.transform_point(vec3(p.x, 0., p.y));
                    assert_eq!(
                        shape.point_distance_um(Point::new(scene.x as f64, -scene.z as f64)),
                        0
                    );
                }
            }
        }
    }
}
