//! Obie listy pozostają lokalne do zatwierdzenia. Gość wysyła swoją dopiero
//! po zobowiązaniu hosta. Wspólny log, zapis i obserwator widzą od razu parę.

use super::*;
use PlayerId::{Guest, Host};
use icewing_core::fair::squad_commit;
use icewing_core::state::Secret32;

#[derive(Default)]
pub(super) struct Exchange {
    pub(super) local: Option<Squad>,
    nonce: Secret32,
    pub(super) commitment: Option<Digest>,
    /// Zostaje do potwierdzenia, nawet jeśli połączenie zerwie się po wysłaniu listy.
    submitted_to: Option<Digest>,
}

impl Exchange {
    pub(super) fn submitted(&self) -> bool {
        self.local.is_some() && self.commitment.is_some()
    }
}

impl Session {
    /// Lista widoczna wyłącznie w lokalnym interfejsie właściciela.
    pub fn pending_squad(&self) -> Option<&Squad> {
        self.squads.local.as_ref()
    }

    // Starszy zapis może już zawierać jedną publiczną eskadrę.
    pub(super) fn private_setup(&self) -> bool {
        self.is_live_game() && self.state.players.iter().all(|p| p.squad.is_none())
    }

    pub(super) fn stage_squad(&mut self, action: Action) {
        // Wyklucz błędne karty, złego właściciela i błędy reducera przed
        // wysłaniem nawet samego zobowiązania.
        let check = self.validate_intent(self.me, &action).and_then(|()| {
            if self.pending_squad().is_some() {
                return Err(ActionError::SquadAlreadyPlaced(self.me));
            }
            icewing_core::reducer::apply(&mut self.state.clone(), self.me, &action).map(|_| ())
        });
        if let Err(error) = check {
            self.emit(SessionEvent::Rejected { action, error });
            return;
        }
        let Action::SpawnSquad { squad, .. } = action else {
            unreachable!()
        };
        if self.me == Host {
            self.squads.nonce = random_bytes();
            self.squads.commitment =
                Some(squad_commit(self.state.game_id, &squad, &self.squads.nonce));
        }
        self.squads.local = Some(squad);
        self.send_squad_offer();
    }

    pub(super) fn reset_squad_offer(&mut self) {
        if self.me == Guest {
            self.squads.commitment = None;
        }
    }

    pub(super) fn squad_ready(&mut self, commitment: Digest) {
        if self.is_live() && self.squads.commitment.is_none() {
            self.squads.commitment = Some(commitment);
            self.send_squad_offer();
        }
    }

    pub(super) fn send_squad_offer(&mut self) {
        let (Link::Live { conn }, Some(commitment), Some(squad)) =
            (self.link, self.squads.commitment, self.pending_squad())
        else {
            return;
        };
        let frame = match self.me {
            Host => Frame::SquadReady { commitment },
            Guest => {
                let squad = Box::new(squad.clone());
                if self.squads.submitted_to.is_some_and(|c| c != commitment) {
                    self.squad_rejected(ActionError::InvalidSquad);
                    return;
                }
                self.squads.submitted_to = Some(commitment);
                Frame::SubmitSquad { commitment, squad }
            }
        };
        self.net.send(NetCommand::SendOn { conn, frame });
    }

    pub(super) fn squad_rejected(&mut self, error: ActionError) {
        if self.is_live()
            && let Some(squad) = self.squads.local.take()
        {
            self.squads.submitted_to = None;
            self.emit(SessionEvent::Rejected {
                action: Action::SpawnSquad {
                    player: Guest,
                    squad,
                },
                error,
            });
        }
    }

    pub(super) fn host_squads(&mut self, commitment: Digest, guest: Squad) {
        let (Link::Live { conn }, Some(host)) = (self.link, self.pending_squad()) else {
            return;
        };
        if !self.private_setup() || self.squads.commitment != Some(commitment) {
            return;
        }
        let mut next = self.state.clone();
        let mut add = |player, squad| {
            let action = Action::SpawnSquad { player, squad };
            self.validate_at(&next, player, &action)?;
            execute(&mut next, player, action)
        };
        let pair = add(Host, host.clone()).and_then(|a| add(Guest, guest).map(|b| [a, b]));
        match pair {
            Ok(pair) => {
                let frame = Frame::Squads {
                    nonce: self.squads.nonce,
                    entries: Box::new(pair.each_ref().map(|(entry, _)| entry.clone())),
                };
                self.publish_squads(next, pair, self.squads.nonce);
                self.net.send(NetCommand::SendOn { conn, frame });
            }
            Err(error) => self.net.send(NetCommand::SendOn {
                conn,
                frame: Frame::SquadRejected(error),
            }),
        }
    }

    fn matches_pair(&self, nonce: Secret32, a: &LogEntry, b: &LogEntry) -> bool {
        self.private_setup()
            && a.actor == Host
            && b.actor == Guest
            && matches!(&a.action, Action::SpawnSquad { player: Host, squad }
                if self.squads.submitted_to == Some(squad_commit(self.state.game_id, squad, &nonce)))
            && matches!(&b.action, Action::SpawnSquad { player: Guest, squad }
                if self.pending_squad() == Some(squad))
    }

    pub(super) fn check_squad_snapshot(
        &self,
        save: &SaveFile,
        state: &GameState,
    ) -> Result<(), String> {
        if !state.squads_ready()
            && state.players.iter().any(|p| p.squad.is_some())
            && save.legacy_setup_until == 0
        {
            return Err("niepełna para eskadr".into());
        }
        if state.game_id == self.state.game_id
            && self.pending_squad().is_some()
            && state.players.iter().any(|p| p.squad.is_some())
        {
            let pair = save.log_since_snapshot.windows(2).any(|e| {
                e[0].seq > self.state.seq
                    && save
                        .squad_nonce
                        .is_some_and(|nonce| self.matches_pair(nonce, &e[0], &e[1]))
            });
            if !pair || !state.squads_ready() || save.legacy_setup_until > self.state.seq {
                return Err("migawka nie potwierdza uzgodnionych eskadr".into());
            }
        }
        Ok(())
    }

    pub(super) fn guest_squads(&mut self, nonce: Secret32, [a, b]: [LogEntry; 2]) {
        if !self.is_live() {
            return;
        }
        if !self.matches_pair(nonce, &a, &b) {
            self.reject_history("listy nie zgadzają się z zatwierdzonymi eskadrami".into());
            return;
        }
        let mut next = self.state.clone();
        let mut check = |entry: LogEntry| {
            self.validate_at(&next, entry.actor, &entry.action)
                .map_err(|e| e.to_string())?;
            let events = apply_entry(&mut next, &entry).map_err(|e| e.to_string())?;
            Ok::<_, String>((entry, events))
        };
        match check(a).and_then(|first| check(b).map(|second| [first, second])) {
            Ok(pair) => self.publish_squads(next, pair, nonce),
            Err(e) => self.reject_history(format!("odrzucono eskadry: {e}")),
        }
    }

    fn publish_squads(
        &mut self,
        state: GameState,
        pair: [(LogEntry, Vec<Event>); 2],
        nonce: Secret32,
    ) {
        self.state = state;
        self.squad_nonce = Some(nonce);
        self.phase_ready = [false; 2];
        for (entry, events) in pair {
            self.log.push(entry.clone());
            self.emit(SessionEvent::Applied { entry, events });
        }
        self.after_change();
    }
}
