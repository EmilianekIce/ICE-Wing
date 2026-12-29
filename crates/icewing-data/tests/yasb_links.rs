//! Porównanie permalinków YASB v10 z importem XWS na tych samych kartach.

use std::path::PathBuf;

use icewing_data::PackData;
use icewing_data::squad::{import, matches_pack};
use icewing_data::yasb::{self, COMMON_FILE, EN_FILE, links::LinkIndex};

fn fixture() -> (LinkIndex, PackData) {
    let index = LinkIndex::from_sources(
        include_str!("fixtures/yasb/cards-common.coffee"),
        include_str!("fixtures/yasb/cards-en.coffee"),
    )
    .unwrap();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pack");
    (index, PackData::load(&dir).unwrap())
}

#[test]
fn zero_ids_empty_slots_and_encoded_text_use_the_selected_points() {
    let (index, data) = fixture();
    let link = concat!(
        "https://yasb.app/?f=Rebel%20Alliance&d=v10ZsZ50Z0X0WWY1XW",
        "&sn=Ace+%26+Nova&obs=gascloud1%2Ccoreasteroid2%2Cpomdebris3"
    );
    let (list, resolved) = index.import(link, &data, Some("XWA")).unwrap();
    assert_eq!(list.name, "Ace & Nova");
    assert_eq!(list.obstacles, ["gascloud1", "coreasteroid2", "pomdebris3"]);
    assert_eq!(list.pilots[0].id, "aceone");
    assert_eq!(list.pilots[1].id, "novapilot-xwa");
    assert_eq!(resolved.squad.ships[0].upgrades[0].card.xws, "boostcoil");
    assert!(resolved.squad.ships[1].upgrades.is_empty());
    // Źródło identyfikatorów podaje 7 + 4, aktywna tabela punktów 6 + 4.
    assert_eq!(resolved.squad.points, 10);
    assert!(matches_pack(&resolved.squad, &data));
}

#[test]
fn unknown_or_retired_ids_do_not_silently_drop_cards() {
    let (index, data) = fixture();
    for ships in ["0XWWY5X", "0XWWY99999X", "0X99999WW"] {
        let link = format!("https://yasb.app/?f=Rebel%20Alliance&d=v10ZsZ50Z{ships}&sn=Test&obs=");
        assert!(index.import(&link, &data, None).is_err(), "{link}");
    }
}

#[test]
fn malformed_and_quickbuild_links_are_not_interpreted_as_regular_pilots() {
    let (index, data) = fixture();
    for squad in [
        "v10ZqZ8Z0X1",
        "v10ZeZ100Z0X",
        "v8ZsZ200Z0X",
        "v10ZsZ50Z",
        "v10ZsZ50Z0XWY1",
        "v10ZsZ50Z0XW-1",
        "v10ZsZ50Z0XX1",
        "v10ZsZ50Z0XYY1X",
    ] {
        let link = format!("https://yasb.app/?f=Rebel%20Alliance&d={squad}");
        assert!(index.import(&link, &data, None).is_err(), "{link}");
    }
}

#[test]
fn earlier_links_recalculate_points_with_a_warning() {
    let (index, data) = fixture();
    let link = "https://raithos.github.io/?f=Rebel+Alliance&d=v9ZsZ20Z0X0WWXY1XWXY";
    let (list, resolved) = index.import(link, &data, Some("XWA")).unwrap();
    assert_eq!(list.points, None);
    assert_eq!(resolved.squad.points, 10);
    assert!(resolved.warnings.iter().any(|w| w.contains("YASB format")));
}

fn effective() -> (LinkIndex, PackData) {
    let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&dir).unwrap();
    let (common, en) = sources(&data);
    let index = LinkIndex::from_sources(&common, &en).unwrap();
    (index, data)
}

fn sources(data: &PackData) -> (String, String) {
    let sha = &data.manifest.yasb.as_ref().unwrap().sha;
    assert!(sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()));
    let src = PathBuf::from(std::env::var_os("ICEWING_TEST_PACK").unwrap())
        .join("yasb")
        .join(sha);
    (
        std::fs::read_to_string(src.join(COMMON_FILE)).unwrap(),
        std::fs::read_to_string(src.join(EN_FILE)).unwrap(),
    )
}

#[test]
#[ignore = "wymaga ICEWING_TEST_PACK i ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn yasb_ids_distinguish_crew_factions_and_slots() {
    let (index, data) = effective();
    for (faction, code, slot, xws) in [
        ("rebelalliance", "42X18", "Crew", "c3po"),
        ("resistance", "244X191", "Crew", "c3po-crew"),
        ("galacticrepublic", "342X254", "Crew", "c3po-republic"),
        ("scumandvillainy", "89X22", "Crew", "chewbacca-crew"),
        ("rebelalliance", "42X56", "Crew", "r2d2-crew"),
        ("rebelalliance", "4X3", "Astromech", "r2d2"),
        ("rebelalliance", "42X57", "Crew", "sabinewren"),
        ("rebelalliance", "42X379", "Gunner", "sabinewren-gunner"),
        ("rebelalliance", "42X422", "Command", "sabinewren-crew"),
    ] {
        let link = format!("https://yasb.app/?f={faction}&d=v10ZsZ50Z{code}");
        let (_, cards) = index.import(&link, &data, None).unwrap();
        let ship = &cards.squad.ships[0];
        assert_eq!(ship.faction, faction);
        assert_eq!(ship.upgrades.len(), 1);
        let upgrade = &ship.upgrades[0];
        assert_eq!(upgrade.card.xws, xws, "{link}");
        assert_eq!(upgrade.slot, slot, "{link}");
        assert_eq!(
            &upgrade.program,
            data.upgrade_program(xws, false).unwrap(),
            "{link}"
        );
    }
}

#[test]
#[ignore = "wymaga ICEWING_TEST_PACK i ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn every_supported_yasb_export_resolves_the_intended_card_and_fixed_loadout() {
    let (index, data) = effective();
    let (common, en) = sources(&data);
    let aliases = data.yasb_aliases.as_ref().unwrap();
    let cards = icewing_data::overlay::without_excluded(
        &yasb::parse(&common, &en).unwrap(),
        &aliases.excluded,
    );
    let mut by_name = std::collections::BTreeMap::new();
    let mut upgrades = 0;
    for u in &cards.upgrades {
        let key = match u.name.as_str() {
            // Oba wydania mają ten sam klucz eksportu co zwykły członek załogi Scum.
            "Chewbacca (BoY)" => "chewbacca-battleofyavin",
            "Chewbacca (AaD)" => "chewbacca-armedanddangerous",
            _ => aliases.upgrades.get(&u.xws).unwrap_or(&u.xws).as_str(),
        };
        assert!(by_name.insert(u.name.as_str(), key).is_none());
        if u.standard_loadout_only {
            continue;
        }
        // Stały pilot testowy. Liczy się tożsamość z linku, niezależnie
        // od ostrzeżeń o kosztach i legalności wyposażenia w eskadrze.
        let link = format!("https://yasb.app/?f=rebelalliance&d=v10ZsZ50Z42X{}", u.id);
        let (list, resolved) = index.import(&link, &data, None).unwrap();
        let card = &resolved.squad.ships[0].upgrades[0];
        assert_eq!(list.pilots[0].upgrades[0].1, u.xws, "{}", u.name);
        assert_eq!(card.card.xws, key, "{}", u.name);
        let slot = if u.slot == "Force" {
            "Force Power"
        } else {
            &u.slot
        };
        assert_eq!(card.slot, slot, "{}", u.name);
        upgrades += 1;
    }
    let mut fixed = 0;
    for p in &cards.pilots {
        let link = format!("https://yasb.app/?f={}&d=v10ZsZ50Z{}X", p.faction, p.id);
        let (list, resolved) = index.import(&link, &data, None).unwrap();
        let ship = &resolved.squad.ships[0];
        assert_eq!(list.pilots[0].id, p.xws);
        assert_eq!(
            &ship.pilot.xws,
            aliases.pilots.get(&p.xws).unwrap_or(&p.xws)
        );
        assert_eq!(ship.faction, p.faction, "{}", p.name);
        let mut actual: Vec<_> = ship.upgrades.iter().map(|u| u.card.xws.as_str()).collect();
        let mut expected: Vec<_> = p.upgrades.iter().map(|n| by_name[n.as_str()]).collect();
        actual.sort_unstable();
        expected.sort_unstable();
        assert_eq!(actual, expected, "{}", p.name);
        fixed += usize::from(!expected.is_empty());
    }
    assert!(cards.pilots.len() >= 700 && upgrades >= 400 && fixed >= 116);
    println!(
        "YASB: {} pilots, {fixed} fixed loadouts, {upgrades} standalone upgrades",
        cards.pilots.len()
    );
}

fn compare(index: &LinkIndex, data: &PackData, link: &str, xws: &str) {
    let (list, resolved) = index.import(link.trim(), data, None).unwrap();
    let (expected, cards) = import(xws, data, None).unwrap();
    assert_eq!(list.obstacles, expected.obstacles, "{link}");
    assert_eq!(list.pilots.len(), expected.pilots.len());
    for (pilot, other) in list.pilots.iter().zip(&expected.pilots) {
        assert_eq!(pilot.id, other.id, "{link}");
        assert_eq!(pilot.upgrades, other.upgrades, "{}", pilot.id);
    }
    assert_eq!(resolved.squad.points, 50);
    assert_eq!(resolved.squad, cards.squad, "{link}");
    assert_eq!(resolved.warnings, cards.warnings, "{link}");
    assert!(matches_pack(&resolved.squad, data));
}

#[test]
#[ignore = "wymaga ICEWING_TEST_PACK i ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn training_links_match_both_patrols_including_repeated_pilots_and_obstacles() {
    let (index, data) = effective();
    compare(
        &index,
        &data,
        include_str!("../../../docs/scripts/yasb-rebels.txt"),
        include_str!("../../../docs/scripts/training-rebels.json"),
    );
    compare(
        &index,
        &data,
        include_str!("../../../docs/scripts/yasb-empire.txt"),
        include_str!("../../../docs/scripts/training-empire.json"),
    );
}

#[test]
#[ignore = "wymaga ICEWING_TEST_PACK i ICEWING_EFFECTIVE_DIR z danymi XWA 50P22"]
fn fixed_loadout_force_and_special_operatives_match_xws() {
    let (index, data) = effective();
    // Wedge (BoY) ma w linku cztery identyfikatory, w XWS wyposażenie wynika z karty.
    compare(
        &index,
        &data,
        concat!(
            "https://yasb.app/?f=Rebel%20Alliance&d=v10ZsZ50Z",
            "558X475W125W136W481Y4X73WWWWW142Y9X127WWWW142Y0XW0WWW142",
            "&sn=Red%20flight&obs=coreasteroid0,coreasteroid1,coreasteroid2"
        ),
        r#"{"name":"Red flight","faction":"rebelalliance","points":50,
            "obstacles":["coreasteroid0","coreasteroid1","coreasteroid2"],
            "pilots":[
                {"id":"wedgeantilles-battleofyavin"},
                {"id":"lukeskywalker","upgrades":{"force-power":["instinctiveaim"],"configuration":["servomotorsfoils"]}},
                {"id":"thanekyrell","upgrades":{"talent":["predator"],"configuration":["servomotorsfoils"]}},
                {"id":"cavernangelszealot","upgrades":{"astromech":["chopper"],"configuration":["servomotorsfoils"]}}
            ]}"#,
    );
    compare(
        &index,
        &data,
        concat!(
            "https://yasb.app/?f=Resistance&d=v10ZsZ50Z",
            "744X172WWWWWY745XWW358WWWY746XWWW186WWY747X127WWWWW105WY748XWWWWW",
            "&sn=Aces&obs=gascloud5,gascloud1,gascloud3"
        ),
        r#"{"name":"Aces","faction":"resistance","points":50,
            "obstacles":["gascloud5","gascloud1","gascloud3"],
            "pilots":[
                {"id":"bokeevil-specialoperatives","upgrades":{"talent":["heroic"]}},
                {"id":"freyafenris-specialoperatives","upgrades":{"astromech":["r2d2-resistance"]}},
                {"id":"griffhalloran-specialoperatives","upgrades":{"tech":["advancedoptics"]}},
                {"id":"hypefazon-specialoperatives","upgrades":{"talent":["predator"],"modification":["afterburners"]}},
                {"id":"torradoza-specialoperatives"}
            ]}"#,
    );
    compare(
        &index,
        &data,
        concat!(
            "https://yasb.app/?f=Separatist%20Alliance&d=v10ZsZ50Z",
            "306XW659WWY344XWWY344XWWY344XWWY344XWW",
            "&sn=Relay&obs=gascloud1,coreasteroid5,pomdebris3"
        ),
        r#"{"name":"Relay","faction":"separatistalliance","points":50,
            "obstacles":["gascloud1","coreasteroid5","pomdebris3"],
            "pilots":[
                {"id":"wattambor","upgrades":{"tactical-relay":["sarnath-specialoperatives"]}},
                {"id":"skakoanace"},{"id":"skakoanace"},{"id":"skakoanace"},{"id":"skakoanace"}
            ]}"#,
    );
}
