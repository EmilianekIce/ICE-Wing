//! Nakładka YASB: `apply(baza, karty YASB) -> dane efektywne` (PLAN.md, "Warstwy danych i YASB").
//!
//! Czysta funkcja: bez IO, czasu, losowości, `HashMap` i liczb zmiennoprzecinkowych. Ten sam kod
//! woła aplikacja (magazyn wersji) i `icewing-pack` (raport, kontrola zgodności).
//!
//! Pierwszeństwo: gdy YASB ma kartę i pole w zrozumiałej postaci, wygrywa YASB (nazwa,
//! inicjatywa, limit, sloty, ładunki, Moc, słowa kluczowe, teksty, akcje, statystyki, tarcza,
//! stany, punkty XWA). Z bazy zostają zawsze: `model`, `arcs`, `mod`, `mod_move_set`, `mod_xws`,
//! `rulesets`, istniejące `standard_loadout`, `standardized_upgrades`, frakcje, ograniczenia ulepszeń,
//! talia uszkodzeń, `rulesets.json`, punkty AMG i X2PO. Nakładka niczego nie usuwa; pomija
//! tylko rekordy YASB o kluczach z `yasb_aliases.json` `excluded` (karty poza paczką).
//!
//! Klucze: rekord YASB trafia do rekordu bazy o tym samym `xws`, potem przez aliasy (pole
//! `aliases` rekordów i `yasb_aliases.json`), inaczej staje się nowym rekordem pod kluczem YASB.
//! Kluczem rekordu zostaje klucz bazowy, a klucz YASB idzie do `aliases`.
//!
//! Gdy wartość z YASB znaczy to samo co bazowa (np. ten sam zbiór manewrów w innej kolejności,
//! ładunki bez odnawiania zapisane jako `0` i jako brak), zostaje zapis bazowy. Dzięki temu
//! `apply(apply(b, y).0, y)` daje te same dane co `apply(b, y)`.

use crate::yasb::{self, Cards, canonicalize, text};
use crate::{
    Action, BaseSize, Bearing, Charges, Condition, Cost, DialEntry, Difficulty, Force, PackData,
    Pilot, PilotPoints, Restriction, Ship, ShipAbility, Stat, Upgrade, UpgradePoints, UpgradeSide,
    YasbExcluded, data_hash_of_files,
};
use std::collections::{BTreeMap, BTreeSet};

mod xwa;

/// Zestaw punktów, który nakładka bierze z YASB.
pub const XWA_SET: &str = "XWA";
/// Wpis w `sources` rekordu, który dostał dane z YASB.
pub const SOURCE: &str = "yasb";

/// Liczby rekordów YASB (do progów kontroli wersji).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YasbCounts {
    pub ships: usize,
    pub pilots: usize,
    pub upgrades: usize,
    pub conditions: usize,
}

/// Decyzja o punktach XWA. Od 2026-11-29 punkty XWA idą zawsze z YASB (decyzja użytkownika);
/// porównanie wersji służy tylko ostrzeżeniu, gdy YASB jest starszy albo wersji nie da się
/// odczytać.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct XwaDecision {
    /// `revision` bazowego `points\XWA.json` (np. `50P211`).
    pub base: Option<String>,
    /// `XWA Version` z `cards-en.coffee` (np. `50P-2.1.1`).
    pub yasb: Option<String>,
    pub used_yasb: bool,
    pub reason: String,
}

/// Co zrobiła nakładka. Listy zawierają klucze rekordów (bazowe) albo opisy, posortowane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OverlayReport {
    pub added_ships: Vec<String>,
    pub changed_ships: Vec<String>,
    pub added_pilots: Vec<String>,
    pub changed_pilots: Vec<String>,
    pub added_upgrades: Vec<String>,
    pub changed_upgrades: Vec<String>,
    pub added_conditions: Vec<String>,
    pub changed_conditions: Vec<String>,
    /// Pola zostawione z bazy, bo YASB podaje je w postaci nieznanej nakładce.
    pub skipped_fields: Vec<String>,
    /// Rekordy YASB odrzucone (zły klucz, powtórzony klucz, nieznany statek...).
    pub rejected_records: Vec<String>,
    /// Różnice tarcz YASB względem bazy (statki wspólne).
    pub dial_diffs: Vec<String>,
    /// Statki wspólne z tarczą YASB równą bazowej.
    pub dials_same: usize,
    /// Różnice statystyk statków YASB względem bazy.
    pub stat_diffs: Vec<String>,
    pub xwa: XwaDecision,
    /// Rekordy w danych YASB.
    pub yasb_counts: YasbCounts,
    /// Rekordy YASB scalone z rekordami bazy (po kluczu albo aliasie).
    pub merged: YasbCounts,
    pub warnings: Vec<String>,
    /// Nakładka się nie udała (dane wynikowe to kopia bazy).
    pub failed: Option<String>,
}

/// `^[a-z0-9-]{1,64}$`: klucze z YASB trafiają do ścieżek plików.
pub fn valid_key(k: &str) -> bool {
    (1..=64).contains(&k.len())
        && k.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Skrót treści źródeł YASB: blake3 z (długość u64 LE, treść) dla `cards-common.coffee`,
/// potem `cards-en.coffee`. Hex, 64 znaki.
pub fn yasb_content_hash(common: &[u8], en: &[u8]) -> String {
    let mut h = blake3::Hasher::new();
    for b in [common, en] {
        h.update(&(b.len() as u64).to_le_bytes());
        h.update(b);
    }
    h.finalize().to_hex().to_string()
}

/// Progi kontroli wersji YASB przed przyjęciem (PLAN.md, "Bezpieczeństwo").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SanityLimits {
    pub min_pilots: usize,
    pub min_upgrades: usize,
    /// Najmniej tyle procent liczb pilotów i ulepszeń poprzednio przyjętej wersji.
    pub min_percent_of_previous: usize,
}

impl Default for SanityLimits {
    fn default() -> Self {
        SanityLimits {
            min_pilots: 400,
            min_upgrades: 300,
            min_percent_of_previous: 90,
        }
    }
}

/// Kontrola z progami domyślnymi ([`SanityLimits::default`]).
pub fn sanity(report: &OverlayReport, previous: Option<&YasbCounts>) -> Result<(), String> {
    sanity_with(report, previous, &SanityLimits::default())
}

/// Kontrola wersji: nakładka bez błędu, YASB dał co najmniej `min_pilots` pilotów i
/// `min_upgrades` ulepszeń oraz co najmniej `min_percent_of_previous` % liczb z `previous`.
/// Poprawność samych danych (`PackData::validate`) sprawdza wołający.
pub fn sanity_with(
    report: &OverlayReport,
    previous: Option<&YasbCounts>,
    limits: &SanityLimits,
) -> Result<(), String> {
    if let Some(e) = &report.failed {
        return Err(format!("nakładka nieudana: {e}"));
    }
    let c = &report.yasb_counts;
    if c.pilots < limits.min_pilots || c.upgrades < limits.min_upgrades {
        return Err(format!(
            "YASB: pilotów {}, ulepszeń {} (wymagane co najmniej {} i {})",
            c.pilots, c.upgrades, limits.min_pilots, limits.min_upgrades
        ));
    }
    if let Some(p) = previous {
        let pct = limits.min_percent_of_previous;
        for (what, now, before) in [
            ("pilotów", c.pilots, p.pilots),
            ("ulepszeń", c.upgrades, p.upgrades),
        ] {
            if now * 100 < before * pct {
                return Err(format!(
                    "YASB: {what} {now}, poprzednio {before} (wymagane co najmniej {pct}%)"
                ));
            }
        }
    }
    Ok(())
}

/// Kolumny macierzy `maneuvers` YASB (wiersz = prędkość). Kolumny 0-9 potwierdzone na T-65;
/// 10-12 (manewry wsteczne) i wartość 4 (fioletowy) potwierdzone na danych z 2026-11-29
/// (Quadrijet, Sheathipede, Eta-2) i jeszcze raz sprawdzane w raporcie 8b.2.
const DIAL_COLUMNS: [Bearing; 13] = [
    Bearing::TurnLeft,
    Bearing::BankLeft,
    Bearing::Straight,
    Bearing::BankRight,
    Bearing::TurnRight,
    Bearing::Koiogran,
    Bearing::SegnorLeft,
    Bearing::SegnorRight,
    Bearing::TallonLeft,
    Bearing::TallonRight,
    Bearing::ReverseBankLeft,
    Bearing::ReverseStraight,
    Bearing::ReverseBankRight,
];

/// Tarcza z macierzy YASB. `Err`, gdy jest kolumna albo wartość spoza znanego zestawu
/// (0 brak, 1 niebieski, 2 biały, 3 czerwony, 4 fioletowy; prędkość 0 tylko na wprost =
/// `stationary`). Kolejność: prędkość, potem kolumna.
pub fn dial_from_yasb(maneuvers: &[Vec<i32>]) -> Result<Vec<DialEntry>, String> {
    let mut out = Vec::new();
    for (speed, row) in maneuvers.iter().enumerate() {
        for (col, v) in row.iter().enumerate() {
            let difficulty = match v {
                0 => continue,
                1 => Difficulty::Blue,
                2 => Difficulty::White,
                3 => Difficulty::Red,
                4 => Difficulty::Purple,
                _ => return Err(format!("[{speed}][{col}] = {v}: nieznana wartość")),
            };
            let bearing = match (speed, DIAL_COLUMNS.get(col)) {
                (0, Some(Bearing::Straight)) => Bearing::Stationary,
                (0, _) => return Err(format!("[0][{col}] = {v}: nieznany manewr prędkości 0")),
                (_, Some(b)) => *b,
                (_, None) => return Err(format!("[{speed}][{col}]: nieznana kolumna")),
            };
            let speed = u8::try_from(speed).map_err(|_| format!("prędkość {speed}"))?;
            out.push(DialEntry {
                speed,
                bearing,
                difficulty,
            });
        }
    }
    Ok(out)
}

/// `(pula, a, b, c)` z `50P-2.1.1` lub `50P-2.2` (YASB).
fn parse_yasb_version(s: &str) -> Option<(u32, u32, u32, u32)> {
    let (pool, rest) = s.split_once("P-")?;
    let mut it = rest.split('.');
    let num = |x: Option<&str>| -> Option<u32> {
        let x = x?;
        (!x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()))
            .then(|| x.parse().ok())
            .flatten()
    };
    let v = (
        num(Some(pool))?,
        num(it.next())?,
        num(it.next())?,
        num(it.next().or(Some("0")))?,
    );
    it.next().is_none().then_some(v)
}

/// `(pula, a, b, c)` z `50P211` lub `50P22` (`revision` w `points\XWA.json`).
fn parse_base_version(s: &str) -> Option<(u32, u32, u32, u32)> {
    let (pool, rest) = s.split_once('P')?;
    let d: Vec<u32> = rest
        .chars()
        .map(|c| c.to_digit(10))
        .collect::<Option<_>>()?;
    if pool.is_empty() || !pool.bytes().all(|b| b.is_ascii_digit()) || !(2..=3).contains(&d.len()) {
        return None;
    }
    Some((
        pool.parse().ok()?,
        d[0],
        d[1],
        d.get(2).copied().unwrap_or(0),
    ))
}

/// Porównanie wersji XWA (tylko do raportu i ostrzeżeń; punkty i tak idą z YASB).
pub fn xwa_decision(base: Option<&str>, yasb: Option<&str>) -> (XwaDecision, Option<String>) {
    let b = base.and_then(parse_base_version);
    let y = yasb.and_then(parse_yasb_version);
    let (reason, warning) = match (b, y) {
        (Some(b), Some(y)) if y > b => ("YASB nowszy od bazy".to_string(), None),
        (Some(b), Some(y)) if y == b => ("te same wersje".to_string(), None),
        (Some(_), Some(_)) => {
            let r = "YASB starszy od bazy; punkty XWA i tak z YASB (decyzja użytkownika)";
            (r.to_string(), Some(r.to_string()))
        }
        _ => {
            let r = format!(
                "wersji nie da się porównać (baza {:?}, YASB {:?}); punkty XWA z YASB",
                base, yasb
            );
            (r.clone(), Some(r))
        }
    };
    (
        XwaDecision {
            base: base.map(str::to_string),
            yasb: yasb.map(str::to_string),
            used_yasb: true,
            reason,
        },
        warning,
    )
}

/// Skąd rekord YASB trafił do rekordu wynikowego (kolejność = pierwszeństwo przy kolizji).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Via {
    Key,
    Alias,
    New,
}

/// Rekord YASB z ustalonym celem.
struct Target {
    /// Indeks w liście YASB.
    yi: usize,
    yasb_key: String,
    key: String,
    via: Via,
}

/// Wybiera po jednym rekordzie YASB na cel. Przy kolizji wygrywa dopasowanie po kluczu, potem
/// rekord pasujący do bazy (`fits`), potem najniższe `id`. Wynik posortowany po kluczu celu.
fn pick_targets(
    kind: &str,
    all: Vec<Target>,
    id: impl Fn(usize) -> i64,
    fits: impl Fn(usize, &str) -> bool,
    rep: &mut OverlayReport,
) -> Vec<Target> {
    let mut by: BTreeMap<String, Vec<Target>> = BTreeMap::new();
    for t in all {
        by.entry(t.key.clone()).or_default().push(t);
    }
    let mut out = Vec::new();
    for (key, mut c) in by {
        c.sort_by_key(|t| (t.via, !fits(t.yi, &key), id(t.yi)));
        let mut it = c.into_iter();
        let win = it.next().expect("grupa niepusta");
        for l in it {
            rep.rejected_records.push(format!(
                "{kind} {} (id {}): ten sam rekord '{key}' co {} (id {})",
                l.yasb_key,
                id(l.yi),
                win.yasb_key,
                id(win.yi)
            ));
        }
        out.push(win);
    }
    out
}

/// Ustala cel klucza YASB: rekord bazy o tym kluczu, rekord bazy przez alias albo nowy rekord.
fn resolve(found: Option<&str>, yk: &str) -> (String, Via) {
    match found {
        Some(k) if k == yk => (k.to_string(), Via::Key),
        Some(k) => (k.to_string(), Via::Alias),
        None => (yk.to_string(), Via::New),
    }
}

/// Usuwa znaki sterujące poza `\n` (teksty z sieci są niezaufane).
fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

/// Oczyszczony tekst karty: (zdolność, tekst fabularny). Nieznane znaczniki idą do ostrzeżeń.
fn clean_text(
    t: Option<&yasb::CardText>,
    who: &str,
    rep: &mut OverlayReport,
) -> (Option<String>, Option<String>) {
    let Some(raw) = t.and_then(|t| t.text.as_deref()) else {
        return (None, None);
    };
    let c = text::clean(raw);
    for tag in &c.unknown_tags {
        rep.warnings
            .push(format!("{who}: nieznany znacznik %{tag}% w tekście"));
    }
    (
        c.ability.as_deref().map(sanitize),
        c.flavor.as_deref().map(sanitize),
    )
}

/// Bez końcowego dopisku w nawiasie, którym YASB rozróżnia wersje kart (`Adon Fox (BoE)`).
fn strip_edition(s: &str) -> &str {
    let t = s.trim();
    match t.rfind(" (") {
        Some(i) if t.ends_with(')') && i > 0 => t[..i].trim_end(),
        _ => t,
    }
}

/// Nazwa karty: `display_name` z `cards-en`, inaczej nazwa YASB; w obu bez dopisku wersji.
fn display_name(name: &str, t: Option<&yasb::CardText>) -> String {
    let dn = t
        .and_then(|t| t.display_name.as_deref())
        .map(|d| {
            sanitize(strip_edition(
                text::clean(d).ability.as_deref().unwrap_or(""),
            ))
        })
        .filter(|d| !d.is_empty());
    dn.unwrap_or_else(|| sanitize(strip_edition(name)))
}

/// Postać porównawcza tekstu: cudzysłowy i apostrofy proste, odstępy (także `\n`) jako jedna
/// spacja. Teksty równe w tej postaci znaczą to samo i zostaje zapis bazowy.
fn text_norm(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| match c {
            '\u{201c}' | '\u{201d}' | '\u{201e}' => '"',
            '\u{2018}' | '\u{2019}' => '\'',
            _ => c,
        })
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Tekst z YASB; zostaje bazowy, gdy znaczy to samo ([`text_norm`]).
fn set_text(cur: &mut Option<String>, new: Option<String>) {
    let Some(n) = new else { return };
    if cur.as_deref().is_none_or(|c| text_norm(c) != text_norm(&n)) {
        *cur = Some(n);
    }
}

/// Nazwa z YASB; zostaje bazowa, gdy różni się tylko wielkością liter, cudzysłowami i odstępami.
fn set_name(cur: &mut String, new: String) {
    if !new.is_empty() && text_norm(cur).to_lowercase() != text_norm(&new).to_lowercase() {
        *cur = new;
    }
}

fn limited(unique: bool, max: Option<i32>) -> i32 {
    if unique { 1 } else { max.unwrap_or(0) }
}

/// Ustawia pole; `true`, gdy wartość się zmieniła.
fn set<T: PartialEq>(cur: &mut T, new: T) -> bool {
    if *cur != new {
        *cur = new;
        true
    } else {
        false
    }
}

/// Ustawia pole z YASB, gdy YASB je ma.
fn set_some<T: PartialEq>(cur: &mut Option<T>, new: Option<T>) {
    if let Some(n) = new {
        set(cur, Some(n));
    }
}

fn same_multiset<T: Ord + Clone>(a: &[T], b: &[T]) -> bool {
    let mut a = a.to_vec();
    let mut b = b.to_vec();
    a.sort();
    b.sort();
    a == b
}

/// Ładunki z YASB; zapis bazowy zostaje, gdy znaczy to samo (odnawianie `0` = brak).
fn merge_charges(cur: &mut Option<Charges>, value: Option<i32>, recurring: Option<i32>) {
    let Some(value) = value else { return };
    let new = Charges {
        value,
        recovers: recurring.filter(|r| *r != 0),
    };
    let same = cur
        .as_ref()
        .is_some_and(|c| c.value == new.value && c.recovers.unwrap_or(0) == recurring.unwrap_or(0));
    if !same {
        *cur = Some(new);
    }
}

/// Moc z YASB (odnawia się o 1, chyba że YASB podaje inaczej); strona Mocy zostaje z bazy.
fn merge_force(cur: &mut Option<Force>, value: Option<i32>, recurring: Option<i32>) {
    let Some(value) = value else { return };
    let rec = recurring.unwrap_or(1);
    let same = cur
        .as_ref()
        .is_some_and(|f| f.value == value && f.recovers.unwrap_or(0) == rec);
    if !same {
        let side = cur.as_ref().map(|f| f.side.clone()).unwrap_or_default();
        *cur = Some(Force {
            value,
            recovers: Some(rec).filter(|r| *r != 0),
            side,
        });
    }
}

/// Słowa kluczowe: z YASB, ale słowa spoza słownika YASB (np. typ statku "X-wing", którego
/// YASB nie zapisuje przy pilotach) zostają z bazy. Pusta lista YASB = brak pola.
fn merge_keywords(cur: &mut Vec<String>, yasb: &[String], vocab: &BTreeSet<String>) {
    if yasb.is_empty() {
        return;
    }
    let ys: BTreeSet<&str> = yasb.iter().map(String::as_str).collect();
    let mut out: Vec<String> = cur
        .iter()
        .filter(|k| ys.contains(k.as_str()) || !vocab.contains(k.as_str()))
        .cloned()
        .collect();
    for k in yasb {
        if !out.contains(k) {
            out.push(sanitize(k));
        }
    }
    set(cur, out);
}

/// Nazwa slotu YASB w nazewnictwie paczki.
fn slot_name(s: &str) -> String {
    match s {
        "Force" => "Force Power".to_string(),
        _ => s.to_string(),
    }
}

/// Sloty z YASB, gdy wszystkie nazwy są znane bazie. Ten sam zbiór w innej kolejności: bez zmian.
fn merge_slots(
    cur: &mut Vec<String>,
    yasb: &[String],
    known: &BTreeSet<String>,
    who: &str,
    rep: &mut OverlayReport,
) {
    if yasb.is_empty() {
        return;
    }
    // Znaczniki wyboru broni z Weapon Hardpoint i Versatile Frame są zdolnościami
    // statku. Nie są dodatkowymi drukowanymi slotami ani powodem odrzucenia reszty.
    let new: Vec<String> = yasb
        .iter()
        .filter(|s| !matches!(s.as_str(), "HardpointShip" | "VersatileShip"))
        .map(|s| slot_name(s))
        .collect();
    let unknown: Vec<&str> = new
        .iter()
        .filter(|s| !known.contains(*s))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        rep.skipped_fields
            .push(format!("{who}: slots (nieznane: {})", unknown.join(", ")));
        return;
    }
    if !same_multiset(cur, &new) {
        *cur = new;
    }
}

/// Akcje YASB; `None` i wpis w `skipped_fields`, gdy któraś jest nieznana.
fn known_actions(list: &[String], who: &str, rep: &mut OverlayReport) -> Option<Vec<Action>> {
    let (acts, unknown) = yasb::actions(list);
    if !unknown.is_empty() {
        rep.skipped_fields
            .push(format!("{who}: actions (nieznane: {})", unknown.join(", ")));
        return None;
    }
    (!acts.is_empty()).then_some(acts)
}

/// Akcje z YASB; ten sam zbiór w innej kolejności zostaje w zapisie bazy.
fn set_actions(cur: &mut Vec<Action>, new: Vec<Action>) {
    let key = |v: &[Action]| -> Vec<String> { v.iter().map(|a| format!("{a:?}")).collect() };
    if !same_multiset(&key(cur), &key(&new)) {
        *cur = new;
    }
}

/// Pilot ze słowem kluczowym `Droid` ma Calculate zamiast Focus. YASB robi to w kodzie, nie w
/// danych: `formatActions` w `coffeescripts/system/xwing.coffee` (`if "Droid" in keyword` ->
/// `action.replace('Focus', 'Calculate')`, sprawdzone 2026-11-29); xwing-data2 zapisuje tak samo.
fn droid_actions(acts: &mut [Action]) {
    for a in acts {
        if a.kind == "Focus" {
            a.kind = "Calculate".into();
        }
        if let Some(l) = a.linked.as_deref_mut()
            && l.kind == "Focus"
        {
            l.kind = "Calculate".into();
        }
    }
}

fn attack_key(s: &Stat) -> (String, i32) {
    (s.arc.clone().unwrap_or_default(), s.value)
}

/// Statystyki z YASB: ataki według łuków, potem pozostałe statystyki bazy z wartościami YASB,
/// potem statystyki, których baza nie miała. Ataki o tych samych łukach i wartościach: zapis bazy.
fn merge_stats(
    base: &[Stat],
    attacks: &[(String, i32)],
    vals: [(&str, Option<i32>); 4],
) -> Vec<Stat> {
    let base_att: Vec<Stat> = base
        .iter()
        .filter(|s| s.kind == "attack")
        .cloned()
        .collect();
    // Atak 0 w YASB znaczy "brak ataku z tego łuku" (baza go nie zapisuje).
    let y_att: Vec<Stat> = yasb::attack_stats(attacks)
        .into_iter()
        .filter(|s| s.value != 0)
        .collect();
    let same = same_multiset(
        &base_att.iter().map(attack_key).collect::<Vec<_>>(),
        &y_att.iter().map(attack_key).collect::<Vec<_>>(),
    );
    let mut out = if y_att.is_empty() || same {
        base_att
    } else {
        y_att
    };
    let mut seen = BTreeSet::new();
    for s in base.iter().filter(|s| s.kind != "attack") {
        let mut s = s.clone();
        if let Some((_, Some(v))) = vals.iter().find(|(k, _)| *k == s.kind) {
            s.value = *v;
        }
        seen.insert(s.kind.clone());
        out.push(s);
    }
    // Statystyka, której baza nie ma, dochodzi tylko z wartością różną od 0.
    for (k, v) in vals {
        if let Some(v) = v
            && v != 0
            && !seen.contains(k)
        {
            out.push(Stat {
                kind: k.to_string(),
                arc: None,
                value: v,
                recovers: None,
            });
        }
    }
    out
}

fn fmt_dial(d: &DialEntry) -> String {
    format!("{}{:?}/{:?}", d.speed, d.bearing, d.difficulty).to_lowercase()
}

/// Słownik nakładki z bazy i YASB.
struct Vocab {
    slots: BTreeSet<String>,
    factions: BTreeSet<String>,
    pilot_keywords: BTreeSet<String>,
    ship_keywords: BTreeSet<String>,
}

fn add_source(sources: &mut Vec<String>) {
    if !sources.iter().any(|s| s == SOURCE) {
        sources.push(SOURCE.to_string());
    }
}

fn add_alias(aliases: &mut Vec<String>, key: &str, yasb_key: &str) {
    if key != yasb_key && !aliases.iter().any(|a| a == yasb_key) {
        aliases.push(yasb_key.to_string());
        aliases.sort();
    }
}

/// Kopia rekordu bez `sources` i `aliases` (do wykrywania zmian treści).
macro_rules! content {
    ($r:expr) => {{
        let mut c = $r.clone();
        c.sources.clear();
        c.aliases.clear();
        c
    }};
}

/// Wykonuje nakładkę. Wynik: pełne dane efektywne (listy posortowane po `xws`,
/// `manifest.data_hash` = skrót danych efektywnych, `manifest.base_hash` = skrót bazy) i raport.
/// `manifest.yasb` zostaje z bazy; uzupełnia go wołający (zna SHA i skrót źródeł).
pub fn apply(base: &PackData, y: &Cards) -> (PackData, OverlayReport) {
    let mut rep = OverlayReport {
        yasb_counts: YasbCounts {
            ships: y.ships.len(),
            pilots: y.pilots.len(),
            upgrades: y.upgrades.len(),
            conditions: y.conditions.len(),
        },
        ..OverlayReport::default()
    };
    // Karty wyłączone z paczki (`yasb_aliases.json`, pole `excluded`) nie wchodzą do wyniku.
    let filtered;
    let y = match base.yasb_aliases.as_ref().map(|a| &a.excluded) {
        Some(ex) if !ex.is_empty() => {
            filtered = without_excluded(y, ex);
            &filtered
        }
        _ => y,
    };
    let mut out = base.clone();
    let vocab = Vocab {
        slots: base
            .pilots
            .iter()
            .flat_map(|p| p.slots.iter().cloned())
            .chain(base.upgrades.iter().flat_map(|u| {
                std::iter::once(u.slot.clone()).chain(u.sides.iter().map(|s| s.kind.clone()))
            }))
            .collect(),
        factions: base.factions.iter().map(|f| f.xws.clone()).collect(),
        pilot_keywords: y.pilots.iter().flat_map(|p| p.keywords.clone()).collect(),
        ship_keywords: y.ships.values().flat_map(|s| s.keywords.clone()).collect(),
    };

    let ship_map = overlay_ships(base, y, &vocab, &mut out, &mut rep);
    let pilot_points = overlay_pilots(base, y, &vocab, &ship_map, &mut out, &mut rep);
    let upgrade_points = overlay_upgrades(base, y, &ship_map, &mut out, &mut rep);
    overlay_conditions(base, y, &mut out, &mut rep);
    overlay_points(base, y, &pilot_points, &upgrade_points, &mut out, &mut rep);

    for v in [
        &mut rep.added_ships,
        &mut rep.changed_ships,
        &mut rep.added_pilots,
        &mut rep.changed_pilots,
        &mut rep.added_upgrades,
        &mut rep.changed_upgrades,
        &mut rep.added_conditions,
        &mut rep.changed_conditions,
        &mut rep.skipped_fields,
        &mut rep.rejected_records,
        &mut rep.dial_diffs,
        &mut rep.stat_diffs,
        &mut rep.warnings,
    ] {
        v.sort();
        v.dedup();
    }

    if let Err(e) = out.reindex() {
        let mut copy = base.clone();
        copy.manifest.base_hash = Some(base_hash_of(base));
        rep.failed = Some(e.to_string());
        rep.warnings
            .push(format!("nakładka odrzucona, dane bazowe bez zmian: {e}"));
        return (copy, rep);
    }
    out.manifest.base_hash = Some(base_hash_of(base));
    out.manifest.data_hash = data_hash_of_files(&out.to_files());
    (out, rep)
}

/// Karty YASB bez kluczy z `excluded` (statki po `canonicalize(nazwa)`, piloci i ulepszenia
/// po `xws`). Woła ją [`apply`] i `build-data` przed wyliczeniem aliasów.
pub fn without_excluded(y: &Cards, ex: &YasbExcluded) -> Cards {
    let has = |v: &[String], k: &str| v.iter().any(|x| x == k);
    let mut c = y.clone();
    c.ships
        .retain(|name, _| !has(&ex.ships, &canonicalize(name)));
    c.pilots.retain(|p| !has(&ex.pilots, &p.xws));
    c.upgrades.retain(|u| !has(&ex.upgrades, &u.xws));
    c
}

/// Skrót warstwy bazowej: `base_hash` z manifestu bazy (gdy baza sama jest wynikiem nakładki),
/// inaczej jej `data_hash`.
fn base_hash_of(base: &PackData) -> String {
    base.manifest
        .base_hash
        .clone()
        .unwrap_or_else(|| base.manifest.data_hash.clone())
}

/// Statki. Zwraca: nazwa statku YASB -> klucz statku w danych wynikowych.
fn overlay_ships(
    base: &PackData,
    y: &Cards,
    vocab: &Vocab,
    out: &mut PackData,
    rep: &mut OverlayReport,
) -> BTreeMap<String, String> {
    let names: Vec<&String> = y.ships.keys().collect();
    let mut all = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let yk = canonicalize(name);
        if !valid_key(&yk) {
            rep.rejected_records
                .push(format!("statek {name:?}: zły klucz '{yk}'"));
            continue;
        }
        let (key, via) = resolve(base.ship(&yk).map(|s| s.xws.as_str()), &yk);
        all.push(Target {
            yi: i,
            yasb_key: yk,
            key,
            via,
        });
    }
    let targets = pick_targets("statek", all, |i| i as i64, |_, _| true, rep);
    let mut map = BTreeMap::new();
    let mut new = Vec::new();
    for t in targets {
        let ys = &y.ships[names[t.yi]];
        map.insert(names[t.yi].clone(), t.key.clone());
        let pos = out.ships.iter().position(|s| s.xws == t.key);
        let mut rec = match pos {
            Some(p) => out.ships[p].clone(),
            None => Ship {
                xws: t.key.clone(),
                aliases: Vec::new(),
                mod_xws: None,
                name: String::new(),
                size: match ys.base.as_deref() {
                    Some("medium") => BaseSize::Medium,
                    Some("large") => BaseSize::Large,
                    Some("huge") => BaseSize::Huge,
                    _ => BaseSize::Small,
                },
                factions: ys
                    .factions
                    .iter()
                    .filter(|f| vocab.factions.contains(*f))
                    .cloned()
                    .collect(),
                stats: Vec::new(),
                hull: 0,
                shields: 0,
                agility: 0,
                energy: None,
                dial: Vec::new(),
                actions: Vec::new(),
                arcs: None,
                keywords: Vec::new(),
                model: None,
                mod_move_set: Vec::new(),
                sources: Vec::new(),
            },
        };
        let before = content!(rec);
        let who = format!("statek {}", t.key);
        merge_ship(&mut rec, ys, &who, pos.is_some(), vocab, rep);
        add_alias(&mut rec.aliases, &t.key, &t.yasb_key);
        add_source(&mut rec.sources);
        match pos {
            Some(p) => {
                rep.merged.ships += 1;
                if content!(rec) != before {
                    rep.changed_ships.push(t.key.clone());
                }
                out.ships[p] = rec;
            }
            None => {
                rep.added_ships.push(t.key.clone());
                new.push(rec);
            }
        }
    }
    out.ships.extend(new);
    out.ships.sort_by(|a, b| a.xws.cmp(&b.xws));
    map
}

fn merge_ship(
    rec: &mut Ship,
    ys: &yasb::Ship,
    who: &str,
    common: bool,
    vocab: &Vocab,
    rep: &mut OverlayReport,
) {
    set_name(&mut rec.name, sanitize(ys.name.trim()));
    let old = (rec.hull, rec.shields, rec.agility, rec.energy);
    let old_att: Vec<(String, i32)> = rec
        .stats
        .iter()
        .filter(|s| s.kind == "attack")
        .map(attack_key)
        .collect();
    rec.stats = merge_stats(
        &rec.stats,
        &ys.attacks,
        [
            ("agility", ys.agility),
            ("hull", ys.hull),
            ("shields", ys.shields),
            ("energy", ys.energy),
        ],
    );
    if let Some(v) = ys.hull {
        rec.hull = v;
    }
    if let Some(v) = ys.shields {
        rec.shields = v;
    }
    if let Some(v) = ys.agility {
        rec.agility = v;
    }
    if ys.energy.is_some() {
        rec.energy = ys.energy;
    }
    if common {
        let new = (rec.hull, rec.shields, rec.agility, rec.energy);
        let new_att: Vec<(String, i32)> = rec
            .stats
            .iter()
            .filter(|s| s.kind == "attack")
            .map(attack_key)
            .collect();
        if old != new || !same_multiset(&old_att, &new_att) {
            rep.stat_diffs.push(format!(
                "{who}: kadłub/osłony/zwrotność/energia {old:?} -> {new:?}, ataki {old_att:?} -> {new_att:?}"
            ));
        }
    }
    if !ys.maneuvers.is_empty() {
        match dial_from_yasb(&ys.maneuvers) {
            Ok(d) if !d.is_empty() => {
                if same_multiset(&rec.dial, &d) {
                    if common {
                        rep.dials_same += 1;
                    }
                } else {
                    if common {
                        let a: BTreeSet<&DialEntry> = rec.dial.iter().collect();
                        let b: BTreeSet<&DialEntry> = d.iter().collect();
                        let only_y: Vec<String> = b.difference(&a).map(|e| fmt_dial(e)).collect();
                        let only_b: Vec<String> = a.difference(&b).map(|e| fmt_dial(e)).collect();
                        rep.dial_diffs.push(format!(
                            "{who}: tylko YASB [{}], tylko baza [{}]",
                            only_y.join(", "),
                            only_b.join(", ")
                        ));
                    }
                    rec.dial = d;
                }
            }
            Ok(_) => {}
            Err(e) => {
                rep.skipped_fields.push(format!("{who}: dial ({e})"));
                rep.warnings
                    .push(format!("{who}: tarcza YASB nieznana ({e}), zostaje bazowa"));
            }
        }
    }
    if let Some(a) = known_actions(&ys.actions, who, rep) {
        set_actions(&mut rec.actions, a);
    }
    merge_keywords(&mut rec.keywords, &ys.keywords, &vocab.ship_keywords);
}

/// Punkty XWA z YASB: klucz rekordu -> (koszt, loadout).
type PilotPoints2 = BTreeMap<String, (i32, Option<i32>)>;

/// Piloci. Zwraca punkty XWA do wpisania.
fn overlay_pilots(
    base: &PackData,
    y: &Cards,
    vocab: &Vocab,
    ship_map: &BTreeMap<String, String>,
    out: &mut PackData,
    rep: &mut OverlayReport,
) -> PilotPoints2 {
    let mut all = Vec::new();
    for (i, p) in y.pilots.iter().enumerate() {
        if !valid_key(&p.xws) {
            rep.rejected_records
                .push(format!("pilot {:?} (id {}): zły klucz", p.xws, p.id));
            continue;
        }
        let (key, via) = resolve(base.pilot(&p.xws).map(|r| r.xws.as_str()), &p.xws);
        all.push(Target {
            yi: i,
            yasb_key: p.xws.clone(),
            key,
            via,
        });
    }
    let fits = |i: usize, key: &str| {
        base.pilot(key)
            .is_none_or(|b| b.faction == y.pilots[i].faction)
    };
    let targets = pick_targets("pilot", all, |i| y.pilots[i].id, fits, rep);
    let has_xwa = base.points.contains_key(XWA_SET);
    let mut points = PilotPoints2::new();
    let mut new = Vec::new();
    for t in targets {
        let yp = &y.pilots[t.yi];
        let who = format!("pilot {}", t.key);
        let Some(ship_key) = ship_map.get(&yp.ship) else {
            rep.rejected_records.push(format!(
                "pilot {} (id {}): nieznany statek YASB {:?}",
                yp.xws, yp.id, yp.ship
            ));
            continue;
        };
        let pos = out.pilots.iter().position(|p| p.xws == t.key);
        let mut rec = match pos {
            Some(p) => out.pilots[p].clone(),
            None => {
                if !vocab.factions.contains(&yp.faction) {
                    rep.rejected_records.push(format!(
                        "pilot {} (id {}): nieznana frakcja '{}'",
                        yp.xws, yp.id, yp.faction
                    ));
                    continue;
                }
                let Some(skill) = yp.skill else {
                    rep.rejected_records
                        .push(format!("pilot {} (id {}): brak inicjatywy", yp.xws, yp.id));
                    continue;
                };
                Pilot {
                    xws: t.key.clone(),
                    aliases: Vec::new(),
                    name: String::new(),
                    caption: None,
                    ship: ship_key.clone(),
                    faction: yp.faction.clone(),
                    initiative: skill,
                    limited: 0,
                    force: None,
                    charges: None,
                    slots: Vec::new(),
                    actions: Vec::new(),
                    stats: None,
                    dial: None,
                    ability: None,
                    text: None,
                    ship_ability: None,
                    keywords: Vec::new(),
                    conditions: Vec::new(),
                    engagement: None,
                    standard_loadout: None,
                    standardized_upgrades: Vec::new(),
                    formats: Default::default(),
                    rulesets: if has_xwa {
                        vec![XWA_SET.to_string()]
                    } else {
                        Vec::new()
                    },
                    model: None,
                    arcs: None,
                    mod_data: Default::default(),
                    sources: Vec::new(),
                }
            }
        };
        if pos.is_some() {
            if rec.ship != *ship_key {
                rep.warnings.push(format!(
                    "{who}: statek bazy '{}', w YASB '{}' ({ship_key}); zostaje bazowy",
                    rec.ship, yp.ship
                ));
            }
            if rec.faction != yp.faction {
                rep.warnings.push(format!(
                    "{who}: frakcja bazy '{}', w YASB '{}'; zostaje bazowa",
                    rec.faction, yp.faction
                ));
            }
        }
        // Statek wynikowy rekordu (po nakładce) i statek YASB pilota.
        let ship_rec = out
            .ships
            .binary_search_by(|s| s.xws.cmp(&rec.ship))
            .ok()
            .map(|i| out.ships[i].clone());
        let ys = y.ships.get(&yp.ship);
        let before = content!(rec);
        merge_pilot(&mut rec, yp, ys, ship_rec.as_ref(), y, vocab, &who, rep);
        add_alias(&mut rec.aliases, &t.key, &t.yasb_key);
        add_source(&mut rec.sources);
        if let Some(c) = yp.points {
            points.insert(t.key.clone(), (c, yp.loadout));
        }
        match pos {
            Some(p) => {
                rep.merged.pilots += 1;
                if content!(rec) != before {
                    rep.changed_pilots.push(t.key.clone());
                }
                out.pilots[p] = rec;
            }
            None => {
                rep.added_pilots.push(t.key.clone());
                new.push(rec);
            }
        }
    }
    out.pilots.extend(new);
    out.pilots.sort_by(|a, b| a.xws.cmp(&b.xws));
    points
}

#[allow(clippy::too_many_arguments)]
fn merge_pilot(
    rec: &mut Pilot,
    yp: &yasb::Pilot,
    ys: Option<&yasb::Ship>,
    ship_rec: Option<&Ship>,
    y: &Cards,
    vocab: &Vocab,
    who: &str,
    rep: &mut OverlayReport,
) {
    let t = y.pilot_text(yp);
    set_name(&mut rec.name, display_name(&yp.name, t));
    if let Some(s) = yp.skill {
        rec.initiative = s;
    }
    rec.limited = limited(yp.unique, yp.max_per_squad);
    merge_slots(&mut rec.slots, &yp.slots, &vocab.slots, who, rep);
    merge_charges(&mut rec.charges, yp.charge, yp.recurring);
    merge_force(&mut rec.force, yp.force, yp.force_recurring);
    merge_keywords(&mut rec.keywords, &yp.keywords, &vocab.pilot_keywords);
    let (ability, flavor) = clean_text(t, who, rep);
    set_text(&mut rec.ability, ability);
    set_text(&mut rec.text, flavor);
    // Karta Iota Squadron Pilot w Special Operatives (s. 8) jako jedyna
    // ma Rotating Cannons, mimo że YASB 59e296d4 podaje Automated Cannons.
    let chassis = yp
        .chassis
        .as_deref()
        .or_else(|| ys.and_then(|s| s.chassis.as_deref()));
    let chassis = match (yp.xws.as_str(), chassis) {
        ("iotasquadronpilot-specialoperatives", Some("Automated Cannons")) => {
            Some("Rotating Cannons")
        }
        _ => chassis,
    };
    if let Some(ch) = chassis {
        let ct = y.chassis_text.get(ch);
        let (txt, _) = clean_text(ct, &format!("{who} (zdolność statku {ch})"), rep);
        if let Some(text) = txt {
            let sa = rec.ship_ability.get_or_insert_with(|| ShipAbility {
                name: String::new(),
                text: String::new(),
            });
            set_name(&mut sa.name, display_name(ch, ct));
            let mut t = Some(std::mem::take(&mut sa.text)).filter(|t| !t.is_empty());
            set_text(&mut t, Some(text));
            sa.text = t.unwrap_or_default();
        }
    }
    set_some(&mut rec.engagement, yp.engagement);
    // Akcje: `ship_override` pilota albo akcje statku YASB.
    let ov = yp.ship_override.as_ref();
    let list = ov
        .and_then(|o| o.actions.as_ref())
        .or_else(|| ys.map(|s| &s.actions));
    if let Some(list) = list
        && let Some(mut a) = known_actions(list, who, rep)
    {
        if yp.keywords.iter().any(|k| k == "Droid") {
            droid_actions(&mut a);
        }
        set_actions(&mut rec.actions, a);
    }
    // Statystyki pilota inne niż statku (`ship_override`).
    if let (Some(o), Some(s)) = (ov, ship_rec)
        && (!o.attacks.is_empty() || o.agility.is_some() || o.hull.is_some() || o.shields.is_some())
    {
        let st = merge_stats(
            &s.stats,
            &o.attacks,
            [
                ("agility", o.agility),
                ("hull", o.hull),
                ("shields", o.shields),
                ("energy", None),
            ],
        );
        let same = match &rec.stats {
            Some(b) => same_multiset_stats(b, &st),
            None => same_multiset_stats(&s.stats, &st),
        };
        if !same {
            rec.stats = Some(st);
        }
    }
}

fn stat_key(s: &Stat) -> (String, String, i32, Option<i32>) {
    (
        s.kind.clone(),
        s.arc.clone().unwrap_or_default(),
        s.value,
        s.recovers,
    )
}

fn same_multiset_stats(a: &[Stat], b: &[Stat]) -> bool {
    same_multiset(
        &a.iter().map(stat_key).collect::<Vec<_>>(),
        &b.iter().map(stat_key).collect::<Vec<_>>(),
    )
}

/// Ulepszenia. Zwraca stałe koszty XWA do wpisania.
fn overlay_upgrades(
    base: &PackData,
    y: &Cards,
    ship_map: &BTreeMap<String, String>,
    out: &mut PackData,
    rep: &mut OverlayReport,
) -> BTreeMap<String, i32> {
    let mut all = Vec::new();
    for (i, u) in y.upgrades.iter().enumerate() {
        if !valid_key(&u.xws) {
            rep.rejected_records
                .push(format!("ulepszenie {:?} (id {}): zły klucz", u.xws, u.id));
            continue;
        }
        // Trzy różne karty Chewbacci mają w YASB ten sam klucz. Dwie należą
        // tylko do ustalonego wyposażenia i nigdy nie są osobnym wyborem XWS.
        let yasb_key = match (u.xws.as_str(), u.name.as_str()) {
            ("chewbacca-crew", "Chewbacca (AaD)") => "chewbacca-armedanddangerous",
            ("chewbacca-crew", "Chewbacca (BoY)") => "chewbacca-battleofyavin",
            _ => &u.xws,
        };
        let (key, via) = resolve(base.upgrade(yasb_key).map(|r| r.xws.as_str()), yasb_key);
        all.push(Target {
            yi: i,
            yasb_key: yasb_key.to_string(),
            key,
            via,
        });
    }
    // Ten sam klucz YASB w kilku frakcjach: pierwszeństwo ma karta frakcji z ograniczeń bazy.
    let fits = |i: usize, key: &str| {
        let yf = &y.upgrades[i].factions;
        base.upgrade(key).is_none_or(|b| {
            let bf: Vec<&String> = b.restrictions.iter().flat_map(|r| &r.factions).collect();
            bf.is_empty() || yf.is_empty() || yf.iter().any(|f| bf.contains(&f))
        })
    };
    let targets = pick_targets("ulepszenie", all, |i| y.upgrades[i].id, fits, rep);
    xwa::fill_loadouts(base, y, &targets, out, rep);
    let has_xwa = base.points.contains_key(XWA_SET);
    let mut points = BTreeMap::new();
    let mut new = Vec::new();
    for t in targets {
        let yu = &y.upgrades[t.yi];
        let who = format!("ulepszenie {}", t.key);
        let pos = out.upgrades.iter().position(|u| u.xws == t.key);
        let mut rec = match pos {
            Some(p) => out.upgrades[p].clone(),
            None => {
                let slot = sanitize(&slot_name(&yu.slot));
                Upgrade {
                    xws: t.key.clone(),
                    aliases: Vec::new(),
                    name: String::new(),
                    limited: 0,
                    slot: slot.clone(),
                    sides: vec![UpgradeSide {
                        title: String::new(),
                        kind: slot.clone(),
                        ability: None,
                        text: None,
                        slots: vec![slot],
                        actions: Vec::new(),
                        grants: Vec::new(),
                        charges: None,
                        force: None,
                        attack: None,
                        device: None,
                        conditions: Vec::new(),
                        ship_ability: None,
                        restrictions: Vec::new(),
                    }],
                    restrictions: if yu.factions.is_empty() {
                        Vec::new()
                    } else {
                        vec![Restriction {
                            factions: yu.factions.clone(),
                            ..Restriction::default()
                        }]
                    },
                    standard_loadout_only: yu.standard_loadout_only,
                    formats: Default::default(),
                    dual: false,
                    rulesets: if has_xwa {
                        vec![XWA_SET.to_string()]
                    } else {
                        Vec::new()
                    },
                    mod_data: Default::default(),
                    sources: Vec::new(),
                }
            }
        };
        let before = content!(rec);
        let t_en = y.upgrade_text(yu);
        let name = display_name(&yu.name, t_en);
        set_name(&mut rec.name, name.clone());
        rec.limited = limited(yu.unique, yu.max_per_squad);
        let (ability, flavor) = clean_text(t_en, &who, rep);
        if let Some(side) = rec.sides.first_mut() {
            if side.title.is_empty() {
                side.title = name;
            }
            set_text(&mut side.ability, ability);
            set_text(&mut side.text, flavor);
            merge_charges(&mut side.charges, yu.charge, yu.recurring);
            merge_force(&mut side.force, yu.force, yu.force_recurring);
            if let Some(a) = yu.attack {
                if side.attack.is_none()
                    && let Some(arc) = &yu.attack_arc
                    && let Some((lo, hi)) = yu.range.as_deref().and_then(parse_range)
                    && lo <= hi
                    && a > 0
                {
                    side.attack = Some(crate::Attack {
                        arc: arc.clone(),
                        value: a,
                        minrange: Some(lo),
                        maxrange: Some(hi),
                        ordnance: yu.ordnance,
                    });
                }
                match side.attack.as_mut() {
                    Some(att) => {
                        att.value = a;
                        match yu.range.as_deref().map(parse_range) {
                            Some(Some((lo, hi))) => {
                                att.minrange = Some(lo);
                                att.maxrange = Some(hi);
                            }
                            Some(None) => rep.skipped_fields.push(format!(
                                "{who}: zasięg ataku {:?}",
                                yu.range.as_deref().unwrap_or("")
                            )),
                            None => {}
                        }
                    }
                    None => rep
                        .skipped_fields
                        .push(format!("{who}: attack (baza nie zna łuku)")),
                }
            }
        }
        xwa::merge_upgrade(&mut rec, yu, ship_map);
        add_alias(&mut rec.aliases, &t.key, &t.yasb_key);
        add_source(&mut rec.sources);
        match (yu.points, &yu.variable_points) {
            (Some(c), None) => {
                points.insert(t.key.clone(), c);
            }
            (_, Some(v)) => rep
                .skipped_fields
                .push(format!("{who}: punkty XWA zależne od '{v}'")),
            _ => {}
        }
        match pos {
            Some(p) => {
                rep.merged.upgrades += 1;
                if content!(rec) != before {
                    rep.changed_upgrades.push(t.key.clone());
                }
                out.upgrades[p] = rec;
            }
            None => {
                rep.added_upgrades.push(t.key.clone());
                new.push(rec);
            }
        }
    }
    out.upgrades.extend(new);
    out.upgrades.sort_by(|a, b| a.xws.cmp(&b.xws));
    points
}

/// Zasięg YASB `"1-3"` albo `"2"`.
fn parse_range(s: &str) -> Option<(i32, i32)> {
    let num = |x: &str| x.trim().parse::<i32>().ok().filter(|v| (0..=5).contains(v));
    match s.split_once('-') {
        Some((a, b)) => Some((num(a)?, num(b)?)),
        None => num(s).map(|v| (v, v)),
    }
}

fn overlay_conditions(base: &PackData, y: &Cards, out: &mut PackData, rep: &mut OverlayReport) {
    let mut all = Vec::new();
    for (i, c) in y.conditions.iter().enumerate() {
        if !valid_key(&c.xws) {
            rep.rejected_records
                .push(format!("stan {:?} (id {}): zły klucz", c.name, c.id));
            continue;
        }
        let (key, via) = resolve(base.condition(&c.xws).map(|r| r.xws.as_str()), &c.xws);
        all.push(Target {
            yi: i,
            yasb_key: c.xws.clone(),
            key,
            via,
        });
    }
    let targets = pick_targets("stan", all, |i| y.conditions[i].id, |_, _| true, rep);
    let mut new = Vec::new();
    for t in targets {
        let yc = &y.conditions[t.yi];
        let who = format!("stan {}", t.key);
        let ct = y.condition_text.get(&yc.name);
        let pos = out.conditions.iter().position(|c| c.xws == t.key);
        if pos.is_none() && ct.and_then(|c| c.text.as_ref()).is_none() {
            rep.warnings
                .push(format!("{who}: tylko w YASB i bez tekstu, pominięty"));
            continue;
        }
        let mut rec = match pos {
            Some(p) => out.conditions[p].clone(),
            None => Condition {
                xws: t.key.clone(),
                aliases: Vec::new(),
                name: String::new(),
                limited: 0,
                ability: None,
            },
        };
        let before = rec.clone();
        set_name(&mut rec.name, display_name(&yc.name, ct));
        // YASB zna tylko `unique`, a baza ma też limity 2 i 3: limit stanu wspólnego zostaje.
        if pos.is_none() {
            rec.limited = i32::from(yc.unique);
        }
        let (ability, _) = clean_text(ct, &who, rep);
        set_text(&mut rec.ability, ability);
        add_alias(&mut rec.aliases, &t.key, &t.yasb_key);
        match pos {
            Some(p) => {
                rep.merged.conditions += 1;
                let mut a = rec.clone();
                let mut b = before;
                a.aliases.clear();
                b.aliases.clear();
                if a != b {
                    rep.changed_conditions.push(t.key.clone());
                }
                out.conditions[p] = rec;
            }
            None => {
                rep.added_conditions.push(t.key.clone());
                new.push(rec);
            }
        }
    }
    out.conditions.extend(new);
    out.conditions.sort_by(|a, b| a.xws.cmp(&b.xws));
}

/// Punkty XWA z YASB (zawsze, decyzja użytkownika 2026-11-29). `revision` zestawu to wersja
/// YASB bez `-` i `.`, `effective_date` puste. AMG i X2PO bez zmian.
fn overlay_points(
    base: &PackData,
    y: &Cards,
    pilots: &PilotPoints2,
    upgrades: &BTreeMap<String, i32>,
    out: &mut PackData,
    rep: &mut OverlayReport,
) {
    let base_rev = base
        .points
        .get(XWA_SET)
        .map(|s| s.revision.as_str())
        .filter(|r| !r.is_empty());
    let (dec, warn) = xwa_decision(base_rev, y.xwa_version.as_deref());
    rep.xwa = dec;
    if let Some(w) = warn {
        rep.warnings.push(format!("punkty XWA: {w}"));
    }
    let Some(xwa) = out.points.get_mut(XWA_SET) else {
        rep.xwa.used_yasb = false;
        rep.xwa.reason = format!("baza nie ma zestawu {XWA_SET}");
        rep.warnings.push(format!(
            "punkty XWA: baza nie ma zestawu {XWA_SET}, pominięte"
        ));
        return;
    };
    match y.xwa_version.as_deref() {
        Some(v) => xwa.revision = v.chars().filter(|c| *c != '-' && *c != '.').collect(),
        None => rep
            .warnings
            .push("punkty XWA: YASB nie podaje wersji, `revision` zostaje bazowe".into()),
    }
    xwa.effective_date.clear();
    let mut changed_p = BTreeSet::new();
    let pilot_names = out
        .pilots
        .iter()
        .map(|p| (&p.xws, &p.name))
        .collect::<BTreeMap<_, _>>();
    for (k, (cost, loadout)) in pilots {
        let e = xwa.pilots.entry(k.clone()).or_insert_with(|| PilotPoints {
            cost: *cost,
            loadout: None,
            standard_loadout: None,
            legal: Default::default(),
            restricted: None,
        });
        let before = (e.cost, e.loadout, e.restricted);
        if let Some(list) = &y.restricted_pilots {
            xwa::update_limit(&mut e.restricted, list.get(pilot_names[k]).copied());
        }
        e.cost = *cost;
        if loadout.is_some() {
            e.loadout = *loadout;
        }
        if before != (e.cost, e.loadout, e.restricted) {
            changed_p.insert(k.clone());
        }
    }
    let mut changed_u = BTreeSet::new();
    let upgrade_names = out
        .upgrades
        .iter()
        .map(|u| (&u.xws, &u.name))
        .collect::<BTreeMap<_, _>>();
    for (k, cost) in upgrades {
        let e = xwa
            .upgrades
            .entry(k.clone())
            .or_insert_with(|| UpgradePoints {
                cost: Cost::Fixed(*cost),
                legal: Default::default(),
                restricted: None,
            });
        let before = e.restricted;
        if let Some(list) = &y.restricted_upgrades {
            xwa::update_limit(&mut e.restricted, list.get(upgrade_names[k]).copied());
        }
        if e.cost != Cost::Fixed(*cost) || before != e.restricted {
            e.cost = Cost::Fixed(*cost);
            changed_u.insert(k.clone());
        }
    }
    // Zmiana punktów to też zmiana karty (powiadomienie o nowej wersji).
    let added: BTreeSet<&String> = rep.added_pilots.iter().chain(&rep.added_upgrades).collect();
    for k in changed_p {
        if !added.contains(&k) {
            rep.changed_pilots.push(k);
        }
    }
    for k in changed_u {
        if !added.contains(&k) {
            rep.changed_upgrades.push(k);
        }
    }
    rep.changed_pilots.sort();
    rep.changed_pilots.dedup();
    rep.changed_upgrades.sort();
    rep.changed_upgrades.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_versions() {
        assert!(valid_key("luke-skywalker2"));
        assert!(!valid_key("../x"));
        assert!(!valid_key(""));
        assert!(!valid_key("A"));
        assert!(!valid_key(&"a".repeat(65)));
        assert_eq!(parse_yasb_version("50P-2.1.1"), Some((50, 2, 1, 1)));
        assert_eq!(parse_yasb_version("50P-2.2"), Some((50, 2, 2, 0)));
        assert_eq!(parse_yasb_version("50P-2.2."), None);
        assert_eq!(parse_yasb_version("50P-2"), None);
        assert_eq!(parse_base_version("50P22"), Some((50, 2, 2, 0)));
        assert_eq!(
            xwa_decision(Some("50P22"), Some("50P-2.2")).0.reason,
            "te same wersje"
        );
        assert_eq!(parse_base_version("50P211"), Some((50, 2, 1, 1)));
        assert_eq!(parse_base_version("r1"), None);
        assert_eq!(parse_range("1-3"), Some((1, 3)));
        assert_eq!(parse_range("2"), Some((2, 2)));
        assert_eq!(parse_range("x"), None);
    }

    #[test]
    fn dial_columns_and_values() {
        let m = vec![
            vec![0, 0, 3, 0, 0],
            vec![0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 3, 3, 3],
            vec![0, 0, 0, 0, 0, 0, 0, 0, 4, 4],
        ];
        let d = dial_from_yasb(&m).unwrap();
        assert_eq!(d[0].bearing, Bearing::Stationary);
        assert_eq!(d[0].difficulty, Difficulty::Red);
        assert_eq!(d.len(), 1 + 6 + 2);
        assert!(
            d.iter()
                .any(|e| e.speed == 1 && e.bearing == Bearing::ReverseStraight)
        );
        assert!(d.iter().any(|e| e.speed == 2
            && e.bearing == Bearing::TallonRight
            && e.difficulty == Difficulty::Purple));
        assert!(dial_from_yasb(&[vec![0, 3, 0]]).is_err());
        assert!(dial_from_yasb(&[vec![], vec![5]]).is_err());
        assert!(dial_from_yasb(&[vec![], vec![0; 13].into_iter().chain([1]).collect()]).is_err());
    }

    #[test]
    fn sanity_thresholds() {
        let mut r = OverlayReport::default();
        r.yasb_counts.pilots = 500;
        r.yasb_counts.upgrades = 400;
        assert!(sanity(&r, None).is_ok());
        let prev = YasbCounts {
            pilots: 600,
            upgrades: 400,
            ..YasbCounts::default()
        };
        assert!(sanity(&r, Some(&prev)).is_err());
        let prev = YasbCounts {
            pilots: 550,
            upgrades: 440,
            ..YasbCounts::default()
        };
        assert!(sanity(&r, Some(&prev)).is_ok());
        r.yasb_counts.upgrades = 299;
        assert!(sanity(&r, None).is_err());
        r.yasb_counts.upgrades = 400;
        r.failed = Some("x".into());
        assert!(sanity(&r, None).is_err());
    }
}
