//! Two ordinary sessions, with the wire replaced by a pair of in-process queues.
//! No endpoint, relay, invitation or background runtime is created.
use super::*;
use std::sync::{Mutex, mpsc};

pub(super) enum Transport {
    Online(NetHandle),
    Local {
        peer: mpsc::Sender<NetEvent>,
        inbox: Mutex<mpsc::Receiver<NetEvent>>,
    },
}

impl Transport {
    pub(super) fn send(&self, command: NetCommand) {
        match self {
            Self::Online(net) => net.send(command),
            Self::Local { peer, .. } => match command {
                NetCommand::Send(frame) | NetCommand::SendOn { conn: 1, frame } => {
                    let _ = peer.send(NetEvent::Frame(frame));
                }
                // A local pair has one connection for its entire lifetime.
                NetCommand::SetHello(_)
                | NetCommand::SetOnline(_)
                | NetCommand::Disconnect
                | NetCommand::Shutdown
                | NetCommand::SendOn { .. } => {}
            },
        }
    }

    #[cfg(test)]
    pub(super) fn send_frame(&self, frame: Frame) {
        self.send(NetCommand::Send(frame));
    }

    pub(super) fn try_recv(&self) -> Option<NetEvent> {
        match self {
            Self::Online(net) => net.try_recv(),
            Self::Local { inbox, .. } => inbox.lock().ok()?.try_recv().ok(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn recv_timeout(&self, timeout: Duration) -> Option<NetEvent> {
        match self {
            Self::Online(net) => net.recv_timeout(timeout),
            Self::Local { inbox, .. } => inbox.lock().ok()?.recv_timeout(timeout).ok(),
        }
    }
}

impl Session {
    /// Local play with the same live validation, phase confirmations, log and
    /// roll protocol as a remote game. Only the host persists the public log.
    pub fn local_pair(
        mut config: SessionConfig,
        opponent: &str,
        opponent_secrets: Option<PathBuf>,
    ) -> Result<(Self, Self), SessionError> {
        config.scripted = false;
        config.auto_rolls = true;
        let mut other = SessionConfig::new(Role::Host, opponent);
        other.squad_verifier = config.squad_verifier.clone();
        other.data_hash = config.data_hash;
        other.base_hash = config.base_hash;
        other.yasb_sha = config.yasb_sha;
        other.secrets_path = opponent_secrets;
        other.auto_accept_snapshot = true;
        let (to_host, host_rx) = mpsc::channel();
        let (to_guest, guest_rx) = mpsc::channel();
        let mut guest = Self::open(
            other,
            PlayerId::Guest,
            Some(Transport::Local {
                peer: to_host,
                inbox: Mutex::new(guest_rx),
            }),
        )?;
        let mut host = Self::open(
            config,
            PlayerId::Host,
            Some(Transport::Local {
                peer: to_guest,
                inbox: Mutex::new(host_rx),
            }),
        )?;
        // A missing private file is harmless between rounds. During an
        // unfinished roll or with concealed dials we cannot recreate a
        // commitment. Report it before sync instead of silently waiting.
        for player in [&host, &guest] {
            let st = host.state();
            let missing_roll = st.rolls.iter().any(|(&id, roll)| {
                roll.owner == player.me && player.secrets.reveal_roll(st, id).is_none()
            });
            let missing_dial = st.dials.iter().any(|(&id, dial)| {
                dial.owner == player.me
                    && dial.revealed.is_none()
                    && player.secrets.reveal_dial(st, id).is_none()
            });
            if missing_roll || missing_dial {
                let file = if player.me == PlayerId::Guest {
                    ".ai.icesecret"
                } else {
                    ".icesecret"
                };
                return Err(SessionError(format!(
                    "Cannot resume this turn. Restore the matching {file} file next to the save."
                )));
            }
        }
        let connected = |session: &Self| NetEvent::Connected {
            conn: 1,
            peer: PeerInfo {
                id: format!("local-{:?}", session.me),
                name: session.name.clone(),
                app_version: APP_VERSION.into(),
                hello: session.hello(),
            },
        };
        guest.on_net(connected(&host));
        host.on_net(connected(&guest));
        Ok((host, guest))
    }
}
