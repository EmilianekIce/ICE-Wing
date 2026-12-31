//! A live view has its own ephemeral endpoint. Only the publisher opens a
//! stream and writes to it. Neither side speaks the player protocol.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use data_encoding::BASE32_NOPAD;
use futures_util::{StreamExt, stream::FuturesUnordered};
use iroh::defaults::prod;
use iroh::endpoint::{Incoming, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl};
use n0_future::time::timeout;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::{broadcast, mpsc, watch};

use crate::RelayChoice;

const ALPN: &[u8] = b"icewing-observer/2";
const CONNECT: Duration = Duration::from_secs(15);
const ONLINE: Duration = Duration::from_secs(40);
const TRANSFER: Duration = Duration::from_secs(40);
const MAX_FRAME: usize = 8 * 1024 * 1024;
const BACKLOG: usize = 8;

// Keep the index stable across platforms, independent of RelayMap ordering.
// A URL fragment cannot instruct a viewer to contact an arbitrary server.
fn relays() -> [RelayUrl; 4] {
    [
        prod::default_na_east_relay().url,
        prod::default_na_west_relay().url,
        prod::default_eu_relay().url,
        prod::default_ap_relay().url,
    ]
}

fn encode(addr: &EndpointAddr) -> io::Result<String> {
    let index = relays()
        .iter()
        .position(|relay| addr.relay_urls().any(|url| relay == url))
        .ok_or_else(|| io::Error::other("No observer relay available"))?;
    let mut bytes = [0; 33];
    bytes[..32].copy_from_slice(addr.id.as_bytes());
    bytes[32] = index as u8;
    Ok(format!(
        "v1{}",
        BASE32_NOPAD.encode(&bytes).to_ascii_lowercase()
    ))
}

fn decode(token: &str) -> io::Result<EndpointAddr> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "Invalid observer link");
    let body = token.strip_prefix("v1").ok_or_else(invalid)?;
    if body.len() != 53 || body.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(invalid());
    }
    let bytes = BASE32_NOPAD
        .decode(body.to_ascii_uppercase().as_bytes())
        .map_err(|_| invalid())?;
    let id = EndpointId::from_bytes(bytes[..32].try_into().unwrap()).map_err(|_| invalid())?;
    let relay = relays()
        .get(bytes[32] as usize)
        .cloned()
        .ok_or_else(invalid)?;
    Ok(EndpointAddr::new(id).with_relay_url(relay))
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn(task: impl Future<Output = ()> + Send + 'static) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    std::thread::Builder::new()
        .name("icewing-observer".into())
        .spawn(move || runtime.block_on(task))?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn spawn(task: impl Future<Output = ()> + 'static) -> io::Result<()> {
    n0_future::task::spawn(task);
    Ok(())
}

async fn bind(publish: bool) -> io::Result<Endpoint> {
    // No address publication, player key, IP transport or DNS discovery.
    let builder = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Default);
    #[cfg(not(target_arch = "wasm32"))]
    let builder = builder.clear_ip_transports();
    let builder = if publish {
        builder.alpns(vec![ALPN.to_vec()])
    } else {
        builder
    };
    builder.bind().await.map_err(io::Error::other)
}

type Frame = Arc<Vec<u8>>;

struct Live {
    current: Mutex<Option<Frame>>,
    updates: broadcast::Sender<Frame>,
}

impl Live {
    fn new() -> Self {
        Self {
            current: Mutex::new(None),
            updates: broadcast::channel(BACKLOG).0,
        }
    }

    fn publish(&self, snapshot: Frame, update: Frame) -> io::Result<()> {
        if !(1..=MAX_FRAME).contains(&snapshot.len()) || !(1..=MAX_FRAME).contains(&update.len()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid public frame size",
            ));
        }
        let mut current = self.current.lock().unwrap();
        *current = Some(snapshot);
        // No subscribers yet is perfectly normal.
        let _ = self.updates.send(update);
        Ok(())
    }

    /// Atomically take the current frame and subscribe to *future* changes.
    fn subscribe(&self) -> (Option<Frame>, broadcast::Receiver<Frame>) {
        let current = self.current.lock().unwrap();
        (current.clone(), self.updates.subscribe())
    }
}

/// Dropping the handle revokes the link and closes all its connections.
pub struct Publisher {
    live: Arc<Live>,
    status: watch::Receiver<io::Result<Option<String>>>,
}

impl Publisher {
    pub fn start(relay: RelayChoice) -> io::Result<Self> {
        if !matches!(relay, RelayChoice::Default) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Observer links require the default relays",
            ));
        }
        let live = Arc::new(Live::new());
        let (tx, status) = watch::channel(Ok(None));
        let shared = live.clone();
        spawn(async move {
            let run = async {
                let endpoint = bind(true).await?;
                let listen = async {
                    timeout(ONLINE, endpoint.online())
                        .await
                        .map_err(|_| io::ErrorKind::TimedOut)?;
                    let _ = tx.send(Ok(Some(encode(&endpoint.addr())?)));
                    serve(&endpoint, &shared).await
                };
                let result = tokio::select! {
                    _ = tx.closed() => Ok(()),
                    result = listen => result,
                };
                let _ = timeout(Duration::from_secs(2), endpoint.close()).await;
                result
            };
            if let Err(e) = run.await {
                let _ = tx.send(Err(e));
            }
        })?;
        Ok(Self { live, status })
    }

    /// Returns None while the independent relay connection is starting.
    pub fn token(&self) -> io::Result<Option<String>> {
        if self.stopped() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        self.status
            .borrow()
            .as_ref()
            .cloned()
            .map_err(|e| io::Error::new(e.kind(), e.to_string()))
    }

    pub fn stopped(&self) -> bool {
        self.status.has_changed().is_err()
    }

    /// Each message must be a self-contained, public snapshot.
    pub fn publish(&self, bytes: Vec<u8>) -> io::Result<()> {
        let frame = Arc::new(bytes);
        self.live.publish(frame.clone(), frame)
    }

    /// Send an incremental update only to current viewers. Anyone connecting
    /// late or skipping stale updates receives the corresponding snapshot.
    pub fn publish_update(&self, snapshot: Vec<u8>, update: Vec<u8>) -> io::Result<()> {
        self.live.publish(Arc::new(snapshot), Arc::new(update))
    }
}

async fn serve(endpoint: &Endpoint, live: &Live) -> io::Result<()> {
    let mut subscribers = FuturesUnordered::new();
    loop {
        tokio::select! {
            incoming = endpoint.accept() => {
                let Some(incoming) = incoming else { return Err(io::ErrorKind::NotConnected.into()) };
                subscribers.push(send_live(incoming, live));
            }
            Some(_) = subscribers.next(), if !subscribers.is_empty() => {}
        }
    }
}

async fn send_live(incoming: Incoming, live: &Live) -> Option<()> {
    let handshake = async {
        let conn = incoming.await.ok()?;
        let send = conn.open_uni().await.ok()?;
        Some((conn, send))
    };
    let (conn, mut send) = timeout(CONNECT, handshake).await.ok()??;
    let (mut current, mut updates) = live.subscribe();
    loop {
        if let Some(frame) = current.take() {
            let write = async {
                send.write_all(&(frame.len() as u32).to_be_bytes())
                    .await
                    .ok()?;
                send.write_all(&frame).await.ok()
            };
            timeout(TRANSFER, write).await.ok()??;
        }
        tokio::select! {
            _ = conn.closed() => return None,
            next = updates.recv() => match next {
                Ok(frame) => current = Some(frame),
                // Skip stale frames on this connection only.
                Err(broadcast::error::RecvError::Lagged(_)) => (current, updates) = live.subscribe(),
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}

/// A read-only connection with no game session, player key or local archive.
pub struct Viewer {
    frames: Mutex<mpsc::Receiver<io::Result<Vec<u8>>>>,
}

impl Viewer {
    pub fn connect(token: &str) -> io::Result<Self> {
        let addr = decode(token)?;
        let (tx, frames) = mpsc::channel(BACKLOG);
        spawn(async move {
            let run = async {
                let endpoint = bind(false).await?;
                let result = tokio::select! {
                    _ = tx.closed() => Ok(()),
                    result = receive(&endpoint, addr, &tx) => result,
                };
                let _ = timeout(Duration::from_secs(2), endpoint.close()).await;
                result
            };
            if let Err(e) = run.await {
                let _ = tx.send(Err(e)).await;
            }
        })?;
        Ok(Self {
            frames: Mutex::new(frames),
        })
    }

    pub fn try_recv(&self) -> io::Result<Option<Vec<u8>>> {
        match self.frames.lock().unwrap().try_recv() {
            Ok(frame) => frame.map(Some),
            Err(mpsc::error::TryRecvError::Empty) => Ok(None),
            Err(mpsc::error::TryRecvError::Disconnected) => Err(io::ErrorKind::NotConnected.into()),
        }
    }
}

async fn receive(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    tx: &mpsc::Sender<io::Result<Vec<u8>>>,
) -> io::Result<()> {
    let connect = async {
        let conn = endpoint
            .connect(addr, ALPN)
            .await
            .map_err(io::Error::other)?;
        let recv = conn.accept_uni().await.map_err(io::Error::other)?;
        Ok::<_, io::Error>((conn, recv))
    };
    let (_conn, mut recv) = timeout(CONNECT, connect)
        .await
        .map_err(|_| io::ErrorKind::TimedOut)??;
    loop {
        let data = read_frame(&mut recv).await?;
        if tx.send(Ok(data)).await.is_err() {
            return Ok(());
        }
    }
}

async fn read_frame(recv: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    // A quiet table is fine. Once a frame starts, bound the whole transfer,
    // including incomplete length prefixes. iroh handles idle disconnects.
    let mut header = [0; 4];
    recv.read_exact(&mut header[..1]).await?;
    let rest = async {
        recv.read_exact(&mut header[1..]).await?;
        let len = u32::from_be_bytes(header) as usize;
        if !(1..=MAX_FRAME).contains(&len) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut data = vec![0; len];
        recv.read_exact(&mut data).await?;
        Ok(data)
    };
    timeout(TRANSFER, rest)
        .await
        .map_err(|_| io::ErrorKind::TimedOut)?
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[tokio::test]
    async fn malformed_sizes_and_partial_frames_are_rejected() {
        for len in [0, MAX_FRAME as u32 + 1, u32::MAX] {
            let bytes = len.to_be_bytes();
            assert_eq!(
                read_frame(&mut &bytes[..]).await.unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        for bytes in [&[0, 0][..], &[0, 0, 0, 2, 1]] {
            assert_eq!(
                read_frame(&mut &bytes[..]).await.unwrap_err().kind(),
                io::ErrorKind::UnexpectedEof
            );
        }
    }

    #[test]
    fn link_is_distinct_from_a_ticket_and_contains_only_a_trusted_relay_and_id() {
        let id = iroh::SecretKey::from_bytes(&[9; 32]).public();
        let local = EndpointAddr::new(id).with_ip_addr("127.0.0.1:1234".parse().unwrap());
        assert!(encode(&local).is_err());
        assert!(
            encode(
                &local
                    .clone()
                    .with_relay_url("https://example.com".parse().unwrap())
            )
            .is_err()
        );
        for relay in relays() {
            let token = encode(&local.clone().with_relay_url(relay.clone())).unwrap();
            assert_eq!(token.len(), 55);
            assert!(token.parse::<crate::Ticket>().is_err());
            assert_eq!(
                decode(&token).unwrap(),
                EndpointAddr::new(id).with_relay_url(relay)
            );
            assert!(Viewer::connect(&token.to_ascii_uppercase()).is_err());
            assert!(Viewer::connect(&(token + "x")).is_err());
        }
        let bad_index = format!("v1{}", BASE32_NOPAD.encode(&[255; 33]).to_ascii_lowercase());
        assert!(Viewer::connect(&bad_index).is_err());
        assert!(Viewer::connect(&crate::Ticket::new(local).to_string()).is_err());
        assert!(Viewer::connect("").is_err());
        assert!(Publisher::start(RelayChoice::Disabled).is_err());
        assert!(Publisher::start(RelayChoice::Custom(vec![])).is_err());
    }

    #[test]
    fn slow_viewer_resubscribes_at_current_snapshot() {
        let live = Live::new();
        let (_, mut slow) = live.subscribe();
        let (_, mut fast) = live.subscribe();
        for i in 0..=BACKLOG as u8 {
            live.publish(Arc::new(vec![i]), Arc::new(vec![0, i]))
                .unwrap();
            assert_eq!(*fast.try_recv().unwrap(), [0, i]);
        }
        assert!(matches!(
            slow.try_recv(),
            Err(broadcast::error::TryRecvError::Lagged(_))
        ));
        assert!(live.publish(Arc::new(vec![]), Arc::new(vec![1])).is_err());
        assert!(
            live.publish(Arc::new(vec![1]), Arc::new(vec![0; MAX_FRAME + 1]))
                .is_err()
        );
        let (snapshot, mut current) = live.subscribe();
        assert_eq!(*snapshot.unwrap(), [BACKLOG as u8]);
        assert!(matches!(
            current.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        ));
    }

    async fn local_endpoint() -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .bind_addr((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await
            .unwrap()
    }

    async fn join(addr: EndpointAddr) -> mpsc::Receiver<io::Result<Vec<u8>>> {
        let endpoint = local_endpoint().await;
        let (tx, rx) = mpsc::channel(BACKLOG);
        tokio::spawn(async move {
            tokio::select! {
                _ = tx.closed() => {}
                _ = receive(&endpoint, addr, &tx) => {}
            }
            endpoint.close().await;
        });
        rx
    }

    #[tokio::test]
    async fn multiple_read_only_connections_join_live_and_close_together() {
        timeout(Duration::from_secs(15), async {
            let endpoint = local_endpoint().await;
            let addr = EndpointAddr::new(endpoint.id()).with_ip_addr(endpoint.bound_sockets()[0]);
            let (tx, status) = watch::channel(Ok(None));
            let publisher = Publisher {
                live: Arc::new(Live::new()),
                status,
            };
            let live = publisher.live.clone();
            let task = tokio::spawn(async move {
                tokio::select! {
                    _ = tx.closed() => {}
                    _ = serve(&endpoint, &live) => panic!("unexpected server shutdown"),
                }
                endpoint.close().await;
            });
            let probe = local_endpoint().await;
            assert!(probe.connect(addr.clone(), crate::ALPN).await.is_err());
            probe.close().await;
            publisher.publish(vec![1]).unwrap();
            let mut first = join(addr.clone()).await;
            let mut second = join(addr.clone()).await;
            assert_eq!(first.recv().await.unwrap().unwrap(), [1]);
            assert_eq!(second.recv().await.unwrap().unwrap(), [1]);
            publisher.publish_update(vec![2], vec![0, 2]).unwrap();
            assert_eq!(first.recv().await.unwrap().unwrap(), [0, 2]);
            assert_eq!(second.recv().await.unwrap().unwrap(), [0, 2]);
            drop(first);
            let mut late = join(addr).await;
            assert_eq!(late.recv().await.unwrap().unwrap(), [2]);
            publisher.publish_update(vec![3], vec![0, 3]).unwrap();
            assert_eq!(second.recv().await.unwrap().unwrap(), [0, 3]);
            assert_eq!(late.recv().await.unwrap().unwrap(), [0, 3]);
            drop(publisher);
            assert!(second.recv().await.is_none());
            assert!(late.recv().await.is_none());
            task.await.unwrap();
        })
        .await
        .unwrap();
    }
}
