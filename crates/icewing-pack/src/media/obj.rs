//! Wczytanie OBJ (pozycje, normalne, UV; bez materiałów) i zapis jako GLB z jedną siatką.
//!
//! Osie i jednostki zostają jak w pliku modu (Y w górę, przód modelu to -Z, +X to prawa burta;
//! sprawdzone na YT-1300, którego kokpit leży po prawej). Skala do mm jest w `manifest.json`.

use std::collections::HashMap;

/// Siatka trójkątów z jednym zestawem indeksów.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// UV w konwencji glTF (początek w lewym górnym rogu).
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

fn parse_floats<const N: usize>(it: &mut std::str::SplitWhitespace<'_>) -> Option<[f32; N]> {
    let mut out = [0.0f32; N];
    for v in out.iter_mut() {
        *v = it.next()?.parse().ok()?;
    }
    Some(out)
}

/// Indeks OBJ (od 1, ujemny względem końca) -> indeks od 0.
fn resolve(idx: &str, len: usize) -> Option<usize> {
    if idx.is_empty() {
        return None;
    }
    let i: i64 = idx.parse().ok()?;
    let r = if i > 0 { i - 1 } else { len as i64 + i };
    (0..len as i64).contains(&r).then_some(r as usize)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 && l.is_finite() {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Parsuje tekst OBJ. Wielokąty są dzielone wachlarzem; wierzchołki bez normalnej dostają
/// wygładzoną normalną z sąsiednich ścian.
pub fn parse(text: &str) -> Result<Mesh, String> {
    let mut v: Vec<[f32; 3]> = Vec::new();
    let mut vt: Vec<[f32; 2]> = Vec::new();
    let mut vn: Vec<[f32; 3]> = Vec::new();
    let mut mesh = Mesh::default();
    let mut seen: HashMap<(usize, Option<usize>, Option<usize>), u32> = HashMap::new();
    let mut needs_normal: Vec<bool> = Vec::new();
    let mut corners: Vec<u32> = Vec::new();

    for (lineno, line) in text.lines().enumerate() {
        let mut it = line.split_whitespace();
        let Some(tag) = it.next() else { continue };
        let bad = || format!("linia {}: zły wpis '{}'", lineno + 1, line.trim());
        match tag {
            "v" => v.push(parse_floats::<3>(&mut it).ok_or_else(bad)?),
            "vt" => {
                let u: f32 = it.next().and_then(|s| s.parse().ok()).ok_or_else(bad)?;
                let w: f32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                vt.push([u, 1.0 - w]);
            }
            "vn" => vn.push(parse_floats::<3>(&mut it).ok_or_else(bad)?),
            "f" => {
                corners.clear();
                for c in it {
                    let mut parts = c.split('/');
                    let vi = resolve(parts.next().unwrap_or(""), v.len()).ok_or_else(bad)?;
                    let ti = parts.next().and_then(|s| resolve(s, vt.len()));
                    let ni = parts.next().and_then(|s| resolve(s, vn.len()));
                    let key = (vi, ti, ni);
                    let idx = *seen.entry(key).or_insert_with(|| {
                        mesh.positions.push(v[vi]);
                        mesh.uvs.push(ti.map(|t| vt[t]).unwrap_or([0.0, 0.0]));
                        mesh.normals
                            .push(ni.map(|n| normalize(vn[n])).unwrap_or([0.0; 3]));
                        needs_normal.push(ni.is_none());
                        (mesh.positions.len() - 1) as u32
                    });
                    corners.push(idx);
                }
                if corners.len() < 3 {
                    continue;
                }
                for k in 1..corners.len() - 1 {
                    mesh.indices
                        .extend([corners[0], corners[k], corners[k + 1]]);
                }
            }
            _ => {}
        }
    }
    if mesh.indices.is_empty() {
        return Err("brak ścian".into());
    }
    if needs_normal.iter().any(|&b| b) {
        let mut acc = vec![[0.0f32; 3]; mesh.positions.len()];
        for t in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.positions[i as usize]);
            let n = cross(sub(b, a), sub(c, a));
            for &i in t {
                let s = &mut acc[i as usize];
                s[0] += n[0];
                s[1] += n[1];
                s[2] += n[2];
            }
        }
        for (i, need) in needs_normal.iter().enumerate() {
            if *need {
                mesh.normals[i] = normalize(acc[i]);
            }
        }
    }
    Ok(mesh)
}

impl Mesh {
    /// Dokleja drugą siatkę (osobne wierzchołki, indeksy przesunięte).
    pub fn append(&mut self, other: &Mesh) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.uvs.extend_from_slice(&other.uvs);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        for p in &self.positions {
            for k in 0..3 {
                mn[k] = mn[k].min(p[k]);
                mx[k] = mx[k].max(p[k]);
            }
        }
        (mn, mx)
    }

    /// Plik GLB (glTF 2.0): jedna scena, jeden węzeł, jedna siatka z jednym prymitywem
    /// bez materiału. Bufor: pozycje, normalne, UV, indeksy `u32`.
    pub fn to_glb(&self, name: &str) -> Vec<u8> {
        let n = self.positions.len();
        let mut bin: Vec<u8> = Vec::with_capacity(n * 32 + self.indices.len() * 4);
        for p in &self.positions {
            p.iter()
                .for_each(|f| bin.extend_from_slice(&f.to_le_bytes()));
        }
        let nrm_off = bin.len();
        for p in &self.normals {
            p.iter()
                .for_each(|f| bin.extend_from_slice(&f.to_le_bytes()));
        }
        let uv_off = bin.len();
        for p in &self.uvs {
            p.iter()
                .for_each(|f| bin.extend_from_slice(&f.to_le_bytes()));
        }
        let idx_off = bin.len();
        for i in &self.indices {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        let idx_len = bin.len() - idx_off;
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let (mn, mx) = self.bounds();
        let json = serde_json::json!({
            "asset": { "version": "2.0", "generator": "icewing-pack build-media" },
            "scene": 0,
            "scenes": [ { "nodes": [0] } ],
            "nodes": [ { "mesh": 0, "name": name } ],
            "meshes": [ { "name": name, "primitives": [ {
                "attributes": { "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 },
                "indices": 3,
                "mode": 4
            } ] } ],
            "buffers": [ { "byteLength": bin.len() } ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": nrm_off, "target": 34962 },
                { "buffer": 0, "byteOffset": nrm_off, "byteLength": uv_off - nrm_off, "target": 34962 },
                { "buffer": 0, "byteOffset": uv_off, "byteLength": idx_off - uv_off, "target": 34962 },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": idx_len, "target": 34963 }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": n, "type": "VEC3",
                  "min": mn, "max": mx },
                { "bufferView": 1, "componentType": 5126, "count": n, "type": "VEC3" },
                { "bufferView": 2, "componentType": 5126, "count": n, "type": "VEC2" },
                { "bufferView": 3, "componentType": 5125, "count": self.indices.len(), "type": "SCALAR" }
            ]
        });
        let mut json_bytes = serde_json::to_vec(&json).expect("json");
        while !json_bytes.len().is_multiple_of(4) {
            json_bytes.push(b' ');
        }
        let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&json_bytes);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUAD: &str = "\
# kwadrat z jednym trójkątem bez normalnych
mtllib x.mtl
v 0 0 0
v 1 0 0
v 1 0 -1
v 0 0 -1
vt 0 0
vt 1 0
vt 1 1
vt 0 1
vn 0 1 0
usemtl a
f 1/1/1 2/2/1 3/3/1 4/4/1
f -4 -2 -1
";

    #[test]
    fn parses_quad_and_fan() {
        let m = parse(QUAD).unwrap();
        // 4 wierzchołki z normalną i 3 bez (inne klucze).
        assert_eq!(m.positions.len(), 7);
        assert_eq!(m.indices.len(), 9);
        assert_eq!(&m.indices[..6], &[0, 1, 2, 0, 2, 3]);
        // V odwrócone do konwencji glTF.
        assert_eq!(m.uvs[2], [1.0, 0.0]);
        assert_eq!(m.uvs[0], [0.0, 1.0]);
        // Wygładzona normalna trójkąta (1, 3, 4) w płaszczyźnie XZ, nawinięcie CCW z góry.
        let n = m.normals[4];
        assert!((n[1] - 1.0).abs() < 1e-6, "{n:?}");
    }

    #[test]
    fn rejects_bad_index_and_empty() {
        assert!(parse("v 0 0 0\nf 1 2 3\n").is_err());
        assert!(parse("v 0 0 0\n").is_err());
    }

    #[test]
    fn glb_header_and_chunks() {
        let m = parse(QUAD).unwrap();
        let glb = m.to_glb("t");
        assert_eq!(&glb[0..4], b"glTF");
        let total = u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize;
        assert_eq!(total, glb.len());
        let jlen = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        assert_eq!(jlen % 4, 0);
        let json: serde_json::Value = serde_json::from_slice(&glb[20..20 + jlen]).unwrap();
        assert_eq!(json["accessors"][3]["count"], 9);
        assert_eq!(&glb[24 + jlen..28 + jlen], b"BIN\0");
        let blen = u32::from_le_bytes(glb[20 + jlen..24 + jlen].try_into().unwrap()) as usize;
        assert_eq!(
            blen,
            json["buffers"][0]["byteLength"].as_u64().unwrap() as usize
        );
        assert_eq!(28 + jlen + blen, glb.len());
    }

    #[test]
    fn append_offsets_indices() {
        let mut a = parse(QUAD).unwrap();
        let b = a.clone();
        a.append(&b);
        assert_eq!(a.positions.len(), 14);
        assert_eq!(a.indices[9], 7);
    }
}
