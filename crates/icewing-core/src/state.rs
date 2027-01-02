//! Stan gry: gracze, statki, faza, runda, wynik, tarcze i rzuty (protokoły z [`crate::fair`]).
//!
//! Stan zmienia się wyłącznie przez [`crate::reducer::apply`]; pola są publiczne do odczytu.
//! W typach serializowanych nie ma `HashMap`, liczb zmiennoprzecinkowych ani `usize`, więc
//! `postcard` daje u obu graczy te same bajty, a [`state_hash`] ten sam skrót.
//!
//! Zgodność formatu: nowe warianty enumów dopisywać tylko na końcu (postcard koduje numer
//! wariantu), a każda zmiana pól to nowy numer [`crate::save::SAVE_FORMAT`].

use core::fmt;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::ability::{ArcSel, AttackFlag};
use crate::action::{MAX_CHAT_LEN, MAX_DICE, MAX_NAME_LEN, MAX_UNDO, MAX_UNDO_OPS, POSE_LIMIT};
use crate::geometry::{BaseSize, FULL_TURN, Maneuver, ObjectId, Pose};
use crate::rules::ability::AbilityRuntime;
use crate::rules::{TurretFacing, Weapon};
use crate::signal::CardSlot;
use crate::squad::{MAX_SQUAD_SHIPS, ShipCard, SquadInfo};

/// Skrót blake3 (32 bajty).
pub type Digest = [u8; 32];

/// Gracz: 0 = host (sekwencer), 1 = gość.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum PlayerId {
    Host = 0,
    Guest = 1,
}

impl PlayerId {
    pub const ALL: [PlayerId; 2] = [PlayerId::Host, PlayerId::Guest];

    /// Numer gracza (0 albo 1).
    pub const fn index(self) -> u8 {
        self as u8
    }

    pub const fn from_index(i: u8) -> Option<Self> {
        match i {
            0 => Some(PlayerId::Host),
            1 => Some(PlayerId::Guest),
            _ => None,
        }
    }

    pub const fn opponent(self) -> Self {
        match self {
            PlayerId::Host => PlayerId::Guest,
            PlayerId::Guest => PlayerId::Host,
        }
    }
}

/// Identyfikator partii (losowany poza rdzeniem przy tworzeniu gry; wchodzi do kluczy rzutów).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
pub struct GameId(pub [u8; 16]);

/// Faza rundy X-Wing 2.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Phase {
    Setup,
    Planning,
    System,
    Activation,
    Engagement,
    End,
}

/// Licznik statku ustawiany akcją `SetCounter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Counter {
    Hull,
    Shields,
    Charges,
    Force,
    /// Ładunki ulepszenia o tym indeksie w `ShipCard::upgrades`.
    UpgradeCharges(u8),
}

/// Żeton na statku (`AddToken`/`RemoveToken` zmieniają liczbę o 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Token {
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
    /// Namierzenie celu `target` przez statek, który trzyma żeton.
    Lock {
        target: ObjectId,
    },
}

/// Rodzaj akcji statku dla zasady "ta sama akcja najwyżej raz na rundę" (RR ACTIONS, ACT-1;
/// krok 12a): namierzenia na różne cele i obie strony wzmocnienia to ta sama akcja.
/// Nowe warianty tylko na końcu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ActionKind {
    Focus,
    Evade,
    Calculate,
    Lock,
    Jam,
    Reinforce,
    Cloak,
    Reload,
    Coordinate,
    /// Zdolność karty z nagłówkiem "Action:" (krok P.13.1, P-D14 pkt 4): karta i indeks
    /// zdolności; dwie różne zdolności to dwie różne akcje (ACT-1).
    Card {
        card: CardSlot,
        ability: u8,
    },
    BarrelRoll,
    Boost,
    Slam,
    Scramble,
    Transmit,
    Tow,
    RotateArc,
}

/// Statek na macie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ship {
    pub owner: PlayerId,
    /// Etykieta: nazwa statku testowego albo pilota z eskadry (z numerem kopii pilota).
    pub name: String,
    pub size: BaseSize,
    pub pose: Pose,
    /// Liczniki; brak klucza = 0 (zero nie jest przechowywane, żeby stan był kanoniczny).
    pub counters: BTreeMap<Counter, u16>,
    /// Żetony i ich liczba; brak klucza = 0.
    pub tokens: BTreeMap<Token, u16>,
    /// Karty statku z eskadry (`SpawnSquad`); `None` dla statków testowych.
    pub card: Option<ShipCard>,
    /// Indeksy ulepszeń dwustronnych obróconych na stronę B (`FlipCard`).
    pub flipped: BTreeSet<u8>,
    /// Znacznik bieżącej rundy: statek się aktywował (manewr albo `Pass` w fazie aktywacji).
    pub activated: bool,
    /// Znacznik bieżącej rundy: statek zaatakował albo spasował w fazie walki.
    pub engaged: bool,
    /// Kierunek wskaźnika wieżyczki (`RotateTurret`, etap 11); statek bez wieżyczki ma `Front`.
    pub turret: TurretFacing,
    /// Akcje wykonane w bieżącej rundzie (`PerformAction`, ACT-1; krok 12a); zerowane na
    /// końcu rundy razem z `activated` i `engaged`.
    pub actions: BTreeSet<ActionKind>,
    /// Znacznik bieżącej rundy: statek wykonał manewr jonowy (ION-4, ION-5; krok 12a).
    pub ion_maneuver: bool,
    /// Karty uszkodzeń statku w kolejności rozdania (krok 12b.1; najwyżej
    /// [`MAX_DAMAGE_CARDS`]). Zmienia je wyłącznie `rules\damage.rs`.
    #[serde(default)]
    pub damage: Vec<DamageCard>,
    /// Stan kart statku poza licznikami (krok P.13.1, P-D14): żetony leżące na karcie. Brak
    /// klucza = karta bez stanu. Zmienia go silnik zdolności (`rules/ability`).
    #[serde(default)]
    pub card_state: BTreeMap<CardSlot, CardState>,
    /// Karty stanu przypisane statkowi (krok P.13.2): klucz `xws` i gracz, z którego kart
    /// dodatkowych (`PlayerState::extras`) pochodzi program.
    #[serde(default)]
    pub conditions: Vec<ShipCondition>,
    /// Ataki statku w bieżącej rundzie (krok P.13.3, P-D14 pkt 13: `Cond::AttackedThisRound`,
    /// `BonusAttack::fresh`, jeden atak dodatkowy na rundę); zerowane na końcu rundy.
    #[serde(default)]
    pub attacks_round: Vec<AttackRecord>,
}

/// Atak statku w bieżącej rundzie (krok P.13.3): cel, broń, łuk broni z deklaracji i czy to
/// atak dodatkowy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttackRecord {
    pub target: ObjectId,
    pub weapon: Weapon,
    pub arc: Option<ArcSel>,
    pub bonus: bool,
    /// Kierunek zastrzeżony przy tym ataku, niezależnie od późniejszych obrotów.
    pub exhausted_turret: Option<TurretFacing>,
}

/// Najwięcej zapisanych ataków statku w rundzie.
pub const MAX_ATTACKS_ROUND: usize = 16;

/// Karta stanu na statku (P-D14 pkt 1, krok P.13.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipCondition {
    /// Stały identyfikator przypisania (`CardSlot::Condition`); nadaje go
    /// `AbilityRuntime::next_condition`.
    pub id: u32,
    /// Klucz karty; pusty, dopóki karta leży zakryta (`secret`).
    pub xws: String,
    pub from: PlayerId,
    /// Karta przypisana zakryta (krok P.13.5, Zam Wesell): commit tożsamości
    /// (`rules::cards::secret_commit`); `None` = karta odkryta.
    #[serde(default)]
    pub secret: Option<Digest>,
    /// Odkryta karta uszkodzenia pilota zarezerwowana na karcie stanu.
    #[serde(default)]
    pub pilot_damage: Option<DamageKind>,
    /// Punkty odebrane przeciwnikowi, pozostające na karcie także po przeniesieniu.
    pub mission_points: u16,
}

/// Najwięcej kart stanu na jednym statku.
pub const MAX_CONDITIONS: usize = 8;

/// Stan jednej karty statku (krok P.13.1; żetony na karcie dokłada P.13.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardState {
    /// Bezpieczniki karty (IG-11), osobno od żetonów statku.
    pub fuses: u8,
    /// Żetony leżące na karcie; brak klucza = 0.
    pub tokens: BTreeMap<Token, u16>,
}

impl Ship {
    /// Inicjatywa z karty pilota; statek testowy bez karty ma 0.
    pub fn initiative(&self) -> u8 {
        self.card.as_ref().map_or(0, |c| c.initiative)
    }

    pub fn counter(&self, c: Counter) -> u16 {
        self.counters.get(&c).copied().unwrap_or(0)
    }

    pub fn token_count(&self, t: Token) -> u16 {
        self.tokens.get(&t).copied().unwrap_or(0)
    }
}

/// Najwięcej kart uszkodzeń na jednym statku (karty ponad limit nie są rozdawane).
pub const MAX_DAMAGE_CARDS: usize = 64;

/// Rodzaj karty uszkodzeń (talia 2.5, 14 rodzajów; krok 12b.1). Kolejność jak w
/// `pack\data\damage_deck.json` (zgodność tytułów i liczb pilnuje test w `icewing-data`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DamageKind {
    PanickedPilot,
    BlindedPilot,
    WoundedPilot,
    StunnedPilot,
    ConsoleFire,
    DamagedEngine,
    WeaponsFailure,
    HullBreach,
    StructuralDamage,
    DamagedSensorArray,
    LooseStabilizer,
    DisabledPowerRegulator,
    FuelLeak,
    DirectHit,
}

impl DamageKind {
    pub const fn is_pilot(self) -> bool {
        matches!(
            self,
            Self::PanickedPilot | Self::BlindedPilot | Self::WoundedPilot | Self::StunnedPilot
        )
    }

    /// Wszystkie rodzaje w kolejności talii.
    pub const ALL: [DamageKind; 14] = [
        DamageKind::PanickedPilot,
        DamageKind::BlindedPilot,
        DamageKind::WoundedPilot,
        DamageKind::StunnedPilot,
        DamageKind::ConsoleFire,
        DamageKind::DamagedEngine,
        DamageKind::WeaponsFailure,
        DamageKind::HullBreach,
        DamageKind::StructuralDamage,
        DamageKind::DamagedSensorArray,
        DamageKind::LooseStabilizer,
        DamageKind::DisabledPowerRegulator,
        DamageKind::FuelLeak,
        DamageKind::DirectHit,
    ];

    /// Liczba kart tego rodzaju w talii jednego gracza (razem 33; DMG-6).
    pub const fn copies(self) -> u8 {
        match self {
            DamageKind::FuelLeak => 4,
            DamageKind::DirectHit => 5,
            _ => 2,
        }
    }

    /// Tytuł karty (jak `title` w `damage_deck.json`).
    pub const fn title(self) -> &'static str {
        match self {
            DamageKind::PanickedPilot => "Panicked Pilot",
            DamageKind::BlindedPilot => "Blinded Pilot",
            DamageKind::WoundedPilot => "Wounded Pilot",
            DamageKind::StunnedPilot => "Stunned Pilot",
            DamageKind::ConsoleFire => "Console Fire",
            DamageKind::DamagedEngine => "Damaged Engine",
            DamageKind::WeaponsFailure => "Weapons Failure",
            DamageKind::HullBreach => "Hull Breach",
            DamageKind::StructuralDamage => "Structural Damage",
            DamageKind::DamagedSensorArray => "Damaged Sensor Array",
            DamageKind::LooseStabilizer => "Loose Stabilizer",
            DamageKind::DisabledPowerRegulator => "Disabled Power Regulator",
            DamageKind::FuelLeak => "Fuel Leak",
            DamageKind::DirectHit => "Direct Hit!",
        }
    }

    /// Pozycja w [`DamageKind::ALL`] (indeks w tablicy puli `rules::damage_pool`).
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// Karta uszkodzeń na statku. Tożsamość jest leniwa (PLAN.md 12b, R8): karta zakryta za
/// zwykłe trafienie nie ma tożsamości (`None`), dopóki ktoś jej nie odkryje; karta odkryta
/// zawsze ją ma. Karta zakryta z tożsamością to karta naprawiona albo zakryta przez własny
/// skutek (Direct Hit!, Panicked Pilot).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DamageCard {
    pub kind: Option<DamageKind>,
    pub faceup: bool,
}

/// Lista kart spójna: najwyżej [`MAX_DAMAGE_CARDS`], karta odkryta ma tożsamość.
fn damage_cards_ok(cards: &[DamageCard]) -> bool {
    cards.len() <= MAX_DAMAGE_CARDS && cards.iter().all(|c| !c.faceup || c.kind.is_some())
}

/// Stan jednego gracza.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PlayerState {
    /// Punkty zdobyte w partii.
    pub score: u16,
    /// Eskadra wystawiona akcją `SpawnSquad` (najwyżej jedna na gracza).
    pub squad: Option<SquadInfo>,
    /// Stos cofania akcji tego gracza (`Action::Undo`): najnowszy wpis na końcu, najwyżej
    /// [`crate::action::MAX_UNDO`] wpisów (najstarsze odpadają).
    pub undo: Vec<UndoEntry>,
    /// Karty dodatkowe eskadry (stany, urządzenia, zdalne; `Squad::extras`, krok P.13.2).
    #[serde(default)]
    pub extras: Vec<crate::ability::ExtraCard>,
}

/// Wpis stosu cofania: akcja z wpisu logu `seq` i lista odwróceń jej skutków.
///
/// `ops[0]` to skutek główny akcji (od niego zależy, czy wpis jest aktualny); dalsze pozycje
/// to skutki uboczne liczone przez reducer (znaczniki rundy, tarcze zdjęte przy nowej rundzie,
/// pierwszy gracz). `Undo` odwraca listę od końca. Najwyżej [`crate::action::MAX_UNDO_OPS`]
/// pozycji.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoEntry {
    /// Numer wpisu logu cofanej akcji.
    pub seq: u64,
    pub ops: Vec<UndoOp>,
}

/// Odwrócenie jednego skutku akcji (reguły w [`crate::reducer`], tabela w PLAN.md, kroki
/// 10b.1 i 10c.1).
///
/// Nowe warianty tylko na końcu (postcard koduje numer wariantu).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UndoOp {
    /// `SetPose`, `ExecuteManeuver`, `ExecuteActionMove`; `dial_executed` = commit tarczy, którą
    /// ta akcja oznaczyła jako wykonaną (`Dial::executed`); cofnięcie zeruje znacznik tylko na
    /// tej samej tarczy.
    Pose {
        ship: ObjectId,
        from: Pose,
        to: Pose,
        dial_executed: Option<Digest>,
    },
    /// `SetCounter`; cofnięcie jest różnicowe (bieżący + `from` - `to`).
    Counter {
        ship: ObjectId,
        counter: Counter,
        from: u16,
        to: u16,
    },
    /// `AddToken`.
    TokenAdded {
        ship: ObjectId,
        token: Token,
    },
    /// `RemoveToken`.
    TokenRemoved {
        ship: ObjectId,
        token: Token,
    },
    /// `FlipCard`.
    CardFlipped {
        ship: ObjectId,
        card: u8,
    },
    /// `SetPhase`: (faza, runda) przed i po.
    Phase {
        from: (Phase, u16),
        to: (Phase, u16),
    },
    /// `DialCommit`; `prev` = poprzednia tarcza tylko wtedy, gdy była odsłonięta.
    Dial {
        ship: ObjectId,
        commit: Digest,
        prev: Option<Dial>,
    },
    /// `SetDieFace`.
    DieFace {
        roll: RollId,
        die: u8,
        from: DieFace,
        to: DieFace,
    },
    /// `SpawnTestShip` (jeden statek) i `SpawnSquad` (`squad = true`).
    Spawned {
        ships: Vec<ObjectId>,
        squad: bool,
    },
    /// `DialReveal`: tarcza wraca zakryta z tym samym commitem.
    DialRevealed {
        ship: ObjectId,
        commit: Digest,
    },
    /// Cały rzut (`RollCommit` i jego `RollReveal` to jeden wpis, bo sesja sama ujawnia
    /// własny rzut zaraz po wkładzie przeciwnika). Wpis powstaje przy `RollCommit`, a
    /// `RollReveal` uzupełnia `before`/`after`: wpis w `roll_results` celu `target` (`roll`
    /// albo `of` przy przerzucie) przed i po ujawnieniu (`after == None`: rzut jeszcze w toku).
    Roll {
        roll: RollId,
        target: RollId,
        before: Option<RollResult>,
        after: Option<RollResult>,
    },
    /// Znaczniki rundy statku sprzed akcji, tylko te, które akcja zmieniła (`None` = bez
    /// zmiany). Cofnięcie przywraca znacznik tylko wtedy, gdy ma nadal wartość po akcji.
    ShipRound {
        ship: ObjectId,
        activated: Option<bool>,
        engaged: Option<bool>,
    },
    /// Zmiana pierwszego gracza (ujawnienie rzutu `FirstPlayer`, nowa runda).
    FirstPlayer {
        from: Option<PlayerId>,
        to: Option<PlayerId>,
    },
    /// Tarcza zdjęta przez `NextPhase` przy nowej rundzie; cofnięcie kładzie ją z powrotem,
    /// jeśli statek istnieje i nie ma nowszej tarczy.
    DialRemoved {
        ship: ObjectId,
        dial: Dial,
    },
    /// Statek zniszczony (kadłub 0) zdjęty ze stołu przez reducer razem z tarczą i
    /// namierzeniami innych statków na niego (`locks`: statek i liczba żetonów).
    ShipRemoved {
        ship: ObjectId,
        data: Box<Ship>,
        dial: Option<Dial>,
        locks: Vec<(ObjectId, u16)>,
    },
    /// Zmiana listy zobowiązań `GameState::pending` (krok 10c.1b): `added = true` - akcja
    /// dopisała `item` na pozycji `index` (cofnięcie go zdejmuje); `added = false` - akcja
    /// rozwiązała `item` z pozycji `index` (cofnięcie wstawia go z powrotem).
    Pending {
        item: Pending,
        index: u16,
        added: bool,
    },
    /// Żetony okrągłe zdjęte ze statku w fazie końcowej (krok 10c.2): żeton i liczba; jedna
    /// pozycja na statek. Cofnięcie dokłada je z powrotem.
    TokensCleared {
        ship: ObjectId,
        tokens: Vec<(Token, u16)>,
    },
    /// Znacznik użycia zdolności karty (`UseAbility`, krok 10c.2): skutek główny wpisu, sam
    /// niczego nie zmienia (pusta lista skutków też ma wpis i da się ją "cofnąć").
    Ability {
        ship: ObjectId,
        card: CardSlot,
    },
    /// `RotateTurret` (etap 11): kierunek wieżyczki przed i po; cofnięcie tylko, gdy wieżyczka
    /// ma nadal kierunek `to`.
    Turret {
        ship: ObjectId,
        from: TurretFacing,
        to: TurretFacing,
    },
    /// `PerformAction` (krok 12a): akcja `kind` zapisana jako wykonana w tej rundzie (skutek
    /// główny wpisu; koszty i skutki akcji to dalsze pozycje). Cofnięcie zdejmuje znacznik.
    ActionPerformed {
        ship: ObjectId,
        kind: ActionKind,
    },
    /// Manewr jonowy ustawił `Ship::ion_maneuver` (krok 12a).
    IonManeuver {
        ship: ObjectId,
    },
    /// Koniec rundy wyczyścił akcje rundy i znacznik manewru jonowego statku (krok 12a).
    RoundActionsCleared {
        ship: ObjectId,
        kinds: Vec<ActionKind>,
        ion_maneuver: bool,
    },
    /// Karty uszkodzeń statku przed i po (krok 12b.1: obrażenia, odkrycie, naprawa). Cofnięcie
    /// tylko wtedy, gdy statek ma nadal karty `after`.
    DamageCards {
        ship: ObjectId,
        before: Vec<DamageCard>,
        after: Vec<DamageCard>,
    },
    /// Stan ataku przed i po (krok 12b.2, R11): każda akcja zmieniająca `GameState::attack` ma
    /// tę pozycję we wpisie. Wpis z nią jest aktualny tylko wtedy, gdy `GameState::attack` jest
    /// równe `after` ostatniej takiej pozycji (sprawdzane przed odwróceniem czegokolwiek), więc
    /// nie da się cofnąć kroku, po którym atak poszedł dalej.
    Attack {
        before: Option<Box<Attack>>,
        after: Option<Box<Attack>>,
    },
    /// Ścianki rzutu kośćmi `roll` przed i po modyfikacji (`ModifyDice`, krok 12b.3). Cofnięcie
    /// tylko wtedy, gdy rzut ma nadal ścianki `after`.
    Dice {
        roll: RollId,
        before: Vec<DieFace>,
        after: Vec<DieFace>,
    },
    /// Stan silnika zdolności przed i po akcji (krok P.13.1, P-D14 pkt 9): jedna migawka na
    /// wpis. Wpis z nią jest aktualny tylko wtedy, gdy `GameState::abilities` jest nadal równe
    /// `after` (sprawdzane przed odwróceniem czegokolwiek, jak `Attack`).
    Abilities {
        before: Box<AbilityRuntime>,
        after: Box<AbilityRuntime>,
    },
    /// Karty stanu statku przed i po (krok P.13.2); cofnięcie tylko przy niezmienionym `after`.
    Conditions {
        ship: ObjectId,
        before: Vec<ShipCondition>,
        after: Vec<ShipCondition>,
    },
    /// Żetony na karcie statku przed i po (krok P.13.2); cofnięcie tylko przy niezmienionym
    /// `after`.
    CardTokens {
        ship: ObjectId,
        card: CardSlot,
        before: CardState,
        after: CardState,
    },
    /// Wpis zamknięty: rzut z karty (albo obrażenia/odkrycie z karty) ujawniony i przyjęty
    /// przez przebieg; cofnięcie całego wpisu jest nieaktualne (decyzja 2026-12-04).
    Sealed,
    /// Ataki statku w rundzie przed i po (krok P.13.3: deklaracja ataku, koniec rundy);
    /// cofnięcie tylko przy niezmienionym `after`.
    AttackHistory {
        ship: ObjectId,
        before: Vec<AttackRecord>,
        after: Vec<AttackRecord>,
    },
    Scenario {
        from: crate::rules::mission::Scenario,
        markers: crate::rules::mission::Markers,
    },
    HalfPoints {
        ship: ObjectId,
    },
    Objectives {
        round: u16,
        player: PlayerId,
        before: crate::rules::mission::Award,
        after: crate::rules::mission::Award,
    },
    GameEnded {
        seq: u64,
    },
    Activation {
        before: Option<crate::rules::activation::Activation>,
        after: Option<crate::rules::activation::Activation>,
    },
    SatellitePlaced {
        index: u8,
        seq: u64,
    },
    Scrambled {
        satellite: u8,
        before: Option<(PlayerId, u64)>,
        seq: u64,
    },
    Caches {
        before: Box<crate::rules::mission::Caches>,
        after: Box<crate::rules::mission::Caches>,
    },
    ObstacleSelection {
        before: Vec<String>,
        after: Vec<String>,
    },
    ObstaclePose {
        relocated: bool,
        id: ObjectId,
        from: Option<Pose>,
        to: Pose,
    },
    Deployed {
        ship: ObjectId,
        from: Pose,
        to: Pose,
        new: bool,
    },
    Devices {
        before: Box<crate::rules::devices::Devices>,
        after: Box<crate::rules::devices::Devices>,
    },
    ObstacleRemoved {
        id: ObjectId,
        pose: Pose,
    },
    Reserve {
        before: Box<crate::rules::reserve::Reserve>,
        after: Box<crate::rules::reserve::Reserve>,
    },
    /// Przeniesienie między stołem i rezerwą lub zmiana zdolności nosiciela.
    BoardChange {
        ship: ObjectId,
        before: Option<Box<Ship>>,
        after: Option<Box<Ship>>,
    },
    /// Tarcza po zamianie manewru z karty. Ujawnienie już nastąpiło.
    DialChanged {
        ship: ObjectId,
        before: Dial,
        after: Dial,
    },
    MissionPoint {
        player: PlayerId,
        before: u16,
        after: u16,
    },
    /// Zmiana strony i ewentualne przesunięcie to jeden krok cofania.
    ObstacleFlipped {
        relocated: bool,
        id: ObjectId,
        from: Option<Pose>,
        to: Pose,
        flipped: bool,
    },
    /// Przy cofnięciu ręcznego wyboru przywróć oznaczenie wyniku losowania.
    MissionOverride {
        roll: RollId,
    },
    ManualBatch {
        rows: Vec<crate::manual::ManualRow>,
        before: Box<crate::manual::ManualUndo>,
    },
    /// Drugi gracz również nie może przeskoczyć wspólnego wpisu zwykłym Undo.
    ManualBoundary,
    /// Terminal marker on the conceding player’s stack.
    Conceded,
}

/// Krok bieżącego ataku (krok 12b.2; PLAN.md 12b R2 z decyzją użytkownika 12b-1: okna
/// modyfikacji wg RR ATTACK 2b/3b, bez automatycznego pomijania). Każde okno modyfikacji
/// kończy jego gracz sam (`EndDiceStep`; w ostatnim oknie obrońcy "Done" = `RollCommit` z
/// `RollSpec::Damage`), także gdy nie ma nic do zmiany. Nowe warianty tylko na końcu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AttackStep {
    /// Atakujący rzuca kośćmi ataku (`RollSpec::Attack`; przy 0 kości silnik krok pomija).
    RollAttack,
    /// Obrońca modyfikuje kości ataku (RR ATTACK 2b: najpierw obrońca).
    DefenderModifiesAttack,
    /// Atakujący modyfikuje kości ataku.
    AttackerModifiesAttack,
    /// Obrońca rzuca kośćmi obrony (`RollSpec::Defense`; przy 0 kości krok pominięty).
    RollDefense,
    /// Atakujący modyfikuje kości obrony (RR ATTACK 3b: najpierw atakujący).
    AttackerModifiesDefense,
    /// Obrońca kończy modyfikację kości obrony przed neutralizacją.
    DefenderModifiesDefense,
    /// Rzut obrażeń obrońcy w toku (wynik porównania zamrożony w `Attack::result`); ujawnienie
    /// stosuje obrażenia i kończy atak.
    Damage,
    AttackerAfterNeutralize,
    DefenderAfterNeutralize,
    AttackerBeforeNeutralize,
    DefenderBeforeNeutralize,
    /// Obrońca użył efektu „during the Neutralize Results step”.
    DefenderNeutralizing,
    /// Po użyciu pominiętej karty dorzucamy tylko brakujące kości do istniejącej puli.
    ExtraAttack(u8),
    ExtraDefense(u8),
}

impl AttackStep {
    pub const fn before_neutralize(self) -> bool {
        matches!(
            self,
            Self::AttackerBeforeNeutralize | Self::DefenderBeforeNeutralize
        )
    }

    pub const fn after_neutralize(self) -> bool {
        matches!(
            self,
            Self::AttackerAfterNeutralize | Self::DefenderAfterNeutralize
        )
    }

    /// Wyniki obu stron są już znane, ale nie zostały jeszcze porównane.
    pub const fn unpaired(self) -> bool {
        self.before_neutralize() || matches!(self, Self::DefenderNeutralizing)
    }

    /// Czy w tym kroku działa obrońca (inaczej atakujący).
    pub const fn defender_acts(self) -> bool {
        matches!(
            self,
            AttackStep::DefenderModifiesAttack
                | AttackStep::RollDefense
                | AttackStep::ExtraDefense(_)
                | AttackStep::DefenderModifiesDefense
                | AttackStep::DefenderBeforeNeutralize
                | AttackStep::DefenderNeutralizing
                | AttackStep::DefenderAfterNeutralize
                | AttackStep::Damage
        )
    }

    /// Okno modyfikacji kości (kończy je `EndDiceStep`).
    pub const fn is_modify(self) -> bool {
        matches!(
            self,
            AttackStep::DefenderModifiesAttack
                | AttackStep::AttackerModifiesAttack
                | AttackStep::AttackerModifiesDefense
                | AttackStep::DefenderModifiesDefense
        )
    }
}

/// Wyniki zebrane po modyfikacjach kości. Przed neutralizacją to trzy niezależne
/// liczby wyników, po niej także informacja o trafieniu i użytym wzmocnieniu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AttackResult {
    /// Nieanulowane trafienia i krytyki (obrażenia do zadania).
    pub hits: u8,
    pub crits: u8,
    /// Uniki obrony po ewentualnym anulowaniu przez karty.
    pub evades: u8,
    /// Wyniki anulowane przez żetony wzmocnienia (TOK-1).
    pub reinforced: u8,
    /// Broń z `on_hit` (krok 12b.4): żetony zamiast obrażeń; do tego czasu zawsze `None`.
    pub tokens: Option<(Token, u8)>,
    /// Atak trafił (RR ATTACK 4: po zneutralizowaniu został co najmniej jeden wynik trafienia
    /// albo krytyka), liczone przed skutkiem broni i flagą `CancelAllResults` (krok P.13.3;
    /// uwaga recenzji 12b.4-12b.6: `OnHit::NoDamage` gubił trafienie).
    pub hit: bool,
}

/// Bieżący atak (krok 12b.2, PLAN.md 12b R2): jeden naraz, od `Engage` statku z kartą do
/// ujawnienia rzutu obrażeń.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attack {
    /// Numer wpisu logu `Engage` (tożsamość ataku).
    pub seq: u64,
    pub attacker: ObjectId,
    pub defender: ObjectId,
    pub weapon: Weapon,
    /// Zasięg ataku, bullseye i przesłonięcie zamrożone przy deklaracji (R4).
    pub range: u8,
    pub bullseye: bool,
    pub obstructed: bool,
    pub step: AttackStep,
    /// Rzut kości ataku i obrony (`None`: jeszcze nie było albo 0 kości). Ustawiany już przy
    /// `RollCommit` (w kroku rzutu: rzut w toku), żeby ujawnienie trafiło tylko do tego ataku,
    /// a wpisy cofania sprzed commitu były nieaktualne (R11).
    pub attack_roll: Option<RollId>,
    pub defense_roll: Option<RollId>,
    /// Maski kości już przerzuconych (atak, obrona): każda kość raz (krok 12b.3).
    pub rerolled: [u16; 2],
    /// Od wykonanych przez obrońcę odróżniamy przerzuty własnych kości atakującego.
    pub attacker_rerolls: u8,
    /// Skupienia wydane w bieżącym oknie po neutralizacji. Każda strona ma swój rzut.
    pub spent_focus_results: u8,
    /// Licznik modyfikacji (rośnie przy każdej; krok 12b.3), żeby wpisy cofania sprzed
    /// modyfikacji były nieaktualne.
    pub mods: u16,
    /// Wyniki po zamknięciu modyfikacji obrony. Przejście przez neutralizację
    /// i późniejsze efekty kart nie zmieniają samych rzutów.
    pub result: Option<AttackResult>,
    // Krok P.13.3 (zdolności kart w ataku; P-D14 pkt 13, uwaga recenzji P.13.1).
    /// Flagi ataku z kart (`Step::AttackFlag`), bez powtórzeń.
    pub flags: Vec<AttackFlag>,
    /// Zmiana liczby kości ataku i obrony z kart (`AttackDiceMod`, `DefenseDiceMod`).
    pub dice_mod: [i8; 2],
    /// Atak dodatkowy (`Step::BonusAttack`): nie ustawia `engaged`.
    pub bonus: bool,
    /// Łuk broni ataku z deklaracji (`Cond::Attack::arc`, `ArcSel::AttackArc`).
    pub arc: Option<ArcSel>,
    /// Żetony wydane w tym ataku (statek, żeton; `Cond::SpentInAttack`).
    pub spent: Vec<(ObjectId, Token)>,
    /// Liczba modyfikacji kości wykonanych przez stronę atakującego (0) i obrońcy (1)
    /// (`Cond::Attack::attacker_modified`).
    pub modified: [u8; 2],
    /// Liczba rzuconych kości ataku i obrony. Modyfikacje wyników jej nie zmieniają.
    pub rolled_dice: [u8; 2],
    /// Obrażenia obrońcy z efektów w trakcie ataku, przed końcowym rzutem obrażeń.
    pub suffered: u16,
    pub commando_focus: bool,
    /// Karty rozdane obrońcy przez efekty w trakcie ataku przed rzutem obrażeń.
    pub damage_cards_dealt: u16,
    /// Po jednej fladze na stronę modyfikującą, łącznie dla obu pul kości.
    pub modified_focus: [bool; 2],
}

/// Najwięcej żetonów zapisanych w `Attack::spent` i flag w `Attack::flags`.
pub const MAX_ATTACK_LIST: usize = 32;

/// Atak spójny: identyfikatory statków i rzutów z zakresu, wyniki po modyfikacji obrony.
fn attack_ok(a: &Attack, seq: u64, next_id: ObjectId, next_roll: RollId) -> bool {
    let roll_ok = |r: Option<RollId>| r.is_none_or(|r| r != 0 && r < next_roll);
    a.seq != 0
        && a.spent.len() <= MAX_ATTACK_LIST
        && a.flags.len() <= MAX_ATTACK_LIST
        && a.spent.iter().all(|(s, _)| ship_id_ok(*s, next_id))
        && a.seq <= seq
        && ship_id_ok(a.attacker, next_id)
        && ship_id_ok(a.defender, next_id)
        && a.attacker != a.defender
        && match a.step {
            AttackStep::ExtraAttack(n) => {
                a.defense_roll.is_none()
                    && n > 0
                    && n <= crate::rules::MAX_ATTACK_DICE.saturating_sub(a.rolled_dice[0])
            }
            AttackStep::ExtraDefense(n) => {
                n > 0 && n <= crate::rules::MAX_ATTACK_DICE.saturating_sub(a.rolled_dice[1])
            }
            _ => true,
        }
        && roll_ok(a.attack_roll)
        && roll_ok(a.defense_roll)
        && [a.attack_roll, a.defense_roll]
            .into_iter()
            .zip(a.rolled_dice)
            .all(|(roll, count)| {
                roll.is_some() == (count > 0) && count <= crate::rules::MAX_ATTACK_DICE
            })
        && a.result.is_some()
            == (a.step.unpaired() || a.step.after_neutralize() || a.step == AttackStep::Damage)
}

/// Liczba rodzajów żetonów bez namierzeń (górna granica `UndoOp::TokensCleared::tokens`).
const TOKEN_KINDS: usize = 13;

/// Najwięcej zobowiązań naraz w `GameState::pending` (kontrola migawki z zewnątrz).
pub const MAX_PENDING: usize = 64;

/// Zobowiązanie: obowiązkowy krok gracza wynikający z zasad (rzut albo wybór bez opcji
/// "pomiń"), np. rzut po najechaniu na asteroidę (PLAN.md, "Port zasad z FlyCasual"; w
/// FlyCasual: trigger obowiązkowy z rzutem albo podfaza decyzji). Program nie rzuca i nie
/// wybiera za gracza: dopóki lista nie jest pusta, nie przechodzi `NextPhase` ani krok kolejki
/// statku innej inicjatywy (`RuleError::Pending`). Dopisują i rozwiązują je etapy 12-14.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    /// Gracz, który ma wykonać krok.
    pub owner: PlayerId,
    /// Statek, którego dotyczy zobowiązanie.
    pub ship: ObjectId,
    pub kind: PendingKind,
}

/// Rodzaj zobowiązania. Nowe warianty tylko na końcu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PendingKind {
    /// Obowiązkowy rzut; skutek po ujawnieniu zależy od powodu.
    Roll { reason: RollReason },
    /// Obowiązkowy wybór bez opcji "pomiń" (krok 12a). Wybiera `Pending::owner`, który nie
    /// musi być właścicielem statku (zagłuszenie: gracz, którego efekt dał żeton).
    Choice { choice: ChoiceKind },
}

/// Rodzaj obowiązkowego wyboru. Nowe warianty tylko na końcu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ChoiceKind {
    /// Statek został zagłuszony, a ma zielony żeton albo namierzenie: zagłuszający wybiera,
    /// który zdjąć (akcja `ResolveJam`; RR JAM, JAM-2).
    Jam,
}

/// Powód obowiązkowego rzutu. Nowe warianty tylko na końcu; powody z zasad (przeszkody,
/// najechanie na własny statek, miny) dochodzą w etapach 12-14.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RollReason {
    /// Rzut bez skutku liczonego przez silnik: skutek stosują gracze (klasa (c)). W 10c.1b
    /// tylko w testach; zostaje jako pierwszy wariant formatu.
    Manual,
    FriendlyOverlap,
}

/// Wiadomość czatu (czat jest częścią stanu, żeby przetrwał migawkę).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatLine {
    /// Numer wpisu logu, który dodał wiadomość.
    pub seq: u64,
    pub from: PlayerId,
    pub text: String,
}

/// Identyfikator rzutu: nadaje go reducer kolejno przy `RollCommit` (od 1), jak id obiektów.
pub type RollId = u32;

/// 32 losowe bajty (ziarno rzutu albo nonce tarczy), pobierane poza rdzeniem.
pub type Secret32 = [u8; 32];

/// Kolor kości.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DieColor {
    /// Kość ataku.
    Red,
    /// Kość obrony.
    Green,
}

/// Wynik na kości.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DieFace {
    Hit,
    Crit,
    Focus,
    Evade,
    Blank,
}

impl DieColor {
    /// Ścianki kości w kolejności indeksu `bajt & 7` strumienia rzutu.
    pub const fn faces(self) -> [DieFace; 8] {
        use DieFace::*;
        match self {
            DieColor::Red => [Hit, Hit, Hit, Crit, Focus, Focus, Blank, Blank],
            DieColor::Green => [Evade, Evade, Evade, Focus, Focus, Blank, Blank, Blank],
        }
    }

    /// Czy kość tego koloru ma taką ściankę (dla `SetDieFace`).
    pub fn has_face(self, face: DieFace) -> bool {
        self.faces().contains(&face)
    }
}

/// Co jest losowane w rzucie.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RollSpec {
    /// Nowy rzut `count` kości (1..=[`crate::action::MAX_DICE`]).
    Dice { color: DieColor, count: u8 },
    /// Przerzut kości o indeksach `dice` (rosnąco, bez powtórzeń) z ujawnionego rzutu `of`
    /// tego samego gracza; nowe ścianki zastępują stare w wyniku `of`.
    Reroll { of: RollId, dice: Vec<u8> },
    /// Losowy indeks `0..n` (`n >= 1`), np. karta z talii; próbkowanie z odrzucaniem na `u32`.
    Index { n: u32 },
    /// Rzut o pierwszego gracza rundy (RR v1.4.6, PLANNING PHASE): każdy gracz rzuca trzema
    /// kośćmi ataku, remis = rzut od nowa. Jeden uczciwy rzut z ziaren obu graczy losuje kości
    /// obu ([`crate::fair::draw`]); wynik `RollOutcome::FirstPlayer`, ujawnienie ustawia
    /// `GameState::first_player`.
    FirstPlayer,
    /// Kości ataku bieżącego ataku (krok 12b.2, PLAN.md 12b R1, R4): rzuca atakujący w kroku
    /// [`AttackStep::RollAttack`]; `count` musi być równe [`crate::rules::attack_dice`] w chwili
    /// commitu (1..=6). Wynik: `RollOutcome::Dice` z kośćmi ataku.
    Attack { count: u8 },
    /// Kości obrony bieżącego ataku (krok 12b.2): rzuca obrońca w kroku
    /// [`AttackStep::RollDefense`]; `count` = [`crate::rules::defense_dice`]. Wynik:
    /// `RollOutcome::Dice` z kośćmi obrony.
    Defense { count: u8 },
    /// Przerzut w oknie modyfikacji kości bieżącego ataku (krok 12b.3, PLAN.md 12b R1, R3):
    /// kości `dice` (indeksy rosnąco, bez powtórzeń, każda jeszcze nieprzerzucana) rzutu, który
    /// modyfikuje okno (kości ataku w oknach kości ataku, obrony w oknach obrony;
    /// [`crate::rules::mod_reroll_target`]). Koszt źródła (namierzenie na obrońcę) schodzi,
    /// a maska `Attack::rerolled` jest ustawiana przy `RollCommit`; nowe ścianki zastępują
    /// stare w wyniku przerzucanego rzutu jak przy `Reroll`. Listę "bez zaznaczenia" liczy
    /// [`crate::rules::reroll_dice`].
    ModReroll { source: ModSource, dice: Vec<u8> },
    /// "Apply damage" (krok 12b.1, PLAN.md 12b R1, R7): statek `ship` (tylko właściciel) cierpi
    /// `hits` zwykłych i `crits` krytycznych obrażeń; tożsamości kart odkrytych losuje strumień
    /// rzutu (`rules\damage.rs`). Poza atakiem `hits + crits` w 1..=[`crate::action::MAX_DICE`].
    /// W ataku (obrońca, krok [`AttackStep::DefenderAfterNeutralize`]) liczby muszą być równe
    /// [`crate::rules::outcome`], także 0/0 (pudło; to jest "Done" obrońcy). Kolejność wariantów
    /// z R1 (`ModReroll` przed `Damage`, krok 12b.3): format 11 nie wychodzi poza gałąź
    /// `12b-core` przed 12b.8, więc numeracja wariantów może się do tego czasu zmienić.
    Damage { ship: ObjectId, hits: u8, crits: u8 },
    /// Odkrycie losowej zakrytej karty uszkodzeń statku `ship` (tylko właściciel; DMG-7).
    ExposeDamage { ship: ObjectId },
    /// Rzut z karty (krok P.13.2, P-D14 pkt 4): `count` kości `color`; tylko właściciel karty,
    /// na którego czeka przebieg z krokiem `Roll` o tych samych liczbach. Wynik jak `Dice`.
    Ability { color: DieColor, count: u8 },
    /// Najechanie na własny statek. Jedna czerwona kość.
    FriendlyOverlap { ship: ObjectId },
    /// Wspólne losowanie scenariusza podczas rozstawienia.
    Mission,
    /// Campaign roll. The player chooses whether to spend Focus before rolling.
    ProtonShot { ship: ObjectId, focus: bool },
    /// Coruscant and Endor resolve the target from ship position and prior rolls.
    MissionStrike { ship: ObjectId, focus: bool },
}

/// Źródło modyfikacji kości w ataku (krok 12b.3, PLAN.md 12b R3): klik w żeton albo plakietkę
/// Mocy własnego statku (`Action::ModifyDice`, przerzut `RollSpec::ModReroll`). Nowe warianty
/// tylko na końcu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ModSource {
    /// Żeton statku: skupienie, unik, kalkulacja albo namierzenie (na obrońcę).
    Token(Token),
    /// Wydanie 1 Mocy (`Counter::Force`).
    Force,
    /// Zdolność karty (krok P.13.3, dawne 12b.9): karta i indeks zdolności statku przebiegu.
    /// Przerzut z karty idzie wyłącznie rzutem `RollSpec::ModReroll` z tym źródłem, na który
    /// czeka przebieg (`Wait::Reroll`); zmiany kości z karty wykonuje silnik (`DiceModified`).
    Card {
        card: CardSlot,
        ability: u8,
    },
    /// Odrzucenie warunku z misji Ancient Knowledge za zmianę jednej własnej kości.
    AncientKnowledge,
    Commando,
}

/// Rzut w toku: po `RollCommit`, przed `RollReveal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingRoll {
    pub owner: PlayerId,
    pub spec: RollSpec,
    /// `blake3(seed_a)` od rzucającego.
    pub commit: Digest,
    /// `seed_b` od przeciwnika po `RollContribute`.
    pub contribution: Option<Secret32>,
}

/// Wynik ujawnionego rzutu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RollOutcome {
    /// Ścianki kości (indeks = numer kości); zmieniają je przerzuty i `SetDieFace`.
    Dice {
        color: DieColor,
        faces: Vec<DieFace>,
    },
    /// Wylosowany indeks `value < n`.
    Index { n: u32, value: u32 },
    /// Rzut o pierwszego gracza: kości hosta i gościa ze wszystkich prób (po 3 na próbę,
    /// ostatnia rozstrzyga) i zwycięzca ([`crate::rules::first_player_roll`]).
    FirstPlayer {
        host: Vec<DieFace>,
        guest: Vec<DieFace>,
        winner: PlayerId,
    },
    /// Wynik `RollSpec::Damage`: tarcze zdjęte i karty rozdane w kolejności, każda w postaci z
    /// chwili rozdania (kryt odkryty z tożsamością, także gdy jego skutek zaraz go zakrył),
    /// razem z kartami z trafień dołożonych przez skutki kart.
    Damage {
        ship: ObjectId,
        hits: u8,
        crits: u8,
        shields_lost: u16,
        cards: Vec<DamageCard>,
    },
    /// Wynik `RollSpec::ExposeDamage`: indeks odkrytej karty na statku i jej tożsamość
    /// (`card == None`: statek nie miał już zakrytej karty albo zszedł ze stołu; `kind == None`:
    /// pula talii pusta, karta została zakryta).
    Exposed {
        ship: ObjectId,
        card: Option<u8>,
        kind: Option<DamageKind>,
    },
    Mission {
        scenario: crate::rules::mission::Scenario,
        draw: u32,
        /// Ręczny wybór lub następne losowanie pozostawia poprzedni wynik w historii.
        active: bool,
    },
    /// Keep the raw roll immutable, separate from mutable combat dice.
    ProtonShot {
        ship: ObjectId,
        focus: bool,
        faces: Vec<DieFace>,
    },
    MissionStrike {
        ship: ObjectId,
        focus: bool,
        target: crate::rules::mission::campaign::Target,
        faces: Vec<DieFace>,
    },
}

/// Ujawniony rzut (przerzut nie ma własnego wpisu: zmienia wpis rzutu, który przerzuca).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollResult {
    pub owner: PlayerId,
    pub outcome: RollOutcome,
}

/// Tarcza manewru statku: `commit = blake3(postcard(Maneuver) || nonce32)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dial {
    pub owner: PlayerId,
    pub commit: Digest,
    /// Manewr po `DialReveal`; nowy `DialCommit` znów zakrywa tarczę.
    pub revealed: Option<Maneuver>,
    /// `ExecuteManeuver` wykonany po odsłonięciu tej tarczy (nowy `DialCommit` zeruje).
    pub executed: bool,
    /// Treść ujawniona przez warunek w fazie System. Nie zmienia aktywacji.
    pub shown: Option<Maneuver>,
}

/// Pełny stan partii.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameState {
    pub game_id: GameId,
    /// Numer ostatniego zastosowanego wpisu logu (0 = żadnego).
    pub seq: u64,
    /// Następny wolny identyfikator obiektu (nadawany kolejno, od 1).
    pub next_id: ObjectId,
    pub phase: Phase,
    /// Numer rundy (0 w fazie rozstawienia).
    pub round: u16,
    /// Indeksowane [`PlayerId::index`].
    pub players: [PlayerState; 2],
    pub ships: BTreeMap<ObjectId, Ship>,
    pub chat: Vec<ChatLine>,
    /// Następny wolny identyfikator rzutu (nadawany kolejno, od 1).
    pub next_roll: RollId,
    /// Rzuty w toku (po `RollCommit`, przed `RollReveal`).
    pub rolls: BTreeMap<RollId, PendingRoll>,
    /// Ujawnione rzuty.
    pub roll_results: BTreeMap<RollId, RollResult>,
    /// Tarcze według statku.
    pub dials: BTreeMap<ObjectId, Dial>,
    /// Pierwszy gracz bieżącej rundy (wynik rzutu `RollSpec::FirstPlayer`; `None` do rzutu,
    /// zerowany na początku każdej rundy).
    pub first_player: Option<PlayerId>,
    /// Zobowiązania obowiązkowe w kolejności powstania (krok 10c.1b; [`Pending`]).
    pub pending: Vec<Pending>,
    /// Bieżący atak (krok 12b.2; `None` poza atakiem).
    pub attack: Option<Attack>,
    /// Silnik zdolności kart (krok P.13.1, P-D14 pkt 4-5): przebiegi, momenty, limity.
    #[serde(default)]
    pub abilities: AbilityRuntime,
    pub mission: crate::rules::mission::Mission,
    pub activation: Option<crate::rules::activation::Activation>,
    pub obstacles: crate::rules::obstacle::Obstacles,
    /// Kolejność wystawienia eskadr po rozstawieniu przeszkód.
    pub(crate) deployed: Vec<ObjectId>,
    pub reserve: crate::rules::reserve::Reserve,
    pub devices: crate::rules::devices::Devices,
}

impl GameState {
    pub fn mission_rolling(&self) -> bool {
        self.rolls.values().any(|r| r.spec == RollSpec::Mission)
    }

    /// Numer wspólnego losowania. Wybór ręczny nie ma numeru.
    pub fn mission_draw(&self) -> Option<u32> {
        self.roll_results
            .values()
            .rev()
            .find_map(|r| match r.outcome {
                RollOutcome::Mission {
                    draw, active: true, ..
                } => Some(draw),
                _ => None,
            })
    }

    /// Pusta partia w fazie rozstawienia.
    pub fn new(game_id: GameId) -> Self {
        Self {
            game_id,
            seq: 0,
            next_id: 1,
            phase: Phase::Setup,
            round: 0,
            players: [PlayerState::default(), PlayerState::default()],
            ships: BTreeMap::new(),
            chat: Vec::new(),
            next_roll: 1,
            rolls: BTreeMap::new(),
            roll_results: BTreeMap::new(),
            dials: BTreeMap::new(),
            first_player: None,
            pending: Vec::new(),
            attack: None,
            abilities: AbilityRuntime::default(),
            mission: Default::default(),
            activation: None,
            obstacles: Default::default(),
            deployed: Vec::new(),
            reserve: Default::default(),
            devices: Default::default(),
        }
    }

    pub fn unit_owner(&self, id: ObjectId) -> Option<PlayerId> {
        self.ship(id)
            .map(|s| s.owner)
            .or_else(|| self.devices.remote(id).map(|d| d.owner))
    }

    pub fn ship(&self, id: ObjectId) -> Option<&Ship> {
        self.ships.get(&id)
    }

    /// Do rozliczeń obejmujących całą eskadrę. Reguły stołu używają ship().
    pub fn squad_ship(&self, id: ObjectId) -> Option<&Ship> {
        self.ship(id).or_else(|| self.reserve.ship(id))
    }

    pub fn lock_target(&self, id: ObjectId) -> bool {
        self.ships.contains_key(&id)
            || self.obstacles.on_table(id)
            || self
                .devices
                .token(id)
                .is_some_and(|d| !d.kind.is_bomb() && !d.kind.is_mine())
    }

    pub fn player(&self, p: PlayerId) -> &PlayerState {
        &self.players[usize::from(p.index())]
    }

    /// Obie eskadry są już ujawnione we wspólnym stanie partii.
    pub fn squads_ready(&self) -> bool {
        self.players.iter().all(|p| p.squad.is_some())
    }

    pub(crate) fn first_player_roll(&self) -> Option<RollId> {
        self.rolls
            .iter()
            .find_map(|(&id, p)| (p.spec == RollSpec::FirstPlayer).then_some(id))
    }

    /// Sprawdza spójność stanu przyjętego z zewnątrz (migawka od hosta, plik zapisu).
    ///
    /// Stan zbudowany wyłącznie przez reducer zawsze przechodzi tę kontrolę. Sprawdzane są
    /// niezmienniki, na których polega reducer: identyfikatory obiektów i rzutów mniejsze od
    /// `next_id`/`next_roll`, zakresy póz i tekstów, kanoniczne liczniki (bez zer), tarcze
    /// tylko dla istniejących statków właściciela, najwyżej jeden rzut w toku na gracza,
    /// poprawne opisy rzutów i ścianki wyników.
    pub fn validate(&self) -> Result<(), InvalidState> {
        let bad = |what: String| Err(InvalidState(what));
        if self.next_id == 0 {
            return bad("next_id = 0".into());
        }
        if self.next_roll == 0 {
            return bad("next_roll = 0".into());
        }
        if !self.reserve.valid(self) {
            return bad("niespójna rezerwa".into());
        }
        if !self.mission.valid(self) {
            return bad("niespójna punktacja misji".into());
        }
        if !self.devices.valid(self) {
            return bad("niespójny stan urządzeń".into());
        }
        if !self.obstacles.valid(self) {
            return bad("niespójne rozstawienie przeszkód".into());
        }
        if !crate::rules::deployment::valid(self) {
            return bad("niespójne rozstawienie eskadr".into());
        }
        if self.activation.is_some_and(|a| !a.valid(self)) {
            return bad("niespójny krok akcji statku".into());
        }
        for (&id, ship) in self.ships.iter().chain(self.reserve.ships()) {
            if id == 0 || id >= self.next_id || crate::rules::obstacle::reserved(id) {
                return bad(format!(
                    "statek {id} poza zakresem 1..next_id ({})",
                    self.next_id
                ));
            }
            if ship.name.len() > MAX_NAME_LEN {
                return bad(format!("statek {id}: za długa nazwa"));
            }
            if !pose_ok(ship.pose) {
                return bad(format!("statek {id}: poza poza zakresem"));
            }
            if ship.counters.values().any(|v| *v == 0) || ship.tokens.values().any(|v| *v == 0) {
                return bad(format!("statek {id}: zerowy licznik zapisany wprost"));
            }
            if !damage_cards_ok(&ship.damage) {
                return bad(format!("statek {id}: złe karty uszkodzeń"));
            }
            if ship.conditions.len() > MAX_CONDITIONS
                || ship.conditions.iter().any(|c| {
                    c.pilot_damage
                        .is_some_and(|kind| c.secret.is_some() || !kind.is_pilot())
                })
                || ship.conditions.iter().any(|c| match c.secret {
                    None => !crate::squad::valid_key(&c.xws),
                    Some(_) => !c.xws.is_empty(),
                })
                || ship
                    .card_state
                    .values()
                    .any(|c| c.tokens.values().any(|n| *n == 0))
            {
                return bad(format!(
                    "statek {id}: złe karty stanu albo żetony na kartach"
                ));
            }
            if ship.attacks_round.len() > MAX_ATTACKS_ROUND
                || ship
                    .attacks_round
                    .iter()
                    .any(|r| !ship_id_ok(r.target, self.next_id))
            {
                return bad(format!("statek {id}: zła historia ataków rundy"));
            }
            if ship.tokens.contains_key(&Token::Lock { target: id }) {
                return bad(format!("statek {id}: namierza sam siebie"));
            }
            if ship
                .tokens
                .keys()
                .any(|t| matches!(t, Token::Lock {target} if !self.lock_target(*target) && self.reserve.ship(*target).is_none()))
            {
                return bad(format!("statek {id}: namierzenie bez celu"));
            }
            let upgrades = ship.card.as_ref().map_or(0, |c| c.upgrades.len());
            if let Some(card) = &ship.card {
                if let Err(e) = card.check() {
                    return bad(format!("statek {id}: {}", e.0));
                }
                if card.size != ship.size {
                    return bad(format!("statek {id}: baza inna niż na karcie"));
                }
            }
            let card_ok = |i: u8| usize::from(i) < upgrades;
            let counters_ok = ship.counters.keys().all(|c| match c {
                Counter::UpgradeCharges(i) => card_ok(*i),
                _ => true,
            });
            let flipped_ok = ship.flipped.iter().all(|i| {
                ship.card
                    .as_ref()
                    .and_then(|c| c.upgrades.get(usize::from(*i)))
                    .is_some_and(|u| u.dual)
            });
            if !counters_ok || !flipped_ok {
                return bad(format!("statek {id}: licznik albo strona karty bez karty"));
            }
        }
        for (i, p) in self.players.iter().enumerate() {
            if let Some(sq) = &p.squad
                && let Err(e) = sq.check()
            {
                return bad(e.0);
            }
            if p.undo.len() > MAX_UNDO {
                return bad(format!("gracz {i}: za długi stos cofania"));
            }
            if p.extras.len() > crate::ability::MAX_EXTRAS
                || p.extras.iter().any(|x| x.program.check().is_err())
            {
                return bad(format!("gracz {i}: złe karty dodatkowe"));
            }
            let mut last = 0;
            for entry in &p.undo {
                if entry.seq <= last || entry.seq > self.seq {
                    return bad(format!("gracz {i}: zły numer wpisu cofania {}", entry.seq));
                }
                last = entry.seq;
                if entry.ops.is_empty() || entry.ops.len() > MAX_UNDO_OPS {
                    return bad(format!(
                        "gracz {i}: zła długość wpisu cofania {}",
                        entry.seq
                    ));
                }
                let author = PlayerId::from_index(i as u8);
                let op_ok = |op: &UndoOp| match op {
                    UndoOp::Pose { from, to, .. } => pose_ok(*from) && pose_ok(*to),
                    UndoOp::Deployed { ship, from, to, .. } => {
                        ship_id_ok(*ship, self.next_id) && pose_ok(*from) && pose_ok(*to)
                    }
                    UndoOp::Spawned { ships, .. } => {
                        !ships.is_empty() && ships.len() <= MAX_SQUAD_SHIPS
                    }
                    // Tarczę zakrywa tylko właściciel statku, więc poprzednia tarcza ma tego
                    // samego właściciela co autor wpisu.
                    UndoOp::Dial { prev, .. } => {
                        prev.is_none_or(|d| d.revealed.is_some() && Some(d.owner) == author)
                    }
                    UndoOp::DialRemoved { dial, .. } => !dial.executed || dial.revealed.is_some(),
                    UndoOp::ShipRound {
                        activated, engaged, ..
                    } => activated.is_some() || engaged.is_some(),
                    UndoOp::Pending { item, index, .. } => {
                        pending_ok(item, self.next_id) && usize::from(*index) <= MAX_PENDING
                    }
                    UndoOp::ShipRemoved { ship, data, .. } => {
                        *ship != 0 && *ship < self.next_id && pose_ok(data.pose)
                    }
                    UndoOp::TokensCleared { tokens, .. } => {
                        !tokens.is_empty()
                            && tokens.len() <= TOKEN_KINDS
                            && tokens
                                .iter()
                                .all(|(t, n)| *n != 0 && !matches!(t, Token::Lock { .. }))
                    }
                    UndoOp::DamageCards { before, after, .. } => {
                        damage_cards_ok(before) && damage_cards_ok(after)
                    }
                    UndoOp::AttackHistory { before, after, .. } => {
                        before.len() <= MAX_ATTACKS_ROUND && after.len() <= MAX_ATTACKS_ROUND
                    }
                    UndoOp::Abilities { before, after } => {
                        abilities_ok(before, self.next_id) && abilities_ok(after, self.next_id)
                    }
                    UndoOp::Attack { before, after } => before
                        .iter()
                        .chain(after)
                        .all(|a| attack_ok(a, self.seq, self.next_id, self.next_roll)),
                    UndoOp::Dice {
                        roll,
                        before,
                        after,
                    } => {
                        *roll != 0
                            && *roll < self.next_roll
                            && before.len() <= usize::from(MAX_DICE)
                            && after.len() <= usize::from(MAX_DICE)
                    }
                    UndoOp::Roll {
                        roll,
                        target,
                        before,
                        after,
                    } => {
                        let ok = |r: &RollResult| outcome_ok(&r.outcome, self.next_id);
                        *roll != 0
                            && *roll < self.next_roll
                            && target <= roll
                            && before.iter().chain(after).all(ok)
                    }
                    UndoOp::HalfPoints { ship } => ship_id_ok(*ship, self.next_id),
                    UndoOp::Caches { before, after } => before.bounded(self) && after.bounded(self),
                    UndoOp::Objectives {
                        round,
                        before,
                        after,
                        ..
                    } => {
                        (2..=crate::rules::mission::LAST_ROUND).contains(round)
                            && before.valid(self.seq)
                            && after.valid(self.seq)
                    }
                    UndoOp::MissionPoint { before, after, .. } => {
                        before.checked_add(1) == Some(*after)
                    }
                    UndoOp::GameEnded { seq } => *seq == entry.seq,
                    UndoOp::Activation { before, after } => before
                        .iter()
                        .chain(after)
                        .all(|a| ship_id_ok(a.ship, self.next_id)),
                    UndoOp::Scenario { from, markers } => markers.valid(*from, self.seq),
                    UndoOp::Reserve { before, after } => {
                        before.bounded(self.next_id) && after.bounded(self.next_id)
                    }
                    UndoOp::BoardChange {
                        ship,
                        before,
                        after,
                    } => {
                        ship_id_ok(*ship, self.next_id)
                            && before != after
                            && before.iter().chain(after).all(|s| {
                                pose_ok(s.pose)
                                    && s.card.as_ref().is_some_and(|c| c.check().is_ok())
                            })
                    }
                    UndoOp::Devices { before, after } => {
                        before.bounded(self.next_id) && after.bounded(self.next_id)
                    }
                    UndoOp::ObstacleRemoved { id, pose } => {
                        crate::rules::obstacle::reserved(*id) && pose_ok(*pose)
                    }
                    UndoOp::ObstacleSelection { before, after } => [before, after]
                        .into_iter()
                        .all(|xs| xs.is_empty() || crate::rules::obstacle::valid_selection(xs)),
                    UndoOp::ObstaclePose { id, from, to, .. }
                    | UndoOp::ObstacleFlipped { id, from, to, .. } => {
                        crate::rules::obstacle::reserved(*id)
                            && from.is_none_or(pose_ok)
                            && pose_ok(*to)
                            && !(from.is_none()
                                && matches!(op, UndoOp::ObstacleFlipped { flipped: false, .. }))
                    }
                    UndoOp::SatellitePlaced { index, seq } => {
                        (1..=4).contains(index) && *seq == entry.seq
                    }
                    UndoOp::Scrambled {
                        satellite,
                        before,
                        seq,
                    } => {
                        *satellite < 3
                            && *seq == entry.seq
                            && before.is_none_or(|(_, s)| s > 0 && s < *seq)
                    }
                    UndoOp::ManualBatch { rows, before } => {
                        entry.ops.len() == 1
                            && !rows.is_empty()
                            && rows.len() <= crate::manual::MAX_ROWS
                            && before.bounded(self)
                    }
                    UndoOp::ManualBoundary => entry.ops.len() == 1,
                    UndoOp::Conceded => {
                        entry.ops.len() == 1
                            && self.mission.finished()
                            && crate::rules::mission::conceded(self).is_some()
                    }
                    _ => true,
                };
                if !entry.ops.iter().all(op_ok) {
                    return bad(format!("gracz {i}: zły wpis cofania {}", entry.seq));
                }
            }
        }
        let mut last_seq = 0;
        for line in &self.chat {
            if line.seq == 0 || line.seq > self.seq || line.seq < last_seq {
                return bad(format!("czat: zły numer wpisu {}", line.seq));
            }
            last_seq = line.seq;
            if line.text.trim().is_empty() || line.text.len() > MAX_CHAT_LEN {
                return bad(format!("czat: zły tekst we wpisie {}", line.seq));
            }
        }
        for (&ship, dial) in &self.dials {
            match self.ships.get(&ship) {
                Some(s) if s.owner == dial.owner => {}
                _ => return bad(format!("tarcza statku {ship} bez statku właściciela")),
            }
            if dial.executed && dial.revealed.is_none() {
                return bad(format!("tarcza statku {ship} wykonana bez odsłonięcia"));
            }
        }
        let id_ok = |id: RollId| id != 0 && id < self.next_roll;
        let mut active_mission = false;
        let mut campaign_history = crate::rules::mission::campaign::History::default();
        for (&id, r) in &self.roll_results {
            if !id_ok(id) {
                return bad(format!("wynik rzutu {id} poza zakresem"));
            }
            if !outcome_ok(&r.outcome, self.next_id) {
                return bad(format!("wynik rzutu {id}: zły wynik"));
            }
            if matches!(r.outcome, RollOutcome::ProtonShot { .. })
                && !crate::rules::mission::yavin::valid_shot(self, id, r)
            {
                return bad(format!("niespójny strzał w misji {id}"));
            }
            if matches!(r.outcome, RollOutcome::MissionStrike { .. })
                && !campaign_history.accept(self, id, r)
            {
                return bad(format!("niespójna akcja kampanii {id}"));
            }
            if let RollOutcome::Mission {
                scenario, active, ..
            } = r.outcome
            {
                if r.owner != PlayerId::Host
                    || active_mission
                    || (active && scenario != self.mission.scenario)
                {
                    return bad(format!("niespójne losowanie misji {id}"));
                }
                active_mission = active;
            }
        }
        if let Some(a) = &self.attack
            && !attack_ok(a, self.seq, self.next_id, self.next_roll)
        {
            return bad("zły stan ataku".into());
        }
        if !abilities_ok(&self.abilities, self.next_id) || !self.abilities.repair_valid(self) {
            return bad("zły stan silnika zdolności".into());
        }
        if self.pending.len() > MAX_PENDING {
            return bad("za dużo zobowiązań".into());
        }
        if let Some(p) = self.pending.iter().find(|p| !pending_ok(p, self.next_id)) {
            return bad(format!("zobowiązanie statku {} poza zakresem", p.ship));
        }
        // Rzut wykonuje właściciel statku (statek zdjęty ze stołu zabiera swoje zobowiązania,
        // krok 10c.2); wybór może należeć do drugiego gracza (zagłuszenie, krok 12a).
        if let Some(p) = self.pending.iter().find(|p| {
            matches!(p.kind, PendingKind::Roll { .. })
                && self.ships.get(&p.ship).is_some_and(|s| s.owner != p.owner)
        }) {
            return bad(format!("zobowiązanie statku {} u innego gracza", p.ship));
        }
        for (i, (&id, p)) in self.rolls.iter().enumerate() {
            if !id_ok(id) || self.roll_results.contains_key(&id) {
                return bad(format!("rzut w toku {id} poza zakresem albo już ujawniony"));
            }
            if self.rolls.values().skip(i + 1).any(|q| q.owner == p.owner) {
                return bad(format!("gracz {:?} ma kilka rzutów w toku", p.owner));
            }
            let spec_ok = match &p.spec {
                RollSpec::Dice { count, .. } | RollSpec::Ability { count, .. } => {
                    (1..=MAX_DICE).contains(count)
                }
                RollSpec::Index { n } => *n >= 1,
                RollSpec::FirstPlayer => true,
                RollSpec::ProtonShot { ship, focus } => {
                    p.owner == PlayerId::Host
                        && self.rolls.len() == 1
                        && crate::rules::mission::yavin::check_shot(self, *ship, *focus).is_ok()
                }
                RollSpec::MissionStrike { ship, focus } => {
                    p.owner == PlayerId::Host
                        && self.rolls.len() == 1
                        && crate::rules::mission::campaign::check_strike(self, *ship, *focus)
                            .is_ok()
                }
                RollSpec::Mission => {
                    p.owner == PlayerId::Host
                        && self.phase == Phase::Setup
                        && self.first_player.is_none()
                        && self.rolls.len() == 1
                        && !self.obstacles.started()
                }
                RollSpec::Attack { count } | RollSpec::Defense { count } => {
                    (1..=crate::rules::MAX_ATTACK_DICE).contains(count)
                }
                // Obrażenia ataku (krok `Damage`) mogą być 0/0 (pudło).
                RollSpec::Damage { ship, hits, crits } => {
                    let n = u16::from(*hits) + u16::from(*crits);
                    let in_attack = self
                        .attack
                        .as_ref()
                        .is_some_and(|a| a.step == AttackStep::Damage && a.defender == *ship);
                    let min = u16::from(!in_attack);
                    ship_id_ok(*ship, self.next_id) && (min..=u16::from(MAX_DICE)).contains(&n)
                }
                RollSpec::ExposeDamage { ship } => ship_id_ok(*ship, self.next_id),
                RollSpec::FriendlyOverlap { ship } => {
                    crate::rules::activation::owes_roll(self, *ship, p.owner)
                }
                // Krok 12b.3: przerzut w ataku (cel liczony z `attack`, maska do 16 kości).
                RollSpec::ModReroll { dice, .. } => {
                    self.attack.is_some()
                        && !dice.is_empty()
                        && dice.windows(2).all(|w| w[0] < w[1])
                        && dice.iter().all(|&d| d < MAX_DICE)
                }
                RollSpec::Reroll { of, dice } => match self.roll_results.get(of) {
                    Some(RollResult {
                        owner,
                        outcome: RollOutcome::Dice { faces, .. },
                    }) => {
                        *owner == p.owner
                            && *of < id
                            && !dice.is_empty()
                            && dice.windows(2).all(|w| w[0] < w[1])
                            && dice.iter().all(|&d| usize::from(d) < faces.len())
                    }
                    _ => false,
                },
            };
            if !spec_ok {
                return bad(format!("rzut w toku {id}: zły opis"));
            }
        }
        Ok(())
    }

    /// Kanoniczne bajty stanu (postcard).
    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("serializacja GameState nie może się nie udać")
    }
}

/// Stan silnika zdolności w limitach (krok P.13.1): długości list, identyfikatory statków,
/// programy ramek (te same limity co `CardProgram::check`).
fn abilities_ok(rt: &AbilityRuntime, next_id: ObjectId) -> bool {
    use crate::rules::ability::{MAX_MOMENTS, MAX_QUEUE, MAX_RUNS, MAX_USED, Wait};
    let id = |s: ObjectId| ship_id_ok(s, next_id);
    let last = rt.runs.len().saturating_sub(1);
    // Czekać może tylko wierzch stosu, a czekanie musi pasować do ramki (recenzja P.13.1:
    // stan z sieci albo zapisu nie może doprowadzić do paniki przy wejściu gracza).
    let wait_ok = rt.runs.iter().enumerate().all(|(i, f)| match &f.wait {
        None => true,
        Some((_, w)) => {
            // Pod wyborem celów karty „Action:” nadal czeka jej uprawnienie.
            // Rezygnacja z celów przywraca graczowi ten sam wybór akcji.
            let granting = matches!(w, Wait::Action { ship, .. } if i + 1 == last
                && rt.runs[last].src.ship == *ship
                && rt.runs[last].root
                && ((!rt.runs[last].started && matches!(rt.runs[last].wait, Some((_, Wait::Targets))))
                    // Wybór wariantu akcji (np. Extreme Maneuvers) zachowuje
                    // uprawnienie do chwili faktycznej próby wykonania.
                    || (rt.runs[last].started
                        && matches!(rt.runs[last].wait, Some((_, Wait::Action { ship: target, .. })) if target == *ship)
                        && usize::from(rt.runs[last].pc).checked_sub(rt.runs[last].cost.len()).is_some_and(|pc| {
                            matches!(rt.runs[last].steps.get(pc), Some(crate::ability::Step::GrantAction { .. }))
                        }))));
            (i == last || granting || matches!(w, Wait::Attack { .. } | Wait::Expose { .. } | Wait::DiceReview { .. } | Wait::StartingDamage { .. } | Wait::MoveReview { .. }))
                && match w {
                    Wait::Inspect{ship,n,..} => id(*ship) && *n>0 && usize::from(f.pc).checked_sub(f.cost.len()).is_some_and(|pc| {
                        matches!(f.steps.get(pc), Some(crate::ability::Step::InspectDamage(_)))
                    }),
                    Wait::DealFaceup{ship,n,..} => id(*ship) && (1..=33).contains(n) && usize::from(f.pc).checked_sub(f.cost.len()+1).is_some_and(|pc| {
                        matches!(f.steps.get(pc), Some(crate::ability::Step::DealFacedown(_)))
                    }),
                    Wait::ShowDial{ship} | Wait::GuessDial{ship} | Wait::Recommit{ship}=> id(*ship) && usize::from(f.pc).checked_sub(f.cost.len()).is_some_and(|pc| {
                        use crate::ability::Step;
                        matches!((w,f.steps.get(pc)),(Wait::ShowDial{..},Some(Step::ShowDial|Step::InspectDial(_))) | (Wait::GuessDial{..},Some(Step::GuessDial(_))) | (Wait::Recommit{..},Some(Step::ResetOnMatch(_))))
                    }),
                    Wait::MoveReview{ship,obstacle} => id(*ship) && *ship==f.src.ship && f.ctx.obstacle==*obstacle
                        && (obstacle.is_some() || f.ctx.maneuver.is_some_and(|m| m.full && m.difficulty==crate::squad::Difficulty::Red))
                        && usize::from(f.pc).checked_sub(f.cost.len()).is_some_and(|pc| matches!(f.steps.get(pc), Some(crate::ability::Step::ReviewMotion))),
                    Wait::DiceReview { ship, rerolled,.. } => id(*ship) && !f.ctx.rolled.is_empty()
                        && rerolled.is_none_or(|i| f.ctx.device_reviewer.is_some() && usize::from(i)<f.ctx.rolled.len())
                        && usize::from(f.pc).checked_sub(f.cost.len()).is_some_and(|pc| {
                            matches!(f.steps.get(pc), Some(crate::ability::Step::Roll { .. } | crate::ability::Step::RollBy { .. }))
                        }),
                    Wait::StartingDamage{ship}=> id(*ship) && *ship==f.src.ship && f.src.card==crate::signal::CardSlot::ShipAbility
                        && usize::from(f.pc).checked_sub(f.cost.len()).is_some_and(|pc|matches!(f.steps.get(pc),Some(crate::ability::Step::DealFacedown(crate::ability::ShipRef::This)))),
                    Wait::DevicePosition(kind) => usize::from(f.pc).checked_sub(f.cost.len()).is_some_and(|pc| {
                        match f.steps.get(pc) {
                            Some(crate::ability::Step::PlaceProbe) => *kind == crate::geometry::device::DeviceKind::Drk1,
                            Some(crate::ability::Step::Drop{kind:b,..}) => *b == *kind && kind.is_bomb(),
                            Some(crate::ability::Step::DropEquipment(_)) => kind.is_bomb(),
                            _=>false,
                        }
                    }),
                    Wait::Targets => f.root && !f.targets.is_empty(),
                    Wait::Token { ship, left, .. } => *left > 0 && id(*ship),
                    Wait::Option(o) => !o.is_empty(),
                    Wait::Card { ship, cards } => id(*ship) && !cards.is_empty(),
                    Wait::Ships(_) | Wait::YesNo(_) | Wait::Number(_) => true,
                    Wait::Action { ship, .. } => id(*ship),
                    Wait::Roll { count, .. } => (1..=MAX_DICE).contains(count),
                    Wait::Damage {
                        ship, hits, crits, ..
                    } => id(*ship) && u16::from(*hits) + u16::from(*crits) <= u16::from(MAX_DICE),
                    Wait::Expose { ship, left, .. } => id(*ship) && *left > 0,
                    Wait::Repair { ship, what, .. } => id(*ship)
                        && usize::from(f.pc).checked_sub(f.cost.len()).is_some_and(|pc| {
                            matches!(f.steps.get(pc), Some(crate::ability::Step::Repair { what: sel, .. }) if sel == what)
                        }),
                    Wait::PayCard { ship, cards, .. } => id(*ship) && !cards.is_empty(),
                    // Krok P.13.3.
                    Wait::Dice { face, count } => {
                        use crate::ability::{Cost, Step};
                        let pc = usize::from(f.pc);
                        (1..=MAX_DICE).contains(count) && match f.cost.get(pc) {
                            Some(Cost::DieResult(want, n)) => face == want && count == n,
                            Some(_) => false,
                            None => match f.steps.get(pc - f.cost.len()) {
                                Some(Step::DiceChange { from, .. } | Step::DiceCancel { face: from, .. }) => face == from,
                                Some(Step::SharedToken(_, from)) => face == from && *count == 1,
                                _ => false,
                            },
                        }
                    }
                    Wait::Reroll { min, max, faces, .. } => {
                        min <= max && *max > 0 && faces.len() <= crate::ability::MAX_LIST
                    }
                    Wait::Attack { ship, target, .. } => id(*ship) && target.is_none_or(id),
                    Wait::Illicit{reveal}=>rt.illicit.contains_key(&f.src.ship)==*reveal
                       && usize::from(f.pc).checked_sub(f.cost.len()).is_some_and(|pc|matches!((reveal,f.steps.get(pc)),
                         (false,Some(crate::ability::Step::StashIllicit))|(true,Some(crate::ability::Step::RevealIllicit)))),
                    Wait::Special { ship, .. } => id(*ship),
                }
        }
    });
    wait_ok
        && rt.timed.len() <= crate::rules::ability::MAX_TIMED
        && rt.delayed.len() <= crate::rules::ability::MAX_TIMED
        && rt.timed.iter().all(|t| id(t.ship))
        && rt.queue.len() <= MAX_QUEUE
        && rt
            .queue
            .iter()
            .all(|q| id(q.src.ship) && q.ctx.device_reviewer.is_none_or(id))
        && crate::rules::ability::equipment::valid(rt, next_id)
        && rt.illicit.keys().all(|ship| id(*ship))
        && rt.tractored_this_round.iter().copied().all(id)
        && rt.runs.len() <= MAX_RUNS
        && rt
            .damage_review
            .as_ref()
            .is_none_or(|r| r.valid(next_id, rt.runs.last()))
        && rt.moments.len() <= MAX_MOMENTS
        && rt.used.len() <= MAX_USED
        && rt.runs.iter().all(|f| {
            id(f.src.ship)
                && f.ctx.device_reviewer.is_none_or(id)
                && f.ctx.targets.len() <= crate::ability::MAX_LIST
                && f.ctx
                    .targets
                    .iter()
                    .flatten()
                    .all(|s| id(*s) || crate::rules::obstacle::reserved(*s))
                && f.each.len() <= usize::from(crate::ability::MAX_PICK)
                && f.cost.len() <= crate::ability::MAX_LIST
                && f.steps.len() <= crate::ability::MAX_LIST
                && f.targets.len() <= crate::ability::MAX_TARGETS
                && usize::from(f.pc) <= f.cost.len() + f.steps.len()
        })
        && rt.moments.iter().all(|m| {
            id(m.subject)
                && m.other.is_none_or(id)
                && m.carrier_locks.len() <= usize::from(crate::ability::MAX_PICK)
                && m.carrier_locks
                    .iter()
                    .all(|&s| id(s) || crate::rules::obstacle::reserved(s))
                && m.carrier_locks.windows(2).all(|pair| pair[0] < pair[1])
                && m.crossed.len() <= usize::from(crate::ability::MAX_PICK)
                && m.crossed.iter().all(|&s| id(s) && s != m.subject)
                && m.crossed.windows(2).all(|pair| pair[0] < pair[1])
                && m.destroyed
                    .is_none_or(|s| s == m.subject || Some(s) == m.other)
                && (m.destroyed_for.is_empty() || m.destroyed == Some(m.subject))
                && m.destroyed_for.iter().all(|src| id(src.ship))
        })
        && rt.used.iter().all(|u| id(u.src.ship))
}

/// Identyfikator statku z zakresu `1..next_id` (statek mógł już zejść ze stołu).
fn ship_id_ok(id: ObjectId, next_id: ObjectId) -> bool {
    id != 0 && id < next_id
}

/// Wynik rzutu spójny: kości z zakresu i ze ścianek koloru, indeks poniżej `n`, karty
/// uszkodzeń z limitu.
fn outcome_ok(outcome: &RollOutcome, next_id: ObjectId) -> bool {
    match outcome {
        // Krok P.13.3: wydanie i anulowanie wyniku usuwa kość (może nie zostać żadna).
        RollOutcome::Dice { color, faces } => {
            faces.len() <= usize::from(MAX_DICE) && faces.iter().all(|f| color.has_face(*f))
        }
        RollOutcome::Index { n, value } => *n != 0 && value < n,
        RollOutcome::ProtonShot { ship, faces, .. }
        | RollOutcome::MissionStrike { ship, faces, .. } => {
            ship_id_ok(*ship, next_id)
                && faces.len() == crate::rules::mission::campaign::DICE
                && faces.iter().all(|f| DieColor::Red.has_face(*f))
        }
        RollOutcome::Mission { scenario, draw, .. } => {
            *draw > 0 && crate::rules::mission::XWA_MISSIONS.contains(scenario)
        }
        RollOutcome::FirstPlayer { host, guest, .. } => first_player_faces_ok(host, guest),
        RollOutcome::Damage { ship, cards, .. } => {
            ship_id_ok(*ship, next_id) && damage_cards_ok(cards)
        }
        RollOutcome::Exposed { ship, card, .. } => {
            ship_id_ok(*ship, next_id) && card.is_none_or(|c| usize::from(c) < MAX_DAMAGE_CARDS)
        }
    }
}

/// Kości rzutu o pierwszego gracza: tyle samo u obu, pełne próby po 3, ścianki kości ataku.
fn first_player_faces_ok(host: &[DieFace], guest: &[DieFace]) -> bool {
    let max = usize::from(crate::fair::FIRST_PLAYER_ATTEMPTS) * 3;
    host.len() == guest.len()
        && host.len().is_multiple_of(3)
        && (3..=max).contains(&host.len())
        && host.iter().chain(guest).all(|f| DieColor::Red.has_face(*f))
}

/// Zobowiązanie wskazuje identyfikator statku z zakresu `1..next_id` (statek mógł już zejść
/// ze stołu).
fn pending_ok(p: &Pending, next_id: ObjectId) -> bool {
    p.ship != 0 && p.ship < next_id
}

pub(crate) fn pose_ok(p: Pose) -> bool {
    (0..FULL_TURN).contains(&p.heading)
        && (-POSE_LIMIT..=POSE_LIMIT).contains(&p.x)
        && (-POSE_LIMIT..=POSE_LIMIT).contains(&p.y)
}

/// Niespójny stan (wynik [`GameState::validate`]); tekst opisuje pierwszą znalezioną wadę.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidState(pub String);

impl fmt::Display for InvalidState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "niespójny stan: {}", self.0)
    }
}

impl std::error::Error for InvalidState {}

/// `blake3(postcard(state))`.
pub fn state_hash(state: &GameState) -> Digest {
    *blake3::hash(&state.to_bytes()).as_bytes()
}
