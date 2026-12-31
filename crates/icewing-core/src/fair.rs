//! Uczciwa losowość między nieufnymi peerami: commit/reveal tarcz manewrów, rzuty z wkładem
//! obu graczy i sekrety lokalne (`*.icesecret`).
//!
//! Wszystkie kroki są akcjami w logu (`DialCommit/DialReveal`, `RollCommit/RollContribute/
//! RollReveal`), więc każdy przebieg da się odtworzyć i sprawdzić. Rdzeń nie losuje: ziarna
//! i nonce (32 B) przychodzą z zewnątrz (np. `getrandom` w aplikacji).
//!
//! Kodowanie (stałe, zmiana = niezgodność starych zapisów):
//! - commit tarczy: `blake3(postcard(Maneuver) || nonce32)`. `postcard` jest samoograniczający,
//!   więc konkatenacja z nonce o stałej długości jest jednoznaczna, a kodowanie `Maneuver`
//!   jest tym samym, które i tak trwale siedzi w logu (zmienia się tylko razem z formatem zapisu);
//! - commit rzutu: `blake3(seed_a)`;
//! - klucz strumienia: `blake3(game_id[16] || roll_id u32 LE || seed_a || seed_b)`;
//! - strumień: keystream ChaCha20 (20 rund, licznik bloków od 0, nonce zerowy), bajty po kolei;
//! - kość `i` rzutu (albo `i`-ta wskazana kość przerzutu): ścianka `DieColor::faces()[bajt_i & 7]`;
//! - indeks `0..n`: kolejne `u32` LE ze strumienia, odrzucane `v >= 2^32 - (2^32 mod n)`,
//!   wynik `v mod n`;
//! - rzut o pierwszego gracza: [`FIRST_PLAYER_ATTEMPTS`] prób po 6 kości ataku z kolejnych bajtów
//!   (w próbie najpierw 3 kości hosta, potem 3 gościa); rozstrzyga pierwsza próba bez remisu
//!   ([`crate::rules::first_player_roll`]).
//!
//! Identyfikator rzutu nadaje reducer kolejno przy `RollCommit` (`GameState::next_roll`), tak
//! jak identyfikatory obiektów: obaj gracze mogą zaczynać rzuty równolegle bez kolizji, a id
//! (znane przed wkładem przeciwnika) wchodzi do klucza, więc każdy rzut ma inny strumień.
//! Dlatego `RollCommit` nie niesie `roll_id`, a sekrety są indeksowane commitem.
//!
//! Znane ograniczenie: rzucający zna wynik po `RollContribute` i może nie ujawnić ziarna.
//! Niedokończony rzut zostaje w stanie i blokuje kolejne `RollCommit` tego gracza.

use std::collections::{BTreeMap, BTreeSet};

use chacha20::ChaCha20Rng;
use chacha20::rand_core::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::action::Action;
use crate::geometry::{Maneuver, ObjectId};
use crate::state::{
    DieColor, DieFace, Digest, GameId, GameState, RollId, RollSpec, Secret32, UndoOp,
};

/// Zobowiązanie hosta przed wymianą list. Losowy nonce ukrywa także znane listy turniejowe.
pub fn squad_commit(game: GameId, squad: &crate::squad::Squad, nonce: &Secret32) -> Digest {
    let mut h = blake3::Hasher::new();
    h.update(b"icewing/squad/1");
    h.update(&game.0);
    h.update(&postcard::to_allocvec(squad).expect("serializacja Squad"));
    h.update(nonce);
    *h.finalize().as_bytes()
}

/// Commit tarczy: `blake3(postcard(maneuver) || nonce)`.
pub fn dial_commit(maneuver: &Maneuver, nonce: &Secret32) -> Digest {
    let mut h = blake3::Hasher::new();
    h.update(&postcard::to_allocvec(maneuver).expect("serializacja Maneuver"));
    h.update(nonce);
    *h.finalize().as_bytes()
}

/// Commit rzutu: `blake3(seed_a)`.
pub fn roll_commit(seed_a: &Secret32) -> Digest {
    *blake3::hash(seed_a).as_bytes()
}

/// Klucz strumienia rzutu: `blake3(game_id || roll_id LE || seed_a || seed_b)`.
pub fn roll_key(game_id: GameId, roll: RollId, seed_a: &Secret32, seed_b: &Secret32) -> Secret32 {
    let mut h = blake3::Hasher::new();
    h.update(&game_id.0);
    h.update(&roll.to_le_bytes());
    h.update(seed_a);
    h.update(seed_b);
    *h.finalize().as_bytes()
}

/// Strumień bajtów rzutu (keystream ChaCha20 z kluczem z [`roll_key`]).
pub struct RollStream {
    rng: ChaCha20Rng,
    word: [u8; 4],
    used: u8,
}

impl RollStream {
    pub fn new(key: Secret32) -> Self {
        Self {
            rng: ChaCha20Rng::from_seed(key),
            word: [0; 4],
            used: 4,
        }
    }

    /// Strumień rzutu `roll` w partii `game_id`.
    pub fn for_roll(game_id: GameId, roll: RollId, seed_a: &Secret32, seed_b: &Secret32) -> Self {
        Self::new(roll_key(game_id, roll, seed_a, seed_b))
    }

    /// Następny bajt keystreamu (słowa generatora to keystream w kolejności little-endian).
    pub fn next_byte(&mut self) -> u8 {
        if self.used == 4 {
            self.word = self.rng.next_u32().to_le_bytes();
            self.used = 0;
        }
        let b = self.word[usize::from(self.used)];
        self.used += 1;
        b
    }

    /// Następne 4 bajty jako `u32` little-endian.
    pub fn next_u32(&mut self) -> u32 {
        u32::from_le_bytes([
            self.next_byte(),
            self.next_byte(),
            self.next_byte(),
            self.next_byte(),
        ])
    }

    /// Ścianka kości z następnego bajtu.
    pub fn next_face(&mut self, color: DieColor) -> DieFace {
        color.faces()[usize::from(self.next_byte() & 7)]
    }

    /// Losowy indeks `0..n` (próbkowanie z odrzucaniem na `u32`). `n` musi być `>= 1`.
    pub fn next_index(&mut self, n: u32) -> u32 {
        assert!(n >= 1, "next_index(0)");
        let span = 1u64 << 32;
        let zone = span - span % u64::from(n);
        loop {
            let v = u64::from(self.next_u32());
            if v < zone {
                return u32::try_from(v % u64::from(n)).expect("v mod n < n <= u32::MAX");
            }
        }
    }
}

/// Wartości wylosowane w rzucie (dla przerzutu: nowe ścianki wskazanych kości, kolor z rzutu
/// przerzucanego podaje wywołujący).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drawn {
    Faces(Vec<DieFace>),
    Index(u32),
}

/// Wynik rzutu z obu ziaren. `reroll_color` to kolor kości przerzucanego rzutu (używany tylko
/// dla [`RollSpec::Reroll`] i [`RollSpec::ModReroll`]). Opis rzutu musi być już sprawdzony (`n >= 1`).
pub fn draw(
    game_id: GameId,
    roll: RollId,
    spec: &RollSpec,
    reroll_color: DieColor,
    seed_a: &Secret32,
    seed_b: &Secret32,
) -> Drawn {
    let mut s = RollStream::for_roll(game_id, roll, seed_a, seed_b);
    match spec {
        RollSpec::Dice { color, count } | RollSpec::Ability { color, count } => {
            Drawn::Faces((0..*count).map(|_| s.next_face(*color)).collect())
        }
        // Kości ataku i obrony bieżącego ataku (krok 12b.2): jak `Dice` w swoim kolorze.
        RollSpec::Attack { count } => {
            Drawn::Faces((0..*count).map(|_| s.next_face(DieColor::Red)).collect())
        }
        RollSpec::Defense { count } => {
            Drawn::Faces((0..*count).map(|_| s.next_face(DieColor::Green)).collect())
        }
        RollSpec::Reroll { dice, .. } | RollSpec::ModReroll { dice, .. } => {
            Drawn::Faces(dice.iter().map(|_| s.next_face(reroll_color)).collect())
        }
        RollSpec::Index { n } => Drawn::Index(s.next_index(*n)),
        RollSpec::FriendlyOverlap { .. } => Drawn::Faces(vec![s.next_face(DieColor::Red)]),
        RollSpec::ProtonShot { .. } | RollSpec::MissionStrike { .. } => Drawn::Faces(
            (0..crate::rules::mission::campaign::DICE)
                .map(|_| s.next_face(DieColor::Red))
                .collect(),
        ),
        RollSpec::FirstPlayer => Drawn::Faces(
            (0..u16::from(FIRST_PLAYER_ATTEMPTS) * 6)
                .map(|_| s.next_face(DieColor::Red))
                .collect(),
        ),
        // Obrażenia i odkrycie karty (krok 12b.1) czytają strumień wprost w reducerze
        // ([`RollStream::for_roll`], `rules\damage.rs`: jedno `next_index` na każdą kartę
        // odkrywaną, w kolejności rozdawania); tu nic nie losują.
        // Losowanie misji również używa strumienia bezpośrednio, bo pula zależy od stanu.
        RollSpec::Damage { .. } | RollSpec::ExposeDamage { .. } | RollSpec::Mission => {
            Drawn::Faces(Vec::new())
        }
    }
}

/// Najwięcej prób w rzucie o pierwszego gracza (remis = kolejna próba). Remis we wszystkich
/// (prawdopodobieństwo rzędu 1e-11) rozstrzyga się na korzyść hosta.
pub const FIRST_PLAYER_ATTEMPTS: u8 = 16;

/// Akcja wkładu przeciwnika do rzutu `roll` (ziarno z zewnątrz).
pub fn contribute(roll: RollId, seed_b: Secret32) -> Action {
    Action::RollContribute { roll, seed_b }
}

/// Bieżąca wersja formatu `*.icesecret`.
pub const SECRET_FORMAT: u16 = 2;

/// Sekret tarczy: wybrany manewr i nonce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialSecret {
    pub ship: ObjectId,
    pub maneuver: Maneuver,
    pub nonce: Secret32,
}

/// Własne sekrety gracza (nigdy nie wysyłane; plik `*.icesecret`). Klucz w obu mapach to
/// commit wysłany w akcji, więc sekret da się zapisać przed nadaniem identyfikatora rzutu
/// i odnaleźć potem po commicie ze stanu (`GameState::rolls` / `GameState::dials`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secrets {
    /// Pierwsze pole: wersja formatu (do odczytu przed dekodowaniem reszty).
    pub format: u16,
    /// Partia, do której należą sekrety.
    pub game_id: GameId,
    pub dials: BTreeMap<Digest, DialSecret>,
    /// `seed_a` według `blake3(seed_a)`.
    pub rolls: BTreeMap<Digest, Secret32>,
    // Zachowujemy również po odkryciu, bo Undo może przywrócić zakrytą kartę.
    pub conditions: BTreeMap<Digest, (String, Secret32)>,
}

/// Błąd odczytu pliku sekretów.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretsError {
    UnsupportedFormat(u16),
    Decode(postcard::Error),
    TrailingBytes,
}

impl core::fmt::Display for SecretsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            SecretsError::UnsupportedFormat(v) => write!(f, "nieobsługiwany format sekretów {v}"),
            SecretsError::Decode(e) => write!(f, "uszkodzony plik sekretów: {e}"),
            SecretsError::TrailingBytes => write!(f, "nadmiarowe bajty po sekretach"),
        }
    }
}

impl std::error::Error for SecretsError {}

impl Secrets {
    /// Tożsamość zakrytego stanu widzi wyłącznie gracz, który go przypisał.
    pub fn condition(
        &self,
        game: GameId,
        me: crate::state::PlayerId,
        c: &crate::state::ShipCondition,
    ) -> Option<(&str, Secret32)> {
        use crate::rules::cards::{ZAM_WESELL_SECRETS, secret_commit};
        if self.game_id != game || c.from != me {
            return None;
        }
        let digest = c.secret?;
        let (key, nonce) = self.conditions.get(&digest)?;
        (ZAM_WESELL_SECRETS.contains(&key.as_str()) && secret_commit(key, nonce) == digest)
            .then_some((key.as_str(), *nonce))
    }

    pub fn new(game_id: GameId) -> Self {
        Self {
            format: SECRET_FORMAT,
            game_id,
            dials: BTreeMap::new(),
            rolls: BTreeMap::new(),
            conditions: BTreeMap::new(),
        }
    }

    /// Zapamiętuje wybór tarczy i zwraca akcję `DialCommit`.
    pub fn commit_dial(&mut self, ship: ObjectId, maneuver: Maneuver, nonce: Secret32) -> Action {
        let commit = dial_commit(&maneuver, &nonce);
        self.dials.insert(
            commit,
            DialSecret {
                ship,
                maneuver,
                nonce,
            },
        );
        Action::DialCommit { ship, commit }
    }

    /// `DialReveal` dla zakrytej tarczy statku, jeśli mamy jej sekret.
    pub fn reveal_dial(&self, state: &GameState, ship: ObjectId) -> Option<Action> {
        let dial = state.dials.get(&ship)?;
        if dial.revealed.is_some() {
            return None;
        }
        let s = self.dials.get(&dial.commit)?;
        (s.ship == ship).then_some(Action::DialReveal {
            ship,
            maneuver: s.maneuver,
            nonce: s.nonce,
        })
    }

    /// Zapamiętuje `seed_a` i zwraca akcję `RollCommit`.
    pub fn commit_roll(&mut self, spec: RollSpec, seed_a: Secret32) -> Action {
        let commit = roll_commit(&seed_a);
        self.rolls.insert(commit, seed_a);
        Action::RollCommit { spec, commit }
    }

    /// `RollReveal` dla rzutu w toku, jeśli mamy jego ziarno.
    pub fn reveal_roll(&self, state: &GameState, roll: RollId) -> Option<Action> {
        let pending = state.rolls.get(&roll)?;
        let seed_a = *self.rolls.get(&pending.commit)?;
        Some(Action::RollReveal { roll, seed_a })
    }

    /// Usuwa sekrety, których commitów nie ma już w stanie (rzuty ujawnione, tarcze zastąpione).
    /// Tarcza może wrócić przez `Undo` dowolnego gracza (np. po zniszczeniu statku),
    /// a po cofnięciu odsłonięcia musi dać się ponownie odsłonić. Nie wołać, gdy własne
    /// akcje z commitem czekają jeszcze na `Commit` sekwencera: ich sekrety zostałyby usunięte.
    pub fn prune(&mut self, state: &GameState) {
        self.rolls
            .retain(|c, _| state.rolls.values().any(|p| p.commit == *c));
        if self.dials.is_empty() {
            return;
        }
        let ops = || {
            state
                .players
                .iter()
                .flat_map(|p| &p.undo)
                .flat_map(|e| &e.ops)
        };
        let mut restorable: BTreeSet<_> = ops()
            .filter_map(|op| match op {
                UndoOp::Dial {
                    ship,
                    prev: Some(dial),
                    ..
                }
                | UndoOp::DialChanged {
                    ship, before: dial, ..
                }
                | UndoOp::DialRemoved { ship, dial }
                | UndoOp::ShipRemoved {
                    ship,
                    dial: Some(dial),
                    ..
                } => Some((*ship, dial.commit)),
                _ => None,
            })
            .collect();
        for op in ops() {
            if let UndoOp::ManualBatch { before, .. } = op {
                restorable.extend(before.saved_dials());
            }
        }
        self.dials.retain(|c, s| {
            state.dials.get(&s.ship).is_some_and(|d| d.commit == *c)
                || restorable.contains(&(s.ship, *c))
        });
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("serializacja Secrets nie może się nie udać")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SecretsError> {
        let (format, _) = postcard::take_from_bytes::<u16>(bytes).map_err(SecretsError::Decode)?;
        if format == 1 {
            let ((_, game_id, dials, rolls), rest) = postcard::take_from_bytes::<(
                u16,
                GameId,
                BTreeMap<Digest, DialSecret>,
                BTreeMap<Digest, Secret32>,
            )>(bytes)
            .map_err(SecretsError::Decode)?;
            if !rest.is_empty() {
                return Err(SecretsError::TrailingBytes);
            }
            return Ok(Self {
                dials,
                rolls,
                ..Self::new(game_id)
            });
        }
        if format != SECRET_FORMAT {
            return Err(SecretsError::UnsupportedFormat(format));
        }
        let (s, rest) =
            postcard::take_from_bytes::<Secrets>(bytes).map_err(SecretsError::Decode)?;
        if !rest.is_empty() {
            return Err(SecretsError::TrailingBytes);
        }
        Ok(s)
    }
}
