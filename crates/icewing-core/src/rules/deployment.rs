//! RR SETUP, Place Forces. Kolejność rozstawienia według inicjatywy jak w
//! InitiativeRule.cs z FlyCasual (Sandrem, MIT, c5ed93ae, NOTICE), remis według
//! rzutu na rozstawienie. Aktywacja i walka mają własne zasady użytkownika.
//! Załoga Boba Fett według tekstu karty XWA i FAQ, RR s. 34, DEPLOYMENT.
use super::{RANGE_BAND_UM, RuleError, initiative, mission::Scenario, obstacle};
use crate::geometry::{BaseSize, ObjectId, Pose, Shape, Vec2, ship_shape};
use crate::state::{Phase, Ship};
use crate::{Action, GameState, PlayerId};

/// W partii z misją i przeszkodami obowiązują strefy startowe.
/// Na pustej macie oraz w trybie Manual można przygotować dowolne ćwiczenie.
pub fn active(state: &GameState) -> bool {
    state.phase == Phase::Setup && standard_zones(state)
}

fn standard_zones(state: &GameState) -> bool {
    state.mission.scenario.is_campaign()
        || (state.mission.scenario != Scenario::Manual && !state.obstacles.tokens.is_empty())
}

pub fn placed(state: &GameState, id: ObjectId) -> bool {
    state.deployed.contains(&id)
}

/// Załoga Boba Fett wymaga rozstawienia z rezerwy na końcu Setup.
/// Pilot o tym samym kluczu oraz strzelec bobafett-gunner mają inne zdolności.
pub fn reserve(ship: &Ship) -> bool {
    ship.card.as_ref().is_some_and(|card| {
        card.upgrades
            .iter()
            .any(|u| u.card.xws == "bobafett" && u.slot.eq_ignore_ascii_case("crew") && !u.dual)
    })
}

fn both_squads(state: &GameState) -> bool {
    state.players.iter().all(|p| p.squad.is_some())
}

fn key(state: &GameState, id: ObjectId, s: &Ship) -> (bool, u8, bool) {
    // Dwie zdolności na koniec Setup mają wspólny moment (RR ABILITY QUEUE).
    let late = reserve(s);
    let rank = if late { 0 } else { initiative(state, id) };
    (late, rank, Some(s.owner) != state.first_player)
}

fn turn(state: &GameState, id: ObjectId, ship: &Ship, earlier: &[ObjectId]) -> bool {
    let order = key(state, id, ship);
    !state.ships.iter().any(|(&other, s)| {
        s.card.is_some() && !earlier.contains(&other) && key(state, other, s) < order
    })
}

pub fn current(state: &GameState, id: ObjectId) -> bool {
    if !active(state)
        || !state.obstacles.ready()
        || !both_squads(state)
        || !super::devices::buoys_ready(state)
        || placed(state, id)
    {
        return false;
    }
    let Some(s) = state.ship(id).filter(|s| s.card.is_some()) else {
        return false;
    };
    turn(state, id, s, &state.deployed)
}

/// Display the actual deployment order, including late reserve placements.
pub(super) fn queue(state: &GameState) -> Vec<super::QueueItem> {
    if !active(state)
        || !state.obstacles.ready()
        || !both_squads(state)
        || !super::devices::buoys_ready(state)
    {
        return Vec::new();
    }
    let mut ships: Vec<_> = state
        .ships
        .iter()
        .filter(|(_, s)| s.card.is_some())
        .collect();
    ships.sort_by_key(|&(&id, ship)| (key(state, id, ship), id));
    ships
        .into_iter()
        .map(|(&id, ship)| super::QueueItem {
            ship: id,
            owner: ship.owner,
            initiative: initiative(state, id),
            done: placed(state, id),
            current: current(state, id),
        })
        .collect()
}

fn own_zone(owner: PlayerId, size: BaseSize, shape: &Shape) -> bool {
    let sign = if owner == PlayerId::Host { -1 } else { 1 };
    // Do miarki bierzemy cztery narożniki płytki, do kolizji także prowadnice.
    let mut near = i64::MAX;
    let mut far = 0;
    for p in shape.parts()[0].points() {
        let depth = 457_200 - sign * libm::round(p.y * 1000.) as i64;
        if libm::round(p.x.abs() * 1000.) > 457_200. || depth < 0 {
            return false;
        }
        near = near.min(depth);
        far = far.max(depth);
    }
    far <= RANGE_BAND_UM || (size == BaseSize::Large && near == 0)
}

fn plate(shape: &Shape) -> Shape {
    Shape::new(vec![shape.parts()[0].clone()])
}

/// FAQ DEPLOYMENT. Punkt styku z przeszkodą może wypaść na prowadnicy
/// 2,558 mm od płytki. Dla sojuszników liczymy tylko wnętrze płytki,
/// ponieważ sam styk z sojusznikiem jest legalny.
struct Blockers<'a> {
    enemies: &'a [Shape],
    allies: Vec<&'a Ship>,
}

impl Blockers<'_> {
    // Każdy obszar zakazu z osobna jest wypukły. Przy kilku różnych
    // obszarach sprawdzamy też wnętrze, żeby nie przeoczyć luki w środku.
    fn covered(&self, tri: [Vec2; 3], depth: u8, budget: &mut usize) -> bool {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        let mut seen = [false; 3];
        let mut covers = |test: &dyn Fn(Vec2) -> bool| {
            let inside = tri.map(test);
            for (dst, yes) in seen.iter_mut().zip(inside) {
                *dst |= yes;
            }
            inside.iter().all(|&yes| yes)
        };
        if self
            .enemies
            .iter()
            .any(|e| covers(&|p| e.point_distance_um(p) + 2_558 <= 3 * RANGE_BAND_UM))
            || self.allies.iter().any(|s| {
                let frame = s.pose.frame();
                let half = s.size.mm() * 0.5 - 0.001;
                covers(&|p| {
                    let p = frame.to_local(p);
                    p.x.abs() < half && p.y.abs() < half
                })
            })
        {
            return true;
        }
        // Bez dowodu pełnego pokrycia nadal wymagamy kontaktu z przeszkodą.
        if depth == 0 || !seen.iter().all(|&yes| yes) {
            return false;
        }
        let [a, b, c] = tri;
        let mid = |p: Vec2, q: Vec2| Vec2::new((p.x + q.x) * 0.5, (p.y + q.y) * 0.5);
        let (ab, bc, ca) = (mid(a, b), mid(b, c), mid(c, a));
        [[ab, bc, ca], [a, ab, ca], [b, bc, ab], [c, ca, bc]]
            .into_iter()
            .all(|t| self.covered(t, depth - 1, budget))
    }
}

/// Każdy obrót kwadratu zawiera koło o promieniu połowy boku. Nawet przy
/// kontakcie narożnikiem lub prowadnicą środek musi leżeć w odległości
/// najwyżej połowy przekątnej od przeszkody. Dwa testy są niezależne od kąta.
struct CentreTest<'a> {
    token: &'a Shape,
    radius: i64,
    reach: i64,
    forbidden: &'a [(Shape, i64)],
}

impl CentreTest<'_> {
    fn excluded(&self, centre: Vec2, half: f64, budget: &mut usize) -> bool {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        // Margines na kwantowanie odległości i współrzędnych do µm.
        let margin = libm::ceil(half * std::f64::consts::SQRT_2 * 1000.) as i64 + 2;
        if self.token.point_distance_um(centre) > self.reach + margin
            || self
                .forbidden
                .iter()
                .any(|(tile, extra)| tile.point_distance_um(centre) + margin < self.radius + extra)
        {
            return true;
        }
        // Brak dowodu nigdy nie odblokowuje zastępczej strefy.
        if half <= 0.01 {
            return false;
        }
        let h = half * 0.5;
        [-h, h].into_iter().all(|x| {
            [-h, h]
                .into_iter()
                .all(|y| self.excluded(Vec2::new(centre.x + x, centre.y + y), h, budget))
        })
    }

    fn blocked(&self) -> bool {
        let mut lo = Vec2::new(f64::INFINITY, f64::INFINITY);
        let mut hi = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in self.token.parts().iter().flat_map(|part| part.points()) {
            lo.x = lo.x.min(p.x);
            lo.y = lo.y.min(p.y);
            hi.x = hi.x.max(p.x);
            hi.y = hi.y.max(p.y);
        }
        let centre = Vec2::new((lo.x + hi.x) / 2., (lo.y + hi.y) / 2.);
        let half = (hi.x - lo.x).max(hi.y - lo.y) / 2. + self.reach as f64 / 1000.;
        self.excluded(centre, half, &mut 4096)
    }
}

fn covered(state: &GameState, id: ObjectId, ship: &Ship, enemies: &[Shape]) -> bool {
    let allies = state
        .ships
        .iter()
        .filter_map(|(&other, s)| {
            (other != id && s.owner == ship.owner && (placed(state, other) || s.card.is_none()))
                .then_some(s)
        })
        .collect();
    let blockers = Blockers { enemies, allies };
    let forbidden: Vec<_> = enemies
        .iter()
        .cloned()
        .map(|e| (e, 3 * RANGE_BAND_UM))
        .chain(
            blockers
                .allies
                .iter()
                .map(|s| (plate(&ship_shape(s.pose, s.size)), 0)),
        )
        .collect();
    let radius = (ship.size.mm() * 500.) as i64;
    let reach = libm::ceil(radius as f64 * std::f64::consts::SQRT_2) as i64 + 2;
    let mut budget = 8192;
    state
        .obstacles
        .tokens
        .iter()
        .filter_map(obstacle::Token::shape)
        .all(|token| {
            token.parts().iter().all(|part| {
                let points = part.points();
                points[1..]
                    .windows(2)
                    .all(|pair| blockers.covered([points[0], pair[0], pair[1]], 10, &mut budget))
            }) || CentreTest {
                token: &token,
                radius,
                reach,
                forbidden: &forbidden,
            }
            .blocked()
        })
}

fn reserve_location(
    state: &GameState,
    id: ObjectId,
    ship: &Ship,
    pose: Pose,
    shape: &Shape,
) -> Result<(), RuleError> {
    let on_token = obstacle::in_range_at(state, pose, ship.size, None, 0, 0);
    if !on_token && !own_zone(ship.owner, ship.size, shape) {
        return Err(RuleError::DeployReserveObstacle);
    }
    let enemies: Vec<_> = state
        .ships
        .iter()
        .filter(|&(&id, s)| s.owner != ship.owner && (placed(state, id) || s.card.is_none()))
        .map(|(_, s)| plate(&ship_shape(s.pose, s.size)))
        .collect();
    if !on_token {
        return covered(state, id, ship, &enemies)
            .then_some(())
            .ok_or(RuleError::DeployReserveObstacle);
    }
    let tile = plate(shape);
    if enemies
        .iter()
        .any(|enemy| tile.distance_um(enemy) <= 3 * RANGE_BAND_UM)
    {
        return Err(RuleError::DeployReserveEnemy);
    }
    Ok(())
}

fn pilot_is(s: &Ship, xws: &str) -> bool {
    s.card.as_ref().is_some_and(|c| c.pilot.xws == xws)
}

/// Rozstawione później statki nie unieważniają pozycji Hana.
/// Dormitz musi już leżeć na stole przed wystawieniem małego statku.
fn alternate(
    state: &GameState,
    id: ObjectId,
    ship: &Ship,
    pose: Pose,
    shape: &Shape,
) -> Result<(), RuleError> {
    if super::off_mat(pose, ship.size) {
        return Err(RuleError::DeployEdge);
    }
    let tile = plate(shape);
    let earlier = state
        .deployed
        .iter()
        .take_while(|&&other| other != id)
        .filter_map(|&other| state.ship(other));
    if pilot_is(ship, "hansolo-scavengedyt1300") {
        if earlier
            .chain(state.ships.values().filter(|s| s.card.is_none()))
            .any(|s| {
                s.owner != ship.owner
                    && tile.distance_um(&plate(&ship_shape(s.pose, s.size))) <= 3 * RANGE_BAND_UM
            })
        {
            return Err(RuleError::DeployReserveEnemy);
        }
        return Ok(());
    }
    if ship.size == BaseSize::Small
        && earlier.into_iter().any(|s| {
            s.owner == ship.owner
                && pilot_is(s, "lieutenantdormitz")
                && tile.distance_um(&plate(&ship_shape(s.pose, s.size))) <= 2 * RANGE_BAND_UM
        })
    {
        return Ok(());
    }
    Err(RuleError::DeployEdge)
}

fn location(state: &GameState, id: ObjectId, ship: &Ship, pose: Pose) -> Result<(), RuleError> {
    let shape = ship_shape(pose, ship.size);
    if reserve(ship) {
        if state.obstacles.relocations.is_empty() {
            reserve_location(state, id, ship, pose, &shape)?;
        } else {
            let mut original = state.clone();
            for &(prior, token, old) in state.obstacles.relocations.iter().rev() {
                if let Some(t) = original.obstacles.tokens.iter_mut().find(|t| t.id == token) {
                    t.pose = Some(old);
                    t.set_side(prior.flipped());
                }
            }
            reserve_location(&original, id, ship, pose, &shape)?;
        }
    } else if !own_zone(ship.owner, ship.size, &shape) {
        alternate(state, id, ship, pose, &shape)?;
    }
    if state.ships.iter().any(|(&other, s)| {
        other != id
            && (placed(state, other) || s.card.is_none())
            && shape.overlaps(&ship_shape(s.pose, s.size))
    }) {
        return Err(RuleError::DeployOverlap);
    }
    Ok(())
}

fn test_location(
    state: &GameState,
    owner: PlayerId,
    size: BaseSize,
    pose: Pose,
) -> Result<(), RuleError> {
    let shape = ship_shape(pose, size);
    for s in state.deployed.iter().filter_map(|&id| state.ship(id)) {
        let other = ship_shape(s.pose, s.size);
        if shape.overlaps(&other) {
            return Err(RuleError::DeployOverlap);
        }
        if s.owner != owner
            && (reserve(s) || pilot_is(s, "hansolo-scavengedyt1300"))
            && !own_zone(s.owner, s.size, &other)
            && plate(&other).distance_um(&plate(&shape)) <= 3 * RANGE_BAND_UM
        {
            return Err(RuleError::DeployReserveEnemy);
        }
    }
    Ok(())
}

/// Zmiana pozycji wcześniej wystawionego statku lub przeszkody nie może
/// unieważnić już rozstawionej rezerwy drugiego gracza.
fn protect_reserve(
    state: &GameState,
    changed: Option<ObjectId>,
    edit: impl FnOnce(&mut GameState),
) -> Result<(), RuleError> {
    let mut reserved = state
        .deployed
        .iter()
        .copied()
        .filter(|&id| {
            Some(id) != changed
                && state.ship(id).is_some_and(|s| {
                    reserve(s) || !own_zone(s.owner, s.size, &ship_shape(s.pose, s.size))
                })
        })
        .peekable();
    if reserved.peek().is_some() {
        let mut next = state.clone();
        edit(&mut next);
        for id in reserved {
            let ship = &next.ships[&id];
            location(&next, id, ship, ship.pose)?;
        }
    }
    Ok(())
}

pub fn check(
    state: &GameState,
    actor: PlayerId,
    id: ObjectId,
    pose: Pose,
) -> Result<(), RuleError> {
    if !active(state) {
        return Err(RuleError::WrongPhase);
    }
    let Some(ship) = state.ship(id).filter(|s| s.card.is_some()) else {
        return Err(RuleError::DeployOwner);
    };
    if ship.owner != actor {
        return Err(RuleError::DeployOwner);
    }
    if !state.obstacles.ready() {
        return Err(RuleError::PlaceObstacles);
    }
    if !super::devices::buoys_ready(state) {
        return Err(RuleError::PlaceBuoys);
    }
    if !placed(state, id) && !current(state, id) {
        return Err(RuleError::DeployTurn);
    }
    location(state, id, ship, pose)?;
    protect_reserve(state, Some(id), |next| {
        next.ships.get_mut(&id).unwrap().pose = pose;
    })
}

pub(super) fn ready(state: &GameState) -> Result<(), RuleError> {
    if !super::devices::buoys_ready(state) {
        return Err(RuleError::PlaceBuoys);
    }
    if !active(state) {
        return Ok(());
    }
    if !both_squads(state) {
        return Err(RuleError::DeployTurn);
    }
    for (&id, ship) in &state.ships {
        if ship.card.is_none() {
            continue;
        }
        if !placed(state, id) {
            return Err(RuleError::DeployTurn);
        }
        location(state, id, ship, ship.pose)?;
    }
    Ok(())
}

pub(super) fn validate(
    state: &GameState,
    actor: PlayerId,
    action: &Action,
) -> Result<(), RuleError> {
    if !active(state) {
        return Ok(());
    }
    match action {
        Action::SetPose { .. } | Action::SpawnTestShip { .. }
            if !state.obstacles.relocations.is_empty() =>
        {
            Err(RuleError::DeployTurn)
        }
        Action::SetPose { object, pose } => match state.ship(*object) {
            Some(s) if s.card.is_none() => {
                test_location(state, s.owner, s.size, *pose)?;
                protect_reserve(state, Some(*object), |next| {
                    next.ships.get_mut(object).unwrap().pose = *pose;
                })
            }
            Some(_) => check(state, actor, *object, *pose),
            None => Ok(()), // błąd UnknownObject zgłosi reducer
        },
        Action::SpawnTestShip {
            owner, size, pose, ..
        } => test_location(state, *owner, *size, *pose),
        Action::PlaceObstacle { .. } | Action::PlaceObstacleFlipped { .. }
            if obstacle::can_relocate(state, actor) =>
        {
            Ok(())
        }
        Action::PlaceObstacle { id, pose } | Action::PlaceObstacleFlipped { id, pose } => {
            protect_reserve(state, None, |next| {
                let flipped = matches!(action, Action::PlaceObstacleFlipped { .. });
                next.obstacles.place(actor, *id, *pose, flipped, false);
            })
        }
        Action::SetPhase { phase, .. } if *phase != Phase::Setup => ready(state),
        // Podczas normalnego rozstawienia nie omijamy pomiaru ruchem z menu.
        Action::ExecuteManeuver { .. }
        | Action::ExecuteTallon { .. }
        | Action::ExecuteManeuverAs { .. }
        | Action::ExecuteActionMove { .. }
        | Action::PerformAction {
            action: crate::action::ShipAction::Reposition(_) | crate::action::ShipAction::Slam(_),
            ..
        } => Err(RuleError::WrongPhase),
        _ => Ok(()),
    }
}

pub(crate) fn valid(state: &GameState) -> bool {
    let ids = &state.deployed;
    // Po zakończeniu Setup polegamy na składzie misji. Zniszczone statki
    // znikają ze stołu, ale nadal liczą się do rozstawionej eskadry.
    if state.phase != Phase::Setup
        && standard_zones(state)
        && (!both_squads(state)
            || ids.len() + state.reserve.initial.len() != state.mission.roster_size())
    {
        return false;
    }
    if ids.is_empty() {
        return true;
    }
    if !state.obstacles.ready()
        || !standard_zones(state)
        || !both_squads(state)
        || ids.len() > 2 * crate::squad::MAX_SQUAD_SHIPS
    {
        return false;
    }
    ids.iter().enumerate().all(|(i, &id)| {
        !ids[..i].contains(&id)
            && state.mission.registered(id)
            && (state.phase != Phase::Setup
                || state.ship(id).is_some_and(|s| {
                    (!reserve(s) || turn(state, id, s, &ids[..i]))
                        && location(state, id, s, s.pose).is_ok()
                }))
    })
}

#[test]
fn large_plate_may_extend_past_range_one_only_at_own_edge() {
    for owner in PlayerId::ALL {
        let sign = if owner == PlayerId::Host { -1 } else { 1 };
        for size in [BaseSize::Large, BaseSize::Medium] {
            let at = |x, y| ship_shape(Pose::new(x, sign * y, 45000), size);
            let half = at(0, 0).parts()[0]
                .points()
                .iter()
                .map(|p| libm::round(p.y * 1000.) as i32)
                .max()
                .unwrap();
            let edge = 457_200 - half;
            assert!(own_zone(owner, size, &at(0, edge)));
            assert!(!own_zone(owner, size, &at(0, edge + 1)));
            assert!(!own_zone(owner, size, &at(457_200, edge)));
            if size == BaseSize::Large {
                assert!(!own_zone(owner, size, &at(0, edge - 1)));
            }
        }
    }
}
