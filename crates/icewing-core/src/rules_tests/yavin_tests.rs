use super::*;
use crate::action::ShipAction;
use crate::rules::mission::{self, ResultOfGame, Scenario, yavin};
use crate::squad::BarEntry;
use crate::state::{ActionKind, DieColor};

const REBEL: ObjectId = 1;
const TIE: ObjectId = 2;

fn setup(x: i32) -> G {
    let mut g = G::new();
    for (player, initiative) in [(HOST, 5), (GUEST, 1)] {
        let mut squad = squad(&[initiative]);
        let s = &mut squad.ships[0];
        for speed in [1, 4] {
            s.dial.push(DialManeuver {
                maneuver: Maneuver::straight(speed),
                difficulty: Difficulty::Blue,
            });
        }
        s.bar = Some(vec![BarEntry {
            kind: ActionKind::Focus.into(),
            color: Difficulty::White,
            linked: false,
        }]);
        g.ok(player, Action::SpawnSquad { player, squad });
    }
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::Yavin,
        },
    );
    assert!(g.s.mission.ready() && g.s.mission.satellites().is_empty());
    assert!(!mission::XWA_MISSIONS.contains(&Scenario::Yavin));
    g.first_player(HOST);
    for (object, pose) in [
        (TIE, Pose::new(280_000, 400_000, 180_000)),
        (REBEL, Pose::new(x, -400_000, 0)),
    ] {
        g.ok(g.owner(object), Action::SetPose { object, pose });
    }
    g.next();
    assert!(rules::validate_live(&g.s, HOST, &Action::Undo).is_err());
    g
}

fn approach(g: &mut G, speed: u8, focus: bool) {
    assert_eq!(g.s.phase, Phase::Planning);
    for (ship, speed) in [(REBEL, speed), (TIE, 4)] {
        if g.s.ship(ship).is_some() {
            g.dial(ship, Maneuver::straight(speed));
        }
    }
    g.first_player(HOST);
    g.next();
    g.next();
    while let Some(&ship) = g.current().first() {
        let owner = g.owner(ship);
        g.reveal(ship);
        let maneuver = g.s.dials[&ship].revealed.unwrap();
        g.ok(owner, Action::ExecuteManeuver { ship, maneuver });
        if g.s.ship(ship).is_some() {
            let action = if focus && ship == REBEL {
                Action::PerformAction {
                    ship,
                    action: ShipAction::Focus,
                    difficulty: Difficulty::White,
                }
            } else {
                Action::SkipAction { ship }
            };
            g.ok(owner, action);
        }
    }
    g.next();
    assert_eq!(g.s.phase, Phase::Engagement);
}

pub(super) fn pass(g: &mut G) {
    while let Some(&ship) = g.current().first() {
        g.ok(g.owner(ship), Action::Pass { ship });
    }
    g.next();
    assert_eq!(g.s.phase, Phase::End);
}

pub(super) fn restored(g: &G, live: bool) {
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let save = SaveFile::from_bytes(&save.to_bytes()).unwrap();
    let restored = if live {
        save.checked_live_restore()
    } else {
        save.checked_restore()
    }
    .unwrap();
    assert_eq!(state_hash(&restored), state_hash(&g.s));
    assert_eq!(restored, g.s);
}

fn shot(focus: bool) -> RollSpec {
    RollSpec::ProtonShot { ship: REBEL, focus }
}

fn run(x: i32, focus: bool) -> G {
    let mut g = setup(x);
    for _ in 1..yavin::FIRST_SHOT {
        approach(&mut g, 4, false);
        assert_eq!(
            yavin::check_shot(&g.s, REBEL, false),
            Err(RuleError::ProtonShot(yavin::ShotError::Approach))
        );
        pass(&mut g);
        g.next();
    }
    approach(&mut g, 4, focus);
    g
}

#[test]
fn trench_roll_consumes_engagement_and_replays_both_outcomes() {
    for focus in [false, true] {
        let mut g = run(yavin::HALF_WIDTH, true);
        let roll = g.s.next_roll;
        // The same faces miss without Focus and win with it.
        let seed_b = secret(900);
        let seed_a = (0..1000)
            .map(secret)
            .find(|a| {
                let crate::fair::Drawn::Faces(faces) =
                    crate::fair::draw(GAME, roll, &shot(focus), DieColor::Red, a, &seed_b)
                else {
                    return false;
                };
                yavin::hits(&faces, false) < 3 && yavin::hits(&faces, true) >= 3
            })
            .unwrap();
        let commit = g.sec[0].commit_roll(shot(focus), seed_a);
        assert_eq!(g.rule(GUEST, commit.clone()), RuleError::HostOnly);
        g.ok(HOST, commit);
        g.err(HOST, Action::Pass { ship: REBEL });
        g.ok(GUEST, contribute(roll, seed_b));
        restored(&g, true);
        g.sec[0].prune(&g.s);
        let reveal = g.sec[0].reveal_roll(&g.s, roll).unwrap();
        let events = g.ok(HOST, reveal);
        assert_eq!(
            events.iter().any(|e| matches!(
                e,
                Event::TokenSpent {
                    ship: REBEL,
                    token: Token::Focus
                }
            )),
            focus
        );
        assert!(g.s.ships[&REBEL].engaged);
        assert_eq!(
            g.s.ships[&REBEL].token_count(Token::Focus),
            u16::from(!focus)
        );
        assert_eq!(g.s.mission.finished(), focus);
        assert_eq!(
            mission::result(&g.s),
            focus.then_some(ResultOfGame::Won(HOST))
        );
        assert_eq!(
            events.iter().any(|e| matches!(
                e,
                Event::GameEnded {
                    winner: Some(HOST),
                    ..
                }
            )),
            focus
        );
        assert!(rules::validate_live(&g.s, HOST, &Action::Undo).is_err());
        g.err(
            HOST,
            Action::RollCommit {
                spec: shot(false),
                commit: [1; 32],
            },
        );
        restored(&g, true);
        let mut corrupt = g.s.clone();
        let RollOutcome::ProtonShot { ship, .. } =
            &mut corrupt.roll_results.get_mut(&roll).unwrap().outcome
        else {
            unreachable!();
        };
        *ship = TIE;
        assert!(corrupt.validate().is_err());
        // Raw reducer Undo is useful to tools. Live players cannot reroll.
        assert!(g.undo(HOST));
        assert!(!g.s.ships[&REBEL].engaged && !g.s.mission.finished());
        assert_eq!(g.s.ships[&REBEL].token_count(Token::Focus), 1);
        assert!(!g.s.roll_results.contains_key(&roll));
        restored(&g, false);
    }
}

#[test]
fn trench_geometry_disarm_and_battery_stress() {
    let mut g = run(-yavin::HALF_WIDTH, false);
    assert!(yavin::check_shot(&g.s, REBEL, false).is_ok());
    assert_eq!(
        yavin::check_shot(&g.s, REBEL, true),
        Err(RuleError::ProtonShot(yavin::ShotError::NoFocus))
    );
    let mut st = g.s.clone();
    for (x, y, heading, legal) in [
        (85_000, 85_000, 45_000, true),
        (-85_000, 335_000, -45_000, true),
        (-85_001, 85_000, 0, false),
        (0, 84_999, 0, false),
        (0, 335_001, 0, false),
        (0, 200_000, -45_001, false),
    ] {
        st.ships.get_mut(&REBEL).unwrap().pose = Pose::new(x, y, heading);
        assert_eq!(yavin::check_shot(&st, REBEL, false).is_ok(), legal);
    }
    g.ok(
        HOST,
        Action::AddToken {
            ship: REBEL,
            token: Token::Disarm,
        },
    );
    assert_eq!(
        yavin::check_shot(&g.s, REBEL, false),
        Err(RuleError::Disarmed { ship: REBEL })
    );
    pass(&mut g);
    assert_eq!(g.s.ships[&REBEL].token_count(Token::Stress), 0);
    let mut g = run(85_001, false);
    g.err(
        HOST,
        Action::RollCommit {
            spec: shot(false),
            commit: [2; 32],
        },
    );
    pass(&mut g);
    assert_eq!(g.s.ships[&REBEL].token_count(Token::Stress), 1);
    restored(&g, true);
    assert!(g.undo(HOST));
    assert_eq!(g.s.ships[&REBEL].token_count(Token::Stress), 0);
    restored(&g, true);
}

#[test]
fn trench_eliminating_imperials_is_not_victory_and_timeout_is_final() {
    let mut g = setup(0);
    for round in 1..=yavin::LAST_ROUND {
        approach(&mut g, 1, false);
        pass(&mut g);
        if round >= 5 {
            assert!(g.s.ship(TIE).is_none());
            assert_eq!(g.s.player(HOST).score, mission::TARGET);
        }
        if round < yavin::LAST_ROUND {
            assert_eq!(mission::result(&g.s), None);
        }
        g.next();
    }
    assert_eq!(mission::result(&g.s), Some(ResultOfGame::Won(GUEST)));
    assert!(g.s.mission.finished());
    assert_eq!(g.rule(HOST, Action::NextPhase), RuleError::GameOver);
    restored(&g, true);
}

#[test]
fn trench_last_rebel_flees_before_timeout() {
    let mut g = setup(0);
    for _ in 0..5 {
        approach(&mut g, 4, false);
        pass(&mut g);
        g.next();
    }
    assert!(g.s.ships.is_empty() && g.s.mission.finished());
    assert_eq!(mission::result(&g.s), Some(ResultOfGame::Won(GUEST)));
    restored(&g, true);
}
