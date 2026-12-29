//! Reguły wydrukowane na kartach obsługiwane przez wspólny import i silnik broni.
use std::path::PathBuf;

use icewing_core::squad::{AttackReq, BarKind, CardAttack, Difficulty, OnHit};
use icewing_core::state::ActionKind;
use icewing_core::xws::Catalog;
use icewing_data::PackData;
use icewing_data::squad::{PackCatalog, import};
use serde_json::json;

fn data() -> PackData {
    let path = std::env::var_os("ICEWING_EFFECTIVE_DIR").expect("ICEWING_EFFECTIVE_DIR");
    PackData::load(&PathBuf::from(path)).unwrap()
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn thread_tracers_have_three_alternative_requirements_and_spend_one_charge() {
    let data = data();
    let catalog = PackCatalog::new(&data, None);
    let ship = catalog.pilot("lukeskywalker").unwrap().unwrap();
    let upgrade = catalog
        .upgrade("xx23sthreadtracers", "Missile", &ship)
        .unwrap();
    assert_eq!(upgrade.charges, 2);
    let attack = upgrade.attack.unwrap();
    assert_eq!(attack.charge_cost, 1);
    assert!(attack.requires.focus && attack.requires.calculate && attack.requires.lock);
    assert_eq!(attack.on_hit, OnHit::NoDamage);
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn weapons_using_only_shared_attack_rules_import_all_their_terms() {
    let data = data();
    let catalog = PackCatalog::new(&data, None);
    let ship = catalog.pilot("lukeskywalker").unwrap().unwrap();
    let no_token = AttackReq::default();
    let lock = AttackReq {
        lock: true,
        ..no_token
    };
    let focus = AttackReq {
        focus: true,
        ..no_token
    };
    let front = "Front Arc";
    let turret = "Single Turret Arc";
    // Obie wersje Dorsal Turret mają inne statystyki. Hotshot dopuszcza R0.
    #[rustfmt::skip]
    let weapons = [
        ("dorsalturret", turret, 2, 1, 2, false, no_token, 0, 0, OnHit::Damage),
        ("dorsalturret-turret", turret, 3, 1, 2, false, no_token, 0, 0, OnHit::Damage),
        ("hotshottailblaster", "Rear Arc", 2, 0, 1, true, no_token, 2, 1, OnHit::Damage),
        ("ioncannon", front, 3, 1, 3, false, no_token, 0, 0, OnHit::Ion),
        ("ioncannonturret", turret, 3, 1, 2, false, no_token, 0, 0, OnHit::Ion),
        ("ionmissiles", front, 3, 2, 3, true, lock, 3, 1, OnHit::Ion),
        ("iontorpedoes", front, 4, 2, 3, true, lock, 2, 1, OnHit::Ion),
        ("jammingbeam", front, 3, 1, 2, false, no_token, 0, 0, OnHit::Jam),
        ("protonrockets", "Bullseye Arc", 5, 1, 2, true, focus, 1, 1, OnHit::Damage),
        ("tractorbeam", front, 3, 1, 3, false, no_token, 0, 0, OnHit::Tractor),
    ];
    for (xws, arc, value, min_range, max_range, ordnance, requires, charges, charge_cost, on_hit) in
        weapons
    {
        let slot = &data.upgrade(xws).unwrap().slot;
        let upgrade = catalog.upgrade(xws, slot, &ship).unwrap();
        assert_eq!(upgrade.card.xws, xws);
        assert!(upgrade.program.is_empty(), "{xws} ma też program");
        assert_eq!(upgrade.charges, charges, "{xws}");
        let attack = CardAttack {
            arc: arc.into(),
            value,
            min_range,
            max_range,
            ordnance,
            requires,
            charge_cost,
            on_hit,
        };
        assert_eq!(upgrade.attack, Some(attack), "{xws}");
        if arc == turret {
            assert!(
                upgrade.bar[0]
                    .iter()
                    .any(|a| a.kind == BarKind::RotateArc && a.color == Difficulty::White),
                "{xws}"
            );
        }
    }
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn legends_actions_retain_color_links_and_equip_requirements() {
    use ActionKind::{Calculate, Coordinate, Jam, Lock};
    use BarKind::{Boost, Standard};
    use Difficulty::{Red, White};
    let data = data();
    let catalog = PackCatalog::new(&data, None);
    let ship = catalog.pilot("lukeskywalker").unwrap().unwrap();
    for (xws, bar) in [
        ("c3po", vec![(Standard(Calculate), White, false)]),
        ("c3po-republic", vec![(Standard(Calculate), White, false)]),
        (
            "c3po-crew",
            vec![
                (Standard(Calculate), White, false),
                (Standard(Coordinate), Red, false),
            ],
        ),
        (
            "sabinewren-command",
            vec![(Standard(Coordinate), Red, false)],
        ),
        ("thrawn-legendsandrelics", vec![(Standard(Jam), Red, false)]),
        (
            "zoriibliss-legendsandrelics",
            vec![(Standard(Jam), White, false)],
        ),
        (
            "r7t1-legendsandrelics",
            vec![(Standard(Lock), White, false), (Boost, Red, true)],
        ),
    ] {
        let u = catalog
            .upgrade(xws, &data.upgrade(xws).unwrap().slot, &ship)
            .unwrap();
        let actual: Vec<_> = u.bar[0]
            .iter()
            .map(|a| (a.kind, a.color, a.linked))
            .collect();
        assert_eq!(actual, bar, "{xws}");
    }
    assert_eq!(
        data.upgrade("sabinewren-command").unwrap().sides[0].slots,
        ["Command", "Crew"],
    );
    let list = json!({"faction":"resistance", "pilots":[
        {"id":"aftabackbar", "upgrades":{"crew":["zoriibliss-legendsandrelics"],"astromech":["r7t1-legendsandrelics"]}}
    ]});
    let (_, imported) = import(&list.to_string(), &data, None).unwrap();
    for reason in [
        "Requires Jam on the action bar",
        "Requires White Lock on the action bar",
    ] {
        assert!(
            imported.warnings.iter().any(|w| w.contains(reason)),
            "{:?}",
            imported.warnings
        );
    }
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn printed_loadouts_keep_their_own_r5d8_and_selfless() {
    let data = data();
    let catalog = PackCatalog::new(&data, None);
    for (pilot, key, charges) in [
        ("jekporkins-battleofyavin", "r5d8-battleofyavin", 2),
        ("jekporkins-swz106", "r5d8", 3),
        ("biggsdarklighter-battleofyavin", "selfless-talent", 0),
        ("oddball-siegeofcoruscant", "selfless", 0),
    ] {
        let ship = catalog.pilot(pilot).unwrap().unwrap();
        let upgrade = ship.upgrades.iter().find(|u| u.card.xws == key).unwrap();
        assert_eq!(upgrade.charges, charges);
        assert_eq!(upgrade.points, 0);
        assert_eq!(
            data.upgrade(key).unwrap().limited,
            i32::from(key != "selfless")
        );
    }
    for u in &data.upgrades {
        if u.dual {
            assert_eq!(u.sides.len(), 2, "{}", u.xws);
        }
    }
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn titles_and_maul_grant_their_actions_and_force() {
    use ActionKind::{Cloak, Coordinate, Jam, Reload};
    use BarKind::{BarrelRoll, Standard};
    use Difficulty::{Purple, Red, White};
    let data = data();
    for (pilot, card, kind, color) in [
        ("emonazzameen", "andrasta", Standard(Reload), White),
        ("4lom", "misthunter", BarrelRoll, White),
        ("cadbane", "xanadublood", Standard(Cloak), Red),
        ("bossk", "maul-crew", Standard(Coordinate), Purple),
        (
            "nutegunray-specialoperatives",
            "lapizcutter-specialoperatives",
            Standard(Jam),
            White,
        ),
    ] {
        let pilot = data.pilot(pilot).unwrap();
        let slot = data.upgrade(card).unwrap().slot.to_lowercase();
        let list = json!({
            "faction":pilot.faction,
            "pilots":[{"id":pilot.xws,"ship":pilot.ship,"upgrades":{slot:[card]}}]
        });
        let (_, resolved) = import(&list.to_string(), &data, None).unwrap();
        let ship = &resolved.squad.ships[0];
        let upgrade = ship.upgrades.iter().find(|u| u.card.xws == card).unwrap();
        assert!(upgrade.program.is_empty(), "{card}");
        assert!(
            upgrade.bar[0]
                .iter()
                .any(|a| a.kind == kind && a.color == color && !a.linked),
            "{card}"
        );
        if card == "maul-crew" {
            assert_eq!((ship.force, ship.force_recover), (1, 1));
        }
    }
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn slot_grants_are_effective_even_if_the_added_card_precedes_the_title() {
    let data = data();
    for (pilot, title, cards, missing) in [
        (
            "bokatankryze",
            "gauntlet",
            json!({"crew":["perceptivecopilot","tacticalofficer"]}),
            "Crew",
        ),
        (
            "emonazzameen",
            "andrasta",
            json!({"device":["protonbombs","ionbombs"]}),
            "Device",
        ),
        (
            "herasyndulla-asf01bwing",
            "b6bladewingprototype",
            json!({"gunner":["hotshotgunner"]}),
            "Gunner",
        ),
        (
            "captainnym",
            "havoc",
            json!({"sensor":["collisiondetector"],"astromech":["r3astromech"]}),
            "Sensor",
        ),
        (
            "captainnym",
            "havoc",
            json!({"sensor":["collisiondetector"],"astromech":["r3astromech"]}),
            "Astromech",
        ),
        (
            "4lom",
            "misthunter",
            json!({"cannon":["ioncannon"]}),
            "Cannon",
        ),
        (
            "cadbane",
            "xanadublood",
            json!({"crew":["perceptivecopilot"], "device":["ionbombs"]}),
            "Device",
        ),
        (
            "cadbane",
            "xanadublood",
            json!({"crew":["perceptivecopilot"], "device":["ionbombs"]}),
            "Crew",
        ),
        (
            "bossk",
            "maul-crew",
            json!({"illicit":["contrabandcybernetics","deadmansswitch"]}),
            "Illicit",
        ),
        (
            "nutegunray-specialoperatives",
            "lapizcutter-specialoperatives",
            json!({"crew":["perceptivecopilot","tacticalofficer"]}),
            "Crew",
        ),
    ] {
        let pilot = data.pilot(pilot).unwrap();
        let card = data.upgrade(title).unwrap();
        let warnings = |upgrades| {
            let list = json!({
                "faction":pilot.faction,
                "pilots":[{"id":pilot.xws,"ship":pilot.ship,"upgrades":upgrades}]
            });
            let (_, resolved) = import(&list.to_string(), &data, None).unwrap();
            resolved.warnings
        };
        let lacks = format!("lacks 1 {missing} slot");
        let before = warnings(cards.clone());
        assert!(
            before.iter().any(|w| w.contains(&lacks)),
            "{title}: {before:?}"
        );
        let mut with_title = cards;
        with_title[card.slot.to_lowercase()] = json!([title]);
        let after = warnings(with_title.clone());
        assert!(
            !after.iter().any(|w| w.contains(" lacks ")),
            "{title}: {after:?}"
        );
        if title == "lapizcutter-specialoperatives" {
            with_title["tactical-relay"] = json!(["kraken"]);
            let after = warnings(with_title);
            assert!(
                after
                    .iter()
                    .any(|w| w.contains("lacks 1 Tactical Relay slot")),
                "{after:?}"
            );
        } else if title == "havoc" {
            with_title["crew"] = json!(["perceptivecopilot"]);
            let after = warnings(with_title);
            assert!(
                after.iter().any(|w| w.contains("lacks 1 Crew slot")),
                "{after:?}"
            );
        }
    }
}
