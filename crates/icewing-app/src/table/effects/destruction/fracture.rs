//! Podział rzeczywistej powierzchni kadłuba. Tniemy wzdłuż krawędzi
//! trójkątów, więc przy zerowym rozsunięciu elementy pasują bez szczelin.
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues as Values},
    prelude::*,
};

struct Face {
    indices: [usize; 3],
    center: Vec3,
    weight: f32,
}

fn faces(points: &[[f32; 3]], mut indices: impl Iterator<Item = usize>) -> Option<Vec<Face>> {
    let mut faces = Vec::with_capacity(indices.size_hint().0 / 3);
    while let Some(i) = indices.next() {
        let ids = [i, indices.next()?, indices.next()?];
        if ids.iter().any(|&v| v >= points.len()) {
            return None;
        }
        let [a, b, c] = ids.map(|v| Vec3::from_array(points[v]));
        faces.push(Face {
            indices: ids,
            center: (a + b + c) / 3.,
            weight: (b - a).cross(c - a).length(),
        });
    }
    Some(faces)
}

struct Part<'a> {
    faces: &'a mut [Face],
    origin: Vec3,
    weight: f32,
    span: Vec3,
}

impl<'a> Part<'a> {
    fn new(faces: &'a mut [Face]) -> Self {
        let mut sum = Vec3::ZERO;
        let mut weight = 0.;
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for face in faces.iter() {
            sum += face.center * face.weight;
            weight += face.weight;
            lo = lo.min(face.center);
            hi = hi.max(face.center);
        }
        // Gęsta siatka drobnych detali silnika nie przesuwa środka skrzydła.
        let origin = if weight > 0. {
            sum / weight
        } else {
            (lo + hi) * 0.5
        };
        Self {
            faces,
            origin,
            weight,
            span: hi - lo,
        }
    }

    fn cut(self, n: usize) -> [Self; 2] {
        // Lekko skośna płaszczyzna przez środek powierzchni, w poprzek
        // najdłuższej osi. Całe ściany po obu stronach dają poszarpany brzeg.
        let mut normal = Vec3::new(0.21, -0.27, 0.16) * if n.is_multiple_of(2) { -1. } else { 1. };
        normal[self.span.max_position()] = 1.;
        let mut mid = 0;
        for i in 0..self.faces.len() {
            if (self.faces[i].center - self.origin).dot(normal) < 0. {
                self.faces.swap(mid, i);
                mid += 1;
            }
        }
        // Tylko przy współpłaszczyznowych środkach lub błędzie zaokrąglenia.
        if mid == 0 || mid == self.faces.len() {
            let axis = self.span.max_position();
            mid = self.faces.len() / 2;
            self.faces
                .select_nth_unstable_by(mid, |a, b| a.center[axis].total_cmp(&b.center[axis]));
        }
        let (a, b) = self.faces.split_at_mut(mid);
        [Self::new(a), Self::new(b)]
    }
}

/// Jeden wspólny sposób kopiowania pozycji, UV, normalnych, stycznych
/// i pozostałych atrybutów bez zmiany formatu ani rozpakowywania do f32.
fn gather(values: &Values, vertices: &[usize]) -> Values {
    macro_rules! copy_values {
        ($($format:ident),* $(,)?) => {
            match values {
                $(Values::$format(v) => Values::$format(vertices.iter().map(|&i| v[i]).collect())),*
            }
        };
    }
    copy_values!(
        Uint8,
        Uint8x2,
        Uint8x4,
        Sint8,
        Sint8x2,
        Sint8x4,
        Unorm8,
        Unorm8x2,
        Unorm8x4,
        Snorm8,
        Snorm8x2,
        Snorm8x4,
        Uint16,
        Uint16x2,
        Uint16x4,
        Sint16,
        Sint16x2,
        Sint16x4,
        Unorm16,
        Unorm16x2,
        Unorm16x4,
        Snorm16,
        Snorm16x2,
        Snorm16x4,
        Float16,
        Float16x2,
        Float16x4,
        Float32,
        Float32x2,
        Float32x3,
        Float32x4,
        Uint32,
        Uint32x2,
        Uint32x3,
        Uint32x4,
        Sint32,
        Sint32x2,
        Sint32x3,
        Sint32x4,
        Float64,
        Float64x2,
        Float64x3,
        Float64x4,
        Unorm10_10_10_2,
        Unorm8x4Bgra,
    )
}

pub(super) fn split(mesh: &Mesh) -> Vec<(Mesh, Vec3)> {
    let Some(points) = mesh
        .try_attribute(Mesh::ATTRIBUTE_POSITION)
        .ok()
        .and_then(Values::as_float3)
    else {
        return vec![];
    };
    if mesh.primitive_topology() != PrimitiveTopology::TriangleList
        || mesh.attributes().any(|(_, v)| v.len() != points.len())
    {
        return vec![];
    }
    let Some(mut triangles) = (match mesh.try_indices_option() {
        Ok(Some(indices)) => faces(points, indices.iter()),
        Ok(None) => faces(points, 0..points.len()),
        Err(_) => None,
    }) else {
        return vec![];
    };
    let whole = Part::new(&mut triangles);
    if whole.weight <= 0. || !whole.origin.is_finite() {
        return vec![];
    }
    let mut parts = vec![whole];
    while parts.len() < 10 {
        let Some((i, _)) = parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.faces.len() >= 4 && p.weight > 0.)
            .max_by(|(_, a), (_, b)| a.weight.total_cmp(&b.weight))
        else {
            break;
        };
        let part = parts.swap_remove(i);
        parts.extend(part.cut(parts.len()));
    }

    // Jedna mapa na czas rozpadu. W odłamku zostają wyłącznie używane
    // wierzchołki. Nie sklejamy szwów tekstury o tej samej pozycji.
    let mut map = vec![u32::MAX; points.len()];
    let mut vertices = Vec::new();
    let mut result = Vec::with_capacity(parts.len());
    for part in parts {
        let mut indices = Vec::with_capacity(part.faces.len() * 3);
        for i in part.faces.iter().flat_map(|f| f.indices) {
            if map[i] == u32::MAX {
                map[i] = vertices.len() as u32;
                vertices.push(i);
            }
            indices.push(map[i]);
        }
        let mut shard = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        for (&attr, values) in mesh.attributes() {
            shard.insert_attribute(attr, gather(values, &vertices));
        }
        shard.insert_indices(Indices::U32(indices));
        result.push((shard, part.origin));
        for i in vertices.drain(..) {
            map[i] = u32::MAX;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragments_preserve_each_face_once_in_the_original_coordinate_system() {
        let mut mesh = Sphere::new(1.)
            .mesh()
            .ico(3)
            .unwrap()
            .translated_by(vec3(11., 2., -9.));
        let labels: Vec<_> = (0..mesh.count_vertices())
            .map(|i| [i as f32, 0., 0., 1.])
            .collect();
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, labels);
        let original: Vec<_> = mesh.indices().unwrap().iter().collect();
        let mut expected = original.as_chunks::<3>().0.to_vec();
        let parts = split(&mesh);
        assert_eq!(parts.len(), 10);
        let mut restored = Vec::new();
        for (piece, origin) in parts {
            assert!(origin.distance(vec3(11., 2., -9.)) <= 1.001);
            assert!(piece.count_vertices() < mesh.count_vertices());
            let Some(Values::Float32x4(ids)) = piece.attribute(Mesh::ATTRIBUTE_COLOR) else {
                panic!()
            };
            let ids: Vec<_> = ids.iter().map(|p| p[0] as usize).collect();
            for (&attr, values) in mesh.attributes() {
                assert_eq!(piece.attribute(attr), Some(&gather(values, &ids)));
            }
            let index: Vec<_> = piece.indices().unwrap().iter().map(|i| ids[i]).collect();
            restored.extend_from_slice(index.as_chunks::<3>().0);
        }
        expected.sort_unstable();
        restored.sort_unstable();
        assert_eq!(restored, expected);
    }

    #[test]
    fn accepts_unindexed_triangles_and_rejects_bad_indices() {
        let mut mesh = Mesh::from(Cuboid::default());
        mesh.duplicate_vertices();
        assert!(!split(&mesh).is_empty());
        mesh.insert_indices(Indices::U16(vec![0, 1, u16::MAX]));
        assert!(split(&mesh).is_empty());
    }
}
