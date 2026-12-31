//! Testy kroku 12b.5: skutki trwałe odkrytych kart uszkodzeń (tabela R8 w PLAN.md, "Etap 12b";
//! docs/flycasual-port.md 16.1, DMG-4) i manewr czerwony mimo stresu (`keep_red`, Sicko,
//! decyzja 12b-7). Po jednym teście `xwa_crit_<karta>` na wiersz tabeli; karty zakryte (po
//! naprawie) nie działają. Pomocniki z `combat_tests.rs` i `rules_tests.rs`.

use super::*;
use crate::action::{AbilityDeny, ShipAction};
use crate::geometry::ManeuverExtra;
use crate::squad::{CardAttack, OnHit};
use crate::state::{DamageCard, DamageKind};

const fn up(kind: DamageKind) -> DamageCard {
    DamageCard {
        kind: Some(kind),
        faceup: true,
    }
}

const fn down(kind: Option<DamageKind>) -> DamageCard {
    DamageCard {
        kind,
        faceup: false,
    }
}

/// Karty ustawione wprost (bez logu): `active` odkryte na podanych statkach, a reszta talii
/// gracza poza rodzajem `keep` leży zakryta (znana) na `dump`, więc pula losowania to same
/// karty `keep` (minus aktywne tego rodzaju) i rozdanie jest przewidywalne.
fn deck(g: &mut G, dump: ObjectId, keep: DamageKind, active: &[(ObjectId, DamageKind)]) {
    for (ship, kind) in active {
        g.s.ships.get_mut(ship).unwrap().damage.push(up(*kind));
    }
    let d = g.s.ships.get_mut(&dump).unwrap();
    for k in DamageKind::ALL.into_iter().filter(|k| *k != keep) {
        let used = active.iter().filter(|(_, a)| *a == k).count();
        for _ in used..usize::from(k.copies()) {
            d.damage.push(down(Some(k)));
        }
    }
    let owner = d.owner;
    g.s.validate().unwrap();
    let pool = rules::damage_pool(&g.s, owner);
    let active_keep = active.iter().filter(|(_, a)| *a == keep).count();
    for k in DamageKind::ALL {
        let want = if k == keep {
            usize::from(k.copies()) - active_keep
        } else {
            0
        };
        assert_eq!(usize::from(pool[k.index()]), want, "{k:?}");
    }
}

/// Karta `i` statku odkryta (`true`) albo zakryta, stan wprost.
fn flip(g: &mut G, ship: ObjectId, i: usize, faceup: bool) {
    g.s.ships.get_mut(&ship).unwrap().damage[i].faceup = faceup;
    g.s.validate().unwrap();
}

impl G {
    /// "Apply damage" właściciela statku poza atakiem.
    fn hurt(&mut self, ship: ObjectId, hits: u8, crits: u8) -> Vec<Event> {
        let p = self.owner(ship);
        self.fair_roll(p, RollSpec::Damage { ship, hits, crits })
    }
}

fn ship_cards(g: &G, ship: ObjectId) -> Vec<DamageCard> {
    g.s.ship(ship).unwrap().damage.clone()
}

/// Tarcze zdjęte i karty rozdane w rzucie obrażeń (pierwsze zdarzenie ujawnienia).
fn dealt(ev: &[Event]) -> (u16, Vec<DamageCard>) {
    match ev.first() {
        Some(Event::DamageSuffered {
            shields_lost,
            cards,
            ..
        }) => (*shields_lost, cards.clone()),
        _ => panic!("{ev:?}"),
    }
}

/// Naprawy kart przez ich własny skutek w zdarzeniach: (indeks, rodzaj).
fn self_repairs(ev: &[Event]) -> Vec<(u8, Option<DamageKind>)> {
    ev.iter()
        .filter_map(|e| match e {
            Event::DamageRepaired {
                card,
                kind,
                discarded: false,
                ..
            } => Some((*card, *kind)),
            _ => None,
        })
        .collect()
}

/// Dwa statki hosta (cel `s` i "śmietnik" talii `dump`) i statek gościa w walce rundy 1,
/// daleko od siebie; kadłub celu `hull`, tarcze `shields`.
fn targets(hull: u16, shields: u16) -> (G, ObjectId, ObjectId, ObjectId) {
    let mut c = pilot(5, 3, 2, hull);
    c.shields = shields;
    let (g, ids) = battle(
        &[
            (c, at(-300, -300, 0)),
            (pilot(5, 3, 2, 9), at(300, -300, 0)),
        ],
        &[(pilot(4, 3, 2, 9), at(0, 300, 180))],
    );
    (g, ids[0], ids[1], ids[2])
}

/// Odtworzenie logu od migawki `from` (stan ustawiony wprost przed `log[start..]`).
fn replays(g: &G, from: &GameState, start: usize) {
    assert_eq!(replay(from.clone(), &g.log[start..]).unwrap(), g.s);
}

#[test]
fn xwa_crit_hull_breach() {
    // FlyCasual: HullBreach.cs:28-35; XWA "Before you would suffer 1 or more [Hit] damage,
    // suffer that much [Critical Hit] damage instead": zwykłe trafienie liczone jako kryt, także
    // w tarczę; karta zakryta nie działa.
    let (mut g, s, dump, _) = targets(20, 1);
    deck(
        &mut g,
        dump,
        DamageKind::StructuralDamage,
        &[(s, DamageKind::HullBreach)],
    );
    let (from, start) = (g.s.clone(), g.log.len());
    let (lost, cards) = dealt(&g.hurt(s, 2, 0));
    assert_eq!(lost, 1);
    assert_eq!(cards, vec![up(DamageKind::StructuralDamage)]);
    assert_eq!(g.cnt(s, Counter::Hull), 19);
    replays(&g, &from, start);
    // Naprawa (odkryta -> zakryta): trafienie znowu zwykłe, karta zakryta bez tożsamości.
    g.ok(HOST, Action::RepairDamage { ship: s, card: 0 });
    let (_, cards) = dealt(&g.hurt(s, 1, 0));
    assert_eq!(cards, vec![down(None)]);
}

#[test]
fn xwa_crit_hull_breach_turns_direct_hit_extra_into_crit() {
    // Pułapka 12b.5: Hull Breach zamienia też trafienie dołożone przez Direct Hit!. Pula = same
    // Direct Hit! (5): każdy dokłada trafienie, które jako kryt dobiera następny; po wyczerpaniu
    // puli ostatnie jest zakryte bez tożsamości (R8). Kolejka się kończy.
    let (mut g, s, dump, _) = targets(20, 0);
    deck(
        &mut g,
        dump,
        DamageKind::DirectHit,
        &[(s, DamageKind::HullBreach)],
    );
    let (_, cards) = dealt(&g.hurt(s, 0, 1));
    let mut want = vec![up(DamageKind::DirectHit); 5];
    want.push(down(None));
    assert_eq!(cards, want);
    let on_ship = ship_cards(&g, s);
    assert_eq!(on_ship.len(), 7);
    assert!(
        on_ship[1..6]
            .iter()
            .all(|c| *c == down(Some(DamageKind::DirectHit)))
    );
    assert_eq!(g.cnt(s, Counter::Hull), 14);
}

#[test]
fn xwa_crit_fuel_leak() {
    // FlyCasual: FuelLeak.cs:21-63; XWA "After you suffer 1 [Critical Hit] damage, suffer 1
    // [Hit] damage and repair this card". Kryt, który rozdał kartę, jej nie wyzwala
    // (`IgnoredSelf`, `:12, 33-36`); następny kryt (także w tarczę) - karta zakryta, +1
    // trafienie; zwykłe trafienie jej nie wyzwala.
    let (mut g, s, dump, _) = targets(20, 0);
    deck(&mut g, dump, DamageKind::FuelLeak, &[]);
    let (from, start) = (g.s.clone(), g.log.len());
    let ev = g.hurt(s, 0, 1);
    assert_eq!(dealt(&ev).1, vec![up(DamageKind::FuelLeak)]);
    assert!(self_repairs(&ev).is_empty());
    assert_eq!(g.cnt(s, Counter::Hull), 19);
    // Zwykłe trafienie: karta zakryta bez tożsamości, Fuel Leak dalej odkryty.
    g.hurt(s, 1, 0);
    assert_eq!(
        ship_cards(&g, s),
        vec![up(DamageKind::FuelLeak), down(None)]
    );
    // Kryt: nowy Fuel Leak odkryty (nie wyzwala się sam), stary zakryty, +1 trafienie.
    let ev = g.hurt(s, 0, 1);
    assert_eq!(dealt(&ev).1, vec![up(DamageKind::FuelLeak), down(None)]);
    assert_eq!(self_repairs(&ev), vec![(0, Some(DamageKind::FuelLeak))]);
    assert_eq!(
        ship_cards(&g, s),
        vec![
            down(Some(DamageKind::FuelLeak)),
            down(None),
            up(DamageKind::FuelLeak),
            down(None)
        ]
    );
    assert_eq!(g.cnt(s, Counter::Hull), 16);
    // Kryt w tarczę też wyzwala: tarcza -1, karta zakryta, trafienie na kadłub.
    g.set(s, Counter::Shields, 1);
    let ev = g.hurt(s, 0, 1);
    assert_eq!(dealt(&ev), (1, vec![down(None)]));
    assert_eq!(self_repairs(&ev), vec![(2, Some(DamageKind::FuelLeak))]);
    assert_eq!(g.cnt(s, Counter::Hull), 15);
    replays(&g, &from, start);
    // `Undo` rzutu przywraca odkrytą kartę, tarczę i kadłub.
    assert!(g.undo(HOST));
    assert_eq!(ship_cards(&g, s)[2], up(DamageKind::FuelLeak));
    assert_eq!(g.cnt(s, Counter::Shields), 1);
    assert_eq!(g.cnt(s, Counter::Hull), 16);
}

#[test]
fn xwa_crit_fuel_leak_with_hull_breach_has_no_loop() {
    // Pułapka 12b.5: Fuel Leak zakrywa się przed dołożeniem trafienia, więc z Hull Breach
    // (trafienie = kryt) nie ma pętli: dołożone trafienie jako kryt dobiera kartę, ale Fuel
    // Leak jest już zakryty.
    let (mut g, s, dump, _) = targets(20, 0);
    deck(
        &mut g,
        dump,
        DamageKind::StructuralDamage,
        &[(s, DamageKind::FuelLeak), (s, DamageKind::HullBreach)],
    );
    let ev = g.hurt(s, 0, 1);
    assert_eq!(
        dealt(&ev).1,
        vec![
            up(DamageKind::StructuralDamage),
            up(DamageKind::StructuralDamage)
        ]
    );
    assert_eq!(self_repairs(&ev), vec![(0, Some(DamageKind::FuelLeak))]);
    assert_eq!(ship_cards(&g, s)[0], down(Some(DamageKind::FuelLeak)));
    assert_eq!(g.cnt(s, Counter::Hull), 18);
    // Dwa odkryte Fuel Leak naraz: każdy zakrywa się i dokłada trafienie.
    let (mut g, s, dump, _) = targets(20, 0);
    deck(
        &mut g,
        dump,
        DamageKind::StructuralDamage,
        &[(s, DamageKind::FuelLeak), (s, DamageKind::FuelLeak)],
    );
    let ev = g.hurt(s, 0, 1);
    assert_eq!(
        dealt(&ev).1,
        vec![up(DamageKind::StructuralDamage), down(None), down(None)]
    );
    assert_eq!(self_repairs(&ev).len(), 2);
}

#[test]
fn xwa_crit_weapons_failure() {
    // FlyCasual: WeaponsFailure.cs:39-44; XWA "While you perform an attack, roll 1 fewer attack
    // die": -1 kość ataku (R4), z notą w deklaracji; zakryta karta nie działa.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.s.ships
        .get_mut(&h)
        .unwrap()
        .damage
        .push(up(DamageKind::WeaponsFailure));
    let ev = g.ok(HOST, engage(h, x));
    let Event::Engaged { dice: Some(d), .. } = &ev[0] else {
        panic!("{ev:?}");
    };
    assert_eq!((d.attack, d.defense), (2, 2));
    assert!(d.notes.contains(&rules::DiceNote::WeaponsFailure));
    assert_eq!(rules::attack_dice(&g.s), 2);
    // Karta naprawiona (zakryta) przed rzutem: liczba kości w chwili rzutu wraca do 3.
    g.ok(HOST, Action::RepairDamage { ship: h, card: 0 });
    assert_eq!(rules::attack_dice(&g.s), 3);
    let ev = g.attack_step(false);
    assert!(matches!(ev[0], Event::DiceRolled { ref faces, .. } if faces.len() == 3));
    // Karta obrońcy nie zmienia kości ataku.
    flip(&mut g, h, 0, false);
    g.s.ships
        .get_mut(&x)
        .unwrap()
        .damage
        .push(up(DamageKind::WeaponsFailure));
    assert_eq!(rules::attack_dice(&g.s), 3);
}

#[test]
fn xwa_crit_structural_damage() {
    // FlyCasual: StructuralDamage.cs:28-35; XWA "While you defend, roll 1 fewer defense die".
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.s.ships
        .get_mut(&x)
        .unwrap()
        .damage
        .push(up(DamageKind::StructuralDamage));
    let ev = g.ok(HOST, engage(h, x));
    let Event::Engaged { dice: Some(d), .. } = &ev[0] else {
        panic!("{ev:?}");
    };
    assert_eq!((d.attack, d.defense), (3, 1));
    assert!(d.notes.contains(&rules::DiceNote::StructuralDamage));
    // Diamond-Boron Missiles porównują zwinność, a nie aktualną pulę kości.
    let env = rules::ability::eval::Env {
        st: &g.s,
        src: rules::ability::AbilityRef {
            ship: h,
            card: crate::signal::CardSlot::Pilot,
            ability: 0,
        },
        owner: HOST,
        ctx: &Default::default(),
    };
    assert_eq!(
        env.num(&crate::ability::Num::Agility(
            crate::ability::ShipRef::Defender
        )),
        2
    );
    // Atakujący z tą kartą nie traci kości obrońcy; zakryta karta nie działa.
    flip(&mut g, x, 0, false);
    assert_eq!(rules::defense_dice(&g.s), 2);
    g.s.ships
        .get_mut(&h)
        .unwrap()
        .damage
        .push(up(DamageKind::StructuralDamage));
    assert_eq!(rules::defense_dice(&g.s), 2);
}

#[test]
fn xwa_each_faceup_damage_card_applies_its_own_modifier() {
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    for (id, kind) in [
        (h, DamageKind::WeaponsFailure),
        (x, DamageKind::StructuralDamage),
    ] {
        g.s.ships
            .get_mut(&id)
            .unwrap()
            .damage
            .extend([up(kind), up(kind)]);
    }
    let (from, start) = (g.s.clone(), g.log.len());
    g.ok(HOST, engage(h, x));
    assert_eq!(
        (rules::attack_dice(&g.s), rules::defense_dice(&g.s)),
        (1, 0)
    );
    g.ok(HOST, Action::RepairDamage { ship: h, card: 1 });
    assert_eq!(rules::attack_dice(&g.s), 2);
    replays(&g, &from, start);
}

#[test]
fn xwa_crit_damaged_engine() {
    // FlyCasual: DamagedEngine.cs:37-46, GenericMovement.cs:383-395; XWA "Increase the
    // difficulty of your turn maneuvers ([Turn Left] and [Turn Right])": skręt niebieski ->
    // biały, biały -> czerwony; czerwony i fioletowy bez zmian (RR DIFFICULTY); łuk, prosta
    // i odmiany skrętu (Talon, ślizg) bez zmian.
    let tl = |s| Maneuver::turn(Direction::Left, s);
    let card = dial_card(|c| {
        for (m, d) in [
            (tl(1), Difficulty::Blue),
            (tl(2), Difficulty::White),
            (tl(3), Difficulty::Red),
            (Maneuver::turn(Direction::Right, 2), Difficulty::Purple),
            (tl(2).with_extra(ManeuverExtra::Talon), Difficulty::White),
            (Maneuver::bank(Direction::Right, 1), Difficulty::White),
        ] {
            c.dial.push(DialManeuver {
                maneuver: m,
                difficulty: d,
            });
        }
    });
    let (mut g, h, _) = duel(card, dial_card(|_| {}));
    let colour = |g: &G, m| rules::dial_difficulty(g.s.ship(h).unwrap(), m);
    assert_eq!(colour(&g, tl(2)), Difficulty::White);
    g.s.ships
        .get_mut(&h)
        .unwrap()
        .damage
        .push(up(DamageKind::DamagedEngine));
    for (m, want) in [
        (tl(1), Difficulty::White),
        (tl(2), Difficulty::Red),
        (tl(3), Difficulty::Red),
        (Maneuver::turn(Direction::Right, 2), Difficulty::Purple),
        (tl(2).with_extra(ManeuverExtra::Talon), Difficulty::White),
        (Maneuver::bank(Direction::Right, 1), Difficulty::White),
        (Maneuver::straight(2), Difficulty::White),
    ] {
        assert_eq!(colour(&g, m), want, "{m:?}");
    }
    g.s.ships
        .get_mut(&h)
        .unwrap()
        .damage
        .push(up(DamageKind::DamagedEngine));
    assert_eq!(colour(&g, tl(1)), Difficulty::Red);
    flip(&mut g, h, 1, false);
    assert_eq!(colour(&g, tl(1)), Difficulty::White);
    // Manewr z tarczy: biały skręt wykonany jako czerwony, stres +1.
    let (from, start) = (g.s.clone(), g.log.len());
    let ev = g.maneuver(h, tl(2));
    assert_eq!(run_of(&ev).difficulty, Difficulty::Red);
    assert_eq!(g.tok(h, Token::Stress), 1);
    replays(&g, &from, start);
    // Zakryta karta nie działa.
    flip(&mut g, h, 0, false);
    assert_eq!(colour(&g, tl(2)), Difficulty::White);
}

#[test]
fn xwa_crit_damaged_sensor_array() {
    // FlyCasual: DamagedSensorArray.cs:40-46; XWA "You cannot perform any actions except the
    // [Focus] action and actions from damage cards": `PerformAction` inne niż skupienie
    // odrzucone z powodem; naprawa karty (`RepairDamage`) wolna; zakryta karta nie działa.
    let (mut g, s, _, _) = targets(9, 0);
    g.s.ships
        .get_mut(&s)
        .unwrap()
        .damage
        .push(up(DamageKind::DamagedSensorArray));
    let act = |action| Action::PerformAction {
        ship: s,
        action,
        difficulty: Difficulty::White,
    };
    for a in [ShipAction::Evade, ShipAction::Calculate, ShipAction::Cloak] {
        assert_eq!(g.rule(HOST, act(a)), RuleError::SensorsDamaged { ship: s });
    }
    g.ok(HOST, act(ShipAction::Focus));
    assert_eq!(g.tok(s, Token::Focus), 1);
    g.ok(HOST, Action::RepairDamage { ship: s, card: 0 });
    g.ok(HOST, act(ShipAction::Evade));
    assert_eq!(g.tok(s, Token::Evade), 1);
}

#[test]
fn xwa_crit_blinded_pilot() {
    // FlyCasual: BlindedPilot.cs:31-34; XWA "While you perform an attack, you can modify your
    // dice only by spending [Force]": atakujący - żetony i przerzut z namierzenia odrzucone
    // (`ModDenied::BlindedPilot`), Moc działa. Obrońca z tą kartą modyfikuje kości obrony
    // normalnie.
    let (mut g, h, x) = duel_at_range_2(pilot(5, 3, 2, 9), pilot(4, 3, 2, 9));
    g.s.ships
        .get_mut(&h)
        .unwrap()
        .damage
        .push(up(DamageKind::BlindedPilot));
    g.s.ships
        .get_mut(&x)
        .unwrap()
        .damage
        .push(up(DamageKind::BlindedPilot));
    g.give(h, Token::Focus, 1);
    g.give(h, Token::Calculate, 1);
    g.give(h, Token::Lock { target: x }, 1);
    g.set(h, Counter::Force, 1);
    g.give(x, Token::Focus, 1);
    g.ok(HOST, engage(h, x));
    let roll = g.attacker_window(&[Focus, Blank, Focus]);
    let blind = ModDenied::BlindedPilot;
    assert_eq!(g.denied(HOST, modify(FOCUS, &[])), blind);
    assert_eq!(g.denied(HOST, modify(CALC, &[])), blind);
    assert_eq!(g.denied(HOST, reroll(lock(x), &[1])), blind);
    assert_eq!(rules::can_modify(&g.s, HOST, lock(x), &[1]), Err(blind));
    g.modify(HOST, FORCE, &[0]);
    assert_eq!(g.faces(roll), [Hit, Blank, Focus]);
    assert_eq!(g.tok(h, Token::Focus), 1);
    // Obrona: obrońca z Blinded Pilot wydaje skupienie (karta dotyczy tylko ataku).
    g.attack_step(false);
    g.attack_step(false);
    let droll = g.attack().defense_roll.unwrap();
    g.set_faces(droll, &[Focus, Blank]);
    g.attack_step(false);
    assert_eq!(g.step(), AttackStep::DefenderModifiesDefense);
    g.modify(GUEST, FOCUS, &[]);
    assert_eq!(g.faces(droll), [Evade, Blank]);
    // Zakryta karta atakującego nie działa (następny atak).
    flip(&mut g, h, 0, false);
    assert!(!rules::crit_active(
        g.s.ship(h).unwrap(),
        DamageKind::BlindedPilot
    ));
}

#[test]
fn xwa_crit_loose_stabilizer() {
    // Po wykonaniu manewru innego niż prosta najpierw 1 Hit, potem naprawa.
    // Prosta i dopalacz po łuku nie wywołują żadnego z tych skutków.
    let (mut g, h, _) = duel(dial_card(|_| {}), dial_card(|_| {}));
    g.s.ships
        .get_mut(&h)
        .unwrap()
        .damage
        .push(up(DamageKind::LooseStabilizer));
    g.s.validate().unwrap();
    let (from, start) = (g.s.clone(), g.log.len());
    let ev = g.maneuver(h, Maneuver::straight(2));
    assert!(self_repairs(&ev).is_empty());
    assert!(!g.s.abilities.busy());
    let ev = g.ok(
        HOST,
        Action::ExecuteActionMove {
            ship: h,
            action_move: ActionMove::Boost {
                bearing: crate::geometry::Bearing::Bank,
                direction: Some(Direction::Left),
                speed: 1,
            },
        },
    );
    assert!(self_repairs(&ev).is_empty());
    assert!(!g.s.abilities.busy());
    assert_eq!(ship_cards(&g, h), vec![up(DamageKind::LooseStabilizer)]);
    let hull = g.cnt(h, Counter::Hull);
    // Koiogran (prosta z obrotem) to nie prosta. Przed rozliczeniem
    // obowiązkowych obrażeń można cofnąć manewr razem z oczekiwaniem.
    let ev = g.maneuver(h, Maneuver::straight(3).with_extra(ManeuverExtra::Koiogran));
    assert!(self_repairs(&ev).is_empty());
    assert_eq!(g.s.abilities.waiting(), Some((h, HOST)));
    assert!(g.undo(HOST));
    assert!(!g.s.abilities.busy());
    assert_eq!(ship_cards(&g, h), vec![up(DamageKind::LooseStabilizer)]);
    let ev = g.maneuver(h, Maneuver::bank(Direction::Right, 1));
    assert!(self_repairs(&ev).is_empty());
    assert_eq!(g.s.abilities.waiting(), Some((h, HOST)));
    assert_eq!(ship_cards(&g, h), vec![up(DamageKind::LooseStabilizer)]);
    let ev = g.hurt(h, 1, 0);
    assert_eq!(dealt(&ev), (0, vec![down(None)]));
    assert_eq!(
        self_repairs(&ev),
        vec![(0, Some(DamageKind::LooseStabilizer))]
    );
    assert_eq!(
        ship_cards(&g, h),
        vec![down(Some(DamageKind::LooseStabilizer)), down(None)]
    );
    assert_eq!(g.cnt(h, Counter::Hull), hull - 1);
    assert!(!g.s.abilities.busy());
    // Ujawniony wynik rzutu zdolności jest zamknięty dla Undo.
    assert!(!g.undo(HOST));
    assert_eq!(g.cnt(h, Counter::Hull), hull - 1);
    g.maneuver(h, Maneuver::turn(Direction::Right, 1));
    assert!(!g.s.abilities.busy());
    replays(&g, &from, start);
}

#[test]
fn live_loose_stabilizer_blocks_the_action_step_until_damage_and_repairs_each_copy() {
    use crate::manual::{ManualOp, ManualRow};
    use crate::rules::ability::Wait;
    let turn = Maneuver::turn(Direction::Right, 1);
    let c = dial_card(|c| {
        c.initiative = 1;
        c.shields = 1;
        c.dial.push(DialManeuver {
            maneuver: turn,
            difficulty: Difficulty::White,
        });
    });
    let (mut g, ship, _) = duel_activation(c, card(5), turn, Maneuver::straight(1));
    let stabilizer = DamageKind::LooseStabilizer;
    let add = ManualRow {
        player: HOST,
        op: ManualOp::AddDamage {
            ship,
            card: up(stabilizer),
        },
    };
    let template = ManualRow {
        player: GUEST,
        op: ManualOp::MoveByTemplate {
            ship,
            movement: turn.into(),
        },
    };
    g.ok(
        GUEST,
        Action::ManualBatch {
            rows: vec![add, add, template],
        },
    );
    assert!(!g.s.abilities.busy());
    assert_eq!(ship_cards(&g, ship), vec![up(stabilizer); 2]);
    assert_eq!(g.cnt(ship, Counter::Shields), 1);
    g.ok(HOST, Action::ManualRevert { of_seq: g.s.seq });
    g.ok(
        GUEST,
        Action::ManualBatch {
            rows: vec![add, add],
        },
    );
    let reveal = g.reveal_action(ship);
    rules::validate_live(&g.s, HOST, &reveal).unwrap();
    g.ok(HOST, reveal);
    assert!(!g.s.abilities.busy());
    let from = g.s.clone();
    let fly = Action::ExecuteManeuver {
        ship,
        maneuver: turn,
    };
    rules::validate_live(&g.s, HOST, &fly).unwrap();
    g.ok(HOST, fly.clone());
    assert_eq!(g.s.abilities.waiting(), Some((ship, HOST)));
    rules::validate_live(&g.s, HOST, &Action::Undo).unwrap();
    assert!(g.undo(HOST));
    assert_eq!(g.s.abilities, from.abilities);
    assert_eq!(g.s.ships, from.ships);
    assert_eq!(g.s.dials, from.dials);
    g.ok(HOST, fly);
    let skip = Action::SkipAction { ship };
    for i in [0, 1] {
        let frame = g.s.abilities.runs.last().unwrap();
        assert_eq!(frame.src.card, CardSlot::Damage(i));
        assert_eq!(
            frame.wait,
            Some((
                HOST,
                Wait::Damage {
                    ship,
                    hits: 1,
                    crits: 0,
                    roll: None
                }
            ))
        );
        assert_eq!(rules::action_required(&g.s), None);
        assert!(
            rules::validate_live(&g.s, HOST, &skip)
                .and_then(|_| rules::check(&g.s, HOST, &skip))
                .is_err()
        );
        let commit = Action::RollCommit {
            spec: RollSpec::Damage {
                ship,
                hits: 1,
                crits: 0,
            },
            commit: [1; 32],
        };
        rules::validate_live(&g.s, HOST, &commit).unwrap();
        let ev = g.hurt(ship, 1, 0);
        assert_eq!(self_repairs(&ev), vec![(i, Some(stabilizer))]);
        assert_eq!(g.cnt(ship, Counter::Shields), 0);
        assert_eq!(g.cnt(ship, Counter::Hull), 3 - u16::from(i));
        assert_eq!(
            rules::validate_live(&g.s, HOST, &Action::Undo),
            Err(ActionError::Rule(RuleError::RollResolved))
        );
    }
    assert_eq!(
        ship_cards(&g, ship),
        vec![down(Some(stabilizer)), down(Some(stabilizer)), down(None)]
    );
    assert_eq!(rules::action_required(&g.s), Some(ship));
    rules::validate_live(&g.s, HOST, &skip).unwrap();
    g.ok(HOST, skip);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn xwa_loose_stabilizer_checks_the_executed_maneuver_after_replacement() {
    let (mut g, ship, _) = duel(card(1), card(2));
    g.give(ship, Token::Stress, 1);
    g.s.ships
        .get_mut(&ship)
        .unwrap()
        .damage
        .push(up(DamageKind::LooseStabilizer));
    let ev = g.ok(
        HOST,
        Action::ExecuteManeuverAs {
            ship,
            maneuver: Maneuver::turn(Direction::Right, 1),
            difficulty: Difficulty::Red,
            keep_red: false,
        },
    );
    assert_eq!(run_of(&ev).maneuver, Maneuver::straight(2));
    assert!(!g.s.abilities.busy());
    assert_eq!(ship_cards(&g, ship), vec![up(DamageKind::LooseStabilizer)]);
}

#[test]
fn user_sicko_red_while_stressed() {
    // Decyzja 12b-7 (Sickening Maneuver: "You can execute red maneuvers even while stressed"):
    // `ExecuteManeuverAs` z `keep_red` - czerwony manewr statku ze stresem zostaje czerwony
    // (bez zamiany na biały prosty 2), stres +1 jak zwykle; bez flagi zamiana jak dotąd.
    let (mut g, h, _) = duel(dial_card(|_| {}), dial_card(|_| {}));
    g.give(h, Token::Stress, 1);
    let k2 = Maneuver::straight(2).with_extra(ManeuverExtra::Koiogran);
    let as_red = |keep_red| Action::ExecuteManeuverAs {
        ship: h,
        maneuver: k2,
        difficulty: Difficulty::Red,
        keep_red,
    };
    let start = g.s.ship(h).unwrap().pose;
    let ev = g.ok(HOST, as_red(true));
    let run = run_of(&ev);
    assert_eq!(
        (run.maneuver, run.difficulty, run.replaced),
        (k2, Difficulty::Red, None)
    );
    assert_eq!(
        g.s.ship(h).unwrap().pose,
        crate::geometry::final_pose(start, k2, BaseSize::Small).unwrap()
    );
    assert_eq!(g.tok(h, Token::Stress), 2);
    assert!(g.undo(HOST));
    let ev = g.ok(HOST, as_red(false));
    assert_eq!(
        run_of(&ev).replaced,
        Some(rules::Replaced::RedWhileStressed)
    );
    assert_eq!(g.tok(h, Token::Stress), 1);
    // `keep_red` nie zmienia innych kolorów ani fioletowego bez Mocy.
    assert!(g.undo(HOST));
    let ev = g.ok(
        HOST,
        Action::ExecuteManeuverAs {
            ship: h,
            maneuver: PURPLE,
            difficulty: Difficulty::Purple,
            keep_red: true,
        },
    );
    assert_eq!(
        run_of(&ev).replaced,
        Some(rules::Replaced::PurpleWithoutForce)
    );
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn user_no_damage_weapon_hits_for_zero() {
    // Decyzja kierownika w 12b.5: broń `OnHit::NoDamage` (Magpulse Warheads, XX-23 S-Thread
    // Tracers, "Then cancel all ... results") - wynik ataku 0/0 bez żetonów, "Apply damage"
    // obrońcy zamyka atak bez obrażeń; skutek karty gracz robi sam.
    let mut c = pilot(5, 3, 2, 9);
    c.upgrades = vec![UpgradeCard {
        illicit_options: Vec::new(),
        card: CardRef {
            xws: "magpulsewarheads".into(),
            name: "Magpulse Warheads".into(),
        },
        slot: "Missile".into(),
        points: 0,
        charges: 2,
        dual: false,
        charge_recover: 0,
        charges_b: 0,
        charge_recover_b: 0,
        program: Default::default(),
        bar: Default::default(),
        program_b: Default::default(),
        attack: Some(CardAttack {
            arc: "Front Arc".into(),
            value: 3,
            min_range: 1,
            max_range: 3,
            ordnance: true,
            requires: Default::default(),
            charge_cost: 1,
            on_hit: OnHit::NoDamage,
        }),
    }];
    let (mut g, ids) = battle(&[(c, at(0, 0, 0))], &[(pilot(4, 3, 2, 9), at(0, 200, 180))]);
    let (h, x) = (ids[0], ids[1]);
    g.ok(
        HOST,
        Action::Engage {
            ship: h,
            target: x,
            weapon: Weapon::Card { card: 0 },
        },
    );
    g.attack_roll_with(&[Hit, Crit, Hit]);
    g.defense_roll_with(&[Blank, Blank]);
    let r = rules::outcome(&g.s).unwrap();
    assert_eq!((r.hits, r.crits, r.tokens), (0, 0, None));
    g.neutralize();
    let ev = g.attack_step(false);
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::AttackFinished {
            result: AttackResult {
                hits: 0,
                crits: 0,
                tokens: None,
                ..
            },
            ..
        }
    )));
    assert!(g.s.attack.is_none());
    assert_eq!(g.cnt(x, Counter::Hull), 9);
    assert!(ship_cards(&g, x).is_empty());
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

// --- Krok P.13.5: karty uszkodzeń z rzutem i chwilą "before you engage" ---------------------

/// Następny `fair_roll` (rzut z karty, 1 kość ataku) daje `want`: dobór licznika sekretów
/// harnessu (ziarna rzutu są jawne w teście).
fn rig(g: &mut G, want: DieFace) {
    let roll = g.s.next_roll;
    let n = (g.n..)
        .find(|n| {
            crate::fair::RollStream::for_roll(GAME, roll, &secret(5001 + n), &secret(6001 + n))
                .next_face(DieColor::Red)
                == want
        })
        .unwrap();
    g.n = n;
}

const CARD_DIE: RollSpec = RollSpec::Ability {
    color: DieColor::Red,
    count: 1,
};

/// Rzut z karty, ustawiony na wynik `want`; zwraca zdarzenia ujawnienia.
fn card_roll(g: &mut G, who: PlayerId, want: DieFace) -> Vec<Event> {
    rig(g, want);
    let ev = g.fair_roll(who, CARD_DIE);
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::DiceRolled { faces, .. } if faces == &vec![want])),
        "{ev:?}"
    );
    ev
}

/// Akcja z kontrolą cofania (stan sprzed akcji po `Undo`, ten sam stan po ponowieniu).
fn undo_redo(g: &mut G, who: PlayerId, a: Action) -> Vec<Event> {
    let before = norm(&g.s);
    let ev = g.ok(who, a.clone());
    let after = norm(&g.s);
    assert!(g.undo(who), "{a:?}");
    assert_eq!(norm(&g.s), before, "Undo po {a:?}");
    g.ok(who, a);
    assert_eq!(norm(&g.s), after);
    ev
}

fn waiting_on(ev: &[Event], ship: ObjectId, card: u8) -> bool {
    ev.contains(&Event::AbilityWaiting {
        ship,
        card: CardSlot::Damage(card),
        ability: 0,
        who: HOST,
    })
}

#[test]
fn repair_preserves_pending_console_fire() {
    let (mut g, s, dump, _) = targets(20, 0);
    g.s.ships.get_mut(&s).unwrap().damage = vec![
        down(None),
        up(DamageKind::ConsoleFire),
        up(DamageKind::StructuralDamage),
    ];
    let (from, start) = (g.s.clone(), g.log.len());
    assert!(waiting_on(&g.ok(HOST, Action::Pass { ship: dump }), s, 1));
    let repair = |card| Action::RepairDamage { ship: s, card };
    assert_eq!(g.rule(HOST, repair(1)), RuleError::Pending { ship: s });
    undo_redo(&mut g, HOST, repair(0));
    assert_eq!(
        g.s.abilities.runs.last().unwrap().src.card,
        CardSlot::Damage(0)
    );
    card_roll(&mut g, HOST, Hit);
    g.hurt(s, 1, 0);
    assert!(!g.s.abilities.busy());
    assert_eq!(ship_cards(&g, s)[1], up(DamageKind::StructuralDamage));
    g.s.validate().unwrap();
    assert_eq!(replay(from, &g.log[start..]).unwrap(), g.s);
}

#[test]
fn xwa_lethal_console_fire_only_rolls_for_ships_that_will_engage() {
    for ini in [4, 5] {
        let (mut g, ids) = battle(
            &[(pilot(5, 3, 1, 4), at(0, -100, 0))],
            &[
                (pilot(ini, 2, 1, 1), at(0, 100, 180)),
                (pilot(3, 2, 1, 5), at(250, 100, 180)),
            ],
        );
        let (attacker, victim, next) = (ids[0], ids[1], ids[2]);
        // Ostatnia karta talii daje Console Fire. Inny statek z tym
        // uszkodzeniem czeka na niższy krok inicjatywy.
        deck(
            &mut g,
            next,
            DamageKind::ConsoleFire,
            &[(next, DamageKind::ConsoleFire)],
        );
        let (from, start) = (g.s.clone(), g.log.len());
        g.ok(HOST, engage(attacker, victim));
        g.attack_roll_with(&[Crit, Blank, Blank]);
        g.defense_roll_with(&[Blank]);
        g.resolve_attack(false);
        assert_eq!(g.s.ship(victim).is_some(), ini == 5);
        let expected = if ini == 5 { victim } else { next };
        assert_eq!(g.s.abilities.waiting(), Some((expected, GUEST)));
        card_roll(&mut g, GUEST, Blank);
        if ini == 5 {
            g.ok(GUEST, Action::Pass { ship: victim });
            assert_eq!(g.s.abilities.waiting(), Some((next, GUEST)));
            card_roll(&mut g, GUEST, Blank);
        }
        g.ok(GUEST, Action::Pass { ship: next });
        g.next();
        replays(&g, &from, start);
    }
}

#[test]
fn xwa_crit_console_fire() {
    // FlyCasual: ConsoleFire.cs:16-57 (przed walką statku), :134 (tylko `Success`); XWA
    // "Before you engage, roll 1 attack die. On a [Hit] result, suffer 1 [Hit] damage."
    let (mut g, s, dump, x) = targets(20, 0);
    deck(
        &mut g,
        dump,
        DamageKind::StructuralDamage,
        &[(s, DamageKind::ConsoleFire)],
    );
    let (from, start) = (g.s.clone(), g.log.len());
    // Inicjatywa 5 (s, dump) na kolejce: pierwszy krok gry otwiera obowiązek s.
    let ev = undo_redo(&mut g, HOST, Action::Pass { ship: dump });
    assert!(waiting_on(&ev, s, 0), "{ev:?}");
    // Statek nie atakuje ani nie pasuje przed rzutem; faza czeka.
    assert_eq!(
        g.rule(HOST, Action::Pass { ship: s }),
        RuleError::Pending { ship: s }
    );
    assert_eq!(g.rule(HOST, engage(s, x)), RuleError::Pending { ship: s });
    assert_eq!(
        g.rule(HOST, Action::NextPhase),
        RuleError::Pending { ship: s }
    );
    // Gość nie rzuca za hosta.
    assert_eq!(
        g.err(GUEST, commit(CARD_DIE)),
        ActionError::AbilityDenied {
            reason: AbilityDeny::NotNow
        }
    );
    card_roll(&mut g, HOST, Hit);
    // Trafienie: obrażenia klika właściciel (rzut obrażeń z liczbami z przebiegu).
    assert_eq!(g.s.abilities.waiting(), Some((s, HOST)));
    g.hurt(s, 1, 0);
    assert!(!g.s.abilities.busy());
    assert_eq!(g.cnt(s, Counter::Hull), 19);
    assert_eq!(ship_cards(&g, s)[1], down(None));
    // Raz przed walką: pas statku nie otwiera obowiązku drugi raz.
    g.ok(HOST, Action::Pass { ship: s });
    assert!(!g.s.abilities.busy());
    replays(&g, &from, start);
}

#[test]
fn xwa_crit_console_fire_crit_and_facedown_do_nothing() {
    let (mut g, s, dump, _) = targets(20, 0);
    deck(
        &mut g,
        dump,
        DamageKind::StructuralDamage,
        &[(s, DamageKind::ConsoleFire)],
    );
    g.ok(HOST, Action::Pass { ship: dump });
    // [Critical Hit] to nie [Hit] (FC `:134`, tekst XWA).
    card_roll(&mut g, HOST, Crit);
    assert!(!g.s.abilities.busy());
    assert_eq!(g.cnt(s, Counter::Hull), 20);
    // Karta zakryta (naprawiona) nie działa w następnej walce.
    let (mut g, s, dump, _) = targets(20, 0);
    deck(
        &mut g,
        dump,
        DamageKind::StructuralDamage,
        &[(s, DamageKind::ConsoleFire)],
    );
    g.ok(HOST, Action::RepairDamage { ship: s, card: 0 });
    g.ok(HOST, Action::Pass { ship: dump });
    assert!(!g.s.abilities.busy());
}

#[test]
fn xwa_crit_wounded_pilot() {
    // FlyCasual: WoundedPilot.cs:20-61, :91-92 (Success i Crit); XWA "After you perform an
    // action, roll 1 attack die. On a [Hit] or [Critical Hit] result, gain 1 stress token."
    let (mut g, s, dump, _) = targets(20, 0);
    deck(
        &mut g,
        dump,
        DamageKind::StructuralDamage,
        &[(s, DamageKind::WoundedPilot)],
    );
    let (from, start) = (g.s.clone(), g.log.len());
    let focus = Action::PerformAction {
        ship: s,
        action: ShipAction::Focus,
        difficulty: Difficulty::White,
    };
    let ev = undo_redo(&mut g, HOST, focus);
    assert!(waiting_on(&ev, s, 0), "{ev:?}");
    card_roll(&mut g, HOST, Crit);
    assert_eq!(g.tok(s, Token::Stress), 1);
    assert!(!g.s.abilities.busy());
    // Pusta ścianka: bez stresu.
    g.ok(
        HOST,
        Action::RemoveToken {
            ship: s,
            token: Token::Stress,
        },
    );
    g.ok(
        HOST,
        Action::PerformAction {
            ship: s,
            action: ShipAction::Evade,
            difficulty: Difficulty::White,
        },
    );
    card_roll(&mut g, HOST, Blank);
    assert_eq!(g.tok(s, Token::Stress), 0);
    // Trafienie: stres.
    g.ok(
        HOST,
        Action::PerformAction {
            ship: s,
            action: ShipAction::Calculate,
            difficulty: Difficulty::White,
        },
    );
    card_roll(&mut g, HOST, Hit);
    assert_eq!(g.tok(s, Token::Stress), 1);
    replays(&g, &from, start);
}

#[test]
fn xwa_crit_disabled_power_regulator_ion_before_engage() {
    // FlyCasual: DisabledPowerRegulator.cs:19-27; XWA "Before you engage, gain 1 ion token."
    // Obowiązek bez wyboru: w tym samym wpisie cofania co krok, który otworzył okno.
    let (mut g, s, dump, _) = targets(20, 0);
    deck(
        &mut g,
        dump,
        DamageKind::StructuralDamage,
        &[(s, DamageKind::DisabledPowerRegulator)],
    );
    let (from, start) = (g.s.clone(), g.log.len());
    undo_redo(&mut g, HOST, Action::Pass { ship: dump });
    assert_eq!(g.tok(s, Token::Ion), 1);
    assert!(!g.s.abilities.busy());
    g.ok(HOST, Action::Pass { ship: s });
    assert_eq!(g.tok(s, Token::Ion), 1);
    replays(&g, &from, start);
}

#[test]
fn xwa_crit_disabled_power_regulator_repaired_after_ion_maneuver() {
    // FlyCasual: DisabledPowerRegulator.cs:28-34; XWA "After you execute an ion maneuver,
    // repair this card." Manewr zwykły karty nie naprawia.
    let (mut g, h, x) = duel_activation(
        pilot(1, 3, 2, 9),
        pilot(2, 3, 2, 9),
        Maneuver::straight(2),
        Maneuver::straight(2),
    );
    for id in [h, x] {
        g.s.ships
            .get_mut(&id)
            .unwrap()
            .damage
            .push(up(DamageKind::DisabledPowerRegulator));
    }
    g.s.validate().unwrap();
    let (from, start) = (g.s.clone(), g.log.len());
    g.give(h, Token::Ion, 1);
    g.reveal(h);
    let m = g.s.dials[&h].revealed.unwrap();
    let ev = undo_redo(
        &mut g,
        HOST,
        Action::ExecuteManeuver {
            ship: h,
            maneuver: m,
        },
    );
    assert_eq!(run_of(&ev).replaced, Some(rules::Replaced::Ion));
    assert_eq!(
        self_repairs(&ev),
        vec![(0, Some(DamageKind::DisabledPowerRegulator))]
    );
    assert_eq!(
        ship_cards(&g, h),
        vec![down(Some(DamageKind::DisabledPowerRegulator))]
    );
    g.activate(x);
    assert_eq!(
        ship_cards(&g, x),
        vec![up(DamageKind::DisabledPowerRegulator)]
    );
    replays(&g, &from, start);
}
