//! Lokalna deklaracja gracza. Do sieci trafia dopiero zwykłe UseCardAbility.
//! Każdy wpis czeka niezależnie, a wybory i rzuty pozostają w rękach graczy.

use super::{Game, Session, table_revision};
use bevy::prelude::ResMut;
use icewing_core::{
    Action, GameState, PlayerId,
    ability::{AbilitySpec, Mode},
    rules::{self, ability::AbilityRef},
};

pub(crate) const LIMIT: usize = 3;

pub(crate) struct Trigger {
    pub src: AbilityRef,
    pub spec: AbilitySpec,
}

fn spec(st: &GameState, src: AbilityRef) -> Option<&AbilitySpec> {
    rules::ability::program(st, st.ship(src.ship)?, src.card)?
        .abilities
        .get(usize::from(src.ability))
        .filter(|a| a.mode == Mode::May)
}

fn action(src: AbilityRef) -> Action {
    Action::UseCardAbility {
        ship: src.ship,
        card: src.card,
        ability: src.ability,
    }
}

#[derive(Default)]
pub(crate) struct Triggers {
    items: Vec<Trigger>,
    sent: Option<AbilityRef>,
    checked: Option<u64>,
}

impl Triggers {
    pub fn items(&self) -> &[Trigger] {
        &self.items
    }

    pub fn pending(&self, src: AbilityRef) -> bool {
        self.sent == Some(src)
    }

    pub(super) fn add(&mut self, st: &GameState, src: AbilityRef) -> Result<(), &'static str> {
        if self.items.iter().any(|entry| entry.src == src) {
            return Err("This trigger is already queued.");
        }
        if self.items.len() >= LIMIT {
            return Err("All 3 trigger slots are full. Remove one to add another.");
        }
        let spec = spec(st, src)
            .ok_or("This ability is no longer on the card.")?
            .clone();
        self.items.push(Trigger { src, spec });
        self.checked = None;
        Ok(())
    }

    pub(super) fn cancel(&mut self, src: AbilityRef) {
        if !self.pending(src) {
            self.items.retain(|entry| entry.src != src);
        }
    }

    // Również ręczne użycie oczekującej karty realizuje deklarację.
    pub(super) fn applied(&mut self, applied: &Action) {
        if self.sent.is_some_and(|src| action(src) == *applied) {
            self.sent = None;
        }
        self.items.retain(|entry| action(entry.src) != *applied);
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
            self.sent = None;
        }
    }

    fn next(&mut self, st: &GameState, me: PlayerId, live: bool) -> Option<Action> {
        let rev = table_revision(st);
        if self.items.is_empty()
            || self.sent.is_some()
            || self.checked == Some(rev)
            || !st.rolls.is_empty()
            || st.mission.finished()
        {
            return None;
        }
        // Zmiana strony karty lub zdjęcie statku nie może uruchomić
        // innego programu pod tym samym indeksem.
        self.items
            .retain(|entry| spec(st, entry.src) == Some(&entry.spec));
        self.checked = Some(rev);
        for entry in &self.items {
            let candidate = action(entry.src);
            if (!live || rules::validate_live(st, me, &candidate).is_ok())
                && rules::check(st, me, &candidate).is_ok()
            {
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
        if let Some(action) = self.next(s.state(), s.me(), s.is_live_game()) {
            s.propose(action);
        }
    }
}

pub(super) fn drive(mut game: ResMut<Game>) {
    let g = &mut *game;
    if g.rolling_to.is_none()
        && g.dice_queue.is_empty()
        && let Some(s) = &mut g.session
    {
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

    #[test]
    fn three_independent_triggers_dispatch_on_the_first_legal_position() {
        let mut st = table();
        let me = PlayerId::Host;
        let mut triggers = Triggers::default();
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
        let mut queue = Triggers::default();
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
        let mut queue = Triggers::default();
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
