//! Rozstawienie, odległości od obrysu, cofanie na przemian i podatność na namierzenie.
use super::*;
use crate::action::ShipAction;
use crate::geometry::obstacle::lookup;
use rules::{mission::Scenario, obstacle};

fn selection(keys: &[&str]) -> Action {
    Action::SelectObstacles {
        xws: keys.iter().map(|k| k.to_string()).collect(),
    }
}

fn place(id: ObjectId, x: i32, y: i32) -> Action {
    Action::PlaceObstacle {
        id,
        pose: Pose::new(x * 1000, y * 1000, 0),
    }
}

impl G {
    pub(super) fn setup_obstacles(&mut self, xws: &str, pose: Pose) -> ObjectId {
        let mut keys = vec![xws];
        for k in ["coreasteroid1", "coreasteroid2", "coreasteroid3"] {
            if k != xws && keys.len() < 3 {
                keys.push(k);
            }
        }
        self.ok(HOST, selection(&keys));
        self.ok(
            GUEST,
            selection(&["coreasteroid0", "coreasteroid1", "coreasteroid2"]),
        );
        if self.s.first_player.is_none() {
            self.first_player(HOST);
        }
        let id = self.s.obstacles.tokens[0].id;
        for action in [
            Action::PlaceObstacle { id, pose },
            place(id + 1, -200, -190),
            place(id + 2, 200, -190),
            place(id + 3, -200, 190),
            place(id + 4, 200, 190),
            place(id + 5, 200, 0),
        ] {
            self.ok(obstacle::placing(&self.s).unwrap(), action);
        }
        assert!(self.s.obstacles.ready());
        id
    }
}

fn verify(g: &G) {
    let split = g.log.len() / 2;
    let snapshot = replay(GameState::new(GAME), &g.log[..split]).unwrap();
    let save = SaveFile::new(snapshot, g.log[split..].to_vec());
    let restored = SaveFile::from_bytes(&save.to_bytes())
        .unwrap()
        .checked_restore()
        .unwrap();
    assert_eq!(state_hash(&restored), state_hash(&g.s));
    assert_eq!(restored, g.s);
}

#[test]
fn objective_notch_accepts_an_asteroid_tip_but_the_guide_blocks_it() {
    let mut g = G::new();
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    for who in PlayerId::ALL {
        g.ok(
            who,
            selection(&["coreasteroid0", "coreasteroid1", "coreasteroid2"]),
        );
    }
    let p = g.first_player(HOST);
    // Najniższy punkt Core6 to (+8,463, −20,068) mm. Na wysokości 17,5 mm
    // wchodzi we wcięcie, lecz po przesunięciu w bok nachodzi na prowadnicę.
    let place_tip = |x, y| Action::PlaceObstacle {
        id: 10001,
        pose: Pose::new(x - 8_463, y + 20_068, 0),
    };
    assert_eq!(
        g.rule(p, place_tip(13_000, 17_500)),
        RuleError::ObstacleOverlap
    );
    g.ok(p, place_tip(13_000, 18_000));
    assert!(g.undo(p));
    g.ok(p, place_tip(0, 17_500));
    verify(&g);
}

#[test]
fn live_setup_requires_mission_two_squads_and_six_tokens_before_deployment() {
    let mut g = G::new();
    let choose = Action::SetScenario {
        scenario: Scenario::ChanceEngagement,
    };
    let roll = Action::RollCommit {
        spec: RollSpec::FirstPlayer,
        commit: [1; 32],
    };
    let set = selection(&["coreasteroid0", "coreasteroid1", "gascloud5"]);
    let check = |g: &G, who, act: &Action, expected: RuleError| {
        let before = state_hash(&g.s);
        assert_eq!(
            rules::validate_live(&g.s, who, act),
            Err(ActionError::Rule(expected))
        );
        assert_eq!(state_hash(&g.s), before);
    };
    check(&g, HOST, &choose, RuleError::SquadsRequired);
    check(&g, HOST, &roll, RuleError::SquadsRequired);
    check(&g, HOST, &Action::NextPhase, RuleError::SquadsRequired);
    check(&g, GUEST, &set, RuleError::SquadsRequired);
    g.squad(HOST, &[1]);
    check(&g, HOST, &choose, RuleError::SquadsRequired);
    check(&g, HOST, &roll, RuleError::SquadsRequired);
    g.squad(GUEST, &[2]);
    check(&g, HOST, &roll, RuleError::ChooseMission);
    check(&g, HOST, &Action::NextPhase, RuleError::ChooseMission);
    check(&g, HOST, &Action::Undo, RuleError::SquadsRevealed);
    let draw = Action::RollCommit {
        spec: RollSpec::Mission,
        commit: [1; 32],
    };
    for action in [&choose, &draw] {
        check(&g, HOST, action, RuleError::ObstacleSelection);
    }
    g.ok(HOST, set.clone());
    check(&g, HOST, &set, RuleError::ObstacleTurn);
    check(&g, HOST, &Action::Undo, RuleError::ObstacleTurn);
    for action in [&choose, &draw] {
        check(&g, HOST, action, RuleError::ObstacleSelection);
    }
    g.ok(GUEST, set.clone());
    for action in [&choose, &draw] {
        assert_eq!(rules::validate_live(&g.s, HOST, action), Ok(()));
    }
    g.ok(HOST, choose.clone());
    assert!(g.undo(HOST));
    assert_eq!(g.s.mission.scenario, Scenario::Manual);
    g.ok(HOST, choose);
    assert_eq!(rules::validate_live(&g.s, HOST, &roll), Ok(()));
    let first = g.first_player(HOST);
    check(&g, GUEST, &Action::Undo, RuleError::FirstPlayerDecided);
    check(&g, GUEST, &set, RuleError::FirstPlayerDecided);
    check(&g, HOST, &Action::NextPhase, RuleError::PlaceObstacles);
    let ship = Action::SetPose {
        object: 1,
        pose: Pose::new(0, -400_000, 0),
    };
    check(&g, HOST, &ship, RuleError::PlaceObstacles);
    for (i, (x, y)) in [
        (-190, -180),
        (0, -180),
        (190, -180),
        (-190, 180),
        (0, 180),
        (190, 180),
    ]
    .into_iter()
    .enumerate()
    {
        let actor = if i % 2 == 0 { first } else { first.opponent() };
        let action = place(10001 + i as u32, x, y);
        assert_eq!(rules::validate_live(&g.s, actor, &action), Ok(()));
        g.ok(actor, action);
        if i > 0 {
            check(&g, actor.opponent(), &Action::Undo, RuleError::ObstacleTurn);
        }
    }
    assert_eq!(rules::validate_live(&g.s, HOST, &ship), Ok(()));
    g.ok(HOST, ship);
    assert_eq!(
        g.rule(first.opponent(), place(10006, 200, 190)),
        RuleError::ObstacleTurn
    );
    g.ok(
        GUEST,
        Action::SetPose {
            object: 2,
            pose: Pose::new(0, 400_000, 180_000),
        },
    );
    g.next();
    verify(&g);
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    assert_eq!(save.checked_live_restore().unwrap(), g.s);
}

#[test]
fn manual_round_three_continues_in_live_and_restores_from_the_complete_log() {
    use crate::manual::{self, ManualOp, ManualOp::*, ManualRow};
    let mut g = G::new();
    for (p, init) in [(HOST, 1), (GUEST, 2)] {
        g.squad(p, &[init]);
        g.ok(
            p,
            selection(&["coreasteroid0", "coreasteroid1", "gascloud5"]),
        );
    }
    let edit = |ops: Vec<ManualOp>| Action::ManualBatch {
        rows: ops
            .into_iter()
            .map(|op| ManualRow { op, player: HOST })
            .collect(),
    };
    g.err(HOST, edit(vec![SetFirstPlayer { player: HOST }]));
    g.err(HOST, edit(vec![AdvancePhase]));
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    g.first_player(HOST);
    for (i, (x, y)) in [
        (-190, -180),
        (0, -180),
        (190, -180),
        (-190, 180),
        (0, 180),
        (190, 180),
    ]
    .into_iter()
    .enumerate()
    {
        g.ok(
            obstacle::placing(&g.s).unwrap(),
            place(10001 + i as u32, x, y),
        );
    }
    g.face_off(400);
    g.err(
        HOST,
        edit(vec![
            AdvancePhase,
            SetFirstPlayer {
                player: g.s.first_player.unwrap(),
            },
        ]),
    );
    let mut ops = vec![AdvancePhase; 13]; // Setup → Activation 3
    ops.extend([
        SetFirstPlayer { player: HOST },
        SetActivated {
            ship: 1,
            value: true,
        },
        SetActivated {
            ship: 2,
            value: true,
        },
        ChangeToken {
            ship: 2,
            token: Token::Stress,
            delta: 1,
        },
    ]);
    g.ok(HOST, edit(ops));
    assert_eq!((g.s.phase, g.s.round), (Phase::Activation, 3));
    g.err(
        GUEST,
        edit(vec![SetActivated {
            ship: 2,
            value: false,
        }]),
    );
    let rows = vec![
        ManualRow {
            player: HOST,
            op: ChangeToken {
                ship: 1,
                token: Token::Focus,
                delta: 1,
            },
        },
        ManualRow {
            player: HOST,
            op: MoveByTemplate {
                ship: 1,
                movement: Maneuver::straight(1).into(),
            },
        },
        ManualRow {
            player: GUEST,
            op: ChangeToken {
                ship: 2,
                token: Token::Stress,
                delta: -1,
            },
        },
        ManualRow {
            player: GUEST,
            op: AdvancePhase,
        },
    ];
    let preview = manual::report(&g.s, &rows).unwrap();
    assert_eq!(preview.ships[&1].pose.y, -400_000);
    g.ok(GUEST, Action::ManualBatch { rows: rows.clone() });
    assert_eq!((g.s.phase, g.s.round), (Phase::Engagement, 3));
    assert_eq!(g.s.ships[&1].pose.y, -320_000);
    assert_eq!(g.s.ships[&1].token_count(Token::Focus), 1);
    assert_eq!(g.s.ships[&2].token_count(Token::Stress), 0);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    g.ok(HOST, Action::ManualBatch { rows });
    g.ok(GUEST, Action::Pass { ship: 2 });
    g.ok(HOST, Action::Pass { ship: 1 });
    g.next();
    assert_eq!(g.s.ships[&1].token_count(Token::Focus), 0);
    g.next();
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 4));
    let bytes = SaveFile::new(GameState::new(GAME), g.log.clone()).to_bytes();
    let saved = SaveFile::from_bytes(&bytes)
        .unwrap()
        .checked_live_restore()
        .unwrap();
    assert_eq!(saved, g.s);
}

#[test]
fn live_legacy_setup_restores_early_mission_and_squad_change() {
    let data_hash = [7u8; 32];
    let migrate = |g: &G| {
        // Układ pól pliku 25 przed dodaniem pauzy i granicy starych reguł.
        let bytes =
            postcard::to_allocvec(&(25u16, data_hash, GameState::new(GAME), &g.log, 1234u32))
                .unwrap();
        assert_eq!(SaveFile::peek_data_hash(&bytes).unwrap(), data_hash);
        let save = SaveFile::from_bytes(&bytes).unwrap();
        assert_eq!(save.format, crate::SAVE_FORMAT);
        assert_eq!(save.elapsed_ms, 1234);
        assert!(!save.clock_paused);
        assert_eq!(save.legacy_setup_until, g.s.seq);
        assert_eq!(save.checked_live_restore().unwrap(), g.s);
        save
    };
    let mut g = G::new();
    let choose = Action::SetScenario {
        scenario: Scenario::Assault,
    };
    g.ok(HOST, choose.clone());
    g.squad(GUEST, &[2]);
    migrate(&g);
    let current = SaveFile::new(GameState::new(GAME), g.log.clone());
    assert!(current.checked_live_restore().is_err());
    assert_eq!(
        rules::validate_live(&g.s, HOST, &choose),
        Err(ActionError::Rule(RuleError::SquadsRequired))
    );
    g.squad(HOST, &[1]);
    assert!(g.undo(GUEST));
    let mut resumed = migrate(&g);
    g.squad(GUEST, &[3]);
    resumed.log_since_snapshot = g.log.clone();
    resumed.clock_paused = true;
    let mut reloaded = SaveFile::from_bytes(&resumed.to_bytes()).unwrap();
    assert_eq!(resumed, reloaded);
    assert_eq!(reloaded.checked_live_restore().unwrap(), g.s);
    reloaded.legacy_setup_until = g.s.seq + 1;
    assert!(reloaded.checked_live_restore().is_err());
    assert_eq!(
        rules::validate_live(&g.s, GUEST, &Action::Undo),
        Err(ActionError::Rule(RuleError::SquadsRevealed))
    );
    // Nawet prawidłowy hash po cofnięciu w trybie testowym nie wystarcza
    // do przyjęcia tego wpisu w partii kontynuowanej w nowej wersji.
    assert!(g.undo(GUEST));
    resumed.log_since_snapshot = g.log;
    assert!(resumed.checked_live_restore().is_err());
}

#[test]
fn xwa_setup_common_pool_turns_and_no_undo_across_other_players_placement() {
    let mut g = G::new();
    let keys = ["coreasteroid5", "gascloud1", "yt2400debris0"];
    for invalid in [
        selection(&keys[..2]),
        selection(&["a", "b", "c"]),
        selection(&[keys[0], keys[1], keys[1]]),
    ] {
        assert_eq!(g.rule(HOST, invalid), RuleError::ObstacleSelection);
    }
    g.ok(GUEST, selection(&keys));
    g.ok(HOST, selection(&keys));
    assert!(g.undo(GUEST));
    assert_eq!(g.s.obstacles.tokens.len(), 3);
    assert_eq!(g.rule(HOST, Action::NextPhase), RuleError::PlaceObstacles);
    assert_eq!(
        g.rule(
            HOST,
            Action::SetPhase {
                phase: Phase::End,
                round: 2
            }
        ),
        RuleError::PlaceObstacles
    );
    g.ok(GUEST, selection(&keys));
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    assert_eq!(
        g.rule(HOST, place(10001, -200, 0)),
        RuleError::FirstPlayerMissing
    );
    let p = g.first_player(HOST);
    let q = p.opponent();
    let id = if p == HOST { 10004 } else { 10001 };
    let other = if p == HOST { 10001 } else { 10004 };
    assert_eq!(g.rule(q, place(id, 200, 0)), RuleError::ObstacleTurn);
    assert_eq!(g.rule(p, place(id, 0, 0)), RuleError::ObstacleOverlap);
    assert_eq!(g.rule(p, place(id, 250, 0)), RuleError::ObstacleEdge);
    g.ok(p, place(id, 200, 0));
    assert_eq!(g.rule(q, place(id, 200, 40)), RuleError::ObstacleTurn);
    assert_eq!(g.rule(p, selection(&[])), RuleError::ObstacleSelection);
    assert_eq!(g.rule(q, place(other, 80, 0)), RuleError::ObstacleRange);
    assert_eq!(
        g.rule(
            HOST,
            Action::SetScenario {
                scenario: Scenario::Manual
            }
        ),
        RuleError::ObstacleTurn
    );
    g.ok(q, place(other, -200, 0));
    assert_eq!(g.rule(p, place(id, 180, 0)), RuleError::ObstacleTurn);
    assert!(!obstacle::can_pick_up(&g.s, p, id));
    assert!(!g.undo(p));
    assert_eq!(obstacle::placing(&g.s), Some(p));
    assert!(g.undo(q));
    assert!(obstacle::can_pick_up(&g.s, p, id));
    assert_eq!(obstacle::placing(&g.s), Some(q));
    assert_eq!(rules::obstacles(&g.s).len(), 1);
    verify(&g);
}

#[test]
fn opponent_reply_locks_correction_and_undo_even_when_old_position_is_clear() {
    let mut g = G::new();
    for who in PlayerId::ALL {
        g.ok(
            who,
            selection(&["coreasteroid0", "coreasteroid1", "gascloud5"]),
        );
    }
    let p = g.first_player(HOST);
    let q = p.opponent();
    g.ok(p, place(10001, -200, 0));
    g.ok(p, place(10001, -200, 100));
    g.ok(q, place(10002, 200, 0));
    assert_eq!(g.rule(p, place(10001, -200, 0)), RuleError::ObstacleTurn);
    assert!(!g.undo(p));
    assert_eq!(
        g.s.obstacles.tokens[0].pose,
        Some(Pose::new(-200_000, 100_000, 0))
    );
    g.ok(p, place(10003, -200, -150));
    assert!(obstacle::can_pick_up(&g.s, p, 10003));
    assert!(!obstacle::can_pick_up(&g.s, p, 10001));
    assert_eq!(g.rule(p, place(10001, 0, 0)), RuleError::ObstacleTurn);
    verify(&g);
}

#[test]
fn obstacle_flip_is_one_edit_checked_against_the_current_side_with_undo_and_replay() {
    let mut g = G::new();
    for who in PlayerId::ALL {
        g.ok(
            who,
            selection(&["yt2400debris2", "gascloud5", "coreasteroid1"]),
        );
    }
    let p = g.first_player(HOST);
    let id = 10001;
    let pose = Pose::from_mm(-100., 25., 37.);
    let action = |flipped| Action::place_obstacle(id, pose, flipped);
    assert_eq!(g.rule(p.opponent(), action(true)), RuleError::ObstacleTurn);
    g.ok(p, action(true));
    let back = g.s.obstacles.clone();
    assert!(back.token(id).unwrap().flipped());
    assert_eq!(back.token(id).unwrap().placer(), Some(p));
    assert!(g.undo(p));
    let token = g.s.obstacles.token(id).unwrap();
    assert!(!token.flipped() && token.pose.is_none() && token.placer().is_none());
    g.ok(p, action(true));
    assert_eq!(g.s.obstacles, back);
    g.ok(p, action(false));
    assert!(!g.s.obstacles.token(id).unwrap().flipped());
    assert_eq!(g.s.obstacles.token(id).unwrap().pose, Some(pose));
    assert!(g.undo(p));
    assert_eq!(g.s.obstacles, back);
    g.ok(
        p,
        Action::place_obstacle(id, Pose::from_mm(-145., 30., 91.), true),
    );
    assert!(g.undo(p));
    assert_eq!(g.s.obstacles, back);
    g.ok(p.opponent(), place(id + 1, 200, -120));
    assert_eq!(g.rule(p, action(false)), RuleError::ObstacleTurn);
    assert!(!g.undo(p));
    assert!(g.undo(p.opponent()));
    assert_eq!(g.s.obstacles, back);
    verify(&g);
    // Po wycofaniu odpowiedzi przeciwnika znów można poprawić ostatni żeton.
    // Nieskuteczne Undo zużyło poprzedni wpis na stosie.
    g.ok(p, action(false));
    assert!(g.undo(p));
    assert_eq!(g.s.obstacles, back);
    verify(&g);
}

#[test]
fn obstacle_cannot_flip_across_the_setup_boundary() {
    let mut g = G::new();
    for who in PlayerId::ALL {
        g.ok(
            who,
            selection(&["yt2400debris2", "gascloud5", "coreasteroid1"]),
        );
    }
    let p = g.first_player(HOST);
    let def = lookup("yt2400debris2").unwrap();
    let edge = |side| {
        def.outline_on(Pose::default(), side)
            .iter()
            .map(|v| libm::round(v.x * 1000.) as i32)
            .max()
            .unwrap()
    };
    let (a, b) = (edge(false), edge(true));
    assert_ne!(a, b);
    let pose = Pose::new(257_200 - a.max(b), 0, 0);
    g.ok(p, Action::place_obstacle(10001, pose, b < a));
    assert_eq!(
        g.rule(p, Action::place_obstacle(10001, pose, b > a)),
        RuleError::ObstacleEdge
    );
    verify(&g);
}

#[test]
fn xwa_setup_checks_rotated_vertices_strict_edge_and_stale_reposition() {
    let mut g = G::new();
    let keys = ["coreasteroid0", "coreasteroid1", "coreasteroid2"];
    for p in PlayerId::ALL {
        g.ok(p, selection(&keys));
    }
    let p = g.first_player(HOST);
    let def = lookup(keys[0]).unwrap();
    let heading = 37_000;
    let right = def
        .outline(Pose::new(0, 0, heading))
        .iter()
        .map(|v| libm::round(v.x * 1000.) as i32)
        .max()
        .unwrap();
    let boundary = |x| Action::PlaceObstacle {
        id: 10001,
        pose: Pose::new(x, 0, heading),
    };
    assert_eq!(
        g.rule(p, boundary(257_200 - right)),
        RuleError::ObstacleEdge
    );
    g.ok(p, boundary(257_199 - right));
    assert!(g.undo(p));
    g.ok(p, place(10001, -200, 0));
    g.ok(p, place(10001, 200, 0));
    assert!(g.undo(p));
    g.ok(p, place(10001, 200, 0));
    g.ok(p.opponent(), place(10002, -200, 0));
    assert!(!g.undo(p));
    assert_eq!(g.s.obstacles.tokens[0].pose, Some(Pose::new(200_000, 0, 0)));
    verify(&g);
}

#[test]
fn xwa_objectives_come_first_and_cannot_disappear_beneath_obstacles() {
    let mut g = G::new();
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::Scramble,
        },
    );
    for p in PlayerId::ALL {
        g.ok(
            p,
            selection(&["coreasteroid0", "coreasteroid1", "gascloud2"]),
        );
    }
    let p = g.first_player(GUEST);
    assert_eq!(g.rule(p, place(10001, 0, 180)), RuleError::PlaceObjectives);
    for a in [p, p.opponent()] {
        g.ok(
            a,
            Action::PlaceSatellite {
                heading: 0,
                center: rules::Point {
                    x: 0,
                    y: if a == HOST { 280_000 } else { -280_000 },
                },
            },
        );
    }
    g.ok(p, place(10001, 180, 0));
    assert!(!g.undo(p.opponent()));
    assert!(g.s.mission.ready());
    verify(&g);
}

#[test]
fn xwa_obstruction_adds_only_one_die_and_the_board_survives_round_transition() {
    let mut g = G::new();
    g.squad(HOST, &[5]);
    g.squad(GUEST, &[2]);
    g.face_off(90);
    let id = g.setup_obstacles("coreasteroid5", Pose::default());
    let attack = rules::declare(&g.s, 1, 2, Weapon::default())
        .unwrap()
        .unwrap();
    assert_eq!(attack.obstructed_by, vec![id]);
    assert_eq!((attack.attack, attack.defense), (3, 3));
    let p = g.s.obstacles.tokens[0].placer().unwrap();
    g.next();
    assert_eq!(g.rule(p, place(id, 0, 0)), RuleError::WrongPhase);
    assert_eq!(g.rule(p, selection(&[])), RuleError::WrongPhase);
    assert!(!g.undo(GUEST));
    assert!(g.s.obstacles.ready());
    let mut bad = g.s.clone();
    bad.obstacles.tokens[1].pose = bad.obstacles.tokens[0].pose;
    assert!(bad.validate().is_err());
    bad.obstacles.tokens[0].xws = "unknown".into();
    assert!(bad.validate().is_err());
    verify(&g);
}

#[test]
fn xwa_equal_attack_lines_allow_the_attacker_to_choose_obstruction() {
    let mut g = G::new();
    let mut large = card(5);
    large.size = BaseSize::Large;
    g.squad_of(HOST, vec![large.clone()]);
    large.initiative = 2;
    g.squad_of(GUEST, vec![large]);
    g.face_off(120);
    // Pierwszy żeton jest na wysokości strzału, ale leży zupełnie z boku.
    // Nie wolno przedłużyć krawędzi podstawki do jego obrysu.
    let id = g.setup_obstacles("coreasteroid0", Pose::new(-200_000, 0, 0)) + 5;
    let placer = g.s.obstacles.token(id).unwrap().placer().unwrap();
    g.ok(placer, place(id, 0, 0));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    let weapon = Weapon::default();
    g.ok(
        HOST,
        Action::Engage {
            ship: 1,
            target: 2,
            weapon,
        },
    );
    assert!(!g.s.attack.as_ref().unwrap().obstructed);
    assert_eq!(rules::defense_dice(&g.s), 2);
    assert!(g.undo(HOST));
    let action = Action::EngageObstructed {
        ship: 1,
        target: 2,
        weapon,
    };
    let ev = g.ok(HOST, action.clone());
    assert!(matches!(&ev[0],Event::Engaged{dice:Some(d),..} if d.obstructed_by == [id]));
    assert!(g.s.attack.as_ref().unwrap().obstructed);
    assert_eq!(rules::defense_dice(&g.s), 3);
    assert_eq!(g.rule(HOST, action), RuleError::AttackInProgress);
    verify(&g);
}

#[test]
fn xwa_deploy_initiative_tie_zone_overlap_and_undo_after_other_player() {
    let mut g = G::new();
    g.squad(HOST, &[2, 4]);
    g.squad(GUEST, &[2]);
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    let set = |object, x, y, heading| Action::SetPose {
        object,
        pose: Pose::new(x, y, heading),
    };
    let h = set(1, 0, -377_200, 0);
    let late = set(2, 120_000, -405_000, 45_000);
    let v = set(3, 0, 437_200, 180_000);
    g.ok(
        HOST,
        selection(&["gascloud2", "coreasteroid1", "coreasteroid2"]),
    );
    assert_eq!(g.rule(HOST, h.clone()), RuleError::PlaceObstacles);
    g.setup_obstacles("gascloud2", Pose::new(-200_000, 0, 0));
    assert_eq!(g.rule(HOST, Action::NextPhase), RuleError::DeployTurn);
    assert_eq!(g.rule(HOST, late.clone()), RuleError::DeployTurn);
    assert_eq!(g.rule(HOST, v.clone()), RuleError::DeployOwner);
    let (a, b) = if g.s.first_player == Some(HOST) {
        ((HOST, h), (GUEST, v))
    } else {
        ((GUEST, v), (HOST, h))
    };
    assert_eq!(g.rule(b.0, b.1.clone()), RuleError::DeployTurn);
    g.ok(a.0, a.1);
    g.ok(b.0, b.1.clone());
    assert!(!g.undo(a.0));
    assert!(g.undo(b.0));
    g.ok(b.0, b.1);
    assert_eq!(
        g.rule(HOST, set(2, 0, -377_201, 0)),
        RuleError::DeployOverlap
    );
    assert_eq!(
        g.rule(HOST, set(2, 80_000, -377_199, 0)),
        RuleError::DeployEdge
    );
    assert_eq!(
        g.rule(HOST, set(2, 80_000, -377_200, 45_000)),
        RuleError::DeployEdge
    );
    g.ok(HOST, late);
    g.ok(HOST, set(2, 80_000, -400_000, 0));
    assert!(g.undo(HOST));
    assert_eq!(g.s.ship(2).unwrap().pose.heading, 45_000);
    g.ok(GUEST, Action::NextPhase);
    assert!(!g.undo(HOST));
    assert_eq!(g.s.phase, Phase::Planning);
    for keep in [0, 2] {
        let mut bad = g.s.clone();
        bad.deployed.truncate(keep);
        assert!(bad.validate().is_err());
    }
    verify(&g);
}

#[test]
fn xwa_deployment_uses_only_placed_ships_and_protects_them_from_test_objects() {
    let mut g = G::new();
    g.squad(HOST, &[1]);
    g.squad(GUEST, &[2]);
    // Pozycja z ćwiczenia przed wyborem misji nie rezerwuje miejsca na macie.
    g.place(1, Pose::new(-200_000, 0, 0));
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    );
    g.setup_obstacles("gascloud2", Pose::new(-200_000, 0, 0));
    let deployed = Pose::new(0, -400_000, 0);
    g.ok(
        HOST,
        Action::SetPose {
            object: 1,
            pose: deployed,
        },
    );
    let spawn = |pose| Action::SpawnTestShip {
        owner: GUEST,
        size: BaseSize::Small,
        name: "Test".into(),
        pose,
    };
    assert_eq!(g.rule(GUEST, spawn(deployed)), RuleError::DeployOverlap);
    g.ok(GUEST, spawn(Pose::new(100_000, -400_000, 0)));
    assert_eq!(
        g.rule(
            GUEST,
            Action::SetPose {
                object: 3,
                pose: deployed
            }
        ),
        RuleError::DeployOverlap
    );
    assert!(g.undo(HOST));
    verify(&g);
}

#[test]
fn xwa_lock_range_uses_obstacle_edge_and_undo_restores_both_lock_types() {
    let mut g = G::new();
    g.squad(HOST, &[5]);
    g.squad(GUEST, &[2]);
    let id = g.setup_obstacles("coreasteroid0", Pose::default());
    let rock = Token::Lock { target: id };
    let ship = Token::Lock { target: 2 };
    let lock = Action::PerformAction {
        ship: 1,
        action: ShipAction::Lock { target: id },
        difficulty: Difficulty::White,
    };
    let near_edge = lookup("coreasteroid0")
        .unwrap()
        .outline(Pose::default())
        .iter()
        .map(|p| libm::round(p.y * 1000.) as i32)
        .min()
        .unwrap();
    let limit = near_edge - 20_000 - 300_000;
    g.place(1, Pose::new(0, limit - 1, 0));
    g.give(1, ship, 1);
    assert_eq!(
        g.rule(HOST, lock.clone()),
        RuleError::ActionOutOfRange {
            ship: 1,
            target: id
        }
    );
    g.place(1, Pose::new(0, limit, 0));
    g.ok(HOST, lock.clone());
    assert_eq!((g.tok(1, rock), g.tok(1, ship)), (1, 0));
    g.ok(
        GUEST,
        Action::AddToken {
            ship: 2,
            token: Token::Focus,
        },
    );
    assert!(g.undo(HOST));
    assert_eq!((g.tok(1, rock), g.tok(1, ship)), (0, 1));
    g.ok(HOST, lock);
    g.ok(
        HOST,
        Action::RemoveToken {
            ship: 1,
            token: rock,
        },
    );
    assert!(g.undo(HOST));
    assert_eq!(g.tok(1, rock), 1);
    verify(&g);
}

#[test]
fn xwa_gas_prevents_locks_in_both_directions_including_effects_and_attack() {
    let mut g = G::new();
    g.squad(HOST, &[5]);
    g.squad(GUEST, &[2]);
    g.face_off(100);
    g.setup_obstacles("gascloud1", Pose::default());
    assert_eq!(
        g.rule(
            HOST,
            Action::SetPose {
                object: 1,
                pose: Pose::default()
            }
        ),
        RuleError::ObstacleOverlap
    );
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    // Test samej reguły zasięgu 0. Obowiązki ruchu mają odrębne testy.
    g.s.ships.get_mut(&1).unwrap().pose = Pose::default();
    g.s.validate().unwrap();
    for (p, ship, target) in [(HOST, 1, 2), (GUEST, 2, 1)] {
        let lock = Action::PerformAction {
            ship,
            action: ShipAction::Lock { target },
            difficulty: Difficulty::White,
        };
        assert_eq!(g.rule(p, lock), RuleError::GasCloud);
        assert_eq!(
            g.rule(
                p,
                Action::AddToken {
                    ship,
                    token: Token::Lock { target }
                }
            ),
            RuleError::GasCloud
        );
    }
    assert_eq!(
        rules::declare(&g.s, 1, 2, Weapon::default()),
        Err(RuleError::OnObstacle)
    );
    assert!(
        rules::declare(&g.s, 2, 1, Weapon::default())
            .unwrap()
            .is_some()
    );
}
