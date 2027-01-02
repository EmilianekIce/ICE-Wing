//! Assemble an XWA squad locally, before either player submits a list.
//! Keep the equipment of each pilot intact, then check squad-wide restrictions
//! with the same importer used for a pasted XWS.
use super::{lists, tournaments, valid_selection};
use icewing_core::xws;
use icewing_data::{PackData, overlay::XWA_SET, squad::import};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const BUDGET: usize = 50;

pub(crate) fn factions() -> BTreeSet<&'static str> {
    lists().iter().map(|s| s.0).collect()
}

// Independent system randomness, outside match RNG.
pub(crate) fn index(n: usize) -> usize {
    let limit = u32::MAX - u32::MAX % n as u32;
    loop {
        let value = u32::from_le_bytes(icewing_net::random_bytes());
        if value < limit {
            return value as usize % n;
        }
    }
}

struct Pilot {
    cost: usize,
    loadouts: Vec<Value>,
}

struct Pool {
    pilots: Vec<Pilot>,
    obstacles: Vec<Vec<String>>,
    // ways[i][p] counts subsets of the first i pilots costing exactly p.
    // A draw needs just one row per pilot, even for thousands of lineups.
    ways: Vec<[u32; BUDGET + 1]>,
}

impl Pool {
    fn new(data: &PackData, faction: &str) -> Option<Self> {
        let points = data.points_set(None).filter(|p| p.id == XWA_SET)?;
        let mut pilots = BTreeMap::new();
        let mut obstacles = Vec::new();
        for &(_, text) in lists()
            .iter()
            .chain(tournaments())
            .filter(|s| s.0 == faction)
        {
            #[derive(serde::Deserialize)]
            struct Roster {
                pilots: Vec<Value>,
                obstacles: Vec<String>,
            }
            let roster: Roster = serde_json::from_str(text).ok()?;
            if valid_selection(&roster.obstacles) && !obstacles.contains(&roster.obstacles) {
                obstacles.push(roster.obstacles);
            }
            for mut ship in roster.pilots {
                let Some(pilot) = data.pilot(ship["id"].as_str()?) else {
                    continue;
                };
                let Some(price) = points.pilots.get(&pilot.xws) else {
                    continue;
                };
                let cost = price.cost as usize;
                if !(1..=BUDGET).contains(&cost) {
                    continue;
                }
                // Use the active points even when a source predates a points update.
                ship["points"] = json!(cost);
                let entry = pilots.entry(&pilot.xws).or_insert_with(|| Pilot {
                    cost,
                    loadouts: Vec::new(),
                });
                if !entry.loadouts.contains(&ship) {
                    entry.loadouts.push(ship);
                }
            }
        }
        Self::from_pilots(pilots.into_values().collect(), obstacles)
    }

    fn from_pilots(pilots: Vec<Pilot>, obstacles: Vec<Vec<String>>) -> Option<Self> {
        let mut row = [0u32; BUDGET + 1];
        row[0] = 1;
        let mut ways = vec![row];
        for pilot in &pilots {
            for p in (pilot.cost..=BUDGET).rev() {
                row[p] = row[p].saturating_add(row[p - pilot.cost]);
            }
            ways.push(row);
        }
        (row[BUDGET] > 0 && !obstacles.is_empty()).then_some(Self {
            pilots,
            obstacles,
            ways,
        })
    }

    fn count(&self) -> usize {
        self.ways[self.pilots.len()][BUDGET] as usize
    }

    fn lineup(&self, mut rank: usize) -> Vec<&Pilot> {
        let mut remaining = BUDGET;
        let mut ships = Vec::new();
        for (i, pilot) in self.pilots.iter().enumerate().rev() {
            let without = self.ways[i][remaining] as usize;
            if rank >= without {
                rank -= without;
                remaining -= pilot.cost;
                ships.push(pilot);
            }
        }
        ships
    }

    fn candidate(&self, faction: &str, rank: usize, pick: impl Fn(usize) -> usize) -> String {
        self.compose(faction, rank, self.lineup(rank), pick)
    }

    fn compose(
        &self,
        faction: &str,
        rank: usize,
        lineup: Vec<&Pilot>,
        pick: impl Fn(usize) -> usize,
    ) -> String {
        let points: usize = lineup.iter().map(|p| p.cost).sum();
        let pilots: Vec<_> = lineup
            .into_iter()
            .map(|p| &p.loadouts[pick(p.loadouts.len())])
            .collect();
        json!({
            "name": format!("Flight {}", rank + 1),
            "ruleset": "xwa",
            "points": points,
            "faction": faction,
            "pilots": pilots,
            "obstacles": self.obstacles[pick(self.obstacles.len())],
        })
        .to_string()
    }
}

fn lineup_ids(list: xws::SquadList) -> Vec<String> {
    let mut ids: Vec<_> = list.pilots.into_iter().map(|p| p.id).collect();
    ids.sort_unstable();
    ids
}

pub(crate) fn draw(
    data: &PackData,
    faction: Option<&str>,
    previous: &str,
) -> Result<String, String> {
    draw_for(data, faction, previous, false)
}

pub(crate) fn draw_for(
    data: &PackData,
    faction: Option<&str>,
    previous: &str,
    blitz: bool,
) -> Result<String, String> {
    let mut choices: Vec<_> = factions()
        .into_iter()
        .filter(|&f| faction.is_none_or(|selected| selected == f))
        .collect();
    let previous = xws::parse(previous)
        .ok()
        .map(lineup_ids)
        .unwrap_or_default();
    // Choose the faction first so that a larger catalog gives no advantage.
    // Bound retries even when a new card pack invalidates old loadouts.
    while !choices.is_empty() {
        let f = choices.swap_remove(index(choices.len()));
        let Some(pool) = Pool::new(data, f) else {
            continue;
        };
        let mut pairs = Vec::new();
        if blitz {
            for (i, a) in pool.pilots.iter().enumerate() {
                for b in &pool.pilots[..i] {
                    if a.cost + b.cost == 25 {
                        pairs.push([a, b]);
                    }
                }
            }
            if pairs.is_empty() {
                continue;
            }
        }
        for _ in 0..32 {
            let text = if blitz {
                let rank = index(pairs.len());
                pool.compose(f, rank, pairs[rank].to_vec(), index)
            } else {
                pool.candidate(f, index(pool.count()), index)
            };
            if let Ok((list, resolved)) = import(&text, data, None)
                && resolved.squad.points as usize == if blitz { 25 } else { BUDGET }
                && resolved.warnings.is_empty()
                && lineup_ids(list) != previous
            {
                return Ok(text);
            }
        }
    }
    if blitz {
        return Err(
            "No new Blitzwing pair found. Try another faction or paste a 25-point list.".into(),
        );
    }
    Err(
        "Could not build a new 50-point squad with these cards. Try another faction or draw again."
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn every_exact_lineup_has_one_rank_even_for_equal_costs() {
        let pool = |prices: &[usize]| {
            let pilots = prices
                .iter()
                .enumerate()
                .map(|(i, &cost)| Pilot {
                    cost,
                    loadouts: vec![json!(i)],
                })
                .collect();
            Pool::from_pilots(pilots, vec![vec![]])
        };
        assert!(pool(&[10, 15, 20]).is_none());
        let roster = pool(&[10, 15, 15, 20, 25]).unwrap();
        // 10 + 15 + 25 (two choices of pilot) or 15 + 15 + 20.
        assert_eq!(roster.count(), 3);
        let mut distinct = BTreeSet::new();
        for i in 0..roster.count() {
            let ships = roster.lineup(i);
            assert_eq!(ships.iter().map(|s| s.cost).sum::<usize>(), BUDGET);
            let ids: Vec<_> = ships
                .iter()
                .map(|p| p.loadouts[0].as_u64().unwrap())
                .collect();
            assert!(distinct.insert(ids));
        }
        assert_eq!(
            distinct,
            BTreeSet::from([vec![4, 1, 0], vec![4, 2, 0], vec![3, 2, 1]])
        );
    }

    #[test]
    fn incomplete_card_pack_never_returns_a_partial_squad() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../icewing-data/tests/fixtures/pack");
        let data = PackData::load(&path).unwrap();
        assert_eq!(factions().len(), 7);
        assert!(draw(&data, None, "").is_err());
        assert!(draw(&data, Some("rebelalliance"), "").is_err());
    }

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to XWA 50P-2.2"]
    fn five_hundred_distinct_full_point_lineups_per_faction() {
        let data = PackData::load(&PathBuf::from(
            std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap(),
        ))
        .unwrap();
        for faction in factions() {
            let pool = Pool::new(&data, faction).unwrap();
            let mut lineups = BTreeSet::new();
            // Enumerate distinct sets of pilots. Reordered ships, different
            // equipment and obstacles don't count as additional lineups.
            for rank in 0..pool.count() {
                let text = pool.candidate(faction, rank, |_| 0);
                let (list, resolved) = import(&text, &data, None).unwrap();
                if !resolved.warnings.is_empty() {
                    continue;
                }
                assert!(valid_selection(&list.obstacles));
                assert_eq!(resolved.squad.points, 50);
                assert_eq!(resolved.squad.faction, faction);
                assert!(icewing_data::squad::matches_pack(&resolved.squad, &data));
                assert!(lineups.insert(lineup_ids(list)));
                if lineups.len() == 500 {
                    break;
                }
            }
            assert_eq!(lineups.len(), 500, "{faction}");
            let mut previous = String::new();
            for _ in 0..20 {
                let text = draw(&data, Some(faction), &previous).unwrap();
                let (list, resolved) = import(&text, &data, None).unwrap();
                assert_eq!(list.faction, faction);
                assert_eq!(resolved.squad.points, 50);
                assert!(resolved.warnings.is_empty());
                assert_ne!(
                    xws::parse(&previous).ok().map(lineup_ids),
                    Some(lineup_ids(list))
                );
                previous = text;
            }
        }
    }
}
