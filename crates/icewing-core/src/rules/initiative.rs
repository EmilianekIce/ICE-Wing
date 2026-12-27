//! Kolejka inicjatywy i rzut o pierwszego gracza (kroki 10c.1 i 10c.1b).
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Rules\RulesList\InitiativeRule.cs`,
//! `Phases\SubPhases\ActivationSubPhase.cs`, `Phases\SubPhases\CombatSubPhase.cs`,
//! `Phases\MainPhases\PlanningPhase.cs` (gałęzie PH-6, PH-9, PH-13 w docs/flycasual-port.md).
//!
//! Odstępstwa:
//! - XWA (PH-6): pierwszy gracz co rundę z rzutu trzema kośćmi ataku na gracza, po ustawieniu
//!   wszystkich tarcz (FlyCasual: losowanie 50/50). Wygrywa więcej krytyków, przy remisie
//!   więcej skupień, potem więcej trafień; pełny remis = rzut od nowa (docs/rules-notes.md
//!   p. 2, RR p. 16; zgodne z modem TTS, `DiceControl.lua`, `first_player_scores`: Crit 100,
//!   Eye 10, Hit 1). W rozstawieniu ten sam rzut ustala kolejność rozstawiania.
//! - USER (U3, PH-9, PH-13): w kroku kolejki działają wszystkie statki bieżącej inicjatywy obu
//!   graczy, w dowolnej kolejności, a następna inicjatywa przychodzi, gdy wszystkie się ruszą
//!   albo zaatakują (FlyCasual i RR: najpierw wszystkie statki pierwszego gracza). Pierwszy
//!   gracz decyduje tylko o kolejności wyświetlania.
//! - USER (U1, PH-7): faza System nie ma kolejki (zdolności klika gracz).

use core::cmp::Ordering;

use super::has_hidden_dial;
use crate::geometry::ObjectId;
use crate::state::{DieFace, GameState, Phase, PlayerId, Ship};

/// Wartość pilota do porównań na kartach i wyświetlania na stole.
pub fn initiative(state: &GameState, id: ObjectId) -> u8 {
    let Some(ship) = state.ship(id) else {
        return state.devices.remote(id).map_or(0, |d| d.kind.initiative());
    };
    super::ability::hooks::last(state, id, ship, |h| {
        matches!(h, crate::ability::Hook::Initiative).then_some(())
    })
    .map_or_else(|| ship.initiative(), |(_, value)| bounded(value))
}

fn bounded(value: i32) -> u8 {
    value.clamp(0, i32::from(crate::ability::MAX_INITIATIVE)) as u8
}

/// Osobna inicjatywa kroku walki nie zmienia wartości pilota.
pub(super) fn step(state: &GameState, id: ObjectId, ship: &Ship) -> u8 {
    if state.phase == Phase::Engagement
        && let Some((_, value)) = super::ability::hooks::last(state, id, ship, |h| {
            matches!(h, crate::ability::Hook::EngageInitiative).then_some(())
        })
    {
        return bounded(value);
    }
    initiative(state, id)
}

pub(super) fn engagement_value(state: &GameState, id: ObjectId) -> Option<u8> {
    state
        .ship(id)
        .map(|ship| step(state, id, ship))
        .or_else(|| state.devices.remote(id).map(|d| d.kind.initiative()))
}

/// Pozycja kolejki bieżącej fazy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueItem {
    pub ship: ObjectId,
    pub owner: PlayerId,
    pub initiative: u8,
    /// Planowanie: ma zakrytą tarczę; aktywacja: `activated`; walka: `engaged`.
    pub done: bool,
    /// Statek, który ma teraz działać (w planowaniu: brakuje mu tarczy).
    pub current: bool,
}

/// Miejsce gracza w kolejności wyświetlania: pierwszy gracz 0, drugi 1; bez ustalonego
/// pierwszego gracza pierwszy jest host.
fn rank(state: &GameState, owner: PlayerId) -> u8 {
    match state.first_player {
        Some(p) if p == owner => 0,
        Some(_) => 1,
        None => owner.index(),
    }
}

fn done_in(state: &GameState, id: ObjectId, ship: &Ship) -> bool {
    match state.phase {
        Phase::Planning => has_hidden_dial(state, id),
        Phase::Activation => ship.activated,
        Phase::Engagement => ship.engaged,
        _ => false,
    }
}

/// Kolejka bieżącej fazy: pusta poza `Planning`, `Activation` i `Engagement`.
///
/// Kolejność: aktywacja (i planowanie, tylko do wyświetlania) inicjatywą rosnąco, walka
/// malejąco; przy tej samej inicjatywie najpierw statki pierwszego gracza, w obrębie gracza
/// rosnąco po identyfikatorze (tylko do wyświetlania). `current` mają wszystkie niezrobione
/// statki bieżącej inicjatywy, obu graczy (kolejność wśród nich wybierają gracze).
pub fn queue(state: &GameState) -> Vec<QueueItem> {
    queue_excluding(state, &[])
}

fn queue_excluding(state: &GameState, leaving: &[ObjectId]) -> Vec<QueueItem> {
    let descending = match state.phase {
        // FlyCasual: ActivationSubPhase.cs:64-116 (rosnąco), CombatSubPhase.cs:43-112 (malejąco).
        Phase::Planning | Phase::Activation => false,
        Phase::Engagement => true,
        Phase::Setup | Phase::System | Phase::End => return Vec::new(),
    };
    let mut items: Vec<QueueItem> = state
        .ships
        .iter()
        .filter(|(id, _)| !leaving.contains(id))
        .map(|(&id, s)| QueueItem {
            ship: id,
            owner: s.owner,
            initiative: step(state, id, s),
            done: done_in(state, id, s),
            current: false,
        })
        .collect();
    if descending {
        items.extend(
            state
                .devices
                .tokens
                .iter()
                .filter(|d| d.kind.is_team())
                .map(|d| QueueItem {
                    ship: d.id,
                    owner: d.owner,
                    initiative: d.kind.initiative(),
                    done: d.engaged,
                    current: false,
                }),
        );
    }
    // Klucz z identyfikatorem na końcu: kolejność w pełni wyznaczona.
    items.sort_by_key(|q| {
        let init = if descending {
            -i16::from(q.initiative)
        } else {
            i16::from(q.initiative)
        };
        (init, rank(state, q.owner), q.ship)
    });
    if state.phase == Phase::Planning {
        for q in &mut items {
            q.current = !q.done;
        }
        return items;
    }
    if let Some(step) = items.iter().find(|q| !q.done).map(|q| q.initiative) {
        for q in &mut items {
            q.current = !q.done && q.initiative == step;
        }
    }
    items
}

/// Statek jest teraz na kolejce (`QueueItem::current`).
pub fn is_current(state: &GameState, ship: ObjectId) -> bool {
    queue(state).iter().any(|q| q.ship == ship && q.current)
}

/// Obowiązki okna otwierają się w tym samym wpisie co zniszczenie,
/// jeszcze przed zdjęciem modeli. Pomiń statki schodzące w tym wpisie,
/// zachowując prawo do ognia jednoczesnego w otwartym kroku.
pub(super) fn current_for_window(state: &GameState, ship: ObjectId) -> bool {
    queue_excluding(state, &super::removable(state))
        .iter()
        .any(|q| q.ship == ship && q.current)
}

/// Rozstrzygnięcie rzutu o pierwszego gracza z kości wylosowanych przez [`crate::fair::draw`]
/// (próby po 6 kości: 3 hosta, 3 gościa). Zwraca kości obu graczy do rozstrzygającej próby
/// włącznie i zwycięzcę: więcej krytyków, potem skupień, potem trafień; pełny remis = następna
/// próba; remis we wszystkich próbach = host.
pub fn first_player_roll(faces: &[DieFace]) -> (Vec<DieFace>, Vec<DieFace>, PlayerId) {
    let score = |d: &[DieFace]| {
        let n = |f: DieFace| d.iter().filter(|x| **x == f).count();
        (n(DieFace::Crit), n(DieFace::Focus), n(DieFace::Hit))
    };
    let (mut host, mut guest) = (Vec::new(), Vec::new());
    let mut winner = PlayerId::Host;
    for attempt in faces.as_chunks::<6>().0 {
        let (h, g) = attempt.split_at(3);
        host.extend_from_slice(h);
        guest.extend_from_slice(g);
        match score(h).cmp(&score(g)) {
            Ordering::Greater => break,
            Ordering::Less => {
                winner = PlayerId::Guest;
                break;
            }
            Ordering::Equal => {}
        }
    }
    (host, guest, winner)
}
