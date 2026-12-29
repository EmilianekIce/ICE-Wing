//! Kroki i koszty zakresu P.13.1 (P-D14 pkt 3): żetony i liczniki, obrót karty, sterowanie
//! (`If`, `ForEach`, `Choose`, `ChooseBy`, `May`), wybory statków, liczby i karty.
//!
//! Pochodzenie: odpowiednik części zdolności FlyCasual (github.com/Sandrem/FlyCasual, commit
//! c5ed93ae, MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `Abilities\TemplateAbilities\
//! AbilityParts\*.cs` (`AssignToken`, `RemoveToken`, `TransferToken`, `RestoreCharge`,
//! `SpendCharge`, `FlipCard`, `SelectShip`); kodu C# nie kopiujemy.
//!
//! Żetony idą przez `rules::tokens` (skutki zagłuszenia i jonizacji jak przy każdym innym
//! żetonie); liczniki przy odnawianiu do wartości z karty (licznik już wyższy zostaje).
//! Krok na statku, którego nie ma (zniszczony, zdjęty), jest pomijany.

use crate::ability::{CardSel, Cost, Res, SetRef, ShipRef, Step, TokenSel};
use crate::action::Event;
use crate::geometry::ObjectId;
use crate::reducer::flip_card;
use crate::signal::CardSlot;
use crate::state::{Counter, GameState, PlayerId, Token, UndoOp};

use super::super::Effects;
use super::super::tokens::{gain, gained, lose};
use super::eval::{Env, token_of};
use super::run::child;
use super::{Frame, Wait};

/// Co dalej po kroku.
pub(crate) enum Flow {
    Next,
    /// Pomiń resztę tej gałęzi, np. skutki zależne od wykonania dodatkowego ataku.
    Finish,
    /// Ramka potomna (licznik rodzica przesuwa się przed nią).
    Push(Box<Frame>),
    Wait(PlayerId, Wait),
    Abort,
}

/// Najwięcej żetonów albo jednostek licznika w jednym kroku.
const MAX_STEP_N: i32 = 32;

fn amount(v: i32) -> u16 {
    u16::try_from(v.clamp(0, MAX_STEP_N)).unwrap_or(0)
}

/// +1 żeton ze skutkami przy nałożeniu; `by` = gracz, którego efekt dał żeton.
fn give(state: &mut GameState, by: PlayerId, id: ObjectId, token: Token, fx: &mut Effects) {
    if let Some(ship) = state.ships.get_mut(&id)
        && gain(ship, id, token, fx)
    {
        gained(state, by, id, token, fx);
    }
}

/// Licznik na wartość `to` z wpisem cofania i zdarzeniem (dla wejść przebiegu).
pub(crate) fn set_counter_fx(
    state: &mut GameState,
    id: ObjectId,
    counter: Counter,
    to: u16,
    fx: &mut Effects,
) {
    if let Some(ship) = state.ships.get_mut(&id) {
        fx.set_counter(ship, id, counter, to);
    }
}

/// Przenosząc namierzenie, zmieniamy statek, który je utrzymuje.
/// Sprawdzamy wybór przed utratą żetonu także dla automatycznego wyboru.
pub(super) fn transferable(state: &GameState, t: Token, to: Option<ObjectId>) -> bool {
    match (t, to) {
        (Token::Lock { target }, Some(id)) => {
            id != target
                && state.lock_target(target)
                && !super::super::actions::lock_forbidden(state, id, target)
        }
        _ => true,
    }
}

/// -1 żeton `t` statku `ship`: wydanie (`pay`) albo zdjęcie; przy `to` żeton przechodzi.
pub(crate) fn take_one(
    state: &mut GameState,
    fx: &mut Effects,
    by: PlayerId,
    ship: ObjectId,
    t: Token,
    pay: bool,
    to: Option<ObjectId>,
) {
    if !super::hooks::can_remove(state, ship, t) {
        return;
    }
    let Some(s) = state.ships.get_mut(&ship) else {
        return;
    };
    if s.token_count(t) == 0 {
        return;
    }
    if pay {
        fx.events.push(Event::TokenSpent { ship, token: t });
    }
    lose(s, ship, t, fx);
    // Krok P.13.3: żeton wydany w trakcie ataku (`Cond::SpentInAttack`).
    if pay {
        super::super::combat::note_spent(state, ship, t, fx);
    }
    if let Some(to) = to {
        if let Token::Lock { target } = t {
            super::steps_lock::acquire(state, by, to, target, fx);
        } else {
            give(state, by, to, t, fx);
        }
    }
}

/// Wydaje broniący się albo atakujący, żeton traci jego właściciel.
pub(crate) fn pay_shared(
    state: &mut GameState,
    fx: &mut Effects,
    ship: ObjectId,
    holder: ObjectId,
    token: Token,
) {
    let strain = super::hooks::shared_sources(state, ship)
        .iter()
        .any(|s| s.holder == holder && s.strain);
    if let Some(s) = state.ships.get_mut(&holder) {
        let owner = s.owner;
        fx.events.push(Event::TokenSpent { ship, token });
        lose(s, holder, token, fx);
        if strain {
            give(state, owner, holder, Token::Strain, fx);
        }
    }
}

/// Zdejmuje (albo wydaje) `left` pasujących żetonów statku `ship`. Gdy pasuje kilka rodzajów,
/// a nie bierze się wszystkich, wybiera właściciel statku (`Wait::Token`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn take_tokens(
    state: &mut GameState,
    fx: &mut Effects,
    i: usize,
    ship: ObjectId,
    sel: &TokenSel,
    mut left: u8,
    pay: bool,
    to: Option<ObjectId>,
) -> Flow {
    let f = state.abilities.runs[i].clone();
    while left > 0 {
        let env = Env {
            st: state,
            src: f.src,
            owner: f.owner,
            ctx: &f.ctx,
        };
        let Some(s) = state.ship(ship) else {
            break;
        };
        let owner = s.owner;
        let list: Vec<(Token, u16)> = env
            .matching(s, sel)
            .into_iter()
            .filter(|(t, _)| super::hooks::can_remove(state, ship, *t))
            .filter(|(t, _)| transferable(state, *t, to))
            .filter(|(t, _)| !pay || super::hooks::can_spend(state, ship, *t))
            .collect();
        if pay && to.is_none() {
            let providers: Vec<_> = super::shared_tokens(state, ship)
                .into_iter()
                .filter(|(_, t)| env.tokens_match(sel, *t))
                .collect();
            if let Some(&(holder, token)) = providers.first() {
                if !list.is_empty() || providers.len() > 1 {
                    return Flow::Wait(
                        owner,
                        Wait::Token {
                            ship,
                            sel: sel.clone(),
                            left,
                            pay,
                            to,
                        },
                    );
                }
                pay_shared(state, fx, ship, holder, token);
                super::super::combat::note_spent(state, ship, token, fx);
                left -= 1;
                continue;
            }
        }
        let total: u32 = list.iter().map(|(_, n)| u32::from(*n)).sum();
        let Some(&(first, _)) = list.first() else {
            break;
        };
        if list.len() > 1 && total > u32::from(left) {
            return Flow::Wait(
                owner,
                Wait::Token {
                    ship,
                    sel: sel.clone(),
                    left,
                    pay,
                    to,
                },
            );
        }
        take_one(state, fx, f.owner, ship, first, pay, to);
        left -= 1;
    }
    Flow::Next
}

/// Koszt (sprawdzony w całości przed pierwszym pobraniem).
pub(crate) fn pay(state: &mut GameState, fx: &mut Effects, i: usize, c: &Cost) -> Flow {
    let f = state.abilities.runs[i].clone();
    let env = Env {
        st: state,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    let counter_cost =
        |card: Option<(ObjectId, CardSlot)>, n: u8| -> Option<(ObjectId, Counter, u16)> {
            let (id, slot) = card?;
            let (counter, _) = super::eval::charge_slot(state.ship(id)?, slot)?;
            let have = state.ship(id)?.counter(counter);
            have.checked_sub(u16::from(n)).map(|to| (id, counter, to))
        };
    let plan = match c {
        Cost::ChargePerTarget | Cost::ForcePerTarget => {
            let amount = env.target_cost(c);
            return pay(state, fx, i, &amount);
        }
        Cost::Charge(n) => counter_cost(Some((f.src.ship, f.src.card)), *n),
        // Krok P.13.2: ładunek ulepszenia z wyboru; przy kilku pasujących wybiera właściciel.
        Cost::ChargeOf(sel @ CardSel::Upgrade { .. }, n) => {
            let Some((ship, cards)) = env.card_candidates(sel) else {
                return Flow::Abort;
            };
            let ok: Vec<CardSlot> = cards
                .into_iter()
                .filter(|c| counter_cost(Some((ship, *c)), *n).is_some())
                .collect();
            match ok.as_slice() {
                [] => return Flow::Abort,
                [c] => counter_cost(Some((ship, *c)), *n),
                _ => {
                    let owner = state.ship(ship).map_or(f.owner, |s| s.owner);
                    return Flow::Wait(
                        owner,
                        Wait::PayCard {
                            ship,
                            cards: ok,
                            n: *n,
                        },
                    );
                }
            }
        }
        Cost::ChargeOf(sel, n) => counter_cost(env.card(sel), *n),
        Cost::Force(n) => {
            let Some(ship) = state.ships.get_mut(&f.src.ship) else {
                return Flow::Abort;
            };
            return if fx.spend_force(ship, f.src.ship, u16::from(*n)) {
                Flow::Next
            } else {
                Flow::Abort
            };
        }
        Cost::Shield(n) => {
            let counter = Counter::Shields;
            state
                .ship(f.src.ship)
                .and_then(|s| s.counter(counter).checked_sub(u16::from(*n)))
                .map(|to| (f.src.ship, counter, to))
        }
        Cost::Token(sel, n) => {
            return take_tokens(state, fx, i, f.src.ship, sel, *n, true, None);
        }
        Cost::TokenOf(r, sel, n) => {
            let Some(id) = env.ship(*r) else {
                return Flow::Abort;
            };
            return take_tokens(state, fx, i, id, sel, *n, true, None);
        }
        // Krok P.13.2: wydanie namierzenia statku karty na wskazany statek.
        Cost::LockOn(r) => {
            let Some(on) = env.object(*r) else {
                return Flow::Abort;
            };
            let lock = crate::state::Token::Lock { target: on };
            take_one(state, fx, f.owner, f.src.ship, lock, true, None);
            return Flow::Next;
        }
        // Krok P.13.2: żetony z tej karty.
        Cost::CardToken(sel, n) => {
            let m = |t| env.tokens_match(sel, t);
            let list: Vec<crate::state::Token> =
                super::steps_card::card_tokens(state, f.src.ship, f.src.card)
                    .tokens
                    .keys()
                    .copied()
                    .filter(|t| m(*t))
                    .collect();
            super::steps_card::take_from_card(
                state,
                |t| list.contains(&t),
                f.src.ship,
                f.src.card,
                u16::from(*n),
                fx,
            );
            return Flow::Next;
        }
        // Krok P.13.3: wydanie wyników kości bieżącego okna.
        Cost::DieResult(face, n) => return super::steps_dice::pay_die(state, fx, &f, *face, *n),
    };
    match plan {
        Some((id, counter, to)) => {
            set_counter_fx(state, id, counter, to, fx);
            Flow::Next
        }
        None => Flow::Abort,
    }
}

/// Krok zdolności.
pub(crate) fn exec(state: &mut GameState, fx: &mut Effects, i: usize, s: &Step) -> Flow {
    let f = state.abilities.runs[i].clone();
    let env = Env {
        st: state,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    match s {
        Step::ReviewMotion => Flow::Wait(
            f.owner,
            Wait::MoveReview {
                ship: f.src.ship,
                obstacle: f.ctx.obstacle,
            },
        ),
        Step::FinishReview(until) => {
            let Some(parent) = i
                .checked_sub(1)
                .and_then(|i| state.abilities.runs.get_mut(i))
            else {
                return Flow::Abort;
            };
            let Some((_, Wait::MoveReview { ship, obstacle })) = parent.wait else {
                return Flow::Abort;
            };
            if ship != f.src.ship || obstacle != f.ctx.obstacle {
                return Flow::Abort;
            }
            parent.wait = None;
            if let Some(object) = obstacle {
                parent.pc = parent.steps.len() as u8;
                if let Some(until) = until
                    && state.abilities.timed.len() < super::MAX_TIMED
                {
                    state.abilities.timed.push(super::TimedRule {
                        src: f.src,
                        ship,
                        hook: crate::ability::Hook::IgnoreObstacle(object),
                        value: 0,
                        until: *until,
                    });
                }
                if f.ctx.maneuver.is_some() {
                    super::super::activation::obstacle_ignored(state, ship);
                }
            } else {
                parent.pc += 1;
            }
            Flow::Next
        }
        Step::CheckRedDifficulty => {
            if let Some(m) = f.ctx.maneuver {
                let run = crate::rules::ManeuverRun {
                    maneuver: m.maneuver,
                    difficulty: m.difficulty,
                    replaced: None,
                };
                crate::rules::check_difficulty(state, f.src.ship, &run, fx);
                super::moments::resume_maneuver(state, f.src.ship, f.ctx.moment, fx);
            }
            Flow::Next
        }
        Step::SkipManeuver => {
            if super::super::activation::skip_maneuver(state, f.src.ship, fx) {
                Flow::Next
            } else {
                Flow::Finish
            }
        }
        Step::StashIllicit | Step::RevealIllicit => {
            let reveal = matches!(s, Step::RevealIllicit);
            if state.abilities.illicit.contains_key(&f.src.ship) != reveal
                || super::illicit_options(state, f.src.ship).next().is_none()
                || !super::equipment::available(state, f.src.ship, f.src.ship)
            {
                return Flow::Finish;
            }
            Flow::Wait(f.owner, Wait::Illicit { reveal })
        }
        Step::StoreCard | Step::ExchangeIllicits | Step::AssignUpgrade(_) => {
            if let Some((id, CardSlot::Upgrade(idx))) = f.ctx.card {
                match s {
                    Step::StoreCard => state.abilities.runs[i].ctx.stored_card = Some((id, idx)),
                    Step::ExchangeIllicits => {
                        if let Some(other) = f.ctx.stored_card {
                            super::equipment::exchange(state, other, (id, idx), fx);
                        }
                    }
                    Step::AssignUpgrade(who) => {
                        if let Some(to) = env.ship(*who) {
                            super::equipment::assign(state, (id, idx), to, fx);
                        }
                    }
                    _ => {}
                }
            }
            Flow::Next
        }
        Step::EquipSwitch(who) => {
            if let Some(id) = env.ship(*who) {
                super::equipment::add_switch(state, id, fx);
            }
            Flow::Next
        }
        Step::RotateShip(who, turns) => {
            if let Some(id) = env.ship(*who)
                && let Some(ship) = state.ships.get_mut(&id)
            {
                // Obrót w miejscu nie jest manewrem. Nie generuje zdarzeń ruchu,
                // a kwadratowa podstawka zajmuje nadal ten sam obszar.
                let from = ship.pose;
                let to = crate::geometry::Pose::new(
                    from.x,
                    from.y,
                    from.heading + i32::from(*turns) * 90_000,
                );
                ship.pose = to;
                fx.ops.push(UndoOp::Pose {
                    ship: id,
                    from,
                    to,
                    dial_executed: None,
                });
            }
            Flow::Next
        }
        Step::SetTurret(who, to) => {
            if let Some(id) = env.ship(*who)
                && let Some(owner) = state.ship(id).map(|ship| ship.owner)
                && super::super::targeting::check_rotate(state, owner, id, *to).is_ok()
                && let Some(ship) = state.ships.get_mut(&id)
                && ship.turret != *to
            {
                let from = core::mem::replace(&mut ship.turret, *to);
                fx.ops.push(UndoOp::Turret {
                    ship: id,
                    from,
                    to: *to,
                });
                fx.events.push(Event::TurretRotated {
                    ship: id,
                    from,
                    to: *to,
                });
            }
            Flow::Next
        }
        Step::RotateTurret(who) => {
            let Some((id, ship)) = env
                .ship(*who)
                .and_then(|id| state.ship(id).map(|ship| (id, ship)))
            else {
                return Flow::Next;
            };
            let double = super::super::weapons(ship)
                .iter()
                .any(|(_, w)| w.arc == super::super::ArcKind::DoubleTurret);
            let options: Vec<_> = crate::rules::TurretFacing::ALL
                .into_iter()
                .filter(|to| {
                    *to != ship.turret
                        && (!double || *to != ship.turret.opposite())
                        && super::super::targeting::check_rotate(state, ship.owner, id, *to).is_ok()
                })
                .map(|to| crate::ability::Opt {
                    label: format!("{to:?}"),
                    cost: Vec::new(),
                    steps: vec![Step::SetTurret(*who, to)],
                })
                .collect();
            match options.as_slice() {
                [] => Flow::Next,
                [option] => Flow::Push(Box::new(child(&f, Vec::new(), option.steps.clone()))),
                _ => Flow::Wait(ship.owner, Wait::Option(options)),
            }
        }
        Step::FaceTurret(who, target) => {
            use crate::ability::{ArcSel, Opt};
            use crate::rules::TurretFacing as Facing;
            let (Some(id), Some(t)) = (env.ship(*who), env.object(*target)) else {
                return Flow::Next;
            };
            let Some(ship) = state.ship(id) else {
                return Flow::Next;
            };
            let options: Vec<_> = [
                (Facing::Front, ArcSel::Front, "Front"),
                (Facing::Right, ArcSel::Right, "Right"),
                (Facing::Rear, ArcSel::Rear, "Rear"),
                (Facing::Left, ArcSel::Left, "Left"),
            ]
            .into_iter()
            .filter(|(to, arc, _)| {
                *to != ship.turret
                    && env.in_arc(id, t, arc)
                    && super::super::targeting::check_rotate(state, ship.owner, id, *to).is_ok()
            })
            .map(|(to, _, label)| Opt {
                label: label.to_owned(),
                cost: Vec::new(),
                steps: vec![Step::SetTurret(*who, to)],
            })
            .collect();
            match options.as_slice() {
                [] => Flow::Next,
                [option] => Flow::Push(Box::new(child(&f, Vec::new(), option.steps.clone()))),
                _ => Flow::Wait(ship.owner, Wait::Option(options)),
            }
        }
        Step::PinpointTractorArray => {
            let id = f.src.ship;
            // Koszt Pinpoint ma własną kontynuację po obrocie wieżyczki.
            // Zwykłe gained dodałoby drugą decyzję do kolejki.
            let gained = state
                .ships
                .get_mut(&id)
                .is_some_and(|ship| gain(ship, id, Token::Tractor, fx));
            // Holowanie w Salvage wyklucza beczkę i dopalacz, ale nie obrót.
            let move_after = gained && super::steps_move::first_tractor(state, id, 1);
            Flow::Wait(
                f.owner,
                Wait::Action {
                    ship: id,
                    kinds: Some(vec![crate::squad::BarKind::RotateArc]),
                    color: Some(crate::squad::Difficulty::White),
                    even_stressed: false,
                    gain_on_attempt: None,
                    grant: super::Grant::Pinpoint { move_after },
                },
            )
        }
        Step::Gain(who, tt, n) => {
            let (Some(id), Some(token)) = (env.ship(*who), token_of(*tt)) else {
                return Flow::Next;
            };
            let n = amount(env.num(n));
            for _ in 0..n {
                let start = fx.events.len();
                give(state, f.owner, id, token, fx);
                if matches!(f.src.card,CardSlot::Obstacle(_)) && f.ctx.obstacle.is_some()
                    && fx.events[start..].iter().any(|e| matches!(e, Event::TokenAdded {ship,token:t,..} if *ship==id && *t==token))
                {
                    fx.events.push(Event::ObstacleToken { ship: id, token });
                }
            }
            Flow::Next
        }
        Step::Remove(who, sel, n) => match env.ship(*who) {
            Some(id) => {
                let n = u8::try_from(amount(env.num(n))).unwrap_or(0);
                take_tokens(state, fx, i, id, sel, n, false, None)
            }
            None => Flow::Next,
        },
        Step::Transfer { from, to, sel, n } => match (env.ship(*from), env.ship(*to)) {
            (Some(a), Some(b)) => {
                let n = u8::try_from(amount(env.num(n))).unwrap_or(0);
                take_tokens(state, fx, i, a, sel, n, false, Some(b))
            }
            _ => Flow::Next,
        },
        Step::Recover(who, res, n) | Step::Lose(who, res, n) => {
            let Some(id) = env.ship(*who) else {
                return Flow::Next;
            };
            let n = amount(env.num(n));
            let Some((sid, counter, max)) = env.res(id, res) else {
                return Flow::Next;
            };
            let Some(from) = state.ship(sid).map(|s| s.counter(counter)) else {
                return Flow::Next;
            };
            let to = if matches!(s, Step::Recover(..)) {
                if let Counter::UpgradeCharges(i) = counter
                    && let Some(u) = state
                        .ship(sid)
                        .and_then(|s| s.card.as_ref())
                        .and_then(|c| c.upgrades.get(usize::from(i)))
                    && super::super::devices::cannot_reload(&u.card.xws)
                {
                    return Flow::Next;
                }
                from.saturating_add(n).min(max.max(from))
            } else {
                from.saturating_sub(n)
            };
            let _: &Res = res;
            set_counter_fx(state, sid, counter, to, fx);
            Flow::Next
        }
        Step::Flip(sel) => {
            if let Some((id, CardSlot::Upgrade(c))) = env.card(sel)
                && let Some(ship) = state.ships.get_mut(&id)
                && ship
                    .card
                    .as_ref()
                    .and_then(|k| k.upgrades.get(usize::from(c)))
                    .is_some_and(|u| u.dual)
            {
                flip_card(ship, id, c, &mut fx.events, &mut fx.ops);
            }
            Flow::Next
        }
        Step::If(c, a, b) => {
            let v = if env.cond(c) { a } else { b };
            if v.is_empty() {
                Flow::Next
            } else {
                Flow::Push(Box::new(child(&f, Vec::new(), v.clone())))
            }
        }
        Step::ForEach(set, body) => {
            let items: Vec<ObjectId> = match set {
                SetRef::Where(s) => env.set(s),
                SetRef::Targets => f.ctx.targets.iter().flatten().copied().collect(),
            };
            let Some((&first, rest)) = items.split_first() else {
                return Flow::Next;
            };
            if body.is_empty() {
                return Flow::Next;
            }
            let mut c = child(&f, Vec::new(), body.clone());
            c.ctx.each = Some(first);
            c.each = rest.to_vec();
            Flow::Push(Box::new(c))
        }
        // Bez żadnej opłacalnej opcji krok przepada ("zrób ile się da"), zamiast czekać bez
        // wyjścia (recenzja P.13.1).
        Step::Choose(opts) if !opts.iter().any(|o| env.can_pay(&o.cost)) => Flow::Next,
        Step::Choose(opts) => Flow::Wait(f.owner, Wait::Option(opts.clone())),
        Step::OpponentChooses(opts) => {
            if opts.iter().any(|o| env.can_pay(&o.cost)) {
                Flow::Wait(f.owner.opponent(), Wait::Option(opts.clone()))
            } else {
                Flow::Next
            }
        }
        Step::ChooseBy(who, opts) => {
            let Some(target) = env.ship(*who) else {
                return Flow::Next;
            };
            let Some(chooser) = state.ship(target).map(|s| s.owner) else {
                return Flow::Next;
            };
            if matches!(who, ShipRef::Target(_)) {
                fx.events.push(Event::AbilityTargeted {
                    ship: f.src.ship,
                    card: f.src.card,
                    target,
                });
            }
            let ok: Vec<usize> = (0..opts.len())
                .filter(|k| env.can_pay(&opts[*k].cost))
                .collect();
            match ok.as_slice() {
                [] => Flow::Next,
                // Jedna wykonalna opcja: bez okna (P-D14 pkt 6; żetony są jawne).
                [k] => Flow::Push(Box::new(child(
                    &f,
                    opts[*k].cost.clone(),
                    opts[*k].steps.clone(),
                ))),
                _ => Flow::Wait(chooser, Wait::Option(opts.clone())),
            }
        }
        Step::May(_, steps) => Flow::Wait(f.owner, Wait::YesNo(steps.clone())),
        Step::OpponentChoosesShips(spec) => {
            let available = env.set(spec).len();
            if available == 0 {
                state.abilities.runs[i].ctx.targets.push(Vec::new());
                return Flow::Next;
            }
            // Jeżeli przeciwnik wystawił jeden statek, The Child obejmuje tylko ten statek.
            let mut spec = spec.clone();
            let cap = u8::try_from(available).unwrap_or(u8::MAX);
            spec.count = (spec.count.0.min(cap), spec.count.1.min(cap));
            Flow::Wait(f.owner.opponent(), Wait::Ships(spec))
        }
        Step::RemoveRedOrOrange(who) | Step::RemoveRed(who) => {
            use crate::ability::{Cond, LockOp, Num, Opt, ShipRef, ShipSet, TokenType};
            let Some(target) = env.ship(*who) else {
                return Flow::Next;
            };
            let Some(ship) = state.ship(target) else {
                return Flow::Next;
            };
            let mut options = Vec::new();
            for kind in [
                TokenType::Stress,
                TokenType::Strain,
                TokenType::Deplete,
                TokenType::Ion,
                TokenType::Jam,
                TokenType::Tractor,
                TokenType::Disarm,
            ] {
                if token_of(kind).is_some_and(|t| {
                    ship.token_count(t) > 0
                        && super::hooks::can_remove(state, target, t)
                        && (!matches!(s, Step::RemoveRed(_))
                            || super::super::tokens::color(t)
                                == super::super::tokens::TokenColor::Red)
                }) {
                    options.push(Opt {
                        label: format!("{kind:?}"),
                        cost: Vec::new(),
                        steps: vec![Step::Remove(*who, TokenSel::Kind(kind), Num::N(1))],
                    });
                }
            }
            let holders = ShipSet {
                cond: Cond::HasLock {
                    who: ShipRef::Each,
                    on: *who,
                },
                ..ShipSet::default()
            };
            if !env.set(&holders).is_empty() {
                let key = ShipRef::Target(f.ctx.targets.len() as u8);
                options.push(Opt {
                    label: "Remove an incoming lock".into(),
                    cost: Vec::new(),
                    steps: vec![
                        Step::ChooseShips(holders),
                        Step::Lock(LockOp::Break { who: key, on: *who }),
                    ],
                });
            }
            match options.as_slice() {
                [] => Flow::Next,
                [o] => Flow::Push(Box::new(child(&f, Vec::new(), o.steps.clone()))),
                _ => Flow::Wait(f.owner, Wait::Option(options)),
            }
        }
        Step::RememberMatchedAction => {
            if let Some((kind, _)) = f.ctx.granted {
                super::moments::remember_action(state, f.src.ship, kind);
            }
            Flow::Next
        }
        Step::SharedToken(kind, from) => {
            super::steps_dice::shared(state, fx, &f, *kind, *from, None)
        }
        Step::MatchAgilityToManeuver => {
            // Po SLAM w tej samej rundzie możliwe są dwa różne manewry.
            let mut speeds = Vec::new();
            for rule in &state.abilities.timed {
                if rule.ship == f.src.ship
                    && rule.hook == crate::ability::Hook::ExecutedSpeed
                    && !speeds.contains(&rule.value)
                {
                    speeds.push(rule.value);
                }
            }
            let options: Vec<_> = speeds
                .into_iter()
                .map(|speed| crate::ability::Opt {
                    label: format!("Speed {speed}"),
                    cost: Vec::new(),
                    steps: vec![Step::Timed {
                        hook: crate::ability::Hook::AgilityValue,
                        value: speed.clamp(0, 5) as i8,
                        per: None,
                        who: crate::ability::ShipRef::This,
                        until: crate::ability::Until::EndOfAttack,
                    }],
                })
                .collect();
            match options.as_slice() {
                [] => Flow::Next,
                [o] => Flow::Push(Box::new(child(&f, Vec::new(), o.steps.clone()))),
                _ => Flow::Wait(f.owner, Wait::Option(options)),
            }
        }
        Step::PreventRecovery(who) => {
            let Some(id) = env.ship(*who) else {
                return Flow::Next;
            };
            let options: Vec<_> = super::super::end_phase::recovery_plan(state, id)
                .into_iter()
                .filter_map(|(counter, _, n)| {
                    if n <= 0 {
                        return None;
                    }
                    let label = match counter {
                        Counter::Charges => "Pilot charge".to_owned(),
                        Counter::Force => "Force".to_owned(),
                        Counter::UpgradeCharges(i) => state
                            .ship(id)?
                            .card
                            .as_ref()?
                            .upgrades
                            .get(usize::from(i))?
                            .card
                            .name
                            .clone(),
                        _ => return None,
                    };
                    Some(crate::ability::Opt {
                        label,
                        cost: Vec::new(),
                        steps: vec![Step::Timed {
                            hook: crate::ability::Hook::PreventRecovery(counter),
                            value: 1,
                            per: None,
                            who: *who,
                            until: crate::ability::Until::EndOfPhase,
                        }],
                    })
                })
                .collect();
            match options.as_slice() {
                [] => Flow::Next,
                [o] => Flow::Push(Box::new(child(&f, Vec::new(), o.steps.clone()))),
                _ => Flow::Wait(f.owner, Wait::Option(options)),
            }
        }
        Step::ChooseUpTo(spec, limit) => {
            let count = usize::from(amount(env.num(limit))).min(env.set(spec).len());
            if count == 0 {
                state.abilities.runs[i].ctx.targets.push(Vec::new());
                return Flow::Next;
            }
            let mut spec = spec.clone();
            spec.count = (0, count as u8);
            Flow::Wait(f.owner, Wait::Ships(spec))
        }
        Step::ChooseShips(spec) => {
            let cands = env.set(spec);
            if cands.len() <= usize::from(spec.count.0) {
                // "If able": za mało kandydatów, żeby wybierać -> wszyscy (albo pusta grupa,
                // kroki na tym celu są pomijane); recenzja P.13.1.
                let take = cands.len().min(usize::from(spec.count.1));
                state.abilities.runs[i]
                    .ctx
                    .targets
                    .push(cands[..take].to_vec());
                Flow::Next
            } else {
                Flow::Wait(f.owner, Wait::Ships(spec.clone()))
            }
        }
        Step::ChooseNumber(n) => {
            let max = u8::try_from(env.num(n).clamp(0, 127)).unwrap_or(0);
            if max == 0 {
                state.abilities.runs[i].ctx.chosen = Some(0);
                Flow::Next
            } else {
                Flow::Wait(f.owner, Wait::Number(max))
            }
        }
        Step::ChooseCard(sel) => {
            let cands = env.card_candidates(sel);
            let owner = cands
                .as_ref()
                .and_then(|(id, _)| state.ship(*id))
                .map(|s| s.owner);
            match (cands, owner) {
                (Some((id, list)), Some(owner)) if list.len() > 1 => Flow::Wait(
                    owner,
                    Wait::Card {
                        ship: id,
                        cards: list,
                    },
                ),
                (Some((id, list)), _) => {
                    state.abilities.runs[i].ctx.card = list.first().map(|c| (id, *c));
                    Flow::Next
                }
                (None, _) => {
                    state.abilities.runs[i].ctx.card = None;
                    Flow::Next
                }
            }
        }
        // Krok P.13.2.
        Step::DropCommando { .. }
        | Step::LaunchSwarm(_)
        | Step::AlignSwarm(_)
        | Step::DeployProbe(_)
        | Step::DamageRemote(_)
        | Step::Drop { .. }
        | Step::Launch { .. }
        | Step::LaunchBomb(_)
        | Step::DropEquipment(_)
        | Step::RemoveDevice
        | Step::PlaceProbe
        | Step::RelocateTeam
        | Step::PreventDetonation
        | Step::RepeatDeviceDie
        | Step::FinishActivation
        | Step::FuseDevice
        | Step::AdjustDevice { .. }
        | Step::PlaceObstacle { .. } => super::super::devices::exec(state, fx, &f, s),
        Step::Reposition(kind) => super::steps_move::choose(state, &f, *kind),
        Step::DestroyedStraight => super::steps_move::destroyed_straight(state, fx, &f),
        Step::StraightBoost => super::steps_move::straight_boost(state, fx, &f),
        Step::MirrorDial => super::steps_move::mirror(state, fx, &f),
        Step::Destroy(who) => {
            if let Some(id) = env.ship(*who) {
                set_counter_fx(state, id, Counter::Hull, 0, fx);
            }
            Flow::Next
        }
        Step::ChangeDial(..)
        | Step::ChangeSpeed(_)
        | Step::AdjacentSpeed(_)
        | Step::FasterBasic(_)
        | Step::Navigate(_) => super::steps_move::choose_dial(&env, s),
        Step::InspectDamage(who) => {
            if let Some(ship) = env.ship(*who)
                && let Some(n) = super::super::damage::inspection(state, ship)
            {
                Flow::Wait(
                    f.owner,
                    Wait::Inspect {
                        ship,
                        n,
                        roll: None,
                    },
                )
            } else {
                Flow::Next
            }
        }
        Step::ChooseDamage(who) => {
            let Some(ship) = env.ship(*who).and_then(|id| state.ship(id)) else {
                return Flow::Finish;
            };
            let picks: Vec<_> = ship
                .damage
                .iter()
                .filter(|c| !c.faceup)
                .filter_map(|c| c.kind)
                .map(|k| crate::ability::Opt {
                    label: k.title().into(),
                    cost: vec![],
                    steps: vec![],
                })
                .collect();
            if picks.is_empty() {
                Flow::Finish
            } else {
                Flow::Wait(f.owner, Wait::Option(picks))
            }
        }
        Step::AdjustFuses(n) => {
            super::steps_card::adjust_fuses(state, f.src.ship, f.src.card, *n, fx);
            Flow::Next
        }
        Step::DurgeRepair => {
            if super::super::tel::durge(state, f.src.ship, fx) {
                Flow::Next
            } else {
                Flow::Abort
            }
        }
        Step::DiscardAllDamage => {
            if super::super::tel::discard_damage(state, f.src.ship, fx) {
                Flow::Next
            } else {
                Flow::Abort
            }
        }
        Step::WithdrawPlayerEdge => {
            if super::super::tel::withdraw(state, f.src.ship, fx) {
                Flow::Finish
            } else {
                Flow::Abort
            }
        }
        Step::WithdrawAtEdge => {
            if super::super::reserve::flee_instead(state, f.src.ship, fx).is_ok() {
                Flow::Finish
            } else {
                Flow::Abort
            }
        }
        Step::ClaimMissionPoint => {
            if let CardSlot::Condition(id) = f.src.card
                && let Some(ship) = state.ship(f.src.ship)
            {
                let mut list = ship.conditions.clone();
                if let Some(c) = list.iter_mut().find(|c| c.id == id)
                    && super::super::mission::take_point(state, ship.owner, fx)
                {
                    c.mission_points = c.mission_points.saturating_add(1);
                    super::steps_card::set_conditions(state, f.src.ship, list, fx);
                }
            }
            Flow::Next
        }
        Step::GuessDial(r) => {
            if let Some(ship) = env.ship(*r)
                && state
                    .ship(ship)
                    .and_then(|s| s.card.as_ref())
                    .is_some_and(|c| !c.dial.is_empty())
            {
                Flow::Wait(f.owner, Wait::GuessDial { ship })
            } else {
                Flow::Abort
            }
        }
        Step::ResetOnMatch(r) => {
            let actual = env
                .ship(*r)
                .and_then(|id| state.dials.get(&id))
                .and_then(|d| d.shown.or(d.revealed));
            if actual.is_some() && actual == f.ctx.guess && state.dials.contains_key(&f.src.ship) {
                Flow::Wait(f.owner, Wait::Recommit { ship: f.src.ship })
            } else {
                Flow::Next
            }
        }
        Step::ShowDial | Step::InspectDial(_) => {
            let ship = if let Step::InspectDial(r) = s {
                let Some(id) = env.ship(*r) else {
                    return Flow::Abort;
                };
                if state.ship(id).is_some_and(|s| s.owner == f.owner) {
                    return Flow::Next;
                }
                id
            } else {
                f.src.ship
            };
            match state.dials.get(&ship) {
                Some(dial)
                    if dial.revealed.is_none()
                        && dial.shown.is_none()
                        && state.phase == crate::state::Phase::System =>
                {
                    Flow::Wait(dial.owner, Wait::ShowDial { ship })
                }
                _ => Flow::Next,
            }
        }
        Step::Lock(op) => super::steps_lock::exec(state, fx, &f, op),
        Step::CoordinateGroup(_) | Step::Perform { .. } | Step::GrantAction { .. } => {
            super::steps_action::exec(state, fx, &f, s)
        }
        Step::Damage { .. }
        | Step::UnshieldedHits(..)
        | Step::Repair { .. }
        | Step::RepairMany { .. }
        | Step::Expose { .. }
        | Step::RollBy { .. }
        | Step::Roll { .. }
        | Step::RepairOwnDamage
        | Step::RepairAgain
        | Step::SelectStartingDamage
        | Step::DealFacedown(_)
        | Step::SufferToCancel(_) => super::steps_damage::exec(state, fx, &f, s),
        Step::Condition(..)
        | Step::CardToken(..)
        | Step::Timed { .. }
        | Step::Later { .. }
        | Step::ReplaceEvent { .. } => super::steps_card::exec(state, fx, &f, s),
        // Krok P.13.3.
        Step::RepeatAbilityRoll(filter) => {
            let [.., parent, _] = state.abilities.runs.as_slice() else {
                return Flow::Abort;
            };
            let Some((_, Wait::DiceReview { ship, color, .. })) = parent.wait else {
                return Flow::Abort;
            };
            let count = f
                .ctx
                .rolled
                .iter()
                .filter(|v| filter.is_none_or(|k| k == **v))
                .count();
            if count == 0 || ship != f.src.ship {
                return Flow::Abort;
            }
            Flow::Wait(
                f.owner,
                Wait::Roll {
                    count: count as u8,
                    color,
                    roll: None,
                },
            )
        }
        Step::RollAgain | Step::RerollMatching(..) => super::steps_dice::exec(state, fx, &f, s),
        Step::DiceChangeAny(_) | Step::ResolveNamedResult => {
            use crate::state::DieFace::*;
            let faces = super::super::combat::current_faces(state);
            let (to, player) = if let Step::DiceChangeAny(to) = s {
                (to, f.owner)
            } else {
                let Some(roller) = f.ctx.ev else {
                    return Flow::Next;
                };
                let Some(to) = state.abilities.timed.iter().find_map(|r| match &r.hook {
                    crate::ability::Hook::NamedResult(face)
                        if r.ship == roller
                            && r.src.ship == f.src.ship
                            && r.src.card == f.src.card =>
                    {
                        Some(face)
                    }
                    _ => None,
                }) else {
                    return Flow::Next;
                };
                if faces.contains(to) {
                    return Flow::Next;
                }
                (to, state.unit_owner(roller).unwrap_or(f.owner))
            };
            let options: Vec<_> = [Blank, Focus, Hit, Crit, Evade]
                .into_iter()
                .filter(|from| from != to && faces.contains(from))
                .map(|from| crate::ability::Opt {
                    label: format!("{from:?} → {to:?}"),
                    cost: Vec::new(),
                    steps: vec![Step::DiceChange {
                        from,
                        to: *to,
                        count: crate::ability::Num::N(1),
                    }],
                })
                .collect();
            match options.as_slice() {
                [] => Flow::Next,
                [option] => Flow::Push(Box::new(child(&f, Vec::new(), option.steps.clone()))),
                _ => Flow::Wait(player, Wait::Option(options)),
            }
        }
        Step::DiceChange { .. }
        | Step::DiceChangeFirst { .. }
        | Step::DiceAdd(_)
        | Step::DiceReroll { .. }
        | Step::RerollChosen
        | Step::RerollRequired { .. }
        | Step::AcceptHit(_)
        | Step::AddAttackDieUpTo(_)
        | Step::DiceCancel { .. }
        | Step::AttackDiceMod(_)
        | Step::DefenseDiceMod(_)
        | Step::AttackFlag(_)
        | Step::BonusAttack { .. } => super::steps_dice::exec(state, fx, &f, s),
        // Krok P.13.5: kod per karta.
        Step::Special(id) => super::super::cards::exec(state, fx, i, *id),
    }
}
