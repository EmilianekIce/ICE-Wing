//! Interakcje wielu kart podczas importu i weryfikacji eskadry drugiego gracza.

use icewing_core::xws::Resolved;
use icewing_data::PackData;
use icewing_data::squad::{import, matches_pack};
use serde_json::{Value, json};
use std::path::PathBuf;

fn data() -> PackData {
    let path = std::env::var_os("ICEWING_EFFECTIVE_DIR").expect("ICEWING_EFFECTIVE_DIR");
    PackData::load(&PathBuf::from(path)).unwrap()
}

fn resolve(data: &PackData, pilot: &str, upgrades: Value) -> Resolved {
    let card = data.pilot(pilot).unwrap();
    let list = json!({
        "faction": card.faction, "pilots": [{"id":pilot, "upgrades":upgrades}],
        "obstacles":["coreasteroid2","yt2400debris0","gascloud1"]
    });
    let (_, resolved) = import(&list.to_string(), data, None).unwrap();
    assert!(matches_pack(&resolved.squad, data), "{list}");
    resolved
}

#[test]
#[ignore = "wymaga ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn shield_upgrade_and_angled_deflectors_cancel_in_both_orders() {
    let data = data();
    for pair in [
        ["angleddeflectors", "shieldupgrade"],
        ["shieldupgrade", "angleddeflectors"],
    ] {
        let mut r = resolve(&data, "ahhav", json!({"modification":pair}));
        let ship = &mut r.squad.ships[0];
        assert_eq!(ship.upgrades[0].card.xws, pair[0]);
        assert_eq!(ship.upgrades[1].card.xws, pair[1]);
        assert_eq!(ship.shields, 0);
        assert_eq!(ship.upgrade_points(), 11);
        assert!(!r.warnings.iter().any(|w| w.contains("shield value")));
        ship.shields = 1;
        assert!(!matches_pack(&r.squad, &data));
    }
    let r = resolve(&data, "ahhav", json!({"modification":["angleddeflectors"]}));
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("Requires a shield value above 0"))
    );
}

#[test]
#[ignore = "wymaga ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn razor_crest_illicit_catalogue_respects_equipment_and_hidden_choice_integrity() {
    let data = data();
    let equip = |mods: Value| {
        let r = resolve(
            &data,
            "themandalorian",
            json!({
                "title":["razorcrest"], "modification":mods,
                "illicit":["contrabandcybernetics","deadmansswitch"]
            }),
        );
        let i = r.squad.ships[0]
            .upgrades
            .iter()
            .position(|u| u.card.xws == "razorcrest")
            .unwrap();
        let opts = &r.squad.ships[0].upgrades[i].illicit_options;
        assert!(opts.iter().any(|o| o.card.xws == "riggedcargochute"));
        assert!(opts.iter().all(|o| !matches!(
            o.card.xws.as_str(),
            "contrabandcybernetics" | "deadmansswitch"
        )));
        (r.squad, i)
    };
    let (mut plain, i) = equip(json!([]));
    let (with_slam, j) = equip(json!(["burnoutthrusters"]));
    let options = &mut plain.ships[0].upgrades[i].illicit_options;
    assert!(!options.iter().any(|o| o.card.xws == "coaxiumhyperfuel"));
    let coaxium = with_slam.ships[0].upgrades[j]
        .illicit_options
        .iter()
        .find(|o| o.card.xws == "coaxiumhyperfuel")
        .unwrap();
    assert_eq!(coaxium.points, 0);
    // Podstawiamy cały prawidłowy katalog drugiego statku w kolejności z paczki.
    options.clone_from(&with_slam.ships[0].upgrades[j].illicit_options);
    assert!(plain.check().is_ok());
    assert!(!matches_pack(&plain, &data));
}

#[test]
#[ignore = "wymaga ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn another_ship_cannot_supply_a_required_upgrade_or_razor_crests_slam() {
    let data = data();
    let bearer = json!({"id":"themandalorian", "upgrades":{
        "title":["razorcrest"], "talent":["notorious"]
    }});
    let other = json!({"id":"guildbountyhunter", "upgrades":{
        "modification":["burnoutthrusters"], "illicit":["deadmansswitch"]
    }});
    for pilots in [json!([bearer, other]), json!([other, bearer])] {
        let list = json!({"faction":"scumandvillainy", "pilots":pilots});
        let (_, r) = import(&list.to_string(), &data, None).unwrap();
        assert!(matches_pack(&r.squad, &data));
        assert!(
            r.warnings
                .iter()
                .any(|w| w.contains("Requires Illicit equipment"))
        );
        let ship = r
            .squad
            .ships
            .iter()
            .find(|s| s.pilot.xws == "themandalorian")
            .unwrap();
        let options = &ship
            .upgrades
            .iter()
            .find(|u| u.card.xws == "razorcrest")
            .unwrap()
            .illicit_options;
        assert!(!options.iter().any(|o| o.card.xws == "coaxiumhyperfuel"));
        assert!(options.iter().any(|o| o.card.xws == "deadmansswitch"));
    }
}

#[test]
#[ignore = "wymaga ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn configurations_add_slots_and_titles_replace_them_before_restrictions_are_checked() {
    let data = data();
    for (pilot, mut upgrades, slot, kind, key) in [
        (
            "majorvynder",
            json!({"torpedo":["protontorpedoes"]}),
            "Torpedo",
            "configuration",
            "os1arsenalloadout",
        ),
        (
            "majorvynder",
            json!({"missile":["concussionmissiles","homingmissiles"]}),
            "Missile",
            "configuration",
            "os1arsenalloadout",
        ),
        (
            "majorvynder",
            json!({"cannon":["jammingbeam"]}),
            "Cannon",
            "configuration",
            "xg1assaultconfiguration",
        ),
        (
            "contrail",
            json!({"device":["protonbombs"]}),
            "Device",
            "configuration",
            "alpha3bbesh",
        ),
        (
            "dengar",
            json!({"astromech":["r5astromech"],"modification":["sparepartscanisters"]}),
            "Astromech",
            "title",
            "punishingone",
        ),
    ] {
        let before = resolve(&data, pilot, upgrades.clone());
        let warning = format!("lacks 1 {slot} slot");
        assert!(
            before.warnings.iter().any(|w| w.contains(&warning)),
            "{key}: {:?}",
            before.warnings
        );
        upgrades[kind] = json!([key]);
        let mut after = resolve(&data, pilot, upgrades.clone());
        assert!(
            !after
                .warnings
                .iter()
                .any(|w| w.contains(" lacks ") || w.contains(" cannot equip ")),
            "{key}: {:?}",
            after.warnings
        );
        let equipped = after.squad.ships[0]
            .upgrades
            .iter_mut()
            .find(|u| u.card.xws == key)
            .unwrap();
        equipped.points += 1;
        assert!(!matches_pack(&after.squad, &data), "{key}");
        if key == "punishingone" {
            upgrades["crew"] = json!(["perceptivecopilot"]);
            let extra = resolve(&data, pilot, upgrades);
            assert!(
                extra
                    .warnings
                    .iter()
                    .any(|w| w.contains("lacks 1 Crew slot"))
            );
        }
    }
}

#[test]
#[ignore = "wymaga ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn required_equipment_uses_the_bearers_cards() {
    let data = data();
    for (pilot, mut upgrades, required, key) in [
        (
            "wedgeantilles",
            json!({"talent":["backwardstailslide"]}),
            "Configuration",
            "servomotorsfoils",
        ),
        (
            "dengar",
            json!({"title":["punishingone"], "modification":["sparepartscanisters"]}),
            "Astromech",
            "r5astromech",
        ),
        (
            "themandalorian",
            json!({"title":["razorcrest"], "talent":["notorious"]}),
            "Illicit",
            "deadmansswitch",
        ),
    ] {
        let warning = format!("Requires {required} equipment");
        let before = resolve(&data, pilot, upgrades.clone());
        assert!(
            before.warnings.iter().any(|w| w.contains(&warning)),
            "{pilot}: {:?}",
            before.warnings
        );
        upgrades[required.to_lowercase()] = json!([key]);
        let after = resolve(&data, pilot, upgrades);
        assert!(
            !after.warnings.iter().any(|w| w.contains(&warning)),
            "{pilot}: {:?}",
            after.warnings
        );
    }
}

#[test]
#[ignore = "wymaga ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn weapon_hardpoint_accepts_one_whole_card_not_half_of_barrage_rockets() {
    let data = data();
    for (missiles, missing) in [
        (json!(["barragerockets"]), true),
        (json!(["diamondboronmissiles"]), true),
        (json!(["concussionmissiles", "homingmissiles"]), false),
        (json!(["homingmissiles", "concussionmissiles"]), false),
    ] {
        let r = resolve(&data, "venisadoza", json!({"missile": missiles}));
        assert_eq!(
            r.warnings
                .iter()
                .any(|w| w.contains("lacks 1 Missile slot")),
            missing,
            "{missiles}: {:?}",
            r.warnings
        );
    }
}

#[test]
#[ignore = "wymaga ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn vectored_cannons_replaces_the_original_ability_and_arc_alongside_a_missile() {
    let data = data();
    let original = resolve(&data, "arvelcrynyd", json!({"missile":["homingmissiles"]}));
    let mut r = resolve(
        &data,
        "arvelcrynyd",
        json!({
            "configuration":["vectoredcannonsrz1"], "missile":["homingmissiles"]
        }),
    );
    let base = &original.squad.ships[0];
    let ship = &mut r.squad.ships[0];
    assert_eq!(
        base.ship_ability_name.as_deref(),
        Some("Vectored Thrusters")
    );
    assert_eq!(ship.ship_ability_name.as_deref(), Some("Vectored Cannons"));
    assert_eq!(base.attacks[0].arc, "Front Arc");
    assert_eq!(ship.attacks[0].arc, "Single Turret Arc");
    assert_eq!(base.attacks[0].value, ship.attacks[0].value);
    assert!(ship.turret_front_rear);
    assert_eq!(
        ship.upgrades.iter().filter(|u| u.attack.is_some()).count(),
        1
    );
    assert_ne!(base.ship_program, ship.ship_program);
    ship.ship_program = base.ship_program.clone();
    assert!(!matches_pack(&r.squad, &data));
}
