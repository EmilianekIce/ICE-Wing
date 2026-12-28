//! Testy kroku 12b.4: broń specjalna z kosztem i wymaganiem (LEG-3; PLAN.md 12b R9), skutek
//! trafienia `OnHit` (RR ION, TRACTOR, JAM) i ograniczenia wieżyczki ze zdolności statku
//! (TIE/sf "Heavy Weapon Turret", TIE/rb "Rotating Cannons", RZ-2 "Refined Gyrostabilizers").
//! Zasada przekrojowa (Bramka UI.1): klik w kartę broni = `Engage` z tą bronią; odmowa niesie
//! czytelny powód (`RuleError`). Pomocniki z `combat_tests.rs`.

use super::*;
use crate::fair::contribute;
use crate::rules::TurretFacing;
use crate::squad::{AttackReq, CardAttack, OnHit, UpgradeCard};

const NONE: AttackReq = AttackReq {
    lock: false,
    focus: false,
    calculate: false,
};
const LOCK: AttackReq = AttackReq { lock: true, ..NONE };

/// Karta broni specjalnej: klucz, slot, łuk, wartość, zasięg, ładunki, wymaganie, koszt
/// i skutek trafienia (jak po imporcie z tekstu karty).
#[allow(clippy::too_many_arguments)]
fn weapon_card(
    xws: &str,
    slot: &str,
    arc: &str,
    value: u8,
    (min_range, max_range): (u8, u8),
    charges: u16,
    requires: AttackReq,
    charge_cost: u8,
    on_hit: OnHit,
) -> UpgradeCard {
    UpgradeCard {
        illicit_options: Vec::new(),
        card: CardRef {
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
        attack: Some(CardAttack {
            arc: arc.into(),
            value,
            min_range,
            max_range,
            ordnance: true,
            requires,
            charge_cost,
            on_hit,
        }),
    }
}

/// Proton Torpedoes: `Attack ([Lock]): Spend 1 [Charge].`, 2 ładunki, zasięg 2-3.
fn torpedoes() -> UpgradeCard {
    weapon_card(
        "protontorpedoes",
        "Torpedo",
        "Front Arc",
        4,
        (2, 3),
        2,
        LOCK,
        1,
        OnHit::Damage,
    )
}

/// Pilot z inicjatywą 5 (atak 3, zwrotność 2, kadłub 9) z bronią `upgrades`.
fn armed(upgrades: Vec<UpgradeCard>) -> ShipCard {
    let mut c = pilot(5, 3, 2, 9);
    c.upgrades = upgrades;
    c
}

fn fire(ship: ObjectId, target: ObjectId, card: u8) -> Action {
    Action::Engage {
        ship,
        target,
        weapon: Weapon::Card { card },
    }
}

fn charges(g: &G, ship: ObjectId, card: u8) -> u16 {
    g.cnt(ship, Counter::UpgradeCharges(card))
}

#[test]
fn fc_weapon_requires_lock_on_defender() {
    // LEG-3 (FlyCasual `GenericSpecialWeapon`), RR ATTACK "Declare Target": wymaganie
    // `[Lock]` = namierzenie na obrońcę; namierzenie na inny statek nie wystarcza, a żeton
    // wymagania nie jest wydawany. Nagłówek z kilkoma żetonami: wystarczy jeden.
    let pods = weapon_card(
        "multimissilepods",
        "Missile",
        "Full Front Arc",
        2,
        (1, 2),
        5,
        AttackReq {
            calculate: true,
            lock: true,
            ..NONE
        },
        1,
        OnHit::Damage,
    );
    let (mut g, ids) = battle(
        &[(armed(vec![torpedoes(), pods]), at(0, 0, 0))],
        &[
            (pilot(4, 3, 2, 9), at(0, 200, 180)),
            (pilot(4, 3, 2, 9), at(70, 230, 180)),
        ],
    );
    let (h, x, y) = (ids[0], ids[1], ids[2]);
    let need = |target| RuleError::WeaponRequirement {
        ship: h,
        target,
        need: LOCK,
    };
    assert_eq!(g.rule(HOST, fire(h, x, 0)), need(x));
    g.give(h, Token::Lock { target: y }, 1);
    assert_eq!(g.rule(HOST, fire(h, x, 0)), need(x));
    // Broń główna nie ma wymagań.
    assert!(rules::declare(&g.s, h, x, Weapon::default()).is_ok_and(|d| d.is_some()));
    // Namierzenie na `y` pozwala strzelić do `y`.
    assert!(rules::declare(&g.s, h, y, Weapon::Card { card: 0 }).is_ok_and(|d| d.is_some()));
    // `[Calculate] or [Lock]`: wystarczy kalkulacja.
    let pods_at_x = |g: &G| rules::declare(&g.s, h, x, Weapon::Card { card: 1 });
    assert!(matches!(
        pods_at_x(&g),
        Err(RuleError::WeaponRequirement { need, .. }) if need.calculate && need.lock
    ));
    g.give(h, Token::Calculate, 1);
    assert!(pods_at_x(&g).is_ok_and(|d| d.is_some()));
    // Namierzenie na obrońcę: atak rusza, żeton zostaje.
    g.give(h, Token::Lock { target: x }, 1);
    g.ok(HOST, fire(h, x, 0));
    assert_eq!(g.attack().weapon, Weapon::Card { card: 0 });
    assert_eq!(g.tok(h, Token::Lock { target: x }), 1);
    assert_eq!(g.tok(h, Token::Calculate), 1);
}

#[test]
fn fc_weapon_charge_spent_at_declaration() {
    // R9: koszt w ładunkach karty schodzi przy deklaracji (`Engage`, ten sam wpis); `Undo`
    // `Engage` go zwraca, ale nie pod rzutem kości ataku po wkładzie przeciwnika.
    let (mut g, ids) = battle(
        &[(armed(vec![torpedoes()]), at(0, 0, 0))],
        &[(pilot(4, 3, 2, 9), at(0, 200, 180))],
    );
    let (h, x) = (ids[0], ids[1]);
    g.give(h, Token::Lock { target: x }, 1);
    assert_eq!(charges(&g, h, 0), 2);
    let ev = g.ok(HOST, fire(h, x, 0));
    assert!(ev.contains(&Event::CounterChanged {
        ship: h,
        counter: Counter::UpgradeCharges(0),
        from: 2,
        to: 1,
    }));
    assert_eq!(charges(&g, h, 0), 1);
    assert!(g.undo(HOST));
    assert_eq!(charges(&g, h, 0), 2);
    assert!(g.s.attack.is_none());
    assert!(!g.s.ship(h).unwrap().engaged);

    g.ok(HOST, fire(h, x, 0));
    assert_eq!(charges(&g, h, 0), 1);
    // Rzut kości ataku z wkładem gościa: ani rzut, ani `Engage` nie dają się cofnąć.
    let count = rules::attack_dice(&g.s);
    assert_eq!(count, 4);
    let seed_a = [0x12; 32];
    let roll = g.s.next_roll;
    let a = g.sec[0].commit_roll(RollSpec::Attack { count }, seed_a);
    g.ok(HOST, a);
    g.ok(GUEST, contribute(roll, [0x34; 32]));
    assert!(!g.undo(HOST));
    assert!(!g.undo(HOST));
    assert_eq!(charges(&g, h, 0), 1);
    assert!(g.s.attack.is_some());
    g.ok(HOST, Action::RollReveal { roll, seed_a });
    g.resolve_attack(false);
    assert_eq!(charges(&g, h, 0), 1);
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn fc_weapon_no_charges_rejected() {
    // R9: karta z mniejszą liczbą ładunków niż koszt nie strzela (`CannotPayWeapon`); stan bez
    // zmian, broń główna dalej dostępna. Proton Cannons: `Attack: Spend 2 [Charge].`
    let cannons = weapon_card(
        "protoncannons",
        "Cannon",
        "Bullseye Arc",
        4,
        (2, 3),
        2,
        NONE,
        2,
        OnHit::Damage,
    );
    let (mut g, ids) = battle(
        &[(armed(vec![cannons]), at(0, 0, 0))],
        &[(pilot(4, 3, 2, 9), at(0, 200, 180))],
    );
    let (h, x) = (ids[0], ids[1]);
    assert!(rules::declare(&g.s, h, x, Weapon::Card { card: 0 }).is_ok_and(|d| d.is_some()));
    g.set(h, Counter::UpgradeCharges(0), 1);
    assert_eq!(
        g.rule(HOST, fire(h, x, 0)),
        RuleError::CannotPayWeapon { ship: h, cost: 2 }
    );
    g.set(h, Counter::UpgradeCharges(0), 0);
    assert_eq!(
        g.rule(HOST, fire(h, x, 0)),
        RuleError::CannotPayWeapon { ship: h, cost: 2 }
    );
    g.ok(HOST, engage(h, x));
    assert_eq!(g.attack().weapon, Weapon::default());
}

#[test]
fn xwa_ion_weapon_one_damage_rest_ion() {
    // RR ION, tekst Ion Cannon: "If this attack hits, spend 1 [Hit] or [Critical Hit] result to
    // cause the defender to suffer 1 [Hit] damage. All remaining [Hit]/[Critical Hit] results
    // inflict ion tokens instead of damage." Wynik porównania liczy rdzeń (obrońca nie poda
    // innych liczb), żetony nakłada ujawnienie rzutu obrażeń.
    let ion = weapon_card(
        "ioncannon",
        "Cannon",
        "Front Arc",
        3,
        (1, 3),
        0,
        NONE,
        0,
        OnHit::Ion,
    );
    let (mut g, ids) = battle(
        &[(armed(vec![ion]), at(0, 0, 0))],
        &[(pilot(4, 3, 2, 9), at(0, 200, 180))],
    );
    let (h, x) = (ids[0], ids[1]);
    g.ok(HOST, fire(h, x, 0));
    let atk = g.attack_roll_with(&[Hit, Hit, Crit]);
    g.defense_roll_with(&[Blank, Blank]);
    let def = g.attack().defense_roll.unwrap();
    let r = |g: &G| {
        let r = rules::outcome(&g.s).unwrap();
        (r.hits, r.crits, r.tokens)
    };
    assert_eq!(r(&g), (1, 0, Some((Token::Ion, 2))));
    // Jedno trafienie po anulowaniu: samo obrażenie, bez żetonów; pudło: nic.
    g.set_faces(def, &[Evade, Evade]);
    assert_eq!(r(&g), (1, 0, None));
    g.set_faces(atk, &[Hit, Blank, Blank]);
    g.set_faces(def, &[Evade, Blank]);
    assert_eq!(r(&g), (0, 0, None));
    g.set_faces(atk, &[Hit, Hit, Crit]);
    g.set_faces(def, &[Blank, Blank]);
    g.neutralize();
    assert_eq!(
        g.rule(
            GUEST,
            commit(RollSpec::Damage {
                ship: x,
                hits: 2,
                crits: 1
            })
        ),
        RuleError::DamageMismatch { hits: 1, crits: 0 }
    );
    let ev = g.attack_step(false);
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::AttackFinished {
            result: AttackResult {
                hits: 1,
                crits: 0,
                tokens: Some((Token::Ion, 2)),
                ..
            },
            ..
        }
    )));
    assert_eq!(g.cnt(x, Counter::Hull), 8);
    assert_eq!(g.s.ship(x).unwrap().damage.len(), 1);
    assert!(!g.s.ship(x).unwrap().damage[0].faceup);
    assert_eq!(g.tok(x, Token::Ion), 2);
    assert!(rules::ionized(g.s.ship(x).unwrap()));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn xwa_tractor_weapon_tokens_only() {
    // RR TRACTOR/JAM, teksty Tractor Beam i Jamming Beam: "all [Hit]/[Critical Hit] results
    // inflict tractor (jam) tokens instead of damage" - żadnych obrażeń, każdy wynik to żeton.
    for (xws, on_hit, token) in [
        ("tractorbeam", OnHit::Tractor, Token::Tractor),
        ("jammingbeam", OnHit::Jam, Token::Jam),
    ] {
        let beam = weapon_card(xws, "Cannon", "Front Arc", 3, (1, 3), 0, NONE, 0, on_hit);
        let (mut g, ids) = battle(
            &[(armed(vec![beam]), at(0, 0, 0))],
            &[(pilot(4, 3, 2, 9), at(0, 200, 180))],
        );
        let (h, x) = (ids[0], ids[1]);
        g.ok(HOST, fire(h, x, 0));
        g.attack_roll_with(&[Hit, Crit, Focus]);
        g.defense_roll_with(&[Blank, Blank]);
        let r = rules::outcome(&g.s).unwrap();
        assert_eq!(
            (r.hits, r.crits, r.tokens),
            (0, 0, Some((token, 2))),
            "{xws}"
        );
        g.neutralize();
        g.attack_step(false);
        assert!(g.s.attack.is_none());
        assert_eq!(g.cnt(x, Counter::Hull), 9, "{xws}");
        assert!(g.s.ship(x).unwrap().damage.is_empty(), "{xws}");
        assert_eq!(g.tok(x, token), 2, "{xws}");
        if token == Token::Tractor {
            // Oba trafienia jednocześnie, tylko jeden wybór i to dla strzelającego.
            g.err(GUEST, tractor_choice(0));
            g.ok(HOST, tractor_choice(0));
            assert!(!g.s.abilities.busy());
            assert!(g.undo(HOST));
        }
        // Cofnięcie rzutu obrażeń zdejmuje żetony.
        assert!(g.undo(GUEST));
        assert_eq!(g.tok(x, token), 0, "{xws}");
        assert_eq!(g.step(), AttackStep::DefenderAfterNeutralize);
    }
}

/// Karta statku z wieżyczką główną (`Single Turret Arc`), z ograniczeniem przód/tył albo bez.
fn turret_ship(front_rear: bool) -> ShipCard {
    let mut c = pilot(5, 2, 2, 9);
    c.attacks[0].arc = "Single Turret Arc".into();
    c.turret_front_rear = front_rear;
    c
}

#[test]
fn xwa_veteran_gunner_selects_dorsal_only_after_the_primary() {
    let mut gunner = upgrade("veteranturretgunner", 0, 0, false);
    gunner.slot = "Gunner".into();
    gunner.program = ron::from_str(
        r#"(abilities: [(label: "Bonus turret attack", when: Event(AttackEnd, This),
            cond: Attack(weapon: Primary),
            steps: [BonusAttack(who: This, weapon: Any, arc: Some(Turret), fresh: Arc)])])"#,
    )
    .unwrap();
    let mut dorsal = weapon_card(
        "dorsalturret",
        "Turret",
        "Single Turret Arc",
        2,
        (1, 2),
        0,
        NONE,
        0,
        OnHit::Damage,
    );
    dorsal.attack.as_mut().unwrap().ordnance = false;
    let mut attacker = armed(vec![dorsal, gunner]);
    attacker.size = BaseSize::Medium;
    let (mut g, ship, target) = duel_at_range_2(attacker, pilot(4, 3, 2, 9));
    let bonus = |g: &G| rules::ability::only_bonus_weapon(&g.s, ship);
    g.ok(HOST, engage(ship, target));
    g.resolve_attack(true);
    assert_eq!(bonus(&g), None);
    g.ok(
        HOST,
        Action::UseCardAbility {
            ship,
            card: CardSlot::Upgrade(1),
            ability: 0,
        },
    );
    // Wskaźnik wieżyczki jest skierowany do przodu, ale to osobny łuk.
    assert_eq!(bonus(&g), Some(Weapon::Card { card: 0 }));
    assert!(matches!(
        g.err(HOST, engage(ship, target)),
        ActionError::AbilityDenied { .. }
    ));
    g.ok(HOST, fire(ship, target, 0));
    assert!(g.attack().bonus);
    assert_eq!(rules::attack_dice(&g.s), 2);
    assert!(g.undo(HOST));
    assert_eq!(bonus(&g), Some(Weapon::Card { card: 0 }));
    assert_eq!(replay(GameState::new(GAME), &g.log).unwrap(), g.s);
}

#[test]
fn xwa_turret_front_rear_only() {
    // Zdolność statku RZ-2 / TIE/rb / TIE/sf: "You can rotate your [Single Turret Arc]
    // indicator only to your [Front Arc] or [Rear Arc]."
    let (mut g, ids) = battle(
        &[
            (turret_ship(true), at(-100, 0, 0)),
            (turret_ship(false), at(100, 0, 0)),
        ],
        &[(pilot(4, 3, 2, 9), at(0, 200, 180))],
    );
    let (r, free) = (ids[0], ids[1]);
    let rotate = |ship, facing| Action::RotateTurret { ship, facing };
    for f in [TurretFacing::Left, TurretFacing::Right] {
        assert_eq!(
            g.rule(HOST, rotate(r, f)),
            RuleError::TurretRestricted { ship: r }
        );
        g.ok(HOST, rotate(free, f));
    }
    g.ok(HOST, rotate(r, TurretFacing::Rear));
    assert_eq!(g.s.ship(r).unwrap().turret, TurretFacing::Rear);
    g.ok(HOST, rotate(r, TurretFacing::Front));
    assert_eq!(g.s.ship(r).unwrap().turret, TurretFacing::Front);
}

#[test]
fn xwa_missile_uses_turret_arc() {
    // TIE/sf "Heavy Weapon Turret": "You must treat the [Front Arc] requirement of your
    // equipped [Missile] upgrades as [Single Turret Arc]." Rakieta strzela tam, gdzie wskaźnik
    // wieżyczki; działo (inny slot) dalej tylko do przodu.
    let missile = weapon_card(
        "concussionmissiles",
        "Missile",
        "Front Arc",
        3,
        (1, 3),
        3,
        NONE,
        1,
        OnHit::Damage,
    );
    let cannon = weapon_card(
        "ioncannon",
        "Cannon",
        "Front Arc",
        3,
        (1, 3),
        0,
        NONE,
        0,
        OnHit::Ion,
    );
    let mut sf = armed(vec![missile, cannon]);
    sf.turret_slots = vec!["Missile".into()];
    let mut plain = sf.clone();
    plain.turret_slots.clear();
    let (mut g, ids) = battle(
        &[(sf, at(-60, 0, 0)), (plain, at(60, 0, 0))],
        &[(pilot(4, 3, 2, 9), at(0, -200, 0))],
    );
    let (h, p, x) = (ids[0], ids[1], ids[2]);
    let decl = |g: &G, ship, card| rules::declare(&g.s, ship, x, Weapon::Card { card });
    let not_in_arc = |ship| Err(RuleError::NotInArc { ship, target: x });
    let ship_h = g.s.ship(h).unwrap();
    assert!(rules::has_turret(ship_h));
    assert_eq!(
        rules::weapon(ship_h, Weapon::Card { card: 0 }).map(|w| w.arc),
        Some(rules::ArcKind::SingleTurret)
    );
    assert_eq!(
        rules::weapon(ship_h, Weapon::Card { card: 1 }).map(|w| w.arc),
        Some(rules::ArcKind::Front)
    );
    assert!(!rules::has_turret(g.s.ship(p).unwrap()));
    // Cel z tyłu: wskaźnik z przodu - poza łukiem; po obrocie do tyłu rakieta strzela.
    assert_eq!(decl(&g, h, 0), not_in_arc(h));
    g.ok(
        HOST,
        Action::RotateTurret {
            ship: h,
            facing: TurretFacing::Rear,
        },
    );
    assert!(decl(&g, h, 0).is_ok_and(|d| d.is_some()));
    assert_eq!(decl(&g, h, 1), not_in_arc(h));
    // Bez zdolności statku rakieta zostaje w łuku przednim.
    assert_eq!(decl(&g, p, 0), not_in_arc(p));
    g.ok(HOST, fire(h, x, 0));
    assert_eq!(charges(&g, h, 0), 2);
}

#[test]
fn xwa_hodo_uses_both_ends_of_the_double_turret_for_front_arc_ordnance() {
    let rockets = weapon_card(
        "protonrockets",
        "Missile",
        "Bullseye Arc",
        5,
        (1, 2),
        1,
        NONE,
        1,
        OnHit::Damage,
    );
    let mut hodo = armed(vec![torpedoes(), rockets]);
    hodo.attacks[0].arc = "Double Turret Arc".into();
    hodo.turret_slots = vec!["Missile".into(), "Torpedo".into()];
    let (mut g, ids) = battle(
        &[(hodo, at(0, 0, 0))],
        &[(pilot(4, 3, 2, 9), at(0, -200, 0))],
    );
    let (ship, target) = (ids[0], ids[1]);
    g.give(ship, Token::Lock { target }, 1);
    let declare = |g: &G, card| rules::declare(&g.s, ship, target, Weapon::Card { card });
    let outside = Err(RuleError::NotInArc { ship, target });
    assert!(declare(&g, 0).is_ok_and(|d| d.is_some()));
    assert_eq!(declare(&g, 1), outside);
    g.ok(
        HOST,
        Action::RotateTurret {
            ship,
            facing: TurretFacing::Left,
        },
    );
    assert_eq!(declare(&g, 0), outside);
    assert_eq!(charges(&g, ship, 0), 2);
}

#[test]
fn abil_closest_ignores_targets_without_lock_or_below_minimum_range() {
    let mut c = armed(vec![torpedoes()]);
    c.program = ron::from_str("(passives: [(hook: MustTargetClosest)])").unwrap();
    let (mut g, ids) = battle(
        &[(c, at(0, 0, 0))],
        &[
            (pilot(4, 3, 2, 9), at(0, 100, 180)),
            (pilot(4, 3, 2, 9), at(0, 180, 180)),
            (pilot(4, 3, 2, 9), at(0, 270, 180)),
        ],
    );
    let (h, x, y, z) = (ids[0], ids[1], ids[2], ids[3]);
    for target in [x, z] {
        g.give(h, Token::Lock { target }, 1);
    }
    assert!(rules::declare(&g.s, h, z, Weapon::Card { card: 0 }).is_ok());
    g.give(h, Token::Lock { target: y }, 1);
    assert_eq!(
        g.rule(HOST, fire(h, z, 0)),
        RuleError::CloserTargetRequired { ship: h }
    );
    assert_eq!(charges(&g, h, 0), 2);
    g.ok(HOST, fire(h, y, 0));
    assert_eq!(charges(&g, h, 0), 1);
}
