//! Zobowiązania (`GameState::pending`, krok 10c.1b): obowiązkowy krok gracza z rzutem albo
//! wyborem bez opcji "pomiń".
//!
//! Pochodzenie: odpowiednik triggerów obowiązkowych z rzutem i podfaz decyzji FlyCasual
//! (github.com/Sandrem/FlyCasual, commit c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`):
//! `Tools\Triggers.cs`; bez kolejki triggerów i bez okien. Program nie rzuca i nie wybiera za
//! gracza, tylko wstrzymuje przebieg: `NextPhase` i krok kolejki statku innej inicjatywy niż
//! statek zobowiązania (klasa (b)). Statki tej samej inicjatywy działają dalej (USER U3:
//! dowolna kolejność w obrębie inicjatywy). `Undo` nie jest blokowane.

use crate::geometry::ObjectId;
use crate::state::GameState;

/// Pierwsze zobowiązanie na liście (blokuje `NextPhase`).
pub(super) fn first(state: &GameState) -> Option<ObjectId> {
    state.pending.first().map(|p| p.ship)
}

/// Zobowiązanie, które wstrzymuje krok kolejki statku `ship`: pierwsze zobowiązanie statku
/// o innej inicjatywie albo statku, którego już nie ma na stole.
pub(super) fn blocks_step(state: &GameState, ship: ObjectId) -> Option<ObjectId> {
    let initiative = |id: ObjectId| {
        state
            .ships
            .get(&id)
            .map(|s| super::initiative::step(state, id, s))
    };
    let own = initiative(ship);
    // Krok P.13.1: przebieg zdolności czekający na gracza liczy się jak zobowiązanie statku
    // karty.
    let waiting = state.abilities.waiting().map(|(s, _)| s);
    state
        .pending
        .iter()
        .map(|p| p.ship)
        .chain(waiting)
        .find(|s| own.is_none() || initiative(*s) != own)
}
