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

// Keep the XWS identity and starting position together. Initiative order may
// change with the setup roll, but it never swaps the pilots in a formation.
const REBELS: [(&str, Pose); 4] = [
    (
        "lukeskywalker-battleofyavin",
        Pose::new(-40_000, -380_000, 0),
    ),
    ("dutchvander-battleofyavin", Pose::new(40_000, -380_000, 0)),
    (
        "wedgeantilles-battleofyavin",
        Pose::new(-150_000, -385_000, 0),
    ),
    ("dextiree-battleofyavin", Pose::new(150_000, -385_000, 0)),
];
const EMPIRE: [(&str, Pose); 4] = [
    (
        "darthvader-battleofyavin",
        Pose::new(70_000, 410_000, 180_000),
    ),
    (
        "maulermithel-battleofyavin",
        Pose::new(-70_000, 390_000, 180_000),
    ),
    (
        "backstabber-battleofyavin",
        Pose::new(-180_000, 410_000, 180_000),
    ),
    (
        "idenversio-battleofyavin",
        Pose::new(210_000, 390_000, 180_000),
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
) -> Result<(), String> {
    sync(host, guest)?;
    if !host.state().squads_ready() {
        for (session, faction, formation) in [
            (&mut *host, "rebelalliance", REBELS),
            (&mut *guest, "galacticempire", EMPIRE),
        ] {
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
    if host.state().mission.scenario != Scenario::Yavin {
        host.propose(Action::SetScenario {
            scenario: Scenario::Yavin,
        });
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
        let formation = match ship.owner {
            PlayerId::Host => REBELS,
            PlayerId::Guest => EMPIRE,
        };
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
