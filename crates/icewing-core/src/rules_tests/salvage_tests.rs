//! Salvage Mission (XWA Scenarios, s. 5). Pozycje znaczników w mikrometrach.

use super::mission_tests::markers;
use super::*;
use crate::action::ShipAction;
use crate::geometry::{Bearing, RollOffset};
use crate::rules::{Point, mission::Scenario};
use crate::state::ActionKind;

const TOW: Action = Action::Tow { ship: 1, cache: 0 };
const RELEASE: Action = Action::Jettison { ship: 1 };

fn action(action: ShipAction) -> Action {
    Action::PerformAction {
        ship: 1,
        action,
        difficulty: Difficulty::White,
    }
}

fn drop_at(x: i32, y: i32) -> Action {
    Action::DropCache {
        center: Point { x, y },
    }
}

fn cache_at(g: &G, y: i32) -> u8 {
    g.s.mission
        .satellites()
        .iter()
        .position(|&p| p == Point { x: 0, y })
        .unwrap() as u8
}

// Pozostałe dwa statki kończą ruch przy znacznikach po swoich stronach,
// niezależnie od kolejności rozstawienia.
fn table(round: u16, x: i32, y: i32) -> G {
    let mut g = markers(Scenario::Salvage);
    g.squad_of(
        HOST,
        vec![
            ShipCard {
                shields: 2,
                ..card(1)
            },
            card(2),
        ],
    );
    g.squad(GUEST, &[3]);
    g.place(1, Pose::new(x, y, 0));
    g.place(2, Pose::new(0, -360_000, 0));
    g.place(3, Pose::new(60_000, 360_000, 180_000));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round,
        },
    );
    for ship in 1..=3 {
        g.dial(ship, Maneuver::straight(1));
    }
    g
}

fn carrier() -> G {
    let mut g = table(2, 0, -150_000);
    g.activate(1);
    g.ok(HOST, TOW);
    g
}

fn verify(g: &G) {
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let restored = SaveFile::from_bytes(&save.to_bytes())
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(restored, g.s);
    assert_eq!(state_hash(&restored), state_hash(&g.s));
}

fn finish_round(g: &mut G) {
    for phase in [Phase::Activation, Phase::Engagement] {
        assert_eq!(g.s.phase, phase);
        while let Some(&ship) = g.current().first() {
            g.ok(g.owner(ship), Action::Pass { ship });
        }
        g.next();
    }
    assert_eq!(g.s.phase, Phase::End);
}

#[test]
fn manual_report_does_not_expose_a_template_destination_when_a_carrier_dies() {
    use crate::manual::{self, ManualOp::*, ManualRow};
    let mut g = carrier();
    let before = g.s.clone();
    let start = before.ships[&1].pose;
    let movement = Maneuver::straight(1).into();
    let end = crate::geometry::final_pose(start, movement, before.ships[&1].size).unwrap();
    assert_ne!(start, end);
    let rows = vec![
        ManualRow {
            player: HOST,
            op: MoveByTemplate { ship: 1, movement },
        },
        ManualRow {
            player: GUEST,
            op: SetCounter {
                ship: 1,
                counter: Counter::Hull,
                value: 0,
            },
        },
    ];
    let visible = manual::report(&g.s, &rows).unwrap();
    assert!(visible.ship(1).is_none());
    assert_eq!(visible.mission.dropping().unwrap().2, start);
    g.ok(GUEST, Action::ManualBatch { rows });
    assert!(g.s.ship(1).is_none());
    assert_eq!(g.s.mission.dropping().unwrap().2, end);
    verify(&g);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.ships, before.ships);
    assert_eq!(g.s.mission, before.mission);
    verify(&g);
}

#[test]
fn xwa_salvage_tow_requires_own_action_step_and_round_two() {
    let mut g = table(1, 0, -150_000);
    g.activate(1);
    assert_eq!(g.rule(HOST, TOW), RuleError::CacheDenied);
    finish_round(&mut g);
    assert_eq!(g.s.player(HOST).score, 0);
    verify(&g);

    let mut g = table(2, 0, -150_000);
    assert_eq!(g.rule(HOST, TOW), RuleError::CacheDenied);
    g.activate(1);
    assert_eq!(g.rule(GUEST, TOW), RuleError::CacheDenied);
    assert_eq!(
        g.rule(HOST, Action::Tow { ship: 1, cache: 5 }),
        RuleError::CacheDenied
    );
    assert_eq!(
        g.rule(HOST, Action::Tow { ship: 1, cache: 1 }),
        RuleError::CacheDenied
    );
    assert_eq!(
        g.rule(HOST, Action::Transmit { ship: 1, cache: 0 }),
        RuleError::CacheDenied
    );
    assert_eq!(g.rule(HOST, RELEASE), RuleError::CannotJettison);
    assert!(rules::mission::can_attempt_action(&g.s, 1));
    assert!(g.s.mission.action_target(&g.s.ships[&1], 0));
    g.give(1, Token::Stress, 1);
    assert!(!rules::mission::can_attempt_action(&g.s, 1));
    assert_eq!(g.rule(HOST, TOW), RuleError::Stressed { ship: 1 });
    assert!(g.undo(HOST));
    g.give(1, Token::Ion, 1);
    assert!(!rules::mission::can_attempt_action(&g.s, 1));
    assert_eq!(g.rule(HOST, TOW), RuleError::Ionized { ship: 1 });
    assert!(g.undo(HOST));
    g.ok(HOST, action(ShipAction::Focus));
    assert_eq!(g.rule(HOST, TOW), RuleError::CacheDenied);
    verify(&g);
}

#[test]
fn xwa_salvage_failed_attempt_consumes_the_action_until_undone() {
    let mut g = table(2, 380_000, -80_000);
    g.activate(1);
    assert!(rules::mission::can_attempt_action(&g.s, 1));
    assert!(!(0..5).any(|i| g.s.mission.action_target(&g.s.ships[&1], i)));
    let before = g.s.clone();
    let events = g.ok(HOST, TOW);
    assert!(events.contains(&Event::CacheAction {
        ship: 1,
        cache: 0,
        transmitted: false,
        success: false
    }));
    assert_eq!(g.s.mission.towing(1), None);
    assert!(g.s.mission.on_table(0));
    assert!(g.s.ships[&1].actions.contains(&ActionKind::Tow));
    assert!(!rules::mission::can_attempt_action(&g.s, 1));
    assert_eq!(
        g.rule(HOST, action(ShipAction::Focus)),
        RuleError::ActionStepClosed { ship: 1 }
    );
    assert!(g.undo(HOST));
    assert_eq!(norm(&before), norm(&g.s));
    g.ok(HOST, action(ShipAction::Focus));
    verify(&g);
}

#[test]
fn xwa_salvage_removes_cloak_and_blocks_reposition_slam_and_cloaking() {
    let mut g = table(2, 0, -150_000);
    g.activate(1);
    g.give(1, Token::Cloak, 1);
    let before = g.s.clone();
    let events = g.ok(HOST, TOW);
    assert!(events.contains(&Event::CacheAction {
        ship: 1,
        cache: 0,
        transmitted: false,
        success: true
    }));
    assert_eq!(g.tok(1, Token::Cloak), 0);
    assert_eq!(g.s.mission.towing(1), Some(0));
    assert!(!g.s.mission.on_table(0));
    assert_eq!(g.rule(HOST, TOW), RuleError::CacheDenied);
    for action_move in [
        ActionMove::BarrelRoll {
            direction: Direction::Right,
            length: 1,
            offset: RollOffset::Center,
        },
        ActionMove::Boost {
            bearing: Bearing::Straight,
            speed: 1,
            direction: None,
        },
    ] {
        assert_eq!(
            g.rule(HOST, action(ShipAction::Reposition(action_move))),
            RuleError::Towing
        );
        assert_eq!(
            g.rule(
                HOST,
                Action::ExecuteActionMove {
                    ship: 1,
                    action_move
                }
            ),
            RuleError::Towing
        );
    }
    for attempt in [
        action(ShipAction::Slam(Maneuver::straight(1))),
        action(ShipAction::Cloak),
        Action::AddToken {
            ship: 1,
            token: Token::Cloak,
        },
    ] {
        assert_eq!(g.rule(HOST, attempt), RuleError::Towing);
    }
    assert!(g.undo(HOST));
    assert_eq!(norm(&before), norm(&g.s));
    assert_eq!(g.tok(1, Token::Cloak), 1);
    verify(&g);
}

#[test]
fn xwa_salvage_jettison_opponent_places_at_range_one_and_undo_respects_order() {
    let mut g = carrier();
    assert_eq!(g.rule(GUEST, RELEASE), RuleError::CannotJettison);
    let before = g.s.clone();
    let ev = g.ok(HOST, RELEASE);
    assert!(ev.contains(&Event::CacheJettisoned { ship: 1, cache: 0 }));
    assert_eq!(g.s.mission.towing(1), None);
    assert!(!g.s.mission.on_table(0));
    assert_eq!(
        g.s.mission.dropping(),
        Some((GUEST, 0, before.ships[&1].pose, BaseSize::Small))
    );
    assert_eq!(g.rule(HOST, Action::NextPhase), RuleError::PlaceCache);
    assert_eq!(
        g.rule(HOST, drop_at(100_000, -70_000)),
        RuleError::PlaceCache
    );
    for x in [0, 250_000, i32::MAX] {
        assert_eq!(g.rule(GUEST, drop_at(x, -70_000)), RuleError::PlaceCache);
    }
    verify(&g);
    let waiting = g.s.clone();
    let place = drop_at(100_000, -70_000);
    let ev = g.ok(GUEST, place.clone());
    assert!(ev.contains(&Event::CacheDropped {
        cache: 0,
        center: Point {
            x: 100_000,
            y: -70_000
        }
    }));
    assert!(g.s.mission.on_table(0));
    assert_eq!(g.s.mission.dropping(), None);
    assert_eq!(
        g.s.mission.satellites()[0],
        Point {
            x: 100_000,
            y: -70_000
        }
    );
    assert_eq!(g.rule(GUEST, place.clone()), RuleError::PlaceCache);
    assert!(g.undo(GUEST));
    assert_eq!(norm(&waiting), norm(&g.s));
    assert!(g.undo(HOST));
    assert_eq!(norm(&before), norm(&g.s));

    g.ok(HOST, RELEASE);
    g.ok(GUEST, place);
    let after = g.s.clone();
    assert!(!g.undo(HOST));
    assert_eq!(norm(&after), norm(&g.s));
    verify(&g);
}

#[test]
fn xwa_salvage_opponent_recovers_dropped_cache_at_its_new_location() {
    let mut g = table(2, 0, -20_000);
    g.activate(1);
    g.ok(HOST, TOW);
    g.ok(HOST, RELEASE);
    let center = Point { x: 0, y: 180_000 };
    g.ok(GUEST, Action::DropCache { center });
    g.ok(HOST, Action::Pass { ship: 2 });
    g.activate(3);
    // Pierwotne położenie (0,0) jest teraz poza zasięgiem gościa.
    let recover = Action::Tow { ship: 3, cache: 0 };
    g.ok(GUEST, recover.clone());
    assert_eq!(g.s.mission.towing(3), Some(0));
    assert!(!g.s.mission.on_table(0));
    assert!(g.undo(GUEST));
    assert_eq!(g.s.mission.satellites()[0], center);
    assert!(g.s.mission.on_table(0));
    g.ok(GUEST, recover);
    g.ok(GUEST, Action::Jettison { ship: 3 });
    assert_eq!(g.s.mission.dropping().unwrap().0, HOST);
    assert!(g.undo(GUEST));
    finish_round(&mut g);
    assert_eq!(PlayerId::ALL.map(|p| g.s.player(p).score), [0, 4]);
    verify(&g);
}

#[test]
fn xwa_salvage_critical_damage_even_to_shields_or_destruction_releases_once() {
    let mut g = carrier();
    let pose = g.s.ships[&1].pose;
    let damage = |hits, crits| RollSpec::Damage {
        ship: 1,
        hits,
        crits,
    };
    g.fair_roll(HOST, damage(1, 0));
    assert_eq!(g.cnt(1, Counter::Shields), 1);
    assert_eq!(g.s.mission.towing(1), Some(0));
    let before = g.s.clone();
    for (hits, crits, destroyed) in [(0, 1, false), (4, 0, true), (3, 1, true)] {
        let events = g.fair_roll(HOST, damage(hits, crits));
        assert_eq!(g.s.ship(1).is_none(), destroyed);
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, Event::CacheJettisoned { ship: 1, cache: 0 }))
                .count(),
            1
        );
        assert_eq!(
            g.s.mission.dropping(),
            Some((GUEST, 0, pose, BaseSize::Small))
        );
        assert!(!g.s.mission.on_table(0));
        verify(&g);
        assert!(g.undo(HOST));
        assert_eq!(g.s.ships, before.ships);
        assert_eq!(g.s.mission, before.mission);
        assert_eq!(g.s.mission.towing(1), Some(0));
    }
    verify(&g);
}

#[test]
fn xwa_salvage_flee_uses_last_position_before_maneuver() {
    let mut g = table(2, 0, 310_000);
    let cache = cache_at(&g, 280_000);
    g.activate(1);
    g.ok(HOST, Action::Tow { ship: 1, cache });
    finish_round(&mut g);
    assert_eq!(g.s.player(HOST).score, 4);
    g.next();
    for ship in 1..=3 {
        g.dial(ship, Maneuver::straight(1));
    }
    g.first_player(GUEST);
    g.next();
    g.next();
    g.reveal(1);
    let pose = Pose::new(0, 390_000, 0);
    assert_eq!(g.s.ships[&1].pose, pose);
    let before = g.s.clone();
    let events = g.maneuver(1, Maneuver::straight(1));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::ShipFled { ship: 1, .. }))
    );
    assert_eq!(
        g.s.mission.dropping(),
        Some((GUEST, cache, pose, BaseSize::Small))
    );
    assert!(g.s.ship(1).is_none());
    // Pozycja w zasięgu 1, lecz poza matą.
    assert_eq!(g.rule(GUEST, drop_at(0, 445_000)), RuleError::PlaceCache);
    g.ok(GUEST, drop_at(0, 290_000));
    assert!(g.s.mission.on_table(usize::from(cache)));
    assert_eq!(g.s.player(HOST).score, 4);
    verify(&g);
    for local in &mut g.sec {
        local.prune(&g.s);
    }
    assert!(g.undo(GUEST));
    assert!(g.undo(HOST));
    assert_eq!(norm(&before), norm(&g.s));
    assert_eq!(g.s.mission.towing(1), Some(cache));
    assert!(g.undo(HOST));
    g.reveal(1);
    verify(&g);
}

#[test]
fn xwa_salvage_scoring_counts_carriers_and_rewards_the_majority() {
    for (host_second, guest, expected) in [
        (false, false, [4, 0]),
        (false, true, [2, 2]),
        (true, true, [4, 2]),
    ] {
        let mut g = carrier();
        let bottom = cache_at(&g, -280_000);
        let top = cache_at(&g, 280_000);
        g.activate(2);
        assert_eq!(g.rule(HOST, RELEASE), RuleError::CannotJettison);
        if host_second {
            g.ok(
                HOST,
                Action::Tow {
                    ship: 2,
                    cache: bottom,
                },
            );
            assert_eq!(g.s.mission.towing(2), Some(bottom));
        }
        g.activate(3);
        if guest {
            g.ok(
                GUEST,
                Action::Tow {
                    ship: 3,
                    cache: top,
                },
            );
            assert_eq!(g.s.mission.towing(3), Some(top));
        }
        finish_round(&mut g);
        assert_eq!(PlayerId::ALL.map(|p| g.s.player(p).score), expected);
        assert_eq!(
            g.rule(HOST, Action::SetObjectives { points: 2 }),
            RuleError::InvalidObjectives
        );
        assert!(g.undo(HOST));
        assert_eq!(PlayerId::ALL.map(|p| g.s.player(p).score), [0, 0]);
        assert_eq!(g.s.mission.towing(1), Some(0));
        g.next();
        assert_eq!(PlayerId::ALL.map(|p| g.s.player(p).score), expected);
        verify(&g);
    }
}

#[test]
fn xwa_salvage_drop_precedes_a_wingmans_before_removal_window() {
    use crate::action::AbilityInput;
    let mut g = markers(Scenario::Salvage);
    let mut wingman = card(2);
    wingman.program = ron::from_str(
        r#"(abilities: [(
        label: "Wingman", when: Event(BeforeRemoval, Friendly((range: Some((0,3))))),
        steps: [Gain(This, Focus, N(1))])])"#,
    )
    .unwrap();
    g.squad_of(HOST, vec![card(1), wingman]);
    g.squad(GUEST, &[3]);
    g.place(1, Pose::new(0, -150_000, 0));
    g.place(2, Pose::new(100_000, -150_000, 0));
    g.place(3, Pose::new(60_000, 360_000, 180_000));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 2,
        },
    );
    for ship in 1..=3 {
        g.dial(ship, Maneuver::straight(1));
    }
    g.activate(1);
    g.ok(HOST, TOW);
    g.fair_roll(
        HOST,
        RollSpec::Damage {
            ship: 1,
            hits: 3,
            crits: 0,
        },
    );
    let decline = Action::AbilityInput {
        input: AbilityInput::Done,
    };
    let drop = drop_at(100_000, -70_000);
    assert_eq!(g.s.mission.dropping().unwrap().0, GUEST);
    assert_eq!(rules::tel::pending(&g.s), None);
    assert_eq!(g.rule(HOST, decline.clone()), RuleError::PlaceCache);
    let waiting = g.s.clone();
    g.ok(GUEST, drop.clone());
    assert_eq!(rules::tel::pending(&g.s), Some(1));
    verify(&g);
    assert!(g.undo(GUEST));
    assert_eq!(norm(&g.s), norm(&waiting));
    g.ok(GUEST, drop);
    g.ok(HOST, decline);
    assert!(g.s.ship(1).is_none());
    assert!(g.s.mission.on_table(0));
    verify(&g);
}
