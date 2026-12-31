use super::*;
use crate::ability::Ev;
use crate::action::ShipAction;
use crate::fair::{Drawn, draw};
use crate::geometry::obstacle::ObstacleKind;
use crate::geometry::{Bearing, Blocker, MoveKind, Shape, Vec2, resolve_move};
use crate::rules::ability::Wait;
use crate::squad::{BarEntry, BarKind};
use crate::state::{DamageCard, DamageKind, DieColor};

const ROCK: &str = "coreasteroid0";
const DEBRIS: &str = "yt2400debris0";
const GAS: &str = "gascloud1";

fn setup(xws: &str, y: i32, speed: u8, edit: impl FnOnce(&mut ShipCard)) -> (G, ObjectId) {
    let mut g = G::new();
    g.squad_of(
        HOST,
        vec![dial_card(|c| {
            c.dial
                .iter_mut()
                .for_each(|d| d.difficulty = Difficulty::White);
            c.bar = Some(vec![BarEntry {
                kind: BarKind::Slam,
                color: Difficulty::White,
                linked: false,
            }]);
            edit(c);
        })],
    );
    g.squad(GUEST, &[5]);
    g.place(1, Pose::new(0, y * 1000, 0));
    g.place(2, Pose::new(0, 410_000, 180_000));
    let id = g.setup_obstacles(xws, Pose::default());
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    g.dial(1, Maneuver::straight(speed));
    g.reveal(1);
    (g, id)
}

fn perform(action: ShipAction) -> Action {
    Action::PerformAction {
        ship: 1,
        action,
        difficulty: Difficulty::White,
    }
}

fn check_replay(g: &G) {
    let restored = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(restored, g.s);
    assert_eq!(state_hash(&restored), state_hash(&g.s));
    let bytes = SaveFile::new(GameState::new(GAME), g.log.clone()).to_bytes();
    assert_eq!(
        SaveFile::from_bytes(&bytes)
            .unwrap()
            .checked_restore()
            .unwrap(),
        g.s
    );
}

fn red_die() -> RollSpec {
    RollSpec::Ability {
        color: DieColor::Red,
        count: 1,
    }
}

/// Wybierz deterministyczne dane obu graczy dające żądaną ściankę.
/// Sam rzut nadal przechodzi przez commit, wkład i ujawnienie.
fn roll_as(g: &mut G, spec: RollSpec, face: DieFace) {
    for _ in 0..256 {
        let n = g.n + 1;
        if draw(
            GAME,
            g.s.next_roll,
            &spec,
            DieColor::Red,
            &secret(5000 + n),
            &secret(6000 + n),
        ) == Drawn::Faces(vec![face])
        {
            g.fair_roll(HOST, spec);
            return;
        }
        g.n += 1;
    }
    panic!("brak ścianki {face:?}");
}

fn damage(g: &mut G, hits: u8, crits: u8) {
    g.fair_roll(
        HOST,
        RollSpec::Damage {
            ship: 1,
            hits,
            crits,
        },
    );
}

#[test]
fn xwa_asteroid_crossing_suffers_hit_then_owner_rolls_and_keeps_action_step() {
    let (mut g, id) = setup(ROCK, -80, 3, |_| {});
    let moved = g.maneuver(1, Maneuver::straight(3));
    assert!(matches!(&moved[0], Event::Moved { touched, .. } if touched == &[id]));
    let f = g.s.abilities.runs.last().unwrap();
    assert_eq!(f.src.card, CardSlot::Obstacle(ObstacleKind::Asteroid));
    assert!(matches!(
        f.wait,
        Some((
            HOST,
            Wait::Damage {
                ship: 1,
                hits: 1,
                crits: 0,
                ..
            }
        ))
    ));
    assert_eq!(
        g.rule(HOST, perform(ShipAction::Focus)),
        RuleError::Pending { ship: 1 }
    );
    g.err(
        GUEST,
        Action::RollCommit {
            spec: RollSpec::Damage {
                ship: 1,
                hits: 1,
                crits: 0,
            },
            commit: secret(0),
        },
    );
    check_replay(&g);
    damage(&mut g, 1, 0);
    assert_eq!(g.cnt(1, Counter::Hull), 2);
    g.err(
        GUEST,
        Action::RollCommit {
            spec: red_die(),
            commit: secret(1),
        },
    );
    g.err(
        HOST,
        Action::RollCommit {
            spec: RollSpec::Damage {
                ship: 1,
                hits: 1,
                crits: 0,
            },
            commit: secret(2),
        },
    );
    check_replay(&g);
    roll_as(&mut g, red_die(), DieFace::Crit);
    damage(&mut g, 1, 0);
    assert_eq!(g.cnt(1, Counter::Hull), 1);
    assert!(g.s.ships[&1].damage.iter().all(|c| !c.faceup));
    assert!(!g.s.abilities.busy());
    g.ok(HOST, perform(ShipAction::Focus));
    check_replay(&g);
}

#[test]
fn xwa_landing_skips_ordinary_action_but_allows_card_grant_and_exit() {
    let (mut g, _) = setup(ROCK, -120, 2, |c| {
        c.program = ron::from_str(
            r#"(abilities:[(label:"After moving",when:Event(ObstacleHit,This),
            steps:[GrantAction(who:This,filter:Any)])])"#,
        )
        .unwrap();
    });
    g.activate(1);
    damage(&mut g, 1, 0);
    roll_as(&mut g, red_die(), DieFace::Focus);
    assert_eq!(
        g.rule(HOST, perform(ShipAction::Focus)),
        RuleError::ActionStepClosed { ship: 1 }
    );
    g.ok(
        HOST,
        Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Pilot,
            ability: 0,
        },
    );
    g.ok(HOST, perform(ShipAction::Focus));
    assert_eq!(g.tok(1, Token::Focus), 1);
    assert_eq!(
        g.rule(HOST, perform(ShipAction::Evade)),
        RuleError::ActionStepClosed { ship: 1 }
    );
    let events = g.maneuver(1, Maneuver::straight(2));
    assert!(matches!(&events[0], Event::Moved { touched, .. } if touched.is_empty()));
    assert!(!g.s.abilities.busy());
    check_replay(&g);
}

/// W pierwszej rundzie statek wpada na asteroidę. Po rozliczeniu szkody
/// i zmianie rundy ma odsłonięty kolejny manewr, nadal stoi na tej asteroidzie.
fn next_round_on_asteroid(start_y: i32, enemy_y: i32, speed: u8, another: bool) -> G {
    let mut g = G::new();
    let mut pilot = card(1);
    pilot.bar = Some(vec![BarEntry {
        kind: BarKind::Standard(crate::state::ActionKind::Focus),
        color: Difficulty::White,
        linked: false,
    }]);
    g.squad_of(HOST, vec![pilot]);
    g.squad(GUEST, &[5]);
    g.place(1, Pose::new(0, start_y * 1000, 0));
    g.place(2, Pose::new(0, enemy_y * 1000, 180_000));
    let rock = g.setup_obstacles("coreasteroid5", Pose::default());
    if another {
        let last = g.s.obstacles.tokens.last().unwrap();
        g.ok(
            last.placer().unwrap(),
            Action::PlaceObstacle {
                id: last.id,
                pose: Pose::new(0, 176_000, 0),
            },
        );
    }
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    g.dial(1, Maneuver::straight(2));
    g.dial(2, Maneuver::straight(1));
    g.activate(1);
    damage(&mut g, 1, 0);
    roll_as(&mut g, red_die(), DieFace::Blank);
    assert_eq!(rules::action_required(&g.s), None);
    to_end(&mut g, &[2]);
    g.next();
    g.dial(1, Maneuver::straight(speed));
    g.dial(2, Maneuver::straight(1));
    g.first_player(HOST);
    g.next();
    g.next();
    g.reveal(1);
    assert_eq!(g.s.round, 2);
    assert_eq!(g.cnt(1, Counter::Hull), 2);
    assert!(
        g.s.obstacles
            .token(rock)
            .unwrap()
            .shape()
            .unwrap()
            .overlaps(&crate::geometry::ship_shape(
                g.s.ships[&1].pose,
                BaseSize::Small
            ))
    );
    g
}

#[test]
fn user_still_overlapping_the_same_asteroid_next_round_repeats_damage() {
    let mut g = next_round_on_asteroid(-160, 410, 1, false);
    let rock = g.s.obstacles.tokens[0].id;
    let events = g.maneuver(1, Maneuver::straight(1));
    assert!(matches!(&events[0], Event::Moved { touched, .. } if touched == &[rock]));
    damage(&mut g, 1, 0);
    roll_as(&mut g, red_die(), DieFace::Blank);
    assert_eq!(g.cnt(1, Counter::Hull), 1);
    assert!(!g.s.abilities.busy());
    assert_eq!(
        g.rule(HOST, perform(ShipAction::Focus)),
        RuleError::ActionStepClosed { ship: 1 }
    );
    assert_eq!(
        rules::declare(&g.s, 1, 2, Weapon::default()),
        Err(RuleError::OnObstacle)
    );
    check_replay(&g);
}

#[test]
fn user_leaving_asteroid_next_round_keeps_action_even_after_undo() {
    let mut g = next_round_on_asteroid(-120, 410, 3, false);
    let before = g.s.clone();
    g.set(2, Counter::Force, 1);
    for pass in 0..2 {
        let events = g.maneuver(1, Maneuver::straight(3));
        assert!(matches!(&events[0], Event::Moved { touched, .. } if touched.is_empty()));
        assert_eq!(g.cnt(1, Counter::Hull), 2);
        assert_eq!(rules::action_required(&g.s), Some(1));
        if pass == 0 {
            assert!(g.undo(GUEST));
            assert!(g.undo(HOST));
            g.sec[0].prune(&g.s);
            assert_eq!(norm(&g.s), norm(&before));
        }
    }
    g.ok(HOST, perform(ShipAction::Focus));
    check_replay(&g);
}

#[test]
fn user_leaving_asteroid_next_round_only_applies_enemy_overlap() {
    let mut g = next_round_on_asteroid(-120, 240, 3, false);
    let events = g.maneuver(1, Maneuver::straight(3));
    assert!(matches!(&events[0], Event::Moved {
        kind: MoveKind::Partial { .. }, bumped, touched, ..
    } if bumped == &[2] && touched.is_empty()));
    assert_eq!(rules::action_required(&g.s), Some(1));
    g.ok(HOST, perform(ShipAction::Focus));
    assert_eq!(g.tok(1, Token::Stress), 1);
    assert_eq!(g.cnt(1, Counter::Hull), 2);
    check_replay(&g);
}

#[test]
fn user_leaving_asteroid_next_round_still_hits_another_asteroid() {
    let mut g = next_round_on_asteroid(-120, 410, 3, true);
    let other = g.s.obstacles.tokens.last().unwrap().id;
    let events = g.maneuver(1, Maneuver::straight(3));
    assert!(matches!(&events[0], Event::Moved { touched, .. } if touched == &[other]));
    damage(&mut g, 1, 0);
    roll_as(&mut g, red_die(), DieFace::Blank);
    assert_eq!(g.cnt(1, Counter::Hull), 1);
    assert!(!g.s.abilities.busy());
    assert_eq!(rules::action_required(&g.s), None);
    check_replay(&g);
}

#[test]
fn xwa_debris_applies_stress_after_blue_then_preserves_critical_damage() {
    let (mut g, _) = setup(DEBRIS, -80, 1, |c| c.dial[0].difficulty = Difficulty::Blue);
    g.give(1, Token::Stress, 1);
    g.activate(1);
    assert_eq!(g.tok(1, Token::Stress), 1);
    roll_as(&mut g, red_die(), DieFace::Crit);
    assert!(matches!(
        g.s.abilities.runs.last().unwrap().wait,
        Some((
            HOST,
            Wait::Damage {
                hits: 0,
                crits: 1,
                ..
            }
        ))
    ));
    damage(&mut g, 0, 1);
    assert!(g.s.ships[&1].damage[0].kind.is_some());
    assert!(!g.s.abilities.busy());
    check_replay(&g);
}

#[test]
fn xwa_gas_breaks_both_directions_restores_on_undo_and_gives_ions() {
    for (face, ions) in [(DieFace::Blank, 0), (DieFace::Hit, 1), (DieFace::Crit, 3)] {
        let (mut g, gas) = setup(GAS, -120, 2, |_| {});
        g.give(1, Token::Lock { target: gas + 1 }, 1);
        g.give(1, Token::Lock { target: 2 }, 1);
        g.give(2, Token::Lock { target: 1 }, 1);
        let before = g.s.clone();
        g.set(2, Counter::Force, 1);
        g.activate(1);
        assert_eq!(g.tok(1, Token::Strain), 1);
        assert_eq!(g.tok(1, Token::Lock { target: gas + 1 }), 0);
        assert_eq!(g.tok(1, Token::Lock { target: 2 }), 0);
        assert_eq!(g.tok(2, Token::Lock { target: 1 }), 0);
        assert!(g.undo(GUEST));
        assert!(g.undo(HOST));
        assert_eq!(norm(&g.s), norm(&before));
        g.sec[0].prune(&g.s);
        g.activate(1);
        roll_as(&mut g, red_die(), face);
        assert_eq!(g.tok(1, Token::Ion), ions);
        assert!(!g.s.abilities.busy());
        assert!(!g.undo(HOST));
        check_replay(&g);
    }
}

#[test]
fn xwa_slam_onto_asteroid_stops_the_sequence_if_damage_destroys_ship() {
    let (mut g, _) = setup(ROCK, -240, 2, |c| c.hull = 1);
    g.activate(1);
    g.ok(HOST, perform(ShipAction::Slam(Maneuver::straight(2))));
    assert_eq!(g.tok(1, Token::Disarm), 1);
    damage(&mut g, 1, 0);
    assert!(g.s.ship(1).is_none());
    assert!(!g.s.abilities.busy());
    check_replay(&g);
}

#[test]
fn xwa_crit_stunned_pilot_after_obstacle_only_if_faceup() {
    for faceup in [false, true] {
        let (mut g, _) = setup(DEBRIS, -80, 3, |_| {});
        g.s.ships.get_mut(&1).unwrap().damage.push(DamageCard {
            faceup,
            kind: Some(DamageKind::StunnedPilot),
        });
        let start = g.s.clone();
        let index = g.log.len();
        g.activate(1);
        roll_as(&mut g, red_die(), DieFace::Blank);
        assert_eq!(g.s.abilities.busy(), faceup);
        if faceup {
            assert_eq!(
                g.s.abilities.runs.last().unwrap().src.card,
                CardSlot::Damage(0)
            );
            damage(&mut g, 1, 0);
        }
        assert_eq!(g.cnt(1, Counter::Hull), 3 - u16::from(faceup));
        assert_eq!(replay(start, &g.log[index..]).unwrap(), g.s);
    }
}

#[test]
fn xwa_multiple_obstacles_resolve_in_flight_order_with_one_obstacle_hit_moment() {
    let mut g = G::new();
    g.squad(HOST, &[1]);
    g.squad(GUEST, &[5]);
    g.place(1, Pose::new(0, -240_000, 0));
    g.place(2, Pose::new(0, 410_000, 180_000));
    let gas = g.setup_obstacles(GAS, Pose::default());
    let rock = g.s.obstacles.tokens.last().unwrap();
    let (rock, by) = (rock.id, rock.placer().unwrap());
    g.ok(
        by,
        Action::PlaceObstacle {
            id: rock,
            pose: Pose::new(0, -176_000, 0),
        },
    );
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    g.dial(1, Maneuver::straight(5));
    g.reveal(1);
    let events = g.maneuver(1, Maneuver::straight(5));
    assert!(matches!(&events[0], Event::Moved { touched, .. } if touched == &[rock, gas]));
    assert_eq!(g.tok(1, Token::Strain), 0);
    assert_eq!(
        g.s.abilities
            .moments
            .iter()
            .filter(|m| m.ev == Ev::ObstacleHit)
            .count(),
        1
    );
    damage(&mut g, 1, 0);
    roll_as(&mut g, red_die(), DieFace::Blank);
    assert_eq!(g.tok(1, Token::Strain), 1);
    assert_eq!(
        g.s.abilities.runs.last().unwrap().src.card,
        CardSlot::Obstacle(ObstacleKind::Gas)
    );
    roll_as(&mut g, red_die(), DieFace::Blank);
    assert!(!g.s.abilities.busy());
    check_replay(&g);
}

#[test]
fn xwa_strut_lock_does_not_ignore_landing_or_allow_boost_onto_obstacle() {
    let struts = |c: &mut ShipCard| {
        c.ship_program = ron::from_str("(passives:[(hook:IgnorePassedObstacles)])").unwrap();
    };
    let (mut g, _) = setup(ROCK, -120, 2, struts);
    g.activate(1);
    damage(&mut g, 1, 0);
    roll_as(&mut g, red_die(), DieFace::Focus);
    assert_eq!(
        g.rule(HOST, perform(ShipAction::Focus)),
        RuleError::ActionStepClosed { ship: 1 }
    );
    check_replay(&g);

    let (mut g, _) = setup(ROCK, -160, 1, struts);
    g.activate(1);
    let boost = ActionMove::Boost {
        bearing: Bearing::Straight,
        speed: 1,
        direction: None,
    };
    let result = rules::resolve_ship_move(&g.s, 1, boost).unwrap();
    assert_eq!(result.kind, MoveKind::Blocked);
}

#[test]
fn xwa_notched_stabilizers_keep_the_contact_but_ignore_asteroid_when_boosting() {
    let (mut g, id) = setup(ROCK, -160, 1, |c| {
        c.ship_program =
            ron::from_str("(passives:[(hook:IgnoreObstaclesMoving(Some(Asteroid)))])").unwrap();
    });
    g.activate(1);
    let before = g.s.clone();
    let boost = ActionMove::Boost {
        bearing: Bearing::Straight,
        speed: 1,
        direction: None,
    };
    let expected = rules::resolve_ship_move(&g.s, 1, boost).unwrap();
    assert_eq!(expected.kind, MoveKind::Full);
    assert_eq!(expected.touched, [id]);
    let events = g.ok(HOST, perform(ShipAction::Reposition(boost)));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Moved { touched, .. } if touched == &[id]))
    );
    assert_eq!(g.s.ships[&1].pose, expected.pose);
    assert!(!g.s.abilities.busy());
    assert_eq!(
        rules::declare(&g.s, 1, 2, Weapon::default()),
        Err(RuleError::OnObstacle)
    );
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
    check_replay(&g);
}

#[test]
fn xwa_dash_ignores_the_obstacle_but_stunned_pilot_still_applies() {
    let (mut g, _) = setup(ROCK, -80, 1, |c| {
        c.program = ron::from_str("(passives:[(hook:IgnoreObstaclesMoving(None))])").unwrap();
    });
    g.s.ships.get_mut(&1).unwrap().damage.push(DamageCard {
        faceup: true,
        kind: Some(DamageKind::StunnedPilot),
    });
    let start = g.s.clone();
    let index = g.log.len();
    g.activate(1);
    assert_eq!(
        g.s.abilities.runs.last().unwrap().src.card,
        CardSlot::Damage(0)
    );
    damage(&mut g, 1, 0);
    assert!(!g.s.abilities.busy());
    g.ok(HOST, perform(ShipAction::Focus));
    assert_eq!(g.cnt(1, Counter::Hull), 2);
    assert_eq!(replay(start, &g.log[index..]).unwrap(), g.s);
}

#[test]
fn xwa_q7_lets_boost_hit_debris_without_ignoring_the_effect_or_enabling_decloak() {
    let (mut g, id) = setup(DEBRIS, -160, 1, |c| {
        c.program = ron::from_str("(passives:[(hook:RepositionAcrossObstacles)])").unwrap();
    });
    g.activate(1);
    let decloak = rules::resolve_ship_move(&g.s, 1, ActionMove::DecloakForward).unwrap();
    assert_eq!(decloak.kind, MoveKind::Blocked);
    let boost = perform(ShipAction::Reposition(ActionMove::Boost {
        bearing: Bearing::Straight,
        speed: 1,
        direction: None,
    }));
    let before = g.s.clone();
    let events = g.ok(HOST, boost.clone());
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Moved {touched, ..} if touched == &[id]))
    );
    assert_eq!(g.tok(1, Token::Stress), 1);
    assert!(g.s.abilities.busy());
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
    g.ok(HOST, boost);
    roll_as(&mut g, red_die(), DieFace::Blank);
    assert!(!g.s.abilities.busy());
    assert_eq!(g.tok(1, Token::Stress), 1);
    check_replay(&g);
}

#[test]
fn xwa_failed_boost_consumes_red_attempt_without_obstacle_effects() {
    let (mut g, _) = setup(ROCK, -160, 1, |_| {});
    g.activate(1);
    let start = g.s.clone();
    let boost = ShipAction::Reposition(ActionMove::Boost {
        bearing: Bearing::Straight,
        speed: 1,
        direction: None,
    });
    let events = g.ok(
        HOST,
        Action::PerformAction {
            ship: 1,
            action: boost,
            difficulty: Difficulty::Red,
        },
    );
    assert!(events.iter().any(
        |e| matches!(e, Event::Moved { kind:MoveKind::Blocked, touched,.. } if touched.is_empty())
    ));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::ActionPerformed { .. }))
    );
    assert_eq!(g.s.ships[&1].pose, start.ships[&1].pose);
    assert_eq!(g.tok(1, Token::Stress), 1);
    assert!(g.s.ships[&1].actions.contains(&boost.kind()));
    assert!(!g.s.abilities.busy());
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&start));
    check_replay(&g);
}

fn combined_overlap(obstacle: &str) -> G {
    let mut g = G::new();
    g.squad(HOST, &[1, 2]);
    g.squad(GUEST, &[5]);
    g.place(1, Pose::new(0, -80_000, 0));
    g.place(2, Pose::new(0, 80_000, 0));
    g.place(3, Pose::new(0, 410_000, 180_000));
    g.setup_obstacles(obstacle, Pose::default());
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 1,
        },
    );
    g.dial(1, Maneuver::straight(3));
    g.activate(1);
    g
}

#[test]
fn user_overlap_choice_debris_first_then_bump_with_undo_and_replay() {
    let mut g = combined_overlap(DEBRIS);
    let choice = Action::ResolveObstacle { ship: 1 };
    assert_eq!(
        rules::obstacle_choice(&g.s),
        Some((1, CardSlot::Obstacle(ObstacleKind::Debris)))
    );
    g.err(GUEST, choice.clone());
    g.err(HOST, Action::ResolveObstacle { ship: 2 });
    g.err(HOST, Action::SkipAction { ship: 1 });
    let before = g.s.clone();
    rules::validate_live(&g.s, HOST, &choice).unwrap();
    g.ok(HOST, choice.clone());
    assert_eq!(g.tok(1, Token::Stress), 1);
    assert!(g.undo(HOST));
    assert_eq!(norm(&g.s), norm(&before));
    g.ok(HOST, choice.clone());
    assert_eq!(rules::obstacle_choice(&g.s), None);
    g.err(HOST, choice);
    let bump = RollSpec::FriendlyOverlap { ship: 1 };
    g.err(
        HOST,
        Action::RollCommit {
            commit: secret(0),
            spec: bump.clone(),
        },
    );
    roll_as(&mut g, red_die(), DieFace::Hit);
    damage(&mut g, 1, 0);
    assert_eq!(g.cnt(1, Counter::Hull), 2);
    assert_eq!(g.s.pending.len(), 1);
    assert!(!g.s.abilities.busy());
    roll_as(&mut g, bump, DieFace::Blank);
    assert!(g.s.pending.is_empty());
    assert_eq!(g.cnt(1, Counter::Hull), 2);
    check_replay(&g);
}

#[test]
fn user_overlap_choice_asteroid_damage_before_collision() {
    let mut g = combined_overlap(ROCK);
    g.ok(HOST, Action::ResolveObstacle { ship: 1 });
    damage(&mut g, 1, 0);
    roll_as(&mut g, red_die(), DieFace::Blank);
    assert_eq!(g.s.pending.len(), 1);
    roll_as(&mut g, RollSpec::FriendlyOverlap { ship: 1 }, DieFace::Hit);
    assert_eq!(g.cnt(1, Counter::Hull), 1);
    assert!(g.s.pending.is_empty());
    check_replay(&g);
}

#[test]
fn xwa_friendly_overlap_roll_precedes_obstacle_and_both_have_card_events() {
    let mut g = combined_overlap(DEBRIS);
    assert_eq!(g.s.pending.len(), 1);
    assert!(g.s.abilities.runs.is_empty());
    assert_eq!(g.tok(1, Token::Stress), 0);
    let occurred = |ev, subject, other| {
        g.s.abilities
            .moments
            .iter()
            .any(|m| m.ev == ev && m.subject == subject && m.other == other)
    };
    assert!(occurred(Ev::Overlapped, 1, Some(2)));
    assert!(occurred(Ev::Bumped, 2, Some(1)));
    assert!(occurred(Ev::ObstacleHit, 1, None));
    roll_as(
        &mut g,
        RollSpec::FriendlyOverlap { ship: 1 },
        DieFace::Blank,
    );
    assert_eq!(g.tok(1, Token::Stress), 1);
    roll_as(&mut g, red_die(), DieFace::Blank);
    assert!(!g.s.abilities.busy());
    check_replay(&g);
}

fn square(id: ObjectId, y: f64) -> Blocker {
    Blocker::obstacle(
        id,
        Shape::convex(vec![
            Vec2::new(-1., y - 1.),
            Vec2::new(1., y - 1.),
            Vec2::new(1., y + 1.),
            Vec2::new(-1., y + 1.),
        ]),
    )
}

#[test]
fn xwa_partial_maneuver_checks_only_the_used_template_and_actual_landing() {
    let m = Maneuver::straight(3);
    let blockers = [
        // Przeszkody na końcowej bazie, pod odrzuconym fragmentem szablonu,
        // następnie pod początkowym fragmentem. Zwróć je od najbliższej.
        square(1, 84.),
        square(2, 124.),
        square(3, 43.),
        Blocker::ship(4, Pose::from_mm(0., 135., 0.), BaseSize::Small),
        // Styk na starcie jest w zasięgu 0, sam szablon nie powtarza skutku.
        square(5, 21.),
    ];
    let result = resolve_move(Pose::default(), m, BaseSize::Small, &blockers).unwrap();
    assert!(matches!(result.kind, MoveKind::Partial { .. }));
    assert_eq!(result.bumped, vec![4]);
    assert_eq!(result.touched, vec![3, 1]);
}

#[test]
fn xwa_boost_over_obstacle_fails_even_with_free_landing() {
    let boost = ActionMove::Boost {
        bearing: Bearing::Straight,
        direction: None,
        speed: 1,
    };
    let result = resolve_move(Pose::default(), boost, BaseSize::Small, &[square(5, 40.)]).unwrap();
    assert_eq!(result.kind, MoveKind::Blocked);
    assert!(result.touched.is_empty());
    assert_eq!(result.pose, Pose::default());
}
