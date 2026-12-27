//! Odczyt `eirikmun/xwing-points` tą samą drogą co `DataPad.lua` (l. 460-560):
//! `points-version.json` -> `<zestaw>.location` -> `current_revision` -> `files`.

use crate::report::Issues;
use icewing_data as d;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Deserialize)]
pub struct VersionEntry {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub source: String,
    pub location: String,
}

#[derive(Deserialize)]
struct Revisions {
    current_revision: Option<String>,
}

#[derive(Deserialize)]
struct Revision {
    #[serde(default)]
    effective_date: String,
    #[serde(default)]
    format: String,
    files: BTreeMap<String, String>,
}

/// Opis pilota z pliku punktów (zapas dla pilotów, których nie ma w xwing-data2).
#[derive(Clone, Default)]
pub struct PilotInfo {
    pub ship_name: String,
    pub name: String,
    pub subtitle: Option<String>,
    pub limited: Option<i32>,
    pub slots: Vec<String>,
    pub keywords: Vec<String>,
}

pub struct LoadedSet {
    pub set: d::PointsSet,
    pub description: String,
    pub source: String,
    /// Liczba wpisów pominiętych, bo koszt nie jest liczbą (jak w modzie).
    pub skipped: Vec<String>,
    /// Ulepszenia z kosztem zależnym od cechy statku (mod ich nie obsługuje, my tak).
    pub variable: Vec<String>,
    pub pilot_info: BTreeMap<String, PilotInfo>,
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn versions(root: &Path) -> Result<BTreeMap<String, VersionEntry>, String> {
    read(&root.join("points-version.json"))
}

fn yes_no(v: Option<&Value>) -> Option<bool> {
    match v? {
        Value::Bool(b) => Some(*b),
        Value::String(s) if s.eq_ignore_ascii_case("yes") => Some(true),
        Value::String(s) if s.eq_ignore_ascii_case("no") => Some(false),
        _ => None,
    }
}

fn formats(o: &serde_json::Map<String, Value>) -> d::Formats {
    d::Formats {
        standard: yes_no(o.get("standard")),
        extended: yes_no(o.get("extended")),
        wildspace: yes_no(o.get("wildspace")),
        epic: yes_no(o.get("epic")),
    }
}

fn int(v: Option<&Value>) -> Option<i32> {
    match v? {
        Value::Number(n) => n.as_i64().map(|i| i as i32),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// `normalizePointsValue` z modu: liczba albo `{value}`; do tego `{variable, values}`.
fn cost(v: Option<&Value>) -> Option<d::Cost> {
    match v? {
        Value::Object(o) if o.contains_key("variable") => {
            let variable = o.get("variable")?.as_str()?.to_string();
            let mut values = BTreeMap::new();
            for (k, val) in o.get("values")?.as_object()? {
                values.insert(k.clone(), int(Some(val))?);
            }
            Some(d::Cost::Variable { variable, values })
        }
        Value::Object(o) => int(o.get("value")).map(d::Cost::Fixed),
        other => int(Some(other)).map(d::Cost::Fixed),
    }
}

pub fn load_set(
    root: &Path,
    id: &str,
    entry: &VersionEntry,
    issues: &mut Issues,
) -> Result<LoadedSet, String> {
    let revs: Revisions = read(&root.join(&entry.location))?;
    let rev_path = revs
        .current_revision
        .ok_or_else(|| format!("{id}: brak current_revision"))?;
    let rev: Revision = read(&root.join(&rev_path))?;
    let revision = Path::new(&rev_path)
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut set = d::PointsSet {
        id: id.to_string(),
        revision,
        effective_date: rev.effective_date.trim().to_string(),
        format: rev.format.trim().to_string(),
        pilots: BTreeMap::new(),
        upgrades: BTreeMap::new(),
    };
    let mut skipped = Vec::new();
    let mut variable = Vec::new();
    let mut pilot_info = BTreeMap::new();
    for (file, path) in &rev.files {
        let json: Value = match read(&root.join(path)) {
            Ok(v) => v,
            Err(e) => {
                issues.error(e);
                continue;
            }
        };
        let Some(obj) = json.as_object() else {
            issues.error(format!("{path}: oczekiwany obiekt"));
            continue;
        };
        if file == "upgrades" {
            for (xws, u) in obj {
                let Some(uo) = u.as_object() else {
                    issues.error(format!("{path}:{xws}: oczekiwany obiekt"));
                    continue;
                };
                match cost(uo.get("cost")) {
                    Some(c) => {
                        if matches!(c, d::Cost::Variable { .. }) {
                            variable.push(xws.clone());
                        }
                        set.upgrades.insert(
                            xws.clone(),
                            d::UpgradePoints {
                                cost: c,
                                legal: formats(uo),
                                restricted: int(uo.get("restricted")),
                            },
                        );
                    }
                    None => skipped.push(format!(
                        "upgrade {xws} ({})",
                        uo.get("cost").map(|c| c.to_string()).unwrap_or_default()
                    )),
                }
            }
        } else {
            for (ship, pilots) in obj {
                let Some(po) = pilots.as_object() else {
                    issues.error(format!("{path}:{ship}: oczekiwany obiekt"));
                    continue;
                };
                for (xws, p) in po {
                    let Some(p) = p.as_object() else {
                        issues.error(format!("{path}:{xws}: oczekiwany obiekt"));
                        continue;
                    };
                    let Some(c) = int(p.get("cost"))
                        .or_else(|| int(p.get("cost").and_then(|c| c.get("value"))))
                    else {
                        skipped.push(format!("pilot {xws}"));
                        continue;
                    };
                    let standard_loadout =
                        p.get("standardLoadout")
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|x| x.as_str().map(str::to_string))
                                    .collect::<Vec<_>>()
                            });
                    let strs = |k: &str| -> Vec<String> {
                        p.get(k)
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|x| x.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default()
                    };
                    pilot_info.insert(
                        xws.clone(),
                        PilotInfo {
                            ship_name: ship.clone(),
                            name: p
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string(),
                            subtitle: p
                                .get("subtitle")
                                .and_then(|v| v.as_str())
                                .filter(|s| !s.is_empty())
                                .map(str::to_string),
                            limited: int(p.get("limited")),
                            slots: strs("slots"),
                            keywords: strs("keywords"),
                        },
                    );
                    let rec = d::PilotPoints {
                        cost: c,
                        loadout: int(p.get("loadout")),
                        standard_loadout,
                        legal: formats(p),
                        restricted: int(p.get("restricted")),
                    };
                    if let Some(old) = set.pilots.insert(xws.clone(), rec.clone())
                        && old != rec
                    {
                        issues.warn(format!(
                            "{id}: pilot {xws} występuje kilka razy z różnymi punktami"
                        ));
                    }
                }
            }
        }
    }
    Ok(LoadedSet {
        set,
        description: entry.description.clone(),
        source: entry.source.clone(),
        skipped,
        variable,
        pilot_info,
    })
}
