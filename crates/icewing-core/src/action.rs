//! Akcje (intencje graczy zapisywane w logu), zdarzenia (wynik akcji dla interfejsu) i błędy.
//!
//! Nowe warianty dopisywać tylko na końcu enumów: postcard koduje numer wariantu, więc
//! dopisanie nie zmienia kodowania istniejących akcji.

use core::fmt;

use serde::{Deserialize, Serialize};

use crate::geometry::{ActionMove, BaseSize, Maneuver, MoveError, MoveKind, ObjectId, Pose};
use crate::rules::{AttackDice, ManeuverRun, RuleError, TurretFacing, Weapon};
use crate::signal::CardSlot;
use crate::squad::{Difficulty, Squad};
use crate::state::{
    ActionKind, AttackResult, AttackStep, Counter, DamageCard, DamageKind, DieColor, DieFace,
    Digest, ModSource, Phase, PlayerId, RollId, RollSpec, Secret32, Token, UndoOp,
};

/// Najdłuższa wiadomość czatu w bajtach UTF-8.
pub const MAX_CHAT_LEN: usize = 1000;
/// Najdłuższa etykieta statku w bajtach UTF-8.
pub const MAX_NAME_LEN: usize = 64;
/// Najwięcej wpisów na stosie cofania gracza (najstarsze są usuwane).
pub const MAX_UNDO: usize = 32;
/// Najwięcej odwróceń w jednym wpisie cofania (`UndoEntry::ops`).
///
/// Limit musi mieścić skutki uboczne `NextPhase` przy pełnym stole: wpis nowej rundy ma
/// `Phase`, `FirstPlayer` i po `ShipRound` oraz `DialRemoved` na statek (2 x 16 statków eskadr
/// = 66 pozycji), a automaty fazy końcowej (krok 10c.2) dokładają kolejne na statek. Przy
/// limicie 64 przejście z fazy końcowej przy dwóch pełnych eskadrach było niemożliwe
/// (`TooManyChanges`, recenzja 10c.1). Uwaga dla 10c.2: sprzątanie żetonów zapisywać jedną
/// pozycją na statek (lista żetonów), nie pozycją na żeton.
pub const MAX_UNDO_OPS: usize = 1024;
/// Największa wartość bezwzględna współrzędnej w `SetPose`/`SpawnTestShip` (µm, 10 m).
pub const POSE_LIMIT: i32 = 10_000_000;
/// Najwięcej kości w jednym rzucie.
pub const MAX_DICE: u8 = 16;
/// Najwięcej pozycji w `Action::UseAbility::ops`.
pub const MAX_ABILITY_OPS: usize = 8;

/// Koszt (delta ujemna) albo skutek (dodatnia) zdolności karty, na statku z akcji
/// `UseAbility`. Rdzeń nie zna treści zdolności: akcja niesie skutki już rozwiązane.
/// Nowe warianty tylko na końcu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbilityOp {
    /// Ładunki tej karty: pilot -> `Counter::Charges`, ulepszenie `i` ->
    /// `Counter::UpgradeCharges(i)`.
    CardCharge(i8),
    Force(i8),
    Shields(i8),
    Token {
        token: Token,
        delta: i8,
    },
    /// Obrót karty (tylko ulepszenie dwustronne), jak `FlipCard`.
    Flip,
}

/// Akcja statku z paska akcji albo z karty (`Action::PerformAction`, krok 12a): akcje dające
/// żeton, namierzenie albo ruch. Ręczne ruchy poza paskiem nadal mają `ExecuteActionMove`.
/// Nowe warianty tylko na końcu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShipAction {
    Focus,
    Evade,
    Calculate,
    /// Namierzenie innego statku w zasięgu 0-3.
    Lock {
        target: ObjectId,
    },
    /// Zagłuszenie wrogiego statku w zasięgu 1 (albo 2 w łuku bullseye).
    Jam {
        target: ObjectId,
    },
    /// Wzmocnienie: przód (`aft = false`) albo tył.
    Reinforce {
        aft: bool,
    },
    Cloak,
    /// Przeładowanie: ulepszenie `card` (torpeda, rakieta, urządzenie) odzyskuje 1 ładunek,
    /// statek dostaje żeton rozbrojenia.
    Reload {
        card: u8,
    },
    /// Koordynacja przyjaznego statku w zasięgu 1-2 (jego akcję gracz klika osobno).
    Coordinate {
        target: ObjectId,
    },
    /// Beczka lub dopalacz z paska. Pozostałe szablony odrzuca check_target.
    Reposition(ActionMove),
    Slam(Maneuver),
    /// Akcja obrotu z kosztem koloru, osobno od ręcznego ustawiania wskaźnika.
    RotateArc(TurretFacing),
    /// Próba koordynacji po pomiarze bez legalnego celu. Silnik sprawdza,
    /// czy naprawdę nie można wybrać odbiorcy.
    CoordinateNoTarget,
}

impl ShipAction {
    /// Rodzaj akcji dla zasady "raz na rundę".
    pub const fn kind(self) -> ActionKind {
        match self {
            ShipAction::Focus => ActionKind::Focus,
            ShipAction::Evade => ActionKind::Evade,
            ShipAction::Calculate => ActionKind::Calculate,
            ShipAction::Lock { .. } => ActionKind::Lock,
            ShipAction::Jam { .. } => ActionKind::Jam,
            ShipAction::Reinforce { .. } => ActionKind::Reinforce,
            ShipAction::Cloak => ActionKind::Cloak,
            ShipAction::Reload { .. } => ActionKind::Reload,
            ShipAction::Coordinate { .. } | ShipAction::CoordinateNoTarget => {
                ActionKind::Coordinate
            }
            ShipAction::Reposition(ActionMove::Boost { .. }) => ActionKind::Boost,
            ShipAction::Reposition(_) => ActionKind::BarrelRoll,
            ShipAction::Slam(_) => ActionKind::Slam,
            ShipAction::RotateArc(_) => ActionKind::RotateArc,
        }
    }

    /// Statek, na który akcja jest skierowana (namierzenie, zagłuszenie, koordynacja).
    pub const fn target(self) -> Option<ObjectId> {
        match self {
            ShipAction::Lock { target }
            | ShipAction::Jam { target }
            | ShipAction::Coordinate { target } => Some(target),
            _ => None,
        }
    }
}

/// Akcja gracza. Akcje to intencje: wynik (np. poza po manewrze) liczy reducer u obu graczy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Chat {
        text: String,
    },
    /// Statek testowy bez danych kart (przed etapem 9 i w testach).
    SpawnTestShip {
        owner: PlayerId,
        size: BaseSize,
        pose: Pose,
        name: String,
    },
    /// Ręczne ustawienie pozy obiektu (na razie tylko statki).
    SetPose {
        object: ObjectId,
        pose: Pose,
    },
    /// Manewr z tarczy z kolizjami (ruch częściowy przy najechaniu na statek).
    ExecuteManeuver {
        ship: ObjectId,
        maneuver: Maneuver,
    },
    /// Ruch z akcji (beczka, boost, decloak, adjust); przy kolizji zablokowany.
    ExecuteActionMove {
        ship: ObjectId,
        action_move: ActionMove,
    },
    /// Cofa ostatnią cofalną akcję autora (wpis z jego stosu `PlayerState::undo`), dowolnego
    /// rodzaju. Wpis nieaktualny jest zdejmowany bez zmiany stanu (`Event::Undone.applied`).
    Undo,
    SetCounter {
        ship: ObjectId,
        counter: Counter,
        value: u16,
    },
    AddToken {
        ship: ObjectId,
        token: Token,
    },
    RemoveToken {
        ship: ObjectId,
        token: Token,
    },
    /// Ustawienie fazy i numeru rundy (jawnie, bez wyliczania w reducerze).
    SetPhase {
        phase: Phase,
        round: u16,
    },
    /// Zakrycie tarczy statku (tylko właściciel statku); zastępuje poprzednią tarczę.
    /// `commit` = [`crate::fair::dial_commit`].
    DialCommit {
        ship: ObjectId,
        commit: Digest,
    },
    /// Odsłonięcie tarczy (tylko właściciel); reducer sprawdza zgodność z commitem.
    DialReveal {
        ship: ObjectId,
        maneuver: Maneuver,
        nonce: Secret32,
    },
    /// Krok 1 rzutu (rzucający): `commit` = [`crate::fair::roll_commit`]`(seed_a)`.
    /// Identyfikator rzutu nadaje reducer (`GameState::next_roll`).
    RollCommit {
        spec: RollSpec,
        commit: Digest,
    },
    /// Krok 2 rzutu (tylko przeciwnik rzucającego): jego ziarno.
    RollContribute {
        roll: RollId,
        seed_b: Secret32,
    },
    /// Krok 3 rzutu (rzucający): ujawnienie ziarna; reducer liczy wynik.
    RollReveal {
        roll: RollId,
        seed_a: Secret32,
    },
    /// Ręczna zmiana ścianki kości w ujawnionym rzucie (dowolny gracz; zasady wejdą później).
    SetDieFace {
        roll: RollId,
        die: u8,
        face: DieFace,
    },
    /// Wystawienie eskadry gracza `player` (tylko on sam, raz na partię). Statki stają poza
    /// matą po jego stronie (pozy liczy reducer), z pełnymi licznikami z kart.
    SpawnSquad {
        player: PlayerId,
        squad: Squad,
    },
    /// Obrót karty dwustronnej (ulepszenie o indeksie `card`) na drugą stronę.
    FlipCard {
        ship: ObjectId,
        card: u8,
    },
    /// Przejście do następnej fazy rundy (dowolny gracz), z warunkami z [`crate::rules`].
    NextPhase,
    /// Atak zadeklarowany w fazie walki (właściciel statku) bronią `weapon`; cel: statek
    /// przeciwnika w łuku i zasięgu broni (etap 11, [`crate::rules::declare`]). Rdzeń liczy
    /// kości ataku i obrony (`Event::Engaged::dice`). Brak `weapon` w skrypcie RON = pierwszy
    /// łuk broni głównej (postcard zawsze koduje pole).
    Engage {
        ship: ObjectId,
        target: ObjectId,
        #[serde(default)]
        weapon: Weapon,
    },
    /// Rezygnacja z aktywacji (faza aktywacji) albo z ataku (faza walki); właściciel statku.
    Pass {
        ship: ObjectId,
    },
    /// Manewr z jawnie podanym kolorem (manewry zamienne z kart, ruch jonowy, zmiana koloru
    /// przez kartę); poza kolorem jak `ExecuteManeuver`, z tymi samymi blokadami. `keep_red`
    /// (krok 12b.5): czerwony manewr statku ze stresem nie jest zamieniany na biały prosty 2
    /// (zdolność "execute red maneuvers even while stressed"; interfejs ustawia go tylko dla
    /// manewrów zamiennych karty z `red_while_stressed`); stres +1 jak zwykle.
    ExecuteManeuverAs {
        ship: ObjectId,
        maneuver: Maneuver,
        difficulty: Difficulty,
        #[serde(default)]
        keep_red: bool,
    },
    /// Użycie zdolności karty `card` statku `ship` (tylko właściciel, w każdej fazie): najpierw
    /// koszty (delty ujemne; brak pokrycia = `CannotPay`), potem skutki (liczniki do wartości
    /// startowej z karty, żetony bez granicy). Pusta lista = samo ogłoszenie użycia.
    /// Najwyżej [`MAX_ABILITY_OPS`] pozycji.
    UseAbility {
        ship: ObjectId,
        card: CardSlot,
        ops: Vec<AbilityOp>,
    },
    /// Obrót wskaźnika wieżyczki statku (tylko właściciel, w każdej fazie; statek musi mieć łuk
    /// wieżyczki). Etap 11.
    RotateTurret {
        ship: ObjectId,
        facing: TurretFacing,
    },
    /// Akcja statku (krok 12a; tylko właściciel, w każdej fazie) w kolorze `difficulty` z paska
    /// akcji albo karty (interfejs bierze kolor z danych, jak `ExecuteManeuverAs`): koszt
    /// próby (czerwona: +1 stres, fioletowa: -1 Moc), zapis "wykonana w tej rundzie", skutek.
    PerformAction {
        ship: ObjectId,
        action: ShipAction,
        difficulty: Difficulty,
    },
    /// Rozwiązanie zobowiązania zagłuszenia statku `ship` (wybiera gracz zobowiązania):
    /// zdjęcie zielonego żetonu albo namierzenia `token` i jednego żetonu zagłuszenia.
    /// `None` tylko wtedy, gdy statek nie ma już czego zdjąć (zagłuszenie zostaje).
    ResolveJam {
        ship: ObjectId,
        token: Option<Token>,
    },
    /// Naprawa karty uszkodzeń `card` (indeks w `Ship::damage`) statku `ship` (tylko
    /// właściciel, w każdej fazie; krok 12b.1): karta odkryta -> zakryta, zakryta -> zdjęta
    /// i kadłub +1 (do wartości z karty). Ekonomii akcji silnik tu nie pilnuje (klasa (c)).
    RepairDamage {
        ship: ObjectId,
        card: u8,
    },
    /// "Done" w oknie modyfikacji kości bieżącego ataku (krok 12b.2, decyzja użytkownika
    /// 12b-1): kończy okno gracza, którego statek jest stroną kroku
    /// ([`crate::state::AttackStep`]); także "rzut" zerem kości w kroku rzutu, gdy liczba kości
    /// spadła do 0 po deklaracji. Ostatnie okno obrońcy kończy "Apply damage"
    /// (`RollCommit` z `RollSpec::Damage`), nie ta akcja.
    EndDiceStep,
    /// Klik w żeton albo plakietkę Mocy własnego statku w oknie modyfikacji kości bieżącego
    /// ataku (krok 12b.3, PLAN.md 12b R3; wysyła gracz, którego jest okno): silnik sam zmienia
    /// kości i pobiera koszt ([`crate::rules::can_modify`]); odrzucenie
    /// `RuleError::CannotModify` z powodem. `dice` wskazuje wybraną kość. Skupienie zmienia
    /// wszystkie oczy, jeśli karta nie ogranicza ich liczby. Przerzut z namierzenia idzie
    /// rzutem `RollSpec::ModReroll`, nie tą akcją.
    ModifyDice {
        source: ModSource,
        dice: Vec<u8>,
    },
    /// Klik karty: zdolność `ability` (indeks w `CardProgram::abilities` aktywnej strony karty
    /// `card`) statku `ship`; tylko właściciel, tylko zdolność `May` (krok P.13.1, P-D14 pkt 4).
    /// Silnik sprawdza chwilę, limit, warunek, koszt i cele; odmowa = `AbilityDenied`.
    UseCardAbility {
        ship: ObjectId,
        card: CardSlot,
        ability: u8,
    },
    /// Odpowiedź gracza, na którego czeka wierzchni przebieg zdolności (krok P.13.1).
    AbilityInput {
        input: AbilityInput,
    },
    /// Wybór gospodarza w rozstawieniu.
    SetScenario {
        scenario: crate::rules::mission::Scenario,
    },
    /// Własne punkty za cele tej rundy w trybie ręcznym.
    SetObjectives {
        points: u8,
    },
    PlaceSatellite {
        center: crate::rules::Point,
        /// Orientacja obrysu celu i modelu w milistopniach.
        #[serde(default)]
        heading: i32,
    },
    Scramble {
        ship: ObjectId,
        satellite: u8,
    },
    Transmit {
        ship: ObjectId,
        cache: u8,
    },
    Tow {
        ship: ObjectId,
        cache: u8,
    },
    ForgetKnowledge {
        ship: ObjectId,
    },
    Jettison {
        ship: ObjectId,
    },
    DropCache {
        center: crate::rules::Point,
    },
    /// Trzy różne przeszkody z katalogu, pusta lista wycofuje wybór.
    SelectObstacles {
        xws: Vec<String>,
    },
    /// Wyłożenie lub poprawienie pozycji żetonu w rozstawieniu.
    PlaceObstacle {
        id: ObjectId,
        pose: Pose,
    },
    /// Przy równych najkrótszych liniach preferuj przesłoniętą (RR OBSTRUCTED).
    EngageObstructed {
        ship: ObjectId,
        target: ObjectId,
        #[serde(default)]
        weapon: Weapon,
    },
    /// Cel detonacji wskazuje gracz, który wystawił urządzenie.
    ResolveDevice {
        target: ObjectId,
    },
    RelocateProbe {
        device: ObjectId,
        guide: u8,
        bank: Option<crate::geometry::Direction>,
    },
    PlaceBuoy {
        ship: ObjectId,
        center: crate::rules::Point,
        heading: i32,
    },
    /// None oznacza rezygnację z ruchu tego żetonu (kolejność graczy).
    RelocateTeam {
        device: ObjectId,
        template: Option<crate::geometry::Maneuver>,
    },
    /// Deklaracja w Setup, dokowanie w System lub po najechaniu.
    Dock {
        ship: ObjectId,
        carrier: ObjectId,
    },
    /// Wybór prowadnic i manewru, również przed awaryjnym wypuszczeniem.
    Deploy {
        ship: ObjectId,
        rear: bool,
        maneuver: crate::geometry::Maneuver,
    },
    /// Rezygnacja z awaryjnego startu z niszczonego nosiciela.
    Abandon {
        ship: ObjectId,
    },
    PlaceReserve {
        ship: ObjectId,
        pose: Pose,
    },
    ShareShields {
        carrier: ObjectId,
        count: u16,
    },
    /// Rezygnacja z akcji po wykonaniu manewru. Nie zastępuje manewru.
    SkipAction {
        ship: ObjectId,
    },
    /// Najpierw rozpatrz przeszkodę, potem kolizję ze swoim statkiem.
    ResolveObstacle {
        ship: ObjectId,
    },
    /// Położenie rewersem do góry. PlaceObstacle zachowuje znaczenie awersu
    /// i swój numer w logach wcześniejszych wersji.
    PlaceObstacleFlipped {
        id: ObjectId,
        pose: Pose,
    },
    /// Wykonanie odsłoniętego manewru po zamianach z kart. Gracz wskazuje
    /// tylko wyrównanie. Kierunek, prędkość i kolor wyznacza silnik.
    ExecuteTallon {
        ship: ObjectId,
        offset: crate::geometry::RollOffset,
    },
    /// Cała lista zatwierdzona przez obie strony. Intencje pojedynczych graczy
    /// nie mogą jej wysłać bezpośrednio do sekwencera.
    ManualBatch {
        rows: Vec<crate::manual::ManualRow>,
    },
    ManualRevert {
        of_seq: u64,
    },
    /// Host sequenced both phase votes after the match clock expired.
    FinishTimedRound,
    /// The actor concedes the match to their opponent.
    Concede,
}

impl Action {
    pub fn place_obstacle(id: ObjectId, pose: Pose, flipped: bool) -> Self {
        if flipped {
            Self::PlaceObstacleFlipped { id, pose }
        } else {
            Self::PlaceObstacle { id, pose }
        }
    }
}

/// Wejście gracza dla czekającego przebiegu zdolności (`Action::AbilityInput`, P-D14 pkt 4).
/// Nowe warianty tylko na końcu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbilityInput {
    /// Wskazane statki (cele zdolności, `ChooseShips`), w kolejności wskazania.
    Ships(Vec<ObjectId>),
    /// Wariant `Choose`/`ChooseBy` (indeks).
    Option(u8),
    /// Liczba (`ChooseNumber`).
    Number(u8),
    /// Karta statku (`ChooseCard`).
    Card(CardSlot),
    /// Żeton do zdjęcia albo wydania, gdy pasuje kilka rodzajów.
    Token(Token),
    /// "Then you may": tak.
    Yes,
    /// "Then you may": nie; przy wyborze celów zdolności `May` rezygnacja z całej zdolności.
    No,
    /// Koniec wyboru (na razie jak `No`).
    Done,
    /// Commit tajnej karty (krok P.13.5, Zam Wesell): `rules::cards::secret_commit(xws,
    /// nonce)`; sekret trzyma aplikacja (`*.icesecret`), nie stan.
    Commit(crate::state::Digest),
    /// Odkrycie tajnej karty: klucz i nonce z commitu; niezgodność = odmowa (jak tarcza).
    Reveal {
        xws: String,
        nonce: crate::state::Secret32,
    },
    /// Położenie sondy lub kierunek od środka podstawki do stycznej bomby.
    DevicePosition(crate::geometry::Pose),
    /// Płatność żetonem innego statku w momencie wyboru kosztu.
    SharedToken(ObjectId, Token),
    /// Indeksy kości bieżącego rzutu wybrane do zmiany, anulowania lub wydania wyniku.
    Dice(Vec<u8>),
}

/// Powód odmowy zdolności karty (`ActionError::AbilityDenied`; interfejs pokazuje toast).
/// Nowe warianty tylko na końcu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbilityDeny {
    /// Karta nie ma zdolności o tym indeksie (albo statek nie ma karty).
    NoAbility,
    /// Zdolność obowiązkowa: wykonuje ją silnik, nie klik.
    Mandatory,
    /// Zdolność używa części słownika, której silnik jeszcze nie wykonuje (karta zostaje
    /// ręczna).
    NotImplemented,
    /// Inny przebieg zdolności czeka na wejście gracza.
    Busy,
    /// Nie ta chwila: moment minął albo okno/faza nie jest otwarta ("moment passed").
    NotNow,
    /// Limit użyć wyczerpany.
    Limit,
    /// Warunek zdolności niespełniony.
    Condition,
    /// Koszt nie do pokrycia.
    CannotPay,
    /// Brak legalnego celu.
    NoTarget,
    /// Cel poza zasięgiem albo łukiem.
    OutOfRange,
    /// Cel złej strony (wrogi zamiast przyjaznego albo odwrotnie).
    WrongSide,
    /// Cel nie spełnia innego warunku wyboru (liczba, powtórzenie, warunek celu).
    BadTarget,
    /// Żaden przebieg nie czeka na wejście.
    NoWaitingRun,
    /// Przebieg czeka na drugiego gracza.
    NotYourInput,
    /// Wejście nie pasuje do tego, na co czeka przebieg.
    BadInput,
}

/// Skutek zastosowanej akcji (dla interfejsu i dziennika zdarzeń; nie jest serializowany).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    ChatPosted {
        from: PlayerId,
        seq: u64,
    },
    ShipSpawned {
        ship: ObjectId,
        owner: PlayerId,
    },
    PoseSet {
        object: ObjectId,
        from: Pose,
        to: Pose,
    },
    /// Wynik ruchu; przy `MoveKind::Blocked` `to == from`.
    Moved {
        ship: ObjectId,
        from: Pose,
        to: Pose,
        kind: MoveKind,
        /// Rzeczywisty ruch po uwzględnieniu zamian, również z akcji i kart.
        movement: crate::geometry::Move,
        /// Statki, na które statek najechał.
        bumped: Vec<ObjectId>,
        /// Statki, przez które przebiegł szablon.
        crossed: Vec<ObjectId>,
        /// Przeszkody pod bazą lub szablonem.
        touched: Vec<ObjectId>,
        /// Manewr faktycznie wykonany (po ewentualnej zamianie na biały prosty 2) i jego kolor;
        /// `None` dla ruchu z akcji.
        maneuver: Option<ManeuverRun>,
    },
    /// Wynik `Undo`: zdjęty wpis cofnął akcję z wpisu logu `of_seq` (`applied`) albo był
    /// nieaktualny i nic nie zmienił (`!applied`). `moved` = (statek, poza przed cofnięciem,
    /// poza po cofnięciu), gdy cofnięcie przesunęło statek.
    Undone {
        of_seq: u64,
        ops: Vec<UndoOp>,
        applied: bool,
        moved: Option<(ObjectId, Pose, Pose)>,
    },
    CounterChanged {
        ship: ObjectId,
        counter: Counter,
        from: u16,
        to: u16,
    },
    /// `count` to liczba żetonów po zmianie.
    TokenAdded {
        ship: ObjectId,
        token: Token,
        count: u16,
    },
    TokenRemoved {
        ship: ObjectId,
        token: Token,
        count: u16,
    },
    PhaseChanged {
        phase: Phase,
        round: u16,
    },
    /// `replaced_revealed`: zastąpiono tarczę odsłoniętą i jeszcze niewykonaną.
    DialCommitted {
        ship: ObjectId,
        owner: PlayerId,
        replaced_revealed: bool,
    },
    DialRevealed {
        ship: ObjectId,
        maneuver: Maneuver,
    },
    RollCommitted {
        roll: RollId,
        owner: PlayerId,
        spec: RollSpec,
    },
    RollContributed {
        roll: RollId,
    },
    /// Wynik nowego rzutu kośćmi.
    DiceRolled {
        roll: RollId,
        owner: PlayerId,
        color: DieColor,
        faces: Vec<DieFace>,
    },
    /// Dorzut z karty. Pierwotne kości w `of` zachowują kolejność i wyniki.
    DiceAdded {
        roll: RollId,
        of: RollId,
        owner: PlayerId,
        color: DieColor,
        faces: Vec<DieFace>,
    },
    /// Wynik przerzutu: `faces[i]` to nowa ścianka kości `dice[i]` w rzucie `of`.
    DiceRerolled {
        owner: PlayerId,
        roll: RollId,
        of: RollId,
        dice: Vec<u8>,
        faces: Vec<DieFace>,
    },
    IndexDrawn {
        roll: RollId,
        owner: PlayerId,
        n: u32,
        value: u32,
    },
    DieFaceSet {
        roll: RollId,
        die: u8,
        from: DieFace,
        to: DieFace,
    },
    /// Eskadra wystawiona; `ships` w kolejności z listy (każdy ma też `ShipSpawned`).
    SquadSpawned {
        player: PlayerId,
        ships: Vec<ObjectId>,
    },
    /// Karta obrócona; `side_b` = strona po obrocie.
    CardFlipped {
        ship: ObjectId,
        card: u8,
        side_b: bool,
    },
    /// Rzut o pierwszego gracza ujawniony: kości obu graczy ze wszystkich prób (po 3 na
    /// próbę; remis = kolejna próba) i zwycięzca, który zostaje pierwszym graczem rundy.
    FirstPlayerRolled {
        roll: RollId,
        owner: PlayerId,
        host: Vec<DieFace>,
        guest: Vec<DieFace>,
        winner: PlayerId,
    },
    /// Statek zaatakował statek `target` (deklaracja). `dice`: zasięg i liczba kości ataku
    /// i obrony policzone przez rdzeń (`None` dla statku testowego bez karty).
    Engaged {
        ship: ObjectId,
        target: ObjectId,
        dice: Option<AttackDice>,
    },
    /// Statek spasował aktywację albo atak (`phase` = faza, w której spasował).
    Passed {
        ship: ObjectId,
        phase: Phase,
    },
    /// Nowa runda: znaczniki statków wyzerowane, `dials` tarcz zdjętych ze stołu.
    RoundReset {
        round: u16,
        dials: u16,
    },
    /// Statek zniszczony (kadłub 0) zdjęty ze stołu (`name` = etykieta sprzed zdjęcia).
    ShipDestroyed {
        ship: ObjectId,
        owner: PlayerId,
        name: String,
    },
    /// Faza końcowa zdjęła ze statku żetony okrągłe (żeton i liczba).
    TokensCleared {
        ship: ObjectId,
        tokens: Vec<(Token, u16)>,
    },
    /// Zdolność karty użyta (skutki idą osobnymi zdarzeniami po tym).
    AbilityUsed {
        ship: ObjectId,
        card: CardSlot,
        ops: Vec<AbilityOp>,
    },
    /// Wskaźnik wieżyczki obrócony.
    TurretRotated {
        ship: ObjectId,
        from: TurretFacing,
        to: TurretFacing,
    },
    /// Akcja statku wykonana (koszty i żetony idą osobnymi zdarzeniami po tym).
    ActionPerformed {
        ship: ObjectId,
        action: ShipAction,
        difficulty: Difficulty,
    },
    /// Statek zagłuszony, a ma co zdjąć: gracz `by` musi wybrać żeton (`ResolveJam`).
    Jammed {
        ship: ObjectId,
        by: PlayerId,
    },
    /// Zobowiązanie zagłuszenia rozwiązane (`None`: nie było czego zdjąć).
    JamResolved {
        ship: ObjectId,
        token: Option<Token>,
    },
    /// Ujawniony rzut `RollSpec::Damage` rozpatrzony (krok 12b.1): tarcze zdjęte i karty
    /// rozdane (jak w `RollOutcome::Damage`); liczniki i żetony idą osobnymi zdarzeniami.
    DamageSuffered {
        roll: RollId,
        ship: ObjectId,
        hits: u8,
        crits: u8,
        shields_lost: u16,
        cards: Vec<DamageCard>,
        /// Rozdane karty, które zastąpiły otrzymanie obrażeń.
        replaced: u8,
    },
    /// Karta uszkodzeń `card` odkryta (rzut `ExposeDamage`; jak `RollOutcome::Exposed`:
    /// `card == None` - nie było zakrytej karty, `kind == None` - pula talii pusta, karta
    /// została zakryta). Skutek karty idzie osobnymi zdarzeniami.
    DamageCardExposed {
        roll: RollId,
        ship: ObjectId,
        card: Option<u8>,
        kind: Option<DamageKind>,
    },
    /// Karta uszkodzeń naprawiona (`RepairDamage`): `discarded` = karta zakryta zdjęta (kadłub
    /// +1 osobnym zdarzeniem), inaczej odkryta została zakryta.
    DamageRepaired {
        ship: ObjectId,
        card: u8,
        kind: Option<DamageKind>,
        discarded: bool,
    },
    /// Krok ataku zakończony (`EndDiceStep` statku `ship`): `from` -> `to` (krok 12b.2; `to`
    /// może przeskoczyć rzut zerem kości).
    DiceStepEnded {
        ship: ObjectId,
        from: AttackStep,
        to: AttackStep,
    },
    /// Atak zakończony ujawnieniem rzutu obrażeń obrońcy (krok 12b.2); `result` = wynik
    /// porównania zamrożony przy "Apply damage".
    AttackFinished {
        attacker: ObjectId,
        defender: ObjectId,
        result: AttackResult,
    },
    /// Kości rzutu `roll` zmienione modyfikacją statku `ship` ze źródła `source` (`ModifyDice`,
    /// krok 12b.3): ścianki przed i po; koszt idzie osobnym zdarzeniem (żeton, licznik Mocy).
    DiceModified {
        ship: ObjectId,
        source: ModSource,
        roll: RollId,
        before: Vec<DieFace>,
        after: Vec<DieFace>,
    },
    /// Żeton wydany (modyfikacja kości, koszt zdolności; krok P.13.1). Zdjęcie idzie osobnym
    /// `TokenRemoved`; to zdarzenie mówi tylko, że było wydaniem (moment `TokenSpent`).
    TokenSpent {
        ship: ObjectId,
        token: Token,
    },
    /// Koszt akcji, manewru, modyfikacji lub karty. Zwykła utrata Mocy
    /// ani ręczna korekta licznika nie wywołują zdolności po wydaniu Mocy.
    ForceSpent {
        ship: ObjectId,
        count: u16,
    },
    /// Zdolność karty rozpoczęta (klik albo obowiązek); `action` = kolor, gdy to zdolność
    /// "Action:" (liczy się jako akcja statku).
    AbilityStarted {
        ship: ObjectId,
        card: CardSlot,
        ability: u8,
        owner: PlayerId,
        action: Option<Difficulty>,
    },
    /// Zatwierdzony cel `ChooseBy(Target(...))`, także przy jednym możliwym skutku.
    AbilityTargeted {
        ship: ObjectId,
        card: CardSlot,
        target: ObjectId,
    },
    /// Przebieg zdolności czeka na wejście gracza `who`.
    AbilityWaiting {
        ship: ObjectId,
        card: CardSlot,
        ability: u8,
        who: PlayerId,
    },
    /// Przebieg zdolności zakończony (`cancelled`: bez skutku, np. rezygnacja przy celach albo
    /// obowiązek bez legalnego celu).
    AbilityFinished {
        ship: ObjectId,
        card: CardSlot,
        ability: u8,
        cancelled: bool,
    },
    /// Zdolność pominięta z braku miejsca (kolejka obowiązków albo stos przebiegów pełny);
    /// karta zostaje do rozpatrzenia ręcznego.
    AbilityOverflow {
        ship: ObjectId,
        card: CardSlot,
        ability: u8,
    },
    /// Skutek akcji z karty bez wykonania akcji (`Step::Perform`, krok P.13.2): koordynacja,
    /// zagłuszenie; moment `Coordinated`/`Jammed` jak przy akcji.
    ActionEffect {
        ship: ObjectId,
        action: ShipAction,
    },
    /// Karta stanu przypisana (`assigned`) albo zdjęta ze statku (krok P.13.2).
    ConditionChanged {
        ship: ObjectId,
        xws: String,
        assigned: bool,
    },
    /// Żetony na karcie statku po zmianie (krok P.13.2).
    CardTokensChanged {
        ship: ObjectId,
        card: CardSlot,
        tokens: Vec<(Token, u16)>,
        /// Przybył co najmniej jeden żeton lub bezpiecznik na karcie.
        added: bool,
    },
    ScenarioSet {
        scenario: crate::rules::mission::Scenario,
    },
    ObjectivesScored {
        player: PlayerId,
        round: u16,
        points: u8,
    },
    GameEnded {
        winner: Option<PlayerId>,
        scores: [u16; 2],
    },
    ShipFled {
        ship: ObjectId,
        owner: PlayerId,
        name: String,
    },
    SatellitePlaced {
        index: u8,
        center: crate::rules::Point,
    },
    Scrambled {
        ship: ObjectId,
        satellite: u8,
    },
    ScrambleFailed {
        ship: ObjectId,
    },
    CacheAction {
        ship: ObjectId,
        cache: u8,
        transmitted: bool,
        success: bool,
    },
    KnowledgeDiscarded {
        ship: ObjectId,
    },
    CacheJettisoned {
        ship: ObjectId,
        cache: u8,
    },
    CacheDropped {
        cache: u8,
        center: crate::rules::Point,
    },
    ObstaclesSelected {
        player: PlayerId,
        xws: Vec<String>,
    },
    DevicePlaced {
        ship: ObjectId,
        device: crate::rules::devices::Device,
        launch: bool,
    },
    DeviceDetonated {
        device: crate::rules::devices::Device,
    },
    FuseChanged {
        device: ObjectId,
        from: u8,
        fuses: u8,
    },
    BombEffect {
        ship: ObjectId,
        owner: PlayerId,
    },
    ObstacleRemoved {
        obstacle: ObjectId,
    },
    PlacedObstacleRemoved {
        device: crate::rules::devices::Device,
    },
    Decloaked {
        ship: ObjectId,
    },
    FacedownDealt {
        ship: ObjectId,
    },
    FaceupDealt {
        ship: ObjectId,
        kind: DamageKind,
    },
    ObstaclePlaced {
        player: PlayerId,
        id: ObjectId,
        pose: Pose,
    },
    RemoteRelocated {
        device: ObjectId,
        pose: Pose,
    },
    RemoteDestroyed {
        device: ObjectId,
    },
    Docked {
        ship: ObjectId,
        carrier: ObjectId,
    },
    DeployedFrom {
        ship: ObjectId,
        carrier: ObjectId,
        emergency: bool,
        success: bool,
    },
    EmergencySelected {
        ship: ObjectId,
    },
    SecretRevealedAtEnd {
        ship: ObjectId,
    },
    ReservePlaced {
        ship: ObjectId,
    },
    Withdrew {
        ship: ObjectId,
    },
    ShieldsShared {
        carrier: ObjectId,
        count: u16,
    },
    /// Odkryty wybór uszkodzenia pilota na karcie stanu.
    PilotDamageSelected {
        ship: ObjectId,
        kind: crate::state::DamageKind,
    },
    /// Legalna próba, np. zablokowany dopalacz, zużywa akcję.
    ActionFailed {
        ship: ObjectId,
        action: ShipAction,
        difficulty: Difficulty,
    },
    /// Ukończony ruch z karty (nie jest akcją).
    CardMove {
        ship: ObjectId,
        action: ShipAction,
        source: crate::signal::CardSlot,
    },
    ReviewingDamage {
        ship: ObjectId,
    },
    /// Usunięcie żetonu przez zdolność, bez detonacji i bez zniszczenia zdalnego.
    DeviceRemoved {
        device: crate::rules::devices::Device,
    },
    /// Żeton z bezpośredniego skutku przeszkody po ruchu statku.
    ObstacleToken {
        ship: ObjectId,
        token: Token,
    },
    ManeuverSkipped {
        ship: ObjectId,
    },
    ActionSkipped {
        ship: ObjectId,
    },
    MissionDrawn {
        roll: RollId,
        scenario: crate::rules::mission::Scenario,
        draw: u32,
    },
    ManualApplied {
        rows: Vec<crate::manual::ManualRow>,
        /// Ostatnie wykonane szablony. Zdarzenie powstaje dopiero przy zapisie.
        templates: crate::manual::PlayedTemplates,
        /// Cofnięcie wspólnego wpisu, wiersze pochodzą z oryginalnej listy.
        reversed: Option<u64>,
    },
}

/// Akcja błędna formalnie; stan się nie zmienia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionError {
    /// Nie ma obiektu o tym identyfikatorze.
    UnknownObject(ObjectId),
    /// Ruch niewykonalny dla tej bazy albo parametrów.
    Move(MoveError),
    /// Stos cofania gracza jest pusty.
    NothingToUndo(PlayerId),
    /// Statek nie ma takiego żetonu.
    TokenMissing { ship: ObjectId, token: Token },
    /// Licznik żetonu osiągnął maksimum `u16`.
    TooManyTokens { ship: ObjectId, token: Token },
    /// Cel namierzenia nie istnieje albo jest tym samym statkiem.
    InvalidLockTarget(ObjectId),
    /// Pusty tekst czatu.
    EmptyText,
    /// Tekst dłuższy niż limit (długość i limit w bajtach).
    TextTooLong { len: u32, max: u32 },
    /// Poza z kątem spoza 0..360000 albo współrzędną spoza [`POSE_LIMIT`].
    PoseOutOfRange,
    /// Wyczerpane identyfikatory obiektów.
    IdsExhausted,
    /// Gracz nie jest właścicielem statku (tarcze).
    NotOwner(ObjectId),
    /// Statek nie ma zakrytej tarczy.
    NoDial(ObjectId),
    /// Tarcza jest już odsłonięta.
    DialAlreadyRevealed(ObjectId),
    /// Manewr i nonce nie pasują do commitu tarczy.
    DialMismatch(ObjectId),
    /// Nie ma rzutu o tym identyfikatorze.
    UnknownRoll(RollId),
    /// Gracz ma niedokończony rzut i nie może zacząć kolejnego.
    RollPending(RollId),
    /// Ten krok rzutu należy do drugiego gracza.
    WrongRollPlayer(RollId),
    /// Krok rzutu w złej kolejności (np. ujawnienie przed wkładem przeciwnika).
    RollOutOfOrder(RollId),
    /// Ziarno nie pasuje do commitu rzutu.
    RollMismatch(RollId),
    /// Niepoprawny opis rzutu (liczba kości, `n`, indeksy przerzutu).
    InvalidRollSpec,
    /// Nie ma kości o tym numerze w rzucie albo rzut nie jest rzutem kośćmi.
    InvalidDie { roll: RollId, die: u8 },
    /// Kość tego koloru nie ma takiej ścianki.
    FaceNotOnDie { roll: RollId, face: DieFace },
    /// Eskadra niezgodna z limitami (liczba statków, klucze, teksty).
    InvalidSquad,
    /// Gracz ma już eskadrę na stole.
    SquadAlreadyPlaced(PlayerId),
    /// Eskadrę wystawia tylko jej gracz.
    NotYourSquad(PlayerId),
    /// Statek nie ma ulepszenia o tym indeksie.
    UnknownCard { ship: ObjectId, card: u8 },
    /// Karta nie jest dwustronna.
    NotDual { ship: ObjectId, card: u8 },
    /// Akcja niezgodna z przebiegiem rundy ([`crate::rules::validate`]).
    Rule(RuleError),
    /// Cel ataku nie jest statkiem przeciwnika.
    InvalidTarget(ObjectId),
    /// Akcja przekroczyłaby limit wpisu cofania lub kolejki zobowiązań.
    TooManyChanges,
    /// Koszt zdolności nie do pokrycia; stan bez zmian.
    CannotPay { ship: ObjectId },
    /// Niepoprawna zdolność: za dużo pozycji, obrót karty pilota albo statek bez karty pilota.
    InvalidAbility,
    /// Cel akcji statku nie spełnia jej warunku (zagłuszenie: statek przeciwnika; koordynacja:
    /// inny własny statek).
    InvalidActionTarget(ObjectId),
    /// Gracz nie ma zobowiązania zagłuszenia tego statku.
    NoJamChoice { ship: ObjectId },
    /// Tego żetonu nie da się zdjąć zagłuszeniem (nie ma go, nie jest zielony ani namierzeniem,
    /// albo `None`, choć statek ma co zdjąć).
    InvalidJamChoice { ship: ObjectId },
    /// Przeładowanie: karta nie jest torpedą, rakietą ani urządzeniem albo ma pełne ładunki.
    CannotReload { ship: ObjectId, card: u8 },
    /// Statek nie ma karty uszkodzeń o tym indeksie (`RepairDamage`).
    UnknownDamageCard { ship: ObjectId, card: u8 },
    /// Statek nie ma zakrytej karty uszkodzeń do odkrycia (`RollSpec::ExposeDamage`).
    NoFacedownDamage { ship: ObjectId },
    /// Zdolność karty odrzucona (`UseCardAbility`, `AbilityInput`; krok P.13.1) z powodem.
    AbilityDenied { reason: AbilityDeny },
    /// Po pomiarze koordynacji jest przynajmniej jeden legalny cel.
    CoordinateTargetRequired,
    /// Numer wiersza liczony od jednego. Zero oznacza problem całej operacji.
    Manual {
        row: u16,
        problem: crate::manual::ManualProblem,
    },
}

impl From<RuleError> for ActionError {
    fn from(e: RuleError) -> Self {
        ActionError::Rule(e)
    }
}

impl From<MoveError> for ActionError {
    fn from(e: MoveError) -> Self {
        ActionError::Move(e)
    }
}

impl fmt::Display for ActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActionError::UnknownObject(id) => write!(f, "nie ma obiektu {id}"),
            ActionError::Move(e) => write!(f, "ruch niewykonalny: {e:?}"),
            ActionError::NothingToUndo(p) => {
                write!(f, "gracz {} nie ma czego cofnąć", p.index() + 1)
            }
            ActionError::TokenMissing { ship, token } => {
                write!(f, "statek {ship} nie ma żetonu {token:?}")
            }
            ActionError::TooManyTokens { ship, token } => {
                write!(f, "statek {ship} ma za dużo żetonów {token:?}")
            }
            ActionError::InvalidLockTarget(id) => write!(f, "niepoprawny cel namierzenia {id}"),
            ActionError::EmptyText => write!(f, "pusty tekst"),
            ActionError::TextTooLong { len, max } => {
                write!(f, "tekst za długi ({len} B, limit {max} B)")
            }
            ActionError::PoseOutOfRange => write!(f, "poza poza dozwolonym zakresem"),
            ActionError::IdsExhausted => write!(f, "wyczerpane identyfikatory obiektów"),
            ActionError::NotOwner(id) => write!(f, "statek {id} należy do drugiego gracza"),
            ActionError::NoDial(id) => write!(f, "statek {id} nie ma zakrytej tarczy"),
            ActionError::DialAlreadyRevealed(id) => {
                write!(f, "tarcza statku {id} jest już odsłonięta")
            }
            ActionError::DialMismatch(id) => {
                write!(f, "odsłonięta tarcza statku {id} nie zgadza się z commitem")
            }
            ActionError::UnknownRoll(r) => write!(f, "nie ma rzutu {r}"),
            ActionError::RollPending(r) => write!(f, "niedokończony rzut {r}"),
            ActionError::WrongRollPlayer(r) => {
                write!(f, "ten krok rzutu {r} należy do drugiego gracza")
            }
            ActionError::RollOutOfOrder(r) => write!(f, "krok rzutu {r} w złej kolejności"),
            ActionError::RollMismatch(r) => {
                write!(f, "ziarno rzutu {r} nie zgadza się z commitem")
            }
            ActionError::InvalidRollSpec => write!(f, "niepoprawny opis rzutu"),
            ActionError::InvalidDie { roll, die } => {
                write!(f, "rzut {roll} nie ma kości {die}")
            }
            ActionError::FaceNotOnDie { roll, face } => {
                write!(f, "kość w rzucie {roll} nie ma ścianki {face:?}")
            }
            ActionError::InvalidSquad => write!(f, "niepoprawna eskadra"),
            ActionError::SquadAlreadyPlaced(p) => {
                write!(f, "gracz {} ma już eskadrę na stole", p.index() + 1)
            }
            ActionError::NotYourSquad(p) => {
                write!(f, "eskadrę gracza {} wystawia tylko on", p.index() + 1)
            }
            ActionError::UnknownCard { ship, card } => {
                write!(f, "statek {ship} nie ma karty {card}")
            }
            ActionError::NotDual { ship, card } => {
                write!(f, "karta {card} statku {ship} nie jest dwustronna")
            }
            ActionError::Rule(e) => write!(f, "zasady: {e}"),
            ActionError::InvalidTarget(id) => {
                write!(f, "statek {id} nie jest statkiem przeciwnika")
            }
            ActionError::TooManyChanges => {
                write!(f, "przekroczony limit wpisu cofania lub kolejki zobowiązań")
            }
            ActionError::CannotPay { ship } => {
                write!(f, "statek {ship} nie pokryje kosztu zdolności")
            }
            ActionError::InvalidAbility => write!(f, "niepoprawna zdolność"),
            ActionError::InvalidActionTarget(id) => {
                write!(f, "statek {id} nie jest poprawnym celem tej akcji")
            }
            ActionError::NoJamChoice { ship } => {
                write!(f, "brak zobowiązania zagłuszenia statku {ship}")
            }
            ActionError::InvalidJamChoice { ship } => {
                write!(f, "tego żetonu statku {ship} nie da się zdjąć zagłuszeniem")
            }
            ActionError::CannotReload { ship, card } => {
                write!(f, "karta {card} statku {ship} nie może się przeładować")
            }
            ActionError::UnknownDamageCard { ship, card } => {
                write!(f, "statek {ship} nie ma karty uszkodzeń {card}")
            }
            ActionError::NoFacedownDamage { ship } => {
                write!(f, "statek {ship} nie ma zakrytej karty uszkodzeń")
            }
            ActionError::AbilityDenied { reason } => write!(f, "zdolność karty: {reason:?}"),
            ActionError::CoordinateTargetRequired => write!(f, "wybierz cel koordynacji w zasięgu"),
            ActionError::Manual { row: 0, problem } => write!(f, "{problem}"),
            ActionError::Manual { row, problem } => write!(f, "Row {row} · {problem}"),
        }
    }
}

impl std::error::Error for ActionError {}
