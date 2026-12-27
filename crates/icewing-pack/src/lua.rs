//! Jednorazowe wczytanie baz modu (tabele Lua) w piaskownicy mlua.
//!
//! Każdy plik dostaje własny stan Lua bez bibliotek standardowych i puste środowisko `_ENV`.
//! Jedyne atrapy: `vector(...)` (zwraca tabelę) i `cardBackDB` (indeks zwraca znacznik
//! `cardback:<klucz>`). Odwołanie do innego globala przerywa wczytanie z czytelnym błędem.
//! Limity: pamięć i liczba instrukcji. Tylko tryb tekstowy (bez bajtkodu).

use mlua::chunk::ChunkMode;
use mlua::{HookTriggers, Lua, LuaOptions, StdLib, Value, VmState};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

const MEMORY_LIMIT: usize = 256 * 1024 * 1024;
const INSTRUCTION_LIMIT: u64 = 200_000_000;
const HOOK_STEP: u32 = 10_000;
const MAX_DEPTH: usize = 64;

/// Wartość Lua przeniesiona do Rusta. Funkcje zostają tylko jako znacznik.
#[derive(Clone, Debug, PartialEq)]
pub enum LuaVal {
    Bool(bool),
    Int(i64),
    Num(f64),
    Str(String),
    Table(BTreeMap<LuaKey, LuaVal>),
    Function,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LuaKey {
    Int(i64),
    Str(String),
}

impl LuaVal {
    pub fn as_table(&self) -> Option<&BTreeMap<LuaKey, LuaVal>> {
        match self {
            LuaVal::Table(t) => Some(t),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&LuaVal> {
        self.as_table()?.get(&LuaKey::Str(key.to_string()))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            LuaVal::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            LuaVal::Int(i) => Some(*i),
            LuaVal::Num(n) if n.fract() == 0.0 && n.abs() < 1e15 => Some(*n as i64),
            _ => None,
        }
    }

    pub fn truthy(&self) -> bool {
        !matches!(self, LuaVal::Bool(false))
    }

    /// Elementy tablicy 1..n (część sekwencyjna).
    pub fn seq(&self) -> Vec<&LuaVal> {
        let mut out = Vec::new();
        if let Some(t) = self.as_table() {
            let mut i = 1;
            while let Some(v) = t.get(&LuaKey::Int(i)) {
                out.push(v);
                i += 1;
            }
        }
        out
    }

    /// Klucze tekstowe tabeli, dla których wartość jest prawdziwa (zbiory typu `{ a = true }`).
    pub fn true_keys(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(t) = self.as_table() {
            for (k, v) in t {
                if let LuaKey::Str(s) = k
                    && v.truthy()
                {
                    out.push(s.clone());
                }
            }
        }
        out
    }

    /// Zrzut do JSON (funkcje jako `"<function>"`, klucze liczbowe jako tekst).
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::Value as J;
        match self {
            LuaVal::Bool(b) => J::Bool(*b),
            LuaVal::Int(i) => J::from(*i),
            LuaVal::Num(n) => serde_json::Number::from_f64(*n).map_or(J::Null, J::Number),
            LuaVal::Str(s) => J::String(s.clone()),
            LuaVal::Function => J::String("<function>".into()),
            LuaVal::Table(t) => {
                let mut m = serde_json::Map::new();
                for (k, v) in t {
                    let key = match k {
                        LuaKey::Int(i) => i.to_string(),
                        LuaKey::Str(s) => s.clone(),
                    };
                    m.insert(key, v.to_json());
                }
                J::Object(m)
            }
        }
    }
}

fn convert(v: &Value, depth: usize, path: &str) -> Result<Option<LuaVal>, String> {
    if depth > MAX_DEPTH {
        return Err(format!("{path}: zbyt głębokie zagnieżdżenie"));
    }
    Ok(Some(match v {
        Value::Nil => return Ok(None),
        Value::Boolean(b) => LuaVal::Bool(*b),
        Value::Integer(i) => LuaVal::Int(*i),
        Value::Number(n) => LuaVal::Num(*n),
        Value::String(s) => LuaVal::Str(
            s.to_str()
                .map_err(|_| format!("{path}: tekst nie jest UTF-8"))?
                .to_string(),
        ),
        Value::Function(_) => LuaVal::Function,
        Value::Table(t) => {
            let mut m = BTreeMap::new();
            for pair in t.pairs::<Value, Value>() {
                let (k, val) = pair.map_err(|e| format!("{path}: {e}"))?;
                let key = match &k {
                    Value::Integer(i) => LuaKey::Int(*i),
                    Value::Number(n) if n.fract() == 0.0 => LuaKey::Int(*n as i64),
                    Value::String(s) => LuaKey::Str(
                        s.to_str()
                            .map_err(|_| format!("{path}: klucz nie jest UTF-8"))?
                            .to_string(),
                    ),
                    other => {
                        return Err(format!(
                            "{path}: nieobsługiwany klucz {}",
                            other.type_name()
                        ));
                    }
                };
                let sub = match &key {
                    LuaKey::Int(i) => format!("{path}[{i}]"),
                    LuaKey::Str(s) => format!("{path}.{s}"),
                };
                if let Some(cv) = convert(&val, depth + 1, &sub)? {
                    m.insert(key, cv);
                }
            }
            LuaVal::Table(m)
        }
        other => return Err(format!("{path}: nieobsługiwany typ {}", other.type_name())),
    }))
}

/// Wczytuje plik bazy modu i zwraca tabelę zwróconą przez `return` (albo jedyny
/// globalny wpis utworzony przez plik, jeśli pliku nic nie zwraca).
pub fn load_db(name: &str, source: &str) -> Result<LuaVal, String> {
    let lua = Lua::new_with(StdLib::NONE, LuaOptions::default()).map_err(|e| e.to_string())?;
    lua.set_memory_limit(MEMORY_LIMIT)
        .map_err(|e| e.to_string())?;
    let counter = Rc::new(Cell::new(0u64));
    let c = counter.clone();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_STEP),
        move |_, _| {
            let n = c.get() + HOOK_STEP as u64;
            c.set(n);
            if n > INSTRUCTION_LIMIT {
                Err(mlua::Error::runtime("przekroczony limit instrukcji"))
            } else {
                Ok(VmState::Continue)
            }
        },
    )
    .map_err(|e| e.to_string())?;

    let env = lua.create_table().map_err(|e| e.to_string())?;
    // Atrapa `vector(x, y, z)`.
    let vector = lua
        .create_function(|lua, (x, y, z): (Value, Value, Value)| {
            let t = lua.create_table()?;
            t.set("x", x)?;
            t.set("y", y)?;
            t.set("z", z)?;
            Ok(t)
        })
        .map_err(|e| e.to_string())?;
    env.set("vector", vector).map_err(|e| e.to_string())?;
    // Atrapa `cardBackDB[klucz]` -> "cardback:<klucz>".
    let card_back = lua.create_table().map_err(|e| e.to_string())?;
    let cb_meta = lua.create_table().map_err(|e| e.to_string())?;
    let cb_index = lua
        .create_function(|_, (_t, k): (Value, String)| Ok(format!("cardback:{k}")))
        .map_err(|e| e.to_string())?;
    cb_meta
        .set("__index", cb_index)
        .map_err(|e| e.to_string())?;
    card_back
        .set_metatable(Some(cb_meta))
        .map_err(|e| e.to_string())?;
    env.set("cardBackDB", card_back)
        .map_err(|e| e.to_string())?;
    // Każdy inny brakujący global to błąd.
    let meta = lua.create_table().map_err(|e| e.to_string())?;
    let missing = lua
        .create_function(|_, (_t, k): (Value, Value)| -> mlua::Result<Value> {
            let name = match &k {
                Value::String(s) => s.to_string_lossy(),
                other => other.type_name().to_string(),
            };
            Err(mlua::Error::runtime(format!(
                "odwołanie do globala spoza atrap: {name}"
            )))
        })
        .map_err(|e| e.to_string())?;
    meta.set("__index", missing).map_err(|e| e.to_string())?;
    env.set_metatable(Some(meta)).map_err(|e| e.to_string())?;

    let ret: Value = lua
        .load(source)
        .set_name(format!("={name}"))
        .set_mode(ChunkMode::Text)
        .set_environment(env.clone())
        .eval()
        .map_err(|e| format!("{name}: {e}"))?;

    let root = match ret {
        Value::Table(_) => ret,
        Value::Nil => {
            // Plik bez `return`: bierzemy jedyny global utworzony przez plik (poza atrapami).
            let mut found = Vec::new();
            for pair in env.pairs::<String, Value>() {
                let (k, v) = pair.map_err(|e| format!("{name}: {e}"))?;
                if k != "vector" && k != "cardBackDB" && matches!(v, Value::Table(_)) {
                    found.push(v);
                }
            }
            if found.len() != 1 {
                return Err(format!(
                    "{name}: plik nic nie zwraca i ma {} tabel globalnych",
                    found.len()
                ));
            }
            found.pop().unwrap()
        }
        other => {
            return Err(format!(
                "{name}: zwraca {} zamiast tabeli",
                other.type_name()
            ));
        }
    };
    convert(&root, 0, name)?.ok_or_else(|| format!("{name}: pusty wynik"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_plain_table() {
        let v = load_db(
            "t",
            "db = {}\ndb['a'] = { name = 'A', list = { 'x', 'y' }, f = function() end, back = cardBackDB['Crew'] }\nreturn db",
        )
        .unwrap();
        let a = v.get("a").unwrap();
        assert_eq!(a.get("name").unwrap().as_str(), Some("A"));
        assert_eq!(a.get("list").unwrap().seq().len(), 2);
        assert_eq!(a.get("f"), Some(&LuaVal::Function));
        assert_eq!(a.get("back").unwrap().as_str(), Some("cardback:Crew"));
    }

    #[test]
    fn rejects_unknown_global_and_stdlib() {
        assert!(load_db("t", "return { x = os.time() }").is_err());
        assert!(load_db("t", "return { x = io }").is_err());
        assert!(load_db("t", "return { x = require('a') }").is_err());
        assert!(load_db("t", "return { x = load('return 1') }").is_err());
    }

    #[test]
    fn instruction_limit_stops_loop() {
        let e = load_db("t", "while true do end").unwrap_err();
        assert!(e.contains("limit"), "{e}");
    }

    #[test]
    fn memory_limit_stops_growth() {
        let e = load_db(
            "t",
            "local t = {} local i = 1 while true do t[i] = {i, i, i} i = i + 1 end",
        )
        .unwrap_err();
        assert!(!e.is_empty());
    }

    #[test]
    fn rejects_bytecode() {
        assert!(load_db("t", "\x1bLua").is_err());
    }
}
