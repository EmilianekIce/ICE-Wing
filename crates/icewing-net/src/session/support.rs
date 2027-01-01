//! Wsparcie kart jest ustaleniem na tę sesję. Host porządkuje oba projekty.
//! Gość potwierdza jeszcze, że do czasu otrzymania zgodnych głosów nie edytował
//! swojego projektu. Dopiero wtedy host otwiera grę i wysyła zatwierdzoną parę.

use super::*;
use PlayerId::{Guest, Host};
use icewing_core::ability::{AbilitySpec, CardProgram, Mode};
use icewing_core::rules::ability::{self, AbilityRef};
use icewing_core::signal::CardSlot;
use serde::{Deserialize, Serialize};

/// Indeksy obu stron tej samej karty mogą oznaczać zupełnie inne zdolności.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SupportMay {
    pub src: AbilityRef,
    pub side_b: bool,
}

fn program(st: &GameState, id: ObjectId, slot: CardSlot, side_b: bool) -> Option<&CardProgram> {
    let ship = st.ship(id)?;
    match slot {
        CardSlot::Upgrade(i) => {
            let u = ship.card.as_ref()?.upgrades.get(usize::from(i))?;
            if u.assigned_away() || (side_b && !u.dual) {
                return None;
            }
            Some(if side_b { &u.program_b } else { &u.program })
        }
        CardSlot::Pilot | CardSlot::ShipAbility if !side_b => ability::program(st, ship, slot),
        CardSlot::Condition(id)
            if !side_b
                && ship
                    .conditions
                    .iter()
                    .any(|c| c.id == id && c.secret.is_none()) =>
        {
            ability::program(st, ship, slot)
        }
        // Po naprawie ten sam indeks uszkodzenia może wskazywać inną kartę.
        _ => None,
    }
}

impl SupportMay {
    /// Odczyt do uzgodnienia, także dla nieaktywnej strony karty.
    pub fn spec(self, st: &GameState) -> Option<&AbilitySpec> {
        program(st, self.src.ship, self.src.card, self.side_b)?
            .abilities
            .get(usize::from(self.src.ability))
            .filter(|a| a.mode == Mode::May && ability::supported(a))
    }
}

/// Opcjonalne zdolności obu eskadr bez sprawdzania aktualnego okna ani kosztu.
pub fn support_choices(st: &GameState) -> Vec<SupportMay> {
    let mut choices = Vec::new();
    for (&ship, unit) in &st.ships {
        for card in ability::slots(unit) {
            for side_b in [false, true] {
                let Some(p) = program(st, ship, card, side_b) else {
                    continue;
                };
                for (i, a) in p.abilities.iter().enumerate() {
                    if a.mode == Mode::May && ability::supported(a) {
                        choices.push(SupportMay {
                            src: AbilityRef {
                                ship,
                                card,
                                ability: i as u8,
                            },
                            side_b,
                        });
                    }
                }
            }
        }
    }
    choices.sort_unstable();
    choices
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportPlan {
    pub mode: SupportMode,
    pub skip_empty: bool,
}

impl From<SupportMode> for SupportPlan {
    fn from(mode: SupportMode) -> Self {
        Self {
            mode,
            skip_empty: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SupportMode {
    None,
    May(Vec<SupportMay>),
    Queue(u8),
}

impl SupportMode {
    fn valid(&self, st: &GameState) -> bool {
        match self {
            Self::None => true,
            Self::Queue(n) => (1..=99).contains(n),
            Self::May(list) => {
                list.windows(2).all(|p| p[0] < p[1])
                    && list.iter().all(|choice| choice.spec(st).is_some())
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Vote {
    revision: u64,
    plan: Option<SupportPlan>,
    accept: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Wire {
    Edit { guest: Vote, seen_host: u64 },
    State { votes: [Vote; 2], agreed: bool },
    Confirm([u64; 2]),
    Reopen([u64; 2]),
}

/// Po wznowieniu zapisu identyfikator gry może pozostać bez zmian. Zgody
/// wiążemy więc również z parą instancji z Hello.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportMessage {
    game: GameId,
    instances: [u64; 2],
    wire: Wire,
}

#[derive(Default)]
pub(super) struct Exchange {
    votes: [Vote; 2],
    /// Ostatnia zmiana treści projektu hosta po pierwszym jego przedstawieniu.
    host_changed_at: u64,
    /// Gość już potwierdził tę parę. Czeka na wynik od hosta.
    confirming: bool,
    agreed: bool,
}

impl Exchange {
    fn revisions(&self) -> [u64; 2] {
        self.votes.each_ref().map(|vote| vote.revision)
    }

    fn matching(&self) -> bool {
        let [a, b] = &self.votes;
        a.accept && b.accept && a.plan.is_some() && a.plan == b.plan
    }

    fn edit(&mut self, player: PlayerId, mut next: Vote) {
        let host = &self.votes[0];
        if player == Host && host.plan.is_some() && host.plan != next.plan {
            self.host_changed_at = next.revision;
        }
        let other = &mut self.votes[usize::from(player.opponent().index())];
        if other.plan.is_some() && other.plan != next.plan {
            // Powrót do wcześniejszego projektu nie przywraca wycofanej zgody.
            other.accept = false;
            next.accept = false;
        }
        self.votes[usize::from(player.index())] = next;
    }
}

impl Session {
    /// Dotyczy też oczekiwania na obie listy. Lokalny stół ma własny wybór.
    pub fn support_required(&self) -> bool {
        self.is_live_game() && matches!(self.net, local::Transport::Online(_))
    }

    pub fn support_plan(&self, player: PlayerId) -> Option<&SupportPlan> {
        self.support.votes[usize::from(player.index())]
            .plan
            .as_ref()
    }

    pub fn support_accepted(&self, player: PlayerId) -> bool {
        self.support.votes[usize::from(player.index())].accept
    }

    pub fn agreed_support(&self) -> Option<&SupportPlan> {
        self.support_plan(Host).filter(|_| self.support.agreed)
    }

    pub(super) fn awaiting_support(&self) -> bool {
        self.support_required() && self.state.squads_ready() && !self.support.agreed
    }

    pub(super) fn blocked_by_support(&self, action: &Action) -> bool {
        self.awaiting_support() && !matches!(action, Action::Chat { .. })
    }

    /// Własny projekt jest widoczny natychmiast. Starsze potwierdzenie od hosta
    /// nie nadpisze szybkich kolejnych kliknięć gościa.
    pub fn set_support(&mut self, mut plan: SupportPlan, accept: bool) {
        if !self.is_live() || !self.awaiting_support() || self.support.confirming {
            return;
        }
        if let SupportMode::May(list) = &mut plan.mode {
            list.sort_unstable();
            list.dedup();
        }
        if !plan.mode.valid(&self.state) {
            return;
        }
        let old = &self.support.votes[usize::from(self.me.index())];
        if old.plan.as_ref() == Some(&plan) && old.accept == accept {
            return;
        }
        let next = Vote {
            revision: old.revision + 1,
            plan: Some(plan),
            accept,
        };
        self.support.edit(self.me, next);
        self.sync_support();
    }

    fn support_instances(&self) -> Option<[u64; 2]> {
        let peer = self.peer()?.hello.instance;
        Some(match self.me {
            Host => [self.instance, peer],
            Guest => [peer, self.instance],
        })
    }

    fn send_support(&self, wire: Wire) {
        if let Link::Live { conn } = self.link
            && let Some(instances) = self.support_instances()
        {
            let frame = Frame::Support(Box::new(SupportMessage {
                game: self.state.game_id,
                instances,
                wire,
            }));
            self.net.send(NetCommand::SendOn { conn, frame });
        }
    }

    pub(super) fn sync_support(&self) {
        if !self.support_required() || !self.state.squads_ready() {
            return;
        }
        let [host, guest] = &self.support.votes;
        match self.me {
            Host => self.send_support(Wire::State {
                votes: self.support.votes.clone(),
                agreed: self.support.agreed,
            }),
            Guest if !self.support.agreed && guest.plan.is_some() => {
                self.send_support(Wire::Edit {
                    guest: guest.clone(),
                    seen_host: host.revision,
                });
            }
            Guest => {}
        }
    }

    fn reset_support_votes(&mut self) {
        self.support.agreed = false;
        self.support.votes[0].revision += 1;
        self.support.host_changed_at = self.support.votes[0].revision;
        for vote in &mut self.support.votes {
            vote.accept = false;
            if let Some(SupportPlan {
                mode: SupportMode::May(list),
                ..
            }) = &mut vote.plan
            {
                list.retain(|c| c.spec(&self.state).is_some());
            }
        }
    }

    pub fn reopen_support(&mut self) {
        if !self.is_live() || !self.support.agreed || self.manual().is_none() {
            return;
        }
        if self.me == Guest {
            self.send_support(Wire::Reopen(self.support.revisions()));
            return;
        }
        self.reset_support_votes();
        self.sync_support();
    }

    pub(super) fn receive_support(&mut self, msg: SupportMessage) {
        if !self.is_live()
            || !self.support_required()
            || !self.state.squads_ready()
            || msg.game != self.state.game_id
            || Some(msg.instances) != self.support_instances()
        {
            return;
        }
        if self.support.agreed {
            match (self.me, &msg.wire) {
                (Host, Wire::Reopen(revs)) if *revs == self.support.revisions() => {
                    self.reopen_support();
                    return;
                }
                (
                    Guest,
                    Wire::State {
                        votes,
                        agreed: false,
                    },
                ) if self.manual().is_some()
                    && votes[0].revision > self.support.votes[0].revision
                    && !votes[1].accept
                    && votes[1].revision == self.support.votes[1].revision =>
                {
                    self.reset_support_votes();
                }
                _ => return,
            }
        }
        let [host, guest] = &self.support.votes;
        match (self.me, msg.wire) {
            (
                Host,
                Wire::Edit {
                    guest: mut next,
                    seen_host,
                },
            ) => {
                if next.revision <= guest.revision
                    || seen_host > host.revision
                    || next
                        .plan
                        .as_ref()
                        .is_none_or(|p| !p.mode.valid(&self.state))
                {
                    return;
                }
                // Równoczesne zgodne głosy są dozwolone. Zmiana A → B → A
                // wymaga nowej zgody mimo powrotu do wcześniejszej treści.
                if seen_host < self.support.host_changed_at {
                    next.accept = false;
                }
                self.support.edit(Guest, next);
                self.sync_support();
            }
            (Host, Wire::Confirm(revisions))
                if self.support.matching() && self.support.revisions() == revisions =>
            {
                self.support.agreed = true;
                self.sync_support();
            }
            (Guest, Wire::State { votes, agreed }) => {
                let [h, g] = &votes;
                if h.revision < host.revision
                    || g.revision != guest.revision
                    || g.plan != guest.plan
                    || (g.accept && !guest.accept)
                    || (h.revision == host.revision && h.plan != host.plan)
                    || (h.accept && h.plan.is_none())
                    || (h.accept && g.accept && h.plan != g.plan)
                {
                    return;
                }
                if agreed {
                    // Nawet host nie może wyrazić zgody za gościa. Po utracie
                    // końcowej ramki wystarcza powtórzenie jej po resync.
                    if self.support.confirming && votes == self.support.votes {
                        self.support.agreed = true;
                        self.support.confirming = false;
                    }
                    return;
                }
                if h.plan.as_ref().is_some_and(|p| !p.mode.valid(&self.state)) {
                    return;
                }
                self.support.votes = votes;
                self.support.confirming = self.support.matching();
                if self.support.confirming {
                    self.send_support(Wire::Confirm(self.support.revisions()));
                }
            }
            _ => {}
        }
    }
}
