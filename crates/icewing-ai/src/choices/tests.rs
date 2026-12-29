use super::*;
use crate::flight::tests::squad;
use icewing_core::{
    GameId,
    ability::{Mode, Num, Opt, RepairSel, ShipRef, Step, TokenType},
    apply,
    geometry::{Maneuver, Pose},
    rules::ability::{AbilityRef, Frame, Wait},
    signal::CardSlot,
    state::{
        DamageCard, DieColor, Pending,
        PlayerId::{Guest, Host},
    },
};

fn table() -> GameState {
    let mut st = GameState::new(GameId([7; 16]));
    let m = [Maneuver::straight(1)];
    squad(&mut st, Host, &[Pose::new(0, -150_000, 0)], &m);
    squad(&mut st, Guest, &[Pose::new(0, 120_000, 180_000)], &m);
    st
}

fn wait(st: &mut GameState, who: PlayerId, wait: Wait) {
    let steps = match &wait {
        Wait::Option(choices) => vec![Step::Choose(choices.clone())],
        _ => vec![],
    };
    st.abilities.runs.push(Frame {
        src: AbilityRef {
            ship: 2,
            card: CardSlot::Pilot,
            ability: 0,
        },
        owner: Guest,
        root: true,
        mode: Mode::Must,
        ctx: Default::default(),
        targets: vec![],
        started: true,
        cost: vec![],
        steps,
        pc: 0,
        each: vec![],
        wait: Some((who, wait)),
    });
}

#[test]
fn mandatory_roll_uses_spec_and_chooser_from_the_frame() {
    let mut st = table();
    wait(
        &mut st,
        Host,
        Wait::Roll {
            color: DieColor::Red,
            count: 2,
            roll: None,
        },
    );
    for level in [Level::Cadet, Level::Expert] {
        assert_eq!(required(&st, Guest, level), None);
        assert_eq!(
            required(&st, Host, level),
            Some(Decision::Roll(RollSpec::Ability {
                color: DieColor::Red,
                count: 2
            }))
        );
    }
}

#[test]
fn hidden_damage_is_a_group_even_when_the_engine_has_seen_a_card_before() {
    let mut st = table();
    let s = st.ships.get_mut(&2).unwrap();
    s.counters.insert(Counter::Hull, 3);
    s.damage = vec![
        DamageCard {
            faceup: false,
            kind: Some(DamageKind::DirectHit),
        },
        DamageCard {
            faceup: false,
            kind: None,
        },
    ];
    wait(
        &mut st,
        Guest,
        Wait::Repair {
            ship: 2,
            what: RepairSel::Any,
            roll: None,
        },
    );
    for _ in 0..2 {
        assert_eq!(
            required(&st, Guest, Level::Expert),
            Some(Decision::Roll(RollSpec::Index { n: 2 }))
        );
        st.ships.get_mut(&2).unwrap().damage.reverse();
    }
}

#[test]
fn jam_is_resolved_by_the_jammer_and_does_not_consume_a_stress() {
    let mut st = table();
    let victim = st.ships.get_mut(&1).unwrap();
    for token in [Token::Jam, Token::Focus, Token::Calculate, Token::Stress] {
        victim.tokens.insert(token, 1);
    }
    st.pending.push(Pending {
        ship: 1,
        owner: Guest,
        kind: PendingKind::Choice {
            choice: ChoiceKind::Jam,
        },
    });
    assert_eq!(required(&st, Host, Level::Expert), None);
    let Some(Decision::Play(a)) = required(&st, Guest, Level::Expert) else {
        panic!("jam left unanswered")
    };
    assert_eq!(
        a,
        Action::ResolveJam {
            ship: 1,
            token: Some(Token::Focus)
        }
    );
    apply(&mut st, Guest, &a).unwrap();
    assert!(st.pending.is_empty());
    assert_eq!(st.ships[&1].token_count(Token::Stress), 1);
}

#[test]
fn evaluating_options_does_not_change_the_table() {
    let mut st = table();
    let opts = [TokenType::Stress, TokenType::Focus].map(|t| Opt {
        label: format!("{t:?}"),
        cost: vec![],
        steps: vec![Step::Gain(ShipRef::This, t, Num::N(1))],
    });
    wait(&mut st, Guest, Wait::Option(Vec::from(opts)));
    let before = st.clone();
    assert_eq!(
        required(&st, Guest, Level::Expert),
        Some(Decision::Play(input(Input::Option(1))))
    );
    assert_eq!(st, before);
}

#[test]
fn a_pending_bump_never_causes_an_unrelated_dice_roll() {
    let mut st = table();
    st.pending.push(Pending {
        ship: 2,
        owner: Guest,
        kind: PendingKind::Roll {
            reason: RollReason::FriendlyOverlap,
        },
    });
    assert_eq!(
        required(&st, Guest, Level::Pilot),
        Some(Decision::Roll(RollSpec::FriendlyOverlap { ship: 2 }))
    );
    assert_eq!(required(&st, Host, Level::Pilot), None);
}

#[test]
fn owner_of_mine_picks_the_enemy_instead_of_the_first_base() {
    use icewing_core::{
        geometry::device::DeviceKind,
        rules::devices::{Device, DeviceChoice, DevicePrompt},
    };
    let mut st = table();
    st.phase = Phase::Activation;
    st.round = 2;
    st.ships.get_mut(&1).unwrap().pose.y = -21_000;
    st.ships.get_mut(&2).unwrap().pose.y = 21_000;
    st.devices.tokens.push(Device {
        id: 3,
        ship: 2,
        owner: Guest,
        kind: DeviceKind::ProximityMine,
        pose: Pose::default(),
        fuses: 0,
        damage: 0,
        charges: 0,
        engaged: false,
    });
    st.next_id = 4;
    st.devices.choice = Some(DeviceChoice {
        prompt: DevicePrompt::Mine(3),
        owner: Guest,
        targets: vec![2, 1],
    });
    assert_eq!(required(&st, Host, Level::Expert), None);
    assert_eq!(
        required(&st, Guest, Level::Expert),
        Some(Decision::Play(Action::ResolveDevice { target: 1 }))
    );
}

#[test]
fn guess_is_independent_of_the_other_players_commitment() {
    use icewing_core::{
        geometry::Direction,
        squad::{DialManeuver, Difficulty},
        state::Dial,
    };
    let mut st = table();
    st.phase = Phase::System;
    let s = st.ships.get_mut(&1).unwrap();
    s.card.as_mut().unwrap().dial.push(DialManeuver {
        maneuver: Maneuver::turn(Direction::Right, 1),
        difficulty: Difficulty::White,
    });
    wait(&mut st, Guest, Wait::GuessDial { ship: 1 });
    for commit in [[0; 32], [255; 32]] {
        st.dials.insert(
            1,
            Dial {
                owner: Host,
                commit,
                revealed: None,
                executed: false,
                shown: None,
            },
        );
        assert_eq!(
            required(&st, Guest, Level::Expert),
            Some(Decision::Play(input(Input::Option(0))))
        );
    }
}

#[test]
fn enemy_reroll_selects_successes_and_honors_the_reroll_mask() {
    use icewing_core::state::{AttackStep, DieFace, RollOutcome, RollResult};
    let mut st = table();
    st.phase = Phase::Engagement;
    st.round = 2;
    st.first_player = Some(Host);
    apply(
        &mut st,
        Host,
        &Action::Engage {
            ship: 1,
            target: 2,
            weapon: Default::default(),
        },
    )
    .unwrap();
    let attack = st.attack.as_mut().unwrap();
    attack.step = AttackStep::DefenderModifiesAttack;
    attack.attack_roll = Some(1);
    attack.rerolled[0] = 4;
    st.roll_results.insert(
        1,
        RollResult {
            owner: Host,
            outcome: RollOutcome::Dice {
                color: DieColor::Red,
                faces: vec![DieFace::Blank, DieFace::Hit, DieFace::Crit],
            },
        },
    );
    wait(
        &mut st,
        Guest,
        Wait::Reroll {
            min: 0,
            max: 2,
            faces: vec![],
            roll: None,
        },
    );
    let Some(Decision::Roll(RollSpec::ModReroll { dice, .. })) =
        required(&st, Guest, Level::Expert)
    else {
        panic!("no card reroll")
    };
    assert_eq!(dice, [1]);
    st.attack.as_mut().unwrap().rerolled[0] = 6;
    assert_eq!(
        required(&st, Guest, Level::Expert),
        Some(Decision::Play(input(Input::Done)))
    );
}

#[test]
fn salvage_drop_is_legal_and_favors_our_ship() {
    use icewing_core::{
        rules::{Point, mission::Scenario},
        state::Dial,
    };
    let mut st = table();
    apply(
        &mut st,
        Host,
        &Action::SetScenario {
            scenario: Scenario::Salvage,
        },
    )
    .unwrap();
    st.first_player = Some(Host);
    for (who, x, y) in [
        (Host, 0, -280),
        (Guest, 0, 280),
        (Host, -250, 130),
        (Guest, 250, -130),
    ] {
        apply(
            &mut st,
            who,
            &Action::PlaceSatellite {
                center: Point {
                    x: x * 1000,
                    y: y * 1000,
                },
                heading: 0,
            },
        )
        .unwrap();
    }
    st.phase = Phase::Activation;
    st.round = 2;
    let maneuver = Maneuver::straight(1);
    st.dials.insert(
        1,
        Dial {
            owner: Host,
            commit: [0; 32],
            revealed: Some(maneuver),
            shown: None,
            executed: false,
        },
    );
    for a in [
        Action::ExecuteManeuver { ship: 1, maneuver },
        Action::Tow { ship: 1, cache: 0 },
        Action::Jettison { ship: 1 },
    ] {
        apply(&mut st, Host, &a).unwrap();
    }
    assert_eq!(required(&st, Host, Level::Expert), None);
    let Some(Decision::Play(a @ Action::DropCache { center })) =
        required(&st, Guest, Level::Expert)
    else {
        panic!("no cache placement")
    };
    assert!(center.y > 0);
    apply(&mut st, Guest, &a).unwrap();
    assert!(st.mission.dropping().is_none());
}
