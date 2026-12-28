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
    // Brak innego statku, przeszkód, urządzeń, amunicji i Mocy.
    assert_eq!(rules::available_actions(&g.s, 1), [entry(Focus, White)]);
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
