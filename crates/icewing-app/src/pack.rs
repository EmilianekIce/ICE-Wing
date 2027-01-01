//! Paczka i dane kart w użyciu: folder paczki (grafiki `media\`) i dane efektywne z magazynu.
//!
//! Kolejność szukania paczki: `--pack`, `pack\` obok exe, `%APPDATA%\ICE-Wing\packs\default\`,
//! `pack\` w folderze bieżącym (praca z repo). Dane kart nie są czytane z `pack\data\` wprost:
//! wybiera je magazyn (`icewing-update`, `data_update.rs`), a [`Pack::active`] trzyma wersję
//! obowiązującą teraz (własną albo na czas sesji: hosta, z zapisu). Brak paczki, `data\` albo
//! `media\` nie przerywa pracy: statki i karty dostają zamienniki.
//!
//! Grafiki i modele są w indeksie paczki pod kluczem bazowym rekordu (`xws` z danych), a listy
//! i skrypty mogą podać klucz YASB (alias): wyszukiwanie idzie przez dane.

#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use bevy::prelude::*;
use icewing_data::{BaseSize, CardCrop, Manifest, MediaIndex, PackData, Pilot};
use icewing_net::DataVersion;
use icewing_update::{Active, hex_to_bytes};

/// Skala i wysokość modelu, gdy manifest ich nie podaje (wartości z `icewing-pack build-media`).
const DEFAULT_MODEL_SCALE: f32 = 17.2945;
const DEFAULT_SHIP_HEIGHT_MM: f32 = 63.0;

/// Paczka (grafiki) i dane kart w użyciu.
#[derive(Resource)]
pub struct Pack {
    /// Folder paczki (bezwzględny); jest też katalogiem głównym assetów Bevy.
    pub dir: Option<PathBuf>,
    /// Magazyn migawek YASB pobranych po wydaniu paczki.
    pub store_dir: Option<PathBuf>,
    /// Dane kart obowiązujące teraz (dane efektywne). Zmieniają się tylko między sesjami.
    pub active: Arc<Active>,
    pub media: Option<MediaIndex>,
    /// Milimetry na jednostkę modelu `.glb`.
    pub model_scale: f32,
    /// Wysokość początku układu modelu statku nad matą w mm.
    pub ship_height_mm: f32,
    /// Skrót warstwy bazowej tej paczki (gość odtwarza wersję hosta z YASB tylko na równej bazie).
    pub base_hash: Option<[u8; 32]>,
}

impl Default for Pack {
    fn default() -> Self {
        Pack {
            dir: None,
            store_dir: None,
            active: no_data(),
            media: None,
            model_scale: DEFAULT_MODEL_SCALE,
            ship_height_mm: DEFAULT_SHIP_HEIGHT_MM,
            base_hash: None,
        }
    }
}

/// Próg grupy "High resolution" w wyborze maty: bok kwadratu używanego na stole (maty epickie
/// 2:1: środkowy kwadrat, czyli krótszy bok) w pikselach źródła.
pub const MAT_HIGH_RES_PX: u32 = 2048;

/// Mata z paczki: nazwa pliku z modu bez rozszerzenia, ścieżka w paczce i bok kwadratu
/// używanego na stole (`None`: stara paczka bez `image_sizes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatEntry {
    pub name: String,
    pub path: String,
    pub side: Option<u32>,
}

impl MatEntry {
    /// Grupa "High resolution" (bez wymiarów: zwykła).
    pub fn high_res(&self) -> bool {
        self.side.is_some_and(|s| s >= MAT_HIGH_RES_PX)
    }
}

/// Brak danych kart (statki testowe, `data_hash` z zer).
pub fn no_data() -> Arc<Active> {
    Arc::new(Active {
        data: None,
        data_hash: [0; 32],
        base_hash: [0; 32],
        yasb_sha: [0; 20],
        info: None,
        warnings: Vec::new(),
    })
}

/// Dane prosto z paczki, bez magazynu (gdy magazynu nie da się otworzyć).
#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn active_from(data: PackData) -> Arc<Active> {
    let m = &data.manifest;
    let data_hash = hex_to_bytes(&m.data_hash).unwrap_or([0; 32]);
    let base_hash = m
        .base_hash
        .as_deref()
        .and_then(hex_to_bytes)
        .unwrap_or(data_hash);
    Arc::new(Active {
        data_hash,
        base_hash,
        // Baza bez nakładki: `yasb` w manifeście paczki opisuje migawkę, nie te dane.
        yasb_sha: [0; 20],
        info: None,
        warnings: Vec::new(),
        data: Some(data),
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn has_manifest(dir: &Path) -> bool {
    dir.join("manifest.json").is_file()
}

/// Folder paczki według kolejności z dokumentacji.
#[cfg(not(target_arch = "wasm32"))]
pub fn locate(explicit: Option<&Path>) -> Result<Option<PathBuf>, String> {
    if let Some(p) = explicit {
        return if has_manifest(p) {
            Ok(Some(absolute(p)))
        } else {
            Err(format!("--pack {}: brak manifest.json", p.display()))
        };
    }
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        candidates.push(dir.join("pack"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        candidates.push(PathBuf::from(appdata).join("ICE-Wing/packs/default"));
    }
    candidates.push(PathBuf::from("pack"));
    Ok(candidates
        .into_iter()
        .find(|c| has_manifest(c))
        .map(|c| absolute(&c)))
}

#[cfg(not(target_arch = "wasm32"))]
fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

impl Pack {
    /// Indeks grafiki i parametry modeli z paczki; dane kart przychodzą gotowe z magazynu.
    pub fn new(dir: Option<PathBuf>, active: impl Into<Arc<Active>>) -> Self {
        let mut pack = Pack {
            dir: dir.clone(),
            active: active.into(),
            ..default()
        };
        let Some(dir) = dir else {
            info!("brak paczki: statki zastępcze, karty z tekstu");
            return pack;
        };
        // Parametry modeli z manifestu tej paczki (dane efektywne mogą pochodzić od hosta).
        #[cfg(target_arch = "wasm32")]
        use crate::web::read;
        #[cfg(not(target_arch = "wasm32"))]
        use std::fs::read;
        match read(dir.join("manifest.json"))
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice::<Manifest>(&b).map_err(|e| e.to_string()))
        {
            Ok(m) => {
                pack.base_hash = hex_to_bytes(m.base_hash.as_deref().unwrap_or(&m.data_hash));
                if let Some(m) = &m.media {
                    pack.model_scale = m.model_scale as f32;
                    pack.ship_height_mm = m.ship_height_mm as f32;
                }
            }
            Err(e) => warn!("manifest paczki {}: {e}", dir.display()),
        }
        match MediaIndex::load(&dir) {
            Ok(Some(m)) => pack.media = Some(m),
            Ok(None) => info!("paczka {} bez media: zamienniki grafik", dir.display()),
            Err(e) => warn!("media paczki {}: {e}; zamienniki grafik", dir.display()),
        }
        pack
    }

    /// Dane kart w użyciu (`None` = bez danych).
    pub fn data(&self) -> Option<&PackData> {
        self.active.data.as_ref()
    }

    /// Sesja zachowuje swoją wersję katalogu, także po zmianie aktywnej paczki.
    /// Nie kopiujemy list kart i programów zdolności przy zakładaniu stołu.
    pub fn squad_verifier(&self) -> Option<icewing_net::SquadVerifier> {
        self.data()?;
        let legacy = Arc::clone(&self.active);
        let campaign = Arc::clone(&self.active);
        let active = Arc::clone(&self.active);
        Some(
            icewing_net::SquadVerifier::new(move |squad| {
                active
                    .data
                    .as_ref()
                    .is_some_and(|data| icewing_data::squad::matches_pack(squad, data))
            })
            .with_campaign(move |battle, player, squad| {
                campaign.data.as_ref().is_some_and(|data| {
                    crate::game::solo::campaign::matches_squad(data, battle, player, squad)
                })
            })
            .with_legacy_campaign_pair(move |battle, host, guest| {
                legacy.data.as_ref().is_some_and(|data| {
                    crate::game::solo::campaign::matches_legacy_pair(data, battle, host, guest)
                })
            }),
        )
    }

    /// Wersja danych do `Hello` sesji.
    pub fn data_version(&self) -> DataVersion {
        DataVersion {
            data_hash: self.active.data_hash,
            base_hash: self.active.base_hash,
            yasb_sha: self.active.yasb_sha,
        }
    }

    /// Czy plik paczki (ścieżka względna z indeksu) istnieje.
    pub fn file_exists(&self, rel: &str) -> bool {
        #[cfg(target_arch = "wasm32")]
        return self
            .dir
            .as_ref()
            .is_some_and(|d| icewing_web_io::exists(d.join(rel)).unwrap_or(false));
        #[cfg(not(target_arch = "wasm32"))]
        self.dir.as_ref().is_some_and(|d| d.join(rel).is_file())
    }

    /// Pilot po kluczu bazowym albo aliasie YASB.
    pub fn pilot(&self, xws: &str) -> Option<&Pilot> {
        self.data()?.pilot(xws)
    }

    /// Klucz bazowy pilota (po nim są grafiki i modele); nieznany klucz zostaje bez zmian.
    pub fn pilot_key<'a>(&'a self, xws: &'a str) -> &'a str {
        self.pilot(xws).map_or(xws, |p| p.xws.as_str())
    }

    /// Klucz bazowy statku; nieznany klucz zostaje bez zmian.
    pub fn ship_key<'a>(&'a self, xws: &'a str) -> &'a str {
        self.data()
            .and_then(|d| d.ship(xws))
            .map_or(xws, |s| s.xws.as_str())
    }

    /// Bok bazy statku w mm (40/60/80) albo `None`, gdy statku nie ma w danych.
    pub fn base_mm(&self, ship: &str) -> Option<f32> {
        let s = self.data()?.ship(ship)?;
        Some(match s.size {
            BaseSize::Small => 40.0,
            BaseSize::Medium => 60.0,
            BaseSize::Large | BaseSize::Huge => 80.0,
        })
    }

    /// Model i tekstura statku (ścieżki względem paczki), tylko jeśli pliki istnieją.
    pub fn ship_visual(&self, ship: &str, pilot: Option<&str>) -> (Option<String>, Option<String>) {
        let Some(media) = &self.media else {
            return (None, None);
        };
        let ship = self.ship_key(ship);
        let pilot = pilot.map(|p| self.pilot_key(p));
        let model = pilot
            .and_then(|p| media.pilot_models.get(p))
            .or_else(|| media.ships.get(ship).map(|s| &s.model))
            .filter(|p| self.file_exists(p))
            .cloned();
        let tex_key = pilot
            .and_then(|p| self.pilot(p))
            .and_then(|p| p.model.as_ref())
            .and_then(|m| m.texture.as_deref());
        let texture = media
            .texture_for(ship, tex_key)
            .filter(|p| self.file_exists(p))
            .map(str::to_string);
        (model, texture)
    }

    /// Plik z indeksu grafiki po kluczu ścieżki w modzie (np. `assets/Items/InfiniteDice.obj`):
    /// ścieżka w paczce, jeśli plik istnieje.
    pub fn media_file(&self, key: &str) -> Option<String> {
        self.media
            .as_ref()?
            .files
            .get(key)
            .filter(|p| self.file_exists(p))
            .cloned()
    }

    /// Tekstura kości z modu (`media\dice\RedDice.jpg` / `GreenDice.jpg`), jeśli plik istnieje.
    /// Układ symboli na teksturze opisuje `dice3d::PACK_SLOTS`.
    pub fn dice_texture(&self, red: bool) -> Option<String> {
        let name = if red { "RedDice" } else { "GreenDice" };
        self.media
            .as_ref()?
            .files
            .get(&format!("assets/Items/{name}.jpg"))
            .filter(|p| self.file_exists(p))
            .cloned()
    }

    /// Maty z modu (`textures\Mats\<plik>` -> `media\mats\`), tylko istniejące pliki, z bokiem
    /// kwadratu używanego na stole (wymiary z `image_sizes` indeksu); najpierw maty
    /// standardowe (UI.7c).
    pub fn mats(&self) -> Vec<MatEntry> {
        let Some(m) = &self.media else {
            return Vec::new();
        };
        let mut out: Vec<MatEntry> = m
            .files
            .iter()
            .filter_map(|(k, p)| {
                let file = k.strip_prefix("assets/textures/Mats/")?;
                if file.contains('/') {
                    return None;
                }
                let name = file.rsplit_once('.').map_or(file, |(s, _)| s);
                self.file_exists(p).then(|| MatEntry {
                    name: name.to_string(),
                    path: p.clone(),
                    side: m.image_sizes.get(p).map(|[w, h]| *w.min(h)),
                })
            })
            .collect();
        out.sort_by_key(|e| (!e.name.starts_with("standard-"), e.name.clone()));
        out
    }

    /// Ścieżka obrazu karty pilota (po kluczu bazowym), jeśli plik istnieje.
    pub fn pilot_image(&self, xws: &str) -> Option<String> {
        self.card_image("pilots", self.pilot_key(xws))
    }

    /// Strona szarego panelu karty do przycięcia (D6, `media\index.json` `card_crops`; klucz
    /// jak w [`Pack::card_image`], strona B jako `<xws>-sideb`). `None`: bez przycinania (także
    /// stara paczka bez tego pola).
    pub fn card_crop(&self, kind: &str, xws: &str) -> Option<CardCrop> {
        self.media.as_ref()?.card_crop(kind, xws)
    }

    /// Ścieżka obrazu karty, jeśli plik istnieje.
    pub fn card_image(&self, kind: &str, xws: &str) -> Option<String> {
        self.media
            .as_ref()?
            .card(kind, xws)
            .filter(|p| self.file_exists(p))
            .map(str::to_string)
    }
}
