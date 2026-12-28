//! Log akcji: wpisy z numerem, autorem i skrótem stanu po akcji, oraz odtwarzanie.
//!
//! Host (sekwencer) woła [`execute`], który stosuje akcję i buduje wpis. Gość i odtwarzanie
//! wołają [`apply_entry`], który sprawdza numer i `hash_after`, więc rozjazd wychodzi od razu.

use core::fmt;

use serde::{Deserialize, Serialize};

use crate::action::{Action, ActionError, Event};
use crate::reducer::{apply, reduce_with_rules};
use crate::state::{Digest, GameState, PlayerId, state_hash};

/// Wpis logu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    /// Numer kolejny, od 1; równy `GameState::seq` po zastosowaniu.
    pub seq: u64,
    pub actor: PlayerId,
    pub action: Action,
    /// [`state_hash`] po zastosowaniu akcji.
    pub hash_after: Digest,
}

/// Błąd odtwarzania wpisu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplayError {
    /// Wpis nie jest następnym po stanie (`expected` = `state.seq + 1`).
    SeqMismatch { expected: u64, found: u64 },
    /// Akcja z wpisu jest u nas błędna.
    Rejected { seq: u64, error: ActionError },
    /// Skrót stanu po akcji różni się od zapisanego we wpisie (rozjazd stanów).
    HashMismatch { seq: u64 },
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplayError::SeqMismatch { expected, found } => {
                write!(f, "oczekiwano wpisu {expected}, jest {found}")
            }
            ReplayError::Rejected { seq, error } => write!(f, "wpis {seq} odrzucony: {error}"),
            ReplayError::HashMismatch { seq } => write!(f, "rozjazd stanu po wpisie {seq}"),
        }
    }
}

impl std::error::Error for ReplayError {}

/// Stosuje akcję i buduje wpis logu (ścieżka hosta). Przy błędzie stan bez zmian.
pub fn execute(
    state: &mut GameState,
    actor: PlayerId,
    action: Action,
) -> Result<(LogEntry, Vec<Event>), ActionError> {
    let events = apply(state, actor, &action)?;
    let entry = LogEntry {
        seq: state.seq,
        actor,
        action,
        hash_after: state_hash(state),
    };
    Ok((entry, events))
}

/// Stosuje cudzy wpis: sprawdza numer, akcję i `hash_after`. Przy błędzie stan bez zmian.
pub fn apply_entry(state: &mut GameState, entry: &LogEntry) -> Result<Vec<Event>, ReplayError> {
    apply_saved_entry(state, entry, 0)
}

/// Odtwarzanie pojedynczego wpisu dziennika z zapisu. Granica obowiązuje
/// także w podglądzie obserwatora i w CLI, a nigdy dla nowej akcji z sieci.
pub fn apply_saved_entry(
    state: &mut GameState,
    entry: &LogEntry,
    legacy_until: u64,
) -> Result<Vec<Event>, ReplayError> {
    let (next, events) = replay_saved_entry(state.clone(), entry, legacy_until)?;
    *state = next;
    Ok(events)
}

/// Odtwarza sprawdzany wpis na prywatnym stanie powtórki. Przy błędzie
/// odrzucamy cały stan, więc nie trzeba kopiować historii przed każdym krokiem.
/// Dla bieżącej partii używaj [`apply_saved_entry`], które zachowuje stan.
pub fn replay_saved_entry(
    mut state: GameState,
    entry: &LogEntry,
    legacy_until: u64,
) -> Result<(GameState, Vec<Event>), ReplayError> {
    let events = apply_entry_in_place(&mut state, entry, entry.seq <= legacy_until)?;
    Ok((state, events))
}

/// Odtwarza wpisy od stanu `initial` (np. migawki z zapisu albo `GameState::new`).
pub fn replay(initial: GameState, entries: &[LogEntry]) -> Result<GameState, ReplayError> {
    replay_with_rules(initial, entries, false, 0)
}

/// Dodatkowe reguły live są niezależne od wersji odtwarzanej historii.
pub(crate) fn replay_with_rules(
    initial: GameState,
    entries: &[LogEntry],
    live: bool,
    legacy_until: u64,
) -> Result<GameState, ReplayError> {
    let mut state = initial;
    for entry in entries {
        let legacy = entry.seq <= legacy_until;
        if live {
            crate::rules::validate_live_entry(&state, entry.actor, &entry.action, legacy).map_err(
                |error| ReplayError::Rejected {
                    seq: entry.seq,
                    error,
                },
            )?;
        }
        apply_entry_in_place(&mut state, entry, legacy)?;
    }
    Ok(state)
}

fn apply_entry_in_place(
    state: &mut GameState,
    entry: &LogEntry,
    legacy: bool,
) -> Result<Vec<Event>, ReplayError> {
    let expected = state.seq + 1;
    if entry.seq != expected {
        return Err(ReplayError::SeqMismatch {
            expected,
            found: entry.seq,
        });
    }
    let events = reduce_with_rules(state, entry.actor, &entry.action, legacy).map_err(|error| {
        ReplayError::Rejected {
            seq: entry.seq,
            error,
        }
    })?;
    if state_hash(state) != entry.hash_after {
        return Err(ReplayError::HashMismatch { seq: entry.seq });
    }
    Ok(events)
}
