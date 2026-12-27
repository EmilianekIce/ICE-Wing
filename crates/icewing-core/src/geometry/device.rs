//! Geometria urządzeń zrzucanych i wystrzeliwanych po szablonie.
//! Pomiary modeli i układ współrzędnych opisuje docs/device-geometry.md.

use super::collision::used_template;
use super::moves::{TemplateGeom, spec};
use super::pose::{Offset, apply};
use super::shape::TokenGeometry;
use super::special_obstacle::{self, Kind};
use super::{BaseSize, Move, MoveKind, MoveResult, Pose, Shape, Vec2, ship_shape};
use super::{Direction, Maneuver, ManeuverExtra};
use serde::{Deserialize, Serialize};

include!("device_data.rs");

const PROBE_DEPTH: f64 = 18.1;
const SWARM_DEPTH: f64 = 20.7;
const COMMANDO_DEPTH: f64 = 15.1;
pub const COMMANDO_HALF_ARC: f64 = 44.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Team {
    ClanWren,
    DeathWatch,
    Imperial,
    Mandalorian,
    NiteOwl,
}

impl Team {
    pub fn xws(self) -> &'static str {
        match self {
            Self::ClanWren => "clanwrencommandos",
            Self::DeathWatch => "deathwatchcommandos",
            Self::Imperial => "imperialsupercommandos",
            Self::Mandalorian => "mandaloriansupercommandos",
            Self::NiteOwl => "niteowlcommandos",
        }
    }
}

pub fn relocate_team(pose: Pose, turn: Option<Direction>) -> Pose {
    let template = turn.map_or(Maneuver::straight(2), |d| Maneuver::turn(d, 1));
    template_from(
        pose,
        BaseSize::Small,
        COMMANDO_DEPTH,
        Placement {
            guides: Guides::Front,
            template,
        },
        COMMANDO_DEPTH,
    )
    .expect("fixed commando templates")
}

/// Zakładka roju trafia pomiędzy prowadnice statku, styka się z płytką.
pub fn swarm_at(ship: Pose, size: BaseSize, front: bool) -> Pose {
    let origin = Pose::new(
        ship.x,
        ship.y,
        ship.heading + if front { 0 } else { 180_000 },
    );
    apply(
        origin,
        Offset {
            fwd: size.mm() / 2. + SWARM_DEPTH,
            ..Default::default()
        },
    )
}

// Prowadnica 0 przylegała do końca poprzedniego szablonu.
// Pozostałe numerujemy zgodnie z ruchem wskazówek zegara.
pub fn relocate_probe(pose: Pose, guide: u8, bank: Option<Direction>) -> Option<Pose> {
    if guide >= 5 {
        return None;
    }
    let origin = Pose::new(
        pose.x,
        pose.y,
        pose.heading + 180_000 + i32::from(guide) * 72_000,
    );
    let template = bank.map_or(Maneuver::straight(2), |d| Maneuver::bank(d, 2));
    template_from(
        origin,
        BaseSize::Small,
        PROBE_DEPTH,
        Placement {
            guides: Guides::Front,
            template,
        },
        PROBE_DEPTH,
    )
}

#[cfg(test)]
#[path = "device_tests.rs"]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DeviceKind {
    ProtonBomb,
    IonBomb,
    SeismicCharge,
    Bomblet,
    ThermalDetonator,
    ElectroProtonBomb,
    ConcussionBomb,
    ProximityMine,
    ConnerNet,
    ClusterMine,
    /// Okrągły żeton boczny z kompletu. Wystawiany razem z żetonem środkowym.
    ClusterMineSide,
    BlazerBomb,
    Blaze,
    ElectroChaff,
    LooseCargo,
    SpareParts,
    Drk1,
    BuzzSwarm,
    RedBuoy,
    BlueBuoy,
    Commando(Team),
}

impl DeviceKind {
    /// Identyfikator karty urządzenia.
    pub fn xws(self) -> &'static str {
        match self {
            Self::ProtonBomb => "protonbomb",
            Self::IonBomb => "ionbomb",
            Self::SeismicCharge => "seismiccharge",
            Self::Bomblet => "bomblet",
            Self::ThermalDetonator => "thermaldetonator",
            Self::ElectroProtonBomb => "electroprotonbomb",
            Self::ConcussionBomb => "concussionbomb",
            Self::ProximityMine => "proximitymine",
            Self::ConnerNet => "connernet",
            Self::ClusterMine | Self::ClusterMineSide => "clustermine",
            Self::BlazerBomb => "blazerbomb",
            Self::Blaze => "blaze",
            Self::ElectroChaff => "electrochaffcloud",
            Self::LooseCargo => "loosecargo",
            Self::SpareParts => "spareparts",
            Self::Drk1 => "drk1probedroid",
            Self::BuzzSwarm => "buzzdroidswarm",
            Self::RedBuoy | Self::BlueBuoy => "sensorbuoy",
            Self::Commando(team) => team.xws(),
        }
    }

    /// Identyfikator ulepszenia wystawiającego urządzenie.
    pub fn upgrade(self) -> &'static str {
        match self {
            Self::ProtonBomb => "protonbombs",
            Self::IonBomb => "ionbombs",
            Self::SeismicCharge => "seismiccharges",
            Self::Bomblet => "bombletgenerator",
            Self::ThermalDetonator => "thermaldetonators",
            Self::ElectroProtonBomb => "electroprotonbomb",
            Self::ConcussionBomb => "concussionbombs",
            Self::ProximityMine => "proximitymines",
            Self::ConnerNet => "connernets",
            Self::ClusterMine | Self::ClusterMineSide => "clustermines",
            Self::BlazerBomb | Self::Blaze => "blazerbomb",
            Self::ElectroChaff => "electrochaffmissiles",
            Self::LooseCargo => "riggedcargochute",
            Self::SpareParts => "sparepartscanisters",
            Self::Drk1 => "drk1probedroids",
            Self::BuzzSwarm => "discordmissiles",
            Self::RedBuoy | Self::BlueBuoy => "sensorbuoysuite",
            Self::Commando(team) => team.xws(),
        }
    }

    pub fn is_mine(self) -> bool {
        matches!(
            self,
            Self::ProximityMine | Self::ConnerNet | Self::ClusterMine | Self::ClusterMineSide
        )
    }

    pub fn obstacle(self) -> Option<super::obstacle::ObstacleKind> {
        use super::obstacle::ObstacleKind as K;
        match self {
            Self::Blaze => Some(K::Blaze),
            Self::ElectroChaff => Some(K::ElectroChaff),
            Self::LooseCargo => Some(K::LooseCargo),
            Self::SpareParts => Some(K::SpareParts),
            _ => None,
        }
    }

    pub fn is_device(self) -> bool {
        self.obstacle().is_none() || self == Self::ElectroChaff
    }

    pub fn is_bomb(self) -> bool {
        self.obstacle().is_none() && !self.is_mine() && !self.is_remote()
    }

    pub fn is_remote(self) -> bool {
        matches!(self, Self::Drk1 | Self::BuzzSwarm) || self.is_buoy() || self.is_team()
    }

    pub fn is_team(self) -> bool {
        matches!(self, Self::Commando(_))
    }

    pub fn hull(self) -> u8 {
        if self.is_team() || self.is_buoy() {
            2
        } else {
            1
        }
    }

    pub fn initiative(self) -> u8 {
        if self.is_team() { 2 } else { 0 }
    }

    pub fn is_buoy(self) -> bool {
        matches!(self, Self::RedBuoy | Self::BlueBuoy)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::ProtonBomb => "Proton Bomb",
            Self::IonBomb => "Ion Bomb",
            Self::SeismicCharge => "Seismic Charge",
            Self::Bomblet => "Bomblet",
            Self::ThermalDetonator => "Thermal Detonator",
            Self::ElectroProtonBomb => "Electro-Proton Bomb",
            Self::ConcussionBomb => "Concussion Bomb",
            Self::ProximityMine => "Proximity Mine",
            Self::ConnerNet => "Conner Net",
            Self::ClusterMine | Self::ClusterMineSide => "Cluster Mine",
            Self::BlazerBomb => "Blazer Bomb",
            Self::Blaze => "Blaze",
            Self::ElectroChaff => "Electro-Chaff Cloud",
            Self::LooseCargo => "Loose Cargo",
            Self::SpareParts => "Spare Parts",
            Self::Drk1 => "DRK-1 Probe Droid",
            Self::BuzzSwarm => "Buzz Droid Swarm",
            Self::RedBuoy => "Red Sensor Buoy",
            Self::BlueBuoy => "Blue Sensor Buoy",
            Self::Commando(Team::ClanWren) => "Clan Wren Commandos",
            Self::Commando(Team::DeathWatch) => "Death Watch Commandos",
            Self::Commando(Team::Imperial) => "Imperial Super Commandos",
            Self::Commando(Team::Mandalorian) => "Mandalorian Super Commandos",
            Self::Commando(Team::NiteOwl) => "Nite Owl Commandos",
        }
    }

    fn geometry(self) -> &'static TokenGeometry {
        match self {
            Self::Commando(_) => &OBJECTIVE,
            Self::Drk1 => &PROBE,
            Self::BuzzSwarm => &SWARM,
            Self::RedBuoy | Self::BlueBuoy => &BUOY,
            Self::ProximityMine => &PROXIMITY,
            Self::ConnerNet => &CONNER,
            Self::ClusterMine => &CLUSTER,
            Self::ClusterMineSide => &CLUSTER_SIDE,
            Self::BlazerBomb => special_obstacle::blazer_geometry(),
            Self::Blaze => special_obstacle::geometry(Kind::Blaze),
            Self::ElectroChaff => special_obstacle::geometry(Kind::ElectroChaff),
            Self::LooseCargo => special_obstacle::geometry(Kind::LooseCargo),
            Self::SpareParts => special_obstacle::geometry(Kind::SpareParts),
            _ => &BOMB,
        }
    }
}

/// Zrzut z tyłu lub wystrzelenie z przodu prostą 1–5. Kąt żetonu jest skierowany
/// od statku, prowadnice są przy szablonie. `None` oznacza nieprawidłowy szablon,
/// samodzielny żeton boczny albo wystawienie choćby części urządzenia poza matą.
pub fn place(
    kind: DeviceKind,
    ship: Pose,
    size: BaseSize,
    speed: u8,
    launch: bool,
) -> Option<Pose> {
    place_template(kind, ship, size, Placement::straight(speed, launch))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Guides {
    Rear,
    Front,
    Side(Direction),
}

/// Kierunek krzywizny jest lokalny względem prowadnic, patrząc od statku.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub guides: Guides,
    pub template: Maneuver,
}

impl Placement {
    pub fn straight(speed: u8, launch: bool) -> Self {
        Self {
            guides: if launch { Guides::Front } else { Guides::Rear },
            template: Maneuver::straight(speed),
        }
    }

    pub fn valid(self) -> bool {
        let m = self.template;
        m.extra == ManeuverExtra::None
            && match m.bearing {
                super::Bearing::Straight => m.direction.is_none() && (1..=5).contains(&m.speed),
                _ => m.direction.is_some() && (1..=3).contains(&m.speed),
            }
    }
}

pub fn place_template(
    kind: DeviceKind,
    ship: Pose,
    size: BaseSize,
    placement: Placement,
) -> Option<Pose> {
    // Odległość początku układu modelu od końca szablonu (BombModule.tokenOffset).
    let depth = match kind {
        DeviceKind::RedBuoy | DeviceKind::BlueBuoy | DeviceKind::Blaze => return None,
        DeviceKind::ElectroChaff => {
            return special_obstacle::place(Kind::ElectroChaff, ship, size, placement);
        }
        DeviceKind::LooseCargo => {
            return special_obstacle::place(Kind::LooseCargo, ship, size, placement);
        }
        DeviceKind::SpareParts => {
            return special_obstacle::place(Kind::SpareParts, ship, size, placement);
        }
        DeviceKind::Commando(_) => COMMANDO_DEPTH,
        DeviceKind::Drk1 => PROBE_DEPTH,
        DeviceKind::BuzzSwarm => SWARM_DEPTH,
        DeviceKind::ProximityMine => 35.,
        DeviceKind::ConnerNet => 41.,
        DeviceKind::ClusterMine => 20.,
        DeviceKind::ClusterMineSide => return None,
        _ => 15.5,
    };
    let pose = template_pose(ship, size, placement, depth)?;
    if kind == DeviceKind::ClusterMine {
        let [left, _, right] = cluster(pose);
        if !on_mat(DeviceKind::ClusterMineSide, left) || !on_mat(DeviceKind::ClusterMineSide, right)
        {
            return None;
        }
    }
    on_mat(kind, pose).then_some(pose)
}

/// Pozycja żetonu względem końca szablonu. Kontrolę całego obrysu
/// na macie wykonuje wywołujący po uwzględnieniu geometrii żetonu.
pub(super) fn template_pose(
    ship: Pose,
    size: BaseSize,
    placement: Placement,
    depth: f64,
) -> Option<Pose> {
    template_from(ship, size, size.mm() / 2., placement, depth)
}

fn template_from(
    ship: Pose,
    size: BaseSize,
    start: f64,
    placement: Placement,
    depth: f64,
) -> Option<Pose> {
    if !placement.valid() {
        return None;
    }
    let heading = match placement.guides {
        Guides::Front => 0,
        Guides::Rear => 180_000,
        Guides::Side(Direction::Left) => -90_000,
        Guides::Side(Direction::Right) => 90_000,
    };
    let origin = Pose::new(ship.x, ship.y, ship.heading + heading);
    let geom = spec(Move::Maneuver(placement.template), size)
        .ok()?
        .template?
        .geom;
    let offset = match geom {
        TemplateGeom::Box { length, .. } => Offset {
            fwd: start + length + depth,
            ..Offset::default()
        },
        TemplateGeom::Arc {
            radius,
            angle_deg,
            curve,
            ..
        } => {
            let sign = if curve == Direction::Right { 1. } else { -1. };
            let angle = angle_deg.to_radians();
            let (sin, cos) = libm::sincos(angle);
            Offset {
                right: sign * (radius * (1. - cos) + sin * depth),
                fwd: start + radius * sin + cos * depth,
                rot: sign * angle_deg,
            }
        }
    };
    Some(apply(origin, offset))
}

/// Pozycje trzech osobnych min. W środku tablicy jest żeton przy szablonie.
pub fn cluster(center: Pose) -> [Pose; 3] {
    let side = |right| {
        apply(
            center,
            Offset {
                right,
                fwd: -1.5,
                rot: 0.,
            },
        )
    };
    [side(-43.5), center, side(43.5)]
}

/// Obrys pojedynczego żetonu w mm, przeciwnie do ruchu wskazówek zegara,
/// bez powtórzenia początkowego punktu.
pub fn outline(kind: DeviceKind, pose: Pose) -> Vec<Vec2> {
    kind.geometry().outline(pose)
}

/// Kształt jednego żetonu z prowadnicami, również do pomiaru zasięgu (RR DEVICE).
pub fn shape(kind: DeviceKind, pose: Pose) -> Shape {
    kind.geometry().shape(pose)
}

/// Zewnętrzna krawędź celu misji w mm, przeciwnie do ruchu wskazówek zegara.
pub fn objective_outline(pose: Pose) -> Vec<Vec2> {
    OBJECTIVE.outline(pose)
}

/// Znacznik celu misji z czterema prowadnicami i wcięciami z przodu oraz z tyłu.
pub fn objective_shape(pose: Pose) -> Shape {
    OBJECTIVE.shape(pose)
}

/// Styk z linią brzegową jest dozwolony. Tolerancja odpowiada testowi bazy statku.
pub fn on_mat(kind: DeviceKind, pose: Pose) -> bool {
    outline(kind, pose)
        .iter()
        .all(|p| p.x.abs().max(p.y.abs()) <= 457.2 + 1e-6)
}

/// Najmniejsza odległość krawędzi żetonu od obiektu, np. przeszkody.
pub fn distance_um(kind: DeviceKind, pose: Pose, other: &Shape) -> i64 {
    shape(kind, pose).distance_um(other)
}

/// Zasięg od żetonu (z prowadnicami) do płytki statku (bez bolców).
pub fn ship_distance_um(kind: DeviceKind, pose: Pose, ship: Pose, size: BaseSize) -> i64 {
    shape(kind, pose).ship_distance_um(ship, size)
}

/// Nałożenie obejmuje prowadnice urządzenia i statku. Sam styk nie wystarcza.
pub fn overlaps_ship(kind: DeviceKind, pose: Pose, ship: Pose, size: BaseSize) -> bool {
    shape(kind, pose).overlaps(&ship_shape(ship, size))
}

/// Kontakt z miną przy lądowaniu lub przelocie po szablonie. Mina nie blokuje
/// ruchu z akcji. Również start z miny po zużyciu bezpiecznika może ją wyzwolić.
pub fn hit_in_move(
    kind: DeviceKind,
    pose: Pose,
    start: Pose,
    size: BaseSize,
    m: Move,
    result: &MoveResult,
) -> bool {
    if !(kind.is_mine() || kind == DeviceKind::BuzzSwarm) || result.kind == MoveKind::Blocked {
        return false;
    }
    let Ok(spec) = spec(m, size) else {
        return false;
    };
    let mine = shape(kind, pose);
    mine.overlaps(&ship_shape(result.pose, size))
        || spec
            .template
            .and_then(|t| used_template(start, size, t, result.pose, result.kind))
            .is_some_and(|t| mine.overlaps(&t))
}
