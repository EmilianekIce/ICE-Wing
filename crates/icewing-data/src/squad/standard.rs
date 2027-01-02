//! Uwagi do listy, bez zmian stanu gry. Źródła: XWA Squad Building Appendix 50P,
//! Points Document 2.2 i addendum z 20.12.2026, RR 1.4.6 (Limited, Solitary,
//! Standardized, Upgrade Cards). Liczymy karty po rozwiązaniu aliasów i dodaniu
//! stałego wyposażenia. Pole legal.standard w starych danych dotyczy także AMG,
//! więc np. o dopuszczeniu E-winga w XWA nie można rozstrzygać na jego podstawie.

use std::collections::{BTreeMap, BTreeSet};

use icewing_core::squad::{ShipCard, Squad};
use icewing_core::xws::SquadList;

use crate::PackData;
use crate::schema::{Action, Difficulty, GrantValue, Pilot, PointsSet, Restriction, Ship, Upgrade};

pub(super) fn check(
    data: &PackData,
    points: &PointsSet,
    list: &SquadList,
    squad: &Squad,
    warnings: &mut Vec<String>,
) {
    let blitz = squad.points == 25 && squad.ships.len() == 2;
    if !blitz && !(46..=50).contains(&squad.points) {
        warnings.push(format!(
            "XWA Standard requires 46–50 squad points ({} submitted).",
            squad.points
        ));
    }
    if !blitz && !(3..=8).contains(&squad.ships.len()) {
        warnings.push(format!(
            "XWA Standard requires 3–8 ships ({} submitted).",
            squad.ships.len()
        ));
    }
    if list.obstacles.len() != 3 || list.obstacles.iter().collect::<BTreeSet<_>>().len() != 3 {
        warnings.push("XWA Standard requires three different obstacles.".into());
    }
    for xws in &list.obstacles {
        if icewing_core::geometry::obstacle::lookup(xws).is_none() {
            warnings.push(format!(
                "Unknown obstacle {xws}. Choose a replacement during setup."
            ));
        }
    }
    // LBN podaje tu wersję formatu XWS. Tylko YASB używa numerów wydania 50P.
    if let Some(version) = &list.version
        && version.starts_with("50P")
        && points.revision.starts_with("50P")
        && super::canonicalize(version) != super::canonicalize(&points.revision)
    {
        warnings.push(format!(
            "The list uses {version}. Points and restrictions use {}.",
            points.revision
        ));
    }
    let mut limits = Limits::default();
    for (ship, source) in squad.ships.iter().zip(&list.pilots) {
        let Some(pilot) = data.pilot(&ship.pilot.xws) else {
            continue;
        };
        let Some(chassis) = data.ship(&ship.ship.xws) else {
            continue;
        };
        let pp = points.pilots.get(&pilot.xws);
        let fixed =
            pilot.standard_loadout.is_some() || pp.is_some_and(|p| p.standard_loadout.is_some());
        limits.count(&pilot.name, pilot.limited);
        if let Some(cost) = source.points
            && cost != i64::from(ship.points)
        {
            warnings.push(format!(
                "{} costs {} squad points ({} in the list).",
                pilot.name, ship.points, cost
            ));
        }
        // Rdzeń sprawdza dodatnie limity dla wszystkich formatów. W XWA również
        // jawne LV 0 jest limitem, a nie brakiem danych.
        if pp.is_some_and(|p| p.loadout == Some(0)) && ship.upgrade_points() > 0 {
            warnings.push(format!("{} has no loadout points.", pilot.name));
        }
        let upgrades: Vec<_> = ship
            .upgrades
            .iter()
            .filter_map(|u| data.upgrade(&u.card.xws))
            .collect();
        let ctx = Equipped {
            data,
            squad,
            pilot,
            chassis,
            ship,
            upgrades: &upgrades,
        };
        let mut equipped = BTreeSet::new();
        for u in &upgrades {
            limits.count(&u.name, u.limited);
            if u.restrictions.iter().any(|r| r.solitary == Some(true)) {
                *limits.solitary.entry(&u.slot).or_default() += 1;
            }
            if fixed {
                // Stałe wyposażenie jest wydrukowane na pilocie. Dodatkowe
                // karty już zgłasza xws::resolve.
                continue;
            }
            if !equipped.insert(u.name.to_lowercase()) {
                warnings.push(format!(
                    "{} has more than one copy of {}.",
                    pilot.name, u.name
                ));
            }
            if u.standard_loadout_only {
                warnings.push(format!("{} is for standard loadouts only.", u.name));
            } else if !points.upgrades.contains_key(&u.xws) {
                warnings.push(format!("No XWA loadout cost for {}.", u.name));
            }
            if !ignores_standardized(pilot)
                && u.restrictions.iter().any(|r| r.standardized == Some(true))
            {
                limits.standardized.insert((&pilot.ship, &u.xws));
            }
            for r in &u.restrictions {
                if let Some(reason) = ctx.unmet(u, r) {
                    warnings.push(format!("{} cannot equip {}. {reason}", pilot.name, u.name));
                }
            }
        }
        if !fixed {
            check_slots(pilot, &upgrades, warnings);
        }
    }
    limits.report(data, points, squad, warnings);
}

/// Limit karty obowiązuje wspólnie dla pilotów i ulepszeń o tej samej nazwie.
/// Restricted z tabeli punktów obejmuje też warianty ze stałego wyposażenia,
/// nawet jeśli np. druga wersja Seeker Missiles nie ma własnego wiersza w tabeli.
#[derive(Default)]
struct Limits<'a> {
    counts: BTreeMap<String, usize>,
    caps: BTreeMap<String, (&'a str, usize)>,
    solitary: BTreeMap<&'a str, usize>,
    standardized: BTreeSet<(&'a str, &'a str)>,
}

impl<'a> Limits<'a> {
    fn count(&mut self, name: &'a str, limited: i32) {
        *self.counts.entry(name.to_lowercase()).or_default() += 1;
        self.cap(name, limited);
    }

    fn cap(&mut self, name: &'a str, limit: i32) {
        if limit > 0 {
            let cap = self
                .caps
                .entry(name.to_lowercase())
                .or_insert((name, limit as usize));
            cap.1 = cap.1.min(limit as usize);
        }
    }

    fn report(
        mut self,
        data: &'a PackData,
        points: &PointsSet,
        squad: &Squad,
        warnings: &mut Vec<String>,
    ) {
        for (key, p) in &points.pilots {
            if let Some(n) = p.restricted.filter(|n| *n > 0)
                && let Some(pilot) = data.pilot(key)
            {
                self.cap(&pilot.name, n);
            }
        }
        for (key, p) in &points.upgrades {
            if let Some(n) = p.restricted.filter(|n| *n > 0)
                && let Some(u) = data.upgrade(key)
            {
                self.cap(&u.name, n);
            }
        }
        for (key, (name, max)) in self.caps {
            if let Some(&n) = self.counts.get(&key)
                && n > max
            {
                warnings.push(format!("{name} appears {n} times (squad limit {max})."));
            }
        }
        for (slot, n) in self.solitary {
            if n > 1 {
                warnings.push(format!(
                    "Only one solitary {slot} upgrade is allowed ({n} equipped)."
                ));
            }
        }
        for (chassis, key) in self.standardized {
            let Some(u) = data.upgrade(key) else { continue };
            for other in &squad.ships {
                if other.ship.xws != chassis || other.upgrades.iter().any(|x| x.card.xws == key) {
                    continue;
                }
                let Some(p) = data.pilot(&other.pilot.xws) else {
                    continue;
                };
                if !ignores_standardized(p)
                    && p.standard_loadout.is_none()
                    && !points
                        .pilots
                        .get(&p.xws)
                        .is_some_and(|p| p.standard_loadout.is_some())
                    && u.restrictions.iter().all(|r| matches_ability(p, r))
                {
                    warnings.push(format!("{} also requires standardized {}.", p.name, u.name));
                }
            }
        }
    }
}

struct Equipped<'a> {
    data: &'a PackData,
    squad: &'a Squad,
    pilot: &'a Pilot,
    chassis: &'a Ship,
    ship: &'a ShipCard,
    upgrades: &'a [&'a Upgrade],
}

/// RR Upgrade Cards. Razor Crest pomija koszt oraz wolne miejsce, ale nadal
/// wymaga spełnienia warunków wyposażenia. O dostępności np. SLAM z Burnout
/// Thrusters decyduje cały zestaw kart na początku gry.
pub(super) fn filter_razor_crest(data: &PackData, squad: &mut Squad) {
    for i in 0..squad.ships.len() {
        let ship = &squad.ships[i];
        if !ship.upgrades.iter().any(|u| !u.illicit_options.is_empty()) {
            continue;
        }
        let (Some(pilot), Some(chassis)) = (data.pilot(&ship.pilot.xws), data.ship(&ship.ship.xws))
        else {
            continue;
        };
        let upgrades: Vec<_> = ship
            .upgrades
            .iter()
            .filter_map(|u| data.upgrade(&u.card.xws))
            .collect();
        let ctx = Equipped {
            data,
            squad,
            pilot,
            chassis,
            ship,
            upgrades: &upgrades,
        };
        let allowed: BTreeSet<_> = ship
            .upgrades
            .iter()
            .flat_map(|u| &u.illicit_options)
            .filter_map(|o| data.upgrade(&o.card.xws))
            .filter(|u| !upgrades.iter().any(|x| x.name == u.name))
            .filter(|u| u.restrictions.iter().all(|r| ctx.unmet(u, r).is_none()))
            .map(|u| u.xws.as_str())
            .collect();
        for u in &mut squad.ships[i].upgrades {
            u.illicit_options
                .retain(|o| allowed.contains(o.card.xws.as_str()));
        }
    }
}

fn ignores_standardized(p: &Pilot) -> bool {
    p.ship_ability
        .as_ref()
        .is_some_and(|a| a.name == "Modified for Organics")
}

fn matches_ability(p: &Pilot, r: &Restriction) -> bool {
    r.ship_ability.is_empty()
        || p.ship_ability
            .as_ref()
            .is_some_and(|a| r.ship_ability.contains(&a.name))
}

impl Equipped<'_> {
    fn unmet(&self, u: &Upgrade, r: &Restriction) -> Option<String> {
        let p = self.pilot;
        if !r.pilot_names.is_empty() && !r.pilot_names.contains(&p.name) {
            return Some(format!("Requires pilot {}.", r.pilot_names.join(" or ")));
        }
        // Oddzielne rekordy łączymy przez AND. W jednym rekordzie np. Echo
        // wymaga Republiki LUB przynajmniej jednego pilota Bad Batch w eskadrze.
        if !r.factions.is_empty() || !r.squad_keywords.is_empty() || !r.names.is_empty() {
            let by_squad = self.squad.ships.iter().any(|s| {
                r.names.contains(&s.pilot.name)
                    || s.upgrades.iter().any(|x| r.names.contains(&x.card.name))
                    || self.data.pilot(&s.pilot.xws).is_some_and(|other| {
                        other.keywords.iter().any(|k| r.squad_keywords.contains(k))
                    })
            });
            if !by_squad && !r.factions.contains(&p.faction) {
                let mut options = r
                    .factions
                    .iter()
                    .map(|key| {
                        self.data
                            .factions
                            .iter()
                            .find(|f| f.xws == *key)
                            .map_or_else(|| key.clone(), |f| f.name.clone())
                    })
                    .collect::<Vec<_>>();
                options.extend(
                    r.squad_keywords
                        .iter()
                        .map(|k| format!("a {k} pilot in the squad")),
                );
                options.extend(r.names.iter().map(|n| format!("{n} in the squad")));
                return Some(format!("Requires {}.", options.join(" or ")));
            }
        }
        if !r.ships.is_empty() && !r.ships.contains(&p.ship) {
            let names = r
                .ships
                .iter()
                .map(|key| {
                    self.data
                        .ship(key)
                        .map_or(key.as_str(), |s| s.name.as_str())
                })
                .collect::<Vec<_>>();
            return Some(format!("Requires {}.", names.join(" or ")));
        }
        if !r.sizes.is_empty() && !r.sizes.contains(&self.chassis.size) {
            return Some("Wrong ship size.".into());
        }
        // Twin Ion Engines pomija wyłącznie warunek TIE, bez nadawania tego
        // słowa kluczowego na potrzeby innych efektów.
        let tie_exception = p
            .ship_ability
            .as_ref()
            .is_some_and(|a| a.name == "Twin Ion Engines")
            && r.keywords.iter().any(|k| k == "TIE");
        if !tie_exception
            && !r.keywords.is_empty()
            && !p
                .keywords
                .iter()
                .chain(&self.chassis.keywords)
                .any(|k| r.keywords.iter().any(|key| key.eq_ignore_ascii_case(k)))
        {
            return Some(format!("Requires {}.", r.keywords.join(" or ")));
        }
        if !matches_ability(p, r) {
            return Some(format!("Requires {}.", r.ship_ability.join(" or ")));
        }
        if !r.arcs.is_empty() && !self.ship.attacks.iter().any(|a| r.arcs.contains(&a.arc)) {
            return Some(format!("Requires {}.", r.arcs.join(" or ")));
        }
        if !r.equipped.is_empty()
            && !self
                .upgrades
                .iter()
                .any(|card| r.equipped.contains(&card.slot))
        {
            return Some(format!("Requires {} equipment.", r.equipped.join(" or ")));
        }
        if !r.force_side.is_empty() && !r.force_side.iter().any(|side| self.has_side(side)) {
            return Some(format!("Requires the {} side.", r.force_side.join(" or ")));
        }
        if let Some(a) = &r.action
            && !self.has_action(a, u)
        {
            let color = a.difficulty.map_or(String::new(), |d| format!("{d:?} "));
            return Some(format!("Requires {color}{} on the action bar.", a.kind));
        }
        if r.non_limited == Some(true) && p.limited > 0 {
            return Some("Requires a non-limited pilot.".into());
        }
        if r.limited == Some(true) && p.limited == 0 {
            return Some("Requires a limited pilot.".into());
        }
        if r.has_force == Some(true) && self.ship.force == 0 {
            return Some("Requires Force.".into());
        }
        if let Some(n) = r.initiative_greater_than
            && p.initiative <= n
        {
            return Some(format!("Requires initiative above {n}."));
        }
        if let Some(n) = r.initiative_less_than
            && p.initiative >= n
        {
            return Some(format!("Requires initiative below {n}."));
        }
        if let Some(n) = r.agility_equals
            && i32::from(self.ship.agility) != n
        {
            return Some(format!("Requires agility {n}."));
        }
        if let Some(n) = r.shields_greater_than
            && self.shields_before(u) <= i64::from(n)
        {
            return Some(format!("Requires a shield value above {n}."));
        }
        None
    }

    // Angled Deflectors zużywa tarczę. Sprawdzamy wartość sprzed tej
    // zmiany, również gdy pilot ma własne statystyki lub Shield Upgrade.
    fn shields_before(&self, checked: &Upgrade) -> i64 {
        super::shield_value(
            self.pilot,
            self.chassis,
            self.upgrades
                .iter()
                .copied()
                .filter(|u| u.xws != checked.xws),
        )
    }

    fn has_side(&self, side: &str) -> bool {
        self.pilot.keywords.iter().any(|k| k.eq_ignore_ascii_case(&format!("{side} side")))
            || self.pilot.force.iter().flat_map(|f| &f.side).any(|s| s == side)
            || self.upgrades.iter().filter_map(|u| u.sides.first()).any(|s| {
                s.force.iter().flat_map(|f| &f.side).any(|s| s == side)
                    || s.grants.iter().any(|g| matches!(&g.value, GrantValue::Force {side: sides} if sides.iter().any(|s| s == side)))
            })
    }

    fn has_action(&self, required: &Action, checked: &Upgrade) -> bool {
        // Łączone akcje nie należą do głównego paska. Ulepszenie nie może
        // samo zapewnić sobie wymaganej akcji.
        let fits = |a: &Action| {
            required.kind == a.kind
                && required
                    .difficulty
                    .is_none_or(|d| d == a.difficulty.unwrap_or(Difficulty::White))
        };
        self.pilot.actions.iter().any(fits)
            || self
                .upgrades
                .iter()
                .filter(|u| u.xws != checked.xws)
                .filter_map(|u| u.sides.first())
                .any(|s| {
                    s.actions.iter().any(fits)
                        || s.grants
                            .iter()
                            .any(|g| matches!(&g.value, GrantValue::Action(a) if fits(a)))
                })
    }
}

fn check_slots(pilot: &Pilot, cards: &[&Upgrade], warnings: &mut Vec<String>) {
    // Najpierw sumujemy wszystkie zmiany. Np. Gunner z Maraudera może
    // wystąpić w XWS przed samym tytułem. Drugi slot nie jest drugim kosztem LV.
    let mut balance = BTreeMap::<&str, i64>::new();
    for slot in &pilot.slots {
        *balance.entry(slot).or_default() += 1;
    }
    for u in cards {
        let Some(side) = u.sides.first() else {
            continue;
        };
        for slot in &side.slots {
            *balance.entry(slot).or_default() -= 1;
        }
        if side.slots.is_empty() {
            *balance.entry(&u.slot).or_default() -= 1;
        }
        let mut grants = false;
        let mut removed = BTreeMap::<&str, i64>::new();
        for g in &side.grants {
            if g.kind == "slot"
                && let GrantValue::Name(slot) = &g.value
            {
                grants = true;
                let amount = i64::from(g.amount.unwrap_or(1));
                if amount < 0 {
                    *removed.entry(slot).or_default() -= amount;
                } else {
                    *balance.entry(slot).or_default() += amount;
                }
            }
        }
        // Havoc, Punishing One i Drop-Seat Bay podają ten sam dodatkowy
        // koszt w slots i jako ujemny grant. Lapiz Cutter ma tylko grant.
        // Zwykłe miejsce na samą kartę nigdy nie pokrywa tego kosztu.
        for (slot, count) in removed {
            let occupied = side.slots.iter().filter(|s| *s == slot).count() as i64;
            let extra = (occupied - i64::from(u.slot == slot)).max(0);
            *balance.entry(slot).or_default() -= (count - extra).max(0);
        }
        if !grants {
            for slot in &u.mod_data.add_slots {
                let slot = if slot == "Payload" { "Device" } else { slot };
                *balance.entry(slot).or_default() += 1;
            }
        }
    }
    let flexible = match pilot.ship_ability.as_ref().map(|a| a.name.as_str()) {
        Some("Weapon Hardpoint") => &["Cannon", "Torpedo", "Missile"][..],
        Some("Versatile Frame") => &["Torpedo", "Missile"][..],
        _ => &[][..],
    };
    // RR FAQ, List Building. Weapon Hardpoint przyjmuje całą kartę
    // z jednym pasującym symbolem. Nie pokrywa np. drugiego symbolu
    // Barrage Rockets u Venisy Dozy, która ma już jedno miejsce Missile.
    if let Some((_, n)) = balance.iter_mut().find(|(slot, n)| {
        **n < 0
            && flexible.contains(slot)
            && cards
                .iter()
                .any(|u| u.slot == **slot && u.sides.first().is_some_and(|s| s.slots.len() <= 1))
    }) {
        *n += 1;
    }
    for (slot, n) in balance {
        if n < 0 {
            let unit = if n == -1 { "slot" } else { "slots" };
            warnings.push(format!("{} lacks {} {slot} {unit}.", pilot.name, -n));
        }
    }
}
