//! Akcje z kart (krok P.13.2, P-D14 pkt 3, ACT): skutek akcji bez jej wykonania (`Perform`:
//! koordynacja, zagłuszenie, namierzenie, żeton) i uprawnienie do akcji (`GrantAction`).
//!
//! Pochodzenie: odpowiednik `Abilities\...\PerformActionAbilityPart`, `CoordinateAction.cs`,
//! `JamAction.cs` FlyCasual (github.com/Sandrem/FlyCasual, commit c5ed93ae, MIT, Copyright (c)
//! 2018 Sandrem; `NOTICE`); kodu C# nie kopiujemy.
//!
//! Uprawnienie to czekanie przebiegu (`Wait::Action`): właściciel statku klika zwykłą akcję
//! (`PerformAction`), która je zużywa (kolor narzucony, stres dopuszczony tylko z
//! `even_stressed`; jonizacji, "raz na rundę" i Damaged Sensor Array karta nie omija), albo
//! `Done`. Dla `OnBarOf` zapamiętujemy akcje z paska wskazanego statku w chwili przyznania.

use crate::ability::{ActionFilter, Ev, Hook, ShipRef, Step, When, Window};
use crate::action::{Event, ShipAction};
use crate::geometry::ObjectId;
use crate::squad::{BarKind, Difficulty};
use crate::state::{ActionKind, GameState, Token};

use super::super::Effects;
use super::super::tokens::{gain, gained};
use super::eval::Env;
use super::steps_basic::Flow;
use super::{Frame, Moment, Wait, steps_lock};

/// Jedyny efekt klikniętej karty to prosta akcja tego statku, bez celu,
/// szablonu ani wyboru innego rodzaju akcji. Sprawdzamy ją już po nadaniu
/// uprawnienia, żeby uwzględnić wyjątki od stresu i zmianę koloru.
pub(super) fn check_single_grant(
    state: &GameState,
    src: super::AbilityRef,
    steps: &[Step],
) -> Result<(), super::super::RuleError> {
    let [
        Step::GrantAction {
            who: ShipRef::This,
            filter: ActionFilter::Kinds(kinds),
            ..
        },
    ] = steps
    else {
        return Ok(());
    };
    let action = match kinds.as_slice() {
        [ActionKind::Evade] => ShipAction::Evade,
        [ActionKind::Calculate] => ShipAction::Calculate,
        [ActionKind::Focus] => ShipAction::Focus,
        [ActionKind::Cloak] => ShipAction::Cloak,
        _ => return Ok(()),
    };
    let Some(frame) = state.abilities.runs.last().filter(|f| f.src == src) else {
        return Ok(());
    };
    let Some((Some(difficulty), _)) = super::grant_for(state, src.ship, Some(action.kind().into()))
    else {
        return Ok(());
    };
    super::super::actions::validate(
        state,
        frame.owner,
        &crate::Action::PerformAction {
            ship: src.ship,
            action,
            difficulty,
        },
    )
}

/// Niektóre karty rozpatrują akcję koordynowanego statku wewnątrz
/// programu, żeby później odwołać się do jej wyniku. Kilka takich
/// kart obserwuje ten sam wybór, także gdy gracz z niego rezygnuje.
pub(crate) fn resolves_coordinate(steps: &[Step]) -> bool {
    matches!(
        steps.first(),
        Some(Step::GrantAction {
            who: ShipRef::EvOther,
            ..
        })
    )
}

pub(crate) fn coordinate_handled(state: &GameState, moment: &Moment) -> bool {
    moment.ev == Ev::ActionPerformed
        && matches!(moment.action, Some((ActionKind::Coordinate, _)))
        && moment.used.iter().any(|&src| {
            src.ship == moment.subject
                && super::spec(state, src).is_some_and(|a| {
                    matches!(
                        a.when,
                        When::Window(Window::ReplaceAction(ActionKind::Coordinate))
                    ) || resolves_coordinate(&a.steps)
                })
        })
}

/// Squad Leader i Galek ograniczają wybór do akcji wspólnych. AP-5
/// zmienia wyłącznie warunek stresu. Obie reguły dotyczą też koordynacji
/// grupowej i tej wykonywanej jako skutek innej karty.
fn coordinate_limits(
    state: &GameState,
    source: ObjectId,
    target: ObjectId,
    kinds: &mut Option<Vec<BarKind>>,
    even_stressed: &mut bool,
) {
    let Some(ship) = state.ship(source) else {
        return;
    };
    let mut shared = false;
    super::hooks::visit(
        state,
        source,
        ship,
        Some(target),
        |h| match h {
            Hook::CoordinateStressed => Some(true),
            Hook::CoordinateOwnBar => Some(false),
            _ => None,
        },
        |stress, _| {
            if stress {
                *even_stressed = true
            } else {
                shared = true
            }
        },
    );
    if shared {
        let mut common = action_choices(state, source, true, false);
        if state
            .ship(target)
            .and_then(|s| s.card.as_ref())
            .is_some_and(|c| c.bar.is_some())
        {
            let recipient = action_choices(state, target, true, false);
            common.retain(|kind| recipient.contains(kind));
        }
        if let Some(allowed) = kinds {
            common.retain(|kind| allowed.contains(kind));
        }
        *kinds = Some(common);
    }
}

/// Kolor sprawdzamy przed narzuceniem nowego koloru przez GrantAction.
/// Samodzielna akcja nie uprawnia do wykonania drugiej części akcji łączonej.
fn action_choices(state: &GameState, id: ObjectId, bar_only: bool, white: bool) -> Vec<BarKind> {
    let Some(ship) = state.ship(id) else {
        return Vec::new();
    };
    let mut kinds: Vec<_> = crate::rules::action_bar(state, id)
        .into_iter()
        .filter(|e| !e.linked && (!white || e.color == Difficulty::White))
        .map(|e| e.kind)
        .collect();
    if bar_only {
        return kinds;
    }
    for card in super::iter_slots(ship) {
        let Some(p) = super::program(state, ship, card) else {
            continue;
        };
        for (i, a) in p.abilities.iter().enumerate() {
            if let When::Action(color) = a.when {
                let kind = ActionKind::Card {
                    card,
                    ability: i as u8,
                };
                if !white
                    || crate::rules::action_difficulty(state, id, kind, color) == Difficulty::White
                {
                    kinds.push(kind.into());
                }
            }
        }
    }
    kinds
}

/// Przy koordynacji grupowej ta sama karta może zajmować różne
/// miejsca w wyposażeniu obu statków. Rozróżniamy też jej nagłówki Action.
/// Konkretna karta uszkodzenia zawsze daje odrębną akcję (RR Actions).
fn group_choices(
    st: &GameState,
    id: ObjectId,
    first: Option<(ObjectId, BarKind)>,
) -> Option<Vec<BarKind>> {
    use crate::signal::CardSlot;
    let unrestricted = st
        .ship(id)
        .and_then(|s| s.card.as_ref())
        .is_some_and(|c| c.bar.is_none());
    let Some((source, kind)) = first else {
        return (!unrestricted).then(|| action_choices(st, id, false, false));
    };
    let BarKind::Standard(ActionKind::Card { card, ability }) = kind else {
        let allowed = unrestricted
            || crate::rules::action_bar(st, id)
                .iter()
                .any(|e| !e.linked && e.kind == kind);
        return Some(if allowed { vec![kind] } else { vec![] });
    };
    let key = |id, slot| {
        let ship = st.ship(id)?;
        let card = ship.card.as_ref()?;
        match slot {
            CardSlot::Pilot => Some(&card.pilot.xws),
            CardSlot::ShipAbility => Some(&card.ship.xws),
            CardSlot::Upgrade(i) => Some(&card.upgrades.get(usize::from(i))?.card.xws),
            CardSlot::Condition(i) => ship.conditions.iter().find(|c| c.id == i).map(|c| &c.xws),
            _ => None,
        }
    };
    let same = |k: &BarKind| {
        let BarKind::Standard(ActionKind::Card {
            card: other,
            ability: n,
        }) = *k
        else {
            return false;
        };
        n == ability
            && std::mem::discriminant(&card) == std::mem::discriminant(&other)
            && key(source, card)
                .zip(key(id, other))
                .is_some_and(|(a, b)| a == b)
    };
    Some(
        action_choices(st, id, false, false)
            .into_iter()
            .filter(same)
            .collect(),
    )
}

/// Tylko nagłówek Action na rzeczywistej odkrytej karcie uszkodzenia.
/// Lista jest częścią uprawnienia, panel nadal wyświetla wszystkie karty.
pub(super) fn damage_actions(st: &GameState, id: ObjectId) -> Vec<BarKind> {
    let Some(s) = st.ship(id) else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for (i, c) in s.damage.iter().enumerate() {
        let Some(k) = c.kind.filter(|_| c.faceup) else {
            continue;
        };
        let Some(ability) = crate::rules::damage::repair_action(k) else {
            continue;
        };
        let kind = ActionKind::Card {
            card: crate::signal::CardSlot::Damage(i as u8),
            ability,
        };
        if !s.actions.contains(&kind) && !st.abilities.damage_pending(id, i as u8) {
            list.push(kind.into());
        }
    }
    list
}

pub(crate) fn exec(state: &mut GameState, fx: &mut Effects, f: &Frame, s: &Step) -> Flow {
    let env = Env {
        st: state,
        src: f.src,
        owner: f.owner,
        ctx: &f.ctx,
    };
    match s {
        Step::Perform {
            who,
            action,
            target,
            ..
        } => {
            let Some(w) = env.ship(*who) else {
                return Flow::Next;
            };
            let t = target.and_then(|t| env.ship(t));
            let token = |k: ActionKind| match k {
                ActionKind::Focus => Some(Token::Focus),
                ActionKind::Evade => Some(Token::Evade),
                ActionKind::Calculate => Some(Token::Calculate),
                _ => None,
            };
            match (action, t) {
                (ActionKind::Cloak, None) => {
                    if state.ship(w).is_none_or(|s| {
                        super::super::tokens::cloaked(s) || s.actions.contains(&ActionKind::Cloak)
                    }) {
                        return Flow::Abort;
                    }
                    let Ok((events, ops)) = super::super::perform_action(
                        state,
                        f.owner,
                        w,
                        ShipAction::Cloak,
                        crate::squad::Difficulty::White,
                    ) else {
                        return Flow::Abort;
                    };
                    fx.events.extend(events);
                    fx.ops.extend(ops);
                    Flow::Next
                }
                (ActionKind::Coordinate, Some(t)) => {
                    if !super::super::actions::may_coordinate(state, w, t) {
                        return Flow::Abort;
                    }
                    let mut even_stressed = false;
                    let mut kinds = None;
                    coordinate_limits(state, w, t, &mut kinds, &mut even_stressed);
                    fx.events.push(Event::ActionEffect {
                        ship: w,
                        action: ShipAction::Coordinate { target: t },
                    });
                    let owner = state.ship(t).map_or(f.owner, |s| s.owner);
                    Flow::Wait(
                        owner,
                        Wait::Action {
                            ship: t,
                            kinds,
                            color: None,
                            even_stressed,
                            gain_on_attempt: None,
                            grant: super::Grant::Optional,
                        },
                    )
                }
                (ActionKind::Jam, Some(t)) => {
                    if let Some(ship) = state.ships.get_mut(&t)
                        && gain(ship, t, Token::Jam, fx)
                    {
                        gained(state, f.owner, t, Token::Jam, fx);
                    }
                    fx.events.push(Event::ActionEffect {
                        ship: w,
                        action: ShipAction::Jam { target: t },
                    });
                    Flow::Next
                }
                (ActionKind::Lock, Some(t)) => {
                    steps_lock::acquire(state, f.owner, w, t, fx);
                    Flow::Next
                }
                (k, _) => {
                    if let Some(tok) = token(*k)
                        && let Some(ship) = state.ships.get_mut(&w)
                        && gain(ship, w, tok, fx)
                    {
                        gained(state, f.owner, w, tok, fx);
                    }
                    Flow::Next
                }
            }
        }
        Step::CoordinateGroup(color) => {
            let Some(first) = f.ctx.granted_target else {
                return Flow::Next;
            };
            let mut list = vec![vec![first]];
            for &id in f.ctx.targets.last().into_iter().flatten().take(2) {
                if id != first && super::super::actions::coordinate_target(state, f.src.ship, id) {
                    list.push(vec![id]);
                    fx.events.push(Event::ActionEffect {
                        ship: f.src.ship,
                        action: ShipAction::Coordinate { target: id },
                    });
                }
            }
            let steps = (0..list.len())
                .map(|i| Step::GrantAction {
                    who: crate::ability::ShipRef::Target(i as u8),
                    filter: ActionFilter::GroupCoordinate,
                    color: *color,
                    even_stressed: false,
                    gain_on_attempt: None,
                })
                .collect();
            let mut group = super::run::child(f, Vec::new(), steps);
            group.ctx.targets = list;
            group.ctx.group_action = None;
            Flow::Push(Box::new(group))
        }
        Step::GrantAction {
            who,
            filter,
            color,
            even_stressed,
            gain_on_attempt,
        } => {
            let Some(w) = env.ship(*who) else {
                return Flow::Next;
            };
            let mut kinds = match filter {
                ActionFilter::LockObject(_) => Some(vec![ActionKind::Lock.into()]),
                ActionFilter::Kinds(v) => {
                    Some(v.iter().copied().map(crate::squad::BarKind::from).collect())
                }
                ActionFilter::TurnBoost | ActionFilter::BoostAlong(_) => {
                    Some(vec![crate::squad::BarKind::Boost])
                }
                ActionFilter::LongReposition(k) => Some(vec![(*k).into()]),
                ActionFilter::GroupCoordinate => group_choices(state, w, f.ctx.group_action),
                ActionFilter::DamageCards => Some(damage_actions(state, w)),
                ActionFilter::Any => None,
                ActionFilter::White => Some(action_choices(state, w, false, true)),
                ActionFilter::WhiteOnBar => Some(action_choices(state, w, true, true)),
                ActionFilter::EvAction => {
                    Some(f.ctx.action.into_iter().map(|(k, _)| k.into()).collect())
                }
                ActionFilter::OnBarOf(source) => {
                    let Some(id) = env.ship(*source) else {
                        return Flow::Next;
                    };
                    Some(action_choices(state, id, true, false))
                }
            };
            let owner = state.ship(w).map_or(f.owner, |s| s.owner);
            let mut action_color = *color;
            let mut action_stressed = *even_stressed;
            if matches!(filter, ActionFilter::GroupCoordinate)
                || (*who == ShipRef::EvOther
                    && matches!(f.ctx.action, Some((ActionKind::Coordinate, _))))
            {
                coordinate_limits(state, f.src.ship, w, &mut kinds, &mut action_stressed);
            }
            let mut attempt = *gain_on_attempt;
            if f.root
                && super::spec(state, f.src).is_some_and(|a| {
                    matches!(
                        a.when,
                        crate::ability::When::Window(crate::ability::Window::ReplaceAction(_))
                    )
                })
                && let [.., parent, _] = state.abilities.runs.as_slice()
                && let Some((
                    _,
                    Wait::Action {
                        color,
                        even_stressed,
                        gain_on_attempt,
                        ..
                    },
                )) = parent.wait
            {
                action_color = action_color.or(color);
                action_stressed |= even_stressed;
                attempt = attempt.or(gain_on_attempt);
            }
            Flow::Wait(
                owner,
                Wait::Action {
                    ship: w,
                    kinds,
                    color: action_color,
                    even_stressed: action_stressed,
                    gain_on_attempt: attempt,
                    grant: super::Grant::Optional,
                },
            )
        }
        _ => Flow::Next,
    }
}
