//! Warstwa transportu: endpoint iroh, jedno aktywne połączenie, ponowne
//! łączenie gościa, puls `Ping/Pong` i wykrywanie zerwania bez zamknięcia.
//!
//! Transport przenosi ramki, sprawdza w `Hello` protokół i wybór kampanii oraz pilnuje, żeby
//! host rozmawiał z jednym gościem (pierwszym, który przeszedł `Hello`). Różny `data_hash`
//! nie zamyka połączenia (od protokołu 3): wersję danych uzgadnia sesja.

use std::sync::mpsc;
use std::time::Duration;

use iroh::endpoint::{
    Connection, ConnectionError, Incoming, RecvStream, SendStream, VarInt, presets,
};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey};
use n0_future::task::spawn;
use n0_future::time::{self, Instant, MissedTickBehavior, sleep_until, timeout};
use tokio::io::AsyncRead;
use tokio::sync::mpsc as tmpsc;
use tracing::{debug, warn};

use crate::frame::{Frame, Hello, read_frame, read_frame_until, write_frame};
use crate::{ALPN, NetCommand, NetConfig, NetEvent, PeerInfo, RelayChoice, Role, Ticket};

/// Limit na zestawienie połączenia i wymianę `Hello`.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Natywny host może po tym czasie wystawić ticket z samymi adresami IP.
#[cfg(not(target_arch = "wasm32"))]
const ONLINE_TIMEOUT: Duration = Duration::from_secs(10);
/// Przeglądarka potrzebuje relay. Daj iroh jeszcze jedną próbę wykrycia
/// dostępnego relay (w 1.5 kolejna próba po 20–26 s, raport trwa do 5 s).
#[cfg(target_arch = "wasm32")]
const ONLINE_TIMEOUT: Duration = Duration::from_secs(35);
/// Ile host czeka na pierwszy adres IP przy wyłączonym relay.
const ADDR_TIMEOUT: Duration = Duration::from_secs(5);
/// Pierwszy odstęp ponownego łączenia; potem x2 do `BACKOFF_MAX`.
const BACKOFF_START: Duration = Duration::from_millis(250);
const BACKOFF_MAX: Duration = Duration::from_secs(8);
/// Limit na łagodne zamknięcie endpointu.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);
/// Odstęp pulsu: każda strona wysyła `Ping` tak często.
pub(crate) const PING_INTERVAL: Duration = Duration::from_secs(1);
/// Brak bajtów od peera przez ten czas = zerwane połączenie.
pub(crate) const DEAD_AFTER: Duration = Duration::from_secs(5);
/// Niezależny limit na całą ramkę, również przy powolnym przesyłaniu migawki.
const FRAME_TIMEOUT: Duration = Duration::from_secs(120);

/// Kody zamknięcia połączenia QUIC (warstwa aplikacji).
const CLOSE_NORMAL: u32 = 0;
const CLOSE_REPLACED: u32 = 1;
const CLOSE_PROTO: u32 = 2;
/// Host ma już gościa w tej grze (inny `EndpointId`).
const CLOSE_BUSY: u32 = 3;
/// Zarezerwowany (do protokołu 2: inna paczka danych). Od protokołu 3 nikt go nie wysyła;
/// gość, który go dostanie, kończy jak przy kodzie 2.
const CLOSE_DATA_RESERVED: u32 = 4;
/// Gość wybrał inną bitwę albo kolejkę zwykłej gry.
const CLOSE_CAMPAIGN: u32 = 5;

/// Odstęp przed próbą numer `attempt` (od 0): 250 ms, 500 ms, 1 s, ... maks. 8 s.
pub(crate) fn backoff(attempt: u32) -> Duration {
    BACKOFF_START
        .saturating_mul(1u32 << attempt.min(16))
        .min(BACKOFF_MAX)
}

#[derive(Debug)]
enum Internal {
    Established {
        gen_id: u64,
        conn: Connection,
        send: SendStream,
        recv: RecvStream,
        peer: Hello,
        /// `data_hash` z `Hello`, które wysłaliśmy w tym połączeniu.
        sent_data: [u8; 32],
    },
    HandshakeFailed {
        error: String,
        fatal: bool,
    },
    Frame {
        gen_id: u64,
        frame: Frame,
    },
    Rtt {
        gen_id: u64,
        rtt: Duration,
    },
    Closed {
        gen_id: u64,
        reason: String,
    },
}

struct Active {
    gen_id: u64,
    conn: Connection,
    out: tmpsc::UnboundedSender<Frame>,
}

struct HandshakeError {
    error: String,
    fatal: bool,
}

impl<E: std::fmt::Display> From<E> for HandshakeError {
    fn from(e: E) -> Self {
        HandshakeError {
            error: e.to_string(),
            fatal: false,
        }
    }
}

/// Przeglądarka korzysta z WebSocketu do relay. Nie otworzy gniazda UDP,
/// także do natywnego hosta w tej samej sieci lokalnej.
#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn check_browser_route(config: &NetConfig) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    if config.bind.is_some()
        || matches!(config.relay, RelayChoice::Disabled)
        || matches!(&config.relay, RelayChoice::Custom(urls) if urls.is_empty())
    {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "Browser play requires a relay. Turn off LAN only.",
        ));
    }
    if let Role::Join(ticket) = &config.role
        && ticket.addr.relay_urls().next().is_none()
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "This invitation has no relay. Ask the host for an online invitation.",
        ));
    }
    Ok(())
}

pub(crate) async fn run(
    config: NetConfig,
    mut cmd_rx: tmpsc::UnboundedReceiver<NetCommand>,
    ev: mpsc::Sender<NetEvent>,
) {
    let emit = |e: NetEvent| {
        let _ = ev.send(e);
    };

    let is_host = matches!(config.role, Role::Host);
    let endpoint = match bind(&config, is_host).await {
        Ok(ep) => ep,
        Err(e) => {
            emit(NetEvent::Fatal(format!(
                "nie udało się uruchomić endpointu: {e}"
            )));
            return;
        }
    };
    debug!(id = %endpoint.id(), "endpoint gotowy");

    let mut my_hello = config.hello.clone();
    let clock = Instant::now();

    let dial_addr: Option<EndpointAddr> = match &config.role {
        Role::Host => {
            let ticket = Ticket::new(host_addr(&endpoint, &config.relay).await);
            #[cfg(target_arch = "wasm32")]
            if ticket.addr.relay_urls().next().is_none() {
                emit(NetEvent::Fatal(
                    "Could not reach a relay. Check your internet connection and try again.".into(),
                ));
                let _ = timeout(CLOSE_TIMEOUT, endpoint.close()).await;
                return;
            }
            emit(NetEvent::Listening { ticket });
            None
        }
        Role::Join(t) => Some(t.addr.clone()),
    };

    let (int_tx, mut int_rx) = tmpsc::unbounded_channel::<Internal>();
    let mut active: Option<Active> = None;
    let mut next_gen: u64 = 0;
    // Po dopasowaniu miejsce jest zarezerwowane jeszcze przed pierwszym Hello.
    // W zwykłej grze na kod nadal zajmuje je pierwszy gość, który przeszedł Hello.
    let mut locked = config.reserved_guest;
    let mut last_refusal = None;
    let mut online = true;
    // Gość: kiedy następna próba połączenia i czy jakaś trwa.
    let mut next_dial: Option<Instant> = dial_addr.as_ref().map(|_| Instant::now());
    let mut dialing = false;
    let mut attempt: u32 = 0;

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => match cmd {
                None | Some(NetCommand::Shutdown) => break,
                Some(NetCommand::Send(frame)) => match &active {
                    Some(a) => {
                        if a.out.send(frame).is_err() {
                            emit(NetEvent::Error("połączenie w trakcie zamykania, ramka przepadła".into()));
                        }
                    }
                    None => emit(NetEvent::Error("brak połączenia, ramka przepadła".into())),
                },
                Some(NetCommand::SendOn { conn, frame }) => match &active {
                    Some(a) if a.gen_id == conn => {
                        let _ = a.out.send(frame);
                    }
                    // Ramka dla połączenia, którego już nie ma: sesja nadrobi to resynchronizacją.
                    _ => debug!(conn, "ramka dla nieaktywnego połączenia pominięta"),
                },
                Some(NetCommand::SetHello(h)) => {
                    let data_changed = h.data_hash != my_hello.data_hash;
                    my_hello = h;
                    // Gość z nową wersją danych: host rozmawia z nim według `Hello` z chwili
                    // połączenia, więc trzeba połączyć się od nowa.
                    if data_changed
                        && dial_addr.is_some()
                        && let Some(a) = &active
                    {
                        a.conn.close(VarInt::from_u32(CLOSE_NORMAL), b"card data changed");
                    }
                }
                Some(NetCommand::SetOnline(on)) => {
                    online = on;
                    if !on {
                        next_dial = None;
                        if let Some(a) = &active {
                            a.conn.close(VarInt::from_u32(CLOSE_NORMAL), b"offline");
                        }
                    } else if dial_addr.is_some() && active.is_none() && !dialing {
                        attempt = 0;
                        next_dial = Some(Instant::now());
                    }
                }
                Some(NetCommand::Disconnect) => {
                    if let Some(a) = &active {
                        // Czytelnik dostanie błąd i zgłosi `Closed`; dalej jak przy zerwaniu.
                        a.conn.close(VarInt::from_u32(CLOSE_NORMAL), b"disconnect");
                    }
                }
            },

            incoming = endpoint.accept(), if is_host => {
                let Some(incoming) = incoming else { break };
                if !online {
                    incoming.refuse();
                    continue;
                }
                next_gen += 1;
                spawn(handshake_host(incoming, my_hello.clone(), locked, next_gen, int_tx.clone()));
            },

            // select! oblicza wyrażenia także dla wyłączonych gałęzi.
            // Utwórz timer JS dopiero gdy gość ma zaplanowane połączenie.
            _ = async { sleep_until(next_dial.expect("zaplanowane połączenie")).await },
                if next_dial.is_some() && !dialing && active.is_none() => {
                next_dial = None;
                dialing = true;
                attempt += 1;
                next_gen += 1;
                emit(NetEvent::Connecting { attempt });
                let addr = dial_addr.clone().expect("tylko gość planuje połączenia");
                spawn(handshake_guest(endpoint.clone(), addr, my_hello.clone(), next_gen, int_tx.clone()));
            },

            Some(msg) = int_rx.recv() => match msg {
                Internal::Established { gen_id, conn, send, recv, peer, sent_data } => {
                    dialing = false;
                    if !online {
                        conn.close(VarInt::from_u32(CLOSE_NORMAL), b"offline");
                        continue;
                    }
                    if dial_addr.is_some() && sent_data != my_hello.data_hash {
                        // `SetHello` z nową wersją danych przyszło w trakcie łączenia.
                        conn.close(VarInt::from_u32(CLOSE_NORMAL), b"card data changed");
                        next_dial = Some(Instant::now());
                        continue;
                    }
                    let remote = conn.remote_id();
                    if is_host {
                        match locked {
                            Some(id) if id != remote => {
                                conn.close(VarInt::from_u32(CLOSE_BUSY), b"game already has a guest");
                                debug!("odrzucono równoległą próbę dołączenia do zajętej gry");
                                continue;
                            }
                            _ => locked = Some(remote),
                        }
                    }
                    attempt = 0;
                    last_refusal = None;
                    if let Some(old) = active.take() {
                        // Host: nowe połączenie (np. gość wrócił) zastępuje stare.
                        old.conn.close(VarInt::from_u32(CLOSE_REPLACED), b"replaced");
                        emit(NetEvent::Disconnected { reason: "zastąpione nowym połączeniem".into() });
                    }
                    let (out_tx, out_rx) = tmpsc::unbounded_channel();
                    spawn(writer(gen_id, send, out_rx, int_tx.clone()));
                    spawn(reader(gen_id, recv, out_tx.clone(), int_tx.clone(), DEAD_AFTER, clock));
                    spawn(pinger(out_tx.clone(), clock));
                    emit(NetEvent::Connected {
                        conn: gen_id,
                        peer: PeerInfo {
                            id: remote.to_string(),
                            name: peer.name.clone(),
                            app_version: peer.app_version.clone(),
                            hello: peer,
                        },
                    });
                    active = Some(Active { gen_id, conn, out: out_tx });
                }
                Internal::HandshakeFailed { error, fatal } => {
                    if is_host {
                        // Przerwana próba przed Hello (np. równoległa ścieżka
                        // połączenia) nie oznacza zerwania sesji. Zerwania są
                        // zgłaszane niezależnie przez Closed aktywnego łącza.
                        debug!(%error, "niedokończone połączenie przychodzące");
                        if !online || active.is_some() || !fatal || last_refusal.as_ref() == Some(&error) {
                            continue;
                        }
                        last_refusal = Some(error.clone());
                    }
                    emit(NetEvent::Error(format!("nieudane połączenie: {error}")));
                    if dial_addr.is_some() && active.is_none() {
                        dialing = false;
                        if fatal {
                            emit(NetEvent::Fatal(error));
                            break;
                        }
                        if online {
                            let delay = backoff(attempt.saturating_sub(1));
                            emit(NetEvent::Reconnecting { attempt: attempt + 1, delay });
                            next_dial = Some(Instant::now() + delay);
                        }
                    }
                }
                Internal::Frame { gen_id, frame } => {
                    if active.as_ref().is_some_and(|a| a.gen_id == gen_id) {
                        emit(NetEvent::Frame(frame));
                    }
                }
                Internal::Rtt { gen_id, rtt } => {
                    if active.as_ref().is_some_and(|a| a.gen_id == gen_id) {
                        emit(NetEvent::Rtt(rtt));
                    }
                }
                Internal::Closed { gen_id, reason } => {
                    if active.as_ref().is_some_and(|a| a.gen_id == gen_id) {
                        let mut reason = reason;
                        let mut fatal = None;
                        if let Some(a) = active.take() {
                            if dial_addr.is_some() {
                                fatal = refused_by_peer(&a.conn);
                            }
                            // Powód z warstwy QUIC (np. kod i tekst od peera) jest czytelniejszy.
                            if let Some(why) = a.conn.close_reason() {
                                reason = why.to_string();
                            }
                            a.conn.close(VarInt::from_u32(CLOSE_NORMAL), b"closed");
                        }
                        emit(NetEvent::Disconnected { reason });
                        if let Some(why) = fatal {
                            emit(NetEvent::Fatal(why));
                            break;
                        }
                        if dial_addr.is_some() && online {
                            let delay = backoff(0);
                            emit(NetEvent::Reconnecting { attempt: 1, delay });
                            next_dial = Some(Instant::now() + delay);
                        }
                    }
                }
            },
        }
    }

    if let Some(a) = active.take() {
        a.conn.close(VarInt::from_u32(CLOSE_NORMAL), b"shutdown");
    }
    if timeout(CLOSE_TIMEOUT, endpoint.close()).await.is_err() {
        warn!("endpoint nie zamknął się w {CLOSE_TIMEOUT:?}");
    }
}

async fn bind(config: &NetConfig, is_host: bool) -> Result<Endpoint, String> {
    let mut builder = match &config.relay {
        RelayChoice::Default => Endpoint::builder(presets::N0),
        RelayChoice::Custom(urls) => {
            Endpoint::builder(presets::Minimal).relay_mode(RelayMode::custom(urls.iter().cloned()))
        }
        RelayChoice::Disabled => {
            Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled)
        }
    };
    if is_host {
        builder = builder.alpns(vec![ALPN.to_vec()]);
    }
    if let Some(key) = &config.secret_key {
        builder = builder.secret_key(SecretKey::from_bytes(key));
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(addr) = config.bind {
        builder = builder
            .clear_ip_transports()
            .bind_addr(addr)
            .map_err(|e| e.to_string())?;
    }
    builder.bind().await.map_err(|e| e.to_string())
}

/// Adres hosta do ticketu: z relay czekamy na połączenie z relay, bez relay na adres IP.
async fn host_addr(endpoint: &Endpoint, relay: &RelayChoice) -> EndpointAddr {
    match relay {
        RelayChoice::Disabled => {
            let deadline = Instant::now() + ADDR_TIMEOUT;
            loop {
                let addr = endpoint.addr();
                if addr.ip_addrs().next().is_some() || Instant::now() >= deadline {
                    return addr;
                }
                time::sleep(Duration::from_millis(20)).await;
            }
        }
        RelayChoice::Default | RelayChoice::Custom(_) => {
            if timeout(ONLINE_TIMEOUT, endpoint.online()).await.is_err() {
                warn!("brak relay po {ONLINE_TIMEOUT:?}");
            }
            endpoint.addr()
        }
    }
}

/// Wybór bitwy musi pasować jeszcze przed rezerwacją miejsca dla gościa.
/// Różne wersje kart można uzgodnić później, już w sesji.
fn incompatibility(mine: &Hello, peer: &Hello, hosting: bool) -> Option<(u32, String)> {
    if peer.proto != mine.proto {
        return Some((
            CLOSE_PROTO,
            format!(
                "niezgodna wersja protokołu: peer {} (aplikacja {}), my {}",
                peer.proto, peer.app_version, mine.proto
            ),
        ));
    }
    let (host, guest) = if hosting { (mine, peer) } else { (peer, mine) };
    if host.campaign.is_some_and(|s| !s.is_preset())
        || (guest.campaign != host.campaign
            && !(guest.campaign.is_none() && guest.accept_host_campaign))
    {
        return Some((CLOSE_CAMPAIGN, "niezgodny wybór kampanii".into()));
    }
    None
}

/// Powód odmowy, jeśli host zamknął połączenie kodem, po którym nie ma sensu łączyć ponownie.
fn refused_by_peer(conn: &Connection) -> Option<String> {
    let Some(ConnectionError::ApplicationClosed(close)) = conn.close_reason() else {
        return None;
    };
    let code = u64::from(close.error_code);
    match u32::try_from(code).ok()? {
        CLOSE_PROTO => Some("host ma niezgodną wersję protokołu".into()),
        CLOSE_BUSY => Some("host ma już innego gościa w tej grze".into()),
        CLOSE_DATA_RESERVED => Some("host ma niezgodną wersję protokołu (kod 4)".into()),
        CLOSE_CAMPAIGN => Some("niezgodny wybór kampanii".into()),
        _ => None,
    }
}

async fn handshake_guest(
    endpoint: Endpoint,
    addr: EndpointAddr,
    hello: Hello,
    gen_id: u64,
    tx: tmpsc::UnboundedSender<Internal>,
) {
    let res = timeout(HANDSHAKE_TIMEOUT, async {
        let conn = endpoint.connect(addr, ALPN).await?;
        match guest_exchange(&conn, &hello).await {
            Ok((send, recv, peer)) => {
                if let Some((code, why)) = incompatibility(&hello, &peer, false) {
                    conn.close(VarInt::from_u32(code), b"incompatible");
                    return Err(HandshakeError {
                        error: why,
                        fatal: true,
                    });
                }
                Ok((conn, send, recv, peer, hello.data_hash))
            }
            Err(e) => Err(match refused_by_peer(&conn) {
                Some(why) => HandshakeError {
                    error: why,
                    fatal: true,
                },
                None => e,
            }),
        }
    })
    .await;
    let _ = tx.send(finish_handshake(gen_id, res));
}

async fn guest_exchange(
    conn: &Connection,
    hello: &Hello,
) -> Result<(SendStream, RecvStream, Hello), HandshakeError> {
    let (mut send, mut recv) = conn.open_bi().await?;
    // Strona otwierająca strumień musi wysłać pierwsza, inaczej host go nie zobaczy.
    write_frame(&mut send, &Frame::Hello(hello.clone())).await?;
    let peer = expect_hello(&mut recv).await?;
    Ok((send, recv, peer))
}

async fn handshake_host(
    incoming: Incoming,
    hello: Hello,
    locked: Option<EndpointId>,
    gen_id: u64,
    tx: tmpsc::UnboundedSender<Internal>,
) {
    let res = timeout(HANDSHAKE_TIMEOUT, async {
        let conn = incoming.await?;
        let remote = conn.remote_id();
        if let Some(id) = locked
            && id != remote
        {
            conn.close(VarInt::from_u32(CLOSE_BUSY), b"game already has a guest");
            return Err(HandshakeError {
                error: format!(
                    "odrzucono gościa {}: gra ma już gościa {}",
                    remote.fmt_short(),
                    id.fmt_short()
                ),
                fatal: true,
            });
        }
        let (mut send, mut recv) = conn.accept_bi().await?;
        let peer = expect_hello(&mut recv).await?;
        // Host odpowiada swoim `Hello` zawsze, żeby gość mógł podać czytelny powód odmowy.
        write_frame(&mut send, &Frame::Hello(hello.clone())).await?;
        if let Some((code, why)) = incompatibility(&hello, &peer, true) {
            let _ = send.finish();
            // Gość zamyka sam po odczycie naszego `Hello`; nie czekamy dłużej niż chwilę.
            let _ = timeout(Duration::from_secs(2), conn.closed()).await;
            conn.close(VarInt::from_u32(code), b"incompatible");
            return Err(HandshakeError {
                error: format!("gość {}: {why}", peer.name),
                fatal: true,
            });
        }
        Ok((conn, send, recv, peer, hello.data_hash))
    })
    .await;
    let _ = tx.send(finish_handshake(gen_id, res));
}

type HandshakeOk = (Connection, SendStream, RecvStream, Hello, [u8; 32]);

fn finish_handshake(
    gen_id: u64,
    res: Result<Result<HandshakeOk, HandshakeError>, time::Elapsed>,
) -> Internal {
    match res {
        Ok(Ok((conn, send, recv, peer, sent_data))) => Internal::Established {
            gen_id,
            conn,
            send,
            recv,
            peer,
            sent_data,
        },
        Ok(Err(e)) => Internal::HandshakeFailed {
            error: e.error,
            fatal: e.fatal,
        },
        Err(_) => Internal::HandshakeFailed {
            error: format!("przekroczony czas {HANDSHAKE_TIMEOUT:?}"),
            fatal: false,
        },
    }
}

async fn expect_hello(recv: &mut RecvStream) -> Result<Hello, HandshakeError> {
    match read_frame(recv).await? {
        Some(Frame::Hello(h)) => Ok(h),
        Some(other) => Err(HandshakeError {
            error: format!("pierwsza ramka nie jest Hello: {other:?}"),
            fatal: false,
        }),
        None => Err(HandshakeError {
            error: "strumień zamknięty przed Hello".into(),
            fatal: false,
        }),
    }
}

fn micros_since(clock: Instant) -> u64 {
    u64::try_from(clock.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// Czyta ramki. Na `Ping` odpowiada sam, `Pong` zamienia na pomiar RTT, reszta idzie dalej.
/// Brak jakichkolwiek danych przez `dead_after` kończy połączenie (puls drugiej strony
/// przychodzi co [`PING_INTERVAL`], więc cisza oznacza zerwanie bez zamknięcia).
async fn reader<R: AsyncRead + Unpin>(
    gen_id: u64,
    mut recv: R,
    out: tmpsc::UnboundedSender<Frame>,
    tx: tmpsc::UnboundedSender<Internal>,
    dead_after: Duration,
    clock: Instant,
) {
    let reason = loop {
        let limits = (dead_after, Instant::now() + FRAME_TIMEOUT);
        match read_frame_until(&mut recv, Some(limits)).await {
            Ok(Some(Frame::Ping(n))) => {
                let _ = out.send(Frame::Pong(n));
            }
            Ok(Some(Frame::Pong(t))) => {
                let rtt = Duration::from_micros(micros_since(clock).saturating_sub(t));
                if tx.send(Internal::Rtt { gen_id, rtt }).is_err() {
                    return;
                }
            }
            Ok(Some(frame)) => {
                if tx.send(Internal::Frame { gen_id, frame }).is_err() {
                    return;
                }
            }
            Ok(None) => break "peer zamknął strumień".to_string(),
            Err(e) => break e.to_string(),
        }
    };
    let _ = tx.send(Internal::Closed { gen_id, reason });
}

/// Wysyła `Ping` co [`PING_INTERVAL`], dopóki pisarz połączenia działa.
async fn pinger(out: tmpsc::UnboundedSender<Frame>, clock: Instant) {
    let mut tick = time::interval(PING_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = tick.tick() => {
                if out.send(Frame::Ping(micros_since(clock))).is_err() {
                    return;
                }
            }
            _ = out.closed() => return,
        }
    }
}

async fn writer(
    gen_id: u64,
    mut send: SendStream,
    mut out: tmpsc::UnboundedReceiver<Frame>,
    tx: tmpsc::UnboundedSender<Internal>,
) {
    while let Some(frame) = out.recv().await {
        if let Err(e) = write_frame(&mut send, &frame).await {
            let _ = tx.send(Internal::Closed {
                gen_id,
                reason: e.to_string(),
            });
            return;
        }
    }
    let _ = send.finish();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::write_frame;

    #[test]
    fn campaign_hello_agrees_before_accepting_a_guest() {
        use icewing_core::rules::mission::Scenario;
        let battles = [
            None,
            Some(Scenario::Yavin),
            Some(Scenario::Coruscant),
            Some(Scenario::Endor),
            Some(Scenario::Blitzwing),
        ];
        for selected in battles {
            let mut host = Hello::bare("host");
            host.campaign = selected;
            for requested in battles {
                for accept in [false, true] {
                    let mut guest = Hello::bare("guest");
                    guest.campaign = requested;
                    guest.accept_host_campaign = accept;
                    let ok = requested == selected || (requested.is_none() && accept);
                    assert_eq!(incompatibility(&host, &guest, true).is_none(), ok);
                    assert_eq!(incompatibility(&guest, &host, false).is_none(), ok);
                }
            }
        }
        let mut host = Hello::bare("host");
        host.campaign = Some(Scenario::Assault);
        let mut guest = Hello::bare("guest");
        guest.accept_host_campaign = true;
        assert_eq!(
            incompatibility(&guest, &host, false).unwrap().0,
            CLOSE_CAMPAIGN
        );
    }

    #[test]
    fn browser_requires_online_relay_and_accepts_desktop_and_browser_tickets() {
        let mut cfg = NetConfig {
            role: Role::Host,
            reserved_guest: None,
            relay: RelayChoice::Default,
            bind: None,
            secret_key: None,
            hello: Hello::bare("web"),
        };
        check_browser_route(&cfg).unwrap();
        let ip = "127.0.0.1:1234".parse().unwrap();
        let relay = "https://relay.example.org".parse().unwrap();
        let id = SecretKey::from_bytes(&[9; 32]).public();
        let relay_only = EndpointAddr::new(id).with_relay_url(relay);
        for addr in [relay_only.clone(), relay_only.with_ip_addr(ip)] {
            let invitation = Ticket::new(addr).to_string();
            cfg.role = Role::Join(invitation.parse().unwrap());
            check_browser_route(&cfg).unwrap();
        }
        cfg.role = Role::Join(Ticket::new(EndpointAddr::new(id).with_ip_addr(ip)));
        assert!(check_browser_route(&cfg).is_err());
        cfg.role = Role::Host;
        cfg.bind = Some(ip);
        assert!(check_browser_route(&cfg).is_err());
        cfg.bind = None;
        for relay in [RelayChoice::Disabled, RelayChoice::Custom(vec![])] {
            cfg.relay = relay;
            assert!(check_browser_route(&cfg).is_err());
        }
    }

    #[test]
    fn backoff_grows_and_caps() {
        assert_eq!(backoff(0), Duration::from_millis(250));
        assert_eq!(backoff(1), Duration::from_millis(500));
        assert_eq!(backoff(2), Duration::from_secs(1));
        assert_eq!(backoff(5), Duration::from_secs(8));
        assert_eq!(backoff(40), Duration::from_secs(8));
    }

    #[test]
    fn reader_accepts_slow_snapshot_but_closes_when_a_partial_frame_stalls() {
        use tokio::io::AsyncWriteExt;

        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (mut far, near) = tokio::io::duplex(8192);
                let (out_tx, _out_rx) = tmpsc::unbounded_channel();
                let (int_tx, mut int_rx) = tmpsc::unbounded_channel();
                let idle = Duration::from_millis(300);
                let start = Instant::now();
                tokio::spawn(reader(7, near, out_tx, int_tx, idle, start));
                let snapshot = Frame::Snapshot {
                    save: vec![1; 4096],
                    last_pid: 3,
                };
                let bytes = crate::frame::encode(&snapshot).unwrap();
                for chunk in bytes.chunks(512) {
                    far.write_all(chunk).await.unwrap();
                    time::sleep(Duration::from_millis(60)).await;
                }
                assert!(start.elapsed() > idle);
                let Some(Internal::Frame { frame, .. }) = int_rx.recv().await else {
                    panic!("nie odebrano powolnej migawki");
                };
                assert_eq!(frame, snapshot);

                far.write_all(&bytes[..100]).await.unwrap();
                let Some(Internal::Closed { reason, .. }) = int_rx.recv().await else {
                    panic!("brak rozłączenia po zatrzymaniu transmisji");
                };
                assert!(reason.contains("brak odpowiedzi"), "{reason}");
            });
    }

    /// Peer milczy (strumień otwarty, brak ramek): czytelnik zgłasza zerwanie po `dead_after`,
    /// a na `Ping` odpowiada sam `Pong`.
    #[test]
    fn reader_detects_silent_peer_and_answers_ping() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (mut far, near) = tokio::io::duplex(1024);
            let (out_tx, mut out_rx) = tmpsc::unbounded_channel();
            let (int_tx, mut int_rx) = tmpsc::unbounded_channel();
            let dead = Duration::from_millis(300);
            let t0 = Instant::now();
            tokio::spawn(reader(7, near, out_tx, int_tx, dead, t0));

            write_frame(&mut far, &Frame::Ping(5)).await.unwrap();
            assert_eq!(out_rx.recv().await, Some(Frame::Pong(5)));
            write_frame(&mut far, &Frame::Text("x".into()))
                .await
                .unwrap();
            match int_rx.recv().await {
                Some(Internal::Frame { gen_id: 7, frame }) => {
                    assert_eq!(frame, Frame::Text("x".into()))
                }
                other => panic!("{other:?}"),
            }
            // Od teraz cisza, ale `far` dalej otwarte (jak zerwana sieć bez zamknięcia).
            match int_rx.recv().await {
                Some(Internal::Closed { gen_id: 7, reason }) => {
                    assert!(reason.contains("brak odpowiedzi"), "{reason}")
                }
                other => panic!("{other:?}"),
            }
            let took = t0.elapsed();
            assert!(took >= dead && took < dead * 4, "{took:?}");
            drop(far);
        });
    }

    /// Niedokończone próby połączenia nie generują komunikatów hosta.
    /// Peer, który mówi bieżącym ALPN, ale wysyła `Hello` z `proto = 3`, dostaje od hosta
    /// jego `Hello` i zamknięcie z kodem 2 (`CLOSE_PROTO`); host go nie przyjmuje.
    /// (Program z protokołem 3 ma ALPN `icewing/3` i nie przejdzie nawet TLS.)
    #[test]
    fn peer_with_proto_3_gets_close_code_2() {
        let local = || -> std::net::SocketAddr { "127.0.0.1:0".parse().unwrap() };
        let host = crate::NetHandle::start(NetConfig {
            role: Role::Host,
            reserved_guest: None,
            relay: RelayChoice::Disabled,
            bind: Some(local()),
            secret_key: None,
            hello: Hello::bare("host"),
        })
        .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let ticket = loop {
            assert!(std::time::Instant::now() < deadline, "host bez ticketu");
            match host.recv_timeout(Duration::from_millis(100)) {
                Some(NetEvent::Listening { ticket }) => break ticket,
                Some(NetEvent::Fatal(e)) => panic!("host: {e}"),
                _ => {}
            }
        };

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let (code, host_proto) = rt.block_on(async {
            let cfg = NetConfig {
                role: Role::Join(ticket.clone()),
                reserved_guest: None,
                relay: RelayChoice::Disabled,
                bind: Some(local()),
                secret_key: None,
                hello: Hello::bare("old"),
            };
            let ep = bind(&cfg, false).await.unwrap();
            for _ in 0..2 {
                let probe = ep.connect(ticket.addr.clone(), ALPN).await.unwrap();
                probe.close(VarInt::from_u32(CLOSE_NORMAL), b"cancelled before hello");
                let _ = probe.closed().await;
            }
            let conn = ep.connect(ticket.addr.clone(), ALPN).await.unwrap();
            let (mut send, mut recv) = conn.open_bi().await.unwrap();
            let old = Hello {
                proto: 3,
                ..Hello::bare("old")
            };
            write_frame(&mut send, &Frame::Hello(old)).await.unwrap();
            let host_proto = match expect_hello(&mut recv).await {
                Ok(h) => h.proto,
                Err(e) => panic!("brak Hello hosta: {}", e.error),
            };
            // Nie zamykamy sami: czekamy na kod od hosta.
            let closed = timeout(Duration::from_secs(10), conn.closed())
                .await
                .expect("host nie zamknął połączenia");
            let code = match closed {
                ConnectionError::ApplicationClosed(c) => u64::from(c.error_code),
                other => panic!("zamknięcie bez kodu aplikacji: {other:?}"),
            };
            ep.close().await;
            (code, host_proto)
        });
        assert_eq!(code, u64::from(CLOSE_PROTO));
        assert_eq!(host_proto, crate::PROTO_VERSION);

        // Host zgłasza nieudane połączenie z powodem i nie przyjmuje peera.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut why = None;
        while why.is_none() && std::time::Instant::now() < deadline {
            match host.recv_timeout(Duration::from_millis(100)) {
                Some(NetEvent::Connected { .. }) => panic!("host przyjął peera z proto 3"),
                Some(NetEvent::Error(e)) => why = Some(e),
                _ => {}
            }
        }
        let why = why.expect("host bez błędu połączenia");
        assert!(why.contains("protokołu"), "{why}");
    }
}
