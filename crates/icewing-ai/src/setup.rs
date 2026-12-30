//! Placement uses the public board and the same geometry checks as the table.
use crate::{Decision, Level};
use icewing_core::geometry::{ObjectId, Pose};
use icewing_core::rules::{self, Point, deployment, devices, mission, obstacle};
use icewing_core::{Action, GameState, PlayerId};

pub(crate) fn setup(
    st: &GameState,
    me: PlayerId,
    level: Level,
    rocks: &[String],
) -> Option<Decision> {
    if !st.obstacles.tokens.iter().any(|o| o.owner == me) {
        return Some(Decision::Play(Action::SelectObstacles {
            xws: rocks.to_vec(),
        }));
    }
    if st.mission.scenario == mission::Scenario::Manual {
        return None; // The human host chooses the mission, including a random draw.
    }
    st.first_player?;
    let sign = if me == PlayerId::Host { -1 } else { 1 };
    if mission::placing(st) == Some(me) {
        // The first two Assault/Salvage objectives belong on our own side.
        // Prefer a broad approach from the deployment zone and leave a lane
        // from the second marker to the centre.
        let own = matches!(
            st.mission.scenario,
            mission::Scenario::Assault | mission::Scenario::Salvage
        ) && st.mission.satellites().len() <= 2;
        let side = if own { sign } else { -sign };
        for r in [280_000, 245_000, 315_000] {
            for angle in [32, -32, 0, 60, -60].into_iter().chain(-90..=90) {
                let a = f64::from(angle).to_radians();
                let center = Point {
                    x: (libm::sin(a) * f64::from(r)) as i32 * sign,
                    y: (libm::cos(a) * f64::from(r)) as i32 * side,
                };
                let action = Action::PlaceSatellite {
                    center,
                    heading: 45_000,
                };
                if rules::validate(st, me, &action).is_ok() {
                    return Some(Decision::Play(action));
                }
            }
        }
    }
    if obstacle::placing(st) == Some(me) {
        return place_obstacle(st, me, sign).map(Decision::Play);
    }
    if !st.obstacles.ready() {
        return None;
    }
    for (&ship, s) in &st.ships {
        if s.owner != me || !devices::buoy_carrier(s) {
            continue;
        }
        let placed = st
            .devices
            .tokens
            .iter()
            .filter(|d| d.ship == ship && d.kind.is_buoy())
            .count();
        if placed < 2 {
            let action = Action::PlaceBuoy {
                ship,
                center: Point {
                    x: if placed == 0 { -125_000 } else { 125_000 },
                    y: -70_000 * sign,
                },
                heading: 0,
            };
            return rules::check(st, me, &action)
                .is_ok()
                .then_some(Decision::Play(action));
        }
    }
    st.ships
        .iter()
        .find(|&(&id, s)| s.owner == me && deployment::current(st, id))
        .and_then(|(&id, _)| deploy(st, me, id, sign, level))
        .map(Decision::Play)
}

fn place_obstacle(st: &GameState, me: PlayerId, sign: i32) -> Option<Action> {
    let remaining = || st.obstacles.tokens.iter().filter(|o| o.pose.is_none());
    // Break up the opposing approach before placing on our side. Spacing
    // starts near the perimeter so there is room left for all six pieces.
    for (x, y) in [
        (-200, -200),
        (200, -200),
        (0, -180),
        (-205, 190),
        (205, 190),
        (200, 0),
        (-200, 0),
        (0, 185),
    ] {
        for rock in remaining() {
            let pose = Pose::new(x * sign * 1000, y * sign * 1000, 0);
            if obstacle::check(st, me, rock.id, pose, false).is_ok() {
                return Some(Action::PlaceObstacle { id: rock.id, pose });
            }
        }
    }
    // The human can use any point and angle. Search the gaps, trying
    // different rotations of the actual remaining shapes.
    for step in [40, 10] {
        for rock in remaining() {
            for y in (-230..=230).step_by(step) {
                for x in (-230..=230).step_by(step) {
                    for heading in (0..360_000).step_by(45_000) {
                        let pose = Pose::new(x * 1000, y * sign * 1000, heading);
                        if obstacle::check(st, me, rock.id, pose, false).is_ok() {
                            return Some(Action::PlaceObstacle { id: rock.id, pose });
                        }
                    }
                }
            }
        }
    }
    None
}

fn deploy(st: &GameState, me: PlayerId, id: ObjectId, sign: i32, level: Level) -> Option<Action> {
    let heading = if sign < 0 { 0 } else { 180_000 };
    if deployment::reserve(st.ship(id)?) {
        // A reserve crew deploys on a token outside range three of every
        // opponent. The normal edge is only a fallback if the rules allow it.
        let mut rocks: Vec<_> = st.obstacles.tokens.iter().filter_map(|o| o.pose).collect();
        rocks.sort_by_key(|p| (p.y * -sign, p.x.abs()));
        for r in [0, 20, 40, 60, 80] {
            for rock in &rocks {
                for (dx, dy) in [
                    (0, -1),
                    (1, 0),
                    (-1, 0),
                    (0, 1),
                    (1, 1),
                    (-1, 1),
                    (1, -1),
                    (-1, -1),
                ] {
                    let pose = Pose::new(rock.x + dx * r * 1000, rock.y + dy * r * 1000, heading);
                    if deployment::check(st, me, id, pose).is_ok() {
                        return Some(Action::SetPose { object: id, pose });
                    }
                    if r == 0 {
                        break;
                    }
                }
            }
        }
    }
    let own: Vec<_> = st
        .ships
        .iter()
        .filter(|&(&i, s)| s.owner == me && deployment::placed(st, i))
        .map(|(_, s)| s.pose.x / 1000)
        .collect();
    // Only ships the other player has actually placed inform our opening.
    // Converge on an exposed wing instead of taking the whole enemy front.
    let opposition: Vec<_> = st
        .ships
        .iter()
        .filter(|&(&i, s)| s.owner != me && deployment::placed(st, i))
        .map(|(_, s)| s.pose.x / 1000)
        .collect();
    let lane = |x: i32| {
        let mut cost = x.abs() / 2;
        if let Some(gap) = own.iter().map(|&a| (a - x).abs()).min() {
            cost += (gap - 75).abs() * 3;
        }
        if level >= Level::Pilot {
            for pose in st.obstacles.tokens.iter().filter_map(|o| o.pose) {
                let gap = (pose.x / 1000 - x).abs();
                if pose.y * sign > 0 {
                    cost += (85 - gap).max(0) * 4;
                }
            }
            let objective = st
                .mission
                .satellites()
                .iter()
                .filter(|p| p.y * sign > 0)
                .map(|p| (p.x / 1000 - x).abs())
                .min();
            cost += objective.unwrap_or(0);
        }
        if level == Level::Master {
            let flank = opposition
                .iter()
                .map(|&a| {
                    let support =
                        opposition.iter().filter(|&&b| (b - a).abs() < 135).count() as i32;
                    (x - a).abs() / 2 + 32 * support
                })
                .min()
                .unwrap_or(0);
            cost += flank;
            // A compact opening gives several ships the same target. Keep a
            // little space for banks and larger bases on either wing.
            if !own.is_empty() {
                cost += own.iter().map(|a| (x - a).abs()).sum::<i32>() / own.len() as i32;
            }
        }
        cost
    };
    let mut xs: Vec<_> = (-435..=435).step_by(5).collect();
    xs.sort_by_key(|&x| (lane(x), x * sign));
    for y in [405, 430, 385] {
        for &x in &xs {
            let pose = Pose::new(x * 1000, y * sign * 1000, heading);
            if deployment::check(st, me, id, pose).is_ok() {
                return Some(Action::SetPose { object: id, pose });
            }
        }
    }
    None
}
