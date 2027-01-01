//! icewing-net: połączenie P2P przez iroh, ramki protokołu `icewing/42` i sesja gry.
//!
//! Na komputerze Tokio działa we własnym wątku, w przeglądarce zadania korzystają
//! z pętli zdarzeń. Reszta programu (Bevy, CLI) widzi tylko API
//! synchroniczne: [`Session`] (gra: propozycje, log, resync, zapis) zbudowaną na
//! [`NetHandle`] (transport: wysyła [`NetCommand`], odbiera [`NetEvent`]).
//! Opis protokołu: `docs/protocol.md`.

mod frame;
pub mod matchmaking;
pub mod observer;
mod session;
mod ticket;
mod transport;

use std::net::SocketAddr;
use std::sync::Mutex;
use std::sync::mpsc;
#[cfg(not(target_arch = "wasm32"))]
use std::thread::JoinHandle;
use std::time::Duration;

pub use frame::{Frame, Hello, MAX_FRAME_LEN, PROTO_VERSION, read_frame, write_frame};
pub use iroh::{EndpointId, RelayUrl};
pub use session::{
    DataVersion, LinkState, ManualCommand, ManualDraft, ManualMessage, SIGNAL_RECV_PER_SEC,
    SIGNAL_SEND_PER_SEC, Session, SessionConfig, SessionError, SessionEvent, SquadVerifier,
    SupportMay, SupportMessage, SupportMode, SupportPlan, SyncKind, random_bytes, support_choices,
};
pub use ticket::{TICKET_PREFIX, Ticket, TicketParseError};

/// ALPN protokołu. Niezgodna zmiana formatu ramek = nowy ALPN.
pub const ALPN: &[u8] = b"icewing/42";

/// Wersja aplikacji wysyłana w `Hello`.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Kim jest ta strona połączenia.
#[derive(Debug, Clone)]
pub enum Role {
    /// Czeka na gościa i wystawia ticket.
    Host,
    /// Łączy się z hostem z ticketu; po zerwaniu łączy się ponownie.
    Join(Ticket),
}

/// Wybór serwerów relay.
#[derive(Debug, Clone, Default)]
pub enum RelayChoice {
    /// Publiczne relaye n0 i publikacja adresu w DNS n0 (preset `N0`).
    #[default]
    Default,
    /// Własne relaye, bez usług n0 (preset `Minimal`).
    Custom(Vec<RelayUrl>),
    /// Bez relay i bez usług zewnętrznych: tylko adresy IP z ticketu.
    Disabled,
}

#[derive(Debug, Clone)]
pub struct NetConfig {
    pub role: Role,
    /// Host po dobraniu pary przyjmuje wyłącznie uzgodnionego gościa.
    pub reserved_guest: Option<EndpointId>,
    pub relay: RelayChoice,
    /// Lokalny adres gniazda UDP. `None`: wszystkie interfejsy, losowy port.
    pub bind: Option<SocketAddr>,
    /// Klucz prywatny endpointu (ed25519, 32 B). `None`: losowy przy każdym starcie.
    /// Gość, który ma wrócić do gry po restarcie programu, potrzebuje stałego klucza,
    /// bo host przyjmuje tylko `EndpointId` pierwszego gościa.
    pub secret_key: Option<[u8; 32]>,
    /// Początkowe `Hello` (potem [`NetCommand::SetHello`]).
    pub hello: Hello,
}

/// Polecenia od aplikacji do wątku sieci.
#[derive(Debug, Clone)]
pub enum NetCommand {
    /// Wyślij ramkę bieżącym połączeniem. Bez połączenia ramka przepada (zdarzenie `Error`).
    Send(Frame),
    /// Wyślij ramkę tylko, jeśli połączenie `conn` (z [`NetEvent::Connected`]) jest nadal
    /// bieżące; inaczej ramka po cichu przepada.
    SendOn { conn: u64, frame: Frame },
    /// `Hello` dla kolejnych połączeń (sesja odświeża `seq` i `state_hash`). Gość: zmiana
    /// `data_hash` zamyka bieżące połączenie i łączy się od nowa z nowym `Hello`.
    SetHello(Hello),
    /// `false`: zamknij połączenie i nie łącz się (gość) / odrzucaj połączenia (host)
    /// do `SetOnline(true)`.
    SetOnline(bool),
    /// Zamknij bieżące połączenie. Gość połączy się ponownie, host czeka na nowe.
    Disconnect,
    /// Zamknij wszystko i zakończ wątek sieci.
    Shutdown,
}

/// Dane peera z jego `Hello`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerInfo {
    /// `EndpointId` peera (klucz publiczny) jako tekst.
    pub id: String,
    pub name: String,
    pub app_version: String,
    /// Pełne `Hello` peera.
    pub hello: Hello,
}

/// Zdarzenia od wątku sieci do aplikacji.
#[derive(Debug, Clone)]
pub enum NetEvent {
    /// Host: endpoint gotowy, ticket do przekazania gościowi.
    Listening { ticket: Ticket },
    /// Gość: próba połączenia numer `attempt` (od 1).
    Connecting { attempt: u32 },
    /// Wymiana `Hello` zakończona, można wysyłać ramki. `conn` rośnie z każdym połączeniem.
    Connected { conn: u64, peer: PeerInfo },
    /// Połączenie zamknięte lub zerwane.
    Disconnected { reason: String },
    /// Gość: następna próba za `delay`.
    Reconnecting { attempt: u32, delay: Duration },
    /// Ramka od peera (bez `Ping`/`Pong`, które obsługuje sam transport).
    Frame(Frame),
    /// Czas obiegu pulsu (`Ping` -> `Pong`), co ok. 1 s.
    Rtt(Duration),
    /// Błąd niekończący pracy (nieudane połączenie, ramka bez połączenia itp.).
    Error(String),
    /// Błąd kończący pracę (np. niezgodna wersja protokołu, host ma innego gościa, brak gniazda).
    Fatal(String),
    /// Wątek sieci zakończył pracę.
    Stopped,
}

/// Uchwyt do zadania sieci. Upuszczenie zleca zamknięcie połączenia.
pub struct NetHandle {
    cmd_tx: tokio::sync::mpsc::UnboundedSender<NetCommand>,
    ev_rx: Mutex<mpsc::Receiver<NetEvent>>,
    #[cfg(not(target_arch = "wasm32"))]
    thread: Option<JoinHandle<()>>,
}

impl NetHandle {
    /// Uruchamia wątek sieci z własnym runtime tokio.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn start(config: NetConfig) -> std::io::Result<NetHandle> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("icewing-net")
            .enable_all()
            .build()?;
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("icewing-net-main".into())
            .spawn(move || {
                runtime.block_on(transport::run(config, cmd_rx, ev_tx.clone()));
                let _ = ev_tx.send(NetEvent::Stopped);
                // Krótkie wygaszenie zadań, których nie dało się zakończyć wprost.
                runtime.shutdown_timeout(Duration::from_secs(1));
            })?;
        Ok(NetHandle {
            cmd_tx,
            ev_rx: Mutex::new(ev_rx),
            thread: Some(thread),
        })
    }

    /// Kanały jak w wersji natywnej. Wszystkie operacje sieciowe oddają sterowanie
    /// przeglądarce na czas oczekiwania na WebSocket, dane lub zegar.
    #[cfg(target_arch = "wasm32")]
    pub fn start(config: NetConfig) -> std::io::Result<NetHandle> {
        transport::check_browser_route(&config)?;
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        n0_future::task::spawn(async move {
            transport::run(config, cmd_rx, ev_tx.clone()).await;
            let _ = ev_tx.send(NetEvent::Stopped);
        });
        Ok(NetHandle {
            cmd_tx,
            ev_rx: Mutex::new(ev_rx),
        })
    }

    pub fn send(&self, cmd: NetCommand) {
        // Po zakończeniu wątku polecenia są bez znaczenia.
        let _ = self.cmd_tx.send(cmd);
    }

    /// Skrót: `send(NetCommand::Send(frame))`.
    pub fn send_frame(&self, frame: Frame) {
        self.send(NetCommand::Send(frame));
    }

    pub fn try_recv(&self) -> Option<NetEvent> {
        self.ev_rx.lock().ok()?.try_recv().ok()
    }

    /// Czeka na zdarzenie najwyżej `timeout` (dla CLI i testów; Bevy używa `try_recv`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn recv_timeout(&self, timeout: Duration) -> Option<NetEvent> {
        self.ev_rx.lock().ok()?.recv_timeout(timeout).ok()
    }
}

impl Drop for NetHandle {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(NetCommand::Shutdown);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
