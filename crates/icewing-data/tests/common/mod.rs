use icewing_core::squad::Squad;
use icewing_data::{PackData, Pilot};

/// Każde pojedyncze dodatkowe ulepszenie dozwolone przez importer XWA
/// w izolacji. Pozostawiamy tylko uwagi o punktach i liczebności całej listy.
pub fn with_one_more<'a>(
    data: &'a PackData,
    p: &'a Pilot,
    base: serde_json::Value,
) -> impl Iterator<Item = Squad> + 'a {
    let points = data.points_set(None).unwrap();
    let fixed = p.standard_loadout.is_some()
        || points
            .pilots
            .get(&p.xws)
            .is_some_and(|cost| cost.standard_loadout.is_some());
    let mut input = serde_json::json!({
        "faction": p.faction,
        "obstacles": ["coreasteroid0","coreasteroid1","coreasteroid2"],
        "pilots": [{"id": p.xws, "ship": p.ship}]
    });
    points
        .upgrades
        .keys()
        .take_while(move |_| !fixed)
        .filter_map(move |id| {
            let u = data.upgrade(id)?;
            let mut upgrades = base.clone();
            let slot = &mut upgrades[u.slot.to_lowercase()];
            if slot.is_null() {
                *slot = serde_json::json!([]);
            }
            slot.as_array_mut().unwrap().push(serde_json::json!(id));
            input["pilots"][0]["upgrades"] = upgrades;
            let (_, resolved) = icewing_data::squad::import(&input.to_string(), data, None)
                .unwrap_or_else(|e| panic!("{} + {id}: {e:?}", p.xws));
            if resolved.warnings.iter().any(|w| {
                !w.starts_with("XWA Standard requires 46")
                    && !w.starts_with("XWA Standard requires 3–8")
            }) {
                return None;
            }
            assert!(
                icewing_data::squad::matches_pack(&resolved.squad, data),
                "{} + {id}",
                p.xws
            );
            assert!(
                resolved.squad.ships[0]
                    .upgrades
                    .iter()
                    .any(|v| &v.card.xws == id),
                "{} + {id}",
                p.xws
            );
            Some(resolved.squad)
        })
}
