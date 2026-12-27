//! Ancient Knowledge (XWA Scenarios, s. 7), od pobrania warunku do rozliczenia ataku.

use super::*;
use crate::rules::mission::Scenario;

const KNOWLEDGE: ModSource = ModSource::AncientKnowledge;

fn duel_with_knowledge(host_start: i32, guest_start: i32) -> G {
    let mut g = G::new();
    g.ok(
        HOST,
        Action::SetScenario {
            scenario: Scenario::AncientKnowledge,
        },
    );
    let first = g.first_player(HOST);
    for player in [first, first.opponent()] {
        let y = if player == HOST { 280_000 } else { -280_000 };
        g.ok(
            player,
            Action::PlaceSatellite {
                heading: 0,
                center: rules::Point { x: 0, y },
            },
        );
    }
    g.squad(HOST, &[5]);
    g.squad(GUEST, &[4]);
    g.place(1, at(0, host_start, 0));
    // Przy styku przednich krawędzi prowadnice muszą minąć drugą bazę.
    g.place(2, at(36, guest_start, 180));
    g.ok(
        HOST,
        Action::SetPhase {
            phase: Phase::Activation,
            round: 2,
        },
    );
    for ship in [1, 2] {
        g.dial(ship, Maneuver::straight(1));
    }
    let top = if first == HOST { 1 } else { 2 };
    for (ship, cache) in [(2, top), (1, 0)] {
        g.activate(ship);
        g.ok(g.owner(ship), Action::Transmit { ship, cache });
        assert!(g.s.mission.knows(ship));
    }
    g.next();
    g.ok(HOST, engage(1, 2));
    g
}

#[test]
fn xwa_knowledge_requires_one_explicit_own_die() {
    let mut g = duel_with_knowledge(-80, 280);
    let roll = g.attack_roll_with(&[Blank, Crit, Focus]);
    assert_eq!(
        g.denied(GUEST, modify(KNOWLEDGE, &[0])),
        ModDenied::WrongStep
    );
    assert_eq!(
        g.rule(HOST, modify(KNOWLEDGE, &[0])),
        RuleError::NotYourDiceStep
    );
    g.attack_step(false);
    for dice in [&[][..], &[0, 1][..]] {
        assert_eq!(
            g.denied(HOST, modify(KNOWLEDGE, dice)),
            ModDenied::SelectOneDie
        );
    }
    assert_eq!(g.denied(HOST, modify(KNOWLEDGE, &[3])), ModDenied::BadDice);
    assert_eq!(
        g.denied(HOST, reroll(KNOWLEDGE, &[0])),
        ModDenied::NotAModifier
    );
    assert!(g.s.mission.knows(1));
    let before = g.attack();
    let events = g.modify(HOST, KNOWLEDGE, &[1]);
    assert_eq!(
        events,
        [
            Event::DiceModified {
                ship: 1,
                source: KNOWLEDGE,
                roll,
                before: vec![Blank, Crit, Focus],
                after: vec![Blank, Hit, Focus],
            },
            Event::KnowledgeDiscarded { ship: 1 }
        ]
    );
    assert_eq!(g.step(), AttackStep::AttackerModifiesAttack);
    assert_eq!(g.faces(roll), [Blank, Hit, Focus]);
    assert!(!g.s.mission.knows(1));
    assert!(g.s.mission.knows(2));
    assert_eq!(
        g.denied(HOST, modify(KNOWLEDGE, &[0])),
        ModDenied::NoKnowledge
    );
    assert!(g.undo(HOST));
    assert_eq!(g.attack(), before);
    assert_eq!(g.faces(roll), [Blank, Crit, Focus]);
    assert!(g.s.mission.knows(1));
    g.modify(HOST, KNOWLEDGE, &[0]);
    assert_eq!(g.faces(roll), [Hit, Crit, Focus]);
    let restored = replay(GameState::new(GAME), &g.log).unwrap();
    assert_eq!(restored, g.s);
    assert_eq!(state_hash(&restored), state_hash(&g.s));
}

#[test]
fn xwa_knowledge_defense_undo_and_save_preserve_unspent_attack_condition() {
    let mut g = duel_with_knowledge(-80, 280);
    let attack = g.attack_roll_with(&[Hit, Blank, Focus]);
    g.attack_step(false);
    g.attack_step(false);
    g.attack_step(false);
    let roll = g.attack().defense_roll.unwrap();
    g.set_faces(roll, &[Blank, Focus]);
    assert_eq!(
        g.denied(HOST, modify(KNOWLEDGE, &[1])),
        ModDenied::WrongStep
    );
    g.attack_step(false);
    g.modify(GUEST, KNOWLEDGE, &[1]);
    assert_eq!(g.step(), AttackStep::DefenderModifiesDefense);
    assert_eq!(g.faces(roll), [Blank, Evade]);
    assert_eq!(g.faces(attack), [Hit, Blank, Focus]);
    assert!(g.s.mission.knows(1));
    assert!(!g.s.mission.knows(2));
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let restored = SaveFile::from_bytes(&save.to_bytes())
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(restored, g.s);
    g.s = restored;
    assert!(g.undo(GUEST));
    assert!(g.s.mission.knows(2));
    assert_eq!(g.faces(roll), [Blank, Focus]);
    g.modify(GUEST, KNOWLEDGE, &[0]);
    g.resolve_attack(false);
    assert_eq!(g.cnt(2, Counter::Hull), 3);
    assert!(g.s.mission.knows(1));
    assert!(!g.s.mission.knows(2));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn xwa_knowledge_respects_range_zero_without_spending_the_condition() {
    // Po manewrach środki są na 120 i 160 mm, każdy w zasięgu 1 własnej skrytki.
    let mut g = duel_with_knowledge(40, 240);
    assert_eq!(g.attack().range, 0);
    g.attacker_window(&[Blank, Focus, Hit]);
    assert_eq!(
        g.denied(HOST, modify(KNOWLEDGE, &[0])),
        ModDenied::RangeZero
    );
    assert!(g.s.mission.knows(1));
    g.attack_step(false);
    g.attack_step(false);
    let roll = g.attack().defense_roll.unwrap();
    g.set_faces(roll, &[Blank, Focus]);
    g.attack_step(false);
    g.modify(GUEST, KNOWLEDGE, &[0]);
    assert_eq!(g.faces(roll), [Evade, Focus]);
    assert!(!g.s.mission.knows(2));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}
