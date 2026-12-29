//! Tel Trevura. Zastąpienie zniszczenia według tekstu XWA w silniku
//! wywodzącym się z FlyCasual (Sandrem, MIT, c5ed93ae, NOTICE).
//! Gracz rozstrzyga utratę ostatniego kadłuba. Użycie karty jest ręczne.
//! Ogień jednoczesny i zdarzenie zniszczenia zależą od tej decyzji.

use super::{Effects, RuleError, ability::moments, destroyed};
use crate::ability::{Ev, Mode, Step, Subject, When};
use crate::action::{AbilityInput, Action};
use crate::geometry::ObjectId;
use crate::signal::CardSlot;
use crate::state::{Counter, GameState, PlayerId, Ship, UndoOp};

pub(crate) fn can_replace(ship: &Ship) -> bool {
    ship.counter(Counter::Charges) > 0
        && ship.card.as_ref().is_some_and(|c| {
            c.program.abilities.iter().any(|a| {
                a.mode == Mode::May
                    && a.when == When::Event(Ev::WouldBeDestroyed, Subject::This)
                    && (a.steps.first() == Some(&Step::DiscardAllDamage)
                        || a.steps.contains(&Step::DurgeRepair))
            })
        })
}

pub(crate) fn unresolved(st: &GameState, id: ObjectId) -> bool {
    st.abilities
        .moments
        .iter()
        .any(|m| m.ev == Ev::WouldBeDestroyed && m.subject == id)
}

/// Zdolności opcjonalne wymagające, by zniszczony model pozostał na
/// stole, np. akcja i dodatkowy atak Chewbacci.
pub(crate) fn before_removal(st: &GameState, id: ObjectId) -> bool {
    st.abilities.moments.iter().any(|m| {
        m.ev == Ev::BeforeRemoval
            && m.subject == id
            && (m
                .destroyed_for
                .iter()
                .any(|src| !m.used.contains(src) && st.ship(src.ship).is_some())
                || st.abilities.runs.iter().any(|f| f.ctx.moment == Some(m.id))
                || st
                    .abilities
                    .queue
                    .iter()
                    .any(|q| q.ctx.moment == Some(m.id)))
    })
}

pub(crate) fn confirm(st: &mut GameState, id: ObjectId, fx: &mut Effects) {
    if unresolved(st, id) {
        moments::resolve_destruction(st, id, false, fx);
    } else {
        for m in &mut st.abilities.moments {
            if m.ev == Ev::BeforeRemoval && m.subject == id {
                m.used.clone_from(&m.destroyed_for);
            }
        }
    }
}

/// Decyzja bez zdradzania graczowi dostępnych zdolności. Jeśli trwa jeszcze
/// rozliczanie bomby albo ataku, zaczekaj na zakończenie tego rozliczenia.
pub fn pending(st: &GameState) -> Option<ObjectId> {
    // Po utracie przewoźnika misja dopuszcza tylko położenie paczki.
    // Zachowaj moment BeforeRemoval, ale nie blokuj drugiemu graczowi
    // DropCache oczekiwaniem na decyzję właściciela zniszczonego statku.
    if st.abilities.busy()
        || st.attack.is_some()
        || !st.rolls.is_empty()
        || st.mission.dropping().is_some()
        || st.mission.must_forget().is_some()
    {
        return None;
    }
    st.abilities
        .moments
        .iter()
        .find(|m| {
            st.ship(m.subject).is_some_and(destroyed)
                && (m.ev == Ev::WouldBeDestroyed
                    || (m.ev == Ev::BeforeRemoval && before_removal(st, m.subject)))
        })
        .map(|m| m.subject)
}

pub(crate) fn validate(st: &GameState, actor: PlayerId, action: &Action) -> Result<(), RuleError> {
    let Some(ship) = pending(st) else {
        return Ok(());
    };
    if matches!(action, Action::Chat { .. } | Action::Undo) {
        return Ok(());
    }
    if st.ship(ship).is_some_and(|s| s.owner == actor) {
        if let Action::UseCardAbility {
            ship: id,
            card,
            ability,
        } = action
            && st.abilities.moments.iter().any(|m| {
                m.subject == ship
                    && m.ev == Ev::BeforeRemoval
                    && m.destroyed_for.contains(&super::ability::AbilityRef {
                        ship: *id,
                        card: *card,
                        ability: *ability,
                    })
            })
        {
            return Ok(());
        }
        match action {
            Action::AbilityInput {
                input: AbilityInput::Done,
            } => return Ok(()),
            Action::UseCardAbility {
                ship: id,
                card: CardSlot::Pilot,
                ability,
            } if *id == ship
                && st
                    .ship(ship)
                    .and_then(|s| s.card.as_ref())
                    .and_then(|c| c.program.abilities.get(usize::from(*ability)))
                    .is_some_and(|a| {
                        matches!(a.when, When::Event(Ev::WouldBeDestroyed, Subject::This))
                    }) =>
            {
                return Ok(());
            }
            _ => {}
        }
    }
    Err(RuleError::Pending { ship })
}

/// Po odrzuceniu uszkodzeń wraca pełny kadłub, osłony pozostają bez zmian.
/// Następne pięć trafień przechodzi zwykłą ścieżkę Damage z uczciwym rzutem.
pub(crate) fn discard_damage(st: &mut GameState, id: ObjectId, fx: &mut Effects) -> bool {
    if !unresolved(st, id) {
        return false;
    }
    let Some(ship) = st.ships.get_mut(&id) else {
        return false;
    };
    let Some(hull) = ship.card.as_ref().map(|c| c.hull) else {
        return false;
    };
    if !ship.damage.is_empty() {
        fx.ops.push(UndoOp::DamageCards {
            ship: id,
            before: std::mem::take(&mut ship.damage),
            after: Vec::new(),
        });
    }
    fx.set_counter(ship, id, Counter::Hull, hull);
    moments::resolve_destruction(st, id, true, fx);
    true
}

/// Durge ujawnia karty bez wywoływania skutku odkrycia. Odrzuca
/// Direct Hit! i uszkodzenia pilota, pozostałe karty naprawia (zakrywa).
pub(crate) fn durge(st: &mut GameState, id: ObjectId, fx: &mut Effects) -> bool {
    if !unresolved(st, id) {
        return false;
    }
    let Some(ship) = st.ships.get_mut(&id) else {
        return false;
    };
    let before = ship.damage.clone();
    ship.damage.retain(|c| {
        !c.kind
            .is_some_and(|k| k.is_pilot() || k == crate::state::DamageKind::DirectHit)
    });
    for card in &mut ship.damage {
        card.faceup = false;
    }
    if before != ship.damage {
        fx.ops.push(UndoOp::DamageCards {
            ship: id,
            before,
            after: ship.damage.clone(),
        });
    }
    let hull = ship
        .card
        .as_ref()
        .map_or(0, |c| c.hull.saturating_sub(ship.damage.len() as u16));
    fx.set_counter(ship, id, Counter::Hull, hull);
    moments::resolve_destruction(st, id, hull > 0, fx);
    true
}

pub(crate) fn withdraw(st: &mut GameState, id: ObjectId, fx: &mut Effects) -> bool {
    let Some(ship) = st.ship(id) else {
        return false;
    };
    let edge = if ship.owner == PlayerId::Host { 8 } else { 4 };
    super::reserve::withdraw(st, id, edge, fx).is_ok()
}
