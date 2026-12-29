//! Dane kart YASB 2.5 (`raithos/xwing`, MIT): parser plików CoffeeScript i typy kart.
//!
//! Wejście to tekst `coffeescripts/content/cards-common.coffee` (statki, piloci, ulepszenia)
//! i `cards-en.coffee` (nazwy i teksty po angielsku). Moduł nie robi IO i niczego nie wykonuje:
//! literały są czytane parserem `coffee`, funkcje (`modifier_func`) są pomijane.
//! Klucze `xws` liczone są jak w YASB (`setupCommonCardData` w `cards-common.coffee`).

pub mod coffee;
pub mod links;
pub mod matching;
pub mod text;

use crate::schema::{Action, BaseSize, Difficulty, Restriction, Stat};
use coffee::Value;
use std::collections::BTreeMap;

/// `String::canonicalize` z YASB: małe litery, tylko `a-z0-9`.
pub fn canonicalize(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

/// Statek YASB (klucz: nazwa, np. "BTA-NR2-W Y-wing").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ship {
    pub name: String,
    /// Frakcje jako xws (`canonicalize`), np. `rebelalliance`.
    pub factions: Vec<String>,
    /// Ataki: (nazwa łuku jak w xwing-data2, wartość).
    pub attacks: Vec<(String, i32)>,
    pub agility: Option<i32>,
    pub hull: Option<i32>,
    pub shields: Option<i32>,
    pub energy: Option<i32>,
    /// Akcje w zapisie YASB (`"Focus"`, `"R-Barrel Roll"`, `"R-> Lock"`).
    pub actions: Vec<String>,
    /// `small`, `medium`, `large`, `huge` (brak = small).
    pub base: Option<String>,
    pub keywords: Vec<String>,
    /// Nazwa zdolności statku (klucz `chassis_translations`).
    pub chassis: Option<String>,
    /// Tarcza YASB: wiersz = prędkość, kolumna = kierunek, 0 brak / 1 niebieski / 2 biały / 3 czerwony.
    pub maneuvers: Vec<Vec<i32>>,
}

/// Zmiany statku na karcie pilota (`ship_override`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShipOverride {
    pub actions: Option<Vec<String>>,
    pub attacks: Vec<(String, i32)>,
    pub agility: Option<i32>,
    pub hull: Option<i32>,
    pub shields: Option<i32>,
}

/// Pilot YASB.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pilot {
    pub id: i64,
    /// Pełna nazwa YASB z nawiasem (klucz tekstów w `cards-en.coffee`).
    pub name: String,
    pub xws: String,
    /// Surowe `xwsaddon` (np. `wartime`), gdy było.
    pub xws_addon: Option<String>,
    /// `xws` podane jawnie w YASB (nie wyliczone).
    pub explicit_xws: bool,
    /// `canonicalize` części nazwy przed `(`.
    pub canonical: String,
    pub faction: String,
    /// Nazwa statku YASB.
    pub ship: String,
    pub skill: Option<i32>,
    /// Punkty XWA (YASB 2.5).
    pub points: Option<i32>,
    pub loadout: Option<i32>,
    pub slots: Vec<String>,
    pub keywords: Vec<String>,
    pub unique: bool,
    pub max_per_squad: Option<i32>,
    pub charge: Option<i32>,
    pub recurring: Option<i32>,
    pub force: Option<i32>,
    pub force_recurring: Option<i32>,
    pub engagement: Option<i32>,
    pub chassis: Option<String>,
    /// Ustalone wyposażenie (nazwy ulepszeń YASB).
    pub upgrades: Vec<String>,
    pub ship_override: Option<ShipOverride>,
}

/// Ulepszenie YASB.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Upgrade {
    pub id: i64,
    pub name: String,
    pub xws: String,
    pub xws_addon: Option<String>,
    pub explicit_xws: bool,
    pub canonical: String,
    pub slot: String,
    pub factions: Vec<String>,
    pub ships: Vec<String>,
    pub restrictions: Vec<Restriction>,
    pub additional_slots: Vec<String>,
    pub points: Option<i32>,
    /// Koszt zależny od cechy (`variablepoints`, np. "Faction", "Agility").
    pub variable_points: Option<String>,
    pub unique: bool,
    pub max_per_squad: Option<i32>,
    pub charge: Option<i32>,
    pub recurring: Option<i32>,
    pub force: Option<i32>,
    pub force_recurring: Option<i32>,
    pub keywords: Vec<String>,
    pub attack: Option<i32>,
    pub attack_arc: Option<String>,
    pub ordnance: bool,
    pub range: Option<String>,
    pub standard_loadout_only: bool,
}

/// Stan YASB (`conditionsById`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Condition {
    pub id: i64,
    pub name: String,
    /// `canonicalize(name)` (YASB nie dokłada sufiksów stanom).
    pub xws: String,
    pub unique: bool,
}

/// Tłumaczenie karty z `cards-en.coffee` (tekst surowy, ze znacznikami YASB).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardText {
    pub display_name: Option<String>,
    pub text: Option<String>,
}

/// Wynik wczytania danych YASB. `errors` to problemy formatu (wpis pominięty lub niepełny).
#[derive(Clone, Debug, Default)]
pub struct Cards {
    pub ships: BTreeMap<String, Ship>,
    pub pilots: Vec<Pilot>,
    pub upgrades: Vec<Upgrade>,
    pub pilot_text: BTreeMap<String, CardText>,
    pub upgrade_text: BTreeMap<String, CardText>,
    pub chassis_text: BTreeMap<String, CardText>,
    /// Stany (`conditionsById`); klucz tekstu to `name`.
    pub conditions: Vec<Condition>,
    pub condition_text: BTreeMap<String, CardText>,
    /// Wersja punktów XWA z `cards-en.coffee` (`XWA Version: 50P-2.1.1`).
    pub xwa_version: Option<String>,
    /// Brak sekcji (starszy plik) nie zeruje zapisanych w bazie limitów.
    pub restricted_pilots: Option<BTreeMap<String, i32>>,
    pub restricted_upgrades: Option<BTreeMap<String, i32>>,
    /// Wpisy z `skip: true` (YASB ich nie wystawia).
    pub skipped: usize,
    pub errors: Vec<String>,
}

impl Cards {
    pub fn pilot_text(&self, p: &Pilot) -> Option<&CardText> {
        self.pilot_text.get(&p.name)
    }

    pub fn upgrade_text(&self, u: &Upgrade) -> Option<&CardText> {
        self.upgrade_text.get(&u.name)
    }
}

pub const COMMON_FILE: &str = "cards-common.coffee";
pub const EN_FILE: &str = "cards-en.coffee";
/// Limit rozmiaru jednego pliku wejściowego (dane z sieci są niezaufane).
pub const MAX_INPUT: usize = 4 * 1024 * 1024;
/// Limit rekordów w jednej sekcji (statki, piloci, ulepszenia, stany, tłumaczenia).
pub const MAX_RECORDS: usize = 5000;
/// Limit długości jednego pola tekstowego karty (dłuższe jest pomijane z błędem).
pub const MAX_TEXT: usize = 16 * 1024;

fn check_count(what: &str, n: usize) -> Result<(), String> {
    if n > MAX_RECORDS {
        return Err(format!("{what}: {n} rekordów, limit {MAX_RECORDS}"));
    }
    Ok(())
}

/// `XWA Version: <wersja>` z tekstu `cards-en.coffee` (np. `50P-2.1.1`).
pub fn xwa_version(en: &str) -> Option<String> {
    let i = en.find("XWA Version:")?;
    let rest = en[i + "XWA Version:".len()..].trim_start();
    let v: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
        .collect();
    (!v.is_empty()).then_some(v)
}

fn int(v: Option<&Value>) -> Option<i32> {
    v.and_then(Value::as_i64)
        .and_then(|i| i32::try_from(i).ok())
}

fn string(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::to_string)
}

/// Pola ataku YASB -> łuk w nazewnictwie xwing-data2.
const ATTACK_FIELDS: &[(&str, &str)] = &[
    ("attack", "Front Arc"),
    ("attackf", "Full Front Arc"),
    ("attackbull", "Bullseye Arc"),
    ("attackb", "Rear Arc"),
    ("attackt", "Single Turret Arc"),
    ("attackdt", "Double Turret Arc"),
    ("attackl", "Left Arc"),
    ("attackr", "Right Arc"),
];

fn attacks(v: &Value) -> Vec<(String, i32)> {
    ATTACK_FIELDS
        .iter()
        .filter_map(|(k, arc)| int(v.get(k)).map(|a| (arc.to_string(), a)))
        .collect()
}

/// xws wg YASB: jawne `xws`, albo `canonical-xwsaddon`, albo `canonical(-statek|-slot)`, gdy nazwa ma nawias.
pub fn compute_xws(name: &str, xws: Option<&str>, addon: Option<&str>, other: &str) -> String {
    let mut parts = name.splitn(2, '(');
    let canonical = canonicalize(parts.next().unwrap_or(""));
    let has_paren = parts.next().is_some();
    match (xws, addon) {
        (Some(x), _) => x.to_string(),
        (None, Some(a)) => format!("{canonical}-{a}"),
        (None, None) if has_paren => format!("{canonical}-{}", canonicalize(other)),
        _ => canonical,
    }
}

fn canonical_name(name: &str) -> String {
    canonicalize(name.split('(').next().unwrap_or(""))
}

fn ship_from(name: &str, v: &Value) -> Ship {
    Ship {
        name: string(v.get("name")).unwrap_or_else(|| name.to_string()),
        factions: v
            .get("factions")
            .map(Value::str_list)
            .unwrap_or_default()
            .iter()
            .map(|f| canonicalize(f))
            .collect(),
        attacks: attacks(v),
        agility: int(v.get("agility")),
        hull: int(v.get("hull")),
        shields: int(v.get("shields")),
        energy: int(v.get("energy")),
        actions: v.get("actions").map(Value::str_list).unwrap_or_default(),
        base: string(v.get("base")).map(|b| b.to_ascii_lowercase()),
        keywords: v.get("keyword").map(Value::str_list).unwrap_or_default(),
        chassis: string(v.get("chassis")),
        maneuvers: v
            .get("maneuvers")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|row| {
                row.as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(|x| int(Some(x)).unwrap_or(0))
                    .collect()
            })
            .collect(),
    }
}

fn pilot_from(v: &Value, idx: usize, errors: &mut Vec<String>) -> Option<Pilot> {
    let name = string(v.get("name"));
    let ship = string(v.get("ship"));
    let id = v.get("id").and_then(Value::as_i64);
    let (Some(name), Some(ship), Some(id)) = (name, ship, id) else {
        errors.push(format!(
            "{COMMON_FILE}: pilotsById[{idx}]: brak name, ship lub id, pominięty"
        ));
        return None;
    };
    let ship_override = v.get("ship_override").map(|o| ShipOverride {
        actions: o.get("actions").map(Value::str_list),
        attacks: attacks(o),
        agility: int(o.get("agility")),
        hull: int(o.get("hull")),
        shields: int(o.get("shields")),
    });
    Some(Pilot {
        id,
        xws: compute_xws(
            &name,
            v.get("xws").and_then(Value::as_str),
            v.get("xwsaddon").and_then(Value::as_str),
            &ship,
        ),
        xws_addon: string(v.get("xwsaddon")),
        explicit_xws: v.get("xws").and_then(Value::as_str).is_some(),
        canonical: canonical_name(&name),
        faction: canonicalize(&string(v.get("faction")).unwrap_or_default()),
        skill: int(v.get("skill")),
        points: int(v.get("points")),
        loadout: int(v.get("loadout")),
        slots: v.get("slots").map(Value::str_list).unwrap_or_default(),
        keywords: v.get("keyword").map(Value::str_list).unwrap_or_default(),
        unique: v.get("unique").and_then(Value::as_bool).unwrap_or(false),
        max_per_squad: int(v.get("max_per_squad")),
        charge: int(v.get("charge")),
        recurring: int(v.get("recurring")),
        force: int(v.get("force")),
        force_recurring: int(v.get("forcerecurring")),
        engagement: int(v.get("engagement")),
        chassis: string(v.get("chassis")),
        upgrades: v.get("upgrades").map(Value::str_list).unwrap_or_default(),
        ship_override,
        name,
        ship,
    })
}

fn action_restriction(s: &str) -> Option<Action> {
    let (list, _) = actions(&[s.strip_prefix("W-").unwrap_or(s).to_string()]);
    let mut action = list.into_iter().next()?;
    // Sam symbol wymaga akcji w dowolnym kolorze. Biała ikona na pasku
    // i biała akcja w warunkach wyposażenia mają różny zapis w YASB.
    if action.difficulty == Some(Difficulty::White) && !s.starts_with("W-") {
        action.difficulty = None;
    }
    Some(action)
}

/// Tylko literały obsługiwane w XWA, bez wywoływania funkcji walidujących z CoffeeScript.
fn restrictions(v: &Value, xws: &str) -> Vec<Restriction> {
    let mut out = Vec::new();
    if v.get("solitary").and_then(Value::as_bool) == Some(true) {
        out.push(Restriction {
            solitary: Some(true),
            ..Default::default()
        });
    }
    if v.get("standardized").and_then(Value::as_bool) == Some(true) || xws == "enhancedjammingsuite"
    // XWA 50P 2.2, s. 39
    {
        out.push(Restriction {
            standardized: Some(true),
            ..Default::default()
        });
    }
    for r in v
        .get("restrictions")
        .and_then(Value::as_array)
        .unwrap_or_default()
    {
        let Some([Value::Str(rule), arg, rest @ ..]) = r.as_array() else {
            continue;
        };
        let mut item = Restriction::default();
        match rule.as_str() {
            "Action" => item.action = arg.as_str().and_then(action_restriction),
            // Kuiil w 59e296d4 ma wpis dla średnich i dużych statków,
            // którego nie ma na karcie ani w XWA 50P 2.2, s. 36.
            "Base" if xws != "kuiil" => {
                let sizes = std::iter::once(arg)
                    .chain(rest)
                    .map(|s| match s.as_str()? {
                        "Small" => Some(BaseSize::Small),
                        "Medium" => Some(BaseSize::Medium),
                        "Large" => Some(BaseSize::Large),
                        "Huge" => Some(BaseSize::Huge),
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>();
                let Some(sizes) = sizes else { continue };
                item.sizes = sizes;
            }
            "Equipped" => item.equipped = arg.str_list(),
            "InitiativeLessThan" => item.initiative_less_than = int(Some(arg)),
            "AgilityEquals" => item.agility_equals = int(Some(arg)),
            "ShieldsGreaterThan" => item.shields_greater_than = int(Some(arg)),
            "isUnique" if arg.as_bool() == Some(true) => item.limited = Some(true),
            "IsPilot" => item.pilot_names = arg.str_list(),
            "SquadKeyword" => item.squad_keywords = arg.str_list(),
            "FactionOrKeyword" => {
                let [Value::Str(faction)] = rest else {
                    continue;
                };
                item.factions = vec![canonicalize(faction)];
                item.squad_keywords = arg.str_list();
            }
            // Gonky w 59e296d4 ma „Keyword”. Karta i XWA 50P 2.2 s. 45
            // wymagają tego słowa w eskadrze, również na innym statku.
            "Keyword" if xws == "gonky-specialoperatives" => item.squad_keywords = arg.str_list(),
            "Keyword" => match arg.as_str() {
                Some("Light Side") => item.force_side.push("light".into()),
                Some("Dark Side") => item.force_side.push("dark".into()),
                Some("Networked Calculations" | "Vectored Thrusters" | "Autothrusters") => {
                    item.ship_ability = arg.str_list();
                }
                _ => item.keywords = arg.str_list(),
            },
            _ => continue,
        }
        if item != Restriction::default() {
            out.push(item);
        }
    }
    out
}

fn upgrade_from(v: &Value, idx: usize, errors: &mut Vec<String>) -> Option<Upgrade> {
    let name = string(v.get("name"));
    let slot = string(v.get("slot"));
    let id = v.get("id").and_then(Value::as_i64);
    let (Some(name), Some(slot), Some(id)) = (name, slot, id) else {
        errors.push(format!(
            "{COMMON_FILE}: upgradesById[{idx}]: brak name, slot lub id, pominięte"
        ));
        return None;
    };
    let xws = compute_xws(
        &name,
        v.get("xws").and_then(Value::as_str),
        v.get("xwsaddon").and_then(Value::as_str),
        &slot,
    );
    let (attack_arc, attack) = attacks(v).into_iter().next().unzip();
    Some(Upgrade {
        id,
        ships: v.get("ship").map(Value::str_list).unwrap_or_default(),
        restrictions: restrictions(v, &xws),
        additional_slots: v
            .get("also_occupies_upgrades")
            .map(Value::str_list)
            .unwrap_or_default(),
        xws,
        xws_addon: string(v.get("xwsaddon")),
        explicit_xws: v.get("xws").and_then(Value::as_str).is_some(),
        canonical: canonical_name(&name),
        factions: v
            .get("faction")
            .map(Value::str_list)
            .unwrap_or_default()
            .iter()
            .map(|f| canonicalize(f))
            .collect(),
        points: int(v.get("points")),
        variable_points: string(v.get("variablepoints")),
        unique: v.get("unique").and_then(Value::as_bool).unwrap_or(false),
        max_per_squad: int(v.get("max_per_squad")),
        charge: int(v.get("charge")),
        recurring: int(v.get("recurring")),
        force: int(v.get("force")),
        force_recurring: int(v.get("forcerecurring")),
        keywords: v.get("keyword").map(Value::str_list).unwrap_or_default(),
        attack,
        attack_arc,
        // YASB polem rangebonus oznacza przekreśloną ikonę premii zasięgu.
        ordnance: v
            .get("rangebonus")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        range: v.get("range").and_then(|r| match r {
            Value::Str(s) => Some(s.clone()),
            Value::Int(i) => Some(i.to_string()),
            _ => None,
        }),
        standard_loadout_only: v.get("standard").and_then(Value::as_bool).unwrap_or(false),
        name,
        slot,
    })
}

fn texts(v: &Value, header: &str, errors: &mut Vec<String>) -> BTreeMap<String, CardText> {
    let mut out = BTreeMap::new();
    let mut field = |k: &str, f: &str, s: Option<String>| -> Option<String> {
        match s {
            Some(s) if s.len() > MAX_TEXT => {
                errors.push(format!(
                    "{EN_FILE}: {header} {k}: {f} dłuższe niż {MAX_TEXT} B, pominięte"
                ));
                None
            }
            s => s,
        }
    };
    for (k, t) in v.as_object().unwrap_or(&[]) {
        // Powtórzony klucz: obowiązuje ostatni (jak w JS).
        let display_name = field(k, "display_name", string(t.get("display_name")));
        let text = field(k, "text", string(t.get("text")));
        out.insert(k.clone(), CardText { display_name, text });
    }
    out
}

fn skip(v: &Value) -> bool {
    v.get("skip")
        .is_some_and(|s| !matches!(s, Value::Bool(false) | Value::Null))
}

/// Osobna tablica po `basicCardData`, np. `exportObj.restrictedShips = [ ... ]`.
/// Nie stosujemy częściowo odczytanej listy, bo usunęłaby pozostałe limity.
fn restricted(
    common: &str,
    header: &str,
    errors: &mut Vec<String>,
) -> Option<BTreeMap<String, i32>> {
    let mut input = common;
    for line in common.split_inclusive('\n') {
        if let Some(value) = input.strip_prefix(header) {
            let parsed = coffee::parse_value_str(value);
            let mut limits = BTreeMap::new();
            if parsed.errors.is_empty()
                && let Some(entries) = parsed.value.as_array()
                && entries.len() <= MAX_RECORDS
            {
                for e in entries {
                    if let (Some(name), Some(limit)) = (string(e.get("name")), int(e.get("limit")))
                        && !name.is_empty()
                        && name.len() <= MAX_TEXT
                        && limit > 0
                    {
                        limits.insert(name, limit);
                    }
                }
                if limits.len() == entries.len() {
                    return Some(limits);
                }
            }
            errors.push(format!(
                "{COMMON_FILE}: błędna lista '{header}', zostają limity bazy"
            ));
            return None;
        }
        input = &input[line.len()..];
    }
    None
}

/// Czyta oba pliki. `Err` tylko wtedy, gdy brakuje całych bloków danych.
pub fn parse(common: &str, en: &str) -> Result<Cards, String> {
    for (f, t) in [(COMMON_FILE, common), (EN_FILE, en)] {
        if t.len() > MAX_INPUT {
            return Err(format!("{f}: plik większy niż {MAX_INPUT} B"));
        }
    }
    let mut out = Cards {
        xwa_version: xwa_version(en),
        ..Cards::default()
    };
    out.restricted_pilots = restricted(common, "exportObj.restrictedShips =", &mut out.errors);
    out.restricted_upgrades = restricted(common, "exportObj.restrictedUpgrades =", &mut out.errors);
    let base = coffee::parse_block(common, COMMON_FILE, "exportObj.basicCardData = ->")?;
    out.errors.extend(base.errors);
    let v = base.value;
    let ships = v
        .get("ships")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{COMMON_FILE}: brak `ships`"))?;
    check_count("ships", ships.len())?;
    for (name, s) in ships {
        out.ships.insert(name.clone(), ship_from(name, s));
    }
    let pilots = v
        .get("pilotsById")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{COMMON_FILE}: brak `pilotsById`"))?;
    check_count("pilotsById", pilots.len())?;
    for (i, p) in pilots.iter().enumerate() {
        if skip(p) {
            out.skipped += 1;
            continue;
        }
        if let Some(p) = pilot_from(p, i, &mut out.errors) {
            if !out.ships.contains_key(&p.ship) {
                out.errors.push(format!(
                    "{COMMON_FILE}: pilot {} (id {}): nieznany statek {}",
                    p.name, p.id, p.ship
                ));
            }
            out.pilots.push(p);
        }
    }
    let upgrades = v
        .get("upgradesById")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{COMMON_FILE}: brak `upgradesById`"))?;
    check_count("upgradesById", upgrades.len())?;
    for (i, u) in upgrades.iter().enumerate() {
        if skip(u) {
            out.skipped += 1;
            continue;
        }
        if let Some(u) = upgrade_from(u, i, &mut out.errors) {
            out.upgrades.push(u);
        }
    }
    if let Some(conds) = v.get("conditionsById").and_then(Value::as_array) {
        check_count("conditionsById", conds.len())?;
        for (i, c) in conds.iter().enumerate() {
            if skip(c) {
                out.skipped += 1;
                continue;
            }
            match (string(c.get("name")), c.get("id").and_then(Value::as_i64)) {
                (Some(name), Some(id)) => out.conditions.push(Condition {
                    id,
                    xws: canonicalize(&name),
                    unique: c.get("unique").and_then(Value::as_bool).unwrap_or(false),
                    name,
                }),
                _ => out.errors.push(format!(
                    "{COMMON_FILE}: conditionsById[{i}]: brak name lub id, pominięty"
                )),
            }
        }
    }
    for (header, dest) in [
        ("pilot_translations =", &mut out.pilot_text),
        ("upgrade_translations =", &mut out.upgrade_text),
        ("condition_translations =", &mut out.condition_text),
        ("chassis_translations =", &mut out.chassis_text),
    ] {
        let p = coffee::parse_block(en, EN_FILE, header)?;
        out.errors.extend(p.errors);
        check_count(header, p.value.as_object().map_or(0, <[_]>::len))?;
        *dest = texts(&p.value, header, &mut out.errors);
    }
    Ok(out)
}

/// Akcje YASB -> akcje paczki. `"R-X"` czerwona, `"F-X"` fioletowa, `"> X"`/`"R-> X"`
/// to akcja powiązana z poprzednią. Zwraca też nierozpoznane wpisy (np. "Swivel Wing").
pub fn actions(list: &[String]) -> (Vec<Action>, Vec<String>) {
    const KNOWN: &[(&str, &str)] = &[
        ("Barrel Roll", "Barrel Roll"),
        ("Boost", "Boost"),
        ("Calculate", "Calculate"),
        ("Cloak", "Cloak"),
        ("Coordinate", "Coordinate"),
        ("Evade", "Evade"),
        ("Focus", "Focus"),
        ("Jam", "Jam"),
        ("Lock", "Lock"),
        ("Reinforce", "Reinforce"),
        ("Reload", "Reload"),
        ("Rotate Arc", "Rotate Arc"),
        ("SLAM", "SLAM"),
        ("Slam", "SLAM"),
    ];
    let mut out: Vec<Action> = Vec::new();
    let mut unknown = Vec::new();
    for raw in list {
        let mut s = raw.trim();
        let mut difficulty = Difficulty::White;
        if let Some(r) = s.strip_prefix("R-") {
            difficulty = Difficulty::Red;
            s = r;
        } else if let Some(r) = s.strip_prefix("F-") {
            difficulty = Difficulty::Purple;
            s = r;
        }
        let linked = s.starts_with('>');
        let s = s.trim_start_matches('>').trim();
        let Some(kind) = KNOWN.iter().find(|(k, _)| *k == s).map(|(_, v)| *v) else {
            unknown.push(raw.clone());
            continue;
        };
        let a = Action {
            kind: kind.to_string(),
            difficulty: Some(difficulty),
            linked: None,
        };
        match out.last_mut() {
            Some(prev) if linked && prev.linked.is_none() => prev.linked = Some(Box::new(a)),
            _ if linked => unknown.push(raw.clone()),
            _ => out.push(a),
        }
    }
    (out, unknown)
}

/// Statystyki ataku jako `Stat` paczki.
pub fn attack_stats(attacks: &[(String, i32)]) -> Vec<Stat> {
    attacks
        .iter()
        .map(|(arc, v)| Stat {
            kind: "attack".into(),
            arc: Some(arc.clone()),
            value: *v,
            recovers: None,
        })
        .collect()
}

#[cfg(test)]
mod tests;
