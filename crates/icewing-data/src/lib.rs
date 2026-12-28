//! icewing-data: schemat paczki danych i jej wczytywanie.
//!
//! Paczka to folder z `manifest.json` i podfolderem `data\` (format w `docs\pack-format.md`).
//! `data_hash` to blake3 z posortowanych plików `data\`; peery porównują go przy połączeniu.
//! Dane mogą żyć też tylko w pamięci (`DataFiles`): nakładka YASB (`overlay`) i magazyn
//! wersji pracują na plikach w pamięci zapisanych wspólnym pisarzem (`to_json_bytes`).

#![forbid(unsafe_code)]

pub mod abilities;
pub mod bundle;
pub mod overlay;
pub mod schema;
pub mod squad;
pub mod yasb;

pub use schema::*;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// Wersja formatu paczki zapisywana w `manifest.json`.
pub const PACK_FORMAT: u32 = 1;

pub const SHIPS_FILE: &str = "ships.json";
pub const PILOTS_FILE: &str = "pilots.json";
pub const UPGRADES_FILE: &str = "upgrades.json";
pub const CONDITIONS_FILE: &str = "conditions.json";
pub const DAMAGE_DECK_FILE: &str = "damage_deck.json";
pub const FACTIONS_FILE: &str = "factions.json";
pub const RULESETS_FILE: &str = "rulesets.json";
pub const OBSTACLES_FILE: &str = "obstacles.json";
/// Tabela aliasów kluczy YASB (plik opcjonalny).
pub const YASB_ALIASES_FILE: &str = "yasb_aliases.json";

#[derive(Debug)]
pub enum LoadError {
    Io(PathBuf, std::io::Error),
    Json(PathBuf, serde_json::Error),
    Format(u32),
    HashMismatch { manifest: String, actual: String },
    Invalid(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Io(p, e) => write!(f, "{}: {e}", p.display()),
            LoadError::Json(p, e) => write!(f, "{}: {e}", p.display()),
            LoadError::Format(v) => write!(
                f,
                "nieobsługiwany format paczki {v} (oczekiwany {PACK_FORMAT})"
            ),
            LoadError::HashMismatch { manifest, actual } => {
                write!(
                    f,
                    "data_hash niezgodny: manifest {manifest}, pliki {actual}"
                )
            }
            LoadError::Invalid(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// Pliki warstwy danych w pamięci: ścieżka względem `data\` (separator `/`) -> treść.
pub type DataFiles = BTreeMap<String, Vec<u8>>;

#[cfg(target_arch = "wasm32")]
use icewing_web_io::read;
#[cfg(not(target_arch = "wasm32"))]
use std::fs::read;

#[cfg(target_arch = "wasm32")]
pub fn data_files(data_dir: &Path) -> Result<Vec<String>, LoadError> {
    icewing_web_io::pack_entries(data_dir).map_err(|e| LoadError::Io(data_dir.to_owned(), e))
}

/// Lista plików `data\` (ścieżki względne z `/`), posortowana bajtowo.
#[cfg(not(target_arch = "wasm32"))]
pub fn data_files(data_dir: &Path) -> Result<Vec<String>, LoadError> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), LoadError> {
        let rd = std::fs::read_dir(dir).map_err(|e| LoadError::Io(dir.to_path_buf(), e))?;
        for entry in rd {
            let entry = entry.map_err(|e| LoadError::Io(dir.to_path_buf(), e))?;
            let path = entry.path();
            let ft = entry
                .file_type()
                .map_err(|e| LoadError::Io(path.clone(), e))?;
            if ft.is_dir() {
                walk(root, &path, out)?;
            } else if ft.is_file() {
                let rel = path.strip_prefix(root).map_err(|_| {
                    LoadError::Invalid(format!("ścieżka poza data: {}", path.display()))
                })?;
                let parts: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push(parts.join("/"));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(data_dir, data_dir, &mut out)?;
    out.sort();
    Ok(out)
}

/// Wczytuje wszystkie pliki folderu `data\` do pamięci.
pub fn read_data_files(data_dir: &Path) -> Result<DataFiles, LoadError> {
    let mut out = DataFiles::new();
    for rel in data_files(data_dir)? {
        let path = data_dir.join(&rel);
        let bytes = read(&path).map_err(|e| LoadError::Io(path.clone(), e))?;
        out.insert(rel, bytes);
    }
    Ok(out)
}

/// `data_hash`: blake3 z ciągu (ścieżka UTF-8, bajt 0, długość u64 LE, treść) po każdym pliku
/// `data\` w kolejności posortowanych ścieżek. Wynik jako 64 znaki hex.
pub fn data_hash(data_dir: &Path) -> Result<String, LoadError> {
    Ok(data_hash_of_files(&read_data_files(data_dir)?))
}

/// `data_hash` plików w pamięci, ten sam algorytm co [`data_hash`] (`BTreeMap<String, _>`
/// ma kolejność bajtową ścieżek, jak posortowana lista z [`data_files`]).
pub fn data_hash_of_files(files: &DataFiles) -> String {
    let mut h = blake3::Hasher::new();
    for (rel, bytes) in files {
        h.update(rel.as_bytes());
        h.update(&[0]);
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    }
    h.finalize().to_hex().to_string()
}

/// Kanoniczny zapis pliku JSON paczki: `serde_json` z wcięciami i `\n` na końcu.
/// Jedyny pisarz plików `data\` (build-data, nakładka, magazyn wersji).
pub fn to_json_bytes<T: serde::Serialize>(v: &T) -> Vec<u8> {
    // Typy paczki mają tylko klucze tekstowe, więc zapis nie może zawieść.
    let mut s = serde_json::to_vec_pretty(v).expect("serializacja typów paczki");
    s.push(b'\n');
    s
}

/// Eksport tej samej geometrii, którą odtwarzanie stosuje bez paczki.
/// Starsze paczki nie mają pliku. Jeśli jest, musi pasować do tej wersji reguł.
pub fn obstacle_file() -> &'static [u8] {
    use icewing_core::geometry::{Pose, obstacle::CATALOG};
    static BYTES: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
        let mut table = BTreeMap::new();
        for def in CATALOG {
            let outline: Vec<_> = def
                .outline(Pose::default())
                .iter()
                .map(|p| [p.x, p.y])
                .collect();
            table.insert(
                def.xws,
                serde_json::json!({
                    "kind": def.kind,
                    "model": def.model,
                    "mm_per_unit": def.mm_per_unit(),
                    "outline_mm": outline,
                    "parts": def.part_indices(),
                }),
            );
        }
        to_json_bytes(&table)
    });
    &BYTES
}

/// Aliasy kluczy (pole `aliases` rekordów i tabela `yasb_aliases.json`): alias -> klucz bazowy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct AliasIndex {
    ships: BTreeMap<String, String>,
    pilots: BTreeMap<String, String>,
    upgrades: BTreeMap<String, String>,
    conditions: BTreeMap<String, String>,
}

pub use abilities::{ABILITIES_FILE, ABILITY_SPECS_FILE};

/// Cała warstwa danych paczki w pamięci.
///
/// Pola są publiczne; po zmianie list trzeba wywołać [`PackData::reindex`], inaczej wyszukiwanie
/// po aliasach może nie znaleźć rekordu (złego rekordu nie zwróci, bo indeks trzyma klucze).
#[derive(Clone, Debug)]
pub struct PackData {
    pub manifest: Manifest,
    pub ships: Vec<Ship>,
    pub pilots: Vec<Pilot>,
    pub upgrades: Vec<Upgrade>,
    pub conditions: Vec<Condition>,
    pub damage_deck: DamageDeck,
    pub factions: Vec<Faction>,
    pub rulesets: Rulesets,
    /// Zestawy punktów po `id`.
    pub points: BTreeMap<String, PointsSet>,
    /// `yasb_aliases.json`, jeśli paczka go ma.
    pub yasb_aliases: Option<YasbAliases>,
    /// Bajty `abilities.json` (zdolności klikalne i manewry zamienne, krok 10c.4), jeśli paczka
    /// go ma. Trzymane w całości, żeby `to_files` dało te same bajty (i `data_hash`) także wtedy,
    /// gdy część wpisów jest zła; wpisy czyta [`PackData::reindex`] pojedynczo.
    pub abilities: Option<Vec<u8>>,
    /// Bajty `ability_specs.json` (programy kart silnika zdolności v2, krok P.13.7), jeśli paczka
    /// go ma; trzymane w całości (jak `abilities`), wpisy czyta [`PackData::reindex`] pojedynczo.
    pub ability_specs: Option<Vec<u8>>,
    has_obstacles: bool,
    index: AliasIndex,
    /// Odczytane wpisy `abilities` (przebudowa w [`PackData::reindex`]).
    ability_index: abilities::Parsed,
    /// Odczytane wpisy `ability_specs` i klucze zdolności statków (przebudowa w `reindex`).
    spec_index: abilities::SpecIndex,
    ship_keys: BTreeMap<(String, String), String>,
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, LoadError> {
    let bytes = read(path).map_err(|e| LoadError::Io(path.to_path_buf(), e))?;
    serde_json::from_slice(&bytes).map_err(|e| LoadError::Json(path.to_path_buf(), e))
}

fn file_json<T: serde::de::DeserializeOwned>(
    files: &DataFiles,
    name: &str,
) -> Result<T, LoadError> {
    let path = PathBuf::from("data").join(name);
    let bytes = files.get(name).ok_or_else(|| {
        LoadError::Io(
            path.clone(),
            std::io::Error::new(std::io::ErrorKind::NotFound, "brak pliku"),
        )
    })?;
    serde_json::from_slice(bytes).map_err(|e| LoadError::Json(path, e))
}

fn find_by_xws<'a, T>(items: &'a [T], xws: &str, key: impl Fn(&T) -> &str) -> Option<&'a T> {
    items
        .binary_search_by(|x| key(x).cmp(xws))
        .ok()
        .map(|i| &items[i])
}

fn check_sorted<T>(items: &[T], key: impl Fn(&T) -> &str, what: &str) -> Result<(), LoadError> {
    for w in items.windows(2) {
        if key(&w[0]) >= key(&w[1]) {
            return Err(LoadError::Invalid(format!(
                "{what}: lista nieposortowana lub zdublowany xws przy '{}'",
                key(&w[1])
            )));
        }
    }
    Ok(())
}

/// Rekord z kluczem i aliasami (do budowy indeksu).
trait Keyed {
    fn key(&self) -> &str;
    fn alias_list(&self) -> &[String];
}

macro_rules! keyed {
    ($($t:ty),*) => {$(
        impl Keyed for $t {
            fn key(&self) -> &str {
                &self.xws
            }
            fn alias_list(&self) -> &[String] {
                &self.aliases
            }
        }
    )*};
}
keyed!(Ship, Pilot, Upgrade, Condition);

/// Indeks aliasów jednego rodzaju kart. Alias równy kluczowi innego rekordu, wskazujący
/// nieznany rekord albo dwa różne rekordy to błąd.
fn alias_map<T: Keyed>(
    items: &[T],
    table: Option<&BTreeMap<String, String>>,
    what: &str,
) -> Result<BTreeMap<String, String>, LoadError> {
    let exists = |k: &str| find_by_xws(items, k, |x| x.key()).is_some();
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let pairs = items
        .iter()
        .flat_map(|it| it.alias_list().iter().map(move |a| (a.as_str(), it.key())))
        .chain(
            table
                .into_iter()
                .flatten()
                .map(|(a, t)| (a.as_str(), t.as_str())),
        );
    for (alias, target) in pairs {
        if alias == target {
            continue;
        }
        if exists(alias) {
            return Err(LoadError::Invalid(format!(
                "{what}: alias '{alias}' rekordu '{target}' jest kluczem innego rekordu"
            )));
        }
        if !exists(target) {
            return Err(LoadError::Invalid(format!(
                "{what}: alias '{alias}' wskazuje nieznany rekord '{target}'"
            )));
        }
        match out.get(alias) {
            Some(prev) if prev != target => {
                return Err(LoadError::Invalid(format!(
                    "{what}: alias '{alias}' wskazuje '{prev}' i '{target}'"
                )));
            }
            Some(_) => {}
            None => {
                out.insert(alias.to_string(), target.to_string());
            }
        }
    }
    Ok(out)
}

fn find_aliased<'a, T: Keyed>(
    items: &'a [T],
    index: &BTreeMap<String, String>,
    xws: &str,
) -> Option<&'a T> {
    find_by_xws(items, xws, |x| x.key()).or_else(|| {
        let k = index.get(xws)?;
        find_by_xws(items, k, |x| x.key())
    })
}

impl MediaIndex {
    /// Wczytuje `media/index.json`; `Ok(None)`, gdy paczka nie ma warstwy grafiki.
    pub fn load(pack_dir: &Path) -> Result<Option<MediaIndex>, LoadError> {
        let path = pack_dir.join(MEDIA_INDEX_FILE);
        #[cfg(not(target_arch = "wasm32"))]
        let present = path.is_file();
        #[cfg(target_arch = "wasm32")]
        let present = icewing_web_io::exists(&path).map_err(|e| LoadError::Io(path.clone(), e))?;
        if !present {
            return Ok(None);
        }
        let index: MediaIndex = read_json(&path)?;
        if index.format != MEDIA_FORMAT {
            return Err(LoadError::Invalid(format!(
                "{}: nieobsługiwany format {} (oczekiwany {MEDIA_FORMAT})",
                path.display(),
                index.format
            )));
        }
        Ok(Some(index))
    }
}

impl PackData {
    /// Wczytuje paczkę z folderu (z `manifest.json` i `data\`) i sprawdza `data_hash`.
    pub fn load(pack_dir: &Path) -> Result<PackData, LoadError> {
        let manifest: Manifest = read_json(&pack_dir.join("manifest.json"))?;
        if manifest.format != PACK_FORMAT {
            return Err(LoadError::Format(manifest.format));
        }
        let files = read_data_files(&pack_dir.join("data"))?;
        PackData::from_files(manifest, &files)
    }

    /// Dane z plików w pamięci; te same kontrole co [`PackData::load`] (format, `data_hash`
    /// równy skrótowi plików, walidacja).
    pub fn from_files(manifest: Manifest, files: &DataFiles) -> Result<PackData, LoadError> {
        if manifest.format != PACK_FORMAT {
            return Err(LoadError::Format(manifest.format));
        }
        let actual = data_hash_of_files(files);
        if actual != manifest.data_hash {
            return Err(LoadError::HashMismatch {
                manifest: manifest.data_hash.clone(),
                actual,
            });
        }
        let rulesets: Rulesets = file_json(files, RULESETS_FILE)?;
        let mut points = BTreeMap::new();
        for r in &rulesets.rulesets {
            let set: PointsSet = file_json(files, &r.points)?;
            if set.id != r.id {
                return Err(LoadError::Invalid(format!(
                    "{}: id '{}' zamiast '{}'",
                    r.points, set.id, r.id
                )));
            }
            points.insert(r.id.clone(), set);
        }
        if !points.contains_key(&rulesets.default) {
            return Err(LoadError::Invalid(format!(
                "domyślny zestaw '{}' nie istnieje",
                rulesets.default
            )));
        }
        let yasb_aliases = if files.contains_key(YASB_ALIASES_FILE) {
            Some(file_json(files, YASB_ALIASES_FILE)?)
        } else {
            None
        };
        let abilities = files.get(ABILITIES_FILE).cloned();
        let ability_specs = files.get(ABILITY_SPECS_FILE).cloned();
        let obstacles = files.get(OBSTACLES_FILE);
        if obstacles.is_some_and(|bytes| bytes != obstacle_file()) {
            return Err(LoadError::Invalid(format!(
                "{OBSTACLES_FILE}: geometria niezgodna z wersją gry"
            )));
        }
        let mut pack = PackData {
            manifest,
            ships: file_json(files, SHIPS_FILE)?,
            pilots: file_json(files, PILOTS_FILE)?,
            upgrades: file_json(files, UPGRADES_FILE)?,
            conditions: file_json(files, CONDITIONS_FILE)?,
            damage_deck: file_json(files, DAMAGE_DECK_FILE)?,
            factions: file_json(files, FACTIONS_FILE)?,
            rulesets,
            points,
            yasb_aliases,
            abilities,
            ability_specs,
            has_obstacles: obstacles.is_some(),
            index: AliasIndex::default(),
            ability_index: abilities::Parsed::default(),
            spec_index: abilities::SpecIndex::default(),
            ship_keys: BTreeMap::new(),
        };
        pack.reindex()?;
        Ok(pack)
    }

    /// Pliki `data\` zapisane kanonicznie ([`to_json_bytes`]). Zestawy punktów trafiają pod
    /// ścieżki z `rulesets.json`, `yasb_aliases.json` tylko wtedy, gdy tabela istnieje.
    /// Dla plików zapisanych tym samym pisarzem `to_files(from_files(x)) == x`.
    pub fn to_files(&self) -> DataFiles {
        let mut out = DataFiles::new();
        out.insert(SHIPS_FILE.into(), to_json_bytes(&self.ships));
        out.insert(PILOTS_FILE.into(), to_json_bytes(&self.pilots));
        out.insert(UPGRADES_FILE.into(), to_json_bytes(&self.upgrades));
        out.insert(CONDITIONS_FILE.into(), to_json_bytes(&self.conditions));
        out.insert(DAMAGE_DECK_FILE.into(), to_json_bytes(&self.damage_deck));
        out.insert(FACTIONS_FILE.into(), to_json_bytes(&self.factions));
        out.insert(RULESETS_FILE.into(), to_json_bytes(&self.rulesets));
        for r in &self.rulesets.rulesets {
            if let Some(set) = self.points.get(&r.id) {
                out.insert(r.points.clone(), to_json_bytes(set));
            }
        }
        if let Some(a) = &self.yasb_aliases {
            out.insert(YASB_ALIASES_FILE.into(), to_json_bytes(a));
        }
        if let Some(a) = &self.abilities {
            out.insert(ABILITIES_FILE.into(), a.clone());
        }
        if let Some(a) = &self.ability_specs {
            out.insert(ABILITY_SPECS_FILE.into(), a.clone());
        }
        if self.has_obstacles {
            out.insert(OBSTACLES_FILE.into(), obstacle_file().to_vec());
        }
        out
    }

    /// Kontrola spójności: listy posortowane po `xws` bez powtórzeń, piloci na znanych statkach,
    /// aliasy (pola `aliases` i tabela) jednoznaczne i bez kolizji z kluczami.
    pub fn validate(&self) -> Result<(), LoadError> {
        self.build_index().map(|_| ())
    }

    /// [`PackData::validate`] i przebudowa indeksu aliasów (wołać po zmianie list).
    pub fn reindex(&mut self) -> Result<(), LoadError> {
        self.index = self.build_index()?;
        self.ability_index = self
            .abilities
            .as_ref()
            .map(|b| abilities::parse_bytes(b))
            .unwrap_or_default();
        self.spec_index = self
            .ability_specs
            .as_ref()
            .map(|b| abilities::parse_specs_bytes(b))
            .unwrap_or_default();
        self.ship_keys = abilities::ship_ability_groups(&self.pilots)
            .into_iter()
            .map(|g| ((g.name, g.text), g.key))
            .collect();
        Ok(())
    }

    /// Wpisy `ability_specs.json` po wczytaniu (`Same` rozwiązane).
    pub fn ability_specs(&self) -> &abilities::SpecIndex {
        &self.spec_index
    }

    /// Wpisy `ability_specs.json` odrzucone przy wczytaniu (zły program, `Same` bez celu ...).
    pub fn ability_spec_warnings(&self) -> &[String] {
        &self.spec_index.warnings
    }

    fn program_of<'a>(
        map: &'a BTreeMap<String, icewing_core::ability::SpecEntry>,
        key: &str,
    ) -> Option<&'a icewing_core::ability::CardProgram> {
        match map.get(key) {
            Some(icewing_core::ability::SpecEntry::Program(p)) => Some(p),
            _ => None,
        }
    }

    /// Program pilota (klucz bazowy albo alias YASB); `None` = bez programu albo `None("powód")`.
    pub fn pilot_program(&self, xws: &str) -> Option<&icewing_core::ability::CardProgram> {
        let key = self.pilot(xws).map_or(xws, |p| p.xws.as_str());
        Self::program_of(&self.spec_index.pilots, key)
    }

    /// Program zdolności statku o danej nazwie i tekście (pole `ship_ability` pilota).
    pub fn ship_program(
        &self,
        name: &str,
        text: &str,
    ) -> Option<&icewing_core::ability::CardProgram> {
        let key = self
            .ship_keys
            .get(&(name.to_string(), abilities::normalize_text(text)))?;
        Self::program_of(&self.spec_index.ship_abilities, key)
    }

    /// Program ulepszenia; `side_b`: strona B karty dwustronnej (klucz `<xws>-sideb`).
    pub fn upgrade_program(
        &self,
        xws: &str,
        side_b: bool,
    ) -> Option<&icewing_core::ability::CardProgram> {
        let key = self.upgrade(xws).map_or(xws, |u| u.xws.as_str());
        if side_b {
            let k = format!("{key}{}", abilities::SIDE_B_SUFFIX);
            Self::program_of(&self.spec_index.upgrades, &k)
        } else {
            Self::program_of(&self.spec_index.upgrades, key)
        }
    }

    /// Program karty stanu albo urządzenia (klucz bazowy albo alias YASB).
    pub fn extra_program(&self, xws: &str) -> Option<&icewing_core::ability::CardProgram> {
        let key = self.condition(xws).map_or(xws, |c| c.xws.as_str());
        Self::program_of(&self.spec_index.conditions, key)
            .or_else(|| Self::program_of(&self.spec_index.devices, key))
    }

    /// Wpisy `abilities.json` odrzucone przy wczytaniu (zły kod manewru, nieznany żeton ...).
    pub fn ability_warnings(&self) -> &[String] {
        &self.ability_index.warnings
    }

    /// Zdolności i manewry zamienne pilota (klucz bazowy albo alias YASB).
    pub fn pilot_abilities(&self, xws: &str) -> Option<&abilities::CardSet> {
        let key = self.pilot(xws).map_or(xws, |p| p.xws.as_str());
        self.ability_index.pilots.get(key)
    }

    /// Zdolności i manewry zamienne ulepszenia; `side_b`: strona B karty dwustronnej
    /// (klucz `<xws>-sideb`).
    pub fn upgrade_abilities(&self, xws: &str, side_b: bool) -> Option<&abilities::CardSet> {
        let key = self.upgrade(xws).map_or(xws, |u| u.xws.as_str());
        if side_b {
            let k = format!("{key}{}", abilities::SIDE_B_SUFFIX);
            self.ability_index.upgrades.get(&k)
        } else {
            self.ability_index.upgrades.get(key)
        }
    }

    fn build_index(&self) -> Result<AliasIndex, LoadError> {
        check_sorted(&self.ships, |s| &s.xws, SHIPS_FILE)?;
        check_sorted(&self.pilots, |p| &p.xws, PILOTS_FILE)?;
        check_sorted(&self.upgrades, |u| &u.xws, UPGRADES_FILE)?;
        check_sorted(&self.conditions, |c| &c.xws, CONDITIONS_FILE)?;
        for p in &self.pilots {
            if find_by_xws(&self.ships, &p.ship, |s| &s.xws).is_none() {
                return Err(LoadError::Invalid(format!(
                    "pilot '{}': nieznany statek '{}'",
                    p.xws, p.ship
                )));
            }
        }
        let t = self.yasb_aliases.as_ref();
        Ok(AliasIndex {
            ships: alias_map(&self.ships, t.map(|t| &t.ships), SHIPS_FILE)?,
            pilots: alias_map(&self.pilots, t.map(|t| &t.pilots), PILOTS_FILE)?,
            upgrades: alias_map(&self.upgrades, t.map(|t| &t.upgrades), UPGRADES_FILE)?,
            conditions: alias_map(&self.conditions, t.map(|t| &t.conditions), CONDITIONS_FILE)?,
        })
    }

    /// Statek po kluczu bazowym albo aliasie YASB.
    pub fn ship(&self, xws: &str) -> Option<&Ship> {
        find_aliased(&self.ships, &self.index.ships, xws)
    }

    /// Pilot po kluczu bazowym albo aliasie YASB.
    pub fn pilot(&self, xws: &str) -> Option<&Pilot> {
        find_aliased(&self.pilots, &self.index.pilots, xws)
    }

    /// Ulepszenie po kluczu bazowym albo aliasie YASB.
    pub fn upgrade(&self, xws: &str) -> Option<&Upgrade> {
        find_aliased(&self.upgrades, &self.index.upgrades, xws)
    }

    /// Stan po kluczu bazowym albo aliasie YASB.
    pub fn condition(&self, xws: &str) -> Option<&Condition> {
        find_aliased(&self.conditions, &self.index.conditions, xws)
    }

    /// Zestaw punktów po `id`; `None` daje zestaw domyślny.
    pub fn points_set(&self, id: Option<&str>) -> Option<&PointsSet> {
        self.points.get(id.unwrap_or(&self.rulesets.default))
    }
}
