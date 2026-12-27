use super::*;
use crate::action::ShipAction;
use crate::squad::{BarEntry, BarKind};
use crate::state::{ActionKind, DieColor};

fn setup(start: i32, friend: Option<i32>, enemy: i32, speed: u8) -> G {
    let mut g = G::new();
    let mut cards = vec![dial_card(|c| {
        c.initiative = 1;
        c.bar = Some(
            [BarKind::Slam, BarKind::Standard(ActionKind::Focus)]
                .map(|kind| BarEntry {
                    kind,
                    color: Difficulty::White,
                    linked: false,
                })
                .to_vec(),
        );
    })];
    if friend.is_some() {
        cards.push(card(3));
    }
    g.squad_of(HOST, cards);
    g.squad(GUEST, &[4]);
    g.place(1, Pose::new(0, start, 0));
    if let Some(y) = friend {
        g.place(2, Pose::new(0, y, 0));
    }
    g.place(
        if friend.is_some() { 3 } else { 2 },
        Pose::new(0, enemy, 180_000),
    );
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 2,
        },
    );
    g.dial(1, Maneuver::straight(speed));
    g.reveal(1);
    g
}

fn perform(action: ShipAction) -> Action {
    Action::PerformAction {
        ship: 1,
        action,
        difficulty: Difficulty::White,
    }
}

fn slam(speed: u8) -> Action {
    perform(ShipAction::Slam(Maneuver::straight(speed)))
}

fn verify(g: &G) {
    let restored = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(restored, g.s);
    assert_eq!(state_hash(&restored), state_hash(&g.s));
}

#[test]
fn xwa_slam_uses_executed_speed_and_dial_during_own_activation() {
    let mut g = setup(-200_000, None, 300_000, 2);
    assert_eq!(g.rule(HOST, slam(2)), RuleError::InvalidSlam { ship: 1 });
    g.maneuver(1, Maneuver::straight(1));
    assert_eq!(g.rule(HOST, slam(2)), RuleError::InvalidSlam { ship: 1 });
    g.err(
        HOST,
        perform(ShipAction::Slam(Maneuver::bank(Direction::Right, 1))),
    );
    let before = g.s.clone();
    g.ok(HOST, slam(1));
    assert_eq!(g.s.ships[&1].pose, Pose::new(0, -40_000, 0));
    assert_eq!(g.tok(1, Token::Disarm), 1);
    assert_eq!(g.rule(HOST, slam(1)), RuleError::ActionRepeated { ship: 1 });
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
    g.ok(GUEST, Action::Pass { ship: 2 });
    assert_eq!(g.rule(HOST, slam(1)), RuleError::InvalidSlam { ship: 1 });
    assert!(g.undo(GUEST));
    g.ok(HOST, slam(1));
    verify(&g);
}

#[test]
fn xwa_slam_beyond_edge_fails_but_maneuver_flees_and_undo_restores_locks() {
    let mut g = setup(310_000, None, -300_000, 1);
    g.activate(1);
    g.ok(HOST, slam(1));
    assert_eq!(g.s.ships[&1].pose.y, 390_000);
    assert_eq!(g.tok(1, Token::Disarm), 0);
    assert!(g.s.ships[&1].actions.contains(&ActionKind::Slam));
    assert_eq!(
        g.rule(HOST, perform(ShipAction::Focus)),
        RuleError::ActionStepClosed { ship: 1 }
    );
    assert!(g.undo(HOST));
    g.ok(
        HOST,
        perform(ShipAction::Reposition(ActionMove::Boost {
            bearing: crate::geometry::Bearing::Straight,
            speed: 1,
            direction: None,
        })),
    );
    assert_eq!(g.s.ships[&1].pose.y, 390_000);
    verify(&g);

    let mut g = setup(400_000, None, -300_000, 1);
    g.give(2, Token::Lock { target: 1 }, 1);
    let before = g.s.clone();
    let events = g.maneuver(1, Maneuver::straight(1));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::ShipFled { ship: 1, .. }))
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::ShipDestroyed { .. }))
    );
    assert!(g.s.ship(1).is_none());
    assert_eq!(g.s.player(GUEST).score, 50);
    assert_eq!(g.tok(2, Token::Lock { target: 1 }), 0);
    assert!(g.undo(HOST));
    assert_eq!(norm(&before), norm(&g.s));
    verify(&g);
}

#[test]
fn xwa_enemy_overlap_after_slam_allows_one_red_bar_action_until_new_rrg() {
    let mut g = setup(0, None, 160_000, 1);
    g.activate(1);
    g.ok(HOST, slam(1));
    assert_eq!(g.tok(1, Token::Disarm), 1);
    assert!(g.s.pending.is_empty());
    assert_eq!(
        g.rule(HOST, perform(ShipAction::Calculate)),
        RuleError::OverlapAction { ship: 1 }
    );
    assert_eq!(
        g.rule(HOST, perform(ShipAction::Evade)),
        RuleError::OverlapAction { ship: 1 }
    );
    g.ok(HOST, perform(ShipAction::Focus));
    assert_eq!(g.tok(1, Token::Focus), 1);
    assert_eq!(g.tok(1, Token::Stress), 1);
    g.ok(
        HOST,
        Action::RemoveToken {
            ship: 1,
            token: Token::Stress,
        },
    );
    assert_eq!(
        g.rule(HOST, perform(ShipAction::Evade)),
        RuleError::OverlapAction { ship: 1 }
    );
    assert!(g.undo(HOST));
    assert!(g.undo(HOST));
    assert!(g.undo(HOST));
    assert_eq!(g.tok(1, Token::Disarm), 0);
    verify(&g);
}

#[test]
fn xwa_original_overlap_not_the_last_ship_backed_over() {
    // Pozycja pełna 120 mm na własnym. W trakcie cofania stajemy przy wrogu na 65 mm.
    let mut g = setup(0, Some(120_000), 65_000, 2);
    let events = g.maneuver(1, Maneuver::straight(2));
    assert!(matches!(&events[0], Event::Moved { bumped, .. } if bumped == &[2]));
    assert!(g.s.ships[&1].pose.y <= 25_001);
    assert_eq!(g.s.pending.len(), 1);
    assert_eq!(
        g.rule(HOST, perform(ShipAction::Focus)),
        RuleError::OverlapAction { ship: 1 }
    );
    let spec = RollSpec::FriendlyOverlap { ship: 1 };
    g.err(
        GUEST,
        Action::RollCommit {
            commit: secret(0),
            spec: spec.clone(),
        },
    );
    let before = g.s.clone();
    let events = g.fair_roll(HOST, spec.clone());
    let Event::DiceRolled {
        color: DieColor::Red,
        faces,
        ..
    } = &events[0]
    else {
        panic!()
    };
    assert!(g.s.pending.is_empty());
    let damage = u16::from(matches!(faces[0], DieFace::Hit | DieFace::Crit));
    assert_eq!(g.cnt(1, Counter::Hull), 3 - damage);
    assert!(g.s.ships[&1].damage.iter().all(|d| !d.faceup));
    g.err(
        HOST,
        Action::RollCommit {
            commit: secret(0),
            spec,
        },
    );
    assert!(g.undo(HOST));
    assert_eq!(g.s.ships, before.ships);
    assert_eq!(g.s.pending, before.pending);
    assert!(g.undo(HOST));
    assert!(g.s.pending.is_empty());
    verify(&g);
}
