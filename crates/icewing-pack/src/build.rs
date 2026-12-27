//! `icewing-pack build-data`: scalanie xwing-data2, baz modu i xwing-points w `pack\data\`.
//!
//! Pierwszeństwo (PLAN.md, "Paczka danych i assetów"): xwing-data2 dla statystyk, tarcz,
//! tekstów i slotów; mod dla modeli, łuków, zachowań i kart spoza xwing-data2 (XWA, Legacy);
//! xwing-points dla punktów oraz jako zapas slotów pilotów, których nie zna xwing-data2.
//! `pack\data\` to warstwa bazowa bez YASB (z tabelą aliasów `yasb_aliases.json`); obok leży
//! migawka YASB `pack\yasb\<sha40>\`, a dane efektywne liczy aplikacja tą samą funkcją
//! `icewing_data::overlay::apply` (tu tylko ich skrót do manifestu i raport). Karty wyłącznie
//! Legacy i zestaw X2PO trafiają do paczki tylko z `--legacy`, zestaw AMG i karty wyłącznie AMG
//! tylko z `--amg` (decyzja użytkownika 2026-11-29: zależy nam tylko na XWA). Tak samo karty
//! formatu Epic (`--epic`) i karty spoza XWA (`--non-xwa`); ich klucze YASB trafiają do
//! `yasb_aliases.json` (`excluded`), więc nakładka w aplikacji też ich nie dodaje.

use crate::check;
use crate::dial;
use crate::fetch;
use crate::modsrc::{self, ModDb, ModPilotRec, ModShip, ModUpgradeRec};
use crate::overrides::{self, Overrides};
use crate::points::{self, LoadedSet};
use crate::report::{Issues, Report};
use crate::scope;
use crate::xwd2::{self, Xwd2};
use crate::yasbsrc;
use icewing_data as d;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct Args {
    pub xwd2: PathBuf,
    pub points: PathBuf,
    pub mod_root: PathBuf,
    pub out: PathBuf,
    /// Pliki YASB z `fetch` (folder z plikami albo `scratch\sources\yasb` ze znacznikiem
    /// ostatniego commitu); `None` (`--no-yasb`) buduje paczkę bez migawki i aliasów.
    pub yasb: Option<PathBuf>,
    /// `--legacy`: zestaw X2PO i karty wyłącznie Legacy w paczce (domyślnie poza nią).
    pub legacy: bool,
    /// `--amg`: zestaw AMG i karty wyłącznie AMG w paczce (domyślnie poza nią).
    pub amg: bool,
    /// `--epic`: karty formatu Epic w paczce (domyślnie poza nią).
    pub epic: bool,
    /// `--non-xwa`: karty bez punktów XWA (i nieznane YASB) w paczce (domyślnie poza nią).
    pub non_xwa: bool,
    /// Ręczne poprawki (`overrides::builtin()` z repo; testy podają własne).
    pub overrides: Overrides,
    /// Zdolności i manewry zamienne (`abilities::builtin()` z repo; testy podają własne).
    pub abilities: crate::abilities::Source,
    /// Programy kart (`ability_src::builtin()` z repo; testy podają własne) -> `ability_specs.json`.
    pub ability_specs: crate::ability_src::Specs,
}

/// Zestawy punktów jak w `DataPad.lua`: przyciski "AMG Points", "XWA Points", "Legacy Points"
/// (l. 178-218). Domyślny XWA: Single Spawner bez wybranego zestawu ładuje XWA (l. 836-841).
struct RulesetDef {
    id: &'static str,
    label: &'static str,
    card_format: &'static str,
    card_repo: &'static str,
}

const RULESETS: &[RulesetDef] = &[
    RulesetDef {
        id: "AMG",
        label: "AMG Points",
        card_format: "2.5",
        card_repo: "eirikmun",
    },
    RulesetDef {
        id: "XWA",
        label: "XWA Points",
        card_format: "2.5",
        card_repo: "eirikmun",
    },
    RulesetDef {
        id: "X2PO",
        label: "Legacy Points",
        card_format: "2.0-legacy",
        card_repo: "SogeMoge",
    },
];
const DEFAULT_RULESET: &str = "XWA";

fn card_base(r: &RulesetDef) -> String {
    format!(
        "https://raw.githubusercontent.com/{}/x-wing2.0-project-goldenrod/{}/src/images/En/",
        r.card_repo, r.card_format
    )
}

/// Do których zestawów należy rekord wg baz modu: AMG = baza AMG, XWA = AMG + XWA,
/// X2PO = AMG + Legacy (`table.join_sparse` w `DataPad.lua` l. 123-126).
fn rulesets_for(in_amg: bool, in_xwa: bool, in_legacy: bool) -> Vec<String> {
    let mut v = Vec::new();
    if in_amg {
        v.push("AMG".to_string());
    }
    if in_amg || in_xwa {
        v.push("XWA".to_string());
    }
    if in_amg || in_legacy {
        v.push("X2PO".to_string());
    }
    v
}

/// Zapis JSON wspólnym pisarzem paczki (`icewing_data::to_json_bytes`).
pub(crate) fn write_json<T: Serialize>(path: &Path, v: &T) -> Result<(), String> {
    write_bytes(path, &d::to_json_bytes(v))
}

pub(crate) fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Data i czas UTC w ISO 8601 (bez zewnętrznych bibliotek).
pub(crate) fn now_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Algorytm civil_from_days (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Commit klonu modu z `.git` (tylko odczyt plików, bez uruchamiania gita).
fn mod_commit(mod_root: &Path) -> Option<String> {
    let git = mod_root.join(".git");
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    let head = head.trim();
    let Some(r) = head.strip_prefix("ref: ") else {
        return Some(head.to_string());
    };
    if let Ok(s) = std::fs::read_to_string(git.join(r)) {
        return Some(s.trim().to_string());
    }
    let packed = std::fs::read_to_string(git.join("packed-refs")).ok()?;
    packed
        .lines()
        .find(|l| l.ends_with(r))
        .and_then(|l| l.split_whitespace().next())
        .map(str::to_string)
}

fn dial_set(v: &[d::DialEntry]) -> BTreeSet<d::DialEntry> {
    v.iter().copied().collect()
}

fn fmt_dial(e: &d::DialEntry) -> String {
    let b = serde_json::to_value(e.bearing).ok();
    let c = serde_json::to_value(e.difficulty).ok();
    format!(
        "{}{}/{}",
        e.speed,
        b.as_ref().and_then(|v| v.as_str()).unwrap_or("?"),
        c.as_ref().and_then(|v| v.as_str()).unwrap_or("?")
    )
}

#[derive(Default)]
struct Gaps {
    ship_aliases: Vec<String>,
    ships_mod_only: Vec<String>,
    ships_xwd2_only: Vec<String>,
    ships_no_model: Vec<String>,
    ships_model_missing_locally: Vec<String>,
    dial_diffs: Vec<String>,
    pilots_xwd2_only: Vec<String>,
    pilots_mod_only: Vec<String>,
    pilots_overridden: Vec<String>,
    pilot_mismatch: Vec<String>,
    pilots_unknown_ship: Vec<String>,
    pilots_no_texture: Vec<String>,
    pilots_own_dial: Vec<String>,
    upgrades_xwd2_only: Vec<String>,
    upgrades_mod_only: Vec<String>,
    upgrades_overridden: Vec<String>,
}

/// Mod używa czasem innego klucza statku niż xwing-data2 (np. `tiededefender` i `tieddefender`).
/// Para jest ustalana z danych: wszyscy wspólni piloci statku modu leżą na jednym statku
/// xwing-data2, który sam nie ma rekordu w modzie.
fn ship_aliases(x: &Xwd2, m: &ModDb) -> BTreeMap<String, String> {
    let mut pairs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (xws, p) in &x.pilots {
        let rec = m
            .pilots_amg
            .get(xws)
            .or(m.pilots_xwa.get(xws))
            .or(m.pilots_legacy.get(xws));
        if let Some(st) = rec.and_then(|r| r.ship_type.clone()) {
            pairs.entry(st).or_default().insert(p.ship.clone());
        }
    }
    let mut out = BTreeMap::new();
    for (mod_ship, targets) in pairs {
        if x.ships.contains_key(&mod_ship) || targets.len() != 1 {
            continue;
        }
        let target = targets.into_iter().next().unwrap();
        if !m.ships.contains_key(&target) && !m.ships_legacy.contains_key(&target) {
            out.insert(mod_ship, target);
        }
    }
    out
}

fn mod_ship_to_new(xws: &str, ms: &ModShip, mod_dial: &[d::DialEntry]) -> Option<d::Ship> {
    let size = ms.size?;
    let mut stats = Vec::new();
    for (k, v) in [
        ("agility", ms.agility),
        ("hull", ms.hull),
        ("shields", ms.shield),
        ("energy", ms.energy),
    ] {
        if let Some(v) = v {
            stats.push(d::Stat {
                kind: k.into(),
                arc: None,
                value: v,
                recovers: None,
            });
        }
    }
    Some(d::Ship {
        xws: xws.to_string(),
        aliases: Vec::new(),
        mod_xws: None,
        name: ms.name.clone().unwrap_or_else(|| xws.to_string()),
        size,
        factions: ms.factions.clone(),
        stats,
        hull: ms.hull.unwrap_or(0),
        shields: ms.shield.unwrap_or(0),
        agility: ms.agility.unwrap_or(0),
        energy: ms.energy,
        dial: mod_dial.to_vec(),
        actions: Vec::new(),
        arcs: None,
        keywords: Vec::new(),
        model: None,
        mod_move_set: Vec::new(),
        sources: Vec::new(),
    })
}

fn build_ships(
    x: &Xwd2,
    m: &ModDb,
    aliases: &BTreeMap<String, String>,
    mod_root: &Path,
    issues: &mut Issues,
    g: &mut Gaps,
) -> Vec<d::Ship> {
    // Klucz w paczce -> (klucz w modzie, plik, rekord modu).
    let mut mod_by_key: BTreeMap<String, (String, &str, &ModShip)> = BTreeMap::new();
    for (file, db) in [
        ("ShipDb.lua", &m.ships),
        ("LegacyShipDb.ttslua", &m.ships_legacy),
    ] {
        for (k, v) in db {
            let key = aliases.get(k).cloned().unwrap_or_else(|| k.clone());
            mod_by_key.insert(key, (k.clone(), file, v));
        }
    }
    let keys: BTreeSet<&String> = x.ships.keys().chain(mod_by_key.keys()).collect();
    let mut out = Vec::new();
    for xws in keys {
        let ms = mod_by_key.get(xws);
        let mut mod_dial = Vec::new();
        if let Some((mk, file, ms)) = ms {
            for c in &ms.move_set {
                match dial::from_mod(c) {
                    Ok(e) => mod_dial.push(e),
                    Err(e) => issues.error(format!("{file}:{mk}: {e}")),
                }
            }
        }
        let mut ship = match (x.ships.get(xws), ms) {
            (Some(s), _) => s.clone(),
            (None, Some((mk, file, ms))) => match mod_ship_to_new(xws, ms, &mod_dial) {
                Some(s) => {
                    g.ships_mod_only
                        .push(format!("{xws} ({file}; bez wartości ataku i akcji)"));
                    s
                }
                None => {
                    issues.error(format!("{file}:{mk}: brak rozmiaru, statek pominięty"));
                    continue;
                }
            },
            (None, None) => unreachable!(),
        };
        match ms {
            Some((mk, _, ms)) => {
                if mk != xws {
                    ship.mod_xws = Some(mk.clone());
                    g.ship_aliases.push(format!("{mk} -> {xws}"));
                }
                ship.arcs = ms.arcs.clone();
                ship.keywords = ms.keywords.clone();
                ship.mod_move_set = ms.move_set.clone();
                ship.model = Some(ms.model.clone()).filter(|m| *m != d::ShipModel::default());
                ship.sources.push("lua".into());
                if x.ships.contains_key(xws) && !mod_dial.is_empty() {
                    let a = dial_set(&ship.dial);
                    let b = dial_set(&mod_dial);
                    if a != b {
                        let only_x: Vec<String> = a.difference(&b).map(fmt_dial).collect();
                        let only_m: Vec<String> = b.difference(&a).map(fmt_dial).collect();
                        g.dial_diffs.push(format!(
                            "{xws}: tylko xwing-data2 [{}], tylko mod [{}]",
                            only_x.join(", "),
                            only_m.join(", ")
                        ));
                    }
                }
                let mut meshes: Vec<&str> = ms.model.mesh.iter().map(String::as_str).collect();
                meshes.extend(ms.model.states.iter().filter_map(|s| s.mesh.as_deref()));
                if meshes.is_empty() {
                    g.ships_no_model.push(xws.clone());
                }
                for p in meshes {
                    if !p.starts_with("http") && !mod_root.join(p).is_file() {
                        g.ships_model_missing_locally.push(format!("{xws}: {p}"));
                    }
                }
            }
            None => {
                g.ships_xwd2_only.push(xws.clone());
                g.ships_no_model.push(xws.clone());
            }
        }
        ship.factions.sort();
        ship.factions.dedup();
        out.push(ship);
    }
    out
}

fn pilot_from_mod(
    r: &ModPilotRec,
    info: Option<&points::PilotInfo>,
    ships: &BTreeMap<&str, &d::Ship>,
    aliases: &BTreeMap<String, String>,
) -> Option<d::Pilot> {
    let st = r.ship_type.clone()?;
    let ship_xws = aliases.get(&st).cloned().unwrap_or(st);
    let ship = ships.get(ship_xws.as_str());
    let mut stats = None;
    if let (Some(sh), Some(s)) = (ship, r.shield)
        && s != sh.shields
    {
        let mut st = sh.stats.clone();
        match st.iter_mut().find(|x| x.kind == "shields") {
            Some(x) => x.value = s,
            None => st.push(d::Stat {
                kind: "shields".into(),
                arc: None,
                value: s,
                recovers: None,
            }),
        }
        stats = Some(st);
    }
    let mut sources = vec!["lua".to_string()];
    let slots = if !r.slots.is_empty() {
        r.slots.clone()
    } else if let Some(i) = info {
        sources.push("points".into());
        i.slots.clone()
    } else {
        Vec::new()
    };
    let keywords = if r.keywords.is_empty() {
        info.map(|i| i.keywords.clone()).unwrap_or_default()
    } else {
        r.keywords.clone()
    };
    Some(d::Pilot {
        xws: r.xws.clone(),
        aliases: Vec::new(),
        name: r
            .name
            .clone()
            .or_else(|| info.map(|i| i.name.clone()).filter(|n| !n.is_empty()))
            .unwrap_or_else(|| r.xws.clone()),
        caption: r
            .title
            .clone()
            .or_else(|| info.and_then(|i| i.subtitle.clone())),
        ship: ship_xws,
        faction: r.faction.clone()?,
        initiative: r.initiative.unwrap_or(0),
        limited: r.limited.or(info.and_then(|i| i.limited)).unwrap_or(0),
        force: r.force.map(|v| d::Force {
            value: v,
            recovers: None,
            side: Vec::new(),
        }),
        charges: r.charge.map(|v| d::Charges {
            value: v,
            recovers: None,
        }),
        slots,
        actions: ship.map(|s| s.actions.clone()).unwrap_or_default(),
        stats,
        dial: None,
        ability: None,
        text: None,
        ship_ability: None,
        keywords,
        conditions: Vec::new(),
        engagement: None,
        standard_loadout: None,
        standardized_upgrades: Vec::new(),
        formats: d::Formats::default(),
        rulesets: Vec::new(),
        model: None,
        arcs: None,
        mod_data: d::ModPilot::default(),
        sources,
    })
}

fn build_pilots(
    x: &Xwd2,
    m: &ModDb,
    ships: &[d::Ship],
    aliases: &BTreeMap<String, String>,
    sets: &[LoadedSet],
    issues: &mut Issues,
    g: &mut Gaps,
) -> Vec<d::Pilot> {
    let ship_map: BTreeMap<&str, &d::Ship> = ships.iter().map(|s| (s.xws.as_str(), s)).collect();
    // Zapas opisu z punktów: najpierw XWA, potem X2PO, potem AMG.
    let info_of = |xws: &str| -> Option<&points::PilotInfo> {
        ["XWA", "X2PO", "AMG"]
            .iter()
            .filter_map(|id| sets.iter().find(|s| s.set.id == *id))
            .find_map(|s| s.pilot_info.get(xws))
    };
    let keys: BTreeSet<&String> = x
        .pilots
        .keys()
        .chain(m.pilots_amg.keys())
        .chain(m.pilots_xwa.keys())
        .chain(m.pilots_legacy.keys())
        .collect();
    let mut out = Vec::new();
    for xws in keys {
        let amg = m.pilots_amg.get(xws);
        let xwa = m.pilots_xwa.get(xws);
        let legacy = m.pilots_legacy.get(xws);
        if amg.is_some() && xwa.is_some() {
            g.pilots_overridden
                .push(format!("{xws}: XwaPilotDb nadpisuje PilotDb"));
        }
        if amg.is_some() && legacy.is_some() {
            g.pilots_overridden
                .push(format!("{xws}: LegacyPilotDb nadpisuje PilotDb"));
        }
        let rec = amg.or(xwa).or(legacy);
        let mut p = match (x.pilots.get(xws), rec) {
            (Some(p), _) => p.clone(),
            (None, Some(r)) => match pilot_from_mod(r, info_of(xws), &ship_map, aliases) {
                Some(p) => {
                    g.pilots_mod_only.push(format!(
                        "{xws} ({})",
                        if amg.is_some() {
                            "PilotDb"
                        } else if xwa.is_some() {
                            "XwaPilotDb"
                        } else {
                            "LegacyPilotDb"
                        }
                    ));
                    p
                }
                None => {
                    issues.error(format!(
                        "{xws}: pilot modu bez ship_type lub frakcji, pominięty"
                    ));
                    continue;
                }
            },
            (None, None) => unreachable!(),
        };
        match rec {
            Some(r) => {
                if x.pilots.contains_key(xws) {
                    p.sources.push("lua".into());
                    let mut diffs = Vec::new();
                    if let Some(st) = &r.ship_type {
                        let st_key = aliases.get(st).unwrap_or(st);
                        if *st_key != p.ship {
                            diffs.push(format!("statek {} / {st}", p.ship));
                        }
                    }
                    if r.faction.as_deref().is_some_and(|s| s != p.faction) {
                        diffs.push(format!(
                            "frakcja {} / {}",
                            p.faction,
                            r.faction.as_deref().unwrap_or("")
                        ));
                    }
                    if r.initiative.is_some_and(|i| i != p.initiative) {
                        diffs.push(format!(
                            "inicjatywa {} / {}",
                            p.initiative,
                            r.initiative.unwrap_or(0)
                        ));
                    }
                    if !diffs.is_empty() {
                        g.pilot_mismatch
                            .push(format!("{xws}: {} (xwing-data2 / mod)", diffs.join(", ")));
                    }
                    if p.standard_loadout.is_none() {
                        p.standardized_upgrades = r.standardized.clone();
                    }
                } else {
                    p.standardized_upgrades = r.standardized.clone();
                }
                p.model = Some(d::PilotModel {
                    texture: r.texture.clone(),
                    mesh: r.mesh.clone(),
                })
                .filter(|m| *m != d::PilotModel::default());
                if r.texture.is_none() {
                    g.pilots_no_texture.push(xws.clone());
                }
                p.arcs = r.arcs.clone();
                p.mod_data = r.data.clone();
                if !r.move_set.is_empty() {
                    let mut own = Vec::new();
                    for c in &r.move_set {
                        match dial::from_mod(c) {
                            Ok(e) => own.push(e),
                            Err(e) => issues.error(format!("{xws}: {e}")),
                        }
                    }
                    g.pilots_own_dial.push(xws.clone());
                    p.dial = Some(own);
                }
                p.rulesets = rulesets_for(amg.is_some(), xwa.is_some(), legacy.is_some());
            }
            None => g.pilots_xwd2_only.push(xws.clone()),
        }
        if !ship_map.contains_key(p.ship.as_str()) {
            g.pilots_unknown_ship.push(format!("{xws}: {}", p.ship));
            continue;
        }
        out.push(p);
    }
    out
}

fn upgrade_from_mod(r: &ModUpgradeRec) -> Option<d::Upgrade> {
    let name = r.name.clone()?;
    let slot = r.slot.clone()?;
    Some(d::Upgrade {
        xws: r.xws.clone(),
        aliases: Vec::new(),
        name: name.clone(),
        limited: r.limited.unwrap_or(0),
        slot: slot.clone(),
        sides: vec![d::UpgradeSide {
            title: name,
            kind: slot.clone(),
            ability: None,
            text: None,
            slots: vec![slot],
            actions: Vec::new(),
            grants: Vec::new(),
            charges: r.data.charge.map(|v| d::Charges {
                value: v,
                recovers: None,
            }),
            force: r.force.map(|v| d::Force {
                value: v,
                recovers: None,
                side: Vec::new(),
            }),
            attack: None,
            device: None,
            conditions: Vec::new(),
            ship_ability: None,
            restrictions: Vec::new(),
        }],
        restrictions: r.restriction.clone(),
        standard_loadout_only: false,
        formats: d::Formats::default(),
        dual: r.dual,
        rulesets: Vec::new(),
        mod_data: d::ModUpgrade::default(),
        sources: vec!["lua".into()],
    })
}

fn build_upgrades(x: &Xwd2, m: &ModDb, issues: &mut Issues, g: &mut Gaps) -> Vec<d::Upgrade> {
    let keys: BTreeSet<&String> = x
        .upgrades
        .keys()
        .chain(m.upgrades_amg.keys())
        .chain(m.upgrades_xwa.keys())
        .chain(m.upgrades_legacy.keys())
        .collect();
    let mut out = Vec::new();
    for xws in keys {
        let amg = m.upgrades_amg.get(xws);
        let xwa = m.upgrades_xwa.get(xws);
        let legacy = m.upgrades_legacy.get(xws);
        if amg.is_some() && (xwa.is_some() || legacy.is_some()) {
            g.upgrades_overridden.push(xws.clone());
        }
        let rec = amg.or(xwa).or(legacy);
        let mut u = match (x.upgrades.get(xws), rec) {
            (Some(u), _) => u.clone(),
            (None, Some(r)) => match upgrade_from_mod(r) {
                Some(u) => {
                    g.upgrades_mod_only.push(xws.clone());
                    u
                }
                None => {
                    issues.error(format!(
                        "{xws}: ulepszenie modu bez nazwy lub slotu, pominięte"
                    ));
                    continue;
                }
            },
            (None, None) => unreachable!(),
        };
        match rec {
            Some(r) => {
                if x.upgrades.contains_key(xws) {
                    u.sources.push("lua".into());
                }
                u.dual |= r.dual;
                u.mod_data = r.data.clone();
                u.rulesets = rulesets_for(amg.is_some(), xwa.is_some(), legacy.is_some());
            }
            None => g.upgrades_xwd2_only.push(xws.clone()),
        }
        out.push(u);
    }
    out
}

/// Zestaw punktów Legacy (wyłączony domyślnie, decyzja użytkownika 2026-11-29).
const LEGACY_SET: &str = "X2PO";

/// Karta wyłącznie Legacy: wg baz modu tylko w `Legacy*Db` (zestawy `["X2PO"]`).
fn legacy_only(rulesets: &[String]) -> bool {
    rulesets.len() == 1 && rulesets[0] == LEGACY_SET
}

/// Karty wyłącznie Legacy. Piloci i ulepszenia: `legacy_only(rulesets)` (w modzie tylko
/// `LegacyPilotDb`/`LegacyUpgradeDb`, poza `PilotDb`/`UpgradeDb` i bazami XWA). Statki: bez
/// żadnego pilota spoza Legacy i jednocześnie z pilotem Legacy albo tylko z `LegacyShipDb`
/// (nie z `ShipDb.lua` ani xwing-data2). Statek bez pilotów spoza modu (np. z samego
/// xwing-data2) nie jest kartą Legacy.
fn find_legacy(
    ships: &[d::Ship],
    pilots: &[d::Pilot],
    upgrades: &[d::Upgrade],
    legacy_db_ships: &BTreeSet<String>,
) -> yasbsrc::Exclude {
    let mut ex = yasbsrc::Exclude::default();
    let mut legacy_ship: BTreeSet<&str> = BTreeSet::new();
    let mut other_ship: BTreeSet<&str> = BTreeSet::new();
    for p in pilots {
        if legacy_only(&p.rulesets) {
            ex.pilots.insert(p.xws.clone());
            legacy_ship.insert(&p.ship);
        } else {
            other_ship.insert(&p.ship);
        }
    }
    for s in ships {
        let k = s.xws.as_str();
        if !other_ship.contains(k) && (legacy_ship.contains(k) || legacy_db_ships.contains(k)) {
            ex.ships.insert(s.xws.clone());
        }
    }
    for u in upgrades {
        if legacy_only(&u.rulesets) {
            ex.upgrades.insert(u.xws.clone());
        }
    }
    ex
}

/// Zestaw punktów AMG (wyłączony domyślnie, decyzja użytkownika 2026-11-29: tylko XWA).
const AMG_SET: &str = "AMG";

/// Karty wyłącznie AMG (bez `--amg` poza paczką). Wg baz modu każda karta z `PilotDb`/`UpgradeDb`
/// należy też do XWA (`rulesets_for`), więc definicja idzie po punktach: pilot/ulepszenie
/// z punktami w zestawie AMG, bez punktów w zestawie XWA (xwing-points), bez wpisu w
/// `XwaPilotDb`/`XwaUpgradeDb` modu i (gdy YASB jest wczytany) bez odpowiednika w YASB (ten sam
/// klucz albo cel aliasu). Karty bez punktów w AMG (np. tylko z xwing-data2) zostają.
fn amg_candidates(
    pilots: &[d::Pilot],
    upgrades: &[d::Upgrade],
    amg: &points::LoadedSet,
    xwa: &points::LoadedSet,
    m: &ModDb,
) -> yasbsrc::Exclude {
    let mut ex = yasbsrc::Exclude::default();
    let has_amg = |r: &[String]| r.iter().any(|s| s == AMG_SET);
    for p in pilots {
        if has_amg(&p.rulesets)
            && amg.set.pilots.contains_key(&p.xws)
            && !xwa.set.pilots.contains_key(&p.xws)
            && !m.pilots_xwa.contains_key(&p.xws)
        {
            ex.pilots.insert(p.xws.clone());
        }
    }
    for u in upgrades {
        if has_amg(&u.rulesets)
            && amg.set.upgrades.contains_key(&u.xws)
            && !xwa.set.upgrades.contains_key(&u.xws)
            && !m.upgrades_xwa.contains_key(&u.xws)
        {
            ex.upgrades.insert(u.xws.clone());
        }
    }
    ex
}

/// Statki wyłączone razem z kartami AMG: mają piloty usuwane i żadnego pozostającego.
fn amg_ships(ships: &[d::Ship], pilots: &[d::Pilot], ex: &yasbsrc::Exclude) -> BTreeSet<String> {
    let mut gone: BTreeSet<&str> = BTreeSet::new();
    let mut kept: BTreeSet<&str> = BTreeSet::new();
    for p in pilots {
        if ex.pilots.contains(&p.xws) {
            gone.insert(&p.ship);
        } else {
            kept.insert(&p.ship);
        }
    }
    ships
        .iter()
        .filter(|s| gone.contains(s.xws.as_str()) && !kept.contains(s.xws.as_str()))
        .map(|s| s.xws.clone())
        .collect()
}

/// Warstwa bazowa jako zestaw plików i `rulesets.json` dla wybranych zestawów punktów.
fn assemble(
    x: &Xwd2,
    ships: &Vec<d::Ship>,
    pilots: &Vec<d::Pilot>,
    upgrades: &Vec<d::Upgrade>,
    set_defs: &[(&RulesetDef, &LoadedSet)],
) -> (d::Rulesets, d::DataFiles) {
    let rulesets = d::Rulesets {
        default: DEFAULT_RULESET.to_string(),
        rulesets: set_defs
            .iter()
            .map(|(r, s)| d::Ruleset {
                id: r.id.to_string(),
                label: r.label.to_string(),
                description: s.description.clone(),
                source: s.source.clone(),
                points: format!("points/{}.json", r.id),
                card_format: r.card_format.to_string(),
                card_images: card_base(r),
            })
            .collect(),
    };
    let mut files = d::DataFiles::new();
    files.insert(d::SHIPS_FILE.into(), d::to_json_bytes(ships));
    files.insert(d::PILOTS_FILE.into(), d::to_json_bytes(pilots));
    files.insert(d::UPGRADES_FILE.into(), d::to_json_bytes(upgrades));
    files.insert(d::CONDITIONS_FILE.into(), d::to_json_bytes(&x.conditions));
    files.insert(d::DAMAGE_DECK_FILE.into(), d::to_json_bytes(&x.damage_deck));
    files.insert(d::FACTIONS_FILE.into(), d::to_json_bytes(&x.factions));
    files.insert(d::RULESETS_FILE.into(), d::to_json_bytes(&rulesets));
    for (_, s) in set_defs {
        files.insert(
            format!("points/{}.json", s.set.id),
            d::to_json_bytes(&s.set),
        );
    }
    (rulesets, files)
}

fn stub_manifest() -> d::Manifest {
    d::Manifest {
        format: d::PACK_FORMAT,
        built: String::new(),
        data_hash: String::new(),
        sources: Vec::new(),
        media_origins: BTreeMap::new(),
        media: None,
        base_hash: None,
        yasb: None,
    }
}

/// Usuwa z listy raportu wpisy o kartach wyłączonych (klucz to pierwsze słowo wpisu).
fn drop_entries(v: &mut Vec<String>, keys: &BTreeSet<String>) {
    v.retain(|e| {
        let k = e.split([' ', ':']).next().unwrap_or("");
        !keys.contains(k)
    });
}

pub fn run(a: &Args) -> Result<(), String> {
    let mut issues = Issues::default();
    let x = xwd2::load(&a.xwd2, &mut issues)?;
    let mut m = modsrc::load(&a.mod_root, &mut issues)?;
    let mod_remaps = overrides::remap_mod(&mut m, &a.overrides)?;
    let versions = points::versions(&a.points)?;
    // Wszystkie zestawy są wczytywane (X2PO też jest zapasem opisu pilotów modu), ale do
    // paczki trafia X2PO tylko z `--legacy`.
    let mut all_sets = Vec::new();
    for r in RULESETS {
        let entry = versions
            .get(r.id)
            .ok_or_else(|| format!("points-version.json: brak zestawu {}", r.id))?;
        all_sets.push(points::load_set(&a.points, r.id, entry, &mut issues)?);
    }

    let mut g = Gaps::default();
    let aliases = ship_aliases(&x, &m);
    let mut ships = build_ships(&x, &m, &aliases, &a.mod_root, &mut issues, &mut g);
    let mut pilots = build_pilots(&x, &m, &ships, &aliases, &all_sets, &mut issues, &mut g);
    let mut upgrades = build_upgrades(&x, &m, &mut issues, &mut g);
    let ys = match &a.yasb {
        Some(dir) => Some(yasbsrc::load(dir, &mut issues)?),
        None => None,
    };

    // Legacy: domyślnie poza paczką (archiwum), z `--legacy` jak dawniej.
    let legacy_db_ships: BTreeSet<String> = m
        .ships_legacy
        .keys()
        .map(|k| aliases.get(k).cloned().unwrap_or_else(|| k.clone()))
        .filter(|k| !x.ships.contains_key(k))
        .collect();
    let legacy = find_legacy(&ships, &pilots, &upgrades, &legacy_db_ships);
    let no_exclude = yasbsrc::Exclude::default();
    let exclude = if a.legacy {
        &legacy
    } else {
        pilots.retain(|p| !legacy.pilots.contains(&p.xws));
        upgrades.retain(|u| !legacy.upgrades.contains(&u.xws));
        ships.retain(|s| !legacy.ships.contains(&s.xws));
        for r in pilots
            .iter_mut()
            .map(|p| &mut p.rulesets)
            .chain(upgrades.iter_mut().map(|u| &mut u.rulesets))
        {
            r.retain(|s| s != LEGACY_SET);
        }
        let all: BTreeSet<String> = legacy
            .pilots
            .iter()
            .chain(&legacy.upgrades)
            .chain(&legacy.ships)
            .cloned()
            .collect();
        for v in [
            &mut g.ships_mod_only,
            &mut g.ships_no_model,
            &mut g.pilots_mod_only,
            &mut g.pilots_overridden,
            &mut g.pilot_mismatch,
            &mut g.pilots_no_texture,
            &mut g.pilots_own_dial,
            &mut g.upgrades_mod_only,
            &mut g.upgrades_overridden,
        ] {
            drop_entries(v, &all);
        }
        &no_exclude
    };
    let removed = if a.legacy { None } else { Some(&legacy) };
    let mut set_defs: Vec<(&RulesetDef, &LoadedSet)> = RULESETS
        .iter()
        .zip(&all_sets)
        .filter(|(r, _)| a.legacy || r.id != LEGACY_SET)
        .collect();

    // AMG: domyślnie poza paczką (archiwum), z `--amg` jak dawniej. Odpowiednik w YASB
    // sprawdza próbne złożenie pełnej paczki (klucze YASB i cele aliasów).
    let mut amg_ex = yasbsrc::Exclude::default();
    if !a.amg {
        let amg_set = all_sets.iter().find(|s| s.set.id == AMG_SET).unwrap();
        let xwa_set = all_sets
            .iter()
            .find(|s| s.set.id == DEFAULT_RULESET)
            .unwrap();
        amg_ex = amg_candidates(&pilots, &upgrades, amg_set, xwa_set, &m);
        if let (Some(y), false) = (&ys, amg_ex.is_empty()) {
            let (_, files) = assemble(&x, &ships, &pilots, &upgrades, &set_defs);
            let ap = yasbsrc::apply(
                stub_manifest(),
                files,
                y,
                exclude,
                &d::YasbExcluded::default(),
                &a.overrides.yasb_aliases,
            )?;
            let al = &ap.aliases.aliases;
            amg_ex.pilots.retain(|k| {
                !al.pilots.values().any(|v| v == k) && !y.cards.pilots.iter().any(|c| c.xws == *k)
            });
            amg_ex.upgrades.retain(|k| {
                !al.upgrades.values().any(|v| v == k)
                    && !y.cards.upgrades.iter().any(|c| c.xws == *k)
            });
        }
        amg_ex.ships = amg_ships(&ships, &pilots, &amg_ex);
        pilots.retain(|p| !amg_ex.pilots.contains(&p.xws));
        upgrades.retain(|u| !amg_ex.upgrades.contains(&u.xws));
        ships.retain(|s| !amg_ex.ships.contains(&s.xws));
        for r in pilots
            .iter_mut()
            .map(|p| &mut p.rulesets)
            .chain(upgrades.iter_mut().map(|u| &mut u.rulesets))
        {
            r.retain(|s| s != AMG_SET);
        }
        let all: BTreeSet<String> = amg_ex
            .pilots
            .iter()
            .chain(&amg_ex.upgrades)
            .chain(&amg_ex.ships)
            .cloned()
            .collect();
        for v in [
            &mut g.ships_mod_only,
            &mut g.ships_no_model,
            &mut g.pilots_mod_only,
            &mut g.pilots_overridden,
            &mut g.pilot_mismatch,
            &mut g.pilots_no_texture,
            &mut g.pilots_own_dial,
            &mut g.upgrades_mod_only,
            &mut g.upgrades_overridden,
        ] {
            drop_entries(v, &all);
        }
        set_defs.retain(|(r, _)| r.id != AMG_SET);
    }

    // Epic i karty spoza XWA: domyślnie poza paczką (archiwum), z `--epic` / `--non-xwa` jak
    // dawniej. Klasyfikacja na próbnym złożeniu danych efektywnych; po usunięciu kart aliasy
    // liczą się od nowa, więc krok jest powtarzany, aż nic nowego nie wypadnie.
    let mut epic_ex = scope::Found::default();
    let mut nonxwa_ex = scope::Found::default();
    let mut nonxwa_kept = Vec::new();
    let mut yasb_ex = d::YasbExcluded::default();
    if !(a.epic && a.non_xwa) {
        let mut round = 0;
        loop {
            let (_, files) = assemble(&x, &ships, &pilots, &upgrades, &set_defs);
            let eff = match &ys {
                Some(y) => {
                    yasbsrc::apply(
                        stub_manifest(),
                        files,
                        y,
                        exclude,
                        &yasb_ex,
                        &a.overrides.yasb_aliases,
                    )?
                    .effective
                }
                None => {
                    let mut st = stub_manifest();
                    st.data_hash = d::data_hash_of_files(&files);
                    d::PackData::from_files(st, &files)
                        .map_err(|e| format!("warstwa bazowa: {e}"))?
                }
            };
            let mut ep = if a.epic {
                scope::Found::default()
            } else {
                scope::find_epic(&eff, ys.as_ref().map(|y| &y.cards))
            };
            let (mut nx, kept) = if a.non_xwa {
                (scope::Found::default(), Vec::new())
            } else {
                scope::find_non_xwa(&eff)
            };
            nonxwa_kept = kept;
            if ep.is_empty() && nx.is_empty() {
                break;
            }
            round += 1;
            if round > 5 {
                return Err("wyłączanie kart Epic/spoza XWA nie zbiega się po 5 krokach".into());
            }
            let gone: BTreeSet<&str> = ep
                .pilots
                .keys()
                .chain(nx.pilots.keys())
                .map(String::as_str)
                .collect();
            let epic_p: BTreeSet<&str> = ep.pilots.keys().map(String::as_str).collect();
            for (s, all_epic) in scope::orphan_ships(&eff, &gone, &epic_p) {
                if all_epic {
                    ep.ships
                        .insert(s, "wszyscy piloci statku to karty Epic".into());
                } else {
                    nx.ships.insert(s, "wszyscy piloci statku wyłączeni".into());
                }
            }
            if let Some(y) = &ys {
                let yp: BTreeSet<&str> = y.cards.pilots.iter().map(|p| p.xws.as_str()).collect();
                let yu: BTreeSet<&str> = y.cards.upgrades.iter().map(|u| u.xws.as_str()).collect();
                let names: Vec<String> = y
                    .cards
                    .ships
                    .keys()
                    .map(|n| icewing_data::yasb::canonicalize(n))
                    .collect();
                let ysh: BTreeSet<&str> = names.iter().map(String::as_str).collect();
                for f in [&ep, &nx] {
                    for p in eff.pilots.iter().filter(|p| f.pilots.contains_key(&p.xws)) {
                        yasb_ex
                            .pilots
                            .extend(scope::yasb_keys(&p.xws, &p.aliases, &yp));
                    }
                    for u in eff
                        .upgrades
                        .iter()
                        .filter(|u| f.upgrades.contains_key(&u.xws))
                    {
                        yasb_ex
                            .upgrades
                            .extend(scope::yasb_keys(&u.xws, &u.aliases, &yu));
                    }
                    for s in eff.ships.iter().filter(|s| f.ships.contains_key(&s.xws)) {
                        yasb_ex
                            .ships
                            .extend(scope::yasb_keys(&s.xws, &s.aliases, &ysh));
                    }
                }
                for v in [
                    &mut yasb_ex.pilots,
                    &mut yasb_ex.upgrades,
                    &mut yasb_ex.ships,
                ] {
                    v.sort();
                    v.dedup();
                }
            }
            let out_p = |k: &String| ep.pilots.contains_key(k) || nx.pilots.contains_key(k);
            let out_u = |k: &String| ep.upgrades.contains_key(k) || nx.upgrades.contains_key(k);
            let out_s = |k: &String| ep.ships.contains_key(k) || nx.ships.contains_key(k);
            pilots.retain(|p| !out_p(&p.xws));
            upgrades.retain(|u| !out_u(&u.xws));
            ships.retain(|s| !out_s(&s.xws));
            epic_ex.extend(ep);
            nonxwa_ex.extend(nx);
        }
        let all: BTreeSet<String> = [&epic_ex, &nonxwa_ex]
            .iter()
            .flat_map(|f| {
                f.pilots
                    .keys()
                    .chain(f.upgrades.keys())
                    .chain(f.ships.keys())
            })
            .cloned()
            .collect();
        for v in [
            &mut g.ships_mod_only,
            &mut g.ships_xwd2_only,
            &mut g.ships_no_model,
            &mut g.pilots_xwd2_only,
            &mut g.pilots_mod_only,
            &mut g.pilots_overridden,
            &mut g.pilot_mismatch,
            &mut g.pilots_no_texture,
            &mut g.pilots_own_dial,
            &mut g.upgrades_xwd2_only,
            &mut g.upgrades_mod_only,
            &mut g.upgrades_overridden,
        ] {
            drop_entries(v, &all);
        }
    }
    // Teksty z nadpisań (karty, których tekstu nie ma żadne źródło).
    let (text_fixes, text_missing) =
        overrides::apply_texts(&mut pilots, &mut upgrades, &a.overrides);
    for k in &text_missing {
        issues.warn(format!(
            "overrides.json: brak karty {k} w paczce, tekst pominięty"
        ));
    }

    // Warstwa bazowa w pamięci (wspólny pisarz `to_json_bytes`), potem tabela aliasów
    // i nakładka YASB z `icewing_data::overlay` (jedyna implementacja scalania). Do `data\`
    // trafia warstwa bazowa; dane efektywne liczy aplikacja (tu: tylko skrót i raport).
    let (rulesets, mut files) = assemble(&x, &ships, &pilots, &upgrades, &set_defs);
    files.insert(d::OBSTACLES_FILE.into(), d::obstacle_file().to_vec());
    // Zdolności klikalne i manewry zamienne (krok 10c.4): wpisy kart obecnych w paczce.
    let ab = crate::abilities::build(&a.abilities, &pilots, &upgrades);
    files.insert(d::ABILITIES_FILE.into(), d::to_json_bytes(&ab.file));
    // Programy kart (krok P.13.7): wszystkie wpisy ze źródeł; zgodność kluczy z kartami sprawdza
    // `check-abilities` na danych efektywnych (baza nie zna kart dodanych przez YASB).
    files.insert(
        d::ABILITY_SPECS_FILE.into(),
        d::to_json_bytes(&a.ability_specs.to_file()),
    );
    let mut stub = stub_manifest();
    let (base, ap) = match &ys {
        Some(y) => {
            let ap = yasbsrc::apply(stub, files, y, exclude, &yasb_ex, &a.overrides.yasb_aliases)?;
            (ap.base.clone(), Some(ap))
        }
        None => {
            stub.data_hash = d::data_hash_of_files(&files);
            let b = d::PackData::from_files(stub, &files)
                .map_err(|e| format!("warstwa bazowa: {e}"))?;
            (b, None)
        }
    };
    let eff = ap.as_ref().map(|ap| &ap.effective).unwrap_or(&base);
    let base_hash = base.manifest.data_hash.clone();

    // Zapis warstwy danych od zera, żeby stare pliki nie zmieniały data_hash.
    let data = a.out.join("data");
    if data.exists() {
        std::fs::remove_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    }
    for (rel, bytes) in base.to_files() {
        write_bytes(&data.join(rel), &bytes)?;
    }
    let data_hash = d::data_hash(&data).map_err(|e| e.to_string())?;
    if data_hash != base_hash {
        return Err(format!(
            "data_hash z dysku {data_hash} różny od skrótu w pamięci {base_hash}"
        ));
    }
    // Migawka YASB (z `LICENSE`, MIT wymaga noty): tylko bieżący commit.
    let yasb_dir = a.out.join("yasb");
    if yasb_dir.exists() {
        std::fs::remove_dir_all(&yasb_dir).map_err(|e| format!("{}: {e}", yasb_dir.display()))?;
    }
    if let Some(y) = &ys {
        for (f, bytes) in &y.files {
            write_bytes(&yasb_dir.join(&y.sha).join(f), bytes)?;
        }
    }
    let build_dir = a.out.join("build");
    if build_dir.exists() {
        std::fs::remove_dir_all(&build_dir).map_err(|e| format!("{}: {e}", build_dir.display()))?;
    }
    for (file, v) in &m.dumps {
        write_json(&build_dir.join("lua").join(format!("{file}.json")), v)?;
    }

    let xs = fetch::read_stamp(&a.xwd2);
    let ps = fetch::read_stamp(&a.points);
    // Opis warstwy grafiki z poprzedniego manifestu zostaje (build-data nie rusza `media\`).
    let old_media = std::fs::read(a.out.join("manifest.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<d::Manifest>(&b).ok())
        .and_then(|m| m.media);
    let mut sources = vec![
        d::SourceInfo {
            id: "xwing-data2".into(),
            url: xs
                .as_ref()
                .map(|s| s.url.clone())
                .unwrap_or_else(|| "https://github.com/xwingtmg/xwing-data2".into()),
            revision: xs.and_then(|s| s.commit),
            version: Some(x.version.clone()),
            license: Some("MIT".into()),
        },
        d::SourceInfo {
            id: "xwing-points".into(),
            url: ps
                .as_ref()
                .map(|s| s.url.clone())
                .unwrap_or_else(|| "https://github.com/eirikmun/xwing-points".into()),
            revision: ps.and_then(|s| s.commit),
            version: Some(
                set_defs
                    .iter()
                    .map(|(_, s)| format!("{} {}", s.set.id, s.set.revision))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            license: None,
        },
        d::SourceInfo {
            id: "TTS_X-Wing2.0".into(),
            url: "https://github.com/JohnnyCheese/TTS_X-Wing2.0".into(),
            revision: mod_commit(&a.mod_root),
            version: None,
            license: Some("GPL-3.0".into()),
        },
    ];
    if let Some(y) = &ys {
        sources.push(d::SourceInfo {
            id: "yasb".into(),
            url: y.url.clone(),
            revision: Some(y.sha.clone()),
            version: y.cards.xwa_version.clone(),
            license: Some("MIT".into()),
        });
    }
    let manifest = d::Manifest {
        format: d::PACK_FORMAT,
        built: now_utc(),
        data_hash: data_hash.clone(),
        sources,
        media_origins: BTreeMap::from([
            ("mod".to_string(), modsrc::MOD_RAW_PREFIX.to_string()),
            ("cards-2.5".to_string(), card_base(&RULESETS[1])),
            ("cards-2.0-legacy".to_string(), card_base(&RULESETS[2])),
        ]),
        media: old_media,
        base_hash: Some(data_hash.clone()),
        yasb: ys.as_ref().map(|y| d::YasbInfo {
            sha: y.sha.clone(),
            content_hash: y.content_hash.clone(),
            xwa_version: y.cards.xwa_version.clone(),
            effective_hash: Some(eff.manifest.data_hash.clone()),
        }),
    };
    write_json(&a.out.join("manifest.json"), &manifest)?;
    // Kontrola: paczka wczytuje się tak, jak wczyta ją aplikacja, a nakładka na migawce
    // z dysku daje zapisany skrót danych efektywnych (to samo co `check-pack`).
    let checked = check::check(&a.out).map_err(|e| format!("kontrola paczki: {e}"))?;

    // Raport.
    let pilot_set: BTreeSet<&str> = eff.pilots.iter().map(|p| p.xws.as_str()).collect();
    let upgrade_set: BTreeSet<&str> = eff.upgrades.iter().map(|u| u.xws.as_str()).collect();
    let mut r = Report::default();
    r.line("icewing-pack build-data: raport");
    r.line(format!(
        "data_hash (warstwa bazowa, base_hash): {data_hash}"
    ));
    match &checked.effective_hash {
        Some(e) => r.line(format!("skrót danych efektywnych (baza + YASB): {e}")),
        None => r.line("YASB: brak (--no-yasb); dane efektywne = warstwa bazowa"),
    }
    r.line(format!(
        "Legacy: {}",
        if a.legacy {
            "w paczce (--legacy): zestaw X2PO i karty wyłącznie Legacy"
        } else {
            "poza paczką (archiwum; przywraca --legacy)"
        }
    ));
    r.line(format!(
        "AMG: {}",
        if a.amg {
            "w paczce (--amg): zestaw AMG i karty wyłącznie AMG"
        } else {
            "poza paczką (archiwum; przywraca --amg)"
        }
    ));
    r.line(format!(
        "Epic: {}",
        if a.epic {
            "w paczce (--epic)".to_string()
        } else {
            format!(
                "poza paczką (archiwum; przywraca --epic): piloci {}, ulepszenia {}, statki {}",
                epic_ex.pilots.len(),
                epic_ex.upgrades.len(),
                epic_ex.ships.len()
            )
        }
    ));
    r.line(format!(
        "spoza XWA: {}",
        if a.non_xwa {
            "w paczce (--non-xwa)".to_string()
        } else {
            format!(
                "poza paczką (archiwum; przywraca --non-xwa): piloci {}, ulepszenia {}, statki {}",
                nonxwa_ex.pilots.len(),
                nonxwa_ex.upgrades.len(),
                nonxwa_ex.ships.len()
            )
        }
    ));
    r.line(format!(
        "nadpisania (overrides.json): teksty {}, klucze modu {}, aliasy YASB {}",
        text_fixes.len(),
        mod_remaps.len(),
        a.overrides.yasb_aliases.pilots.len() + a.overrides.yasb_aliases.upgrades.len()
    ));
    r.line(format!(
        "zdolności (abilities.json): karty ze zdolnościami {}, z manewrami zamiennymi {}, odrzucone wpisy {}, nieprzepisane karty z docs/abilities-mod.md {}",
        ab.with_abilities.len(),
        ab.with_options.len(),
        ab.warnings.len(),
        ab.not_ported.len()
    ));
    // Broń specjalna (krok 12b.4, PLAN.md 12b R9): wymagania, koszt i skutek trafienia liczy
    // import eskadry z tekstu karty (`squad::attack_terms`); tu kontrola wzorca na danych
    // efektywnych, karty niedopasowane dostają w grze wartości domyślne.
    let (attack_cards, attack_unmatched) = attack_terms_report(eff);
    r.line(format!(
        "attack terms: {attack_cards} cards, {} unmatched",
        attack_unmatched.len()
    ));
    r.line(format!("xwing-data2: {}", x.version));
    for (_, s) in &set_defs {
        let e = eff.points.get(&s.set.id).unwrap_or(&s.set);
        r.line(format!(
            "punkty {} (dane efektywne): rewizja {} ({}), piloci {}, ulepszenia {}",
            e.id,
            e.revision,
            e.effective_date,
            e.pilots.len(),
            e.upgrades.len()
        ));
    }
    r.line(format!("domyślny zestaw: {DEFAULT_RULESET}"));
    r.header("Liczby rekordów (warstwa bazowa / dane efektywne)");
    r.line(format!(
        "statki: {} / {}",
        base.ships.len(),
        eff.ships.len()
    ));
    r.line(format!(
        "piloci: {} / {}",
        base.pilots.len(),
        eff.pilots.len()
    ));
    r.line(format!(
        "ulepszenia: {} / {}",
        base.upgrades.len(),
        eff.upgrades.len()
    ));
    r.line(format!(
        "stany (conditions): {} / {}",
        base.conditions.len(),
        eff.conditions.len()
    ));
    r.line(format!(
        "talia uszkodzeń: {} rodzajów, {} kart",
        x.damage_deck.cards.len(),
        x.damage_deck.cards.iter().map(|c| c.amount).sum::<u32>()
    ));
    r.line(format!("frakcje: {}", x.factions.len()));
    r.line(format!(
        "bazy modu: ShipDb {} (+{} z LegacyShipDb), PilotDb {}, XwaPilotDb {}, LegacyPilotDb {}, UpgradeDb {}, XwaUpgradeDb {}, LegacyUpgradeDb {}",
        m.ships.len(),
        m.ships_legacy.len(),
        m.pilots_amg.len(),
        m.pilots_xwa.len(),
        m.pilots_legacy.len(),
        m.upgrades_amg.len(),
        m.upgrades_xwa.len(),
        m.upgrades_legacy.len()
    ));
    r.line(format!(
        "xwing-data2: statki {}, piloci {}, ulepszenia {}",
        x.ships.len(),
        x.pilots.len(),
        x.upgrades.len()
    ));
    let nl = |v: &[d::Pilot]| -> Vec<d::Pilot> {
        v.iter()
            .filter(|p| !legacy_only(&p.rulesets))
            .cloned()
            .collect()
    };
    let nlu = |v: &[d::Upgrade]| -> Vec<d::Upgrade> {
        v.iter()
            .filter(|u| !legacy_only(&u.rulesets))
            .cloned()
            .collect()
    };
    r.line(format!(
        "piloci bez tekstu zdolności: przed nakładką {}, po {} (bez Legacy: przed {}, po {})",
        pilots_no_text(&base.pilots).len(),
        pilots_no_text(&eff.pilots).len(),
        pilots_no_text(&nl(&base.pilots)).len(),
        pilots_no_text(&nl(&eff.pilots)).len()
    ));
    r.line(format!(
        "ulepszenia bez tekstu: przed nakładką {}, po {} (bez Legacy: przed {}, po {})",
        upgrades_no_text(&base.upgrades).len(),
        upgrades_no_text(&eff.upgrades).len(),
        upgrades_no_text(&nlu(&base.upgrades)).len(),
        upgrades_no_text(&nlu(&eff.upgrades)).len()
    ));
    r.line(format!("błędy parsowania: {}", issues.errors.len()));
    r.line(format!("ostrzeżenia: {}", issues.warnings.len()));
    for rs in &rulesets.rulesets {
        let n = eff
            .pilots
            .iter()
            .filter(|p| p.rulesets.contains(&rs.id))
            .count();
        let u = eff
            .upgrades
            .iter()
            .filter(|p| p.rulesets.contains(&rs.id))
            .count();
        r.line(format!("zestaw {}: piloci {n}, ulepszenia {u}", rs.id));
    }

    r.list("Błędy parsowania", &issues.errors);
    legacy_report(&mut r, &legacy, removed.is_some());
    amg_report(&mut r, &amg_ex, !a.amg);
    scope_report(
        &mut r,
        &epic_ex,
        &nonxwa_ex,
        &nonxwa_kept,
        &yasb_ex,
        (a.epic, a.non_xwa),
    );
    r.list("Nadpisania: teksty z obrazów kart", &text_fixes);
    r.list("Nadpisania: klucze modu", &mod_remaps);
    r.list(
        "Zdolności: karty ze zdolnościami (abilities.json)",
        &ab.with_abilities,
    );
    r.list(
        "Zdolności: karty z manewrami zamiennymi (abilities.json)",
        &ab.with_options,
    );
    r.list("Zdolności: odrzucone wpisy (abilities.json)", &ab.warnings);
    r.list(
        "Broń specjalna: tekst niedopasowany do wzorca attack_terms (w grze wartości domyślne)",
        &attack_unmatched,
    );
    r.list(
        "Zdolności: ograniczenia manewrów zamiennych (options_note)",
        &ab.limits,
    );
    r.list(
        "Zdolności: karty z docs/abilities-mod.md nieprzepisane",
        &ab.not_ported,
    );
    // Wyposażenie standardowe wskazujące kartę spoza paczki (kontrola spójności wyłączeń).
    let sl_missing: Vec<String> = eff
        .pilots
        .iter()
        .flat_map(|p| {
            p.standard_loadout
                .iter()
                .flatten()
                .filter(|k| eff.upgrade(k).is_none())
                .map(move |k| format!("{}: {k}", p.xws))
        })
        .collect();
    r.list(
        "Piloci z wyposażeniem standardowym spoza paczki",
        &sl_missing,
    );
    r.list(
        "Statki: inny klucz w modzie (mod -> xwing-data2)",
        &g.ship_aliases,
    );
    r.list("Statki tylko w modzie", &g.ships_mod_only);
    r.list("Statki tylko w xwing-data2", &g.ships_xwd2_only);
    r.list(
        "Statki bez modelu (brak mesh i stanów w modzie)",
        &g.ships_no_model,
    );
    r.list(
        "Statki z modelem, którego nie ma w ref",
        &g.ships_model_missing_locally,
    );
    r.list(
        "Tarcze: xwing-data2 różni się od move_set modu (obowiązuje xwing-data2)",
        &g.dial_diffs,
    );
    r.list(
        "Piloci tylko w xwing-data2 (mod ich nie wystawi)",
        &g.pilots_xwd2_only,
    );
    r.list(
        "Piloci tylko w modzie (teksty i braki: sekcje YASB)",
        &g.pilots_mod_only,
    );
    r.list(
        "Piloci nadpisani przez bazę XWA/Legacy",
        &g.pilots_overridden,
    );
    r.list("Piloci: niezgodność xwing-data2 i modu", &g.pilot_mismatch);
    r.list(
        "Piloci z nieznanym statkiem (pominięci)",
        &g.pilots_unknown_ship,
    );
    r.list("Piloci modu bez tekstury", &g.pilots_no_texture);
    r.list(
        "Piloci z własną tarczą (move_set w bazie pilotów)",
        &g.pilots_own_dial,
    );
    r.list("Ulepszenia tylko w xwing-data2", &g.upgrades_xwd2_only);
    r.list(
        "Ulepszenia tylko w modzie (teksty i braki: sekcje YASB)",
        &g.upgrades_mod_only,
    );
    r.list(
        "Ulepszenia nadpisane przez bazę XWA/Legacy",
        &g.upgrades_overridden,
    );
    for (_, s) in &set_defs {
        let id = &s.set.id;
        let eset = eff.points.get(id).unwrap_or(&s.set);
        let no_points: Vec<String> = eff
            .pilots
            .iter()
            .filter(|p| p.rulesets.contains(id) && !eset.pilots.contains_key(&p.xws))
            .map(|p| p.xws.clone())
            .collect();
        r.list(&format!("{id}: piloci zestawu bez punktów"), &no_points);
        let orphan: Vec<String> = s
            .set
            .pilots
            .keys()
            .filter(|k| !pilot_set.contains(k.as_str()) && eff.pilot(k).is_none())
            .map(|k| {
                let ship = s
                    .pilot_info
                    .get(k)
                    .map(|i| i.ship_name.as_str())
                    .unwrap_or("");
                format!("{k} ({ship})")
            })
            .collect();
        r.list(&format!("{id}: punkty pilotów bez danych pilota"), &orphan);
        let up_no_points: Vec<String> = eff
            .upgrades
            .iter()
            .filter(|u| u.rulesets.contains(id) && !eset.upgrades.contains_key(&u.xws))
            .map(|u| u.xws.clone())
            .collect();
        r.list(
            &format!("{id}: ulepszenia zestawu bez punktów"),
            &up_no_points,
        );
        let up_orphan: Vec<String> = s
            .set
            .upgrades
            .keys()
            .filter(|k| !upgrade_set.contains(k.as_str()) && eff.upgrade(k).is_none())
            .cloned()
            .collect();
        r.list(
            &format!("{id}: punkty ulepszeń bez danych ulepszenia"),
            &up_orphan,
        );
        r.list(
            &format!("{id}: wpisy pominięte (koszt nie jest liczbą)"),
            &s.skipped,
        );
        r.list(
            &format!("{id}: koszty zmienne (mod ich nie liczy, paczka je zachowuje)"),
            &s.variable,
        );
    }
    if let (Some(y), Some(ap)) = (&ys, &ap) {
        yasb_report(&mut r, y, ap, &base);
    }
    r.list("Ostrzeżenia", &issues.warnings);

    let report = r.into_string();
    std::fs::create_dir_all(&a.out).map_err(|e| e.to_string())?;
    let report_path = a.out.join("build-report.txt");
    std::fs::write(&report_path, &report).map_err(|e| format!("{}: {e}", report_path.display()))?;

    println!(
        "build-data: warstwa bazowa: statki {}, piloci {}, ulepszenia {}; dane efektywne: statki {}, piloci {}, ulepszenia {}; błędy parsowania {}, ostrzeżenia {}",
        base.ships.len(),
        base.pilots.len(),
        base.upgrades.len(),
        eff.ships.len(),
        eff.pilots.len(),
        eff.upgrades.len(),
        issues.errors.len(),
        issues.warnings.len()
    );
    println!(
        "build-data: attack terms: {attack_cards} cards, {} unmatched",
        attack_unmatched.len()
    );
    for u in &attack_unmatched {
        println!("  {u}");
    }
    println!("build-data: data_hash (baza) {data_hash}");
    if let (Some(y), Some(e)) = (&ys, &checked.effective_hash) {
        println!("build-data: YASB {} -> skrót efektywny {e}", y.sha);
    }
    println!("build-data: raport {}", report_path.display());
    if !issues.errors.is_empty() {
        return Err(format!(
            "{} błędów parsowania (lista w raporcie)",
            issues.errors.len()
        ));
    }
    Ok(())
}

fn legacy_report(r: &mut Report, legacy: &yasbsrc::Exclude, removed: bool) {
    let what = if removed {
        "wyłączone z paczki"
    } else {
        "w paczce (--legacy), bez aliasów YASB"
    };
    r.header(&format!("Legacy: karty wyłącznie Legacy, {what}"));
    r.line(format!(
        "zestaw X2PO: {}; piloci {}, ulepszenia {}, statki {}",
        if removed { "wyłączony" } else { "w paczce" },
        legacy.pilots.len(),
        legacy.upgrades.len(),
        legacy.ships.len()
    ));
    r.line("definicja: pilot/ulepszenie tylko w LegacyPilotDb/LegacyUpgradeDb modu (poza PilotDb/UpgradeDb i bazami XWA);");
    r.line("statek bez pilota spoza Legacy, z pilotem Legacy albo tylko z LegacyShipDb");
    let v = |s: &BTreeSet<String>| s.iter().cloned().collect::<Vec<_>>();
    r.list("Legacy: piloci", &v(&legacy.pilots));
    r.list("Legacy: ulepszenia", &v(&legacy.upgrades));
    r.list("Legacy: statki", &v(&legacy.ships));
}

fn amg_report(r: &mut Report, amg: &yasbsrc::Exclude, removed: bool) {
    r.header(&format!(
        "AMG: karty wyłącznie AMG, {}",
        if removed {
            "wyłączone z paczki"
        } else {
            "w paczce (--amg)"
        }
    ));
    r.line(format!(
        "zestaw AMG: {}; piloci {}, ulepszenia {}, statki {}",
        if removed { "wyłączony" } else { "w paczce" },
        amg.pilots.len(),
        amg.upgrades.len(),
        amg.ships.len()
    ));
    r.line("definicja: pilot/ulepszenie z punktami w zestawie AMG, bez punktów w XWA, bez wpisu w XwaPilotDb/XwaUpgradeDb modu");
    r.line("i bez odpowiednika w YASB (klucz lub cel aliasu); statek, któremu zostałyby same takie piloty");
    let v = |s: &BTreeSet<String>| s.iter().cloned().collect::<Vec<_>>();
    r.list("AMG: piloci", &v(&amg.pilots));
    r.list("AMG: ulepszenia", &v(&amg.upgrades));
    r.list("AMG: statki", &v(&amg.ships));
}

fn scope_report(
    r: &mut Report,
    epic: &scope::Found,
    non_xwa: &scope::Found,
    kept: &[String],
    yasb_ex: &d::YasbExcluded,
    (epic_on, non_xwa_on): (bool, bool),
) {
    let fmt = |m: &BTreeMap<String, String>| -> Vec<String> {
        m.iter().map(|(k, v)| format!("{k} ({v})")).collect()
    };
    r.header(&format!(
        "Epic: karty formatu Epic, {}",
        if epic_on {
            "w paczce (--epic)"
        } else {
            "wyłączone z paczki"
        }
    ));
    r.line(format!(
        "piloci {}, ulepszenia {}, statki {}",
        epic.pilots.len(),
        epic.upgrades.len(),
        epic.ships.len()
    ));
    r.line("definicja: legal zestawu XWA (xwing-points) tylko epic; bez niego formats xwing-data2 tylko epic; bez obu:");
    r.line("klucz -epicsl, statek huge (pilot), ograniczenie do huge, nazwa YASB \"(Epic)\", wyposażenie standardowe YASB tylko pilotów Epic;");
    r.line("statek, którego wszyscy piloci są kartami Epic");
    r.list("Epic: piloci", &fmt(&epic.pilots));
    r.list("Epic: ulepszenia", &fmt(&epic.upgrades));
    r.list("Epic: statki", &fmt(&epic.ships));
    let both = non_xwa
        .pilots
        .keys()
        .filter(|k| epic.pilots.contains_key(*k))
        .count()
        + non_xwa
            .upgrades
            .keys()
            .filter(|k| epic.upgrades.contains_key(*k))
            .count();
    r.header(&format!(
        "Spoza XWA: karty bez punktów XWA, {}",
        if non_xwa_on {
            "w paczce (--non-xwa)"
        } else {
            "wyłączone z paczki"
        }
    ));
    r.line(format!(
        "piloci {}, ulepszenia {}, statki {} (w tym kart także Epic: {both})",
        non_xwa.pilots.len(),
        non_xwa.upgrades.len(),
        non_xwa.ships.len()
    ));
    r.line("definicja: brak wpisu w punktach XWA danych efektywnych i karta nieznana YASB; zostają karty, które YASB zna bez");
    r.line("kosztu (wyposażenie standardowe YASB), i ulepszenia tylko do wyposażenia standardowego (standard_loadout_only)");
    r.list("Spoza XWA: piloci", &fmt(&non_xwa.pilots));
    r.list("Spoza XWA: ulepszenia", &fmt(&non_xwa.upgrades));
    r.list("Spoza XWA: statki", &fmt(&non_xwa.ships));
    r.list("Spoza XWA: bez punktów XWA, ale zostają", kept);
    let mut keys: Vec<String> = Vec::new();
    for (kind, v) in [
        ("statek", &yasb_ex.ships),
        ("pilot", &yasb_ex.pilots),
        ("ulepszenie", &yasb_ex.upgrades),
    ] {
        keys.extend(v.iter().map(|k| format!("{kind} {k}")));
    }
    r.list(
        "Klucze YASB pomijane przez nakładkę (yasb_aliases.json: excluded)",
        &keys,
    );
}

/// Próbka kart do ręcznej kontroli tekstów z YASB.
const YASB_SAMPLES: &[(&str, &str)] = &[
    ("pilot", "aftabackbar-wartime"),
    ("pilot", "lukeskywalker"),
    ("upgrade", "ahsokatano-legendsandrelics"),
    ("upgrade", "automatedloaders-legendsandrelics"),
];

/// Piloci bez tekstu zdolności i bez tekstu fabularnego.
fn pilots_no_text(pilots: &[d::Pilot]) -> Vec<String> {
    pilots
        .iter()
        .filter(|p| p.ability.is_none() && p.text.is_none())
        .map(|p| p.xws.clone())
        .collect()
}

/// Ulepszenia bez tekstu na pierwszej stronie.
fn upgrades_no_text(upgrades: &[d::Upgrade]) -> Vec<String> {
    upgrades
        .iter()
        .filter(|u| {
            u.sides
                .first()
                .is_none_or(|s| s.ability.is_none() && s.text.is_none())
        })
        .map(|u| u.xws.clone())
        .collect()
}

/// Karty danych efektywnych, których YASB nie dotknął (bez `yasb` w `sources`).
fn only_base<'a>(keys: impl Iterator<Item = (&'a str, &'a [String])>) -> Vec<String> {
    keys.filter(|(_, s)| !s.iter().any(|x| x == "yasb"))
        .map(|(k, _)| k.to_string())
        .collect()
}

fn yasb_report(r: &mut Report, ys: &yasbsrc::Loaded, ap: &yasbsrc::Applied, base: &d::PackData) {
    let y = &ys.cards;
    let o = &ap.report;
    let eff = &ap.effective;
    // Nowe ulepszenia z opisem: nazwa YASB, slot i karty bazy o tej samej nazwie (wtedy to
    // osobny wariant wydania, np. "(AaD)", a nie brak aliasu: karta bazowa ma już swoją parę).
    let mut n_same = 0;
    let new_upgrades: Vec<String> = o
        .added_upgrades
        .iter()
        .map(|k| {
            let Some(u) = y.upgrades.iter().find(|u| u.xws == *k) else {
                return k.clone();
            };
            let name = icewing_data::yasb::canonicalize(u.name.split('(').next().unwrap_or(""));
            let same: Vec<&str> = base
                .upgrades
                .iter()
                .filter(|b| {
                    icewing_data::yasb::canonicalize(b.name.split('(').next().unwrap_or("")) == name
                })
                .map(|b| b.xws.as_str())
                .collect();
            if !same.is_empty() {
                n_same += 1;
            }
            format!(
                "{k}: \"{}\" (id {}, {}){}",
                u.name,
                u.id,
                u.slot,
                if same.is_empty() {
                    String::new()
                } else {
                    format!("; ta sama nazwa w bazie: {}", same.join(", "))
                }
            )
        })
        .collect();
    // Klucze powtórzone w YASB: nakładka bierze jeden rekord, reszta jest odrzucana.
    let mut by_key: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for u in &y.upgrades {
        by_key
            .entry(u.xws.as_str())
            .or_default()
            .push(format!("\"{}\" (id {})", u.name, u.id));
    }
    let dup_keys: Vec<String> = by_key
        .into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(k, v)| format!("{k}: {}", v.join(", ")))
        .collect();
    r.header("YASB: podsumowanie");
    r.line(format!(
        "źródło: {} commit {} z {} (skrót treści {}); migawka w yasb\\{}\\",
        ys.url,
        ys.sha,
        ys.date.as_deref().unwrap_or("data nieznana"),
        ys.content_hash,
        ys.sha
    ));
    r.line(format!(
        "wczytano: statki {}, piloci {}, ulepszenia {}, stany {} (pominięte skip: {}), teksty pilotów {}, ulepszeń {}, zdolności statków {}, błędy {}",
        y.ships.len(),
        y.pilots.len(),
        y.upgrades.len(),
        y.conditions.len(),
        y.skipped,
        y.pilot_text.len(),
        y.upgrade_text.len(),
        y.chassis_text.len(),
        y.errors.len()
    ));
    r.line(format!(
        "scalone z bazą: statki {}, piloci {}, ulepszenia {}, stany {}",
        o.merged.ships, o.merged.pilots, o.merged.upgrades, o.merged.conditions
    ));
    r.line(format!(
        "nowe (tylko YASB): statki {}, piloci {}, ulepszenia {}, stany {}",
        o.added_ships.len(),
        o.added_pilots.len(),
        o.added_upgrades.len(),
        o.added_conditions.len()
    ));
    r.line(format!(
        "nowe ulepszenia: {}; {n_same} z nazwą obecną w bazie (osobne warianty wydań, karta bazowa ma już parę), {} z nazwą, której baza nie ma",
        o.added_upgrades.len(),
        o.added_upgrades.len() - n_same
    ));
    r.line(format!(
        "zmienione: statki {}, piloci {}, ulepszenia {}, stany {}",
        o.changed_ships.len(),
        o.changed_pilots.len(),
        o.changed_upgrades.len(),
        o.changed_conditions.len()
    ));
    let al = &ap.aliases.aliases;
    r.line(format!(
        "aliasy: statki {}, piloci {}, ulepszenia {} (w tym {} z dodatkowego dopasowania build-data: wydanie albo nazwa+slot), stany {}; niejednoznaczne {}",
        al.ships.len(),
        al.pilots.len(),
        al.upgrades.len(),
        ap.extra_upgrades.len(),
        al.conditions.len(),
        ap.aliases.ambiguous.len()
    ));
    r.line(format!(
        "punkty XWA: z YASB {} (baza {}, YASB {}): {}",
        o.xwa.used_yasb,
        o.xwa.base.as_deref().unwrap_or("-"),
        o.xwa.yasb.as_deref().unwrap_or("-"),
        o.xwa.reason
    ));
    r.line(format!(
        "tarcze: zgodne z bazą {}, różne {}; różnice statystyk statków {}",
        o.dials_same,
        o.dial_diffs.len(),
        o.stat_diffs.len()
    ));
    r.line(format!(
        "kontrola wersji (overlay::sanity, bez poprzedniej wersji): {}",
        match icewing_data::overlay::sanity(o, None) {
            Ok(()) => "OK".to_string(),
            Err(e) => format!("NIE: {e}"),
        }
    ));
    r.line(format!(
        "piloci bez tekstu: przed nakładką {}, po {}; ulepszenia: przed {}, po {}",
        pilots_no_text(&base.pilots).len(),
        pilots_no_text(&eff.pilots).len(),
        upgrades_no_text(&base.upgrades).len(),
        upgrades_no_text(&eff.upgrades).len()
    ));
    r.line("próbka (tekst w danych efektywnych):");
    for (kind, xws) in YASB_SAMPLES {
        let t = match *kind {
            "pilot" => eff.pilot(xws).map(|p| {
                format!(
                    "ability: {} | text: {}",
                    p.ability.as_deref().unwrap_or("-"),
                    p.text.as_deref().unwrap_or("-")
                )
            }),
            _ => eff
                .upgrade(xws)
                .and_then(|u| u.sides.first())
                .map(|s| format!("ability: {}", s.ability.as_deref().unwrap_or("-"))),
        };
        r.line(format!(
            "  {kind} {xws}: {}",
            t.unwrap_or_else(|| "(brak karty)".into())
        ));
    }
    r.list(
        "YASB: aliasy (klucz YASB -> klucz bazowy)",
        &ap.aliases.mappings,
    );
    r.list(
        "YASB: dopasowania niejednoznaczne (bez aliasu)",
        &ap.aliases.ambiguous,
    );
    r.list("YASB: nowe statki", &o.added_ships);
    r.list("YASB: nowi piloci (bez modelu i obrazu)", &o.added_pilots);
    r.list("YASB: nowe ulepszenia (bez obrazu)", &new_upgrades);
    r.list("YASB: nowe stany", &o.added_conditions);
    r.list(
        "YASB: powtórzone klucze ulepszeń (nierozstrzygnięte kolizje w 'rekordy odrzucone')",
        &dup_keys,
    );
    r.list(
        "YASB: piloci tylko w bazie (YASB ich nie ma)",
        &only_base(
            eff.pilots
                .iter()
                .map(|p| (p.xws.as_str(), p.sources.as_slice())),
        ),
    );
    r.list(
        "YASB: ulepszenia tylko w bazie (YASB ich nie ma)",
        &only_base(
            eff.upgrades
                .iter()
                .map(|u| (u.xws.as_str(), u.sources.as_slice())),
        ),
    );
    r.list(
        "YASB: statki tylko w bazie (YASB ich nie ma)",
        &only_base(
            eff.ships
                .iter()
                .map(|s| (s.xws.as_str(), s.sources.as_slice())),
        ),
    );
    r.list(
        "YASB: piloci bez tekstu po nakładce",
        &pilots_no_text(&eff.pilots),
    );
    r.list(
        "YASB: ulepszenia bez tekstu po nakładce",
        &upgrades_no_text(&eff.upgrades),
    );
    r.list(
        "YASB: tarcze różne od bazy (obowiązuje YASB)",
        &o.dial_diffs,
    );
    r.list(
        "YASB: statystyki statków różne od bazy (obowiązuje YASB)",
        &o.stat_diffs,
    );
    r.list("YASB: pola pominięte (zostają z bazy)", &o.skipped_fields);
    r.list("YASB: rekordy odrzucone", &o.rejected_records);
    r.list("YASB: ostrzeżenia nakładki", &o.warnings);
}

#[cfg(test)]
mod tests;

/// Ulepszenia z atakiem (pierwsza strona) i te, których tekst nie pasuje do wzorca
/// `icewing_data::squad::attack_terms` (`klucz: powód`), krok 12b.4.
fn attack_terms_report(data: &d::PackData) -> (usize, Vec<String>) {
    let mut n = 0;
    let mut unmatched = Vec::new();
    for u in &data.upgrades {
        let Some(side) = u.sides.first().filter(|s| s.attack.is_some()) else {
            continue;
        };
        n += 1;
        let text = side.ability.as_deref().unwrap_or("");
        if let Some(why) = d::squad::attack_terms_problem(text) {
            unmatched.push(format!("{}: {why}", u.xws));
        }
    }
    (n, unmatched)
}
