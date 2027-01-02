//! Plik zapisu `*.icesave`: migawka stanu i log od migawki, kodowane postcard.
//!
//! Rdzeń nie robi IO: tu są tylko bajty, zapis na dysk robi warstwa wyżej.

use core::fmt;

use serde::{Deserialize, Serialize};

use crate::log::{LogEntry, ReplayError};
use crate::state::GameState;

/// Bieżąca wersja formatu zapisu (podnosić przy każdej zmianie typów serializowanych).
///
/// 2: tarcze i rzuty (etap 5): `next_roll`, `roll_results`, nowe `RollSpec`, `Dial`.
/// 3: `data_hash` wersji danych kart (krok 8b.4). Formatu 2 nie wczytujemy (bez migracji).
/// 4: eskadry (etap 9): `Ship::card`, `Ship::flipped`, `PlayerState::squad`,
/// `Counter::UpgradeCharges`, akcje `SpawnSquad` i `FlipCard`. Formatu 3 nie wczytujemy.
/// 5: cofanie ostatniej własnej akcji (krok 10b.1): `PlayerState::undo` (`UndoEntry`, `UndoOp`),
/// `Dial::executed`, `Action::Undo` bez pól; bez `Ship::history`. Formatu 4 nie wczytujemy.
/// 6: przebieg rundy (krok 10c.1): `Ship::activated`/`engaged`, `GameState::first_player`,
/// `UndoEntry::ops` (lista zamiast jednego `op`), `UndoOp::Pose::dial_executed` jako commit
/// tarczy, nowe `UndoOp` (`ShipRound`, `FirstPlayer`, `DialRemoved`, `ShipRemoved`),
/// `RollSpec::FirstPlayer` i `RollOutcome::FirstPlayer`, akcje `NextPhase`, `Engage`, `Pass`.
/// Formatu 5 nie wczytujemy.
/// 7: dopasowanie do FlyCasual (krok 10c.1b): `GameState::pending` (`Pending`, `PendingKind`,
/// `RollReason`), `UndoOp::Pending`, `UndoOp::ShipRound` z polami `Option<bool>` (tylko
/// zmienione znaczniki), `RuleError::Pending`. Formatu 6 nie wczytujemy.
/// 8: automaty manewrów i odnawianie (krok 10c.2): `ShipCard::charge_recover`/`force_recover`,
/// `UpgradeCard::charge_recover`, akcje `ExecuteManeuverAs` i `UseAbility` (`AbilityOp`),
/// `UndoOp::TokensCleared` i `UndoOp::Ability`, `ActionError::CannotPay`/`InvalidAbility`.
/// Formatu 7 nie wczytujemy.
/// 9: strona B kart dwustronnych (krok 10c.4): `UpgradeCard::charges_b`/`charge_recover_b`.
/// Formatu 8 nie wczytujemy.
/// 10: miarki i łuki (etap 11): `Ship::turret`, `UpgradeCard::attack` (`CardAttack`), pole
/// `weapon` w `Action::Engage`, akcja `RotateTurret`, `UndoOp::Turret`, nowe `RuleError`;
/// żetony, namierzenia i akcje statku (krok 12a, to samo podniesienie): `Ship::actions`
/// i `Ship::ion_maneuver`, `PendingKind::Choice` (`ChoiceKind`), akcje `PerformAction`
/// (`ShipAction`) i `ResolveJam`, `UndoOp::ActionPerformed`/`IonManeuver`/`RoundActionsCleared`,
/// nowe `RuleError` i `ActionError`. Formatu 9 nie wczytujemy.
/// 11: atak krok po kroku, obrażenia i talia uszkodzeń (etap 12b, jedno podniesienie dla
/// kroków 12b.1-12b.6): `Ship::damage` (`DamageCard`, `DamageKind`), `RollSpec::Damage`/
/// `ExposeDamage`, `RollOutcome::Damage`/`Exposed`, `UndoOp::DamageCards`, akcja
/// `RepairDamage`, nowe `ActionError`; dalsze typy 12b dochodzą w tym samym numerze, dopóki
/// gałąź `12b-core` nie jest scalona. Formatu 10 nie wczytujemy.
/// 12: rozbieżne wersje rozwojowe silnika zdolności.
/// 13: połączone kroki P.13.3 i P.13.5, w tym warianty Wait i CardSlot.
/// 14: pasek akcji pilota i obu stron ulepszeń.
/// 15: dwa kroki przed obrażeniami zmieniają odtwarzanie walki.
/// 16: misje XWA 50P, stan aktywacji i kolizji, SLAM, okno przed neutralizacją.
/// 17: wspólne rozstawienie przeszkód i obowiązkowe skutki kontaktu.
/// 18: urządzenia, wybory detonacji i bezpieczniki.
/// 19: kolejność detonacji, nazwa zdolności statku i liczba rzuconych kości.
/// 20: obiekty zdalne i wybór uszkodzenia do naprawy.
/// 21: oddziały z ładunkami i własnym atakiem, wybory i zdarzenia kart.
/// 22: rezerwa, dokowanie i rozszerzony stan zdolności kart.
/// 23: dodatkowe decyzje na tarczach, programy i akcje kart.
/// 24: orientacja modeli celów przy rozstawianiu.
/// 25: zegar, kolejność przy remisie inicjatywy, styk podstawek i wybór kości.
/// 26: pauza zegara, granica reguł wersji 25 i nonce do potwierdzenia pary eskadr.
/// Po odkryciu zapisujemy też publiczny nonce do weryfikacji wznowionej wymiany.
/// 27: stronę przeszkody pamiętają stan, log, cofanie i historia relokacji.
/// Awers zachowuje kodowanie z formatów 25 i 26. Odczytujemy oba formaty.
/// 28: numer rundy i początek planowania w Blitzwing.
pub const SAVE_FORMAT: u16 = 28;

/// Zawartość pliku zapisu. `format` jest pierwszym polem, a `data_hash` drugim, więc oba da
/// się odczytać przed dekodowaniem reszty ([`SaveFile::peek_data_hash`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveFile {
    pub format: u16,
    /// `data_hash` danych kart, na których grano (zera = bez paczki). Poza `GameState`, więc
    /// nie wchodzi do `state_hash`; odtworzenie logu od niego nie zależy.
    pub data_hash: [u8; 32],
    pub snapshot: GameState,
    /// Wpisy od `snapshot.seq + 1`.
    pub log_since_snapshot: Vec<LogEntry>,
    /// Czas od pierwszej fazy System. Metadane poza hashem i logiem.
    pub elapsed_ms: u32,
    /// Pauza graczy, niezależna od chwilowego braku połączenia.
    pub clock_paused: bool,
    /// Ostatni wpis wczytany z formatu 25. Zero dla partii zaczętych od formatu 26.
    /// Wznowienie partii nie rozszerza zakresu dawnych reguł.
    pub legacy_setup_until: u64,
    /// Dopiero po wspólnym odsłonięciu obu eskadr. Pozwala sprawdzić
    /// zobowiązanie po zerwaniu połączenia przed dostarczeniem pary.
    pub squad_nonce: Option<crate::state::Secret32>,
    pub planning_start: Option<(u16, u32)>,
}

/// Błąd odczytu zapisu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// Nieobsługiwana wersja formatu.
    UnsupportedFormat(u16),
    /// Bajty nie dekodują się do `SaveFile`.
    Decode(postcard::Error),
    /// Po zapisie zostały nadmiarowe bajty.
    TrailingBytes,
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::UnsupportedFormat(v) => write!(f, "nieobsługiwany format zapisu {v}"),
            SaveError::Decode(e) => write!(f, "uszkodzony zapis: {e}"),
            SaveError::TrailingBytes => write!(f, "nadmiarowe bajty po zapisie"),
        }
    }
}

impl std::error::Error for SaveError {}

impl SaveFile {
    /// Zapis w bieżącym formacie, bez wersji danych (`data_hash` z zer; patrz
    /// [`SaveFile::with_data_hash`]).
    pub fn new(snapshot: GameState, log_since_snapshot: Vec<LogEntry>) -> Self {
        Self {
            format: SAVE_FORMAT,
            data_hash: [0; 32],
            snapshot,
            log_since_snapshot,
            elapsed_ms: 0,
            clock_paused: false,
            legacy_setup_until: 0,
            squad_nonce: None,
            planning_start: None,
        }
    }

    /// Ten sam zapis z podanym `data_hash`.
    pub fn with_data_hash(mut self, data_hash: [u8; 32]) -> Self {
        self.data_hash = data_hash;
        self
    }

    fn read_format(bytes: &[u8]) -> Result<(u16, &[u8]), SaveError> {
        let (format, rest) = postcard::take_from_bytes::<u16>(bytes).map_err(SaveError::Decode)?;
        if !matches!(format, 25 | 26 | 27 | SAVE_FORMAT) {
            return Err(SaveError::UnsupportedFormat(format));
        }
        Ok((format, rest))
    }

    /// Sam `data_hash` z bajtów zapisu, bez dekodowania stanu (aplikacja wybiera wersję
    /// danych przed startem sesji).
    pub fn peek_data_hash(bytes: &[u8]) -> Result<[u8; 32], SaveError> {
        let (_, rest) = Self::read_format(bytes)?;
        let (hash, _) = postcard::take_from_bytes::<[u8; 32]>(rest).map_err(SaveError::Decode)?;
        Ok(hash)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("serializacja SaveFile nie może się nie udać")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SaveError> {
        let (format, rest) = Self::read_format(bytes)?;
        if format == 25 {
            type OldFields = ([u8; 32], GameState, Vec<LogEntry>, u32);
            let ((hash, snapshot, log, elapsed_ms), tail) =
                postcard::take_from_bytes::<OldFields>(rest).map_err(SaveError::Decode)?;
            if !tail.is_empty() {
                return Err(SaveError::TrailingBytes);
            }
            let mut save = Self::new(snapshot, log).with_data_hash(hash);
            save.elapsed_ms = elapsed_ms;
            save.legacy_setup_until = save.log_since_snapshot.last().map_or(0, |e| e.seq);
            return Ok(save);
        }
        if format < 28 {
            // Formats 26 and 27 end at squad_nonce.
            type Legacy = (
                [u8; 32],
                GameState,
                Vec<LogEntry>,
                u32,
                bool,
                u64,
                Option<crate::state::Secret32>,
            );
            let (
                (hash, snapshot, log, elapsed_ms, clock_paused, legacy_setup_until, squad_nonce),
                tail,
            ) = postcard::take_from_bytes::<Legacy>(rest).map_err(SaveError::Decode)?;
            if !tail.is_empty() {
                return Err(SaveError::TrailingBytes);
            }
            return Ok(Self {
                elapsed_ms,
                clock_paused,
                legacy_setup_until,
                squad_nonce,
                ..Self::new(snapshot, log).with_data_hash(hash)
            });
        }
        let (mut save, rest) =
            postcard::take_from_bytes::<SaveFile>(bytes).map_err(SaveError::Decode)?;
        if !rest.is_empty() {
            return Err(SaveError::TrailingBytes);
        }
        save.format = SAVE_FORMAT;
        Ok(save)
    }

    /// Stan po odtworzeniu logu od migawki (z kontrolą `hash_after` każdego wpisu).
    pub fn restore(&self) -> Result<GameState, ReplayError> {
        crate::log::replay_with_rules(
            self.snapshot.clone(),
            &self.log_since_snapshot,
            false,
            self.legacy_setup_until,
        )
    }

    /// Odczyt zapisu z dysku lub sesji, także przy budowaniu listy zapisów.
    /// Samo odtworzenie pustego logu nie sprawdziłoby migawki.
    pub fn checked_restore(&self) -> Result<GameState, String> {
        self.checked(false)
    }

    /// Migawka przesyłana w zwykłej sesji pochodzi z początku partii.
    /// Wyłącznie dla wpisów przeniesionych z formatu 25 zachowujemy
    /// dawne reguły wyboru misji i wycofywania eskadr.
    pub fn checked_live_restore(&self) -> Result<GameState, String> {
        if self.snapshot != GameState::new(self.snapshot.game_id) {
            return Err("partia wymaga pełnej historii od rozstawienia".into());
        }
        self.checked(true)
    }

    fn checked(&self, live: bool) -> Result<GameState, String> {
        self.snapshot
            .validate()
            .map_err(|e| format!("migawka: {e}"))?;
        if self.legacy_setup_until > self.log_since_snapshot.last().map_or(0, |e| e.seq) {
            return Err("granica starszej wersji wykracza poza historię partii".into());
        }
        let state = crate::log::replay_with_rules(
            self.snapshot.clone(),
            &self.log_since_snapshot,
            live,
            self.legacy_setup_until,
        )
        .map_err(|e| e.to_string())?;
        state.validate().map_err(|e| format!("stan po logu: {e}"))?;
        Ok(state)
    }
}
