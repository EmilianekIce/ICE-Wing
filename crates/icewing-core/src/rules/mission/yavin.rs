//! Campaign for solo and online play. The trench is a fixed region in table coordinates.
//! A proton shot replaces an engagement. It is a mission roll, not a weapon
//! attack on a ship, so there is no defender or combat modifiers.

pub use super::campaign::{DICE, LAST_ROUND};
use super::{Effects, RuleError, Scenario, campaign};
use crate::geometry::{FULL_TURN, ObjectId, Pose};
use crate::rules::{self, tokens};
use crate::state::{DieFace, Phase, RollId, RollOutcome, RollResult, Token};
use crate::{GameState, PlayerId};
use serde::{Deserialize, Serialize};

pub const HALF_WIDTH: i32 = 85_000;
pub const PORT_Y: i32 = 385_000;
pub const MIN_Y: i32 = PORT_Y - 300_000;
pub const MAX_Y: i32 = PORT_Y - 50_000;
pub const FIRST_SHOT: u16 = 3;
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
    if state.mission.scenario != Scenario::Yavin {
        return Err(RuleError::WrongPhase);
    }
    let s = campaign::engaging_ship(state, ship)?;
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
