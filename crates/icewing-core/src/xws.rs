//! Import listy eskadry w formacie XWS (JSON, <https://github.com/elistevens/xws-spec>).
//!
//! Dwa kroki: [`parse`] czyta tekst listy do [`SquadList`] (same klucze, bez danych kart),
//! a [`resolve`] zamienia klucze na rozwiązane karty przez [`Catalog`] (dane w użyciu, poza
//! rdzeniem) i daje [`Squad`] do akcji `SpawnSquad`. Nieznane klucze trafiają do błędu z nazwą.
//!
//! Zgodność (sprawdzone 2026-11-29 w kodzie eksportu):
//! - YASB (`raithos/xwing`, `coffeescripts/system/xwing.coffee`, `toXWS`): `faction`, `name`,
//!   `description`, `points`, `version` (`50P-2.1.1`), `ruleset` (`XWA`), `vendor.yasb`,
//!   opcjonalnie `obstacles`; pilot: `id`, `name` (= `id`), `ship`, `points`, `upgrades`
//!   (klucz slotu `canonicalize(slot)`, wyjątki `force-power`, `tactical-relay`). Piloci ze
//!   stałym wyposażeniem nie mają `upgrades`.
//! - Launch Bay Next (`launchbaynext.app`, eksport w aplikacji): `name`, `description`,
//!   `faction`, `ruleset` (`xwa`), `points`, `version` (`2.5.0`), `obstacles`, `vendor.lbn`;
//!   pilot: `id`, `ship`, `points`, `upgrades` (zawsze obiekt, także pusty).
//!
//! Pola `points` z listy są tylko informacją: punkty liczy [`resolve`] z danych.

use core::fmt;

use serde_json::Value;

use crate::squad::{
    MAX_LABEL_LEN, MAX_SQUAD_SHIPS, MAX_UPGRADES, ShipCard, Squad, UpgradeCard, valid_key,
};

/// Największa lista w bajtach (prawdziwe listy mają kilka kB).
pub const MAX_LIST_BYTES: usize = 256 * 1024;

/// Lista eskadry z XWS: klucze kart bez rozwiązania.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquadList {
    pub name: String,
    pub description: String,
    pub faction: String,
    /// `points` z listy (niezaufane).
    pub points: Option<i64>,
    pub ruleset: Option<String>,
    pub version: Option<String>,
    /// Program, który zrobił listę (`vendor.<nazwa>.builder` albo sama nazwa klucza `vendor`).
    pub builder: Option<String>,
    pub obstacles: Vec<String>,
    pub pilots: Vec<ListPilot>,
}

/// Pilot z listy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListPilot {
    pub id: String,
    /// `ship` z listy (tylko do kontroli; statek wynika z pilota).
    pub ship: Option<String>,
    /// Pary (klucz slotu z listy, klucz ulepszenia), posortowane po kluczu slotu (kolejności
    /// pól obiektu JSON nie zachowujemy), w slocie w kolejności z listy.
    pub upgrades: Vec<(String, String)>,
    pub points: Option<i64>,
}

/// Karta z listy, której nie ma w danych.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnknownCard {
    Pilot(String),
    Upgrade { xws: String, slot: String },
}

impl fmt::Display for UnknownCard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnknownCard::Pilot(x) => write!(f, "unknown pilot '{x}'"),
            UnknownCard::Upgrade { xws, slot } => write!(f, "unknown upgrade '{xws}' ({slot})"),
        }
    }
}

/// Błąd importu listy (komunikaty po angielsku: pokazuje je okno importu).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XwsError {
    TooLarge(usize),
    /// Tekst nie jest poprawnym JSON-em.
    Json(String),
    /// Brak wymaganego pola.
    Missing(&'static str),
    /// Pole ma zły typ albo wartość.
    Invalid(String),
    TooManyPilots(usize),
    TooManyUpgrades {
        pilot: String,
        count: usize,
    },
    /// Klucze, których nie ma w danych kart (wszystkie naraz).
    Unknown(Vec<UnknownCard>),
    /// Dane kart dały kartę, której rdzeń nie przyjmie (np. ogromna baza).
    Card(String),
}

impl fmt::Display for XwsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            XwsError::TooLarge(n) => write!(f, "list too large ({n} bytes)"),
            XwsError::Json(e) => write!(f, "not valid XWS JSON: {e}"),
            XwsError::Missing(k) => write!(f, "missing field '{k}'"),
            XwsError::Invalid(e) => write!(f, "invalid list: {e}"),
            XwsError::TooManyPilots(n) => {
                write!(f, "{n} ships in the list (at most {MAX_SQUAD_SHIPS})")
            }
            XwsError::TooManyUpgrades { pilot, count } => {
                write!(f, "{pilot}: {count} upgrades (at most {MAX_UPGRADES})")
            }
            XwsError::Unknown(list) => {
                let parts: Vec<String> = list.iter().map(ToString::to_string).collect();
                write!(f, "{}", parts.join(", "))
            }
            XwsError::Card(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for XwsError {}

/// Klucz z listy: małe litery, bez białych znaków; musi być `[a-z0-9-]{1,64}`.
fn key(v: &Value, what: &str) -> Result<String, XwsError> {
    let s = v
        .as_str()
        .ok_or_else(|| XwsError::Invalid(format!("{what} is not a string")))?;
    let k = s.trim().to_ascii_lowercase();
    if valid_key(&k) {
        Ok(k)
    } else {
        Err(XwsError::Invalid(format!(
            "{what} '{}' is not an XWS key",
            clip(s)
        )))
    }
}

/// Tekst z listy (nazwa, opis): bez znaków sterujących, przycięty do limitu.
fn label(v: Option<&Value>, max: usize) -> String {
    let s: String = v
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut s = s.trim().to_string();
    if s.len() > max {
        let mut cut = max;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
    }
    s
}

fn clip(s: &str) -> String {
    s.chars().take(40).collect()
}

fn int(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Czyta listę XWS. Nieznane pola są pomijane (`vendor`, `multisection_id` ...).
pub fn parse(text: &str) -> Result<SquadList, XwsError> {
    if text.len() > MAX_LIST_BYTES {
        return Err(XwsError::TooLarge(text.len()));
    }
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| XwsError::Json(e.to_string()))?;
    let obj = root
        .as_object()
        .ok_or_else(|| XwsError::Invalid("the list is not a JSON object".into()))?;
    let faction = key(
        obj.get("faction").ok_or(XwsError::Missing("faction"))?,
        "faction",
    )?;
    let pilots_v = obj
        .get("pilots")
        .ok_or(XwsError::Missing("pilots"))?
        .as_array()
        .ok_or_else(|| XwsError::Invalid("pilots is not a list".into()))?;
    if pilots_v.is_empty() {
        return Err(XwsError::Invalid("the list has no pilots".into()));
    }
    if pilots_v.len() > MAX_SQUAD_SHIPS {
        return Err(XwsError::TooManyPilots(pilots_v.len()));
    }
    let mut pilots = Vec::with_capacity(pilots_v.len());
    for (i, p) in pilots_v.iter().enumerate() {
        let p = p
            .as_object()
            .ok_or_else(|| XwsError::Invalid(format!("pilot {} is not an object", i + 1)))?;
        // XWS 2.0 ma `id`; starsze listy (i YASB dla zgodności) mają też `name`.
        let id_v = p
            .get("id")
            .filter(|v| !v.is_null())
            .or_else(|| p.get("name"))
            .ok_or(XwsError::Missing("pilots[].id"))?;
        let id = key(id_v, "pilot id")?;
        let ship = match p.get("ship") {
            Some(Value::String(s)) if !s.trim().is_empty() => {
                Some(key(&Value::from(s.as_str()), "ship")?)
            }
            _ => None,
        };
        let mut upgrades = Vec::new();
        match p.get("upgrades") {
            None | Some(Value::Null) => {}
            Some(Value::Object(slots)) => {
                for (slot, cards) in slots {
                    let slot_key = slot.trim().to_ascii_lowercase();
                    let cards = match cards {
                        Value::Array(a) => a.as_slice(),
                        Value::Null => &[],
                        _ => {
                            return Err(XwsError::Invalid(format!(
                                "{id}: upgrades in slot '{}' are not a list",
                                clip(slot)
                            )));
                        }
                    };
                    for c in cards {
                        // `null` w liście slotu zdarza się w starych eksportach: pomijamy.
                        if c.is_null() {
                            continue;
                        }
                        upgrades.push((slot_key.clone(), key(c, "upgrade")?));
                    }
                }
            }
            Some(_) => {
                return Err(XwsError::Invalid(format!(
                    "{id}: upgrades is not an object"
                )));
            }
        }
        if upgrades.len() > MAX_UPGRADES {
            return Err(XwsError::TooManyUpgrades {
                pilot: id,
                count: upgrades.len(),
            });
        }
        pilots.push(ListPilot {
            id,
            ship,
            upgrades,
            points: int(p.get("points")),
        });
    }
    let obstacles = match obj.get("obstacles") {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| valid_key(s))
            .take(8)
            // Starszy zapis XWS. Ten sam żeton nie może zająć dwóch miejsc.
            .map(|x| match x.as_str() {
                "vt49debris0" | "vt49debris1" | "vt49debris2" => {
                    x.replacen("vt49", "vt49decimator", 1)
                }
                _ => x,
            })
            .collect(),
        _ => Vec::new(),
    };
    let builder = obj
        .get("vendor")
        .and_then(Value::as_object)
        .and_then(|v| v.iter().next())
        .map(|(name, inner)| {
            let b = inner.get("builder").and_then(Value::as_str).unwrap_or(name);
            label(Some(&Value::from(b)), MAX_LABEL_LEN)
        });
    Ok(SquadList {
        name: label(obj.get("name"), MAX_LABEL_LEN),
        description: label(obj.get("description"), 1000),
        faction,
        points: int(obj.get("points")),
        ruleset: obj
            .get("ruleset")
            .and_then(Value::as_str)
            .map(|s| label(Some(&Value::from(s)), 32)),
        version: obj
            .get("version")
            .and_then(Value::as_str)
            .map(|s| label(Some(&Value::from(s)), 32)),
        builder,
        obstacles,
        pilots,
    })
}

/// Dane kart w użyciu widziane przez import (implementacja poza rdzeniem, nad paczką).
pub trait Catalog {
    /// Pilot po kluczu z listy (klucz bazowy albo alias YASB): karta z kluczami bazowymi,
    /// liczbami startowymi, tarczą statku i punktami. Pilot ze stałym wyposażeniem ma je już
    /// w `upgrades` (z kosztem 0).
    fn pilot(&self, xws: &str) -> Result<Option<ShipCard>, String>;
    /// Ulepszenie po kluczu i slocie z listy, dla danego statku (koszt bywa zależny od statku).
    fn upgrade(&self, xws: &str, slot: &str, ship: &ShipCard) -> Option<UpgradeCard>;
    /// Zmiany liczb statku od ulepszenia `xws` (już rozwiązanego), np. +1 tarcza.
    fn upgrade_stats(&self, _xws: &str, _ship: &mut ShipCard) {}
    /// Klucz bazowy statku po kluczu z listy (do kontroli pola `ship`).
    fn ship(&self, xws: &str) -> Option<String>;
    /// Zestaw punktów i jego wersja, np. `XWA 50P211`.
    fn points_set(&self) -> String;
}

/// Wynik [`resolve`]: eskadra i uwagi (lista nie jest odrzucana za łamanie zasad).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub squad: Squad,
    pub warnings: Vec<String>,
}

/// Rozwiązuje klucze listy przez `catalog`. Wszystkie nieznane karty idą w jednym błędzie.
pub fn resolve(list: &SquadList, catalog: &dyn Catalog) -> Result<Resolved, XwsError> {
    let mut unknown = Vec::new();
    let mut warnings = Vec::new();
    let mut ships = Vec::new();
    for lp in &list.pilots {
        let Some(mut card) = catalog.pilot(&lp.id).map_err(XwsError::Card)? else {
            unknown.push(UnknownCard::Pilot(lp.id.clone()));
            continue;
        };
        if let Some(s) = &lp.ship {
            match catalog.ship(s) {
                Some(base) if base == card.ship.xws => {}
                Some(_) | None => warnings.push(format!(
                    "{}: the list says ship '{s}', the card data says '{}'",
                    card.pilot.name, card.ship.xws
                )),
            }
        }
        let standard = !card.upgrades.is_empty();
        for (slot, x) in &lp.upgrades {
            match catalog.upgrade(x, slot, &card) {
                Some(u) => {
                    let in_loadout = card.upgrades.iter().any(|s| s.card.xws == u.card.xws);
                    if standard && in_loadout {
                        continue;
                    }
                    if standard {
                        warnings.push(format!(
                            "{}: {} is not part of the standard loadout; added",
                            card.pilot.name, u.card.name
                        ));
                    }
                    catalog.upgrade_stats(&u.card.xws, &mut card);
                    card.upgrades.push(u);
                }
                None => unknown.push(UnknownCard::Upgrade {
                    xws: x.clone(),
                    slot: slot.clone(),
                }),
            }
        }
        let hired = card.faction == "scumandvillainy"
            && matches!(
                list.faction.as_str(),
                "galacticrepublic" | "rebelalliance" | "resistance"
            )
            && card
                .upgrades
                .iter()
                .any(|u| u.card.xws == "initforthemoney");
        if card.faction != list.faction && !hired {
            warnings.push(format!(
                "{}: pilot of faction '{}' in a '{}' list",
                card.pilot.name, card.faction, list.faction
            ));
        }
        if card.upgrades.len() > MAX_UPGRADES {
            return Err(XwsError::TooManyUpgrades {
                pilot: lp.id.clone(),
                count: card.upgrades.len(),
            });
        }
        if card.points == 0 {
            warnings.push(format!(
                "{}: no points in {}",
                card.pilot.name,
                catalog.points_set()
            ));
        }
        let used = card.upgrade_points();
        if card.loadout > 0 && used > u32::from(card.loadout) {
            warnings.push(format!(
                "{}: upgrades {used} over loadout {}",
                card.pilot.name, card.loadout
            ));
        }
        ships.push(card);
    }
    if !unknown.is_empty() {
        return Err(XwsError::Unknown(unknown));
    }
    let total: u32 = ships.iter().map(|s| u32::from(s.points)).sum();
    if let Some(p) = list.points
        && p != i64::from(total)
    {
        warnings.push(format!(
            "the list says {p} points, the card data gives {total}"
        ));
    }
    let squad = Squad {
        extras: Vec::new(),
        name: list.name.clone(),
        faction: list.faction.clone(),
        points_set: catalog.points_set(),
        points: u16::try_from(total).unwrap_or(u16::MAX),
        ships,
    };
    squad.check().map_err(|e| XwsError::Card(e.0))?;
    Ok(Resolved { squad, warnings })
}
