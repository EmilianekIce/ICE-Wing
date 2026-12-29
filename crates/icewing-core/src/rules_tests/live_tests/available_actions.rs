//! Widoczność ikon przed i po akcji oraz w oknach przyznawanych przez karty.
use super::*;
use crate::geometry::{Bearing, RollOffset, Slant};
use crate::state::ActionKind::{BarrelRoll, Boost, Coordinate, Evade, Focus, Jam, Lock, Reload};
use Difficulty::{Purple, Red, White};

fn entry(kind: ActionKind, color: Difficulty) -> BarEntry {
    BarEntry {
        kind: kind.into(),
        color,
        linked: false,
    }
}

fn roll() -> ActionMove {
    ActionMove::BarrelRoll {
        direction: Direction::Left,
        length: 1,
        offset: RollOffset::Center,
    }
}

#[test]
fn linked_action_after_a_grant_keeps_the_maneuver_and_regular_action_open() {
    use crate::signal::CardSlot;
    use crate::state::ActionKind::Calculate;
    let mut c = ship(1, &[]);
    let linked = |kind| BarEntry {
        linked: true,
        ..entry(kind, White)
    };
    c.bar = Some(vec![
        entry(Focus, White),
        linked(Evade),
        entry(Evade, White),
        linked(Calculate),
        entry(Boost, White),
        linked(Calculate),
        entry(BarrelRoll, White),
    ]);
    c.program = ron::from_str(r#"(abilities: [
        (label: "Free focus", when: Event(ManeuverExecuted, This),
            steps: [GrantAction(who: This, filter: Kinds([Focus]), color: Some(White))]),
        (label: "Free boost", when: Event(ManeuverExecuted, This),
            steps: [GrantAction(who: This, filter: Kinds([Boost]), color: Some(White))]),
        (label: "After evade", when: Event(ActionPerformed, This), cond: EvAction(kind: Some(Evade)),
            steps: [Gain(This, Focus, N(1))]),
    ])"#).unwrap();
    let click = |ability| Action::UseCardAbility {
        ship: 1,
        card: CardSlot::Pilot,
        ability,
    };
    let mut g = fixture(vec![c]);
    g.activate(1);
    legal(&mut g, click(0));
    legal(&mut g, perform(1, ShipAction::Focus));
    assert_eq!(rules::action_required(&g.s), Some(1));
    assert!(rules::available_actions(&g.s, 1).contains(&linked(Evade)));
    let before = g.s.clone();
    legal(&mut g, perform(1, ShipAction::Evade));
    assert_eq!(rules::action_required(&g.s), Some(1));
    refused(&g, perform(1, ShipAction::Calculate));
    legal(&mut g, Action::Undo);
    assert_eq!(g.s.abilities, before.abilities);
    assert_eq!(g.s.activation, before.activation);
    assert_eq!(g.s.ships, before.ships);
    legal(&mut g, perform(1, ShipAction::Evade));
    legal(&mut g, click(2));
    assert_eq!(g.tok(1, Token::Focus), 2);
    refused(&g, click(0));
    legal(&mut g, click(1));
    legal(
        &mut g,
        perform(
            1,
            ShipAction::Reposition(ActionMove::Boost {
                bearing: Bearing::Straight,
                direction: None,
                speed: 1,
            }),
        ),
    );
    assert!(rules::available_actions(&g.s, 1).contains(&linked(Calculate)));
    legal(&mut g, perform(1, ShipAction::Calculate));
    assert_eq!(rules::action_required(&g.s), Some(1));
    legal(&mut g, perform(1, ShipAction::Reposition(roll())));
    assert_eq!(rules::action_required(&g.s), None);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn skipping_the_regular_step_still_allows_a_link_from_a_card_action() {
    let mut c = ship(1, &[]);
    let linked = BarEntry {
        linked: true,
        ..entry(Evade, White)
    };
    c.bar = Some(vec![entry(Focus, White), linked, entry(BarrelRoll, White)]);
    c.program = ron::from_str(
        r#"(passives: [(hook: SkipActionStep)], abilities: [
        (label: "Free focus", when: Event(ManeuverExecuted, This),
            steps: [GrantAction(who: This, filter: Kinds([Focus]), color: Some(White))]),
    ])"#,
    )
    .unwrap();
    let mut g = fixture(vec![c]);
    g.activate(1);
    assert_eq!(rules::action_required(&g.s), None);
    refused(&g, perform(1, ShipAction::Focus));
    legal(
        &mut g,
        Action::UseCardAbility {
            ship: 1,
            card: crate::signal::CardSlot::Pilot,
            ability: 0,
        },
    );
    legal(&mut g, perform(1, ShipAction::Focus));
    assert_eq!(rules::available_actions(&g.s, 1), [linked]);
    legal(&mut g, perform(1, ShipAction::Evade));
    refused(&g, perform(1, ShipAction::Reposition(roll())));
    assert_eq!(rules::action_required(&g.s), None);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn linked_coordinate_keeps_both_ships_reactions_and_round_trips_the_snapshot() {
    let linked = |kind| BarEntry {
        linked: true,
        ..entry(kind, White)
    };
    let mut sender = ship(1, &[]);
    sender.bar = Some(vec![
        entry(Focus, White),
        linked(Coordinate),
        entry(Evade, White),
    ]);
    sender.program = ron::from_str(
        r#"(abilities: [
        (label: "Free focus", when: Event(ManeuverExecuted, This),
            steps: [GrantAction(who: This, filter: Kinds([Focus]), color: Some(White))]),
        (label: "After coordinate", when: Event(ActionPerformed, This),
            cond: EvAction(kind: Some(Coordinate)), steps: [Gain(This, Focus, N(1))]),
    ])"#,
    )
    .unwrap();
    let mut recipient = ship(2, &[]);
    recipient.bar = Some(vec![
        entry(Focus, White),
        linked(Evade),
        entry(BarrelRoll, White),
    ]);
    let mut g = fixture(vec![sender, recipient]);
    g.activate(1);
    let click = |ability| Action::UseCardAbility {
        ship: 1,
        card: crate::signal::CardSlot::Pilot,
        ability,
    };
    legal(&mut g, click(0));
    legal(&mut g, perform(1, ShipAction::Focus));
    legal(&mut g, perform(1, ShipAction::Coordinate { target: 2 }));
    assert_eq!(rules::coordinate_action(&g.s), Some((1, 2)));
    let snapshot: GameState = postcard::from_bytes(&postcard::to_stdvec(&g.s).unwrap()).unwrap();
    assert_eq!(snapshot, g.s);
    let cursor = g.log.len();
    legal(&mut g, perform(2, ShipAction::Focus));
    assert_eq!(rules::coordinate_action(&g.s), None);
    assert_eq!(rules::available_actions(&g.s, 2), [linked(Evade)]);
    legal(&mut g, perform(2, ShipAction::Evade));
    g.ok(GUEST, Action::Chat { text: "ok".into() });
    legal(&mut g, Action::Undo);
    assert_eq!(rules::available_actions(&g.s, 2), [linked(Evade)]);
    legal(&mut g, perform(2, ShipAction::Evade));
    refused(&g, perform(2, ShipAction::Reposition(roll())));
    legal(&mut g, click(1));
    assert_eq!(g.tok(1, Token::Focus), 2);
    assert_eq!(rules::action_required(&g.s), Some(1));
    legal(&mut g, perform(1, ShipAction::Evade));
    assert_eq!(rules::action_required(&g.s), None);
    let save = crate::SaveFile::new(snapshot, g.log[cursor..].to_vec());
    assert_eq!(save.checked_restore().unwrap(), g.s);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn linked_action_cannot_start_a_second_link_after_a_regular_action() {
    let mut c = ship(1, &[]);
    c.bar = Some(vec![
        entry(Focus, White),
        BarEntry {
            linked: true,
            ..entry(BarrelRoll, White)
        },
        entry(BarrelRoll, White),
        BarEntry {
            linked: true,
            ..entry(Evade, Red)
        },
    ]);
    let mut g = fixture(vec![c]);
    g.activate(1);
    legal(&mut g, perform(1, ShipAction::Focus));
    legal(&mut g, perform(1, ShipAction::Reposition(roll())));
    assert!(rules::available_actions(&g.s, 1).is_empty());
    refused(
        &g,
        Action::PerformAction {
            ship: 1,
            action: ShipAction::Evade,
            difficulty: Red,
        },
    );
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn user_barrel_roll_leaves_only_the_red_link_and_undo_restores_the_bar() {
    let mut c = ship(1, &[]);
    let barrel = entry(BarrelRoll, White);
    let focus = entry(Focus, White);
    let linked = BarEntry {
        linked: true,
        ..entry(Focus, Red)
    };
    c.bar = Some(vec![
        barrel,
        linked,
        focus,
        barrel,
        linked,
        entry(Evade, White),
    ]);
    let mut g = fixture(vec![c]);
    assert!(rules::available_actions(&g.s, 1).is_empty());
    g.activate(1);
    let initial = [barrel, focus, entry(Evade, White)];
    assert_eq!(rules::available_actions(&g.s, 1), initial);
    legal(&mut g, perform(1, ShipAction::Reposition(roll())));
    assert_eq!(rules::available_actions(&g.s, 1), [linked]);
    refused(&g, perform(1, ShipAction::Focus));
    legal(
        &mut g,
        Action::PerformAction {
            ship: 1,
            action: ShipAction::Focus,
            difficulty: Red,
        },
    );
    assert_eq!(g.tok(1, Token::Stress), 1);
    assert!(rules::available_actions(&g.s, 1).is_empty());
    legal(&mut g, Action::Undo);
    assert_eq!(rules::available_actions(&g.s, 1), [linked]);
    legal(&mut g, Action::Undo);
    assert_eq!(rules::available_actions(&g.s, 1), initial);
    legal(&mut g, Action::SkipAction { ship: 1 });
    assert!(rules::available_actions(&g.s, 1).is_empty());
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn action_bar_allows_blocked_roll_attempt_but_not_its_link() {
    let mut c = ship(1, &[BarrelRoll]);
    c.bar.as_mut().unwrap().push(BarEntry {
        linked: true,
        ..entry(Focus, Red)
    });
    let mut g = G::new();
    g.squad_of(HOST, vec![c]);
    g.squad(GUEST, &[4, 5]);
    g.place(1, Pose::new(0, -160_000, 0));
    // Wszystkie wyrównania po obu stronach są zajęte.
    g.place(2, Pose::new(-80_000, -80_000, 180_000));
    g.place(3, Pose::new(80_000, -80_000, 180_000));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    g.dial(1, STRAIGHT);
    g.activate(1);
    let before = g.s.ships[&1].pose;
    assert_eq!(
        rules::available_actions(&g.s, 1),
        [entry(BarrelRoll, White)]
    );
    legal(&mut g, perform(1, ShipAction::Reposition(roll())));
    assert_eq!(g.s.ships[&1].pose, before);
    assert!(rules::available_actions(&g.s, 1).is_empty());
}

#[test]
fn action_bar_requires_targets_and_costs_and_respects_coordination() {
    let mut c = ship(1, &[Lock, Jam, Coordinate, Reload, Focus]);
    c.bar.as_mut().unwrap().push(entry(Evade, Purple));
    let mut g = fixture(vec![c.clone()]);
    g.activate(1);
    // Nawet bez odbiorcy wolno spróbować koordynacji.
    assert_eq!(
        rules::available_actions(&g.s, 1),
        [entry(Coordinate, White), entry(Focus, White)]
    );
    c.force = 1;
    let mut g = fixture(vec![c, ship(2, &[Focus, Evade])]);
    g.activate(1);
    assert_eq!(
        rules::available_actions(&g.s, 1),
        [
            entry(Lock, White),
            entry(Coordinate, White),
            entry(Focus, White),
            entry(Evade, Purple),
        ]
    );
    assert!(rules::available_actions(&g.s, 2).is_empty());
    legal(&mut g, perform(1, ShipAction::Coordinate { target: 2 }));
    assert!(rules::available_actions(&g.s, 1).is_empty());
    assert_eq!(
        rules::available_actions(&g.s, 2),
        [entry(Focus, White), entry(Evade, White)]
    );
    legal(&mut g, perform(2, ShipAction::Focus));
    assert!(rules::available_actions(&g.s, 2).is_empty());
    g.activate(2);
    assert_eq!(rules::available_actions(&g.s, 2), [entry(Evade, White)]);
}

#[test]
fn coordinate_without_a_target_spends_the_action_and_color_but_never_grants_a_link() {
    for difficulty in [White, Red, Purple] {
        let mut c = ship(1, &[]);
        c.force = 1;
        c.bar = Some(vec![
            entry(Coordinate, difficulty),
            BarEntry {
                linked: true,
                ..entry(Focus, White)
            },
            entry(Evade, White),
        ]);
        let mut g = fixture(vec![c]);
        g.activate(1);
        let attempt = Action::PerformAction {
            ship: 1,
            action: ShipAction::CoordinateNoTarget,
            difficulty,
        };
        let before = g.s.clone();
        let events = legal(&mut g, attempt.clone());
        assert!(events.contains(&Event::ActionFailed {
            ship: 1,
            action: ShipAction::CoordinateNoTarget,
            difficulty,
        }));
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, Event::ActionPerformed { .. }))
        );
        assert!(g.s.ships[&1].actions.contains(&Coordinate));
        assert_eq!(g.tok(1, Token::Stress), u16::from(difficulty == Red));
        assert_eq!(g.cnt(1, Counter::Force), u16::from(difficulty != Purple));
        assert_eq!(rules::action_required(&g.s), None);
        assert!(rules::available_actions(&g.s, 1).is_empty());
        refused(&g, attempt);
        refused(&g, perform(1, ShipAction::Focus));
        refused(&g, perform(1, ShipAction::Evade));
        g.ok(GUEST, Action::Chat { text: "ok".into() });
        assert!(g.undo(HOST));
        assert_eq!(g.s.ships, before.ships);
        assert_eq!(g.s.activation, before.activation);
        assert_eq!(g.s.abilities, before.abilities);
        assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    }
}

#[test]
fn coordinate_cannot_claim_failure_when_a_different_ship_is_in_range() {
    let mut g = G::new();
    g.squad_of(
        HOST,
        vec![ship(1, &[Coordinate]), ship(2, &[Focus]), ship(3, &[Evade])],
    );
    g.place(1, Pose::new(0, -80_000, 0));
    g.place(2, Pose::new(240_000, 0, 0));
    g.place(3, Pose::new(-240_001, 0, 0));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    g.dial(1, STRAIGHT);
    g.activate(1);
    assert_eq!(
        g.err(HOST, perform(1, ShipAction::CoordinateNoTarget)),
        ActionError::CoordinateTargetRequired
    );
    assert_eq!(
        g.rule(HOST, perform(1, ShipAction::Coordinate { target: 3 })),
        RuleError::ActionOutOfRange { ship: 1, target: 3 }
    );
    legal(&mut g, perform(1, ShipAction::Coordinate { target: 2 }));
    legal(&mut g, perform(2, ShipAction::Focus));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn action_bar_accounts_for_stress_color_and_passive_exceptions() {
    let mut c = ship(1, &[Focus, Evade, Boost]);
    c.program = ron::from_str(
        r#"(passives: [(hook: WhiteWhileStressed), (hook: ActionColor(Focus, Red)),
            (hook: ForbidAction(Boost))])"#,
    )
    .unwrap();
    let mut g = fixture(vec![c]);
    g.activate(1);
    assert_eq!(
        rules::available_actions(&g.s, 1),
        [entry(Focus, Red), entry(Evade, White)]
    );
    g.give(1, Token::Stress, 1);
    assert_eq!(rules::available_actions(&g.s, 1), [entry(Evade, White)]);
    legal(&mut g, perform(1, ShipAction::Evade));
}

#[test]
fn action_bar_includes_specific_grants_off_bar_and_restricts_templates() {
    let mut c = ship(1, &[Focus, Evade]);
    c.program = ron::from_str(
        r#"(abilities: [(label: "Move", when: Event(ManeuverExecuted, This),
            steps: [GrantAction(who: This, filter: BoostAlong(None), color: Some(Red), even_stressed: true)])])"#,
    ).unwrap();
    let mut g = fixture(vec![c]);
    g.give(1, Token::Stress, 1);
    g.activate(1);
    assert!(rules::available_actions(&g.s, 1).is_empty());
    legal(
        &mut g,
        Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Pilot,
            ability: 0,
        },
    );
    assert_eq!(rules::available_actions(&g.s, 1), [entry(Boost, Red)]);
    let straight = ActionMove::Boost {
        bearing: Bearing::Straight,
        direction: None,
        speed: 1,
    };
    let bank = ActionMove::Boost {
        bearing: Bearing::Bank,
        direction: Some(Direction::Left),
        speed: 1,
    };
    assert!(rules::action_template_allowed(&g.s, 1, straight));
    assert!(!rules::action_template_allowed(&g.s, 1, bank));
    legal(
        &mut g,
        Action::PerformAction {
            ship: 1,
            action: ShipAction::Reposition(straight),
            difficulty: Red,
        },
    );
    assert_eq!(g.tok(1, Token::Stress), 2);
    assert!(rules::available_actions(&g.s, 1).is_empty());
    assert_eq!(rules::action_required(&g.s), Some(1));
}

#[test]
fn action_bar_uses_one_icon_for_straight_and_bank_rolls() {
    let bank = ActionMove::ViperRoll {
        direction: Direction::Left,
        slant: Slant::Forward,
        length: 1,
        offset: RollOffset::Center,
    };
    for (hook, charges, straight_ok, bank_ok) in [
        ("BankBarrelRoll", 0, false, true),
        ("PaidBankBarrelRoll", 0, true, false),
        ("PaidBankBarrelRoll", 1, true, true),
    ] {
        let mut c = ship(1, &[BarrelRoll]);
        c.charges = charges;
        c.program = ron::from_str(&format!("(passives: [(hook: {hook})])")).unwrap();
        let mut g = fixture(vec![c]);
        g.activate(1);
        assert_eq!(
            rules::available_actions(&g.s, 1),
            [entry(BarrelRoll, White)]
        );
        assert_eq!(rules::action_template_allowed(&g.s, 1, roll()), straight_ok);
        assert_eq!(rules::action_template_allowed(&g.s, 1, bank), bank_ok);
        let action = perform(1, ShipAction::Reposition(bank));
        if bank_ok {
            legal(&mut g, action);
            assert_eq!(g.cnt(1, Counter::Charges), 0);
        } else {
            refused(&g, action);
        }
    }
}
