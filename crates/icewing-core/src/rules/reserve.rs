//! RR 1.4.6 DOCK, RESERVE i FAQ Nashtah Pup. Własna implementacja według
//! XWA w silniku zasad wywodzącym się z FlyCasual (Sandrem, MIT, c5ed93ae, NOTICE).
//! W rezerwie statek zachowuje tożsamość i zasoby, ale nie jest figurą na stole.
use super::{Effects, RuleError, destroyed, measure};
use crate::geometry::{Maneuver, ManeuverExtra, MoveKind, ObjectId, Pose};
use crate::squad::{ArcAttack, MAX_SQUAD_SHIPS, ShipCard};
use crate::state::{Counter, Phase, RollSpec, Ship, Token, UndoOp};
use crate::{Action, ActionError, Event, GameState, PlayerId, reducer};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Docked {
    ship: Ship,
    carrier: ObjectId,
    shared: u16,
    /// Oryginalna karta nosiciela bez broni i zdolności użyczonych przez prom.
    original: ShipCard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Flight {
    ship: ObjectId,
    rear: bool,
    maneuver: Maneuver,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Reinforcement {
    ship: Ship,
    source: ObjectId,
    slot: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Returning {
    ship: Ship,
    round: u16,
    /// Bit 0/1 to prawa/lewa krawedz, 2/3 to krawedz goscia/hosta.
    edges: u8,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reserve {
    arriving: BTreeMap<ObjectId, Reinforcement>,
    returning: BTreeMap<ObjectId, Returning>,
    fleeing: BTreeMap<ObjectId, u8>,
    docked: BTreeMap<ObjectId, Docked>,
    /// Te statki pomijają Place Forces, także po późniejszym opuszczeniu nosiciela.
    pub(super) initial: Vec<ObjectId>,
    used: Vec<ObjectId>,
    overlap: Option<(ObjectId, ObjectId)>,
    emergency: Option<ObjectId>,
    flight: Option<Flight>,
}

fn has(s: &Ship, title: &str) -> bool {
    s.card
        .as_ref()
        .is_some_and(|c| c.upgrades.iter().any(|u| u.card.xws == title))
}

fn pup(s: &Ship) -> bool {
    s.card.as_ref().is_some_and(|c| c.pilot.xws == "nashtahpup")
}

fn compatible(shuttle: &Ship, carrier: &Ship) -> bool {
    let Some(c) = &shuttle.card else { return false };
    shuttle.owner == carrier.owner
        && match c.ship.xws.as_str() {
            "attackshuttle" | "sheathipedeclassshuttle" => has(carrier, "ghost"),
            "z95af4headhunter" => has(carrier, "houndstooth"),
            "escapecraft" => has(carrier, "landosmillenniumfalcon"),
            _ => false,
        }
}

fn linked(original: &ShipCard, shuttle: &ShipCard) -> ShipCard {
    let mut c = original.clone();
    if c.ship_ability_name.as_deref() == Some("Tail Gun")
        && let Some(front) = shuttle.attacks.iter().find(|a| a.arc == "Front Arc")
    {
        c.attacks.push(ArcAttack {
            arc: "Rear Arc".into(),
            value: front.value,
        });
    }
    let loan = match shuttle.ship_ability_name.as_deref() {
        Some("Co-Pilot") => &shuttle.program,
        Some("Comms Shuttle" | "Locked and Loaded") => &shuttle.ship_program,
        _ => return c,
    };
    c.ship_program
        .abilities
        .extend(loan.abilities.iter().cloned());
    c.ship_program
        .passives
        .extend(loan.passives.iter().cloned());
    c
}

impl Reserve {
    pub fn ship(&self, id: ObjectId) -> Option<&Ship> {
        self.docked
            .get(&id)
            .map(|d| &d.ship)
            .or_else(|| self.arriving.get(&id).map(|r| &r.ship))
            .or_else(|| self.returning.get(&id).map(|r| &r.ship))
    }

    pub fn ships(&self) -> impl Iterator<Item = (&ObjectId, &Ship)> {
        self.docked
            .iter()
            .map(|(id, d)| (id, &d.ship))
            .chain(self.arriving.iter().map(|(id, r)| (id, &r.ship)))
            .chain(self.returning.iter().map(|(id, r)| (id, &r.ship)))
    }

    pub(crate) fn all_mut(&mut self) -> impl Iterator<Item = (ObjectId, &mut Ship)> {
        self.docked
            .iter_mut()
            .map(|(&id, d)| (id, &mut d.ship))
            .chain(self.arriving.iter_mut().map(|(&id, r)| (id, &mut r.ship)))
            .chain(self.returning.iter_mut().map(|(&id, r)| (id, &mut r.ship)))
    }

    pub fn carrier(&self, ship: ObjectId) -> Option<ObjectId> {
        self.docked.get(&ship).map(|d| d.carrier)
    }

    pub fn passenger(&self, carrier: ObjectId) -> Option<ObjectId> {
        self.docked
            .iter()
            .find_map(|(&id, d)| (d.carrier == carrier).then_some(id))
    }

    pub fn shared_shields(&self, carrier: ObjectId) -> u16 {
        self.passenger(carrier)
            .map_or(0, |id| self.docked[&id].shared)
    }

    pub(crate) fn share(&mut self, carrier: ObjectId, count: u16) {
        if let Some(id) = self.passenger(carrier) {
            self.docked.get_mut(&id).unwrap().shared = count;
        }
    }

    pub(super) fn take_shield(&mut self, carrier: ObjectId, fx: &mut Effects) -> bool {
        let Some((&ship, d)) = self
            .docked
            .iter_mut()
            .find(|(_, d)| d.carrier == carrier && d.shared != 0)
        else {
            return false;
        };
        let from = d.ship.counter(Counter::Shields);
        if from == 0 {
            return false;
        }
        d.shared -= 1;
        reducer::set_counter(&mut d.ship, Counter::Shields, from - 1);
        fx.events.push(Event::CounterChanged {
            ship,
            counter: Counter::Shields,
            from,
            to: from - 1,
        });
        true
    }

    pub fn emergency(&self) -> Option<ObjectId> {
        self.emergency
    }

    pub fn needs_damage(&self) -> Option<ObjectId> {
        self.flight.map(|f| f.ship)
    }

    pub(crate) fn bounded(&self, next: ObjectId) -> bool {
        let issued = |id: ObjectId| id > 0 && id < next;
        let ids_ok = |v: &[ObjectId]| {
            v.len() <= 2 * MAX_SQUAD_SHIPS
                && v.iter()
                    .enumerate()
                    .all(|(i, &id)| issued(id) && !v[..i].contains(&id))
        };
        self.docked.len() <= MAX_SQUAD_SHIPS
            && ids_ok(&self.initial)
            && ids_ok(&self.used)
            && self.docked.iter().all(|(&id, d)| {
                issued(id)
                    && issued(d.carrier)
                    && id != d.carrier
                    && d.original.check().is_ok()
                    && d.ship.card.as_ref().is_some_and(|c| c.check().is_ok())
            })
            && self.arriving.len() <= 2
            && self.arriving.iter().all(|(&id, r)| {
                issued(id)
                    && issued(r.source)
                    && id != r.source
                    && !self.docked.contains_key(&id)
                    && r.ship.card.as_ref().is_some_and(|c| c.check().is_ok())
                    && r.ship
                        .conditions
                        .iter()
                        .any(|c| c.xws == "itstheresistance" && c.from == r.ship.owner)
            })
            && self.returning.len() <= 2 * MAX_SQUAD_SHIPS
            && self.returning.iter().all(|(&id, r)| {
                issued(id)
                    && (1..=15).contains(&r.edges)
                    && !self.docked.contains_key(&id)
                    && !self.arriving.contains_key(&id)
                    && r.ship.card.as_ref().is_some_and(|c| c.check().is_ok())
            })
            && self.fleeing.len() <= 2 * MAX_SQUAD_SHIPS
            && self
                .fleeing
                .iter()
                .all(|(&id, e)| issued(id) && (1..=15).contains(e))
            && self
                .emergency
                .is_none_or(|id| self.docked.contains_key(&id))
            && self.flight.is_none_or(|f| {
                self.emergency == Some(f.ship)
                    && self
                        .docked
                        .get(&f.ship)
                        .is_some_and(|d| can_launch(d, f, true))
            })
            && self
                .overlap
                .is_none_or(|(s, c)| issued(s) && issued(c) && s != c)
    }

    pub(crate) fn valid(&self, st: &GameState) -> bool {
        self.bounded(st.next_id)
            && (st.phase == Phase::System || self.used.is_empty())
            && (st.phase != Phase::Setup
                || self.initial.len() == self.docked.len() + self.arriving.len())
            && self.initial.iter().all(|&id| {
                st.mission.registered(id)
                    && !st.deployed.contains(&id)
                    && (st.phase != Phase::Setup || self.ship(id).is_some())
            })
            && self.arriving.iter().all(|(&id, r)| {
                self.initial.contains(&id)
                    && !st.ships.contains_key(&id)
                    && !st.dials.contains_key(&id)
                    && st.devices.remote(id).is_none()
                    && st.mission.registered(r.source)
                    && st.ship(r.source).is_none_or(|s| {
                        s.owner == r.ship.owner
                            && s.card
                                .as_ref()
                                .and_then(|c| c.upgrades.get(usize::from(r.slot)))
                                .is_some_and(|u| u.card.xws == "ga97")
                    })
            })
            && self.returning.iter().all(|(&id, r)| {
                st.mission.registered(id)
                    && !st.ships.contains_key(&id)
                    && st.devices.remote(id).is_none()
                    && !st.dials.contains_key(&id)
                    && !destroyed(&r.ship)
                    && r.round <= st.round
            })
            && self
                .fleeing
                .iter()
                .all(|(&id, &e)| st.ship(id).is_some_and(|s| crossed_edges(s) == e))
            && self.docked.iter().all(|(&id, d)| {
                !st.ships.contains_key(&id)
                    && st.devices.remote(id).is_none()
                    && !st.dials.contains_key(&id)
                    && st.mission.registered(id)
                    && (st.phase == Phase::Setup || !destroyed(&d.ship))
                    && d.shared <= d.ship.counter(Counter::Shields)
                    && self.passenger(d.carrier) == Some(id)
                    && st.squad_ship(d.carrier).is_some_and(|c| {
                        compatible(&d.ship, c)
                            && c.card.as_ref()
                                == Some(&linked(&d.original, d.ship.card.as_ref().unwrap()))
                    })
            })
            && self.emergency.is_none_or(|id| {
                self.carrier(id)
                    .and_then(|c| st.ship(c))
                    .is_some_and(destroyed)
            })
            && self.overlap.is_none_or(|(id, c)| {
                st.ship(id).zip(st.ship(c)).is_some_and(|(s, t)| {
                    compatible(s, t) && super::activation::owes_roll(st, id, s.owner)
                })
            })
    }

    pub(crate) fn end_system(&mut self) {
        self.used.clear();
    }

    pub(crate) fn reset(&mut self) {
        for (_, s) in self.all_mut() {
            s.activated = false;
            s.engaged = false;
            s.ion_maneuver = false;
            s.actions.clear();
            s.attacks_round.clear();
        }
    }

    pub(crate) fn cleanup(&mut self, fx: &mut Effects) {
        for (ship, s) in self.all_mut() {
            let mut gone = Vec::new();
            s.tokens.retain(|&t, n| {
                if super::removed_in_end_phase(t) {
                    gone.push((t, *n));
                    false
                } else {
                    true
                }
            });
            if !gone.is_empty() {
                fx.events.push(Event::TokensCleared { ship, tokens: gone });
            }
            let Some(card) = s.card.as_ref() else {
                continue;
            };
            let mut plan = vec![
                (Counter::Charges, card.charges, card.charge_recover),
                (Counter::Force, card.force, card.force_recover),
            ];
            for (i, u) in card.upgrades.iter().enumerate() {
                let i = i as u8;
                let b = s.flipped.contains(&i);
                plan.push((
                    Counter::UpgradeCharges(i),
                    u.charges_on(b),
                    u.charge_recover_on(b),
                ));
            }
            for (counter, max, r) in plan {
                let from = s.counter(counter);
                let to = super::end_phase::recovered(from, max, r);
                if from != to {
                    reducer::set_counter(s, counter, to);
                    fx.events.push(Event::CounterChanged {
                        ship,
                        counter,
                        from,
                        to,
                    });
                }
            }
        }
    }

    pub(crate) fn forget_locks(&mut self, id: ObjectId) {
        self.fleeing.remove(&id);
        for (_, s) in self.all_mut() {
            s.tokens.remove(&Token::Lock { target: id });
        }
    }
}

fn can_launch(d: &Docked, f: Flight, emergency: bool) -> bool {
    (emergency || !pup(&d.ship))
        && (f.rear || !d.original.upgrades.iter().any(|u| u.card.xws == "ghost"))
        && f.maneuver.speed > 0
        && f.maneuver.extra != ManeuverExtra::Reverse
        && d.ship
            .card
            .as_ref()
            .is_some_and(|c| c.dial.iter().any(|m| m.maneuver == f.maneuver.on_dial()))
}

fn check_dock(st: &GameState, actor: PlayerId, id: ObjectId, carrier: ObjectId) -> bool {
    let Some((s, t)) = st.ship(id).zip(st.ship(carrier)) else {
        return false;
    };
    if id == carrier
        || s.owner != actor
        || !compatible(s, t)
        || destroyed(s)
        || destroyed(t)
        || st.reserve.passenger(carrier).is_some()
        || st.reserve.passenger(id).is_some()
    {
        return false;
    }
    if st.phase == Phase::Setup {
        return st.deployed.is_empty();
    }
    if st.reserve.overlap == Some((id, carrier)) {
        return true;
    }
    st.phase == Phase::System
        && !st.reserve.used.contains(&id)
        && measure((s.pose, s.size), (t.pose, t.size), &[], &[])
            .base_range
            .is_some_and(|r| r == 0 || (r == 1 && has(s, "phantom")))
}

pub(super) fn validate(st: &GameState, actor: PlayerId, a: &Action) -> Result<(), RuleError> {
    if matches!(
        a,
        Action::Chat { .. }
            | Action::Undo
            | Action::RollContribute { .. }
            | Action::RollReveal { .. }
            | Action::DropCache { .. }
            | Action::ForgetKnowledge { .. }
    ) {
        return Ok(());
    }
    if st.phase == Phase::Setup
        && st.ships.values().any(pup)
        && matches!(
            a,
            Action::NextPhase | Action::SetPhase { .. } | Action::SetPose { .. }
        )
    {
        return Err(RuleError::MustDock);
    }
    if let Action::UseCardAbility {
        ship,
        card: crate::signal::CardSlot::Upgrade(slot),
        ..
    } = *a
        && st
            .ship(ship)
            .and_then(|s| s.card.as_ref())
            .and_then(|c| c.upgrades.get(usize::from(slot)))
            .is_some_and(|u| u.card.xws == "ga97")
        && (st.phase != Phase::Setup
            || !st.deployed.is_empty()
            || st.reserve.arriving.values().any(|r| r.ship.owner == actor))
    {
        return Err(RuleError::ReservePlacement);
    }
    if let Action::PlaceReserve { ship, pose } = *a {
        return placement(st, actor, ship, pose);
    }
    if required(st).is_some() {
        return Err(RuleError::ReservePlacement);
    }
    let emergency = st.reserve.emergency;
    if let Some(id) = emergency {
        if st.reserve.flight.is_some() {
            return if matches!(a,Action::RollCommit{spec:RollSpec::Damage{ship,hits:0,crits:1},..} if *ship==id && st.reserve.ship(id).is_some_and(|s|s.owner==actor))
            {
                Ok(())
            } else {
                Err(RuleError::EmergencyRequired)
            };
        }
        if !matches!(a,Action::Deploy{ship,..}|Action::Abandon{ship} if *ship==id) {
            return Err(RuleError::EmergencyRequired);
        }
    }
    if matches!(
        a,
        Action::Dock { .. } | Action::Deploy { .. } | Action::Abandon { .. }
    ) {
        let bump =
            matches!(a,Action::Dock{ship,carrier} if st.reserve.overlap==Some((*ship,*carrier)));
        if st.attack.is_some()
            || st.abilities.busy()
            || !st.rolls.is_empty()
            || (!st.pending.is_empty() && !bump)
        {
            return Err(RuleError::WrongPhase);
        }
    }
    if let Action::ShareShields { carrier, count } = *a {
        let eligible = st
            .ship(carrier)
            .is_some_and(|s| s.owner == actor && has(s, "landosmillenniumfalcon"))
            && st
                .reserve
                .passenger(carrier)
                .and_then(|id| st.reserve.ship(id))
                .is_some_and(|s| count <= s.counter(Counter::Shields))
            && st.rolls.is_empty();
        return if eligible {
            Ok(())
        } else {
            Err(RuleError::DockDenied)
        };
    }
    match *a {
        Action::Dock { ship, carrier } if !check_dock(st, actor, ship, carrier) => {
            Err(RuleError::DockDenied)
        }
        Action::Deploy {
            ship,
            rear,
            maneuver,
        } => {
            let legal = emergency == Some(ship)
                || (st.phase == Phase::System && !st.reserve.used.contains(&ship));
            if legal
                && st.reserve.docked.get(&ship).is_some_and(|d| {
                    st.ship(d.carrier).is_some()
                        && d.ship.owner == actor
                        && can_launch(
                            d,
                            Flight {
                                ship,
                                rear,
                                maneuver,
                            },
                            emergency.is_some(),
                        )
                })
            {
                Ok(())
            } else {
                Err(RuleError::DeployDenied)
            }
        }
        Action::Abandon { ship }
            if emergency != Some(ship)
                || st.reserve.ship(ship).is_none_or(|s| s.owner != actor) =>
        {
            Err(RuleError::DeployDenied)
        }
        _ => Ok(()),
    }
}

fn replace(st: &mut GameState, ship: ObjectId, data: Option<Ship>, fx: &mut Effects) {
    let before = st.ships.remove(&ship);
    if before != data {
        fx.ops.push(UndoOp::BoardChange {
            ship,
            before: before.map(Box::new),
            after: data.clone().map(Box::new),
        });
    }
    if let Some(s) = data {
        st.ships.insert(ship, s);
    }
}

pub(crate) fn dock(st: &mut GameState, id: ObjectId, carrier: ObjectId) -> Effects {
    let mut fx = Effects {
        events: vec![Event::Docked { ship: id, carrier }],
        ops: vec![],
    };
    let ship = st.ships[&id].clone();
    let mut host = st.ships[&carrier].clone();
    let original = host.card.take().unwrap();
    host.card = Some(linked(&original, ship.card.as_ref().unwrap()));
    if st.phase == Phase::Setup {
        st.reserve.initial.push(id);
    }
    if st.phase == Phase::System {
        st.reserve.used.push(id);
    }
    if st.reserve.overlap.take().is_some()
        && let Some(i) = st.pending.iter().position(|p| {
            p.ship == id
                && matches!(
                    p.kind,
                    crate::state::PendingKind::Roll {
                        reason: crate::state::RollReason::FriendlyOverlap
                    }
                )
        })
    {
        fx.ops.push(UndoOp::Pending {
            item: st.pending.remove(i),
            index: i as u16,
            added: false,
        });
    }
    if let Some(dial) = st.dials.remove(&id) {
        fx.ops.push(UndoOp::DialRemoved { ship: id, dial });
    }
    replace(st, id, None, &mut fx);
    replace(st, carrier, Some(host), &mut fx);
    st.reserve.docked.insert(
        id,
        Docked {
            carrier,
            ship,
            original,
            shared: 0,
        },
    );
    fx
}

pub(crate) fn check_overlap(st: &mut GameState, id: ObjectId, bumped: &[ObjectId]) {
    if let Some(s) = st.ship(id)
        && let Some(&c) = bumped.iter().find(|&&c| {
            st.ship(c).is_some_and(|t| compatible(s, t)) && st.reserve.passenger(c).is_none()
        })
    {
        st.reserve.overlap = Some((id, c));
    }
}

pub(crate) fn after(st: &mut GameState) {
    if let Some((id, c)) = st.reserve.overlap
        && (st.ship(c).is_none()
            || st
                .ship(id)
                .is_none_or(|s| !super::activation::owes_roll(st, id, s.owner)))
    {
        st.reserve.overlap = None;
    }
}

pub(crate) fn postpone(st: &mut GameState, carrier: ObjectId) -> bool {
    let Some(ship) = st.reserve.passenger(carrier) else {
        return false;
    };
    if st.reserve.emergency.is_none()
        && st.pending.is_empty()
        && st.rolls.is_empty()
        && !st.abilities.busy()
        && st.attack.is_none()
        && st.devices.choice.is_none()
    {
        st.reserve.emergency = Some(ship);
    }
    true
}

pub(crate) fn lost(st: &mut GameState, carrier: ObjectId, fx: &mut Effects) {
    if let Some(id) = st.reserve.passenger(carrier) {
        let d = st.reserve.docked.remove(&id).unwrap();
        replace(st, id, Some(d.ship), fx);
        reducer::remove_ship(st, id, true, &mut fx.events, &mut fx.ops);
    }
}

fn detach(st: &mut GameState, id: ObjectId, rear: bool, fx: &mut Effects) -> ObjectId {
    let Docked {
        mut ship,
        carrier,
        original,
        ..
    } = st.reserve.docked.remove(&id).unwrap();
    let mut host = st.ships[&carrier].clone();
    // Wirtualna pozycja wyrównuje przednią krawędź promu z prowadnicami
    // nosiciela. Wykonanie korzysta ze zwykłego szablonu i reguł kolizji.
    let origin = Pose::new(
        host.pose.x,
        host.pose.y,
        host.pose.heading + if rear { 180_000 } else { 0 },
    );
    let p = origin
        .frame()
        .to_world(0., (host.size.mm() - ship.size.mm()) / 2.);
    ship.pose = Pose::from_mm(p.x, p.y, origin.heading_deg());
    if pup(&ship) {
        let c = ship.card.as_mut().unwrap();
        c.pilot = original.pilot.clone();
        ship.name = host.name.clone();
        c.initiative = original.initiative;
        c.program = original.program.clone();
        c.charges = original.charges;
        c.charge_recover = original.charge_recover;
        reducer::set_counter(&mut ship, Counter::Charges, host.counter(Counter::Charges));
    }
    if st.phase != Phase::Setup {
        ship.activated = true;
    }
    host.card = Some(original);
    replace(st, carrier, Some(host), fx);
    let elapsed = super::queue(st)
        .into_iter()
        .filter(|q| q.done)
        .map(|q| q.initiative)
        .min();
    replace(st, id, Some(ship), fx);
    if st.phase == Phase::Engagement
        && elapsed.is_some_and(|step| super::initiative::step(st, id, &st.ships[&id]) >= step)
    {
        fx.ops.extend(reducer::set_round(st, id, None, Some(true)));
    }
    carrier
}

pub(crate) fn abandon(st: &mut GameState, id: ObjectId) -> Effects {
    let mut fx = Effects {
        events: vec![],
        ops: vec![],
    };
    st.reserve.emergency = None;
    detach(st, id, true, &mut fx);
    reducer::remove_ship(st, id, false, &mut fx.events, &mut fx.ops);
    fx
}

pub(crate) fn deploy(
    st: &mut GameState,
    ship: ObjectId,
    rear: bool,
    maneuver: Maneuver,
    check_alignment: bool,
) -> Result<Effects, ActionError> {
    let f = Flight {
        ship,
        rear,
        maneuver,
    };
    let mut fx = Effects {
        events: vec![],
        ops: vec![],
    };
    if st.reserve.emergency.is_some() {
        // Po obowiązkowym rzucie nie da się już wrócić do wyboru pozycji.
        if check_alignment && maneuver.tallon_offset().is_some() {
            let mut detached = st.clone();
            detach(
                &mut detached,
                ship,
                rear,
                &mut Effects {
                    events: vec![],
                    ops: vec![],
                },
            );
            super::check_tallon(&detached, ship, flight_run(&detached, f).maneuver)?;
        }
        st.reserve.flight = Some(f);
        fx.events.push(Event::EmergencySelected { ship });
        return Ok(fx);
    }
    st.reserve.used.push(ship);
    let before = st.clone();
    let carrier = detach(st, ship, rear, &mut fx);
    if check_alignment && maneuver.tallon_offset().is_some() {
        super::check_tallon(st, ship, flight_run(st, f).maneuver)?;
    }
    if !fly(st, f, false, &mut fx)? {
        *st = before;
        fx.ops.clear();
        fx.events = vec![Event::DeployedFrom {
            ship,
            carrier,
            emergency: false,
            success: false,
        }];
    } else {
        fx.events.push(Event::DeployedFrom {
            ship,
            carrier,
            emergency: false,
            success: true,
        });
    }
    Ok(fx)
}

pub(crate) fn before_damage(
    st: &mut GameState,
    id: ObjectId,
    fx: &mut Effects,
) -> Option<ObjectId> {
    let f = st.reserve.flight.filter(|f| f.ship == id)?;
    Some(detach(st, id, f.rear, fx))
}

pub(crate) fn after_damage(
    st: &mut GameState,
    carrier: ObjectId,
    fx: &mut Effects,
) -> Result<(), ActionError> {
    let f = st.reserve.flight.take().unwrap();
    st.reserve.emergency = None;
    let ship = f.ship;
    let success = !destroyed(&st.ships[&ship]) && fly(st, f, true, fx)?;
    if !success {
        reducer::remove_ship(st, ship, false, &mut fx.events, &mut fx.ops);
    }
    fx.events.push(Event::DeployedFrom {
        ship,
        carrier,
        emergency: true,
        success,
    });
    Ok(())
}

fn flight_run(st: &GameState, f: Flight) -> super::ManeuverRun {
    super::maneuver_run(
        st,
        f.ship,
        &st.ships[&f.ship],
        f.maneuver,
        super::maneuver_difficulty(st, f.ship, f.maneuver.on_dial()),
        false,
    )
}

fn fly(
    st: &mut GameState,
    f: Flight,
    emergency: bool,
    fx: &mut Effects,
) -> Result<bool, ActionError> {
    let id = f.ship;
    let run = flight_run(st, f);
    if super::resolve_ship_move(st, id, run.maneuver)?.kind == MoveKind::Blocked {
        return Ok(false);
    }
    let (events, ops) = reducer::execute_run(st, id, run)?;
    if !emergency && st.ship(id).is_some() {
        super::activation::after_deploy(st, id, f.maneuver.speed, &events);
    }
    fx.events.extend(events);
    fx.ops.extend(ops);
    Ok(true)
}

/// GA-97. Przypisanie karty i przeniesienie celu muszą cofać się razem.
pub(crate) fn assign(st: &mut GameState, fx: &mut Effects) -> Result<(), ActionError> {
    let Some(id) = fx.events.iter().find_map(|e| match e {
        Event::ConditionChanged {
            ship,
            xws,
            assigned: true,
        } if xws == "itstheresistance" => Some(*ship),
        _ => None,
    }) else {
        return Ok(());
    };
    let ship = st.ship(id).ok_or(RuleError::ReservePlacement)?.clone();
    let (source, slot) = st
        .ships
        .iter()
        .find_map(|(&other, s)| {
            if other == id || s.owner != ship.owner {
                return None;
            }
            s.card
                .as_ref()?
                .upgrades
                .iter()
                .position(|u| u.card.xws == "ga97")
                .map(|slot| (other, slot as u8))
        })
        .ok_or(RuleError::ReservePlacement)?;
    if st.phase != Phase::Setup
        || !st.deployed.is_empty()
        || st
            .reserve
            .arriving
            .values()
            .any(|r| r.ship.owner == ship.owner)
        || st.reserve.passenger(id).is_some()
        || st.dials.contains_key(&id)
    {
        return Err(RuleError::ReservePlacement.into());
    }
    st.reserve
        .arriving
        .insert(id, Reinforcement { ship, source, slot });
    st.reserve.initial.push(id);
    replace(st, id, None, fx);
    Ok(())
}

fn crossed_edges(s: &Ship) -> u8 {
    let shape = crate::geometry::ship_shape(s.pose, s.size);
    let mut edges = 0;
    for p in shape.parts()[0].points() {
        for (i, d) in [p.x, -p.x, p.y, -p.y].into_iter().enumerate() {
            if d > 457.200_001 {
                edges |= 1 << i;
            }
        }
    }
    edges
}

pub(crate) fn offer_flight(st: &mut GameState, id: ObjectId, fx: &mut Effects) -> bool {
    let s = &st.ships[&id];
    if s.counter(Counter::Charges) == 0
        || !s.card.as_ref().is_some_and(|c| {
            c.program
                .abilities
                .iter()
                .any(|a| a.steps.contains(&crate::ability::Step::WithdrawAtEdge))
        })
    {
        return false;
    }
    st.reserve.fleeing.insert(id, crossed_edges(s));
    if st.phase == Phase::Activation {
        fx.ops.extend(reducer::set_round(st, id, Some(true), None));
    }
    true
}

pub(crate) fn fleeing(st: &GameState, id: ObjectId) -> bool {
    st.reserve.fleeing.contains_key(&id)
}

pub(crate) fn flee_instead(
    st: &mut GameState,
    id: ObjectId,
    fx: &mut Effects,
) -> Result<(), ActionError> {
    let edges = *st
        .reserve
        .fleeing
        .get(&id)
        .ok_or(RuleError::ReservePlacement)?;
    withdraw(st, id, edges, fx)
}

pub(crate) fn close_flight(st: &mut GameState, previous: &Reserve, fx: &mut Effects) {
    for &id in previous.fleeing.keys() {
        if st.reserve.fleeing.remove(&id).is_some() {
            reducer::remove_ship(st, id, true, &mut fx.events, &mut fx.ops);
        }
    }
}

pub(crate) fn withdraw(
    st: &mut GameState,
    id: ObjectId,
    edges: u8,
    fx: &mut Effects,
) -> Result<(), ActionError> {
    let ship = st.ship(id).ok_or(RuleError::ReservePlacement)?.clone();
    if edges == 0 || edges > 15 || destroyed(&ship) {
        return Err(RuleError::ReservePlacement.into());
    }
    st.reserve.fleeing.remove(&id);
    st.reserve.returning.insert(
        id,
        Returning {
            ship,
            round: st.round,
            edges,
        },
    );
    if let Some(dial) = st.dials.remove(&id) {
        fx.ops.push(UndoOp::DialRemoved { ship: id, dial });
    }
    replace(st, id, None, fx);
    fx.events.push(Event::Withdrew { ship: id });
    Ok(())
}

pub fn required(st: &GameState) -> Option<ObjectId> {
    if st.phase == Phase::Setup
        || st.attack.is_some()
        || st.abilities.busy()
        || !st.pending.is_empty()
        || st.devices.choice.is_some()
        || !st.rolls.is_empty()
        || st.reserve.emergency.is_some()
    {
        return None;
    }
    let returning = st
        .reserve
        .returning
        .iter()
        .filter(|(_, r)| st.phase == Phase::Planning && st.round > r.round)
        .map(|(&id, r)| (id, r.ship.owner));
    st.reserve
        .arriving
        .iter()
        .filter(|(_, r)| {
            st.ship(r.source).is_none_or(|s| {
                destroyed(s)
                    || st.phase == Phase::Planning
                        && s.card
                            .as_ref()
                            .and_then(|c| c.upgrades.get(usize::from(r.slot)))
                            .is_some_and(|u| {
                                s.counter(Counter::UpgradeCharges(r.slot)) == u.charges
                            })
            })
        })
        .map(|(&id, r)| (id, r.ship.owner))
        .chain(returning)
        .min_by_key(|&(id, owner)| (Some(owner) != st.first_player, id))
        .map(|(id, _)| id)
}

fn placement(st: &GameState, actor: PlayerId, id: ObjectId, pose: Pose) -> Result<(), RuleError> {
    if required(st) != Some(id) || !crate::state::pose_ok(pose) {
        return Err(RuleError::ReservePlacement);
    }
    let s = st.reserve.ship(id).ok_or(RuleError::ReservePlacement)?;
    let edges = st.reserve.returning.get(&id).map_or(15, |r| r.edges);
    if s.owner != actor || super::off_mat(pose, s.size) {
        return Err(RuleError::ReservePlacement);
    }
    let shape = crate::geometry::ship_shape(pose, s.size);
    let at_edge = [0, 1, 2, 3].iter().any(|i| {
        edges & (1 << i) != 0
            && shape.parts()[0].points().iter().all(|p| {
                let mm = match i {
                    0 => p.x,
                    1 => -p.x,
                    2 => p.y,
                    _ => -p.y,
                };
                457_200 - libm::round(mm * 1000.) as i64 <= super::RANGE_BAND_UM
            })
    });
    if !at_edge {
        return Err(RuleError::ReservePlacement);
    }
    for t in st.ships.values() {
        if shape.overlaps(&crate::geometry::ship_shape(t.pose, t.size)) {
            return Err(RuleError::DeployOverlap);
        }
        if st.reserve.arriving.contains_key(&id)
            && s.owner != t.owner
            && measure((pose, s.size), (t.pose, t.size), &[], &[])
                .base_range
                .is_some_and(|r| r <= 3)
        {
            return Err(RuleError::DeployReserveEnemy);
        }
    }
    Ok(())
}

pub(crate) fn place(st: &mut GameState, id: ObjectId, pose: Pose) -> Effects {
    let mut fx = Effects {
        events: vec![Event::ReservePlaced { ship: id }],
        ops: vec![],
    };
    if let Some(Returning { mut ship, .. }) = st.reserve.returning.remove(&id) {
        ship.pose = pose;
        ship.activated = false;
        ship.engaged = false;
        replace(st, id, Some(ship), &mut fx);
        return fx;
    }
    let Reinforcement {
        mut ship, source, ..
    } = st.reserve.arriving.remove(&id).unwrap();
    let early = st.ship(source).is_none_or(destroyed);
    ship.pose = pose;
    ship.conditions.retain(|c| c.xws != "itstheresistance");
    ship.activated = !matches!(st.phase, Phase::Planning);
    if st.phase == Phase::Engagement
        && let Some(n) = super::queue(st)
            .into_iter()
            .filter(|q| q.done)
            .map(|q| q.initiative)
            .min()
    {
        ship.engaged = ship.initiative() >= n;
    }
    let owner = ship.owner;
    replace(st, id, Some(ship), &mut fx);
    if early {
        super::tokens::gain(st.ships.get_mut(&id).unwrap(), id, Token::Disarm, &mut fx);
        super::tokens::gained(st, owner, id, Token::Disarm, &mut fx);
    }
    fx.events.push(Event::ConditionChanged {
        ship: id,
        xws: "itstheresistance".into(),
        assigned: false,
    });
    fx
}
