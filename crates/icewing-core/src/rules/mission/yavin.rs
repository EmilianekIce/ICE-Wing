//! ICE-Wing solo campaign. The trench is a fixed region in table coordinates.
//! A proton shot replaces an engagement. It is a mission roll, not a weapon
//! attack on a ship, so there is no defender or combat modifiers.

use super::{Effects, ResultOfGame, RuleError, Scenario};
use crate::action::ActionError;
use crate::geometry::{FULL_TURN, ObjectId, Pose};
use crate::rules::{self, tokens};
use crate::state::{DieColor, DieFace, Phase, RollId, RollOutcome, RollResult, Token, UndoOp};
use crate::{Event, GameState, PlayerId};
use serde::{Deserialize, Serialize};

pub const HALF_WIDTH: i32 = 85_000;
pub const PORT_Y: i32 = 385_000;
pub const MIN_Y: i32 = PORT_Y - 300_000;
pub const MAX_Y: i32 = PORT_Y - 50_000;
pub const FIRST_SHOT: u16 = 3;
pub const LAST_ROUND: u16 = 8;
pub const DICE: usize = 4;
pub const REQUIRED_HITS: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShotError {
    Approach,
    Outside,
    Heading,
    NoFocus,
}

impl std::fmt::Display for ShotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Approach => write!(f, "The exhaust port opens in round {FIRST_SHOT}."),
            Self::Outside => f.write_str("The ship's center must be in the trench firing zone."),
            Self::Heading => f.write_str("Face up the trench within 45° of the center line."),
            Self::NoFocus => f.write_str("This shot requires a Focus token."),
        }
    }
}

pub fn in_trench(pose: Pose) -> bool {
    (-HALF_WIDTH..=HALF_WIDTH).contains(&pose.x)
}

pub fn check_shot(state: &GameState, ship: ObjectId, focus: bool) -> Result<(), RuleError> {
    use RuleError::ProtonShot;
    if state.mission.finished() || state.round > LAST_ROUND {
        return Err(RuleError::GameOver);
    }
    if state.mission.scenario != Scenario::Yavin || state.phase != Phase::Engagement {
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
    if state.round < FIRST_SHOT {
        return Err(ProtonShot(ShotError::Approach));
    }
    if !in_trench(s.pose) || !(MIN_Y..=MAX_Y).contains(&s.pose.y) {
        return Err(ProtonShot(ShotError::Outside));
    }
    if s.pose.heading > 45_000 && s.pose.heading < FULL_TURN - 45_000 {
        return Err(ProtonShot(ShotError::Heading));
    }
    if focus && s.token_count(Token::Focus) == 0 {
        return Err(ProtonShot(ShotError::NoFocus));
    }
    Ok(())
}

pub fn hits(faces: &[DieFace], focus: bool) -> u8 {
    faces
        .iter()
        .filter(|&&f| matches!(f, DieFace::Hit | DieFace::Crit) || (focus && f == DieFace::Focus))
        .count() as u8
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
    state.roll_results.insert(
        roll,
        RollResult {
            owner,
            outcome: RollOutcome::ProtonShot {
                ship,
                focus,
                faces: faces.clone(),
            },
        },
    );
    if hits(&faces, focus) >= REQUIRED_HITS {
        super::end_at(state, ResultOfGame::Won(owner), seq, fx);
    }
    Ok(Event::DiceRolled {
        roll,
        owner,
        color: DieColor::Red,
        faces,
    })
}

/// Entering the End phase from round two. Imperial batteries cover the
/// northern half of the mat except for ships sheltered in the trench.
pub(super) fn batteries(state: &mut GameState, fx: &mut Effects) {
    for (&id, s) in &mut state.ships {
        if s.owner == PlayerId::Host && s.pose.y >= 0 && !in_trench(s.pose) && !rules::destroyed(s)
        {
            tokens::gain(s, id, Token::Stress, fx);
        }
    }
}

/// A victory is final at reveal, before another ship gets an engagement.
/// Only failed shots can have later rolls or appear outside Engagement.
pub(crate) fn valid_shot(state: &GameState, id: RollId, shot: &RollResult) -> bool {
    let RollOutcome::ProtonShot { ship, focus, faces } = &shot.outcome else {
        return false;
    };
    shot.owner == PlayerId::Host
        && state.mission.scenario == Scenario::Yavin
        && state.round >= FIRST_SHOT
        && state
            .mission
            .roster
            .get(ship)
            .is_some_and(|s| s.owner == PlayerId::Host)
        && (hits(faces, *focus) < REQUIRED_HITS
            || (state.mission.finished()
                && state.phase == Phase::Engagement
                && state
                    .roll_results
                    .last_key_value()
                    .is_some_and(|(&last, _)| id == last)))
}

pub(super) fn result(state: &GameState) -> Option<ResultOfGame> {
    if state.phase == Phase::Engagement
        && state.roll_results.last_key_value().is_some_and(|(_, r)| {
            matches!(&r.outcome, RollOutcome::ProtonShot { focus, faces, .. }
                if hits(faces, *focus) >= REQUIRED_HITS)
        })
    {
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
