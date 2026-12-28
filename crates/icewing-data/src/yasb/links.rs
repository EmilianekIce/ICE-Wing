//! Permalinki YASB 2.5. Czytamy wyłącznie parametry adresu i lokalne dane kart.
//! Numery pilotów i ulepszeń dotyczą tej samej migawki, z której powstały aliasy XWS.
//! Format: raithos/xwing, coffeescripts/system/xwing.coffee (serialize, toSerialized).

use std::collections::BTreeMap;

use icewing_core::squad::{MAX_SQUAD_SHIPS, MAX_UPGRADES};
use icewing_core::xws::{Resolved, SquadList};
use serde_json::{Value, json};

use super::canonicalize;
use crate::PackData;

const MAX_LINK_BYTES: usize = 16 * 1024;
const INVALID: &str = "Incomplete YASB link. Copy the full squad URL from yasb.app or paste XWS.";

struct Pilot {
    id: String,
    ship: String,
    fixed: Vec<String>,
}

struct Upgrade {
    id: String,
    slot: String,
    name: String,
}

pub struct LinkIndex {
    pilots: BTreeMap<i64, Pilot>,
    upgrades: BTreeMap<i64, Upgrade>,
}

/// XWS może zawierać link w polu vendor. O wyborze formatu decyduje początek tekstu.
pub fn looks_like_link(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    [
        "https://",
        "http://",
        "yasb.app",
        "www.yasb.app",
        "raithos.github.io",
    ]
    .iter()
    .any(|s| {
        text.get(..s.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(s))
    })
}

#[derive(Default)]
struct Link {
    faction: String,
    squad: String,
    name: String,
    obstacles: String,
}

impl Link {
    fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_LINK_BYTES {
            return Err("YASB link too long. Paste the XWS export instead.".into());
        }
        let text = text.trim_start_matches('\u{feff}').trim();
        let (base, query) = text
            .split('#')
            .next()
            .unwrap_or_default()
            .split_once('?')
            .ok_or(INVALID)?;
        let base = base.to_ascii_lowercase();
        let address = base
            .strip_prefix("https://")
            .or_else(|| base.strip_prefix("http://"))
            .unwrap_or(&base);
        let (host, path) = address.split_once('/').unwrap_or((address, ""));
        if !matches!(host, "yasb.app" | "www.yasb.app" | "raithos.github.io")
            || !matches!(path, "" | "index.html")
        {
            return Err("Unsupported link. Paste a yasb.app squad link or XWS JSON.".into());
        }
        let mut link = Self::default();
        let mut seen = Vec::new();
        for (key, value) in form_urlencoded::parse(query.as_bytes()) {
            let field = match key.as_ref() {
                "f" => &mut link.faction,
                "d" => &mut link.squad,
                "sn" => &mut link.name,
                "obs" => &mut link.obstacles,
                _ => continue,
            };
            if seen.contains(&key) || value.contains('\u{fffd}') {
                return Err(INVALID.into());
            }
            seen.push(key);
            *field = value.into_owned();
        }
        link.faction = canonicalize(&link.faction);
        if link.faction.is_empty() || link.squad.is_empty() {
            return Err(INVALID.into());
        }
        Ok(link)
    }
}

fn number(s: &str) -> Result<i64, String> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALID.into());
    }
    s.parse().map_err(|_| INVALID.into())
}

impl LinkIndex {
    pub fn from_sources(common: &str, en: &str) -> Result<Self, String> {
        let cards = super::parse(common, en)?;
        let pilots = cards
            .pilots
            .into_iter()
            .map(|p| {
                (
                    p.id,
                    Pilot {
                        id: p.xws,
                        ship: canonicalize(&p.ship),
                        fixed: p.upgrades,
                    },
                )
            })
            .collect();
        let upgrades = cards
            .upgrades
            .into_iter()
            .map(|u| {
                let slot = match u.slot.as_str() {
                    "Force" => "force-power".into(),
                    "Tactical Relay" => "tactical-relay".into(),
                    other => canonicalize(other),
                };
                (
                    u.id,
                    Upgrade {
                        id: u.xws,
                        slot,
                        name: u.name,
                    },
                )
            })
            .collect();
        Ok(Self { pilots, upgrades })
    }

    fn pilot(&self, encoded: &str) -> Result<Value, String> {
        let (pilot, slots) = encoded.split_once('X').ok_or(INVALID)?;
        let id = number(pilot)?;
        let pilot = self
            .pilots
            .get(&id)
            .ok_or_else(|| format!("Unknown YASB pilot #{id}. Update card data or paste XWS."))?;
        let mut upgrades: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        // Konwerter XWS w YASB może dopisać puste końcowe pole X.
        let slots = slots.strip_suffix('X').unwrap_or(slots);
        for (i, code) in slots.split('W').filter(|s| !s.is_empty()).enumerate() {
            if i >= MAX_UPGRADES {
                return Err(format!("Too many upgrades for {}.", pilot.id));
            }
            let id = number(code)?;
            let card = self.upgrades.get(&id).ok_or_else(|| {
                format!("Unknown YASB upgrade #{id}. Update card data or paste XWS.")
            })?;
            // Stałe wyposażenie wczytuje resolver pilota, tak jak przy eksporcie XWS.
            if pilot.fixed.is_empty() {
                upgrades.entry(&card.slot).or_default().push(&card.id);
            } else if !pilot.fixed.contains(&card.name) {
                return Err(format!(
                    "Upgrade #{id} does not match the fixed loadout of {}. Check the link or paste XWS.",
                    pilot.id
                ));
            }
        }
        Ok(json!({"id": pilot.id, "ship": pilot.ship, "upgrades": upgrades}))
    }

    /// Limit punktów w URL to ustawienie kreatora. Koszt liczy ten sam kod co dla XWS.
    pub fn import(
        &self,
        text: &str,
        data: &PackData,
        set: Option<&str>,
    ) -> Result<(SquadList, Resolved), String> {
        let link = Link::parse(text)?;
        let mut fields = link.squad.splitn(4, 'Z');
        let version = fields.next().ok_or(INVALID)?;
        if !matches!(version, "v9" | "v10") {
            return Err("Unsupported YASB version. Paste a v10 squad link or XWS.".into());
        }
        let mode = fields.next().ok_or(INVALID)?;
        if !matches!(mode, "s" | "h" | "b") {
            return Err("Unsupported YASB game type. Use a standard squad link or XWS.".into());
        }
        number(fields.next().ok_or(INVALID)?)?;
        let ships = fields.next().ok_or(INVALID)?;
        let mut pilots = Vec::new();
        for encoded in ships.strip_suffix('Y').unwrap_or(ships).split('Y') {
            if pilots.len() == MAX_SQUAD_SHIPS {
                return Err(format!(
                    "Too many ships in this link (maximum {MAX_SQUAD_SHIPS})."
                ));
            }
            pilots.push(self.pilot(encoded)?);
        }
        let obstacles: Vec<_> = link
            .obstacles
            .split(',')
            .filter(|s| !s.is_empty())
            .collect();
        let xws = json!({
            "name": link.name, "faction": link.faction, "pilots": pilots, "obstacles": obstacles,
            "vendor": {"yasb": {"builder": "YASB"}}
        });
        let (list, mut resolved) =
            crate::squad::import(&xws.to_string(), data, set).map_err(|e| e.to_string())?;
        if version != "v10" || mode != "s" {
            resolved.warnings.push("This link uses a different YASB format. Check the squad against the selected points and rules.".into());
        }
        Ok((list, resolved))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_squad_url_is_a_link() {
        let raw = "  HTTPS://YASB.APP/?sn=%C5%BB%C3%B3%C5%82%C4%87+%26+A%2BB&f=Scum+and+Villainy&d=v10ZsZ50Z0X#ignore ";
        assert!(looks_like_link(raw));
        let link = Link::parse(raw).unwrap();
        assert_eq!(link.name, "Żółć & A+B");
        assert_eq!(link.faction, "scumandvillainy");
        assert_eq!(link.squad, "v10ZsZ50Z0X");
        assert!(!looks_like_link(
            r#"{"vendor":{"yasb":{"link":"https://yasb.app/"}}}"#
        ));
        for url in [
            "https://yasb.app.example/?f=A&d=1",
            "https://yasb.app@other.org/?f=A&d=1",
            "https://yasb.app/?d=1",
            "https://yasb.app/?f=A&d=1&d=2",
            "https://yasb.app/?f=A&d=1&sn=%FF",
        ] {
            assert!(Link::parse(url).is_err());
        }
        assert!(Link::parse(&"a".repeat(MAX_LINK_BYTES + 1)).is_err());
    }
}
