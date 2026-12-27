//! Dane w pamięci, nakładka YASB i paczka danych (PLAN.md, krok 8b.1). Fikstury syntetyczne:
//! `tests\fixtures\pack` (warstwa bazowa) i `tests\fixtures\yasb` (pliki w układzie YASB).

use icewing_data::overlay::{self, OverlayReport};
use icewing_data::yasb::{self, Cards, matching};
use icewing_data::{
    Bearing, Cost, DataFiles, Difficulty, LoadError, Manifest, PackData, YASB_ALIASES_FILE, bundle,
    data_hash_of_files, read_data_files, to_json_bytes,
};
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn manifest() -> Manifest {
    let b = std::fs::read(fixtures().join("pack/manifest.json")).unwrap();
    serde_json::from_slice(&b).unwrap()
}

fn files() -> DataFiles {
    read_data_files(&fixtures().join("pack/data")).unwrap()
}

fn yasb_text() -> (String, String) {
    let d = fixtures().join("yasb");
    (
        std::fs::read_to_string(d.join(yasb::COMMON_FILE)).unwrap(),
        std::fs::read_to_string(d.join(yasb::EN_FILE)).unwrap(),
    )
}

fn cards() -> Cards {
    let (c, e) = yasb_text();
    let y = yasb::parse(&c, &e).expect("fikstura YASB");
    assert!(y.errors.is_empty(), "{:?}", y.errors);
    y
}

/// Baza z tabelą aliasów wyliczoną z fikstur (tak jak zrobi to `build-data`).
fn base_with_aliases() -> PackData {
    let plain = PackData::from_files(manifest(), &files()).unwrap();
    let d = matching::derive_aliases(&plain, &cards());
    let mut f = files();
    f.insert(YASB_ALIASES_FILE.into(), to_json_bytes(&d.aliases));
    let mut m = manifest();
    m.data_hash = data_hash_of_files(&f);
    PackData::from_files(m, &f).unwrap()
}

#[test]
fn files_round_trip_byte_for_byte() {
    let f = files();
    let m = manifest();
    assert_eq!(data_hash_of_files(&f), m.data_hash);
    let pack = PackData::from_files(m.clone(), &f).unwrap();
    assert_eq!(pack.to_files(), f);
    assert!(pack.yasb_aliases.is_none());
    // `load` korzysta z `from_files`.
    let loaded = PackData::load(&fixtures().join("pack")).unwrap();
    assert_eq!(loaded.to_files(), f);

    // Zmieniony plik: błąd skrótu jak przy `load`.
    let mut bad = f.clone();
    bad.get_mut("factions.json").unwrap().push(b' ');
    assert!(matches!(
        PackData::from_files(m, &bad),
        Err(LoadError::HashMismatch { .. })
    ));
}

#[test]
fn aliases_are_derived_unambiguous_and_searchable() {
    let base = base_with_aliases();
    let t = base.yasb_aliases.as_ref().unwrap();
    assert_eq!(
        t.pilots.get("veteran").map(String::as_str),
        Some("veteran-lsl")
    );
    assert_eq!(
        t.upgrades.get("fluxcapacitor").map(String::as_str),
        Some("fluxcap-xwa")
    );
    assert_eq!(t.conditions.len(), 0);
    // Baza bez nakładki znajduje rekord po aliasie z tabeli.
    assert_eq!(base.pilot("veteran").unwrap().xws, "veteran-lsl");
    assert_eq!(base.upgrade("fluxcapacitor").unwrap().xws, "fluxcap-xwa");
    assert!(base.pilot("nieznany").is_none());

    // Dwie karty bazy -> jedna karta YASB: brak aliasu, wpis w niejednoznacznych.
    let mut b = PackData::from_files(manifest(), &files()).unwrap();
    let mut clone = b.pilot("veteran-lsl").unwrap().clone();
    clone.xws = "veteranclone".into();
    b.pilots.push(clone);
    b.pilots.sort_by(|a, c| a.xws.cmp(&c.xws));
    b.reindex().unwrap();
    let d = matching::derive_aliases(&b, &cards());
    assert!(!d.aliases.pilots.contains_key("veteran"), "{:?}", d.aliases);
    assert!(
        d.ambiguous.iter().any(|a| a.contains("veteran")),
        "{:?}",
        d.ambiguous
    );

    // Z dwóch kart bazy tylko jedna jest w zestawie XWA (YASB opisuje XWA): alias do niej.
    let i = b
        .pilots
        .iter()
        .position(|p| p.xws == "veteranclone")
        .unwrap();
    b.pilots[i].rulesets = vec!["XWA".into()];
    let d = matching::derive_aliases(&b, &cards());
    assert_eq!(d.aliases.pilots["veteran"], "veteranclone");
    assert!(d.mappings.iter().any(|m| m.contains("jedyna karta XWA")));
}

#[test]
fn alias_conflicts_are_invalid() {
    let mut f = files();
    // Alias równy kluczowi innego rekordu.
    let mut t = icewing_data::YasbAliases::default();
    t.pilots.insert("aceone".into(), "rookietwo".into());
    f.insert(YASB_ALIASES_FILE.into(), to_json_bytes(&t));
    let mut m = manifest();
    m.data_hash = data_hash_of_files(&f);
    assert!(matches!(
        PackData::from_files(m.clone(), &f),
        Err(LoadError::Invalid(_))
    ));
    // Alias na nieznany rekord.
    let mut t = icewing_data::YasbAliases::default();
    t.ships.insert("x".into(), "brak".into());
    f.insert(YASB_ALIASES_FILE.into(), to_json_bytes(&t));
    m.data_hash = data_hash_of_files(&f);
    assert!(matches!(
        PackData::from_files(m, &f),
        Err(LoadError::Invalid(_))
    ));
}

fn apply() -> (PackData, OverlayReport) {
    overlay::apply(&base_with_aliases(), &cards())
}

#[test]
fn overlay_takes_yasb_fields_and_keeps_base_ones() {
    let base = base_with_aliases();
    let (eff, rep) = apply();
    assert!(rep.failed.is_none(), "{:?}", rep.failed);
    eff.validate().unwrap();

    // Karta wspólna: tekst, sloty i słowa kluczowe z YASB; model i mod z bazy.
    let ace = eff.pilot("aceone").unwrap();
    assert_eq!(
        ace.ability.as_deref(),
        Some("After you boost, spend 1 [Force].\nThen roll.")
    );
    assert_eq!(ace.slots, ["Talent", "Configuration", "Modification"]);
    assert_eq!(ace.keywords, ["Testwing", "Light Side"]);
    let b_ace = base.pilot("aceone").unwrap();
    assert_eq!(ace.model, b_ace.model);
    assert_eq!(ace.mod_data, b_ace.mod_data);
    assert_eq!(ace.caption, b_ace.caption);
    assert_eq!(ace.force.as_ref().unwrap().side, ["light"]);
    assert_eq!(ace.sources, ["xwd2", "lua", "yasb"]);
    assert!(rep.changed_pilots.contains(&"aceone".to_string()));

    // Statek: statystyki z YASB, tarcza ten sam zbiór (zostaje zapis bazy), model i łuki z bazy.
    let ship = eff.ship("testwing").unwrap();
    let b_ship = base.ship("testwing").unwrap();
    assert_eq!(ship.shields, 2);
    assert!(
        ship.stats
            .iter()
            .any(|s| s.kind == "shields" && s.value == 2)
    );
    assert_eq!(ship.dial, b_ship.dial);
    assert_eq!(rep.dials_same, 1);
    assert_eq!(ship.model, b_ship.model);
    assert_eq!(ship.arcs, b_ship.arcs);
    assert_eq!(ship.mod_move_set, b_ship.mod_move_set);
    assert!(rep.stat_diffs.iter().any(|d| d.contains("testwing")));

    // Zdolność statku i Moc z YASB.
    let nova = eff.pilot("novapilot-xwa").unwrap();
    assert_eq!(nova.ship_ability.as_ref().unwrap().name, "Fixture Chassis");
    assert_eq!(nova.force.as_ref().unwrap().recovers, Some(1));
    assert_eq!(nova.ability.as_deref(), Some("Spend 1 [Force]."));
    assert_eq!(nova.dial, base.pilot("novapilot-xwa").unwrap().dial);

    // Karta tylko w bazie zostaje bez zmian.
    assert_eq!(
        eff.pilot("rookietwo").unwrap(),
        base.pilot("rookietwo").unwrap()
    );

    // Karta z aliasem: scalona pod kluczem bazowym, znajdowana po obu kluczach.
    let vet = eff.pilot("veteran").unwrap();
    assert_eq!(vet.xws, "veteran-lsl");
    assert_eq!(vet.aliases, ["veteran"]);
    assert_eq!(eff.pilot("veteran-lsl").unwrap().xws, "veteran-lsl");
    assert_eq!(vet.text.as_deref(), Some("A veteran from YASB."));
    let ch = vet.charges.as_ref().unwrap();
    assert_eq!((ch.value, ch.recovers), (2, Some(1)));
    assert_eq!(vet.rulesets, ["X2PO"]);
    let flux = eff.upgrade("fluxcapacitor").unwrap();
    assert_eq!(flux.xws, "fluxcap-xwa");
    assert_eq!(
        flux.sides[0].ability.as_deref(),
        Some("While you defend, roll 1 additional [Evade] die.")
    );
    assert_eq!(flux.mod_data, base.upgrade("fluxcap-xwa").unwrap().mod_data);
    // Ładunki bez odnawiania: `recovers: 0` w bazie i brak w YASB znaczą to samo.
    let coil = eff.upgrade("boostcoil").unwrap();
    assert_eq!(
        coil.sides[0].charges,
        base.upgrade("boostcoil").unwrap().sides[0].charges
    );
    assert_eq!(coil.sides[0].ability.as_deref(), Some("YASB coil text."));

    // Karty tylko w YASB dochodzą (bez modelu i obrazu).
    assert_eq!(rep.added_ships, ["cometwing"]);
    assert_eq!(rep.added_pilots, ["cometace"]);
    assert_eq!(rep.added_upgrades, ["shinygadget"]);
    assert_eq!(rep.added_conditions, ["freshmark"]);
    let comet = eff.ship("cometwing").unwrap();
    assert_eq!(comet.size, icewing_data::BaseSize::Medium);
    assert!(comet.model.is_none());
    assert_eq!(comet.sources, ["yasb"]);
    assert!(comet.dial.iter().any(|d| d.speed == 0
        && d.bearing == Bearing::Stationary
        && d.difficulty == Difficulty::Red));
    assert!(
        comet
            .dial
            .iter()
            .any(|d| d.speed == 2 && d.bearing == Bearing::ReverseStraight)
    );
    let ca = eff.pilot("cometace").unwrap();
    assert_eq!(ca.ship, "cometwing");
    assert_eq!(ca.rulesets, ["XWA"]);
    assert!(ca.model.is_none());
    let hull = ca.stats.as_ref().unwrap().iter().find(|s| s.kind == "hull");
    assert_eq!(hull.unwrap().value, 6);
    assert!(rep.warnings.iter().any(|w| w.contains("%NEWICON%")));
    let sg = eff.upgrade("shinygadget").unwrap();
    assert_eq!(sg.name, "Shiny Gadget");
    assert_eq!(sg.restrictions[0].factions, ["rebelalliance"]);
    assert_eq!(
        eff.condition("markedtarget").unwrap().ability.as_deref(),
        Some("YASB condition text.")
    );

    // Tabela aliasów zostaje w danych, bazowy skrót w manifeście.
    assert_eq!(eff.yasb_aliases, base.yasb_aliases);
    assert_eq!(
        eff.manifest.base_hash.as_deref(),
        Some(base.manifest.data_hash.as_str())
    );
    assert_eq!(eff.manifest.data_hash, data_hash_of_files(&eff.to_files()));
    assert_ne!(eff.manifest.data_hash, base.manifest.data_hash);

    // Wynik wczytuje się z własnych plików.
    let again = PackData::from_files(eff.manifest.clone(), &eff.to_files()).unwrap();
    assert_eq!(again.to_files(), eff.to_files());
    assert_eq!(again.pilot("veteran").unwrap().xws, "veteran-lsl");
}

#[test]
fn rejects_bad_key_record_not_whole() {
    let (eff, rep) = apply();
    assert!(
        rep.rejected_records.iter().any(|r| r.contains("../x")),
        "{:?}",
        rep.rejected_records
    );
    assert!(eff.pilots.iter().all(|p| !p.xws.contains('.')));
    assert_eq!(rep.added_pilots, ["cometace"]);
    assert!(
        eff.pilot("aceone")
            .unwrap()
            .sources
            .contains(&"yasb".into())
    );
}

#[test]
fn overlay_is_deterministic_and_idempotent() {
    let base = base_with_aliases();
    let y = cards();
    let (a, _) = overlay::apply(&base, &y);
    let (b, _) = overlay::apply(&base, &y);
    assert_eq!(a.manifest.data_hash, b.manifest.data_hash);
    assert_eq!(a.to_files(), b.to_files());
    let (c, rep) = overlay::apply(&a, &y);
    assert_eq!(c.manifest.data_hash, a.manifest.data_hash);
    assert_eq!(c.to_files(), a.to_files());
    assert_eq!(c.manifest.base_hash, a.manifest.base_hash);
    for (what, v) in [
        ("added_ships", &rep.added_ships),
        ("changed_ships", &rep.changed_ships),
        ("added_pilots", &rep.added_pilots),
        ("changed_pilots", &rep.changed_pilots),
        ("added_upgrades", &rep.added_upgrades),
        ("changed_upgrades", &rep.changed_upgrades),
        ("added_conditions", &rep.added_conditions),
        ("changed_conditions", &rep.changed_conditions),
    ] {
        assert!(v.is_empty(), "{what}: {v:?}");
    }
}

fn points_case(base_rev: &str, yasb_ver: Option<&str>) -> (PackData, OverlayReport) {
    let mut base = base_with_aliases();
    base.points.get_mut("XWA").unwrap().revision = base_rev.into();
    let (c, e) = yasb_text();
    let e = match yasb_ver {
        Some(v) => e.replace("XWA Version: 50P-2.1.1", &format!("XWA Version: {v}")),
        None => e.replace("XWA Version: 50P-2.1.1", "no version here"),
    };
    let y = yasb::parse(&c, &e).unwrap();
    overlay::apply(&base, &y)
}

#[test]
fn xwa_points_always_from_yasb() {
    let cases = [
        (Some("50P-2.2"), "50P22", false),
        (Some("50P-2.2.0"), "50P220", false),
        (Some("50P-2.1.1"), "50P211", false),
        (Some("50P-2.0.9"), "50P209", true),
        (None, "50P211", true),
    ];
    for (ver, revision, warn) in cases {
        let (eff, rep) = points_case("50P211", ver);
        assert!(rep.xwa.used_yasb, "{ver:?}: {:?}", rep.xwa);
        assert_eq!(rep.xwa.base.as_deref(), Some("50P211"));
        assert_eq!(rep.xwa.yasb.as_deref(), ver);
        let x = &eff.points["XWA"];
        assert_eq!(x.revision, revision, "{ver:?}");
        assert_eq!(x.effective_date, "");
        assert_eq!(x.pilots["aceone"].cost, 7);
        assert_eq!(x.pilots["aceone"].loadout, Some(10));
        assert_eq!(
            x.pilots["aceone"].restricted,
            Some(0),
            "pola spoza YASB zostają"
        );
        // Karta bez wpisu w bazie dostaje punkty z YASB.
        assert_eq!(x.pilots["veteran-lsl"].cost, 3);
        assert_eq!(x.pilots["cometace"].cost, 5);
        assert_eq!(x.upgrades["boostcoil"].cost, Cost::Fixed(4));
        // Wpis bazy, którego YASB nie zna, zostaje.
        assert_eq!(x.pilots["ghostpilot"].cost, 2);
        // AMG i X2PO bez zmian.
        let base = base_with_aliases();
        assert_eq!(eff.points["AMG"], base.points["AMG"]);
        assert_eq!(eff.points["X2PO"], base.points["X2PO"]);
        let warned = rep.warnings.iter().any(|w| w.starts_with("punkty XWA"));
        assert_eq!(warned, warn, "{ver:?}: {:?}", rep.warnings);
    }
    // Wersja bazy nieczytelna (fikstura ma `r1`): też z YASB, z ostrzeżeniem.
    let (eff, rep) = overlay::apply(&base_with_aliases(), &cards());
    assert!(rep.xwa.used_yasb);
    assert!(rep.warnings.iter().any(|w| w.starts_with("punkty XWA")));
    assert_eq!(eff.points["XWA"].revision, "50P211");
}

#[test]
fn xwa_restrictions_and_loadouts_come_from_data_and_resolve_aliases() {
    let (common, en) = yasb_text();
    let mut common = common
        .replace("\r\n", "\n")
        .replace(
            "id: 0\n            slot:",
            r#"id: 0
            restrictions: [["IsPilot", ["Ace One", "Ace Two"]]]
            slot:"#,
        )
        .replace(
            "id: 1\n            slot:",
            r#"id: 1
            restrictions: [["FactionOrKeyword", "Squad", "Rebel Alliance"]]
            solitary: true
            also_occupies_upgrades: ["Modification"]
            slot:"#,
        )
        .replace(
            "id: 2\n            slot:",
            r#"id: 2
            restrictions: [["SquadKeyword", "Squad"]]
            ship: ["Test Wing", "Comet Wing"]
            attackt: 2
            range: "1-2"
            slot:"#,
        );
    common.push_str("\nexportObj.restrictedShips = [\n  {name: 'Ace One', limit: 3}\n]\nexportObj.restrictedUpgrades = [{name: 'Flux Capacitor', limit: 1}]\n");
    let mut y = yasb::parse(&common, &en).unwrap();
    assert!(y.errors.is_empty(), "{:?}", y.errors);
    y.pilots[0].slots.push("HardpointShip".into());
    y.pilots[1].upgrades = vec!["Flux Capacitor".into(), "Shiny Gadget".into()];
    let mut base = base_with_aliases();
    let p = base
        .pilots
        .iter_mut()
        .find(|p| p.xws == "novapilot-xwa")
        .unwrap();
    p.standard_loadout = None;
    p.standardized_upgrades
        .push(icewing_data::StandardizedUpgrade {
            name: "Flux Capacitor".into(),
            limited: None,
            charge: None,
        });
    let (data, report) = overlay::apply(&base, &y);
    assert!(report.failed.is_none(), "{report:?}");
    assert_eq!(
        data.pilot("aceone").unwrap().slots,
        ["Talent", "Configuration", "Modification"]
    );
    assert_eq!(
        data.pilot("novapilot-xwa")
            .unwrap()
            .standard_loadout
            .as_ref()
            .unwrap(),
        &["fluxcap-xwa", "shinygadget"]
    );
    assert_eq!(data.points["XWA"].pilots["aceone"].restricted, Some(3));
    assert_eq!(
        data.points["XWA"].upgrades["fluxcap-xwa"].restricted,
        Some(1)
    );
    let coil = data.upgrade("boostcoil").unwrap();
    assert!(
        coil.restrictions
            .iter()
            .any(|r| r.pilot_names == ["Ace One", "Ace Two"])
    );
    let flux = data.upgrade("fluxcapacitor").unwrap();
    assert!(
        flux.restrictions
            .iter()
            .any(|r| r.squad_keywords == ["Squad"] && r.factions == ["rebelalliance"])
    );
    assert!(flux.restrictions.iter().any(|r| r.solitary == Some(true)));
    assert_eq!(flux.sides[0].slots, ["Modification", "Modification"]);
    let gadget = data.upgrade("shinygadget").unwrap();
    assert!(
        gadget
            .restrictions
            .iter()
            .any(|r| r.squad_keywords == ["Squad"] && r.factions.is_empty())
    );
    assert!(
        gadget
            .restrictions
            .iter()
            .any(|r| r.ships == ["testwing", "cometwing"])
    );
    let a = gadget.sides[0].attack.as_ref().unwrap();
    assert_eq!(
        (a.arc.as_str(), a.value, a.minrange, a.maxrange),
        ("Single Turret Arc", 2, Some(1), Some(2))
    );
    let (again, _) = overlay::apply(&data, &y);
    assert_eq!(data.manifest.data_hash, again.manifest.data_hash);
    let mut fresh = y;
    fresh.restricted_upgrades = Some(Default::default());
    let (fresh_data, _) = overlay::apply(&data, &fresh);
    assert_eq!(
        fresh_data.points["XWA"].upgrades["fluxcap-xwa"].restricted,
        None
    );
}

#[test]
fn truncated_coffee_never_panics() {
    let (c, e) = yasb_text();
    let base = base_with_aliases();
    let cut = |s: &str, i: usize| -> String {
        let mut n = s.len() * i / 200;
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        s[..n].to_string()
    };
    let mut ok = 0;
    for i in 0..200 {
        for (cc, ee) in [(cut(&c, i), e.clone()), (c.clone(), cut(&e, i))] {
            if let Ok(y) = yasb::parse(&cc, &ee) {
                ok += 1;
                let (eff, _) = overlay::apply(&base, &y);
                eff.validate().unwrap();
            }
        }
    }
    assert!(ok > 0);
}

#[test]
fn content_hash_of_yasb_sources() {
    let a = overlay::yasb_content_hash(b"ab", b"c");
    let b = overlay::yasb_content_hash(b"a", b"bc");
    assert_ne!(a, b, "granica plików wchodzi do skrótu");
    assert_eq!(a, overlay::yasb_content_hash(b"ab", b"c"));
    assert_eq!(a.len(), 64);
}

#[test]
fn sanity_uses_yasb_counts() {
    let (_, rep) = apply();
    assert_eq!(rep.yasb_counts.pilots, 5);
    assert!(
        overlay::sanity(&rep, None).is_err(),
        "fikstura poniżej progów"
    );
    let small = overlay::SanityLimits {
        min_pilots: 5,
        min_upgrades: 3,
        min_percent_of_previous: 90,
    };
    assert!(overlay::sanity_with(&rep, None, &small).is_ok());
}

#[test]
fn bundle_round_trip_and_rejections() {
    let (eff, _) = apply();
    let files = eff.to_files();
    let manifest = to_json_bytes(&eff.manifest);
    let hash = eff.manifest.data_hash.clone();
    let b = bundle::encode(&manifest, &files);
    let (m, f) = bundle::decode(&b, &hash).unwrap();
    assert_eq!(m, manifest);
    assert_eq!(f, files);
    let back: Manifest = serde_json::from_slice(&m).unwrap();
    let pack = PackData::from_files(back, &f).unwrap();
    assert_eq!(pack.to_files(), files);

    // Zły skrót.
    let wrong = "0".repeat(64);
    assert!(matches!(
        bundle::decode(&b, &wrong),
        Err(bundle::BundleError::HashMismatch { .. })
    ));
    // Nazwa spoza białej listy (skrót policzony razem z nią, żeby nie zasłaniał błędu).
    let mut evil = files.clone();
    evil.insert("../evil.json".into(), b"{}".to_vec());
    let h = data_hash_of_files(&evil);
    let mut m2 = eff.manifest.clone();
    m2.data_hash = h.clone();
    let b2 = bundle::encode(&to_json_bytes(&m2), &evil);
    assert!(matches!(
        bundle::decode(&b2, &h),
        Err(bundle::BundleError::BadName(n)) if n == "../evil.json"
    ));
    // Rozmiar ponad limit (sprawdzany przed dekodowaniem).
    let big = vec![0u8; bundle::MAX_BUNDLE + 1];
    assert!(matches!(
        bundle::decode(&big, &hash),
        Err(bundle::BundleError::TooLarge(_))
    ));
    let mut huge = files.clone();
    huge.insert("points/BIG.json".into(), vec![b' '; bundle::MAX_BUNDLE]);
    let hh = data_hash_of_files(&huge);
    let b3 = bundle::encode(&manifest, &huge);
    assert!(matches!(
        bundle::decode(&b3, &hh),
        Err(bundle::BundleError::TooLarge(_))
    ));
    // Śmieci zamiast paczki.
    assert!(bundle::decode(b"\xff\xff\xff", &hash).is_err());
}
