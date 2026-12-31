use super::*;
mod combos;
use crate::flight::tests::squad;
use icewing_core::{
    ability::{AbilitySpec, Ev, Num, Res, ShipRef, Step, Subject, When, Window},
    action::ShipAction,
    apply,
    geometry::{Maneuver, Pose},
    signal::CardSlot,
    squad::{BarEntry, Difficulty},
    state::{
        ActionKind, AttackStep, Dial, DieColor, DieFace, ModSource, Phase, RollOutcome, RollResult,
        RollSpec,
    },
};

const ME: PlayerId = PlayerId::Host;
const FOE: PlayerId = PlayerId::Guest;
const ONE: Maneuver = Maneuver::straight(1);

fn battle(foes: &[Pose]) -> GameState {
    let mut st = GameState::new(Default::default());
    squad(&mut st, ME, &[Pose::default()], &[ONE]);
    squad(&mut st, FOE, foes, &[ONE]);
    st.phase = Phase::Engagement;
    st.first_player = Some(ME);
    st.round = 2;
    st
}

fn shot(ship: ObjectId, target: ObjectId) -> Option<Decision> {
    Some(Decision::Play(Action::Engage {
        ship,
        target,
        weapon: Weapon::default(),
    }))
}

#[test]
fn master_fires_the_less_flexible_wingman_first_at_equal_initiative() {
    let mut st = battle(&[
        Pose::new(-90_000, 175_000, 0),
        Pose::new(90_000, 175_000, 0),
    ]);
    let mut ally = st.ships[&1].clone();
    ally.pose = Pose::new(200_000, 10_000, 0);
    st.ships.insert(4, ally);
    st.next_id = 5;
    assert_eq!(engage_order(&st, ME, Level::Master), shot(4, 3));
    assert_eq!(engage_order(&st, FOE, Level::Master), None);
}

#[test]
fn master_leaves_an_already_covered_kill_for_the_next_shooter() {
    let mut st = battle(&[
        Pose::new(-90_000, 175_000, 0),
        Pose::new(90_000, 175_000, 0),
    ]);
    for id in [2, 3] {
        st.ships
            .get_mut(&id)
            .unwrap()
            .counters
            .insert(Counter::Hull, 1);
    }
    let mut ally = st.ships[&1].clone();
    ally.pose = Pose::new(-200_000, 10_000, 0);
    ally.card.as_mut().unwrap().initiative = 2;
    st.ships.insert(4, ally);
    st.next_id = 5;
    assert_eq!(engage_order(&st, ME, Level::Master), shot(1, 3));
    st.ships.get_mut(&4).unwrap().pose.x *= -1;
    assert_eq!(engage_order(&st, ME, Level::Master), shot(1, 2));
}

#[test]
fn master_values_a_real_return_shot_before_lower_initiative() {
    let mut st = battle(&[
        Pose::new(-90_000, 175_000, 0),
        Pose::new(90_000, 175_000, 180_000),
    ]);
    for id in [2, 3] {
        let s = st.ships.get_mut(&id).unwrap();
        s.counters.insert(Counter::Hull, 1);
        s.card.as_mut().unwrap().initiative = 2;
    }
    assert_eq!(engage(&st, ME, 1, Level::Master), shot(1, 3));
    st.ships
        .get_mut(&3)
        .unwrap()
        .card
        .as_mut()
        .unwrap()
        .initiative = 3;
    assert_eq!(engage(&st, ME, 1, Level::Master), shot(1, 2));
}

#[test]
fn master_will_play_for_half_points_to_take_the_lead_on_the_last_round() {
    let mut st = battle(&[
        Pose::new(-40_000, 120_000, 0),
        Pose::new(40_000, 170_000, 0),
    ]);
    st.round = mission::LAST_ROUND;
    st.players[0].score = 40;
    st.players[1].score = 46;
    st.ships
        .get_mut(&2)
        .unwrap()
        .counters
        .insert(Counter::Hull, 1);
    st.ships.get_mut(&3).unwrap().card.as_mut().unwrap().points = 16;
    st.ships.get_mut(&1).unwrap().tokens.insert(Token::Focus, 1);
    assert_eq!(engage(&st, ME, 1, Level::Master), shot(1, 3));
}

#[test]
fn removing_the_only_opponent_in_chance_changes_both_awards() {
    let mut setup = GameState::new(Default::default());
    apply(
        &mut setup,
        ME,
        &Action::SetScenario {
            scenario: mission::Scenario::ChanceEngagement,
        },
    )
    .unwrap();
    let mut st = battle(&[Pose::new(0, 160_000, 0), Pose::new(0, 320_000, 0)]);
    st.mission = setup.mission;
    assert_eq!(actions::awards(&st, ME, None), [2, 2]);
    assert_eq!(actions::awards(&st, ME, Some(2)), [4, 0]);
    assert_eq!(actions::awards(&st, ME, Some(3)), [2, 2]);
}

#[test]
fn trilogy_target_selection_projects_symmetric_zone_awards_on_removal() {
    let mut st = battle(&[Pose::new(0, 60_000, 0), Pose::new(-246_000, 0, 0)]);
    st.mission.scenario = mission::Scenario::Trilogy(mission::trilogy::Battle::Bunker);
    st.round = 4;
    assert_eq!(actions::awards(&st, ME, None), [0, 4]);
    assert_eq!(actions::awards(&st, ME, Some(2)), [4, 2]);
    assert_eq!(actions::awards(&st, FOE, Some(2)), [2, 4]);
    st.round = 6;
    assert_eq!(actions::awards(&st, ME, None), [0, 0]);
    assert_eq!(actions::awards(&st, ME, Some(2)), [4, 0]);
}

#[test]
fn master_takes_the_decisive_last_round_satellite_but_avoids_a_redundant_one() {
    let mut setup = GameState::new(Default::default());
    apply(
        &mut setup,
        ME,
        &Action::SetScenario {
            scenario: mission::Scenario::Scramble,
        },
    )
    .unwrap();
    setup.first_player = Some(ME);
    for (player, y) in [(ME, 280_000), (FOE, -280_000)] {
        apply(
            &mut setup,
            player,
            &Action::PlaceSatellite {
                center: rules::Point { x: 0, y },
                heading: 0,
            },
        )
        .unwrap();
    }
    let mut st = activate(Pose::new(0, 250_000, 0), &[ActionKind::Focus]);
    st.round = mission::LAST_ROUND;
    st.ships.get_mut(&2).unwrap().activated = true;
    st.mission = setup.mission;
    assert_eq!(
        activate_action(&st, ME, 1, Level::Master),
        Some(Decision::Play(Action::Scramble {
            ship: 1,
            satellite: 0
        }))
    );
    let mut earlier = st.clone();
    earlier.ships.get_mut(&1).unwrap().pose.y = 280_000;
    apply(
        &mut earlier,
        ME,
        &Action::Scramble {
            ship: 1,
            satellite: 1,
        },
    )
    .unwrap();
    st.mission = earlier.mission;
    assert_eq!(actions::awards(&st, ME, None), [4, 0]);
    assert_eq!(
        activate_action(&st, ME, 1, Level::Master),
        Some(Decision::Play(Action::PerformAction {
            ship: 1,
            action: ShipAction::Focus,
            difficulty: Difficulty::White
        }))
    );
}

#[test]
fn master_prefers_one_focus_to_spending_two_defensive_tokens() {
    use DieFace::*;
    let mut st = dice_window(
        AttackStep::DefenderModifiesDefense,
        vec![Hit, Hit, Blank],
        vec![Blank, Focus, Focus],
    );
    let s = st.ships.get_mut(&2).unwrap();
    s.tokens.insert(Token::Focus, 1);
    s.tokens.insert(Token::Evade, 1);
    let Some(Decision::Play(act)) = combat(&st, FOE, Level::Master) else {
        panic!()
    };
    apply(&mut st, FOE, &act).unwrap();
    assert!(!rules::outcome(&st).unwrap().hit);
    assert_eq!(st.ships[&2].token_count(Token::Evade), 1);
    assert_eq!(st.ships[&2].token_count(Token::Focus), 0);
}

#[test]
fn master_keeps_a_lock_when_natural_defense_cannot_save_the_target() {
    use DieFace::*;
    let mut st = dice_window(
        AttackStep::AttackerModifiesAttack,
        vec![Hit, Crit, Blank],
        vec![],
    );
    let s = st.ships.get_mut(&2).unwrap();
    s.counters.insert(Counter::Hull, 1);
    s.card.as_mut().unwrap().agility = 1;
    let lock = Token::Lock { target: 2 };
    st.ships.get_mut(&1).unwrap().tokens.insert(lock, 1);
    assert_eq!(
        combat(&st, ME, Level::Master),
        Some(Decision::Play(Action::EndDiceStep))
    );
    st.ships.get_mut(&2).unwrap().card.as_mut().unwrap().agility = 2;
    assert_eq!(
        combat(&st, ME, Level::Master),
        Some(Decision::Roll(RollSpec::ModReroll {
            source: ModSource::Token(lock),
            dice: vec![2]
        }))
    );
}

#[test]
fn master_uses_a_free_multi_die_reroll_before_spending_the_lock() {
    let mut st = dice_window(
        AttackStep::AttackerModifiesAttack,
        vec![DieFace::Blank; 3],
        vec![],
    );
    let s = st.ships.get_mut(&1).unwrap();
    s.tokens.insert(Token::Lock { target: 2 }, 1);
    s.card
        .as_mut()
        .unwrap()
        .program
        .abilities
        .push(pilot_ability(
            When::Window(Window::ModifyAttackDice),
            Step::DiceReroll {
                max: Num::N(127),
                faces: vec![],
            },
        ));
    assert_eq!(
        combat(&st, ME, Level::Master),
        Some(Decision::Play(Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Pilot,
            ability: 0
        }))
    );
}

#[test]
fn master_plans_a_linked_lock_and_rechecks_after_the_focus() {
    let mut st = activate(
        Pose::new(0, 250_000, 0),
        &[ActionKind::Lock, ActionKind::Focus],
    );
    st.ships
        .get_mut(&1)
        .unwrap()
        .card
        .as_mut()
        .unwrap()
        .bar
        .as_mut()
        .unwrap()
        .push(BarEntry {
            kind: ActionKind::Lock.into(),
            color: Difficulty::Red,
            linked: true,
        });
    for (action, difficulty) in [
        (ShipAction::Focus, Difficulty::White),
        (ShipAction::Lock { target: 2 }, Difficulty::Red),
    ] {
        let intent = Action::PerformAction {
            ship: 1,
            action,
            difficulty,
        };
        assert_eq!(
            activate_action(&st, ME, 1, Level::Master),
            Some(Decision::Play(intent.clone()))
        );
        apply(&mut st, ME, &intent).unwrap();
    }
    assert_eq!(st.ships[&1].token_count(Token::Stress), 1);
}

#[test]
fn master_coordinates_a_wingman_that_can_actually_use_the_extra_action() {
    let mut st = activate(
        Pose::new(0, 250_000, 0),
        &[ActionKind::Focus, ActionKind::Coordinate],
    );
    let mut ally = st.ships[&1].clone();
    ally.pose.x = 70_000;
    ally.tokens.insert(Token::Lock { target: 2 }, 1);
    st.ships.get_mut(&1).unwrap().pose.heading = 180_000;
    st.ships.insert(3, ally);
    st.next_id = 4;
    assert_eq!(
        activate_action(&st, ME, 1, Level::Master),
        Some(Decision::Play(Action::PerformAction {
            ship: 1,
            action: ShipAction::Coordinate { target: 3 },
            difficulty: Difficulty::White
        }))
    );
}

fn dice_window(step: AttackStep, red: Vec<DieFace>, green: Vec<DieFace>) -> GameState {
    let mut st = battle(&[Pose::new(0, 200_000, 180_000)]);
    let Some(Decision::Play(action)) = engage(&st, ME, 1, Level::Expert) else {
        panic!()
    };
    apply(&mut st, ME, &action).unwrap();
    let a = st.attack.as_mut().unwrap();
    a.step = step;
    a.attack_roll = Some(1);
    st.roll_results.insert(
        1,
        RollResult {
            owner: ME,
            outcome: RollOutcome::Dice {
                color: DieColor::Red,
                faces: red,
            },
        },
    );
    if !green.is_empty() {
        a.defense_roll = Some(2);
        st.roll_results.insert(
            2,
            RollResult {
                owner: FOE,
                outcome: RollOutcome::Dice {
                    color: DieColor::Green,
                    faces: green,
                },
            },
        );
    }
    st
}

#[test]
fn spends_lock_only_on_unconverted_unrerolled_dice() {
    use DieFace::*;
    let mut st = dice_window(
        AttackStep::AttackerModifiesAttack,
        vec![Focus, Blank, Focus],
        vec![],
    );
    let lock = Token::Lock { target: 2 };
    let s = st.ships.get_mut(&1).unwrap();
    s.tokens.insert(lock, 1);
    s.counters.insert(Counter::Force, 1);
    let reroll = |dice| {
        Some(Decision::Roll(RollSpec::ModReroll {
            source: ModSource::Token(lock),
            dice,
        }))
    };
    assert_eq!(combat(&st, ME, Level::Expert), reroll(vec![1, 2]));
    st.attack.as_mut().unwrap().rerolled[0] = 2;
    assert_eq!(combat(&st, ME, Level::Expert), reroll(vec![2]));
    st.ships.get_mut(&1).unwrap().tokens.insert(Token::Focus, 1);
    assert!(matches!(
        combat(&st, ME, Level::Expert),
        Some(Decision::Play(Action::ModifyDice {
            source: ModSource::Token(Token::Focus),
            ..
        }))
    ));
    assert_eq!(combat(&st, FOE, Level::Expert), None);
}

#[test]
fn preserves_resources_when_defense_already_succeeds() {
    use DieFace::*;
    let mut st = dice_window(
        AttackStep::DefenderModifiesDefense,
        vec![Blank, Hit, Blank],
        vec![Evade, Focus],
    );
    let s = st.ships.get_mut(&2).unwrap();
    s.tokens.insert(Token::Evade, 1);
    s.tokens.insert(Token::Focus, 1);
    assert_eq!(
        combat(&st, FOE, Level::Expert),
        Some(Decision::Play(Action::EndDiceStep))
    );
    let mut st = dice_window(
        AttackStep::DefenderModifiesDefense,
        vec![Hit, Hit, Blank],
        vec![Blank, Focus],
    );
    let s = st.ships.get_mut(&2).unwrap();
    s.tokens.insert(Token::Evade, 1);
    s.tokens.insert(Token::Focus, 1);
    assert_eq!(
        combat(&st, FOE, Level::Expert),
        Some(Decision::Play(Action::ModifyDice {
            source: ModSource::Token(Token::Evade),
            dice: vec![0]
        }))
    );
}

#[test]
fn expert_saves_last_focus_when_it_cannot_damage_target_and_return_fire_is_pending() {
    use DieFace::*;
    let mut st = dice_window(
        AttackStep::AttackerModifiesAttack,
        vec![Blank, Focus, Blank],
        vec![],
    );
    st.ships.get_mut(&1).unwrap().tokens.insert(Token::Focus, 1);
    st.ships.get_mut(&2).unwrap().tokens.insert(Token::Evade, 1);
    assert_eq!(
        combat(&st, ME, Level::Expert),
        Some(Decision::Play(Action::EndDiceStep))
    );
    st.ships.get_mut(&2).unwrap().tokens.remove(&Token::Evade);
    assert!(matches!(
        combat(&st, ME, Level::Expert),
        Some(Decision::Play(Action::ModifyDice {
            source: ModSource::Token(Token::Focus),
            ..
        }))
    ));
}

#[test]
fn respects_range_zero_and_applies_actual_outcome() {
    use DieFace::*;
    let mut st = dice_window(
        AttackStep::AttackerModifiesAttack,
        vec![Hit, Focus, Blank],
        vec![],
    );
    st.attack.as_mut().unwrap().range = 0;
    st.ships.get_mut(&1).unwrap().tokens.insert(Token::Focus, 1);
    assert_eq!(
        combat(&st, ME, Level::Expert),
        Some(Decision::Play(Action::EndDiceStep))
    );
    let mut st = dice_window(
        AttackStep::DefenderModifiesDefense,
        vec![Crit, Hit, Hit],
        vec![Evade, Blank],
    );
    for who in [FOE, ME, FOE, ME] {
        let Some(Decision::Play(action)) = combat(&st, who, Level::Expert) else {
            panic!()
        };
        assert_eq!(action, Action::EndDiceStep);
        apply(&mut st, who, &action).unwrap();
    }
    assert_eq!(
        combat(&st, FOE, Level::Expert),
        Some(Decision::Roll(RollSpec::Damage {
            ship: 2,
            hits: 1,
            crits: 1
        }))
    );
}

#[test]
fn prefers_kill_over_shooting_healthy_nearby_target() {
    let mut st = battle(&[
        Pose::new(-40_000, 110_000, 180_000),
        Pose::new(40_000, 170_000, 180_000),
    ]);
    st.ships
        .get_mut(&3)
        .unwrap()
        .counters
        .insert(Counter::Hull, 1);
    st.ships.get_mut(&2).unwrap().tokens.insert(Token::Evade, 1);
    let shot = |target| {
        Some(Decision::Play(Action::Engage {
            ship: 1,
            target,
            weapon: Weapon::default(),
        }))
    };
    assert_eq!(engage(&st, ME, 1, Level::Expert), shot(3));
    assert_eq!(engage(&st, ME, 1, Level::Cadet), shot(2));
    assert_eq!(engage(&st, FOE, 1, Level::Expert), None);
}

fn activate(foe: Pose, bar: &[ActionKind]) -> GameState {
    let mut st = battle(&[foe]);
    st.phase = Phase::Activation;
    st.ships.get_mut(&1).unwrap().card.as_mut().unwrap().bar = Some(
        bar.iter()
            .map(|&kind| BarEntry {
                kind: kind.into(),
                color: Difficulty::White,
                linked: false,
            })
            .collect(),
    );
    st.dials.insert(
        1,
        Dial {
            owner: ME,
            commit: [1; 32],
            revealed: Some(ONE),
            executed: false,
            shown: None,
        },
    );
    apply(
        &mut st,
        ME,
        &Action::ExecuteManeuver {
            ship: 1,
            maneuver: ONE,
        },
    )
    .unwrap();
    st
}

#[test]
fn bot_uses_the_free_tallon_position_when_the_middle_overlaps() {
    use icewing_core::geometry::{Direction, ManeuverExtra, RollOffset};
    let m = Maneuver::turn(Direction::Right, 3).with_extra(ManeuverExtra::Talon);
    let mut st = GameState::new(Default::default());
    squad(&mut st, ME, &[Pose::default()], &[m]);
    squad(
        &mut st,
        FOE,
        &[Pose::new(110_000, 148_000, 180_000)],
        &[ONE],
    );
    st.phase = Phase::Activation;
    st.first_player = Some(ME);
    st.round = 1;
    st.dials.insert(
        1,
        Dial {
            owner: ME,
            commit: [1; 32],
            revealed: Some(m),
            executed: false,
            shown: None,
        },
    );
    let mut bot = crate::Pilot::new(Level::Pilot, vec![]);
    let action = Action::ExecuteTallon {
        ship: 1,
        offset: RollOffset::Forward,
    };
    assert_eq!(bot.decide(&st, ME), Some(Decision::Play(action.clone())));
    rules::validate_live(&st, ME, &action).unwrap();
    apply(&mut st, ME, &action).unwrap();
    assert_eq!(st.ships[&1].pose, Pose::new(110_000, 100_000, 180_000));
}

#[test]
fn repositions_into_arc_and_explicitly_skips_when_stressed() {
    let mut st = activate(
        Pose::new(145_000, 155_000, 0),
        &[ActionKind::Focus, ActionKind::BarrelRoll],
    );
    assert!(matches!(
        activate_action(&st, ME, 1, Level::Expert),
        Some(Decision::Play(Action::PerformAction {
            action: ShipAction::Reposition(_),
            ..
        }))
    ));
    st.ships
        .get_mut(&1)
        .unwrap()
        .tokens
        .insert(Token::Stress, 1);
    assert_eq!(
        activate_action(&st, ME, 1, Level::Expert),
        Some(Decision::Play(Action::SkipAction { ship: 1 }))
    );
}

fn pilot_ability(when: When, effect: Step) -> AbilitySpec {
    AbilitySpec {
        label: "Test".into(),
        when,
        mode: Default::default(),
        limit: Default::default(),
        cond: Default::default(),
        targets: vec![],
        cost: vec![],
        steps: vec![effect],
    }
}

#[test]
fn defender_may_recover_force_before_the_attacker_rolls() {
    let mut st = battle(&[Pose::new(0, 200_000, 180_000)]);
    let defender = st.ships.get_mut(&2).unwrap().card.as_mut().unwrap();
    defender.force = 2;
    defender.program.abilities.push(pilot_ability(
        When::Event(Ev::AttackDeclared, Subject::Enemy(Default::default())),
        Step::Recover(ShipRef::This, Res::Force, Num::N(1)),
    ));
    let Some(Decision::Play(declare)) = engage(&st, ME, 1, Level::Expert) else {
        panic!()
    };
    apply(&mut st, ME, &declare).unwrap();
    let ability = Action::UseCardAbility {
        ship: 2,
        card: CardSlot::Pilot,
        ability: 0,
    };
    assert_eq!(
        combat(&st, FOE, Level::Expert),
        Some(Decision::Play(ability.clone()))
    );
    apply(&mut st, FOE, &ability).unwrap();
    assert_eq!(st.ships[&2].counter(Counter::Force), 1);
    assert_eq!(combat(&st, FOE, Level::Expert), None);
}

#[test]
fn ally_can_supply_a_legal_card_reroll() {
    let mut st = dice_window(
        AttackStep::AttackerModifiesAttack,
        vec![DieFace::Blank, DieFace::Hit, DieFace::Crit],
        vec![],
    );
    let mut ally = st.ships[&1].clone();
    ally.pose = Pose::new(100_000, 0, 0);
    ally.card
        .as_mut()
        .unwrap()
        .program
        .abilities
        .push(pilot_ability(
            When::Window(Window::ModifyAttackDice),
            Step::DiceReroll {
                max: Num::N(1),
                faces: vec![],
            },
        ));
    st.ships.insert(3, ally);
    st.next_id = 4;
    let ability = Action::UseCardAbility {
        ship: 3,
        card: CardSlot::Pilot,
        ability: 0,
    };
    assert_eq!(
        combat(&st, ME, Level::Expert),
        Some(Decision::Play(ability.clone()))
    );
    apply(&mut st, ME, &ability).unwrap();
    assert_eq!(combat(&st, ME, Level::Expert), None);
}

#[test]
fn mission_action_targets_a_reachable_marker_only() {
    let mut st = activate(Pose::new(0, 400_000, 180_000), &[ActionKind::Focus]);
    let mut setup = GameState::new(Default::default());
    apply(
        &mut setup,
        ME,
        &Action::SetScenario {
            scenario: mission::Scenario::Scramble,
        },
    )
    .unwrap();
    st.mission = setup.mission;
    assert_eq!(
        activate_action(&st, ME, 1, Level::Expert),
        Some(Decision::Play(Action::Scramble {
            ship: 1,
            satellite: 0
        }))
    );
    st.ships.get_mut(&1).unwrap().pose = Pose::new(-290_000, 0, 0);
    assert!(matches!(
        activate_action(&st, ME, 1, Level::Expert),
        Some(Decision::Play(Action::PerformAction {
            action: ShipAction::Focus,
            ..
        }))
    ));
}

#[test]
fn expert_does_not_slam_into_a_dead_end_for_a_better_defense() {
    let mut st = activate(Pose::new(0, 250_000, 0), &[ActionKind::Slam]);
    st.ships.get_mut(&1).unwrap().pose = Pose::new(0, 325_000, 0);
    st.ships.get_mut(&2).unwrap().activated = true;
    let skip = Some(Decision::Play(Action::SkipAction { ship: 1 }));
    assert_eq!(activate_action(&st, ME, 1, Level::Expert), skip);
    st.round = mission::LAST_ROUND;
    assert!(matches!(
        activate_action(&st, ME, 1, Level::Expert),
        Some(Decision::Play(Action::PerformAction {
            action: ShipAction::Slam(_),
            ..
        }))
    ));
}

#[test]
fn expert_rejects_boost_when_all_following_dials_leave_the_mat() {
    let mut st = activate(Pose::new(163_000, 412_000, 0), &[ActionKind::Boost]);
    st.ships.get_mut(&1).unwrap().pose = Pose::new(0, 310_000, 0);
    assert_eq!(
        activate_action(&st, ME, 1, Level::Expert),
        Some(Decision::Play(Action::SkipAction { ship: 1 }))
    );
    st.round = mission::LAST_ROUND;
    assert!(matches!(
        activate_action(&st, ME, 1, Level::Expert),
        Some(Decision::Play(Action::PerformAction {
            action: ShipAction::Reposition(_),
            ..
        }))
    ));
}

#[test]
fn juke_changes_the_opponents_evade_only_in_our_window() {
    use DieFace::*;
    let mut st = dice_window(
        AttackStep::AttackerModifiesDefense,
        vec![Hit, Hit, Blank],
        vec![Evade, Blank],
    );
    let s = st.ships.get_mut(&1).unwrap();
    s.tokens.insert(Token::Evade, 1);
    s.card
        .as_mut()
        .unwrap()
        .program
        .abilities
        .push(pilot_ability(
            When::Window(Window::ModifyDefenseDice),
            Step::DiceChange {
                from: Evade,
                to: Focus,
                count: Num::N(1),
            },
        ));
    let action = Action::UseCardAbility {
        ship: 1,
        card: CardSlot::Pilot,
        ability: 0,
    };
    assert_eq!(
        combat(&st, ME, Level::Expert),
        Some(Decision::Play(action.clone()))
    );
    apply(&mut st, ME, &action).unwrap();
    assert!(
        matches!(&st.roll_results[&2].outcome, RollOutcome::Dice{ faces,.. } if faces == &[Focus,Blank])
    );
    assert_eq!(
        combat(&st, ME, Level::Expert),
        Some(Decision::Play(Action::EndDiceStep))
    );
    apply(&mut st, ME, &Action::EndDiceStep).unwrap();
    assert_eq!(combat(&st, ME, Level::Expert), None);
}

#[test]
fn spends_before_engage_charge_only_if_an_extra_action_is_valuable() {
    use icewing_core::ability::{ActionFilter, Cost};
    let mut st = battle(&[Pose::new(0, 170_000, 180_000)]);
    let mut grant = pilot_ability(
        When::Window(Window::BeforeEngage),
        Step::GrantAction {
            who: ShipRef::This,
            filter: ActionFilter::Any,
            color: None,
            even_stressed: false,
            gain_on_attempt: None,
        },
    );
    grant.cost = vec![Cost::Charge(1)];
    let s = st.ships.get_mut(&1).unwrap();
    s.counters.insert(Counter::Charges, 1);
    let card = s.card.as_mut().unwrap();
    card.charges = 1;
    card.bar = Some(vec![BarEntry {
        kind: ActionKind::Focus.into(),
        color: Difficulty::White,
        linked: false,
    }]);
    card.program.abilities.push(grant);
    let action = Action::UseCardAbility {
        ship: 1,
        card: CardSlot::Pilot,
        ability: 0,
    };
    assert_eq!(
        engage(&st, ME, 1, Level::Expert),
        Some(Decision::Play(action.clone()))
    );
    st.ships.get_mut(&2).unwrap().pose = Pose::new(0, -400_000, 180_000);
    assert_eq!(
        engage(&st, ME, 1, Level::Expert),
        Some(Decision::Play(Action::Pass { ship: 1 }))
    );
    st.ships.get_mut(&2).unwrap().pose = Pose::new(0, 170_000, 180_000);
    apply(&mut st, ME, &action).unwrap();
    assert!(matches!(
        crate::choices::required(&st, ME, Level::Expert),
        Some(Decision::Play(Action::PerformAction {
            action: ShipAction::Focus,
            ..
        }))
    ));
}

#[test]
#[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to an installed card version"]
fn solo_loadouts_use_juke_elusive_and_proton_torpedoes() {
    use DieFace::*;
    use icewing_data::{PackData, squad::import};
    let path = std::path::PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&path).unwrap();
    let [empire, rebels] = [
        include_str!("../../../../docs/scripts/solo-empire.json"),
        include_str!("../../../../docs/scripts/solo-rebels.json"),
    ]
    .map(|list| import(list, &data, None).unwrap().1.squad);
    for (pilot, upgrade, ship, step, faces, player) in [
        (
            "vultskerris",
            "juke",
            1,
            AttackStep::AttackerModifiesDefense,
            vec![Evade, Blank],
            ME,
        ),
        (
            "howlrunner",
            "elusive",
            2,
            AttackStep::DefenderModifiesDefense,
            vec![Blank, Blank],
            FOE,
        ),
    ] {
        let mut st = dice_window(step, vec![Hit, Hit, Blank], faces);
        let card = empire.ships.iter().find(|c| c.pilot.xws == pilot).unwrap();
        let i = card
            .upgrades
            .iter()
            .position(|u| u.card.xws == upgrade)
            .unwrap() as u8;
        let s = st.ships.get_mut(&ship).unwrap();
        s.card = Some(card.clone());
        if upgrade == "juke" {
            s.tokens.insert(Token::Evade, 1);
        } else {
            s.counters.insert(Counter::UpgradeCharges(i), 1);
        }
        assert_eq!(
            combat(&st, player, Level::Expert),
            Some(Decision::Play(Action::UseCardAbility {
                ship,
                card: CardSlot::Upgrade(i),
                ability: 0
            }))
        );
    }
    let mut st = battle(&[Pose::new(0, 200_000, 180_000)]);
    let s = st.ships.get_mut(&1).unwrap();
    let norra = rebels
        .ships
        .iter()
        .find(|s| s.pilot.xws == "norrawexley-btla4ywing")
        .unwrap();
    let card = norra
        .upgrades
        .iter()
        .position(|u| u.card.xws == "protontorpedoes")
        .unwrap() as u8;
    s.card = Some(norra.clone());
    s.tokens.insert(Token::Lock { target: 2 }, 1);
    s.counters.insert(Counter::UpgradeCharges(card), 2);
    assert_eq!(
        engage(&st, ME, 1, Level::Expert),
        Some(Decision::Play(Action::Engage {
            ship: 1,
            target: 2,
            weapon: Weapon::Card { card }
        }))
    );
}

#[test]
fn protects_ally_and_absorbs_critical_hit_on_shield() {
    use DieFace::*;
    use icewing_core::action::AbilityInput;
    for (shields, option) in [(0, 0), (1, 1)] {
        let mut st = dice_window(
            AttackStep::DefenderModifiesDefense,
            vec![Hit, Crit, Blank],
            vec![Blank, Blank],
        );
        let mut biggs = st.ships[&2].clone();
        biggs.pose = Pose::new(80_000, 200_000, 180_000);
        biggs
            .card
            .as_mut()
            .unwrap()
            .program
            .abilities
            .push(pilot_ability(
                When::Window(Window::BeforeNeutralize),
                Step::SufferToCancel(ShipRef::This),
            ));
        if shields > 0 {
            biggs.counters.insert(Counter::Shields, shields);
            biggs.card.as_mut().unwrap().shields = shields;
        }
        st.ships.insert(3, biggs);
        st.next_id = 4;
        st.ships
            .get_mut(&2)
            .unwrap()
            .counters
            .insert(Counter::Hull, 2);
        apply(&mut st, FOE, &Action::EndDiceStep).unwrap();
        apply(&mut st, ME, &Action::EndDiceStep).unwrap();
        let protect = Action::UseCardAbility {
            ship: 3,
            card: CardSlot::Pilot,
            ability: 0,
        };
        assert_eq!(
            combat(&st, FOE, Level::Expert),
            Some(Decision::Play(protect.clone()))
        );
        apply(&mut st, FOE, &protect).unwrap();
        assert_eq!(
            crate::choices::required(&st, FOE, Level::Expert),
            Some(Decision::Play(Action::AbilityInput {
                input: AbilityInput::Option(option)
            }))
        );
    }
}

#[test]
fn master_intercepts_a_projected_target_until_it_has_actually_moved() {
    let mut st = activate(
        Pose::new(145_000, 75_000, 0),
        &[ActionKind::Focus, ActionKind::BarrelRoll],
    );
    let outlook = crate::flight::Outlook {
        lines: vec![vec![(2, icewing_core::geometry::Maneuver::straight(1))]],
    };
    let before = st.clone();
    assert!(matches!(
        planned_action(&st, ME, 1, &outlook),
        Some(Decision::Play(Action::PerformAction {
            action: ShipAction::Reposition(_),
            ..
        }))
    ));
    assert_eq!(before, st);
    let enemy = st.ships.get_mut(&2).unwrap();
    enemy.activated = true;
    enemy.pose = Pose::new(0, 200_000, 0);
    assert!(matches!(
        planned_action(&st, ME, 1, &outlook),
        Some(Decision::Play(Action::PerformAction {
            action: ShipAction::Focus,
            ..
        }))
    ));
}
