// Browser suite, compiled by test_trilogy_rules.py with the shared G fixture.
use super::*;
use rules::mission::campaign::LAST_ROUND;
use rules::mission::trilogy::{ALL, Battle, Zone};
use rules::mission::{self, ResultOfGame, Scenario};

type Fleet = (&'static str, [(&'static str, Pose); 4]);
#[path = "../crates/icewing-app/src/game/solo/campaign/trilogy.rs"]
mod rosters;

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn report(ptr: *const u8, len: usize, panic: bool);
    fn roster(ptr: *const u8, len: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn battle_count() -> usize {
    ALL.len()
}

#[unsafe(no_mangle)]
pub extern "C" fn verify_battle(index: usize) -> usize {
    std::panic::set_hook(Box::new(|err| {
        let msg = err.to_string();
        unsafe { report(msg.as_ptr(), msg.len(), true) };
    }));
    let battle = ALL[index];
    let name = battle.slug();
    unsafe { report(name.as_ptr(), name.len(), false) };
    assert!(!name.is_empty());
    let scenario = Scenario::Trilogy(battle);
    assert!(scenario.is_campaign() && !scenario.is_strike());
    assert!(!mission::XWA_MISSIONS.contains(&scenario));
    assert_eq!(scenario.last_round(), 8);
    formations(battle);
    layouts(battle);
    scoring(battle);
    ship_points(battle);
    let patrol = (60_000, [1; 8]);
    let exit = (60_000, [4; 8]);

    // Reach a scoring zone on turn two, then coast to the opposite edge.
    // The other ship stays on a wide track outside all three layouts.
    let zone = battle.zones(2).iter().find(|z| z.y <= 0).unwrap();
    let speed = if (zone.y + 80_000).abs() <= zone.radius {
        2
    } else {
        1
    };
    let score = (zone.x, [4, speed, 1, 1, 1, 1, 1, 1]);
    let flank = (420_000, [1; 8]);
    let games = [
        ([patrol, patrol], 8, ResultOfGame::Draw),
        ([patrol, exit], 5, ResultOfGame::Won(HOST)),
        ([exit, patrol], 5, ResultOfGame::Won(GUEST)),
        ([exit, exit], 5, ResultOfGame::Draw),
        ([score, flank], 8, ResultOfGame::Won(HOST)),
        ([flank, score], 8, ResultOfGame::Won(GUEST)),
    ];
    for (routes, rounds, result) in games {
        play(battle, routes, rounds, result);
    }
    games.len()
}

fn formations(battle: Battle) {
    let [(rebels, host), (empire, guest)] = rosters::fleets(battle);
    assert_eq!((rebels, empire), ("rebelalliance", "galacticempire"));
    for ((_, a), (_, b)) in host.iter().zip(guest) {
        assert_eq!(b, Pose::new(-a.x, -a.y, 180_000));
    }
    for wing in [host, guest] {
        let pilots = wing.map(|(id, _)| id).join(" ");
        unsafe { roster(pilots.as_ptr(), pilots.len()) };
    }
}

fn layouts(battle: Battle) {
    for (first, last) in [(0, 3), (4, 5), (6, LAST_ROUND)] {
        for round in first..=last {
            assert_eq!(battle.zones(round), battle.zones(first));
        }
        if first > 0 {
            assert_ne!(battle.zones(first - 1), battle.zones(first));
        }
    }
    for round in 2..=LAST_ROUND {
        let zones = battle.zones(round);
        assert!((1..=5).contains(&zones.len()));
        for (i, z) in zones.iter().enumerate() {
            assert!(z.radius > 0 && (1..=2).contains(&z.weight));
            assert!(z.x.abs().max(z.y.abs()) + z.radius <= 457_200);
            assert!(zones.contains(&Zone {
                x: -z.x,
                y: -z.y,
                ..*z
            }));
            assert!(z.contains(Pose::new(z.x + z.radius, z.y, 0)));
            assert!(!z.contains(Pose::new(z.x + z.radius + 1, z.y, 180_000)));
            assert!(!z.contains(Pose::new(i32::MIN, i32::MAX, 0)));
            for other in &zones[..i] {
                let gap = i64::from(z.x - other.x).pow(2) + i64::from(z.y - other.y).pow(2);
                assert!(gap > i64::from(z.radius + other.radius).pow(2));
            }
        }
    }
}

fn setup(battle: Battle, count: usize, lanes: [i32; 2]) -> G {
    let mut g = G::new();
    for player in PlayerId::ALL {
        let mut squad = squad(&vec![2; count]);
        for (i, card) in squad.ships.iter_mut().enumerate() {
            if i == 1 {
                card.size = BaseSize::Medium;
                card.points = 100; // Test the ordinary 50-point limit in a single hit.
            }
            card.dial = [1, 2, 4]
                .map(|speed| DialManeuver {
                    maneuver: Maneuver::straight(speed),
                    difficulty: Difficulty::Blue,
                })
                .to_vec();
        }
        squad.points = squad.ships.iter().map(|c| c.points).sum();
        g.ok(player, Action::SpawnSquad { player, squad });
    }
    let action = Action::SetScenario {
        scenario: Scenario::Trilogy(battle),
    };
    g.err(GUEST, action.clone());
    g.ok(HOST, action);
    assert!(g.s.mission.ready() && g.s.mission.satellites().is_empty());
    g.first_player(HOST);
    while let Some(&object) =
        g.s.ships
            .keys()
            .find(|&&id| rules::deployment::current(&g.s, id))
    {
        let owner = g.owner(object);
        let x =
            lanes[usize::from(owner.index())] + ((object as usize - 1) % count) as i32 * 120_000;
        let pose = match owner {
            HOST => Pose::new(x, -400_000, 0),
            GUEST => Pose::new(-x, 400_000, 180_000),
        };
        g.ok(owner, Action::SetPose { object, pose });
    }
    g
}

fn pass(g: &mut G) {
    while let Some(&ship) = g.current().first() {
        g.ok(g.owner(ship), Action::Pass { ship });
    }
}

// Controlled positions isolate the rule from flight. The complete games below
// use only legal live actions, including commitments and a serialized replay.
fn scoring(battle: Battle) {
    for round in 1..=LAST_ROUND {
        let mut g = setup(battle, 2, [60_000; 2]);
        g.ok(
            HOST,
            Action::SetPhase {
                phase: Phase::Engagement,
                round,
            },
        );
        pass(&mut g);
        let zones = battle.zones(round);
        let parked = [
            (350_000, -400_000),
            (420_000, -400_000),
            (-350_000, 400_000),
            (-420_000, 400_000),
        ];
        assert!(
            parked
                .iter()
                .all(|&(x, y)| zones.iter().all(|z| !z.contains(Pose::new(x, y, 0))))
        );

        let check = |positions: [(i32, i32); 4], points: [u8; 2]| {
            for reverse in [false, true] {
                let mut state = g.s.clone();
                for (i, (x, y)) in positions.into_iter().enumerate() {
                    let (id, pose) = if reverse {
                        ((i + 2) % 4, Pose::new(-x, -y, 180_000))
                    } else {
                        (i, Pose::new(x, y, 0))
                    };
                    state.ships.get_mut(&(id as u32 + 1)).unwrap().pose = pose;
                }
                let mut expected = if round == 1 { [0, 0] } else { points };
                if reverse {
                    expected.reverse();
                }
                let before = state.mission.clone();
                execute(&mut state, HOST, Action::NextPhase).unwrap();
                state.validate().unwrap();
                assert_eq!(state.phase, Phase::End);
                for (p, value) in PlayerId::ALL.into_iter().zip(expected) {
                    assert_eq!(state.mission.objectives(round, p), value, "round {round}");
                    assert_eq!(state.player(p).score, u16::from(value));
                    assert_eq!(
                        state.mission.round_score(round, p).unwrap().objectives,
                        i32::from(value)
                    );
                }
                let winner = match expected[0].cmp(&expected[1]) {
                    std::cmp::Ordering::Greater => ResultOfGame::Won(HOST),
                    std::cmp::Ordering::Less => ResultOfGame::Won(GUEST),
                    _ => ResultOfGame::Draw,
                };
                assert_eq!(
                    mission::result(&state),
                    (round == LAST_ROUND).then_some(winner)
                );
                execute(&mut state, HOST, Action::Undo).unwrap();
                state.validate().unwrap();
                assert_eq!(state.mission, before);
                assert_eq!(state.phase, Phase::Engagement);
            }
        };
        for z in zones {
            let [_, b, c, d] = parked;
            check([(z.x + z.radius, z.y), b, c, d], [4, 0]);
            check([(z.x + z.radius + 1, z.y), b, c, d], [0, 0]);
            let left = (z.x - 45_000, z.y);
            let right = (z.x + 45_000, z.y);
            // A small base ties a medium one. Two ships beat one.
            check([left, b, c, right], [0, 0]);
            check([left, right, c, (z.x, z.y + 65_000)], [4, 0]);
            for other in zones.iter().filter(|o| (o.x, o.y) != (z.x, z.y)) {
                let points = match z.weight.cmp(&other.weight) {
                    std::cmp::Ordering::Greater => [4, 2],
                    std::cmp::Ordering::Less => [2, 4],
                    _ => [2, 2],
                };
                check([(z.x, z.y), b, (other.x, other.y), d], points);
            }
        }
        if let Some(hub) = zones.iter().find(|z| z.weight == 2) {
            let mut sides = zones.iter().filter(|z| z.weight == 1);
            let a = sides.next().unwrap();
            let b = sides.next().unwrap();
            check([(a.x, a.y), (b.x, b.y), (hub.x, hub.y), parked[3]], [2, 2]);
        }
    }
}

fn ship_points(battle: Battle) {
    let mut g = setup(battle, 2, [60_000; 2]);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 2,
        },
    );
    let zone = battle.zones(2)[0];
    g.s.ships.get_mut(&4).unwrap().pose = Pose::new(zone.x, zone.y, 0);
    assert_eq!(battle.control_except(&g.s, Some(4)), [0, 0]);
    let mut without_card = g.s.clone();
    without_card.ships.get_mut(&4).unwrap().card = None;
    assert_eq!(battle.control(&without_card), [0, 0]);
    for (value, half, destroyed, weight) in [(1, 50, 0, zone.weight), (0, 0, 100, 0)] {
        g.ok(
            GUEST,
            Action::SetCounter {
                ship: 4,
                counter: Counter::Hull,
                value,
            },
        );
        let score = mission::score(&g.s, HOST);
        assert_eq!((score.half, score.destroyed), (half, destroyed));
        assert_eq!(battle.control(&g.s), [0, weight]);
    }
    pass(&mut g);
    g.next();
    assert_eq!(mission::result(&g.s), None);
}

fn play(battle: Battle, routes: [(i32, [u8; 8]); 2], rounds: u16, result: ResultOfGame) {
    let mut g = setup(battle, 1, routes.map(|(x, _)| x));
    g.next();
    assert!(rules::validate_live(&g.s, HOST, &Action::Undo).is_err());
    for round in 1..=rounds {
        let speeds = routes.map(|(_, moves)| moves[usize::from(round - 1)]);
        assert_eq!((g.s.phase, g.s.round), (Phase::Planning, round));
        if round == 1 {
            g.dial(1, Maneuver::straight(4));
            let guest = Maneuver::straight(speeds[1]);
            g.dial(2, guest);
            assert!(g.undo(HOST));
            assert!(!g.s.dials.contains_key(&1));
            for secrets in &mut g.sec {
                secrets.prune(&g.s);
                *secrets = Secrets::from_bytes(&secrets.to_bytes()).unwrap();
            }
            assert!(
                matches!(g.reveal_action(2), Action::DialReveal { maneuver, .. } if maneuver == guest)
            );
        } else {
            g.dial(2, Maneuver::straight(speeds[1]));
        }
        g.dial(1, Maneuver::straight(speeds[0]));
        g.first_player(HOST);
        g.next();
        g.next();
        while let Some(&ship) = g.current().first() {
            let owner = g.owner(ship);
            g.reveal(ship);
            let maneuver = g.s.dials[&ship].revealed.unwrap();
            g.ok(owner, Action::ExecuteManeuver { ship, maneuver });
            if g.s.ship(ship).is_some() {
                g.ok(owner, Action::SkipAction { ship });
            }
        }
        g.next();
        pass(&mut g);
        assert_eq!(mission::result(&g.s), None);
        g.next();
        assert_eq!(mission::result(&g.s), (round == rounds).then_some(result));
        if round == 2 {
            if rounds == 8
                && let ResultOfGame::Won(p) = result
            {
                assert_eq!(g.s.mission.objectives(round, p), 4);
                assert_eq!(g.s.mission.objectives(round, p.opponent()), 0);
            }
            let summary = g.s.mission.clone();
            assert!(g.undo(HOST));
            g.next();
            for p in PlayerId::ALL {
                assert_eq!(
                    g.s.mission.round_score(round, p),
                    summary.round_score(round, p)
                );
            }
        }
        g.next();
    }
    assert!(g.s.mission.finished());
    g.err(HOST, Action::NextPhase);
    let bytes = SaveFile::new(GameState::new(GAME), g.log).to_bytes();
    let restored = SaveFile::from_bytes(&bytes)
        .unwrap()
        .checked_live_restore()
        .unwrap();
    assert_eq!(state_hash(&restored), state_hash(&g.s));
    assert_eq!(restored, g.s);
}
