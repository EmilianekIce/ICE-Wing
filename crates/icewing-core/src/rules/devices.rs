//! Urządzenia. Odpowiednik MineHitRule, FuseRule i Combat/Bombs z FlyCasual
//! (Sandrem, MIT, c5ed93ae, NOTICE). Pierwszeństwo mają RR DEVICE, MINE,
//! FUSE MARKER i program urządzenia dołączony do eskadry właściciela.
//! Zrzut i wystrzelenie następują w przebiegu karty. Detonacja uruchamia
//! osobny obowiązek dla każdego poszkodowanego, z rzutem jego właściciela.

use super::ability::{AbilityRef, Frame, Queued, RunCtx, Wait, steps_basic::Flow};
use super::{Effects, RANGE_BAND_UM, RuleError, destroyed, obstacle, tokens};
use crate::ability::{DeviceChange, Ev, ExtraKind, Mode, Step, Subject, When};
use crate::action::{AbilityDeny, ShipAction};
use crate::geometry::device::{self, DeviceKind, Guides, Placement};
use crate::geometry::{ActionMove, Move, MoveKind, MoveResult, ObjectId, Pose, Shape, ship_shape};
use crate::geometry::{Bearing, Maneuver};
use crate::signal::CardSlot;
use crate::state::{Counter, Phase, Ship, Token, UndoOp, pose_ok};
use crate::{Action, ActionError, Event, GameState, PlayerId};
use serde::{Deserialize, Serialize};

pub(crate) mod equipment;
pub(crate) const MAX_DEVICES: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Device {
    pub id: ObjectId,
    pub ship: ObjectId,
    pub owner: PlayerId,
    pub kind: DeviceKind,
    pub pose: Pose,
    pub fuses: u8,
    pub damage: u8,
    /// Niezależne od ładunków ulepszenia, które wystawiło żeton.
    pub charges: u8,
    pub engaged: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum DevicePrompt {
    Mine(ObjectId),
    Seismic(ObjectId),
    Order,
    Second {
        ship: ObjectId,
        template: Placement,
        card: CardSlot,
    },
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DeviceChoice {
    pub prompt: DevicePrompt,
    pub owner: PlayerId,
    pub targets: Vec<ObjectId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
struct Trigger {
    device: ObjectId,
    /// Przelot lub zakończenie ruchu na minie. Przy wystawieniu obliczamy
    /// wszystkie nałożenia, a dla bomby mierzymy odległość przy detonacji.
    moving: Option<ObjectId>,
    /// Przy kilku wybuchach ostatni też wymaga potwierdzenia. Gracz ma
    /// wówczas miejsce na skutki poprzedniego, np. Sabine Wren.
    confirm: bool,
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Devices {
    pub tokens: Vec<Device>,
    pub choice: Option<DeviceChoice>,
    pending: Vec<Trigger>,
    /// Wspólny limit wystawiania urządzeń i wychodzenia z maskowania.
    used: Vec<ObjectId>,
    /// Rzeczywiste zrzuty lub wystrzelenia w tej rundzie, bez wyjścia z maskowania.
    dropped: Vec<ObjectId>,
    /// Kliknięte karty. Kolejność rozstrzyga złożenie zmian.
    adjustments: Vec<(AbilityRef, bool)>,
    /// Wystawienie po efektach ostatniego rzutu, przed następną detonacją.
    blaze_after: Option<Device>,
    relocated: Vec<ObjectId>,
    deployed: Vec<ObjectId>,
    // Ogień jednoczesny przy inicjatywie obiektu.
    destroyed_remotes: Vec<ObjectId>,
}

impl Device {
    pub(super) fn nearby_explosive(&self, s: &Ship) -> bool {
        (self.kind.is_mine() || self.kind.is_bomb())
            && device::ship_distance_um(self.kind, self.pose, s.pose, s.size) <= RANGE_BAND_UM
    }
}

impl Devices {
    pub(crate) fn manual_remove(&mut self, id: ObjectId) -> bool {
        if self.token(id).is_none() || self.pending.iter().any(|t| t.device == id) {
            return false;
        }
        self.tokens.retain(|d| d.id != id);
        self.relocated.retain(|&n| n != id);
        self.destroyed_remotes.retain(|&n| n != id);
        true
    }

    /// Porządkuje wyłącznie znaczniki ograniczone do opuszczanej fazy.
    /// Nie detonuje, nie zdejmuje ani nie odnawia żadnego obiektu.
    pub(crate) fn manual_transition(&mut self, from: Phase) {
        self.clear_adjustments();
        match from {
            Phase::System => self.end_system(),
            Phase::Engagement => {
                self.end_engagement();
                for d in &mut self.tokens {
                    d.engaged = false;
                }
            }
            Phase::End => {
                self.dropped.clear();
                self.deployed.clear();
            }
            _ => {}
        }
    }

    pub(super) fn dropped(&self, ship: ObjectId) -> bool {
        self.dropped.contains(&ship)
    }

    pub fn token(&self, id: ObjectId) -> Option<&Device> {
        self.tokens.iter().find(|d| d.id == id)
    }

    pub fn remote(&self, id: ObjectId) -> Option<&Device> {
        self.token(id).filter(|d| d.kind.is_remote())
    }

    pub fn on_table(&self, id: ObjectId) -> bool {
        self.token(id).is_some()
    }

    fn order(&self) -> Option<DeviceChoice> {
        let first = self.pending.first()?;
        if !first.confirm {
            return None;
        }
        let owner = self.token(first.device)?.owner;
        let targets = self
            .pending
            .iter()
            .map(|p| p.device)
            .take_while(|&id| self.token(id).is_some_and(|d| d.owner == owner))
            .collect();
        Some(DeviceChoice {
            prompt: DevicePrompt::Order,
            owner,
            targets,
        })
    }

    pub fn ordering(&self) -> bool {
        self.choice
            .as_ref()
            .is_some_and(|c| c.prompt == DevicePrompt::Order)
    }

    pub fn between_devices(&self) -> bool {
        self.choice
            .as_ref()
            .is_some_and(|c| matches!(c.prompt, DevicePrompt::Order | DevicePrompt::Second { .. }))
    }

    pub fn adjustments(&self, ship: ObjectId) -> impl Iterator<Item = AbilityRef> + '_ {
        self.adjustments.iter().filter_map(move |&(src, _)| {
            (src.ship == ship && !self.used.contains(&ship)).then_some(src)
        })
    }

    pub(crate) fn clear_adjustments(&mut self) {
        self.adjustments.clear();
    }

    pub fn team_pending(&self, id: ObjectId) -> bool {
        self.remote(id).is_some_and(|d| d.kind.is_team()) && !self.relocated.contains(&id)
    }

    pub(super) fn end_engagement(&mut self) {
        self.relocated.clear();
    }

    pub(super) fn end_system(&mut self) {
        self.used.clear();
        self.relocated.clear();
    }

    pub(crate) fn bounded(&self, next: ObjectId) -> bool {
        let issued = |id| id > 0 && id < next && !obstacle::reserved(id);
        self.relocated
            .iter()
            .enumerate()
            .all(|(i, &id)| self.remote(id).is_some() && !self.relocated[..i].contains(&id))
            && self.destroyed_remotes.iter().enumerate().all(|(i, &id)| {
                self.remote(id).is_some() && !self.destroyed_remotes[..i].contains(&id)
            })
            && self
                .deployed
                .iter()
                .enumerate()
                .all(|(i, &id)| issued(id) && !self.deployed[..i].contains(&id))
            && self.tokens.len() <= MAX_DEVICES
            && self.tokens.windows(2).all(|p| p[0].id < p[1].id)
            && self.tokens.iter().all(|d| {
                issued(d.id)
                    && issued(d.ship)
                    && d.ship < d.id
                    && (!d.kind.is_remote() || d.fuses == 0)
                    && (if self.destroyed_remotes.contains(&d.id) {
                        d.damage == d.kind.hull()
                    } else {
                        d.damage < d.kind.hull()
                    })
                    && if d.kind.is_team() {
                        d.charges <= 2
                    } else {
                        d.charges == 0 && !d.engaged
                    }
                    && (!d.kind.is_buoy()
                        || (buoy_position(d.pose)
                            && !self
                                .tokens
                                .iter()
                                .any(|b| b.id < d.id && b.ship == d.ship && b.kind == d.kind)))
                    && pose_ok(d.pose)
                    && (d.kind == DeviceKind::Blaze || device::on_mat(d.kind, d.pose))
                    && (d.kind.obstacle().is_none()
                        || d.fuses
                            <= u8::from(matches!(
                                d.kind,
                                DeviceKind::ElectroChaff | DeviceKind::Blaze
                            )))
            })
            && self
                .used
                .iter()
                .enumerate()
                .all(|(i, &s)| issued(s) && !self.used[..i].contains(&s))
            && self
                .dropped
                .iter()
                .enumerate()
                .all(|(i, &s)| issued(s) && !self.dropped[..i].contains(&s))
            && self.adjustments.len() <= MAX_DEVICES
            && self
                .adjustments
                .iter()
                .enumerate()
                .all(|(i, &(src, second))| {
                    issued(src.ship)
                        && !self.adjustments[..i]
                            .iter()
                            .any(|&(r, b)| (r.ship, r.card, b) == (src.ship, src.card, second))
                })
            && self.pending.len() <= self.tokens.len()
            && self.blaze_after.is_none_or(|d| {
                d.kind == DeviceKind::BlazerBomb
                    && issued(d.id)
                    && issued(d.ship)
                    && d.ship < d.id
                    && !self.on_table(d.id)
                    && pose_ok(d.pose)
                    && device::on_mat(d.kind, d.pose)
            })
            && self.pending.iter().enumerate().all(|(i, p)| {
                self.token(p.device)
                    .is_some_and(|d| p.moving.is_none() || d.kind.is_mine())
                    && p.moving.is_none_or(issued)
                    && !self.pending[..i].iter().any(|q| q.device == p.device)
            })
            && self.choice.as_ref().is_none_or(|c| {
                let id = match c.prompt {
                    DevicePrompt::Order => return self.order().as_ref() == Some(c),
                    DevicePrompt::Second { ship, template, .. } => {
                        return self.used.contains(&ship)
                            && c.targets == [ship]
                            && template.valid();
                    }
                    DevicePrompt::Mine(id) | DevicePrompt::Seismic(id) => id,
                };
                self.token(id).is_some_and(|d| {
                    d.owner == c.owner
                        && d.fuses == 0
                        && if matches!(c.prompt, DevicePrompt::Seismic(_)) {
                            d.kind == DeviceKind::SeismicCharge
                        } else {
                            d.kind.is_mine()
                        }
                }) && !c.targets.is_empty()
                    && c.targets.windows(2).all(|p| p[0] < p[1])
                    && self.pending.iter().filter(|p| p.device == id).all(|p| {
                        matches!(c.prompt, DevicePrompt::Mine(_)) && p.confirm && p.moving.is_none()
                    })
            })
    }

    pub(crate) fn valid(&self, state: &GameState) -> bool {
        self.bounded(state.next_id)
            && (matches!(state.phase, Phase::End | Phase::Engagement) || self.deployed.is_empty())
            && (state.phase == Phase::Engagement || self.destroyed_remotes.is_empty())
            && self.relocated.iter().all(|&id| {
                self.remote(id).is_some_and(|d| match state.phase {
                    Phase::Activation | Phase::Engagement => d.kind.is_team(),
                    Phase::System => d.kind == DeviceKind::Drk1,
                    _ => false,
                })
            })
            && (state.phase == Phase::Engagement || !self.tokens.iter().any(|d| d.engaged))
            && (state.phase == Phase::System
                || (self.used.is_empty()
                    && self.adjustments.iter().all(|&(src, second)| {
                        !second
                            && (state.ship(src.ship).is_none()
                                || super::ability::spec(state, src).is_some_and(|a| {
                                    a.when == When::Window(crate::ability::Window::BeforeDrop)
                                }))
                    })))
            && self.adjustments.iter().all(|&(src, second)| {
                state.ship(src.ship).is_none() || adjustment(state, src, second).is_some()
            })
            && (state.phase != Phase::Setup
                || self
                    .tokens
                    .iter()
                    .all(|d| d.kind.is_buoy() && state.ship(d.ship).is_some_and(buoy_carrier))
                    && (state.deployed.is_empty() || buoys_ready(state)))
            && self.tokens.iter().all(|d| {
                state.ship(d.id).is_none()
                    && state.ship(d.ship).is_none_or(|s| s.owner == d.owner)
                    && (d.kind.is_buoy()
                        || d.kind.obstacle().is_some()
                        || program(state, d.owner, d.kind).is_some())
            })
            && self.choice.as_ref().is_none_or(|c| match c.prompt {
                DevicePrompt::Order => true,
                DevicePrompt::Second { ship, .. } => {
                    state.phase == Phase::System
                        && state.ship(ship).is_none_or(|s| s.owner == c.owner)
                }
                DevicePrompt::Seismic(id) | DevicePrompt::Mine(id) => self
                    .token(id)
                    .is_some_and(|d| c.targets == targets(state, *d)),
            })
            && (self.pending.is_empty() || self.choice.is_some() || state.abilities.busy())
            && (self.blaze_after.is_none() || state.abilities.busy())
    }
}

/// Zablokowane karty mają w tekście zakaz odzyskiwania ładunków.
pub(super) fn cannot_reload(xws: &str) -> bool {
    matches!(
        xws,
        "connernets"
            | "proximitymines"
            | "clustermines"
            | "electroprotonbomb"
            | "electrochaffmissiles"
            | "discordmissiles"
            | "drk1probedroids"
            | "contrabandcybernetics"
            | "feedbackemitter-battleoverendor"
            | "l337-crew"
            | "clanwrencommandos"
            | "deathwatchcommandos"
            | "imperialsupercommandos"
            | "mandaloriansupercommandos"
            | "niteowlcommandos"
    )
}

fn decloak(m: ActionMove) -> bool {
    matches!(
        m,
        ActionMove::Decloak { .. }
            | ActionMove::EchoDecloak { .. }
            | ActionMove::DecloakForward
            | ActionMove::EchoDecloakForward { .. }
    )
}

pub(super) fn validate(state: &GameState, actor: PlayerId, a: &Action) -> Result<(), RuleError> {
    match a {
        Action::Undo
        | Action::Chat { .. }
        | Action::RollContribute { .. }
        | Action::RollReveal { .. }
        | Action::DropCache { .. }
        | Action::ForgetKnowledge { .. } => Ok(()),
        Action::PlaceBuoy {
            ship,
            center,
            heading,
        } => check_buoy(state, actor, *ship, Pose::new(center.x, center.y, *heading)).map(|_| ()),
        Action::ResolveDevice { target }
            if state
                .devices
                .choice
                .as_ref()
                .is_some_and(|c| c.owner == actor && c.targets.contains(target))
                && !state.abilities.busy()
                && state.pending.is_empty() =>
        {
            Ok(())
        }
        Action::ResolveDevice { .. } => Err(RuleError::ChooseDeviceTarget),
        Action::UseCardAbility {
            ship,
            card,
            ability,
        } if state.devices.between_devices()
            && super::ability::spec(
                state,
                AbilityRef {
                    ship: *ship,
                    card: *card,
                    ability: *ability,
                },
            )
            .is_some_and(|a| {
                matches!(
                    a.when,
                    When::Event(..) | When::Window(crate::ability::Window::BeforeDetonation)
                )
            }) =>
        {
            Ok(())
        }
        Action::AbilityInput { .. } | Action::RollCommit { .. } | Action::ResolveJam { .. }
            if state.abilities.busy() || !state.pending.is_empty() =>
        {
            Ok(())
        }
        Action::PerformAction { ship, action, .. }
            if state.devices.between_devices()
                && super::ability::grant_for(state, *ship, Some(action.kind().into()))
                    .is_some() =>
        {
            Ok(())
        }
        Action::ExecuteActionMove { ship, action_move }
            if state.devices.between_devices()
                && super::ability::grant_for(
                    state,
                    *ship,
                    crate::squad::BarKind::from_move(*action_move),
                )
                .is_some() =>
        {
            Ok(())
        }
        _ if state.devices.choice.is_some() => Err(RuleError::ChooseDeviceTarget),
        Action::ExecuteActionMove { ship, action_move }
        | Action::PerformAction {
            ship,
            action: ShipAction::Reposition(action_move),
            ..
        } if decloak(*action_move) && state.phase != Phase::Setup => {
            if state.phase != Phase::System {
                return Err(RuleError::WrongPhase);
            }
            if state.devices.used.contains(ship) {
                return Err(RuleError::DeviceUsed);
            }
            if state.ship(*ship).is_some_and(|s| !tokens::cloaked(s)) {
                return Err(RuleError::NotCloaked);
            }
            if matches!(
                action_move,
                ActionMove::Decloak { .. } | ActionMove::DecloakForward
            ) && super::ability::steps_move::bank_decloak(state, *ship)
            {
                return Err(RuleError::NotGranted { ship: *ship });
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn plate(ship: &Ship) -> Shape {
    let base = ship_shape(ship.pose, ship.size);
    Shape::new(vec![base.parts()[0].clone()])
}

pub(super) fn lock_distance(st: &GameState, target: ObjectId, ship: &Ship) -> Option<i64> {
    if let Some(d) = st.devices.token(target) {
        return Some(device::ship_distance_um(
            d.kind, d.pose, ship.pose, ship.size,
        ));
    }
    Some(plate(ship).distance_um(&st.obstacles.token(target)?.shape()?))
}

pub(crate) fn program(st: &GameState, player: PlayerId, kind: DeviceKind) -> Option<&[Step]> {
    let card = st.player(player).extras.iter().find(|x| {
        x.kind
            == if kind.is_remote() {
                ExtraKind::Remote
            } else {
                ExtraKind::Device
            }
            && x.xws == kind.xws()
    })?;
    let [a] = card.program.abilities.as_slice() else {
        return None;
    };
    (a.mode == Mode::Must
        && a.when
            == When::Event(
                if kind.is_remote() {
                    Ev::Overlapped
                } else {
                    Ev::Detonated
                },
                Subject::This,
            )
        && a.cost.is_empty()
        && a.targets.is_empty()
        && !a.steps.is_empty()
        && a.cond == crate::ability::Cond::True
        && super::ability::supported(a))
    .then_some(&a.steps)
}

fn denied(reason: AbilityDeny) -> ActionError {
    ActionError::AbilityDenied { reason }
}

fn available(state: &GameState, id: ObjectId) -> Result<&Ship, ActionError> {
    let ship = state.ship(id).ok_or(ActionError::UnknownObject(id))?;
    if state.phase != Phase::System {
        return Err(RuleError::WrongPhase.into());
    }
    if destroyed(ship) {
        return Err(RuleError::ShipDestroyed { ship: id }.into());
    }
    if state.devices.used.contains(&id) {
        return Err(RuleError::DeviceUsed.into());
    }
    Ok(ship)
}

fn bomb_cards(state: &GameState, ship: &Ship) -> Vec<(CardSlot, DeviceKind)> {
    let Some(c) = &ship.card else {
        return Vec::new();
    };
    c.upgrades
        .iter()
        .enumerate()
        .filter_map(|(i, u)| {
            let card = CardSlot::Upgrade(i as u8);
            let kind = super::ability::program(state, ship, card)?
                .abilities
                .iter()
                .flat_map(|a| &a.steps)
                .find_map(|s| match s {
                    Step::Drop { kind, .. } if kind.is_bomb() && kind.upgrade() == u.card.xws => {
                        Some(*kind)
                    }
                    _ => None,
                })?;
            (ship.counter(Counter::UpgradeCharges(i as u8)) > 0
                && program(state, ship.owner, kind).is_some())
            .then_some((card, kind))
        })
        .collect()
}

fn adjustment(st: &GameState, src: AbilityRef, second: bool) -> Option<DeviceChange> {
    match super::ability::spec(st, src)?.steps.as_slice() {
        [Step::AdjustDevice { change, second: b }] if *b == second => Some(*change),
        _ => None,
    }
}

// Dwa modyfikatory Trajectory Simulator dotyczą tylko pary detonatorów.
// Pojedynczą bombę wystawia osobny krok LaunchBomb.
fn suitable_adjustment(state: &GameState, ship: &Ship, change: DeviceChange, second: bool) -> bool {
    let required = if second || change == DeviceChange::LaunchFive {
        2
    } else {
        1
    };
    ship.card
        .iter()
        .flat_map(|c| &c.upgrades)
        .enumerate()
        .any(|(i, _)| {
            let i = i as u8;
            ship.counter(Counter::UpgradeCharges(i)) >= required
                && super::ability::program(state, ship, CardSlot::Upgrade(i)).is_some_and(|p| {
                    p.abilities.iter().any(|a| {
                        a.steps
                            .iter()
                            .filter(|s| match change {
                                DeviceChange::LaunchFive => matches!(
                                    s,
                                    Step::Drop {
                                        kind: DeviceKind::ThermalDetonator,
                                        ..
                                    }
                                ),
                                DeviceChange::TouchBomb => {
                                    matches!(s, Step::Drop { kind, .. } if kind.is_bomb())
                                }
                                _ => matches!(
                                    s,
                                    Step::DropCommando { .. }
                                        | Step::Drop { .. }
                                        | Step::Launch { .. }
                                        | Step::PlaceObstacle {
                                            kind: DeviceKind::ElectroChaff,
                                            ..
                                        }
                                ),
                            })
                            .count()
                            >= usize::from(required)
                    })
                })
        })
}

fn adjusted(
    st: &GameState,
    ship: ObjectId,
    kind: DeviceKind,
    mut p: Placement,
    second: bool,
) -> Result<Placement, ActionError> {
    use DeviceChange::*;
    // Najpierw ustalamy szablon i prowadnice. Skilled Bombardier zmienia
    // długość wynikowego szablonu, także po zastąpieniu zrzutu przez
    // Trajectory Simulator. Kolejność zaznaczenia kart nie zmienia wyniku.
    let mut speed_change = 0i16;
    for &(src, n) in &st.devices.adjustments {
        if src.ship != ship || n != second {
            continue;
        }
        let drop = p.guides != Guides::Front;
        let m = p.template;
        let one = drop && m == Maneuver::straight(1);
        match adjustment(st, src, n).ok_or(RuleError::DeviceTemplate)? {
            CommandoBank { turn, side } if kind.is_team() && one && p.guides == Guides::Rear => {
                p.template = Maneuver::bank(turn, 1);
                if let Some(side) = side {
                    p.guides = Guides::Side(side);
                }
            }
            TouchBomb if drop && kind.is_bomb() && p.guides == Guides::Rear => {}
            StressBank(dir)
                if drop
                    && m.bearing == Bearing::Straight
                    && st
                        .ship(ship)
                        .is_some_and(|s| s.token_count(Token::Stress) == 0) =>
            {
                p.template = Maneuver::bank(dir, m.speed);
            }
            Bank(dir) if drop && m.bearing == Bearing::Straight => {
                p.template = Maneuver::bank(dir, m.speed)
            }
            BankOne(dir) if one => p.template = Maneuver::bank(dir, 1),
            TurnOne(dir) if one => p.template = Maneuver::turn(dir, 1),
            TurnThree(dir) if one => p.template = Maneuver::turn(dir, 3),
            StraightThree if one => p.template = Maneuver::straight(3),
            Faster => speed_change += 1,
            Slower => speed_change -= 1,
            Launch if p.guides == Guides::Rear => p.guides = Guides::Front,
            LaunchOne if p.guides == Guides::Rear => p = Placement::straight(1, true),
            LaunchFive if kind == DeviceKind::ThermalDetonator && p.guides == Guides::Rear => {
                p = Placement::straight(5, true)
            }
            Side(dir) | PaidSide(dir) if p.guides == Guides::Rear => p.guides = Guides::Side(dir),
            _ => return Err(RuleError::DeviceTemplate.into()),
        }
        if !p.valid() {
            return Err(RuleError::DeviceTemplate.into());
        }
    }
    p.template.speed = u8::try_from(i16::from(p.template.speed) + speed_change)
        .map_err(|_| RuleError::DeviceTemplate)?;
    if !p.valid() {
        return Err(RuleError::DeviceTemplate.into());
    }
    Ok(p)
}

/// Wybór prowadnic nie kosztuje ładunku. Każdy zrzut z Gyro-Cockpit
/// rozliczamy osobno, również przy parze detonatorów i zestawie trzech min.
fn paid_side(st: &GameState, ship: ObjectId, p: Placement, second: bool) -> bool {
    let Guides::Side(dir) = p.guides else {
        return false;
    };
    st.devices.adjustments.iter().any(|&(src, n)| {
        src.ship == ship
            && n == second
            && adjustment(st, src, n) == Some(DeviceChange::PaidSide(dir))
    })
}

fn pose(ship: &Ship, kind: DeviceKind, p: Placement) -> Result<Pose, ActionError> {
    device::place_template(kind, ship.pose, ship.size, p).ok_or(RuleError::DeviceOffBoard.into())
}

fn obstacle_template(
    st: &GameState,
    id: ObjectId,
    kind: DeviceKind,
    bank: Option<crate::geometry::Direction>,
) -> Result<Placement, ActionError> {
    if kind == DeviceKind::ElectroChaff {
        available(st, id)?;
        let template = bank.map_or(Maneuver::straight(4), |dir| Maneuver::bank(dir, 3));
        adjusted(
            st,
            id,
            kind,
            Placement {
                guides: Guides::Front,
                template,
            },
            false,
        )
    } else {
        Ok(Placement::straight(1, false))
    }
}

/// Wszystkie szablony sprawdzamy przed pierwszym kosztem, również obie
/// pozycje detonatorów i trzy żetony z jednego zestawu min.
pub(crate) fn check_steps(
    state: &GameState,
    src: AbilityRef,
    ctx: &RunCtx,
    steps: &[Step],
) -> Result<(), ActionError> {
    let mut count = 0;
    let mut ship_cost = 0;
    let mut first = None;
    let mut pair = false;
    for step in steps {
        match *step {
            Step::DropEquipment(order) => {
                if equipment::offers(state, src.ship, order).is_empty() {
                    return Err(denied(AbilityDeny::CannotPay));
                }
            }
            Step::PlaceProbe => {
                let ship = state
                    .ship(src.ship)
                    .ok_or(ActionError::UnknownObject(src.ship))?;
                if program(state, ship.owner, DeviceKind::Drk1).is_none() {
                    return Err(denied(AbilityDeny::NotImplemented));
                }
                count += 1;
            }
            Step::DropCommando { team, .. } => {
                let ship = available(state, src.ship)?;
                let kind = DeviceKind::Commando(team);
                if program(state, ship.owner, kind).is_none() {
                    return Err(denied(AbilityDeny::NotImplemented));
                }
                let p = adjusted(state, src.ship, kind, Placement::straight(1, false), false)?;
                if paid_side(state, src.ship, p, false) && ship.counter(Counter::Charges) == 0 {
                    return Err(denied(AbilityDeny::CannotPay));
                }
                pose(ship, kind, p)?;
                count += 1;
            }
            Step::LaunchSwarm(bank) => {
                let ship = state
                    .ship(src.ship)
                    .ok_or(ActionError::UnknownObject(src.ship))?;
                if state.phase != Phase::Engagement || state.devices.deployed.contains(&src.ship) {
                    return Err(denied(AbilityDeny::NotNow));
                }
                if program(state, ship.owner, DeviceKind::BuzzSwarm).is_none() {
                    return Err(denied(AbilityDeny::NotImplemented));
                }
                pose(ship, DeviceKind::BuzzSwarm, swarm_template(bank))?;
                count += 1;
            }
            Step::DeployProbe(p) => {
                let ship = state
                    .ship(src.ship)
                    .ok_or(ActionError::UnknownObject(src.ship))?;
                if state.phase != Phase::End || state.devices.deployed.contains(&src.ship) {
                    return Err(denied(AbilityDeny::NotNow));
                }
                if program(state, ship.owner, DeviceKind::Drk1).is_none() {
                    return Err(denied(AbilityDeny::NotImplemented));
                }
                pose(ship, DeviceKind::Drk1, p)?;
                count += 1;
            }
            Step::PlaceObstacle { kind, bank } => {
                let ship = state
                    .ship(src.ship)
                    .ok_or(ActionError::UnknownObject(src.ship))?;
                let p = obstacle_template(state, src.ship, kind, bank)?;
                pose(ship, kind, p)?;
                count += 1;
            }
            Step::Drop { kind, speed } | Step::Launch { kind, speed } => {
                let ship = available(state, src.ship)?;
                if program(state, ship.owner, kind).is_none() {
                    return Err(denied(AbilityDeny::NotImplemented));
                }
                let p = adjusted(
                    state,
                    src.ship,
                    kind,
                    Placement::straight(speed, matches!(step, Step::Launch { .. })),
                    first.is_some(),
                )?;
                ship_cost += u16::from(paid_side(state, src.ship, p, first.is_some()));
                if ship.counter(Counter::Charges) < ship_cost {
                    return Err(denied(AbilityDeny::CannotPay));
                }
                if first == Some(p.template) {
                    return Err(RuleError::DeviceTemplate.into());
                }
                pair = first.is_some();
                first = Some(p.template);
                if !equipment::touching(state, src.ship, pair) {
                    pose(ship, kind, p)?;
                } else if !kind.is_bomb() || p.guides == Guides::Front {
                    return Err(RuleError::DeviceTemplate.into());
                }
                count += if kind == DeviceKind::ClusterMine {
                    3
                } else {
                    1
                };
            }
            Step::LaunchBomb(speed) => {
                let ship = available(state, src.ship)?;
                let choices = bomb_cards(state, ship);
                if choices.is_empty() {
                    return Err(denied(AbilityDeny::CannotPay));
                }
                // Blazer ma inny obrys. Kolejność wyposażenia nie może
                // zablokować drugiej bomby tylko dlatego, że pierwsza nie mieści się na macie.
                let mut fits = false;
                for (_, kind) in choices {
                    let p = adjusted(
                        state,
                        src.ship,
                        kind,
                        Placement::straight(speed, true),
                        false,
                    )?;
                    if pose(ship, kind, p).is_ok() {
                        fits = true;
                        break;
                    }
                }
                if !fits {
                    return Err(RuleError::DeviceOffBoard.into());
                }
                count += 1;
            }
            Step::AdjustDevice { change, second } => {
                let ship = if state.phase == Phase::System {
                    available(state, src.ship)?
                } else if !second && equipment::special_drop(state, src.ship) {
                    state
                        .ship(src.ship)
                        .ok_or(ActionError::UnknownObject(src.ship))?
                } else {
                    return Err(denied(AbilityDeny::NotNow));
                };
                if !state.devices.adjustments.contains(&(src, second))
                    && !suitable_adjustment(state, ship, change, second)
                {
                    return Err(denied(AbilityDeny::CannotPay));
                }
                if state.devices.adjustments.len() >= MAX_DEVICES
                    && !state.devices.adjustments.iter().any(|&(r, b)| {
                        (r.ship, r.card) == (src.ship, src.card)
                            && (b == second || change == DeviceChange::LaunchFive)
                    })
                {
                    return Err(ActionError::TooManyChanges);
                }
            }
            Step::FuseDevice
                if !ctx
                    .device
                    .and_then(|id| state.devices.token(id))
                    .is_some_and(|d| {
                        !d.kind.is_remote()
                            && d.kind.obstacle().is_none()
                            && d.ship == src.ship
                            && d.fuses < u8::MAX
                    }) =>
            {
                return Err(denied(AbilityDeny::NotNow));
            }
            _ => {}
        }
    }
    if count > 0 {
        let launches = state
            .devices
            .adjustments
            .iter()
            .filter(|&&(r, b)| {
                r.ship == src.ship && adjustment(state, r, b) == Some(DeviceChange::LaunchFive)
            })
            .count();
        if pair
            && equipment::stress_bank(state, src.ship, false)
            && equipment::stress_bank(state, src.ship, true)
        {
            return Err(denied(AbilityDeny::Condition));
        }
        if launches > 1 || launches == 1 && !pair {
            return Err(RuleError::DeviceTemplate.into());
        }
        if !pair
            && state
                .devices
                .adjustments
                .iter()
                .any(|&(r, b)| r.ship == src.ship && b)
        {
            return Err(RuleError::DeviceTemplate.into());
        }
        if state.devices.tokens.len() + count > MAX_DEVICES {
            return Err(ActionError::TooManyChanges);
        }
        if state.next_id.checked_add(count as u32).is_none() {
            return Err(ActionError::IdsExhausted);
        }
    }
    Ok(())
}

fn place(
    state: &mut GameState,
    fx: &mut Effects,
    ship: ObjectId,
    kind: DeviceKind,
    placement: Placement,
) -> Result<(), ActionError> {
    place_oriented(state, fx, ship, kind, placement, false)
}

fn place_oriented(
    state: &mut GameState,
    fx: &mut Effects,
    ship: ObjectId,
    kind: DeviceKind,
    placement: Placement,
    front: bool,
) -> Result<(), ActionError> {
    if kind.is_remote()
        && !kind.is_team()
        && (state.phase
            != (if kind == DeviceKind::Drk1 {
                Phase::End
            } else {
                Phase::Engagement
            })
            || state.devices.deployed.contains(&ship))
    {
        return Err(RuleError::DeviceUsed.into());
    }
    let source = state.ship(ship).ok_or(ActionError::UnknownObject(ship))?;
    let center = pose(source, kind, placement)?;
    place_at(state, fx, ship, kind, placement, center, front)
}

fn place_at(
    state: &mut GameState,
    fx: &mut Effects,
    ship: ObjectId,
    kind: DeviceKind,
    placement: Placement,
    mut center: Pose,
    front: bool,
) -> Result<(), ActionError> {
    let count = if kind == DeviceKind::ClusterMine {
        3
    } else {
        1
    };
    if state.devices.tokens.len() + count > MAX_DEVICES {
        return Err(ActionError::TooManyChanges);
    }
    let source = state.ship(ship).ok_or(ActionError::UnknownObject(ship))?;
    let owner = source.owner;
    if kind.obstacle().is_none() && program(state, owner, kind).is_none() {
        return Err(denied(AbilityDeny::NotImplemented));
    }
    // Wybór prowadnic oddziału zmienia kierunek przed wpisaniem zdarzenia.
    if front {
        center = Pose::new(center.x, center.y, center.heading + 180_000);
    }
    let launch = placement.guides == Guides::Front;
    let second = state.devices.used.contains(&ship);
    let stress = equipment::stress_bank(state, ship, second);
    let pay = paid_side(state, ship, placement, second);
    let charges = source.counter(Counter::Charges);
    if pay && charges == 0 {
        return Err(denied(AbilityDeny::CannotPay));
    }
    if kind.is_remote() && !kind.is_team() {
        state.devices.deployed.push(ship);
    } else if kind.is_device() && !second && state.phase == Phase::System {
        state.devices.used.push(ship);
    }
    if kind.is_device() && !state.devices.dropped(ship) {
        state.devices.dropped.push(ship);
    }
    let mut add = |kind: DeviceKind, pose| -> Result<(), ActionError> {
        let id = crate::reducer::new_object_id(state)?;
        let device = Device {
            id,
            kind,
            owner,
            ship,
            pose,
            damage: 0,
            charges: if kind.is_team() { 2 } else { 0 },
            engaged: false,
            fuses: u8::from(matches!(
                kind,
                DeviceKind::ElectroProtonBomb | DeviceKind::ElectroChaff
            )),
        };
        state.devices.tokens.push(device);
        fx.events.push(Event::DevicePlaced {
            ship,
            device,
            launch,
        });
        if kind.obstacle().is_some() {
            super::obstacle_effects::placed(state, device, &mut fx.events);
        } else if kind.is_mine() && !targets(state, device).is_empty() {
            state.devices.pending.push(Trigger {
                device: id,
                moving: None,
                confirm: false,
            });
        }
        Ok(())
    };
    add(kind, center)?;
    if kind == DeviceKind::ClusterMine {
        let [a, _, b] = device::cluster(center);
        add(DeviceKind::ClusterMineSide, a)?;
        add(DeviceKind::ClusterMineSide, b)?;
        simultaneous(state);
    }
    if state.phase != Phase::System {
        state
            .devices
            .adjustments
            .retain(|(src, _)| src.ship != ship);
    }
    if stress {
        super::actions::give(state, owner, ship, Token::Stress, fx)?;
    }
    if pay {
        super::ability::steps_basic::set_counter_fx(state, ship, Counter::Charges, charges - 1, fx);
    }
    Ok(())
}

pub(crate) fn launch_bomb(
    state: &mut GameState,
    fx: &mut Effects,
    id: ObjectId,
    card: CardSlot,
    speed: u8,
) -> Result<(), ActionError> {
    let ship = available(state, id)?;
    let CardSlot::Upgrade(i) = card else {
        return Err(denied(AbilityDeny::BadInput));
    };
    let Some((_, kind)) = bomb_cards(state, ship)
        .into_iter()
        .find(|(slot, _)| *slot == card)
    else {
        return Err(denied(AbilityDeny::CannotPay));
    };
    let counter = Counter::UpgradeCharges(i);
    let to = ship.counter(counter) - 1;
    let p = adjusted(state, id, kind, Placement::straight(speed, true), false)?;
    place(state, fx, id, kind, p)?;
    super::ability::steps_basic::set_counter_fx(state, id, counter, to, fx);
    Ok(())
}

fn fuse(d: &mut Device, fuses: u8, fx: &mut Effects) {
    let from = d.fuses;
    d.fuses = fuses;
    fx.events.push(Event::FuseChanged {
        device: d.id,
        from,
        fuses,
    });
}

pub(crate) fn exec(st: &mut GameState, fx: &mut Effects, f: &Frame, step: &Step) -> Flow {
    let id = f.src.ship;
    match *step {
        Step::DropEquipment(order) => return equipment::request(st, fx, f, order),
        Step::RelocateTeam
        | Step::RemoveDevice
        | Step::FinishActivation
        | Step::PlaceProbe
        | Step::RepeatDeviceDie
        | Step::PreventDetonation => return equipment::exec(st, fx, f, step),
        Step::DropCommando { team, front } => {
            let kind = DeviceKind::Commando(team);
            let Ok(p) = adjusted(st, id, kind, Placement::straight(1, false), false) else {
                return Flow::Abort;
            };
            if place_oriented(st, fx, id, kind, p, front).is_err() {
                return Flow::Abort;
            }
            let d = *st.devices.tokens.last().expect("just placed a team");
            team_placed(st, d);
        }
        Step::LaunchSwarm(bank) => {
            if place(st, fx, id, DeviceKind::BuzzSwarm, swarm_template(bank)).is_err() {
                return Flow::Abort;
            }
        }
        Step::AlignSwarm(front) => return align_swarm(st, fx, f, front),
        Step::DeployProbe(p) => {
            if place(st, fx, id, DeviceKind::Drk1, p).is_err() {
                return Flow::Abort;
            }
        }
        Step::DamageRemote(ref n) => {
            if let Some(target) = f.ctx.device
                && matches!(f.src.card, CardSlot::Device(_))
            {
                let hits = (super::ability::eval::Env {
                    st,
                    src: f.src,
                    owner: f.owner,
                    ctx: &f.ctx,
                })
                .num(n)
                .clamp(0, 2);
                hit_remote(st, target, hits as u16, fx);
            }
        }
        Step::PlaceObstacle { kind, bank } => {
            if obstacle_template(st, id, kind, bank)
                .and_then(|p| place(st, fx, id, kind, p))
                .is_err()
            {
                return Flow::Abort;
            }
        }
        Step::AdjustDevice { change, second } => {
            let list = &mut st.devices.adjustments;
            let clear = list.contains(&(f.src, second));
            // Jedną kartą Trajectory Simulator można zastąpić tylko jeden
            // szablon pary. Zmiana kolejności przenosi zaznaczenie.
            list.retain(|&(r, b)| {
                (r.ship, r.card) != (id, f.src.card)
                    || (b != second && change != DeviceChange::LaunchFive)
            });
            if !clear {
                list.push((f.src, second));
            }
        }
        Step::Drop { kind, speed } | Step::Launch { kind, speed } => {
            let second = st.devices.used.contains(&id);
            let Ok(template) = adjusted(
                st,
                id,
                kind,
                Placement::straight(speed, matches!(step, Step::Launch { .. })),
                second,
            ) else {
                return Flow::Abort;
            };
            if equipment::touching(st, id, second) {
                return Flow::Wait(f.owner, Wait::DevicePosition(kind));
            }
            if second && kind == DeviceKind::ThermalDetonator {
                st.devices.choice = Some(DeviceChoice {
                    prompt: DevicePrompt::Second {
                        ship: id,
                        template,
                        card: f.src.card,
                    },
                    owner: f.owner,
                    targets: vec![id],
                });
            } else if place(st, fx, id, kind, template).is_err() {
                return Flow::Abort;
            }
        }
        Step::LaunchBomb(speed) => {
            let Some(ship) = st.ship(id) else {
                return Flow::Abort;
            };
            let cards = bomb_cards(st, ship)
                .into_iter()
                .map(|(slot, _)| slot)
                .collect::<Vec<_>>();
            match cards.as_slice() {
                [] => return Flow::Abort,
                [c] => {
                    if launch_bomb(st, fx, id, *c, speed).is_err() {
                        return Flow::Abort;
                    }
                }
                _ => return Flow::Wait(f.owner, Wait::Card { ship: id, cards }),
            }
        }
        Step::FuseDevice => {
            let Some(d) = st
                .devices
                .tokens
                .iter_mut()
                .find(|d| Some(d.id) == f.ctx.device)
            else {
                return Flow::Abort;
            };
            fuse(d, d.fuses.saturating_add(1), fx);
        }
        _ => return Flow::Abort,
    }
    Flow::Next
}

/// Zbierz kontakty z rzeczywiście użytą częścią szablonu przed zdjęciem
/// statku lub zmianą fazy. Obowiązki za zderzenie nie mogą się wyprzedzić.
pub(crate) fn moved(
    state: &mut GameState,
    id: ObjectId,
    start: Pose,
    m: Move,
    result: &MoveResult,
) -> Effects {
    let mut fx = Effects {
        events: Vec::new(),
        ops: Vec::new(),
    };
    if state.phase == Phase::Setup || result.kind == MoveKind::Blocked {
        return fx;
    }
    let Some(ship) = state.ships.get_mut(&id) else {
        return fx;
    };
    if matches!(m, Move::Action(a) if decloak(a)) {
        if state.phase == Phase::System {
            state.devices.used.push(id);
        }
        tokens::lose(ship, id, Token::Cloak, &mut fx);
        fx.events.push(Event::Decloaked { ship: id });
    }
    let (owner, size, end) = (ship.owner, ship.size, ship.pose);
    for d in &state.devices.tokens {
        let contact = match d.kind {
            DeviceKind::Drk1 => {
                matches!(m, Move::Maneuver(_)) && device::overlaps_ship(d.kind, d.pose, end, size)
            }
            DeviceKind::Commando(_) => device::overlaps_ship(d.kind, d.pose, end, size),
            DeviceKind::BuzzSwarm => device::hit_in_move(d.kind, d.pose, start, size, m, result),
            _ => false,
        };
        if d.owner != owner
            && contact
            && let Some(steps) = program(state, d.owner, d.kind)
            && state.abilities.queue.len() < super::ability::MAX_QUEUE
        {
            state.abilities.queue.push(Queued {
                src: AbilityRef {
                    ship: id,
                    card: CardSlot::Device(d.kind),
                    ability: 0,
                },
                owner: if d.kind == DeviceKind::BuzzSwarm {
                    d.owner
                } else {
                    owner
                },
                ctx: RunCtx {
                    device: Some(d.id),
                    ..Default::default()
                },
                steps: Some(steps.to_vec()),
            });
        }
    }
    let mut hits = state
        .devices
        .tokens
        .iter()
        .filter(|d| d.kind.is_mine() && device::hit_in_move(d.kind, d.pose, start, size, m, result))
        .map(|d| (device::ship_distance_um(d.kind, d.pose, start, size), d.id))
        .collect::<Vec<_>>();
    hits.sort_unstable();
    for (_, device) in hits {
        state.devices.pending.push(Trigger {
            device,
            moving: Some(id),
            confirm: false,
        });
    }
    simultaneous(state);
    fx
}

/// RR FAQ, Devices. Najpierw rozstrzyga pierwszy gracz, w ramach swojej
/// grupy każdy sam wybiera kolejność. Numer tylko porządkuje listę w UI.
fn simultaneous(st: &mut GameState) {
    if st.devices.pending.len() < 2 {
        return;
    }
    let first = st.first_player.unwrap_or(PlayerId::Host);
    let devices = &st.devices.tokens;
    st.devices.pending.sort_by_key(|t| {
        (
            !devices.iter().any(|d| d.id == t.device && d.owner == first),
            t.device,
        )
    });
    for t in &mut st.devices.pending {
        t.confirm = true;
    }
}

/// Wywołanie raz na koniec aktywacji, także przy powrocie po rzucie.
pub(super) fn bombs(st: &mut GameState) {
    let bombs = st
        .devices
        .tokens
        .iter()
        .filter(|d| d.kind.is_bomb())
        .collect::<Vec<_>>();
    st.devices
        .pending
        .extend(bombs.into_iter().map(|d| Trigger {
            device: d.id,
            moving: None,
            confirm: false,
        }));
    simultaneous(st);
}

fn targets(st: &GameState, d: Device) -> Vec<ObjectId> {
    if d.kind == DeviceKind::SeismicCharge {
        let mut ids: Vec<_> = obstacle::shapes(st)
            .filter(|(_, s)| device::distance_um(d.kind, d.pose, s) <= RANGE_BAND_UM)
            .map(|(id, _)| id)
            .collect();
        ids.sort_unstable();
        return ids;
    }
    let range = if d.kind == DeviceKind::ElectroProtonBomb {
        2
    } else {
        1
    };
    st.ships
        .iter()
        .filter(|(_, s)| {
            !destroyed(s)
                && if d.kind.is_mine() {
                    device::overlaps_ship(d.kind, d.pose, s.pose, s.size)
                } else {
                    device::ship_distance_um(d.kind, d.pose, s.pose, s.size)
                        <= range * RANGE_BAND_UM
                }
        })
        .map(|(&id, _)| id)
        .collect()
}

/// Wywołuje silnik zdolności dopiero na pustym stosie, w szczególności
/// dopiero po zakończeniu całej poprzedniej detonacji i rzutów za nią.
pub(super) fn advance(st: &mut GameState, fx: &mut Effects) -> bool {
    if let Some(bomb) = st.devices.blaze_after.take() {
        let Ok(id) = crate::reducer::new_object_id(st) else {
            fx.events.push(Event::AbilityOverflow {
                ship: bomb.ship,
                card: CardSlot::Device(bomb.kind),
                ability: 0,
            });
            return true;
        };
        let blaze = Device {
            id,
            kind: DeviceKind::Blaze,
            fuses: 1,
            pose: crate::geometry::special_obstacle::blaze(bomb.pose),
            ..bomb
        };
        st.devices.tokens.push(blaze);
        fx.events.push(Event::DevicePlaced {
            ship: blaze.ship,
            device: blaze,
            launch: false,
        });
        super::obstacle_effects::placed(st, blaze, &mut fx.events);
        return true;
    }
    if st.devices.choice.is_some() || st.devices.pending.is_empty() {
        return false;
    }
    // Dostęp do neutralnego potwierdzenia przed pojedynczą detonacją.
    // Przy kilku żetonach używamy tej samej kolejki i tego samego wyboru.
    if !st.devices.pending[0].confirm
        && let Some(d) = st.devices.token(st.devices.pending[0].device)
        && d.fuses == 0
        && equipment::controller(st, d.owner)
    {
        st.devices.pending[0].confirm = true;
    }
    // FAQ RR s. 35. Właściciel przypisuje cele wszystkim żetonom zestawu
    // przed pierwszym rzutem. Późniejsze przemieszczenie nie zmienia celu.
    for i in 0..st.devices.pending.len() {
        let trigger = st.devices.pending[i];
        if trigger.confirm
            && trigger.moving.is_none()
            && let Some(&mine) = st.devices.token(trigger.device)
            && mine.kind.is_mine()
            && mine.fuses == 0
        {
            let targets = targets(st, mine);
            if targets.len() > 1 {
                st.devices.choice = Some(DeviceChoice {
                    prompt: DevicePrompt::Mine(mine.id),
                    owner: mine.owner,
                    targets,
                });
                return false;
            }
            st.devices.pending[i].moving = targets.first().copied();
        }
    }
    if let Some(choice) = st.devices.order() {
        st.devices.choice = Some(choice);
        return false;
    }
    let trigger = st.devices.pending.remove(0);
    trigger_device(st, trigger, fx)
}

fn trigger_device(st: &mut GameState, trigger: Trigger, fx: &mut Effects) -> bool {
    let Some(d) = st
        .devices
        .tokens
        .iter_mut()
        .find(|d| d.id == trigger.device)
    else {
        return true;
    };
    if d.fuses > 0 {
        fuse(d, d.fuses - 1, fx);
        return true;
    }
    let d = *d;
    let targets = match trigger.moving {
        Some(id) => vec![id],
        None => targets(st, d),
    };
    let obstacle = d.kind == DeviceKind::SeismicCharge;
    if (obstacle && !targets.is_empty()) || (d.kind.is_mine() && targets.len() > 1) {
        st.devices.choice = Some(DeviceChoice {
            prompt: if obstacle {
                DevicePrompt::Seismic(d.id)
            } else {
                DevicePrompt::Mine(d.id)
            },
            owner: d.owner,
            targets,
        });
        return false;
    }
    detonate(st, d, targets, fx);
    true
}

pub(crate) fn resolve(
    state: &mut GameState,
    target: ObjectId,
    fx: &mut Effects,
) -> Result<(), ActionError> {
    let choice = state
        .devices
        .choice
        .take()
        .ok_or(RuleError::ChooseDeviceTarget)?;
    let id = match choice.prompt {
        DevicePrompt::Second {
            ship,
            template,
            card,
        } => {
            let Some(s) = state.ship(ship) else {
                return Ok(());
            };
            if destroyed(s)
                || pose(s, DeviceKind::ThermalDetonator, template).is_err()
                || (paid_side(state, ship, template, true) && s.counter(Counter::Charges) == 0)
            {
                // Między zrzutami statek mógł się przesunąć albo stracić ostatni
                // ładunek na Gyro-Cockpit. Zwróć tylko niewykorzystany detonator.
                if let Some((counter, max)) = super::ability::eval::charge_slot(s, card) {
                    let value = s.counter(counter).saturating_add(1).min(max);
                    super::ability::steps_basic::set_counter_fx(state, ship, counter, value, fx);
                }
            } else {
                place(state, fx, ship, DeviceKind::ThermalDetonator, template)?;
            }
            return Ok(());
        }
        DevicePrompt::Order => {
            let i = state
                .devices
                .pending
                .iter()
                .position(|p| p.device == target)
                .ok_or(RuleError::ChooseDeviceTarget)?;
            let trigger = state.devices.pending.remove(i);
            trigger_device(state, trigger, fx);
            return Ok(());
        }
        DevicePrompt::Mine(id) => {
            if let Some(t) = state.devices.pending.iter_mut().find(|t| t.device == id) {
                t.moving = Some(target);
                return Ok(());
            }
            id
        }
        DevicePrompt::Seismic(id) => id,
    };
    let d = *state
        .devices
        .token(id)
        .ok_or(RuleError::ChooseDeviceTarget)?;
    let mut ships = vec![target];
    if matches!(choice.prompt, DevicePrompt::Seismic(_)) {
        let shape = obstacle::shapes(state)
            .find(|(id, _)| *id == target)
            .ok_or(RuleError::ChooseDeviceTarget)?
            .1;
        ships = state
            .ships
            .iter()
            .filter(|(_, s)| !destroyed(s) && shape.distance_um(&plate(s)) <= RANGE_BAND_UM)
            .map(|(&id, _)| id)
            .collect();
        ships.extend(
            state
                .devices
                .tokens
                .iter()
                .filter(|t| {
                    t.kind.is_remote()
                        && device::distance_um(t.kind, t.pose, &shape) <= RANGE_BAND_UM
                })
                .map(|t| t.id),
        );
        // Undo odtwarza operacje od końca. Najpierw musi wrócić cel namierzenia.
        if let Some(rock) = state.obstacles.tokens.iter_mut().find(|t| t.id == target) {
            let pose = rock.pose.take().ok_or(RuleError::ChooseDeviceTarget)?;
            remove_locks(state, target, fx);
            fx.ops.push(UndoOp::ObstacleRemoved { id: target, pose });
            fx.events.push(Event::ObstacleRemoved { obstacle: target });
        } else {
            remove_obstacle(state, target, fx);
        }
    }
    detonate(state, d, ships, fx);
    Ok(())
}

pub(super) fn end_round(st: &mut GameState, fx: &mut Effects) {
    st.devices.dropped.clear();
    st.devices.deployed.clear();
    let ids: Vec<_> = st
        .devices
        .tokens
        .iter()
        .filter(|d| matches!(d.kind, DeviceKind::ElectroChaff | DeviceKind::Blaze))
        .map(|d| (d.fuses, d.id))
        .collect();
    for (fuses, id) in &ids {
        if *fuses == 0 {
            remove_obstacle(st, *id, fx);
        }
    }
    for (fuses, id) in ids {
        if fuses > 0 {
            remove_obstacle(st, id, fx);
        }
    }
}

fn remove_obstacle(st: &mut GameState, id: ObjectId, fx: &mut Effects) {
    let Some(t) = st.devices.tokens.iter_mut().find(|t| t.id == id) else {
        return;
    };
    if t.fuses > 0 {
        fuse(t, t.fuses - 1, fx);
    } else {
        let device = *t;
        st.devices.tokens.retain(|d| d.id != id);
        remove_locks(st, id, fx);
        fx.events.push(Event::PlacedObstacleRemoved { device });
    }
}

fn remove_locks(st: &mut GameState, target: ObjectId, fx: &mut Effects) {
    st.reserve.forget_locks(target);
    let lock = Token::Lock { target };
    for (&id, s) in &mut st.ships {
        for _ in 0..s.token_count(lock) {
            tokens::lose(s, id, lock, fx);
        }
    }
}

pub fn buoy_carrier(ship: &Ship) -> bool {
    ship.card
        .as_ref()
        .is_some_and(|c| c.upgrades.iter().any(|u| u.card.xws == "sensorbuoysuite"))
}

fn buoy_count(st: &GameState, ship: ObjectId) -> usize {
    st.devices
        .tokens
        .iter()
        .filter(|d| d.ship == ship && d.kind.is_buoy())
        .count()
}

pub(super) fn buoys_ready(st: &GameState) -> bool {
    st.ships
        .iter()
        .all(|(&id, s)| !buoy_carrier(s) || buoy_count(st, id) == 2)
}

fn buoy_position(pose: Pose) -> bool {
    device::outline(DeviceKind::RedBuoy, pose)
        .iter()
        .all(|p| libm::round(p.x.abs().max(p.y.abs()) * 1000.) < 257_200.)
}

fn check_buoy(
    st: &GameState,
    actor: PlayerId,
    ship: ObjectId,
    pose: Pose,
) -> Result<DeviceKind, RuleError> {
    if st.phase != Phase::Setup || !st.deployed.is_empty() || st.abilities.busy() {
        return Err(RuleError::WrongPhase);
    }
    if !st.obstacles.ready() {
        return Err(RuleError::PlaceObstacles);
    }
    if !st
        .ship(ship)
        .is_some_and(|s| s.owner == actor && buoy_carrier(s))
    {
        return Err(RuleError::DeployOwner);
    }
    // Obie karty mają ten sam moment przed rozstawieniem sił. Pierwszy
    // gracz rozpatruje całą swoją kartę, łącznie z drugą boją.
    if st
        .ships
        .iter()
        .any(|(&id, s)| s.owner != actor && buoy_carrier(s) && buoy_count(st, id) < 2)
    {
        if st.first_player_roll().is_some() || st.first_player.is_none() {
            return Err(RuleError::FirstPlayerMissing);
        }
        if st.first_player != Some(actor) {
            return Err(RuleError::BuoyTurn);
        }
    }
    if !buoy_position(pose) {
        return Err(RuleError::BuoyEdge);
    }
    match buoy_count(st, ship) {
        0 => Ok(DeviceKind::RedBuoy),
        1 => Ok(DeviceKind::BlueBuoy),
        _ => Err(RuleError::DeviceUsed),
    }
}

pub(crate) fn place_buoy(
    st: &mut GameState,
    actor: PlayerId,
    ship: ObjectId,
    center: super::Point,
    heading: i32,
) -> Result<Device, ActionError> {
    let pose = Pose::new(center.x, center.y, heading);
    let kind = check_buoy(st, actor, ship, pose)?;
    if st.devices.tokens.len() >= MAX_DEVICES {
        return Err(ActionError::TooManyChanges);
    }
    let id = crate::reducer::new_object_id(st)?;
    let d = Device {
        id,
        owner: actor,
        ship,
        pose,
        kind,
        damage: 0,
        charges: 0,
        engaged: false,
        fuses: 0,
    };
    st.devices.tokens.push(d);
    Ok(d)
}

fn swarm_template(bank: Option<crate::geometry::Direction>) -> Placement {
    Placement {
        guides: Guides::Front,
        template: bank.map_or(Maneuver::straight(3), |b| Maneuver::bank(b, 3)),
    }
}

fn align_swarm(st: &mut GameState, fx: &mut Effects, f: &Frame, front: bool) -> Flow {
    let Some(d) = f
        .ctx
        .device
        .and_then(|id| st.devices.remote(id))
        .copied()
        .filter(|d| {
            d.kind == DeviceKind::BuzzSwarm
                && d.owner == f.owner
                && f.src.card == CardSlot::Device(d.kind)
        })
    else {
        return Flow::Abort;
    };
    let Some(ship) = st.ship(f.src.ship) else {
        return Flow::Next;
    };
    let pose = [front, !front]
        .into_iter()
        .map(|side| device::swarm_at(ship.pose, ship.size, side))
        .find(|&p| {
            let shape = device::shape(d.kind, p);
            !st.ships
                .iter()
                .any(|(&id, s)| id != f.src.ship && shape.overlaps(&ship_shape(s.pose, s.size)))
                && !obstacle::shapes(st).any(|(_, s)| shape.overlaps(&s))
                && !st.devices.tokens.iter().any(|t| {
                    t.id != d.id
                        && t.kind.obstacle().is_none()
                        && shape.overlaps(&device::shape(t.kind, t.pose))
                })
        });
    let Some(pose) = pose else {
        destroy_remote(st, d.id, fx);
        use crate::ability::{Num, ShipRef};
        return Flow::Push(Box::new(super::ability::run::child(
            f,
            vec![],
            vec![Step::Damage {
                who: ShipRef::This,
                hits: Num::N(1),
                crits: Num::N(0),
            }],
        )));
    };
    let shape = device::shape(d.kind, pose);
    fx.events
        .push(Event::RemoteRelocated { device: d.id, pose });
    if !device::on_mat(d.kind, pose)
        || st.devices.tokens.iter().any(|b| {
            b.kind == DeviceKind::Blaze && device::distance_um(b.kind, b.pose, &shape) == 0
        })
    {
        destroy_remote(st, d.id, fx);
    } else {
        st.devices
            .tokens
            .iter_mut()
            .find(|t| t.id == d.id)
            .unwrap()
            .pose = pose;
    }
    Flow::Next
}

/// Przy inicjatywie 0 po statkach, przed usunięciem jednostek z ognia jednoczesnego.
pub(crate) fn swarms(st: &mut GameState, fx: &mut Effects) {
    use crate::ability::{Num, ShipRef};
    let first = st.first_player.unwrap_or(PlayerId::Host);
    for player in [first, first.opponent()] {
        for d in st
            .devices
            .tokens
            .iter()
            .filter(|d| d.kind == DeviceKind::BuzzSwarm && d.owner == player)
        {
            for (&id, s) in &st.ships {
                if s.owner == d.owner
                    || destroyed(s)
                    || device::ship_distance_um(d.kind, d.pose, s.pose, s.size) != 0
                {
                    continue;
                }
                let src = AbilityRef {
                    ship: id,
                    card: CardSlot::Device(d.kind),
                    ability: 0,
                };
                if st.abilities.queue.len() >= super::ability::MAX_QUEUE {
                    fx.events.push(Event::AbilityOverflow {
                        ship: id,
                        card: src.card,
                        ability: 0,
                    });
                    continue;
                }
                st.abilities.queue.push(Queued {
                    src,
                    owner: s.owner,
                    ctx: RunCtx {
                        device: Some(d.id),
                        ..Default::default()
                    },
                    steps: Some(vec![Step::Damage {
                        who: ShipRef::This,
                        hits: Num::N(0),
                        crits: Num::N(1),
                    }]),
                });
            }
        }
    }
}

fn destroy_remote(st: &mut GameState, id: ObjectId, fx: &mut Effects) {
    st.devices.destroyed_remotes.retain(|&n| n != id);
    if st.devices.remote(id).is_none() {
        return;
    }
    st.devices.tokens.retain(|d| d.id != id);
    st.devices.relocated.retain(|&n| n != id);
    remove_locks(st, id, fx);
    fx.events.push(Event::RemoteDestroyed { device: id });
}

pub(super) fn clear_destroyed(st: &mut GameState, fx: &mut Effects) {
    st.devices.deployed.clear();
    for d in &mut st.devices.tokens {
        d.engaged = false;
    }
    for id in std::mem::take(&mut st.devices.destroyed_remotes) {
        destroy_remote(st, id, fx);
    }
}

pub(super) fn hit_remote(st: &mut GameState, id: ObjectId, hits: u16, fx: &mut Effects) {
    if hits == 0 {
        return;
    }
    let Some(t) = st
        .devices
        .tokens
        .iter_mut()
        .find(|t| t.id == id && t.kind.is_remote())
    else {
        return;
    };
    if hits < u16::from(t.kind.hull() - t.damage) {
        t.damage += hits as u8;
        return;
    }
    t.damage = t.kind.hull();
    let initiative = t.kind.initiative();
    let simultaneous = st.phase == Phase::Engagement
        && st.attack.as_ref().is_some_and(|a| {
            a.defender == id
                && super::initiative::engagement_value(st, a.attacker) == Some(initiative)
        });
    if simultaneous {
        if !st.devices.destroyed_remotes.contains(&id) {
            st.devices.destroyed_remotes.push(id);
        }
    } else {
        destroy_remote(st, id, fx);
    }
}

// Obiekt trafiony przy I2 znika po zamknięciu I2, przed kolejną inicjatywą.
// Rój przy I0 musi jeszcze rozliczyć swój skutek na końcu walki.
pub(crate) fn finish_teams(st: &mut GameState, fx: &mut Effects) {
    if st.devices.destroyed_remotes.is_empty() || st.attack.is_some() || st.abilities.busy() {
        return;
    }
    let queue = super::initiative::queue(st);
    for id in st.devices.destroyed_remotes.clone() {
        if let Some(d) = st.devices.remote(id)
            && d.kind.is_team()
            && !queue
                .iter()
                .any(|item| !item.done && item.initiative == d.kind.initiative())
        {
            destroy_remote(st, id, fx);
        }
    }
}

pub(crate) fn team_engaged(
    st: &mut GameState,
    id: ObjectId,
    actor: PlayerId,
    attack: bool,
) -> Result<bool, ActionError> {
    let Some(d) = st
        .devices
        .tokens
        .iter_mut()
        .find(|d| d.id == id && d.kind.is_team())
    else {
        return Ok(false);
    };
    if d.owner != actor {
        return Err(ActionError::NotOwner(id));
    }
    if st.phase != Phase::Engagement || d.engaged {
        return Err(RuleError::NotYourTurn { ship: id }.into());
    }
    if attack {
        d.charges = d
            .charges
            .checked_sub(1)
            .ok_or(RuleError::CannotPayWeapon { ship: id, cost: 1 })?;
    }
    d.engaged = true;
    Ok(true)
}

fn team_placed(st: &mut GameState, d: Device) {
    // RR s. 28. Każdy przykryty przeciwnik rozlicza ten sam efekt co po ruchu.
    if let Some(steps) = program(st, d.owner, d.kind).map(<[Step]>::to_vec) {
        for (&ship, s) in &st.ships {
            if s.owner != d.owner
                && device::overlaps_ship(d.kind, d.pose, s.pose, s.size)
                && st.abilities.queue.len() < super::ability::MAX_QUEUE
            {
                st.abilities.queue.push(Queued {
                    src: AbilityRef {
                        ship,
                        card: CardSlot::Device(d.kind),
                        ability: 0,
                    },
                    owner: s.owner,
                    ctx: RunCtx {
                        device: Some(d.id),
                        ..Default::default()
                    },
                    steps: Some(steps.clone()),
                });
            }
        }
    }
}

fn touches_blaze(st: &GameState, kind: DeviceKind, pose: Pose) -> bool {
    let shape = device::shape(kind, pose);
    st.devices
        .tokens
        .iter()
        .any(|b| b.kind == DeviceKind::Blaze && device::distance_um(b.kind, b.pose, &shape) == 0)
}

pub(crate) fn relocate_team(
    st: &mut GameState,
    actor: PlayerId,
    id: ObjectId,
    template: Option<Maneuver>,
) -> Result<Effects, ActionError> {
    if !matches!(st.phase, Phase::Activation | Phase::Engagement) || !st.abilities.phase_start {
        return Err(denied(AbilityDeny::NotNow));
    }
    let d = st
        .devices
        .remote(id)
        .copied()
        .filter(|d| d.kind.is_team())
        .ok_or(ActionError::InvalidTarget(id))?;
    if d.owner != actor {
        return Err(ActionError::NotOwner(id));
    }
    if st.devices.relocated.contains(&id) || st.abilities.busy() || !st.pending.is_empty() {
        return Err(denied(AbilityDeny::NotNow));
    }
    let first = st.first_player.unwrap_or(PlayerId::Host);
    if actor != first
        && st
            .devices
            .tokens
            .iter()
            .any(|t| t.owner == first && t.kind.is_team() && !st.devices.relocated.contains(&t.id))
    {
        return Err(RuleError::NotYourTurn { ship: id }.into());
    }
    let mut fx = Effects {
        events: vec![],
        ops: vec![],
    };
    let Some(template) = template else {
        st.devices.relocated.push(id);
        return Ok(fx);
    };
    let turn = template.direction;
    if template != turn.map_or(Maneuver::straight(2), |dir| Maneuver::turn(dir, 1)) {
        return Err(RuleError::DeviceTemplate.into());
    }
    relocate_group(st, d, turn, true, &mut fx);
    Ok(fx)
}

fn relocate_group(
    st: &mut GameState,
    d: Device,
    turn: Option<crate::geometry::Direction>,
    phase_move: bool,
    fx: &mut Effects,
) {
    let id = d.id;
    let pose = device::relocate_team(d.pose, turn);
    fx.events.push(Event::RemoteRelocated { device: id, pose });
    if device::on_mat(d.kind, pose) {
        let t = st.devices.tokens.iter_mut().find(|t| t.id == id).unwrap();
        t.pose = pose;
        if phase_move {
            st.devices.relocated.push(id);
        }
        team_placed(st, Device { pose, ..d });
        if touches_blaze(st, d.kind, pose) {
            hit_remote(st, d.id, 1, fx);
        }
    } else {
        destroy_remote(st, id, fx);
    }
}

pub(crate) fn relocate(
    st: &mut GameState,
    actor: PlayerId,
    id: ObjectId,
    guide: u8,
    bank: Option<crate::geometry::Direction>,
) -> Result<Effects, ActionError> {
    if st.phase != Phase::System {
        return Err(RuleError::WrongPhase.into());
    }
    if st.devices.relocated.contains(&id) || st.abilities.busy() || !st.pending.is_empty() {
        return Err(denied(AbilityDeny::NotNow));
    }
    let d = st
        .devices
        .remote(id)
        .filter(|d| d.kind == DeviceKind::Drk1)
        .ok_or(ActionError::InvalidTarget(id))?;
    if d.owner != actor {
        return Err(ActionError::NotOwner(id));
    }
    let pose = device::relocate_probe(d.pose, guide, bank).ok_or(RuleError::DeviceTemplate)?;
    let mut fx = Effects {
        events: vec![Event::RemoteRelocated { device: id, pose }],
        ops: vec![],
    };
    let shape = device::shape(d.kind, pose);
    if !device::on_mat(d.kind, pose)
        || st.devices.tokens.iter().any(|b| {
            b.kind == DeviceKind::Blaze && device::distance_um(b.kind, b.pose, &shape) == 0
        })
    {
        destroy_remote(st, id, &mut fx);
    } else {
        st.devices
            .tokens
            .iter_mut()
            .find(|t| t.id == id)
            .unwrap()
            .pose = pose;
        st.devices.relocated.push(id);
    }
    Ok(fx)
}

// Sprawdzenie dopiero po kliknięciu akcji. Sonda nie ma łuku bullseye.
pub(super) fn via_probe(
    st: &GameState,
    owner: PlayerId,
    target: ObjectId,
    allowed: impl Fn(Option<u8>) -> bool,
) -> bool {
    let shape = if let Some(s) = st.ship(target) {
        plate(s)
    } else if let Some(t) = st.devices.token(target) {
        device::shape(t.kind, t.pose)
    } else if let Some(s) = st.obstacles.token(target).and_then(|o| o.shape()) {
        s
    } else {
        return false;
    };
    st.devices.tokens.iter().any(|d| {
        d.kind == DeviceKind::Drk1
            && d.owner == owner
            && allowed(super::range_band(device::distance_um(
                d.kind, d.pose, &shape,
            )))
    })
}

// RR DEVICE. Skutki wobec zdalnych są odrębne od skutków wobec statków.
// W szczególności Ion Bomb zadaje obrażenie, a Electro-Proton wymaga
// rzutu także w R2, chociaż tylko R0–1 może uszkodzić sondę.
fn remote_blast(d: Device, t: Device) -> Vec<Step> {
    use crate::ability::Num::*;
    use crate::state::{DieColor, DieFace::*};
    use DeviceKind::*;
    let (dice, damage) = match d.kind {
        Bomblet => (2, Add(Box::new(Rolled(Hit)), Box::new(Rolled(Crit)))),
        ThermalDetonator | BlazerBomb => (1, Add(Box::new(Rolled(Hit)), Box::new(Rolled(Crit)))),
        ElectroProtonBomb => {
            let close = device::distance_um(d.kind, d.pose, &device::shape(t.kind, t.pose))
                <= RANGE_BAND_UM;
            (
                4,
                if close {
                    Add(Box::new(Rolled(Hit)), Box::new(Rolled(Focus)))
                } else {
                    N(0)
                },
            )
        }
        IonBomb | ProtonBomb | SeismicCharge | ConcussionBomb => (0, N(1)),
        _ => return vec![],
    };
    let mut steps = Vec::new();
    if dice > 0 {
        steps.push(Step::Roll {
            color: DieColor::Red,
            count: N(dice),
        });
    }
    steps.push(Step::DamageRemote(damage));
    steps
}

fn detonate(st: &mut GameState, d: Device, mut ships: Vec<ObjectId>, fx: &mut Effects) {
    let device_reviewer = equipment::reviewer(st, d);
    let after = equipment::locked_blast(st, d);
    if d.kind == DeviceKind::BlazerBomb {
        st.devices.blaze_after = Some(d);
    }
    st.devices.tokens.retain(|t| t.id != d.id);
    fx.events.push(Event::DeviceDetonated { device: d });
    remove_locks(st, d.id, fx);
    if d.kind.is_bomb() && d.kind != DeviceKind::SeismicCharge {
        let radius = if d.kind == DeviceKind::ElectroProtonBomb {
            2
        } else {
            1
        } * RANGE_BAND_UM;
        let blast = device::shape(d.kind, d.pose);
        ships.extend(
            st.devices
                .tokens
                .iter()
                .filter(|t| {
                    t.kind.is_remote() && device::distance_um(t.kind, t.pose, &blast) <= radius
                })
                .map(|t| t.id),
        );
    }
    ships.sort_by_key(|&id| (st.unit_owner(id) != st.first_player, id));
    for id in ships {
        let (owner, steps, mut ctx) = if let Some(&t) = st.devices.remote(id) {
            (
                t.owner,
                remote_blast(d, t),
                RunCtx {
                    device: Some(id),
                    ..Default::default()
                },
            )
        } else if let Some(s) = st.ship(id).filter(|s| !destroyed(s)) {
            if d.owner == s.owner
                && super::ability::hooks::last(st, id, s, |h| {
                    (*h == crate::ability::Hook::IgnoreFriendlyDevices).then_some(())
                })
                .is_some()
            {
                continue;
            }
            let Some(steps) = program(st, d.owner, d.kind) else {
                continue;
            };
            (
                s.owner,
                steps.to_vec(),
                RunCtx {
                    bomb_owner: (!d.kind.is_mine()).then_some(d.owner),
                    device: Some(d.id),
                    ..Default::default()
                },
            )
        } else {
            continue;
        };
        ctx.device_reviewer = device_reviewer;
        let src = AbilityRef {
            ship: id,
            card: CardSlot::Device(d.kind),
            ability: 0,
        };
        if st.abilities.queue.len() >= super::ability::MAX_QUEUE {
            fx.events.push(Event::AbilityOverflow {
                ship: id,
                card: src.card,
                ability: 0,
            });
            continue;
        }
        st.abilities.queue.push(Queued {
            src,
            owner,
            ctx,
            steps: Some(steps),
        });
    }
    for q in after {
        if st.abilities.queue.len() < super::ability::MAX_QUEUE {
            st.abilities.queue.push(q);
        } else {
            fx.events.push(Event::AbilityOverflow {
                ship: q.src.ship,
                card: q.src.card,
                ability: 0,
            });
        }
    }
}
