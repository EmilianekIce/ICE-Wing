//! Testy czystych funkcji raportu (`check-abilities`); test na paczce jest w `build\tests.rs`.

use super::*;
use crate::ability_src::load;

#[test]
fn xwa_includes_unpriced_upgrades_from_both_standard_loadout_sources() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../icewing-data/tests/fixtures/pack");
    let mut d = PackData::load(&path).unwrap();
    let key = "boostcoil";
    let u = d.upgrades.iter_mut().find(|u| u.xws == key).unwrap();
    u.rulesets.clear();
    u.standard_loadout_only = true;
    d.points.get_mut("XWA").unwrap().upgrades.remove(key);
    let included = |d: &PackData| {
        universe(d, &mut vec![])[&Section::Upgrades]
            .iter()
            .any(|c| c.key == key && c.xwa)
    };
    let i = d.pilots.iter().position(|p| p.xws == "aceone").unwrap();
    d.pilots[i].standard_loadout = Some(vec![key.into()]);
    assert!(included(&d));
    d.pilots[i].standard_loadout = None;
    d.points
        .get_mut("XWA")
        .unwrap()
        .pilots
        .get_mut("aceone")
        .unwrap()
        .standard_loadout = Some(vec![key.into()]);
    assert!(included(&d));
    d.pilots[i].standard_loadout = Some(vec![]);
    assert!(!included(&d));
    d.pilots[i].standard_loadout = Some(vec!["unknown".into()]);
    let mut report = Report::default();
    assert!(report.passes());
    universe(&d, &mut report.missing_loadout);
    assert_eq!(report.missing_loadout, ["aceone / unknown"]);
    assert!(!report.passes());
    report.missing_loadout.clear();
    report.untested_xwa.push("upgrades.boostcoil".into());
    assert!(!report.passes());
}

fn program(src: &str) -> CardProgram {
    let s = load(&[(
        "t.ron",
        None,
        &format!("(pilots: {{\"a\": Program(({src}))}})"),
    )])
    .unwrap_or_else(|e| panic!("{e}"));
    match &s.get(Section::Pilots, "a").unwrap().entry {
        SpecEntry::Program(p) => p.clone(),
        _ => unreachable!(),
    }
}

#[test]
fn special_and_name_refs_are_found_in_nested_steps() {
    let p = program(
        r#"abilities: [(label: "x", when: Setup,
            cond: All([CardName(This, "Captain Rex"), ShipType(Each, "t65xwing")]),
            steps: [If(HasCondition(This, "hunted"), [Special(AurraSingTransfer)], [Condition(Assign, "guarded", This)])])]"#,
    );
    assert!(uses_special(&p));
    let refs = name_refs(&p);
    assert!(
        refs.contains(&("CardName", "Captain Rex".to_string())),
        "{refs:?}"
    );
    assert!(refs.contains(&("ShipType", "t65xwing".to_string())));
    assert!(refs.contains(&("HasCondition", "hunted".to_string())));
    assert_eq!(referenced_conditions(&p), ["guarded"]);
    let plain =
        program(r#"abilities: [(label: "x", when: Setup, steps: [Gain(This, Focus, N(1))])]"#);
    assert!(!uses_special(&plain));
    assert!(name_refs(&plain).is_empty());
}
