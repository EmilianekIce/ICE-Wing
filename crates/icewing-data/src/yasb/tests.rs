use super::matching::{How, Match, OurCard, key_variants, match_pilots, match_upgrades};
use super::*;

const COMMON: &str = r#"# fikstura w układzie cards-common.coffee
exportObj = exports ? this

exportObj.basicCardData = ->
    ships:
        "BTA-NR2-W Y-wing":
            name: "BTA-NR2-W Y-wing"
            factions: ["Resistance"]
            attack: 2
            agility: 1
            hull: 4
            shields: 5
            chassis: "Devastating Barrage"
            actions: [
                "Focus"
                "R-> Lock"
                "R-Barrel Roll"
                "F-Evade"
                "Swivel Wing"
            ]
            maneuvers: [
                [ 0, 0, 0, 0, 0, 0]
                [ 0, 1, 1, 1, 0, 0]
            ]
        "T-65 X-wing":
            name: "T-65 X-wing"
            factions: [ "Rebel Alliance" ]
            attack: 3
            attackb: 1
            actions: [
                "Focus"
            ]
    pilotsById: [
        {
            name: "Aftab Ackbar (Wartime)"
            id: 0
            unique: true
            xwsaddon: "wartime"
            faction: "Resistance"
            ship: "BTA-NR2-W Y-wing"
            skill: 2
            points: 10
            loadout: 13
            slots: [
                "Tech"
                "Modification"
            ]
        }
        {
            name: "Luke Skywalker (BoY)"
            id: 1
            xwsaddon: "battleofyavin"
            faction: "Rebel Alliance"
            ship: "T-65 X-wing"
            skill: 5
            force: 2
            charge: 2
            recurring: 1
            ship_override:
                actions: [
                    "Focus"
                    "> Barrel Roll"
                ]
        }
        {
            name: "Wedge Antilles (X-Wing)"
            id: 2
            faction: "Rebel Alliance"
            ship: "T-65 X-wing"
            skill: 5
        }
        {
            name: "Wedge Antilles (BoY)"
            id: 3
            xwsaddon: "battleofyavin"
            faction: "Rebel Alliance"
            ship: "T-65 X-wing"
            skill: 5
        }
        {
            name: "Blue Escort"
            id: 4
            faction: "Rebel Alliance"
            ship: "T-65 X-wing"
            skill: 2
        }
        {
            name: "Blue Escort (Alt)"
            id: 5
            faction: "Rebel Alliance"
            ship: "T-65 X-wing"
            skill: 2
        }
        {
            name: "Old Card"
            id: 6
            skip: true
            faction: "Rebel Alliance"
            ship: "T-65 X-wing"
        }
    ]
    upgradesById: [
        {
            name: "Chaff Particles (BoE)"
            id: 0
            slot: "Modification"
            points: 2
            charge: 2
            modifier_func: (stats) ->
                if stats.maneuvers[1]?
                    stats.maneuvers[1][0]--
        }
        {
            name: "Parting Gift"
            id: 1
            xwsaddon: "legendsandrelics"
            slot: "Talent"
        }
        {
            name: "Parting Gift (BoE)"
            id: 2
            slot: "Talent"
            confersAddons: [
                {
                    type: exportObj.Upgrade
                    slot: "Crew"
                }
            ]
        }
    ]
    conditionsById: [
        {
            name: '''Test's Mark'''
            id: 0
            unique: true
        }
    ]

exportObj.setupCommonCardData = (basic_cards) ->
    for pilot_data, i in basic_cards.pilotsById
        foo()
"#;

const EN: &str = r#"exportObj.translations.English =
    ui:
        about: """
                    <p>XWA Version: 50P-2.1.1
                    </p>
        """
exportObj.cardLoaders.English = () ->
    pilot_translations =
        "Aftab Ackbar (Wartime)":
           display_name: """Aftab Ackbar"""
           text: """After you execute a red maneuver, spend 1 %CHARGE%.%LINEBREAK%<strong>Note:</strong> x"""
        "Luke Skywalker (BoY)":
           display_name: """Luke Skywalker"""
           text: """Spend 1 %FORCE%."""
        "Wedge Antilles (X-Wing)":
           text: """A"""
        "Wedge Antilles (BoY)":
           text: """B"""
        "Blue Escort":
           text: """<i class = flavor_text>Escort.</i>"""
        "Blue Escort (Alt)":
           text: """<i class = flavor_text>Escort.</i>"""
    upgrade_translations =
        "Chaff Particles (BoE)":
           display_name: """Chaff Particles"""
           text: """Spend 1 %CHARGE%."""
        "Parting Gift":
           text: """L"""
        "Parting Gift (BoE)":
           text: """E"""
    condition_translations =
        "X":
           text: """Y"""
    chassis_translations =
        "Devastating Barrage":
           display_name: "Devastating Barrage"
           text: """While you perform a %TURRET% attack, roll 1 additional die."""
"#;

fn cards() -> Cards {
    let c = parse(COMMON, EN).expect("parse");
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    c
}

fn our(xws: &str, name: &str, faction: &str, ship: &str, ini: i32) -> OurCard {
    OurCard {
        xws: xws.into(),
        name: name.into(),
        faction: Some(faction.into()),
        group: ship.into(),
        initiative: Some(ini),
    }
}

#[test]
fn parses_ships_pilots_upgrades_and_texts() {
    let c = cards();
    assert_eq!(c.ships.len(), 2);
    let y = &c.ships["BTA-NR2-W Y-wing"];
    assert_eq!(y.factions, ["resistance"]);
    assert_eq!(y.attacks, [("Front Arc".to_string(), 2)]);
    assert_eq!((y.hull, y.shields, y.agility), (Some(4), Some(5), Some(1)));
    assert_eq!(y.maneuvers[1], [0, 1, 1, 1, 0, 0]);
    let xw = &c.ships["T-65 X-wing"];
    assert_eq!(xw.attacks[1], ("Rear Arc".to_string(), 1));

    assert_eq!(c.pilots.len(), 6);
    assert_eq!(c.skipped, 1);
    let xws: Vec<&str> = c.pilots.iter().map(|p| p.xws.as_str()).collect();
    assert_eq!(
        xws,
        [
            "aftabackbar-wartime",
            "lukeskywalker-battleofyavin",
            "wedgeantilles-t65xwing",
            "wedgeantilles-battleofyavin",
            "blueescort",
            "blueescort-t65xwing"
        ]
    );
    let a = &c.pilots[0];
    assert_eq!(
        (a.points, a.loadout, a.skill),
        (Some(10), Some(13), Some(2))
    );
    assert_eq!(a.slots, ["Tech", "Modification"]);
    assert!(a.unique);
    let l = &c.pilots[1];
    assert_eq!(
        (l.force, l.charge, l.recurring),
        (Some(2), Some(2), Some(1))
    );
    let ov = l.ship_override.as_ref().unwrap();
    assert_eq!(ov.actions.as_deref().unwrap(), ["Focus", "> Barrel Roll"]);

    let ux: Vec<&str> = c.upgrades.iter().map(|u| u.xws.as_str()).collect();
    assert_eq!(
        ux,
        [
            "chaffparticles-modification",
            "partinggift-legendsandrelics",
            "partinggift-talent"
        ]
    );
    assert_eq!(c.upgrades[0].charge, Some(2));
    let t = c.pilot_text(a).unwrap();
    assert_eq!(t.display_name.as_deref(), Some("Aftab Ackbar"));
    let clean = text::clean(t.text.as_deref().unwrap());
    assert_eq!(
        clean.ability.as_deref(),
        Some("After you execute a red maneuver, spend 1 [Charge].\nNote: x")
    );
    assert!(c.chassis_text["Devastating Barrage"].text.is_some());
    assert_eq!(c.xwa_version.as_deref(), Some("50P-2.1.1"));
    assert_eq!(c.conditions[0].xws, "testsmark");
    assert!(c.conditions[0].unique);
    assert_eq!(c.condition_text["X"].text.as_deref(), Some("Y"));
    assert_eq!(c.pilots[0].xws_addon.as_deref(), Some("wartime"));
    assert!(!c.pilots[0].explicit_xws);
}

#[test]
fn converts_actions_and_attacks() {
    let c = cards();
    let (acts, unknown) = actions(&c.ships["BTA-NR2-W Y-wing"].actions);
    assert_eq!(unknown, ["Swivel Wing"]);
    assert_eq!(acts.len(), 3);
    assert_eq!(acts[0].kind, "Focus");
    let linked = acts[0].linked.as_ref().unwrap();
    assert_eq!(
        (linked.kind.as_str(), linked.difficulty),
        ("Lock", Some(Difficulty::Red))
    );
    assert_eq!(acts[1].difficulty, Some(Difficulty::Red));
    assert_eq!(acts[2].difficulty, Some(Difficulty::Purple));
    let st = attack_stats(&c.ships["T-65 X-wing"].attacks);
    assert_eq!(st[0].arc.as_deref(), Some("Front Arc"));
    assert_eq!(st[1].value, 1);
}

#[test]
fn xws_rules_like_yasb() {
    assert_eq!(
        compute_xws("\"Leebo\" (YLF)", None, None, "Crew"),
        "leebo-crew"
    );
    assert_eq!(
        compute_xws(
            "Dash Rendar (Scum)",
            None,
            Some("swz103-sl-scumandvillainy"),
            "x"
        ),
        "dashrendar-swz103-sl-scumandvillainy"
    );
    assert_eq!(
        compute_xws(
            "\"Chopper\" (Astromech)",
            Some("chopper"),
            None,
            "Astromech"
        ),
        "chopper"
    );
    assert_eq!(compute_xws("R2-D2", None, None, "Astromech"), "r2d2");
    assert_eq!(
        key_variants("dashrendar-swz103-lsl-rebelalliance"),
        [
            "dashrendar-swz103-sl-rebelalliance",
            "dashrendar-swz103-rebelalliance"
        ]
    );
    assert_eq!(key_variants("chaffparticles-rsl"), ["chaffparticles-sl"]);
    assert!(key_variants("aceone").is_empty());
}

#[test]
fn matching_by_key_suffix_name_and_ambiguity() {
    let c = cards();
    let ours = vec![
        our(
            "aftabackbar-wartime",
            "Aftab Ackbar",
            "resistance",
            "btanr2ywing-wartime",
            2,
        ),
        our(
            "lukeskywalker-battleofyavin-lsl",
            "Luke Skywalker",
            "rebelalliance",
            "t65xwing",
            5,
        ),
        // Karta YASB należy już do innej karty paczki (aftabackbar-wartime).
        our(
            "aftabackbar-other",
            "Aftab Ackbar",
            "resistance",
            "btanr2ywing-wartime",
            2,
        ),
        // Dwóch Wedge'ów o różnym tekście: niejednoznaczne.
        our(
            "wedgeantilles-x",
            "Wedge Antilles",
            "rebelalliance",
            "t65xwing",
            5,
        ),
        // Dwóch Blue Escort o tym samym tekście: pierwszy.
        our(
            "blueescort-x",
            "Blue Escort",
            "rebelalliance",
            "t65xwing",
            2,
        ),
        // Inna frakcja: brak.
        our(
            "aftabackbar-x",
            "Aftab Ackbar",
            "rebelalliance",
            "t65xwing",
            2,
        ),
        // Para statków ("T-65 X-wing", xwingalias) nauczona z dopasowania po kluczu.
        our(
            "lukeskywalker-battleofyavin",
            "Luke Skywalker",
            "rebelalliance",
            "xwingalias",
            5,
        ),
        our(
            "wedgeantilles-y",
            "Wedge Antilles",
            "rebelalliance",
            "xwingalias",
            5,
        ),
        our(
            "wedgeantilles-z",
            "Wedge Antilles",
            "rebelalliance",
            "otherwing",
            5,
        ),
    ];
    let m = match_pilots(&c, &ours);
    assert_eq!(m[0], Match::Found(0, How::Exact));
    assert_eq!(
        m[1],
        Match::Found(1, How::Suffix("lukeskywalker-battleofyavin".into()))
    );
    assert_eq!(m[2], Match::None);
    assert_eq!(m[6], Match::Found(1, How::Exact));
    assert_eq!(m[7], Match::Ambiguous(vec![2, 3]));
    assert_eq!(m[8], Match::None);
    assert_eq!(m[3], Match::Ambiguous(vec![2, 3]));
    assert_eq!(m[4], Match::Found(4, How::NameSameText(2)));
    assert_eq!(m[5], Match::None);

    // Karta YASB z kluczem innej karty paczki nie jest brana po nazwie.
    let ours = vec![
        OurCard {
            xws: "partinggift-rsl".into(),
            name: "Parting Gift".into(),
            faction: None,
            group: "Talent".into(),
            initiative: None,
        },
        OurCard {
            xws: "partinggift-legendsandrelics".into(),
            name: "Parting Gift".into(),
            faction: None,
            group: "Talent".into(),
            initiative: None,
        },
        OurCard {
            xws: "chaffparticles-rsl".into(),
            name: "Chaff Particles".into(),
            faction: None,
            group: "Modification".into(),
            initiative: None,
        },
    ];
    let m = match_upgrades(&c, &ours);
    assert_eq!(m[0], Match::Found(2, How::Name));
    assert_eq!(m[1], Match::Found(1, How::Exact));
    assert_eq!(m[2], Match::Found(0, How::Name));
}

#[test]
fn missing_block_is_an_error_and_bad_entry_is_reported() {
    assert!(parse("nic", EN).is_err());
    let broken = COMMON.replace(
        "            skill: 2\n            points: 10",
        "            skill: foo(2)\n            points: 10",
    );
    let c = parse(&broken, EN).unwrap();
    assert_eq!(c.errors.len(), 1, "{:?}", c.errors);
    assert!(
        c.errors[0].contains("cards-common.coffee:"),
        "{}",
        c.errors[0]
    );
    assert_eq!(c.pilots.len(), 6);
}
