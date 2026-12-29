//! Import listy XWS na danych kart: [`PackCatalog`] daje rdzeniowi (`icewing_core::xws`)
//! rozwiązane karty z danych w użyciu (dane efektywne), z kluczami bazowymi i punktami
//! wybranego zestawu.
//!
//! Zasady liczenia (dla XWA Standard import przekazuje uwagi bez blokowania gry):
//! - statystyki pilota (`Pilot::stats`) zastępują statystyki statku w całości;
//! - ulepszenia dodają kadłub, tarcze, zwrotność i wartość ataku w łuku z `grants` pierwszej
//!   strony i Moc ze strony; broń specjalna (`attack` pierwszej strony) trafia do
//!   `UpgradeCard::attack`;
//! - punkty eskadry to koszty pilotów; koszty ulepszeń liczą się do limitu wyposażenia;
//! - pilot ze stałym wyposażeniem dostaje je z danych (z kosztem 0), bo YASB go nie eksportuje;
//! - wymagania, koszt i skutek trafienia broni specjalnej ([`attack_terms`]) oraz ograniczenia
//!   wieżyczki ([`turret_terms`], ze zdolności statku pilota i ulepszeń) liczy import z tekstu
//!   kart (krok 12b.4, PLAN.md 12b R9); paczka ich nie zapisuje, więc `data_hash` się nie
//!   zmienia. Tekst niepasujący do wzorca daje wartości domyślne (bez wymagań, bez kosztu,
//!   zwykłe obrażenia), a `build-data` wypisuje takie karty ([`attack_terms_problem`]).

use crate::abilities as ability_data;
use icewing_core::ability::{CardProgram, ExtraCard, MAX_EXTRAS};
use icewing_core::geometry::{BaseSize as CoreSize, Direction, Maneuver, ManeuverExtra};
use icewing_core::squad::{
    ArcAttack, AttackReq, BarEntry, BarKind, CardAttack, CardRef, DialManeuver,
    Difficulty as CoreDifficulty, MAX_DIAL, MAX_UPGRADES, MAX_WEAPON_CHARGE_COST, OnHit, ShipCard,
    Squad, UpgradeCard, valid_key,
};
use icewing_core::xws::{self, Catalog, Resolved, SquadList, XwsError};

use crate::PackData;
use crate::schema::{
    BaseSize, Bearing, Cost, DialEntry, Difficulty, Pilot, PointsSet, Stat, Upgrade,
};

mod standard;

fn bar<'a>(actions: impl Iterator<Item = &'a crate::schema::Action>) -> Vec<BarEntry> {
    use icewing_core::state::ActionKind as K;
    let mut out = Vec::new();
    for a in actions {
        for (i, item) in std::iter::successors(Some(a), |a| a.linked.as_deref()).enumerate() {
            let kind = match item.kind.as_str() {
                "Barrel Roll" => BarKind::BarrelRoll,
                "Boost" => BarKind::Boost,
                "Rotate Arc" => BarKind::RotateArc,
                "SLAM" => BarKind::Slam,
                name => BarKind::Standard(match name {
                    "Focus" => K::Focus,
                    "Evade" => K::Evade,
                    "Calculate" => K::Calculate,
                    "Lock" => K::Lock,
                    "Jam" => K::Jam,
                    "Reinforce" => K::Reinforce,
                    "Cloak" => K::Cloak,
                    "Reload" => K::Reload,
                    "Coordinate" => K::Coordinate,
                    _ => continue,
                }),
            };
            let entry = BarEntry {
                kind,
                color: core_color(item.difficulty.unwrap_or(Difficulty::White)),
                linked: i != 0,
            };
            out.push(entry);
        }
    }
    out
}

fn upgrade_bar(side: Option<&crate::schema::UpgradeSide>) -> Vec<BarEntry> {
    let Some(side) = side else { return vec![] };
    // Dane często powtarzają to samo polecenie w actions i grants.
    bar(side
        .actions
        .iter()
        .chain(side.grants.iter().filter_map(|g| match &g.value {
            crate::schema::GrantValue::Action(a) if !side.actions.contains(a) => Some(a),
            _ => None,
        })))
}

fn core_color(d: Difficulty) -> CoreDifficulty {
    match d {
        Difficulty::Blue => CoreDifficulty::Blue,
        Difficulty::White => CoreDifficulty::White,
        Difficulty::Red => CoreDifficulty::Red,
        Difficulty::Purple => CoreDifficulty::Purple,
    }
}

/// Dane kart jako katalog importu, z wybranym zestawem punktów.
pub struct PackCatalog<'a> {
    pub data: &'a PackData,
    pub points: Option<&'a PointsSet>,
}

/// Kadłub, tarcze, zwrotność i Moc dodane przez ulepszenie (pierwsza strona) oraz ograniczenia
/// wieżyczki ze zdolności statku, którą karta daje (`ship_ability`, np. `vectoredcannonsrz1`).
fn apply_upgrade_stats(card: &mut ShipCard, u: &Upgrade) {
    let Some(side) = u.sides.first() else { return };
    if let Some(sa) = &side.ship_ability {
        add_turret_terms(card, &sa.text);
    }
    if u.xws == "vectoredcannonsrz1" {
        for attack in &mut card.attacks {
            if attack.arc == "Front Arc" {
                attack.arc = "Single Turret Arc".into();
            }
        }
    }
    for g in side.grants.iter().filter(|g| g.kind == "stat") {
        let amount = g.amount.unwrap_or(1);
        let target = match &g.value {
            crate::schema::GrantValue::Name(t) => t.as_str(),
            _ => continue,
        };
        match target {
            "hull" => card.hull = clamp_u16(i32::from(card.hull) + amount),
            "agility" => card.agility = clamp_u8(i32::from(card.agility) + amount),
            // Wartość ataku w łuku (np. Delta-7B: +1 w łuku przednim; Moldy Crow: nowy łuk
            // przedni 3), liczona do kości ataku w rdzeniu (etap 11).
            "attack" => {
                let arc = name(g.arc.as_deref().unwrap_or("Front Arc"));
                let room = card.attacks.len() < icewing_core::squad::MAX_ATTACKS;
                match card.attacks.iter_mut().find(|a| a.arc == arc) {
                    Some(a) => a.value = clamp_u8(i32::from(a.value) + amount),
                    None if room => card.attacks.push(ArcAttack {
                        arc,
                        value: clamp_u8(amount),
                    }),
                    None => {}
                }
            }
            _ => {}
        }
    }
    if let Some(f) = &side.force {
        // Pojemność Mocy się sumuje, odnawianie nie: największe wśród kart dających Moc
        // (docs/rules-notes.md p. 6).
        let r = recover(f.recovers);
        card.force_recover = if card.force == 0 {
            r
        } else {
            card.force_recover.max(r)
        };
        card.force = clamp_u16(i32::from(card.force) + f.value);
    }
}

impl<'a> PackCatalog<'a> {
    /// Zestaw punktów `set` (`None` = domyślny z `rulesets.json`).
    pub fn new(data: &'a PackData, set: Option<&str>) -> Self {
        PackCatalog {
            data,
            points: data.points_set(set),
        }
    }
}

/// Czyta i rozwiązuje listę XWS na danych `data` (zestaw punktów `set`, `None` = domyślny).
pub fn import(
    text: &str,
    data: &PackData,
    set: Option<&str>,
) -> Result<(SquadList, Resolved), XwsError> {
    let list = xws::parse(text)?;
    let catalog = PackCatalog::new(data, set);
    let mut resolved = resolve(&list, &catalog)?;
    if let Some(points) = catalog.points.filter(|p| p.id == crate::overlay::XWA_SET) {
        standard::check(data, points, &list, &resolved.squad, &mut resolved.warnings);
    }
    Ok((list, resolved))
}

fn resolve(list: &SquadList, catalog: &PackCatalog<'_>) -> Result<Resolved, XwsError> {
    let mut resolved = xws::resolve(list, catalog)?;
    standard::filter_razor_crest(catalog.data, &mut resolved.squad);
    let (extras, warning) = extras_for(&resolved.squad, catalog.data);
    resolved.squad.extras = extras;
    resolved.warnings.extend(warning);
    Ok(resolved)
}

/// Odtwarza karty z kluczy XWS na wersji efektywnej uzgodnionej przez graczy.
/// Porównanie całej eskadry obejmuje statystyki, paski akcji, koszty, programy,
/// wyposażenie stałe, karty stanów oraz katalog ukrytego wyboru Razor Crest.
/// Gracz nadal może zaimportować listę z ostrzeżeniami budowy eskadry.
pub fn matches_pack(squad: &Squad, data: &PackData) -> bool {
    if squad.check().is_err() {
        return false;
    }
    let default = PackCatalog::new(data, None);
    let catalog = if default.points_set() == squad.points_set {
        default
    } else {
        let Some(catalog) = data
            .points
            .values()
            .map(|p| PackCatalog {
                data,
                points: Some(p),
            })
            .find(|c| c.points_set() == squad.points_set)
        else {
            return false;
        };
        catalog
    };
    let list = SquadList {
        name: squad.name.clone(),
        description: String::new(),
        faction: squad.faction.clone(),
        points: None,
        ruleset: None,
        version: None,
        builder: None,
        obstacles: vec![],
        pilots: squad
            .ships
            .iter()
            .map(|s| xws::ListPilot {
                id: s.pilot.xws.clone(),
                ship: None,
                points: None,
                upgrades: s
                    .upgrades
                    .iter()
                    .map(|u| (u.slot.clone(), u.card.xws.clone()))
                    .collect(),
            })
            .collect(),
    };
    resolve(&list, &catalog).is_ok_and(|expected| expected.squad == *squad)
}

/// Karty stanu i urządzenia, do których odwołują się programy eskadry (Condition, Drop, Launch),
/// także przez programy samych stanów; w kolejności pierwszego odwołania. Karta bez programu
/// w danych też trafia do listy (z pustym programem), żeby stan dało się przypisać. Powyżej
/// `MAX_EXTRAS` reszta odpada z uwagą.
fn extras_for(squad: &Squad, data: &PackData) -> (Vec<ExtraCard>, Option<String>) {
    use ability_data::referenced_conditions;
    let mut programs: Vec<&CardProgram> = Vec::new();
    for ship in &squad.ships {
        programs.push(&ship.program);
        programs.push(&ship.ship_program);
        for u in &ship.upgrades {
            programs.push(&u.program);
            programs.push(&u.program_b);
        }
    }
    let mut keys: Vec<String> = Vec::new();
    let mut extras: Vec<ExtraCard> = Vec::new();
    let mut skipped = Vec::new();
    let mut queue: Vec<String> = programs
        .iter()
        .flat_map(|p| referenced_conditions(p))
        .collect();
    let mut i = 0;
    while i < queue.len() {
        let want = queue[i].clone();
        i += 1;
        let Some(c) = data.condition(&want) else {
            skipped.push(want);
            continue;
        };
        if keys.contains(&c.xws) {
            continue;
        }
        keys.push(c.xws.clone());
        let program = data.extra_program(&c.xws).cloned().unwrap_or_default();
        queue.extend(referenced_conditions(&program));
        if extras.len() >= MAX_EXTRAS {
            skipped.push(c.xws.clone());
            continue;
        }
        extras.push(ExtraCard {
            xws: c.xws.clone(),
            name: name(&c.name),
            kind: ability_data::condition_kind(c),
            program,
        });
    }
    let warning = (!skipped.is_empty()).then(|| {
        format!(
            "cards referenced by abilities but missing or over the limit: {}",
            skipped.join(", ")
        )
    });
    (extras, warning)
}

/// Pozycja tarczy z danych jako manewr rdzenia.
pub fn dial_maneuver(e: &DialEntry) -> DialManeuver {
    let s = e.speed;
    let (l, r) = (Direction::Left, Direction::Right);
    let maneuver = match e.bearing {
        Bearing::Stationary => Maneuver::straight(0),
        Bearing::Straight => Maneuver::straight(s),
        Bearing::BankLeft => Maneuver::bank(l, s),
        Bearing::BankRight => Maneuver::bank(r, s),
        Bearing::TurnLeft => Maneuver::turn(l, s),
        Bearing::TurnRight => Maneuver::turn(r, s),
        Bearing::Koiogran => Maneuver::straight(s).with_extra(ManeuverExtra::Koiogran),
        Bearing::SegnorLeft => Maneuver::bank(l, s).with_extra(ManeuverExtra::Segnor),
        Bearing::SegnorRight => Maneuver::bank(r, s).with_extra(ManeuverExtra::Segnor),
        Bearing::TallonLeft => Maneuver::turn(l, s).with_extra(ManeuverExtra::Talon),
        Bearing::TallonRight => Maneuver::turn(r, s).with_extra(ManeuverExtra::Talon),
        Bearing::ReverseStraight => Maneuver::straight(s).with_extra(ManeuverExtra::Reverse),
        Bearing::ReverseBankLeft => Maneuver::bank(l, s).with_extra(ManeuverExtra::Reverse),
        Bearing::ReverseBankRight => Maneuver::bank(r, s).with_extra(ManeuverExtra::Reverse),
    };
    let difficulty = core_color(e.difficulty);
    DialManeuver {
        maneuver,
        difficulty,
    }
}

/// Pozycja `"Attack"` będąca nagłówkiem ataku: na początku tekstu albo po spacji / kropce,
/// dalej `:`, ` (` albo koniec tekstu. Zwraca listę wymagań z nawiasu (bez nawiasów) i tekst
/// po dwukropku.
fn attack_header(text: &str) -> Option<(Option<&str>, &str)> {
    for (i, _) in text.match_indices("Attack") {
        let before_ok = text[..i]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || c == '.' || c == ':');
        if !before_ok {
            continue;
        }
        let after = &text[i + "Attack".len()..];
        if after.trim().is_empty() {
            return Some((None, ""));
        }
        if let Some(rest) = after.strip_prefix(':') {
            // Alternatywny nagłówek XX-23 w YASB: wymagania są w dodatkowej
            // parze nawiasów kwadratowych, po której od razu następuje koszt.
            if let Some(inner) = rest.trim_start().strip_prefix('[')
                && inner.starts_with('[')
                && let Some(close) = inner.find("]]")
            {
                return Some((Some(&inner[..=close]), &inner[close + 2..]));
            }
            return Some((None, rest));
        }
        if let Some(inner) = after.strip_prefix(" (")
            && let Some(close) = inner.find(')')
            && let Some(rest) = inner[close + 1..].strip_prefix(':')
        {
            return Some((Some(&inner[..close]), rest));
        }
    }
    None
}

/// Symbole `[...]` w tekście w kolejności i tekst między nimi.
fn symbols(text: &str) -> (Vec<&str>, String) {
    let (mut out, mut rest) = (Vec::new(), String::new());
    let mut s = text;
    while let Some(open) = s.find('[') {
        rest.push_str(&s[..open]);
        let Some(close) = s[open..].find(']') else {
            rest.push_str(&s[open..]);
            return (out, rest);
        };
        out.push(&s[open + 1..open + close]);
        s = &s[open + close + 1..];
    }
    rest.push_str(s);
    (out, rest)
}

/// Wymagania z nawiasu nagłówka (`[Lock]`, `[Calculate] or [Lock]`, `[Focus], [Calculate], or
/// [Lock]`); nieznany symbol albo inny tekst = powód niedopasowania.
fn requirements(inner: &str) -> Result<AttackReq, String> {
    let (syms, rest) = symbols(inner);
    let mut req = AttackReq::default();
    for s in &syms {
        match *s {
            "Lock" => req.lock = true,
            "Focus" => req.focus = true,
            "Calculate" => req.calculate = true,
            other => return Err(format!("nieznane wymaganie [{other}]")),
        }
    }
    let filler = rest
        .split(|c: char| c == ',' || c.is_whitespace())
        .all(|w| w.is_empty() || w == "or");
    if syms.is_empty() || !filler {
        return Err(format!("nierozpoznane wymagania \"{inner}\""));
    }
    Ok(req)
}

/// `Spend N [Charge]` zaraz po dwukropku nagłówka (0, gdy go nie ma).
fn charge_cost(after_header: &str) -> u8 {
    let Some(rest) = after_header.trim_start().strip_prefix("Spend ") else {
        return 0;
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let tail = &rest[digits.len()..];
    match digits.parse::<u8>() {
        Ok(n) if tail.starts_with(" [Charge]") => n.min(MAX_WEAPON_CHARGE_COST),
        _ => 0,
    }
}

/// Wynik parsowania tekstu broni: wymagania, koszt, skutek trafienia i powód niedopasowania
/// (pierwszy znaleziony).
fn parse_attack_terms(ability: &str) -> (AttackReq, u8, OnHit, Option<String>) {
    let mut problem = None;
    let lower = ability.to_lowercase();
    let mut on_hit = OnHit::Damage;
    for (phrase, kind) in [
        ("inflict ion tokens instead of damage", OnHit::Ion),
        ("inflict tractor tokens instead of damage", OnHit::Tractor),
        ("inflict jam tokens instead of damage", OnHit::Jam),
        // Magpulse Warheads, XX-23 S-Thread Tracers: program trafienia działa
        // niezależnie od obrażeń z wyników kości.
        (
            "then cancel all [hit]/[critical hit] results",
            OnHit::NoDamage,
        ),
        ("then cancel all dice results", OnHit::NoDamage),
    ] {
        if lower.contains(phrase) {
            on_hit = kind;
        }
    }
    let (mut req, mut cost) = (AttackReq::default(), 0);
    match attack_header(ability) {
        None => problem = Some("brak nagłówka \"Attack\"".to_string()),
        Some((inner, after)) => {
            if let Some(inner) = inner {
                match requirements(inner) {
                    Ok(r) => req = r,
                    Err(e) => problem = Some(e),
                }
            }
            cost = charge_cost(after);
        }
    }
    if problem.is_none() && on_hit == OnHit::Damage && lower.contains("instead of damage") {
        problem = Some("nieznany skutek \"instead of damage\"".to_string());
    }
    // Inna forma "cancel all" niż dwie rozpoznane wyżej (`OnHit::NoDamage`).
    if problem.is_none() && on_hit != OnHit::NoDamage && lower.contains("cancel all") {
        problem = Some("trafienie anuluje wszystkie wyniki (\"cancel all\")".to_string());
    }
    (req, cost, on_hit, problem)
}

/// Wymagania, koszt w ładunkach i skutek trafienia broni specjalnej z tekstu strony A karty
/// (krok 12b.4, PLAN.md 12b R9): nagłówek `Attack ([A], [B], or [C])` w dowolnym miejscu
/// tekstu (wystarczy jeden z żetonów), `Spend N [Charge]` zaraz po jego dwukropku, `inflict
/// ion|tractor|jam tokens instead of damage`, `Then cancel all [Hit]/[Critical Hit] results`
/// albo `Then cancel all dice results` (`OnHit::NoDamage`, krok 12b.5). Tekst niepasujący:
/// wartości domyślne.
pub fn attack_terms(ability: &str) -> (AttackReq, u8, OnHit) {
    let (req, cost, on_hit, _) = parse_attack_terms(ability);
    (req, cost, on_hit)
}

/// Powód, dla którego tekst broni nie pasuje do wzorca [`attack_terms`] (`None`: pasuje).
/// Do raportu `build-data`.
pub fn attack_terms_problem(ability: &str) -> Option<String> {
    parse_attack_terms(ability).3
}

/// Ograniczenia wieżyczki ze zdolności statku lub pilota (krok 12b.4, R9): "rotate your [Single Turret
/// Arc] indicator only to your [Front Arc] or [Rear Arc]" i sloty z "treat the [Front Arc]
/// requirement of your equipped [Missile]/[Cannon] upgrades as [Single Turret Arc]".
pub fn turret_terms(text: &str) -> (bool, Vec<String>) {
    const ONLY: &str =
        "rotate your [single turret arc] indicator only to your [front arc] or [rear arc]";
    const AUTOMATED: &str =
        "only rotate your [single turret arc] to your [front arc] or [rear arc]";
    // TIE/sf w Evacuation of D'Qar ma dodatkowe słowo „arc” po symbolu.
    const EVACUATION: &str =
        "only rotate your [single turret arc] arc to your [front arc] or [rear arc]";
    const TREAT: &str = "treat the [front arc] requirement of your equipped ";
    const AS: &str = " upgrades as [single turret arc]";
    // Hodo (XWA Special Operatives): warunek na typ ataku zamiast wyposażenia.
    const PERFORM: &str = "while you perform a ";
    const REQUIRE: &str =
        " attack, you must treat the [front arc] requirement as [single turret arc]";
    let lower = text.to_lowercase();
    let front_rear =
        lower.contains(ONLY) || lower.contains(AUTOMATED) || lower.contains(EVACUATION);
    let mut slots = Vec::new();
    // Małe litery ASCII nie zmieniają pozycji bajtów w tekście z danych (ASCII).
    if lower.len() == text.len()
        && let Some(start) = lower.find(TREAT).map(|i| i + TREAT.len())
        && let Some(end) = lower[start..].find(AS).map(|i| start + i)
    {
        let (syms, rest) = symbols(&text[start..end]);
        if rest.chars().all(|c| c == '/' || c.is_whitespace()) {
            slots = syms.into_iter().map(name).collect();
        }
    } else if lower.len() == text.len()
        && let Some(start) = lower.find(PERFORM).map(|i| i + PERFORM.len())
        && let Some(end) = lower[start..].find(REQUIRE).map(|i| start + i)
    {
        let (syms, rest) = symbols(&text[start..end]);
        if rest.split_whitespace().all(|word| word == "or") {
            slots = syms.into_iter().map(name).collect();
        }
    }
    (front_rear, slots)
}

/// Dokłada ograniczenia wieżyczki z tekstu zdolności statku do karty (sloty bez powtórzeń,
/// najwyżej [`MAX_UPGRADES`]).
fn add_turret_terms(card: &mut ShipCard, text: &str) {
    let (front_rear, slots) = turret_terms(text);
    card.turret_front_rear |= front_rear;
    for s in slots {
        if !card.turret_slots.contains(&s) && card.turret_slots.len() < MAX_UPGRADES {
            card.turret_slots.push(s);
        }
    }
}

fn clamp_u16(v: i32) -> u16 {
    u16::try_from(v.max(0)).unwrap_or(u16::MAX)
}

/// Odnawianie z danych (`recovers`, brak = 0) w zakresie `RECOVER_RANGE` rdzenia.
fn recover(v: Option<i32>) -> i8 {
    let r = icewing_core::squad::RECOVER_RANGE;
    let v = v
        .unwrap_or(0)
        .clamp(i32::from(*r.start()), i32::from(*r.end()));
    i8::try_from(v).unwrap_or(0)
}

/// Zasięg broni z danych w zakresie rdzenia (0..=`MAX_WEAPON_RANGE`).
fn clamp_range(v: i32) -> u8 {
    clamp_u8(v.min(i32::from(icewing_core::squad::MAX_WEAPON_RANGE)))
}

fn clamp_u8(v: i32) -> u8 {
    u8::try_from(v.max(0)).unwrap_or(u8::MAX)
}

fn stat(stats: &[Stat], kind: &str) -> Option<i32> {
    stats.iter().find(|s| s.kind == kind).map(|s| s.value)
}

/// Nazwa z danych przycięta do limitu rdzenia, bez znaków sterujących.
fn name(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    let max = icewing_core::squad::MAX_LABEL_LEN;
    if s.len() <= max {
        return s;
    }
    let mut cut = max;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s[..cut].to_string()
}

/// `canonicalize` z YASB: małe litery, tylko `[a-z0-9]`.
fn canonicalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn shield_change(u: &Upgrade) -> i64 {
    u.sides
        .first()
        .into_iter()
        .flat_map(|s| &s.grants)
        .filter(|g| {
            g.kind == "stat" && matches!(&g.value, crate::GrantValue::Name(s) if s == "shields")
        })
        .map(|g| i64::from(g.amount.unwrap_or(1)))
        .sum()
}

/// Nie obcinamy ujemnych wyników cząstkowych. Przy zerowej liczbie tarcz
/// Angled Deflectors i Shield Upgrade znoszą się w obu kolejnościach.
fn shield_value<'a>(
    pilot: &Pilot,
    chassis: &crate::Ship,
    cards: impl Iterator<Item = &'a Upgrade>,
) -> i64 {
    let base = pilot
        .stats
        .as_ref()
        .map_or(chassis.shields, |stats| stat(stats, "shields").unwrap_or(0));
    i64::from(base) + cards.map(shield_change).sum::<i64>()
}

impl PackCatalog<'_> {
    fn apply_upgrade(&self, card: &mut ShipCard, u: &Upgrade) {
        apply_upgrade_stats(card, u);
        if shield_change(u) != 0
            && let Some(pilot) = self.data.pilot(&card.pilot.xws)
            && let Some(chassis) = self.data.ship(&card.ship.xws)
        {
            let cards = card
                .upgrades
                .iter()
                .filter_map(|equipped| self.data.upgrade(&equipped.card.xws))
                .chain(std::iter::once(u));
            card.shields = shield_value(pilot, chassis, cards).clamp(0, i64::from(u16::MAX)) as u16;
        }
        // Konfiguracje ze zdolnością zastępczą wyłączają dotychczasową nawet
        // wtedy, gdy nowa wymaga obsługi ręcznej (np. Vectored Cannons).
        if let Some(sa) = u.sides.first().and_then(|side| side.ship_ability.as_ref()) {
            card.ship_ability_name = Some(name(&sa.name));
            card.ship_program = self
                .data
                .ship_program(&sa.name, &sa.text)
                .cloned()
                .unwrap_or_default();
        }
    }

    fn upgrade_points(&self, u: &Upgrade, card: &ShipCard) -> u16 {
        let Some(p) = self.points.and_then(|s| s.upgrades.get(&u.xws)) else {
            return 0;
        };
        match &p.cost {
            Cost::Fixed(c) => clamp_u16(*c),
            Cost::Variable { variable, values } => {
                let key = match variable.to_ascii_lowercase().as_str() {
                    "agility" => card.agility.to_string(),
                    "initiative" => card.initiative.to_string(),
                    "size" | "base" => match card.size {
                        CoreSize::Small => "small".into(),
                        CoreSize::Medium => "medium".into(),
                        CoreSize::Large => "large".into(),
                    },
                    _ => String::new(),
                };
                let v = values
                    .get(&key)
                    .or_else(|| values.get(&key.to_ascii_uppercase()))
                    .copied()
                    .or_else(|| values.values().copied().min())
                    .unwrap_or(0);
                clamp_u16(v)
            }
        }
    }

    fn upgrade_card(&self, u: &Upgrade, card: &ShipCard, standard: bool) -> UpgradeCard {
        let side = u.sides.first();
        // Strona B karty dwustronnej: ładunki i odnawianie liczą się z aktywnej strony.
        let side_b = u.sides.get(1);
        let charges = |s: Option<&crate::schema::UpgradeSide>| {
            s.and_then(|s| s.charges.as_ref())
                .map_or(0, |c| clamp_u16(c.value))
        };
        let charge_recover = |s: Option<&crate::schema::UpgradeSide>| {
            recover(s.and_then(|s| s.charges.as_ref()).and_then(|c| c.recovers))
        };
        UpgradeCard {
            illicit_options: if u.xws == "razorcrest" {
                self.data
                    .upgrades
                    .iter()
                    .filter(|o| {
                        o.slot == "Illicit"
                            && o.limited == 0
                            && !o.standard_loadout_only
                            && o.xws != u.xws
                            && !card.upgrades.iter().any(|known| known.card.xws == o.xws)
                            && self.points.is_none_or(|set| {
                                set.id != crate::overlay::XWA_SET
                                    || set.upgrades.contains_key(&o.xws)
                            })
                    })
                    .map(|o| self.upgrade_card(o, card, true))
                    .collect()
            } else {
                Vec::new()
            },
            card: CardRef {
                xws: u.xws.clone(),
                name: name(&u.name),
            },
            slot: name(&u.slot),
            points: if standard {
                0
            } else {
                self.upgrade_points(u, card)
            },
            charges: charges(side),
            dual: u.dual || u.sides.len() > 1,
            charge_recover: charge_recover(side),
            charges_b: charges(side_b),
            charge_recover_b: charge_recover(side_b),
            program: self
                .data
                .upgrade_program(&u.xws, false)
                .cloned()
                .unwrap_or_default(),
            bar: [upgrade_bar(side), upgrade_bar(side_b)],
            program_b: self
                .data
                .upgrade_program(&u.xws, true)
                .cloned()
                .unwrap_or_default(),
            // Starsze paczki zapisywały zmieniony łuk jako osobną broń.
            attack: side
                .filter(|_| u.xws != "vectoredcannonsrz1")
                .and_then(|s| s.attack.as_ref())
                .map(|a| {
                    let text = side.and_then(|s| s.ability.as_deref()).unwrap_or("");
                    let (requires, charge_cost, on_hit) = attack_terms(text);
                    CardAttack {
                        arc: name(&a.arc),
                        value: clamp_u8(a.value),
                        min_range: clamp_range(a.minrange.unwrap_or(1)),
                        max_range: clamp_range(a.maxrange.unwrap_or(3))
                            .max(clamp_range(a.minrange.unwrap_or(1))),
                        ordnance: a.ordnance,
                        requires,
                        charge_cost,
                        on_hit,
                    }
                }),
        }
    }

    fn find_upgrade(&self, xws: &str, slot: &str) -> Option<&Upgrade> {
        self.data.upgrade(xws).or_else(|| {
            // Klucz YASB dla nazwy z nawiasem ma sufiks slotu.
            let k = format!("{xws}-{}", canonicalize(slot));
            valid_key(&k).then(|| self.data.upgrade(&k)).flatten()
        })
    }

    fn ship_card(&self, p: &Pilot) -> Result<ShipCard, String> {
        let ship = self.data.ship(&p.ship).ok_or_else(|| {
            format!(
                "pilot '{}': ship '{}' is not in the card data",
                p.xws, p.ship
            )
        })?;
        let size = match ship.size {
            BaseSize::Small => CoreSize::Small,
            BaseSize::Medium => CoreSize::Medium,
            BaseSize::Large => CoreSize::Large,
            BaseSize::Huge => {
                return Err(format!("{}: huge ships are not supported", name(&p.name)));
            }
        };
        let stats = p.stats.as_deref().unwrap_or(&ship.stats);
        let own = p.stats.is_some();
        let attacks = stats
            .iter()
            .filter(|s| s.kind == "attack")
            .take(icewing_core::squad::MAX_ATTACKS)
            .map(|s| ArcAttack {
                arc: name(s.arc.as_deref().unwrap_or("Front Arc")),
                value: clamp_u8(s.value),
            })
            .collect();
        let or_ship = |kind: &str, ship_value: i32| {
            stat(stats, kind).unwrap_or(if own { 0 } else { ship_value })
        };
        let points = self.points.and_then(|s| s.pilots.get(&p.xws));
        let dial = p
            .dial
            .as_deref()
            .unwrap_or(&ship.dial)
            .iter()
            .take(MAX_DIAL)
            .map(dial_maneuver)
            .collect();
        let mut card = ShipCard {
            pilot: CardRef {
                xws: p.xws.clone(),
                name: name(&p.name),
            },
            ship: CardRef {
                xws: ship.xws.clone(),
                name: name(&ship.name),
            },
            faction: p.faction.clone(),
            size,
            initiative: clamp_u8(p.initiative),
            points: points.map_or(0, |x| clamp_u16(x.cost)),
            loadout: points.and_then(|x| x.loadout).map_or(0, clamp_u16),
            limited: clamp_u8(p.limited),
            attacks,
            agility: clamp_u8(or_ship("agility", ship.agility)),
            hull: clamp_u16(stat(stats, "hull").unwrap_or(ship.hull)),
            shields: clamp_u16(or_ship("shields", ship.shields)),
            charges: p.charges.as_ref().map_or(0, |c| clamp_u16(c.value)),
            force: p.force.as_ref().map_or(0, |f| clamp_u16(f.value)),
            dial,
            upgrades: Vec::new(),
            charge_recover: recover(p.charges.as_ref().and_then(|c| c.recovers)),
            force_recover: recover(p.force.as_ref().and_then(|f| f.recovers)),
            turret_front_rear: false,
            turret_slots: Vec::new(),
            program: self.data.pilot_program(&p.xws).cloned().unwrap_or_default(),
            bar: Some(bar(p.actions.iter())),
            ship_ability_name: p.ship_ability.as_ref().map(|sa| name(&sa.name)),
            droid: p
                .keywords
                .iter()
                .chain(&ship.keywords)
                .any(|k| k.eq_ignore_ascii_case("Droid")),
            ship_program: p
                .ship_ability
                .as_ref()
                .and_then(|sa| self.data.ship_program(&sa.name, &sa.text))
                .cloned()
                .unwrap_or_default(),
        };
        if let Some(sa) = &p.ship_ability {
            add_turret_terms(&mut card, &sa.text);
        }
        if let Some(text) = &p.ability {
            add_turret_terms(&mut card, text);
        }
        Ok(card)
    }
}

impl Catalog for PackCatalog<'_> {
    fn pilot(&self, xws: &str) -> Result<Option<ShipCard>, String> {
        let Some(p) = self.data.pilot(xws) else {
            return Ok(None);
        };
        let mut card = self.ship_card(p)?;
        let standard = p.standard_loadout.clone().or_else(|| {
            self.points
                .and_then(|s| s.pilots.get(&p.xws))
                .and_then(|x| x.standard_loadout.clone())
        });
        for k in standard.unwrap_or_default() {
            match self.data.upgrade(&k) {
                Some(u) => {
                    let uc = self.upgrade_card(u, &card, true);
                    self.apply_upgrade(&mut card, u);
                    card.upgrades.push(uc);
                }
                None => {
                    return Err(format!(
                        "{}: standard loadout card '{k}' is not in the card data",
                        name(&p.name)
                    ));
                }
            }
        }
        Ok(Some(card))
    }

    fn upgrade(&self, xws: &str, slot: &str, ship: &ShipCard) -> Option<UpgradeCard> {
        let u = self.find_upgrade(xws, slot)?;
        Some(self.upgrade_card(u, ship, false))
    }

    fn upgrade_stats(&self, xws: &str, ship: &mut ShipCard) {
        if let Some(u) = self.data.upgrade(xws) {
            self.apply_upgrade(ship, u);
        }
    }

    fn ship(&self, xws: &str) -> Option<String> {
        self.data.ship(xws).map(|s| s.xws.clone())
    }

    fn points_set(&self) -> String {
        match self.points {
            Some(s) if !s.revision.is_empty() => format!("{} {}", s.id, s.revision),
            Some(s) => s.id.clone(),
            None => "no points".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_import_keeps_linked_actions_and_deduplicates_grants() {
        use icewing_core::state::ActionKind::{Evade, Reload};
        let side:crate::schema::UpgradeSide=serde_json::from_value(serde_json::json!({
            "title":"Closed","type":"Configuration",
            "actions":[{"type":"Reload","difficulty":"red"}],
            "grants":[
                {"type":"action","value":{"type":"Reload","difficulty":"red"}},
                {"type":"action","value":{"type":"Barrel Roll","linked":{"type":"Evade","difficulty":"red"}}}
            ]
        })).unwrap();
        assert_eq!(
            upgrade_bar(Some(&side)),
            [
                BarEntry {
                    kind: BarKind::Standard(Reload),
                    color: CoreDifficulty::Red,
                    linked: false
                },
                BarEntry {
                    kind: BarKind::BarrelRoll,
                    color: CoreDifficulty::White,
                    linked: false
                },
                BarEntry {
                    kind: BarKind::Standard(Evade),
                    color: CoreDifficulty::Red,
                    linked: true
                },
            ]
        );
    }

    fn upgrade_with_force(value: i32, recovers: i32) -> Upgrade {
        serde_json::from_value(serde_json::json!({
            "xws": "forceup", "name": "Force Up", "limited": 0, "slot": "Force Power",
            "sides": [{"title": "Force Up", "type": "Force Power",
                       "force": {"value": value, "recovers": recovers}}],
            "rulesets": ["XWA"], "sources": ["lua"]
        }))
        .unwrap()
    }

    fn base_card(force: u16, force_recover: i8) -> ShipCard {
        let r = |x: &str| CardRef {
            xws: x.into(),
            name: x.into(),
        };
        ShipCard {
            pilot: r("p"),
            ship: r("s"),
            faction: "rebelalliance".into(),
            size: CoreSize::Small,
            initiative: 1,
            points: 1,
            loadout: 0,
            limited: 0,
            attacks: Vec::new(),
            agility: 1,
            hull: 1,
            shields: 0,
            charges: 0,
            force,
            dial: Vec::new(),
            upgrades: Vec::new(),
            charge_recover: 0,
            force_recover,
            turret_front_rear: false,
            turret_slots: Vec::new(),
            program: Default::default(),
            bar: Default::default(),
            ship_program: Default::default(),
            ship_ability_name: None,
            droid: false,
        }
    }

    const L: AttackReq = AttackReq {
        lock: true,
        focus: false,
        calculate: false,
    };
    const F: AttackReq = AttackReq {
        lock: false,
        focus: true,
        calculate: false,
    };
    const C: AttackReq = AttackReq {
        lock: false,
        focus: false,
        calculate: true,
    };
    const NONE: AttackReq = AttackReq {
        lock: false,
        focus: false,
        calculate: false,
    };

    /// Teksty dosłownie z `pack\data\upgrades.json` (2026-12-02), po jednym na każdą formę
    /// z PLAN.md 12b R9: (klucz, tekst, wymagania, koszt, skutek, pasuje do wzorca).
    const FORMS: &[(&str, &str, AttackReq, u8, OnHit, bool)] = &[
        (
            "protontorpedoes",
            "Attack ([Lock]): Spend 1 [Charge]. Change 1 [Hit] result to a [Critical Hit] result.",
            L,
            1,
            OnHit::Damage,
            true,
        ),
        (
            "protonrockets",
            "Attack ([Focus]): Spend 1 [Charge].",
            F,
            1,
            OnHit::Damage,
            true,
        ),
        (
            "energyshellcharges",
            "Attack ([Calculate]): Spend 1 [Charge]. While you perform this attack, you may spend 1 calculate token to change 1 [Focus] result to a [Critical Hit] result. Action: Reload this card.",
            C,
            1,
            OnHit::Damage,
            true,
        ),
        (
            "multimissilepods",
            "Attack ([Calculate] or [Lock]): Spend 1 [Charge]. If the defender is in your [Front Arc], you may spend 1 [Charge] to roll 1 additional attack die. If the defender is in your [Bullseye Arc], you may spend up to 2 [Charge] to roll that many additional attack dice instead.",
            AttackReq {
                lock: true,
                focus: false,
                calculate: true,
            },
            1,
            OnHit::Damage,
            true,
        ),
        (
            "xx23sthreadtracers",
            "Attack ([Focus], [Calculate], or [Lock]): Spend 1 [Charge]. If this attack hits, each friendly ship at range 1-3 of the defender may acquire a lock on the defender. Then cancel all dice results.",
            AttackReq {
                lock: true,
                focus: true,
                calculate: true,
            },
            1,
            OnHit::NoDamage,
            true,
        ),
        (
            "seekermissiles-swz103",
            "Attack ([Lock]): During the Modify Attack Dice step, you may spend up to 2 additional [Charge]. Change one [Focus] result to a [Hit] result for each [Charge] spent in this way.",
            L,
            0,
            OnHit::Damage,
            true,
        ),
        (
            "underslungblastercannon",
            "After an enemy ship executes a maneuver, you may perform this attack against it as a bonus attack. Attack ([Lock]):Your dice can be modified only by spending a lock for the default effect.",
            L,
            0,
            OnHit::Damage,
            true,
        ),
        (
            "protoncannons",
            "Attack: Spend 2 [Charge]. Change 1 [Focus] or [Hit] result to a [Critical Hit] result.",
            NONE,
            2,
            OnHit::Damage,
            true,
        ),
        (
            "saturationrockets-alphaclassstarwing",
            "Attack: Spend 2 [Charge]. If the defender is in your [Front Arc], you may spend 1 additional [Charge] to roll 1 additional attack die. After this attack, you may spend 1 [Charge] to perform this attack as a bonus attack against a different target at range 0-1 of the defender without paying the [Charge] cost.",
            NONE,
            2,
            OnHit::Damage,
            true,
        ),
        (
            "hotshottailblaster",
            "This attack can be performed at range 0. Attack: Spend 1 [Charge].",
            NONE,
            1,
            OnHit::Damage,
            true,
        ),
        (
            "ioncannon",
            "Attack: If this attack hits, spend 1 [Hit] or [Critical Hit] result to cause the defender to suffer 1 [Hit] damage. All remaining [Hit]/[Critical Hit] results inflict ion tokens instead of damage.",
            NONE,
            0,
            OnHit::Ion,
            true,
        ),
        (
            "ionmissiles",
            "Attack ([Lock]): Spend 1 [Charge]. If this attack hits, spend 1 [Hit] or [Critical Hit] result to cause the defender to suffer 1 [Hit] damage. All remaining [Hit]/[Critical Hit] results inflict ion tokens instead of damage.",
            L,
            1,
            OnHit::Ion,
            true,
        ),
        (
            "tractorbeam",
            "Attack: If this attack hits, all [Hit]/[Critical Hit] results inflict tractor tokens instead of damage.",
            NONE,
            0,
            OnHit::Tractor,
            true,
        ),
        (
            "jammingbeam",
            "Attack: If this attack hits, all [Hit]/[Critical Hit] results inflict jam tokens instead of damage.",
            NONE,
            0,
            OnHit::Jam,
            true,
        ),
        ("dorsalturret", "Attack", NONE, 0, OnHit::Damage, true),
        (
            "foresight",
            "After an enemy ship executes a maneuver, you may spend 1 [Force] to perform this attack against it as a bonus attack. Attack: You may change 1 [Focus] result to a [Hit] result; your dice cannot be modified otherwise.",
            NONE,
            0,
            OnHit::Damage,
            true,
        ),
        (
            "heavylasercannon",
            "Attack: After the Modify Attack Dice step, change all [Critical Hit] results to [Hit] results.",
            NONE,
            0,
            OnHit::Damage,
            true,
        ),
        (
            "magpulsewarheads",
            "Attack ([Lock]): Spend 1 [Charge]. If this attack hits, the defender suffers 1 [Critical Hit] damage and gains 1 deplete and 1 jam token. Then cancel all [Hit]/[Critical Hit] results.",
            L,
            1,
            OnHit::NoDamage,
            true,
        ),
        (
            "vectoredcannonsrz1",
            "Gain a [Single Turret Arc] indicator. Treat the arc requirement of your [Front Arc] primary attack as [Single Turret Arc]. Replace your Vectored Thrusters ship ability with the following:",
            NONE,
            0,
            OnHit::Damage,
            false,
        ),
    ];

    #[test]
    fn attack_terms_every_form_from_pack() {
        for (xws, text, req, cost, on_hit, matched) in FORMS {
            assert_eq!(attack_terms(text), (*req, *cost, *on_hit), "{xws}");
            assert_eq!(
                attack_terms_problem(text).is_none(),
                *matched,
                "{xws}: {:?}",
                attack_terms_problem(text)
            );
        }
    }

    #[test]
    fn attack_terms_cancel_all_is_no_damage() {
        // Decyzja kierownika w 12b.5: "Then cancel all ..." = trafienie bez obrażeń
        // (`OnHit::NoDamage`), skutek karty gracz robi sam. Teksty dosłownie z
        // `pack\data\upgrades.json` (2026-12-02).
        let magpulse = "Attack ([Lock]): Spend 1 [Charge]. If this attack hits, the defender suffers 1 [Critical Hit] damage and gains 1 deplete and 1 jam token. Then cancel all [Hit]/[Critical Hit] results.";
        let xx23 = "Attack ([Focus], [Calculate], or [Lock]): Spend 1 [Charge]. If this attack hits, each friendly ship at range 1-3 of the defender may acquire a lock on the defender. Then cancel all dice results.";
        for t in [magpulse, xx23] {
            assert_eq!(attack_terms(t).1, 1);
            assert_eq!(attack_terms(t).2, OnHit::NoDamage);
            assert_eq!(attack_terms_problem(t), None);
        }
        assert_eq!(attack_terms(magpulse).0, L);
        let yasb = "Attack: [[Focus], [Calculate], or [Lock]]Spend 1 [Charge]. Then cancel all dice results.";
        assert_eq!(attack_terms(yasb), attack_terms(xx23));
        assert_eq!(attack_terms_problem(yasb), None);
        // Inna forma "cancel all" zostaje w raporcie, skutek domyślny.
        let other = "Attack: Spend 1 [Charge]. Then cancel all [Hit] results.";
        assert_eq!(attack_terms(other).2, OnHit::Damage);
        assert!(attack_terms_problem(other).is_some());
    }

    #[test]
    fn attack_terms_unknown_forms_get_defaults() {
        // Nieznany symbol w nawiasie: wartości domyślne wymagań i powód w raporcie.
        let t = "Attack ([Force]): Spend 1 [Charge].";
        assert_eq!(attack_terms(t), (NONE, 1, OnHit::Damage));
        assert!(attack_terms_problem(t).is_some_and(|p| p.contains("[Force]")));
        // "Spend" nie zaraz po nagłówku nie jest kosztem; koszt przycięty do limitu rdzenia.
        assert_eq!(attack_terms("Attack: Roll. Spend 1 [Charge].").1, 0);
        assert_eq!(
            attack_terms("Attack: Spend 40 [Charge].").1,
            MAX_WEAPON_CHARGE_COST
        );
        // Nieznany żeton zamiast obrażeń.
        let t = "Attack: All results inflict stress tokens instead of damage.";
        assert_eq!(attack_terms(t).2, OnHit::Damage);
        assert!(attack_terms_problem(t).is_some());
        assert!(attack_terms_problem("").is_some());
    }

    #[test]
    fn turret_terms_from_ship_abilities() {
        // Teksty `ship_ability` z `pack\data\pilots.json` i `upgrades.json` (2026-12-02).
        let sf = "You can rotate your [Single Turret Arc] indicator only to your [Front Arc] or [Rear Arc]. You must treat the [Front Arc] requirement of your equipped [Missile] upgrades as [Single Turret Arc].";
        assert_eq!(turret_terms(sf), (true, vec!["Missile".to_string()]));
        let evacuation = "After you perform an action, you may perform a white [Rotate Arc] action. You can only rotate your [Single Turret Arc] arc to your [Front Arc] or [Rear Arc]. You must treat the [Front Arc] requirement of your equipped [Missile] upgrades as [Single Turret Arc].";
        assert_eq!(
            turret_terms(evacuation),
            (true, vec!["Missile".to_string()])
        );
        let rb = "You can rotate your [Single Turret Arc] indicator only to your [Front Arc] or [Rear Arc]. You must treat the [Front Arc] requirement of your equipped [Cannon] upgrades as [Single Turret Arc].";
        assert_eq!(turret_terms(rb), (true, vec!["Cannon".to_string()]));
        let rz2 = "You can rotate your [Single Turret Arc] indicator only to your [Front Arc] or [Rear Arc]. After you perform an action, you may perform a red [Boost] or red [Rotate Arc] action.";
        assert_eq!(turret_terms(rz2), (true, Vec::new()));
        let rz1 = "During the System Phase, you may perform a red [Boost] or red [Rotate Arc] action. You can rotate your [Single Turret Arc] indicator only to your [Front Arc] or [Rear Arc].";
        assert_eq!(turret_terms(rz1), (true, Vec::new()));
        // Forma z PLAN.md R9 z dwoma slotami.
        let both = "Treat the [Front Arc] requirement of your equipped [Missile]/[Cannon] upgrades as [Single Turret Arc].";
        assert_eq!(
            turret_terms(both),
            (false, vec!["Missile".to_string(), "Cannon".to_string()])
        );
        let hodo = "While you perform a [Missile] or [Torpedo] attack, you must treat the [Front Arc] requirement as [Single Turret Arc] for that attack.";
        assert_eq!(
            turret_terms(hodo),
            (false, vec!["Missile".to_string(), "Torpedo".to_string()])
        );
        assert!(turret_terms(&hodo.replace("must", "may")).1.is_empty());
        assert_eq!(turret_terms("Gain 1 focus token."), (false, Vec::new()));
        // Zdolność statku z ulepszenia (Vectored Cannons RZ-1) trafia do karty statku.
        let mut card = base_card(0, 0);
        add_turret_terms(&mut card, sf);
        add_turret_terms(&mut card, both);
        assert!(card.turret_front_rear);
        assert_eq!(card.turret_slots, ["Missile", "Cannon"]);
    }

    #[test]
    fn xwa_force_recover_does_not_stack() {
        // docs/rules-notes.md p. 6 (RR CHARGES, Force Charge): pojemność Mocy z kart się sumuje,
        // symbole odnawiania nie; statek odnawia największą liczbę wśród kart dających Moc.
        // FlyCasual (FRC-1) bierze odnawianie tylko z karty pilota.
        let mut card = base_card(1, 1);
        apply_upgrade_stats(&mut card, &upgrade_with_force(1, 1));
        assert_eq!((card.force, card.force_recover), (2, 1));
        // Pilot bez Mocy: odnawianie z ulepszenia.
        let mut card = base_card(0, 0);
        apply_upgrade_stats(&mut card, &upgrade_with_force(2, 1));
        assert_eq!((card.force, card.force_recover), (2, 1));
        // Większe odnawianie z ulepszenia wygrywa z mniejszym pilota.
        let mut card = base_card(2, 0);
        apply_upgrade_stats(&mut card, &upgrade_with_force(1, 2));
        assert_eq!((card.force, card.force_recover), (3, 2));
        // Odnawianie z danych przycięte do zakresu rdzenia.
        assert_eq!(recover(Some(40)), 9);
        assert_eq!(recover(Some(-40)), -9);
        assert_eq!(recover(None), 0);
    }
}
