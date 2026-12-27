//! Testy importu XWS i eskadry na stole (`cargo test -p icewing-core xws`).
//!
//! Fikstury w `tests\fixtures\xws\` mają format eksportu YASB i Launch Bay Next (nazwy eskadr
//! wymyślone, klucze kart prawdziwe). Katalog kart w testach jest syntetyczny: liczby są
//! wymyślone, liczy się tylko to, które klucze zna.

use std::collections::BTreeMap;

use crate::action::{Action, ActionError, Event};
use crate::geometry::{BaseSize, Maneuver};
use crate::reducer::apply;
use crate::save::SaveFile;
use crate::squad::{CardRef, DialManeuver, Difficulty, ShipCard, Squad, UpgradeCard};
use crate::state::{Counter, GameId, GameState, PlayerId, state_hash};
use crate::xws::{Catalog, UnknownCard, XwsError, parse, resolve};

const YASB_REBELS: &str = include_str!("../tests/fixtures/xws/yasb-rebels.json");
const LBN_EMPIRE: &str = include_str!("../tests/fixtures/xws/lbn-empire.json");
const YASB_ALIASES: &str = include_str!("../tests/fixtures/xws/yasb-resistance-aliases.json");
const YASB_YAVIN: &str = include_str!("../tests/fixtures/xws/yasb-yavin-standard.json");

/// Katalog testowy: pilot -> (statek, frakcja, baza, koszt, stałe wyposażenie).
struct TestCatalog {
    pilots: BTreeMap<&'static str, (&'static str, &'static str, BaseSize, u16, Vec<&'static str>)>,
    /// Ulepszenie -> (slot, koszt, ładunki, dwustronne).
    upgrades: BTreeMap<&'static str, (&'static str, u16, u16, bool)>,
    /// Aliasy YASB -> klucz bazowy (statki i ulepszenia).
    aliases: BTreeMap<&'static str, &'static str>,
}

fn catalog() -> TestCatalog {
    use BaseSize::*;
    let mut pilots = BTreeMap::new();
    for (k, ship, faction, size, cost) in [
        ("lukeskywalker", "t65xwing", "rebelalliance", Small, 14),
        ("redsquadronveteran", "t65xwing", "rebelalliance", Small, 10),
        (
            "garvendreis",
            "arc170starfighter",
            "rebelalliance",
            Medium,
            12,
        ),
        ("darthvader", "tieadvancedx1", "galacticempire", Small, 16),
        (
            "blacksquadronace",
            "tielnfighter",
            "galacticempire",
            Small,
            6,
        ),
        (
            "captainoicunn",
            "vt49decimator",
            "galacticempire",
            Large,
            16,
        ),
        (
            "onyxsquadronsentry",
            "tierbheavy",
            "galacticempire",
            Medium,
            10,
        ),
        (
            "zoriibliss-wartime",
            "btanr2ywing-wartime",
            "resistance",
            Small,
            12,
        ),
        (
            "tezanasz-wartime",
            "btanr2ywing-wartime",
            "resistance",
            Small,
            11,
        ),
        (
            "newrepublicpatrol-wartime",
            "btanr2ywing-wartime",
            "resistance",
            Small,
            10,
        ),
    ] {
        pilots.insert(k, (ship, faction, size, cost, Vec::new()));
    }
    for (k, sl) in [
        (
            "lukeskywalker-battleofyavin",
            vec![
                "attackspeed-battleofyavin",
                "protontorpedoes",
                "r2d2-battleofyavin",
            ],
        ),
        (
            "biggsdarklighter-battleofyavin",
            vec!["selfless", "protontorpedoes"],
        ),
        ("wedgeantilles-battleofyavin", vec!["marksmanship"]),
    ] {
        pilots.insert(k, ("t65xwing", "rebelalliance", Small, 13, sl));
    }
    let mut upgrades = BTreeMap::new();
    for (k, slot, cost, charges, dual) in [
        ("predator", "Talent", 2, 0, false),
        ("protontorpedoes", "Torpedo", 4, 2, false),
        ("r2d2", "Astromech", 5, 3, false),
        ("instinctiveaim", "Force Power", 1, 0, false),
        ("servomotorsfoils", "Configuration", 0, 0, true),
        ("r4astromech", "Astromech", 1, 0, false),
        ("r5astromech", "Astromech", 2, 2, false),
        ("r3astromech", "Astromech", 3, 0, false),
        ("shieldupgrade", "Modification", 3, 0, false),
        ("hate", "Force Power", 3, 0, false),
        ("afterburners", "Modification", 3, 2, false),
        ("firecontrolsystem", "Sensor", 2, 0, false),
        ("grandmofftarkin", "Crew", 6, 2, false),
        ("hullupgrade", "Modification", 3, 0, false),
        ("autoblasters", "Cannon", 2, 0, false),
        ("dorsalturret", "Turret", 2, 0, false),
        ("patternanalyzer", "Tech", 2, 0, false),
        ("r2ha", "Astromech", 2, 0, false),
        ("protonrockets", "Missile", 3, 1, false),
        ("attackspeed-battleofyavin", "Talent", 0, 0, false),
        ("r2d2-battleofyavin", "Astromech", 0, 2, false),
        ("selfless", "Talent", 0, 0, false),
        ("marksmanship", "Talent", 0, 0, false),
    ] {
        upgrades.insert(k, (slot, cost, charges, dual));
    }
    let aliases = BTreeMap::from([
        ("btanr2wywing", "btanr2ywing-wartime"),
        ("r2d2-astromech", "r2d2-battleofyavin"),
    ]);
    TestCatalog {
        pilots,
        upgrades,
        aliases,
    }
}

impl TestCatalog {
    fn base<'a>(&'a self, k: &'a str) -> &'a str {
        self.aliases.get(k).copied().unwrap_or(k)
    }

    fn upgrade_card(&self, k: &str, standard: bool) -> Option<UpgradeCard> {
        let k = self.base(k);
        let (key, (slot, cost, charges, dual)) = self.upgrades.get_key_value(k)?;
        Some(UpgradeCard {
            illicit_options: Vec::new(),
            card: CardRef {
                xws: (*key).to_string(),
                name: format!("Card {key}"),
            },
            slot: (*slot).to_string(),
            points: if standard { 0 } else { *cost },
            charges: *charges,
            dual: *dual,
            charge_recover: 0,
            charges_b: 0,
            charge_recover_b: 0,
            program: Default::default(),
            bar: Default::default(),
            program_b: Default::default(),
            attack: None,
        })
    }
}

impl Catalog for TestCatalog {
    fn pilot(&self, xws: &str) -> Result<Option<ShipCard>, String> {
        let Some((key, (ship, faction, size, cost, sl))) = self.pilots.get_key_value(xws) else {
            return Ok(None);
        };
        Ok(Some(ShipCard {
            pilot: CardRef {
                xws: (*key).to_string(),
                name: format!("Pilot {key}"),
            },
            ship: CardRef {
                xws: (*ship).to_string(),
                name: format!("Ship {ship}"),
            },
            faction: (*faction).to_string(),
            size: *size,
            initiative: 4,
            points: *cost,
            loadout: 20,
            limited: u8::from(!key.contains("squadron") && !key.contains("patrol")),
            attacks: vec![crate::squad::ArcAttack {
                arc: "Front Arc".into(),
                value: 3,
            }],
            agility: 2,
            hull: 4,
            shields: 2,
            charges: 0,
            force: u16::from(key.starts_with("luke")) * 2,
            dial: vec![
                DialManeuver {
                    maneuver: Maneuver::straight(2),
                    difficulty: Difficulty::Blue,
                },
                DialManeuver {
                    maneuver: Maneuver::straight(0),
                    difficulty: Difficulty::Red,
                },
            ],
            upgrades: sl
                .iter()
                .map(|u| self.upgrade_card(u, true).expect("standard loadout"))
                .collect(),
            charge_recover: 0,
            force_recover: i8::from(key.starts_with("luke")),
            turret_front_rear: false,
            turret_slots: Vec::new(),
            program: Default::default(),
            bar: Default::default(),
            ship_program: Default::default(),
            ship_ability_name: None,
            droid: false,
        }))
    }

    fn upgrade(&self, xws: &str, _slot: &str, _ship: &ShipCard) -> Option<UpgradeCard> {
        self.upgrade_card(xws, false)
    }

    fn upgrade_stats(&self, xws: &str, ship: &mut ShipCard) {
        if xws == "shieldupgrade" {
            ship.shields += 1;
        }
    }

    fn ship(&self, xws: &str) -> Option<String> {
        let k = self.base(xws);
        self.pilots
            .values()
            .any(|p| p.0 == k)
            .then(|| k.to_string())
    }

    fn points_set(&self) -> String {
        "XWA test1".into()
    }
}

fn squad_of(text: &str) -> Squad {
    let list = parse(text).unwrap();
    resolve(&list, &catalog()).unwrap().squad
}

#[test]
fn xwa_in_it_for_the_money_allows_only_the_three_named_factions() {
    let mut cat = catalog();
    cat.pilots.insert(
        "hired",
        (
            "st70assaultship",
            "scumandvillainy",
            BaseSize::Medium,
            16,
            vec![],
        ),
    );
    cat.upgrades
        .insert("initforthemoney", ("Command", 0, 0, true));
    let mut list=parse(r#"{"faction":"resistance","pilots":[{"id":"hired","upgrades":{"command":["initforthemoney"]}}]}"#).unwrap();
    let mismatch = |list: &crate::xws::SquadList| {
        resolve(list, &cat)
            .unwrap()
            .warnings
            .iter()
            .any(|w| w.contains("pilot of faction"))
    };
    for f in ["galacticrepublic", "rebelalliance", "resistance"] {
        list.faction = f.into();
        assert!(!mismatch(&list));
    }
    list.faction = "galacticempire".into();
    assert!(mismatch(&list));
    list.faction = "resistance".into();
    list.pilots[0].upgrades.clear();
    assert!(mismatch(&list));
}

#[test]
fn xws_parses_yasb_and_lbn_exports() {
    let y = parse(YASB_REBELS).unwrap();
    assert_eq!(y.faction, "rebelalliance");
    assert_eq!(y.name, "Echo Base Night Shift");
    assert_eq!(y.builder.as_deref(), Some("YASB - X-Wing 2.5 XWA"));
    assert_eq!(y.version.as_deref(), Some("50P-2.1.1"));
    assert_eq!(y.ruleset.as_deref(), Some("XWA"));
    assert_eq!(y.points, Some(46));
    assert_eq!(y.obstacles.len(), 3);
    assert_eq!(y.pilots.len(), 4);
    assert_eq!(y.pilots[0].ship.as_deref(), Some("t65xwing"));
    assert_eq!(y.pilots[0].upgrades.len(), 3);
    assert!(
        y.pilots[0]
            .upgrades
            .contains(&("force-power".into(), "instinctiveaim".into()))
    );

    let l = parse(LBN_EMPIRE).unwrap();
    assert_eq!(l.builder.as_deref(), Some("Launch Bay Next"));
    assert_eq!(l.ruleset.as_deref(), Some("xwa"));
    assert_eq!(l.version.as_deref(), Some("2.5.0"));
    assert_eq!(l.pilots.len(), 5);
    assert!(l.pilots[1].upgrades.is_empty());

    let a = parse(YASB_ALIASES).unwrap();
    assert_eq!(a.pilots[0].ship.as_deref(), Some("btanr2wywing"));
    // Pilot bez pola `upgrades` (YASB pomija puste).
    assert!(a.pilots[2].upgrades.is_empty());

    let s = parse(YASB_YAVIN).unwrap();
    assert!(s.pilots.iter().all(|p| p.upgrades.is_empty()));
}

#[test]
fn xws_resolves_fixtures_with_points_and_aliases() {
    let cat = catalog();
    let r = resolve(&parse(YASB_REBELS).unwrap(), &cat).unwrap();
    assert_eq!(r.squad.points, 14 + 10 + 10 + 12);
    assert_eq!(r.squad.points_set, "XWA test1");
    assert_eq!(r.squad.ships[0].upgrades.len(), 3);
    assert_eq!(r.squad.ships[0].upgrade_points(), 2 + 1);
    // Shield Upgrade dokłada tarczę przez katalog.
    assert_eq!(r.squad.ships[3].shields, 3);
    assert_eq!(r.squad.ships[3].size, BaseSize::Medium);
    // Lista podaje te same punkty: bez uwag.
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);

    let r = resolve(&parse(LBN_EMPIRE).unwrap(), &cat).unwrap();
    assert_eq!(r.squad.points, 54);
    let sizes: Vec<BaseSize> = r.squad.ships.iter().map(|s| s.size).collect();
    use BaseSize::*;
    assert_eq!(sizes, vec![Small, Small, Small, Large, Medium]);

    // Klucz statku z YASB jest aliasem: bez uwagi o niezgodnym statku.
    let r = resolve(&parse(YASB_ALIASES).unwrap(), &cat).unwrap();
    assert!(
        r.squad
            .ships
            .iter()
            .all(|s| s.ship.xws == "btanr2ywing-wartime")
    );
    assert!(
        r.warnings.iter().all(|w| !w.contains("ship")),
        "{:?}",
        r.warnings
    );
    assert_eq!(r.squad.ships[3].shields, 3);

    // Stałe wyposażenie z danych (YASB go nie eksportuje), koszt 0.
    let r = resolve(&parse(YASB_YAVIN).unwrap(), &cat).unwrap();
    let luke = &r.squad.ships[0];
    assert_eq!(luke.upgrades.len(), 3);
    assert_eq!(luke.upgrade_points(), 0);
    assert_eq!(luke.upgrades[2].card.xws, "r2d2-battleofyavin");
    assert_eq!(r.squad.points, 39);
    assert!(
        r.warnings.iter().any(|w| w.contains("41")),
        "{:?}",
        r.warnings
    );
}

#[test]
fn xws_standard_loadout_listed_with_yasb_alias_is_not_duplicated() {
    // Eksport, który mimo wszystko podaje stałe wyposażenie kluczem YASB (alias).
    let text = YASB_YAVIN.replacen(
        r#""ship":"t65xwing"}"#,
        r#""ship":"t65xwing","upgrades":{"astromech":["r2d2-astromech"],"talent":["predator"]}}"#,
        1,
    );
    let r = resolve(&parse(&text).unwrap(), &catalog()).unwrap();
    let luke = &r.squad.ships[0];
    assert_eq!(
        luke.upgrades.len(),
        4,
        "R2-D2 bez duplikatu, Predator dodany"
    );
    assert!(r.warnings.iter().any(|w| w.contains("standard loadout")));
}

#[test]
fn xws_unknown_cards_are_named_in_the_error() {
    let text = YASB_REBELS
        .replace("\"predator\"", "\"notarealtalent\"")
        .replacen("\"id\":\"garvendreis\"", "\"id\":\"ghostpilot-unknown\"", 1);
    let err = resolve(&parse(&text).unwrap(), &catalog()).unwrap_err();
    let XwsError::Unknown(list) = &err else {
        panic!("{err:?}");
    };
    assert!(list.contains(&UnknownCard::Pilot("ghostpilot-unknown".into())));
    assert!(list.contains(&UnknownCard::Upgrade {
        xws: "notarealtalent".into(),
        slot: "talent".into()
    }));
    let msg = err.to_string();
    assert!(
        msg.contains("ghostpilot-unknown") && msg.contains("notarealtalent"),
        "{msg}"
    );
}

#[test]
fn xws_rejects_malformed_lists() {
    assert!(matches!(parse("not json"), Err(XwsError::Json(_))));
    assert!(matches!(parse("[]"), Err(XwsError::Invalid(_))));
    assert!(matches!(
        parse(r#"{"pilots":[{"id":"a"}]}"#),
        Err(XwsError::Missing("faction"))
    ));
    assert!(matches!(
        parse(r#"{"faction":"rebelalliance","pilots":[]}"#),
        Err(XwsError::Invalid(_))
    ));
    let bad_key = parse(r#"{"faction":"rebelalliance","pilots":[{"id":"../x"}]}"#).unwrap_err();
    assert!(bad_key.to_string().contains("../x"), "{bad_key}");
    let many = format!(
        r#"{{"faction":"x","pilots":[{}]}}"#,
        vec![r#"{"id":"a"}"#; 17].join(",")
    );
    assert!(matches!(parse(&many), Err(XwsError::TooManyPilots(17))));
    assert!(matches!(
        parse(&" ".repeat(crate::xws::MAX_LIST_BYTES + 1)),
        Err(XwsError::TooLarge(_))
    ));
    // Wielkie litery i spacje w kluczach są poprawiane, `name` zamiast `id` przyjmowane.
    let ok = parse(r#"{"faction":" RebelAlliance ","pilots":[{"name":"LukeSkywalker"}]}"#).unwrap();
    assert_eq!(ok.faction, "rebelalliance");
    assert_eq!(ok.pilots[0].id, "lukeskywalker");
}

#[test]
fn xws_truncated_lists_never_panic() {
    for text in [YASB_REBELS, LBN_EMPIRE, YASB_ALIASES, YASB_YAVIN] {
        for cut in (0..text.len()).step_by(7) {
            if text.is_char_boundary(cut) {
                let _ = parse(&text[..cut]);
            }
        }
    }
}

fn apply_ok(st: &mut GameState, actor: PlayerId, a: &Action) -> Vec<Event> {
    apply(st, actor, a).unwrap_or_else(|e| panic!("{a:?}: {e}"))
}

#[test]
fn xws_spawn_squad_places_both_squads_off_the_mat() {
    let mut st = GameState::new(GameId([9; 16]));
    let host = squad_of(YASB_REBELS);
    let guest = squad_of(LBN_EMPIRE);
    let ev = apply_ok(
        &mut st,
        PlayerId::Host,
        &Action::SpawnSquad {
            player: PlayerId::Host,
            squad: host.clone(),
        },
    );
    assert!(ev.contains(&Event::SquadSpawned {
        player: PlayerId::Host,
        ships: vec![1, 2, 3, 4]
    }));
    apply_ok(
        &mut st,
        PlayerId::Guest,
        &Action::SpawnSquad {
            player: PlayerId::Guest,
            squad: guest,
        },
    );
    assert_eq!(st.ships.len(), 9);
    st.validate().unwrap();
    // Duplikaty pilota generycznego mają numery, unikalni nie.
    let names: Vec<&str> = st.ships.values().map(|s| s.name.as_str()).collect();
    assert_eq!(names[0], "Pilot lukeskywalker");
    assert_eq!(names[1], "Pilot redsquadronveteran 1");
    assert_eq!(names[2], "Pilot redsquadronveteran 2");
    assert_eq!(names[5], "Pilot blacksquadronace 1");
    // Poza matą (914,4 mm), po stronie właściciela, przodem do maty; bazy z kart.
    for s in st.ships.values() {
        let card = s.card.as_ref().unwrap();
        assert_eq!(s.size, card.size);
        let edge = 457_200 + i32::try_from(card.size.mm() as i64 * 500).unwrap();
        match s.owner {
            PlayerId::Host => assert!(s.pose.y < -edge && s.pose.heading == 0, "{:?}", s.pose),
            PlayerId::Guest => {
                assert!(s.pose.y > edge && s.pose.heading == 180_000, "{:?}", s.pose)
            }
        }
        assert!(s.pose.x.abs() < 457_200);
    }
    // Bazy nie nachodzą na siebie.
    let poses: Vec<_> = st.ships.values().map(|s| s.pose).collect();
    for (i, a) in poses.iter().enumerate() {
        for b in &poses[i + 1..] {
            assert!((a.x - b.x).abs() >= 80_000 || (a.y - b.y).abs() >= 80_000);
        }
    }
    // Liczniki startowe z kart, w tym ładunki ulepszeń.
    let luke = &st.ships[&1];
    assert_eq!(luke.counter(Counter::Hull), 4);
    assert_eq!(luke.counter(Counter::Shields), 2);
    assert_eq!(luke.counter(Counter::Force), 2);
    // Ulepszenia posortowane po kluczu slotu: configuration, force-power, talent.
    let keys: Vec<&str> = luke
        .card
        .as_ref()
        .unwrap()
        .upgrades
        .iter()
        .map(|u| u.card.xws.as_str())
        .collect();
    assert_eq!(keys, ["servomotorsfoils", "instinctiveaim", "predator"]);
    assert_eq!(luke.counter(Counter::UpgradeCharges(0)), 0);
    let vet = &st.ships[&3];
    assert_eq!(vet.counter(Counter::UpgradeCharges(0)), 2, "R5 astromech");
    let info = st.player(PlayerId::Host).squad.as_ref().unwrap();
    assert_eq!(
        (info.points, info.name.as_str()),
        (46, "Echo Base Night Shift")
    );
}

#[test]
fn xws_spawn_squad_rules_and_card_flip() {
    let mut st = GameState::new(GameId([3; 16]));
    let squad = squad_of(YASB_REBELS);
    let spawn = |p| Action::SpawnSquad {
        player: p,
        squad: squad.clone(),
    };
    assert_eq!(
        apply(&mut st, PlayerId::Guest, &spawn(PlayerId::Host)),
        Err(ActionError::NotYourSquad(PlayerId::Host))
    );
    let mut bad = squad.clone();
    bad.ships[0].pilot.xws = "../evil".into();
    assert_eq!(
        apply(
            &mut st,
            PlayerId::Host,
            &Action::SpawnSquad {
                player: PlayerId::Host,
                squad: bad
            }
        ),
        Err(ActionError::InvalidSquad)
    );
    apply_ok(&mut st, PlayerId::Host, &spawn(PlayerId::Host));
    let before = st.clone();
    assert_eq!(
        apply(&mut st, PlayerId::Host, &spawn(PlayerId::Host)),
        Err(ActionError::SquadAlreadyPlaced(PlayerId::Host))
    );
    assert_eq!(st, before);

    // Luke (sloty posortowane po kluczu): 0 to S-foils (dwustronne), 2 to Predator.
    let flip = |card| Action::FlipCard { ship: 1, card };
    let ev = apply_ok(&mut st, PlayerId::Guest, &flip(0));
    assert_eq!(
        ev,
        vec![Event::CardFlipped {
            ship: 1,
            card: 0,
            side_b: true
        }]
    );
    assert!(st.ships[&1].flipped.contains(&0));
    st.validate().unwrap();
    apply_ok(&mut st, PlayerId::Host, &flip(0));
    assert!(st.ships[&1].flipped.is_empty());
    assert_eq!(
        apply(&mut st, PlayerId::Host, &flip(2)),
        Err(ActionError::NotDual { ship: 1, card: 2 })
    );
    assert_eq!(
        apply(&mut st, PlayerId::Host, &flip(9)),
        Err(ActionError::UnknownCard { ship: 1, card: 9 })
    );
    // Ładunki ulepszenia zmienia zwykły `SetCounter`.
    apply_ok(
        &mut st,
        PlayerId::Host,
        &Action::SetCounter {
            ship: 3,
            counter: Counter::UpgradeCharges(0),
            value: 1,
        },
    );
    assert_eq!(st.ships[&3].counter(Counter::UpgradeCharges(0)), 1);

    // Zapis i odtworzenie: ten sam skrót; uszkodzona strona karty nie przechodzi kontroli.
    let save = SaveFile::new(st.clone(), Vec::new());
    let loaded = SaveFile::from_bytes(&save.to_bytes()).unwrap();
    assert_eq!(state_hash(&loaded.snapshot), state_hash(&st));
    let mut broken = st.clone();
    broken.ships.get_mut(&1).unwrap().flipped.insert(2);
    assert!(broken.validate().is_err());
    let mut broken = st;
    broken
        .ships
        .get_mut(&2)
        .unwrap()
        .counters
        .insert(Counter::UpgradeCharges(7), 1);
    assert!(broken.validate().is_err());
}
