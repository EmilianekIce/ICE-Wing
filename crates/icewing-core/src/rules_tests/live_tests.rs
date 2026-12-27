//! Po ustawieniu fikstury wszystkie intencje przechodzą przez bramkę zwykłej partii.
use super::*;
use crate::action::ShipAction;
use crate::squad::BarEntry;
use crate::state::ActionKind;

const STRAIGHT: Maneuver = Maneuver::straight(1);

fn ship(initiative: u8, kinds: &[ActionKind]) -> ShipCard {
    let mut c = card(initiative);
    c.dial.push(DialManeuver {
        maneuver: STRAIGHT,
        difficulty: Difficulty::White,
    });
    c.bar = Some(
        kinds
            .iter()
            .map(|k| BarEntry {
                kind: (*k).into(),
                color: Difficulty::White,
                linked: false,
            })
            .collect(),
    );
    c
}

fn fixture(ships: Vec<ShipCard>) -> G {
    let mut g = G::new();
    let ids = g.squad_of(HOST, ships);
    g.face_off(160);
    g.next();
    for id in ids {
        g.dial(id, STRAIGHT);
    }
    g.first_player(HOST);
    g.next();
    g.next();
    g
}

fn legal(g: &mut G, a: Action) -> Vec<Event> {
    rules::validate_live(&g.s, HOST, &a).unwrap_or_else(|e| panic!("{a:?}: {e}"));
    g.ok(HOST, a)
}

fn refused(g: &G, a: Action) {
    let hash = state_hash(&g.s);
    assert!(
        rules::validate_live(&g.s, HOST, &a)
            .and_then(|_| rules::check(&g.s, HOST, &a))
            .is_err(),
        "{a:?}"
    );
    assert_eq!(hash, state_hash(&g.s));
}

fn perform(ship: ObjectId, action: ShipAction) -> Action {
    Action::PerformAction {
        ship,
        action,
        difficulty: Difficulty::White,
    }
}

#[test]
fn coordinate_authorizes_one_action_before_normal_activation() {
    let mut g = fixture(vec![
        ship(1, &[ActionKind::Coordinate]),
        ship(2, &[ActionKind::Focus, ActionKind::Evade]),
    ]);
    g.activate(1);
    let focus = perform(2, ShipAction::Focus);
    let evade = perform(2, ShipAction::Evade);
    refused(&g, focus.clone());
    legal(&mut g, perform(1, ShipAction::Coordinate { target: 2 }));
    refused(&g, perform(2, ShipAction::Calculate));
    legal(&mut g, focus.clone());
    refused(&g, evade.clone());
    g.activate(2);
    refused(&g, focus);
    legal(&mut g, evade);
    assert_eq!(g.tok(2, Token::Focus), 1);
    assert_eq!(g.tok(2, Token::Evade), 1);
}

#[test]
fn coordinate_with_restrictions_cannot_be_reopened_after_done() {
    let mut sender = ship(
        1,
        &[ActionKind::Coordinate, ActionKind::Focus, ActionKind::Evade],
    );
    sender.program = ron::from_str(
        r#"(passives:[(hook:CoordinateOwnBar)], abilities:[(
        label:"Restrict",mode:Must,when:Event(ActionPerformed,This),
        cond:EvAction(kind:Some(Coordinate)),steps:[GrantAction(who:EvOther,filter:OnBarOf(This))]
    )])"#,
    )
    .unwrap();
    for pass in [false, true] {
        let recipient = ship(2, &[ActionKind::Focus, ActionKind::Calculate]);
        let mut g = fixture(vec![sender.clone(), recipient]);
        g.activate(1);
        legal(&mut g, perform(1, ShipAction::Coordinate { target: 2 }));
        refused(&g, perform(2, ShipAction::Evade));
        refused(&g, perform(2, ShipAction::Calculate));
        if pass {
            legal(
                &mut g,
                Action::AbilityInput {
                    input: crate::action::AbilityInput::Done,
                },
            );
        } else {
            legal(&mut g, perform(2, ShipAction::Focus));
        }
        refused(&g, perform(2, ShipAction::Focus));
        refused(&g, perform(2, ShipAction::Calculate));
        g.activate(2);
        legal(&mut g, perform(2, ShipAction::Calculate));
        assert_eq!(g.tok(2, Token::Focus), u16::from(!pass));
        assert_eq!(g.tok(2, Token::Calculate), 1);
    }
}

#[test]
fn coordinate_can_grant_a_boost_out_of_initiative_order() {
    let mut g = fixture(vec![
        ship(1, &[ActionKind::Coordinate]),
        ship(2, &[ActionKind::Evade]),
        ship(3, &[ActionKind::Boost]),
    ]);
    g.activate(1);
    let boost = |speed| {
        perform(
            3,
            ShipAction::Reposition(ActionMove::Boost {
                bearing: crate::geometry::Bearing::Straight,
                direction: None,
                speed,
            }),
        )
    };
    refused(&g, boost(1));
    legal(&mut g, perform(1, ShipAction::Coordinate { target: 3 }));
    refused(&g, boost(2));
    legal(&mut g, boost(1));
    assert_eq!(g.current(), vec![2]);
    assert!(!g.s.ships[&3].activated);
}

#[test]
fn timing_and_cost_of_turret_grant_outside_printed_bar() {
    let mut c = ship(2, &[ActionKind::Focus]);
    c.attacks[0].arc = "Single Turret Arc".into();
    c.program = ron::from_str(
        r#"(abilities: [(
        label: "Rotate", when: Event(ManeuverExecuted, This),
        steps: [GrantAction(who: This, filter: Kinds([RotateArc]), color: Some(Red))],
    )])"#,
    )
    .unwrap();
    let mut g = fixture(vec![c]);
    let rotate = Action::RotateTurret {
        ship: 1,
        facing: rules::TurretFacing::Rear,
    };
    g.activate(1);
    refused(&g, rotate.clone());
    legal(
        &mut g,
        Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Pilot,
            ability: 0,
        },
    );
    refused(&g, perform(1, ShipAction::Focus));
    legal(&mut g, rotate.clone());
    assert_eq!(g.s.ships[&1].turret, rules::TurretFacing::Rear);
    assert_eq!(g.tok(1, Token::Stress), 1);
    refused(&g, rotate);
}

#[test]
fn dial_color_comes_from_card_effect_not_maneuver_override() {
    let mut c = ship(2, &[ActionKind::Focus]);
    c.dial[0].difficulty = Difficulty::Red;
    c.force = 1;
    c.program = ron::from_str(
        r#"(abilities: [(
        label: "Reduce maneuver difficulty", when: Event(DialRevealed, Friendly(())),
        cond: Not(Maneuver(speed: Some((0, 0)))), cost: [Force(1)],
        steps: [Timed(hook: DialDifficulty, value: -1, who: Ev, until: ManeuverExecuted)],
    )])"#,
    )
    .unwrap();
    let mut g = fixture(vec![c]);
    g.reveal(1);
    refused(
        &g,
        Action::ExecuteManeuverAs {
            ship: 1,
            maneuver: STRAIGHT,
            difficulty: Difficulty::White,
            keep_red: false,
        },
    );
    legal(
        &mut g,
        Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Pilot,
            ability: 0,
        },
    );
    let ev = legal(
        &mut g,
        Action::ExecuteManeuver {
            ship: 1,
            maneuver: STRAIGHT,
        },
    );
    assert_eq!(run_of(&ev).difficulty, Difficulty::White);
    assert_eq!(g.cnt(1, Counter::Force), 0);
    assert_eq!(g.tok(1, Token::Stress), 0);
}
