//! Dane kart w aplikacji (PLAN.md, krok 8b.5): magazyn wersji (`icewing-update`), sprawdzanie
//! YASB w tle, wersja na czas sesji i ustawienia.
//!
//! - Start: `Store::startup` bez sieci wybiera wersję własną ([`CardData::own`]); okno
//!   otwiera się z nią od razu.
//! - Tło: `spawn_check` przy każdym starcie (chyba że wyłączone: ustawienie, `--offline`,
//!   `--script`/`--screenshot`, brak paczki albo magazynu). Wynik odbierany co klatkę bez
//!   blokowania. Nowa wersja poza grą wchodzi od razu, w trakcie gry po jej końcu.
//! - Sesja: host gra na wersji własnej albo z zapisu; gość na `DataNeeded` bierze wersję
//!   hosta z magazynu, inaczej pobiera ją z YASB po SHA (wątek tła, limit 10 s), inaczej gra
//!   nie rusza (czytelny komunikat). Danych kart nie przesyłamy przez sesję.
//! - Dane w [`Pack::active`] zmieniają się tylko na początku i na końcu sesji.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use bevy::prelude::*;
use icewing_core::save::SaveFile;
use icewing_core::state::Digest;
#[cfg(not(target_arch = "wasm32"))]
use icewing_data::PackData;
use icewing_net::{DataVersion, Session};
use icewing_update::{Active, Store, StoreError, UpdateOutcome, VersionInfo, to_hex};
#[cfg(not(target_arch = "wasm32"))]
use icewing_update::{spawn_check, spawn_fetch_exact};
use serde::{Deserialize, Serialize};

use crate::game::{Game, TOAST_SECONDS, Toast, poll_sessions};
#[cfg(not(target_arch = "wasm32"))]
use crate::pack::active_from;
use crate::pack::{Pack, no_data};
use crate::text::{self as t, LineKind};

/// Limit czasu pobrania wersji hosta z YASB.
#[cfg(not(target_arch = "wasm32"))]
pub const FETCH_LIMIT: Duration = Duration::from_secs(10);
/// Ustawienia w folderze profilu.
const SETTINGS_FILE: &str = "settings.ron";

/// Ustawienia aplikacji zapisywane w profilu (`settings.ron`; PLAN.md D9). Zasób Bevy, zapis
/// przy każdej zmianie (`ui2::settings`); w trybie `--script`/`--screenshot` pliku się nie czyta
/// ani nie pisze. Nowe pola na końcu, każde z wartością domyślną (stary plik z samym
/// `check_updates` czyta się dalej).
#[derive(Resource, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct AppSettings {
    /// "Check for card data updates at startup" (domyślnie włączone).
    pub check_updates: bool,
    /// Nazwa gracza; pusta = zapytaj na ekranie startowym (do przeciwnika idzie `Player`).
    pub player_name: String,
    /// Dodatkowa zakładka dziennika obok czatu, domyślnie schowana.
    pub show_journal: bool,
    /// `Diagnostics and network`: dane techniczne i sieć (D2).
    pub advanced: bool,
    /// Karty statku po najechaniu kursorem na statek (klawisz `H`).
    pub hover_cards: bool,
    /// Animacje interfejsu i stołu, w tym lot bez trzpieni.
    pub animations: bool,
    /// Skala interfejsu w procentach; 0 = automatycznie z wysokości okna ([`auto_scale_pct`]).
    pub ui_scale_pct: u16,
    /// Gracz odpowiedział na pytanie o samouczek lub widział ściągę w starszej wersji.
    pub seen_help: bool,
    /// Po ustawieniu tarczy w planowaniu wybór sam przechodzi na następny własny statek bez
    /// tarczy (U2, odpowiedź użytkownika 2026-12-02).
    pub auto_next_dial: bool,
    /// Grafika sceny (UI.7b; tu tylko miejsce w pliku).
    pub graphics: GraphicsSettings,
    /// Grafika maty (UI.7c): nazwa pliku z modu bez rozszerzenia (np.
    /// `standard-02-dark-blue-nebula`), [`MAT_STARS`] = mata z gwiazdami bez grafiki, pusty =
    /// domyślna. Gość widzi matę hosta przez czas sesji, bez zapisu jej w swoim profilu.
    pub mat: String,
    /// Okno aplikacji przy następnym starcie (zapamiętywane samo, `ui2::settings::track_window`).
    pub window: WindowSettings,
    /// Wygląd kości 3D (krok 12b.7): typ kości ataku i obrony z modu. Tylko lokalnie.
    pub dice: DiceSettings,
    pub card_view: CardView,
    /// Niezależnie od danych kart. Instalacja tylko w wydaniach z funkcją self-update.
    pub auto_update_app: bool,
    /// Poziomy lokalne w procentach. Zero wycisza całą grupę.
    pub table_volume: u8,
    pub ui_volume: u8,
    pub master_volume: u8,
    /// Nowe grupy przejmują poziom stołu ze starszego profilu.
    pub bomb_volume: Option<u8>,
    pub dice_volume: Option<u8>,
    pub token_volume: Option<u8>,
    pub camera_controls: CameraControls,
    /// Local pacing only. Both players still use the same match clock.
    pub bot_pace: BotPace,
    /// Etykiety przy modelach. Wyłącznie lokalnie, także dla statków przeciwnika.
    pub ship_labels: ShipLabels,
    pub layout: TableLayout,
    pub layout_slot: LayoutSlot,
    /// Tylko nieaktywne układy. Aktywny używa też pola show_journal ze starszych profili.
    pub other_layouts: std::collections::BTreeMap<LayoutSlot, (TableLayout, bool)>,
    /// Główny przełącznik podglądów. Stara nazwa dla zgodności z profilami.
    pub zoom_cards_on_hover: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum LayoutSlot {
    #[default]
    One,
    Two,
    Three,
}

impl LayoutSlot {
    pub fn initial(self) -> TableLayout {
        let mut layout = TableLayout::default();
        match self {
            Self::One => {
                layout.queue = QueueMode::Full;
                // Normalized desktop panel bounds from the Layout 1 preview.
                layout.positions = [
                    None,
                    Some([1610, 670, 6290, 1040]),
                    None,
                    Some([0, 900, 1590, 4900]),
                    Some([0, 6500, 1280, 3500]),
                    Some([8000, 670, 2000, 5600]),
                    Some([4800, 9060, 5200, 940]),
                    Some([4800, 6400, 5200, 2550]),
                ];
            }
            Self::Two => layout.cards_left = true,
            Self::Three => {
                layout.queue = QueueMode::Compact;
                layout.hide_cards = true;
                layout.hide_opponent = true;
            }
        }
        layout
    }
}

impl AppSettings {
    pub fn select_layout(&mut self, slot: LayoutSlot) {
        if self.layout_slot == slot {
            return;
        }
        self.other_layouts
            .insert(self.layout_slot, (self.layout, self.show_journal));
        (self.layout, self.show_journal) = self
            .other_layouts
            .remove(&slot)
            .unwrap_or_else(|| (slot.initial(), false));
        self.layout_slot = slot;
    }
}

/// Preferencje komputera. Układ dotykowy ma własną nawigację.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct TableLayout {
    /// User rectangles in ten-thousandths of the viewport, one per panel.
    pub positions: [Option<[u16; 4]>; 8],
    pub cards_left: bool,
    pub hide_cards: bool,
    pub hide_opponent: bool,
    pub collapse_console: bool,
    pub queue: QueueMode,
    pub side_dice: bool,
    pub wide_console: bool,
    pub compact_chat: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QueueMode {
    #[default]
    Auto,
    Full,
    Compact,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct ShipLabels {
    pub enabled: bool,
    pub initiative: bool,
    pub hull: bool,
    pub shields: bool,
    pub turret: bool,
    pub dial: bool,
}

impl Default for ShipLabels {
    fn default() -> Self {
        Self {
            enabled: true,
            initiative: true,
            hull: true,
            shields: true,
            turret: true,
            dial: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct BotPace {
    pub manual: bool,
}

/// Lokalny układ sterowania kamerą i kolidujących skrótów gry.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraControls {
    #[default]
    Tts,
    Orbit,
}

/// Lokalny wygląd doku. Powiększenie zawsze pokazuje całą kartę.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardView {
    Names,
    Descriptions,
    #[default]
    Original,
}

/// Typ (skórka) kości 3D z modu TTS. Kości "Infinite" modu (`InfiniteDice.obj`, zaokrąglony
/// ośmiościan) z teksturą wg typu; `Crystal` to osobny model `GlitterDice.obj` (przezroczysta
/// kość z brokatem i wypukłymi symbolami), w modzie tylko kość ataku.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiceSkin {
    /// Czerwona / zielona (`Base Red`, `Base Green`).
    #[default]
    Standard,
    Black,
    White,
    /// Złota kość ataku, srebrna kość obrony.
    Metal,
    Marbled,
    Glitter,
    /// Tylko kość ataku; dla obrony jak `Glitter`.
    Crystal,
}

impl DiceSkin {
    /// Typy do wyboru dla kości danego koloru (atak: `red`).
    pub fn options(red: bool) -> &'static [DiceSkin] {
        use DiceSkin::*;
        if red {
            &[Standard, Black, White, Metal, Marbled, Glitter, Crystal]
        } else {
            &[Standard, Black, White, Metal, Marbled, Glitter]
        }
    }

    /// Typ faktycznie użyty dla koloru (obrona nie ma `Crystal`).
    pub fn for_color(self, red: bool) -> DiceSkin {
        if !red && self == DiceSkin::Crystal {
            DiceSkin::Glitter
        } else {
            self
        }
    }

    /// Nazwa w ustawieniach i w kroku skryptu `Setting("dice.attack", "metal")`.
    pub fn name(self) -> &'static str {
        match self {
            DiceSkin::Standard => "standard",
            DiceSkin::Black => "black",
            DiceSkin::White => "white",
            DiceSkin::Metal => "metal",
            DiceSkin::Marbled => "marbled",
            DiceSkin::Glitter => "glitter",
            DiceSkin::Crystal => "crystal",
        }
    }

    pub fn parse(s: &str) -> Option<DiceSkin> {
        [
            DiceSkin::Standard,
            DiceSkin::Black,
            DiceSkin::White,
            DiceSkin::Metal,
            DiceSkin::Marbled,
            DiceSkin::Glitter,
            DiceSkin::Crystal,
        ]
        .into_iter()
        .find(|k| k.name().eq_ignore_ascii_case(s.trim()))
    }
}

/// Kości 3D (krok 12b.7): typ kości ataku (czerwonych) i obrony (zielonych).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct DiceSettings {
    pub attack: DiceSkin,
    pub defense: DiceSkin,
}

/// Okno aplikacji: zmaksymalizowane (domyślnie, czyli pełna rozdzielczość monitora) albo
/// zwykłe o zapamiętanym rozmiarze i położeniu.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct WindowSettings {
    pub maximized: bool,
    /// Rozmiar okna zwykłego w pikselach fizycznych; 0 = domyślny.
    pub width: u32,
    pub height: u32,
    /// Lewy górny róg okna zwykłego (px fizyczne, układ pulpitu); `None` = wg systemu.
    pub position: Option<(i32, i32)>,
}

impl Default for WindowSettings {
    fn default() -> Self {
        WindowSettings {
            maximized: true,
            width: 0,
            height: 0,
            position: None,
        }
    }
}

impl WindowSettings {
    /// Rozmiar okna zwykłego przy starcie (px fizyczne): zapamiętany, a bez niego (albo
    /// mniejszy niż 640 x 360) 1280 x 720.
    pub fn start_size(&self) -> (u32, u32) {
        if self.width >= 640 && self.height >= 360 {
            (self.width, self.height)
        } else {
            (1280, 720)
        }
    }
}

/// Wartość `AppSettings::mat`: mata z gwiazdami liczona w aplikacji (bez grafiki z paczki).
pub const MAT_STARS: &str = "stars";

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            check_updates: !cfg!(target_arch = "wasm32"),
            player_name: String::new(),
            show_journal: true,
            advanced: false,
            hover_cards: true,
            zoom_cards_on_hover: true,
            animations: true,
            ui_scale_pct: 100,
            seen_help: false,
            auto_next_dial: true,
            graphics: GraphicsSettings::default(),
            mat: String::new(),
            window: WindowSettings::default(),
            dice: DiceSettings::default(),
            card_view: CardView::default(),
            auto_update_app: true,
            table_volume: 65,
            ui_volume: 40,
            master_volume: 100,
            bomb_volume: None,
            dice_volume: None,
            token_volume: None,
            camera_controls: CameraControls::default(),
            bot_pace: BotPace::default(),
            ship_labels: ShipLabels::default(),
            layout: LayoutSlot::One.initial(),
            layout_slot: LayoutSlot::default(),
            other_layouts: Default::default(),
        }
    }
}

/// Jakość grafiki (UI.7b): `Auto` = wg sprzętu, przy wątpliwości `Low`. `Potato` (UI.7e):
/// najsłabsze karty, wszystko, co kosztuje, wyłączone (`scene::Gfx::potato`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphicsPreset {
    #[default]
    Auto,
    Low,
    High,
    Potato,
    /// Między `Low` a `High` (UI.7e): cienie i odbicia, bez poświaty; `Auto` na karcie
    /// zintegrowanej.
    Medium,
}

/// Ustawienia grafiki sceny (UI.7b). Przełącznik `None` = wartość z `preset`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct GraphicsSettings {
    pub preset: GraphicsPreset,
    /// Limit liczby pikseli płótna w przeliczeniu na wysokość przy 16:9.
    #[cfg(target_arch = "wasm32")]
    pub resolution: WebResolution,
    pub shadows: Option<bool>,
    pub reflections: Option<bool>,
    pub bloom: Option<bool>,
    pub ssao: Option<bool>,
    /// Światło (UI.7e, lokalnie, bez restartu; `scene::light_rig`): siła słońca w % domyślnej
    /// ([`LIGHT_PCT`]); wyżej = jaśniej i mocniejszy kontrast cieni.
    pub light: u16,
    /// Doświetlenie cieni (otoczenie, odbicia otoczenia, kontra) w % domyślnego
    /// ([`FILL_PCT`]); niżej = głębsze cienie.
    pub fill: u16,
    /// Kierunek do słońca wokół maty w stopniach jak kurs (0 = strona przeciwnika, 90 = prawa
    /// krawędź gracza 1, zgodnie z zegarem w widoku z góry).
    pub sun_azimuth: u16,
    /// Wysokość słońca nad matą w stopniach ([`SUN_ELEVATION`]).
    pub sun_elevation: u16,
}

#[cfg(target_arch = "wasm32")]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WebResolution {
    #[default]
    Auto,
    P720,
    P1080,
    P1440,
    Native,
}

/// Zakresy i wartości domyślne ustawień światła (UI.7e): (najmniej, domyślnie, najwięcej).
pub const LIGHT_PCT: (u16, u16, u16) = (25, 100, 300);
pub const FILL_PCT: (u16, u16, u16) = (0, 100, 200);
pub const SUN_ELEVATION: (u16, u16, u16) = (10, 40, 85);
pub const SUN_AZIMUTH_DEFAULT: u16 = 235;

impl Default for GraphicsSettings {
    fn default() -> Self {
        GraphicsSettings {
            preset: GraphicsPreset::Auto,
            #[cfg(target_arch = "wasm32")]
            resolution: WebResolution::Auto,
            shadows: None,
            reflections: None,
            bloom: None,
            ssao: None,
            light: LIGHT_PCT.1,
            fill: FILL_PCT.1,
            sun_azimuth: SUN_AZIMUTH_DEFAULT,
            sun_elevation: SUN_ELEVATION.1,
        }
    }
}

/// Skala automatyczna (D9) z wysokości okna w pikselach fizycznych: 100 do 899 px, 125 od 900,
/// 150 od 1260, 200 od 1800.
pub fn auto_scale_pct(physical_height: u32) -> u16 {
    match physical_height {
        0..900 => 100,
        900..1260 => 125,
        1260..1800 => 150,
        _ => 200,
    }
}

impl AppSettings {
    pub fn bomb_volume(&self) -> u8 {
        self.bomb_volume.unwrap_or(self.table_volume)
    }

    pub fn dice_volume(&self) -> u8 {
        self.dice_volume.unwrap_or(self.table_volume)
    }

    pub fn token_volume(&self) -> u8 {
        self.token_volume.unwrap_or(self.table_volume)
    }

    pub fn set_table_volume(&mut self, volume: u8) {
        // Pierwsza zmiana głośności statków nie przestawia pozostałych grup.
        self.bomb_volume.get_or_insert(self.table_volume);
        self.dice_volume.get_or_insert(self.table_volume);
        self.token_volume.get_or_insert(self.table_volume);
        self.table_volume = volume;
    }

    /// Brak pliku albo błąd odczytu: wartości domyślne (błąd idzie do logu).
    pub fn load(profile_dir: &Path) -> AppSettings {
        let path = profile_dir.join(SETTINGS_FILE);
        match crate::profile::read(&path) {
            Ok(s) => ron::de::from_bytes(&s).unwrap_or_else(|e| {
                warn!("{}: {e}; ustawienia domyślne", path.display());
                AppSettings::default()
            }),
            Err(_) => AppSettings::default(),
        }
    }

    pub fn save(&self, profile_dir: &Path) -> Result<(), String> {
        let path = profile_dir.join(SETTINGS_FILE);
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(|e| e.to_string())?;
        #[cfg(target_arch = "wasm32")]
        {
            icewing_web_io::write(&path, text.as_bytes()).map_err(|e| e.to_string())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::fs::create_dir_all(profile_dir).map_err(|e| e.to_string())?;
            let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
            std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &path).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                e.to_string()
            })
        }
    }
}

/// Stan sprawdzania YASB przy starcie (do panelu ustawień).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckState {
    Disabled(&'static str),
    Running,
    Done(String),
}

/// Co gość robi z wersją danych hosta (kolejność z PLAN.md, "Wersja danych w sesji").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestPlan {
    /// Host bez paczki: gramy bez danych kart.
    NoData,
    /// Wersja jest w magazynie.
    Store,
    /// Pobranie z YASB po SHA hosta na własną bazę.
    Fetch,
    /// Nie da się: powód dla gracza.
    Unavailable(String),
}

fn is_zero(b: &[u8]) -> bool {
    b.iter().all(|x| *x == 0)
}

/// Decyzja gościa. `pack_base`: skrót bazy własnej paczki (`None` = bez paczki).
pub fn guest_plan(
    need: &DataVersion,
    in_store: bool,
    have_store: bool,
    pack_base: Option<Digest>,
    offline: bool,
) -> GuestPlan {
    if is_zero(&need.data_hash) {
        return GuestPlan::NoData;
    }
    if in_store {
        return GuestPlan::Store;
    }
    if !have_store {
        #[cfg(target_arch = "wasm32")]
        return GuestPlan::Unavailable("The host is using a different card version. Use the same build of ICE-Wing or select the bundled cards on the host.".into());
        #[cfg(not(target_arch = "wasm32"))]
        return GuestPlan::Unavailable(t::REASON_NO_STORE.into());
    }
    if is_zero(&need.yasb_sha) {
        return GuestPlan::Unavailable(t::REASON_NO_YASB.into());
    }
    if pack_base != Some(need.base_hash) {
        return GuestPlan::Unavailable(t::reason_other_base(&need.base_hash));
    }
    if offline {
        return GuestPlan::Unavailable(t::REASON_OFFLINE.into());
    }
    GuestPlan::Fetch
}

struct GuestFetch {
    need: DataVersion,
    rx: Mutex<Receiver<Result<VersionInfo, StoreError>>>,
    started: Instant,
}

/// Magazyn danych kart i wszystko, co aplikacja o nim wie.
#[derive(Resource)]
pub struct CardData {
    store: Option<Store>,
    store_dir: Option<PathBuf>,
    pack_dir: Option<PathBuf>,
    /// Wersja własna (poza sesją). W sesji [`Pack::active`] może trzymać inną.
    own: Arc<Active>,
    /// [`Pack::active`] trzyma wersję tylko na czas sesji (hosta albo z zapisu).
    session_version: bool,
    offline: bool,
    /// Ustawienie `check_updates` z chwili startu (samo ustawienie żyje w [`AppSettings`]).
    #[cfg(not(target_arch = "wasm32"))]
    check_updates: bool,
    pub check: CheckState,
    check_rx: Option<Mutex<Receiver<UpdateOutcome>>>,
    /// Nowa wersja, która przyszła w trakcie gry (wejdzie po jej końcu).
    pending: Option<String>,
    /// Ostatnie powiadomienie o nowej wersji (ekran startowy).
    pub notice: Option<String>,
    fetch: Option<GuestFetch>,
    /// Stan ścieżki gościa (pobieranie, wersja hosta) do panelu gry.
    pub guest_note: Option<String>,
}

/// Skąd bierzemy magazyn i co wyłącza sprawdzanie.
pub struct DataOptions<'a> {
    // Both clients share the startup arguments. The browser has no writable card store.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub profile_dir: &'a Path,
    /// Podano `--data-dir`: magazyn w `<profil>\data`, bez `ICEWING_DATA_DIR`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub explicit_dir: bool,
    /// Odczyt samej paczki bez otwierania ani aktualizowania magazynu gracza.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub bundle_only: bool,
    pub pack_dir: Option<&'a Path>,
    pub no_pack: bool,
    pub offline: bool,
    /// `--script` albo `--screenshot`: wynik ma nie zależeć od sieci.
    pub headless: bool,
    /// Ustawienie "Check for card data updates at startup".
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub check_updates: bool,
}

impl CardData {
    #[cfg(not(target_arch = "wasm32"))]
    fn open_store(o: &DataOptions) -> (Option<Store>, Option<PathBuf>) {
        let store_dir = if o.explicit_dir {
            Some(o.profile_dir.join("data"))
        } else {
            icewing_update::default_dir()
        };
        let store = match &store_dir {
            Some(d) => match Store::open(d) {
                Ok(s) => Some(s),
                Err(e) => {
                    warn!("magazyn danych kart {}: {e}", d.display());
                    None
                }
            },
            None => {
                warn!("nie ustalono folderu magazynu danych kart");
                None
            }
        };
        (store, store_dir)
    }

    /// Magazyn, wersja własna (bez sieci) i ewentualnie sprawdzanie w tle.
    pub fn init(o: &DataOptions) -> CardData {
        #[cfg(not(target_arch = "wasm32"))]
        let (mut store, store_dir) = if o.bundle_only {
            (None, None)
        } else {
            Self::open_store(o)
        };
        #[cfg(target_arch = "wasm32")]
        let (store, store_dir) = (None, None);
        let pack_dir = if o.no_pack { None } else { o.pack_dir };
        let started = Instant::now();
        let bundle = || {
            pack_dir.map_or_else(no_data, |root| {
                #[cfg(target_arch = "wasm32")]
                let active = crate::web::bundle(root);
                #[cfg(not(target_arch = "wasm32"))]
                let active = Store::from_bundle(root);
                active.map(Arc::new).unwrap_or_else(|e| {
                    warn!("paczka {}: {e}; dane kart niedostępne", root.display());
                    no_data()
                })
            })
        };
        #[cfg(not(target_arch = "wasm32"))]
        let own = match (&mut store, pack_dir) {
            // `--no-pack`: bez danych kart, ale magazyn zostaje do wersji hosta.
            _ if o.no_pack => no_data(),
            _ if o.bundle_only => bundle(),
            (Some(s), p) => Arc::new(s.startup(p)),
            (None, Some(p)) => match PackData::load(p) {
                Ok(d) => active_from(d),
                Err(e) => {
                    warn!("paczka {}: {e}; dane kart niedostępne", p.display());
                    no_data()
                }
            },
            (None, None) => no_data(),
        };
        #[cfg(target_arch = "wasm32")]
        let own = bundle();
        for w in &own.warnings {
            warn!("dane kart: {w}");
        }
        info!(
            "card data: data_hash={} origin={} ({} ms)",
            to_hex(&own.data_hash),
            own.info.as_ref().map_or("none", |i| i.origin.as_str()),
            started.elapsed().as_millis()
        );
        let mut card = CardData {
            store,
            store_dir,
            pack_dir: pack_dir.map(Path::to_path_buf),
            own,
            session_version: false,
            offline: o.offline,
            #[cfg(not(target_arch = "wasm32"))]
            check_updates: o.check_updates,
            check: CheckState::Disabled(t::CHECK_DISABLED_SETTING),
            check_rx: None,
            pending: None,
            notice: None,
            fetch: None,
            guest_note: None,
        };
        card.check = card.start_check(o.headless);
        card
    }

    #[cfg(target_arch = "wasm32")]
    fn start_check(&mut self, _headless: bool) -> CheckState {
        CheckState::Disabled("This web version uses the bundled card data.")
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_check(&mut self, headless: bool) -> CheckState {
        if self.offline {
            return CheckState::Disabled(t::CHECK_DISABLED_OFFLINE);
        }
        if headless {
            return CheckState::Disabled(t::CHECK_DISABLED_SCRIPT);
        }
        if !self.check_updates {
            return CheckState::Disabled(t::CHECK_DISABLED_SETTING);
        }
        let Some(pack) = self.pack_dir.clone() else {
            return CheckState::Disabled(t::CHECK_DISABLED_NO_PACK);
        };
        let (Some(dir), Some(_)) = (self.store_dir.clone(), &self.store) else {
            return CheckState::Disabled(t::CHECK_DISABLED_NO_STORE);
        };
        info!("card data: checking YASB in the background");
        self.check_rx = Some(Mutex::new(spawn_check(dir, pack)));
        CheckState::Running
    }

    /// Wersja własna (do zasobu [`Pack`] przy starcie).
    pub fn own(&self) -> &Arc<Active> {
        &self.own
    }

    pub fn store_dir(&self) -> Option<&Path> {
        self.store_dir.as_deref()
    }

    /// Gość pobiera właśnie wersję hosta z YASB.
    pub fn is_fetching(&self) -> bool {
        self.fetch.is_some()
    }

    pub fn has_store(&self) -> bool {
        self.store.is_some()
    }

    pub fn pinned(&self) -> Option<&str> {
        self.store.as_ref()?.state().pinned.as_deref()
    }

    /// Wersje z magazynu, od najnowszej.
    pub fn versions(&self) -> Vec<VersionInfo> {
        let mut v = self
            .store
            .as_ref()
            .map(|s| s.versions().to_vec())
            .unwrap_or_default();
        v.sort_by_key(|i| std::cmp::Reverse((i.created, i.data_hash.clone())));
        v
    }

    fn in_store(&mut self, data_hash: &str) -> bool {
        let Some(s) = self.store.as_mut() else {
            return false;
        };
        s.refresh();
        s.version(data_hash).is_some()
    }

    /// Nowa wersja własna (tylko poza sesją).
    fn switch_own(&mut self, pack: &mut Pack, data_hash: &str) -> Result<(), String> {
        let store = self.store.as_mut().ok_or(t::REASON_NO_STORE)?;
        store.refresh();
        let a = store.activate(data_hash).map(Arc::new).map_err(|e| {
            warn!("wersja {data_hash}: {e}");
            t::store_error(&e)
        })?;
        info!("card data: switched to {data_hash}");
        if !self.session_version {
            pack.active = a.clone();
        }
        self.own = a;
        Ok(())
    }

    /// Wersja tylko na czas sesji.
    fn use_for_session(&mut self, pack: &mut Pack, data_hash: &str) -> Result<(), StoreError> {
        let store = self
            .store
            .as_mut()
            .ok_or_else(|| StoreError::NotFound(data_hash.into()))?;
        store.refresh();
        let a = store.activate(data_hash)?;
        info!("card data for this game: {data_hash}");
        pack.active = Arc::new(a);
        self.session_version = true;
        Ok(())
    }

    /// Browser guests have no YASB store. Only switch to our own matching
    /// release bundle, never to an arbitrary version requested by a peer.
    pub fn match_browser(&mut self, pack: &mut Pack, hash: [u8; 32]) -> Result<(), String> {
        let bundle=pack.dir.as_deref().and_then(|dir|Store::from_bundle(dir).ok())
            .filter(|active| active.data_hash==hash && active.base_hash==pack.active.base_hash)
            .ok_or("The browser and host need the same card bundle. Refresh the browser and update the app.")?;
        pack.active = Arc::new(bundle);
        self.session_version = true;
        Ok(())
    }

    /// Host: wersja z zapisu (jeśli jest w magazynie). Zwraca wiersz do dziennika.
    pub fn begin_host(
        &mut self,
        pack: &mut Pack,
        load: Option<&Path>,
    ) -> Option<(LineKind, String)> {
        let note = load.and_then(|p| self.save_version(pack, p));
        if let Some(s) = self.store.as_mut()
            && !is_zero(&pack.active.data_hash)
        {
            let _ = s.touch(&to_hex(&pack.active.data_hash));
        }
        note
    }

    fn save_version(&mut self, pack: &mut Pack, path: &Path) -> Option<(LineKind, String)> {
        let bytes = crate::profile::read(path).ok()?;
        // Błąd formatu zgłosi start sesji.
        let hash = SaveFile::peek_data_hash(&bytes).ok()?;
        if hash == pack.active.data_hash {
            return None;
        }
        let hex = to_hex(&hash);
        if !is_zero(&hash) && self.in_store(&hex) {
            match self.use_for_session(pack, &hex) {
                Ok(()) => return Some((LineKind::Local, t::save_data_used(&hash))),
                Err(e) => warn!("wersja z zapisu {hex}: {e}"),
            }
        }
        warn!(
            "zapis {} ma dane kart {hex}, których nie ma w magazynie",
            path.display()
        );
        Some((LineKind::Alert, t::save_data_missing(&hash)))
    }

    /// Koniec sesji (albo start następnej): powrót do wersji własnej i nowa wersja z tła.
    pub fn end_session(&mut self, pack: &mut Pack) {
        self.fetch = None;
        self.guest_note = None;
        if self.session_version {
            pack.active = self.own.clone();
            self.session_version = false;
            if let Some(s) = self.store.as_mut()
                && let Some(h) = self.own.info.as_ref().map(|i| i.data_hash.clone())
            {
                // Wersja aktywna magazynu (chroniona przy sprzątaniu) wraca do własnej.
                let _ = s.activate(&h);
            }
        }
        if let Some(h) = self.pending.take()
            && self.pinned().is_none()
            && let Err(e) = self.switch_own(pack, &h)
        {
            warn!("nowa wersja {h}: {e}");
        }
    }

    /// Przypięcie (`Some`) albo odpięcie (`None`); tylko poza sesją.
    pub fn pin(&mut self, pack: &mut Pack, data_hash: Option<&str>) -> Result<(), String> {
        let store = self.store.as_mut().ok_or(t::REASON_NO_STORE)?;
        store.pin(data_hash).map_err(|e| {
            warn!("przypięcie: {e}");
            t::store_error(&e)
        })?;
        match data_hash {
            Some(h) => self.switch_own(pack, h),
            None => {
                // Odpięcie: wybór jak przy starcie (najnowsza wersja tej paczki).
                let a = Arc::new(store.startup(self.pack_dir.as_deref()));
                for w in &a.warnings {
                    warn!("dane kart: {w}");
                }
                pack.active = a.clone();
                self.own = a;
                Ok(())
            }
        }
    }
}

pub struct DataUpdatePlugin;

impl Plugin for DataUpdatePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (guest_data, poll_update).chain().after(poll_sessions),
        );
    }
}

/// Wynik sprawdzania z tła (co klatkę, bez blokowania).
fn poll_update(mut card: ResMut<CardData>, mut pack: ResMut<Pack>, mut game: ResMut<Game>) {
    let out = {
        let Some(rx) = card.check_rx.as_ref() else {
            return;
        };
        let r = match rx.lock() {
            Ok(rx) => rx.try_recv(),
            Err(_) => Err(TryRecvError::Disconnected),
        };
        match r {
            Ok(o) => Some(o),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        }
    };
    card.check_rx = None;
    let Some(out) = out else {
        card.check = CheckState::Done(t::CHECK_SKIPPED.into());
        return;
    };
    info!("card data check: {out}");
    if let Some(s) = card.store.as_mut() {
        s.refresh();
    }
    card.check = CheckState::Done(match out {
        UpdateOutcome::UpToDate { sha } => t::up_to_date(&sha),
        UpdateOutcome::Skipped(_) => t::CHECK_SKIPPED.into(),
        UpdateOutcome::Offline(_) => t::CHECK_OFFLINE.into(),
        UpdateOutcome::Rejected { sha, .. } => t::rejected_update(&sha),
        UpdateOutcome::NewVersion { sha, info, report } => {
            let mut text = t::new_card_data(&sha, info.xwa_version.as_deref(), &report);
            if card.pinned().is_some() {
                text = format!("{text} {}", t::UPDATE_PINNED);
            } else if game.session.is_some() {
                card.pending = Some(info.data_hash.clone());
                text = format!("{text} {}", t::UPDATE_AFTER_GAME);
            } else if let Err(e) = card.switch_own(&mut pack, &info.data_hash) {
                text = format!("{text} ({e})");
            }
            card.notice = Some(text.clone());
            game.toasts.push(Toast {
                text: text.clone(),
                left: TOAST_SECONDS * 2.0,
            });
            text
        }
    });
}

/// Gość: wersja danych hosta (po `DataNeeded`) i pobieranie w tle.
fn guest_data(mut game: ResMut<Game>, mut card: ResMut<CardData>, mut pack: ResMut<Pack>) {
    let g = &mut *game;
    let Some(session) = g.session.as_mut() else {
        return;
    };
    let mut lines: Vec<(LineKind, String, bool)> = Vec::new();
    if let Some(need) = g.data_needed.take() {
        // Poprzednie pobieranie (inna wersja hosta) jest już nieaktualne.
        card.fetch = None;
        let hex = to_hex(&need.data_hash);
        let in_store = !is_zero(&need.data_hash) && card.in_store(&hex);
        let plan = guest_plan(
            &need,
            in_store,
            card.has_store(),
            pack.base_hash,
            card.offline,
        );
        info!("card data: host needs {hex}, plan {plan:?}");
        match plan {
            GuestPlan::NoData => {
                pack.active = no_data();
                card.session_version = true;
                session.set_data([0; 32], [0; 32], [0; 20]);
                card.guest_note = Some(t::HOST_NO_DATA.into());
                lines.push((LineKind::Local, t::HOST_NO_DATA.into(), true));
            }
            GuestPlan::Store => match card.use_for_session(&mut pack, &hex) {
                Ok(()) => accept(session, &mut card, &pack, &need, &mut lines),
                Err(e) => {
                    warn!("wersja hosta {hex} z magazynu: {e}");
                    session.data_unavailable(t::store_error(&e));
                }
            },
            #[cfg(target_arch = "wasm32")]
            GuestPlan::Fetch => session.data_unavailable(t::REASON_NO_STORE),
            #[cfg(not(target_arch = "wasm32"))]
            GuestPlan::Fetch => match (card.store_dir.clone(), card.pack_dir.clone()) {
                (Some(dir), Some(p)) => {
                    let rx = spawn_fetch_exact(dir, p, to_hex(&need.yasb_sha), hex, FETCH_LIMIT);
                    card.fetch = Some(GuestFetch {
                        need,
                        rx: Mutex::new(rx),
                        started: Instant::now(),
                    });
                    let note = t::downloading_host_data(&need.yasb_sha);
                    card.guest_note = Some(note.clone());
                    lines.push((LineKind::Local, note, false));
                }
                _ => session.data_unavailable(t::REASON_NO_STORE),
            },
            GuestPlan::Unavailable(reason) => session.data_unavailable(reason),
        }
    }
    let done = card.fetch.as_ref().and_then(|f| {
        let r = match f.rx.lock() {
            Ok(rx) => rx.try_recv(),
            Err(_) => Err(TryRecvError::Disconnected),
        };
        match r {
            Ok(res) => Some((f.need, Some(res), f.started.elapsed())),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some((f.need, None, f.started.elapsed())),
        }
    });
    if let Some((need, res, took)) = done {
        card.fetch = None;
        card.guest_note = None;
        match res {
            Some(Ok(info)) => {
                info!(
                    "card data: host version {} from YASB in {} ms",
                    info.data_hash,
                    took.as_millis()
                );
                match card.use_for_session(&mut pack, &info.data_hash) {
                    Ok(()) => accept(session, &mut card, &pack, &need, &mut lines),
                    Err(e) => {
                        warn!("wersja hosta {}: {e}", info.data_hash);
                        session.data_unavailable(t::store_error(&e));
                    }
                }
            }
            Some(Err(e)) => {
                warn!("pobranie wersji hosta: {e}");
                session.data_unavailable(t::store_error(&e));
            }
            None => session.data_unavailable(t::store_error(&StoreError::Io(String::new()))),
        }
    }
    // Wiersz z komunikatem (`true`) = było `set_data`: następne rozłączenie jest zamierzone.
    for (kind, text, toast) in lines {
        if toast {
            g.data_switch = true;
            g.toasts.push(Toast {
                text: text.clone(),
                left: TOAST_SECONDS,
            });
        }
        g.journal.push(crate::game::JournalLine {
            seq: None,
            kind,
            text,
        });
    }
}

fn accept(
    session: &mut Session,
    card: &mut CardData,
    pack: &Pack,
    need: &DataVersion,
    lines: &mut Vec<(LineKind, String, bool)>,
) {
    session.set_verified_data(*need, pack.squad_verifier());
    let note = t::using_host_data(&need.data_hash);
    card.guest_note = Some(note.clone());
    lines.push((LineKind::Local, note, true));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(data: u8, base: u8, sha: u8) -> DataVersion {
        DataVersion {
            data_hash: [data; 32],
            base_hash: [base; 32],
            yasb_sha: [sha; 20],
        }
    }

    #[test]
    #[ignore = "requires ICEWING_TEST_PACK"]
    fn public_browser_uses_only_our_bundle_and_restores_the_local_version() {
        let path = PathBuf::from(std::env::var_os("ICEWING_TEST_PACK").unwrap());
        let mut card = CardData::init(&DataOptions {
            profile_dir: &path,
            explicit_dir: true,
            bundle_only: true,
            pack_dir: Some(&path),
            no_pack: false,
            offline: true,
            headless: true,
            check_updates: false,
        });
        let hash = card.own.data_hash;
        assert_ne!(hash, [0; 32]);
        Arc::make_mut(&mut card.own).data_hash = [9; 32];
        let mut pack = Pack::new(Some(path), card.own.clone());
        assert!(card.match_browser(&mut pack, [7; 32]).is_err());
        assert_eq!(pack.active.data_hash, [9; 32]);
        card.match_browser(&mut pack, hash).unwrap();
        assert_eq!(pack.active.data_hash, hash);
        card.end_session(&mut pack);
        assert_eq!(pack.active.data_hash, [9; 32]);
    }

    #[test]
    fn guest_plan_follows_the_order() {
        let base = Some([2u8; 32]);
        assert_eq!(
            guest_plan(&need(0, 0, 0), false, true, base, false),
            GuestPlan::NoData
        );
        // Magazyn przed siecią, także w trybie offline i na innej bazie.
        assert_eq!(
            guest_plan(&need(1, 9, 3), true, true, base, true),
            GuestPlan::Store
        );
        assert_eq!(
            guest_plan(&need(1, 2, 3), false, true, base, false),
            GuestPlan::Fetch
        );
        let un = |p: GuestPlan| matches!(p, GuestPlan::Unavailable(_));
        assert!(un(guest_plan(&need(1, 2, 3), false, true, base, true)));
        assert!(un(guest_plan(&need(1, 2, 0), false, true, base, false)));
        assert!(un(guest_plan(&need(1, 9, 3), false, true, base, false)));
        assert!(un(guest_plan(&need(1, 2, 3), false, true, None, false)));
        assert!(un(guest_plan(&need(1, 2, 3), false, false, base, false)));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn practice_does_not_open_or_create_a_card_store() {
        let dir = std::env::temp_dir().join(format!(
            "icewing-practice-{}",
            to_hex(&icewing_net::random_bytes::<8>())
        ));
        let cards = CardData::init(&DataOptions {
            profile_dir: &dir,
            explicit_dir: true,
            bundle_only: true,
            pack_dir: None,
            no_pack: true,
            offline: true,
            headless: false,
            check_updates: true,
        });
        assert!(!cards.has_store());
        assert!(cards.store_dir().is_none());
        assert!(!dir.exists());
    }

    #[test]
    fn settings_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "icewing-settings-{}",
            to_hex(&icewing_net::random_bytes::<8>())
        ));
        assert_eq!(AppSettings::load(&dir), AppSettings::default());
        // Każde pole inne niż domyślne.
        let s = AppSettings {
            check_updates: false,
            player_name: "Wedge".into(),
            show_journal: true,
            advanced: true,
            hover_cards: false,
            zoom_cards_on_hover: false,
            animations: false,
            ui_scale_pct: 150,
            seen_help: true,
            auto_next_dial: false,
            graphics: GraphicsSettings {
                preset: GraphicsPreset::High,
                shadows: Some(false),
                reflections: Some(true),
                bloom: None,
                ssao: Some(false),
                light: 180,
                fill: 40,
                sun_azimuth: 90,
                sun_elevation: 25,
            },
            mat: "standard-02-dark-blue-nebula".into(),
            window: WindowSettings {
                maximized: false,
                width: 1600,
                height: 900,
                position: Some((-1700, 40)),
            },
            card_view: CardView::Names,
            auto_update_app: false,
            table_volume: 15,
            ui_volume: 0,
            master_volume: 72,
            bomb_volume: Some(23),
            dice_volume: Some(54),
            token_volume: Some(0),
            camera_controls: CameraControls::Orbit,
            bot_pace: BotPace { manual: true },
            layout_slot: LayoutSlot::Two,
            other_layouts: [(LayoutSlot::One, (TableLayout::default(), true))].into(),
            layout: TableLayout {
                cards_left: true,
                hide_cards: true,
                hide_opponent: true,
                collapse_console: true,
                queue: QueueMode::Compact,
                side_dice: true,
                wide_console: true,
                compact_chat: true,
                ..Default::default()
            },
            ship_labels: ShipLabels {
                enabled: false,
                initiative: false,
                hull: true,
                shields: false,
                turret: false,
                dial: true,
            },
            dice: DiceSettings {
                attack: DiceSkin::Crystal,
                defense: DiceSkin::Marbled,
            },
        };
        s.save(&dir).unwrap();
        assert_eq!(AppSettings::load(&dir), s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_profiles_keep_their_mix_until_each_group_is_changed() {
        for volume in [0, 17, 100] {
            let mut s: AppSettings =
                ron::from_str(&format!("(table_volume: {volume}, ui_volume: 8)")).unwrap();
            assert_eq!(s.master_volume, 100);
            assert_eq!(s.bomb_volume(), volume);
            s.set_table_volume(43);
            assert_eq!(s.table_volume, 43);
            assert_eq!(s.bomb_volume(), volume);
            assert_eq!(s.dice_volume(), volume);
            assert_eq!(s.token_volume(), volume);
            assert_eq!(s.ui_volume, 8);
        }
    }

    #[test]
    fn layout_slots_keep_independent_changes_across_restart() {
        let mut s: AppSettings = ron::from_str("(show_journal:true)").unwrap();
        assert_eq!(s.layout, TableLayout::default());
        s.layout.side_dice = true;
        s.select_layout(LayoutSlot::Two);
        assert!(s.layout.cards_left && !s.layout.side_dice && !s.show_journal);
        s.layout.wide_console = true;
        s.select_layout(LayoutSlot::Three);
        assert_eq!(s.layout.queue, QueueMode::Compact);
        s.layout.hide_cards = false;
        let mut s: AppSettings = ron::from_str(&ron::to_string(&s).unwrap()).unwrap();
        assert_eq!(s.layout_slot, LayoutSlot::Three);
        assert!(!s.layout.hide_cards);
        s.select_layout(LayoutSlot::One);
        assert!(s.layout.side_dice && s.show_journal && !s.layout.cards_left);
        s.select_layout(LayoutSlot::Two);
        assert!(s.layout.wide_console && !s.show_journal);
        s.select_layout(LayoutSlot::Three);
        assert!(!s.layout.hide_cards);
    }

    #[test]
    fn old_settings_file_keeps_defaults_for_new_fields() {
        let old: AppSettings = ron::from_str("(check_updates: false)").unwrap();
        assert!(old.auto_update_app);
        assert!(old.zoom_cards_on_hover);
        assert_eq!(old.camera_controls, CameraControls::Tts);
        assert_eq!(old.bot_pace, BotPace::default());
        assert_eq!(old.ship_labels, ShipLabels::default());
        let partial: AppSettings = ron::from_str("(ship_labels: (shields: false))").unwrap();
        assert_eq!(
            partial.ship_labels,
            ShipLabels {
                shields: false,
                ..Default::default()
            }
        );
        assert_eq!(
            old,
            AppSettings {
                check_updates: false,
                ..AppSettings::default()
            }
        );
        let d = AppSettings::default();
        assert!(d.show_journal && d.hover_cards && d.animations && d.auto_next_dial);
        assert_eq!(d.ui_scale_pct, 100);
        assert_eq!(d.layout.queue, QueueMode::Full);
        // Okno: domyślnie zmaksymalizowane; niepełny wpis okna dostaje rozmiar domyślny.
        assert!(d.window.maximized && d.window.start_size() == (1280, 720));
        let partial: AppSettings = ron::from_str("(window: (maximized: false))").unwrap();
        assert!(!partial.window.maximized);
        assert_eq!(partial.window.start_size(), (1280, 720));
        let w = WindowSettings {
            width: 1600,
            height: 900,
            ..WindowSettings::default()
        };
        assert_eq!(w.start_size(), (1600, 900));
    }

    #[test]
    fn auto_scale_follows_window_height() {
        assert_eq!(auto_scale_pct(720), 100);
        assert_eq!(auto_scale_pct(899), 100);
        assert_eq!(auto_scale_pct(900), 125);
        assert_eq!(auto_scale_pct(1080), 125);
        assert_eq!(auto_scale_pct(1260), 150);
        assert_eq!(auto_scale_pct(1799), 150);
        assert_eq!(auto_scale_pct(2160), 200);
    }
}
