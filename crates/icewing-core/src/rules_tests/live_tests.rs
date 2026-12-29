//! Po ustawieniu fikstury wszystkie intencje przechodzą przez bramkę zwykłej partii.
use super::*;
use crate::action::ShipAction;
use crate::squad::BarEntry;
use crate::state::ActionKind;

mod available_actions;
mod tallon;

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
fn live_activation_needs_an_action_or_an_explicit_skip_even_at_equal_initiative() {
    let mut g = fixture(vec![
        ship(2, &[ActionKind::Focus]),
        ship(2, &[ActionKind::Focus]),
    ]);
    let skip = Action::SkipAction { ship: 1 };
    refused(&g, skip.clone());
    g.reveal(1);
    let next = g.reveal_action(2);
    refused(&g, next.clone());
    g.activate(1);
    assert_eq!(rules::action_required(&g.s), Some(1));
    let queue = rules::live_queue(&g.s);
    assert!(queue[0].current && !queue[0].done && !queue[1].current);
    refused(&g, next.clone());
    refused(&g, perform(2, ShipAction::Focus));
    refused(&g, Action::SkipAction { ship: 2 });
    assert_eq!(g.err(GUEST, skip.clone()), ActionError::NotOwner(1));
    // Odtwarzanie wcześniejszego zapisu nie wymaga nieistniejącego wówczas kliknięcia.
    rules::validate_live_entry(&g.s, HOST, &next, true).unwrap();
    let before = g.s.clone();
    assert_eq!(
        legal(&mut g, skip.clone()),
        [Event::ActionSkipped { ship: 1 }]
    );
    assert_eq!(rules::action_required(&g.s), None);
    refused(&g, skip);
    refused(&g, perform(1, ShipAction::Focus));
    g.ok(
        GUEST,
        Action::Chat {
            text: "ok".to_owned(),
        },
    );
    assert!(g.undo(HOST));
    assert_eq!(rules::action_required(&g.s), Some(1));
    assert_eq!(before.activation, g.s.activation);
    assert_eq!(before.abilities, g.s.abilities);
    let focus = perform(1, ShipAction::Focus);
    legal(&mut g, focus);
    assert!(rules::live_queue(&g.s)[1].current);
    legal(&mut g, next);
    g.activate(2);
    refused(&g, Action::NextPhase);
    legal(&mut g, Action::SkipAction { ship: 2 });
    legal(&mut g, Action::NextPhase);
    assert_eq!(g.s.phase, Phase::Engagement);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn live_activation_opens_next_mandatory_window_only_after_decision() {
    for pass in [false, true] {
        let mut next = ship(2, &[ActionKind::Evade]);
        next.program = ron::from_str(
            r#"(abilities: [(
                label: "Before activation", when: Window(BeforeActivate), mode: Must,
                limit: PerPhase, steps: [Gain(This, Focus, N(1))],
            )])"#,
        )
        .unwrap();
        let mut g = fixture(vec![ship(1, &[ActionKind::Focus]), next]);
        g.activate(1);
        assert_eq!(g.tok(2, Token::Focus), 0);
        let action = if pass {
            Action::SkipAction { ship: 1 }
        } else {
            perform(1, ShipAction::Focus)
        };
        legal(&mut g, action);
        assert_eq!(g.tok(2, Token::Focus), 1);
        assert!(g.undo(HOST));
        assert_eq!(g.tok(2, Token::Focus), 0);
        assert_eq!(rules::action_required(&g.s), Some(1));
        assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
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
fn coordinate_reaction_survives_the_recipients_action_only_in_new_history() {
    let mut g = fixture(vec![
        ship(1, &[ActionKind::Coordinate]),
        ship(2, &[ActionKind::Focus, ActionKind::Evade]),
    ]);
    g.activate(1);
    legal(&mut g, perform(1, ShipAction::Coordinate { target: 2 }));
    let before = g.s.clone();
    let focus = perform(2, ShipAction::Focus);
    let has_coordinate = |s: &GameState| {
        s.abilities.moments.iter().any(|m| {
            m.subject == 1
                && m.ev == crate::ability::Ev::ActionPerformed
                && matches!(m.action, Some((ActionKind::Coordinate, _)))
        })
    };
    legal(&mut g, focus.clone());
    assert!(has_coordinate(&g.s));
    refused(&g, perform(2, ShipAction::Evade));
    let mut next = g.s.clone();
    crate::apply(&mut next, HOST, &g.reveal_action(2)).unwrap();
    assert!(!has_coordinate(&next));
    legal(&mut g, Action::Undo);
    assert_eq!(g.s.abilities.moments, before.abilities.moments);

    let mut old = before.clone();
    crate::reducer::reduce_with_rules(&mut old, HOST, &focus, true).unwrap();
    assert!(!has_coordinate(&old));
    let saved = LogEntry {
        seq: old.seq,
        actor: HOST,
        action: focus,
        hash_after: state_hash(&old),
    };
    let mut save = crate::SaveFile::new(before, vec![saved]);
    assert!(save.restore().is_err());
    save.legacy_setup_until = old.seq;
    assert_eq!(save.restore().unwrap(), old);
    assert_eq!(save.checked_restore().unwrap(), old);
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
    let template = |speed| ActionMove::Boost {
        bearing: crate::geometry::Bearing::Straight,
        direction: None,
        speed,
    };
    let boost = |speed| perform(3, ShipAction::Reposition(template(speed)));
    refused(&g, boost(1));
    legal(&mut g, perform(1, ShipAction::Coordinate { target: 3 }));
    refused(
        &g,
        Action::ExecuteActionMove {
            ship: 3,
            action_move: template(1),
        },
    );
    refused(&g, boost(2));
    legal(&mut g, boost(1));
    assert!(g.s.abilities.moments.iter().any(|m| m.subject == 1
        && m.ev == crate::ability::Ev::ActionPerformed
        && matches!(m.action, Some((ActionKind::Coordinate, _)))));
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
    refused(&g, Action::SkipAction { ship: 1 });
    assert_eq!(rules::action_required(&g.s), None);
    legal(&mut g, rotate.clone());
    assert_eq!(g.s.ships[&1].turret, rules::TurretFacing::Rear);
    assert_eq!(g.tok(1, Token::Stress), 1);
    refused(&g, rotate);
    // Darmowa akcja z karty nie zastępuje zwykłego kroku. Po czerwonym
    // obrocie statek ma stres i nadal może jawnie zrezygnować.
    assert_eq!(rules::action_required(&g.s), Some(1));
    refused(&g, Action::NextPhase);
    legal(&mut g, Action::SkipAction { ship: 1 });
    legal(&mut g, Action::NextPhase);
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

const PINPOINT: Action = Action::UseCardAbility {
    ship: 1,
    card: CardSlot::ShipAbility,
    ability: 0,
};

fn nantex() -> ShipCard {
    let mut c = ship(2, &[ActionKind::Focus, ActionKind::Evade]);
    c.attacks[0].arc = "Single Turret Arc".into();
    c.ship_program = ron::from_str(
        r#"(passives: [(hook: NoRearTurret)], abilities: [(
            label: "Pinpoint Tractor Array", when: Event(ManeuverExecuted, This),
            cond: Maneuver(full: true), steps: [PinpointTractorArray],
        )])"#,
    )
    .unwrap();
    c
}

#[test]
fn xwa_pinpoint_pays_then_rotates_then_moves_before_other_effects() {
    use rules::TurretFacing::{Front, Left, Rear};
    let mut c = nantex();
    // Obowiązek wyzwolony kosztem karty musi poczekać także na ruch.
    c.program = ron::from_str(
        r#"(abilities: [(
        label: "After tractor", mode: Must, when: Event(TokenGained, This),
        cond: EvToken(Kind(Tractor)), steps: [Gain(This, Calculate, N(1))],
    )])"#,
    )
    .unwrap();
    let mut g = fixture(vec![c]);
    refused(&g, PINPOINT);
    g.activate(1);
    let before = g.s.clone();
    let ev = legal(&mut g, PINPOINT);
    assert!(matches!(
        ev.as_slice(),
        [
            Event::AbilityStarted { .. },
            Event::TokenAdded {
                token: Token::Tractor,
                count: 1,
                ..
            },
            Event::AbilityWaiting { .. },
            ..
        ]
    ));
    assert_eq!(g.tok(1, Token::Tractor), 1);
    assert_eq!(g.s.ships[&1].turret, Front);
    assert!(g.s.ships[&1].actions.is_empty());
    legal(&mut g, Action::Undo);
    assert_eq!(norm(&g.s), norm(&before));
    legal(&mut g, PINPOINT);
    refused(&g, perform(1, ShipAction::Focus));
    refused(&g, perform(1, ShipAction::RotateArc(Front)));
    refused(&g, perform(1, ShipAction::RotateArc(Rear)));
    refused(&g, tractor_choice(1));
    let ev = legal(&mut g, perform(1, ShipAction::RotateArc(Left)));
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::ActionPerformed {
            action: ShipAction::RotateArc(Left),
            difficulty: Difficulty::White,
            ..
        }
    )));
    assert_eq!(g.tok(1, Token::Tractor), 1);
    assert_eq!(g.tok(1, Token::Calculate), 0);
    assert_eq!(g.s.ships[&1].turret, Left);
    assert_eq!(g.s.ships[&1].pose, before.ships[&1].pose);
    refused(&g, perform(1, ShipAction::Focus));
    refused(&g, tractor_choice(8));
    let waiting = g.s.clone();
    let split = g.log.len();
    // Stay, prosto, po trzy wyrównania beczki w lewo i w prawo.
    for (i, (x, y)) in [
        (0, -80),
        (0, 0),
        (-80, -70),
        (80, -70),
        (-80, -80),
        (80, -80),
        (-80, -90),
        (80, -90),
    ]
    .into_iter()
    .enumerate()
    {
        let ev = legal(&mut g, tractor_choice(i as u8));
        assert_eq!(g.s.ships[&1].pose, Pose::new(x * 1000, y * 1000, 0));
        assert_eq!(g.tok(1, Token::Calculate), 1);
        assert_eq!(g.tok(1, Token::Tractor), 1);
        assert_eq!(g.s.abilities.waiting(), None);
        assert!(
            !ev.iter()
                .any(|e| matches!(e, Event::ActionPerformed { .. }))
        );
        assert_eq!(g.s.ships[&1].actions.len(), 1);
        assert!(g.s.ships[&1].actions.contains(&ActionKind::RotateArc));
        legal(&mut g, Action::Undo);
        assert_eq!(norm(&g.s), norm(&waiting));
    }
    let save = SaveFile::new(waiting, g.log[split..].to_vec());
    assert_eq!(
        SaveFile::from_bytes(&save.to_bytes())
            .unwrap()
            .checked_restore()
            .unwrap(),
        g.s
    );
    legal(&mut g, tractor_choice(4));
    legal(&mut g, perform(1, ShipAction::Focus));
    assert_eq!(g.tok(1, Token::Focus), 1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn xwa_pinpoint_remembers_an_earlier_tractor_even_after_removal() {
    let mut g = fixture(vec![nantex()]);
    g.give(1, Token::Tractor, 1);
    g.ok(HOST, tractor_choice(0));
    g.ok(
        HOST,
        Action::RemoveToken {
            ship: 1,
            token: Token::Tractor,
        },
    );
    g.activate(1);
    legal(&mut g, PINPOINT);
    legal(
        &mut g,
        perform(1, ShipAction::RotateArc(rules::TurretFacing::Left)),
    );
    assert_eq!(g.tok(1, Token::Tractor), 1);
    assert_eq!(g.s.abilities.waiting(), None);
    refused(&g, tractor_choice(1));
}

#[test]
fn xwa_pinpoint_boost_cannot_cross_an_asteroid() {
    let mut g = G::new();
    let mut ship = nantex();
    ship.program = ron::from_str("(passives:[(hook:RepositionAcrossObstacles)])").unwrap();
    g.squad_of(HOST, vec![ship]);
    g.squad(GUEST, &[5]);
    g.face_off(160);
    g.setup_obstacles("coreasteroid0", Pose::default());
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    g.dial(1, STRAIGHT);
    g.activate(1);
    legal(&mut g, PINPOINT);
    legal(
        &mut g,
        perform(1, ShipAction::RotateArc(rules::TurretFacing::Left)),
    );
    let previous = g.s.ships[&1].pose;
    let ev = legal(&mut g, tractor_choice(1));
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::Moved {
            kind: crate::geometry::MoveKind::Blocked,
            ..
        }
    )));
    assert_eq!(g.s.ships[&1].pose, previous);
    assert_eq!(g.tok(1, Token::Tractor), 1);
    assert_eq!(g.s.abilities.waiting(), None);
    legal(&mut g, perform(1, ShipAction::Focus));
}

#[test]
fn xwa_pinpoint_new_round_allows_movement_unless_towing() {
    use rules::TurretFacing::{Left, Right};
    for tow in [false, true] {
        let mut g = super::mission_tests::markers(rules::mission::Scenario::Salvage);
        g.squad_of(HOST, vec![nantex()]);
        g.squad(GUEST, &[5]);
        g.face_off(150);
        g.ok(
            HOST,
            Action::SetPhase {
                phase: Phase::Activation,
                round: 2,
            },
        );
        g.dial(1, STRAIGHT);
        g.dial(2, STRAIGHT);
        g.activate(1);
        legal(&mut g, PINPOINT);
        legal(&mut g, perform(1, ShipAction::RotateArc(Left)));
        legal(&mut g, tractor_choice(0));
        if tow {
            legal(&mut g, Action::Tow { ship: 1, cache: 0 });
            assert_eq!(g.s.mission.towing(1), Some(0));
        }
        g.activate(2);
        g.next();
        while let Some(&ship) = g.current().first() {
            g.ok(g.owner(ship), Action::Pass { ship });
        }
        g.next();
        g.next();
        assert_eq!(g.tok(1, Token::Tractor), 0);
        g.dial(1, STRAIGHT);
        g.dial(2, STRAIGHT);
        g.first_player(HOST);
        g.next();
        g.next();
        g.activate(1);
        legal(&mut g, PINPOINT);
        legal(&mut g, perform(1, ShipAction::RotateArc(Right)));
        assert_eq!(g.tok(1, Token::Tractor), 1);
        if tow {
            refused(&g, tractor_choice(4));
        } else {
            legal(&mut g, tractor_choice(4));
        }
        assert_eq!(g.s.abilities.waiting(), None);
    }
}
