//! Punktacja i zwycięstwo według XWA Scenarios oraz Squad Building Appendix 50P.
//! Odpowiednik WinConditionsRule.cs z FlyCasual (Sandrem, MIT, c5ed93ae, NOTICE).
//! Wartości, próg, moment i zasady remisu wynikają z XWA i docs/rules-notes.md.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Effects, Point, RuleError, destroyed, range_band};
use crate::geometry::{BaseSize, ObjectId, Pose, objective_shape};
use crate::state::{ActionKind, Counter, Phase, RollId, RollOutcome, RollSpec, Ship, UndoOp};
use crate::{Action, Event, GameState, PlayerId};

mod caches;
pub mod campaign;
pub mod trilogy;
pub mod yavin;
pub use caches::Caches;
pub(crate) use caches::{
    cache_action, drop_cache, forget_knowledge, jettison, settle, spend_knowledge,
};

pub const LAST_ROUND: u16 = 12;
pub const TARGET: u16 = 50;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scenario {
    #[default]
    Manual,
    ChanceEngagement,
    Assault,
    Scramble,
    AncientKnowledge,
    Salvage,
    /// Campaign for solo and online play. Never included in the XWA mission draw.
    Yavin,
    Coruscant,
    Endor,
    Trilogy(trilogy::Battle),
    Blitzwing,
}

/// Kolejność należy do protokołu, więc oba klienty i powtórka wybierają tak samo.
pub const XWA_MISSIONS: [Scenario; 5] = [
    Scenario::ChanceEngagement,
    Scenario::Assault,
    Scenario::Scramble,
    Scenario::AncientKnowledge,
    Scenario::Salvage,
];

pub(crate) fn draw_scenario(current: Scenario, stream: &mut crate::fair::RollStream) -> Scenario {
    let remaining = XWA_MISSIONS.into_iter().filter(|s| *s != current);
    let index = stream.next_index(remaining.clone().count() as u32);
    remaining
        .into_iter()
        .nth(index as usize)
        .expect("indeks z puli misji")
}

/// Poprzedni wynik pozostaje w historii rzutów, także po ręcznym wyborze.
pub(crate) fn retire_draw(state: &mut GameState) -> Option<RollId> {
    for (&id, result) in state.roll_results.iter_mut().rev() {
        if let RollOutcome::Mission { active, .. } = &mut result.outcome {
            return std::mem::take(active).then_some(id);
        }
    }
    None
}

impl Scenario {
    pub const fn target(self) -> u16 {
        if matches!(self, Self::Blitzwing) {
            25
        } else {
            TARGET
        }
    }

    pub const fn contested(self) -> u8 {
        if matches!(self, Self::Blitzwing) {
            1
        } else {
            2
        }
    }

    pub const fn objective_values(self) -> [u8; 3] {
        [0, self.contested(), 4]
    }

    /// Formats agreed before squad exchange in Hello.
    pub const fn is_preset(self) -> bool {
        self.is_campaign() || matches!(self, Self::Blitzwing)
    }

    pub const fn is_campaign(self) -> bool {
        self.is_strike() || matches!(self, Self::Trilogy(_))
    }

    /// Only these asymmetric missions have a host-only mission attack.
    pub const fn is_strike(self) -> bool {
        matches!(self, Self::Yavin | Self::Coruscant | Self::Endor)
    }

    pub const fn last_round(self) -> u16 {
        if self.is_campaign() {
            campaign::LAST_ROUND
        } else {
            LAST_ROUND
        }
    }

    fn count(self) -> usize {
        match self {
            Self::Manual | Self::Yavin | Self::Coruscant | Self::Endor | Self::Trilogy(_) => 0,
            Self::ChanceEngagement | Self::Blitzwing => 1,
            Self::Assault | Self::Salvage => 5,
            Self::Scramble | Self::AncientKnowledge => 3,
        }
    }
}

pub fn blitzwing_squads(state: &GameState) -> bool {
    PlayerId::ALL.into_iter().all(|owner| {
        let ships = state.mission.roster.values().filter(|p| p.owner == owner);
        state.player(owner).squad.as_ref().is_some_and(|s| {
            s.points == 25
                && s.points_set
                    .split_whitespace()
                    .next()
                    .is_some_and(|id| id.eq_ignore_ascii_case("XWA"))
        }) && ships.clone().count() == 2
            && ships.map(|p| u32::from(p.value)).sum::<u32>() == 25
    })
}

const CENTER: Point = Point { x: 0, y: 0 };

/// Pozycje są wspólne dla obu graczy. Kolejność rozstawienia nie zmienia się
/// po kolejnych rzutach o pierwszeństwo. Numer wpisu chroni przed starym Undo.
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Markers {
    positions: Vec<Point>,
    first: Option<PlayerId>,
    /// Numer wpisu i orientacja każdego celu poza centralnym.
    placed: Vec<(u64, i32)>,
    claims: [Option<(PlayerId, u64)>; 3],
}

impl Markers {
    fn heading(&self, index: usize) -> i32 {
        index
            .checked_sub(1)
            .and_then(|i| self.placed.get(i))
            .map_or(0, |&(_, heading)| heading)
    }

    fn poses(&self) -> impl Iterator<Item = Pose> + '_ {
        self.positions
            .iter()
            .enumerate()
            .map(|(i, p)| Pose::new(p.x, p.y, self.heading(i)))
    }

    pub(crate) fn valid(&self, scenario: Scenario, seq: u64) -> bool {
        let n = self.positions.len();
        if n > scenario.count()
            || (scenario.count() > 0 && self.positions.first() != Some(&CENTER))
            || self.placed.len() != n.saturating_sub(1)
            || (n > 1) != self.first.is_some()
            || self.placed.iter().any(|&(s, heading)| {
                s == 0 || s > seq || !(0..crate::geometry::FULL_TURN).contains(&heading)
            })
            || !self.placed.windows(2).all(|s| s[0].0 < s[1].0)
            || self
                .claims
                .iter()
                .flatten()
                .any(|&(_, s)| scenario != Scenario::Scramble || n != 3 || s == 0 || s > seq)
        {
            return false;
        }
        let Some(first) = self.first else { return true };
        self.poses()
            .enumerate()
            .skip(1)
            .all(|(i, pose)| placement(scenario, self, i, pose, placer(first, i)).is_ok())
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
    markers: &Markers,
    index: usize,
    pose: Pose,
    player: PlayerId,
) -> Result<(), RuleError> {
    let shape = objective_shape(pose);
    let (min, max) = shape.bounds();
    let own = matches!(scenario, Scenario::Assault | Scenario::Salvage) && index <= 2;
    let extent = if (player == PlayerId::Host) == own {
        -min.y
    } else {
        max.y
    };
    let distance = 457_200 - libm::round(extent * 1000.) as i64;
    if !shape.on_mat() || !matches!(range_band(distance), Some(2..=4)) {
        return Err(RuleError::SatelliteEdge);
    }
    for (i, previous) in markers.poses().take(index).enumerate() {
        let gap = shape.distance_um(&objective_shape(previous));
        if gap <= 2 * super::RANGE_BAND_UM || (i == 0 && range_band(gap) != Some(3)) {
            return Err(RuleError::SatelliteRange);
        }
    }
    Ok(())
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Award {
    seq: u64,
    points: u8,
}

impl Award {
    pub(crate) fn valid(self, seq: u64) -> bool {
        self.seq <= seq
            && (self.seq != 0 || self.points == 0)
            && matches!(self.points, 0 | 1 | 2 | 4)
    }
}

/// Identyfikator statku nie wraca do obiegu po zdjęciu. Brak na stole daje pełną wartość.
/// Tylko pierwsze zejście do połowy wymaga pamięci (np. regeneracja osłon).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Participant {
    name: String,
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
    history: BTreeMap<u16, Standings>,
    ended: Option<u64>,
    lost: [u16; 2],
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

/// Stan po rozliczeniu rundy. Przechowujemy wyłącznie statki, które dały
/// punkty, razem z flagą pełnej wartości, również po zdjęciu statku z maty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Standings {
    scores: [Score; 2],
    losses: BTreeMap<ObjectId, bool>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ShipPoints {
    pub ship: ObjectId,
    pub name: String,
    pub full: bool,
    pub points: i32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RoundScore {
    pub earned: i32,
    pub objectives: i32,
    pub deficit: i32,
    pub withheld: i32,
    pub reclaimed: i32,
    pub ships: Vec<ShipPoints>,
}

impl Mission {
    /// Różnica do poprzedniego wyniku. Statek usunięty po zdobyciu
    /// połowy punktów daje w tej rundzie tylko pozostałą część.
    pub fn round_score(&self, round: u16, player: PlayerId) -> Option<RoundScore> {
        let row = self.history.get(&round)?;
        let prev = self.history.range(..round).next_back().map(|(_, v)| v);
        let side = usize::from(player.index());
        let delta = |f: fn(Score) -> u16| {
            i32::from(f(row.scores[side])) - i32::from(prev.map_or(0, |p| f(p.scores[side])))
        };
        let ships = self
            .roster
            .iter()
            .filter_map(|(&ship, p)| {
                if p.owner == player {
                    return None;
                }
                let value = |loss: Option<&bool>| match loss {
                    Some(true) => i32::from(p.value),
                    Some(false) => i32::from(p.value / 2),
                    None => 0,
                };
                let current = row.losses.get(&ship);
                let points = value(current) - value(prev.and_then(|v| v.losses.get(&ship)));
                (points != 0).then(|| ShipPoints {
                    ship,
                    name: p.name.clone(),
                    full: current == Some(&true),
                    points,
                })
            })
            .collect();
        Some(RoundScore {
            earned: delta(Score::total),
            objectives: delta(|s| s.objectives),
            deficit: delta(|s| s.deficit),
            withheld: delta(|s| s.withheld),
            reclaimed: delta(|s| s.reclaimed),
            ships,
        })
    }

    /// Stan znaczników do renderowania. Bez wpisów logu przypisanych do
    /// punktów, roszczeń, ustawień i końca gry. Nie jest migawką do wznowienia.
    pub fn public_board(&self, present: impl Fn(ObjectId) -> bool) -> Self {
        Self {
            scenario: self.scenario,
            // Widz może dołączyć po zniszczeniu statku. Przekazujemy tylko
            // nazwy i wartości utraconych statków, bez historii punktowania.
            roster: self
                .roster
                .iter()
                .filter(|(id, _)| !present(**id))
                .map(|(&id, p)| {
                    (
                        id,
                        Participant {
                            owner: p.owner,
                            name: p.name.clone(),
                            value: p.value,
                            half: false,
                        },
                    )
                })
                .collect(),
            markers: Markers {
                positions: self
                    .satellites()
                    .iter()
                    .enumerate()
                    .map(|(i, &p)| if self.on_table(i) { p } else { CENTER })
                    .collect(),
                placed: self.markers.placed.iter().map(|&(_, a)| (0, a)).collect(),
                claims: self.markers.claims.map(|v| v.map(|(p, _)| (p, 0))),
                ..Default::default()
            },
            caches: self.caches.public_board(),
            ended: self.ended.map(|_| 0),
            ..Default::default()
        }
    }

    pub(super) fn original_objectives(&self) -> impl Iterator<Item = Pose> + '_ {
        self.markers.poses()
    }

    pub fn satellites(&self) -> &[Point] {
        self.caches.locations(&self.markers.positions)
    }

    /// Cel środkowy jest ustawiany automatycznie pod kątem 0.
    pub fn heading(&self, index: usize) -> i32 {
        self.markers.heading(index)
    }

    /// Położenie celu na macie. Holowanie i oczekiwanie na zrzut zdejmują żeton.
    pub fn objective_pose(&self, index: usize) -> Option<Pose> {
        self.on_table(index).then(|| {
            let p = self.satellites()[index];
            Pose::new(p.x, p.y, self.heading(index))
        })
    }

    /// Dopiero po zadeklarowaniu akcji. Obejmuje także dostępność ładunku
    /// oraz zdjęcie żetonu z maty na czas holowania lub zrzutu.
    pub fn action_target(&self, ship: &Ship, index: usize) -> bool {
        (matches!(self.scenario, Scenario::Scramble | Scenario::Salvage) || self.charged(index))
            && self
                .objective_pose(index)
                .is_some_and(|pose| satellite_distance(ship, pose) <= super::RANGE_BAND_UM)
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
        if scenario.count() > 0 {
            self.markers.positions.push(CENTER);
        }
        UndoOp::Scenario { from, markers }
    }

    pub fn finished(&self) -> bool {
        self.ended.is_some()
    }

    pub fn half_points(&self, ship: ObjectId) -> bool {
        self.roster.get(&ship).is_some_and(|p| p.half)
    }

    pub(crate) fn set_half_points(&mut self, ship: ObjectId, value: bool) -> bool {
        let Some(p) = self.roster.get_mut(&ship) else {
            return false;
        };
        p.half = value;
        true
    }

    pub fn objectives(&self, round: u16, player: PlayerId) -> u8 {
        self.rounds
            .get(usize::from(round.wrapping_sub(1)))
            .map_or(0, |row| row[usize::from(player.index())].points)
    }

    pub(crate) fn register(&mut self, ship: ObjectId, owner: PlayerId, value: u16, name: &str) {
        self.roster.insert(
            ship,
            Participant {
                name: name.to_owned(),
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
            && (!self.scenario.is_campaign() || state.obstacles.tokens.is_empty())
            && (state.phase == Phase::Setup || self.ready())
            && self.roster.iter().all(|(&id, p)| {
                id > 0
                    && id < state.next_id
                    && p.name.len() <= crate::action::MAX_NAME_LEN
                    && state.player(p.owner).squad.is_some()
                    && state.squad_ship(id).is_none_or(|s| {
                        s.owner == p.owner && s.card.as_ref().is_some_and(|c| c.points == p.value)
                    })
            })
            && state
                .ships
                .iter()
                .all(|(id, s)| s.card.is_none() || self.roster.contains_key(id))
            && self.history.iter().all(|(&round, row)| {
                (1..=LAST_ROUND).contains(&round)
                    && (round < state.round || (round == state.round && state.phase == Phase::End))
                    && row.losses.keys().all(|ship| self.roster.contains_key(ship))
            })
            && self.rounds.iter().enumerate().all(|(i, row)| {
                let active = i > 0
                    && (i + 1 < usize::from(state.round)
                        || (i + 1 == usize::from(state.round) && state.phase == Phase::End));
                if !active {
                    return *row == [Award::default(); 2];
                }
                row.iter().all(|a| {
                    a.valid(state.seq) && self.scenario.objective_values().contains(&a.points)
                }) && !(row[0].points == 4 && row[1].points == 4)
            })
            && PlayerId::ALL
                .into_iter()
                .all(|p| score(state, p).total() == state.player(p).score)
            && self
                .ended
                .is_none_or(|seq| seq > 0 && seq <= state.seq && result(state).is_some())
    }
}

/// Wystawione statki zdjęte z gry (zniszczone lub poza matą). Zadokowany
/// statek i pilot czekający na rozliczenie zniszczenia nadal są w eskadrze.
pub fn lost_ships(
    state: &GameState,
    owner: PlayerId,
) -> impl Iterator<Item = (ObjectId, &str, u16)> {
    state.mission.roster.iter().filter_map(move |(&id, p)| {
        (p.owner == owner && state.squad_ship(id).is_none()).then_some((
            id,
            p.name.as_str(),
            p.value,
        ))
    })
}

fn alive_for_score(state: &GameState, id: ObjectId) -> bool {
    state.squad_ship(id).is_some_and(|ship| {
        state.phase == Phase::Setup || !destroyed(ship) || super::tel::unresolved(state, id)
    })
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
        let alive = alive_for_score(state, id);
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
        s.deficit = state.mission.scenario.target().saturating_sub(total);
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

/// The end sequence identifies the terminal entry, even after post-game chat.
pub fn conceded(state: &GameState) -> Option<PlayerId> {
    let seq = state.mission.ended?;
    PlayerId::ALL.into_iter().find(|&player| {
        state.player(player).undo.last().is_some_and(|entry| {
            entry.seq == seq && matches!(entry.ops.as_slice(), [UndoOp::Conceded])
        })
    })
}

pub(crate) fn concede(state: &mut GameState, actor: PlayerId) -> Event {
    state.mission.ended = Some(state.seq);
    let scores = PlayerId::ALL.map(|p| score(state, p).total());
    for (player, score) in state.players.iter_mut().zip(scores) {
        player.score = score;
    }
    Event::GameEnded {
        winner: Some(actor.opponent()),
        scores,
    }
}

pub fn result(state: &GameState) -> Option<ResultOfGame> {
    if let Some(player) = conceded(state) {
        return Some(ResultOfGame::Won(player.opponent()));
    }
    result_at_end(state, state.mission.finished())
}

pub fn timed_result(state: &GameState) -> Option<ResultOfGame> {
    if state.mission.scenario.is_campaign() {
        return None;
    }
    result_at_end(state, true)
}

fn result_at_end(state: &GameState, timed: bool) -> Option<ResultOfGame> {
    use PlayerId::*;
    use ResultOfGame::*;
    let scenario = state.mission.scenario;
    if scenario.is_strike() {
        return campaign::result(state);
    }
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
        _ if !timed
            && state.round < scenario.last_round()
            && (scenario.is_campaign()
                || a.total().max(b.total()) < scenario.target()
                || a.total() == b.total()) =>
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
        Action::RollCommit {
            spec: RollSpec::ProtonShot { ship, focus },
            ..
        } => {
            if actor != PlayerId::Host {
                return Err(RuleError::HostOnly);
            }
            yavin::check_shot(state, *ship, *focus)
        }
        Action::RollCommit {
            spec: RollSpec::MissionStrike { ship, focus },
            ..
        } => {
            if actor != PlayerId::Host {
                return Err(RuleError::HostOnly);
            }
            campaign::check_strike(state, *ship, *focus).map(drop)
        }
        Action::RollCommit {
            spec: RollSpec::Mission,
            ..
        } => {
            if actor != PlayerId::Host {
                return Err(RuleError::HostOnly);
            }
            if state.phase != Phase::Setup {
                return Err(RuleError::WrongPhase);
            }
            if state.first_player.is_some()
                || state.first_player_roll().is_some()
                || state.obstacles.started()
                || !state.mission.markers.placed.is_empty()
            {
                return Err(RuleError::FirstPlayerDecided);
            }
            Ok(())
        }
        Action::SetScenario { .. } if state.phase != Phase::Setup => Err(RuleError::WrongPhase),
        Action::SetScenario { .. } if actor != PlayerId::Host => Err(RuleError::HostOnly),
        Action::SetScenario {
            scenario: Scenario::Blitzwing,
        } if !blitzwing_squads(state) => Err(RuleError::BlitzwingSquads),
        Action::SetPhase { phase, .. } if *phase != Phase::Setup && !state.mission.ready() => {
            Err(RuleError::PlaceObjectives)
        }
        Action::RollCommit {
            spec: crate::state::RollSpec::FirstPlayer,
            ..
        } if state.phase == Phase::Setup && state.mission.markers.first.is_some() => {
            Err(RuleError::FirstPlayerDecided)
        }
        Action::PlaceSatellite { center, heading } => {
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
                &state.mission.markers,
                state.mission.markers.positions.len(),
                Pose::new(center.x, center.y, *heading),
                actor,
            )
        }
        Action::Scramble { ship, satellite } => {
            let err = RuleError::ScrambleDenied;
            let Some(s) = state.ship(*ship) else {
                return Err(err);
            };
            if state.mission.scenario != Scenario::Scramble
                || s.owner != actor
                || !action_step(state, *ship)
                || usize::from(*satellite) >= state.mission.satellites().len()
            {
                return Err(err);
            }
            // Jeżeli w zasięgu jest inny cel, wybór nielegalnego celu wymaga poprawy.
            // Brak jakiegokolwiek celu oznacza nieudaną próbę, która zużyje akcję.
            let in_range = |index| state.mission.action_target(s, index);
            if !in_range(usize::from(*satellite))
                && (0..state.mission.satellites().len()).any(in_range)
            {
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

fn action_step(state: &GameState, ship: ObjectId) -> bool {
    state.round >= 2
        && super::activation::open(state, ship)
        && !state.abilities.busy()
        && state.pending.is_empty()
}

/// Uprawnienie do zadeklarowania próby. Nie badamy zasięgu ani tego, czy
/// pozostał na stole dostępny cel. Niepowodzenie także zużywa akcję.
pub fn can_attempt_action(state: &GameState, ship: ObjectId) -> bool {
    let m = &state.mission;
    let kind = match m.scenario {
        Scenario::Scramble => ActionKind::Scramble,
        Scenario::AncientKnowledge if !m.knows(ship) => ActionKind::Transmit,
        Scenario::Salvage if m.towing(ship).is_none() => ActionKind::Tow,
        _ => return false,
    };
    action_step(state, ship)
        && m.ready()
        && !m.finished()
        && m.dropping().is_none()
        && m.must_forget().is_none()
        && state.attack.is_none()
        && state.rolls.is_empty()
        && state
            .ship(ship)
            .is_some_and(|s| !destroyed(s) && validate_white(state, ship, s, kind).is_ok())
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

pub(crate) fn place(
    state: &mut GameState,
    center: Point,
    heading: i32,
    actor: PlayerId,
) -> (Event, UndoOp) {
    let m = &mut state.mission.markers;
    let index = m.positions.len() as u8;
    m.first.get_or_insert(actor);
    m.positions.push(center);
    m.placed.push((state.seq, heading));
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
    let failed = !state
        .mission
        .action_target(&state.ships[&ship], usize::from(satellite));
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
pub fn satellite_distance(ship: &Ship, pose: Pose) -> i64 {
    objective_shape(pose).ship_distance_um(ship.pose, ship.size)
}

pub(crate) fn start_end(state: &mut GameState, fx: &mut Effects) {
    let scenario = state.mission.scenario;
    if !(2..=scenario.last_round()).contains(&state.round) || scenario == Scenario::Manual {
        return;
    }
    if let Scenario::Trilogy(battle) = scenario {
        let count = battle.control(state);
        award_control(state, fx, count);
        return;
    }
    if scenario.is_strike() {
        if state.mission.scenario == Scenario::Yavin {
            yavin::batteries(state, fx);
        }
        return;
    }
    let mut count = state.mission.cache_counts(state);
    for (i, p) in state.mission.satellites().iter().enumerate() {
        let pose = Pose::new(p.x, p.y, state.mission.heading(i));
        match state.mission.scenario {
            Scenario::Manual
            | Scenario::Yavin
            | Scenario::Endor
            | Scenario::Coruscant
            | Scenario::Trilogy(_) => {
                unreachable!()
            }
            Scenario::Salvage | Scenario::AncientKnowledge => break,
            Scenario::ChanceEngagement | Scenario::Blitzwing => {
                let target = objective_shape(pose);
                for s in state.ships.values().filter(|s| !destroyed(s)) {
                    if target.ship_distance_um(s.pose, s.size) <= 2 * super::RANGE_BAND_UM {
                        count[usize::from(s.owner.index())] = 1;
                    }
                }
            }
            Scenario::Assault => {
                let target = objective_shape(pose);
                let mut weights = [0usize; 2];
                for s in state.ships.values().filter(|s| !destroyed(s)) {
                    if target.ship_distance_um(s.pose, s.size) <= super::RANGE_BAND_UM {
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
    award_control(state, fx, count);
    caches::after_scoring(state, fx);
}

fn award_control(state: &mut GameState, fx: &mut Effects, count: [u8; 2]) {
    for p in PlayerId::ALL {
        let own = count[usize::from(p.index())];
        if own > 0 {
            let points = if own > count[usize::from(p.opponent().index())] {
                4
            } else {
                state.mission.scenario.contested()
            };
            let (ev, op) = award(state, p, points);
            fx.events.push(ev);
            fx.ops.push(op);
        }
    }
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
    let scores = PlayerId::ALL.map(|p| score(state, p));
    for (p, score) in state.players.iter_mut().zip(scores) {
        p.score = score.total();
    }
    // Projekcja po efektach i po Undo. Wyjście wstecz z End usuwa podsumowanie,
    // a ponowne rozliczenie tej samej rundy zastępuje cały jej wiersz.
    state
        .mission
        .history
        .retain(|&round, _| round < state.round);
    if state.phase == Phase::End && (1..=LAST_ROUND).contains(&state.round) {
        let losses = state
            .mission
            .roster
            .iter()
            .filter_map(|(&id, p)| {
                let full = !alive_for_score(state, id);
                (full || p.half).then_some((id, full))
            })
            .collect();
        state
            .mission
            .history
            .insert(state.round, Standings { scores, losses });
    }
}

pub(crate) fn end(state: &mut GameState, result: ResultOfGame, mut pre: Effects) -> Effects {
    end_at(state, result, state.seq, &mut pre);
    pre
}

fn end_at(state: &mut GameState, result: ResultOfGame, seq: u64, pre: &mut Effects) {
    super::ability::equipment::restore(state, pre);
    state.mission.ended = Some(seq);
    pre.ops.insert(0, UndoOp::GameEnded { seq });
    pre.events.push(Event::GameEnded {
        winner: result.winner(),
        scores: PlayerId::ALL.map(|p| score(state, p).total()),
    });
}

pub(crate) fn undo(state: &mut GameState, op: &UndoOp) -> Option<()> {
    match op {
        UndoOp::MissionOverride { roll } => {
            let RollOutcome::Mission { active, .. } =
                &mut state.roll_results.get_mut(roll)?.outcome
            else {
                return None;
            };
            *active = true;
        }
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
            if m.placed.last()?.0 != *seq || usize::from(*index) != m.placed.len() {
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
