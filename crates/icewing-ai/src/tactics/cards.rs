//! Koszty i cele zdolności bojowych. Sprawdzamy karty o znanym skutku.
//! Przy dodatkowym ataku najpierw sprawdzamy, czy po opłaceniu kosztów
//! istnieje choć jedna dozwolona deklaracja z uprawnienia tej karty.
use super::{legal, shots};
use crate::{Decision, Level};
use icewing_core::{
    Action, GameState, PlayerId,
    ability::{Cost, Ev, Limit, LockOp, Mode, Num, Opt, ShipRef, Step, TokenSel, TokenType, When},
    action::AbilityInput,
    geometry::ObjectId,
    rules::{
        self,
        ability::{self, Wait},
    },
    state::{DieFace, Token},
};

fn input(answer: AbilityInput) -> Action {
    Action::AbilityInput { input: answer }
}

// Tylko znane kroki tworzące uprawnienie lub pytanie o cel. Nie
// rozgrywamy hipotetycznych rzutów, zdarzeń talii ani odpowiedzi rywala.
fn offer(st: &GameState, me: PlayerId, action: &Action) -> Option<GameState> {
    rules::validate_live(st, me, action).ok()?;
    let mut next = st.clone();
    icewing_core::apply(&mut next, me, action).ok()?;
    Some(next)
}

fn bonus(steps: &[Step]) -> bool {
    match steps {
        [
            Step::BonusAttack {
                who: ShipRef::This, ..
            },
        ] => true,
        [Step::If(_, a, b)] => bonus(a) && bonus(b),
        _ => false,
    }
}

fn best_shot(st: &GameState, me: PlayerId, id: ObjectId) -> Option<f64> {
    let (_, wait) = st.abilities.runs.last()?.wait.as_ref()?;
    if !matches!(wait, Wait::Attack { ship, started: None, .. } if *ship == id) {
        return None;
    }
    shots(st, me, id, Level::Ace)
        .into_iter()
        .filter_map(|(score, action)| legal(st, me, &action).then_some(score))
        .max_by(f64::total_cmp)
}

fn bonus_target(st: &GameState, me: PlayerId, ship: ObjectId) -> Option<(f64, Action)> {
    st.ships
        .iter()
        .filter(|(_, s)| s.owner != me && !rules::destroyed(s))
        .filter_map(|(&target, _)| {
            let choice = input(AbilityInput::Ships(vec![target]));
            let next = offer(st, me, &choice)?;
            Some((best_shot(&next, me, ship)?, choice))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
}

fn token_options(options: &[Opt]) -> bool {
    options.len() == 2
        && options.iter().all(|o| {
            o.cost.is_empty()
                && matches!(
                    o.steps.as_slice(),
                    [Step::Gain(
                        ShipRef::This,
                        TokenType::Focus | TokenType::Evade,
                        Num::N(1)
                    )]
                )
        })
}

pub(crate) fn after_attack(st: &GameState, me: PlayerId) -> Option<Decision> {
    if st.attack.is_some() || st.abilities.busy() || st.abilities.moments.is_empty() {
        return None;
    }
    for (&ship, s) in st.ships.iter().filter(|(_, s)| s.owner == me) {
        for card in ability::slots(s) {
            let Some(program) = ability::program(st, s, card) else {
                continue;
            };
            for (index, spec) in program.abilities.iter().enumerate() {
                let When::Event(
                    ev @ (Ev::AttackEnd | Ev::Defended | Ev::ShieldLost | Ev::AttackMissed),
                    _,
                ) = spec.when
                else {
                    continue;
                };
                if spec.mode != Mode::May
                    || spec.limit == Limit::Unlimited
                    || !spec
                        .cost
                        .iter()
                        .all(|c| matches!(c, Cost::Charge(_) | Cost::Force(_)))
                    || !st
                        .abilities
                        .moments
                        .iter()
                        .any(|m| m.ev == ev && m.subject == ship)
                {
                    continue;
                }
                let action = Action::UseCardAbility {
                    ship,
                    card,
                    ability: index as u8,
                };
                if bonus(&spec.steps) && spec.targets.len() <= 1 {
                    // Dengar, Quickdraw, Maul, Cluster Missiles i strzelcy.
                    let Some(next) = offer(st, me, &action) else {
                        continue;
                    };
                    let value = if spec.targets.is_empty() {
                        best_shot(&next, me, ship)
                    } else {
                        bonus_target(&next, me, ship).map(|p| p.0)
                    };
                    let threshold = match spec.cost.as_slice() {
                        [Cost::Force(n)] => 0.18 * f64::from(*n),
                        [Cost::Charge(_)] => 0.13,
                        _ => 0.,
                    };
                    if value.is_some_and(|score| score > threshold) {
                        return Some(Decision::Play(action));
                    }
                    continue;
                }
                if !spec.targets.is_empty() {
                    continue;
                }
                let useful = match spec.steps.as_slice() {
                    [Step::Choose(options)] if token_options(options) => {
                        !s.engaged || st.ships.values().any(|e| e.owner != me && !e.engaged)
                    }
                    [Step::Gain(ShipRef::EvOther, TokenType::Strain, Num::N(1))] => st
                        .abilities
                        .moments
                        .iter()
                        .filter(|m| m.ev == ev && m.subject == ship)
                        .filter_map(|m| st.ship(m.other?))
                        .any(|e| {
                            e.owner != me
                                && !rules::destroyed(e)
                                && e.token_count(Token::Strain) == 0
                        }),
                    [
                        Step::Lock(LockOp::Acquire {
                            who: ShipRef::This,
                            on: ShipRef::Defender,
                        }),
                    ] => !s.tokens.keys().any(|t| matches!(t, Token::Lock { .. })),
                    _ => false,
                };
                if useful && legal(st, me, &action) {
                    return Some(Decision::Play(action));
                }
            }
        }
    }
    None
}

/// Networked Calculations. Oszczędzaj ostatnią kalkulację statku,
/// który dopiero zaatakuje. Wybór może dotyczyć też własnej kalkulacji.
pub(super) fn donor(st: &GameState, me: PlayerId) -> Option<Action> {
    let f = st.abilities.runs.last()?;
    if !matches!(
        f.cost.as_slice(),
        [Cost::TokenOf(
            ShipRef::Target(0),
            TokenSel::Kind(TokenType::Calculate),
            1
        )]
    ) {
        return None;
    }
    st.ships
        .iter()
        .filter(|(_, s)| s.owner == me && s.token_count(Token::Calculate) > 0)
        .filter_map(|(&id, s)| {
            let choice = input(AbilityInput::Ships(vec![id]));
            let spare = s.token_count(Token::Calculate) > 1 || s.token_count(Token::Focus) > 0;
            legal(st, me, &choice).then_some(((spare, s.engaged, id == f.src.ship), choice))
        })
        .max_by_key(|(benefit, _)| *benefit)
        .map(|(_, action)| action)
}

pub(super) fn can_borrow(st: &GameState, me: PlayerId, action: &Action) -> bool {
    offer(st, me, action).is_some_and(|next| donor(&next, me).is_some())
}

pub(crate) fn combat_choice(st: &GameState, me: PlayerId) -> Option<Decision> {
    let f = st.abilities.runs.last()?;
    let (owner, wait) = f.wait.as_ref()?;
    if *owner != me || f.owner != me || !st.rolls.is_empty() || !st.pending.is_empty() {
        return None;
    }
    let choose = |i| {
        let action = input(AbilityInput::Option(i));
        legal(st, me, &action).then_some(Decision::Play(action))
    };
    match wait {
        Wait::Targets if bonus(&f.steps) => {
            bonus_target(st, me, f.src.ship).map(|(_, a)| Decision::Play(a))
        }
        Wait::Targets if st.attack.is_some() => donor(st, me).map(Decision::Play),
        Wait::Option(options) if token_options(options) => {
            let ship = st.ship(f.src.ship)?;
            let want = if ship.engaged || ship.token_count(Token::Focus) > 0 {
                TokenType::Evade
            } else {
                TokenType::Focus
            };
            let i = options
                .iter()
                .position(|o| matches!(o.steps[0], Step::Gain(_, t, _) if t == want))?;
            choose(i as u8)
        }
        Wait::Option(options) => {
            let a = st.attack.as_ref()?;
            let (roll, _) = rules::dice_target(st)?;
            if st.roll_results.get(&roll)?.owner != me || !a.step.is_modify() {
                return None;
            }
            let faces = super::dice::faces(st);
            if faces.contains(&DieFace::Blank)
                && let Some(i) = options.iter().position(super::dice::master::spend_blank)
            {
                return choose(i as u8);
            }
            // Fearless, Major Vermeil, Captain Feroph, Malice. Wybierz
            // pustą przed okiem, które można później zmienić żetonem.
            let mut candidates = Vec::new();
            for (i, o) in options.iter().enumerate() {
                let ([], [Step::DiceChange { from, to, .. } | Step::DiceChangeFirst { from, to }]) =
                    (o.cost.as_slice(), o.steps.as_slice())
                else {
                    return None;
                };
                if faces.contains(from)
                    && super::dice::face_rank(*to) > super::dice::face_rank(*from)
                {
                    let gain = super::dice::face_rank(*to) - super::dice::face_rank(*from);
                    candidates.push((gain, i as u8));
                }
            }
            candidates.sort_by_key(|(gain, _)| std::cmp::Reverse(*gain));
            candidates.into_iter().find_map(|(_, i)| choose(i))
        }
        _ => None,
    }
}
