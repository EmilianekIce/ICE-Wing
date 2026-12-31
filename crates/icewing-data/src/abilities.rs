//! `data\abilities.json` (krok 10c.4): klikalne zdolności kart i manewry zamienne.
//!
//! Plik jest opcjonalny i wchodzi do `data_hash` (zmienia to, co gracz może kliknąć). Klucze to
//! klucze bazowe kart (`xws`); strona B karty dwustronnej ma klucz `<xws>-sideb`. Wpis karty,
//! którego nie da się odczytać (zły kod manewru, nieznany żeton, za dużo operacji), jest
//! odrzucany w całości z ostrzeżeniem, a reszta pliku działa ([`parse_all`]).
//!
//! Format pozycji `ops` odpowiada 1:1 wariantom [`icewing_core::action::AbilityOp`]:
//! `{"card_charge": -1}`, `{"force": -1}`, `{"shields": 1}`, `{"token": "Evade", "delta": 1}`,
//! `{"flip": true}`. Kody manewrów: litera koloru (`b`/`w`/`r`/`p`) i kod ruchu modu (`bl2`,
//! `tl3t`, `bl1z`, `k4`, `s0` ...).

use std::collections::BTreeMap;

use icewing_core::ability::{CardProgram, SpecEntry};
use icewing_core::action::{AbilityOp, MAX_ABILITY_OPS};
use icewing_core::geometry::{Maneuver, Move, parse_code};
use icewing_core::squad::{DialManeuver, Difficulty};
use icewing_core::state::Token;
use serde::{Deserialize, Serialize};

/// Nazwa pliku w `data\`.
pub const ABILITIES_FILE: &str = "abilities.json";

/// Sufiks klucza strony B karty dwustronnej.
pub const SIDE_B_SUFFIX: &str = "-sideb";

/// Najdłuższa etykieta przycisku (znaki).
pub const MAX_LABEL: usize = 40;

/// Momenty z `docs\flycasual-port.md` (sekcja 8): biała lista pola `when`.
pub const MOMENTS: [&str; 20] = [
    "GameSetup",
    "RoundStart",
    "SystemPhase",
    "ActivationStart",
    "DialRevealed",
    "BeforeManeuver",
    "CheckDifficulty",
    "AfterManeuver",
    "ActionStep",
    "ActionPerformed",
    "TokenOrCardChanged",
    "EngagementStart",
    "AttackDeclared",
    "DiceModification",
    "NeutralizeResults",
    "DamageDealt",
    "AttackEnd",
    "ShipDestroyed",
    "Device",
    "EndPhase",
];

/// Żetony dozwolone w `ops` (namierzenie ma cel, więc nie da się go opisać danymi).
pub const TOKENS: [(&str, Token); 13] = [
    ("Focus", Token::Focus),
    ("Evade", Token::Evade),
    ("Stress", Token::Stress),
    ("Strain", Token::Strain),
    ("Deplete", Token::Deplete),
    ("Calculate", Token::Calculate),
    ("Ion", Token::Ion),
    ("Jam", Token::Jam),
    ("Tractor", Token::Tractor),
    ("Disarm", Token::Disarm),
    ("Cloak", Token::Cloak),
    ("ReinforceFore", Token::ReinforceFore),
    ("ReinforceAft", Token::ReinforceAft),
];

/// Plik `abilities.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Abilities {
    #[serde(default)]
    pub pilots: BTreeMap<String, CardAbilities>,
    #[serde(default)]
    pub upgrades: BTreeMap<String, CardAbilities>,
}

impl Abilities {
    pub fn is_empty(&self) -> bool {
        self.pilots.is_empty() && self.upgrades.is_empty()
    }
}

/// Zdolności i manewry zamienne jednej karty (jednej strony).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardAbilities {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub abilities: Vec<AbilityDef>,
    /// Kod manewru odsłoniętego (z kolorem) -> manewry do wyboru zamiast niego (z kolorem).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub maneuver_options: BTreeMap<String, Vec<String>>,
    /// Uwaga do manewrów zamiennych (ograniczenie, warunek), pokazywana po najechaniu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options_note: Option<String>,
    /// Manewry zamienne tej karty wykonuje się czerwone także przy stresie ("You can execute
    /// red maneuvers even while stressed"; krok 12b.5): interfejs wysyła je z
    /// `ExecuteManeuverAs::keep_red`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub red_while_stressed: bool,
}

/// Jedna zdolność: przycisk pod kartą.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbilityDef {
    pub label: String,
    pub ops: Vec<OpDef>,
    /// Moment z [`MOMENTS`]; tylko tekst po najechaniu, bez wpływu na dostępność.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    /// `flycasual:<ścieżka pliku>` albo `card-text`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Uwaga (np. różnica FlyCasual i tekstu karty, warunek do sprawdzenia przez gracza).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Pozycja `ops` w zapisie JSON (dokładnie jeden rodzaj na pozycję).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_charge: Option<i8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<i8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shields: Option<i8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<i8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip: Option<bool>,
}

/// Zdolność gotowa do użycia (`Action::UseAbility`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ability {
    pub label: String,
    pub ops: Vec<AbilityOp>,
    pub when: Option<String>,
    pub source: Option<String>,
    pub note: Option<String>,
}

/// Manewr odsłonięty i manewry, które karta pozwala wykonać zamiast niego.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManeuverOption {
    pub from: DialManeuver,
    pub to: Vec<DialManeuver>,
}

/// Wpis karty po odczytaniu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardSet {
    pub abilities: Vec<Ability>,
    pub maneuver_options: Vec<ManeuverOption>,
    pub options_note: Option<String>,
    /// Manewry zamienne czerwone także przy stresie (`CardAbilities::red_while_stressed`).
    pub red_while_stressed: bool,
}

impl CardSet {
    /// Manewry zamienne dla manewru odsłoniętego `m` (porównanie bez koloru).
    pub fn options_for(&self, m: &Maneuver) -> impl Iterator<Item = &DialManeuver> {
        self.maneuver_options
            .iter()
            .filter(move |o| o.from.maneuver == *m)
            .flat_map(|o| o.to.iter())
    }
}

/// Odczytane wpisy pliku: piloci i ulepszenia po kluczu (strona B z sufiksem).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub pilots: BTreeMap<String, CardSet>,
    pub upgrades: BTreeMap<String, CardSet>,
    /// Odrzucone wpisy kart (do raportu budowania i dziennika aplikacji).
    pub warnings: Vec<String>,
}

/// Kod manewru z kolorem (`wtl3`, `rbl1z`, `bs0` ...) jako pozycja tarczy.
pub fn parse_maneuver(code: &str) -> Result<DialManeuver, String> {
    let mut chars = code.chars();
    let difficulty = match chars.next() {
        Some('b') => Difficulty::Blue,
        Some('w') => Difficulty::White,
        Some('r') => Difficulty::Red,
        Some('p') => Difficulty::Purple,
        _ => return Err(format!("kod manewru '{code}': brak litery koloru b/w/r/p")),
    };
    match parse_code(chars.as_str()) {
        Ok(Move::Maneuver(maneuver)) => Ok(DialManeuver {
            maneuver,
            difficulty,
        }),
        _ => Err(format!("kod manewru '{code}' nie do odczytania")),
    }
}

fn token_by_name(name: &str) -> Option<Token> {
    TOKENS.iter().find(|(n, _)| *n == name).map(|(_, t)| *t)
}

/// Nazwa żetonu w zapisie `abilities.json` (odwrotność odczytu; `None` dla namierzenia).
pub fn token_name(t: Token) -> Option<&'static str> {
    TOKENS.iter().find(|(_, x)| *x == t).map(|(n, _)| *n)
}

fn parse_op(op: &OpDef, pilot: bool) -> Result<AbilityOp, String> {
    let kinds = [
        op.card_charge.is_some(),
        op.force.is_some(),
        op.shields.is_some(),
        op.token.is_some(),
        op.flip.is_some(),
    ];
    if kinds.iter().filter(|k| **k).count() != 1 {
        return Err("pozycja ops musi mieć dokładnie jeden rodzaj".into());
    }
    if op.delta.is_some() && op.token.is_none() {
        return Err("`delta` tylko przy `token`".into());
    }
    let nonzero = |d: i8, what: &str| {
        if d == 0 {
            Err(format!("{what}: delta 0"))
        } else {
            Ok(d)
        }
    };
    Ok(match op {
        OpDef {
            card_charge: Some(d),
            ..
        } => AbilityOp::CardCharge(nonzero(*d, "card_charge")?),
        OpDef { force: Some(d), .. } => AbilityOp::Force(nonzero(*d, "force")?),
        OpDef {
            shields: Some(d), ..
        } => AbilityOp::Shields(nonzero(*d, "shields")?),
        OpDef {
            token: Some(name),
            delta,
            ..
        } => {
            let token = token_by_name(name).ok_or_else(|| format!("nieznany żeton '{name}'"))?;
            let delta = delta.ok_or_else(|| format!("żeton '{name}' bez `delta`"))?;
            AbilityOp::Token {
                token,
                delta: nonzero(delta, "token")?,
            }
        }
        OpDef {
            flip: Some(true), ..
        } if !pilot => AbilityOp::Flip,
        OpDef { flip: Some(_), .. } => {
            return Err("`flip` tylko `true` i tylko na ulepszeniu".into());
        }
        _ => unreachable!("rodzaj sprawdzony wyżej"),
    })
}

/// Odczyt wpisu jednej karty; błąd odrzuca cały wpis.
pub fn parse_card(c: &CardAbilities, pilot: bool) -> Result<CardSet, String> {
    let mut out = CardSet {
        options_note: c.options_note.clone(),
        red_while_stressed: c.red_while_stressed,
        ..CardSet::default()
    };
    for a in &c.abilities {
        let label = a.label.trim();
        if label.is_empty()
            || label.chars().count() > MAX_LABEL
            || label.chars().any(char::is_control)
        {
            return Err(format!(
                "etykieta '{}': pusta, dłuższa niż {MAX_LABEL} znaków albo ze znakiem sterującym",
                a.label
            ));
        }
        if a.ops.len() > MAX_ABILITY_OPS {
            return Err(format!(
                "'{label}': więcej niż {MAX_ABILITY_OPS} pozycji ops"
            ));
        }
        if let Some(w) = &a.when
            && !MOMENTS.contains(&w.as_str())
        {
            return Err(format!("'{label}': nieznany moment '{w}'"));
        }
        let ops = a
            .ops
            .iter()
            .map(|o| parse_op(o, pilot))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("'{label}': {e}"))?;
        out.abilities.push(Ability {
            label: label.to_string(),
            ops,
            when: a.when.clone(),
            source: a.source.clone(),
            note: a.note.clone(),
        });
    }
    for (from, to) in &c.maneuver_options {
        let from = parse_maneuver(from)?;
        let to = to
            .iter()
            .map(|t| parse_maneuver(t))
            .collect::<Result<Vec<_>, _>>()?;
        if to.is_empty() {
            return Err("pusta lista manewrów zamiennych".into());
        }
        out.maneuver_options.push(ManeuverOption { from, to });
    }
    Ok(out)
}

/// Odczyt całego pliku: wpisy z błędem odrzucone z ostrzeżeniem, reszta zostaje.
pub fn parse_all(a: &Abilities) -> Parsed {
    let mut out = Parsed::default();
    for (pilot, src, dst) in [
        (true, &a.pilots, &mut out.pilots),
        (false, &a.upgrades, &mut out.upgrades),
    ] {
        for (key, card) in src {
            match parse_card(card, pilot) {
                Ok(set) => {
                    dst.insert(key.clone(), set);
                }
                Err(e) => out.warnings.push(format!(
                    "{ABILITIES_FILE}: {} '{key}' odrzucony: {e}",
                    if pilot { "pilot" } else { "ulepszenie" }
                )),
            }
        }
    }
    out
}

/// Odczyt pliku z bajtów (dane od hosta, magazyn): każdy wpis karty osobno, więc zły wpis (zły
/// typ, liczba poza zakresem, nieznane pole w `ops`) odpada z ostrzeżeniem, a nie wywraca
/// wczytania paczki. Plik, który nie jest obiektem JSON, daje samo ostrzeżenie.
pub fn parse_bytes(bytes: &[u8]) -> Parsed {
    let mut out = Parsed::default();
    let root: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(v) => v,
        Err(e) => {
            out.warnings
                .push(format!("{ABILITIES_FILE}: plik nie do odczytania: {e}"));
            return out;
        }
    };
    let Some(root) = root.as_object() else {
        out.warnings
            .push(format!("{ABILITIES_FILE}: oczekiwany obiekt JSON"));
        return out;
    };
    for (pilot, field) in [(true, "pilots"), (false, "upgrades")] {
        let what = if pilot { "pilot" } else { "ulepszenie" };
        let Some(map) = root.get(field) else {
            continue;
        };
        let Some(map) = map.as_object() else {
            out.warnings
                .push(format!("{ABILITIES_FILE}: `{field}` nie jest obiektem"));
            continue;
        };
        for (key, v) in map {
            let card = serde_json::from_value::<CardAbilities>(v.clone())
                .map_err(|e| e.to_string())
                .and_then(|c| parse_card(&c, pilot));
            match card {
                Ok(set) => {
                    let dst = if pilot {
                        &mut out.pilots
                    } else {
                        &mut out.upgrades
                    };
                    dst.insert(key.clone(), set);
                }
                Err(e) => out
                    .warnings
                    .push(format!("{ABILITIES_FILE}: {what} '{key}' odrzucony: {e}")),
            }
        }
    }
    out
}

/// Kopia pliku bez wpisów, których nie da się odczytać (do zapisu w paczce), i ostrzeżenia.
pub fn cleaned(a: &Abilities) -> (Abilities, Vec<String>) {
    let parsed = parse_all(a);
    let keep = |src: &BTreeMap<String, CardAbilities>, ok: &BTreeMap<String, CardSet>| {
        src.iter()
            .filter(|(k, _)| ok.contains_key(*k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
    (
        Abilities {
            pilots: keep(&a.pilots, &parsed.pilots),
            upgrades: keep(&a.upgrades, &parsed.upgrades),
        },
        parsed.warnings,
    )
}

// ---------------------------------------------------------------------------------------------
// `data\ability_specs.json` (silnik zdolności v2, PLAN.md P-D14 pkt 1, krok P.13.7): programy kart.
// ---------------------------------------------------------------------------------------------

/// Nazwa pliku z programami kart w `data\`.
pub const ABILITY_SPECS_FILE: &str = "ability_specs.json";

/// Plik `ability_specs.json`: wpisy po sekcjach i kluczach jak w źródłach RON
/// (`icewing-pack\overrides\abilities\`): `xws` karty, strona B ulepszenia `<xws>-sideb`,
/// zdolność statku pod kluczem z [`ship_ability_groups`], stany i urządzenia po `xws`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbilitySpecs {
    #[serde(default)]
    pub pilots: BTreeMap<String, SpecEntry>,
    #[serde(default)]
    pub ship_abilities: BTreeMap<String, SpecEntry>,
    #[serde(default)]
    pub upgrades: BTreeMap<String, SpecEntry>,
    #[serde(default)]
    pub conditions: BTreeMap<String, SpecEntry>,
    #[serde(default)]
    pub devices: BTreeMap<String, SpecEntry>,
}

/// Wpisy po wczytaniu: `Same` rozwiązane do `Program` (kopia programu celu), zły wpis odrzucony.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpecIndex {
    pub pilots: BTreeMap<String, SpecEntry>,
    pub ship_abilities: BTreeMap<String, SpecEntry>,
    pub upgrades: BTreeMap<String, SpecEntry>,
    pub conditions: BTreeMap<String, SpecEntry>,
    pub devices: BTreeMap<String, SpecEntry>,
    /// Odrzucone wpisy (powód), do raportu i dziennika aplikacji.
    pub warnings: Vec<String>,
}

fn load_section(
    section: &str,
    v: Option<serde_json::Value>,
    warnings: &mut Vec<String>,
) -> BTreeMap<String, SpecEntry> {
    let mut out = BTreeMap::new();
    let Some(v) = v else { return out };
    let serde_json::Value::Object(map) = v else {
        warnings.push(format!(
            "{ABILITY_SPECS_FILE}: `{section}` nie jest obiektem"
        ));
        return out;
    };
    let mut same = Vec::new();
    for (key, e) in map {
        let entry = serde_json::from_value::<SpecEntry>(e)
            .map_err(|e| e.to_string())
            .and_then(|e| {
                if let SpecEntry::Program(p) = &e {
                    p.check().map_err(|x| x.to_string())?;
                }
                Ok(e)
            });
        match entry {
            Ok(SpecEntry::Same(target)) => same.push((key, target)),
            Ok(e) => {
                out.insert(key, e);
            }
            Err(e) => warnings.push(format!(
                "{ABILITY_SPECS_FILE}: {section}.{key} odrzucony: {e}"
            )),
        }
    }
    // Najpierw rozwiąż wszystkie `Same`, dopiero potem dodaj kopie do indeksu.
    // Cel musi być oryginalnym programem, także gdy jest wcześniej w kolejności.
    same.sort_unstable();
    let mut resolved = Vec::with_capacity(same.len());
    for (key, target) in same {
        match out.get(&target) {
            Some(SpecEntry::Program(p)) => {
                resolved.push((key, SpecEntry::Program(p.clone())));
            }
            _ => {
                warnings.push(format!(
                    "{ABILITY_SPECS_FILE}: {section}.{key} odrzucony: Same({target:?}) nie wskazuje programu"
                ));
            }
        }
    }
    out.extend(resolved);
    out
}

/// Odczyt pliku z bajtów (dane od hosta, magazyn): wpis po wpisie, zły wpis odpada z
/// ostrzeżeniem, reszta działa.
pub fn parse_specs_bytes(bytes: &[u8]) -> SpecIndex {
    let mut out = SpecIndex::default();
    let root: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(v) => v,
        Err(e) => {
            out.warnings
                .push(format!("{ABILITY_SPECS_FILE}: plik nie do odczytania: {e}"));
            return out;
        }
    };
    let serde_json::Value::Object(mut root) = root else {
        out.warnings
            .push(format!("{ABILITY_SPECS_FILE}: oczekiwany obiekt JSON"));
        return out;
    };
    let mut w = Vec::new();
    out.pilots = load_section("pilots", root.remove("pilots"), &mut w);
    out.ship_abilities = load_section("ship_abilities", root.remove("ship_abilities"), &mut w);
    out.upgrades = load_section("upgrades", root.remove("upgrades"), &mut w);
    out.conditions = load_section("conditions", root.remove("conditions"), &mut w);
    out.devices = load_section("devices", root.remove("devices"), &mut w);
    out.warnings = w;
    out
}

/// Zdolność statku pilotów o tej samej nazwie i tym samym tekście.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShipAbilityGroup {
    /// Klucz wpisu w `ship_abilities`.
    pub key: String,
    pub name: String,
    /// Tekst ze zwiniętymi białymi znakami.
    pub text: String,
    /// Klucze statków (posortowane, bez powtórzeń).
    pub ships: Vec<String>,
    pub pilots: usize,
}

/// Porównanie tekstów zdolności. Devastating Barrage na konfiguracji
/// i na pilocie różni się pisownią jednego słowa (USA / Wielka Brytania).
pub fn normalize_text(s: &str) -> String {
    s.split_whitespace()
        .map(|word| {
            if word == "canceled" {
                "cancelled"
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn canon(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Grupy zdolności statków pilotów, z kluczami wpisów: nazwa znormalizowana (`a-z0-9`). Gdy ta
/// sama nazwa ma kilka różnych tekstów (np. Heavy Weapon Turret), grupa z największą liczbą
/// pilotów (przy remisie pierwsza wg `xws` pilota) dostaje klucz samej nazwy, pozostałe
/// `<nazwa>-<statek pierwszego pilota>` (z `-2`, `-3` przy dalszej kolizji).
pub fn ship_ability_groups(pilots: &[crate::schema::Pilot]) -> Vec<ShipAbilityGroup> {
    // (nazwa, tekst) -> grupa w kolejności pierwszego pilota.
    let mut groups: Vec<(ShipAbilityGroup, String)> = Vec::new();
    for p in pilots {
        let Some(sa) = &p.ship_ability else { continue };
        let text = normalize_text(&sa.text);
        match groups
            .iter_mut()
            .find(|(g, _)| g.name == sa.name && g.text == text)
        {
            Some((g, _)) => {
                g.pilots += 1;
                if let Err(i) = g.ships.binary_search(&p.ship) {
                    g.ships.insert(i, p.ship.clone());
                }
            }
            None => groups.push((
                ShipAbilityGroup {
                    key: String::new(),
                    name: sa.name.clone(),
                    text,
                    ships: vec![p.ship.clone()],
                    pilots: 1,
                },
                p.ship.clone(),
            )),
        }
    }
    let mut used: Vec<String> = Vec::new();
    let mut order: Vec<usize> = (0..groups.len()).collect();
    // Największa grupa pierwsza (sort stabilny: remis zostaje w kolejności pilotów).
    order.sort_by_key(|&i| std::cmp::Reverse(groups[i].0.pilots));
    for i in order {
        let base = canon(&groups[i].0.name);
        let mut key = base.clone();
        if used.contains(&key) {
            key = format!("{base}-{}", canon(&groups[i].1));
        }
        let mut n = 2;
        while used.contains(&key) {
            key = format!("{base}-{}-{n}", canon(&groups[i].1));
            n += 1;
        }
        used.push(key.clone());
        groups[i].0.key = key;
    }
    groups.into_iter().map(|(g, _)| g).collect()
}

/// Rodzaj wpisu `conditions.json` wg linii `Types:` w tekście: urządzenie, zdalny albo stan.
pub fn condition_kind(c: &crate::schema::Condition) -> icewing_core::ability::ExtraKind {
    use icewing_core::ability::ExtraKind;
    let text = c.ability.as_deref().unwrap_or("");
    match text.lines().find(|l| l.trim_start().starts_with("Types:")) {
        Some(l) if l.contains("Remote") => ExtraKind::Remote,
        Some(l) if l.contains("Device") => ExtraKind::Device,
        _ => ExtraKind::Condition,
    }
}

/// Klucze kart w `conditions.json`, w kolejności pierwszego użycia. Dotyczy też urządzeń.
/// Zamiana zrzutu na wystrzelenie wybiera kartę bomby, której `Drop` już dodaje żeton.
pub fn referenced_conditions(p: &CardProgram) -> Vec<String> {
    use icewing_core::ability::Step;
    fn walk(steps: &[Step], out: &mut Vec<String>) {
        for step in steps {
            let key = match step {
                Step::Condition(_, key, _) => key.as_str(),
                Step::DropCommando { team, .. } => team.xws(),
                Step::LaunchSwarm(_) => "buzzdroidswarm",
                Step::DeployProbe(_) | Step::PlaceProbe => "drk1probedroid",
                Step::Drop { kind, .. } | Step::Launch { kind, .. } => kind.xws(),
                Step::If(_, yes, no) => {
                    walk(yes, out);
                    walk(no, out);
                    continue;
                }
                Step::ForEach(_, nested)
                | Step::May(_, nested)
                | Step::Later { steps: nested, .. } => {
                    walk(nested, out);
                    continue;
                }
                Step::Choose(opts) | Step::ChooseBy(_, opts) => {
                    for opt in opts {
                        walk(&opt.steps, out);
                    }
                    continue;
                }
                _ => continue,
            };
            if !out.iter().any(|x| x == key) {
                out.push(key.to_owned());
            }
        }
    }
    let mut out = Vec::new();
    for ability in &p.abilities {
        walk(&ability.steps, &mut out);
    }
    out
}
