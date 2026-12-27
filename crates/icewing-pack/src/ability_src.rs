//! Źródło programów kart (silnik zdolności v2, PLAN.md P-D14 pkt 1, krok P.13.0): pliki RON
//! `crates\icewing-pack\overrides\abilities\<grupa>.ron`, pisane ręcznie i wkompilowane w
//! binarkę. Ten moduł je wczytuje i sprawdza; `build-data` zapisuje je do
//! `data\ability_specs.json` (`Specs::to_file`), a `check-abilities` (`ability_report.rs`) liczy
//! pokrycie kart.
//!
//! Plik ma sekcje `pilots`, `ship_abilities`, `upgrades`, `conditions`, `devices` (mapy
//! `xws -> SpecEntry`). Plik grupy może mieć tylko sekcję swojej grupy; `samples.ron` (próbki
//! słownika) dowolne. Klucz: `xws` z paczki, strona B ulepszenia jako `<xws>-sideb`. Wpis
//! `Same("xws")` wskazuje program z tej samej sekcji (bez łańcuchów).

use std::collections::BTreeMap;
use std::fmt;

use icewing_core::ability::SpecEntry;
use icewing_core::squad::valid_key;
use icewing_data::abilities::SIDE_B_SUFFIX;
use serde::de::{Error as _, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

/// Sekcja pliku źródłowego (rodzaj karty).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Pilots,
    ShipAbilities,
    Upgrades,
    Conditions,
    Devices,
}

impl Section {
    pub const ALL: [Section; 5] = [
        Section::Pilots,
        Section::ShipAbilities,
        Section::Upgrades,
        Section::Conditions,
        Section::Devices,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Section::Pilots => "pilots",
            Section::ShipAbilities => "ship_abilities",
            Section::Upgrades => "upgrades",
            Section::Conditions => "conditions",
            Section::Devices => "devices",
        }
    }
}

macro_rules! group {
    ($name:literal, $section:expr) => {
        (
            $name,
            Some($section),
            include_str!(concat!("../overrides/abilities/", $name)),
        )
    };
}

/// Pliki z repo: nazwa, sekcja grupy (`None` = dowolne sekcje) i treść. Lista stała (PLAN.md
/// P.13.0: fale nie tworzą ani nie przemianowują plików).
pub const BUILTIN: &[(&str, Option<Section>, &str)] = &[
    group!("pilots-rebel.ron", Section::Pilots),
    group!("pilots-empire.ron", Section::Pilots),
    group!("pilots-scum.ron", Section::Pilots),
    group!("pilots-resistance.ron", Section::Pilots),
    group!("pilots-firstorder.ron", Section::Pilots),
    group!("pilots-republic.ron", Section::Pilots),
    group!("pilots-separatist.ron", Section::Pilots),
    group!("ship-abilities.ron", Section::ShipAbilities),
    group!("upgrades-talent-force.ron", Section::Upgrades),
    group!("upgrades-crew-gunner.ron", Section::Upgrades),
    group!("upgrades-astromech-relay.ron", Section::Upgrades),
    group!("upgrades-weapons.ron", Section::Upgrades),
    group!("upgrades-device.ron", Section::Upgrades),
    group!("upgrades-mod-config-title.ron", Section::Upgrades),
    group!("upgrades-tech-sensor-illicit.ron", Section::Upgrades),
    group!("conditions.ron", Section::Conditions),
    group!("devices.ron", Section::Devices),
    (
        "samples.ron",
        None,
        include_str!("../overrides/abilities/samples.ron"),
    ),
];

/// Mapa wpisów z odrzuceniem powtórzonego klucza (zwykła `BTreeMap` po cichu bierze ostatni).
#[derive(Debug, Default)]
pub struct Entries(pub BTreeMap<String, SpecEntry>);

impl<'de> Deserialize<'de> for Entries {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Entries;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("mapa xws -> wpis")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Entries, A::Error> {
                let mut out = BTreeMap::new();
                while let Some((k, v)) = m.next_entry::<String, SpecEntry>()? {
                    if out.contains_key(&k) {
                        return Err(A::Error::custom(format!("powtórzony klucz {k:?}")));
                    }
                    out.insert(k, v);
                }
                Ok(Entries(out))
            }
        }
        d.deserialize_map(V)
    }
}

/// Jeden plik źródłowy.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SourceFile {
    pub pilots: Entries,
    pub ship_abilities: Entries,
    pub upgrades: Entries,
    pub conditions: Entries,
    pub devices: Entries,
}

impl SourceFile {
    fn sections(self) -> [(Section, Entries); 5] {
        [
            (Section::Pilots, self.pilots),
            (Section::ShipAbilities, self.ship_abilities),
            (Section::Upgrades, self.upgrades),
            (Section::Conditions, self.conditions),
            (Section::Devices, self.devices),
        ]
    }
}

/// Wpis po wczytaniu: plik pochodzenia i treść.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub file: &'static str,
    pub entry: SpecEntry,
}

/// Wszystkie wpisy, po sekcjach.
#[derive(Debug, Default)]
pub struct Specs {
    pub sections: BTreeMap<Section, BTreeMap<String, Loaded>>,
}

impl Specs {
    pub fn section(&self, s: Section) -> impl Iterator<Item = (&String, &Loaded)> {
        self.sections.get(&s).into_iter().flatten()
    }

    pub fn get(&self, s: Section, key: &str) -> Option<&Loaded> {
        self.sections.get(&s).and_then(|m| m.get(key))
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.sections.values().map(BTreeMap::len).sum()
    }
}

/// Odczyt jednego pliku (sama składnia i typy).
pub fn parse(name: &str, text: &str) -> Result<SourceFile, String> {
    ron::from_str(text).map_err(|e| format!("{name}: {e}"))
}

/// Klucz wpisu: `xws` albo `<xws>-sideb` (strona B tylko w ulepszeniach).
fn valid_entry_key(section: Section, key: &str) -> bool {
    match key.strip_suffix(SIDE_B_SUFFIX) {
        Some(base) => section == Section::Upgrades && valid_key(base),
        None => valid_key(key),
    }
}

/// Wczytanie i sprawdzenie plików: składnia, sekcje grup, klucze, powtórzenia między plikami,
/// limity programów (`CardProgram::check`), cele `Same`. Błąd zbiera wszystkie znalezione.
pub fn load(files: &[(&'static str, Option<Section>, &str)]) -> Result<Specs, String> {
    let mut errors = Vec::new();
    let mut specs = Specs::default();
    for &(name, group, text) in files {
        let file = match parse(name, text) {
            Ok(f) => f,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        for (section, entries) in file.sections() {
            if entries.0.is_empty() {
                continue;
            }
            if group.is_some_and(|g| g != section) {
                errors.push(format!(
                    "{name}: sekcja {} w pliku innej grupy",
                    section.name()
                ));
                continue;
            }
            let map = specs.sections.entry(section).or_default();
            for (key, entry) in entries.0 {
                let at = format!("{name}: {}.{key}", section.name());
                if !valid_entry_key(section, &key) {
                    errors.push(format!("{at}: zły klucz"));
                    continue;
                }
                if let SpecEntry::Program(p) = &entry
                    && let Err(e) = p.check()
                {
                    errors.push(format!("{at}: {e}"));
                    continue;
                }
                if let Some(prev) = map.get(&key) {
                    errors.push(format!("{at}: klucz już jest w {}", prev.file));
                    continue;
                }
                map.insert(key, Loaded { file: name, entry });
            }
        }
    }
    for (section, map) in &specs.sections {
        for (key, l) in map {
            if let SpecEntry::Same(target) = &l.entry {
                let at = format!("{}: {}.{key}", l.file, section.name());
                match map.get(target).map(|t| &t.entry) {
                    Some(SpecEntry::Program(_)) if target != key => {}
                    Some(SpecEntry::Program(_)) => errors.push(format!("{at}: Same na siebie")),
                    Some(_) => errors.push(format!("{at}: Same({target:?}) wskazuje nie-program")),
                    None => errors.push(format!("{at}: Same({target:?}) bez wpisu")),
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(specs)
    } else {
        Err(errors.join("\n"))
    }
}

/// Przypadki testowe z repo (`overrides/abilities/cases/<grupa>.ron`): nazwa i treść. Klucze
/// `sekcja.xws` liczy `check-abilities` (karta jest zautomatyzowana, gdy ma przypadek); treść
/// przypadków czyta `tests/ability_cases.rs`.
macro_rules! cases {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("../overrides/abilities/cases/", $name)),
        )
    };
}
pub const CASES: &[(&str, &str)] = &[
    cases!("samples.ron"),
    cases!("pilots-rebel.ron"),
    cases!("pilots-empire.ron"),
    cases!("pilots-firstorder.ron"),
    cases!("pilots-republic.ron"),
    cases!("pilots-resistance.ron"),
    cases!("pilots-scum.ron"),
    cases!("pilots-separatist.ron"),
    cases!("ship-abilities.ron"),
    cases!("upgrades-crew-gunner.ron"),
    cases!("upgrades-tech-sensor-illicit.ron"),
    cases!("upgrades-talent-force.ron"),
    cases!("upgrades-astromech-relay.ron"),
    cases!("upgrades-mod-config-title.ron"),
    cases!("upgrades-weapons.ron"),
    cases!("upgrades-device.ron"),
    cases!("devices.ron"),
    cases!("conditions.ron"),
];

/// Klucze `sekcja.xws` ze wszystkich plików przypadków.
pub fn case_keys() -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for (name, text) in CASES {
        let m: BTreeMap<String, Vec<serde::de::IgnoredAny>> =
            ron::from_str(text).map_err(|e| format!("cases/{name}: {e}"))?;
        out.extend(m.into_iter().filter(|(_, v)| !v.is_empty()).map(|(k, _)| k));
    }
    Ok(out)
}

impl Specs {
    /// Zawartość pliku `ability_specs.json`: wszystkie wpisy po sekcjach (`Same` zostaje).
    pub fn to_file(&self) -> icewing_data::abilities::AbilitySpecs {
        let section = |s: Section| {
            self.section(s)
                .map(|(k, l)| (k.clone(), l.entry.clone()))
                .collect()
        };
        icewing_data::abilities::AbilitySpecs {
            pilots: section(Section::Pilots),
            ship_abilities: section(Section::ShipAbilities),
            upgrades: section(Section::Upgrades),
            conditions: section(Section::Conditions),
            devices: section(Section::Devices),
        }
    }
}

/// Pliki z repo.
pub fn builtin() -> Result<Specs, String> {
    load(BUILTIN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::ability::{CardProgram, Cond, Step};

    fn uses_special_step(v: &[Step]) -> bool {
        v.iter().any(|s| match s {
            Step::Special(_) => true,
            Step::If(_, a, b) => uses_special_step(a) || uses_special_step(b),
            Step::ForEach(_, v) | Step::May(_, v) | Step::Later { steps: v, .. } => {
                uses_special_step(v)
            }
            Step::Choose(o) | Step::ChooseBy(_, o) => o.iter().any(|o| uses_special_step(&o.steps)),
            _ => false,
        })
    }

    fn uses_special(p: &CardProgram) -> bool {
        p.abilities
            .iter()
            .any(|a| matches!(a.cond, Cond::Special(_)) || uses_special_step(&a.steps))
            || p.passives
                .iter()
                .any(|x| matches!(x.cond, Cond::Special(_)))
    }

    #[test]
    fn ability_src_builtin_loads() {
        let specs = builtin().unwrap_or_else(|e| panic!("{e}"));
        for (section, key, file) in [
            (Section::Pilots, "benthictwotubes", "pilots-rebel.ron"),
            (
                Section::Upgrades,
                "perceptivecopilot",
                "upgrades-crew-gunner.ron",
            ),
        ] {
            assert_eq!(specs.get(section, key).unwrap().file, file);
        }
    }

    #[test]
    fn ability_src_group_programs_have_cases() {
        let cases = case_keys().unwrap();
        let specs = builtin().unwrap();
        for section in Section::ALL {
            for (key, src) in specs.section(section) {
                if src.file != "samples.ron" && matches!(src.entry, SpecEntry::Program(_)) {
                    let full = format!("{}.{key}", section.name());
                    assert!(cases.contains(&full), "{}: brak przypadku {full}", src.file);
                }
            }
        }
    }

    /// Wiersze próbek (sekcja.klucz): 22 wiersze tabeli P-D14 pkt 12 (38 kart; plan mówi "25"),
    /// 7 kart rozszerzenia z pkt 13, przypadek P.13.1 (`captainphasma`) i 19 kart kroku P.13.3
    /// (broń z dawnego 12b.9 i najczęstsze zmiany i przerzuty kości). Wiersz to karta albo kilka kart opisanych razem.
    const SAMPLE_ROWS: [&[&str]; 32] = [
        &["upgrades.r2astromech"],
        &["pilots.garvendreis-t65xwing"],
        &["pilots.majorvonreg"],
        &["pilots.leiaorgana"],
        &["pilots.captainkagi"],
        &["pilots.vultskerris"],
        &["pilots.hondoohnaka"],
        &["upgrades.hondoohnaka"],
        &["upgrades.feedbackarray"],
        &[
            "upgrades.darthvader",
            "pilots.asajjventress",
            "pilots.toranikulda",
        ],
        &["pilots.whirlwind", "pilots.oldteroch"],
        &["pilots.quinnjast", "pilots.wilsateshlo"],
        &[
            "pilots.fearsomepredator",
            "upgrades.babufrik",
            "upgrades.sabinewren",
        ],
        &["upgrades.staticdischargevanes"],
        &["pilots.moffgideon", "pilots.takajamoreesa"],
        &[
            "upgrades.magpulsewarheads",
            "upgrades.suppressivegunner",
            "pilots.jekporkins",
            "pilots.jekporkins-battleofyavin",
        ],
        &[
            "upgrades.bossk",
            "upgrades.stabilizedsfoils",
            "upgrades.stabilizedsfoils-sideb",
            "upgrades.clonecaptainrex",
        ],
        &[
            "upgrades.heightenedperception",
            "upgrades.c3po-crew",
            "upgrades.proudtradition",
            "upgrades.proudtradition-sideb",
            "upgrades.automatedtargetpriority",
            "pilots.corranhorn",
        ],
        &["upgrades.kalani", "upgrades.ferrospherepaint"],
        &["pilots.zamwesell", "upgrades.zamwesell"],
        &["pilots.aurrasing"],
        &["pilots.maul"],
        // Rozszerzenie P-D14 pkt 13.
        &["pilots.alexsandrkallus"],
        &["pilots.gavynsykes"],
        &["pilots.contrail"],
        &["pilots.leebo"],
        &["upgrades.veteranturretgunner"],
        &["conditions.guarded"],
        &["ship_abilities.imposingbehemoth"],
        // Przypadek kroku P.13.1.
        &["upgrades.captainphasma"],
        // Krok P.13.3: broń (dawne 12b.9) i najczęstsze zmiany i przerzuty kości.
        &[
            "upgrades.advprotontorpedoes",
            "upgrades.protontorpedoes",
            "upgrades.heavylasercannon",
            "upgrades.barragerockets",
        ],
        &[
            "pilots.wedgeantilles",
            "pilots.howlrunner",
            "pilots.darthvader-battleofyavin",
            "pilots.lukeskywalker",
            "pilots.fennrau",
            "pilots.norrawexley",
            "pilots.hortonsalm",
            "pilots.blackout",
            "upgrades.marksmanship",
            "upgrades.predator",
            "upgrades.elusive",
            "upgrades.lonewolf",
            "upgrades.juke",
            "upgrades.intimidation",
            "upgrades.outmaneuver",
        ],
    ];

    /// Wszystkie próbki są w pliku i nic poza nimi; przedruk Porkinsa to `Same`.
    #[test]
    fn ability_src_samples_complete() {
        let samples = BUILTIN
            .iter()
            .find(|(name, _, _)| *name == "samples.ron")
            .unwrap();
        let specs = load(std::slice::from_ref(samples)).unwrap();
        let keys: Vec<&str> = SAMPLE_ROWS.iter().flat_map(|r| r.iter().copied()).collect();
        for k in &keys {
            let (sec, key) = k.split_once('.').unwrap();
            let sec = Section::ALL.into_iter().find(|s| s.name() == sec).unwrap();
            assert!(specs.get(sec, key).is_some(), "brak próbki {k}");
        }
        assert_eq!(specs.len(), keys.len(), "wpisy spoza listy próbek");
        assert_eq!(keys.len(), 69);
        assert!(matches!(
            specs
                .get(Section::Pilots, "jekporkins-battleofyavin")
                .unwrap()
                .entry,
            SpecEntry::Same(_)
        ));
    }

    /// Bramka P.13.0: `Special` tylko w trzech przewidzianych kartach (Zam Wesell w dwóch
    /// wersjach, Aurra Sing, Maul pilot).
    #[test]
    fn ability_src_special_only_in_expected_cards() {
        let specs = builtin().unwrap();
        let mut special = Vec::new();
        for s in Section::ALL {
            for (k, l) in specs.section(s) {
                if let SpecEntry::Program(p) = &l.entry
                    && uses_special(p)
                {
                    special.push(format!("{}.{k}", s.name()));
                }
            }
        }
        assert_eq!(
            special,
            [
                "pilots.aurrasing",
                "pilots.maul",
                "pilots.zamwesell",
                "upgrades.zamwesell"
            ]
        );
    }

    fn one(text: &str) -> Result<Specs, String> {
        load(&[("t.ron", None, text)])
    }

    const R2: &str =
        r#"Program((abilities: [(label: "x", when: Setup, steps: [Gain(This, Focus, N(1))])]))"#;

    #[test]
    fn ability_src_rejects_duplicate_key_in_file() {
        let t = format!("(pilots: {{\"a\": {R2}, \"a\": {R2}}})");
        let e = one(&t).unwrap_err();
        assert!(e.contains("powtórzony klucz"), "{e}");
    }

    #[test]
    fn ability_src_rejects_duplicate_key_across_files() {
        let t = format!("(pilots: {{\"a\": {R2}}})");
        let e = load(&[("a.ron", None, &t), ("b.ron", None, &t)]).unwrap_err();
        assert!(e.contains("już jest w a.ron"), "{e}");
    }

    #[test]
    fn ability_src_rejects_section_outside_group() {
        let t = format!("(upgrades: {{\"a\": {R2}}})");
        let e = load(&[("p.ron", Some(Section::Pilots), &t)]).unwrap_err();
        assert!(e.contains("innej grupy"), "{e}");
    }

    #[test]
    fn ability_src_same_rules() {
        let ok = format!("(pilots: {{\"a\": {R2}, \"b\": Same(\"a\")}})");
        one(&ok).unwrap();
        let missing = "(pilots: {\"b\": Same(\"a\")})";
        assert!(one(missing).unwrap_err().contains("bez wpisu"));
        let chain = format!("(pilots: {{\"a\": {R2}, \"b\": Same(\"a\"), \"c\": Same(\"b\")}})");
        assert!(one(&chain).unwrap_err().contains("nie-program"));
        // Same nie przechodzi między sekcjami.
        let cross = format!("(pilots: {{\"a\": {R2}}}, upgrades: {{\"b\": Same(\"a\")}})");
        assert!(one(&cross).unwrap_err().contains("bez wpisu"));
    }

    #[test]
    fn ability_src_keys() {
        let side_b = format!("(upgrades: {{\"a-sideb\": {R2}}})");
        one(&side_b).unwrap();
        let pilot_b = format!("(pilots: {{\"a-sideb\": {R2}}})");
        assert!(one(&pilot_b).unwrap_err().contains("zły klucz"));
        let upper = format!("(pilots: {{\"A\": {R2}}})");
        assert!(one(&upper).unwrap_err().contains("zły klucz"));
        let none = "(conditions: {\"x\": None(\"flavor text\")})";
        one(none).unwrap();
    }

    #[test]
    fn ability_src_rejects_program_over_limits() {
        let t = r#"(pilots: {"a": Program((abilities: [(label: "x", when: Setup,
            targets: [(), (), ()])]))})"#;
        let e = one(t).unwrap_err();
        assert!(e.contains("celów"), "{e}");
    }

    #[test]
    fn ability_src_rejects_syntax_error_with_file_name() {
        let e = one("(pilots: {\"a\": Program((abilities: [(label: \"x\")]))})").unwrap_err();
        assert!(e.starts_with("t.ron:"), "{e}");
    }
}
