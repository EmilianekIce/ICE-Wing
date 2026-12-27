//! Parsowanie `MoveLUT.lua` (tylko tekstowo, bez wykonywania Lua) i generowanie Rusta.

use regex::Regex;
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Default, Clone)]
pub struct Entry {
    pub data_num: Option<usize>,
    pub length: Option<f32>,
    pub pos_xz: Option<Vec<[f32; 2]>>,
    pub rot_y: Option<Vec<f32>>,
}

pub struct Group {
    pub base: String,
    pub kind: String,
    pub entries: Vec<(usize, Entry)>,
}

fn numbers(s: &str) -> Result<Vec<f32>, String> {
    let re = Regex::new(r"-?\d+(?:\.\d+)?").unwrap();
    re.find_iter(s)
        .map(|m| m.as_str().parse::<f32>().map_err(|e| format!("{s}: {e}")))
        .collect()
}

fn set_field(e: &mut Entry, field: &str, value: &str) -> Result<(), String> {
    match field {
        "dataNum" => e.data_num = Some(value.trim().parse().map_err(|x| format!("dataNum: {x}"))?),
        "length" => e.length = Some(value.trim().parse().map_err(|x| format!("length: {x}"))?),
        "posXZ" => {
            let n = numbers(value)?;
            if n.len() % 2 != 0 {
                return Err("posXZ: nieparzysta liczba liczb".into());
            }
            e.pos_xz = Some(n.chunks(2).map(|c| [c[0], c[1]]).collect());
        }
        "rotY" => e.rot_y = Some(numbers(value)?),
        other => return Err(format!("nieznane pole: {other}")),
    }
    Ok(())
}

/// Wycina zawartość nawiasu klamrowego zaczynającego się po `key` (z zagnieżdżeniami).
fn braced(body: &str, key: &str) -> Option<String> {
    let start = body.find(key)?;
    let rest = &body[start + key.len()..];
    let open = rest.find('{')?;
    let mut depth = 0;
    for (i, c) in rest[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(rest[open + 1..open + i].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

fn scalar(body: &str, key: &str) -> Option<String> {
    let re = Regex::new(&format!(r"\b{key}\s*=\s*(-?\d+(?:\.\d+)?)")).unwrap();
    re.captures(body).map(|c| c[1].to_string())
}

type Table = BTreeMap<(String, String), BTreeMap<usize, Entry>>;

pub fn parse(text: &str) -> Result<Vec<Group>, String> {
    let line_re = Regex::new(r"^MoveLUT\.(\w+)\.(\w+)\[(\d+)\]\.(\w+)\s*=\s*(.+?)\s*$").unwrap();
    let inline_re = Regex::new(r"^MoveLUT\.(\w+)\.(\w+)\[(\d+)\]\s*=\s*\{(.+)\}\s*$").unwrap();
    // (baza, typ) -> indeks -> wpis; BTreeMap daje deterministyczną kolejność.
    let mut map: Table = BTreeMap::new();
    for (ln, line) in text.lines().enumerate() {
        let ctx = |e: String| format!("linia {}: {e}", ln + 1);
        if let Some(c) = line_re.captures(line) {
            if &c[1] == "hugeBase" {
                continue;
            }
            let idx: usize = c[3].parse().map_err(|e| ctx(format!("{e}")))?;
            let e = map
                .entry((c[1].to_string(), c[2].to_string()))
                .or_default()
                .entry(idx)
                .or_default();
            set_field(e, &c[4], &c[5]).map_err(ctx)?;
        } else if let Some(c) = inline_re.captures(line) {
            if &c[1] == "hugeBase" {
                continue;
            }
            let idx: usize = c[3].parse().map_err(|e| ctx(format!("{e}")))?;
            let body = &c[4];
            let e = map
                .entry((c[1].to_string(), c[2].to_string()))
                .or_default()
                .entry(idx)
                .or_default();
            if let Some(v) = scalar(body, "dataNum") {
                set_field(e, "dataNum", &v).map_err(ctx)?;
            }
            if let Some(v) = scalar(body, "length") {
                set_field(e, "length", &v).map_err(ctx)?;
            }
            if let Some(v) = braced(body, "posXZ") {
                set_field(e, "posXZ", &v).map_err(ctx)?;
            }
            if let Some(v) = braced(body, "rotY") {
                set_field(e, "rotY", &v).map_err(ctx)?;
            }
        }
    }
    let mut groups = Vec::new();
    for ((base, kind), entries) in map {
        let mut out = Vec::new();
        let first = entries.keys().next().copied().unwrap_or(0);
        for (expected, (idx, e)) in (first..).zip(entries) {
            let name = format!("{base}.{kind}[{idx}]");
            if idx != expected {
                return Err(format!("{name}: luka w indeksach"));
            }
            let pos = e.pos_xz.as_ref().ok_or(format!("{name}: brak posXZ"))?;
            let rot = e.rot_y.as_ref().ok_or(format!("{name}: brak rotY"))?;
            let n = e.data_num.ok_or(format!("{name}: brak dataNum"))?;
            if e.length.is_none() {
                return Err(format!("{name}: brak length"));
            }
            if pos.len() < n || rot.len() < n {
                return Err(format!(
                    "{name}: dataNum={n}, posXZ={}, rotY={}",
                    pos.len(),
                    rot.len()
                ));
            }
            out.push((idx, e));
        }
        groups.push(Group {
            base,
            kind,
            entries: out,
        });
    }
    Ok(groups)
}

pub fn render(groups: &[Group]) -> String {
    let mut s = String::new();
    s.push_str(
        "// PLIK WYGENEROWANY przez `icewing-pack gen-lut`. Nie edytować ręcznie.\n\
         //\n\
         // Pochodzenie: tablice trajektorii ruchu z modu Tabletop Simulatora X-Wing 2.0\n\
         // (Game/Mechanic/Movement/MoveLUT.lua), wygenerowane pierwotnie przez\n\
         // https://github.com/tjakubo2/xwing_traj. Pominięto hugeBase.\n\
         // Licencja: GPL-3.0-only (jak mod i cały projekt).\n\n\
         use super::{Lut, LutGroup};\n\n\
         pub static TABLE: &[LutGroup] = &[\n",
    );
    for g in groups {
        let _ = writeln!(
            s,
            "    LutGroup {{ base: {:?}, kind: {:?}, entries: &[",
            g.base, g.kind
        );
        for (idx, e) in &g.entries {
            let pos: Vec<String> = e
                .pos_xz
                .as_ref()
                .unwrap()
                .iter()
                .map(|p| format!("[{:?}, {:?}]", p[0], p[1]))
                .collect();
            let rot: Vec<String> = e
                .rot_y
                .as_ref()
                .unwrap()
                .iter()
                .map(|r| format!("{r:?}"))
                .collect();
            let _ = writeln!(
                s,
                "        Lut {{ index: {idx}, data_num: {}, length: {:?}, pos_xz: &[{}], rot_y: &[{}] }},",
                e.data_num.unwrap(),
                e.length.unwrap(),
                pos.join(", "),
                rot.join(", ")
            );
        }
        s.push_str("    ] },\n");
    }
    s.push_str("];\n");
    s
}
