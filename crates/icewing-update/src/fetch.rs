//! Pobieranie z GitHuba: SHA `master` YASB i pliki `.coffee` spod konkretnego SHA.
//!
//! SHA najpierw z `info/refs` (git smart-HTTP, poza limitem API), API GitHuba tylko jako zapas
//! (60 zapytań na godzinę bez tokena, 304 też się liczy). Bez tokenów i bez danych gracza.

#[cfg(not(target_arch = "wasm32"))]
use icewing_data::yasb::{COMMON_FILE, EN_FILE};
use std::fmt;
#[cfg(not(target_arch = "wasm32"))]
use std::io::Read;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

/// Repozytorium YASB.
pub const YASB_REPO: &str = "raithos/xwing";
pub const YASB_BRANCH: &str = "master";
/// Folder plików kart w repo YASB.
pub const YASB_DIR: &str = "coffeescripts/content";
/// Odpowiedź `info/refs` (pkt-line, ok. 27 kB): czytane najwyżej tyle bajtów.
pub const MAX_REFS: u64 = 1024 * 1024;
/// Limit pliku `.coffee` (taki sam jak wejścia parsera YASB).
pub const MAX_FILE: u64 = icewing_data::yasb::MAX_INPUT as u64;
/// Limit odpowiedzi API z samym SHA.
#[cfg(not(target_arch = "wasm32"))]
const MAX_API: u64 = 1024;

pub const REFS_URL: &str = "https://github.com/raithos/xwing.git/info/refs?service=git-upload-pack";
pub const API_URL: &str = "https://api.github.com/repos/raithos/xwing/commits/master";
/// Adres plików: `<RAW_BASE>/<sha>/<YASB_DIR>/<plik>` (niezmienny dla danego SHA).
pub const RAW_BASE: &str = "https://raw.githubusercontent.com/raithos/xwing";
/// Ogólny `User-Agent`, bez danych gracza.
pub const USER_AGENT: &str = concat!("icewing/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// Brak połączenia, DNS, TLS, zerwanie.
    Network(String),
    /// Kod HTTP inny niż 2xx.
    Status(u16),
    Timeout,
    TooLarge(u64),
    /// Odpowiedź bez oczekiwanej treści albo nieprawidłowe żądanie.
    Invalid(String),
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FetchError::Network(e) => write!(f, "sieć: {e}"),
            FetchError::Status(c) => write!(f, "HTTP {c}"),
            FetchError::Timeout => write!(f, "przekroczony czas"),
            FetchError::TooLarge(n) => write!(f, "odpowiedź ponad limit {n} B"),
            FetchError::Invalid(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// Źródło YASB. Atrapa w testach, [`GithubFetcher`] w aplikacji.
pub trait Fetcher {
    /// SHA (40 znaków hex, małe litery) bieżącego `master`.
    fn head_sha(&self) -> Result<String, FetchError>;
    /// Plik `cards-common.coffee` albo `cards-en.coffee` spod `sha`.
    fn file(&self, sha: &str, name: &str) -> Result<Vec<u8>, FetchError>;
}

/// Szuka w odpowiedzi `info/refs` linii `<40 hex> refs/heads/master\n`. Odpowiedź jest binarna
/// (pkt-line, pierwsza linia z bajtem 0), więc wzorzec bajtowy, bez dekodowania całości.
pub fn find_master_sha(bytes: &[u8]) -> Option<String> {
    let pat = b" refs/heads/master\n";
    let mut from = 0;
    while let Some(i) = bytes[from..].windows(pat.len()).position(|w| w == pat) {
        let at = from + i;
        // Przed SHA stoi 4-znakowa długość pkt-line (też hex), więc granicy z lewej nie ma.
        if at >= 40 {
            let cand = &bytes[at - 40..at];
            if cand.iter().all(|b| b.is_ascii_hexdigit()) {
                let s = String::from_utf8_lossy(cand).to_ascii_lowercase();
                return Some(s);
            }
        }
        from = at + 1;
    }
    None
}

/// Adresy źródeł (zmiana tylko w testach, np. lokalny serwer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub refs_url: String,
    pub api_url: String,
    pub raw_base: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            refs_url: REFS_URL.into(),
            api_url: API_URL.into(),
            raw_base: RAW_BASE.into(),
        }
    }
}

/// Pobieranie z GitHuba (ureq). Czasy: połączenie 5 s, zapytanie o SHA 15 s, plik 30 s;
/// opcjonalnie wspólny limit na wszystkie zapytania ([`GithubFetcher::with_limit`]).
#[cfg(not(target_arch = "wasm32"))]
pub struct GithubFetcher {
    agent: ureq::Agent,
    endpoints: Endpoints,
    deadline: Option<Instant>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Default for GithubFetcher {
    fn default() -> Self {
        GithubFetcher::new()
    }
}

#[cfg(not(target_arch = "wasm32"))]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(not(target_arch = "wasm32"))]
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
#[cfg(not(target_arch = "wasm32"))]
const FILE_TIMEOUT: Duration = Duration::from_secs(30);

#[cfg(not(target_arch = "wasm32"))]
impl GithubFetcher {
    pub fn new() -> GithubFetcher {
        GithubFetcher::with_endpoints(Endpoints::default())
    }

    /// Wszystkie zapytania tego obiektu muszą się zmieścić w `total` od teraz (ścieżka gościa:
    /// ok. 10 s na oba pliki).
    pub fn with_limit(total: Duration) -> GithubFetcher {
        let mut f = GithubFetcher::new();
        f.deadline = Some(Instant::now() + total);
        f
    }

    pub fn with_endpoints(endpoints: Endpoints) -> GithubFetcher {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .user_agent(USER_AGENT)
            .build();
        GithubFetcher {
            agent: config.into(),
            endpoints,
            deadline: None,
        }
    }

    /// Ustawia wspólny limit czasu liczony od teraz.
    pub fn set_limit(&mut self, total: Option<Duration>) {
        self.deadline = total.map(|t| Instant::now() + t);
    }

    fn timeout(&self, base: Duration) -> Result<Duration, FetchError> {
        match self.deadline {
            None => Ok(base),
            Some(d) => {
                let left = d.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    Err(FetchError::Timeout)
                } else {
                    Ok(left.min(base))
                }
            }
        }
    }

    /// GET z limitem bajtów w trakcie czytania. `truncate`: zamiast błędu oddaj pierwsze
    /// `limit` bajtów (`info/refs`).
    fn get(
        &self,
        url: &str,
        accept: Option<&str>,
        timeout: Duration,
        limit: u64,
        truncate: bool,
    ) -> Result<Vec<u8>, FetchError> {
        let t = self.timeout(timeout)?;
        let mut req = self.agent.get(url);
        if let Some(a) = accept {
            req = req.header("Accept", a);
        }
        let mut resp = req
            .config()
            .timeout_global(Some(t))
            .build()
            .call()
            .map_err(map_err)?;
        if truncate {
            let mut out = Vec::new();
            resp.body_mut()
                .as_reader()
                .take(limit)
                .read_to_end(&mut out)
                .map_err(|e| FetchError::Network(e.to_string()))?;
            Ok(out)
        } else {
            resp.body_mut()
                .with_config()
                .limit(limit)
                .read_to_vec()
                .map_err(map_err)
        }
    }

    fn sha_from_refs(&self) -> Result<String, FetchError> {
        let body = self.get(
            &self.endpoints.refs_url,
            None,
            REQUEST_TIMEOUT,
            MAX_REFS,
            true,
        )?;
        find_master_sha(&body)
            .ok_or_else(|| FetchError::Invalid("info/refs: brak refs/heads/master".into()))
    }

    fn sha_from_api(&self) -> Result<String, FetchError> {
        let body = self.get(
            &self.endpoints.api_url,
            Some("application/vnd.github.sha"),
            REQUEST_TIMEOUT,
            MAX_API,
            false,
        )?;
        let s = String::from_utf8_lossy(&body).trim().to_ascii_lowercase();
        if crate::is_sha(&s) {
            Ok(s)
        } else {
            Err(FetchError::Invalid("API: odpowiedź bez SHA".into()))
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn map_err(e: ureq::Error) -> FetchError {
    match e {
        ureq::Error::StatusCode(c) => FetchError::Status(c),
        ureq::Error::Timeout(_) => FetchError::Timeout,
        ureq::Error::BodyExceedsLimit(n) => FetchError::TooLarge(n),
        other => FetchError::Network(other.to_string()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Fetcher for GithubFetcher {
    fn head_sha(&self) -> Result<String, FetchError> {
        match self.sha_from_refs() {
            Ok(s) => Ok(s),
            Err(refs_err) => self.sha_from_api().map_err(|api_err| {
                FetchError::Network(format!("info/refs: {refs_err}; API: {api_err}"))
            }),
        }
    }

    fn file(&self, sha: &str, name: &str) -> Result<Vec<u8>, FetchError> {
        if !crate::is_sha(sha) {
            return Err(FetchError::Invalid(format!("zły SHA '{sha}'")));
        }
        if name != COMMON_FILE && name != EN_FILE {
            return Err(FetchError::Invalid(format!("niedozwolony plik '{name}'")));
        }
        let url = format!("{}/{sha}/{YASB_DIR}/{name}", self.endpoints.raw_base);
        self.get(&url, None, FILE_TIMEOUT, MAX_FILE, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn master_sha_from_pkt_line() {
        let head = "1111111111111111111111111111111111111111";
        let master = "b25222836fb66b0196b91291a386811eff0484f0";
        let mut b = Vec::new();
        b.extend_from_slice(b"001e# service=git-upload-pack\n0000");
        b.extend_from_slice(format!("0155{head} HEAD\0multi_ack thin-pack side-band\n").as_bytes());
        b.extend_from_slice(format!("003f{head} refs/heads/gh-pages\n").as_bytes());
        b.extend_from_slice(format!("003f{master} refs/heads/master\n").as_bytes());
        b.extend_from_slice(b"0000");
        assert_eq!(find_master_sha(&b).as_deref(), Some(master));
        // Upper-case zamieniane na małe litery.
        let up = format!("003f{} refs/heads/master\n", master.to_uppercase());
        assert_eq!(find_master_sha(up.as_bytes()).as_deref(), Some(master));
        // Za krótki SHA, brak gałęzi, master tylko jako część innej nazwy.
        assert_eq!(find_master_sha(b"0030abc refs/heads/master\n"), None);
        assert_eq!(find_master_sha(&b[..b.len() - 50]), None);
        let other = format!("{master} refs/heads/master-old\n");
        assert_eq!(find_master_sha(other.as_bytes()), None);
    }
}
