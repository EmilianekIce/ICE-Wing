//! Karta i zasady (krok P.13.2, P-D14 pkt 3): karty stanu (`Condition`), żetony na karcie
//! (`CardToken`), reguły czasowe (`Timed`: zapis i wygaśnięcie; haki liczy P.13.4), skutki
//! odroczone (`Later`), zastąpienie zdobycia żetonu (`ReplaceEvent`).
//!
//! Pochodzenie: odpowiednik `Conditions\*.cs`, `GenericUpgrade.Tokens` (żetony na karcie),
//! `RulesList\*` z wyjątkami czasowymi i "instead" przy żetonach (`Tokens.AssignToken` z
//! `TokenIsAssigned`) FlyCasual (github.com/Sandrem/FlyCasual, commit c5ed93ae, MIT, Copyright
//! (c) 2018 Sandrem; `NOTICE`); kodu C# nie kopiujemy.
//!
//! `ReplaceEvent` (P-D14 pkt 5): tylko dla momentu `TokenGained`. Cofa to jedno zdobycie
//! (żeton, który statek nadal ma, schodzi; przy zagłuszeniu znika ostatnie zobowiązanie
//! wyboru tego statku) i opcjonalnie daje żeton innemu statkowi. Świadome ograniczenie:
//! namierzenia zerwane przez zjonizowanie nie wracają.

use crate::ability::{CardTokenOp, ConditionOp, Step, TokenSel};
use crate::action::Event;
use crate::geometry::ObjectId;
use crate::signal::CardSlot;
use crate::state::{
    CardState, ChoiceKind, GameState, MAX_CONDITIONS, PendingKind, PlayerId, ShipCondition, Token,
    UndoOp,
};

use super::super::Effects;
use super::super::tokens::{gain, gained, lose};
use super::eval::{Env, token_of};
use super::steps_basic::Flow;
use super::{Delayed, Frame, MAX_TIMED, TimedRule};

fn give(state: &mut GameState, by: PlayerId, id: ObjectId, t: Token, fx: &mut Effects) {
    if let Some(ship) = state.ships.get_mut(&id)
        && gain(ship, id, t, fx)
    {
        gained(state, by, id, t, fx);
    }
}

/// Żetony na karcie przed zmianą.
pub(crate) fn card_tokens(state: &GameState, ship: ObjectId, card: CardSlot) -> CardState {
    state
        .ship(ship)
        .and_then(|s| s.card_state.get(&card))
        .cloned()
        .unwrap_or_default()
}

/// Zapis żetonów na karcie z wpisem cofania i zdarzeniem.
pub(crate) fn set_card_tokens(
    state: &mut GameState,
    ship: ObjectId,
    card: CardSlot,
    after: CardState,
    fx: &mut Effects,
) {
    let before = card_tokens(state, ship, card);
    let Some(s) = state.ships.get_mut(&ship) else {
        return;
    };
    if before == after {
        return;
    }
    if after.tokens.is_empty() && after.fuses == 0 {
        s.card_state.remove(&card);
    } else {
        s.card_state.insert(card, after.clone());
    }
    fx.events.push(Event::CardTokensChanged {
        ship,
        card,
        tokens: after.tokens.iter().map(|(t, n)| (*t, *n)).collect(),
        added: after.fuses > before.fuses
            || after
                .tokens
                .iter()
                .any(|(t, n)| *n > before.tokens.get(t).copied().unwrap_or(0)),
    });
    fx.ops.push(UndoOp::CardTokens {
        ship,
        card,
        before,
        after,
    });
}

/// Zmiana liczby bezpieczników po obu stronach karty.
pub(crate) fn adjust_fuses(
    state: &mut GameState,
    id: ObjectId,
    card: CardSlot,
    n: i8,
    fx: &mut Effects,
) -> u8 {
    let mut cs = card_tokens(state, id, card);
    cs.fuses = cs.fuses.saturating_add_signed(n);
    let count = cs.fuses;
    set_card_tokens(state, id, card, cs, fx);
    count
}

/// Zdejmuje z karty do `n` pasujących żetonów (rosnąco po rodzaju); zwraca zdjęte.
pub(crate) fn take_from_card(
    state: &mut GameState,
    env_sel: impl Fn(Token) -> bool,
    ship: ObjectId,
    card: CardSlot,
    n: u16,
    fx: &mut Effects,
) -> Vec<Token> {
    let mut cs = card_tokens(state, ship, card);
    let mut out = Vec::new();
    let kinds: Vec<Token> = cs.tokens.keys().copied().filter(|t| env_sel(*t)).collect();
    for t in kinds {
        while out.len() < usize::from(n) {
            let Some(c) = cs.tokens.get_mut(&t) else {
                break;
            };
            *c -= 1;
            out.push(t);
            if *c == 0 {
                cs.tokens.remove(&t);
                break;
            }
        }
    }
    set_card_tokens(state, ship, card, cs, fx);
    out
}

pub(crate) fn set_conditions(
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
    // Żetony leżące na zdjętej karcie stanu schodzą razem z nią.
    let gone: Vec<u32> = before
        .iter()
        .filter(|b| !after.iter().any(|a| a.id == b.id))
        .map(|b| b.id)
        .collect();
    fx.ops.push(UndoOp::Conditions {
        ship,
        before,
        after,
    });
    for id in gone {
        set_card_tokens(
            state,
            ship,
            CardSlot::Condition(id),
            CardState::default(),
            fx,
        );
    }
}

fn reserves_damage(state: &GameState, ship: ObjectId, id: u32) -> bool {
    state
        .ship(ship)
        .and_then(|s| super::program(state, s, CardSlot::Condition(id)))
        .is_some_and(|program| {
            program
                .passives
                .iter()
                .any(|p| p.hook == crate::ability::Hook::ReplaceCriticalWithPilot)
        })
}

fn pilot_cards(state: &GameState, target: ObjectId) -> Vec<crate::state::DamageKind> {
    let Some(s) = state.ship(target) else {
        return Vec::new();
    };
    let pool = super::super::damage::pool(state, s.owner);
    crate::state::DamageKind::ALL
        .into_iter()
        .filter(|kind| kind.is_pilot() && pool[kind.index()] > 0)
        .collect()
}

pub(super) fn select_pilot_damage(
    state: &mut GameState,
    fx: &mut Effects,
    target: ObjectId,
    owner: PlayerId,
    index: u8,
) -> Result<(), crate::action::ActionError> {
    let bad = crate::action::ActionError::AbilityDenied {
        reason: crate::action::AbilityDeny::BadInput,
    };
    let kind = *pilot_cards(state, target)
        .get(usize::from(index))
        .ok_or(bad)?;
    let mut list = state.ship(target).ok_or(bad)?.conditions.clone();
    let card = list
        .iter_mut()
        .find(|c| {
            c.from == owner && c.pilot_damage.is_none() && reserves_damage(state, target, c.id)
        })
        .ok_or(bad)?;
    card.pilot_damage = Some(kind);
    fx.events
        .push(Event::PilotDamageSelected { ship: target, kind });
    set_conditions(state, target, list, fx);
    Ok(())
}

pub(crate) fn exec(state: &mut GameState, fx: &mut Effects, f: &Frame, s: &Step) -> Flow {
    let env = Env {
        st: state,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    match s {
        Step::Condition(op, xws, who) => {
            let Some(t) = env.ship(*who) else {
                return Flow::Next;
            };
            if !state.ships.contains_key(&t) {
                return Flow::Next;
            }
            match op {
                ConditionOp::Assign | ConditionOp::AssignCopy => {
                    // Przy przekazaniu tej samej karty (Hunted) jej program nadal
                    // pochodzi z eskadry gracza, który ją przypisał na początku.
                    let from = match f.src.card {
                        CardSlot::Condition(id) => state
                            .ship(f.src.ship)
                            .and_then(|s| s.conditions.iter().find(|c| c.id == id && c.xws == *xws))
                            .map_or(f.owner, |c| c.from),
                        _ => f.owner,
                    };
                    // Zwykła karta przechodzi na nowy statek. Wiele egzemplarzy
                    // może współistnieć na różnych statkach bez duplikatów na celu.
                    let holders: Vec<ObjectId> = state
                        .ships
                        .iter()
                        .filter(|(id, _)| *op == ConditionOp::Assign || **id == t)
                        .filter(|(_, s)| {
                            s.conditions.iter().any(|c| c.xws == *xws && c.from == from)
                        })
                        .map(|(id, _)| *id)
                        .collect();
                    let pilot_damage = holders.iter().find_map(|h| {
                        state.ships[h]
                            .conditions
                            .iter()
                            .find(|c| c.xws == *xws && c.from == from)
                            .and_then(|c| c.pilot_damage)
                    });
                    let mission_points = holders
                        .iter()
                        .find_map(|h| {
                            state.ships[h]
                                .conditions
                                .iter()
                                .find(|c| c.xws == *xws && c.from == from)
                                .map(|c| c.mission_points)
                        })
                        .unwrap_or(0);
                    for h in holders {
                        let mut list = state.ships[&h].conditions.clone();
                        list.retain(|c| !(c.xws == *xws && c.from == from));
                        set_conditions(state, h, list, fx);
                        fx.events.push(Event::ConditionChanged {
                            ship: h,
                            xws: xws.clone(),
                            assigned: false,
                        });
                    }
                    let mut list = state.ships[&t].conditions.clone();
                    if list.len() < MAX_CONDITIONS {
                        let id = state.abilities.next_condition;
                        state.abilities.next_condition = id.wrapping_add(1);
                        list.push(ShipCondition {
                            id,
                            xws: xws.clone(),
                            from,
                            secret: None,
                            pilot_damage,
                            mission_points,
                        });
                        set_conditions(state, t, list, fx);
                        fx.events.push(Event::ConditionChanged {
                            ship: t,
                            xws: xws.clone(),
                            assigned: true,
                        });
                        if pilot_damage.is_none() && reserves_damage(state, t, id) {
                            let options = pilot_cards(state, t)
                                .into_iter()
                                .map(|kind| crate::ability::Opt {
                                    label: kind.title().to_string(),
                                    cost: Vec::new(),
                                    steps: Vec::new(),
                                })
                                .collect::<Vec<_>>();
                            if !options.is_empty() {
                                return Flow::Wait(from, super::Wait::Option(options));
                            }
                        }
                    }
                }
                ConditionOp::Remove => {
                    let mut list = state.ships[&t].conditions.clone();
                    let n = list.len();
                    list.retain(|c| c.xws != *xws);
                    if list.len() != n {
                        set_conditions(state, t, list, fx);
                        fx.events.push(Event::ConditionChanged {
                            ship: t,
                            xws: xws.clone(),
                            assigned: false,
                        });
                    }
                }
            }
            Flow::Next
        }
        Step::CardToken(op, sel, n) => {
            let (ship, card) = (f.src.ship, f.src.card);
            let n = u16::try_from(env.num(n).clamp(0, 32)).unwrap_or(0);
            let matcher = |t: Token| env.tokens_match(sel, t);
            match op {
                CardTokenOp::Place => {
                    let token = match sel {
                        TokenSel::Kind(k) => token_of(*k),
                        TokenSel::Ev => f.ctx.ev_token,
                        _ => None,
                    };
                    if let Some(t) = token.filter(|t| !matches!(t, Token::Lock { .. })) {
                        let mut cs = card_tokens(state, ship, card);
                        let c = cs.tokens.entry(t).or_insert(0);
                        *c = c.saturating_add(n.max(1));
                        set_card_tokens(state, ship, card, cs, fx);
                    }
                }
                CardTokenOp::Take | CardTokenOp::ReleaseAll => {
                    let take = if matches!(op, CardTokenOp::ReleaseAll) {
                        u16::MAX
                    } else {
                        n
                    };
                    let all = matches!(op, CardTokenOp::ReleaseAll);
                    let sel_fn = |t: Token| all || matcher(t);
                    let list: Vec<Token> = {
                        let cs = card_tokens(state, ship, card);
                        cs.tokens.keys().copied().filter(|t| sel_fn(*t)).collect()
                    };
                    let taken = take_from_card(state, |t| list.contains(&t), ship, card, take, fx);
                    for t in taken {
                        give(state, f.owner, ship, t, fx);
                    }
                }
            }
            Flow::Next
        }
        Step::Timed {
            hook,
            value,
            who,
            until,
            per,
        } => {
            use crate::ability::{Hook, ShipRef, Until};
            // Wpływ na premię broni dotyczy także zdalnego atakującego.
            // Nie otwieramy innym efektom wyboru żetonu jako statku.
            let unit = match (hook, who, until) {
                (Hook::RangeBonus, ShipRef::Attacker, Until::EndOfAttack) => {
                    env.fight().map(|a| a.attacker)
                }
                _ => env.ship(*who),
            };
            if let Some(id) = unit
                && state.abilities.timed.len() < MAX_TIMED
            {
                let v = i32::from(*value).saturating_mul(per.as_ref().map_or(1, |p| env.num(p)));
                state.abilities.timed.push(TimedRule {
                    src: f.src,
                    ship: id,
                    hook: hook.clone(),
                    value: v,
                    until: *until,
                });
            }
            Flow::Next
        }
        Step::Later { at, steps } => {
            if state.abilities.delayed.len() < MAX_TIMED {
                state.abilities.delayed.push(Delayed {
                    src: f.src,
                    owner: f.owner,
                    ctx: f.ctx.clone(),
                    at: at.clone(),
                    steps: steps.clone(),
                });
            }
            Flow::Next
        }
        Step::ReplaceEvent { redirect } => {
            let m = f
                .ctx
                .moment
                .and_then(|id| state.abilities.moments.iter().find(|m| m.id == id))
                .filter(|m| m.ev == crate::ability::Ev::TokenGained)
                .and_then(|m| m.token.map(|t| (m.subject, t)));
            let redirect = redirect.and_then(|r| env.ship(r));
            let Some((ship, t)) = m else {
                return Flow::Next;
            };
            if let Some(s) = state.ships.get_mut(&ship)
                && s.token_count(t) > 0
            {
                lose(s, ship, t, fx);
                if t == Token::Jam {
                    let jam = PendingKind::Choice {
                        choice: ChoiceKind::Jam,
                    };
                    if let Some(i) = state
                        .pending
                        .iter()
                        .rposition(|p| p.ship == ship && p.kind == jam)
                    {
                        let item = state.pending.remove(i);
                        fx.ops.push(UndoOp::Pending {
                            item,
                            index: u16::try_from(i).unwrap_or(u16::MAX),
                            added: false,
                        });
                    }
                }
            }
            if let Some(r) = redirect {
                give(state, f.owner, r, t, fx);
            }
            Flow::Next
        }
        _ => Flow::Next,
    }
}
