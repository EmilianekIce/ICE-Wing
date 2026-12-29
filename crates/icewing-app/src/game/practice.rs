//! A disposable tutorial table. Both players use the same commands, phase
//! confirmations and dice protocol as in solo play.
use super::{Game, LineKind, NetSettings, Pack, Role, Session, SessionEvent, base_config, solo};
use icewing_ai::{Decision, Level, Pilot};
use icewing_core::{
    Action, GameState, PlayerId,
    geometry::{Maneuver, Pose},
    rules,
    state::Phase,
};

const TRAINER: &str = "Training opponent";
const TRAINER_MANEUVER: Maneuver = Maneuver::straight(2);
const SQUADS: [&str; 2] = [
    r#"{"faction":"rebelalliance","pilots":[{"id":"bluesquadronescort","ship":"t65xwing"}]}"#,
    r#"{"faction":"galacticempire","pilots":[{"id":"deltasquadronpilot","ship":"tieddefender"}]}"#,
];

pub(super) fn start(game: &mut Game, settings: &NetSettings, pack: &Pack) -> Result<(), String> {
    let (host, guest) = table(settings, pack, SQUADS)?;
    game.names.set(PlayerId::Host, &settings.name);
    game.names.set(PlayerId::Guest, TRAINER);
    game.peer_name = Some(TRAINER.into());
    game.session = Some(host);
    game.bot = Some(guest);
    game.solo = Some(solo::Opponent::new(Pilot::new(Level::Cadet, vec![])));
    game.practice = true;
    game.line(None, LineKind::Local, "Tutorial · This game is not saved.");
    Ok(())
}

fn poll(session: &mut Session) -> Result<(), String> {
    for event in session.poll() {
        match event {
            SessionEvent::Rejected { error, .. } => return Err(error.to_string()),
            SessionEvent::Fatal(msg)
            | SessionEvent::HistoryRejected(msg)
            | SessionEvent::Error(msg) => return Err(msg),
            _ => {}
        }
    }
    Ok(())
}

fn table(
    settings: &NetSettings,
    pack: &Pack,
    lists: [&str; 2],
) -> Result<(Session, Session), String> {
    let data = pack
        .data()
        .ok_or("The tutorial needs the card pack. Install the pack and restart ICE-Wing.")?;
    // Do not call host_config here. The tutorial never opens a profile key,
    // creates a save directory or persists either player's private dials.
    let mut config = base_config(settings, Role::Host, pack.data_version());
    config.squad_verifier = pack.squad_verifier();
    let (mut host, mut guest) =
        Session::local_pair(config, TRAINER, None).map_err(|e| e.to_string())?;
    poll(&mut host)?;
    poll(&mut guest)?;
    for (s, list) in [&mut host, &mut guest].into_iter().zip(lists) {
        let (_, cards) = icewing_data::squad::import(list, data, None)
            .map_err(|e| format!("The tutorial needs the X-wing and TIE Defender cards. {e}"))?;
        let expected = if s.me() == PlayerId::Host {
            Maneuver::straight(1)
        } else {
            TRAINER_MANEUVER
        };
        if !cards
            .squad
            .ships
            .first()
            .is_some_and(|ship| ship.dial.iter().any(|d| d.maneuver == expected))
        {
            return Err(
                "The tutorial needs both maneuver dials. Check the installed card pack.".into(),
            );
        }
        s.propose(Action::SpawnSquad {
            player: s.me(),
            squad: cards.squad,
        });
    }
    // Deliver both commitments and the simultaneous squad reveal in memory.
    poll(&mut guest)?;
    poll(&mut host)?;
    poll(&mut guest)?;

    // Only the initial positions on the empty mat bypass deployment zones.
    // At speeds 1 and 2, the ships finish at range 2. The Defender's shields
    // let it return fire even if the player rolls three hits.
    host.set_scripted(true);
    guest.set_scripted(true);
    for (player, pose) in [
        (PlayerId::Host, Pose::new(0, -180_000, 0)),
        (PlayerId::Guest, Pose::new(0, 180_000, 180_000)),
    ] {
        let (&object, _) = host
            .state()
            .ships
            .iter()
            .find(|(_, s)| s.owner == player)
            .ok_or("Could not place both tutorial ships. Check the installed card pack.")?;
        host.propose(Action::SetPose { object, pose });
    }
    host.propose(Action::NextPhase);
    poll(&mut host)?;
    poll(&mut guest)?;
    host.set_scripted(false);
    guest.set_scripted(false);
    if host.state().phase != Phase::Planning
        || host.confirmed_hash() != guest.confirmed_hash()
        || !host.is_live()
        || !guest.is_live()
    {
        return Err("The tutorial could not start both local players.".into());
    }
    Ok((host, guest))
}

/// Keep Undo available for the player's own decisions, never for the preset
/// setup or the transition into the first Planning phase.
pub(super) fn at_start(session: &Session) -> bool {
    let last = session.state().player(session.me()).undo.last();
    let start = session.log().iter().find(|e| e.action == Action::NextPhase);
    last.zip(start)
        .is_none_or(|(last, start)| last.seq <= start.seq)
}

pub(super) fn decide(pilot: &mut Pilot, st: &GameState) -> Option<Decision> {
    // Keep the first exchange predictable. Let the usual AI handle all dice
    // windows and choose between attacking and passing based on the real arc.
    if st.round == 1 {
        if st.phase == Phase::Planning
            && let Some(q) = rules::live_queue(st)
                .into_iter()
                .find(|q| q.current && q.owner == PlayerId::Guest)
        {
            return Some(Decision::CommitDial(q.ship, TRAINER_MANEUVER));
        }
        if let Some(ship) = rules::action_required(st)
            && st.unit_owner(ship) == Some(PlayerId::Guest)
        {
            return Some(Decision::Play(Action::SkipAction { ship }));
        }
    }
    pilot.decide(st, PlayerId::Guest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pack::active_from, profile::Profile};
    use icewing_core::{action::ShipAction, geometry::Direction, squad::Difficulty};
    use icewing_data::PackData;
    use std::path::PathBuf;

    fn settings() -> NetSettings {
        NetSettings {
            profile: Profile::new(None),
            name: "Player".into(),
            relay: icewing_net::RelayChoice::Disabled,
            bind: None,
            ticket_file: None,
        }
    }

    fn play_round(host: &mut Session, guest: &mut Session, turn_away: bool) {
        assert!(host.is_live_game() && guest.is_live_game());
        assert!(host.ticket().is_none() && guest.ticket().is_none());
        assert_eq!(host.state().phase, Phase::Planning);
        assert!(at_start(host));
        let (&ship, _) = host
            .state()
            .ships
            .iter()
            .find(|(_, s)| s.owner == PlayerId::Host)
            .unwrap();
        let maneuver = if turn_away {
            Maneuver::turn(Direction::Right, 2)
        } else {
            Maneuver::straight(1)
        };
        host.commit_dial(ship, maneuver);
        assert!(!at_start(host));
        let mut player = Pilot::new(Level::Cadet, vec![]);
        let mut trainer = Pilot::new(Level::Cadet, vec![]);
        for _ in 0..200 {
            poll(host).unwrap();
            poll(guest).unwrap();
            let st = host.state();
            if st.phase == Phase::End {
                assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
                st.validate().unwrap();
                let shots: Vec<_> = host
                    .log()
                    .iter()
                    .filter(|e| {
                        matches!(
                            e.action,
                            Action::Engage { .. } | Action::EngageObstructed { .. }
                        )
                    })
                    .map(|e| e.actor)
                    .collect();
                if turn_away {
                    assert!(!shots.contains(&PlayerId::Host));
                } else {
                    assert_eq!(shots, [PlayerId::Host, PlayerId::Guest]);
                }
                return;
            }
            if !st.rolls.is_empty() || guest.pending_proposals() != 0 {
                continue;
            }
            for session in [&mut *host, &mut *guest] {
                let me = session.me();
                if session.phase_ready(me) {
                    continue;
                }
                let st = session.state();
                let decision = if me == PlayerId::Guest {
                    decide(&mut trainer, st)
                } else if rules::action_required(st) == Some(ship) {
                    Some(Decision::Play(if turn_away {
                        Action::SkipAction { ship }
                    } else {
                        Action::PerformAction {
                            ship,
                            action: ShipAction::Focus,
                            difficulty: Difficulty::White,
                        }
                    }))
                } else {
                    player.decide(st, me)
                };
                if let Some(d) = decision {
                    assert!(solo::submit(session, d));
                } else if session.can_confirm_phase().is_ok() {
                    session.propose(Action::NextPhase);
                } else {
                    continue;
                }
                break;
            }
        }
        panic!(
            "Tutorial stalled at {} in {:?}",
            host.state().seq,
            host.state().phase
        );
    }

    #[test]
    fn missing_cards_leave_no_session() {
        let mut game = Game::default();
        let error = start(&mut game, &settings(), &Pack::default()).unwrap_err();
        assert!(error.contains("card pack"));
        assert!(game.session.is_none() && game.bot.is_none() && !game.practice);
    }

    #[test]
    fn training_round_with_and_without_a_target() {
        let dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../icewing-data/tests/fixtures/pack");
        let pack = Pack {
            active: active_from(PackData::load(&dir).unwrap()),
            ..Pack::default()
        };
        let squads = [
            r#"{"faction":"rebelalliance","pilots":[{"id":"aceone","ship":"testwing"}]}"#,
            r#"{"faction":"rebelalliance","pilots":[{"id":"novapilot-xwa","ship":"testwing"}]}"#,
        ];
        for turn_away in [false, true] {
            let (mut host, mut guest) = table(&settings(), &pack, squads).unwrap();
            play_round(&mut host, &mut guest, turn_away);
        }
    }

    #[test]
    #[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to an installed card version"]
    fn tutorial_with_installed_cards() {
        let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
        let pack = Pack {
            active: active_from(PackData::load(&dir).unwrap()),
            ..Pack::default()
        };
        let mut game = Game::default();
        start(&mut game, &settings(), &pack).unwrap();
        assert!(game.practice && game.save_path.is_none() && game.solo.is_some());
        play_round(
            game.session.as_mut().unwrap(),
            game.bot.as_mut().unwrap(),
            false,
        );
        game.reset();
        assert!(!game.practice && game.session.is_none() && game.bot.is_none());
    }
}
