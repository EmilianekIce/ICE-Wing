use super::*;
use rules::mission::{self, ResultOfGame, Scenario};

#[test]
fn shared_mission_reroll_skips_current_and_manual_override_undo_restores_source() {
    let mut g = G::new();
    let commit = |n| Action::RollCommit {
        spec: RollSpec::Mission,
        commit: crate::fair::roll_commit(&secret(n)),
    };
    assert_eq!(g.rule(GUEST, commit(1)), RuleError::HostOnly);
    for draw in 1..=7 {
        let previous = g.s.mission.scenario;
        let roll = g.s.next_roll;
        let seed_a = secret(100 + draw);
        g.ok(HOST, commit(100 + draw));
        assert!(g.s.mission_rolling());
        g.err(
            HOST,
            Action::SetScenario {
                scenario: Scenario::Scramble,
            },
        );
        g.err(
            GUEST,
            Action::RollCommit {
                spec: RollSpec::FirstPlayer,
                commit: [1; 32],
            },
        );
        g.ok(GUEST, contribute(roll, secret(200 + draw)));
        let events = g.ok(HOST, Action::RollReveal { roll, seed_a });
        assert!(!g.s.mission_rolling());
        assert_ne!(g.s.mission.scenario, previous);
        assert!(mission::XWA_MISSIONS.contains(&g.s.mission.scenario));
        assert_eq!(g.s.mission_draw(), Some(draw as u32));
        assert!(
            matches!(events.as_slice(), [Event::MissionDrawn { scenario, .. }] if *scenario == g.s.mission.scenario)
        );
    }
    let drawn = g.s.mission.scenario;
    let other = mission::XWA_MISSIONS
        .into_iter()
        .find(|s| *s != drawn)
        .unwrap();
    g.ok(HOST, Action::SetScenario { scenario: other });
    assert_eq!(g.s.mission_draw(), None);
    assert!(g.undo(HOST));
    assert_eq!(g.s.mission.scenario, drawn);
    assert_eq!(g.s.mission_draw(), Some(7));
    g.first_player(GUEST);
    assert_eq!(g.rule(HOST, commit(990)), RuleError::FirstPlayerDecided);
    check_replay(&g);
}

fn satellite(x: i32, y: i32) -> Action {
    rotated(x, y, 0)
}

fn rotated(x: i32, y: i32, heading: i32) -> Action {
    Action::PlaceSatellite {
        center: rules::Point { x, y },
        heading,
    }
}

#[test]
fn setup_objective_rotation_is_checked_and_replayed_with_undo() {
    let mut g = G::new();
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::Scramble,
        },
    );
    let p = g.first_player(HOST);
    let place = |p, heading| Action::PlaceSatellite {
        center: rules::Point {
            x: 0,
            y: if p == HOST { 280_000 } else { -280_000 },
        },
        heading,
    };
    for angle in [-1, 360_000, i32::MAX] {
        assert_eq!(g.err(p, place(p, angle)), ActionError::PoseOutOfRange);
    }
    g.ok(p, place(p, 359_999));
    let q = p.opponent();
    g.ok(q, place(q, 45_000));
    assert!(!g.undo(p));
    assert_eq!(g.s.mission.heading(0), 0);
    assert_eq!(g.s.mission.heading(1), 359_999);
    assert_eq!(g.s.mission.heading(2), 45_000);
    assert!(g.undo(q));
    assert_eq!(g.s.mission.heading(2), 0);
    g.ok(q, place(q, 245_000));
    assert_eq!(g.s.mission.heading(2), 245_000);
    check_replay(&g);
}

pub(super) fn markers(scenario: Scenario) -> G {
    markers_with_heading(scenario, 0)
}

fn markers_with_heading(scenario: Scenario, heading: i32) -> G {
    let mut g = G::new();
    g.ok(HOST, Action::SetScenario { scenario });
    assert_eq!(
        g.rule(HOST, satellite(0, -280_000)),
        RuleError::FirstPlayerMissing
    );
    assert_eq!(g.rule(HOST, Action::NextPhase), RuleError::PlaceObjectives);
    let first = g.first_player(HOST);
    let five = matches!(scenario, Scenario::Assault | Scenario::Salvage);
    let side = if (first == HOST) == five { -1 } else { 1 };
    let one = rotated(0, side * 280_000, heading);
    assert_eq!(
        g.rule(first.opponent(), one.clone()),
        RuleError::SatelliteTurn
    );
    assert_eq!(
        g.rule(first, satellite(0, -side * 280_000)),
        RuleError::SatelliteEdge
    );
    assert_eq!(
        g.rule(first, satellite(0, side * 236_000)),
        RuleError::SatelliteRange
    );
    assert_eq!(
        g.rule(first, satellite(i32::MIN, i32::MAX)),
        RuleError::SatelliteEdge
    );
    g.ok(first, one.clone());
    assert!(g.undo(first));
    g.ok(first, one);
    g.ok(first.opponent(), satellite(0, -side * 280_000));
    if five {
        assert_eq!(
            g.rule(first, satellite(10_000, -side * 270_000)),
            RuleError::SatelliteRange
        );
        g.ok(first, satellite(-250_000, -side * 130_000));
        g.ok(first.opponent(), satellite(250_000, side * 130_000));
    }
    assert!(g.s.mission.ready());
    assert_eq!(mission::placing(&g.s), None);
    assert_eq!(g.rule(first, satellite(0, 0)), RuleError::WrongPhase);
    g
}

#[test]
fn setup_objective_rotation_changes_all_three_range_checks() {
    let mut g = G::new();
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::Scramble,
        },
    );
    let first = g.first_player(HOST);
    let side = if first == HOST { 1 } else { -1 };
    // Przy rogu skierowanym do środka odległość spada poniżej R3.
    assert_eq!(
        g.rule(first, rotated(0, side * 239_000, 45_000)),
        RuleError::SatelliteRange
    );
    g.ok(first, satellite(0, side * 239_000));
    assert!(g.undo(first));
    // Narożnik skraca również odległość od krawędzi przeciwnika.
    assert_eq!(
        g.rule(first, satellite(250_000, side * 39_199)),
        RuleError::SatelliteEdge
    );
    g.ok(first, rotated(250_000, side * 39_199, 45_000));
    assert!(g.undo(first));
    // Obrót wcześniej położonego celu zmienia odstęp między dwoma bocznymi.
    g.ok(first, rotated(250_000, side * 120_000, 45_000));
    let second = satellite(250_000, -side * 120_000);
    assert_eq!(
        g.rule(first.opponent(), second.clone()),
        RuleError::SatelliteRange
    );
    assert!(g.undo(first));
    g.ok(first, satellite(250_000, side * 120_000));
    g.ok(first.opponent(), second);
    check_replay(&g);
}

#[test]
fn rotated_corner_controls_assault_and_all_three_scenario_actions() {
    for scenario in [
        Scenario::Assault,
        Scenario::Scramble,
        Scenario::AncientKnowledge,
        Scenario::Salvage,
    ] {
        for (heading, reached) in [(0, false), (45_000, true)] {
            let mut g = markers_with_heading(scenario, heading);
            g.squad(HOST, &[1]);
            g.squad(GUEST, &[2]);
            let y = g.s.mission.satellites()[1].y;
            g.place(1, Pose::new(141_000, y - 80_000, 0));
            g.place(2, Pose::new(-400_000, 400_000, 0));
            g.ok(
                HOST,
                Action::SetPhase {
                    phase: Phase::Activation,
                    round: 2,
                },
            );
            g.dial(1, Maneuver::straight(1));
            g.activate(1);
            assert_eq!(
                mission::satellite_distance(&g.s.ships[&1], g.s.mission.objective_pose(1).unwrap()),
                if reached { 97_595 } else { 103_000 }
            );
            match scenario {
                Scenario::Assault => {
                    g.ok(GUEST, Action::Pass { ship: 2 });
                    g.next();
                    end(&mut g);
                    assert_eq!(g.s.player(HOST).score, if reached { 4 } else { 0 });
                }
                Scenario::Scramble => {
                    g.ok(
                        HOST,
                        Action::Scramble {
                            ship: 1,
                            satellite: 1,
                        },
                    );
                    assert_eq!(g.s.mission.control(1), reached.then_some(HOST));
                }
                Scenario::AncientKnowledge => {
                    g.ok(HOST, Action::Transmit { ship: 1, cache: 1 });
                    assert_eq!(g.s.mission.knows(1), reached);
                }
                Scenario::Salvage => {
                    g.ok(HOST, Action::Tow { ship: 1, cache: 1 });
                    assert_eq!(g.s.mission.towing(1), reached.then_some(1));
                    assert_eq!(g.s.mission.objective_pose(1).is_none(), reached);
                    if reached {
                        g.ok(HOST, Action::Jettison { ship: 1 });
                        let drop = |x| Action::DropCache {
                            center: rules::Point { x, y },
                        };
                        assert_eq!(g.rule(GUEST, drop(284_406)), RuleError::PlaceCache);
                        g.ok(GUEST, drop(284_405));
                        assert_eq!(
                            g.s.mission.objective_pose(1),
                            Some(Pose::new(284_405, y, heading))
                        );
                    }
                }
                _ => unreachable!(),
            }
            check_replay(&g);
        }
    }
}

#[test]
fn rotated_salvage_drop_must_keep_every_corner_inside_the_mat() {
    let mut g = markers_with_heading(Scenario::Salvage, 45_000);
    g.squad(HOST, &[1]);
    g.squad(GUEST, &[2]);
    let side = g.s.mission.satellites()[1].y.signum();
    g.place(1, Pose::new(0, side * 320_000 - 80_000, 0));
    g.place(2, Pose::new(-400_000, 400_000, 0));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 2,
        },
    );
    g.dial(1, Maneuver::straight(1));
    g.activate(1);
    g.ok(HOST, Action::Tow { ship: 1, cache: 1 });
    g.ok(HOST, Action::Jettison { ship: 1 });
    let drop = |y| Action::DropCache {
        center: rules::Point { x: 0, y: side * y },
    };
    // Po obrocie skrajny narożnik sięga (18 + 15,1) / √2 ≈ 23,405234 mm.
    assert_eq!(g.rule(GUEST, drop(433_795)), RuleError::PlaceCache);
    g.ok(GUEST, drop(433_794));
    assert!(g.undo(GUEST));
    assert!(g.s.mission.objective_pose(1).is_none());
    g.ok(GUEST, drop(433_794));
    check_replay(&g);
}

#[test]
fn xwa_knowledge_spends_charge_and_requires_a_choice_only_for_four_points() {
    let mut g = markers(Scenario::AncientKnowledge);
    g.squad(HOST, &[1, 2]);
    g.squad(GUEST, &[3]);
    let y = g.s.mission.satellites()[1].y;
    g.place(1, Pose::new(0, -150_000, 0));
    g.place(2, Pose::new(0, y - 80_000, 0));
    g.place(3, Pose::new(0, 150_000, 180_000));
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
    let transmit = |ship, cache| Action::Transmit { ship, cache };
    assert_eq!(g.rule(HOST, transmit(1, 0)), RuleError::CacheDenied);
    g.activate(1);
    g.err(GUEST, transmit(1, 0));
    g.err(HOST, transmit(1, 255));
    g.err(HOST, transmit(1, 1));
    g.ok(HOST, transmit(1, 0));
    assert!(g.s.mission.knows(1));
    assert!(!g.s.mission.charged(0));
    assert!(g.undo(HOST));
    assert!(g.s.mission.charged(0));
    g.ok(HOST, transmit(1, 0));
    g.activate(2);
    g.ok(HOST, transmit(2, 1));
    assert!(g.s.mission.knows(2));
    g.activate(3);
    // Znacznik centralny bez ładunku. Nieudana próba nie przyznaje wiedzy.
    assert!(mission::can_attempt_action(&g.s, 3));
    assert!(!(0..3).any(|i| g.s.mission.action_target(&g.s.ships[&3], i)));
    let ev = g.ok(GUEST, transmit(3, 0));
    assert!(matches!(
        ev.as_slice(),
        [Event::CacheAction { success: false, .. }]
    ));
    assert!(!g.s.mission.knows(3));
    assert!(!mission::can_attempt_action(&g.s, 3));
    g.next();
    end(&mut g);
    assert_eq!(g.s.player(HOST).score, 4);
    assert!((0..3).all(|i| g.s.mission.charged(i)));
    assert_eq!(g.s.mission.must_forget(), Some(HOST));
    let forget = |ship| Action::ForgetKnowledge { ship };
    assert_eq!(g.rule(GUEST, Action::NextPhase), RuleError::ChooseKnowledge);
    g.err(GUEST, forget(1));
    g.err(HOST, forget(3));
    check_replay(&g);
    g.ok(HOST, forget(1));
    assert!(!g.s.mission.knows(1));
    assert!(g.undo(HOST));
    assert!(g.s.mission.knows(1));
    assert!(g.undo(HOST));
    assert!(!g.s.mission.charged(0));
    assert_eq!(g.s.player(HOST).score, 0);
    g.next();
    g.ok(HOST, forget(2));
    g.next();
    assert!(g.s.mission.knows(1));
    assert!(!g.s.mission.knows(2));
    g.set(1, Counter::Hull, 0);
    assert!(!g.s.mission.knows(1));
    assert!(g.undo(HOST));
    assert!(g.s.mission.knows(1));
    check_replay(&g);
}

#[test]
fn xwa_threshold_needs_a_lead_even_with_both_players_at_fifty() {
    let mut g = G::new();
    for p in PlayerId::ALL {
        g.squad_of(
            p,
            vec![
                ShipCard {
                    points: 46,
                    ..card(1)
                },
                ShipCard {
                    points: 4,
                    ..card(2)
                },
            ],
        );
    }
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 3,
        },
    );
    for id in [1, 3] {
        g.set(id, Counter::Hull, 0);
    }
    end(&mut g);
    g.ok(HOST, Action::SetObjectives { points: 4 });
    assert_eq!(mission::result(&g.s), Some(ResultOfGame::Won(HOST)));
    g.set(2, Counter::Hull, 1);
    g.ok(GUEST, Action::SetObjectives { points: 2 });
    assert_eq!(g.s.player(HOST).score, 50);
    assert_eq!(g.s.player(GUEST).score, 50);
    assert_eq!(mission::result(&g.s), None);
    g.next();
    assert_eq!(g.s.round, 4);
    check_replay(&g);
}

#[test]
fn xwa_assault_counts_medium_and_large_twice_and_ties_control_nothing() {
    for (size, expected) in [
        (BaseSize::Small, 2),
        (BaseSize::Medium, 4),
        (BaseSize::Large, 4),
    ] {
        let mut g = markers(Scenario::Assault);
        g.squad_of(HOST, vec![ShipCard { size, ..card(2) }, card(3)]);
        g.squad(GUEST, &[4, 5]);
        g.place(1, Pose::new(-75_000, 0, 0));
        g.place(2, Pose::new(0, -280_000, 0));
        g.place(3, Pose::new(75_000, 0, 0));
        g.place(4, Pose::new(0, 280_000, 0));
        g.ok(
            HOST,
            Action::SetPhase {
                phase: Phase::Engagement,
                round: 2,
            },
        );
        end(&mut g);
        assert_eq!(g.s.player(HOST).score, expected);
        assert_eq!(g.s.player(GUEST).score, 2);
        assert!(g.undo(HOST));
        assert_eq!(g.s.player(GUEST).score, 0);
        g.next();
        assert_eq!(g.s.player(HOST).score, expected);
        check_replay(&g);
    }
}

fn scramble_game(round: u16, x: i32) -> G {
    let mut g = markers(Scenario::Scramble);
    g.squad(HOST, &[1]);
    g.squad(GUEST, &[3]);
    g.place(1, Pose::new(x, -150_000, 0));
    g.place(2, Pose::new(0, 150_000, 180_000));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round,
        },
    );
    for ship in [1, 2] {
        g.dial(ship, Maneuver::straight(1));
    }
    g.activate(1);
    g
}

#[test]
fn scenario_declaration_hides_range_until_the_ship_attempts_its_action() {
    let first = scramble_game(1, 0);
    assert!(!mission::can_attempt_action(&first.s, 1));
    for (x, expected) in [(0, vec![0]), (350_000, vec![])] {
        let mut g = scramble_game(2, x);
        assert!(mission::can_attempt_action(&g.s, 1));
        assert!(!mission::can_attempt_action(&g.s, 2));
        let targets = (0..3)
            .filter(|&i| g.s.mission.action_target(&g.s.ships[&1], i))
            .collect::<Vec<_>>();
        assert_eq!(targets, expected);
        g.ok(
            HOST,
            Action::Scramble {
                ship: 1,
                satellite: 0,
            },
        );
        assert!(!mission::can_attempt_action(&g.s, 1));
        assert!(g.undo(HOST));
        assert!(mission::can_attempt_action(&g.s, 1));
        check_replay(&g);
    }
}

#[test]
fn xwa_action_granted_after_a_maneuver_does_not_consume_the_scenario_step() {
    let mut g = markers(Scenario::Scramble);
    let mut ship = card(1);
    ship.program = ron::from_str(
        r#"(abilities:[(
        label:"Additional focus", mode:Must, when:Event(ManeuverExecuted,This),
        steps:[GrantAction(who:This,filter:Kinds([Focus]))])])"#,
    )
    .unwrap();
    g.squad_of(HOST, vec![ship]);
    g.squad(GUEST, &[3]);
    g.place(1, Pose::new(0, -150_000, 0));
    g.place(2, Pose::new(0, 350_000, 180_000));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 2,
        },
    );
    g.dial(1, Maneuver::straight(1));
    g.activate(1);
    assert!(g.s.abilities.busy());
    let claim = Action::Scramble {
        ship: 1,
        satellite: 0,
    };
    assert_eq!(g.rule(HOST, claim.clone()), RuleError::ScrambleDenied);
    let boost = Action::ExecuteActionMove {
        ship: 1,
        action_move: ActionMove::Boost {
            bearing: crate::geometry::Bearing::Straight,
            speed: 1,
            direction: None,
        },
    };
    assert_eq!(
        g.rule(HOST, boost.clone()),
        RuleError::NotGranted { ship: 1 }
    );
    g.ok(
        HOST,
        Action::PerformAction {
            ship: 1,
            action: crate::action::ShipAction::Focus,
            difficulty: Difficulty::White,
        },
    );
    assert!(!g.s.abilities.busy());
    g.ok(HOST, claim);
    assert_eq!(g.rule(HOST, boost), RuleError::ActionStepClosed { ship: 1 });
    assert_eq!(g.s.mission.control(0), Some(HOST));
    check_replay(&g);
}

#[test]
fn xwa_scramble_takeover_and_undo_control_before_scoring() {
    let claim = |ship| Action::Scramble { ship, satellite: 0 };
    let mut g = scramble_game(1, 0);
    assert_eq!(g.rule(HOST, claim(1)), RuleError::ScrambleDenied);
    let mut g = scramble_game(2, 0);
    assert_eq!(g.rule(GUEST, claim(1)), RuleError::ScrambleDenied);
    assert_eq!(
        g.rule(
            HOST,
            Action::Scramble {
                ship: 1,
                satellite: 1
            }
        ),
        RuleError::ScrambleDenied
    );
    g.ok(HOST, claim(1));
    assert_eq!(g.s.mission.control(0), Some(HOST));
    g.err(HOST, claim(1));
    g.activate(2);
    g.ok(GUEST, claim(2));
    assert_eq!(g.s.mission.control(0), Some(GUEST));
    assert!(g.undo(GUEST));
    assert_eq!(g.s.mission.control(0), Some(HOST));
    g.ok(GUEST, claim(2));
    g.next();
    end(&mut g);
    assert_eq!(g.s.player(HOST).score, 0);
    assert_eq!(g.s.player(GUEST).score, 4);
    g.next();
    assert_eq!(g.s.mission.control(0), Some(GUEST));
    check_replay(&g);
}

#[test]
fn xwa_scramble_failure_spends_action_without_capture_or_action_event() {
    let mut g = scramble_game(2, 350_000);
    let focus = Action::PerformAction {
        ship: 1,
        action: crate::action::ShipAction::Focus,
        difficulty: Difficulty::White,
    };
    let events = g.ok(
        HOST,
        Action::Scramble {
            ship: 1,
            satellite: 0,
        },
    );
    assert!(matches!(
        events.as_slice(),
        [Event::ScrambleFailed { ship: 1 }]
    ));
    assert_eq!(g.s.mission.control(0), None);
    assert_eq!(
        g.rule(HOST, focus.clone()),
        RuleError::ActionStepClosed { ship: 1 }
    );
    assert!(g.undo(HOST));
    g.ok(HOST, focus);
    check_replay(&g);
}

fn match_50(round: u16, chance: bool) -> G {
    let mut g = G::new();
    if chance {
        g.ok(
            HOST,
            Action::SetScenario {
                scenario: Scenario::ChanceEngagement,
            },
        );
    }
    for p in PlayerId::ALL {
        let mut squad = squad(&[6, 5, 4]);
        for (ship, value) in squad.ships.iter_mut().zip([11, 17, 20]) {
            ship.points = value;
            ship.shields = 2;
        }
        squad.points = 48;
        g.ok(p, Action::SpawnSquad { player: p, squad });
    }
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round,
        },
    );
    g
}

fn end(g: &mut G) {
    while let Some(&id) = g.current().first() {
        g.ok(g.owner(id), Action::Pass { ship: id });
    }
    g.next();
    assert_eq!(g.s.phase, Phase::End);
}

fn check_replay(g: &G) {
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let restored = SaveFile::from_bytes(&save.to_bytes())
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(restored, g.s);
    assert_eq!(state_hash(&restored), state_hash(&g.s));
}

#[test]
fn xwa_half_once_across_repairs_removal_and_undo() {
    let mut g = match_50(2, false);
    assert_eq!(g.s.player(GUEST).score, 0);
    g.set(1, Counter::Shields, 0);
    assert_eq!(g.s.player(GUEST).score, 0); // 3 z 5
    g.set(1, Counter::Hull, 2);
    assert_eq!(g.s.player(GUEST).score, 5);
    g.set(4, Counter::Hull, 0);
    assert_eq!(g.s.player(HOST).score, 11);
    assert!(g.undo(HOST));
    assert_eq!(g.s.player(GUEST).score, 0);
    assert_eq!(g.s.player(HOST).score, 11);
    g.set(1, Counter::Hull, 2);
    g.set(1, Counter::Shields, 2);
    assert_eq!(g.s.player(GUEST).score, 5);
    g.set(1, Counter::Shields, 0);
    assert_eq!(g.s.player(GUEST).score, 5);
    g.set(1, Counter::Hull, 0);
    assert_eq!(g.s.player(GUEST).score, 11);
    assert_eq!(mission::score(&g.s, GUEST).half, 0);
    assert!(g.undo(HOST));
    assert_eq!(g.s.player(GUEST).score, 5);
    let mut bad = g.s.clone();
    bad.players[1].score += 1;
    assert!(bad.validate().is_err());
    check_replay(&g);
}

#[test]
fn xwa_round_score_splits_an_odd_cost_across_rounds_and_rewinds_end() {
    let mut g = match_50(2, false);
    let name = g.s.ship(1).unwrap().name.clone();
    g.set(1, Counter::Shields, 0);
    g.set(1, Counter::Hull, 2);
    assert_eq!(g.s.player(GUEST).score, 5);
    assert!(g.s.mission.round_score(2, GUEST).is_none());
    end(&mut g);

    let check_half = |g: &G, objectives| {
        let score = g.s.mission.round_score(2, GUEST).unwrap();
        assert_eq!(score.earned, 5 + objectives);
        assert_eq!(score.objectives, objectives);
        assert_eq!(score.deficit, 0);
        assert_eq!(score.ships.len(), 1);
        let half = &score.ships[0];
        assert_eq!((half.ship, half.points, half.full), (1, 5, false));
        assert_eq!(half.name, name);
    };
    check_half(&g, 0);
    g.ok(GUEST, Action::SetObjectives { points: 4 });
    check_half(&g, 4);
    assert_eq!(g.s.mission.round_score(2, HOST).unwrap().earned, 0);
    assert!(g.s.mission.round_score(3, GUEST).is_none());
    g.next();
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 3));
    check_half(&g, 4);
    for ship in g.current() {
        g.dial(ship, Maneuver::straight(2));
    }
    g.first_player(HOST);
    g.next();
    g.next();
    while let Some(&id) = g.current().first() {
        g.activate(id);
    }
    g.next();
    g.set(1, Counter::Hull, 0);
    assert_eq!(g.s.player(GUEST).score, 15);
    assert!(g.s.mission.round_score(3, GUEST).is_none());
    end(&mut g);

    // Po pięciu punktach w poprzedniej rundzie za zniszczenie zostaje sześć.
    let check_full = |g: &G, objectives| {
        check_half(g, 4);
        let score = g.s.mission.round_score(3, GUEST).unwrap();
        assert_eq!(score.earned, 6 + objectives);
        assert_eq!(score.objectives, objectives);
        assert_eq!(score.deficit, 0);
        assert_eq!(score.ships.len(), 1);
        let full = &score.ships[0];
        assert_eq!((full.ship, full.points, full.full), (1, 6, true));
        assert_eq!(full.name, name);
        assert_eq!(i32::from(g.s.player(GUEST).score), 9 + score.earned);
    };
    check_full(&g, 0);
    g.ok(GUEST, Action::SetObjectives { points: 2 });
    check_full(&g, 2);
    assert!(g.undo(GUEST));
    check_full(&g, 0);
    g.ok(GUEST, Action::SetObjectives { points: 4 });
    check_full(&g, 4);
    assert!(g.undo(HOST)); // wejście do End wraz z wpisem gościa o celach
    assert_eq!(g.s.phase, Phase::Engagement);
    for player in PlayerId::ALL {
        assert!(g.s.mission.round_score(3, player).is_none());
    }
    check_half(&g, 4);
    assert_eq!(g.s.player(GUEST).score, 15);
    check_replay(&g);
    g.next();
    check_full(&g, 0);
    g.ok(GUEST, Action::SetObjectives { points: 2 });
    g.next();
    check_full(&g, 2);
    assert!(g.s.mission.round_score(4, GUEST).is_none());
    check_replay(&g);
}

#[test]
fn xwa_deficit_only_on_elimination_and_game_over_is_reversible() {
    let mut g = match_50(3, false);
    for ship in [1, 2] {
        g.set(ship, Counter::Hull, 0);
    }
    assert_eq!(g.s.player(GUEST).score, 28);
    g.set(3, Counter::Hull, 0);
    assert_eq!(g.s.player(GUEST).score, 50);
    assert_eq!(mission::score(&g.s, GUEST).deficit, 2);
    assert!(!g.s.mission.finished());
    assert!(g.undo(HOST));
    assert_eq!(g.s.player(GUEST).score, 28);
    g.set(3, Counter::Hull, 0);
    end(&mut g);
    g.ok(GUEST, Action::SetObjectives { points: 2 });
    let score = g.s.mission.round_score(3, GUEST).unwrap();
    assert_eq!((score.earned, score.objectives, score.deficit), (52, 2, 2));
    assert_eq!(score.ships.iter().map(|s| s.points).sum::<i32>(), 48);
    assert!(score.ships.iter().all(|s| s.full));
    assert!(matches!(
        g.ok(HOST, Action::NextPhase).as_slice(),
        [Event::GameEnded {
            winner: Some(GUEST),
            scores: [0, 52]
        }]
    ));
    assert!(g.s.mission.finished());
    assert_eq!(g.rule(GUEST, Action::Undo), RuleError::GameOver);
    assert_eq!(g.rule(HOST, Action::NextPhase), RuleError::GameOver);
    assert_eq!(
        g.rule(
            GUEST,
            Action::AddToken {
                ship: 4,
                token: Token::Focus
            }
        ),
        RuleError::GameOver
    );
    g.ok(GUEST, Action::Chat { text: "gg".into() });
    assert!(g.undo(HOST));
    assert!(!g.s.mission.finished());
    assert!(g.undo(GUEST));
    assert_eq!(g.s.player(GUEST).score, 50);
    g.next();
    check_replay(&g);
}

#[test]
fn xwa_manual_scores_belong_to_player_and_round() {
    let mut g = match_50(2, false);
    let award = |points| Action::SetObjectives { points };
    assert_eq!(g.rule(HOST, award(2)), RuleError::WrongPhase);
    end(&mut g);
    assert_eq!(g.rule(HOST, award(3)), RuleError::InvalidObjectives);
    g.ok(GUEST, award(4));
    assert_eq!(g.rule(HOST, award(4)), RuleError::InvalidObjectives);
    g.ok(HOST, award(2));
    g.ok(GUEST, award(2));
    assert_eq!(g.s.player(GUEST).score, 2);
    assert!(g.undo(GUEST));
    assert_eq!(g.s.player(GUEST).score, 4);
    assert!(g.undo(HOST));
    assert!(g.undo(HOST)); // wejście do End, w tym cudzy wpis o celach
    assert_eq!(g.s.player(GUEST).score, 0);
    g.next();
    assert!(!g.undo(GUEST)); // stary wpis z poprzedniego wejścia do End
    g.ok(GUEST, award(4));
    g.next();
    assert!(!g.undo(GUEST)); // po rozpoczęciu następnej rundy
    assert_eq!(g.s.player(GUEST).score, 4);
    check_replay(&g);
}

#[test]
fn xwa_chance_scores_from_edge_only_once_after_first_round() {
    let mut g = G::new();
    let choose = Action::SetScenario {
        scenario: Scenario::ChanceEngagement,
    };
    assert_eq!(g.rule(GUEST, choose.clone()), RuleError::HostOnly);
    g.ok(HOST, choose.clone());
    assert!(g.undo(HOST));
    assert_eq!(g.s.mission.scenario, Scenario::Manual);
    for (round, y, expected) in [(1, 200_000, 0), (2, 238_000, 2), (2, 238_001, 4)] {
        let mut g = G::new();
        g.ok(HOST, choose.clone());
        for p in [HOST, GUEST] {
            g.squad(p, &[4]);
        }
        // Obrócony statek mierzy od narożnika do prowadnicy oddalonej w bok o 12 mm.
        // 20√2 + 18 + √(200² − 12²) ≈ 245,924 mm.
        for (object, pose) in [(1, Pose::new(0, -245_924, 45_000)), (2, Pose::new(0, y, 0))] {
            g.ok(g.owner(object), Action::SetPose { object, pose });
        }
        g.ok(
            HOST,
            Action::SetPhase {
                phase: Phase::Engagement,
                round,
            },
        );
        assert_eq!(g.rule(HOST, choose.clone()), RuleError::WrongPhase);
        end(&mut g);
        assert_eq!(g.s.player(HOST).score, expected);
        assert_eq!(g.s.player(GUEST).score, if expected == 2 { 2 } else { 0 });
        g.err(GUEST, Action::SetObjectives { points: 4 });
        assert!(g.undo(HOST));
        assert_eq!(g.s.player(HOST).score, 0);
        g.next();
        assert_eq!(g.s.player(HOST).score, expected);
        check_replay(&g);
    }
}

#[test]
fn xwa_chance_counts_presence_only_and_scores_zero_if_both_outside() {
    for (near, expected) in [(true, 2), (false, 0)] {
        let mut g = G::new();
        g.ok(
            HOST,
            Action::SetScenario {
                scenario: Scenario::ChanceEngagement,
            },
        );
        g.squad(HOST, &[4, 4]);
        g.squad(GUEST, &[3]);
        let y = if near { 130_000 } else { 300_000 };
        for (ship, pose) in [
            (1, Pose::new(-70_000, -y, 0)),
            (2, Pose::new(70_000, -y, 0)),
            (3, Pose::new(0, y, 180_000)),
        ] {
            g.place(ship, pose);
        }
        g.ok(
            HOST,
            Action::SetPhase {
                phase: Phase::Engagement,
                round: 2,
            },
        );
        end(&mut g);
        for p in PlayerId::ALL {
            assert_eq!(g.s.mission.objectives(2, p), expected);
            assert_eq!(mission::score(&g.s, p).objectives, u16::from(expected));
            let score = g.s.mission.round_score(2, p).unwrap();
            assert_eq!(score.objectives, i32::from(expected));
            assert_eq!(score.earned, score.objectives);
            assert!(score.ships.is_empty());
        }
        check_replay(&g);
    }
}

#[test]
fn xwa_last_round_and_simultaneous_destruction() {
    let mut g = match_50(12, false);
    end(&mut g);
    assert_eq!(mission::result(&g.s), Some(ResultOfGame::Draw));
    g.ok(HOST, Action::SetObjectives { points: 4 });
    g.next();
    assert!(g.s.mission.finished());
    assert_eq!(g.s.round, 12);
    assert_eq!(mission::result(&g.s), Some(ResultOfGame::Won(HOST)));
    check_replay(&g);
    let mut g = match_50(1, false);
    for ship in 1..=6 {
        g.set(ship, Counter::Hull, 0);
    }
    end(&mut g);
    assert_eq!(
        g.rule(HOST, Action::SetObjectives { points: 4 }),
        RuleError::WrongPhase
    );
    g.next();
    assert_eq!(mission::result(&g.s), Some(ResultOfGame::Draw));
    check_replay(&g);
}
