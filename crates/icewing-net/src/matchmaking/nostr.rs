//! NIP-01. Publiczne jest wyłącznie ogłoszenie o tymczasowym punkcie kontaktowym.
//! Każda próba szukania dostaje nowy klucz Nostr. Adres ewentualnego przeciwnika
//! traktujemy jako wskazówkę, tożsamość weryfikuje dopiero połączenie iroh.

use data_encoding::HEXLOWER;
use futures_util::{SinkExt, StreamExt};
use k256::schnorr::{Signature, SigningKey, VerifyingKey};
use n0_future::time::{Duration, Instant, SystemTime, sleep, sleep_until, timeout};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc::Sender;

use super::{Advert, Discovery, Kind};

const RELAYS: [&str; 2] = ["wss://nos.lol", "wss://offchain.pub"];
const EVENT_KIND: u16 = 24571; // 20000..30000 = ephemeral
const SUB: &str = "icewing";
const REFRESH: Duration = Duration::from_secs(50);
const TIMEOUT: Duration = Duration::from_secs(12);
const MAX_BYTES: usize = 4096;

pub(super) async fn run(topic: String, me: Advert, tx: Sender<Discovery>) {
    // Nie uruchamiamy niezależnych zadań. Anulowanie szukania zamyka oba gniazda.
    futures_util::future::join_all(RELAYS.map(|url| run_relay(url, &topic, me, &tx))).await;
}

pub(super) async fn run_relay(url: &str, topic: &str, me: Advert, tx: &Sender<Discovery>) {
    let Ok(key) = SigningKey::from_bytes(&crate::random_bytes::<32>()) else {
        return;
    };
    let mut delay = 5u64;
    loop {
        let mut online = false;
        let started = Instant::now();
        let result = tokio::select! {
            _ = tx.closed() => return,
            result = session(url, topic, me, &key, tx, &mut online) => result,
        };
        if online && tx.send(Discovery::Down).await.is_err() {
            return;
        }
        if result == Err(Failure::Refused) {
            // Twarda odmowa / limit operatora. Nie powtarzamy podczas tego wyszukiwania.
            tracing::debug!(url, "discovery relay declined subscription or announcement");
            return;
        }
        if online && started.elapsed() >= REFRESH {
            delay = 5;
        }
        let jitter = u64::from(crate::random_bytes::<1>()[0]) * 10;
        tokio::select! {
            _ = tx.closed() => return,
            _ = sleep(Duration::from_millis(delay * 1000 + jitter)) => {}
        }
        delay = (delay * 2).min(120);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Disconnect,
    Refused,
}

async fn session(
    url: &str,
    topic: &str,
    me: Advert,
    key: &SigningKey,
    tx: &Sender<Discovery>,
    online: &mut bool,
) -> Result<(), Failure> {
    let mut socket = timeout(TIMEOUT, connect(url))
        .await
        .ok()
        .flatten()
        .ok_or(Failure::Disconnect)?;
    let filter = json!({"kinds":[EVENT_KIND], "#t":[topic], "limit":0});
    send(&mut socket, json!(["REQ", SUB, filter])).await?;
    let mut listening = false;
    loop {
        let event = Event::signed(key, topic, me, now()).ok_or(Failure::Disconnect)?;
        send(&mut socket, json!(["EVENT", event])).await?;
        let sent = Instant::now();
        let mut accepted = false;
        let mut remaining = 128u8;
        loop {
            let ready = listening && accepted;
            if ready && !*online {
                tx.send(Discovery::Up)
                    .await
                    .map_err(|_| Failure::Disconnect)?;
                *online = true;
            }
            let deadline = sent + if ready { REFRESH } else { TIMEOUT };
            let text = tokio::select! {
                _ = sleep_until(deadline) => {
                    if ready {
                        break;
                    }
                    return Err(Failure::Disconnect);
                }
                text = receive(&mut socket) => text.ok_or(Failure::Disconnect)?,
            };
            // Twardy limit pracy na jeden okres odświeżenia, także dla błędnych ramek.
            remaining = remaining.checked_sub(1).ok_or(Failure::Disconnect)?;
            match reply(&text, &event.id, topic, now()) {
                Reply::Accepted => accepted = true,
                Reply::Listening => listening = true,
                Reply::Refused => return Err(Failure::Refused),
                Reply::Peer(peer) if peer.id != me.id => {
                    let _ = tx.try_send(Discovery::Peer(peer));
                }
                _ => {}
            }
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    id: String,
    pubkey: String,
    created_at: u64,
    kind: u16,
    tags: ((String, String), (String, Kind)),
    content: String,
    sig: String,
}

impl Event {
    fn digest(&self) -> [u8; 32] {
        let canonical = json!([
            0,
            self.pubkey,
            self.created_at,
            self.kind,
            self.tags,
            self.content
        ]);
        Sha256::digest(canonical.to_string().as_bytes()).into()
    }

    fn signed(key: &SigningKey, topic: &str, me: Advert, created_at: u64) -> Option<Self> {
        let mut event = Self {
            id: String::new(),
            pubkey: HEXLOWER.encode(&key.verifying_key().to_bytes()),
            created_at,
            kind: EVENT_KIND,
            tags: (("t".into(), topic.into()), ("m".into(), me.kind)),
            content: me.id.to_string(),
            sig: String::new(),
        };
        let digest = event.digest();
        let signature = key
            .sign_prehash_with_aux_rand(&digest, &crate::random_bytes())
            .ok()?;
        event.id = HEXLOWER.encode(&digest);
        event.sig = HEXLOWER.encode(&signature.to_bytes());
        Some(event)
    }

    fn verified(self, topic: &str, now: u64) -> Option<Advert> {
        let ((tag, room), (mode, kind)) = &self.tags;
        if self.kind != EVENT_KIND
            || tag != "t"
            || room != topic
            || mode != "m"
            || self.created_at.abs_diff(now) > 60
            || self.content.len() != 64
        {
            return None;
        }
        let digest = self.digest();
        if self.id != HEXLOWER.encode(&digest) {
            return None;
        }
        // k256 0.13 expects exactly 32 and 64 bytes even for fallible decoders.
        let public: [u8; 32] = HEXLOWER
            .decode(self.pubkey.as_bytes())
            .ok()?
            .try_into()
            .ok()?;
        let signature: [u8; 64] = HEXLOWER.decode(self.sig.as_bytes()).ok()?.try_into().ok()?;
        let key = VerifyingKey::from_bytes(&public).ok()?;
        key.verify_raw(&digest, &Signature::try_from(signature.as_slice()).ok()?)
            .ok()?;
        Some(Advert {
            id: self.content.parse().ok()?,
            kind: *kind,
        })
    }
}

enum Reply {
    Listening,
    Accepted,
    Peer(Advert),
    Refused,
    Ignore,
}

fn reply(text: &str, pending: &str, topic: &str, now: u64) -> Reply {
    if text.len() > MAX_BYTES {
        return Reply::Ignore;
    }
    let Ok(Value::Array(mut fields)) = serde_json::from_str(text) else {
        return Reply::Ignore;
    };
    match fields.as_slice() {
        [cmd, sub] if cmd == "EOSE" && sub == SUB => Reply::Listening,
        [cmd, sub, _] if cmd == "CLOSED" && sub == SUB => Reply::Refused,
        [cmd, id, Value::Bool(ok), Value::String(detail)] if cmd == "OK" && id == pending => {
            // NIP-01: mute oznacza brak odbiorców zdarzenia efemerycznego.
            if (*ok && !detail.starts_with("warning:"))
                || detail.starts_with("mute:")
                || detail.starts_with("duplicate:")
            {
                Reply::Accepted
            } else {
                Reply::Refused
            }
        }
        [cmd, sub, _] if cmd == "EVENT" && sub == SUB => {
            serde_json::from_value::<Event>(fields.swap_remove(2))
                .ok()
                .and_then(|event| event.verified(topic, now))
                .map_or(Reply::Ignore, Reply::Peer)
        }
        // AUTH jest opcjonalne, klient nie posiada konta.
        _ => Reply::Ignore,
    }
}

#[cfg(not(target_arch = "wasm32"))]
type Socket =
    tokio_websockets::WebSocketStream<tokio_websockets::MaybeTlsStream<tokio::net::TcpStream>>;
#[cfg(target_arch = "wasm32")]
type Socket = ws_stream_wasm::WsStream;

#[cfg(not(target_arch = "wasm32"))]
async fn connect(url: &str) -> Option<Socket> {
    use tokio_websockets::{ClientBuilder, Limits};
    let (ws, _) = ClientBuilder::new()
        .uri(url)
        .ok()?
        .limits(Limits::default().max_payload_len(Some(MAX_BYTES)))
        .connect()
        .await
        .ok()?;
    Some(ws)
}

#[cfg(target_arch = "wasm32")]
async fn connect(url: &str) -> Option<Socket> {
    let (_, ws) = ws_stream_wasm::WsMeta::connect(url, None).await.ok()?;
    Some(ws)
}

async fn send(socket: &mut Socket, value: Value) -> Result<(), Failure> {
    #[cfg(not(target_arch = "wasm32"))]
    let frame = tokio_websockets::Message::text(value.to_string());
    #[cfg(target_arch = "wasm32")]
    let frame = ws_stream_wasm::WsMessage::Text(value.to_string());
    timeout(TIMEOUT, socket.send(frame))
        .await
        .map_err(|_| Failure::Disconnect)?
        .map_err(|_| Failure::Disconnect)
}

#[cfg(not(target_arch = "wasm32"))]
async fn receive(socket: &mut Socket) -> Option<String> {
    loop {
        let frame = socket.next().await?.ok()?;
        if frame.is_close() {
            return None;
        }
        if let Some(text) = frame.as_text() {
            return Some(text.to_owned());
        }
    }
}

#[cfg(target_arch = "wasm32")]
async fn receive(socket: &mut Socket) -> Option<String> {
    match socket.next().await? {
        ws_stream_wasm::WsMessage::Text(text) if text.len() <= MAX_BYTES => Some(text),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(kind: Kind) -> (Advert, Event) {
        let me = Advert {
            id: iroh::SecretKey::from_bytes(&[3; 32]).public(),
            kind,
        };
        let key = SigningKey::from_bytes(&[5; 32]).unwrap();
        (me, Event::signed(&key, "queue", me, 1000).unwrap())
    }

    #[test]
    fn roundtrip_only_transient_endpoint_and_mode_in_this_queue() {
        for kind in [Kind::Quick, Kind::Host, Kind::Browse] {
            let (me, event) = signed(kind);
            assert_eq!(event.content, me.id.to_string());
            assert_eq!(json!(event.tags), json!([["t", "queue"], ["m", kind]]));
            let msg = json!(["EVENT", SUB, event]).to_string();
            let Reply::Peer(peer) = reply(&msg, "", "queue", 1000) else {
                panic!("expected peer");
            };
            assert_eq!(peer.kind, kind);
            assert_eq!(peer.id, me.id);
            assert!(matches!(reply(&msg, "", "other", 1000), Reply::Ignore));
            assert!(matches!(reply(&msg, "", "queue", 1061), Reply::Ignore));
            assert!(matches!(reply(&msg, "", "queue", 939), Reply::Ignore));
        }
    }

    #[test]
    fn rejects_tampered_truncated_or_oversized_input() {
        let (_, mut event) = signed(Kind::Quick);
        event.content = iroh::SecretKey::from_bytes(&[7; 32]).public().to_string();
        event.id = HEXLOWER.encode(&event.digest());
        assert!(event.verified("queue", 1000).is_none());
        let (_, mut event) = signed(Kind::Quick);
        event.sig.truncate(2);
        assert!(event.verified("queue", 1000).is_none());
        let (_, mut event) = signed(Kind::Quick);
        event.pubkey.truncate(2);
        event.id = HEXLOWER.encode(&event.digest());
        assert!(event.verified("queue", 1000).is_none());
        let (_, event) = signed(Kind::Quick);
        let large = format!("{}{}", " ".repeat(MAX_BYTES), json!(["EVENT", SUB, event]));
        assert!(matches!(reply(&large, "", "queue", 1000), Reply::Ignore));
        for (field, invalid) in [
            ("kind", json!(1)),
            ("created_at", json!("1000")),
            ("content", json!({"code": "icewing1"})),
            ("tags", json!([["t", "queue"], ["m", "Unknown"]])),
            ("sig", json!(null)),
        ] {
            let mut fields = json!(["EVENT", SUB, event]);
            fields[2][field] = invalid;
            assert!(matches!(
                reply(&fields.to_string(), "", "queue", 1000),
                Reply::Ignore
            ));
        }
    }

    #[test]
    fn only_counts_this_subscription_and_acknowledgement() {
        let read = |msg: Value| reply(&msg.to_string(), "pending", "queue", 1000);
        assert!(matches!(read(json!(["AUTH", "challenge"])), Reply::Ignore));
        assert!(matches!(read(json!(["EOSE", "unknown"])), Reply::Ignore));
        assert!(matches!(read(json!(["EOSE", SUB])), Reply::Listening));
        assert!(matches!(
            read(json!(["OK", "other", true, ""])),
            Reply::Ignore
        ));
        assert!(matches!(
            read(json!(["OK", "pending", true, ""])),
            Reply::Accepted
        ));
        assert!(matches!(
            read(json!(["OK", "pending", false, "mute: no readers"])),
            Reply::Accepted
        ));
        assert!(matches!(
            read(json!(["OK", "pending", false, "rate-limited:"])),
            Reply::Refused
        ));
        assert!(matches!(
            read(json!(["OK", "pending", true, "warning: quota"])),
            Reply::Refused
        ));
        assert!(matches!(
            read(json!(["CLOSED", SUB, "auth-required:"])),
            Reply::Refused
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn two_searches_discover_each_other_and_drop_their_sockets() {
        use tokio::net::{TcpListener, TcpStream};
        use tokio_websockets::{Message, ServerBuilder, WebSocketStream};

        type Server = WebSocketStream<TcpStream>;

        async fn read(ws: &mut Server) -> Value {
            let msg = ws.next().await.unwrap().unwrap();
            serde_json::from_str(msg.as_text().unwrap()).unwrap()
        }

        async fn write(ws: &mut Server, msg: Value) {
            ws.send(Message::text(msg.to_string())).await.unwrap();
        }

        async fn subscribe(listener: &TcpListener) -> (Server, Value) {
            let (stream, _) = listener.accept().await.unwrap();
            let (_, mut ws) = ServerBuilder::new().accept(stream).await.unwrap();
            assert_eq!(
                read(&mut ws).await,
                json!(["REQ", "icewing",
                {"kinds": [24571], "#t": ["queue"], "limit": 0}])
            );
            write(&mut ws, json!(["AUTH", "optional"])).await;
            write(&mut ws, json!(["EOSE", "icewing"])).await;
            let msg = read(&mut ws).await;
            assert_eq!(msg[0], "EVENT");
            let event = &msg[1];
            assert_eq!(event["kind"], 24571);
            assert_eq!(event["tags"][0], json!(["t", "queue"]));
            let canonical = json!([
                0,
                event["pubkey"],
                event["created_at"],
                event["kind"],
                event["tags"],
                event["content"]
            ]);
            assert_eq!(
                event["id"],
                HEXLOWER.encode(&Sha256::digest(canonical.to_string()))
            );
            write(&mut ws, json!(["OK", event["id"], true, ""])).await;
            // Symulacja echa własnej wiadomości oraz niepoprawnego zdarzenia.
            write(&mut ws, json!(["EVENT", "icewing", event])).await;
            write(&mut ws, json!(["EVENT", "icewing", null])).await;
            (ws, event.clone())
        }

        async fn server(listener: TcpListener) {
            let (mut a, first) = subscribe(&listener).await;
            let (mut b, second) = subscribe(&listener).await;
            assert_ne!(first["pubkey"], second["pubkey"]);
            write(&mut a, json!(["EVENT", "icewing", second])).await;
            write(&mut b, json!(["EVENT", "icewing", first])).await;
            for mut ws in [a, b] {
                if let Some(Ok(frame)) = ws.next().await {
                    assert!(frame.is_close());
                }
            }
        }

        async fn client(url: &str, me: Advert, expected: Advert) {
            let (tx, mut rx) = tokio::sync::mpsc::channel(4);
            tokio::select! {
                _ = run_relay(url, "queue", me, &tx) => panic!("relay disconnected"),
                _ = async {
                    assert!(matches!(rx.recv().await, Some(Discovery::Up)));
                    let Some(Discovery::Peer(peer)) = rx.recv().await else {
                        panic!("missing peer");
                    };
                    assert_eq!(peer.id, expected.id);
                    assert_eq!(peer.kind, expected.kind);
                } => {}
            }
            // Wyjście z select! anuluje szukanie. Serwer sprawdza zamknięcie gniazda.
        }

        timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("ws://{}", listener.local_addr().unwrap());
            let (a, _) = signed(Kind::Host);
            let b = Advert {
                id: iroh::SecretKey::from_bytes(&[8; 32]).public(),
                kind: Kind::Browse,
            };
            tokio::join!(server(listener), client(&url, a, b), client(&url, b, a));
        })
        .await
        .expect("loopback discovery timed out");
    }
}
