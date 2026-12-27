//! `data\ability_specs.json` (krok P.13.7): wczytanie wpis po wpisie, `Same`, klucze zdolności
//! statków, import eskadry z programami i kartami stanu (`Squad.extras`).

use icewing_core::ability::{ExtraKind, SpecEntry};
use icewing_data::abilities::{self, parse_specs_bytes, ship_ability_groups};
use icewing_data::squad::import;
use icewing_data::{
    ABILITY_SPECS_FILE, DataFiles, Manifest, PackData, data_hash_of_files, read_data_files,
};
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn pack_with(json: Option<&str>) -> PackData {
    let mut f: DataFiles = read_data_files(&fixtures().join("pack/data")).unwrap();
    if let Some(j) = json {
        f.insert(ABILITY_SPECS_FILE.into(), j.as_bytes().to_vec());
    }
    let b = std::fs::read(fixtures().join("pack/manifest.json")).unwrap();
    let mut m: Manifest = serde_json::from_slice(&b).unwrap();
    m.data_hash = data_hash_of_files(&f);
    PackData::from_files(m, &f).unwrap()
}

fn prog(steps: &str) -> String {
    format!(
        r#"{{"Program": {{"abilities": [{{"label": "x", "when": "Setup", "steps": [{steps}]}}]}}}}"#
    )
}

const LIST: &str = r#"{
  "faction": "rebelalliance", "name": "F", "points": 10,
  "pilots": [
    {"id": "aceone", "ship": "testwing",
     "upgrades": {"talent": ["boostcoil"], "configuration": ["spinvane"]}},
    {"id": "novapilot-xwa", "ship": "testwing", "upgrades": {}}
  ]
}"#;

#[test]
fn no_file_means_empty_programs_and_no_extras() {
    let pack = pack_with(None);
    assert!(!pack.to_files().contains_key(ABILITY_SPECS_FILE));
    let (_, r) = import(LIST, &pack, None).unwrap();
    assert!(r.squad.ships[0].program.is_empty());
    assert!(r.squad.extras.is_empty());
}

#[test]
fn import_fills_programs_sideb_and_extras() {
    let assign = prog(r#"{"Condition": ["Assign", "markedtarget", "This"]}"#);
    let plain = prog(r#"{"Gain": ["This", "Focus", {"N": 1}]}"#);
    let json = format!(
        r#"{{
  "pilots": {{"aceone": {assign}, "novapilot-xwa": {{"None": "no text"}}}},
  "upgrades": {{"boostcoil": {plain}, "spinvane": {plain}, "spinvane-sideb": {{"Same": "spinvane"}}}},
  "conditions": {{"markedtarget": {plain}}}
}}"#
    );
    let pack = pack_with(Some(&json));
    assert!(
        pack.ability_spec_warnings().is_empty(),
        "{:?}",
        pack.ability_spec_warnings()
    );
    // Plik wchodzi do `to_files` bajt w bajt i do `data_hash`.
    assert_eq!(
        pack.to_files().get(ABILITY_SPECS_FILE).unwrap(),
        json.as_bytes()
    );
    let (_, r) = import(LIST, &pack, None).unwrap();
    let ace = &r.squad.ships[0];
    assert_eq!(ace.program.abilities.len(), 1);
    // `None("powód")` nie daje programu.
    assert!(r.squad.ships[1].program.is_empty());
    let up = |x: &str| ace.upgrades.iter().find(|u| u.card.xws == x).unwrap();
    assert!(!up("boostcoil").program.is_empty());
    // `Same` rozwiązane; strona B ma własny program.
    assert_eq!(up("spinvane").program, up("spinvane").program_b);
    assert!(up("boostcoil").program_b.is_empty());
    // Stan przypisywany przez program trafia do `extras` z programem z sekcji `conditions`.
    assert_eq!(r.squad.extras.len(), 1, "{:?}", r.squad.extras);
    let x = &r.squad.extras[0];
    assert_eq!(
        (x.xws.as_str(), x.name.as_str()),
        ("markedtarget", "Marked Target")
    );
    assert_eq!(x.kind, ExtraKind::Condition);
    assert!(!x.program.is_empty());
    r.squad.check().unwrap();
}

#[test]
fn reject_placement_in_choice_after_paying_the_cost() {
    let deploy = prog(
        r#"{"Choose":[
        {"label":"drop","steps":[{"Drop":{"kind":"IonBomb","speed":1}}]},
        {"label":"launch","steps":[{"Launch":{"kind":"IonBomb","speed":5}}]}
    ]}"#,
    );
    let json = format!(r#"{{"upgrades":{{"boostcoil":{deploy}}}}}"#);
    let pack = pack_with(Some(&json));
    let warnings = pack.ability_spec_warnings();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("poza listą główną"));
}

#[test]
fn drop_and_launch_import_one_device_with_its_program() {
    // Każdy szablon ma osobną zdolność, aby silnik sprawdził jego
    // pozycję przed zapłatą, również w przypadku kilku możliwych opcji.
    let deploy = r#"{"Program":{"abilities":[
        {"label":"drop","when":{"Phase":["System","During"]},
         "cost":[{"Charge":1}],"steps":[{"Drop":{"kind":"IonBomb","speed":1}}]},
        {"label":"launch","when":{"Phase":["System","During"]},
         "cost":[{"Charge":1}],"steps":[{"Launch":{"kind":"IonBomb","speed":5}}]}
    ]}}"#;
    let detonate = r#"{"Program":{"abilities":[{
        "label":"Ion Bomb","when":{"Event":["Detonated","This"]},"mode":"Must",
        "steps":[{"Gain":["This","Ion",{"N":3}]}]
    }]}}"#;
    let json = format!(
        r#"{{
        "upgrades":{{"boostcoil":{deploy}}},
        "devices":{{"ionbomb":{detonate}}}
    }}"#
    );
    let mut pack = pack_with(Some(&json));
    pack.conditions.insert(
        0,
        serde_json::from_value(serde_json::json!({
            "xws":"ionbomb", "name":"Ion Bomb", "ability":"Types: Device, Bomb"
        }))
        .unwrap(),
    );
    pack.reindex().unwrap();
    assert!(
        pack.ability_spec_warnings().is_empty(),
        "{:?}",
        pack.ability_spec_warnings()
    );
    let (_, r) = import(LIST, &pack, None).unwrap();
    assert_eq!(r.squad.extras.len(), 1);
    let device = &r.squad.extras[0];
    assert_eq!(device.kind, ExtraKind::Device);
    assert_eq!(device.xws, "ionbomb");
    assert_eq!(device.program.abilities[0].label, "Ion Bomb");
    r.squad.check().unwrap();
}

#[test]
fn bad_entry_is_dropped_and_the_rest_works() {
    let plain = prog(r#"{"Gain": ["This", "Focus", {"N": 1}]}"#);
    let json = format!(
        r#"{{"pilots": {{
  "aceone": {plain},
  "broken": {{"Program": {{"abilities": [{{"label": "x"}}]}}}},
  "nolabel": {},
  "dangling": {{"Same": "missing"}},
  "chain-a": {{"Same": "aceone"}},
  "chain-b": {{"Same": "chain-a"}}
}}}}"#,
        prog("").replace("\"x\"", "\"\"")
    );
    let idx = parse_specs_bytes(json.as_bytes());
    assert!(matches!(
        idx.pilots.get("aceone"),
        Some(SpecEntry::Program(_))
    ));
    // `Same` jednokrokowe: wskazanie na `Same` jest odrzucone (cel musi być programem).
    assert!(matches!(
        idx.pilots.get("chain-a"),
        Some(SpecEntry::Program(_))
    ));
    for k in ["broken", "nolabel", "dangling", "chain-b"] {
        assert!(!idx.pilots.contains_key(k), "{k} nie powinien zostać");
    }
    assert_eq!(idx.warnings.len(), 4, "{:?}", idx.warnings);
    let not_json = parse_specs_bytes(b"[1]");
    assert_eq!(not_json.warnings.len(), 1);
}

#[test]
fn ship_ability_keys_split_same_name_with_different_text() {
    let mut pack = pack_with(None);
    let mk = |xws: &str, ship: &str, text: &str| {
        let mut p = pack.pilots[0].clone();
        p.xws = xws.into();
        p.ship = ship.into();
        p.ship_ability = Some(icewing_data::schema::ShipAbility {
            name: "Heavy Weapon Turret".into(),
            text: text.into(),
        });
        p
    };
    pack.pilots = vec![
        mk("a", "testwing", "Rotate  only front."),
        mk("b", "testwing", "Other text."),
        mk("c", "othership", "Other   text."),
        mk("d", "testwing", "Other text."),
    ];
    let g = ship_ability_groups(&pack.pilots);
    assert_eq!(g.len(), 2);
    // Grupa z większą liczbą pilotów dostaje klucz samej nazwy, druga sufiks statku.
    let big = g.iter().find(|x| x.pilots == 3).unwrap();
    let small = g.iter().find(|x| x.pilots == 1).unwrap();
    assert_eq!(big.key, "heavyweaponturret");
    assert_eq!(small.key, "heavyweaponturret-testwing");
    assert_eq!(big.ships, ["othership", "testwing"]);
    assert_eq!(abilities::normalize_text(" a \n b "), "a b");
}

/// Ręcznie na zbudowanej paczce (`ICEWING_TEST_PACK=<folder paczki> cargo test -p icewing-data
/// --test ability_specs -- --ignored`): eskadra XWS z Garvenem Dreisem dostaje program z paczki.
#[test]
#[ignore = "wymaga zbudowanej paczki (ICEWING_TEST_PACK)"]
fn real_pack_garven_gets_program() {
    let dir = std::env::var("ICEWING_TEST_PACK").expect("ICEWING_TEST_PACK");
    let pack = PackData::load(std::path::Path::new(&dir)).unwrap();
    assert!(pack.ability_spec_warnings().is_empty());
    let list = r#"{"faction": "rebelalliance", "name": "F", "points": 4, "pilots": [
        {"id": "garvendreis-t65xwing", "ship": "t65xwing", "upgrades": {"astromech": ["r2astromech"]}}]}"#;
    let (_, r) = import(list, &pack, None).unwrap();
    let ship = &r.squad.ships[0];
    assert_eq!(ship.program.abilities.len(), 1);
    assert_eq!(ship.program.abilities[0].label, "Give focus");
    assert!(!ship.upgrades[0].program.is_empty());
    r.squad.check().unwrap();
}
