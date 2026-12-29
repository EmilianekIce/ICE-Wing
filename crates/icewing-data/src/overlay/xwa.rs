//! Łączenie danych o budowie eskadry XWA i uzupełnienia z kart.

use super::{OverlayReport, Target, slot_name};
use crate::{Grant, GrantValue, PackData, Restriction, Upgrade, UpgradeSide, yasb};
use std::collections::BTreeMap;

/// Brak limitu ma w danych dwa równoważne zapisy: 0 i brak pola.
pub(super) fn update_limit(cur: &mut Option<i32>, limit: Option<i32>) {
    if cur.unwrap_or(0) != limit.unwrap_or(0) {
        *cur = limit;
    }
}

/// Lista YASB odwołuje się do pełnych nazw (włącznie z wydaniem), więc np.
/// Han Solo (AaD) dostaje swoją wersję Chewbacci. Nie łączymy części listy
/// z innym wydaniem, jeśli któregoś z wpisów nie udało się rozwiązać.
pub(super) fn fill_loadouts(
    base: &PackData,
    y: &yasb::Cards,
    targets: &[Target],
    out: &mut PackData,
    rep: &mut OverlayReport,
) {
    let by_name: BTreeMap<_, _> = targets
        .iter()
        .map(|t| (&y.upgrades[t.yi].name, &t.key))
        .collect();
    for pilot in y.pilots.iter().filter(|p| !p.upgrades.is_empty()) {
        let key = base.pilot(&pilot.xws).map_or(&pilot.xws, |p| &p.xws);
        let Ok(i) = out.pilots.binary_search_by(|p| p.xws.cmp(key)) else {
            continue;
        };
        let rec = &mut out.pilots[i];
        let entries = pilot
            .upgrades
            .iter()
            .map(|name| by_name.get(name).map(|key| (*key).clone()))
            .collect::<Option<Vec<_>>>();
        if let Some(keys) = entries {
            if let Some(existing) = &mut rec.standard_loadout {
                // Zachowaj kolejność bazy (indeksy kart w logu). Dwa wydania
                // wskazywały inną wersję karty niż wydruk i lista YASB.
                let (old, new) = match key.as_str() {
                    "jekporkins-swz106" => ("r5d8-battleofyavin", "r5d8"),
                    "biggsdarklighter-battleofyavin" => ("selfless", "selfless-talent"),
                    _ => continue,
                };
                let Some(i) = existing.iter().position(|k| k == old) else {
                    continue;
                };
                if !keys.iter().any(|k| k == new) {
                    continue;
                }
                existing[i] = new.into();
            } else {
                rec.standard_loadout = Some(keys);
            }
            rep.changed_pilots.push(key.clone());
        } else {
            for name in pilot.upgrades.iter().filter(|n| !by_name.contains_key(n)) {
                rep.skipped_fields
                    .push(format!("pilot {key}: nierozpoznane wyposażenie {name:?}"));
            }
        }
    }
}

pub(super) fn merge_upgrade(
    rec: &mut Upgrade,
    yu: &yasb::Upgrade,
    ship_map: &BTreeMap<String, String>,
) {
    if !yu.factions.is_empty() && !rec.restrictions.iter().any(|r| !r.factions.is_empty()) {
        rec.restrictions.push(Restriction {
            factions: yu.factions.clone(),
            ..Default::default()
        });
    }
    if !yu.ships.is_empty()
        && let Some(ships) = yu
            .ships
            .iter()
            .map(|name| ship_map.get(name).cloned())
            .collect::<Option<Vec<_>>>()
    {
        // Nowsza karta może rozszerzać ograniczenie (np. MGK-300).
        if let Some(r) = rec.restrictions.iter_mut().find(|r| !r.ships.is_empty()) {
            r.ships = ships;
        } else {
            rec.restrictions.push(Restriction {
                ships,
                ..Default::default()
            });
        }
    }
    for r in &yu.restrictions {
        if let Some(action) = &r.action
            && let Some(base) = rec
                .restrictions
                .iter_mut()
                .filter_map(|r| r.action.as_mut())
                .find(|a| a.kind == action.kind)
        {
            // XWA 50P 2.2, s. 41 i 48. W bazie te dwie karty wymagały
            // białego symbolu. Advanced SLAM i Energy-Shell nadal go wymagają.
            if matches!(
                rec.xws.as_str(),
                "synchronizedconsole" | "electroprotonbomb"
            ) {
                base.difficulty = action.difficulty;
            }
            continue;
        }
        if !r.force_side.is_empty() {
            // Roiling Anger. Strona Mocy była błędnie zakodowana jako
            // słowo kluczowe. Nie usuwaj przy tym pozostałych wymagań.
            rec.restrictions.retain_mut(|old| {
                if matches!(old.keywords.as_slice(), [k] if k == "Dark Side" || k == "Light Side") {
                    old.keywords.clear();
                    return old != &Restriction::default();
                }
                true
            });
        }
        if !rec.restrictions.contains(r) {
            rec.restrictions.push(r.clone());
        }
    }
    let Some(side) = rec.sides.first_mut() else {
        return;
    };
    if !yu.additional_slots.is_empty() && rec.xws != "lapizcutter-specialoperatives" {
        side.slots = std::iter::once(rec.slot.clone())
            .chain(yu.additional_slots.iter().map(|s| slot_name(s)))
            .collect();
    }
    // Oznaczenia z kart, w tym Special Operatives (s. 3, 6, 10, 13). W YASB te
    // zmiany bywają ukryte w funkcjach modifier_func, których nie wykonujemy.
    let commands: &[&str] = match rec.xws.as_str() {
        // Gauntlet zajmuje Title i Modification. W bazie Crew ma odwrotny
        // znak niż na karcie i w confersAddons YASB (id 447).
        "gauntlet" => {
            side.grants.retain(|g| {
                !(g.kind == "slot" && matches!(&g.value, GrantValue::Name(s) if s == "Crew"))
            });
            side.grants.push(Grant {
                kind: "slot".into(),
                value: GrantValue::Name("Crew".into()),
                amount: Some(1),
                arc: None,
            });
            return;
        }
        // Zmiana łuku broni podstawowej, a nie osobna broń w zasięgu 1–3.
        "vectoredcannonsrz1" => {
            side.attack = None;
            return;
        }
        "lapizcutter-specialoperatives" => {
            side.ability
                .get_or_insert_with(|| "Add [Crew] slot. Remove [Tactical Relay] slot.".into());
            for (slot, amount) in [("Crew", 1), ("Tactical Relay", -1)] {
                let grant = Grant {
                    kind: "slot".into(),
                    value: GrantValue::Name(slot.into()),
                    amount: Some(amount),
                    arc: None,
                };
                if !side.grants.contains(&grant) {
                    side.grants.push(grant);
                }
            }
            &["Jam"]
        }
        "themarauder-specialoperatives" => &["Focus", "R-> Reinforce"],
        "defenseassistmgk300-specialoperatives" => &["Calculate", "Reinforce", "> Calculate"],
        "burstlaserturret-legendsandrelics" | "dorsalturret-turret" => &["Rotate Arc"],
        "thrawn-legendsandrelics" => &["R-Jam"],
        "zoriibliss-legendsandrelics" => &["Jam"],
        "r7t1-legendsandrelics" => &["Lock", "R-> Boost"],
        // Sabine Wren z Trials of the Darksaber. Klucz bazy kończy się
        // na -crew, ale na karcie i w YASB #422 są Command + Crew.
        "sabinewren-crew" if yu.xws == "sabinewren-command" => {
            rec.slot = "Command".into();
            side.kind = rec.slot.clone();
            side.slots = vec!["Command".into(), "Crew".into()];
            &["R-Coordinate"]
        }
        "initforthemoney" => {
            if let Some((front, back)) = side
                .ability
                .as_deref()
                .and_then(|s| s.strip_prefix("In It For The Money:"))
                .and_then(|s| s.split_once("In It For Your Rebellion:"))
            {
                let mut other = side.clone();
                other.title = "In It For Your Rebellion".into();
                other.ability = Some(back.trim().to_string());
                side.ability = Some(front.trim().to_string());
                rec.dual = true;
                rec.sides = vec![side.clone(), other];
            }
            return;
        }
        "powerdiverted-specialoperatives" => {
            if let Some(other) = power_diverted(side) {
                rec.dual = true;
                rec.sides = vec![side.clone(), other];
            }
            return;
        }
        _ => return,
    };
    let (actions, _) = yasb::actions(&commands.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    for action in actions {
        if !side.actions.contains(&action) {
            side.actions.push(action);
        }
    }
}

/// Obie strony w YASB mają wspólny tekst. Obsługujemy też literówkę w 59e296d4.
fn power_diverted(side: &mut UpgradeSide) -> Option<UpgradeSide> {
    let text = side.ability.as_ref()?;
    let rest = text.strip_prefix("Turrets:")?;
    let (turrets, ordnance) = rest
        .split_once("Ordnance:")
        .or_else(|| rest.split_once("Ordinance:"))?;
    let mut other = side.clone();
    other.title = "Power Diverted: Ordnance".into();
    other.ability = Some(ordnance.trim().to_string());
    side.title = "Power Diverted: Turrets".into();
    side.ability = Some(turrets.trim().to_string());
    Some(other)
}
