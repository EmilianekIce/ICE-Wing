//! Private contact protocol. The announcement is untrusted. Check compatibility
//! again, then exchange game addresses only after both players have accepted.

use iroh::{
    EndpointAddr, EndpointId, RelayUrl,
    endpoint::{Connection, Incoming, RecvStream, SendStream},
};
use n0_future::time::{Instant, timeout};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::sync::oneshot;

use super::{Event, Kind, MATCH_ALPN, Offer, PROTO_VERSION, Preferences, Queue, Shared, Ticket};

const DIAL: Duration = Duration::from_secs(12);
const OFFER: Duration = Duration::from_secs(30);
const START: Duration = Duration::from_secs(50);

pub(super) enum Route {
    Incoming(Box<Incoming>),
    Dial(EndpointAddr),
}

#[derive(Serialize, Deserialize)]
enum Packet {
    Hello {
        proto: u32,
        data: [u8; 32],
        kind: Kind,
        name: String,
    },
    Selected,
    Request,
    Offer,
    Accept,
    Guest(EndpointId, Option<[u8; 32]>),
    Invite(EndpointId, RelayUrl),
    Received,
}

// icewing-match/1 readers through 0.8.4 decode only the first postcard
// value and ignore trailing bytes. Those builds predate phone support.
fn decode(bytes: &[u8]) -> Option<(Packet, Preferences)> {
    let (packet, extra) = postcard::take_from_bytes(bytes).ok()?;
    let preferences = if extra.is_empty() {
        Preferences::default()
    } else {
        let Packet::Hello { .. } = packet else {
            return None;
        };
        let (preferences, []) = postcard::take_from_bytes(extra).ok()? else {
            return None;
        };
        preferences
    };
    Some((packet, preferences))
}

struct Link {
    conn: Connection,
    send: SendStream,
    recv: RecvStream,
}

impl Link {
    async fn send(&mut self, packet: impl Serialize) -> Option<()> {
        let data = postcard::to_stdvec(&packet).ok()?;
        self.send
            .write_all(&(data.len() as u16).to_be_bytes())
            .await
            .ok()?;
        self.send.write_all(&data).await.ok()
    }

    async fn read_packet(&mut self) -> Option<(Packet, Preferences)> {
        let mut size = [0; 2];
        self.recv.read_exact(&mut size).await.ok()?;
        let mut data = [0; 512];
        let bytes = data.get_mut(..u16::from_be_bytes(size) as usize)?;
        self.recv.read_exact(bytes).await.ok()?;
        decode(bytes)
    }

    async fn read(&mut self) -> Option<Packet> {
        Some(self.read_packet().await?.0)
    }

    async fn open(queue: &Queue<'_>, route: Route) -> Option<(Self, String)> {
        let (conn, (send, recv)) = match route {
            Route::Dial(addr) => {
                let conn = queue.endpoint.connect(addr, MATCH_ALPN).await.ok()?;
                let streams = conn.open_bi().await.ok()?;
                (conn, streams)
            }
            Route::Incoming(incoming) => {
                let conn = (*incoming).await.ok()?;
                let streams = conn.accept_bi().await.ok()?;
                (conn, streams)
            }
        };
        let mut link = Self { conn, send, recv };
        let hello = Packet::Hello {
            proto: PROTO_VERSION,
            data: queue.data,
            kind: queue.kind,
            name: queue.name.chars().take(24).collect(),
        };
        link.send((hello, queue.preferences)).await?;
        let (
            Packet::Hello {
                proto,
                data,
                kind,
                name,
            },
            preferences,
        ) = link.read_packet().await?
        else {
            return None;
        };
        if proto != PROTO_VERSION
            || data != queue.data
            || !queue.kind.accepts(kind)
            || !queue.preferences.compatible(preferences)
            || name.trim().is_empty()
            || name.chars().count() > 24
            || name.chars().any(char::is_control)
        {
            return None;
        }
        Some((link, name))
    }
}

/// Each active stream owns one listing and at most one offer. Removal on
/// timeout, decline, cancellation and connection loss follows the same path.
struct Contact<'a> {
    state: &'a Shared,
    peer: EndpointId,
    reserved: bool,
}

impl Drop for Contact<'_> {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap();
        state.contacts.remove(&self.peer);
        state.tables.remove(&self.peer);
        if self.reserved {
            state.reserved = false;
            state.offer = None;
        }
    }
}

impl Contact<'_> {
    async fn negotiate(&mut self, link: &mut Link, kind: Kind, name: String) -> Option<()> {
        match kind {
            Kind::Quick => {}
            Kind::Browse => {
                let (request, selected) = oneshot::channel();
                self.state
                    .lock()
                    .unwrap()
                    .tables
                    .insert(self.peer, (name.clone(), request));
                selected.await.ok()?;
                link.send(Packet::Request).await?;
            }
            Kind::Host => {
                let Packet::Request = link.read().await? else {
                    return None;
                };
            }
        }
        let (answer, local) = oneshot::channel();
        {
            let mut state = self.state.lock().unwrap();
            if state.reserved || state.starting {
                return None;
            }
            self.reserved = true;
            state.reserved = true;
            state.tables.remove(&self.peer);
        }
        // Do not display a match if the other party is already busy.
        timeout(DIAL, async {
            link.send(Packet::Offer).await?;
            let Packet::Offer = link.read().await? else {
                return None;
            };
            Some(())
        })
        .await
        .ok()??;
        {
            let mut state = self.state.lock().unwrap();
            state.generation += 1;
            state.offer = Some(Offer {
                name,
                deadline: Instant::now() + OFFER,
                answer: Some(answer),
            });
        }
        timeout(OFFER, async {
            if !local.await.ok()? {
                return None;
            }
            link.send(Packet::Accept).await?;
            let Packet::Accept = link.read().await? else {
                return None;
            };
            Some(())
        })
        .await
        .ok()?
    }

    async fn handoff(&self, link: &mut Link, queue: &Queue<'_>) -> Option<Event> {
        let host = match queue.kind {
            Kind::Host => true,
            Kind::Browse => false,
            Kind::Quick => queue.endpoint.id() < self.peer,
        };
        if host {
            let Packet::Guest(guest, browser_data) = link.read().await? else {
                return None;
            };
            let (reply, rx) = oneshot::channel();
            self.state.lock().unwrap().event = Some(Event::Prepare {
                guest,
                browser_data,
                reply,
            });
            let ticket = rx.await.ok()?;
            // No direct IP addresses are included with a public match.
            let relay = ticket.addr.relay_urls().next()?.clone();
            link.send(Packet::Invite(ticket.addr.id, relay)).await?;
            let Packet::Received = link.read().await? else {
                return None;
            };
            Some(Event::Hosted)
        } else {
            link.send(Packet::Guest(queue.guest, queue.browser_data))
                .await?;
            let Packet::Invite(id, relay) = link.read().await? else {
                return None;
            };
            if !iroh::defaults::prod::default_relay_map().contains(&relay) {
                return None;
            }
            link.send(Packet::Received).await?;
            link.send.finish().ok()?;
            let _ = timeout(Duration::from_secs(2), link.send.stopped()).await;
            Some(Event::Join(Ticket::new(
                EndpointAddr::new(id).with_relay_url(relay),
            )))
        }
    }
}

pub(super) async fn contact(queue: &Queue<'_>, route: Route) -> Option<Event> {
    let (mut link, name) = timeout(DIAL, Link::open(queue, route)).await.ok()??;
    let peer = link.conn.remote_id();
    // Both sides may dial at the same time. Only one endpoint chooses the
    // stream. Its peer must wait for that choice before reserving a seat.
    let choose = queue.endpoint.id() < peer;
    if !choose {
        let Packet::Selected = timeout(DIAL, link.read()).await.ok()?? else {
            return None;
        };
    }
    if peer == queue.endpoint.id() || !queue.state.lock().unwrap().contacts.insert(peer) {
        return None;
    }
    let mut contact = Contact {
        state: queue.state,
        peer,
        reserved: false,
    };
    if choose {
        timeout(DIAL, link.send(Packet::Selected)).await.ok()??;
    }
    let conn = link.conn.clone();
    tokio::select! {
        _ = conn.closed() => return None,
        result = contact.negotiate(&mut link,queue.kind,name) => result?,
    }
    queue.state.lock().unwrap().starting = true;
    Some(
        timeout(START, contact.handoff(&mut link, queue))
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                Event::Failed(
                    "Could not start the matched game. Try searching again or use an invite code."
                        .into(),
                )
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_preferences_extend_legacy_hello_only() {
        let hello = Packet::Hello {
            proto: PROTO_VERSION,
            data: [1; 32],
            kind: Kind::Quick,
            name: "Aurora".into(),
        };
        let old = postcard::to_stdvec(&hello).unwrap();
        assert_eq!(decode(&old).unwrap().1, Preferences::default());
        let preferences = Preferences {
            is_phone: true,
            opponents: crate::matchmaking::Opponents::ExcludePhones,
            campaign: Some(icewing_core::rules::mission::Scenario::Endor),
        };
        let mut new = postcard::to_stdvec(&(hello, preferences)).unwrap();
        // The old decoder must still see the same hello and display name.
        assert!(matches!(
            postcard::from_bytes::<Packet>(&new),
            Ok(Packet::Hello { name, .. }) if name == "Aurora"
        ));
        assert_eq!(decode(&new).unwrap().1, preferences);
        assert!(decode(&new[..new.len() - 1]).is_none());
        new.push(0);
        assert!(decode(&new).is_none());
        assert!(decode(&postcard::to_stdvec(&(Packet::Offer, preferences)).unwrap()).is_none());
    }
}
