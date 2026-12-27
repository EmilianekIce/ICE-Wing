//! Zakres paczki: karty formatu Epic (`--epic`) i karty spoza XWA (`--non-xwa`).
//!
//! Decyzja użytkownika 2026-11-29 ("tak samo jak z legacy do archiwum"): paczka wystawia tylko
//! karty XWA; karty Epic i spoza XWA są domyślnie poza paczką, kod zostaje, flagi je przywracają.
//! Klasyfikacja idzie na danych efektywnych (baza + YASB), bo tam są punkty XWA.

use icewing_data::{
    self as d,
    yasb::{Cards, canonicalize},
};
use std::collections::{BTreeMap, BTreeSet};

/// Zestaw punktów XWA.
const XWA: &str = "XWA";

/// Karty wyłączone jedną flagą: klucz -> powód (do raportu).
#[derive(Default)]
pub struct Found {
    pub pilots: BTreeMap<String, String>,
    pub upgrades: BTreeMap<String, String>,
    pub ships: BTreeMap<String, String>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.pilots.is_empty() && self.upgrades.is_empty() && self.ships.is_empty()
    }

    pub fn extend(&mut self, o: Found) {
        self.pilots.extend(o.pilots);
        self.upgrades.extend(o.upgrades);
        self.ships.extend(o.ships);
    }
}

/// Legalność tylko w Epic (`standard` i `extended` nie są `true`).
fn epic_only(f: &d::Formats) -> bool {
    f.epic == Some(true) && f.standard != Some(true) && f.extended != Some(true)
}

/// Klucz z segmentem `epicsl` (`raymusantilles-epicsl-rebelalliance`, `c3po-epicsl`).
fn epicsl_key(k: &str) -> bool {
    k.split('-').any(|s| s == "epicsl")
}

/// Ograniczenie ulepszenia tylko do statków huge.
fn huge_only(u: &d::Upgrade) -> bool {
    u.restrictions
        .iter()
        .chain(u.sides.iter().flat_map(|s| &s.restrictions))
        .any(|r| !r.sizes.is_empty() && r.sizes.iter().all(|s| *s == d::BaseSize::Huge))
}

/// Pilot formatu Epic: wg `legal` zestawu XWA (xwing-points), bez niego wg `formats`
/// xwing-data2, a bez obu: klucz `-epicsl` albo statek huge.
fn pilot_epic(eff: &d::PackData, p: &d::Pilot) -> Option<String> {
    let legal = eff
        .points
        .get(XWA)
        .and_then(|s| s.pilots.get(&p.xws))
        .map(|e| &e.legal)
        .filter(|l| !l.is_empty());
    if let Some(l) = legal {
        return epic_only(l).then(|| "legal XWA: tylko epic".to_string());
    }
    if !p.formats.is_empty() {
        return epic_only(&p.formats).then(|| "formats xwing-data2: tylko epic".to_string());
    }
    if epicsl_key(&p.xws) {
        return Some("klucz -epicsl".into());
    }
    let huge = eff
        .ship(&p.ship)
        .is_some_and(|s| s.size == d::BaseSize::Huge);
    huge.then(|| "statek huge".to_string())
}

/// Ulepszenie formatu Epic: `legal` XWA, potem `formats` xwing-data2, a bez obu: klucz
/// `-epicsl`, ograniczenie do statków huge, nazwa YASB z dopiskiem "(Epic)" albo karta
/// wyposażenia standardowego YASB tylko pilotów Epic.
fn upgrade_epic(
    eff: &d::PackData,
    u: &d::Upgrade,
    y: Option<&Cards>,
    epic_pilots: &BTreeSet<String>,
) -> Option<String> {
    let legal = eff
        .points
        .get(XWA)
        .and_then(|s| s.upgrades.get(&u.xws))
        .map(|e| &e.legal)
        .filter(|l| !l.is_empty());
    if let Some(l) = legal {
        return epic_only(l).then(|| "legal XWA: tylko epic".to_string());
    }
    if !u.formats.is_empty() {
        return epic_only(&u.formats).then(|| "formats xwing-data2: tylko epic".to_string());
    }
    if epicsl_key(&u.xws) {
        return Some("klucz -epicsl".into());
    }
    if huge_only(u) {
        return Some("tylko statki huge".into());
    }
    let y = y?;
    let keys: BTreeSet<&str> = std::iter::once(u.xws.as_str())
        .chain(u.aliases.iter().map(String::as_str))
        .collect();
    let recs: Vec<&d::yasb::Upgrade> = y
        .upgrades
        .iter()
        .filter(|yu| keys.contains(yu.xws.as_str()))
        .collect();
    if recs.is_empty() {
        return None;
    }
    if recs.iter().all(|yu| yu.name.trim_end().ends_with("(Epic)")) {
        return Some("YASB: nazwa z dopiskiem (Epic)".into());
    }
    let only_epic_loadout = recs.iter().all(|yu| {
        let users: Vec<&d::yasb::Pilot> = y
            .pilots
            .iter()
            .filter(|p| p.upgrades.contains(&yu.name))
            .collect();
        !users.is_empty()
            && users.iter().all(|p| {
                eff.pilot(&p.xws)
                    .is_some_and(|ep| epic_pilots.contains(&ep.xws))
            })
    });
    only_epic_loadout.then(|| "YASB: wyposażenie standardowe tylko pilotów Epic".to_string())
}

/// Karty formatu Epic w danych efektywnych.
pub fn find_epic(eff: &d::PackData, y: Option<&Cards>) -> Found {
    let mut f = Found::default();
    for p in &eff.pilots {
        if let Some(why) = pilot_epic(eff, p) {
            f.pilots.insert(p.xws.clone(), why);
        }
    }
    let ep: BTreeSet<String> = f.pilots.keys().cloned().collect();
    for u in &eff.upgrades {
        if let Some(why) = upgrade_epic(eff, u, y, &ep) {
            f.upgrades.insert(u.xws.clone(), why);
        }
    }
    f
}

/// Karty spoza XWA: bez punktów w zestawie XWA danych efektywnych i nieznane YASB (kreatorowi
/// XWA). Karty, które YASB zna bez kosztu, i ulepszenia tylko do wyposażenia standardowego są
/// z natury bez kosztu i zostają (`kept`).
pub fn find_non_xwa(eff: &d::PackData) -> (Found, Vec<String>) {
    let mut f = Found::default();
    let mut kept = Vec::new();
    let Some(xwa) = eff.points.get(XWA) else {
        return (f, kept);
    };
    let yasb = |s: &[String]| s.iter().any(|x| x == icewing_data::overlay::SOURCE);
    let same_name = |name: &str, own: &str, pilots: bool| -> Vec<String> {
        let n = canonicalize(name);
        if pilots {
            eff.pilots
                .iter()
                .filter(|p| p.xws != own && canonicalize(&p.name) == n)
                .filter(|p| xwa.pilots.contains_key(&p.xws))
                .map(|p| p.xws.clone())
                .collect()
        } else {
            eff.upgrades
                .iter()
                .filter(|u| u.xws != own && canonicalize(&u.name) == n)
                .filter(|u| xwa.upgrades.contains_key(&u.xws))
                .map(|u| u.xws.clone())
                .collect()
        }
    };
    let why = |src: &[String], twins: Vec<String>| {
        format!(
            "źródła {}; ta sama nazwa z punktami XWA: {}",
            src.join("+"),
            if twins.is_empty() {
                "brak".to_string()
            } else {
                twins.join(", ")
            }
        )
    };
    for p in &eff.pilots {
        if xwa.pilots.contains_key(&p.xws) {
            continue;
        }
        if yasb(&p.sources) {
            kept.push(format!("pilot {} (YASB zna, bez kosztu)", p.xws));
            continue;
        }
        let w = why(&p.sources, same_name(&p.name, &p.xws, true));
        f.pilots.insert(p.xws.clone(), w);
    }
    for u in &eff.upgrades {
        if xwa.upgrades.contains_key(&u.xws) {
            continue;
        }
        if u.standard_loadout_only {
            kept.push(format!(
                "ulepszenie {} (tylko wyposażenie standardowe)",
                u.xws
            ));
            continue;
        }
        if yasb(&u.sources) {
            kept.push(format!("ulepszenie {} (YASB zna, bez kosztu)", u.xws));
            continue;
        }
        let w = why(&u.sources, same_name(&u.name, &u.xws, false));
        f.upgrades.insert(u.xws.clone(), w);
    }
    (f, kept)
}

/// Statki, które tracą wszystkich pilotów (mają pilotów i każdy jest w `gone`). Zwraca
/// klucz -> czy wszyscy jego piloci są w `epic`.
pub fn orphan_ships(
    eff: &d::PackData,
    gone: &BTreeSet<&str>,
    epic: &BTreeSet<&str>,
) -> BTreeMap<String, bool> {
    let mut all: BTreeMap<&str, (bool, bool)> = BTreeMap::new();
    for p in &eff.pilots {
        let e = all.entry(p.ship.as_str()).or_insert((true, true));
        e.0 &= gone.contains(p.xws.as_str());
        e.1 &= epic.contains(p.xws.as_str());
    }
    all.into_iter()
        .filter(|(_, (g, _))| *g)
        .map(|(s, (_, e))| (s.to_string(), e))
        .collect()
}

/// Klucze YASB rekordu danych efektywnych (klucz i aliasy), które występują w kartach YASB.
pub fn yasb_keys<'a>(key: &'a str, aliases: &'a [String], present: &BTreeSet<&str>) -> Vec<String> {
    std::iter::once(key)
        .chain(aliases.iter().map(String::as_str))
        .filter(|k| present.contains(k))
        .map(str::to_string)
        .collect()
}
