//! Wydrukowany pasek, zdolność pilota i zdolność statku z tej samej paczki XWA.
use std::path::PathBuf;

use PlayerId::{Guest, Host};
use icewing_core::action::{AbilityInput, ShipAction};
use icewing_core::geometry::{ActionMove, Bearing, Direction, ObjectId, Pose};
use icewing_core::signal::CardSlot;
use icewing_core::squad::Difficulty::{self, Red, White};
use icewing_core::state::{ActionKind, Counter, Phase, Token};
use icewing_core::{Action, GameId, GameState, PlayerId, apply, execute, replay, rules};
use icewing_data::{PackData, squad::import};

fn data() -> PackData {
    let path = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    PackData::load(&path).unwrap()
}

fn spawn(st: &mut GameState, data: &PackData, player: PlayerId, list: &str) {
    let (_, imported) = import(list, data, None).unwrap();
    apply(
        st,
        player,
        &Action::SpawnSquad {
            player,
            squad: imported.squad,
        },
    )
    .unwrap();
}

fn card(ship: ObjectId, card: CardSlot, ability: u8) -> Action {
    Action::UseCardAbility {
        ship,
        card,
        ability,
    }
}

fn perform(ship: ObjectId, action: ShipAction, difficulty: Difficulty) -> Action {
    Action::PerformAction {
        ship,
        action,
        difficulty,
    }
}

fn play(st: &mut GameState, action: Action) -> icewing_core::LogEntry {
    rules::validate_live(st, Host, &action).unwrap_or_else(|e| panic!("{action:?}: {e}"));
    let (entry, _) = execute(st, Host, action).unwrap();
    st.validate().unwrap();
    entry
}

#[test]
#[ignore = "wymaga danych efektywnych (ICEWING_EFFECTIVE_DIR)"]
fn pursuit_thrusters_work_for_every_fo_bomber_in_one_system_phase() {
    let data = data();
    let pilots: Vec<_> = data
        .pilots
        .iter()
        .filter(|p| p.ship == "tiesebomber")
        .map(|p| serde_json::json!({"id": p.xws, "ship": p.ship}))
        .collect();
    assert!(pilots.len() >= 7);
    let list = serde_json::json!({"faction": "firstorder", "pilots": pilots});
    let mut setup = GameState::new(GameId([42; 16]));
    spawn(&mut setup, &data, Host, &list.to_string());
    setup.phase = Phase::System;
    for (i, s) in setup.ships.values_mut().enumerate() {
        s.pose = Pose::new((i as i32 - 3) * 100_000, -80_000, 0);
    }

    for direction in [None, Some(Direction::Left), Some(Direction::Right)] {
        let mut st = setup.clone();
        let mut log = vec![];
        for &id in setup.ships.keys() {
            let template = |speed| ActionMove::Boost {
                bearing: if direction.is_some() {
                    Bearing::Bank
                } else {
                    Bearing::Straight
                },
                direction,
                speed,
            };
            let boost = |speed| perform(id, ShipAction::Reposition(template(speed)), White);
            assert!(rules::validate_live(&st, Host, &boost(1)).is_err());
            log.push(play(&mut st, card(id, CardSlot::ShipAbility, 0)));
            let mut menu = st.clone();
            play(
                &mut menu,
                Action::ExecuteActionMove {
                    ship: id,
                    action_move: template(1),
                },
            );
            assert!(rules::validate_live(&st, Host, &boost(2)).is_err());
            assert!(
                rules::validate_live(&st, Host, &perform(id, ShipAction::Focus, White)).is_err()
            );
            log.push(play(&mut st, boost(1)));
            assert_eq!(st, menu);
            let s = &st.ships[&id];
            assert!(s.actions.contains(&ActionKind::Boost), "{}", s.name);
            assert_ne!(s.pose, setup.ships[&id].pose, "{}", s.name);
            assert_eq!(s.token_count(Token::Stress), 0);
            assert!(st.abilities.waiting().is_none());
        }
        assert_eq!(replay(setup.clone(), &log).unwrap(), st);
    }
}

#[test]
#[ignore = "wymaga danych efektywnych (ICEWING_EFFECTIVE_DIR)"]
fn vizier_coordinates_then_thrawn_jams_after_the_target_acts() {
    let data = data();
    let mut st = GameState::new(GameId([43; 16]));
    spawn(
        &mut st,
        &data,
        Host,
        r#"{"faction":"galacticempire","pilots":[
        {"id":"vizier","ship":"tiereaper","upgrades":{"crew":["thrawn-legendsandrelics"]}},
        {"id":"howlrunner","ship":"tielnfighter"}
    ]}"#,
    );
    spawn(
        &mut st,
        &data,
        Guest,
        r#"{"faction":"firstorder","pilots":[{"id":"breach","ship":"tiesebomber"}]}"#,
    );
    st.ships.get_mut(&1).unwrap().pose = Pose::new(0, -100_000, 0);
    st.ships.get_mut(&2).unwrap().pose = Pose::new(90_000, 0, 0);
    st.ships.get_mut(&3).unwrap().pose = Pose::new(-100_000, 0, 180_000);
    st.phase = Phase::Activation;
    let setup = st.clone();
    let mut log = vec![];
    for action in [
        card(1, CardSlot::ShipAbility, 0),
        Action::AbilityInput {
            input: AbilityInput::Option(1),
        },
        card(1, CardSlot::Pilot, 0),
        perform(1, ShipAction::Coordinate { target: 2 }, White),
        perform(2, ShipAction::Focus, White),
    ] {
        log.push(play(&mut st, action));
    }
    assert_eq!(st.ships[&1].token_count(Token::Stress), 0);
    assert_eq!(st.ships[&2].token_count(Token::Focus), 1);
    assert!(rules::validate_live(&st, Host, &perform(2, ShipAction::Evade, White)).is_err());
    log.push(play(&mut st, card(1, CardSlot::Upgrade(0), 2)));
    log.push(play(
        &mut st,
        perform(1, ShipAction::Jam { target: 3 }, Red),
    ));
    assert_eq!(st.ships[&1].token_count(Token::Stress), 1);
    assert_eq!(st.ships[&1].counter(Counter::UpgradeCharges(0)), 0);
    assert_eq!(st.ships[&3].token_count(Token::Jam), 1);
    assert_eq!(replay(setup, &log).unwrap(), st);
}

#[test]
#[ignore = "wymaga danych efektywnych (ICEWING_EFFECTIVE_DIR)"]
fn tactical_officer_adds_white_coordinate_without_removing_the_red_action() {
    use icewing_core::{fair::dial_commit, geometry::Maneuver};
    let mut setup = GameState::new(GameId([45; 16]));
    spawn(
        &mut setup,
        &data(),
        Host,
        include_str!("../../../docs/scripts/uip-ability-action-colors.json"),
    );
    setup.ships.get_mut(&1).unwrap().pose = Pose::new(0, -230_000, 0);
    let maneuver = Maneuver::straight(1);
    let nonce = [0; 32];
    setup.phase = Phase::Planning;
    play(
        &mut setup,
        Action::DialCommit {
            ship: 1,
            commit: dial_commit(&maneuver, &nonce),
        },
    );
    setup.phase = Phase::Activation;
    for (x, action) in [
        (150_000, ShipAction::Coordinate { target: 2 }),
        (350_000, ShipAction::CoordinateNoTarget),
    ] {
        setup.ships.get_mut(&2).unwrap().pose = Pose::new(x, -120_000, 0);
        let mut st = setup.clone();
        let mut log = vec![
            play(
                &mut st,
                Action::DialReveal {
                    ship: 1,
                    maneuver,
                    nonce,
                },
            ),
            play(&mut st, Action::ExecuteManeuver { ship: 1, maneuver }),
        ];
        for color in [Red, White] {
            let colors: Vec<_> = rules::available_actions(&st, 1)
                .into_iter()
                .filter(|e| e.kind == ActionKind::Coordinate.into())
                .map(|e| e.color)
                .collect();
            assert_eq!(colors, [Red, White]);
            log.push(play(&mut st, perform(1, action, color)));
            assert_eq!(
                st.ships[&1].token_count(Token::Stress),
                u16::from(color == Red)
            );
            assert_eq!(rules::action_required(&st), None);
            assert!(rules::available_actions(&st, 1).is_empty());
            assert_eq!(
                rules::coordinate_action(&st),
                (action != ShipAction::CoordinateNoTarget).then_some((1, 2))
            );
            log.push(play(&mut st, Action::Undo));
            assert_eq!(st.ships[&1].token_count(Token::Stress), 0);
        }
        assert_eq!(replay(setup.clone(), &log).unwrap(), st);
    }
}

#[test]
#[ignore = "wymaga danych efektywnych (ICEWING_EFFECTIVE_DIR)"]
fn squad_leader_costs_one_stress_on_both_sides_of_the_range_two_boundary() {
    use icewing_core::{fair::dial_commit, geometry::Maneuver};
    let data = data();
    let mut setup = GameState::new(GameId([44; 16]));
    spawn(
        &mut setup,
        &data,
        Host,
        r#"{"faction":"galacticempire","pilots":[
        {"id":"blacksquadronace","ship":"tielnfighter","upgrades":{"talent":["squadleader"]}},
        {"id":"soontirfel","ship":"tieininterceptor"}
    ]}"#,
    );
    setup.ships.get_mut(&1).unwrap().pose = Pose::new(0, -120_000, 0);
    let maneuver = Maneuver::straight(2);
    let nonce = [0; 32];
    setup.phase = Phase::Planning;
    play(
        &mut setup,
        Action::DialCommit {
            ship: 1,
            commit: dial_commit(&maneuver, &nonce),
        },
    );
    setup.phase = Phase::Activation;
    for (x, in_range) in [(240_000, true), (240_001, false)] {
        setup.ships.get_mut(&2).unwrap().pose = Pose::new(x, 0, 0);
        let mut st = setup.clone();
        let mut log = vec![
            play(
                &mut st,
                Action::DialReveal {
                    ship: 1,
                    maneuver,
                    nonce,
                },
            ),
            play(&mut st, Action::ExecuteManeuver { ship: 1, maneuver }),
        ];
        let coordinates: Vec<_> = rules::available_actions(&st, 1)
            .into_iter()
            .filter(|e| e.kind == ActionKind::Coordinate.into())
            .map(|e| e.color)
            .collect();
        assert_eq!(coordinates, [Red]);
        let action = if in_range {
            ShipAction::Coordinate { target: 2 }
        } else {
            ShipAction::CoordinateNoTarget
        };
        assert!(rules::validate_live(&st, Host, &perform(1, action, White)).is_err());
        log.push(play(&mut st, perform(1, action, Red)));
        assert_eq!(st.ships[&1].token_count(Token::Stress), 1);
        assert_eq!(rules::action_required(&st), None);
        let allowed = rules::available_actions(&st, 2);
        if in_range {
            assert!(allowed.iter().any(|e| e.kind == ActionKind::Focus.into()));
            assert!(!allowed.iter().any(|e| e.kind == ActionKind::Boost.into()));
            log.push(play(&mut st, perform(2, ShipAction::Focus, White)));
            assert_eq!(st.ships[&2].token_count(Token::Focus), 1);
        } else {
            assert!(allowed.is_empty());
            assert!(
                rules::validate_live(&st, Host, &perform(2, ShipAction::Focus, White)).is_err()
            );
        }
        assert!(st.abilities.waiting().is_none());
        assert_eq!(replay(setup.clone(), &log).unwrap(), st);
    }
}
