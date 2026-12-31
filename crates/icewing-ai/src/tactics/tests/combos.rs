use super::*;
use DieFace::*;
use icewing_core::{
    ability::{Cost, Fresh, TokenSel, TokenType, WeaponSel},
    action::AbilityInput,
    state::AttackResult,
};

fn attack(dice: Vec<DieFace>) -> GameState {
    dice_window(AttackStep::AttackerModifiesAttack, dice, vec![])
}

fn play(st: &mut GameState, expected: Action) {
    let decision = combat_choice(st, ME).or_else(|| combat(st, ME, Level::Master));
    assert_eq!(decision, Some(Decision::Play(expected.clone())));
    apply(st, ME, &expected).unwrap();
}

fn use_card(st: &mut GameState, card: CardSlot) {
    play(
        st,
        Action::UseCardAbility {
            ship: 1,
            card,
            ability: 0,
        },
    );
}

#[test]
fn bot_decides_before_the_roll_and_does_not_use_the_players_late_dice_shortcut() {
    let mut st = attack(vec![Blank; 3]);
    st.attack.as_mut().unwrap().rolled_dice[0] = 3;
    let card = st.ships.get_mut(&1).unwrap().card.as_mut().unwrap();
    card.program.abilities.push(pilot_ability(
        When::Window(Window::BeforeAttackRoll),
        Step::AttackDiceMod(Num::N(1)),
    ));
    let action = Action::UseCardAbility {
        ship: 1,
        card: CardSlot::Pilot,
        ability: 0,
    };
    rules::check(&st, ME, &action).unwrap();
    assert_eq!(
        combat(&st, ME, Level::Master),
        Some(Decision::Play(Action::EndDiceStep))
    );
    let attack = st.attack.as_mut().unwrap();
    attack.step = AttackStep::RollAttack;
    attack.attack_roll = None;
    attack.rolled_dice[0] = 0;
    st.roll_results.clear();
    assert_eq!(combat(&st, ME, Level::Master), Some(Decision::Play(action)));
}

#[test]
fn mandatory_reroll_preserves_successes_and_spends_only_for_available_blanks() {
    let mut st = dice_window(
        AttackStep::DefenderModifiesDefense,
        vec![Hit, Hit, Hit],
        vec![Evade, Blank],
    );
    let mut spec = pilot_ability(
        When::Window(Window::ModifyDefenseDice),
        Step::RerollRequired { min: 2, max: 2 },
    );
    spec.cost = vec![Cost::Charge(1)];
    let s = st.ships.get_mut(&2).unwrap();
    s.counters.insert(Counter::Charges, 1);
    let card = s.card.as_mut().unwrap();
    card.charges = 1;
    card.program.abilities.push(spec);
    let pass = Some(Decision::Play(Action::EndDiceStep));
    assert_eq!(combat(&st, FOE, Level::Expert), pass);
    let card = st.ships.get_mut(&2).unwrap().card.as_mut().unwrap();
    card.program.abilities[0].steps = vec![Step::RerollRequired { min: 1, max: 1 }];
    st.attack.as_mut().unwrap().rerolled[1] = 2;
    assert_eq!(combat(&st, FOE, Level::Expert), pass);
    st.attack.as_mut().unwrap().rerolled[1] = 0;
    let click = Action::UseCardAbility {
        ship: 2,
        card: CardSlot::Pilot,
        ability: 0,
    };
    assert_eq!(
        combat(&st, FOE, Level::Expert),
        Some(Decision::Play(click.clone()))
    );
    apply(&mut st, FOE, &click).unwrap();
    assert_eq!(
        crate::choices::required(&st, FOE, Level::Expert),
        Some(Decision::Roll(RollSpec::ModReroll {
            source: ModSource::Card {
                card: CardSlot::Pilot,
                ability: 0
            },
            dice: vec![1],
        }))
    );
}

#[test]
fn change_any_improves_blank_before_focus_and_does_not_downgrade_crit() {
    let mut st = attack(vec![Crit, Focus, Blank]);
    st.ships
        .get_mut(&1)
        .unwrap()
        .card
        .as_mut()
        .unwrap()
        .program
        .abilities
        .push(pilot_ability(
            When::Window(Window::ModifyAttackDice),
            Step::DiceChangeAny(Hit),
        ));
    let mut good = attack(vec![Hit, Crit, Hit]);
    good.ships.get_mut(&1).unwrap().card = st.ships[&1].card.clone();
    assert_eq!(
        combat(&good, ME, Level::Master),
        Some(Decision::Play(Action::EndDiceStep))
    );
    use_card(&mut st, CardSlot::Pilot);
    play(
        &mut st,
        Action::AbilityInput {
            input: AbilityInput::Option(0),
        },
    );
    assert_eq!(dice::faces(&st), &[Crit, Focus, Hit]);
}

#[test]
fn advanced_optics_only_spends_the_focus_when_it_cannot_convert_more_eyes() {
    for (roll, optics) in [
        (vec![Blank, Hit, Hit], true),
        (vec![Blank, Focus, Focus], false),
    ] {
        let mut st = attack(roll);
        let mut spec = pilot_ability(
            When::Window(Window::ModifyAttackDice),
            Step::DiceChange {
                from: Blank,
                to: Hit,
                count: Num::N(1),
            },
        );
        spec.cost = vec![Cost::Token(TokenSel::Kind(TokenType::Focus), 1)];
        let s = st.ships.get_mut(&1).unwrap();
        s.card.as_mut().unwrap().program.abilities.push(spec);
        s.tokens.insert(Token::Focus, 1);
        if optics {
            use_card(&mut st, CardSlot::Pilot);
        } else {
            play(
                &mut st,
                Action::ModifyDice {
                    source: ModSource::Token(Token::Focus),
                    dice: vec![1],
                },
            );
        }
        assert_eq!(
            rules::outcome(&st).unwrap().hits,
            if optics { 3 } else { 2 }
        );
        assert_eq!(st.ships[&1].token_count(Token::Focus), 0);
    }
}

#[test]
fn han_compares_a_new_roll_to_the_modifications_already_available() {
    let st = attack(vec![Focus, Blank, Hit]);
    let worth_it = |st: &GameState| {
        odds::repeat_worthwhile(
            &st.ships[&1],
            st.attack.as_ref().unwrap(),
            dice::faces(st),
            true,
        )
    };
    assert!(worth_it(&st));
    let st = attack(vec![Crit, Hit, Hit]);
    assert!(!worth_it(&st));
    let mut st = attack(vec![Focus, Focus, Hit]);
    assert!(worth_it(&st));
    st.ships.get_mut(&1).unwrap().tokens.insert(Token::Focus, 1);
    assert!(!worth_it(&st));
}

#[test]
fn a_counterattack_must_have_a_legal_shot_after_the_cost() {
    let mut st = attack(vec![Blank; 3]);
    let mut spec = pilot_ability(
        When::Event(Ev::Defended, Subject::This),
        Step::BonusAttack {
            who: ShipRef::This,
            weapon: WeaponSel::Primary,
            target: Some(ShipRef::EvOther),
            arc: None,
            fresh: Fresh::No,
        },
    );
    spec.cost = vec![Cost::Charge(1)];
    let s = st.ships.get_mut(&2).unwrap();
    s.counters.insert(Counter::Charges, 1);
    let c = s.card.as_mut().unwrap();
    c.charges = 1;
    c.program.abilities.push(spec);
    st.abilities.moments.push(rules::ability::Moment {
        id: st.abilities.next_moment,
        ev: Ev::Defended,
        subject: 2,
        other: Some(1),
        fight: st.attack.take().map(Box::new),
        token: None,
        event_count: 0,
        maneuver: None,
        action: None,
        used: vec![],
        faceup: false,
        dealt: false,
        device: None,
        bomb_owner: None,
        destroyed: None,
        destroyed_for: vec![],
        in_action_step: false,
        acted_stressed: false,
        pilot_damage: false,
        carrier_locks: vec![],
        deployed: false,
        crossed_obstacle: false,
        passed_obstacle: false,
        crossed: vec![],
    });
    st.abilities.next_moment += 1;
    st.ships.get_mut(&2).unwrap().pose.heading = 0;
    assert_eq!(after_attack(&st, FOE), None);
    st.ships.get_mut(&2).unwrap().pose.heading = 180_000;
    let counter = Action::UseCardAbility {
        ship: 2,
        card: CardSlot::Pilot,
        ability: 0,
    };
    assert_eq!(
        after_attack(&st, FOE),
        Some(Decision::Play(counter.clone()))
    );
    assert_eq!(st.ships[&2].counter(Counter::Charges), 1);
    apply(&mut st, FOE, &counter).unwrap();
    assert_eq!(st.ships[&2].counter(Counter::Charges), 0);
    assert_eq!(
        crate::choices::required(&st, FOE, Level::Master),
        shot(2, 1)
    );
}

#[test]
#[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to an installed card version"]
fn practice_loadouts_chain_mods_borrow_calculations_and_finish_kills() {
    use icewing_data::{PackData, squad::import};
    let path = std::path::PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&path).unwrap();
    let equip = |st: &mut GameState, list: &str, pilot: &str| {
        let list = import(list, &data, None).unwrap().1.squad;
        st.ships.get_mut(&1).unwrap().card = Some(
            list.ships
                .into_iter()
                .find(|c| c.pilot.xws == pilot)
                .unwrap(),
        );
    };
    let upgrade = |st: &GameState, xws: &str| {
        let c = st.ships[&1].card.as_ref().unwrap();
        CardSlot::Upgrade(c.upgrades.iter().position(|u| u.card.xws == xws).unwrap() as u8)
    };
    macro_rules! list {
        ($file:literal) => {
            include_str!(concat!(
                "../../../../../docs/scripts/solo/practice/",
                $file,
                ".json"
            ))
        };
    }
    let mut st = attack(vec![Hit; 3]);
    equip(&mut st, list!("scavenger-escort"), "rey");
    st.ships
        .get_mut(&1)
        .unwrap()
        .counters
        .insert(Counter::Force, 2);
    let finn = upgrade(&st, "finn");
    use_card(&mut st, finn);
    assert_eq!(dice::faces(&st), &[Hit, Hit, Hit, Blank]);
    use_card(&mut st, CardSlot::Pilot);
    assert_eq!(dice::faces(&st), &[Hit; 4]);
    assert_eq!(st.ships[&1].counter(Counter::Force), 1);

    let mut st = attack(vec![Hit, Hit, Blank]);
    equip(&mut st, list!("advanced-wing"), "junoeclipse");
    let lock = Token::Lock { target: 2 };
    st.ships.get_mut(&1).unwrap().tokens.insert(lock, 1);
    let fcs = upgrade(&st, "firecontrolsystem");
    use_card(&mut st, fcs);
    assert_eq!(
        crate::choices::required(&st, ME, Level::Master),
        Some(Decision::Roll(RollSpec::ModReroll {
            source: ModSource::Card {
                card: fcs,
                ability: 0
            },
            dice: vec![2]
        }))
    );
    let mut st = attack(vec![Hit, Blank, Blank]);
    equip(&mut st, list!("advanced-wing"), "junoeclipse");
    st.ships.get_mut(&1).unwrap().tokens.insert(lock, 1);
    assert_eq!(
        combat(&st, ME, Level::Master),
        Some(Decision::Roll(RollSpec::ModReroll {
            source: ModSource::Token(lock),
            dice: vec![1, 2]
        }))
    );

    let mut st = attack(vec![Blank, Focus, Crit]);
    equip(&mut st, list!("fang-ambush"), "fennrau");
    st.attack.as_mut().unwrap().range = 1;
    st.ships.get_mut(&2).unwrap().pose.y = 100_000;
    let fearless = upgrade(&st, "fearless");
    use_card(&mut st, fearless);
    play(
        &mut st,
        Action::AbilityInput {
            input: AbilityInput::Option(0),
        },
    );
    assert_eq!(dice::faces(&st), &[Hit, Focus, Crit]);

    let mut st = attack(vec![Hit, Focus]);
    equip(&mut st, list!("vulture-swarm"), "separatistdrone");
    assert_eq!(
        combat(&st, ME, Level::Master),
        Some(Decision::Play(Action::EndDiceStep))
    );
    for (id, x) in [(3, -70_000), (4, 70_000)] {
        let mut ally = st.ships[&1].clone();
        ally.pose.x = x;
        ally.engaged = id == 3;
        ally.tokens.insert(Token::Calculate, 1);
        st.ships.insert(id, ally);
    }
    st.next_id = 5;
    use_card(&mut st, CardSlot::ShipAbility);
    play(
        &mut st,
        Action::AbilityInput {
            input: AbilityInput::Ships(vec![3]),
        },
    );
    assert_eq!(dice::faces(&st), &[Hit, Hit]);
    assert_eq!(st.ships[&3].token_count(Token::Calculate), 0);
    assert_eq!(st.ships[&4].token_count(Token::Calculate), 1);

    let mut st = dice_window(AttackStep::AttackerAfterNeutralize, vec![Crit], vec![]);
    st.attack.as_mut().unwrap().result = Some(AttackResult {
        crits: 1,
        hit: true,
        ..Default::default()
    });
    equip(&mut st, list!("contract-killers"), "bossk");
    st.ships
        .get_mut(&2)
        .unwrap()
        .counters
        .insert(Counter::Hull, 1);
    assert_eq!(
        combat(&st, ME, Level::Master),
        Some(Decision::Play(Action::EndDiceStep))
    );
    st.ships
        .get_mut(&2)
        .unwrap()
        .counters
        .insert(Counter::Hull, 2);
    use_card(&mut st, CardSlot::Pilot);
    let r = rules::outcome(&st).unwrap();
    assert_eq!((r.hits, r.crits), (2, 0));
}
