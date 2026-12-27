//! Kolizje i rzuty rozliczane w przeplocie akcji obu graczy.

use super::*;
use crate::fair::RollStream;
use crate::rules::mission::{self, ResultOfGame, Scenario};
use crate::state::DieColor;

fn replay_check(g: &G) {
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let restored = SaveFile::from_bytes(&save.to_bytes())
        .unwrap()
        .checked_restore()
        .unwrap();
    assert_eq!(restored, g.s);
    assert_eq!(state_hash(&restored), state_hash(&g.s));
}

fn collisions() -> G {
    let mut g = G::new();
    g.squad(HOST, &[3, 5]);
    g.squad(GUEST, &[3, 5]);
    g.place(1, Pose::new(0, -100_000, 0));
    g.place(2, Pose::new(0, -20_000, 0));
    g.place(3, Pose::new(150_000, 100_000, 180_000));
    g.place(4, Pose::new(150_000, 20_000, 180_000));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 2,
        },
    );
    for ship in [1, 3] {
        g.dial(ship, Maneuver::straight(1));
    }
    g.activate(1);
    g.activate(3);
    assert_eq!(
        g.s.pending.iter().map(|p| p.ship).collect::<Vec<_>>(),
        [1, 3]
    );
    g
}

#[test]
fn undo_maneuver_removes_shifted_overlap_and_restores_dial() {
    let mut g = collisions();
    g.fair_roll(HOST, RollSpec::FriendlyOverlap { ship: 1 });
    assert!(g.undo(GUEST));
    assert!(g.s.pending.is_empty());
    assert_eq!(g.s.ships[&3].pose.y, 100_000);
    assert!(g.undo(GUEST)); // Odsłonięcie tarczy.
    g.sec[1].prune(&g.s);
    g.sec[1] = Secrets::from_bytes(&g.sec[1].to_bytes()).unwrap();
    g.activate(3);
    assert_eq!(g.s.pending.len(), 1);
    assert_eq!(g.s.pending[0].ship, 3);
    replay_check(&g);
}

#[test]
fn undo_roll_restores_overlap_after_earlier_item_was_resolved() {
    let mut g = collisions();
    let both = g.s.pending.clone();
    g.fair_roll(GUEST, RollSpec::FriendlyOverlap { ship: 3 });
    g.fair_roll(HOST, RollSpec::FriendlyOverlap { ship: 1 });
    assert!(g.s.pending.is_empty());
    assert!(g.undo(GUEST));
    assert_eq!(g.s.pending, both[1..]);
    assert!(g.undo(HOST));
    assert_eq!(g.s.pending, both);
    replay_check(&g);
}

#[test]
fn xwa_overlap_reports_one_regular_damage_even_on_critical_result() {
    for (face, shields) in [(DieFace::Hit, 0), (DieFace::Crit, 1), (DieFace::Blank, 0)] {
        let mut g = collisions();
        g.set(1, Counter::Shields, shields);
        let before = g.s.clone();
        let roll = g.s.next_roll;
        // Stałe ziarna testowe dla każdej rozpatrywanej ścianki.
        let a = secret(10);
        let b = (11..100)
            .map(secret)
            .find(|b| RollStream::for_roll(GAME, roll, &a, b).next_face(DieColor::Red) == face)
            .unwrap();
        let commit = g.sec[0].commit_roll(RollSpec::FriendlyOverlap { ship: 1 }, a);
        g.ok(HOST, commit);
        g.ok(GUEST, contribute(roll, b));
        let events = g.ok(HOST, Action::RollReveal { roll, seed_a: a });
        assert!(matches!(&events[0], Event::DiceRolled { faces, .. } if faces == &[face]));
        let mut damage = events
            .iter()
            .filter(|e| matches!(e, Event::DamageSuffered { .. }));
        if face != DieFace::Blank {
            assert!(matches!(damage.next(), Some(Event::DamageSuffered {
                roll: id, ship: 1, hits: 1, crits: 0, shields_lost, cards, replaced: 0,
            }) if *id == roll && *shields_lost == shields
                && cards.len() == usize::from(1 - shields) && cards.iter().all(|c| !c.faceup)));
        }
        assert!(damage.next().is_none());
        assert!(g.undo(HOST));
        assert_eq!(g.s.ships, before.ships);
        assert_eq!(g.s.pending, before.pending);
        replay_check(&g);
    }
}

#[test]
fn end_waits_for_damage_even_before_opponent_contributes() {
    let mut g = G::new();
    g.squad(HOST, &[3]);
    g.squad(GUEST, &[3]);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::End,
            round: 12,
        },
    );
    assert_eq!(mission::result(&g.s), Some(ResultOfGame::Draw));
    let roll = g.s.next_roll;
    let commit = g.sec[0].commit_roll(
        RollSpec::Damage {
            ship: 1,
            hits: 3,
            crits: 0,
        },
        secret(100),
    );
    g.ok(HOST, commit);
    assert_eq!(
        g.err(GUEST, Action::NextPhase),
        ActionError::RollPending(roll)
    );
    replay_check(&g);
    g.ok(GUEST, contribute(roll, secret(101)));
    assert_eq!(
        g.err(HOST, Action::NextPhase),
        ActionError::RollPending(roll)
    );
    g.ok(HOST, g.sec[0].reveal_roll(&g.s, roll).unwrap());
    g.next();
    assert!(g.s.mission.finished());
    assert_eq!(mission::result(&g.s), Some(ResultOfGame::Won(GUEST)));
    replay_check(&g);
}

#[test]
fn opponent_satellite_uses_setup_order_until_placement_is_undone() {
    for undo_placement in [false, true] {
        let mut g = G::new();
        g.ok(
            HOST,
            Action::SetScenario {
                scenario: Scenario::Scramble,
            },
        );
        // Ziarna i identyfikator rzutu są stałe. Rzuca przegrywający.
        let roller = G::new().first_player(HOST).opponent();
        let first = g.first_player(roller);
        assert_ne!(roller, first);
        let y = if first == HOST { 280_000 } else { -280_000 };
        g.ok(
            first,
            Action::PlaceSatellite {
                heading: 0,
                center: rules::Point { x: 0, y },
            },
        );
        if undo_placement {
            assert!(g.undo(first));
        }
        assert_eq!(g.undo(roller), undo_placement);
        assert_eq!(g.s.first_player, (!undo_placement).then_some(first));
        assert_eq!(g.s.roll_results.contains_key(&1), !undo_placement);
        assert_eq!(mission::placing(&g.s), (!undo_placement).then_some(roller));
        replay_check(&g);
    }
}

#[test]
fn undo_planning_cannot_move_a_new_first_player_to_setup() {
    // Nawet jeśli ponownie wygrała ta sama osoba, rzuty są niezależne.
    let mut winners = [false; 2];
    for seed in 1..=32 {
        let mut g = G::new();
        g.setup_obstacles("coreasteroid5", Pose::default());
        g.next();
        g.n = seed;
        let round = g.first_player(GUEST);
        winners[usize::from(round.index())] = true;

        let before = norm(&g.s);
        assert!(!g.undo(HOST));
        assert_eq!(norm(&g.s), before);
        replay_check(&g);
        if winners == [true, true] {
            break;
        }
    }
    assert_eq!(winners, [true, true]);
}

#[test]
fn undo_planning_after_undoing_the_roll_restores_setup_order() {
    let mut g = G::new();
    g.setup_obstacles("coreasteroid5", Pose::default());
    let mut setup = norm(&g.s);
    g.next();
    g.first_player(GUEST);
    assert!(g.undo(GUEST));
    assert!(g.s.first_player.is_none());
    assert!(g.undo(HOST));
    setup.next_roll = g.s.next_roll;
    assert_eq!(norm(&g.s), setup);
    replay_check(&g);
}

#[test]
fn undo_planning_respects_fresh_roll_and_manual_phase_change() {
    let mut g = G::new();
    g.next();
    g.first_player(GUEST);
    let before = norm(&g.s);
    assert!(!g.undo(HOST));
    assert_eq!(norm(&g.s), before);
    replay_check(&g);

    // Ręczne przejście w planowanie nie zeruje wcześniejszego wyniku.
    let mut g = G::new();
    g.first_player(GUEST);
    let setup = norm(&g.s);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Planning,
            round: 1,
        },
    );
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), setup);
    replay_check(&g);
}
