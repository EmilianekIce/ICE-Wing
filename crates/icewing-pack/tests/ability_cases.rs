//! Przypadki testowe programów kart (krok P.13.1, PLAN.md P-D14 pkt 11): pliki
//! `overrides\abilities\cases\<grupa>.ron`, uruchamiane na rdzeniu bez grafiki:
//! `cargo test -p icewing-pack --test ability_cases`.
//!
//! Przypadek: statki (właściciel, poza w mm, karty z kluczem programu `sekcja.xws` z plików
//! źródłowych), faza startowa, kroki (akcje graczy, odmowy z powodem, uczciwe rzuty, tarcze),
//! oczekiwany stan. Każda akcja, która ma wpis cofania, jest dodatkowo cofana (`Undo`) i stan po
//! cofnięciu musi być równy stanowi sprzed akcji; na końcu log jest odtwarzany od początku i
//! hash musi się zgadzać. Opis formatu: `docs\ability-authoring.md`.

#[path = "../src/ability_src.rs"]
#[allow(unused_imports)]
mod ability_src;

use std::collections::BTreeMap;

use ability_src::{Section, Specs};
use icewing_core::ability::{CardProgram, ExtraCard, ExtraKind, SpecEntry};
use icewing_core::action::{AbilityDeny, AbilityInput, Action, ActionError};
use icewing_core::fair::{Secrets, contribute};
use icewing_core::geometry::device::DeviceKind;
use icewing_core::geometry::{BaseSize, Maneuver, ObjectId, Pose};
use icewing_core::log::{LogEntry, execute, replay};
use icewing_core::rules;
use icewing_core::save::SaveFile;
use icewing_core::signal::CardSlot;
use icewing_core::squad::{
    ArcAttack, CardAttack, CardRef, DialManeuver, Difficulty, ShipCard, Squad, UpgradeCard,
};
use icewing_core::state::{
    Counter, DieFace, GameId, GameState, Phase, PlayerId, RollOutcome, RollSpec, Token, state_hash,
};
use serde::Deserialize;

const GAME: GameId = GameId([0xAB; 16]);

fn d3() -> u8 {
    3
}

fn hull3() -> u16 {
    3
}

fn two() -> u8 {
    2
}

fn front() -> Vec<String> {
    vec!["Front Arc".into()]
}

fn small() -> BaseSize {
    BaseSize::Small
}

/// Ulepszenie statku przypadku: klucz programu (`upgrades.<xws>` albo sama nazwa bez programu),
/// slot, ładunki, dwustronność.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseUpgrade {
    #[serde(default)]
    illicit_options: Vec<CaseUpgrade>,
    key: String,
    #[serde(default)]
    bar: Vec<icewing_core::squad::BarEntry>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    slot: String,
    #[serde(default)]
    charges: u16,
    #[serde(default)]
    charge_recover: i8,
    #[serde(default)]
    dual: bool,
    /// Atak karty (broń specjalna; krok P.13.3).
    #[serde(default)]
    attack: Option<CardAttack>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseShip {
    #[serde(default)]
    dial: Vec<DialManeuver>,
    #[serde(default)]
    bar: Option<Vec<icewing_core::squad::BarEntry>>,
    owner: PlayerId,
    /// Środek bazy w mm; host kursem 0 (+Y), gość 180 stopni.
    at: (i32, i32),
    /// Klucz programu pilota (`pilots.<xws>`); brak = pilot bez programu.
    #[serde(default)]
    pilot: Option<String>,
    #[serde(default)]
    pilot_name: Option<String>,
    #[serde(default)]
    limited: u8,
    #[serde(default)]
    ship_ability: Option<String>,
    #[serde(default)]
    ship_ability_name: Option<String>,
    #[serde(default)]
    faction: Option<String>,
    #[serde(default)]
    droid: bool,
    #[serde(default)]
    ship: Option<String>,
    #[serde(default = "small")]
    size: BaseSize,
    #[serde(default)]
    upgrades: Vec<CaseUpgrade>,
    #[serde(default = "d3")]
    initiative: u8,
    #[serde(default = "hull3")]
    hull: u16,
    #[serde(default = "two")]
    agility: u8,
    #[serde(default)]
    shields: u16,
    #[serde(default)]
    charges: u16,
    #[serde(default)]
    force: u16,
    #[serde(default)]
    force_recover: i8,
    #[serde(default)]
    charge_recover: i8,
    /// Łuki broni głównej (nazwy z danych).
    #[serde(default = "front")]
    attacks: Vec<String>,
    #[serde(default)]
    turret_front_rear: bool,
    /// Żetony na starcie (dokładane akcją `AddToken` przed fazą przypadku).
    #[serde(default)]
    tokens: Vec<Token>,
}

#[derive(Debug, Deserialize)]
enum Step {
    /// Atak gospodarza na gościa. Faktyczne rzuty, ustawienie ścianek i cztery
    /// okna Done. Kończy w pierwszym oknie przed neutralizacją.
    BeforeNeutralize(Vec<DieFace>, Vec<DieFace>),
    /// Jak wyżej, z zamknięciem obu okien przed neutralizacją.
    Neutralize(Vec<DieFace>, Vec<DieFace>),
    /// Akcja gracza, która musi przejść.
    Do(PlayerId, Action),
    /// Akcja odrzucona z powodem zdolności.
    Deny(PlayerId, Action, AbilityDeny),
    /// Akcja odrzucona innym błędem (dowolnym).
    Fail(PlayerId, Action),
    /// Uczciwy rzut gracza (commit, wkład przeciwnika, ujawnienie).
    Roll(PlayerId, RollSpec),
    /// Zakrycie i odsłonięcie tarczy statku manewrem.
    Reveal(ObjectId, Maneuver),
    /// Zaplanowanie manewru bez odsłaniania tarczy w tej fazie.
    Stash(PlayerId, String),
    Unstash(ObjectId),
    ShowCommit(ObjectId),
    Commit(ObjectId, Maneuver),
    /// Potwierdzenie istniejącej tarczy sekretami właściciela.
    FlipDial(ObjectId),
    /// Kontrola w trakcie: przebieg czeka na tego gracza.
    Waiting(PlayerId),
    /// Karty widoczne w obowiązkowym wyborze przy zadawaniu obrażeń.
    Draw(PlayerId, Vec<icewing_core::state::DamageKind>),
}

#[derive(Debug, Deserialize)]
enum Expect {
    Fuses(ObjectId, u8, u8),
    Exposed(ObjectId, Vec<icewing_core::state::DamageKind>),
    Review(Option<PlayerId>),
    Known(ObjectId, u8),
    Reserve(ObjectId),
    Destruction(Option<ObjectId>),
    MissionScore(PlayerId, u16),
    CardPoints(ObjectId, String, u16),
    /// Pozostałe urządzenia w kolejności zrzutu: rodzaj, statek, liczba bezpieczników.
    Devices(Vec<(DeviceKind, ObjectId, u8)>),
    /// Dokładne położenie początku układu żetonu w mikrometrach.
    DevicePosition(usize, i32, i32),
    Obstacles(usize),
    Results(u8, u8),
    Initiative(ObjectId, u8),
    Queue(ObjectId, u8),
    Dial(ObjectId, Vec<Difficulty>),
    Tokens(ObjectId, Token, u16),
    Counter(ObjectId, Counter, u16),
    /// Na kogo czeka przebieg (`None` = nic nie czeka).
    Waiting(Option<PlayerId>),
    /// Karta stanu (`xws`) na statku.
    Condition(ObjectId, String),
    /// Statek nadal jest na planszy i nie ma już tej karty stanu.
    NoCondition(ObjectId, String),
    /// Żetony na karcie statku.
    CardTokens(ObjectId, CardSlot, Token, u16),
    Phase(Phase),
    /// Ścianki rzutu kośćmi (krok P.13.3).
    Faces(u32, Vec<DieFace>),
    /// Liczba ataków statku w tej rundzie (`Ship::attacks_round`; krok P.13.3).
    Attacks(ObjectId, usize),
    Dice(u8, u8),
    Obstructed(bool),
    Turret(ObjectId, rules::TurretFacing),
    Heading(ObjectId, i32),
    FaceupDial(ObjectId, Maneuver),
    ShownDial(ObjectId, Maneuver),
    RevealedDial(ObjectId, Maneuver),
    Equipment(ObjectId, Vec<String>),
    UpgradeFlipped(ObjectId, u8, bool),
    Position(ObjectId, i32, i32),
    DamageCount(ObjectId, usize),
    Removed(ObjectId),
    DamagePool(PlayerId, icewing_core::state::DamageKind, u8),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    /// Początkowa wartość licznika ziaren. Pozwala sprawdzić różne wyniki
    /// uczciwego rzutu karty bez ręcznej zmiany ścianek po rozliczeniu.
    #[serde(default)]
    seed_counter: u8,
    /// Statki: najpierw hosta, potem gościa (identyfikatory 1, 2, ... w tej kolejności).
    ships: Vec<CaseShip>,
    /// Pełne rozstawienie: (xws, x mm, y mm, obrót w stopniach). Po trzy na gracza.
    #[serde(default)]
    obstacles: Vec<(String, i32, i32, i32)>,
    /// Faza przypadku (`SetPhase` z rozstawienia, runda 1); brak = rozstawienie.
    #[serde(default)]
    phase: Option<Phase>,
    /// Karty dodatkowe eskadr (gracz, `xws` karty stanu; program z `conditions.<xws>`, jeśli
    /// jest).
    #[serde(default)]
    extras: Vec<(PlayerId, String)>,
    steps: Vec<Step>,
    expect: Vec<Expect>,
}

fn program(specs: &Specs, key: &str) -> CardProgram {
    let (sec, k) = key.split_once('.').unwrap_or_else(|| panic!("klucz {key}"));
    let sec = Section::ALL
        .into_iter()
        .find(|s| s.name() == sec)
        .unwrap_or_else(|| panic!("sekcja {sec}"));
    let entry = &specs
        .get(sec, k)
        .unwrap_or_else(|| panic!("brak wpisu {key}"))
        .entry;
    match entry {
        SpecEntry::Program(p) => p.clone(),
        SpecEntry::Same(t) => match &specs.get(sec, t).expect("Same").entry {
            SpecEntry::Program(p) => p.clone(),
            _ => panic!("Same {t}"),
        },
        SpecEntry::None(_) => CardProgram::default(),
    }
}

fn upgrade_card(specs: &Specs, u: &CaseUpgrade) -> UpgradeCard {
    let (prog, xws) = match u.key.split_once('.') {
        Some((_, x)) => (program(specs, &u.key), x.to_string()),
        None => (CardProgram::default(), u.key.clone()),
    };
    let prog_b = if u.dual {
        let b = format!("{}-sideb", u.key);
        if u.key.contains('.') && specs_has(specs, &b) {
            program(specs, &b)
        } else {
            CardProgram::default()
        }
    } else {
        CardProgram::default()
    };
    UpgradeCard {
        illicit_options: u
            .illicit_options
            .iter()
            .map(|o| upgrade_card(specs, o))
            .collect(),
        card: CardRef {
            name: u.name.clone().unwrap_or_else(|| xws.clone()),
            xws,
        },
        slot: if u.slot.is_empty() {
            "Crew".into()
        } else {
            u.slot.clone()
        },
        points: 0,
        charges: u.charges,
        dual: u.dual,
        charge_recover: u.charge_recover,
        charges_b: 0,
        charge_recover_b: 0,
        attack: u.attack.clone(),
        program: prog,
        bar: [u.bar.clone(), Vec::new()],
        program_b: prog_b,
    }
}

#[test]
fn every_declared_ability_has_engine_support() {
    let specs = ability_src::builtin().unwrap();
    let mut missing = Vec::new();
    for section in Section::ALL {
        for (key, entry) in specs.section(section) {
            if let SpecEntry::Program(program) = &entry.entry {
                for a in &program.abilities {
                    if !rules::ability::supported(a) {
                        missing.push(format!("{}.{key} / {}", section.name(), a.label));
                    }
                }
            }
        }
    }
    assert!(missing.is_empty(), "Unsupported abilities: {missing:?}");
}

fn ship_card(specs: &Specs, s: &CaseShip) -> ShipCard {
    let r = |xws: &str| CardRef {
        xws: xws.into(),
        name: xws.into(),
    };
    ShipCard {
        pilot: CardRef {
            name: s.pilot_name.clone().unwrap_or_else(|| "pilot".into()),
            ..r(s
                .pilot
                .as_deref()
                .and_then(|k| k.strip_prefix("pilots."))
                .unwrap_or("pilot"))
        },
        ship: r(s.ship.as_deref().unwrap_or("t65xwing")),
        ship_ability_name: s.ship_ability_name.clone(),
        droid: s.droid,
        faction: s.faction.clone().unwrap_or_else(|| "rebelalliance".into()),
        size: s.size,
        initiative: s.initiative,
        points: 4,
        loadout: 0,
        limited: s.limited,
        attacks: s
            .attacks
            .iter()
            .map(|a| ArcAttack {
                arc: a.clone(),
                value: 3,
            })
            .collect(),
        agility: s.agility,
        hull: s.hull,
        shields: s.shields,
        charges: s.charges,
        force: s.force,
        dial: s.dial.clone(),
        upgrades: s.upgrades.iter().map(|u| upgrade_card(specs, u)).collect(),
        charge_recover: s.charge_recover,
        force_recover: s.force_recover,
        turret_front_rear: s.turret_front_rear,
        turret_slots: Vec::new(),
        program: s
            .pilot
            .as_deref()
            .map(|k| program(specs, k))
            .unwrap_or_default(),
        bar: s.bar.clone(),
        ship_program: s
            .ship_ability
            .as_deref()
            .map(|k| program(specs, k))
            .unwrap_or_default(),
    }
}

fn specs_has(specs: &Specs, key: &str) -> bool {
    key.split_once('.').is_some_and(|(sec, k)| {
        Section::ALL
            .into_iter()
            .find(|s| s.name() == sec)
            .is_some_and(|s| specs.get(s, k).is_some())
    })
}

/// Stan bez `seq` i stosów cofania.
fn norm(s: &GameState) -> GameState {
    let mut s = s.clone();
    s.seq = 0;
    for p in &mut s.players {
        p.undo.clear();
    }
    s
}

struct Run {
    s: GameState,
    log: Vec<LogEntry>,
    sec: [Secrets; 2],
    n: u8,
    undos: u32,
    probes: u32,
    denied: u32,
    checkpoint: Option<GameState>,
}

/// Każda odmowa ma być identyczna przy sprawdzaniu i wykonaniu.
/// Próbujemy na żywym stanie, zanim gracz wykona poprawną akcję.
fn rejected(s: &mut GameState, name: &str, who: PlayerId, a: &Action) -> ActionError {
    let before = s.clone();
    let hash = state_hash(s);
    let preflight = rules::check(s, who, a)
        .err()
        .unwrap_or_else(|| panic!("{name}: oczekiwana odmowa dla {who:?} {a:?}"));
    let err = execute(s, who, a.clone()).unwrap_err();
    assert_eq!(err, preflight, "{name}: {a:?}");
    assert_eq!(s, &before, "{name}: odmowa zmieniła stan");
    assert_eq!(state_hash(s), hash, "{name}: odmowa zmieniła hash");
    err
}

impl Run {
    fn exec(&mut self, who: PlayerId, a: Action) -> Result<Vec<icewing_core::Event>, ActionError> {
        let (entry, events) = execute(&mut self.s, who, a)?;
        self.s.validate().expect("stan spójny");
        self.log.push(entry);
        if self.checkpoint.is_none() && self.s.abilities.waiting().is_some() {
            self.checkpoint = Some(self.s.clone());
        }
        Ok(events)
    }

    /// Akcja z kontrolą cofania: `Undo` wraca do stanu sprzed akcji (na kopii stanu).
    fn act(&mut self, name: &str, who: PlayerId, a: Action) {
        // Pozycja testowa może nie mieć zwykłego kroku akcji. Sprawdzamy
        // oddzielnie kliknięcia i odpowiedzi, które nie wymagają tego kroku.
        if matches!(a, Action::AbilityInput { .. })
            || matches!(a, Action::UseCardAbility { ship, card, ability }
                if self.s.ship(ship).and_then(|s| rules::ability::program(&self.s, s, card))
                    .and_then(|p| p.abilities.get(usize::from(ability)))
                    .is_some_and(|s| !matches!(s.when, icewing_core::ability::When::Action(_))))
        {
            rules::validate_live(&self.s, who, &a)
                .unwrap_or_else(|e| panic!("{name} live {a:?}: {e}"));
        }
        let invalid = match a {
            Action::UseCardAbility { ship, card, .. } => Some(Action::UseCardAbility {
                ship,
                card,
                ability: u8::MAX,
            }),
            Action::AbilityInput { .. } => Some(Action::AbilityInput {
                input: AbilityInput::Option(u8::MAX),
            }),
            _ => None,
        };
        if let Some(bad) = invalid {
            rejected(&mut self.s, name, who.opponent(), &a);
            rejected(&mut self.s, name, who, &bad);
            self.probes += 2;
            assert_eq!(rules::check(&self.s, who, &a), Ok(()), "{name}: {a:?}");
        }
        let before = self.s.clone();
        let events = self
            .exec(who, a.clone())
            .unwrap_or_else(|e| panic!("{name}: {a:?} odrzucone: {e}"));
        if self.s.player(who).undo.last().map(|e| e.seq) == Some(self.s.seq) {
            let mut copy = self.s.clone();
            execute(&mut copy, who, Action::Undo).expect("Undo");
            copy.validate().expect("stan po Undo");
            // Identyfikator raz przyznany nie wraca do puli po cofnięciu wystawienia.
            if events
                .iter()
                .any(|e| matches!(e, icewing_core::Event::DevicePlaced { .. }))
            {
                assert_eq!(
                    copy.next_id, self.s.next_id,
                    "{name}: Undo ponownie używa id"
                );
                copy.next_id = before.next_id;
            }
            assert_eq!(norm(&copy), norm(&before), "{name}: Undo po {a:?}");
            self.undos += 1;
        }
    }

    fn roll(&mut self, name: &str, who: PlayerId, spec: RollSpec) {
        self.n = self.n.wrapping_add(1);
        let roll = self.s.next_roll;
        let from_card = matches!(spec, RollSpec::ModReroll { .. } | RollSpec::Ability { .. });
        let a = self.sec[usize::from(who.index())].commit_roll(spec, [self.n; 32]);
        if from_card {
            rules::validate_live(&self.s, who, &a)
                .unwrap_or_else(|e| panic!("{name} live {a:?}: {e}"));
        }
        self.exec(who, a)
            .unwrap_or_else(|e| panic!("{name}: commit {e}"));
        self.exec(who.opponent(), contribute(roll, [self.n ^ 0x55; 32]))
            .unwrap_or_else(|e| panic!("{name}: wkład {e}"));
        let reveal = self.sec[usize::from(who.index())]
            .reveal_roll(&self.s, roll)
            .expect("sekret rzutu");
        self.exec(who, reveal)
            .unwrap_or_else(|e| panic!("{name}: ujawnienie {e}"));
    }

    fn commit(&mut self, name: &str, ship: ObjectId, m: Maneuver) {
        let who = self.s.ship(ship).expect("statek").owner;
        self.n = self.n.wrapping_add(1);
        let i = usize::from(who.index());
        let a = self.sec[i].commit_dial(ship, m, [self.n; 32]);
        self.exec(who, a)
            .unwrap_or_else(|e| panic!("{name}: tarcza {e}"));
    }

    fn reveal(&mut self, name: &str, ship: ObjectId, m: Maneuver) {
        self.commit(name, ship, m);
        let who = self.s.ship(ship).expect("statek").owner;
        let i = usize::from(who.index());
        let r = self.sec[i]
            .reveal_dial(&self.s, ship)
            .expect("sekret tarczy");
        self.act(name, who, r);
    }
}

#[derive(Default)]
struct Summary {
    cases: u32,
    probes: u32,
    denied: u32,
    checkpoints: u32,
    undos: u32,
}

fn run_case(specs: &Specs, c: &Case, sum: &mut Summary) {
    let mut r = Run {
        s: GameState::new(GAME),
        log: Vec::new(),
        sec: [Secrets::new(GAME), Secrets::new(GAME)],
        n: c.seed_counter,
        undos: 0,
        probes: 0,
        denied: 0,
        checkpoint: None,
    };
    let mut ids = Vec::new();
    for p in PlayerId::ALL {
        let ships: Vec<&CaseShip> = c.ships.iter().filter(|s| s.owner == p).collect();
        if ships.is_empty() {
            continue;
        }
        let mut squad = Squad {
            name: String::new(),
            faction: "rebelalliance".into(),
            points_set: "XWA".into(),
            points: 0,
            ships: ships.iter().map(|s| ship_card(specs, s)).collect(),
            extras: c
                .extras
                .iter()
                .filter(|(q, _)| *q == p)
                .map(|(_, x)| ExtraCard {
                    xws: x.clone(),
                    name: x.clone(),
                    kind: ExtraKind::Condition,
                    program: if specs_has(specs, &format!("conditions.{x}")) {
                        program(specs, &format!("conditions.{x}"))
                    } else {
                        CardProgram::default()
                    },
                })
                .collect(),
        };
        // Jak przy imporcie XWS, urządzenia trafiają do eskadry tylko przez wystawiającą
        // je kartę. Warianty jednego ulepszenia współdzielą program żetonu.
        for ship in &squad.ships {
            for prog in [&ship.program, &ship.ship_program].into_iter().chain(
                ship.upgrades
                    .iter()
                    .flat_map(|u| [&u.program, &u.program_b]),
            ) {
                for xws in icewing_data::abilities::referenced_conditions(prog) {
                    let key = format!("devices.{xws}");
                    if specs_has(specs, &key) && !squad.extras.iter().any(|e| e.xws == xws) {
                        squad.extras.push(ExtraCard {
                            name: xws.clone(),
                            xws,
                            kind: if matches!(
                                key.as_str(),
                                "devices.drk1probedroid" | "devices.buzzdroidswarm"
                            ) || key.ends_with("commandos")
                            {
                                ExtraKind::Remote
                            } else {
                                ExtraKind::Device
                            },
                            program: program(specs, &key),
                        });
                    }
                }
            }
        }
        r.exec(p, Action::SpawnSquad { player: p, squad })
            .unwrap_or_else(|e| panic!("{}: eskadra {e}", c.name));
        ids.extend(ships);
    }
    let by_id: BTreeMap<ObjectId, &CaseShip> =
        r.s.ships.keys().copied().zip(ids.iter().copied()).collect();
    for (&id, s) in &by_id {
        let guest = s.owner == PlayerId::Guest;
        let pose = Pose::new(
            s.at.0 * 1000,
            s.at.1 * 1000,
            if guest { 180_000 } else { 0 },
        );
        r.exec(s.owner, Action::SetPose { object: id, pose })
            .unwrap_or_else(|e| panic!("{}: poza {e}", c.name));
        for t in &s.tokens {
            r.exec(
                s.owner,
                Action::AddToken {
                    ship: id,
                    token: *t,
                },
            )
            .unwrap_or_else(|e| panic!("{}: żeton {e}", c.name));
        }
    }
    if !c.obstacles.is_empty() {
        assert_eq!(
            c.obstacles.len(),
            6,
            "{}: potrzeba sześciu przeszkód",
            c.name
        );
        for (player, set) in PlayerId::ALL
            .into_iter()
            .zip(c.obstacles.as_chunks::<3>().0)
        {
            let xws = set.iter().map(|(key, ..)| key.clone()).collect();
            r.act(&c.name, player, Action::SelectObstacles { xws });
        }
        r.roll(&c.name, PlayerId::Host, RollSpec::FirstPlayer);
        for (i, &(_, x, y, angle)) in c.obstacles.iter().enumerate() {
            let player = icewing_core::rules::obstacle::placing(&r.s).expect("kolej rozstawienia");
            let id = r.s.obstacles.tokens[i].id;
            let pose = Pose::new(x * 1000, y * 1000, angle * 1000);
            r.act(&c.name, player, Action::PlaceObstacle { id, pose });
        }
    }
    if let Some(phase) = c.phase {
        r.exec(PlayerId::Host, Action::SetPhase { phase, round: 1 })
            .unwrap_or_else(|e| panic!("{}: faza {e}", c.name));
    }
    let initial_log = r.log.len();
    for (k, step) in c.steps.iter().enumerate() {
        let name = format!("{} krok {k}", c.name);
        match step {
            Step::BeforeNeutralize(red, green) | Step::Neutralize(red, green) => {
                use PlayerId::{Guest, Host};
                for (owner, faces) in [(Host, red), (Guest, green)] {
                    let count = faces.len() as u8;
                    let spec = if owner == Host {
                        RollSpec::Attack { count }
                    } else {
                        RollSpec::Defense { count }
                    };
                    let roll = r.s.next_roll;
                    r.roll(&name, owner, spec);
                    for (i, &face) in faces.iter().enumerate() {
                        r.act(
                            &name,
                            owner,
                            Action::SetDieFace {
                                roll,
                                die: i as u8,
                                face,
                            },
                        );
                    }
                    r.act(&name, owner.opponent(), Action::EndDiceStep);
                    r.act(&name, owner, Action::EndDiceStep);
                }
                if matches!(step, Step::Neutralize(..)) {
                    r.act(&name, Host, Action::EndDiceStep);
                    r.act(&name, Guest, Action::EndDiceStep);
                }
            }
            Step::Do(p, a) => r.act(&name, *p, a.clone()),
            Step::Deny(p, a, reason) => {
                let e = rejected(&mut r.s, &name, *p, a);
                r.denied += 1;
                assert_eq!(
                    e,
                    ActionError::AbilityDenied { reason: *reason },
                    "{name}: {a:?}"
                );
            }
            Step::Fail(p, a) => {
                rejected(&mut r.s, &name, *p, a);
                r.denied += 1;
            }
            Step::Roll(p, spec) => r.roll(&name, *p, spec.clone()),
            Step::Reveal(ship, m) => r.reveal(&name, *ship, *m),
            Step::Stash(who, key) => {
                let nonce = [137; 32];
                let digest = rules::cards::secret_commit(key, &nonce);
                r.sec[usize::from(who.index())]
                    .conditions
                    .insert(digest, (key.clone(), nonce));
                r.act(
                    &name,
                    *who,
                    Action::AbilityInput {
                        input: icewing_core::action::AbilityInput::Commit(digest),
                    },
                );
            }
            Step::Unstash(id) => {
                let who = r.s.ships[id].owner;
                let secrets = &mut r.sec[usize::from(who.index())];
                secrets.prune(&r.s);
                let restored = Secrets::from_bytes(&secrets.to_bytes()).unwrap();
                let (xws, nonce) = restored.conditions[&r.s.abilities.illicit[id]].clone();
                r.act(
                    &name,
                    who,
                    Action::AbilityInput {
                        input: icewing_core::action::AbilityInput::Reveal { xws, nonce },
                    },
                );
            }
            Step::ShowCommit(ship) => {
                let who = r.s.ships[ship].owner;
                let show = r.sec[usize::from(who.index())]
                    .reveal_dial(&r.s, *ship)
                    .unwrap();
                r.act(&name, who, show);
            }
            Step::Commit(ship, m) => r.commit(&name, *ship, *m),
            Step::FlipDial(ship) => {
                let owner = r.s.ships[ship].owner;
                let secrets = &mut r.sec[usize::from(owner.index())];
                secrets.prune(&r.s);
                let action = secrets.reveal_dial(&r.s, *ship).expect("sekret tarczy");
                r.act(&name, owner, action);
            }
            Step::Draw(p, cards) => {
                let review =
                    r.s.abilities
                        .damage_review
                        .as_ref()
                        .expect("oczekiwano wyboru karty obrażeń");
                assert_eq!(review.player, Some(*p), "{name}");
                assert_eq!(&review.draw, cards, "{name}");
                let mut damaged = r.s.clone();
                damaged
                    .abilities
                    .damage_review
                    .as_mut()
                    .unwrap()
                    .draw
                    .clear();
                assert!(
                    damaged.validate().is_err(),
                    "{name}: brak obowiązkowego doboru"
                );
                damaged.abilities.damage_review.as_mut().unwrap().draw =
                    vec![icewing_core::state::DamageKind::DamagedEngine; 3];
                assert!(
                    damaged.validate().is_err(),
                    "{name}: za dużo kopii jednej karty"
                );
            }
            Step::Waiting(p) => {
                assert_eq!(r.s.abilities.waiting().map(|(_, w)| w), Some(*p), "{name}");
            }
        }
    }
    for e in &c.expect {
        match e {
            Expect::Devices(devices) => {
                let actual: Vec<_> =
                    r.s.devices
                        .tokens
                        .iter()
                        .map(|d| (d.kind, d.ship, d.fuses))
                        .collect();
                assert_eq!(&actual, devices, "{}: urządzenia", c.name);
            }
            Expect::DevicePosition(index, x, y) => {
                let pose = r.s.devices.tokens[*index].pose;
                assert_eq!((pose.x, pose.y), (*x, *y), "{}: pozycja urządzenia", c.name);
            }
            Expect::Obstacles(n) => assert_eq!(
                r.s.obstacles
                    .tokens
                    .iter()
                    .filter(|o| o.pose.is_some())
                    .count(),
                *n,
                "{}: przeszkody",
                c.name
            ),
            Expect::Results(hits, crits) => {
                let result = rules::outcome(&r.s).expect("atak");
                assert_eq!((result.hits, result.crits), (*hits, *crits), "{}", c.name);
            }
            Expect::Initiative(id, n) => assert_eq!(rules::initiative(&r.s, *id), *n, "{}", c.name),
            Expect::Queue(id, n) => assert_eq!(
                rules::queue(&r.s)
                    .iter()
                    .find(|q| q.ship == *id)
                    .map(|q| q.initiative),
                Some(*n),
                "{}",
                c.name
            ),
            Expect::Dial(id, colors) => {
                let dial = &r.s.ship(*id).unwrap().card.as_ref().unwrap().dial;
                let actual: Vec<_> = dial
                    .iter()
                    .map(|d| rules::maneuver_difficulty(&r.s, *id, d.maneuver))
                    .collect();
                assert_eq!(&actual, colors, "{}", c.name);
            }
            Expect::Tokens(ship, t, n) => {
                let have = r.s.ship(*ship).map_or(0, |s| s.token_count(*t));
                assert_eq!(have, *n, "{}: żetony {t:?} statku {ship}", c.name);
            }
            Expect::Counter(ship, counter, n) => {
                let have = r.s.ship(*ship).map_or(0, |s| s.counter(*counter));
                assert_eq!(have, *n, "{}: licznik {counter:?} statku {ship}", c.name);
            }
            Expect::Exposed(ship, cards) => assert_eq!(
                r.s.ships[ship]
                    .damage
                    .iter()
                    .filter(|c| c.faceup)
                    .filter_map(|c| c.kind)
                    .collect::<Vec<_>>(),
                *cards,
                "{}: odkryte uszkodzenia",
                c.name
            ),
            Expect::Fuses(id, slot, n) => assert_eq!(
                r.s.ships[id]
                    .card_state
                    .get(&CardSlot::Upgrade(*slot))
                    .map_or(0, |c| c.fuses),
                *n,
                "{}: bezpieczniki",
                c.name
            ),
            Expect::Review(player) => assert_eq!(
                r.s.abilities.damage_review.as_ref().and_then(|r| r.player),
                *player,
                "{}: wybór obrażeń",
                c.name
            ),
            Expect::Known(ship, n) => assert_eq!(
                r.s.ships[ship]
                    .damage
                    .iter()
                    .filter(|c| c.kind.is_some())
                    .count(),
                usize::from(*n),
                "{}: znane karty uszkodzeń",
                c.name
            ),
            Expect::Reserve(id) => assert!(
                r.s.reserve.ship(*id).is_some() && r.s.ship(*id).is_none(),
                "{}: brak w rezerwie",
                c.name
            ),
            Expect::Destruction(id) => assert_eq!(
                rules::tel::pending(&r.s),
                *id,
                "{}: decyzja o zniszczeniu",
                c.name
            ),
            Expect::MissionScore(p, n) => assert_eq!(
                rules::mission::score(&r.s, *p).total(),
                *n,
                "{}: wynik {p:?}",
                c.name
            ),
            Expect::CardPoints(id, xws, n) => assert_eq!(
                r.s.ships[id]
                    .conditions
                    .iter()
                    .find(|c| &c.xws == xws)
                    .map(|c| c.mission_points),
                Some(*n),
                "{}: punkty na karcie",
                c.name
            ),
            Expect::Condition(ship, xws) | Expect::NoCondition(ship, xws) => {
                let s = r.s.ship(*ship).expect("statek na planszy");
                assert_eq!(
                    s.conditions.iter().any(|x| x.xws == *xws),
                    matches!(e, Expect::Condition(..)),
                    "{}: stan {xws} statku {ship}",
                    c.name
                );
            }
            Expect::CardTokens(ship, card, t, n) => {
                let have =
                    r.s.ship(*ship)
                        .and_then(|s| s.card_state.get(card))
                        .map_or(0, |cs| cs.tokens.get(t).copied().unwrap_or(0));
                assert_eq!(have, *n, "{}: żetony na karcie statku {ship}", c.name);
            }
            Expect::Phase(p) => assert_eq!(r.s.phase, *p, "{}: faza", c.name),
            Expect::Turret(id, facing) => {
                assert_eq!(r.s.ships[id].turret, *facing, "{}: wieżyczka", c.name)
            }
            Expect::ShownDial(id, m) => {
                let d = &r.s.dials[id];
                assert_eq!(
                    (d.shown, d.revealed),
                    (Some(*m), None),
                    "{}: dial inspection",
                    c.name
                );
            }
            Expect::RevealedDial(id, m) => assert_eq!(
                r.s.dials[id].revealed,
                Some(*m),
                "{}: manewr na tarczy",
                c.name
            ),
            Expect::Equipment(id, keys) => {
                let ship = r.s.ship(*id).unwrap();
                let actual = ship
                    .card
                    .as_ref()
                    .unwrap()
                    .upgrades
                    .iter()
                    .filter(|u| !u.assigned_away())
                    .map(|u| u.card.xws.clone())
                    .collect::<Vec<_>>();
                assert_eq!(&actual, keys, "{}: equipment", c.name);
            }
            Expect::UpgradeFlipped(id, card, side_b) => assert_eq!(
                r.s.ships[id].flipped.contains(card),
                *side_b,
                "{}: strona karty",
                c.name
            ),
            Expect::FaceupDial(id, m) => {
                let dial = r.s.dials[id];
                assert_eq!(dial.shown, Some(*m), "{}: odwrócenie tarczy", c.name);
                assert!(
                    dial.revealed.is_none() && !dial.executed,
                    "{}: przedwczesna aktywacja",
                    c.name
                );
            }
            Expect::Position(id, x, y) => {
                let pose = r.s.ships[id].pose;
                assert_eq!((pose.x, pose.y), (*x, *y), "{}: pozycja statku", c.name);
            }
            Expect::DamageCount(id, count) => assert_eq!(
                r.s.ships[id].damage.len(),
                *count,
                "{}: karty uszkodzeń",
                c.name
            ),
            Expect::Removed(id) => assert!(
                r.s.ship(*id).is_none(),
                "{}: zniszczony statek nadal na stole",
                c.name
            ),
            Expect::DamagePool(owner, kind, n) => assert_eq!(
                rules::damage_pool(&r.s, *owner)[kind.index()],
                *n,
                "{}: pula uszkodzeń",
                c.name
            ),
            Expect::Heading(id, degrees) => {
                assert_eq!(
                    r.s.ships[id].pose.heading,
                    degrees * 1_000,
                    "{}: kurs",
                    c.name
                )
            }
            Expect::Faces(roll, faces) => match r.s.roll_results.get(roll).map(|x| &x.outcome) {
                Some(RollOutcome::Dice { faces: f, .. }) => {
                    assert_eq!(f, faces, "{}: kości rzutu {roll}", c.name);
                }
                o => panic!("{}: rzut {roll}: {o:?}", c.name),
            },
            Expect::Obstructed(obstructed) => {
                let a = r.s.attack.as_ref().expect("atak w toku");
                assert_eq!(a.obstructed, *obstructed, "{}: przesłonięcie", c.name);
            }
            Expect::Dice(red, green) => {
                let actual = (
                    icewing_core::rules::attack_dice(&r.s),
                    icewing_core::rules::defense_dice(&r.s),
                );
                assert_eq!(actual, (*red, *green), "{}: kości ataku i obrony", c.name);
            }
            Expect::Attacks(ship, n) => {
                let have = r.s.ship(*ship).map_or(0, |s| s.attacks_round.len());
                assert_eq!(have, *n, "{}: ataki statku {ship}", c.name);
            }
            Expect::Waiting(who) => {
                assert_eq!(
                    r.s.abilities.waiting().map(|(_, p)| p),
                    *who,
                    "{}: czekanie",
                    c.name
                );
            }
        }
    }
    // Odtworzenie logu od pustego stanu daje ten sam stan i hash.
    let replayed = replay(GameState::new(GAME), &r.log).expect("replay");
    assert_eq!(replayed, r.s, "{}: pełen stan po odtworzeniu", c.name);
    if let Some(snapshot) = r.checkpoint {
        let tail = r.log[snapshot.seq as usize..].to_vec();
        let bytes = SaveFile::new(snapshot, tail).to_bytes();
        let restored = SaveFile::from_bytes(&bytes)
            .unwrap()
            .checked_restore()
            .unwrap();
        assert_eq!(restored, r.s, "{}: wznowienie w trakcie decyzji", c.name);
        assert_eq!(state_hash(&restored), state_hash(&r.s), "{}", c.name);
        sum.checkpoints += 1;
    }
    assert_eq!(
        state_hash(&replayed),
        state_hash(&r.s),
        "{}: replay",
        c.name
    );
    assert!(
        r.log.len() > initial_log,
        "{}: przypadek bez kroków",
        c.name
    );
    sum.cases += 1;
    sum.undos += r.undos;
    sum.probes += r.probes;
    sum.denied += r.denied;
}

#[test]
fn ability_cases() {
    let specs = ability_src::builtin().unwrap_or_else(|e| panic!("{e}"));
    let mut done = BTreeMap::new();
    let mut sum = Summary::default();
    let mut failures = Vec::new();
    for (file, text) in ability_src::CASES {
        let cases: BTreeMap<String, Vec<Case>> =
            ron::from_str(text).unwrap_or_else(|e| panic!("{file}: {e}"));
        for (key, list) in &cases {
            assert!(specs_has(&specs, key), "{file}: {key} bez wpisu programu");
            assert!(!list.is_empty(), "{file}: {key} bez przypadków");
            for c in list {
                // Każda próba buduje własny stan. Zbierz błędy z całego katalogu
                // także wtedy, gdy pierwsza wadliwa karta jest na początku listy.
                let mut result = Summary::default();
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_case(&specs, c, &mut result);
                }))
                .is_err()
                {
                    failures.push(format!("{file}: {key} — {}", c.name));
                    continue;
                }
                sum.cases += result.cases;
                sum.undos += result.undos;
                sum.probes += result.probes;
                sum.denied += result.denied;
                sum.checkpoints += result.checkpoints;
            }
            done.insert(key.clone(), list.len());
        }
    }
    assert!(
        failures.is_empty(),
        "Nieudane próby:\n{}",
        failures.join("\n")
    );
    let index =
        icewing_data::abilities::parse_specs_bytes(&serde_json::to_vec(&specs.to_file()).unwrap());
    assert!(index.warnings.is_empty(), "{:?}", index.warnings);
    let mut keys = ability_src::case_keys().unwrap();
    keys.sort();
    keys.dedup();
    assert_eq!(keys, done.keys().cloned().collect::<Vec<_>>());
    // Przypadki wymagane przez krok P.13.1.
    for key in [
        "upgrades.r2astromech",
        "pilots.garvendreis-t65xwing",
        "pilots.majorvonreg",
        "pilots.leiaorgana",
        "pilots.asajjventress",
        "pilots.whirlwind",
        "pilots.oldteroch",
        "pilots.quinnjast",
        "upgrades.captainphasma",
        "pilots.vultskerris",
        // Krok P.13.2.
        "pilots.captainkagi",
        "pilots.hondoohnaka",
        "upgrades.hondoohnaka",
        "upgrades.feedbackarray",
        "upgrades.darthvader",
        "pilots.fearsomepredator",
        "upgrades.babufrik",
        "upgrades.staticdischargevanes",
        "pilots.takajamoreesa",
        "pilots.jekporkins",
        "upgrades.kalani",
        "upgrades.ferrospherepaint",
        "pilots.wilsateshlo",
        // Krok P.13.3.
        "pilots.moffgideon",
        "upgrades.magpulsewarheads",
        "upgrades.suppressivegunner",
        "upgrades.clonecaptainrex",
        "upgrades.bossk",
        "upgrades.stabilizedsfoils",
        "pilots.toranikulda",
        "upgrades.protontorpedoes",
        "upgrades.heavylasercannon",
        // Krok P.13.4: kolejka walki i modyfikatory akcji.
        "pilots.corranhorn",
        "upgrades.automatedtargetpriority",
        "ship_abilities.imposingbehemoth",
        "conditions.guarded",
        "upgrades.c3po-crew",
        "upgrades.c3po-republic",
        "upgrades.perceptivecopilot",
        "pilots.benthictwotubes",
        "upgrades.heightenedperception",
        "upgrades.proudtradition",
        "upgrades.proudtradition-sideb",
        // Krok P.13.5 (kod per karta; Zam Wesell: commit i nonce w testach rdzenia `card_*`).
        "pilots.aurrasing",
        "pilots.maul",
    ] {
        assert!(done.contains_key(key), "brak przypadku {key}");
    }
    assert!(sum.undos > 10 && sum.checkpoints > 0 && sum.probes > 0);
    eprintln!(
        "Klucze {}, scenariusze {}, odmowy z plików {}, dodatkowe odmowy {}, wznowienia w trakcie decyzji {}, cofnięcia {}",
        done.len(),
        sum.cases,
        sum.denied,
        sum.probes,
        sum.checkpoints,
        sum.undos
    );
}
