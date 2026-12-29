//! A shared link belongs to one participant in one game. Only the local
//! projection sees the session. A new viewer always starts at the current table.
use std::io;

use bevy::prelude::*;
use icewing_core::{GameId, PlayerId, state::Digest};
use icewing_net::{LinkState, RelayChoice, Session, observer::Publisher};
use serde::{Deserialize, Serialize};

use super::{Director, MatchClock, Packet, bridge::Projection};
use crate::{game::Game, text::PlayerNames};

#[cfg(not(target_arch = "wasm32"))]
fn url(token: &str) -> String {
    format!("https://emilianekice.github.io/ICE-Wing/play/#watch={token}")
}
#[cfg(target_arch = "wasm32")]
use crate::web::observer_link as url;

/// Wire data for icewing-observer/1. No log offsets, player tickets or
/// archive requests. A clock tick alone never retransmits the board.
#[derive(Serialize, Deserialize)]
struct Message {
    clock: MatchClock,
    mat: String,
    cut: bool,
    packet: Option<Box<Packet>>,
}

impl Message {
    fn encode(&self) -> io::Result<Vec<u8>> {
        postcard::to_allocvec(self).map_err(io::Error::other)
    }

    fn apply(bytes: &[u8], viewer: &mut Director, mat: &mut String) -> io::Result<()> {
        let (msg, tail) = postcard::take_from_bytes::<Self>(bytes).map_err(io::Error::other)?;
        if !tail.is_empty()
            || (msg.cut && msg.packet.is_none())
            || (!msg.cut && viewer.history.is_empty())
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        viewer.clock = Some(msg.clock);
        *mat = msg.mat;
        if let Some(packet) = msg.packet {
            if msg.cut {
                viewer.focus_frame = true;
                viewer.recent.clear();
            }
            viewer.push(*packet);
        }
        Ok(())
    }
}

struct Table {
    id: GameId,
    count: usize,
    hash: Digest,
    names: PlayerNames,
    clock: MatchClock,
    mat: String,
    view: Projection,
    resync: bool,
}

impl Table {
    fn new(s: &Session, names: &PlayerNames) -> Self {
        Self {
            id: s.state().game_id,
            count: s.log().len(),
            hash: s.confirmed_hash(),
            names: names.clone(),
            clock: MatchClock::from_session(s),
            mat: s.host_mat().unwrap_or_default().into(),
            view: Projection::new(s.state().clone(), names),
            resync: false,
        }
    }

    fn message(&self, cut: bool, packet: Option<Packet>) -> io::Result<Vec<u8>> {
        Message {
            clock: self.clock,
            mat: self.mat.clone(),
            cut,
            packet: packet.map(Box::new),
        }
        .encode()
    }

    fn snapshot(&self) -> io::Result<Vec<u8>> {
        // current() strips the cue and transition effects, even on a late join
        // immediately after a move or a shot.
        self.message(true, Some(self.view.current()))
    }

    fn update(
        &mut self,
        s: &Session,
        names: &PlayerNames,
        mut send: impl FnMut(Vec<u8>, Option<Vec<u8>>) -> io::Result<()>,
    ) -> io::Result<()> {
        // Never replay the catch-up log, or send a guest's older local save
        // while it waits for the host to confirm the new position.
        if !s.is_live() && s.me() == PlayerId::Guest {
            self.resync = true;
            let clock = MatchClock::from_session(s);
            if self.clock != clock {
                self.clock = clock;
                send(self.snapshot()?, Some(self.message(false, None)?))?;
            }
            return Ok(());
        }
        if self.resync
            || self.count > s.log().len()
            || (self.count > 0 && s.log()[self.count - 1].hash_after != self.hash)
            || (self.count == s.log().len() && self.hash != s.confirmed_hash())
        {
            *self = Self::new(s, names);
            return send(self.snapshot()?, None);
        }
        let clock = MatchClock::from_session(s);
        let mat = s.host_mat().unwrap_or_default();
        let metadata = clock != self.clock || mat != self.mat;
        if metadata {
            self.clock = clock;
            mat.clone_into(&mut self.mat);
        }
        let mut sent = false;
        for entry in &s.log()[self.count..] {
            if let Some(packet) = self.view.step(entry, names)? {
                send(self.snapshot()?, Some(self.message(false, Some(packet))?))?;
                sent = true;
            }
        }
        self.count = s.log().len();
        self.hash = s.confirmed_hash();
        if &self.names != names {
            self.names = names.clone();
            if let Some(packet) = self.view.refresh_names(names) {
                return send(self.snapshot()?, Some(self.message(false, Some(packet))?));
            }
        }
        if !sent && metadata {
            send(self.snapshot()?, Some(self.message(false, None)?))?;
        }
        Ok(())
    }
}

struct Broadcast {
    publisher: Publisher,
    table: Table,
    link: Option<String>,
}

impl Broadcast {
    fn start(s: &Session, names: &PlayerNames, relay: &RelayChoice) -> io::Result<Self> {
        let publisher = Publisher::start(relay.clone())?;
        let table = Table::new(s, names);
        publisher.publish(table.snapshot()?)?;
        Ok(Self {
            publisher,
            table,
            link: None,
        })
    }

    fn update(&mut self, s: &Session, names: &PlayerNames) -> io::Result<()> {
        if self.link.is_none() {
            self.link = self.publisher.token()?.as_deref().map(url);
        } else if self.publisher.stopped() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        self.table
            .update(s, names, |snapshot, update| match update {
                Some(change) => self.publisher.publish_update(snapshot, change),
                None => self.publisher.publish(snapshot),
            })
    }
}

#[derive(Resource, Default)]
pub(crate) struct Sharing {
    active: Option<Broadcast>,
    pub error: Option<&'static str>,
}

impl Sharing {
    pub fn link(&self) -> Option<&str> {
        self.active.as_ref()?.link.as_deref()
    }

    pub fn active(&self) -> bool {
        self.active.is_some()
    }

    pub fn start(&mut self, game: &Game, relay: &RelayChoice) {
        let Some(s) = &game.session else { return };
        if self.active() {
            return;
        }
        self.error = if !matches!(relay, RelayChoice::Default) {
            Some("Observer links need an internet relay. Local network only is on.")
        } else if game.user_offline
            || game.solo.is_some()
            || s.link_state() == LinkState::Stopped
            || (s.me() == PlayerId::Guest && !s.is_live())
        {
            Some("Connect to the game before sharing an observer link.")
        } else {
            match Broadcast::start(s, &game.names, relay) {
                Ok(active) => {
                    self.active = Some(active);
                    None
                }
                Err(_) => Some("Could not start sharing. Check your connection and try again."),
            }
        };
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }
}

pub(crate) fn broadcast(game: Res<Game>, mut sharing: ResMut<Sharing>) {
    let Some(active) = &mut sharing.active else {
        return;
    };
    let Some(s) = game.session.as_ref().filter(|s| {
        !game.user_offline
            && game.solo.is_none()
            && s.link_state() != LinkState::Stopped
            && active.table.id == s.state().game_id
    }) else {
        sharing.stop();
        return;
    };
    if active.update(s, &game.names).is_err() {
        sharing.stop();
        sharing.error = Some("The live feed stopped. Check your connection and create a new link.");
    }
}

#[derive(Resource)]
pub(super) enum Stream {
    Pending(String),
    Watching(icewing_net::observer::Viewer),
}

impl Stream {
    pub fn receive(
        &mut self,
        viewer: &mut Director,
        settings: &mut ResMut<crate::data_update::AppSettings>,
    ) -> io::Result<()> {
        match self {
            // Wait for the renderer to start. An expensive first GPU setup
            // must not consume the connection timeout or queue stale frames.
            Self::Pending(token) => {
                *self = Self::Watching(icewing_net::observer::Viewer::connect(token)?);
            }
            Self::Watching(stream) => {
                if let Some(bytes) = stream.try_recv()? {
                    Message::apply(&bytes, viewer, &mut settings.mat)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::{
        Action,
        geometry::{BaseSize, Pose},
    };
    use icewing_net::{Role, SessionConfig};

    fn viewer() -> Director {
        Director {
            live_only: true,
            ..default()
        }
    }

    #[test]
    fn both_players_share_the_same_table_without_private_data_or_replay() {
        let cfg = SessionConfig::new(Role::Host, "Aurora");
        let (mut host, mut guest) = Session::local_pair(cfg, "Zenith", None).unwrap();
        guest.poll();
        host.poll();
        assert!(host.is_live() && guest.is_live());
        let mut names = PlayerNames::default();
        names.set(PlayerId::Host, "Aurora");
        names.set(PlayerId::Guest, "Zenith");
        host.propose(Action::Chat {
            text: "PRIVATE-BEFORE".into(),
        });
        host.set_host_mat("kamino");
        guest.poll();
        let mut a = Table::new(&host, &names);
        let mut b = Table::new(&guest, &names);
        let bytes = a.snapshot().unwrap();
        assert_eq!(bytes, b.snapshot().unwrap());
        assert!(!bytes.windows(7).any(|s| s == b"PRIVATE"));
        let mut director = viewer();
        let mut mat = String::new();
        Message::apply(&bytes, &mut director, &mut mat).unwrap();
        assert_eq!(mat, "kamino");
        let frame = &director.history[0].frame;
        assert_eq!(frame.names, ["Aurora", "Zenith"]);
        assert_eq!(frame.state.game_id, GameId::default());
        assert_eq!(frame.state.seq, 0);
        assert!(frame.state.chat.is_empty() && frame.state.dials.is_empty());
        assert!(frame.cue.is_none());
        guest.propose(Action::Chat {
            text: "PRIVATE-AFTER".into(),
        });
        host.poll();
        guest.poll();
        assert_eq!(host.state().chat.len(), 2);
        assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
        for (s, table) in [(&host, &mut a), (&guest, &mut b)] {
            table
                .update(s, &names, |_, _| panic!("private update"))
                .unwrap();
            assert_eq!(table.snapshot().unwrap(), bytes);
        }
        host.set_host_mat("tatooine");
        a.update(&host, &names, |snapshot, update| {
            let change = update.unwrap();
            assert!(change.len() < snapshot.len());
            Message::apply(&change, &mut director, &mut mat)?;
            assert!(Message::apply(&change, &mut viewer(), &mut mat).is_err());
            Ok(())
        })
        .unwrap();
        assert_eq!(mat, "tatooine");
        assert_eq!(director.history.len(), 1);
        assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
        let mut extra = bytes;
        extra.push(0);
        assert!(Message::apply(&extra, &mut director, &mut mat).is_err());
        assert_eq!(mat, "tatooine");
    }

    #[test]
    fn late_join_and_resync_have_no_log_or_transition_effects() {
        let mut config = SessionConfig::new(Role::Host, "Aurora");
        config.scripted = true;
        config.relay = RelayChoice::Disabled;
        config.bind = Some("127.0.0.1:0".parse().unwrap());
        let mut s = Session::start(config).unwrap();
        let names = PlayerNames::default();
        let mut table = Table::new(&s, &names);
        let mut first = viewer();
        let mut mat = String::new();
        Message::apply(&table.snapshot().unwrap(), &mut first, &mut mat).unwrap();
        s.propose(Action::SpawnTestShip {
            owner: PlayerId::Host,
            size: BaseSize::Small,
            pose: Pose::new(0, 0, 0),
            name: "Scout".into(),
        });
        s.propose(Action::Chat {
            text: "PRIVATE-TEXT".into(),
        });
        let hash = s.confirmed_hash();
        let mut count = 0;
        table
            .update(&s, &names, |snapshot, update| {
                count += 1;
                Message::apply(&update.unwrap(), &mut first, &mut mat)?;
                let mut late = viewer();
                Message::apply(&snapshot, &mut late, &mut mat)?;
                let packet = &late.history[0];
                assert_eq!(packet.frame.roster[&1].name, "Scout");
                assert!(packet.frame.cue.is_none() && packet.anims.is_empty());
                assert!(packet.frame.state.players.iter().all(|p| p.undo.is_empty()));
                assert_eq!(first.history[0].frame.roster, packet.frame.roster);
                Ok(())
            })
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(hash, s.confirmed_hash());
        assert!(s.state().validate().is_ok());
        table.resync = true;
        let mut resets = 0;
        table
            .update(&s, &names, |snapshot, delta| {
                resets += 1;
                assert!(delta.is_none());
                assert!(!snapshot.windows(7).any(|s| s == b"PRIVATE"));
                Message::apply(&snapshot, &mut first, &mut mat)
            })
            .unwrap();
        assert_eq!(resets, 1);
        assert_eq!(first.history.len(), 1);
        assert!(first.focus_frame);
    }

    #[test]
    fn only_observer_links_select_a_viewer() {
        use crate::args::Args;
        let parse = |args: &[&str]| Args::parse(args.iter().map(|s| s.to_string()));
        let link = url("v1example");
        let args = parse(&["--watch", &link]).unwrap();
        assert!(args.view_only());
        assert_eq!(args.watch_token.as_deref(), Some("v1example"));
        assert!(icewing_net::observer::Viewer::connect("v1example").is_err());
        for other in ["--host", "--observer", "--observer-pipe", "--no-relay"] {
            assert!(parse(&["--watch", &link, other]).is_err());
        }
        assert!(parse(&["--watch", "profile/saves/local.icesave"]).is_err());
        assert!(parse(&["--watch", &link, "--observe-save", "secret.icesave"]).is_err());
        assert!(parse(&["--watch", &link, "--join", "invite"]).is_err());
        assert!(link.parse::<icewing_net::Ticket>().is_err());
    }
}
