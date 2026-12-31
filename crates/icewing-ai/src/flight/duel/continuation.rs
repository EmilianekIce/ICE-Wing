//! A second simultaneous dial for the shortlist. At the next Planning step
//! both players will know this round's final positions. They can adapt their
//! next dial to the first reply, never to the other side's second dial.
use super::*;

fn flight<'a>(
    board: &Board,
    fleet: &[Craft<'a>],
    plan: &Team,
    rivals: &[Craft],
    reply: &Team,
    limit: usize,
) -> Vec<Craft<'a>> {
    fleet
        .iter()
        .zip(&plan.picks)
        .map(|(s, &index)| {
            let start = &s.paths[index];
            let mut paths = Vec::new();
            for exit in &start.exits {
                let mut p = Path::new(exit.dial, exit.pose, s.ship.size);
                p.action = exit.action;
                p.blue = exit.blue;
                p.hazard = exit.hazard;
                p.score -= p.hazard.cost;
                // Do not plan to land on an ally or enemy that has yet to move.
                if fleet
                    .iter()
                    .zip(&plan.picks)
                    .chain(rivals.iter().zip(&reply.picks))
                    .any(|(c, &j)| c.initiative > s.initiative && c.paths[j].base.overlaps(&p.base))
                {
                    p.score -= 1.5;
                    p.action = false;
                }
                board.mission(s.id, s.ship, &mut p, board.state.round + 1);
                let carrier =
                    board.state.mission.towing(s.id).is_some() || board.state.mission.knows(s.id);
                let (sin, cos) = libm::sincos(p.pose.heading_deg().to_radians());
                let mut aim = f64::NEG_INFINITY;
                for (r, &j) in rivals.iter().zip(&reply.picks) {
                    let origin = r.paths[j].pose;
                    let (x, y) = libm::sincos(origin.heading_deg().to_radians());
                    let dx = origin.x_mm() + x * 95. - p.pose.x_mm();
                    let dy = origin.y_mm() + y * 95. - p.pose.y_mm();
                    let distance = libm::sqrt(dx * dx + dy * dy).max(1.);
                    let forward = (dx * sin + dy * cos) / distance;
                    aim = aim.max(if carrier {
                        -0.002 * (320. - distance).max(0.)
                    } else {
                        0.44 * forward - 0.0014 * (distance - 155.).abs()
                    });
                }
                p.score += aim - if p.action { 0. } else { 0.25 };
                if p.control.iter().any(|&v| v > 0) {
                    p.score += 0.25;
                }
                paths.push(p);
            }
            paths.sort_by(|a, b| b.score.total_cmp(&a.score));
            paths.truncate(limit);
            probabilities(&mut paths, |_, p| p.score, 1.);
            Craft {
                id: s.id,
                ship: s.ship,
                initiative: s.initiative,
                weapons: s.weapons.clone(),
                bar: s.bar.clone(),
                reach: s.reach,
                value: s.value,
                paths,
            }
        })
        .collect()
}

// The first search already accounts for ship losses, mission thresholds and
// dead ends. Here measure the likelihood of keeping guns on target without
// committing several ships to the same patch of space.
fn potential(fleet: &[Craft], grades: &[Vec<Grade>]) -> f64 {
    let mut selected: Vec<&Shape> = vec![];
    let mut total = 0.;
    for (s, rows) in fleet.iter().zip(grades) {
        let best = s
            .paths
            .iter()
            .zip(rows)
            .map(|(p, g)| {
                let collision = selected.iter().any(|b| b.overlaps(&p.base));
                (
                    g.value(0.55) + 0.35 * p.score - if collision { 1.5 } else { 0. },
                    &p.base,
                )
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((score, base)) = best {
            selected.push(base);
            total += score;
        }
    }
    total
}

pub(super) fn choose(
    board: &Board,
    us: &[Craft],
    them: &[Craft],
    team: &[Team],
    replies: &[Team],
    mut scores: Vec<(usize, f64)>,
) -> usize {
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    let best = scores[0].1;
    if board.state.round >= board.state.mission.scenario.last_round()
        || PlayerId::ALL
            .iter()
            .any(|&p| crate::campaign::closing(board.state, board.state.player(p).score, 4))
    {
        return scores[0].0;
    }
    // A hard ceiling on extra ship pairs keeps the cost bounded for swarms.
    let width = if us.len() * them.len() > 36 { 3 } else { 5 };
    let limit = (1..=5)
        .rev()
        .find(|k| k * k * us.len() * them.len() * width * 3 <= 6500)
        .unwrap_or(1);
    let mut decision = (scores[0].0, f64::NEG_INFINITY);
    for &(i, score) in scores
        .iter()
        .take(width)
        .take_while(|(_, v)| best - v < 1.6)
    {
        let mut net = 0.;
        for j in [0, replies.len() / 2, replies.len() - 1] {
            let mut a = flight(board, us, &team[i], them, &replies[j], limit);
            let mut b = flight(board, them, &replies[j], us, &team[i], limit);
            let forecast = board.forecast(&mut a, &mut b);
            net += potential(&a, &forecast.us) - potential(&b, &forecast.them);
        }
        let value = score + 0.22 * net / 3.;
        if value > decision.1 {
            decision = (i, value);
        }
    }
    decision.0
}
