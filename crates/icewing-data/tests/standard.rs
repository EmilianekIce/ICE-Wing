//! XWA 50P. Uwagi do importu nie zmieniają rozwiązanego składu eskadry.

use std::path::PathBuf;

use icewing_data::PackData;
use icewing_data::schema::{Grant, Restriction, Upgrade};
use icewing_data::squad::import;
use serde_json::{Value, json};

fn fixture() -> PackData {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pack");
    let mut data = PackData::load(&dir).unwrap();
    let set = data.points.get_mut("XWA").unwrap();
    set.revision = "50P22".into();
    set.pilots.get_mut("aceone").unwrap().cost = 16;
    set.pilots.get_mut("novapilot-xwa").unwrap().cost = 16;
    set.pilots
        .insert("rookietwo".into(), set.pilots["aceone"].clone());
    data
}

fn list() -> Value {
    json!({
        "faction":"rebelalliance", "version":"50P-2.2",
        "obstacles":["coreasteroid2","yt2400debris0","gascloud1"],
        "pilots":[
            {"id":"aceone","upgrades":{"talent":["boostcoil"]}},
            {"id":"rookietwo"},
            {"id":"novapilot-xwa"}
        ]
    })
}

fn warnings(data: &PackData, list: &Value) -> Vec<String> {
    let (_, r) = import(&list.to_string(), data, None).unwrap();
    r.squad.check().unwrap();
    r.warnings
}

fn coil(data: &mut PackData) -> &mut Upgrade {
    data.upgrades
        .iter_mut()
        .find(|c| c.xws == "boostcoil")
        .unwrap()
}

#[test]
fn xwa_obstacles_recognize_old_xws_names_and_warn_on_unknown_tokens() {
    let data = fixture();
    let mut list = list();
    list["obstacles"] = json!(["vt49debris2", "vt49decimatordebris2", "gascloud7"]);
    let (parsed, resolved) = import(&list.to_string(), &data, None).unwrap();
    assert_eq!(parsed.obstacles[0], parsed.obstacles[1]);
    assert!(
        resolved
            .warnings
            .iter()
            .any(|w| w.contains("different obstacles"))
    );
    assert!(
        resolved
            .warnings
            .iter()
            .any(|w| w.contains("Unknown obstacle gascloud7"))
    );
    assert_eq!(resolved.warnings.len(), 2);
}

#[test]
fn xwa_standard_uses_current_points_and_three_distinct_obstacles() {
    let mut data = fixture();
    let mut list = list();
    for (cost, over) in [(13, true), (14, false), (18, false), (19, true)] {
        data.points
            .get_mut("XWA")
            .unwrap()
            .pilots
            .get_mut("aceone")
            .unwrap()
            .cost = cost;
        let w = warnings(&data, &list);
        assert_eq!(w.iter().any(|s| s.contains("46–50")), over, "{w:?}");
        assert_eq!(w.len(), usize::from(over), "{w:?}");
    }
    list["pilots"].as_array_mut().unwrap().pop();
    list["obstacles"][1] = list["obstacles"][0].clone();
    list["version"] = "50P-2.1.1".into();
    list["pilots"][0]["points"] = 17.into();
    let w = warnings(&data, &list);
    for part in [
        "46–50",
        "3–8",
        "different obstacles",
        "50P22",
        "17 in the list",
    ] {
        assert!(w.iter().any(|s| s.contains(part)), "{w:?}");
    }
    // Ograniczenia według danych wybranych przez gracza, nie deklaracji z XWS.
    let (_, other) = import(&list.to_string(), &data, Some("AMG")).unwrap();
    assert!(!other.warnings.iter().any(|s| s.contains("XWA")));
    list["pilots"] = json!(vec![json!({"id":"rookietwo"}); 9]);
    assert!(
        warnings(&data, &list)
            .iter()
            .any(|s| s.contains("9 submitted"))
    );
}

#[test]
fn xwa_pilot_is_requires_the_bearer_while_keyword_uses_every_pilot() {
    let mut data = fixture();
    let list = list();
    let mut rule = Restriction {
        pilot_names: vec!["Nova Pilot".into(), "Rookie Two".into()],
        ..Default::default()
    };
    coil(&mut data).restrictions = vec![rule.clone()];
    let w = warnings(&data, &list);
    assert!(w[0].contains("Ace One cannot equip Boost Coil") && w[0].contains("Nova Pilot"));
    rule.pilot_names.push("Ace One".into());
    rule.squad_keywords.push("Bad Batch".into());
    coil(&mut data).restrictions = vec![rule.clone()];
    assert!(warnings(&data, &list)[0].contains("Bad Batch"));
    // Wariant z alternatywą frakcji nie wymaga hasła, jeśli zgadza się frakcja.
    rule.factions.push("rebelalliance".into());
    coil(&mut data).restrictions = vec![rule.clone()];
    assert!(warnings(&data, &list).is_empty());
    rule.factions = vec!["galacticrepublic".into()];
    coil(&mut data).restrictions = vec![rule];
    assert!(warnings(&data, &list)[0].contains("Bad Batch"));
    data.pilots
        .iter_mut()
        .find(|p| p.xws == "novapilot-xwa")
        .unwrap()
        .keywords
        .push("Bad Batch".into());
    assert!(warnings(&data, &list).is_empty());
}

#[test]
fn xwa_restricted_counts_different_printings_on_standard_loadouts() {
    let mut data = fixture();
    let list = list();
    // Dwa różne klucze i ta sama nazwa. W tabeli punktów limit ma tylko
    // ulepszenie do samodzielnego doboru. Obie kopie są na kartach pilotów.
    let other = data
        .upgrades
        .iter_mut()
        .find(|u| u.xws == "spinvane")
        .unwrap();
    other.name = "Boost Coil".into();
    other.standard_loadout_only = true;
    for p in &mut data.pilots {
        if matches!(p.xws.as_str(), "aceone" | "rookietwo") {
            p.standard_loadout = Some(vec!["spinvane".into()]);
        }
    }
    let mut fixed = list;
    fixed["pilots"][0]["upgrades"] = json!({});
    assert!(warnings(&data, &fixed).is_empty());
    data.points
        .get_mut("XWA")
        .unwrap()
        .upgrades
        .get_mut("boostcoil")
        .unwrap()
        .restricted = Some(1);
    let w = warnings(&data, &fixed);
    assert_eq!(w, ["Boost Coil appears 2 times (squad limit 1)."]);
}

#[test]
fn xwa_limited_crosses_card_types_and_zero_loadout_is_a_limit() {
    let mut data = fixture();
    let mut list = list();
    coil(&mut data).name = "Nova Pilot".into();
    coil(&mut data).limited = 1;
    assert!(warnings(&data, &list)[0].contains("Nova Pilot appears 2 times"));
    list["pilots"][2]["upgrades"] = json!({"talent":["boostcoil","boostcoil"]});
    let w = warnings(&data, &list);
    for part in [
        "no loadout points",
        "more than one copy",
        "squad limit 1",
        "Talent slot",
    ] {
        assert!(w.iter().any(|s| s.contains(part)), "{w:?}");
    }
}

#[test]
fn xwa_slots_use_all_grants_and_ignore_linked_or_self_granted_actions() {
    let mut data = fixture();
    let mut list = list();
    let grant: Grant =
        serde_json::from_value(json!({"type":"slot","value":"Modification","amount":1})).unwrap();
    coil(&mut data).sides[0].grants.push(grant);
    list["pilots"][0]["upgrades"]["modification"] = json!(["fluxcap-xwa"]);
    assert!(warnings(&data, &list).is_empty());
    coil(&mut data).sides[0].grants.last_mut().unwrap().amount = Some(-1);
    // Nie powinny zadziałać ani czerwony unik z drugiej części strzałki,
    // ani biały dopalacz dawany przez sprawdzaną kartę.
    for (action, legal) in [("Evade", false), ("Boost", false), ("Barrel Roll", true)] {
        let rule: Restriction = serde_json::from_value(json!({"action":{"type":action}})).unwrap();
        coil(&mut data).restrictions = vec![rule];
        let w = warnings(&data, &list);
        assert!(
            w.iter().any(|s| s.contains("2 Modification slots")),
            "{w:?}"
        );
        assert_eq!(w.iter().any(|s| s.contains("action bar")), !legal, "{w:?}");
    }
}

#[test]
fn xwa_twin_ion_engines_only_waives_the_tie_keyword() {
    let mut data = fixture();
    coil(&mut data).restrictions.push(Restriction {
        keywords: vec!["TIE".into()],
        ..Default::default()
    });
    assert!(
        warnings(&data, &list())
            .iter()
            .any(|s| s.contains("Requires TIE."))
    );
    data.pilots
        .iter_mut()
        .find(|p| p.xws == "aceone")
        .unwrap()
        .ship_ability =
        Some(serde_json::from_value(json!({"name":"Twin Ion Engines","text":"Test"})).unwrap());
    assert!(warnings(&data, &list()).is_empty());
    coil(&mut data).restrictions.push(Restriction {
        keywords: vec!["Clone".into()],
        ..Default::default()
    });
    assert!(
        warnings(&data, &list())
            .iter()
            .any(|s| s.contains("Requires Clone."))
    );
}

#[test]
fn xwa_modified_for_organics_neither_requires_nor_imposes_matching_upgrades() {
    let mut data = fixture();
    coil(&mut data).restrictions.push(Restriction {
        standardized: Some(true),
        ..Default::default()
    });
    let organic = Some(
        serde_json::from_value(json!({"name":"Modified for Organics","text":"Test"})).unwrap(),
    );
    for p in &mut data.pilots {
        if p.xws != "aceone" {
            p.ship_ability = organic.clone();
        }
    }
    assert!(warnings(&data, &list()).is_empty());
    for p in &mut data.pilots {
        p.ship_ability = if p.xws == "aceone" {
            organic.clone()
        } else {
            None
        };
    }
    assert!(warnings(&data, &list()).is_empty());
}

#[test]
fn xwa_standardized_excludes_fixed_loadouts_and_other_ship_abilities() {
    let mut data = fixture();
    let list = list();
    coil(&mut data).restrictions.push(Restriction {
        standardized: Some(true),
        ship_ability: vec!["Test ability".into()],
        ..Default::default()
    });
    for p in &mut data.pilots {
        if p.xws == "novapilot-xwa" {
            p.standard_loadout = Some(vec!["fluxcap-xwa".into()]);
        }
        if p.xws != "rookietwo" {
            p.ship_ability =
                Some(serde_json::from_value(json!({"name":"Test ability","text":"Test"})).unwrap());
        }
    }
    assert!(warnings(&data, &list).is_empty());
    let ability = data.pilot("aceone").unwrap().ship_ability.clone();
    data.pilots
        .iter_mut()
        .find(|p| p.xws == "rookietwo")
        .unwrap()
        .ship_ability = ability;
    assert_eq!(
        warnings(&data, &list),
        ["Rookie Two also requires standardized Boost Coil."]
    );
}

#[test]
#[ignore = "wymaga danych XWA 50P 2.2 po nakładce YASB (ICEWING_EFFECTIVE_DIR)"]
fn xwa_action_color_force_side_and_standardization_follow_the_printed_requirements() {
    use icewing_data::Difficulty::White;
    let dir = std::env::var_os("ICEWING_EFFECTIVE_DIR").expect("ICEWING_EFFECTIVE_DIR");
    let data = PackData::load(&PathBuf::from(dir)).unwrap();
    for (xws, kind, color) in [
        ("synchronizedconsole", "Lock", None),
        ("electroprotonbomb", "Reload", None),
        ("advancedslam", "SLAM", Some(White)),
        ("energyshellcharges", "Calculate", Some(White)),
    ] {
        let actions: Vec<_> = data
            .upgrade(xws)
            .unwrap()
            .restrictions
            .iter()
            .filter_map(|r| r.action.as_ref())
            .map(|a| (a.kind.as_str(), a.difficulty))
            .collect();
        assert_eq!(actions, [(kind, color)], "{xws}");
    }
    for xws in ["graviticwell-legendsandrelics", "enhancedjammingsuite"] {
        assert!(
            data.upgrade(xws)
                .unwrap()
                .restrictions
                .iter()
                .any(|r| r.standardized == Some(true)),
            "{xws}"
        );
    }
    let anger = data.upgrade("roilinganger-legendsandrelics").unwrap();
    assert!(anger.restrictions.iter().any(|r| r.force_side == ["dark"]));
    assert!(anger.restrictions.iter().all(|r| r.keywords.is_empty()));
    let child = data.upgrade("thechild").unwrap().sides[0]
        .force
        .as_ref()
        .unwrap();
    assert_eq!((child.value, child.recovers), (2, Some(0)));
}

#[test]
#[ignore = "wymaga danych XWA 50P 2.2 po nakładce YASB (ICEWING_EFFECTIVE_DIR)"]
fn xwa_december_restrictions_on_effective_cards() {
    let dir = std::env::var_os("ICEWING_EFFECTIVE_DIR").expect("ICEWING_EFFECTIVE_DIR");
    let data = PackData::load(&PathBuf::from(dir)).unwrap();
    let squad = |pilots: Value| {
        warnings(
            &data,
            &json!({
                "faction":"scumandvillainy", "pilots":pilots,
                "obstacles":["coreasteroid2","yt2400debris0","gascloud1"]
            }),
        )
    };
    let han = json!({"id":"hansolo","upgrades":{"crew":["gonky-specialoperatives","echo-specialoperatives"]}});
    let kath = json!({"id":"kathscarlet","upgrades":{"title":["marauder"]}});
    let emon = json!({"id":"emonazzameen","upgrades":{"title":["andrasta"]}});
    let w = squad(json!([han, kath, emon]));
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(w.iter().all(|s| s.contains("Bad Batch")), "{w:?}");
    let w = squad(
        json!([han, {"id":"omega-specialoperatives"}, {"id":"bobafett","upgrades":{"title":["slavei"]}}]),
    );
    assert!(w.is_empty(), "{w:?}");
    for (title, pilot, allowed) in [
        ("marauder", "emonazzameen", false),
        ("andrasta", "kathscarlet", false),
        ("slavei", "kathscarlet", false),
        ("slavei-swz82", "kathscarlet", false),
        ("slavei-swz82", "aurrasing", true),
        ("slavei-swz82", "bobafett", true),
    ] {
        let w = squad(json!([{"id":pilot,"upgrades":{"title":[title]}}]));
        assert_eq!(
            w.iter().any(|s| s.contains("Requires pilot")),
            !allowed,
            "{w:?}"
        );
    }
    let w = squad(
        json!([{"id":"dashrendar-swz103-sl-scumandvillainy"},{"id":"leebo-swz103-sl-scumandvillainy"}]),
    );
    assert!(
        w.iter()
            .any(|s| s.contains("Seeker Missiles appears 2 times (squad limit 1)")),
        "{w:?}"
    );
}
