//! Uzgodnione zmiany stanu partii. Decyzje o przyjęciu konkretnej wersji
//! listy należą do sesji. Rdzeń stosuje całość w jednym wpisie.

use serde::{Deserialize, Serialize};

use crate::geometry::device::DeviceKind;
use crate::geometry::{Move, ObjectId, Pose};
use crate::rules::{self, TurretFacing, Weapon, mission};
use crate::signal::CardSlot;
use crate::state::{
    ActionKind, AttackStep, Counter, DamageCard, DieFace, Phase, RollId, Token, UndoEntry, UndoOp,
};
use crate::{ActionError, Event, GameState, PlayerId};
use std::collections::BTreeMap;

mod combat;
mod equipment;
mod undo;
pub use equipment::{ability_used, device_supported, next_device_id};
pub use undo::{ManualUndo, reversible};
pub(crate) use undo::{blocked, revert};

pub const MAX_ROWS: usize = 256;

/// Pozycja startowa i szablon ostatniego zatwierdzonego ruchu każdego statku.
pub type PlayedTemplates = BTreeMap<ObjectId, (Pose, Move)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualRow {
    pub player: PlayerId,
    pub op: ManualOp,
}

/// Operacje zmieniają wskazane dane bez rozliczania reakcji na zwykłą akcję.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManualOp {
    ChangeToken {
        ship: ObjectId,
        token: Token,
        delta: i16,
    },
    SetCounter {
        ship: ObjectId,
        counter: Counter,
        value: u16,
    },
    MoveByTemplate {
        ship: ObjectId,
        movement: Move,
    },
    SetPose {
        ship: ObjectId,
        pose: Pose,
    },
    AdvancePhase,
    RotateTurret {
        ship: ObjectId,
        facing: TurretFacing,
    },
    FlipCard {
        ship: ObjectId,
        card: u8,
    },
    SetDieFace {
        roll: RollId,
        die: u8,
        face: DieFace,
    },
    SetActivated {
        ship: ObjectId,
        value: bool,
    },
    SetEngaged {
        ship: ObjectId,
        value: bool,
    },
    SetAction {
        ship: ObjectId,
        kind: ActionKind,
        value: bool,
    },
    SetFirstPlayer {
        player: PlayerId,
    },
    AddDamage {
        ship: ObjectId,
        card: DamageCard,
    },
    RemoveDamage {
        ship: ObjectId,
        card: u8,
    },
    SetObjectives {
        player: PlayerId,
        points: u8,
    },
    SetActionStep {
        ship: ObjectId,
        open: bool,
    },
    SetHalfPoints {
        ship: ObjectId,
        value: bool,
    },
    SetCardToken {
        ship: ObjectId,
        card: CardSlot,
        token: Token,
        value: u16,
    },
    StartAttack {
        ship: ObjectId,
        target: ObjectId,
        weapon: Weapon,
    },
    SetAttackStep {
        step: AttackStep,
    },
    ClearAttack,
    AddDie {
        roll: RollId,
        face: DieFace,
    },
    RemoveDie {
        roll: RollId,
        die: u8,
    },
    SetObstaclePose {
        id: ObjectId,
        pose: Pose,
    },
    SetDevicePose {
        id: ObjectId,
        pose: Pose,
    },
    SetObjectivePose {
        index: u8,
        pose: Pose,
    },
    SkipPending {
        ship: ObjectId,
    },
    SkipAbility {
        ship: ObjectId,
    },
    AddDevice {
        id: ObjectId,
        ship: ObjectId,
        kind: DeviceKind,
        pose: Pose,
    },
    RemoveDevice {
        id: ObjectId,
    },
    SetDeviceFuses {
        id: ObjectId,
        value: u8,
    },
    SetAbilityUsed {
        ship: ObjectId,
        card: CardSlot,
        ability: u8,
        value: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManualProblem {
    Empty,
    Bounds,
    Ship,
    Token,
    Lock,
    Card,
    Pose,
    Movement,
    Phase,
    Waiting,
    Dial,
    Revert,
    Score,
    Object,
    Attack,
    Dice,
    Damage,
    Inconsistent,
}

impl core::fmt::Display for ManualProblem {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Empty => "Add a change before approving",
            Self::Bounds => "Too many changes for a single manual entry",
            Self::Ship => "Ship is not on the table",
            Self::Token => "Check the number of tokens on the ship",
            Self::Lock => "Choose a different, existing lock target",
            Self::Card => "Check the selected card, slot and side",
            Self::Pose => "Position or rotation is outside the supported area",
            Self::Movement => "This base has no such template",
            Self::Phase => "Check the phase, round and activation step",
            Self::Waiting => "Resolve the pending decision before changing phases",
            Self::Dial => "Complete the missing dials in Planning or resolve the activations manually",
            Self::Revert => "Only the latest manual entry can be reversed, with both players' approval",
            Self::Score => "Check the current round, remaining health and objective points",
            Self::Object => "Check the selected object and its position",
            Self::Attack => "Check the active attack, weapon and step. Revealed dice cannot be rolled again",
            Self::Dice => "Select an active dice pool, a matching face and a valid die",
            Self::Damage => "Check the damage card and the available deck",
            Self::Inconsistent => "These changes leave an inconsistent position. Check the linked objects and pending steps",
        })
    }
}

type Problem = ManualProblem;

pub(crate) fn available(st: &GameState) -> Result<(), ActionError> {
    if let Some(&roll) = st.rolls.keys().next() {
        return Err(ActionError::RollPending(roll));
    }
    if st.mission.finished() {
        return Err(ActionError::Rule(rules::RuleError::GameOver));
    }
    Ok(())
}

fn error(problem: Problem) -> ActionError {
    ActionError::Manual { row: 0, problem }
}

pub(crate) fn blocked_error() -> ActionError {
    error(Problem::Revert)
}

/// Widok roboczy. Pozwala np. przejść do System i dopisać pierwszego
/// gracza później. Ostatecznej pozycji po szablonie nigdy nie udostępnia.
pub fn preview(base: &GameState, rows: &[ManualRow]) -> Result<GameState, ActionError> {
    let mut st = base.clone();
    plan(&mut st, rows, true)?;
    Ok(st)
}

/// Sprawdzenie przed głosowaniem, także limitów odwrócenia oraz pełnego
/// wyniku na rzeczywistych pozycjach po szablonach.
pub fn validate(base: &GameState, rows: &[ManualRow]) -> Result<(), ActionError> {
    let mut st = base.clone();
    execute(base, &mut st, PlayerId::Host, rows).map(drop)
}

/// Pełny wynik publiczny do przeglądu. Nie zawiera danych stosów
/// przygotowanego wpisu ani pomiarów z pozycji po szablonach.
pub fn report(base: &GameState, rows: &[ManualRow]) -> Result<GameState, ActionError> {
    validate(base, rows)?;
    let mut st = preview(base, rows)?;
    finish(&mut st).map_err(error)?;
    Ok(st)
}

pub(crate) fn apply(
    st: &mut GameState,
    actor: PlayerId,
    rows: &[ManualRow],
) -> Result<Vec<Event>, ActionError> {
    let old = st.clone();
    let templates = execute(&old, st, actor, rows)?;
    Ok(vec![Event::ManualApplied {
        rows: rows.to_vec(),
        templates,
        reversed: None,
    }])
}

fn execute(
    old: &GameState,
    st: &mut GameState,
    actor: PlayerId,
    rows: &[ManualRow],
) -> Result<PlayedTemplates, ActionError> {
    if rows.is_empty() {
        return Err(error(Problem::Empty));
    }
    let templates = plan(st, rows, false)?;
    finish(st).map_err(error)?;
    let advanced = (st.phase, st.round) != (old.phase, old.round);
    // Pierwszeństwo blokuje wybór scenariusza i przeszkód w zwykłej grze.
    // Nie zostawiamy graczy w Setup bez możliwości jego dokończenia.
    if old.phase == Phase::Setup && (advanced || old.first_player != st.first_player) {
        if !st.squads_ready() {
            return Err(ActionError::Rule(rules::RuleError::SquadsRequired));
        }
        if st.mission.scenario == mission::Scenario::Manual {
            return Err(ActionError::Rule(rules::RuleError::ChooseMission));
        }
    }
    if st.phase == Phase::Planning
        && st.first_player.is_some()
        && (advanced || old.first_player != st.first_player)
        && st
            .ships
            .keys()
            .any(|id| st.dials.get(id).is_none_or(|d| d.revealed.is_some()))
    {
        return Err(error(Problem::Dial));
    }
    if matches!(st.phase, Phase::System | Phase::Activation)
        && st.ships.iter().any(|(id, s)| {
            !s.activated
                && (advanced || old.ship(*id).is_some_and(|s| s.activated))
                && !st.dials.contains_key(id)
        })
    {
        return Err(error(Problem::Dial));
    }
    if advanced
        && !matches!(st.phase, Phase::Planning | Phase::Setup)
        && st.first_player.is_none()
        && st.squads_ready()
    {
        return Err(ActionError::Rule(rules::RuleError::FirstPlayerMissing));
    }
    undo::record(old, st, actor, rows).map_err(error)?;
    st.validate().map_err(|_| error(Problem::Inconsistent))?;
    Ok(templates)
}

fn plan(
    st: &mut GameState,
    rows: &[ManualRow],
    hidden: bool,
) -> Result<PlayedTemplates, ActionError> {
    available(st)?;
    let mut templates = PlayedTemplates::new();
    if rows.len() > MAX_ROWS {
        return Err(ActionError::TooManyChanges);
    }
    if rows.is_empty() {
        return Ok(templates);
    }
    st.seq = st
        .seq
        .checked_add(1)
        .ok_or_else(|| error(Problem::Bounds))?;
    for (index, row) in rows.iter().enumerate() {
        if !hidden {
            match row.op {
                ManualOp::MoveByTemplate { ship, movement } => {
                    if let Some(s) = st.ship(ship) {
                        templates.insert(ship, (s.pose, movement));
                    }
                }
                ManualOp::SetPose { ship, .. } => {
                    templates.remove(&ship);
                }
                ManualOp::AdvancePhase if matches!(st.phase, Phase::End | Phase::Setup) => {
                    templates.clear()
                }
                _ => {}
            }
        }
        change(st, row.op, hidden).map_err(|problem| ActionError::Manual {
            row: index as u16 + 1,
            problem,
        })?;
    }
    mission::update(st, &mut Vec::new());
    Ok(templates)
}

fn ship_mut(st: &mut GameState, id: ObjectId) -> Result<&mut crate::state::Ship, Problem> {
    st.ships.get_mut(&id).ok_or(Problem::Ship)
}

/// Krok, który można zamknąć ręcznie. Otwarte okno w System lub w trakcie
/// decyzji o efekcie nie wymaga jeszcze zwykłego Skip action.
pub fn open_action_step(st: &GameState) -> Option<ObjectId> {
    let ship = st.activation?.ship;
    (rules::activation::open(st, ship) || rules::action_required(st) == Some(ship)).then_some(ship)
}

fn change(st: &mut GameState, op: ManualOp, hidden: bool) -> Result<(), Problem> {
    use ManualOp::*;
    match op {
        ChangeToken { ship, token, delta } => {
            if let Token::Lock { target } = token
                && delta > 0
                && (ship == target || !st.lock_target(target))
            {
                return Err(Problem::Lock);
            }
            let s = ship_mut(st, ship)?;
            let value = s
                .token_count(token)
                .checked_add_signed(delta)
                .ok_or(Problem::Token)?;
            if value == 0 {
                s.tokens.remove(&token);
            } else {
                s.tokens.insert(token, value);
            }
        }
        SetCounter {
            ship,
            counter,
            value,
        } => {
            let s = ship_mut(st, ship)?;
            if let Counter::UpgradeCharges(i) = counter
                && s.card
                    .as_ref()
                    .and_then(|c| c.upgrades.get(usize::from(i)))
                    .is_none()
            {
                return Err(Problem::Card);
            }
            crate::reducer::set_counter(s, counter, value);
            if matches!(counter, Counter::Hull | Counter::Shields) {
                mission::update(st, &mut Vec::new());
            }
        }
        MoveByTemplate { ship, movement } => {
            let s = ship_mut(st, ship)?;
            let pose = crate::geometry::final_pose(s.pose, movement, s.size)
                .map_err(|_| Problem::Movement)?;
            if !hidden {
                if !crate::state::pose_ok(pose) {
                    return Err(Problem::Pose);
                }
                s.pose = pose;
            }
        }
        SetPose { ship, pose } => {
            if !crate::state::pose_ok(pose) {
                return Err(Problem::Pose);
            }
            ship_mut(st, ship)?.pose = pose;
        }
        AdvancePhase => advance(st)?,
        RotateTurret { ship, facing } => {
            let s = ship_mut(st, ship)?;
            if (s.card.is_some() && !rules::has_turret(s))
                || !TurretFacing::for_ship(s).contains(&facing)
            {
                return Err(Problem::Card);
            }
            s.turret = facing;
        }
        FlipCard { ship, card } => {
            let s = ship_mut(st, ship)?;
            if !s
                .card
                .as_ref()
                .and_then(|c| c.upgrades.get(usize::from(card)))
                .is_some_and(|c| c.dual)
            {
                return Err(Problem::Card);
            }
            if !s.flipped.remove(&card) {
                s.flipped.insert(card);
            }
        }
        SetActivated { ship, value } => {
            ship_mut(st, ship)?.activated = value;
            if !value {
                if st.activation.is_some_and(|a| a.ship == ship) {
                    st.activation = None;
                }
                if let Some(d) = st.dials.get_mut(&ship) {
                    d.executed = false;
                }
            }
        }
        SetEngaged { ship, value } => ship_mut(st, ship)?.engaged = value,
        SetAction { ship, kind, value } => {
            if let ActionKind::Card { card, ability } = kind
                && rules::ability::spec(
                    st,
                    rules::ability::AbilityRef {
                        ship,
                        card,
                        ability,
                    },
                )
                .is_none()
            {
                return Err(Problem::Card);
            }
            let actions = &mut ship_mut(st, ship)?.actions;
            if value {
                actions.insert(kind);
            } else {
                actions.remove(&kind);
            }
        }
        SetFirstPlayer { player } => st.first_player = Some(player),
        AddDamage { ship, card } => {
            let s = st.ship(ship).ok_or(Problem::Ship)?;
            if s.damage.len() >= crate::state::MAX_DAMAGE_CARDS
                || card.faceup != card.kind.is_some()
                || card
                    .kind
                    .is_some_and(|k| rules::damage_pool(st, s.owner)[k.index()] == 0)
            {
                return Err(Problem::Damage);
            }
            ship_mut(st, ship)?.damage.push(card);
        }
        RemoveDamage { ship, card } => {
            if st.abilities.damage_pending(ship, card) || st.abilities.repair_target() == Some(ship)
            {
                return Err(Problem::Waiting);
            }
            let s = ship_mut(st, ship)?;
            if usize::from(card) >= s.damage.len() {
                return Err(Problem::Damage);
            }
            s.damage.remove(usize::from(card));
            let shift = |slot| match slot {
                CardSlot::Damage(i) if i == card => None,
                CardSlot::Damage(i) if i > card => Some(CardSlot::Damage(i - 1)),
                _ => Some(slot),
            };
            s.card_state = std::mem::take(&mut s.card_state)
                .into_iter()
                .filter_map(|(slot, data)| Some((shift(slot)?, data)))
                .collect();
            s.actions = std::mem::take(&mut s.actions)
                .into_iter()
                .filter_map(|kind| match kind {
                    ActionKind::Card { card, ability } => Some(ActionKind::Card {
                        card: shift(card)?,
                        ability,
                    }),
                    _ => Some(kind),
                })
                .collect();
            st.abilities.damage_removed(ship, card);
        }
        SetObjectives { player, points } => {
            if !st.mission.scenario.objective_values().contains(&points)
                || st.phase != Phase::End
                || !(2..=mission::LAST_ROUND).contains(&st.round)
            {
                return Err(Problem::Score);
            }
            mission::award(st, player, points);
        }
        SetActionStep { ship, open } => {
            if !matches!(st.phase, Phase::Activation | Phase::System)
                || st
                    .activation
                    .is_some_and(|a| a.ship != ship && (!open || open_action_step(st).is_some()))
                || !st.ships.contains_key(&ship)
            {
                return Err(Problem::Phase);
            }
            if open {
                let speed = st
                    .dials
                    .get(&ship)
                    .and_then(|d| d.revealed)
                    .map_or(0, |m| m.speed);
                ship_mut(st, ship)?.activated = true;
                st.activation = Some(rules::activation::Activation::manual(ship, speed));
            } else {
                st.activation = None;
            }
        }
        SetHalfPoints { ship, value } => {
            if !st.mission.set_half_points(ship, value) {
                return Err(Problem::Ship);
            }
            mission::update(st, &mut Vec::new());
            if st.mission.half_points(ship) != value {
                return Err(Problem::Score);
            }
        }
        SetCardToken {
            ship,
            card,
            token,
            value,
        } => {
            let s = st.ship(ship).ok_or(Problem::Ship)?;
            if rules::ability::program(st, s, card).is_none() || matches!(token, Token::Lock { .. })
            {
                return Err(Problem::Card);
            }
            let cards = &mut ship_mut(st, ship)?.card_state;
            let data = cards.entry(card).or_default();
            if value == 0 {
                data.tokens.remove(&token);
            } else {
                data.tokens.insert(token, value);
            }
            if data.tokens.is_empty() && data.fuses == 0 {
                cards.remove(&card);
            }
        }
        StartAttack {
            ship,
            target,
            weapon,
        } => combat::start(st, ship, target, weapon)?,
        SetAttackStep { step } => combat::set_step(st, step)?,
        ClearAttack => combat::clear(st)?,
        SetDieFace { roll, die, face } => combat::dice(st, roll, Some(die), Some(face))?,
        AddDie { roll, face } => combat::dice(st, roll, None, Some(face))?,
        RemoveDie { roll, die } => combat::dice(st, roll, Some(die), None)?,
        SetObstaclePose { id, pose } => {
            let t = st
                .obstacles
                .tokens
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or(Problem::Object)?;
            if !t.manual_position(st.phase, pose) {
                return Err(Problem::Pose);
            }
        }
        SetDevicePose { id, pose } => {
            let d = st
                .devices
                .tokens
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or(Problem::Object)?;
            if !crate::state::pose_ok(pose) || !crate::geometry::device::on_mat(d.kind, pose) {
                return Err(Problem::Pose);
            }
            d.pose = pose;
        }
        SetObjectivePose { index, pose } => {
            if st.phase == Phase::Setup
                || !crate::state::pose_ok(pose)
                || !st.mission.manual_position(usize::from(index), pose, st.seq)
            {
                return Err(Problem::Object);
            }
        }
        SkipPending { ship } => {
            if st.pending.first().is_none_or(|p| p.ship != ship) {
                return Err(Problem::Waiting);
            }
            st.pending.remove(0);
            rules::reserve::after(st);
        }
        SkipAbility { ship } => {
            let rt = &mut st.abilities;
            if rt.damage_review.is_some()
                || !rt
                    .runs
                    .last()
                    .is_some_and(|f| f.src.ship == ship && f.wait.is_some())
            {
                return Err(Problem::Waiting);
            }
            rt.runs.pop();
        }
        AddDevice {
            id,
            ship,
            kind,
            pose,
        } => equipment::add(st, id, ship, kind, pose)?,
        RemoveDevice { id } => equipment::remove(st, id)?,
        SetDeviceFuses { id, value } => equipment::fuses(st, id, value)?,
        SetAbilityUsed {
            ship,
            card,
            ability,
            value,
        } => equipment::set_used(st, ship, card, ability, value)?,
    }
    Ok(())
}

/// Granice ręczne zamykają zakres danych technicznych poprzedniego kroku,
/// bez rozliczania kart i bez wysyłania NextPhase ani potwierdzeń.
fn advance(st: &mut GameState) -> Result<(), Problem> {
    use crate::ability::{PhaseAt, Until, When};
    if st.attack.is_some() {
        return Err(Problem::Attack);
    }
    if st.abilities.busy()
        || st.abilities.damage_review.is_some()
        || !st.pending.is_empty()
        || st.devices.choice.is_some()
        || st.reserve.emergency().is_some()
        || st.mission.must_forget().is_some()
        || st.mission.dropping().is_some()
    {
        return Err(Problem::Waiting);
    }
    if st.mission.finished()
        || (st.phase == Phase::End && st.round >= mission::LAST_ROUND)
        || (st.mission.scenario.is_campaign() && mission::result(st).is_some())
    {
        return Err(Problem::Phase);
    }
    let from = st.phase;
    mission::update(st, &mut Vec::new());
    (st.phase, st.round) = rules::advance(from, st.round);
    st.activation = None;
    rules::ability::moments::close(st);
    st.abilities.deferred_end = false;
    st.abilities.phase_end_done = None;
    st.abilities.delayed.retain(|d| {
        !matches!(d.at, When::Phase(p, part)
        if (p == from && part == PhaseAt::End) || (p == st.phase && part != PhaseAt::End))
    });
    st.abilities.timed.retain(|t| {
        (t.until == Until::EndOfRound && st.phase != Phase::Planning)
            || (t.until == Until::EndOfActivation && st.phase == Phase::Activation)
    });
    st.devices.manual_transition(from);
    if from == Phase::System {
        st.reserve.end_system();
    }
    if st.phase == Phase::Planning {
        st.dials.clear();
        st.first_player = None;
        st.reserve.reset();
        rules::ability::moments::prune_used(st);
        st.abilities.tractored_this_round.clear();
        for ship in st.ships.values_mut() {
            ship.activated = false;
            ship.engaged = false;
            ship.actions.clear();
            ship.attacks_round.clear();
            ship.ion_maneuver = false;
        }
    }
    Ok(())
}

/// Wyłącznie spójność stołu. Przy zerowym kadłubie zachowujemy ogień
/// jednoczesny, usuwamy wiszące namierzenia i rozliczamy holowane obiekty.
fn finish(st: &mut GameState) -> Result<(), Problem> {
    if st.abilities.busy() && st.abilities.waiting().is_none() {
        return Err(Problem::Waiting);
    }
    let mut events = Vec::new();
    let mut ops = Vec::new();
    let carrying: Vec<_> = st
        .ships
        .iter()
        .filter(|&(&id, _)| st.mission.knows(id) || st.mission.towing(id).is_some())
        .map(|(&id, s)| (id, s.owner, s.pose, s.size))
        .collect();
    for id in rules::removable(st) {
        if st.reserve.passenger(id).is_some() || st.abilities.busy() {
            return Err(Problem::Waiting);
        }
        crate::reducer::remove_ship(st, id, false, &mut events, &mut ops);
        if st.activation.is_some_and(|a| a.ship == id) {
            st.activation = None;
        }
    }
    mission::settle(st, &carrying, &mut events, &mut ops);
    mission::update(st, &mut ops);
    rules::reserve::after(st);
    if let Some(a) = &st.attack
        && (st.unit_owner(a.attacker).is_none() || st.unit_owner(a.defender).is_none())
    {
        return Err(Problem::Attack);
    }
    Ok(())
}
