use super::*;
use crate::action::AbilityInput;
use crate::state::ModSource;
use rules::ability::empty_dice_step;
#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn report(ptr: *const u8, len: usize, panic: bool);
}

#[unsafe(no_mangle)]
pub extern "C" fn battle_count() -> usize {
    10
}

#[unsafe(no_mangle)]
pub extern "C" fn verify_battle(index: usize) -> usize {
    std::panic::set_hook(Box::new(|err| {
        let msg = err.to_string();
        unsafe { report(msg.as_ptr(), msg.len(), true) };
    }));
    let name = [
        "Bo-Katan",
        "Erratic after boost",
        "Erratic immediately",
        "Opponent card",
        "Setup turret",
        "Griff Halloran",
        "Timed finish",
        "Surrender and replay",
        "All commando teams at range one",
        "Blitzwing",
    ][index];
    unsafe { report(name.as_ptr(), name.len(), false) };
    let mut g = G::new();
    let mut host = squad(&[5]);
    let mut guest = squad(&[4]);
    if index == 9 {
        use rules::mission::{self, Scenario};
        let choose = Action::SetScenario {
            scenario: Scenario::Blitzwing,
        };
        g.squad(HOST, &[5, 5]);
        g.squad(GUEST, &[4, 4]);
        assert_eq!(g.rule(HOST, choose.clone()), RuleError::BlitzwingSquads);
        for (round, near, expected) in [
            (1, 4, [0, 0]),
            (1, 0, [0, 0]),
            (2, 0, [0, 0]),
            (2, 2, [4, 0]),
            (2, 4, [1, 1]),
        ] {
            let mut g = G::new();
            for player in [HOST, GUEST] {
                let mut squad = squad(&[4, 5]);
                squad.points = 25;
                squad.ships[0].points = 21;
                squad.ships[1].points = 4;
                g.ok(player, Action::SpawnSquad { player, squad });
            }
            g.ok(HOST, choose.clone());
            assert_eq!(g.s.mission.satellites().len(), 1);
            for object in 1..=4 {
                let y = if object <= near { 130_000 } else { 300_000 };
                let pose = Pose::new(
                    if object % 2 == 0 { 70_000 } else { -70_000 },
                    if object <= 2 { -y } else { y },
                    0,
                );
                g.ok(g.owner(object), Action::SetPose { object, pose });
            }
            {
                g.ok(
                    HOST,
                    Action::SetPhase {
                        phase: Phase::Engagement,
                        round,
                    },
                );
                g.ok(
                    GUEST,
                    Action::SetCounter {
                        ship: 3,
                        counter: Counter::Hull,
                        value: 0,
                    },
                );
                let eliminated = round == 1 && near == 0;
                if eliminated {
                    g.ok(
                        GUEST,
                        Action::SetCounter {
                            ship: 4,
                            counter: Counter::Hull,
                            value: 0,
                        },
                    );
                    assert_eq!(mission::score(&g.s, HOST).deficit, 0);
                }
                while let Some(&ship) = g.current().first() {
                    g.ok(g.owner(ship), Action::Pass { ship });
                }
                g.next();
                assert_eq!(g.s.phase, Phase::End);
                for (p, value) in PlayerId::ALL.into_iter().zip(expected) {
                    assert_eq!(g.s.mission.objectives(round, p), value);
                }
                assert_eq!(
                    mission::result(&g.s).map(|r| r.winner()),
                    (near == 2 || eliminated).then_some(Some(HOST))
                );
            }
            let mut save = SaveFile::new(GameState::new(GAME), g.log.clone());
            assert_eq!(
                SaveFile::from_bytes(&save.to_bytes())
                    .unwrap()
                    .restore()
                    .unwrap(),
                g.s
            );
            let mut legacy = save.to_bytes();
            legacy[0] = 27;
            legacy.pop();
            assert_eq!(SaveFile::from_bytes(&legacy).unwrap(), save);
            save.planning_start = Some((round, 12345));
            save.elapsed_ms = 60234;
            assert_eq!(SaveFile::from_bytes(&save.to_bytes()).unwrap(), save);
            assert!(g.undo(HOST));
            assert_eq!(g.s, replay(GameState::new(GAME), &g.log).unwrap());
        }
        return 5;
    }
    if index == 7 {
        for actor in [HOST, GUEST] {
            let mut g = G::new();
            g.err(actor, Action::Concede);
            g.squad(HOST, &[5]);
            g.squad(GUEST, &[3]);
            g.face_off(60);
            g.ok(
                HOST,
                Action::SetPhase {
                    phase: Phase::Engagement,
                    round: 1,
                },
            );
            g.ok(
                HOST,
                Action::Engage {
                    ship: 1,
                    target: 2,
                    weapon: Weapon::default(),
                },
            );
            rules::validate_live(&g.s, actor, &Action::Concede).unwrap();
            let events = g.ok(actor, Action::Concede);
            assert!(
                matches!(events.as_slice(), [Event::GameEnded {winner: Some(w),..}] if *w == actor.opponent())
            );
            g.err(actor, Action::Undo);
            g.err(actor.opponent(), Action::Concede);
            g.ok(actor.opponent(), Action::Chat { text: "GG".into() });
            assert_eq!(rules::mission::conceded(&g.s), Some(actor));
            assert_eq!(
                rules::mission::result(&g.s).unwrap().winner(),
                Some(actor.opponent())
            );
            assert_eq!(g.s, replay(GameState::new(GAME), &g.log).unwrap());
        }
        return 2;
    }
    if index == 8 {
        use crate::geometry::device::{DeviceKind, Team::*};
        g.squad(HOST, &[5]);
        g.squad(GUEST, &[3]);
        g.face_off(60);
        let primary = rules::declare(&g.s, 1, 2, Weapon::default())
            .unwrap()
            .unwrap();
        assert_eq!((primary.range, primary.attack), (1, 4));
        for team in [DeathWatch, Imperial, Mandalorian, ClanWren, NiteOwl] {
            let mut st = g.s.clone();
            st.devices.tokens.push(rules::devices::Device {
                id: 3,
                ship: 1,
                owner: HOST,
                kind: DeviceKind::Commando(team),
                pose: Pose::new(0, -15000, 0),
                fuses: 0,
                damage: 0,
                charges: 2,
                engaged: false,
            });
            let shot = rules::declare(&st, 3, 2, Weapon::default())
                .unwrap()
                .unwrap();
            assert_eq!((shot.range, shot.attack), (1, 2));
            assert!(!shot.notes.contains(&rules::DiceNote::CloseRange));
        }
        return 5;
    }
    if index == 6 {
        for (player, squad) in [(HOST, host), (GUEST, guest)] {
            g.ok(player, Action::SpawnSquad { player, squad });
        }
        g.err(HOST, Action::FinishTimedRound);
        g.ok(
            HOST,
            Action::SetPhase {
                phase: Phase::End,
                round: 2,
            },
        );
        assert!(rules::mission::result(&g.s).is_none());
        g.ok(HOST, Action::FinishTimedRound);
        assert!(g.s.mission.finished() && rules::mission::result(&g.s).is_some());
        assert_eq!(g.s, replay(GameState::new(GAME), &g.log).unwrap());
        assert!(g.undo(HOST));
        assert!(rules::mission::result(&g.s).is_none());
        return 1;
    }
    if index == 4 {
        use rules::{TurretFacing, mission::Scenario, obstacle};
        guest = squad(&[4, 4]);
        guest.ships[0].attacks[0].arc = "Single Turret Arc".into();
        guest.ships[0].turret_front_rear = true;
        for (player, squad) in [(HOST, host), (GUEST, guest)] {
            g.ok(player, Action::SpawnSquad { player, squad });
        }
        g.ok(
            HOST,
            Action::SetScenario {
                scenario: Scenario::ChanceEngagement,
            },
        );
        for player in [HOST, GUEST] {
            g.ok(
                player,
                Action::SelectObstacles {
                    xws: (0..3).map(|i| format!("coreasteroid{i}")).collect(),
                },
            );
        }
        g.first_player(HOST);
        let first = g.s.obstacles.tokens[0].id;
        for (i, (x, y)) in [
            (-200, 0),
            (-200, -190),
            (200, -190),
            (-200, 190),
            (200, 190),
            (200, 0),
        ]
        .into_iter()
        .enumerate()
        {
            g.ok(
                obstacle::placing(&g.s).unwrap(),
                Action::PlaceObstacle {
                    id: first + i as u32,
                    pose: Pose::new(x * 1000, y * 1000, 0),
                },
            );
        }
        let queue = rules::live_queue(&g.s);
        assert_eq!(
            queue
                .iter()
                .map(|q| (q.ship, q.current, q.done))
                .collect::<Vec<_>>(),
            [(2, true, false), (3, true, false), (1, false, false)]
        );
        let turn = |facing| Action::RotateTurret { ship: 2, facing };
        g.err(GUEST, turn(TurretFacing::Left));
        for action in [
            turn(TurretFacing::Rear),
            Action::SetPose {
                object: 2,
                pose: Pose::new(0, 400000, 180000),
            },
        ] {
            rules::validate_live(&g.s, GUEST, &action).unwrap();
            g.ok(GUEST, action);
        }
        assert_eq!(g.s.ships[&2].turret, TurretFacing::Rear);
        let queue = rules::live_queue(&g.s);
        assert!(queue[0].done && !queue[0].current && queue[1].current && !queue[2].current);
        g.ok(
            GUEST,
            Action::SetPose {
                object: 3,
                pose: Pose::new(90000, 400000, 180000),
            },
        );
        assert!(rules::deployment::current(&g.s, 1));
        assert!(
            rules::validate_live(
                &g.s,
                GUEST,
                &Action::SetPose {
                    object: 2,
                    pose: Pose::new(0, 399000, 180000)
                }
            )
            .is_err()
        );
        assert_eq!(g.s, replay(GameState::new(GAME), &g.log).unwrap());
        return 1;
    }
    let a = &mut host.ships[0];
    let mut u: UpgradeCard = ron::from_str(
        r#"(card:(name:"Bo-Katan",xws:"bokatankryze"),slot:"Crew",points:0,charges:0,dual:false)"#,
    )
    .unwrap();
    let attack = matches!(index, 0 | 3 | 5);
    if index == 5 {
        for pilot in [&mut *a, &mut guest.ships[0]] {
            pilot.pilot.xws = "griffhalloran-specialoperatives".into();
            pilot.program = ron::from_str(r#"(abilities:[
              (label:"Add hit",when:Window(ModifyAttackDice),cond:All([Is(This,Attacker),Attack(weapon:Primary,range:Some((0,1))),InArc(of:This,target:Defender,arc:Front)]),steps:[DiceAdd(Hit)]),
              (label:"Add evade",when:Window(ModifyDefenseDice),cond:All([Is(This,Defender),Attack(range:Some((0,1))),InArc(of:This,target:Attacker,arc:Front)]),steps:[DiceAdd(Evade)])
            ])"#).unwrap();
        }
    }
    if attack {
        u.program = ron::from_str(r#"(abilities:[(label:"Reroll",when:Window(ModifyAttackDice),cond:All([Is(This,Attacker),Range(a:This,b:Defender,min:0,max:1)]),steps:[DiceReroll(max:N(1))])])"#).unwrap();
        if index == 3 {
            guest.ships[0].program = ron::from_str(r#"(abilities:[(label:"Interfere",when:Window(ModifyAttackDice),cond:Is(This,Defender),steps:[DiceReroll(max:N(1))])])"#).unwrap();
        }
    } else {
        a.initiative = 2;
        a.force = 1;
        a.ship_ability_name = Some("Fine-tuned Controls".into());
        a.ship_program = ron::from_str(r#"(abilities:[(label:"Boost",when:Event(ManeuverExecuted,This),cond:Maneuver(full:true),cost:[Force(1)],steps:[GrantAction(who:This,filter:Kinds([Boost,BarrelRoll]),color:Some(White))])])"#).unwrap();
        u.card.xws = "c110p".into();
        u.slot = "Astromech".into();
        u.dual = true;
        u.program_b = ron::from_str(r#"(abilities:[(label:"Jam",when:Event(ManeuverExecuted,This),mode:Must,cond:Maneuver(full:true),targets:[(range:Some((0,1)))],steps:[Gain(Target(0),Jam,N(1))])])"#).unwrap();
    }
    if index != 5 {
        a.upgrades.push(u);
    }
    for (player, squad) in [(HOST, host), (GUEST, guest)] {
        g.ok(player, Action::SpawnSquad { player, squad });
    }
    g.face_off(if attack { 20 } else { 130 });
    if attack {
        g.ok(
            HOST,
            Action::SetPhase {
                phase: Phase::Engagement,
                round: 1,
            },
        );
        g.ok(
            HOST,
            Action::Engage {
                ship: 1,
                target: 2,
                weapon: Weapon::default(),
            },
        );
        assert_eq!(g.s.attack.as_ref().unwrap().range, 0);
        g.attack_step(false);
        assert_eq!(empty_dice_step(&g.s, GUEST, true), index != 3);
        g.attack_step(false);
        assert!(!empty_dice_step(&g.s, HOST, true));
        assert_eq!(
            rules::may_modify(&g.s, 0, 0),
            Err(rules::ModDenied::RangeZero)
        );
        let griff = |g: &mut G, player, ship, ability, face| {
            let events = g.ok(
                player,
                Action::UseCardAbility {
                    ship,
                    card: CardSlot::Pilot,
                    ability,
                },
            );
            assert!(events.iter().any(|e|matches!(e,Event::DiceModified{before,after,..} if after.len()==before.len()+1 && after.last()==Some(&face))));
        };
        if index == 5 {
            griff(&mut g, HOST, 1, 0, DieFace::Hit);
        } else {
            let card = CardSlot::Upgrade(0);
            g.ok(
                HOST,
                Action::UseCardAbility {
                    ship: 1,
                    card,
                    ability: 0,
                },
            );
            let source = ModSource::Card { card, ability: 0 };
            assert!(rules::reroll_dice(&g.s, HOST, source, &[0, 1]).is_err());
            g.fair_roll(
                HOST,
                RollSpec::ModReroll {
                    source,
                    dice: vec![0],
                },
            );
        }
        g.attack_step(false);
        g.attack_step(false);
        assert!(empty_dice_step(&g.s, HOST, true));
        g.attack_step(false);
        assert_eq!(empty_dice_step(&g.s, GUEST, true), index != 5);
        if index == 5 {
            griff(&mut g, GUEST, 2, 1, DieFace::Evade);
        }
        g.attack_step(false);
        for player in [HOST, GUEST, HOST] {
            assert!(empty_dice_step(&g.s, player, true));
            g.attack_step(false);
        }
        assert_eq!(
            g.s.attack.as_ref().unwrap().step,
            crate::state::AttackStep::DefenderAfterNeutralize
        );
        assert!(!empty_dice_step(&g.s, GUEST, true));
        g.attack_step(false);
    } else {
        g.ok(HOST, Action::FlipCard { ship: 1, card: 0 });
        g.ok(
            HOST,
            Action::SetPhase {
                phase: Phase::Activation,
                round: 1,
            },
        );
        g.dial(1, Maneuver::straight(1));
        g.activate(1);
        let jam = |id| Action::AbilityInput {
            input: AbilityInput::Ships(vec![id]),
        };
        g.err(HOST, jam(2));
        let target = if index == 1 {
            let click = Action::UseCardAbility {
                ship: 1,
                card: CardSlot::ShipAbility,
                ability: 0,
            };
            rules::validate_live(&g.s, HOST, &click).unwrap();
            g.ok(HOST, click.clone());
            assert!(g.undo(HOST));
            assert!(rules::ability::before_erratic(&g.s).is_some());
            g.ok(HOST, click.clone());
            g.ok(
                HOST,
                Action::PerformAction {
                    ship: 1,
                    action: ron::from_str(
                        "Reposition(Boost(bearing:Straight,direction:None,speed:1))",
                    )
                    .unwrap(),
                    difficulty: Difficulty::White,
                },
            );
            g.err(HOST, click);
            2
        } else {
            1
        };
        g.ok(HOST, jam(target));
        assert_eq!(g.s.ship(target).unwrap().token_count(Token::Jam), 1);
        assert!(!g.s.abilities.busy());
        assert!(rules::action_window(&g.s, 1));
    }
    assert_eq!(
        state_hash(&g.s),
        state_hash(&replay(GameState::new(GAME), &g.log).unwrap())
    );
    1
}
