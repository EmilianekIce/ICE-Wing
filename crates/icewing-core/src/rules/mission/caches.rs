//! XWA Scenarios, s. 5 i 7. Rozszerzenie punktacji (WinConditionsRule.cs,
//! FlyCasual, Sandrem, MIT, c5ed93ae, NOTICE) o mechanikę obu misji XWA.

use super::*;
use crate::rules::{RANGE_BAND_UM, tokens};
use crate::state::Token;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct DropSite {
    player: PlayerId,
    cache: u8,
    pose: Pose,
    size: BaseSize,
}

/// Rozstawienie pozostaje niezmienne. Po pierwszym zrzucie pamiętamy także nowe położenia.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caches {
    positions: Vec<Point>,
    carriers: [Option<ObjectId>; 5],
    drops: Vec<DropSite>,
    spent: [bool; 3],
    knowledge: BTreeSet<ObjectId>,
    forget: Option<PlayerId>,
    seq: u64,
}

impl Caches {
    pub(super) fn public_board(&self) -> Self {
        Self {
            carriers: self.carriers,
            spent: self.spent,
            knowledge: self.knowledge.clone(),
            // on_table wymaga wyłącznie numeru żetonu oczekującego na zrzut.
            drops: self
                .drops
                .iter()
                .map(|d| DropSite {
                    cache: d.cache,
                    player: d.player,
                    pose: Pose::default(),
                    size: d.size,
                })
                .collect(),
            ..Default::default()
        }
    }

    pub(super) fn locations<'a>(&'a self, original: &'a [Point]) -> &'a [Point] {
        if self.positions.is_empty() {
            original
        } else {
            &self.positions
        }
    }

    pub(crate) fn bounded(&self, st: &GameState) -> bool {
        let ids = self
            .carriers
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>();
        let mut pending = BTreeSet::new();
        self.seq <= st.seq
            && matches!(self.positions.len(), 0 | 1 | 3 | 5)
            && self
                .positions
                .iter()
                .enumerate()
                .all(|(i, p)| objective_shape(Pose::new(p.x, p.y, st.mission.heading(i))).on_mat())
            && self.drops.len() <= 5
            && self.drops.iter().all(|d| {
                d.cache < 5 && pending.insert(d.cache) && self.carriers[d.cache as usize].is_none()
            })
            && self.knowledge.len() <= 2 * crate::squad::MAX_SQUAD_SHIPS
            && ids.len() == self.carriers.iter().flatten().count()
            && ids
                .iter()
                .chain(&self.knowledge)
                .all(|id| *id != 0 && *id < st.next_id)
    }
}

impl Mission {
    /// Położenia uzgodnione już po rozstawieniu zachowują geometrię
    /// rozstawienia z chwili postawienia przeszkód.
    pub(crate) fn manual_position(&mut self, index: usize, pose: Pose, seq: u64) -> bool {
        if !self.ready()
            || !self.on_table(index)
            || !objective_shape(pose).on_mat()
            || pose.heading != self.heading(index)
        {
            return false;
        }
        if self.caches.positions.is_empty() {
            self.caches.positions.clone_from(&self.markers.positions);
        }
        self.caches.positions[index] = Point {
            x: pose.x,
            y: pose.y,
        };
        self.caches.seq = seq;
        true
    }

    pub fn knows(&self, ship: ObjectId) -> bool {
        self.caches.knowledge.contains(&ship)
    }
    pub fn charged(&self, index: usize) -> bool {
        self.scenario == Scenario::AncientKnowledge && self.caches.spent.get(index) == Some(&false)
    }
    pub fn must_forget(&self) -> Option<PlayerId> {
        self.caches.forget
    }
    pub fn towing(&self, ship: ObjectId) -> Option<u8> {
        self.caches
            .carriers
            .iter()
            .position(|v| *v == Some(ship))
            .map(|i| i as u8)
    }
    pub fn on_table(&self, index: usize) -> bool {
        index < self.satellites().len()
            && self.caches.carriers[index].is_none()
            && !self.caches.drops.iter().any(|d| d.cache as usize == index)
    }
    pub fn dropping(&self) -> Option<(PlayerId, u8, Pose, BaseSize)> {
        self.caches
            .drops
            .first()
            .map(|d| (d.player, d.cache, d.pose, d.size))
    }
    pub(crate) fn caches_match(&self, after: &Caches) -> bool {
        self.caches == *after
    }

    pub(crate) fn caches_valid(&self, st: &GameState) -> bool {
        let c = &self.caches;
        if *c == Caches::default() {
            return true;
        }
        if !c.bounded(st)
            || st.phase == Phase::Setup
            || !self.ready()
            || (!c.positions.is_empty()
                && (c.positions.len() != self.markers.positions.len() || c.seq == 0))
        {
            return false;
        }
        match self.scenario {
            Scenario::AncientKnowledge => {
                c.knowledge
                    .iter()
                    .all(|&id| st.ship(id).is_some_and(|s| !destroyed(s)))
                    && c.forget.is_none_or(|p| {
                        st.phase == Phase::End
                            && self.objectives(st.round, p) == 4
                            && c.knowledge
                                .iter()
                                .any(|&id| st.ship(id).is_some_and(|s| s.owner == p))
                    })
                    && c.drops.is_empty()
                    && c.carriers == [None; 5]
            }
            Scenario::Salvage => {
                c.carriers.iter().flatten().all(|&id| {
                    st.ship(id)
                        .is_some_and(|s| !destroyed(s) && s.token_count(Token::Cloak) == 0)
                }) && c.knowledge.is_empty()
                    && c.forget.is_none()
                    && c.spent == [false; 3]
            }
            Scenario::ChanceEngagement
            | Scenario::Blitzwing
            | Scenario::Assault
            | Scenario::Scramble => {
                !c.positions.is_empty()
                    && c.drops.is_empty()
                    && c.carriers == [None; 5]
                    && c.spent == [false; 3]
                    && c.knowledge.is_empty()
                    && c.forget.is_none()
            }
            Scenario::Manual
            | Scenario::Yavin
            | Scenario::Coruscant
            | Scenario::Endor
            | Scenario::Trilogy(_) => false,
        }
    }

    pub(super) fn cache_counts(&self, state: &GameState) -> [u8; 2] {
        let mut n = [0; 2];
        for &id in self
            .caches
            .carriers
            .iter()
            .flatten()
            .chain(&self.caches.knowledge)
        {
            if let Some(s) = state.ship(id).filter(|s| !destroyed(s)) {
                n[usize::from(s.owner.index())] += 1;
            }
        }
        n
    }
}

pub(super) fn validate(st: &GameState, actor: PlayerId, a: &Action) -> Result<(), RuleError> {
    if matches!(
        a,
        Action::Chat { .. }
            | Action::Undo
            | Action::RollContribute { .. }
            | Action::RollReveal { .. }
    ) {
        return Ok(());
    }
    let m = &st.mission;
    if let Some((p, index, pose, size)) = m.dropping() {
        if let Action::DropCache { center } = a {
            let target = objective_shape(Pose::new(center.x, center.y, m.heading(index.into())));
            if p == actor
                && target.on_mat()
                && (1..=RANGE_BAND_UM).contains(&target.ship_distance_um(pose, size))
            {
                return Ok(());
            }
        }
        return Err(RuleError::PlaceCache);
    }
    if let Some(p) = m.must_forget() {
        return match a {
            Action::ForgetKnowledge { ship }
                if p == actor
                    && m.knows(*ship)
                    && st.ship(*ship).is_some_and(|s| s.owner == actor) =>
            {
                Ok(())
            }
            _ => Err(RuleError::ChooseKnowledge),
        };
    }
    match a {
        Action::DropCache { .. } => Err(RuleError::PlaceCache),
        Action::ForgetKnowledge { .. } => Err(RuleError::ChooseKnowledge),
        Action::Jettison { ship } => {
            if m.towing(*ship).is_none()
                || st.activation.is_none_or(|a| a.ship != *ship)
                || st.ship(*ship).is_none_or(|s| s.owner != actor)
                || st.abilities.busy()
                || !st.pending.is_empty()
            {
                Err(RuleError::CannotJettison)
            } else {
                Ok(())
            }
        }
        Action::Transmit { ship, cache } | Action::Tow { ship, cache } => {
            let tx = matches!(a, Action::Transmit { .. });
            let (scenario, kind) = if tx {
                (Scenario::AncientKnowledge, ActionKind::Transmit)
            } else {
                (Scenario::Salvage, ActionKind::Tow)
            };
            let s = st.ship(*ship).ok_or(RuleError::CacheDenied)?;
            if m.scenario != scenario
                || s.owner != actor
                || !action_step(st, *ship)
                || m.knows(*ship)
                || m.towing(*ship).is_some()
                || usize::from(*cache) >= m.satellites().len()
                || (!m.action_target(s, usize::from(*cache))
                    && (0..m.satellites().len()).any(|i| m.action_target(s, i)))
            {
                return Err(RuleError::CacheDenied);
            }
            validate_white(st, *ship, s, kind)
        }
        Action::PerformAction { ship, action, .. }
            if m.towing(*ship).is_some()
                && matches!(
                    action.kind(),
                    ActionKind::Cloak
                        | ActionKind::BarrelRoll
                        | ActionKind::Boost
                        | ActionKind::Slam
                ) =>
        {
            Err(RuleError::Towing)
        }
        Action::AddToken {
            ship,
            token: Token::Cloak,
        } if m.towing(*ship).is_some() => Err(RuleError::Towing),
        Action::ExecuteActionMove { ship, action_move }
            if m.towing(*ship).is_some()
                && crate::squad::BarKind::from_move(*action_move).is_some() =>
        {
            Err(RuleError::Towing)
        }
        _ => Ok(()),
    }
}

fn change(st: &mut GameState, f: impl FnOnce(&mut Caches)) -> UndoOp {
    let c = &mut st.mission.caches;
    let before = Box::new(c.clone());
    f(c);
    c.seq = st.seq;
    UndoOp::Caches {
        before,
        after: Box::new(c.clone()),
    }
}

pub(crate) fn spend_knowledge(st: &mut GameState, ship: ObjectId) -> UndoOp {
    change(st, |c| {
        c.knowledge.remove(&ship);
        c.forget = None;
    })
}

pub(crate) fn forget_knowledge(st: &mut GameState, ship: ObjectId) -> (Event, UndoOp) {
    (
        Event::KnowledgeDiscarded { ship },
        spend_knowledge(st, ship),
    )
}

pub(crate) fn cache_action(
    st: &mut GameState,
    ship: ObjectId,
    cache: u8,
    transmitted: bool,
) -> Effects {
    let i = usize::from(cache);
    let kind = if transmitted {
        ActionKind::Transmit
    } else {
        ActionKind::Tow
    };
    let success = st.mission.action_target(&st.ships[&ship], i);
    let s = st.ships.get_mut(&ship).expect("zweryfikowany statek");
    s.actions.insert(kind);
    let mut fx = Effects {
        events: vec![Event::CacheAction {
            ship,
            cache,
            transmitted,
            success,
        }],
        ops: vec![UndoOp::ActionPerformed { ship, kind }],
    };
    if success {
        if !transmitted {
            for _ in 0..s.token_count(Token::Cloak) {
                tokens::lose(s, ship, Token::Cloak, &mut fx);
            }
        }
        fx.ops.push(change(st, |c| {
            if transmitted {
                c.spent[i] = true;
                c.knowledge.insert(ship);
            } else {
                c.carriers[i] = Some(ship);
            }
        }));
    }
    fx
}

pub(super) fn after_scoring(st: &mut GameState, fx: &mut Effects) {
    if st.mission.scenario != Scenario::AncientKnowledge {
        return;
    }
    let forget = PlayerId::ALL
        .into_iter()
        .find(|&p| st.mission.objectives(st.round, p) == 4);
    if st.mission.caches.spent != [false; 3] || forget.is_some() {
        fx.ops.push(change(st, |c| {
            c.spent = [false; 3];
            c.forget = forget;
        }));
    }
}

fn release(
    st: &mut GameState,
    ship: ObjectId,
    owner: PlayerId,
    pose: Pose,
    size: BaseSize,
) -> (Event, UndoOp) {
    let cache = st.mission.towing(ship).expect("statek holujący");
    let op = change(st, |c| {
        c.carriers[usize::from(cache)] = None;
        c.drops.push(DropSite {
            player: owner.opponent(),
            cache,
            pose,
            size,
        });
    });
    (Event::CacheJettisoned { ship, cache }, op)
}

pub(crate) fn jettison(st: &mut GameState, ship: ObjectId) -> (Event, UndoOp) {
    let s = &st.ships[&ship];
    let (owner, pose, size) = (s.owner, s.pose, s.size);
    release(st, ship, owner, pose, size)
}

pub(crate) fn drop_cache(st: &mut GameState, center: Point) -> (Event, UndoOp) {
    let cache = st.mission.caches.drops[0].cache;
    let positions = st.mission.markers.positions.clone();
    let op = change(st, |c| {
        c.drops.remove(0);
        if c.positions.is_empty() {
            c.positions = positions;
        }
        c.positions[usize::from(cache)] = center;
    });
    (Event::CacheDropped { cache, center }, op)
}

/// Sprzątanie po zdarzeniach bieżącego wpisu, w tym obrażeniach z karty i ucieczce.
/// Po ucieczce liczy się pozycja sprzed manewru, po zniszczeniu ostatnia pozycja.
pub(crate) fn settle(
    st: &mut GameState,
    before: &[(ObjectId, PlayerId, Pose, BaseSize)],
    events: &mut Vec<Event>,
    ops: &mut Vec<UndoOp>,
) {
    for &(id, owner, old_pose, size) in before {
        let gone = st.ship(id).is_none_or(destroyed) || super::super::reserve::fleeing(st, id);
        if gone && st.mission.knows(id) {
            ops.push(spend_knowledge(st, id));
        }
        if st.mission.towing(id).is_none() {
            continue;
        }
        let crit = events
            .iter()
            .any(|e| matches!(e,Event::DamageSuffered{ship,crits,..} if *ship==id && *crits>0));
        if gone || crit {
            let pose = st
                .ship(id)
                .map(|s| s.pose)
                .or_else(|| {
                    events.iter().find_map(|e| match e {
                        Event::Moved { ship, to, .. } if *ship == id => Some(*to),
                        _ => None,
                    })
                })
                .unwrap_or(old_pose);
            let fled = super::super::reserve::fleeing(st, id)
                || events
                    .iter()
                    .any(|e| matches!(e,Event::ShipFled {ship,..} if *ship==id));
            let (ev, op) = release(st, id, owner, if fled { old_pose } else { pose }, size);
            events.push(ev);
            ops.push(op);
        }
    }
}
