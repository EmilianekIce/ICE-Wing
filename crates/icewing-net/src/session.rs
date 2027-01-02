//! Sesja gry: sekwencer hosta, kolejka propozycji gościa, kontrola `hash_after`, resync
//! (`LogTail`/`Snapshot`), autozapis `*.icesave` i `*.icesecret` oraz automatyczne kroki
//! rzutów (`RollContribute` dla cudzego rzutu, `RollReveal` dla własnego).
//!
//! API jest synchroniczne: [`Session::poll`] woła się co klatkę (Bevy) albo w pętli (CLI),
//! sieć działa w wątku [`NetHandle`]. Stan zmienia się tylko w wywołaniach `Session`.
//!
//! Zasady (szczegóły w `docs/protocol.md`):
//! - host stosuje własne akcje od razu i nadaje `seq`; akcje gościa przychodzą jako
//!   `Propose` i wracają jako `Commit`; gość niczego nie stosuje przed `Commit`;
//! - po połączeniu (i po wykryciu rozjazdu) host odpowiada dokładnie jedną ramką
//!   `LogTail` albo `Snapshot`; do tej chwili gość pomija `Commit` i nie wysyła propozycji;
//! - propozycje gościa czekają w kolejce i są wysyłane (ponownie) po każdym resync; host
//!   pomija powtórki po numerze `pid`;
//! - w grze obowiązuje wersja danych kart hosta (`data_hash`). Gość z inną wersją dostaje
//!   [`SessionEvent::DataNeeded`], aplikacja zdobywa tę wersję (magazyn, YASB po SHA) i woła
//!   [`Session::set_data`] (ponowne połączenie) albo [`Session::data_unavailable`]. Host w tym
//!   czasie nie wysyła gościowi niczego poza `Hello` i gra dalej sam. Danych kart sesja nie
//!   przesyła i nie zna ich formatu;
//! - wskazania ([`Session::signal`], ramka `Signal`) idą poza sekwencerem i logiem: tylko w
//!   `Live`, bez ponawiania i buforowania, z limitem [`SIGNAL_SEND_PER_SEC`] u nadawcy i
//!   [`SIGNAL_RECV_PER_SEC`] u odbiorcy; nie zmieniają stanu, `seq`, skrótu ani zapisu.

use std::collections::{BTreeSet, VecDeque};
use std::fmt;
#[cfg(not(target_arch = "wasm32"))]
use std::fs::read;
use std::net::SocketAddr;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

use icewing_core::action::{Action, ActionError, Event};
use icewing_core::fair::{Secrets, contribute};
use icewing_core::geometry::{Maneuver, ObjectId};
use icewing_core::log::{LogEntry, ReplayError, apply_entry, execute};
use icewing_core::rules::mission::Scenario;
use icewing_core::rules::{RuleError, validate_live};
use icewing_core::save::{SAVE_FORMAT, SaveFile};
use icewing_core::signal::Signal;
use icewing_core::squad::Squad;
use icewing_core::state::{Digest, GameId, GameState, PlayerId, RollId, RollSpec, state_hash};
#[cfg(target_arch = "wasm32")]
use icewing_web_io::{read, write as write_atomic};
#[cfg(target_arch = "wasm32")]
use n0_future::time::{Duration, Instant};
use tracing::debug;

mod campaign;
mod local;
mod manual;
mod squads;
mod support;
use campaign::CampaignGuard;
pub use manual::{ManualCommand, ManualDraft, ManualMessage};
pub use support::{SupportMay, SupportMessage, SupportMode, SupportPlan, support_choices};

use crate::frame::{Frame, Hello, PROTO_VERSION};
use crate::{
    APP_VERSION, NetCommand, NetConfig, NetEvent, NetHandle, PeerInfo, RelayChoice, Role, Ticket,
};

/// Losowe bajty z systemowego źródła (`getrandom`): ziarna rzutów, nonce tarcz, `game_id`.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    // Brak systemowego źródła losowości to awaria platformy; gra bez niego nie ma sensu.
    getrandom::fill(&mut b).expect("systemowe źródło losowości niedostępne");
    b
}

/// Najwięcej wskazań wysłanych w ciągu sekundy; nadmiar [`Session::signal`] porzuca po cichu.
pub const SIGNAL_SEND_PER_SEC: usize = 24;
/// Najwięcej wskazań przyjętych od peera w ciągu sekundy; nadmiar jest porzucany (peer z
/// innym programem albo zalew ramek nie zapcha interfejsu).
pub const SIGNAL_RECV_PER_SEC: usize = 40;
/// Okno limitów wskazań.
const SIGNAL_WINDOW: Duration = Duration::from_secs(1);

/// Limit w oknie przesuwnym: najwyżej `limit` zdarzeń w każdym przedziale [`SIGNAL_WINDOW`].
/// Liczą się tylko zdarzenia przepuszczone.
#[derive(Debug)]
struct RateLimit {
    limit: usize,
    recent: VecDeque<Instant>,
}

impl RateLimit {
    fn new(limit: usize) -> Self {
        RateLimit {
            limit,
            recent: VecDeque::with_capacity(limit),
        }
    }

    fn allow(&mut self, now: Instant) -> bool {
        while self
            .recent
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= SIGNAL_WINDOW)
        {
            self.recent.pop_front();
        }
        if self.recent.len() >= self.limit {
            return false;
        }
        self.recent.push_back(now);
        true
    }
}

/// Wersja danych kart w `Hello`: skrót danych efektywnych, skrót warstwy bazowej paczki i
/// commit YASB. Tożsamością wersji jest `data_hash`; pozostałe pola mówią, skąd ją wziąć.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DataVersion {
    /// Skrót danych efektywnych; zera = bez paczki (statki testowe).
    pub data_hash: Digest,
    /// Skrót warstwy bazowej (bez YASB); zera = brak.
    pub base_hash: Digest,
    /// Commit YASB (SHA-1); zera = brak warstwy YASB.
    pub yasb_sha: [u8; 20],
}

/// Lokalna kontrola kart. Transport nie wczytuje paczki ani nie ufa
/// statystykom i programom dostarczonym przez drugi komputer.
#[derive(Clone)]
pub struct SquadVerifier {
    cards: std::sync::Arc<dyn Fn(&Squad) -> bool + Send + Sync>,
    campaign: Option<std::sync::Arc<CampaignCheck>>,
    legacy_campaign_pair: Option<std::sync::Arc<LegacyCampaignCheck>>,
}

type CampaignCheck = dyn Fn(Scenario, PlayerId, &Squad) -> bool + Send + Sync;
type LegacyCampaignCheck = dyn Fn(Scenario, &Squad, &Squad) -> bool + Send + Sync;

impl fmt::Debug for SquadVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SquadVerifier")
    }
}

impl SquadVerifier {
    pub fn new(check: impl Fn(&Squad) -> bool + Send + Sync + 'static) -> Self {
        Self {
            cards: std::sync::Arc::new(check),
            campaign: None,
            legacy_campaign_pair: None,
        }
    }

    /// Dodatkowa kontrola gotowej listy właściwej strony w danej bitwie.
    pub fn with_campaign(
        mut self,
        check: impl Fn(Scenario, PlayerId, &Squad) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.campaign = Some(std::sync::Arc::new(check));
        self
    }

    /// Wyłącznie dla pełnej pary w historii. Nowe oferty zawsze podlegają
    /// bieżącej kontroli dla danego gracza.
    pub fn with_legacy_campaign_pair(
        mut self,
        check: impl Fn(Scenario, &Squad, &Squad) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.legacy_campaign_pair = Some(std::sync::Arc::new(check));
        self
    }

    fn check(&self, action: &Action) -> Result<(), ActionError> {
        if let Action::SpawnSquad { squad, .. } = action
            && !(self.cards)(squad)
        {
            return Err(ActionError::InvalidSquad);
        }
        Ok(())
    }

    fn history(&self, entries: &[LogEntry]) -> Result<(), String> {
        for entry in entries {
            self.check(&entry.action)
                .map_err(|e| format!("wpis {}: {e}", entry.seq))?;
        }
        Ok(())
    }
}

/// Konfiguracja sesji. [`SessionConfig::new`] daje wartości domyślne.
#[derive(Debug, Clone)]
pub struct SessionConfig {
    pub role: Role,
    /// Wybrana przez hosta lub wymagana przez gościa bitwa kampanii albo Blitzwing.
    pub campaign: Option<Scenario>,
    /// Tylko przy campaign == None. Dołączanie kodem przyjmuje wybór hosta,
    /// kolejka zwykłej gry ustawia false.
    pub accept_host_campaign: bool,
    pub reserved_guest: Option<crate::EndpointId>,
    pub relay: RelayChoice,
    pub bind: Option<SocketAddr>,
    /// Nazwa gracza w `Hello`.
    pub name: String,
    /// Klucz endpointu (patrz [`NetConfig::secret_key`]). `None`: losowy.
    pub secret_key: Option<[u8; 32]>,
    /// `data_hash` danych efektywnych. Gra idzie tylko przy równym skrócie po obu stronach;
    /// gość z innym dostaje [`SessionEvent::DataNeeded`]. Zera = bez paczki.
    pub data_hash: Digest,
    /// `data_hash` warstwy bazowej paczki (dla gościa: czy da się odtworzyć wersję hosta
    /// nakładką YASB). Zera = brak.
    pub base_hash: Digest,
    /// Commit YASB danych efektywnych (adres pobrania dla gościa). Zera = brak.
    pub yasb_sha: [u8; 20],
    /// Stan początkowy z zapisu. Host bez zapisu zaczyna nową partię (losowy `game_id`);
    /// gość bez zapisu czeka na migawkę od hosta.
    pub load: Option<SaveFile>,
    /// Autozapis `*.icesave` (migawka + log) po każdym zastosowanym wpisie.
    pub save_path: Option<PathBuf>,
    /// Plik `*.icesecret` z własnymi nonce i ziarnami (wczytywany przy starcie, jeśli jest).
    pub secrets_path: Option<PathBuf>,
    /// Gość: przyjmuj migawkę hosta bez pytania także wtedy, gdy zastępuje inny stan.
    /// `false`: zdarzenie [`SessionEvent::SnapshotOffered`] i decyzja przez
    /// [`Session::accept_snapshot`] / [`Session::decline_snapshot`].
    pub auto_accept_snapshot: bool,
    /// Automatyczne `RollContribute` dla rzutów przeciwnika i `RollReveal` dla własnych.
    pub auto_rolls: bool,
    /// Tylko jawnie uruchomione pozycje testowe. Peer nie może włączyć tego trybu.
    pub scripted: bool,
    pub squad_verifier: Option<SquadVerifier>,
}

impl SessionConfig {
    pub fn new(role: Role, name: impl Into<String>) -> Self {
        Self {
            role,
            campaign: None,
            accept_host_campaign: true,
            reserved_guest: None,
            relay: RelayChoice::Default,
            bind: None,
            name: name.into(),
            secret_key: None,
            data_hash: [0; 32],
            base_hash: [0; 32],
            yasb_sha: [0; 20],
            load: None,
            save_path: None,
            secrets_path: None,
            auto_accept_snapshot: false,
            auto_rolls: true,
            scripted: false,
            squad_verifier: None,
        }
    }
}

/// Błąd uruchomienia sesji.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionError(pub String);

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SessionError {}

/// Jak przebiegł resync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncKind {
    /// Stany były zgodne (pusty `LogTail`).
    UpToDate,
    /// Gość dostał brakujące wpisy (`entries` nowych wpisów).
    LogTail { entries: u32 },
    /// Gość dostał migawkę hosta.
    Snapshot,
}

/// Stan połączenia sesji.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    /// Bez połączenia (host: czeka na gościa; gość: łączy się albo jest wyłączony).
    Offline,
    /// Połączenie jest, gość czeka na `LogTail`/`Snapshot`.
    Syncing,
    /// Stany zgodne, akcje płyną.
    Live,
    /// Gość: host przysłał migawkę, która zastąpi inny stan; czeka na decyzję.
    AwaitingDecision,
    /// Inne dane kart niż u hosta. Gość: czeka na [`Session::set_data`] (po
    /// [`Session::data_unavailable`] bez połączenia). Host: gość jest połączony, ale gra
    /// z nim nie idzie, dopóki nie połączy się z wersją danych hosta.
    AwaitingData,
    /// Sieć zakończyła pracę (błąd krytyczny albo koniec).
    Stopped,
}

/// Zdarzenie sesji dla interfejsu.
#[derive(Debug, Clone)]
pub enum SessionEvent {
    /// Host: ticket do przekazania gościowi.
    Listening {
        ticket: Ticket,
    },
    /// Gość: próba połączenia.
    Connecting {
        attempt: u32,
    },
    Reconnecting {
        attempt: u32,
        delay: Duration,
    },
    Connected {
        peer: PeerInfo,
    },
    Disconnected {
        reason: String,
    },
    /// Resync zakończony; host: wysłał odpowiedź, gość: zastosował ją.
    Synced {
        seq: u64,
        how: SyncKind,
    },
    /// Wpis logu zastosowany u nas (własny albo cudzy), z wynikami reducera.
    Applied {
        entry: LogEntry,
        events: Vec<Event>,
    },
    /// Nasza akcja odrzucona (u hosta od razu, u gościa po `Reject`).
    Rejected {
        action: Action,
        error: ActionError,
    },
    /// Gość: migawka hosta czeka na decyzję (zastąpi bieżący stan).
    SnapshotOffered {
        game_id: GameId,
        seq: u64,
    },
    /// Gość: wpis od hosta nie pasuje do naszego stanu; poszła prośba o resync.
    Desync {
        error: String,
    },
    /// Gość: host gra na innej wersji danych kart. Aplikacja ma ją zdobyć (magazyn albo
    /// pobranie z YASB po `yasb_sha`) i wywołać [`Session::set_data`], a gdy się nie da,
    /// [`Session::data_unavailable`]. Raz na wersję (ponowne połączenia go nie powtarzają).
    DataNeeded {
        data_hash: Digest,
        base_hash: Digest,
        yasb_sha: [u8; 20],
    },
    /// Gość: wersji danych hosta nie da się zdobyć (po [`Session::data_unavailable`]); sesja
    /// jest bez połączenia. Powrót: `set_data` albo `set_online(true)` (nowe `DataNeeded`).
    DataUnavailable {
        data_hash: Digest,
        reason: String,
    },
    /// Wskazanie od peera (tylko od drugiej strony; własne echo rysuje aplikacja). `from` to
    /// zawsze druga strona połączenia, nie pole z ramki. Współrzędne przycięte do
    /// `POSE_LIMIT`; identyfikatory statków niesprawdzone (nieznane pomija aplikacja).
    Signal {
        from: PlayerId,
        signal: Signal,
    },
    Error(String),
    /// Gość: odmowa przyjęcia historii hosta. Automatyczne ponawianie jest wyłączone.
    HistoryRejected(String),
    /// Błąd kończący pracę sieci (niezgodna wersja protokołu, host ma innego gościa).
    Fatal(String),
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Offline,
    Syncing {
        conn: u64,
    },
    Live {
        conn: u64,
    },
    Deciding {
        conn: u64,
    },
    /// Połączenie z peerem o innym `data_hash`: żadnych ramek gry w żadną stronę.
    AwaitingData {
        conn: u64,
    },
    Stopped,
}

/// Migawka czekająca na decyzję gościa.
struct Offer {
    save: SaveFile,
    state: GameState,
}

/// Sesja gry jednego gracza (host albo gość).
pub struct Session {
    net: local::Transport,
    me: PlayerId,
    /// Własne wymagania pozostają takie same przy każdym połączeniu,
    /// również gdy za tym samym kodem host rozpocznie nową partię.
    requested_campaign: Option<Scenario>,
    accept_host_campaign: bool,
    name: String,
    /// Własna wersja danych (w `Hello` i w zapisie).
    data: DataVersion,
    /// Gość: wersja danych hosta, na którą czekamy.
    needed: Option<DataVersion>,
    /// Gość: `DataNeeded` dla `needed` już wysłane.
    need_notified: bool,
    /// Losowy numer tej instancji (w `Hello`).
    instance: u64,
    save_path: Option<PathBuf>,
    secrets_path: Option<PathBuf>,
    auto_accept_snapshot: bool,
    auto_rolls: bool,
    scripted: bool,
    /// Ulotna zgoda dla bieżącej pozycji, oddzielnie dla hosta i gościa.
    phase_ready: [bool; 2],
    manual: manual::Exchange,
    clock: MatchClock,
    /// Ostatni wybór hosta zostaje na czas rozłączenia, tylko w tej sesji.
    host_mat: Option<String>,
    squad_verifier: Option<SquadVerifier>,
    squads: squads::Exchange,
    support: support::Exchange,
    squad_nonce: Option<icewing_core::state::Secret32>,
    legacy_setup_until: u64,

    /// Migawka, od której zaczyna się `log` (początek partii albo wczytana migawka).
    base: GameState,
    base_hash: Digest,
    /// Wpisy od `base.seq + 1` do `state.seq`.
    log: Vec<LogEntry>,
    /// Niezmienny prefiks logu zakodowany do autozapisu i migawek.
    encoded_log: EncodedLog,
    state: GameState,
    secrets: Secrets,

    link: Link,
    events: Vec<SessionEvent>,
    ticket: Option<Ticket>,
    peer: Option<PeerInfo>,
    rtt: Option<Duration>,

    // Gość.
    /// Propozycje bez `Commit`/`Reject`, rosnąco po `pid`.
    outbox: VecDeque<(u64, Action)>,
    next_pid: u64,
    offer: Option<Offer>,

    // Host.
    /// `instance` gościa, którego dotyczy `last_pid`.
    guest_instance: Option<u64>,
    /// Ostatnia obsłużona propozycja gościa (0 = żadna).
    last_pid: u64,

    /// Wykonane automaty: (rzut, `true` = ujawnienie / `false` = wkład).
    auto_done: BTreeSet<(RollId, bool)>,

    /// Limity wskazań: wysłanych przez nas i przyjętych od peera.
    signal_out: RateLimit,
    signal_in: RateLimit,
}

/// Każdy zapis wciąż jest pełnym, atomowym plikiem. Nie klonujemy jednak
/// i nie serializujemy ponownie starszych wpisów przy każdym ruchu. Także
/// Undo wyłącznie dopisuje wpis. Zmiana historii w `adopt` zeruje bufor.
#[derive(Default)]
struct EncodedLog {
    count: usize,
    bytes: Vec<u8>,
}

impl EncodedLog {
    fn update(&mut self, log: &[LogEntry]) {
        for entry in &log[self.count..] {
            self.bytes = postcard::to_extend(entry, std::mem::take(&mut self.bytes))
                .expect("serializacja LogEntry");
        }
        self.count = log.len();
    }
}

const MATCH_TIME: Duration = Duration::from_secs(75 * 60);

fn valid_mat_id(id: &str) -> bool {
    (1..=96).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn clock_phase(st: &GameState) -> bool {
    use icewing_core::state::Phase;
    st.phase != Phase::Setup
        && (st.mission.scenario == Scenario::Blitzwing
            || st.round > 1
            || st.phase != Phase::Planning)
}

// A manual reversal can restore Setup or the first Planning phase. The game
// clock then stops running, but already played time survives a reload.
fn preserve_clock(st: &GameState, history: &[LogEntry]) -> bool {
    clock_phase(st)
        || history
            .iter()
            .any(|e| matches!(e.action, Action::ManualRevert { .. }))
}

/// Czas monotoniczny nie wchodzi do reduktora. Po wznowieniu decyduje zegar hosta.
#[derive(Default)]
struct MatchClock {
    planning_start: Option<(u16, u32)>,
    played: Duration,
    started: Option<Instant>,
    sent: Option<Instant>,
    paused: bool,
}

impl MatchClock {
    fn elapsed(&self) -> Duration {
        (self.played + self.started.map_or(Duration::ZERO, |t| t.elapsed())).min(MATCH_TIME)
    }

    fn set(&mut self, ms: u32) {
        self.played = Duration::from_millis(u64::from(ms)).min(MATCH_TIME);
        self.started = None;
        self.sent = None;
    }

    fn tick(&mut self, running: bool) -> bool {
        if running && self.elapsed() < MATCH_TIME {
            self.started.get_or_insert_with(Instant::now);
            false
        } else if self.started.is_some() {
            self.played = self.elapsed();
            self.started = None;
            self.sent = None;
            true
        } else {
            false
        }
    }
}

impl Session {
    /// Uruchamia sieć i sesję. Błąd: zły zapis, zły plik sekretów albo brak sieci.
    pub fn start(config: SessionConfig) -> Result<Session, SessionError> {
        let me = match config.role {
            Role::Host => PlayerId::Host,
            Role::Join(_) => PlayerId::Guest,
        };
        Self::open(config, me, None)
    }

    fn open(
        config: SessionConfig,
        me: PlayerId,
        local: Option<local::Transport>,
    ) -> Result<Session, SessionError> {
        if config.campaign.is_some_and(|battle| !battle.is_preset()) {
            return Err(SessionError("Unknown campaign battle.".into()));
        }
        // Plik gościa należy do zaproszenia i może jeszcze dotyczyć poprzedniej
        // partii. Dopiero Hello i odpowiedź na resync wskażą właściwą historię.
        if local.is_none()
            && me == PlayerId::Host
            && let Some(save) = &config.load
        {
            CampaignGuard {
                battle: config.campaign,
                verifier: config.squad_verifier.as_ref(),
            }
            .save(save)
            .map_err(SessionError)?;
        }
        let squad_nonce = config.load.as_ref().and_then(|save| save.squad_nonce);
        let legacy_setup_until = config
            .load
            .as_ref()
            .map_or(0, |save| save.legacy_setup_until);
        let mut clock = MatchClock::default();
        if let Some(save) = &config.load {
            clock.set(save.elapsed_ms);
            clock.planning_start = save.planning_start;
            clock.paused = save.clock_paused;
        }
        // Zachowujemy lokalną historię i sekrety gościa także wtedy, gdy musi
        // dopiero uzgodnić wersję danych z hostem. Weryfikacja kart przed
        // LogTail lub Snapshot nastąpi już na właściwym katalogu.
        let defer_cards = me == PlayerId::Guest
            && !config.scripted
            && config
                .load
                .as_ref()
                .is_some_and(|s| s.data_hash != config.data_hash);
        let (base, log, state) = match config.load {
            Some(save) => {
                let state = if config.scripted {
                    save.checked_restore()
                } else {
                    if !defer_cards && let Some(check) = &config.squad_verifier {
                        check
                            .history(&save.log_since_snapshot)
                            .map_err(SessionError)?;
                    }
                    save.checked_live_restore()
                }
                .map_err(SessionError)?;
                (save.snapshot, save.log_since_snapshot, state)
            }
            None => {
                let game_id = match me {
                    PlayerId::Host => GameId(random_bytes()),
                    PlayerId::Guest => GameId::default(),
                };
                let s = GameState::new(game_id);
                (s.clone(), Vec::new(), s)
            }
        };
        if !preserve_clock(&state, &log) {
            clock = MatchClock::default();
        }
        let loaded = match &config.secrets_path {
            Some(p) => match read(p) {
                Ok(bytes) => Some(
                    Secrets::from_bytes(&bytes)
                        .map_err(|e| SessionError(format!("{}: {e}", p.display())))?,
                ),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(SessionError(format!("odczyt {}: {e}", p.display()))),
            },
            None => None,
        };
        // Gość bez zapisu nie zna jeszcze `game_id`: sekrety z pliku zostają do migawki.
        let fresh_guest = me == PlayerId::Guest && state.seq == 0 && log.is_empty();
        let secrets = match loaded {
            Some(s) if s.game_id == state.game_id || fresh_guest => s,
            _ => Secrets::new(state.game_id),
        };

        let instance = u64::from_le_bytes(random_bytes());
        let data = DataVersion {
            data_hash: config.data_hash,
            base_hash: config.base_hash,
            yasb_sha: config.yasb_sha,
        };
        let base_hash = state_hash(&base);
        let current_hash = log.last().map_or(base_hash, |e| e.hash_after);
        let accept_host_campaign =
            me == PlayerId::Guest && config.campaign.is_none() && config.accept_host_campaign;
        let hello = make_hello(
            &config.name,
            &data,
            &state,
            current_hash,
            instance,
            config.campaign,
            accept_host_campaign,
        );
        let net = match local {
            Some(net) => net,
            None => local::Transport::Online(
                NetHandle::start(NetConfig {
                    role: config.role,
                    reserved_guest: config.reserved_guest,
                    relay: config.relay,
                    bind: config.bind,
                    secret_key: config.secret_key,
                    hello,
                })
                .map_err(|e| SessionError(format!("nie udało się uruchomić sieci: {e}")))?,
            ),
        };

        let mut s = Session {
            net,
            me,
            requested_campaign: config.campaign,
            accept_host_campaign,
            name: config.name,
            data,
            needed: None,
            need_notified: false,
            instance,
            save_path: config.save_path,
            secrets_path: config.secrets_path,
            auto_accept_snapshot: config.auto_accept_snapshot,
            auto_rolls: config.auto_rolls,
            scripted: config.scripted,
            phase_ready: [false; 2],
            manual: manual::Exchange::default(),
            clock,
            host_mat: None,
            squad_verifier: config.squad_verifier,
            squads: squads::Exchange::default(),
            support: support::Exchange::default(),
            squad_nonce,
            legacy_setup_until,
            base_hash,
            base,
            log,
            encoded_log: EncodedLog::default(),
            state,
            secrets,
            link: Link::Offline,
            events: Vec::new(),
            ticket: None,
            peer: None,
            rtt: None,
            outbox: VecDeque::new(),
            next_pid: 1,
            offer: None,
            guest_instance: None,
            last_pid: 0,
            auto_done: BTreeSet::new(),
            signal_out: RateLimit::new(SIGNAL_SEND_PER_SEC),
            signal_in: RateLimit::new(SIGNAL_RECV_PER_SEC),
        };
        s.restore_manual_receipt();
        if !fresh_guest && !defer_cards {
            s.autosave();
        }
        Ok(s)
    }

    // --- Odczyt ---------------------------------------------------------------------------

    pub fn state(&self) -> &GameState {
        &self.state
    }

    /// Skrót obliczony przez sekwencer lub zweryfikowany przy przyjęciu
    /// ostatniego wpisu. Przy rozjeździe `request_sync` liczy go na nowo.
    pub fn confirmed_hash(&self) -> Digest {
        self.log.last().map_or(self.base_hash, |e| e.hash_after)
    }

    /// Kim jesteśmy w partii (host = 0, gość = 1).
    pub fn me(&self) -> PlayerId {
        self.me
    }

    /// Bitwa online, u hosta od startu, u gościa od zgodnego Hello hosta.
    pub fn campaign(&self) -> Option<Scenario> {
        self.preset().filter(|s| s.is_campaign())
    }

    pub fn blitzwing(&self) -> bool {
        self.preset() == Some(Scenario::Blitzwing)
            || self.state.mission.scenario == Scenario::Blitzwing
    }

    fn preset(&self) -> Option<Scenario> {
        match self.me {
            PlayerId::Host => self.requested_campaign,
            PlayerId::Guest => self.peer.as_ref()?.hello.campaign,
        }
    }

    fn campaign_guard(&self) -> Option<CampaignGuard<'_>> {
        (matches!(self.net, local::Transport::Online(_))
            || self.preset() == Some(Scenario::Blitzwing))
        .then(|| CampaignGuard {
            battle: self.preset(),
            verifier: self.squad_verifier.as_ref(),
        })
    }

    /// Log od migawki `base` (wpisy `base.seq + 1 ..= state.seq`).
    pub fn log(&self) -> &[LogEntry] {
        &self.log
    }

    /// Zawartość autozapisu: migawka, log od niej i bieżący `data_hash`.
    pub fn save_file(&self) -> SaveFile {
        let mut save =
            SaveFile::new(self.base.clone(), self.log.clone()).with_data_hash(self.data.data_hash);
        save.elapsed_ms = self.clock.elapsed().as_millis() as u32;
        save.clock_paused = self.clock.paused;
        save.planning_start = self.clock.planning_start;
        save.legacy_setup_until = self.legacy_setup_until;
        save.squad_nonce = self.squad_nonce;
        save
    }

    fn save_bytes(&mut self) -> Vec<u8> {
        self.encoded_log.update(&self.log);
        // Układ SaveFile w postcard. Vec to długość i kolejne elementy,
        // bez separatorów. Przy zmianie długości zmienia się też jej varint.
        let mut bytes = postcard::to_extend(
            &(SAVE_FORMAT, self.data.data_hash, &self.base, self.log.len()),
            Vec::with_capacity(self.encoded_log.bytes.len() + 512),
        )
        .expect("nagłówek SaveFile");
        bytes.extend_from_slice(&self.encoded_log.bytes);
        postcard::to_extend(
            &(
                self.clock.elapsed().as_millis() as u32,
                self.clock.paused,
                self.legacy_setup_until,
                self.squad_nonce,
                self.clock.planning_start,
            ),
            bytes,
        )
        .expect("metadane SaveFile")
    }

    pub fn match_time_left(&self) -> Duration {
        let limit = if self.blitzwing() {
            Duration::from_secs(900)
        } else {
            MATCH_TIME
        };
        limit.saturating_sub(self.clock.elapsed())
    }

    fn blitz_planning(&self) -> bool {
        self.state.mission.scenario == Scenario::Blitzwing
            && self.state.phase == icewing_core::state::Phase::Planning
    }

    pub fn planning_time_left(&self) -> Option<Duration> {
        if !self.blitz_planning() {
            return None;
        }
        let elapsed = self.clock.elapsed();
        let start = self
            .clock
            .planning_start
            .filter(|(round, _)| *round == self.state.round)
            .map_or(elapsed, |(_, ms)| {
                Duration::from_millis(u64::from(ms)).min(elapsed)
            });
        Some(Duration::from_secs(60).saturating_sub(elapsed - start))
    }

    pub fn clock_started(&self) -> bool {
        clock_phase(&self.state)
    }

    pub fn clock_paused(&self) -> bool {
        self.clock.paused
    }

    pub fn can_pause_clock(&self) -> bool {
        self.is_live()
            && !self.awaiting_support()
            && self.clock_started()
            && !self.state.mission.finished()
            && !self.match_time_left().is_zero()
    }

    /// Obaj gracze mogą wstrzymać i wznowić odliczanie. Czas zatwierdza host.
    pub fn pause_clock(&mut self, paused: bool) {
        let Link::Live { conn } = self.link else {
            return;
        };
        if !self.can_pause_clock() || paused == self.clock.paused {
            return;
        }
        if self.me == PlayerId::Guest {
            self.net.send(NetCommand::SendOn {
                conn,
                frame: Frame::PauseClock { paused },
            });
        } else {
            self.clock.paused = paused;
            self.clock.sent = None;
            self.tick_clock();
            self.autosave();
        }
    }

    fn tick_clock(&mut self) {
        if self.blitz_planning()
            && self
                .clock
                .planning_start
                .is_none_or(|(round, _)| round != self.state.round)
        {
            self.clock.planning_start =
                Some((self.state.round, self.clock.elapsed().as_millis() as u32));
            self.clock.sent = None;
        }
        let running = self.is_live()
            && !self.awaiting_support()
            && self.clock_started()
            && !self.clock.paused
            && !self.state.mission.finished()
            && !self.match_time_left().is_zero();
        let stopped = self.clock.tick(running);
        if self.me != PlayerId::Host {
            return;
        }
        let periodic = self
            .clock
            .sent
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(15));
        if let Link::Live { conn } = self.link
            && (stopped
                || (self.clock_started() && self.clock.sent.is_none())
                || (running && periodic))
        {
            let frame = Frame::MatchClock {
                elapsed_ms: self.clock.elapsed().as_millis() as u32,
                planning_start: self.clock.planning_start,
                paused: self.clock.paused,
            };
            self.net.send(NetCommand::SendOn { conn, frame });
            self.clock.sent = Some(Instant::now());
        }
        if stopped || (running && periodic && self.clock.started.is_some()) {
            self.autosave();
        }
    }

    /// Host podaje nazwę wyświetlanej maty. Wysyłamy tylko zmianę lub ponowną synchronizację.
    pub fn set_host_mat(&mut self, id: &str) {
        if self.me != PlayerId::Host || self.host_mat.as_deref() == Some(id) || !valid_mat_id(id) {
            return;
        }
        self.host_mat = Some(id.to_owned());
        self.send_host_mat();
    }

    fn send_host_mat(&self) {
        if let Link::Live { conn } = self.link
            && let Some(id) = &self.host_mat
        {
            self.net.send(NetCommand::SendOn {
                conn,
                frame: Frame::HostMat(id.clone()),
            });
        }
    }

    /// Ostatnia publiczna nazwa maty wspólna dla graczy i obserwatora.
    pub fn host_mat(&self) -> Option<&str> {
        self.host_mat.as_deref()
    }

    /// Tylko dla gościa. Klient wyszukuje tę nazwę w swoim katalogu mat.
    pub fn remote_mat(&self) -> Option<&str> {
        self.host_mat().filter(|_| self.me == PlayerId::Guest)
    }

    pub fn link_state(&self) -> LinkState {
        match self.link {
            Link::Stopped => LinkState::Stopped,
            _ if self.needed.is_some() => LinkState::AwaitingData,
            Link::Offline => LinkState::Offline,
            Link::Syncing { .. } => LinkState::Syncing,
            Link::Live { .. } => LinkState::Live,
            Link::Deciding { .. } => LinkState::AwaitingDecision,
            Link::AwaitingData { .. } => LinkState::AwaitingData,
        }
    }

    /// Własna wersja danych kart (z konfiguracji albo z ostatniego [`Session::set_data`]).
    pub fn data_version(&self) -> DataVersion {
        self.data
    }

    /// Gość: wersja danych hosta, na którą sesja czeka (po `DataNeeded`).
    pub fn needed_data(&self) -> Option<DataVersion> {
        self.needed
    }

    /// Połączenie jest i stany są zgodne.
    pub fn is_live(&self) -> bool {
        matches!(self.link, Link::Live { .. })
    }

    /// Gość: liczba propozycji czekających na `Commit`/`Reject` (u hosta zawsze 0).
    pub fn pending_proposals(&self) -> usize {
        self.outbox.len() + usize::from(self.me == PlayerId::Guest && self.squads.submitted())
    }

    /// Host: ticket (po zdarzeniu `Listening`).
    pub fn ticket(&self) -> Option<&Ticket> {
        self.ticket.as_ref()
    }

    /// Dane peera z ostatniego połączenia.
    pub fn peer(&self) -> Option<&PeerInfo> {
        self.peer.as_ref()
    }

    /// Ostatni pomiar czasu obiegu pulsu.
    pub fn rtt(&self) -> Option<Duration> {
        self.rtt
    }

    /// Własne sekrety (tylko do odczytu; zmieniają je `roll`, `commit_dial`).
    pub fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    // --- Akcje ----------------------------------------------------------------------------

    /// W trybie skryptu wolno przygotować sztuczną pozycję do testu.
    /// Wyłączenie tej flagi przywraca pełną kontrolę bez restartu sesji.
    pub fn set_scripted(&mut self, scripted: bool) {
        if self.scripted != scripted {
            self.reset_manual_connection();
            self.support = support::Exchange::default();
        }
        self.scripted = scripted;
    }

    /// Czy obowiązują reguły partii (również podczas chwilowej utraty połączenia).
    pub fn is_live_game(&self) -> bool {
        !self.scripted
    }

    fn validate_intent(&self, actor: PlayerId, action: &Action) -> Result<(), ActionError> {
        // Zgody są przejściowe. Podczas odtwarzania LogTail nie są już dostępne.
        if !matches!(self.link, Link::Syncing { .. }) && self.blocked_by_support(action) {
            return Err(RuleError::SupportRequired.into());
        }
        if self.is_live_game()
            && !matches!(self.link, Link::Syncing { .. })
            && self.state.phase == icewing_core::state::Phase::Planning
            && matches!(
                action,
                Action::RollCommit {
                    spec: RollSpec::FirstPlayer,
                    ..
                }
            )
            && (actor != PlayerId::Host || self.phase_ready != [true; 2])
        {
            return Err(RuleError::UseNextPhase.into());
        }
        self.validate_at(&self.state, actor, action)
    }

    fn validate_at(
        &self,
        state: &GameState,
        actor: PlayerId,
        action: &Action,
    ) -> Result<(), ActionError> {
        if let Some(guard) = self.campaign_guard() {
            guard.action(actor, action)?;
        }
        if self.is_live_game() {
            let intent = if *action == Action::FinishTimedRound {
                &Action::NextPhase
            } else {
                action
            };
            validate_live(state, actor, intent)?;
            if let Some(check) = &self.squad_verifier {
                check.check(action)?;
            }
        }
        Ok(())
    }

    fn sequence(
        &mut self,
        actor: PlayerId,
        action: Action,
    ) -> Result<(LogEntry, Vec<Event>), ActionError> {
        self.validate_intent(actor, &action)?;
        execute(&mut self.state, actor, action)
    }

    fn receive_entry(&mut self, entry: &LogEntry) -> Result<Vec<Event>, ReplayError> {
        self.validate_intent(entry.actor, &entry.action)
            .map_err(|error| ReplayError::Rejected {
                seq: entry.seq,
                error,
            })?;
        apply_entry(&mut self.state, entry)
    }

    /// Proponuje akcję. Host stosuje ją od razu, gość wysyła do hosta (albo kolejkuje do
    /// połączenia). Wynik przychodzi jako `Applied` albo `Rejected` z [`Session::poll`].
    pub fn propose(&mut self, action: Action) {
        if action == Action::FinishTimedRound {
            return;
        }
        if self.blocked_by_support(&action) {
            self.emit(SessionEvent::Rejected {
                action,
                error: RuleError::SupportRequired.into(),
            });
            return;
        }
        if self.blocked_by_manual(&action) {
            self.emit(SessionEvent::Rejected {
                action,
                error: RuleError::ManualEdit.into(),
            });
            return;
        }
        if self.private_setup() && matches!(action, Action::SpawnSquad { .. }) {
            self.stage_squad(action);
            return;
        }
        if action == Action::NextPhase && self.is_live_game() {
            self.confirm_phase();
            return;
        }
        let action = if action == Action::NextPhase && self.timed_finish() {
            Action::FinishTimedRound
        } else {
            action
        };
        self.submit(action);
        self.automate();
    }

    pub fn phase_ready(&self, player: PlayerId) -> bool {
        self.phase_ready[usize::from(player.index())]
    }

    // Czat nie cofa zgody. Ruch, cofnięcie i każda zmiana fazy mają nowy numer.
    fn position_seq(&self) -> u64 {
        self.log
            .iter()
            .rev()
            .find(|e| !matches!(e.action, Action::Chat { .. }))
            .map_or(self.base.seq, |e| e.seq)
    }

    /// Obie zgody w Planning uruchamiają rzut, dopiero po nim do logu trafia NextPhase.
    pub fn can_confirm_phase(&self) -> Result<(), RuleError> {
        if self.awaiting_support() {
            return Err(RuleError::SupportRequired);
        }
        if self.manual().is_some() {
            return Err(RuleError::ManualEdit);
        }
        if self.is_live_game()
            && let Some(ship) = icewing_core::rules::action_required(&self.state)
        {
            return Err(RuleError::ActionRequired { ship });
        }
        match icewing_core::rules::validate(&self.state, self.me, &Action::NextPhase) {
            Err(RuleError::FirstPlayerMissing)
                if self.is_live_game()
                    && self.state.phase == icewing_core::state::Phase::Planning
                    && self.state.rolls.is_empty() =>
            {
                Ok(())
            }
            result => result,
        }
    }

    fn confirm_phase(&mut self) {
        let next = Action::NextPhase;
        let check = self
            .validate_intent(self.me, &next)
            .and_then(|()| self.can_confirm_phase().map_err(Into::into));
        if let Err(error) = check {
            self.emit(SessionEvent::Rejected {
                action: next,
                error,
            });
            return;
        }
        let Link::Live { conn } = self.link else {
            return;
        };
        if self.phase_ready(self.me) || !self.outbox.is_empty() {
            return;
        }
        let frame = Frame::PhaseReady {
            seq: self.position_seq(),
            cycle: self.manual.cycle,
        };
        self.net.send(NetCommand::SendOn { conn, frame });
        self.record_ready(self.me);
        self.automate();
    }

    fn record_ready(&mut self, player: PlayerId) {
        self.phase_ready[usize::from(player.index())] = true;
        if self.me != PlayerId::Host || self.phase_ready != [true; 2] {
            return;
        }
        if self.state.phase == icewing_core::state::Phase::Planning
            && self.state.first_player.is_none()
            && self.state.rolls.is_empty()
            && self.can_confirm_phase().is_ok()
        {
            self.roll(RollSpec::FirstPlayer);
            return;
        }
        self.finish_phase(player);
    }

    pub fn timed_finish(&self) -> bool {
        self.clock_started()
            && self.match_time_left().is_zero()
            && icewing_core::rules::mission::timed_result(&self.state).is_some()
    }

    fn finish_phase(&mut self, player: PlayerId) {
        self.phase_ready = [false; 2];
        let action = if self.timed_finish() {
            Action::FinishTimedRound
        } else {
            Action::NextPhase
        };
        match self.sequence(player, action) {
            Ok((entry, events)) => self.host_commit(entry, events, None),
            Err(error) => {
                if let Link::Live { conn } = self.link {
                    let frame = Frame::PhaseRejected(error);
                    self.net.send(NetCommand::SendOn { conn, frame });
                }
                self.emit(SessionEvent::Rejected {
                    action: Action::NextPhase,
                    error,
                });
            }
        }
    }

    /// Rzut: losuje `seed_a`, zapisuje go w `*.icesecret` (przed wysłaniem) i proponuje
    /// `RollCommit`. Wkład przeciwnika i ujawnienie idą automatycznie (`auto_rolls`).
    pub fn roll(&mut self, spec: RollSpec) {
        if self.manual().is_some() || self.awaiting_support() {
            return;
        }
        let action = self.secrets.commit_roll(spec, random_bytes());
        self.save_secrets();
        self.propose(action);
    }

    /// Wspólna dla GUI i CLI odpowiedź na aktualny wybór. Po wznowieniu
    /// musi zgadzać się identyfikator gry, gracz, klucz karty i nonce.
    pub fn reveal_card_input(&self) -> Option<icewing_core::action::AbilityInput> {
        use icewing_core::action::AbilityInput as Input;
        use icewing_core::rules::ability::Wait;
        use icewing_core::rules::cards::SpecialId;
        let st = self.state();
        let f = st.abilities.runs.last()?;
        if let Some((who, Wait::Illicit { reveal: true })) = &f.wait {
            if *who != self.me() || self.secrets().game_id != st.game_id {
                return None;
            }
            let digest = st.abilities.illicit.get(&f.src.ship)?;
            let (xws, nonce) = self.secrets().conditions.get(digest)?;
            return (icewing_core::rules::cards::secret_commit(xws, nonce) == *digest).then(|| {
                Input::Reveal {
                    xws: xws.clone(),
                    nonce: *nonce,
                }
            });
        }
        let (
            who,
            Wait::Special {
                id: SpecialId::ZamWesellReveal,
                ship,
                data,
            },
        ) = st.abilities.runs.last()?.wait.as_ref()?
        else {
            return None;
        };
        if *who != self.me() {
            return None;
        }
        let c = st.ship(*ship)?.conditions.iter().find(|c| c.id == *data)?;
        let (xws, nonce) = self.secrets().condition(st.game_id, self.me(), c)?;
        Some(Input::Reveal {
            xws: xws.into(),
            nonce,
        })
    }

    /// Tożsamość zakrytej karty zostaje lokalnie aż do odkrycia.
    pub fn commit_condition(&mut self, xws: &str) -> bool {
        if self.manual().is_some() || self.awaiting_support() {
            return false;
        }
        use icewing_core::rules::{
            ability::Wait,
            cards::{SpecialId, ZAM_WESELL_SECRETS},
        };
        let Some(f) = self.state.abilities.runs.last() else {
            return false;
        };
        let Some((who, wait)) = &f.wait else {
            return false;
        };
        if *who != self.me()
            || !match wait {
                Wait::Special {
                    id: SpecialId::ZamWesellSecretCondition,
                    ..
                } => ZAM_WESELL_SECRETS.contains(&xws),
                Wait::Illicit { reveal: false } => {
                    icewing_core::rules::ability::illicit_options(&self.state, f.src.ship)
                        .any(|o| o.card.xws == xws)
                }
                _ => false,
            }
        {
            return false;
        }
        let nonce = random_bytes();
        let digest = icewing_core::rules::cards::secret_commit(xws, &nonce);
        self.secrets
            .conditions
            .insert(digest, (xws.to_owned(), nonce));
        if !self.save_secrets() {
            self.secrets.conditions.remove(&digest);
            return false;
        }
        self.propose(Action::AbilityInput {
            input: icewing_core::action::AbilityInput::Commit(digest),
        });
        true
    }

    /// Zakrycie tarczy: losuje nonce, zapisuje sekret i proponuje `DialCommit`.
    pub fn commit_dial(&mut self, ship: ObjectId, maneuver: Maneuver) {
        if self.manual().is_some() || self.awaiting_support() {
            return;
        }
        let action = self.secrets.commit_dial(ship, maneuver, random_bytes());
        self.save_secrets();
        self.propose(action);
    }

    /// Odsłonięcie tarczy z własnego sekretu. `false`: brak zakrytej tarczy albo sekretu.
    pub fn reveal_dial(&mut self, ship: ObjectId) -> bool {
        if self.manual().is_some() || self.awaiting_support() {
            return false;
        }
        match self.secrets.reveal_dial(&self.state, ship) {
            Some(a) => {
                self.propose(a);
                true
            }
            None => false,
        }
    }

    /// Wskazanie przeciwnikowi (ulotne, poza logiem). Wysyła tylko w [`LinkState::Live`] i
    /// najwyżej [`SIGNAL_SEND_PER_SEC`] na sekundę; inaczej porzuca po cichu (bez kolejki i
    /// bez ponawiania po połączeniu). Nie zmienia stanu ani zapisu i nie daje zdarzenia: echo
    /// lokalne rysuje aplikacja.
    pub fn signal(&mut self, s: Signal) {
        let Link::Live { conn } = self.link else {
            return;
        };
        if self.needed.is_some() || !self.signal_out.allow(Instant::now()) {
            return;
        }
        let frame = Frame::Signal(s);
        self.net.send(NetCommand::SendOn { conn, frame });
    }

    /// Gość: przyjmuje migawkę z `SnapshotOffered` i prosi hosta o dalszy ciąg logu.
    pub fn accept_snapshot(&mut self) {
        let Link::Deciding { conn } = self.link else {
            return;
        };
        let Some(offer) = self.offer.take() else {
            return;
        };
        self.adopt(offer.save, offer.state);
        // Zachowaj przyjęty stan nawet przy zerwaniu przed odpowiedzią na SyncRequest.
        self.after_change();
        // W czasie decyzji host mógł iść dalej; pominięte `Commit` przyjdą w `LogTail`.
        self.request_sync(conn);
    }

    /// Gość: odrzuca migawkę i przechodzi w tryb bez połączenia (powrót: `set_online(true)`).
    pub fn decline_snapshot(&mut self) {
        if matches!(self.link, Link::Deciding { .. }) {
            self.offer = None;
            self.link = Link::Offline;
            self.net.send(NetCommand::SetOnline(false));
        }
    }

    /// `false`: rozłącz i nie łącz się (gość) / nie przyjmuj gościa (host). `true`: wróć.
    pub fn set_online(&mut self, online: bool) {
        self.net.send(NetCommand::SetOnline(online));
    }

    /// Gość: od teraz gramy na danej wersji danych (aplikacja ją wczytała, zwykle po
    /// `DataNeeded`). Sesja łączy się od nowa z nowym `Hello`; zgodny `data_hash` daje
    /// zwykły resync. Host ustala wersję przy starcie i jej nie zmienia (tu: bez skutku).
    pub fn set_data(&mut self, data_hash: Digest, base_hash: Digest, yasb_sha: [u8; 20]) {
        self.set_verified_data(
            DataVersion {
                data_hash,
                base_hash,
                yasb_sha,
            },
            None,
        );
    }

    /// Nowa wersja danych i jej kontrola zaczynają obowiązywać jednocześnie.
    pub fn set_verified_data(&mut self, version: DataVersion, verifier: Option<SquadVerifier>) {
        if self.me != PlayerId::Guest || self.link == Link::Stopped {
            return;
        }
        let same = version.data_hash == self.data.data_hash;
        if !same {
            self.squads = squads::Exchange::default();
        }
        self.data = version;
        self.squad_verifier = verifier;
        self.needed = None;
        self.need_notified = false;
        let hello = self.hello();
        // Transport sam zamyka połączenie, gdy zmienia się `data_hash` w `Hello`.
        self.net.send(NetCommand::SetHello(hello));
        if same && let Link::AwaitingData { .. } = self.link {
            // Bez zmiany skrótu połączenie z niezgodną wersją by zostało: wymuś nowe.
            self.net.send(NetCommand::Disconnect);
        }
        self.net.send(NetCommand::SetOnline(true));
    }

    /// Gość: wersji danych hosta nie da się zdobyć. Sesja rozłącza się i emituje
    /// [`SessionEvent::DataUnavailable`] z powodem (do pokazania graczowi).
    pub fn data_unavailable(&mut self, reason: impl Into<String>) {
        let Some(need) = self.needed else {
            return;
        };
        if self.link == Link::Stopped {
            return;
        }
        self.need_notified = false;
        self.link = Link::Offline;
        self.net.send(NetCommand::SetOnline(false));
        self.emit(SessionEvent::DataUnavailable {
            data_hash: need.data_hash,
            reason: reason.into(),
        });
    }

    // --- Pętla zdarzeń --------------------------------------------------------------------

    /// Przetwarza zdarzenia sieci (bez czekania) i zwraca zdarzenia sesji.
    pub fn poll(&mut self) -> Vec<SessionEvent> {
        while let Some(ev) = self.net.try_recv() {
            self.on_net(ev);
        }
        // Use the ordinary sequenced action once both sets of obstacles arrived.
        if self.me == PlayerId::Host
            && self.requested_campaign == Some(Scenario::Blitzwing)
            && self.is_live()
            && self.state.phase == icewing_core::state::Phase::Setup
            && self.state.mission.scenario == Scenario::Manual
            && self.state.obstacles.tokens.len() == 6
            && self.state.squads_ready()
            && !self.awaiting_support()
            && self.manual().is_none()
            && !self.manual_pending()
        {
            self.propose(Action::SetScenario {
                scenario: Scenario::Blitzwing,
            });
        }
        self.tick_clock();
        std::mem::take(&mut self.events)
    }

    /// Jak [`Session::poll`], ale czeka na pierwsze zdarzenie najwyżej `timeout` (CLI, testy).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn poll_timeout(&mut self, timeout: Duration) -> Vec<SessionEvent> {
        if self.events.is_empty()
            && let Some(ev) = self.net.recv_timeout(timeout)
        {
            self.on_net(ev);
        }
        self.poll()
    }

    fn on_net(&mut self, ev: NetEvent) {
        match ev {
            NetEvent::Listening { ticket } => {
                self.ticket = Some(ticket.clone());
                self.emit(SessionEvent::Listening { ticket });
            }
            NetEvent::Connecting { attempt } => self.emit(SessionEvent::Connecting { attempt }),
            NetEvent::Reconnecting { attempt, delay } => {
                self.emit(SessionEvent::Reconnecting { attempt, delay })
            }
            NetEvent::Connected { conn, peer } => {
                self.reset_manual_connection();
                if self.link == Link::Stopped {
                    return;
                }
                if self
                    .peer()
                    .is_some_and(|p| p.hello.instance != peer.hello.instance)
                {
                    self.support = support::Exchange::default();
                    self.auto_done.clear();
                }
                self.peer = Some(peer.clone());
                self.emit(SessionEvent::Connected { peer: peer.clone() });
                let h = &peer.hello;
                let same_data = h.data_hash == self.data.data_hash;
                match self.me {
                    PlayerId::Host => {
                        if self.guest_instance != Some(h.instance) {
                            // Nowa instancja gościa numeruje propozycje od 1.
                            self.guest_instance = Some(h.instance);
                            self.last_pid = 0;
                        }
                        if same_data {
                            self.answer_sync(conn, h.game_id, h.seq, h.state_hash);
                        } else {
                            // Gość połączy się ponownie z naszą wersją; do tego czasu nic.
                            self.link = Link::AwaitingData { conn };
                        }
                    }
                    PlayerId::Guest if same_data => {
                        self.needed = None;
                        self.need_notified = false;
                        self.link = Link::Syncing { conn };
                    }
                    PlayerId::Guest => {
                        let theirs = DataVersion {
                            data_hash: h.data_hash,
                            base_hash: h.base_hash,
                            yasb_sha: h.yasb_sha,
                        };
                        self.link = Link::AwaitingData { conn };
                        if !self.need_notified || self.needed != Some(theirs) {
                            self.needed = Some(theirs);
                            self.need_notified = true;
                            self.emit(SessionEvent::DataNeeded {
                                data_hash: theirs.data_hash,
                                base_hash: theirs.base_hash,
                                yasb_sha: theirs.yasb_sha,
                            });
                        }
                    }
                }
            }
            NetEvent::Disconnected { reason } => {
                self.reset_manual_connection();
                self.reset_squad_offer();
                if self.link != Link::Stopped {
                    self.link = Link::Offline;
                }
                // Po powrocie host i tak przyśle świeżą odpowiedź.
                self.offer = None;
                self.emit(SessionEvent::Disconnected { reason });
            }
            // Wskazanie nie zmienia stanu, więc i automatów nie rusza.
            NetEvent::Frame(Frame::Signal(s)) => self.on_signal(s),
            NetEvent::Frame(Frame::HostMat(id)) => {
                if self.me == PlayerId::Guest && self.is_live() && valid_mat_id(&id) {
                    self.host_mat = Some(id);
                }
            }
            NetEvent::Frame(frame) => {
                self.on_frame(frame);
                self.automate();
            }
            NetEvent::Rtt(rtt) => self.rtt = Some(rtt),
            NetEvent::Error(e) => self.emit(SessionEvent::Error(e)),
            NetEvent::Fatal(e) => {
                self.reset_manual_connection();
                self.link = Link::Stopped;
                self.emit(SessionEvent::Fatal(e));
            }
            NetEvent::Stopped => {
                self.reset_manual_connection();
                self.link = Link::Stopped;
                self.emit(SessionEvent::Stopped);
            }
        }
    }

    fn on_frame(&mut self, frame: Frame) {
        match (self.me, frame) {
            (_, Frame::Manual(msg)) => self.receive_manual(*msg),
            (_, Frame::Support(msg)) => self.receive_support(*msg),
            (PlayerId::Guest, Frame::SquadReady { commitment }) => self.squad_ready(commitment),
            (PlayerId::Host, Frame::SubmitSquad { commitment, squad }) => {
                self.host_squads(commitment, *squad)
            }
            (PlayerId::Guest, Frame::Squads { nonce, entries }) => {
                self.guest_squads(nonce, *entries)
            }
            (PlayerId::Guest, Frame::SquadRejected(error)) => self.squad_rejected(error),
            (PlayerId::Host, Frame::PauseClock { paused }) => self.pause_clock(paused),
            (
                PlayerId::Guest,
                Frame::MatchClock {
                    elapsed_ms,
                    paused,
                    planning_start,
                },
            ) => {
                if self.is_live() {
                    let changed = paused != self.clock.paused;
                    self.clock.set(elapsed_ms);
                    self.clock.planning_start = planning_start;
                    self.clock.paused = paused;
                    if changed {
                        self.autosave();
                    }
                }
            }
            (_, Frame::PhaseReady { seq, cycle }) => {
                if self.is_live_game()
                    && self.is_live()
                    && !self.awaiting_support()
                    && self.manual().is_none()
                    && cycle == self.manual.cycle
                    && seq == self.position_seq()
                {
                    self.record_ready(self.me.opponent());
                }
            }
            (PlayerId::Guest, Frame::PhaseRejected(error)) => {
                self.phase_ready = [false; 2];
                self.emit(SessionEvent::Rejected {
                    action: Action::NextPhase,
                    error,
                });
            }
            // Gość z inną wersją danych nie wysyła propozycji; gdyby wysłał, to bez skutku.
            (PlayerId::Host, Frame::Propose { .. })
                if matches!(self.link, Link::AwaitingData { .. }) => {}
            (PlayerId::Host, Frame::Propose { pid, action }) => self.host_propose(pid, action),
            (
                PlayerId::Host,
                Frame::SyncRequest {
                    game_id,
                    seq,
                    state_hash,
                },
            ) => {
                if let Link::Live { conn } | Link::Syncing { conn } = self.link {
                    self.answer_sync(conn, game_id, seq, state_hash);
                }
            }
            (PlayerId::Guest, Frame::Commit { entry, ack }) => self.guest_commit(entry, ack),
            (PlayerId::Guest, Frame::Reject { pid, error }) => {
                if let Some(i) = self.outbox.iter().position(|(p, _)| *p == pid) {
                    let (_, action) = self.outbox.remove(i).expect("indeks z position");
                    self.emit(SessionEvent::Rejected { action, error });
                }
            }
            (
                PlayerId::Guest,
                Frame::LogTail {
                    from_seq,
                    entries,
                    last_pid,
                },
            ) => self.guest_tail(from_seq, entries, last_pid),
            (PlayerId::Guest, Frame::Snapshot { save, last_pid }) => {
                self.guest_snapshot(&save, last_pid)
            }
            (_, Frame::Text(t)) => debug!(%t, "ramka Text pominięta"),
            (who, other) => self.emit(SessionEvent::Error(format!(
                "ramka niezgodna z rolą {who:?}: {}",
                frame_name(&other)
            ))),
        }
    }

    /// Wskazanie od peera: tylko w `Live` (gość w resync, w decyzji o migawce i przy innej
    /// wersji danych je pomija) i w limicie [`SIGNAL_RECV_PER_SEC`].
    fn on_signal(&mut self, s: Signal) {
        if !matches!(self.link, Link::Live { .. }) || self.needed.is_some() {
            debug!(?s, "wskazanie poza Live pominięte");
            return;
        }
        if !self.signal_in.allow(Instant::now()) {
            debug!(?s, "wskazanie ponad limit pominięte");
            return;
        }
        self.emit(SessionEvent::Signal {
            from: self.me.opponent(),
            signal: s.clamped(),
        });
    }

    // --- Host -----------------------------------------------------------------------------

    /// Odpowiedź na resync: `LogTail`, gdy gość ma zgodny początek naszej historii,
    /// inaczej `Snapshot` (inna partia, inny hash albo gość z przodu).
    fn answer_sync(&mut self, conn: u64, game_id: GameId, seq: u64, hash: Digest) {
        self.reset_manual_connection();
        self.clock.sent = None;
        // Migawka przenosi również granicę starszych reguł i nonce. Jeśli
        // zabrakło odpowiedzi Squads, gość sprawdzi oba wpisy przed przyjęciem.
        let consistent = game_id == self.state.game_id
            && seq >= self.legacy_setup_until
            && !(self.squad_nonce.is_some()
                && self
                    .log
                    .iter()
                    .rev()
                    .take_while(|e| e.seq > seq)
                    .any(|e| matches!(e.action, Action::SpawnSquad { .. })))
            && self.hash_at(seq) == Some(hash);
        let (frame, how) = if consistent {
            let start = usize::try_from(seq - self.base.seq).expect("seq w zakresie logu");
            let entries = self.log[start..].to_vec();
            let how = match entries.len() {
                0 => SyncKind::UpToDate,
                n => SyncKind::LogTail {
                    entries: u32::try_from(n).unwrap_or(u32::MAX),
                },
            };
            let frame = Frame::LogTail {
                from_seq: seq + 1,
                entries,
                last_pid: self.last_pid,
            };
            (frame, how)
        } else {
            let frame = Frame::Snapshot {
                save: self.save_bytes(),
                last_pid: self.last_pid,
            };
            (frame, SyncKind::Snapshot)
        };
        self.net.send(NetCommand::SendOn { conn, frame });
        // Kolejne `Commit` idą tym samym strumieniem za odpowiedzią, więc gość jest zgodny.
        self.link = Link::Live { conn };
        self.send_host_mat();
        self.send_squad_offer();
        self.sync_support();
        self.emit(SessionEvent::Synced {
            seq: self.state.seq,
            how,
        });
    }

    fn host_propose(&mut self, pid: u64, action: Action) {
        if pid <= self.last_pid {
            // Powtórka po ponownym połączeniu: już obsłużona.
            return;
        }
        self.last_pid = pid;
        // Propozycja starego typu nie może ominąć zgody gospodarza.
        let result = if self.blocked_by_manual(&action) {
            Err(RuleError::ManualEdit.into())
        } else if self.private_setup() && matches!(action, Action::SpawnSquad { .. }) {
            Err(icewing_core::rules::RuleError::SquadsRequired.into())
        } else if self.is_live_game()
            && matches!(action, Action::NextPhase | Action::FinishTimedRound)
        {
            Err(icewing_core::rules::RuleError::UseNextPhase.into())
        } else {
            self.sequence(PlayerId::Guest, action)
        };
        match result {
            Ok((entry, events)) => self.host_commit(entry, events, Some(pid)),
            Err(error) => {
                if let Link::Live { conn } = self.link {
                    let frame = Frame::Reject { pid, error };
                    self.net.send(NetCommand::SendOn { conn, frame });
                }
            }
        }
    }

    // Rzut o pierwszeństwo należy do potwierdzonego przejścia. Zgody
    // przetrwają tylko jego trzy wpisy oraz wiadomości czatu.
    fn update_ready(&mut self, action: &Action) -> bool {
        if self.phase_ready == [true; 2]
            && self.state.phase == icewing_core::state::Phase::Planning
            && matches!(
                action,
                Action::RollCommit {
                    spec: RollSpec::FirstPlayer,
                    ..
                } | Action::RollContribute { .. }
                    | Action::RollReveal { .. }
            )
        {
            return matches!(action, Action::RollReveal { .. })
                && self.state.first_player.is_some();
        }
        if !matches!(action, Action::Chat { .. }) {
            self.phase_ready = [false; 2];
        }
        false
    }

    fn host_commit(&mut self, entry: LogEntry, events: Vec<Event>, ack: Option<u64>) {
        let rolled = self.update_ready(&entry.action);
        self.log.push(entry.clone());
        if let Link::Live { conn } = self.link {
            let frame = Frame::Commit {
                entry: entry.clone(),
                ack,
            };
            self.net.send(NetCommand::SendOn { conn, frame });
        }
        self.after_change();
        self.emit(SessionEvent::Applied { entry, events });
        if rolled {
            self.finish_phase(PlayerId::Host);
        }
    }

    // --- Gość -----------------------------------------------------------------------------

    fn guest_commit(&mut self, entry: LogEntry, ack: Option<u64>) {
        let Link::Live { conn } = self.link else {
            // Przed odpowiedzią na resync: ten wpis przyjdzie w `LogTail`.
            return;
        };
        if entry.seq <= self.state.seq {
            if self.manual_overlap_conflict(&entry) {
                self.reject_history("niezgodny wpis kontroli ręcznej".into());
                return;
            }
            if self.hash_at(entry.seq) != Some(entry.hash_after) {
                self.desync(conn, format!("wpis {} różni się od naszego", entry.seq));
            }
            return;
        }
        if self.blocked_by_support(&entry.action) {
            self.reject_history("akcja przed uzgodnieniem wsparcia".into());
            return;
        }
        if !self.manual_commit_allowed(&entry, ack) {
            self.reject_history("wpis poza uzgodnioną listą zmian ręcznych".into());
            return;
        }
        if self.private_setup() && matches!(entry.action, Action::SpawnSquad { .. }) {
            self.reject_history("ujawnienie pojedynczej eskadry".into());
            return;
        }
        if self.is_live_game()
            && matches!(entry.action, Action::NextPhase | Action::FinishTimedRound)
            && self.phase_ready != [true; 2]
        {
            self.reject_history("zmiana fazy bez potwierdzenia obu graczy".into());
            return;
        }
        match self.receive_entry(&entry) {
            Ok(events) => {
                self.update_ready(&entry.action);
                if manual::is_batch(&entry.action) {
                    self.finish_manual();
                }
                self.log.push(entry.clone());
                if let Some(pid) = ack {
                    self.ack_until(pid);
                }
                self.after_change();
                if manual::is_batch(&entry.action) {
                    self.forget_vote();
                }
                self.emit(SessionEvent::Applied { entry, events });
            }
            Err(e) => self.desync(conn, e.to_string()),
        }
    }

    fn guest_tail(&mut self, from_seq: u64, entries: Vec<LogEntry>, last_pid: u64) {
        let Link::Syncing { conn } = self.link else {
            return;
        };
        if let Some(guard) = self.campaign_guard() {
            if self
                .peer()
                .is_none_or(|p| p.hello.game_id != self.state.game_id)
            {
                self.reject_history("ogon logu innej partii".into());
                return;
            }
            // Także nakładające się wpisy i historia z ręcznymi poprawkami
            // muszą spełniać warunki bieżącego Hello przed ich przyjęciem.
            if let Err(e) = guard
                .history(&self.base, self.legacy_setup_until, &self.log)
                .and_then(|()| guard.entries(&entries))
            {
                self.reject_history(format!("niezgodna historia partii: {e}"));
                return;
            }
        }
        if self.private_setup()
            && entries
                .iter()
                .any(|e| matches!(e.action, Action::SpawnSquad { .. }))
        {
            self.reject_history("niepotwierdzone eskadry w ogonie logu".into());
            return;
        }
        if from_seq > self.state.seq + 1 {
            self.desync(
                conn,
                format!("luka w logu: od {from_seq}, mamy {}", self.state.seq),
            );
            return;
        }
        if entries.iter().any(|e| self.manual_overlap_conflict(e)) {
            self.reject_history("niezgodny wpis kontroli ręcznej w ogonie logu".into());
            return;
        }
        if entries.iter().any(|e| manual::is_batch(&e.action))
            && !self.check_manual_tail(conn, &entries)
        {
            return;
        }
        if self.is_live_game()
            && let Some(check) = &self.squad_verifier
            && let Err(e) = check.history(&self.log)
        {
            self.reject_history(format!(
                "lokalna historia nie pasuje do wersji danych hosta: {e}"
            ));
            return;
        }
        let mut applied = 0u32;
        for entry in entries {
            if entry.seq <= self.state.seq {
                // Nakładka po nieaktualnym `Hello`; musi się zgadzać z naszą historią.
                if self
                    .hash_at(entry.seq)
                    .is_some_and(|h| h != entry.hash_after)
                {
                    self.desync(conn, format!("wpis {} różni się od naszego", entry.seq));
                    return;
                }
                continue;
            }
            match self.receive_entry(&entry) {
                Ok(events) => {
                    self.log.push(entry.clone());
                    applied += 1;
                    self.emit(SessionEvent::Applied { entry, events });
                }
                Err(e) => {
                    self.after_change();
                    // Już poprosiliśmy o synchronizację ze zgodnego początku
                    // logu. Ponowienie dla zabronionej akcji zapętliłoby resync.
                    if self.is_live_game() && matches!(e, ReplayError::Rejected { .. }) {
                        self.reject_history(format!("historia od hosta odrzucona: {e}"));
                    } else {
                        self.desync(conn, e.to_string());
                    }
                    return;
                }
            }
        }
        let how = match applied {
            0 => SyncKind::UpToDate,
            n => SyncKind::LogTail { entries: n },
        };
        self.go_live(conn, last_pid, how);
    }

    fn reject_history(&mut self, reason: String) {
        self.reset_manual_connection();
        self.emit(SessionEvent::HistoryRejected(reason));
        self.link = Link::Offline;
        self.net.send(NetCommand::SetOnline(false));
    }

    fn guest_snapshot(&mut self, bytes: &[u8], last_pid: u64) {
        let Link::Syncing { conn } = self.link else {
            return;
        };
        let checked = SaveFile::from_bytes(bytes)
            .map_err(|e| e.to_string())
            .and_then(|save| {
                if let Some(guard) = self.campaign_guard() {
                    if self
                        .peer()
                        .is_none_or(|p| p.hello.game_id != save.snapshot.game_id)
                    {
                        return Err("migawka innej partii".into());
                    }
                    guard.save(&save)?;
                }
                let state = if self.is_live_game() {
                    if let Some(check) = &self.squad_verifier {
                        check.history(&save.log_since_snapshot)?;
                    }
                    let state = save.checked_live_restore()?;
                    self.check_squad_snapshot(&save, &state)?;
                    state
                } else {
                    save.checked_restore()?
                };
                Ok((save, state))
            });
        let (save, state) = match checked {
            Ok(v) => v,
            Err(e) => {
                // Host przysłał coś, czego nie da się przyjąć; ponawianie dałoby to samo.
                self.reject_history(format!("migawka od hosta odrzucona: {e}"));
                return;
            }
        };
        let lose_state = self.state.seq > 0 && !self.is_prefix_of(&save);
        if (lose_state && !self.auto_accept_snapshot) || self.unknown_manual_history(&save) {
            let (game_id, seq) = (state.game_id, state.seq);
            self.offer = Some(Offer { save, state });
            self.link = Link::Deciding { conn };
            self.emit(SessionEvent::SnapshotOffered { game_id, seq });
            return;
        }
        self.adopt(save, state);
        // go_live zapisuje stan i odświeża Hello po uwzględnieniu last_pid.
        self.go_live(conn, last_pid, SyncKind::Snapshot);
    }

    /// Czy nasz stan to początek historii z zapisu (wtedy migawka niczego nie zabiera).
    fn is_prefix_of(&self, save: &SaveFile) -> bool {
        let seq = self.state.seq;
        let snap = &save.snapshot;
        if snap.game_id != self.state.game_id || seq < snap.seq {
            return false;
        }
        let theirs = if seq == snap.seq {
            Some(state_hash(snap))
        } else {
            usize::try_from(seq - snap.seq - 1)
                .ok()
                .and_then(|i| save.log_since_snapshot.get(i))
                .map(|e| e.hash_after)
        };
        theirs == Some(state_hash(&self.state))
    }

    /// Przyjmuje migawkę hosta jako nowy stan i początek logu.
    fn adopt(&mut self, save: SaveFile, state: GameState) {
        if self.state.game_id != state.game_id {
            self.squads = squads::Exchange::default();
            self.support = support::Exchange::default();
            self.host_mat = None;
            // Kolejkę zachowuje tylko gość przed pierwszą migawką. Nawet przy
            // seq == 0 poprzedni stół mógł mieć już własny identyfikator.
            if self.state.game_id != GameId::default() || self.state.seq > 0 {
                self.outbox.clear();
            }
        }
        self.clock.set(save.elapsed_ms);
        self.clock.planning_start = save.planning_start;
        self.clock.paused = save.clock_paused;
        if !preserve_clock(&state, &save.log_since_snapshot) {
            self.clock = MatchClock::default();
        }
        self.base_hash = state_hash(&save.snapshot);
        self.legacy_setup_until = save.legacy_setup_until;
        self.squad_nonce = save.squad_nonce;
        self.base = save.snapshot;
        self.log = save.log_since_snapshot;
        self.encoded_log = EncodedLog::default();
        self.state = state;
        if self.secrets.game_id != self.state.game_id {
            self.secrets = Secrets::new(self.state.game_id);
            self.save_secrets();
        }
        self.auto_done.clear();
    }

    fn go_live(&mut self, conn: u64, last_pid: u64, how: SyncKind) {
        self.link = Link::Live { conn };
        self.ack_until(last_pid);
        self.sync_support();
        for (pid, action) in &self.outbox {
            let frame = Frame::Propose {
                pid: *pid,
                action: action.clone(),
            };
            self.net.send(NetCommand::SendOn { conn, frame });
        }
        self.after_change();
        self.emit(SessionEvent::Synced {
            seq: self.state.seq,
            how,
        });
    }

    fn desync(&mut self, conn: u64, error: String) {
        self.emit(SessionEvent::Desync { error });
        self.request_sync(conn);
    }

    fn request_sync(&mut self, conn: u64) {
        self.reset_manual_connection();
        self.reset_squad_offer();
        self.link = Link::Syncing { conn };
        let frame = Frame::SyncRequest {
            game_id: self.state.game_id,
            seq: self.state.seq,
            state_hash: state_hash(&self.state),
        };
        self.net.send(NetCommand::SendOn { conn, frame });
    }

    /// Usuwa z kolejki propozycje do `pid` włącznie (host je obsłużył).
    fn ack_until(&mut self, pid: u64) {
        while self.outbox.front().is_some_and(|(p, _)| *p <= pid) {
            self.outbox.pop_front();
        }
    }

    // --- Wspólne --------------------------------------------------------------------------

    fn submit(&mut self, action: Action) {
        if self.me == PlayerId::Guest
            && let Some(guard) = self.campaign_guard()
            && let Err(error) = guard.action(self.me, &action)
        {
            self.emit(SessionEvent::Rejected { action, error });
            return;
        }
        match self.me {
            PlayerId::Host => match self.sequence(PlayerId::Host, action.clone()) {
                Ok((entry, events)) => self.host_commit(entry, events, None),
                Err(error) => self.emit(SessionEvent::Rejected { action, error }),
            },
            PlayerId::Guest => {
                let pid = self.next_pid;
                self.next_pid += 1;
                if let Link::Live { conn } = self.link {
                    let frame = Frame::Propose {
                        pid,
                        action: action.clone(),
                    };
                    self.net.send(NetCommand::SendOn { conn, frame });
                }
                self.outbox.push_back((pid, action));
            }
        }
    }

    /// Automatyczne kroki rzutów. U hosta krok działa od razu i może odblokować następny,
    /// stąd pętla; u gościa kroki idą do kolejki propozycji.
    fn automate(&mut self) {
        if !self.auto_rolls || self.manual().is_some() || self.awaiting_support() {
            return;
        }
        for _ in 0..8 {
            let mut todo = Vec::new();
            for (&id, p) in &self.state.rolls {
                if p.owner != self.me {
                    if p.contribution.is_none() && self.auto_done.insert((id, false)) {
                        todo.push(contribute(id, random_bytes()));
                    }
                } else if p.contribution.is_some()
                    && !self.auto_done.contains(&(id, true))
                    && let Some(a) = self.secrets.reveal_roll(&self.state, id)
                {
                    self.auto_done.insert((id, true));
                    todo.push(a);
                }
            }
            if todo.is_empty() {
                break;
            }
            for a in todo {
                self.submit(a);
            }
        }
        let rolls = &self.state.rolls;
        self.auto_done.retain(|(id, _)| rolls.contains_key(id));
    }

    /// Skrót stanu po wpisie `seq`, jeśli `seq` mieści się w naszej historii.
    fn hash_at(&self, seq: u64) -> Option<Digest> {
        if seq == self.base.seq {
            return Some(self.base_hash);
        }
        if seq < self.base.seq || seq > self.state.seq {
            return None;
        }
        let i = usize::try_from(seq - self.base.seq - 1).ok()?;
        self.log.get(i).map(|e| e.hash_after)
    }

    fn hello(&self) -> Hello {
        make_hello(
            &self.name,
            &self.data,
            &self.state,
            self.confirmed_hash(),
            self.instance,
            self.requested_campaign,
            self.accept_host_campaign,
        )
    }

    /// Po każdej zmianie stanu: autozapis, nowe `Hello`, sprzątanie sekretów.
    fn after_change(&mut self) {
        self.refresh_manual();
        if self.squads.local.is_some() && !self.private_setup() {
            self.squads = squads::Exchange::default();
        }
        self.autosave();
        let hello = self.hello();
        self.net.send(NetCommand::SetHello(hello));
        // `prune` usunąłby sekrety commitów, które czekają jeszcze w kolejce.
        let commit_in_flight = self
            .outbox
            .iter()
            .any(|(_, a)| matches!(a, Action::RollCommit { .. } | Action::DialCommit { .. }));
        if !commit_in_flight && self.secrets.game_id == self.state.game_id {
            let before = (self.secrets.rolls.len(), self.secrets.dials.len());
            self.secrets.prune(&self.state);
            if before != (self.secrets.rolls.len(), self.secrets.dials.len()) {
                self.save_secrets();
            }
        }
    }

    fn autosave(&mut self) {
        let Some(path) = self.save_path.clone() else {
            return;
        };
        let bytes = self.save_bytes();
        if let Err(e) = write_atomic(&path, &bytes) {
            self.emit(SessionEvent::Error(format!(
                "autozapis {}: {e}",
                path.display()
            )));
        }
    }

    fn save_secrets(&mut self) -> bool {
        let Some(path) = self.secrets_path.clone() else {
            return true;
        };
        if let Err(e) = write_atomic(&path, self.secrets.to_bytes().as_slice()) {
            self.emit(SessionEvent::Error(format!(
                "zapis sekretów {}: {e}",
                path.display()
            )));
            return false;
        }
        true
    }

    fn emit(&mut self, ev: SessionEvent) {
        self.events.push(ev);
    }
}

fn make_hello(
    name: &str,
    data: &DataVersion,
    state: &GameState,
    state_hash: Digest,
    instance: u64,
    campaign: Option<Scenario>,
    accept_host_campaign: bool,
) -> Hello {
    Hello {
        proto: PROTO_VERSION,
        app_version: APP_VERSION.to_string(),
        data_hash: data.data_hash,
        base_hash: data.base_hash,
        yasb_sha: data.yasb_sha,
        game_id: state.game_id,
        seq: state.seq,
        state_hash,
        instance,
        name: name.to_string(),
        campaign,
        accept_host_campaign,
    }
}

/// Zapis przez plik tymczasowy i zmianę nazwy, żeby przerwanie nie zostawiło połowy pliku.
#[cfg(not(target_arch = "wasm32"))]
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

fn frame_name(f: &Frame) -> &'static str {
    match f {
        Frame::Hello(_) => "Hello",
        Frame::Ping(_) => "Ping",
        Frame::Pong(_) => "Pong",
        Frame::Text(_) => "Text",
        Frame::Propose { .. } => "Propose",
        Frame::Commit { .. } => "Commit",
        Frame::Reject { .. } => "Reject",
        Frame::LogTail { .. } => "LogTail",
        Frame::Snapshot { .. } => "Snapshot",
        Frame::SyncRequest { .. } => "SyncRequest",
        Frame::Signal(_) => "Signal",
        Frame::PhaseReady { .. } => "PhaseReady",
        Frame::PhaseRejected(_) => "PhaseRejected",
        Frame::MatchClock { .. } => "MatchClock",
        Frame::SquadReady { .. } => "SquadReady",
        Frame::SubmitSquad { .. } => "SubmitSquad",
        Frame::Squads { .. } => "Squads",
        Frame::SquadRejected(_) => "SquadRejected",
        Frame::PauseClock { .. } => "PauseClock",
        Frame::HostMat(_) => "HostMat",
        Frame::Manual(_) => "Manual",
        Frame::Support(_) => "Support",
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
