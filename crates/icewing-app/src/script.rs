//! Skrypt RON wykonywany po starcie (tryb sprawdzania bez oczu).
//!
//! Kroki lokalne (`Camera`, `TopView`, `Ship`, `Select`) działają w pierwszej klatce:
//! ustawiają kamerę i stawiają statki lokalnie (bez rdzenia). Przykład:
//!
//! ```ron
//! (
//!     steps: [
//!         Ship(ship: "t65xwing", pilot: "lukeskywalker", player: 1, at: (0.0, -300.0), heading: 0.0),
//!         Select(0),
//!         Camera(focus: (0.0, -100.0), heading: 0.0, pitch: 35.0, distance: 900.0),
//!         TopView,
//!     ],
//! )
//! ```
//!
//! Dla kamery liczy się stan po ostatnim kroku kamery.
//!
//! Kroki gry (`Act`, `Move`, `Dial`, `Reveal`, `Roll`, `Index`, `Chat`, `TestShip`, `Squad`,
//! `SelectShip`, `Wait*`, `Sleep`, `PrintHash`, `Guest(...)`) wykonują się po kolei w sesji,
//! jak w `icewing-cli`: przed każdym krokiem skrypt czeka, aż sesja jest zgodna z peerem,
//! własne propozycje mają `Commit`, a własny rzut się skończył. `host: true` zaczyna grę
//! jako host; `bot: true` dokłada gościa w tym samym procesie (bez relay, 127.0.0.1), którym
//! sterują kroki `Guest(...)`. Zrzut ekranu czeka na koniec kroków gry i animacji.
//!
//! ```ron
//! (
//!     host: true,
//!     bot: true,
//!     steps: [
//!         TopView,
//!         TestShip(0),                  // statek testowy hosta (id 1)
//!         Guest(TestShip(1)),           // statek testowy gościa (id 2)
//!         WaitShips(2),
//!         Dial(ship: 1, code: "s2"),
//!         Reveal(ship: 1),
//!         Move(ship: 1, code: "s2"),    // manewr albo ruch z akcji (r1l2, s1b ...)
//!         Roll(red: 3),
//!         Guest(Roll(green: 2)),
//!         Chat("gg"),
//!         SelectShip(1),
//!     ],
//! )
//! ```
//!
//! Przebieg rundy (krok 10c.3): `NextPhase`, `RollFirstPlayer`, `Engage(ship: 1, target: 5)`,
//! `Pass(1)`; `ExpectRejected(krok)` (także `Guest(ExpectRejected(..))`) wymaga, żeby zasady
//! odrzuciły akcję kroku: skrypt idzie dalej, a w grze zostaje toast z regułą.
//!
//! `Squad("lista.json")` czyta XWS lub link YASB z pliku względem skryptu i wystawia
//! eskadrę akcją `SpawnSquad`. `ImportWindow("lista.json")` otwiera podgląd tej listy.
//!
//! Karty (UI.5): `Cards(own: true, opponent: false, panel: true)` wysuwa albo chowa dok karty
//! wybranego statku (`panel`; `own`/`opponent` = zakładki eskadry i żetony przeciwnika, UI.4),
//! `CardText(true)` przełącza karty na tekst z danych,
//! `HoverCard(ship: 1, upgrade: Some(0))` pokazuje powiększenie karty (pilot przy
//! `upgrade: None`) jak po najechaniu kursorem. `ShowCards(bool)` (etap 9) to skrót
//! zwijania samego panelu. `HoverShip(5)` pokazuje podgląd kart statku jak po najechaniu
//! kursorem na statek, `ShipPeek(false)` wyłącza ten podgląd. `CardScroll(400.0)` przewija dok
//! (ulepszenia pod kartą pilota na zrzucie).
//!
//! Konsola statku (krok UI.4; nazwy kroków z menu statku 10b.4 zostają): `OpenMenu(1)` wybiera
//! statek (konsola pokazuje go), `CloseMenu` zdejmuje wybór, `ExpandMenu(all_moves: true,
//! other: false)` przechodzi na zakładkę `More` z tymi sekcjami rozwiniętymi,
//! `ConsoleTab("Attack")` wybiera zakładkę (`Fly`, `Attack`, `Tokens`, `Measure`, `More`),
//! `PreviewAlign(ship: 1, code: "rr1")` wybiera statek i włącza podgląd wyrównania (tylko ruch
//! z wyrównaniem, inny kod = błąd skryptu), `CancelPreview` go gasi. `Cards(own, opponent,
//! ..)` pokazuje albo chowa zakładki własnej eskadry i plakietki przeciwnika.
//!
//! Wskazywanie (krok 10b.5): `Signal(Spot(x: 0, y: 100000))`, `Signal(Ship(ship: 5))`,
//! `Signal(Arrow(from: 1, to: 5))`, `Signal(Card(ship: 5, card: Upgrade(0)))` (także przez
//! `Guest(...)`) wysyła ramkę `Signal`, gdy sesja jest połączona; host rysuje echo od razu.
//! `WaitPointers(4)` czeka, aż na ekranie będzie tyle żywych znaczników (np. po sygnałach
//! gościa przed zrzutem). W trybie skryptu znaczniki nie wygasają.
//!
//! Zdolności kart (krok 10c.4): `UseAbility(ship: 1, label: "Spend charge")` używa zdolności
//! karty pilota po etykiecie z `abilities_ui::card_buttons` (`Spend charge`, `Spend Force`,
//! `Use` albo etykieta z `abilities.json`), `UseAbility(ship: 1, upgrade: Some(0), label: "Use")`
//! ulepszenia. Klikanie wprost (krok P.5, P-D7): `ClickCard(ship: 1, slot: Upgrade(2))` klik
//! w kartę (kilka zdolności: menu przy karcie; `pick: Some(1)` wybiera pozycję menu),
//! `ClickCharge(ship: 1, slot: Pilot)` klik w kratkę ładunku, `ClickForce(1)` klik w glif Mocy.
//!
//! Miarki i łuki (etap 11): `Measure(ship: 1, arc: "Front Arc")` (albo `arc: "Range"`) włącza
//! nakładkę łuku, `Ruler(from: (0.0, -100.0), to: (50.0, 120.0))` stawia wolną miarkę (mm),
//! `EdgeRuler((-440.0, 0.0))` linijkę 1-3 przy najbliższej krawędzi, `ShowMeasure` wysyła linie
//! przeciwnikowi, `ClearMeasure` czyści. `Engage(ship: 1, target: 5, weapon: Some(Card(card:
//! 0)))` atakuje wskazaną bronią (bez `weapon` jak klik w menu).
//!
//! Atak krok po kroku (krok 12b.2; panel walki dopiero w 12b.8): po `Engage` statku z kartą
//! `AttackRoll` (atakujący), `Guest(EndDice)` / `EndDice` w oknach modyfikacji (kolejno okno
//! obrońcy i atakującego przy kościach ataku, atakującego i obrońcy przy kościach obrony),
//! `DefenseRoll` (obrońca) i `ApplyDamage` (obrońca; kończy atak). Liczby kości i obrażeń
//! bierze z rdzenia.
//!
//! Nakładka z silnika (UI-P, P.7): `ArmAction(ship: 1, action: Lock)` wybiera statek i uzbraja
//! wybór celu akcji jak klik w pasek akcji (`Lock`, `Jam`, `Coordinate`); `ExpectOverlay("bands")`
//! czeka, aż nakładka zasięgu (`measure::auto_overlay`) będzie tego rodzaju (`none`, `bands`,
//! `limit`), a po limicie czasu kończy skrypt błędem.
//!
//! Ustawienia i klawisze (krok UI.2): `Setting("show_journal", "true")` zmienia ustawienie
//! (nazwy pól `AppSettings`, `graphics.shadows` itd.; w trybie skryptu pliku ustawień się nie
//! czyta ani nie pisze), `Key("Tab")` naciska klawisz z tabeli `ui2::hotkeys::BINDINGS`
//! (`1`-`8`, `Tab`, `Shift+Tab`, `Enter`, `Ctrl+Z`, `C`, `H`, `J` ...) tak jak gracz.
//!
//! Nakładki (krok UI.6): `UiOpen("settings")` (także `menu`, `controls`, `none`).
//! Ekran z botem otwiera `UiOpen("solo.random")` albo `UiOpen("solo.tournament")`.
//! Konsola: `UiOpen("console.collapse")`, `UiOpen("console.expand")`. Kroki
//! `Setting` i `UiOpen` gracza działają także bez sesji (skrypt bez `host`: ekran startowy).

use std::time::Duration;

use bevy::prelude::*;
use icewing_core::action::Action;
use icewing_core::geometry::{Move, ObjectId, Pose, RollOffset, parse_code};
use icewing_core::rules::{self, Point, Weapon};
use icewing_core::signal::{CardSlot, Signal};
use icewing_core::squad::Difficulty;
use icewing_core::state::{ActionKind, DieColor, PlayerId, RollSpec};
use icewing_net::Session;
use serde::Deserialize;

use crate::abilities_ui;
use crate::camera::OrbitCamera;
use crate::data_update::{AppSettings, CardView};
use crate::dice3d::{AbilityDice, TrayId};
use crate::game::{Game, GameSet, place_test_ship, poll_sessions};
use crate::measure::Measure;
use crate::move_preview::AlignPreview;
use crate::move_preview::AlignedMove;
use crate::pack::Pack;
use crate::pointer::Pointers;
use crate::profile::hex;
use crate::squad_ui::ImportState;
use crate::table::{PendingSpawns, SelectGameShip, ShipSpec};
use crate::ui2::card_dock::{self, CardsUi};
use crate::ui2::card_view::{CardClick, CardKey, CardSlotLocal};
use crate::ui2::combat;
use crate::ui2::console::{ConsoleState, Pick, Tab, TargetClick};

use crate::ui2::game_menu::Overlays;
use crate::ui2::hotkeys::{self, UiCmds};
use crate::ui2::settings;

/// Najdłuższe czekanie na warunek kroku gry.
const STEP_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Script {
    /// Zacznij grę jako host.
    #[serde(default)]
    pub host: bool,
    /// Dołóż gościa w tym samym procesie (wymusza `host` i sieć tylko na 127.0.0.1).
    #[serde(default)]
    pub bot: bool,
    #[serde(default)]
    pub steps: Vec<Step>,
    /// Folder pliku skryptu (ścieżki list w krokach `Squad` i `ImportWindow`).
    #[serde(skip)]
    pub dir: Option<std::path::PathBuf>,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub enum Step {
    /// Ustawienie kamery: `focus` w mm rdzenia (x, y), `heading` i `pitch` w stopniach,
    /// `distance` w mm.
    Camera {
        focus: (f32, f32),
        heading: f32,
        pitch: f32,
        distance: f32,
    },
    /// Widok z góry na całą matę.
    TopView,
    /// Statek z paczki: `ship` i `pilot` to `xws` (pusty `pilot` = bez pilota), `player` 1 albo 2,
    /// `at` w mm rdzenia, `heading` w stopniach (0 = +Y, zgodnie z zegarem).
    Ship {
        ship: String,
        #[serde(default)]
        pilot: String,
        #[serde(default = "default_player")]
        player: u8,
        at: (f32, f32),
        #[serde(default)]
        heading: f32,
    },
    /// Wybór statku postawionego przez skrypt (indeks od 0, w kolejności kroków `Ship`).
    Select(usize),
    /// Dowolna akcja rdzenia w zapisie RON (`icewing_core::action::Action`).
    Act(Action),
    /// Send through the same shared editor as a UI click. Guest(...) uses the other peer.
    Manual(icewing_net::ManualCommand),
    /// Manewr albo ruch z akcji z kodu modu (`s3`, `bl2`, `k4`, `r1l2`, `s1b` ...).
    Move {
        ship: ObjectId,
        code: String,
    },
    /// Zakrycie tarczy manewrem z kodu.
    Dial {
        ship: ObjectId,
        code: String,
    },
    /// Odsłonięcie własnej tarczy.
    Reveal {
        ship: ObjectId,
    },
    /// Rzut kośćmi: najpierw czerwone, potem zielone.
    Roll {
        #[serde(default)]
        red: u8,
        #[serde(default)]
        green: u8,
    },
    /// Losowy indeks `0..n`.
    Index {
        n: u32,
    },
    /// Rzut o pierwszego gracza rundy (krok 10c.1).
    FirstPlayer,
    /// Losowanie lub ponowienie losowania scenariusza przez obu graczy.
    Mission,
    Chat(String),
    /// Własny statek testowy z katalogu (`testships::CATALOG`), ze startowymi licznikami.
    TestShip(usize),
    /// Import XWS albo linku YASB z pliku i wystawienie eskadry (`SpawnSquad`).
    Squad(String),
    /// Jak Squad, potem potwierdzenie trzech przeszkód z tej samej listy.
    SquadWithObstacles(String),
    /// Okno importu z listą z pliku (bez wystawiania).
    ImportWindow(String),
    /// Panel kart wybranego statku rozwinięty albo zwinięty (alias `Cards(.., panel: _)`).
    ShowCards(bool),
    /// Nakładka kart: paski eskadr (własny, przeciwnika) i panel wybranego statku.
    Cards {
        own: bool,
        opponent: bool,
        panel: bool,
    },
    /// Panel kart w widoku tekstowym (`true`) albo obrazów.
    CardText(bool),
    /// Powiększenie karty pilota (`upgrade: None`) albo ulepszenia o indeksie.
    HoverCard {
        ship: ObjectId,
        #[serde(default)]
        upgrade: Option<u8>,
    },
    /// Podgląd kart statku jak po najechaniu kursorem na statek na stole.
    HoverShip(ObjectId),
    /// Podgląd kart statku po najechaniu włączony albo wyłączony.
    ShipPeek(bool),
    /// Wybór statku gry (do zrzutu z panelem statku).
    SelectShip(ObjectId),
    /// Czekaj, aż `seq` stanu osiągnie wartość.
    WaitSeq(u64),
    /// Czekaj, aż na macie będzie co najmniej tyle statków.
    WaitShips(u32),
    /// Identyfikator maty hosta z sesji (u gościa po odebraniu ramki).
    WaitHostMat(String),
    /// Pauza w milisekundach.
    Sleep(u64),
    /// Ręczna pauza wspólnego zegara. Kolejny krok czeka na stan hosta.
    PauseClock(bool),
    WaitClockPaused(bool),
    /// Wypisz `seq` i `state_hash` na stdout.
    PrintHash,
    /// Każda następna akcja ma przechodzić przez te same blokady, co zwykła partia.
    LiveRules(bool),
    /// Krok wykonywany przez gościa w tym samym procesie (`bot: true`).
    Guest(Box<Step>),
    /// Wybór statku gry (jak klik w statek): konsola statku pokazuje go.
    OpenMenu(ObjectId),
    /// Czekaj na wybór statku i otwartą zakładkę, bez zmieniania ich w skrypcie.
    WaitConsole(ObjectId, String),
    /// Zdejmuje wybór statku (konsola znika).
    CloseMenu,
    /// Zakładka `More` konsoli z sekcjami `All moves` i `Other maneuver` rozwiniętymi albo
    /// zwiniętymi.
    ExpandMenu {
        all_moves: bool,
        other: bool,
    },
    /// Podgląd wyrównania własnego statku z kodu ruchu z wyrównaniem (`rl1`, `cr3`, `vlf2` ...);
    /// wybiera statek. Każdy inny kod (manewr, dopalacz, adjust) to błąd skryptu.
    PreviewAlign {
        ship: ObjectId,
        code: String,
    },
    /// Gasi podgląd wyrównania.
    CancelPreview,
    /// Przejście do następnej fazy (`Action::NextPhase`, krok 10c.3).
    NextPhase,
    /// Rzut o pierwszego gracza rundy (to samo co `FirstPlayer`; przycisk `Roll first player`).
    RollFirstPlayer,
    /// Przy `bot: true` czynny gracz wynika z rzutu o pierwszeństwo.
    /// Współrzędne w µm dla obu możliwych wykonawców kroku.
    PlaceSatellite {
        host: Point,
        guest: Point,
        #[serde(default)]
        heading: i32,
    },
    /// Wykonuje gracz wyznaczony przez rzut lub kolejność rozstawienia.
    /// W parze skryptów bez bota oba procesy podają tę samą listę pozycji.
    PlaceObstacle {
        id: ObjectId,
        pose: Pose,
        #[serde(default)]
        flipped: bool,
    },
    /// Do zrzutów po losowym rzucie. Bot wykonuje ten krok tylko w swojej kolejce.
    PlaceIfTurn(Action),
    /// Wybierz na stole przeszkodę albo kolejny cel, bez zatwierdzania pozycji.
    PreviewPlacement {
        #[serde(default)]
        obstacle: Option<ObjectId>,
        #[serde(default)]
        degrees: i32,
        #[serde(default)]
        flipped: bool,
    },
    /// Każdy statek umieszcza właściciel w kolejności wynikającej ze stanu.
    /// W trybie bota wspólna lista, przy dwóch oknach osobna lista na gracza.
    DeployShips(Vec<(ObjectId, Pose)>),
    /// Atak zadeklarowany statkiem `ship` na statek przeciwnika `target`; `weapon` jak w akcji
    /// (`Primary(arc: 0)`, `Card(card: 1)`), bez niego broń jak po kliknięciu celu w menu.
    Engage {
        ship: ObjectId,
        target: ObjectId,
        #[serde(default)]
        weapon: Option<Weapon>,
    },
    /// Rezygnacja z aktywacji albo z ataku.
    Pass(ObjectId),
    /// Krok, który zasady mają odrzucić: skrypt idzie dalej po odrzuceniu z błędem zasad
    /// (toast jak w grze), a kończy się błędem, gdy akcja przejdzie.
    ExpectRejected(Box<Step>),
    /// Wskazanie przeciwnikowi (ramka `Signal` poza logiem); czeka na połączenie z peerem.
    Signal(Signal),
    /// Czekaj, aż na ekranie będzie co najmniej tyle żywych znaczników wskazań.
    WaitPointers(u32),
    /// Klik przycisku zdolności pod kartą własnego statku (krok 10c.4): `upgrade: None` to
    /// karta pilota, `label` to napis przycisku (`Spend charge`, `Spend Force`, `Use` albo
    /// etykieta z `abilities.json`). Przycisk, którego karta nie ma, to błąd skryptu.
    UseAbility {
        ship: ObjectId,
        #[serde(default)]
        upgrade: Option<u8>,
        label: String,
    },
    /// Nakładka łuku statku (etap 11): `arc` jak w danych kart (`Front Arc`, `Single Turret
    /// Arc` ...) albo `Range` (pasma dookoła); nieznana nazwa to błąd skryptu.
    Measure {
        ship: ObjectId,
        arc: String,
    },
    /// Wolna miarka między punktami (mm rdzenia).
    Ruler {
        from: (f32, f32),
        to: (f32, f32),
    },
    /// Linijka 1-3 przy krawędzi maty najbliższej punktowi (mm rdzenia).
    EdgeRuler((f32, f32)),
    /// Physical setup template, anchored at the middle of its starting edge (mm).
    SetupTemplate {
        kind: String,
        at: (f32, f32),
        degrees: i32,
    },
    /// Show the selected ship's last executed template, or hide it.
    ShowTemplate(Option<ObjectId>),
    /// "Show opponent": linie pomiarów jako `Signal::Segment` (czeka na połączenie z peerem).
    ShowMeasure,
    /// Czyści miarki i nakładkę.
    ClearMeasure,
    /// Atak krok po kroku (krok 12b.2, przed panelem walki z 12b.8): rzut kości ataku bieżącego
    /// ataku (liczba z rdzenia, `rules::attack_dice`).
    AttackRoll,
    /// Rzut kości obrony bieżącego ataku (`rules::defense_dice`).
    DefenseRoll,
    /// "Done" w oknie modyfikacji kości (`Action::EndDiceStep`).
    EndDice,
    /// "Apply damage" obrońcy: obrażenia z wyniku porównania (`rules::outcome`), także 0/0.
    ApplyDamage,
    /// Ustawienie z `settings.ron` po nazwie pola i wartości tekstem (krok UI.2).
    Setting(String, String),
    /// Klawisz z tabeli klawiszy po nazwie (`"2"`, `"Tab"`, `"Enter"`, `"Ctrl+Z"` ...), jak
    /// naciśnięty przez gracza; tylko gracz, nie `Guest(...)`.
    Key(String),
    /// Zakładka konsoli statku po nazwie (`Fly`, `Attack`, `Tokens`, `Measure`, `More`; krok
    /// UI.4); działa po wyborze statku.
    ConsoleTab(String),
    /// Przewinięcie doku kart do tylu punktów od góry (krok UI.5; zrzut ulepszeń pod kartą
    /// pilota).
    CardScroll(f32),
    /// Nakładka interfejsu po nazwie (krok UI.6): `menu`, `settings`, `controls`, `none`;
    /// jak `Setting`, działa też bez sesji (ekran startowy).
    UiOpen(String),
    /// Okno kości zdolności (krok 12b.7, `dice3d::AbilityDice::open`): tytuł i liczba kości
    /// jednego koloru (`red` albo `green`).
    DiceWindow {
        title: String,
        #[serde(default)]
        red: u8,
        #[serde(default)]
        green: u8,
    },
    /// `Roll` w oknie kości zdolności (kości lądują w jego tacce).
    DiceWindowRoll,
    /// Zamknięcie okna kości zdolności (jak po rozpatrzeniu zdolności).
    CloseDiceWindow,
    /// Klik w kartę własnego statku (krok P.5, tabela P-D7): `slot` to `Pilot` albo
    /// `Upgrade(i)`. Karta z kilkoma zdolnościami z danych bez `pick` otwiera menu przy karcie,
    /// z `pick` wykonuje pozycję menu o tym indeksie (od 0). Wybiera statek (dok pokazuje kartę).
    ClickCard {
        ship: ObjectId,
        slot: CardSlot,
        #[serde(default)]
        pick: Option<u8>,
    },
    /// Klik w kratkę ładunku karty (wydanie 1 ładunku tej karty).
    ClickCharge {
        ship: ObjectId,
        slot: CardSlot,
    },
    /// Klik w glif Mocy statku (wydanie 1 Mocy).
    ClickForce(ObjectId),
    SelectDice(Vec<u8>),
    ClickToken(ObjectId, String),
    SetFace {
        die: u8,
        face: icewing_core::state::DieFace,
    },
    Damage {
        ship: ObjectId,
        hits: u8,
        crits: u8,
    },
    Repair {
        ship: ObjectId,
        card: u8,
    },
    /// Klik w obiekt na stole, przez konsolę i panel zdolności.
    ClickTarget(ObjectId),
    ShiftClickTarget(ObjectId),
    /// Oczekiwany wynik wybranej linii zadeklarowanego ataku.
    ExpectObstructed(bool),
    /// Potwierdzona liczba rzuconych czerwonych kości przed przerzutami.
    ExpectAttackDice(u8),
    /// Sprawdza kolejność lokalnego wyboru przed zatwierdzeniem.
    ConfirmTargets(Vec<ObjectId>),
    Pick(icewing_core::action::AbilityInput),
    AbilityRoll,
    CardReroll,
    AssignSecret(String),
    RevealCondition,
    CombatNext,
    /// Wybierz własny statek i rozpocznij wybór celu akcji lub manewru SLAM.
    ArmAction {
        ship: ObjectId,
        action: ActionKind,
    },
    /// Zadeklaruj akcję scenariusza tak jak z paska. Brak celu zużywa akcję.
    ScenarioAction(ObjectId),
    /// Czekaj, aż nakładka zasięgu z silnika będzie tego rodzaju: `none`, `bands`, `limit`
    /// (P.7, sprawdzanie bez oczu); tylko gracz.
    ExpectOverlay(String),
    /// Dokładne pasma po ExpectOverlay, łącznie z powtórzeniami.
    ExpectBands(Vec<(rules::Sector, u8)>),
    ExpectCounter {
        ship: ObjectId,
        counter: icewing_core::state::Counter,
        value: u16,
    },
    /// Urządzenia na macie w kolejności wystawienia i ich bezpieczniki.
    ExpectDevices(Vec<(icewing_core::geometry::device::DeviceKind, u8)>),
    ExpectToken {
        ship: ObjectId,
        token: icewing_core::state::Token,
        count: u16,
    },
    ExpectScore {
        host: u16,
        guest: u16,
        finished: bool,
    },
}

impl Step {
    /// Krok wykonywany w pierwszej klatce (kamera, statki lokalne).
    fn is_local(&self) -> bool {
        matches!(
            self,
            Step::Camera { .. } | Step::TopView | Step::Ship { .. } | Step::Select(_)
        )
    }
}

fn default_player() -> u8 {
    1
}

impl Script {
    pub fn parse(text: &str) -> Result<Self, String> {
        ron::from_str(text).map_err(|e| e.to_string())
    }

    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("nie można odczytać {}: {e}", path.display()))?;
        let mut s =
            Self::parse(&text).map_err(|e| format!("błąd skryptu {}: {e}", path.display()))?;
        s.dir = path.parent().map(std::path::Path::to_path_buf);
        Ok(s)
    }

    /// Ścieżka listy z kroku: względna liczy się od folderu skryptu.
    pub fn list_path(dir: Option<&std::path::Path>, file: &str) -> std::path::PathBuf {
        let p = std::path::PathBuf::from(file);
        match dir {
            Some(d) if p.is_relative() => d.join(p),
            _ => p,
        }
    }

    /// Czy skrypt stawia statki.
    #[cfg(test)]
    pub fn has_ships(&self) -> bool {
        self.steps.iter().any(|s| matches!(s, Step::Ship { .. }))
    }

    /// Statki do postawienia i indeks statku do wybrania.
    pub fn ships(&self) -> (Vec<ShipSpec>, Option<usize>) {
        let mut ships = Vec::new();
        let mut select = None;
        for step in &self.steps {
            match step {
                Step::Ship {
                    ship,
                    pilot,
                    player,
                    at,
                    heading,
                } => {
                    let pilot = (!pilot.is_empty()).then(|| pilot.clone());
                    ships.push(ShipSpec {
                        name: pilot.clone().unwrap_or_else(|| ship.clone()),
                        game: None,
                        base_mm: None,
                        ship: Some(ship.clone()),
                        pilot,
                        player: *player,
                        pose: (
                            (at.0 * 1000.0).round() as i32,
                            (at.1 * 1000.0).round() as i32,
                            ((heading.rem_euclid(360.0)) * 1000.0).round() as i32 % 360_000,
                        ),
                        plate: None,
                    });
                }
                Step::Select(i) => select = Some(*i),
                _ => {}
            }
        }
        (ships, select)
    }

    /// Wynik skryptu dla kamery (albo `None`, gdy skrypt jej nie rusza).
    pub fn camera(&self) -> Option<OrbitCamera> {
        self.steps.iter().fold(None, |cam, step| match *step {
            Step::Camera {
                focus,
                heading,
                pitch,
                distance,
            } => Some(OrbitCamera::from_script(focus, heading, pitch, distance)),
            Step::TopView => Some(OrbitCamera::top_view()),
            _ => cam,
        })
    }
}

/// Zasób z wczytanym skryptem.
#[derive(Resource)]
pub struct LoadedScript(pub Script);

/// Postęp kroków gry. Bez skryptu zasobu nie ma.
#[derive(Resource, Debug)]
pub struct ScriptRunner {
    steps: Vec<Step>,
    dir: Option<std::path::PathBuf>,
    next: usize,
    /// Początek czekania na bieżący krok (s od startu).
    waiting_since: Option<f64>,
    sleep_until: Option<f64>,
    pub done: bool,
    pub live_rules: bool,
    pub restore_rules: bool,
    pub failed: Option<String>,
    /// Akcja kroku `ExpectRejected` wysłana, czekamy na odrzucenie przez zasady.
    awaiting_reject: bool,
}

impl ScriptRunner {
    pub fn new(script: &Script) -> Self {
        let steps: Vec<Step> = script
            .steps
            .iter()
            .filter(|s| !s.is_local())
            .cloned()
            .collect();
        Self {
            done: steps.is_empty(),
            live_rules: false,
            restore_rules: false,
            steps,
            dir: script.dir.clone(),
            next: 0,
            waiting_since: None,
            sleep_until: None,
            failed: None,
            awaiting_reject: false,
        }
    }
}

pub struct ScriptPlugin;

impl Plugin for ScriptPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, run_script)
            .add_systems(Update, run_game_steps.in_set(GameSet).after(poll_sessions));
    }
}

/// Sesja gotowa na kolejny krok: bez propozycji w drodze i bez własnego rzutu w toku; gość
/// dodatkowo zgodny z hostem (host działa także bez gościa, jak w grze).
fn idle(s: &Session) -> bool {
    (s.is_live() || s.me() == PlayerId::Host) && !s.phase_ready(s.me()) && Game::can_roll(s)
}

/// Kod ruchu z wyrównaniem -> ruch do podglądu (inne kody: błąd skryptu).
fn align_code(code: &str) -> Result<(AlignedMove, RollOffset), String> {
    match parse_code(code) {
        Ok(Move::Action(a)) => AlignedMove::from_action(a).ok_or_else(|| {
            format!("PreviewAlign: {code} is not a move with alignment (no preview for it)")
        }),
        Ok(Move::Maneuver(_)) => Err(format!(
            "PreviewAlign: {code} is a maneuver (maneuvers have no preview)"
        )),
        Err(e) => Err(format!("bad move code {code}: {e:?}")),
    }
}

/// Zdejmuje opakowania kroku: `(gość, oczekiwane odrzucenie, krok właściwy)`; `Guest` i
/// `ExpectRejected` mogą być w dowolnej kolejności.
fn peel(step: &Step) -> (bool, bool, Step) {
    let (mut guest, mut expect) = (false, false);
    let mut cur = step;
    loop {
        match cur {
            Step::Guest(inner) => {
                guest = true;
                cur = inner;
            }
            Step::ExpectRejected(inner) => {
                expect = true;
                cur = inner;
            }
            other => return (guest, expect, other.clone()),
        }
    }
}

/// Kod ruchu -> akcja.
fn move_action(ship: ObjectId, code: &str) -> Result<Action, String> {
    match parse_code(code) {
        Ok(Move::Maneuver(maneuver)) => Ok(Action::ExecuteManeuver { ship, maneuver }),
        Ok(Move::Action(action_move)) => Ok(Action::ExecuteActionMove { ship, action_move }),
        Err(e) => Err(format!("bad move code {code}: {e:?}")),
    }
}

enum Outcome {
    /// Krok wykonany.
    Done,
    /// Warunek jeszcze niespełniony.
    Wait,
    /// Krok wykonany, ale zostawia resztę (`Roll` z dwoma kolorami).
    Then(Step),
}

/// Otoczenie kroku gry: wybór statku, dane kart, okna.
struct Ctx<'a> {
    select: &'a mut SelectGameShip,
    selected: Option<ObjectId>,
    pack: &'a Pack,
    import: &'a mut ImportState,
    cards: &'a mut CardsUi,
    dir: Option<&'a std::path::Path>,
    console: &'a mut ConsoleState,
    preview: &'a mut AlignPreview,
    pointers: &'a mut Pointers,
    measure: &'a mut Measure,
    settings: &'a mut AppSettings,
    keys: &'a mut UiCmds,
    dice: &'a mut combat::Selection,
    /// Krok gracza (nie bota): wskazanie dostaje echo lokalne.
    echo: bool,
}

fn read_list(dir: Option<&std::path::Path>, file: &str) -> Result<String, String> {
    let path = Script::list_path(dir, file);
    std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Wykonuje krok gry w sesji (gracz albo bot). `Wait` = jeszcze nie teraz.
fn exec(
    s: &mut Session,
    step: &Step,
    cx: &mut Ctx,
    now: f64,
    sleep_until: &mut Option<f64>,
) -> Result<Outcome, String> {
    // Kroki czekania nie wymagają bezczynności sesji.
    match step {
        Step::WaitSeq(n) => {
            return Ok(if s.state().seq >= *n {
                Outcome::Done
            } else {
                Outcome::Wait
            });
        }
        Step::WaitHostMat(id) => {
            return Ok(if s.host_mat() == Some(id.as_str()) {
                Outcome::Done
            } else {
                Outcome::Wait
            });
        }
        Step::WaitClockPaused(paused) => {
            return Ok(if s.clock_paused() == *paused {
                Outcome::Done
            } else {
                Outcome::Wait
            });
        }
        Step::WaitShips(n) => {
            let n = usize::try_from(*n).unwrap_or(usize::MAX);
            return Ok(if s.state().ships.len() >= n {
                Outcome::Done
            } else {
                Outcome::Wait
            });
        }
        Step::Sleep(ms) => {
            let until = *sleep_until.get_or_insert(now + *ms as f64 / 1000.0);
            if now < until {
                return Ok(Outcome::Wait);
            }
            *sleep_until = None;
            return Ok(Outcome::Done);
        }
        Step::SelectShip(id) => {
            cx.select.0 = Some(*id);
            return Ok(Outcome::Done);
        }
        Step::ImportWindow(file) => {
            cx.import.text = read_list(cx.dir, file)?;
            cx.import.open = true;
            return Ok(Outcome::Done);
        }
        Step::ShowCards(on) => {
            cx.cards.panel_open = *on;
            cx.settings.layout.hide_cards = !*on;
            return Ok(Outcome::Done);
        }
        Step::Cards {
            own,
            opponent,
            panel,
        } => {
            cx.cards.own_open = *own;
            cx.cards.panel_open = *panel;
            cx.settings.layout.hide_opponent = !*opponent;
            cx.settings.layout.hide_cards = !*panel;
            return Ok(Outcome::Done);
        }
        Step::CardText(on) => {
            cx.settings.card_view = if *on {
                CardView::Descriptions
            } else {
                CardView::Original
            };
            return Ok(Outcome::Done);
        }
        Step::HoverCard { ship, upgrade } => {
            cx.cards.force_hover = Some(CardKey {
                ship: *ship,
                slot: upgrade.map_or(CardSlotLocal::Pilot, CardSlotLocal::Upgrade),
            });
            return Ok(Outcome::Done);
        }
        Step::HoverShip(id) => {
            cx.cards.force_peek = Some(*id);
            return Ok(Outcome::Done);
        }
        Step::ShipPeek(on) => {
            cx.settings.hover_cards = *on;
            return Ok(Outcome::Done);
        }
        Step::CardScroll(y) => {
            cx.cards.scroll_to = Some(*y);
            return Ok(Outcome::Done);
        }
        Step::Setting(name, value) => {
            settings::set(cx.settings, name, value).map_err(|e| format!("Setting: {e}"))?;
            return Ok(Outcome::Done);
        }
        Step::OpenMenu(id) => {
            cx.select.0 = Some(*id);
            return Ok(Outcome::Done);
        }
        Step::WaitConsole(id, name) => {
            if !cx.echo {
                return Err("WaitConsole requires a local player".into());
            }
            let tab =
                Tab::parse(name).ok_or_else(|| format!("WaitConsole: unknown tab '{name}'"))?;
            return Ok(
                if cx.selected == Some(*id)
                    && cx.select.0.is_none()
                    && !cx.console.collapsed
                    && cx.console.tab_request.is_none()
                    && cx.console.tab == tab
                {
                    Outcome::Done
                } else {
                    Outcome::Wait
                },
            );
        }
        Step::CloseMenu => {
            cx.console.deselect = true;
            return Ok(Outcome::Done);
        }
        Step::ExpandMenu { all_moves, other } => {
            cx.console.tab_request = Some(Tab::More);
            cx.console.more_request = Some((*all_moves, *other));
            return Ok(Outcome::Done);
        }
        Step::ConsoleTab(name) => {
            let tab =
                Tab::parse(name).ok_or_else(|| format!("ConsoleTab: unknown tab '{name}'"))?;
            cx.console.tab_request = Some(tab);
            return Ok(Outcome::Done);
        }
        Step::CancelPreview => {
            cx.preview.0 = None;
            return Ok(Outcome::Done);
        }
        Step::WaitPointers(n) => {
            let n = usize::try_from(*n).unwrap_or(usize::MAX);
            return Ok(if cx.pointers.live.len() >= n {
                Outcome::Done
            } else {
                Outcome::Wait
            });
        }
        Step::Measure { ship, arc } => {
            let kind = crate::measure::parse_arc(arc)
                .ok_or_else(|| format!("Measure: unknown arc '{arc}'"))?;
            cx.measure.arc = Some((*ship, kind));
            return Ok(Outcome::Done);
        }
        Step::Ruler { from, to } => {
            let p = |v: (f32, f32)| Point {
                x: (v.0 * 1000.0).round() as i32,
                y: (v.1 * 1000.0).round() as i32,
            };
            cx.measure.ruler = Some((p(*from), p(*to)));
            return Ok(Outcome::Done);
        }
        Step::EdgeRuler(at) => {
            cx.measure.edge = Some(Point {
                x: (at.0 * 1000.0).round() as i32,
                y: (at.1 * 1000.0).round() as i32,
            });
            return Ok(Outcome::Done);
        }
        Step::ClearMeasure => {
            cx.measure.clear();
            return Ok(Outcome::Done);
        }
        Step::ShowMeasure => {
            if !s.is_live() {
                return Ok(Outcome::Wait);
            }
            for signal in crate::measure::show_signals(s.state(), cx.measure) {
                s.signal(signal);
                if cx.echo {
                    cx.pointers.add(s.state(), s.me(), signal);
                }
            }
            return Ok(Outcome::Done);
        }
        Step::ScenarioAction(ship) => {
            if !cx.echo {
                return Err("ScenarioAction requires a local player".into());
            }
            if !idle(s) {
                return Ok(Outcome::Wait);
            }
            cx.select.0 = Some(*ship);
            cx.console.tab_request = Some(Tab::Fly);
            return Ok(
                match crate::ui2::action_bar::arm_scenario(s, cx.console, *ship)? {
                    Some(a) => Outcome::Then(Step::Act(a)),
                    None => Outcome::Done,
                },
            );
        }
        Step::ArmAction { ship, action } => {
            if !cx.echo {
                return Err("ArmAction: only for the player, not Guest(...)".into());
            }
            if s.state().ship(*ship).is_none_or(|x| x.owner != s.me()) {
                return Err(format!("ArmAction: ship {ship} is not ours"));
            }
            if *action == ActionKind::Slam {
                if !idle(s) {
                    return Ok(Outcome::Wait);
                }
                let bar = rules::action_bar(s.state(), *ship);
                let entry = bar
                    .iter()
                    .find(|e| e.kind == icewing_core::squad::BarKind::Slam)
                    .ok_or("ArmAction: no SLAM on the bar")?;
                if !crate::ui2::action_bar::action_window(s, *ship) {
                    return Err("ArmAction: no current action step for SLAM".into());
                }
                cx.select.0 = Some(*ship);
                cx.console.tab_request = Some(Tab::Fly);
                crate::ui2::action_bar::arm_slam(cx.console, cx.preview, *ship, entry.color);
                return Ok(Outcome::Done);
            }
            if icewing_core::rules::action_range(s.state(), *ship, *action).is_none() {
                return Err(format!("ArmAction: {action:?} has no target"));
            }
            if *action == ActionKind::Coordinate {
                if !idle(s) {
                    return Ok(Outcome::Wait);
                }
                let bar = if rules::action_window(s.state(), *ship) {
                    rules::available_actions(s.state(), *ship)
                } else {
                    rules::action_bar(s.state(), *ship)
                };
                let entry = bar
                    .iter()
                    .find(|e| e.kind == (*action).into())
                    .ok_or("ArmAction: no coordinate on the bar")?;
                cx.select.0 = Some(*ship);
                cx.console.tab_request = Some(Tab::Fly);
                return Ok(
                    match crate::ui2::action_bar::arm_coordinate(s, cx.console, *ship, entry.color)?
                    {
                        Some(a) => Outcome::Then(Step::Act(a)),
                        None => Outcome::Done,
                    },
                );
            }
            cx.select.0 = Some(*ship);
            cx.console.pick = Some(Pick::Action {
                ship: *ship,
                kind: *action,
                difficulty: Difficulty::White,
            });
            return Ok(Outcome::Done);
        }
        Step::ExpectAttackDice(expected) => {
            let dice = s.state().attack.as_ref().map(|a| a.rolled_dice[0]);
            if dice != Some(*expected) {
                return Err(format!(
                    "Expected {expected} rolled attack dice, got {dice:?}"
                ));
            }
            return Ok(Outcome::Done);
        }
        Step::ExpectObstructed(expected) => {
            let Some(attack) = s.state().attack.as_ref() else {
                return Err("ExpectObstructed: no attack".into());
            };
            if attack.obstructed != *expected {
                return Err(format!(
                    "Expected obstructed={expected}, got {}",
                    attack.obstructed
                ));
            }
            return Ok(Outcome::Done);
        }
        Step::ExpectScore {
            host,
            guest,
            finished,
        } => {
            let st = s.state();
            let got = (
                st.players[0].score,
                st.players[1].score,
                st.mission.finished(),
            );
            if got != (*host, *guest, *finished) {
                return Err(format!(
                    "Expected {host}–{guest}, finished={finished}, got {got:?}"
                ));
            }
        }
        Step::ExpectCounter {
            ship,
            counter,
            value,
        } => {
            let got = s
                .state()
                .ship(*ship)
                .ok_or("ExpectCounter: unknown ship")?
                .counter(*counter);
            if got != *value {
                return Err(format!(
                    "Ship {ship} {counter:?}: expected {value}, got {got}"
                ));
            }
        }
        Step::ExpectDevices(expected) => {
            let got: Vec<_> = s
                .state()
                .devices
                .tokens
                .iter()
                .map(|d| (d.kind, d.fuses))
                .collect();
            if got != *expected {
                return Err(format!("Expected devices {expected:?}, got {got:?}"));
            }
        }
        Step::ExpectToken { ship, token, count } => {
            let got = s
                .state()
                .ship(*ship)
                .ok_or("ExpectToken: unknown ship")?
                .token_count(*token);
            if got != *count {
                return Err(format!(
                    "Ship {ship} {token:?}: expected {count}, got {got}"
                ));
            }
        }
        Step::ExpectBands(expected) => {
            if !cx.echo {
                return Err("ExpectBands requires a local player".into());
            }
            let mut got = crate::measure::display_overlay(s, cx.console, cx.measure, cx.pointers)
                .and_then(|o| crate::measure::auto_shape(s.state(), o))
                .ok_or("ExpectBands: no overlay")?
                .fills;
            got.sort_unstable();
            let mut want = expected.clone();
            want.sort_unstable();
            if got != want {
                return Err(format!("Expected bands {want:?}, got {got:?}"));
            }
        }
        Step::ExpectOverlay(name) => {
            if !cx.echo {
                return Err("ExpectOverlay: only for the player, not Guest(...)".into());
            }
            if !["none", "bands", "limit"].contains(&name.as_str()) {
                return Err(format!(
                    "ExpectOverlay: unknown overlay '{name}' (none, bands, limit)"
                ));
            }
            let now = crate::measure::overlay_name(crate::measure::display_overlay(
                s,
                cx.console,
                cx.measure,
                cx.pointers,
            ));
            return Ok(if now == name {
                Outcome::Done
            } else {
                Outcome::Wait
            });
        }
        Step::Signal(signal) => {
            // Bez połączenia sesja porzuca sygnał: czekamy, aż peer jest na żywo.
            if !s.is_live() {
                return Ok(Outcome::Wait);
            }
            s.signal(*signal);
            if cx.echo {
                cx.pointers.add(s.state(), s.me(), *signal);
            }
            return Ok(Outcome::Done);
        }
        _ => {}
    }
    if !idle(s) {
        return Ok(Outcome::Wait);
    }
    match step {
        Step::ClickTarget(id) | Step::ShiftClickTarget(id) => {
            if !cx.console.picking() {
                return Ok(Outcome::Wait);
            }
            if !cx.echo || !cx.console.target_exists(s.state(), *id) {
                return Err("ClickTarget requires a local player and a target on the table".into());
            }
            cx.console.target_clicks.push(TargetClick {
                target: *id,
                shift: matches!(step, Step::ShiftClickTarget(_)),
            });
        }
        Step::ConfirmTargets(expected) => {
            if !cx.echo || !cx.console.ability.active {
                return Err("No local target selection".into());
            }
            let input = cx.console.ability.selection();
            if input != icewing_core::action::AbilityInput::Ships(expected.clone()) {
                return Err(format!("Expected targets {expected:?}, got {input:?}"));
            }
            s.propose(Action::AbilityInput { input });
        }
        Step::Pick(input) => s.propose(Action::AbilityInput {
            input: input.clone(),
        }),
        Step::AssignSecret(key) => {
            if !s.commit_condition(key) {
                return Err("cannot commit secret condition".into());
            }
        }
        Step::RevealCondition => {
            let input = crate::ui2::ability::reveal_input(s)
                .ok_or("no matching private condition to reveal")?;
            s.propose(Action::AbilityInput { input });
        }
        Step::CardReroll => {
            cx.dice.sync(s.state());
            s.roll(crate::ui2::ability::reroll(
                s.state(),
                s.me(),
                &cx.dice.dice,
            )?);
        }
        Step::AbilityRoll => {
            let (who, _, spec) =
                crate::ui2::dice::required_roll(s.state()).ok_or("no card roll")?;
            if who != s.me() {
                return Err("wrong player for card roll".into());
            }
            s.roll(spec);
        }
        // SquadWithObstacles może czekać na wymianę list nawet bez propozycji w kolejce.
        Step::Act(Action::SelectObstacles { .. }) if s.pending_squad().is_some() => {
            return Ok(Outcome::Wait);
        }
        Step::Manual(cmd) => {
            if s.manual_pending() || !s.is_live() {
                return Ok(Outcome::Wait);
            }
            s.manual_command(*cmd)?;
        }
        Step::Act(a) => s.propose(a.clone()),
        Step::PlaceIfTurn(action) => {
            let actor = match action {
                Action::PlaceObstacle { .. } | Action::PlaceObstacleFlipped { .. } => {
                    rules::obstacle::placing(s.state())
                }
                Action::PlaceSatellite { .. } => rules::mission::placing(s.state()),
                _ => return Err("PlaceIfTurn expects PlaceObstacle or PlaceSatellite".into()),
            };
            if actor == Some(s.me()) {
                s.propose(action.clone());
            }
        }
        Step::PreviewPlacement {
            obstacle,
            degrees,
            flipped,
        } => {
            use crate::measure::{Tool, obstacles::Grab};
            let st = s.state();
            if !cx.echo {
                return Err("PreviewPlacement requires the local player".into());
            }
            let degrees = degrees.rem_euclid(360);
            cx.measure.tool = if let Some(id) = obstacle {
                let mut grab = st
                    .obstacles
                    .token(*id)
                    .and_then(|token| Grab::new(st, token))
                    .filter(|grab| grab.active(st, s.me()))
                    .ok_or_else(|| format!("Cannot pick up obstacle {id}"))?;
                grab.rotate(degrees);
                if grab.flipped() != *flipped {
                    grab.flip();
                }
                Tool::Obstacle(grab)
            } else if rules::mission::placing(st) == Some(s.me()) {
                Tool::Satellite {
                    scenario: st.mission.scenario,
                    index: st.mission.satellites().len(),
                    heading: degrees * 1000,
                }
            } else {
                return Err("No local objective placement".into());
            };
        }
        Step::DeployShips(ships) => {
            let st = s.state();
            if !rules::deployment::active(st) {
                return Err("DeployShips requires a mission with obstacles".into());
            }
            let mut pending = false;
            for &(id, pose) in ships {
                let ship = st
                    .ship(id)
                    .ok_or_else(|| format!("DeployShips: no ship {id}"))?;
                if rules::deployment::placed(st, id) {
                    if ship.pose != pose {
                        return Err(format!("DeployShips: ship {id} has a different position"));
                    }
                } else {
                    pending = true;
                    if ship.owner == s.me() && rules::deployment::current(st, id) {
                        rules::deployment::check(st, s.me(), id, pose)
                            .map_err(|e| format!("DeployShips: ship {id}: {e}"))?;
                        s.propose(Action::SetPose { object: id, pose });
                        return Ok(Outcome::Wait);
                    }
                }
            }
            return Ok(if pending {
                Outcome::Wait
            } else {
                Outcome::Done
            });
        }
        Step::PlaceObstacle { id, pose, flipped } => {
            if let Some(token) = s.state().obstacles.token(*id)
                && let Some(already) = token.pose
            {
                if already == *pose && token.flipped() == *flipped {
                    return Ok(Outcome::Done);
                }
                return Err(format!(
                    "PlaceObstacle: {id} has a different position or side"
                ));
            }
            let Some(actor) = rules::obstacle::placing(s.state()) else {
                return Err(
                    "PlaceObstacle requires six selected obstacles, objectives and a setup roll"
                        .into(),
                );
            };
            if actor != s.me() {
                return Ok(Outcome::Wait);
            }
            s.propose(Action::place_obstacle(*id, *pose, *flipped));
        }
        Step::PlaceSatellite {
            host,
            guest,
            heading,
        } => {
            let Some(actor) = rules::mission::placing(s.state()) else {
                return Err("PlaceSatellite requires a setup roll and an unfinished layout".into());
            };
            if actor != s.me() {
                return Ok(Outcome::Wait);
            }
            let center = if actor == PlayerId::Host {
                *host
            } else {
                *guest
            };
            s.propose(Action::PlaceSatellite {
                center,
                heading: *heading,
            });
        }
        Step::Move { ship, code } => s.propose(move_action(*ship, code)?),
        Step::Dial { ship, code } => match parse_code(code) {
            Ok(Move::Maneuver(m)) => s.commit_dial(*ship, m),
            _ => return Err(format!("{code} is not a dial maneuver")),
        },
        Step::Reveal { ship } => {
            if !s.reveal_dial(*ship) {
                return Err(format!("ship {ship} has no dial of ours to reveal"));
            }
        }
        Step::Roll { red, green } => {
            let (color, count, rest) = match (*red, *green) {
                (0, 0) => return Err("Roll without dice".into()),
                (0, g) => (DieColor::Green, g, None),
                (r, 0) => (DieColor::Red, r, None),
                (r, g) => (DieColor::Red, r, Some(Step::Roll { red: 0, green: g })),
            };
            s.roll(RollSpec::Dice { color, count });
            if let Some(rest) = rest {
                return Ok(Outcome::Then(rest));
            }
        }
        Step::Index { n } => s.roll(RollSpec::Index { n: *n }),
        Step::FirstPlayer => s.roll(RollSpec::FirstPlayer),
        Step::Mission => s.roll(RollSpec::Mission),
        Step::Chat(t) => s.propose(Action::Chat { text: t.clone() }),
        Step::TestShip(i) => place_test_ship(s, *i),
        Step::Squad(file) | Step::SquadWithObstacles(file) => {
            let text = read_list(cx.dir, file)?;
            let (list, r) = cx
                .import
                .links
                .import(&text, cx.pack, None)
                .map_err(|e| format!("Squad {file}: {e}"))?;
            for w in &r.warnings {
                info!("script: squad {file}: {w}");
            }
            let xws = list.obstacles;
            let confirm = matches!(step, Step::SquadWithObstacles(_));
            if confirm && !rules::obstacle::valid_selection(&xws) {
                return Err(format!("Squad {file}: invalid obstacle selection"));
            }
            // W zwykłej partii lokalny interfejs wysyła trójkę sam.
            // SquadWithObstacles wysyła ją jako własny, sekwencjonowany krok.
            if cx.echo && !(confirm && s.is_live_game()) {
                cx.import.obstacles = Some((s.state().game_id, xws.clone()));
            }
            s.propose(Action::SpawnSquad {
                player: s.me(),
                squad: r.squad,
            });
            if confirm {
                return Ok(Outcome::Then(Step::Act(Action::SelectObstacles { xws })));
            }
        }
        Step::PreviewAlign { ship, code } => {
            let (aligned, offset) = align_code(code)?;
            if s.state().ship(*ship).is_none_or(|x| x.owner != s.me()) {
                return Err(format!("PreviewAlign: ship {ship} is not ours"));
            }
            cx.select.0 = Some(*ship);
            cx.preview.0 = Some((*ship, aligned, offset));
        }
        Step::Key(name) => {
            if !cx.echo {
                return Err("Key: keys are only for the player, not Guest(...)".into());
            }
            let cmd =
                hotkeys::cmd_for_name(name).ok_or_else(|| format!("Key: unknown key '{name}'"))?;
            cx.keys.0.push(cmd);
        }
        Step::PrintHash => {
            let st = s.state();
            println!(
                "seq={} hash={}",
                st.seq,
                hex(&icewing_core::state::state_hash(st))
            );
        }
        Step::PauseClock(paused) => {
            if !s.can_pause_clock() {
                return Err("The clock is not active".into());
            }
            s.pause_clock(*paused);
            return Ok(Outcome::Then(Step::WaitClockPaused(*paused)));
        }
        Step::NextPhase => s.propose(Action::NextPhase),
        Step::RollFirstPlayer => s.roll(RollSpec::FirstPlayer),
        Step::Engage {
            ship,
            target,
            weapon,
        } => s.propose(Action::Engage {
            ship: *ship,
            target: *target,
            weapon: crate::measure::pick_weapon(s.state(), *ship, *target, *weapon),
        }),
        Step::Pass(ship) => s.propose(Action::Pass { ship: *ship }),
        Step::AttackRoll => s.roll(RollSpec::Attack {
            count: rules::attack_dice(s.state()),
        }),
        Step::DefenseRoll => s.roll(RollSpec::Defense {
            count: rules::defense_dice(s.state()),
        }),
        Step::EndDice => s.propose(Action::EndDiceStep),
        Step::ApplyDamage => {
            let st = s.state();
            let (Some(a), Some(r)) = (st.attack.as_ref(), rules::outcome(st)) else {
                return Err("ApplyDamage: no attack in progress".into());
            };
            let spec = RollSpec::Damage {
                ship: a.defender,
                hits: r.hits,
                crits: r.crits,
            };
            s.roll(spec);
        }
        Step::ExpectRejected(_) => return Err("ExpectRejected must wrap a game step".into()),
        Step::UseAbility {
            ship,
            upgrade,
            label,
        } => {
            let x = s
                .state()
                .ship(*ship)
                .filter(|x| x.owner == s.me())
                .ok_or_else(|| format!("UseAbility: ship {ship} is not ours"))?;
            let slot = upgrade.map_or(CardSlot::Pilot, CardSlot::Upgrade);
            cx.cards.menu = None;
            let b = abilities_ui::card_buttons(cx.pack, x, slot)
                .into_iter()
                .find(|b| b.label == *label)
                .ok_or_else(|| {
                    format!("UseAbility: ship {ship} {slot:?} has no button '{label}'")
                })?;
            s.propose(Action::UseAbility {
                ship: *ship,
                card: slot,
                ops: b.ops,
            });
        }
        Step::ClickCard { ship, slot, pick } => {
            let x = own_ship(s, *ship, "ClickCard")?;
            x.card
                .as_ref()
                .ok_or_else(|| format!("ClickCard: ship {ship} has no card"))?;
            let key = CardKey {
                ship: *ship,
                slot: match *slot {
                    CardSlot::Pilot => CardSlotLocal::Pilot,
                    CardSlot::Upgrade(i) => CardSlotLocal::Upgrade(i),
                    CardSlot::Condition(id)
                        if x.conditions
                            .iter()
                            .any(|c| c.id == id && c.secret.is_none()) =>
                    {
                        CardSlotLocal::Condition(id)
                    }
                    CardSlot::ShipAbility
                    | CardSlot::Condition(_)
                    | CardSlot::Damage(_)
                    | CardSlot::Obstacle(_)
                    | CardSlot::Device(_)
                    | CardSlot::Tractor => {
                        return Err(format!(
                            "ClickCard: {slot:?} has no separate card in the dock"
                        ));
                    }
                },
            };
            if cx.echo {
                cx.select.0 = Some(*ship);
                cx.cards.menu = None;
            }
            match (
                card_dock::card_click_for(s.state(), cx.pack, s.me(), key),
                pick,
            ) {
                (CardClick::Attack(card), None) => {
                    if !cx.echo {
                        return Err("ClickCard: weapon targeting needs a local player".into());
                    }
                    cx.console.arm_card = Some((*ship, card));
                }
                (CardClick::Use(b), None) => {
                    info!("script: ClickCard {key:?} -> {}", b.label);
                    s.propose(abilities_ui::use_action(*ship, *slot, &b));
                }
                (CardClick::Menu(_), None) if cx.echo => cx.cards.menu = Some(key),
                (CardClick::Menu(items), Some(i)) => {
                    let b = items.get(usize::from(*i)).ok_or_else(|| {
                        format!("ClickCard: {key:?} has {} abilities, no {i}", items.len())
                    })?;
                    info!("script: ClickCard {key:?} pick {i} -> {}", b.label);
                    s.propose(abilities_ui::use_action(*ship, *slot, b));
                }
                (CardClick::Menu(_), None) => {
                    return Err("ClickCard: the guest needs `pick` (no menu on screen)".into());
                }
                (CardClick::Attack(_) | CardClick::Use(_) | CardClick::Nothing, Some(_)) => {
                    return Err(format!("ClickCard: {key:?} has no ability menu"));
                }
                (CardClick::Nothing, None) => info!("script: ClickCard {key:?}: nothing"),
            }
        }
        Step::ClickCharge { ship, slot } => {
            let x = own_ship(s, *ship, "ClickCharge")?;
            if !abilities_ui::has_charges(x, *slot) {
                return Err(format!("ClickCharge: ship {ship} {slot:?} has no charges"));
            }
            if cx.echo {
                cx.select.0 = Some(*ship);
                cx.cards.menu = None;
            }
            s.propose(abilities_ui::charge_action(*ship, *slot));
        }
        Step::SelectDice(indices) => {
            cx.dice.sync(s.state());
            cx.dice.dice.clone_from(indices);
            cx.dice.dice.sort_unstable();
        }
        Step::SetFace { die, face } => {
            let roll = rules::mod_reroll_target(s.state()).ok_or("SetFace: no dice")?;
            s.propose(Action::SetDieFace {
                roll,
                die: *die,
                face: *face,
            });
        }
        Step::Repair { ship, card } => s.propose(Action::RepairDamage {
            ship: *ship,
            card: *card,
        }),
        Step::Damage { ship, hits, crits } => s.roll(RollSpec::Damage {
            ship: *ship,
            hits: *hits,
            crits: *crits,
        }),
        Step::CombatNext | Step::ClickToken(..) => {
            use crate::game::GameCmd;
            use icewing_core::state::{ModSource, Token};
            let st = s.state();
            let a = st.attack.as_ref().ok_or("no attack")?;
            let cmd = if let Step::ClickToken(ship, name) = step {
                let active = if a.step.defender_acts() {
                    a.defender
                } else {
                    a.attacker
                };
                if *ship != active || rules::step_player(st) != Some(s.me()) {
                    return Err("ClickToken: wrong ship".into());
                }
                let token = match name.as_str() {
                    "Focus" => Token::Focus,
                    "Evade" => Token::Evade,
                    "Calculate" => Token::Calculate,
                    "Lock" => Token::Lock { target: a.defender },
                    _ => return Err(format!("unknown token {name}")),
                };
                cx.dice.sync(st);
                combat::modification(st, s.me(), ModSource::Token(token), &cx.dice.dice)?
            } else {
                combat::advance(st).ok_or("no combat step")?
            };
            match cmd {
                GameCmd::Roll(mut specs) => s.roll(specs.remove(0)),
                GameCmd::Propose(action) => s.propose(action),
                _ => return Err("invalid combat command".into()),
            }
        }
        Step::ClickForce(ship) => {
            let x = own_ship(s, *ship, "ClickForce")?;
            if !abilities_ui::has_force(x) {
                return Err(format!("ClickForce: ship {ship} has no Force"));
            }
            if cx.echo {
                cx.select.0 = Some(*ship);
                cx.cards.menu = None;
            }
            cx.dice.sync(s.state());
            s.propose(abilities_ui::force_action(s.state(), *ship, &cx.dice.dice));
        }
        _ => {}
    }
    Ok(Outcome::Done)
}

/// Własny statek o numerze `ship` (kroki klikania kart; cudzy statek = błąd skryptu).
fn own_ship<'a>(
    s: &'a Session,
    ship: ObjectId,
    step: &str,
) -> Result<&'a icewing_core::state::Ship, String> {
    s.state()
        .ship(ship)
        .filter(|x| x.owner == s.me())
        .ok_or_else(|| format!("{step}: ship {ship} is not ours"))
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn run_game_steps(
    runner: Option<ResMut<ScriptRunner>>,
    mut game: ResMut<Game>,
    (mut select, selected): (ResMut<SelectGameShip>, Res<crate::ui2::selection::Selected>),
    pack: Res<Pack>,
    mut import: ResMut<ImportState>,
    mut cards: ResMut<CardsUi>,
    time: Res<Time<Real>>,
    mut console: ResMut<ConsoleState>,
    mut preview: ResMut<AlignPreview>,
    mut pointers: ResMut<Pointers>,
    mut measure: ResMut<Measure>,
    mut app_settings: ResMut<AppSettings>,
    mut keys: ResMut<UiCmds>,
    (mut overlays, mut start): (ResMut<Overlays>, ResMut<crate::ui2::start::StartUi>),
    mut ability: ResMut<AbilityDice>,
    mut dice: ResMut<combat::Selection>,
) {
    let Some(mut r) = runner else {
        return;
    };
    let now = time.elapsed_secs_f64();
    // Kilka kroków na klatkę, dopóki kolejne nie muszą czekać.
    for _ in 0..16 {
        // Własna akcja odrzucona przez zasady przebiegu rundy (także w ostatnim kroku): skrypt
        // kończy się błędem z regułą zamiast czekać do limitu czasu.
        if r.failed.is_none()
            && let Some(reject) = game.rule_rejects.first().cloned()
        {
            game.rule_rejects.clear();
            // Krok `ExpectRejected`: odrzucenie przez zasady to oczekiwany wynik.
            if r.awaiting_reject {
                info!("script: step {} rejected as expected: {reject}", r.next + 1);
                r.awaiting_reject = false;
                r.next += 1;
                r.waiting_since = None;
                continue;
            }
            let msg = format!("step {}: rejected by the rules: {reject}", r.next);
            error!("script: {msg}");
            r.failed = Some(msg);
            r.done = true;
            return;
        }
        if r.done {
            return;
        }
        let Some(step) = r.steps.get(r.next).cloned() else {
            r.done = true;
            info!("script: done");
            return;
        };
        let g = &mut *game;
        let (guest, expect, inner) = peel(&step);
        let guest = match &inner {
            Step::PlaceSatellite { .. } => {
                g.state().and_then(rules::mission::placing) == Some(PlayerId::Guest)
            }
            Step::PlaceObstacle { .. } if g.bot.is_some() => {
                g.state().and_then(rules::obstacle::placing) == Some(PlayerId::Guest)
            }
            Step::DeployShips(ships) if g.bot.is_some() => g.state().is_some_and(|st| {
                ships.iter().any(|&(id, _)| {
                    rules::deployment::current(st, id)
                        && st
                            .ship(id)
                            .is_some_and(|ship| ship.owner == PlayerId::Guest)
                })
            }),
            _ => guest,
        };
        if r.awaiting_reject {
            // Akcja kroku `ExpectRejected` wysłana: odrzucenie przyszłoby już z `poll_sessions`
            // (host: w następnej klatce, gość: razem z końcem czekania na odpowiedź hosta).
            let session = if guest {
                g.bot.as_ref()
            } else {
                g.session.as_ref()
            };
            if session.is_some_and(idle) {
                let msg = format!(
                    "step {} ({step:?}): expected a rejection by the rules, but none came",
                    r.next + 1
                );
                error!("script: {msg}");
                r.failed = Some(msg);
                r.done = true;
                return;
            }
            let since = *r.waiting_since.get_or_insert(now);
            if now - since > STEP_TIMEOUT.as_secs_f64() {
                let msg = format!("step {} ({step:?}): timed out", r.next + 1);
                error!("script: {msg}");
                r.failed = Some(msg);
                r.done = true;
            }
            return;
        }
        // Kroki idą w kolejności skryptu: przed krokiem jednej strony druga też musi skończyć
        // swój poprzedni (inaczej wpisy w logu przeplatałyby się z kolejnością kroków).
        // Własne rzuty z tacy też muszą się skończyć.
        let is_wait = matches!(
            inner,
            Step::WaitSeq(_)
                | Step::WaitHostMat(_)
                | Step::WaitClockPaused(_)
                | Step::WaitShips(_)
                | Step::Sleep(_)
                | Step::SelectShip(_)
                | Step::ImportWindow(_)
                | Step::ShowCards(_)
                | Step::Cards { .. }
                | Step::CardText(_)
                | Step::HoverCard { .. }
                | Step::HoverShip(_)
                | Step::ShipPeek(_)
                | Step::CardScroll(_)
                | Step::OpenMenu(_)
                | Step::WaitConsole(..)
                | Step::CloseMenu
                | Step::ExpandMenu { .. }
                | Step::ConsoleTab(_)
                | Step::CancelPreview
                | Step::WaitPointers(_)
                | Step::Measure { .. }
                | Step::Ruler { .. }
                | Step::EdgeRuler(_)
                | Step::SetupTemplate { .. }
                | Step::ShowTemplate(_)
                | Step::ClearMeasure
                | Step::Setting(..)
                | Step::UiOpen(_)
                | Step::DiceWindow { .. }
                | Step::DiceWindowRoll
                | Step::CloseDiceWindow
                | Step::ArmAction { .. }
                | Step::ScenarioAction(_)
                | Step::ClickTarget(_)
                | Step::ShiftClickTarget(_)
                | Step::ExpectObstructed(_)
                | Step::ExpectAttackDice(_)
                | Step::ExpectOverlay(_)
                | Step::ExpectCounter { .. }
                | Step::ExpectDevices(_)
                | Step::ExpectToken { .. }
                | Step::ExpectScore { .. }
                | Step::ExpectBands(_)
        );
        if expect && is_wait {
            let msg = format!(
                "step {} ({step:?}): ExpectRejected must wrap a game action",
                r.next + 1
            );
            error!("script: {msg}");
            r.failed = Some(msg);
            r.done = true;
            return;
        }
        // Kroki samego interfejsu gracza (UI.6) nie potrzebują sesji: ekran startowy.
        if !guest && !expect {
            let ui_step = match &inner {
                Step::SetupTemplate { kind, at, degrees } => Some(measure.templates.script_place(
                    g,
                    kind,
                    Vec2::new(at.0, at.1),
                    *degrees,
                )),
                Step::ShowTemplate(ship) => {
                    g.show_template(*ship);
                    Some(if ship.is_some() && g.shown_template().is_none() {
                        Err("No executed template for this ship".into())
                    } else {
                        Ok(())
                    })
                }
                Step::Setting(name, value) => Some(
                    settings::set(&mut app_settings, name, value)
                        .map_err(|e| format!("Setting: {e}")),
                ),
                Step::UiOpen(name)
                    if matches!(name.as_str(), "console.collapse" | "console.expand") =>
                {
                    console.collapsed = name == "console.collapse";
                    app_settings.layout.collapse_console = console.collapsed;
                    Some(Ok(()))
                }
                Step::UiOpen(name) if name == "solo.random" => {
                    start.open_random();
                    Some(Ok(()))
                }
                Step::UiOpen(name) if name == "solo.tournament" => {
                    start.open_tournament();
                    Some(Ok(()))
                }
                Step::UiOpen(name) => Some(
                    overlays
                        .open_named(name)
                        .map_err(|e| format!("UiOpen: {e}")),
                ),
                Step::DiceWindow { title, red, green } => Some(match (*red, *green) {
                    (0, 0) => Err("DiceWindow without dice".to_string()),
                    (n, 0) => {
                        ability.open(1, title.clone(), DieColor::Red, n);
                        Ok(())
                    }
                    (0, n) => {
                        ability.open(1, title.clone(), DieColor::Green, n);
                        Ok(())
                    }
                    _ => Err("DiceWindow: one color only".to_string()),
                }),
                Step::DiceWindowRoll => Some(match ability.current() {
                    Some(w) => {
                        g.dice_queue.push_back((
                            RollSpec::Dice {
                                color: w.color,
                                count: w.count,
                            },
                            TrayId::Ability,
                        ));
                        Ok(())
                    }
                    None => Err("DiceWindowRoll: no dice window".to_string()),
                }),
                Step::CloseDiceWindow => {
                    ability.close_any();
                    Some(Ok(()))
                }
                _ => None,
            };
            match ui_step {
                Some(Ok(())) => {
                    r.next += 1;
                    r.waiting_since = None;
                    continue;
                }
                Some(Err(e)) => {
                    let msg = format!("step {} ({step:?}): {e}", r.next + 1);
                    error!("script: {msg}");
                    r.failed = Some(msg);
                    r.done = true;
                    return;
                }
                None => {}
            }
        }
        // Skrypt z botem steruje obiema stronami, także przy Enter.
        if let (Some(host), Some(bot)) = (&g.session, &g.bot) {
            if host.phase_ready(PlayerId::Guest) && !host.phase_ready(PlayerId::Host) {
                g.session.as_mut().unwrap().propose(Action::NextPhase);
                return;
            }
            if bot.phase_ready(PlayerId::Host) && !bot.phase_ready(PlayerId::Guest) {
                g.bot.as_mut().unwrap().propose(Action::NextPhase);
                return;
            }
        }
        let other_busy = if guest {
            g.session.as_ref().is_some_and(|s| !idle(s))
        } else {
            g.bot.as_ref().is_some_and(|b| !idle(b))
        };
        // Bot może już nie mieć propozycji w drodze i nadal czekać na ostatni
        // Commit hosta. Krok wyliczany ze stanu musi widzieć ten sam numer wpisu.
        let syncing = g
            .session
            .as_ref()
            .zip(g.bot.as_ref())
            .is_some_and(|(host, bot)| {
                host.state().seq != bot.state().seq
                    || host.manual_pending()
                    || bot.manual_pending()
                    || host.manual().map(|d| d.revision) != bot.manual().map(|d| d.revision)
            });
        if let Step::LiveRules(on) = inner {
            if other_busy || syncing || g.session.as_ref().is_none_or(|s| !idle(s)) {
                return;
            }
            r.live_rules = on;
            r.next += 1;
            r.waiting_since = None;
            return;
        }
        let tray_busy = !g.dice_queue.is_empty() || ((other_busy || syncing) && !is_wait);
        let target = if guest {
            g.bot.as_mut()
        } else {
            g.session.as_mut()
        };
        let outcome = match target {
            None => Ok(Outcome::Wait),
            Some(_) if tray_busy => Ok(Outcome::Wait),
            Some(s) => {
                let dir = r.dir.clone();
                let mut cx = Ctx {
                    select: &mut select,
                    selected: selected.ship(),
                    pack: &pack,
                    import: &mut import,
                    cards: &mut cards,
                    dir: dir.as_deref(),
                    console: &mut console,
                    preview: &mut preview,
                    pointers: &mut pointers,
                    measure: &mut measure,
                    settings: &mut app_settings,
                    keys: &mut keys,
                    dice: &mut dice,
                    echo: !guest,
                };
                exec(s, &inner, &mut cx, now, &mut r.sleep_until)
            }
        };
        match outcome {
            Ok(Outcome::Done) if expect => {
                // Wynik (odrzucenie albo przyjęcie) sprawdzamy w kolejnych klatkach.
                r.awaiting_reject = true;
                r.waiting_since = None;
                return;
            }
            Ok(Outcome::Done) => {
                r.next += 1;
                r.waiting_since = None;
                // Klawisz działa po krokach tej klatki (`hotkeys::apply_cmds`), a jego
                // polecenie gry idzie do sesji w następnej: kolejny krok czeka do niej.
                if matches!(
                    inner,
                    Step::Key(_) | Step::ClickTarget(_) | Step::ShiftClickTarget(_)
                ) {
                    return;
                }
            }
            Ok(Outcome::Then(_)) if expect => {
                let msg = format!(
                    "step {} ({step:?}): ExpectRejected takes a roll of one colour",
                    r.next + 1
                );
                error!("script: {msg}");
                r.failed = Some(msg);
                r.done = true;
                return;
            }
            Ok(Outcome::Then(rest)) => {
                let rest = if guest {
                    Step::Guest(Box::new(rest))
                } else {
                    rest
                };
                let at = r.next + 1;
                r.steps.insert(at, rest);
                r.next += 1;
                r.waiting_since = None;
            }
            Ok(Outcome::Wait) => {
                let since = *r.waiting_since.get_or_insert(now);
                if now - since > STEP_TIMEOUT.as_secs_f64() {
                    let msg = format!("step {} ({step:?}): timed out", r.next + 1);
                    error!("script: {msg}");
                    r.failed = Some(msg);
                    r.done = true;
                }
                return;
            }
            Err(e) => {
                let msg = format!("step {} ({step:?}): {e}", r.next + 1);
                error!("script: {msg}");
                r.failed = Some(msg);
                r.done = true;
                return;
            }
        }
    }
}

fn run_script(
    script: Option<Res<LoadedScript>>,
    mut cams: Query<&mut OrbitCamera>,
    mut spawns: ResMut<PendingSpawns>,
) {
    let Some(script) = script else {
        return;
    };
    let (ships, select) = script.0.ships();
    spawns.ships.extend(ships);
    spawns.select = select;
    if let (Some(new_cam), Ok(mut cam)) = (script.0.camera(), cams.single_mut()) {
        *cam = new_cam;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_camera_steps() {
        let s = Script::parse(
            "(steps: [Camera(focus: (10.0, -20.0), heading: 90.0, pitch: 30.0, distance: 500.0)])",
        )
        .unwrap();
        let cam = s.camera().unwrap();
        assert_eq!(cam.focus, Vec3::new(10.0, 0.0, 20.0));
        assert!((cam.heading - 90.0_f32.to_radians()).abs() < 1e-6);
        assert_eq!(cam.distance, 500.0);
    }

    #[test]
    fn last_step_wins_and_empty_is_none() {
        let s = Script::parse(
            "(steps: [Camera(focus: (0.0, 0.0), heading: 0.0, pitch: 30.0, distance: 500.0), TopView])",
        )
        .unwrap();
        assert_eq!(s.camera(), Some(OrbitCamera::top_view()));
        assert_eq!(Script::parse("()").unwrap().camera(), None);
    }

    #[test]
    fn ship_steps_become_specs() {
        let s = Script::parse(
            r#"(steps: [
                Ship(ship: "t65xwing", pilot: "luke", at: (10.5, -300.0)),
                Camera(focus: (0.0, 0.0), heading: 0.0, pitch: 30.0, distance: 500.0),
                Ship(ship: "tielnfighter", player: 2, at: (0.0, 300.0), heading: -90.0),
                Select(1),
            ])"#,
        )
        .unwrap();
        assert!(s.has_ships());
        assert!(s.camera().is_some());
        let (ships, select) = s.ships();
        assert_eq!(select, Some(1));
        assert_eq!(ships[0].pilot.as_deref(), Some("luke"));
        assert_eq!(ships[0].pose, (10_500, -300_000, 0));
        assert_eq!(ships[0].player, 1);
        assert_eq!(ships[1].pilot, None);
        assert_eq!(ships[1].pose, (0, 300_000, 270_000));
        assert!(!Script::parse("(steps: [TopView])").unwrap().has_ships());
    }

    #[test]
    fn parses_game_steps() {
        let s = Script::parse(
            r#"(host: true, bot: true, steps: [
                TopView,
                TestShip(0),
                Guest(TestShip(1)),
                WaitShips(2),
                Act(SetPhase(phase: Planning, round: 1)),
                Dial(ship: 1, code: "s2"),
                Reveal(ship: 1),
                Move(ship: 1, code: "s2"),
                Guest(Move(ship: 2, code: "r1l2")),
                Roll(red: 3, green: 1),
                Guest(Roll(green: 2)),
                Index(n: 33),
                Chat("gg"),
                SelectShip(1),
                WaitSeq(20),
                Sleep(100),
                PrintHash,
                Squad("a.json"),
                Guest(Squad("b.json")),
                ImportWindow("a.json"),
                ShowCards(true),
                Cards(own: false, opponent: true, panel: false),
                CardText(true),
                HoverCard(ship: 1, upgrade: Some(0)),
                HoverCard(ship: 2),
                HoverShip(5),
                ShipPeek(false),
                Setting("show_journal", "true"),
                Key("Tab"),
                UiOpen("settings"),
            ])"#,
        )
        .unwrap();
        assert!(s.host && s.bot);
        let r = ScriptRunner::new(&s);
        assert_eq!(r.steps.len(), 29);
        assert!(s.steps.contains(&Step::Key("Tab".into())));
        assert!(s.steps.contains(&Step::UiOpen("settings".into())));
        assert!(s.steps.contains(&Step::HoverCard {
            ship: 2,
            upgrade: None
        }));
        let dir = std::path::Path::new("docs/scripts");
        assert_eq!(Script::list_path(Some(dir), "e9.json"), dir.join("e9.json"));
        assert!(!r.done);
        assert!(ScriptRunner::new(&Script::parse("(steps: [TopView])").unwrap()).done);
        assert!(move_action(1, "s2").is_ok());
        assert!(move_action(1, "r1l2").is_ok());
        assert!(move_action(1, "q9").is_err());
    }

    #[test]
    fn parses_menu_steps_and_rejects_preview_without_alignment() {
        let s = Script::parse(
            r#"(steps: [
                OpenMenu(1),
                ExpandMenu(all_moves: true, other: false),
                PreviewAlign(ship: 1, code: "rl1"),
                CancelPreview,
                CloseMenu,
            ])"#,
        )
        .unwrap();
        assert_eq!(ScriptRunner::new(&s).steps.len(), 5);
        assert!(align_code("rl1").is_ok());
        assert!(align_code("cr3").is_ok());
        assert!(align_code("vlf2").is_ok());
        for bad in ["s1b", "bl1b", "s2", "k4", "a1", "cs", "esl", "q9"] {
            assert!(align_code(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn parses_click_steps() {
        let s = Script::parse(
            r#"(host: true, steps: [
                ClickCard(ship: 1, slot: Upgrade(2)),
                ClickCard(ship: 1, slot: Pilot, pick: Some(1)),
                ExpectRejected(ClickCharge(ship: 1, slot: Upgrade(0))),
                ClickForce(1),
            ])"#,
        )
        .unwrap();
        assert_eq!(
            s.steps[1],
            Step::ClickCard {
                ship: 1,
                slot: CardSlot::Pilot,
                pick: Some(1)
            }
        );
        assert_eq!(
            peel(&s.steps[2]),
            (
                false,
                true,
                Step::ClickCharge {
                    ship: 1,
                    slot: CardSlot::Upgrade(0)
                }
            )
        );
        assert_eq!(s.steps[3], Step::ClickForce(1));
    }

    #[test]
    fn parses_signal_steps() {
        let s = Script::parse(
            r#"(host: true, bot: true, steps: [
                Signal(Spot(x: 1000, y: -2000)),
                Guest(Signal(Arrow(from: 5, to: 1))),
                Guest(Signal(Ship(ship: 2))),
                Guest(Signal(Card(ship: 1, card: Upgrade(0)))),
                Signal(Card(ship: 5, card: Pilot)),
                WaitPointers(4),
            ])"#,
        )
        .unwrap();
        assert_eq!(ScriptRunner::new(&s).steps.len(), 6);
        assert_eq!(
            peel(&s.steps[1]),
            (true, false, Step::Signal(Signal::Arrow { from: 5, to: 1 }))
        );
        assert_eq!(
            s.steps[3],
            Step::Guest(Box::new(Step::Signal(Signal::Card {
                ship: 1,
                card: icewing_core::signal::CardSlot::Upgrade(0)
            })))
        );
    }

    #[test]
    fn rejects_unknown_step() {
        assert!(Script::parse("(steps: [Fly])").is_err());
    }

    #[test]
    fn parses_round_steps() {
        let s = Script::parse(
            r#"(host: true, bot: true, steps: [
                NextPhase,
                RollFirstPlayer,
                Guest(NextPhase),
                Engage(ship: 1, target: 5),
                Guest(Pass(5)),
                ExpectRejected(NextPhase),
                Guest(ExpectRejected(Move(ship: 5, code: "s2"))),
                ExpectRejected(Guest(Pass(6))),
            ])"#,
        )
        .unwrap();
        let r = ScriptRunner::new(&s);
        assert_eq!(r.steps.len(), 8);
        assert_eq!(peel(&s.steps[0]), (false, false, Step::NextPhase));
        assert_eq!(
            peel(&s.steps[3]),
            (
                false,
                false,
                Step::Engage {
                    ship: 1,
                    target: 5,
                    weapon: None
                }
            )
        );
        assert_eq!(peel(&s.steps[4]), (true, false, Step::Pass(5)));
        assert_eq!(peel(&s.steps[5]), (false, true, Step::NextPhase));
        let mv = Step::Move {
            ship: 5,
            code: "s2".into(),
        };
        assert_eq!(peel(&s.steps[6]), (true, true, mv));
        assert_eq!(peel(&s.steps[7]), (true, true, Step::Pass(6)));
    }

    #[test]
    fn parses_ability_steps() {
        let s = Script::parse(
            r#"(steps: [
                UseAbility(ship: 1, label: "Spend charge"),
                Guest(UseAbility(ship: 5, upgrade: Some(2), label: "Use")),
            ])"#,
        )
        .unwrap();
        assert_eq!(
            s.steps[0],
            Step::UseAbility {
                ship: 1,
                upgrade: None,
                label: "Spend charge".into()
            }
        );
        let (guest, _, inner) = peel(&s.steps[1]);
        assert!(guest);
        assert!(matches!(
            inner,
            Step::UseAbility {
                upgrade: Some(2),
                ..
            }
        ));
    }

    #[test]
    fn parses_overlay_steps() {
        let s = Script::parse(
            r#"(steps: [
                ArmAction(ship: 1, action: Lock),
                ExpectOverlay("limit"),
            ])"#,
        )
        .unwrap();
        assert_eq!(
            s.steps[0],
            Step::ArmAction {
                ship: 1,
                action: ActionKind::Lock
            }
        );
        assert_eq!(s.steps[1], Step::ExpectOverlay("limit".into()));
    }
}
