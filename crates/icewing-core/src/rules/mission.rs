//! Punktacja i zwycięstwo według XWA Scenarios oraz Squad Building Appendix 50P.
//! Odpowiednik WinConditionsRule.cs z FlyCasual (Sandrem, MIT, c5ed93ae, NOTICE).
//! Wartości, próg, moment i zasady remisu wynikają z XWA i docs/rules-notes.md.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Effects, Point, RuleError, destroyed, point_range, range_band};
use crate::geometry::{BaseSize, ObjectId, Vec2};
use crate::state::{ActionKind, Counter, Phase, Ship, UndoOp};
use crate::{Action, Event, GameState, PlayerId};

mod caches;
pub use caches::Caches;
pub(crate) use caches::{
    cache_action, drop_cache, forget_knowledge, jettison, settle, spend_knowledge,
};

pub const LAST_ROUND: u16 = 12;
pub const TARGET: u16 = 50;
/// Średnica 36 mm (Dim.mm_baseSize.objective w module stołu).
pub const SATELLITE_RADIUS_MM: f64 = 18.0;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scenario {
    #[default]
    Manual,
    ChanceEngagement,
    Assault,
    Scramble,
    AncientKnowledge,
    Salvage,
}

impl Scenario {
    fn count(self) -> usize {
        match self {
            Self::Manual => 0,
            Self::ChanceEngagement => 1,
            Self::Assault | Self::Salvage => 5,
            Self::Scramble | Self::AncientKnowledge => 3,
        }
    }
}

const CENTER: Point = Point { x: 0, y: 0 };

/// Pozycje są wspólne dla obu graczy. Kolejność rozstawienia nie zmienia się
/// po kolejnych rzutach o pierwszeństwo. Numer wpisu chroni przed starym Undo.
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Markers {
    positions: Vec<Point>,
    first: Option<PlayerId>,
    placed: Vec<u64>,
    claims: [Option<(PlayerId, u64)>; 3],
}

impl Markers {
    pub(crate) fn valid(&self, scenario: Scenario, seq: u64) -> bool {
        let n = self.positions.len();
        if n > scenario.count()
            || (scenario != Scenario::Manual && self.positions.first() != Some(&CENTER))
            || self.placed.len() != n.saturating_sub(1)
            || (n > 1) != self.first.is_some()
            || self.placed.iter().any(|&s| s == 0 || s > seq)
            || !self.placed.windows(2).all(|s| s[0] < s[1])
            || self
                .claims
                .iter()
                .flatten()
                .any(|&(_, s)| scenario != Scenario::Scramble || n != 3 || s == 0 || s > seq)
        {
            return false;
        }
        let Some(first) = self.first else { return true };
        (1..n).all(|i| {
            placement(
                scenario,
                &self.positions[..i],
                self.positions[i],
                placer(first, i),
            )
            .is_ok()
        })
    }
}

fn placer(first: PlayerId, index: usize) -> PlayerId {
    if index % 2 == 1 {
        first
    } else {
        first.opponent()
    }
}

pub fn placing(state: &GameState) -> Option<PlayerId> {
    if state.phase != Phase::Setup || state.mission.ready() {
        return None;
    }
    let m = &state.mission.markers;
    Some(placer(m.first.or(state.first_player)?, m.positions.len()))
}

fn placement(
    scenario: Scenario,
    positions: &[Point],
    center: Point,
    player: PlayerId,
) -> Result<(), RuleError> {
    // Odległość mierzymy od krawędzi żetonów, nie od ich środków.
    let radius = (SATELLITE_RADIUS_MM * 1000.) as i64;
    let edge = |coord: i32| 457_200 - i64::from(coord).abs() - radius;
    let own = matches!(scenario, Scenario::Assault | Scenario::Salvage) && positions.len() <= 2;
    let side = if (player == PlayerId::Host) == own {
        -1
    } else {
        1
    };
    let distance = 457_200 - radius - side * i64::from(center.y);
    if edge(center.x) < 0 || edge(center.y) < 0 || !matches!(range_band(distance), Some(2..=4)) {
        return Err(RuleError::SatelliteEdge);
    }
    let gap = |p| point_range(p, center).0 - 2 * radius;
    if range_band(gap(CENTER)) != Some(3)
        || positions
            .iter()
            .skip(1)
            .any(|&p| gap(p) <= 2 * super::RANGE_BAND_UM)
    {
        return Err(RuleError::SatelliteRange);
    }
    Ok(())
}

fn mm(point: Point) -> Vec2 {
    Vec2::new(f64::from(point.x) / 1000., f64::from(point.y) / 1000.)
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Award {
    seq: u64,
    points: u8,
}

impl Award {
    pub(crate) fn valid(self, seq: u64) -> bool {
        self.seq <= seq && (self.seq != 0 || self.points == 0) && matches!(self.points, 0 | 2 | 4)
    }
}

/// Identyfikator statku nie wraca do obiegu po zdjęciu. Brak na stole daje pełną wartość.
/// Tylko pierwsze zejście do połowy wymaga pamięci (np. regeneracja osłon).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Participant {
    owner: PlayerId,
    value: u16,
    half: bool,
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mission {
    pub scenario: Scenario,
    markers: Markers,
    caches: Caches,
    roster: BTreeMap<ObjectId, Participant>,
    rounds: [[Award; 2]; LAST_ROUND as usize],
    ended: Option<u64>,
    lost: [u16; 2],
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Score {
    pub destroyed: u16,
    pub half: u16,
    pub objectives: u16,
    pub deficit: u16,
    pub remaining: u16,
    pub withheld: u16,
    pub reclaimed: u16,
}

impl Score {
    pub fn total(self) -> u16 {
        self.destroyed
            .saturating_add(self.half)
            .saturating_add(self.objectives)
            .saturating_add(self.deficit)
            .saturating_sub(self.withheld)
            .saturating_add(self.reclaimed)
    }
}

impl Mission {
    pub(super) fn original_objectives(&self) -> &[Point] {
        &self.markers.positions
    }

    pub fn satellites(&self) -> &[Point] {
        self.caches.locations(&self.markers.positions)
    }

    pub fn control(&self, index: usize) -> Option<PlayerId> {
        self.markers
            .claims
            .get(index)
            .copied()
            .flatten()
            .map(|(p, _)| p)
    }

    pub fn ready(&self) -> bool {
        self.satellites().len() == self.scenario.count()
    }

    pub(crate) fn select(&mut self, scenario: Scenario) -> UndoOp {
        let markers = std::mem::take(&mut self.markers);
        let from = std::mem::replace(&mut self.scenario, scenario);
        if scenario != Scenario::Manual {
            self.markers.positions.push(CENTER);
        }
        UndoOp::Scenario { from, markers }
    }

    pub fn finished(&self) -> bool {
        self.ended.is_some()
    }

    pub fn objectives(&self, round: u16, player: PlayerId) -> u8 {
        self.rounds
            .get(usize::from(round.wrapping_sub(1)))
            .map_or(0, |row| row[usize::from(player.index())].points)
    }

    pub(crate) fn register(&mut self, ship: ObjectId, owner: PlayerId, value: u16) {
        self.roster.insert(
            ship,
            Participant {
                owner,
                value,
                half: false,
            },
        );
    }

    pub(crate) fn forget(&mut self, ships: &[ObjectId]) {
        for ship in ships {
            self.roster.remove(ship);
        }
    }

    pub(crate) fn registered(&self, ship: ObjectId) -> bool {
        self.roster.contains_key(&ship)
    }

    pub(crate) fn roster_size(&self) -> usize {
        self.roster.len()
    }

    pub(crate) fn valid(&self, state: &GameState) -> bool {
        self.markers.valid(self.scenario, state.seq)
            && self.caches_valid(state)
            && (state.phase == Phase::Setup || self.ready())
            && self.roster.iter().all(|(&id, p)| {
                id > 0
                    && id < state.next_id
                    && state.player(p.owner).squad.is_some()
                    && state.squad_ship(id).is_none_or(|s| {
                        s.owner == p.owner && s.card.as_ref().is_some_and(|c| c.points == p.value)
                    })
            })
            && state
                .ships
                .iter()
                .all(|(id, s)| s.card.is_none() || self.roster.contains_key(id))
            && self.rounds.iter().enumerate().all(|(i, row)| {
                let active = i > 0
                    && (i + 1 < usize::from(state.round)
                        || (i + 1 == usize::from(state.round) && state.phase == Phase::End));
                if !active {
                    return *row == [Award::default(); 2];
                }
                row.iter().all(|a| a.valid(state.seq))
                    && !(row[0].points == 4 && row[1].points == 4)
            })
            && PlayerId::ALL
                .into_iter()
                .all(|p| score(state, p).total() == state.player(p).score)
            && self
                .ended
                .is_none_or(|seq| seq > 0 && seq <= state.seq && result(state).is_some())
    }
}

/// Zestawienie dla gracza. Koszt liczymy z kart, a nie z deklarowanej sumy XWS.
pub fn score(state: &GameState, player: PlayerId) -> Score {
    let mut total = 0u16;
    let mut s = Score {
        withheld: state.mission.lost[usize::from(player.index())],
        reclaimed: if state.mission.finished() {
            card_points(state, player)
        } else {
            0
        },
        ..Score::default()
    };
    for (&id, p) in &state.mission.roster {
        let alive = state.squad_ship(id).is_some_and(|ship| {
            state.phase == Phase::Setup || !destroyed(ship) || super::tel::unresolved(state, id)
        });
        if p.owner == player {
            s.remaining = s.remaining.saturating_add(u16::from(alive));
            continue;
        }
        total = total.saturating_add(p.value);
        if !alive {
            s.destroyed = s.destroyed.saturating_add(p.value);
        } else if p.half {
            s.half = s.half.saturating_add(p.value / 2);
        }
    }
    if total > 0
        && s.destroyed == total
        && state
            .mission
            .roster
            .iter()
            .all(|(&id, p)| p.owner == player || state.squad_ship(id).is_none_or(destroyed))
    {
        s.deficit = TARGET.saturating_sub(total);
    }
    s.objectives = state
        .mission
        .rounds
        .iter()
        .map(|r| u16::from(r[usize::from(player.index())].points))
        .sum();
    s
}

/// Brak wyniku, remis lub zwycięzca. Zwycięstwo przez eliminację ma pierwszeństwo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultOfGame {
    Won(PlayerId),
    Draw,
}

impl ResultOfGame {
    pub fn winner(self) -> Option<PlayerId> {
        match self {
            Self::Won(p) => Some(p),
            Self::Draw => None,
        }
    }
}

/// Trials of the Darksaber. Punkty schodzą z bieżącego wyniku natychmiast,
/// a wracają dopiero do wyniku końcowego aktualnego posiadacza karty.
fn card_points(state: &GameState, owner: PlayerId) -> u16 {
    state
        .ships
        .values()
        .chain(state.reserve.ships().map(|(_, ship)| ship))
        .filter(|s| s.owner == owner)
        .flat_map(|s| &s.conditions)
        .fold(0u16, |n, c| n.saturating_add(c.mission_points))
}

pub(crate) fn take_point(state: &mut GameState, owner: PlayerId, fx: &mut Effects) -> bool {
    let player = owner.opponent();
    if score(state, player).total() <= score(state, owner).total() {
        return false;
    }
    let lost = &mut state.mission.lost[usize::from(player.index())];
    let before = *lost;
    *lost = before.saturating_add(1);
    fx.ops.push(UndoOp::MissionPoint {
        player,
        before,
        after: *lost,
    });
    true
}

pub fn result(state: &GameState) -> Option<ResultOfGame> {
    use PlayerId::*;
    use ResultOfGame::*;
    if state.phase != Phase::End || state.players.iter().any(|p| p.squad.is_none()) {
        return None;
    }
    let [mut a, mut b] = PlayerId::ALL.map(|p| score(state, p));
    // Sprawdzenie progu zakończenia ma być identyczne także po zapisaniu wyniku.
    a.reclaimed = 0;
    b.reclaimed = 0;
    match (a.remaining, b.remaining) {
        (0, 0) => Some(Draw),
        (0, _) => Some(Won(Guest)),
        (_, 0) => Some(Won(Host)),
        _ if state.round < LAST_ROUND
            && (a.total().max(b.total()) < TARGET || a.total() == b.total()) =>
        {
            None
        }
        _ => match a
            .total()
            .saturating_add(card_points(state, Host))
            .cmp(&b.total().saturating_add(card_points(state, Guest)))
        {
            std::cmp::Ordering::Equal => Some(Draw),
            std::cmp::Ordering::Greater => Some(Won(Host)),
            std::cmp::Ordering::Less => Some(Won(Guest)),
        },
    }
}

pub(super) fn validate(
    state: &GameState,
    actor: PlayerId,
    action: &Action,
) -> Result<(), RuleError> {
    if let Some(seq) = state.mission.ended {
        return match action {
            Action::Chat { .. } => Ok(()),
            Action::Undo
                if state
                    .player(actor)
                    .undo
                    .last()
                    .is_some_and(|e| e.seq == seq) =>
            {
                Ok(())
            }
            _ => Err(RuleError::GameOver),
        };
    }
    caches::validate(state, actor, action)?;
    match action {
        Action::SetScenario { .. } if state.phase != Phase::Setup => Err(RuleError::WrongPhase),
        Action::SetScenario { .. } if actor != PlayerId::Host => Err(RuleError::HostOnly),
        Action::SetPhase { phase, .. } if *phase != Phase::Setup && !state.mission.ready() => {
            Err(RuleError::PlaceObjectives)
        }
        Action::RollCommit {
            spec: crate::state::RollSpec::FirstPlayer,
            ..
        } if state.phase == Phase::Setup && state.mission.markers.first.is_some() => {
            Err(RuleError::FirstPlayerDecided)
        }
        Action::PlaceSatellite { center } => {
            if state.phase != Phase::Setup || state.mission.ready() {
                return Err(RuleError::WrongPhase);
            }
            if state.first_player_roll().is_some() || placing(state).is_none() {
                return Err(RuleError::FirstPlayerMissing);
            }
            if placing(state) != Some(actor) {
                return Err(RuleError::SatelliteTurn);
            }
            placement(
                state.mission.scenario,
                state.mission.satellites(),
                *center,
                actor,
            )
        }
        Action::Scramble { ship, satellite } => {
            let err = RuleError::ScrambleDenied;
            let Some(s) = state.ship(*ship) else {
                return Err(err);
            };
            if state.mission.scenario != Scenario::Scramble
                || state.round < 2
                || s.owner != actor
                || !super::activation::open(state, *ship)
                || state.abilities.busy()
                || !state.pending.is_empty()
                || usize::from(*satellite) >= state.mission.satellites().len()
            {
                return Err(err);
            }
            // Jeżeli w zasięgu jest inny cel, wybór nielegalnego celu wymaga poprawy.
            // Brak jakiegokolwiek celu oznacza nieudaną próbę, która zużyje akcję.
            let positions = state.mission.satellites();
            let in_range = |&pos: &Point| satellite_distance(s, mm(pos)) <= super::RANGE_BAND_UM;
            if !in_range(&positions[usize::from(*satellite)]) && positions.iter().any(in_range) {
                return Err(err);
            }
            validate_white(state, *ship, s, ActionKind::Scramble)
        }
        Action::SetObjectives { points } => {
            if state.phase != Phase::End || !(2..=LAST_ROUND).contains(&state.round) {
                return Err(RuleError::WrongPhase);
            }
            if state.mission.scenario != Scenario::Manual
                || !matches!(points, 0 | 2 | 4)
                || (*points == 4 && state.mission.objectives(state.round, actor.opponent()) == 4)
            {
                return Err(RuleError::InvalidObjectives);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn validate_white(
    state: &GameState,
    ship: ObjectId,
    s: &Ship,
    kind: ActionKind,
) -> Result<(), RuleError> {
    if super::actions::stress_blocks(state, ship, s, kind, crate::squad::Difficulty::White) {
        return Err(RuleError::Stressed { ship });
    }
    if s.ion_maneuver || super::ionized(s) {
        return Err(RuleError::Ionized { ship });
    }
    if super::crit_active(s, crate::state::DamageKind::DamagedSensorArray) {
        return Err(RuleError::SensorsDamaged { ship });
    }
    if s.actions.contains(&kind) {
        return Err(RuleError::ActionRepeated { ship });
    }
    Ok(())
}

pub(crate) fn place(state: &mut GameState, center: Point, actor: PlayerId) -> (Event, UndoOp) {
    let m = &mut state.mission.markers;
    let index = m.positions.len() as u8;
    m.first.get_or_insert(actor);
    m.positions.push(center);
    m.placed.push(state.seq);
    (
        Event::SatellitePlaced { index, center },
        UndoOp::SatellitePlaced {
            index,
            seq: state.seq,
        },
    )
}

pub(crate) fn scramble(
    state: &mut GameState,
    ship: ObjectId,
    satellite: u8,
    actor: PlayerId,
) -> Effects {
    let kind = ActionKind::Scramble;
    let target = mm(state.mission.satellites()[usize::from(satellite)]);
    let failed = satellite_distance(&state.ships[&ship], target) > super::RANGE_BAND_UM;
    state
        .ships
        .get_mut(&ship)
        .expect("zweryfikowany statek")
        .actions
        .insert(kind);
    if failed {
        return Effects {
            events: vec![Event::ScrambleFailed { ship }],
            ops: vec![UndoOp::ActionPerformed { ship, kind }],
        };
    }
    let before = state.mission.markers.claims[usize::from(satellite)].replace((actor, state.seq));
    Effects {
        events: vec![Event::Scrambled { ship, satellite }],
        ops: vec![
            UndoOp::Scrambled {
                satellite,
                before,
                seq: state.seq,
            },
            UndoOp::ActionPerformed { ship, kind },
        ],
    }
}

/// Odległość od obróconej podstawki do obwodu znacznika, w mikrometrach.
pub fn satellite_distance(ship: &Ship, center: Vec2) -> i64 {
    base_distance(ship.pose, ship.size, center)
}

fn base_distance(pose: crate::geometry::Pose, size: BaseSize, center: Vec2) -> i64 {
    let local = pose.frame().to_local(center);
    let half = size.mm() / 2.0;
    let dx = (local.x.abs() - half).max(0.0);
    let dy = (local.y.abs() - half).max(0.0);
    libm::round((libm::sqrt(dx * dx + dy * dy) - SATELLITE_RADIUS_MM).max(0.0) * 1000.0) as i64
}

pub(crate) fn start_end(state: &mut GameState, fx: &mut Effects) {
    if !(2..=LAST_ROUND).contains(&state.round) || state.mission.scenario == Scenario::Manual {
        return;
    }
    let mut count = state.mission.cache_counts(state);
    for (i, &pos) in state.mission.satellites().iter().enumerate() {
        match state.mission.scenario {
            Scenario::Manual => unreachable!(),
            Scenario::Salvage | Scenario::AncientKnowledge => break,
            Scenario::ChanceEngagement => {
                for s in state.ships.values().filter(|s| !destroyed(s)) {
                    if satellite_distance(s, mm(pos)) <= 2 * super::RANGE_BAND_UM {
                        count[usize::from(s.owner.index())] = 1;
                    }
                }
            }
            Scenario::Assault => {
                let mut weights = [0usize; 2];
                for s in state.ships.values().filter(|s| !destroyed(s)) {
                    if satellite_distance(s, mm(pos)) <= super::RANGE_BAND_UM {
                        weights[usize::from(s.owner.index())] +=
                            if s.size == BaseSize::Small { 1 } else { 2 };
                    }
                }
                if weights[0] != weights[1] {
                    count[usize::from(weights[1] > weights[0])] += 1;
                }
            }
            Scenario::Scramble => {
                if let Some(p) = state.mission.control(i) {
                    count[usize::from(p.index())] += 1;
                }
            }
        }
    }
    for p in PlayerId::ALL {
        let own = count[usize::from(p.index())];
        if own > 0 {
            let points = if own > count[usize::from(p.opponent().index())] {
                4
            } else {
                2
            };
            let (ev, op) = award(state, p, points);
            fx.events.push(ev);
            fx.ops.push(op);
        }
    }
    caches::after_scoring(state, fx);
}

pub(crate) fn award(state: &mut GameState, player: PlayerId, points: u8) -> (Event, UndoOp) {
    let round = state.round;
    let slot = &mut state.mission.rounds[usize::from(round - 1)][usize::from(player.index())];
    let after = Award {
        seq: state.seq,
        points,
    };
    let before = std::mem::replace(slot, after);
    (
        Event::ObjectivesScored {
            player,
            round,
            points,
        },
        UndoOp::Objectives {
            round,
            player,
            before,
            after,
        },
    )
}

pub(crate) fn update(state: &mut GameState, ops: &mut Vec<UndoOp>) {
    if state.phase != Phase::Setup {
        for (&id, p) in &mut state.mission.roster {
            if p.half {
                continue;
            }
            let Some(ship) = state.ships.get(&id).or_else(|| state.reserve.ship(id)) else {
                continue;
            };
            let Some(c) = &ship.card else { continue };
            let left =
                u32::from(ship.counter(Counter::Hull)) + u32::from(ship.counter(Counter::Shields));
            if left * 2 <= u32::from(c.hull) + u32::from(c.shields) {
                p.half = true;
                ops.push(UndoOp::HalfPoints { ship: id });
            }
        }
    }
    for p in PlayerId::ALL {
        state.players[usize::from(p.index())].score = score(state, p).total();
    }
}

pub(crate) fn end(state: &mut GameState, result: ResultOfGame, mut pre: Effects) -> Effects {
    super::ability::equipment::restore(state, &mut pre);
    state.mission.ended = Some(state.seq);
    pre.ops.insert(0, UndoOp::GameEnded { seq: state.seq });
    pre.events.push(Event::GameEnded {
        winner: result.winner(),
        scores: PlayerId::ALL.map(|p| score(state, p).total()),
    });
    pre
}

pub(crate) fn undo(state: &mut GameState, op: &UndoOp) -> Option<()> {
    match op {
        UndoOp::MissionPoint {
            player,
            before,
            after,
        } if state.mission.lost[usize::from(player.index())] == *after => {
            state.mission.lost[usize::from(player.index())] = *before;
        }
        UndoOp::Caches { before, after } if state.mission.caches == **after => {
            state.mission.caches = *before.clone()
        }
        UndoOp::Scenario { from, markers }
            if state.phase == Phase::Setup && state.mission.markers.placed.is_empty() =>
        {
            state.mission.scenario = *from;
            state.mission.markers = markers.clone();
        }
        UndoOp::SatellitePlaced { index, seq } if state.phase == Phase::Setup => {
            let m = &mut state.mission.markers;
            if m.placed.last() != Some(seq) || usize::from(*index) != m.placed.len() {
                return None;
            }
            m.positions.pop();
            m.placed.pop();
            if m.placed.is_empty() {
                m.first = None;
            }
        }
        UndoOp::Scrambled {
            satellite,
            before,
            seq,
        } => {
            let claim = state
                .mission
                .markers
                .claims
                .get_mut(usize::from(*satellite))?;
            if claim.is_none_or(|(_, s)| s != *seq) {
                return None;
            }
            *claim = *before;
        }
        UndoOp::GameEnded { seq } if state.mission.ended == Some(*seq) => {
            state.mission.ended = None
        }
        UndoOp::HalfPoints { ship } => state.mission.roster.get_mut(ship)?.half = false,
        UndoOp::Objectives {
            round,
            player,
            before,
            after,
        } if state.phase == Phase::End && state.round == *round => {
            if before.points == 4 && state.mission.objectives(*round, player.opponent()) == 4 {
                return None;
            }
            let slot = state
                .mission
                .rounds
                .get_mut(usize::from(round.checked_sub(1)?))?
                .get_mut(usize::from(player.index()))?;
            if *slot != *after {
                return None;
            }
            *slot = *before;
        }
        _ => return None,
    }
    Some(())
}

pub(crate) fn clear_round(state: &mut GameState) {
    if let Some(row) = state
        .mission
        .rounds
        .get_mut(usize::from(state.round.wrapping_sub(1)))
    {
        *row = Default::default();
    }
}
