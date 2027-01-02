//! Zasady gry w rdzeniu: fasada (kroki 10c.1 i 10c.1b). Tu są [`validate`], [`check`],
//! [`RuleError`] i wspólne pomocniki; treść zasad żyje w podmodułach `rules\`:
//!
//! - `phases`: kolejność faz, warunki `NextPhase`, punkty zaczepienia początku i końca fazy;
//! - `initiative`: kolejka aktywacji i walki, rzut o pierwszego gracza;
//! - `destruction`: zniszczenie i zdejmowanie statków (w walce ogień jednoczesny, krok 12b.2);
//! - `pending`: blokada przez zobowiązania (`GameState::pending`);
//! - `maneuver`: kolor manewru, zamiana na "stress maneuver", stres, Moc, strain, deplete
//!   (krok 10c.2);
//! - `end_phase`: zdjęcie okrągłych żetonów i odnawianie w fazie końcowej (krok 10c.2);
//! - `targeting`: łuki, zasięg, przesłonięcie, legalność ataku i liczba kości (etap 11);
//! - `tokens`: klasy żetonów (kolor, kształt, znikanie w fazie końcowej), skutki żetonów przy
//!   nałożeniu (zagłuszenie, jonizacja), manewr jonowy (krok 12a);
//! - `actions`: akcje statku (`PerformAction`): ekonomia akcji, namierzenie, zagłuszenie
//!   (krok 12a);
//! - `damage`: obrażenia, karty uszkodzeń, leniwa talia, odkrycie i naprawa karty (krok
//!   12b.1), skutki trwałe odkrytych kart uszkodzeń (krok 12b.5);
//! - `combat`: przebieg ataku krok po kroku (`GameState::attack`), liczba kości w chwili
//!   rzutu, porównanie, okna modyfikacji wg RR bez automatycznego pomijania (krok 12b.2),
//!   modyfikacje kości z żetonów i Mocy, przerzut z namierzenia (krok 12b.3);
//! - `cards`: kod per karta silnika zdolności v2 (`SpecialId`; krok P.13.0 zakłada enum,
//!   implementacje P.13.5);
//! - `ability`: wykonanie programów kart: przebiegi, wejścia graczy, momenty, obowiązki
//!   (krok P.13.1, PLAN.md P-D14); czekający przebieg blokuje jak zobowiązanie.
//!
//! Pochodzenie: treść zasad (warunki, kolejność kroków, przypadki brzegowe) przenosimy z
//! FlyCasual (github.com/Sandrem/FlyCasual, commit c5ed93ae, MIT, Copyright (c) 2018 Sandrem;
//! `NOTICE`, `LICENSES/FlyCasual-MIT.txt`), bez architektury i bez kodu C#. Pierwszeństwo przy
//! sprzeczności: decyzje użytkownika (PLAN.md) > docs/rules-notes.md (Rules Reference v1.4.6,
//! XWA) > FlyCasual. Gałęzie i odstępstwa: docs/flycasual-port.md (testy `fc_*`, `xwa_*`,
//! `user_*` w `rules_tests.rs`).
//!
//! [`validate`] woła reducer przed każdą akcją, więc blokady liczą się identycznie u obu
//! graczy i w odtwarzaniu logu; interfejs używa tych samych funkcji ([`check`], [`queue`],
//! [`can_advance`]) tylko do wyszarzania przycisków. Funkcje czytają wyłącznie `GameState`
//! i akcję (bez czasu, paczki i "kto jest hostem").
//!
//! Hybryda (decyzja użytkownika): silnik niczego nie robi za gracza i niczego nie proponuje.
//! Klasy zasad: (a) skutek liczony sam jako następstwo kliknięcia, (b) legalność kliknięcia
//! (w tym zobowiązania: krok obowiązkowy, który klika gracz), (c) ręczne.
//!
//! Blokowany jest tylko przebieg podstawowy (pełna lista w PLAN.md, krok 10c.1): czego nie ma
//! w [`validate`], to jest wolne, bo karty łamią kolejność. `Undo` nigdy nie jest blokowane.
//! Faza `Setup` jest wolna od blokad przebiegu (rozstawienie, testy, stare skrypty): działa
//! w niej także `SetPhase`, `SetPose` i odsłanianie tarcz, a zniszczone statki nie znikają.

pub mod ability;
mod actions;
pub mod activation;
pub mod cards;
pub(crate) mod combat;
mod damage;
pub(crate) use damage::inspect as inspect_damage;
pub mod deployment;
mod destruction;
pub mod devices;
mod end_phase;
mod initiative;
mod live;
mod maneuver;
pub mod mission;
pub mod obstacle;
pub(crate) mod obstacle_effects;
mod pending;
mod phases;
pub mod reserve;
pub mod review;
mod targeting;
pub mod tel;
mod tokens;

use core::fmt;

use serde::{Deserialize, Serialize};

use crate::action::{Action, ActionError};
use crate::geometry::ObjectId;
use crate::reducer::reduce;
use crate::squad::AttackReq;
use crate::state::{GameState, Phase, PlayerId, RollSpec};

pub use ability::steps_move::{action_template_allowed, action_template_for_color};
pub use ability::{supported as ability_supported, usable};
pub(crate) use actions::give as give_token;
pub(crate) use actions::granted_move;
pub(crate) use actions::perform as perform_action;
pub use actions::{
    ActionRange, action_bar, action_difficulty, action_range, available_actions, printed_bar,
};
pub use activation::action_required;
pub use combat::{
    ModDenied, attack_dice, can_modify, defense_dice, dice_target, may_modify, mod_reroll_target,
    outcome, reroll_dice, step_player,
};
pub(crate) use combat::{
    committed as attack_roll_committed, dice_roll_pending, die_face_set as attack_die_face_set,
    drop_orphan as drop_orphan_attack, end_dice_step, modify as modify_dice, open as open_attack,
    record_attack, revealed as attack_roll_revealed,
};
pub use damage::repair_action;
pub(crate) use damage::{
    Suffered, after_maneuver as damage_after_maneuver, damage_roll_pending,
    expose as expose_damage, repair as repair_damage, reveal_window as damage_reveal_window,
    suffer as suffer_damage,
};
pub use damage::{crit_active, pool as damage_pool};
pub use destruction::{destroyed, removable};
pub use end_phase::recovered;
pub use initiative::{QueueItem, first_player_roll, initiative, is_current, queue};
pub(crate) use live::validate_live_entry;
pub use live::{action_window, coordinate_action, live_queue, setup_window, validate_live};
pub use maneuver::{
    ManeuverRun, Replaced, STRESS_MANEUVER, dial_difficulty, maneuver_difficulty, off_mat,
    substitute, tallon_run,
};
pub(crate) use maneuver::{check_after_moving, check_difficulty, check_tallon};
pub use obstacle_effects::{obstacle_choice, resolve_ship_move};
pub(crate) use phases::{Effects, on_phase_end, on_phase_start};
pub use phases::{advance, can_advance};
pub(crate) use targeting::declare_line;
pub use targeting::{
    ArcKind, AttackDice, BULLSEYE_WIDTH_MM, DiceNote, MAX_ATTACK_DICE, MAX_RANGE, PRIMARY_RANGE,
    Point, RANGE_BAND_UM, Sector, Shot, Target, TurretFacing, Weapon, WeaponStats, arc_degrees,
    arc_edges, declare, friendly_attack, has_turret, measure, obstacles, point_range, range_band,
    requirement_met, sector_cone, targets_in_arc, team_arc_edges, team_shot, weapon, weapons,
};
pub use tokens::{
    TokenColor, TokenShape, color as token_color, removed_in_end_phase, shape as token_shape,
};
pub(crate) use tokens::{after_ion_maneuver, gained as token_gained, resolve_jam};
pub use tokens::{
    cloaked, disarmed, ion_maneuver, ion_threshold, ionized, jammable, jammed, maneuver_run,
    tractored,
};

/// Akcja niezgodna z przebiegiem rundy. Nowe warianty tylko na końcu (idzie w ramce `Reject`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleError {
    /// Akcja niedozwolona w bieżącej fazie.
    WrongPhase,
    /// Statek nie jest teraz na kolejce (inicjatywa).
    NotYourTurn {
        ship: ObjectId,
    },
    /// Tylu statkom brakuje zakrytej tarczy.
    DialsMissing {
        count: u16,
    },
    /// Tyle statków się jeszcze nie aktywowało.
    NotActivated {
        count: u16,
    },
    /// Tyle statków jeszcze nie zaatakowało ani nie spasowało.
    NotEngaged {
        count: u16,
    },
    /// Brak rozstrzygniętego rzutu o pierwszego gracza w tej rundzie.
    FirstPlayerMissing,
    /// Manewr w aktywacji wymaga odsłoniętej tarczy statku.
    DialNotRevealed {
        ship: ObjectId,
    },
    /// Fazę po rozstawieniu zmienia tylko `NextPhase`.
    UseNextPhase,
    /// Statek nie ma Mocy na fioletową akcję (ACT-2, krok 12a). Fioletowy manewr bez Mocy nie
    /// jest odrzucany, tylko zamienia się na biały prosty 2 (krok 10c.2).
    NoForce {
        ship: ObjectId,
    },
    /// Pierwszy gracz tej rundy jest już wylosowany.
    FirstPlayerDecided,
    /// Najpierw trzeba rozwiązać zobowiązanie statku `ship` (`GameState::pending`, krok 10c.1b).
    Pending {
        ship: ObjectId,
    },
    /// Cel ataku poza łukiem wybranej broni (etap 11).
    NotInArc {
        ship: ObjectId,
        target: ObjectId,
    },
    /// Cel ataku poza zasięgiem wybranej broni (etap 11).
    OutOfRange {
        ship: ObjectId,
        target: ObjectId,
    },
    /// Statek nie ma takiej broni (indeks łuku albo karta bez ataku).
    NoWeapon {
        ship: ObjectId,
    },
    /// Statek rozbrojony (żeton `Disarm`) nie atakuje.
    Disarmed {
        ship: ObjectId,
    },
    /// Statek z peleryną (żeton `Cloak`): nie atakuje (etap 11, RR CLOAK) i nie wykonuje
    /// akcji peleryny (krok 12a).
    Cloaked {
        ship: ObjectId,
    },
    /// Statek nie ma łuku wieżyczki (`RotateTurret`).
    NoTurret {
        ship: ObjectId,
    },
    /// Statek ze stresem nie wykonuje akcji (STR-5, RR STRESS; krok 12a).
    Stressed {
        ship: ObjectId,
    },
    /// Statek wykonał już tę akcję w tej rundzie (ACT-1).
    ActionRepeated {
        ship: ObjectId,
    },
    /// Statek zjonizowany (albo po manewrze jonowym, do końca fazy aktywacji) wykonuje tylko
    /// skupienie (RR ION, ION-5).
    Ionized {
        ship: ObjectId,
    },
    /// Cel akcji poza jej zasięgiem (namierzenie 0-3, zagłuszenie 1-2, koordynacja 1-2).
    ActionOutOfRange {
        ship: ObjectId,
        target: ObjectId,
    },
    /// Trwa atak (krok 12b.2, R2): najpierw trzeba go dokończyć (`Engage`, `Pass`, `NextPhase`).
    AttackInProgress,
    /// Nie ma ataku w toku (`EndDiceStep`, rzut kości ataku albo obrony).
    NoAttack,
    /// Ten krok ataku należy do drugiego gracza (`EndDiceStep`, rzut kości ataku albo obrony).
    NotYourDiceStep,
    /// Akcja nie pasuje do bieżącego kroku ataku (np. rzut obrony przed końcem okien kości
    /// ataku, `EndDiceStep` w kroku rzutu, "Apply damage" obrońcy przed jego oknem).
    WrongAttackStep,
    /// Liczba kości w opisie rzutu ataku albo obrony różni się od wyliczonej przez rdzeń.
    WrongDiceCount {
        expected: u8,
    },
    /// "Apply damage" obrońcy z liczbami innymi niż wynik porównania (`rules::outcome`).
    DamageMismatch {
        hits: u8,
        crits: u8,
    },
    /// Modyfikacja kości odrzucona (`ModifyDice`, `RollSpec::ModReroll`; krok 12b.3) z powodem.
    CannotModify {
        reason: ModDenied,
    },
    /// Statek zniszczony (kadłub 0), jeszcze na stole w ogniu jednoczesnym: naprawa
    /// (`RepairDamage`) go nie przywraca (RR DESTROYED; poprawka po recenzji 12b.1-12b.3).
    ShipDestroyed {
        ship: ObjectId,
    },
    /// Broń specjalna wymaga żetonu, którego atakujący nie ma (`need`: wystarczy jeden;
    /// namierzenie na obrońcę `target`; krok 12b.4).
    WeaponRequirement {
        ship: ObjectId,
        target: ObjectId,
        need: AttackReq,
    },
    /// Karta broni ma mniej ładunków niż koszt ataku `cost` (krok 12b.4).
    CannotPayWeapon {
        ship: ObjectId,
        cost: u8,
    },
    /// Karta ogranicza kierunki wskaźnika wieżyczki.
    TurretRestricted {
        ship: ObjectId,
    },
    /// Statek z odkrytą kartą Damaged Sensor Array wykonuje tylko akcję skupienia (krok 12b.5).
    SensorsDamaged {
        ship: ObjectId,
    },
    /// Karta wymaga najbliższego dozwolonego pasma dla wybranej broni.
    CloserTargetRequired {
        ship: ObjectId,
    },
    GameOver,
    HostOnly,
    InvalidObjectives,
    InvalidSlam {
        ship: ObjectId,
    },
    OverlapAction {
        ship: ObjectId,
    },
    PlaceObjectives,
    SatelliteTurn,
    SatelliteRange,
    SatelliteEdge,
    ScrambleDenied,
    NotGranted {
        ship: ObjectId,
    },
    ActionStepClosed {
        ship: ObjectId,
    },
    CacheDenied,
    ChooseKnowledge,
    PlaceCache,
    Towing,
    CannotJettison,
    ObstacleSelection,
    ObstacleTurn,
    ObstacleEdge,
    ObstacleRange,
    ObstacleShipRange,
    ProtectedFromLock,
    ObstacleOverlap,
    PlaceObstacles,
    OnObstacle,
    GasCloud,
    DeployEdge,
    DeployOverlap,
    DeployOwner,
    DeployTurn,
    DeviceUsed,
    ChooseDeviceTarget,
    DeviceOffBoard,
    NotCloaked,
    DeployReserveObstacle,
    DeployReserveEnemy,
    DeviceTemplate,
    PlaceBuoys,
    BuoyEdge,
    BuoyTurn,
    ReservePlacement,
    DockDenied,
    DeployDenied,
    EmergencyRequired,
    MustDock,
    TeamEnemyAtZero,
    TurretUnchanged {
        ship: ObjectId,
    },
    StressLocked {
        ship: ObjectId,
    },
    ManeuverSkipped {
        ship: ObjectId,
    },
    ManualEdit,
    RollResolved,
    DialRequired,
    ActionSource {
        ship: ObjectId,
    },
    BlitzwingSquads,
    SquadsRequired,
    ChooseMission,
    SquadsRevealed,
    ActionRequired {
        ship: ObjectId,
    },
    TallonOverlap,
    ProtonShot(mission::yavin::ShotError),
    MissionStrike(mission::campaign::StrikeError),
    SupportRequired,
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuleError::ProtonShot(reason) => reason.fmt(f),
            RuleError::MissionStrike(reason) => reason.fmt(f),
            RuleError::ManualEdit => write!(f, "w partii zmiany rozlicza akcja lub efekt karty"),
            RuleError::RollResolved => write!(f, "nie można cofnąć ujawnionego rzutu"),
            RuleError::DialRequired => write!(f, "wykonaj manewr z odsłoniętej tarczy"),
            RuleError::TallonOverlap => write!(
                f,
                "wybierz inne wyrównanie Tallon Roll, aby wykonać pełny manewr"
            ),
            RuleError::ActionRequired { ship } => {
                write!(f, "statek {ship} musi wykonać akcję lub ją pominąć")
            }
            RuleError::ActionSource { ship } => write!(
                f,
                "statek {ship} nie ma tej akcji w tym kolorze lub brakuje pierwszej akcji łączonej"
            ),
            RuleError::BlitzwingSquads => write!(f, "Blitzwing wymaga po dwa statki za 25 punktów"),
            RuleError::SquadsRequired => write!(f, "obaj gracze muszą najpierw wczytać eskadry"),
            RuleError::SupportRequired => write!(
                f,
                "obaj gracze muszą zatwierdzić te same ustawienia wsparcia"
            ),
            RuleError::SquadsRevealed => write!(f, "nie można wycofać ujawnionej eskadry"),
            RuleError::WrongPhase => write!(f, "niedozwolone w tej fazie"),
            RuleError::NotYourTurn { ship } => write!(f, "statek {ship} nie jest teraz na kolejce"),
            RuleError::DialsMissing { count } => write!(f, "{count} statków bez tarczy"),
            RuleError::NotActivated { count } => write!(f, "{count} statków bez aktywacji"),
            RuleError::NotEngaged { count } => write!(f, "{count} statków bez ataku ani pasu"),
            RuleError::FirstPlayerMissing => write!(f, "brak rzutu o pierwszego gracza"),
            RuleError::DialNotRevealed { ship } => {
                write!(f, "statek {ship} nie ma odsłoniętej tarczy")
            }
            RuleError::UseNextPhase => write!(f, "fazę zmienia tylko Next phase"),
            RuleError::NoForce { ship } => write!(f, "statek {ship} nie ma Mocy"),
            RuleError::FirstPlayerDecided => write!(f, "pierwszy gracz tej rundy już wylosowany"),
            RuleError::Pending { ship } => {
                write!(f, "najpierw obowiązkowy krok statku {ship}")
            }
            RuleError::NotInArc { ship, target } => {
                write!(f, "statek {target} jest poza łukiem broni statku {ship}")
            }
            RuleError::OutOfRange { ship, target } => {
                write!(f, "statek {target} jest poza zasięgiem broni statku {ship}")
            }
            RuleError::NoWeapon { ship } => write!(f, "statek {ship} nie ma takiej broni"),
            RuleError::Disarmed { ship } => write!(f, "statek {ship} jest rozbrojony"),
            RuleError::Cloaked { ship } => write!(f, "statek {ship} ma pelerynę"),
            RuleError::NoTurret { ship } => write!(f, "statek {ship} nie ma wieżyczki"),
            RuleError::StressLocked { ship } => write!(f, "statek {ship} nie może zdjąć stresu"),
            RuleError::ManeuverSkipped { ship } => {
                write!(f, "statek {ship} pominął wykonanie manewru")
            }
            RuleError::Stressed { ship } => write!(f, "statek {ship} ma stres: bez akcji"),
            RuleError::ActionRepeated { ship } => {
                write!(f, "statek {ship} wykonał już tę akcję w tej rundzie")
            }
            RuleError::Ionized { ship } => {
                write!(f, "statek {ship} jest zjonizowany: tylko skupienie")
            }
            RuleError::ActionOutOfRange { ship, target } => {
                write!(f, "statek {target} poza zasięgiem akcji statku {ship}")
            }
            RuleError::AttackInProgress => write!(f, "najpierw trzeba dokończyć atak"),
            RuleError::NoAttack => write!(f, "nie ma ataku w toku"),
            RuleError::NotYourDiceStep => write!(f, "ten krok ataku należy do drugiego gracza"),
            RuleError::WrongAttackStep => write!(f, "niedozwolone w tym kroku ataku"),
            RuleError::WrongDiceCount { expected } => {
                write!(f, "zła liczba kości (powinno być {expected})")
            }
            RuleError::DamageMismatch { hits, crits } => {
                write!(
                    f,
                    "obrażenia niezgodne z porównaniem ({hits} hit, {crits} crit)"
                )
            }
            RuleError::CannotModify { reason } => write!(f, "modyfikacja kości: {reason}"),
            RuleError::ShipDestroyed { ship } => write!(f, "statek {ship} jest zniszczony"),
            RuleError::WeaponRequirement { ship, target, need } => {
                let mut what = Vec::new();
                if need.lock {
                    what.push(format!("namierzenia na statek {target}"));
                }
                if need.focus {
                    what.push("skupienia".to_string());
                }
                if need.calculate {
                    what.push("kalkulacji".to_string());
                }
                write!(f, "broń statku {ship} wymaga {}", what.join(" albo "))
            }
            RuleError::CannotPayWeapon { ship, cost } => {
                write!(f, "broń statku {ship}: za mało ładunków (koszt {cost})")
            }
            RuleError::TurretRestricted { ship } => write!(
                f,
                "karta zabrania ustawienia wieżyczki statku {ship} w tym kierunku"
            ),
            RuleError::TurretUnchanged { ship } => {
                write!(f, "wybierz inny łuk wieżyczki statku {ship}")
            }
            RuleError::CloserTargetRequired { ship } => write!(
                f,
                "statek {ship} musi wybrać cel w najbliższym dozwolonym zasięgu"
            ),
            RuleError::SensorsDamaged { ship } => {
                write!(f, "statek {ship} ma Damaged Sensor Array: tylko skupienie")
            }
            RuleError::GameOver => write!(f, "gra zakończona"),
            RuleError::HostOnly => write!(f, "scenariusz wybiera gospodarz"),
            RuleError::ChooseMission => write!(f, "gospodarz musi wybrać jedną z pięciu misji XWA"),
            RuleError::InvalidObjectives => write!(f, "niedozwolony wynik za cele misji"),
            RuleError::InvalidSlam { ship } => write!(
                f,
                "statek {ship}: SLAM wymaga własnego kroku akcji i manewru z tarczy o wykonanej prędkości"
            ),
            RuleError::OverlapAction { ship } => {
                write!(f, "statek {ship}: niedozwolona akcja po najechaniu")
            }
            RuleError::PlaceObjectives => write!(f, "najpierw rozstaw wszystkie cele"),
            RuleError::SatelliteTurn => write!(f, "to nie twoja kolej na rozstawienie satelity"),
            RuleError::SatelliteRange => write!(
                f,
                "satelita musi być w zasięgu 3 od środkowego i poza 2 od pozostałych"
            ),
            RuleError::SatelliteEdge => {
                write!(f, "satelita musi być w zasięgu 2–4 od właściwej krawędzi")
            }
            RuleError::ScrambleDenied => write!(
                f,
                "akcja Scramble wymaga własnego kroku akcji od rundy 2 i satelity w zasięgu 0–1"
            ),
            RuleError::NotGranted { ship } => {
                write!(f, "zdolność nie pozwala statkowi #{ship} na tę akcję")
            }
            RuleError::ActionStepClosed { ship } => {
                write!(f, "statek #{ship} wykorzystał krok akcji")
            }
            RuleError::CacheDenied => write!(
                f,
                "od rundy 2 wybierz dostępny zasobnik w zasięgu 0–1 we własnym kroku akcji"
            ),
            RuleError::ChooseKnowledge => {
                write!(f, "zdobywca 4 punktów musi wybrać statek tracący wiedzę")
            }
            RuleError::PlaceCache => {
                write!(f, "przeciwnik musi położyć skrzynię w zasięgu 1 od statku")
            }
            RuleError::Towing => write!(f, "holowanie zabrania tej akcji lub żetonu"),
            RuleError::CannotJettison => write!(
                f,
                "skrzynię można odrzucić na końcu aktywacji holującego statku"
            ),
            RuleError::ObstacleSelection => {
                write!(f, "wybierz trzy różne przeszkody przed rozstawieniem")
            }
            RuleError::ObstacleTurn => write!(f, "ten gracz nie może teraz ustawić tej przeszkody"),
            RuleError::ObstacleEdge => write!(
                f,
                "przeszkoda musi leżeć poza zasięgiem 2 od każdej krawędzi"
            ),
            RuleError::ProtectedFromLock => write!(f, "karta celu zabrania namierzenia"),
            RuleError::ObstacleShipRange => {
                write!(f, "przeszkoda musi pozostać poza zasięgiem 2 od statków")
            }
            RuleError::ObstacleRange => {
                write!(f, "przeszkody muszą leżeć poza zasięgiem 1 od siebie")
            }
            RuleError::ObstacleOverlap => write!(f, "przeszkoda nachodzi na cel misji lub statek"),
            RuleError::PlaceObstacles => write!(f, "dokończ rozstawianie sześciu przeszkód"),
            RuleError::OnObstacle => write!(f, "statek na przeszkodzie nie może atakować"),
            RuleError::GasCloud => write!(
                f,
                "statek w chmurze gazu lub Electro-Chaff nie może namierzać ani być namierzony"
            ),
            RuleError::DeployEdge => write!(
                f,
                "cała podstawka musi być w zasięgu 1 własnej krawędzi maty"
            ),
            RuleError::DeployReserveObstacle => {
                write!(f, "wystaw statek z rezerwy w zasięgu 0 przeszkody")
            }
            RuleError::DeployReserveEnemy => write!(
                f,
                "wystaw statek z rezerwy poza zasięgiem 3 każdego przeciwnika"
            ),
            RuleError::NotCloaked => write!(f, "statek nie ma żetonu maskowania"),
            RuleError::DeviceUsed => write!(
                f,
                "w tej fazie systemowej statek już wystawił urządzenie lub wyszedł z maskowania"
            ),
            RuleError::ChooseDeviceTarget => write!(f, "wskaż właściwy obiekt dla detonacji"),
            RuleError::DeviceOffBoard => write!(f, "urządzenie nie mieści się na macie"),
            RuleError::ReservePlacement => {
                write!(f, "rozstaw statek z rezerwy w dozwolonej strefie")
            }
            RuleError::DockDenied => {
                write!(f, "niedozwolony nosiciel, moment lub zasięg dokowania")
            }
            RuleError::DeployDenied => write!(
                f,
                "sprawdź fazę, prowadnice i manewr na tarczy zadokowanego statku"
            ),
            RuleError::EmergencyRequired => {
                write!(f, "rozlicz awaryjne wypuszczenie z niszczonego nosiciela")
            }
            RuleError::MustDock => write!(
                f,
                "Nashtah Pup musi rozpocząć grę na pokładzie Hound's Tooth"
            ),
            RuleError::TeamEnemyAtZero => write!(f, "wrogi statek w zasięgu 0 oddziału"),
            RuleError::PlaceBuoys => write!(f, "rozstaw obie boje przed statkami"),
            RuleError::BuoyTurn => write!(f, "pierwszy gracz musi rozstawić obie swoje boje"),
            RuleError::BuoyEdge => write!(
                f,
                "cała boja musi leżeć poza zasięgiem 2 od każdej krawędzi"
            ),
            RuleError::DeviceTemplate => write!(
                f,
                "nieprawidłowa zmiana lub powtórzenie szablonu urządzenia"
            ),
            RuleError::DeployOverlap => write!(f, "podstawka nachodzi na inny statek"),
            RuleError::DeployOwner => write!(f, "możesz rozstawiać tylko swoje statki"),
            RuleError::DeployTurn => write!(
                f,
                "rozstaw obie eskadry według inicjatywy od najniższej, przy remisie według kolejności graczy"
            ),
        }
    }
}

impl std::error::Error for RuleError {}

/// Statek ma zakrytą (nieodsłoniętą) tarczę.
fn has_hidden_dial(state: &GameState, ship: ObjectId) -> bool {
    state.dials.get(&ship).is_some_and(|d| d.revealed.is_none())
}

/// Liczba statków bez zakrytej tarczy.
fn dials_missing(state: &GameState) -> usize {
    state
        .ships
        .keys()
        .filter(|id| !has_hidden_dial(state, **id))
        .count()
}

fn count(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

/// Blokady przebiegu podstawowego dla akcji `action` gracza `actor`.
///
/// Nieistniejący statek i statek cudzy przy `Engage`/`Pass` przechodzą: błąd formalny
/// (`UnknownObject`, `NotOwner`) zgłasza reducer.
pub fn validate(state: &GameState, actor: PlayerId, action: &Action) -> Result<(), RuleError> {
    if mission::conceded(state).is_some() {
        return if matches!(action, Action::Chat { .. }) {
            Ok(())
        } else {
            Err(RuleError::GameOver)
        };
    }
    if matches!(action, Action::Concede) {
        return if state.mission.finished() {
            Err(RuleError::GameOver)
        } else if !state.squads_ready() {
            Err(RuleError::SquadsRequired)
        } else {
            Ok(())
        };
    }
    if let Action::RemoveToken { ship, token } = action
        && !ability::hooks::can_remove(state, *ship, *token)
    {
        return Err(RuleError::StressLocked { ship: *ship });
    }
    if let Some(review) = &state.abilities.damage_review {
        return review.validate(state, actor, action);
    }
    tel::validate(state, actor, action)?;
    mission::validate(state, actor, action)?;
    reserve::validate(state, actor, action)?;
    devices::validate(state, actor, action)?;
    obstacle_effects::validate(state, action)?;
    obstacle::validate(state, actor, action)?;
    deployment::validate(state, actor, action)?;
    let granted = granted_move(state, action);
    let action = granted.as_ref().unwrap_or(action);
    combat::validate(state, actor, action)?;
    actions::validate(state, actor, action)?;
    match action {
        Action::SetPhase { phase, .. }
            if state.phase == Phase::Setup
                && *phase != Phase::Setup
                && !devices::buoys_ready(state) =>
        {
            Err(RuleError::PlaceBuoys)
        }
        Action::SetPhase { .. } if state.phase != Phase::Setup => Err(RuleError::UseNextPhase),
        Action::SetPhase { phase, .. }
            if *phase != state.phase && state.first_player_roll().is_some() =>
        {
            Err(RuleError::FirstPlayerMissing)
        }
        // USER (U4): statków się nie przeciąga, ręczna poza tylko w rozstawieniu.
        Action::SetPose { .. } if state.phase != Phase::Setup => Err(RuleError::WrongPhase),
        Action::RollCommit {
            spec: RollSpec::FirstPlayer,
            ..
        } => match state.phase {
            // Rozstawienie: rzut o kolejność rozstawiania (RR SETUP), bez warunków.
            Phase::Setup => Ok(()),
            Phase::Planning if state.first_player.is_some() => Err(RuleError::FirstPlayerDecided),
            Phase::Planning => match dials_missing(state) {
                0 => Ok(()),
                n => Err(RuleError::DialsMissing { count: count(n) }),
            },
            _ => Err(RuleError::WrongPhase),
        },
        Action::DialReveal { ship, .. }
            if state.phase != Phase::Setup && state.ships.contains_key(ship) =>
        {
            if state.phase == Phase::System && state.abilities.showing_dial(*ship) {
                Ok(())
            } else if state.phase != Phase::Activation {
                Err(RuleError::WrongPhase)
            } else {
                queue_step(state, *ship)
            }
        }
        Action::ExecuteManeuver { ship, .. }
        | Action::ExecuteTallon { ship, .. }
        | Action::ExecuteManeuverAs { ship, .. } => movement(state, *ship, true),
        Action::ExecuteActionMove { ship, action_move } => {
            let kind = crate::squad::BarKind::from_move(*action_move);
            actions::check_grant(state, *ship, kind)?;
            if let Some(k) = kind.and_then(crate::squad::BarKind::action_kind) {
                activation::check_overlap(state, *ship, k)?;
            }
            movement(state, *ship, false)
        }
        Action::PerformAction {
            ship,
            action: crate::action::ShipAction::Reposition(m),
            ..
        } if ability::grant_for(state, *ship, crate::squad::BarKind::from_move(*m)).is_none()
            && !live::after_action(state, *ship) =>
        {
            movement(state, *ship, false)
        }
        Action::Engage {
            ship,
            target,
            weapon,
        }
        | Action::EngageObstructed {
            ship,
            target,
            weapon,
        } => {
            // Krok P.13.3: atak dodatkowy z uprawnienia przebiegu (`Wait::Attack`) nie zależy
            // od fazy ani kolejki inicjatywy (zgodność z kartą sprawdza reducer).
            let bonus = ability::attack_grant(state, *ship).is_some()
                && state.ship(*ship).is_some_and(|s| s.owner == actor);
            if !bonus {
                turn_action(state, actor, *ship, &[Phase::Engagement])?;
            } else if state.phase == Phase::Setup {
                return Err(RuleError::WrongPhase);
            }
            // Cudzy statek: błąd formalny (`NotOwner`) zgłasza reducer.
            if state.unit_owner(*ship) == Some(actor) {
                declare_line(
                    state,
                    *ship,
                    *target,
                    *weapon,
                    matches!(action, Action::EngageObstructed { .. }),
                )?;
            }
            Ok(())
        }
        Action::RotateTurret { ship, facing } => {
            targeting::check_rotate(state, actor, *ship, *facing)
        }
        Action::Pass { ship } => {
            turn_action(state, actor, *ship, &[Phase::Activation, Phase::Engagement])
        }
        Action::SkipAction { ship } => activation::check_skip(state, *ship),
        Action::NextPhase => can_advance(state),
        Action::RollCommit {
            spec: RollSpec::Damage { ship, .. } | RollSpec::ExposeDamage { ship },
            ..
        } if state.abilities.repair_target() == Some(*ship) => {
            Err(RuleError::Pending { ship: *ship })
        }
        // RR DESTROYED: statek z liczbą kart uszkodzeń >= kadłub jest zniszczony od razu, także
        // gdy w ogniu jednoczesnym stoi jeszcze na stole (R10); naprawa karty tego nie cofa.
        Action::RepairDamage { ship, .. } if state.ship(*ship).is_some_and(destroyed) => {
            Err(RuleError::ShipDestroyed { ship: *ship })
        }
        Action::RepairDamage { ship, card } => {
            let rt = &state.abilities;
            if rt.damage_pending(*ship, *card) || rt.repair_target() == Some(*ship) {
                Err(RuleError::Pending { ship: *ship })
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

/// Krok kolejki statku `id` (odsłonięcie, aktywacja, atak, pas): statek musi być na kolejce,
/// a zobowiązanie statku innej inicjatywy wstrzymuje kolejkę do jego rozwiązania.
fn queue_step(state: &GameState, id: ObjectId) -> Result<(), RuleError> {
    if !is_current(state, id) {
        return Err(RuleError::NotYourTurn { ship: id });
    }
    // Krok P.13.5: obowiązek "before you activate/engage" statku przed jego krokiem.
    if ability::moments::window_pending(state, id) {
        return Err(RuleError::Pending { ship: id });
    }
    match pending::blocks_step(state, id) {
        Some(ship) => Err(RuleError::Pending { ship }),
        None => Ok(()),
    }
}

/// Manewr albo ruch z akcji: w planowaniu nigdy; w aktywacji statek nieaktywowany tylko na
/// swojej kolejce, a manewr dodatkowo z odsłoniętą tarczą; poza tym wolne.
fn movement(state: &GameState, id: ObjectId, maneuver: bool) -> Result<(), RuleError> {
    let Some(ship) = state.ships.get(&id) else {
        return Ok(());
    };
    match state.phase {
        Phase::Planning => Err(RuleError::WrongPhase),
        Phase::Activation
            if maneuver
                && ability::hooks::last(state, id, ship, |hook| {
                    (*hook == crate::ability::Hook::SkippedManeuver).then_some(())
                })
                .is_some() =>
        {
            Err(RuleError::ManeuverSkipped { ship: id })
        }
        Phase::Activation if !ship.activated => {
            queue_step(state, id)?;
            if maneuver && state.dials.get(&id).is_none_or(|d| d.revealed.is_none()) {
                Err(RuleError::DialNotRevealed { ship: id })
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

/// `Engage` i `Pass`: własny statek, dozwolona faza, statek na kolejce.
fn turn_action(
    state: &GameState,
    actor: PlayerId,
    id: ObjectId,
    phases: &[Phase],
) -> Result<(), RuleError> {
    if state.unit_owner(id) != Some(actor) {
        return Ok(());
    }
    if !phases.contains(&state.phase) {
        Err(RuleError::WrongPhase)
    } else {
        queue_step(state, id)
    }
}

/// [`validate`] razem z kontrolą formalną, bez zmiany stanu (akcja stosowana na kopii).
pub fn check(state: &GameState, actor: PlayerId, action: &Action) -> Result<(), ActionError> {
    check_with_events(state, actor, action).map(|_| ())
}

/// Jak [`check`], ale zachowuje wynik symulacji na kopii. Lista celów
/// odczytuje z deklaracji faktyczny zasięg i przesłonięcie linii ataku.
pub fn check_with_events(
    state: &GameState,
    actor: PlayerId,
    action: &Action,
) -> Result<Vec<crate::action::Event>, ActionError> {
    reduce(&mut state.clone(), actor, action)
}
