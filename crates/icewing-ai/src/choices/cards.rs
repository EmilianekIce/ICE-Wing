//! Card input follows the public top frame. Resolve only the immediate,
//! deterministic effects of an answer. Random effects need a separate roll.
use super::{durability, input, legal, positions, severity, token_value};
use crate::{Decision, Level, tactics};
use icewing_core::{
    Action, Event, GameState, PlayerId,
    ability::{Num, RepairSel, ShipRef, ShipSet, Step},
    action::{AbilityInput as Input, ShipAction},
    geometry::{MoveKind, ObjectId},
    rules::{
        self, TurretFacing,
        ability::{self, Frame, Grant, Wait},
        cards::{SpecialId, ZAM_WESELL_SECRETS},
    },
    signal::CardSlot,
    squad::Difficulty,
    state::{Counter, DieFace, ModSource, RollOutcome, RollSpec, Token},
};

fn immediate(st: &GameState, me: PlayerId, ev: &Event) -> i32 {
    let side = |id| if st.unit_owner(id) == Some(me) { 1 } else { -1 };
    match *ev {
        Event::TokenAdded { ship, token, .. } => side(ship) * token_value(token),
        Event::TokenRemoved { ship, token, .. } => -side(ship) * token_value(token),
        Event::CounterChanged {
            ship,
            counter,
            from,
            to,
        } => {
            let weight = match counter {
                Counter::Hull | Counter::Shields => 20,
                Counter::Force => 7,
                _ => 3,
            };
            side(ship) * weight * (i32::from(to) - i32::from(from))
        }
        Event::DiceModified {
            roll,
            ref before,
            ref after,
            ..
        } => {
            let value = |faces: &[DieFace]| {
                faces
                    .iter()
                    .map(|face| match face {
                        DieFace::Crit => 18,
                        DieFace::Hit | DieFace::Evade => 16,
                        DieFace::Focus => 4,
                        DieFace::Blank => 0,
                    })
                    .sum::<i32>()
            };
            let delta = value(after) - value(before);
            if st.roll_results.get(&roll).is_some_and(|r| r.owner == me) {
                delta
            } else {
                -delta
            }
        }
        Event::Moved {
            ship,
            from,
            to,
            ref touched,
            ..
        } => st.ship(ship).map_or(0, |s| {
            side(ship)
                * (positions::position(st, s, to)
                    - positions::position(st, s, from)
                    - 14 * touched.len() as i32)
        }),
        Event::PoseSet { object, from, to } => st.ship(object).map_or(0, |s| {
            side(object) * (positions::position(st, s, to) - positions::position(st, s, from))
        }),
        Event::ShipDestroyed { ship, .. } | Event::ShipFled { ship, .. } => -100 * side(ship),
        Event::AbilityFinished {
            cancelled: true, ..
        } => -20,
        _ => 0,
    }
}

fn choose(
    st: &GameState,
    me: PlayerId,
    level: Level,
    answers: impl IntoIterator<Item = Input>,
) -> Option<Decision> {
    let mut best = None;
    for answer in answers {
        let a = input(answer);
        if rules::validate_live(st, me, &a).is_err() {
            continue;
        }
        let Ok(events) = rules::check_with_events(st, me, &a) else {
            continue;
        };
        if level == Level::Cadet {
            return Some(Decision::Play(a));
        }
        let score = events.iter().map(|ev| immediate(st, me, ev)).sum::<i32>();
        if best.as_ref().is_none_or(|(v, _)| score > *v) {
            best = Some((score, a));
        }
    }
    best.map(|(_, a)| Decision::Play(a))
}

fn targets(
    st: &GameState,
    me: PlayerId,
    level: Level,
    set: &ShipSet,
    required: bool,
) -> Option<Decision> {
    let mut ids: Vec<_> = st.ships.keys().copied().collect();
    if set.objects {
        ids.extend(rules::obstacles(st).iter().map(|o| o.id));
        ids.extend(st.devices.tokens.iter().map(|d| d.id));
    }
    // Prefer a high-value ship when the effect requires another choice
    // before resolving. Never use a private dial or current commitment.
    ids.sort_by_key(|&id| {
        std::cmp::Reverse(st.ship(id).map_or(0, |s| {
            i32::from(s.initiative())
                + i32::from(s.card.as_ref().map_or(0, |c| c.points))
                + i32::from(s.owner != me && durability(s) <= 2) * 5
        }))
    });
    let (min, max) = (
        usize::from(set.count.0).max(usize::from(required)),
        usize::from(set.count.1),
    );
    let mut options = vec![];
    if max == 1 {
        options.extend(ids.into_iter().map(|id| Input::Ships(vec![id])));
    } else if min <= 1 {
        let singles: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&id| legal(st, me, &input(Input::Ships(vec![id]))))
            .collect();
        for n in (2..=max.min(singles.len())).rev() {
            options.push(Input::Ships(singles[..n].to_vec()));
        }
        options.extend(singles.into_iter().map(|id| Input::Ships(vec![id])));
    } else {
        // The current pack also has an opponent-chosen pair (two required).
        for (i, &id) in ids.iter().enumerate() {
            for &other in &ids[i + 1..] {
                options.push(Input::Ships(vec![id, other]));
            }
        }
    }
    if min == 0 {
        options.push(Input::Ships(vec![]));
    }
    choose(st, me, level, options).or_else(|| {
        let cancel = input(Input::Done);
        (required && legal(st, me, &cancel)).then_some(Decision::Play(cancel))
    })
}

fn repair(st: &GameState, ship: ObjectId, what: RepairSel) -> Option<Decision> {
    let s = st.ship(ship)?;
    let options = ability::repair_choices(st, ship, what);
    let severity_at = |i: u8| s.damage[usize::from(i)].kind.map_or(0, severity);
    let open = options.faceup.into_iter().max_by_key(|&i| severity_at(i));
    if let Some(i) = open
        && (options.facedown.is_empty() || (durability(s) > 2 && severity_at(i) >= 9))
    {
        return Some(Decision::Play(input(Input::Card(CardSlot::Damage(i)))));
    }
    match options.facedown.as_slice() {
        [] => None,
        [i] => Some(Decision::Play(input(Input::Card(CardSlot::Damage(*i))))),
        cards => Some(Decision::Roll(RollSpec::Index {
            n: cards.len() as u32,
        })),
    }
}

fn dice(st: &GameState) -> Option<(PlayerId, &[DieFace])> {
    let (id, _) = rules::dice_target(st)?;
    let roll = st.roll_results.get(&id)?;
    let RollOutcome::Dice { faces, .. } = &roll.outcome else {
        return None;
    };
    Some((roll.owner, faces))
}

fn reroll(st: &GameState, me: PlayerId, f: &Frame, min: u8, max: u8) -> Option<Decision> {
    let (owner, faces) = dice(st)?;
    let source = ModSource::Card {
        card: f.src.card,
        ability: f.src.ability,
    };
    let attack = st.attack.as_ref()?;
    let id = if st.unit_owner(attack.attacker) == Some(owner) {
        attack.attacker
    } else {
        attack.defender
    };
    let focus = faces.iter().filter(|&&d| d == DieFace::Focus).count();
    let protected = st.ship(id).map_or(0, |s| {
        if s.token_count(Token::Focus) > 0 {
            focus
        } else {
            usize::from(s.token_count(Token::Calculate)) + usize::from(s.counter(Counter::Force))
        }
    });
    let unprotected = focus.saturating_sub(protected);
    // Compare legal subsets, including the other player's successful dice.
    let mut best = (if min == 0 { 0 } else { i32::MIN }, None);
    for mask in 1..(1u32 << faces.len()) {
        if !(min..=max).contains(&(mask.count_ones() as u8)) {
            continue;
        }
        let selected: Vec<_> = (0..faces.len() as u8)
            .filter(|&i| mask & (1 << i) != 0)
            .collect();
        let mut eyes = 0;
        let mut score = 0;
        for &i in &selected {
            score += match faces[usize::from(i)] {
                DieFace::Blank => 6,
                DieFace::Focus => {
                    eyes += 1;
                    if eyes <= unprotected { 4 } else { -2 }
                }
                DieFace::Crit => -7,
                _ => -5,
            };
        }
        if owner != me {
            score = -score;
        }
        if score > best.0
            && let Ok(dice) = rules::reroll_dice(st, me, source, &selected)
        {
            best = (
                score,
                Some(Decision::Roll(RollSpec::ModReroll { source, dice })),
            );
        }
    }
    best.1
        .or_else(|| (min == 0).then(|| Decision::Play(input(Input::Done))))
}

fn guess(st: &GameState, ship: ObjectId) -> Option<Decision> {
    let s = st.ship(ship)?;
    let dial = &s.card.as_ref()?.dial;
    let (index, _) = dial.iter().enumerate().max_by_key(|(_, entry)| {
        let Ok(m) = rules::resolve_ship_move(st, ship, entry.maneuver) else {
            return i32::MIN;
        };
        let stressed = s.token_count(Token::Stress) > 0;
        positions::position(st, s, m.pose)
            - 12 * m.touched.len() as i32
            - 6 * i32::from(m.kind != MoveKind::Full)
            + 5 * i32::from(stressed && entry.difficulty == Difficulty::Blue)
            - 10 * i32::from(stressed && entry.difficulty == Difficulty::Red)
    })?;
    Some(Decision::Play(input(Input::Option(index as u8))))
}

/// Biggs, Xizor and Phasma resolve this cost after the attack. A shield
/// absorbs a critical hit just as cheaply as a normal hit.
fn intercept(st: &GameState, f: &Frame) -> Option<DieFace> {
    let step = usize::from(f.pc).checked_sub(f.cost.len())?;
    let Step::SufferToCancel(who) = f.steps.get(step)? else {
        return None;
    };
    let ship = match *who {
        ShipRef::This => f.src.ship,
        ShipRef::Target(i) => *f.ctx.targets.get(usize::from(i))?.first()?,
        _ => return None,
    };
    Some(if st.ship(ship)?.counter(Counter::Shields) > 0 {
        DieFace::Crit
    } else {
        DieFace::Hit
    })
}

pub(super) fn respond(
    st: &GameState,
    me: PlayerId,
    level: Level,
    f: &Frame,
    wait: &Wait,
) -> Option<Decision> {
    let done = || Decision::Play(input(Input::Done));
    match *wait {
        Wait::Roll {
            color,
            count,
            roll: None,
        } => Some(Decision::Roll(RollSpec::Ability { color, count })),
        Wait::Damage {
            ship,
            hits,
            crits,
            roll: None,
        } if st.attack.is_none() => Some(Decision::Roll(RollSpec::Damage { ship, hits, crits })),
        Wait::Expose {
            ship, roll: None, ..
        } => Some(Decision::Roll(RollSpec::ExposeDamage { ship })),
        Wait::Inspect { n, roll: None, .. } | Wait::DealFaceup { n, roll: None, .. } => {
            Some(Decision::Roll(RollSpec::Index { n }))
        }
        Wait::ShowDial { ship } => Some(Decision::RevealDial(ship)),
        Wait::GuessDial { ship } => guess(st, ship),
        Wait::Repair {
            ship,
            what,
            roll: None,
        } => repair(st, ship, what),
        Wait::DiceReview { .. }
        | Wait::MoveReview { .. }
        | Wait::StartingDamage { .. }
        | Wait::Recommit { .. } => Some(done()),
        Wait::Illicit { reveal: false } => {
            let choice = ability::illicit_options(st, f.src.ship).max_by_key(|u| u.points)?;
            Some(Decision::CommitCondition(choice.card.xws.clone()))
        }
        Wait::Special {
            id: SpecialId::ZamWesellSecretCondition,
            ship,
            ..
        } => {
            let counter = match f.src.card {
                CardSlot::Upgrade(i) => Counter::UpgradeCharges(i),
                _ => Counter::Charges,
            };
            let k = usize::from(st.ship(ship)?.counter(counter) >= 2);
            Some(Decision::CommitCondition(ZAM_WESELL_SECRETS[k].into()))
        }
        Wait::Illicit { reveal: true }
        | Wait::Special {
            id: SpecialId::ZamWesellReveal,
            ..
        } => Some(Decision::RevealCondition),
        Wait::DevicePosition(kind) => {
            positions::place_device(st, me, f, kind.is_bomb()).map(Decision::Play)
        }
        Wait::Targets => targets(st, me, level, f.targets.first()?, true),
        Wait::Ships(ref set) => targets(st, me, level, set, false),
        Wait::Option(ref choices) => {
            if let Some(face) = intercept(st, f)
                && let Some(i) = choices.iter().position(|o| {
                    o.steps.contains(&Step::DiceCancel {
                        face,
                        count: Num::N(1),
                    })
                })
            {
                return Some(Decision::Play(input(Input::Option(i as u8))));
            }
            choose(st, me, level, (0..choices.len() as u8).map(Input::Option))
        }
        Wait::YesNo(_) => choose(st, me, level, [Input::Yes, Input::No]),
        Wait::Number(n) => {
            // Some guns spend charges to increase the attack pool, before
            // there are any dice or DiceModified events to compare.
            if f.steps.contains(&Step::AttackDiceMod(Num::Chosen)) {
                let room = rules::MAX_ATTACK_DICE.saturating_sub(rules::attack_dice(st));
                return Some(Decision::Play(input(Input::Number(n.min(room)))));
            }
            choose(st, me, level, (0..=n).map(Input::Number))
        }
        Wait::Card { ref cards, .. } | Wait::PayCard { ref cards, .. } => {
            choose(st, me, level, cards.iter().copied().map(Input::Card))
        }
        Wait::Token { ship, pay, .. } => {
            let mut opts: Vec<_> = st
                .ship(ship)?
                .tokens
                .keys()
                .copied()
                .map(Input::Token)
                .collect();
            if pay {
                opts.extend(
                    ability::shared_tokens(st, ship)
                        .into_iter()
                        .map(|(id, t)| Input::SharedToken(id, t)),
                );
            }
            choose(st, me, level, opts)
        }
        Wait::Action { ship, grant, .. } => {
            if let Some(Decision::Play(a)) = tactics::activate_action(st, me, ship, level)
                && !matches!(a, Action::SkipAction { .. })
                && legal(st, me, &a)
            {
                return Some(Decision::Play(a));
            }
            if matches!(grant, Grant::Pinpoint { .. }) {
                return [TurretFacing::Front, TurretFacing::Left, TurretFacing::Right]
                    .into_iter()
                    .map(|facing| Action::PerformAction {
                        ship,
                        action: ShipAction::RotateArc(facing),
                        difficulty: Difficulty::White,
                    })
                    .find(|a| legal(st, me, a))
                    .map(Decision::Play);
            }
            if !legal(st, me, &input(Input::Done)) {
                // A SLAM replacement can require the action if it is possible.
                return st
                    .ship(ship)?
                    .card
                    .as_ref()?
                    .dial
                    .iter()
                    .map(|d| Action::PerformAction {
                        ship,
                        action: ShipAction::Slam(d.maneuver),
                        difficulty: Difficulty::White,
                    })
                    .find(|a| legal(st, me, a))
                    .map(Decision::Play);
            }
            Some(done())
        }
        Wait::Attack {
            ship,
            started: None,
            ..
        } => {
            if let Some(Decision::Play(
                a @ (Action::Engage { .. } | Action::EngageObstructed { .. }),
            )) = tactics::engage(st, me, ship, level)
            {
                return Some(Decision::Play(a));
            }
            Some(done())
        }
        Wait::Dice { face, count } => {
            let (_, faces) = dice(st)?;
            let selected = faces
                .iter()
                .enumerate()
                .filter(|&(_, v)| *v == face)
                .take(count.into())
                .map(|(i, _)| i as u8)
                .collect();
            Some(Decision::Play(input(Input::Dice(selected))))
        }
        Wait::Reroll {
            min,
            max,
            roll: None,
            ..
        } => reroll(st, me, f, min, max),
        Wait::Attack { .. }
        | Wait::Damage { .. }
        | Wait::Reroll { .. }
        | Wait::Inspect { .. }
        | Wait::DealFaceup { .. }
        | Wait::Roll { .. }
        | Wait::Expose { .. }
        | Wait::Repair { .. }
        | Wait::Special { .. } => None,
    }
}
