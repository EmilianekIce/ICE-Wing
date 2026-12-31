//! Kontrola wystawiania urządzeń, źródeł rzutów i przerwanych detonacji.
use super::*;
use crate::ability::{
    AbilitySpec, CardProgram, Cond, Cost, Ev, ExtraCard, ExtraKind, Limit, Mode, Num, PhaseAt,
    ShipRef, Step, Subject, TokenType, When,
};
use crate::action::{AbilityInput, ShipAction};
use crate::geometry::device::DeviceKind::{self, *};
use crate::rules::ability::Wait;

fn ability(when: When, steps: Vec<Step>) -> AbilitySpec {
    AbilitySpec {
        label: "Device".into(),
        when,
        mode: Mode::May,
        limit: Limit::PerMoment,
        cond: Cond::True,
        targets: vec![],
        cost: vec![],
        steps,
    }
}

fn game(kinds: &[DeviceKind], guests: &[Pose], y: i32) -> G {
    game_at_initiative(kinds, guests, y, 3)
}

fn game_at_initiative(kinds: &[DeviceKind], guests: &[Pose], y: i32, init: u8) -> G {
    let mut g = G::new();
    let mut squad = squad(&[1]);
    let c = &mut squad.ships[0];
    c.shields = 3;
    c.program.abilities = vec![
        ability(
            When::Event(Ev::DeviceDropped, Subject::This),
            vec![Step::FuseDevice],
        ),
        ability(
            When::Phase(Phase::System, PhaseAt::During),
            vec![Step::LaunchBomb(5)],
        ),
        ability(
            When::Event(Ev::Detonated, Subject::Any(Default::default())),
            vec![Step::Gain(ShipRef::Ev, TokenType::Stress, Num::N(1))],
        ),
    ];
    if kinds.contains(&Drk1) {
        use crate::ability::{LockOp, ShipSet, Side};
        for via_probe in [false, true] {
            let mut a = ability(
                When::Phase(Phase::System, PhaseAt::During),
                vec![Step::Lock(LockOp::Acquire {
                    who: ShipRef::This,
                    on: ShipRef::Target(0),
                })],
            );
            a.targets.push(ShipSet {
                side: Side::Enemy,
                range: Some((0, 3)),
                via_probe,
                ..ShipSet::default()
            });
            c.program.abilities.push(a);
        }
    }
    for &kind in kinds {
        let mut u = upgrade(kind.upgrade(), 2, 0, false);
        u.slot = "Device".into();
        let mut a = ability(
            When::Phase(Phase::System, PhaseAt::During),
            vec![Step::Drop { kind, speed: 1 }],
        );
        if let Commando(team) = kind {
            a.steps = vec![Step::DropCommando { team, front: false }];
            u.slot = "Crew".into();
        }
        if kind == BuzzSwarm {
            a.when = When::Phase(Phase::Engagement, PhaseAt::Start);
            a.steps = vec![Step::LaunchSwarm(None)];
        }
        if kind == Drk1 {
            a.when = When::Phase(Phase::End, PhaseAt::During);
            a.steps = vec![Step::DeployProbe(
                crate::geometry::device::Placement::straight(3, true),
            )];
        }
        a.cost = vec![Cost::Charge(1)];
        u.program.abilities.push(a);
        c.upgrades.push(u);
        let hit = Step::Damage {
            who: ShipRef::This,
            hits: Num::N(1),
            crits: Num::N(0),
        };
        let ion = Step::Gain(ShipRef::This, TokenType::Ion, Num::N(3));
        let steps = match kind {
            ProtonBomb => vec![Step::Damage {
                who: ShipRef::This,
                hits: Num::N(0),
                crits: Num::N(1),
            }],
            IonBomb => vec![ion],
            ConnerNet => vec![hit, ion],
            SeismicCharge => vec![hit],
            _ => vec![Step::Roll {
                color: crate::state::DieColor::Red,
                count: Num::N(2),
            }],
        };
        let mut effect = ability(When::Event(Ev::Detonated, Subject::This), steps);
        effect.mode = Mode::Must;
        if kind.is_team() {
            effect.when = When::Event(Ev::Overlapped, Subject::This);
            effect.steps = vec![Step::Gain(ShipRef::This, TokenType::Strain, Num::N(1))];
        }
        if kind == BuzzSwarm {
            effect.when = When::Event(Ev::Overlapped, Subject::This);
            effect.steps = vec![Step::Choose(
                [true, false]
                    .into_iter()
                    .map(|front| crate::ability::Opt {
                        label: format!("{front}"),
                        cost: vec![],
                        steps: vec![Step::AlignSwarm(front)],
                    })
                    .collect(),
            )];
        }
        if kind == Drk1 {
            effect.when = When::Event(Ev::Overlapped, Subject::This);
            effect.steps = vec![
                Step::Roll {
                    color: crate::state::DieColor::Red,
                    count: Num::N(1),
                },
                Step::DamageRemote(Num::Rolled(DieFace::Focus)),
            ];
        }
        squad.extras.push(ExtraCard {
            kind: if kind.is_remote() {
                ExtraKind::Remote
            } else {
                ExtraKind::Device
            },
            xws: kind.xws().into(),
            name: kind.name().into(),
            program: CardProgram {
                abilities: vec![effect],
                passives: vec![],
            },
        });
    }
    g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad,
        },
    );
    g.place(1, Pose::new(0, y, 0));
    if !guests.is_empty() {
        let ids = g.squad(GUEST, &vec![init; guests.len()]);
        for (&id, &p) in ids.iter().zip(guests) {
            g.place(id, p);
        }
    }
    g
}

fn start(g: &mut G) {
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::System,
            round: 1,
        },
    );
}

fn use_card(card: CardSlot, ability: u8) -> Action {
    Action::UseCardAbility {
        ship: 1,
        card,
        ability,
    }
}

fn drop_card(i: u8) -> Action {
    use_card(CardSlot::Upgrade(i), 0)
}

fn end_activation(g: &mut G) {
    g.next();
    assert_eq!(g.s.phase, Phase::Activation);
    while let Some(&ship) = g.current().first() {
        g.ok(g.owner(ship), Action::Pass { ship });
    }
    g.next();
}

#[test]
fn manual_devices_keep_their_ids_restore_locks_and_continue_the_fuse_countdown() {
    use crate::manual::{self, ManualOp::*, ManualRow};
    let mut g = game(&[IonBomb, Drk1], &[], 0);
    start(&mut g);
    let id = manual::next_device_id(&g.s).unwrap();
    assert!(manual::device_supported(&g.s, 1, IonBomb));
    assert!(!manual::device_supported(&g.s, 1, ProtonBomb));
    let action = |ops: Vec<_>| Action::ManualBatch {
        rows: ops
            .into_iter()
            .map(|op| ManualRow { player: GUEST, op })
            .collect(),
    };
    let add = |id, kind| AddDevice {
        id,
        ship: 1,
        kind,
        pose: Pose::new(0, 0, 180_000),
    };
    g.err(GUEST, action(vec![add(id + 1, IonBomb)]));
    g.err(GUEST, action(vec![add(id, ProtonBomb)]));
    let before = g.s.clone();
    g.ok(GUEST, action(vec![add(id, IonBomb)]));
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.ships, before.ships);
    assert_eq!(g.s.devices, before.devices);
    let next = manual::next_device_id(&g.s).unwrap();
    assert!(next > id);
    g.err(GUEST, action(vec![add(id, IonBomb)]));
    let id = next;
    let remote = id + 1;
    let lock = Token::Lock { target: remote };
    g.ok(
        GUEST,
        action(vec![
            add(id, IonBomb),
            add(remote, Drk1),
            SetDeviceFuses { id, value: 3 },
            ChangeToken {
                ship: 1,
                token: lock,
                delta: 1,
            },
        ]),
    );
    assert_eq!(g.s.devices.token(id).unwrap().fuses, 3);
    let original = g.s.clone();
    g.err(
        GUEST,
        action(vec![SetDeviceFuses {
            id: remote,
            value: 1,
        }]),
    );
    g.ok(HOST, action(vec![RemoveDevice { id: remote }]));
    assert!(g.s.devices.token(remote).is_none());
    assert_eq!(g.s.ships[&1].token_count(lock), 0);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.ships, original.ships);
    assert_eq!(g.s.devices, original.devices);
    end_activation(&mut g);
    assert_eq!(g.s.devices.token(id).unwrap().fuses, 2);
    verify(&g);
}

#[test]
fn manual_move_and_changes_of_phase_do_not_detonate_or_spend_the_fuse() {
    use crate::manual::{ManualOp, ManualRow};
    let mut g = game(&[IonBomb], &[], 0);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    g.ok(HOST, use_card(CardSlot::Pilot, 0));
    let old = g.s.devices.clone();
    let id = old.tokens[0].id;
    let pose = Pose::new(0, 0, 30_000);
    let rows = [
        ManualOp::SetDevicePose { id, pose },
        ManualOp::AdvancePhase,
        ManualOp::AdvancePhase,
    ]
    .map(|op| ManualRow { player: GUEST, op })
    .to_vec();
    g.ok(GUEST, Action::ManualBatch { rows });
    assert_eq!(g.s.phase, Phase::Engagement);
    let d = g.s.devices.token(id).unwrap();
    assert_eq!((d.pose, d.fuses), (pose, 1));
    assert_eq!(g.s.ships[&1].token_count(Token::Ion), 0);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    assert_eq!(g.s.devices, old);
    assert_eq!(g.s.phase, Phase::System);
    verify(&g);
}

fn verify(g: &G) {
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    let save = SaveFile::new(g.s.clone(), vec![]);
    let restored = SaveFile::from_bytes(&save.to_bytes())
        .unwrap()
        .checked_restore()
        .unwrap();
    assert_eq!(state_hash(&g.s), state_hash(&restored));
    assert_eq!(restored, g.s);
}

#[test]
fn xwa_gyro_cockpit_charges_only_placed_detonators_and_refunds_a_lost_second() {
    use crate::ability::DeviceChange;

    let template = game(&[ThermalDetonator], &[], 0);
    let Action::SpawnSquad { squad, .. } = &template.log[0].action else {
        unreachable!()
    };
    let mut squad = squad.clone();
    let ship = &mut squad.ships[0];
    ship.charges = 2;
    let a = &mut ship.upgrades[0].program.abilities[0];
    a.cost = vec![Cost::Charge(2)];
    a.steps.push(Step::Drop {
        kind: ThermalDetonator,
        speed: 2,
    });
    for (second, dir) in [(false, Direction::Left), (true, Direction::Right)] {
        let mut side = ability(
            When::Phase(Phase::System, PhaseAt::During),
            vec![Step::AdjustDevice {
                change: DeviceChange::PaidSide(dir),
                second,
            }],
        );
        side.limit = Limit::Unlimited;
        ship.ship_program.abilities.push(side);
    }
    // Po pierwszym zrzucie pilot może wydać ostatni ładunek na inną zdolność.
    ship.program.abilities[0].cost = vec![Cost::Charge(1)];
    let mut g = G::new();
    g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad,
        },
    );
    g.place(1, Pose::default());
    start(&mut g);
    g.ok(HOST, use_card(CardSlot::ShipAbility, 0));
    g.ok(HOST, use_card(CardSlot::ShipAbility, 1));
    assert_eq!(g.cnt(1, Counter::Charges), 2);
    g.set(1, Counter::Charges, 1);
    g.err(HOST, drop_card(0));
    assert!(g.undo(HOST));
    g.ok(HOST, drop_card(0));
    assert_eq!(g.cnt(1, Counter::Charges), 1);
    assert_eq!(g.cnt(1, Counter::UpgradeCharges(0)), 0);
    assert_eq!(g.s.devices.tokens.len(), 1);
    verify(&g);
    let second = Action::ResolveDevice { target: 1 };
    g.err(GUEST, second.clone());
    g.ok(HOST, second.clone());
    assert_eq!(g.cnt(1, Counter::Charges), 0);
    assert_eq!(g.s.devices.tokens.len(), 2);
    assert!(g.undo(HOST));
    assert_eq!(g.cnt(1, Counter::Charges), 1);
    g.ok(HOST, use_card(CardSlot::Pilot, 0));
    g.ok(HOST, second);
    assert_eq!(g.cnt(1, Counter::Charges), 0);
    assert_eq!(g.cnt(1, Counter::UpgradeCharges(0)), 1);
    assert_eq!(g.s.devices.tokens.len(), 1);
    assert!(g.s.devices.choice.is_none());
    verify(&g);
    assert!(g.undo(HOST));
    assert_eq!(g.cnt(1, Counter::UpgradeCharges(0)), 0);
    assert!(g.s.devices.choice.is_some());
    verify(&g);
}

#[test]
fn xwa_player_order_and_independent_choices_between_simultaneous_bombs() {
    let template = game(&[IonBomb], &[], 0);
    let Action::SpawnSquad { squad, .. } = &template.log[0].action else {
        unreachable!()
    };
    let mut squad = squad.clone();
    squad.ships.push(squad.ships[0].clone());
    let mut g = G::new();
    for player in [HOST, GUEST] {
        g.ok(
            player,
            Action::SpawnSquad {
                player,
                squad: squad.clone(),
            },
        );
    }
    for id in 1..=4 {
        g.place(id, Pose::new(-300_000 + (id as i32 - 1) * 200_000, 0, 0));
    }
    let first = g.first_player(HOST);
    let second = first.opponent();
    start(&mut g);
    for ship in 1..=4 {
        g.ok(
            g.owner(ship),
            Action::UseCardAbility {
                ship,
                card: CardSlot::Upgrade(0),
                ability: 0,
            },
        );
    }
    end_activation(&mut g);
    let a = if first == HOST { 5 } else { 7 };
    let b = if first == HOST { 7 } else { 5 };
    let pick = |target| Action::ResolveDevice { target };
    let choice = g.s.devices.choice.clone().unwrap();
    assert_eq!(choice.owner, first);
    assert_eq!(choice.targets, [a, a + 1]);
    g.err(second, pick(b));
    g.err(first, pick(b));
    g.err(first, Action::NextPhase);
    verify(&g);
    g.ok(first, pick(a + 1));
    assert_eq!(g.s.ship(a - 3).unwrap().token_count(Token::Ion), 3);
    assert!(g.undo(first));
    assert_eq!(g.s.devices.choice.as_ref(), Some(&choice));
    g.ok(first, pick(a + 1));
    // Po pierwszym wybuchu pozostaje czas na dobrowolny skutek karty.
    g.ok(HOST, use_card(CardSlot::Pilot, 2));
    assert_eq!(g.s.ship(a - 3).unwrap().token_count(Token::Stress), 1);
    g.ok(first, pick(a));
    assert_eq!(g.s.devices.choice.as_ref().unwrap().owner, second);
    g.err(first, pick(b));
    g.ok(second, pick(b));
    assert!(!g.undo(first));
    verify(&g);
    g.ok(second, pick(b + 1));
    assert!(g.s.devices.choice.is_none());
    assert!(g.s.devices.tokens.is_empty());
    g.next();
    assert_eq!(g.s.phase, Phase::Engagement);
    verify(&g);
}

#[test]
fn xwa_device_outside_mat_rejected_before_cost_and_second_card_shares_limit() {
    let mut g = game(&[IonBomb, ProtonBomb], &[], -401_000);
    start(&mut g);
    assert_eq!(g.rule(HOST, drop_card(0)), RuleError::DeviceOffBoard);
    assert_eq!(g.s.ship(1).unwrap().counter(Counter::UpgradeCharges(0)), 2);
    let mut g = game(&[IonBomb, ProtonBomb], &[], 0);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    let d = g.s.devices.tokens[0];
    assert_eq!(d.pose, Pose::new(0, -75_500, 180_000));
    assert_eq!(g.rule(HOST, drop_card(1)), RuleError::DeviceUsed);
    assert!(g.undo(HOST));
    assert!(g.s.devices.tokens.is_empty());
    assert_eq!(g.s.ship(1).unwrap().counter(Counter::UpgradeCharges(0)), 2);
    g.ok(HOST, drop_card(1));
    assert!(g.s.devices.tokens[0].id > d.id);
    verify(&g);
}

#[test]
fn xwa_fuse_delays_one_activation_only_and_undo_restores_it() {
    let mut g = game(&[IonBomb], &[], 0);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    g.ok(HOST, use_card(CardSlot::Pilot, 0));
    g.err(HOST, use_card(CardSlot::Pilot, 0));
    assert_eq!(g.s.devices.tokens[0].fuses, 1);
    end_activation(&mut g);
    assert_eq!(g.s.devices.tokens[0].fuses, 0);
    assert_eq!(g.s.ship(1).unwrap().token_count(Token::Ion), 0);
    assert!(g.undo(HOST));
    assert_eq!(g.s.devices.tokens[0].fuses, 1);
    g.next();
    assert_eq!(g.s.devices.tokens[0].fuses, 0);
    g.ok(HOST, Action::Pass { ship: 1 });
    g.next();
    g.next();
    g.dial(1, Maneuver::straight(1));
    g.first_player(HOST);
    g.next();
    end_activation(&mut g);
    assert_eq!(g.s.ship(1).unwrap().token_count(Token::Ion), 3);
    assert!(g.s.devices.tokens.is_empty());
    verify(&g);
}

fn trajectory_game(kind: DeviceKind) -> G {
    use crate::ability::{DeviceChange, Window};

    let template = game(&[kind], &[], 0);
    let Action::SpawnSquad { squad, .. } = &template.log[0].action else {
        unreachable!()
    };
    let mut squad = squad.clone();
    let ship = &mut squad.ships[0];
    if kind == ThermalDetonator {
        let mut pair = ship.upgrades[0].program.abilities[0].clone();
        pair.cost = vec![Cost::Charge(2)];
        pair.steps.push(Step::Drop { kind, speed: 2 });
        ship.upgrades[0].program.abilities.push(pair);
    }
    let mut bombardier = upgrade("skilledbombardier", 0, 0, false);
    bombardier.slot = "Gunner".into();
    for second in [false, true] {
        let mut launch = ability(
            When::Phase(Phase::System, PhaseAt::During),
            vec![Step::AdjustDevice {
                change: DeviceChange::LaunchFive,
                second,
            }],
        );
        launch.limit = Limit::Unlimited;
        ship.ship_program.abilities.push(launch);
        for change in [DeviceChange::Faster, DeviceChange::Slower] {
            let mut speed = ability(
                When::Window(Window::BeforeDrop),
                vec![Step::AdjustDevice { change, second }],
            );
            speed.limit = Limit::Unlimited;
            bombardier.program.abilities.push(speed);
        }
    }
    ship.upgrades.push(bombardier);
    let mut g = G::new();
    g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad,
        },
    );
    g.place(1, Pose::default());
    start(&mut g);
    g
}

#[test]
fn xwa_trajectory_pair_options_require_two_thermals_and_switch_without_blocking() {
    let first = || use_card(CardSlot::ShipAbility, 0);
    let second = || use_card(CardSlot::ShipAbility, 1);
    for kind in [ProtonBomb, ProximityMine, ThermalDetonator] {
        let mut g = trajectory_game(kind);
        g.set(1, Counter::UpgradeCharges(0), 1);
        g.err(HOST, first());
        g.err(HOST, second());
        if kind == ProximityMine {
            g.err(HOST, use_card(CardSlot::Pilot, 1));
            g.ok(HOST, drop_card(0));
        } else {
            g.ok(HOST, use_card(CardSlot::Pilot, 1));
            assert_eq!(g.s.devices.tokens[0].pose, Pose::new(0, 235_500, 0));
        }
        assert_eq!(g.cnt(1, Counter::UpgradeCharges(0)), 0);
        verify(&g);
    }

    let mut g = trajectory_game(ThermalDetonator);
    g.ok(HOST, first());
    g.ok(HOST, second());
    assert_eq!(g.s.devices.adjustments(1).count(), 1);
    assert!(g.undo(HOST));
    assert_eq!(g.s.devices.adjustments(1).next().unwrap().ability, 0);
    g.ok(HOST, first());
    assert_eq!(g.s.devices.adjustments(1).count(), 0);
    g.ok(HOST, second());
    g.ok(HOST, use_card(CardSlot::Upgrade(0), 1));
    g.ok(HOST, Action::ResolveDevice { target: 1 });
    assert_eq!(g.s.devices.tokens[0].pose, Pose::new(0, -75_500, 180_000));
    assert_eq!(g.s.devices.tokens[1].pose, Pose::new(0, 235_500, 0));
    assert_eq!(g.cnt(1, Counter::UpgradeCharges(0)), 0);
    verify(&g);
}

#[test]
fn xwa_skilled_bombardier_shortens_only_the_launched_thermal_in_either_click_order() {
    for selected in [0_u8, 1] {
        let launch = use_card(CardSlot::ShipAbility, selected);
        let slower = use_card(CardSlot::Upgrade(1), selected * 2 + 1);
        for order in [[&slower, &launch], [&launch, &slower]] {
            let mut g = trajectory_game(ThermalDetonator);
            for action in order {
                g.ok(HOST, action.clone());
            }
            assert_eq!(g.s.devices.adjustments(1).count(), 2);
            let mut expected = [
                Pose::new(0, -75_500, 180_000),
                Pose::new(0, -115_500, 180_000),
            ];
            expected[usize::from(selected)] = Pose::new(0, 195_500, 0);

            g.ok(HOST, use_card(CardSlot::Upgrade(0), 1));
            assert_eq!(g.s.devices.tokens.len(), 1);
            assert_eq!(g.s.devices.tokens[0].pose, expected[0]);
            assert_eq!(g.cnt(1, Counter::UpgradeCharges(0)), 0);
            verify(&g);
            let finish = Action::ResolveDevice { target: 1 };
            g.err(GUEST, finish.clone());
            g.ok(HOST, finish.clone());
            assert_eq!(g.s.devices.tokens.len(), 2);
            assert_eq!(g.s.devices.tokens[1].pose, expected[1]);
            assert!(g.undo(HOST));
            assert_eq!(g.s.devices.tokens.len(), 1);
            g.ok(HOST, finish);
            assert_eq!(g.s.devices.tokens[1].pose, expected[1]);
            assert_eq!(g.cnt(1, Counter::UpgradeCharges(0)), 0);
            verify(&g);
        }
    }
}

#[test]
fn xwa_skilled_bombardier_switches_speed_and_undo_restores_the_choice() {
    let mut g = trajectory_game(ThermalDetonator);
    let faster = || use_card(CardSlot::Upgrade(1), 0);
    let slower = || use_card(CardSlot::Upgrade(1), 1);
    let pair = || use_card(CardSlot::Upgrade(0), 1);
    g.ok(HOST, faster());
    g.ok(HOST, use_card(CardSlot::ShipAbility, 0));
    // Prosta 6 nie istnieje. Nie wystawiaj żadnego żetonu ani nie pobieraj kosztu.
    assert_eq!(g.rule(HOST, pair()), RuleError::DeviceTemplate);
    assert!(g.s.devices.tokens.is_empty());
    assert_eq!(g.cnt(1, Counter::UpgradeCharges(0)), 2);
    g.ok(HOST, slower());
    assert_eq!(g.s.devices.adjustments(1).count(), 2);
    assert!(g.undo(HOST));
    assert_eq!(g.rule(HOST, pair()), RuleError::DeviceTemplate);
    g.ok(HOST, slower());
    g.ok(HOST, slower());
    // Powtórne kliknięcie usuwa tylko zmianę prędkości.
    assert_eq!(g.s.devices.adjustments(1).count(), 1);
    g.ok(HOST, pair());
    assert_eq!(g.s.devices.tokens[0].pose, Pose::new(0, 235_500, 0));
    assert!(g.undo(HOST));
    assert_eq!(g.cnt(1, Counter::UpgradeCharges(0)), 2);
    assert!(g.undo(HOST));
    g.ok(HOST, pair());
    g.ok(HOST, Action::ResolveDevice { target: 1 });
    assert_eq!(g.s.devices.tokens[0].pose, Pose::new(0, 195_500, 0));
    assert_eq!(g.s.devices.tokens[1].pose, Pose::new(0, -115_500, 180_000));
    verify(&g);
}

#[test]
fn xwa_skilled_bombardier_failed_template_does_not_carry_to_the_next_round() {
    let mut g = trajectory_game(ThermalDetonator);
    g.ok(HOST, use_card(CardSlot::Upgrade(1), 1));
    assert_eq!(
        g.rule(HOST, use_card(CardSlot::Upgrade(0), 1)),
        RuleError::DeviceTemplate
    );
    assert_eq!(g.s.devices.adjustments(1).count(), 1);
    end_activation(&mut g);
    assert_eq!(g.s.devices.adjustments(1).count(), 0);
    g.ok(HOST, Action::Pass { ship: 1 });
    g.next();
    g.next();
    g.dial(1, Maneuver::straight(1));
    g.first_player(HOST);
    g.next();
    assert_eq!((g.s.phase, g.s.round), (Phase::System, 2));
    g.ok(HOST, use_card(CardSlot::ShipAbility, 0));
    g.ok(HOST, use_card(CardSlot::Upgrade(0), 1));
    g.ok(HOST, Action::ResolveDevice { target: 1 });
    assert_eq!(g.s.devices.tokens[0].pose, Pose::new(0, 235_500, 0));
    assert_eq!(g.s.devices.tokens[1].pose, Pose::new(0, -115_500, 180_000));
    verify(&g);
}

#[test]
fn xwa_trajectory_selection_uses_selected_charge_and_rolls_belong_to_victim() {
    let mut g = game(&[IonBomb, ProtonBomb], &[Pose::new(0, 320_000, 0)], 0);
    start(&mut g);
    g.ok(HOST, use_card(CardSlot::Pilot, 1));
    let select = |i| Action::AbilityInput {
        input: AbilityInput::Card(CardSlot::Upgrade(i)),
    };
    g.err(GUEST, select(1));
    g.err(HOST, select(9));
    g.ok(HOST, select(1));
    let s = g.s.ship(1).unwrap();
    assert_eq!(
        (
            s.counter(Counter::UpgradeCharges(0)),
            s.counter(Counter::UpgradeCharges(1))
        ),
        (2, 1)
    );
    assert_eq!(g.s.devices.tokens[0].pose, Pose::new(0, 235_500, 0));
    end_activation(&mut g);
    assert_eq!(g.s.phase, Phase::Activation);
    assert_eq!(g.s.abilities.waiting(), Some((2, GUEST)));
    verify(&g);
    g.err(HOST, Action::NextPhase);
    let ev = g.fair_roll(
        GUEST,
        RollSpec::Damage {
            ship: 2,
            hits: 0,
            crits: 1,
        },
    );
    assert!(ev.contains(&Event::BombEffect {
        ship: 2,
        owner: HOST
    }));
    assert!(g.s.ship(2).unwrap().damage[0].faceup);
    g.next();
    assert_eq!(g.s.phase, Phase::Engagement);
    verify(&g);
}

#[test]
fn xwa_cluster_assigns_victims_before_choosing_the_first_detonation() {
    use crate::rules::devices::DevicePrompt;
    let mut g = game(
        &[ClusterMine],
        &[
            Pose::new(-22_000, -80_000, 0),
            Pose::new(22_000, -80_000, 0),
        ],
        0,
    );
    start(&mut g);
    g.ok(HOST, drop_card(0));
    let c = g.s.devices.choice.clone().unwrap();
    assert_eq!(c.prompt, DevicePrompt::Mine(4));
    assert_eq!(c.targets, [2, 3]);
    let pick = |target| Action::ResolveDevice { target };
    g.err(GUEST, pick(2));
    g.err(HOST, pick(5));
    g.ok(HOST, pick(3));
    assert_eq!(
        g.s.devices.choice.as_ref().unwrap().prompt,
        DevicePrompt::Order
    );
    assert_eq!(g.s.devices.choice.as_ref().unwrap().targets, [4, 5, 6]);
    assert!(g.undo(HOST));
    assert_eq!(g.s.devices.choice.as_ref(), Some(&c));
    g.ok(HOST, pick(2));
    g.ok(HOST, pick(4));
    assert_eq!(g.s.abilities.waiting(), Some((2, GUEST)));
    g.fair_roll(
        GUEST,
        RollSpec::Ability {
            color: crate::state::DieColor::Red,
            count: 2,
        },
    );
    assert_eq!(g.s.devices.choice.as_ref().unwrap().targets, [5, 6]);
    verify(&g);
}

#[test]
fn xwa_blaze_after_all_rolls_survives_one_round_then_expires_with_undo() {
    let mut g = game(&[BlazerBomb], &[], 0);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    end_activation(&mut g);
    assert!(g.s.devices.tokens.is_empty());
    verify(&g);
    g.fair_roll(
        HOST,
        RollSpec::Ability {
            color: crate::state::DieColor::Red,
            count: 2,
        },
    );
    let fire = g.s.devices.tokens[0];
    assert_eq!((fire.kind, fire.fuses, fire.pose.y), (Blaze, 1, -128_500));
    if g.s.phase == Phase::Activation {
        g.next();
    }
    g.ok(HOST, Action::Pass { ship: 1 });
    g.next();
    g.next();
    assert_eq!(g.s.devices.tokens[0].fuses, 0);
    assert!(g.undo(HOST));
    assert_eq!(g.s.devices.tokens, [fire]);
    g.next();
    g.dial(1, Maneuver::straight(1));
    g.first_player(HOST);
    g.next();
    end_activation(&mut g);
    g.ok(HOST, Action::Pass { ship: 1 });
    g.next();
    g.next();
    assert!(g.s.devices.tokens.is_empty());
    assert!(g.undo(HOST));
    assert_eq!(g.s.devices.tokens[0].fuses, 0);
    g.next();
    verify(&g);
}

#[test]
fn xwa_device_mine_under_two_ships_owner_chooses_and_undo_restores_choice() {
    let mut g = game(
        &[ConnerNet],
        &[
            Pose::new(-22_000, -101_000, 0),
            Pose::new(22_000, -101_000, 0),
        ],
        0,
    );
    start(&mut g);
    g.ok(HOST, drop_card(0));
    let c = g.s.devices.choice.clone().unwrap();
    assert_eq!(c.targets, vec![2, 3]);
    verify(&g);
    g.err(GUEST, Action::ResolveDevice { target: 2 });
    g.err(HOST, Action::ResolveDevice { target: 1 });
    g.err(HOST, Action::NextPhase);
    g.ok(HOST, Action::ResolveDevice { target: 3 });
    assert_eq!(g.s.abilities.waiting(), Some((3, GUEST)));
    assert!(g.undo(HOST));
    assert_eq!(g.s.devices.choice.as_ref(), Some(&c));
    g.ok(HOST, Action::ResolveDevice { target: 2 });
    g.fair_roll(
        GUEST,
        RollSpec::Damage {
            ship: 2,
            hits: 1,
            crits: 0,
        },
    );
    assert_eq!(g.s.ship(2).unwrap().token_count(Token::Ion), 3);
    assert_eq!(g.s.ship(3).unwrap().token_count(Token::Ion), 0);
    assert!(g.s.devices.tokens.is_empty());
    verify(&g);
}

#[test]
fn user_mine_triggers_on_crossing_but_cannot_be_locked() {
    let mut g = game(&[ProximityMine], &[Pose::new(-120_000, -95_000, 90_000)], 0);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    let target = g.s.devices.tokens[0].id;
    assert!(!g.s.lock_target(target));
    g.ok(
        GUEST,
        Action::ExecuteManeuver {
            ship: 2,
            maneuver: Maneuver::straight(5),
        },
    );
    assert!(g.s.devices.tokens.is_empty());
    assert_eq!(g.s.ship(2).unwrap().token_count(Token::Lock { target }), 0);
    assert!(matches!(
        g.s.abilities.runs.last().unwrap().wait,
        Some((GUEST, Wait::Roll { count: 2, .. }))
    ));
    assert!(g.undo(GUEST));
    assert!(g.s.devices.on_table(target));
    assert!(!g.s.lock_target(target));
    verify(&g);
}

#[test]
fn xwa_decloak_and_device_mutually_exclusive_even_across_undo() {
    let mut g = game(&[IonBomb], &[], 0);
    start(&mut g);
    let a = Action::ExecuteActionMove {
        ship: 1,
        action_move: ActionMove::DecloakForward,
    };
    assert_eq!(g.rule(HOST, a.clone()), RuleError::NotCloaked);
    g.give(1, Token::Cloak, 1);
    g.ok(HOST, a.clone());
    assert_eq!(g.s.ship(1).unwrap().token_count(Token::Cloak), 0);
    assert_eq!(g.rule(HOST, drop_card(0)), RuleError::DeviceUsed);
    assert!(g.undo(HOST));
    assert_eq!(g.s.ship(1).unwrap().token_count(Token::Cloak), 1);
    g.ok(HOST, drop_card(0));
    assert_eq!(g.rule(HOST, a), RuleError::DeviceUsed);
    verify(&g);
}

#[test]
fn xwa_seismic_can_hit_an_electro_chaff_cloud_and_the_fuse_preserves_its_lock() {
    let template = game(&[SeismicCharge], &[], 0);
    let Action::SpawnSquad { squad, .. } = &template.log[0].action else {
        unreachable!()
    };
    let mut g = G::new();
    g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad: squad.clone(),
        },
    );
    let mut other = squad.clone();
    let u = &mut other.ships[0].upgrades[0];
    u.card.xws = ElectroChaff.upgrade().into();
    u.program.abilities[0].steps = vec![Step::PlaceObstacle {
        kind: ElectroChaff,
        bank: None,
    }];
    g.ok(
        GUEST,
        Action::SpawnSquad {
            player: GUEST,
            squad: other,
        },
    );
    g.place(1, Pose::new(0, 76_000, 0));
    g.place(2, Pose::new(0, -212_500, 0));
    start(&mut g);
    g.ok(
        GUEST,
        Action::UseCardAbility {
            ship: 2,
            card: CardSlot::Upgrade(0),
            ability: 0,
        },
    );
    let cloud = g.s.devices.tokens[0];
    let lock = Token::Lock { target: cloud.id };
    g.give(2, lock, 1);
    g.ok(HOST, drop_card(0));
    end_activation(&mut g);
    let choice = g.s.devices.choice.clone().unwrap();
    assert_eq!(choice.targets, [cloud.id]);
    let select = Action::ResolveDevice { target: cloud.id };
    g.err(GUEST, select.clone());
    g.ok(HOST, select.clone());
    assert_eq!(
        g.s.devices.tokens,
        [crate::rules::devices::Device { fuses: 0, ..cloud }]
    );
    assert_eq!(g.s.ship(2).unwrap().token_count(lock), 1);
    assert!(g.undo(HOST));
    assert_eq!(g.s.devices.tokens[0], cloud);
    assert_eq!(g.s.devices.choice.as_ref(), Some(&choice));
    g.ok(HOST, select);
    g.fair_roll(
        HOST,
        RollSpec::Damage {
            ship: 1,
            hits: 1,
            crits: 0,
        },
    );
    g.next();
    assert_eq!(g.s.phase, Phase::Engagement);
    while let Some(&ship) = g.current().first() {
        g.ok(g.owner(ship), Action::Pass { ship });
    }
    g.next();
    g.next();
    assert!(!g.s.devices.on_table(cloud.id));
    assert_eq!(g.s.ship(2).unwrap().token_count(lock), 0);
    assert!(g.undo(HOST));
    assert!(g.s.devices.on_table(cloud.id));
    assert_eq!(g.s.ship(2).unwrap().token_count(lock), 1);
    verify(&g);
}

#[test]
fn xwa_seismic_choice_removes_rock_and_locks_with_undo_and_snapshot() {
    let mut g = game(&[SeismicCharge], &[Pose::new(0, -200_000, 0)], 78_000);
    let target = g.setup_obstacles("coreasteroid0", Pose::default());
    start(&mut g);
    g.give(2, Token::Lock { target }, 1);
    g.ok(HOST, drop_card(0));
    end_activation(&mut g);
    assert_eq!(g.s.devices.choice.as_ref().unwrap().targets, vec![target]);
    verify(&g);
    g.err(HOST, Action::ResolveDevice { target: target + 1 });
    g.ok(HOST, Action::ResolveDevice { target });
    assert!(!g.s.obstacles.on_table(target));
    assert_eq!(g.s.ship(2).unwrap().token_count(Token::Lock { target }), 0);
    assert!(g.undo(HOST));
    assert!(g.s.obstacles.on_table(target));
    assert_eq!(g.s.ship(2).unwrap().token_count(Token::Lock { target }), 1);
    g.ok(HOST, Action::ResolveDevice { target });
    g.fair_roll(
        HOST,
        RollSpec::Damage {
            ship: 1,
            hits: 1,
            crits: 0,
        },
    );
    assert_eq!(g.s.ship(1).unwrap().counter(Counter::Shields), 2);
    verify(&g);
}

#[test]
fn xwa_cluster_mines_are_separate_and_unrecoverable() {
    let mut g = game(&[ClusterMine], &[], 0);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    assert_eq!(g.s.devices.tokens.len(), 3);
    assert_eq!(
        g.s.devices
            .tokens
            .iter()
            .filter(|d| d.kind == ClusterMineSide)
            .count(),
        2
    );
    g.next();
    g.ok(HOST, Action::Pass { ship: 1 });
    g.err(
        HOST,
        Action::PerformAction {
            ship: 1,
            action: ShipAction::Reload { card: 0 },
            difficulty: Difficulty::White,
        },
    );
    verify(&g);
}

#[test]
fn xwa_bomb_owner_picks_one_of_multiple_affected_ships_after_click() {
    let mut g = game(
        &[IonBomb],
        &[Pose::new(0, -200_000, 0), Pose::new(300_000, 0, 0)],
        0,
    );
    start(&mut g);
    g.ok(HOST, drop_card(0));
    end_activation(&mut g);
    assert!(!g.s.abilities.busy());
    g.ok(HOST, use_card(CardSlot::Pilot, 2));
    let pick = |id| Action::AbilityInput {
        input: AbilityInput::Ships(vec![id]),
    };
    g.err(GUEST, pick(2));
    g.err(HOST, pick(3));
    g.ok(HOST, pick(2));
    assert_eq!(g.s.ship(1).unwrap().token_count(Token::Stress), 0);
    assert_eq!(g.s.ship(2).unwrap().token_count(Token::Stress), 1);
    verify(&g);
}

#[test]
fn user_bomb_cannot_be_locked_and_invalid_device_is_rejected() {
    let mut g = game(&[ProtonBomb], &[Pose::new(0, -200_000, 0)], 0);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    let target = g.s.devices.tokens[0].id;
    let mut invalid = g.s.clone();
    invalid.devices.tokens[0].pose = Pose::new(0, -457_000, 0);
    assert!(invalid.validate().is_err());
    invalid.devices.tokens[0] = g.s.devices.tokens[0];
    invalid.devices.tokens[0].id = 2;
    assert!(invalid.validate().is_err());
    assert!(!g.s.lock_target(target));
    assert!(g.s.devices.on_table(target));
    verify(&g);
}

#[test]
fn xwa_deal_facedown_bypasses_shields_and_does_not_trigger_suffered_damage() {
    let mut g = G::new();
    let mut s = squad(&[1]);
    let c = &mut s.ships[0];
    c.shields = 2;
    c.program.abilities = vec![ability(
        When::Phase(Phase::System, PhaseAt::During),
        vec![Step::DealFacedown(ShipRef::This)],
    )];
    g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad: s,
        },
    );
    start(&mut g);
    g.ok(HOST, use_card(CardSlot::Pilot, 0));
    let ship = g.s.ship(1).unwrap();
    assert_eq!(ship.counter(Counter::Shields), 2);
    assert_eq!(ship.counter(Counter::Hull), 2);
    assert_eq!(ship.damage.len(), 1);
    assert!(!ship.damage[0].faceup);
    assert!(
        g.s.abilities
            .moments
            .iter()
            .any(|m| m.ev == Ev::DamageCardDealt)
    );
    assert!(
        !g.s.abilities
            .moments
            .iter()
            .any(|m| m.ev == Ev::DamageSuffered)
    );
    assert!(g.undo(HOST));
    assert_eq!(g.s.ship(1).unwrap().counter(Counter::Hull), 3);
    assert!(g.s.ship(1).unwrap().damage.is_empty());
    verify(&g);
}

#[test]
fn xwa_delayed_fuses_lets_owner_pick_a_side_mine_after_center_has_detonated() {
    let mut g = game(&[ClusterMine], &[Pose::new(0, -80_000, 0)], 0);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    g.fair_roll(
        GUEST,
        RollSpec::Ability {
            color: crate::state::DieColor::Red,
            count: 2,
        },
    );
    assert_eq!(g.s.devices.tokens.len(), 2);
    g.ok(HOST, use_card(CardSlot::Pilot, 0));
    let pick = Action::AbilityInput {
        input: AbilityInput::Option(1),
    };
    g.err(GUEST, pick.clone());
    g.ok(HOST, pick);
    assert_eq!(g.s.devices.tokens[0].fuses, 0);
    assert_eq!(g.s.devices.tokens[1].fuses, 1);
    g.ok(HOST, use_card(CardSlot::Pilot, 0));
    assert_eq!(g.s.devices.tokens[0].fuses, 1);
    g.err(HOST, use_card(CardSlot::Pilot, 0));
    verify(&g);
}

fn probe_game(enemy_y: i32, kinds: &[DeviceKind]) -> G {
    let mut g = game(kinds, &[Pose::new(0, enemy_y, 180_000)], 0);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::End,
            round: 1,
        },
    );
    g.ok(HOST, drop_card(0));
    g.err(HOST, drop_card(0));
    assert_eq!(g.s.devices.remote(3).unwrap().pose, Pose::new(0, 158100, 0));
    g.next();
    for id in 1..=2 {
        g.dial(id, Maneuver::straight(1));
    }
    g.first_player(HOST);
    g.next();
    g
}

#[test]
fn xwa_probe_relocation_is_owned_once_and_undoable() {
    let mut g = probe_game(350000, &[Drk1]);
    let relocate = |guide| Action::RelocateProbe {
        device: 3,
        guide,
        bank: None,
    };
    g.err(GUEST, relocate(0));
    g.err(HOST, relocate(5));
    for guide in 0..5 {
        g.ok(HOST, relocate(guide));
        g.err(HOST, relocate(1));
        if guide == 0 {
            assert_eq!(g.s.devices.remote(3).unwrap().pose.y, 41900);
        }
        assert!(g.undo(HOST));
        assert_eq!(g.s.devices.remote(3).unwrap().pose.y, 158100);
    }
    verify(&g);
}

#[test]
fn xwa_probe_overlap_is_an_enemy_roll_and_does_not_block_maneuver() {
    let mut g = probe_game(238100, &[Drk1]);
    g.next();
    g.ok(HOST, Action::Pass { ship: 1 });
    g.activate(2);
    assert_eq!(g.s.ship(2).unwrap().pose.y, 158100);
    assert_eq!(g.s.abilities.waiting(), Some((2, GUEST)));
    verify(&g);
    let roll = g.s.next_roll;
    g.fair_roll(
        GUEST,
        RollSpec::Ability {
            color: crate::state::DieColor::Red,
            count: 1,
        },
    );
    let RollOutcome::Dice { faces, .. } = &g.s.roll_results[&roll].outcome else {
        panic!()
    };
    assert_eq!(g.s.devices.on_table(3), faces[0] != DieFace::Focus);
    verify(&g);
}

#[test]
fn xwa_probe_defends_with_three_dice_and_no_ship_tokens() {
    let mut g = probe_game(340000, &[Drk1]);
    end_activation(&mut g);
    assert_eq!(g.s.phase, Phase::Engagement);
    g.ok(
        GUEST,
        Action::Engage {
            ship: 2,
            target: 3,
            weapon: Default::default(),
        },
    );
    assert_eq!(rules::defense_dice(&g.s), 3);
    assert_eq!(g.s.attack.as_ref().unwrap().range, 2);
    g.attack_step(false);
    assert_eq!(rules::step_player(&g.s), Some(HOST));
    let attack = g.s.attack.as_ref().unwrap().attack_roll.unwrap();
    g.ok(
        GUEST,
        Action::SetDieFace {
            roll: attack,
            die: 0,
            face: DieFace::Crit,
        },
    );
    g.attack_step(false);
    g.attack_step(false);
    g.attack_step(false);
    let defense = g.s.attack.as_ref().unwrap().defense_roll.unwrap();
    for die in 0..3 {
        g.ok(
            HOST,
            Action::SetDieFace {
                roll: defense,
                die,
                face: DieFace::Blank,
            },
        );
    }
    verify(&g);
    let events = g.resolve_attack(false);
    assert!(events.iter().any(|e|matches!(e,Event::DamageSuffered{ship:3,cards,..} if !cards.is_empty() && cards.iter().all(|c|!c.faceup))));
    assert!(!g.s.devices.on_table(3));
    verify(&g);
}

#[test]
fn xwa_probe_extends_only_friendly_lock_and_jam() {
    for (y, kind) in [
        (400000, ShipAction::Lock { target: 2 }),
        (260000, ShipAction::Jam { target: 2 }),
    ] {
        let mut g = probe_game(y, &[Drk1]);
        g.next();
        g.ok(HOST, Action::Pass { ship: 1 });
        g.ok(
            HOST,
            Action::PerformAction {
                ship: 1,
                action: kind,
                difficulty: Difficulty::White,
            },
        );
        if y == 400000 {
            assert_eq!(
                g.s.ship(1).unwrap().token_count(Token::Lock { target: 2 }),
                1
            );
        } else {
            assert_eq!(g.s.ship(2).unwrap().token_count(Token::Jam), 1);
        }
        verify(&g);
    }
}

#[test]
fn xwa_probe_blast_removes_locks_and_undo_restores_both() {
    let mut g = probe_game(350000, &[Drk1, IonBomb]);
    g.ok(
        HOST,
        Action::RelocateProbe {
            device: 3,
            guide: 0,
            bank: None,
        },
    );
    g.ok(HOST, drop_card(1));
    let lock = Token::Lock { target: 3 };
    g.give(2, lock, 1);
    end_activation(&mut g);
    assert!(!g.s.devices.on_table(3));
    assert_eq!(g.s.ship(2).unwrap().token_count(lock), 0);
    verify(&g);
    assert!(g.undo(HOST));
    assert!(g.s.devices.on_table(3));
    assert_eq!(g.s.ship(2).unwrap().token_count(lock), 1);
    verify(&g);
}

#[test]
fn xwa_probe_rolls_for_thermal_blast_without_receiving_strain() {
    let mut g = probe_game(350000, &[Drk1, ThermalDetonator]);
    g.ok(
        HOST,
        Action::RelocateProbe {
            device: 3,
            guide: 0,
            bank: None,
        },
    );
    g.ok(HOST, drop_card(1));
    end_activation(&mut g);
    assert_eq!(g.s.abilities.waiting(), Some((1, HOST)));
    let red = crate::state::DieColor::Red;
    g.fair_roll(
        HOST,
        RollSpec::Ability {
            color: red,
            count: 2,
        },
    );
    assert_eq!(g.s.abilities.waiting(), Some((3, HOST)));
    verify(&g);
    let roll = g.s.next_roll;
    g.fair_roll(
        HOST,
        RollSpec::Ability {
            color: red,
            count: 1,
        },
    );
    let RollOutcome::Dice { faces, .. } = &g.s.roll_results[&roll].outcome else {
        panic!()
    };
    assert_eq!(
        g.s.devices.on_table(3),
        !matches!(faces[0], DieFace::Hit | DieFace::Crit)
    );
    assert!(!g.s.abilities.busy());
    verify(&g);
}

#[test]
fn xwa_buzz_controller_selects_guides_after_enemy_moves() {
    let mut g = game(&[BuzzSwarm], &[Pose::new(0, 240700, 180000)], 0);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    g.ok(HOST, drop_card(0));
    g.err(
        HOST,
        Action::RelocateProbe {
            device: 3,
            guide: 0,
            bank: None,
        },
    );
    g.ok(GUEST, Action::Pass { ship: 2 });
    g.ok(HOST, Action::Pass { ship: 1 });
    g.next();
    g.next();
    for id in 1..=2 {
        g.dial(id, Maneuver::straight(1));
    }
    g.first_player(HOST);
    g.next();
    g.next();
    g.ok(HOST, Action::Pass { ship: 1 });
    g.activate(2);
    assert_eq!(g.s.abilities.waiting(), Some((2, HOST)));
    verify(&g);
    let pick = |i| Action::AbilityInput {
        input: AbilityInput::Option(i),
    };
    g.err(GUEST, pick(0));
    g.ok(HOST, pick(0));
    assert_eq!(g.s.devices.remote(3).unwrap().pose.y, 120000);
    assert!(g.undo(HOST));
    g.ok(HOST, pick(1));
    assert_eq!(g.s.devices.remote(3).unwrap().pose.y, 201400);
    verify(&g);
    g.next();
    g.ok(GUEST, Action::Pass { ship: 2 });
    g.ok(HOST, Action::Pass { ship: 1 });
    g.next();
    assert_eq!(g.s.abilities.waiting(), Some((2, GUEST)));
    verify(&g);
}

#[test]
fn xwa_both_squads_place_sensor_buoys_in_player_order() {
    let mut g = G::new();
    let mut carrier = card(1);
    carrier
        .upgrades
        .push(upgrade("sensorbuoysuite", 0, 0, false));
    g.squad_of(HOST, vec![carrier.clone()]);
    g.squad_of(GUEST, vec![carrier]);
    let place = |actor, x| Action::PlaceBuoy {
        ship: if actor == HOST { 1 } else { 2 },
        center: crate::rules::Point { x, y: 0 },
        heading: 15000,
    };
    assert_eq!(g.rule(HOST, place(HOST, 0)), RuleError::FirstPlayerMissing);
    let first = g.first_player(HOST);
    let second = first.opponent();
    assert_eq!(g.rule(second, place(second, 0)), RuleError::BuoyTurn);
    g.ok(first, place(first, -180000));
    assert_eq!(g.rule(second, place(second, 0)), RuleError::BuoyTurn);
    g.ok(first, place(first, -60000));
    g.ok(second, place(second, 60000));
    assert!(g.undo(second));
    assert!(g.undo(first));
    assert_eq!(g.rule(second, place(second, 0)), RuleError::BuoyTurn);
    g.ok(first, place(first, -60000));
    g.ok(second, place(second, 60000));
    g.ok(second, place(second, 180000));
    g.next();
}

#[test]
fn xwa_buoys_are_separate_targets_with_two_hull_and_lock_cleanup() {
    let mut g = G::new();
    let mut carrier = card(1);
    carrier
        .upgrades
        .push(upgrade("sensorbuoysuite", 0, 0, false));
    g.squad_of(HOST, vec![carrier]);
    g.squad(GUEST, &[5, 4]);
    g.place(1, Pose::new(-90000, -390000, 0));
    g.place(2, Pose::new(-30000, 200000, 180000));
    g.place(3, Pose::new(30000, 200000, 180000));
    let place = |x| Action::PlaceBuoy {
        ship: 1,
        center: crate::rules::Point { x, y: 0 },
        heading: 0,
    };
    g.err(GUEST, place(0));
    g.err(HOST, place(240000));
    g.ok(HOST, place(0));
    g.err(HOST, Action::NextPhase);
    g.ok(HOST, place(-150000));
    assert!(g.undo(HOST));
    g.err(HOST, Action::NextPhase);
    g.ok(HOST, place(-150000));
    g.err(HOST, place(40000));
    let red = g.s.devices.tokens[0].id;
    let blue = g.s.devices.tokens[1].id;
    assert_eq!(g.s.devices.remote(red).unwrap().kind, RedBuoy);
    assert_eq!(g.s.devices.remote(blue).unwrap().kind, BlueBuoy);
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    let lock = Token::Lock { target: red };
    g.give(3, lock, 1);
    for ship in [2, 3] {
        g.ok(
            GUEST,
            Action::Engage {
                ship,
                target: red,
                weapon: Default::default(),
            },
        );
        assert_eq!(rules::defense_dice(&g.s), 3);
        g.attack_step(false);
        let roll = g.s.attack.as_ref().unwrap().attack_roll.unwrap();
        for die in 0..3 {
            g.ok(
                GUEST,
                Action::SetDieFace {
                    roll,
                    die,
                    face: if die == 0 {
                        DieFace::Crit
                    } else {
                        DieFace::Blank
                    },
                },
            );
        }
        for _ in 0..3 {
            g.attack_step(false);
        }
        let roll = g.s.attack.as_ref().unwrap().defense_roll.unwrap();
        for die in 0..3 {
            g.ok(
                HOST,
                Action::SetDieFace {
                    roll,
                    die,
                    face: DieFace::Blank,
                },
            );
        }
        g.resolve_attack(false);
        assert_eq!(g.s.devices.remote(blue).unwrap().damage, 0);
        if ship == 2 {
            assert_eq!(g.s.devices.remote(red).unwrap().damage, 1);
            assert_eq!(g.s.ship(3).unwrap().token_count(lock), 1);
        } else {
            assert!(g.s.devices.remote(red).is_none());
            assert_eq!(g.s.ship(3).unwrap().token_count(lock), 0);
        }
        verify(&g);
    }
}

const TEAM: DeviceKind = Commando(crate::geometry::device::Team::ClanWren);

fn team_game(guests: &[Pose]) -> G {
    let mut g = game(&[TEAM, ProtonBomb], guests, 0);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    g
}

#[test]
fn xwa_commando_drop_and_relocate_strain_each_enemy_and_restore_on_undo() {
    let mut g = team_game(&[
        Pose::new(-22_000, -75_000, 0),
        Pose::new(22_000, -75_000, 0),
        Pose::new(0, -185_000, 0),
    ]);
    for id in [2, 3] {
        assert_eq!(g.s.ship(id).unwrap().token_count(Token::Strain), 1);
    }
    g.err(HOST, drop_card(1));
    let relocate = |m| Action::RelocateTeam {
        device: 5,
        template: m,
    };
    let forward = relocate(Some(Maneuver::straight(2)));
    g.err(HOST, forward.clone());
    g.next();
    g.err(GUEST, forward.clone());
    g.err(HOST, relocate(Some(Maneuver::bank(Direction::Right, 1))));
    g.ok(HOST, forward.clone());
    assert_eq!(
        g.s.devices.remote(5).unwrap().pose,
        Pose::new(0, -185300, 180000)
    );
    assert_eq!(g.s.ship(4).unwrap().token_count(Token::Strain), 1);
    g.err(HOST, forward.clone());
    assert!(g.undo(HOST));
    assert_eq!(g.s.ship(4).unwrap().token_count(Token::Strain), 0);
    assert_eq!(
        g.s.devices.remote(5).unwrap().pose,
        Pose::new(0, -75100, 180000)
    );
    g.ok(HOST, Action::Pass { ship: 1 });
    g.err(HOST, forward);
    verify(&g);
}

#[test]
fn user_commando_can_move_once_at_engagement_start() {
    let mut g = team_game(&[Pose::new(220000, -75000, 0)]);
    end_activation(&mut g);
    let mv = Action::RelocateTeam {
        device: 3,
        template: Some(Maneuver::straight(2)),
    };
    g.ok(HOST, mv.clone());
    g.err(HOST, mv);
    verify(&g);
}

#[test]
fn xwa_commando_range_zero_blocks_other_targets_without_spending() {
    let mut g = team_game(&[Pose::new(0, -75000, 0), Pose::new(0, -200000, 0)]);
    end_activation(&mut g);
    for ship in [2, 3] {
        g.ok(GUEST, Action::Pass { ship });
    }
    assert_eq!(
        g.rule(
            HOST,
            Action::Engage {
                ship: 4,
                target: 3,
                weapon: Weapon::default()
            }
        ),
        RuleError::TeamEnemyAtZero
    );
    assert_eq!(g.s.devices.remote(4).unwrap().charges, 2);
    g.ok(HOST, Action::Pass { ship: 4 });
    assert_eq!(g.current(), [1]);
    assert!(g.undo(HOST));
    assert_eq!(g.current(), [4]);
    verify(&g);
}

#[test]
fn xwa_commando_attack_uses_its_own_charge_and_one_optional_change() {
    let mut g = team_game(&[Pose::new(0, -200000, 0)]);
    let attack = Action::Engage {
        ship: 3,
        target: 2,
        weapon: Weapon::default(),
    };
    end_activation(&mut g);
    g.err(HOST, attack.clone());
    g.ok(GUEST, Action::Pass { ship: 2 });
    assert_eq!(g.current(), [3]);
    g.err(GUEST, attack.clone());
    g.err(
        HOST,
        Action::Engage {
            ship: 3,
            target: 2,
            weapon: Weapon::Card { card: 0 },
        },
    );
    g.ok(HOST, attack.clone());
    assert_eq!(g.s.devices.remote(3).unwrap().charges, 1);
    assert!(g.undo(HOST));
    assert_eq!(g.s.devices.remote(3).unwrap().charges, 2);
    g.ok(HOST, attack);
    assert_eq!(rules::attack_dice(&g.s), 3);
    assert_eq!(rules::defense_dice(&g.s), 2);
    g.attack_step(false);
    let change = Action::ModifyDice {
        source: crate::state::ModSource::Commando,
        dice: vec![0],
    };
    g.err(GUEST, change.clone());
    let roll = g.s.attack.as_ref().unwrap().attack_roll.unwrap();
    for die in 0..3 {
        g.ok(
            HOST,
            Action::SetDieFace {
                roll,
                die,
                face: DieFace::Focus,
            },
        );
    }
    g.attack_step(false);
    g.ok(HOST, change.clone());
    let again = Action::ModifyDice {
        source: crate::state::ModSource::Commando,
        dice: vec![1],
    };
    g.err(HOST, again.clone());
    verify(&g);
    assert!(g.undo(HOST));
    g.ok(HOST, again);
    assert!(
        matches!(&g.s.roll_results[&roll].outcome, RollOutcome::Dice{faces,..}
        if faces == &[DieFace::Focus,DieFace::Hit,DieFace::Focus])
    );
    g.resolve_attack(false);
    g.ok(HOST, Action::Pass { ship: 1 });
    g.next();
    assert!(!g.s.devices.remote(3).unwrap().engaged);
    assert_eq!(g.s.devices.remote(3).unwrap().charges, 1);
    verify(&g);
}

#[test]
fn xwa_commando_drop_outside_the_mat_is_refused_and_relocation_can_flee() {
    let mut g = game(&[TEAM], &[], -380000);
    start(&mut g);
    g.err(HOST, drop_card(0));
    assert_eq!(g.s.ship(1).unwrap().counter(Counter::UpgradeCharges(0)), 2);
    let mut g = game(&[TEAM], &[], -300000);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    g.next();
    g.ok(
        HOST,
        Action::RelocateTeam {
            device: 2,
            template: Some(Maneuver::straight(2)),
        },
    );
    assert!(!g.s.devices.on_table(2));
    assert!(g.undo(HOST));
    assert!(g.s.devices.on_table(2));
    verify(&g);
}

#[test]
fn xwa_commando_destroyed_at_its_initiative_can_return_fire_until_step_ends() {
    let mut g = game_at_initiative(&[TEAM], &[Pose::new(0, -180_000, 0)], 0, 2);
    start(&mut g);
    g.ok(HOST, drop_card(0));
    end_activation(&mut g);
    g.ok(
        GUEST,
        Action::Engage {
            ship: 2,
            target: 3,
            weapon: Weapon::default(),
        },
    );
    g.attack_step(false);
    let roll = g.s.attack.as_ref().unwrap().attack_roll.unwrap();
    for die in 0..3 {
        g.ok(
            GUEST,
            Action::SetDieFace {
                roll,
                die,
                face: DieFace::Hit,
            },
        );
    }
    for _ in 0..3 {
        g.attack_step(false);
    }
    let roll = g.s.attack.as_ref().unwrap().defense_roll.unwrap();
    for die in 0..2 {
        g.ok(
            HOST,
            Action::SetDieFace {
                roll,
                die,
                face: DieFace::Blank,
            },
        );
    }
    g.resolve_attack(false);
    assert_eq!(g.s.devices.remote(3).unwrap().damage, 2);
    assert_eq!(g.current(), [3]);
    verify(&g);
    g.ok(
        HOST,
        Action::Engage {
            ship: 3,
            target: 2,
            weapon: Weapon::default(),
        },
    );
    g.resolve_attack(false);
    assert!(!g.s.devices.on_table(3));
    assert_eq!(g.current(), [1]);
    verify(&g);
}

#[test]
fn xwa_probe_allows_card_lock_without_extending_an_ordinary_target_filter() {
    let mut g = probe_game(400_000, &[Drk1]);
    g.err(HOST, use_card(CardSlot::Pilot, 3));
    g.ok(HOST, use_card(CardSlot::Pilot, 4));
    let pick = Action::AbilityInput {
        input: AbilityInput::Ships(vec![2]),
    };
    g.err(GUEST, pick.clone());
    g.ok(HOST, pick);
    assert_eq!(
        g.s.ship(1).unwrap().token_count(Token::Lock { target: 2 }),
        1
    );
    verify(&g);
    assert!(g.undo(HOST));
    assert_eq!(
        g.s.ship(1).unwrap().token_count(Token::Lock { target: 2 }),
        0
    );
    verify(&g);
}

#[test]
fn xwa_inquisitor_can_prevent_a_commando_range_bonus_and_undo_the_cost() {
    use crate::ability::{Hook, Until, Window};
    let mut g = game(&[TEAM], &[], 0);
    let mut defender = card(5);
    defender.force = 2;
    let mut prevent = ability(
        When::Window(Window::BeforeAttackRoll),
        vec![Step::Timed {
            hook: Hook::RangeBonus,
            value: 0,
            who: ShipRef::Attacker,
            until: Until::EndOfAttack,
            per: None,
        }],
    );
    prevent.cond = Cond::All(vec![
        Cond::Is(ShipRef::This, ShipRef::Defender),
        Cond::RangeBonusAttack,
    ]);
    prevent.cost = vec![Cost::Force(1)];
    defender.program.abilities.push(prevent);
    g.squad_of(GUEST, vec![defender]);
    g.place(2, Pose::new(0, -200_000, 0));
    start(&mut g);
    g.ok(HOST, drop_card(0));
    end_activation(&mut g);
    g.ok(GUEST, Action::Pass { ship: 2 });
    g.ok(
        HOST,
        Action::Engage {
            ship: 3,
            target: 2,
            weapon: Weapon::default(),
        },
    );
    assert_eq!(rules::attack_dice(&g.s), 3);
    let spend = Action::UseCardAbility {
        ship: 2,
        card: CardSlot::Pilot,
        ability: 0,
    };
    g.ok(GUEST, spend.clone());
    assert_eq!(g.s.ship(2).unwrap().counter(Counter::Force), 1);
    assert_eq!(rules::attack_dice(&g.s), 2);
    verify(&g);
    assert!(g.undo(GUEST));
    assert_eq!(g.s.ship(2).unwrap().counter(Counter::Force), 2);
    assert_eq!(rules::attack_dice(&g.s), 3);
    g.ok(GUEST, spend);
    g.resolve_attack(false);
    assert!(g.s.abilities.timed.is_empty());
    verify(&g);
}

#[test]
fn xwa_defender_measures_both_arcs_and_spends_a_lock_on_a_commando() {
    use crate::ability::{ArcSel, Side, Window};
    use ShipRef::{Attacker, This};
    let mut g = game(&[TEAM], &[], 0);
    let mut defender = card(5);
    let mut spend = ability(When::Window(Window::BeforeAttackRoll), vec![]);
    spend.cond = Cond::All(vec![
        Cond::InArc {
            of: This,
            target: Attacker,
            arc: ArcSel::Firing,
        },
        Cond::InArc {
            of: Attacker,
            target: This,
            arc: ArcSel::Front,
        },
        Cond::HasLock {
            who: This,
            on: Attacker,
        },
        Cond::Not(Box::new(Cond::Side(Attacker, Side::Enemy))),
    ]);
    spend.cost = vec![Cost::LockOn(Attacker)];
    defender.program.abilities.push(spend);
    defender.program.abilities.push(ability(
        When::Window(Window::AtInitiative(1)),
        vec![Step::Gain(This, TokenType::Stress, Num::N(1))],
    ));
    g.squad_of(GUEST, vec![defender]);
    g.place(2, Pose::new(0, -200_000, 0));
    start(&mut g);
    g.ok(HOST, drop_card(0));
    let lock = Token::Lock { target: 3 };
    g.give(2, lock, 1);
    end_activation(&mut g);
    g.ok(GUEST, Action::Pass { ship: 2 });
    let lower = Action::UseCardAbility {
        ship: 2,
        card: CardSlot::Pilot,
        ability: 1,
    };
    g.err(GUEST, lower.clone());
    g.ok(
        HOST,
        Action::Engage {
            ship: 3,
            target: 2,
            weapon: Weapon::default(),
        },
    );
    let use_lock = Action::UseCardAbility {
        ship: 2,
        card: CardSlot::Pilot,
        ability: 0,
    };
    g.ok(GUEST, use_lock.clone());
    assert_eq!(g.s.ship(2).unwrap().token_count(lock), 0);
    assert!(g.undo(GUEST));
    assert_eq!(g.s.ship(2).unwrap().token_count(lock), 1);
    g.ok(GUEST, use_lock);
    verify(&g);
    g.resolve_attack(false);
    g.ok(GUEST, lower);
    verify(&g);
}
