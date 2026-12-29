//! Test całego `build-data` na syntetycznych fiksturach (`tests\fixtures\`).

use super::*;
use icewing_data::overlay;

/// SHA ze znacznika fikstury YASB (`tests\fixtures\yasb\.icewing-source.json`).
const FIXTURE_SHA: &str = "0123456789abcdef0123456789abcdef01234567";

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn tmp(name: &str) -> PathBuf {
    let out = std::env::temp_dir().join(format!("icewing-pack-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    out
}

fn build_with(out: &Path, yasb: bool, legacy: bool, amg: bool) {
    build_flags(out, yasb, legacy, amg, false, false);
}

fn build_flags(out: &Path, yasb: bool, legacy: bool, amg: bool, epic: bool, non_xwa: bool) {
    build_specs(
        out,
        (yasb, legacy, amg, epic, non_xwa),
        crate::ability_src::Specs::default(),
    );
}

fn build_specs(
    out: &Path,
    (yasb, legacy, amg, epic, non_xwa): (bool, bool, bool, bool, bool),
    ability_specs: crate::ability_src::Specs,
) {
    let f = fixtures();
    let ov = std::fs::read_to_string(f.join("overrides.json")).unwrap();
    run(&Args {
        xwd2: f.join("xwd2"),
        points: f.join("points"),
        mod_root: f.join("mod"),
        out: out.to_path_buf(),
        yasb: yasb.then(|| f.join("yasb")),
        legacy,
        amg,
        epic,
        non_xwa,
        overrides: overrides::parse(&ov).unwrap(),
        abilities: crate::abilities::parse(
            &std::fs::read_to_string(f.join("abilities.json")).unwrap(),
        )
        .unwrap(),
        ability_specs,
    })
    .expect("build-data na fiksturze");
}

#[test]
fn builtin_overrides_parse() {
    let ov = overrides::builtin().unwrap();
    assert!(ov.texts.upgrades.contains_key("r7t1-legendsandrelics"));
    assert!(!ov.texts.pilots.contains_key("niteowlliberator"));
}

/// Dane efektywne tak, jak policzy je aplikacja: baza z `data\` + migawka z `yasb\<sha>\`.
fn effective(out: &Path) -> d::PackData {
    let base = d::PackData::load(out).unwrap();
    let dir = out
        .join("yasb")
        .join(&base.manifest.yasb.as_ref().unwrap().sha);
    let common = std::fs::read(dir.join("cards-common.coffee")).unwrap();
    let en = std::fs::read(dir.join("cards-en.coffee")).unwrap();
    let cards = yasbsrc::parse_files(&common, &en).unwrap();
    let (eff, rep) = overlay::apply(&base, &cards);
    assert!(rep.failed.is_none());
    eff
}

#[test]
fn builds_fixture_pack() {
    let out = tmp("base");
    build_with(&out, true, false, false);
    let pack = d::PackData::load(&out).expect("wczytanie paczki");
    let first_hash = pack.manifest.data_hash.clone();

    // Warstwa bazowa: bez kart wyłącznie Legacy (gizmowing2023, veteran-lsl, gizmopilot-lsl)
    // i wyłącznie AMG (rookietwo: punkty tylko w AMG, brak w XWA i w YASB; spinvane zostaje: w AMG ma koszt "?",
    // czyli nie ma punktów).
    assert_eq!(pack.ships.len(), 1);
    let ship = pack.ship("testwing").unwrap();
    assert_eq!(ship.mod_xws.as_deref(), Some("testwingmod"));
    let model = ship.model.as_ref().unwrap();
    assert_eq!(
        model.mesh.as_deref(),
        Some("assets/ships-v2/small/testwing/Test Wing.obj")
    );
    assert_eq!(model.states.len(), 2);
    assert_eq!(model.states[0].mesh, None);
    assert_eq!(model.states[1].z_rot, 180);
    assert_eq!(model.peg.as_deref(), Some("testpeg"));
    let arcs = ship.arcs.as_ref().unwrap();
    assert_eq!(arcs.turrets[0].mount.as_deref(), Some("main"));
    assert_eq!(arcs.cannon_follows.as_deref(), Some("main"));
    assert_eq!(ship.dial.len(), 7);
    assert_eq!(ship.actions[1].linked.as_ref().unwrap().kind, "Lock");

    let names: Vec<&str> = pack.pilots.iter().map(|p| p.xws.as_str()).collect();
    assert_eq!(names, ["aceone", "novapilot-xwa"]);
    let ace = pack.pilot("aceone").unwrap();
    assert_eq!(ace.rulesets, ["XWA"]);
    assert_eq!(ace.ship, "testwing");
    assert_eq!(ace.model.as_ref().unwrap().texture.as_deref(), Some("red"));
    assert_eq!(ace.sources, ["xwd2", "lua"]);
    assert!(pack.pilot("rookietwo").is_none());
    let nova = pack.pilot("novapilot-xwa").unwrap();
    assert_eq!(nova.rulesets, ["XWA"]);
    assert_eq!(nova.ship, "testwing");
    assert_eq!(nova.slots, ["Talent", "Modification"]);
    assert_eq!(nova.dial.as_ref().unwrap().len(), 2);
    assert_eq!(nova.force.as_ref().unwrap().value, 1);
    assert_eq!(nova.standardized_upgrades[0].name, "Boost Coil");
    let shields = nova
        .stats
        .as_ref()
        .unwrap()
        .iter()
        .find(|s| s.kind == "shields")
        .unwrap();
    assert_eq!(shields.value, 2);
    assert_eq!(nova.actions.len(), 2);
    // Baza nie ma tekstów YASB.
    assert_eq!(nova.ability, None);
    assert!(!nova.sources.contains(&"yasb".to_string()));

    let names: Vec<&str> = pack.upgrades.iter().map(|u| u.xws.as_str()).collect();
    assert_eq!(
        names,
        [
            "boostcoil",
            "boostcoil2",
            "fluxcap-xwa",
            "gearbox-battleofyavin",
            "spinvane",
            "twinbox-battleofyavin"
        ]
    );
    let vane = pack.upgrade("spinvane").unwrap();
    assert!(vane.dual && vane.mod_data.execute_options);
    assert_eq!(vane.mod_data.card_back.as_deref(), Some("Config Dual"));
    assert_eq!(vane.rulesets, ["XWA"]);
    let flux = pack.upgrade("fluxcap-xwa").unwrap();
    assert_eq!(flux.rulesets, ["XWA"]);
    assert_eq!(flux.mod_data.stat_mods.get("shd"), Some(&1));
    assert_eq!(flux.restrictions[0].factions, ["rebelalliance"]);
    assert_eq!(
        pack.upgrade("boostcoil").unwrap().mod_data.add_actions,
        ["B"]
    );

    // Zestawy: tylko XWA (domyślny); AMG tylko z --amg, X2PO tylko z --legacy.
    assert_eq!(pack.rulesets.default, "XWA");
    let ids: Vec<&str> = pack
        .rulesets
        .rulesets
        .iter()
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(ids, ["XWA"]);
    assert!(!out.join("data/points/X2PO.json").exists());
    assert!(!out.join("data/points/AMG.json").exists());
    assert_eq!(pack.points_set(None).unwrap().id, "XWA");
    assert!(!pack.points.contains_key("AMG"));
    // Punkty bazowe XWA z xwing-points (YASB dochodzi dopiero w danych efektywnych).
    assert_eq!(pack.points["XWA"].revision, "r1");

    // Aliasy w danych bazowych i wyszukiwanie po kluczu YASB.
    let al = pack.yasb_aliases.as_ref().unwrap();
    assert_eq!(al.upgrades["fluxcapacitor"], "fluxcap-xwa");
    assert_eq!(al.upgrades["gearbox-talent"], "gearbox-battleofyavin");
    // Dopasowanie po wydaniu "(BoY)" mimo innego slotu (jak Sensor Jammer w YASB).
    assert_eq!(al.upgrades["twinbox-sensor"], "twinbox-battleofyavin");
    assert!(!al.upgrades.contains_key("dupthing-crew"));
    assert!(al.pilots.is_empty());
    assert_eq!(pack.upgrade("fluxcapacitor").unwrap().xws, "fluxcap-xwa");

    // Manifest: data\ to baza; skrót danych efektywnych w manifest.yasb.
    assert_eq!(
        pack.manifest.base_hash.as_deref(),
        Some(first_hash.as_str())
    );
    let y = pack.manifest.yasb.clone().unwrap();
    assert_eq!(y.sha, FIXTURE_SHA);
    assert_eq!(y.xwa_version.as_deref(), Some("50P-2.1.1"));
    assert_eq!(y.content_hash.len(), 64);
    let eff_hash = y.effective_hash.clone().unwrap();
    assert_ne!(eff_hash, first_hash);
    assert!(pack.manifest.sources.iter().any(|s| s.id == "yasb"
        && s.license.as_deref() == Some("MIT")
        && s.revision.as_deref() == Some(FIXTURE_SHA)));
    // Migawka z licencją.
    let snap = out.join("yasb").join(FIXTURE_SHA);
    for f in ["cards-common.coffee", "cards-en.coffee", "LICENSE"] {
        assert_eq!(
            std::fs::read(snap.join(f)).unwrap(),
            std::fs::read(fixtures().join("yasb").join(f)).unwrap()
        );
    }
    // Wspólny pisarz: pliki `data` to dokładnie `to_files` wczytanych danych; check-pack.
    assert_eq!(
        pack.to_files(),
        d::read_data_files(&out.join("data")).unwrap()
    );
    let c = check::check(&out).unwrap();
    assert_eq!(c.effective_hash.as_deref(), Some(eff_hash.as_str()));
    // Zdolności (krok 10c.4): dobre wpisy w `data\abilities.json`, zły kod manewru, karta
    // spoza paczki i strona B karty jednostronnej odpadają z ostrzeżeniem w raporcie.
    assert!(out.join("data").join(d::ABILITIES_FILE).is_file());
    let ace = pack.pilot_abilities("aceone").unwrap();
    assert_eq!(ace.abilities.len(), 1);
    assert_eq!(ace.maneuver_options.len(), 1);
    assert!(pack.pilot_abilities("novapilot-xwa").is_none());
    assert!(pack.upgrade_abilities("spinvane", true).is_some());
    assert!(pack.upgrade_abilities("spinvane", false).is_none());
    assert!(pack.upgrade_abilities("boostcoil", true).is_none());
    assert!(pack.ability_warnings().is_empty());
    let report = std::fs::read_to_string(out.join("build-report.txt")).unwrap();
    assert!(report.contains(
        "zdolności (abilities.json): karty ze zdolnościami 1, z manewrami zamiennymi 2, odrzucone wpisy 3, nieprzepisane karty z docs/abilities-mod.md 1"
    ));
    assert!(report.contains("fixturecard: computed table"));
    assert!(report.contains("novapilot-xwa"));
    assert!(out.join("build/lua/PilotDb.lua.json").is_file());

    // Dane efektywne (YASB przed bazą).
    let eff = effective(&out);
    assert_eq!(eff.manifest.data_hash, eff_hash);
    let ace = eff.pilot("aceone").unwrap();
    assert_eq!(ace.sources, ["xwd2", "lua", "yasb"]);
    assert_eq!(
        ace.ability.as_deref(),
        Some("YASB text that must not replace xwing-data2.")
    );
    let nova = eff.pilot("novapilot-xwa").unwrap();
    assert_eq!(
        nova.ability.as_deref(),
        Some(
            "Spend 1 [Force].
Then boost."
        )
    );
    let sa = nova.ship_ability.as_ref().unwrap();
    assert_eq!(sa.name, "Fixture Chassis");
    assert_eq!(
        sa.text,
        "Before you engage, you may perform a [Focus] action."
    );
    assert_eq!(
        eff.upgrade("fluxcap-xwa").unwrap().sides[0]
            .ability
            .as_deref(),
        Some("While you defend, roll 1 additional [Evade] die.")
    );
    let tb = eff.upgrade("twinbox-sensor").unwrap();
    assert_eq!(tb.xws, "twinbox-battleofyavin");
    assert_eq!(
        tb.sides[0].ability.as_deref(),
        Some("While you defend, you may spend 1 [Charge].")
    );
    // Karty Legacy są poza paczką, więc karty YASB "Veteran" i "Gizmo Pilot" (i statek
    // "Gizmo Wing") wchodzą jako nowe karty XWA pod kluczami YASB.
    let vet = eff.pilot("veteran").unwrap();
    assert_eq!(vet.rulesets, ["XWA"]);
    assert_eq!(vet.text.as_deref(), Some("An invented veteran."));
    let gizmo = eff.ship("gizmowing").unwrap();
    assert_eq!(gizmo.stats[0].kind, "attack");
    assert_eq!(gizmo.stats[0].value, 2);
    assert_eq!(gizmo.actions.len(), 1);
    let linked = gizmo.actions[0].linked.as_ref().unwrap();
    assert_eq!(
        (linked.kind.as_str(), linked.difficulty),
        ("Boost", Some(d::Difficulty::Red))
    );
    // Punkty XWA z YASB, AMG z xwing-points.
    assert_eq!(eff.points["XWA"].revision, "50P211");
    assert_eq!(eff.points["XWA"].pilots["aceone"].cost, 7);
    assert_eq!(eff.points["XWA"].pilots["aceone"].loadout, Some(10));
    assert_eq!(
        eff.points["XWA"].upgrades["fluxcap-xwa"].cost,
        d::Cost::Fixed(3)
    );
    // Klucz powtórzony w YASB: jeden rekord, drugi odrzucony.
    assert!(eff.upgrade("dupthing-crew").is_some());

    let report = std::fs::read_to_string(out.join("build-report.txt")).unwrap();
    assert!(report.contains("błędy parsowania: 0"));
    assert!(report.contains("testwingmod -> testwing"));
    assert!(report.contains("ghostpilot"));
    assert!(report.contains("testwing: tylko xwing-data2 [], tylko mod [2bank-left/white]"));
    assert!(report.contains("zestaw AMG: wyłączony; piloci 1, ulepszenia 0, statki 0"));
    assert!(report.contains("ulepszenie fluxcapacitor -> fluxcap-xwa (nazwa+frakcja+statek/slot)"));
    assert!(report.contains(
        "ulepszenie twinbox-sensor -> twinbox-battleofyavin (wydanie \"BoY\" = -battleofyavin; slot YASB Sensor, bazy Astromech)"
    ));
    assert!(
        report.contains("dupthing-crew: \"Dup Thing (Rebel)\" (id 3), \"Dup Thing (AaD)\" (id 4)")
    );
    assert!(report.contains("punkty XWA: z YASB true"));
    assert!(report.contains("zestaw X2PO: wyłączony; piloci 2, ulepszenia 0, statki 1"));
    assert!(report.contains("piloci bez tekstu zdolności: przed nakładką"));
    assert!(!report.contains("veteran-lsl ("));

    // Epic i karty spoza XWA domyślnie poza paczką; nakładka (także w aplikacji) pomija ich
    // klucze YASB z `excluded`.
    assert!(pack.upgrade("wingcommand").is_none());
    assert!(pack.upgrade("oldcommand").is_none());
    assert!(pack.pilot("lostpilot").is_none());
    let ex = &al.excluded;
    assert_eq!(ex.ships, ["hulkbarge"]);
    assert_eq!(ex.pilots, ["bargecaptain-epicsl"]);
    assert_eq!(ex.upgrades, ["bargecrew", "bargegun-hardpoint"]);
    assert!(eff.ship("hulkbarge").is_none());
    assert!(eff.pilot("bargecaptain-epicsl").is_none());
    assert!(eff.upgrade("bargegun-hardpoint").is_none());
    assert!(eff.upgrade("bargecrew").is_none());
    // Karty, które YASB zna bez kosztu, zostają (Veteran, Gizmo Pilot, Gear Box).
    assert!(eff.pilot("veteran").is_some());
    assert!(eff.upgrade("gearbox-battleofyavin").is_some());
    assert!(report.contains("wingcommand (formats xwing-data2: tylko epic)"));
    assert!(report.contains("bargecaptain-epicsl (klucz -epicsl)"));
    assert!(report.contains("bargegun-hardpoint (YASB: nazwa z dopiskiem (Epic))"));
    assert!(report.contains("bargecrew (YASB: wyposażenie standardowe tylko pilotów Epic)"));
    assert!(report.contains("hulkbarge (wszyscy piloci statku to karty Epic)"));
    assert!(report.contains("oldcommand (źródła lua; ta sama nazwa z punktami XWA: brak)"));
    assert!(report.contains("lostpilot (źródła lua"));
    // Nadpisania: tekst w bazie (źródło `overrides`), klucz modu, ręczny alias YASB.
    let coil = pack.upgrade("boostcoil").unwrap();
    assert_eq!(
        coil.sides[0].text.as_deref(),
        Some("Fixture flavor from a card image.")
    );
    assert_eq!(
        coil.sides[0].ability.as_deref(),
        Some("Invented upgrade ability.")
    );
    assert!(coil.sources.contains(&"overrides".to_string()));
    let coil2 = pack.upgrade("boostcoil2").unwrap();
    assert_eq!(coil2.mod_data.add_actions, ["B"]);
    assert!(pack.upgrade("boostcoil-mod").is_none());
    assert_eq!(al.upgrades["rotorfin"], "spinvane");
    let vane = eff.upgrade("rotorfin").unwrap();
    assert_eq!(vane.xws, "spinvane");
    assert_eq!(vane.sides[0].ability.as_deref(), Some("Aliased by hand."));
    assert_eq!(
        eff.points["XWA"].upgrades["spinvane"].cost,
        d::Cost::Fixed(1)
    );
    assert!(report.contains("nadpisania (overrides.json): teksty 1, klucze modu 1, aliasy YASB 1"));
    assert!(report.contains("UpgradeDb: boostcoil-mod -> boostcoil2"));
    assert!(report.contains("ulepszenie rotorfin -> spinvane (ręcznie, overrides.json"));
    assert!(report.contains("overrides.json: brak karty pilot nosuchpilot"));

    // Drugi build daje te same skróty.
    build_with(&out, true, false, false);
    let again = d::PackData::load(&out).unwrap();
    assert_eq!(again.manifest.data_hash, first_hash);
    assert_eq!(
        again.manifest.yasb.unwrap().effective_hash.as_deref(),
        Some(eff_hash.as_str())
    );
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn epic_and_non_xwa_flags_restore_cards() {
    let out = tmp("epic");
    build_flags(&out, true, false, false, true, false);
    let pack = d::PackData::load(&out).unwrap();
    assert!(pack.upgrade("wingcommand").is_some());
    assert!(pack.upgrade("oldcommand").is_none());
    assert!(pack.yasb_aliases.as_ref().unwrap().excluded.is_empty());
    let eff = effective(&out);
    assert!(eff.ship("hulkbarge").is_some());
    assert!(eff.pilot("bargecaptain-epicsl").is_some());
    assert!(eff.upgrade("bargegun-hardpoint").is_some());
    assert!(eff.upgrade("bargecrew").is_some());
    check::check(&out).unwrap();

    build_flags(&out, true, false, false, false, true);
    let pack = d::PackData::load(&out).unwrap();
    assert!(pack.upgrade("wingcommand").is_none());
    assert!(pack.upgrade("oldcommand").is_some());
    assert!(pack.pilot("lostpilot").is_some());
    assert!(effective(&out).pilot("bargecaptain-epicsl").is_none());
    check::check(&out).unwrap();

    // Bez YASB: te same reguły na warstwie bazowej.
    build_flags(&out, false, false, false, false, false);
    let pack = d::PackData::load(&out).unwrap();
    assert!(pack.upgrade("wingcommand").is_none());
    assert!(pack.pilot("lostpilot").is_none());
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn legacy_flag_restores_x2po() {
    let out = tmp("legacy");
    // Wszystkie flagi: karty spoza XWA (veteran-lsl, rookietwo bez punktów XWA) też wracają.
    build_flags(&out, true, true, true, true, true);
    let pack = d::PackData::load(&out).unwrap();
    let names: Vec<&str> = pack.pilots.iter().map(|p| p.xws.as_str()).collect();
    assert_eq!(
        names,
        [
            "aceone",
            "gizmopilot-lsl",
            "lostpilot",
            "novapilot-xwa",
            "rookietwo",
            "veteran-lsl"
        ]
    );
    assert_eq!(
        pack.pilot("aceone").unwrap().rulesets,
        ["AMG", "XWA", "X2PO"]
    );
    assert_eq!(pack.pilot("veteran-lsl").unwrap().rulesets, ["X2PO"]);
    assert!(pack.ship("gizmowing2023").is_some());
    let ids: Vec<&str> = pack
        .rulesets
        .rulesets
        .iter()
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(ids, ["AMG", "XWA", "X2PO"]);
    assert_eq!(pack.rulesets.rulesets[2].card_format, "2.0-legacy");
    assert!(matches!(
        pack.points["X2PO"].upgrades["boostcoil"].cost,
        d::Cost::Variable { .. }
    ));
    assert_eq!(
        pack.points["X2PO"].pilots["veteran-lsl"]
            .standard_loadout
            .as_deref(),
        Some(&["boostcoil".to_string()][..])
    );
    // Karty Legacy nie dostają aliasu do innej karty YASB (decyzja użytkownika 2026-11-29).
    let al = pack.yasb_aliases.as_ref().unwrap();
    assert!(al.pilots.values().all(|v| !v.ends_with("-lsl")));
    assert!(al.ships.is_empty());
    check::check(&out).unwrap();
    let eff = effective(&out);
    let vet = eff.pilot("veteran-lsl").unwrap();
    assert_eq!((vet.ability.as_deref(), vet.text.as_deref()), (None, None));
    assert!(!vet.sources.contains(&"yasb".to_string()));
    assert_eq!(eff.pilot("veteran").unwrap().xws, "veteran");
    let report = std::fs::read_to_string(out.join("build-report.txt")).unwrap();
    assert!(report.contains("zestaw X2PO: w paczce; piloci 2, ulepszenia 0, statki 1"));
    assert!(report.contains("(bez Legacy: przed"));
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn amg_flag_restores_amg() {
    let out = tmp("amg");
    // rookietwo nie ma punktów XWA, więc wraca tylko razem z --non-xwa.
    build_flags(&out, true, false, true, false, true);
    let pack = d::PackData::load(&out).unwrap();
    let names: Vec<&str> = pack.pilots.iter().map(|p| p.xws.as_str()).collect();
    assert_eq!(names, ["aceone", "lostpilot", "novapilot-xwa", "rookietwo"]);
    assert_eq!(pack.pilot("aceone").unwrap().rulesets, ["AMG", "XWA"]);
    let rookie = pack.pilot("rookietwo").unwrap();
    assert!(rookie.mod_data.execute_options);
    assert_eq!(rookie.mod_data.squad_actions, ["TL"]);
    assert_eq!(rookie.stats.as_ref().unwrap()[2].value, 4);
    assert_eq!(pack.upgrade("spinvane").unwrap().rulesets, ["AMG", "XWA"]);
    let ids: Vec<&str> = pack
        .rulesets
        .rulesets
        .iter()
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(ids, ["AMG", "XWA"]);
    assert_eq!(pack.rulesets.default, "XWA");
    check::check(&out).unwrap();
    let report = std::fs::read_to_string(out.join("build-report.txt")).unwrap();
    assert!(report.contains("zestaw AMG: w paczce; piloci 0, ulepszenia 0, statki 0"));
    assert!(report.contains("upgrade spinvane"));
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn obstacle_catalog_survives_overlay_and_rejects_mismatched_geometry() {
    let out = tmp("obstacles");
    build_with(&out, true, false, false);
    let pack = effective(&out);
    let mut files = pack.to_files();
    assert_eq!(files[d::OBSTACLES_FILE], d::obstacle_file());
    assert!(d::bundle::allowed_name(d::OBSTACLES_FILE));
    let map: serde_json::Value = serde_json::from_slice(d::obstacle_file()).unwrap();
    assert_eq!(map.as_object().unwrap().len(), 30);
    assert_eq!(map["coreasteroid5"]["model"], "Core1");
    let mut manifest = pack.manifest;
    files.insert(d::OBSTACLES_FILE.to_owned(), b"{}".to_vec());
    manifest.data_hash = d::data_hash_of_files(&files);
    let err = d::PackData::from_files(manifest.clone(), &files).unwrap_err();
    assert!(err.to_string().contains(d::OBSTACLES_FILE));
    files.remove(d::OBSTACLES_FILE);
    manifest.data_hash = d::data_hash_of_files(&files);
    assert_eq!(
        d::PackData::from_files(manifest, &files)
            .unwrap()
            .to_files(),
        files
    );
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn no_yasb_and_check_pack() {
    let out = tmp("noyasb");
    build_with(&out, true, false, false);
    assert!(out.join("yasb").join(FIXTURE_SHA).is_dir());
    // Ten sam folder bez YASB: migawka i aliasy znikają, data_hash = base_hash.
    build_with(&out, false, false, false);
    assert!(!out.join("yasb").exists());
    assert!(!out.join("data").join(d::YASB_ALIASES_FILE).exists());
    let pack = d::PackData::load(&out).unwrap();
    assert!(pack.manifest.yasb.is_none());
    assert_eq!(
        pack.manifest.base_hash.as_deref(),
        Some(pack.manifest.data_hash.as_str())
    );
    assert!(!pack.manifest.sources.iter().any(|s| s.id == "yasb"));
    let c = check::check(&out).unwrap();
    assert_eq!(c.effective_hash, None);

    // check-pack wykrywa zmianę migawki i zmianę zapisu plików data\.
    build_with(&out, true, false, false);
    check::check(&out).unwrap();
    let en = out.join("yasb").join(FIXTURE_SHA).join("cards-en.coffee");
    let orig = std::fs::read(&en).unwrap();
    let mut bad = orig.clone();
    bad.extend_from_slice(b"\n# zmiana\n");
    std::fs::write(&en, &bad).unwrap();
    assert!(check::check(&out).unwrap_err().contains("skrót treści"));
    std::fs::write(&en, &orig).unwrap();
    std::fs::remove_file(out.join("yasb").join(FIXTURE_SHA).join("LICENSE")).unwrap();
    assert!(check::check(&out).is_err());
    build_with(&out, true, false, false);
    // Ten sam JSON w innym zapisie: skrót manifestu się nie zgodzi, a po jego poprawieniu
    // nie zgodzi się zapis kanoniczny.
    let ships = out.join("data").join(d::SHIPS_FILE);
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&ships).unwrap()).unwrap();
    std::fs::write(&ships, serde_json::to_vec(&v).unwrap()).unwrap();
    assert!(check::check(&out).is_err());
    let mut m: d::Manifest =
        serde_json::from_slice(&std::fs::read(out.join("manifest.json")).unwrap()).unwrap();
    m.data_hash = d::data_hash(&out.join("data")).unwrap();
    m.base_hash = Some(m.data_hash.clone());
    write_json(&out.join("manifest.json"), &m).unwrap();
    assert!(check::check(&out).unwrap_err().contains("to_files"));
    let _ = std::fs::remove_dir_all(&out);
}

/// P.13.7: programy kart idą do `data/ability_specs.json`, paczka przechodzi `check-pack` i
/// wczytanie, a raport pokrycia liczy karty na danych efektywnych.
#[test]
fn ability_specs_in_pack_and_report() {
    use crate::ability_report::{analyze, universe};
    use crate::ability_src::{Section, load};

    let out = tmp("specs");
    build_with(&out, true, false, false);
    let eff = effective(&out);
    let uni = universe(&eff, &mut Vec::new());
    let pilots = &uni[&Section::Pilots];
    assert!(!pilots.is_empty());
    let key = pilots[0].key.clone();

    let src = format!(
        r#"(pilots: {{"{key}": Program((abilities: [(label: "x", when: Setup,
            cond: CardName(This, "Typo Pilot"), steps: [Gain(This, Focus, N(1))])])),
            "nosuchpilot": None("fluff")}})"#
    );
    let specs = load(&[("t.ron", None, &src)]).unwrap();
    let out = tmp("specs-built");
    build_specs(&out, (true, false, false, false, false), specs);
    let pack = d::PackData::load(&out).unwrap();
    assert!(pack.ability_spec_warnings().is_empty());
    assert!(pack.pilot_program(&key).is_some());
    check::check(&out).unwrap();
    let eff = check::effective(&out).unwrap();
    assert_eq!(eff.ability_specs, pack.ability_specs);

    let specs = load(&[("t.ron", None, &src)]).unwrap();
    let rep = analyze(&eff, &specs, &[]);
    let c = &rep.sections[&Section::Pilots];
    assert_eq!((c.automated, c.no_case, c.none), (0, 1, 0));
    assert_eq!(c.orphans.len(), 1, "{:?}", c.orphans);
    assert!(c.orphans[0].starts_with("nosuchpilot"));
    // Literówka w `CardName` jest wykryta, a karty bez wpisu to `manual` (bramka nie przechodzi).
    assert_eq!(rep.unknown_names.len(), 1, "{:?}", rep.unknown_names);
    assert!(rep.unknown_names[0].contains("Typo Pilot"));
    assert!(c.manual_xwa + 1 >= c.total.min(2));
    assert!(!rep.passes());
    let rep = analyze(
        &eff,
        &specs,
        &[format!("pilots.{key}"), "pilots.zzz".into()],
    );
    assert_eq!(rep.sections[&Section::Pilots].automated, 1);
    assert_eq!(rep.orphan_cases, ["pilots.zzz"]);
}

#[test]
fn xwa_remote_stays_manual_and_only_leaves_standard_with_its_excluded_epic_launcher() {
    use crate::ability_report::analyze;
    use crate::ability_src::{Section, load};
    let out = tmp("epic-remote");
    build_with(&out, true, false, false);
    let mut eff = effective(&out);
    let specs = load(&[("empty.ron", None, "()")]).unwrap();
    let key = "trackingtorpedoes";
    eff.conditions.push(d::Condition {
        xws: key.into(),
        aliases: vec![],
        name: "Tracking Torpedoes".into(),
        limited: 1,
        ability: Some("Types: Device, Remote".into()),
    });
    let baseline = analyze(&eff, &specs, &[]);
    assert!(
        baseline
            .manual_xwa
            .iter()
            .any(|k| k == "devices.trackingtorpedoes")
    );
    eff.yasb_aliases
        .get_or_insert_with(Default::default)
        .excluded
        .upgrades
        .push(key.into());
    let standard = analyze(&eff, &specs, &[]);
    assert_eq!(standard.excluded_devices, ["devices.trackingtorpedoes"]);
    let a = &baseline.sections[&Section::Devices];
    let b = &standard.sections[&Section::Devices];
    assert_eq!((a.manual, a.manual_xwa), (b.manual, b.manual_xwa + 1));
    assert_eq!(a.automated, b.automated);
}
