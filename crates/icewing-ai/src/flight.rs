//! Simultaneous dials. Forecasts are built from the *printed* dials, board
//! geometry and public effects. No input from either player's commitments.
//! Utilities are in rough units of one expected damage, not victory points.

use super::Level;
use icewing_core::{
    GameState, PlayerId,
    geometry::{self, BaseSize, Blocker, Maneuver, ObjectId, Pose, Shape, device, ship_shape},
    rules::{
        self, Sector, Weapon, WeaponStats,
        mission::{self, Scenario},
    },
    squad::{Difficulty, OnHit},
    state::{ActionKind, Counter, Ship, Token},
};

mod duel;
mod hazard;
mod objectives;
mod style;
pub(crate) use style::Style;
#[cfg(test)]
pub(crate) mod tests;

/// Plausible table positions after movement, built at Planning time. Keep
/// the same guesses while comparing actions. Replace a prediction with the
/// real position as soon as the ship has moved.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Outlook {
    pub(crate) lines: Vec<Vec<(ObjectId, Maneuver)>>,
}

/// Evaluate an ability that changes a revealed maneuver or lets a pilot
/// ignore an obstacle. Retain the same costs as in the original dial search.
pub(crate) fn passage_cost(st: &GameState, id: ObjectId, end: &geometry::MoveResult) -> f64 {
    let mut board = Board {
        state: st,
        projection: None,
        obstacles: rules::obstacles(st),
        goals: vec![],
        level: Level::Master,
    };
    let h = board.hazard(id, end.pose, &end.touched);
    h.cost + 0.4 * f64::from(h.skip) + 0.42 * f64::from(h.stress) + 0.2 * f64::from(h.strained)
}

impl Outlook {
    /// Rebuild the remaining flights in public activation order. A barrel
    /// roll, moved blocker or an ion token can change a whole line.
    pub(crate) fn project(
        table: &mut GameState,
        acting: ObjectId,
        guesses: &[(ObjectId, Maneuver)],
    ) {
        let mut moves: Vec<_> = guesses
            .iter()
            .copied()
            .filter(|&(id, _)| id != acting && table.ship(id).is_some_and(|s| !s.activated))
            .collect();
        moves.sort_by_cached_key(|&(id, _)| {
            (
                rules::initiative(table, id),
                Some(table.ships[&id].owner) != table.first_player,
                id,
            )
        });
        for (id, guess) in moves {
            let ship = &table.ships[&id];
            let dial = table
                .dials
                .get(&id)
                .and_then(|d| d.revealed)
                .unwrap_or(guess);
            let maneuver = if rules::ionized(ship) {
                rules::ion_maneuver(dial)
            } else {
                let d = rules::maneuver_difficulty(table, id, dial);
                rules::maneuver_run(table, id, ship, dial, d, false).maneuver
            };
            if let Ok(end) = rules::resolve_ship_move(table, id, maneuver) {
                let s = table.ships.get_mut(&id).unwrap();
                s.pose = end.pose;
                s.activated = true;
            }
        }
    }
}

/// Re-check equal-initiative traffic after earlier moves and repositioning.
/// A friendly at the intended endpoint can clear it first. Fall back to the
/// planned order for cycles, blocked lanes or a partially remembered plan.
pub(crate) fn clear_lane(
    st: &GameState,
    plan: &[(ObjectId, Maneuver)],
    first: ObjectId,
    others: impl Iterator<Item = ObjectId>,
) -> ObjectId {
    let remaining: Vec<_> = others.collect();
    let mut next = first;
    for _ in 0..=remaining.len() {
        let Some(&(_, dial)) = plan.iter().find(|p| p.0 == next) else {
            break;
        };
        let s = &st.ships[&next];
        let m = if rules::ionized(s) {
            rules::ion_maneuver(dial)
        } else {
            let d = rules::maneuver_difficulty(st, next, dial);
            rules::maneuver_run(st, next, s, dial, d, false).maneuver
        };
        let Ok(run) = rules::resolve_ship_move(st, next, m) else {
            break;
        };
        if run.bumped.is_empty() && !rules::off_mat(run.pose, s.size) {
            return next;
        }
        let Some(&blocking) = run.bumped.iter().find(|id| remaining.contains(id)) else {
            break;
        };
        next = blocking;
    }
    first
}

struct Board<'a> {
    state: &'a GameState,
    projection: Option<GameState>,
    obstacles: Vec<Blocker>,
    goals: Vec<(usize, Shape)>,
    level: Level,
}

struct Craft<'a> {
    id: ObjectId,
    ship: &'a Ship,
    initiative: u8,
    weapons: Vec<(WeaponStats, Vec<Sector>, bool)>,
    bar: Vec<ActionKind>,
    reach: f64,
    value: f64,
    paths: Vec<Path>,
}

struct Path {
    dial: Maneuver,
    pose: Pose,
    base: Shape,
    action: bool,
    blue: bool,
    /// Presence at each satellite or current campaign zone.
    control: [u8; 5],
    score: f64,
    probability: f64,
    hazard: hazard::Hazard,
    exits: Vec<Exit>,
}

struct Exit {
    dial: Maneuver,
    pose: Pose,
    action: bool,
    blue: bool,
    hazard: hazard::Hazard,
}

impl Path {
    fn new(dial: Maneuver, pose: Pose, size: BaseSize) -> Self {
        Self {
            dial,
            pose,
            base: ship_shape(pose, size),
            action: true,
            blue: false,
            control: [0; 5],
            score: 0.,
            probability: 1.,
            hazard: hazard::Hazard::default(),
            exits: Vec::new(),
        }
    }
}

impl Style {
    pub(crate) fn plan(
        &self,
        state: &GameState,
        me: PlayerId,
        level: Level,
        outlook: &mut Outlook,
    ) -> Vec<(ObjectId, Maneuver)> {
        outlook.lines.clear();
        let mut board = Board {
            state,
            projection: None,
            obstacles: rules::obstacles(state),
            goals: (0..state.mission.satellites().len())
                .filter_map(|i| {
                    Some((
                        i,
                        geometry::objective_shape(state.mission.objective_pose(i)?),
                    ))
                })
                .collect(),
            level,
        };
        let (mut ours, mut enemies): (Vec<_>, Vec<_>) = state
            .ships
            .iter()
            .map(|(&id, ship)| board.craft(id, ship))
            .partition(|c| c.ship.owner == me);
        ours.retain(|c| !c.paths.is_empty());
        ours.sort_by_key(|c| (c.initiative, c.id));
        if ours.is_empty() {
            return vec![];
        }
        // Bound the cross product on a crowded board. Keep every own dial entry.
        let pairs = ours.iter().map(|c| c.paths.len()).sum::<usize>() * enemies.len();
        let replies = match level {
            Level::Cadet => 1,
            Level::Pilot => 3,
            Level::Ace => 7,
            Level::Expert => 18,
            Level::Master => 26,
        };
        if level == Level::Master {
            enemies.sort_by_key(|c| (c.initiative, c.id));
        }
        let budget = if level == Level::Master { 26000 } else { 16000 };
        for enemy in &mut enemies {
            if level == Level::Cadet || enemy.paths.is_empty() {
                enemy.paths = vec![Path::new(
                    Maneuver::straight(0),
                    enemy.ship.pose,
                    enemy.ship.size,
                )];
            } else {
                if level >= Level::Expert && !rules::ionized(enemy.ship) {
                    self.adjust(state.round, enemy);
                }
                enemy
                    .paths
                    .truncate(replies.min((budget / pairs.max(1)).max(2)));
                probabilities(&mut enemy.paths, |_, p| p.score, 1.);
            }
        }
        board.coordinate(me, &mut ours, &mut enemies, outlook)
    }
}

/// A soft response, not a perfect adversary. The opponent can choose a
/// surprising line, including an apparently unattractive one.
fn probabilities(paths: &mut [Path], utility: impl Fn(usize, &Path) -> f64, share: f64) {
    let mut scores: Vec<_> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| utility(i, p))
        .collect();
    let max = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut total = 0.;
    for score in &mut scores {
        *score = libm::exp((*score - max) / 0.56);
        total += *score;
    }
    for (p, score) in paths.iter_mut().zip(scores) {
        p.probability = share * score / total + (1. - share) * p.probability;
    }
}

/// Next-dial exposure shared with reposition actions. A rock is dangerous
/// but it is still an exit. Don't count a red turn while stressed.
pub(crate) fn exit_penalty(ship: &Ship, pose: Pose, stressed: bool) -> f64 {
    let Some(card) = ship.card.as_ref().filter(|c| !c.dial.is_empty()) else {
        return 0.;
    };
    let exits = card
        .dial
        .iter()
        .filter(|d| !(stressed && rules::dial_difficulty(ship, d.maneuver) == Difficulty::Red))
        .filter(|d| {
            geometry::final_pose(pose, d.maneuver, ship.size)
                .is_ok_and(|end| !rules::off_mat(end, ship.size))
        })
        .take(5)
        .count();
    if exits == 0 {
        20.
    } else {
        0.13 * (5 - exits) as f64
    }
}

impl<'a> Board<'a> {
    fn craft(&mut self, id: ObjectId, ship: &'a Ship) -> Craft<'a> {
        let st = self.state;
        let defense = crate::campaign::Defense::for_table(st);
        let initiative = rules::initiative(st, id);
        let mut blockers = self.obstacles.clone();
        // Ships which have yet to activate when we move. Before ROAD the
        // order of opposing ships of equal initiative is still uncertain.
        for (&other, s) in &st.ships {
            let later = rules::initiative(st, other);
            if later > initiative || (later == initiative && ship.owner == s.owner && other > id) {
                blockers.push(Blocker::ship(other, s.pose, s.size));
            }
        }
        let mut paths = Vec::new();
        if let Some(card) = &ship.card {
            for entry in &card.dial {
                if let Some(mut path) = self.path(id, ship, entry.maneuver, &blockers) {
                    if let Some(goal) = defense {
                        path.score += goal.route(id, ship.owner, path.pose);
                    }
                    paths.push(path);
                }
            }
        }
        paths.sort_by(|a, b| b.score.total_cmp(&a.score));
        if rules::ionized(ship) {
            // Different printed speeds collapse to the same three ion moves.
            paths.dedup_by_key(|p| rules::ion_maneuver(p.dial));
        }
        probabilities(&mut paths, |_, p| p.score, 1.);
        let weapons: Vec<_> = rules::weapons(ship)
            .into_iter()
            .filter(|(w, s)| match *w {
                Weapon::Primary { .. } => true,
                Weapon::Card { card } => {
                    ship.counter(Counter::UpgradeCharges(card)) >= u16::from(s.charge_cost)
                }
            })
            .map(|(w, s)| {
                (
                    s,
                    s.arc.sectors(ship.turret),
                    matches!(w, Weapon::Card { .. }),
                )
            })
            .collect();
        let bar = rules::action_bar(st, id)
            .into_iter()
            .filter(|e| !e.linked)
            .filter_map(|e| e.kind.action_kind())
            .collect();
        let reach = weapons
            .iter()
            .map(|(stats, _, _)| stats.max_range)
            .max()
            .unwrap_or_default();
        let hp = f64::from(ship.counter(Counter::Hull)) + f64::from(ship.counter(Counter::Shields));
        let mut value = 0.82
            + 0.018
                * ship
                    .card
                    .as_ref()
                    .map_or(0., |c| f64::from(c.points))
                    .min(25.);
        value += 0.7 / hp.max(1.);
        if st.mission.knows(id) || st.mission.towing(id).is_some() {
            value += 0.45;
        }
        if let Some(goal) = defense {
            value *= goal.threat(id, ship);
        }
        Craft {
            id,
            ship,
            initiative,
            weapons,
            bar,
            reach: f64::from(reach) * 100.,
            paths,
            value,
        }
    }

    fn path(
        &mut self,
        id: ObjectId,
        ship: &Ship,
        dial: Maneuver,
        blockers: &[Blocker],
    ) -> Option<Path> {
        let st = self.state;
        // maneuver_run normally applies the ion rule only during Activation.
        let (m, difficulty) = if rules::ionized(ship) {
            (rules::ion_maneuver(dial), Difficulty::Blue)
        } else {
            let color = rules::maneuver_difficulty(st, id, dial);
            let run = rules::maneuver_run(st, id, ship, dial, color, false);
            (run.maneuver, run.difficulty)
        };
        let result = geometry::resolve_move(ship.pose, m, ship.size, blockers).ok()?;
        let mut p = Path::new(dial, result.pose, ship.size);
        let full = geometry::final_pose(ship.pose, m, ship.size).ok()?;
        // Don't rely on a collision to stay on the mat.
        if rules::off_mat(full, ship.size) || rules::off_mat(p.pose, ship.size) {
            p.score -= 1000.;
        }
        if !result.bumped.is_empty() {
            let friendly = result
                .bumped
                .iter()
                .any(|b| st.ships[b].owner == ship.owner);
            p.score -= if friendly { 7. } else { 1.65 };
        }
        if self.level == Level::Master {
            p.hazard = self.hazard(id, p.pose, &result.touched);
            p.score -= p.hazard.cost;
        } else {
            for &t in &result.touched {
                let landed = self
                    .obstacles
                    .iter()
                    .any(|b| b.id == t && b.shape.overlaps(&p.base));
                p.score -= if landed { 5. } else { 2.8 };
            }
        }
        for d in &st.devices.tokens {
            if d.fuses > 0 || (self.level == Level::Master && d.kind.obstacle().is_some()) {
                continue;
            }
            if device::hit_in_move(d.kind, d.pose, ship.pose, ship.size, m.into(), &result) {
                p.score -= 4.;
            } else if d.kind.is_bomb()
                && device::ship_distance_um(d.kind, d.pose, p.pose, ship.size)
                    <= rules::RANGE_BAND_UM
            {
                p.score -= 2.;
            }
        }
        p.blue = difficulty == Difficulty::Blue;
        let stress = ship
            .token_count(Token::Stress)
            .saturating_sub(u16::from(p.blue))
            .saturating_add(p.hazard.stress);
        let red = difficulty == Difficulty::Red;
        let skip = if self.level == Level::Master {
            p.hazard.skip
        } else {
            !result.touched.is_empty()
        };
        p.action = !red && stress == 0 && result.bumped.is_empty() && !skip;
        if p.hazard.survival(ship) == 0. {
            p.action = false;
            return Some(p);
        }
        if red || stress > 0 {
            p.score -= 0.42;
        }
        if difficulty == Difficulty::Purple {
            p.score -= 0.16;
        }
        if p.blue {
            for t in [Token::Deplete, Token::Strain, Token::Stress] {
                if ship.token_count(t) > 0 {
                    p.score += 0.24;
                }
            }
        }
        // A prior for first contact, still useful long before range 3.
        let carrier = self.level >= Level::Expert
            && (st.mission.towing(id).is_some() || st.mission.knows(id));
        if !carrier {
            p.score += self.approach(
                ship,
                p.pose,
                if self.level >= Level::Ace { 85. } else { 0. },
            );
        }
        self.mission(id, ship, &mut p, st.round);
        if self.level >= Level::Ace && st.round < st.mission.scenario.last_round() {
            p.score += self.next_turn(id, ship, &mut p, stress + u16::from(red), carrier);
        }
        Some(p)
    }

    fn approach(&self, ship: &Ship, pose: Pose, lead: f64) -> f64 {
        let theta = pose.heading_deg().to_radians();
        let (sin, cos) = libm::sincos(theta);
        self.state
            .ships
            .values()
            .filter(|s| s.owner != ship.owner)
            .map(|s| {
                let (x, y) = libm::sincos(s.pose.heading_deg().to_radians());
                let dx = s.pose.x_mm() + x * lead - pose.x_mm();
                let dy = s.pose.y_mm() + y * lead - pose.y_mm();
                let r = libm::sqrt(dx * dx + dy * dy).max(1.);
                (dx * sin + dy * cos) / r * 0.25 - (r - 175.).abs() * 0.0016
            })
            .reduce(f64::max)
            .unwrap_or_default()
    }

    /// Estimate how many safe exits remain on the following dial. Flying
    /// straight at the edge for a single good shot is rarely worth a ship.
    fn next_turn(
        &mut self,
        id: ObjectId,
        ship: &Ship,
        path: &mut Path,
        stress: u16,
        carrier: bool,
    ) -> f64 {
        let pose = path.pose;
        let stressed = stress > 0;
        let Some(card) = &ship.card else {
            return 0.;
        };
        let mut exits = 0;
        let mut follow_up = f64::NEG_INFINITY;
        for d in &card.dial {
            let difficulty = if self.level >= Level::Expert {
                rules::dial_difficulty(ship, d.maneuver)
            } else {
                d.difficulty
            };
            if difficulty == Difficulty::Red && stressed {
                continue;
            }
            let Ok(end) = geometry::final_pose(pose, d.maneuver, ship.size) else {
                continue;
            };
            if rules::off_mat(end, ship.size) {
                continue;
            }
            let mut hazard = hazard::Hazard::default();
            if self.level >= Level::Expert
                && !self.obstacles.is_empty()
                && let Ok(next) =
                    geometry::resolve_move(pose, d.maneuver, ship.size, &self.obstacles)
            {
                if self.level == Level::Master {
                    hazard = self.hazard(id, end, &next.touched);
                    if hazard.survival(ship) == 0. {
                        continue;
                    }
                } else if !next.touched.is_empty() {
                    continue;
                }
            }
            if hazard.cost < 0.5 {
                exits += 1;
            }
            if self.level == Level::Master {
                let blue = difficulty == Difficulty::Blue;
                path.exits.push(Exit {
                    dial: d.maneuver,
                    pose: end,
                    action: difficulty != Difficulty::Red
                        && stress <= u16::from(blue)
                        && !hazard.skip
                        && hazard.stress == 0,
                    blue,
                    hazard,
                });
            }
            if self.level >= Level::Expert {
                let stress = if difficulty == Difficulty::Red {
                    0.15
                } else {
                    0.
                };
                follow_up = follow_up.max(self.approach(ship, end, 160.) - stress - hazard.cost);
            } else if exits == 5 {
                return 0.;
            }
        }
        if exits == 0 && self.level >= Level::Expert {
            let risk = exit_penalty(ship, pose, stressed);
            if risk >= 20. { -risk } else { -1.5 - risk }
        } else if exits == 0 {
            -4.
        } else {
            let aim = if self.level >= Level::Expert && !carrier {
                0.52 * follow_up
            } else {
                0.
            };
            aim - 0.13 * f64::from((5 - exits).max(0))
        }
    }

    fn mission(&self, id: ObjectId, ship: &Ship, p: &mut Path, round: u16) {
        let m = &self.state.mission;
        if let Scenario::Trilogy(battle) = m.scenario {
            // Compare ship counts first. A zone's weight only matters once
            // one side has the majority, irrespective of ship size or actions.
            let mut approach = 0_f64;
            for (presence, zone) in p.control.iter_mut().zip(battle.zones(round)) {
                *presence = u8::from(zone.contains(p.pose));
                let dx = f64::from(zone.x) - f64::from(p.pose.x);
                let dy = f64::from(zone.y) - f64::from(p.pose.y);
                let gap = (libm::hypot(dx, dy) - f64::from(zone.radius)).max(0.);
                let value = 0.8 + 0.2 * f64::from(zone.weight);
                approach = approach.max(value * (1. - gap / 400_000.));
            }
            p.score += approach * if round == 1 { 0.9 } else { 0.45 };
            return;
        }
        if m.scenario == Scenario::Yavin {
            // Guard the approach to the port. Keep the rest of the planner
            // responsible for blocking, firing arcs and collisions.
            if ship.owner == PlayerId::Guest {
                let dy = p.pose.y_mm() - mission::yavin::MIN_Y as f64 / 1000.;
                let distance = libm::hypot(p.pose.x_mm(), dy);
                p.score += 0.8 * (1. - distance / 350.).max(0.);
            }
            return;
        }
        if m.towing(id).is_some() || m.knows(id) {
            return;
        }
        let mut nearest = f64::INFINITY;
        for (i, (index, shape)) in self.goals.iter().enumerate() {
            let passive = matches!(
                m.scenario,
                Scenario::ChanceEngagement | Scenario::Blitzwing | Scenario::Assault
            );
            if m.control(*index) == Some(ship.owner)
                || (self.level >= Level::Expert
                    && m.scenario == Scenario::AncientKnowledge
                    && !m.charged(*index))
            {
                continue;
            }
            let radius = if matches!(m.scenario, Scenario::ChanceEngagement | Scenario::Blitzwing) {
                200.
            } else {
                100.
            };
            let distance = shape.ship_distance_um(p.pose, ship.size) as f64 / 1000.;
            nearest = nearest.min((distance - radius).max(0.));
            if distance <= radius && (passive || (p.action && !rules::ionized(ship))) {
                p.control[i] = if m.scenario == Scenario::Assault && ship.size != BaseSize::Small {
                    2
                } else {
                    1
                };
            }
        }
        if nearest.is_finite() {
            p.score +=
                (1. - nearest / 400.).max(0.) * if self.state.round == 1 { 0.62 } else { 0.35 };
        }
    }
}
