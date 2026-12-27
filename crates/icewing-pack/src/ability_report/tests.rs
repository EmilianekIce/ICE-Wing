//! Testy czystych funkcji raportu (`check-abilities`); test na paczce jest w `build\tests.rs`.

use super::*;
use crate::ability_src::load;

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
