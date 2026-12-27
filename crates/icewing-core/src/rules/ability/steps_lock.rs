//! Kroki namierzeń (krok P.13.2, P-D14 pkt 3, LOCK): zdobycie, zerwanie, przeniesienie
//! namierzeń wielu statków.
//!
//! Pochodzenie: odpowiednik `ActionsHolder.AcquireTargetLock`, `TargetLocksRule.cs` i kart
//! przenoszących namierzenia FlyCasual (github.com/Sandrem/FlyCasual, commit c5ed93ae, MIT,
//! Copyright (c) 2018 Sandrem; `NOTICE`); kodu C# nie kopiujemy. Reguły jak przy akcji
//! namierzenia (`rules\actions.rs`): nowe namierzenie zdejmuje dotychczasowe (TL-2, RR LOCK),
//! zjonizowany go nie zdobywa (`tokens::gained`); zasięgu karta nie sprawdza (pilnuje go zbiór
//! celów w danych).

use crate::ability::{LockOp, Side};
use crate::geometry::ObjectId;
use crate::state::{GameState, PlayerId, Token};

use super::super::Effects;
use super::super::tokens::{break_locks, gain, gained, lose};
use super::Frame;
use super::eval::Env;
use super::steps_basic::Flow;

/// Namierzenie `who` na `on` (bez sprawdzania zasięgu); `by` = gracz efektu.
pub(crate) fn acquire(
    state: &mut GameState,
    by: PlayerId,
    who: ObjectId,
    on: ObjectId,
    fx: &mut Effects,
) {
    if who == on || !state.lock_target(on) || super::super::actions::lock_forbidden(state, who, on)
    {
        return;
    }
    super::super::actions::prepare_lock(state, who, on, fx);
    let Some(ship) = state.ships.get_mut(&who) else {
        return;
    };
    let token = Token::Lock { target: on };
    if gain(ship, who, token, fx) {
        gained(state, by, who, token, fx);
    }
}

pub(crate) fn exec(state: &mut GameState, fx: &mut Effects, f: &Frame, op: &LockOp) -> Flow {
    let env = Env {
        st: state,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    match op {
        LockOp::BreakAll { who } | LockOp::BreakAssigned { who } => {
            let Some(target) = env.ship(*who) else {
                return Flow::Next;
            };
            for (&id, ship) in &mut state.ships {
                if id == target {
                    if matches!(op, LockOp::BreakAll { .. }) {
                        break_locks(ship, id, fx);
                    }
                } else {
                    let t = Token::Lock { target };
                    for _ in 0..ship.token_count(t) {
                        lose(ship, id, t, fx);
                    }
                }
            }
        }
        LockOp::Acquire { who, on } => {
            if let (Some(a), Some(b)) = (env.ship(*who), env.object(*on)) {
                acquire(state, f.owner, a, b, fx);
            }
        }
        LockOp::Break { who, on } => {
            if let (Some(a), Some(b)) = (env.ship(*who), env.object(*on))
                && let Some(ship) = state.ships.get_mut(&a)
            {
                let t = Token::Lock { target: b };
                for _ in 0..ship.token_count(t) {
                    lose(ship, a, t, fx);
                }
            }
        }
        LockOp::MoveAll { held_by, on, to } => {
            let (Some(on), Some(to)) = (env.ship(*on), env.ship(*to)) else {
                return Flow::Next;
            };
            let lock = Token::Lock { target: on };
            let holders: Vec<ObjectId> = state
                .ships
                .iter()
                .filter(|(id, s)| {
                    **id != to
                        && s.token_count(lock) > 0
                        && match held_by {
                            Side::Friendly => super::hooks::friendly(state, f.src.ship, **id),
                            Side::Enemy => s.owner != f.owner,
                            Side::Any => true,
                        }
                })
                .map(|(id, _)| *id)
                .collect();
            for h in holders {
                if let Some(ship) = state.ships.get_mut(&h) {
                    for _ in 0..ship.token_count(lock) {
                        lose(ship, h, lock, fx);
                    }
                }
                let by = state.ship(h).map_or(f.owner, |s| s.owner);
                acquire(state, by, h, to, fx);
            }
        }
    }
    Flow::Next
}
