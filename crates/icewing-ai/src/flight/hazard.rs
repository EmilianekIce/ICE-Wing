//! Obstacle risks belong to the maneuver, before the first ship engages.
//! Track the full distribution of ordinary damage, including multiple
//! obstacles, without requesting a roll or looking at a damage deck.
use super::*;
use geometry::obstacle::ObstacleKind;
use icewing_core::state::DamageKind;

#[derive(Clone, Copy, Default)]
pub(super) struct Hazard {
    pub guaranteed: usize,
    pub rolls: usize,
    pub stress: u16,
    pub strained: bool,
    pub locks_broken: bool,
    pub skip: bool,
    pub blocks: [bool; 2],
    pub cost: f64,
}

impl Hazard {
    /// Asteroid, debris and blaze rolls each have four damaging faces.
    pub fn damage(self, mut visit: impl FnMut(usize, f64)) {
        let mut mass = libm::exp2(-(self.rolls as f64));
        for hits in 0..=self.rolls {
            visit(self.guaranteed + hits, mass);
            mass *= (self.rolls - hits) as f64 / (hits + 1) as f64;
        }
    }

    pub fn survival(self, ship: &Ship) -> f64 {
        let hp = health(ship);
        if self.guaranteed + self.rolls < hp {
            return 1.;
        }
        let mut alive = 0.;
        self.damage(|n, chance| {
            if n < hp {
                alive += chance;
            }
        });
        alive
    }
}

pub(super) fn health(ship: &Ship) -> usize {
    usize::from(ship.counter(Counter::Hull)) + usize::from(ship.counter(Counter::Shields))
}

impl Board<'_> {
    pub(super) fn hazard(&mut self, id: ObjectId, pose: Pose, touched: &[ObjectId]) -> Hazard {
        let ship = &self.state.ships[&id];
        if touched.is_empty() {
            // A mere edge contact can block an attack without triggering
            // obstacle damage. Reject distant shapes by bounding box first.
            let r = ship.size.mm() * 0.72;
            if !self.obstacles.iter().any(|b| {
                let (lo, hi) = b.shape.bounds();
                pose.x_mm() >= lo.x - r
                    && pose.x_mm() <= hi.x + r
                    && pose.y_mm() >= lo.y - r
                    && pose.y_mm() <= hi.y + r
                    && b.shape.ship_distance_um(pose, ship.size) == 0
            }) {
                return Hazard::default();
            }
        }
        // Reuse a single private board. Evaluate card exceptions *at the
        // endpoint*, then restore it before considering any other ship.
        let table = self.projection.get_or_insert_with(|| self.state.clone());
        table.ships.get_mut(&id).unwrap().pose = pose;
        let effect = rules::obstacle::passage(table, id, touched).unwrap();
        table.ships.get_mut(&id).unwrap().pose = ship.pose;
        let mut h = Hazard {
            skip: effect.skips_action,
            blocks: [effect.blocks_primary, effect.blocks_special],
            ..Hazard::default()
        };
        if !touched.is_empty() {
            h.guaranteed = ship
                .damage
                .iter()
                .filter(|c| c.faceup && c.kind == Some(DamageKind::StunnedPilot))
                .count();
        }
        for kind in effect.effects {
            use ObstacleKind::*;
            match kind {
                Asteroid => {
                    h.guaranteed += 1;
                    h.rolls += 1;
                }
                Debris => {
                    h.stress += 1;
                    h.rolls += 1;
                    h.cost += 0.12; // potential faceup damage
                }
                Gas => {
                    h.strained = true;
                    h.locks_broken = true;
                    if self.state.round < mission::LAST_ROUND {
                        h.cost += if ship.size == BaseSize::Small {
                            0.46
                        } else {
                            0.16
                        };
                    }
                }
                Blaze => {
                    h.rolls += 1;
                    h.cost += 0.10;
                }
                ElectroChaff => {
                    h.locks_broken = true;
                    h.cost += 0.52;
                }
                LooseCargo | SpareParts => {
                    h.strained = true;
                    h.cost += 0.23;
                }
            }
        }
        if h.locks_broken {
            for (&other, s) in &self.state.ships {
                if s.owner != ship.owner {
                    h.cost += 0.27 * f64::from(ship.token_count(Token::Lock { target: other }));
                    h.cost -= 0.23 * f64::from(s.token_count(Token::Lock { target: id }));
                }
            }
        }
        let hp = health(ship);
        let (points, half) = ship.card.as_ref().map_or((0, 0), |c| {
            (c.points, (usize::from(c.hull) + usize::from(c.shields)) / 2)
        });
        let paid = if hp <= half { points / 2 } else { 0 };
        let last = self.state.round >= mission::LAST_ROUND;
        let mut cost = 0.;
        h.damage(|n, chance| {
            let lost = if n >= hp {
                points
            } else if hp - n <= half {
                points / 2
            } else {
                0
            };
            // In the final round raw hull matters far less than crossing a
            // scoring threshold, surviving to shoot or holding a satellite.
            cost += chance
                * (n.min(hp) as f64 * if last { 0.12 } else { 0.96 }
                    + f64::from(lost.saturating_sub(paid)) * if last { 0.38 } else { 0.16 }
                    + if n >= hp { 1.65 } else { 0. });
        });
        h.cost += cost;
        h
    }
}
