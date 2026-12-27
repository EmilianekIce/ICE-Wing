//! `icewing-pack build-media`: warstwa grafiki paczki (`media\`).
//!
//! - Statki: OBJ z modu -> `ships\<xws>\model.glb` (model statku i pierwszy stan konfiguracji
//!   jako jedna siatka), kolejne stany `state<N>.glb`, własne modele pilotów; tekstury do
//!   `ships\<xws>\tex\` zmniejszone do 2048 px.
//! - Karty: obrazy z goldenrod (2.5, a dla kart tylko z Legacy: 2.0-legacy) do `cards\`.
//! - Żetony, tarcze, kości, maty, przeszkody i bomby z `assets\Items`, `assets\dial`,
//!   `assets\textures` (OBJ -> GLB, obrazy do 2048 px).
//! - Czcionki X-Wing (xwing-miniatures-font: symbole i sylwetki statków) do `fonts\` (część
//!   `fonts`; same czcionki odświeża `--skip ships,cards,files,bases`).
//! - Nadruki podstawek statków (frakcja x łuki x rozmiar) z `assets\ships-v2\bases` do
//!   `bases\` (część `bases`; same nadruki odświeża `--skip ships,cards,files,fonts`).
//!
//! Plik brakujący w `ref\` jest pobierany z adresu modu; pobrane pliki leżą w pamięci
//! podręcznej (`--cache`), więc kolejne uruchomienia nie pobierają ich drugi raz.
//! Polecenie tylko dopisuje i nadpisuje pliki w `media\`; niczego nie kasuje.

pub mod crop;
pub mod img;
pub mod obj;

use crate::build::{now_utc, write_json};
use crate::modsrc::MOD_RAW_PREFIX;
use crate::report::Report;
use icewing_data as d;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Milimetry na jednostkę OBJ modu: modele statków są w TTS skalowane przez
/// `Dim.mm_ship_scale` = 0.629, a 1 mm = `Dim.mm_igu_ratio` = 0.03637 jednostki TTS
/// (`TTS_xwing\src\Dim.lua`). Kontrola: baza mała `bases\small\base.obj` ma 2,312 jednostki
/// szerokości, czyli 40,0 mm.
pub const MODEL_SCALE: f64 = 0.629 / 0.03637;

/// Wysokość początku układu modelu statku nad blatem w mm. Spawner modu stawia model
/// `vector(0, 2.2, 0)` jednostek TTS nad początkiem bazy (`Spawner.lua`, `shipoffset`),
/// a początek bazy leży 0,145 jednostki modelu nad jej spodem (`base.obj`).
pub const SHIP_HEIGHT_MM: f64 = 2.2 / 0.03637 + 0.145 * MODEL_SCALE;

/// Limit boku tekstury statku i grafik stołu.
const MAX_TEXTURE: u32 = 2048;
/// Maty (`media\mats\`, bez kafli): krótszy bok do 4096 px (tyle najwyżej wypieka aplikacja),
/// dłuższy do 8192 (mata epicka 2:1 zachowuje środkowy kwadrat 4096; 8192 to też domyślny
/// limit tekstury wgpu). Źródła z modu mają do 7276 px.
const MAX_MAT_SHORT: u32 = 4096;
const MAX_MAT_LONG: u32 = 8192;

/// Plik w paczce jest matą (`media/mats/<plik>`, bez podfolderów jak `tiles`).
fn is_mat_path(rel: &str) -> bool {
    rel.strip_prefix("media/mats/")
        .is_some_and(|r| !r.contains('/'))
}
/// Limit obrazu karty: wysokość jak karta 2.5 (503 x 700 px); karty poziome (pilot ze
/// standardowym wyposażeniem) mogą być dwa razy szersze.
const MAX_CARD_W: u32 = 1400;
const MAX_CARD_H: u32 = 700;

const MAX_DOWNLOAD: u64 = 64 * 1024 * 1024;

pub struct Args {
    pub pack: PathBuf,
    pub mod_root: PathBuf,
    pub cache: PathBuf,
    pub threads: usize,
    /// Pominięte części: `ships`, `cards`, `files`, `fonts`, `bases`, `objectives`.
    pub skip: Vec<String>,
}

/// Grupy pozostałych grafik: (folder w repo modu, folder w `media\`, filtr nazwy pliku).
const FILE_GROUPS: &[(&str, &str, Option<&str>)] = &[
    ("assets/Items/tokens", "tokens", None),
    ("assets/Items/condition", "tokens/condition", None),
    ("assets/dial", "dials", None),
    ("assets/Items/dials3d", "dials/3d", None),
    ("assets/Items", "dice", Some("Dice")),
    ("assets/textures/Dice", "dice", None),
    ("assets/textures/Mats", "mats", None),
    ("assets/Items/playmat-tiles", "mats/tiles", None),
    ("assets/Items/asteroids", "obstacles", None),
    ("assets/textures/obstacles", "obstacles/textures", None),
    ("assets/models/obstacles", "obstacles/models", None),
    ("assets/textures/bombs", "bombs", None),
];

/// Czcionki (część `fonts`, osobno od `files`, żeby dało się odświeżyć same): (plik w repo
/// modu, plik w paczce bez rozszerzenia). xwing-miniatures-font (geordanr/xwing-miniatures-font,
/// MIT; w modzie bajt w bajt ten sam plik co `dist/xwing-miniatures.ttf` tego repo): glify
/// akcji, manewrów, żetonów i statystyk w interfejsie. Symbole są własnością FFG/AMG/Lucasfilm,
/// dlatego plik trafia tylko do paczki, nie do repo. Kopiowany bez zmian; brak w `ref\` =
/// pobranie z adresu modu.
/// Druga czcionka tego samego repo, `xwing-miniatures-ships.ttf` (sylwetki statków na nadruku
/// podstawki, UI.7c; mapowanie nazw statków na znaki z `dist/xwing-miniatures.css` w aplikacji).
const FONT_FILES: &[(&str, &str)] = &[
    (
        "assets/Fonts/XWing Dingbats/xwing-miniatures.ttf",
        "media/fonts/xwing-miniatures",
    ),
    (
        "assets/Fonts/XWing Dingbats/xwing-miniatures-ships.ttf",
        "media/fonts/xwing-miniatures-ships",
    ),
];

const OBJECTIVE_OBJ: &str = "assets/models/epic/objective_new.obj";

// CompositeBase.lua korzysta z obrazka w katalogu statku. W dodatku
// występują icon.png i Icon.png, w paczce ścieżka jest zawsze małymi literami.
fn icon_path(key: &str) -> Option<String> {
    let (size, rest) = key.strip_prefix("assets/ships-v2/")?.split_once('/')?;
    let (ship, file) = rest.split_once('/')?;
    (BASE_SIZES.contains(&size)
        && file.eq_ignore_ascii_case("icon.png")
        && !ship.is_empty()
        && ship.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
    .then(|| format!("media/ships/{}/icon.png", ship.to_ascii_lowercase()))
}

/// Nadruki i modele podstawek oraz trzpienie wykorzystywane przez Spawner.lua.
const BASE_IDS: [(&str, &str); 3] = [
    ("assets/models/Base_ID_Marker.obj", "small"),
    ("assets/models/Base ID MED.obj", "medium"),
    ("assets/models/Base ID LAR.obj", "large"),
];
const BASES_DIR: &str = "assets/ships-v2/bases";
const BASE_SIZES: [&str; 3] = ["small", "medium", "large"];

/// Klucz `files` należy do części `bases`.
fn is_base_key(key: &str) -> bool {
    key.strip_prefix(BASES_DIR)
        .and_then(|r| r.strip_prefix('/'))
        .and_then(|r| r.split('/').next())
        .is_some_and(|size| BASE_SIZES.contains(&size))
        || BASE_IDS.iter().any(|(file, _)| key == *file)
        || key
            .strip_prefix("assets/ships-v2/bases/pegs/")
            .is_some_and(|f| matches!(f, "small.obj" | "medium.obj" | "large.obj" | "bwing.obj"))
}

/// Część bases używa tylko plików z lokalnego modu.
fn base_jobs(mod_root: &Path) -> Vec<FileJob> {
    let mut files = Vec::new();
    list_files(&mod_root.join(BASES_DIR), BASES_DIR, &mut files);
    files
        .into_iter()
        .filter(|f| {
            is_base_key(f)
                && (file_kind(f) == Some("img") || f.ends_with("/base.obj") || f.contains("/pegs/"))
        })
        .map(|f| {
            let sub = &f[BASES_DIR.len() + 1..];
            let stem = sub.rsplit_once('.').map(|(s, _)| s).unwrap_or(sub);
            FileJob {
                dest_stem: format!("media/bases/{stem}"),
                src: f,
            }
        })
        .chain(
            BASE_IDS
                .iter()
                .filter(|(file, _)| mod_root.join(file).is_file())
                .map(|(file, size)| FileJob {
                    src: file.to_string(),
                    dest_stem: format!("media/bases/{size}/id"),
                }),
        )
        .collect()
}

/// Klucz `files` należy do części `fonts`.
fn is_font_key(key: &str) -> bool {
    FONT_FILES.iter().any(|(src, _)| *src == key)
}

/// Pobieranie z pamięcią podręczną na dysku.
struct Fetcher {
    agent: ureq::Agent,
    cache: PathBuf,
    downloads: AtomicUsize,
}

/// Ścieżka w pamięci podręcznej dla adresu: host i ścieżka, znaki spoza `[A-Za-z0-9._-]`
/// zamienione na `_`.
fn cache_rel(url: &str) -> PathBuf {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    rest.split('/')
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .map(|s| {
            s.chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || "._-".contains(c) {
                        c
                    } else {
                        '_'
                    }
                })
                .collect::<String>()
        })
        .collect()
}

/// Koduje ścieżkę repo do adresu (`Alpha Class2.obj` -> `Alpha%20Class2.obj`).
fn percent_encode_path(p: &str) -> String {
    let mut out = String::with_capacity(p.len());
    for b in p.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Fetcher {
    fn new(cache: PathBuf) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(120)))
            .http_status_as_error(false)
            .build();
        Fetcher {
            agent: ureq::Agent::new_with_config(config),
            cache,
            downloads: AtomicUsize::new(0),
        }
    }

    /// Plik spod adresu; `Ok(None)`, gdy serwer zwraca 404/410.
    fn get(&self, url: &str) -> Result<Option<Vec<u8>>, String> {
        let path = self.cache.join(cache_rel(url));
        if let Ok(b) = std::fs::read(&path) {
            return Ok(Some(b));
        }
        let mut last = String::new();
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(2 * attempt));
            }
            let resp = self
                .agent
                .get(url)
                .header("User-Agent", "icewing-pack")
                .call();
            let mut resp = match resp {
                Ok(r) => r,
                Err(e) => {
                    last = format!("{url}: {e}");
                    continue;
                }
            };
            let status = resp.status().as_u16();
            if status == 404 || status == 410 {
                return Ok(None);
            }
            if status != 200 {
                last = format!("{url}: HTTP {status}");
                continue;
            }
            match resp
                .body_mut()
                .with_config()
                .limit(MAX_DOWNLOAD)
                .read_to_vec()
            {
                Ok(bytes) => {
                    self.downloads.fetch_add(1, Ordering::Relaxed);
                    if let Some(p) = path.parent() {
                        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
                    }
                    std::fs::write(&path, &bytes)
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    return Ok(Some(bytes));
                }
                Err(e) => last = format!("{url}: {e}"),
            }
        }
        Err(last)
    }
}

/// Źródło plików modu: najpierw klon w `ref\`, potem adres z Lua.
struct Sources<'a> {
    mod_root: &'a Path,
    fetch: &'a Fetcher,
}

impl Sources<'_> {
    /// Bajty pliku o ścieżce z `ships.json` (względem repo modu albo pełny adres).
    /// Zwraca też, skąd plik pochodzi (`ref` albo adres).
    fn read(&self, p: &str) -> Result<(Vec<u8>, String), String> {
        if p.starts_with("http://") || p.starts_with("https://") {
            return match self.fetch.get(p)? {
                Some(b) => Ok((b, p.to_string())),
                None => Err(format!("{p}: brak pliku (404)")),
            };
        }
        let local = self.mod_root.join(p);
        if let Ok(b) = std::fs::read(&local) {
            return Ok((b, "ref".into()));
        }
        let url = format!("{MOD_RAW_PREFIX}{}", percent_encode_path(p));
        match self.fetch.get(&url)? {
            Some(b) => Ok((b, url)),
            None => Err(format!("{p}: brak w ref i pod {url} (404)")),
        }
    }
}

/// Równoległe przetwarzanie listy z postępem co `every` pozycji.
fn par_map<T: Sync, R: Send>(
    what: &str,
    items: &[T],
    threads: usize,
    every: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..threads.max(1) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= items.len() {
                        break;
                    }
                    let r = f(&items[i]);
                    results.lock().expect("mutex")[i] = Some(r);
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if n.is_multiple_of(every) || n == items.len() {
                        println!("build-media: {what} {n}/{}", items.len());
                    }
                }
            });
        }
    });
    results
        .into_inner()
        .expect("mutex")
        .into_iter()
        .map(|r| r.expect("wynik"))
        .collect()
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Nazwa pliku z klucza tekstury lub nazwy OBJ: tylko `[a-z0-9_-]`.
fn file_key(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() { "x".into() } else { out }
}

fn file_stem(p: &str) -> &str {
    let name = p.rsplit('/').next().unwrap_or(p);
    name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name)
}

// ---------------------------------------------------------------- statki

struct ShipJob<'a> {
    ship: &'a d::Ship,
    /// Piloci z własnym modelem: (xws pilota, ścieżka OBJ).
    pilot_meshes: Vec<(&'a str, &'a str)>,
}

#[derive(Default)]
struct ShipOut {
    media: Option<d::ShipMedia>,
    pilot_models: Vec<(String, String)>,
    /// Wymiary modelu domyślnego w mm (szerokość X, długość Z, wysokość Y).
    dims_mm: Option<[f64; 3]>,
    textures_ok: usize,
    problems: Vec<String>,
    fetched: Vec<String>,
}

fn load_obj(
    src: &Sources,
    p: &str,
    cache: &mut BTreeMap<String, obj::Mesh>,
) -> Result<obj::Mesh, String> {
    if let Some(m) = cache.get(p) {
        return Ok(m.clone());
    }
    let (bytes, _) = src.read(p)?;
    let text = String::from_utf8_lossy(&bytes);
    let m = obj::parse(&text).map_err(|e| format!("{p}: {e}"))?;
    cache.insert(p.to_string(), m.clone());
    Ok(m)
}

fn build_ship(job: &ShipJob, src: &Sources, media: &Path) -> ShipOut {
    let mut out = ShipOut::default();
    let s = job.ship;
    let Some(model) = &s.model else {
        out.problems
            .push(format!("{}: brak modelu w danych modu", s.xws));
        return out;
    };
    let rel_dir = format!("media/ships/{}", s.xws);
    let dir = media.parent().expect("media w paczce").join(&rel_dir);
    let mut objs: BTreeMap<String, obj::Mesh> = BTreeMap::new();
    let first_state = model.states.first().and_then(|st| st.mesh.as_deref());

    // Złożenie: model podstawowy + siatka stanu.
    let compose = |objs: &mut BTreeMap<String, obj::Mesh>,
                   base: Option<&str>,
                   state: Option<&str>,
                   problems: &mut Vec<String>|
     -> Option<obj::Mesh> {
        let mut acc: Option<obj::Mesh> = None;
        for p in [base, state].into_iter().flatten() {
            match load_obj(src, p, objs) {
                Ok(m) => match &mut acc {
                    Some(a) => a.append(&m),
                    None => acc = Some(m),
                },
                Err(e) => problems.push(format!("{}: {e}", s.xws)),
            }
        }
        acc
    };

    let Some(default) = compose(
        &mut objs,
        model.mesh.as_deref(),
        first_state,
        &mut out.problems,
    ) else {
        if model.mesh.is_none() && first_state.is_none() {
            out.problems
                .push(format!("{}: brak modelu w danych modu", s.xws));
        }
        return out;
    };
    let (mn, mx) = default.bounds();
    let k = MODEL_SCALE;
    out.dims_mm = Some([
        (mx[0] - mn[0]) as f64 * k,
        (mx[2] - mn[2]) as f64 * k,
        (mx[1] - mn[1]) as f64 * k,
    ]);
    let mut sm = d::ShipMedia {
        model: format!("{rel_dir}/model.glb"),
        ..Default::default()
    };
    if let Err(e) = write_file(&dir.join("model.glb"), &default.to_glb(&s.xws)) {
        out.problems.push(e);
        return out;
    }
    for (i, st) in model.states.iter().enumerate().skip(1) {
        let Some(m) = compose(
            &mut objs,
            model.mesh.as_deref(),
            st.mesh.as_deref(),
            &mut out.problems,
        ) else {
            continue;
        };
        let name = format!("state{i}.glb");
        match write_file(
            &dir.join(&name),
            &m.to_glb(&format!("{} {}", s.xws, st.name)),
        ) {
            Ok(()) => sm.states.push(format!("{rel_dir}/{name}")),
            Err(e) => out.problems.push(e),
        }
    }
    // Własne modele pilotów (jeden plik na OBJ).
    let mut done: BTreeMap<&str, String> = BTreeMap::new();
    for (pilot, mesh) in &job.pilot_meshes {
        let rel = if let Some(r) = done.get(mesh) {
            r.clone()
        } else {
            let Some(m) = compose(&mut objs, Some(mesh), first_state, &mut out.problems) else {
                continue;
            };
            let name = format!("pilot-{}.glb", file_key(file_stem(mesh)));
            if let Err(e) = write_file(&dir.join(&name), &m.to_glb(pilot)) {
                out.problems.push(e);
                continue;
            }
            let r = format!("{rel_dir}/{name}");
            done.insert(mesh, r.clone());
            r
        };
        out.pilot_models.push((pilot.to_string(), rel));
    }
    // Tekstury.
    for (key, p) in &model.textures {
        let res = src.read(p).and_then(|(bytes, origin)| {
            let enc = img::process(&bytes, MAX_TEXTURE, false).map_err(|e| format!("{p}: {e}"))?;
            Ok((enc, origin))
        });
        match res {
            Ok((enc, origin)) => {
                let name = format!("tex/{}.{}", file_key(key), enc.ext);
                match write_file(&dir.join(&name), &enc.bytes) {
                    Ok(()) => {
                        sm.textures.insert(key.clone(), format!("{rel_dir}/{name}"));
                        out.textures_ok += 1;
                        if origin != "ref" {
                            out.fetched.push(origin);
                        }
                    }
                    Err(e) => out.problems.push(e),
                }
            }
            Err(e) => out.problems.push(format!("{} tekstura {key}: {e}", s.xws)),
        }
    }
    sm.default_texture = if sm.textures.contains_key("standard") {
        Some("standard".into())
    } else {
        sm.textures.keys().next().cloned()
    };
    out.media = Some(sm);
    out
}

// ---------------------------------------------------------------- karty

struct CardJob {
    /// `pilots` albo `upgrades`.
    kind: &'static str,
    /// Nazwa pliku bez rozszerzenia (`<xws>` albo `<xws>-sideb`).
    name: String,
    /// Adresy bazowe w kolejności prób.
    bases: Vec<String>,
}

enum CardOut {
    Ok {
        rel: String,
        fetched_from_fallback: bool,
    },
    Missing(String),
    Failed(String),
}

fn card_bases(rulesets: &[String], b25: &str, legacy: &str) -> Vec<String> {
    let legacy_only = !rulesets.is_empty() && rulesets.iter().all(|r| r == "X2PO");
    if legacy_only {
        vec![legacy.to_string(), b25.to_string()]
    } else {
        vec![b25.to_string(), legacy.to_string()]
    }
}

fn build_card(job: &CardJob, fetch: &Fetcher, media: &Path) -> CardOut {
    for (i, base) in job.bases.iter().enumerate() {
        let url = format!("{base}{}/{}.png", job.kind, percent_encode_path(&job.name));
        match fetch.get(&url) {
            Ok(Some(bytes)) => {
                let enc = match img::process_card(&bytes, MAX_CARD_W, MAX_CARD_H) {
                    Ok(e) => e,
                    Err(e) => return CardOut::Failed(format!("{url}: {e}")),
                };
                let rel = format!("media/cards/{}/{}.{}", job.kind, job.name, enc.ext);
                // Plik o drugim rozszerzeniu z poprzedniego przebiegu byłby mylący, ale nie
                // kasujemy niczego w paczce: indeks wskazuje właściwy plik.
                return match write_file(
                    &media.parent().expect("media w paczce").join(&rel),
                    &enc.bytes,
                ) {
                    Ok(()) => CardOut::Ok {
                        rel,
                        fetched_from_fallback: i > 0,
                    },
                    Err(e) => CardOut::Failed(e),
                };
            }
            Ok(None) => continue,
            Err(e) => return CardOut::Failed(e),
        }
    }
    CardOut::Missing(format!("{}/{}", job.kind, job.name))
}

// ---------------------------------------------------------------- pozostałe pliki

struct FileJob {
    /// Ścieżka w repo modu.
    src: String,
    /// Ścieżka w `media\` bez rozszerzenia.
    dest_stem: String,
}

enum FileOut {
    /// `size`: wymiary zapisanego obrazu (px); `None` dla siatek i czcionek.
    Ok {
        rel: String,
        size: Option<(u32, u32)>,
    },
    Failed(String),
}

fn list_files(dir: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        let r = format!("{rel}/{name}");
        if p.is_dir() {
            list_files(&p, &r, out);
        } else {
            out.push(r);
        }
    }
}

/// Rozszerzenia przetwarzane w pozostałych grafikach.
fn file_kind(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e)?;
    // Siatki kolizji nie są potrzebne do rysowania.
    if ext == "obj" && (lower.contains("collider") || lower.contains("-col.")) {
        return None;
    }
    match ext {
        "obj" => Some("obj"),
        "png" | "jpg" | "jpeg" => Some("img"),
        "ttf" => Some("font"),
        _ => None,
    }
}

fn file_jobs(mod_root: &Path, skipped: &mut Vec<String>) -> Vec<FileJob> {
    let mut jobs = Vec::new();
    for (src_dir, dest, filter) in FILE_GROUPS {
        let dir = mod_root.join(src_dir);
        let mut files = Vec::new();
        if filter.is_some() {
            // Filtr: tylko pliki bezpośrednio w folderze.
            if let Ok(rd) = std::fs::read_dir(&dir) {
                let mut names: Vec<String> = rd
                    .flatten()
                    .filter(|e| e.path().is_file())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect();
                names.sort();
                files.extend(names.into_iter().map(|n| format!("{src_dir}/{n}")));
            }
        } else {
            list_files(&dir, src_dir, &mut files);
        }
        for f in files {
            let name = f.rsplit('/').next().unwrap_or(&f);
            if let Some(flt) = filter
                && !name.contains(flt)
            {
                continue;
            }
            if file_kind(name).is_none() {
                skipped.push(f.clone());
                continue;
            }
            let sub = &f[src_dir.len() + 1..];
            let stem = sub.rsplit_once('.').map(|(s, _)| s).unwrap_or(sub);
            jobs.push(FileJob {
                src: f.clone(),
                dest_stem: format!("media/{dest}/{stem}"),
            });
        }
    }
    jobs
}

fn build_file(job: &FileJob, src: &Sources, pack: &Path) -> FileOut {
    let name = job.src.rsplit('/').next().unwrap_or(&job.src);
    let res = (|| -> Result<(String, Option<(u32, u32)>), String> {
        let (bytes, _) = src.read(&job.src)?;
        let (data, ext, size) = match file_kind(name) {
            Some("obj") => {
                let m = obj::parse(&String::from_utf8_lossy(&bytes))
                    .map_err(|e| format!("{}: {e}", job.src))?;
                (m.to_glb(file_stem(&job.src)), "glb", None)
            }
            Some("font") => (bytes.to_vec(), "ttf", None),
            _ => {
                let (long, short) = if is_mat_path(&job.dest_stem) {
                    (MAX_MAT_LONG, MAX_MAT_SHORT)
                } else {
                    (MAX_TEXTURE, MAX_TEXTURE)
                };
                let e = img::process_fit(&bytes, long, short, true)
                    .map_err(|e| format!("{}: {e}", job.src))?;
                (e.bytes, e.ext, Some(e.size))
            }
        };
        let rel = format!("{}.{ext}", job.dest_stem);
        write_file(&pack.join(&rel), &data)?;
        Ok((rel, size))
    })();
    match res {
        Ok((rel, size)) => FileOut::Ok { rel, size },
        Err(e) => FileOut::Failed(e),
    }
}

/// Wszystkie pliki pod `dir` jako ścieżki względem `root` (separator `/`) z rozmiarem.
fn walk_sizes(root: &Path, dir: &Path, out: &mut Vec<(String, u64)>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                walk_sizes(root, &path, out);
            } else if let (Ok(m), Ok(rel)) = (e.metadata(), path.strip_prefix(root)) {
                let rel: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push((rel.join("/"), m.len()));
            }
        }
    }
}

/// Ścieżki plików wskazanych przez indeks (i sam indeks).
fn indexed_paths(index: &d::MediaIndex) -> std::collections::BTreeSet<String> {
    let mut set = std::collections::BTreeSet::new();
    set.insert(d::MEDIA_INDEX_FILE.to_string());
    for s in index.ships.values() {
        set.insert(s.model.clone());
        set.extend(s.states.iter().cloned());
        set.extend(s.textures.values().cloned());
    }
    set.extend(index.pilot_models.values().cloned());
    for v in index.cards.values() {
        set.extend(v.values().cloned());
    }
    set.extend(index.files.values().cloned());
    set
}

// ---------------------------------------------------------------- przycięcie kart

/// Przycięcie kart ulepszeń z indeksu: domyślnie panel po lewej, wyjątki z `card-crops.json`.
/// Obrazów się nie analizuje.
fn card_crops(
    index: &d::MediaIndex,
    exc: &crop::Exceptions,
    r: &mut Report,
) -> BTreeMap<String, d::CardCrop> {
    let Some(ups) = index.cards.get("upgrades") else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    let mut none = Vec::new();
    for key in ups.keys() {
        match exc.crop(key) {
            Some(c) => {
                out.insert(key.clone(), c);
            }
            None => none.push(key.clone()),
        }
    }
    let left = out.values().filter(|c| **c == d::CardCrop::Left).count();
    let right = out.len() - left;
    let unknown: Vec<String> = exc
        .right
        .iter()
        .chain(exc.none.iter())
        .filter(|k| !ups.contains_key(*k))
        .map(|k| format!("card-crops.json: karty '{k}' nie ma w indeksie"))
        .collect();
    r.header("Przycięcie kart ulepszeń");
    r.line(format!(
        "left {left} (domyślnie), right {right} (wyjątki), bez przycięcia {} (wyjątki)",
        none.len()
    ));
    r.list("Karty bez przycięcia", &none);
    r.list("Wyjątki spoza indeksu", &unknown);
    println!(
        "build-media: przycięcie kart ulepszeń left {left}, right {right}, bez {}",
        none.len()
    );
    out
}

// ---------------------------------------------------------------- całość

pub fn run(a: &Args) -> Result<(), String> {
    let pack =
        d::PackData::load(&a.pack).map_err(|e| format!("paczka {}: {e}", a.pack.display()))?;
    let media = a.pack.join("media");
    std::fs::create_dir_all(&media).map_err(|e| format!("{}: {e}", media.display()))?;
    let fetch = Fetcher::new(a.cache.clone());
    let src = Sources {
        mod_root: &a.mod_root,
        fetch: &fetch,
    };
    let skip = |part: &str| a.skip.iter().any(|s| s == part);
    // Indeks z poprzedniego przebiegu: pominięte części zostają bez zmian.
    let mut index = d::MediaIndex::load(&a.pack)
        .ok()
        .flatten()
        .unwrap_or_default();
    index.format = d::MEDIA_FORMAT;
    let mut r = Report::default();
    r.line("icewing-pack build-media: raport");
    r.line(format!(
        "paczka: {}, data_hash {}",
        a.pack.display(),
        pack.manifest.data_hash
    ));
    r.line(format!(
        "skala modeli: {MODEL_SCALE:.4} mm na jednostkę OBJ, wysokość modelu nad blatem {SHIP_HEIGHT_MM:.1} mm"
    ));

    // Statki.
    if !skip("ships") {
        let jobs: Vec<ShipJob> = pack
            .ships
            .iter()
            .map(|s| ShipJob {
                ship: s,
                pilot_meshes: pack
                    .pilots
                    .iter()
                    .filter(|p| p.ship == s.xws)
                    .filter_map(|p| {
                        p.model
                            .as_ref()
                            .and_then(|m| m.mesh.as_deref())
                            .map(|m| (p.xws.as_str(), m))
                    })
                    .collect(),
            })
            .collect();
        let outs = par_map("statki", &jobs, a.threads, 10, |j| {
            build_ship(j, &src, &media)
        });
        index.ships.clear();
        index.pilot_models.clear();
        let mut problems = Vec::new();
        let mut fetched = Vec::new();
        let mut dims = Vec::new();
        let (mut with_model, mut std_total, mut std_with) = (0, 0, 0);
        let mut textures = 0;
        let mut no_model = Vec::new();
        for (j, o) in jobs.iter().zip(outs) {
            let standard = j.ship.size != d::BaseSize::Huge;
            std_total += standard as usize;
            problems.extend(o.problems);
            fetched.extend(o.fetched);
            textures += o.textures_ok;
            if let Some(dm) = o.dims_mm {
                dims.push(format!(
                    "{} ({:?}): szer. {:.1}, dł. {:.1}, wys. {:.1} mm",
                    j.ship.xws, j.ship.size, dm[0], dm[1], dm[2]
                ));
            }
            match o.media {
                Some(m) => {
                    with_model += 1;
                    std_with += standard as usize;
                    index.ships.insert(j.ship.xws.clone(), m);
                }
                None => no_model.push(j.ship.xws.clone()),
            }
            index.pilot_models.extend(o.pilot_models);
        }
        r.header("Statki");
        r.line(format!("statki z modelem: {with_model} z {}", jobs.len()));
        r.line(format!(
            "statki standardowe (bez huge) z modelem: {std_with} z {std_total} ({:.1}%)",
            100.0 * std_with as f64 / std_total.max(1) as f64
        ));
        r.line(format!("tekstury statków: {textures}"));
        r.line(format!(
            "piloci z własnym modelem: {}",
            index.pilot_models.len()
        ));
        r.list("Statki bez modelu", &no_model);
        r.list("Problemy (statki)", &problems);
        r.list("Pobrane spoza ref (statki)", &fetched);
        r.list("Wymiary modeli (stan domyślny)", &dims);
        println!(
            "build-media: statki z modelem {with_model}/{} (standardowe {std_with}/{std_total}), tekstury {textures}",
            jobs.len()
        );
    }

    // Karty.
    if !skip("cards") {
        let b25 = pack
            .manifest
            .media_origins
            .get("cards-2.5")
            .ok_or("manifest: brak media_origins.cards-2.5")?;
        let legacy = pack
            .manifest
            .media_origins
            .get("cards-2.0-legacy")
            .ok_or("manifest: brak media_origins.cards-2.0-legacy")?;
        let mut jobs = Vec::new();
        for p in &pack.pilots {
            jobs.push(CardJob {
                kind: "pilots",
                name: p.xws.clone(),
                bases: card_bases(&p.rulesets, b25, legacy),
            });
        }
        for u in &pack.upgrades {
            let bases = card_bases(&u.rulesets, b25, legacy);
            jobs.push(CardJob {
                kind: "upgrades",
                name: u.xws.clone(),
                bases: bases.clone(),
            });
            if u.dual {
                jobs.push(CardJob {
                    kind: "upgrades",
                    name: format!("{}-sideb", u.xws),
                    bases,
                });
            }
        }
        let outs = par_map("karty", &jobs, a.threads, 100, |j| {
            build_card(j, &fetch, &media)
        });
        let mut have: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let (mut missing, mut failed) = (Vec::new(), Vec::new());
        let mut fallback = 0;
        for (j, o) in jobs.iter().zip(outs) {
            match o {
                CardOut::Ok {
                    rel,
                    fetched_from_fallback,
                } => {
                    fallback += fetched_from_fallback as usize;
                    have.entry(j.kind.to_string())
                        .or_default()
                        .insert(j.name.clone(), rel);
                }
                CardOut::Missing(m) => missing.push(m),
                CardOut::Failed(e) => failed.push(e),
            }
        }
        let count = |k: &str, side_b: bool| {
            have.get(k)
                .map(|v| v.keys().filter(|x| x.ends_with("-sideb") == side_b).count())
                .unwrap_or(0)
        };
        let duals = pack.upgrades.iter().filter(|u| u.dual).count();
        r.header("Karty");
        r.line(format!(
            "piloci z obrazem: {} z {}",
            count("pilots", false),
            pack.pilots.len()
        ));
        r.line(format!(
            "ulepszenia z obrazem: {} z {}, strony B: {} z {duals}",
            count("upgrades", false),
            pack.upgrades.len(),
            count("upgrades", true)
        ));
        r.line(format!(
            "obrazy z drugiego źródła (inny format kart): {fallback}"
        ));
        r.list("Karty bez obrazu (404 w obu źródłach)", &missing);
        r.list("Błędy pobierania kart", &failed);
        println!(
            "build-media: karty pilotów {}/{}, ulepszeń {}/{}, brak {}, błędy {}",
            count("pilots", false),
            pack.pilots.len(),
            count("upgrades", false),
            pack.upgrades.len(),
            missing.len(),
            failed.len()
        );
        index.cards = have;
    }

    // Pozostałe grafiki.
    if !skip("files") {
        let mut skipped = Vec::new();
        let jobs = file_jobs(&a.mod_root, &mut skipped);
        let outs = par_map("pliki", &jobs, a.threads, 100, |j| {
            build_file(j, &src, &a.pack)
        });
        // Czcionki i nadruki podstawek należą do części `fonts` i `bases`: zostają.
        index.files.retain(|k, _| {
            is_font_key(k) || is_base_key(k) || icon_path(k).is_some() || k == OBJECTIVE_OBJ
        });
        // Wymiary są dziś tylko dla mat (część `files`).
        index.image_sizes.retain(|k, _| !is_mat_path(k));
        let mut failed = Vec::new();
        let mut per_group: BTreeMap<String, usize> = BTreeMap::new();
        for (j, o) in jobs.iter().zip(outs) {
            match o {
                FileOut::Ok { rel, size } => {
                    let group = rel.split('/').nth(1).unwrap_or("").to_string();
                    *per_group.entry(group).or_default() += 1;
                    if let Some((w, h)) = size
                        && is_mat_path(&rel)
                    {
                        index.image_sizes.insert(rel.clone(), [w, h]);
                    }
                    index.files.insert(j.src.clone(), rel);
                }
                FileOut::Failed(e) => failed.push(e),
            }
        }
        r.header("Pozostałe grafiki");
        r.line(format!("pliki: {} z {}", index.files.len(), jobs.len()));
        for (g, n) in &per_group {
            r.line(format!("  {g}: {n}"));
        }
        let mats: Vec<String> = index
            .image_sizes
            .iter()
            .filter(|(k, _)| is_mat_path(k))
            .map(|(k, [w, h])| format!("{k}: {w} x {h} px"))
            .collect();
        r.list("Maty (wymiary w paczce)", &mats);
        r.list("Błędy (pozostałe grafiki)", &failed);
        r.list("Pominięte (inny typ pliku lub siatka kolizji)", &skipped);
        println!(
            "build-media: pozostałe grafiki {}/{} (błędy {})",
            index.files.len(),
            jobs.len(),
            failed.len()
        );
    }

    // Czcionki.
    if !skip("fonts") {
        let jobs: Vec<FileJob> = FONT_FILES
            .iter()
            .map(|(src, dest)| FileJob {
                src: src.to_string(),
                dest_stem: dest.to_string(),
            })
            .collect();
        index.files.retain(|k, _| !is_font_key(k));
        let mut failed = Vec::new();
        for j in &jobs {
            match build_file(j, &src, &a.pack) {
                FileOut::Ok { rel, .. } => {
                    index.files.insert(j.src.clone(), rel);
                }
                FileOut::Failed(e) => failed.push(e),
            }
        }
        let done = jobs.len() - failed.len();
        r.header("Czcionki");
        r.line(format!("czcionki: {done} z {}", jobs.len()));
        r.list("Błędy (czcionki)", &failed);
        println!(
            "build-media: czcionki {done}/{} (błędy {})",
            jobs.len(),
            failed.len()
        );
    }

    // Nadruki podstawek.
    if !skip("bases") {
        let jobs = base_jobs(&a.mod_root);
        let outs = par_map("podstawki", &jobs, a.threads, 100, |j| {
            build_file(j, &src, &a.pack)
        });
        index.files.retain(|k, _| !is_base_key(k));
        let mut failed = Vec::new();
        for (j, o) in jobs.iter().zip(outs) {
            match o {
                FileOut::Ok { rel, .. } => {
                    index.files.insert(j.src.clone(), rel);
                }
                FileOut::Failed(e) => failed.push(e),
            }
        }
        let done = jobs.len() - failed.len();
        r.header("Podstawki i trzpienie");
        r.line(format!("pliki: {done} z {}", jobs.len()));
        r.list("Błędy (nadruki podstawek)", &failed);
        println!(
            "build-media: podstawki i trzpienie {done}/{} (błędy {})",
            jobs.len(),
            failed.len()
        );
    }

    if !skip("icons") {
        let mut files = Vec::new();
        for size in BASE_SIZES {
            let folder = format!("assets/ships-v2/{size}");
            list_files(&a.mod_root.join(&folder), &folder, &mut files);
        }
        let mut count = 0;
        for key in files {
            if let Some(rel) = icon_path(&key) {
                let bytes =
                    std::fs::read(a.mod_root.join(&key)).map_err(|e| format!("{key}: {e}"))?;
                write_file(&a.pack.join(&rel), &bytes)?;
                index.files.insert(key, rel);
                count += 1;
            }
        }
        r.line(format!("Sylwetki statków na podstawkach: {count}"));
    }

    // Jeden dwustronny model w folderze Epic, używany również w scenariuszach Standard.
    // Beta.json, Objective Tokens. Tylko lokalne materiały z podanego dodatku.
    if !skip("objectives") {
        let key = OBJECTIVE_OBJ;
        let path = a.mod_root.join(key);
        if path.is_file() {
            let source = std::fs::read_to_string(&path).map_err(|e| format!("{key}: {e}"))?;
            let model = obj::parse(&source)?;
            let rel = "media/tokens/objective_new.glb";
            write_file(&a.pack.join(rel), &model.to_glb("objective_new"))?;
            index.files.insert(key.into(), rel.into());
            r.line(format!("Cel misji {key} -> {rel}"));
        } else {
            r.line(format!("Brak lokalnego modelu celu {key}"));
        }
    }

    // Przycięcie szarego panelu kart ulepszeń (stała + wyjątki, także przy `--skip cards`).
    {
        let exc = crop::Exceptions::parse(crop::BUILTIN)?;
        let crops = card_crops(&index, &exc, &mut r);
        if crops.is_empty() {
            index.card_crops.clear();
        } else {
            index.card_crops = BTreeMap::from([("upgrades".to_string(), crops)]);
        }
    }

    write_json(&a.pack.join(d::MEDIA_INDEX_FILE), &index)?;
    let mut all = Vec::new();
    walk_sizes(&a.pack, &media, &mut all);
    let indexed = indexed_paths(&index);
    let mb = |b: u64| b as f64 / 1_048_576.0;
    let (in_idx, stale): (Vec<_>, Vec<_>) = all.iter().partition(|(p, _)| indexed.contains(p));
    let in_bytes: u64 = in_idx.iter().map(|(_, b)| b).sum();
    let stale_bytes: u64 = stale.iter().map(|(_, b)| b).sum();
    r.header("Rozmiar");
    r.line(format!(
        "media wg indeksu: {} plików, {:.1} MB; pobrano w tym przebiegu: {}",
        in_idx.len(),
        mb(in_bytes),
        fetch.downloads.load(Ordering::Relaxed)
    ));
    r.list(
        &format!(
            "Pliki w media spoza indeksu (stare, do usunięcia ręcznie; {:.1} MB)",
            mb(stale_bytes)
        ),
        &stale.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>(),
    );
    println!(
        "build-media: media wg indeksu {} plików, {:.1} MB; spoza indeksu {} plików, {:.1} MB",
        in_idx.len(),
        mb(in_bytes),
        stale.len(),
        mb(stale_bytes)
    );

    // Manifest: tylko opis warstwy grafiki; data_hash bez zmian.
    let manifest_path = a.pack.join("manifest.json");
    let mut manifest = pack.manifest.clone();
    manifest.media = Some(d::MediaInfo {
        built: now_utc(),
        model_scale: (MODEL_SCALE * 1e4).round() / 1e4,
        ship_height_mm: (SHIP_HEIGHT_MM * 10.0).round() / 10.0,
        index: d::MEDIA_INDEX_FILE.to_string(),
    });
    write_json(&manifest_path, &manifest)?;
    d::PackData::load(&a.pack).map_err(|e| format!("kontrola wczytania paczki: {e}"))?;

    let report = r.into_string();
    let rp = a.pack.join("build-media-report.txt");
    std::fs::write(&rp, &report).map_err(|e| format!("{}: {e}", rp.display()))?;
    println!("build-media: raport {}", rp.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_matches_small_base() {
        // Szerokość małej bazy w base.obj modu: 2,312 jednostki = 40 mm.
        assert!((2.312 * MODEL_SCALE - 40.0).abs() < 0.1);
        assert!((SHIP_HEIGHT_MM - 63.0).abs() < 0.5, "{SHIP_HEIGHT_MM}");
    }

    #[test]
    fn cache_paths_and_encoding() {
        assert_eq!(
            cache_rel("https://raw.example.com/a/b c/../x.png?1"),
            PathBuf::from("raw.example.com")
                .join("a")
                .join("b_c")
                .join("x.png")
        );
        assert_eq!(percent_encode_path("a b/c%.obj"), "a%20b/c%25.obj");
        assert_eq!(file_key("Alpha Class2"), "alpha_class2");
    }

    #[test]
    fn card_source_order() {
        let r = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(card_bases(&r(&["X2PO"]), "A", "L"), ["L", "A"]);
        assert_eq!(card_bases(&r(&["AMG", "X2PO"]), "A", "L"), ["A", "L"]);
        assert_eq!(card_bases(&[], "A", "L"), ["A", "L"]);
    }

    #[test]
    fn file_kinds() {
        assert_eq!(file_kind("Core1.obj"), Some("obj"));
        assert_eq!(file_kind("Core1-col.obj"), None);
        assert_eq!(file_kind("shield-collider.obj"), None);
        assert_eq!(file_kind("x.JPG"), Some("img"));
        assert_eq!(file_kind("tokens.psd"), None);
        assert_eq!(file_kind("dial.blend"), None);
        assert_eq!(file_kind("xwing-miniatures.ttf"), Some("font"));
        assert!(is_font_key(FONT_FILES[0].0));
        assert!(is_font_key(FONT_FILES[1].0));
        assert!(!is_font_key("assets/dial/x.png"));
        assert!(is_base_key("assets/ships-v2/bases/small/front/rebel.png"));
        assert!(is_base_key("assets/ships-v2/bases/large/none/scum.png"));
        assert!(!is_base_key("assets/ships-v2/bases/huge/front/rebel.png"));
        assert!(!is_base_key("assets/ships-v2/bases/init/3.png"));
        assert!(!is_base_key("assets/ships-v2/basesx/small/a.png"));
        assert!(is_base_key("assets/ships-v2/bases/pegs/bwing.obj"));
        assert!(!is_base_key("assets/ships-v2/bases/pegs/huge.obj"));
        assert_eq!(
            icon_path("assets/ships-v2/small/btanr2ywing/Icon.png").as_deref(),
            Some("media/ships/btanr2ywing/icon.png")
        );
        assert!(icon_path("assets/ships-v2/huge/tridentclassassaultship/icon.png").is_none());
        assert!(icon_path("assets/ships-v2/small/../icon.png").is_none());
    }
}
