//! Karty na rzeczywistych nośnikach XWS. Po przygotowaniu pozycji sprawdzamy
//! tę samą bramkę co w sesji oraz komendy, z których korzysta interfejs.
use std::path::PathBuf;

use icewing_core::action::{Action, ShipAction};
use icewing_core::fair::{Secrets, contribute};
use icewing_core::geometry::{Maneuver, ManeuverExtra, Pose, RollOffset};
use icewing_core::log::{execute, replay};
use icewing_core::rules;
use icewing_core::signal::CardSlot;
use icewing_core::squad::{Difficulty, Squad};
use icewing_core::state::{GameId, GameState, ModSource, Phase, PlayerId, RollSpec, Token};
use icewing_data::{PackData, squad::import};
mod common;

const GAME: GameId = GameId([23; 16]);

fn data() -> PackData {
    let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    PackData::load(&dir).unwrap()
}

fn squad(data: &PackData, id: &str, upgrades: serde_json::Value) -> Squad {
    let p = data.pilot(id).unwrap();
    let text = serde_json::json!({"faction": p.faction,
        "pilots": [{"id": id, "ship": p.ship, "upgrades": upgrades}]})
    .to_string();
    let squad = import(&text, data, None).unwrap().1.squad;
    assert!(icewing_data::squad::matches_pack(&squad, data));
    squad
}

fn live(st: &mut GameState, who: PlayerId, a: Action) {
    let before = st.clone();
    let fail = |e| -> ! {
        let cards: Vec<_> = before
            .ships
            .values()
            .flat_map(|s| s.card.iter())
            .flat_map(|s| {
                std::iter::once(&s.pilot.xws).chain(s.upgrades.iter().map(|u| &u.card.xws))
            })
            .collect();
        panic!(
            "{cards:?} {who:?} {a:?}: {e}, waiting {:?}",
            before.abilities.runs.last().and_then(|f| f.wait.as_ref())
        )
    };
    let (entry, _) = rules::validate_live(st, who, &a)
        .and_then(|_| execute(st, who, a.clone()))
        .unwrap_or_else(|e| fail(e));
    st.validate().unwrap();
    assert_eq!(replay(before, &[entry]).unwrap(), *st);
}

fn roll(st: &mut GameState, who: PlayerId, spec: RollSpec) {
    let id = st.next_roll;
    let mut secrets = Secrets::new(GAME);
    live(st, who, secrets.commit_roll(spec, [id as u8; 32]));
    live(st, who.opponent(), contribute(id, [51; 32]));
    live(st, who, secrets.reveal_roll(st, id).unwrap());
}

fn fly(st: &mut GameState, who: PlayerId, ship: u32, maneuver: Maneuver) {
    let mut secrets = Secrets::new(GAME);
    st.phase = Phase::Planning;
    live(st, who, secrets.commit_dial(ship, maneuver, [42; 32]));
    st.phase = Phase::Activation;
    live(st, who, secrets.reveal_dial(st, ship).unwrap());
    if maneuver.extra == ManeuverExtra::Talon {
        live(
            st,
            who,
            Action::ExecuteTallon {
                ship,
                offset: RollOffset::Center,
            },
        );
    } else {
        live(st, who, Action::ExecuteManeuver { ship, maneuver });
    }
}

fn perform(st: &mut GameState, who: PlayerId, ship: u32, action: ShipAction) {
    assert!(
        rules::available_actions(st, ship)
            .iter()
            .any(|entry| entry.kind.action_kind() == Some(action.kind())
                && entry.color == Difficulty::White),
        "Missing {action:?} on the action bar for {}",
        st.ships[&ship].name
    );
    live(
        st,
        who,
        Action::PerformAction {
            ship,
            action,
            difficulty: Difficulty::White,
        },
    );
}

#[test]
#[ignore = "wymaga efektywnego katalogu ICEWING_EFFECTIVE_DIR"]
fn kylo_whisper_damage_in_combat() {
    use icewing_core::state::{AttackStep, Counter, RollOutcome};
    let data = data();
    for who in [PlayerId::Host, PlayerId::Guest] {
        let enemy = who.opponent();
        let mut st = GameState::new(GAME);
        for (player, pilot) in [
            (who, "kyloren-tiewiwhispermodifiedinterceptor"),
            (enemy, "academypilot"),
        ] {
            live(
                &mut st,
                player,
                Action::SpawnSquad {
                    player,
                    squad: squad(&data, pilot, serde_json::json!({})),
                },
            );
        }
        st.ships.get_mut(&1).unwrap().pose = Pose::new(0, -50_000, 0);
        st.ships.get_mut(&2).unwrap().pose = Pose::new(0, 50_000, 180_000);
        st.phase = Phase::Engagement;
        st.first_player = Some(who);
        live(
            &mut st,
            who,
            Action::Engage {
                ship: 1,
                target: 2,
                weapon: rules::Weapon::default(),
            },
        );
        let count = rules::attack_dice(&st);
        roll(&mut st, who, RollSpec::Attack { count });
        live(&mut st, enemy, Action::EndDiceStep);
        live(&mut st, who, Action::EndDiceStep);
        let count = rules::defense_dice(&st);
        roll(&mut st, enemy, RollSpec::Defense { count });
        while st.attack.as_ref().unwrap().step != AttackStep::DefenderAfterNeutralize {
            let player = rules::step_player(&st).unwrap();
            live(&mut st, player, Action::EndDiceStep);
        }
        let result = rules::outcome(&st).unwrap();
        assert!(result.hits > 0, "{result:?}");
        let damage = st.next_roll;
        roll(
            &mut st,
            enemy,
            RollSpec::Damage {
                ship: 2,
                hits: result.hits,
                crits: result.crits,
            },
        );
        assert_eq!(
            st.abilities.damage_review.as_ref().and_then(|r| r.player),
            Some(who)
        );
        let click = Action::UseCardAbility {
            ship: 1,
            card: CardSlot::Pilot,
            ability: 0,
        };
        assert!(rules::check(&st, enemy, &click).is_err());
        assert!(rules::check(&st, who, &click).is_ok());
        live(&mut st, who, click);
        assert_eq!(st.ships[&1].counter(Counter::Force), 2);
        while st.abilities.damage_review.is_some() {
            live(
                &mut st,
                who,
                Action::AbilityInput {
                    input: icewing_core::action::AbilityInput::Done,
                },
            );
        }
        assert!(st.attack.is_none());
        let RollOutcome::Damage { cards, .. } = &st.roll_results[&damage].outcome else {
            panic!("missing damage result");
        };
        assert!(cards[0].faceup && cards[0].kind.is_some());
    }
}

#[test]
#[ignore = "wymaga efektywnego katalogu ICEWING_EFFECTIVE_DIR"]
fn full_throttle_every_pilot_dial_and_owner() {
    let data = data();
    let mut attempts = 0;
    let mut successful = 0;
    let mut ric = 0;
    let mut builds = 0;
    let mut ric_builds = 0;
    let mut replaced = 0;
    for p in &data.pilots {
        if !p
            .ship_ability
            .as_ref()
            .is_some_and(|a| a.name == "Full Throttle")
        {
            continue;
        }
        let base = serde_json::json!({});
        for squad in std::iter::once(squad(&data, &p.xws, base.clone()))
            .chain(common::with_one_more(&data, p, base))
        {
            builds += 1;
            ric_builds += usize::from(p.xws == "ricolie");
            let card = &squad.ships[0];
            let elite = card
                .upgrades
                .iter()
                .find(|u| u.card.xws == "tiedefenderelite");
            if let Some(config) = elite {
                replaced += 1;
                assert_eq!(
                    card.ship_ability_name.as_deref(),
                    Some("Advanced Fire Control")
                );
                assert_eq!(config.program.abilities[0].label, "Advanced Fire Control");
            } else {
                assert_eq!(card.ship_ability_name.as_deref(), Some("Full Throttle"));
                assert_eq!(card.ship_program.abilities.len(), 1, "{}", p.xws);
            }
            for owner in [PlayerId::Host, PlayerId::Guest] {
                let mut initial = GameState::new(GAME);
                live(
                    &mut initial,
                    owner,
                    Action::SpawnSquad {
                        player: owner,
                        squad: squad.clone(),
                    },
                );
                initial.ships.get_mut(&1).unwrap().pose = Pose::new(0, 0, 0);
                for d in &card.dial {
                    let mut st = initial.clone();
                    fly(&mut st, owner, 1, d.maneuver);
                    attempts += 1;
                    let click = Action::UseCardAbility {
                        ship: 1,
                        card: CardSlot::ShipAbility,
                        ability: 0,
                    };
                    // Pattern Analyzer rozpatruje się jeszcze przed sprawdzeniem
                    // trudności. Dopiero po Done znamy stres po manewrze.
                    if let Some((
                        _,
                        rules::ability::Wait::MoveReview {
                            ship: 1,
                            obstacle: None,
                        },
                    )) = st.abilities.runs.last().and_then(|f| f.wait.as_ref())
                    {
                        assert!(rules::check(&st, owner, &click).is_err());
                        live(
                            &mut st,
                            owner,
                            Action::AbilityInput {
                                input: icewing_core::action::AbilityInput::Done,
                            },
                        );
                    }
                    if elite.is_some() || d.maneuver.speed < 3 {
                        assert!(rules::check(&st, owner, &click).is_err());
                        continue;
                    }
                    if st.ships[&1].token_count(Token::Stress) > 0 {
                        let before = st.clone();
                        assert!(matches!(
                            execute(&mut st, owner, click),
                            Err(icewing_core::action::ActionError::Rule(
                                rules::RuleError::Stressed { ship: 1 }
                            ))
                        ));
                        assert_eq!(st, before);
                        continue;
                    }
                    let mut repeated = st.clone();
                    repeated
                        .ships
                        .get_mut(&1)
                        .unwrap()
                        .actions
                        .insert(ShipAction::Evade.kind());
                    assert!(matches!(
                        rules::check(&repeated, owner, &click),
                        Err(icewing_core::action::ActionError::Rule(
                            rules::RuleError::ActionRepeated { ship: 1 }
                        ))
                    ));
                    live(&mut st, owner, click.clone());
                    perform(&mut st, owner, 1, ShipAction::Evade);
                    assert_eq!(st.ships[&1].token_count(Token::Evade), 1);
                    assert!(rules::check(&st, owner, &click).is_err());
                    assert_eq!(rules::action_required(&st), Some(1));
                    perform(&mut st, owner, 1, ShipAction::Focus);
                    assert_eq!(st.ships[&1].token_count(Token::Focus), 1);
                    successful += 1;
                    ric += usize::from(p.xws == "ricolie");
                }
            }
        }
    }
    assert!(ric > 0 && ric_builds > 1 && replaced > 0);
    eprintln!(
        "Full Throttle: {builds} builds ({replaced} Elite), {attempts} maneuvers, {successful} evade + focus, {ric} with Ric across {ric_builds} builds"
    );
}

#[test]
#[ignore = "wymaga efektywnego katalogu ICEWING_EFFECTIVE_DIR"]
fn reckless_turn_templates_follow_the_color_of_sensitive_controls() {
    use icewing_core::geometry::{ActionMove, Bearing, Direction, Slant};
    use icewing_core::state::DieColor;
    let data = data();
    let mut initial = GameState::new(GAME);
    let owner = PlayerId::Host;
    let squad = squad(&data, "sapphire2-battleoverendor", serde_json::json!({}));
    live(
        &mut initial,
        owner,
        Action::SpawnSquad {
            player: owner,
            squad,
        },
    );
    initial.ships.get_mut(&1).unwrap().pose = Pose::new(0, 0, 0);
    initial.phase = Phase::System;
    for direction in [Direction::Left, Direction::Right] {
        for mv in [
            ActionMove::Boost {
                bearing: Bearing::Turn,
                direction: Some(direction),
                speed: 1,
            },
            ActionMove::ViperTurnRoll {
                direction,
                slant: Slant::Forward,
                offset: RollOffset::Center,
            },
            ActionMove::ViperTurnRoll {
                direction,
                slant: Slant::Backward,
                offset: RollOffset::Center,
            },
        ] {
            let mut st = initial.clone();
            assert!(!rules::action_template_for_color(
                &st,
                1,
                mv,
                Difficulty::White
            ));
            live(
                &mut st,
                owner,
                Action::UseCardAbility {
                    ship: 1,
                    card: CardSlot::ShipAbility,
                    ability: 0,
                },
            );
            let action = ShipAction::Reposition(mv);
            assert!(
                rules::available_actions(&st, 1)
                    .iter()
                    .any(|e| e.kind.action_kind() == Some(action.kind())
                        && e.color == Difficulty::Red)
            );
            assert!(rules::action_template_for_color(
                &st,
                1,
                mv,
                Difficulty::Red
            ));
            live(
                &mut st,
                owner,
                Action::PerformAction {
                    ship: 1,
                    action,
                    difficulty: Difficulty::Red,
                },
            );
            roll(
                &mut st,
                owner,
                RollSpec::Ability {
                    color: DieColor::Red,
                    count: 1,
                },
            );
            assert!(st.abilities.waiting().is_none());
            assert!(st.ships[&1].token_count(Token::Stress) >= 1);
        }
    }
}

#[test]
#[ignore = "wymaga efektywnego katalogu ICEWING_EFFECTIVE_DIR"]
fn republic_c3po_every_crew_carrier_and_owner() {
    let data = data();
    let mut cases = 0;
    let mut builds = 0;
    let attacker = squad(&data, "darthvader", serde_json::json!({}));
    for p in &data.pilots {
        if p.faction != "galacticrepublic" || !p.slots.iter().any(|s| s == "Crew") {
            continue;
        }
        let base = serde_json::json!({"crew":["c3po-republic"]});
        for defender in std::iter::once(squad(&data, &p.xws, base.clone()))
            .chain(common::with_one_more(&data, p, base))
        {
            builds += 1;
            let card = &defender.ships[0];
            let index = card
                .upgrades
                .iter()
                .position(|u| u.card.xws == "c3po-republic")
                .unwrap();
            let slot = CardSlot::Upgrade(index as u8);
            for owner in [PlayerId::Host, PlayerId::Guest] {
                let enemy = owner.opponent();
                let mut st = GameState::new(GAME);
                live(
                    &mut st,
                    enemy,
                    Action::SpawnSquad {
                        player: enemy,
                        squad: attacker.clone(),
                    },
                );
                live(
                    &mut st,
                    owner,
                    Action::SpawnSquad {
                        player: owner,
                        squad: defender.clone(),
                    },
                );
                st.ships.get_mut(&1).unwrap().pose = Pose::new(0, -150_000, 0);
                st.ships.get_mut(&2).unwrap().pose = Pose::new(0, 230_000, 180_000);
                st.ships.get_mut(&1).unwrap().activated = true;
                let dial = card
                    .dial
                    .iter()
                    .find(|d| {
                        d.maneuver.speed == 2
                            && d.maneuver.direction.is_none()
                            && d.maneuver.extra == ManeuverExtra::None
                    })
                    .unwrap();
                fly(&mut st, owner, 2, dial.maneuver);
                perform(&mut st, owner, 2, ShipAction::Calculate);
                assert_eq!(st.ships[&2].token_count(Token::Calculate), 2);
                live(&mut st, owner, Action::NextPhase);
                for range in 1..=3 {
                    let mut st = st.clone();
                    let y = st.ships[&2].pose.y;
                    st.ships.get_mut(&1).unwrap().pose.y = y - 100_000 * range;
                    live(
                        &mut st,
                        enemy,
                        Action::Engage {
                            ship: 1,
                            target: 2,
                            weapon: rules::Weapon::default(),
                        },
                    );
                    assert_eq!(st.attack.as_ref().unwrap().range, range as u8);
                    let count = rules::attack_dice(&st);
                    roll(&mut st, enemy, RollSpec::Attack { count });
                    live(&mut st, owner, Action::EndDiceStep);
                    live(&mut st, enemy, Action::EndDiceStep);
                    let count = rules::defense_dice(&st);
                    assert!(count > 0, "{} has no defense dice", p.xws);
                    roll(&mut st, owner, RollSpec::Defense { count });
                    let click = Action::UseCardAbility {
                        ship: 2,
                        card: slot,
                        ability: 0,
                    };
                    assert!(rules::check(&st, owner, &click).is_err());
                    live(&mut st, enemy, Action::EndDiceStep);
                    let mut used = st.clone();
                    used.attack.as_mut().unwrap().rerolled[1] = (1 << count) - 1;
                    let before = used.clone();
                    assert!(matches!(
                        execute(&mut used, owner, click.clone()),
                        Err(icewing_core::action::ActionError::Rule(
                            rules::RuleError::CannotModify {
                                reason: rules::ModDenied::AlreadyRerolled,
                            }
                        ))
                    ));
                    assert_eq!(used, before);
                    for tokens in 0..=2 {
                        let mut attempt = st.clone();
                        if tokens == 0 {
                            attempt
                                .ships
                                .get_mut(&2)
                                .unwrap()
                                .tokens
                                .remove(&Token::Calculate);
                            assert!(rules::check(&attempt, owner, &click).is_err());
                            continue;
                        }
                        attempt
                            .ships
                            .get_mut(&2)
                            .unwrap()
                            .tokens
                            .insert(Token::Calculate, tokens);
                        live(&mut attempt, owner, click.clone());
                        let source = ModSource::Card {
                            card: slot,
                            ability: 0,
                        };
                        assert!(rules::reroll_dice(&attempt, enemy, source, &[0]).is_err());
                        if count > 1 {
                            assert!(rules::reroll_dice(&attempt, owner, source, &[0, 1]).is_err());
                        }
                        for die in 0..count {
                            let mut trial = attempt.clone();
                            let dice = rules::reroll_dice(&trial, owner, source, &[die]).unwrap();
                            roll(&mut trial, owner, RollSpec::ModReroll { source, dice });
                            assert_eq!(trial.ships[&2].token_count(Token::Calculate), tokens);
                            assert!(trial.abilities.waiting().is_none());
                            assert!(rules::check(&trial, owner, &click).is_err());
                            live(&mut trial, owner, Action::EndDiceStep);
                            cases += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(cases > 0 && builds > 18);
    eprintln!("C-3PO (Republic): {cases} defense rerolls across {builds} builds");
}
