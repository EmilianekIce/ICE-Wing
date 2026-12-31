//! Zastępowanie obrażeń wg XWA. Silnik wywodzi się z FlyCasual (Sandrem,
//! MIT, c5ed93ae, NOTICE). Po ujawnieniu obu wkładów rzut jest zamknięty.
//! Wybory następują przed zmianą kadłuba. Pytany gracz zatwierdza krok
//! przez Done albo klika kartę. Tylko obowiązkowy dobór wyświetla karty.
//! Projekcja używa tego samego strumienia co ostateczne rozliczenie.
//! Każda odpowiedź jest przypisana do konkretnego miejsca w kolejce,
//! także gdy poprzednia karta dodała obrażenia (Direct Hit!, Fuel Leak).

use super::{
    Effects, RuleError,
    ability::{
        self, AbilityRef, RunCtx,
        eval::{Env, charge_slot},
    },
};
use crate::ability::{Cost, DamageChange, When, Window};
use crate::action::{AbilityDeny, AbilityInput};
use crate::fair::RollStream;
use crate::geometry::ObjectId;
use crate::signal::CardSlot;
use crate::state::{Counter, DamageKind, RollId, RollSpec, Secret32, UndoOp};
use crate::{Action, ActionError, Event, GameState, PlayerId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Offer {
    src: AbilityRef,
    effect: DamageChange,
    owner: PlayerId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Answer {
    Done,
    Card(DamageChange),
    Draw(DamageKind),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub ship: ObjectId,
    roll: RollId,
    hits: u8,
    crits: u8,
    key: Secret32,
    offers: Vec<Offer>,
    answers: Vec<(u16, Answer)>,
    cursor: u16,
    pub player: Option<PlayerId>,
    pub draw: Vec<DamageKind>,
    choices: Vec<Offer>,
    pub(crate) discarded: Vec<DamageKind>,
}

fn payable(state: &GameState, offer: Offer) -> bool {
    let Some(a) = ability::spec(state, offer.src) else {
        return false;
    };
    Env {
        st: state,
        src: offer.src,
        owner: offer.owner,
        ctx: &RunCtx::default(),
    }
    .can_pay(&a.cost)
}

impl Review {
    /// Karta przydzielona bezpośrednio nie jest obrażeniem. Rzut jest
    /// potrzebny tylko wtedy, gdy zamiast zakrytej rozdajemy odkrytą.
    pub(crate) fn facedown(state: &GameState, ship: ObjectId) -> Option<Self> {
        let mut r = Self::collect(state, ship, 0, 0, 0, [0; 32])?;
        if r.asks(DamageChange::DiscardForStrain) {
            r.ask(state, &[DamageChange::DiscardForStrain], vec![]);
        }
        r.ask(state, &[DamageChange::DealFaceup], vec![]);
        r.player.map(|_| r)
    }

    pub(crate) fn direct(&self) -> bool {
        self.hits == 0 && self.crits == 0
    }

    pub(crate) fn new(
        state: &GameState,
        ship: ObjectId,
        roll: RollId,
        hits: u8,
        crits: u8,
        key: Secret32,
    ) -> Option<Self> {
        if hits == 0 && crits == 0 {
            return None;
        }
        Self::collect(state, ship, roll, hits, crits, key)
    }

    fn collect(
        state: &GameState,
        ship: ObjectId,
        roll: RollId,
        hits: u8,
        crits: u8,
        key: Secret32,
    ) -> Option<Self> {
        let victim = state.ship(ship)?;
        let hazard = state.abilities.runs.last().is_some_and(|f| {
            matches!(f.wait, Some((_,ability::Wait::Damage{roll:Some(r),..})) if r==roll)
                && (matches!(f.src.card, CardSlot::Obstacle(_))
                    || f.ctx.bomb_owner == Some(victim.owner))
        });
        let mut offers = Vec::new();
        let ctx = RunCtx {
            ev: Some(ship),
            ..Default::default()
        };
        for (&id, s) in &state.ships {
            for card in ability::slots(s) {
                let Some(p) = ability::program(state, s, card) else {
                    continue;
                };
                for (i, a) in p.abilities.iter().enumerate() {
                    let When::Window(Window::Damage(effect)) = a.when else {
                        continue;
                    };
                    if (roll == 0
                        && match effect {
                            DamageChange::DiscardForStrain => false,
                            DamageChange::DealFaceup => {
                                super::damage::draw_count(state, ship).is_none()
                            }
                            _ => true,
                        })
                        || !ability::supported(a)
                        || (effect == DamageChange::PreventObstacleOrBomb && !hazard)
                    {
                        continue;
                    }
                    let src = AbilityRef {
                        ship: id,
                        card,
                        ability: i as u8,
                    };
                    let owner = s.owner;
                    let env = Env {
                        st: state,
                        src,
                        owner,
                        ctx: &ctx,
                    };
                    if env.cond(&a.cond) && env.can_pay(&a.cost) {
                        offers.push(Offer { src, effect, owner });
                    }
                }
            }
        }
        if offers.is_empty() {
            return None;
        }
        Some(Self {
            ship,
            roll,
            hits,
            crits,
            key,
            offers,
            answers: vec![],
            cursor: 0,
            player: None,
            draw: vec![],
            choices: vec![],
            discarded: vec![],
        })
    }

    /// Wynik po zapobieżeniu, przed zastąpieniem pojedynczej karty.
    /// W pakiecie mieszanym pierwsze w kolejce są zwykłe trafienia.
    pub(crate) fn effective(&self) -> (u8, u8) {
        use DamageChange::{PreventAll, PreventObstacleOrBomb, PreventOne};
        match self.answers.first() {
            Some((_, Answer::Card(PreventAll))) => (0, 0),
            Some((_, Answer::Card(PreventOne | PreventObstacleOrBomb))) if self.hits > 0 => {
                (self.hits - 1, self.crits)
            }
            Some((_, Answer::Card(PreventOne | PreventObstacleOrBomb))) => {
                (0, self.crits.saturating_sub(1))
            }
            _ => (self.hits, self.crits),
        }
    }

    /// Losowanie Maareka jest obowiązkowe, jeśli w puli zostały co najmniej
    /// dwie karty. Sprawdzamy bieżący dobór razem z kartami odrzuconymi
    /// w tej samej paczce obrażeń. Nazwa może wystąpić więcej niż raz.
    fn valid_draw(&self) -> bool {
        let selecting = self
            .choices
            .iter()
            .any(|o| o.effect == DamageChange::ChooseThree);
        if (selecting && !(2..=3).contains(&self.draw.len()))
            || (!selecting && !self.draw.is_empty())
        {
            return false;
        }
        let mut available = DamageKind::ALL.map(DamageKind::copies);
        self.discarded.iter().chain(&self.draw).all(|kind| {
            let count = &mut available[kind.index()];
            if *count == 0 {
                return false;
            }
            *count -= 1;
            true
        })
    }

    pub(crate) fn valid(&self, next: ObjectId, top: Option<&ability::Frame>) -> bool {
        if self.direct() {
            let Some(frame) = top else {
                return false;
            };
            let step = usize::from(frame.pc)
                .checked_sub(frame.cost.len() + 1)
                .and_then(|i| frame.steps.get(i));
            if frame.wait.is_some()
                || !matches!(step, Some(crate::ability::Step::DealFacedown(_)))
                || (self.roll == 0
                    && (self.key != [0; 32]
                        || !self.answers.is_empty()
                        || !(1..=2).contains(&self.cursor)
                        || self.offers.iter().any(|o| match o.effect {
                            DamageChange::DiscardForStrain => o.src.ship != self.ship,
                            DamageChange::DealFaceup => o.src.ship == self.ship,
                            _ => true,
                        })))
            {
                return false;
            }
        }
        self.ship != 0
            && self.ship < next
            && self.hits.saturating_add(self.crits) <= crate::action::MAX_DICE
            && self.valid_draw()
            && self.answers.len() <= 256
            && self.choices.len() <= self.offers.len()
            && self.discarded.len() <= 33
            && self.player.is_some()
            && self.choices.first().map(|o| o.owner) == self.player
            && self.answers.windows(2).all(|a| a[0].0 < a[1].0)
            && self
                .answers
                .last()
                .is_none_or(|(cursor, _)| *cursor < self.cursor)
            && self
                .offers
                .iter()
                .all(|o| o.src.ship > 0 && o.src.ship < next)
            && self.choices.iter().all(|o| self.offers.contains(o))
    }

    pub(crate) fn asks(&self, effect: DamageChange) -> bool {
        self.offers.iter().any(|o| o.effect == effect)
    }

    pub(crate) fn ask(
        &mut self,
        st: &GameState,
        effects: &[DamageChange],
        draw: Vec<DamageKind>,
    ) -> Answer {
        if self.player.is_some() {
            return Answer::Done;
        }
        self.cursor += 1;
        if let Some((_, a)) = self.answers.iter().find(|(i, _)| *i == self.cursor) {
            return *a;
        }
        self.choices = self
            .offers
            .iter()
            .copied()
            .filter(|o| effects.contains(&o.effect) && payable(st, *o))
            .collect();
        if let Some(first) = self.choices.first() {
            self.player = Some(first.owner);
            self.draw = draw;
        }
        Answer::Done
    }

    pub(crate) fn validate(
        &self,
        _st: &GameState,
        actor: PlayerId,
        a: &Action,
    ) -> Result<(), RuleError> {
        if matches!(
            a,
            Action::Chat { .. }
                | Action::Undo
                | Action::RollContribute { .. }
                | Action::RollReveal { .. }
        ) {
            return Ok(());
        }
        if self.player == Some(actor)
            && match a {
                Action::AbilityInput {
                    input: AbilityInput::Done,
                } => self.draw.is_empty(),
                Action::AbilityInput {
                    input: AbilityInput::Option(n),
                } => usize::from(*n) < self.draw.len(),
                Action::UseCardAbility {
                    ship,
                    card,
                    ability,
                } => {
                    self.draw.is_empty()
                        && self.choices.iter().any(|o| {
                            o.src
                                == AbilityRef {
                                    ship: *ship,
                                    card: *card,
                                    ability: *ability,
                                }
                        })
                }
                _ => false,
            }
        {
            Ok(())
        } else {
            Err(RuleError::Pending { ship: self.ship })
        }
    }

    fn reset(&mut self) {
        self.player = None;
        self.draw.clear();
        self.choices.clear();
        self.discarded.clear();
        self.cursor = 0;
    }
}

/// Bez kart wpływających na te obrażenia nie wykonujemy projekcji.
pub(crate) fn pending(st: &mut GameState) -> bool {
    let Some(r) = &st.abilities.damage_review else {
        return false;
    };
    if r.roll == 0 {
        return r.player.is_some();
    }
    let mut trial = st.clone();
    let mut fx = Effects {
        events: vec![],
        ops: vec![],
    };
    if r.direct() {
        super::damage::direct_faceup(
            &mut trial,
            r.ship,
            r.roll,
            &mut RollStream::new(r.key),
            &mut fx,
        );
    } else {
        super::damage::suffer(
            &mut trial,
            r.ship,
            u16::from(r.hits),
            u16::from(r.crits),
            &mut RollStream::new(r.key),
            &mut fx,
        );
    }
    if trial
        .abilities
        .damage_review
        .as_ref()
        .is_some_and(|r| r.player.is_some())
    {
        st.abilities.damage_review = trial.abilities.damage_review;
        true
    } else {
        false
    }
}

/// Ziarno obu graczy jest już ustalone. Pozostałe zastąpienia odkrytej
/// karty korzystają z tej samej kolejki co przy zwykłych obrażeniach.
pub(crate) fn faceup(
    st: &mut GameState,
    ship: ObjectId,
    roll: RollId,
    key: Secret32,
    fx: &mut Effects,
) {
    st.abilities.damage_review = Review::collect(st, ship, roll, 0, 0, key);
    if !pending(st) {
        super::damage::direct_faceup(st, ship, roll, &mut RollStream::new(key), fx);
    }
}

pub(crate) fn answer(
    st: &mut GameState,
    actor: PlayerId,
    a: &Action,
    fx: &mut Effects,
) -> Result<(), ActionError> {
    let err = ActionError::AbilityDenied {
        reason: AbilityDeny::BadInput,
    };
    let mut r = st.abilities.damage_review.take().ok_or(err)?;
    let choice = match a {
        Action::UseCardAbility {
            ship,
            card,
            ability,
        } => {
            let src = AbilityRef {
                ship: *ship,
                card: *card,
                ability: *ability,
            };
            let offer = r
                .choices
                .iter()
                .find(|o| o.src == src && o.owner == actor)
                .ok_or(err)?;
            let spec = ability::spec(st, src).ok_or(err)?.clone();
            let s = st.ships.get_mut(ship).ok_or(err)?;
            match spec.cost.as_slice() {
                [Cost::Charge(n)] => {
                    let (counter, _) = charge_slot(s, *card).ok_or(err)?;
                    let left = s.counter(counter).checked_sub(u16::from(*n)).ok_or(err)?;
                    fx.set_counter(s, *ship, counter, left);
                }
                [Cost::Force(n)] => {
                    if !fx.spend_force(s, *ship, u16::from(*n)) {
                        return Err(err);
                    }
                }
                [] => {}
                _ => return Err(err),
            }
            fx.events.push(Event::AbilityFinished {
                ship: *ship,
                card: *card,
                ability: *ability,
                cancelled: false,
            });
            if offer.effect == DamageChange::DiscardForStrain {
                super::give_token(st, actor, *ship, crate::state::Token::Strain, fx)?;
            }
            if offer.effect == DamageChange::Compassion {
                super::damage::deal_facedown(st, *ship, fx);
                let helper = st.ships.get_mut(ship).ok_or(err)?;
                if helper.damage.len() >= 2
                    && let Some(c) = &helper.card
                {
                    let to = helper
                        .counter(Counter::Force)
                        .saturating_add(2)
                        .min(c.force);
                    fx.set_counter(helper, *ship, Counter::Force, to);
                }
            }
            Answer::Card(offer.effect)
        }
        Action::AbilityInput {
            input: AbilityInput::Option(n),
        } => Answer::Draw(*r.draw.get(usize::from(*n)).ok_or(err)?),
        Action::AbilityInput {
            input: AbilityInput::Done,
        } => Answer::Done,
        _ => return Err(err),
    };
    if r.roll == 0 {
        match choice {
            Answer::Card(DamageChange::DealFaceup) => {
                let i = st.abilities.runs.len().checked_sub(1).ok_or(err)?;
                let ship = r.ship;
                let owner = st.ship(ship).ok_or(err)?.owner;
                let n = super::damage::draw_count(st, ship).ok_or(err)?;
                ability::run::set_wait(
                    st,
                    fx,
                    i,
                    owner,
                    ability::Wait::DealFaceup {
                        ship,
                        n,
                        roll: None,
                    },
                );
                return Ok(());
            }
            Answer::Done => {
                if r.choices
                    .iter()
                    .any(|o| o.effect == DamageChange::DiscardForStrain)
                {
                    r.player = None;
                    r.ask(st, &[DamageChange::DealFaceup], vec![]);
                    if r.player.is_some() {
                        st.abilities.damage_review = Some(r);
                        return Ok(());
                    }
                }
                super::damage::deal_facedown(st, r.ship, fx);
            }
            Answer::Card(DamageChange::DiscardForStrain) => {}
            _ => return Err(err),
        }
        ability::run::drive(st, fx);
        return Ok(());
    }
    let (roll, ship, hits, crits, key) = (r.roll, r.ship, r.hits, r.crits, r.key);
    r.answers.push((r.cursor, choice));
    r.reset();
    st.abilities.damage_review = Some(r);
    if pending(st) {
        return Ok(());
    }
    if hits == 0 && crits == 0 {
        super::damage::direct_faceup(st, ship, roll, &mut RollStream::new(key), fx);
        ability::run::drive(st, fx);
        return Ok(());
    }
    let spec = RollSpec::Damage { ship, hits, crits };
    let owner = st.ship(ship).ok_or(err)?.owner;
    let ev = crate::reducer::finish_damage(st, owner, roll, &spec, key, fx)?;
    super::attack_roll_revealed(st, roll, &spec, fx);
    ability::roll_revealed(st, roll, &ev, fx);
    fx.ops.push(UndoOp::Roll {
        roll,
        target: roll,
        before: None,
        after: st.roll_results.get(&roll).cloned(),
    });
    fx.events.insert(0, ev);
    Ok(())
}
