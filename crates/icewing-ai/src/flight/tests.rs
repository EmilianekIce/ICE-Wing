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
    Style::default().plan(st, me, level)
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
