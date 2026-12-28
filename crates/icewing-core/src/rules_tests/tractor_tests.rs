//! Gracz przydzielający traktor decyduje o ruchu także na cudzym statku.
use super::*;
use crate::action::{AbilityDeny, AbilityInput};
use crate::rules::ability::Wait;

fn pilot(ship: ObjectId) -> Action {
    Action::UseCardAbility {
        ship,
        card: CardSlot::Pilot,
        ability: 0,
    }
}

fn choice(index: u8) -> Action {
    Action::AbilityInput {
        input: AbilityInput::Option(index),
    }
}

fn expect_choice(g: &G, who: PlayerId, count: usize) {
    let wait = g.s.abilities.runs.last().and_then(|f| f.wait.as_ref());
    assert!(matches!(wait, Some((p, Wait::Option(opts))) if *p == who && opts.len() == count));
}

fn thweek() -> ShipCard {
    let mut thweek = card(4);
    thweek.pilot.xws = "thweek-legendsandrelics".into();
    thweek.program = ron::from_str(
        r#"(abilities: [(label: "Gain tractor", when: Phase(System, During),
            steps: [Gain(This, Tractor, N(1))])])"#,
    )
    .unwrap();
    thweek
}

fn system(y_mm: i32, target: ShipCard) -> G {
    let mut enemy = card(3);
    enemy.program = ron::from_str(
        r#"(abilities: [(label: "Give tractor", when: Phase(System, During), limit: Unlimited,
            targets: [(side: Enemy)], steps: [Gain(Target(0), Tractor, N(1))])])"#,
    )
    .unwrap();
    let mut g = G::new();
    g.squad_of(HOST, vec![target]);
    g.squad_of(GUEST, vec![enemy]);
    g.face_off(y_mm);
    g.next();
    g.dial(1, Maneuver::straight(1));
    g.dial(2, Maneuver::straight(1));
    g.first_player(HOST);
    g.next();
    assert_eq!(g.s.phase, Phase::System);
    g
}

#[test]
fn user_thweek_can_stay_boost_or_roll_without_spending_an_action() {
    let mut g = system(160, thweek());
    let before = g.s.clone();
    g.ok(HOST, pilot(1));
    expect_choice(&g, HOST, 8);
    g.err(HOST, Action::NextPhase);
    g.err(HOST, choice(8));
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
    g.ok(HOST, pilot(1));
    let waiting = g.s.clone();
    let split = g.log.len();
    for (option, x, y) in [(1, 0, -80_000), (4, -80_000, -160_000), (0, 0, -160_000)] {
        rules::validate_live(&g.s, HOST, &choice(option)).unwrap();
        let events = g.ok(HOST, choice(option));
        assert_eq!(g.s.ships[&1].pose, Pose::new(x, y, 0));
        assert_eq!(g.tok(1, Token::Tractor), 1);
        assert!(g.s.ships[&1].actions.is_empty());
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, Event::ActionPerformed { .. }))
        );
        assert!(!g.s.abilities.busy());
        g.err(HOST, choice(1));
        assert!(g.undo(HOST));
        assert_eq!(norm(&g.s), norm(&waiting));
    }
    let save = SaveFile::new(waiting, g.log[split..].to_vec());
    let restored = SaveFile::from_bytes(&save.to_bytes())
        .unwrap()
        .checked_restore()
        .unwrap();
    assert_eq!(restored, g.s);
    g.ok(HOST, choice(5));
    assert_eq!(
        g.err(HOST, pilot(1)),
        ActionError::AbilityDenied {
            reason: AbilityDeny::Limit
        }
    );
    // Po beczce Thweeka kolejny traktor od przeciwnika w tej rundzie
    // zmienia stan żetonów, ale nie daje drugiej decyzji o ruchu.
    enemy_tractor(&mut g);
    assert_eq!(g.tok(1, Token::Tractor), 2);
    assert!(!g.s.abilities.busy());
    g.err(GUEST, choice(1));
    g.next();
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

fn enemy_tractor(g: &mut G) {
    g.ok(GUEST, pilot(2));
    let target = Action::AbilityInput {
        input: AbilityInput::Ships(vec![1]),
    };
    g.ok(GUEST, target);
}

#[test]
fn user_assigner_moves_enemy_ship_then_owner_decides_whether_to_rotate() {
    let mut g = system(160, card(4));
    let source_pose = g.s.ships[&2].pose;
    enemy_tractor(&mut g);
    assert_eq!(g.tok(1, Token::Tractor), 1);
    expect_choice(&g, GUEST, 8);
    let waiting = g.s.clone();
    for option in [0, 1] {
        assert_eq!(
            g.err(HOST, choice(option)),
            ActionError::AbilityDenied {
                reason: AbilityDeny::NotYourInput
            }
        );
    }
    rules::validate_live(&g.s, GUEST, &choice(5)).unwrap();
    g.ok(GUEST, choice(5));
    assert_eq!(g.s.ships[&1].pose, Pose::new(80_000, -160_000, 0));
    assert_eq!(g.s.ships[&2].pose, source_pose);
    assert!(g.s.ships[&1].actions.is_empty());
    assert!(g.s.ships[&2].actions.is_empty());
    expect_choice(&g, HOST, 3);
    g.err(GUEST, choice(1));
    let moved = g.s.clone();
    for (option, heading, stress) in [(0, 0, 0), (1, -90_000, 1), (2, 90_000, 1)] {
        rules::validate_live(&g.s, HOST, &choice(option)).unwrap();
        g.ok(HOST, choice(option));
        assert_eq!(g.s.ships[&1].pose, Pose::new(80_000, -160_000, heading));
        assert_eq!(g.tok(1, Token::Stress), stress);
        assert_eq!(g.tok(2, Token::Stress), 0);
        assert!(!g.s.abilities.busy());
        assert!(g.undo(HOST));
        assert_eq!(norm(&g.s), norm(&moved));
    }
    assert!(g.undo(GUEST));
    assert_eq!(norm(&g.s), norm(&waiting));
    g.ok(GUEST, choice(1));
    expect_choice(&g, HOST, 3);
    g.ok(HOST, choice(0));
    assert_eq!(g.s.ships[&1].pose, Pose::new(0, -80_000, 0));
    assert_eq!(g.s.ships[&2].pose, source_pose);
    assert!(!g.s.abilities.busy());
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn user_enemy_tractor_without_movement_never_offers_a_rotation() {
    // Boost trafiłby dokładnie w środek statku przeciwnika.
    for option in [0, 1] {
        let mut g = system(40, card(4));
        enemy_tractor(&mut g);
        expect_choice(&g, GUEST, 8);
        let events = g.ok(GUEST, choice(option));
        assert_eq!(
            events.iter().any(|e| matches!(
                e,
                Event::Moved {
                    kind: crate::geometry::MoveKind::Blocked,
                    ..
                }
            )),
            option == 1
        );
        assert_eq!(g.s.ships[&1].pose, Pose::new(0, -40_000, 0));
        assert_eq!(g.tok(1, Token::Tractor), 1);
        assert!(!g.s.abilities.busy());
        g.err(HOST, choice(1));
        assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    }
}

#[test]
fn xwa_tractor_only_on_first_threshold_even_if_declined_and_tokens_removed() {
    for (size, threshold) in [
        (BaseSize::Small, 1),
        (BaseSize::Medium, 2),
        (BaseSize::Large, 3),
    ] {
        let mut target = card(4);
        target.size = size;
        let mut g = system(160, target);
        // Pierwsze żetony przydziela właściciel. Decyduje dopiero gracz
        // przydzielający żeton, którym statek osiąga swój próg.
        for count in 1..threshold {
            g.give(1, Token::Tractor, 1);
            assert_eq!(g.tok(1, Token::Tractor), count);
            assert!(!rules::tractored(&g.s.ships[&1]));
            assert!(!g.s.abilities.busy());
        }
        enemy_tractor(&mut g);
        assert_eq!(g.tok(1, Token::Tractor), threshold);
        assert!(rules::tractored(&g.s.ships[&1]));
        expect_choice(&g, GUEST, 8);
        g.ok(GUEST, choice(0));
        enemy_tractor(&mut g);
        assert_eq!(g.tok(1, Token::Tractor), threshold + 1);
        assert!(!g.s.abilities.busy());
        g.err(GUEST, choice(1));
        for _ in 0..=threshold {
            g.ok(
                HOST,
                Action::RemoveToken {
                    ship: 1,
                    token: Token::Tractor,
                },
            );
        }
        assert_eq!(g.tok(1, Token::Tractor), 0);
        for _ in 0..threshold {
            enemy_tractor(&mut g);
            assert!(!g.s.abilities.busy());
        }
        assert!(rules::tractored(&g.s.ships[&1]));
        g.err(GUEST, choice(1));
        assert_eq!(g.s.ships[&1].pose, Pose::new(0, -160_000, 0));
        assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    }
}
