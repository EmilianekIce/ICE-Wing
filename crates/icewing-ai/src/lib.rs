//! A local opponent. Decisions are requests to a normal player session.
use icewing_core::{
    Action, GameState, PlayerId,
    ability::{Limit, Mode, ShipRef, Step, TokenSel, TokenType, When},
    geometry::{Maneuver, ObjectId},
    rules::{self, ability},
    squad::Difficulty,
    state::{Phase, RollSpec},
};

mod choices;
mod flight;
mod setup;
mod tactics;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Level {
    Cadet,
    #[default]
    Pilot,
    Ace,
    Expert,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Play(Action),
    Roll(RollSpec),
    CommitDial(ObjectId, Maneuver),
    RevealDial(ObjectId),
    CommitCondition(String),
    RevealCondition,
}

/// Remembers our plan and publicly observed maneuvers. Use a new
/// instance per player and game. No session, random source or opponent secrets
/// enter the search. Commitments and roll contributions are opaque to it.
#[derive(Clone, Debug)]
pub struct Pilot {
    level: Level,
    obstacles: Vec<String>,
    plan: Vec<(ObjectId, Maneuver)>,
    round: Option<u16>,
    style: flight::Style,
}

impl Pilot {
    pub fn new(level: Level, obstacles: Vec<String>) -> Self {
        let obstacles = if rules::obstacle::valid_selection(&obstacles) {
            obstacles
        } else {
            ["coreasteroid0", "coreasteroid1", "coreasteroid2"]
                .map(String::from)
                .to_vec()
        };
        Self {
            level,
            obstacles,
            plan: Vec::new(),
            round: None,
            style: flight::Style::default(),
        }
    }

    /// One decision at a time. None also covers waiting for the other player.
    /// The caller handles private list submission and bilateral phase readiness.
    pub fn decide(&mut self, st: &GameState, me: PlayerId) -> Option<Decision> {
        if !st.rolls.is_empty() || st.mission.finished() || !st.squads_ready() {
            return None;
        }
        let level = self.level;
        if level == Level::Expert {
            self.style.observe(st, me);
        }
        if let Some(d) = choices::required(st, me, level) {
            return Some(d);
        }
        if st.abilities.damage_review.is_some()
            || st.devices.choice.is_some()
            || st.mission.dropping().is_some()
            || st.mission.must_forget().is_some()
            || rules::tel::pending(st).is_some()
            || st.reserve.emergency().is_some()
            || rules::reserve::required(st).is_some()
            || !st.pending.is_empty()
        {
            return None;
        }
        if st.attack.is_some() {
            return if ability::blocks_attack(st).is_none() {
                tactics::combat(st, me, level)
            } else {
                None
            };
        }
        if st.abilities.busy() {
            return None;
        }
        if st.phase == Phase::Setup {
            return setup::setup(st, me, level, &self.obstacles);
        }
        if level != Level::Cadet
            && let Some(a) = opportunity(st, me)
        {
            return Some(Decision::Play(a));
        }
        if let Some(ship) = rules::action_required(st) {
            return (st.unit_owner(ship) == Some(me)).then(|| {
                tactics::activate_action(st, me, ship, level)
                    .unwrap_or(Decision::Play(Action::SkipAction { ship }))
            });
        }
        // A linked or coordinated action can remain available after the
        // mandatory action window has closed.
        if matches!(st.phase, Phase::Activation | Phase::System) {
            for (&ship, s) in &st.ships {
                if s.owner == me
                    && rules::action_window(st, ship)
                    && let Some(d) = tactics::activate_action(st, me, ship, level)
                {
                    return Some(d);
                }
            }
        }
        let ship = rules::live_queue(st)
            .into_iter()
            .find(|q| q.current && q.owner == me)?
            .ship;
        match st.phase {
            Phase::Planning => {
                if self.round != Some(st.round) || !self.plan.iter().any(|&(id, _)| id == ship) {
                    self.plan = self.style.plan(st, me, level);
                    self.round = Some(st.round);
                }
                let maneuver = self
                    .plan
                    .iter()
                    .find(|&&(id, _)| id == ship)
                    .map(|p| p.1)
                    .or_else(|| Some(st.ship(ship)?.card.as_ref()?.dial.first()?.maneuver))?;
                Some(Decision::CommitDial(ship, maneuver))
            }
            Phase::Activation => match st.dials.get(&ship)?.revealed {
                None => Some(Decision::RevealDial(ship)),
                Some(maneuver) => Some(Decision::Play(Action::ExecuteManeuver { ship, maneuver })),
            },
            Phase::Engagement => {
                tactics::engage(st, me, ship, level).or(Some(Decision::Play(Action::Pass { ship })))
            }
            _ => None,
        }
    }
}

/// Take free, beneficial May effects only when their printed window is open.
/// Don't invoke arbitrary card programs to see if a possible outcome is good.
fn opportunity(st: &GameState, me: PlayerId) -> Option<Action> {
    use ShipRef::This;
    for (&ship, s) in st.ships.iter().filter(|(_, s)| s.owner == me) {
        for card in ability::slots(s) {
            let Some(program) = ability::program(st, s, card) else {
                continue;
            };
            for (i, spec) in program.abilities.iter().enumerate() {
                if spec.mode != Mode::May
                    || spec.limit == Limit::Unlimited
                    || matches!(spec.when, When::Action(_))
                    || !spec.cost.is_empty()
                    || !spec.targets.is_empty()
                    || !matches!(
                        spec.steps.as_slice(),
                        [Step::Recover(This, _, _)
                            | Step::Gain(
                                This,
                                TokenType::Focus | TokenType::Calculate | TokenType::Evade,
                                _
                            )
                            | Step::GrantAction {
                                who: This,
                                color: None | Some(Difficulty::White),
                                gain_on_attempt: None,
                                ..
                            }
                            | Step::Remove(
                                This,
                                TokenSel::Kind(
                                    TokenType::Stress | TokenType::Strain | TokenType::Deplete
                                ),
                                _
                            )
                            | Step::BonusAttack { who: This, .. }]
                    )
                {
                    continue;
                }
                let action = Action::UseCardAbility {
                    ship,
                    card,
                    ability: i as u8,
                };
                if rules::validate_live(st, me, &action).is_ok()
                    && rules::check(st, me, &action).is_ok()
                {
                    return Some(action);
                }
            }
        }
    }
    None
}
