//! Eskadra na stole: rozwiązane dane kart, które niesie akcja `SpawnSquad` i trzyma stan.
//!
//! Rdzeń nie zna paczki: dostaje gotowe liczby (rozmiar bazy, tarcza, kadłub, tarcze, ładunki,
//! Moc, punkty) oraz klucz bazowy i nazwę każdej karty. Dzięki temu zapis gry da się odtworzyć
//! i pokazać bez wersji danych, na której go zrobiono. Teksty kart bierze interfejs z danych
//! w użyciu po kluczu.

use serde::{Deserialize, Serialize};

use crate::ability::{CardProgram, ExtraCard, MAX_EXTRAS};
use crate::geometry::{BaseSize, Maneuver};
use crate::state::Token;

/// Najwięcej statków w jednej eskadrze.
pub const MAX_SQUAD_SHIPS: usize = 16;
/// Najwięcej ulepszeń na jednym statku.
pub const MAX_UPGRADES: usize = 16;
/// Najwięcej pozycji tarczy manewrów.
pub const MAX_DIAL: usize = 48;

/// Akcje z kart. Ruchy, obrót wieżyczki i SLAM mają własne pozycje na pasku.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BarKind {
    Standard(crate::state::ActionKind),
    BarrelRoll,
    Boost,
    RotateArc,
    Slam,
}

impl From<crate::state::ActionKind> for BarKind {
    fn from(k: crate::state::ActionKind) -> Self {
        use crate::state::ActionKind;
        match k {
            ActionKind::BarrelRoll => Self::BarrelRoll,
            ActionKind::Boost => Self::Boost,
            ActionKind::Slam => Self::Slam,
            ActionKind::RotateArc => Self::RotateArc,
            _ => Self::Standard(k),
        }
    }
}

impl BarKind {
    pub fn action_kind(self) -> Option<crate::state::ActionKind> {
        use crate::state::ActionKind;
        match self {
            Self::BarrelRoll => Some(ActionKind::BarrelRoll),
            Self::Boost => Some(ActionKind::Boost),
            Self::Standard(k) => Some(k),
            Self::Slam => Some(ActionKind::Slam),
            Self::RotateArc => Some(ActionKind::RotateArc),
        }
    }

    pub fn from_move(m: crate::geometry::ActionMove) -> Option<Self> {
        use crate::geometry::ActionMove::*;
        match m {
            BarrelRoll { .. } | ViperRoll { .. } | ViperTurnRoll { .. } => Some(Self::BarrelRoll),
            Boost { .. } => Some(Self::Boost),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BarEntry {
    pub kind: BarKind,
    pub color: Difficulty,
    #[serde(default)]
    pub linked: bool,
}

fn valid_bar(entries: &[BarEntry]) -> bool {
    entries.len() <= 32
        && entries.iter().all(|e| {
            !matches!(
                e.kind,
                BarKind::Standard(
                    crate::state::ActionKind::Card { .. }
                        | crate::state::ActionKind::Boost
                        | crate::state::ActionKind::Slam
                        | crate::state::ActionKind::RotateArc
                        | crate::state::ActionKind::BarrelRoll
                )
            )
        })
}

/// Najwięcej łuków ataku na karcie statku.
pub const MAX_ATTACKS: usize = 4;
/// Najdłuższy klucz karty (`xws`) w bajtach; klucz to `[a-z0-9-]{1,64}`.
pub const MAX_KEY_LEN: usize = 64;
/// Najdłuższa nazwa karty, slotu, łuku albo eskadry w bajtach UTF-8.
pub const MAX_LABEL_LEN: usize = 96;
/// Największy zasięg broni z karty (pasma zasięgu 0-5).
pub const MAX_WEAPON_RANGE: u8 = 5;
/// Dozwolone wartości odnawiania (`*_recover`) na karcie.
pub const RECOVER_RANGE: core::ops::RangeInclusive<i8> = -9..=9;
/// Największy koszt ataku broni specjalnej w ładunkach (`CardAttack::charge_cost`).
pub const MAX_WEAPON_CHARGE_COST: u8 = 9;

/// Trudność manewru na tarczy (kolor strzałki).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Difficulty {
    Blue,
    White,
    Red,
    Purple,
}

/// Pozycja tarczy manewrów.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DialManeuver {
    pub maneuver: Maneuver,
    pub difficulty: Difficulty,
}

/// Karta: klucz bazowy w danych (`xws`) i nazwa do pokazania bez danych.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CardRef {
    pub xws: String,
    pub name: String,
}

/// Wartość ataku w łuku (`arc` jak w danych, np. `Front Arc`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArcAttack {
    pub arc: String,
    pub value: u8,
}

/// Ulepszenie na statku.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeCard {
    pub card: CardRef,
    /// Publiczny katalog dozwolonych kart, bez informacji o złożonym wyborze.
    #[serde(default)]
    pub illicit_options: Vec<UpgradeCard>,
    pub slot: String,
    /// Koszt (w XWA: wartość wyposażenia, liczona do limitu pilota).
    pub points: u16,
    /// Ładunki na starcie (0 = karta bez ładunków).
    pub charges: u16,
    /// Karta dwustronna (stronę zmienia `FlipCard`).
    pub dual: bool,
    /// Odnawianie ładunków w fazie końcowej (`charges.recovers` z danych; ujemne = utrata,
    /// 0 = brak). Zakres [`RECOVER_RANGE`]. Domyślne 0 w ręcznie pisanych skryptach RON.
    #[serde(default)]
    pub charge_recover: i8,
    /// Ładunki strony B karty dwustronnej (0 = strona B bez ładunków). Aktywna strona to
    /// `Ship::flipped`; limit `UseAbility` i odnawianie biorą wartości z niej.
    #[serde(default)]
    pub charges_b: u16,
    /// Odnawianie ładunków strony B (jak [`UpgradeCard::charge_recover`]).
    #[serde(default)]
    pub charge_recover_b: i8,
    /// Broń specjalna strony A (`attack` z danych; etap 11). `None` = karta bez ataku.
    #[serde(default)]
    pub attack: Option<CardAttack>,
    /// Program zdolności strony A (silnik zdolności v2, PLAN.md P-D14; pusty = bez automatu).
    #[serde(default)]
    pub program: CardProgram,
    /// Program strony B karty dwustronnej.
    #[serde(default)]
    pub program_b: CardProgram,
    /// Ikony i przyznane akcje obu stron, bez modyfikatorów reguł.
    #[serde(default)]
    pub bar: [Vec<BarEntry>; 2],
}

/// Atak broni specjalnej z karty ulepszenia: łuk (jak w danych), wartość, zasięg i ikona
/// ordnance (bez premii zasięgu). Wymagania, koszt i skutek trafienia (krok 12b.4, PLAN.md
/// 12b R9) liczy import eskadry z tekstu karty (`icewing_data::squad::attack_terms`); w paczce
/// ich nie ma, a ręcznie pisane skrypty RON mogą je pominąć (wartości domyślne: bez wymagań,
/// bez kosztu, zwykłe obrażenia).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardAttack {
    pub arc: String,
    pub value: u8,
    pub min_range: u8,
    pub max_range: u8,
    pub ordnance: bool,
    /// Nagłówek `Attack ([Lock], [Focus] or [Calculate])`: żeton potrzebny do deklaracji.
    #[serde(default)]
    pub requires: AttackReq,
    /// `Spend N [Charge]` zaraz po nagłówku ataku: ładunki tej karty pobierane przy deklaracji.
    #[serde(default)]
    pub charge_cost: u8,
    /// Skutek trafienia (`inflict ... tokens instead of damage`).
    #[serde(default)]
    pub on_hit: OnHit,
}

/// Wymaganie ataku broni specjalnej: wystarczy jeden z zaznaczonych żetonów (namierzenie
/// zawsze na obrońcę); nic nie zaznaczone = bez wymagań. Żeton wymagania nie jest wydawany.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
pub struct AttackReq {
    pub lock: bool,
    pub focus: bool,
    pub calculate: bool,
}

impl AttackReq {
    /// Czy broń ma jakiekolwiek wymaganie.
    pub fn any(&self) -> bool {
        self.lock || self.focus || self.calculate
    }
}

/// Skutek trafienia bronią (krok 12b.4, PLAN.md 12b R9). Nowe warianty tylko na końcu.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
pub enum OnHit {
    /// Zwykłe obrażenia.
    #[default]
    Damage,
    /// Przy trafieniu 1 zwykłe obrażenie, pozostałe wyniki jako żetony jonu.
    Ion,
    /// Wszystkie wyniki jako żetony wiązki ściągającej.
    Tractor,
    /// Wszystkie wyniki jako żetony zagłuszenia.
    Jam,
    /// Trafienie bez obrażeń: wynik ataku 0/0, skutek karty gracz robi sam ("Then cancel all
    /// [Hit]/[Critical Hit] results", "Then cancel all dice results"; krok 12b.5).
    NoDamage,
}

impl OnHit {
    /// Żeton nakładany zamiast obrażeń (`None` dla zwykłych obrażeń).
    pub fn token(self) -> Option<Token> {
        match self {
            OnHit::Damage => None,
            OnHit::Ion => Some(Token::Ion),
            OnHit::Tractor => Some(Token::Tractor),
            OnHit::Jam => Some(Token::Jam),
            OnHit::NoDamage => None,
        }
    }
}

impl UpgradeCard {
    /// Przekazana karta pozostawia miejsce w wektorze, aby identyfikatory
    /// kolejnych kart były niezmienne aż do rozliczenia końca partii.
    pub fn assigned_away(&self) -> bool {
        self.card.xws == "assigned" && self.slot == "Assigned"
    }

    /// Ładunki startowe aktywnej strony (`side_b`: karta obrócona, `Ship::flipped`).
    pub fn charges_on(&self, side_b: bool) -> u16 {
        if side_b { self.charges_b } else { self.charges }
    }

    /// Odnawianie ładunków aktywnej strony.
    pub fn charge_recover_on(&self, side_b: bool) -> i8 {
        if side_b {
            self.charge_recover_b
        } else {
            self.charge_recover
        }
    }
}

/// Rozwiązana karta statku: pilot, statek, liczby startowe, tarcza i ulepszenia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipCard {
    pub pilot: CardRef,
    /// Statek (podwozie).
    pub ship: CardRef,
    pub faction: String,
    pub size: BaseSize,
    pub initiative: u8,
    /// Koszt pilota w punktach eskadry.
    pub points: u16,
    /// Limit wyposażenia pilota (XWA), 0 = brak.
    pub loadout: u16,
    /// Pilot unikalny (liczba kropek na karcie, 0 = generyczny).
    pub limited: u8,
    pub attacks: Vec<ArcAttack>,
    pub agility: u8,
    pub hull: u16,
    pub shields: u16,
    /// Ładunki pilota (0 = brak).
    pub charges: u16,
    /// Pojemność Mocy statku: suma z pilota i ulepszeń dających Moc (0 = brak).
    pub force: u16,
    pub dial: Vec<DialManeuver>,
    pub upgrades: Vec<UpgradeCard>,
    /// Odnawianie ładunków pilota w fazie końcowej (`charges.recovers`; ujemne = utrata).
    #[serde(default)]
    pub charge_recover: i8,
    /// Odnawianie Mocy statku: największe `force.recovers` wśród kart dających Moc (symbole
    /// się nie sumują, docs/rules-notes.md p. 6).
    #[serde(default)]
    pub force_recover: i8,
    /// Zdolność statku "rotate your [Single Turret Arc] indicator only to your [Front Arc] or
    /// [Rear Arc]" (krok 12b.4): `RotateTurret` tylko na przód albo tył.
    #[serde(default)]
    pub turret_front_rear: bool,
    /// Sloty, których broń z łukiem `Front Arc` mierzy wskaźnikiem wieżyczki ("treat the [Front
    /// Arc] requirement of your equipped [Missile] upgrades as [Single Turret Arc]"), nazwy jak
    /// `UpgradeCard::slot`.
    #[serde(default)]
    pub turret_slots: Vec<String>,
    /// Program zdolności pilota (P-D14; pusty = bez automatu).
    #[serde(default)]
    pub program: CardProgram,
    /// Program zdolności statku (`ship_ability` z danych).
    #[serde(default)]
    pub ship_program: CardProgram,
    /// None oznacza brak danych paska (np. ręcznie zbudowany statek testowy).
    #[serde(default)]
    pub bar: Option<Vec<BarEntry>>,
    /// Nazwa zdolności z karty pilota po zmianach z konfiguracji. Potrzebna do
    /// HasShipAbility także wtedy, gdy sama zdolność nie ma jeszcze programu.
    #[serde(default)]
    pub ship_ability_name: Option<String>,
    /// Słowo kluczowe Droid z pilota lub podwozia.
    #[serde(default)]
    pub droid: bool,
}

impl ShipCard {
    /// Suma kosztów ulepszeń (porównywana z [`ShipCard::loadout`]).
    pub fn upgrade_points(&self) -> u32 {
        self.upgrades.iter().map(|u| u32::from(u.points)).sum()
    }
}

/// Eskadra gracza: nagłówek listy i statki.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Squad {
    /// Nazwa z listy (może być pusta).
    pub name: String,
    pub faction: String,
    /// Zestaw punktów i jego wersja, np. `XWA 50P211`.
    pub points_set: String,
    /// Suma punktów eskadry policzona przy imporcie.
    pub points: u16,
    pub ships: Vec<ShipCard>,
    /// Karty stanu, urządzenia i zdalne, do których odwołują się programy kart eskadry
    /// (P-D14 pkt 1).
    #[serde(default)]
    pub extras: Vec<ExtraCard>,
}

/// Nagłówek eskadry w stanie gracza (statki są w `GameState::ships`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SquadInfo {
    pub name: String,
    pub faction: String,
    pub points_set: String,
    pub points: u16,
}

/// Wada eskadry (tekst opisuje pierwszą znalezioną).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidSquad(pub String);

/// Klucz karty: `[a-z0-9-]{1,64}` (trafia do ścieżek grafik).
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY_LEN
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Tekst wyświetlany: długość w limicie i bez znaków sterujących.
fn valid_label(s: &str, allow_empty: bool) -> bool {
    (allow_empty || !s.trim().is_empty())
        && s.len() <= MAX_LABEL_LEN
        && !s.chars().any(char::is_control)
}

fn check_card(c: &CardRef, what: &str) -> Result<(), InvalidSquad> {
    if !valid_key(&c.xws) {
        return Err(InvalidSquad(format!("{what}: zły klucz {:?}", c.xws)));
    }
    if !valid_label(&c.name, false) {
        return Err(InvalidSquad(format!("{what} {}: zła nazwa", c.xws)));
    }
    Ok(())
}

impl ShipCard {
    /// Limity i poprawność tekstów (wspólne dla reducera i [`crate::GameState::validate`]).
    pub fn check(&self) -> Result<(), InvalidSquad> {
        check_card(&self.pilot, "pilot")?;
        check_card(&self.ship, "statek")?;
        let who = &self.pilot.xws;
        let bad = |what: &str| Err(InvalidSquad(format!("pilot {who}: {what}")));
        if !valid_key(&self.faction) {
            return bad("zła frakcja");
        }
        if self
            .ship_ability_name
            .as_deref()
            .is_some_and(|s| !valid_label(s, false))
        {
            return bad("zła nazwa zdolności statku");
        }
        if self.hull == 0 {
            return bad("kadłub 0");
        }
        if self.bar.as_deref().is_some_and(|b| !valid_bar(b))
            || self
                .upgrades
                .iter()
                .any(|u| u.bar.iter().any(|b| !valid_bar(b)))
        {
            return bad("niepoprawny pasek akcji");
        }
        if self.dial.len() > MAX_DIAL {
            return bad("za długa tarcza");
        }
        if self.attacks.len() > MAX_ATTACKS
            || self.attacks.iter().any(|a| !valid_label(&a.arc, false))
        {
            return bad("złe łuki ataku");
        }
        if self.upgrades.len() > MAX_UPGRADES {
            return bad("za dużo ulepszeń");
        }
        if !RECOVER_RANGE.contains(&self.charge_recover)
            || !RECOVER_RANGE.contains(&self.force_recover)
        {
            return bad("odnawianie poza zakresem");
        }
        for u in &self.upgrades {
            if u.illicit_options.is_empty() {
                continue;
            }
            if u.card.xws != "razorcrest"
                || u.illicit_options.len() > MAX_UPGRADES
                || u.illicit_options.iter().enumerate().any(|(i, o)| {
                    o.slot != "Illicit"
                        || !o.illicit_options.is_empty()
                        || o.points != 0
                        || u.illicit_options[..i]
                            .iter()
                            .any(|v| v.card.xws == o.card.xws)
                })
            {
                return bad("niepoprawny katalog Razor Crest");
            }
        }
        let all_upgrades = || {
            self.upgrades
                .iter()
                .flat_map(|u| std::iter::once(u).chain(&u.illicit_options))
        };
        for u in all_upgrades() {
            check_card(&u.card, "ulepszenie")?;
            if !valid_label(&u.slot, false) {
                return bad("zły slot ulepszenia");
            }
            if !RECOVER_RANGE.contains(&u.charge_recover)
                || !RECOVER_RANGE.contains(&u.charge_recover_b)
            {
                return bad("odnawianie ulepszenia poza zakresem");
            }
            if let Some(a) = &u.attack
                && (!valid_label(&a.arc, false)
                    || a.min_range > a.max_range
                    || a.max_range > MAX_WEAPON_RANGE
                    || a.charge_cost > MAX_WEAPON_CHARGE_COST)
            {
                return bad("zły atak ulepszenia");
            }
        }
        if self.turret_slots.len() > MAX_UPGRADES
            || self.turret_slots.iter().any(|s| !valid_label(s, false))
        {
            return bad("złe sloty wieżyczki");
        }
        let program = |p: &CardProgram, what: &str| {
            p.check()
                .map_err(|e| InvalidSquad(format!("pilot {who}: program {what}: {e}")))
        };
        program(&self.program, "pilota")?;
        program(&self.ship_program, "statku")?;
        for u in all_upgrades() {
            program(&u.program, &u.card.xws)?;
            program(&u.program_b, &u.card.xws)?;
        }
        Ok(())
    }
}

impl Squad {
    pub fn is_blitzwing_pair(&self) -> bool {
        self.points == 25
            && self.ships.len() == 2
            && self
                .points_set
                .split_whitespace()
                .next()
                .is_some_and(|id| id.eq_ignore_ascii_case("XWA"))
            && self
                .ships
                .iter()
                .map(|ship| u32::from(ship.points))
                .sum::<u32>()
                == 25
    }

    pub fn check(&self) -> Result<(), InvalidSquad> {
        if !valid_label(&self.name, true) || !valid_label(&self.points_set, true) {
            return Err(InvalidSquad(
                "zła nazwa eskadry albo zestawu punktów".into(),
            ));
        }
        if !valid_key(&self.faction) {
            return Err(InvalidSquad(format!("zła frakcja {:?}", self.faction)));
        }
        if self.ships.is_empty() || self.ships.len() > MAX_SQUAD_SHIPS {
            return Err(InvalidSquad(format!(
                "liczba statków {} poza 1..={MAX_SQUAD_SHIPS}",
                self.ships.len()
            )));
        }
        self.ships.iter().try_for_each(ShipCard::check)?;
        if self.extras.len() > MAX_EXTRAS {
            return Err(InvalidSquad(format!(
                "{} kart dodatkowych (najwyżej {MAX_EXTRAS})",
                self.extras.len()
            )));
        }
        for x in &self.extras {
            if !valid_key(&x.xws) || !valid_label(&x.name, false) {
                return Err(InvalidSquad(format!("zła karta dodatkowa {:?}", x.xws)));
            }
            x.program
                .check()
                .map_err(|e| InvalidSquad(format!("karta dodatkowa {}: {e}", x.xws)))?;
        }
        Ok(())
    }

    pub fn info(&self) -> SquadInfo {
        SquadInfo {
            name: self.name.clone(),
            faction: self.faction.clone(),
            points_set: self.points_set.clone(),
            points: self.points,
        }
    }
}

impl SquadInfo {
    pub fn check(&self) -> Result<(), InvalidSquad> {
        let ok = valid_label(&self.name, true)
            && valid_label(&self.points_set, true)
            && valid_key(&self.faction);
        if ok {
            Ok(())
        } else {
            Err(InvalidSquad("zły nagłówek eskadry".into()))
        }
    }
}

/// Etykiety statków eskadry: nazwa pilota, a przy kilku kopiach tego samego pilota numer
/// (`Black Squadron Ace 1`, `Black Squadron Ace 2`). Długość w limicie nazwy statku.
pub fn ship_labels(squad: &Squad, max_len: usize) -> Vec<String> {
    let mut seen: Vec<(&str, u32)> = Vec::new();
    squad
        .ships
        .iter()
        .map(|s| {
            let total = squad
                .ships
                .iter()
                .filter(|o| o.pilot.xws == s.pilot.xws)
                .count();
            let suffix = if total > 1 {
                let n = match seen.iter_mut().find(|(k, _)| *k == s.pilot.xws) {
                    Some((_, n)) => {
                        *n += 1;
                        *n
                    }
                    None => {
                        seen.push((&s.pilot.xws, 1));
                        1
                    }
                };
                format!(" {n}")
            } else {
                String::new()
            };
            let mut name = s.pilot.name.clone();
            let room = max_len.saturating_sub(suffix.len());
            if name.len() > room {
                let mut cut = room;
                while !name.is_char_boundary(cut) {
                    cut -= 1;
                }
                name.truncate(cut);
            }
            name + &suffix
        })
        .collect()
}
