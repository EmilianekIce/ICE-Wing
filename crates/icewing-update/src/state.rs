//! `state.json` magazynu: stan aktualizacji i lista wersji.

use icewing_data::overlay::YasbCounts;
use serde::{Deserialize, Serialize};

/// Nazwa pliku stanu w folderze magazynu.
pub const STATE_FILE: &str = "state.json";
/// Wersja schematu `state.json`.
pub const STATE_SCHEMA: u32 = 1;
/// Podnieść, gdy te same źródła i baza zaczynają dawać inny wynik nakładki.
/// Poprzednie magazyny bez znacznika mają wartość 0.
pub(crate) const OVERLAY_REVISION: u32 = 1;

/// Skąd wersja pochodzi.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Z paczki: `overlay(baza, pack\yasb\<sha>\)` albo sama baza.
    Bundled,
    /// Z GitHuba przy sprawdzaniu `master`.
    Github,
    /// Wersja hosta (pobrana z YASB po SHA hosta albo przyjęta jako blok danych).
    Host,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Bundled => "bundled",
            Origin::Github => "github",
            Origin::Host => "host",
        }
    }
}

/// Liczby rekordów YASB wersji (próg "90% poprzedniej" w kontroli wersji).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub ships: usize,
    pub pilots: usize,
    pub upgrades: usize,
    pub conditions: usize,
}

impl From<YasbCounts> for Counts {
    fn from(c: YasbCounts) -> Self {
        Counts {
            ships: c.ships,
            pilots: c.pilots,
            upgrades: c.upgrades,
            conditions: c.conditions,
        }
    }
}

impl From<Counts> for YasbCounts {
    fn from(c: Counts) -> Self {
        YasbCounts {
            ships: c.ships,
            pilots: c.pilots,
            upgrades: c.upgrades,
            conditions: c.conditions,
        }
    }
}

/// Jedna wersja danych efektywnych w magazynie (`versions\<data_hash>\`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionInfo {
    pub data_hash: String,
    pub base_hash: String,
    #[serde(default)]
    pub overlay_revision: u32,
    /// Commit YASB; `None` = sama warstwa bazowa.
    #[serde(default)]
    pub yasb_sha: Option<String>,
    #[serde(default)]
    pub yasb_content_hash: Option<String>,
    #[serde(default)]
    pub xwa_version: Option<String>,
    pub origin: Origin,
    /// Czas uniksowy (s).
    pub created: u64,
    /// Czas uniksowy (s).
    pub last_used: u64,
    #[serde(default)]
    pub yasb_counts: Option<Counts>,
}

/// Treść `state.json`. Czasy jako sekundy uniksowe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub schema: u32,
    /// Ostatnie udane sprawdzenie `master` (próg 10 minut).
    #[serde(default)]
    pub last_check: Option<u64>,
    /// Ostatni znany SHA `master` (przyjęty albo o treści znanej wersji).
    #[serde(default)]
    pub head_sha: Option<String>,
    /// Skrót treści źródeł YASB spod `head_sha`. Wersja o tej treści (i bazie bieżącej paczki)
    /// wygrywa przy starcie z innymi wersjami tej samej bazy.
    #[serde(default)]
    pub head_content: Option<String>,
    /// SHA odrzucone przez kontrolę wersji (nie są pobierane drugi raz).
    #[serde(default)]
    pub rejected: Vec<String>,
    /// Wersja przypięta ręcznie (`data_hash`).
    #[serde(default)]
    pub pinned: Option<String>,
    #[serde(default)]
    pub versions: Vec<VersionInfo>,
}

impl Default for State {
    fn default() -> Self {
        State {
            schema: STATE_SCHEMA,
            last_check: None,
            head_sha: None,
            head_content: None,
            rejected: Vec::new(),
            pinned: None,
            versions: Vec::new(),
        }
    }
}

impl State {
    pub fn version(&self, data_hash: &str) -> Option<&VersionInfo> {
        self.versions.iter().find(|v| v.data_hash == data_hash)
    }

    /// Dopisuje wersję albo uzupełnia istniejącą (ta sama treść pod tym samym skrótem):
    /// `last_used` rośnie, pochodzenie `host` ustępuje własnemu, puste pola są uzupełniane.
    pub(crate) fn upsert(&mut self, info: VersionInfo) -> VersionInfo {
        if let Some(v) = self
            .versions
            .iter_mut()
            .find(|v| v.data_hash == info.data_hash)
        {
            v.last_used = v.last_used.max(info.last_used);
            if info.origin != Origin::Host {
                v.overlay_revision = info.overlay_revision;
            }
            if v.origin == Origin::Host && info.origin != Origin::Host {
                v.origin = info.origin;
            }
            if v.yasb_sha.is_none() {
                v.yasb_sha = info.yasb_sha;
            }
            if v.yasb_content_hash.is_none() {
                v.yasb_content_hash = info.yasb_content_hash;
            }
            if v.xwa_version.is_none() {
                v.xwa_version = info.xwa_version;
            }
            if v.yasb_counts.is_none() {
                v.yasb_counts = info.yasb_counts;
            }
            return v.clone();
        }
        self.versions.push(info.clone());
        info
    }

    /// Porządek zapisu: wersje po (`created`, `data_hash`) bez powtórzeń, `rejected` posortowane.
    pub(crate) fn normalize(&mut self) {
        self.schema = STATE_SCHEMA;
        self.versions
            .sort_by(|a, b| (a.created, &a.data_hash).cmp(&(b.created, &b.data_hash)));
        let mut seen = std::collections::BTreeSet::new();
        self.versions.retain(|v| seen.insert(v.data_hash.clone()));
        self.rejected.sort();
        self.rejected.dedup();
        if let Some(p) = &self.pinned
            && self.version(p).is_none()
        {
            self.pinned = None;
        }
    }
}
