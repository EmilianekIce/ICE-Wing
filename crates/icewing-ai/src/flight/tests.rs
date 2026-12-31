use super::*;
use icewing_core::{
    Action, apply,
    geometry::{Direction, final_pose},
    rules::devices::Device,
    squad::{ArcAttack, CardRef, DialManeuver, ShipCard, Squad},
    state::{Dial, Phase},
};

const ME: PlayerId = PlayerId::Guest;
const FOE: PlayerId = PlayerId::Host;
const ONE: Maneuver = Maneuver::straight(1);
const TWO: Maneuver = Maneuver::straight(2);
const FIVE: Maneuver = Maneuver::straight(5);
const LEFT: Maneuver = Maneuver::turn(Direction::Left, 1);

fn plan(st: &GameState, me: PlayerId, level: Level) -> Vec<(ObjectId, Maneuver)> {
    Style::default().plan(st, me, level, &mut Outlook::default())
}

pub(crate) fn squad(state: &mut GameState, player: PlayerId, poses: &[Pose], dial: &[Maneuver]) {
    let card = CardRef {
        xws: "test".into(),
        name: "Test".into(),
    };
    let ship = ShipCard {
        pilot: card.clone(),
        ship: card,
        faction: "rebelalliance".into(),
        size: BaseSize::Small,
        initiative: 3,
        points: 5,
        loadout: 0,
        limited: 0,
        attacks: vec![ArcAttack {
            arc: "Front Arc".into(),
            value: 3,
        }],
        agility: 2,
        hull: 3,
        shields: 0,
        charges: 0,
        force: 0,
        dial: dial
            .iter()
            .map(|&maneuver| DialManeuver {
                maneuver,
                difficulty: Difficulty::White,
            })
            .collect(),
        upgrades: vec![],
        charge_recover: 0,
        force_recover: 0,
        turret_front_rear: false,
        turret_slots: vec![],
        program: Default::default(),
        ship_program: Default::default(),
        bar: None,
        ship_ability_name: None,
        droid: false,
    };
    let squad = Squad {
        extras: vec![],
        name: "Test".into(),
        faction: ship.faction.clone(),
        points_set: "XWA test".into(),
        points: ship.points * poses.len() as u16,
        ships: vec![ship; poses.len()],
    };
    let first = state.next_id;
    apply(state, player, &Action::SpawnSquad { player, squad }).unwrap();
    for (id, &pose) in (first..).zip(poses) {
        state.ships.get_mut(&id).unwrap().pose = pose;
    }
}

#[test]
fn forecast_ignores_opponent_commitment_and_gives_a_shot() {
    let mut st = GameState::new(Default::default());
    squad(&mut st, ME, &[Pose::default()], &[LEFT, ONE]);
    squad(&mut st, FOE, &[Pose::new(0, 300_000, 180_000)], &[ONE, TWO]);
    st.phase = Phase::Planning;
    let original = plan(&st, ME, Level::Expert);
    assert_eq!(original, [(1, ONE)]);
    for commit in [[0; 32], [225; 32]] {
        st.dials.insert(
            2,
            Dial {
                owner: FOE,
                commit,
                revealed: None,
                executed: false,
                shown: None,
            },
        );
        assert_eq!(plan(&st, ME, Level::Expert), original);
    }
}

#[test]
fn expert_intercepts_both_crossing_routes_while_cadet_aims_at_the_start() {
    let mut st = GameState::new(Default::default());
    let bank = Maneuver::bank(Direction::Left, 1);
    let crossing = [Maneuver::straight(4), FIVE];
    let origin = Pose::new(-185_000, 220_000, 90_000);
    squad(&mut st, ME, &[Pose::default()], &[ONE, LEFT, bank]);
    squad(&mut st, FOE, &[origin], &crossing);
    st.phase = Phase::Planning;
    let cadet = plan(&st, ME, Level::Cadet)[0].1;
    let expert = plan(&st, ME, Level::Expert)[0].1;
    let base = BaseSize::Small;
    let covers = |dial, target| {
        let end = final_pose(Pose::default(), dial, base).unwrap();
        matches!(
            rules::measure((end, base), (target, base), &[Sector::Front], &[]).range,
            Some(1..=3)
        )
    };
    assert!(covers(cadet, origin));
    for dial in crossing {
        let end = final_pose(origin, dial, base).unwrap();
        assert!(covers(expert, end));
        assert!(!covers(cadet, end));
    }
}

#[test]
fn all_levels_avoid_fleeing_and_mines() {
    let mut st = GameState::new(Default::default());
    squad(&mut st, ME, &[Pose::new(0, 260_000, 0)], &[ONE, FIVE, LEFT]);
    st.devices.tokens.push(Device {
        id: 9,
        ship: 2,
        owner: FOE,
        kind: device::DeviceKind::ProximityMine,
        pose: Pose::new(20_000, 358_000, 0),
        fuses: 0,
        damage: 0,
        charges: 0,
        engaged: false,
    });
    for level in [Level::Cadet, Level::Pilot, Level::Ace, Level::Expert] {
        assert_eq!(plan(&st, ME, level), [(1, LEFT)]);
    }
}

#[test]
fn expert_looks_one_dial_ahead_to_avoid_a_dead_end() {
    let mut st = GameState::new(Default::default());
    squad(&mut st, ME, &[Pose::new(0, 180_000, 0)], &[FIVE, ONE]);
    // Both legal now, but after a straight 5 even a straight 1 would flee.
    assert_eq!(plan(&st, ME, Level::Expert), [(1, ONE)]);
}

#[test]
fn exit_requires_an_on_board_maneuver_without_an_unpayable_red_turn() {
    let mut st = GameState::new(Default::default());
    squad(&mut st, ME, &[Pose::default()], &[TWO, LEFT]);
    let s = st.ships.get_mut(&1).unwrap();
    s.card.as_mut().unwrap().dial[1].difficulty = Difficulty::Red;
    let edge = Pose::new(0, 350_000, 0);
    assert!(exit_penalty(s, edge, false) < 1.);
    assert!(exit_penalty(s, edge, true) >= 20.);
    assert!(exit_penalty(s, Pose::new(0, 420_000, 0), false) >= 20.);
}

#[test]
fn team_keeps_two_bases_apart_and_clears_stress() {
    let mut st = GameState::new(Default::default());
    squad(
        &mut st,
        ME,
        &[Pose::new(0, 0, 0), Pose::new(0, -80_000, 0)],
        &[ONE, Maneuver::straight(3)],
    );
    let s = st.ships.get_mut(&1).unwrap();
    s.tokens.insert(Token::Stress, 1);
    s.card.as_mut().unwrap().dial[0].difficulty = Difficulty::Blue;
    let plans = plan(&st, ME, Level::Expert);
    assert_eq!(plans, [(1, ONE), (2, ONE)]);
    let mut bases = plans.iter().map(|&(id, m)| {
        let s = &st.ships[&id];
        ship_shape(final_pose(s.pose, m, s.size).unwrap(), s.size)
    });
    assert!(!bases.next().unwrap().overlaps(&bases.next().unwrap()));
}

#[test]
fn expert_contests_center_from_scoring_round() {
    let mut st = GameState::new(Default::default());
    squad(&mut st, ME, &[Pose::new(0, -400_000, 0)], &[ONE, FIVE]);
    apply(
        &mut st,
        FOE,
        &Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    )
    .unwrap();
    st.phase = Phase::Planning;
    st.round = 2;
    assert_eq!(plan(&st, ME, Level::Expert), [(1, FIVE)]);
}

#[test]
fn trilogy_plans_for_the_current_zone_from_either_edge() {
    for (side, pose) in [
        (ME, Pose::new(0, 310_000, 180_000)),
        (FOE, Pose::new(0, -310_000, 0)),
    ] {
        let mut st = GameState::new(Default::default());
        squad(&mut st, side, &[pose], &[ONE, FIVE]);
        st.mission.scenario = Scenario::Trilogy(mission::trilogy::Battle::Probe);
        st.phase = Phase::Planning;
        st.round = 2;
        for level in [
            Level::Cadet,
            Level::Pilot,
            Level::Ace,
            Level::Expert,
            Level::Master,
        ] {
            assert_eq!(plan(&st, side, level), [(1, FIVE)]);
        }
        assert!(!crate::campaign::closing(&st, 50, 0));
        st.round = 8;
        assert!(crate::campaign::closing(&st, 0, 0));
    }
}

#[test]
fn master_dials_ignore_commitments_timing_and_game_identity() {
    use crate::{Decision, Pilot};
    use icewing_core::state::{PendingRoll, RollSpec};
    let mut st = GameState::new(Default::default());
    let dial = [ONE, TWO, FIVE, LEFT, Maneuver::bank(Direction::Right, 2)];
    squad(
        &mut st,
        ME,
        &[Pose::new(0, -195_000, 0), Pose::new(98_000, -185_000, 0)],
        &dial,
    );
    squad(
        &mut st,
        FOE,
        &[
            Pose::new(40_000, 230_000, 180_000),
            Pose::new(-95_000, 230_000, 180_000),
        ],
        &dial,
    );
    st.phase = Phase::Planning;
    st.round = 3;
    let decide = |st: &GameState| {
        let mut pilot = Pilot::new(Level::Master, vec![]);
        let d = pilot.decide(st, ME);
        assert!(matches!(d, Some(Decision::CommitDial(1, _))));
        (pilot.plan, pilot.outlook)
    };
    let expected = decide(&st);
    assert_eq!(expected.0.len(), 2);
    assert_eq!(expected.1.lines.len(), 6);
    for seed in [2, 17, 194] {
        st.game_id.0 = [seed; 16];
        st.seq += 17;
        for id in [3, 4] {
            st.dials.insert(
                id,
                Dial {
                    owner: FOE,
                    commit: [seed; 32],
                    revealed: None,
                    executed: false,
                    shown: None,
                },
            );
        }
        let before = st.clone();
        assert_eq!(decide(&st), expected);
        assert_eq!(before, st);
    }
    st.rolls.insert(
        1,
        PendingRoll {
            owner: FOE,
            spec: RollSpec::FirstPlayer,
            commit: [1; 32],
            contribution: Some([10; 32]),
        },
    );
    let mut pilot = Pilot::new(Level::Master, vec![]);
    assert_eq!(pilot.decide(&st, ME), None);
    assert!(pilot.plan.is_empty());
}

#[test]
fn master_moves_the_front_ship_first_in_a_congested_lane() {
    let mut st = GameState::new(Default::default());
    squad(
        &mut st,
        ME,
        &[
            Pose::default(),
            Pose::new(0, 80_000, 0),
            Pose::new(0, 160_000, 0),
        ],
        &[ONE],
    );
    st.phase = Phase::Activation;
    let plan = [(1, ONE), (2, ONE), (3, ONE)];
    assert_eq!(clear_lane(&st, &plan, 1, [2, 3].into_iter()), 3);
    assert_eq!(clear_lane(&st, &plan, 1, [2].into_iter()), 1);
    assert_eq!(clear_lane(&st, &plan[..1], 1, [2, 3].into_iter()), 1);
}

#[test]
fn master_second_dial_obeys_red_stress_and_the_mat_edge() {
    let mut st = GameState::new(Default::default());
    squad(&mut st, ME, &[Pose::new(0, 220_000, 0)], &[ONE, LEFT, FIVE]);
    st.ships.get_mut(&1).unwrap().card.as_mut().unwrap().dial[1].difficulty = Difficulty::Red;
    let mut board = Board {
        state: &st,
        projection: None,
        obstacles: vec![],
        goals: vec![],
        level: Level::Master,
    };
    let craft = board.craft(1, &st.ships[&1]);
    let turn = craft.paths.iter().find(|p| p.dial == LEFT).unwrap();
    assert!(turn.exits.iter().any(|e| e.dial == ONE && !e.action));
    assert!(!turn.exits.iter().any(|e| e.dial == LEFT));
    let forward = craft.paths.iter().find(|p| p.dial == ONE).unwrap();
    assert!(forward.exits.iter().any(|e| e.dial == LEFT));
    assert!(!forward.exits.iter().any(|e| e.dial == FIVE));
}

fn last_dash(y: i32) -> GameState {
    let mut st = GameState::new(Default::default());
    squad(&mut st, ME, &[Pose::new(0, -415_000, 0)], &[ONE, FIVE]);
    squad(&mut st, FOE, &[Pose::new(385_000, 275_000, 0)], &[ONE]);
    apply(
        &mut st,
        FOE,
        &Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        },
    )
    .unwrap();
    st.obstacles.tokens.push(rules::obstacle::Token {
        id: 10001,
        owner: ME,
        xws: "coreasteroid0".into(),
        pose: Some(Pose::new(0, y, 0)),
        placed_by: Some(ME.into()),
    });
    st.phase = Phase::Planning;
    st.round = mission::LAST_ROUND;
    st
}

fn dash(st: &GameState) -> Path {
    let mut board = Board {
        state: st,
        projection: None,
        obstacles: rules::obstacles(st),
        goals: vec![],
        level: Level::Master,
    };
    board
        .craft(1, &st.ships[&1])
        .paths
        .into_iter()
        .find(|p| p.dial == FIVE)
        .unwrap()
}

#[test]
fn master_lands_on_an_asteroid_for_a_winning_satellite_but_avoids_certain_death() {
    let mut st = last_dash(-175_000);
    let before = st.clone();
    let path = dash(&st);
    assert!(!path.action && path.hazard.blocks == [true, true]);
    assert_eq!(path.hazard.survival(&st.ships[&1]), 1.);
    assert_eq!(plan(&st, ME, Level::Master), [(1, FIVE)]);
    assert_eq!(st, before);
    st.ships
        .get_mut(&1)
        .unwrap()
        .counters
        .insert(Counter::Hull, 2);
    assert_eq!(dash(&st).hazard.survival(&st.ships[&1]), 0.5);
    st.ships
        .get_mut(&1)
        .unwrap()
        .counters
        .insert(Counter::Hull, 1);
    assert_eq!(dash(&st).hazard.survival(&st.ships[&1]), 0.);
    assert_eq!(plan(&st, ME, Level::Master), [(1, ONE)]);
}

#[test]
fn obstacle_crossing_keeps_the_shot_and_distinguishes_stress_strain_and_damage() {
    let mut st = last_dash(-265_000);
    let p = dash(&st);
    assert!(p.action && p.hazard.blocks == [false, false]);
    let mut damage = vec![];
    p.hazard.damage(|n, prob| damage.push((n, prob)));
    assert_eq!(damage, [(1, 0.5), (2, 0.5)]);
    st.obstacles.tokens[0].xws = "pomdebris1".into();
    let p = dash(&st);
    assert!(!p.action && p.hazard.blocks == [false, false]);
    assert_eq!(
        (p.hazard.stress, p.hazard.guaranteed, p.hazard.rolls),
        (1, 0, 1)
    );
    st.obstacles.tokens[0].xws = "gascloud1".into();
    let p = dash(&st);
    assert!(p.action && p.hazard.strained && p.hazard.locks_broken);
    assert_eq!((p.hazard.guaranteed, p.hazard.rolls), (0, 0));
}

#[test]
fn live_projection_resolves_a_new_blocker_and_only_uses_public_dial_faces() {
    let mut st = GameState::new(Default::default());
    squad(&mut st, ME, &[Pose::new(0, 80_000, 0)], &[ONE]);
    squad(&mut st, FOE, &[Pose::default()], &[ONE, FIVE]);
    st.phase = Phase::Activation;
    st.ships.get_mut(&1).unwrap().activated = true;
    let guess = [(2, ONE)];
    let predict = |st: &GameState| {
        let mut table = st.clone();
        Outlook::project(&mut table, 1, &guess);
        assert_eq!(table.ships[&1], st.ships[&1]);
        table.ships[&2].pose
    };
    let blocked = rules::resolve_ship_move(&st, 2, ONE).unwrap();
    assert_eq!(blocked.bumped, [1]);
    assert_eq!(predict(&st), blocked.pose);
    // The blocker barrel-rolls clear before the next ship moves.
    st.ships.get_mut(&1).unwrap().pose.x = 80_000;
    for seed in [3, 92] {
        st.dials.insert(
            2,
            Dial {
                owner: FOE,
                commit: [seed; 32],
                revealed: None,
                executed: false,
                shown: None,
            },
        );
        assert_eq!(
            predict(&st),
            final_pose(Pose::default(), ONE, BaseSize::Small).unwrap()
        );
    }
    st.dials.get_mut(&2).unwrap().revealed = Some(FIVE);
    assert_eq!(
        predict(&st),
        final_pose(Pose::default(), FIVE, BaseSize::Small).unwrap()
    );
}
