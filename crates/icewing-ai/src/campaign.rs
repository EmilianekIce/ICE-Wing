//! Public campaign objectives shared by the dial forecast and target selection.
use icewing_core::{
    GameState, PlayerId,
    geometry::{ObjectId, Pose},
    rules::mission::{
        self, Scenario,
        campaign::{self, Target},
    },
    state::{Ship, Token},
};

/// Compare lines as potential wins on points. Strike missions have separate
/// victory conditions. Trilogy games cannot finish early just by scoring.
pub(crate) fn closing(st: &GameState, leading: u16, margin: u16) -> bool {
    let scenario = st.mission.scenario;
    (!scenario.is_strike() && st.round >= scenario.last_round())
        || (!scenario.is_campaign() && leading >= mission::TARGET.saturating_sub(margin))
}

#[derive(Clone, Copy)]
pub(crate) enum Defense {
    Guard(Target),
    BothGenerators,
    Intercept(ObjectId, Pose),
}

impl Defense {
    pub(crate) fn for_table(st: &GameState) -> Option<Self> {
        use Target::*;
        match st.mission.scenario {
            Scenario::Coruscant => Some(match campaign::carrier(st) {
                Some(id) => Self::Intercept(id, st.ships[&id].pose),
                None => Self::Guard(Rescue),
            }),
            Scenario::Endor => Some(
                match (
                    campaign::destroyed(st, Port),
                    campaign::destroyed(st, Starboard),
                ) {
                    (false, false) => Self::BothGenerators,
                    (false, true) => Self::Guard(Port),
                    (true, false) => Self::Guard(Starboard),
                    (true, true) => Self::Guard(Bridge),
                },
            ),
            _ => None,
        }
    }

    fn nearest(self, pose: Pose) -> Target {
        match self {
            Self::BothGenerators if pose.x < 0 => Target::Port,
            Self::BothGenerators => Target::Starboard,
            Self::Guard(zone) => zone,
            Self::Intercept(..) => unreachable!("a moving carrier is not a zone"),
        }
    }

    /// Reward guarding the active zone and rank plausible human approaches
    /// higher when predicting their next dial. Collision and fire estimates
    /// remain in the regular planner.
    pub(crate) fn route(self, id: ObjectId, side: PlayerId, pose: Pose) -> f64 {
        if let Self::Intercept(carrier, current) = self {
            if side == PlayerId::Host {
                if carrier != id {
                    return 0.;
                }
                // Forecast a return toward the Republic edge.
                let remaining = (pose.y - campaign::EXTRACTION_Y).max(0);
                return 1.8 * (1. - f64::from(remaining) / 500_000.).max(0.);
            }
            // Lead the carrier by one short move toward extraction. Favor
            // paths that keep it in front of our ship on the approach.
            let y = (current.y - 120_000).max(campaign::EXTRACTION_Y);
            let dx = f64::from(current.x - pose.x);
            let dy = f64::from(y - pose.y);
            let distance = libm::hypot(dx, dy);
            let (sin, cos) = libm::sincos(pose.heading_deg().to_radians());
            return 1.8 * (1. - (distance - 125_000.).abs() / 550_000.).max(0.)
                + 0.45 * (dx * sin + dy * cos) / distance.max(1.);
        }
        let zone = self.nearest(pose);
        let distance = distance_to(zone, pose);
        if side == PlayerId::Guest {
            (1. - distance / 430_000.).max(0.)
        } else {
            let outside = (distance - f64::from(zone.radius())).max(0.);
            (1. - outside / 350_000.).max(0.) + 0.35 * f64::from(outside == 0.)
        }
    }

    /// Prefer the live carrier even after its engagement. An attack on the
    /// station can only be denied before the attacking ship has engaged.
    pub(crate) fn threat(self, id: ObjectId, ship: &Ship) -> f64 {
        if ship.owner != PlayerId::Host {
            return 1.;
        }
        if let Self::Intercept(carrier, _) = self {
            return if id == carrier { 3. } else { 1. };
        }
        if ship.engaged {
            return 1.;
        }
        let zone = self.nearest(ship.pose);
        if distance_to(zone, ship.pose) <= f64::from(zone.radius()) {
            if ship.token_count(Token::Focus) > 0 {
                2.
            } else {
                1.6
            }
        } else {
            1.
        }
    }
}

fn distance_to(zone: Target, pose: Pose) -> f64 {
    let (x, y) = zone.center();
    libm::hypot(f64::from(x - pose.x), f64::from(y - pose.y))
}
