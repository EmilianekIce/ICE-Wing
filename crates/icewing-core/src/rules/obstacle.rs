//! Rozstawienie według RR SETUP, XWA 50P i XWA Scenarios (docs/rules-notes.md, p. 11 i 14).
//! Odpowiednik reguł Obstacles i ObstaclesObstructionRule z FlyCasual (Sandrem,
//! MIT, c5ed93ae, NOTICE). Katalog geometrii należy do protokołu, więc odtworzenie
//! partii nie potrzebuje paczki ani grafiki.

use serde::{Deserialize, Serialize};

use super::{RANGE_BAND_UM, RuleError};
use crate::geometry::obstacle::{ObstacleKind, lookup};
use crate::geometry::{ObjectId, Pose, Shape, objective_shape, ship_shape};
use crate::state::{Phase, RollSpec, Ship, UndoOp, pose_ok};
use crate::{Action, GameState, PlayerId};

const PER_PLAYER: usize = 3;
const TOTAL: usize = 2 * PER_PLAYER;
// Stałe miejsca na liście, niezależne od kolejności dołączenia eskadr.
// Przy nadawaniu numeru statku pomijamy cały ten przedział.
const FIRST: ObjectId = 10_001;

pub(crate) fn reserved(id: ObjectId) -> bool {
    (FIRST..FIRST + TOTAL as u32).contains(&id)
}

fn token_id(owner: PlayerId, index: usize) -> ObjectId {
    FIRST + u32::from(owner.index()) * PER_PLAYER as u32 + index as u32
}

/// Dwa pierwsze warianty mają w postcard ten sam zapis co dawny PlayerId.
/// Awers zachowuje więc także hashe już rozegranych partii.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Placement {
    Host,
    Guest,
    HostFlipped,
    GuestFlipped,
    /// Położenie uzgodnione już po zakończeniu rozstawienia.
    ManualHost,
    ManualGuest,
    ManualHostFlipped,
    ManualGuestFlipped,
}

impl Placement {
    fn new(player: PlayerId, flipped: bool) -> Self {
        match (player, flipped) {
            (PlayerId::Host, false) => Self::Host,
            (PlayerId::Guest, false) => Self::Guest,
            (PlayerId::Host, true) => Self::HostFlipped,
            (PlayerId::Guest, true) => Self::GuestFlipped,
        }
    }

    fn player(self) -> PlayerId {
        match self {
            Self::Host | Self::HostFlipped | Self::ManualHost | Self::ManualHostFlipped => {
                PlayerId::Host
            }
            Self::Guest | Self::GuestFlipped | Self::ManualGuest | Self::ManualGuestFlipped => {
                PlayerId::Guest
            }
        }
    }

    fn manual(self) -> bool {
        matches!(
            self,
            Self::ManualHost
                | Self::ManualHostFlipped
                | Self::ManualGuest
                | Self::ManualGuestFlipped
        )
    }

    pub(super) fn flipped(self) -> bool {
        matches!(
            self,
            Self::HostFlipped
                | Self::GuestFlipped
                | Self::ManualHostFlipped
                | Self::ManualGuestFlipped
        )
    }
}

impl From<PlayerId> for Placement {
    fn from(player: PlayerId) -> Self {
        Self::new(player, false)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub id: ObjectId,
    /// Kto przyniósł żeton i kto położył go na stole to dwie różne informacje.
    pub owner: PlayerId,
    pub xws: String,
    pub pose: Option<Pose>,
    pub placed_by: Option<Placement>,
}

impl Token {
    pub(crate) fn manual_position(&mut self, phase: Phase, pose: Pose) -> bool {
        let Some(player) = self.placer() else {
            return false;
        };
        if self.pose.is_none() || !pose_ok(pose) {
            return false;
        }
        if phase != Phase::Setup {
            self.placed_by = Some(match (player, self.flipped()) {
                (PlayerId::Host, false) => Placement::ManualHost,
                (PlayerId::Host, true) => Placement::ManualHostFlipped,
                (PlayerId::Guest, false) => Placement::ManualGuest,
                (PlayerId::Guest, true) => Placement::ManualGuestFlipped,
            });
        }
        self.pose = Some(pose);
        self.shape().is_some_and(|shape| shape.on_mat())
    }

    pub fn placer(&self) -> Option<PlayerId> {
        self.placed_by.map(Placement::player)
    }

    pub fn flipped(&self) -> bool {
        self.placed_by.is_some_and(Placement::flipped)
    }

    pub(super) fn set_side(&mut self, flipped: bool) {
        self.placed_by = self.placer().map(|p| Placement::new(p, flipped));
    }

    pub fn shape(&self) -> Option<Shape> {
        Some(lookup(&self.xws)?.shape_on(self.pose?, self.flipped()))
    }
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Obstacles {
    pub tokens: Vec<Token>,
    order: Vec<ObjectId>,
    // Po Place Forces pamiętamy, jak leżały przeszkody przy wystawianiu statków.
    // Gracz wykonujący relokację i strona żetonu sprzed relokacji.
    pub(super) relocations: Vec<(Placement, ObjectId, Pose)>,
}

pub fn valid_selection(xws: &[String]) -> bool {
    xws.len() == PER_PLAYER
        && xws
            .iter()
            .enumerate()
            .all(|(i, x)| lookup(x).is_some() && !xws[..i].contains(x))
}

impl Obstacles {
    /// Bez obu zestawów można rozegrać trening na pustej macie.
    pub fn ready(&self) -> bool {
        self.tokens.is_empty() || self.order.len() == TOTAL
    }

    pub fn started(&self) -> bool {
        !self.order.is_empty()
    }

    pub fn token(&self, id: ObjectId) -> Option<&Token> {
        self.tokens.iter().find(|t| t.id == id)
    }

    pub fn on_table(&self, id: ObjectId) -> bool {
        self.token(id).is_some_and(|t| t.pose.is_some())
    }

    fn selection(&self, owner: PlayerId) -> Vec<String> {
        self.tokens
            .iter()
            .filter(|t| t.owner == owner)
            .map(|t| t.xws.clone())
            .collect()
    }

    pub(crate) fn select(&mut self, owner: PlayerId, xws: &[String]) -> Option<UndoOp> {
        let before = self.selection(owner);
        if before == xws {
            return None;
        }
        self.tokens.retain(|t| t.owner != owner);
        self.tokens
            .extend(xws.iter().enumerate().map(|(i, x)| Token {
                id: token_id(owner, i),
                owner,
                xws: x.clone(),
                pose: None,
                placed_by: None,
            }));
        self.tokens.sort_by_key(|t| t.id);
        Some(UndoOp::ObstacleSelection {
            before,
            after: xws.to_vec(),
        })
    }

    pub(super) fn place(
        &mut self,
        actor: PlayerId,
        id: ObjectId,
        to: Pose,
        flipped: bool,
        relocated: bool,
    ) -> Option<UndoOp> {
        let t = self.tokens.iter_mut().find(|t| t.id == id)?;
        let before = t.flipped();
        let from = t.pose.replace(to);
        if from == Some(to) && before == flipped {
            return None;
        }
        if let Some(old) = from {
            if relocated {
                self.relocations
                    .push((Placement::new(actor, before), id, old));
            }
        } else {
            self.order.push(id);
        }
        t.placed_by = Some(Placement::new(t.placer().unwrap_or(actor), flipped));
        Some(if before == flipped {
            UndoOp::ObstaclePose {
                id,
                from,
                to,
                relocated,
            }
        } else {
            UndoOp::ObstacleFlipped {
                id,
                from,
                to,
                relocated,
                flipped,
            }
        })
    }

    pub(crate) fn valid(&self, state: &GameState) -> bool {
        if self.tokens.len() > TOTAL
            || self.relocations.len() > 2
            || self
                .relocations
                .iter()
                .enumerate()
                .any(|(i, &(p, id, pose))| {
                    !self.order.contains(&id)
                        || !pose_ok(pose)
                        || self.relocations[..i]
                            .iter()
                            .any(|&(actor, _, _)| actor.player() == p.player())
                })
            || self.order.len() > TOTAL
            || (state.phase != Phase::Setup && !self.ready())
            || !self.tokens.windows(2).all(|w| w[0].id < w[1].id)
            || (self.started() && (self.tokens.len() != TOTAL || !state.mission.ready()))
        {
            return false;
        }
        for owner in PlayerId::ALL {
            let xs = self.selection(owner);
            if !xs.is_empty()
                && (!valid_selection(&xs)
                    || xs.iter().enumerate().any(|(i, x)| {
                        self.token(token_id(owner, i))
                            .is_none_or(|t| t.owner != owner || &t.xws != x)
                    }))
            {
                return false;
            }
        }
        if self.tokens.iter().any(|t| {
            t.placed_by.is_some() != self.order.contains(&t.id)
                || (t.pose.is_some() && t.placed_by.is_none())
        }) {
            return false;
        }
        // Po pierwszej rundzie first_player odnosi się do bieżącej rundy.
        let mut actor = self.order.first().and_then(|&id| self.token(id)?.placer());
        if self.started()
            && state.phase == Phase::Setup
            && (state.first_player != actor || state.first_player_roll().is_some())
        {
            return false;
        }
        for (i, &id) in self.order.iter().enumerate() {
            let Some(t) = self.token(id) else {
                return false;
            };
            // Po rozstawieniu ładunek sejsmiczny może zdjąć żeton z maty.
            // Kolejność rozstawienia pozostaje częścią historii.
            if self.order[..i].contains(&id)
                || t.placer() != actor
                || match t.pose {
                    Some(pose) if t.placed_by.is_some_and(Placement::manual) => {
                        state.phase == Phase::Setup
                            || !pose_ok(pose)
                            || t.shape().is_none_or(|shape| !shape.on_mat())
                    }
                    Some(pose) => site(state, t, pose, t.flipped(), false).is_err(),
                    None => state.phase == Phase::Setup,
                }
            {
                return false;
            }
            actor = actor.map(PlayerId::opponent);
        }
        true
    }
}

pub fn placing(state: &GameState) -> Option<PlayerId> {
    let board = &state.obstacles;
    if state.phase != Phase::Setup
        || !state.mission.ready()
        || state.first_player_roll().is_some()
        || board.tokens.len() != TOTAL
        || board.ready()
    {
        return None;
    }
    let first = state.first_player?;
    Some(if board.order.len().is_multiple_of(2) {
        first
    } else {
        first.opponent()
    })
}

/// Warunki geometryczne po obrocie. Przy wczytywaniu zapisu sprawdzamy pierwotne
/// cele, bo w Salvage skrzynia mogła później zmienić położenie.
fn site(
    state: &GameState,
    token: &Token,
    pose: Pose,
    flipped: bool,
    check_ships: bool,
) -> Result<(), RuleError> {
    let def = lookup(&token.xws).ok_or(RuleError::ObstacleSelection)?;
    if !pose_ok(pose)
        || def.outline_on(pose, flipped).iter().any(|p| {
            let extent = libm::round(p.x.abs().max(p.y.abs()) * 1000.) as i64;
            457_200 - extent <= 2 * RANGE_BAND_UM
        })
    {
        return Err(RuleError::ObstacleEdge);
    }
    let shape = def.shape_on(pose, flipped);
    if state
        .obstacles
        .tokens
        .iter()
        .filter(|o| o.id != token.id && !o.placed_by.is_some_and(Placement::manual))
        .filter_map(Token::shape)
        .any(|s| shape.distance_um(&s) <= RANGE_BAND_UM)
    {
        return Err(RuleError::ObstacleRange);
    }
    if state
        .mission
        .original_objectives()
        .any(|pose| shape.overlaps(&objective_shape(pose)))
        || (check_ships
            && state
                .ships
                .iter()
                .filter(|&(&id, s)| {
                    !super::deployment::active(state)
                        || s.card.is_none()
                        || super::deployment::placed(state, id)
                })
                .any(|(_, s)| shape.overlaps(&ship_shape(s.pose, s.size))))
    {
        return Err(RuleError::ObstacleOverlap);
    }
    Ok(())
}

fn permit(state: &GameState, actor: PlayerId) -> Option<usize> {
    if state.phase != Phase::Setup
        || state
            .obstacles
            .relocations
            .iter()
            .any(|&(p, _, _)| p.player() == actor)
    {
        return None;
    }
    state.abilities.timed.iter().position(|t| {
        t.hook == crate::ability::Hook::RelocateObstacle
            && state.ship(t.ship).is_some_and(|s| s.owner == actor)
    })
}

pub fn can_relocate(state: &GameState, actor: PlayerId) -> bool {
    permit(state, actor).is_some()
}

/// Zwykła korekta dotyczy tylko ostatniego żetonu do czasu odpowiedzi
/// przeciwnika lub rozpoczęcia wystawiania boi i statków.
fn can_adjust(state: &GameState, actor: PlayerId, token: &Token) -> bool {
    state.phase == Phase::Setup
        && token.placer() == Some(actor)
        && state.obstacles.order.last() == Some(&token.id)
        && state.deployed.is_empty()
        && state.devices.tokens.is_empty()
        && state.obstacles.relocations.is_empty()
}

/// Uprawnienie z karty jest niezależne od tego, kto i kiedy położył żeton.
pub fn can_pick_up(state: &GameState, actor: PlayerId, id: ObjectId) -> bool {
    state.obstacles.token(id).is_some_and(|t| {
        t.pose.is_some() && (can_adjust(state, actor, t) || can_relocate(state, actor))
    })
}

pub(crate) fn place(
    state: &mut GameState,
    actor: PlayerId,
    id: ObjectId,
    pose: Pose,
    flipped: bool,
) -> Option<UndoOp> {
    let grant = permit(state, actor);
    let op = state
        .obstacles
        .place(actor, id, pose, flipped, grant.is_some())?;
    if let Some(i) = grant {
        state.abilities.timed.remove(i);
    }
    Some(op)
}

pub fn check(
    state: &GameState,
    player: PlayerId,
    id: ObjectId,
    pose: Pose,
    flipped: bool,
) -> Result<(), RuleError> {
    if state.phase != Phase::Setup {
        return Err(RuleError::WrongPhase);
    }
    if !state.mission.ready() {
        return Err(RuleError::PlaceObjectives);
    }
    if state.first_player.is_none() || state.first_player_roll().is_some() {
        return Err(RuleError::FirstPlayerMissing);
    }
    if state.obstacles.tokens.len() != TOTAL {
        return Err(RuleError::ObstacleSelection);
    }
    let t = state
        .obstacles
        .token(id)
        .ok_or(RuleError::ObstacleSelection)?;
    if can_relocate(state, player) {
        if t.pose.is_none() || super::deployment::ready(state).is_err() {
            return Err(RuleError::DeployTurn);
        }
        site(state, t, pose, flipped, true)?;
        let shape = lookup(&t.xws)
            .ok_or(RuleError::ObstacleSelection)?
            .shape_on(pose, flipped);
        if state.ships.values().any(|s| {
            let tile = ship_shape(s.pose, s.size);
            shape.distance_um(&Shape::new(vec![tile.parts()[0].clone()])) <= 2 * RANGE_BAND_UM
        }) {
            return Err(RuleError::ObstacleShipRange);
        }
        return Ok(());
    }
    let allowed = if t.placed_by.is_some() {
        can_adjust(state, player, t)
    } else {
        placing(state) == Some(player)
    };
    if !allowed {
        return Err(RuleError::ObstacleTurn);
    }
    site(state, t, pose, flipped, true)
}

pub(crate) fn kind(state: &GameState, id: ObjectId) -> ObstacleKind {
    if let Some(kind) = state.devices.token(id).and_then(|d| d.kind.obstacle()) {
        return kind;
    }
    let t = state.obstacles.token(id).expect("id z listy przeszkód");
    lookup(&t.xws).expect("sprawdzony żeton").kind
}

/// Wystawione przeszkody korzystają z tych samych pomiarów co zestaw z rozstawienia.
pub(super) fn shapes(state: &GameState) -> impl Iterator<Item = (ObjectId, Shape)> + '_ {
    state
        .obstacles
        .tokens
        .iter()
        .filter_map(|t| Some((t.id, t.shape()?)))
        .chain(state.devices.tokens.iter().filter_map(|d| {
            d.kind.obstacle()?;
            Some((d.id, crate::geometry::device::shape(d.kind, d.pose)))
        }))
}

pub(crate) fn overlaps(state: &GameState, ship: &Ship) -> bool {
    overlaps_at(state, ship.pose, ship.size)
}

fn overlaps_at(state: &GameState, pose: Pose, size: crate::geometry::BaseSize) -> bool {
    let base = ship_shape(pose, size);
    shapes(state).any(|(_, s)| s.overlaps(&base))
}

/// RR RANGE 0 obejmuje też styk. Prowadnice liczą się przy nałożeniu,
/// do pomiaru odległości służy wyłącznie kwadratowa płytka.
pub(super) fn at_zero(state: &GameState, ship: &Ship, filter: Option<ObstacleKind>) -> bool {
    in_range_at(state, ship.pose, ship.size, filter, 0, 0)
}

/// Zasięg do dowolnej przeszkody wskazanego typu. Przy rozstawieniu liczymy
/// od pozycji proponowanej, przy rozliczaniu kart od aktualnej pozycji statku.
pub(super) fn in_range_at(
    state: &GameState,
    pose: Pose,
    size: crate::geometry::BaseSize,
    filter: Option<ObstacleKind>,
    min: u8,
    max: u8,
) -> bool {
    let base = ship_shape(pose, size);
    let tile = Shape::new(vec![base.parts()[0].clone()]);
    shapes(state)
        .filter(|(id, _)| filter.is_none_or(|k| kind(state, *id) == k))
        .any(|(_, s)| {
            if s.overlaps(&base) {
                min == 0
            } else {
                super::targeting::range_band(s.distance_um(&tile))
                    .is_some_and(|r| (min..=max).contains(&r))
            }
        })
}

pub(super) fn at_zero_of(
    state: &GameState,
    pose: Pose,
    size: crate::geometry::BaseSize,
    object: ObjectId,
) -> bool {
    let base = ship_shape(pose, size);
    let tile = Shape::new(vec![base.parts()[0].clone()]);
    shapes(state).any(|(id, s)| {
        id == object
            && (s.overlaps(&base) || super::targeting::range_band(s.distance_um(&tile)) == Some(0))
    })
}

pub(crate) fn gas_blocks_lock(state: &GameState, ship: ObjectId, target: ObjectId) -> bool {
    [ship, target]
        .into_iter()
        .filter_map(|id| state.ship(id).map(|ship| (id, ship)))
        .any(|(id, s)| {
            shapes(state).any(|(object, _)| {
                matches!(
                    kind(state, object),
                    ObstacleKind::Gas | ObstacleKind::ElectroChaff
                ) && at_zero_of(state, s.pose, s.size, object)
                    && !super::obstacle_effects::ignored(state, id, object, false, false)
            }) && super::ability::hooks::last(state, id, s, |h| {
                (*h == crate::ability::Hook::IgnoreGasLock).then_some(())
            })
            .is_none()
        })
}

pub(super) fn prevents_attack(state: &GameState, id: ObjectId, ship: &Ship) -> bool {
    shapes(state).any(|(object, _)| {
        matches!(
            kind(state, object),
            ObstacleKind::Asteroid | ObstacleKind::Debris | ObstacleKind::Gas
        ) && at_zero_of(state, ship.pose, ship.size, object)
            && !super::obstacle_effects::ignored(state, id, object, false, true)
    })
}

pub(super) fn attack_blocked(state: &GameState, id: ObjectId, ship: &Ship, special: bool) -> bool {
    use crate::ability::Hook;
    prevents_attack(state, id, ship)
        && super::ability::hooks::last(state, id, ship, |h| {
            (*h == Hook::AttackOnObstacle
                || (*h == Hook::SpecialAttackOnAsteroid
                    && special
                    && !at_zero(state, ship, Some(ObstacleKind::Debris))
                    && !at_zero(state, ship, Some(ObstacleKind::Gas))))
            .then_some(())
        })
        .is_none()
}

/// Read-only consequences at the ship's current position, before resolving
/// optional abilities or dice. Pass the obstacles touched by the movement.
pub struct Passage {
    pub effects: Vec<ObstacleKind>,
    pub skips_action: bool,
    pub blocks_primary: bool,
    pub blocks_special: bool,
}

pub fn passage(state: &GameState, id: ObjectId, touched: &[ObjectId]) -> Option<Passage> {
    let ship = state.ship(id)?;
    let effects: Vec<_> = touched
        .iter()
        .filter_map(|&object| {
            let k = state
                .devices
                .token(object)
                .and_then(|d| d.kind.obstacle())
                .or_else(|| Some(lookup(&state.obstacles.token(object)?.xws)?.kind))?;
            (!super::obstacle_effects::ignored(state, id, object, true, false)).then_some(k)
        })
        .collect();
    let skips_action = effects.contains(&ObstacleKind::Blaze)
        || super::obstacle_effects::skips_action(state, id, &[]);
    let blocks_primary = attack_blocked(state, id, ship, false);
    Some(Passage {
        effects,
        skips_action,
        blocks_primary,
        blocks_special: blocks_primary && attack_blocked(state, id, ship, true),
    })
}

/// W sesji graczy tryb Manual jest tylko stanem przed wyborem misji.
/// Ćwiczenia skryptowe bez przeszkód nadal mają własny przebieg.
pub(super) fn validate_live(
    state: &GameState,
    actor: PlayerId,
    action: &Action,
    legacy_setup: bool,
) -> Result<(), RuleError> {
    use super::mission::Scenario;
    if matches!(action, Action::Undo)
        && let Some(entry) = state.player(actor).undo.last()
    {
        for op in &entry.ops {
            match op {
                UndoOp::Scenario { .. }
                | UndoOp::ObstacleSelection { .. }
                | UndoOp::Spawned { squad: true, .. }
                    if state.phase != Phase::Setup
                        || state.first_player.is_some()
                        || state.first_player_roll().is_some() =>
                {
                    return Err(RuleError::FirstPlayerDecided);
                }
                UndoOp::ObstacleSelection { .. } if !legacy_setup => {
                    return Err(RuleError::ObstacleTurn);
                }
                UndoOp::Spawned { squad: true, .. } if !legacy_setup && state.squads_ready() => {
                    return Err(RuleError::SquadsRevealed);
                }
                UndoOp::ObstaclePose {
                    id,
                    relocated: false,
                    ..
                }
                | UndoOp::ObstacleFlipped {
                    id,
                    relocated: false,
                    ..
                } if state
                    .obstacles
                    .token(*id)
                    .is_none_or(|t| !can_adjust(state, actor, t)) =>
                {
                    return Err(RuleError::ObstacleTurn);
                }
                UndoOp::SatellitePlaced { index, .. }
                    if state.phase != Phase::Setup
                        || state.obstacles.started()
                        || usize::from(*index) + 1 != state.mission.satellites().len() =>
                {
                    return Err(RuleError::SatelliteTurn);
                }
                _ => {}
            }
        }
    }
    if state.phase != Phase::Setup {
        return Ok(());
    }
    let deploy = matches!(
        action,
        Action::SetPose { .. } | Action::PlaceBuoy { .. } | Action::NextPhase
    );
    match action {
        Action::SetScenario { .. }
        | Action::RollCommit {
            spec: RollSpec::Mission,
            ..
        } if !legacy_setup && !state.squads_ready() => Err(RuleError::SquadsRequired),
        Action::SetScenario { scenario }
            if scenario.is_campaign()
                && state.obstacles.tokens.is_empty()
                && state.first_player.is_none() =>
        {
            Ok(())
        }
        Action::SetScenario { .. }
        | Action::RollCommit {
            spec: RollSpec::Mission,
            ..
        } if !legacy_setup && state.obstacles.tokens.len() != TOTAL => {
            Err(RuleError::ObstacleSelection)
        }
        Action::SetScenario {
            scenario: Scenario::Manual,
        } => Err(RuleError::ChooseMission),
        Action::SetScenario { scenario }
            if *scenario != state.mission.scenario && state.first_player.is_some() =>
        {
            Err(RuleError::FirstPlayerDecided)
        }
        Action::SelectObstacles { .. } if state.player(actor).squad.is_none() => {
            Err(RuleError::SquadsRequired)
        }
        Action::SelectObstacles { .. } if state.first_player.is_some() => {
            Err(RuleError::FirstPlayerDecided)
        }
        Action::SelectObstacles { .. }
            if !legacy_setup && state.obstacles.tokens.iter().any(|t| t.owner == actor) =>
        {
            Err(RuleError::ObstacleTurn)
        }
        _ if deploy
            || matches!(
                action,
                Action::RollCommit {
                    spec: RollSpec::FirstPlayer,
                    ..
                } | Action::PlaceSatellite { .. }
                    | Action::PlaceObstacle { .. }
                    | Action::PlaceObstacleFlipped { .. }
            ) =>
        {
            if !state.squads_ready() {
                return Err(RuleError::SquadsRequired);
            }
            if state.mission.scenario == Scenario::Manual {
                return Err(RuleError::ChooseMission);
            }
            if !state.mission.scenario.is_campaign() && state.obstacles.tokens.len() != TOTAL {
                return Err(RuleError::ObstacleSelection);
            }
            if deploy && !state.mission.ready() {
                return Err(RuleError::PlaceObjectives);
            }
            if deploy && !state.obstacles.ready() {
                return Err(RuleError::PlaceObstacles);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(super) fn validate(
    state: &GameState,
    actor: PlayerId,
    action: &Action,
) -> Result<(), RuleError> {
    use crate::action::ShipAction;
    use crate::state::Token as ShipToken;
    match action {
        Action::SetScenario { scenario }
            if scenario.is_campaign() && !state.obstacles.tokens.is_empty() =>
        {
            Err(RuleError::ObstacleSelection)
        }
        Action::SelectObstacles { .. } if state.mission.scenario.is_campaign() => {
            Err(RuleError::ObstacleSelection)
        }
        Action::SelectObstacles { xws } => {
            if state.phase != Phase::Setup {
                return Err(RuleError::WrongPhase);
            }
            if state.obstacles.started() || (!xws.is_empty() && !valid_selection(xws)) {
                return Err(RuleError::ObstacleSelection);
            }
            Ok(())
        }
        Action::PlaceObstacle { id, pose } => check(state, actor, *id, *pose, false),
        Action::PlaceObstacleFlipped { id, pose } => check(state, actor, *id, *pose, true),
        Action::SetPhase { phase, .. } if *phase != Phase::Setup && !state.obstacles.ready() => {
            Err(RuleError::PlaceObstacles)
        }
        Action::RollCommit {
            spec: RollSpec::FirstPlayer,
            ..
        } if state.phase == Phase::Setup && state.obstacles.started() => {
            Err(RuleError::FirstPlayerDecided)
        }
        Action::SetScenario { scenario }
            if *scenario != state.mission.scenario && state.obstacles.started() =>
        {
            Err(RuleError::ObstacleTurn)
        }
        Action::SetPose { object, pose }
            if state.phase == Phase::Setup
                && state.ship(*object).is_some_and(|s| {
                    !(super::deployment::active(state) && super::deployment::reserve(s))
                        && overlaps_at(state, *pose, s.size)
                }) =>
        {
            Err(RuleError::ObstacleOverlap)
        }
        Action::SpawnTestShip { pose, size, .. }
            if state.phase == Phase::Setup && overlaps_at(state, *pose, *size) =>
        {
            Err(RuleError::ObstacleOverlap)
        }
        Action::AddToken {
            ship,
            token: ShipToken::Lock { target },
        }
        | Action::PerformAction {
            ship,
            action: ShipAction::Lock { target },
            ..
        } if ship != target && super::actions::protected_target(state, *ship, *target) => {
            Err(RuleError::ProtectedFromLock)
        }
        Action::AddToken {
            ship,
            token: ShipToken::Lock { target },
        }
        | Action::PerformAction {
            ship,
            action: ShipAction::Lock { target },
            ..
        } if gas_blocks_lock(state, *ship, *target) => Err(RuleError::GasCloud),
        _ => Ok(()),
    }
}

pub(crate) fn undo(state: &mut GameState, actor: PlayerId, op: &UndoOp) -> Option<()> {
    if state.phase != Phase::Setup {
        return None;
    }
    match op {
        UndoOp::ObstacleSelection { before, after }
            if !state.obstacles.started() && state.obstacles.selection(actor) == *after =>
        {
            state.obstacles.select(actor, before);
        }
        UndoOp::ObstaclePose {
            id,
            from,
            to,
            relocated,
        }
        | UndoOp::ObstacleFlipped {
            id,
            from,
            to,
            relocated,
            ..
        } => {
            let t = state.obstacles.token(*id)?;
            if t.pose != Some(*to) || (!relocated && !can_adjust(state, actor, t)) {
                return None;
            }
            let before = match op {
                UndoOp::ObstacleFlipped { flipped, .. } if *flipped == t.flipped() => !flipped,
                UndoOp::ObstacleFlipped { .. } => return None,
                _ => t.flipped(),
            };
            if let Some(pose) = from {
                if *relocated {
                    if state.obstacles.relocations.last()
                        != Some(&(Placement::new(actor, before), *id, *pose))
                    {
                        return None;
                    }
                    site(state, t, *pose, before, false).ok()?;
                    state.obstacles.relocations.pop();
                } else {
                    site(state, t, *pose, before, true).ok()?;
                }
            } else {
                if *relocated {
                    return None;
                }
                if state
                    .ships
                    .values()
                    .any(|s| s.token_count(crate::state::Token::Lock { target: *id }) > 0)
                {
                    return None;
                }
                state.obstacles.order.pop();
            }
            let t = state.obstacles.tokens.iter_mut().find(|t| t.id == *id)?;
            t.pose = *from;
            if from.is_none() {
                t.placed_by = None;
            } else {
                t.set_side(before);
            }
        }
        _ => return None,
    }
    Some(())
}

pub(crate) fn undo_consistent(state: &GameState, ops: &[UndoOp]) -> bool {
    if !state.obstacles.started() || state.phase != Phase::Setup {
        return true;
    }
    !ops.iter().any(|op| match op {
        UndoOp::Scenario { .. } | UndoOp::SatellitePlaced { .. } => true,
        UndoOp::Pose { ship, .. } => state.ship(*ship).is_some_and(|s| overlaps(state, s)),
        _ => false,
    })
}
