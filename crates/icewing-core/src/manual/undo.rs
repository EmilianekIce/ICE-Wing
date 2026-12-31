//! Odwrócenie wymaga obecności obu granic i wspólnego wpisu na końcu
//! rozgrywki. Rozmowa nie przesuwa tej granicy.

use super::*;
use crate::action::{MAX_DICE, MAX_UNDO};
use crate::rules::{
    ability::AbilityRuntime, activation::Activation, devices::Devices, mission::Mission,
    obstacle::Obstacles, reserve::Reserve,
};
use crate::state::{Attack, Dial, MAX_PENDING, Pending, RollResult, Ship};

/// Dane odtwarzalne bez logu, bez zagnieżdżania wcześniejszych stosów.
/// Z żywych statków pomijamy niezmienny program kart. Wyniki historycznych
/// rzutów i dane stołu, których wpis nie dotknął, pozostają w GameState.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualUndo {
    ships: BTreeMap<ObjectId, Ship>,
    dials: Option<BTreeMap<ObjectId, Dial>>,
    phase: Phase,
    round: u16,
    first_player: Option<PlayerId>,
    activation: Option<Activation>,
    attack: Option<Attack>,
    results: BTreeMap<RollId, RollResult>,
    abilities: Option<AbilityRuntime>,
    pending: Option<Vec<Pending>>,
    mission: Option<Mission>,
    devices: Option<Devices>,
    reserve: Option<Reserve>,
    obstacles: Option<Obstacles>,
    scores: [u16; 2],
}

fn changed<T: PartialEq + Clone>(before: &T, after: &T) -> Option<T> {
    (before != after).then(|| before.clone())
}

impl ManualUndo {
    fn capture(old: &GameState, new: &GameState) -> Self {
        let ships = old
            .ships
            .iter()
            .filter_map(|(&id, s)| {
                let current = new.ship(id);
                if current == Some(s) {
                    return None;
                }
                let mut data = s.clone();
                if current.is_some() {
                    data.card = None;
                }
                Some((id, data))
            })
            .collect();
        let results = old
            .roll_results
            .iter()
            .filter(|(id, result)| new.roll_results.get(id) != Some(*result))
            .map(|(&id, result)| (id, result.clone()))
            .collect();
        Self {
            ships,
            dials: changed(&old.dials, &new.dials),
            phase: old.phase,
            round: old.round,
            first_player: old.first_player,
            activation: old.activation,
            attack: old.attack.clone(),
            results,
            abilities: changed(&old.abilities, &new.abilities),
            pending: changed(&old.pending, &new.pending),
            mission: changed(&old.mission, &new.mission),
            devices: changed(&old.devices, &new.devices),
            reserve: changed(&old.reserve, &new.reserve),
            obstacles: changed(&old.obstacles, &new.obstacles),
            scores: old.players.each_ref().map(|p| p.score),
        }
    }

    pub(crate) fn saved_dials(
        &self,
    ) -> impl Iterator<Item = (ObjectId, crate::state::Digest)> + '_ {
        self.dials.iter().flatten().map(|(&id, d)| (id, d.commit))
    }

    pub(crate) fn bounded(&self, st: &GameState) -> bool {
        self.ships.len() <= MAX_ROWS
            && self.ships.iter().all(|(&id, s)| id > 0 && id < st.next_id
                && crate::state::pose_ok(s.pose) && s.damage.len() <= crate::state::MAX_DAMAGE_CARDS
                && s.card.as_ref().is_none_or(|c| c.check().is_ok()))
            && self.dials.as_ref().is_none_or(|d| d.len() <= MAX_ROWS && d.iter().all(|(&id, d)|
                id > 0 && id < st.next_id && (!d.executed || d.revealed.is_some())))
            && self.pending.as_ref().is_none_or(|p| p.len() <= MAX_PENDING)
            && self.results.len() <= 2
            && self.results.iter().all(|(&id, r)| id > 0 && id < st.next_roll
                && matches!(&r.outcome, crate::state::RollOutcome::Dice{ faces, color }
                    if faces.len() <= usize::from(MAX_DICE) && faces.iter().all(|&f| color.has_face(f))))
            && self.reserve.as_ref().is_none_or(|r| r.bounded(st.next_id))
            && self.devices.as_ref().is_none_or(|d| d.bounded(st.next_id))
    }

    fn restore(self, st: &mut GameState) {
        for (id, mut old) in self.ships {
            if let Some(current) = st.ships.get_mut(&id) {
                old.card = current.card.take();
            }
            st.ships.insert(id, old);
        }
        st.phase = self.phase;
        st.round = self.round;
        st.first_player = self.first_player;
        st.activation = self.activation;
        st.attack = self.attack;
        st.roll_results.extend(self.results);
        if let Some(d) = self.dials {
            st.dials = d;
        }
        if let Some(a) = self.abilities {
            st.abilities = a;
        }
        if let Some(p) = self.pending {
            st.pending = p;
        }
        if let Some(m) = self.mission {
            st.mission = m;
        }
        if let Some(d) = self.devices {
            st.devices = d;
        }
        if let Some(r) = self.reserve {
            st.reserve = r;
        }
        if let Some(o) = self.obstacles {
            st.obstacles = o;
        }
        for (player, score) in st.players.iter_mut().zip(self.scores) {
            player.score = score;
        }
    }
}

pub(super) fn record(
    old: &GameState,
    new: &mut GameState,
    actor: PlayerId,
    rows: &[ManualRow],
) -> Result<(), ManualProblem> {
    let before = Box::new(ManualUndo::capture(old, new));
    // Największa ramka ma 16 MiB. Stos mieści 32 takie wpisy.
    if !before.bounded(new) || postcard::to_allocvec(&before).map_or(true, |v| v.len() > 256 * 1024)
    {
        return Err(ManualProblem::Bounds);
    }
    let data = UndoOp::ManualBatch {
        rows: rows.to_vec(),
        before,
    };
    for (p, op) in [(actor, data), (actor.opponent(), UndoOp::ManualBoundary)] {
        let stack = &mut new.players[usize::from(p.index())].undo;
        if stack.len() >= MAX_UNDO {
            stack.remove(0);
        }
        stack.push(UndoEntry {
            seq: new.seq,
            ops: vec![op],
        });
    }
    Ok(())
}

pub(crate) fn blocked(st: &GameState, actor: PlayerId) -> bool {
    st.player(actor).undo.last().is_some_and(|e| {
        matches!(
            e.ops.as_slice(),
            [UndoOp::ManualBoundary | UndoOp::ManualBatch { .. }]
        )
    })
}

/// Najnowszy wspólny wpis, o ile po nim nikt nie zagrał.
pub fn reversible(st: &GameState) -> Option<(u64, Vec<ManualRow>)> {
    let mut seq = st.seq;
    for line in st.chat.iter().rev() {
        if line.seq != seq {
            break;
        }
        seq = seq.checked_sub(1)?;
    }
    let [a, b] = st.players.each_ref().map(|p| p.undo.last());
    let (a, b) = (a?, b?);
    if a.seq != seq || b.seq != seq || !st.rolls.is_empty() {
        return None;
    }
    match (a.ops.as_slice(), b.ops.as_slice()) {
        ([UndoOp::ManualBatch { rows, .. }], [UndoOp::ManualBoundary])
        | ([UndoOp::ManualBoundary], [UndoOp::ManualBatch { rows, .. }]) => {
            Some((seq, rows.clone()))
        }
        _ => None,
    }
}

pub(crate) fn revert(st: &mut GameState, of_seq: u64) -> Result<Vec<Event>, ActionError> {
    let fail = ActionError::Manual {
        row: 0,
        problem: ManualProblem::Revert,
    };
    let (_, rows) = reversible(st)
        .filter(|(seq, _)| *seq == of_seq)
        .ok_or(fail)?;
    let [a, b] = st.players.each_mut().map(|p| p.undo.pop());
    let before = [a, b]
        .into_iter()
        .flatten()
        .flat_map(|e| e.ops)
        .find_map(|op| match op {
            UndoOp::ManualBatch { before, .. } => Some(before),
            _ => None,
        })
        .ok_or(fail)?;
    before.restore(st);
    st.seq = st.seq.checked_add(1).ok_or(fail)?;
    st.validate().map_err(|_| fail)?;
    Ok(vec![Event::ManualApplied {
        rows,
        templates: Default::default(),
        reversed: Some(of_seq),
    }])
}
