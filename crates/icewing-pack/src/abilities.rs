//! Klikalne zdolności i manewry zamienne (krok 10c.4): `crates\icewing-pack\overrides\
//! abilities.json` (pisany ręcznie, wkompilowany w binarkę) -> `data\abilities.json`.
//!
//! Wpis karty, którego nie da się odczytać (zły kod manewru, nieznany żeton, nieznane pole)
//! albo którego karty nie ma w paczce, odpada z ostrzeżeniem w raporcie; reszta pliku zostaje.

use std::collections::BTreeMap;

use icewing_data as d;
use icewing_data::abilities::{self, Abilities, CardAbilities, SIDE_B_SUFFIX};
use serde::Deserialize;

/// Plik z repo.
pub const BUILTIN: &str = include_str!("../overrides/abilities.json");

/// Plik źródłowy: format `data\abilities.json` z opisem i listą kart nieprzepisanych.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// Opis pliku (pomijany).
    #[serde(default)]
    #[allow(dead_code)]
    pub about: String,
    #[serde(default)]
    pub pilots: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub upgrades: BTreeMap<String, serde_json::Value>,
    /// Karty z `docs\abilities-mod.md` bez tabeli: klucz -> powód (do raportu).
    #[serde(default)]
    pub not_ported: BTreeMap<String, String>,
}

pub fn parse(s: &str) -> Result<Source, String> {
    serde_json::from_str(s).map_err(|e| format!("abilities.json: {e}"))
}

pub fn builtin() -> Result<Source, String> {
    parse(BUILTIN)
}

/// Wynik dla paczki i raportu.
#[derive(Debug, Default)]
pub struct Built {
    pub file: Abilities,
    pub warnings: Vec<String>,
    /// Karty (strony) ze zdolnościami i z manewrami zamiennymi.
    pub with_abilities: Vec<String>,
    pub with_options: Vec<String>,
    /// `klucz: powód` kart z `docs\abilities-mod.md` bez tabeli.
    pub not_ported: Vec<String>,
    /// `klucz: uwaga` kart z ograniczeniem manewrów zamiennych (`options_note`).
    pub limits: Vec<String>,
}

/// Odczyt wpisu karty z kontrolą nieznanych pól (zapis odczytanego wpisu musi dać to samo).
fn card(v: &serde_json::Value) -> Result<CardAbilities, String> {
    let c: CardAbilities = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    let back = serde_json::to_value(&c).map_err(|e| e.to_string())?;
    if back != *v {
        return Err("nieznane pole albo wartość null".into());
    }
    Ok(c)
}

/// Wpisy dla kart obecnych w paczce (`pilots`, `upgrades`: warstwa bazowa); strona B tylko
/// dla ulepszeń dwustronnych.
pub fn build(src: &Source, pilots: &[d::Pilot], upgrades: &[d::Upgrade]) -> Built {
    let mut out = Built::default();
    let mut raw = Abilities::default();
    for (key, v) in &src.pilots {
        if !pilots.iter().any(|p| p.xws == *key) {
            out.warnings.push(format!(
                "abilities.json: pilota '{key}' nie ma w paczce, wpis pominięty"
            ));
            continue;
        }
        match card(v) {
            Ok(c) => {
                raw.pilots.insert(key.clone(), c);
            }
            Err(e) => out
                .warnings
                .push(format!("abilities.json: pilot '{key}' odrzucony: {e}")),
        }
    }
    for (key, v) in &src.upgrades {
        let (base, side_b) = match key.strip_suffix(SIDE_B_SUFFIX) {
            Some(b) => (b, true),
            None => (key.as_str(), false),
        };
        let Some(u) = upgrades.iter().find(|u| u.xws == base) else {
            out.warnings.push(format!(
                "abilities.json: ulepszenia '{base}' nie ma w paczce, wpis '{key}' pominięty"
            ));
            continue;
        };
        if side_b && u.sides.len() < 2 {
            out.warnings.push(format!(
                "abilities.json: '{base}' nie ma strony B, wpis '{key}' pominięty"
            ));
            continue;
        }
        match card(v) {
            Ok(c) => {
                raw.upgrades.insert(key.clone(), c);
            }
            Err(e) => out
                .warnings
                .push(format!("abilities.json: ulepszenie '{key}' odrzucone: {e}")),
        }
    }
    // Kody manewrów, żetony, momenty: ta sama kontrola co przy wczytaniu w aplikacji.
    let (file, warn) = abilities::cleaned(&raw);
    out.warnings.extend(warn);
    for (prefix, map) in [("pilot", &file.pilots), ("ulepszenie", &file.upgrades)] {
        for (k, c) in map {
            if !c.abilities.is_empty() {
                out.with_abilities.push(format!("{prefix} {k}"));
            }
            if !c.maneuver_options.is_empty() {
                out.with_options.push(format!("{prefix} {k}"));
            }
            if let Some(n) = &c.options_note {
                out.limits.push(format!("{prefix} {k}: {n}"));
            }
        }
    }
    out.not_ported = src
        .not_ported
        .iter()
        .map(|(k, why)| format!("{k}: {why}"))
        .collect();
    out.file = file;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_file_parses_without_rejected_entries() {
        // Klucze sprawdza build-data na prawdziwych danych; tu sama treść (kody, żetony, pola).
        let src = builtin().unwrap();
        let raw = Abilities {
            pilots: src
                .pilots
                .iter()
                .map(|(k, v)| (k.clone(), card(v).unwrap_or_else(|e| panic!("{k}: {e}"))))
                .collect(),
            upgrades: src
                .upgrades
                .iter()
                .map(|(k, v)| (k.clone(), card(v).unwrap_or_else(|e| panic!("{k}: {e}"))))
                .collect(),
        };
        let (clean, warn) = abilities::cleaned(&raw);
        assert!(warn.is_empty(), "{warn:?}");
        assert_eq!(clean, raw);
        assert!(!src.not_ported.is_empty());
    }

    #[test]
    fn unknown_field_rejects_the_entry() {
        let v =
            serde_json::json!({ "abilities": [ { "label": "x", "ops": [], "whne": "EndPhase" } ] });
        assert!(card(&v).is_err());
        let v = serde_json::json!({ "abilities": [ { "label": "x", "ops": [] } ] });
        assert!(card(&v).is_ok());
    }
}
