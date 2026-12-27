//! Zniszczenie statku i zdjęcie ze stołu (krok 10c.1, poprawki w 10c.1b i 10c.2; ogień
//! jednoczesny w kroku 12b.2).
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Rules\RulesList\DestructionRule.cs`,
//! `Content\Core\Ship\GenericShipCombat.cs:702-743`, `Phases\SubPhases\CombatSubPhase.cs:114-127`
//! (DES-2, DES-3, PH-14).
//!
//! Ogień jednoczesny (PLAN.md 12b R10, RR SIMULTANEOUS FIRE, docs/rules-notes.md p. 2 i 8): w
//! fazie walki zniszczony statek schodzi dopiero wtedy, gdy wszystkie statki bieżącego kroku
//! inicjatywy zaatakowały albo spasowały, i nigdy w trakcie ataku. Bez nowego pola stanu:
//! "krok inicjatywy" to najniższa inicjatywa wśród statków z `engaged` (krok w toku albo
//! właśnie zakończony; `Engage` ustawia `engaged` już przy deklaracji). Statek zniszczony w swoim
//! kroku stoi dalej jako `current` i może zaatakować; schodzi razem z ostatnim atakiem albo pasem
//! kroku (`UndoOp::ShipRemoved` we wpisie tej akcji). Poza walką od razu (DES-3). W rozstawieniu
//! statki nie znikają. Zastępuje odstępstwo USER z 10c.2 p. 6 ("od razu, także w walce").

use crate::geometry::ObjectId;
use crate::state::{Counter, GameState, Phase, Ship};

/// Statek zniszczony: ma kartę z kadłubem, a licznik kadłuba spadł do 0 (statki testowe bez
/// karty nigdy nie są zniszczone).
pub fn destroyed(ship: &Ship) -> bool {
    ship.card.as_ref().is_some_and(|c| c.hull > 0) && ship.counter(Counter::Hull) == 0
}

/// Czy w fazie walki zniszczone statki mogą już zejść (R10): nie trwa atak, a krok inicjatywy
/// jest zamknięty (żaden statek o najniższej inicjatywie spośród tych, które zaatakowały albo
/// spasowały, nie czeka) albo nikt jeszcze nie walczył.
fn engagement_step_closed(state: &GameState) -> bool {
    if state.attack.is_some() {
        return false;
    }
    let items = super::initiative::queue(state);
    !items
        .iter()
        .filter(|q| q.done)
        .map(|q| q.initiative)
        .min()
        .is_some_and(|step| items.iter().any(|q| !q.done && q.initiative == step))
}

/// Zniszczone statki do zdjęcia ze stołu po akcji (rosnąco po identyfikatorze); w
/// rozstawieniu nic, w walce wg ognia jednoczesnego.
pub fn removable(state: &GameState) -> Vec<ObjectId> {
    match state.phase {
        Phase::Setup => return Vec::new(),
        Phase::Engagement if !engagement_step_closed(state) => return Vec::new(),
        _ => {}
    }
    state
        .ships
        .iter()
        .filter(|(id, s)| {
            destroyed(s)
                && !super::tel::unresolved(state, **id)
                && !(state.phase == Phase::Engagement
                    && state.abilities.timed.iter().any(|r| {
                        r.ship == **id
                            && (r.hook == crate::ability::Hook::StayUntilEndOfEngagement
                                || (!s.engaged && r.hook == crate::ability::Hook::StayUntilEngaged))
                    }))
        })
        .map(|(id, _)| *id)
        .collect()
}
