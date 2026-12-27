//! Faza końcowa: zdjęcie okrągłych żetonów, odnawianie ładunków i Mocy (krok 10c.2). Wołane
//! z `phases::on_phase_start(End)`, w jednym wpisie logu i cofania z `NextPhase`.
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Rules\RulesList\EndPhaseCleanupRule.cs`,
//! `ChargeRule.cs`, `ForceRule.cs` (gałęzie END-*, CHG-*, FRC-*, PH-17 w docs/flycasual-port.md;
//! kolejność XWA wg docs/rules-notes.md p. 1 i 6: najpierw żetony, potem odnawianie).
//!
//! Gałęzie:
//! - END-5 (`EndPhaseCleanupRule.cs:54-55, 68`): żetony tymczasowe znikają; klasy z
//!   [`super::tokens`] (zielone, potem pomarańczowe; w tym promień ściągający, TRB-6).
//!   KeepEndTokens chroni wskazane żetony bez zdarzeń utraty i ponownego zdobycia.
//! - PH-17 (XWA): sprzątanie przed odnawianiem (FlyCasual: odnawianie przed sprzątaniem).
//! - CHG-1, CHG-2 (`ChargeRule.cs:13-18`, `GenericShipCore.cs:391-400`): ładunki pilota
//!   `+charge_recover`, nie ponad wartość startową; ujemne odbiera, nie poniżej 0.
//! - CHG-3, CHG-4 (`ChargeRule.cs:21-33`): każde ulepszenie tak samo ze swoim
//!   `charge_recover` (karta dwustronna: wartości aktywnej strony, `charges_b`/`charge_recover_b`
//!   po obróceniu; XWA, PLAN.md 10c.2 p. 10); broń specjalna nie ma osobnej gałęzi (jedno źródło: `recovers` z danych,
//!   bez podwójnego liczenia z FlyCasual, docs/flycasual-port.md P8).
//! - FRC-1 (`ForceRule.cs:9-21`; XWA): Moc `+force_recover` (maksimum z kart dających Moc,
//!   liczone przy budowaniu karty), nie ponad pojemność. NoRecurringForce usuwa symbol Mocy.

use crate::ability::Hook;
use crate::action::Event;
use crate::geometry::ObjectId;
use crate::reducer::set_counter;
use crate::state::{Counter, GameState, Token, UndoOp};

use super::Effects;
use super::ability::{eval::token_of, hooks};
use super::tokens::end_phase_order;

/// Zdjęcie żetonów okrągłych ze wszystkich statków (rosnąco po identyfikatorze): jedno
/// odwrócenie i jedno zdarzenie na statek.
pub(crate) fn cleanup(state: &mut GameState, fx: &mut Effects) {
    // Najpierw sprawdź reguły wszystkich kart w tym samym stanie sprzed sprzątania.
    let mut plans = Vec::new();
    for (&id, ship) in &state.ships {
        let mut gone: Vec<(Token, u16)> = ship
            .tokens
            .iter()
            .filter(|(t, _)| end_phase_order(**t).is_some())
            .filter_map(|(&t, &n)| {
                let mut keep = 0u16;
                hooks::visit(
                    state,
                    id,
                    ship,
                    None,
                    |h| match h {
                        Hook::KeepEndTokens(None) => Some(()),
                        Hook::KeepEndTokens(Some(kind)) if token_of(*kind) == Some(t) => Some(()),
                        _ => None,
                    },
                    |(), value| {
                        keep = keep.saturating_add(u16::try_from(value).unwrap_or(u16::MAX))
                    },
                );
                (n > keep).then(|| (t, n - keep))
            })
            .collect();
        if gone.is_empty() {
            continue;
        }
        // Najpierw zielone, potem pomarańczowe; w obrębie koloru kolejność żetonów w enumie.
        gone.sort_by_key(|(t, _)| (end_phase_order(*t), *t));
        plans.push((id, gone));
    }
    for (id, gone) in plans {
        let ship = state.ships.get_mut(&id).expect("statek sprzątania");
        for &(token, removed) in &gone {
            let left = ship.token_count(token) - removed;
            if left == 0 {
                ship.tokens.remove(&token);
            } else {
                ship.tokens.insert(token, left);
            }
        }
        fx.ops.push(UndoOp::TokensCleared {
            ship: id,
            tokens: gone.clone(),
        });
        fx.events.push(Event::TokensCleared {
            ship: id,
            tokens: gone,
        });
    }
}

/// Licznik po odnowieniu o `recover`: dodatnie dokłada do `max` (licznik już wyższy zostaje),
/// ujemne odbiera, nie poniżej 0.
pub fn recovered(current: u16, max: u16, recover: i8) -> u16 {
    let r = u16::from(recover.unsigned_abs());
    if recover > 0 {
        if current >= max {
            current
        } else {
            current.saturating_add(r).min(max)
        }
    } else {
        current.saturating_sub(r)
    }
}

/// Te same odnowienia przy wyborze efektu z karty i przy rozliczeniu fazy.
pub(super) fn recovery_plan(state: &GameState, id: ObjectId) -> Vec<(Counter, u16, i8)> {
    let Some(ship) = state.ship(id) else {
        return Vec::new();
    };
    let Some(card) = &ship.card else {
        return Vec::new();
    };
    let mut plan = vec![(Counter::Charges, card.charges, card.charge_recover)];
    if card.force_recover != 0
        && super::ability::hooks::last(state, id, ship, |h| {
            (*h == crate::ability::Hook::NoRecurringForce).then_some(())
        })
        .is_none()
    {
        plan.push((Counter::Force, card.force, card.force_recover));
    }
    for (i, u) in card.upgrades.iter().enumerate() {
        if let Ok(i) = u8::try_from(i) {
            // Wartości aktywnej strony karty dwustronnej (PLAN.md 10c.2 p. 10).
            let b = ship.flipped.contains(&i);
            plan.push((
                Counter::UpgradeCharges(i),
                u.charges_on(b),
                u.charge_recover_on(b),
            ));
        }
    }
    for (counter, max, n) in &mut plan {
        if *n <= 0 {
            continue;
        }
        let cancelled = state
            .abilities
            .timed
            .iter()
            .filter(|r| r.ship == id && r.hook == crate::ability::Hook::PreventRecovery(*counter))
            .count();
        let missing = max.saturating_sub(ship.counter(*counter));
        *n = (*n)
            .min(i8::try_from(missing).unwrap_or(i8::MAX))
            .saturating_sub(i8::try_from(cancelled).unwrap_or(i8::MAX))
            .max(0);
    }
    plan
}

/// Odnawianie ładunków i Mocy wszystkich statków z kartą (rosnąco po identyfikatorze).
pub(crate) fn recover(state: &mut GameState, fx: &mut Effects) {
    let ids: Vec<_> = state.ships.keys().copied().collect();
    for id in ids {
        let plan = recovery_plan(state, id);
        let Some(ship) = state.ships.get_mut(&id) else {
            continue;
        };
        for (counter, max, r) in plan {
            if r == 0 {
                continue;
            }
            let from = ship.counter(counter);
            let to = recovered(from, max, r);
            if to != from {
                set_counter(ship, counter, to);
                push_counter(fx, id, counter, from, to);
            }
        }
    }
}

fn push_counter(fx: &mut Effects, ship: ObjectId, counter: Counter, from: u16, to: u16) {
    fx.ops.push(UndoOp::Counter {
        ship,
        counter,
        from,
        to,
    });
    fx.events.push(Event::CounterChanged {
        ship,
        counter,
        from,
        to,
    });
}
