//! Testy kroku 12b.1: obrażenia (`RollSpec::Damage`), karty uszkodzeń, leniwa talia,
//! odkrycie (`RollSpec::ExposeDamage`) i naprawa (`RepairDamage`), cofanie i odtworzenie logu.
//! Gałęzie FlyCasual `fc_*` (DMG-1..DMG-7, DES-1; docs/flycasual-port.md sekcje 7 i 16),
//! odstępstwa `user_*`. Harness `G` i pomocniki z `rules_tests.rs`.

use super::*;
use crate::state::{DamageCard, DamageKind};

/// Karta pilota z kadłubem i tarczami (inicjatywa 3, bez tarczy manewrów).
fn hull_card(hull: u16, shields: u16) -> ShipCard {
    ShipCard {
        hull,
        shields,
        ..card(3)
    }
}

/// Eskadry obu graczy poza matą, potem `NextPhase` do planowania (poza rozstawieniem
/// zniszczone statki schodzą ze stołu). Identyfikatory w kolejności list.
fn table(host: &[ShipCard], guest: &[ShipCard]) -> (G, Vec<ObjectId>) {
    let mut g = G::new();
    let mut ids = g.squad_of(HOST, host.to_vec());
    if !guest.is_empty() {
        ids.extend(g.squad_of(GUEST, guest.to_vec()));
    }
    g.next();
    assert_eq!(g.s.phase, Phase::Planning);
    (g, ids)
}

impl G {
    /// "Apply damage" właściciela statku.
    fn damage(&mut self, ship: ObjectId, hits: u8, crits: u8) -> Vec<Event> {
        let p = self.owner(ship);
        self.fair_roll(p, RollSpec::Damage { ship, hits, crits })
    }

    fn cards(&self, ship: ObjectId) -> Vec<DamageCard> {
        self.s.ship(ship).unwrap().damage.clone()
    }

    fn hull(&self, ship: ObjectId) -> u16 {
        self.s.ship(ship).unwrap().counter(Counter::Hull)
    }
}

/// Karty rozdane w rzucie (`Event::DamageSuffered`, pierwsze zdarzenie ujawnienia).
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

const fn down(kind: Option<DamageKind>) -> DamageCard {
    DamageCard {
        kind,
        faceup: false,
    }
}

/// Pula talii właściciela statku `dump` ograniczona do rodzaju `keep`: na `dump` leżą zakryte,
/// znane karty wszystkich pozostałych rodzajów (stan ustawiony wprost, bez logu: testy z tą
/// pomocą nie odtwarzają logu).
fn restrict_pool(g: &mut G, dump: ObjectId, keep: DamageKind) {
    let ship = g.s.ships.get_mut(&dump).unwrap();
    for k in DamageKind::ALL.into_iter().filter(|k| *k != keep) {
        for _ in 0..k.copies() {
            ship.damage.push(down(Some(k)));
        }
    }
    let owner = ship.owner;
    g.s.validate().unwrap();
    let pool = rules::damage_pool(&g.s, owner);
    for k in DamageKind::ALL {
        let want = if k == keep { k.copies() } else { 0 };
        assert_eq!(pool[k.index()], want, "{k:?}");
    }
}

#[test]
fn fc_damage_shields_first() {
    // FlyCasual: GenericShipCombat.cs:538-543, 636-647 (DMG-2): jest tarcza -> -1 tarcza, także
    // za obrażenie krytyczne; karta dopiero bez tarcz.
    let (mut g, ids) = table(&[hull_card(3, 2)], &[]);
    let s = ids[0];
    let ev = g.damage(s, 1, 1);
    assert_eq!(dealt(&ev), (2, Vec::new()));
    assert_eq!(g.s.ship(s).unwrap().counter(Counter::Shields), 0);
    assert_eq!(g.hull(s), 3);
    assert!(g.cards(s).is_empty());
    let ev = g.damage(s, 1, 0);
    assert_eq!(dealt(&ev), (0, vec![down(None)]));
    assert_eq!(g.hull(s), 2);
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::CounterChanged {
            counter: Counter::Hull,
            from: 3,
            to: 2,
            ..
        }
    )));
}

#[test]
fn fc_damage_hits_before_crits() {
    // FlyCasual: GenericShipCombat.cs:513-536, Damage.cs:159-215 (DMG-1): najpierw wszystkie
    // zwykłe, potem krytyczne; tarcza bierze pierwsze trafienie, kryt idzie na kartę.
    let (mut g, ids) = table(&[hull_card(9, 1), hull_card(9, 0)], &[]);
    let (s, dump) = (ids[0], ids[1]);
    restrict_pool(&mut g, dump, DamageKind::StructuralDamage);
    let (lost, cards) = dealt(&g.damage(s, 2, 1));
    assert_eq!(lost, 1);
    let crit = DamageCard {
        kind: Some(DamageKind::StructuralDamage),
        faceup: true,
    };
    assert_eq!(cards, vec![down(None), crit]);
    assert_eq!(g.cards(s), cards);
    assert_eq!(g.hull(s), 7);
}

#[test]
fn fc_damage_card_facedown_for_hit_faceup_for_crit() {
    // FlyCasual: GenericShipCombat.cs:546-556 (DMG-3): trafienie = karta zakryta (bez
    // tożsamości, R8), kryt = karta odkryta z tożsamością z talii właściciela statku.
    let (mut g, ids) = table(&[hull_card(9, 0)], &[hull_card(9, 0), hull_card(9, 0)]);
    let (s, enemy, dump) = (ids[0], ids[1], ids[2]);
    restrict_pool(&mut g, dump, DamageKind::WeaponsFailure);
    g.damage(s, 1, 0);
    assert_eq!(g.cards(s), vec![down(None)]);
    // Talia gościa ograniczona, talia hosta pełna: kryt statku hosta z jego talii (dowolny
    // rodzaj), kryt statku gościa z puli gościa (tylko Weapons Failure).
    let (_, host_cards) = dealt(&g.damage(s, 0, 1));
    assert!(host_cards[0].faceup && host_cards[0].kind.is_some());
    let (_, cards) = dealt(&g.damage(enemy, 0, 1));
    let wf = DamageCard {
        kind: Some(DamageKind::WeaponsFailure),
        faceup: true,
    };
    assert_eq!(cards, vec![wf]);
    assert_eq!(g.cards(enemy), vec![wf]);
    assert_eq!(
        rules::damage_pool(&g.s, GUEST)[DamageKind::WeaponsFailure.index()],
        1
    );
}

#[test]
fn fc_damage_hull_zero_destroys() {
    // FlyCasual: GenericShipCombat.cs:615-623, 662-692 (DMG-5, DES-1): każda karta -1 kadłub,
    // karty ponad kadłub dalej się rozdaje; kadłub 0 = zniszczony, zdjęty w tym samym wpisie
    // co rzut (do 12b.2 od razu). `Undo` rzutu przywraca statek, karty i kadłub.
    let (mut g, ids) = table(&[hull_card(2, 1), hull_card(2, 0)], &[hull_card(2, 0)]);
    let (s, other, enemy) = (ids[0], ids[1], ids[2]);
    g.ok(
        GUEST,
        Action::AddToken {
            ship: enemy,
            token: Token::Lock { target: s },
        },
    );
    let start = g.s.clone();
    let ev = g.damage(s, 4, 0);
    let (lost, cards) = dealt(&ev);
    assert_eq!((lost, cards.len()), (1, 3));
    assert!(
        ev.iter()
            .any(|e| matches!(e, Event::ShipDestroyed { ship, .. } if *ship == s))
    );
    assert!(g.s.ship(s).is_none());
    assert_eq!(
        g.s.ship(enemy)
            .unwrap()
            .token_count(Token::Lock { target: s }),
        0
    );
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    // Jedno `Undo` właściciela: statek wraca z kadłubem, tarczą, bez kart; namierzenie wraca.
    assert!(g.undo(HOST));
    assert_eq!(g.s.ships, start.ships);
    assert_eq!(g.s.roll_results, start.roll_results);
    // Drugi statek: kadłub 2, dwa trafienia = zniszczony, poza walką od razu.
    g.damage(other, 2, 0);
    assert!(g.s.ship(other).is_none());
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_damage_deck_composition() {
    // FlyCasual: SecondEdition.cs:45-67 (DMG-6), R8: kolejne kryty w jeden statek do
    // wyczerpania puli dają każdą kartę talii dokładnie `copies()` razy (Direct Hit!, Panicked
    // Pilot i Fuel Leak liczone po tożsamości, mimo zakrycia). Od 12b.5 dodatkowe trafienia
    // (Direct Hit!, Fuel Leak) przy odkrytym Hull Breach są krytami i też dobierają karty, więc
    // liczba krytów do wyczerpania puli zależy od losowania (najwyżej 33). Pula pusta: kolejny
    // kryt jest zakryty bez tożsamości.
    let (mut g, ids) = table(&[hull_card(60, 0)], &[]);
    let s = ids[0];
    assert_eq!(
        DamageKind::ALL
            .iter()
            .map(|k| u32::from(k.copies()))
            .sum::<u32>(),
        33
    );
    let mut crits = 0;
    while rules::damage_pool(&g.s, HOST) != [0; 14] {
        g.damage(s, 0, 1);
        crits += 1;
        assert!(crits <= 33);
    }
    let cards = g.cards(s);
    for k in DamageKind::ALL {
        let n = cards.iter().filter(|c| c.kind == Some(k)).count();
        assert_eq!(n, usize::from(k.copies()), "{k:?}");
    }
    assert_eq!(usize::from(60 - g.hull(s)), cards.len());
    let (_, last) = dealt(&g.damage(s, 0, 1));
    assert!(
        !last.is_empty() && last.iter().all(|c| *c == down(None)),
        "{last:?}"
    );
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_direct_hit_deals_extra_card() {
    // FlyCasual: DirectHit.cs:21-48 (DMG-4): +1 trafienie w tej samej kolejce, karta zakryta
    // z zachowaną tożsamością (R8).
    let (mut g, ids) = table(&[hull_card(5, 0), hull_card(9, 0)], &[]);
    let (s, dump) = (ids[0], ids[1]);
    restrict_pool(&mut g, dump, DamageKind::DirectHit);
    let (_, cards) = dealt(&g.damage(s, 0, 1));
    let dh = Some(DamageKind::DirectHit);
    assert_eq!(
        cards,
        vec![
            DamageCard {
                kind: dh,
                faceup: true
            },
            down(None)
        ]
    );
    assert_eq!(g.cards(s), vec![down(dh), down(None)]);
    assert_eq!(g.hull(s), 3);
    // Dodatkowe trafienie idzie przed pozostałymi krytykami (kolejka DMG-1).
    let (_, cards) = dealt(&g.damage(s, 0, 2));
    assert_eq!(cards.len(), 4);
    assert_eq!(cards[1], down(None));
    // Kadłub 3 - 4 karty: zniszczony i zdjęty w tym samym wpisie.
    assert!(g.s.ship(s).is_none());
}

#[test]
fn fc_panicked_pilot_two_stress() {
    // FlyCasual: PanickedPilot.cs:19-33 (DMG-4): 2 stresy, karta zakryta; `Undo` zdejmuje oba.
    let (mut g, ids) = table(&[hull_card(5, 0), hull_card(9, 0)], &[]);
    let (s, dump) = (ids[0], ids[1]);
    restrict_pool(&mut g, dump, DamageKind::PanickedPilot);
    let ev = g.damage(s, 0, 1);
    let stress = Token::Stress;
    assert_eq!(g.s.ship(s).unwrap().token_count(stress), 2);
    assert_eq!(g.cards(s), vec![down(Some(DamageKind::PanickedPilot))]);
    assert_eq!(
        ev.iter()
            .filter(|e| matches!(
                e,
                Event::TokenAdded {
                    token: Token::Stress,
                    ..
                }
            ))
            .count(),
        2
    );
    assert!(g.undo(HOST));
    assert_eq!(g.s.ship(s).unwrap().token_count(stress), 0);
    assert!(g.cards(s).is_empty());
    assert_eq!(g.hull(s), 5);
}

#[test]
fn user_damage_only_after_apply_click() {
    // USER U6 (R1, R7): obrażenia tylko przez `RollCommit(Damage)` właściciela statku; do
    // ujawnienia rzutu nic się nie zmienia; cudzy statek = `NotOwner`, zły zakres = opis.
    let (mut g, ids) = table(&[hull_card(3, 1)], &[hull_card(3, 0)]);
    let (s, enemy) = (ids[0], ids[1]);
    let ships = g.s.ships.clone();
    let seed_a = secret(77);
    let roll = g.s.next_roll;
    let spec = RollSpec::Damage {
        ship: s,
        hits: 2,
        crits: 0,
    };
    let a = g.sec[0].commit_roll(spec, seed_a);
    g.ok(HOST, a);
    assert_eq!(g.s.ships, ships);
    g.ok(GUEST, contribute(roll, secret(78)));
    assert_eq!(g.s.ships, ships);
    g.ok(HOST, Action::RollReveal { roll, seed_a });
    assert_eq!(g.hull(s), 2);
    assert_eq!(g.s.ship(s).unwrap().counter(Counter::Shields), 0);

    let bad = |ship, hits, crits| Action::RollCommit {
        spec: RollSpec::Damage { ship, hits, crits },
        commit: [1; 32],
    };
    assert_eq!(g.err(HOST, bad(enemy, 1, 0)), ActionError::NotOwner(enemy));
    assert_eq!(g.err(HOST, bad(s, 0, 0)), ActionError::InvalidRollSpec);
    assert_eq!(g.err(HOST, bad(s, 9, 8)), ActionError::InvalidRollSpec);
    let expose = |ship| Action::RollCommit {
        spec: RollSpec::ExposeDamage { ship },
        commit: [1; 32],
    };
    assert_eq!(
        g.err(GUEST, expose(enemy)),
        ActionError::NoFacedownDamage { ship: enemy }
    );
    assert_eq!(g.err(GUEST, expose(s)), ActionError::NotOwner(s));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_expose_damage_picks_random_facedown_card() {
    // FlyCasual: Damage.cs:85-117 (DMG-7): losowa karta spośród zakrytych; karta bez
    // tożsamości dostaje ją z puli; odkryte karty nie są losowane. `Undo` zakrywa z powrotem.
    let (mut g, ids) = table(&[hull_card(20, 0), hull_card(9, 0)], &[]);
    let (s, dump) = (ids[0], ids[1]);
    g.damage(s, 6, 0);
    restrict_pool(&mut g, dump, DamageKind::StructuralDamage);
    // Karta 0 odkryta (kryt z puli): nie bierze udziału w losowaniu.
    g.ship_card_faceup(s, 0, DamageKind::StructuralDamage);
    let before = g.cards(s);
    let mut picked = std::collections::BTreeSet::new();
    for _ in 0..16 {
        let ev = g.fair_roll(HOST, RollSpec::ExposeDamage { ship: s });
        let Some(Event::DamageCardExposed {
            card: Some(i),
            kind: Some(DamageKind::StructuralDamage),
            ..
        }) = ev.first()
        else {
            panic!("{ev:?}");
        };
        let i = usize::from(*i);
        assert_ne!(i, 0);
        let after = g.cards(s);
        for (j, c) in after.iter().enumerate() {
            if j == i {
                assert!(c.faceup && c.kind == Some(DamageKind::StructuralDamage));
            } else {
                assert_eq!(*c, before[j]);
            }
        }
        picked.insert(i);
        assert!(g.undo(HOST));
        assert_eq!(g.cards(s), before);
    }
    assert!(picked.len() >= 3, "{picked:?}");
}

#[test]
fn fc_expose_known_direct_hit_acts_again() {
    // DMG-7 + DMG-4: odkryta zakryta karta o znanej tożsamości działa jak przy rozdaniu.
    let (mut g, ids) = table(&[hull_card(9, 0), hull_card(9, 0)], &[]);
    let (s, dump) = (ids[0], ids[1]);
    restrict_pool(&mut g, dump, DamageKind::DirectHit);
    g.damage(s, 0, 1);
    // Zakryty Direct Hit! i zakryta karta bez tożsamości z jego trafienia; odkrywamy aż do
    // trafienia w Direct Hit! (losowanie, więc pętla z cofaniem).
    for _ in 0..16 {
        let ev = g.fair_roll(HOST, RollSpec::ExposeDamage { ship: s });
        if let Some(Event::DamageCardExposed { card: Some(0), .. }) = ev.first() {
            assert_eq!(g.cards(s).len(), 3);
            assert_eq!(g.cards(s)[0], down(Some(DamageKind::DirectHit)));
            assert_eq!(g.hull(s), 6);
            return;
        }
        assert!(g.undo(HOST));
    }
    panic!("Direct Hit! nie został wylosowany w 16 próbach");
}

impl G {
    /// Karta `i` statku odkryta z tożsamością (stan ustawiony wprost).
    fn ship_card_faceup(&mut self, ship: ObjectId, i: usize, kind: DamageKind) {
        let s = self.s.ships.get_mut(&ship).unwrap();
        s.damage[i] = DamageCard {
            kind: Some(kind),
            faceup: true,
        };
        self.s.validate().unwrap();
    }
}

#[test]
fn fc_repair_damage_card() {
    // R8 ("Action: Repair this card", klasa (c)): odkryta -> zakryta, zakryta -> zdjęta
    // i kadłub +1 (nie ponad kartę); tylko właściciel; `Undo` przywraca.
    let (mut g, ids) = table(&[hull_card(4, 0), hull_card(9, 0)], &[hull_card(3, 0)]);
    let (s, dump, enemy) = (ids[0], ids[1], ids[2]);
    restrict_pool(&mut g, dump, DamageKind::WeaponsFailure);
    g.damage(s, 1, 1);
    let wf = Some(DamageKind::WeaponsFailure);
    assert_eq!(g.hull(s), 2);
    let repair = |card| Action::RepairDamage { ship: s, card };
    assert_eq!(g.err(GUEST, repair(0)), ActionError::NotOwner(s));
    assert_eq!(
        g.err(HOST, repair(2)),
        ActionError::UnknownDamageCard { ship: s, card: 2 }
    );
    let ev = g.ok(HOST, repair(1));
    assert!(matches!(
        ev[0],
        Event::DamageRepaired {
            card: 1,
            discarded: false,
            ..
        }
    ));
    assert_eq!(g.cards(s), vec![down(None), down(wf)]);
    assert_eq!(g.hull(s), 2);
    g.ok(HOST, repair(1));
    assert_eq!(g.cards(s), vec![down(None)]);
    assert_eq!(g.hull(s), 3);
    g.ok(HOST, repair(0));
    assert!(g.cards(s).is_empty());
    assert_eq!(g.hull(s), 4);
    // Cofnięcie trzech napraw po kolei.
    for _ in 0..3 {
        assert!(g.undo(HOST));
    }
    assert_eq!(
        g.cards(s),
        vec![
            down(None),
            DamageCard {
                kind: wf,
                faceup: true
            }
        ]
    );
    assert_eq!(g.hull(s), 2);
    // Pełny kadłub (ustawiony ręcznie) nie rośnie ponad kartę.
    g.set(s, Counter::Hull, 4);
    g.ok(HOST, repair(0));
    assert_eq!(g.hull(s), 4);
    let _ = enemy;
}

#[test]
fn damage_pool_returns_cards_of_removed_ship() {
    // R8: karty statku zdjętego ze stołu wracają do puli (statku nie ma w `state.ships`).
    let (mut g, ids) = table(&[hull_card(5, 0), hull_card(9, 0)], &[]);
    let (s, dump) = (ids[0], ids[1]);
    restrict_pool(&mut g, dump, DamageKind::FuelLeak);
    g.set(dump, Counter::Hull, 0);
    assert!(g.s.ship(dump).is_none());
    assert_eq!(
        rules::damage_pool(&g.s, HOST),
        DamageKind::ALL.map(DamageKind::copies)
    );
    assert!(g.undo(HOST));
    assert_eq!(
        rules::damage_pool(&g.s, HOST)[DamageKind::FuelLeak.index()],
        4
    );
    assert_eq!(rules::damage_pool(&g.s, HOST).iter().sum::<u8>(), 4);
    let _ = s;
}

#[test]
fn damage_replay_undo_and_save() {
    // R11: skutki ujawnienia (tarcze, kadłub, karty, żetony, zdjęcie statku) w wpisie rzutu;
    // odtworzenie logu i zapis dają ten sam hash; cofnięcie wszystkich wpisów przywraca start.
    // Kadłub `a` z zapasem: od 12b.5 Hull Breach i Fuel Leak mogą dołożyć karty.
    let (mut g, ids) = table(&[hull_card(12, 2), hull_card(2, 0)], &[hull_card(4, 1)]);
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    let start = g.s.clone();
    g.damage(a, 3, 3);
    g.damage(c, 1, 2);
    if g.cards(a).iter().any(|x| !x.faceup) {
        g.fair_roll(HOST, RollSpec::ExposeDamage { ship: a });
    }
    if !g.cards(a).is_empty() {
        g.ok(HOST, Action::RepairDamage { ship: a, card: 0 });
    }
    g.damage(b, 1, 1);
    assert!(g.s.ship(b).is_none());
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
    let save = SaveFile::new(GameState::new(GAME), g.log.clone());
    let back = SaveFile::from_bytes(&save.to_bytes()).unwrap();
    assert_eq!(state_hash(&back.restore().unwrap()), state_hash(&g.s));
    // Od najnowszego wpisu obu graczy (krok P.13.5: odkryta karta uszkodzeń z programem, np.
    // Console Fire, włącza silnik zdolności, którego migawka wymaga cofania w kolejności logu).
    loop {
        let top = |g: &G, p: usize| {
            g.s.players[p]
                .undo
                .last()
                .map(|e| e.seq)
                .filter(|s| *s > start.seq)
        };
        let (h, x) = (top(&g, 0), top(&g, 1));
        if h.is_none() && x.is_none() {
            break;
        }
        assert!(g.undo(if h > x { HOST } else { GUEST }));
    }
    assert_eq!(g.s.ships, start.ships);
    assert_eq!(g.s.roll_results, start.roll_results);
}

#[test]
fn user_damage_reveal_window_freezes_inputs() {
    // Poprawka po recenzji 12b.1-12b.3: skutki rzutu obrażeń liczą się przy ujawnieniu, a po
    // wkładzie rzucający zna wynik (host-sekwencer widzi też ujawnienie gościa wcześniej). Do
    // ujawnienia nikt nie zmienia wejścia: naprawa, tarcze, cofanie, inne akcje = `RollPending`;
    // wkład, ujawnienie i czat przechodzą.
    let (mut g, ids) = table(&[hull_card(5, 1), hull_card(9, 0)], &[hull_card(3, 0)]);
    let (s, other, enemy) = (ids[0], ids[1], ids[2]);
    g.damage(s, 1, 1);
    assert_eq!(g.cards(s).len(), 1);
    let (n, seed_a) = (g.s.next_roll, secret(4242));
    let spec = RollSpec::Damage {
        ship: s,
        hits: 0,
        crits: 1,
    };
    let c = g.sec[0].commit_roll(spec, seed_a);
    g.ok(HOST, c);
    // Drugi rzut obrażeń naraz (dowolnego gracza) czeka na pierwszy.
    let other_dmg = g.sec[1].commit_roll(
        RollSpec::Damage {
            ship: enemy,
            hits: 1,
            crits: 0,
        },
        secret(4343),
    );
    assert_eq!(g.err(GUEST, other_dmg), ActionError::RollPending(n));
    g.ok(GUEST, contribute(n, secret(4444)));
    let blocked = [
        (HOST, Action::RepairDamage { ship: s, card: 0 }),
        (
            HOST,
            Action::SetCounter {
                ship: s,
                counter: Counter::Shields,
                value: 3,
            },
        ),
        (HOST, Action::Undo),
        (GUEST, Action::Undo),
        (
            GUEST,
            Action::SetCounter {
                ship: s,
                counter: Counter::Shields,
                value: 0,
            },
        ),
        (
            HOST,
            Action::AddToken {
                ship: other,
                token: Token::Focus,
            },
        ),
    ];
    for (who, a) in blocked {
        assert_eq!(g.err(who, a), ActionError::RollPending(n));
    }
    g.ok(GUEST, Action::Chat { text: "gg".into() });
    g.ok(HOST, Action::RollReveal { roll: n, seed_a });
    // Po ujawnieniu wszystko wolne: naprawa i cofnięcie.
    g.ok(HOST, Action::RepairDamage { ship: s, card: 0 });
    assert!(g.undo(HOST));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn user_damage_roll_undone_before_contribution() {
    // Przed wkładem nic nie wiadomo: rzucający cofa "Apply damage" jak każdy rzut w toku.
    let (mut g, ids) = table(&[hull_card(5, 0)], &[]);
    let s = ids[0];
    let c = g.sec[0].commit_roll(
        RollSpec::Damage {
            ship: s,
            hits: 1,
            crits: 0,
        },
        secret(2),
    );
    g.ok(HOST, c);
    assert!(g.undo(HOST));
    assert!(g.s.rolls.is_empty());
}
