//! Zrzuty przyznane przez karty i modyfikatory detonacji. Podstawa reguł:
//! RR DEVICE i tekst XWA. Jak w pozostałej części rules, odniesienie:
//! FlyCasual (Sandrem, MIT, c5ed93ae, NOTICE).

use super::*;
use crate::ability::{DeviceOrder, Hook, Num, Opt, ShipRef, TokenType};
use crate::geometry::Direction;
use crate::rules::ability::hooks;
use crate::state::DieColor;

pub(super) fn touching(st: &GameState, id: ObjectId, second: bool) -> bool {
    st.devices.adjustments.iter().any(|&(r, b)| {
        r.ship == id && b == second && adjustment(st, r, b) == Some(DeviceChange::TouchBomb)
    })
}

pub(super) fn stress_bank(st: &GameState, id: ObjectId, second: bool) -> bool {
    st.devices.adjustments.iter().any(|&(r, b)| {
        r.ship == id
            && b == second
            && matches!(adjustment(st, r, b), Some(DeviceChange::StressBank(_)))
    })
}

/// Poza System modyfikator można ustawić przed kliknięciem karty,
/// która w bieżącym zdarzeniu przyznaje zrzut (np. strzelec Paige).
pub(crate) fn special_drop(st: &GameState, id: ObjectId) -> bool {
    use crate::rules::ability::{moments, program, slots};
    fn has_drop(steps: &[Step]) -> bool {
        steps.iter().any(|s| match s {
            Step::DropEquipment(_) => true,
            Step::Choose(opts) => opts.iter().any(|o| has_drop(&o.steps)),
            Step::May(_, inner) => has_drop(inner),
            _ => false,
        })
    }
    let Some(s) = st.ship(id) else {
        return false;
    };
    slots(s).into_iter().any(|card| {
        program(st, s, card).is_some_and(|p| {
            p.abilities.iter().enumerate().any(|(i, a)| {
                let src = AbilityRef {
                    ship: id,
                    card,
                    ability: i as u8,
                };
                matches!(a.when, When::Event(..))
                    && has_drop(&a.steps)
                    && moments::open_ctx(st, src, a)
                        .is_ok_and(|ctx| moments::limit_ok(st, src, a, ctx.moment))
            })
        })
    })
}

fn option(label: String) -> Opt {
    Opt {
        label,
        cost: vec![],
        steps: vec![],
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Offer {
    slot: u8,
    kind: DeviceKind,
    placement: Placement,
}

impl Offer {
    fn choice(self) -> Opt {
        let p = self.placement;
        let action = if p.guides == Guides::Front {
            "Launch"
        } else {
            "Drop"
        };
        let turn = match p.template.direction {
            Some(Direction::Left) => " left",
            Some(Direction::Right) => " right",
            None => "",
        };
        option(format!(
            "{} · {} {} {:?}{} (#{})",
            self.kind.name(),
            action,
            p.template.speed,
            p.template.bearing,
            turn,
            self.slot + 1
        ))
    }
}

/// Zdolność przyznaje wystawienie jednego urządzenia. Ładunek pochodzi
/// z właściwej strony wybranego ulepszenia. Prędkości z karty dotyczą
/// tylko zwykłego zrzutu, jawny szablon na karcie pilota ma pierwszeństwo.
pub(super) fn offers(st: &GameState, id: ObjectId, order: DeviceOrder) -> Vec<Offer> {
    let mut list = Vec::new();
    let Some(ship) = st.ship(id) else {
        return list;
    };
    let Some(card) = ship.card.as_ref() else {
        return list;
    };
    for (index, u) in card.upgrades.iter().enumerate() {
        let slot = index as u8;
        if ship.counter(Counter::UpgradeCharges(slot)) == 0 {
            continue;
        }
        let Some(programme) = crate::rules::ability::program(st, ship, CardSlot::Upgrade(slot))
        else {
            continue;
        };
        for step in programme.abilities.iter().flat_map(|a| &a.steps) {
            let (kind, speed, cloud) = match *step {
                Step::Drop { kind, speed }
                    if program(st, ship.owner, kind).is_some()
                        && (kind.is_bomb()
                            || kind.is_mine()
                                && matches!(
                                    order,
                                    DeviceOrder::Device
                                        | DeviceOrder::EitherEnd
                                        | DeviceOrder::LaunchThree
                                )) =>
                {
                    (kind, speed, None)
                }
                // Chmura ma obrys przeszkody, ale jest też urządzeniem.
                // Deathfire może wystrzelić ją szablonem z karty pocisków.
                Step::PlaceObstacle {
                    kind: DeviceKind::ElectroChaff,
                    bank,
                } if matches!(order, DeviceOrder::EitherEnd | DeviceOrder::LaunchThree) => {
                    let speed = if order == DeviceOrder::LaunchThree {
                        3
                    } else {
                        4
                    };
                    let template = bank.map_or(Maneuver::straight(speed), |d| Maneuver::bank(d, 3));
                    (DeviceKind::ElectroChaff, template.speed, Some(template))
                }
                _ => continue,
            };
            if kind.upgrade() != u.card.xws {
                continue;
            }
            let n = if kind == DeviceKind::ClusterMine {
                3
            } else {
                1
            };
            if st.devices.tokens.len() + n > MAX_DEVICES
                || st.next_id.checked_add(n as u32).is_none()
            {
                continue;
            }
            let mut add = |p: Placement| {
                let Ok(placement) = adjusted(st, id, kind, p, false) else {
                    return;
                };
                if paid_side(st, id, placement, false) && ship.counter(Counter::Charges) == 0 {
                    return;
                }
                if !touching(st, id, false) && pose(ship, kind, placement).is_err() {
                    return;
                }
                let offer = Offer {
                    slot,
                    kind,
                    placement,
                };
                if !list.contains(&offer) {
                    list.push(offer);
                }
            };
            if let Some(template) = cloud {
                add(Placement {
                    guides: Guides::Front,
                    template,
                });
                continue;
            }
            for front in [false, true] {
                match order {
                    DeviceOrder::StraightThree => add(Placement::straight(3, front)),
                    DeviceOrder::LaunchThree if !front => {}
                    DeviceOrder::LaunchThree => {
                        let p = Placement::straight(3, true);
                        add(p);
                        for dir in [Direction::Left, Direction::Right] {
                            add(Placement {
                                template: Maneuver::bank(dir, 3),
                                ..p
                            });
                        }
                    }
                    DeviceOrder::StraightOrBank => {
                        let p = Placement::straight(1, front);
                        add(p);
                        for dir in [Direction::Left, Direction::Right] {
                            add(Placement {
                                template: Maneuver::bank(dir, 1),
                                ..p
                            });
                        }
                    }
                    DeviceOrder::EitherEnd => add(Placement::straight(speed, front)),
                    _ if !front => add(Placement::straight(speed, false)),
                    _ => {}
                }
            }
        }
    }
    list
}

fn apply(
    st: &mut GameState,
    fx: &mut Effects,
    f: &Frame,
    offer: Offer,
) -> Result<Flow, ActionError> {
    let ship = f.src.ship;
    let counter = Counter::UpgradeCharges(offer.slot);
    let value = st
        .ship(ship)
        .and_then(|s| s.counter(counter).checked_sub(1))
        .ok_or_else(|| denied(AbilityDeny::CannotPay))?;
    let flow = if touching(st, ship, false) {
        Flow::Wait(f.owner, Wait::DevicePosition(offer.kind))
    } else {
        place(st, fx, ship, offer.kind, offer.placement)?;
        Flow::Next
    };
    crate::rules::ability::steps_basic::set_counter_fx(st, ship, counter, value, fx);
    Ok(flow)
}

pub(super) fn request(st: &mut GameState, fx: &mut Effects, f: &Frame, order: DeviceOrder) -> Flow {
    let choices = offers(st, f.src.ship, order);
    match choices.as_slice() {
        [] => Flow::Next,
        [offer] => apply(st, fx, f, *offer).unwrap_or(Flow::Abort),
        _ => Flow::Wait(
            f.owner,
            Wait::Option(choices.into_iter().map(Offer::choice).collect()),
        ),
    }
}

/// Finch określa kierunek względem środka podstawki i obrót żetonu.
/// Znajdujemy pierwszy punkt poza obrysem (łącznie z prowadnicami)
/// z dokładnością kwantyzacji współrzędnych.
fn tangent(ship: &Ship, kind: DeviceKind, axis: Pose) -> Option<Pose> {
    let dx = i64::from(axis.x);
    let dy = i64::from(axis.y);
    let norm = dx.abs().max(dy.abs());
    if norm == 0 {
        return None;
    }
    let at = |n: i64| {
        Pose::new(
            ship.pose.x + (dx * n / norm) as i32,
            ship.pose.y + (dy * n / norm) as i32,
            axis.heading,
        )
    };
    let mut lo = 0;
    let mut hi = 200_000;
    while hi > lo + 1 {
        let mid = (lo + hi) / 2;
        if device::overlaps_ship(kind, at(mid), ship.pose, ship.size) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let p = at(hi);
    (device::on_mat(kind, p)
        && !device::overlaps_ship(kind, p, ship.pose, ship.size)
        && device::distance_um(kind, p, &ship_shape(ship.pose, ship.size)) <= 2)
        .then_some(p)
}

pub(crate) fn position(
    st: &mut GameState,
    fx: &mut Effects,
    f: &Frame,
    kind: DeviceKind,
    point: Pose,
) -> Result<(), ActionError> {
    let id = f.src.ship;
    let invalid = || denied(AbilityDeny::BadInput);
    if !pose_ok(point) {
        return Err(invalid());
    }
    let step = usize::from(f.pc)
        .checked_sub(f.cost.len())
        .and_then(|i| f.steps.get(i));
    if kind.is_bomb() && matches!(step, Some(Step::Drop { .. } | Step::DropEquipment(_))) {
        let ship = st.ship(id).ok_or_else(invalid)?;
        let center = tangent(ship, kind, point).ok_or(RuleError::DeviceOffBoard)?;
        return place_at(
            st,
            fx,
            id,
            kind,
            Placement::straight(1, false),
            center,
            false,
        );
    }
    if kind != DeviceKind::Drk1 || step != Some(&Step::PlaceProbe) {
        return Err(invalid());
    }
    let target = f
        .ctx
        .targets
        .first()
        .and_then(|v| v.first())
        .ok_or_else(invalid)?;
    let rock = obstacle::shapes(st)
        .find(|(n, _)| n == target)
        .ok_or_else(invalid)?
        .1;
    let shape = device::shape(kind, point);
    let distance = shape.distance_um(&rock);
    if !device::on_mat(kind, point) {
        return Err(RuleError::DeviceOffBoard.into());
    }
    if !(1..=RANGE_BAND_UM).contains(&distance) {
        return Err(denied(AbilityDeny::OutOfRange));
    }
    if st
        .ships
        .values()
        .any(|s| shape.overlaps(&ship_shape(s.pose, s.size)))
        || obstacle::shapes(st).any(|(_, s)| shape.overlaps(&s))
        || st
            .devices
            .tokens
            .iter()
            .any(|d| shape.overlaps(&device::shape(d.kind, d.pose)))
    {
        return Err(denied(AbilityDeny::BadTarget));
    }
    let probe = Device {
        id: crate::reducer::new_object_id(st)?,
        kind,
        owner: f.owner,
        ship: id,
        pose: point,
        fuses: 0,
        damage: 0,
        charges: 0,
        engaged: false,
    };
    st.devices.tokens.push(probe);
    fx.events.push(Event::DevicePlaced {
        ship: id,
        device: probe,
        launch: false,
    });
    Ok(())
}

fn has_hook(st: &GameState, id: ObjectId, ship: &Ship, hook: Hook) -> bool {
    hooks::last(st, id, ship, |h| (*h == hook).then_some(())).is_some()
}

pub(super) fn controller(st: &GameState, owner: PlayerId) -> bool {
    st.ships.iter().any(|(&id, s)| {
        s.owner == owner
            && !destroyed(s)
            && s.counter(Counter::Charges) > 0
            && has_hook(st, id, s, Hook::DetonationControl)
    })
}

fn preventable(st: &GameState, owner: PlayerId) -> Vec<Device> {
    let Some(c) = st
        .devices
        .choice
        .as_ref()
        .filter(|c| c.owner == owner && c.prompt == DevicePrompt::Order)
    else {
        return vec![];
    };
    c.targets
        .iter()
        .filter_map(|&id| st.devices.token(id).copied())
        .filter(|d| d.fuses == 0 && (d.kind.is_bomb() || d.kind.is_mine()))
        .collect()
}

pub(crate) fn before_detonation(st: &GameState, id: ObjectId) -> bool {
    st.ship(id)
        .is_some_and(|s| !destroyed(s) && !preventable(st, s.owner).is_empty())
}

fn prevent(st: &mut GameState, d: Device) {
    st.devices.pending.retain(|p| p.device != d.id);
    st.devices.choice = None;
}

fn select_turn(index: u8) -> Result<Option<Direction>, ActionError> {
    match index {
        0 => Ok(Some(Direction::Left)),
        1 => Ok(None),
        2 => Ok(Some(Direction::Right)),
        _ => Err(denied(AbilityDeny::BadInput)),
    }
}

pub(crate) fn choose(
    st: &mut GameState,
    fx: &mut Effects,
    f: &Frame,
    step: &Step,
    index: u8,
) -> Result<Flow, ActionError> {
    let invalid = || denied(AbilityDeny::BadInput);
    match *step {
        Step::DropEquipment(order) => {
            let item = *offers(st, f.src.ship, order)
                .get(usize::from(index))
                .ok_or_else(invalid)?;
            return apply(st, fx, f, item);
        }
        Step::PreventDetonation => {
            let d = *preventable(st, f.owner)
                .get(usize::from(index))
                .ok_or_else(invalid)?;
            prevent(st, d);
        }
        Step::RelocateTeam => {
            let team = f
                .ctx
                .ev_other
                .and_then(|id| st.devices.remote(id))
                .copied()
                .filter(|d| d.kind.is_team() && d.owner == f.owner)
                .ok_or_else(invalid)?;
            relocate_group(st, team, select_turn(index)?, false, fx);
        }
        Step::RepeatDeviceDie => {
            if usize::from(index) >= f.ctx.rolled.len() {
                return Err(invalid());
            }
            let frame = st.abilities.runs.last_mut().ok_or_else(invalid)?;
            frame.ctx.chosen = Some(index);
            return Ok(Flow::Wait(
                f.owner,
                Wait::Roll {
                    count: 1,
                    color: DieColor::Red,
                    roll: None,
                },
            ));
        }
        _ => return Err(invalid()),
    }
    Ok(Flow::Next)
}

pub(super) fn exec(st: &mut GameState, fx: &mut Effects, f: &Frame, step: &Step) -> Flow {
    match step {
        Step::FinishActivation => crate::rules::activation::finish(st, f.src.ship),
        Step::PlaceProbe => return Flow::Wait(f.owner, Wait::DevicePosition(DeviceKind::Drk1)),
        Step::RemoveDevice => {
            let Some(d) = f
                .ctx
                .targets
                .first()
                .and_then(|v| v.first())
                .and_then(|&id| st.devices.token(id))
                .copied()
                .filter(|d| d.kind.is_device())
            else {
                return Flow::Abort;
            };
            st.devices.tokens.retain(|t| t.id != d.id);
            st.devices.relocated.retain(|&id| id != d.id);
            st.devices.destroyed_remotes.retain(|&id| id != d.id);
            st.devices.pending.retain(|p| p.device != d.id);
            remove_locks(st, d.id, fx);
            fx.events.push(Event::DeviceRemoved { device: d });
        }
        Step::PreventDetonation => {
            let choices = preventable(st, f.owner);
            match choices.as_slice() {
                [] => return Flow::Abort,
                [d] => prevent(st, *d),
                _ => {
                    return Flow::Wait(
                        f.owner,
                        Wait::Option(
                            choices
                                .into_iter()
                                .map(|d| option(format!("{} #{}", d.kind.name(), d.id)))
                                .collect(),
                        ),
                    );
                }
            }
        }
        Step::RelocateTeam => {
            let choices = ["1 turn left", "2 straight", "1 turn right"]
                .into_iter()
                .map(|name| option(name.to_owned()))
                .collect();
            return Flow::Wait(f.owner, Wait::Option(choices));
        }
        Step::RepeatDeviceDie => {
            if f.ctx.rolled.is_empty() {
                return Flow::Abort;
            }
            let choices = f
                .ctx
                .rolled
                .iter()
                .enumerate()
                .map(|(n, face)| option(format!("Die {} · {face:?}", n + 1)))
                .collect();
            return Flow::Wait(f.owner, Wait::Option(choices));
        }
        _ => return Flow::Abort,
    }
    Flow::Next
}

/// Namierzenie i odległość sprawdzamy przed zdjęciem żetonu. Kolejkę
/// dopinamy po wszystkich skutkach samej detonacji.
pub(super) fn locked_blast(st: &GameState, device: Device) -> Vec<Queued> {
    let mut reactions = vec![];
    for (&id, ship) in &st.ships {
        if ship.owner != device.owner
            || ship.token_count(Token::Lock { target: device.id }) == 0
            || !has_hook(st, id, ship, Hook::StrainOnLockedDetonation)
        {
            continue;
        }
        for (&target, other) in &st.ships {
            if other.owner != ship.owner && !destroyed(other) && device.nearby_explosive(other) {
                reactions.push(Queued {
                    src: AbilityRef {
                        ship: id,
                        card: CardSlot::Pilot,
                        ability: 0,
                    },
                    owner: ship.owner,
                    ctx: RunCtx {
                        targets: vec![vec![target]],
                        ..Default::default()
                    },
                    steps: Some(vec![Step::Gain(
                        ShipRef::Target(0),
                        TokenType::Strain,
                        Num::N(1),
                    )]),
                });
            }
        }
    }
    reactions
}

pub(super) fn reviewer(st: &GameState, d: Device) -> Option<ObjectId> {
    st.ships.iter().find_map(|(&id, s)| {
        (s.owner == d.owner
            && !destroyed(s)
            && device::ship_distance_um(d.kind, d.pose, s.pose, s.size) <= 2 * RANGE_BAND_UM
            && has_hook(st, id, s, Hook::ReviewDeviceRoll))
        .then_some(id)
    })
}
