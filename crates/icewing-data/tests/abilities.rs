//! `data\abilities.json` (PLAN.md, krok 10c.4): wczytanie fikstury, odrzucenie jednego złego
//! wpisu, plik bez wpisów i brak pliku.

use icewing_core::action::AbilityOp;
use icewing_core::geometry::{Direction, Maneuver, ManeuverExtra};
use icewing_core::squad::Difficulty;
use icewing_core::state::Token;
use icewing_data::abilities::{self, Abilities, CardAbilities, OpDef};
use icewing_data::{
    ABILITIES_FILE, DataFiles, Manifest, PackData, data_hash_of_files, read_data_files,
};
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn manifest() -> Manifest {
    let b = std::fs::read(fixtures().join("pack/manifest.json")).unwrap();
    serde_json::from_slice(&b).unwrap()
}

/// Paczka z fikstury z dodanym plikiem `abilities.json` o treści `json` (`None`: bez pliku).
fn pack_with(json: Option<&[u8]>) -> (PackData, DataFiles) {
    let mut f = read_data_files(&fixtures().join("pack/data")).unwrap();
    if let Some(j) = json {
        f.insert(ABILITIES_FILE.into(), j.to_vec());
    }
    let mut m = manifest();
    m.data_hash = data_hash_of_files(&f);
    (PackData::from_files(m, &f).unwrap(), f)
}

#[test]
fn fixture_loads_and_bad_maneuver_code_rejects_one_entry() {
    let raw = std::fs::read(fixtures().join("abilities/abilities.json")).unwrap();
    let (pack, _) = pack_with(Some(&raw));
    let ace = pack.pilot_abilities("aceone").expect("wpis aceone");
    assert_eq!(ace.abilities.len(), 1);
    assert_eq!(ace.abilities[0].label, "Charge: gain evade");
    assert_eq!(
        ace.abilities[0].ops,
        vec![
            AbilityOp::CardCharge(-1),
            AbilityOp::Token {
                token: Token::Evade,
                delta: 1
            }
        ]
    );
    assert_eq!(ace.abilities[0].when.as_deref(), Some("AttackEnd"));
    let opts: Vec<_> = ace.options_for(&Maneuver::straight(2)).collect();
    assert_eq!(opts.len(), 2);
    assert_eq!(
        opts[1].maneuver,
        Maneuver::straight(2).with_extra(ManeuverExtra::Koiogran)
    );
    assert_eq!(opts[1].difficulty, Difficulty::White);
    let talon = Maneuver::turn(Direction::Left, 3).with_extra(ManeuverExtra::Talon);
    assert_eq!(ace.options_for(&talon).count(), 2);
    // `xk2` nie ma koloru: odrzucony cały wpis rookietwo, reszta pliku działa.
    assert!(pack.pilot_abilities("rookietwo").is_none());
    assert_eq!(pack.ability_warnings().len(), 1);
    assert!(pack.ability_warnings()[0].contains("rookietwo"));
    // Strona B pod kluczem `-sideb`, strona A osobno.
    let a = pack.upgrade_abilities("spinvane", false).unwrap();
    assert_eq!(a.abilities[0].ops, vec![AbilityOp::Flip]);
    assert!(a.maneuver_options.is_empty());
    let b = pack.upgrade_abilities("spinvane", true).unwrap();
    assert!(b.abilities.is_empty());
    let slip = Maneuver::bank(Direction::Left, 2);
    let o: Vec<_> = b.options_for(&slip).collect();
    assert_eq!(
        o[1].maneuver,
        Maneuver::bank(Direction::Left, 2).with_extra(ManeuverExtra::Sideslip)
    );
    let k1 = Maneuver::straight(1).with_extra(ManeuverExtra::Koiogran);
    let o: Vec<_> = b.options_for(&k1).collect();
    assert_eq!(o[0].maneuver, Maneuver::straight(0));
    assert_eq!(o[1].maneuver, Maneuver::turn(Direction::Left, 0));
    assert_eq!(o[1].difficulty, Difficulty::Blue);
    assert!(pack.upgrade_abilities("boostcoil", false).is_none());
}

#[test]
fn files_round_trip_with_abilities() {
    // Plik zapisany wspólnym pisarzem wraca bajt w bajt (check-pack, magazyn wersji).
    let raw = std::fs::read(fixtures().join("abilities/abilities.json")).unwrap();
    let a: Abilities = serde_json::from_slice(&raw).unwrap();
    let canon = icewing_data::to_json_bytes(&a);
    let (pack, f) = pack_with(Some(&canon));
    assert_eq!(pack.to_files(), f);
    assert!(pack.abilities.is_some());
}

#[test]
fn empty_file_and_missing_file_work() {
    let (pack, f) = pack_with(Some(b"{}\n"));
    assert!(pack.abilities.is_some());
    assert!(pack.pilot_abilities("aceone").is_none());
    assert!(pack.ability_warnings().is_empty());
    // Bajty pliku wracają bez zmian (`data_hash` się zgadza także dla zapisu niekanonicznego).
    assert_eq!(pack.to_files(), f);
    let (pack, f) = pack_with(None);
    assert!(pack.abilities.is_none());
    assert!(pack.pilot_abilities("aceone").is_none());
    assert!(pack.upgrade_abilities("spinvane", true).is_none());
    assert!(!pack.to_files().contains_key(ABILITIES_FILE));
    assert_eq!(pack.to_files(), f);
}

#[test]
fn bad_ops_reject_the_entry() {
    let card = |ops: Vec<OpDef>| CardAbilities {
        abilities: vec![abilities::AbilityDef {
            label: "x".into(),
            ops,
            ..Default::default()
        }],
        ..Default::default()
    };
    let tok = |name: &str, delta: Option<i8>| OpDef {
        token: Some(name.into()),
        delta,
        ..Default::default()
    };
    // Nieznany żeton, brak `delta`, dwa rodzaje naraz, `flip` na pilocie, delta 0.
    assert!(abilities::parse_card(&card(vec![tok("Lock", Some(1))]), false).is_err());
    assert!(abilities::parse_card(&card(vec![tok("Evade", None)]), false).is_err());
    let two = OpDef {
        force: Some(-1),
        shields: Some(1),
        ..Default::default()
    };
    assert!(abilities::parse_card(&card(vec![two]), false).is_err());
    let flip = OpDef {
        flip: Some(true),
        ..Default::default()
    };
    assert!(abilities::parse_card(&card(vec![flip.clone()]), true).is_err());
    assert!(abilities::parse_card(&card(vec![flip]), false).is_ok());
    let zero = OpDef {
        card_charge: Some(0),
        ..Default::default()
    };
    assert!(abilities::parse_card(&card(vec![zero]), false).is_err());
    // Za dużo pozycji, zły moment.
    let many = vec![
        OpDef {
            force: Some(1),
            ..Default::default()
        };
        9
    ];
    assert!(abilities::parse_card(&card(many), false).is_err());
    let mut c = card(vec![tok("ReinforceAft", Some(1))]);
    assert!(abilities::parse_card(&c, false).is_ok());
    c.abilities[0].when = Some("Whenever".into());
    assert!(abilities::parse_card(&c, false).is_err());
    // `cleaned` zostawia dobre wpisy.
    let a = Abilities {
        pilots: [("good".to_string(), card(vec![tok("Focus", Some(1))]))].into(),
        upgrades: [("bad".to_string(), card(vec![tok("Nope", Some(1))]))].into(),
    };
    let (clean, warn) = abilities::cleaned(&a);
    assert_eq!(clean.pilots.len(), 1);
    assert!(clean.upgrades.is_empty());
    assert_eq!(warn.len(), 1);
}

#[test]
fn bad_entries_do_not_break_loading_the_pack() {
    // Jeden zły wpis (delta poza i8, nieznane pole w `ops`, zły typ) odpada z ostrzeżeniem;
    // paczka się wczytuje, dobre wpisy działają, bajty pliku wracają bez zmian.
    let json = br#"{
      "pilots": {
        "aceone": { "abilities": [ { "label": "ok", "ops": [ { "force": -1 } ] } ] },
        "novapilot-xwa": { "abilities": [ { "label": "big", "ops": [ { "card_charge": 300 } ] } ] },
        "rookietwo": { "abilities": [ { "label": "x", "ops": [ { "force": -1, "colour": 1 } ] } ] },
        "veteran-lsl": { "abilities": "nope" }
      },
      "upgrades": { "spinvane": { "maneuver_options": { "bs2": ["bs2", "wk2"] } } }
    }"#;
    let (pack, f) = pack_with(Some(json));
    assert_eq!(pack.to_files(), f);
    assert!(pack.pilot_abilities("aceone").is_some());
    assert!(pack.upgrade_abilities("spinvane", false).is_some());
    for k in ["novapilot-xwa", "rookietwo", "veteran-lsl"] {
        assert!(pack.pilot_abilities(k).is_none(), "{k}");
        assert!(pack.ability_warnings().iter().any(|w| w.contains(k)), "{k}");
    }
    assert_eq!(pack.ability_warnings().len(), 3);
    // Plik, który nie jest JSON-em, też nie wywraca wczytania.
    let (pack, f) = pack_with(Some(b"not json"));
    assert_eq!(pack.to_files(), f);
    assert_eq!(pack.ability_warnings().len(), 1);
    let (pack, _) = pack_with(Some(b"[1, 2]"));
    assert_eq!(pack.ability_warnings().len(), 1);
}

#[test]
fn red_while_stressed_flag_reaches_card_set() {
    // Krok 12b.5 (Sicko, decyzja 12b-7): opcjonalne pole wpisu `red_while_stressed` trafia do
    // `CardSet`; brak pola = `false`, a zapis bez flagi jej nie dopisuje.
    let json = br#"{
      "pilots": {
        "sicko": {
          "red_while_stressed": true,
          "maneuver_options": { "bs2": ["bs2", "rk2"] }
        },
        "aceone": { "maneuver_options": { "bs2": ["bs2", "wk2"] } }
      }
    }"#;
    let (pack, f) = pack_with(Some(json));
    assert_eq!(pack.to_files(), f);
    assert!(pack.pilot_abilities("sicko").unwrap().red_while_stressed);
    assert!(!pack.pilot_abilities("aceone").unwrap().red_while_stressed);
    let a: Abilities = serde_json::from_slice(json).unwrap();
    let out = serde_json::to_string(&a).unwrap();
    assert_eq!(out.matches("red_while_stressed").count(), 1);
}

#[test]
fn sicko_override_keeps_red_while_stressed() {
    // Wpis `sicko` w `crates\icewing-pack\overrides\abilities.json` (źródło `data\abilities.json`
    // paczki): flaga ustawiona, uwaga bez starego ograniczenia rdzenia.
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../icewing-pack/overrides")
        .join(ABILITIES_FILE);
    let a: Abilities = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let sicko = &a.pilots["sicko"];
    assert!(sicko.red_while_stressed);
    assert!(!sicko.maneuver_options.is_empty());
    let note = sicko.options_note.as_deref().unwrap();
    assert!(!note.contains("does not work"), "{note}");
    let set = abilities::parse_card(sicko, true).unwrap();
    assert!(set.red_while_stressed);
    let others = a
        .pilots
        .iter()
        .chain(&a.upgrades)
        .filter(|(k, c)| c.red_while_stressed && k.as_str() != "sicko")
        .count();
    assert_eq!(others, 0);
}
