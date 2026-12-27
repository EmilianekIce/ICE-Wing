//! Dopasowanie kart paczki (klucze xwing-data2 i modu) do kart YASB.
//!
//! Kolejność prób:
//! 1. Klucz: ten sam `xws` (pilot: także ta sama frakcja), potem warianty sufiksów modu
//!    (`-lsl` -> `-sl` albo bez sufiksu, `-rsl` -> `-sl`, `-wat1` -> `-wartime`).
//! 2. Nazwa: ta sama nazwa kanoniczna, frakcja i statek (pilot) albo slot (ulepszenie),
//!    z pominięciem kart YASB, których `xws` należy do innej karty paczki. Kilku kandydatów
//!    zawęża inicjatywa; gdy dalej jest kilku, a ich tekst po oczyszczeniu jest ten sam,
//!    bierzemy pierwszego (najniższe `id`), w przeciwnym razie wynik jest niejednoznaczny.
//!
//! Zgodność statków: `canonicalize(statek YASB) == xws statku paczki` albo para
//! (statek YASB, statek paczki) widziana przy dopasowaniu po kluczu (np. "BTA-NR2-W Y-wing"
//! i `btanr2ywing-wartime`).

use super::{Cards, canonicalize, text};
use std::collections::{BTreeMap, BTreeSet};

/// Karta paczki do dopasowania.
#[derive(Clone, Debug)]
pub struct OurCard {
    pub xws: String,
    pub name: String,
    /// Frakcja (xws); dla ulepszeń zwykle brak.
    pub faction: Option<String>,
    /// Statek (xws) dla pilota, slot dla ulepszenia.
    pub group: String,
    pub initiative: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// Ten sam `xws`.
    Exact,
    /// `xws` po zmianie sufiksu (wartość: klucz YASB).
    Suffix(String),
    /// Nazwa + frakcja + statek/slot.
    Name,
    /// Nazwa, kilku kandydatów o tym samym tekście (wartość: ich liczba).
    NameSameText(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Match {
    /// Indeks w `Cards::pilots` lub `Cards::upgrades`.
    Found(usize, How),
    /// Kilku kandydatów o różnych tekstach (indeksy).
    Ambiguous(Vec<usize>),
    None,
}

/// Warianty klucza dla sufiksów używanych przez mod.
pub fn key_variants(xws: &str) -> Vec<String> {
    const RULES: &[(&str, &str)] = &[
        ("-lsl", "-sl"),
        ("-lsl", ""),
        ("-rsl", "-sl"),
        ("-wat1", "-wartime"),
    ];
    let mut out = Vec::new();
    for (from, to) in RULES {
        if xws.contains(from) {
            let v = xws.replacen(from, to, 1);
            if v != xws && !out.contains(&v) {
                out.push(v);
            }
        }
    }
    out
}

fn same_slot(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let c = canonicalize(s);
        if c == "forcepower" {
            "force".to_string()
        } else {
            c
        }
    };
    norm(a) == norm(b)
}

fn clean_ability(t: Option<&super::CardText>) -> Option<String> {
    let t = t?.text.as_deref()?;
    let c = text::clean(t);
    c.ability.or(c.flavor)
}

/// Wspólna logika dla pilotów i ulepszeń.
/// Filtr frakcji: (indeks karty YASB, karta paczki) -> zgodna.
type FactionOk<'a> = Box<dyn Fn(usize, &OurCard) -> bool + 'a>;

struct Side<'a> {
    xws: Vec<&'a str>,
    canonical: Vec<&'a str>,
    faction_ok: FactionOk<'a>,
    group: Vec<&'a str>,
    skill: Vec<Option<i32>>,
    id: Vec<i64>,
    text: Vec<Option<String>>,
}

fn run(side: &Side, ours: &[OurCard], is_pilot: bool) -> Vec<Match> {
    let mut by_xws: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, x) in side.xws.iter().enumerate() {
        by_xws.entry(x).or_default().push(i);
    }
    let owned: BTreeSet<&str> = ours.iter().map(|o| o.xws.as_str()).collect();
    let lookup = |key: &str, o: &OurCard| -> Option<usize> {
        let c = by_xws.get(key)?;
        let f: Vec<usize> = c
            .iter()
            .copied()
            .filter(|&i| (side.faction_ok)(i, o))
            .collect();
        match f.len() {
            1 => Some(f[0]),
            0 => None,
            // Ten sam klucz kilka razy w tej samej frakcji: najniższe id.
            _ => f.into_iter().min_by_key(|&i| side.id[i]),
        }
    };
    // 1. Klucz.
    let mut out: Vec<Match> = ours
        .iter()
        .map(|o| {
            if let Some(i) = lookup(&o.xws, o) {
                return Match::Found(i, How::Exact);
            }
            for v in key_variants(&o.xws) {
                if let Some(i) = lookup(&v, o) {
                    return Match::Found(i, How::Suffix(v));
                }
            }
            Match::None
        })
        .collect();
    // Pary statków z dopasowań po kluczu.
    let mut pairs: BTreeSet<(&str, &str)> = BTreeSet::new();
    if is_pilot {
        for (o, m) in ours.iter().zip(&out) {
            if let Match::Found(i, _) = m {
                pairs.insert((side.group[*i], o.group.as_str()));
            }
        }
    }
    let group_ok = |i: usize, o: &OurCard| -> bool {
        if is_pilot {
            canonicalize(side.group[i]) == o.group
                || pairs.contains(&(side.group[i], o.group.as_str()))
        } else {
            same_slot(side.group[i], &o.group)
        }
    };
    // 2. Nazwa.
    for (o, m) in ours.iter().zip(out.iter_mut()) {
        if *m != Match::None {
            continue;
        }
        let name = canonicalize(&o.name);
        let mut c: Vec<usize> = (0..side.xws.len())
            .filter(|&i| {
                side.canonical[i] == name
                    && (side.faction_ok)(i, o)
                    && group_ok(i, o)
                    && !(owned.contains(side.xws[i]) && side.xws[i] != o.xws)
            })
            .collect();
        if c.len() > 1 && o.initiative.is_some() {
            let same: Vec<usize> = c
                .iter()
                .copied()
                .filter(|&i| side.skill[i] == o.initiative)
                .collect();
            if !same.is_empty() {
                c = same;
            }
        }
        c.sort_by_key(|&i| side.id[i]);
        *m = match c.len() {
            0 => Match::None,
            1 => Match::Found(c[0], How::Name),
            n => {
                let t0 = &side.text[c[0]];
                if t0.is_some() && c.iter().all(|&i| side.text[i] == *t0) {
                    Match::Found(c[0], How::NameSameText(n))
                } else {
                    Match::Ambiguous(c)
                }
            }
        };
    }
    out
}

/// Dopasowanie pilotów paczki do `cards.pilots` (wynik w kolejności `ours`).
pub fn match_pilots(cards: &Cards, ours: &[OurCard]) -> Vec<Match> {
    let p = &cards.pilots;
    let side = Side {
        xws: p.iter().map(|x| x.xws.as_str()).collect(),
        canonical: p.iter().map(|x| x.canonical.as_str()).collect(),
        faction_ok: Box::new(move |i, o: &OurCard| {
            o.faction.as_deref() == Some(p[i].faction.as_str())
        }),
        group: p.iter().map(|x| x.ship.as_str()).collect(),
        skill: p.iter().map(|x| x.skill).collect(),
        id: p.iter().map(|x| x.id).collect(),
        text: p
            .iter()
            .map(|x| clean_ability(cards.pilot_text(x)))
            .collect(),
    };
    run(&side, ours, true)
}

/// Karty paczki w postaci do dopasowania (piloci).
pub fn our_pilots(pilots: &[crate::Pilot]) -> Vec<OurCard> {
    pilots
        .iter()
        .map(|p| OurCard {
            xws: p.xws.clone(),
            name: p.name.clone(),
            faction: Some(p.faction.clone()),
            group: p.ship.clone(),
            initiative: Some(p.initiative),
        })
        .collect()
}

/// Karty paczki w postaci do dopasowania (ulepszenia; frakcji nie podajemy, bo baza trzyma ją
/// w ograniczeniach).
pub fn our_upgrades(upgrades: &[crate::Upgrade]) -> Vec<OurCard> {
    upgrades
        .iter()
        .map(|u| OurCard {
            xws: u.xws.clone(),
            name: u.name.clone(),
            faction: None,
            group: u.slot.clone(),
            initiative: None,
        })
        .collect()
}

/// Wynik wyliczenia tabeli aliasów (`yasb_aliases.json`) w `build-data`.
#[derive(Clone, Debug, Default)]
pub struct AliasDerivation {
    pub aliases: crate::YasbAliases,
    /// Pary odrzucone, bo nie są jednoznaczne z obu stron (opis do raportu).
    pub ambiguous: Vec<String>,
    /// Przyjęte pary z opisem sposobu dopasowania (do raportu).
    pub mappings: Vec<String>,
}

fn how_label(h: &How) -> String {
    match h {
        How::Exact => "klucz".into(),
        How::Suffix(k) => format!("sufiks {k}"),
        How::Name => "nazwa+frakcja+statek/slot".into(),
        How::NameSameText(n) => format!("nazwa, {n} kandydatów z tym samym tekstem"),
    }
}

/// Kandydat na alias: (klucz bazowy, opis dopasowania, karta dopuszczona w zestawie XWA).
type Claim = (String, String, bool);

fn is_xwa(rulesets: &[String]) -> bool {
    rulesets.iter().any(|r| r == crate::overlay::XWA_SET)
}

/// Pary (klucz YASB, klucz bazowy) jednoznaczne z obu stron. `claims`: klucz YASB ->
/// (klucz bazowy, opis). Klucz YASB powtórzony w YASB (`yasb_count > 1`), wskazany przez kilka
/// rekordów bazy albo równy kluczowi bazy (reguła "ten sam xws") nie daje aliasu.
fn unique_pairs(
    kind: &str,
    claims: BTreeMap<String, Vec<Claim>>,
    yasb_count: &BTreeMap<&str, usize>,
    base_keys: &BTreeSet<&str>,
    out: &mut AliasDerivation,
) -> BTreeMap<String, String> {
    let mut pairs = BTreeMap::new();
    for (yk, c) in claims {
        if base_keys.contains(yk.as_str()) || !crate::overlay::valid_key(&yk) {
            continue;
        }
        let dup = yasb_count.get(yk.as_str()).copied().unwrap_or(0) > 1;
        // YASB opisuje XWA: z kilku kart bazy wygrywa jedyna dopuszczona w zestawie XWA
        // (np. `-rsl` z Legacy obok karty XWA).
        let xwa: Vec<&Claim> = c.iter().filter(|c| c.2).collect();
        let one = match (c.len(), xwa.len()) {
            (1, _) => Some((&c[0], "")),
            (_, 1) => Some((xwa[0], ", jedyna karta XWA")),
            _ => None,
        };
        if let (Some(((bk, how, _), note)), false) = (one, dup) {
            out.mappings
                .push(format!("{kind} {yk} -> {bk} ({how}{note})"));
            pairs.insert(yk, bk.clone());
        } else {
            let who: Vec<String> = c.iter().map(|(b, h, _)| format!("{b} ({h})")).collect();
            out.ambiguous.push(format!(
                "{kind} {yk}{}: {}",
                if dup {
                    " (klucz powtórzony w YASB)"
                } else {
                    ""
                },
                who.join(", ")
            ));
        }
    }
    pairs
}

/// Tabela aliasów dla kart niedopasowanych po `xws` po obu stronach (tylko `build-data`;
/// aplikacja aliasów nie zgaduje). Piloci i ulepszenia: reguły [`match_pilots`] i
/// [`match_upgrades`]; statki: `canonicalize(nazwa)`, potem statek YASB wszystkich
/// dopasowanych pilotów; stany: `canonicalize(nazwa)`. Para powstaje tylko przy dopasowaniu
/// jednoznacznym z obu stron.
pub fn derive_aliases(base: &crate::PackData, cards: &Cards) -> AliasDerivation {
    let mut out = AliasDerivation::default();

    // Piloci.
    let yasb_keys: BTreeSet<&str> = cards.pilots.iter().map(|p| p.xws.as_str()).collect();
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &cards.pilots {
        *count.entry(p.xws.as_str()).or_default() += 1;
    }
    let base_keys: BTreeSet<&str> = base.pilots.iter().map(|p| p.xws.as_str()).collect();
    let pm = match_pilots(cards, &our_pilots(&base.pilots));
    let mut claims: BTreeMap<String, Vec<Claim>> = BTreeMap::new();
    for (p, m) in base.pilots.iter().zip(&pm) {
        if let Match::Found(i, how) = m {
            if yasb_keys.contains(p.xws.as_str()) {
                continue;
            }
            claims
                .entry(cards.pilots[*i].xws.clone())
                .or_default()
                .push((p.xws.clone(), how_label(how), is_xwa(&p.rulesets)));
        } else if let Match::Ambiguous(c) = m {
            let names: Vec<&str> = c.iter().map(|&i| cards.pilots[i].xws.as_str()).collect();
            out.ambiguous.push(format!(
                "pilot {}: kilka kart YASB [{}]",
                p.xws,
                names.join(", ")
            ));
        }
    }
    out.aliases.pilots = unique_pairs("pilot", claims, &count, &base_keys, &mut out);

    // Statki.
    let ship_key = |name: &str| canonicalize(name);
    let yasb_ships: BTreeSet<String> = cards.ships.keys().map(|n| ship_key(n)).collect();
    let base_ships: BTreeSet<&str> = base.ships.iter().map(|s| s.xws.as_str()).collect();
    let mut claims: BTreeMap<String, Vec<Claim>> = BTreeMap::new();
    let mut by_name: BTreeSet<&str> = BTreeSet::new();
    for s in &base.ships {
        if yasb_ships.contains(&s.xws) {
            continue;
        }
        let k = ship_key(&s.name);
        if yasb_ships.contains(&k) && !base_ships.contains(k.as_str()) {
            claims
                .entry(k)
                .or_default()
                .push((s.xws.clone(), "nazwa".into(), true));
            by_name.insert(s.xws.as_str());
        }
    }
    // Statek YASB pilotów dopasowanych po kluczu albo aliasie.
    let mut via: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (p, m) in base.pilots.iter().zip(&pm) {
        let Match::Found(i, _) = m else { continue };
        let yp = &cards.pilots[*i];
        let accepted =
            yp.xws == p.xws || out.aliases.pilots.get(&yp.xws).is_some_and(|b| *b == p.xws);
        if accepted {
            via.entry(p.ship.as_str())
                .or_default()
                .insert(ship_key(&yp.ship));
        }
    }
    for s in &base.ships {
        if yasb_ships.contains(&s.xws) || by_name.contains(s.xws.as_str()) {
            continue;
        }
        let Some(set) = via.get(s.xws.as_str()) else {
            continue;
        };
        let cand: Vec<&String> = set
            .iter()
            .filter(|k| !base_ships.contains(k.as_str()))
            .collect();
        if cand.len() == 1 {
            claims.entry(cand[0].clone()).or_default().push((
                s.xws.clone(),
                "statek pilotów".into(),
                true,
            ));
        } else if cand.len() > 1 {
            let c: Vec<&str> = cand.iter().map(|s| s.as_str()).collect();
            out.ambiguous.push(format!(
                "statek {}: piloci na kilku statkach YASB [{}]",
                s.xws,
                c.join(", ")
            ));
        }
    }
    let one: BTreeMap<&str, usize> = BTreeMap::new();
    out.aliases.ships = unique_pairs("statek", claims, &one, &base_ships, &mut out);

    // Ulepszenia.
    let yasb_keys: BTreeSet<&str> = cards.upgrades.iter().map(|u| u.xws.as_str()).collect();
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for u in &cards.upgrades {
        *count.entry(u.xws.as_str()).or_default() += 1;
    }
    let base_keys: BTreeSet<&str> = base.upgrades.iter().map(|u| u.xws.as_str()).collect();
    let um = match_upgrades(cards, &our_upgrades(&base.upgrades));
    let mut claims: BTreeMap<String, Vec<Claim>> = BTreeMap::new();
    for (u, m) in base.upgrades.iter().zip(&um) {
        if let Match::Found(i, how) = m {
            if yasb_keys.contains(u.xws.as_str()) {
                continue;
            }
            claims
                .entry(cards.upgrades[*i].xws.clone())
                .or_default()
                .push((u.xws.clone(), how_label(how), is_xwa(&u.rulesets)));
        } else if let Match::Ambiguous(c) = m {
            let names: Vec<&str> = c.iter().map(|&i| cards.upgrades[i].xws.as_str()).collect();
            out.ambiguous.push(format!(
                "ulepszenie {}: kilka kart YASB [{}]",
                u.xws,
                names.join(", ")
            ));
        }
    }
    out.aliases.upgrades = unique_pairs("ulepszenie", claims, &count, &base_keys, &mut out);

    // Stany.
    let yasb_keys: BTreeSet<&str> = cards.conditions.iter().map(|c| c.xws.as_str()).collect();
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &cards.conditions {
        *count.entry(c.xws.as_str()).or_default() += 1;
    }
    let base_keys: BTreeSet<&str> = base.conditions.iter().map(|c| c.xws.as_str()).collect();
    let mut claims: BTreeMap<String, Vec<Claim>> = BTreeMap::new();
    for c in &base.conditions {
        let k = canonicalize(&c.name);
        if !yasb_keys.contains(c.xws.as_str()) && yasb_keys.contains(k.as_str()) {
            claims
                .entry(k)
                .or_default()
                .push((c.xws.clone(), "nazwa".into(), true));
        }
    }
    out.aliases.conditions = unique_pairs("stan", claims, &count, &base_keys, &mut out);
    out
}

/// Dopasowanie ulepszeń paczki do `cards.upgrades`.
pub fn match_upgrades(cards: &Cards, ours: &[OurCard]) -> Vec<Match> {
    let u = &cards.upgrades;
    let side = Side {
        xws: u.iter().map(|x| x.xws.as_str()).collect(),
        canonical: u.iter().map(|x| x.canonical.as_str()).collect(),
        faction_ok: Box::new(move |i, o: &OurCard| match &o.faction {
            Some(f) => u[i].factions.is_empty() || u[i].factions.contains(f),
            None => true,
        }),
        group: u.iter().map(|x| x.slot.as_str()).collect(),
        skill: vec![None; u.len()],
        id: u.iter().map(|x| x.id).collect(),
        text: u
            .iter()
            .map(|x| clean_ability(cards.upgrade_text(x)))
            .collect(),
    };
    run(&side, ours, false)
}
