//! Podgląd tarczy w fazie systemowej. Publiczny log rozróżnia pokazanie,
//! odsłonięcie i ponowne zaplanowanie. Sekrety pozostają u właścicieli.
use super::*;
use crate::ability::{CardProgram, SpecEntry};
use crate::action::AbilityInput;
use crate::rules::ability::Wait;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Programs {
    pilots: BTreeMap<String, SpecEntry>,
    upgrades: BTreeMap<String, SpecEntry>,
}

fn program(xws: &str) -> CardProgram {
    let source = match xws {
        "cassianandor" => {
            include_str!("../../../icewing-pack/overrides/abilities/upgrades-crew-gunner.ron")
        }
        "sense" => {
            include_str!("../../../icewing-pack/overrides/abilities/upgrades-talent-force.ron")
        }
        "phlacarphoccprototype" => {
            include_str!("../../../icewing-pack/overrides/abilities/pilots-separatist.ron")
        }
        _ => unreachable!(),
    };
    let mut list: Programs = ron::from_str(source).unwrap();
    let Some(SpecEntry::Program(p)) = list
        .pilots
        .remove(xws)
        .or_else(|| list.upgrades.remove(xws))
    else {
        panic!("brak programu {xws}")
    };
    p.check().unwrap();
    p
}

fn table(xws: &str, distance: i32) -> G {
    let mut g = G::new();
    let host = dial_card(|s| {
        s.initiative = 1;
        s.force = 1;
        if xws == "phlacarphoccprototype" {
            s.pilot.xws = xws.into();
            s.program = program(xws);
        } else {
            let mut u = upgrade(xws, 0, 0, false);
            u.slot = if xws == "sense" {
                "Force Power"
            } else {
                "Crew"
            }
            .into();
            u.program = program(xws);
            s.upgrades.push(u);
        }
    });
    let guest = dial_card(|s| s.charges = 2);
    g.squad_of(HOST, vec![host]);
    g.squad_of(GUEST, vec![guest]);
    g.face_off(distance);
    g.next();
    g.dial(1, Maneuver::straight(1));
    g.dial(2, Maneuver::straight(2));
    g.first_player(HOST);
    g.next();
    assert_eq!(g.s.phase, Phase::System);
    g
}

fn click(card: CardSlot) -> Action {
    Action::UseCardAbility {
        ship: 1,
        card,
        ability: 0,
    }
}

fn answer(input: AbilityInput) -> Action {
    Action::AbilityInput { input }
}

fn inspect(g: &mut G, card: CardSlot) {
    g.ok(HOST, click(card));
    let target = answer(AbilityInput::Ships(vec![2]));
    g.err(GUEST, target.clone());
    g.ok(HOST, target);
}

fn reload(g: &mut G) {
    for sec in &mut g.sec {
        sec.prune(&g.s);
        *sec = Secrets::from_bytes(&sec.to_bytes()).unwrap();
    }
    let restored = replay(GameState::new(GAME), &g.log).unwrap();
    restored.validate().unwrap();
    assert_eq!(state_hash(&restored), state_hash(&g.s));
    assert_eq!(restored, g.s);
}

fn show(g: &mut G) {
    assert!(g.s.abilities.showing_dial(2));
    assert!(!g.s.abilities.showing_dial(1));
    let guest = g.reveal_action(2);
    g.err(HOST, guest.clone());
    let mut mismatch = guest.clone();
    if let Action::DialReveal { maneuver, .. } = &mut mismatch {
        *maneuver = Maneuver::straight(3);
    }
    assert_eq!(g.err(GUEST, mismatch), ActionError::DialMismatch(2));
    g.ok(GUEST, guest);
    let dial = g.s.dials[&2];
    assert_eq!(dial.shown, Some(Maneuver::straight(2)));
    assert_eq!(dial.revealed, None);
    assert!(!dial.executed);
}

#[test]
fn xwa_cassian_commit_and_interleaved_undo_preserve_old_secret() {
    let mut g = table("cassianandor", 90);
    let original = g.s.dials[&1];
    let reveal = g.reveal_action(1);
    inspect(&mut g, CardSlot::Upgrade(0));
    g.err(HOST, answer(AbilityInput::Option(4)));
    g.err(GUEST, answer(AbilityInput::Option(1)));
    g.ok(HOST, answer(AbilityInput::Option(1)));
    show(&mut g);
    assert!(g.s.abilities.resetting_dial(1));
    assert!(!g.s.abilities.resetting_dial(2));
    g.err(GUEST, answer(AbilityInput::Done));
    g.dial(1, Maneuver::straight(3));
    let replaced = g.s.dials[&1];
    assert_ne!(original.commit, replaced.commit);
    assert!(!g.s.abilities.busy());
    reload(&mut g);
    assert!(g.sec[0].dials.contains_key(&original.commit));
    assert!(g.sec[0].dials.contains_key(&replaced.commit));
    assert!(!g.sec[1].dials.contains_key(&replaced.commit));
    g.set(2, Counter::Charges, 1);
    assert!(g.undo(HOST));
    assert_eq!(g.cnt(2, Counter::Charges), 1);
    assert!(g.s.abilities.resetting_dial(1));
    assert_eq!(g.s.dials[&1], original);
    reload(&mut g);
    assert_eq!(g.reveal_action(1), reveal);
    assert!(g.undo(GUEST));
    assert_eq!(g.cnt(2, Counter::Charges), 2);
    assert!(g.undo(GUEST));
    assert!(g.s.abilities.showing_dial(2));
    assert_eq!(g.s.dials[&2].shown, None);
    reload(&mut g);
    show(&mut g);
    assert!(g.s.abilities.resetting_dial(1));
    g.dial(1, Maneuver::straight(2));
    reload(&mut g);
    g.next();
    g.err(HOST, reveal);
    g.activate(1);
    assert_eq!(g.s.dials[&1].revealed, Some(Maneuver::straight(2)));
    g.reveal(2);
    assert_eq!(g.s.dials[&2].revealed, Some(Maneuver::straight(2)));
    reload(&mut g);
}

#[test]
fn xwa_cassian_bad_guess_or_decline_keeps_original_commit() {
    for guess in [0, 1] {
        let mut g = table("cassianandor", 90);
        let before = g.s.dials[&1];
        inspect(&mut g, CardSlot::Upgrade(0));
        g.ok(HOST, answer(AbilityInput::Option(guess)));
        show(&mut g);
        if guess == 1 {
            assert!(g.s.abilities.resetting_dial(1));
            g.ok(HOST, answer(AbilityInput::Done));
        } else {
            assert!(!g.s.abilities.resetting_dial(1));
            g.err(HOST, answer(AbilityInput::Done));
        }
        assert!(!g.s.abilities.busy());
        assert_eq!(g.s.dials[&1], before);
        reload(&mut g);
        g.next();
        g.reveal(1);
        assert_eq!(g.s.dials[&1].revealed, Some(Maneuver::straight(1)));
        reload(&mut g);
    }
}

#[test]
fn xwa_sense_cost_and_phlac_lock_survive_show_undo_and_replay() {
    let lock = Token::Lock { target: 2 };
    for (xws, distance, card) in [
        ("sense", 60, CardSlot::Upgrade(0)),
        ("sense", 90, CardSlot::Upgrade(0)),
        ("phlacarphoccprototype", 90, CardSlot::Pilot),
    ] {
        let mut g = table(xws, distance);
        if card == CardSlot::Pilot {
            g.err(HOST, click(card));
            g.give(1, lock, 1);
        }
        inspect(&mut g, card);
        assert_eq!(
            g.cnt(1, Counter::Force),
            u16::from(xws != "sense" || distance == 60)
        );
        assert_eq!(g.tok(1, lock), 0);
        show(&mut g);
        assert!(!g.s.abilities.busy());
        reload(&mut g);
        assert!(g.undo(GUEST));
        assert!(g.s.abilities.showing_dial(2));
        assert!(g.undo(HOST));
        assert!(matches!(
            g.s.abilities.runs.last().and_then(|f| f.wait.as_ref()),
            Some((PlayerId::Host, Wait::Targets))
        ));
        assert_eq!(g.cnt(1, Counter::Force), 1);
        assert_eq!(g.tok(1, lock), u16::from(card == CardSlot::Pilot));
        reload(&mut g);
        g.ok(HOST, answer(AbilityInput::Ships(vec![2])));
        show(&mut g);
        assert!(!g.s.abilities.busy());
        g.next();
        g.activate(1);
        g.reveal(2);
        reload(&mut g);
    }
}
