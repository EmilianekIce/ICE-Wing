//! Testy stanu, reducera, logu i zapisu (`cargo test -p icewing-core state`).

use crate::action::{Action, ActionError, Event};
use crate::fair::{Secrets, contribute};
use crate::geometry::{ActionMove, BaseSize, Maneuver, Move, MoveKind, ObjectId, Pose, parse_code};
use crate::log::{LogEntry, ReplayError, apply_entry, execute, replay};
use crate::rules::Weapon;
use crate::save::{SAVE_FORMAT, SaveError, SaveFile};
use crate::squad::{AttackReq, OnHit};
use crate::state::{
    AttackStep, Counter, DieColor, DieFace, GameId, GameState, ModSource, Phase, PlayerId,
    RollOutcome, RollSpec, Secret32, Token, UndoOp, state_hash,
};

/// Prosty generator (splitmix64) ze stałym ziarnem: test nie zależy od zewnętrznych crate'ów.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u32) -> u32 {
        (self.next() % u64::from(n)) as u32
    }

    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as u32) as i32
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u32) as usize]
    }

    fn bytes32(&mut self) -> Secret32 {
        let mut out = [0; 32];
        for chunk in out.chunks_mut(8) {
            chunk.copy_from_slice(&self.next().to_le_bytes());
        }
        out
    }
}

const CODES: &[&str] = &[
    "s1", "s2", "s3", "s4", "s5", "k3", "k4", "bl1", "br2", "bl3", "tl1", "tr2", "tr3", "bl2s",
    "tr2t", "s2r", "rr", "rl", "rr3", "rl1f", "s3b", "bl1b", "tr1b", "a1", "a2", "cr2", "cs",
    "vrf2", "erf2", "esl",
];

const TOKENS: &[Token] = &[
    Token::Focus,
    Token::Evade,
    Token::Stress,
    Token::Strain,
    Token::Calculate,
    Token::Ion,
];

fn moves() -> (Vec<Maneuver>, Vec<ActionMove>) {
    let (mut man, mut act) = (Vec::new(), Vec::new());
    for c in CODES {
        match parse_code(c) {
            Ok(Move::Maneuver(m)) => man.push(m),
            Ok(Move::Action(a)) => act.push(a),
            Err(_) => {}
        }
    }
    assert!(man.len() >= 10 && act.len() >= 8, "{man:?} {act:?}");
    (man, act)
}

fn random_pose(rng: &mut Rng) -> Pose {
    Pose::new(
        rng.range(-150_000, 150_000),
        rng.range(-150_000, 150_000),
        rng.range(0, 359_999),
    )
}

/// Losowa akcja gracza `actor`; część jest celowo błędna (nieistniejące statki, złe zakresy,
/// puste teksty, cudze tarcze, kroki rzutów w złej kolejności, ziarna niezgodne z commitem)
/// albo odrzucana przez zasady przebiegu rundy (krok 10c.1: zła faza, nie ta kolejka, brak
/// tarcz). Część akcji pcha grę naprzód (tarcze w planowaniu, odsłonięcie i manewr statku na
/// kolejce, atak albo pas, `NextPhase`), żeby losowe przebiegi przechodziły przez rundy.
/// Sekrety graczy żyją w `secrets` (indeks = `PlayerId::index`).
/// Broń do losowego `Engage` (krok 12b.4): zwykle główna, czasem jedna z broni statku, rzadko
/// karta bez broni.
fn random_weapon(rng: &mut Rng, state: &GameState, ship: ObjectId) -> Weapon {
    let list: Vec<Weapon> = state
        .ship(ship)
        .map(|s| {
            crate::rules::weapons(s)
                .into_iter()
                .map(|(w, _)| w)
                .collect()
        })
        .unwrap_or_default();
    match rng.below(8) {
        0..=3 => Weapon::default(),
        4 => Weapon::Card { card: 0 },
        _ if !list.is_empty() => rng.pick(&list),
        _ => Weapon::default(),
    }
}

fn random_action(
    rng: &mut Rng,
    state: &GameState,
    actor: PlayerId,
    secrets: &mut [Secrets; 2],
    man: &[Maneuver],
    act: &[ActionMove],
) -> Action {
    // Identyfikatory od 0 do next_id: 0 i next_id nie istnieją.
    let id = |rng: &mut Rng| -> ObjectId { rng.below(state.next_id + 1) };
    let kind = if state.ships.len() < 4 {
        0
    } else {
        rng.below(32)
    };
    let mine = &mut secrets[usize::from(actor.index())];
    // Tarcze: zwykle własny statek, czasem dowolny identyfikator (cudzy albo nieistniejący).
    let own_ships: Vec<ObjectId> = state
        .ships
        .iter()
        .filter(|(_, s)| s.owner == actor)
        .map(|(i, _)| *i)
        .collect();
    let damaged: Vec<(ObjectId, usize)> = state
        .ships
        .iter()
        .filter(|(_, s)| s.owner == actor && !s.damage.is_empty())
        .map(|(i, s)| (*i, s.damage.len()))
        .collect();
    let last_damage = state.player(actor).undo.last().is_some_and(|e| {
        e.ops
            .iter()
            .any(|o| matches!(o, UndoOp::DamageCards { .. }))
    });
    // Własny rzut po wkładzie przeciwnika albo cudzy bez wkładu (krok naprzód dla rzutów).
    let roll_step = state.rolls.iter().find_map(|(&roll, p)| {
        if p.owner == actor && p.contribution.is_some() {
            mine.reveal_roll(state, roll)
        } else if p.owner != actor && p.contribution.is_none() {
            Some(contribute(roll, [roll as u8; 32]))
        } else {
            None
        }
    });
    let dial_ship = |rng: &mut Rng| -> ObjectId {
        if own_ships.is_empty() || rng.below(4) == 0 {
            id(rng)
        } else {
            rng.pick(&own_ships)
        }
    };
    // Statki na kolejce (własne), czasem dowolny identyfikator.
    let queue = crate::rules::queue(state);
    let turn: Vec<ObjectId> = queue
        .iter()
        .filter(|q| q.current && q.owner == actor)
        .map(|q| q.ship)
        .collect();
    let turn_ship = |rng: &mut Rng| -> ObjectId {
        if turn.is_empty() || rng.below(5) == 0 {
            id(rng)
        } else {
            rng.pick(&turn)
        }
    };
    let enemy: Vec<ObjectId> = state
        .ships
        .iter()
        .filter(|(_, s)| s.owner != actor)
        .map(|(i, _)| *i)
        .collect();
    // Krok bieżącego ataku, jeśli jest gracza `actor` i nie ma on rzutu w toku (krok 12b.2):
    // `Ok(rzut)` albo `Err(())` = `EndDiceStep`.
    let attack_move: Option<Result<RollSpec, ()>> = state.attack.as_ref().and_then(|a| {
        if crate::rules::step_player(state) != Some(actor)
            || state.rolls.values().any(|p| p.owner == actor)
        {
            return None;
        }
        let dice = |n: u8, spec: RollSpec| if n == 0 { Err(()) } else { Ok(spec) };
        Some(match a.step {
            AttackStep::RollAttack => {
                let count = crate::rules::attack_dice(state);
                dice(count, RollSpec::Attack { count })
            }
            AttackStep::RollDefense => {
                let count = crate::rules::defense_dice(state);
                dice(count, RollSpec::Defense { count })
            }
            AttackStep::DefenderAfterNeutralize => {
                let r = crate::rules::outcome(state)?;
                Ok(RollSpec::Damage {
                    ship: a.defender,
                    hits: r.hits,
                    crits: r.crits,
                })
            }
            AttackStep::Damage => return None,
            _ => Err(()),
        })
    });
    // Krok P.13.1: w partii z programami kart czasem klik karty albo wejście do przebiegu.
    if crate::rules::ability::active(state) && rng.below(3) == 0 {
        return random_ability(rng, state, actor, mine);
    }
    // Krok 12b.3: w oknie modyfikacji gracza klik w żeton albo Moc (często bez żetonu albo
    // bez pasującej kości: odrzucenie), przerzut z namierzenia, żeton dołożony ręcznie.
    if let Some(a) = state.attack.as_ref()
        && a.step.is_modify()
        && crate::rules::step_player(state) == Some(actor)
        && state.rolls.values().all(|p| p.owner != actor)
        && rng.below(2) == 0
    {
        let me = if a.step.defender_acts() {
            a.defender
        } else {
            a.attacker
        };
        let lock = Token::Lock { target: a.defender };
        return match rng.below(7) {
            // Cofnięcie (zwykle świeżej modyfikacji albo przerzutu).
            5 => Action::Undo,
            0 | 6 => Action::AddToken {
                ship: me,
                token: rng.pick(&[Token::Focus, Token::Evade, Token::Calculate, lock]),
            },
            1 => {
                let source = ModSource::Token(lock);
                let dice = vec![rng.below(4) as u8];
                let seed = rng.bytes32();
                mine.commit_roll(RollSpec::ModReroll { source, dice }, seed)
            }
            _ => Action::ModifyDice {
                source: rng.pick(&[
                    ModSource::Token(Token::Focus),
                    ModSource::Token(Token::Evade),
                    ModSource::Token(Token::Calculate),
                    ModSource::Token(Token::Stress),
                    ModSource::Force,
                ]),
                dice: if rng.below(3) == 0 {
                    vec![rng.below(4) as u8]
                } else {
                    Vec::new()
                },
            },
        };
    }
    // Atak w toku: zwykle krok naprzód (krok ataku albo dokończenie rzutu), żeby ataki
    // kończyły się w 300 akcjach.
    if state.attack.is_some() && rng.below(3) != 0 {
        if let Some(m) = attack_move.clone() {
            return match m {
                Ok(spec) => {
                    let seed = rng.bytes32();
                    mine.commit_roll(spec, seed)
                }
                Err(()) => Action::EndDiceStep,
            };
        }
        if let Some(step) = roll_step.clone() {
            return step;
        }
    }
    match kind {
        0 if state.player(actor).squad.is_none() && rng.below(3) == 0 => Action::SpawnSquad {
            player: actor,
            squad: squad(1 + rng.below(2) as usize),
        },
        0 => Action::SpawnTestShip {
            owner: rng.pick(&PlayerId::ALL),
            size: rng.pick(&BaseSize::ALL),
            pose: random_pose(rng),
            name: format!("statek {}", state.next_id),
        },
        1 => Action::Chat {
            text: if rng.below(5) == 0 {
                "  ".into()
            } else {
                format!("wiadomość {}", rng.next())
            },
        },
        // Krok 12b.2: własny statek naprzeciw przeciwnika (host z dołu, gość z góry, przodem do
        // siebie), żeby ataki krok po kroku rzeczywiście się zdarzały.
        2 if !own_ships.is_empty() && rng.below(2) == 0 => {
            let y = rng.range(100_000, 200_000);
            Action::SetPose {
                object: rng.pick(&own_ships),
                pose: match actor {
                    PlayerId::Host => Pose::new(rng.range(-100_000, 100_000), -y, 0),
                    PlayerId::Guest => Pose::new(rng.range(-100_000, 100_000), y, 180_000),
                },
            }
        }
        2 => Action::SetPose {
            object: id(rng),
            pose: if rng.below(6) == 0 {
                Pose {
                    x: 0,
                    y: 0,
                    heading: 400_000,
                }
            } else {
                random_pose(rng)
            },
        },
        3 | 4 => Action::ExecuteManeuver {
            ship: id(rng),
            maneuver: if rng.below(10) == 0 {
                Maneuver::straight(9)
            } else {
                rng.pick(man)
            },
        },
        5 => Action::ExecuteActionMove {
            ship: id(rng),
            action_move: rng.pick(act),
        },
        6 | 11 => Action::Undo,
        7 => Action::SetCounter {
            ship: id(rng),
            counter: rng.pick(&[
                Counter::Hull,
                Counter::Shields,
                Counter::Charges,
                Counter::Force,
            ]),
            value: rng.below(4) as u16,
        },
        8 => Action::AddToken {
            ship: id(rng),
            token: if rng.below(4) == 0 {
                Token::Lock { target: id(rng) }
            } else {
                rng.pick(TOKENS)
            },
        },
        // Krok 12b.1: naprawa karty własnego uszkodzonego statku (czasem zły indeks).
        9 if !damaged.is_empty() && rng.below(2) == 0 => {
            let (ship, n) = rng.pick(&damaged);
            Action::RepairDamage {
                ship,
                card: rng.below(n as u32 + 1) as u8,
            }
        }
        9 => Action::RemoveToken {
            ship: id(rng),
            token: rng.pick(TOKENS),
        },
        10 => Action::SetPhase {
            phase: rng.pick(&[
                Phase::Planning,
                Phase::System,
                Phase::Activation,
                Phase::Engagement,
                Phase::End,
            ]),
            round: rng.below(12) as u16,
        },
        12 => {
            let (ship, maneuver, nonce) = (dial_ship(rng), rng.pick(man), rng.bytes32());
            mine.commit_dial(ship, maneuver, nonce)
        }
        13 => {
            let ship = dial_ship(rng);
            match mine.reveal_dial(state, ship) {
                Some(Action::DialReveal { maneuver, .. }) if rng.below(5) == 0 => {
                    Action::DialReveal {
                        ship,
                        maneuver,
                        nonce: rng.bytes32(),
                    }
                }
                Some(a) => a,
                None => Action::DialReveal {
                    ship,
                    maneuver: rng.pick(man),
                    nonce: rng.bytes32(),
                },
            }
        }
        14 => {
            let done: Vec<u32> = state.roll_results.keys().copied().collect();
            let spec = match rng.below(7) {
                0 | 1 => RollSpec::Dice {
                    color: rng.pick(&[DieColor::Red, DieColor::Green]),
                    count: rng.below(6) as u8,
                },
                2 if !done.is_empty() => {
                    let of = rng.pick(&done);
                    let len = match &state.roll_results[&of].outcome {
                        RollOutcome::Dice { faces, .. } => faces.len() as u32,
                        _ => 1,
                    };
                    let dice = (0..len as u8 + 1).filter(|_| rng.below(2) == 0).collect();
                    RollSpec::Reroll { of, dice }
                }
                // Krok 12b.2: kości ataku i obrony (zwykle zła liczba albo nie ten krok).
                3 => RollSpec::Attack {
                    count: rng.below(5) as u8,
                },
                // Krok 12b.1: obrażenia (czasem 0 albo cudzy statek: odrzucone) i odkrycie.
                4 | 5 => RollSpec::Damage {
                    ship: dial_ship(rng),
                    hits: rng.below(3) as u8 + u8::from(rng.below(4) != 0),
                    crits: rng.below(3) as u8,
                },
                6 => RollSpec::ExposeDamage {
                    ship: dial_ship(rng),
                },
                _ => RollSpec::Index { n: rng.below(40) },
            };
            let seed = rng.bytes32();
            mine.commit_roll(spec, seed)
        }
        15 => {
            let theirs: Vec<u32> = state
                .rolls
                .iter()
                .filter(|(_, p)| p.owner != actor && p.contribution.is_none())
                .map(|(r, _)| *r)
                .collect();
            let roll = if theirs.is_empty() || rng.below(5) == 0 {
                rng.below(state.next_roll + 1)
            } else {
                rng.pick(&theirs)
            };
            contribute(roll, rng.bytes32())
        }
        16 => {
            let own = state
                .rolls
                .iter()
                .find(|(_, p)| p.owner == actor)
                .map(|(r, _)| *r);
            match own.and_then(|r| mine.reveal_roll(state, r)) {
                Some(Action::RollReveal { roll, .. }) if rng.below(5) == 0 => Action::RollReveal {
                    roll,
                    seed_a: rng.bytes32(),
                },
                Some(a) => a,
                None => Action::RollReveal {
                    roll: rng.below(state.next_roll + 1),
                    seed_a: rng.bytes32(),
                },
            }
        }
        17 => Action::SetDieFace {
            roll: rng.below(state.next_roll + 1),
            die: rng.below(6) as u8,
            face: rng.pick(&[
                DieFace::Hit,
                DieFace::Crit,
                DieFace::Focus,
                DieFace::Evade,
                DieFace::Blank,
            ]),
        },
        18 => Action::NextPhase,
        19 => Action::Pass {
            ship: turn_ship(rng),
        },
        20 => {
            let ship = turn_ship(rng);
            Action::Engage {
                ship,
                target: if enemy.is_empty() || rng.below(5) == 0 {
                    id(rng)
                } else {
                    rng.pick(&enemy)
                },
                weapon: random_weapon(rng, state, ship),
            }
        }
        21 => {
            let seed = rng.bytes32();
            mine.commit_roll(RollSpec::FirstPlayer, seed)
        }
        // Krok 12b.2: "Done" w kroku ataku (często nie ten gracz albo nie ten krok).
        22 if rng.below(3) == 0 => Action::EndDiceStep,
        // Krok naprzód w ataku (rzut, "Done", "Apply damage" z wynikiem porównania).
        _ if attack_move.is_some() && rng.below(3) != 0 => match attack_move.clone().unwrap() {
            Ok(spec) => {
                let seed = rng.bytes32();
                mine.commit_roll(spec, seed)
            }
            Err(()) => Action::EndDiceStep,
        },
        // Krok naprzód: dokończenie rzutu w toku (krok 12b.1: obrażenia przez rzuty), ...
        _ if rng.below(2) == 0 && roll_step.is_some() => roll_step.clone().unwrap(),
        // Cofnięcie świeżych obrażeń, odkrycia albo naprawy (krok 12b.1).
        _ if rng.below(2) == 0 && last_damage => Action::Undo,
        // ... albo krok zgodny z przebiegiem bieżącej fazy.
        _ if state.first_player_roll().is_some() => {
            let roll = state.first_player_roll().unwrap();
            if state.rolls[&roll].owner == actor {
                mine.reveal_roll(state, roll).unwrap_or(Action::NextPhase)
            } else {
                contribute(roll, rng.bytes32())
            }
        }
        _ => match state.phase {
            // Krok 12b.2: rozstawienie statków naprzeciw siebie (jak gałąź 2).
            Phase::Setup if !own_ships.is_empty() && rng.below(2) == 0 => {
                let y = rng.range(100_000, 200_000);
                Action::SetPose {
                    object: rng.pick(&own_ships),
                    pose: match actor {
                        PlayerId::Host => Pose::new(rng.range(-100_000, 100_000), -y, 0),
                        PlayerId::Guest => Pose::new(rng.range(-100_000, 100_000), y, 180_000),
                    },
                }
            }
            Phase::Planning => {
                let missing: Vec<ObjectId> = own_ships
                    .iter()
                    .copied()
                    .filter(|s| state.dials.get(s).is_none_or(|d| d.revealed.is_some()))
                    .collect();
                if missing.is_empty() {
                    if state.first_player.is_none() && state.rolls.is_empty() {
                        let seed = rng.bytes32();
                        mine.commit_roll(RollSpec::FirstPlayer, seed)
                    } else if state.first_player.is_none() {
                        // Rzut w toku: wkład albo ujawnienie (jak w gałęziach 15 i 16).
                        match state.rolls.iter().next() {
                            Some((&roll, p)) if p.owner != actor => contribute(roll, rng.bytes32()),
                            Some((&roll, _)) => {
                                mine.reveal_roll(state, roll).unwrap_or(Action::NextPhase)
                            }
                            None => Action::NextPhase,
                        }
                    } else {
                        Action::NextPhase
                    }
                } else {
                    let ship = rng.pick(&missing);
                    mine.commit_dial(ship, rng.pick(man), rng.bytes32())
                }
            }
            Phase::Activation if !turn.is_empty() => {
                let ship = rng.pick(&turn);
                match mine.reveal_dial(state, ship) {
                    Some(a) => a,
                    None if state.dials.get(&ship).is_some_and(|d| d.revealed.is_some()) => {
                        // Krok 12b.2: często prosto 1, żeby statki zostały w swoich łukach.
                        Action::ExecuteManeuver {
                            ship,
                            maneuver: if rng.below(2) == 0 {
                                Maneuver::straight(1)
                            } else {
                                rng.pick(man)
                            },
                        }
                    }
                    None => Action::Pass { ship },
                }
            }
            Phase::Engagement if !turn.is_empty() => {
                let ship = rng.pick(&turn);
                // Krok 12b.4: czasem broń specjalna (koszt, wymaganie, żetony zamiast obrażeń).
                let weapon = random_weapon(rng, state, ship);
                // Krok 12b.2: zwykle cel w łuku i zasięgu (atak krok po kroku), czasem dowolny.
                let legal: Vec<ObjectId> = enemy
                    .iter()
                    .copied()
                    .filter(|t| {
                        crate::rules::declare(state, ship, *t, weapon).is_ok_and(|d| d.is_some())
                    })
                    .collect();
                if enemy.is_empty() || rng.below(4) == 0 {
                    Action::Pass { ship }
                } else {
                    Action::Engage {
                        ship,
                        target: if legal.is_empty() || rng.below(4) == 0 {
                            rng.pick(&enemy)
                        } else {
                            rng.pick(&legal)
                        },
                        weapon,
                    }
                }
            }
            Phase::Engagement | Phase::Activation if rng.below(3) == 0 => Action::SetCounter {
                ship: id(rng),
                counter: Counter::Hull,
                value: rng.below(2) as u16,
            },
            _ => Action::NextPhase,
        },
    }
}

/// Krok P.13.1: losowy klik karty (zwykle własny statek, czasem cudzy albo nieistniejący)
/// albo wejście do czekającego przebiegu (zwykle gracza, na którego czeka, czasem złe).
fn random_ability(rng: &mut Rng, state: &GameState, actor: PlayerId, mine: &mut Secrets) -> Action {
    use crate::action::AbilityInput;
    use crate::rules::ability::Wait;
    use crate::signal::CardSlot;
    // Krok P.13.2: rzut, na który czeka przebieg (rzut z karty, obrażenia, odkrycie), albo
    // akcja z uprawnienia.
    if let Some(f) = state.abilities.runs.last()
        && let Some((who, w)) = &f.wait
        && *who == actor
        && !state.rolls.values().any(|p| p.owner == actor)
        && rng.below(3) != 0
    {
        let spec = match w {
            Wait::Roll {
                color,
                count,
                roll: None,
            } => Some(RollSpec::Ability {
                color: *color,
                count: *count,
            }),
            Wait::Damage {
                ship,
                hits,
                crits,
                roll: None,
            } => Some(RollSpec::Damage {
                ship: *ship,
                hits: *hits,
                crits: *crits,
            }),
            Wait::Expose {
                ship, roll: None, ..
            } => Some(RollSpec::ExposeDamage { ship: *ship }),
            Wait::Action { ship, .. } => {
                return Action::PerformAction {
                    ship: *ship,
                    action: crate::action::ShipAction::Focus,
                    difficulty: crate::squad::Difficulty::White,
                };
            }
            // Krok P.13.3: przerzut z karty (czasem zła kość) i atak dodatkowy.
            Wait::Dice { count, .. } => {
                return Action::AbilityInput {
                    input: AbilityInput::Dice((0..*count).collect()),
                };
            }
            Wait::Reroll { roll: None, .. } => Some(RollSpec::ModReroll {
                source: ModSource::Card {
                    card: f.src.card,
                    ability: f.src.ability,
                },
                dice: vec![rng.below(4) as u8],
            }),
            Wait::Attack {
                ship,
                target,
                started: None,
                ..
            } => {
                let enemy: Vec<ObjectId> = state
                    .ships
                    .iter()
                    .filter(|(_, s)| s.owner != actor)
                    .map(|(i, _)| *i)
                    .collect();
                let target = match target {
                    Some(t) if rng.below(4) != 0 => *t,
                    _ if !enemy.is_empty() => rng.pick(&enemy),
                    _ => 1,
                };
                return Action::Engage {
                    ship: *ship,
                    target,
                    weapon: Weapon::default(),
                };
            }
            _ => None,
        };
        if let Some(spec) = spec {
            let seed = rng.bytes32();
            return mine.commit_roll(spec, seed);
        }
    }
    let ids: Vec<ObjectId> = state.ships.keys().copied().collect();
    let pick = |rng: &mut Rng| -> ObjectId {
        if ids.is_empty() || rng.below(6) == 0 {
            rng.below(state.next_id + 1)
        } else {
            rng.pick(&ids)
        }
    };
    let waiting = state.abilities.waiting();
    if waiting.is_none() || rng.below(5) == 0 {
        return Action::UseCardAbility {
            ship: pick(rng),
            card: if rng.below(6) == 0 {
                CardSlot::Upgrade(0)
            } else {
                CardSlot::Pilot
            },
            ability: rng.below(5) as u8,
        };
    }
    let input = match rng.below(8) {
        0..=2 => {
            let n = 1 + rng.below(2) as usize;
            AbilityInput::Ships((0..n).map(|_| pick(rng)).collect())
        }
        3 if rng.below(2) == 0 => AbilityInput::Done,
        3 | 4 => AbilityInput::Option(rng.below(3) as u8),
        5 => AbilityInput::Yes,
        6 => AbilityInput::No,
        _ => AbilityInput::Number(rng.below(3) as u8),
    };
    let _ = actor;
    Action::AbilityInput { input }
}

/// Eskadra z programami kart (krok P.13.1): klik z celem i wyborem przeciwnika, obowiązek po
/// manewrze z celem, zdolność z momentu wydania żetonu, liczba i "then you may".
fn program_squad() -> crate::squad::Squad {
    let p: crate::ability::CardProgram = ron::from_str(
        r#"(abilities: [
            (label: "Give focus", when: Event(TokenSpent, This), cond: EvToken(Kind(Focus)),
             targets: [(side: Friendly, other: true, range: Some((0, 3)))],
             steps: [Gain(Target(0), Focus, N(1))]),
            (label: "Stress unless green", when: Phase(Engagement, During), limit: PerPhase,
             targets: [(side: Enemy, range: Some((0, 3)))], cost: [Force(1)],
             steps: [ChooseBy(Target(0), [
                (label: "Remove green", cost: [TokenOf(Target(0), Color(Green), 1)]),
                (label: "Stress", steps: [Gain(Target(0), Stress, N(1))]),
             ])]),
            (label: "Mark after move", when: Event(ManeuverExecuted, This), mode: Must,
             targets: [(side: Enemy)], steps: [Gain(Target(0), Strain, N(1))]),
            (label: "Shed stress", when: Event(TokenGained, This), cond: EvToken(Kind(Stress)),
             steps: [ChooseNumber(Tokens(This, Kind(Stress))), Remove(This, Kind(Stress), Chosen),
                     May("Focus", [Gain(This, Focus, N(1))])]),
            (label: "Card action", when: Action(White), steps: [Recover(This, Force, N(1))]),
            (label: "Lock and roll", when: Phase(Engagement, During), limit: PerPhase,
             targets: [(side: Enemy)],
             steps: [Lock(Acquire(who: This, on: Target(0))), Roll(color: Red, count: N(1)),
                     If(Rolled(Hit, Ge, 1), [Damage(who: Target(0), hits: N(1))], [])]),
            (label: "Grant", when: Event(LockAcquired, This), cost: [LockOn(EvOther)],
             steps: [GrantAction(who: This, filter: Kinds([Focus]), even_stressed: true),
                     CardToken(Place, Kind(Calculate), N(1))]),
        ])"#,
    )
    .unwrap();
    p.check().unwrap();
    let mut s = squad(2);
    for c in &mut s.ships {
        c.program = p.clone();
        c.force = 2;
    }
    s
}

const GAME: GameId = GameId([7; 16]);

struct Run {
    initial: GameState,
    live: GameState,
    log: Vec<LogEntry>,
    rejected: u32,
    partial_or_blocked: u32,
    /// Ujawnione tarcze i rzuty (kości, przerzuty, indeksy).
    dials_revealed: u32,
    rolls_revealed: u32,
    /// Akcje odrzucone przez zasady przebiegu rundy, przejścia faz, nowe rundy, zdjęte statki.
    rule_rejected: u32,
    phase_changes: u32,
    /// `NextPhase` z fazy końcowej (`Event::RoundReset`).
    new_rounds: u32,
    destroyed: u32,
    /// `Undo`: odwrócone, nieaktualne (zdjęte bez zmiany), odrzucone przy pustym stosie.
    undo_applied: u32,
    undo_stale: u32,
    undo_empty: u32,
    /// Krok 12b.1: zdarzenia obrażeń, odkryć i napraw; cofnięte wpisy z kartami uszkodzeń.
    damage_events: u32,
    damage_undone: u32,
    /// Krok 12b.2: zakończone ataki i cofnięte wpisy zmieniające atak.
    attacks: u32,
    attack_undone: u32,
    /// Krok 12b.3: modyfikacje kości (`DiceModified`, przerzuty `ModReroll`) i cofnięte zmiany
    /// kości (`UndoOp::Dice` albo przerzut).
    mods: u32,
    mods_undone: u32,
    /// Krok 12b.4: ataki bronią z karty (deklaracje) i ataki zakończone żetonami zamiast
    /// obrażeń.
    card_attacks: u32,
    token_hits: u32,
}

/// Wykonuje 300 losowych akcji jak host; błędne akcje nie trafiają do logu i nie zmieniają hasha.
fn run_random(seed: u64) -> Run {
    run_random_from(seed, GameState::new(GAME))
}

/// Jak [`run_random`], od stanu `initial`.
fn run_random_from(seed: u64, initial: GameState) -> Run {
    let (man, act) = moves();
    let mut rng = Rng(seed);
    let mut live = initial.clone();
    let mut log = Vec::new();
    let (mut rejected, mut partial_or_blocked) = (0, 0);
    let (mut dials_revealed, mut rolls_revealed) = (0, 0);
    let (mut undo_applied, mut undo_stale, mut undo_empty) = (0, 0, 0);
    let (mut rule_rejected, mut phase_changes, mut new_rounds, mut destroyed) = (0, 0, 0, 0);
    let (mut damage_events, mut damage_undone) = (0, 0);
    let (mut attacks, mut attack_undone) = (0, 0);
    let (mut mods, mut mods_undone) = (0, 0);
    let (mut card_attacks, mut token_hits) = (0, 0);
    let mut secrets = [Secrets::new(GAME), Secrets::new(GAME)];
    for _ in 0..300 {
        // Część prób prowadzimy graczem z aktualnej grupy inicjatywy.
        let mut actor = rng.pick(&PlayerId::ALL);
        if matches!(live.phase, Phase::Activation | Phase::Engagement)
            && live.attack.is_none()
            && rng.below(2) == 0
            && let Some(item) = crate::rules::queue(&live).iter().find(|q| q.current)
        {
            actor = item.owner;
        }
        let action = random_action(&mut rng, &live, actor, &mut secrets, &man, &act);
        let before = state_hash(&live);
        match execute(&mut live, actor, action) {
            Ok((entry, events)) => {
                assert_eq!(entry.seq, live.seq);
                assert_eq!(entry.hash_after, state_hash(&live));
                if let Err(e) = live.validate() {
                    panic!("stan z reducera nie przechodzi validate po {entry:?}: {e}");
                }
                for e in &events {
                    if let Event::Moved { kind, .. } = e
                        && *kind != MoveKind::Full
                    {
                        partial_or_blocked += 1;
                    }
                    match e {
                        Event::DialRevealed { .. } => dials_revealed += 1,
                        Event::DiceRolled { .. }
                        | Event::DiceRerolled { .. }
                        | Event::IndexDrawn { .. } => rolls_revealed += 1,
                        Event::DamageSuffered { .. }
                        | Event::DamageCardExposed { .. }
                        | Event::DamageRepaired { .. } => damage_events += 1,
                        Event::Undone {
                            applied: true, ops, ..
                        } => {
                            undo_applied += 1;
                            if ops.iter().any(|o| matches!(o, UndoOp::DamageCards { .. })) {
                                damage_undone += 1;
                            }
                            if ops.iter().any(|o| matches!(o, UndoOp::Attack { .. })) {
                                attack_undone += 1;
                            }
                            if ops.iter().any(|o| matches!(o, UndoOp::Dice { .. })) {
                                mods_undone += 1;
                            }
                        }
                        Event::Undone { applied: false, .. } => undo_stale += 1,
                        Event::PhaseChanged { .. } => phase_changes += 1,
                        Event::AttackFinished { result, .. } => {
                            attacks += 1;
                            token_hits += u32::from(result.tokens.is_some());
                        }
                        Event::Engaged { dice: Some(d), .. }
                            if matches!(d.weapon, Weapon::Card { .. }) =>
                        {
                            card_attacks += 1;
                        }
                        Event::DiceModified { .. }
                        | Event::RollCommitted {
                            spec: RollSpec::ModReroll { .. },
                            ..
                        } => mods += 1,
                        Event::ShipDestroyed { .. } => destroyed += 1,
                        Event::RoundReset { .. } => new_rounds += 1,
                        _ => {}
                    }
                }
                log.push(entry);
            }
            Err(e) => {
                if let ActionError::Rule(_) = e {
                    rule_rejected += 1;
                }
                assert_eq!(state_hash(&live), before, "błędna akcja zmieniła stan");
                if let ActionError::NothingToUndo(p) = e {
                    assert_eq!(p, actor);
                    assert!(live.player(actor).undo.is_empty());
                    undo_empty += 1;
                }
                rejected += 1;
            }
        }
    }
    Run {
        initial,
        live,
        log,
        rejected,
        partial_or_blocked,
        dials_revealed,
        rolls_revealed,
        rule_rejected,
        phase_changes,
        new_rounds,
        destroyed,
        undo_applied,
        undo_stale,
        undo_empty,
        damage_events,
        damage_undone,
        attacks,
        attack_undone,
        mods,
        mods_undone,
        card_attacks,
        token_hits,
    }
}

#[test]
fn state_replay_300_random_actions() {
    let run = run_random(0x1CE_0001);
    assert!(run.log.len() > 100, "zastosowano tylko {}", run.log.len());
    assert!(run.rejected > 10, "odrzucono tylko {}", run.rejected);
    // Zasady przebiegu rundy działają w losowym przebiegu: odrzucenia i przejścia faz.
    assert!(
        run.rule_rejected > 10,
        "zasady odrzuciły {}",
        run.rule_rejected
    );
    assert!(
        run.phase_changes > 3,
        "przejścia faz: {}",
        run.phase_changes
    );
    let replayed = replay(run.initial.clone(), &run.log).expect("replay");
    assert_eq!(state_hash(&replayed), state_hash(&run.live));
    assert_eq!(replayed, run.live);

    // Gość: wpis po wpisie przez apply_entry daje ten sam stan.
    let mut guest = run.initial.clone();
    for e in &run.log {
        apply_entry(&mut guest, e).expect("apply_entry");
    }
    assert_eq!(state_hash(&guest), state_hash(&run.live));

    // Ten sam przebieg drugi raz: identyczny log (determinizm całego łańcucha).
    let again = run_random(0x1CE_0001);
    assert_eq!(again.log, run.log);
}

#[test]
fn undo_random_runs_replay_with_undo() {
    // Losowe `Undo` (odwrócone, nieaktualne, przy pustym stosie) w wielu przebiegach: replay
    // od zera i wpis po wpisie u gościa dają ten sam stan, łącznie ze stosami cofania.
    let (mut applied, mut stale, mut empty, mut stacked) = (0, 0, 0, 0);
    let (mut new_rounds, mut destroyed, mut damage, mut damage_undone) = (0, 0, 0, 0);
    let (mut attacks, mut attack_undone) = (0, 0);
    let (mut mods, mut mods_undone) = (0, 0);
    for seed in 0..20 {
        let run = run_random(0x0DD0_0000 + seed);
        mods += run.mods;
        mods_undone += run.mods_undone;
        damage += run.damage_events;
        damage_undone += run.damage_undone;
        attacks += run.attacks;
        attack_undone += run.attack_undone;
        destroyed += run.destroyed;
        new_rounds += run.new_rounds;
        applied += run.undo_applied;
        stale += run.undo_stale;
        empty += run.undo_empty;
        stacked += run.live.players.iter().map(|p| p.undo.len()).sum::<usize>();
        let undos = run.log.iter().filter(|e| e.action == Action::Undo).count();
        assert!(undos > 0, "ziarno {seed}: brak Undo w logu");
        let replayed = replay(run.initial.clone(), &run.log).expect("replay");
        assert_eq!(replayed, run.live);
        let mut guest = run.initial.clone();
        for e in &run.log {
            apply_entry(&mut guest, e).expect("apply_entry");
        }
        assert_eq!(state_hash(&guest), state_hash(&run.live));
        assert_eq!(guest.players, run.live.players);
    }
    assert!(
        new_rounds > 0 && destroyed > 0,
        "nowe rundy {new_rounds}, zniszczone statki {destroyed}"
    );
    // Krok 12b.1: obrażenia, odkrycia i naprawy występują i bywają cofane.
    assert!(
        damage > 0 && damage_undone > 0,
        "obrażenia {damage}, cofnięte {damage_undone}"
    );
    // Krok 12b.2: ataki krok po kroku się kończą (cofanie kroków ataku i modyfikacje kości
    // sprawdza gęściej `undo_random_attacks_with_modifications`).
    assert!(
        attacks > 0,
        "ataki {attacks}, cofnięte kroki ataku {attack_undone}"
    );
    let _ = (mods, mods_undone);
    // Pusty stos zdarza się tu rzadko (bez barier stosy rosną); sprawdza go `undo_stack_is_capped`.
    assert!(
        applied > 20 && stale > 0 && stacked > 0,
        "odwrócone {applied}, nieaktualne {stale}, przy pustym stosie {empty}, na stosach {stacked}"
    );
}

/// Dwie eskadry po dwa statki naprzeciw siebie w fazie walki rundy 1, z żetonami skupienia,
/// uniku, kalkulacji, namierzeniami na przeciwnika naprzeciw i Mocą (krok 12b.3); stosy
/// cofania puste.
fn duel_start() -> GameState {
    duel_start_with(|| squad(2))
}

/// Jak [`duel_start`], z eskadrami `make`.
fn duel_start_with(make: impl Fn() -> crate::squad::Squad) -> GameState {
    let mut s = GameState::new(GAME);
    let run = |s: &mut GameState, p: PlayerId, a: Action| {
        execute(s, p, a.clone()).unwrap_or_else(|e| panic!("{a:?}: {e}"));
    };
    for p in PlayerId::ALL {
        let squad = make();
        run(&mut s, p, Action::SpawnSquad { player: p, squad });
    }
    let ids: Vec<ObjectId> = s.ships.keys().copied().collect();
    assert_eq!(ids.len(), 4);
    for (i, &id) in ids.iter().enumerate() {
        let host = i < 2;
        let x = if i % 2 == 0 { -60_000 } else { 60_000 };
        let (y, heading, p) = if host {
            (-150_000, 0, PlayerId::Host)
        } else {
            (150_000, 180_000, PlayerId::Guest)
        };
        run(
            &mut s,
            p,
            Action::SetPose {
                object: id,
                pose: Pose::new(x, y, heading),
            },
        );
        let enemy = ids[(i + 2) % 4];
        for token in [
            Token::Focus,
            Token::Evade,
            Token::Calculate,
            Token::Lock { target: enemy },
        ] {
            run(&mut s, p, Action::AddToken { ship: id, token });
        }
        let force = Action::SetCounter {
            ship: id,
            counter: Counter::Force,
            value: 2,
        };
        run(&mut s, p, force);
    }
    let phase = Action::SetPhase {
        phase: Phase::Engagement,
        round: 1,
    };
    run(&mut s, PlayerId::Host, phase);
    for p in &mut s.players {
        p.undo.clear();
    }
    s.validate().expect("stan startowy");
    s
}

#[test]
fn undo_random_attacks_with_modifications() {
    // Krok 12b.3: losowe akcje od pojedynku w fazie walki (ataki krok po kroku, klik w żetony
    // i Moc, przerzuty z namierzenia, losowe `Undo`): replay od stanu startowego i wpis po
    // wpisie u gościa dają ten sam stan.
    let (mut attacks, mut attack_undone, mut mods, mut mods_undone) = (0, 0, 0, 0);
    let (mut card_attacks, mut token_hits) = (0, 0);
    for seed in 0..30 {
        let run = run_random_from(0x12B3_0000 + seed, duel_start());
        attacks += run.attacks;
        attack_undone += run.attack_undone;
        mods += run.mods;
        mods_undone += run.mods_undone;
        card_attacks += run.card_attacks;
        token_hits += run.token_hits;
        let replayed = replay(run.initial.clone(), &run.log).expect("replay");
        assert_eq!(replayed, run.live);
        let mut guest = run.initial.clone();
        for e in &run.log {
            apply_entry(&mut guest, e).expect("apply_entry");
        }
        assert_eq!(state_hash(&guest), state_hash(&run.live));
    }
    assert!(
        attacks > 0 && attack_undone > 0 && mods > 0 && mods_undone > 0,
        "ataki {attacks}, cofnięte kroki ataku {attack_undone}, modyfikacje {mods}, cofnięte          zmiany kości {mods_undone}"
    );
    // Krok 12b.4: ataki bronią z karty (koszt, wymaganie) i trafienia bronią jonową.
    assert!(
        card_attacks > 0 && token_hits > 0,
        "ataki bronią z karty {card_attacks}, trafienia z żetonami {token_hits}"
    );
}

#[test]
fn abil_random_runs_replay_with_undo() {
    // Krok P.13.1: losowe akcje od pojedynku z programami kart (kliki, wejścia, obowiązki,
    // losowe `Undo`): replay od stanu startowego i wpis po wpisie u gościa dają ten sam stan.
    let (mut started, mut waited, mut finished, mut undone) = (0, 0, 0, 0);
    for seed in 0..30 {
        let run = run_random_from(0xAB13_0000 + seed, duel_start_with(program_squad));
        let replayed = replay(run.initial.clone(), &run.log).expect("replay");
        assert_eq!(replayed, run.live);
        let mut guest = run.initial.clone();
        for e in &run.log {
            apply_entry(&mut guest, e).expect("apply_entry");
        }
        assert_eq!(state_hash(&guest), state_hash(&run.live));
        // Zdarzenia przebiegów z odtworzenia (log niesie tylko akcje).
        let mut s = run.initial.clone();
        for e in &run.log {
            for ev in apply_entry(&mut s, e).expect("apply_entry") {
                match ev {
                    Event::AbilityStarted { .. } => started += 1,
                    Event::AbilityWaiting { .. } => waited += 1,
                    Event::AbilityFinished { .. } => finished += 1,
                    Event::Undone {
                        applied: true, ops, ..
                    } if ops.iter().any(|o| matches!(o, UndoOp::Abilities { .. })) => undone += 1,
                    _ => {}
                }
            }
        }
    }
    assert!(
        started > 10 && waited > 5 && finished > 5 && undone > 0,
        "rozpoczęte {started}, czekania {waited}, zakończone {finished}, cofnięte {undone}"
    );
}

/// Eskadra z programami kości i ataku (krok P.13.3): zmiana, przerzut, dodatkowa kość i flaga,
/// wydanie wyniku z wyborem przeciwnika, anulowanie i dodanie (pięć pierwszych klika losowy
/// gracz), obowiązki: atak dodatkowy po pudle, okno przed rzutem obrony, trafienie.
fn dice_program_squad() -> crate::squad::Squad {
    let p: crate::ability::CardProgram = ron::from_str(
        r#"(abilities: [
            (label: "Focus to hit", when: Window(ModifyAttackDice), cond: Is(Attacker, This),
             steps: [DiceChange(from: Focus, to: Hit, count: N(1))]),
            (label: "Reroll", when: Window(ModifyAttackDice), steps: [DiceReroll(max: N(2))]),
            (label: "Extra die", when: Window(BeforeAttackRoll), cond: Is(Attacker, This),
             steps: [AttackDiceMod(N(1)), AttackFlag(NoDefenseMods)]),
            (label: "Spend", when: Window(ModifyDefenseDice), cost: [DieResult(Focus, 1)],
             steps: [ChooseBy(Attacker, [
                (label: "Damage", steps: [Damage(who: Attacker, hits: N(1))]),
                (label: "Stress", steps: [Gain(Attacker, Stress, N(1))]),
             ])]),
            (label: "Cancel", when: Window(ModifyAttackDice), cond: Is(Defender, This),
             steps: [DiceCancel(face: Hit, count: N(1)), DiceAdd(Focus)]),
            (label: "Bonus after miss", when: Event(AttackMissed, This), mode: Must,
             steps: [BonusAttack(who: This, weapon: Primary, target: Some(Defender))]),
            (label: "Crits", when: Window(BeforeDefenseRoll), mode: Must, cond: Is(Attacker, This),
             steps: [DiceChange(from: Crit, to: Hit, count: N(127))]),
            (label: "Hit", when: Event(AttackHit, This), mode: Must,
             steps: [Gain(Defender, Strain, N(1))]),
        ])"#,
    )
    .unwrap();
    p.check().unwrap();
    let mut s = squad(2);
    for c in &mut s.ships {
        c.program = p.clone();
    }
    s
}

#[test]
fn abil_dice_random_runs_replay_with_undo() {
    // Krok P.13.3: losowe akcje od pojedynku z programami kości i ataku (kliki w oknach ataku,
    // przerzuty z karty, ataki dodatkowe, losowe `Undo`): replay od stanu startowego i wpis po
    // wpisie u gościa dają ten sam stan.
    let (mut card_mods, mut card_rerolls, mut bonus, mut undone) = (0, 0, 0, 0);
    for seed in 0..40 {
        let run = run_random_from(0xD1CE_0000 + seed, duel_start_with(dice_program_squad));
        let replayed = replay(run.initial.clone(), &run.log).expect("replay");
        assert_eq!(replayed, run.live);
        let mut s = run.initial.clone();
        for e in &run.log {
            for ev in apply_entry(&mut s, e).expect("apply_entry") {
                match ev {
                    Event::DiceModified {
                        source: ModSource::Card { .. },
                        ..
                    } => card_mods += 1,
                    Event::Engaged { .. } if s.attack.as_ref().is_some_and(|a| a.bonus) => {
                        bonus += 1
                    }
                    Event::Undone {
                        applied: true, ops, ..
                    } if ops.iter().any(|o| matches!(o, UndoOp::Abilities { .. })) => undone += 1,
                    _ => {}
                }
            }
            if let Action::RollCommit {
                spec:
                    RollSpec::ModReroll {
                        source: ModSource::Card { .. },
                        ..
                    },
                ..
            } = &e.action
            {
                card_rerolls += 1;
            }
        }
        assert_eq!(state_hash(&s), state_hash(&run.live));
    }
    assert!(
        card_mods > 3 && card_rerolls > 0 && undone > 0 && bonus > 0,
        "zmiany z kart {card_mods}, przerzuty z kart {card_rerolls}, ataki dodatkowe {bonus}, cofnięte {undone}"
    );
}

#[test]
fn state_random_runs_exercise_collisions() {
    // Kilka ziaren: ruchy częściowe i zablokowane rzeczywiście występują.
    let total: u32 = (0..5)
        .map(|s| run_random(1000 + s).partial_or_blocked)
        .sum();
    assert!(total > 0, "brak kolizji w losowych przebiegach");
}

#[test]
fn state_random_runs_exercise_fair_protocols() {
    // Tarcze i rzuty z etapu 5 rzeczywiście dochodzą do ujawnienia w losowych przebiegach.
    let runs: Vec<Run> = (0..5).map(|s| run_random(2000 + s)).collect();
    let dials: u32 = runs.iter().map(|r| r.dials_revealed).sum();
    let rolls: u32 = runs.iter().map(|r| r.rolls_revealed).sum();
    assert!(dials > 0 && rolls > 0, "tarcze {dials}, rzuty {rolls}");
}

#[test]
fn state_save_roundtrip_keeps_hash() {
    let run = run_random(0x5A7E);
    let mid = run.log.len() / 2;
    let snapshot = replay(run.initial.clone(), &run.log[..mid]).unwrap();
    let save = SaveFile::new(snapshot, run.log[mid..].to_vec());
    let bytes = save.to_bytes();
    let loaded = SaveFile::from_bytes(&bytes).expect("odczyt zapisu");
    assert_eq!(loaded, save);
    assert_eq!(loaded.format, SAVE_FORMAT);
    assert_eq!(state_hash(&loaded.snapshot), state_hash(&save.snapshot));
    let restored = loaded.restore().expect("odtworzenie");
    assert_eq!(state_hash(&restored), state_hash(&run.live));

    // Sama migawka (pusty log) też zachowuje hash.
    let full = SaveFile::new(run.live.clone(), Vec::new());
    let back = SaveFile::from_bytes(&full.to_bytes()).unwrap();
    assert_eq!(state_hash(&back.restore().unwrap()), state_hash(&run.live));
}

#[test]
fn state_save_26_preserves_history_clock_and_squad_nonce() {
    let mut g = Game::new();
    g.ok(HOST, Action::Chat { text: "a".into() });
    g.ok(GUEST, Action::Chat { text: "b".into() });
    let hash = [7u8; 32];
    let nonce = Some([9u8; 32]);
    // Pierwszy wpis pochodził z zapisu 25, drugi powstał w wersji 26.
    let mut bytes = postcard::to_allocvec(&(
        26u16,
        hash,
        GameState::new(GAME),
        &g.log,
        1234u32,
        true,
        1u64,
        nonce,
    ))
    .unwrap();
    assert_eq!(SaveFile::peek_data_hash(&bytes), Ok(hash));
    let save = SaveFile::from_bytes(&bytes).unwrap();
    assert_eq!(save.format, SAVE_FORMAT);
    assert_eq!(save.data_hash, hash);
    assert_eq!(save.elapsed_ms, 1234);
    assert!(save.clock_paused);
    assert_eq!(save.legacy_setup_until, 1);
    assert_eq!(save.squad_nonce, nonce);
    assert_eq!(save.checked_restore().unwrap(), g.s);
    bytes[0] = 27;
    assert_eq!(SaveFile::from_bytes(&bytes).unwrap(), save);
    bytes[0] = SAVE_FORMAT as u8;
    bytes.push(0); // No Planning timer in older games.
    assert_eq!(save.to_bytes(), bytes);
}

#[test]
fn state_obstacle_front_keeps_pre_27_bytes() {
    use crate::rules::obstacle::Token as Obstacle;

    for placed_by in [None, Some(HOST), Some(GUEST)] {
        let pose = placed_by.map(|_| Pose::new(200_000, -80_000, 37_500));
        let old = (10_001u32, HOST, "yt2400debris2", pose, placed_by);
        let bytes = postcard::to_allocvec(&old).unwrap();
        let token: Obstacle = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(token.placer(), placed_by);
        assert!(!token.flipped());
        assert_eq!(postcard::to_allocvec(&token).unwrap(), bytes);
    }
}

#[test]
fn checked_restore_validates_even_without_log() {
    let mut save = SaveFile::new(GameState::new(GAME), Vec::new());
    assert_eq!(save.checked_restore().unwrap(), save.snapshot);
    save.snapshot.next_id = 0;
    let loaded = SaveFile::from_bytes(&save.to_bytes()).unwrap();
    assert!(loaded.checked_restore().is_err());
}

#[test]
fn state_save_rejects_bad_input() {
    let save = SaveFile::new(GameState::new(GAME), Vec::new());
    let mut bytes = save.to_bytes();
    bytes.push(0);
    assert_eq!(SaveFile::from_bytes(&bytes), Err(SaveError::TrailingBytes));
    let other = SaveFile {
        format: SAVE_FORMAT + 1,
        ..save.clone()
    };
    assert_eq!(
        SaveFile::from_bytes(&other.to_bytes()),
        Err(SaveError::UnsupportedFormat(SAVE_FORMAT + 1))
    );
    let good = save.to_bytes();
    assert!(matches!(
        SaveFile::from_bytes(&good[..good.len() - 1]),
        Err(SaveError::Decode(_))
    ));
}

#[test]
fn state_save_keeps_data_hash_and_rejects_format_2() {
    let run = run_random(0xDA7A);
    let hash = [0xAB; 32];
    let save = SaveFile::new(run.initial.clone(), run.log.clone()).with_data_hash(hash);
    let bytes = save.to_bytes();
    let back = SaveFile::from_bytes(&bytes).expect("odczyt zapisu");
    assert_eq!(back.data_hash, hash);
    assert_eq!(back, save);
    assert_eq!(SaveFile::peek_data_hash(&bytes), Ok(hash));
    // `data_hash` poza stanem: nie zmienia `state_hash` po odtworzeniu.
    let plain = SaveFile::new(run.initial.clone(), run.log.clone());
    assert_eq!(plain.data_hash, [0; 32]);
    assert_eq!(
        state_hash(&back.restore().unwrap()),
        state_hash(&plain.restore().unwrap())
    );
    assert!(matches!(
        SaveFile::peek_data_hash(&bytes[..10]),
        Err(SaveError::Decode(_))
    ));

    // Plik w formacie 2 (format, migawka, log; bez `data_hash`): bez migracji.
    let v2 = postcard::to_allocvec(&(2u16, run.initial.clone(), run.log.clone())).unwrap();
    assert_eq!(
        SaveFile::from_bytes(&v2),
        Err(SaveError::UnsupportedFormat(2))
    );
    assert_eq!(
        SaveFile::peek_data_hash(&v2),
        Err(SaveError::UnsupportedFormat(2))
    );
}

fn spawn(state: &mut GameState, pose: Pose) -> ObjectId {
    let (_, events) = execute(
        state,
        PlayerId::Host,
        Action::SpawnTestShip {
            owner: PlayerId::Host,
            size: BaseSize::Small,
            pose,
            name: "x".into(),
        },
    )
    .unwrap();
    match events[..] {
        [Event::ShipSpawned { ship, .. }] => ship,
        _ => panic!("{events:?}"),
    }
}

#[test]
fn state_unknown_ship_is_rejected_without_change() {
    let mut s = GameState::new(GAME);
    let id = spawn(&mut s, Pose::new(0, 0, 0));
    let missing = id + 100;
    let before = state_hash(&s);
    let actions = [
        Action::SetPose {
            object: missing,
            pose: Pose::new(0, 0, 0),
        },
        Action::ExecuteManeuver {
            ship: missing,
            maneuver: Maneuver::straight(2),
        },
        Action::ExecuteActionMove {
            ship: missing,
            action_move: ActionMove::Adjust { forward: true },
        },
        Action::SetCounter {
            ship: missing,
            counter: Counter::Hull,
            value: 3,
        },
        Action::AddToken {
            ship: missing,
            token: Token::Focus,
        },
        Action::RemoveToken {
            ship: missing,
            token: Token::Focus,
        },
    ];
    for a in actions {
        assert_eq!(
            execute(&mut s, PlayerId::Guest, a.clone()).map(|_| ()),
            Err(ActionError::UnknownObject(missing)),
            "{a:?}"
        );
        assert_eq!(state_hash(&s), before);
    }
    // Namierzenie nieistniejącego celu.
    assert_eq!(
        execute(
            &mut s,
            PlayerId::Host,
            Action::AddToken {
                ship: id,
                token: Token::Lock { target: missing }
            }
        )
        .map(|_| ()),
        Err(ActionError::InvalidLockTarget(missing))
    );
    assert_eq!(state_hash(&s), before);
}

#[test]
fn move_cannot_leave_the_coordinate_range_of_a_save() {
    use crate::action::POSE_LIMIT;
    let mut state = GameState::new(GAME);
    let ship = spawn(&mut state, Pose::new(0, POSE_LIMIT - 80_000, 0));
    let movement = Action::ExecuteManeuver {
        ship,
        maneuver: Maneuver::straight(1),
    };
    execute(&mut state, PlayerId::Host, movement.clone()).unwrap();
    assert_eq!(state.ship(ship).unwrap().pose.y, POSE_LIMIT);
    let before = state.clone();
    assert_eq!(
        execute(&mut state, PlayerId::Host, movement).unwrap_err(),
        ActionError::PoseOutOfRange
    );
    assert_eq!(state, before);
    state.validate().unwrap();
}

#[test]
fn state_moves_undo_and_tokens() {
    let mut s = GameState::new(GAME);
    let a = spawn(&mut s, Pose::new(0, 0, 0));
    let b = spawn(&mut s, Pose::new(0, 150_000, 180_000));
    assert_eq!((a, b), (1, 2));

    // Prosta 1 małej bazy: +80 mm.
    execute(
        &mut s,
        PlayerId::Host,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(1),
        },
    )
    .unwrap();
    assert_eq!(s.ship(a).unwrap().pose, Pose::new(0, 80_000, 0));
    // Cofnięcie i druga próba: prosta 2 najeżdża na statek b -> ruch częściowy.
    execute(&mut s, PlayerId::Host, Action::Undo).unwrap();
    assert_eq!(s.ship(a).unwrap().pose, Pose::new(0, 0, 0));
    let (_, ev) = execute(
        &mut s,
        PlayerId::Host,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(2),
        },
    )
    .unwrap();
    assert!(
        matches!(&ev[..], [Event::Moved { kind: MoveKind::Partial { .. }, bumped, .. }] if bumped == &[b]),
        "{ev:?}"
    );
    execute(&mut s, PlayerId::Host, Action::Undo).unwrap();
    assert_eq!(s.ship(a).unwrap().pose, Pose::new(0, 0, 0));
    // Dalej na stosie hosta są wystawienia statków b i a; gość nie ma nic.
    assert_eq!(
        execute(&mut s, PlayerId::Guest, Action::Undo).map(|_| ()),
        Err(ActionError::NothingToUndo(PlayerId::Guest))
    );
    assert_eq!(s.player(PlayerId::Host).undo.len(), 2);

    // Żetony: dodanie, usunięcie, usunięcie brakującego.
    let add = Action::AddToken {
        ship: a,
        token: Token::Lock { target: b },
    };
    execute(&mut s, PlayerId::Host, add.clone()).unwrap();
    execute(&mut s, PlayerId::Host, add).unwrap();
    assert_eq!(s.ship(a).unwrap().token_count(Token::Lock { target: b }), 2);
    let rm = Action::RemoveToken {
        ship: a,
        token: Token::Stress,
    };
    let before = state_hash(&s);
    assert!(execute(&mut s, PlayerId::Host, rm).is_err());
    assert_eq!(state_hash(&s), before);

    // Licznik 0 nie jest przechowywany (stan kanoniczny).
    for v in [3, 0] {
        execute(
            &mut s,
            PlayerId::Guest,
            Action::SetCounter {
                ship: b,
                counter: Counter::Shields,
                value: v,
            },
        )
        .unwrap();
    }
    assert!(s.ship(b).unwrap().counters.is_empty());
}

#[test]
fn state_apply_entry_detects_desync() {
    let mut host = GameState::new(GAME);
    let (mut entry, _) = execute(
        &mut host,
        PlayerId::Host,
        Action::Chat {
            text: "cześć".into(),
        },
    )
    .unwrap();
    let mut guest = GameState::new(GAME);
    let before = state_hash(&guest);
    entry.hash_after[0] ^= 1;
    assert_eq!(
        apply_entry(&mut guest, &entry),
        Err(ReplayError::HashMismatch { seq: 1 })
    );
    assert_eq!(state_hash(&guest), before);
    entry.seq = 5;
    assert_eq!(
        apply_entry(&mut guest, &entry),
        Err(ReplayError::SeqMismatch {
            expected: 1,
            found: 5
        })
    );
}

#[test]
fn state_hash_depends_on_game_id() {
    assert_ne!(
        state_hash(&GameState::new(GameId([1; 16]))),
        state_hash(&GameState::new(GameId([2; 16])))
    );
}

#[test]
fn state_validate_rejects_broken_snapshots() {
    use crate::action::{MAX_UNDO, POSE_LIMIT};
    use crate::state::{ChatLine, Dial, PendingRoll, RollResult, UndoEntry, UndoOp};

    let run = run_random(0x7A11);
    run.live.validate().expect("stan z reducera jest spójny");
    assert!(!run.live.ships.is_empty());
    let mut base = run.live.clone();
    base.rolls.clear();
    base.validate().expect("bez rzutów w toku też spójny");

    type Breaker = Box<dyn Fn(&mut GameState)>;
    let broken: Vec<(&str, Breaker)> = vec![
        ("next_id", Box::new(|s| s.next_id = 1)),
        ("next_id = 0", Box::new(|s| s.next_id = 0)),
        ("next_roll", Box::new(|s| s.next_roll = 1)),
        (
            "kąt",
            Box::new(|s| s.ships.values_mut().next().unwrap().pose.heading = 360_000),
        ),
        (
            "zerowy licznik",
            Box::new(|s| {
                let ship = s.ships.values_mut().next().unwrap();
                ship.counters.insert(Counter::Hull, 0);
            }),
        ),
        (
            "czat z przyszłości",
            Box::new(|s| {
                s.chat.push(ChatLine {
                    seq: s.seq + 1,
                    from: PlayerId::Host,
                    text: "x".into(),
                })
            }),
        ),
        (
            "tarcza bez statku",
            Box::new(|s| {
                let dial = Dial {
                    owner: PlayerId::Host,
                    commit: [0; 32],
                    revealed: None,
                    shown: None,
                    executed: false,
                };
                s.dials.insert(9999, dial);
            }),
        ),
        (
            "dwa rzuty w toku",
            Box::new(|s| {
                for _ in 0..2 {
                    let id = s.next_roll;
                    s.next_roll += 1;
                    let p = PendingRoll {
                        owner: PlayerId::Guest,
                        spec: RollSpec::Index { n: 3 },
                        commit: [0; 32],
                        contribution: None,
                    };
                    s.rolls.insert(id, p);
                }
            }),
        ),
        (
            "zła ścianka",
            Box::new(|s| {
                let id = s.next_roll;
                s.next_roll += 1;
                let r = RollResult {
                    owner: PlayerId::Host,
                    outcome: RollOutcome::Dice {
                        color: DieColor::Green,
                        faces: vec![DieFace::Hit],
                    },
                };
                s.roll_results.insert(id, r);
            }),
        ),
        (
            "wykonana zakryta tarcza",
            Box::new(|s| {
                let (&ship, owner) = s.ships.iter().next().map(|(i, sh)| (i, sh.owner)).unwrap();
                let dial = Dial {
                    owner,
                    commit: [0; 32],
                    revealed: None,
                    shown: None,
                    executed: true,
                };
                s.dials.insert(ship, dial);
            }),
        ),
        (
            "za długi stos cofania",
            Box::new(|s| {
                let op = UndoOp::Phase {
                    from: (Phase::Setup, 0),
                    to: (Phase::Planning, 1),
                };
                s.players[0].undo = (1..=MAX_UNDO as u64 + 1)
                    .map(|seq| UndoEntry {
                        seq,
                        ops: vec![op.clone()],
                    })
                    .collect();
                s.seq = s.seq.max(MAX_UNDO as u64 + 1);
            }),
        ),
        (
            "wpis cofania z przyszłości",
            Box::new(|s| {
                let op = UndoOp::Phase {
                    from: (Phase::Setup, 0),
                    to: (Phase::Planning, 1),
                };
                s.players[1].undo = vec![UndoEntry {
                    seq: s.seq + 1,
                    ops: vec![op],
                }];
            }),
        ),
        (
            "wpisy cofania nie rosną",
            Box::new(|s| {
                let op = UndoOp::Spawned {
                    ships: vec![1],
                    squad: false,
                };
                let e = UndoEntry {
                    seq: 1,
                    ops: vec![op],
                };
                s.players[0].undo = vec![e.clone(), e];
            }),
        ),
        (
            "poza we wpisie cofania",
            Box::new(|s| {
                let op = UndoOp::Pose {
                    ship: 1,
                    from: Pose {
                        x: POSE_LIMIT + 1,
                        y: 0,
                        heading: 0,
                    },
                    to: Pose::new(0, 0, 0),
                    dial_executed: None,
                };
                s.players[0].undo = vec![UndoEntry {
                    seq: 1,
                    ops: vec![op],
                }];
            }),
        ),
    ];
    for (what, f) in broken {
        let mut s = base.clone();
        f(&mut s);
        assert!(s.validate().is_err(), "validate przepuścił: {what}");
    }
}

// --- Cofanie ostatniej własnej akcji (krok 10b.1) ---

const HOST: PlayerId = PlayerId::Host;
const GUEST: PlayerId = PlayerId::Guest;

/// Partia z logiem: host wykonuje akcje jak sekwencer, każdy stan po akcji przechodzi
/// `validate`, a log da się odtworzyć.
struct Game {
    s: GameState,
    log: Vec<LogEntry>,
}

impl Game {
    fn new() -> Self {
        Self {
            s: GameState::new(GAME),
            log: Vec::new(),
        }
    }

    fn ok(&mut self, actor: PlayerId, action: Action) -> Vec<Event> {
        let (entry, events) = execute(&mut self.s, actor, action.clone())
            .unwrap_or_else(|e| panic!("{action:?} odrzucone: {e}"));
        self.s.validate().expect("stan po akcji spójny");
        self.log.push(entry);
        events
    }

    fn err(&mut self, actor: PlayerId, action: Action) -> ActionError {
        let before = self.s.clone();
        let e = execute(&mut self.s, actor, action).map(|_| ()).unwrap_err();
        assert_eq!(self.s, before, "błędna akcja zmieniła stan");
        e
    }

    /// `Undo` gracza; zwraca (`of_seq`, `applied`, `moved`).
    fn undo(&mut self, actor: PlayerId) -> (u64, bool, Option<(ObjectId, Pose, Pose)>) {
        match &self.ok(actor, Action::Undo)[..] {
            [
                Event::Undone {
                    of_seq,
                    applied,
                    moved,
                    ..
                },
            ] => (*of_seq, *applied, *moved),
            ev => panic!("{ev:?}"),
        }
    }

    fn spawn(&mut self, actor: PlayerId, owner: PlayerId, pose: Pose) -> ObjectId {
        let ev = self.ok(
            actor,
            Action::SpawnTestShip {
                owner,
                size: BaseSize::Small,
                pose,
                name: "x".into(),
            },
        );
        match ev[..] {
            [Event::ShipSpawned { ship, .. }] => ship,
            _ => panic!("{ev:?}"),
        }
    }

    fn stack(&self, p: PlayerId) -> usize {
        self.s.player(p).undo.len()
    }

    fn pose(&self, ship: ObjectId) -> Pose {
        self.s.ship(ship).unwrap().pose
    }

    /// Rzut kośćmi przez trzy kroki; zwraca identyfikator rzutu.
    fn roll(&mut self, who: PlayerId, n: u64) -> u32 {
        let seed_a = secret(n);
        let roll = self.s.next_roll;
        self.ok(
            who,
            Action::RollCommit {
                spec: RollSpec::Dice {
                    color: DieColor::Red,
                    count: 3,
                },
                commit: crate::fair::roll_commit(&seed_a),
            },
        );
        self.ok(who.opponent(), contribute(roll, secret(n + 1000)));
        self.ok(who, Action::RollReveal { roll, seed_a });
        roll
    }
}

fn secret(i: u64) -> Secret32 {
    *blake3::hash(&i.to_le_bytes()).as_bytes()
}

/// Stan bez `seq` i stosów cofania (do porównania "jak przed akcją").
fn norm(s: &GameState) -> GameState {
    let mut s = s.clone();
    s.seq = 0;
    for p in &mut s.players {
        p.undo.clear();
    }
    s
}

fn squad(n: usize) -> crate::squad::Squad {
    use crate::squad::{CardRef, ShipCard, Squad, UpgradeCard};
    let card = |xws: &str| CardRef {
        xws: xws.into(),
        name: format!("Card {xws}"),
    };
    let ship = ShipCard {
        pilot: card("redsquadronveteran"),
        ship: card("t65xwing"),
        faction: "rebelalliance".into(),
        size: BaseSize::Small,
        initiative: 3,
        points: 4,
        loadout: 8,
        limited: 0,
        // Krok 12b.2: broń główna, żeby losowe przebiegi zawierały ataki krok po kroku.
        attacks: vec![crate::squad::ArcAttack {
            arc: "Front Arc".into(),
            value: 3,
        }],
        agility: 2,
        hull: 4,
        shields: 2,
        charges: 0,
        force: 0,
        dial: Vec::new(),
        upgrades: vec![
            UpgradeCard {
                illicit_options: Vec::new(),
                card: card("servomotorsfoils"),
                slot: "Configuration".into(),
                points: 0,
                charges: 1,
                dual: true,
                charge_recover: 0,
                charges_b: 0,
                charge_recover_b: 0,
                program: Default::default(),
                bar: Default::default(),
                program_b: Default::default(),
                attack: None,
            },
            // Krok 12b.4: broń z wymaganiem namierzenia i kosztem w ładunkach oraz broń
            // jonowa, żeby losowe przebiegi zawierały koszty broni i żetony zamiast obrażeń.
            weapon_upgrade(
                "protontorpedoes",
                "Torpedo",
                2,
                (2, 3),
                AttackReq {
                    lock: true,
                    focus: false,
                    calculate: false,
                },
                1,
                OnHit::Damage,
            ),
            weapon_upgrade(
                "ioncannon",
                "Cannon",
                0,
                (1, 3),
                AttackReq::default(),
                0,
                OnHit::Ion,
            ),
        ],
        charge_recover: 0,
        force_recover: 0,
        turret_front_rear: false,
        turret_slots: Vec::new(),
        program: Default::default(),
        bar: Default::default(),
        ship_program: Default::default(),
        ship_ability_name: None,
        droid: false,
    };
    Squad {
        extras: Vec::new(),
        name: String::new(),
        faction: "rebelalliance".into(),
        points_set: "XWA test".into(),
        points: 8,
        ships: vec![ship; n],
    }
}

/// Broń specjalna z łukiem przednim (krok 12b.4).
fn weapon_upgrade(
    xws: &str,
    slot: &str,
    charges: u16,
    (min_range, max_range): (u8, u8),
    requires: AttackReq,
    charge_cost: u8,
    on_hit: OnHit,
) -> crate::squad::UpgradeCard {
    crate::squad::UpgradeCard {
        illicit_options: Vec::new(),
        card: crate::squad::CardRef {
            xws: xws.into(),
            name: format!("Card {xws}"),
        },
        slot: slot.into(),
        points: 0,
        charges,
        dual: false,
        charge_recover: 0,
        charges_b: 0,
        charge_recover_b: 0,
        program: Default::default(),
        bar: Default::default(),
        program_b: Default::default(),
        attack: Some(crate::squad::CardAttack {
            arc: "Front Arc".into(),
            value: 3,
            min_range,
            max_range,
            ordnance: charges > 0,
            requires,
            charge_cost,
            on_hit,
        }),
    }
}

fn spawned_squad(ev: &[Event]) -> Vec<ObjectId> {
    match ev.last() {
        Some(Event::SquadSpawned { ships, .. }) => ships.clone(),
        _ => panic!("{ev:?}"),
    }
}

/// Akcja `actor`, potem jego `Undo`: stan jak przed akcją (bez `seq`, stosów i, przy
/// wystawieniu, `next_id`, który się nie cofa); stos autora wraca do stanu sprzed akcji.
fn check_row(g: &mut Game, actor: PlayerId, action: Action) {
    let before = g.s.clone();
    let seq = g.s.seq + 1;
    g.ok(actor, action.clone());
    assert_eq!(
        g.stack(actor),
        before.player(actor).undo.len() + 1,
        "{action:?}: brak wpisu"
    );
    assert_eq!(g.s.player(actor).undo.last().unwrap().seq, seq);
    let (of_seq, applied, _) = g.undo(actor);
    assert_eq!((of_seq, applied), (seq, true), "{action:?}");
    let mut after = norm(&g.s);
    if matches!(
        action,
        Action::SpawnTestShip { .. } | Action::SpawnSquad { .. }
    ) {
        assert!(after.next_id > before.next_id, "next_id się nie cofa");
        after.next_id = before.next_id;
    }
    assert_eq!(after, norm(&before), "{action:?}");
    assert_eq!(g.s.players, before.players, "{action:?}: stosy");
}

#[test]
fn undo_reverts_each_kind_of_action() {
    let mut g = Game::new();
    let a = g.spawn(HOST, HOST, Pose::new(0, 0, 0));
    let b = g.spawn(GUEST, GUEST, Pose::new(300_000, 0, 180_000));

    check_row(
        &mut g,
        HOST,
        Action::SetPose {
            object: a,
            pose: Pose::new(10_000, 20_000, 90_000),
        },
    );
    // Statek przeciwnika też: wpis dostaje autor, nie właściciel.
    check_row(
        &mut g,
        HOST,
        Action::SetPose {
            object: b,
            pose: Pose::new(250_000, 0, 0),
        },
    );
    check_row(
        &mut g,
        HOST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(1),
        },
    );
    let Ok(Move::Action(roll)) = parse_code("rr") else {
        panic!()
    };
    check_row(
        &mut g,
        HOST,
        Action::ExecuteActionMove {
            ship: a,
            action_move: roll,
        },
    );
    check_row(
        &mut g,
        GUEST,
        Action::SetCounter {
            ship: a,
            counter: Counter::Shields,
            value: 3,
        },
    );
    for token in [Token::Focus, Token::Lock { target: b }] {
        check_row(&mut g, HOST, Action::AddToken { ship: a, token });
    }
    g.ok(
        GUEST,
        Action::AddToken {
            ship: a,
            token: Token::Stress,
        },
    );
    check_row(
        &mut g,
        HOST,
        Action::RemoveToken {
            ship: a,
            token: Token::Stress,
        },
    );
    check_row(
        &mut g,
        HOST,
        Action::SetPhase {
            phase: Phase::Planning,
            round: 1,
        },
    );
    // Tarcza: bez poprzedniej -> brak tarczy; z poprzednią odsłoniętą -> wraca odsłonięta.
    let mut sec = Secrets::new(GAME);
    check_row(
        &mut g,
        HOST,
        sec.commit_dial(a, Maneuver::straight(2), secret(1)),
    );
    g.ok(HOST, sec.commit_dial(a, Maneuver::straight(3), secret(2)));
    g.ok(HOST, sec.reveal_dial(&g.s, a).unwrap());
    check_row(
        &mut g,
        HOST,
        sec.commit_dial(a, Maneuver::straight(1), secret(3)),
    );
    assert_eq!(g.s.dials[&a].revealed, Some(Maneuver::straight(3)));
    // Ścianka kości (także w cudzym rzucie).
    let r = g.roll(HOST, 10);
    let RollOutcome::Dice { faces, .. } = &g.s.roll_results[&r].outcome else {
        panic!()
    };
    let face = if faces[1] == DieFace::Hit {
        DieFace::Blank
    } else {
        DieFace::Hit
    };
    check_row(
        &mut g,
        GUEST,
        Action::SetDieFace {
            roll: r,
            die: 1,
            face,
        },
    );
    // Wystawienia.
    check_row(
        &mut g,
        GUEST,
        Action::SpawnTestShip {
            owner: HOST,
            size: BaseSize::Large,
            pose: Pose::new(0, -200_000, 0),
            name: "y".into(),
        },
    );
    check_row(
        &mut g,
        GUEST,
        Action::SpawnSquad {
            player: GUEST,
            squad: squad(2),
        },
    );
    let ships = spawned_squad(&g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad: squad(1),
        },
    ));
    check_row(
        &mut g,
        HOST,
        Action::FlipCard {
            ship: ships[0],
            card: 0,
        },
    );
    check_row(
        &mut g,
        GUEST,
        Action::SetCounter {
            ship: ships[0],
            counter: Counter::UpgradeCharges(0),
            value: 0,
        },
    );

    // Akcje bez zmiany nie dają wpisu: ta sama poza, ten sam licznik, ta sama faza.
    let n = g.stack(HOST);
    let p = g.pose(a);
    g.ok(HOST, Action::SetPose { object: a, pose: p });
    g.ok(
        HOST,
        Action::SetCounter {
            ship: a,
            counter: Counter::Hull,
            value: 0,
        },
    );
    g.ok(
        HOST,
        Action::SetPhase {
            phase: g.s.phase,
            round: g.s.round,
        },
    );
    // Czat nie rusza stosu.
    g.ok(HOST, Action::Chat { text: "hej".into() });
    assert_eq!(g.stack(HOST), n);

    let replayed = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(replayed, g.s);
}

#[test]
fn undo_blocked_move_gives_no_entry() {
    let mut g = Game::new();
    let a = g.spawn(HOST, HOST, Pose::new(0, 0, 0));
    // Statek tuż obok z prawej: beczka w prawo jest zablokowana.
    g.spawn(HOST, GUEST, Pose::new(45_000, 0, 0));
    let n = g.stack(HOST);
    let Ok(Move::Action(roll)) = parse_code("rr") else {
        panic!()
    };
    let ev = g.ok(
        HOST,
        Action::ExecuteActionMove {
            ship: a,
            action_move: roll,
        },
    );
    assert!(
        matches!(
            &ev[..],
            [Event::Moved {
                kind: MoveKind::Blocked,
                ..
            }]
        ),
        "{ev:?}"
    );
    assert_eq!(g.stack(HOST), n);
}

#[test]
fn undo_host_does_not_touch_guest() {
    let mut g = Game::new();
    let a = g.spawn(HOST, HOST, Pose::new(-200_000, 0, 0));
    let b = g.spawn(GUEST, GUEST, Pose::new(200_000, 0, 0));
    let straight = |ship| Action::ExecuteManeuver {
        ship,
        maneuver: Maneuver::straight(2),
    };
    g.ok(HOST, straight(a));
    g.ok(GUEST, straight(b));
    let guest_stack = g.s.player(GUEST).undo.clone();
    let b_pose = g.pose(b);
    let a_moved = g.pose(a);
    let (_, applied, moved) = g.undo(HOST);
    assert!(applied);
    assert_eq!(g.pose(a), Pose::new(-200_000, 0, 0));
    assert_eq!(moved, Some((a, a_moved, Pose::new(-200_000, 0, 0))));
    assert_eq!(g.pose(b), b_pose);
    assert_eq!(g.s.player(GUEST).undo, guest_stack);
}

#[test]
fn undo_stale_entry_is_popped_without_change() {
    let mut g = Game::new();
    let a = g.spawn(HOST, HOST, Pose::new(0, 0, 0));
    let (p1, p2) = (Pose::new(10_000, 0, 0), Pose::new(20_000, 0, 0));
    g.ok(
        HOST,
        Action::SetPose {
            object: a,
            pose: p1,
        },
    );
    g.ok(
        GUEST,
        Action::SetPose {
            object: a,
            pose: p2,
        },
    );
    let host_seq = g.s.player(HOST).undo.last().unwrap().seq;
    let n = g.stack(HOST);
    let before = norm(&g.s);
    let (of_seq, applied, moved) = g.undo(HOST);
    assert_eq!((of_seq, applied, moved), (host_seq, false, None));
    assert_eq!(norm(&g.s), before, "poza stosem nic się nie zmienia");
    assert_eq!(g.pose(a), p2, "zmiana gościa zostaje");
    assert_eq!(g.stack(HOST), n - 1);
    // Gość cofa swoją zmianę: statek wraca do pozy sprzed niej.
    let (_, applied, _) = g.undo(GUEST);
    assert!(applied);
    assert_eq!(g.pose(a), p1);
}

#[test]
fn undo_counter_is_differential() {
    let mut g = Game::new();
    let a = g.spawn(HOST, HOST, Pose::new(0, 0, 0));
    let hull = |value| Action::SetCounter {
        ship: a,
        counter: Counter::Hull,
        value,
    };
    g.ok(GUEST, hull(3));
    g.ok(HOST, hull(2));
    g.ok(GUEST, hull(1));
    assert!(g.undo(HOST).1);
    assert_eq!(g.s.ship(a).unwrap().counter(Counter::Hull), 2);
    // Nasycenie do zera: host 2 -> 5 (+3), gość 5 -> 1, cofnięcie hosta daje 0, nie -2.
    g.ok(HOST, hull(5));
    g.ok(GUEST, hull(1));
    assert!(g.undo(HOST).1);
    assert_eq!(g.s.ship(a).unwrap().counter(Counter::Hull), 0);
    assert!(!g.s.ship(a).unwrap().counters.contains_key(&Counter::Hull));
}

#[test]
fn undo_dial_reveal_hides_dial_with_same_commit() {
    let mut g = Game::new();
    let a = g.spawn(HOST, HOST, Pose::new(0, 0, 0));
    let mut sec = Secrets::new(GAME);
    let m = Maneuver::straight(2);
    g.ok(HOST, sec.commit_dial(a, m, secret(1)));
    let commit = g.s.dials[&a].commit;
    let before = g.s.clone();
    g.ok(HOST, sec.reveal_dial(&g.s, a).unwrap());
    // Sekret odsłoniętej tarczy zostaje po `prune`, więc da się ją odsłonić ponownie.
    sec.prune(&g.s);
    assert_eq!(sec.dials.len(), 1);
    let (_, applied, _) = g.undo(HOST);
    assert!(applied);
    assert_eq!(norm(&g.s), norm(&before));
    assert_eq!(g.s.dials[&a].commit, commit);
    assert_eq!(g.s.dials[&a].revealed, None);
    // Ponowne odsłonięcie daje ten sam manewr (commit się nie zmienił).
    let reveal = sec.reveal_dial(&g.s, a).unwrap();
    assert!(matches!(reveal, Action::DialReveal { maneuver, .. } if maneuver == m));
    g.ok(HOST, reveal);
    // Manewr po odsłonięciu cofa się pierwszy; potem odsłonięcie; potem zakrycie.
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: m,
        },
    );
    assert!(g.undo(HOST).1);
    assert!(g.undo(HOST).1);
    assert_eq!(g.s.dials[&a].revealed, None);
    assert!(g.undo(HOST).1);
    assert!(!g.s.dials.contains_key(&a));
    // Wykonana przez przeciwnika tarcza: cofnięcie odsłonięcia jest nieaktualne.
    g.ok(HOST, sec.commit_dial(a, m, secret(2)));
    g.ok(HOST, sec.reveal_dial(&g.s, a).unwrap());
    g.ok(
        GUEST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: m,
        },
    );
    assert!(!g.undo(HOST).1);
    assert!(g.s.dials[&a].executed);
    assert_eq!(g.s.dials[&a].revealed, Some(m));
}

#[test]
fn undo_roll_reverts_whole_roll() {
    let mut g = Game::new();
    // Statek wystawia gość, żeby stos hosta zaczynał się pusty.
    let a = g.spawn(GUEST, HOST, Pose::new(0, 0, 0));
    let mut sec = Secrets::new(GAME);
    g.ok(
        GUEST,
        Action::SetCounter {
            ship: a,
            counter: Counter::Force,
            value: 1,
        },
    );
    // Rzut w toku przed wkładem przeciwnika: cofnięcie go usuwa (wyniku nikt nie zna).
    let before = g.s.clone();
    let seed_a = secret(5);
    g.ok(HOST, sec.commit_roll(RollSpec::Index { n: 6 }, seed_a));
    assert!(g.undo(HOST).1);
    assert!(g.s.rolls.is_empty());
    let mut expect = norm(&before);
    expect.next_roll = g.s.next_roll;
    assert_eq!(norm(&g.s), expect);
    // Ujawnienie tamtego rzutu po cofnięciu jest odrzucane; nowy rzut dostaje nowy numer.
    assert_eq!(
        g.err(HOST, Action::RollReveal { roll: 1, seed_a }),
        ActionError::UnknownRoll(1)
    );

    // Po wkładzie przeciwnika rzucający zna wynik: ukryty przerzut przez `Undo` jest
    // niemożliwy. Wpis jest nieaktualny (zdjęty bez zmiany), rzut czeka na ujawnienie, a nowy
    // rzut nie wchodzi, dopóki ten nie jest ujawniony.
    let seed_a = secret(7);
    g.ok(HOST, sec.commit_roll(RollSpec::Index { n: 6 }, seed_a));
    g.ok(GUEST, contribute(2, secret(8)));
    assert_eq!(g.stack(GUEST), 2, "wkład nie daje wpisu");
    let pending = g.s.clone();
    let (_, applied, _) = g.undo(HOST);
    assert!(!applied, "cofnięcie rzutu po wkładzie przeciwnika");
    assert_eq!(norm(&g.s), norm(&pending));
    assert!(g.s.rolls[&2].contribution.is_some());
    assert_eq!(g.stack(HOST), 0);
    assert_eq!(
        g.err(HOST, sec.commit_roll(RollSpec::Index { n: 6 }, secret(9))),
        ActionError::RollPending(2)
    );
    g.ok(HOST, Action::RollReveal { roll: 2, seed_a });
    assert!(g.s.roll_results.contains_key(&2));
    assert_eq!(g.err(HOST, Action::Undo), ActionError::NothingToUndo(HOST));
    // Przerzut w toku po wkładzie: tak samo.
    let seed_r = secret(10);
    let r1 = g.roll(HOST, 11);
    let r1_result = g.s.roll_results[&r1].clone();
    g.ok(
        HOST,
        sec.commit_roll(
            RollSpec::Reroll {
                of: r1,
                dice: vec![0],
            },
            seed_r,
        ),
    );
    let rr = g.s.next_roll - 1;
    g.ok(GUEST, contribute(rr, secret(12)));
    assert!(!g.undo(HOST).1);
    assert!(g.s.rolls.contains_key(&rr));
    g.ok(
        HOST,
        Action::RollReveal {
            roll: rr,
            seed_a: seed_r,
        },
    );
    // Przerzut nie ma już własnego wpisu; zostaje wpis r1 (aktualny tylko, gdy przerzut
    // dał te same ścianki).
    let changed = g.s.roll_results[&r1] != r1_result;
    assert_eq!(g.undo(HOST).1, !changed);
    assert_eq!(g.err(HOST, Action::Undo), ActionError::NothingToUndo(HOST));

    // Rzut ujawniony: jedno `Undo` zdejmuje wynik i sam rzut.
    let before = g.s.clone();
    let r = g.roll(HOST, 20);
    assert_eq!(r, 5);
    assert_eq!(g.stack(HOST), 1);
    assert!(matches!(
        g.s.player(HOST).undo[0].ops[0],
        crate::state::UndoOp::Roll {
            roll: 5,
            after: Some(_),
            ..
        }
    ));
    assert!(g.undo(HOST).1);
    let mut expect = norm(&before);
    expect.next_roll = g.s.next_roll;
    assert_eq!(norm(&g.s), expect);
    assert_eq!(g.err(HOST, Action::Undo), ActionError::NothingToUndo(HOST));

    // Przerzut: cofnięcie przywraca ścianki sprzed przerzutu, potem cofa się rzut.
    let r = g.roll(HOST, 30);
    let faces_before = g.s.roll_results[&r].clone();
    let seed = secret(31);
    g.ok(
        HOST,
        Action::RollCommit {
            spec: RollSpec::Reroll {
                of: r,
                dice: vec![0, 2],
            },
            commit: crate::fair::roll_commit(&seed),
        },
    );
    let rr = g.s.next_roll - 1;
    // Rzut przerzucany czeka na przerzut w toku: jego wpis jest głębiej na stosie.
    g.ok(GUEST, contribute(rr, secret(32)));
    g.ok(
        HOST,
        Action::RollReveal {
            roll: rr,
            seed_a: seed,
        },
    );
    assert!(g.undo(HOST).1);
    assert_eq!(g.s.roll_results[&r], faces_before);
    assert!(!g.s.roll_results.contains_key(&rr));
    assert!(g.undo(HOST).1);
    assert!(!g.s.roll_results.contains_key(&r));

    // Ścianka zmieniona później przez przeciwnika: wynik zostaje, wpis nieaktualny.
    let r = g.roll(HOST, 40);
    let RollOutcome::Dice { faces, .. } = &g.s.roll_results[&r].outcome else {
        panic!()
    };
    let face = if faces[0] == DieFace::Crit {
        DieFace::Hit
    } else {
        DieFace::Crit
    };
    g.ok(
        GUEST,
        Action::SetDieFace {
            roll: r,
            die: 0,
            face,
        },
    );
    assert!(!g.undo(HOST).1);
    assert!(g.s.roll_results.contains_key(&r));
    // Stos gościa: wystawienie, licznik, ścianka; cofnięcia hosta go nie ruszały.
    assert_eq!(g.stack(GUEST), 3);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn undo_dial_commit_and_executed_flag() {
    let mut g = Game::new();
    let a = g.spawn(HOST, HOST, Pose::new(0, 0, 0));
    let mut sec = Secrets::new(GAME);
    // Zakrycie i cofnięcie: brak tarczy (także gdy przedtem była zakryta inna).
    g.ok(HOST, sec.commit_dial(a, Maneuver::straight(1), secret(1)));
    g.ok(HOST, sec.commit_dial(a, Maneuver::straight(2), secret(2)));
    assert!(g.undo(HOST).1);
    assert!(!g.s.dials.contains_key(&a));

    // Odsłonięcie, manewr: tarcza wykonana.
    g.ok(HOST, sec.commit_dial(a, Maneuver::straight(2), secret(3)));
    g.ok(HOST, sec.reveal_dial(&g.s, a).unwrap());
    let start = g.pose(a);
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(2),
        },
    );
    assert!(g.s.dials[&a].executed);
    // Ruch z akcji wykonany później i cofnięty nie zmienia `executed`.
    g.ok(
        HOST,
        Action::ExecuteActionMove {
            ship: a,
            action_move: ActionMove::Adjust { forward: true },
        },
    );
    assert!(g.s.dials[&a].executed);
    assert!(g.undo(HOST).1);
    assert!(g.s.dials[&a].executed);
    // Drugi manewr nie wykonuje już wykonanej tarczy; jego cofnięcie jej nie zeruje.
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(1),
        },
    );
    assert!(g.undo(HOST).1);
    assert!(g.s.dials[&a].executed);
    // Cofnięcie manewru z tarczy: statek wraca, tarcza znów do wykonania.
    assert!(g.undo(HOST).1);
    assert_eq!(g.pose(a), start);
    assert!(!g.s.dials[&a].executed);
    assert_eq!(g.s.dials[&a].revealed, Some(Maneuver::straight(2)));

    // Zastąpienie odsłoniętej, niewykonanej tarczy: ostrzeżenie w zdarzeniu.
    let ev = g.ok(HOST, sec.commit_dial(a, Maneuver::straight(3), secret(4)));
    assert!(
        matches!(
            ev[..],
            [Event::DialCommitted {
                replaced_revealed: true,
                ..
            }]
        ),
        "{ev:?}"
    );
    assert!(g.undo(HOST).1);
    assert_eq!(g.s.dials[&a].revealed, Some(Maneuver::straight(2)));
    assert!(!g.s.dials[&a].executed);
    // Po wykonaniu zastąpienie nie jest ostrzeżeniem; zastąpienie zakrytej też nie.
    g.ok(
        HOST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(2),
        },
    );
    for (m, n) in [(3, 5), (4, 6)] {
        let ev = g.ok(HOST, sec.commit_dial(a, Maneuver::straight(m), secret(n)));
        assert!(
            matches!(
                ev[..],
                [Event::DialCommitted {
                    replaced_revealed: false,
                    ..
                }]
            ),
            "{ev:?}"
        );
    }
    assert!(!g.s.dials[&a].executed);
}

#[test]
fn undo_spawn_squad_removes_ships_and_allows_respawn() {
    let mut sec = Secrets::new(GAME);
    // Bez barier: po zakryciu i odsłonięciu tarczy trzy `Undo` zdejmują eskadrę.
    let mut g = Game::new();
    let ships = spawned_squad(&g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad: squad(3),
        },
    ));
    assert_eq!(ships.len(), 3);
    g.ok(
        HOST,
        sec.commit_dial(ships[2], Maneuver::straight(1), secret(2)),
    );
    g.ok(HOST, sec.reveal_dial(&g.s, ships[2]).unwrap());
    for _ in 0..3 {
        assert!(g.undo(HOST).1);
    }
    assert!(g.s.ships.is_empty() && g.s.dials.is_empty());
    assert!(g.s.player(HOST).squad.is_none());

    // Cofnięcie zdejmuje statki, ich tarcze i namierzenia na nie.
    let mut g = Game::new();
    let ships = spawned_squad(&g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad: squad(3),
        },
    ));
    let gs = g.spawn(GUEST, GUEST, Pose::new(0, 300_000, 180_000));
    let lock = Token::Lock { target: ships[1] };
    g.ok(
        GUEST,
        Action::AddToken {
            ship: gs,
            token: lock,
        },
    );
    g.ok(
        HOST,
        Action::AddToken {
            ship: ships[0],
            token: Token::Lock { target: gs },
        },
    );
    g.ok(
        HOST,
        Action::SetCounter {
            ship: ships[0],
            counter: Counter::Hull,
            value: 1,
        },
    );
    // Gość przesuwa statek eskadry hosta: to jego wpis, statek i tak zniknie z eskadrą.
    g.ok(
        GUEST,
        Action::SetPose {
            object: ships[2],
            pose: Pose::new(0, -100_000, 0),
        },
    );
    assert!(g.undo(HOST).1); // kadłub
    assert!(g.undo(HOST).1); // namierzenie
    let (_, applied, _) = g.undo(HOST); // eskadra
    assert!(applied);
    assert!(ships.iter().all(|id| g.s.ship(*id).is_none()));
    assert!(g.s.player(HOST).squad.is_none());
    assert_eq!(g.s.ship(gs).unwrap().token_count(lock), 0);
    // Wpisy gościa o zniknięte rzeczy są nieaktualne (poza statku, namierzenie).
    assert!(!g.undo(GUEST).1);
    assert!(!g.undo(GUEST).1);
    // Eskadrę można wystawić ponownie; identyfikatory nie wracają.
    let again = spawned_squad(&g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad: squad(2),
        },
    ));
    assert!(again.iter().all(|id| !ships.contains(id)));
    assert!(g.s.player(HOST).squad.is_some());

    // Statek wystawiony przez gościa dla hosta znika razem z tarczą hosta.
    let hs = g.spawn(GUEST, HOST, Pose::new(-200_000, 0, 0));
    g.ok(HOST, sec.commit_dial(hs, Maneuver::straight(1), secret(3)));
    assert!(g.undo(GUEST).1);
    assert!(g.s.ship(hs).is_none() && !g.s.dials.contains_key(&hs));
    assert!(!g.undo(HOST).1, "tarczy już nie ma");
    assert!(g.s.player(HOST).squad.is_some(), "eskadra hosta zostaje");
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn undo_spawn_squad_replays() {
    // To samo przez sam log: wystawienie, cofnięcie, ponowne wystawienie, replay.
    let mut g = Game::new();
    let first = spawned_squad(&g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad: squad(3),
        },
    ));
    let gs = g.spawn(GUEST, GUEST, Pose::new(0, 300_000, 180_000));
    g.ok(
        GUEST,
        Action::AddToken {
            ship: gs,
            token: Token::Lock { target: first[0] },
        },
    );
    assert_eq!(
        g.err(
            GUEST,
            Action::SpawnSquad {
                player: HOST,
                squad: squad(1)
            }
        ),
        ActionError::NotYourSquad(HOST)
    );
    assert!(g.undo(HOST).1);
    assert!(g.s.ships.keys().all(|id| *id == gs));
    assert!(g.s.ship(gs).unwrap().tokens.is_empty());
    g.ok(
        HOST,
        Action::SpawnSquad {
            player: HOST,
            squad: squad(1),
        },
    );
    assert_eq!(
        g.err(
            HOST,
            Action::SpawnSquad {
                player: HOST,
                squad: squad(1)
            }
        ),
        ActionError::SquadAlreadyPlaced(HOST)
    );
    assert!(!g.undo(GUEST).1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn undo_stack_is_capped() {
    use crate::action::MAX_UNDO;
    let mut g = Game::new();
    let a = g.spawn(GUEST, HOST, Pose::new(0, 0, 0));
    for v in 1..=40u16 {
        g.ok(
            HOST,
            Action::SetCounter {
                ship: a,
                counter: Counter::Hull,
                value: v,
            },
        );
    }
    assert_eq!(MAX_UNDO, 32);
    let undo = &g.s.player(HOST).undo;
    assert_eq!(undo.len(), MAX_UNDO);
    // Najstarsze odpadły: zostały akcje 9..=40 (seq 10..=41, seq 1 to wystawienie).
    assert_eq!(undo.first().unwrap().seq, 10);
    assert_eq!(undo.last().unwrap().seq, 41);
    for _ in 0..MAX_UNDO {
        assert!(g.undo(HOST).1);
    }
    assert_eq!(g.s.ship(a).unwrap().counter(Counter::Hull), 8);
    assert_eq!(g.err(HOST, Action::Undo), ActionError::NothingToUndo(HOST));
}

#[test]
fn undo_save_keeps_stacks_and_rejects_format_4() {
    let mut g = Game::new();
    let a = g.spawn(HOST, HOST, Pose::new(0, 0, 0));
    g.ok(
        GUEST,
        Action::ExecuteManeuver {
            ship: a,
            maneuver: Maneuver::straight(1),
        },
    );
    g.ok(
        HOST,
        Action::AddToken {
            ship: a,
            token: Token::Focus,
        },
    );
    g.undo(HOST);
    let mid = g.log.len();
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Planning,
            round: 1,
        },
    );
    g.undo(GUEST);
    let snapshot = replay(GameState::new(GAME), &g.log[..mid]).unwrap();
    assert!(snapshot.players.iter().all(|p| !p.undo.is_empty()));
    let save = SaveFile::new(snapshot, g.log[mid..].to_vec());
    let bytes = save.to_bytes();
    let back = SaveFile::from_bytes(&bytes).unwrap();
    assert_eq!(back, save);
    assert_eq!(back.snapshot.players, save.snapshot.players);
    let restored = back.restore().unwrap();
    assert_eq!(restored, g.s);
    assert_eq!(state_hash(&restored), state_hash(&g.s));
    assert_eq!((g.stack(HOST), g.stack(GUEST)), (2, 0));

    assert_eq!(SAVE_FORMAT, 28);
    let old = SaveFile {
        format: 12,
        ..save.clone()
    }
    .to_bytes();
    assert_eq!(
        SaveFile::from_bytes(&old),
        Err(SaveError::UnsupportedFormat(12))
    );
    assert_eq!(
        SaveFile::peek_data_hash(&old),
        Err(SaveError::UnsupportedFormat(12))
    );
}
