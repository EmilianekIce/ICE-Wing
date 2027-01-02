//! Sesja gry w aplikacji: uruchamianie (host, gość, wczytanie), `Session::poll` co klatkę,
//! dziennik zdarzeń, kolejka rzutów, prośby o animacje i komunikaty.
//!
//! Interfejs nie woła `Session` wprost: wrzuca polecenia do [`GameInbox`], a system
//! [`handle_inbox`] przekazuje je do sesji. Stan do renderu: `Game::state()`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use icewing_core::action::{Action, ActionError, Event};
use icewing_core::geometry::{
    Direction, FULL_TURN, Maneuver, Move, MoveKind, ObjectId, PART_MAX, Pose, pose_along,
};
use icewing_core::log::{LogEntry, replay_saved_entry};
use icewing_core::rules::mission::Scenario;
use icewing_core::save::SaveFile;
use icewing_core::signal::Signal;
use icewing_core::state::{
    Counter, Digest, GameId, GameState, PlayerId, RollId, RollSpec, state_hash,
};
use icewing_net::matchmaking::{self, Kind, Matchmaker, Opponents, Preferences, View};
use icewing_net::{
    DataVersion, RelayChoice, Role, Session, SessionConfig, SessionEvent, SyncKind, Ticket,
};

use crate::data_update::CardData;
use crate::dice3d::TrayId;
use crate::pack::Pack;
use crate::pointer::Pointers;
use crate::profile::{KeyRole, Profile, copy_save_set, hex, secrets_path};
use crate::testships;
use crate::text::{self, LineKind};

pub(crate) mod dice_stats;
mod lost;
pub(crate) mod practice;
pub mod solo;
mod templates;
pub(crate) mod triggers;

/// Najwięcej wierszy dziennika w pamięci.
const MAX_JOURNAL: usize = 1000;
/// Czas animacji cofnięcia (s).
const UNDO_SECONDS: f32 = 0.3;
/// Liczba próbek trajektorii w animacji.
const MOVE_SAMPLES: u16 = 48;
/// Czas wyświetlania komunikatu (s).
pub const TOAST_SECONDS: f32 = 5.0;

/// Klucz lokalnych wyborów gracza. Każdy Chat dodaje jeden wpis i jeden wiersz
/// rozmowy, więc tylko inne akcje (również Undo) zmieniają ten licznik.
/// Numery wpisów w protokole, dzienniku i historii cofania pozostają bez zmian.
pub(crate) fn table_revision(st: &GameState) -> u64 {
    st.seq.saturating_sub(st.chat.len() as u64)
}

/// Ustawienia sieci i profilu z wiersza poleceń.
#[derive(Resource, Debug, Clone)]
pub struct NetSettings {
    pub profile: Profile,
    pub name: String,
    pub relay: RelayChoice,
    pub bind: Option<SocketAddr>,
    pub ticket_file: Option<PathBuf>,
}

/// Polecenie interfejsu lub skryptu dla sesji.
#[derive(Debug, Clone)]
pub enum GameCmd {
    Practice(practice::Lesson),
    Solo(solo::Config),
    /// Permission for one prepared reply to this exact public position.
    SoloNext {
        game_id: GameId,
        seq: u64,
    },
    Search(Kind, Opponents, Option<Scenario>),
    CampaignHost(Scenario),
    CampaignJoin {
        ticket: String,
        scenario: Scenario,
    },
    ChooseTable(String),
    AnswerMatch(bool),
    CancelSearch,
    /// Nowa gra jako host (`load = None`) albo wznowienie z zapisu.
    Host {
        load: Option<PathBuf>,
    },
    Join {
        ticket: String,
    },
    Propose(Action),
    CancelTrigger(icewing_core::rules::ability::AbilityRef),
    Manual(icewing_net::ManualCommand),
    ManualPlace(crate::manual::Placement),
    CancelManualPlace,
    /// Lokalna miarka ostatniego wykonanego ruchu. Bez intencji sieciowej.
    ShowTemplate(Option<ObjectId>),
    PauseClock(bool),
    CommitCondition(String),
    /// Rzuty po kolei (każdy kolor osobno: gracz ma najwyżej jeden rzut w toku).
    Roll(Vec<RollSpec>),
    /// Rzut, którego kości 3D lądują we wskazanej tacce (okno kości zdolności, krok 12b.7).
    RollTo(RollSpec, TrayId),
    CommitDial(ObjectId, Maneuver),
    Reveal(ObjectId),
    /// Postaw własny statek testowy z katalogu.
    PlaceTestShip(usize),
    AcceptSnapshot,
    DeclineSnapshot,
    SetOnline(bool),
    Leave,
    /// Wskazanie przeciwnikowi (ramka `Signal` poza logiem) i echo lokalne.
    Signal(Signal),
}

#[derive(Resource, Default)]
pub struct GameInbox(pub Vec<GameCmd>);

/// Wiersz dziennika.
#[derive(Debug, Clone)]
pub struct JournalLine {
    pub seq: Option<u64>,
    pub kind: LineKind,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub text: String,
    pub left: f32,
}

/// Styl ruchu pochodzi z wykonanej akcji, nie z kierunku przesunięcia
/// podstawki. Ślizg i beczka mogą mieć bardzo podobne punkty końcowe.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Flight {
    #[default]
    Cruise,
    Roll(Direction),
    Boost,
    Slam,
    Flip,
    Decloak,
}

impl Flight {
    pub fn from_move(action: &Action, maneuver: Option<Maneuver>, kind: MoveKind) -> Self {
        use icewing_core::{
            action::ShipAction,
            geometry::{ActionMove, ManeuverExtra},
        };
        match action {
            Action::PerformAction {
                action: ShipAction::Slam(_),
                ..
            } => Self::Slam,
            Action::ExecuteActionMove { action_move, .. }
            | Action::PerformAction {
                action: ShipAction::Reposition(action_move),
                ..
            } => match action_move {
                ActionMove::BarrelRoll { direction, .. }
                | ActionMove::ViperRoll { direction, .. }
                | ActionMove::ViperTurnRoll { direction, .. } => Self::Roll(*direction),
                ActionMove::Boost { .. } => Self::Boost,
                ActionMove::Adjust { .. } => Self::Cruise,
                _ => Self::Decloak,
            },
            _ if kind == MoveKind::Full
                && maneuver.is_some_and(|m| m.extra == ManeuverExtra::Koiogran) =>
            {
                Self::Flip
            }
            _ => Self::Cruise,
        }
    }
}

/// Animacja statku: próbki pozy od startu do końca ruchu.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AnimRequest {
    pub flight: Flight,
    pub contacts: Vec<Contact>,
    pub ship: ObjectId,
    pub samples: Vec<Pose>,
    pub seconds: f32,
    pub undo: bool,
}

/// Punkt kontaktu z potwierdzonego zdarzenia. Nigdy nie odtwarzamy
/// hipotetycznego miejsca w którym zakończyłby się pełny manewr.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Contact {
    pub at: f32,
    pub pose: Pose,
    pub other: Option<ObjectId>,
}

impl Contact {
    pub const SECONDS: f32 = 0.46;
}

impl AnimRequest {
    /// Profil prędkości służy też do wyznaczenia chwili przelotu przez skałę.
    pub fn distance(&self, t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        let bias = match self.flight {
            Flight::Boost | Flight::Slam => 0.62,
            Flight::Roll(_) => -0.14,
            Flight::Flip => 0.32,
            _ => 0.,
        };
        let u = t + bias * t * (1. - t);
        u * u * (3. - 2. * u)
    }

    pub(crate) fn moved(state: &GameState, action: &Action, event: &Event) -> Option<Self> {
        use icewing_core::geometry::obstacle::{self, ObstacleKind};
        let Event::Moved {
            ship,
            from,
            to,
            kind,
            movement,
            bumped,
            touched,
            maneuver,
            ..
        } = event
        else {
            return None;
        };
        // Zablokowana beczka ani dopalacz nie ujawniają zamierzonego miejsca.
        if from == to || *kind == MoveKind::Blocked {
            return None;
        }
        let m = maneuver.map(|r| r.maneuver);
        let samples = move_samples(state, *ship, *movement, *from, *to, *kind);
        if samples.len() < 2 {
            return None;
        }
        let mut req = Self {
            ship: *ship,
            flight: Flight::from_move(action, m, *kind),
            seconds: flight_seconds(&samples),
            samples,
            undo: false,
            contacts: vec![],
        };
        if matches!(kind, MoveKind::Partial { .. }) {
            for &id in bumped {
                if let Some(other) = state.ship(id) {
                    req.contacts.push(Contact {
                        at: req.seconds * 0.92,
                        pose: other.pose,
                        other: Some(id),
                    });
                }
            }
        }
        for &id in touched {
            let Some(token) = state.obstacles.token(id) else {
                continue;
            };
            let Some(pose) = token.pose else { continue };
            if !obstacle::lookup(&token.xws).is_some_and(|o| o.kind == ObstacleKind::Asteroid) {
                continue;
            }
            // Odprysk pojawia się przy skale, także gdy podstawką
            // kończymy daleko za nią. Szablon nad statkiem nie jest bumpem.
            let (index, _) = req.samples.iter().enumerate().min_by_key(|(_, p)| {
                let x = i64::from(p.x) - i64::from(pose.x);
                let y = i64::from(p.y) - i64::from(pose.y);
                x * x + y * y
            })?;
            let along = index as f32 / (req.samples.len() - 1) as f32;
            let (mut lo, mut hi) = (0., 1.);
            for _ in 0..12 {
                let t = (lo + hi) / 2.;
                if req.distance(t) < along {
                    lo = t;
                } else {
                    hi = t;
                }
            }
            req.contacts.push(Contact {
                at: req.seconds * (hi - 0.026).clamp(0.13, 0.88),
                pose,
                other: None,
            });
        }
        Some(req)
    }
}

/// Ship and remote IDs start at 1. This ID belongs only to the visual
/// effects queue and never enters combat or the game state.
pub(crate) const MISSION_OBJECTIVE: ObjectId = 0;

/// One view of the confirmed roll for the live game, its log and the replay.
/// Legacy Yavin saves use a dedicated outcome without a target field.
#[derive(Clone, Copy)]
pub(crate) struct MissionRoll<'a> {
    pub ship: ObjectId,
    pub target: Option<icewing_core::rules::mission::campaign::Target>,
    pub focus: bool,
    pub faces: &'a [icewing_core::state::DieFace],
}

impl<'a> MissionRoll<'a> {
    pub fn read(outcome: &'a icewing_core::state::RollOutcome) -> Option<Self> {
        use icewing_core::state::RollOutcome;
        match outcome {
            RollOutcome::ProtonShot { ship, focus, faces } => Some(Self {
                ship: *ship,
                focus: *focus,
                faces,
                target: None,
            }),
            RollOutcome::MissionStrike {
                ship,
                focus,
                faces,
                target,
            } => Some(Self {
                ship: *ship,
                focus: *focus,
                faces,
                target: Some(*target),
            }),
            _ => None,
        }
    }

    pub fn hits(self) -> u8 {
        icewing_core::rules::mission::yavin::hits(self.faces, self.focus)
    }

    pub fn success(self) -> bool {
        use icewing_core::rules::mission::{campaign::Target, yavin};
        self.hits() >= self.target.map_or(yavin::REQUIRED_HITS, Target::required)
    }

    pub fn shot(self) -> Option<Shot> {
        if self.target == Some(icewing_core::rules::mission::campaign::Target::Rescue) {
            return None;
        }
        let hit = self.success();
        Some(Shot {
            weapon: "protontorpedoes".into(),
            turret: false,
            attacker: self.ship,
            defender: MISSION_OBJECTIVE,
            hit,
            shield: Impact::None,
            hull: if hit { Impact::Crit } else { Impact::None },
        })
    }
}

/// Public objective markers for a single point in the battle. The replay
/// cannot infer these from its sanitized GameState, which has no roll history.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct CampaignView {
    pub carrier: Option<ObjectId>,
    pub port: bool,
    pub starboard: bool,
    pub bridge: bool,
    pub impact: Option<(i32, i32)>,
    pub won: bool,
}

impl CampaignView {
    pub(crate) fn project(st: &GameState) -> Self {
        use icewing_core::rules::mission::{
            self,
            campaign::{self, Target},
            yavin,
        };
        if !st.mission.scenario.is_strike() {
            return Self::default();
        }
        let impact = st
            .roll_results
            .values()
            .rev()
            .find_map(|r| MissionRoll::read(&r.outcome))
            .map(|r| r.target.map_or((0, yavin::PORT_Y), Target::center));
        Self {
            carrier: campaign::carrier(st),
            port: campaign::destroyed(st, Target::Port),
            starboard: campaign::destroyed(st, Target::Starboard),
            bridge: campaign::destroyed(st, Target::Bridge),
            impact,
            won: st.mission.finished()
                && mission::result(st).and_then(|r| r.winner()) == Some(PlayerId::Host),
        }
    }
}

/// Dopiero potwierdzone zakończenie ataku wyzwala lokalną salwę na stole.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Shot {
    pub weapon: String,
    pub turret: bool,
    pub attacker: ObjectId,
    pub defender: ObjectId,
    pub hit: bool,
    pub shield: Impact,
    pub hull: Impact,
}

/// Najsilniejszy potwierdzony skutek na danej warstwie. Ten sam opis
/// trafia do stołu, miksera i lokalnego obserwatora bez danych kart.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Impact {
    None,
    Hit,
    Crit,
}

impl Impact {
    pub fn present(self) -> bool {
        self != Self::None
    }

    fn record(&mut self, critical: bool) {
        *self = (*self).max(if critical { Self::Crit } else { Self::Hit });
    }
}

/// Broń główna może mieć osobne łuki stałe i obrotowe na jednym statku.
/// Zapamiętujemy wybór z deklaracji, zanim karta zużyje ostatni ładunek.
#[derive(Default)]
pub(crate) struct FiringMode {
    xws: String,
    turret: bool,
}

pub(crate) fn recorded_turret(arc: Option<&icewing_core::ability::ArcSel>) -> bool {
    use icewing_core::ability::ArcSel;
    matches!(arc, Some(ArcSel::Turret | ArcSel::DoubleTurret))
}

pub(crate) fn weapon_key(
    state: &GameState,
    ship: ObjectId,
    weapon: icewing_core::rules::Weapon,
    turret: bool,
) -> FiringMode {
    use icewing_core::rules::Weapon;
    let Some(ship) = state.squad_ship(ship) else {
        return FiringMode::default();
    };
    // Tormentor może użyć łuku obrotowego zamiast Bullseye. Dla efektu
    // obowiązuje rozstrzygnięty łuk ataku, także po wznowieniu i w OBS.
    let xws = match weapon {
        Weapon::Primary { .. } => String::new(),
        Weapon::Card { card } => ship
            .card
            .as_ref()
            .and_then(|c| c.upgrades.get(usize::from(card)))
            .map_or_else(String::new, |u| u.card.xws.clone()),
    };
    FiringMode { xws, turret }
}

/// Plasma Torpedoes potrafią zdjąć ostatnią osłonę przed wpisem
/// AttackFinished. Pamiętamy potwierdzoną stratę do końca tego ataku.
#[derive(Default)]
pub(crate) struct ShieldLoss(BTreeSet<ObjectId>);

impl ShieldLoss {
    pub(crate) fn observe(&mut self, events: &[Event]) {
        for event in events {
            match event {
                Event::Engaged { .. } | Event::Undone { applied: true, .. } => self.0.clear(),
                Event::CounterChanged {
                    ship,
                    counter: Counter::Shields,
                    from,
                    to,
                } if to < from => {
                    self.0.insert(*ship);
                }
                _ => {}
            }
        }
    }

    pub(crate) fn finish(&mut self, shot: &mut Shot) {
        let lost = self.0.contains(&shot.defender);
        self.0.clear();
        if lost && shot.hit && shot.weapon.starts_with("plasmatorpedoes") {
            shot.shield.record(false);
        }
    }
}

impl Shot {
    pub const PENETRATION: f32 = 0.06;

    pub(crate) fn resolved(
        attacker: ObjectId,
        defender: ObjectId,
        hit: bool,
        weapon: FiringMode,
        events: &[Event],
    ) -> Self {
        let mut shot = Self {
            attacker,
            defender,
            hit,
            weapon: weapon.xws,
            turret: weapon.turret,
            shield: Impact::None,
            hull: Impact::None,
        };
        for event in events {
            // Efekt karty może wyczerpać ostatnią osłonę przed obrażeniami.
            if let Event::CounterChanged {
                ship,
                counter: Counter::Shields,
                from,
                to,
            } = event
                && *ship == defender
                && to < from
            {
                shot.shield.record(false);
            }
            if let Event::DamageSuffered {
                ship,
                hits,
                crits,
                replaced,
                shields_lost,
                cards,
                ..
            } = event
                && *ship == defender
            {
                // DamageSuffered uwzględnia już neutralizację, efekty broni
                // i zapobieganie. Zwykłe trafienia schodzą przed krytykami.
                // Karta może się sama zakryć, zanim gracz zobaczy animację.
                let critical = u16::from(crits.saturating_sub(*replaced));
                let absorbed = shields_lost.saturating_sub(u16::from(*hits)).min(critical);
                if *shields_lost > 0 {
                    shot.shield.record(absorbed > 0);
                }
                if !cards.is_empty() {
                    shot.hull.record(critical > absorbed);
                }
            }
        }
        shot
    }
}

/// Lokalny efekt obejmuje wyłącznie żeton i właściciela ruchu.
/// Szczegóły cofania pozostają w silniku.
#[derive(Clone, Copy)]
pub enum DeviceFx {
    Place {
        ship: ObjectId,
        device: icewing_core::rules::devices::Device,
        launch: bool,
    },
    Detonate(icewing_core::rules::devices::Device),
    Relocate(ObjectId),
    Clear,
}

impl DeviceFx {
    fn from_event(event: &Event) -> Option<Self> {
        Some(match *event {
            Event::DevicePlaced {
                ship,
                device,
                launch,
            } => Self::Place {
                ship,
                device,
                launch,
            },
            Event::DeviceDetonated { device } => Self::Detonate(device),
            Event::RemoteRelocated { device, .. } => Self::Relocate(device),
            Event::Undone { applied: true, .. } => Self::Clear,
            _ => return None,
        })
    }
}

pub struct Search {
    pub kind: Kind,
    pub campaign: Option<Scenario>,
    pub view: View,
    worker: Matchmaker,
    data: Digest,
    host: Option<(Session, PathBuf)>,
    reply: Option<matchmaking::Invitation>,
}

/// Sesja i wszystko, co interfejs o niej wie.
#[derive(Resource, Default)]
pub struct Game {
    templates: templates::History,
    pub(crate) triggers: triggers::Triggers,
    pub(crate) setup_drafts: std::collections::BTreeMap<ObjectId, (icewing_core::GameId, Pose)>,
    pub(crate) manual_pick: Option<crate::ui2::console::manual::Pick>,
    pub(crate) manual_place: Option<crate::manual::Placement>,
    pub search: Option<Search>,
    pub matched: bool,
    pub session: Option<Session>,
    /// Read-only public data, exclusively in the isolated OBS process.
    pub observer: Option<std::sync::Arc<crate::observer::Packet>>,
    /// The scripted guest and local AI are independent modes.
    pub bot: Option<Session>,
    pub solo: Option<solo::Opponent>,
    /// Local tutorial table, with no public or private save files.
    pub practice: bool,
    pub want_bot: bool,
    /// Gracz sam wyłączył sieć przyciskiem.
    pub user_offline: bool,
    pub save_path: Option<PathBuf>,
    pub ticket: Option<String>,
    /// Ostatni zsynchronizowany przeciwnik. Samo Hello nie potwierdza jeszcze
    /// zgodności danych ani tego, czy lokalny zapis należy do bieżącej gry.
    pub peer_name: Option<String>,
    pub names: text::PlayerNames,
    /// Ostatni stan sieci w słowach (łączenie, ponawianie).
    pub net_note: Option<String>,
    pub journal: Vec<JournalLine>,
    /// Nowe wiadomości od drugiego gracza od ostatniego wyświetlenia czatu.
    pub unread_chat: usize,
    pub toasts: Vec<Toast>,
    /// Błąd startu albo błąd krytyczny sieci (ekran startowy i panel).
    pub error: Option<String>,
    /// Gość: `seq` migawki hosta czekającej na decyzję.
    pub offer: Option<u64>,
    /// Rzuty do wysłania po kolei i tacka kości 3D każdego z nich.
    pub dice_queue: VecDeque<(RollSpec, TrayId)>,
    /// Tacka rzutu wysłanego, a jeszcze nie przyjętego (`RollCommitted` własnego rzutu).
    pub rolling_to: Option<TrayId>,
    /// Tacka kości 3D własnych rzutów (rzut -> tacka); rzuty spoza mapy (przeciwnika, kroki
    /// skryptu) lądują w tacce swojego koloru. Wpis znika, gdy kości trafią do tacki.
    pub roll_routes: BTreeMap<RollId, TrayId>,
    /// Zdarzenia rzutów kości (rzut, przerzut, zmiana ścianki) dla kości 3D (`dice3d.rs`).
    pub dice_events: Vec<Event>,
    pub dice_stats: dice_stats::DiceStats,
    pub anims: Vec<AnimRequest>,
    pub shots: Vec<Shot>,
    /// Tylko faktyczne zdjęcie zniszczonego statku, także po ogniu jednoczesnym.
    pub destroyed: Vec<ObjectId>,
    /// Ostatni publiczny stan kart utraconych statków, tylko dla podglądu graczy.
    pub(crate) lost: lost::LostShips,
    pub device_fx: Vec<DeviceFx>,
    pub sounds: Vec<crate::sound::Cue>,
    declared: Option<(ObjectId, ObjectId, FiringMode)>,
    shield_loss: ShieldLoss,
    /// Statki, których `SetPose` odrzucono (interfejs puszcza ich pozę z przeciągania).
    pub rejected_poses: Vec<ObjectId>,
    /// Gość: wersja danych hosta do zdobycia (po `DataNeeded`, obsługa w `data_update.rs`).
    pub data_needed: Option<DataVersion>,
    /// Gość właśnie przełączył dane (`set_data`): najbliższe rozłączenie jest zamierzone.
    pub data_switch: bool,
    /// Ostatnie odrzucenia własnych akcji (gracz i bot) przez zasady przebiegu rundy, tekstem;
    /// skrypt kończy się na nich błędem zamiast czekać do limitu czasu.
    pub rule_rejects: Vec<String>,
    counters_sent: BTreeSet<ObjectId>,
    bot_counters_sent: BTreeSet<ObjectId>,
}

impl Game {
    pub(crate) fn choosing_support(&self) -> bool {
        !self.joining()
            && self.offer.is_none()
            && self.error.is_none()
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.is_live() && self.triggers.awaiting(s))
    }

    pub fn joining(&self) -> bool {
        !self.user_offline
            && self.peer_name.is_none()
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.me() == PlayerId::Guest)
    }

    pub fn state(&self) -> Option<&GameState> {
        // Nie pobieraj modeli statków z poprzedniej partii z tym samym hostem.
        if self.joining() {
            return None;
        }
        self.observer.as_ref().map(|p| &p.frame.state).or_else(|| {
            self.session
                .as_ref()
                .map(|s| s.manual().map_or_else(|| s.state(), |d| &d.preview))
        })
    }

    pub(crate) fn campaign_view(&self, st: &GameState) -> CampaignView {
        self.observer
            .as_ref()
            .map_or_else(|| CampaignView::project(st), |p| p.frame.campaign)
    }

    /// Sesja już wyliczyła i sprawdziła skrót ostatniego zatwierdzonego wpisu.
    pub fn hash(&self) -> Option<Digest> {
        self.session.as_ref().map(Session::confirmed_hash)
    }

    fn line(&mut self, seq: Option<u64>, kind: LineKind, text: impl Into<String>) {
        push_line(&mut self.journal, seq, kind, text);
    }

    /// Dziennik od nowa z zapisu (po wczytaniu i po migawce).
    fn rebuild_journal(&mut self, save: &SaveFile) {
        self.dice_stats = dice_stats::DiceStats::from_snapshot(&save.snapshot);
        self.journal.retain(|l| l.kind == LineKind::Local);
        self.lost.restore_snapshot(&save.snapshot);
        let mut state = save.snapshot.clone();
        if state.seq > 0 {
            self.line(
                None,
                LineKind::Local,
                format!("(history before entry {} not shown)", state.seq + 1),
            );
        }
        for entry in &save.log_since_snapshot {
            match replay_saved_entry(state, entry, save.legacy_setup_until) {
                Ok((next, events)) => {
                    self.lost.observe(&next, &events);
                    self.journal_entry(&next, entry, &events);
                    state = next;
                }
                Err(e) => {
                    self.line(Some(entry.seq), LineKind::Alert, e.to_string());
                    break;
                }
            }
        }
    }

    fn journal_entry(&mut self, state: &GameState, entry: &LogEntry, events: &[Event]) {
        self.dice_stats.observe(events);
        for (kind, t) in text::describe(&self.names, state, entry.actor, &entry.action, events) {
            self.line(Some(entry.seq), kind, t);
        }
    }

    fn reset(&mut self) {
        // Upuszczenie sesji zamyka połączenie i wątek sieci.
        *self = Game {
            want_bot: self.want_bot,
            ..Game::default()
        };
    }

    /// Sesja może zacząć kolejny własny rzut.
    pub fn can_roll(s: &Session) -> bool {
        s.pending_proposals() == 0 && !s.state().rolls.values().any(|r| r.owner == s.me())
    }
}

fn push_line(
    journal: &mut Vec<JournalLine>,
    seq: Option<u64>,
    kind: LineKind,
    text: impl Into<String>,
) {
    journal.push(JournalLine {
        seq,
        kind,
        text: text.into(),
    });
    if journal.len() > MAX_JOURNAL {
        let over = journal.len() - MAX_JOURNAL;
        journal.drain(..over);
    }
}

pub struct GamePlugin;

/// Systemy sesji (przed systemami stołu).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct GameSet;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        // Zachowaj też --host, --load i --join w kolejce do końca sprawdzania
        // aktualizacji. Przy restarcie polecenie wykona wyłącznie nowa wersja.
        #[cfg(feature = "self-update")]
        let handle_inbox = handle_inbox.run_if(crate::app_update::session_ready);
        app.init_resource::<Game>()
            .init_resource::<GameInbox>()
            .add_systems(
                Update,
                (
                    handle_inbox,
                    poll_sessions,
                    advance_campaign,
                    triggers::drive,
                    solo::think,
                    tick_toasts,
                    face_own_edge,
                )
                    .chain()
                    .in_set(GameSet),
            )
            .add_systems(
                Last,
                (
                    crate::ui2::selection::arm_auto_next,
                    self::handle_inbox,
                    start_guest_roll,
                )
                    .chain()
                    .run_if(guest_input_ready),
            )
            .add_systems(Last, print_hash_on_exit);
    }
}

// Egui kończy zbierać kliknięcia po Update. Wyślij je w tej samej klatce,
// żeby transport mógł już czekać na potwierdzenie podczas następnego
// renderowania. Tylko sekwencer zmienia stan, wciąż odbieramy go w Update.
// Rozruch, zmiany połączenia i skrypty zachowują kolejność w GameSet.
fn guest_input_ready(
    inbox: Res<GameInbox>,
    game: Res<Game>,
    runner: Option<Res<crate::script::ScriptRunner>>,
) -> bool {
    runner.is_none()
        && !inbox.0.is_empty()
        && game
            .session
            .as_ref()
            .is_some_and(|s| s.me() == PlayerId::Guest && s.is_live())
        && inbox.0.iter().all(|cmd| {
            matches!(
                cmd,
                GameCmd::Propose(_)
                    | GameCmd::PauseClock(_)
                    | GameCmd::CommitCondition(_)
                    | GameCmd::Roll(_)
                    | GameCmd::RollTo(..)
                    | GameCmd::CommitDial(..)
                    | GameCmd::Reveal(_)
                    | GameCmd::Signal(_)
            )
        })
}

fn start_guest_roll(mut game: ResMut<Game>) {
    let g = &mut *game;
    if let Some(session) = &mut g.session {
        start_queued_roll(session, &mut g.dice_queue, &mut g.rolling_to);
    }
}

fn start_queued_roll(
    session: &mut Session,
    queue: &mut VecDeque<(RollSpec, TrayId)>,
    rolling_to: &mut Option<TrayId>,
) {
    if !queue.is_empty()
        && session.manual().is_none()
        && !session.manual_pending()
        && Game::can_roll(session)
        && let Some((spec, tray)) = queue.pop_front()
    {
        *rolling_to = (!matches!(spec, RollSpec::Mission)).then_some(tray);
        session.roll(spec);
    }
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn read_save(path: &Path, backup_host: bool) -> Result<SaveFile, String> {
    let bytes = crate::profile::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let save = SaveFile::from_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if backup_host && let Ok((format @ (25 | 26), _)) = postcard::take_from_bytes::<u16>(&bytes) {
        let backup = path
            .with_file_name(format!("backup-v{format}"))
            .join(path.file_name().unwrap());
        copy_save_set(path, &backup).map_err(|e| format!("{}: {e}", backup.display()))?;
    }
    Ok(save)
}

fn base_config(settings: &NetSettings, role: Role, data: DataVersion) -> SessionConfig {
    let mut cfg = SessionConfig::new(role, settings.name.clone());
    cfg.relay = settings.relay.clone();
    cfg.bind = settings.bind;
    cfg.data_hash = data.data_hash;
    cfg.base_hash = data.base_hash;
    cfg.yasb_sha = data.yasb_sha;
    cfg
}

pub(super) fn campaign_key(battle: Scenario) -> &'static str {
    match battle {
        Scenario::Blitzwing => "blitzwing",
        Scenario::Yavin => "yavin",
        Scenario::Coruscant => "coruscant",
        Scenario::Endor => "endor",
        Scenario::Trilogy(mission) => mission.slug(),
        _ => unreachable!("only campaign missions have a save key"),
    }
}

fn campaign_from_key(key: &str) -> Option<Scenario> {
    use icewing_core::rules::mission::trilogy;
    [Scenario::Yavin, Scenario::Coruscant, Scenario::Endor]
        .into_iter()
        .chain(trilogy::ALL.map(Scenario::Trilogy))
        .find(|&scenario| campaign_key(scenario) == key)
}

/// The mission is needed before the first connection, including when a host
/// resumes between squad exchange and SetScenario. Solo saves have a different prefix.
pub(crate) fn online_battle(path: &Path) -> Option<Scenario> {
    let (name, _) = path
        .file_stem()?
        .to_str()?
        .strip_prefix("host-online-")?
        .split_once('-')?;
    if name == "blitzwing" {
        Some(Scenario::Blitzwing)
    } else {
        campaign_from_key(name)
    }
}

pub(crate) fn deploying_campaign(s: &Session) -> bool {
    s.campaign().is_some() && s.state().phase == icewing_core::state::Phase::Setup
}

fn advance_campaign(mut game: ResMut<Game>, pack: Res<Pack>) {
    if game.error.is_some() || game.solo.is_some() || game.practice || game.choosing_support() {
        return;
    }
    let Some(s) = game
        .session
        .as_mut()
        .filter(|s| deploying_campaign(s) && s.is_live())
    else {
        return;
    };
    let result = pack
        .data()
        .ok_or_else(|| "Campaign requires card data.".to_owned())
        .and_then(|data| solo::campaign::advance_online(s, data));
    if let Err(error) = result {
        game.error = Some(format!("Campaign setup failed. {error}"));
    }
}

/// Host: nowa partia (zapis `host-<game_id>`) albo wznowienie z pliku, na wersji danych `data`.
pub fn start_host(
    settings: &NetSettings,
    load: Option<&Path>,
    pack: &Pack,
    scripted: bool,
    reserved_guest: Option<icewing_net::EndpointId>,
    campaign: Option<Scenario>,
) -> Result<(Session, PathBuf), String> {
    let campaign = campaign.or_else(|| load.and_then(online_battle));
    if let Some(battle) = campaign
        && (pack.data().is_none() || !battle.is_preset())
    {
        return Err("Select a campaign battle with the card pack installed.".into());
    }
    let (mut cfg, path) = host_config(settings, load, pack, None, campaign)?;
    cfg.campaign = campaign;
    cfg.reserved_guest = reserved_guest;
    cfg.scripted = scripted;
    cfg.secret_key = Some(settings.profile.key(KeyRole::Host)?);
    let s = Session::start(cfg).map_err(|e| e.to_string())?;
    Ok((s, path))
}

fn host_config(
    settings: &NetSettings,
    load: Option<&Path>,
    pack: &Pack,
    solo: Option<&solo::Config>,
    online: Option<Scenario>,
) -> Result<(SessionConfig, PathBuf), String> {
    let (save, path) = match load {
        Some(p) => (read_save(p, true)?, p.to_path_buf()),
        None => {
            // `game_id` losujemy tutaj, żeby znać nazwę pliku zapisu przed startem sesji.
            let id = GameId(icewing_net::random_bytes());
            (
                SaveFile::new(GameState::new(id), Vec::new()),
                match (solo, online) {
                    (Some(config), _) => config.save_path(&settings.profile, id),
                    (None, Some(battle)) => {
                        let name = format!(
                            "host-online-{}-{}.icesave",
                            campaign_key(battle),
                            hex(&id.0[..8])
                        );
                        settings.profile.saves_dir().join(name)
                    }
                    (None, None) => settings.profile.host_save(id),
                },
            )
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut cfg = base_config(settings, Role::Host, pack.data_version());
    cfg.squad_verifier = pack.squad_verifier();
    cfg.load = Some(save);
    cfg.secrets_path = Some(secrets_path(&path));
    cfg.save_path = Some(path.clone());
    Ok((cfg, path))
}

enum GuestMode {
    /// An ordinary private code can lead to any table.
    Invite,
    /// The player chose a specific battle, or explicitly searched for a standard game.
    Selected(Option<Scenario>),
}

/// Gość: zapis zależy od hosta z ticketu, więc ponowne dołączenie po restarcie wczytuje
/// własny stan i dostaje od hosta tylko brakujące wpisy.
fn start_guest(
    settings: &NetSettings,
    ticket: &str,
    pack: &Pack,
    scripted: bool,
    mode: GuestMode,
) -> Result<(Session, PathBuf), String> {
    let ticket: Ticket = ticket.trim().parse().map_err(|e| format!("{e}"))?;
    let host_id = ticket.addr.id.to_string();
    let path = settings.profile.guest_save(&host_id);
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    // Preserve a damaged or unreadable save instead of silently replacing it.
    let load = if crate::profile::exists(&path).map_err(|e| format!("{}: {e}", path.display()))? {
        Some(read_save(&path, false)?)
    } else if let Some(old) = settings.profile.previous_guest_save(&host_id)? {
        let save = read_save(&old, false)?;
        copy_save_set(&old, &path).map_err(|e| format!("{}: {e}", path.display()))?;
        Some(save)
    } else {
        None
    };
    // An obsolete guest log must not prevent a new handshake. Keep the
    // original save and its private choices together before resyncing.
    let load = if !scripted
        && load
            .as_ref()
            .is_some_and(|save| save.checked_live_restore().is_err())
    {
        let backup = path
            .with_file_name(format!(
                "incompatible-{}",
                hex(&icewing_net::random_bytes::<16>())
            ))
            .join(path.file_name().unwrap());
        copy_save_set(&path, &backup).map_err(|e| format!("{}: {e}", backup.display()))?;
        warn!(
            "Previous guest log preserved at {}. Requesting host state.",
            backup.display()
        );
        None
    } else {
        load
    };
    let mut cfg = base_config(settings, Role::Join(ticket), pack.data_version());
    if let GuestMode::Selected(campaign) = mode {
        cfg.campaign = campaign;
        cfg.accept_host_campaign = false;
    }
    cfg.squad_verifier = pack.squad_verifier();
    cfg.scripted = scripted;
    cfg.secret_key = Some(settings.profile.key(KeyRole::Guest)?);
    cfg.load = load;
    cfg.secrets_path = Some(secrets_path(&path));
    cfg.save_path = Some(path.clone());
    let s = Session::start(cfg).map_err(|e| e.to_string())?;
    Ok((s, path))
}

fn start_bot(ticket: &Ticket, data: DataVersion) -> Result<Session, String> {
    let mut cfg = SessionConfig::new(Role::Join(ticket.clone()), "bot");
    cfg.relay = RelayChoice::Disabled;
    cfg.bind = Some(SocketAddr::from(([127, 0, 0, 1], 0)));
    // Gość w tym samym procesie gra na wersji danych hosta.
    cfg.data_hash = data.data_hash;
    cfg.base_hash = data.base_hash;
    cfg.yasb_sha = data.yasb_sha;
    cfg.auto_accept_snapshot = true;
    Session::start(cfg).map_err(|e| e.to_string())
}

/// Poza startowa n-tego statku gracza (host przy dolnej krawędzi, gość naprzeciw).
pub fn spawn_pose(owner: PlayerId, nth: usize) -> Pose {
    let x = i32::try_from(nth % 5).unwrap_or(0) * 90_000 - 180_000;
    let x = if nth == 0 { 0 } else { x };
    match owner {
        PlayerId::Host => Pose::new(x, -380_000, 0),
        PlayerId::Guest => Pose::new(-x, 380_000, 180_000),
    }
}

/// Własny statek testowy z katalogu przy własnej krawędzi (liczniki dokłada `poll_sessions`).
pub fn place_test_ship(s: &mut Session, i: usize) {
    let me = s.me();
    let nth = s.state().ships.values().filter(|x| x.owner == me).count();
    if let Some(t) = testships::CATALOG.get(i) {
        s.propose(Action::SpawnTestShip {
            owner: me,
            size: t.size,
            pose: spawn_pose(me, nth),
            name: t.name.into(),
        });
    }
}

impl Search {
    fn new(
        kind: Kind,
        opponents: Opponents,
        campaign: Option<Scenario>,
        settings: &NetSettings,
        pack: &Pack,
    ) -> Result<Self, String> {
        if !matches!(settings.relay, RelayChoice::Default)
            || settings.bind.is_some()
            || pack.data().is_none()
        {
            return Err("Matchmaking requires card data and the default online connection.".into());
        }
        let data = pack.data_version().data_hash;
        let key = settings.profile.key(KeyRole::Guest)?;
        let preferences = Preferences {
            is_phone: crate::mobile::is_phone(),
            opponents,
            campaign,
        };
        Ok(Self {
            kind,
            campaign,
            view: View::default(),
            worker: Matchmaker::start(
                kind,
                preferences,
                settings.name.clone(),
                pack.data_version().base_hash,
                cfg!(target_arch = "wasm32").then_some(data),
                &key,
            )?,
            data,
            host: None,
            reply: None,
        })
    }

    fn poll(
        &mut self,
        settings: &NetSettings,
        pack: &mut Pack,
        card: &mut CardData,
    ) -> Result<Option<(Session, PathBuf)>, String> {
        if self.data != pack.data_version().data_hash {
            return Err("The card data changed. Start a new search.".into());
        }
        match self.worker.poll(&mut self.view) {
            Some(matchmaking::Event::Prepare {
                guest,
                browser_data,
                reply,
            }) => {
                if let Some(hash) = browser_data
                    && hash != self.data
                {
                    card.match_browser(pack, hash)?;
                    self.data = hash;
                }
                self.host = Some(start_host(
                    settings,
                    None,
                    pack,
                    false,
                    Some(guest),
                    self.campaign,
                )?);
                self.reply = Some(reply);
            }
            Some(matchmaking::Event::Hosted) => {
                return self
                    .host
                    .take()
                    .map(Some)
                    .ok_or_else(|| "No game to host.".into());
            }
            Some(matchmaking::Event::Join(ticket)) => {
                return start_guest(
                    settings,
                    &ticket.to_string(),
                    pack,
                    false,
                    GuestMode::Selected(self.campaign),
                )
                .map(Some);
            }
            Some(matchmaking::Event::Failed(error)) => return Err(error),
            None => {}
        }
        // After sending the ticket leave any early Hello/sync events in the
        // session queue for poll_sessions, exactly as with a private host.
        if self.reply.is_some()
            && let Some((session, _)) = &mut self.host
        {
            for event in session.poll() {
                match event {
                    SessionEvent::Listening { ticket } => {
                        if ticket.addr.relay_urls().next().is_none() {
                            return Err("Could not reach a game relay.".into());
                        }
                        if let Some(reply) = self.reply.take() {
                            reply.send(ticket).map_err(|_| "The other player left.")?;
                        }
                    }
                    SessionEvent::Fatal(msg) => return Err(msg),
                    _ => {}
                }
            }
        }
        Ok(None)
    }
}

pub fn handle_inbox(
    (mut app_settings, settings): (ResMut<crate::data_update::AppSettings>, Res<NetSettings>),
    mut inbox: ResMut<GameInbox>,
    mut game: ResMut<Game>,
    mut card: ResMut<CardData>,
    mut pack: ResMut<Pack>,
    mut pointers: ResMut<Pointers>,
    runner: Option<Res<crate::script::ScriptRunner>>,
) {
    let scripted = runner.as_ref().map_or_else(
        || pack.data().is_none(),
        |r| !(r.live_rules || r.done && r.restore_rules),
    );
    if runner.is_some() && !game.practice {
        if let Some(session) = game.session.as_mut() {
            session.set_scripted(scripted);
        }
        if let Some(bot) = game.bot.as_mut() {
            bot.set_scripted(scripted);
        }
    }
    for cmd in std::mem::take(&mut inbox.0) {
        match cmd {
            GameCmd::Search(kind, opponents, campaign) => {
                if game.session.is_none() && game.search.is_none() {
                    card.end_session(&mut pack);
                    match Search::new(kind, opponents, campaign, &settings, &pack) {
                        Ok(search) => game.search = Some(search),
                        Err(error) => game.error = Some(error),
                    }
                }
            }
            GameCmd::ChooseTable(id) => {
                if let Some(search) = &game.search {
                    search.worker.choose(&id);
                }
            }
            GameCmd::AnswerMatch(yes) => {
                if let Some(search) = &game.search {
                    search.worker.answer(&search.view, yes);
                }
            }
            GameCmd::CancelSearch => {
                if game.search.take().is_some() {
                    card.end_session(&mut pack);
                }
            }
            GameCmd::Practice(lesson) => {
                if game.session.is_none() && game.search.is_none() && game.observer.is_none() {
                    game.reset();
                    card.end_session(&mut pack);
                    if let Err(error) = practice::start(&mut game, &settings, &pack, lesson) {
                        game.error = Some(error);
                    }
                }
            }
            GameCmd::Solo(_) | GameCmd::Host { .. } | GameCmd::CampaignHost(_) => {
                let (load, solo, campaign) = match cmd {
                    GameCmd::Solo(config) => (None, Some(config), None),
                    GameCmd::CampaignHost(scenario) => (None, None, Some(scenario)),
                    GameCmd::Host { load } => {
                        let config = load.as_deref().and_then(solo::Config::from_path);
                        if config.is_none()
                            && load
                                .as_deref()
                                .and_then(Path::file_name)
                                .and_then(|f| f.to_str())
                                .is_some_and(|s| s.starts_with("host-ai-"))
                        {
                            game.error = Some("Unrecognized solo save. Check the original filename and game version.".into());
                            continue;
                        }
                        (load, config, None)
                    }
                    _ => unreachable!(),
                };
                game.reset();
                card.end_session(&mut pack);
                // Wersja danych z zapisu (jeśli jest w magazynie) na czas tej sesji.
                let note = card.begin_host(&mut pack, load.as_deref());
                let role = solo
                    .as_ref()
                    .map_or_else(|| "Hosting".to_string(), solo::Config::name);
                let start = match solo {
                    Some(config) => {
                        solo::start(&mut game, &settings, load.as_deref(), &pack, config)
                    }
                    None => start_host(&settings, load.as_deref(), &pack, scripted, None, campaign),
                };
                match start {
                    Ok((s, path)) => {
                        let save = s.save_file();
                        game.names.set(s.me(), &settings.name);
                        game.session = Some(s);
                        game.save_path = Some(path.clone());
                        game.line(
                            None,
                            LineKind::Local,
                            format!("{role} · Autosave: {}", file_name(&path)),
                        );
                        game.rebuild_journal(&save);
                        if let Some((kind, text)) = note {
                            if kind == LineKind::Alert {
                                game.toasts.push(Toast {
                                    text: text.clone(),
                                    left: TOAST_SECONDS * 2.0,
                                });
                            }
                            game.line(None, kind, text);
                        }
                    }
                    Err(e) => {
                        game.error = Some(e);
                        card.end_session(&mut pack);
                    }
                }
            }
            GameCmd::Join { .. } | GameCmd::CampaignJoin { .. } => {
                let (ticket, mode) = match cmd {
                    GameCmd::Join { ticket } => (ticket, GuestMode::Invite),
                    GameCmd::CampaignJoin { ticket, scenario } => {
                        (ticket, GuestMode::Selected(Some(scenario)))
                    }
                    _ => unreachable!(),
                };
                game.reset();
                card.end_session(&mut pack);
                match start_guest(&settings, &ticket, &pack, scripted, mode) {
                    Ok((s, path)) => {
                        // Dziennik odbudujemy raz, po uzgodnieniu partii i nazw graczy.
                        game.names.set(s.me(), &settings.name);
                        game.session = Some(s);
                        game.save_path = Some(path.clone());
                        game.line(
                            None,
                            LineKind::Local,
                            format!("Joining. Autosave: {}", file_name(&path)),
                        );
                    }
                    Err(e) => game.error = Some(e),
                }
            }
            GameCmd::Leave => {
                game.reset();
                card.end_session(&mut pack);
            }
            other => {
                let game = &mut *game;
                let Some(s) = game.session.as_mut() else {
                    continue;
                };
                // No manual setup or queued dice can race the preset formation.
                // Keep chat, reconnect and explicit history decisions available.
                if (deploying_campaign(s) || game.triggers.awaiting(s))
                    && !matches!(
                        &other,
                        GameCmd::Propose(Action::Chat { .. })
                            | GameCmd::SetOnline(_)
                            | GameCmd::AcceptSnapshot
                            | GameCmd::DeclineSnapshot
                            | GameCmd::Signal(_)
                    )
                {
                    continue;
                }
                match other {
                    GameCmd::Manual(cmd) => {
                        if let Err(text) = s.manual_command(cmd) {
                            game.toasts.push(Toast {
                                text,
                                left: TOAST_SECONDS,
                            });
                        }
                    }
                    GameCmd::ManualPlace(object) => crate::manual::begin_placement(game, object),
                    GameCmd::CancelManualPlace => game.manual_place = None,
                    GameCmd::ShowTemplate(ship) => game.show_template(ship),
                    GameCmd::CancelTrigger(src) => game.triggers.cancel(src),
                    // Pending clicks from regular menus must not enter the game or dice queue.
                    GameCmd::Propose(Action::Chat { text }) => s.propose(Action::Chat { text }),
                    GameCmd::Propose(_)
                    | GameCmd::CommitCondition(_)
                    | GameCmd::Roll(_)
                    | GameCmd::RollTo(..)
                    | GameCmd::CommitDial(..)
                    | GameCmd::Reveal(_)
                    | GameCmd::PlaceTestShip(_)
                        if s.manual().is_some() || s.manual_pending() => {}
                    GameCmd::SoloNext { game_id, seq } => {
                        if let Some(ai) = &mut game.solo
                            && !game.practice
                            && !s.clock_paused()
                            && game_id == s.state().game_id
                            && seq == s.state().seq
                        {
                            ai.allow_once(seq);
                        }
                    }
                    GameCmd::Propose(Action::Undo) if game.practice && practice::at_start(s) => {
                        game.toasts.push(Toast {
                            text: "The tutorial starts at Planning. There is nothing to undo."
                                .into(),
                            left: TOAST_SECONDS,
                        });
                    }
                    GameCmd::Propose(Action::Undo) if !game.practice && game.solo.is_some() => {
                        app_settings.bot_pace.manual = true;
                        if let Some(ai) = &mut game.solo {
                            ai.interrupted();
                        }
                        if let Some(bot) = &mut game.bot
                            && crate::hud::undo_session(s, Some(bot)).me() == PlayerId::Guest
                        {
                            bot.propose(Action::Undo);
                        } else {
                            s.propose(Action::Undo);
                        }
                    }
                    GameCmd::Propose(a) => {
                        use icewing_core::rules;
                        if let Action::SetPose { object, pose } = a
                            && s.state().phase == icewing_core::state::Phase::Setup
                            && !rules::deployment::placed(s.state(), object)
                            && s.state().ship(object).is_some_and(|ship| {
                                ship.owner == s.me()
                                    && (rules::deployment::active(s.state())
                                        || rules::has_turret(ship))
                            })
                            && (!s.is_live_game()
                                || rules::validate_live(s.state(), s.me(), &a).is_ok())
                            && rules::check(s.state(), s.me(), &a).is_ok()
                        {
                            game.setup_drafts.insert(object, (s.state().game_id, pose));
                        } else if let Some(text) = game.triggers.defer(s, &a) {
                            game.toasts.push(Toast {
                                text,
                                left: TOAST_SECONDS,
                            });
                        } else {
                            s.propose(a);
                        }
                    }
                    GameCmd::PauseClock(paused) => s.pause_clock(paused),
                    GameCmd::CommitCondition(key) => {
                        if !s.commit_condition(&key) {
                            game.toasts.push(Toast {
                                text: crate::text::CARD_SECRET_FAILED.into(),
                                left: TOAST_SECONDS,
                            });
                        }
                    }
                    GameCmd::Roll(specs) => game.dice_queue.extend(specs.into_iter().map(|s| {
                        let tray = TrayId::for_spec(&s);
                        (s, tray)
                    })),
                    GameCmd::RollTo(spec, tray) => game.dice_queue.push_back((spec, tray)),
                    GameCmd::CommitDial(ship, m) => s.commit_dial(ship, m),
                    GameCmd::Reveal(ship) => {
                        s.reveal_dial(ship);
                    }
                    GameCmd::PlaceTestShip(i) => place_test_ship(s, i),
                    GameCmd::AcceptSnapshot => {
                        s.accept_snapshot();
                        game.offer = None;
                        // Po akceptacji przyjdzie LogTail lub UpToDate, również
                        // gdy w trakcie tej sesji host zmienił partię.
                        game.peer_name = None;
                    }
                    GameCmd::DeclineSnapshot => {
                        s.decline_snapshot();
                        let local = game.peer_name.is_none().then(|| s.save_file());
                        game.offer = None;
                        game.user_offline = true;
                        if let Some(save) = local {
                            game.rebuild_journal(&save);
                        }
                    }
                    GameCmd::SetOnline(on) => {
                        s.set_online(on);
                        game.user_offline = !on;
                    }
                    GameCmd::Signal(signal) => {
                        s.signal(signal);
                        if matches!(signal, icewing_core::signal::Signal::Spot { .. }) {
                            game.sounds.push(crate::sound::table_ping());
                        }
                        pointers.add(s.state(), s.me(), signal);
                    }
                    GameCmd::Host { .. }
                    | GameCmd::Practice(_)
                    | GameCmd::Solo(_)
                    | GameCmd::Join { .. }
                    | GameCmd::CampaignJoin { .. }
                    | GameCmd::CampaignHost(_)
                    | GameCmd::Leave
                    | GameCmd::Search(..)
                    | GameCmd::ChooseTable(_)
                    | GameCmd::AnswerMatch(_)
                    | GameCmd::CancelSearch => {}
                }
            }
        }
    }
    if let Some(search) = game.search.as_mut() {
        match search.poll(&settings, &mut pack, &mut card) {
            Ok(None) => {}
            Ok(Some((session, path))) => {
                game.reset();
                game.matched = true;
                if session.me() == PlayerId::Host {
                    card.begin_host(&mut pack, None);
                    game.ticket = session.ticket().map(ToString::to_string);
                }
                game.names.set(session.me(), &settings.name);
                game.line(
                    None,
                    LineKind::Local,
                    format!("Match found. Autosave: {}", file_name(&path)),
                );
                game.save_path = Some(path);
                game.session = Some(session);
            }
            Err(error) => {
                game.search = None;
                card.end_session(&mut pack);
                game.error = Some(error);
            }
        }
    }
}

/// Animacja i miarka korzystają z tego samego ruchu z `Event::Moved`,
/// również przy manewrze zastępczym lub przemieszczeniu z karty.
fn move_samples(
    state: &GameState,
    ship: ObjectId,
    mv: Move,
    from: Pose,
    to: Pose,
    kind: MoveKind,
) -> Vec<Pose> {
    let Some(size) = state.ship(ship).map(|s| s.size) else {
        return vec![from, to];
    };
    let end = match kind {
        MoveKind::Full => PART_MAX,
        MoveKind::Partial { part } => part,
        MoveKind::Blocked => return Vec::new(),
    };
    let mut out: Vec<Pose> = (0..=MOVE_SAMPLES)
        .filter_map(|k| {
            let part = u16::try_from(u32::from(end) * u32::from(k) / u32::from(MOVE_SAMPLES))
                .unwrap_or(end);
            pose_along(from, mv, size, part).ok()
        })
        .collect();
    // pose_along zwraca pozę bez modyfikatorów końcowych. W ostatnim
    // odcinku płynnie dołączamy obrót K/Segnora oraz ustawienie Talona.
    // Dotyczy tylko animacji już rozliczonego ruchu.
    let left = matches!(
        mv,
        Move::Maneuver(Maneuver {
            direction: Some(Direction::Left),
            ..
        })
    );
    finish_path(&mut out, from, to, left);
    out
}

fn finish_path(path: &mut Vec<Pose>, from: Pose, to: Pose, left: bool) {
    if path.len() < 2 {
        *path = vec![from, to];
        return;
    }
    let last = path.len() - 1;
    let end = path[last];
    let mut turn = (to.heading - end.heading).rem_euclid(FULL_TURN);
    if turn > FULL_TURN / 2 || (turn == FULL_TURN / 2 && left) {
        turn -= FULL_TURN;
    }
    let stationary = end.x == from.x && end.y == from.y;
    let start = if stationary { 0. } else { 0.42 };
    for (i, p) in path.iter_mut().enumerate() {
        let t = ((i as f32 / last as f32 - start) / (1. - start)).clamp(0., 1.);
        let k = t * t * (3. - 2. * t);
        let correction = |v: i32| (v as f32 * k).round() as i32;
        *p = Pose::new(
            p.x + correction(to.x - end.x),
            p.y + correction(to.y - end.y),
            p.heading + correction(turn),
        );
    }
    path[0] = from;
    path[last] = to;
}

/// Czas rośnie z długością drogi i obrotem. Krótka korekta nie trwa
/// tak długo jak pełny nawrót, również po częściowym manewrze.
pub(crate) fn flight_seconds(path: &[Pose]) -> f32 {
    let mut distance = 0.;
    let mut angle = 0.;
    for pair in path.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        distance += ((b.x - a.x) as f32).hypot((b.y - a.y) as f32) / 1000.;
        let delta = (b.heading - a.heading).rem_euclid(FULL_TURN);
        angle += delta.min(FULL_TURN - delta) as f32 / 1000.;
    }
    (0.32 + 0.043 * distance.sqrt() + 0.0019 * angle).clamp(0.42, 1.32)
}

/// Synced kończy u gościa serię Applied odtwarzaną z historii. Nowe akcje
/// mogą przyjść w tej samej klatce. U hosta Synced dotyczy wyłącznie gościa.
fn live_events(events: &[SessionEvent], me: PlayerId) -> &[SessionEvent] {
    if me == PlayerId::Guest
        && let Some(last) = events
            .iter()
            .rposition(|ev| matches!(ev, SessionEvent::Synced { .. }))
    {
        return &events[last + 1..];
    }
    events
}

fn live_notifications(live: &[SessionEvent], me: PlayerId, toasts: &mut Vec<Toast>) -> usize {
    let mut chats = 0;
    for ev in live {
        let SessionEvent::Applied { entry, events } = ev else {
            continue;
        };
        if entry.actor != me && matches!(entry.action, Action::Chat { .. }) {
            chats += 1;
        }
        // Wynik jest wspólny, chociaż wpis RollReveal pochodzi od hosta.
        for event in events {
            if entry.actor == me
                && let Event::ActionFailed {
                    action: icewing_core::action::ShipAction::CoordinateNoTarget,
                    difficulty,
                    ..
                } = event
            {
                toasts.push(Toast {
                    text: text::coordinate_failed(*difficulty).into(),
                    left: TOAST_SECONDS,
                });
            }
            if let Event::MissionDrawn { scenario, draw, .. } = event {
                toasts.push(Toast {
                    text: format!(
                        "{} · {}",
                        text::mission_draw_title(*draw),
                        text::scenario_name(*scenario)
                    ),
                    left: TOAST_SECONDS,
                });
            }
        }
    }
    chats
}

pub fn poll_sessions(
    mut game: ResMut<Game>,
    settings: Res<NetSettings>,
    mut pointers: ResMut<Pointers>,
) {
    let g = &mut *game;
    let Some(session) = g.session.as_mut() else {
        return;
    };
    let me = session.me();
    let events = session.poll();
    if let Some(text) = session.manual_error() {
        g.toasts.push(Toast {
            text,
            left: TOAST_SECONDS,
        });
    }
    if !session
        .manual()
        .is_some_and(|d| d.editor == me && !d.review)
    {
        g.manual_pick = None;
        g.manual_place = None;
    }
    let live = live_events(&events, me);
    let history_end = events.len() - live.len();
    if history_end != 0 {
        g.templates = templates::History::default();
    }
    let received = live_notifications(live, me, &mut g.toasts);
    if received > 0 {
        g.unread_chat += received;
        g.sounds.extend(crate::sound::chat_notification());
    }
    for e in &events {
        debug!("session: {e:?}");
    }
    let mut new_ships = Vec::new();
    let mut need_rebuild = false;
    for (index, ev) in events.into_iter().enumerate() {
        match ev {
            SessionEvent::Listening { ticket } => {
                let t = ticket.to_string();
                if let Some(p) = &settings.ticket_file
                    && let Err(e) = std::fs::write(p, &t)
                {
                    error!("ticket file {}: {e}", p.display());
                }
                #[cfg(not(target_arch = "wasm32"))]
                info!("ticket: {t}");
                g.ticket = Some(t);
                push_line(
                    &mut g.journal,
                    None,
                    LineKind::Local,
                    "Waiting for the opponent: send them the invite code.",
                );
                if g.want_bot && g.bot.is_none() {
                    match start_bot(&ticket, session.data_version()) {
                        Ok(mut b) => {
                            b.set_scripted(!session.is_live_game());
                            g.bot = Some(b);
                        }
                        Err(e) => error!("bot: {e}"),
                    }
                }
            }
            SessionEvent::Connecting { attempt } => {
                g.net_note = Some(format!("connecting (attempt {attempt})"));
            }
            SessionEvent::Reconnecting { attempt, delay } => {
                g.net_note = Some(format!(
                    "reconnecting (attempt {attempt}, in {} ms)",
                    delay.as_millis()
                ));
            }
            SessionEvent::Connected { peer } => {
                g.net_note = None;
                g.data_switch = false;
                push_line(
                    &mut g.journal,
                    None,
                    LineKind::Local,
                    format!("Connected to {}.", text::clip_name(&peer.name)),
                );
                if me == PlayerId::Host && peer.hello.data_hash != session.data_version().data_hash
                {
                    push_line(
                        &mut g.journal,
                        None,
                        LineKind::Alert,
                        text::guest_other_data(&peer.hello.data_hash),
                    );
                }
                g.names.set(me.opponent(), &peer.name);
            }
            SessionEvent::Disconnected { .. } if g.data_switch => {
                // Ponowne połączenie z nowym `Hello` po przełączeniu danych kart.
                g.data_switch = false;
                push_line(
                    &mut g.journal,
                    None,
                    LineKind::Local,
                    "Reconnecting with the host's card data.",
                );
            }
            SessionEvent::Disconnected { reason } => {
                g.offer = None;
                push_line(
                    &mut g.journal,
                    None,
                    LineKind::Alert,
                    format!("Disconnected: {reason}"),
                );
                if !g.user_offline && g.error.is_none() && g.peer_name.is_some() {
                    g.toasts.push(Toast {
                        text: match me {
                            PlayerId::Host => "Opponent disconnected".into(),
                            PlayerId::Guest => "Connection to the host lost, reconnecting".into(),
                        },
                        left: TOAST_SECONDS,
                    });
                }
            }
            SessionEvent::Synced { seq, how } => {
                let peer = g.names.get(me.opponent());
                // Zmiana nazwy wymaga odświeżenia opisów. U gościa także
                // pierwsza synchronizacja i przyjęcie nowej historii.
                let replaced =
                    me == PlayerId::Guest && (g.peer_name.is_none() || how == SyncKind::Snapshot);
                need_rebuild |=
                    replaced || (!session.log().is_empty() && g.peer_name.as_deref() != Some(peer));
                g.peer_name = Some(peer.to_owned());
                g.error = None;
                g.net_note = None;
                g.offer = None;
                if let Some(path) = &g.save_path {
                    crate::observer::record_names(path, session.state(), &g.names);
                }
                if replaced {
                    g.triggers = triggers::Triggers::default();
                    g.declared = None;
                    g.shield_loss = ShieldLoss::default();
                    g.destroyed.clear();
                } else if me == PlayerId::Guest {
                    g.triggers.guest_synced(session.pending_proposals());
                }
                let line = match how {
                    SyncKind::Snapshot => format!("Synced: host state at entry {seq}."),
                    SyncKind::LogTail { entries } => format!("Synced: {entries} missed entries."),
                    SyncKind::UpToDate => "Synced: up to date.".into(),
                };
                push_line(&mut g.journal, None, LineKind::Local, line);
            }
            SessionEvent::Applied { entry, events } => {
                let state = session.state();
                g.triggers.advanced(state, &entry.action);
                // Po nadrobieniu długiego ogona logu stos cofania może już nie
                // zawierać zdjętego statku. Odczytamy go przy odtwarzaniu dziennika.
                if !need_rebuild && !g.lost.observe(state, &events) {
                    need_rebuild = true;
                }
                if entry.actor == me {
                    g.triggers.applied(&entry.action);
                    new_ships.extend(events.iter().filter_map(|e| match e {
                        Event::ShipSpawned { ship, owner } if *owner == me => Some(*ship),
                        _ => None,
                    }));
                }
                if !need_rebuild && (index >= history_end || g.peer_name.is_some()) {
                    g.dice_stats.observe(&events);
                    for (kind, t) in
                        text::describe(&g.names, state, entry.actor, &entry.action, &events)
                    {
                        g.journal.push(JournalLine {
                            seq: Some(entry.seq),
                            kind,
                            text: t,
                        });
                    }
                }
                // Po nadrobieniu logu wyświetl od razu aktualny stan, bez
                // jednoczesnego odgrywania zaległych ruchów, rzutów i salw.
                if index < history_end {
                    continue;
                }
                g.templates.observe(state, &events);
                g.shield_loss.observe(&events);
                if let Some(cue) = crate::sound::tokens(&events) {
                    g.sounds.push(cue);
                }
                for e in &events {
                    if let Event::ShipDestroyed { ship, .. } = e {
                        g.destroyed.push(*ship);
                    }
                    if let Some(effect) = DeviceFx::from_event(e) {
                        g.device_fx.push(effect);
                    }
                    if let Some(cue) = crate::sound::event(e, state) {
                        g.sounds.push(cue);
                    }
                    // Przy schowanym dzienniku ruch rywala już wyświetla
                    // ui2::toasts. Tu wyjaśniamy skutki własnego ruchu.
                    if entry.actor == me
                        && let Some(text) = text::movement_toast(state, e)
                    {
                        g.toasts.push(Toast {
                            text,
                            left: TOAST_SECONDS,
                        });
                    }
                    match e {
                        Event::ScrambleFailed { .. }
                        | Event::CacheAction { success: false, .. }
                            if entry.actor == me =>
                        {
                            g.toasts.push(Toast {
                                text: "No available target at range 0–1. Scenario action spent."
                                    .into(),
                                left: TOAST_SECONDS,
                            });
                        }
                        Event::ScenarioSet { scenario }
                            if entry.actor == me || scenario.is_campaign() =>
                        {
                            g.toasts.push(Toast {
                                text: format!("Mission · {}", text::scenario_name(*scenario)),
                                left: TOAST_SECONDS,
                            });
                        }
                        Event::PhaseChanged {
                            phase: icewing_core::state::Phase::Planning,
                            round,
                        } if state.mission.scenario.is_campaign() => {
                            use icewing_core::rules::mission::{Scenario, campaign, yavin};
                            let text = match (state.mission.scenario, *round) {
                                (Scenario::Trilogy(_), 1) => {
                                    "Control the rings. Scoring starts in round 2."
                                }
                                (Scenario::Trilogy(_), 4 | 6) => {
                                    "The objective zones have shifted."
                                }
                                (Scenario::Trilogy(_), campaign::LAST_ROUND) => {
                                    "Final round. Highest score wins."
                                }
                                (battle, 1) if me == PlayerId::Guest => {
                                    text::campaign_defense(battle)
                                }
                                (Scenario::Coruscant, campaign::LAST_ROUND)
                                    if me == PlayerId::Guest =>
                                {
                                    "Final round to prevent extraction."
                                }
                                (Scenario::Endor, campaign::LAST_ROUND)
                                    if me == PlayerId::Guest =>
                                {
                                    "Final round to defend the bridge."
                                }
                                (Scenario::Yavin, yavin::FIRST_SHOT) => "The exhaust port is open.",
                                (Scenario::Yavin, campaign::LAST_ROUND) => {
                                    "Final round before the Death Star fires."
                                }
                                (Scenario::Coruscant, campaign::LAST_ROUND) => {
                                    "Final round to extract the Chancellor."
                                }
                                (Scenario::Endor, campaign::LAST_ROUND) => {
                                    "Final round to destroy the bridge."
                                }
                                _ => continue,
                            };
                            g.toasts.push(Toast {
                                text: text.into(),
                                left: TOAST_SECONDS,
                            });
                        }
                        Event::PhaseChanged {
                            phase: icewing_core::state::Phase::Planning,
                            round,
                        } if *round > 1 => {
                            let previous = *round - 1;
                            let scores = PlayerId::ALL.map(|p| {
                                state
                                    .mission
                                    .round_score(previous, p)
                                    .map(|r| format!("{} {:+}", g.names.get(p), r.earned))
                            });
                            if let [Some(a), Some(b)] = scores {
                                g.toasts.push(Toast {
                                    text: format!("Round {previous} · {a} · {b}"),
                                    left: TOAST_SECONDS,
                                });
                            }
                        }
                        Event::Moved {
                            ship, kind, bumped, ..
                        } => {
                            if let Some(motion) = AnimRequest::moved(state, &entry.action, e) {
                                g.anims.push(motion);
                            }
                            if !bumped.is_empty() {
                                let t = text::collision_toast(state, *ship, bumped);
                                g.toasts.push(Toast {
                                    text: t,
                                    left: TOAST_SECONDS,
                                });
                            } else if *kind == MoveKind::Blocked {
                                g.toasts.push(Toast {
                                    text: format!(
                                        "{}: move blocked",
                                        text::ship_label(state, *ship)
                                    ),
                                    left: TOAST_SECONDS,
                                });
                            }
                        }
                        Event::Undone {
                            moved: Some((ship, from, to)),
                            ..
                        } => g.anims.push(AnimRequest {
                            ship: *ship,
                            samples: vec![*from, *to],
                            seconds: UNDO_SECONDS,
                            contacts: vec![],
                            flight: Flight::Cruise,
                            undo: true,
                        }),
                        Event::RollCommitted {
                            roll,
                            owner,
                            spec: RollSpec::Ability { .. } | RollSpec::FriendlyOverlap { .. },
                        } => {
                            if *owner == me {
                                g.rolling_to = None;
                            }
                            g.roll_routes.insert(*roll, TrayId::Ability);
                        }
                        Event::RollCommitted { roll, owner, .. } if *owner == me => {
                            if let Some(tray) = g.rolling_to.take() {
                                g.roll_routes.insert(*roll, tray);
                            }
                        }
                        Event::DiceRolled { roll, .. }
                            if let Some(roll) = state
                                .roll_results
                                .get(roll)
                                .and_then(|r| MissionRoll::read(&r.outcome)) =>
                        {
                            g.shots.extend(roll.shot());
                            g.dice_events.push(e.clone());
                            g.toasts.push(Toast {
                                text: text::mission_roll_result(roll),
                                left: TOAST_SECONDS,
                            });
                        }
                        Event::DiceRolled { .. }
                        | Event::DiceAdded { .. }
                        | Event::DiceRerolled { .. }
                        | Event::DieFaceSet { .. } => g.dice_events.push(e.clone()),
                        Event::Engaged {
                            ship,
                            target,
                            dice: Some(dice),
                        } => {
                            g.declared = Some((
                                *ship,
                                *target,
                                weapon_key(state, *ship, dice.weapon, dice.arc.is_turret()),
                            ));
                        }
                        Event::AttackFinished {
                            attacker,
                            defender,
                            result,
                        } => {
                            // Po wznowieniu w połowie ataku deklaracja jest już w historii statku.
                            let key = g
                                .declared
                                .take()
                                .filter(|(a, d, _)| a == attacker && d == defender)
                                .map(|(_, _, key)| key)
                                .or_else(|| {
                                    let record = state
                                        .squad_ship(*attacker)?
                                        .attacks_round
                                        .iter()
                                        .rev()
                                        .find(|a| a.target == *defender)?;
                                    Some(weapon_key(
                                        state,
                                        *attacker,
                                        record.weapon,
                                        recorded_turret(record.arc.as_ref()),
                                    ))
                                })
                                .unwrap_or_default();
                            let mut shot =
                                Shot::resolved(*attacker, *defender, result.hit, key, &events);
                            g.shield_loss.finish(&mut shot);
                            g.shots.push(shot);
                        }
                        _ => {}
                    }
                }
            }
            SessionEvent::Rejected { action, error } => {
                g.triggers.rejected(&action);
                if let Some(ai) = &mut g.solo {
                    ai.interrupted();
                }
                g.sounds.push(crate::sound::Cue::denied());
                if is_rule_reject(&error) {
                    push_rule_reject(&mut g.rule_rejects, format!("{error}: {action:?}"));
                }
                if let Action::SetPose { object, .. } = &action {
                    g.rejected_poses.push(*object);
                }
                if matches!(action, Action::RollCommit { .. }) {
                    g.rolling_to = None;
                }
                let t = text::rejected_action(session.state(), &action, &error);
                if deploying_campaign(session)
                    && matches!(
                        action,
                        Action::SpawnSquad { .. }
                            | Action::SetScenario { .. }
                            | Action::SetPose { .. }
                            | Action::RollCommit { .. }
                            | Action::NextPhase
                    )
                {
                    g.error = Some(t.clone());
                }
                push_line(&mut g.journal, None, LineKind::Alert, t.clone());
                g.toasts.push(Toast {
                    text: t,
                    left: TOAST_SECONDS,
                });
            }
            SessionEvent::SnapshotOffered { seq, .. } => g.offer = Some(seq),
            SessionEvent::Desync { error } => {
                push_line(
                    &mut g.journal,
                    None,
                    LineKind::Alert,
                    format!("Out of sync, resyncing: {error}"),
                );
            }
            SessionEvent::DataNeeded {
                data_hash,
                base_hash,
                yasb_sha,
            } => {
                push_line(
                    &mut g.journal,
                    None,
                    LineKind::Alert,
                    text::host_other_data(&data_hash, &yasb_sha),
                );
                // Magazyn albo YASB po SHA: `data_update::guest_data` w tej samej klatce.
                g.data_needed = Some(DataVersion {
                    data_hash,
                    base_hash,
                    yasb_sha,
                });
            }
            SessionEvent::DataUnavailable { data_hash, reason } => {
                let t = text::data_unavailable(&data_hash, &reason);
                push_line(&mut g.journal, None, LineKind::Alert, t.clone());
                g.toasts.push(Toast {
                    text: t.clone(),
                    left: TOAST_SECONDS * 3.0,
                });
                g.error = Some(t);
            }
            SessionEvent::HistoryRejected(reason) => {
                push_line(&mut g.journal, None, LineKind::Alert, reason);
                g.error = Some(
                    "Could not verify the host's game. Check that both players use the same release and try again.".into(),
                );
            }
            SessionEvent::Error(e) => push_line(
                &mut g.journal,
                None,
                LineKind::Alert,
                format!("Network: {e}"),
            ),
            SessionEvent::Fatal(e) => {
                push_line(
                    &mut g.journal,
                    None,
                    LineKind::Alert,
                    format!("Network stopped: {e}"),
                );
                g.toasts.push(Toast {
                    text: format!("Network stopped: {e}"),
                    left: TOAST_SECONDS * 3.0,
                });
                g.error = Some(e);
            }
            SessionEvent::Signal { from, signal } => {
                debug!("signal from {from:?}: {signal:?}");
                if matches!(signal, icewing_core::signal::Signal::Spot { .. }) {
                    g.sounds.push(crate::sound::table_ping());
                }
                pointers.add(session.state(), from, signal);
            }
            SessionEvent::Stopped => {}
        }
    }
    if g.journal.len() > MAX_JOURNAL {
        let over = g.journal.len() - MAX_JOURNAL;
        g.journal.drain(..over);
    }
    initial_counters(session, &new_ships, &mut g.counters_sent);
    // Kolejka rzutów: następny, gdy poprzedni się skończył.
    start_queued_roll(session, &mut g.dice_queue, &mut g.rolling_to);
    let rebuild = need_rebuild.then(|| session.save_file());
    if let Some(save) = rebuild {
        g.rebuild_journal(&save);
    }
    if let Some(bot) = g.bot.as_mut() {
        let mut spawned = Vec::new();
        let mut rejects = Vec::new();
        for ev in bot.poll() {
            debug!("bot: {ev:?}");
            match ev {
                // Solo has one public save. The local guest must confirm the
                // host's verified history again if it contains manual edits.
                SessionEvent::SnapshotOffered { .. } if g.solo.is_some() && !g.practice => {
                    bot.accept_snapshot();
                }
                SessionEvent::Fatal(e)
                | SessionEvent::HistoryRejected(e)
                | SessionEvent::Error(e) => {
                    warn!("bot: {e}");
                    if g.solo.is_some() {
                        g.toasts.push(Toast {
                            text: format!("AI · {e}"),
                            left: TOAST_SECONDS * 2.0,
                        });
                    }
                }
                SessionEvent::Rejected { error, action } => {
                    warn!("bot: rejected {error}");
                    if let Some(ai) = &mut g.solo {
                        ai.rejected();
                        g.toasts.push(Toast {
                            text: format!("AI · {error}"),
                            left: TOAST_SECONDS,
                        });
                    }
                    if is_rule_reject(&error) {
                        rejects.push(format!("guest: {error}: {action:?}"));
                    }
                }
                SessionEvent::Applied { entry, events } if entry.actor == PlayerId::Guest => {
                    spawned.extend(events.iter().filter_map(|e| match e {
                        Event::ShipSpawned { ship, .. } => Some(*ship),
                        _ => None,
                    }));
                }
                _ => {}
            }
        }
        initial_counters(bot, &spawned, &mut g.bot_counters_sent);
        for r in rejects {
            push_rule_reject(&mut g.rule_rejects, r);
        }
    }
}

/// Odrzucenie przez zasady, na którym skrypt kończy się błędem (albo które spełnia
/// `ExpectRejected`): reguła przebiegu rundy albo koszt zdolności nie do pokrycia (klik w kartę,
/// kratkę ładunku albo glif Mocy przy zerze, P-D7).
fn is_rule_reject(e: &ActionError) -> bool {
    matches!(
        e,
        ActionError::Rule(_) | ActionError::AbilityDenied { .. } | ActionError::CannotPay { .. }
    )
}

/// Dopisuje odrzucenie przez zasady (najwyżej kilka ostatnich; bez skryptu nikt ich nie zdejmuje).
fn push_rule_reject(list: &mut Vec<String>, text: String) {
    const KEEP: usize = 8;
    if list.len() >= KEEP {
        list.remove(0);
    }
    list.push(text);
}

/// Startowe liczniki własnych statków testowych (raz, tylko gdy statek ich jeszcze nie ma).
fn initial_counters(session: &mut Session, ships: &[ObjectId], sent: &mut BTreeSet<ObjectId>) {
    for &id in ships {
        let Some(ship) = session.state().ship(id) else {
            continue;
        };
        // Statki z eskadry mają liczniki od razu z `SpawnSquad`.
        let Some(t) = testships::by_name(&ship.name).filter(|_| ship.card.is_none()) else {
            continue;
        };
        if !ship.counters.is_empty() || !sent.insert(id) {
            continue;
        }
        for (counter, value) in [(Counter::Hull, t.hull), (Counter::Shields, t.shields)] {
            if value > 0 {
                session.propose(Action::SetCounter {
                    ship: id,
                    counter,
                    value,
                });
            }
        }
    }
}

/// Wróć do pierwotnego kierunku po wyjściu gościa. Bez tego ponowienie
/// dołączenia po błędzie obraca kamerę drugi raz, na stronę hosta.
fn face_own_edge(
    game: Res<Game>,
    mut cams: Query<&mut crate::camera::OrbitCamera>,
    mut before_guest: Local<Option<f32>>,
) {
    let guest = game
        .session
        .as_ref()
        .is_some_and(|s| s.me() == PlayerId::Guest);
    if let Ok(mut cam) = cams.single_mut() {
        if guest && before_guest.is_none() {
            *before_guest = Some(cam.heading);
            cam.heading = (cam.heading + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
        } else if !guest && let Some(previous) = before_guest.take() {
            cam.heading = previous;
        }
    }
}

fn tick_toasts(time: Res<Time>, mut game: ResMut<Game>) {
    let dt = time.delta_secs();
    if game.toasts.is_empty() {
        return;
    }
    for t in &mut game.toasts {
        t.left -= dt;
    }
    game.toasts.retain(|t| t.left > 0.0);
}

/// Przy wyjściu: `seq` i `state_hash` na stdout (porównanie dwóch instancji w testach).
fn print_hash_on_exit(
    mut exits: MessageReader<AppExit>,
    game: Res<Game>,
    pack: Res<Pack>,
    mut done: Local<bool>,
) {
    if exits.read().next().is_none() || *done {
        return;
    }
    *done = true;
    println!("data_hash={}", hex(&pack.active.data_hash));
    if let Some(s) = &game.session {
        let st = s.state();
        println!("seq={} hash={}", st.seq, hex(&state_hash(st)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn same_profile_guest_recovers_from_rejected_log_without_losing_original() {
        use std::time::{Duration, Instant};
        let dir = std::env::temp_dir().join(format!(
            "icewing-local-pair-{}",
            hex(&icewing_net::random_bytes::<8>())
        ));
        let settings = NetSettings {
            profile: Profile { dir: dir.clone() },
            name: "Local".into(),
            relay: RelayChoice::Disabled,
            bind: Some("127.0.0.1:0".parse().unwrap()),
            ticket_file: None,
        };
        let pack = Pack::default();
        let (mut host, _) = start_host(&settings, None, &pack, false, None, None).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while host.ticket().is_none() {
            assert!(Instant::now() < deadline);
            host.poll_timeout(Duration::from_millis(5));
        }
        let ticket = host.ticket().unwrap();
        let path = settings.profile.guest_save(&ticket.addr.id.to_string());
        let invalid = SaveFile::new(
            GameState::new(GameId([7; 16])),
            vec![icewing_core::LogEntry {
                seq: 1,
                actor: PlayerId::Host,
                action: Action::NextPhase,
                hash_after: [0; 32],
            }],
        )
        .to_bytes();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &invalid).unwrap();
        let (mut guest, _) = start_guest(
            &settings,
            &ticket.to_string(),
            &pack,
            false,
            GuestMode::Invite,
        )
        .unwrap();
        while guest.state().game_id != host.state().game_id {
            assert!(Instant::now() < deadline);
            host.poll();
            guest.poll_timeout(Duration::from_millis(5));
        }
        assert_eq!(guest.state(), host.state());
        assert!(
            std::fs::read_dir(path.parent().unwrap())
                .unwrap()
                .flatten()
                .any(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("incompatible-")
                    && std::fs::read(entry.path().join(path.file_name().unwrap())).unwrap()
                        == invalid)
        );
        drop(guest);
        drop(host);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn joining_resumes_after_sync_and_plays_only_live_events() {
        use crate::camera::OrbitCamera;
        use icewing_core::{geometry::BaseSize, state::Token};
        use std::time::{Duration, Instant};

        let config = |role, name| {
            let mut cfg = SessionConfig::new(role, name);
            cfg.scripted = true;
            cfg.relay = RelayChoice::Disabled;
            cfg.bind = Some("127.0.0.1:0".parse().unwrap());
            cfg
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut host = Session::start(config(Role::Host, "Aurora")).unwrap();
        while host.ticket().is_none() {
            assert!(Instant::now() < deadline);
            host.poll_timeout(Duration::from_millis(10));
        }
        host.propose(Action::SpawnTestShip {
            owner: PlayerId::Host,
            size: BaseSize::Small,
            pose: Pose::new(0, 0, 0),
            name: "Scout".into(),
        });
        let mut cfg = config(Role::Join(host.ticket().unwrap().clone()), "Zenith");
        cfg.load = Some(host.save_file());
        host.propose(Action::AddToken {
            ship: 1,
            token: Token::Focus,
        });
        assert_eq!(host.state().seq, 2);

        let mut app = App::new();
        app.insert_resource(NetSettings {
            profile: Profile {
                dir: std::env::temp_dir(),
            },
            name: "Zenith".into(),
            relay: RelayChoice::Disabled,
            bind: None,
            ticket_file: None,
        })
        .init_resource::<Pointers>()
        .init_resource::<Game>()
        .add_systems(Update, (poll_sessions, face_own_edge).chain());
        let camera = app.world_mut().spawn(OrbitCamera::default()).id();
        let guest = Session::start(cfg).unwrap();
        app.world_mut().resource_mut::<Game>().session = Some(guest);
        let update = |app: &mut App| {
            assert!(Instant::now() < deadline);
            app.update();
            std::thread::sleep(Duration::from_millis(2));
        };
        // Transport wymienia Hello. Dopiero host.poll() nadeśle LogTail.
        while app
            .world()
            .resource::<Game>()
            .session
            .as_ref()
            .unwrap()
            .peer()
            .is_none()
        {
            update(&mut app);
        }
        let game = app.world().resource::<Game>();
        assert!(game.joining());
        assert!(game.state().is_none());
        assert!(game.journal.iter().all(|l| l.seq.is_none()));
        while app.world().resource::<Game>().joining() {
            host.poll();
            update(&mut app);
        }
        let game = app.world().resource::<Game>();
        assert_eq!(game.peer_name.as_deref(), Some("Aurora"));
        assert_eq!(game.state(), Some(host.state()));
        assert!(game.sounds.is_empty());
        for seq in [1, 2] {
            assert!(game.journal.iter().any(|l| l.seq == Some(seq)));
        }
        host.propose(Action::RemoveToken {
            ship: 1,
            token: Token::Focus,
        });
        while app.world().resource::<Game>().state().unwrap().seq < 3 {
            host.poll();
            update(&mut app);
        }
        assert_eq!(app.world().resource::<Game>().sounds.len(), 1);

        // Po wyjściu i ponowieniu dołączenia gość nadal siedzi po swojej stronie.
        let heading = |app: &App| app.world().get::<OrbitCamera>(camera).unwrap().heading;
        let guest = app.world_mut().resource_mut::<Game>().session.take();
        update(&mut app);
        assert_eq!(heading(&app), 0.);
        app.world_mut().resource_mut::<Game>().session = guest;
        update(&mut app);
        assert_eq!(heading(&app), std::f32::consts::PI);
    }

    #[test]
    fn loading_host_saves_preserves_each_older_format_with_secrets() {
        let dir = std::env::temp_dir().join(format!(
            "icewing-host-backup-{}",
            hex(&icewing_net::random_bytes::<8>())
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("host.icesave");
        let current = SaveFile::new(GameState::new(GameId([7; 16])), Vec::new());
        let v25 = postcard::to_allocvec(&(
            25u16,
            current.data_hash,
            &current.snapshot,
            &current.log_since_snapshot,
            current.elapsed_ms,
        ))
        .unwrap();
        let mut v26 = SaveFile {
            format: 26,
            ..current.clone()
        }
        .to_bytes();
        v26.pop(); // No planning_start in format 26.
        for (format, bytes) in [(25, v25), (26, v26)] {
            std::fs::write(&path, &bytes).unwrap();
            std::fs::write(secrets_path(&path), [format]).unwrap();
            assert_eq!(read_save(&path, true).unwrap(), current);
            let copy = dir.join(format!("backup-v{format}")).join("host.icesave");
            assert_eq!(std::fs::read(&copy).unwrap(), bytes);
            assert_eq!(std::fs::read(secrets_path(&copy)).unwrap(), [format]);
        }
        std::fs::write(&path, current.to_bytes()).unwrap();
        assert_eq!(read_save(&path, true).unwrap(), current);
        assert!(!dir.join("backup-v27").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resumed_attack_uses_the_declared_turret_arc() {
        use icewing_core::ability::ArcSel;
        assert!(recorded_turret(Some(&ArcSel::Turret)));
        assert!(recorded_turret(Some(&ArcSel::DoubleTurret)));
        assert!(!recorded_turret(Some(&ArcSel::Bullseye)));
        assert!(!recorded_turret(Some(&ArcSel::Rear)));
        assert!(!recorded_turret(None));
    }

    #[test]
    fn only_live_opponent_chat_triggers_notifications() {
        let applied = |actor, action| SessionEvent::Applied {
            entry: LogEntry {
                seq: 1,
                actor,
                action,
                hash_after: [0; 32],
            },
            events: vec![],
        };
        let chat = |actor| {
            applied(
                actor,
                Action::Chat {
                    text: "hello".into(),
                },
            )
        };
        let host = PlayerId::Host;
        let guest = PlayerId::Guest;
        let history = [
            chat(host),
            SessionEvent::Synced {
                seq: 1,
                how: SyncKind::LogTail { entries: 1 },
            },
            applied(host, Action::NextPhase),
            chat(guest),
        ];
        let mut toasts = Vec::new();
        let fresh = live_events(&history, guest);
        assert_eq!(fresh.len(), 2);
        assert_eq!(live_notifications(fresh, guest, &mut toasts), 0);
        assert_eq!(live_events(&history, host).len(), history.len());
        assert_eq!(live_notifications(&history, host, &mut toasts), 1);
        let live = [chat(host), chat(guest), chat(host)];
        assert_eq!(live_notifications(&live, guest, &mut toasts), 2);
        assert_eq!(live_notifications(&live, host, &mut toasts), 1);
        assert!(toasts.is_empty());
    }

    #[test]
    fn mission_reveal_notifies_both_players_once_and_replays_only_in_the_journal() {
        use crate::ui2::toasts::opponent_events;
        use icewing_core::{
            fair::{Secrets, contribute},
            log::execute,
        };

        let initial = GameState::new(GameId([36; 16]));
        let mut st = initial.clone();
        let mut secrets = Secrets::new(st.game_id);
        let mut notifications = Vec::new();
        let mut log = Vec::new();
        let mut expected = Vec::new();
        for (roll, title) in [(1, "Random mission"), (2, "Mission rerolled")] {
            let seed_a = [roll as u8; 32];
            for (actor, action) in [
                (
                    PlayerId::Host,
                    secrets.commit_roll(RollSpec::Mission, seed_a),
                ),
                (PlayerId::Guest, contribute(roll, [51; 32])),
                (PlayerId::Host, Action::RollReveal { roll, seed_a }),
            ] {
                let (entry, events) = execute(&mut st, actor, action).unwrap();
                log.push(entry.clone());
                notifications.push(SessionEvent::Applied { entry, events });
            }
            expected.push((title, text::scenario_name(st.mission.scenario)));
        }
        let mut game = Game::default();
        game.rebuild_journal(&SaveFile::new(initial, log.clone()));
        assert!(game.toasts.is_empty());
        assert_eq!(game.journal.len(), 2);
        let rows: Vec<_> = log.iter().map(|e| (e.seq, e.actor, &e.action)).collect();
        for me in PlayerId::ALL {
            let mut toasts = Vec::new();
            assert_eq!(live_notifications(&notifications, me, &mut toasts), 0);
            assert_eq!(toasts.len(), 2);
            for (i, (title, scenario)) in expected.iter().enumerate() {
                assert_eq!(toasts[i].text, format!("{title} · {scenario}"));
                assert_eq!(
                    game.journal[i].text,
                    format!("{title} #{} · {scenario}", i + 1)
                );
            }
            // Schowany dziennik nie powiela wyników, także starszego, już nieaktywnego.
            assert!(opponent_events(&st, &rows, &game.journal, "Player", me, 0, st.seq).is_empty());
        }
        notifications.push(SessionEvent::Synced {
            seq: st.seq,
            how: SyncKind::LogTail { entries: 6 },
        });
        live_notifications(
            live_events(&notifications, PlayerId::Guest),
            PlayerId::Guest,
            &mut game.toasts,
        );
        assert!(game.toasts.is_empty());
    }

    #[test]
    fn spawn_poses_are_on_the_mat_and_face_each_other() {
        let h = spawn_pose(PlayerId::Host, 0);
        let g = spawn_pose(PlayerId::Guest, 0);
        assert_eq!((h.heading, g.heading), (0, 180_000));
        assert!(h.y < 0 && g.y > 0);
        for n in 0..6 {
            let p = spawn_pose(PlayerId::Host, n);
            assert!(p.x.abs() < 457_200 - 20_000);
        }
        assert_ne!(spawn_pose(PlayerId::Host, 1), spawn_pose(PlayerId::Host, 2));
    }

    #[test]
    fn impacts_use_effective_damage_even_when_the_crit_is_absorbed_or_repaired() {
        use Impact::{Crit, Hit};
        for (hits, crits, replaced, shields_lost, dealt, shield, hull) in [
            (0, 0, 0, 0, 0, Impact::None, Impact::None),
            (1, 0, 0, 1, 0, Hit, Impact::None),
            (0, 1, 0, 1, 0, Crit, Impact::None),
            (1, 0, 0, 0, 1, Impact::None, Hit),
            (0, 1, 0, 0, 2, Impact::None, Crit),
            (1, 1, 0, 1, 1, Hit, Crit),
            (0, 2, 0, 1, 1, Crit, Crit),
            (0, 1, 1, 0, 1, Impact::None, Hit),
        ] {
            let damage = |ship| Event::DamageSuffered {
                ship,
                roll: 1,
                hits,
                crits,
                replaced,
                shields_lost,
                cards: vec![
                    icewing_core::state::DamageCard {
                        kind: None,
                        faceup: false
                    };
                    dealt
                ],
            };
            let shot = Shot::resolved(1, 2, true, FiringMode::default(), &[damage(2)]);
            assert_eq!((shot.shield, shot.hull), (shield, hull));
            let other = Shot::resolved(1, 2, true, FiringMode::default(), &[damage(3)]);
            assert_eq!((other.shield, other.hull), (Impact::None, Impact::None));
        }
    }

    #[test]
    fn plasma_remembers_confirmed_shield_loss_across_entries_only_for_this_attack() {
        let mut fx = ShieldLoss::default();
        fx.observe(&[Event::CounterChanged {
            ship: 2,
            counter: Counter::Shields,
            from: 1,
            to: 0,
        }]);
        fx.observe(&[Event::CounterChanged {
            ship: 3,
            counter: Counter::Shields,
            from: 2,
            to: 1,
        }]);
        let make = || {
            Shot::resolved(
                1,
                2,
                true,
                FiringMode {
                    xws: "plasmatorpedoes".into(),
                    turret: false,
                },
                &[],
            )
        };
        let mut shot = make();
        fx.finish(&mut shot);
        assert_eq!((shot.shield, shot.hull), (Impact::Hit, Impact::None));
        let mut next = make();
        fx.finish(&mut next);
        assert_eq!(next.shield, Impact::None);
    }

    #[test]
    fn a_partial_k_turn_does_not_invert_the_ship() {
        let m = Maneuver::straight(4).with_extra(icewing_core::geometry::ManeuverExtra::Koiogran);
        let action = Action::ExecuteManeuver {
            ship: 1,
            maneuver: m,
        };
        assert_eq!(
            Flight::from_move(&action, Some(m), MoveKind::Full),
            Flight::Flip
        );
        assert_eq!(
            Flight::from_move(&action, Some(m), MoveKind::Partial { part: 100 }),
            Flight::Cruise
        );
    }

    #[test]
    fn only_a_confirmed_bump_or_asteroid_marks_the_played_path() {
        let mut st = GameState::new(GameId::default());
        let owner = PlayerId::Host;
        for y in [0, 160_000] {
            icewing_core::reducer::apply(
                &mut st,
                owner,
                &Action::SpawnTestShip {
                    owner,
                    size: icewing_core::geometry::BaseSize::Small,
                    pose: Pose::new(0, y, 0),
                    name: "test".into(),
                },
            )
            .unwrap();
        }
        let m = Maneuver::straight(3);
        let action = Action::ExecuteManeuver {
            ship: 1,
            maneuver: m,
        };
        let moved = |kind, y, bumped, touched| Event::Moved {
            ship: 1,
            from: Pose::default(),
            to: Pose::new(0, y, 0),
            kind,
            movement: m.into(),
            bumped,
            crossed: vec![2],
            touched,
            maneuver: None,
        };
        let fly_over = moved(MoveKind::Full, 160_000, vec![], vec![]);
        assert!(
            AnimRequest::moved(&st, &action, &fly_over)
                .unwrap()
                .contacts
                .is_empty()
        );
        let blocked = moved(MoveKind::Blocked, 0, vec![2], vec![]);
        assert!(AnimRequest::moved(&st, &action, &blocked).is_none());
        let bump = moved(
            MoveKind::Partial { part: 750 },
            120_000,
            vec![2, 99],
            vec![],
        );
        let req = AnimRequest::moved(&st, &action, &bump).unwrap();
        assert_eq!(req.contacts.len(), 1);
        assert_eq!(req.contacts[0].other, Some(2));
        assert_eq!(req.samples.last().unwrap().y, 120_000);
        st.obstacles
            .tokens
            .push(icewing_core::rules::obstacle::Token {
                id: 10001,
                owner,
                placed_by: Some(owner.into()),
                xws: "coreasteroid1".into(),
                pose: Some(Pose::new(0, 80_000, 0)),
            });
        let through = moved(MoveKind::Full, 160_000, vec![], vec![10001]);
        let req = AnimRequest::moved(&st, &action, &through).unwrap();
        assert_eq!(req.contacts.len(), 1);
        assert_eq!(req.contacts[0].other, None);
        let along = req.distance(req.contacts[0].at / req.seconds);
        assert!((0.39..0.56).contains(&along));
        st.obstacles.tokens[0].xws = "gascloud1".into();
        assert!(
            AnimRequest::moved(&st, &action, &through)
                .unwrap()
                .contacts
                .is_empty()
        );
    }

    #[test]
    fn move_samples_follow_the_trajectory() {
        let mut st = GameState::new(GameId([1; 16]));
        icewing_core::reducer::apply(
            &mut st,
            PlayerId::Host,
            &Action::SpawnTestShip {
                owner: PlayerId::Host,
                size: icewing_core::geometry::BaseSize::Small,
                pose: Pose::new(0, 0, 0),
                name: "Kestrel".into(),
            },
        )
        .unwrap();
        let m = testships::maneuver("tr2").unwrap();
        let to =
            icewing_core::geometry::final_pose(Pose::new(0, 0, 0), m, st.ships[&1].size).unwrap();
        let s = move_samples(&st, 1, m.into(), Pose::new(0, 0, 0), to, MoveKind::Full);
        assert_eq!(s.len(), usize::from(MOVE_SAMPLES) + 1);
        assert_eq!(s.first(), Some(&Pose::new(0, 0, 0)));
        assert_eq!(s.last(), Some(&to));
        // Skręt w prawo: po drodze x rośnie, kurs rośnie.
        assert!(s[s.len() / 2].x > 0);
        let slam = Action::PerformAction {
            ship: 1,
            action: icewing_core::action::ShipAction::Slam(m),
            difficulty: icewing_core::squad::Difficulty::White,
        };
        let event = Event::Moved {
            ship: 1,
            from: Pose::default(),
            to,
            kind: MoveKind::Full,
            movement: m.into(),
            bumped: vec![],
            crossed: vec![],
            touched: vec![],
            maneuver: None,
        };
        assert_eq!(AnimRequest::moved(&st, &slam, &event).unwrap().samples, s);
        assert!(move_samples(&st, 1, m.into(), to, to, MoveKind::Blocked).is_empty());
        for (m, left) in [
            (
                Maneuver::straight(4).with_extra(icewing_core::geometry::ManeuverExtra::Koiogran),
                false,
            ),
            (
                Maneuver::bank(Direction::Left, 3)
                    .with_extra(icewing_core::geometry::ManeuverExtra::Segnor),
                true,
            ),
            (
                Maneuver::turn(Direction::Right, 3)
                    .with_extra(icewing_core::geometry::ManeuverExtra::TalonForward),
                false,
            ),
        ] {
            let from = Pose::new(0, 0, 338_000);
            let end = icewing_core::geometry::final_pose(from, m, st.ships[&1].size).unwrap();
            let path = move_samples(&st, 1, m.into(), from, end, MoveKind::Full);
            assert_eq!(path[0], from);
            assert_eq!(path.last(), Some(&end));
            for w in path.windows(2) {
                let delta = (w[1].heading - w[0].heading + 180_000).rem_euclid(FULL_TURN) - 180_000;
                assert!(delta.abs() < 16_000, "{m:?} {w:?}");
                assert!(if left { delta <= 0 } else { delta >= 0 });
            }
            assert!(
                flight_seconds(&path) > flight_seconds(&[from, Pose::new(0, 40_000, from.heading)])
            );
        }
    }
}
