//! Import listy XWS na danych kart (`PackCatalog`): syntetyczna paczka z `tests\fixtures\pack`
//! i, ręcznie, prawdziwe dane efektywne.

use std::path::PathBuf;

use icewing_core::geometry::{BaseSize, Maneuver, ManeuverExtra};
use icewing_core::squad::{Difficulty, OnHit};
use icewing_core::xws::{UnknownCard, XwsError};
use icewing_data::PackData;
use icewing_data::squad::{import, matches_pack};

fn fixture() -> PackData {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pack");
    PackData::load(&dir).expect("fikstura się wczytuje")
}

const LIST: &str = r#"{
  "faction": "rebelalliance", "name": "Fixture Flight", "points": 99,
  "pilots": [
    {"id": "aceone", "ship": "testwing",
     "upgrades": {"talent": ["boostcoil"], "configuration": ["spinvane"]}},
    {"id": "novapilot-xwa", "ship": "testwing", "upgrades": {}}
  ],
  "vendor": {"yasb": {"builder": "YASB - X-Wing 2.5 XWA"}}
}"#;

#[test]
fn session_cards_come_from_the_negotiated_pack() {
    let mut data = fixture();
    let (_, resolved) = import(LIST, &data, None).unwrap();
    let squad = resolved.squad;
    assert!(matches_pack(&squad, &data));
    for edit in [
        |s: &mut icewing_core::squad::Squad| s.ships[0].shields += 1,
        |s: &mut icewing_core::squad::Squad| s.ships[0].hull += 1,
        |s: &mut icewing_core::squad::Squad| s.ships[0].dial.clear(),
        |s: &mut icewing_core::squad::Squad| s.ships[0].upgrades[1].charges += 1,
        |s: &mut icewing_core::squad::Squad| {
            s.ships[0].program = serde_json::from_str(
                r#"{"abilities":[{"label":"Injected ability","when":"Setup"}]}"#,
            )
            .unwrap()
        },
    ] {
        let mut changed = squad.clone();
        edit(&mut changed);
        assert!(!matches_pack(&changed, &data));
    }
    data.points
        .get_mut("XWA")
        .unwrap()
        .revision
        .push_str("-new");
    assert!(!matches_pack(&squad, &data));
    let (_, updated) = import(LIST, &data, None).unwrap();
    assert!(matches_pack(&updated.squad, &data));
}

#[test]
fn session_cards_recognize_fixed_loadout_and_alternate_points() {
    let mut data = fixture();
    let pilot = data.pilots.iter_mut().find(|p| p.xws == "aceone").unwrap();
    pilot.standard_loadout = Some(vec!["boostcoil".into()]);
    let mut alternate = data.points["XWA"].clone();
    alternate.id = "Alt".into();
    data.points.insert(alternate.id.clone(), alternate);
    let list = r#"{"faction":"rebelalliance","pilots":[{"id":"aceone"}]}"#;
    let (_, mut resolved) = import(list, &data, Some("Alt")).unwrap();
    assert!(matches_pack(&resolved.squad, &data));
    assert_eq!(resolved.squad.ships[0].upgrades.len(), 1);
    resolved.squad.ships[0].upgrades.clear();
    assert!(!matches_pack(&resolved.squad, &data));
}

#[test]
fn squad_import_resolves_cards_points_and_dial() {
    let data = fixture();
    let (list, r) = import(LIST, &data, None).unwrap();
    assert_eq!(list.builder.as_deref(), Some("YASB - X-Wing 2.5 XWA"));
    let sq = &r.squad;
    assert_eq!(sq.points_set, "XWA r1");
    // Punkty eskadry = koszty pilotów (6 + 4); ulepszenia liczą się do limitu wyposażenia.
    assert_eq!(sq.points, 10);
    assert!(
        r.warnings.iter().any(|w| w.contains("99")),
        "{:?}",
        r.warnings
    );
    let ace = &sq.ships[0];
    assert_eq!(
        (ace.pilot.xws.as_str(), ace.pilot.name.as_str()),
        ("aceone", "Ace One")
    );
    assert_eq!(
        (ace.ship.xws.as_str(), ace.ship.name.as_str()),
        ("testwing", "Test Wing")
    );
    assert_eq!(ace.size, BaseSize::Small);
    assert_eq!(
        (ace.initiative, ace.points, ace.loadout, ace.limited),
        (5, 6, 12, 1)
    );
    assert_eq!((ace.hull, ace.shields, ace.force), (3, 1, 1));
    // Odnawianie z `recovers` (10c.2): Moc pilota 1; ładunki pilota brak.
    assert_eq!((ace.force_recover, ace.charge_recover), (1, 0));
    assert!(ace.upgrades.iter().all(|u| u.charge_recover == 0));
    assert_eq!(sq.ships[1].force_recover, 0);
    // Spin Vane: +1 zwrotności z `grants` pierwszej strony.
    assert_eq!(ace.agility, 4);
    assert_eq!(ace.attacks.len(), 1);
    assert_eq!(ace.attacks[0].value, 2);
    // Ulepszenia: sloty posortowane po kluczu (configuration, talent).
    let up: Vec<(&str, u16, u16, bool)> = ace
        .upgrades
        .iter()
        .map(|u| (u.card.xws.as_str(), u.points, u.charges, u.dual))
        .collect();
    assert_eq!(up, [("spinvane", 0, 0, true), ("boostcoil", 3, 1, false)]);
    // Tarcza z danych statku, koiogran jako prosta z obrotem.
    assert_eq!(ace.dial.len(), 7);
    assert_eq!(ace.dial[0].difficulty, Difficulty::Blue);
    let k = ace.dial[6];
    assert_eq!(k.difficulty, Difficulty::Red);
    assert_eq!(
        k.maneuver,
        Maneuver::straight(3).with_extra(ManeuverExtra::Koiogran)
    );
}

#[test]
fn squad_import_names_unknown_cards() {
    let data = fixture();
    let text = LIST
        .replace("\"boostcoil\"", "\"nosuchupgrade\"")
        .replace("\"novapilot-xwa\"", "\"nosuchpilot\"");
    let err = import(&text, &data, None).unwrap_err();
    assert_eq!(
        err,
        XwsError::Unknown(vec![
            UnknownCard::Upgrade {
                xws: "nosuchupgrade".into(),
                slot: "talent".into()
            },
            UnknownCard::Pilot("nosuchpilot".into()),
        ])
    );
    assert_eq!(
        err.to_string(),
        "unknown upgrade 'nosuchupgrade' (talent), unknown pilot 'nosuchpilot'"
    );
}

#[test]
#[ignore = "wymaga danych efektywnych (ICEWING_EFFECTIVE_DIR)"]
fn delta_7b_modifies_the_primary_instead_of_adding_a_weapon() {
    let dir = std::env::var_os("ICEWING_EFFECTIVE_DIR").expect("ICEWING_EFFECTIVE_DIR");
    let data = PackData::load(&PathBuf::from(dir)).unwrap();
    let xws = r#"{"faction":"galacticrepublic","pilots":[
        {"id":"adigallia","ship":"delta7aethersprite","upgrades":{}}
    ]}"#;
    let configured = xws.replace("{}", r#"{"configuration":["delta7b"]}"#);
    let variant = xws
        .replace("delta7aethersprite", "delta7baethersprite")
        .replace("adigallia", "adigallia-delta7baethersprite");
    for (list, expected) in [
        (xws, (2, 3, 1)),
        (&configured, (3, 2, 3)),
        (&variant, (3, 2, 3)),
    ] {
        let (_, imported) = import(list, &data, None).unwrap();
        let ship = &imported.squad.ships[0];
        assert_eq!(ship.attacks.len(), 1);
        assert_eq!(ship.attacks[0].arc, "Front Arc");
        assert_eq!(
            (ship.attacks[0].value, ship.agility, ship.shields),
            expected
        );
        assert!(ship.upgrades.iter().all(|u| u.attack.is_none()));
    }
}

/// Ręcznie, na prawdziwych danych efektywnych (folder wersji z magazynu, z `manifest.json`):
/// `ICEWING_EFFECTIVE_DIR=<folder> cargo test -p icewing-data --test squad -- --ignored`.
#[test]
#[ignore]
fn squad_real_data_resolves_core_fixtures() {
    let dir = std::env::var_os("ICEWING_EFFECTIVE_DIR").expect("ICEWING_EFFECTIVE_DIR");
    let data = PackData::load(&PathBuf::from(dir)).unwrap();
    for text in [
        include_str!("../../../docs/scripts/training-rebels.json"),
        include_str!("../../../docs/scripts/training-empire.json"),
        include_str!("../../../docs/scripts/uip-slam.json"),
        include_str!("../../../docs/scripts/uip-ability-fo.json"),
    ] {
        let (_, imported) = import(text, &data, None).unwrap();
        assert!(matches_pack(&imported.squad, &data));
    }
    let (_, resolved) = icewing_data::squad::import(
        include_str!("../../../docs/scripts/training-razor.json"),
        &data,
        None,
    )
    .unwrap();
    let ship = &resolved.squad.ships[0];
    assert!(matches_pack(&resolved.squad, &data));
    let catalogue = &ship.upgrades[0].illicit_options;
    let contraband = catalogue
        .iter()
        .find(|o| o.card.xws == "contrabandcybernetics")
        .expect("Razor Crest: illicit");
    assert_eq!(contraband.charges, 1);
    assert!(!contraband.program.abilities.is_empty());
    assert!(catalogue.iter().all(|o| {
        o.slot == "Illicit"
            && o.points == 0
            && o.illicit_options.is_empty()
            && data
                .upgrade(&o.card.xws)
                .is_some_and(|u| u.limited == 0 && !u.standard_loadout_only)
    }));
    let mut invalid = ship.clone();
    invalid.upgrades[0].illicit_options[0]
        .illicit_options
        .push(contraband.clone());
    assert!(invalid.check().is_err());
    let fixtures =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../icewing-core/tests/fixtures/xws");
    let mut names: Vec<_> = std::fs::read_dir(&fixtures)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    names.sort();
    for path in names {
        let text = std::fs::read_to_string(&path).unwrap();
        match import(&text, &data, None) {
            Ok((list, r)) => {
                assert!(matches_pack(&r.squad, &data), "{}", path.display());
                println!(
                    "{}: {} '{}' {} pts ({}), {} ships",
                    path.file_name().unwrap().to_string_lossy(),
                    list.faction,
                    r.squad.name,
                    r.squad.points,
                    r.squad.points_set,
                    r.squad.ships.len()
                );
                for s in &r.squad.ships {
                    println!(
                        "  attacks {:?}, weapons {:?}",
                        s.attacks
                            .iter()
                            .map(|a| (&a.arc, a.value))
                            .collect::<Vec<_>>(),
                        s.upgrades
                            .iter()
                            .filter_map(|u| u.attack.as_ref().map(|a| (&u.card.xws, a)))
                            .collect::<Vec<_>>()
                    );
                    println!(
                        "  {} [{}] {:?} i{} {} pts, loadout {}/{}, hull {} shields {} charges {} force {}, dial {}, upgrades {:?}",
                        s.pilot.name,
                        s.ship.xws,
                        s.size,
                        s.initiative,
                        s.points,
                        s.upgrade_points(),
                        s.loadout,
                        s.hull,
                        s.shields,
                        s.charges,
                        s.force,
                        s.dial.len(),
                        s.upgrades
                            .iter()
                            .map(|u| (&u.card.xws, u.points, u.charges, u.dual))
                            .collect::<Vec<_>>()
                    );
                }
                for w in &r.warnings {
                    println!("  warning: {w}");
                }
            }
            Err(e) => panic!("{}: {e}", path.display()),
        }
    }
}

#[test]
fn squad_import_attack_terms_and_turret_from_card_text() {
    // Krok 12b.4 (PLAN.md 12b R9): wymagania, koszt i skutek trafienia broni oraz ograniczenia
    // wieżyczki liczy import z tekstu kart (paczka ich nie zapisuje).
    let mut data = fixture();
    let coil = data
        .upgrades
        .iter_mut()
        .find(|u| u.xws == "boostcoil")
        .unwrap();
    coil.sides[0].ability = Some(
        "Attack ([Lock]): Spend 1 [Charge]. If this attack hits, spend 1 [Hit] or [Critical Hit] result to cause the defender to suffer 1 [Hit] damage. All remaining [Hit]/[Critical Hit] results inflict ion tokens instead of damage."
            .into(),
    );
    coil.sides[0].attack = Some(
        serde_json::from_value(serde_json::json!({
            "arc": "Front Arc", "value": 3, "minrange": 2, "maxrange": 3, "ordnance": true
        }))
        .unwrap(),
    );
    let ace = data.pilots.iter_mut().find(|p| p.xws == "aceone").unwrap();
    ace.ship_ability = Some(
        serde_json::from_value(serde_json::json!({
            "name": "Heavy Weapon Turret",
            "text": "You can rotate your [Single Turret Arc] indicator only to your [Front Arc] or [Rear Arc]. You must treat the [Front Arc] requirement of your equipped [Talent] upgrades as [Single Turret Arc]."
        }))
        .unwrap(),
    );
    let (_, r) = import(LIST, &data, None).unwrap();
    let ace = &r.squad.ships[0];
    assert!(ace.turret_front_rear);
    assert_eq!(ace.turret_slots, ["Talent"]);
    let a = ace.upgrades[1].attack.as_ref().expect("broń z karty");
    assert_eq!(ace.upgrades[1].card.xws, "boostcoil");
    assert!(a.requires.lock && !a.requires.focus && !a.requires.calculate);
    assert_eq!((a.charge_cost, a.on_hit), (1, OnHit::Ion));
    ace.check().unwrap();
    // Pilot bez zdolności statku: bez ograniczeń.
    let nova = &r.squad.ships[1];
    assert!(!nova.turret_front_rear && nova.turret_slots.is_empty());
}

#[test]
#[ignore = "wymaga danych efektywnych (ICEWING_EFFECTIVE_DIR)"]
fn stomeroni_uses_rz2_dial_in_import() {
    let dir = std::env::var_os("ICEWING_EFFECTIVE_DIR").expect("ICEWING_EFFECTIVE_DIR");
    let data = PackData::load(&PathBuf::from(dir)).unwrap();
    let xws = r#"{"faction":"resistance","pilots":[
        {"id":"stomeronistarck-evacuationofdqar","ship":"t70xwing"}
    ]}"#;
    let (_, imported) = import(xws, &data, None).unwrap();
    let ship = &imported.squad.ships[0];
    assert_eq!(ship.ship.xws, "t70xwing");
    let dial = |name: &str| {
        data.ships
            .iter()
            .find(|c| c.xws == name)
            .unwrap()
            .dial
            .iter()
            .map(icewing_data::squad::dial_maneuver)
            .collect::<Vec<_>>()
    };
    assert_eq!(ship.dial, dial("rz2awing"));
    assert_ne!(ship.dial, dial("t70xwing"));
}
