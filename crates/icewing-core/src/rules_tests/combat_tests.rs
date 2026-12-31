//! Testy kroku 12b.2: przebieg ataku krok po kroku (`GameState::attack`, okna modyfikacji wg
//! RR bez automatycznego pomijania), liczba kości w chwili rzutu, porównanie, ogień
//! jednoczesny, cofanie kroków ataku i odtworzenie logu. Gałęzie FlyCasual `fc_*` (6.1, TOK-1,
//! DES-2, DES-3, END-1; docs/flycasual-port.md sekcje 6 i 16), `xwa_*` (STN-2, DEP-2, RR CLOAK,
//! RR TRACTOR), odstępstwa `user_*`. Harness `G` i pomocniki z `rules_tests.rs`.

use super::*;
use crate::log::apply_entry;
use crate::rules::ModDenied;
use crate::state::{Attack, AttackResult, DieColor, ModSource, RollId};

mod knowledge_tests;
mod modifier_interactions;

/// Karta pilota: inicjatywa, wartość ataku (łuk przedni), zwrotność, kadłub; bez tarcz.
fn pilot(initiative: u8, attack: u8, agility: u8, hull: u16) -> ShipCard {
    let mut c = card(initiative);
    c.attacks[0].value = attack;
    c.agility = agility;
    c.hull = hull;
    c
}

/// Mała baza w `(x, y)` mm z kursem w stopniach.
fn at(x: i32, y: i32, heading_deg: i32) -> Pose {
    Pose::new(x * 1000, y * 1000, heading_deg * 1000)
}

/// Rozstawienie statków hosta i gościa w podanych pozach, potem faza walki rundy 1
/// (`SetPhase` w rozstawieniu). Identyfikatory w kolejności list.
fn battle(host: &[(ShipCard, Pose)], guest: &[(ShipCard, Pose)]) -> (G, Vec<ObjectId>) {
    let mut g = G::new();
    let mut ids = g.squad_of(HOST, host.iter().map(|(c, _)| c.clone()).collect());
    ids.extend(g.squad_of(GUEST, guest.iter().map(|(c, _)| c.clone()).collect()));
    for (id, (_, pose)) in ids.clone().into_iter().zip(host.iter().chain(guest)) {
        g.place(id, *pose);
    }
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Engagement,
            round: 1,
        },
    );
    (g, ids)
}

/// Host (atak 3, zwrotność 2) w (0, 0) przodem do +Y, gość naprzeciw w (0, 200): zasięg 2,
/// bez premii; atak 3 kości, obrona 2. Inicjatywa hosta 5, gościa 4.
fn duel_at_range_2(host: ShipCard, guest: ShipCard) -> (G, ObjectId, ObjectId) {
    let (g, ids) = battle(&[(host, at(0, 0, 0))], &[(guest, at(0, 200, 180))]);
    (g, ids[0], ids[1])
}

fn engage(ship: ObjectId, target: ObjectId) -> Action {
    Action::Engage {
        ship,
        target,
        weapon: Weapon::default(),
    }
}

fn commit(spec: RollSpec) -> Action {
    Action::RollCommit {
        spec,
        commit: [1; 32],
    }
}

impl G {
    fn attack(&self) -> Attack {
        self.s.attack.clone().expect("atak w toku")
    }

    fn step(&self) -> AttackStep {
        self.attack().step
    }

    /// Ścianki rzutu `roll` ustawione ręcznie (`SetDieFace` hosta), kość po kości.
    fn set_faces(&mut self, roll: RollId, faces: &[DieFace]) {
        for (die, face) in faces.iter().enumerate() {
            let die = die as u8;
            self.ok(
                HOST,
                Action::SetDieFace {
                    roll,
                    die,
                    face: *face,
                },
            );
        }
    }

    /// Rzut kości ataku (liczba z rdzenia) i ustawienie ścianek; id rzutu.
    fn attack_roll_with(&mut self, faces: &[DieFace]) -> RollId {
        assert_eq!(self.step(), AttackStep::RollAttack);
        self.attack_step(false);
        let roll = self.attack().attack_roll.expect("rzut ataku");
        self.set_faces(roll, faces);
        roll
    }

    /// Okna kości ataku (obrońca, atakujący), rzut obrony z ustawionymi ściankami, okno
    /// atakującego: stan "okno obrońcy przy kościach obrony".
    fn defense_roll_with(&mut self, faces: &[DieFace]) {
        self.attack_step(false);
        self.attack_step(false);
        assert_eq!(self.step(), AttackStep::RollDefense);
        self.attack_step(false);
        let roll = self.attack().defense_roll.expect("rzut obrony");
        self.set_faces(roll, faces);
        self.attack_step(false);
        assert_eq!(self.step(), AttackStep::DefenderModifiesDefense);
    }
}

use DieFace::{Blank, Crit, Evade, Focus, Hit};

#[test]
fn fc_attack_steps_in_order() {
    // FlyCasual: Combat.cs:115-454, DiceModificationsManager.cs:20-28 (6.1 kroki 7-17); okna
    // wg RR ATTACK 2b/3b (decyzja użytkownika 12b-1). Każda akcja w złym kroku albo nie tego
    // gracza odrzucona właściwym błędem, stan bez zmian (`G::err`).
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 5), pilot(4, 3, 2, 5));
    assert_eq!(g.rule(HOST, Action::EndDiceStep), RuleError::NoAttack);
    assert_eq!(
        g.rule(HOST, commit(RollSpec::Attack { count: 3 })),
        RuleError::NoAttack
    );
    assert_eq!(
        g.rule(GUEST, commit(RollSpec::Defense { count: 2 })),
        RuleError::NoAttack
    );
    let ev = g.ok(HOST, engage(h, x));
    assert!(matches!(ev[..], [Event::Engaged { .. }]));
    let a = g.attack();
    assert_eq!((a.attacker, a.defender, a.range), (h, x, 2));
    assert_eq!((a.step, a.seq), (AttackStep::RollAttack, g.s.seq));
    assert_eq!(
        (rules::attack_dice(&g.s), rules::defense_dice(&g.s)),
        (3, 2)
    );
    assert_eq!(rules::step_player(&g.s), Some(HOST));
    let damage = |hits, crits| {
        commit(RollSpec::Damage {
            ship: x,
            hits,
            crits,
        })
    };

    // Rzut ataku.
    assert_eq!(
        g.rule(GUEST, Action::EndDiceStep),
        RuleError::NotYourDiceStep
    );
    assert_eq!(
        g.rule(HOST, Action::EndDiceStep),
        RuleError::WrongAttackStep
    );
    assert_eq!(
        g.rule(GUEST, commit(RollSpec::Attack { count: 3 })),
        RuleError::NotYourDiceStep
    );
    assert_eq!(
        g.rule(GUEST, commit(RollSpec::Defense { count: 2 })),
        RuleError::WrongAttackStep
    );
    assert_eq!(
        g.rule(HOST, commit(RollSpec::Attack { count: 2 })),
        RuleError::WrongDiceCount { expected: 3 }
    );
    assert_eq!(g.rule(GUEST, damage(0, 0)), RuleError::WrongAttackStep);
    assert_eq!(g.err(HOST, damage(0, 0)), ActionError::NotOwner(x));
    let ev = g.attack_step(false);
    assert!(
        matches!(ev[0], Event::DiceRolled { color: DieColor::Red, ref faces, .. } if faces.len() == 3)
    );
    assert_eq!(g.step(), AttackStep::DefenderModifiesAttack);

    // Okno obrońcy (kości ataku).
    assert_eq!(rules::step_player(&g.s), Some(GUEST));
    assert_eq!(
        g.rule(HOST, Action::EndDiceStep),
        RuleError::NotYourDiceStep
    );
    assert_eq!(
        g.rule(GUEST, commit(RollSpec::Defense { count: 2 })),
        RuleError::WrongAttackStep
    );
    let ev = g.ok(GUEST, Action::EndDiceStep);
    assert_eq!(
        ev,
        vec![Event::DiceStepEnded {
            ship: x,
            from: AttackStep::DefenderModifiesAttack,
            to: AttackStep::AttackerModifiesAttack
        }]
    );

    // Okno atakującego (kości ataku).
    assert_eq!(
        g.rule(GUEST, Action::EndDiceStep),
        RuleError::NotYourDiceStep
    );
    assert_eq!(
        g.rule(GUEST, commit(RollSpec::Defense { count: 2 })),
        RuleError::WrongAttackStep
    );
    g.ok(HOST, Action::EndDiceStep);
    assert_eq!(g.step(), AttackStep::RollDefense);

    // Rzut obrony.
    assert_eq!(
        g.rule(HOST, Action::EndDiceStep),
        RuleError::NotYourDiceStep
    );
    assert_eq!(
        g.rule(GUEST, Action::EndDiceStep),
        RuleError::WrongAttackStep
    );
    assert_eq!(
        g.rule(GUEST, commit(RollSpec::Defense { count: 3 })),
        RuleError::WrongDiceCount { expected: 2 }
    );
    assert_eq!(
        g.rule(HOST, commit(RollSpec::Attack { count: 3 })),
        RuleError::WrongAttackStep
    );
    g.attack_step(false);
    assert_eq!(g.step(), AttackStep::AttackerModifiesDefense);

    // Okno atakującego (kości obrony).
    assert_eq!(
        g.rule(GUEST, Action::EndDiceStep),
        RuleError::NotYourDiceStep
    );
    assert_eq!(g.rule(GUEST, damage(0, 0)), RuleError::WrongAttackStep);
    g.ok(HOST, Action::EndDiceStep);
    assert_eq!(g.step(), AttackStep::DefenderModifiesDefense);

    // Obie strony po neutralizacji mają własne okno.
    assert_eq!(
        g.rule(HOST, Action::EndDiceStep),
        RuleError::NotYourDiceStep
    );
    assert_eq!(g.rule(GUEST, damage(0, 0)), RuleError::WrongAttackStep);
    g.neutralize();
    assert_eq!(
        g.rule(GUEST, Action::EndDiceStep),
        RuleError::WrongAttackStep
    );
    let r = rules::outcome(&g.s).unwrap();
    assert_eq!(
        g.rule(GUEST, damage(r.hits + 1, r.crits)),
        RuleError::DamageMismatch {
            hits: r.hits,
            crits: r.crits
        }
    );
    // Rzut obrażeń w trzech krokach: między commitem a ujawnieniem krok `Damage`.
    let seed_a = secret(4242);
    let roll = g.s.next_roll;
    let a = g.sec[1].commit_roll(
        RollSpec::Damage {
            ship: x,
            hits: r.hits,
            crits: r.crits,
        },
        seed_a,
    );
    g.ok(GUEST, a);
    assert_eq!(g.step(), AttackStep::Damage);
    assert_eq!(g.attack().result, Some(r));
    assert_eq!(
        g.rule(GUEST, Action::EndDiceStep),
        RuleError::WrongAttackStep
    );
    assert_eq!(
        g.rule(HOST, Action::Pass { ship: h }),
        RuleError::AttackInProgress
    );
    g.ok(HOST, contribute(roll, secret(4243)));
    let ev = g.ok(GUEST, Action::RollReveal { roll, seed_a });
    assert!(ev.contains(&Event::AttackFinished {
        attacker: h,
        defender: x,
        result: r
    }));
    assert_eq!(g.s.attack, None);
    assert_eq!(g.rule(GUEST, Action::EndDiceStep), RuleError::NoAttack);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn user_modify_windows_rr_order_without_auto_skip() {
    // Decyzja użytkownika 12b-1 (2026-12-02): okna wg RR (kości ataku: obrońca, potem
    // atakujący; kości obrony: atakujący, potem obrońca), bez automatycznego pomijania: statki
    // bez żetonów, Mocy i kart, a każde okno czeka na "Done" swojego gracza.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 5), pilot(4, 3, 2, 5));
    assert!(g.s.ships.values().all(|s| s.tokens.is_empty()));
    g.ok(HOST, engage(h, x));
    let mut order = Vec::new();
    while g.s.attack.is_some() {
        let a = g.attack();
        order.push((a.step, rules::step_player(&g.s).unwrap()));
        // Niezwiązana akcja nie przesuwa kroku.
        g.ok(HOST, Action::Chat { text: "x".into() });
        assert_eq!(g.step(), a.step);
        g.attack_step(false);
    }
    assert_eq!(
        order,
        vec![
            (AttackStep::RollAttack, HOST),
            (AttackStep::DefenderModifiesAttack, GUEST),
            (AttackStep::AttackerModifiesAttack, HOST),
            (AttackStep::RollDefense, GUEST),
            (AttackStep::AttackerModifiesDefense, HOST),
            (AttackStep::DefenderModifiesDefense, GUEST),
            (AttackStep::AttackerBeforeNeutralize, HOST),
            (AttackStep::DefenderBeforeNeutralize, GUEST),
            (AttackStep::AttackerAfterNeutralize, HOST),
            (AttackStep::DefenderAfterNeutralize, GUEST),
        ]
    );
}

#[test]
fn fc_attack_blocks_other_engage_pass_nextphase() {
    // R2: atak w toku blokuje każde inne `Engage`, `Pass` i `NextPhase`; reszta jest wolna,
    // `Undo` nigdy nie jest blokowane (cofnięcie `Engage` zamyka atak).
    let (mut g, ids) = battle(
        &[
            (pilot(5, 3, 2, 5), at(0, 0, 0)),
            (pilot(5, 3, 2, 5), at(-100, 0, 0)),
        ],
        &[(pilot(5, 3, 2, 5), at(0, 200, 180))],
    );
    let (h1, h2, x) = (ids[0], ids[1], ids[2]);
    g.ok(HOST, engage(h1, x));
    let busy = RuleError::AttackInProgress;
    assert_eq!(g.rule(HOST, engage(h2, x)), busy);
    assert_eq!(g.rule(GUEST, engage(x, h1)), busy);
    assert_eq!(g.rule(HOST, engage(h1, x)), busy);
    assert_eq!(g.rule(HOST, Action::Pass { ship: h2 }), busy);
    assert_eq!(g.rule(GUEST, Action::Pass { ship: x }), busy);
    assert_eq!(g.rule(GUEST, Action::NextPhase), busy);
    assert_eq!(rules::can_advance(&g.s), Err(busy));
    // Wolne: żetony, liczniki, czat, rzut z tacy.
    g.ok(
        GUEST,
        Action::AddToken {
            ship: x,
            token: Token::Focus,
        },
    );
    g.ok(HOST, Action::Chat { text: "hm".into() });
    g.fair_roll(
        GUEST,
        RollSpec::Dice {
            color: DieColor::Green,
            count: 2,
        },
    );
    // `Undo` gościa (rzut), potem hosta (`Engage`): atak znika, statek znów na kolejce.
    assert!(g.undo(GUEST));
    assert!(g.undo(HOST));
    assert_eq!(g.s.attack, None);
    assert!(!g.s.ship(h1).unwrap().engaged);
    g.ok(HOST, engage(h1, x));
    g.resolve_attack(true);
    g.ok(HOST, Action::Pass { ship: h2 });
    g.ok(GUEST, Action::Pass { ship: x });
    g.next();
    assert_eq!(g.s.phase, Phase::End);
}

#[test]
fn fc_neutralize_hits_before_crits() {
    // FlyCasual: Combat.cs:313-342, DiceRoll.cs:379-420; RR ATTACK 4: uniki anulują najpierw
    // trafienia, potem krytyki; puste i skupienia nic nie robią.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 3, 9), pilot(4, 3, 3, 9));
    g.ok(HOST, engage(h, x));
    assert_eq!(rules::defense_dice(&g.s), 3);
    g.attack_roll_with(&[Hit, Crit, Crit]);
    let r = |g: &G| {
        let r = rules::outcome(&g.s).unwrap();
        (r.hits, r.crits, r.evades)
    };
    assert_eq!(r(&g), (1, 2, 0));
    g.defense_roll_with(&[Evade, Evade, Focus]);
    assert_eq!(r(&g), (0, 1, 2));
    let roll = g.attack().defense_roll.unwrap();
    g.set_faces(roll, &[Evade, Blank, Blank]);
    assert_eq!(r(&g), (0, 2, 1));
    g.set_faces(roll, &[Evade, Evade, Evade]);
    assert_eq!(r(&g), (0, 0, 3));
    let atk = g.attack().attack_roll.unwrap();
    g.set_faces(atk, &[Hit, Hit, Crit]);
    g.set_faces(roll, &[Evade, Focus, Blank]);
    assert_eq!(r(&g), (1, 1, 1));
    // Wynik zamrożony przy "Apply damage" i zastosowany: 1 trafienie, 1 kryt.
    g.neutralize();
    let ev = g.attack_step(false);
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::AttackFinished {
            result: AttackResult {
                hits: 1,
                crits: 1,
                ..
            },
            ..
        }
    )));
    assert_eq!(g.cnt(x, Counter::Hull), 7);
}

#[test]
fn fc_reinforce_cancels_one_when_more_than_one() {
    // FlyCasual: GenericReinforceToken.cs:41-58, SecondEdition.cs:230-248 (TOK-1); RR
    // REINFORCE: żeton, którego połowa obejmuje atakującego, anuluje 1 wynik (najpierw
    // trafienie), o ile zostaje więcej niż jeden; kilka żetonów działa osobno.
    let case = |attacker: Pose, fore: u16, aft: u16, faces: &[DieFace]| {
        let (mut g, ids) = battle(
            &[(pilot(5, 3, 0, 9), attacker)],
            &[(pilot(4, 3, 0, 9), at(0, 200, 180))],
        );
        let (h, x) = (ids[0], ids[1]);
        g.give(x, Token::ReinforceFore, fore);
        g.give(x, Token::ReinforceAft, aft);
        g.ok(HOST, engage(h, x));
        g.attack_roll_with(faces);
        let r = rules::outcome(&g.s).unwrap();
        (r.hits, r.crits, r.reinforced)
    };
    // Atakujący przed obrońcą (obrońca przodem do niego): przód działa, tył nie.
    let front = at(0, 0, 0);
    assert_eq!(case(front, 1, 0, &[Hit, Hit, Crit]), (1, 1, 1));
    assert_eq!(case(front, 1, 0, &[Crit, Crit, Blank]), (0, 1, 1));
    assert_eq!(case(front, 1, 0, &[Hit, Blank, Blank]), (1, 0, 0));
    assert_eq!(case(front, 0, 1, &[Hit, Hit, Crit]), (2, 1, 0));
    // Dwa żetony: trzy wyniki -> jeden; dwa wyniki -> jeden (drugi żeton nie działa).
    assert_eq!(case(front, 2, 0, &[Hit, Hit, Crit]), (0, 1, 2));
    assert_eq!(case(front, 2, 0, &[Hit, Crit, Blank]), (0, 1, 1));
    assert_eq!(case(front, 0, 1, &[Hit, Crit, Blank]), (1, 1, 0));
    // Atakujący za obrońcą (obrońca tyłem do niego): działa tył.
    let (mut g, ids) = battle(
        &[(pilot(5, 3, 0, 9), at(0, 0, 0))],
        &[(pilot(4, 3, 0, 9), at(0, 200, 0))],
    );
    let (h, x) = (ids[0], ids[1]);
    g.give(x, Token::ReinforceAft, 1);
    g.ok(HOST, engage(h, x));
    g.attack_roll_with(&[Hit, Hit, Blank]);
    assert_eq!(rules::outcome(&g.s).unwrap().reinforced, 1);
    // Atakujący w obu połowach (na linii boku obrońcy): żaden żeton nie działa.
    assert_eq!(case(at(150, 200, 270), 1, 1, &[Hit, Hit, Crit]), (2, 1, 0));
}

#[test]
fn xwa_strain_removed_at_defense_roll() {
    // STN-1, STN-2 (StrainRule.cs:24-53); XWA (docs/rules-notes.md p. 10): -1 kość obrony,
    // strain schodzi po zastosowaniu efektu, przy ujawnieniu rzutu obrony (jeden żeton), w
    // tym samym wpisie cofania co rzut.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(x, Token::Strain, 2);
    g.ok(HOST, engage(h, x));
    assert_eq!(rules::defense_dice(&g.s), 1);
    g.attack_step(false);
    g.attack_step(false);
    g.attack_step(false);
    assert_eq!(g.step(), AttackStep::RollDefense);
    assert_eq!(
        g.rule(GUEST, commit(RollSpec::Defense { count: 2 })),
        RuleError::WrongDiceCount { expected: 1 }
    );
    assert_eq!(g.tok(x, Token::Strain), 2);
    let ev = g.attack_step(false);
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::TokenRemoved {
            token: Token::Strain,
            count: 1,
            ..
        }
    )));
    assert_eq!(g.tok(x, Token::Strain), 1);
    assert_eq!(g.step(), AttackStep::AttackerModifiesDefense);
    // `Undo` rzutu obrony: strain wraca, krok wraca do rzutu.
    assert!(g.undo(GUEST));
    assert_eq!(g.tok(x, Token::Strain), 2);
    assert_eq!(g.step(), AttackStep::RollDefense);
    assert_eq!(g.attack().defense_roll, None);
}

#[test]
fn xwa_deplete_removed_at_attack_roll() {
    // DEP-1, DEP-2 (DepleteRule.cs:22-36); XWA: -1 kość ataku, deplete schodzi przy
    // ujawnieniu rzutu ataku.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Deplete, 1);
    g.ok(HOST, engage(h, x));
    assert_eq!(rules::attack_dice(&g.s), 2);
    let ev = g.attack_step(false);
    assert!(matches!(ev[0], Event::DiceRolled { ref faces, .. } if faces.len() == 2));
    assert_eq!(g.tok(h, Token::Deplete), 0);
    assert!(g.undo(HOST));
    assert_eq!(g.tok(h, Token::Deplete), 1);
    assert_eq!(g.step(), AttackStep::RollAttack);
}

#[test]
fn xwa_cloak_adds_two_defense_dice() {
    // RR CLOAK ("Its agility value is increased by 2"): +2 kości obrony; statek z peleryną nie
    // atakuje, ale może być celem.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(x, Token::Cloak, 1);
    let ev = g.ok(HOST, engage(h, x));
    let Event::Engaged { dice: Some(d), .. } = &ev[0] else {
        panic!("{ev:?}");
    };
    assert_eq!(d.defense, 4);
    assert!(d.notes.contains(&rules::DiceNote::Cloak));
    assert_eq!(rules::defense_dice(&g.s), 4);
}

#[test]
fn xwa_tractored_minus_one_defense_die() {
    // RR TRACTOR ("While a tractored ship defends, it rolls one fewer defense die"; progi
    // 1/2/3 wg bazy, jak jonizacja): mały statek z 1 żetonem -1 kość; średni z 1 żetonem nie.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(x, Token::Tractor, 1);
    g.ok(GUEST, tractor_choice(0));
    let ev = g.ok(HOST, engage(h, x));
    let Event::Engaged { dice: Some(d), .. } = &ev[0] else {
        panic!("{ev:?}");
    };
    assert_eq!(d.defense, 1);
    assert!(d.notes.contains(&rules::DiceNote::Tractor));
    let mut medium = pilot(4, 3, 2, 9);
    medium.size = BaseSize::Medium;
    let (mut g, ids) = battle(
        &[(pilot(5, 3, 2, 9), at(0, 0, 0))],
        &[(medium, at(0, 200, 180))],
    );
    g.give(ids[1], Token::Tractor, 1);
    g.ok(HOST, engage(ids[0], ids[1]));
    assert_eq!(rules::defense_dice(&g.s), 2);
    g.give(ids[1], Token::Tractor, 1);
    g.ok(GUEST, tractor_choice(0));
    assert_eq!(rules::defense_dice(&g.s), 1);
}

#[test]
fn fc_zero_dice_skips_roll() {
    // R2: przy 0 kości krok rzutu pomija silnik (z `Engage` od razu okno obrońcy, z okna
    // atakującego od razu okno atakującego przy kościach obrony); okna modyfikacji zostają.
    // Deplete schodzi także przy rzucie pominiętym.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 1, 0, 9), pilot(4, 3, 0, 9));
    g.give(h, Token::Deplete, 1);
    g.ok(HOST, engage(h, x));
    let a = g.attack();
    assert_eq!(
        (a.step, a.attack_roll),
        (AttackStep::DefenderModifiesAttack, None)
    );
    assert_eq!(g.tok(h, Token::Deplete), 0);
    g.ok(GUEST, Action::EndDiceStep);
    let ev = g.ok(HOST, Action::EndDiceStep);
    assert_eq!(
        ev,
        vec![Event::DiceStepEnded {
            ship: h,
            from: AttackStep::AttackerModifiesAttack,
            to: AttackStep::AttackerModifiesDefense
        }]
    );
    assert_eq!(g.attack().defense_roll, None);
    g.ok(HOST, Action::EndDiceStep);
    let r = rules::outcome(&g.s).unwrap();
    assert_eq!((r.hits, r.crits), (0, 0));
    g.resolve_attack(false);
    assert_eq!(g.s.attack, None);
    // Liczba kości spadła do 0 po deklaracji: rzut zerem kości = `EndDiceStep` rzucającego.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 1, 2, 9), pilot(4, 3, 2, 9));
    g.ok(HOST, engage(h, x));
    assert_eq!(g.step(), AttackStep::RollAttack);
    g.give(h, Token::Deplete, 1);
    assert_eq!(rules::attack_dice(&g.s), 0);
    g.ok(HOST, Action::EndDiceStep);
    assert_eq!(g.step(), AttackStep::DefenderModifiesAttack);
    assert_eq!(g.tok(h, Token::Deplete), 0);
}

#[test]
fn user_damage_must_match_outcome() {
    // R5: "Apply damage" obrońcy musi mieć liczby z porównania; obrażenia stosuje ujawnienie.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.ok(HOST, engage(h, x));
    g.attack_roll_with(&[Hit, Hit, Crit]);
    g.defense_roll_with(&[Blank, Focus]);
    g.neutralize();
    let damage = |hits, crits| {
        commit(RollSpec::Damage {
            ship: x,
            hits,
            crits,
        })
    };
    let mismatch = RuleError::DamageMismatch { hits: 2, crits: 1 };
    assert_eq!(g.rule(GUEST, damage(1, 1)), mismatch);
    assert_eq!(g.rule(GUEST, damage(3, 0)), mismatch);
    assert_eq!(g.rule(GUEST, damage(0, 0)), mismatch);
    assert_eq!(g.cnt(x, Counter::Hull), 9);
    g.fair_roll(
        GUEST,
        RollSpec::Damage {
            ship: x,
            hits: 2,
            crits: 1,
        },
    );
    assert_eq!(g.cnt(x, Counter::Hull), 6);
    assert_eq!(g.s.ship(x).unwrap().damage.len(), 3);
    assert_eq!(g.s.attack, None);
}

#[test]
fn user_miss_closes_attack_with_zero_damage() {
    // R5, U6: pudło zamyka ten sam przycisk ("Done" obrońcy = `Damage` 0/0), bez zmian na
    // statku; poza atakiem 0/0 dalej jest błędem opisu.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.ok(HOST, engage(h, x));
    g.attack_roll_with(&[Hit, Focus, Blank]);
    g.defense_roll_with(&[Evade, Blank]);
    g.neutralize();
    let ship = g.s.ship(x).unwrap().clone();
    let ev = g.fair_roll(
        GUEST,
        RollSpec::Damage {
            ship: x,
            hits: 0,
            crits: 0,
        },
    );
    assert!(matches!(
        ev[0],
        Event::DamageSuffered {
            hits: 0,
            crits: 0,
            shields_lost: 0,
            ref cards,
            ..
        } if cards.is_empty()
    ));
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::AttackFinished {
            result: AttackResult {
                hits: 0,
                crits: 0,
                evades: 1,
                ..
            },
            ..
        }
    )));
    assert_eq!(g.s.ship(x).unwrap(), &ship);
    assert_eq!(g.s.attack, None);
    assert_eq!(
        g.err(
            GUEST,
            commit(RollSpec::Damage {
                ship: x,
                hits: 0,
                crits: 0
            })
        ),
        ActionError::InvalidRollSpec
    );
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_destruction_simultaneous_fire() {
    // FlyCasual: GenericShipCombat.cs:702-718, 732-743, CombatSubPhase.cs:114-127 (DES-2,
    // PH-14); RR SIMULTANEOUS FIRE (R10): A5 niszczy B5, B5 nadal atakuje, oba kroki
    // inicjatywy 5 się kończą i dopiero wtedy B5 schodzi; C3 zniszczony w kroku 5 schodzi po
    // kroku 5 bez strzału. Zastępuje `user_destroyed_ship_removed_immediately_until_12b`.
    let (mut g, ids) = battle(
        &[
            (pilot(5, 3, 2, 3), at(0, 0, 0)),
            (pilot(1, 3, 2, 3), at(-300, 0, 0)),
        ],
        &[
            (pilot(5, 3, 2, 1), at(0, 200, 180)),
            (pilot(3, 3, 2, 3), at(150, 200, 180)),
        ],
    );
    let (a5, h1, b5, c3) = (ids[0], ids[1], ids[2], ids[3]);
    g.ok(HOST, engage(a5, b5));
    g.attack_roll_with(&[Hit, Blank, Blank]);
    g.defense_roll_with(&[Blank, Blank]);
    g.neutralize();
    g.attack_step(false);
    // B5 zniszczony (kadłub 0), ale stoi: jego krok inicjatywy trwa.
    assert_eq!(g.cnt(b5, Counter::Hull), 0);
    assert!(rules::destroyed(g.s.ship(b5).unwrap()));
    assert_eq!(g.current(), vec![b5]);
    // C3 zniszczony w kroku 5 (np. skutek karty, ręcznie): też stoi do końca kroku.
    g.set(c3, Counter::Hull, 0);
    assert!(g.s.ship(c3).is_some());
    // B5 atakuje A5 (zniszczony, jeszcze stojący statek może atakować i być celem).
    g.ok(GUEST, engage(b5, a5));
    g.resolve_attack(true);
    // Ostatni atak kroku 5 zakończony: B5 i C3 schodzą w tym samym wpisie (ujawnienie
    // obrażeń A5, rzucał host).
    assert!(g.s.ship(b5).is_none() && g.s.ship(c3).is_none());
    assert!(g.s.ship(a5).is_some());
    let last = last_ops(&g, HOST);
    let removed: Vec<ObjectId> = last
        .iter()
        .filter_map(|o| match o {
            UndoOp::ShipRemoved { ship, .. } => Some(*ship),
            _ => None,
        })
        .collect();
    assert_eq!(removed, vec![b5, c3]);
    // Kolejka: krok 3 bez C3, potem host 1.
    assert_eq!(g.current(), vec![h1]);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    // `Undo` rzutu obrażeń: oba statki wracają, atak wraca do okna obrońcy.
    assert!(g.undo(HOST));
    assert!(g.s.ship(b5).is_some() && g.s.ship(c3).is_some());
    assert_eq!(g.step(), AttackStep::DefenderAfterNeutralize);
}

#[test]
fn xwa_destroyed_defender_remains_known_to_attack_end_and_defended() {
    let mut attacker = pilot(5, 3, 2, 3);
    attacker.program = ron::from_str(
        r#"(abilities:[(label:"After attack", when:Event(AttackEnd,This),
            cond:All([Destroyed(EvOther),Destroyed(Defender)]), steps:[Gain(This,Focus,N(1))])])"#,
    )
    .unwrap();
    let mut observer = pilot(2, 3, 2, 3);
    observer.program = ron::from_str(
        r#"(abilities:[
            (label:"Sloane", when:Event(Defended,Friendly((other:true,range:Some((0,3))))),
                mode:Must,cond:Destroyed(Ev),steps:[Gain(EvOther,Stress,N(2))]),
            (label:"After defense", when:Event(Defended,Friendly((other:true,range:Some((0,1))))),
                cond:Destroyed(Ev),steps:[Gain(This,Evade,N(1))]),
        ])"#,
    )
    .unwrap();
    let (mut g, ids) = battle(
        &[(attacker, at(0, 0, 0))],
        &[
            (pilot(4, 3, 2, 1), at(0, 200, 180)),
            (observer, at(80, 200, 180)),
        ],
    );
    let (a, d, o) = (ids[0], ids[1], ids[2]);
    g.ok(HOST, engage(a, d));
    g.attack_roll_with(&[Hit, Blank, Blank]);
    g.defense_roll_with(&[Blank, Blank]);
    g.neutralize();
    let before = g.s.clone();
    g.attack_step(false);
    assert!(g.s.ship(d).is_none());
    assert_eq!(g.tok(a, Token::Stress), 2);
    let use_card = |ship, ability| Action::UseCardAbility {
        ship,
        card: CardSlot::Pilot,
        ability,
    };
    g.ok(HOST, use_card(a, 0));
    g.ok(GUEST, use_card(o, 1));
    assert_eq!(g.tok(a, Token::Focus), 1);
    assert_eq!(g.tok(o, Token::Evade), 1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    assert!(g.undo(GUEST));
    assert!(g.undo(HOST));
    assert!(g.undo(GUEST));
    assert_eq!(g.s.ships, before.ships);
    assert_eq!(g.s.abilities, before.abilities);
    assert_eq!(g.s.attack, before.attack);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_destruction_pass_closes_initiative_step() {
    // R10: zniszczony statek tej samej inicjatywy może też spasować; schodzi z tym pasem.
    let (mut g, ids) = battle(
        &[(pilot(5, 3, 2, 3), at(0, 0, 0))],
        &[(pilot(5, 3, 2, 1), at(0, 200, 180))],
    );
    let (a5, b5) = (ids[0], ids[1]);
    g.ok(HOST, engage(a5, b5));
    g.attack_roll_with(&[Crit, Blank, Blank]);
    g.defense_roll_with(&[Blank, Blank]);
    g.neutralize();
    g.attack_step(false);
    assert!(g.s.ship(b5).is_some());
    let ev = g.ok(GUEST, Action::Pass { ship: b5 });
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::ShipDestroyed { ship, .. } if *ship == b5))
    );
    assert!(g.s.ship(b5).is_none());
    assert!(g.undo(GUEST));
    assert!(g.s.ship(b5).is_some());
}

#[test]
fn fc_destroyed_outside_engagement_removed_at_once() {
    // FlyCasual: GenericShipCombat.cs:711 (DES-3): poza walką zniszczony statek schodzi od
    // razu; w walce, zanim ktokolwiek zaatakował albo spasował, też od razu.
    let (mut g, ids) = battle(
        &[(pilot(5, 3, 2, 3), at(0, 0, 0))],
        &[
            (pilot(4, 3, 2, 3), at(0, 200, 180)),
            (pilot(2, 3, 2, 3), at(200, 200, 180)),
        ],
    );
    let (h, x, y) = (ids[0], ids[1], ids[2]);
    g.set(y, Counter::Hull, 0);
    assert!(g.s.ship(y).is_none());
    // Faza końcowa i planowanie (poza walką).
    g.ok(HOST, Action::Pass { ship: h });
    g.ok(GUEST, Action::Pass { ship: x });
    g.next();
    assert_eq!(g.s.phase, Phase::End);
    g.set(x, Counter::Hull, 0);
    assert!(g.s.ship(x).is_none());
    // Eliminacja zamknęłaby partię. Do próby zniszczenia w planowaniu
    // odtwórz ostatni statek gościa, po czym zdejmij go w nowej rundzie.
    assert!(g.undo(GUEST));
    g.next();
    assert_eq!(g.s.phase, Phase::Planning);
    g.set(x, Counter::Hull, 0);
    let ev = g.fair_roll(
        HOST,
        RollSpec::Damage {
            ship: h,
            hits: 3,
            crits: 0,
        },
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::ShipDestroyed { ship, .. } if *ship == h))
    );
    assert!(g.s.ships.is_empty());
}

#[test]
fn fc_attack_engaged_reset_at_round_start() {
    // FlyCasual: EndPhaseCleanupRule.cs:25-31 (END-1): znacznik "już atakował" zerowany z
    // `engaged` na końcu rundy; w następnej rundzie ten sam statek atakuje znowu.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.ok(HOST, engage(h, x));
    g.resolve_attack(true);
    assert_eq!(
        g.rule(HOST, engage(h, x)),
        RuleError::NotYourTurn { ship: h }
    );
    g.ok(GUEST, Action::Pass { ship: x });
    g.next();
    g.next();
    assert_eq!((g.s.phase, g.s.round), (Phase::Planning, 2));
    assert!(g.s.ships.values().all(|s| !s.engaged));
    assert_eq!(g.s.attack, None);
    for s in [h, x] {
        g.dial(s, Maneuver::straight(1));
    }
    g.first_player(HOST);
    g.next();
    g.next();
    for s in [x, h] {
        g.reveal(s);
        let p = g.owner(s);
        g.ok(p, Action::Pass { ship: s });
    }
    g.next();
    assert_eq!(g.s.phase, Phase::Engagement);
    g.ok(HOST, engage(h, x));
    assert_eq!(g.attack().seq, g.s.seq);
}

#[test]
fn user_live_reopen_modifiers_before_defense_roll() {
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.ok(HOST, engage(h, x));
    g.attack_step(false);
    assert!(rules::validate_live(&g.s, HOST, &Action::Undo).is_err());
    g.ok(GUEST, Action::EndDiceStep);
    let dice = g.s.roll_results.clone();
    g.ok(HOST, Action::EndDiceStep);
    rules::validate_live(&g.s, HOST, &Action::Undo).unwrap();
    assert!(g.undo(HOST));
    assert_eq!(g.step(), AttackStep::AttackerModifiesAttack);
    assert_eq!(g.s.roll_results, dice);
    g.s.validate().unwrap();
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn user_undo_each_attack_step() {
    // R11: każdy krok ataku cofa jego gracz (wpis z `UndoOp::Attack`) do stanu sprzed kroku;
    // potem krok da się powtórzyć.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    let view = |g: &G| {
        (
            g.s.attack.clone(),
            g.s.ships.clone(),
            g.s.roll_results.clone(),
            g.s.rolls.clone(),
        )
    };
    let start = view(&g);
    g.ok(HOST, engage(h, x));
    assert!(g.undo(HOST));
    assert_eq!(view(&g), start);
    g.ok(HOST, engage(h, x));
    while g.s.attack.is_some() {
        let who = rules::step_player(&g.s).unwrap();
        let before = view(&g);
        g.attack_step(false);
        assert!(g.undo(who), "{:?}", before.0);
        assert_eq!(view(&g), before);
        g.attack_step(false);
    }
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn user_undo_refused_after_attack_moved_on() {
    // R11: wpis cofania jest nieaktualny, gdy atak poszedł dalej (`state.attack != after`):
    // rzut ataku po "Done" obrońcy, `Engage` po rzucie, obrażenia po kolejnym ataku.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.ok(HOST, engage(h, x));
    g.attack_step(false); // rzut ataku (host)
    g.attack_step(false); // okno obrońcy (gość)
    let state = g.s.attack.clone();
    let faces = g.s.roll_results.clone();
    assert!(!g.undo(HOST)); // rzut ataku: nieaktualny
    assert_eq!(g.s.attack, state);
    assert_eq!(g.s.roll_results, faces);
    assert!(!g.undo(HOST)); // `Engage`: nieaktualny
    assert_eq!(g.s.attack, state);
    assert!(g.s.ship(h).unwrap().engaged);
    // Gość cofa swoje "Done": atak wraca do jego okna.
    assert!(g.undo(GUEST));
    assert_eq!(g.step(), AttackStep::DefenderModifiesAttack);
    g.resolve_attack(false);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn attack_replay_save_and_validate() {
    // Pełny atak z obrażeniami: odtworzenie logu i zapis dają ten sam hash; kontrola migawki
    // odrzuca niespójny stan ataku.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(x, Token::Strain, 1);
    g.give(h, Token::Deplete, 1);
    g.ok(HOST, engage(h, x));
    g.attack_roll_with(&[Hit, Crit]);
    g.defense_roll_with(&[Blank]);
    let mid = g.s.clone();
    g.neutralize();
    g.attack_step(false);
    assert_eq!(g.cnt(x, Counter::Hull), 7);
    let replayed = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(state_hash(&replayed), state_hash(&g.s));
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let back = SaveFile::from_bytes(&save.to_bytes()).unwrap();
    assert_eq!(state_hash(&back.restore().unwrap()), state_hash(&g.s));
    // Migawka w połowie ataku przechodzi kontrolę; zepsuta nie.
    mid.validate().unwrap();
    let mut bad = mid.clone();
    bad.attack.as_mut().unwrap().result = Some(AttackResult::default());
    assert!(bad.validate().is_err());
    let mut bad = mid.clone();
    bad.attack.as_mut().unwrap().defender = bad.attack.as_ref().unwrap().attacker;
    assert!(bad.validate().is_err());
    let mut bad = mid;
    bad.attack.as_mut().unwrap().attack_roll = Some(999);
    assert!(bad.validate().is_err());
}

#[test]
fn attack_orphan_is_dropped() {
    // Atak bez obrońcy (statek zniknął inaczej niż przez zniszczenie: cofnięte wystawienie
    // eskadry) jest zamykany po następnej akcji, w jej wpisie cofania.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.ok(HOST, engage(h, x));
    // Wpis gościa na wierzchu to wystawienie eskadry i ustawienie pozy; cofamy pozę i eskadrę.
    while g.s.ship(x).is_some() {
        assert!(g.undo(GUEST));
    }
    assert!(g.s.attack.is_some());
    g.ok(
        HOST,
        Action::AddToken {
            ship: h,
            token: Token::Focus,
        },
    );
    assert_eq!(g.s.attack, None);
    assert!(matches!(
        last_ops(&g, HOST).last(),
        Some(UndoOp::Attack { after: None, .. })
    ));
}

// --- Krok 12b.3: modyfikacje kości z żetonów i Mocy, przerzut z namierzenia ----------------
//
// Gałęzie MOD-1..MOD-5, FRC-3, DMR-1 (docs/flycasual-port.md 16.2) z poprawkami XWA
// (docs/rules-notes.md p. 9) i decyzją użytkownika 12b-2 (wybór kości przez silnik).

impl G {
    /// Rzut ataku z podanymi ściankami i "Done" obrońcy: okno atakującego przy kościach ataku.
    fn attacker_window(&mut self, faces: &[DieFace]) -> RollId {
        let roll = self.attack_roll_with(faces);
        self.attack_step(false);
        assert_eq!(self.step(), AttackStep::AttackerModifiesAttack);
        roll
    }

    fn faces(&self, roll: RollId) -> Vec<DieFace> {
        match &self.s.roll_results[&roll].outcome {
            RollOutcome::Dice { faces, .. } => faces.clone(),
            o => panic!("{o:?}"),
        }
    }

    fn modify(&mut self, who: PlayerId, source: ModSource, dice: &[u8]) -> Vec<Event> {
        let dice = dice.to_vec();
        self.ok(who, Action::ModifyDice { source, dice })
    }

    /// Modyfikacja odrzucona: powód (stan bez zmian, `check` zgodny).
    fn denied(&mut self, who: PlayerId, action: Action) -> ModDenied {
        match self.rule(who, action) {
            RuleError::CannotModify { reason } => reason,
            e => panic!("oczekiwano CannotModify, jest {e:?}"),
        }
    }

    /// Przerzut z namierzenia w trzech krokach uczciwego rzutu; zdarzenia ujawnienia.
    fn lock_reroll(&mut self, who: PlayerId, defender: ObjectId, dice: &[u8]) -> Vec<Event> {
        self.fair_roll(
            who,
            RollSpec::ModReroll {
                source: lock(defender),
                dice: dice.to_vec(),
            },
        )
    }
}

fn modify(source: ModSource, dice: &[u8]) -> Action {
    Action::ModifyDice {
        source,
        dice: dice.to_vec(),
    }
}

fn reroll(source: ModSource, dice: &[u8]) -> Action {
    commit(RollSpec::ModReroll {
        source,
        dice: dice.to_vec(),
    })
}

const FOCUS: ModSource = ModSource::Token(Token::Focus);
const CALC: ModSource = ModSource::Token(Token::Calculate);
const EVADE: ModSource = ModSource::Token(Token::Evade);
const FORCE: ModSource = ModSource::Force;

fn lock(target: ObjectId) -> ModSource {
    ModSource::Token(Token::Lock { target })
}

#[test]
fn fc_mod_focus_all_eyes() {
    // FlyCasual: FocusAction.cs:20-29 (MOD-1): skupienie zmienia wszystkie skupienia na
    // trafienia (atak) albo uniki (obrona), -1 żeton; zaznaczenie kości bez znaczenia.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Focus, 1);
    g.give(x, Token::Focus, 1);
    g.ok(HOST, engage(h, x));
    let roll = g.attacker_window(&[Focus, Hit, Focus]);
    let ev = g.modify(HOST, FOCUS, &[0]);
    assert_eq!(
        ev[0],
        Event::DiceModified {
            ship: h,
            source: FOCUS,
            roll,
            before: vec![Focus, Hit, Focus],
            after: vec![Hit, Hit, Hit],
        }
    );
    // Krok P.13.1: wydanie żetonu ma własne zdarzenie przed zdjęciem.
    assert_eq!(
        ev[1],
        Event::TokenSpent {
            ship: h,
            token: Token::Focus
        }
    );
    assert!(
        matches!(ev[2], Event::TokenRemoved { ship, token: Token::Focus, count: 0 } if ship == h)
    );
    assert_eq!(g.faces(roll), [Hit, Hit, Hit]);
    assert_eq!(g.tok(h, Token::Focus), 0);
    assert_eq!(g.attack().mods, 1);
    // Obrona: skupienia na uniki.
    g.attack_step(false);
    g.attack_step(false);
    let droll = g.attack().defense_roll.unwrap();
    g.set_faces(droll, &[Focus, Focus]);
    g.attack_step(false);
    assert_eq!(g.step(), AttackStep::DefenderModifiesDefense);
    g.modify(GUEST, FOCUS, &[]);
    assert_eq!(g.faces(droll), [Evade, Evade]);
    assert_eq!(g.tok(x, Token::Focus), 0);
    assert_eq!(rules::outcome(&g.s).unwrap().hits, 1);
}

#[test]
fn fc_mod_calculate_one_eye() {
    // FlyCasual: CalculateAction.cs:17-23, 63-66 (MOD-3): jedno skupienie na trafienie, -1
    // żeton, wiele razy; zaznaczona kość wybiera, które skupienie. XWA: bez skupienia żeton
    // nie jest wydawany.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Calculate, 3);
    g.ok(HOST, engage(h, x));
    let roll = g.attacker_window(&[Focus, Focus, Blank]);
    assert_eq!(g.denied(HOST, modify(CALC, &[])), ModDenied::SelectOneDie);
    assert_eq!(
        g.denied(HOST, modify(CALC, &[2, 1])),
        ModDenied::SelectOneDie
    );
    g.modify(HOST, CALC, &[1]);
    assert_eq!(g.faces(roll), [Focus, Hit, Blank]);
    assert_eq!(g.tok(h, Token::Calculate), 2);
    g.modify(HOST, CALC, &[0]);
    assert_eq!(g.faces(roll), [Hit, Hit, Blank]);
    assert_eq!(g.tok(h, Token::Calculate), 1);
    assert_eq!(g.denied(HOST, modify(CALC, &[1])), ModDenied::NoMatchingDie);
    assert_eq!(g.tok(h, Token::Calculate), 1);
}

#[test]
fn fc_mod_force_one_eye() {
    // FlyCasual: ForceAction.cs:14-20, 70-74, ForceRule.cs:23-26 (MOD-5, FRC-3): każdy statek
    // z Mocą zmienia jedno skupienie za 1 Moc, w ataku i w obronie, wiele razy.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.set(h, Counter::Force, 1);
    g.set(x, Counter::Force, 2);
    g.ok(HOST, engage(h, x));
    let roll = g.attacker_window(&[Focus, Blank, Focus]);
    assert_eq!(g.denied(HOST, modify(FORCE, &[])), ModDenied::SelectOneDie);
    let ev = g.modify(HOST, FORCE, &[2]);
    assert!(ev.contains(&Event::CounterChanged {
        ship: h,
        counter: Counter::Force,
        from: 1,
        to: 0
    }));
    assert_eq!(g.faces(roll), [Focus, Blank, Hit]);
    assert_eq!(g.denied(HOST, modify(FORCE, &[])), ModDenied::NoForce);
    g.attack_step(false);
    g.attack_step(false);
    let droll = g.attack().defense_roll.unwrap();
    g.set_faces(droll, &[Blank, Focus]);
    g.attack_step(false);
    g.modify(GUEST, FORCE, &[1]);
    assert_eq!(g.faces(droll), [Blank, Evade]);
    assert_eq!(g.cnt(x, Counter::Force), 1);
    assert_eq!(
        g.denied(GUEST, modify(FORCE, &[0])),
        ModDenied::NoMatchingDie
    );
    assert_eq!(g.cnt(x, Counter::Force), 1);
}

#[test]
fn xwa_mod_evade_blank_then_focus() {
    // RR EVADE (docs/rules-notes.md p. 9), FlyCasual EvadeAction.cs:15-40 (MOD-2): unik
    // zmienia wskazaną kość (pustą albo skupienie) na unik.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(x, Token::Evade, 3);
    g.ok(HOST, engage(h, x));
    g.attack_roll_with(&[Hit, Hit, Hit]);
    g.defense_roll_with(&[Focus, Blank]);
    let droll = g.attack().defense_roll.unwrap();
    assert_eq!(g.denied(GUEST, modify(EVADE, &[])), ModDenied::SelectOneDie);
    g.modify(GUEST, EVADE, &[1]);
    assert_eq!(g.faces(droll), [Focus, Evade]);
    g.modify(GUEST, EVADE, &[0]);
    assert_eq!(g.faces(droll), [Evade, Evade]);
    assert_eq!(g.tok(x, Token::Evade), 1);
    assert_eq!(
        g.denied(GUEST, modify(EVADE, &[0])),
        ModDenied::NoMatchingDie
    );
    assert_eq!(rules::outcome(&g.s).unwrap().hits, 1);
}

#[test]
fn xwa_mod_evade_chosen_die() {
    // RR EVADE: gracz wybiera kość (zaznaczenie przed kliknięciem żetonu): skupienie zamiast
    // pustej; zaznaczona kość, która już jest unikiem, nie pasuje.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(x, Token::Evade, 2);
    g.ok(HOST, engage(h, x));
    g.attack_roll_with(&[Hit, Hit, Hit]);
    g.defense_roll_with(&[Focus, Blank]);
    let droll = g.attack().defense_roll.unwrap();
    g.modify(GUEST, EVADE, &[0]);
    assert_eq!(g.faces(droll), [Evade, Blank]);
    assert_eq!(
        g.denied(GUEST, modify(EVADE, &[0])),
        ModDenied::NoMatchingDie
    );
    assert_eq!(g.tok(x, Token::Evade), 1);
}

#[test]
fn xwa_mod_lock_rerolls_blanks_too() {
    // RR LOCK (docs/rules-notes.md p. 9; FlyCasual TargetLockAction.cs:40-81, MOD-4 bez
    // warunku "kości niepuste"): namierzenie na obrońcę przerzuca dowolne kości ataku, także
    // puste i trafienia; koszt przy commicie. Silnik nie dobiera kości za gracza.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.ok(
        HOST,
        Action::AddToken {
            ship: h,
            token: Token::Lock { target: x },
        },
    );
    g.ok(HOST, engage(h, x));
    let roll = g.attacker_window(&[Blank, Focus, Hit]);
    assert_eq!(
        rules::reroll_dice(&g.s, HOST, lock(x), &[]),
        Err(ModDenied::NoDice)
    );
    g.give(h, Token::Focus, 1);
    assert_eq!(rules::reroll_dice(&g.s, HOST, lock(x), &[1]), Ok(vec![1]));
    assert_eq!(
        rules::reroll_dice(&g.s, HOST, lock(x), &[2, 0]),
        Ok(vec![0, 2])
    );
    // Puste i trafienie przerzucone; skupienie zostaje.
    let ev = g.lock_reroll(HOST, x, &[0, 2]);
    let Event::DiceRerolled {
        of, dice, faces, ..
    } = &ev[0]
    else {
        panic!("{ev:?}");
    };
    assert_eq!((*of, dice.as_slice()), (roll, &[0u8, 2][..]));
    let now = g.faces(roll);
    assert_eq!((now[0], now[1], now[2]), (faces[0], Focus, faces[1]));
    assert_eq!(g.tok(h, Token::Lock { target: x }), 0);
    assert_eq!(g.attack().rerolled, [0b101, 0]);
    assert_eq!(g.denied(HOST, reroll(lock(x), &[1])), ModDenied::NoToken);
}

#[test]
fn fc_mod_each_die_rerolled_once() {
    // FlyCasual: DiceRoll.cs:541-545 (RR DICE MODIFICATION): każda kość przerzucana najwyżej
    // raz w ataku.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Lock { target: x }, 2);
    g.ok(HOST, engage(h, x));
    g.attacker_window(&[Blank, Blank, Hit]);
    g.lock_reroll(HOST, x, &[0]);
    assert_eq!(
        g.denied(HOST, reroll(lock(x), &[0, 1])),
        ModDenied::AlreadyRerolled
    );
    assert_eq!(
        rules::reroll_dice(&g.s, HOST, lock(x), &[0]),
        Err(ModDenied::AlreadyRerolled)
    );
    let roll = g.attack().attack_roll.unwrap();
    let mut faces = g.faces(roll);
    faces[0] = Blank;
    g.set_faces(roll, &faces);
    assert_eq!(rules::reroll_dice(&g.s, HOST, lock(x), &[1]), Ok(vec![1]));
    g.lock_reroll(HOST, x, &[1]);
    assert_eq!(g.attack().rerolled, [0b011, 0]);
}

#[test]
fn xwa_partial_stop_at_nantex_pegs_is_range_zero_for_awing() {
    use crate::geometry::{Blocker, MoveKind, resolve_move};
    let small = BaseSize::Small;
    let nantex = Pose::new(-280_956, -27_520, 340_081);
    let result = resolve_move(
        Pose::new(-295_938, 64_709, 180_000),
        Maneuver::straight(2),
        small,
        &[Blocker::ship(4, nantex, small)],
    )
    .unwrap();
    assert_eq!(result.kind, MoveKind::Partial { part: 394 });
    let mut awing = pilot(5, 2, 3, 2);
    awing.attacks[0].arc = "Single Turret Arc".into();
    for (gap, range, dice) in [(0, 0, 2), (100, 1, 3)] {
        let mut pose = result.pose;
        pose.y += gap;
        let (mut g, ids) = battle(&[(awing.clone(), pose)], &[(pilot(4, 3, 3, 4), nantex)]);
        g.ok(HOST, engage(ids[0], ids[1]));
        assert_eq!(g.attack().range, range);
        assert_eq!(rules::attack_dice(&g.s), dice);
    }
}

#[test]
fn xwa_range_zero_primary_attacker_cannot_modify() {
    // DMR-1 (XWA, docs/rules-notes.md p. 8 i 9; FlyCasual DiceModificationRule.cs:8-24): atak
    // bronią główną z zasięgu 0 - atakujący nie modyfikuje kości ataku (ani przerzutem);
    // obrońca swoje kości obrony modyfikuje normalnie.
    let (mut g, ids) = battle(
        &[(pilot(5, 3, 2, 9), at(0, 0, 0))],
        &[(pilot(4, 3, 2, 9), at(0, 40, 180))],
    );
    let (h, x) = (ids[0], ids[1]);
    g.give(h, Token::Focus, 1);
    g.give(h, Token::Lock { target: x }, 1);
    g.give(x, Token::Focus, 1);
    g.ok(HOST, engage(h, x));
    assert_eq!(g.attack().range, 0);
    g.attacker_window(&[Focus, Blank, Hit]);
    assert_eq!(g.denied(HOST, modify(FOCUS, &[])), ModDenied::RangeZero);
    assert_eq!(g.denied(HOST, reroll(lock(x), &[1])), ModDenied::RangeZero);
    g.attack_step(false);
    g.attack_step(false);
    let droll = g.attack().defense_roll.unwrap();
    g.set_faces(droll, &[Focus, Blank]);
    g.attack_step(false);
    g.modify(GUEST, FOCUS, &[]);
    assert_eq!(g.faces(droll), [Evade, Blank]);
}

#[test]
fn mod_denied_wrong_step() {
    // Żeton działa tylko na własne kości w oknie gracza: obrońca w swoim oknie kości ataku,
    // unik przy kościach ataku, skupienie atakującego przy kościach obrony, poza oknem.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    for (s, t) in [(h, Token::Focus), (h, Token::Evade), (x, Token::Focus)] {
        g.give(s, t, 1);
    }
    assert_eq!(g.rule(HOST, modify(FOCUS, &[])), RuleError::NoAttack);
    g.ok(HOST, engage(h, x));
    assert_eq!(g.denied(HOST, modify(FOCUS, &[])), ModDenied::WrongStep);
    g.attack_roll_with(&[Focus, Focus, Focus]);
    assert_eq!(g.step(), AttackStep::DefenderModifiesAttack);
    assert_eq!(g.denied(GUEST, modify(FOCUS, &[])), ModDenied::WrongStep);
    assert_eq!(g.rule(HOST, modify(FOCUS, &[])), RuleError::NotYourDiceStep);
    g.attack_step(false);
    assert_eq!(g.denied(HOST, modify(EVADE, &[])), ModDenied::WrongStep);
    g.attack_step(false);
    g.attack_step(false);
    assert_eq!(g.step(), AttackStep::AttackerModifiesDefense);
    assert_eq!(g.denied(HOST, modify(FOCUS, &[])), ModDenied::WrongStep);
    assert_eq!(
        rules::can_modify(&g.s, GUEST, FOCUS, &[]),
        Err(ModDenied::WrongStep)
    );
}

#[test]
fn mod_denied_no_token() {
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    // Namierzenie na inny statek nie liczy się (namierzenie musi wskazywać obrońcę).
    g.ok(
        HOST,
        Action::AddToken {
            ship: h,
            token: Token::Lock { target: x },
        },
    );
    g.ok(HOST, engage(h, x));
    g.attacker_window(&[Focus, Blank, Hit]);
    assert_eq!(g.denied(HOST, modify(FOCUS, &[])), ModDenied::NoToken);
    assert_eq!(g.denied(HOST, modify(CALC, &[])), ModDenied::NoToken);
    assert_eq!(g.denied(HOST, reroll(lock(h), &[1])), ModDenied::NoToken);
    assert_eq!(rules::can_modify(&g.s, HOST, lock(x), &[1]), Ok(()));
}

#[test]
fn mod_denied_no_force() {
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.ok(HOST, engage(h, x));
    g.attacker_window(&[Focus, Blank, Hit]);
    assert_eq!(g.denied(HOST, modify(FORCE, &[])), ModDenied::NoForce);
}

#[test]
fn mod_denied_no_matching_die() {
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Focus, 1);
    g.ok(HOST, engage(h, x));
    g.attacker_window(&[Hit, Blank, Crit]);
    assert_eq!(g.denied(HOST, modify(FOCUS, &[])), ModDenied::NoMatchingDie);
    assert_eq!(g.tok(h, Token::Focus), 1);
}

#[test]
fn mod_denied_already_rerolled() {
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Lock { target: x }, 2);
    g.ok(HOST, engage(h, x));
    g.attacker_window(&[Blank, Blank, Blank]);
    g.lock_reroll(HOST, x, &[0, 1, 2]);
    assert_eq!(
        g.denied(HOST, reroll(lock(x), &[2])),
        ModDenied::AlreadyRerolled
    );
    assert_eq!(g.tok(h, Token::Lock { target: x }), 1);
}

#[test]
fn mod_denied_no_dice() {
    // Pusta lista przerzutu.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Lock { target: x }, 1);
    g.set(h, Counter::Force, 1);
    g.ok(HOST, engage(h, x));
    g.attacker_window(&[Hit, Focus, Crit]);
    assert_eq!(g.denied(HOST, reroll(lock(x), &[])), ModDenied::NoDice);
    assert_eq!(
        rules::reroll_dice(&g.s, HOST, lock(x), &[]),
        Err(ModDenied::NoDice)
    );
}

#[test]
fn mod_denied_not_a_modifier() {
    // Żetony bez modyfikacji kości; namierzenie tylko przerzutem, inne źródła tylko zmianą.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Stress, 1);
    g.give(h, Token::Focus, 1);
    g.give(h, Token::Lock { target: x }, 1);
    g.ok(HOST, engage(h, x));
    g.attacker_window(&[Focus, Blank, Hit]);
    let stress = ModSource::Token(Token::Stress);
    assert_eq!(g.denied(HOST, modify(stress, &[])), ModDenied::NotAModifier);
    assert_eq!(
        g.denied(HOST, modify(lock(x), &[1])),
        ModDenied::NotAModifier
    );
    assert_eq!(g.denied(HOST, reroll(FOCUS, &[1])), ModDenied::NotAModifier);
}

#[test]
fn mod_bad_reroll_indices_are_formal_errors() {
    // Indeksy spoza rzutu albo nierosnące: błąd formalny opisu rzutu.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Lock { target: x }, 1);
    g.ok(HOST, engage(h, x));
    g.attacker_window(&[Blank, Blank, Blank]);
    for dice in [&[3u8][..], &[1, 0], &[1, 1]] {
        assert_eq!(
            g.err(HOST, reroll(lock(x), dice)),
            ActionError::InvalidRollSpec
        );
    }
}

#[test]
fn xwa_mod_not_blocked_by_ion() {
    // Zjonizowanie nie blokuje modyfikacji (to nie jest akcja).
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Focus, 1);
    g.give(h, Token::Ion, 2);
    assert!(rules::ionized(g.s.ship(h).unwrap()));
    g.ok(HOST, engage(h, x));
    let roll = g.attacker_window(&[Focus, Blank, Hit]);
    g.modify(HOST, FOCUS, &[]);
    assert_eq!(g.faces(roll), [Hit, Blank, Hit]);
}

#[test]
fn mod_undo_restores_faces_tokens_and_rerolls() {
    // Cofnięcie modyfikacji przywraca ścianki, żeton albo Moc i stan ataku; cofnięcie
    // przerzutu (po ujawnieniu) przywraca ścianki, namierzenie i maskę przerzutów. Wpis rzutu
    // ataku po modyfikacji jest nieaktualny (R11).
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Focus, 1);
    g.give(h, Token::Lock { target: x }, 1);
    g.set(h, Counter::Force, 1);
    g.ok(HOST, engage(h, x));
    let roll = g.attacker_window(&[Focus, Blank, Focus]);
    let view = |g: &G| {
        (
            g.s.attack.clone(),
            g.s.ships.clone(),
            g.s.roll_results.clone(),
        )
    };
    let start = view(&g);
    g.modify(HOST, FORCE, &[0]);
    let after_force = view(&g);
    g.lock_reroll(HOST, x, &[1]);
    let after_reroll = view(&g);
    g.modify(HOST, FOCUS, &[]);
    assert!(g.faces(roll).iter().all(|f| *f != Focus));
    assert!(g.undo(HOST));
    assert_eq!(view(&g), after_reroll);
    assert!(g.undo(HOST));
    assert_eq!(view(&g), after_force);
    assert_eq!(g.tok(h, Token::Lock { target: x }), 1);
    assert_eq!(g.attack().rerolled, [0, 0]);
    assert!(g.undo(HOST));
    assert_eq!(view(&g), start);
    assert_eq!(g.cnt(h, Counter::Force), 1);
    // Ścianki zmienione później (ręcznie) mają ostatnie słowo: wpis modyfikacji nieaktualny.
    g.modify(HOST, FOCUS, &[]);
    g.ok(
        GUEST,
        Action::SetDieFace {
            roll,
            die: 0,
            face: Blank,
        },
    );
    assert!(!g.undo(HOST));
    assert_eq!(g.faces(roll)[0], Blank);
    assert_eq!(g.tok(h, Token::Focus), 0);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn mod_pending_reroll_holds_the_window() {
    // Przerzut w toku: "Done" i kolejna modyfikacja czekają na ujawnienie (cel przerzutu to
    // rzut bieżącego okna); przed wkładem przeciwnika przerzut da się cofnąć razem z kosztem.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Focus, 1);
    g.give(h, Token::Lock { target: x }, 1);
    g.ok(HOST, engage(h, x));
    let roll = g.attacker_window(&[Focus, Blank, Hit]);
    let before = (g.s.attack.clone(), g.s.ships.clone());
    let id = g.s.next_roll;
    let a = g.sec[0].commit_roll(
        RollSpec::ModReroll {
            source: lock(x),
            dice: vec![1],
        },
        secret(77),
    );
    g.ok(HOST, a);
    assert_eq!(g.tok(h, Token::Lock { target: x }), 0);
    assert_eq!(
        g.err(HOST, Action::EndDiceStep),
        ActionError::RollPending(id)
    );
    assert_eq!(
        g.err(HOST, modify(FOCUS, &[])),
        ActionError::RollPending(id)
    );
    assert!(g.undo(HOST));
    assert_eq!((g.s.attack.clone(), g.s.ships.clone()), before);
    assert!(g.s.rolls.is_empty());
    // Pełny przerzut, potem okno działa dalej.
    g.lock_reroll(HOST, x, &[1]);
    g.modify(HOST, FOCUS, &[]);
    assert_eq!(g.faces(roll)[0], Hit);
    g.ok(HOST, Action::EndDiceStep);
    assert_eq!(g.step(), AttackStep::RollDefense);
}

#[test]
fn mod_full_attack_replay_and_save() {
    // Pełny atak z modyfikacjami obu stron: odtworzenie logu, zapis i wpis po wpisie dają ten
    // sam hash; wynik porównania liczony z kości po modyfikacjach.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Focus, 1);
    g.give(h, Token::Lock { target: x }, 1);
    g.give(x, Token::Evade, 1);
    g.set(x, Counter::Force, 1);
    g.ok(HOST, engage(h, x));
    let roll = g.attacker_window(&[Focus, Blank, Crit]);
    g.modify(HOST, FOCUS, &[]);
    let dice = rules::reroll_dice(&g.s, HOST, lock(x), &[1]).unwrap();
    assert_eq!(dice, vec![1]);
    g.lock_reroll(HOST, x, &dice);
    g.set_faces(roll, &[Hit, Hit, Crit]);
    g.ok(HOST, Action::EndDiceStep);
    g.attack_step(false); // rzut obrony
    let droll = g.attack().defense_roll.unwrap();
    g.set_faces(droll, &[Focus, Blank]);
    g.attack_step(false); // okno atakującego
    g.modify(GUEST, EVADE, &[1]);
    g.modify(GUEST, FORCE, &[0]);
    assert_eq!(g.faces(droll), [Evade, Evade]);
    let r = rules::outcome(&g.s).unwrap();
    assert_eq!((r.hits, r.crits), (0, 1));
    g.neutralize();
    g.attack_step(false); // "Apply damage"
    assert_eq!(g.s.attack, None);
    assert_eq!(g.cnt(x, Counter::Hull), 8);
    let replayed = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(state_hash(&replayed), state_hash(&g.s));
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let back = SaveFile::from_bytes(&save.to_bytes()).unwrap();
    assert_eq!(state_hash(&back.restore().unwrap()), state_hash(&g.s));
    let mut guest = GameState::new(GAME);
    for e in &g.log {
        apply_entry(&mut guest, e).unwrap();
    }
    assert_eq!(state_hash(&guest), state_hash(&g.s));
}

// --- Poprawki po recenzji 12b.1-12b.3: rzut w toku po wkładzie przeciwnika ----------------
//
// Zasada: po wkładzie przeciwnika rzucający zna wynik, więc ani on, ani przeciwnik (host jako
// sekwencer widzi ujawnienie gościa wcześniej) nie może cofnąć ani unieważnić rzutu, ani
// zmienić jego celu. Rzut kości ataku i obrony zmienia przy commicie atak (`UndoOp::Attack`).

impl G {
    /// Commit i wkład przeciwnika bez ujawnienia; id rzutu i sekret do `RollReveal`.
    fn commit_contributed(&mut self, who: PlayerId, spec: RollSpec) -> (RollId, [u8; 32]) {
        self.n += 1;
        let seed_a = secret(5000 + self.n);
        let roll = self.s.next_roll;
        let a = self.sec[usize::from(who.index())].commit_roll(spec, seed_a);
        self.ok(who, a);
        self.ok(who.opponent(), contribute(roll, secret(6000 + self.n)));
        (roll, seed_a)
    }
}

#[test]
fn user_attack_roll_not_undone_after_contribution() {
    // Recenzja (A): atakujący po wkładzie gościa cofał rzut (wpis nieaktualny) i `Engage`
    // (wpis aktualny, bo commit nie zmieniał ataku) i mógł rzucić od nowa.
    let (mut g, a, d) = duel_at_range_2(pilot(5, 3, 2, 3), pilot(4, 3, 2, 3));
    g.ok(HOST, engage(a, d));
    let count = rules::attack_dice(&g.s);
    let (roll, seed_a) = g.commit_contributed(HOST, RollSpec::Attack { count });
    assert_eq!(g.attack().attack_roll, Some(roll));
    let held = g.s.attack.clone();
    assert!(!g.undo(HOST)); // rzut po wkładzie: nieaktualny
    assert!(!g.undo(HOST)); // `Engage` pod rzutem: nieaktualny
    assert_eq!(g.s.attack, held);
    assert!(g.s.ship(a).unwrap().engaged);
    g.ok(HOST, Action::RollReveal { roll, seed_a });
    assert_eq!(g.step(), AttackStep::DefenderModifiesAttack);
    assert_eq!(g.attack().attack_roll, Some(roll));
    assert_eq!(g.faces(roll).len(), usize::from(count));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn user_attack_roll_undone_before_contribution() {
    // Przed wkładem nic nie wiadomo: cofnięcie commitu zdejmuje rzut i zapamiętanie w ataku,
    // a potem da się cofnąć też `Engage`.
    let (mut g, a, d) = duel_at_range_2(pilot(5, 3, 2, 3), pilot(4, 3, 2, 3));
    g.ok(HOST, engage(a, d));
    let before = g.s.attack.clone();
    let count = rules::attack_dice(&g.s);
    let c = g.sec[0].commit_roll(RollSpec::Attack { count }, secret(77));
    g.ok(HOST, c);
    assert!(g.attack().attack_roll.is_some());
    assert!(g.undo(HOST));
    assert_eq!(g.s.attack, before);
    assert!(g.s.rolls.is_empty());
    assert!(g.undo(HOST));
    assert_eq!(g.s.attack, None);
}

#[test]
fn user_attacker_cannot_undo_step_under_defense_roll() {
    // Recenzja (C): atakujący (host-sekwencer widzi ujawnienie gościa wcześniej) cofał swoje
    // "Done" pod rzutem obrony w toku i unieważniał rzut obrony.
    let (mut g, a, d) = duel_at_range_2(pilot(5, 3, 2, 3), pilot(4, 3, 2, 3));
    g.ok(HOST, engage(a, d));
    g.attack_step(false); // rzut ataku
    g.attack_step(false); // okno obrońcy
    g.attack_step(false); // okno atakującego -> RollDefense
    let count = rules::defense_dice(&g.s);
    let (roll, seed_a) = g.commit_contributed(GUEST, RollSpec::Defense { count });
    assert_eq!(g.attack().defense_roll, Some(roll));
    let held = g.s.attack.clone();
    assert!(!g.undo(HOST));
    assert_eq!(g.s.attack, held);
    g.ok(GUEST, Action::RollReveal { roll, seed_a });
    assert_eq!(g.step(), AttackStep::AttackerModifiesDefense);
    assert_eq!(g.attack().defense_roll, Some(roll));
}

#[test]
fn user_old_attack_roll_does_not_bind_to_new_attack() {
    // Recenzja (B): rzut 3 kości sprzed cofnięcia `Engage` przypinał się do nowego ataku na
    // 4 kości. Teraz `Engage` pod rzutem nie da się cofnąć, a ujawnienie przesuwa atak tylko
    // dla rzutu zapamiętanego przy commicie.
    let (mut g, ids) = battle(
        &[(pilot(5, 3, 2, 3), at(0, 0, 0))],
        &[
            (pilot(4, 3, 2, 3), at(0, 200, 180)),
            (pilot(4, 3, 2, 3), at(60, 80, 180)),
        ],
    );
    let (a, d1, d2) = (ids[0], ids[1], ids[2]);
    g.ok(HOST, engage(a, d1));
    let count = rules::attack_dice(&g.s);
    let (roll, seed_a) = g.commit_contributed(HOST, RollSpec::Attack { count });
    g.undo(HOST);
    g.undo(HOST);
    assert_eq!(g.rule(HOST, engage(a, d2)), RuleError::AttackInProgress);
    assert_eq!(g.attack().defender, d1);
    // Atak zastąpiony innym (stan ustawiony wprost): stary rzut się do niego nie przypina.
    let mut other = g.attack();
    other.defender = d2;
    other.attack_roll = None;
    other.rolled_dice[0] = 0;
    g.s.attack = Some(other.clone());
    g.ok(HOST, Action::RollReveal { roll, seed_a });
    assert_eq!(g.s.attack, Some(other));
}

#[test]
fn user_zero_dice_skip_refused_under_pending_roll() {
    // Liczba kości spadła do 0 po commicie (deplete): "rzut zerem kości" (`EndDiceStep`) nie
    // unieważnia rzutu w toku.
    let (mut g, a, d) = duel_at_range_2(pilot(5, 1, 2, 3), pilot(4, 3, 2, 3));
    g.ok(HOST, engage(a, d));
    let (roll, seed_a) = g.commit_contributed(HOST, RollSpec::Attack { count: 1 });
    g.give(a, Token::Deplete, 1);
    assert_eq!(rules::attack_dice(&g.s), 0);
    assert_eq!(
        g.err(HOST, Action::EndDiceStep),
        ActionError::RollPending(roll)
    );
    g.ok(HOST, Action::RollReveal { roll, seed_a });
    assert_eq!(g.attack().attack_roll, Some(roll));
}

#[test]
fn user_manual_dice_change_counts_as_modification() {
    // Ręczne `SetDieFace` i przerzut z tacy na kościach bieżącego ataku podbijają `mods`
    // (`UndoOp::Attack` w tym samym wpisie), więc wpisy sprzed nich są nieaktualne; maska
    // `rerolled` zostaje (ręczna zmiana, widoczna w dzienniku).
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.ok(HOST, engage(h, x));
    let roll = g.attack_roll_with(&[Blank, Blank, Blank]);
    let mods = g.attack().mods;
    // Okno obrońcy: gość zmienia kość ręcznie, potem cofa.
    g.ok(
        GUEST,
        Action::SetDieFace {
            roll,
            die: 0,
            face: Hit,
        },
    );
    assert_eq!(g.attack().mods, mods + 1);
    assert!(matches!(
        last_ops(&g, GUEST)[..],
        [UndoOp::DieFace { .. }, UndoOp::Attack { .. }]
    ));
    assert!(g.undo(GUEST));
    assert_eq!(g.attack().mods, mods);
    assert_eq!(g.faces(roll)[0], Blank);
    // Gość kończy okno; host przerzuca z tacy: wpis "Done" gościa jest od commitu nieaktualny.
    g.attack_step(false);
    let rerolled = g.attack().rerolled;
    g.fair_roll(
        HOST,
        RollSpec::Reroll {
            of: roll,
            dice: vec![0, 1],
        },
    );
    assert_eq!(g.attack().mods, mods + 1);
    assert_eq!(g.attack().rerolled, rerolled);
    assert!(!g.undo(GUEST));
    assert_eq!(g.step(), AttackStep::AttackerModifiesAttack);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn mod_denied_bad_dice() {
    // Zaznaczenie spoza rzutu albo powtórzone: odrzucenie z powodem, zamiast cichego
    // pomijania; tak samo wybór kości do przerzutu z namierzenia.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Focus, 1);
    g.give(h, Token::Calculate, 1);
    g.give(h, Token::Lock { target: x }, 1);
    g.ok(HOST, engage(h, x));
    g.attacker_window(&[Focus, Blank, Focus]);
    for dice in [&[3u8][..], &[0, 0], &[200], &[2, 0, 2]] {
        assert_eq!(g.denied(HOST, modify(CALC, dice)), ModDenied::BadDice);
        assert_eq!(g.denied(HOST, modify(FOCUS, dice)), ModDenied::BadDice);
        assert_eq!(
            rules::can_modify(&g.s, HOST, CALC, dice),
            Err(ModDenied::BadDice)
        );
    }
    assert_eq!(
        rules::reroll_dice(&g.s, HOST, lock(x), &[1, 3]),
        Err(ModDenied::BadDice)
    );
    assert_eq!(
        rules::reroll_dice(&g.s, HOST, lock(x), &[1, 1]),
        Err(ModDenied::BadDice)
    );
    // Poprawne zaznaczenie dalej działa.
    g.modify(HOST, CALC, &[2]);
    assert_eq!(
        g.faces(g.attack().attack_roll.unwrap()),
        vec![Focus, Blank, Hit]
    );
}

#[test]
fn xwa_destroyed_ship_not_restored_by_repair() {
    // RR DESTROYED, SIMULTANEOUS FIRE (R10): statek zniszczony w kroku inicjatywy stoi do końca
    // kroku, ale jest zniszczony; naprawa karty (kadłub +1) go nie przywraca.
    let (mut g, ids) = battle(
        &[(pilot(5, 3, 2, 3), at(0, 0, 0))],
        &[(pilot(5, 3, 2, 1), at(0, 200, 180))],
    );
    let (a5, b5) = (ids[0], ids[1]);
    g.ok(HOST, engage(a5, b5));
    g.attack_roll_with(&[Hit, Blank, Blank]);
    g.defense_roll_with(&[Blank, Blank]);
    g.neutralize();
    g.attack_step(false);
    assert!(rules::destroyed(g.s.ship(b5).unwrap()));
    assert_eq!(g.s.ship(b5).unwrap().damage.len(), 1);
    assert_eq!(
        g.rule(GUEST, Action::RepairDamage { ship: b5, card: 0 }),
        RuleError::ShipDestroyed { ship: b5 }
    );
    // Statek schodzi z pasem kroku jak zwykle.
    g.ok(GUEST, Action::Pass { ship: b5 });
    assert!(g.s.ship(b5).is_none());
}

// Krok 12b.4: broń specjalna (koszt, wymaganie, skutek trafienia) i ograniczenia wieżyczki.
mod weapon_tests;

// Krok 12b.5: skutki krytów (tabela R8), `keep_red` (Sicko), `OnHit::NoDamage`.
mod crit_tests;

#[test]
fn lock_reroll_undo_after_reveal_survives_save_and_replay() {
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.give(h, Token::Lock { target: x }, 1);
    g.ok(HOST, engage(h, x));
    let roll = g.attacker_window(&[Blank, Hit, Blank]);
    let before = g.attack();
    g.lock_reroll(HOST, x, &[0, 2]);
    assert_eq!(g.attack().rerolled, [5, 0]);
    assert_eq!(g.tok(h, Token::Lock { target: x }), 0);
    let saved = SaveFile::new(GameState::new(GAME), g.log.clone());
    g.s = SaveFile::from_bytes(&saved.to_bytes())
        .unwrap()
        .checked_restore()
        .unwrap();
    let next = g.s.next_roll;
    assert!(rules::validate_live(&g.s, HOST, &Action::Undo).is_err());
    assert!(g.undo(HOST));
    assert_eq!(g.s.next_roll, next);
    assert_eq!(g.attack(), before);
    assert_eq!(g.faces(roll), [Blank, Hit, Blank]);
    assert_eq!(g.tok(h, Token::Lock { target: x }), 1);
    g.lock_reroll(HOST, x, &[0, 2]);
    g.resolve_attack(false);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}
