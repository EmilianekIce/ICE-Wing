//! `icewing-pack check-abilities [pack]` (PLAN.md P.13.7): raport pokrycia kart programami
//! zdolności. Karty bierze z danych efektywnych paczki (baza + migawka YASB, jak w aplikacji),
//! wpisy z plików źródłowych repo (`ability_src::builtin`), przypadki z `cases\`.
//!
//! Karta (ma tekst zdolności) jest **zautomatyzowana**, gdy ma program (albo `None("powód")`) i
//! co najmniej jeden przypadek testowy; `Same` dziedziczy przypadek celu. Na rodzaj karty raport
//! wypisuje: z programem i przypadkiem, program bez przypadku, `None`, bez wpisu (`manual`) i
//! programy z `Special`. Bramka wydania wykrywa też brak próby, brak karty
//! w gotowym zestawie, nieznane nazwy i nieaktualne programy w paczce.

use std::collections::{BTreeMap, BTreeSet};

use icewing_core::ability::{CardProgram, ExtraKind, SpecEntry};
use icewing_data::abilities::{condition_kind, referenced_conditions, ship_ability_groups};
use icewing_data::{PackData, to_json_bytes};

use crate::ability_src::{self, Section, Specs};
use crate::check;

/// Karta z tekstem zdolności: klucz wpisu i czy jest w zestawie XWA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub key: String,
    pub xwa: bool,
}

/// Karty z tekstem zdolności po sekcjach (klucze jak we wpisach źródeł).
pub fn universe(d: &PackData, missing: &mut Vec<String>) -> BTreeMap<Section, Vec<Card>> {
    let text = |t: Option<&String>| t.is_some_and(|t| !t.trim().is_empty());
    let mut out: BTreeMap<Section, Vec<Card>> = BTreeMap::new();
    let xwa = |r: &[String]| r.iter().any(|x| x == "XWA");
    // Karta z gotowego zestawu pilota często nie ma własnej ceny ani wpisu
    // w rulesets. Stosujemy ten sam priorytet list i aliasy co PackCatalog.
    let points = d.points.get(icewing_data::overlay::XWA_SET);
    let mut built_in = BTreeSet::new();
    for p in &d.pilots {
        let price = points.and_then(|set| set.pilots.get(&p.xws));
        let included = xwa(&p.rulesets) || price.is_some();
        if included {
            let loadout = p
                .standard_loadout
                .as_ref()
                .or_else(|| price?.standard_loadout.as_ref());
            for key in loadout.into_iter().flatten() {
                if let Some(u) = d.upgrade(key) {
                    built_in.insert(u.xws.as_str());
                } else {
                    missing.push(format!("{} / {key}", p.xws));
                }
            }
        }
        if text(p.ability.as_ref()) {
            out.entry(Section::Pilots).or_default().push(Card {
                key: p.xws.clone(),
                xwa: included,
            });
        }
    }
    for g in ship_ability_groups(&d.pilots) {
        out.entry(Section::ShipAbilities).or_default().push(Card {
            key: g.key,
            xwa: true,
        });
    }
    for u in &d.upgrades {
        for (i, s) in u.sides.iter().enumerate().take(2) {
            if text(s.ability.as_ref()) || s.device.is_some() || s.ship_ability.is_some() {
                let key = if i == 0 {
                    u.xws.clone()
                } else {
                    format!("{}{}", u.xws, icewing_data::abilities::SIDE_B_SUFFIX)
                };
                out.entry(Section::Upgrades).or_default().push(Card {
                    key,
                    xwa: xwa(&u.rulesets)
                        || built_in.contains(u.xws.as_str())
                        || points.is_some_and(|set| set.upgrades.contains_key(&u.xws)),
                });
            }
        }
    }
    for c in &d.conditions {
        if text(c.ability.as_ref()) {
            let section = match condition_kind(c) {
                ExtraKind::Condition => Section::Conditions,
                _ => Section::Devices,
            };
            // P-12. Wspólne conditions.json nie ma pola rulesets. Żeton
            // Tracking Torpedoes jest osierocony w paczce bez wyrzutni Epic.
            // Bez potwierdzenia wykluczenia zachowujemy pełną kontrolę.
            let launcher_excluded = section == Section::Devices
                && c.xws == "trackingtorpedoes"
                && d.yasb_aliases
                    .as_ref()
                    .is_some_and(|a| a.excluded.upgrades.contains(&c.xws))
                && !d.upgrades.iter().any(|u| u.xws == c.xws);
            out.entry(section).or_default().push(Card {
                key: c.xws.clone(),
                xwa: !launcher_excluded,
            });
        }
    }
    out
}

/// Czy program używa `Special` (furtka na kod per karta); szukane w zapisie JSON programu.
pub fn uses_special(p: &CardProgram) -> bool {
    fn walk(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(m) => m.iter().any(|(k, x)| k == "Special" || walk(x)),
            serde_json::Value::Array(a) => a.iter().any(walk),
            _ => false,
        }
    }
    serde_json::to_value(p).is_ok_and(|v| walk(&v))
}

/// Odwołania po nazwie w programie: (wariant, argument tekstowy), np. `("CardName", "Captain Rex")`.
pub fn name_refs(p: &CardProgram) -> Vec<(&'static str, String)> {
    const VARIANTS: [&str; 5] = [
        "CardName",
        "ShipType",
        "HasShipAbility",
        "HasCondition",
        "HasUpgrade",
    ];
    fn walk(v: &serde_json::Value, out: &mut Vec<(&'static str, String)>) {
        match v {
            serde_json::Value::Object(m) => {
                for (k, x) in m {
                    if let Some(name) = VARIANTS.iter().find(|n| **n == k)
                        && let Some(s) = x.get(1).and_then(|s| s.as_str())
                    {
                        out.push((name, s.to_string()));
                    }
                    walk(x, out);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Ok(v) = serde_json::to_value(p) {
        walk(&v, &mut out);
    }
    out
}

/// Dopuszczalne wartości odwołań po nazwie, z danych efektywnych.
struct Known {
    card_names: BTreeSet<String>,
    ship_abilities: BTreeSet<String>,
    slots: BTreeSet<String>,
}

impl Known {
    fn new(d: &PackData) -> Known {
        let mut card_names: BTreeSet<String> = d.pilots.iter().map(|p| p.name.clone()).collect();
        card_names.extend(d.upgrades.iter().map(|u| u.name.clone()));
        let mut ship_abilities: BTreeSet<String> = d
            .pilots
            .iter()
            .filter_map(|p| p.ship_ability.as_ref().map(|s| s.name.clone()))
            .collect();
        ship_abilities.extend(
            d.upgrades
                .iter()
                .flat_map(|u| &u.sides)
                .filter_map(|s| s.ship_ability.as_ref().map(|s| s.name.clone())),
        );
        let mut slots: BTreeSet<String> = d.upgrades.iter().map(|u| u.slot.clone()).collect();
        slots.extend(
            d.upgrades
                .iter()
                .flat_map(|u| &u.sides)
                .map(|s| s.kind.clone()),
        );
        Known {
            card_names,
            ship_abilities,
            slots,
        }
    }

    fn ok(&self, d: &PackData, variant: &str, arg: &str) -> bool {
        match variant {
            "CardName" => self.card_names.contains(arg),
            "ShipType" => d.ship(arg).is_some(),
            "HasShipAbility" => self.ship_abilities.contains(arg),
            "HasCondition" => d.condition(arg).is_some(),
            "HasUpgrade" => self.slots.contains(arg),
            _ => true,
        }
    }
}

/// Liczby jednej sekcji.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Counts {
    pub total: usize,
    pub automated: usize,
    pub no_case: usize,
    pub none: usize,
    pub manual: usize,
    pub manual_xwa: usize,
    pub special: usize,
    /// Wpisy bez karty w danych (literówka w kluczu albo karta spoza paczki).
    pub orphans: Vec<String>,
}

/// Wynik raportu.
#[derive(Debug, Default)]
pub struct Report {
    pub sections: BTreeMap<Section, Counts>,
    /// Nazwy z programów, których nie ma w danych (`sekcja.klucz: Wariant("nazwa")`).
    pub unknown_names: Vec<String>,
    /// Klucze przypadków bez wpisu.
    pub orphan_cases: Vec<String>,
    /// Klucze kart `manual` XWA (do wypisania z `--list`).
    pub manual_xwa: Vec<String>,
    pub untested_xwa: Vec<String>,
    pub missing_loadout: Vec<String>,
    /// Klucze pozostałych ręcznych wpisów spoza Standard.
    pub outside: Vec<String>,
    /// Obsługa w silniku, przy imporcie lub wyłącznie w budowie listy.
    pub native: Vec<(String, String)>,
    /// Nieobsługiwane żetony z wykluczoną kartą wystawiającą.
    pub excluded_devices: Vec<String>,
}

impl Report {
    /// Każda karta XWA ma wpis, a każdy program ma przynajmniej jedną próbę.
    pub fn passes(&self) -> bool {
        self.unknown_names.is_empty()
            && self.manual_xwa.is_empty()
            && self.untested_xwa.is_empty()
            && self.missing_loadout.is_empty()
    }
}

/// Raport pokrycia: karty z `d`, wpisy ze `specs`, klucze przypadków `cases` (`sekcja.xws`).
pub fn analyze(d: &PackData, specs: &Specs, cases: &[String]) -> Report {
    let cases: BTreeSet<&str> = cases.iter().map(String::as_str).collect();
    let known = Known::new(d);
    let mut rep = Report::default();
    let uni = universe(d, &mut rep.missing_loadout);
    for section in Section::ALL {
        let mut c = Counts::default();
        let cards = uni.get(&section).map(Vec::as_slice).unwrap_or_default();
        c.total = cards.len();
        let keys: BTreeSet<&str> = cards.iter().map(|x| x.key.as_str()).collect();
        for card in cards {
            let has_case = |k: &str| cases.contains(format!("{}.{k}", section.name()).as_str());
            match specs.get(section, &card.key).map(|l| &l.entry) {
                None => {
                    c.manual += 1;
                    if card.xwa {
                        c.manual_xwa += 1;
                        rep.manual_xwa
                            .push(format!("{}.{}", section.name(), card.key));
                    } else {
                        let key = format!("{}.{}", section.name(), card.key);
                        if section == Section::Devices {
                            rep.excluded_devices.push(key);
                        } else {
                            rep.outside.push(key);
                        }
                    }
                }
                Some(SpecEntry::None(reason)) => {
                    c.none += 1;
                    rep.native
                        .push((format!("{}.{}", section.name(), card.key), reason.clone()));
                }
                Some(e) => {
                    let target = match e {
                        SpecEntry::Same(t) => t.as_str(),
                        _ => card.key.as_str(),
                    };
                    if has_case(&card.key) || has_case(target) {
                        c.automated += 1;
                    } else {
                        c.no_case += 1;
                        if card.xwa {
                            rep.untested_xwa
                                .push(format!("{}.{}", section.name(), card.key));
                        }
                    }
                    let program = match e {
                        SpecEntry::Program(p) => Some(p),
                        SpecEntry::Same(t) => specs.get(section, t).and_then(|l| match &l.entry {
                            SpecEntry::Program(p) => Some(p),
                            _ => None,
                        }),
                        SpecEntry::None(_) => None,
                    };
                    if program.is_some_and(uses_special) {
                        c.special += 1;
                    }
                }
            }
        }
        for (key, l) in specs.section(section) {
            if !keys.contains(key.as_str()) {
                c.orphans.push(format!("{} ({})", key, l.file));
            }
            if let SpecEntry::Program(p) = &l.entry {
                for (variant, arg) in name_refs(p) {
                    if !known.ok(d, variant, &arg) {
                        rep.unknown_names.push(format!(
                            "{}.{key} ({}): {variant}({arg:?}) nie istnieje w danych",
                            section.name(),
                            l.file
                        ));
                    }
                }
                for x in referenced_conditions(p) {
                    if d.condition(&x).is_none() {
                        rep.unknown_names.push(format!(
                            "{}.{key} ({}): Condition({x:?}) nie istnieje w danych",
                            section.name(),
                            l.file
                        ));
                    }
                }
            }
        }
        rep.sections.insert(section, c);
    }
    for k in cases {
        let ok = k.split_once('.').is_some_and(|(sec, key)| {
            Section::ALL
                .iter()
                .any(|s| s.name() == sec && specs.get(*s, key).is_some())
        });
        if !ok {
            rep.orphan_cases.push(k.to_string());
        }
    }
    rep
}

fn print(rep: &Report, list: bool) {
    println!(
        "{:<15} {:>6} {:>12} {:>9} {:>6} {:>7} {:>11} {:>8}",
        "rodzaj", "kart", "automat.", "bez przyp", "None", "manual", "manual XWA", "Special"
    );
    let mut sum = Counts::default();
    for (s, c) in &rep.sections {
        println!(
            "{:<15} {:>6} {:>12} {:>9} {:>6} {:>7} {:>11} {:>8}",
            s.name(),
            c.total,
            c.automated,
            c.no_case,
            c.none,
            c.manual,
            c.manual_xwa,
            c.special
        );
        sum.total += c.total;
        sum.automated += c.automated;
        sum.no_case += c.no_case;
        sum.none += c.none;
        sum.manual += c.manual;
        sum.manual_xwa += c.manual_xwa;
        sum.special += c.special;
    }
    println!(
        "{:<15} {:>6} {:>12} {:>9} {:>6} {:>7} {:>11} {:>8}",
        "razem",
        sum.total,
        sum.automated,
        sum.no_case,
        sum.none,
        sum.manual,
        sum.manual_xwa,
        sum.special
    );
    for (s, c) in &rep.sections {
        for o in &c.orphans {
            println!("uwaga: wpis bez karty w danych: {}.{o}", s.name());
        }
    }
    for k in &rep.orphan_cases {
        println!("uwaga: przypadek bez wpisu: {k}");
    }
    for u in &rep.unknown_names {
        println!("BŁĄD: {u}");
    }
    for k in &rep.untested_xwa {
        println!("BŁĄD: brak próby programu XWA {k}");
    }
    for k in &rep.missing_loadout {
        println!("BŁĄD: brak karty wbudowanego wyposażenia {k}");
    }
    for k in &rep.excluded_devices {
        println!("manual poza Standard (wykluczone ulepszenie Epic): {k}");
    }
    if list {
        for key in &rep.outside {
            println!("manual poza Standard: {key}");
        }
        for (key, reason) in &rep.native {
            println!("None {key} — {reason}");
        }
        for k in &rep.manual_xwa {
            println!("manual: {k}");
        }
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let list = args.iter().any(|a| a == "--list");
    let rest: Vec<&String> = args.iter().filter(|a| *a != "--list").collect();
    let dir = match rest.as_slice() {
        [] => std::path::PathBuf::from("pack"),
        [d] if !d.starts_with("--") => std::path::PathBuf::from(d),
        _ => return Err("oczekiwana najwyżej jedna ścieżka paczki i opcja --list".into()),
    };
    let d = check::effective(&dir)?;
    let specs = ability_src::builtin()?;
    let cases = ability_src::case_keys()?;
    let rep = analyze(&d, &specs, &cases);
    print(&rep, list);
    let fresh = to_json_bytes(&specs.to_file());
    match &d.ability_specs {
        Some(b) if *b == fresh => {}
        Some(_) => {
            return Err(format!(
                "{} w paczce różni się od źródeł w repo (przebudować: build-data)",
                icewing_data::ABILITY_SPECS_FILE
            ));
        }
        None => {
            return Err(format!(
                "paczka nie ma {} (przebudować: build-data)",
                icewing_data::ABILITY_SPECS_FILE
            ));
        }
    }
    if rep.passes() {
        Ok(())
    } else {
        let manual: usize = rep.sections.values().map(|c| c.manual_xwa).sum();
        Err(format!(
            "bramka: {manual} kart XWA bez wpisu, {} bez próby, {} braków wyposażenia, {} nieznanych nazw",
            rep.untested_xwa.len(),
            rep.missing_loadout.len(),
            rep.unknown_names.len()
        ))
    }
}

#[cfg(test)]
mod tests;
