//! Ruchy z kart i zamiany manewrów według tekstów XWA. Wspólne reguły
//! kolizji i ruchu jak w `reducer::execute_move` (FlyCasual, Sandrem,
//! c5ed93ae, MIT, NOTICE). Nie obliczamy podglądu pozycji ani nie filtrujemy
//! szablonów według tego, czy ruch się powiedzie.

use super::super::{Effects, RuleError};
use super::steps_basic::Flow;
use super::{Frame, Wait, hooks};
use crate::ability::{ActionFilter, Hook, Opt, Step};
use crate::action::{ActionError, Event, ShipAction};
use crate::geometry::{
    ActionMove, Bearing, Direction, Maneuver, ManeuverExtra, MoveKind, ObjectId, RollOffset, Slant,
};
use crate::squad::Difficulty;
use crate::state::{ActionKind, Counter, GameState, Token, UndoOp};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bank {
    Required,
    Charge,
    Strain,
}

fn bank(state: &GameState, id: ObjectId, action: bool) -> Option<Bank> {
    let ship = state.ship(id)?;
    hooks::last(state, id, ship, |h| match h {
        Hook::BankBarrelRoll => Some(Bank::Required),
        Hook::PaidBankBarrelRoll => Some(Bank::Charge),
        Hook::StrainBankBarrelRoll if action => Some(Bank::Strain),
        _ => None,
    })
    .map(|(rule, _)| rule)
}

/// Wybór łuku jest deklaracją użycia opcjonalnego efektu. Koszt dotyczy
/// próby, również jeśli na końcu szablonu nie ma miejsca.
pub(crate) fn pay_template(
    state: &mut GameState,
    id: ObjectId,
    mv: ActionMove,
    action: bool,
    fx: &mut Effects,
) -> Result<(), ActionError> {
    let Some(rule) = bank(state, id, action) else {
        return Ok(());
    };
    if matches!(mv, ActionMove::Boost { .. }) {
        return Ok(());
    }
    if !matches!(mv, ActionMove::ViperRoll { length: 1, .. }) {
        return if rule != Bank::Required && matches!(mv, ActionMove::BarrelRoll { length: 1, .. }) {
            Ok(())
        } else {
            Err(RuleError::NotGranted { ship: id }.into())
        };
    }
    let ship = state
        .ships
        .get_mut(&id)
        .ok_or(ActionError::UnknownObject(id))?;
    match rule {
        Bank::Required => {}
        Bank::Charge => {
            let left = ship
                .counter(Counter::Charges)
                .checked_sub(1)
                .ok_or(ActionError::CannotPay { ship: id })?;
            fx.set_counter(ship, id, Counter::Charges, left);
        }
        Bank::Strain => {
            let owner = ship.owner;
            super::super::give_token(state, owner, id, Token::Strain, fx)?;
        }
    }
    Ok(())
}

/// Podczas uprawnienia obowiązuje także wskazany wzór szablonu. Dozwolone
/// pozostają tylko kierunki wybranego wzoru, bez badania pozycji końcowej.
fn grant_filter(frame: &Frame, id: ObjectId) -> Option<&ActionFilter> {
    if !matches!(frame.wait, Some((_, Wait::Action { ship, .. })) if ship == id) {
        return None;
    }
    match frame
        .steps
        .get(usize::from(frame.pc).checked_sub(frame.cost.len())?)?
    {
        Step::GrantAction { filter, .. } => Some(filter),
        _ => None,
    }
}

pub(crate) fn check_template(
    state: &GameState,
    id: ObjectId,
    mv: ActionMove,
) -> Result<(), RuleError> {
    if matches!(
        mv,
        ActionMove::Boost {
            bearing: Bearing::Turn,
            speed: 1,
            ..
        }
    ) && state.ship(id).is_some_and(|s| {
        s.card.is_some()
            && hooks::last(state, id, s, |h| (*h == Hook::TurnBoost).then_some(())).is_none()
    }) && !state
        .abilities
        .runs
        .iter()
        .any(|f| matches!(grant_filter(f, id), Some(ActionFilter::TurnBoost)))
    {
        return Err(RuleError::NotGranted { ship: id });
    }
    for filter in state
        .abilities
        .runs
        .iter()
        .filter_map(|f| grant_filter(f, id))
    {
        let valid = match filter {
            ActionFilter::TurnBoost => matches!(
                mv,
                ActionMove::Boost {
                    bearing: Bearing::Turn,
                    speed: 1,
                    ..
                }
            ),
            ActionFilter::BoostAlong(d) => {
                let b = if d.is_some() {
                    Bearing::Bank
                } else {
                    Bearing::Straight
                };
                matches!(mv, ActionMove::Boost { bearing, direction, speed: 1 } if d == &direction && b == bearing)
            }
            ActionFilter::LongReposition(_) => matches!(
                mv,
                ActionMove::Boost {
                    speed: 1 | 2,
                    bearing: Bearing::Straight | Bearing::Bank,
                    ..
                } | ActionMove::BarrelRoll { length: 1 | 2, .. }
            ),
            _ => true,
        };
        if !valid {
            return Err(RuleError::NotGranted { ship: id });
        }
    }
    Ok(())
}

/// Wybór szablonu przy zwykłej akcji. Przedłużenie za kartę stosuje
/// reducer po walidacji. Gracz nie może tu wybrać dowolnej długości.
pub(crate) fn standard_template(state: &GameState, id: ObjectId, mv: ActionMove) -> bool {
    match mv {
        ActionMove::BarrelRoll { length: 1, .. } => bank(state, id, true) != Some(Bank::Required),
        ActionMove::ViperRoll { length: 1, .. } => bank(state, id, true).is_some(),
        // Dodatkowe wymagania skrętu i kart przyznających boost w check_template.
        ActionMove::Boost { speed: 1, .. } => true,
        _ => false,
    }
}

pub(crate) fn overdrive(
    state: &GameState,
    id: ObjectId,
    action: ActionKind,
    color: Difficulty,
) -> bool {
    if state
        .abilities
        .runs
        .iter()
        .any(|f| matches!(grant_filter(f, id), Some(ActionFilter::LongReposition(_))))
    {
        return true;
    }
    super::super::action_difficulty(state, id, action, color) == Difficulty::Red
        && state.ship(id).is_some_and(|ship| {
            hooks::last(state, id, ship, |h| {
                (*h == Hook::LongRedTemplate).then_some(())
            })
            .is_some()
        })
}

pub(crate) fn longer_move(mut mv: ActionMove) -> ActionMove {
    match &mut mv {
        ActionMove::Boost { speed, .. } if *speed == 1 => *speed = 2,
        ActionMove::BarrelRoll { length, .. } | ActionMove::ViperRoll { length, .. }
            if *length == 1 =>
        {
            *length = 2
        }
        _ => {}
    }
    mv
}

pub(crate) fn longer_slam(m: &mut Maneuver) {
    let last = if m.bearing == Bearing::Straight { 5 } else { 3 };
    if m.speed > 0 && m.speed < last {
        m.speed += 1;
    }
}

pub(crate) fn bank_decloak(state: &GameState, id: ObjectId) -> bool {
    state.ship(id).is_some_and(|s| {
        hooks::last(state, id, s, |h| (*h == Hook::BankDecloak).then_some(())).is_some()
    })
}

fn templates(state: &GameState, id: ObjectId, kind: ActionKind) -> Vec<(String, ActionMove)> {
    let mut list = Vec::new();
    if kind == ActionKind::Cloak {
        if bank_decloak(state, id) {
            for direction in [Direction::Left, Direction::Right] {
                list.push((
                    format!("Decloak forward {direction:?}"),
                    ActionMove::EchoDecloakForward { direction },
                ));
                for slant in [Slant::Forward, Slant::Backward] {
                    for offset in [
                        RollOffset::Forward,
                        RollOffset::Center,
                        RollOffset::Backward,
                    ] {
                        list.push((
                            format!("Decloak {direction:?} bank {slant:?} / {offset:?}"),
                            ActionMove::EchoDecloak {
                                direction,
                                slant,
                                offset,
                            },
                        ));
                    }
                }
            }
            return list;
        }
        list.push(("Decloak forward".into(), ActionMove::DecloakForward));
        for direction in [Direction::Left, Direction::Right] {
            for offset in [
                RollOffset::Forward,
                RollOffset::Center,
                RollOffset::Backward,
            ] {
                list.push((
                    format!("Decloak {direction:?} / {offset:?}"),
                    ActionMove::Decloak { direction, offset },
                ));
            }
        }
    } else if kind == ActionKind::Boost {
        for direction in [Some(Direction::Left), None, Some(Direction::Right)] {
            let (label, bearing) = match direction {
                Some(Direction::Left) => ("Boost left", Bearing::Bank),
                None => ("Boost straight", Bearing::Straight),
                Some(Direction::Right) => ("Boost right", Bearing::Bank),
            };
            list.push((
                label.to_owned(),
                ActionMove::Boost {
                    direction,
                    bearing,
                    speed: 1,
                },
            ));
        }
        if state.ship(id).is_some_and(|s| {
            hooks::last(state, id, s, |h| (*h == Hook::TurnBoost).then_some(())).is_some()
        }) {
            for d in [Direction::Left, Direction::Right] {
                list.push((
                    format!("Boost turn {d:?}"),
                    ActionMove::Boost {
                        direction: Some(d),
                        bearing: Bearing::Turn,
                        speed: 1,
                    },
                ));
            }
        }
    } else if kind == ActionKind::BarrelRoll {
        let rule = bank(state, id, false);
        for direction in [Direction::Left, Direction::Right] {
            for offset in [
                RollOffset::Forward,
                RollOffset::Center,
                RollOffset::Backward,
            ] {
                if rule != Some(Bank::Required) {
                    list.push((
                        format!("{direction:?} / {offset:?}"),
                        ActionMove::BarrelRoll {
                            direction,
                            offset,
                            length: 1,
                        },
                    ));
                }
                if rule.is_some() {
                    for slant in [Slant::Forward, Slant::Backward] {
                        list.push((
                            format!("{direction:?} bank {slant:?} / {offset:?}"),
                            ActionMove::ViperRoll {
                                direction,
                                slant,
                                offset,
                                length: 1,
                            },
                        ));
                    }
                }
            }
        }
    }
    list
}

pub(super) fn choose(state: &GameState, f: &Frame, kind: ActionKind) -> Flow {
    let options = templates(state, f.src.ship, kind)
        .into_iter()
        .map(|(label, _)| Opt {
            label,
            cost: Vec::new(),
            steps: Vec::new(),
        })
        .collect::<Vec<_>>();
    if options.is_empty() || state.ship(f.src.ship).is_none() {
        return Flow::Abort;
    }
    Flow::Wait(f.owner, Wait::Option(options))
}

/// RR TRACTOR: wyłącznie prosta 1, również dla statków mających specjalne
/// szablony akcji. Pierwszą opcją jest pozostawienie statku na miejscu.
fn tractor_templates() -> Vec<(String, Option<ActionMove>)> {
    let mut list = vec![
        ("Stay".to_owned(), None),
        (
            "Boost 1".to_owned(),
            Some(ActionMove::Boost {
                direction: None,
                bearing: Bearing::Straight,
                speed: 1,
            }),
        ),
    ];
    for (offset, level) in [
        (RollOffset::Forward, "fwd"),
        (RollOffset::Center, "center"),
        (RollOffset::Backward, "back"),
    ] {
        for direction in [Direction::Left, Direction::Right] {
            list.push((
                format!("{direction:?} {level}"),
                Some(ActionMove::BarrelRoll {
                    direction,
                    offset,
                    length: 1,
                }),
            ));
        }
    }
    list
}

pub(super) fn tractor_choices() -> Wait {
    Wait::Option(
        tractor_templates()
            .into_iter()
            .map(|(label, _)| Opt {
                label,
                cost: Vec::new(),
                steps: Vec::new(),
            })
            .collect(),
    )
}

pub(super) fn tractor_move(
    state: &mut GameState,
    fx: &mut Effects,
    f: &Frame,
    choice: u8,
) -> Result<(), ActionError> {
    let (_, mv) = tractor_templates()
        .into_iter()
        .nth(usize::from(choice))
        .ok_or(ActionError::AbilityDenied {
            reason: crate::action::AbilityDeny::BadInput,
        })?;
    if let Some(mv) = mv {
        move_ship(state, fx, f, mv, false)?;
    }
    Ok(())
}

pub(super) fn reposition(
    state: &mut GameState,
    fx: &mut Effects,
    f: &Frame,
    kind: ActionKind,
    choice: u8,
) -> Result<(), ActionError> {
    let id = f.src.ship;
    let (_, mv) = templates(state, id, kind)
        .into_iter()
        .nth(usize::from(choice))
        .ok_or(ActionError::AbilityDenied {
            reason: crate::action::AbilityDeny::BadInput,
        })?;
    if kind != ActionKind::Cloak {
        pay_template(state, id, mv, false, fx)?;
    }
    move_ship(state, fx, f, mv, kind == ActionKind::Cloak)
}

fn move_ship(
    state: &mut GameState,
    fx: &mut Effects,
    f: &Frame,
    mv: ActionMove,
    decloak: bool,
) -> Result<(), ActionError> {
    let id = f.src.ship;
    let (events, ops) = crate::reducer::execute_move(state, id, mv.into(), None, false)?;
    if decloak {
        // Sensor Scramblers: nieudana próba też usuwa maskowanie.
        if !events.iter().any(|e| matches!(e, Event::Decloaked { .. }))
            && let Some(s) = state.ships.get_mut(&id)
        {
            super::super::tokens::lose(s, id, Token::Cloak, fx);
        }
    } else if matches!(
        events.first(),
        Some(Event::Moved {
            kind: MoveKind::Full,
            ..
        })
    ) {
        fx.events.push(Event::CardMove {
            ship: id,
            action: ShipAction::Reposition(mv),
            source: f.src.card,
        });
    }
    fx.events.extend(events);
    fx.ops.extend(ops);
    Ok(())
}

/// Zmiana tarczy po odsłonięciu nie wyzwala drugiego DialRevealed.
pub(super) fn mirror(state: &mut GameState, fx: &mut Effects, f: &Frame) -> Flow {
    let ship = f.src.ship;
    let Some(dial) = state.dials.get_mut(&ship) else {
        return Flow::Abort;
    };
    let Some(m) = dial.revealed else {
        return Flow::Abort;
    };
    if dial.executed || m.direction.is_none() {
        return Flow::Abort;
    }
    set_dial(state, fx, ship, m.mirrored());
    Flow::Next
}

pub(super) fn set_dial(state: &mut GameState, fx: &mut Effects, ship: ObjectId, m: Maneuver) {
    if let Some(dial) = state.dials.get_mut(&ship) {
        let before = *dial;
        dial.revealed = Some(m);
        fx.ops.push(UndoOp::DialChanged {
            ship,
            before,
            after: *dial,
        });
    }
}

fn dial_choices(env: &super::eval::Env, step: &Step) -> Option<(ObjectId, Vec<Maneuver>)> {
    let (who, speed, color, change_speed) = match *step {
        Step::ChangeDial(who, speed, color) => (who, speed, color, false),
        Step::ChangeSpeed(who) => (who, false, true, true),
        Step::AdjacentSpeed(who) => (who, false, false, true),
        Step::FasterBasic(who) => (who, false, false, false),
        Step::Navigate(who) => (who, true, false, false),
        _ => return None,
    };
    let id = env.ship(who)?;
    let old = env
        .st
        .dials
        .get(&id)
        .filter(|dial| !dial.executed)?
        .revealed?;
    let card = env.st.ship(id)?.card.as_ref()?;
    let difficulty = |m| super::super::maneuver_difficulty(env.st, id, m);
    let mut list = Vec::new();
    for m in card.dial.iter().map(|d| d.maneuver) {
        if matches!(step, Step::FasterBasic(_))
            && (m.extra != ManeuverExtra::None || m.speed != old.speed.saturating_add(1))
        {
            continue;
        }
        if matches!(step, Step::Navigate(_)) && difficulty(m) == Difficulty::Red {
            continue;
        }
        if m != old
            && (!speed || old.speed == m.speed)
            && (!color || difficulty(m) == difficulty(old))
            && (!change_speed
                || (m.speed.abs_diff(old.speed) == 1
                    && m.direction == old.direction
                    && super::eval::bearing_key(m) == super::eval::bearing_key(old)))
            && !list.contains(&m)
        {
            list.push(m);
        }
    }
    Some((id, list))
}

pub(super) fn choose_dial(env: &super::eval::Env, step: &Step) -> Flow {
    let Some((_, list)) = dial_choices(env, step) else {
        return Flow::Abort;
    };
    if list.is_empty() {
        return Flow::Abort;
    }
    let options = list
        .into_iter()
        .map(|m| Opt {
            label: {
                let side = match m.direction {
                    Some(Direction::Left) => " left",
                    Some(Direction::Right) => " right",
                    None => "",
                };
                let name = match (m.bearing, m.extra) {
                    (_, ManeuverExtra::Koiogran) => "K-turn",
                    (_, ManeuverExtra::Segnor) => "Segnor's Loop",
                    (_, ManeuverExtra::Talon) => "Tallon Roll",
                    (_, ManeuverExtra::TalonForward) => "Tallon Roll forward",
                    (_, ManeuverExtra::TalonBackward) => "Tallon Roll back",
                    (Bearing::Straight, ManeuverExtra::Reverse) => "reverse straight",
                    (_, ManeuverExtra::Reverse) => "reverse bank",
                    (Bearing::Bank, ManeuverExtra::Sideslip) => "sideslip bank",
                    (_, ManeuverExtra::Sideslip) => "sideslip turn",
                    (Bearing::Straight, _) if m.speed == 0 => "stop",
                    (Bearing::Straight, _) => "straight",
                    (Bearing::Bank, _) => "bank",
                    (Bearing::Turn, _) => "turn",
                };
                format!("{} {name}{side}", m.speed)
            },
            cost: Vec::new(),
            steps: Vec::new(),
        })
        .collect();
    Flow::Wait(env.owner, Wait::Option(options))
}

pub(super) fn dial_choice(
    env: &super::eval::Env,
    step: &Step,
    choice: u8,
) -> Option<(ObjectId, Maneuver)> {
    let (ship, list) = dial_choices(env, step)?;
    list.get(usize::from(choice)).copied().map(|m| (ship, m))
}

/// Zamiana dotyczy faktycznie wykonywanego manewru, nie tarczy.
pub(crate) fn swap(
    state: &GameState,
    id: ObjectId,
    m: Maneuver,
    difficulty: Difficulty,
) -> (Maneuver, Difficulty) {
    let Some(ship) = state.ship(id) else {
        return (m, difficulty);
    };
    if hooks::last(state, id, ship, |h| {
        (*h == Hook::StopAndStress).then_some(())
    })
    .is_some()
    {
        return (Maneuver::straight(0), Difficulty::White);
    }
    let m = if let Some((speed, _)) = hooks::last(state, id, ship, |h| match *h {
        Hook::ManeuverSpeed(speed) => Some(speed),
        _ => None,
    }) {
        Maneuver { speed, ..m }
    } else {
        m
    };
    if m.extra == ManeuverExtra::Segnor
        && let Some((bearing, _)) = hooks::last(state, id, ship, |h| match *h {
            Hook::SegnorTemplate(b) => Some(b),
            _ => None,
        })
    {
        let template = match bearing {
            Bearing::Straight => Maneuver::straight(m.speed).with_extra(ManeuverExtra::Koiogran),
            _ => Maneuver { bearing, ..m },
        };
        return (template, difficulty);
    }
    let Some(((extra, color, side), delta)) = hooks::last(state, id, ship, |h| match *h {
        Hook::ManeuverSwap(extra, color) => Some((extra, color, None)),
        Hook::SideslipBank(side) => Some((ManeuverExtra::Sideslip, None, Some(side))),
        Hook::SegnorSwap(side) => Some((ManeuverExtra::Segnor, None, Some(side))),
        _ => None,
    }) else {
        return (m, difficulty);
    };
    let replaced = if let Some(side) = side {
        Maneuver::bank(side, m.speed).with_extra(extra)
    } else {
        m.with_extra(extra)
    };
    use Difficulty::*;
    let adjusted = match (difficulty, delta.signum()) {
        (Blue, 1) | (Red, -1) => White,
        (White, 1) => Red,
        (White, -1) => Blue,
        (d, _) => d,
    };
    (replaced, color.unwrap_or(adjusted))
}
