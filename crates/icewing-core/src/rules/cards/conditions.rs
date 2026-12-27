//! Kod per karta: karty stanu (krok P.13.5, PLAN.md P-D14 pkt 8): tajne stany Zam Wesell.
//!
//! Pochodzenie: logika zasad przeniesiona z FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`):
//! `Content\SecondEdition\Standard\Pilots\Separatists\FiresprayClassPatrolCraft\ZamWesell.cs`
//! (`AssignSecretCondition`, `AfterAttack`, `CheckCombatFinishCondition`,
//! `RemoveOwnConditions`), `Content\SecondEdition\Standard\Upgrades\Crew\ZamWesell.cs`; kodu C#
//! nie kopiujemy.
//!
//! Różnica wobec FlyCasual (tam stan zakryty to obiekt znany obu stronom, ukryty tylko w
//! interfejsie): u nas tożsamość karty zakrytej jest tajna jak tarcza manewru (`fair.rs`).
//! Przy przypisaniu właściciel podaje sam commit ([`secret_commit`], `AbilityInput::Commit`),
//! a stan trzyma kartę z pustym kluczem i commitem (`ShipCondition::secret`); przy odkryciu
//! podaje klucz i nonce (`AbilityInput::Reveal`), niezgodność albo karta spoza zestawu Zam
//! Wesell = odmowa (`BadInput`), jak `DialMismatch` przy tarczy. Sekret trzyma aplikacja
//! (`*.icesecret`, krok P.13.6), nie stan.
//!
//! Chwile (wpis karty w danych, kroki i warunki z tego pliku):
//! - "During the System Phase, you may assign 1 of your secret conditions to yourself
//!   facedown" -> [`SpecialId::ZamWesellSecretCondition`];
//! - "Reveal it after you defend" (obowiązek, `Event(Defended, This)`) i "At the end of the
//!   Engagement Phase, if this card is facedown and you are in an enemy ship's firing arc, you
//!   may reveal this card" -> [`SpecialId::ZamWesellReveal`]; po odkryciu obowiązki karty
//!   stanu z bieżącego momentu (np. "After you defend, Zam Wesell recovers 1 [Charge]") idą do
//!   kolejki jak przy zdarzeniu;
//! - "At the start of the System Phase, remove this condition" także dla karty zakrytej (bez
//!   programu) -> [`SpecialId::ZamWesellCleanup`].

use crate::action::{AbilityDeny, AbilityInput, ActionError, Event};
use crate::geometry::ObjectId;
use crate::state::{Digest, GameState, MAX_CONDITIONS, PlayerId, Secret32, ShipCondition, UndoOp};

use super::super::Effects;
use super::super::ability::moments::enqueue_card_musts;
use super::super::ability::steps_basic::Flow;
use super::super::ability::{AbilityRef, Wait};
use super::SpecialId;
use crate::signal::CardSlot;

/// Tajne karty stanu Zam Wesell (klucze `conditions.json`).
pub const ZAM_WESELL_SECRETS: [&str; 2] = ["youshouldthankme", "youdbettermeanbusiness"];

/// Commit tajnej karty stanu: `blake3(postcard(xws) || nonce)` (jak commit tarczy w
/// `fair::dial_commit`: postcard jest samoograniczający, nonce ma stałą długość).
pub fn secret_commit(xws: &str, nonce: &Secret32) -> Digest {
    let mut h = blake3::Hasher::new();
    h.update(&postcard::to_allocvec(xws).expect("serializacja klucza"));
    h.update(nonce);
    *h.finalize().as_bytes()
}

/// Karta tajna z zestawu Zam Wesell przypisana przez gracza `owner` (zakryta albo odkryta).
fn zam_card(c: &ShipCondition, owner: PlayerId) -> bool {
    c.from == owner && (c.secret.is_some() || ZAM_WESELL_SECRETS.contains(&c.xws.as_str()))
}

/// Zakryta tajna karta gracza `owner` na statku `ship`.
fn facedown(state: &GameState, ship: ObjectId, owner: PlayerId) -> Option<u32> {
    state
        .ship(ship)?
        .conditions
        .iter()
        .find(|c| c.from == owner && c.secret.is_some())
        .map(|c| c.id)
}

/// Lista kart stanu statku na `after` z wpisem cofania (`UndoOp::Conditions`).
fn set_conditions(
    state: &mut GameState,
    ship: ObjectId,
    after: Vec<ShipCondition>,
    fx: &mut Effects,
) {
    let Some(s) = state.ships.get_mut(&ship) else {
        return;
    };
    if s.conditions == after {
        return;
    }
    let before = core::mem::replace(&mut s.conditions, after.clone());
    fx.ops.push(UndoOp::Conditions {
        ship,
        before,
        after,
    });
}

pub(super) fn cond(st: &GameState, src: AbilityRef, owner: PlayerId, id: SpecialId) -> bool {
    match id {
        SpecialId::ZamWesellFacedown => facedown(st, src.ship, owner).is_some(),
        SpecialId::ZamWesellAssigned => st
            .ship(src.ship)
            .is_some_and(|s| s.conditions.iter().any(|c| zam_card(c, owner))),
        _ => false,
    }
}

/// Krok: przypisanie (czeka na commit właściciela) albo odkrycie (czeka na klucz i nonce).
pub(super) fn exec(state: &mut GameState, fx: &mut Effects, i: usize, id: SpecialId) -> Flow {
    let f = &state.abilities.runs[i];
    let (ship, owner) = (f.src.ship, f.owner);
    match id {
        SpecialId::ZamWesellSecretCondition => {
            if state
                .ship(ship)
                .is_none_or(|s| s.conditions.len() >= MAX_CONDITIONS)
            {
                return Flow::Next;
            }
            Flow::Wait(owner, Wait::Special { id, ship, data: 0 })
        }
        SpecialId::ZamWesellReveal => match facedown(state, ship, owner) {
            Some(c) => Flow::Wait(owner, Wait::Special { id, ship, data: c }),
            None => Flow::Next,
        },
        SpecialId::ZamWesellCleanup => {
            let Some(s) = state.ship(ship) else {
                return Flow::Next;
            };
            let (gone, keep): (Vec<ShipCondition>, Vec<ShipCondition>) = s
                .conditions
                .iter()
                .cloned()
                .partition(|c| zam_card(c, owner));
            set_conditions(state, ship, keep, fx);
            for c in gone {
                fx.events.push(Event::ConditionChanged {
                    ship,
                    xws: c.xws,
                    assigned: false,
                });
            }
            Flow::Next
        }
        _ => Flow::Next,
    }
}

/// Wejście przebiegu czekającego w kroku [`exec`].
pub(super) fn input(
    state: &mut GameState,
    fx: &mut Effects,
    i: usize,
    id: SpecialId,
    ship: ObjectId,
    data: u32,
    inp: &AbilityInput,
) -> Result<Flow, ActionError> {
    let bad = Err(ActionError::AbilityDenied {
        reason: AbilityDeny::BadInput,
    });
    let f = state.abilities.runs[i].clone();
    let may = f.mode == crate::ability::Mode::May;
    match (id, inp) {
        (SpecialId::ZamWesellSecretCondition, AbilityInput::Commit(digest)) => {
            let Some(s) = state.ship(ship) else {
                return Ok(Flow::Next);
            };
            let mut list = s.conditions.clone();
            let cid = state.abilities.next_condition;
            state.abilities.next_condition = cid.wrapping_add(1);
            list.push(ShipCondition {
                id: cid,
                xws: String::new(),
                from: f.owner,
                secret: Some(*digest),
                pilot_damage: None,
                mission_points: 0,
            });
            set_conditions(state, ship, list, fx);
            fx.events.push(Event::ConditionChanged {
                ship,
                xws: String::new(),
                assigned: true,
            });
            Ok(Flow::Next)
        }
        // Zdolność kliknięta (`May`): rezygnacja bez przypisania albo bez odkrycia.
        (
            SpecialId::ZamWesellSecretCondition | SpecialId::ZamWesellReveal,
            AbilityInput::No | AbilityInput::Done,
        ) if may => Ok(Flow::Next),
        (SpecialId::ZamWesellReveal, AbilityInput::Reveal { xws, nonce }) => {
            let Some(s) = state.ship(ship) else {
                return Ok(Flow::Next);
            };
            let Some(k) = s.conditions.iter().position(|c| c.id == data) else {
                return bad;
            };
            let ok = ZAM_WESELL_SECRETS.contains(&xws.as_str())
                && s.conditions[k].secret == Some(secret_commit(xws, nonce))
                // Karta stanu jest jedna: ta sama nie może już leżeć odkryta.
                && !state
                    .ships
                    .values()
                    .flat_map(|s| &s.conditions)
                    .any(|c| c.from == f.owner && c.xws == *xws);
            if !ok {
                return bad;
            }
            // Przy końcu walki You Should Thank Me wymaga jednoczesnego
            // wydania dwóch ładunków. Odkrycie po obronie jest niezależne.
            if f.ctx.moment.is_none()
                && xws == "youshouldthankme"
                && !super::super::ability::eval::charge_slot(s, f.src.card)
                    .is_some_and(|(counter, _)| s.counter(counter) >= 2)
            {
                return Err(ActionError::AbilityDenied {
                    reason: AbilityDeny::CannotPay,
                });
            }
            let mut list = s.conditions.clone();
            list[k].xws.clone_from(xws);
            list[k].secret = None;
            set_conditions(state, ship, list, fx);
            fx.events.push(Event::ConditionChanged {
                ship,
                xws: xws.clone(),
                assigned: true,
            });
            // Obowiązki odkrytej karty z momentu, z którego wyszło odkrycie (po obronie).
            if let Some(m) = f.ctx.moment {
                enqueue_card_musts(state, m, ship, CardSlot::Condition(data), fx);
            } else {
                fx.events.push(Event::SecretRevealedAtEnd { ship });
            }
            Ok(Flow::Next)
        }
        _ => bad,
    }
}
