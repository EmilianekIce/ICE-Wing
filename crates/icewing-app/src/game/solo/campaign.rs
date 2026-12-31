//! Campaign setup goes through the same local sessions and replay checks as Solo.
use icewing_core::{
    Action, PlayerId,
    geometry::Pose,
    rules::{deployment, mission::Scenario},
    state::{Phase, RollSpec},
};
use icewing_data::PackData;
use icewing_net::{Session, SessionEvent};
use serde_json::json;

use super::yavin;

type Formation = [(&'static str, Pose); 4];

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

pub(super) fn setup(
    host: &mut Session,
    guest: &mut Session,
    data: &PackData,
    scenario: Scenario,
) -> Result<(), String> {
    let fleets = match scenario {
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
        _ => return Err("Unknown campaign mission.".into()),
    };
    sync(host, guest)?;
    if !host.state().squads_ready() {
        for (session, (faction, formation)) in [&mut *host, &mut *guest].into_iter().zip(fleets) {
            let pilots = formation.map(|(id, _)| json!({ "id": id }));
            let list = json!({ "faction": faction, "pilots": pilots });
            let (_, cards) = icewing_data::squad::import(&list.to_string(), data, None)
                .map_err(|e| format!("Could not load {faction}. {e}"))?;
            session.propose(Action::SpawnSquad {
                player: session.me(),
                squad: cards.squad,
            });
        }
        sync(host, guest)?;
    }
    if host.state().mission.scenario != scenario {
        host.propose(Action::SetScenario { scenario });
        sync(host, guest)?;
    }
    if host.state().first_player.is_none() {
        host.roll(RollSpec::FirstPlayer);
        sync(host, guest)?;
    }
    // On resuming an interrupted setup, current() excludes placed ships.
    for _ in 0..host.state().ships.len() {
        let state = host.state();
        let Some((&object, ship)) = state
            .ships
            .iter()
            .find(|&(&id, _)| deployment::current(state, id))
        else {
            break;
        };
        let (_, formation) = fleets[usize::from(ship.owner.index())];
        let pose = formation
            .into_iter()
            .find(|(id, _)| ship.card.as_ref().is_some_and(|c| c.pilot.xws == *id))
            .ok_or("Unknown pilot in the campaign formation.")?
            .1;
        let session = match ship.owner {
            PlayerId::Host => &mut *host,
            PlayerId::Guest => &mut *guest,
        };
        session.propose(Action::SetPose { object, pose });
        sync(host, guest)?;
    }
    host.propose(Action::NextPhase);
    guest.propose(Action::NextPhase);
    sync(host, guest)?;
    if host.state().phase != Phase::Planning {
        return Err("Deployment did not reach Planning.".into());
    }
    host.state().validate().map_err(|e| e.to_string())
}
