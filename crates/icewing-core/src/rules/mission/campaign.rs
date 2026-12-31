//! Campaign for solo and online play. Ship centers and all distances are in table coordinates.
//! Persistent objectives are derived from immutable rolls, including on Undo.

use super::{Effects, ResultOfGame, RuleError, Scenario, yavin};
use crate::action::ActionError;
use crate::geometry::{ObjectId, Pose};
use crate::rules::{self, tokens};
use crate::state::{
    DieColor, DieFace, Phase, RollId, RollOutcome, RollResult, Ship, Token, UndoOp,
};
use crate::{Event, GameState, PlayerId};
use serde::{Deserialize, Serialize};

pub const LAST_ROUND: u16 = 8;
pub const DICE: usize = 4;
pub const EXTRACTION_Y: i32 = -240_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Rescue,
    Port,
    Starboard,
    Bridge,
}

impl Target {
    pub const fn center(self) -> (i32, i32) {
        match self {
            Self::Rescue => (0, 100_000),
            Self::Port => (-185_000, 95_000),
            Self::Starboard => (185_000, 95_000),
            Self::Bridge => (0, 290_000),
        }
    }

    pub const fn radius(self) -> i32 {
        match self {
            Self::Bridge => 130_000,
            _ => 110_000,
        }
    }

    pub const fn required(self) -> u8 {
        match self {
            Self::Bridge => 3,
            _ => 2,
        }
    }

    fn contains(self, pose: Pose) -> bool {
        let (x, y) = self.center();
        let dx = i64::from(pose.x) - i64::from(x);
        let dy = i64::from(pose.y) - i64::from(y);
        let r = i64::from(self.radius());
        dx.abs() <= r && dy.abs() <= r && dx * dx + dy * dy <= r * r
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrikeError {
    OutsideRescue,
    Aboard,
    OutsideTarget,
    AlreadyDestroyed,
    Shielded,
    NoFocus,
}

impl std::fmt::Display for StrikeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::OutsideRescue => "The ship's center must be inside the rescue circle.",
            Self::Aboard => "The Chancellor is already aboard a friendly ship.",
            Self::OutsideTarget => "The ship's center must be inside a target circle.",
            Self::AlreadyDestroyed => "That shield generator has already been destroyed.",
            Self::Shielded => "Destroy both shield generators before striking the bridge.",
            Self::NoFocus => "The ship has no Focus token to spend.",
        })
    }
}

/// Only the latest successful rescue matters. A destroyed carrier releases
/// the objective immediately, including during simultaneous fire.
pub fn carrier(state: &GameState) -> Option<ObjectId> {
    if state.mission.scenario != Scenario::Coruscant {
        return None;
    }
    state
        .roll_results
        .values()
        .rev()
        .find_map(|r| match &r.outcome {
            RollOutcome::MissionStrike {
                ship,
                focus,
                target: Target::Rescue,
                faces,
            } if yavin::hits(faces, *focus) >= Target::Rescue.required() => Some(*ship),
            _ => None,
        })
        .filter(|&id| state.ship(id).is_some_and(|s| !rules::destroyed(s)))
}

pub fn destroyed(state: &GameState, target: Target) -> bool {
    state.mission.scenario == Scenario::Endor
        && target != Target::Rescue
        && state.roll_results.values().rev().any(|r| {
            matches!(&r.outcome, RollOutcome::MissionStrike { focus, target: t, faces, .. }
                if *t == target && yavin::hits(faces, *focus) >= target.required())
        })
}

pub(super) fn engaging_ship(state: &GameState, ship: ObjectId) -> Result<&Ship, RuleError> {
    if state.mission.finished() || state.round > LAST_ROUND {
        return Err(RuleError::GameOver);
    }
    if state.phase != Phase::Engagement || state.round == 0 {
        return Err(RuleError::WrongPhase);
    }
    if state.attack.is_some() {
        return Err(RuleError::AttackInProgress);
    }
    if state.abilities.busy() || !state.pending.is_empty() {
        return Err(RuleError::Pending { ship });
    }
    let s = state
        .ship(ship)
        .filter(|s| s.owner == PlayerId::Host && s.card.is_some())
        .ok_or(RuleError::NotYourTurn { ship })?;
    rules::queue_step(state, ship)?;
    if rules::disarmed(s) {
        return Err(RuleError::Disarmed { ship });
    }
    Ok(s)
}

pub fn check_strike(state: &GameState, ship: ObjectId, focus: bool) -> Result<Target, RuleError> {
    use RuleError::MissionStrike;
    use StrikeError::*;
    let s = engaging_ship(state, ship)?;
    let target = match state.mission.scenario {
        Scenario::Coruscant => {
            if rules::destroyed(s) {
                return Err(RuleError::ShipDestroyed { ship });
            }
            if carrier(state).is_some() {
                return Err(MissionStrike(Aboard));
            }
            if !Target::Rescue.contains(s.pose) {
                return Err(MissionStrike(OutsideRescue));
            }
            Target::Rescue
        }
        Scenario::Endor => {
            let target = [Target::Port, Target::Starboard, Target::Bridge]
                .into_iter()
                .find(|t| t.contains(s.pose))
                .ok_or(MissionStrike(OutsideTarget))?;
            if target == Target::Bridge {
                if !destroyed(state, Target::Port) || !destroyed(state, Target::Starboard) {
                    return Err(MissionStrike(Shielded));
                }
            } else if destroyed(state, target) {
                return Err(MissionStrike(AlreadyDestroyed));
            }
            target
        }
        _ => return Err(RuleError::WrongPhase),
    };
    if focus && s.token_count(Token::Focus) == 0 {
        return Err(MissionStrike(NoFocus));
    }
    Ok(target)
}

pub(crate) fn resolve(
    state: &mut GameState,
    roll: RollId,
    ship: ObjectId,
    focus: bool,
    faces: Vec<DieFace>,
    fx: &mut Effects,
) -> Result<Event, ActionError> {
    // Nothing may change between commit and reveal. Attach every effect,
    // including the end of the game, to the commit's single undo entry.
    let owner = PlayerId::Host;
    let seq = state
        .player(owner)
        .undo
        .last()
        .filter(|entry| matches!(entry.ops.first(), Some(UndoOp::Roll {roll: r, ..}) if *r == roll))
        .ok_or(ActionError::InvalidRollSpec)?
        .seq;
    let hits = yavin::hits(&faces, focus);
    let (outcome, won) = if state.mission.scenario == Scenario::Yavin {
        (
            RollOutcome::ProtonShot {
                ship,
                focus,
                faces: faces.clone(),
            },
            hits >= yavin::REQUIRED_HITS,
        )
    } else {
        let target = check_strike(state, ship, focus)?;
        (
            RollOutcome::MissionStrike {
                ship,
                focus,
                target,
                faces: faces.clone(),
            },
            target == Target::Bridge && hits >= target.required(),
        )
    };
    if focus {
        let s = state
            .ships
            .get_mut(&ship)
            .ok_or(ActionError::UnknownObject(ship))?;
        tokens::lose(s, ship, Token::Focus, fx);
        fx.events.push(Event::TokenSpent {
            ship,
            token: Token::Focus,
        });
    }
    fx.ops
        .extend(crate::reducer::set_round(state, ship, None, Some(true)));
    state
        .roll_results
        .insert(roll, RollResult { owner, outcome });
    if won {
        super::end_at(state, ResultOfGame::Won(owner), seq, fx);
    }
    Ok(Event::DiceRolled {
        roll,
        owner,
        color: DieColor::Red,
        faces,
    })
}

/// Reconstruct generator order in one pass when checking a snapshot.
#[derive(Default)]
pub(crate) struct History {
    port: bool,
    starboard: bool,
}

impl History {
    pub(crate) fn accept(&mut self, state: &GameState, id: RollId, shot: &RollResult) -> bool {
        let RollOutcome::MissionStrike {
            ship,
            focus,
            target,
            faces,
        } = &shot.outcome
        else {
            return false;
        };
        if shot.owner != PlayerId::Host
            || !(1..=LAST_ROUND).contains(&state.round)
            || state
                .mission
                .roster
                .get(ship)
                .is_none_or(|s| s.owner != PlayerId::Host)
        {
            return false;
        }
        let hit = yavin::hits(faces, *focus) >= target.required();
        match (state.mission.scenario, target) {
            (Scenario::Coruscant, Target::Rescue) => true,
            (Scenario::Endor, Target::Port) if !self.port => {
                self.port = hit;
                true
            }
            (Scenario::Endor, Target::Starboard) if !self.starboard => {
                self.starboard = hit;
                true
            }
            (Scenario::Endor, Target::Bridge) if self.port && self.starboard => {
                !hit || (state.mission.finished()
                    && state.phase == Phase::Engagement
                    && state
                        .roll_results
                        .last_key_value()
                        .is_some_and(|(&last, _)| id == last))
            }
            _ => false,
        }
    }
}

pub(super) fn result(state: &GameState) -> Option<ResultOfGame> {
    let won = match state.mission.scenario {
        Scenario::Yavin => {
            state.phase == Phase::Engagement
                && state.roll_results.last_key_value().is_some_and(|(_, r)| {
                    matches!(&r.outcome, RollOutcome::ProtonShot { focus, faces, .. }
                    if yavin::hits(faces, *focus) >= yavin::REQUIRED_HITS)
                })
        }
        Scenario::Endor => state.phase == Phase::Engagement && destroyed(state, Target::Bridge),
        Scenario::Coruscant => {
            state.phase == Phase::End
                && carrier(state).is_some_and(|id| state.ships[&id].pose.y <= EXTRACTION_Y)
        }
        _ => return None,
    };
    if won {
        return Some(ResultOfGame::Won(PlayerId::Host));
    }
    if state.phase == Phase::End
        && state.squads_ready()
        && (state.round >= LAST_ROUND || super::score(state, PlayerId::Host).remaining == 0)
    {
        return Some(ResultOfGame::Won(PlayerId::Guest));
    }
    None
}
