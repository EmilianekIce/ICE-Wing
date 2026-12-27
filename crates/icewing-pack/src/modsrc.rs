//! Bazy modu (`Game\Component\Spawner\*.lua`) wczytane w piaskownicy i rozłożone na rekordy.

use crate::lua::{self, LuaKey, LuaVal};
use crate::report::Issues;
use icewing_data as d;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Prefiks adresów assetów modu; ścieżki zapisujemy względem niego (`media_origins.mod`).
pub const MOD_RAW_PREFIX: &str =
    "https://raw.githubusercontent.com/JohnnyCheese/TTS_X-Wing2.0/master/";

/// Pliki baz w kolejności użycia przez `DataPad.lua` (l. 114-127).
pub const SPAWNER_DIR: &str = "TTS_xwing/src/Game/Component/Spawner";

/// Rekord tabeli Lua z kontrolą, które pola zostały odczytane.
struct Fields<'a> {
    v: &'a LuaVal,
    ctx: String,
    used: RefCell<BTreeSet<String>>,
}

impl<'a> Fields<'a> {
    fn new(v: &'a LuaVal, ctx: String) -> Self {
        Fields {
            v,
            ctx,
            used: RefCell::new(BTreeSet::new()),
        }
    }

    fn get(&self, k: &str) -> Option<&'a LuaVal> {
        self.used.borrow_mut().insert(k.to_string());
        self.v.get(k)
    }

    fn ignore(&self, keys: &[&str]) {
        for k in keys {
            self.used.borrow_mut().insert(k.to_string());
        }
    }

    fn str(&self, k: &str, issues: &mut Issues) -> Option<String> {
        let v = self.get(k)?;
        match v.as_str() {
            Some(s) => Some(s.to_string()),
            None => {
                issues.error(format!("{}: pole '{k}' nie jest tekstem", self.ctx));
                None
            }
        }
    }

    fn int(&self, k: &str, issues: &mut Issues) -> Option<i32> {
        let v = self.get(k)?;
        match v.as_int() {
            Some(i) => Some(i as i32),
            None => {
                issues.error(format!(
                    "{}: pole '{k}' nie jest liczbą całkowitą",
                    self.ctx
                ));
                None
            }
        }
    }

    fn flag(&self, k: &str) -> bool {
        self.get(k).is_some_and(LuaVal::truthy)
    }

    fn str_list(&self, k: &str, issues: &mut Issues) -> Vec<String> {
        let Some(v) = self.get(k) else {
            return Vec::new();
        };
        str_seq(v, &format!("{}.{k}", self.ctx), issues)
    }

    fn finish(&self, issues: &mut Issues) {
        if let Some(t) = self.v.as_table() {
            let used = self.used.borrow();
            for k in t.keys() {
                let name = match k {
                    LuaKey::Str(s) => s.clone(),
                    LuaKey::Int(i) => i.to_string(),
                };
                if !used.contains(&name) {
                    issues.warn(format!("{}: pole modu '{name}' pominięte", self.ctx));
                }
            }
        }
    }
}

fn str_seq(v: &LuaVal, ctx: &str, issues: &mut Issues) -> Vec<String> {
    let mut out = Vec::new();
    for x in v.seq() {
        match x.as_str() {
            Some(s) => out.push(s.to_string()),
            None => issues.error(format!("{ctx}: element listy nie jest tekstem")),
        }
    }
    out
}

/// Adres assetu modu -> ścieżka względem repo modu (albo pełny adres, gdy spoza repo).
pub fn asset_path(url: &str) -> String {
    let u = url.trim().trim_start_matches("{verifycache}");
    let alt = MOD_RAW_PREFIX.replacen("https://", "http://", 1);
    if let Some(rest) = u.strip_prefix(MOD_RAW_PREFIX) {
        percent_decode(rest)
    } else if let Some(rest) = u.strip_prefix(&alt) {
        percent_decode(rest)
    } else {
        u.to_string()
    }
}

/// `%20` i podobne w adresach modu -> znaki ścieżki w repo (np. `Alpha%20Class2.obj`).
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(hex) = std::str::from_utf8(&b[i + 1..i + 3])
            && let Ok(v) = u8::from_str_radix(hex, 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn arc_group(v: &LuaVal, mount: Option<String>, ctx: &str, issues: &mut Issues) -> d::ArcGroup {
    let f = Fields::new(v, ctx.to_string());
    let g = d::ArcGroup {
        mount,
        name: f.str("name", issues),
        range: f.int("range", issues),
        types: f.str_list("type", issues),
        ion: f.flag("ion"),
    };
    f.finish(issues);
    g
}

/// `arcs = { fixed = {...}, turret = { main = {...} } | {...}, weapon = { {...}, ... } }`.
fn arcs(v: &LuaVal, ctx: &str, issues: &mut Issues) -> d::Arcs {
    let f = Fields::new(v, format!("{ctx}.arcs"));
    let mut out = d::Arcs::default();
    if let Some(fx) = f.get("fixed") {
        out.fixed = Some(arc_group(fx, None, &format!("{ctx}.arcs.fixed"), issues));
    }
    if let Some(t) = f.get("turret") {
        if t.get("type").is_some() {
            out.turrets
                .push(arc_group(t, None, &format!("{ctx}.arcs.turret"), issues));
        } else if let Some(tab) = t.as_table() {
            for (k, sub) in tab {
                let mount = match k {
                    LuaKey::Str(s) => s.clone(),
                    LuaKey::Int(i) => i.to_string(),
                };
                out.turrets.push(arc_group(
                    sub,
                    Some(mount.clone()),
                    &format!("{ctx}.arcs.turret.{mount}"),
                    issues,
                ));
            }
        }
    }
    if let Some(w) = f.get("weapon") {
        for (i, sub) in w.seq().into_iter().enumerate() {
            out.weapons.push(arc_group(
                sub,
                None,
                &format!("{ctx}.arcs.weapon[{i}]"),
                issues,
            ));
        }
    }
    f.finish(issues);
    out
}

pub struct ModShip {
    pub name: Option<String>,
    pub size: Option<d::BaseSize>,
    pub hull: Option<i32>,
    pub shield: Option<i32>,
    pub agility: Option<i32>,
    pub energy: Option<i32>,
    pub factions: Vec<String>,
    pub arcs: Option<d::Arcs>,
    pub keywords: Vec<String>,
    pub move_set: Vec<String>,
    pub model: d::ShipModel,
}

pub struct ModPilotRec {
    pub xws: String,
    pub name: Option<String>,
    pub title: Option<String>,
    pub faction: Option<String>,
    pub ship_type: Option<String>,
    pub initiative: Option<i32>,
    pub limited: Option<i32>,
    pub force: Option<i32>,
    pub charge: Option<i32>,
    pub shield: Option<i32>,
    pub slots: Vec<String>,
    pub keywords: Vec<String>,
    pub texture: Option<String>,
    pub mesh: Option<String>,
    pub arcs: Option<d::Arcs>,
    pub standardized: Vec<d::StandardizedUpgrade>,
    /// Własny `move_set` pilota (zastępuje tarczę statku).
    pub move_set: Vec<String>,
    pub data: d::ModPilot,
}

pub struct ModUpgradeRec {
    pub xws: String,
    pub name: Option<String>,
    pub slot: Option<String>,
    pub limited: Option<i32>,
    pub force: Option<i32>,
    pub dual: bool,
    pub restriction: Vec<d::Restriction>,
    pub data: d::ModUpgrade,
}

/// Wszystkie bazy modu potrzebne do paczki.
pub struct ModDb {
    pub ships: BTreeMap<String, ModShip>,
    /// Statki z `LegacyShipDb.ttslua`, których nie ma w `ShipDb.lua`.
    pub ships_legacy: BTreeMap<String, ModShip>,
    /// `PilotDb.lua` (AMG), `XwaPilotDb.lua`, `LegacyPilotDb.ttslua`.
    pub pilots_amg: BTreeMap<String, ModPilotRec>,
    pub pilots_xwa: BTreeMap<String, ModPilotRec>,
    pub pilots_legacy: BTreeMap<String, ModPilotRec>,
    pub upgrades_amg: BTreeMap<String, ModUpgradeRec>,
    pub upgrades_xwa: BTreeMap<String, ModUpgradeRec>,
    pub upgrades_legacy: BTreeMap<String, ModUpgradeRec>,
    /// Zrzuty tabel do JSON (nazwa pliku -> treść), do `build\lua\`.
    pub dumps: BTreeMap<String, serde_json::Value>,
}

fn records(db: &LuaVal) -> Vec<(String, &LuaVal)> {
    let mut out = Vec::new();
    if let Some(t) = db.as_table() {
        for (k, v) in t {
            // Pomijamy atrapy: masterPilotDB[''] i masterShipDB[0].
            if let LuaKey::Str(s) = k
                && !s.is_empty()
            {
                out.push((s.clone(), v));
            }
        }
    }
    out
}

fn ship(xws: &str, v: &LuaVal, file: &str, issues: &mut Issues) -> ModShip {
    let ctx = format!("{file}:{xws}");
    let f = Fields::new(v, ctx.clone());
    f.ignore(&[
        "proximity_hider",
        "mounting_points",
        "freighter",
        "docking",
        "charge",
    ]);
    let size = f
        .str("size", issues)
        .and_then(|s| match crate::xwd2::size(&s) {
            Ok(s) => Some(s),
            Err(e) => {
                issues.error(format!("{ctx}: {e}"));
                None
            }
        });
    let mut model = d::ShipModel {
        mesh: f.str("mesh", issues).map(|m| asset_path(&m)),
        peg: f.str("peg", issues),
        ..Default::default()
    };
    if let Some(t) = f.get("textures").and_then(LuaVal::as_table) {
        for (k, val) in t {
            match (k, val.as_str()) {
                (LuaKey::Str(name), Some(url)) => {
                    model.textures.insert(name.clone(), asset_path(url));
                }
                _ => issues.error(format!("{ctx}: zła pozycja textures")),
            }
        }
    }
    if let Some(cfg) = f.get("config") {
        let cf = Fields::new(cfg, format!("{ctx}.config"));
        cf.ignore(&["ContextText", "Token"]);
        if let Some(states) = cf.get("States") {
            for (i, st) in states.seq().into_iter().enumerate() {
                let sf = Fields::new(st, format!("{ctx}.config.States[{}]", i + 1));
                sf.ignore(&["Message"]);
                match sf.str("Name", issues) {
                    Some(name) => model.states.push(d::ModelState {
                        name,
                        mesh: sf.str("Model", issues).map(|m| asset_path(&m)),
                        z_rot: sf.int("ZRot", issues).unwrap_or(0),
                    }),
                    None => issues.error(format!("{ctx}: stan konfiguracji bez Name")),
                }
                sf.finish(issues);
            }
        }
        cf.finish(issues);
    }
    if let Some(parts) = f.get("customization_parts").and_then(LuaVal::as_table) {
        for (k, p) in parts {
            let LuaKey::Str(name) = k else { continue };
            let pf = Fields::new(p, format!("{ctx}.customization_parts.{name}"));
            pf.ignore(&["specular_sharpness", "specular_intensity", "tintable"]);
            if let Some(m) = pf.str("model", issues) {
                model.parts.insert(name.clone(), asset_path(&m));
            }
            pf.finish(issues);
        }
    }
    let mut arcs_v = f.get("arcs").map(|a| arcs(a, &ctx, issues));
    if let Some(c) = f.str("cannon_follow_turret", issues) {
        arcs_v.get_or_insert_with(d::Arcs::default).cannon_follows = Some(c);
    }
    let factions = f.get("factions").map(LuaVal::true_keys).unwrap_or_default();
    let out = ModShip {
        name: f.str("name", issues),
        size,
        hull: f.int("hull", issues),
        shield: f.int("shield", issues),
        agility: f.int("agility", issues),
        energy: f.int("energy", issues),
        factions,
        arcs: arcs_v,
        keywords: f.str_list("keywords", issues),
        move_set: f.str_list("move_set", issues),
        model,
    };
    f.finish(issues);
    out
}

fn standardized(v: &LuaVal, ctx: &str, issues: &mut Issues) -> Vec<d::StandardizedUpgrade> {
    let mut out = Vec::new();
    for (i, u) in v.seq().into_iter().enumerate() {
        let f = Fields::new(u, format!("{ctx}.standardized_upgrades[{}]", i + 1));
        match f.str("name", issues) {
            Some(name) => out.push(d::StandardizedUpgrade {
                name,
                limited: f.int("limited", issues),
                charge: f.int("charge", issues),
            }),
            None => issues.error(format!("{ctx}: standardized_upgrades bez nazwy")),
        }
        f.finish(issues);
    }
    out
}

fn pilot(xws: &str, v: &LuaVal, file: &str, issues: &mut Issues) -> ModPilotRec {
    let ctx = format!("{file}:{xws}");
    let f = Fields::new(v, ctx.clone());
    // Pola TTS bez znaczenia dla gry: wygląd karty w TTS i stary format kart.
    f.ignore(&["card", "card_back", "customization", "tint_friendly"]);
    let data = d::ModPilot {
        action_menu: f.str_list("action_set", issues),
        squad_actions: f.str_list("add_squad_action", issues),
        add_slots: f.str_list("add_slots", issues),
        condition: f.str("condition", issues),
        bomb: f.flag("bomb"),
        movethrough: f.flag("movethrough"),
        docking: f.flag("docking"),
        execute_options: matches!(f.get("execute_options"), Some(LuaVal::Function)),
    };
    let out = ModPilotRec {
        xws: xws.to_string(),
        name: f.str("name", issues),
        title: f.str("title", issues),
        faction: f.str("faction", issues),
        ship_type: f.str("ship_type", issues),
        initiative: f.int("initiative", issues),
        limited: f.int("limited", issues),
        force: f.int("force", issues),
        charge: f.int("charge", issues),
        shield: f.int("shield", issues),
        slots: f.str_list("slots", issues),
        keywords: f.str_list("keywords", issues),
        texture: f.str("texture", issues),
        mesh: f.str("mesh", issues).map(|m| asset_path(&m)),
        arcs: f.get("arcs").map(|a| arcs(a, &ctx, issues)),
        standardized: {
            f.ignore(&["standardized_loadout"]);
            f.get("standardized_upgrades")
                .map(|s| standardized(s, &ctx, issues))
                .unwrap_or_default()
        },
        move_set: f.str_list("move_set", issues),
        data,
    };
    f.finish(issues);
    out
}

/// `restriction` modu -> nasze ograniczenia (jedno ograniczenie na pole, jak w xwing-data2).
fn mod_restriction(v: &LuaVal, ctx: &str, issues: &mut Issues) -> Vec<d::Restriction> {
    let f = Fields::new(v, format!("{ctx}.restriction"));
    let mut out = Vec::new();
    let mut push = |r: d::Restriction| {
        if r != d::Restriction::default() {
            out.push(r);
        }
    };
    push(d::Restriction {
        factions: f.get("faction").map(LuaVal::true_keys).unwrap_or_default(),
        ..Default::default()
    });
    push(d::Restriction {
        ships: f.get("ship").map(LuaVal::true_keys).unwrap_or_default(),
        ..Default::default()
    });
    let sizes = f
        .get("size")
        .map(LuaVal::true_keys)
        .unwrap_or_default()
        .iter()
        .filter_map(|s| crate::xwd2::size(s).ok())
        .collect();
    push(d::Restriction {
        sizes,
        ..Default::default()
    });
    push(d::Restriction {
        keywords: f.str_list("keywords", issues),
        ..Default::default()
    });
    push(d::Restriction {
        equipped: f.str_list("equipped", issues),
        ..Default::default()
    });
    push(d::Restriction {
        has_force: f.get("has_force").map(LuaVal::truthy),
        ..Default::default()
    });
    push(d::Restriction {
        initiative_greater_than: f.int("initiative_greater_than", issues),
        ..Default::default()
    });
    if let Some(p) = f.get("pilot") {
        push(d::Restriction {
            names: match p.as_str() {
                Some(s) => vec![s.to_string()],
                None => p.true_keys(),
            },
            ..Default::default()
        });
    }
    if f.get("is_limited").is_some() {
        push(d::Restriction {
            non_limited: Some(false),
            ..Default::default()
        });
    }
    f.finish(issues);
    out
}

fn upgrade(xws: &str, v: &LuaVal, file: &str, issues: &mut Issues) -> ModUpgradeRec {
    let ctx = format!("{file}:{xws}");
    let f = Fields::new(v, ctx.clone());
    // `card` to stary adres obrazu, `title` to podpis karty w TTS.
    f.ignore(&["card", "title"]);
    let mut stat_mods = BTreeMap::new();
    for k in ["shd", "hull", "energy", "shield"] {
        if let Some(v) = f.int(k, issues) {
            stat_mods.insert(k.to_string(), v);
        }
    }
    let card_back = f
        .str("card_back", issues)
        .map(|s| match s.strip_prefix("cardback:") {
            Some(k) => k.to_string(),
            None => asset_path(&s),
        });
    let limited = f.int("limited", issues).or_else(|| f.int("limite", issues));
    let data = d::ModUpgrade {
        add_actions: f.str_list("add_action", issues),
        squad_actions: f.str_list("add_squad_action", issues),
        add_slots: f.str_list("add_slots", issues),
        remove_slots: f.str_list("remove_slots", issues),
        stat_mods,
        charge: f.int("charge", issues),
        arcs: f.get("arcs").map(|a| arcs(a, &ctx, issues)),
        remotes: f.str_list("remotes", issues),
        remote_charge: f.int("remote_charge", issues),
        card_back,
        condition: f.str("condition", issues),
        point_modifier: f.int("point_modifier", issues),
        loadout_modifier: f.int("loadout_modifier", issues),
        bomb: f.flag("bomb"),
        wingleader: f.flag("wingleader"),
        movethrough: f.flag("movethrough"),
        docking: f.flag("docking"),
        extended_width: f.flag("extended_width"),
        execute_options: matches!(f.get("execute_options"), Some(LuaVal::Function)),
    };
    let out = ModUpgradeRec {
        xws: xws.to_string(),
        name: f.str("name", issues),
        slot: f.str("slot", issues),
        limited,
        force: f.int("force", issues),
        dual: f.flag("dual"),
        restriction: f
            .get("restriction")
            .map(|r| mod_restriction(r, &ctx, issues))
            .unwrap_or_default(),
        data,
    };
    f.finish(issues);
    out
}

fn load_file(
    mod_root: &Path,
    file: &str,
    dumps: &mut BTreeMap<String, serde_json::Value>,
) -> Result<LuaVal, String> {
    let path = mod_root.join(SPAWNER_DIR).join(file);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v = lua::load_db(file, &text)?;
    dumps.insert(file.to_string(), v.to_json());
    Ok(v)
}

pub fn load(mod_root: &Path, issues: &mut Issues) -> Result<ModDb, String> {
    let mut dumps = BTreeMap::new();
    let ship_db = load_file(mod_root, "ShipDb.lua", &mut dumps)?;
    let mut ships = BTreeMap::new();
    for (k, v) in records(&ship_db) {
        ships.insert(k.clone(), ship(&k, v, "ShipDb.lua", issues));
    }
    let legacy_db = load_file(mod_root, "LegacyShipDb.ttslua", &mut dumps)?;
    let mut ships_legacy = BTreeMap::new();
    for (k, v) in records(&legacy_db) {
        if !ships.contains_key(&k) {
            ships_legacy.insert(k.clone(), ship(&k, v, "LegacyShipDb.ttslua", issues));
        }
    }
    let mut pilot_map = |file: &str,
                         dumps: &mut BTreeMap<String, serde_json::Value>|
     -> Result<BTreeMap<String, ModPilotRec>, String> {
        let db = load_file(mod_root, file, dumps)?;
        let mut m = BTreeMap::new();
        for (k, v) in records(&db) {
            m.insert(k.clone(), pilot(&k, v, file, issues));
        }
        Ok(m)
    };
    let pilots_amg = pilot_map("PilotDb.lua", &mut dumps)?;
    let pilots_xwa = pilot_map("XwaPilotDb.lua", &mut dumps)?;
    let pilots_legacy = pilot_map("LegacyPilotDb.ttslua", &mut dumps)?;
    let mut upgrade_map = |file: &str,
                           dumps: &mut BTreeMap<String, serde_json::Value>|
     -> Result<BTreeMap<String, ModUpgradeRec>, String> {
        let db = load_file(mod_root, file, dumps)?;
        let mut m = BTreeMap::new();
        for (k, v) in records(&db) {
            m.insert(k.clone(), upgrade(&k, v, file, issues));
        }
        Ok(m)
    };
    let upgrades_amg = upgrade_map("UpgradeDb.lua", &mut dumps)?;
    let upgrades_xwa = upgrade_map("XwaUpgradeDb.lua", &mut dumps)?;
    let upgrades_legacy = upgrade_map("LegacyUpgradeDb.ttslua", &mut dumps)?;
    Ok(ModDb {
        ships,
        ships_legacy,
        pilots_amg,
        pilots_xwa,
        pilots_legacy,
        upgrades_amg,
        upgrades_xwa,
        upgrades_legacy,
        dumps,
    })
}
