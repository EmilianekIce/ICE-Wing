//! Symmetric squadron engagements. The active layout is a pure function of
//! battle and round, shared by the table, the opponent, replays and scoring.
use crate::{
    GameState,
    geometry::{ObjectId, Pose},
    rules::destroyed,
};
use serde::{Deserialize, Serialize};

/// Serialized in saves and online offers. Append new variants only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Battle {
    Blockade,
    Dunes,
    Spaceport,
    Detention,
    Pursuit,
    Yavin,
    Trench,
    Probe,
    Ridge,
    Evacuation,
    Asteroids,
    FleetHunt,
    CloudCity,
    Bespin,
    Palace,
    Carkoon,
    Speeder,
    Bunker,
    Ambush,
    Flagship,
    Reactor,
}

use Battle::*;

pub const ALL: [Battle; 21] = [
    Blockade, Dunes, Spaceport, Detention, Pursuit, Yavin, Trench, Probe, Ridge, Evacuation,
    Asteroids, FleetHunt, CloudCity, Bespin, Palace, Carkoon, Speeder, Bunker, Ambush, Flagship,
    Reactor,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zone {
    pub x: i32,
    pub y: i32,
    pub radius: i32,
    pub weight: u8,
}

impl Zone {
    pub fn contains(self, pose: Pose) -> bool {
        let dx = i64::from(pose.x) - i64::from(self.x);
        let dy = i64::from(pose.y) - i64::from(self.y);
        let r = i64::from(self.radius);
        dx.abs() <= r && dy.abs() <= r && dx * dx + dy * dy <= r * r
    }
}

// Maps are authored in millimetres. Opposite sites always come in pairs
// rotated 180 degrees, so changing seats leaves the position equivalent.
const fn site(x: i32, y: i32, r: i32) -> Zone {
    Zone {
        x: x * 1000,
        y: y * 1000,
        radius: r * 1000,
        weight: 1,
    }
}

const fn hub(r: i32) -> Zone {
    Zone {
        weight: 2,
        ..site(0, 0, r)
    }
}

const fn pair(x: i32, y: i32, r: i32) -> [Zone; 2] {
    [site(x, y, r), site(-x, -y, r)]
}

const fn line(x: i32, y: i32, r: i32, center: Zone) -> [Zone; 3] {
    [site(x, y, r), center, site(-x, -y, r)]
}

type Layout = &'static [Zone];
const CORE: Layout = &[site(0, 0, 122)];
const PIT: Layout = &[site(0, 0, 178)];
const GATES: Layout = &pair(196, 0, 118);
const WIDE: Layout = &pair(282, 0, 114);
const SHAFT: Layout = &pair(0, 192, 106);
const NORTH: Layout = &pair(184, 142, 113);
const SOUTH: Layout = &pair(184, -142, 113);
const DECK: Layout = &line(246, 0, 108, site(0, 0, 106));
const BRIDGE: Layout = &line(246, 0, 108, hub(106));
const TUNNEL: Layout = &line(0, 226, 100, hub(100));
const CLIMB: Layout = &line(211, 135, 105, hub(119));
const DROP: Layout = &line(211, -135, 105, hub(119));
const FLANKS: Layout = &[
    site(-222, -137, 107),
    site(-222, 137, 107),
    site(222, -137, 107),
    site(222, 137, 107),
];
const CROSS: Layout = &[
    site(-255, 0, 108),
    site(255, 0, 108),
    hub(115),
    site(0, -235, 99),
    site(0, 235, 99),
];

impl Battle {
    /// Stable, filename-safe keys, independent of display names.
    pub const fn slug(self) -> &'static str {
        match self {
            Blockade => "blockade",
            Dunes => "dunes",
            Spaceport => "spaceport",
            Detention => "detention",
            Pursuit => "pursuit",
            Yavin => "yavinapproach",
            Trench => "trench",
            Probe => "probe",
            Ridge => "ridge",
            Evacuation => "evacuation",
            Asteroids => "asteroids",
            FleetHunt => "fleethunt",
            CloudCity => "cloudcity",
            Bespin => "bespin",
            Palace => "palace",
            Carkoon => "carkoon",
            Speeder => "speeder",
            Bunker => "bunker",
            Ambush => "ambush",
            Flagship => "flagship",
            Reactor => "reactor",
        }
    }

    pub const fn zones(self, round: u16) -> Layout {
        let stages = match self {
            Blockade => [GATES, DECK, SHAFT],
            Dunes => [NORTH, CORE, SOUTH],
            Spaceport => [FLANKS, GATES, WIDE],
            Detention => [TUNNEL, PIT, GATES],
            Pursuit => [SOUTH, NORTH, SHAFT],
            Yavin => [WIDE, FLANKS, BRIDGE],
            Trench => [DECK, TUNNEL, CORE],

            Probe => [CORE, NORTH, WIDE],
            Ridge => [DECK, BRIDGE, PIT],
            Evacuation => [GATES, FLANKS, SHAFT],
            Asteroids => [NORTH, SOUTH, NORTH],
            FleetHunt => [SHAFT, CROSS, SOUTH],
            CloudCity => [PIT, DROP, WIDE],
            Bespin => [WIDE, CLIMB, SHAFT],

            Palace => [PIT, TUNNEL, GATES],
            Carkoon => [FLANKS, WIDE, PIT],
            Speeder => [SOUTH, GATES, NORTH],
            Bunker => [NORTH, BRIDGE, CORE],
            Ambush => [GATES, CROSS, FLANKS],
            Flagship => [WIDE, BRIDGE, TUNNEL],
            Reactor => [CLIMB, DROP, CORE],
        };
        stages[Self::stage(round)]
    }

    pub const fn stage(round: u16) -> usize {
        match round {
            0..=3 => 0,
            4..=5 => 1,
            _ => 2,
        }
    }

    pub fn control(self, state: &GameState) -> [u8; 2] {
        self.control_except(state, None)
    }

    pub fn control_except(self, state: &GameState, exclude: Option<ObjectId>) -> [u8; 2] {
        let mut count = [0; 2];
        for &zone in self.zones(state.round) {
            let mut presence = [0usize; 2];
            for (&id, ship) in &state.ships {
                if Some(id) != exclude
                    && ship.card.is_some()
                    && !destroyed(ship)
                    && zone.contains(ship.pose)
                {
                    presence[usize::from(ship.owner.index())] += 1;
                }
            }
            if presence[0] != presence[1] {
                count[usize::from(presence[1] > presence[0])] += zone.weight;
            }
        }
        count
    }
}
