//! Uzgodniona lista, jej projekcja w interfejsie i wspólne cofnięcie.

use super::*;
use crate::manual::{self, ManualOp, ManualOp::*, ManualRow};
use crate::rules::mission::Scenario;
use crate::state::{DamageCard, DamageKind};

fn row(player: PlayerId, op: ManualOp) -> ManualRow {
    ManualRow { player, op }
}

fn batch(ops: &[ManualOp]) -> Action {
    Action::ManualBatch {
        rows: ops.iter().map(|&op| row(HOST, op)).collect(),
    }
}

fn focus(ship: ObjectId, delta: i16) -> ManualOp {
    ChangeToken {
        ship,
        token: Token::Focus,
        delta,
    }
}

fn verified(g: &G) {
    let restored = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(restored, g.s);
    for split in [0, g.log.len() / 2, g.log.len()] {
        let snapshot = replay(GameState::new(GAME), &g.log[..split]).unwrap();
        let bytes = SaveFile::new(snapshot, g.log[split..].to_vec()).to_bytes();
        let saved = SaveFile::from_bytes(&bytes)
            .unwrap()
            .checked_restore()
            .unwrap();
        assert_eq!(state_hash(&saved), state_hash(&g.s));
    }
}

#[test]
fn shared_batch_is_one_entry_and_reverts_after_chat_without_replaying_effects() {
    let (mut g, [ship, _, enemy, _]) = in_activation();
    g.ok(
        GUEST,
        Action::AddToken {
            ship: enemy,
            token: Token::Stress,
        },
    );
    g.ok(
        HOST,
        Action::SetCounter {
            ship,
            counter: Counter::Charges,
            value: 2,
        },
    );
    let mut before = g.s.clone();
    let rows = vec![
        row(HOST, focus(ship, 1)),
        row(
            HOST,
            MoveByTemplate {
                ship: enemy,
                movement: Maneuver::straight(1).into(),
            },
        ),
        row(
            GUEST,
            ChangeToken {
                ship: enemy,
                token: Token::Stress,
                delta: -1,
            },
        ),
        row(GUEST, AdvancePhase),
        row(
            GUEST,
            SetCounter {
                ship,
                counter: Counter::Charges,
                value: 1,
            },
        ),
    ];
    let visible = manual::report(&g.s, &rows).unwrap();
    assert_eq!(visible.ships[&enemy].pose, before.ships[&enemy].pose);
    assert_eq!(visible.ships[&ship].token_count(Token::Focus), 1);
    assert_eq!(visible.ships[&enemy].token_count(Token::Stress), 0);
    assert_eq!(visible.ships[&ship].counter(Counter::Charges), 1);
    assert_eq!(visible.phase, Phase::Engagement);
    assert_eq!(before, g.s);
    let action = Action::ManualBatch { rows: rows.clone() };
    assert_eq!(rules::validate_live(&g.s, GUEST, &action), Ok(()));
    let events = g.ok(GUEST, action);
    let seq = g.s.seq;
    assert_eq!(seq, before.seq + 1);
    assert_eq!(
        events,
        vec![Event::ManualApplied {
            rows: rows.clone(),
            templates: [(
                enemy,
                (before.ships[&enemy].pose, Maneuver::straight(1).into())
            )]
            .into(),
            reversed: None
        }]
    );
    assert_eq!(
        g.s.ships[&enemy].pose.y,
        before.ships[&enemy].pose.y - 80_000
    );
    assert!(!g.s.ships[&enemy].activated);
    assert!(g.s.ships[&ship].actions.is_empty());
    for player in PlayerId::ALL {
        assert!(rules::validate_live(&g.s, player, &Action::Undo).is_err());
        g.err(player, Action::Undo);
        g.ok(player, Action::Chat { text: "ok".into() });
    }
    assert_eq!(manual::reversible(&g.s), Some((seq, rows)));
    g.err(GUEST, Action::ManualRevert { of_seq: seq - 1 });
    verified(&g);
    g.ok(HOST, Action::ManualRevert { of_seq: seq });
    before.seq = seq + 3;
    before.chat.clone_from(&g.s.chat);
    assert_eq!(g.s.chat.len(), 2);
    assert_eq!(before, g.s);
    g.err(HOST, Action::ManualRevert { of_seq: seq });
    verified(&g);
}

#[test]
fn invalid_last_row_bad_ids_and_limits_leave_entire_state_untouched() {
    let (mut g, [ship, _, enemy, _]) = in_activation();
    let bad = [
        focus(enemy, -1),
        focus(0, 1),
        focus(u32::MAX, 1),
        ChangeToken {
            ship,
            token: Token::Lock { target: ship },
            delta: 1,
        },
        SetCounter {
            ship: enemy,
            counter: Counter::UpgradeCharges(127),
            value: 1,
        },
        FlipCard {
            ship: enemy,
            card: 0,
        },
        SetPose {
            ship,
            pose: Pose::new(i32::MAX, 0, 0),
        },
        MoveByTemplate {
            ship,
            movement: Maneuver::straight(255).into(),
        },
        SetDevicePose {
            id: 111,
            pose: Pose::default(),
        },
        SetObjectivePose {
            index: 111,
            pose: Pose::default(),
        },
        SetObstaclePose {
            id: 111,
            pose: Pose::default(),
        },
        RemoveDamage { ship, card: 0 },
        SetObjectives {
            player: HOST,
            points: 2,
        },
        SetActionStep {
            ship: 99,
            open: true,
        },
    ];
    for op in bad {
        let err = g.err(HOST, batch(&[focus(ship, 1), op]));
        assert!(
            matches!(err, ActionError::Manual { row: 2, .. }),
            "{op:?} {err:?}"
        );
    }
    g.err(HOST, batch(&[]));
    g.err(GUEST, batch(&vec![focus(ship, 1); manual::MAX_ROWS + 1]));
    assert!(
        rules::validate_live(
            &g.s,
            GUEST,
            &Action::AddToken {
                ship,
                token: Token::Focus
            }
        )
        .is_err()
    );
    assert_eq!(
        g.rule(
            HOST,
            Action::SetPose {
                object: enemy,
                pose: Pose::default()
            }
        ),
        RuleError::WrongPhase
    );
    g.ok(
        GUEST,
        batch(&[focus(ship, 1), focus(ship, -1), focus(enemy, 3)]),
    );
    assert_eq!(g.s.ships[&enemy].token_count(Token::Focus), 3);
    assert!(!g.s.ships[&ship].tokens.contains_key(&Token::Focus));
    verified(&g);
}

#[test]
fn manual_round_boundary_preserves_tokens_clears_dials_and_prune_can_restore_them() {
    let (mut g, [ship, _, enemy, _]) = in_activation();
    g.activate(ship);
    let before = g.s.clone();
    g.ok(
        GUEST,
        batch(&[
            focus(ship, 1),
            SetAction {
                ship,
                kind: crate::state::ActionKind::Focus,
                value: true,
            },
            AdvancePhase,
            AdvancePhase,
            AdvancePhase,
        ]),
    );
    let seq = g.s.seq;
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 2));
    assert!(g.s.dials.is_empty());
    assert_eq!(g.s.first_player, None);
    assert!(g.s.activation.is_none());
    assert_eq!(g.s.ships[&ship].token_count(Token::Focus), 1);
    assert!(!g.s.ships[&ship].activated);
    assert!(g.s.ships[&ship].actions.is_empty());
    for secrets in &mut g.sec {
        secrets.prune(&g.s);
        *secrets = Secrets::from_bytes(&secrets.to_bytes()).unwrap();
    }
    verified(&g);
    g.ok(HOST, Action::ManualRevert { of_seq: seq });
    assert_eq!(g.s.activation, before.activation);
    assert_eq!(g.s.dials, before.dials);
    for secrets in &mut g.sec {
        secrets.prune(&g.s);
    }
    g.reveal(enemy);
    verified(&g);
}

#[test]
fn crossing_empty_planning_without_commits_is_a_draft_until_manually_resolved() {
    let (mut g, ids) = two_squads();
    let rows = [
        row(HOST, SetFirstPlayer { player: GUEST }),
        row(GUEST, AdvancePhase),
    ];
    assert_eq!(manual::preview(&g.s, &rows).unwrap().phase, Phase::System);
    assert!(manual::report(&g.s, &rows).is_err());
    g.err(
        GUEST,
        Action::ManualBatch {
            rows: rows.to_vec(),
        },
    );
    g.ok(
        GUEST,
        batch(&[
            SetFirstPlayer { player: GUEST },
            AdvancePhase,
            AdvancePhase,
            AdvancePhase,
            AdvancePhase,
            AdvancePhase,
        ]),
    );
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 2));
    for ship in ids {
        g.dial(ship, Maneuver::straight(1));
    }
    g.first_player(HOST);
    g.next();
    g.next();
    assert_eq!(g.s.phase, Phase::Activation);
    verified(&g);
}

#[test]
fn interleaved_undo_stops_on_both_boundaries_and_same_count_does_not_allow_revert() {
    let (mut g, [ship, _, _, _]) = in_activation();
    g.ok(GUEST, batch(&[focus(ship, 1)]));
    let of_seq = g.s.seq;
    g.ok(
        HOST,
        Action::RemoveToken {
            ship,
            token: Token::Focus,
        },
    );
    g.ok(
        GUEST,
        Action::AddToken {
            ship,
            token: Token::Focus,
        },
    );
    assert_eq!(g.s.ships[&ship].token_count(Token::Focus), 1);
    g.err(GUEST, Action::ManualRevert { of_seq });
    assert!(g.undo(GUEST));
    assert!(g.undo(HOST));
    for p in PlayerId::ALL {
        g.err(p, Action::Undo);
    }
    assert!(manual::reversible(&g.s).is_none());
    verified(&g);
}

#[test]
fn templates_are_hidden_even_after_repeated_moves_and_an_absolute_pose() {
    let (mut g, [ship, _, enemy, _]) = in_activation();
    for id in [ship, enemy] {
        let pose = Pose::new(0, 0, 90_000);
        let movement = Maneuver::straight(1).into();
        let rows = vec![
            row(HOST, MoveByTemplate { ship: id, movement }),
            row(GUEST, SetPose { ship: id, pose }),
            row(GUEST, MoveByTemplate { ship: id, movement }),
            row(GUEST, MoveByTemplate { ship: id, movement }),
        ];
        assert_eq!(manual::preview(&g.s, &rows).unwrap().ships[&id].pose, pose);
        assert_eq!(manual::report(&g.s, &rows).unwrap().ships[&id].pose, pose);
        g.ok(HOST, Action::ManualBatch { rows });
        assert_eq!(g.s.ships[&id].pose, Pose::new(160_000, 0, 90_000));
    }
    verified(&g);
}

#[test]
fn manual_bank_uses_geometry_for_all_base_sizes_and_both_headings() {
    for size in [BaseSize::Small, BaseSize::Medium, BaseSize::Large] {
        let mut g = G::new();
        for player in PlayerId::ALL {
            g.squad_of(player, vec![ShipCard { size, ..card(3) }]);
        }
        g.face_off(230);
        g.next();
        let before = g.s.clone();
        let mut rows = Vec::new();
        for (ship, player, side) in [(1, GUEST, Direction::Left), (2, HOST, Direction::Right)] {
            let movement = Maneuver::bank(side, 2).into();
            rows.push(row(player, MoveByTemplate { ship, movement }));
        }
        assert_eq!(manual::report(&g.s, &rows).unwrap().ships, before.ships);
        g.ok(HOST, Action::ManualBatch { rows: rows.clone() });
        for r in rows {
            let MoveByTemplate { ship, movement } = r.op else {
                unreachable!()
            };
            assert_eq!(
                g.s.ships[&ship].pose,
                crate::geometry::final_pose(before.ships[&ship].pose, movement, size).unwrap()
            );
        }
        g.ok(GUEST, Action::ManualRevert { of_seq: g.s.seq });
        assert_eq!(g.s.ships, before.ships);
        verified(&g);
    }
}

#[test]
fn manual_dice_are_not_rolls_and_neither_spend_tokens_nor_close_done() {
    let (mut g, [ship, _, enemy, _]) = in_engagement();
    g.ok(
        HOST,
        batch(&[StartAttack {
            ship,
            target: enemy,
            weapon: Weapon::default(),
        }]),
    );
    assert_eq!(g.s.attack.as_ref().unwrap().step, AttackStep::RollAttack);
    g.attack_step(false);
    let roll = g.s.attack.as_ref().unwrap().attack_roll.unwrap();
    let original = g.s.clone();
    g.err(
        HOST,
        batch(&[SetDieFace {
            roll,
            die: 0,
            face: DieFace::Evade,
        }]),
    );
    g.err(
        GUEST,
        batch(&[SetAttackStep {
            step: AttackStep::RollAttack,
        }]),
    );
    g.ok(
        GUEST,
        batch(&[
            focus(ship, 1),
            SetDieFace {
                roll,
                die: 0,
                face: DieFace::Crit,
            },
            AddDie {
                roll,
                face: DieFace::Focus,
            },
            RemoveDie { roll, die: 1 },
        ]),
    );
    let a = g.s.attack.as_ref().unwrap();
    assert_eq!(a.step, AttackStep::DefenderModifiesAttack);
    assert_eq!(g.s.next_roll, original.next_roll);
    assert_eq!(a.mods, 3);
    assert!(
        matches!(&g.s.roll_results[&roll].outcome, RollOutcome::Dice{faces,..}
        if faces[0] == DieFace::Crit && faces.last() == Some(&DieFace::Focus))
    );
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.attack, original.attack);
    assert_eq!(g.s.roll_results, original.roll_results);
    g.attack_step(false);
    g.ok(
        GUEST,
        batch(&[SetAttackStep {
            step: AttackStep::AttackerBeforeNeutralize,
        }]),
    );
    assert!(g.s.attack.as_ref().unwrap().result.is_some());
    g.ok(HOST, batch(&[ClearAttack]));
    assert!(g.s.attack.is_none());
    verified(&g);
}

#[test]
fn a_pending_roll_locks_editor_even_before_contribution() {
    let (mut g, [ship, ..]) = two_squads();
    let action = g.sec[0].commit_roll(
        RollSpec::Dice {
            color: crate::state::DieColor::Red,
            count: 1,
        },
        secret(1),
    );
    g.ok(HOST, action);
    let edit = batch(&[focus(ship, 1)]);
    assert_eq!(
        rules::validate_live(&g.s, GUEST, &edit),
        Err(ActionError::RollPending(1))
    );
    assert_eq!(g.err(HOST, edit), ActionError::RollPending(1));
    assert!(manual::preview(&g.s, &[]).is_err());
    verified(&g);
}

#[test]
fn damage_and_half_points_removal_and_restore_linked_lock_and_hidden_dial() {
    let (mut g, [ship, _, enemy, _]) = in_activation();
    let lock = Token::Lock { target: ship };
    let card = DamageCard {
        kind: Some(DamageKind::PanickedPilot),
        faceup: true,
    };
    g.ok(
        HOST,
        batch(&[
            ChangeToken {
                ship: enemy,
                token: lock,
                delta: 1,
            },
            AddDamage { ship, card },
            SetCounter {
                ship,
                counter: Counter::Hull,
                value: 1,
            },
            SetCardToken {
                ship,
                card: CardSlot::Pilot,
                token: Token::Stress,
                value: 1,
            },
        ]),
    );
    assert!(g.s.mission.half_points(ship));
    assert_eq!(g.s.ships[&ship].token_count(Token::Stress), 0);
    assert_eq!(g.s.ships[&ship].damage, [card]);
    let before = g.s.clone();
    g.ok(
        GUEST,
        batch(&[SetCounter {
            ship,
            counter: Counter::Hull,
            value: 0,
        }]),
    );
    assert!(g.s.ship(ship).is_none());
    assert!(!g.s.dials.contains_key(&ship));
    assert_eq!(g.s.ships[&enemy].token_count(lock), 0);
    g.sec[0].prune(&g.s);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.ships, before.ships);
    assert_eq!(g.s.mission, before.mission);
    assert_eq!(g.s.dials, before.dials);
    g.ok(
        HOST,
        batch(&[
            RemoveDamage { ship, card: 0 },
            SetCounter {
                ship,
                counter: Counter::Hull,
                value: 3,
            },
            SetHalfPoints { ship, value: false },
        ]),
    );
    assert!(!g.s.mission.half_points(ship));
    g.reveal(ship);
    verified(&g);
}

#[test]
fn scenario_positions_are_used_for_real_scoring_and_survive_replay() {
    for scenario in rules::mission::XWA_MISSIONS {
        let mut g = match scenario {
            Scenario::ChanceEngagement => {
                let mut g = G::new();
                g.ok(HOST, Action::SetScenario { scenario });
                g
            }
            _ => super::mission_tests::markers(scenario),
        };
        g.squad(HOST, &[1]);
        g.squad(GUEST, &[2]);
        g.face_off(350);
        g.ok(
            HOST,
            Action::SetPhase {
                phase: Phase::Engagement,
                round: 2,
            },
        );
        let original = g.s.mission.clone();
        let pose = Pose::new(0, -320_000, 0);
        let op = SetObjectivePose { index: 0, pose };
        g.ok(GUEST, batch(&[op]));
        assert_eq!(g.s.mission.objective_pose(0), Some(pose));
        g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
        assert_eq!(g.s.mission, original);
        g.ok(GUEST, batch(&[op]));
        g.ok(GUEST, Action::Pass { ship: 2 });
        g.ok(HOST, Action::Pass { ship: 1 });
        g.next();
        if scenario == Scenario::ChanceEngagement {
            assert_eq!(g.s.mission.objectives(2, HOST), 4);
            assert_eq!(g.s.mission.objectives(2, GUEST), 0);
        }
        g.ok(
            HOST,
            batch(&[
                SetObjectives {
                    player: HOST,
                    points: 2,
                },
                SetObjectives {
                    player: GUEST,
                    points: 2,
                },
            ]),
        );
        g.ok(
            HOST,
            Action::Chat {
                text: "agreed".to_owned(),
            },
        );
        assert_eq!(g.s.mission.objectives(2, HOST), 2);
        assert_eq!(g.s.mission.objectives(2, GUEST), 2);
        verified(&g);
    }
}

#[test]
fn manual_obstacle_can_move_outside_setup_zone_without_weakening_normal_placement() {
    let mut g = G::new();
    g.squad(HOST, &[5]);
    g.squad(GUEST, &[2]);
    let id = g.setup_obstacles("coreasteroid5", Pose::default());
    let old = g.s.obstacles.clone();
    g.next();
    let pose = Pose::new(310_000, 144_000, 51_000);
    assert_eq!(
        g.rule(HOST, Action::PlaceObstacle { id, pose }),
        RuleError::WrongPhase
    );
    g.ok(GUEST, batch(&[SetObstaclePose { id, pose }]));
    assert_eq!(g.s.obstacles.token(id).unwrap().pose, Some(pose));
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.obstacles, old);
    verified(&g);
}

#[test]
fn full_stacks_remain_bounded_and_only_both_players_can_restore_the_last_entry() {
    use crate::action::MAX_UNDO;
    let (mut g, [ship, _, enemy, _]) = in_activation();
    for _ in 0..MAX_UNDO {
        g.ok(
            HOST,
            Action::AddToken {
                ship,
                token: Token::Stress,
            },
        );
        g.ok(
            GUEST,
            Action::AddToken {
                ship: enemy,
                token: Token::Stress,
            },
        );
    }
    let before = g.s.ships.clone();
    g.ok(GUEST, batch(&[focus(ship, 1)]));
    for p in PlayerId::ALL {
        assert_eq!(g.s.player(p).undo.len(), MAX_UNDO);
        g.err(p, Action::Undo);
    }
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.ships, before);
    assert!(g.undo(HOST));
    assert!(g.undo(GUEST));
    verified(&g);
}

#[test]
fn manual_turret_respects_front_rear_mount_on_either_players_ship() {
    use rules::TurretFacing::{self, Front, Left, Rear, Right};

    let mut g = G::new();
    let mut c = card(1);
    c.attacks[0].arc = "Single Turret Arc".into();
    c.turret_front_rear = true;
    let ship = g.squad_of(HOST, vec![c])[0];
    g.squad(GUEST, &[2]);
    g.face_off(200);
    let turn = |facing| RotateTurret { ship, facing };
    for facing in [Left, Right] {
        g.err(GUEST, batch(&[focus(ship, 1), turn(facing)]));
    }
    for facing in [Rear, Front] {
        let s = &g.s.ships[&ship];
        assert_eq!(TurretFacing::for_ship(s), &[Front, Rear]);
        assert_eq!(TurretFacing::only_rotation(s), Some(facing));
        g.ok(GUEST, batch(&[turn(facing)]));
        assert_eq!(g.s.ships[&ship].turret, facing);
        assert!(g.s.ships[&ship].actions.is_empty());
    }
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.ships[&ship].turret, Rear);
    verified(&g);
}

#[test]
fn manual_card_side_turret_and_reopened_step_have_no_ordinary_action_cost() {
    let mut g = G::new();
    let mut c = card(1);
    c.attacks[0].arc = "Single Turret Arc".into();
    c.upgrades.push(upgrade("test", 2, 0, true));
    let ship = g.squad_of(HOST, vec![c])[0];
    g.squad(GUEST, &[2]);
    g.face_off(200);
    g.next();
    g.dial(ship, Maneuver::straight(2));
    g.dial(2, Maneuver::straight(2));
    g.first_player(HOST);
    g.next();
    g.next();
    let before = g.s.clone();
    let facing = rules::TurretFacing::Left;
    g.ok(
        GUEST,
        batch(&[
            SetActionStep { ship, open: true },
            FlipCard { ship, card: 0 },
            RotateTurret { ship, facing },
            SetEngaged { ship, value: true },
        ]),
    );
    assert_eq!(rules::action_required(&g.s), Some(ship));
    let s = &g.s.ships[&ship];
    assert!(s.flipped.contains(&0));
    assert!(s.activated && s.engaged && s.actions.is_empty());
    assert_eq!(s.turret, facing);
    assert_eq!(s.counter(Counter::UpgradeCharges(0)), 2);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.ships, before.ships);
    assert_eq!(g.s.activation, before.activation);
    g.activate(ship);
    verified(&g);
}

#[test]
fn both_editors_can_open_and_close_the_same_system_step_and_reverse_it() {
    let mut g = G::new();
    g.squad(HOST, &[1]);
    g.squad(GUEST, &[2]);
    g.face_off(200);
    g.next();
    g.dial(1, Maneuver::straight(2));
    g.dial(2, Maneuver::straight(2));
    g.first_player(HOST);
    g.next();
    assert_eq!(g.s.phase, Phase::System);
    let open = SetActionStep {
        ship: 2,
        open: true,
    };
    let close = SetActionStep {
        ship: 2,
        open: false,
    };
    let rows = [row(HOST, open), row(GUEST, close)];
    let pending = manual::preview(&g.s, &rows[..1]).unwrap();
    assert_eq!(rules::action_required(&pending), None);
    assert_eq!(manual::open_action_step(&pending), Some(2));
    let closed = manual::preview(&g.s, &rows).unwrap();
    assert_eq!(manual::open_action_step(&closed), None);
    g.ok(HOST, batch(&[open]));
    assert_eq!(manual::open_action_step(&g.s), Some(2));
    g.ok(GUEST, batch(&[close]));
    assert_eq!(manual::open_action_step(&g.s), None);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(manual::open_action_step(&g.s), Some(2));
    g.ok(GUEST, batch(&[AdvancePhase]));
    assert_eq!(manual::open_action_step(&g.s), None);
    verified(&g);
}

#[test]
fn manual_skip_of_jam_choice_and_action_step_do_not_pay_or_start_a_card() {
    let (mut g, [ship, ..]) = in_activation();
    g.activate(ship);
    g.ok(
        HOST,
        Action::AddToken {
            ship,
            token: Token::Focus,
        },
    );
    g.ok(
        GUEST,
        Action::AddToken {
            ship,
            token: Token::Jam,
        },
    );
    let before = g.s.clone();
    assert_eq!(g.s.pending.len(), 1);
    assert_eq!(manual::open_action_step(&g.s), Some(ship));
    g.err(HOST, batch(&[AdvancePhase]));
    g.ok(
        HOST,
        batch(&[
            SkipPending { ship },
            SetActionStep { ship, open: false },
            ChangeToken {
                ship,
                token: Token::Jam,
                delta: -1,
            },
        ]),
    );
    assert_eq!(g.s.ships[&ship].token_count(Token::Focus), 1);
    assert!(g.s.pending.is_empty());
    assert_eq!(rules::action_required(&g.s), None);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.pending, before.pending);
    assert_eq!(g.s.activation, before.activation);
    verified(&g);
}
