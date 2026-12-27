//! YASB w `build-data`: wczytanie migawki, tabela aliasów i nakładka.
//!
//! Parser, dopasowanie kluczy i reguły scalania są w `icewing_data` (`yasb`, `overlay`); to samo
//! woła aplikacja przy aktualizacji danych. Tu jest IO, złożenie kroków i dodatkowe dopasowanie
//! ulepszeń (tylko w `build-data`, wynik ląduje w `yasb_aliases.json`).

use crate::fetch;
use crate::overrides::{Kinds, Remap};
use crate::report::Issues;
use icewing_data as d;
use icewing_data::overlay::{self, OverlayReport};
use icewing_data::yasb::{self, Cards, canonicalize, matching::AliasDerivation};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Migawka YASB wczytana z dysku.
pub struct Loaded {
    pub cards: Cards,
    /// SHA commita (40 hex).
    pub sha: String,
    /// Data commita ze znacznika `fetch`, jeśli znana.
    pub date: Option<String>,
    pub url: String,
    /// `overlay::yasb_content_hash` obu plików.
    pub content_hash: String,
    /// Surowe pliki migawki (nazwa -> treść): oba `.coffee` i `LICENSE`.
    pub files: BTreeMap<String, Vec<u8>>,
}

/// Folder z plikami YASB: `dir` (gdy ma `cards-common.coffee`) albo `dir\<sha>` ze znacznika
/// `fetch` w `dir` (ostatnio pobrany commit).
pub fn locate(dir: &Path) -> Result<PathBuf, String> {
    if dir.join(yasb::COMMON_FILE).is_file() {
        return Ok(dir.to_path_buf());
    }
    let sha = fetch::read_stamp(dir)
        .and_then(|s| s.commit)
        .filter(|c| fetch::is_sha40(c))
        .ok_or_else(|| {
            format!(
                "{}: brak plików YASB i znacznika z commitem (uruchom `icewing-pack fetch` albo podaj --no-yasb)",
                dir.display()
            )
        })?;
    let sub = dir.join(&sha);
    if !sub.join(yasb::COMMON_FILE).is_file() {
        return Err(format!(
            "{}: brak {} (uruchom `icewing-pack fetch`)",
            sub.display(),
            yasb::COMMON_FILE
        ));
    }
    Ok(sub)
}

/// Pliki migawki w paczce (`pack\yasb\<sha>\`), w tej kolejności.
pub const SNAPSHOT_FILES: [&str; 3] = [yasb::COMMON_FILE, yasb::EN_FILE, "LICENSE"];

/// Parsuje pliki migawki (wspólne dla `build-data` i `check-pack`).
pub fn parse_files(common: &[u8], en: &[u8]) -> Result<Cards, String> {
    fn text<'a>(b: &'a [u8], f: &str) -> Result<&'a str, String> {
        std::str::from_utf8(b).map_err(|e| format!("{f}: {e}"))
    }
    yasb::parse(text(common, yasb::COMMON_FILE)?, text(en, yasb::EN_FILE)?)
        .map_err(|e| format!("yasb: {e}"))
}

pub fn load(dir: &Path, issues: &mut Issues) -> Result<Loaded, String> {
    let dir = locate(dir)?;
    let mut files = BTreeMap::new();
    for f in SNAPSHOT_FILES {
        let p = dir.join(f);
        let b = std::fs::read(&p).map_err(|e| {
            format!(
                "{}: {e} (MIT wymaga noty licencyjnej przy plikach; uruchom `icewing-pack fetch`)",
                p.display()
            )
        })?;
        files.insert(f.to_string(), b);
    }
    let common = &files[yasb::COMMON_FILE];
    let en = &files[yasb::EN_FILE];
    let cards = parse_files(common, en)?;
    for e in &cards.errors {
        issues.error(format!("yasb: {e}"));
    }
    let stamp = fetch::read_stamp(&dir);
    let sha = stamp
        .as_ref()
        .and_then(|s| s.commit.clone())
        .filter(|c| fetch::is_sha40(c))
        .ok_or_else(|| {
            format!(
                "{}: znacznik {} bez pełnego SHA commita",
                dir.display(),
                fetch::STAMP_FILE
            )
        })?;
    Ok(Loaded {
        content_hash: overlay::yasb_content_hash(common, en),
        cards,
        sha,
        date: stamp.as_ref().and_then(|s| s.date.clone()),
        url: stamp
            .map(|s| s.url)
            .unwrap_or_else(|| format!("https://github.com/{}", fetch::YASB_REPO)),
        files,
    })
}

/// Wynik złożenia: baza (z tabelą aliasów), dane efektywne i raporty.
pub struct Applied {
    pub base: d::PackData,
    pub effective: d::PackData,
    pub report: OverlayReport,
    pub aliases: AliasDerivation,
    /// Pary z dodatkowego dopasowania ulepszeń (opis do raportu; są też w `aliases`).
    pub extra_upgrades: Vec<String>,
}

/// Ulepszenie paczki do dopasowania: (klucz, nazwa kanoniczna, slot kanoniczny).
fn upgrade_sig(u: &d::Upgrade) -> (String, String) {
    let name = u.name.split('(').next().unwrap_or("");
    (canonicalize(name), slot_key(&u.slot))
}

fn slot_key(s: &str) -> String {
    match canonicalize(s).as_str() {
        "forcepower" => "force".into(),
        c => c.to_string(),
    }
}

/// Dodatkowe dopasowanie ulepszeń, po regułach z `icewing_data::yasb::matching`. Dotyczy kart
/// niedopasowanych po obu stronach: ulepszenie YASB, którego klucz nie jest kluczem ani aliasem
/// bazy, i ulepszenie bazy, którego klucz nie występuje w YASB i które nie ma aliasu. Para
/// powstaje, gdy (nazwa kanoniczna przed nawiasem, slot) wskazuje dokładnie jedną kartę po
/// każdej stronie. Klucz YASB powtórzony w YASB nie dostaje aliasu.
fn extra_upgrade_aliases(
    view: &d::PackData,
    cards: &Cards,
    al: &mut AliasDerivation,
) -> Vec<String> {
    let mut out = edition_aliases(view, cards, al);
    out.extend(name_slot_aliases(view, cards, al));
    out
}

/// Znacznik wydania z nazwy YASB: `"R2-A3 (BoY)"` -> `("r2a3", "BoY")`.
fn edition_tag(name: &str) -> Option<(String, &str)> {
    let open = name.rfind('(')?;
    let tag = name[open + 1..].strip_suffix(')')?.trim();
    (!tag.is_empty()).then(|| (canonicalize(&name[..open]), tag))
}

/// Klucz bazowy ulepszenia z wydaniem w sufiksie (`r2a3-battleofyavin`), wg znacznika YASB
/// (`(BoY)`). Tabelę znacznik -> sufiks wyznaczają same dane: przyjęte już aliasy, w których
/// klucz bazowy to `<nazwa kanoniczna>-<sufiks>`; znacznik z więcej niż jednym sufiksem jest
/// pomijany. Para powstaje, gdy taki klucz istnieje w bazie, nie ma pary w YASB, a klucz YASB
/// nie jest powtórzony. Slot nie musi się zgadzać (różnica idzie do raportu).
fn edition_aliases(view: &d::PackData, cards: &Cards, al: &mut AliasDerivation) -> Vec<String> {
    let by_key: BTreeMap<&str, &yasb::Upgrade> =
        cards.upgrades.iter().map(|u| (u.xws.as_str(), u)).collect();
    let mut tags: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (yk, bk) in &al.aliases.upgrades {
        let Some((name, tag)) = by_key.get(yk.as_str()).and_then(|u| edition_tag(&u.name)) else {
            continue;
        };
        if let Some(suf) = bk.strip_prefix(&format!("{name}-")) {
            tags.entry(tag.to_string())
                .or_default()
                .insert(suf.to_string());
        }
    }
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for u in &cards.upgrades {
        *count.entry(u.xws.as_str()).or_default() += 1;
    }
    let yasb_keys: BTreeSet<&str> = count.keys().copied().collect();
    let mut taken: BTreeSet<String> = al.aliases.upgrades.values().cloned().collect();
    let mut out = Vec::new();
    for u in &cards.upgrades {
        let yk = u.xws.as_str();
        if view.upgrade(yk).is_some()
            || al.aliases.upgrades.contains_key(yk)
            || !overlay::valid_key(yk)
        {
            continue;
        }
        let Some((name, tag)) = edition_tag(&u.name) else {
            continue;
        };
        let Some(sufs) = tags.get(tag).filter(|s| s.len() == 1) else {
            continue;
        };
        let bk = format!("{name}-{}", sufs.iter().next().unwrap());
        let Some(b) = view.upgrades.iter().find(|b| b.xws == bk) else {
            continue;
        };
        if yasb_keys.contains(bk.as_str()) || taken.contains(&bk) {
            continue;
        }
        if count.get(yk).copied().unwrap_or(0) > 1 {
            al.ambiguous.push(format!(
                "ulepszenie {yk} (klucz powtórzony w YASB): \"{}\" (id {}) odpowiada {bk}, ale klucz YASB nie wskazuje jednej karty",
                u.name, u.id
            ));
            continue;
        }
        let note = if slot_key(&u.slot) == slot_key(&b.slot) {
            String::new()
        } else {
            format!("; slot YASB {}, bazy {}", u.slot, b.slot)
        };
        let line = format!(
            "ulepszenie {yk} -> {bk} (wydanie \"{tag}\" = -{}{note})",
            sufs.iter().next().unwrap()
        );
        al.aliases.upgrades.insert(yk.to_string(), bk.clone());
        al.ambiguous.retain(|a| {
            !(a.starts_with(&format!("ulepszenie {yk}:"))
                || a.starts_with(&format!("ulepszenie {yk} ")))
        });
        al.mappings.push(line.clone());
        taken.insert(bk);
        out.push(line);
    }
    out
}

/// Dopasowanie po (nazwa kanoniczna przed nawiasem, slot) bez frakcji.
fn name_slot_aliases(view: &d::PackData, cards: &Cards, al: &mut AliasDerivation) -> Vec<String> {
    let yasb_keys: BTreeSet<&str> = cards.upgrades.iter().map(|u| u.xws.as_str()).collect();
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for u in &cards.upgrades {
        *count.entry(u.xws.as_str()).or_default() += 1;
    }
    let base_keys: BTreeSet<&str> = view.upgrades.iter().map(|u| u.xws.as_str()).collect();
    let aliased: BTreeSet<&str> = al.aliases.upgrades.values().map(String::as_str).collect();
    // Strona YASB: karty bez celu w bazie.
    let mut ys: BTreeMap<(String, String), BTreeSet<&str>> = BTreeMap::new();
    for u in &cards.upgrades {
        let k = u.xws.as_str();
        if base_keys.contains(k) || al.aliases.upgrades.contains_key(k) || !overlay::valid_key(k) {
            continue;
        }
        let name = u.name.split('(').next().unwrap_or("");
        ys.entry((canonicalize(name), slot_key(&u.slot)))
            .or_default()
            .insert(k);
    }
    // Strona bazy: karty bez pary w YASB.
    let mut bs: BTreeMap<(String, String), BTreeSet<&str>> = BTreeMap::new();
    for u in &view.upgrades {
        let k = u.xws.as_str();
        if yasb_keys.contains(k) || aliased.contains(k) {
            continue;
        }
        bs.entry(upgrade_sig(u)).or_default().insert(k);
    }
    let mut out = Vec::new();
    for (sig, yk) in &ys {
        let Some(bk) = bs.get(sig) else { continue };
        if yk.len() == 1 && bk.len() == 1 {
            let y = *yk.iter().next().unwrap();
            let b = *bk.iter().next().unwrap();
            if count.get(y).copied().unwrap_or(0) > 1 {
                al.ambiguous.push(format!(
                    "ulepszenie {y} (klucz powtórzony w YASB): nazwa+slot wskazuje {b}"
                ));
                continue;
            }
            al.aliases.upgrades.insert(y.to_string(), b.to_string());
            let line = format!("ulepszenie {y} -> {b} (nazwa+slot, bez frakcji)");
            al.mappings.push(line.clone());
            out.push(line);
        } else {
            al.ambiguous.push(format!(
                "ulepszenie (nazwa {}, slot {}): YASB [{}], baza [{}]",
                sig.0,
                sig.1,
                yk.iter().copied().collect::<Vec<_>>().join(", "),
                bk.iter().copied().collect::<Vec<_>>().join(", ")
            ));
        }
    }
    out
}

/// Baza bez YASB (`files`, manifest bez skrótu) -> tabela aliasów w `yasb_aliases.json` ->
/// `overlay::apply`. `exclude`: klucze kart, które nie mogą dostać aliasu (karty Legacy przy
/// `--legacy`: nie biorą tekstu od innej karty YASB; decyzja użytkownika 2026-11-29).
///
/// `yasb_ex`: klucze YASB kart spoza paczki (Epic, spoza XWA); trafiają do pola `excluded`
/// tabeli, więc nakładka (także w aplikacji) ich nie bierze. `manual`: aliasy z
/// `overrides.json` (gdy reguły dopasowania nie znajdują pary).
pub fn apply(
    mut manifest: d::Manifest,
    mut files: d::DataFiles,
    y: &Loaded,
    exclude: &Exclude,
    yasb_ex: &d::YasbExcluded,
    manual: &Kinds<Remap>,
) -> Result<Applied, String> {
    manifest.data_hash = d::data_hash_of_files(&files);
    let plain = d::PackData::from_files(manifest.clone(), &files)
        .map_err(|e| format!("warstwa bazowa: {e}"))?;
    let mut view = plain.clone();
    if !exclude.is_empty() {
        view.pilots.retain(|p| !exclude.pilots.contains(&p.xws));
        view.upgrades.retain(|u| !exclude.upgrades.contains(&u.xws));
        view.ships.retain(|s| !exclude.ships.contains(&s.xws));
        view.reindex()
            .map_err(|e| format!("widok bazy bez kart Legacy: {e}"))?;
    }
    let cards = overlay::without_excluded(&y.cards, yasb_ex);
    let mut aliases = yasb::matching::derive_aliases(&view, &cards);
    let mut extra_upgrades = extra_upgrade_aliases(&view, &cards, &mut aliases);
    extra_upgrades.extend(manual_aliases(&view, &cards, manual, &mut aliases));
    aliases.aliases.excluded = yasb_ex.clone();
    aliases.mappings.sort();
    aliases.ambiguous.sort();
    files.insert(
        d::YASB_ALIASES_FILE.into(),
        d::to_json_bytes(&aliases.aliases),
    );
    manifest.data_hash = d::data_hash_of_files(&files);
    let base = d::PackData::from_files(manifest, &files)
        .map_err(|e| format!("warstwa bazowa z aliasami: {e}"))?;
    let (effective, report) = overlay::apply(&base, &y.cards);
    if let Some(e) = &report.failed {
        return Err(format!("nakładka YASB: {e}"));
    }
    Ok(Applied {
        base,
        effective,
        report,
        aliases,
        extra_upgrades,
    })
}

/// Aliasy z `overrides.json`. Wpis działa, gdy klucz YASB jest w kartach (po wyłączeniach),
/// nie jest kluczem bazy, a cel jest w bazie; inaczej trafia do niejednoznacznych z opisem.
fn manual_aliases(
    view: &d::PackData,
    cards: &Cards,
    manual: &Kinds<Remap>,
    al: &mut AliasDerivation,
) -> Vec<String> {
    let mut out = Vec::new();
    let pilot_keys: BTreeSet<&str> = cards.pilots.iter().map(|p| p.xws.as_str()).collect();
    let upgrade_keys: BTreeSet<&str> = cards.upgrades.iter().map(|u| u.xws.as_str()).collect();
    let base_pilots: BTreeSet<&str> = view.pilots.iter().map(|p| p.xws.as_str()).collect();
    let base_upgrades: BTreeSet<&str> = view.upgrades.iter().map(|u| u.xws.as_str()).collect();
    for (kind, map, yk_set, base, table) in [
        (
            "pilot",
            &manual.pilots,
            &pilot_keys,
            &base_pilots,
            &mut al.aliases.pilots,
        ),
        (
            "ulepszenie",
            &manual.upgrades,
            &upgrade_keys,
            &base_upgrades,
            &mut al.aliases.upgrades,
        ),
    ] {
        for (yk, r) in map {
            if !yk_set.contains(yk.as_str())
                || base.contains(yk.as_str())
                || !base.contains(r.to.as_str())
            {
                al.ambiguous.push(format!(
                    "{kind} {yk}: ręczny alias -> {} pominięty (klucza nie ma w YASB, jest kluczem bazy albo celu nie ma w bazie)",
                    r.to
                ));
                continue;
            }
            let prev = table.insert(yk.clone(), r.to.clone());
            let line = format!(
                "{kind} {yk} -> {} (ręcznie, overrides.json: {}){}",
                r.to,
                r.why,
                match prev {
                    Some(p) if p != r.to => format!("; zastępuje regułę: -> {p}"),
                    _ => String::new(),
                }
            );
            al.mappings
                .retain(|m| !m.starts_with(&format!("{kind} {yk} ->")));
            al.mappings.push(line.clone());
            out.push(line);
        }
    }
    out
}

/// Klucze kart wyłączonych z dopasowania aliasów.
#[derive(Default)]
pub struct Exclude {
    pub pilots: BTreeSet<String>,
    pub upgrades: BTreeSet<String>,
    pub ships: BTreeSet<String>,
}

impl Exclude {
    pub fn is_empty(&self) -> bool {
        self.pilots.is_empty() && self.upgrades.is_empty() && self.ships.is_empty()
    }
}
