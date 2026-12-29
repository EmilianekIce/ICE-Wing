//! Program karty: zdolności opisane danymi (silnik zdolności v2, PLAN.md P-D14 pkt 2-3).
//!
//! Te same typy są źródłem RON pisanym ręcznie (`crates\icewing-pack\overrides\abilities\`),
//! JSON-em w paczce i polami stanu (`ShipCard::program` i pokrewne), więc koduje je także
//! postcard: enumy tagowane zewnętrznie, bez `untagged`, `flatten`, `skip_serializing_if` i bez
//! deserializacji zależnej od `deserialize_any`; bez float i `HashMap`. `#[serde(default)]` na
//! polach służy tylko RON/JSON (postcard i tak zapisuje każde pole).
//!
//! Krok P.13.0 zakłada wyłącznie typy i [`CardProgram::check`] (limity z P-D14 pkt 4).
//! Interpretera tu nie ma (P.13.1 i dalej); znaczenie wariantów opisują komentarze, a dla
//! piszących dane `docs\ability-authoring.md` (P.13.1).
//!
//! Zasady wspólne:
//! - Nowe warianty enumów i pola tylko na końcu (zapis gry koduje je pozycją).
//! - "Ta karta" to karta, na której leży program (pilot, zdolność statku, ulepszenie, stan).
//! - `ShipRef::Ev` to podmiot zdarzenia momentu (kto zdobył/wydał żeton, wykonał manewr,
//!   zagłuszył, namierzył, zaatakował), `ShipRef::EvOther` drugi statek zdarzenia (zagłuszony,
//!   namierzony, obrońca, dawca żetonu).
//! - W regułach biernych i w filtrach zbiorów `ShipRef::Each` to statek właśnie sprawdzany
//!   (kandydat celu, element `ForEach`, statek koordynowany przy haku `CoordinateRange`).

use serde::{Deserialize, Serialize};

use crate::geometry::Bearing;
use crate::rules::cards::SpecialId;
use crate::squad::{Difficulty, MAX_LABEL_LEN, valid_key};
use crate::state::{ActionKind, DieColor, DieFace, Phase};

/// Najwięcej zdolności na jednej karcie (stronie karty).
pub const MAX_ABILITIES: usize = 10;
/// Najwięcej reguł biernych na jednej karcie.
pub const MAX_PASSIVES: usize = 8;
/// Najwięcej elementów jednej listy (kroki, koszty, opcje, warunki `All`/`Any`).
pub const MAX_LIST: usize = 16;
/// Największe zagnieżdżenie list kroków (`If`, `ForEach`, `Choose`, `May`, `Later`); lista
/// główna zdolności ma głębokość 1.
pub const MAX_DEPTH: usize = 4;
/// Największe zagnieżdżenie wyrażeń (`Cond`, `Num`, `TokenSel`, `ArcSel`, zbiór w zbiorze).
pub const MAX_EXPR_DEPTH: usize = 8;
/// Najwięcej celów wskazywanych przed kosztem (`AbilitySpec::targets`).
pub const MAX_TARGETS: usize = 2;
/// Największy zasięg w danych (pasma 0-5).
pub const MAX_RANGE: u8 = 5;
/// Najwięcej statków w jednym wyborze (`count`): obie eskadry.
pub const MAX_PICK: u8 = 32;
/// Największa inicjatywa w oknie `AtInitiative` (7 z kart typu "engage at initiative 7").
pub const MAX_INITIATIVE: u8 = 8;
/// Najwięcej kart dodatkowych eskadry (`Squad::extras`: stany, urządzenia, zdalne).
pub const MAX_EXTRAS: usize = 32;

/// Program jednej karty (jednej strony karty dwustronnej). Pusty = karta bez automatu.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CardProgram {
    pub abilities: Vec<AbilitySpec>,
    pub passives: Vec<Passive>,
}

/// Jedna zdolność: kiedy, czy gracz klika, limit, warunek, cele, koszt i kroki.
/// Kolejność wykonania: cele -> koszt (wszystko albo nic) -> kroki.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbilitySpec {
    /// Etykieta EN (menu wyboru zdolności, dziennik); 1..=[`MAX_LABEL_LEN`] bajtów.
    pub label: String,
    /// Kiedy wolno kliknąć (`May`) albo kiedy silnik wykonuje sam (`Must`).
    pub when: When,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub limit: Limit,
    /// Warunek sprawdzany przez silnik przed celami; `True` = brak.
    #[serde(default)]
    pub cond: Cond,
    /// 0..=[`MAX_TARGETS`] wyborów celu (gracz wskazuje na stole), przed kosztem.
    #[serde(default)]
    pub targets: Vec<TargetSpec>,
    /// Koszt: wszystko albo nic; brak pokrycia = odmowa.
    #[serde(default)]
    pub cost: Vec<Cost>,
    /// Skutki po kolei.
    #[serde(default)]
    pub steps: Vec<Step>,
}

/// Reguła bierna (bez klikania): hak liczony przez funkcję rdzenia, gdy `cond` spełniony.
/// W `cond` i `per`: `This` = statek tej karty, `Affected` = statek, dla którego liczony jest
/// hak (przy `on: This` ten sam).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passive {
    pub hook: Hook,
    #[serde(default)]
    pub cond: Cond,
    #[serde(default)]
    pub value: i8,
    /// Których statków dotyczy reguła (aura; dodatek P-D14 pkt 13). Domyślnie statek tej karty.
    #[serde(default)]
    pub on: Subject,
    /// Mnożnik: wartość = `value` x `per`, liczona przy każdym pytaniu o hak (P-D14 pkt 13).
    #[serde(default)]
    pub per: Option<Num>,
}

/// Opcjonalna czy obowiązkowa.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mode {
    /// Tylko po kliknięciu karty przez właściciela (silnik niczego nie proponuje).
    #[default]
    May,
    /// Silnik zakłada przebieg sam w chwili zdarzenia.
    Must,
}

/// Ile razy wolno użyć zdolności.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Limit {
    /// Raz na moment (zdarzenie, okno, faza: jedno wystąpienie).
    #[default]
    PerMoment,
    PerPhase,
    PerRound,
    PerGame,
    Unlimited,
}

/// Kiedy zdolność działa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum When {
    /// Nagłówek "Action:" na karcie; liczy się jako akcja statku tego koloru.
    Action(Difficulty),
    /// "Setup:" (przy wyjściu z fazy rozstawienia).
    Setup,
    /// Początek, trwanie albo koniec fazy.
    Phase(Phase, PhaseAt),
    /// Okno wynikające z bieżącego kroku gry.
    Window(Window),
    /// Zdarzenie zapisane jako moment; `Subject` mówi, czyje zdarzenie (względem tej karty).
    Event(Ev, Subject),
}

/// Chwila fazy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhaseAt {
    Start,
    During,
    End,
}

/// Okno z bieżącego kroku gry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Window {
    /// "Before you activate".
    BeforeActivate,
    /// "Before you engage".
    BeforeEngage,
    /// "At initiative N" (krok walki o tej inicjatywie).
    AtInitiative(u8),
    /// Atak zadeklarowany, przed rzutem kośćmi ataku ("before attack dice are rolled").
    BeforeAttackRoll,
    /// Okno modyfikacji kości ataku.
    ModifyAttackDice,
    /// Okno modyfikacji kości obrony.
    ModifyDefenseDice,
    /// Przed rzutem kośćmi obrony (dodatek P.13.0 z klasyfikacji P.14.0).
    BeforeDefenseRoll,
    /// Po zneutralizowaniu wyników (dodatek P.13.0 z klasyfikacji P.14.0).
    AfterNeutralize,
    /// Po wszystkich modyfikacjach obrony, przed porównaniem wyników.
    BeforeNeutralize,
    /// Obrońca rozpoczyna neutralizację kliknięciem karty, przed użyciem uników.
    Neutralize,
    /// Ostatni wynik kroku Roll albo RollBy, przed rozliczeniem skutku.
    AfterAbilityRoll,
    /// Wybór sposobu wykonania zwykłej lub przyznanej akcji przez klik karty.
    ReplaceAction(ActionKind),
    /// Rozpatrywanie obrażeń przed faktycznym przydzieleniem kart.
    Damage(DamageChange),
    SelectExposure,
    /// Decyzja atakującego, również gdy zdolność wydrukowano na karcie obrońcy.
    AttackerChoice,
    /// Okno bezpośrednio przed deklaracją zwykłego lub dodatkowego ataku.
    DeclareAttack,
    AfterActivate,
    BeforeDetonation,
    BeforeDifficulty,
    ObstacleReview,
    StartingDamage,
    /// Zmiana szablonu przed zrzutem, również przyznanym przez inną kartę.
    BeforeDrop,
}

/// Efekt w oknie obrażeń. Nazwa określa dokładny moment i rodzaj zastąpienia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DamageChange {
    PreventAll,
    PreventOne,
    PreventObstacleOrBomb,
    DealFaceup,
    DealFacedown,
    Discard,
    DiscardShip,
    Compassion,
    ChooseThree,
    /// R4-P17 (Siege of Coruscant): dowolna karta, łącznie z zakrytą.
    DiscardForStrain,
}

/// Zdarzenie gry zapisywane jako moment. Etapy 13 i 14 dopisują swoje na końcu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Ev {
    DialRevealed,
    ManeuverExecuted,
    ActionPerformed,
    /// `Ev` koordynuje, `EvOther` koordynowany.
    Coordinated,
    /// `Ev` zagłusza, `EvOther` zagłuszony.
    Jammed,
    /// `Ev` namierza, `EvOther` namierzony.
    LockAcquired,
    TokenGained,
    TokenSpent,
    TokenRemoved,
    /// `Ev` atakujący, `EvOther` obrońca (tak samo dla zdarzeń ataku niżej).
    AttackDeclared,
    AttackHit,
    AttackMissed,
    /// "After you perform an attack".
    AttackEnd,
    /// `Ev` obrońca, `EvOther` atakujący.
    Defended,
    DamageSuffered,
    DamageCardDealt,
    ShipDestroyed,
    /// Każda jednostka krytycznych obrażeń, także przyjęta na tarczę.
    CriticalDamageSuffered,
    /// Statek wykonujący manewr najechał na statek `EvOther`.
    Overlapped,
    /// Raz na manewr, który przeciął lub zakończył się na przeszkodzie.
    ObstacleHit,
    /// Na ten statek najechał manewrujący `EvOther`.
    Bumped,
    DeviceDropped,
    Detonated,
    Decloaked,
    /// Każdy rodzaj żetonu zdjęty przy sprzątaniu w fazie końcowej.
    /// EvCount zawiera liczbę zdjętych żetonów tego rodzaju.
    TokenCleared,
    /// Detonacja bomby lub miny w zasięgu 0–1, niezależnie od jej ofiar.
    NearbyDetonation,
    /// Jedno zdarzenie na zmianę licznika. EvCount to liczba utraconych osłon.
    ShieldLost,
    /// Łączny koszt w Mocy jednego wydatku, niezależnie od liczby punktów.
    ForceSpent,
    /// Udana beczka albo dopalacz, w ramach akcji lub ze zdolności karty.
    Repositioned,
    /// Odkrycie własnego tajnego stanu na końcu walki, bez obrony.
    SecretRevealedAtEnd,
    Deployed,
    /// Bezpośrednio przed zdjęciem zniszczonego statku, po ogniu jednoczesnym.
    BeforeRemoval,
    /// Tylko zrzut. DeviceDropped obejmuje również wystrzelenie urządzenia.
    DeviceDroppedOnly,
    /// Próba rozliczona, lecz efekt akcji zawiódł.
    ActionFailed,
    /// Ruch ze zdolności statku (np. Controlled Ailerons).
    ShipAbilityMove,
    /// Przed uznaniem zniszczenia, np. Tel Trevura.
    WouldBeDestroyed,
    /// Rzut lub przerzut własnych kości walki przed kolejną modyfikacją.
    CombatRoll,
    CombatReroll,
    /// Koordynowany statek wykonał akcję obecną na pasku koordynującego.
    MatchingAction,
    /// Zielony żeton zdjęty, gdy statek miał jeszcze żeton zagłuszenia.
    JammedGreenRemoved,
    ObstacleToken,
    ManeuverSkipped,
    FaceupShipRepaired,
    /// Każda naprawa, również usunięcie zakrytej karty lub naprawa karty pilota.
    DamageRepaired,
    /// Próba czerwonego dopalacza lub beczki z szablonem skrętu 1.
    RedTurnTemplate,
    /// Ostatnia wykonana akcja była drugą częścią akcji łączonej.
    LinkedAction,
}

/// Czyje zdarzenie. Zbiór w `Friendly`/`Enemy`/`Any` ma `side` równe `Any` albo tej samej
/// stronie (strona wynika z wariantu); zasięg liczy się od statku tej karty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Subject {
    #[default]
    This,
    Friendly(ShipSet),
    Enemy(ShipSet),
    Any(ShipSet),
}

/// Odwołanie do statku w kontekście przebiegu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShipRef {
    This,
    /// Cel wskazany w `targets` (0, 1), a dalej kolejne `ChooseShips`.
    Target(u8),
    /// Element `ForEach` albo statek sprawdzany w filtrze zbioru.
    Each,
    Ev,
    EvOther,
    Attacker,
    Defender,
    /// Statek objęty regułą bierną (`Passive::on`); dozwolony tylko w `Passive` (P-D14 pkt 13).
    Affected,
    /// Obiekt wskazany w ostatnim wykonanym GrantAction tej ramki.
    GrantedTarget,
}

/// Strona względem statku tej karty.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Friendly,
    Enemy,
    #[default]
    Any,
}

/// Zbiór statków (filtr) i wybór celu. `other` = bez statku tej karty; `range` od statku
/// `from`; `arc` = statek w łuku statku `from`; `count` = ile statków wybiera gracz (min, max)
/// i ma znaczenie tylko przy wyborze celu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShipSet {
    /// Pomiar do namierzenia lub zagłuszenia, także od przyjaznej sondy.
    pub via_probe: bool,
    pub side: Side,
    pub other: bool,
    pub range: Option<(u8, u8)>,
    pub from: ShipRef,
    pub arc: Option<ArcSel>,
    pub cond: Cond,
    pub count: (u8, u8),
    /// Oprócz statków można wskazać przeszkodę albo żeton urządzenia.
    pub objects: bool,
}

impl Default for ShipSet {
    fn default() -> Self {
        Self {
            via_probe: false,
            side: Side::Any,
            other: false,
            range: None,
            from: ShipRef::This,
            arc: None,
            cond: Cond::True,
            count: (1, 1),
            objects: false,
        }
    }
}

/// Wybór celu: ten sam kształt co zbiór.
pub type TargetSpec = ShipSet;

/// Łuk statku.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArcSel {
    Front,
    Rear,
    Left,
    Right,
    FullFront,
    FullRear,
    Bullseye,
    /// Pojedynczy łuk wieżyczki.
    Turret,
    DoubleTurret,
    /// Dowolny łuk strzelecki statku.
    Firing,
    /// Którykolwiek z łuków.
    AnyOf(Vec<ArcSel>),
    /// Łuk broni bieżącego ataku (dodatek P.13.0 z klasyfikacji P.14.0).
    AttackArc,
}

/// Porównanie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Cmp {
    Lt,
    Le,
    Eq,
    Ne,
    Ge,
    Gt,
}

/// Rodzaj żetonu bez danych (namierzenie bez celu). Odpowiada `state::Token`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TokenType {
    Focus,
    Evade,
    Stress,
    Strain,
    Deplete,
    Calculate,
    Ion,
    Jam,
    Tractor,
    Disarm,
    Cloak,
    ReinforceFore,
    ReinforceAft,
    Lock,
}

/// Kolor żetonu (jak `rules::tokens::color`: namierzenie i maskowanie niebieskie).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TokenColor {
    Green,
    Orange,
    Red,
    Blue,
}

/// Wybór żetonu (przy kilku pasujących wskazuje właściciel statku).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenSel {
    Kind(TokenType),
    Color(TokenColor),
    AnyOf(Vec<TokenSel>),
    /// Żeton zdarzenia momentu (zdobyty, wydany, zdjęty).
    Ev,
    /// Dowolny żeton.
    Any,
    /// Namierzenie określonego obiektu, np. gdy inny statek pokrywa koszt.
    LockOn(ShipRef),
    /// Tylko typy, których adresat jeszcze nie ma.
    Missing(ShipRef),
}

/// Zasób licznikowy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Res {
    /// Ładunki tej karty.
    Charge,
    /// Ładunki innej karty.
    ChargeOf(CardSel),
    Force,
    Shield,
}

/// Wybór karty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardSel {
    /// Ta karta.
    This,
    /// Karta wybrana krokiem `ChooseCard`.
    Chosen,
    /// Ulepszenie statku `of` (slot jak `UpgradeCard::slot`; `None` = dowolny) z warunkiem na
    /// ładunki; przy kilku pasujących wybiera właściciel statku.
    Upgrade {
        of: ShipRef,
        slot: Option<String>,
        charge: ChargeSel,
    },
    /// Ulepszenie użyte jako broń w bieżącym ataku.
    Weapon,
    /// Pilot lub ulepszenie wskazane kluczem XWS na tym statku.
    Named(String),
    /// Karta pilota lub ulepszenie, któremu brakuje nieodnawialnego ładunku.
    RecoverableCharge(ShipRef),
    /// Karta pilota z symbolem odnawiania ładunku.
    RecurringPilot,
}

/// Warunek na ładunki karty.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChargeSel {
    #[default]
    Any,
    /// Co najmniej 1 ładunek.
    Has,
    /// Poniżej wartości z karty.
    BelowMax,
    /// Co najmniej 1 ładunek nieodnawialny (odnawianie <= 0).
    HasNonRecurring,
    /// Brakuje nieodnawialnego ładunku i tekst karty dopuszcza jego odzyskanie.
    RecoverableNonRecurring,
}

/// Wielkość statku (`Huge` dla przyszłych statków ogromnych).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShipSize {
    Small,
    Medium,
    Large,
    Huge,
}

/// Strona karty dwustronnej.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardFace {
    A,
    B,
}

/// Broń.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeaponSel {
    #[default]
    Any,
    Primary,
    /// Dowolna broń specjalna.
    Special,
    /// Broń ze slotu (np. `Cannon`).
    Slot(String),
    /// Broń tej karty.
    ThisCard,
}

/// Warunek. `Option` w polach `Maneuver`/`Attack`: `None` = bez znaczenia.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cond {
    #[default]
    True,
    Not(Box<Cond>),
    All(Vec<Cond>),
    Any(Vec<Cond>),
    HasToken(ShipRef, TokenSel, Cmp, u8),
    Stressed(ShipRef),
    Ionized(ShipRef),
    Damaged(ShipRef),
    CritDamaged(ShipRef),
    Destroyed(ShipRef),
    Counter(ShipRef, Res, Cmp, Num),
    /// Statek `target` w łuku `arc` statku `of`.
    InArc {
        of: ShipRef,
        target: ShipRef,
        arc: ArcSel,
    },
    Range {
        a: ShipRef,
        b: ShipRef,
        min: u8,
        max: u8,
    },
    /// Strona statku względem statku tej karty.
    Side(ShipRef, Side),
    SameSide(ShipRef, ShipRef),
    Is(ShipRef, ShipRef),
    Initiative(ShipRef, Cmp, Num),
    Size(ShipRef, ShipSize),
    /// Akcja na pasku akcji statku.
    HasAction(ShipRef, ActionKind),
    /// Manewr momentu (`ManeuverExecuted`, `DialRevealed`).
    Maneuver {
        #[serde(default)]
        color: Option<Difficulty>,
        #[serde(default)]
        bearing: Option<Bearing>,
        #[serde(default)]
        speed: Option<(u8, u8)>,
        /// Wykonany w pełni.
        #[serde(default)]
        full: bool,
        /// Manewr zaawansowany wg RR (np. Koiogran, Segnor, Tallon; dodatek P-D14 pkt 13).
        #[serde(default)]
        advanced: Option<bool>,
    },
    /// Bieżący atak.
    Attack {
        #[serde(default)]
        weapon: WeaponSel,
        #[serde(default)]
        range: Option<(u8, u8)>,
        #[serde(default)]
        bullseye: Option<bool>,
        #[serde(default)]
        obstructed: Option<bool>,
        #[serde(default)]
        hit: Option<bool>,
        /// Obrońca dostał w tym ataku odkrytą kartę uszkodzenia (dodatek P.13.0: Wilsa).
        #[serde(default)]
        faceup_dealt: Option<bool>,
        /// Łuk broni, którą wykonano atak ("non-turret" = `Not`; dodatki P-D14 pkt 13).
        #[serde(default)]
        arc: Option<ArcSel>,
        /// Atakujący zmodyfikował kości ataku.
        #[serde(default)]
        attacker_modified: Option<bool>,
        /// Obrońca dostał w tym ataku kartę uszkodzenia (odkrytą albo zakrytą).
        #[serde(default)]
        card_dealt: Option<bool>,
    },
    /// Żeton momentu pasuje do wyboru.
    EvToken(TokenSel),
    /// Wynik rzutu z tej zdolności (`Step::Roll`).
    Rolled(DieFace, Cmp, u8),
    /// Aktywna strona tej karty.
    CardSide(CardFace),
    /// Żetony leżące na tej karcie.
    CardTokens(Cmp, u8),
    CanPay(Vec<Cost>),
    Phase(Phase),
    Special(SpecialId),
    /// Akcja momentu `ActionPerformed`: rodzaj i kolor (`None` = dowolny; dodatek P.13.0:
    /// C-3PO, karty "after you perform a red/purple action").
    EvAction {
        #[serde(default)]
        kind: Option<ActionKind>,
        #[serde(default)]
        color: Option<Difficulty>,
    },
    // Dodatki P.13.0 z klasyfikacji P.14.0 (każdy potrzebny co najmniej 3 kartom).
    /// Porównanie liczb (także "jest statek w zbiorze": `NumCmp(Count(..), Ge, N(1))`).
    NumCmp(Num, Cmp, Num),
    /// Statek danego typu (klucz `xws` statku, np. `t65xwing`).
    ShipType(ShipRef, String),
    /// Statek z kartą (pilot albo ulepszenie) o tej nazwie (karty "friendly <imię>").
    CardName(ShipRef, String),
    /// Statek ze zdolnością statku o tej nazwie.
    HasShipAbility(ShipRef, String),
    /// `who` ma namierzenie na `on`.
    HasLock {
        who: ShipRef,
        on: ShipRef,
    },
    /// Pilot unikalny (ograniczony).
    Limited(ShipRef),
    /// Statek ma wyposażone ulepszenie w tym slocie.
    HasUpgrade(ShipRef, String),
    /// Statek ma przypisaną kartę stanu (klucz `xws`).
    HasCondition(ShipRef, String),
    // Dodatki P-D14 pkt 13 (rozszerzenie po spisie P.14.0).
    /// Manewr odsłonięty przez statek w tej rundzie (z tarcz, nie z momentu); brak = fałsz.
    Revealed {
        who: ShipRef,
        #[serde(default)]
        color: Option<Difficulty>,
        #[serde(default)]
        bearing: Option<Bearing>,
        #[serde(default)]
        speed: Option<(u8, u8)>,
        #[serde(default)]
        advanced: Option<bool>,
    },
    /// Odsłonięte manewry obu statków mają ten sam kierunek.
    SameBearing(ShipRef, ShipRef),
    /// Statek wydał w bieżącym ataku pasujący żeton.
    SpentInAttack(ShipRef, TokenSel),
    /// `who` atakował w tej rundzie (`target`: tego statku).
    AttackedThisRound {
        who: ShipRef,
        #[serde(default)]
        target: Option<ShipRef>,
    },
    /// Statek w zasięgu 0 przeszkody, nawet gdy linia strzału jej nie przecina.
    OnObstacle(ShipRef),
    /// Ścianka widoczna w rzucie bieżącego okna modyfikacji.
    HasDie(DieFace),
    /// Zdarzenie po skutku bomby należącej do właściciela tej karty.
    FriendlyBomb,
    /// Przynajmniej jedna przeszkoda w podanym paśmie od płytki statku.
    ObstacleRange {
        who: ShipRef,
        min: u8,
        max: u8,
        #[serde(default)]
        kind: Option<crate::geometry::obstacle::ObstacleKind>,
    },
    /// Odległość do żetonu urządzenia od płytki statku. Strona względem karty.
    DeviceRange {
        who: ShipRef,
        side: Side,
        min: u8,
        max: u8,
    },
    /// Istnieje karta spełniająca warunki wyboru przed opłaceniem kosztu.
    HasCard(CardSel),
    /// Statek ma uszkodzenie, które zdolność może teraz naprawić.
    Repairable(ShipRef, RepairSel),
    NearbyExplosive(ShipRef),
    NearFriendlyBuoy(ShipRef),
    /// Odmiana manewru ocenianego na tarczy lub w zdarzeniu. Talon obejmuje
    /// również oba przesunięcia końcowe beczki.
    Extra(crate::geometry::ManeuverExtra),
    /// Kierunek ujawnionego albo wykonanego manewru. Prosta i postój nie pasują.
    Direction(crate::geometry::Direction),
    /// Symbol namierzenia w wymaganiach broni użytej w tym ataku.
    AttackRequiresLock,
    /// Atak bronią z premią zasięgu, niezależnie od aktualnego pasma.
    RangeBonusAttack,
    /// Rodzaj akcji zdarzenia jest na pasku tego statku.
    HasEvAction(ShipRef),
    /// Statek wykonuje swoją aktywację, a nie np. akcję podczas cudzej.
    Activating(ShipRef),
    /// Akcja z kroku Perform Action, bez akcji przyznanych przez karty.
    InActionStep,
    /// Szablon manewru albo ruchu z akcji przeszedł przez ten statek.
    MovedThrough(ShipRef),
    /// Aktualna wartość zasobu jest mniejsza od pojemności karty.
    BelowCapacity(ShipRef, Res),
    /// Akcja z paska aktywnej strony wyposażonego ulepszenia w podanym slocie.
    ActionFromUpgrade(String),
    /// Dodatkowy warunek zasięgu od DRK-1 przy zagłuszaniu.
    ViaProbe(ShipRef, u8, u8),
    /// Kierunek wskaźnika, także gdy obrońca zajmuje dwa sąsiednie łuki.
    TurretFacing(ShipRef, crate::rules::TurretFacing),
    /// Obiekt zdalny w zasięgu od statku. Nie obejmuje bomb ani min.
    RemoteRange(ShipRef, Side, u8, u8),
    /// Statek z rodziny TIE (oznaczenie podwozia, nie nazwa pilota).
    Tie(ShipRef),
    /// Okno kolejki statku innego niż posiadacz karty.
    BeforeTurn(ShipRef, Window),
    /// Cel zwykłego namierzenia. Obejmuje także obiekty inne niż statki.
    Lockable(ShipRef, ShipRef),
    /// Urządzenie położone w zdarzeniu nadal jest bombą.
    DroppedBomb,
    /// Cel namierzony przez nosiciela w chwili wypuszczenia.
    CarrierLock(ShipRef),
    /// Udała się ostatnia dodatkowa akcja z tej ramki zdolności.
    GrantedAction,
    /// Dodatkowa akcja była nieobecna na pasku jej wykonawcy.
    GrantedOffBar,
    /// Własny krok Perform Action, bez akcji z nadania.
    PerformActionStep(ShipRef),
    /// Dotychczas w tej rundzie statek był celem ataku.
    DefendedThisRound(ShipRef),
    /// Manewr wykonał się tylko częściowo.
    PartialManeuver,
    /// Stan oznaczony przez tę samą kartę, także przez inną jej zdolność.
    Marked(ShipRef),
    CrossedObstacle,
    Deployed,
    /// Bieżące uprawnienie do ataku dodatkowego pochodzi z tej karty.
    BonusFromThisCard,
    /// Deklaracja ataku wymagała wydania ładunku tej broni.
    WeaponChargeSpent,
    Fleeing,
    /// Istnieje nieprzerzucony wynik dostępny do modyfikacji.
    CanReroll(DieFace),
    BeforeForces,
    AfterForces,
    LinkedIg(crate::geometry::ObjectId),
    /// Ta karta określa właśnie sposób wykonania akcji.
    ReplacingAction,
    /// Po uwzględnieniu grantów i zmian koloru dostępna jest biała wersja.
    WhiteAction(ActionKind),
    /// Próba była rozliczona, również jeśli na końcu ruchu nie było miejsca.
    AttemptedAction,
    /// W chwili rozpoczęcia akcji, przed poniesieniem kosztu jej koloru.
    ActedStressed,
    /// Podstawka przecina linię wybraną podczas deklaracji ataku.
    ObstructsAttack(ShipRef),
    /// Karta ulepszenia o wskazanym identyfikatorze XWS.
    Equipped(ShipRef, String),
    Fuses(Cmp, u8),
    /// W tym ataku obrońcy przydzielono odkrytą kartę pilota.
    PilotDamageDealt,
    AttackFlagged(AttackFlag),
    NonRecurringForce(ShipRef),
    /// Pula kości ataku przed rzutem, po uwzględnieniu zasad biernych i modyfikatorów.
    AttackPoolAtMost(u8),
    /// Statek z cechą Droid na karcie pilota albo podwoziu.
    Droid(ShipRef),
    HasEngaged(ShipRef),
    /// Wlicza czerwone namierzenia na ten statek.
    HasRedOrOrange(ShipRef),
    ExecutedManeuver(ShipRef),
    WouldRecover(ShipRef),
    NoDeviceThisRound,
    ObstructedByExplosive,
    ChosenObstacle,
    ChosenDevice,
    CoordinatedTeam,
    DeviceRoll,
    SameChassis(ShipRef, ShipRef),
    CoordinateAllowed(ShipRef),
    GrantedKind(ActionKind),
    EquippedSide(ShipRef, String, bool),
    PassedObstacle,
    CanLand,
    HasDamageAction,
    CanRepairAgain,
    Removable(ShipRef, TokenSel),
    HasStash,
    CanReceive(ShipRef),
    Allied(ShipRef),
    HasDial(ShipRef),
    PurpleAction(ActionKind),
    /// Żeton celu scenariusza na macie, włącznie z nieaktywnym.
    ObjectiveRange(ShipRef, u8, u8),
}

/// Liczba.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Num {
    N(i8),
    Count(Box<ShipSet>),
    Tokens(ShipRef, TokenSel),
    Counter(ShipRef, Res),
    /// Liczba wybrana krokiem `ChooseNumber`.
    Chosen,
    /// Liczba wyników w rzucie tej zdolności.
    Rolled(DieFace),
    AttackRange,
    Add(Box<Num>, Box<Num>),
    Min(Box<Num>, Box<Num>),
    Max(Box<Num>, Box<Num>),
    /// Inicjatywa statku (dodatek P.13.0: "initiative lower than yours").
    Initiative(ShipRef),
    /// Prędkość manewru odsłoniętego w tej rundzie (dodatek P-D14 pkt 13; razem z
    /// `Cond::Revealed`, gdy brak odsłoniętego ma dawać fałsz).
    RevealedSpeed(ShipRef),
    /// Niewykreślone wyniki w oknie przed albo po neutralizacji.
    RemainingHits,
    RemainingCrits,
    /// Niewykreślone uniki przed neutralizacją.
    RemainingEvades,
    DamageCards(ShipRef),
    HullRemaining(ShipRef),
    /// Liczba kości rzeczywiście rzuconych, przed dodaniem lub anulowaniem wyników.
    AttackDice,
    DefenseDice,
    /// Bieżące wyniki w aktywnym oknie modyfikacji.
    DiceCount,
    DieCount(DieFace),
    /// Liczba obrażeń (DamageSuffered, Defended), kart (AttackEnd), żetonów
    /// (TokenCleared) lub prędkość wykonanego manewru (ManeuverExecuted).
    EvCount,
    /// Suma namierzeń przyjaznych statków na wskazany obiekt.
    FriendlyLocks(ShipRef),
    /// Bieżące wyniki ataku, także podczas obrony i po neutralizacji.
    AttackResults(DieFace),
    /// Zwrotność statku po zmianach, bez premii obrony za zasięg i przesłonięcie.
    Agility(ShipRef),
    /// Przyjazne bomby w zakresie 0–1 od wskazanego statku.
    FriendlyBombs(ShipRef),
    /// Przyjazne urządzenia w łuku aktualnej broni.
    FriendlyDevicesInArc(ShipRef),
    /// Liczba wyników z ostatniego rzutu lub przerzutu tej zdolności.
    RolledCount,
    /// Bieżący etap walki, także po ostatnim ataku danej inicjatywy.
    EngagementStep,
    /// Liczba kości dostępnych do przerzutu z tej karty po uwzględnieniu limitów.
    Rerollable,
}

impl Default for Num {
    fn default() -> Self {
        Num::N(0)
    }
}

/// Koszt (wszystko albo nic).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cost {
    /// Ładunki tej karty.
    Charge(u8),
    ChargeOf(CardSel, u8),
    Force(u8),
    Shield(u8),
    /// Żetony statku tej karty.
    Token(TokenSel, u8),
    TokenOf(ShipRef, TokenSel, u8),
    /// Wydanie namierzenia statku tej karty na wskazany statek.
    LockOn(ShipRef),
    /// Wydanie wyniku kości w bieżącym oknie kości.
    DieResult(DieFace, u8),
    /// Zdjęcie żetonów z tej karty.
    CardToken(TokenSel, u8),
    /// Po jednym ładunku lub punkcie Mocy za każdy wskazany statek.
    ChargePerTarget,
    ForcePerTarget,
}

/// Operacja na namierzeniach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LockOp {
    Acquire {
        who: ShipRef,
        on: ShipRef,
    },
    Break {
        who: ShipRef,
        on: ShipRef,
    },
    /// Przeniesienie wszystkich namierzeń statków strony `held_by` z `on` na `to`.
    MoveAll {
        held_by: Side,
        on: ShipRef,
        to: ShipRef,
    },
    /// Zerwij wszystkie namierzenia utrzymywane przez statek i na ten statek.
    BreakAll {
        who: ShipRef,
    },
    /// Zrywa tylko namierzenia przypisane do statku. Zachowuje jego własne.
    BreakAssigned {
        who: ShipRef,
    },
}

/// Które akcje przyznaje `GrantAction`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionFilter {
    Any,
    OnBarOf(ShipRef),
    Kinds(Vec<ActionKind>),
    /// Białe akcje statku, również z nagłówkiem „Action:” na kartach.
    White,
    /// Akcja tego samego rodzaju co w zdarzeniu ActionPerformed.
    EvAction,
    /// Wyłącznie samodzielna biała akcja na pasku, bez nagłówków kart.
    WhiteOnBar,
    /// Dopalacz szablonem prostej albo wskazanego łuku.
    BoostAlong(Option<crate::geometry::Direction>),
    /// Zamiast prostej albo łuku do dopalacza służy wyłącznie skręt.
    TurnBoost,
    /// Szablon prędkości dwa dla wybranej akcji.
    LongReposition(ActionKind),
    /// Od drugiego statku w grupie wymagany jest ten sam rodzaj akcji.
    GroupCoordinate,
    DamageCards,
    /// Jedno namierzenie, wyłącznie na obiekt wskazany wcześniej.
    LockObject(ShipRef),
}

/// Karta uszkodzenia do naprawy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RepairSel {
    Any,
    Faceup,
    Facedown,
    /// Odkryta karta z cechą Ship (np. druga akcja R5).
    FaceupShip,
    /// Odkryta karta. Po naprawie karty Ship napraw tę samą ponownie.
    FaceupTwiceShip,
}

/// Zbiór dla `ForEach`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetRef {
    Where(ShipSet),
    /// Cele wskazane w `targets` (także "1 or more").
    Targets,
}

/// Wariant wyboru (`Choose`, `ChooseBy`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opt {
    pub label: String,
    #[serde(default)]
    pub cost: Vec<Cost>,
    #[serde(default)]
    pub steps: Vec<Step>,
}

/// Flaga bieżącego ataku.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AttackFlag {
    NoDefenseMods,
    NoAttackMods,
    /// Anuluj wszystkie wyniki kości (atak bez obrażeń).
    CancelAllResults,
    /// Uniki neutralizują najpierw krytyki, potem trafienia.
    CritsFirst,
    /// Wyniki uniku nie mogą anulować krytyków.
    CritsProtected,
    /// Alpha-3E: nieanulowane krytyki nakładają jony zamiast obrażeń.
    IonizeCriticalHits,
    /// Po opłaceniu efektu liczba kości obrony nie przekracza trafień i krytyków.
    DefenseLimitedByHits,
    /// Po obronie, także gdy obrońca nie został trafiony.
    StrainAfterDefense,
    /// Dopiero po rozliczeniu istniejącego żetonu wyczerpania.
    DepleteAfterRoll,
    /// Zmieniono wynik, można odzyskać Moc za uszkodzenie pilota.
    Malice,
    /// Ta deklaracja korzysta z dodatkowej kości podwójnego lasera.
    HeavyTwinLaser,
    /// Fizyczne przesłonięcie zachowane dla zdolności, bez dodatkowej kości obrony.
    IgnoreObstruction,
}

/// Operacja na żetonach leżących na tej karcie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardTokenOp {
    Place,
    /// Zdjęcie z karty i zdobycie pasującego żetonu przez statek.
    Take,
    /// Wszystkie z karty na statek.
    ReleaseAll,
}

/// Przypisanie albo zdjęcie karty stanu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConditionOp {
    Assign,
    Remove,
    /// Każdy wskazany statek otrzymuje własny egzemplarz, np. Primed for Speed.
    AssignCopy,
}

/// Do kiedy działa `Timed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Until {
    EndOfAttack,
    EndOfPhase,
    EndOfRound,
    /// Do rozliczenia najbliższego manewru tego statku w tej fazie.
    ManeuverExecuted,
    /// Zmiana inicjatywy od fazy systemowej przez całą aktywację.
    EndOfActivation,
}

/// Co w ataku dodatkowym musi być jeszcze nieużyte przez atakującego w tej rundzie.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Fresh {
    #[default]
    No,
    Target,
    Arc,
    Weapon,
    /// Powtórzenie poprzedniego ataku tą samą bronią.
    RepeatWeapon,
    /// Kierunek użytej wieżyczki jest niedostępny do końca rundy.
    ConsumeTurretArc,
    /// Koszt dodatkowego strzału opłacono przy użyciu karty (Saturation Rockets).
    Prepaid,
}

/// Akcja dopisana do paska akcji (z opcjonalną akcją połączoną).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BarAction {
    pub action: ActionKind,
    pub color: Difficulty,
    #[serde(default)]
    pub linked: Option<(ActionKind, Difficulty)>,
}

/// Hak reguły biernej i `Timed`. Etapy 13-14 dopisują swoje na końcu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hook {
    /// Zmiana liczby kości ataku o `value`.
    AttackDice,
    DefenseDice,
    RangeBonus,
    ActionBarAdd(BarAction),
    ActionColor(ActionKind, Difficulty),
    ActWhileStressed(ActionKind),
    Initiative,
    /// Inicjatywa w fazie walki równa `value`.
    EngageInitiative,
    /// Dodatkowy krok walki przy inicjatywie `value`.
    ExtraEngageStep,
    /// Największy zasięg koordynacji równy `value` (`Each` = statek koordynowany).
    CoordinateRange,
    LockRange,
    MustTargetClosest,
    /// Zmiana koloru manewrów pasujących do kierunku i prędkości.
    DialColor {
        #[serde(default)]
        bearing: Option<Bearing>,
        #[serde(default)]
        speed: Option<(u8, u8)>,
        #[serde(default)]
        from: Option<Difficulty>,
        to: Difficulty,
    },
    /// Statek nie może modyfikować żadnych kości, także cudzych.
    NoDiceMods,
    /// Zmiana trudności o value stopni (warunek Maneuver bada drukowany manewr).
    DialDifficulty,
    /// Zmiana tylko wskazanego koloru (rodzaj, z, na).
    ActionColorFrom(ActionKind, Difficulty, Difficulty),
    /// Nie wolno zdobyć namierzenia w zasięgu 1.
    NoLockAtOne,
    /// Obejmuje także akcje z nagłówkiem Action na kartach.
    AnyActionWhileStressed,
    /// Podczas ruchu pomiń skutki przeszkód podanego typu (None = wszystkie).
    IgnoreObstaclesMoving(Option<crate::geometry::obstacle::ObstacleKind>),
    /// Q7 Astromech pozwala na beczkę lub dopalacz przez przeszkodę, ze skutkami.
    RepositionAcrossObstacles,
    /// Experimental Scanners rozszerza namierzanie na całą matę.
    LockBeyondThree,
    /// Nikt nie może modyfikować kości tego statku.
    UnmodifiableDice,
    /// Zakaz wydania określonego rodzaju żetonów. Ich zdjęcie i przekazanie nadal działają.
    NoSpend(TokenType),
    NoGreenSpend,
    /// Brak symbolu odnawiania Mocy na całym statku. Nie blokuje Recover z kart.
    NoRecurringForce,
    /// Namierzenie można wydać na zdolność, ale nie na zwykły przerzut.
    NoLockReroll,
    /// Zachowuje czerwony manewr zamiast zastąpienia go białą prostą 2.
    RedWhileStressed,
    /// Statek nie może zmieniać swoich kości. Przeciwnik nadal może je modyfikować.
    NoOwnDiceMods,
    /// Podczas sprzątania zachowaj do `value` żetonów każdego pasującego rodzaju.
    /// None obejmuje wszystkie okrągłe żetony. Ujemna wartość znosi limit.
    KeepEndTokens(Option<TokenType>),
    /// Wyjątek tylko dla akcji białych po rozpatrzeniu zmian koloru.
    WhiteWhileStressed,
    /// Pinpoint Tractor Array nie dopuszcza obrotu na tył.
    NoRearTurret,
    /// Zakaz wykonania akcji danego rodzaju także z uprawnienia innej karty.
    ForbidAction(ActionKind),
    /// Blokuje wydawanie Mocy, zachowuje stan licznika i odzyskiwanie.
    NoForce,
    /// Pozwala na atak podstawowy w bullseye mimo rozbrojenia.
    DisarmedPrimaryBullseye,
    /// Stała zgoda na atak mimo nakładania się na przeszkodę.
    AttackOnObstacle,
    /// Zwykły krok akcji po częściowym manewrze. Kolizja nadal ma skutki.
    ActAfterPartial,
    ReloadBonus,
    /// Wyjątek oceniany dla konkretnej broni, celu i zasięgu deklaracji.
    AttackWhileDisarmed,
    SpecialAttackOnAsteroid,
    /// Ignoruj wyłącznie warunek namierzenia albo dowolny wymagany żeton.
    IgnoreLockRequirement,
    IgnoreTokenRequirement,
    /// Granica po dodaniu modyfikatorów kości. Nie zmienia liczby wyników po rzucie.
    MaxAttackDice,
    MaxDefenseDice,
    /// Atakujący może przerzucić najwyżej value własnych kości w całym ataku.
    AttackRerollLimit,
    /// Dotyczy kości atakującego, niezależnie od wykonawcy przerzutu.
    NoAttackRerolls,
    /// Wolno zmieniać własne kości ataku tylko przez domyślne wydanie namierzenia.
    LockOnlyAttackMods,
    FocusAtZero,
    /// Ile żetonów trzeba do zastosowania efektu strain albo deplete.
    StrainDepleteThreshold,
    /// Beczka szablonem łuku zamiast prostej.
    BankBarrelRoll,
    /// Opcjonalny łuk za ładunek z karty statku.
    PaidBankBarrelRoll,
    /// Opcjonalny łuk za strain, tylko w akcji beczki.
    StrainBankBarrelRoll,
    /// Zamiana wykonywanego manewru, bez zmiany odsłoniętej tarczy.
    /// Drugi parametr narzuca kolor. Bez niego value zmienia trudność o stopnie.
    ManeuverSwap(crate::geometry::ManeuverExtra, Option<Difficulty>),
    SegnorSwap(crate::geometry::Direction),
    /// Zwykły krok akcji jest pomijany. Akcje przyznane przez karty pozostają.
    SkipActionStep,
    /// Ograniczenie wydawania zielonych żetonów dotyczy tylko modyfikacji obrony.
    NoGreenDefenseMods,
    /// Ignorowanie skutków nachodzącej chmury (nie przesłonięcia ataku).
    IgnoreGasLock,
    /// Blokuje także nagłówki „Action:” na kartach.
    NoActions,
    /// Zakaz dodatkowych akcji wyłącznie w trakcie własnej aktywacji.
    NoActionsActivating,
    NoCoordinate,
    /// Pozwala zagłuszać także siebie lub sprzymierzeńca.
    FriendlyJam,
    /// Wybierz na karcie stanu uszkodzenie pilota zamiast pierwszego krytyka.
    ReplaceCriticalWithPilot,
    /// Podmiana samej prędkości bez zmiany zawartości tarczy.
    ManeuverSpeed(u8),
    /// Ograniczenia przy koordynacji rozliczanej jako efekt, bez wykonania akcji.
    CoordinateOwnBar,
    CoordinateStressed,
    /// Pamięć zdolności karty, ograniczona przez Until i źródło reguły.
    AbilityMarker,
    NoAttackTokenMods,
    /// Zniszczony statek pozostaje na stole aż do końca fazy walki.
    StayUntilEndOfEngagement,
    /// Zamiast przyjaznych statków strona tego statku liczy się jako sojusznicza.
    BrokenTrust,
    /// Po zastosowaniu koloru manewru, także gdy był częściowy.
    StrainAfterDifficulty,
    /// Zamiast planowanego manewru wykonaj białe zatrzymanie i przyjmij stres.
    StopAndStress,
    /// Przy trzecim namierzeniu właściciel wybiera, które zerwać.
    TwoLocks,
    /// Zasięg ataku 0 jest zasięgiem 1 od chwili deklaracji.
    TreatZeroAsOne,
    /// Torpedy i pociski mogą strzelać o jedno pasmo bliżej albo dalej.
    ExtendWarheadRange,
    /// Alternatywy deklarowane przez wybranie celu poza zwykłym łukiem lub zasięgiem.
    RearSpecial,
    RearWarhead,
    TurretCannon,
    /// Dozwolony atak przeciw innemu przyjaznemu statkowi.
    FriendlyAttack,
    /// Po rzucie obronnym dodaj unik przy dokładnie value wyrzuconych unikach.
    EvadeGuess,
    /// Kości ataku modyfikuje wyłącznie karta wybranej broni.
    WeaponOnlyAttackMods,
    /// Zakaz modyfikacji kości atakującego przez obrońcę.
    NoEnemyAttackMods,
    /// Po rzucie z karty właściciel potwierdza wynik przyciskiem Done.
    ReviewAbilityRoll,
    RelocateObstacle,
    CannotBeLocked,
    NoJamToken,
    LocksOnlyBeyondThree,
    ShareIgPilot,
    /// Czerwone dopalacze, beczki i SLAM używają kolejnego szablonu.
    LongRedTemplate,
    /// Zamiast prostej do odkrywania używa dwójki po łuku.
    BankDecloak,
    /// Dodatkowy szablon do dopalacza.
    TurnBoost,
    /// Podmiana szablonu pętli Segnora, z zachowaniem obrotu i trudności.
    SegnorTemplate(crate::geometry::Bearing),
    /// Kolizja ze statkiem podczas zadeklarowanego dopalacza uruchamia cofanie po szablonie.
    PartialBoost,
    /// Wrogowie w przednim łuku w zasięgu 0–1 liczą się także jako bullseye.
    CloseBullseye,
    /// Przy strzale z broni głównej pomiń dalsze przeszkody.
    IgnoreDistantObstacles,
    CriticalToFuse,
    /// Wynik wskazany przez kartę dla konkretnego statku przed rzutem.
    NamedResult(DieFace),
    /// Najbliższa broń specjalna może pominąć wymóg skupienia lub namierzenia.
    IgnoreFocusOrLock,
    /// W czasie całego ataku ta strona może zmodyfikować najwyżej jedno skupienie.
    OneFocusResult,
    /// Własne skupienia można wydawać w ataku lub obronie przyjaznego statku.
    ShareFocus,
    /// Akcja namierzenia ograniczona do przedniego lub tylnego łuku.
    AxialLock,
    /// Przy rozliczaniu własnych ulepszeń można zmniejszyć zasięg do sojusznika.
    CloseAlliesForUpgrades,
    /// Po zniszczeniu pozostaje do własnego ataku lub pasu.
    StayUntilEngaged,
    /// Faktycznie wykonana prędkość, także po zmianie manewru.
    ExecutedSpeed,
    /// Zastępuje bazową zwrotność przed dodaniem premii obrony.
    AgilityValue,
    /// Utrata jednego odnowienia wskazanego zasobu.
    PreventRecovery(crate::state::Counter),
    CoordinateTeam,
    ReviewDeviceRoll,
    StrainOnLockedDetonation,
    DetonationControl,
    /// Zasięg akcji Jam i Coordinate rośnie o value.
    JamCoordinateRange,
    /// Rozszerzenie za wydanie namierzenia przed rozliczeniem skutku.
    SpendLockForRange,
    /// Własny filtr statku koordynującego. Each jest odbiorcą.
    CannotCoordinate,
    /// Przy koordynacji dopuszcza sprzymierzeńców należących do tego samego gracza.
    CoordinateAllies,
    SideslipBank(crate::geometry::Direction),
    /// Wszystkie skutki przeszkód, także przy ataku i namierzeniu.
    IgnoreObstacles,
    IgnoreLockedObstacles,
    IgnoreAtZero,
    IgnoreOverlapping,
    IgnoreObstacle(crate::geometry::ObjectId),
    DamageActionWhileStressed,
    DamageActionWhileIonized,
    SelectStartingDamage,
    /// Zakaz zdjęcia, wydania lub przekazania stresu.
    KeepStress,
    SkippedManeuver,
    /// W zasięgu value broniący się pożycza skupienie albo unik za nadwyrężenie dawcy.
    ShareDefenseTokens,
    /// Top Cover chroni przed skutkami własnych urządzeń.
    IgnoreFriendlyDevices,
    /// Without a Trace pozostawia sojusznikom możliwość namierzenia.
    CannotBeLockedByEnemies,
    /// Reckless pozwala zamienić szablon wyłącznie w czerwonej akcji.
    RedTurnTemplate,
    /// Strut-Lock Override pomija przelot przez przeszkodę, ale nie lądowanie na niej.
    IgnorePassedObstacles,
}

/// Zmiana jednego szablonu wystawienia. Parametry wybiera gracz na karcie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceChange {
    Bank(crate::geometry::Direction),
    TurnOne(crate::geometry::Direction),
    TurnThree(crate::geometry::Direction),
    StraightThree,
    Faster,
    Slower,
    Launch,
    LaunchOne,
    LaunchFive,
    Side(crate::geometry::Direction),
    /// Gyro-Cockpit wydaje ładunek statku w chwili zrzutu z boku.
    PaidSide(crate::geometry::Direction),
    CommandoBank {
        turn: crate::geometry::Direction,
        side: Option<crate::geometry::Direction>,
    },
    StressBank(crate::geometry::Direction),
    TouchBomb,
    /// Sol Sixxa może zastąpić tylko prostą o prędkości 1.
    BankOne(crate::geometry::Direction),
}

/// Wyjątek od zwykłego wystawienia urządzenia w fazie systemowej.
/// Zastosowany szablon i wybór rodzaju żetonu nadal podlegają kontroli.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceOrder {
    Bomb,
    Device,
    EitherEnd,
    StraightThree,
    StraightOrBank,
    /// Wyłącznie z przednich prowadnic, prosto lub łukiem 3.
    LaunchThree,
}

/// Krok zdolności.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    // Żetony i liczniki.
    Gain(ShipRef, TokenType, Num),
    Remove(ShipRef, TokenSel, Num),
    Transfer {
        from: ShipRef,
        to: ShipRef,
        sel: TokenSel,
        n: Num,
    },
    Recover(ShipRef, Res, Num),
    Lose(ShipRef, Res, Num),
    // Namierzenia i akcje.
    Lock(LockOp),
    /// Skutek akcji wbudowanej (koordynacja, zagłuszenie) bez wykonania akcji przez `who`.
    Perform {
        who: ShipRef,
        action: ActionKind,
        #[serde(default)]
        target: Option<ShipRef>,
        #[serde(default)]
        ignore_range: bool,
    },
    GrantAction {
        who: ShipRef,
        filter: ActionFilter,
        #[serde(default)]
        color: Option<Difficulty>,
        #[serde(default)]
        even_stressed: bool,
        /// Żeton stanowiący koszt próby akcji. Rezygnacja z wyboru nie nalicza kosztu.
        #[serde(default)]
        gain_on_attempt: Option<TokenType>,
    },
    BonusAttack {
        who: ShipRef,
        weapon: WeaponSel,
        #[serde(default)]
        target: Option<ShipRef>,
        /// Łuk, z którego wolno zaatakować (dodatek P-D14 pkt 13).
        #[serde(default)]
        arc: Option<ArcSel>,
        /// Ograniczenie do celu, łuku albo broni nieużytych w tej rundzie (P-D14 pkt 13).
        #[serde(default)]
        fresh: Fresh,
    },
    // Obrażenia.
    Damage {
        who: ShipRef,
        #[serde(default)]
        hits: Num,
        #[serde(default)]
        crits: Num,
    },
    Repair {
        who: ShipRef,
        what: RepairSel,
    },
    Expose {
        who: ShipRef,
        n: Num,
    },
    // Sterowanie.
    If(Cond, Vec<Step>, Vec<Step>),
    ForEach(SetRef, Vec<Step>),
    /// Wybiera właściciel tej karty.
    Choose(Vec<Opt>),
    /// Wybiera właściciel wskazanego statku (także wybory wewnątrz opcji).
    ChooseBy(ShipRef, Vec<Opt>),
    /// "Then you may": pytanie tak/nie właściciela tej karty.
    May(String, Vec<Step>),
    /// Kolejny cel w trakcie przebiegu (`Target(n)` po celach z `targets`).
    ChooseShips(TargetSpec),
    ChooseNumber(Num),
    ChooseCard(CardSel),
    // Kości.
    Roll {
        color: DieColor,
        count: Num,
    },
    /// Zmiana `count` wyników kości bieżącego okna (kości ataku albo obrony, czyjekolwiek).
    DiceChange {
        from: DieFace,
        to: DieFace,
        count: Num,
    },
    DiceAdd(DieFace),
    /// Przerzut najwyżej `max` kości bieżącego okna; "any number" = `N(127)`.
    DiceReroll {
        max: Num,
        /// Tylko kości z tymi wynikami (pusta = dowolne; dodatek P.13.0).
        #[serde(default)]
        faces: Vec<DieFace>,
    },
    DiceCancel {
        face: DieFace,
        count: Num,
    },
    AttackDiceMod(Num),
    DefenseDiceMod(Num),
    AttackFlag(AttackFlag),
    // Karta i zasady.
    Flip(CardSel),
    CardToken(CardTokenOp, TokenSel, Num),
    /// Klucz karty stanu (`xws`), statek.
    Condition(ConditionOp, String, ShipRef),
    Timed {
        hook: Hook,
        value: i8,
        who: ShipRef,
        until: Until,
        /// Mnożnik: wartość = `value` x `per`, liczona raz przy wykonaniu kroku (P-D14 pkt 13).
        #[serde(default)]
        per: Option<Num>,
    },
    /// Skutek odroczony do chwili `at`.
    Later {
        at: When,
        steps: Vec<Step>,
    },
    /// Zastąpienie zdarzenia momentu (`TokenGained`): cofa zdobycie, opcjonalnie przekazuje
    /// żeton innemu statkowi.
    ReplaceEvent {
        #[serde(default)]
        redirect: Option<ShipRef>,
    },
    Special(SpecialId),
    /// Statek cierpi 1 obrażenie, żeby anulować pasujące trafienie lub krytyk.
    SufferToCancel(ShipRef),
    Drop {
        kind: crate::geometry::device::DeviceKind,
        speed: u8,
    },
    Launch {
        kind: crate::geometry::device::DeviceKind,
        speed: u8,
    },
    /// Wybierz wyposażoną bombę, wydaj jej ładunek i wystrzel.
    LaunchBomb(u8),
    FuseDevice,
    /// Rozdaj zakrytą kartę z pominięciem osłon. To nie jest otrzymanie obrażeń.
    DealFacedown(ShipRef),
    AdjustDevice {
        change: DeviceChange,
        #[serde(default)]
        second: bool,
    },
    /// Przeszkoda wystawiana z karty. Łuk wybiera się dla Electro-Chaff.
    PlaceObstacle {
        kind: crate::geometry::device::DeviceKind,
        #[serde(default)]
        bank: Option<crate::geometry::Direction>,
    },
    DeployProbe(crate::geometry::device::Placement),
    DamageRemote(Num),
    LaunchSwarm(Option<crate::geometry::Direction>),
    AlignSwarm(bool),
    /// Każda naprawa rozpatruje bieżącą pulę na nowo, np. po rzucie Kuiila.
    RepairMany {
        who: ShipRef,
        what: RepairSel,
        n: Num,
    },
    /// Wskazuje przeciwnik. Strony, koszty i źródło kart nadal względem właściciela.
    OpponentChoosesShips(TargetSpec),
    /// Wybór prowadnic żetonu na końcu szablonu zrzutu.
    DropCommando {
        team: crate::geometry::device::Team,
        front: bool,
    },
    /// Ćwierćobroty w miejscu. W lewo -1, w prawo 1, o pół obrotu 2.
    RotateShip(ShipRef, i8),
    /// Zmiana kierunku wskaźnika bez wykonywania akcji obrotu.
    SetTurret(ShipRef, crate::rules::TurretFacing),
    /// Obrót pojedynczej wieżyczki na łuk obejmujący wskazaną jednostkę.
    FaceTurret(ShipRef, ShipRef),
    /// Obowiązkowy przerzut po wybraniu karty. N(127) jako min obejmuje
    /// wszystkie dostępne kości, pozostałe liczby wymagają pełnej puli.
    RerollRequired {
        min: u8,
        max: u8,
    },
    /// Rzut właściciela wskazanego statku, np. przy wybuchu w zasięgu.
    RollBy {
        who: ShipRef,
        color: DieColor,
        count: Num,
    },
    /// Opcje wybiera drugi gracz, również gdy nie ma już statków na stole.
    OpponentChooses(Vec<Opt>),
    /// Przyrost ograniczony do tego pułapu, bez obniżania większej puli.
    AddAttackDieUpTo(u8),
    /// Ruch bez wykonywania akcji. Gracz wskazuje szablon i wyrównanie.
    Reposition(ActionKind),
    /// Odwrócenie kierunku odsłoniętej tarczy.
    MirrorDial,
    /// Obrócenie tarczy w fazie System. Nie jest zdarzeniem DialRevealed.
    ShowDial,
    /// Obrót bez wykonywania akcji. Wskazuje właściciel statku.
    RotateTurret(ShipRef),
    /// Zniszczenie bez otrzymania obrażeń, np. Rigged Energy Cells.
    Destroy(ShipRef),
    /// Zmiana tarczy po odsłonięciu. Filtry tej samej prędkości i trudności.
    ChangeDial(ShipRef, bool, bool),
    /// Ta sama trudność i kierunek, prędkość o jeden większa lub mniejsza.
    ChangeSpeed(ShipRef),
    /// Zmiana jednego z bieżących wyników bez wydawania ani dodawania kości.
    DiceChangeAny(DieFace),
    /// Gdy przeciwnik prowadzi, przenieś jeden zdobyty punkt na tę kartę stanu.
    ClaimMissionPoint,
    /// Obrońca przyjął trafienie zamiast obu rzutów i modyfikacji.
    AcceptHit(DieFace),
    /// R2-A6. Zmiana tarczy o jeden w górę lub w dół bez wymogu tego samego koloru.
    AdjacentSpeed(ShipRef),
    /// Zmiana na podstawowy manewr o jeden szybszy.
    FasterBasic(ShipRef),
    /// Inny nieczerwony manewr o tej samej prędkości.
    Navigate(ShipRef),
    WithdrawAtEdge,
    /// Odrzuć wszystkie uszkodzenia zamiast zniszczenia.
    DiscardAllDamage,
    /// Do rezerwy do następnej fazy planowania, powrót od własnej krawędzi.
    WithdrawPlayerEdge,
    /// Obowiązkowy przerzut pasujących wyników aż do podanego limitu.
    RerollMatching(DieFace, u8),
    /// Nowy rzut wszystkich kości bez zaliczenia jako przerzut.
    RollAgain,
    /// Ponów rzut wszystkich lub wybranych wyników z karty przed jego rozliczeniem.
    RepeatAbilityRoll(Option<DieFace>),
    InspectDamage(ShipRef),
    ChooseDamage(ShipRef),
    DurgeRepair,
    AdjustFuses(i8),
    /// Jeżeli wskazany wynik nie wypadł, rzucający wybiera kość do zmiany.
    ResolveNamedResult,
    /// Wybór do N różnych statków po ustaleniu liczby z kontekstu zdarzenia.
    ChooseUpTo(ShipSet, Num),
    PreventRecovery(ShipRef),
    MatchAgilityToManeuver,
    /// Wydaj pożyczony żeton na zwykłą modyfikację wskazanego wyniku.
    SharedToken(TokenType, DieFace),
    /// Zapisz rodzaj wykonanej akcji, gdy zgadza się z paskiem tej karty.
    RememberMatchedAction,
    /// Wybiera właściciel zdolności, również przy żetonach przeciwnika.
    RemoveRedOrOrange(ShipRef),
    DropEquipment(DeviceOrder),
    PlaceProbe,
    RemoveDevice,
    RelocateTeam,
    PreventDetonation,
    RepeatDeviceDie,
    FinishActivation,
    /// Koordynacja celu akcji i ostatniej grupy ChooseShips.
    CoordinateGroup(Option<Difficulty>),
    /// Kroki wewnętrzne wspólnego okna po przemieszczeniu podstawki.
    ReviewMotion,
    CheckRedDifficulty,
    /// Kończy okno i odpowiednio pomija skutki jednej przeszkody lub
    /// wznawia obowiązkowe sprawdzenie trudności po przyznanej akcji.
    FinishReview(Option<Until>),
    SkipManeuver,
    RepairOwnDamage,
    RepairAgain,
    SelectStartingDamage,
    /// Tajne przypisanie i odkrycie weryfikowane względem katalogu eskadry.
    StashIllicit,
    RevealIllicit,
    /// Wyposażenie wybrane przez ChooseCard. Przy wymianie zapisujemy
    /// pierwszy slot zanim gracz wskaże drugi.
    AssignUpgrade(ShipRef),
    StoreCard,
    ExchangeIllicits,
    EquipSwitch(ShipRef),
    InspectDial(ShipRef),
    GuessDial(ShipRef),
    ResetOnMatch(ShipRef),
    /// Nantex: żeton jako koszt obrotu, dopiero po akcji opcjonalny ruch za tractor.
    PinpointTractorArray,
    /// Automatyczna zamiana jednej kości według kolejności w rzucie, bez pytania o indeks.
    DiceChangeFirst {
        from: DieFace,
        to: DieFace,
    },
    /// Po zapłacie za wybraną liczbę kości przerzuć dokładnie tyle.
    RerollChosen,
    /// Dopalacz prostą 1, bez wykonywania akcji.
    StraightBoost,
    /// Usuń jeden czerwony żeton, także namierzenie na tym statku.
    RemoveRed(ShipRef),
    /// Obowiązkowa prosta 1 po zniszczeniu (Unstable Sublight Engines).
    DestroyedStraight,
    /// Zwykłe obrażenia z akcji SLAM, z pominięciem osłon.
    UnshieldedHits(ShipRef, Num),
}

/// Rodzaj karty dodatkowej eskadry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExtraKind {
    Condition,
    Device,
    Remote,
}

/// Wpis źródła i paczki (`ability_specs.json`): program, przedruk o tym samym tekście albo
/// świadomy brak programu z powodem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpecEntry {
    Program(CardProgram),
    /// Ten sam program co karta o podanym kluczu (w tej samej sekcji).
    Same(String),
    /// Karta bez zdolności do automatyzacji (tekst fabularny, sama budowa listy); powód.
    None(String),
}

/// Program poza limitami albo z błędnym polem (tekst opisuje pierwszy błąd).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidProgram(pub String);

impl core::fmt::Display for InvalidProgram {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InvalidProgram {}

type Check = Result<(), InvalidProgram>;

fn bad<T>(what: impl Into<String>) -> Result<T, InvalidProgram> {
    Err(InvalidProgram(what.into()))
}

/// Etykieta: niepusta, w limicie, bez znaków sterujących.
fn check_label(s: &str, what: &str) -> Check {
    if s.trim().is_empty() || s.len() > MAX_LABEL_LEN || s.chars().any(char::is_control) {
        return bad(format!("{what}: zła etykieta {s:?}"));
    }
    Ok(())
}

fn check_list<T>(v: &[T], what: &str) -> Check {
    if v.len() > MAX_LIST {
        return bad(format!(
            "{what}: {} elementów (najwyżej {MAX_LIST})",
            v.len()
        ));
    }
    Ok(())
}

fn check_range(r: (u8, u8), what: &str) -> Check {
    if r.0 > r.1 || r.1 > MAX_RANGE {
        return bad(format!("{what}: zły zasięg {r:?}"));
    }
    Ok(())
}

/// Kontekst sprawdzania jednej zdolności albo reguły biernej: liczba celów dostępnych dla
/// `Target(n)` i czy wolno `Affected` (tylko w `Passive`).
struct Ctx<'a> {
    targets: usize,
    passive: bool,
    hook: Option<&'a Hook>,
}

/// Zła prędkość manewru w warunku.
fn check_speed(speed: Option<(u8, u8)>, what: &str) -> Check {
    match speed {
        Some((lo, hi)) if lo > hi || hi > 5 => bad(format!("{what}: zła prędkość")),
        _ => Ok(()),
    }
}

impl Ctx<'_> {
    fn ship(&self, r: ShipRef) -> Check {
        match r {
            ShipRef::Target(i) if usize::from(i) >= self.targets => {
                bad(format!("Target({i}) bez wskazanego celu"))
            }
            ShipRef::Affected if !self.passive => bad("Affected poza regułą bierną"),
            _ => Ok(()),
        }
    }

    fn expr_depth(d: usize) -> Check {
        if d > MAX_EXPR_DEPTH {
            return bad(format!("wyrażenie głębsze niż {MAX_EXPR_DEPTH}"));
        }
        Ok(())
    }

    fn set(&self, s: &ShipSet, d: usize, pick: bool) -> Check {
        Self::expr_depth(d)?;
        if let Some(r) = s.range {
            check_range(r, "zbiór statków")?;
        }
        self.ship(s.from)?;
        if let Some(a) = &s.arc {
            self.arc(a, d + 1)?;
        }
        self.cond(&s.cond, d + 1)?;
        let (lo, hi) = s.count;
        if pick && (hi == 0 || lo > hi || hi > MAX_PICK) {
            return bad(format!("zła liczba celów {:?}", s.count));
        }
        Ok(())
    }

    fn arc(&self, a: &ArcSel, d: usize) -> Check {
        if matches!(self.hook, Some(Hook::CloseBullseye)) {
            return bad("cykliczny zasięg bullseye");
        }
        Self::expr_depth(d)?;
        if let ArcSel::AnyOf(v) = a {
            if v.is_empty() {
                return bad("pusty AnyOf łuków");
            }
            check_list(v, "AnyOf łuków")?;
            for x in v {
                self.arc(x, d + 1)?;
            }
        }
        Ok(())
    }

    fn tokens(&self, t: &TokenSel, d: usize) -> Check {
        Self::expr_depth(d)?;
        if let TokenSel::LockOn(target) | TokenSel::Missing(target) = t {
            return self.ship(*target);
        }
        if let TokenSel::AnyOf(v) = t {
            if v.is_empty() {
                return bad("pusty AnyOf żetonów");
            }
            check_list(v, "AnyOf żetonów")?;
            for x in v {
                self.tokens(x, d + 1)?;
            }
        }
        Ok(())
    }

    fn card(&self, c: &CardSel) -> Check {
        if let CardSel::Named(key) = c
            && !valid_key(key)
        {
            return bad("Named: zły klucz karty");
        }
        if let CardSel::RecoverableCharge(who) = c {
            self.ship(*who)?;
        }
        if let CardSel::Upgrade { of, slot, .. } = c {
            self.ship(*of)?;
            if let Some(s) = slot {
                check_label(s, "slot")?;
            }
        }
        Ok(())
    }

    fn res(&self, r: &Res) -> Check {
        if let Res::ChargeOf(c) = r {
            self.card(c)?;
        }
        Ok(())
    }

    fn weapon(&self, w: &WeaponSel) -> Check {
        if let WeaponSel::Slot(s) = w {
            check_label(s, "slot broni")?;
        }
        Ok(())
    }

    fn cond(&self, c: &Cond, d: usize) -> Check {
        Self::expr_depth(d)?;
        let d = d + 1;
        match c {
            Cond::True | Cond::Phase(_) | Cond::Special(_) | Cond::EvAction { .. } => Ok(()),
            Cond::AttackPoolAtMost(_) => {
                if self.passive {
                    return bad(
                        "reguła bierna nie może zależeć od puli kości z uwzględnieniem zasad biernych",
                    );
                }
                Ok(())
            }
            Cond::ActionFromUpgrade(slot) => {
                if self.passive {
                    return bad("reguła bierna nie może zależeć od akcji zdarzenia z ulepszenia");
                }
                check_label(slot, "slot akcji")
            }
            Cond::Rolled(..)
            | Cond::CardSide(_)
            | Cond::Fuses(..)
            | Cond::CardTokens(..)
            | Cond::HasDie(_) => Ok(()),
            Cond::Not(x) => self.cond(x, d),
            Cond::All(v) | Cond::Any(v) => {
                check_list(v, "All/Any")?;
                v.iter().try_for_each(|x| self.cond(x, d))
            }
            Cond::Removable(..) | Cond::HasRedOrOrange(_) if self.passive => {
                bad("cykliczna kontrola zdjęcia żetonu")
            }
            Cond::Removable(s, t) | Cond::HasToken(s, t, _, _) => {
                self.ship(*s)?;
                self.tokens(t, d)
            }
            // Kolejność zależności: inicjatywa → tarcza → pasek akcji.
            Cond::Initiative(..) if matches!(self.hook, Some(Hook::Initiative)) => {
                bad("cykliczna inicjatywa")
            }
            Cond::Revealed { color: Some(_), .. }
                if matches!(
                    self.hook,
                    Some(Hook::Initiative | Hook::DialColor { .. } | Hook::DialDifficulty)
                ) =>
            {
                bad("cykliczna trudność")
            }
            Cond::HasAction(..) | Cond::HasEvAction(_)
                if matches!(
                    self.hook,
                    Some(
                        Hook::ActionBarAdd(_)
                            | Hook::Initiative
                            | Hook::DialColor { .. }
                            | Hook::DialDifficulty
                    )
                ) =>
            {
                bad("ActionBarAdd, inicjatywa ani tarcza nie może zależeć od HasAction")
            }
            Cond::Stressed(s)
            | Cond::TurretFacing(s, _)
            | Cond::Tie(s)
            | Cond::OnObstacle(s)
            | Cond::Ionized(s)
            | Cond::Damaged(s)
            | Cond::CritDamaged(s)
            | Cond::NearFriendlyBuoy(s)
            | Cond::NearbyExplosive(s)
            | Cond::Repairable(s, _)
            | Cond::Destroyed(s)
            | Cond::Side(s, _)
            | Cond::Size(s, _)
            | Cond::HasEvAction(s)
            | Cond::CanReceive(s)
            | Cond::Allied(s)
            | Cond::HasDial(s)
            | Cond::CarrierLock(s)
            | Cond::MovedThrough(s)
            | Cond::Activating(s)
            | Cond::HasAction(s, _) => self.ship(*s),
            Cond::LinkedIg(_)
            | Cond::HasStash
            | Cond::AfterForces
            | Cond::BeforeForces
            | Cond::Fleeing
            | Cond::Deployed
            | Cond::CanLand
            | Cond::PassedObstacle
            | Cond::CrossedObstacle
            | Cond::InActionStep => Ok(()),
            Cond::BelowCapacity(s, r) => {
                self.ship(*s)?;
                self.res(r)
            }
            Cond::Counter(s, r, _, n) => {
                self.ship(*s)?;
                self.res(r)?;
                self.num(n, d)
            }
            Cond::InArc { of, target, arc } => {
                self.ship(*of)?;
                self.ship(*target)?;
                self.arc(arc, d)
            }
            Cond::RemoteRange(who, _, min, max) => {
                self.ship(*who)?;
                check_range((*min, *max), "RemoteRange")
            }
            Cond::ObjectiveRange(who, min, max) => {
                self.ship(*who)?;
                check_range((*min, *max), "ObjectiveRange")
            }
            Cond::ViaProbe(who, min, max) => {
                self.ship(*who)?;
                check_range((*min, *max), "ViaProbe")
            }
            Cond::Range { a, b, min, max } => {
                self.ship(*a)?;
                self.ship(*b)?;
                check_range((*min, *max), "Range")
            }
            Cond::ObstacleRange { who, min, max, .. } => {
                self.ship(*who)?;
                check_range((*min, *max), "ObstacleRange")
            }
            Cond::DeviceRange { who, min, max, .. } => {
                self.ship(*who)?;
                check_range((*min, *max), "DeviceRange")
            }
            Cond::CoordinateAllowed(r) if !self.passive => self.ship(*r),
            Cond::CoordinateAllowed(_) => bad("cykliczny filtr koordynacji"),
            Cond::SameChassis(a, b) | Cond::SameSide(a, b) | Cond::Is(a, b) => {
                self.ship(*a)?;
                self.ship(*b)
            }
            Cond::Initiative(s, _, n) => {
                self.ship(*s)?;
                self.num(n, d)
            }
            Cond::Maneuver { speed, .. } => check_speed(*speed, "Maneuver"),
            Cond::Extra(_)
            | Cond::Direction(_)
            | Cond::AttackRequiresLock
            | Cond::RangeBonusAttack => Ok(()),
            Cond::Revealed { who, speed, .. } => {
                self.ship(*who)?;
                check_speed(*speed, "Revealed")
            }
            Cond::Attack {
                weapon, range, arc, ..
            } => {
                self.weapon(weapon)?;
                if let Some(r) = range {
                    check_range(*r, "Attack")?;
                }
                arc.as_ref().map_or(Ok(()), |a| self.arc(a, d))
            }
            Cond::SameBearing(a, b) => {
                self.ship(*a)?;
                self.ship(*b)
            }
            Cond::SpentInAttack(s, t) => {
                self.ship(*s)?;
                self.tokens(t, d)
            }
            Cond::AttackedThisRound { who, target } => {
                self.ship(*who)?;
                target.map_or(Ok(()), |t| self.ship(t))
            }
            Cond::EvToken(t) => self.tokens(t, d),
            Cond::CanPay(v) => {
                if self.passive
                    && v.iter().any(|cost| {
                        matches!(
                            cost,
                            Cost::Token(..) | Cost::TokenOf(..) | Cost::LockOn(_) | Cost::Force(_)
                        )
                    })
                {
                    return bad(
                        "reguła bierna nie może sprawdzać kosztu wydania żetonu ani Mocy przez CanPay",
                    );
                }
                check_list(v, "CanPay")?;
                v.iter().try_for_each(|x| self.cost(x, d))
            }
            Cond::NumCmp(a, _, b) => {
                self.num(a, d)?;
                self.num(b, d)
            }
            Cond::EquippedSide(s, key, _) | Cond::ShipType(s, key) | Cond::HasCondition(s, key) => {
                if !valid_key(key) {
                    return bad(format!("zły klucz {key:?}"));
                }
                self.ship(*s)
            }
            Cond::HasCard(c) => self.card(c),
            Cond::Equipped(s, name)
            | Cond::CardName(s, name)
            | Cond::HasShipAbility(s, name)
            | Cond::HasUpgrade(s, name) => {
                check_label(name, "nazwa")?;
                self.ship(*s)
            }
            Cond::HasLock { who, on } => {
                self.ship(*who)?;
                self.ship(*on)
            }
            Cond::WouldRecover(s) | Cond::NonRecurringForce(s) => {
                if self.passive {
                    return bad("reguła bierna nie może sprawdzać odnowienia zasobu");
                }
                self.ship(*s)
            }
            Cond::HasEngaged(s)
            | Cond::HasRedOrOrange(s)
            | Cond::Droid(s)
            | Cond::ExecutedManeuver(s)
            | Cond::ObstructsAttack(s)
            | Cond::Marked(s)
            | Cond::PerformActionStep(s)
            | Cond::DefendedThisRound(s)
            | Cond::Limited(s) => self.ship(*s),
            Cond::PurpleAction(_) | Cond::WhiteAction(_) if self.passive => {
                bad("cykliczne sprawdzanie paska akcji")
            }
            Cond::PilotDamageDealt
            | Cond::AttackFlagged(_)
            | Cond::ActedStressed
            | Cond::AttemptedAction
            | Cond::ReplacingAction
            | Cond::PurpleAction(_)
            | Cond::WhiteAction(_)
            | Cond::BonusFromThisCard
            | Cond::WeaponChargeSpent
            | Cond::GrantedKind(_)
            | Cond::GrantedAction
            | Cond::GrantedOffBar
            | Cond::PartialManeuver
            | Cond::FriendlyBomb
            | Cond::CanRepairAgain
            | Cond::HasDamageAction
            | Cond::NoDeviceThisRound
            | Cond::ObstructedByExplosive
            | Cond::ChosenDevice
            | Cond::ChosenObstacle
            | Cond::CoordinatedTeam
            | Cond::DeviceRoll
            | Cond::DroppedBomb => Ok(()),
            Cond::BeforeTurn(r, Window::BeforeActivate | Window::BeforeEngage) if !self.passive => {
                self.ship(*r)
            }
            Cond::BeforeTurn(..) => {
                bad("BeforeTurn wymaga okna aktywacji lub walki poza regułą bierną")
            }
            Cond::Lockable(a, b) if !self.passive => {
                self.ship(*a)?;
                self.ship(*b)
            }
            Cond::Lockable(..) => bad("cykliczny pomiar namierzenia"),
            Cond::CanReroll(_) if !self.passive => Ok(()),
            Cond::CanReroll(_) => bad("CanReroll poza regułą bierną"),
        }
    }

    fn num(&self, n: &Num, d: usize) -> Check {
        Self::expr_depth(d)?;
        let d = d + 1;
        match n {
            Num::Rerollable if self.passive => bad("reguła bierna nie może sprawdzać przerzutów"),
            Num::Rerollable => Ok(()),
            Num::EngagementStep if self.passive => {
                bad("reguła bierna nie może sprawdzać bieżącej inicjatywy kroku walki")
            }
            Num::EngagementStep => Ok(()),
            Num::N(_)
            | Num::RolledCount
            | Num::Chosen
            | Num::Rolled(_)
            | Num::AttackDice
            | Num::DefenseDice
            | Num::DiceCount
            | Num::EvCount
            | Num::AttackResults(_)
            | Num::DieCount(_)
            | Num::AttackRange
            | Num::RemainingHits
            | Num::RemainingCrits
            | Num::RemainingEvades => Ok(()),
            Num::Count(s) => self.set(s, d, false),
            Num::Tokens(s, t) => {
                self.ship(*s)?;
                self.tokens(t, d)
            }
            Num::Counter(s, r) => {
                self.ship(*s)?;
                self.res(r)
            }
            Num::Add(a, b) | Num::Min(a, b) | Num::Max(a, b) => {
                self.num(a, d)?;
                self.num(b, d)
            }
            Num::Initiative(_) if matches!(self.hook, Some(Hook::Initiative)) => {
                bad("cykliczna inicjatywa")
            }
            Num::Initiative(s)
            | Num::RevealedSpeed(s)
            | Num::Agility(s)
            | Num::FriendlyBombs(s)
            | Num::FriendlyDevicesInArc(s)
            | Num::FriendlyLocks(s)
            | Num::DamageCards(s)
            | Num::HullRemaining(s) => self.ship(*s),
        }
    }

    fn cost(&self, c: &Cost, d: usize) -> Check {
        Self::expr_depth(d)?;
        match c {
            Cost::ChargePerTarget
            | Cost::ForcePerTarget
            | Cost::Charge(_)
            | Cost::Force(_)
            | Cost::Shield(_)
            | Cost::DieResult(..) => Ok(()),
            Cost::ChargeOf(card, _) => self.card(card),
            Cost::Token(t, _) | Cost::CardToken(t, _) => self.tokens(t, d + 1),
            Cost::TokenOf(s, t, _) => {
                self.ship(*s)?;
                self.tokens(t, d + 1)
            }
            Cost::LockOn(s) => self.ship(*s),
        }
    }

    fn hook(&self, h: &Hook) -> Check {
        if let Hook::DialColor {
            speed: Some((lo, hi)),
            ..
        } = h
            && (lo > hi || *hi > 5)
        {
            return bad("DialColor: zła prędkość");
        }
        Ok(())
    }

    fn subject(&self, s: &Subject, d: usize) -> Check {
        let (set, side) = match s {
            Subject::This => return Ok(()),
            Subject::Friendly(set) => (set, Side::Friendly),
            Subject::Enemy(set) => (set, Side::Enemy),
            Subject::Any(set) => (set, Side::Any),
        };
        if set.side != Side::Any && set.side != side {
            return bad("Subject: strona zbioru inna niż strona wariantu");
        }
        self.set(set, d, false)
    }

    fn when(&self, w: &When, d: usize) -> Check {
        match w {
            When::Window(Window::AtInitiative(i)) if *i > MAX_INITIATIVE => {
                bad(format!("AtInitiative({i}) poza 0..={MAX_INITIATIVE}"))
            }
            When::Event(_, s) => self.subject(s, d),
            _ => Ok(()),
        }
    }

    fn opts(&self, v: &[Opt], depth: usize) -> Check {
        if v.is_empty() {
            return bad("wybór bez opcji");
        }
        check_list(v, "opcje")?;
        for o in v {
            check_label(&o.label, "opcja")?;
            check_list(&o.cost, "koszt opcji")?;
            o.cost.iter().try_for_each(|c| self.cost(c, 1))?;
            self.steps(&o.steps, depth + 1)?;
        }
        Ok(())
    }

    /// Lista kroków na głębokości `depth` (lista główna = 1).
    fn steps(&self, v: &[Step], depth: usize) -> Check {
        if depth > MAX_DEPTH {
            return bad(format!("kroki zagnieżdżone głębiej niż {MAX_DEPTH}"));
        }
        if v.len() > MAX_LIST {
            return bad(format!("lista {} kroków (najwyżej {MAX_LIST})", v.len()));
        }
        v.iter().try_for_each(|s| self.step(s, depth))
    }

    fn step(&self, s: &Step, depth: usize) -> Check {
        match s {
            Step::RotateShip(s, -1 | 1 | 2) | Step::SetTurret(s, _) => self.ship(*s),
            Step::RotateShip(..) => bad("nieprawidłowy obrót statku"),
            Step::FaceTurret(s, target) => {
                self.ship(*s)?;
                self.ship(*target)
            }
            Step::Gain(w, _, n)
            | Step::Expose { who: w, n }
            | Step::RepairMany { who: w, n, .. } => {
                self.ship(*w)?;
                self.num(n, 1)
            }
            Step::Remove(w, t, n) => {
                self.ship(*w)?;
                self.tokens(t, 1)?;
                self.num(n, 1)
            }
            Step::Transfer { from, to, sel, n } => {
                self.ship(*from)?;
                self.ship(*to)?;
                self.tokens(sel, 1)?;
                self.num(n, 1)
            }
            Step::Recover(w, r, n) | Step::Lose(w, r, n) => {
                self.ship(*w)?;
                self.res(r)?;
                self.num(n, 1)
            }
            Step::Lock(op) => match op {
                LockOp::BreakAll { who } | LockOp::BreakAssigned { who } => self.ship(*who),
                LockOp::Acquire { who, on } | LockOp::Break { who, on } => {
                    self.ship(*who)?;
                    self.ship(*on)
                }
                LockOp::MoveAll { on, to, .. } => {
                    self.ship(*on)?;
                    self.ship(*to)
                }
            },
            Step::Perform { who, target, .. } => {
                self.ship(*who)?;
                target.map_or(Ok(()), |t| self.ship(t))
            }
            Step::GrantAction {
                who,
                filter,
                gain_on_attempt,
                ..
            } => {
                self.ship(*who)?;
                if gain_on_attempt.is_some()
                    && (*gain_on_attempt == Some(TokenType::Lock)
                        || !matches!(filter, ActionFilter::Kinds(kinds) if !kinds.iter().any(|k| matches!(k, ActionKind::Card { .. }))))
                {
                    return bad(
                        "koszt żetonu wymaga wskazania rodzajów akcji i żetonu innego niż namierzenie",
                    );
                }
                match filter {
                    ActionFilter::Any
                    | ActionFilter::White
                    | ActionFilter::WhiteOnBar
                    | ActionFilter::DamageCards
                    | ActionFilter::GroupCoordinate
                    | ActionFilter::TurnBoost
                    | ActionFilter::BoostAlong(_)
                    | ActionFilter::LongReposition(ActionKind::Boost | ActionKind::BarrelRoll)
                    | ActionFilter::EvAction => Ok(()),
                    ActionFilter::LongReposition(_) => bad("ruch musi być dopalaczem albo beczką"),
                    ActionFilter::OnBarOf(s) | ActionFilter::LockObject(s) => self.ship(*s),
                    ActionFilter::Kinds(k) if k.is_empty() => bad("GrantAction: pusta lista"),
                    ActionFilter::Kinds(k) => check_list(k, "GrantAction"),
                }
            }
            Step::BonusAttack {
                who,
                weapon,
                target,
                arc,
                ..
            } => {
                self.ship(*who)?;
                self.weapon(weapon)?;
                target.map_or(Ok(()), |t| self.ship(t))?;
                arc.as_ref().map_or(Ok(()), |a| self.arc(a, 1))
            }
            Step::Damage { who, hits, crits } => {
                self.ship(*who)?;
                self.num(hits, 1)?;
                self.num(crits, 1)
            }
            Step::UnshieldedHits(who, n) => {
                self.ship(*who)?;
                self.num(n, 1)
            }
            Step::Repair { who, .. } | Step::SufferToCancel(who) | Step::DealFacedown(who) => {
                self.ship(*who)
            }
            Step::Drop { kind, .. } | Step::Launch { kind, .. }
                if kind.obstacle().is_some()
                    || kind.is_remote()
                    || *kind == crate::geometry::device::DeviceKind::ClusterMineSide =>
            {
                bad("zrzut urządzenia wymaga bomby albo kompletnej miny")
            }
            Step::LaunchBomb(speed) | Step::Drop { speed, .. } | Step::Launch { speed, .. } => {
                if depth != 1 {
                    return bad("zrzut lub wystrzelenie poza listą główną bez kontroli kosztu");
                }
                if (1..=5).contains(speed) {
                    Ok(())
                } else {
                    bad("prędkość szablonu urządzenia poza zakresem 1–5")
                }
            }
            Step::LaunchSwarm(_) if depth != 1 => bad("wystrzelenie roju poza listą główną"),
            Step::LaunchSwarm(_) | Step::AlignSwarm(_) => Ok(()),
            Step::PinpointTractorArray if depth != 1 => {
                bad("Pinpoint Tractor Array poza listą główną")
            }
            Step::Reposition(ActionKind::BarrelRoll | ActionKind::Boost | ActionKind::Cloak)
            | Step::StraightBoost
            | Step::PinpointTractorArray
            | Step::StashIllicit
            | Step::RevealIllicit
            | Step::StoreCard
            | Step::ExchangeIllicits
            | Step::MirrorDial => Ok(()),
            Step::InspectDamage(who)
            | Step::ChooseDamage(who)
            | Step::Destroy(who)
            | Step::ChangeDial(who, ..)
            | Step::ChangeSpeed(who)
            | Step::AdjacentSpeed(who)
            | Step::FasterBasic(who)
            | Step::AssignUpgrade(who)
            | Step::EquipSwitch(who)
            | Step::InspectDial(who)
            | Step::GuessDial(who)
            | Step::ResetOnMatch(who)
            | Step::Navigate(who) => self.ship(*who),
            Step::AdjustFuses(_)
            | Step::DurgeRepair
            | Step::DiscardAllDamage
            | Step::WithdrawPlayerEdge
            | Step::WithdrawAtEdge
            | Step::ClaimMissionPoint
            | Step::ShowDial => Ok(()),
            Step::Reposition(_) => {
                bad("Reposition: dozwolona jest beczka, dopalacz lub wyjście z maskowania")
            }
            Step::DropCommando { .. } if depth == 1 => Ok(()),
            Step::DropCommando { .. } => bad("zrzut oddziału poza listą główną"),
            Step::DamageRemote(n) => self.num(n, 1),
            Step::DeployProbe(p)
                if depth == 1
                    && p.valid()
                    && p.template.speed == 3
                    && !matches!(p.guides, crate::geometry::device::Guides::Side(_)) =>
            {
                Ok(())
            }
            Step::DeployProbe(_) => bad("DRK-1 wymaga szablonu 3 z przodu albo z tyłu"),
            Step::SelectStartingDamage
            | Step::RepairAgain
            | Step::RepairOwnDamage
            | Step::DropEquipment(_)
            | Step::PlaceProbe
            | Step::RemoveDevice
            | Step::RelocateTeam
            | Step::RepeatDeviceDie
            | Step::PreventDetonation
            | Step::FinishActivation
            | Step::FuseDevice => Ok(()),
            Step::PlaceObstacle { kind, bank } => {
                use crate::geometry::device::DeviceKind::*;
                if depth == 1
                    && (*kind == ElectroChaff
                        || matches!(kind, LooseCargo | SpareParts) && bank.is_none())
                {
                    Ok(())
                } else {
                    bad("nieprawidłowa przeszkoda z karty")
                }
            }
            Step::AdjustDevice { .. } if depth == 1 => Ok(()),
            Step::AdjustDevice { .. } => bad("zmiana szablonu wymaga osobnego kliknięcia"),
            Step::If(c, a, b) => {
                self.cond(c, 1)?;
                self.steps(a, depth + 1)?;
                self.steps(b, depth + 1)
            }
            Step::ForEach(set, v) => {
                if let SetRef::Where(set) = set {
                    self.set(set, 1, false)?;
                }
                self.steps(v, depth + 1)
            }
            Step::RotateTurret(who) => self.ship(*who),
            Step::Choose(o) | Step::OpponentChooses(o) => self.opts(o, depth),
            Step::ChooseBy(w, o) => {
                self.ship(*w)?;
                self.opts(o, depth)
            }
            Step::May(label, v) => {
                check_label(label, "May")?;
                self.steps(v, depth + 1)
            }
            Step::PreventRecovery(s) => self.ship(*s),
            Step::ChooseUpTo(t, n) => {
                self.set(t, 1, true)?;
                self.num(n, 1)
            }
            Step::CoordinateGroup(_) | Step::FinishReview(_) | Step::SkipManeuver => Ok(()),
            Step::ReviewMotion | Step::CheckRedDifficulty => bad("wewnętrzny krok ruchu"),
            Step::ChooseShips(t) | Step::OpponentChoosesShips(t) => self.set(t, 1, true),
            Step::ChooseNumber(n) => self.num(n, 1),
            Step::ChooseCard(c) | Step::Flip(c) => self.card(c),
            Step::Roll { count, .. } => self.num(count, 1),
            Step::RollBy { who, count, .. } => {
                self.ship(*who)?;
                self.num(count, 1)
            }
            Step::RerollRequired { min, max } if *min == 0 || min > max || *max > 127 => {
                bad("zły zakres obowiązkowego przerzutu")
            }
            Step::AcceptHit(DieFace::Hit | DieFace::Crit) => Ok(()),
            Step::AcceptHit(_) => bad("AcceptHit wymaga Hit albo Crit"),
            Step::RerollMatching(_, 0) => bad("przerzut wymaga przynajmniej jednej kości"),
            Step::RemoveRedOrOrange(s) | Step::RemoveRed(s) => self.ship(*s),
            Step::SharedToken(TokenType::Focus, DieFace::Focus)
            | Step::SharedToken(TokenType::Evade, DieFace::Blank | DieFace::Focus) => Ok(()),
            Step::SharedToken(..) => bad("nieprawidłowy żeton lub wynik modyfikacji"),
            Step::RememberMatchedAction
            | Step::MatchAgilityToManeuver
            | Step::ResolveNamedResult
            | Step::RerollMatching(..)
            | Step::RollAgain
            | Step::RepeatAbilityRoll(_) => Ok(()),
            Step::RerollRequired { .. } | Step::RerollChosen | Step::AddAttackDieUpTo(_) => Ok(()),
            Step::DestroyedStraight if depth == 1 => Ok(()),
            Step::DestroyedStraight => bad("DestroyedStraight wymaga kroku głównego"),
            Step::DiceReroll { max, faces } => {
                check_list(faces, "DiceReroll")?;
                self.num(max, 1)
            }
            Step::DiceChange { count: n, .. }
            | Step::DiceCancel { count: n, .. }
            | Step::AttackDiceMod(n)
            | Step::DefenseDiceMod(n) => self.num(n, 1),
            Step::DiceChangeFirst { .. }
            | Step::DiceChangeAny(_)
            | Step::DiceAdd(_)
            | Step::AttackFlag(_)
            | Step::Special(_) => Ok(()),
            Step::CardToken(_, t, n) => {
                self.tokens(t, 1)?;
                self.num(n, 1)
            }
            Step::Condition(_, xws, w) => {
                if !valid_key(xws) {
                    return bad(format!("Condition: zły klucz {xws:?}"));
                }
                self.ship(*w)
            }
            Step::Timed { hook, who, per, .. } => {
                self.hook(hook)?;
                self.ship(*who)?;
                per.as_ref().map_or(Ok(()), |n| self.num(n, 1))
            }
            Step::Later { at, steps } => {
                if matches!(at, When::Action(_)) {
                    return bad("Later: chwila Action nie jest chwilą");
                }
                self.when(at, 1)?;
                self.steps(steps, depth + 1)
            }
            Step::ReplaceEvent { redirect } => redirect.map_or(Ok(()), |t| self.ship(t)),
        }
    }
}

/// Liczba kroków `ChooseShips` w liście (na dowolnej głębokości), czyli dodatkowych celów.
fn chosen_ships(v: &[Step]) -> usize {
    v.iter()
        .map(|s| match s {
            Step::ChooseUpTo(..) | Step::ChooseShips(_) | Step::OpponentChoosesShips(_) => 1,
            Step::If(_, a, b) => chosen_ships(a) + chosen_ships(b),
            Step::ForEach(_, v) | Step::May(_, v) | Step::Later { steps: v, .. } => chosen_ships(v),
            Step::Choose(o) | Step::OpponentChooses(o) | Step::ChooseBy(_, o) => {
                o.iter().map(|o| chosen_ships(&o.steps)).sum()
            }
            _ => 0,
        })
        .sum()
}

impl AbilitySpec {
    pub fn check(&self) -> Check {
        check_label(&self.label, "zdolność")?;
        if self.targets.len() > MAX_TARGETS {
            return bad(format!(
                "{}: {} celów (najwyżej {MAX_TARGETS})",
                self.label,
                self.targets.len()
            ));
        }
        let wrap = |e: InvalidProgram| InvalidProgram(format!("{}: {}", self.label, e.0));
        let ctx = Ctx {
            targets: self.targets.len() + chosen_ships(&self.steps),
            passive: false,
            hook: None,
        };
        ctx.when(&self.when, 1).map_err(wrap)?;
        ctx.cond(&self.cond, 1).map_err(wrap)?;
        // Cel `i` może się odwoływać tylko do celów wcześniejszych.
        for (i, t) in self.targets.iter().enumerate() {
            Ctx {
                targets: i,
                passive: false,
                hook: None,
            }
            .set(t, 1, true)
            .map_err(wrap)?;
        }
        check_list(&self.cost, "koszt").map_err(wrap)?;
        self.cost
            .iter()
            .try_for_each(|c| ctx.cost(c, 1))
            .map_err(wrap)?;
        if self.steps.contains(&Step::DestroyedStraight)
            && (self.when != When::Event(Ev::ShipDestroyed, Subject::This)
                || self.mode != Mode::Must)
        {
            return bad("DestroyedStraight wymaga obowiązkowego skutku zniszczenia nosiciela");
        }
        if self.steps.contains(&Step::PinpointTractorArray)
            && (self.steps.len() != 1
                || self.mode != Mode::May
                || !self.cost.is_empty()
                || !self.targets.is_empty()
                || self.when != When::Event(Ev::ManeuverExecuted, Subject::This))
        {
            return bad("Pinpoint Tractor Array wymaga samodzielnej opcji po manewrze");
        }
        // Wystawienie wielu żetonów za jednym razem jest wyjątkiem
        // dla zestawu min (jeden Drop) i pary detonatorów (dwa szablony).
        if self
            .steps
            .iter()
            .any(|s| matches!(s, Step::AdjustDevice { .. }))
            && (self.steps.len() != 1
                || self.mode != Mode::May
                || !self.cost.is_empty()
                || !self.targets.is_empty()
                || !matches!(
                    self.when,
                    When::Phase(Phase::System, PhaseAt::During) | When::Window(Window::BeforeDrop)
                )
                || self.limit != Limit::Unlimited)
        {
            return bad("zmiana szablonu wymaga samodzielnej opcji przed zrzutem");
        }
        let devices = self
            .steps
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    Step::Drop { .. }
                        | Step::Launch { .. }
                        | Step::LaunchBomb(_)
                        | Step::PlaceObstacle { .. }
                )
            })
            .collect::<Vec<_>>();
        if devices.len() > 1
            && !matches!(devices.as_slice(), [
            Step::Drop { kind:crate::geometry::device::DeviceKind::ThermalDetonator, speed:a },
            Step::Drop { kind:crate::geometry::device::DeviceKind::ThermalDetonator, speed:b }
        ] if a != b)
        {
            return bad("kilka wystawień wymaga dwóch różnych szablonów detonatorów");
        }
        ctx.steps(&self.steps, 1).map_err(wrap)
    }
}

impl CardProgram {
    /// Czy program jest pusty (karta bez automatu).
    pub fn is_empty(&self) -> bool {
        self.abilities.is_empty() && self.passives.is_empty()
    }

    /// Limity i poprawność pól (P-D14 pkt 4): sprawdzane przy imporcie eskadry, w
    /// `ShipCard::check` i przy budowie paczki.
    pub fn check(&self) -> Check {
        if self.abilities.len() > MAX_ABILITIES {
            return bad(format!(
                "{} zdolności (najwyżej {MAX_ABILITIES})",
                self.abilities.len()
            ));
        }
        if self.passives.len() > MAX_PASSIVES {
            return bad(format!(
                "{} reguł biernych (najwyżej {MAX_PASSIVES})",
                self.passives.len()
            ));
        }
        self.abilities.iter().try_for_each(AbilitySpec::check)?;
        for p in &self.passives {
            // Przy ustalaniu zasięgu ulepszenia sprawdzamy tę regułę.
            // Jej własny zasięg lub warunek nie może wywołać jej ponownie.
            if p.hook == Hook::CloseAlliesForUpgrades
                && (p.on != Subject::This || p.cond != Cond::True || p.per.is_some())
            {
                return bad("reguła zasięgu ulepszeń musi być bezwarunkowa i własna");
            }
            let ctx = Ctx {
                targets: 0,
                passive: true,
                hook: Some(&p.hook),
            };
            ctx.hook(&p.hook)?;
            ctx.cond(&p.cond, 1)?;
            ctx.subject(&p.on, 1)?;
            if let Some(n) = &p.per {
                ctx.num(n, 1)?;
            }
        }
        Ok(())
    }
}

/// Karta dodatkowa eskadry (stan, urządzenie, zdalny), do której odwołują się karty eskadry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraCard {
    pub xws: String,
    pub name: String,
    pub kind: ExtraKind,
    #[serde(default)]
    pub program: CardProgram,
}

#[cfg(test)]
#[path = "ability_tests.rs"]
mod tests;
