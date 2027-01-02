//! Estimate the match result for the likely surviving formations. Split
//! each ship into no points, half and destruction. Never award half twice.
use super::*;

pub(super) struct Standings {
    score: [f64; 2],
    remaining: [u16; 2],
    scenario: Scenario,
    pub last: bool,
}

#[derive(Clone, Copy)]
struct Branch {
    probability: f64,
    score: [f64; 2],
    remaining: [u16; 2],
    lost_carriers: [u8; 2],
    control: [[u8; 5]; 2],
}

impl Standings {
    pub fn new(st: &GameState, me: PlayerId) -> Self {
        let current = [me, me.opponent()].map(|p| mission::score(st, p));
        Self {
            score: current.map(|s| f64::from(s.total())),
            remaining: current.map(|s| s.remaining),
            scenario: st.mission.scenario,
            last: st.round >= st.mission.scenario.last_round(),
        }
    }

    fn result(&self, b: Branch, scoring: &objectives::Scoring) -> f64 {
        match b.remaining {
            [0, 0] => return 0.,
            [0, _] => return -1.,
            [_, 0] => return 1.,
            _ => {}
        }
        let [a, bp] = scoring.points(b.control, b.lost_carriers);
        let (ours, theirs) = (b.score[0] + a, b.score[1] + bp);
        if self.scenario.is_strike()
            || (!self.last
                && (self.scenario.is_campaign()
                    || ours.max(theirs) < f64::from(self.scenario.target())))
        {
            return 0.;
        }
        match ours.total_cmp(&theirs) {
            std::cmp::Ordering::Less => -1.,
            std::cmp::Ordering::Equal => 0.,
            std::cmp::Ordering::Greater => 1.,
        }
    }

    pub fn utility(
        &self,
        scoring: &objectives::Scoring,
        teams: [&Team; 2],
        sides: &[Vec<Target>; 2],
    ) -> f64 {
        const LIMIT: usize = 32;
        let mut branches = vec![Branch {
            probability: 1.,
            score: self.score,
            remaining: self.remaining,
            lost_carriers: [0; 2],
            control: teams.map(|t| t.control),
        }];
        let mut next = Vec::new();
        for (i, fleet) in sides.iter().enumerate() {
            for (j, t) in fleet.iter().enumerate() {
                let half = if t.half == 0 {
                    0.
                } else {
                    t.mass[t.half.min(t.len)..t.len]
                        .iter()
                        .sum::<f64>()
                        .min(t.alive)
                };
                let dead = 1. - t.alive;
                if half + dead <= 1e-8 {
                    continue;
                }
                let partial = libm::floor(t.points / 2.);
                let full = if t.half == 0 {
                    t.points - partial
                } else {
                    t.points
                };
                for b in branches.drain(..) {
                    for (chance, points, destroyed) in [
                        (t.alive - half, 0., false),
                        (half, partial, false),
                        (dead, full, true),
                    ] {
                        if chance <= 0. {
                            continue;
                        }
                        let mut v = b;
                        v.probability *= chance;
                        v.score[1 - i] += points;
                        if destroyed {
                            v.remaining[i] = v.remaining[i].saturating_sub(1);
                            v.lost_carriers[i] += u8::from(t.carrier);
                            // Scramble markers remain claimed after destruction.
                            if self.scenario != Scenario::Scramble {
                                for (n, credit) in
                                    v.control[i].iter_mut().zip(teams[i].contributions[j])
                                {
                                    *n = n.saturating_sub(credit);
                                }
                            }
                        }
                        next.push(v);
                    }
                }
                if next.len() > LIMIT {
                    next.select_nth_unstable_by(LIMIT, |a, b| {
                        b.probability.total_cmp(&a.probability)
                    });
                    next.truncate(LIMIT);
                }
                std::mem::swap(&mut branches, &mut next);
            }
        }
        let mut prob = 0.;
        let mut result = 0.;
        for b in branches {
            prob += b.probability;
            result += b.probability * self.result(b, scoring);
        }
        result / prob.max(1e-9) * if self.last { 11. } else { 6. }
    }
}
