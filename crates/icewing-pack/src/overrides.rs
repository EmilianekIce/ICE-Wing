//! Ręczne poprawki danych trzymane w repo: `crates\icewing-pack\overrides\overrides.json`
//! (wkompilowany w binarkę, więc build jest powtarzalny bez dodatkowych ścieżek).
//!
//! - `texts`: tekst karty odczytany z obrazu karty (gdy żadne źródło go nie ma), wpisywany do
//!   warstwy bazowej; rekord dostaje źródło `overrides`.
//! - `mod_keys`: klucz rekordu modu -> klucz w paczce (mod ma czasem inny klucz tej samej karty).
//! - `yasb_aliases`: klucz YASB -> klucz bazowy, gdy reguły dopasowania go nie znajdują.
//!
//! Każdy wpis ma uzasadnienie (`source` albo `why`), które trafia do raportu.

use crate::modsrc::ModDb;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Plik nadpisań z repo.
pub const BUILTIN: &str = include_str!("../overrides/overrides.json");

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overrides {
    /// Opis pliku (pomijany).
    #[serde(default)]
    #[allow(dead_code)]
    pub about: String,
    #[serde(default)]
    pub texts: Kinds<TextFix>,
    #[serde(default)]
    pub mod_keys: Kinds<Remap>,
    #[serde(default)]
    pub yasb_aliases: Kinds<Remap>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kinds<T> {
    #[serde(default = "BTreeMap::new")]
    pub pilots: BTreeMap<String, T>,
    #[serde(default = "BTreeMap::new")]
    pub upgrades: BTreeMap<String, T>,
}

impl<T> Default for Kinds<T> {
    fn default() -> Self {
        Kinds {
            pilots: BTreeMap::new(),
            upgrades: BTreeMap::new(),
        }
    }
}

/// Tekst karty (zapis jak w xwing-data2: ikony `[Force]`, `[Lock]`...). `text` to tekst
/// fabularny (kursywa na karcie), `ability` to zdolność.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextFix {
    #[serde(default)]
    pub ability: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    /// Skąd tekst (np. obraz karty w `media\`).
    pub source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remap {
    pub to: String,
    pub why: String,
}

pub fn parse(s: &str) -> Result<Overrides, String> {
    serde_json::from_str(s).map_err(|e| format!("overrides.json: {e}"))
}

pub fn builtin() -> Result<Overrides, String> {
    parse(BUILTIN)
}

/// Przenosi rekordy modu pod klucze z `mod_keys` (wszystkie przeniesienia naraz, więc można
/// zamienić klucze miejscami). Zwraca opisy do raportu.
pub fn remap_mod(m: &mut ModDb, ov: &Overrides) -> Result<Vec<String>, String> {
    fn apply<T>(
        db: &mut BTreeMap<String, T>,
        map: &BTreeMap<String, Remap>,
        set_key: impl Fn(&mut T, &str),
        file: &str,
        out: &mut Vec<String>,
    ) -> Result<(), String> {
        let mut moved = Vec::new();
        for (from, r) in map {
            if let Some(mut rec) = db.remove(from) {
                set_key(&mut rec, &r.to);
                moved.push((from, r, rec));
            }
        }
        for (from, r, rec) in moved {
            if db.contains_key(&r.to) {
                return Err(format!(
                    "overrides.json mod_keys: {file}: {from} -> {}: klucz docelowy zajęty",
                    r.to
                ));
            }
            db.insert(r.to.clone(), rec);
            out.push(format!("{file}: {from} -> {} ({})", r.to, r.why));
        }
        Ok(())
    }
    let mut out = Vec::new();
    let p = &ov.mod_keys.pilots;
    let u = &ov.mod_keys.upgrades;
    let sp = |r: &mut crate::modsrc::ModPilotRec, k: &str| r.xws = k.to_string();
    let su = |r: &mut crate::modsrc::ModUpgradeRec, k: &str| r.xws = k.to_string();
    apply(&mut m.pilots_amg, p, sp, "PilotDb", &mut out)?;
    apply(&mut m.pilots_xwa, p, sp, "XwaPilotDb", &mut out)?;
    apply(&mut m.pilots_legacy, p, sp, "LegacyPilotDb", &mut out)?;
    apply(&mut m.upgrades_amg, u, su, "UpgradeDb", &mut out)?;
    apply(&mut m.upgrades_xwa, u, su, "XwaUpgradeDb", &mut out)?;
    apply(&mut m.upgrades_legacy, u, su, "LegacyUpgradeDb", &mut out)?;
    Ok(out)
}

/// Źródło rekordu z tekstem z nadpisań.
pub const SOURCE: &str = "overrides";

/// Wpisuje teksty z `texts` do warstwy bazowej. Zwraca (opisy, brakujące klucze).
pub fn apply_texts(
    pilots: &mut [icewing_data::Pilot],
    upgrades: &mut [icewing_data::Upgrade],
    ov: &Overrides,
) -> (Vec<String>, Vec<String>) {
    let mut done = Vec::new();
    let mut missing = Vec::new();
    let mark = |s: &mut Vec<String>| {
        if !s.iter().any(|x| x == SOURCE) {
            s.push(SOURCE.to_string());
        }
    };
    for (k, t) in &ov.texts.pilots {
        match pilots.iter_mut().find(|p| p.xws == *k) {
            Some(p) => {
                if t.ability.is_some() {
                    p.ability = t.ability.clone();
                }
                if t.text.is_some() {
                    p.text = t.text.clone();
                }
                mark(&mut p.sources);
                done.push(format!("pilot {k} ({})", t.source));
            }
            None => missing.push(format!("pilot {k}")),
        }
    }
    for (k, t) in &ov.texts.upgrades {
        match upgrades.iter_mut().find(|u| u.xws == *k) {
            Some(u) => {
                if let Some(side) = u.sides.first_mut() {
                    if t.ability.is_some() {
                        side.ability = t.ability.clone();
                    }
                    if t.text.is_some() {
                        side.text = t.text.clone();
                    }
                }
                mark(&mut u.sources);
                done.push(format!("ulepszenie {k} ({})", t.source));
            }
            None => missing.push(format!("ulepszenie {k}")),
        }
    }
    (done, missing)
}
