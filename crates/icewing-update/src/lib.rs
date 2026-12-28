//! icewing-update: magazyn wersji danych kart u gracza i aktualizator YASB (PLAN.md, krok 8b.3,
//! sekcja "Warstwy danych i YASB").
//!
//! - [`Store`]: folder magazynu (`%APPDATA%\ICE-Wing\data`, `--data-dir`, `ICEWING_DATA_DIR`)
//!   z `state.json`, pobranymi źródłami `yasb\<sha40>\` i danymi efektywnymi
//!   `versions\<data_hash>\`. [`Store::startup`] wybiera wersję aktywną bez sieci.
//! - [`check_now`]: sprawdzenie `master` YASB i ewentualnie nowa wersja (blokujące; aplikacja
//!   woła je w wątku tła przez [`spawn_check`]).
//! - [`fetch_exact`]: ścieżka gościa, dokładnie wersja hosta z YASB po SHA.
//!
//! Bez bevy, bez tokio. Dane z sieci są niezaufane: limity rozmiaru w trakcie czytania, parser
//! YASB bez wykonywania kodu, kontrola wersji przed przyjęciem.

#![forbid(unsafe_code)]

mod fetch;
#[cfg(not(target_arch = "wasm32"))]
pub mod release;
mod state;
mod store;
mod update;

#[cfg(not(target_arch = "wasm32"))]
pub use fetch::GithubFetcher;
pub use fetch::{
    API_URL, Endpoints, FetchError, Fetcher, MAX_FILE, MAX_REFS, RAW_BASE, REFS_URL, USER_AGENT,
    YASB_BRANCH, YASB_DIR, YASB_REPO, find_master_sha,
};
pub use state::{Counts, Origin, STATE_FILE, STATE_SCHEMA, State, VersionInfo};
pub use store::{Active, KEEP_RECENT, MIN_CHECK_INTERVAL, Store, StoreError};
pub use update::{UpdateOutcome, check_now, fetch_exact};
#[cfg(not(target_arch = "wasm32"))]
pub use update::{spawn_check, spawn_check_with, spawn_fetch_exact, spawn_fetch_exact_with};

use std::path::PathBuf;

/// Zmienna środowiska z folderem magazynu (po `--data-dir`, przed domyślnym).
pub const ENV_DATA_DIR: &str = "ICEWING_DATA_DIR";

/// Domyślny folder magazynu: `ICEWING_DATA_DIR`, inaczej `%APPDATA%\ICE-Wing\data`
/// (poza Windows `$XDG_DATA_HOME/ICE-Wing/data` albo `~/.local/share/ICE-Wing/data`).
pub fn default_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os(ENV_DATA_DIR).filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    let root = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }?;
    Some(root.join("ICE-Wing").join("data"))
}

/// 40 znaków hex małymi literami (SHA commita).
pub fn is_sha(s: &str) -> bool {
    is_lower_hex(s, 40)
}

/// 64 znaki hex małymi literami (`data_hash`, skrót treści).
pub fn is_hash(s: &str) -> bool {
    is_lower_hex(s, 64)
}

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Zapis hex na bajty (`None` przy złej długości albo znaku).
pub fn hex_to_bytes<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != 2 * N || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// Bajty jako hex małymi literami.
pub fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Czas uniksowy (sekundy) jako `RRRR-MM-DD GG:MM UTC`.
pub fn format_time(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Algorytm "civil_from_days" (H. Hinnant), kalendarz gregoriański.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        rem / 3600,
        (rem % 3600) / 60
    )
}

pub(crate) fn system_now() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    use std::time as clock;
    #[cfg(target_arch = "wasm32")]
    use web_time as clock;
    clock::SystemTime::now()
        .duration_since(clock::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_time() {
        assert!(is_sha(&"a".repeat(40)));
        assert!(!is_sha(&"A".repeat(40)));
        assert!(!is_hash(&"0".repeat(63)));
        let b: [u8; 2] = hex_to_bytes("0aff").unwrap();
        assert_eq!(b, [0x0a, 0xff]);
        assert_eq!(to_hex(&b), "0aff");
        assert!(hex_to_bytes::<2>("0g00").is_none());
        assert_eq!(format_time(0), "1970-01-01 00:00 UTC");
        // 2026-11-29 12:34:56 UTC
        assert_eq!(format_time(1_795_955_696), "2026-11-29 12:34 UTC");
    }
}
