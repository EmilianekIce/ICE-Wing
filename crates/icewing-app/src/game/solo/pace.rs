//! Pause between public decisions, regardless of which cards the player
//! holds. The game clock and the normal session handshake remain independent.
use super::{Action, Decision, Opponent, Phase};
use crate::data_update::BotPace;
use icewing_core::GameState;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prompt {
    Manual,
    Timed(f32),
}

pub(super) struct Waiting {
    decision: Decision,
    elapsed: f32,
    prompt: Option<Prompt>,
    allowed: bool,
}

impl Waiting {
    pub(super) fn new(decision: Decision) -> Self {
        Self {
            decision,
            elapsed: 0.,
            prompt: None,
            allowed: false,
        }
    }

    fn automatic(&self, st: &GameState) -> bool {
        // A dial commitment does not close ability moments. The two
        // confirmations cannot advance a phase without the human's consent.
        matches!(self.decision, Decision::CommitDial(_, _) if st.phase == Phase::Planning)
            || matches!(
                self.decision,
                Decision::Play(Action::NextPhase | Action::SelectObstacles { .. })
            )
    }
}

impl Opponent {
    pub(super) fn new_position(&mut self, seq: u64) -> bool {
        if self.position == Some(seq) {
            return false;
        }
        self.position = Some(seq);
        self.waiting = None;
        self.task = None;
        self.retry = self.retry.filter(|&s| s == seq);
        true
    }

    pub fn prompt(&self, seq: u64) -> Option<Prompt> {
        if self.position != Some(seq) {
            return None;
        }
        self.waiting.as_ref()?.prompt
    }

    pub(in crate::game) fn allow_once(&mut self, seq: u64) {
        if self.prompt(seq).is_some()
            && let Some(w) = &mut self.waiting
        {
            w.allowed = true;
            w.prompt = None;
        }
    }

    // A denied card click leaves seq unchanged. Give the player another
    // full interval even if the click coincided with the last timer tick.
    pub(in crate::game) fn interrupted(&mut self) {
        if let Some(w) = &mut self.waiting {
            w.allowed = false;
            w.elapsed = 0.;
            w.prompt = None;
        }
    }

    // Re-evaluate the position. Repeated rejections on an unchanged board
    // must not cause an automatic retry loop.
    pub(in crate::game) fn rejected(&mut self) {
        self.retry = self.position.take();
        self.task = None;
        self.waiting = None;
    }

    pub(super) fn advance(
        &mut self,
        st: &GameState,
        pace: BotPace,
        practice: bool,
        blocked: bool,
        dt: f32,
    ) -> Option<Decision> {
        if self.position != Some(st.seq) {
            return None;
        }
        let w = self.waiting.as_mut()?;
        if practice {
            // The guided tutorial already controls its own pacing.
            let delay = if st.phase == Phase::Planning {
                0.06
            } else if st.attack.is_some() {
                0.30
            } else {
                0.46
            };
            w.elapsed += dt;
            if w.elapsed < delay {
                return None;
            }
        } else if self.retry.is_some() || !w.automatic(st) {
            if blocked {
                self.interrupted();
                return None;
            }
            if !w.allowed {
                if pace.manual || self.retry.is_some() {
                    w.prompt = Some(Prompt::Manual);
                    return None;
                }
                // Start after the reply is ready and the previous animation
                // has finished. Don't charge time spent on the preceding frame.
                if matches!(w.prompt, Some(Prompt::Timed(_))) {
                    w.elapsed += dt;
                } else {
                    w.elapsed = 0.;
                }
                let left = pace.seconds() - w.elapsed;
                if left > 0. {
                    w.prompt = Some(Prompt::Timed(left));
                    return None;
                }
            }
        }
        self.waiting.take().map(|w| w.decision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_ai::{Level, Pilot};
    use icewing_core::{
        PlayerId::{Guest, Host},
        apply,
        geometry::{Maneuver, Pose},
        rules,
        signal::CardSlot,
        state::Token,
    };

    fn manual() -> BotPace {
        BotPace {
            manual: true,
            ..BotPace::default()
        }
    }

    fn pending(st: &GameState, decision: Decision) -> Opponent {
        let mut ai = Opponent::new(Pilot::new(Level::Cadet, vec![]));
        assert!(ai.new_position(st.seq));
        ai.waiting = Some(Waiting::new(decision));
        ai
    }

    #[test]
    fn player_can_use_a_start_of_engagement_ability_before_the_first_enemy_step() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../icewing-data/tests/fixtures/pack");
        let data = icewing_data::PackData::load(&path).unwrap();
        let mut st = GameState::new(Default::default());
        for player in [Host, Guest] {
            let (_, resolved) = icewing_data::squad::import(
                r#"{"faction":"rebelalliance","pilots":[{"id":"aceone"}]}"#,
                &data,
                None,
            )
            .unwrap();
            let mut squad = resolved.squad;
            let card = &mut squad.ships[0];
            card.initiative = if player == Host { 1 } else { 6 };
            card.program = if player == Host {
                ron::from_str(
                    r#"(abilities: [(label: "Take focus", when: Phase(Engagement, Start),
                    steps: [Gain(This, Focus, N(1))])])"#,
                )
                .unwrap()
            } else {
                Default::default()
            };
            apply(&mut st, player, &Action::SpawnSquad { player, squad }).unwrap();
        }
        for (player, object, y) in [(Host, 1, -320_000), (Guest, 2, 320_000)] {
            apply(
                &mut st,
                player,
                &Action::SetPose {
                    object,
                    pose: Pose::new(0, y, 0),
                },
            )
            .unwrap();
        }
        apply(
            &mut st,
            Host,
            &Action::SetPhase {
                phase: Phase::Engagement,
                round: 1,
            },
        )
        .unwrap();
        let mut pilot = Pilot::new(Level::Cadet, vec![]);
        let pass = pilot.decide(&st, Guest).unwrap();
        assert_eq!(pass, Decision::Play(Action::Pass { ship: 2 }));
        let mut ai = pending(&st, pass.clone());
        let old = st.seq;
        assert!(ai.advance(&st, manual(), false, false, 120.).is_none());
        assert_eq!(ai.prompt(old), Some(Prompt::Manual));
        // Even a click queued in the same frame cannot authorize a reply
        // after the player changes the public position with a card.
        ai.allow_once(old);
        let card = Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Pilot,
            ability: 0,
        };
        rules::validate_live(&st, Host, &card).unwrap();
        apply(&mut st, Host, &card).unwrap();
        assert_eq!(st.ship(1).unwrap().token_count(Token::Focus), 1);
        assert!(ai.advance(&st, manual(), false, false, 120.).is_none());
        assert!(ai.new_position(st.seq));
        ai.allow_once(st.seq);
        ai.waiting = pilot.decide(&st, Guest).map(Waiting::new);
        assert!(ai.advance(&st, manual(), false, false, 120.).is_none());
        ai.allow_once(old);
        assert!(ai.advance(&st, manual(), false, false, 120.).is_none());
        ai.allow_once(st.seq);
        ai.allow_once(st.seq);
        assert_eq!(ai.advance(&st, manual(), false, false, 0.), Some(pass));
        assert!(ai.advance(&st, manual(), false, false, 0.).is_none());
    }

    #[test]
    fn timed_play_waits_for_motion_and_restarts_after_a_rejected_click() {
        let st = GameState::new(Default::default());
        let action = Decision::RevealDial(1);
        let mut ai = pending(&st, action.clone());
        let pace = BotPace {
            manual: false,
            delay_ms: 4500,
        };
        let tick = |ai: &mut Opponent, blocked, dt| ai.advance(&st, pace, false, blocked, dt);
        assert!(tick(&mut ai, true, 10.).is_none());
        assert!(ai.prompt(st.seq).is_none());
        assert!(tick(&mut ai, false, 1.).is_none());
        assert_eq!(ai.prompt(st.seq), Some(Prompt::Timed(4.5)));
        assert!(tick(&mut ai, false, 4.).is_none());
        ai.allow_once(st.seq);
        ai.interrupted();
        assert!(tick(&mut ai, false, 1.).is_none());
        assert!(tick(&mut ai, false, 4.).is_none());
        assert_eq!(tick(&mut ai, false, 0.5), Some(action.clone()));
        assert!(tick(&mut ai, false, 30.).is_none());
        ai.rejected();
        assert!(ai.new_position(st.seq));
        ai.waiting = Some(Waiting::new(action.clone()));
        assert!(tick(&mut ai, false, 30.).is_none());
        assert_eq!(ai.prompt(st.seq), Some(Prompt::Manual));
        ai.allow_once(st.seq);
        assert_eq!(tick(&mut ai, false, 0.), Some(action));
    }

    #[test]
    fn manual_steps_leave_hidden_planning_and_bilateral_readiness_alone() {
        let mut st = GameState::new(Default::default());
        st.phase = Phase::Planning;
        for action in [
            Decision::CommitDial(2, Maneuver::straight(1)),
            Decision::Play(Action::NextPhase),
        ] {
            let mut ai = pending(&st, action.clone());
            assert_eq!(ai.advance(&st, manual(), false, false, 0.), Some(action));
            assert!(ai.prompt(st.seq).is_none());
        }
        let mut ai = pending(&st, Decision::RevealDial(2));
        assert!(ai.advance(&st, manual(), false, false, 10.).is_none());
        assert_eq!(ai.prompt(st.seq), Some(Prompt::Manual));
        let mut tutor = pending(&st, Decision::RevealDial(2));
        assert_eq!(
            tutor.advance(&st, manual(), true, false, 1.),
            Some(Decision::RevealDial(2))
        );
    }
}
