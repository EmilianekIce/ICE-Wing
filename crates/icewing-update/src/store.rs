//! Magazyn wersji danych u gracza (PLAN.md, "Magazyn u gracza").
//!
//! ```text
//! <dir>\state.json                     stan (zapis przez plik tymczasowy i zmianę nazwy)
//! <dir>\state.lock                     blokada odczyt-zmiana-zapis stanu (kilka instancji)
//! <dir>\yasb\<sha40>\cards-*.coffee    pobrane źródła
//! <dir>\versions\<data_hash>\          dane efektywne: manifest.json i data\...
//! ```
//!
//! Każda zmiana stanu to: blokada, świeży odczyt `state.json`, zmiana, zapis, zwolnienie.
//! Dzięki temu dwie instancje (aplikacja i wątek tła, dwa procesy) nie gubią sobie zmian.
//! Foldery wersji powstają obok jako `.tmp-...` i dostają nazwę docelową jednym `rename`;
//! gdy cel już istnieje, kopia tymczasowa jest kasowana.

use crate::state::{Counts, OVERLAY_REVISION, Origin, STATE_FILE, State, VersionInfo};
use crate::{hex_to_bytes, is_hash, is_sha, system_now};
use icewing_data::overlay::{self, OverlayReport, SanityLimits, YasbCounts};
use icewing_data::yasb::{self, COMMON_FILE, EN_FILE};
use icewing_data::{
    DataFiles, LoadError, Manifest, PackData, YasbInfo, bundle, data_hash_of_files,
    read_data_files, to_json_bytes,
};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Ile ostatnio używanych wersji zostaje przy sprzątaniu (poza aktywną i przypiętą).
pub const KEEP_RECENT: usize = 10;
/// Najkrótszy odstęp między sprawdzeniami `master` (s).
pub const MIN_CHECK_INTERVAL: u64 = 10 * 60;
/// Pliki tymczasowe starsze niż tyle sekund są sprzątane (młodsze może pisać inna instancja).
const STALE_TMP: u64 = 60 * 60;

const VERSIONS_DIR: &str = "versions";
const YASB_DIR: &str = "yasb";
const LOCK_FILE: &str = "state.lock";
const MANIFEST_FILE: &str = "manifest.json";
const TMP_PREFIX: &str = ".tmp-";

#[derive(Debug)]
pub enum StoreError {
    Io(String),
    Load(LoadError),
    Bundle(bundle::BundleError),
    /// Dane odrzucone przez parser, nakładkę albo kontrolę wersji.
    Rejected(String),
    /// Złe wejście (SHA, skrót, nazwa).
    Invalid(String),
    Fetch(crate::FetchError),
    HashMismatch {
        expected: String,
        actual: String,
    },
    NotFound(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Io(e) => write!(f, "magazyn: {e}"),
            StoreError::Load(e) => write!(f, "dane: {e}"),
            StoreError::Bundle(e) => write!(f, "{e}"),
            StoreError::Rejected(e) => write!(f, "wersja odrzucona: {e}"),
            StoreError::Invalid(e) => write!(f, "{e}"),
            StoreError::Fetch(e) => write!(f, "pobieranie: {e}"),
            StoreError::HashMismatch { expected, actual } => {
                write!(f, "skrót danych {actual} zamiast {expected}")
            }
            StoreError::NotFound(h) => write!(f, "brak wersji {h} w magazynie"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<LoadError> for StoreError {
    fn from(e: LoadError) -> Self {
        StoreError::Load(e)
    }
}

fn io_err(path: &Path, e: io::Error) -> StoreError {
    StoreError::Io(format!("{}: {e}", path.display()))
}

/// Dane aktywne po [`Store::startup`]. Skróty jako bajty (zera = brak), gotowe do `Hello`.
#[derive(Clone, Debug)]
pub struct Active {
    /// Dane efektywne; `None` = bez paczki (statki testowe).
    pub data: Option<PackData>,
    pub data_hash: [u8; 32],
    pub base_hash: [u8; 32],
    /// Zera = bez warstwy YASB.
    pub yasb_sha: [u8; 20],
    /// Wpis magazynu; `None`, gdy danych nie ma albo nie dało się ich zapisać.
    pub info: Option<VersionInfo>,
    /// Ostrzeżenia startu (do logu; start nigdy nie kończy się błędem).
    pub warnings: Vec<String>,
}

impl Active {
    fn none(warnings: Vec<String>) -> Active {
        Active {
            data: None,
            data_hash: [0; 32],
            base_hash: [0; 32],
            yasb_sha: [0; 20],
            info: None,
            warnings,
        }
    }

    fn new(data: PackData, info: Option<VersionInfo>, warnings: Vec<String>) -> Active {
        let m = &data.manifest;
        let data_hash = hex_to_bytes(&m.data_hash).unwrap_or([0; 32]);
        let base_hash = m
            .base_hash
            .as_deref()
            .and_then(hex_to_bytes)
            .unwrap_or(data_hash);
        let yasb_sha = m
            .yasb
            .as_ref()
            .and_then(|y| hex_to_bytes(&y.sha))
            .unwrap_or([0; 20]);
        Active {
            data: Some(data),
            data_hash,
            base_hash,
            yasb_sha,
            info,
            warnings,
        }
    }

    /// `data_hash` hex (64 zera = bez danych).
    pub fn data_hash_hex(&self) -> String {
        crate::to_hex(&self.data_hash)
    }
}

/// Wynik budowy wersji w pamięci.
pub(crate) struct Built {
    pub data: PackData,
    pub info: VersionInfo,
    pub report: OverlayReport,
}

/// Skrót warstwy bazowej paczki (ta sama reguła co w `overlay::apply`).
pub(crate) fn base_hash_of(base: &PackData) -> String {
    base.manifest
        .base_hash
        .clone()
        .unwrap_or_else(|| base.manifest.data_hash.clone())
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unikalna nazwa tymczasowa w procesie i między procesami.
fn tmp_name(what: &str) -> String {
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{TMP_PREFIX}{what}-{}-{n}", std::process::id())
}

/// Zmiana nazwy z kilkoma próbami (Windows: plik celu chwilowo otwarty przez inną instancję).
fn rename_retry(from: &Path, to: &Path) -> io::Result<()> {
    let mut last = None;
    for i in 0..20 {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => last = Some(e),
        }
        std::thread::sleep(std::time::Duration::from_millis(5 * (i + 1)));
    }
    Err(last.unwrap_or_else(|| io::Error::other("rename")))
}

/// Zapis pliku przez plik tymczasowy w tym samym folderze i zmianę nazwy.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!("{name}{}", tmp_name("f")));
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    let r = rename_retry(&tmp, path);
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Folder z plikami: tworzony jako tymczasowy i przenoszony pod `target`. `Ok(false)`, gdy
/// `target` już istniał (kopia tymczasowa skasowana).
fn write_dir_atomic(target: &Path, files: &[(String, &[u8])]) -> io::Result<bool> {
    let parent = target.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    if target.exists() {
        return Ok(false);
    }
    let tmp = parent.join(tmp_name("d"));
    let res = (|| {
        for (rel, bytes) in files {
            let p = tmp.join(rel);
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::write(&p, bytes)?;
        }
        Ok(())
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    match std::fs::rename(&tmp, target) {
        Ok(()) => Ok(true),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            if target.exists() { Ok(false) } else { Err(e) }
        }
    }
}

fn age_secs(path: &Path, now: u64) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| now.saturating_sub(d.as_secs()))
        .unwrap_or(u64::MAX)
}

/// Magazyn wersji danych. Jeden obiekt na wątek; wątek tła otwiera własny na tym samym folderze.
pub struct Store {
    dir: PathBuf,
    state: State,
    active: Option<String>,
    limits: SanityLimits,
    min_check_interval: u64,
    keep_recent: usize,
    now: Option<u64>,
}

impl Store {
    /// Otwiera (i tworzy) magazyn. Uszkodzony `state.json` to odbudowa listy z `versions\`.
    /// Foldery wersji spoza listy z poprawnym skrótem są dopisywane, z błędnym kasowane.
    pub fn open(dir: &Path) -> io::Result<Store> {
        std::fs::create_dir_all(dir.join(VERSIONS_DIR))?;
        std::fs::create_dir_all(dir.join(YASB_DIR))?;
        let mut s = Self::empty(dir);
        s.update_state(adopt_orphans)
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(s)
    }

    fn empty(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
            state: State::default(),
            active: None,
            limits: SanityLimits::default(),
            min_check_interval: MIN_CHECK_INTERVAL,
            keep_recent: KEEP_RECENT,
            now: None,
        }
    }

    /// Aktywna wersja z paczki tylko do odczytu. Przeglądarka korzysta z tego
    /// samego parsera i nakładki co klient natywny, bez kopii w profilu.
    pub fn from_bundle(pack: &Path) -> Result<Active, StoreError> {
        let base = PackData::load(pack)?;
        let Some(snapshot) = read_snapshot(pack, &base).map_err(StoreError::Rejected)? else {
            return Ok(Active::new(base, None, Vec::new()));
        };
        if let Some(yasb) = &base.manifest.yasb
            && yasb.content_hash != overlay::yasb_content_hash(&snapshot.common, &snapshot.en)
        {
            return Err(StoreError::Rejected(
                "YASB snapshot checksum mismatch".into(),
            ));
        }
        let built = Self::empty(pack).build(
            &base,
            &snapshot.sha,
            &snapshot.common,
            &snapshot.en,
            Origin::Bundled,
        )?;
        Ok(Active::new(built.data, Some(built.info), Vec::new()))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Odtwarza indeks identyfikatorów z linków YASB wyłącznie ze źródeł aktywnej
    /// wersji kart. Najpierw sprawdza magazyn gracza, potem migawkę w paczce.
    pub fn yasb_links(
        data: &PackData,
        store: Option<&Path>,
        pack: Option<&Path>,
    ) -> Result<yasb::links::LinkIndex, String> {
        const MISSING: &str =
            "The card sources for this version are unavailable. Paste your squad as XWS instead.";
        let Some(info) = data.manifest.yasb.as_ref().filter(|y| is_sha(&y.sha)) else {
            return Err(MISSING.into());
        };
        for root in [store, pack].into_iter().flatten() {
            let Ok(snapshot) = read_snapshot_sha(root, &info.sha) else {
                continue;
            };
            if overlay::yasb_content_hash(&snapshot.common, &snapshot.en) != info.content_hash {
                continue;
            }
            let (Ok(common), Ok(en)) = (
                std::str::from_utf8(&snapshot.common),
                std::str::from_utf8(&snapshot.en),
            ) else {
                continue;
            };
            return yasb::links::LinkIndex::from_sources(common, en)
                .map_err(|_| MISSING.to_owned());
        }
        Err(MISSING.into())
    }

    /// Progi kontroli wersji z GitHuba (domyślnie [`SanityLimits::default`]); zmiana w testach.
    pub fn set_limits(&mut self, limits: SanityLimits) {
        self.limits = limits;
    }

    pub fn limits(&self) -> &SanityLimits {
        &self.limits
    }

    /// Odstęp między sprawdzeniami `master` w sekundach (domyślnie 600).
    pub fn set_min_check_interval(&mut self, secs: u64) {
        self.min_check_interval = secs;
    }

    pub fn min_check_interval(&self) -> u64 {
        self.min_check_interval
    }

    /// Stały czas zamiast zegara systemowego (testy).
    pub fn set_now(&mut self, now: Option<u64>) {
        self.now = now;
    }

    pub fn now(&self) -> u64 {
        self.now.unwrap_or_else(system_now)
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Wersje w magazynie, po (`created`, `data_hash`).
    pub fn versions(&self) -> &[VersionInfo] {
        &self.state.versions
    }

    pub fn version(&self, data_hash: &str) -> Option<&VersionInfo> {
        self.state.version(data_hash)
    }

    /// Wersja po pełnym skrócie albo jednoznacznym początku (co najmniej 6 znaków).
    pub fn resolve(&self, prefix: &str) -> Option<&VersionInfo> {
        let p = prefix.to_ascii_lowercase();
        if p.len() < 6 {
            return None;
        }
        let mut it = self
            .state
            .versions
            .iter()
            .filter(|v| v.data_hash.starts_with(&p));
        let first = it.next()?;
        it.next().is_none().then_some(first)
    }

    /// `data_hash` wersji aktywnej tej instancji (po `startup` albo `activate`).
    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// Ponowny odczyt `state.json` (zmiany innej instancji, np. wątku tła).
    pub fn refresh(&mut self) {
        self.state = self.read_state();
    }

    fn versions_dir(&self) -> PathBuf {
        self.dir.join(VERSIONS_DIR)
    }

    fn version_dir(&self, data_hash: &str) -> PathBuf {
        self.versions_dir().join(data_hash)
    }

    fn read_state(&self) -> State {
        read_state_file(&self.dir).unwrap_or_else(|| rebuild_state(&self.dir))
    }

    /// Blokada, świeży stan z dysku, zmiana, zapis. `f` dostaje też folder magazynu.
    pub(crate) fn update_state<R>(
        &mut self,
        f: impl FnOnce(&mut State, &Path) -> R,
    ) -> Result<R, StoreError> {
        let lock_path = self.dir.join(LOCK_FILE);
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
            .map_err(|e| io_err(&lock_path, e))?;
        lock.lock().map_err(|e| io_err(&lock_path, e))?;
        let mut st = self.read_state();
        let r = f(&mut st, &self.dir);
        // Wpisy bez folderu (skasowane przez inną instancję) wypadają.
        let vdir = self.versions_dir();
        st.versions.retain(|v| vdir.join(&v.data_hash).is_dir());
        st.normalize();
        let path = self.dir.join(STATE_FILE);
        let res = write_atomic(&path, &to_json_bytes(&st)).map_err(|e| io_err(&path, e));
        #[cfg(not(target_arch = "wasm32"))]
        drop(lock);
        self.state = st;
        res.map(|()| r)
    }

    /// Dane wersji z magazynu (pełna kontrola skrótu plików i zgodności z nazwą folderu).
    pub fn load(&self, data_hash: &str) -> Result<PackData, LoadError> {
        if !is_hash(data_hash) {
            return Err(LoadError::Invalid(format!(
                "zły skrót wersji '{data_hash}'"
            )));
        }
        let data = PackData::load(&self.version_dir(data_hash))?;
        if data.manifest.data_hash != data_hash {
            return Err(LoadError::HashMismatch {
                manifest: data.manifest.data_hash.clone(),
                actual: data_hash.to_string(),
            });
        }
        Ok(data)
    }

    /// Usuwa uszkodzoną wersję (folder i wpis).
    fn discard(&mut self, data_hash: &str) {
        if !is_hash(data_hash) {
            return;
        }
        let dir = self.version_dir(data_hash);
        let _ = self.update_state(|st, _| {
            let _ = std::fs::remove_dir_all(&dir);
            st.versions.retain(|v| v.data_hash != data_hash);
        });
    }

    /// Ustawia wersję aktywną tej instancji (np. po `NewVersion` albo na czas sesji z danymi
    /// hosta), odnotowuje użycie i zwraca jej dane.
    pub fn activate(&mut self, data_hash: &str) -> Result<Active, StoreError> {
        let data = self.load(data_hash)?;
        self.active = Some(data_hash.to_string());
        let _ = self.touch(data_hash);
        let info = self.version(data_hash).cloned();
        Ok(Active::new(data, info, Vec::new()))
    }

    /// Punkt 1 "Aktualizacji przy starcie", bez sieci: wersja przypięta, inaczej wersja
    /// o bazie bieżącej paczki (najpierw ta o treści `head_content`, potem najnowsza),
    /// inaczej `overlay(baza, pack\yasb\<sha>\)` zapisana jako `bundled`, inaczej sama baza.
    /// Wersje pochodzenia `host` nie są wybierane same. Potem sprzątanie. Nie kończy się
    /// błędem: problemy trafiają do `Active::warnings`.
    pub fn startup(&mut self, pack: Option<&Path>) -> Active {
        self.refresh();
        let mut warnings = Vec::new();
        let active = self.pick_active(pack, &mut warnings);
        if let Some(info) = &active.info {
            self.active = Some(info.data_hash.clone());
            if let Err(e) = self.touch(&info.data_hash) {
                warnings.push(e.to_string());
            }
        }
        if let Err(e) = self.cleanup() {
            warnings.push(format!("sprzątanie: {e}"));
        }
        Active {
            warnings: [active.warnings, warnings].concat(),
            info: active
                .info
                .and_then(|i| self.version(&i.data_hash).cloned().or(Some(i))),
            ..active
        }
    }

    fn pick_active(&mut self, pack: Option<&Path>, warnings: &mut Vec<String>) -> Active {
        if let Some(p) = self.state.pinned.clone() {
            match self.load(&p) {
                Ok(d) => {
                    let info = self.version(&p).cloned();
                    return Active::new(d, info, Vec::new());
                }
                Err(e) => {
                    warnings.push(format!("wersja przypięta {p} niedostępna: {e}"));
                    self.discard_if_broken(&p, &e);
                }
            }
        }
        let Some(pack) = pack else {
            return Active::none(std::mem::take(warnings));
        };
        let base = match PackData::load(pack) {
            Ok(b) => b,
            Err(e) => {
                warnings.push(format!("paczka {}: {e}", pack.display()));
                return Active::none(std::mem::take(warnings));
            }
        };
        let bh = base_hash_of(&base);

        // Wersje tej bazy z warstwą YASB: najpierw treść `head_content`, potem najnowsze.
        let head = self.state.head_content.clone();
        let mut cands: Vec<VersionInfo> = self
            .state
            .versions
            .iter()
            .filter(|v| v.base_hash == bh && v.origin != Origin::Host && v.yasb_sha.is_some())
            .cloned()
            .collect();
        cands.sort_by_key(|v| {
            std::cmp::Reverse((
                head.is_some() && v.yasb_content_hash == head,
                v.overlay_revision == OVERLAY_REVISION,
                v.created,
                v.data_hash.clone(),
            ))
        });
        for c in cands {
            match self.load(&c.data_hash) {
                Ok(d) => {
                    if c.overlay_revision != OVERLAY_REVISION {
                        // Przypięte wersje i wersje z zapisów czytamy bez przeliczania.
                        // Automatyczny wybór po zmianie parsera odświeżamy też offline.
                        match self.rebuild_cached(&base, pack, &c) {
                            Ok(b) => return self.save_built(b, None, warnings),
                            Err(e) => warnings.push(format!(
                                "nie udało się przeliczyć nakładki {} ({e}), zostają dotychczasowe dane", c.data_hash
                            )),
                        }
                    }
                    return Active::new(d, Some(c), Vec::new());
                }
                Err(e) => {
                    warnings.push(format!("wersja {} uszkodzona: {e}", c.data_hash));
                    self.discard_if_broken(&c.data_hash, &e);
                }
            }
        }

        // Migawka YASB z paczki.
        match read_snapshot(pack, &base) {
            Ok(Some(snap)) => {
                if let Some(y) = &base.manifest.yasb
                    && y.content_hash != overlay::yasb_content_hash(&snap.common, &snap.en)
                {
                    warnings.push(format!(
                        "pack/yasb/{}: treść inna niż content_hash w manifeście",
                        snap.sha
                    ));
                }
                match self.build(&base, &snap.sha, &snap.common, &snap.en, Origin::Bundled) {
                    Ok(b) => {
                        if let Some(eff) = base
                            .manifest
                            .yasb
                            .as_ref()
                            .and_then(|y| y.effective_hash.as_ref())
                            && *eff != b.info.data_hash
                        {
                            warnings.push(format!(
                                "dane efektywne {} różne od yasb.effective_hash {eff} z paczki \
                                 (inna wersja kodu nakładki)",
                                b.info.data_hash
                            ));
                        }
                        return self.save_built(b, None, warnings);
                    }
                    Err(e) => warnings.push(format!("migawka YASB z paczki: {e}")),
                }
            }
            Ok(None) => {}
            Err(e) => warnings.push(format!("migawka YASB z paczki: {e}")),
        }

        // Sama baza: pliki bajt w bajt, `data_hash` = `base_hash`.
        let files = match read_data_files(&pack.join("data")) {
            Ok(f) => f,
            Err(e) => {
                warnings.push(e.to_string());
                return Active::new(base, None, std::mem::take(warnings));
            }
        };
        let mut data = base;
        data.manifest.base_hash = Some(bh.clone());
        data.manifest.yasb = None;
        let now = self.now();
        let info = VersionInfo {
            data_hash: data.manifest.data_hash.clone(),
            base_hash: bh,
            overlay_revision: OVERLAY_REVISION,
            yasb_sha: None,
            yasb_content_hash: None,
            xwa_version: None,
            origin: Origin::Bundled,
            created: now,
            last_used: now,
            yasb_counts: None,
        };
        let built = Built {
            data,
            info,
            report: OverlayReport::default(),
        };
        self.save_built(built, Some(files), warnings)
    }

    fn rebuild_cached(
        &self,
        base: &PackData,
        pack: &Path,
        cached: &VersionInfo,
    ) -> Result<Built, String> {
        let sha = cached
            .yasb_sha
            .as_deref()
            .filter(|s| is_sha(s))
            .ok_or("błędny SHA YASB")?;
        // Po odbudowie uszkodzonego indeksu pochodzenie migawki może być nieznane.
        let snap = read_snapshot_sha(&self.dir, sha).or_else(|_| read_snapshot_sha(pack, sha))?;
        let content = overlay::yasb_content_hash(&snap.common, &snap.en);
        if cached.yasb_content_hash.as_ref() != Some(&content) {
            return Err("zmieniona treść lokalnej migawki YASB".into());
        }
        self.build(base, sha, &snap.common, &snap.en, cached.origin)
            .map_err(|e| e.to_string())
    }

    fn save_built(
        &mut self,
        b: Built,
        raw: Option<DataFiles>,
        warnings: &mut Vec<String>,
    ) -> Active {
        match self.write_version(&b.data, raw.as_ref(), b.info.clone()) {
            Ok(info) => Active::new(b.data, Some(info), std::mem::take(warnings)),
            Err(e) => {
                warnings.push(format!("zapis wersji: {e}"));
                Active::new(b.data, None, std::mem::take(warnings))
            }
        }
    }

    fn discard_if_broken(&mut self, data_hash: &str, e: &LoadError) {
        let broken = match e {
            LoadError::Io(_, io) => io.kind() == io::ErrorKind::NotFound,
            LoadError::Json(..)
            | LoadError::Format(_)
            | LoadError::HashMismatch { .. }
            | LoadError::Invalid(_) => true,
        };
        if broken {
            self.discard(data_hash);
        }
    }

    /// Ostatnio przyjęte liczby YASB (próg 90%): najnowsza wersja własna z liczbami.
    pub(crate) fn previous_counts(&self) -> Option<YasbCounts> {
        self.state
            .versions
            .iter()
            .filter(|v| v.origin != Origin::Host)
            .filter_map(|v| v.yasb_counts.map(|c| (v.created, c)))
            .max_by_key(|(t, _)| *t)
            .map(|(_, c)| c.into())
    }

    /// Parser, nakładka, kontrola; bez zapisu. Kontrola progów: `github` pełna (z poprzednią
    /// wersją), `host` tylko progi bezwzględne, `bundled` bez progów (paczka jest zaufana).
    pub(crate) fn build(
        &self,
        base: &PackData,
        sha: &str,
        common: &[u8],
        en: &[u8],
        origin: Origin,
    ) -> Result<Built, StoreError> {
        if !is_sha(sha) {
            return Err(StoreError::Invalid(format!("zły SHA YASB '{sha}'")));
        }
        for (name, b) in [(COMMON_FILE, common), (EN_FILE, en)] {
            if b.len() > yasb::MAX_INPUT {
                return Err(StoreError::Rejected(format!(
                    "{name}: {} B, limit {} B",
                    b.len(),
                    yasb::MAX_INPUT
                )));
            }
        }
        let c = std::str::from_utf8(common)
            .map_err(|e| StoreError::Rejected(format!("{COMMON_FILE}: {e}")))?;
        let e =
            std::str::from_utf8(en).map_err(|e| StoreError::Rejected(format!("{EN_FILE}: {e}")))?;
        let cards = yasb::parse(c, e).map_err(StoreError::Rejected)?;
        let (mut data, report) = overlay::apply(base, &cards);
        let limits = &self.limits;
        let check = match origin {
            Origin::Github => {
                overlay::sanity_with(&report, self.previous_counts().as_ref(), limits)
            }
            Origin::Host => overlay::sanity_with(&report, None, limits),
            Origin::Bundled => match &report.failed {
                Some(f) => Err(format!("nakładka nieudana: {f}")),
                None => Ok(()),
            },
        };
        check.map_err(StoreError::Rejected)?;
        data.validate()
            .map_err(|e| StoreError::Rejected(e.to_string()))?;
        let content = overlay::yasb_content_hash(common, en);
        let xwa = yasb::xwa_version(e);
        data.manifest.yasb = Some(YasbInfo {
            sha: sha.to_string(),
            content_hash: content.clone(),
            xwa_version: xwa.clone(),
            effective_hash: Some(data.manifest.data_hash.clone()),
        });
        let now = self.now();
        let info = VersionInfo {
            data_hash: data.manifest.data_hash.clone(),
            base_hash: base_hash_of(base),
            overlay_revision: OVERLAY_REVISION,
            yasb_sha: Some(sha.to_string()),
            yasb_content_hash: Some(content),
            xwa_version: xwa,
            origin,
            created: now,
            last_used: now,
            yasb_counts: Some(Counts::from(report.yasb_counts)),
        };
        Ok(Built { data, info, report })
    }

    /// Parser, nakładka, kontrola i zapis wersji (z plikami źródłowymi w `yasb\<sha>\`).
    pub fn build_from_yasb(
        &mut self,
        base: &PackData,
        sha: &str,
        common: &[u8],
        en: &[u8],
        origin: Origin,
    ) -> Result<(VersionInfo, OverlayReport), StoreError> {
        let b = self.build(base, sha, common, en, origin)?;
        let info = self.write_version(&b.data, None, b.info)?;
        if origin != Origin::Bundled {
            self.write_sources(sha, common, en)?;
        }
        Ok((info, b.report))
    }

    pub(crate) fn write_sources(
        &mut self,
        sha: &str,
        common: &[u8],
        en: &[u8],
    ) -> Result<(), StoreError> {
        let dir = self.dir.join(YASB_DIR).join(sha);
        write_dir_atomic(
            &dir,
            &[(COMMON_FILE.to_string(), common), (EN_FILE.to_string(), en)],
        )
        .map(|_| ())
        .map_err(|e| io_err(&dir, e))
    }

    /// Zapis danych wersji (jeśli folderu jeszcze nie ma) i wpis w stanie. `raw`: gotowe pliki
    /// `data\` (sama baza, blok od hosta), inaczej `PackData::to_files`.
    pub(crate) fn write_version(
        &mut self,
        data: &PackData,
        raw: Option<&DataFiles>,
        info: VersionInfo,
    ) -> Result<VersionInfo, StoreError> {
        let owned;
        let files = match raw {
            Some(f) => f,
            None => {
                owned = data.to_files();
                &owned
            }
        };
        let hash = data_hash_of_files(files);
        if hash != info.data_hash || hash != data.manifest.data_hash {
            return Err(StoreError::HashMismatch {
                expected: info.data_hash.clone(),
                actual: hash,
            });
        }
        let target = self.version_dir(&hash);
        let manifest = to_json_bytes(&data.manifest);
        let mut list: Vec<(String, &[u8])> = vec![(MANIFEST_FILE.to_string(), &manifest)];
        list.extend(
            files
                .iter()
                .map(|(k, v)| (format!("data/{k}"), v.as_slice())),
        );
        for attempt in 0..2 {
            let created = write_dir_atomic(&target, &list).map_err(|e| io_err(&target, e))?;
            if created || self.load(&hash).is_ok() {
                break;
            }
            // Istniejący folder pod tą nazwą jest uszkodzony: kasujemy i próbujemy raz jeszcze.
            if attempt == 0 {
                let _ = std::fs::remove_dir_all(&target);
            } else {
                return Err(StoreError::Io(format!(
                    "{}: nie da się zapisać wersji",
                    target.display()
                )));
            }
        }
        self.update_state(|st, _| st.upsert(info))
    }

    /// Przyjmuje blok danych (`bundle::encode`) jako wersję pochodzenia `host`.
    pub fn install_bundle(
        &mut self,
        bytes: &[u8],
        expected_hash: &str,
    ) -> Result<VersionInfo, StoreError> {
        if !is_hash(expected_hash) {
            return Err(StoreError::Invalid(format!("zły skrót '{expected_hash}'")));
        }
        let (mbytes, files) = bundle::decode(bytes, expected_hash).map_err(StoreError::Bundle)?;
        let manifest: Manifest = serde_json::from_slice(&mbytes)
            .map_err(|e| StoreError::Bundle(bundle::BundleError::Manifest(e.to_string())))?;
        let data = PackData::from_files(manifest, &files)?;
        let m = &data.manifest;
        let yasb = m.yasb.as_ref().filter(|y| is_sha(&y.sha));
        let now = self.now();
        let info = VersionInfo {
            data_hash: m.data_hash.clone(),
            overlay_revision: 0,
            base_hash: m
                .base_hash
                .clone()
                .filter(|h| is_hash(h))
                .unwrap_or_else(|| m.data_hash.clone()),
            yasb_sha: yasb.map(|y| y.sha.clone()),
            yasb_content_hash: yasb.map(|y| y.content_hash.clone()).filter(|h| is_hash(h)),
            xwa_version: yasb.and_then(|y| y.xwa_version.clone()),
            origin: Origin::Host,
            created: now,
            last_used: now,
            yasb_counts: None,
        };
        self.write_version(&data, Some(&files), info)
    }

    /// Blok danych wersji (dla hosta / eksportu).
    pub fn bundle(&self, data_hash: &str) -> io::Result<Vec<u8>> {
        if !is_hash(data_hash) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("zły skrót '{data_hash}'"),
            ));
        }
        let dir = self.version_dir(data_hash);
        let manifest = std::fs::read(dir.join(MANIFEST_FILE))?;
        let files =
            read_data_files(&dir.join("data")).map_err(|e| io::Error::other(e.to_string()))?;
        let actual = data_hash_of_files(&files);
        if actual != data_hash {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("wersja {data_hash}: pliki mają skrót {actual}"),
            ));
        }
        Ok(bundle::encode(&manifest, &files))
    }

    /// Przypina wersję (`None` odpina).
    pub fn pin(&mut self, data_hash: Option<&str>) -> Result<(), StoreError> {
        if let Some(h) = data_hash
            && self.version(h).is_none()
        {
            self.refresh();
            if self.version(h).is_none() {
                return Err(StoreError::NotFound(h.to_string()));
            }
        }
        let p = data_hash.map(str::to_string);
        self.update_state(|st, _| st.pinned = p)
    }

    /// Odnotowuje użycie wersji (`last_used`).
    pub fn touch(&mut self, data_hash: &str) -> Result<(), StoreError> {
        let now = self.now();
        self.update_state(|st, _| {
            if let Some(v) = st.versions.iter_mut().find(|v| v.data_hash == data_hash) {
                v.last_used = v.last_used.max(now);
            }
        })
    }

    /// Sprzątanie: zostaje wersja aktywna, przypięta i [`KEEP_RECENT`] ostatnio używanych;
    /// `yasb\` tylko dla zachowanych wersji; stare pliki tymczasowe. Zwraca liczbę usuniętych
    /// wersji.
    pub fn cleanup(&mut self) -> Result<usize, StoreError> {
        let active = self.active.clone();
        let keep_n = self.keep_recent;
        let now = self.now();
        self.update_state(|st, dir| {
            let mut order: Vec<&VersionInfo> = st.versions.iter().collect();
            order.sort_by(|a, b| {
                (b.last_used, b.created, &b.data_hash).cmp(&(a.last_used, a.created, &a.data_hash))
            });
            let mut keep: std::collections::BTreeSet<String> = order
                .iter()
                .take(keep_n)
                .map(|v| v.data_hash.clone())
                .collect();
            keep.extend(active.clone());
            keep.extend(st.pinned.clone());
            let vdir = dir.join(VERSIONS_DIR);
            let ydir = dir.join(YASB_DIR);
            let (kept, removed): (Vec<VersionInfo>, Vec<VersionInfo>) =
                std::mem::take(&mut st.versions)
                    .into_iter()
                    .partition(|v| keep.contains(&v.data_hash));
            st.versions = kept;
            let shas: std::collections::BTreeSet<String> = st
                .versions
                .iter()
                .filter_map(|v| v.yasb_sha.clone())
                .collect();
            for v in &removed {
                let _ = std::fs::remove_dir_all(vdir.join(&v.data_hash));
                if let Some(s) = &v.yasb_sha
                    && !shas.contains(s)
                {
                    let _ = std::fs::remove_dir_all(ydir.join(s));
                }
            }
            // Foldery bez wpisu: tylko stare (świeży może właśnie zapisywać inna instancja).
            clean_dir(&ydir, now, |name| shas.contains(name));
            clean_dir(&vdir, now, |name| {
                st.versions.iter().any(|v| v.data_hash == name)
            });
            clean_tmp_files(dir, now);
            removed.len()
        })
    }
}

/// W folderze `dir` kasuje stare (ponad godzinę) wpisy tymczasowe i foldery o nazwie SHA albo
/// skrótu, których `keep` nie zachowuje. Foldery o innych nazwach zostają (nie nasze).
fn clean_dir(dir: &Path, now: u64, keep: impl Fn(&str) -> bool) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let path = e.path();
        let ours =
            name.starts_with(TMP_PREFIX) || ((is_sha(&name) || is_hash(&name)) && !keep(&name));
        if ours && age_secs(&path, now) > STALE_TMP {
            let _ = std::fs::remove_dir_all(&path);
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Stare pliki `state.json.tmp-...` po przerwanym zapisie.
fn clean_tmp_files(dir: &Path, now: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let prefix = format!("{STATE_FILE}{TMP_PREFIX}");
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && age_secs(&e.path(), now) > STALE_TMP {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// `state.json`; `None`, gdy brak, uszkodzony albo w innym schemacie.
fn read_state_file(dir: &Path) -> Option<State> {
    let path = dir.join(STATE_FILE);
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Some(State::default()),
        Err(_) => return None,
    };
    let st: State = serde_json::from_slice(&bytes).ok()?;
    (st.schema == crate::STATE_SCHEMA).then_some(st)
}

/// Stan odbudowany z folderów `versions\` (uszkodzony `state.json`).
fn rebuild_state(dir: &Path) -> State {
    let mut st = State::default();
    adopt_orphans(&mut st, dir);
    st
}

/// Dopisuje do stanu foldery wersji, których w nim nie ma; folder ze skrótem innym niż nazwa
/// jest kasowany. Pochodzenie odbudowanej wersji: `github` z warstwą YASB, inaczej `bundled`.
fn adopt_orphans(st: &mut State, dir: &Path) {
    let vdir = dir.join(VERSIONS_DIR);
    let Ok(rd) = std::fs::read_dir(&vdir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !is_hash(&name) || st.version(&name).is_some() {
            continue;
        }
        let path = e.path();
        match version_info_from_dir(&path, &name) {
            Some(info) => st.versions.push(info),
            // Folder pod nazwą docelową powstaje jednym `rename`, więc jest kompletny:
            // skrót inny niż nazwa (albo nieczytelne dane) to uszkodzenie.
            None => {
                let _ = std::fs::remove_dir_all(&path);
            }
        }
    }
}

fn version_info_from_dir(path: &Path, name: &str) -> Option<VersionInfo> {
    let data = PackData::load(path).ok()?;
    let m = &data.manifest;
    if m.data_hash != name {
        return None;
    }
    let created = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let yasb = m.yasb.as_ref().filter(|y| is_sha(&y.sha));
    Some(VersionInfo {
        data_hash: m.data_hash.clone(),
        overlay_revision: 0,
        base_hash: m.base_hash.clone().unwrap_or_else(|| m.data_hash.clone()),
        yasb_sha: yasb.map(|y| y.sha.clone()),
        yasb_content_hash: yasb.map(|y| y.content_hash.clone()),
        xwa_version: yasb.and_then(|y| y.xwa_version.clone()),
        origin: if yasb.is_some() {
            Origin::Github
        } else {
            Origin::Bundled
        },
        created,
        last_used: created,
        yasb_counts: None,
    })
}

/// Migawka YASB z paczki: `pack\yasb\<sha>\`.
pub(crate) struct Snapshot {
    pub sha: String,
    pub common: Vec<u8>,
    pub en: Vec<u8>,
}

/// SHA z `manifest.yasb.sha`, a bez niego jedyny folder `pack\yasb\<sha40>\`. `Ok(None)`, gdy
/// paczka nie ma migawki.
pub(crate) fn read_snapshot(pack: &Path, base: &PackData) -> Result<Option<Snapshot>, String> {
    let ydir = pack.join(YASB_DIR);
    let sha = match &base.manifest.yasb {
        Some(y) => {
            if !is_sha(&y.sha) {
                return Err(format!("manifest.yasb.sha '{}' nie jest SHA", y.sha));
            }
            y.sha.clone()
        }
        None => {
            let Ok(rd) = std::fs::read_dir(&ydir) else {
                return Ok(None);
            };
            let shas: Vec<String> = rd
                .flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| is_sha(n))
                .collect();
            match shas.as_slice() {
                [one] => one.clone(),
                [] => return Ok(None),
                _ => return Err("kilka migawek w pack/yasb bez manifest.yasb".into()),
            }
        }
    };
    read_snapshot_sha(pack, &sha).map(Some)
}

fn read_snapshot_sha(root: &Path, sha: &str) -> Result<Snapshot, String> {
    let dir = root.join(YASB_DIR).join(sha);
    let read = |name: &str| -> Result<Vec<u8>, String> {
        let p = dir.join(name);
        #[cfg(not(target_arch = "wasm32"))]
        let len = std::fs::metadata(&p)
            .map_err(|e| format!("{}: {e}", p.display()))?
            .len();
        #[cfg(target_arch = "wasm32")]
        let data = icewing_web_io::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        #[cfg(target_arch = "wasm32")]
        let len = data.len() as u64;
        if len > yasb::MAX_INPUT as u64 {
            return Err(format!("{}: {len} B ponad limit", p.display()));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let data = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(data)
    };
    Ok(Snapshot {
        common: read(COMMON_FILE)?,
        en: read(EN_FILE)?,
        sha: sha.to_owned(),
    })
}
