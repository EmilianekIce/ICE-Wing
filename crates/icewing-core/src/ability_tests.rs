//! Testy typów programu karty (krok P.13.0): koło postcard i JSON dla próbek z
//! `crates\icewing-pack\overrides\abilities\samples.ron` oraz po jednym teście na limit.

use std::collections::BTreeMap;

use super::*;
use crate::squad::{CardRef, ShipCard, Squad};

const SAMPLES: &str = include_str!("../../icewing-pack/overrides/abilities/samples.ron");

/// Kształt pliku źródłowego (pełne sprawdzenie pliku robi `icewing-pack`).
#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct File {
    pilots: BTreeMap<String, SpecEntry>,
    ship_abilities: BTreeMap<String, SpecEntry>,
    upgrades: BTreeMap<String, SpecEntry>,
    conditions: BTreeMap<String, SpecEntry>,
    devices: BTreeMap<String, SpecEntry>,
}

fn samples() -> Vec<(String, SpecEntry)> {
    let f: File = ron::from_str(SAMPLES).unwrap_or_else(|e| panic!("samples.ron: {e}"));
    [
        ("pilots", f.pilots),
        ("ship_abilities", f.ship_abilities),
        ("upgrades", f.upgrades),
        ("conditions", f.conditions),
        ("devices", f.devices),
    ]
    .into_iter()
    .flat_map(|(s, m)| m.into_iter().map(move |(k, v)| (format!("{s}.{k}"), v)))
    .collect()
}

#[test]
fn ability_samples_roundtrip_postcard_and_json() {
    let all = samples();
    // 69 wpisów próbek (29 wierszy tabel P-D14 pkt 12 i 13, `captainphasma` z P.13.1 i 19 kart
    // kości i ataku z P.13.3), w tym dwa `Same`.
    assert_eq!(all.len(), 69, "próbek {}", all.len());
    let mut programs = 0;
    for (key, entry) in &all {
        if let SpecEntry::Program(p) = entry {
            p.check().unwrap_or_else(|e| panic!("{key}: {e}"));
            assert!(!p.is_empty(), "{key}: pusty program");
            programs += 1;
            let bytes = postcard::to_allocvec(p).unwrap();
            let back: CardProgram = postcard::from_bytes(&bytes).unwrap();
            assert_eq!(&back, p, "{key}: postcard");
        }
        let json = serde_json::to_string(entry).unwrap();
        let back: SpecEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(&back, entry, "{key}: JSON");
        let bytes = postcard::to_allocvec(entry).unwrap();
        let back: SpecEntry = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(&back, entry, "{key}: postcard wpisu");
    }
    assert_eq!(programs, 67, "programów {programs}");
}

fn card() -> ShipCard {
    let r = |xws: &str| CardRef {
        xws: xws.into(),
        name: format!("Card {xws}"),
    };
    ShipCard {
        pilot: r("pilot"),
        ship: r("t65xwing"),
        faction: "rebelalliance".into(),
        size: crate::geometry::BaseSize::Small,
        initiative: 2,
        points: 4,
        loadout: 0,
        limited: 0,
        attacks: Vec::new(),
        agility: 2,
        hull: 3,
        shields: 0,
        charges: 0,
        force: 0,
        dial: Vec::new(),
        upgrades: Vec::new(),
        charge_recover: 0,
        force_recover: 0,
        turret_front_rear: false,
        turret_slots: Vec::new(),
        program: CardProgram::default(),
        bar: Default::default(),
        ship_program: CardProgram::default(),
        ship_ability_name: None,
        droid: false,
    }
}

fn sample_program(key: &str) -> CardProgram {
    match samples().into_iter().find(|(k, _)| k == key) {
        Some((_, SpecEntry::Program(p))) => p,
        _ => panic!("brak programu {key}"),
    }
}

/// Program na karcie statku przechodzi przez postcard razem ze statkiem (pole stanu) i
/// `Squad::check` sprawdza programy pilota, statku, ulepszeń i kart dodatkowych.
#[test]
fn ability_program_in_squad() {
    let mut c = card();
    c.program = sample_program("pilots.garvendreis-t65xwing");
    c.ship_program = sample_program("upgrades.r2astromech");
    let squad = Squad {
        name: String::new(),
        faction: "rebelalliance".into(),
        points_set: String::new(),
        points: 4,
        ships: vec![c],
        extras: vec![ExtraCard {
            xws: "fearfulprey".into(),
            name: "Fearful Prey".into(),
            kind: ExtraKind::Condition,
            program: CardProgram::default(),
        }],
    };
    squad.check().unwrap();
    let bytes = postcard::to_allocvec(&squad).unwrap();
    let back: Squad = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(back, squad);

    let mut bad_squad = squad.clone();
    bad_squad.ships[0].program.abilities[0].label = String::new();
    assert!(bad_squad.check().is_err());
    let mut bad_extra = squad.clone();
    bad_extra.extras[0].program = too_many_abilities();
    assert!(bad_extra.check().is_err());
}

/// Stare skrypty RON i JSON bez nowych pól nadal się wczytują (`serde(default)`).
#[test]
fn ability_fields_default_in_text_formats() {
    let mut v = serde_json::to_value(card()).unwrap();
    let o = v.as_object_mut().unwrap();
    o.remove("program");
    o.remove("ship_program");
    let back: ShipCard = serde_json::from_value(v).unwrap();
    assert_eq!(back, card());
}

fn ability(steps: Vec<Step>) -> AbilitySpec {
    AbilitySpec {
        label: "Test".into(),
        when: When::Setup,
        mode: Mode::May,
        limit: Limit::PerMoment,
        cond: Cond::True,
        targets: Vec::new(),
        cost: Vec::new(),
        steps,
    }
}

fn program(a: AbilitySpec) -> CardProgram {
    CardProgram {
        abilities: vec![a],
        passives: Vec::new(),
    }
}

fn gain() -> Step {
    Step::Gain(ShipRef::This, TokenType::Focus, Num::N(1))
}

fn too_many_abilities() -> CardProgram {
    CardProgram {
        abilities: vec![ability(vec![gain()]); MAX_ABILITIES + 1],
        passives: Vec::new(),
    }
}

fn err(p: &CardProgram) -> String {
    p.check().expect_err("program powinien być odrzucony").0
}

#[test]
fn ability_limit_abilities() {
    let mut p = too_many_abilities();
    assert!(err(&p).contains("zdolności"));
    p.abilities.pop();
    p.check().unwrap();
}

#[test]
fn ability_limit_passives() {
    let passive = Passive {
        hook: Hook::AttackDice,
        cond: Cond::True,
        value: 1,
        on: Subject::This,
        per: None,
    };
    let mut p = CardProgram {
        abilities: Vec::new(),
        passives: vec![passive; MAX_PASSIVES + 1],
    };
    assert!(err(&p).contains("biernych"));
    p.passives.pop();
    p.check().unwrap();
}

#[test]
fn ability_limit_steps_per_list() {
    let mut p = program(ability(vec![gain(); MAX_LIST + 1]));
    assert!(err(&p).contains("kroków"));
    p.abilities[0].steps.pop();
    p.check().unwrap();
}

#[test]
fn ability_limit_depth() {
    // Lista główna ma głębokość 1; każde `If` dokłada poziom.
    let nest = |levels: usize| {
        let mut s = vec![gain()];
        for _ in 0..levels {
            s = vec![Step::If(Cond::True, s, Vec::new())];
        }
        program(ability(s))
    };
    nest(MAX_DEPTH - 1).check().unwrap();
    assert!(err(&nest(MAX_DEPTH)).contains("zagnieżdżone"));
}

#[test]
fn ability_limit_targets() {
    let mut a = ability(vec![gain()]);
    a.targets = vec![ShipSet::default(); MAX_TARGETS + 1];
    assert!(err(&program(a.clone())).contains("celów"));
    a.targets.pop();
    program(a).check().unwrap();
}

#[test]
fn ability_limit_label() {
    let mut a = ability(vec![gain()]);
    a.label = "x".repeat(MAX_LABEL_LEN + 1);
    assert!(err(&program(a.clone())).contains("etykieta"));
    a.label = "x".repeat(MAX_LABEL_LEN);
    program(a.clone()).check().unwrap();
    a.label = "a\nb".into();
    assert!(err(&program(a)).contains("etykieta"));
}

#[test]
fn ability_limit_expression_depth() {
    let nest = |levels: usize| {
        let mut c = Cond::True;
        for _ in 0..levels {
            c = Cond::Not(Box::new(c));
        }
        let mut a = ability(vec![gain()]);
        a.cond = c;
        program(a)
    };
    nest(MAX_EXPR_DEPTH - 1).check().unwrap();
    assert!(err(&nest(MAX_EXPR_DEPTH)).contains("wyrażenie"));
}

#[test]
fn ability_limit_cost_list() {
    let mut a = ability(vec![gain()]);
    a.cost = vec![Cost::Charge(1); MAX_LIST + 1];
    assert!(err(&program(a.clone())).contains("koszt"));
    a.cost.pop();
    program(a).check().unwrap();
}

#[test]
fn ability_limit_extras() {
    let mut c = card();
    c.program = CardProgram::default();
    let extra = ExtraCard {
        xws: "fearfulprey".into(),
        name: "Fearful Prey".into(),
        kind: ExtraKind::Condition,
        program: CardProgram::default(),
    };
    let mut squad = Squad {
        name: String::new(),
        faction: "rebelalliance".into(),
        points_set: String::new(),
        points: 4,
        ships: vec![c],
        extras: vec![extra; MAX_EXTRAS + 1],
    };
    assert!(squad.check().is_err());
    squad.extras.pop();
    squad.check().unwrap();
}

#[test]
fn ability_rejects_bad_references_and_ranges() {
    // `Target(0)` bez celu.
    let p = program(ability(vec![Step::Gain(
        ShipRef::Target(0),
        TokenType::Focus,
        Num::N(1),
    )]));
    assert!(err(&p).contains("Target(0)"));
    // `ChooseShips` dodaje cel.
    let p = program(ability(vec![
        Step::ChooseShips(ShipSet::default()),
        Step::Gain(ShipRef::Target(0), TokenType::Focus, Num::N(1)),
    ]));
    p.check().unwrap();
    // Drugi cel może się odwoływać do pierwszego, pierwszy do drugiego nie.
    let mut a = ability(vec![gain()]);
    let refers = ShipSet {
        cond: Cond::Is(ShipRef::Each, ShipRef::Target(1)),
        ..ShipSet::default()
    };
    a.targets = vec![refers, ShipSet::default()];
    assert!(err(&program(a)).contains("Target(1)"));
    // Zasięg poza 0-5 i odwrócony.
    let mut a = ability(vec![gain()]);
    a.targets = vec![ShipSet {
        range: Some((0, 6)),
        ..ShipSet::default()
    }];
    assert!(err(&program(a.clone())).contains("zasięg"));
    a.targets[0].range = Some((3, 1));
    assert!(err(&program(a.clone())).contains("zasięg"));
    // Liczba celów (0, 0).
    a.targets[0].range = None;
    a.targets[0].count = (0, 0);
    assert!(err(&program(a)).contains("liczba celów"));
    // Klucz karty stanu.
    let p = program(ability(vec![Step::Condition(
        ConditionOp::Assign,
        "Fearful Prey".into(),
        ShipRef::This,
    )]));
    assert!(err(&p).contains("klucz"));
}

/// `ShipRef::Affected` tylko w regułach biernych (`cond`, `per`, zbiór `on`); nowe pola
/// rozszerzenia P-D14 pkt 13 są sprawdzane jak reszta.
#[test]
fn ability_affected_only_in_passive_and_extension_checks() {
    let aura = |cond: Cond, per: Option<Num>| CardProgram {
        abilities: Vec::new(),
        passives: vec![Passive {
            hook: Hook::DefenseDice,
            cond,
            value: -1,
            on: Subject::Enemy(ShipSet {
                range: Some((0, 0)),
                cond: Cond::Stressed(ShipRef::Affected),
                ..ShipSet::default()
            }),
            per,
        }],
    };
    aura(
        Cond::InArc {
            of: ShipRef::This,
            target: ShipRef::Affected,
            arc: ArcSel::FullFront,
        },
        Some(Num::Tokens(
            ShipRef::Affected,
            TokenSel::Kind(TokenType::Stress),
        )),
    )
    .check()
    .unwrap();
    // W zdolności (także w `Timed.per`) `Affected` jest odrzucany.
    let mut a = ability(vec![gain()]);
    a.cond = Cond::Stressed(ShipRef::Affected);
    assert!(err(&program(a)).contains("Affected"));
    let timed = Step::Timed {
        hook: Hook::AttackDice,
        value: 1,
        who: ShipRef::This,
        until: Until::EndOfAttack,
        per: Some(Num::Initiative(ShipRef::Affected)),
    };
    assert!(err(&program(ability(vec![timed]))).contains("Affected"));
    // `Target(0)` w regule biernej nie ma celu.
    assert!(err(&aura(Cond::Stressed(ShipRef::Target(0)), None)).contains("Target(0)"));
    // Zła prędkość w `Revealed`, pusty łuk w `Attack.arc` i `BonusAttack.arc`.
    let mut a = ability(vec![gain()]);
    a.cond = Cond::Revealed {
        who: ShipRef::This,
        color: None,
        bearing: None,
        speed: Some((3, 1)),
        advanced: None,
    };
    assert!(err(&program(a)).contains("prędkość"));
    let mut a = ability(vec![gain()]);
    a.cond = Cond::Attack {
        weapon: WeaponSel::Any,
        range: None,
        bullseye: None,
        obstructed: None,
        hit: None,
        faceup_dealt: None,
        arc: Some(ArcSel::AnyOf(Vec::new())),
        attacker_modified: None,
        card_dealt: None,
    };
    assert!(err(&program(a)).contains("AnyOf"));
    let bonus = Step::BonusAttack {
        who: ShipRef::This,
        weapon: WeaponSel::Any,
        target: None,
        arc: Some(ArcSel::AnyOf(Vec::new())),
        fresh: Fresh::Arc,
    };
    assert!(err(&program(ability(vec![bonus]))).contains("AnyOf"));
    // Liczby kości jako `Num`: odwołanie do nieistniejącego celu.
    let change = Step::DiceChange {
        from: DieFace::Focus,
        to: DieFace::Hit,
        count: Num::Tokens(ShipRef::Target(0), TokenSel::Kind(TokenType::Focus)),
    };
    assert!(err(&program(ability(vec![change]))).contains("Target(0)"));
}
