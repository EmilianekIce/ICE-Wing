//! Wspólnie zatwierdzony tryb, prywatna kolejka i zwykłe UseCardAbility.
//! Wybory i rzuty pozostają w rękach graczy.

use super::{Game, Session, table_revision};
use bevy::prelude::ResMut;
use icewing_core::{
    Action, GameState, PlayerId,
    ability::{AbilitySpec, Mode, When, Window},
    rules::{self, ability::AbilityRef},
    signal::CardSlot,
    state::Phase,
};
use icewing_net::{SupportMay, SupportMode, SupportPlan};

pub(crate) struct Trigger {
    pub src: AbilityRef,
    pub spec: AbilitySpec,
    side_b: bool,
    last: Option<Opportunity>,
    chain_end: Option<u32>,
}

// A card can remain legal after use (e.g. toggling a device template) or
// after its target picker was cancelled. A new frame is not a new timing.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Opportunity {
    round: u16,
    phase: Phase,
    attack: Option<u64>,
    moment: Option<u32>,
}

fn side_b(st: &GameState, src: AbilityRef) -> bool {
    matches!(src.card, CardSlot::Upgrade(i) if st.ship(src.ship).is_some_and(|s| s.flipped.contains(&i)))
}

fn spec(st: &GameState, src: AbilityRef) -> Option<&AbilitySpec> {
    rules::ability::program(st, st.ship(src.ship)?, src.card)?
        .abilities
        .get(usize::from(src.ability))
        .filter(|a| a.mode == Mode::May && rules::ability::supported(a))
}

fn action(src: AbilityRef) -> Action {
    Action::UseCardAbility {
        ship: src.ship,
        card: src.card,
        ability: src.ability,
    }
}

fn legal(st: &GameState, me: PlayerId, live: bool, candidate: &Action) -> bool {
    (!live || rules::validate_live(st, me, candidate).is_ok())
        && rules::check(st, me, candidate).is_ok()
}

#[derive(Default)]
pub(crate) struct Triggers {
    pub(crate) plan: Option<SupportPlan>,
    items: Vec<Trigger>,
    sent: Option<AbilityRef>,
    checked: Option<u64>,
}

impl Triggers {
    pub fn limit(&self) -> Option<usize> {
        match self.plan.as_ref().map(|p| &p.mode) {
            Some(SupportMode::Queue(n)) => Some(usize::from(*n)),
            _ => None,
        }
    }

    pub fn awaiting(&self, s: &Session) -> bool {
        s.is_live_game()
            && s.state().squads_ready()
            && !s.state().mission.finished()
            && if s.support_required() {
                s.agreed_support().is_none()
            } else {
                self.plan.is_none()
            }
    }

    pub fn configure(&mut self, st: &GameState, me: PlayerId, plan: SupportPlan) {
        let mut items = Vec::new();
        if let SupportMode::May(selected) = &plan.mode {
            for &choice @ SupportMay { src, side_b } in selected {
                let Some(a) = choice.spec(st) else { continue };
                // AttackerChoice is printed on the defender's card but used
                // by the attacker. The reducer verifies the actual actor.
                if st.unit_owner(src.ship) == Some(me)
                    || matches!(a.when, When::Window(Window::AttackerChoice))
                {
                    items.push(Trigger {
                        src,
                        side_b,
                        spec: a.clone(),
                        last: None,
                        chain_end: None,
                    });
                }
            }
        }
        *self = Self {
            plan: Some(plan),
            items,
            ..Self::default()
        };
    }

    pub fn items(&self) -> &[Trigger] {
        &self.items
    }

    pub fn pending(&self, src: AbilityRef) -> bool {
        self.sent == Some(src)
    }

    // A legal click goes straight to the session, even with no free slots.
    // Repair refers to a changing damage index and cannot be deferred.
    pub(super) fn defer(&mut self, s: &Session, candidate: &Action) -> Option<String> {
        self.limit()?;
        let &Action::UseCardAbility {
            ship,
            card,
            ability,
        } = candidate
        else {
            return None;
        };
        let src = AbilityRef {
            ship,
            card,
            ability,
        };
        let st = s.state();
        let a = spec(st, src)?;
        if matches!(card, CardSlot::Damage(_))
            || (st.unit_owner(ship) != Some(s.me())
                && !matches!(a.when, When::Window(Window::AttackerChoice)))
            || legal(st, s.me(), s.is_live_game(), candidate)
        {
            return None;
        }
        Some(match self.add(st, src) {
            Ok(()) => format!("Queued · {}", a.label),
            Err(reason) => reason.to_owned(),
        })
    }

    fn add(&mut self, st: &GameState, src: AbilityRef) -> Result<(), &'static str> {
        let limit = self.limit().ok_or("Queue mode is off.")?;
        if self.items.iter().any(|entry| entry.src == src) {
            return Err("This trigger is already queued.");
        }
        if self.items.len() >= limit {
            return Err("Queue full. Remove a trigger to add another.");
        }
        let spec = spec(st, src)
            .ok_or("This ability is no longer on the card.")?
            .clone();
        self.items.push(Trigger {
            src,
            spec,
            side_b: side_b(st, src),
            last: None,
            chain_end: None,
        });
        self.checked = None;
        Ok(())
    }

    pub(super) fn cancel(&mut self, src: AbilityRef) {
        if self.limit().is_some() && !self.pending(src) {
            self.items.retain(|entry| entry.src != src);
        }
    }

    // Również ręczne użycie oczekującej karty realizuje deklarację.
    pub(super) fn applied(&mut self, applied: &Action) {
        if self.sent.is_some_and(|src| action(src) == *applied) {
            self.sent = None;
        }
        if self.limit().is_some() {
            self.items.retain(|entry| action(entry.src) != *applied);
        }
    }

    pub(super) fn advanced(&mut self, st: &GameState, applied: &Action) {
        // Leave the restored window open for the player.
        if matches!(applied, Action::Undo) {
            self.checked = Some(table_revision(st));
            return;
        }
        if !matches!(
            self.plan.as_ref().map(|p| &p.mode),
            Some(SupportMode::May(_))
        ) {
            return;
        }
        match applied {
            Action::Chat { .. } | Action::UseCardAbility { .. } | Action::AbilityInput { .. } => {}
            _ => {
                for entry in &mut self.items {
                    entry.chain_end = None;
                }
            }
        }
    }

    // LogTail zgłasza Applied przed Synced. Jeśli host potwierdził odbiór
    // propozycji, ale podczas rozłączenia zginął Reject, nie czekamy na niego
    // bez końca. Nie ponawiamy akcji na tej samej pozycji.
    pub(super) fn guest_synced(&mut self, pending: usize) {
        if pending == 0 {
            self.sent = None;
        }
    }

    pub(super) fn rejected(&mut self, rejected: &Action) {
        if self.sent.is_some_and(|src| action(src) == *rejected) {
            for entry in &mut self.items {
                if Some(entry.src) == self.sent {
                    entry.last = None;
                    entry.chain_end = None;
                }
            }
            self.sent = None;
        }
    }

    fn next(&mut self, st: &GameState, me: PlayerId, live: bool) -> Option<Action> {
        let rev = table_revision(st);
        let skip = self.plan.as_ref().is_some_and(|p| p.skip_empty);
        if (self.items.is_empty() && !skip)
            || self.sent.is_some()
            || self.checked == Some(rev)
            || !st.rolls.is_empty()
            || st.mission.finished()
        {
            return None;
        }
        // Zmiana strony karty lub zdjęcie statku nie może uruchomić
        // innego programu pod tym samym indeksem.
        let active = |entry: &Trigger| {
            side_b(st, entry.src) == entry.side_b && spec(st, entry.src) == Some(&entry.spec)
        };
        let once = self.limit().is_some();
        if once {
            self.items.retain(active);
        }
        self.checked = Some(rev);
        for entry in &mut self.items {
            if !once && !active(entry) {
                continue;
            }
            let Ok(ctx) = rules::ability::click_context(st, entry.src) else {
                continue;
            };
            let opportunity = Opportunity {
                round: st.round,
                phase: st.phase,
                attack: if matches!(entry.spec.when, When::Window(_)) {
                    st.attack.as_ref().map(|a| a.seq)
                } else {
                    None
                },
                moment: ctx.moment,
            };
            if entry.last == Some(opportunity)
                || ctx
                    .moment
                    .zip(entry.chain_end)
                    .is_some_and(|(id, end)| id > end)
            {
                continue;
            }
            let candidate = action(entry.src);
            if legal(st, me, live, &candidate) {
                if !once {
                    entry.last = Some(opportunity);
                    // Allow distinct queued events, but never let a reaction
                    // feed itself indefinitely (e.g. token gain on token gain).
                    if ctx.moment.is_some() && entry.chain_end.is_none() {
                        entry.chain_end = st.abilities.moments.last().map(|m| m.id);
                    }
                }
                self.sent = Some(entry.src);
                return Some(candidate);
            }
        }
        None
    }

    fn submit(&mut self, s: &mut Session) {
        if !s.is_live()
            || s.clock_paused()
            || s.manual().is_some()
            || s.manual_pending()
            || s.pending_proposals() != 0
        {
            return;
        }
        let previous = self.checked;
        if let Some(action) = self.next(s.state(), s.me(), s.is_live_game()) {
            s.propose(action);
        } else if previous != self.checked
            && self.plan.as_ref().is_some_and(|p| p.skip_empty)
            && rules::ability::empty_dice_step(s.state(), s.me(), s.is_live_game())
        {
            match crate::ui2::combat::advance(s.state()) {
                Some(super::GameCmd::Propose(action)) => s.propose(action),
                Some(super::GameCmd::Roll(specs)) => {
                    for spec in specs {
                        s.roll(spec);
                    }
                }
                _ => {}
            }
        }
    }
}

pub(super) fn drive(mut game: ResMut<Game>) {
    let g = &mut *game;
    if g.joining() || g.offer.is_some() {
        return;
    }
    let Some(s) = &mut g.session else {
        return;
    };
    if !s.state().squads_ready() {
        if g.triggers.plan.is_some() {
            g.triggers = Triggers::default();
        }
        return;
    }
    if s.support_required() {
        let Some(plan) = s.agreed_support() else {
            if g.triggers.plan.is_some() {
                g.triggers = Triggers::default();
            }
            return;
        };
        if g.triggers.plan.as_ref() != Some(plan) {
            g.triggers.configure(s.state(), s.me(), plan.clone());
        }
    }
    if g.rolling_to.is_none() && g.dice_queue.is_empty() {
        g.triggers.submit(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::{
        GameId, apply,
        signal::CardSlot,
        squad::Squad,
        state::{Phase, Token},
    };

    fn source(ability: u8) -> AbilityRef {
        AbilityRef {
            ship: 1,
            card: CardSlot::Pilot,
            ability,
        }
    }

    fn spawn(player: PlayerId) -> Action {
        let mut card = crate::testships::test_card("Pilot", 1, &["Front Arc"]);
        card.program = ron::from_str(
            r#"(abilities:[
            (label:"Late",when:Phase(Planning,During),cond:HasToken(This,Kind(Evade),Ge,1),steps:[Gain(This,Stress,N(1))]),
            (label:"Now",when:Phase(Planning,During),steps:[Gain(This,Focus,N(1))]),
            (label:"React",when:Event(TokenGained,This),steps:[Gain(This,Calculate,N(1))]),
            (label:"Fourth",when:Phase(Engagement,During),steps:[Gain(This,Focus,N(1))]),
        ])"#,
        )
        .unwrap();
        Action::SpawnSquad {
            player,
            squad: Squad {
                name: "Test".into(),
                faction: card.faction.clone(),
                points_set: "Test".into(),
                points: card.points,
                ships: vec![card],
                extras: vec![],
            },
        }
    }

    fn table() -> GameState {
        let mut st = GameState::new(GameId([42; 16]));
        apply(&mut st, PlayerId::Host, &spawn(PlayerId::Host)).unwrap();
        st.phase = Phase::Planning;
        st
    }

    fn with_queue(n: u8) -> Triggers {
        Triggers {
            plan: Some(SupportPlan::from(SupportMode::Queue(n))),
            ..Default::default()
        }
    }

    #[test]
    fn only_a_failed_may_click_waits_in_queue_mode() {
        use icewing_net::{Role, SessionConfig};
        let (mut host, mut guest) =
            Session::local_pair(SessionConfig::new(Role::Host, "A"), "B", None).unwrap();
        host.set_scripted(true);
        host.poll();
        guest.poll();
        host.propose(spawn(PlayerId::Host));
        host.propose(Action::SetPhase {
            phase: Phase::Planning,
            round: 1,
        });
        let mut off = Triggers::default();
        off.configure(
            host.state(),
            host.me(),
            SupportPlan::from(SupportMode::None),
        );
        assert!(off.defer(&host, &action(source(0))).is_none());
        assert!(off.items().is_empty());
        let mut q = with_queue(1);
        let hash = host.confirmed_hash();
        assert!(
            q.defer(&host, &action(source(0)))
                .unwrap()
                .contains("Queued")
        );
        assert!(
            q.defer(&host, &action(source(0)))
                .unwrap()
                .contains("already")
        );
        assert!(q.defer(&host, &action(source(3))).unwrap().contains("full"));
        assert!(q.defer(&host, &action(source(1))).is_none());
        assert!(q.defer(&host, &Action::NextPhase).is_none());
        assert_eq!(q.items().len(), 1);
        q.cancel(source(0));
        assert!(q.items().is_empty());
        assert_eq!(host.confirmed_hash(), hash);
    }

    #[test]
    fn always_reacts_again_next_round_and_never_chains_into_itself() {
        let mut st = table();
        let me = PlayerId::Host;
        let mut policy = Triggers::default();
        policy.configure(
            &st,
            me,
            SupportPlan::from(SupportMode::May(
                [1, 2]
                    .map(|i| SupportMay {
                        src: source(i),
                        side_b: false,
                    })
                    .to_vec(),
            )),
        );
        for round in [1, 2] {
            // This fixture skips the dial, movement and combat steps.
            st.phase = Phase::Setup;
            let phase = Action::SetPhase {
                phase: Phase::Planning,
                round,
            };
            apply(&mut st, me, &phase).unwrap();
            policy.advanced(&st, &phase);
            for i in [1, 2] {
                let cmd = policy.next(&st, me, true).unwrap();
                assert_eq!(cmd, action(source(i)));
                apply(&mut st, me, &cmd).unwrap();
                policy.advanced(&st, &cmd);
                policy.applied(&cmd);
            }
            assert!(policy.next(&st, me, true).is_none());
            assert_eq!(policy.items().len(), 2);
            assert_eq!(policy.limit(), None);
        }
        apply(&mut st, me, &Action::Undo).unwrap();
        policy.advanced(&st, &Action::Undo);
        assert!(policy.next(&st, me, true).is_none());
    }

    #[test]
    fn only_the_owner_sends_the_agreed_pilot_trigger() {
        let st = table();
        let mut guest = Triggers::default();
        guest.configure(
            &st,
            PlayerId::Guest,
            SupportPlan::from(SupportMode::May(icewing_net::support_choices(&st))),
        );
        assert!(guest.items().is_empty());
    }

    #[test]
    fn three_independent_triggers_dispatch_on_the_first_legal_position() {
        let mut st = table();
        let me = PlayerId::Host;
        let mut triggers = with_queue(3);
        for index in 0..3 {
            triggers.add(&st, source(index)).unwrap();
        }
        assert!(triggers.add(&st, source(3)).is_err());
        assert!(triggers.add(&st, source(1)).is_err());
        assert_eq!(triggers.items().len(), 3);
        for index in [1, 2] {
            let cmd = triggers.next(&st, me, true).unwrap();
            assert_eq!(cmd, action(source(index)));
            assert_eq!(triggers.next(&st, me, true), None);
            apply(&mut st, me, &cmd).unwrap();
            triggers.applied(&cmd);
        }
        assert_eq!(triggers.items().len(), 1);
        assert_eq!(triggers.items()[0].src, source(0));
        assert_eq!(st.ship(1).unwrap().token_count(Token::Focus), 1);
        assert_eq!(st.ship(1).unwrap().token_count(Token::Calculate), 1);
        assert!(triggers.next(&st, me, true).is_none());
        apply(
            &mut st,
            me,
            &Action::AddToken {
                ship: 1,
                token: Token::Evade,
            },
        )
        .unwrap();
        let cmd = triggers.next(&st, me, true).unwrap();
        assert_eq!(cmd, action(source(0)));
        apply(&mut st, me, &cmd).unwrap();
        triggers.applied(&cmd);
        assert_eq!(st.ship(1).unwrap().token_count(Token::Stress), 1);
        assert!(triggers.items().is_empty());
    }

    #[test]
    fn guest_queues_locally_and_sends_only_one_accepted_ability() {
        use icewing_net::{Role, SessionConfig, SessionEvent};
        let (mut host, mut guest) =
            Session::local_pair(SessionConfig::new(Role::Host, "A"), "B", None).unwrap();
        for session in [&mut host, &mut guest] {
            session.set_scripted(true);
            session.poll();
        }
        guest.propose(spawn(PlayerId::Guest));
        host.poll();
        guest.poll();
        let mut queue = with_queue(3);
        for index in 0..3 {
            queue.add(guest.state(), source(index)).unwrap();
        }
        queue.submit(&mut guest);
        assert_eq!(guest.pending_proposals(), 0);
        host.propose(Action::SetPhase {
            phase: Phase::Planning,
            round: 1,
        });
        guest.poll();
        for index in [1, 2] {
            let seq = host.state().seq;
            queue.submit(&mut guest);
            queue.submit(&mut guest);
            assert_eq!(guest.pending_proposals(), 1);
            assert!(queue.pending(source(index)));
            assert_eq!(host.state().seq, seq);
            host.poll();
            for ev in guest.poll() {
                if let SessionEvent::Applied { entry, .. } = ev {
                    queue.applied(&entry.action);
                }
            }
            assert_eq!(host.state().seq, seq + 1);
            assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
            assert_eq!(host.log().last().unwrap().action, action(source(index)));
            host.state().validate().unwrap();
        }
        assert_eq!(queue.items().len(), 1);
        assert_eq!(queue.items()[0].src, source(0));
    }

    #[test]
    fn rejection_waits_for_change_and_replaced_or_cancelled_cards_do_not_fire() {
        let mut st = table();
        let mut queue = with_queue(3);
        queue.add(&st, source(1)).unwrap();
        let me = PlayerId::Host;
        let sent = queue.next(&st, me, true).unwrap();
        queue.cancel(source(1));
        assert_eq!(queue.items().len(), 1);
        queue.rejected(&sent);
        assert_eq!(queue.next(&st, me, true), None);
        apply(
            &mut st,
            me,
            &Action::AddToken {
                ship: 1,
                token: Token::Evade,
            },
        )
        .unwrap();
        assert_eq!(queue.next(&st, me, true), Some(sent.clone()));
        queue.guest_synced(1);
        assert!(queue.pending(source(1)));
        queue.guest_synced(0);
        assert!(!queue.pending(source(1)));
        assert_eq!(queue.next(&st, me, true), None);
        queue.cancel(source(1));
        assert!(queue.items().is_empty());
        queue.add(&st, source(1)).unwrap();
        st.ships
            .get_mut(&1)
            .unwrap()
            .card
            .as_mut()
            .unwrap()
            .program
            .abilities[1]
            .label = "Other".into();
        assert_eq!(queue.next(&st, me, true), None);
        assert!(queue.items().is_empty());
    }
}
