//! Decisions interrupting the normal sequence of phases. The owner of a
//! decision can differ from both the owner of the source and the victim.

mod cards;
mod positions;
#[cfg(test)]
mod tests;

use crate::{Decision, Level};
use icewing_core::{
    Action, GameState, PlayerId,
    ability::{AbilitySpec, DamageChange, When, Window},
    action::AbilityInput as Input,
    rules::{self, ability},
    state::{
        ChoiceKind, Counter, DamageKind, PendingKind, Phase, RollReason, RollSpec, Ship, Token,
    },
};

fn input(answer: Input) -> Action {
    Action::AbilityInput { input: answer }
}

fn legal(st: &GameState, me: PlayerId, a: &Action) -> bool {
    rules::validate_live(st, me, a).is_ok() && rules::check(st, me, a).is_ok()
}

fn durability(s: &Ship) -> i32 {
    i32::from(s.counter(Counter::Hull)) + i32::from(s.counter(Counter::Shields))
}

fn token_value(t: Token) -> i32 {
    match t {
        Token::Focus => 8,
        Token::Evade | Token::Lock { .. } => 7,
        Token::ReinforceFore | Token::ReinforceAft => 6,
        Token::Calculate | Token::Cloak => 5,
        Token::Stress | Token::Ion => -8,
        Token::Disarm => -12,
        Token::Strain | Token::Deplete | Token::Tractor | Token::Jam => -5,
    }
}

fn severity(kind: DamageKind) -> i32 {
    use DamageKind::*;
    match kind {
        DirectHit => 12,
        StructuralDamage | WeaponsFailure | PanickedPilot => 9,
        HullBreach | DisabledPowerRegulator | ConsoleFire | FuelLeak => 7,
        DamagedSensorArray | BlindedPilot | WoundedPilot | LooseStabilizer => 6,
        StunnedPilot | DamagedEngine => 4,
    }
}

/// Damage replacement and destruction interrupt play with a narrow window
/// for a card click. Only the player who owns that window gets to respond.
fn interrupt(
    st: &GameState,
    me: PlayerId,
    accept: impl Fn(&Ship, &AbilitySpec, &Action) -> bool,
) -> Decision {
    for (&ship, s) in st.ships.iter().filter(|(_, s)| s.owner == me) {
        for card in ability::slots(s) {
            let Some(program) = ability::program(st, s, card) else {
                continue;
            };
            for (i, spec) in program.abilities.iter().enumerate() {
                let action = Action::UseCardAbility {
                    ship,
                    card,
                    ability: i as u8,
                };
                if rules::validate(st, me, &action).is_ok()
                    && rules::validate_live(st, me, &action).is_ok()
                    && accept(s, spec, &action)
                {
                    return Decision::Play(action);
                }
            }
        }
    }
    Decision::Play(input(Input::Done))
}

/// Never replay damage to see what the next draw would be. Only compare
/// the choices currently shown to this player and check the window.
fn review(st: &GameState, me: PlayerId, review: &rules::review::Review) -> Option<Decision> {
    if review.player != Some(me) {
        return None;
    }
    let friendly = st.unit_owner(review.ship) == Some(me);
    if let Some((i, _)) = review.draw.iter().enumerate().max_by_key(|&(_, &kind)| {
        if friendly {
            -severity(kind)
        } else {
            severity(kind)
        }
    }) {
        return Some(Decision::Play(input(Input::Option(i as u8))));
    }
    Some(interrupt(st, me, |s, a, _| match a.when {
        When::Window(Window::Damage(DamageChange::DealFaceup)) => !friendly,
        When::Window(Window::Damage(DamageChange::ChooseThree)) => false,
        When::Window(Window::Damage(DamageChange::Compassion)) => friendly && durability(s) > 1,
        When::Window(Window::Damage(_)) => friendly,
        _ => false,
    }))
}

pub(crate) fn required(st: &GameState, me: PlayerId, level: Level) -> Option<Decision> {
    if !st.rolls.is_empty() {
        return None;
    }
    if let Some(r) = &st.abilities.damage_review {
        return review(st, me, r);
    }
    if let Some(id) = rules::tel::pending(st) {
        if st.unit_owner(id) != Some(me) {
            return None;
        }
        // Tel/Durge and abilities triggered immediately before removal.
        return Some(interrupt(st, me, |_, _, a| rules::check(st, me, a).is_ok()));
    }
    if let Some((owner, index, from, size)) = st.mission.dropping() {
        if owner != me {
            return None;
        }
        return positions::cache(st, me, index, from, size).map(Decision::Play);
    }
    if let Some(owner) = st.mission.must_forget() {
        if owner != me {
            return None;
        }
        // Leave the condition on ships likely to survive the next round.
        let (&ship, _) = st
            .ships
            .iter()
            .filter(|&(&id, s)| s.owner == me && st.mission.knows(id))
            .min_by_key(|(_, s)| durability(s))?;
        return Some(Decision::Play(Action::ForgetKnowledge { ship }));
    }
    if st.reserve.emergency().is_some() || rules::reserve::required(st).is_some() {
        return positions::reserve(st, me);
    }
    for p in st.pending.iter().filter(|p| p.owner == me) {
        let ship = p.ship;
        match p.kind {
            PendingKind::Choice {
                choice: ChoiceKind::Jam,
            } => {
                let victim = st.ship(ship)?;
                let token = victim
                    .tokens
                    .keys()
                    .copied()
                    .filter(|t| rules::jammed(victim) && rules::jammable(*t))
                    .max_by_key(|&t| {
                        if victim.owner == me {
                            -token_value(t)
                        } else {
                            token_value(t)
                        }
                    });
                let a = Action::ResolveJam { ship, token };
                if legal(st, me, &a) {
                    return Some(Decision::Play(a));
                }
            }
            PendingKind::Roll {
                reason: RollReason::FriendlyOverlap,
            } if st.abilities.runs.is_empty() => {
                // In the simultaneous obstacle window, take the bump first.
                return Some(Decision::Roll(RollSpec::FriendlyOverlap { ship }));
            }
            PendingKind::Roll { .. } => {}
        }
    }
    if let Some(frame) = st.abilities.runs.last() {
        let (owner, wait) = frame.wait.as_ref()?;
        return if *owner == me {
            cards::respond(st, me, level, frame, wait)
        } else {
            None
        };
    }
    if let Some(choice) = &st.devices.choice
        && choice.owner == me
        && !st.abilities.busy()
        && st.pending.is_empty()
    {
        return positions::device(st, me, choice).map(Decision::Play);
    }
    if st.phase == Phase::Setup
        && let Some((&ship, _)) = st.ships.iter().find(|(_, s)| {
            s.owner == me && s.card.as_ref().is_some_and(|c| c.pilot.xws == "nashtahpup")
        })
    {
        return st
            .ships
            .keys()
            .map(|&carrier| Action::Dock { ship, carrier })
            .find(|a| legal(st, me, a))
            .map(Decision::Play);
    }
    None
}
