use super::*;
use crate::geometry::{ManeuverExtra as Extra, MoveKind, RollOffset, final_pose};

const START: Pose = Pose::new(0, -160_000, 0);
const TALLON: Maneuver = Maneuver::turn(Direction::Right, 2).with_extra(Extra::Talon);

fn prepared(m: Maneuver, difficulty: Difficulty, blocker: Option<Pose>) -> G {
    let mut c = ship(1, &[]);
    c.dial.push(DialManeuver {
        maneuver: m,
        difficulty,
    });
    let mut g = G::new();
    g.squad_of(HOST, vec![c]);
    g.place(1, START);
    if let Some(pose) = blocker {
        g.squad(GUEST, &[4]);
        g.place(2, pose);
    }
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    g.dial(1, m);
    let reveal = g.reveal_action(1);
    legal(&mut g, reveal);
    g
}

fn execute(offset: RollOffset) -> Action {
    Action::ExecuteTallon { ship: 1, offset }
}

#[test]
fn tallon_choices_keep_the_revealed_dial_difficulty_undo_and_replay() {
    for dial in [TALLON, TALLON.mirrored()] {
        let mut g = prepared(dial, Difficulty::Red, None);
        let before = g.s.dials[&1];
        let mut poses = Vec::new();
        for offset in [
            RollOffset::Forward,
            RollOffset::Center,
            RollOffset::Backward,
        ] {
            let m = dial.with_tallon_offset(offset);
            assert_eq!(m.on_dial(), dial);
            assert_eq!(g.err(GUEST, execute(offset)), ActionError::NotOwner(1));
            let events = legal(&mut g, execute(offset));
            let pose = final_pose(START, m, BaseSize::Small).unwrap();
            assert!(!poses.contains(&pose));
            poses.push(pose);
            assert_eq!(g.s.ships[&1].pose, pose);
            assert!(events.iter().any(|e| matches!(e, Event::Moved {
                kind: MoveKind::Full, maneuver: Some(run), ..
            } if run.maneuver == m && run.difficulty == Difficulty::Red)));
            assert_eq!(g.tok(1, Token::Stress), 1);
            assert_eq!(g.s.dials[&1].revealed, Some(dial));
            assert!(g.s.dials[&1].executed);
            refused(&g, execute(offset));
            g.ok(GUEST, Action::Chat { text: "ok".into() });
            assert!(g.undo(HOST));
            g.sec[0].prune(&g.s);
            assert_eq!(g.s.dials[&1], before);
            assert_eq!(g.s.ships[&1].pose, START);
            assert_eq!(g.tok(1, Token::Stress), 0);
            assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
        }
        assert!(g.undo(HOST));
        g.sec[0].prune(&g.s);
        assert!(
            matches!(g.reveal_action(1), Action::DialReveal { maneuver, .. } if maneuver == dial)
        );
    }
}

#[test]
fn tallon_requires_a_free_position_unless_all_three_overlap() {
    let center = final_pose(START, TALLON, BaseSize::Small).unwrap();
    let mut g = prepared(
        TALLON,
        Difficulty::White,
        Some(Pose {
            // 38 mm w środku, 48 mm z przodu. Przy 45 mm nachodzą
            // na siebie jeszcze prowadnice obu małych podstawek.
            y: center.y + 38_000,
            ..center
        }),
    );
    assert_eq!(
        g.rule(HOST, execute(RollOffset::Center)),
        RuleError::TallonOverlap
    );
    // Starszy klient znał tylko środek. Odtworzenie takiego wpisu ma
    // zachować częściowy skręt, lecz nowa próba wymaga wolnego ustawienia.
    let old = Action::ExecuteManeuver {
        ship: 1,
        maneuver: TALLON,
    };
    assert_eq!(g.rule(HOST, old.clone()), RuleError::TallonOverlap);
    let mut previous = g.s.clone();
    crate::reducer::reduce_with_rules(&mut previous, HOST, &old, false).unwrap();
    let entry = LogEntry {
        seq: previous.seq,
        actor: HOST,
        action: old,
        hash_after: state_hash(&previous),
    };
    let save = SaveFile::new(g.s.clone(), vec![entry]);
    assert_eq!(save.checked_restore().unwrap(), previous);
    assert_eq!(
        g.rule(HOST, execute(RollOffset::Backward)),
        RuleError::TallonOverlap
    );
    let events = legal(&mut g, execute(RollOffset::Forward));
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Moved {
            kind: MoveKind::Full,
            ..
        }
    )));
    let mut g = prepared(TALLON, Difficulty::White, Some(center));
    let events = legal(&mut g, execute(RollOffset::Center));
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Moved {
            kind: MoveKind::Partial { .. },
            ..
        }
    )));
}

#[test]
fn tallon_from_a_card_keeps_the_turn_on_the_dial_and_uses_the_adjusted_color() {
    let turn = TALLON.with_extra(Extra::None);
    let mut c = ship(1, &[]);
    c.dial.push(DialManeuver {
        maneuver: turn,
        difficulty: Difficulty::White,
    });
    c.program = ron::from_str(r#"(abilities: [(
        label: "Winged Reversal", when: Event(DialRevealed, This),
        steps: [Timed(hook: ManeuverSwap(Talon, None), value: 1, who: This, until: ManeuverExecuted)],
    )])"#).unwrap();
    let mut g = G::new();
    g.squad_of(HOST, vec![c]);
    g.place(1, START);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    g.dial(1, turn);
    g.reveal(1);
    legal(
        &mut g,
        Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Pilot,
            ability: 0,
        },
    );
    legal(&mut g, execute(RollOffset::Forward));
    assert_eq!(g.s.dials[&1].revealed, Some(turn));
    assert_eq!(g.tok(1, Token::Stress), 1);
    let aligned = TALLON.with_tallon_offset(RollOffset::Forward);
    assert_eq!(
        g.s.ships[&1].pose,
        final_pose(START, aligned, BaseSize::Small).unwrap()
    );
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn tallon_cannot_replace_a_turn_or_override_ion_and_stress() {
    let g = prepared(TALLON.with_extra(Extra::None), Difficulty::White, None);
    refused(&g, execute(RollOffset::Forward));
    for token in [Token::Ion, Token::Stress] {
        let mut g = prepared(TALLON, Difficulty::Red, None);
        g.give(1, token, 1);
        assert!(rules::tallon_run(&g.s, 1).is_none());
        refused(&g, execute(RollOffset::Backward));
        legal(
            &mut g,
            Action::ExecuteManeuver {
                ship: 1,
                maneuver: TALLON,
            },
        );
    }
}

#[test]
fn tallon_from_rear_guides_uses_the_shuttles_dial_and_can_be_undone() {
    let mut carrier = card(4);
    carrier.size = BaseSize::Large;
    carrier.ship.xws = "vcx100lightfreighter".into();
    carrier.upgrades.push(upgrade("ghost", 0, 0, false));
    let mut shuttle = ship(2, &[]);
    shuttle.ship.xws = "attackshuttle".into();
    shuttle.dial.push(DialManeuver {
        maneuver: TALLON,
        difficulty: Difficulty::Red,
    });
    let mut g = G::new();
    g.squad_of(HOST, vec![carrier, shuttle]);
    g.squad(GUEST, &[5]);
    g.place(1, Pose::default());
    g.place(2, Pose::new(0, -60_000, 0));
    g.place(3, Pose::new(0, 250_000, 180_000));
    g.ok(
        HOST,
        Action::Dock {
            ship: 2,
            carrier: 1,
        },
    );
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::System,
            round: 1,
        },
    );
    let before = g.s.clone();
    let maneuver = TALLON.with_tallon_offset(RollOffset::Backward);
    legal(
        &mut g,
        Action::Deploy {
            ship: 2,
            rear: true,
            maneuver,
        },
    );
    let from = Pose::new(0, -20_000, 180_000);
    assert_eq!(
        g.s.ships[&2].pose,
        final_pose(from, maneuver, BaseSize::Small).unwrap()
    );
    assert_eq!(g.tok(2, Token::Stress), 1);
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn tallon_slam_keeps_action_color_and_applies_red_dial_entry() {
    let mut c = ship(1, &[ActionKind::Slam]);
    let m = Maneuver { speed: 1, ..TALLON };
    c.dial.push(DialManeuver {
        maneuver: m,
        difficulty: Difficulty::Red,
    });
    let mut g = fixture(vec![c]);
    g.activate(1);
    let before = g.s.ships[&1].pose;
    let aligned = m.with_tallon_offset(RollOffset::Backward);
    legal(&mut g, perform(1, ShipAction::Slam(aligned)));
    assert_eq!(
        g.s.ships[&1].pose,
        final_pose(before, aligned, BaseSize::Small).unwrap()
    );
    assert_eq!(g.tok(1, Token::Stress), 1);
    assert_eq!(g.tok(1, Token::Disarm), 1);
    assert!(g.undo(HOST));
    assert_eq!(g.s.ships[&1].pose, before);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}
