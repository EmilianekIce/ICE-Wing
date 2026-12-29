//! Device, cache and reserve placement. Coordinates and legality all come
//! from the same shapes and rules used for the table.

use super::{durability, input, legal};
use crate::Decision;
use icewing_core::{
    Action, GameState, PlayerId,
    action::AbilityInput,
    geometry::{self, BaseSize, Blocker, MoveKind, ObjectId, Pose, device, objective_shape},
    rules::{
        self, Point, Sector,
        ability::Frame,
        devices::{DeviceChoice, DevicePrompt},
    },
    state::{RollSpec, Ship},
};

fn circle(from: Pose, radius_mm: f64) -> impl Iterator<Item = Pose> {
    (0..24).map(move |i| {
        let a = (15.0 * f64::from(i)).to_radians();
        Pose::from_mm(
            from.x_mm() + radius_mm * libm::sin(a),
            from.y_mm() + radius_mm * libm::cos(a),
            0.,
        )
    })
}

fn distance(a: Pose, b: Pose) -> i32 {
    libm::hypot(a.x_mm() - b.x_mm(), a.y_mm() - b.y_mm()) as i32
}

fn ranked(st: &GameState, me: PlayerId, mut options: Vec<(i32, Action)>) -> Option<Action> {
    options.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    options
        .into_iter()
        .map(|(_, a)| a)
        .find(|a| rules::validate(st, me, a).is_ok() && legal(st, me, a))
}

pub(super) fn cache(
    st: &GameState,
    me: PlayerId,
    index: u8,
    from: Pose,
    size: BaseSize,
) -> Option<Action> {
    let heading = st.mission.heading(index.into());
    let mut options = vec![];
    for mut pose in [65., 95., 125., 150.]
        .into_iter()
        .flat_map(|r| circle(from, r))
    {
        pose.heading = heading;
        let shape = objective_shape(pose);
        if !shape.on_mat()
            || !(1..=rules::RANGE_BAND_UM).contains(&shape.ship_distance_um(from, size))
        {
            continue;
        }
        let mut nearest = [1000; 2];
        for (&id, s) in &st.ships {
            if rules::destroyed(s) || st.mission.towing(id).is_some() {
                continue;
            }
            let d = shape.ship_distance_um(s.pose, s.size);
            let score = (d / 1000) as i32 - if d <= rules::RANGE_BAND_UM { 150 } else { 0 };
            let slot = &mut nearest[usize::from(s.owner != me)];
            *slot = (*slot).min(score);
        }
        let center = Point {
            x: pose.x,
            y: pose.y,
        };
        options.push((nearest[1] - nearest[0], Action::DropCache { center }));
    }
    ranked(st, me, options)
}

pub(super) fn device(st: &GameState, me: PlayerId, choice: &DeviceChoice) -> Option<Action> {
    let impact = |s: &Ship| {
        let priority = 10 + 12 * i32::from(durability(s) <= 1);
        if s.owner == me { -priority } else { priority }
    };
    let obstacles = rules::obstacles(st);
    let mut options = vec![];
    for &target in &choice.targets {
        let score = match choice.prompt {
            DevicePrompt::Mine(_) => st.ship(target).map_or(0, impact),
            DevicePrompt::Second { .. } => 0,
            DevicePrompt::Seismic(_) | DevicePrompt::Order => {
                let shape = obstacles
                    .iter()
                    .find(|o| o.id == target)
                    .map(|o| o.shape.clone())
                    .or_else(|| {
                        st.devices
                            .token(target)
                            .map(|d| device::shape(d.kind, d.pose))
                    });
                st.ships
                    .values()
                    .filter(|s| {
                        !rules::destroyed(s)
                            && shape.as_ref().is_some_and(|shape| {
                                shape.ship_distance_um(s.pose, s.size) <= rules::RANGE_BAND_UM
                            })
                    })
                    .map(impact)
                    .sum()
            }
        };
        options.push((score, Action::ResolveDevice { target }));
    }
    ranked(st, me, options)
}

pub(super) fn place_device(
    st: &GameState,
    me: PlayerId,
    frame: &Frame,
    bomb: bool,
) -> Option<Action> {
    let mut options = vec![];
    let origin = if bomb {
        st.ship(frame.src.ship)?.pose
    } else {
        st.obstacles
            .token(*frame.ctx.targets.first()?.first()?)?
            .pose?
    };
    let radii: &[f64] = if bomb {
        &[50.]
    } else {
        &[80., 110., 140., 60.]
    };
    for p in radii.iter().flat_map(|&r| circle(origin, r)) {
        let score = st
            .ships
            .values()
            .map(|s| {
                let value = (220 - distance(s.pose, p)).max(0);
                if s.owner != me {
                    value
                } else if bomb {
                    -value
                } else {
                    0
                }
            })
            .sum();
        let pos = if bomb {
            Pose::new(p.x - origin.x, p.y - origin.y, 0)
        } else {
            p
        };
        options.push((score, input(AbilityInput::DevicePosition(pos))));
    }
    ranked(st, me, options)
}

/// Approximate forward firing opportunities after a tractor move, an
/// emergency launch or entry from a board edge.
pub(super) fn position(st: &GameState, ship: &Ship, pose: Pose) -> i32 {
    if rules::off_mat(pose, ship.size) {
        return -1000;
    }
    let mut best = 0;
    let mut danger = 0;
    for other in st
        .ships
        .values()
        .filter(|s| s.owner != ship.owner && !rules::destroyed(s))
    {
        let mine = (pose, ship.size);
        let theirs = (other.pose, other.size);
        let shot = rules::measure(mine, theirs, &[Sector::Front], &[]);
        if shot.in_arc {
            best = best.max(12 - distance(pose, other.pose) / 80);
        }
        let incoming = rules::measure(theirs, mine, &[Sector::Front], &[]);
        if incoming.in_arc && matches!(incoming.base_range, Some(1..=3)) {
            danger += 4;
        }
    }
    best - danger
}

fn launch(st: &GameState, me: PlayerId, ship: ObjectId, shuttle: &Ship) -> Option<Action> {
    let host = st.ship(st.reserve.carrier(ship)?)?;
    let mut blockers = rules::obstacles(st);
    blockers.extend(
        st.ships
            .iter()
            .map(|(&id, s)| Blocker::ship(id, s.pose, s.size)),
    );
    let mut options = vec![];
    for rear in [false, true] {
        // Align the leading edge with the carrier's guides, as in reserve::detach.
        let angle = host.pose.heading_deg() + if rear { 180. } else { 0. };
        let offset = (host.size.mm() - shuttle.size.mm()) * 0.5;
        let start = Pose::from_mm(
            host.pose.x_mm() + libm::sin(angle.to_radians()) * offset,
            host.pose.y_mm() + libm::cos(angle.to_radians()) * offset,
            angle,
        );
        for entry in &shuttle.card.as_ref()?.dial {
            let maneuver = entry.maneuver;
            let Ok(run) = geometry::resolve_move(start, maneuver, shuttle.size, &blockers) else {
                continue;
            };
            if run.kind == MoveKind::Blocked || rules::off_mat(run.pose, shuttle.size) {
                continue;
            }
            let score = position(st, shuttle, run.pose)
                - 15 * run.touched.len() as i32
                - 6 * run.bumped.len() as i32;
            options.push((
                score,
                Action::Deploy {
                    ship,
                    rear,
                    maneuver,
                },
            ));
        }
    }
    options.push((-2000, Action::Abandon { ship }));
    ranked(st, me, options)
}

pub(super) fn reserve(st: &GameState, me: PlayerId) -> Option<Decision> {
    let ship = st
        .reserve
        .emergency()
        .or_else(|| rules::reserve::required(st))?;
    let s = st.reserve.ship(ship).filter(|s| s.owner == me)?;
    if st.reserve.needs_damage() == Some(ship) {
        return Some(Decision::Roll(RollSpec::Damage {
            ship,
            hits: 0,
            crits: 1,
        }));
    }
    if st.reserve.emergency().is_some() {
        return launch(st, me, ship, s).map(Decision::Play);
    }
    let mut options = vec![];
    for along in (-400..=400).step_by(25) {
        let x = along * 1000;
        let edge = 457200 - (s.size.mm() * 500.) as i32;
        for pose in [
            Pose::new(x, -edge, 0),
            Pose::new(x, edge, 180000),
            Pose::new(edge, x, 270000),
            Pose::new(-edge, x, 90000),
        ] {
            let a = Action::PlaceReserve { ship, pose };
            if rules::validate(st, me, &a).is_ok() {
                options.push((position(st, s, pose), a));
            }
        }
    }
    ranked(st, me, options).map(Decision::Play)
}
