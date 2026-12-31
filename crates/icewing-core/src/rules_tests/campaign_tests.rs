use super::yavin_tests::{pass, restored};
use super::*;
use crate::action::ShipAction;
use crate::geometry::ManeuverExtra;
use crate::rules::mission::campaign::{self, StrikeError, Target};
use crate::rules::mission::{self, ResultOfGame, Scenario, yavin};
use crate::squad::BarEntry;
use crate::state::{ActionKind, DieColor};

const FAST: Maneuver = Maneuver::straight(4);
const SLOW: Maneuver = Maneuver::straight(1);
const TURN: Maneuver = FAST.with_extra(ManeuverExtra::Koiogran);

fn setup(scenario: Scenario, xs: &[i32]) -> G {
    let mut g = G::new();
    assert!(scenario.is_campaign() && !mission::XWA_MISSIONS.contains(&scenario));
    for (player, initiatives) in [(HOST, vec![5; xs.len()]), (GUEST, vec![1])] {
        let mut squad = squad(&initiatives);
        for s in &mut squad.ships {
            s.dial = [SLOW, FAST, TURN]
                .into_iter()
                .map(|maneuver| DialManeuver {
                    maneuver,
                    difficulty: Difficulty::Blue,
                })
                .collect();
            s.bar = Some(vec![BarEntry {
                kind: ActionKind::Focus.into(),
                color: Difficulty::White,
                linked: false,
            }]);
        }
        g.ok(player, Action::SpawnSquad { player, squad });
    }
    g.ok(HOST, Action::SetScenario { scenario });
    assert!(g.s.mission.ready() && g.s.mission.satellites().is_empty());
    g.first_player(HOST);
    g.ok(
        GUEST,
        Action::SetPose {
            object: xs.len() as u32 + 1,
            pose: Pose::new(350_000, 390_000, 180_000),
        },
    );
    for (i, &x) in xs.iter().enumerate() {
        g.ok(
            HOST,
            Action::SetPose {
                object: i as u32 + 1,
                pose: Pose::new(x, -390_000, 0),
            },
        );
    }
    g.next();
    assert!(rules::validate_live(&g.s, HOST, &Action::Undo).is_err());
    g
}

fn fly(g: &mut G, moves: &[Maneuver]) {
    for ship in g.current() {
        let m = if g.owner(ship) == HOST {
            moves[ship as usize - 1]
        } else {
            SLOW
        };
        g.dial(ship, m);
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
            g.ok(
                owner,
                Action::PerformAction {
                    ship,
                    action: ShipAction::Focus,
                    difficulty: Difficulty::White,
                },
            );
        }
    }
    g.next();
    assert_eq!(g.s.phase, Phase::Engagement);
}

fn strike(g: &mut G, ship: ObjectId, target: Target, focus: bool, success: bool) {
    assert_eq!(campaign::check_strike(&g.s, ship, focus), Ok(target));
    let roll = g.s.next_roll;
    let spec = RollSpec::MissionStrike { ship, focus };
    let seed_b = secret(900);
    let seed_a = (0..1000)
        .map(secret)
        .find(|a| {
            let crate::fair::Drawn::Faces(faces) =
                crate::fair::draw(GAME, roll, &spec, DieColor::Red, a, &seed_b)
            else {
                return false;
            };
            (yavin::hits(&faces, focus) >= target.required()) == success
        })
        .unwrap();
    let commit = g.sec[0].commit_roll(spec, seed_a);
    assert_eq!(g.rule(GUEST, commit.clone()), RuleError::HostOnly);
    g.ok(HOST, commit);
    g.err(HOST, Action::Pass { ship });
    g.ok(GUEST, contribute(roll, seed_b));
    restored(g, true);
    g.sec[0].prune(&g.s);
    let reveal = g.sec[0].reveal_roll(&g.s, roll).unwrap();
    g.ok(HOST, reveal);
    assert!(g.s.ships[&ship].engaged);
    assert_eq!(
        g.s.ships[&ship].token_count(Token::Focus),
        u16::from(!focus)
    );
    assert!(
        matches!(g.s.roll_results[&roll].outcome, RollOutcome::MissionStrike { target: t, .. } if t == target)
    );
    assert!(rules::validate_live(&g.s, HOST, &Action::Undo).is_err());
    restored(g, true);
}

#[test]
fn campaign_coruscant_rescue_facing_back_and_extraction_at_end() {
    let mut g = setup(Scenario::Coruscant, &[-40_000, 40_000]);
    fly(&mut g, &[FAST, FAST]);
    pass(&mut g);
    g.next();
    fly(&mut g, &[TURN, TURN]);
    assert_eq!(g.s.ships[&1].pose.heading, 180_000);
    strike(&mut g, 1, Target::Rescue, true, true);
    assert_eq!(campaign::carrier(&g.s), Some(1));
    assert_eq!(
        campaign::check_strike(&g.s, 2, false),
        Err(RuleError::MissionStrike(StrikeError::Aboard))
    );
    pass(&mut g);
    g.next();
    fly(&mut g, &[FAST, FAST]);
    pass(&mut g);
    assert_eq!(mission::result(&g.s), None);
    g.next();
    fly(&mut g, &[SLOW, SLOW]);
    assert!(g.s.ships[&1].pose.y <= campaign::EXTRACTION_Y);
    assert_eq!(mission::result(&g.s), None);
    pass(&mut g);
    assert_eq!(mission::result(&g.s), Some(ResultOfGame::Won(HOST)));
    g.next();
    assert!(g.s.mission.finished());
    restored(&g, true);
}

#[test]
fn campaign_coruscant_lost_carrier_reopens_rescue_and_undo_restores_it() {
    let mut g = setup(Scenario::Coruscant, &[-40_000, 40_000]);
    for round in 1..=5 {
        fly(&mut g, &[FAST, SLOW]);
        if round == 2 {
            strike(&mut g, 1, Target::Rescue, false, true);
        }
        if round == 5 {
            break;
        }
        pass(&mut g);
        g.next();
    }
    assert!(g.s.ship(1).is_none());
    assert_eq!(campaign::carrier(&g.s), None);
    strike(&mut g, 2, Target::Rescue, true, true);
    assert_eq!(campaign::carrier(&g.s), Some(2));
    assert!(g.undo(HOST));
    assert_eq!(campaign::carrier(&g.s), None);
    assert_eq!(campaign::check_strike(&g.s, 2, true), Ok(Target::Rescue));
    restored(&g, false);
}

#[test]
fn campaign_endor_requires_both_generators_and_wins_immediately() {
    let mut g = setup(Scenario::Endor, &[-185_000, 185_000, 0, -235_000]);
    fly(&mut g, &[FAST; 4]);
    pass(&mut g);
    g.next();
    fly(&mut g, &[FAST; 4]);
    strike(&mut g, 4, Target::Port, false, false);
    assert!(!campaign::destroyed(&g.s, Target::Port));
    strike(&mut g, 1, Target::Port, true, true);
    pass(&mut g);
    g.next();
    fly(&mut g, &[SLOW, SLOW, FAST, SLOW]);
    assert!(campaign::destroyed(&g.s, Target::Port));
    assert_eq!(
        campaign::check_strike(&g.s, 1, false),
        Err(RuleError::MissionStrike(StrikeError::AlreadyDestroyed))
    );
    assert_eq!(
        campaign::check_strike(&g.s, 3, true),
        Err(RuleError::MissionStrike(StrikeError::Shielded))
    );
    g.err(
        HOST,
        Action::RollCommit {
            spec: RollSpec::MissionStrike {
                ship: 3,
                focus: true,
            },
            commit: [1; 32],
        },
    );
    strike(&mut g, 2, Target::Starboard, true, true);
    let starboard = g.s.next_roll - 1;
    strike(&mut g, 3, Target::Bridge, true, true);
    assert!(g.s.mission.finished());
    assert_eq!(mission::result(&g.s), Some(ResultOfGame::Won(HOST)));
    let mut corrupt = g.s.clone();
    corrupt.roll_results.remove(&starboard);
    assert!(corrupt.validate().is_err());
    assert!(g.undo(HOST));
    assert!(!g.s.mission.finished() && !campaign::destroyed(&g.s, Target::Bridge));
    assert!(campaign::destroyed(&g.s, Target::Starboard));
    assert!(g.undo(HOST));
    assert!(!campaign::destroyed(&g.s, Target::Starboard));
    restored(&g, false);
}

#[test]
fn campaign_boundaries_and_timeout() {
    for (scenario, target) in [
        (Scenario::Coruscant, Target::Rescue),
        (Scenario::Endor, Target::Starboard),
    ] {
        let mut g = setup(scenario, &[0]);
        for round in 1..=campaign::LAST_ROUND {
            fly(&mut g, &[SLOW]);
            if round == 1 {
                let (x, y) = target.center();
                let mut st = g.s.clone();
                for (offset, allowed) in [(0, true), (1, false)] {
                    st.ships.get_mut(&1).unwrap().pose =
                        Pose::new(x + target.radius() + offset, y, 90_000);
                    assert_eq!(campaign::check_strike(&st, 1, false).is_ok(), allowed);
                }
                g.err(
                    HOST,
                    Action::RollCommit {
                        spec: RollSpec::ProtonShot {
                            ship: 1,
                            focus: true,
                        },
                        commit: [2; 32],
                    },
                );
            }
            pass(&mut g);
            g.next();
        }
        assert!(g.s.mission.finished());
        assert_eq!(mission::result(&g.s), Some(ResultOfGame::Won(GUEST)));
        restored(&g, true);
    }
}
