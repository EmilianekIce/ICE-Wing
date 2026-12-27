//! Odczyt xwing-data2 (gałąź master) do typów paczki.

use crate::dial;
use crate::report::Issues;
use icewing_data as d;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

type Extra = BTreeMap<String, Value>;

#[derive(Deserialize)]
struct RawManifest {
    version: String,
    damagedecks: Vec<String>,
    factions: Vec<String>,
    pilots: Vec<RawManifestFaction>,
    upgrades: Vec<String>,
    /// W manifeście to jeden plik (tekst), nie lista.
    conditions: OneOrMany,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn list(&self) -> Vec<String> {
        match self {
            OneOrMany::One(s) => vec![s.clone()],
            OneOrMany::Many(v) => v.clone(),
        }
    }
}

#[derive(Deserialize)]
struct RawManifestFaction {
    faction: String,
    ships: Vec<String>,
}

#[derive(Deserialize, Clone)]
struct RawAction {
    #[serde(rename = "type")]
    kind: String,
    difficulty: Option<String>,
    linked: Option<Box<RawAction>>,
}

#[derive(Deserialize, Clone)]
struct RawStat {
    #[serde(rename = "type")]
    kind: String,
    arc: Option<String>,
    value: i32,
    recovers: Option<i32>,
}

#[derive(Deserialize, Clone)]
struct RawCharges {
    value: i32,
    recovers: Option<i32>,
}

#[derive(Deserialize, Clone)]
struct RawForce {
    value: i32,
    recovers: Option<i32>,
    #[serde(default)]
    side: Vec<String>,
}

#[derive(Deserialize, Clone)]
struct RawShipAbility {
    name: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawShip {
    name: String,
    xws: String,
    size: String,
    #[serde(default)]
    dial: Vec<String>,
    #[serde(default)]
    #[allow(dead_code)]
    dial_codes: Vec<String>,
    faction: String,
    stats: Vec<RawStat>,
    actions: Vec<RawAction>,
    #[allow(dead_code)]
    icon: Option<String>,
    pilots: Vec<RawPilot>,
    #[serde(flatten)]
    extra: Extra,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPilot {
    name: String,
    caption: Option<String>,
    initiative: i32,
    #[serde(default)]
    limited: i32,
    #[allow(dead_code)]
    cost: Option<i32>,
    #[allow(dead_code)]
    loadout: Option<i32>,
    xws: String,
    ability: Option<String>,
    text: Option<String>,
    #[serde(default)]
    slots: Vec<String>,
    #[allow(dead_code)]
    image: Option<String>,
    #[allow(dead_code)]
    artwork: Option<String>,
    standard: Option<bool>,
    extended: Option<bool>,
    epic: Option<bool>,
    #[serde(default)]
    keywords: Vec<String>,
    standard_loadout: Option<Vec<String>>,
    ship_ability: Option<RawShipAbility>,
    ship_actions: Option<Vec<RawAction>>,
    ship_stats: Option<Vec<RawStat>>,
    charges: Option<RawCharges>,
    force: Option<RawForce>,
    engagement: Option<i32>,
    #[serde(default)]
    conditions: Vec<String>,
    #[serde(flatten)]
    extra: Extra,
}

#[derive(Deserialize, Clone)]
#[serde(untagged)]
enum RawGrantValue {
    Name(String),
    Action(RawAction),
    Force { side: Vec<String> },
}

#[derive(Deserialize, Clone)]
struct RawGrant {
    #[serde(rename = "type")]
    kind: String,
    value: RawGrantValue,
    amount: Option<i32>,
    arc: Option<String>,
}

#[derive(Deserialize, Clone)]
struct RawAttack {
    arc: String,
    value: i32,
    minrange: Option<i32>,
    maxrange: Option<i32>,
    #[serde(default)]
    ordnance: bool,
}

#[derive(Deserialize, Clone)]
struct RawDeviceStat {
    #[serde(rename = "type")]
    kind: String,
    arc: Option<String>,
    value: i32,
    minrange: Option<i32>,
    maxrange: Option<i32>,
    #[serde(default)]
    ordnance: bool,
}

#[derive(Deserialize, Clone)]
struct RawDevice {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    effect: Option<String>,
    #[allow(dead_code)]
    image: Option<String>,
    initiative: Option<i32>,
    charges: Option<RawCharges>,
    #[serde(default)]
    stats: Vec<RawDeviceStat>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct RawRestriction {
    #[serde(default)]
    factions: Vec<String>,
    #[serde(default)]
    ships: Vec<String>,
    #[serde(default)]
    sizes: Vec<String>,
    #[serde(default)]
    names: Vec<String>,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    arcs: Vec<String>,
    #[serde(default)]
    equipped: Vec<String>,
    #[serde(default, rename = "force_side")]
    force_side: Vec<String>,
    #[serde(default)]
    ship_ability: Vec<String>,
    action: Option<RawAction>,
    solitary: Option<bool>,
    #[serde(rename = "non-limited")]
    non_limited: Option<bool>,
    standardized: Option<bool>,
    #[serde(flatten)]
    extra: Extra,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct RawSide {
    title: String,
    #[serde(rename = "type")]
    kind: String,
    ability: Option<String>,
    text: Option<String>,
    #[serde(default)]
    slots: Vec<String>,
    #[serde(default)]
    actions: Vec<RawAction>,
    #[serde(default)]
    grants: Vec<RawGrant>,
    charges: Option<RawCharges>,
    force: Option<RawForce>,
    attack: Option<RawAttack>,
    device: Option<RawDevice>,
    #[serde(default)]
    conditions: Vec<String>,
    ship_ability: Option<RawShipAbility>,
    #[serde(default)]
    restrictions: Vec<RawRestriction>,
    #[allow(dead_code)]
    image: Option<String>,
    #[allow(dead_code)]
    artwork: Option<String>,
    #[serde(flatten)]
    extra: Extra,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawUpgrade {
    name: String,
    xws: String,
    #[serde(default)]
    limited: i32,
    sides: Vec<RawSide>,
    #[allow(dead_code)]
    cost: Option<Value>,
    #[serde(default)]
    restrictions: Vec<RawRestriction>,
    standard: Option<bool>,
    extended: Option<bool>,
    epic: Option<bool>,
    #[serde(default)]
    standard_loadout_only: bool,
    #[serde(flatten)]
    extra: Extra,
}

#[derive(Deserialize)]
struct RawCondition {
    name: String,
    xws: String,
    #[serde(default)]
    limited: i32,
    ability: Option<String>,
    #[allow(dead_code)]
    image: Option<String>,
}

pub struct Xwd2 {
    pub version: String,
    /// Statki scalone po `xws` (frakcje zsumowane).
    pub ships: BTreeMap<String, d::Ship>,
    pub pilots: BTreeMap<String, d::Pilot>,
    pub upgrades: BTreeMap<String, d::Upgrade>,
    pub conditions: Vec<d::Condition>,
    pub damage_deck: d::DamageDeck,
    pub factions: Vec<d::Faction>,
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn difficulty(s: &str) -> Result<d::Difficulty, String> {
    Ok(match s {
        "Blue" => d::Difficulty::Blue,
        "White" => d::Difficulty::White,
        "Red" => d::Difficulty::Red,
        "Purple" => d::Difficulty::Purple,
        other => return Err(format!("nieznana trudność: {other}")),
    })
}

pub fn size(s: &str) -> Result<d::BaseSize, String> {
    Ok(match s.to_ascii_lowercase().as_str() {
        "small" => d::BaseSize::Small,
        "medium" => d::BaseSize::Medium,
        "large" => d::BaseSize::Large,
        "huge" => d::BaseSize::Huge,
        other => return Err(format!("nieznany rozmiar: {other}")),
    })
}

fn action(a: &RawAction) -> Result<d::Action, String> {
    Ok(d::Action {
        kind: a.kind.clone(),
        difficulty: a.difficulty.as_deref().map(difficulty).transpose()?,
        linked: a.linked.as_deref().map(action).transpose()?.map(Box::new),
    })
}

fn actions(v: &[RawAction]) -> Result<Vec<d::Action>, String> {
    v.iter().map(action).collect()
}

fn stat(s: &RawStat) -> d::Stat {
    d::Stat {
        kind: s.kind.clone(),
        arc: s.arc.clone(),
        value: s.value,
        recovers: s.recovers,
    }
}

fn charges(c: &RawCharges) -> d::Charges {
    d::Charges {
        value: c.value,
        recovers: c.recovers,
    }
}

fn force(f: &RawForce) -> d::Force {
    d::Force {
        value: f.value,
        recovers: f.recovers,
        side: f.side.clone(),
    }
}

fn ship_ability(s: &RawShipAbility) -> d::ShipAbility {
    d::ShipAbility {
        name: s.name.clone(),
        text: s.text.clone(),
    }
}

fn restriction(
    r: &RawRestriction,
    ctx: &str,
    issues: &mut Issues,
) -> Result<d::Restriction, String> {
    for k in r.extra.keys() {
        issues.warn(format!("{ctx}: nieznane pole ograniczenia '{k}'"));
    }
    Ok(d::Restriction {
        factions: r.factions.clone(),
        ships: r.ships.clone(),
        sizes: r.sizes.iter().map(|s| size(s)).collect::<Result<_, _>>()?,
        names: r.names.clone(),
        keywords: r.keywords.clone(),
        arcs: r.arcs.clone(),
        equipped: r.equipped.clone(),
        force_side: r.force_side.clone(),
        ship_ability: r.ship_ability.clone(),
        action: r.action.as_ref().map(action).transpose()?,
        solitary: r.solitary,
        non_limited: r.non_limited,
        standardized: r.standardized,
        ..Default::default()
    })
}

fn side(s: &RawSide, ctx: &str, issues: &mut Issues) -> Result<d::UpgradeSide, String> {
    for k in s.extra.keys() {
        issues.warn(format!("{ctx}: nieznane pole strony '{k}'"));
    }
    let grants = s
        .grants
        .iter()
        .map(|g| {
            Ok(d::Grant {
                kind: g.kind.clone(),
                value: match &g.value {
                    RawGrantValue::Name(n) => d::GrantValue::Name(n.clone()),
                    RawGrantValue::Action(a) => d::GrantValue::Action(action(a)?),
                    RawGrantValue::Force { side } => d::GrantValue::Force { side: side.clone() },
                },
                amount: g.amount,
                arc: g.arc.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(d::UpgradeSide {
        title: s.title.clone(),
        kind: s.kind.clone(),
        ability: s.ability.clone(),
        text: s.text.clone(),
        slots: s.slots.clone(),
        actions: actions(&s.actions)?,
        grants,
        charges: s.charges.as_ref().map(charges),
        force: s.force.as_ref().map(force),
        attack: s.attack.as_ref().map(|a| d::Attack {
            arc: a.arc.clone(),
            value: a.value,
            minrange: a.minrange,
            maxrange: a.maxrange,
            ordnance: a.ordnance,
        }),
        device: s.device.as_ref().map(|v| d::Device {
            name: v.name.clone(),
            kind: v.kind.clone(),
            effect: v.effect.clone(),
            initiative: v.initiative,
            charges: v.charges.as_ref().map(charges),
            stats: v
                .stats
                .iter()
                .map(|st| d::DeviceStat {
                    kind: st.kind.clone(),
                    arc: st.arc.clone(),
                    value: st.value,
                    minrange: st.minrange,
                    maxrange: st.maxrange,
                    ordnance: st.ordnance,
                })
                .collect(),
        }),
        conditions: s.conditions.clone(),
        ship_ability: s.ship_ability.as_ref().map(ship_ability),
        restrictions: s
            .restrictions
            .iter()
            .map(|r| restriction(r, ctx, issues))
            .collect::<Result<_, _>>()?,
    })
}

fn stat_value(stats: &[d::Stat], kind: &str) -> Option<i32> {
    stats.iter().find(|s| s.kind == kind).map(|s| s.value)
}

pub fn load(root: &Path, issues: &mut Issues) -> Result<Xwd2, String> {
    let manifest: RawManifest = read(&root.join("data/manifest.json"))?;
    let mut ships: BTreeMap<String, d::Ship> = BTreeMap::new();
    let mut pilots: BTreeMap<String, d::Pilot> = BTreeMap::new();

    for fac in &manifest.pilots {
        for rel in &fac.ships {
            let path = root.join(rel);
            let raw: RawShip = match read(&path) {
                Ok(r) => r,
                Err(e) => {
                    issues.error(e);
                    continue;
                }
            };
            if raw.faction != fac.faction {
                issues.warn(format!(
                    "{rel}: frakcja '{}' zamiast '{}'",
                    raw.faction, fac.faction
                ));
            }
            for k in raw.extra.keys() {
                issues.warn(format!("{rel}: nieznane pole statku '{k}'"));
            }
            let mut dial = Vec::new();
            for c in &raw.dial {
                match dial::from_xwd2(c) {
                    Ok(e) => dial.push(e),
                    Err(e) => issues.error(format!("{rel}: {e}")),
                }
            }
            let ship_actions = match actions(&raw.actions) {
                Ok(a) => a,
                Err(e) => {
                    issues.error(format!("{rel}: {e}"));
                    Vec::new()
                }
            };
            let stats: Vec<d::Stat> = raw.stats.iter().map(stat).collect();
            let sz = match size(&raw.size) {
                Ok(s) => s,
                Err(e) => {
                    issues.error(format!("{rel}: {e}"));
                    continue;
                }
            };
            let entry = ships.entry(raw.xws.clone()).or_insert_with(|| d::Ship {
                xws: raw.xws.clone(),
                aliases: Vec::new(),
                mod_xws: None,
                name: raw.name.clone(),
                size: sz,
                factions: Vec::new(),
                hull: stat_value(&stats, "hull").unwrap_or(0),
                shields: stat_value(&stats, "shields").unwrap_or(0),
                agility: stat_value(&stats, "agility").unwrap_or(0),
                energy: stat_value(&stats, "energy"),
                stats: stats.clone(),
                dial: dial.clone(),
                actions: ship_actions.clone(),
                arcs: None,
                keywords: Vec::new(),
                model: None,
                mod_move_set: Vec::new(),
                sources: vec!["xwd2".into()],
            });
            if entry.stats != stats || entry.dial != dial || entry.actions != ship_actions {
                issues.warn(format!(
                    "{}: statek różni się między frakcjami (zostaje pierwsza wersja)",
                    raw.xws
                ));
            }
            if !entry.factions.contains(&raw.faction) {
                entry.factions.push(raw.faction.clone());
            }

            for p in &raw.pilots {
                let ctx = format!("{rel}:{}", p.xws);
                for k in p.extra.keys() {
                    issues.warn(format!("{ctx}: nieznane pole pilota '{k}'"));
                }
                let pilot_actions = match &p.ship_actions {
                    Some(a) => match actions(a) {
                        Ok(a) => a,
                        Err(e) => {
                            issues.error(format!("{ctx}: {e}"));
                            ship_actions.clone()
                        }
                    },
                    None => ship_actions.clone(),
                };
                let pilot = d::Pilot {
                    xws: p.xws.clone(),
                    aliases: Vec::new(),
                    name: p.name.clone(),
                    caption: p.caption.clone().filter(|c| !c.is_empty()),
                    ship: raw.xws.clone(),
                    faction: raw.faction.clone(),
                    initiative: p.initiative,
                    limited: p.limited,
                    force: p.force.as_ref().map(force),
                    charges: p.charges.as_ref().map(charges),
                    slots: p.slots.clone(),
                    actions: pilot_actions,
                    stats: p
                        .ship_stats
                        .as_ref()
                        .map(|s| s.iter().map(stat).collect::<Vec<_>>())
                        .filter(|s| *s != stats),
                    dial: None,
                    ability: p.ability.clone(),
                    text: p.text.clone(),
                    ship_ability: p.ship_ability.as_ref().map(ship_ability),
                    keywords: p.keywords.clone(),
                    conditions: p.conditions.clone(),
                    engagement: p.engagement,
                    standard_loadout: p.standard_loadout.clone(),
                    standardized_upgrades: Vec::new(),
                    formats: d::Formats {
                        standard: p.standard,
                        extended: p.extended,
                        wildspace: None,
                        epic: p.epic,
                    },
                    rulesets: Vec::new(),
                    model: None,
                    arcs: None,
                    mod_data: d::ModPilot::default(),
                    sources: vec!["xwd2".into()],
                };
                if pilots.contains_key(&p.xws) {
                    issues.error(format!("{ctx}: zdublowany xws pilota w xwing-data2"));
                    continue;
                }
                pilots.insert(p.xws.clone(), pilot);
            }
        }
    }

    let mut upgrades = BTreeMap::new();
    for rel in &manifest.upgrades {
        let list: Vec<RawUpgrade> = match read(&root.join(rel)) {
            Ok(l) => l,
            Err(e) => {
                issues.error(e);
                continue;
            }
        };
        for u in list {
            let ctx = format!("{rel}:{}", u.xws);
            for k in u.extra.keys() {
                issues.warn(format!("{ctx}: nieznane pole ulepszenia '{k}'"));
            }
            let sides: Result<Vec<_>, _> = u.sides.iter().map(|s| side(s, &ctx, issues)).collect();
            let restrictions: Result<Vec<_>, _> = u
                .restrictions
                .iter()
                .map(|r| restriction(r, &ctx, issues))
                .collect();
            let (sides, restrictions) = match (sides, restrictions) {
                (Ok(s), Ok(r)) => (s, r),
                (Err(e), _) | (_, Err(e)) => {
                    issues.error(format!("{ctx}: {e}"));
                    continue;
                }
            };
            let Some(first) = sides.first() else {
                issues.error(format!("{ctx}: brak stron karty"));
                continue;
            };
            let up = d::Upgrade {
                xws: u.xws.clone(),
                aliases: Vec::new(),
                name: u.name.clone(),
                limited: u.limited,
                slot: first.kind.clone(),
                dual: sides.len() > 1,
                sides,
                restrictions,
                standard_loadout_only: u.standard_loadout_only,
                formats: d::Formats {
                    standard: u.standard,
                    extended: u.extended,
                    wildspace: None,
                    epic: u.epic,
                },
                rulesets: Vec::new(),
                mod_data: d::ModUpgrade::default(),
                sources: vec!["xwd2".into()],
            };
            if upgrades.insert(u.xws.clone(), up).is_some() {
                issues.error(format!("{ctx}: zdublowany xws ulepszenia w xwing-data2"));
            }
        }
    }

    let mut conditions = Vec::new();
    for rel in &manifest.conditions.list() {
        match read::<Vec<RawCondition>>(&root.join(rel)) {
            Ok(list) => conditions.extend(list.into_iter().map(|c| d::Condition {
                xws: c.xws,
                aliases: Vec::new(),
                name: c.name,
                limited: c.limited,
                ability: c.ability,
            })),
            Err(e) => issues.error(e),
        }
    }
    conditions.sort_by(|a, b| a.xws.cmp(&b.xws));
    conditions.dedup_by(|a, b| a.xws == b.xws);

    let mut damage_deck = d::DamageDeck { cards: Vec::new() };
    for rel in &manifest.damagedecks {
        match read::<d::DamageDeck>(&root.join(rel)) {
            Ok(deck) => damage_deck.cards.extend(deck.cards),
            Err(e) => issues.error(e),
        }
    }

    #[derive(Deserialize)]
    struct RawFaction {
        xws: String,
        name: String,
    }
    let mut factions = Vec::new();
    for rel in &manifest.factions {
        match read::<Vec<RawFaction>>(&root.join(rel)) {
            Ok(list) => factions.extend(list.into_iter().map(|f| d::Faction {
                xws: f.xws,
                name: f.name,
            })),
            Err(e) => issues.error(e),
        }
    }

    Ok(Xwd2 {
        version: manifest.version,
        ships,
        pilots,
        upgrades,
        conditions,
        damage_deck,
        factions,
    })
}
