//! Master compares whole squadrons, including plausible deviations from the
//! opponent's best line. The same dial vector must face *every* reply.
//! Everything here is an estimate on public board geometry, never a game roll.
use super::*;
mod finish;

const CAP: usize = DICE * icewing_core::squad::MAX_SQUAD_SHIPS;

#[derive(Clone)]
struct Target {
    hp: usize,
    half: usize,
    points: f64,
    carrier: bool,
    // Damage already assigned by higher or equal initiative shooters. Dead
    // ships are implicit (one minus the sum of the surviving mass).
    mass: [f64; CAP],
    len: usize,
    alive: f64,
    before_group: f64,
}

impl Target {
    fn new(board: &Board, c: &Craft) -> Self {
        let s = c.ship;
        let hp = (usize::from(s.counter(Counter::Hull)) + usize::from(s.counter(Counter::Shields)))
            .max(1);
        let half_hp = s
            .card
            .as_ref()
            .map_or(0, |k| (usize::from(k.hull) + usize::from(k.shields)) / 2);
        let mut mass = [0.; CAP];
        mass[0] = 1.;
        let paid = (1..board.state.round.min(mission::LAST_ROUND + 1)).any(|round| {
            board
                .state
                .mission
                .round_score(round, s.owner.opponent())
                .is_some_and(|row| row.ships.iter().any(|loss| loss.ship == c.id && !loss.full))
        });
        Self {
            hp,
            half: if paid { 0 } else { hp.saturating_sub(half_hp) },
            points: s.card.as_ref().map_or(0., |k| f64::from(k.points)),
            carrier: board.state.mission.knows(c.id) || board.state.mission.towing(c.id).is_some(),
            mass,
            len: 1,
            alive: 1.,
            before_group: 1.,
        }
    }

    fn passage(&mut self, risk: hazard::Hazard) {
        if risk.guaranteed == 0 && risk.rolls == 0 {
            return;
        }
        self.mass.fill(0.);
        self.len = (risk.guaranteed + risk.rolls + 1).min(self.hp).min(CAP);
        risk.damage(|n, chance| {
            if n < self.len {
                self.mass[n] = chance;
            }
        });
        self.alive = self.mass[..self.len].iter().sum::<f64>().clamp(0., 1.);
        self.before_group = self.alive;
    }

    /// The incremental value of assigning this single shot here. Account for
    /// damage already covered, half points and lost return fire on destruction.
    fn benefit(&self, shot: Shot, closing: bool) -> f64 {
        let mut damage = 0.;
        let mut kills = 0.;
        let mut halves = 0.;
        let mut raw = 0.;
        for (i, &p) in shot.hits.iter().enumerate() {
            if p == 0. {
                continue;
            }
            let n = i + 1;
            raw += n as f64 * f64::from(p);
            for (prev, &mass) in self.mass[..self.len].iter().enumerate() {
                let chance = mass * f64::from(p);
                damage += chance * n.min(self.hp - prev) as f64;
                if prev + n >= self.hp {
                    kills += chance;
                }
                if prev < self.half && prev + n >= self.half {
                    halves += chance;
                }
            }
        }
        let value = if raw > 0. {
            shot.value / raw
        } else {
            return shot.value * self.alive;
        };
        let half_points = libm::floor(self.points * 0.5);
        let full = self.points - half_points;
        let points = halves * half_points + kills * full;
        let deny = if self.carrier { 1.65 } else { 0.72 };
        damage * value + kills * deny + points * if closing { 0.42 } else { 0.14 }
    }

    fn apply(&mut self, shot: Shot, active: f64) {
        let prob: f64 = shot.hits.iter().map(|&x| f64::from(x)).sum();
        if prob == 0. {
            return;
        }
        // Descending order lets each die distribution be convolved in place.
        for prev in (0..self.len).rev() {
            let from = self.mass[prev] * active;
            self.mass[prev] -= from * prob.min(1.);
            for (i, &p) in shot.hits.iter().enumerate() {
                let next = prev + i + 1;
                if next >= self.hp || next >= CAP {
                    break;
                }
                self.mass[next] += from * f64::from(p);
            }
        }
        self.len = (self.len + DICE).min(self.hp).min(CAP);
        self.alive = self.mass[..self.len].iter().sum::<f64>().clamp(0., 1.);
    }
}

/// One row per pair of ships. The expensive arc tests are shared by all
/// squad plans. The two sides pick targets only after positions are known.
struct Matchup<'a> {
    us: &'a [Craft<'a>],
    them: &'a [Craft<'a>],
    pairs: &'a [Vec<Duel>],
    shooters: Vec<(u8, bool, usize)>,
    targets: [Vec<Target>; 2],
    closing: bool,
    finish: Option<finish::Standings>,
    caution: f64,
}

impl Matchup<'_> {
    fn combat(&self, plan: &Team, reply: &Team, scoring: &objectives::Scoring) -> f64 {
        let duel = |i: usize, j: usize| {
            let row = &self.pairs[i * self.them.len() + j];
            row[plan.picks[i] * self.them[j].paths.len() + reply.picks[j]]
        };
        let mut score = 0.;
        for (i, a) in self.us.iter().enumerate() {
            for (j, b) in self.them.iter().enumerate() {
                if duel(i, j).overlap {
                    score += match a.initiative.cmp(&b.initiative) {
                        std::cmp::Ordering::Less => 0.48,
                        std::cmp::Ordering::Equal => -0.22,
                        std::cmp::Ordering::Greater => -1.12,
                    };
                }
            }
        }
        let mut sides = self.targets.clone();
        for ((fleet, team), targets) in [(self.us, plan), (self.them, reply)]
            .into_iter()
            .zip(&mut sides)
        {
            for ((c, &i), target) in fleet.iter().zip(&team.picks).zip(targets) {
                target.passage(c.paths[i].hazard);
            }
        }
        let mut group = None;
        for &(initiative, enemy, index) in &self.shooters {
            if group != Some(initiative) {
                for t in sides.iter_mut().flatten() {
                    t.before_group = t.alive;
                }
                group = Some(initiative);
            }
            // Simultaneous fire is preserved on initiative ties.
            let active = sides[usize::from(enemy)][index].before_group;
            if active < 0.001 {
                continue;
            }
            let targets = &mut sides[usize::from(!enemy)];
            let mut best = None;
            for (j, target) in targets.iter().enumerate() {
                let shot = if enemy {
                    duel(j, index).threat
                } else {
                    duel(index, j).fire
                };
                if shot.value <= 0. {
                    continue;
                }
                let gain = target.benefit(shot, self.closing);
                if best.is_none_or(|(v, _, _)| gain > v) {
                    best = Some((gain, j, shot));
                }
            }
            if let Some((gain, j, shot)) = best {
                targets[j].apply(shot, active);
                score += gain * active * if enemy { -self.caution } else { 1. };
            }
        }
        if let Some(end) = &self.finish {
            let result = end.utility(scoring, [plan, reply], &sides);
            // A winning line can justify foregoing a shot or crossing a rock.
            if end.last {
                score *= 0.38;
            }
            score += result;
        }
        score
    }
}

fn alternatives(board: &Board, enemy: PlayerId, ships: &[Craft], beam: &[Team]) -> Vec<Team> {
    // Stratified lines cover likely routes outside the top few coordinated
    // replies. Rotate independently by ship. No dice, seeds or commitments.
    let mut replies = Vec::new();
    for candidate in beam {
        let different = replies.iter().all(|other: &Team| {
            other
                .picks
                .iter()
                .zip(&candidate.picks)
                .filter(|(a, b)| a != b)
                .count()
                >= ships.len().div_ceil(3)
        });
        if different {
            replies.push(candidate.clone());
        }
        if replies.len() == 8 {
            break;
        }
    }
    const SAMPLES: usize = 16;
    for k in 0..SAMPLES {
        let mut reply = Team::default();
        for (i, ship) in ships.iter().enumerate() {
            let mut quantile = (((2 * i + 1) * k + i * 7) % SAMPLES) as f64 / SAMPLES as f64
                + 0.5 / SAMPLES as f64;
            let chosen = ship
                .paths
                .iter()
                .position(|p| {
                    quantile -= p.probability;
                    quantile <= 0.
                })
                .unwrap_or(0);
            let clear = |p: &Path| {
                reply
                    .picks
                    .iter()
                    .zip(ships)
                    .all(|(&j, s)| !p.base.overlaps(&s.paths[j].base))
            };
            let index = if clear(&ship.paths[chosen]) {
                chosen
            } else {
                ship.paths
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| clear(p))
                    .max_by(|a, b| a.1.probability.total_cmp(&b.1.probability))
                    .map_or(chosen, |(j, _)| j)
            };
            reply.picks.push(index);
            reply.cover(board, enemy, &ship.paths[index], &[0.; 5]);
        }
        replies.push(reply);
    }
    replies
}

pub(super) struct Choice {
    pub index: usize,
    pub replies: Vec<Vec<(ObjectId, Maneuver)>>,
}

/// Approximate simultaneous best responses over *whole* formations. The
/// rival evaluates each reply against the same mix of our plans. Keep a
/// substantial share of the original forecast for less predictable play.
fn counterplay(rows: &[Vec<f64>], prior: &[f64], rival: &[f64]) -> Vec<f64> {
    fn blend(probs: &mut [f64], values: &[f64]) {
        let best = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let weight = |v: f64| libm::exp((v - best) / 0.94);
        let sum: f64 = values.iter().map(|&v| weight(v)).sum();
        for (p, &v) in probs.iter_mut().zip(values) {
            *p = 0.6 * *p + 0.4 * weight(v) / sum;
        }
    }
    let mut them = vec![1. / rival.len() as f64; rival.len()];
    let mut us = vec![1. / rows.len() as f64; rows.len()];
    for _ in 0..8 {
        let mut a = prior.to_vec();
        let mut b = rival.to_vec();
        for (i, row) in rows.iter().enumerate() {
            for (j, &gain) in row.iter().enumerate() {
                a[i] += them[j] * gain;
                b[j] -= us[i] * gain;
            }
        }
        blend(&mut us, &a);
        blend(&mut them, &b);
    }
    for p in &mut them {
        *p = 0.5 * *p + 0.5 / rival.len() as f64;
    }
    them
}

#[test]
fn forecast_preserves_uncertainty_and_increases_weight_on_an_enemy_counter() {
    let p = counterplay(&[vec![1., -1.], vec![-1., 1.]], &[0., 0.], &[0., 0.]);
    assert_eq!(p, [0.5, 0.5]);
    let p = counterplay(&[vec![2., -2.], vec![1., -1.]], &[0., 0.], &[0., 0.]);
    assert!(p[1] > 0.63 && p[0] >= 0.25);
    assert!((p.iter().sum::<f64>() - 1.).abs() < 1e-10);
}

pub(super) fn select(
    board: &Board,
    me: PlayerId,
    us: &[Craft],
    them: &[Craft],
    team: &[Team],
    replies: &[Team],
    pairs: &[Vec<Duel>],
) -> Choice {
    let st = board.state;
    let own = mission::score(st, me).total();
    let other = mission::score(st, me.opponent()).total();
    let closing = st.round >= mission::LAST_ROUND || own.max(other) >= mission::TARGET - 5;
    let mut shooters = vec![];
    for (enemy, side) in [(false, us), (true, them)] {
        for (i, c) in side.iter().enumerate() {
            shooters.push((c.initiative, enemy, i));
        }
    }
    shooters.sort_by_key(|s| std::cmp::Reverse(s.0));
    let fight = Matchup {
        us,
        them,
        pairs,
        shooters,
        targets: [us, them].map(|side| side.iter().map(|c| Target::new(board, c)).collect()),
        closing,
        finish: closing.then(|| finish::Standings::new(st, me)),
        caution: if closing && own > other {
            1.38
        } else if closing && own < other {
            0.68
        } else {
            0.91
        },
    };
    let replies = alternatives(board, me.opponent(), them, replies);
    let objectives: Vec<_> = replies
        .iter()
        .map(|r| objectives::Scoring::new(board, me, r.control.map(f64::from)))
        .collect();
    let mut matrix = Vec::with_capacity(team.len());
    let mut priors = Vec::with_capacity(team.len());
    for plan in team {
        let mut prior = 0.;
        for (i, (&u, a)) in plan.picks.iter().zip(us).enumerate() {
            let p = &a.paths[u];
            prior += p.score;
            if plan.picks[..i]
                .iter()
                .zip(us)
                .any(|(&v, b)| p.base.overlaps(&b.paths[v].base))
            {
                prior -= 12.;
            }
        }
        let mut results = Vec::with_capacity(replies.len());
        for (reply, scoring) in replies.iter().zip(&objectives) {
            let objective = if st.round >= 2 {
                scoring.margin(plan.control)
            } else {
                0.
            };
            results.push(
                fight.combat(plan, reply, scoring) + objective * if closing { 1.18 } else { 0.75 },
            );
        }
        matrix.push(results);
        priors.push(prior);
    }
    let rival: Vec<_> = replies
        .iter()
        .map(|r| {
            r.picks
                .iter()
                .zip(them)
                .map(|(&i, s)| s.paths[i].score)
                .sum()
        })
        .collect();
    let weights = counterplay(&matrix, &priors, &rival);
    let mut scores = Vec::with_capacity(team.len());
    for (index, mut results) in matrix.into_iter().enumerate() {
        let plan = &team[index];
        let prior = priors[index];
        let mean = results
            .iter()
            .zip(&weights)
            .map(|(r, p)| r * p)
            .sum::<f64>();
        results.sort_by(f64::total_cmp);
        let tail = results.len().div_ceil(4);
        let downside = results[..tail].iter().sum::<f64>() / tail as f64;
        // Keep the independent per-ship estimate as a hedge against responses
        // absent from the sample. Play for upside when behind at the finish.
        let risk = if closing && other > own { 0.05 } else { 0.23 };
        let score = 0.22 * plan.score + 0.78 * (prior + mean + risk * (downside - mean));
        scores.push((index, score));
    }
    let index = continuation::choose(board, us, them, team, &replies, scores);
    // Sample complete replies for later action choices. Independent ship
    // samples could put two enemy bases in the same lane.
    const SAMPLES: usize = 6;
    let lines = (0..SAMPLES)
        .map(|i| {
            let mut q = (i as f64 + 0.5) / SAMPLES as f64;
            let j = weights
                .iter()
                .position(|&w| {
                    q -= w;
                    q <= 0.
                })
                .unwrap_or(0);
            replies[j]
                .picks
                .iter()
                .zip(them)
                .map(|(&v, c)| (c.id, c.paths[v].dial))
                .collect()
        })
        .collect();
    Choice {
        index,
        replies: lines,
    }
}

#[test]
fn simultaneous_shots_share_a_single_remaining_damage_budget() {
    let mut mass = [0.; CAP];
    mass[0] = 1.;
    let mut ship = Target {
        hp: 1,
        half: 0,
        points: 10.,
        carrier: false,
        mass,
        len: 1,
        alive: 1.,
        before_group: 1.,
    };
    let shot = Shot {
        value: 0.5,
        hits: [0.5, 0., 0., 0., 0., 0.],
    };
    let initial = ship.benefit(shot, false);
    ship.apply(shot, 1.);
    assert_eq!(ship.alive, 0.5);
    assert_eq!(ship.before_group, 1.);
    assert_eq!(ship.benefit(shot, false), initial / 2.);
    ship.apply(shot, 1.);
    assert_eq!(ship.alive, 0.25);
    ship.apply(shot, 0.5);
    assert_eq!(ship.alive, 0.1875);
}
