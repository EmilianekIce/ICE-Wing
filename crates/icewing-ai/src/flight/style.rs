//! A small prior on the opponent's preferred lines. No plans, commitments or
//! actual dials are stored. Learn only from public, completed activations.
use super::*;
use geometry::{Bearing, ManeuverExtra};
use icewing_core::state::Phase;
use std::collections::BTreeMap;

const HISTORY: u16 = 5;
const GROUPS: usize = 5;

fn group(m: Maneuver) -> usize {
    match m.bearing {
        _ if m.extra != ManeuverExtra::None || m.speed == 0 => 4,
        Bearing::Straight if m.speed >= 3 => 0,
        Bearing::Straight => 1,
        Bearing::Bank => 2,
        Bearing::Turn => 3,
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Style {
    /// Excess choices relative to the printed dial, one observation per
    /// round and ship. Repainting the board cannot count a move twice.
    history: BTreeMap<(u16, ObjectId), [f64; GROUPS]>,
}

impl Style {
    pub(crate) fn observe(&mut self, st: &GameState, me: PlayerId) {
        self.history
            .retain(|&(round, _), _| round <= st.round && st.round - round <= HISTORY);
        if !matches!(st.phase, Phase::Activation | Phase::Engagement | Phase::End) {
            return;
        }
        for (&id, ship) in &st.ships {
            if ship.owner == me {
                continue;
            }
            let key = (st.round, id);
            let Some(revealed) = st
                .dials
                .get(&id)
                .filter(|d| d.owner == ship.owner && d.executed && !ship.ion_maneuver)
                .and_then(|d| d.revealed)
            else {
                self.history.remove(&key); // e.g. Undo
                continue;
            };
            let Some(card) = ship.card.as_ref().filter(|c| !c.dial.is_empty()) else {
                continue;
            };
            self.history.entry(key).or_insert_with(|| {
                let mut excess = [0.; GROUPS];
                excess[group(revealed)] = 1.;
                for d in &card.dial {
                    excess[group(d.maneuver)] -= 1. / card.dial.len() as f64;
                }
                excess
            });
        }
    }

    fn preference(&self, now: u16, id: ObjectId) -> [f64; GROUPS] {
        let mut excess = [0.; GROUPS];
        let mut samples = 0.;
        for (&(round, ship), record) in &self.history {
            if round >= now || now - round > HISTORY {
                continue;
            }
            let weight = if id == ship { 1. } else { 0.25 };
            samples += weight;
            for (n, x) in excess.iter_mut().zip(record) {
                *n += weight * x;
            }
        }
        if samples < 2. {
            return [0.; GROUPS];
        }
        // Shrink short histories towards neutral. Even a consistent habit
        // must never outweigh flying off the mat or an obvious shot.
        excess.map(|x| (0.55 * x / (samples + 3.)).clamp(-0.25, 0.25))
    }

    pub(super) fn adjust(&self, round: u16, enemy: &mut Craft) {
        let bias = self.preference(round, enemy.id);
        for p in &mut enemy.paths {
            p.score += bias[group(p.dial)];
        }
        enemy.paths.sort_by(|a, b| b.score.total_cmp(&a.score));
    }
}

#[test]
fn history_uses_only_completed_reveals_once_and_expires() {
    use super::tests::squad;
    use icewing_core::state::Dial;
    let me = PlayerId::Guest;
    let fast = Maneuver::straight(5);
    let turn = Maneuver::turn(geometry::Direction::Right, 2);
    let mut st = GameState::new(Default::default());
    squad(&mut st, me.opponent(), &[Pose::default()], &[fast, turn]);
    st.phase = Phase::Activation;
    let mut style = Style::default();
    let mut d = Dial {
        owner: me.opponent(),
        commit: [3; 32],
        revealed: None,
        executed: false,
        shown: None,
    };
    st.round = 1;
    st.dials.insert(1, d);
    style.observe(&st, me);
    d.revealed = Some(fast);
    st.dials.insert(1, d);
    style.observe(&st, me);
    assert!(style.history.is_empty());
    d.executed = true;
    st.dials.insert(1, d);
    for _ in 0..10 {
        style.observe(&st, me);
    }
    assert_eq!(style.history.len(), 1);
    assert_eq!(style.preference(2, 1), [0.; GROUPS]);
    st.round = 2;
    style.observe(&st, me);
    assert_eq!(style.preference(2, 1), [0.; GROUPS]);
    let pref = style.preference(3, 1);
    assert!(pref[group(fast)] > 0. && pref[group(turn)] < 0.);
    assert!(pref.iter().all(|v| v.abs() <= 0.25));
    st.dials.clear();
    style.observe(&st, me);
    assert_eq!(style.history.len(), 1);
    st.phase = Phase::Planning;
    st.round = 8;
    style.observe(&st, me);
    assert!(style.history.is_empty());
}
