//! Typy plików paczki (`pack\data\*.json` i `manifest.json`).
//!
//! Opis pól i źródeł: `docs\pack-format.md`. Wszystkie kolekcje są posortowane
//! (listy po `xws`, mapy to `BTreeMap`), dzięki czemu zapis jest deterministyczny.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}

/// Rozmiar podstawki statku.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BaseSize {
    Small,
    Medium,
    Large,
    Huge,
}

/// Kierunek manewru na tarczy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Bearing {
    Stationary,
    Straight,
    BankLeft,
    BankRight,
    TurnLeft,
    TurnRight,
    Koiogran,
    SegnorLeft,
    SegnorRight,
    TallonLeft,
    TallonRight,
    ReverseStraight,
    ReverseBankLeft,
    ReverseBankRight,
}

/// Trudność manewru lub akcji.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Blue,
    White,
    Red,
    Purple,
}

/// Jedna pozycja tarczy manewrów.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DialEntry {
    pub speed: u8,
    pub bearing: Bearing,
    pub difficulty: Difficulty,
}

/// Akcja z paska akcji (nazwy jak w xwing-data2, np. "Barrel Roll"), opcjonalnie powiązana.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked: Option<Box<Action>>,
}

/// Statystyka: attack (z łukiem), agility, hull, shields, energy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stat {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<String>,
    pub value: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovers: Option<i32>,
}

/// Łuki z bazy modu (`arcs` w `ShipDb.lua`/`PilotDb.lua`/`UpgradeDb.lua`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arcs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<ArcGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turrets: Vec<ArcGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weapons: Vec<ArcGroup>,
    /// Działo obraca się razem z tą wieżyczką (`cannon_follow_turret`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cannon_follows: Option<String>,
}

/// Grupa łuków: typy jak w modzie (`front`, `back`, `fullfront`, `bullseye`, `singleturret`...).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArcGroup {
    /// Klucz wieżyczki w modzie (`main`, `front`), jeśli był.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mount: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<i32>,
    pub types: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub ion: bool,
}

/// Model 3D statku: ścieżki źródłowe względem `media_origins.mod` z manifestu
/// (albo pełny adres, jeśli plik nie leży w repo modu).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipModel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub textures: BTreeMap<String, String>,
    /// Stany konfiguracji (np. S-foils otwarte/zamknięte) z osobnym modelem.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<ModelState>,
    /// Części dodatkowe (np. kokpit z osobnym kolorem): nazwa -> model.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, String>,
    /// Nazwa modelu kołka podstawki (`peg`), jeśli statek ma własny.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peg: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelState {
    pub name: String,
    /// Model tego stanu; brak oznacza model podstawowy statku.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<String>,
    /// Obrót modelu w stopniach (pole `ZRot` modu).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub z_rot: i32,
}

/// `ships.json`: lista posortowana po `xws`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ship {
    pub xws: String,
    /// Klucze YASB tego rekordu, gdy różne od `xws` (posortowane). `PackData` szuka też po nich.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Klucz statku w `ShipDb.lua`, gdy mod używa innego niż xwing-data2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mod_xws: Option<String>,
    pub name: String,
    pub size: BaseSize,
    pub factions: Vec<String>,
    /// Pełne statystyki (z łukami ataku).
    pub stats: Vec<Stat>,
    pub hull: i32,
    pub shields: i32,
    pub agility: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub energy: Option<i32>,
    pub dial: Vec<DialEntry>,
    pub actions: Vec<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arcs: Option<Arcs>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ShipModel>,
    /// Kody manewrów modu (`move_set`, np. `wbl1`), dla wierności ruchu.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mod_move_set: Vec<String>,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Force {
    pub value: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovers: Option<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub side: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Charges {
    pub value: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovers: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipAbility {
    pub name: String,
    pub text: String,
}

/// Dopuszczalność w formatach (brak wartości = źródło nie podało).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Formats {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extended: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wildspace: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epic: Option<bool>,
}

impl Formats {
    pub fn is_empty(&self) -> bool {
        *self == Formats::default()
    }
}

/// Ulepszenie z ustalonego wyposażenia wg modu (`standardized_upgrades`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardizedUpgrade {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PilotModel {
    /// Nazwa tekstury z `ShipModel::textures` (pole `texture` modu).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    /// Własny model pilota zamiast modelu statku.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<String>,
}

/// Zachowania pilota zapisane w modzie, których nie ma w xwing-data2.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModPilot {
    /// Kody akcji z menu statku w modzie (`action_set`: F, TL, BR, B, ...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub action_menu: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub squad_actions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add_slots: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bomb: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub movethrough: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub docking: bool,
    /// Pilot zmienia dostępne manewry funkcją Lua (`execute_options`); logika do przepisania.
    #[serde(default, skip_serializing_if = "is_false")]
    pub execute_options: bool,
}

impl ModPilot {
    pub fn is_empty(&self) -> bool {
        *self == ModPilot::default()
    }
}

/// `pilots.json`: lista posortowana po `xws`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pilot {
    pub xws: String,
    /// Klucze YASB tego rekordu, gdy różne od `xws` (posortowane). `PackData` szuka też po nich.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    pub ship: String,
    pub faction: String,
    pub initiative: i32,
    pub limited: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<Force>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charges: Option<Charges>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<String>,
    /// Akcje statku tego pilota (już rozwiązane).
    pub actions: Vec<Action>,
    /// Statystyki, gdy pilot ma inne niż statek.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<Vec<Stat>>,
    /// Tarcza, gdy pilot ma inną niż statek (własny `move_set` w modzie).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dial: Option<Vec<DialEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship_ability: Option<ShipAbility>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engagement: Option<i32>,
    /// Ustalone wyposażenie jako lista `xws` ulepszeń (xwing-data2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_loadout: Option<Vec<String>>,
    /// Ustalone wyposażenie wg modu (nazwy), gdy xwing-data2 go nie zna.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub standardized_upgrades: Vec<StandardizedUpgrade>,
    #[serde(default, skip_serializing_if = "Formats::is_empty")]
    pub formats: Formats,
    /// Zestawy (`rulesets.json`), w których mod pozwala wystawić pilota.
    pub rulesets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<PilotModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arcs: Option<Arcs>,
    #[serde(default, rename = "mod", skip_serializing_if = "ModPilot::is_empty")]
    pub mod_data: ModPilot,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attack {
    pub arc: String,
    pub value: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minrange: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maxrange: Option<i32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub ordnance: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initiative: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charges: Option<Charges>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<DeviceStat>,
}

/// Statystyka urządzenia zdalnego (atak z zasięgiem, zwrotność, kadłub).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceStat {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<String>,
    pub value: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minrange: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maxrange: Option<i32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub ordnance: bool,
}

/// Wartość daru (`grants`): nazwa slotu/statystyki, akcja albo strona Mocy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum GrantValue {
    Name(String),
    Action(Action),
    Force { side: Vec<String> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    #[serde(rename = "type")]
    pub kind: String,
    pub value: GrantValue,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arc: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeSide {
    pub title: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<Grant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charges: Option<Charges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<Force>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack: Option<Attack>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<Device>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship_ability: Option<ShipAbility>,
    /// Ograniczenia tylko tej strony karty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restrictions: Vec<Restriction>,
}

/// Ograniczenie ulepszenia. Lista ograniczeń to koniunkcja, a wartości w polu to alternatywa.
/// Wyjątek XWA `FactionOrKeyword` ma w jednym wpisie `factions` LUB `squad_keywords`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restriction {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub factions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ships: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<BaseSize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// XWA „Pilot is” dotyczy właściciela ulepszenia. `names` dotyczy całej eskadry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pilot_names: Vec<String>,
    /// XWA „Squad includes” wymaga pilota z danym słowem w eskadrze.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub squad_keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arcs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub equipped: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub force_side: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ship_ability: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solitary: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub non_limited: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standardized: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_force: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initiative_greater_than: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initiative_less_than: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agility_equals: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shields_greater_than: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited: Option<bool>,
}

/// Zachowania ulepszenia zapisane w modzie.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModUpgrade {
    /// Kody akcji dodawane do menu statku (`add_action`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add_actions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub squad_actions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add_slots: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove_slots: Vec<String>,
    /// Zmiany statystyk statku: `shd`, `hull`, `energy`, `force`, `shield`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stat_mods: BTreeMap<String, i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arcs: Option<Arcs>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remotes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_charge: Option<i32>,
    /// Klucz rewersu karty z `cardBackDB` modu (np. "Missile Dual").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_back: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_modifier: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loadout_modifier: Option<i32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bomb: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub wingleader: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub movethrough: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub docking: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub extended_width: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub execute_options: bool,
}

impl ModUpgrade {
    pub fn is_empty(&self) -> bool {
        *self == ModUpgrade::default()
    }
}

/// `upgrades.json`: lista posortowana po `xws`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upgrade {
    pub xws: String,
    /// Klucze YASB tego rekordu, gdy różne od `xws` (posortowane). `PackData` szuka też po nich.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    pub name: String,
    pub limited: i32,
    /// Główny slot (typ pierwszej strony).
    pub slot: String,
    pub sides: Vec<UpgradeSide>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restrictions: Vec<Restriction>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub standard_loadout_only: bool,
    #[serde(default, skip_serializing_if = "Formats::is_empty")]
    pub formats: Formats,
    /// Karta dwustronna: obraz strony B to `upgrades/<xws>-sideb.png`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub dual: bool,
    pub rulesets: Vec<String>,
    #[serde(default, rename = "mod", skip_serializing_if = "ModUpgrade::is_empty")]
    pub mod_data: ModUpgrade,
    pub sources: Vec<String>,
}

/// `conditions.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Condition {
    pub xws: String,
    /// Klucze YASB tego rekordu, gdy różne od `xws` (posortowane). `PackData` szuka też po nich.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub limited: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ability: Option<String>,
}

/// `damage_deck.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DamageDeck {
    pub cards: Vec<DamageCard>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DamageCard {
    pub title: String,
    pub amount: u32,
    #[serde(rename = "type")]
    pub kind: String,
    pub text: String,
}

/// `factions.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Faction {
    pub xws: String,
    pub name: String,
}

/// `rulesets.json`: zestawy punktów do wyboru i zestaw domyślny (jak w `DataPad.lua`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rulesets {
    pub default: String,
    pub rulesets: Vec<Ruleset>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ruleset {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Strona z punktami (z `points-version.json`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Ścieżka pliku punktów względem `data\`.
    pub points: String,
    /// Format kart w modzie ("2.5" albo "2.0-legacy").
    pub card_format: String,
    /// Adres bazowy obrazów kart; obraz to `<base>pilots/<xws>.png` albo `<base>upgrades/<xws>.png`.
    pub card_images: String,
}

/// Koszt ulepszenia: stały albo zależny od cechy statku (np. agility).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Cost {
    Fixed(i32),
    Variable {
        variable: String,
        values: BTreeMap<String, i32>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PilotPoints {
    pub cost: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loadout: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_loadout: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Formats::is_empty")]
    pub legal: Formats,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restricted: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradePoints {
    pub cost: Cost,
    #[serde(default, skip_serializing_if = "Formats::is_empty")]
    pub legal: Formats,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restricted: Option<i32>,
}

/// `points\<zestaw>.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointsSet {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub revision: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub effective_date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub format: String,
    pub pilots: BTreeMap<String, PilotPoints>,
    pub upgrades: BTreeMap<String, UpgradePoints>,
}

/// Źródło danych zapisane w manifeście.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceInfo {
    pub id: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
}

/// `manifest.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub built: String,
    pub data_hash: String,
    pub sources: Vec<SourceInfo>,
    /// Adresy bazowe do pobierania grafik (etap 10), np. `mod` dla ścieżek `assets/...`.
    #[serde(default)]
    pub media_origins: BTreeMap<String, String>,
    /// Warstwa grafiki (`media\`), jeśli ją zbudowano (`icewing-pack build-media`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaInfo>,
    /// Skrót warstwy bazowej (bez YASB). W danych efektywnych różny od `data_hash`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_hash: Option<String>,
    /// Źródło YASB nakładki: migawka w paczce albo wersja danych efektywnych.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yasb: Option<YasbInfo>,
}

/// Opis źródła YASB w manifeście (`docs\pack-format.md`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct YasbInfo {
    /// SHA commita `raithos/xwing` (40 znaków hex).
    pub sha: String,
    /// `overlay::yasb_content_hash` obu plików `.coffee`.
    pub content_hash: String,
    /// Wersja punktów XWA z `cards-en.coffee` (`50P-2.1.1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xwa_version: Option<String>,
    /// `data_hash` danych efektywnych `overlay(baza, ta migawka)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_hash: Option<String>,
}

/// `yasb_aliases.json`: klucz YASB -> klucz bazowy, osobno dla każdego rodzaju kart.
/// Wylicza go `icewing-pack build-data` tylko dla par jednoznacznych z obu stron.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct YasbAliases {
    #[serde(default)]
    pub ships: BTreeMap<String, String>,
    #[serde(default)]
    pub pilots: BTreeMap<String, String>,
    #[serde(default)]
    pub upgrades: BTreeMap<String, String>,
    #[serde(default)]
    pub conditions: BTreeMap<String, String>,
    /// Klucze YASB, których nakładka nie bierze (karty, które `build-data` zostawia poza
    /// paczką: format Epic, karty spoza XWA). Bez tego pola nakładka bierze wszystko.
    #[serde(default, skip_serializing_if = "YasbExcluded::is_empty")]
    pub excluded: YasbExcluded,
}

impl YasbAliases {
    pub fn is_empty(&self) -> bool {
        self.ships.is_empty()
            && self.pilots.is_empty()
            && self.upgrades.is_empty()
            && self.conditions.is_empty()
            && self.excluded.is_empty()
    }
}

/// Klucze YASB pominięte przez nakładkę (`yasb_aliases.json`, pole `excluded`): statki jako
/// `canonicalize(nazwa)`, piloci i ulepszenia jako `xws` YASB. Listy posortowane.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct YasbExcluded {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ships: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pilots: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub upgrades: Vec<String>,
}

impl YasbExcluded {
    pub fn is_empty(&self) -> bool {
        self.ships.is_empty() && self.pilots.is_empty() && self.upgrades.is_empty()
    }
}

/// Opis warstwy `media\` w manifeście. Nie wchodzi do `data_hash`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    pub built: String,
    /// Milimetry na jednostkę modelu `.glb` (modele mają jednostki i osie OBJ z modu).
    pub model_scale: f64,
    /// Wysokość początku układu modelu statku nad blatem, w mm (koniec trzpienia).
    pub ship_height_mm: f64,
    /// Indeks grafik względem folderu paczki (`media/index.json`).
    pub index: String,
}

/// Ścieżka indeksu grafik względem folderu paczki.
pub const MEDIA_INDEX_FILE: &str = "media/index.json";

/// Wersja formatu `media/index.json`.
pub const MEDIA_FORMAT: u32 = 1;

/// `media/index.json`: co jest w warstwie grafiki. Wszystkie ścieżki względem folderu paczki,
/// separator `/`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaIndex {
    pub format: u32,
    /// Statki po `xws`.
    #[serde(default)]
    pub ships: BTreeMap<String, ShipMedia>,
    /// Piloci z własnym modelem: `xws` pilota -> ścieżka `.glb`.
    #[serde(default)]
    pub pilot_models: BTreeMap<String, String>,
    /// Obrazy kart: rodzaj (`pilots`, `upgrades`) -> `xws` (strona B jako `<xws>-sideb`) -> ścieżka
    /// (`media/cards/<rodzaj>/<xws>.png` albo `.jpg`).
    #[serde(default)]
    pub cards: BTreeMap<String, BTreeMap<String, String>>,
    /// Pozostałe grafiki (żetony, tarcze, kości, maty, przeszkody, bomby):
    /// ścieżka w repo modu -> ścieżka w paczce.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    /// Przycięcie szarego panelu bocznego kart: rodzaj (dziś tylko `upgrades`) -> `xws` (strona B
    /// jako `<xws>-sideb`) -> strona panelu. Brak klucza = bez przycinania. Pole opcjonalne.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub card_crops: BTreeMap<String, BTreeMap<String, CardCrop>>,
    /// Wymiary obrazu w paczce (px, `[szerokość, wysokość]`) po ścieżce w paczce. Dziś tylko maty
    /// (`media/mats/<plik>`): aplikacja dzieli z nich wybór maty na wysoką i zwykłą
    /// rozdzielczość. Pole opcjonalne (stara paczka: brak wymiarów).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub image_sizes: BTreeMap<String, [u32; 2]>,
}

/// Strona, po której karta ulepszenia ma szary panel (ikona slotu i ramka ograniczeń).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardCrop {
    Left,
    Right,
}

/// Grafika jednego statku.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipMedia {
    /// Model w stanie domyślnym (model statku i pierwszy stan konfiguracji), jedna siatka.
    pub model: String,
    /// Modele kolejnych stanów konfiguracji (indeks jak w `ShipModel::states`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
    /// Tekstury: nazwa (jak w `ShipModel::textures`) -> ścieżka obrazu.
    #[serde(default)]
    pub textures: BTreeMap<String, String>,
    /// Tekstura dla pilotów bez własnej (`standard`, a bez niej pierwsza z listy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_texture: Option<String>,
}

impl MediaIndex {
    /// Ścieżka tekstury dla pilota (jego `model.texture`) albo domyślna statku.
    pub fn texture_for(&self, ship: &str, texture: Option<&str>) -> Option<&str> {
        let m = self.ships.get(ship)?;
        texture
            .and_then(|t| m.textures.get(t))
            .or_else(|| m.default_texture.as_ref().and_then(|t| m.textures.get(t)))
            .map(String::as_str)
    }

    /// Ścieżka obrazu karty (`kind` to `pilots` albo `upgrades`).
    pub fn card(&self, kind: &str, xws: &str) -> Option<&str> {
        self.cards.get(kind)?.get(xws).map(String::as_str)
    }

    /// Strona szarego panelu karty (`kind` jak w `card`); `None` = bez przycinania.
    pub fn card_crop(&self, kind: &str, xws: &str) -> Option<CardCrop> {
        self.card_crops.get(kind)?.get(xws).copied()
    }
}
