//! Miarki po potwierdzonych ruchach. Są lokalne dla gracza i nie odczytują
//! tarcz, skrzynki intencji ani roboczego stanu Manual.

use super::{BTreeMap, Event, Game, GameState, Move, MoveKind, ObjectId, Pose};
use icewing_core::geometry::{BaseSize, template_shape};
use icewing_core::manual::ManualOp;
use icewing_core::state::Phase;

#[derive(Default)]
pub(super) struct History {
    last: BTreeMap<ObjectId, (Pose, Move, BaseSize)>,
    showing: Option<ObjectId>,
    round: u16,
}

impl History {
    fn forget(&mut self, ship: ObjectId) {
        self.last.remove(&ship);
        if self.showing == Some(ship) {
            self.showing = None;
        }
    }

    fn record(&mut self, st: &GameState, ship: ObjectId, from: Pose, movement: Move) {
        self.forget(ship);
        if let Some(s) = st.ship(ship)
            && let Ok(Some(_)) = template_shape(from, movement, s.size)
        {
            self.last.insert(ship, (from, movement, s.size));
        }
    }

    pub(super) fn observe(&mut self, st: &GameState, events: &[Event]) {
        if self.round != st.round {
            self.last.clear();
            self.showing = None;
            self.round = st.round;
        }
        for event in events {
            match event {
                Event::Moved {
                    ship,
                    from,
                    to,
                    kind,
                    movement,
                    ..
                } => {
                    if *kind == MoveKind::Blocked || from == to {
                        self.forget(*ship);
                    } else {
                        self.record(st, *ship, *from, *movement);
                    }
                }
                Event::PoseSet { object: ship, .. }
                | Event::Docked { ship, .. }
                | Event::ShipDestroyed { ship, .. }
                | Event::ShipFled { ship, .. }
                | Event::Withdrew { ship }
                | Event::ReservePlaced { ship } => self.forget(*ship),
                Event::ManualApplied {
                    rows,
                    templates,
                    reversed: None,
                } => {
                    for row in rows {
                        if let ManualOp::MoveByTemplate { ship, .. }
                        | ManualOp::SetPose { ship, .. } = row.op
                        {
                            self.forget(ship);
                        }
                    }
                    for (&ship, &(from, movement)) in templates {
                        self.record(st, ship, from, movement);
                    }
                    self.last.retain(|&id, _| st.ship(id).is_some());
                    self.showing = self.showing.filter(|id| self.last.contains_key(id));
                }
                Event::Undone { applied: true, .. }
                | Event::ManualApplied {
                    reversed: Some(_), ..
                }
                | Event::RoundReset { .. }
                | Event::PhaseChanged {
                    phase: Phase::Setup | Phase::Planning,
                    ..
                }
                | Event::GameEnded { .. } => {
                    self.last.clear();
                    self.showing = None;
                }
                _ => {}
            }
        }
    }
}

impl Game {
    /// Brak przycisku dla statku bez potwierdzonego ruchu z szablonem.
    pub(crate) fn template_visible(&self, ship: ObjectId) -> Option<bool> {
        if self.observer.is_some()
            || self.joining()
            || self.session.as_ref().is_some_and(|s| s.manual().is_some())
        {
            return None;
        }
        self.templates
            .last
            .contains_key(&ship)
            .then_some(self.templates.showing == Some(ship))
    }

    pub fn show_template(&mut self, ship: Option<ObjectId>) {
        self.templates.showing = ship.filter(|&id| self.template_visible(id).is_some());
    }

    pub fn shown_template(&self) -> Option<(Pose, Move, BaseSize)> {
        let ship = self.templates.showing?;
        self.template_visible(ship)?;
        self.templates.last.get(&ship).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::geometry::{ActionMove, Direction, Maneuver, RollOffset, Slant};
    use icewing_core::manual::ManualRow;
    use icewing_core::state::{PlayerId, Token, state_hash};
    use icewing_core::{Action, reducer::apply};

    fn table() -> GameState {
        let mut st = GameState::new(Default::default());
        for (owner, x) in [(PlayerId::Host, -200_000), (PlayerId::Guest, 200_000)] {
            apply(
                &mut st,
                owner,
                &Action::SpawnTestShip {
                    owner,
                    size: BaseSize::Small,
                    pose: Pose::new(x, 0, 45_000),
                    name: "Test".into(),
                },
            )
            .unwrap();
        }
        st
    }

    #[test]
    fn decloak_and_echo_templates_are_local_and_only_visible_after_a_completed_move() {
        for action_move in [
            ActionMove::DecloakForward,
            ActionMove::Decloak {
                direction: Direction::Left,
                offset: RollOffset::Backward,
            },
            ActionMove::EchoDecloakForward {
                direction: Direction::Right,
            },
            ActionMove::EchoDecloak {
                direction: Direction::Left,
                slant: Slant::Forward,
                offset: RollOffset::Center,
            },
        ] {
            let mut game = Game::default();
            let mut st = table();
            let me = PlayerId::Guest;
            let ship = 2;
            let from = st.ships[&ship].pose;
            apply(
                &mut st,
                me,
                &Action::AddToken {
                    ship,
                    token: Token::Cloak,
                },
            )
            .unwrap();
            apply(
                &mut st,
                PlayerId::Host,
                &Action::SetPhase {
                    phase: Phase::System,
                    round: 1,
                },
            )
            .unwrap();
            game.show_template(Some(ship));
            assert_eq!(game.template_visible(ship), None);
            let events = apply(
                &mut st,
                me,
                &Action::ExecuteActionMove { ship, action_move },
            )
            .unwrap();
            assert!(events.contains(&Event::Decloaked { ship }));
            let hash = state_hash(&st);
            game.templates.observe(&st, &events);
            assert_eq!(game.shown_template(), None);
            assert_eq!(game.template_visible(ship), Some(false));
            game.show_template(Some(ship));
            assert_eq!(
                game.shown_template(),
                Some((from, action_move.into(), BaseSize::Small))
            );
            assert_eq!(game.template_visible(ship), Some(true));
            game.show_template(None);
            assert_eq!(game.shown_template(), None);
            assert_eq!(state_hash(&st), hash);
            let events = apply(&mut st, me, &Action::Undo).unwrap();
            game.templates.observe(&st, &events);
            assert_eq!(game.template_visible(ship), None);
        }
    }

    #[test]
    fn a_blocked_decloak_does_not_expose_a_template() {
        let mut game = Game::default();
        let st = table();
        let from = st.ships[&1].pose;
        game.templates.observe(
            &st,
            &[Event::Moved {
                ship: 1,
                from,
                to: from,
                kind: MoveKind::Blocked,
                movement: ActionMove::DecloakForward.into(),
                bumped: vec![2],
                crossed: vec![],
                touched: vec![],
                maneuver: None,
            }],
        );
        game.show_template(Some(1));
        assert_eq!(game.template_visible(1), None);
        assert_eq!(game.shown_template(), None);
    }

    #[test]
    fn history_keeps_only_the_last_template_per_ship_and_clears_on_reset() {
        let mut game = Game::default();
        let mut st = table();
        for ship in [1, 2, 1] {
            let from = st.ships[&ship].pose;
            let owner = st.ships[&ship].owner;
            let maneuver = Maneuver::straight(1);
            let events =
                apply(&mut st, owner, &Action::ExecuteManeuver { ship, maneuver }).unwrap();
            game.templates.observe(&st, &events);
            assert_eq!(game.template_visible(ship), Some(false));
            game.show_template(Some(ship));
            assert_eq!(
                game.shown_template(),
                Some((from, maneuver.into(), BaseSize::Small))
            );
        }
        assert_eq!(game.template_visible(2), Some(false));
        let events = apply(
            &mut st,
            PlayerId::Host,
            &Action::ExecuteActionMove {
                ship: 1,
                action_move: ActionMove::Adjust { forward: true },
            },
        )
        .unwrap();
        game.templates.observe(&st, &events);
        assert_eq!(game.shown_template(), None);
        assert_eq!(game.template_visible(1), None);
        game.show_template(Some(2));
        game.reset();
        assert_eq!(game.shown_template(), None);
        assert_eq!(game.template_visible(2), None);
    }

    #[test]
    fn manual_template_requires_commit_and_uses_the_start_of_the_final_move() {
        let mut game = Game::default();
        let mut st = table();
        let player = PlayerId::Host;
        let ship = 1;
        let start = Pose::new(0, 0, 90_000);
        let movement = Maneuver::bank(Direction::Left, 2).into();
        let rows = [
            ManualOp::MoveByTemplate {
                ship,
                movement: Maneuver::straight(1).into(),
            },
            ManualOp::SetPose { ship, pose: start },
            ManualOp::MoveByTemplate { ship, movement },
        ]
        .map(|op| ManualRow { player, op })
        .to_vec();
        let report = icewing_core::manual::report(&st, &rows).unwrap();
        assert_eq!(report.ships[&ship].pose, start);
        game.show_template(Some(ship));
        assert_eq!(game.shown_template(), None);
        let events = apply(&mut st, player, &Action::ManualBatch { rows }).unwrap();
        game.templates.observe(&st, &events);
        game.show_template(Some(ship));
        assert_eq!(
            game.shown_template(),
            Some((start, movement, BaseSize::Small))
        );
        let of_seq = st.seq;
        let events = apply(&mut st, player, &Action::ManualRevert { of_seq }).unwrap();
        game.templates.observe(&st, &events);
        assert_eq!(game.shown_template(), None);
        assert_eq!(game.template_visible(ship), None);
    }
}
