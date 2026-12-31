//! Aktywacja po wykonanym manewrze, kolizje i SLAM.
//! Pochodzenie: CollisionRules.cs, OffTheBoardRule.cs z FlyCasual (Sandrem,
//! c5ed93ae, MIT, NOTICE). Pierwszeństwo RR FLEE, OVERLAP i SLAM, zob. docs/rules-notes.md.

use super::{Effects, RuleError, actions};
use crate::action::ShipAction;
use crate::geometry::ObjectId;
use crate::squad::{BarKind, Difficulty};
use crate::state::{ActionKind, Pending, PendingKind, Phase, RollReason, Token, UndoOp};
use crate::{Action, Event, GameState, PlayerId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    Open,
    Used,
    FriendlyOverlap,
    EnemyOverlap,
    AfterEnemyOverlap,
    Closed,
    Finished,
}

pub(super) fn can_finish(st: &GameState, id: ObjectId) -> bool {
    st.phase == Phase::Activation
        && current(st, id).is_some_and(|a| a.step != Step::Finished)
        && st.pending.is_empty()
}

pub(super) fn finish(st: &mut GameState, id: ObjectId) {
    if let Some(a) = st.activation.as_mut().filter(|a| a.ship == id) {
        a.step = Step::Finished;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activation {
    pub ship: ObjectId,
    speed: u8,
    step: Step,
}

impl Activation {
    pub(crate) fn manual(ship: ObjectId, speed: u8) -> Self {
        Self {
            ship,
            speed,
            step: Step::Open,
        }
    }

    pub(crate) fn valid(self, state: &GameState) -> bool {
        matches!(state.phase, Phase::Activation | Phase::System)
            && state.ship(self.ship).is_some_and(|s| s.activated)
    }
}

pub(crate) fn after_deploy(st: &mut GameState, ship: ObjectId, speed: u8, events: &[Event]) {
    let step = if owes_roll(st, ship, st.ships[&ship].owner) {
        Step::FriendlyOverlap
    } else if events
        .iter()
        .any(|e| matches!(e,Event::Moved{bumped,..} if !bumped.is_empty()))
    {
        Step::EnemyOverlap
    } else if super::obstacle_effects::skips_action(st, ship, events) {
        Step::Closed
    } else {
        Step::Open
    };
    st.activation = Some(Activation { ship, speed, step });
}

fn current(state: &GameState, id: ObjectId) -> Option<Activation> {
    state.activation.filter(|a| a.ship == id && a.valid(state))
}

pub(crate) fn owes_roll(state: &GameState, ship: ObjectId, owner: PlayerId) -> bool {
    state.pending.iter().any(|p| {
        p.owner == owner
            && p.ship == ship
            && matches!(
                p.kind,
                PendingKind::Roll {
                    reason: RollReason::FriendlyOverlap
                }
            )
    })
}

pub(crate) fn activating(state: &GameState, id: ObjectId) -> bool {
    state.phase == Phase::Activation
        && (current(state, id).is_some()
            || (state.ship(id).is_some_and(|s| !s.activated)
                && state.dials.get(&id).is_some_and(|d| d.revealed.is_some())))
}

pub(crate) fn open(state: &GameState, ship: ObjectId) -> bool {
    current(state, ship).is_some_and(|a| a.step == Step::Open)
}

/// Wybór właściciela po manewrze, również przy kontakcie z przeciwnikiem.
/// Przeszkoda, zderzenie ze swoim statkiem lub karta mogą same pominąć krok.
pub fn action_required(st: &GameState) -> Option<ObjectId> {
    if !st.pending.is_empty() || st.abilities.busy() || st.attack.is_some() {
        return None;
    }
    unfinished(st)
}

/// Także w trakcie obowiązkowego przebiegu, gdy przycisk jeszcze czeka.
pub(super) fn unfinished(st: &GameState) -> Option<ObjectId> {
    let a = st.activation?;
    (st.phase == Phase::Activation
        && a.valid(st)
        && matches!(a.step, Step::Open | Step::EnemyOverlap))
    .then_some(a.ship)
}

pub(super) fn check_skip(st: &GameState, ship: ObjectId) -> Result<(), RuleError> {
    if let Some(ship) =
        super::pending::first(st).or_else(|| st.abilities.waiting().map(|(id, _)| id))
    {
        return Err(RuleError::Pending { ship });
    }
    if st.attack.is_some() {
        return Err(RuleError::AttackInProgress);
    }
    if action_required(st) != Some(ship) {
        return Err(RuleError::ActionStepClosed { ship });
    }
    Ok(())
}

pub(crate) fn skip(st: &mut GameState) {
    // Po rezygnacji pozostają dostępne osobne okna „after you activate”.
    st.activation.as_mut().expect("sprawdzony krok akcji").step = Step::Closed;
}

/// Zastąpienie SLAM przez zrzut ma sens wyłącznie wtedy, gdy jest co
/// zastępować. Używamy tej samej walidacji co po wybraniu manewru.
pub(super) fn can_slam(state: &GameState, ship: ObjectId) -> bool {
    let Some(s) = state.ship(ship).filter(|s| !super::destroyed(s)) else {
        return false;
    };
    let Some(card) = s.card.as_ref() else {
        return false;
    };
    let difficulty = actions::action_bar(state, ship)
        .into_iter()
        .find(|e| e.kind == BarKind::Slam)
        .map_or(Difficulty::White, |e| e.color);
    card.dial.iter().any(|d| {
        actions::validate(
            state,
            s.owner,
            &Action::PerformAction {
                ship,
                action: ShipAction::Slam(d.maneuver),
                difficulty,
            },
        )
        .is_ok()
    })
}

pub(super) fn red_overlap(state: &GameState, id: ObjectId, kind: ActionKind) -> bool {
    matches!(kind, ActionKind::Focus | ActionKind::Calculate)
        && current(state, id).is_some_and(|a| a.step == Step::EnemyOverlap)
        && super::ability::grant_for(state, id, Some(kind.into())).is_none()
}

pub(super) fn check_overlap(
    state: &GameState,
    ship: ObjectId,
    kind: ActionKind,
) -> Result<(), RuleError> {
    let Some(a) = current(state, ship) else {
        return Ok(());
    };
    if owes_roll(state, ship, state.ships[&ship].owner) {
        return Err(RuleError::OverlapAction { ship });
    }
    // Odrębna akcja z karty (np. Dauntless) ma własny kolor i nie zużywa
    // opcji czerwonego skupienia za kontakt z przeciwnikiem.
    if super::ability::grant_for(state, ship, Some(kind.into())).is_some() {
        return Ok(());
    }
    if matches!(a.step, Step::Closed | Step::Finished) {
        return Err(RuleError::ActionStepClosed { ship });
    }
    let allowed = match a.step {
        Step::Open | Step::Used | Step::Closed | Step::Finished => true,
        Step::AfterEnemyOverlap => false,
        // Zgoda na akcję za najechanie obowiązuje także po SLAM (do wydania XWA RRG).
        Step::EnemyOverlap => {
            red_overlap(state, ship, kind)
                && actions::has_action(state, ship, kind)
                && state.ships[&ship].token_count(Token::Stress) == 0
        }
        Step::FriendlyOverlap => false,
    };
    if allowed {
        Ok(())
    } else {
        Err(RuleError::OverlapAction { ship })
    }
}

pub(super) fn check(
    state: &GameState,
    ship: ObjectId,
    action: ShipAction,
    difficulty: Difficulty,
) -> Result<(), RuleError> {
    // Pominięcie zwykłego kroku nie blokuje drugiej części akcji z karty.
    // action_source wymaga udanej pierwszej części i braku zaległych rzutów.
    if let Err(err) = check_overlap(state, ship, action.kind())
        && super::live::action_source(
            state,
            state.ships[&ship].owner,
            ship,
            action.kind(),
            Some(difficulty),
        ) != Ok(true)
    {
        return Err(err);
    }
    if let ShipAction::Slam(m) = action {
        let s = &state.ships[&ship];
        let legal = current(state, ship).is_some_and(|a| {
            a.speed == m.speed
                && (a.step == Step::Open
                    || (matches!(a.step, Step::EnemyOverlap | Step::FriendlyOverlap)
                        && super::ability::grant_for(state, ship, Some(BarKind::Slam)).is_some()))
        }) && s
            .card
            .as_ref()
            .is_some_and(|c| c.dial.iter().any(|d| d.maneuver == m.on_dial()))
            && (super::ability::grant_for(state, ship, Some(BarKind::Slam)).is_some()
                || actions::action_bar(state, ship).iter().any(|e| {
                    e.kind == BarKind::Slam
                        && e.color
                            == actions::action_difficulty(state, ship, ActionKind::Slam, difficulty)
                }));
        if !legal {
            return Err(RuleError::InvalidSlam { ship });
        }
    }
    Ok(())
}

/// Po skutkach koloru. Tylko najechanie z pełnej pozycji decyduje, czy trzeba rzucić.
pub(crate) fn moved(
    state: &mut GameState,
    ship: ObjectId,
    speed: u8,
    slam: bool,
    fx: &mut Effects,
) {
    if state.phase == Phase::Setup {
        return;
    }
    let Some(s) = state.ship(ship) else { return };
    let owner = s.owner;
    let active = state.phase == Phase::Activation && (!s.activated || slam);
    let bumped = fx
        .events
        .iter()
        .find_map(|e| match e {
            Event::Moved { bumped, .. } => Some(bumped.as_slice()),
            _ => None,
        })
        .unwrap_or_default();
    let keeps_step = !slam
        && !bumped.is_empty()
        && super::ability::hooks::last(state, ship, s, |hook| {
            (*hook == crate::ability::Hook::ActAfterPartial).then_some(())
        })
        .is_some();
    let mut step = if bumped
        .iter()
        .any(|id| state.ship(*id).is_some_and(|b| b.owner == owner))
    {
        super::reserve::check_overlap(state, ship, bumped);
        let item = Pending {
            owner,
            ship,
            kind: PendingKind::Roll {
                reason: RollReason::FriendlyOverlap,
            },
        };
        fx.ops.push(UndoOp::Pending {
            item: item.clone(),
            index: state.pending.len() as u16,
            added: true,
        });
        state.pending.push(item);
        Step::FriendlyOverlap
    } else if !bumped.is_empty() {
        Step::EnemyOverlap
    } else if super::ability::hooks::last(state, ship, s, |h| {
        (*h == crate::ability::Hook::SkipActionStep).then_some(())
    })
    .is_some()
        || super::obstacle_effects::skips_action(state, ship, &fx.events)
    {
        // RR OBSTACLES pomija zwykły krok akcji. Osobne akcje przyznane
        // zdolnościami nadal przechodzą przez check_overlap.
        Step::Closed
    } else if slam {
        Step::Used
    } else {
        Step::Open
    };
    if keeps_step && !super::obstacle_effects::skips_action(state, ship, &fx.events) {
        // Zari zachowuje krok akcji, ale nadal musi rzucić za kolizję ze swoim.
        step = Step::Open;
    }
    if active {
        state.activation = Some(Activation { ship, speed, step });
    }
    super::obstacle_effects::enqueue(state, ship, owner, &mut fx.events);
}

/// Pominięcie kroku wykonania nie produkuje Moved ani ManeuverExecuted.
pub(super) fn skip_maneuver(state: &mut GameState, ship: ObjectId, fx: &mut Effects) -> bool {
    if state.phase != Phase::Activation {
        return false;
    }
    let Some(s) = state.ship(ship).filter(|s| !s.activated) else {
        return false;
    };
    let pose = s.pose;
    let Some(d) = state
        .dials
        .get_mut(&ship)
        .filter(|d| d.revealed.is_some() && !d.executed)
    else {
        return false;
    };
    d.executed = true;
    fx.ops.push(UndoOp::Pose {
        ship,
        from: pose,
        to: pose,
        dial_executed: Some(d.commit),
    });
    fx.ops
        .extend(crate::reducer::set_round(state, ship, Some(true), None));
    state.activation = Some(Activation {
        ship,
        speed: 0,
        step: Step::Open,
    });
    fx.events.push(Event::ManeuverSkipped { ship });
    true
}

pub(super) fn obstacle_ignored(st: &mut GameState, ship: ObjectId) {
    if current(st, ship).is_some_and(|a| a.step == Step::Closed)
        && !super::obstacle_effects::skips_action(st, ship, &[])
        && st.ship(ship).is_some_and(|s| {
            super::ability::hooks::last(st, ship, s, |h| {
                (*h == crate::ability::Hook::SkipActionStep).then_some(())
            })
            .is_none()
        })
        && let Some(a) = st.activation.as_mut()
    {
        a.step = Step::Open;
    }
}

/// Krok po rozliczeniu akcji. Przed wywołaniem zdolności używamy tej
/// samej reguły do ustalenia, czy zaczyna się już okno kolejnego statku.
fn step_after(
    a: Activation,
    state: &GameState,
    action: &Action,
    granted: bool,
    events: &[Event],
) -> Step {
    // Po udanym SLAM krok ustawił już moved. Nieudana próba zużywa akcję.
    // Uprawnienie z karty może wyprzedzać zwykły krok po manewrze.
    let failed_slam = matches!(
        action,
        Action::PerformAction {
            action: ShipAction::Slam(_),
            ..
        }
    ) && events
        .iter()
        .any(|e| matches!(e, Event::Moved { maneuver: None, .. }));
    let scenario_step = matches!(action, Action::Scramble {ship,..} | Action::Transmit {ship,..}
            | Action::Tow {ship,..} | Action::Jettison {ship} if *ship == a.ship);
    let partial_boost = events.iter().any(|e| {
        matches!(
            e,
            Event::Moved {
                kind: crate::geometry::MoveKind::Partial { .. },
                maneuver: None,
                ..
            }
        )
    });
    let normal = matches!(action,Action::PerformAction {ship,action,..}
            if *ship == a.ship && !matches!(action,ShipAction::Slam(_)) && !granted && !partial_boost);
    let card = !granted
        && events.iter().any(
            |e| matches!(e, Event::AbilityStarted { ship, action: Some(_), .. } if *ship == a.ship),
        );
    if normal || card || failed_slam || scenario_step {
        match a.step {
            Step::EnemyOverlap | Step::AfterEnemyOverlap => Step::AfterEnemyOverlap,
            Step::FriendlyOverlap => Step::FriendlyOverlap,
            Step::Closed => Step::Closed,
            _ if scenario_step || failed_slam || state.phase == Phase::System => Step::Closed,
            _ => Step::Used,
        }
    } else {
        a.step
    }
}

pub(crate) struct Timing {
    pub action_step: Option<ObjectId>,
    pub defer_next: bool,
    pub linked: Option<ObjectId>,
}

/// Ustal źródło przed zamknięciem momentów, tak samo jak pasek akcji.
pub(crate) fn linked_action(st: &GameState, action: &Action) -> Option<ObjectId> {
    let Action::PerformAction {
        ship,
        action,
        difficulty,
    } = *action
    else {
        return None;
    };
    let owner = st.ship(ship)?.owner;
    (super::live::action_source(st, owner, ship, action.kind(), Some(difficulty)) == Ok(true))
        .then_some(ship)
}

pub(crate) fn timing(
    st: &GameState,
    action: &Action,
    granted: bool,
    events: &[Event],
    action_step: Option<ObjectId>,
    legacy: bool,
    linked: Option<ObjectId>,
) -> Timing {
    let defer_next = !legacy
        && st.phase == Phase::Activation
        && (!st.pending.is_empty()
            || st.activation.is_some_and(|a| {
                a.valid(st)
                    && st.ship(a.ship).is_some_and(|s| !super::destroyed(s))
                    && matches!(
                        step_after(a, st, action, granted, events),
                        Step::Open | Step::EnemyOverlap
                    )
            }));
    Timing {
        action_step,
        defer_next,
        linked,
    }
}

/// Zmiana kroku jest skutkiem tej samej akcji co manewr, rzut, pas lub odsłonięcie.
pub(crate) fn after(
    state: &mut GameState,
    action: &Action,
    before: Option<Activation>,
    granted: bool,
    events: &[Event],
    ops: &mut Vec<UndoOp>,
) {
    if state.activation.is_some_and(|a| !a.valid(state)) {
        state.activation = None;
    }
    if matches!(action, Action::Undo) {
        return;
    }
    if matches!(action, Action::Pass { .. } | Action::DialReveal { .. })
        && !events
            .iter()
            .any(|e| matches!(e, Event::ManeuverSkipped { .. }))
    {
        state.activation = None;
    } else if let Some(mut a) = state.activation {
        a.step = step_after(a, state, action, granted, events);
        state.activation = Some(a);
    }
    if before != state.activation {
        ops.push(UndoOp::Activation {
            before,
            after: state.activation,
        });
    }
}
