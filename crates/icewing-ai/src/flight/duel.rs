//! Pairwise shots are evaluated once, independently of beam width.
use super::*;

mod continuation;
mod master;

const DICE: usize = rules::MAX_ATTACK_DICE as usize;

#[derive(Default, Copy, Clone)]
struct Shot {
    value: f64,
    // Probability of 1..=DICE actual damage (excludes control effects).
    hits: [f32; DICE],
}

struct Forecast {
    us: Vec<Vec<Grade>>,
    them: Vec<Vec<Grade>>,
    pairs: Vec<Vec<Duel>>,
}

#[derive(Default, Copy, Clone)]
struct Duel {
    fire: Shot,
    threat: Shot,
    overlap: bool,
}

#[derive(Clone)]
struct Grade {
    fire: Vec<f64>,
    threat: Vec<f64>,
    bump: f64,
}

impl Grade {
    fn new(ships: &[Craft], opponents: usize) -> Vec<Vec<Self>> {
        ships
            .iter()
            .map(|s| {
                vec![
                    Self {
                        fire: vec![0.; opponents],
                        threat: vec![0.; opponents],
                        bump: 0.,
                    };
                    s.paths.len()
                ]
            })
            .collect()
    }

    fn add(&mut self, enemy: usize, duel: Duel, chance: f64, initiative: std::cmp::Ordering) {
        self.fire[enemy] += duel.fire.value * chance;
        self.threat[enemy] += duel.threat.value * chance;
        if duel.overlap {
            // Initiative ties can go either way. An early blocker can deny
            // the enemy an action, a later mover risks losing its own.
            self.bump += chance
                * match initiative {
                    std::cmp::Ordering::Less => 0.25,
                    std::cmp::Ordering::Equal => -0.55,
                    std::cmp::Ordering::Greater => -1.35,
                };
        }
    }

    fn value(&self, caution: f64) -> f64 {
        // Only one primary attack; alternate targets still have value.
        let best = self.fire.iter().copied().fold(0., f64::max);
        let worst = self.threat.iter().copied().fold(0., f64::max);
        self.bump + best + self.fire.iter().sum::<f64>() * 0.09
            - caution * (0.60 * worst + 0.40 * self.threat.iter().sum::<f64>())
    }
}

#[derive(Default, Clone)]
struct Team {
    picks: Vec<usize>,
    contributions: Vec<[u8; 5]>,
    score: f64,
    control: [u8; 5],
    fire: Vec<f64>,
}

impl Team {
    fn cover(&mut self, board: &Board, me: PlayerId, path: &Path, pressure: &[f64; 5]) -> f64 {
        let before = self.control;
        let value = board.coverage(me, path, &mut self.control, pressure);
        if board.level == Level::Master {
            self.contributions
                .push(std::array::from_fn(|i| self.control[i] - before[i]));
        }
        value
    }
}

/// Conditional expectation for forecast per-die success rates. Positive
/// buckets count the hits still uncancelled after each defense die.
fn distribution(red: i16, green: i16, attack: f64, defense: f64) -> [f64; DICE + 2] {
    const MAX: usize = rules::MAX_ATTACK_DICE as usize;
    let dice = |n: i16| n.clamp(0, MAX as i16) as usize;
    let red = dice(red);
    let mut mass = [0.; MAX + 2];
    mass[0] = 1.;
    for die in 1..=red {
        for hits in (1..=die).rev() {
            mass[hits] = mass[hits - 1] * attack + mass[hits] * (1. - attack);
        }
        mass[0] *= 1. - attack;
    }
    for _ in 0..dice(green) {
        for hits in 1..=red {
            mass[hits] = mass[hits + 1] * defense + mass[hits] * (1. - defense);
        }
    }
    mass
}

fn expectation(mass: &[f64]) -> f64 {
    mass.iter()
        .enumerate()
        .skip(1)
        .map(|(hits, p)| hits as f64 * p)
        .sum()
}

#[test]
fn forecast_counts_only_uncancelled_hits() {
    let damage = |r, g, a, d| expectation(&distribution(r, g, a, d));
    assert_eq!(damage(1, 1, 0.5, 0.375), 0.3125);
    assert_eq!(damage(3, 0, 0.75, 0.375), 2.25);
    assert_eq!(damage(2, 3, 1., 1.), 0.);
    assert_eq!(damage(-1, 1, 0.5, 0.375), 0.);
}

impl<'a> Board<'a> {
    /// Expected combat value, not a declaration. Use the same exact clipping,
    /// range and obstruction geometry as the game. Estimate token spending.
    fn shot(&self, a: &Craft, p: &Path, b: &Craft, q: &Path) -> Shot {
        if rules::disarmed(a.ship) {
            return Shot::default();
        }
        let broken = p.hazard.locks_broken || q.hazard.locks_broken;
        let locked = !broken && a.ship.token_count(Token::Lock { target: b.id }) > 0;
        let can = |k| p.action && a.bar.contains(&k);
        let focus = can(ActionKind::Focus)
            || can(ActionKind::Calculate)
            || a.ship.counter(Counter::Force) > 0
            || a.ship.token_count(Token::Focus) > 0;
        let mut best = Shot::default();
        for (stats, sectors, special) in &a.weapons {
            if p.hazard.blocks[usize::from(*special)] {
                continue;
            }
            let req = stats.requires;
            if !(((!req.lock || !broken) && rules::requirement_met(a.ship, b.id, req))
                || (req.lock && can(ActionKind::Lock))
                || (req.focus && can(ActionKind::Focus))
                || (req.calculate && can(ActionKind::Calculate)))
            {
                continue;
            }
            let shot = rules::measure(
                (p.pose, a.ship.size),
                (q.pose, b.ship.size),
                sectors,
                &self.obstacles,
            );
            let Some(r) = shot
                .range
                .filter(|r| (stats.min_range..=stats.max_range).contains(r))
            else {
                continue;
            };
            let mut red = i16::from(stats.value);
            let mut green = b.ship.card.as_ref().map_or(0, |c| i16::from(c.agility));
            if r == 1 && stats.range_bonus {
                red += 1;
            }
            if r == 3 && stats.range_bonus {
                green += 1;
            }
            if !shot.obstructed_by.is_empty() {
                green += 1;
            }
            if a.ship.token_count(Token::Deplete) > u16::from(p.blue) {
                red -= 1;
            }
            if q.hazard.strained || b.ship.token_count(Token::Strain) > u16::from(q.blue) {
                green -= 1;
            }
            if rules::cloaked(b.ship) {
                green += 2;
            }
            let attack = if r == 0 {
                0.50
            } else if focus && locked {
                0.90
            } else if focus || locked || can(ActionKind::Lock) {
                0.72
            } else {
                0.5
            };
            let defense = if q.action || b.ship.counter(Counter::Force) > 0 {
                0.54
            } else {
                0.375
            };
            let mass = distribution(red, green, attack, defense);
            let uncancelled = expectation(&mass);
            let utility = match stats.on_hit {
                OnHit::Damage => uncancelled,
                OnHit::Ion => uncancelled.min(1.45),
                _ => 0.4 * uncancelled,
            };
            if utility > best.value {
                best.value = utility;
                if self.level == Level::Master {
                    best.hits = match stats.on_hit {
                        OnHit::Damage => std::array::from_fn(|i| mass[i + 1] as f32),
                        OnHit::Ion => {
                            let mut one = [0.; DICE];
                            one[0] = mass[1..].iter().sum::<f64>() as f32;
                            one
                        }
                        _ => [0.; DICE],
                    };
                }
            }
        }
        best.value *= b.value;
        best
    }

    fn duel(&self, a: &Craft, p: &Path, b: &Craft, q: &Path) -> Duel {
        if p.base.overlaps(&q.base) {
            return Duel {
                overlap: true,
                ..Duel::default()
            };
        }
        let dx = p.pose.x_mm() - q.pose.x_mm();
        let dy = p.pose.y_mm() - q.pose.y_mm();
        let reach = a.reach.max(b.reach) + (a.ship.size.mm() + b.ship.size.mm()) * 0.71;
        if dx * dx + dy * dy > reach * reach {
            return Duel::default();
        }
        Duel {
            fire: self.shot(a, p, b, q),
            threat: if self.level == Level::Cadet {
                Shot::default()
            } else {
                self.shot(b, q, a, p)
            },
            overlap: false,
        }
    }

    /// Alternate soft best responses over a fixed payoff table. Each side
    /// forecasts the other from the same public positions. Mixing each new
    /// estimate with the previous one dampens oscillation (e.g. left/right).
    fn forecast(&self, ours: &mut [Craft<'a>], enemies: &mut [Craft<'a>]) -> Forecast {
        let mut pairs = Vec::new();
        for (i, a) in ours.iter().enumerate() {
            for (j, b) in enemies.iter().enumerate() {
                let payoffs: Vec<_> = a
                    .paths
                    .iter()
                    .flat_map(|p| b.paths.iter().map(move |q| self.duel(a, p, b, q)))
                    .collect();
                pairs.push((i, j, payoffs));
            }
        }
        let mut responses = match self.level {
            Level::Master => 6,
            Level::Expert => 4,
            Level::Ace => 1,
            _ => 0,
        };
        loop {
            let mut us = Grade::new(ours, enemies.len());
            let mut them = Grade::new(enemies, ours.len());
            for &(i, j, ref table) in &pairs {
                let (a, b) = (&ours[i], &enemies[j]);
                let init = a.initiative.cmp(&b.initiative);
                for (u, p) in a.paths.iter().enumerate() {
                    for (v, q) in b.paths.iter().enumerate() {
                        let d = table[u * b.paths.len() + v];
                        us[i][u].add(j, d, q.probability, init);
                        if responses > 0 || self.level == Level::Master {
                            let reverse = Duel {
                                fire: d.threat,
                                threat: d.fire,
                                ..d
                            };
                            them[j][v].add(i, reverse, p.probability, init.reverse());
                        }
                    }
                }
            }
            if responses == 0 {
                return Forecast {
                    us,
                    them,
                    pairs: pairs.into_iter().map(|(_, _, table)| table).collect(),
                };
            }
            for (s, grades) in ours.iter_mut().zip(us).chain(enemies.iter_mut().zip(them)) {
                probabilities(
                    &mut s.paths,
                    |i, p| {
                        let objective = self.state.round >= 2 && p.control.iter().any(|&v| v > 0);
                        p.score + grades[i].value(0.65) + if objective { 0.72 } else { 0. }
                    },
                    0.54,
                );
            }
            responses -= 1;
        }
    }

    pub(super) fn coordinate(
        &self,
        me: PlayerId,
        ours: &mut [Craft<'a>],
        enemies: &mut [Craft<'a>],
        outlook: &mut Outlook,
    ) -> Vec<(ObjectId, Maneuver)> {
        let forecasts = self.forecast(ours, enemies);
        let team = self.beam(me, ours, enemies, &forecasts.us);
        let mut pick = 0;
        if self.level == Level::Master && !enemies.is_empty() {
            let replies = self.beam(me.opponent(), enemies, ours, &forecasts.them);
            let choice = master::select(self, me, ours, enemies, &team, &replies, &forecasts.pairs);
            pick = choice.index;
            outlook.lines = choice.replies;
        }
        let plan: Vec<_> = team[pick]
            .picks
            .iter()
            .zip(ours)
            .map(|(&i, s)| (s.id, s.paths[i].dial))
            .collect();
        for line in &mut outlook.lines {
            line.extend_from_slice(&plan);
        }
        plan
    }

    fn beam(
        &self,
        me: PlayerId,
        ours: &[Craft],
        enemies: &[Craft],
        forecasts: &[Vec<Grade>],
    ) -> Vec<Team> {
        let (width, mut caution): (usize, f64) = match self.level {
            Level::Cadet => (1, 0.),
            Level::Pilot => (2, 0.28),
            Level::Ace => (10, 0.63),
            Level::Expert => (36, 0.78),
            Level::Master => (72, 0.82),
        };
        let st = self.state;
        let own = mission::score(st, me).total();
        let other = mission::score(st, me.opponent()).total();
        let closing = crate::campaign::closing(st, own.max(other), 4);
        if closing && self.level >= Level::Expert {
            caution *= if own > other { 1.6 } else { 0.65 };
        }
        let mut pressure = [0.; 5];
        for e in enemies.iter() {
            for q in &e.paths {
                for (n, w) in pressure.iter_mut().zip(q.control) {
                    *n += q.probability * f64::from(w);
                }
            }
        }
        let mission_weight = match self.level {
            Level::Cadet => 0.25,
            Level::Pilot => 0.7,
            Level::Ace | Level::Expert | Level::Master if closing => 1.65,
            _ => 1.,
        };
        let objectives = (self.level >= Level::Expert && st.round >= 2)
            .then(|| objectives::Scoring::new(self, me, pressure));
        let mut team = vec![Team {
            fire: vec![0.; enemies.len()],
            ..Team::default()
        }];
        for (ship, grades) in ours.iter().zip(forecasts) {
            let mut next = Vec::with_capacity(team.len() * ship.paths.len());
            let risk = if objectives.as_ref().is_some_and(|m| m.protect(st, ship.id)) {
                caution.max(1.18)
            } else {
                caution
            };
            for (index, (p, grade)) in ship.paths.iter().zip(grades).enumerate() {
                let score = p.score + grade.value(risk);
                for plan in &team {
                    let mut trial = plan.clone();
                    trial.score += score;
                    if plan
                        .picks
                        .iter()
                        .zip(ours.iter())
                        .any(|(&choice, other)| p.base.overlaps(&other.paths[choice].base))
                    {
                        trial.score -= 12.;
                    }
                    trial.picks.push(index);
                    // Encourage converging fire, with diminishing returns
                    // once the target's remaining HP are already covered.
                    if self.level >= Level::Ace {
                        let mut synergy: f64 = 0.;
                        for ((f, d), enemy) in
                            trial.fire.iter_mut().zip(&grade.fire).zip(enemies.iter())
                        {
                            let hp = f64::from(enemy.ship.counter(Counter::Hull))
                                + f64::from(enemy.ship.counter(Counter::Shields));
                            if *f < (hp + 0.5) * enemy.value {
                                synergy = synergy.max(f.min(*d));
                            }
                            *f += d;
                        }
                        trial.score += 0.37 * synergy;
                    }
                    let coverage = trial.cover(self, me, p, &pressure);
                    let reward = if let Some(m) = &objectives {
                        // Keep a small reserve for redundancy if a ship is lost.
                        0.16 * coverage + 0.58 * (m.margin(trial.control) - m.margin(plan.control))
                    } else {
                        coverage
                    };
                    trial.score += reward * mission_weight;
                    next.push(trial);
                }
            }
            next.sort_by(|a, b| b.score.total_cmp(&a.score));
            next.truncate(width);
            team = next;
        }
        team
    }

    fn coverage(
        &self,
        me: PlayerId,
        path: &Path,
        control: &mut [u8; 5],
        pressure: &[f64; 5],
    ) -> f64 {
        if self.state.round < 2 {
            return 0.;
        }
        let m = &self.state.mission;
        if matches!(m.scenario, Scenario::Assault | Scenario::Trilogy(_)) {
            // Presence counts at every satellite. A second ship is most
            // valuable when it can tip an otherwise contested objective.
            let mut bonus = 0.;
            for (i, &weight) in path.control.iter().enumerate().filter(|&(_, &w)| w > 0) {
                let margin = pressure[i] - f64::from(control[i]);
                control[i] += weight;
                let gain = if margin < -0.65 {
                    0.06
                } else if margin < f64::from(weight) + 0.1 {
                    1.35
                } else {
                    0.45
                };
                bonus += gain * f64::from(objectives::weight(m.scenario, self.state.round, i));
            }
            return bonus;
        }
        // Chance has only one satellite. In the other scenarios a ship
        // can spend only one action to capture a nearby objective.
        let mut best = None;
        for (i, (o, _)) in self.goals.iter().enumerate() {
            if path.control[i] == 0 {
                continue;
            }
            let bonus = if control[i] > 0 {
                0.05
            } else if matches!(m.scenario, Scenario::ChanceEngagement | Scenario::Blitzwing)
                || m.control(*o) == Some(me.opponent())
            {
                2.35
            } else {
                1.62
            };
            if best.is_none_or(|(_, value)| bonus > value) {
                best = Some((i, bonus));
            }
        }
        best.map_or(0., |(i, bonus)| {
            control[i] += 1;
            bonus
        })
    }
}
