use super::*;
use crate::ability::{Limit, When};
use crate::geometry::device;
use crate::rules::ability::{self, AbilityRef, moments};
use crate::rules::devices::{self, Device};

/// Id pozostaje w wierszu, aby usunięcie wcześniejszego dodania nie
/// przepięło kolejnych operacji na inne urządzenie.
pub fn next_device_id(st: &GameState) -> Option<ObjectId> {
    if st.devices.tokens.len() >= devices::MAX_DEVICES {
        return None;
    }
    crate::reducer::next_object_id(st)
}

/// Przy wznowieniu gry silnik musi znać program detonacji danego żetonu.
pub fn device_supported(st: &GameState, ship: ObjectId, kind: DeviceKind) -> bool {
    let Some(s) = st.ship(ship) else {
        return false;
    };
    if kind.is_buoy() {
        return devices::buoy_carrier(s)
            && !st
                .devices
                .tokens
                .iter()
                .any(|d| d.ship == ship && d.kind == kind);
    }
    st.phase != Phase::Setup
        && (kind.obstacle().is_some() || devices::program(st, s.owner, kind).is_some())
}

pub(super) fn add(
    st: &mut GameState,
    id: ObjectId,
    ship: ObjectId,
    kind: DeviceKind,
    pose: Pose,
) -> Result<(), Problem> {
    if next_device_id(st) != Some(id) || !device_supported(st, ship, kind) {
        return Err(Problem::Object);
    }
    if !crate::state::pose_ok(pose) || !device::on_mat(kind, pose) {
        return Err(Problem::Pose);
    }
    let owner = st.ship(ship).ok_or(Problem::Ship)?.owner;
    crate::reducer::new_object_id(st).map_err(|_| Problem::Object)?;
    st.devices.tokens.push(Device {
        id,
        ship,
        owner,
        kind,
        pose,
        damage: 0,
        charges: if kind.is_team() { 2 } else { 0 },
        engaged: false,
        fuses: u8::from(matches!(
            kind,
            DeviceKind::ElectroProtonBomb | DeviceKind::ElectroChaff | DeviceKind::Blaze
        )),
    });
    Ok(())
}

pub(super) fn remove(st: &mut GameState, id: ObjectId) -> Result<(), Problem> {
    if st.devices.choice.is_some() || st.abilities.busy() {
        return Err(Problem::Waiting);
    }
    if st
        .attack
        .as_ref()
        .is_some_and(|a| a.attacker == id || a.defender == id)
    {
        return Err(Problem::Attack);
    }
    if !st.devices.manual_remove(id) {
        return Err(Problem::Object);
    }
    st.reserve.forget_locks(id);
    for ship in st.ships.values_mut() {
        ship.tokens.remove(&Token::Lock { target: id });
    }
    Ok(())
}

pub(super) fn fuses(st: &mut GameState, id: ObjectId, value: u8) -> Result<(), Problem> {
    let d = st
        .devices
        .tokens
        .iter_mut()
        .find(|d| d.id == id)
        .ok_or(Problem::Object)?;
    if d.kind.is_remote()
        || (d.kind.obstacle().is_some()
            && value
                > u8::from(matches!(
                    d.kind,
                    DeviceKind::Blaze | DeviceKind::ElectroChaff
                )))
    {
        return Err(Problem::Object);
    }
    d.fuses = value;
    Ok(())
}

/// Tylko limity przypisane do jednej zdolności. Użycie na konkretne
/// zdarzenie nie jest stanem całej karty, może istnieć wiele takich zdarzeń.
pub fn ability_used(st: &GameState, ship: ObjectId, card: CardSlot, ability: u8) -> Option<bool> {
    let src = AbilityRef {
        ship,
        card,
        ability,
    };
    let a = ability::spec(st, src)?;
    match (a.limit, &a.when) {
        (Limit::PerMoment | Limit::Unlimited, When::Action(_)) => Some(
            st.ship(ship)?
                .actions
                .contains(&ActionKind::Card { card, ability }),
        ),
        (Limit::Unlimited, _) | (Limit::PerMoment, When::Event(..)) => None,
        _ => Some(!moments::limit_ok(st, src, a, None)),
    }
}

pub(super) fn set_used(
    st: &mut GameState,
    ship: ObjectId,
    card: CardSlot,
    ability: u8,
    value: bool,
) -> Result<(), Problem> {
    let old = ability_used(st, ship, card, ability).ok_or(Problem::Card)?;
    let src = AbilityRef {
        ship,
        card,
        ability,
    };
    let a = ability::spec(st, src).ok_or(Problem::Card)?.clone();
    if matches!(a.when, When::Action(_)) {
        let actions = &mut ship_mut(st, ship)?.actions;
        let kind = ActionKind::Card { card, ability };
        if value {
            actions.insert(kind);
        } else {
            actions.remove(&kind);
        }
        if matches!(a.limit, Limit::PerMoment | Limit::Unlimited) {
            return Ok(());
        }
    }
    if old == value {
        return Ok(());
    }
    if value {
        if st.abilities.used.len() >= ability::MAX_USED {
            return Err(Problem::Bounds);
        }
        moments::mark_used(st, src, a.limit, None);
    } else {
        let attack = st.attack.as_ref().map_or(0, |x| x.seq);
        st.abilities
            .used
            .retain(|u| u.src != src || !moments::in_scope(u, &a, st.round, st.phase, attack));
    }
    Ok(())
}
