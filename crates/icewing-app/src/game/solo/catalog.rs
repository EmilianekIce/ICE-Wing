//! Original 50-point practice squads for XWA 50P-2.2.
//! Keep raw XWS so each list is resolved against the player's active pack.
pub(super) const LISTS: &[(&str, &str)] = &[
    (
        "rebelalliance",
        include_str!("../../../../../docs/scripts/solo/practice/b-wing-hammer.json"),
    ),
    (
        "rebelalliance",
        include_str!("../../../../../docs/scripts/solo/practice/falcon-escort.json"),
    ),
    (
        "rebelalliance",
        include_str!("../../../../../docs/scripts/solo/practice/y-wing-salvo.json"),
    ),
    (
        "rebelalliance",
        include_str!("../../../../../docs/scripts/solo/practice/high-command.json"),
    ),
    (
        "galacticempire",
        include_str!("../../../../../docs/scripts/solo/practice/defender-aces.json"),
    ),
    (
        "galacticempire",
        include_str!("../../../../../docs/scripts/solo/practice/advanced-wing.json"),
    ),
    (
        "galacticempire",
        include_str!("../../../../../docs/scripts/solo/practice/bombers-in-formation.json"),
    ),
    (
        "galacticempire",
        include_str!("../../../../../docs/scripts/solo/practice/eight-tie-swarm.json"),
    ),
    (
        "scumandvillainy",
        include_str!("../../../../../docs/scripts/solo/practice/fang-ambush.json"),
    ),
    (
        "scumandvillainy",
        include_str!("../../../../../docs/scripts/solo/practice/firespray-pursuit.json"),
    ),
    (
        "scumandvillainy",
        include_str!("../../../../../docs/scripts/solo/practice/rogue-cannon-flight.json"),
    ),
    (
        "scumandvillainy",
        include_str!("../../../../../docs/scripts/solo/practice/contract-killers.json"),
    ),
    (
        "resistance",
        include_str!("../../../../../docs/scripts/solo/practice/talon-patrol.json"),
    ),
    (
        "resistance",
        include_str!("../../../../../docs/scripts/solo/practice/scavenger-escort.json"),
    ),
    (
        "resistance",
        include_str!("../../../../../docs/scripts/solo/practice/heavy-cover.json"),
    ),
    (
        "resistance",
        include_str!("../../../../../docs/scripts/solo/practice/six-a-wings.json"),
    ),
    (
        "firstorder",
        include_str!("../../../../../docs/scripts/solo/practice/first-order-spearhead.json"),
    ),
    (
        "firstorder",
        include_str!("../../../../../docs/scripts/solo/practice/special-forces.json"),
    ),
    (
        "firstorder",
        include_str!("../../../../../docs/scripts/solo/practice/silencer-attack.json"),
    ),
    (
        "firstorder",
        include_str!("../../../../../docs/scripts/solo/practice/cadet-screen.json"),
    ),
    (
        "galacticrepublic",
        include_str!("../../../../../docs/scripts/solo/practice/jedi-and-clones.json"),
    ),
    (
        "galacticrepublic",
        include_str!("../../../../../docs/scripts/solo/practice/arc-broadside.json"),
    ),
    (
        "galacticrepublic",
        include_str!("../../../../../docs/scripts/solo/practice/naboo-guard.json"),
    ),
    (
        "galacticrepublic",
        include_str!("../../../../../docs/scripts/solo/practice/jedi-crossfire.json"),
    ),
    (
        "separatistalliance",
        include_str!("../../../../../docs/scripts/solo/practice/vulture-swarm.json"),
    ),
    (
        "separatistalliance",
        include_str!("../../../../../docs/scripts/solo/practice/sith-pursuit.json"),
    ),
    (
        "separatistalliance",
        include_str!("../../../../../docs/scripts/solo/practice/magnaguard.json"),
    ),
    (
        "separatistalliance",
        include_str!("../../../../../docs/scripts/solo/practice/droid-gunships.json"),
    ),
];

#[cfg(test)]
mod tests {
    use super::LISTS;
    use icewing_core::{rules::obstacle, xws};
    use icewing_data::{PackData, squad};
    use std::{
        collections::{BTreeMap, BTreeSet},
        path::PathBuf,
    };

    #[test]
    fn practice_rosters_cover_every_faction_with_distinct_squads() {
        let mut counts = BTreeMap::<_, usize>::new();
        let mut names = BTreeSet::new();
        let mut lineups = BTreeSet::new();
        for &(faction, json) in LISTS {
            let list = xws::parse(json).unwrap();
            assert_eq!(list.faction, faction);
            *counts.entry(faction).or_default() += 1;
            assert!(obstacle::valid_selection(&list.obstacles), "{}", list.name);
            assert_eq!(list.points, Some(50));
            assert_eq!(
                list.pilots.iter().map(|p| p.points.unwrap()).sum::<i64>(),
                50,
                "{}",
                list.name
            );
            assert!(list.pilots.iter().any(|p| !p.upgrades.is_empty()));
            let mut pilots: Vec<_> = list.pilots.into_iter().map(|p| p.id).collect();
            pilots.sort_unstable();
            assert!(lineups.insert(pilots), "Duplicate lineup in {}", list.name);
            assert!(!list.name.is_empty() && names.insert(list.name));
        }
        assert_eq!(counts.len(), 7);
        assert!(counts.values().all(|&n| n >= 4));
    }

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to XWA 50P-2.2"]
    fn practice_rosters_match_the_pack_without_squad_building_warnings() {
        let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
        let data = PackData::load(&dir).unwrap();
        for &(faction, json) in LISTS {
            let (list, resolved) = squad::import(json, &data, None).unwrap();
            assert!(
                resolved.warnings.is_empty(),
                "{}: {:?}",
                list.name,
                resolved.warnings
            );
            assert_eq!(resolved.squad.faction, faction);
            assert_eq!(resolved.squad.points, 50, "{}", list.name);
            assert!(squad::matches_pack(&resolved.squad, &data), "{}", list.name);
        }
    }
}
