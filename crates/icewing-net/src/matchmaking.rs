//! Public search is independent of the game protocol. Only a temporary endpoint
//! is announced. A private iroh stream negotiates one seat before starting play.
mod nostr;
mod pairing;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{StreamExt, stream::FuturesUnordered};
use icewing_core::rules::mission::Scenario;
use iroh::{Endpoint, EndpointId, SecretKey, endpoint::presets};
use n0_future::time::{Instant, interval, timeout};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

use crate::{PROTO_VERSION, Ticket};

const MATCH_ALPN: &[u8] = b"icewing-match/4";
const MAX_LINKS: usize = 24;
const OFFLINE_LIMIT: Duration = Duration::from_secs(40);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Quick,
    Host,
    Browse,
}

impl Kind {
    fn accepts(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Quick, Self::Quick) | (Self::Host, Self::Browse) | (Self::Browse, Self::Host)
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Opponents {
    #[default]
    All,
    ExcludePhones,
}

/// Exchanged privately in the search handshake, never in the public advert.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Preferences {
    pub is_phone: bool,
    pub opponents: Opponents,
    /// None is an ordinary game. Never put this selection in the public advert.
    pub campaign: Option<Scenario>,
}

impl Preferences {
    fn compatible(self, other: Self) -> bool {
        self.campaign == other.campaign
            && (!other.is_phone || self.opponents == Opponents::All)
            && (!self.is_phone || other.opponents == Opponents::All)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Advert {
    id: EndpointId,
    kind: Kind,
}

enum Discovery {
    Up,
    Down,
    Peer(Advert),
}

#[derive(Clone, Debug)]
pub struct Table {
    pub id: String,
    pub name: String,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Connecting,
    Searching,
    Offer {
        name: String,
        remaining: u32,
        accepted: bool,
    },
    Starting,
}

#[derive(Default, Debug, Clone)]
pub struct View {
    pub online: usize,
    pub elapsed: u32,
    pub tables: Vec<Table>,
    pub stage: Stage,
    pub generation: u64,
}

pub type Invitation = oneshot::Sender<Ticket>;

pub enum Event {
    /// Both accepted. Start the regular host and send its ticket privately.
    Prepare {
        guest: EndpointId,
        browser_data: Option<[u8; 32]>,
        reply: Invitation,
    },
    Hosted,
    Join(Ticket),
    Failed(String),
}

struct Offer {
    name: String,
    deadline: Instant,
    answer: Option<oneshot::Sender<bool>>,
}

#[derive(Default)]
struct State {
    online: usize,
    contacts: BTreeSet<EndpointId>,
    tables: BTreeMap<EndpointId, (String, oneshot::Sender<()>)>,
    generation: u64,
    offer: Option<Offer>,
    reserved: bool,
    starting: bool,
    event: Option<Event>,
}

type Shared = Arc<Mutex<State>>;

/// UI reads snapshots synchronously. A dropped handle cancels the entire
/// future tree, including discovery, dials, incoming requests and offers.
pub struct Matchmaker {
    state: Shared,
    started: Instant,
    _cancel: oneshot::Sender<()>,
}

impl Matchmaker {
    pub fn start(
        kind: Kind,
        preferences: Preferences,
        name: String,
        data: [u8; 32],
        browser_data: Option<[u8; 32]>,
        guest_key: &[u8; 32],
    ) -> Result<Self, String> {
        if preferences.campaign.is_some_and(|s| !s.is_campaign()) {
            return Err("Choose a campaign battle or a standard game.".to_owned());
        }
        let state = Shared::default();
        let (cancel, stopped) = oneshot::channel();
        let shared = state.clone();
        let guest = SecretKey::from_bytes(guest_key).public();
        let task = async move {
            tokio::select! {
                _ = stopped => {}
                result = run(kind, preferences, name, data, guest, browser_data, &shared) => {
                    shared.lock().unwrap().event = Some(result.unwrap_or_else(Event::Failed));
                }
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            std::thread::Builder::new()
                .name("icewing-match".into())
                .spawn(move || runtime.block_on(task))
                .map_err(|e| e.to_string())?;
        }
        #[cfg(target_arch = "wasm32")]
        n0_future::task::spawn(task);
        Ok(Self {
            state,
            started: Instant::now(),
            _cancel: cancel,
        })
    }

    pub fn poll(&self, view: &mut View) -> Option<Event> {
        let mut state = self.state.lock().unwrap();
        view.elapsed = self.started.elapsed().as_secs() as u32;
        view.online = state.online;
        view.generation = state.generation;
        view.tables = state
            .tables
            .iter()
            .map(|(id, (name, _))| Table {
                id: id.to_string(),
                name: name.clone(),
            })
            .collect();
        view.stage = if state.starting {
            Stage::Starting
        } else if let Some(offer) = &state.offer {
            Stage::Offer {
                name: offer.name.clone(),
                remaining: offer
                    .deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .div_ceil(1000) as u32,
                accepted: offer.answer.is_none(),
            }
        } else if state.online > 0 || !state.tables.is_empty() {
            Stage::Searching
        } else {
            Stage::Connecting
        };
        state.event.take()
    }

    pub fn choose(&self, id: &str) {
        let Ok(id) = id.parse::<EndpointId>() else {
            return;
        };
        let mut state = self.state.lock().unwrap();
        if !state.reserved
            && !state.starting
            && let Some((_, request)) = state.tables.remove(&id)
        {
            let _ = request.send(());
        }
    }

    pub fn answer(&self, view: &View, yes: bool) {
        let mut state = self.state.lock().unwrap();
        if view.generation == state.generation
            && let Some(offer) = &mut state.offer
            && let Some(answer) = offer.answer.take()
        {
            let _ = answer.send(yes);
        }
    }
}

struct Queue<'a> {
    endpoint: &'a Endpoint,
    state: &'a Shared,
    kind: Kind,
    preferences: Preferences,
    name: String,
    data: [u8; 32],
    guest: EndpointId,
    browser_data: Option<[u8; 32]>,
}

impl Queue<'_> {
    fn topic(&self) -> String {
        format!(
            "icewing-match-v4-{}-{}",
            PROTO_VERSION,
            data_encoding::HEXLOWER.encode(&self.data)
        )
    }
}

async fn run(
    kind: Kind,
    preferences: Preferences,
    name: String,
    data: [u8; 32],
    guest: EndpointId,
    browser_data: Option<[u8; 32]>,
    shared: &Shared,
) -> Result<Event, String> {
    let builder = Endpoint::builder(presets::N0);
    #[cfg(not(target_arch = "wasm32"))]
    let builder = builder.clear_ip_transports();
    let endpoint = builder
        .alpns(vec![MATCH_ALPN.to_vec()])
        .bind()
        .await
        .map_err(|_| "Could not open the matchmaking connection.")?;
    timeout(OFFLINE_LIMIT, endpoint.online())
        .await
        .map_err(|_| "Cannot reach the game relay. Check your internet connection.")?;
    let queue = Queue {
        endpoint: &endpoint,
        state: shared,
        kind,
        preferences,
        name,
        data,
        guest,
        browser_data,
    };
    let (tx, rx) = mpsc::channel(64);
    let discovery = nostr::run(
        queue.topic(),
        Advert {
            id: endpoint.id(),
            kind,
        },
        tx,
    );
    let result = tokio::select! {
        _ = discovery => Err("Public relays declined the search. Try later or use an invite code.".into()),
        result = search(&queue, rx) => result,
    };
    let _ = timeout(Duration::from_secs(1), endpoint.close()).await;
    result
}

async fn search(queue: &Queue<'_>, mut rx: mpsc::Receiver<Discovery>) -> Result<Event, String> {
    let mut links = FuturesUnordered::new();
    let mut recent = BTreeMap::new();
    let mut offline_since = Some(Instant::now());
    let mut online: usize = 0;
    let mut maintenance = interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            incoming = queue.endpoint.accept() => {
                let Some(incoming) = incoming else { return Err("The matchmaking connection closed.".into()) };
                if links.len() >= MAX_LINKS {
                    incoming.refuse();
                } else {
                    links.push(pairing::contact(queue, pairing::Route::Incoming(Box::new(incoming))));
                }
            }
            Some(result) = links.next(), if !links.is_empty() => {
                if let Some(event) = result { return Ok(event); }
            }
            update = rx.recv() => {
                match update {
                    Some(Discovery::Up) => online += 1,
                    Some(Discovery::Down) => online = online.saturating_sub(1),
                    Some(Discovery::Peer(peer)) => {
                        if !queue.kind.accepts(peer.kind) || peer.id == queue.endpoint.id()
                            || links.len() >= MAX_LINKS / 2 || recent.contains_key(&peer.id)
                            || queue.state.lock().unwrap().contacts.contains(&peer.id) {
                            continue;
                        }
                        if recent.len() < MAX_LINKS * 2 {
                            recent.insert(peer.id, Instant::now());
                            links.push(pairing::contact(queue, pairing::Route::Dial(peer.id.into())));
                        }
                        continue;
                    }
                    None => return Err("No public matchmaking relays available. Try an invite code.".into()),
                }
                queue.state.lock().unwrap().online = online;
                offline_since = (online == 0).then(Instant::now);
            }
            _ = maintenance.tick() => {
                recent.retain(|_, time| time.elapsed() < Duration::from_secs(15));
                if offline_since.is_some_and(|start| start.elapsed() >= OFFLINE_LIMIT) &&
                    queue.state.lock().unwrap().contacts.is_empty() {
                    return Err("Could not reach the public matchmaking relays. Try later or use an invite code.".into());
                }
            }
        }
    }
}
