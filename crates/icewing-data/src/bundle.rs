//! Paczka danych efektywnych jako jeden blok bajtów (eksport wersji, `icewing-cli data
//! export-bundle`). Kodowanie `postcard` struktury `{ format: u16, manifest, files }`.
//!
//! Dane z zewnątrz są niezaufane: `decode` sprawdza limit rozmiaru przed dekodowaniem,
//! białą listę nazw plików, powtórzenia i skrót plików względem oczekiwanego `data_hash`.

use crate::{
    ABILITIES_FILE, ABILITY_SPECS_FILE, CONDITIONS_FILE, DAMAGE_DECK_FILE, DataFiles,
    FACTIONS_FILE, Manifest, OBSTACLES_FILE, PILOTS_FILE, RULESETS_FILE, SHIPS_FILE, UPGRADES_FILE,
    YASB_ALIASES_FILE, data_hash_of_files,
};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Wersja formatu bloku.
pub const BUNDLE_FORMAT: u16 = 1;
/// Limit rozmiaru całego bloku (i sumy plików).
pub const MAX_BUNDLE: usize = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Wire {
    format: u16,
    manifest: Vec<u8>,
    files: Vec<(String, Vec<u8>)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BundleError {
    TooLarge(usize),
    Decode(String),
    Format(u16),
    /// Nazwa pliku spoza białej listy albo powtórzona.
    BadName(String),
    Manifest(String),
    HashMismatch {
        expected: String,
        actual: String,
    },
}

impl fmt::Display for BundleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BundleError::TooLarge(n) => write!(f, "paczka danych {n} B, limit {MAX_BUNDLE} B"),
            BundleError::Decode(e) => write!(f, "paczka danych: {e}"),
            BundleError::Format(v) => {
                write!(f, "paczka danych: format {v} (oczekiwany {BUNDLE_FORMAT})")
            }
            BundleError::BadName(n) => write!(f, "paczka danych: niedozwolony plik '{n}'"),
            BundleError::Manifest(e) => write!(f, "paczka danych: manifest: {e}"),
            BundleError::HashMismatch { expected, actual } => {
                write!(f, "paczka danych: skrót {actual} zamiast {expected}")
            }
        }
    }
}

impl std::error::Error for BundleError {}

/// Czy nazwa pliku może przyjść w paczce danych: pliki `data\` paczki i
/// `points/<[A-Za-z0-9_-]{1,32}>.json`.
pub fn allowed_name(name: &str) -> bool {
    const FIXED: &[&str] = &[
        SHIPS_FILE,
        PILOTS_FILE,
        UPGRADES_FILE,
        CONDITIONS_FILE,
        DAMAGE_DECK_FILE,
        FACTIONS_FILE,
        RULESETS_FILE,
        YASB_ALIASES_FILE,
        ABILITIES_FILE,
        ABILITY_SPECS_FILE,
        OBSTACLES_FILE,
    ];
    if FIXED.contains(&name) {
        return true;
    }
    name.strip_prefix("points/")
        .and_then(|r| r.strip_suffix(".json"))
        .is_some_and(|id| {
            (1..=32).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

/// Koduje manifest (bajty `manifest.json`) i pliki `data\`.
pub fn encode(manifest: &[u8], files: &DataFiles) -> Vec<u8> {
    let w = Wire {
        format: BUNDLE_FORMAT,
        manifest: manifest.to_vec(),
        files: files.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
    };
    postcard::to_allocvec(&w).expect("kodowanie postcard w pamięci")
}

/// Dekoduje blok i sprawdza go względem `expected_hash` (`data_hash` danych efektywnych).
/// Zwraca bajty manifestu i pliki.
pub fn decode(bytes: &[u8], expected_hash: &str) -> Result<(Vec<u8>, DataFiles), BundleError> {
    if bytes.len() > MAX_BUNDLE {
        return Err(BundleError::TooLarge(bytes.len()));
    }
    let w: Wire = postcard::from_bytes(bytes).map_err(|e| BundleError::Decode(e.to_string()))?;
    if w.format != BUNDLE_FORMAT {
        return Err(BundleError::Format(w.format));
    }
    let mut files = DataFiles::new();
    for (name, data) in w.files {
        if !allowed_name(&name) || files.contains_key(&name) {
            return Err(BundleError::BadName(name));
        }
        files.insert(name, data);
    }
    let actual = data_hash_of_files(&files);
    if actual != expected_hash {
        return Err(BundleError::HashMismatch {
            expected: expected_hash.to_string(),
            actual,
        });
    }
    let m: Manifest =
        serde_json::from_slice(&w.manifest).map_err(|e| BundleError::Manifest(e.to_string()))?;
    if m.data_hash != expected_hash {
        return Err(BundleError::Manifest(format!(
            "data_hash {} zamiast {expected_hash}",
            m.data_hash
        )));
    }
    Ok((w.manifest, files))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_on_whitelist() {
        assert!(allowed_name("pilots.json"));
        assert!(allowed_name("abilities.json"));
        assert!(allowed_name("points/XWA.json"));
        assert!(allowed_name("points/a_b-1.json"));
        assert!(!allowed_name("points/../x.json"));
        assert!(!allowed_name("points/.json"));
        assert!(!allowed_name("../pilots.json"));
        assert!(!allowed_name("media/x.png"));
        assert!(!allowed_name(&format!("points/{}.json", "a".repeat(33))));
    }
}
