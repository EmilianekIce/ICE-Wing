//! Each campaign player advances only their part of the shared setup.
use icewing_core::{
    Action, GameState, PlayerId,
    geometry::Pose,
    rules::{deployment, mission::Scenario},
    squad::Squad,
    state::{Phase, RollSpec},
};
use icewing_data::PackData;
use icewing_net::{Session, SessionEvent};
use serde_json::json;

use super::yavin;

mod trilogy;
pub(crate) use trilogy::wing_names;

type Formation = [(&'static str, Pose); 4];
type Fleet = (&'static str, Formation);

// The Jedi have a straight approach to the rescue zone. Dooku's large
// base and Jag's medium one need a little more depth in the deployment zone.
const REPUBLIC: Formation = [
    (
        "anakinskywalker-siegeofcoruscant",
        Pose::new(-55_000, -380_000, 0),
    ),
    (
        "obiwankenobi-siegeofcoruscant",
        Pose::new(55_000, -380_000, 0),
    ),
    ("jag-siegeofcoruscant", Pose::new(-190_000, -395_000, 0)),
    ("kickback-siegeofcoruscant", Pose::new(190_000, -385_000, 0)),
];
const SEPARATISTS: Formation = [
    (
        "countdooku-siegeofcoruscant",
        Pose::new(0, 407_000, 180_000),
    ),
    (
        "dbs404-siegeofcoruscant",
        Pose::new(110_000, 395_000, 180_000),
    ),
    (
        "dis347-siegeofcoruscant",
        Pose::new(-130_000, 385_000, 180_000),
    ),
    (
        "dist81-siegeofcoruscant",
        Pose::new(230_000, 385_000, 180_000),
    ),
];

// Two pairs line up opposite the generators, with a second wave near the bridge.
const ENDOR_REBELS: Formation = [
    (
        "wedgeantilles-battleoverendor",
        Pose::new(-185_000, -380_000, 0),
    ),
    (
        "tychocelchu-battleoverendor",
        Pose::new(185_000, -380_000, 0),
    ),
    ("yendor-battleoverendor", Pose::new(-88_000, -385_000, 0)),
    ("adonfox-battleoverendor", Pose::new(88_000, -385_000, 0)),
];
const ENDOR_EMPIRE: Formation = [
    (
        "soontirfel-battleoverendor",
        Pose::new(185_000, 385_000, 180_000),
    ),
    (
        "captainyorr-battleoverendor",
        Pose::new(-185_000, 385_000, 180_000),
    ),
    (
        "lieutenanthebsly-battleoverendor",
        Pose::new(-65_000, 405_000, 180_000),
    ),
    (
        "mausmonare-battleoverendor",
        Pose::new(65_000, 405_000, 180_000),
    ),
];

fn poll(session: &mut Session) -> Result<(), String> {
    for event in session.poll() {
        match event {
            SessionEvent::Rejected { error, .. } => return Err(error.to_string()),
            SessionEvent::Desync { error }
            | SessionEvent::HistoryRejected(error)
            | SessionEvent::Fatal(error)
            | SessionEvent::Error(error) => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

// Local transport is synchronous. Deliver the host's offer, the guest's
// answer and the confirmed result, including the shared setup roll.
fn sync(host: &mut Session, guest: &mut Session) -> Result<(), String> {
    poll(guest)?;
    poll(host)?;
    poll(guest)?;
    if !host.is_live() || !guest.is_live() || host.confirmed_hash() != guest.confirmed_hash() {
        return Err("The campaign tables could not synchronize.".into());
    }
    Ok(())
}

fn fleets(scenario: Scenario) -> Result<[Fleet; 2], String> {
    Ok(match scenario {
        Scenario::Yavin => [
            ("rebelalliance", yavin::REBELS),
            ("galacticempire", yavin::EMPIRE),
        ],
        Scenario::Coruscant => [
            ("galacticrepublic", REPUBLIC),
            ("separatistalliance", SEPARATISTS),
        ],
        Scenario::Endor => [
            ("rebelalliance", ENDOR_REBELS),
            ("galacticempire", ENDOR_EMPIRE),
        ],
        Scenario::Trilogy(battle) => trilogy::fleets(battle),
        _ => return Err("Unknown campaign mission.".into()),
    })
}

fn preset(data: &PackData, (faction, formation): Fleet) -> Result<Squad, String> {
    let pilots = formation.map(|(id, _)| json!({ "id": id }));
    let list = json!({ "faction": faction, "pilots": pilots });
    icewing_data::squad::import(&list.to_string(), data, None)
        .map(|(_, cards)| cards.squad)
        .map_err(|e| format!("Could not load {faction}. {e}"))
}

pub(crate) fn matches_squad(
    data: &PackData,
    scenario: Scenario,
    player: PlayerId,
    squad: &Squad,
) -> bool {
    fleets(scenario)
        .and_then(|fleets| preset(data, fleets[usize::from(player.index())]))
        .is_ok_and(|expected| expected == *squad)
}

// Version 0.8.18 used one identical list for both players. Only accept that
// exact pair in a saved game, never as independent choices for new squads.
pub(crate) fn matches_legacy_pair(
    data: &PackData,
    scenario: Scenario,
    host: &Squad,
    guest: &Squad,
) -> bool {
    let Scenario::Trilogy(battle) = scenario else {
        return false;
    };
    host == guest
        && preset(data, trilogy::legacy_fleets(battle)[0]).is_ok_and(|expected| expected == *host)
}

// Verify the actual cards, including their upgrades, before agreeing to play.
// This also works when a reconnect supplies a snapshot instead of SpawnSquad.
fn verify(state: &GameState, data: &PackData, fleets: &[Fleet; 2]) -> Result<(), String> {
    for (player, &fleet) in PlayerId::ALL.into_iter().zip(fleets) {
        let expected = preset(data, fleet)?;
        let actual = state.player(player);
        let cards = state
            .ships
            .values()
            .filter(|s| s.owner == player)
            .map(|s| s.card.as_ref());
        if actual.squad.as_ref() != Some(&expected.info())
            || actual.extras != expected.extras
            || !cards.eq(expected.ships.iter().map(Some))
        {
            return Err(format!("The {player:?} squad does not match the campaign."));
        }
    }
    Ok(())
}

/// Called once after polling. Leave all events to the normal online session
/// loop, including confirmations of the local player's own proposals.
pub(crate) fn advance_online(session: &mut Session, data: &PackData) -> Result<(), String> {
    let Some(scenario) = session.campaign() else {
        return Ok(());
    };
    advance(session, data, scenario)
}

fn advance(session: &mut Session, data: &PackData, scenario: Scenario) -> Result<(), String> {
    let state = session.state();
    let me = session.me();
    if state.phase != Phase::Setup
        || !session.is_live()
        || !session.is_live_game()
        || session.manual().is_some()
        || session.pending_proposals() != 0
        || session.phase_ready(me)
    {
        return Ok(());
    }
    if !state.rolls.is_empty() {
        // The session finishes the existing roll on its own. Never replace
        // an interrupted commitment with a second first-player roll.
        if state.rolls.iter().any(|(&id, roll)| {
            roll.owner == me && session.secrets().reveal_roll(state, id).is_none()
        }) {
            return Err("The private save for the campaign setup roll is missing.".into());
        }
        return Ok(());
    }
    // A resumed 0.8.18 deployment keeps its original formation. The matching
    // headers select the preset. verify() still checks every card on the table.
    let fleets = match scenario {
        Scenario::Trilogy(battle)
            if state.squads_ready()
                && state.player(PlayerId::Host).squad == state.player(PlayerId::Guest).squad =>
        {
            trilogy::legacy_fleets(battle)
        }
        _ => fleets(scenario)?,
    };
    if state.mission.scenario != Scenario::Manual && state.mission.scenario != scenario {
        return Err("The campaign does not match the saved mission.".into());
    }
    if !state.squads_ready() {
        // A private offer isn't part of the public table yet. In particular,
        // the host may spend many frames waiting for the guest's reply.
        if state.player(me).squad.is_none() && session.pending_squad().is_none() {
            let squad = preset(data, fleets[usize::from(me.index())])?;
            session.propose(Action::SpawnSquad { player: me, squad });
        }
        return Ok(());
    }
    if state.mission.scenario == Scenario::Manual {
        if me == PlayerId::Host {
            verify(state, data, &fleets)?;
            session.propose(Action::SetScenario { scenario });
        }
        return Ok(());
    }
    if state.first_player.is_none() {
        if me == PlayerId::Host {
            session.roll(RollSpec::FirstPlayer);
        }
        return Ok(());
    }
    let mut next = None;
    // SpawnSquad allocates IDs in list order, just as in verify(). Two
    // generic pilots can have the same XWS ID but occupy different slots.
    let mut slots = fleets.each_ref().map(|(_, formation)| formation.iter());
    for (&object, ship) in &state.ships {
        let &(_, pose) = slots[usize::from(ship.owner.index())]
            .next()
            .filter(|(id, _)| ship.card.as_ref().is_some_and(|c| c.pilot.xws == *id))
            .ok_or("Unknown pilot in the campaign formation.")?;
        if deployment::placed(state, object) && ship.pose != pose {
            return Err("A ship is outside its campaign formation.".into());
        }
        if next.is_none() && deployment::current(state, object) {
            next = Some((ship.owner, object, pose));
        }
    }
    if let Some((owner, object, pose)) = next {
        if owner == me {
            deployment::check(state, me, object, pose).map_err(|e| e.to_string())?;
            session.propose(Action::SetPose { object, pose });
        }
        return Ok(());
    }
    session.can_confirm_phase().map_err(|e| e.to_string())?;
    verify(state, data, &fleets)?;
    session.propose(Action::NextPhase);
    Ok(())
}

pub(super) fn setup(
    host: &mut Session,
    guest: &mut Session,
    data: &PackData,
    scenario: Scenario,
) -> Result<(), String> {
    sync(host, guest)?;
    // Local transport completes each exchange synchronously. Stop if both
    // players are waiting without a new confirmed action.
    while host.state().phase == Phase::Setup {
        let seq = host.state().seq;
        advance(host, data, scenario)?;
        advance(guest, data, scenario)?;
        sync(host, guest)?;
        if host.state().seq == seq {
            return Err("Campaign deployment did not advance.".into());
        }
    }
    if host.state().phase != Phase::Planning {
        return Err("Deployment did not reach Planning.".into());
    }
    host.state().validate().map_err(|e| e.to_string())
}
