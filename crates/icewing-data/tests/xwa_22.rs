//! Próba na pełnej migawce YASB 59e296d4, punkty XWA 50P22.
//! ICEWING_EFFECTIVE_DIR wskazuje katalog wersji utworzony przez `data status`.

use std::path::PathBuf;

use icewing_core::xws::Catalog;
use icewing_data::PackData;
use icewing_data::squad::{PackCatalog, import};

fn effective() -> PackData {
    let path = std::env::var_os("ICEWING_EFFECTIVE_DIR").expect("ICEWING_EFFECTIVE_DIR");
    PackData::load(&PathBuf::from(path)).unwrap()
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 z programami urządzeń (ICEWING_EFFECTIVE_DIR)"]
fn device_upgrades_carry_the_right_token_program_into_the_squad() {
    use icewing_core::ability::{Ev, ExtraKind, Mode, Step, Subject, When};
    use icewing_core::geometry::device::DeviceKind::*;

    let data = effective();
    for (kind, charges) in [
        (ProtonBomb, 2),
        (ConcussionBomb, 3),
        (IonBomb, 2),
        (SeismicCharge, 2),
        (Bomblet, 2),
        (ThermalDetonator, 4),
        (ElectroProtonBomb, 1),
        (ConnerNet, 1),
        (ProximityMine, 2),
        (ClusterMine, 1),
    ] {
        let list = serde_json::json!({
            "faction":"rebelalliance",
            "pilots":[{"id":"mirandadoni","ship":"btls8kwing",
                "upgrades":{"device":[kind.upgrade()]}}]
        });
        let (_, imported) = import(&list.to_string(), &data, None).unwrap();
        let sq = imported.squad;
        sq.check().unwrap();
        let card = &sq.ships[0].upgrades[0];
        assert_eq!(card.charges, charges, "{kind:?}");
        assert_eq!(
            card.program.abilities[0].steps,
            [Step::Drop { kind, speed: 1 }]
        );
        assert_eq!(sq.extras.len(), 1, "{kind:?}");
        let token = &sq.extras[0];
        assert_eq!(token.xws, kind.xws());
        assert_eq!(token.kind, ExtraKind::Device);
        assert_eq!(token.program.abilities.len(), 1, "{kind:?}");
        let effect = &token.program.abilities[0];
        assert_eq!(effect.when, When::Event(Ev::Detonated, Subject::This));
        assert_eq!(effect.mode, Mode::Must);
        assert!(!effect.steps.is_empty());
    }
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn training_squads_match_standard_and_each_other() {
    let data = effective();
    for squad in [
        include_str!("../../../docs/scripts/training-rebels.json"),
        include_str!("../../../docs/scripts/training-empire.json"),
    ] {
        let (_, imported) = import(squad, &data, None).unwrap();
        imported.squad.check().unwrap();
        assert_eq!(imported.squad.points, 50);
        assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
        for ship in &imported.squad.ships {
            if data
                .pilot(&ship.pilot.xws)
                .unwrap()
                .ability
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
            {
                assert!(!ship.program.is_empty(), "{}", ship.pilot.xws);
            }
        }
    }
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn reprints_keep_their_own_stats_and_share_only_identical_abilities() {
    let data = effective();
    let catalog = PackCatalog::new(&data, None);
    for (key, source) in [
        ("garvendreis", "garvendreis-t65xwing"),
        ("garvendreis-battleofyavin", "garvendreis-t65xwing"),
        ("hortonsalm-swz106", "hortonsalm"),
        ("jekporkins-swz106", "jekporkins"),
        ("leebo-swz103-rebelalliance", "leebo"),
        ("lukeskywalker-battleofyavin", "lukeskywalker"),
        ("lukeskywalker-swz106", "lukeskywalker"),
        ("norrawexley-btla4ywing", "norrawexley"),
        ("contrail-siegeofcoruscant", "contrail"),
        ("vultskerris-tieininterceptor", "vultskerris"),
        ("fennrau-armedanddangerous", "fennrau"),
        ("l337-escapecraft", "l337"),
        ("longshot-evacuationofdqar", "longshot"),
    ] {
        let original = data.pilot(source).unwrap();
        let printed = data.pilot(key).unwrap();
        assert!(original.ability.is_some());
        assert_eq!(printed.ability, original.ability, "{key}");
        let ship = catalog.pilot(key).unwrap().unwrap();
        assert_eq!(ship.pilot.xws, key);
        assert!(!ship.program.is_empty(), "{key}");
        assert_eq!(
            ship.program,
            catalog.pilot(source).unwrap().unwrap().program,
            "{key}"
        );
        if source == "norrawexley" {
            assert_eq!(
                ship.program.abilities[0].mode,
                icewing_core::ability::Mode::Must
            );
        }
    }
    let ship = catalog.pilot("lukeskywalker").unwrap().unwrap();
    let source = catalog.upgrade("r2astromech", "Astromech", &ship).unwrap();
    assert!(!source.program.is_empty());
    for key in [
        "r2a3-battleofyavin",
        "r2d2",
        "r2d2-battleofyavin",
        "r2f2-battleofyavin",
    ] {
        assert_eq!(
            data.upgrade(key).unwrap().sides[0].ability,
            data.upgrade("r2astromech").unwrap().sides[0].ability,
            "{key}"
        );
        let card = catalog.upgrade(key, "Astromech", &ship).unwrap();
        assert_eq!(card.program, source.program, "{key}");
        assert_eq!(card.charges, if key == "r2d2" { 3 } else { 2 }, "{key}");
    }
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn xwa_22_catalog_loadouts_and_limits() {
    let data = effective();
    let set = &data.points["XWA"];
    assert_eq!(set.revision, "50P22");
    assert_eq!(
        set.upgrades["seekermissiles-legendsandrelics"].restricted,
        Some(1)
    );
    for key in ["sarnath-specialoperatives", "kalani"] {
        let u = data.upgrade(key).unwrap();
        assert!(u.restrictions.iter().any(|r| r.solitary == Some(true)));
        assert!(
            u.restrictions
                .iter()
                .any(|r| r.factions == ["separatistalliance"])
        );
    }

    let catalog = PackCatalog::new(&data, None);
    for p in &data.pilots {
        if p.xws.ends_with("-specialoperatives") || !p.standardized_upgrades.is_empty() {
            let card = catalog.pilot(&p.xws).unwrap().unwrap();
            card.check().unwrap_or_else(|e| panic!("{}: {e:?}", p.xws));
            if !p.standardized_upgrades.is_empty() {
                assert!(p.standard_loadout.is_some(), "{}", p.xws);
                assert!(!card.upgrades.is_empty(), "{}", p.xws);
            }
        }
    }
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn wartime_y_wings_match_the_printed_cards() {
    // XWA BTA-NR2-W Resistance Y-Wing, 26.10.2025, arkusze 2–3.
    let data = effective();
    let catalog = PackCatalog::new(&data, None);
    let chassis = data.ship("btanr2wywing").unwrap();
    assert_eq!(chassis.xws, "btanr2ywing-wartime");
    let pilots = data.pilots.iter().filter(|p| p.ship == chassis.xws);
    assert_eq!(pilots.clone().count(), 10);
    for p in pilots {
        let card = catalog.pilot(&p.xws).unwrap().unwrap();
        assert_eq!(card.attacks.len(), 1, "{}", p.xws);
        assert_eq!(card.attacks[0].arc, "Front Arc");
        assert_eq!(
            (card.attacks[0].value, card.agility, card.hull, card.shields),
            (2, 1, 4, 5),
            "{}",
            p.xws,
        );
        assert_eq!(p.ship_ability.as_ref().unwrap().name, "Devastating Barrage");
        assert!(!card.ship_program.is_empty());
        assert!(card.upgrades.iter().all(|u| u.card.xws != "wartimeloadout"));
    }
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn configurations_replace_the_ship_program_exactly_once() {
    let data = effective();
    let catalog = PackCatalog::new(&data, None);
    for (pilot, upgrade, name) in [
        ("soontirfel", "sensitivecontrols", "Sensitive Controls"),
        ("aftabackbar", "wartimeloadout", "Devastating Barrage"),
        ("tychocelchu", "vectoredcannonsrz1", "Vectored Cannons"),
    ] {
        let p = data.pilot(pilot).unwrap();
        let list = serde_json::json!({
            "faction": p.faction,
            "pilots": [{"id":pilot, "ship":p.ship, "upgrades":{"configuration":[upgrade]}}]
        });
        let (_, imported) = import(&list.to_string(), &data, None).unwrap();
        imported.squad.check().unwrap();
        let card = &imported.squad.ships[0];
        let before = catalog.pilot(pilot).unwrap().unwrap();
        assert_eq!(card.ship_ability_name.as_deref(), Some(name));
        assert_ne!(card.ship_program, before.ship_program, "{upgrade}");
        assert_eq!(card.ship_program.abilities.len(), 1, "{upgrade}");
        assert!(card.upgrades[0].program.is_empty(), "{upgrade}");
        assert_eq!(card.upgrades[0].card.xws, upgrade);
        if upgrade == "wartimeloadout" {
            assert_eq!(card.shields, before.shields + 2);
            assert_eq!(
                card.ship_program.abilities[0].steps,
                [icewing_core::ability::Step::AttackFlag(
                    icewing_core::ability::AttackFlag::CritsProtected
                )]
            );
        }
    }
}

#[test]
#[ignore = "wymaga danych efektywnych XWA 50P22 (ICEWING_EFFECTIVE_DIR)"]
fn xwa_22_turrets_follow_pilot_ship_and_configuration() {
    let data = effective();
    let catalog = PackCatalog::new(&data, None);
    for pilot in &data.pilots {
        if matches!(
            pilot.ship.as_str(),
            "tiewiwhispermodifiedinterceptor"
                | "tiesffighter"
                | "tierbheavy"
                | "firstordertierbheavy"
                | "rz2awing"
        ) {
            let card = catalog.pilot(&pilot.xws).unwrap().unwrap();
            assert!(card.turret_front_rear, "{}", pilot.xws);
        }
    }
    for key in [
        "iotasquadronpilot-specialoperatives",
        "pulse-specialoperatives",
    ] {
        let tie = catalog.pilot(key).unwrap().unwrap();
        assert!(tie.turret_front_rear);
        assert_eq!(tie.turret_slots, ["Cannon"]);
    }
    let tycho = catalog.pilot("tychocelchu").unwrap().unwrap();
    assert_eq!(
        tycho.ship_ability_name.as_deref(),
        Some("Vectored Thrusters")
    );
    assert!(!tycho.ship_program.is_empty());
    let list = r#"{"faction":"rebelalliance","pilots":[
        {"id":"hodo-specialoperatives","ship":"btls8kwing",
         "upgrades":{"configuration":["powerdiverted-specialoperatives"]}},
        {"id":"tychocelchu","ship":"rz1awing",
         "upgrades":{"configuration":["vectoredcannonsrz1"]}}
    ]}"#;
    let (_, imported) = import(list, &data, None).unwrap();
    let hodo = &imported.squad.ships[0];
    assert_eq!(hodo.attacks[0].arc, "Double Turret Arc");
    assert_eq!(hodo.turret_slots, ["Missile", "Torpedo"]);
    assert!(hodo.upgrades[0].dual);
    let rz1 = &imported.squad.ships[1];
    assert_eq!(rz1.ship_ability_name.as_deref(), Some("Vectored Cannons"));
    assert!(rz1.turret_front_rear);
    assert_eq!(rz1.attacks.len(), 1);
    assert_eq!(rz1.attacks[0].arc, "Single Turret Arc");
    assert!(rz1.upgrades[0].attack.is_none());
    assert_ne!(rz1.ship_program, tycho.ship_program);
}
