//! Full games with both sides using the production session/decision adapter.
use super::*;
use icewing_core::{
    rules::mission::{self, Scenario},
    state::RollSpec,
};
use icewing_data::{PackData, squad::import};
use icewing_net::{Role, SessionConfig, SessionEvent};

const PRACTICE: &str = r#"{
    "faction":"rebelalliance",
    "pilots":[{"id":"aceone","ship":"testwing"},{"id":"novapilot-xwa","ship":"testwing"}]
}"#;

fn fixture() -> PackData {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../icewing-data/tests/fixtures/pack");
    PackData::load(&path).unwrap()
}

fn pump(s: &mut Session) {
    for event in s.poll() {
        match event {
            SessionEvent::Rejected { action, error } => panic!(
                "{:?} at {} {:?}, round {}: {action:?} rejected: {error}",
                s.me(),
                s.state().seq,
                s.state().phase,
                s.state().round
            ),
            SessionEvent::Fatal(msg)
            | SessionEvent::Error(msg)
            | SessionEvent::HistoryRejected(msg) => panic!("{msg}"),
            _ => {}
        }
    }
}

fn drive(s: &mut Session, pilot: &mut Pilot) -> bool {
    let me = s.me();
    if s.pending_proposals() != 0 || !s.state().rolls.is_empty() || s.phase_ready(me) {
        return false;
    }
    if let Some(decision) = pilot.decide(s.state(), me) {
        assert!(submit(s, decision));
    } else if s.can_confirm_phase().is_ok() {
        s.propose(Action::NextPhase);
    } else {
        return false;
    }
    true
}

fn duel(
    data: &PackData,
    scenario: Scenario,
    levels: [Level; 2],
    lists: [&str; 2],
) -> Option<PlayerId> {
    let cfg = SessionConfig::new(Role::Host, "Practice");
    let (mut host, mut guest) = Session::local_pair(cfg, "AI", None).unwrap();
    assert!(host.ticket().is_none() && guest.ticket().is_none());
    pump(&mut host);
    pump(&mut guest);
    let [(a, left), (b, right)] = lists.map(|x| import(x, data, None).unwrap());
    let mut red = Pilot::new(levels[0], a.obstacles);
    let mut blue = Pilot::new(levels[1], b.obstacles);
    for (s, squad) in [(&mut guest, right.squad), (&mut host, left.squad)] {
        assert!(s.is_live_game() && s.is_live());
        s.propose(Action::SpawnSquad {
            player: s.me(),
            squad,
        });
        assert!(s.pending_squad().is_some() && !s.state().squads_ready());
    }
    pump(&mut guest);
    pump(&mut host);
    assert!(host.state().squads_ready());
    if levels.contains(&Level::Master) {
        let mut resume = SessionConfig::new(Role::Host, "Practice");
        resume.load = Some(host.save_file());
        let hash = host.confirmed_hash();
        (host, guest) = Session::local_pair(resume, "AI", None).unwrap();
        pump(&mut guest);
        pump(&mut host);
        assert_eq!(host.confirmed_hash(), hash);
        assert_eq!(guest.confirmed_hash(), hash);
    }
    let mut idle = 0;
    for _ in 0..8000 {
        pump(&mut host);
        pump(&mut guest);
        let st = host.state();
        if st.mission.finished() {
            assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
            st.validate().unwrap();
            assert_eq!(host.save_file().checked_live_restore().unwrap(), *st);
            assert_eq!(guest.save_file().checked_live_restore().unwrap(), *st);
            let scores = PlayerId::ALL.map(|p| mission::score(st, p).total());
            let result = mission::result(st).unwrap();
            let attacks = host
                .log()
                .iter()
                .filter(|e| {
                    matches!(
                        e.action,
                        Action::Engage { .. } | Action::EngageObstructed { .. }
                    )
                })
                .count();
            println!(
                "{scenario:?} {levels:?} {scores:?} {result:?}, {} rounds, {attacks} attacks, {} entries",
                st.round, st.seq
            );
            return result.winner();
        }
        if st.phase == Phase::Setup
            && st.first_player.is_none()
            && st.rolls.is_empty()
            && st.obstacles.tokens.len() == 6
        {
            if st.mission.scenario == Scenario::Manual {
                host.propose(Action::SetScenario { scenario });
            } else {
                host.roll(RollSpec::FirstPlayer);
            }
            continue;
        }
        if idle > 12 {
            panic!(
                "Stalled in {:?} {} at {}: {:?}, queue {:?}, wait {:?}, attack {:?}, pending {:?}, ready {:?}",
                st.phase,
                st.round,
                st.seq,
                host.can_confirm_phase(),
                icewing_core::rules::live_queue(st),
                st.abilities.runs.last().and_then(|r| r.wait.as_ref()),
                st.attack.as_ref().map(|a| a.step),
                st.pending,
                PlayerId::ALL.map(|p| host.phase_ready(p))
            );
        }
        // One side at a time. Pump the frames before the next decision,
        // just as the client checks pending proposals before acting.
        if !st.rolls.is_empty() || guest.pending_proposals() != 0 {
            idle += 1;
            continue;
        }
        if drive(&mut host, &mut red) || drive(&mut guest, &mut blue) {
            idle = 0;
        } else {
            idle += 1;
        }
    }
    panic!(
        "Runaway game at {} {:?}",
        host.state().seq,
        host.state().phase
    );
}

#[test]
fn local_players_finish_and_replay_a_live_game() {
    duel(
        &fixture(),
        Scenario::Scramble,
        [Level::Pilot, Level::Ace],
        [PRACTICE; 2],
    );
}

#[test]
fn resume_after_both_players_commit_private_dials() {
    let data = fixture();
    let (_, list) = import(PRACTICE, &data, None).unwrap();
    let path = std::env::temp_dir().join(format!(
        "icewing-solo-{:x}",
        u64::from_le_bytes(icewing_net::random_bytes())
    ));
    let private = path.with_extension("ai.icesecret");
    let mut cfg = SessionConfig::new(Role::Host, "Practice");
    cfg.secrets_path = Some(path.clone());
    let (mut host, mut guest) =
        Session::local_pair(cfg.clone(), "AI", Some(private.clone())).unwrap();
    pump(&mut guest);
    for session in [&mut host, &mut guest] {
        session.propose(Action::SpawnSquad {
            player: session.me(),
            squad: list.squad.clone(),
        });
    }
    pump(&mut guest);
    pump(&mut host);

    let mut a = Pilot::new(Level::Pilot, vec![]);
    let mut b = Pilot::new(Level::Expert, vec![]);
    for _ in 0..100 {
        pump(&mut host);
        pump(&mut guest);
        if host.state().dials.len() == 4 {
            break;
        }
        if host.state().phase == Phase::Setup
            && host.state().first_player.is_none()
            && host.state().obstacles.tokens.len() == 6
            && host.state().rolls.is_empty()
        {
            if host.state().mission.scenario == Scenario::Manual {
                host.propose(Action::SetScenario {
                    scenario: Scenario::ChanceEngagement,
                });
            } else {
                host.roll(RollSpec::FirstPlayer);
            }
        } else if !drive(&mut host, &mut a) {
            drive(&mut guest, &mut b);
        }
    }
    assert_eq!(host.state().dials.len(), 4);
    let hash = host.confirmed_hash();
    cfg.load = Some(host.save_file());
    drop((host, guest));
    let Err(error) = Session::local_pair(cfg.clone(), "AI", None) else {
        panic!("resumed with unrecoverable AI dials");
    };
    assert!(error.to_string().contains(".ai.icesecret"));
    let (mut host, mut guest) = Session::local_pair(cfg, "AI", Some(private.clone())).unwrap();
    pump(&mut guest);
    pump(&mut host);
    for s in [&host, &guest] {
        assert_eq!(s.confirmed_hash(), hash);
        for (&ship, dial) in &s.state().dials {
            assert!(dial.revealed.is_none());
            assert_eq!(
                s.secrets().reveal_dial(s.state(), ship).is_some(),
                dial.owner == s.me()
            );
        }
    }
    for file in [private, path] {
        std::fs::remove_file(file).unwrap();
    }
}

#[test]
#[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to XWA 50P-2.2"]
fn generated_squads_finish_and_replay() {
    let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&dir).unwrap();
    for (i, faction) in random::factions().into_iter().enumerate() {
        let left = random::draw(&data, Some(faction), "").unwrap();
        let right = random::draw(&data, None, &left).unwrap();
        println!("{left} vs {right}");
        duel(
            &data,
            mission::XWA_MISSIONS[i % mission::XWA_MISSIONS.len()],
            [Level::Pilot, Level::Ace],
            [&left, &right],
        );
    }
}

/// Each task uses its own sessions and secrets. Keep a single worker by default
/// so the normal match log stays in order.
fn series<T: Send>(count: usize, run: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let workers = std::env::var("ICEWING_AI_WORKERS")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, count);
    if workers == 1 {
        return (0..count).map(run).collect();
    }
    let run = &run;
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..workers)
            .map(|start| {
                scope.spawn(move || (start..count).step_by(workers).map(run).collect::<Vec<_>>())
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect()
    })
}

#[test]
#[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to XWA 50P-2.2"]
fn republic_card_interactions_both_seats_all_missions() {
    let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&dir).unwrap();
    let republic = include_str!("../../../../../docs/scripts/solo/qa-republic.json");
    let other = include_str!("../../../../../docs/scripts/solo/practice/naboo-guard.json");
    for roster in [republic, other] {
        let (_, imported) = import(roster, &data, None).unwrap();
        assert_eq!(imported.squad.points, 50);
        assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
        assert!(icewing_data::squad::matches_pack(&imported.squad, &data));
    }
    series(mission::XWA_MISSIONS.len(), |i| {
        for lists in [[republic, other], [other, republic]] {
            duel(
                &data,
                mission::XWA_MISSIONS[i],
                [Level::Expert, Level::Expert],
                lists,
            );
        }
    });
}

#[test]
#[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to an installed card version"]
fn play_all_missions() {
    let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&dir).unwrap();
    let lists = [Squadron::Rebels.xws(), Squadron::Empire.xws()];
    for xws in lists {
        let (_, list) = import(xws, &data, None).unwrap();
        assert_eq!(list.squad.points, 50);
        assert!(list.warnings.is_empty(), "{:?}", list.warnings);
    }
    for challenger in [Level::Cadet, Level::Pilot, Level::Ace] {
        let mut wins = [0; 2];
        let scores = series(mission::XWA_MISSIONS.len(), |i| {
            let scenario = mission::XWA_MISSIONS[i];
            let mut score = [0; 2];
            for levels in [[Level::Expert, challenger], [challenger, Level::Expert]] {
                if let Some(winner) = duel(&data, scenario, levels, lists) {
                    score[usize::from(levels[usize::from(winner.index())] == Level::Expert)] += 1;
                }
            }
            score
        });
        for score in scores {
            for (sum, n) in wins.iter_mut().zip(score) {
                *sum += n;
            }
        }
        println!("Wins [{challenger:?}, Expert] = {wins:?}");
    }
}

#[test]
#[ignore = "requires ICEWING_EFFECTIVE_DIR pointing to XWA 50P-2.2"]
fn master_vs_expert() {
    let dir = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
    let data = PackData::load(&dir).unwrap();
    // Optional full series: one process per mission, rotating matchups.
    // The default smoke test still uses all squads and all five missions.
    let round = std::env::var("ICEWING_AI_MISSION").ok().map(|n| {
        let index = n.parse::<usize>().unwrap();
        assert!(index < mission::XWA_MISSIONS.len());
        index
    });
    let mut entries: Vec<_> = super::lists()
        .iter()
        .chain(super::tournaments())
        .map(|e| e.1)
        .collect();
    if entries.len() % 2 == 1 {
        entries.push(Squadron::Empire.xws());
    }
    let mirror = std::env::var("ICEWING_AI_MIRROR").is_ok_and(|s| s == "1");
    if !mirror && let Some(i) = round {
        entries[1..].rotate_left(i);
    }
    let mut wins = [0; 3];
    let pairs = if mirror {
        entries.len()
    } else {
        entries.len() / 2
    };
    let scores = series(pairs, |game| {
        let mut score = [0; 3];
        let lists = if mirror {
            // Same loadout, both seats, ordinary independent session dice.
            if round.is_some_and(|i| i != game % mission::XWA_MISSIONS.len()) {
                return score;
            }
            [entries[game]; 2]
        } else {
            [entries[game], entries[entries.len() - 1 - game]]
        };
        let names = lists.map(|x| {
            let (list, resolved) = import(x, &data, None).unwrap();
            assert_eq!(resolved.squad.points, 50, "{}", list.name);
            assert!(
                resolved.warnings.is_empty(),
                "{} {:?}",
                list.name,
                resolved.warnings
            );
            assert!(icewing_data::squad::matches_pack(&resolved.squad, &data));
            list.name
        });
        let mission = mission::XWA_MISSIONS[round.unwrap_or(game % mission::XWA_MISSIONS.len())];
        println!("Pair {game} {names:?}");
        for levels in [
            [Level::Master, Level::Expert],
            [Level::Expert, Level::Master],
        ] {
            let index = duel(&data, mission, levels, lists).map_or(2, |p| {
                usize::from(levels[usize::from(p.index())] == Level::Master)
            });
            score[index] += 1;
        }
        score
    });
    for score in scores {
        for (sum, n) in wins.iter_mut().zip(score) {
            *sum += n;
        }
    }
    println!("Wins [Expert, Master, draw] = {wins:?}");
}
