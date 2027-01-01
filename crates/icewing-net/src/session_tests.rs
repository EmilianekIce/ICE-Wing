//! Testy sesji (`cargo test -p icewing-net session`): dwie sesje w jednym procesie przez
//! prawdziwe iroh na 127.0.0.1 (bez relay i bez usług n0).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use icewing_core::action::{Action, ActionError, Event};
use icewing_core::geometry::{BaseSize, Maneuver, ManeuverExtra, ObjectId, Pose};
use icewing_core::rules::mission::{self, ResultOfGame, Scenario};
use icewing_core::rules::{self, Point};
use icewing_core::save::SaveFile;
use icewing_core::squad::{ArcAttack, CardRef, DialManeuver, Difficulty, ShipCard, Squad};
use icewing_core::state::{
    AttackStep, Counter, DieColor, DieFace, ModSource, Phase, PlayerId, RollOutcome, RollSpec,
    Token, state_hash,
};

use super::*;

const STEP_TIMEOUT: Duration = Duration::from_secs(30);

#[test]
fn campaign_online_guard_covers_saved_games_and_rolls() {
    use PlayerId::{Guest, Host};
    let start = GameState::new(GameId([7; 16]));
    let battles = [Scenario::Yavin, Scenario::Coruscant, Scenario::Endor];
    let roll = |spec| Action::RollCommit {
        spec,
        commit: [1; 32],
    };
    for battle in [None].into_iter().chain(battles.map(Some)) {
        let guard = CampaignGuard {
            battle,
            verifier: None,
        };
        let empty = SaveFile::new(start.clone(), vec![]);
        guard.save(&empty).unwrap();
        for scenario in battles {
            let mut state = start.clone();
            let action = Action::SetScenario { scenario };
            assert!(guard.action(Guest, &action).is_err());
            let (entry, _) = execute(&mut state, Host, action).unwrap();
            let save = SaveFile::new(start.clone(), vec![entry]);
            assert_eq!(guard.save(&save).is_ok(), battle == Some(scenario));
            assert!(guard.save(&SaveFile::new(state, vec![])).is_err());
        }
        for scenario in mission::XWA_MISSIONS {
            assert_eq!(
                guard
                    .action(Host, &Action::SetScenario { scenario })
                    .is_ok(),
                battle.is_none()
            );
        }
        for (spec, allowed) in [
            (RollSpec::Mission, battle.is_none()),
            (
                RollSpec::ProtonShot {
                    ship: 1,
                    focus: false,
                },
                battle == Some(Scenario::Yavin),
            ),
            (
                RollSpec::MissionStrike {
                    ship: 1,
                    focus: true,
                },
                matches!(battle, Some(Scenario::Coruscant | Scenario::Endor)),
            ),
        ] {
            assert_eq!(guard.action(Host, &roll(spec)).is_ok(), allowed);
        }
        assert_eq!(
            guard.action(Guest, &roll(RollSpec::FirstPlayer)).is_ok(),
            battle.is_none()
        );
        assert_eq!(
            guard
                .action(Host, &Action::SelectObstacles { xws: vec![] })
                .is_ok(),
            battle.is_none()
        );
    }
}

#[test]
fn campaign_pair_checks_fleets_reveals_and_resumes_setup() {
    use PlayerId::{Guest, Host};
    fn sync(host: &mut Session, guest: &mut Session) {
        let poll = |s: &mut Session| {
            for event in s.poll() {
                assert!(
                    !matches!(
                        event,
                        SessionEvent::Rejected { .. }
                            | SessionEvent::Desync { .. }
                            | SessionEvent::HistoryRejected(_)
                    ),
                    "{event:?}"
                );
            }
            assert!(s.is_live());
        };
        poll(guest);
        poll(host);
        poll(guest);
        assert_eq!(guest.pending_proposals(), 0);
        assert_eq!(host.confirmed_hash(), guest.confirmed_hash());
        assert_eq!(host.state(), guest.state());
    }

    for scenario in [Scenario::Yavin, Scenario::Coruscant, Scenario::Endor] {
        let mut cfg = SessionConfig::new(Role::Host, "host");
        cfg.campaign = Some(scenario);
        cfg.squad_verifier = Some(SquadVerifier::new(|_| true).with_campaign(
            move |battle, owner, squad| {
                battle == scenario && *squad == duelist(1 + owner.index(), 4, 2)
            },
        ));
        let (mut h, mut g) = Session::local_pair(cfg.clone(), "guest", None).unwrap();
        assert_eq!(h.campaign(), Some(scenario));
        assert_eq!(g.campaign(), Some(scenario));
        assert_eq!(g.hello().campaign, None);
        sync(&mut h, &mut g);
        let spawn = |player, initiative| Action::SpawnSquad {
            player,
            squad: duelist(initiative, 4, 2),
        };
        h.propose(spawn(Host, 1));
        g.propose(spawn(Guest, 2));
        assert!(h.state().ships.is_empty() && g.state().ships.is_empty());
        sync(&mut h, &mut g);
        assert!(h.state().squads_ready());
        let guard = CampaignGuard {
            battle: Some(scenario),
            verifier: cfg.squad_verifier.as_ref(),
        };
        assert!(guard.action(Guest, &spawn(Guest, 1)).is_err());
        let mut wrong = h.save_file();
        wrong.log_since_snapshot[0].action = spawn(Host, 2);
        assert!(guard.save(&wrong).is_err());
        let mut partial = h.save_file();
        partial.log_since_snapshot.pop();
        assert!(guard.save(&partial).is_err());
        guard.save(&h.save_file()).unwrap();
        h.propose(Action::SetScenario { scenario });
        sync(&mut h, &mut g);
        h.roll(RollSpec::FirstPlayer);
        sync(&mut h, &mut g);
        assert!(h.state().first_player.is_some());
        // Restart in the middle of deployment. A fresh guest gets a full snapshot.
        h.propose(Action::SetPose {
            object: 1,
            pose: Pose::new(0, -380_000, 0),
        });
        sync(&mut h, &mut g);
        cfg.load = Some(h.save_file());
        let (mut h, mut g) = Session::local_pair(cfg, "guest", None).unwrap();
        sync(&mut h, &mut g);
        g.propose(Action::SetPose {
            object: 2,
            pose: Pose::new(0, 380_000, 180_000),
        });
        assert_eq!(g.pending_proposals(), 1);
        sync(&mut h, &mut g);
        h.propose(Action::NextPhase);
        g.propose(Action::NextPhase);
        sync(&mut h, &mut g);
        assert_eq!(h.state().phase, Phase::Planning);
        assert_eq!(h.save_file().checked_live_restore().unwrap(), *g.state());
        campaign_guest_reconnect(&h);
    }
}

// Zachowaj prawdziwe ścieżki walidacji Online, dostarczając Hello i odpowiedzi
// bezpośrednio do sesji. Pod tym samym kodem może już czekać inna partia.
fn campaign_guest_reconnect(host: &Session) {
    let (cmd_tx, _) = tokio::sync::mpsc::unbounded_channel();
    let net = NetHandle {
        cmd_tx,
        ev_rx: std::sync::Mutex::new(std::sync::mpsc::channel().1),
        #[cfg(not(target_arch = "wasm32"))]
        thread: None,
    };
    let mut cfg = SessionConfig::new(Role::Host, "guest");
    cfg.load = Some(host.save_file());
    cfg.squad_verifier = host.squad_verifier.clone();
    cfg.auto_accept_snapshot = true;
    let mut guest =
        Session::open(cfg, PlayerId::Guest, Some(local::Transport::Online(net))).unwrap();
    let connect = |g: &mut Session, hello: Hello| {
        g.on_net(NetEvent::Connected {
            conn: 1,
            peer: PeerInfo {
                id: "host".into(),
                name: hello.name.clone(),
                app_version: hello.app_version.clone(),
                hello,
            },
        });
    };
    assert_eq!(guest.campaign(), None);
    connect(&mut guest, host.hello());
    guest.guest_tail(host.state().seq + 1, vec![], 0);
    assert!(guest.is_live());
    assert_eq!(guest.campaign(), host.campaign());
    assert_eq!(guest.hello().campaign, None);
    assert!(guest.hello().accept_host_campaign);
    let original = host.save_file();
    let other = SaveFile::new(GameState::new(GameId([42; 16])), vec![]);
    let mut ordinary = Hello::bare("host");
    ordinary.game_id = other.snapshot.game_id;
    for (hello, save) in [(ordinary, &other), (host.hello(), &original)] {
        guest.propose(Action::Chat { text: "a".into() });
        assert_eq!(guest.pending_proposals(), 1);
        let battle = hello.campaign;
        connect(&mut guest, hello);
        guest.guest_snapshot(&save.to_bytes(), 0);
        assert!(guest.is_live());
        assert_eq!(guest.pending_proposals(), 0);
        assert_eq!(guest.campaign(), battle);
        assert_eq!(guest.secrets().game_id, save.snapshot.game_id);
    }
    // Nawet zgodny hash nie przenosi historii z kampanii do zwykłej gry.
    let mut wrong = host.hello();
    wrong.campaign = None;
    connect(&mut guest, wrong.clone());
    guest.guest_tail(host.state().seq + 1, vec![], 0);
    assert_eq!(guest.link_state(), LinkState::Offline);
    connect(&mut guest, wrong);
    guest.guest_snapshot(&original.to_bytes(), 0);
    assert_eq!(guest.link_state(), LinkState::Offline);
    assert_eq!(guest.confirmed_hash(), host.confirmed_hash());
}

#[test]
fn support_negotiation_in_memory() {
    use PlayerId::{Guest, Host};
    use icewing_core::ability::{AbilitySpec, Mode, When};
    use icewing_core::signal::CardSlot;
    use icewing_core::squad::UpgradeCard;
    use tokio::sync::mpsc::UnboundedReceiver;

    // Testujemy pełną ścieżkę Online, z kontrolą kolejności dostarczania ramek.
    fn online(s: &mut Session) -> UnboundedReceiver<NetCommand> {
        let (cmd_tx, rx) = tokio::sync::mpsc::unbounded_channel();
        s.net = local::Transport::Online(NetHandle {
            cmd_tx,
            ev_rx: std::sync::Mutex::new(std::sync::mpsc::channel().1),
            #[cfg(not(target_arch = "wasm32"))]
            thread: None,
        });
        rx
    }
    fn one(rx: &mut UnboundedReceiver<NetCommand>) -> Frame {
        while let Ok(cmd) = rx.try_recv() {
            if let NetCommand::SendOn { frame, .. } = cmd {
                let bytes = crate::frame::encode(&frame).unwrap();
                if matches!(frame, Frame::Support(_)) {
                    assert_eq!(bytes[4], 21);
                }
                return postcard::from_bytes(&bytes[4..]).unwrap();
            }
        }
        panic!("missing frame");
    }
    fn relay(rx: &mut UnboundedReceiver<NetCommand>, to: &mut Session) {
        while let Ok(cmd) = rx.try_recv() {
            if let NetCommand::SendOn { frame, .. } = cmd {
                to.on_net(NetEvent::Frame(frame));
            }
        }
    }
    let ability = |name: &str, mode| AbilitySpec {
        label: name.into(),
        mode,
        when: When::Setup,
        limit: Default::default(),
        cond: Default::default(),
        targets: vec![],
        cost: vec![],
        steps: vec![icewing_core::ability::Step::Gain(
            icewing_core::ability::ShipRef::This,
            icewing_core::ability::TokenType::Stress,
            icewing_core::ability::Num::N(1),
        )],
    };
    let mut squad = duelist(2, 4, 2);
    squad.ships[0].program.abilities = vec![
        ability("First", Mode::May),
        ability("Mandatory", Mode::Must),
        ability("Third", Mode::May),
    ];
    let mut other = duelist(3, 4, 2);
    let program = |name| icewing_core::ability::CardProgram {
        abilities: vec![ability(name, Mode::May)],
        ..Default::default()
    };
    other.ships[0].upgrades.push(UpgradeCard {
        card: CardRef {
            xws: "dual".into(),
            name: "Dual".into(),
        },
        illicit_options: vec![],
        slot: "Configuration".into(),
        points: 0,
        charges: 0,
        dual: true,
        charge_recover: 0,
        charges_b: 0,
        charge_recover_b: 0,
        attack: None,
        program: program("A"),
        program_b: program("B"),
        bar: Default::default(),
    });
    let (mut h, mut g) =
        Session::local_pair(SessionConfig::new(Role::Host, "A"), "B", None).unwrap();
    h.poll();
    g.poll();
    assert!(!h.support_required() && !g.support_required());
    let mut from_h = online(&mut h);
    let mut from_g = online(&mut g);
    assert!(h.support_required() && g.support_required());
    g.set_scripted(true);
    assert!(!g.support_required());
    g.set_scripted(false);
    h.set_support(SupportPlan::from(SupportMode::Queue(3)), true);
    assert_eq!(h.support_plan(Host), None);
    h.propose(Action::SpawnSquad {
        player: Host,
        squad,
    });
    g.propose(Action::SpawnSquad {
        player: Guest,
        squad: other,
    });
    relay(&mut from_h, &mut g);
    relay(&mut from_g, &mut h);
    relay(&mut from_h, &mut g);
    assert!(h.state().squads_ready());
    assert_eq!(h.state(), g.state());
    let choices = support_choices(h.state());
    assert_eq!(choices, support_choices(g.state()));
    assert_eq!(choices.len(), 4);
    assert_eq!(choices[0].src.card, CardSlot::Pilot);
    assert_eq!(choices[1].src.ability, 2);
    assert_eq!(choices[2].src, choices[3].src);
    assert!(!choices[2].side_b && choices[3].side_b);
    assert_eq!(choices[3].spec(g.state()).unwrap().label, "B");
    let mut bad = choices[0];
    bad.src.ability = 1;
    let mut wrong_side = choices[0];
    wrong_side.side_b = true;
    for session in [&mut h, &mut g] {
        for invalid in [
            SupportPlan::from(SupportMode::Queue(0)),
            SupportPlan::from(SupportMode::Queue(100)),
            SupportPlan::from(SupportMode::May(vec![bad])),
            SupportPlan::from(SupportMode::May(vec![wrong_side])),
        ] {
            session.set_support(invalid, true);
            assert_eq!(session.support_plan(session.me()), None);
        }
        assert!(session.manual_command(ManualCommand::Start).is_err());
        assert_eq!(session.can_confirm_phase(), Err(RuleError::SupportRequired));
        session.propose(Action::NextPhase);
        session.on_frame(Frame::PhaseReady {
            seq: session.position_seq(),
            cycle: [0; 16],
        });
        assert_eq!(session.phase_ready, [false; 2]);
    }
    let select = Action::SelectObstacles {
        xws: ["coreasteroid5", "gascloud1", "yt2400debris2"]
            .map(String::from)
            .to_vec(),
    };
    let seq = h.state().seq;
    h.propose(select.clone());
    g.propose(select.clone());
    assert_eq!(g.pending_proposals(), 0);
    assert_eq!(h.state().seq, seq);
    assert_eq!(
        h.validate_intent(Guest, &select),
        Err(RuleError::SupportRequired.into())
    );
    g.propose(Action::Chat { text: "ok".into() });
    relay(&mut from_g, &mut h);
    relay(&mut from_h, &mut g);
    assert_eq!(h.state().seq, seq + 1);
    let before = h.save_file();
    h.set_support(SupportPlan::from(SupportMode::Queue(99)), true);
    g.on_frame(one(&mut from_h));
    assert!(g.support_accepted(Host));
    g.set_support(SupportPlan::from(SupportMode::Queue(1)), true);
    assert_eq!(
        g.support_plan(Guest),
        Some(&SupportPlan::from(SupportMode::Queue(1)))
    );
    h.on_frame(one(&mut from_g));
    assert!(!h.support_accepted(Guest) && !h.support_accepted(Host));
    assert_eq!(h.agreed_support(), None);
    g.set_support(SupportPlan::from(SupportMode::None), false);
    let plan = SupportPlan::from(SupportMode::May(choices.clone()));
    g.set_support(
        SupportPlan::from(SupportMode::May(choices.into_iter().rev().collect())),
        false,
    );
    g.on_frame(one(&mut from_h));
    assert_eq!(g.support_plan(Guest), Some(&plan));
    relay(&mut from_g, &mut h);
    relay(&mut from_h, &mut g);
    assert_eq!(h.support_plan(Guest), Some(&plan));
    h.set_support(plan.clone(), true);
    g.on_frame(one(&mut from_h));
    g.set_support(plan.clone(), true);
    // Głos gościa wysłany przed zmianą i powrotem do tego samego zestawu.
    let late = one(&mut from_g);
    h.set_support(SupportPlan::from(SupportMode::Queue(4)), false);
    h.set_support(plan.clone(), true);
    h.on_frame(late);
    relay(&mut from_h, &mut g);
    for session in [&h, &g] {
        assert!(session.support_accepted(Host));
        assert!(!session.support_accepted(Guest));
        assert_eq!(session.agreed_support(), None);
    }
    g.set_support(plan.clone(), true);
    h.on_frame(one(&mut from_g));
    g.on_frame(one(&mut from_h));
    let old = one(&mut from_g);
    h.set_support(plan.clone(), false);
    h.on_frame(old.clone());
    assert_eq!(h.agreed_support(), None);
    relay(&mut from_h, &mut g);
    h.set_support(plan.clone(), true);
    h.on_frame(old.clone());
    assert_eq!(h.agreed_support(), None);
    relay(&mut from_h, &mut g);
    relay(&mut from_g, &mut h);
    assert_eq!(h.agreed_support(), Some(&plan));
    assert_eq!(g.agreed_support(), None);
    // Ostatnia ramka zaginęła. Ten sam klient odzyskuje umowę po resync.
    assert!(matches!(one(&mut from_h), Frame::Support(_)));
    g.request_sync(1);
    relay(&mut from_g, &mut h);
    relay(&mut from_h, &mut g);
    assert_eq!(g.agreed_support(), Some(&plan));
    assert_eq!(before, h.save_file());
    assert_eq!(before, g.save_file());
    g.set_support(SupportPlan::from(SupportMode::None), true);
    assert_eq!(g.agreed_support(), Some(&plan));
    h.propose(select);
    relay(&mut from_h, &mut g);
    assert_eq!(h.state().seq, seq + 2);
    assert_eq!(h.state(), g.state());
    // Restart jednego klienta wymaga obu zgód mimo tego samego identyfikatora gry.
    for (conn, plan) in [
        (2, SupportPlan::from(SupportMode::Queue(99))),
        (3, SupportPlan::from(SupportMode::None)),
    ] {
        let (_, mut fresh) =
            Session::local_pair(SessionConfig::new(Role::Host, "A"), "B", None).unwrap();
        fresh.poll();
        let mut from_fresh = online(&mut fresh);
        let mut peer = h.peer().unwrap().clone();
        peer.hello = fresh.hello();
        h.on_net(NetEvent::Connected { conn, peer });
        h.on_frame(old.clone());
        assert_eq!(h.agreed_support(), None);
        assert!(h.awaiting_support());
        assert!(!h.support_accepted(Guest) && !h.support_accepted(Host));
        let mut peer = g.peer().unwrap().clone();
        peer.hello = h.hello();
        fresh.on_net(NetEvent::Connected { conn, peer });
        relay(&mut from_h, &mut fresh);
        assert_eq!(h.state(), fresh.state());
        // Równoczesne zgody, zanim którykolwiek klient otrzymał głos drugiego.
        h.set_support(plan.clone(), true);
        fresh.set_support(plan.clone(), true);
        relay(&mut from_fresh, &mut h);
        relay(&mut from_h, &mut fresh);
        relay(&mut from_fresh, &mut h);
        relay(&mut from_h, &mut fresh);
        assert_eq!(h.agreed_support(), Some(&plan));
        assert_eq!(fresh.agreed_support(), Some(&plan));
        assert_eq!(h.save_file(), fresh.save_file());
    }
}

/// Katalog tymczasowy na pliki zapisu jednego testu (usuwany na końcu).
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = std::env::temp_dir().join(format!("icewing-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn config(role: Role, name: &str, dir: &TempDir) -> SessionConfig {
    let mut c = SessionConfig::new(role, name);
    c.scripted = true;
    c.relay = RelayChoice::Disabled;
    c.bind = Some("127.0.0.1:0".parse().unwrap());
    c.auto_accept_snapshot = true;
    c.save_path = Some(dir.file(&format!("{name}.icesave")));
    c.secrets_path = Some(dir.file(&format!("{name}.icesecret")));
    c
}

/// Startuje hosta i czeka na ticket.
fn start_host(cfg: SessionConfig) -> (Session, Ticket) {
    let mut s = Session::start(cfg).expect("start hosta");
    let deadline = Instant::now() + STEP_TIMEOUT;
    while Instant::now() < deadline {
        for ev in s.poll_timeout(Duration::from_millis(50)) {
            if let SessionEvent::Listening { ticket } = ev {
                // Gość dostaje ticket tak jak użytkownik: jako tekst.
                return (s, ticket.to_string().parse().expect("ticket z tekstu"));
            }
        }
    }
    panic!("host bez ticketu");
}

fn settled(h: &Session, g: &Session) -> bool {
    h.is_live()
        && g.is_live()
        && g.pending_proposals() == 0
        && h.state().seq == g.state().seq
        && h.state().rolls.is_empty()
        && state_hash(h.state()) == state_hash(g.state())
}

struct Duo {
    host: Session,
    guest: Session,
    hev: Vec<SessionEvent>,
    gev: Vec<SessionEvent>,
}

impl Duo {
    fn new(host: Session, guest_cfg: SessionConfig) -> Self {
        let guest = Session::start(guest_cfg).expect("start gościa");
        let mut duo = Duo {
            host,
            guest,
            hev: Vec::new(),
            gev: Vec::new(),
        };
        duo.settle_empty("pierwsze połączenie");
        duo
    }

    /// Jak `settle`, ale bez wymagania pustych rzutów (stan wczytany może mieć rzut w toku).
    fn settle_empty(&mut self, what: &str) {
        self.pump_until(what, |h, g| {
            h.is_live() && g.is_live() && h.state().seq == g.state().seq
        });
    }

    fn pump_until(&mut self, what: &str, cond: impl Fn(&Session, &Session) -> bool) {
        let deadline = Instant::now() + STEP_TIMEOUT;
        loop {
            for ev in self.host.poll() {
                if let SessionEvent::Fatal(e) = &ev {
                    panic!("host: błąd krytyczny: {e}");
                }
                self.hev.push(ev);
            }
            for ev in self.guest.poll() {
                if let SessionEvent::Fatal(e) = &ev {
                    panic!("gość: błąd krytyczny: {e}");
                }
                self.gev.push(ev);
            }
            if cond(&self.host, &self.guest) {
                return;
            }
            if Instant::now() > deadline {
                let tail = |v: &[SessionEvent]| {
                    v.iter()
                        .rev()
                        .take(15)
                        .map(|e| format!("{e:?}"))
                        .collect::<Vec<_>>()
                };
                panic!(
                    "{what}: przekroczony czas; host {:?} seq {}, gość {:?} seq {} kolejka {}\n\
                     host: {:#?}\ngość: {:#?}",
                    self.host.link_state(),
                    self.host.state().seq,
                    self.guest.link_state(),
                    self.guest.state().seq,
                    self.guest.pending_proposals(),
                    tail(&self.hev),
                    tail(&self.gev),
                );
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn settle(&mut self, what: &str) {
        self.pump_until(what, settled);
    }

    fn session(&mut self, who: PlayerId) -> &mut Session {
        match who {
            PlayerId::Host => &mut self.host,
            PlayerId::Guest => &mut self.guest,
        }
    }

    fn run(&mut self, steps: &[Step]) {
        for (i, step) in steps.iter().enumerate() {
            let s = self.session(step.actor);
            match &step.act {
                Act::Plain(a) => s.propose(a.clone()),
                Act::Roll(spec) => s.roll(spec.clone()),
                Act::Dial(ship, m) => s.commit_dial(*ship, *m),
                Act::Reveal(ship) => {
                    assert!(s.reveal_dial(*ship), "krok {i}: brak tarczy do odsłonięcia")
                }
            }
            if step.settle {
                self.settle(&format!("krok {i} {step:?}"));
            }
        }
    }

    fn assert_same(&self) {
        let (h, g) = (&self.host, &self.guest);
        for s in [h, g] {
            assert_eq!(s.confirmed_hash(), state_hash(s.state()));
        }
        assert_eq!(state_hash(h.state()), state_hash(g.state()), "różne hashe");
        assert_eq!(h.state(), g.state());
        // Zegary mierzą lokalny czas pomiędzy synchronizacjami.
        let mut guest_save = g.save_file();
        let host_save = h.save_file();
        guest_save.elapsed_ms = host_save.elapsed_ms;
        assert_eq!(host_save, guest_save, "różne logi");
        for (ev, who) in [(&self.hev, "host"), (&self.gev, "gość")] {
            for e in ev {
                if let SessionEvent::Rejected { error, action } = e {
                    // Jedyny oczekiwany błąd w skrypcie: cofnięcie bez historii.
                    assert!(
                        matches!(error, ActionError::NothingToUndo(_)),
                        "{who}: odrzucone {action:?}: {error}"
                    );
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
enum Act {
    Plain(Action),
    Roll(RollSpec),
    Dial(ObjectId, Maneuver),
    Reveal(ObjectId),
}

#[derive(Debug, Clone)]
struct Step {
    actor: PlayerId,
    act: Act,
    /// Po kroku czekać na zgodne stany (inaczej kroki idą jeden za drugim bez czekania).
    settle: bool,
}

/// Statki skryptu: 1 i 3 hosta, 2 i 4 gościa (pierwsze 4 kroki).
const SPAWNS: usize = 4;

fn own_ships(p: PlayerId) -> [ObjectId; 2] {
    match p {
        PlayerId::Host => [1, 3],
        PlayerId::Guest => [2, 4],
    }
}

/// Splitmix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn mm(&mut self, lo: i32, hi: i32) -> i32 {
        (lo + self.below((hi - lo + 1) as u64) as i32) * 1000
    }
}

fn step(actor: PlayerId, act: Act, settle: bool) -> Step {
    Step { actor, act, settle }
}

/// Skrypt `n` kroków: rozstawienie, rzut i tarcza każdej strony, potem losowa mieszanka.
fn script(seed: u64, n: usize) -> Vec<Step> {
    use PlayerId::{Guest, Host};
    let spawn = |owner: PlayerId, y_mm: i32, heading: i32, name: &str| Action::SpawnTestShip {
        owner,
        size: BaseSize::Small,
        pose: Pose::new(
            if name.ends_with('b') {
                150_000
            } else {
                -150_000
            },
            y_mm * 1000,
            heading,
        ),
        name: name.into(),
    };
    let mut v = vec![
        step(Host, Act::Plain(spawn(Host, -300, 0, "h-a")), true),
        step(Guest, Act::Plain(spawn(Guest, 300, 180_000, "g-a")), true),
        step(Host, Act::Plain(spawn(Host, -300, 0, "h-b")), true),
        step(Guest, Act::Plain(spawn(Guest, 300, 180_000, "g-b")), true),
        step(
            Host,
            Act::Roll(RollSpec::Dice {
                color: DieColor::Red,
                count: 3,
            }),
            true,
        ),
        step(
            Guest,
            Act::Roll(RollSpec::Dice {
                color: DieColor::Green,
                count: 2,
            }),
            true,
        ),
        step(Host, Act::Dial(1, Maneuver::straight(2)), true),
        step(Host, Act::Reveal(1), true),
        step(Guest, Act::Dial(2, Maneuver::straight(3)), true),
        step(Guest, Act::Reveal(2), true),
    ];
    let mut rng = Rng(seed);
    while v.len() < n {
        let actor = if rng.below(2) == 0 { Host } else { Guest };
        let ship = own_ships(actor)[rng.below(2) as usize];
        let quiet = v.len() % 4 != 3;
        match rng.below(10) {
            0 | 1 => v.push(step(
                actor,
                Act::Plain(Action::ExecuteManeuver {
                    ship,
                    maneuver: Maneuver::straight(1 + rng.below(3) as u8),
                }),
                !quiet,
            )),
            2 => {
                let target = 1 + rng.below(4) as u32;
                let pose = Pose::new(rng.mm(-400, 400), rng.mm(-400, 400), rng.mm(0, 359));
                v.push(step(
                    actor,
                    Act::Plain(Action::SetPose {
                        object: target,
                        pose,
                    }),
                    !quiet,
                ));
            }
            3 => v.push(step(
                actor,
                Act::Plain(Action::AddToken {
                    ship,
                    token: Token::Focus,
                }),
                !quiet,
            )),
            4 => v.push(step(
                actor,
                Act::Plain(Action::Chat {
                    text: format!("wiadomość {}", v.len()),
                }),
                !quiet,
            )),
            5 => v.push(step(
                actor,
                Act::Plain(Action::SetCounter {
                    ship,
                    counter: Counter::Shields,
                    value: rng.below(4) as u16,
                }),
                !quiet,
            )),
            6 | 7 => {
                let color = if rng.below(2) == 0 {
                    DieColor::Red
                } else {
                    DieColor::Green
                };
                let count = 1 + rng.below(4) as u8;
                v.push(step(
                    actor,
                    Act::Roll(RollSpec::Dice { color, count }),
                    true,
                ));
            }
            8 => {
                let m = Maneuver::straight(1 + rng.below(4) as u8);
                v.push(step(actor, Act::Dial(ship, m), true));
                if v.len() < n {
                    v.push(step(actor, Act::Reveal(ship), true));
                }
            }
            _ => v.push(step(actor, Act::Plain(Action::Undo), !quiet)),
        }
    }
    v.truncate(n);
    v
}

fn count_events(ev: &[SessionEvent], pick: impl Fn(&Event) -> bool) -> usize {
    ev.iter()
        .map(|e| match e {
            SessionEvent::Applied { events, .. } => events.iter().filter(|x| pick(x)).count(),
            _ => 0,
        })
        .sum()
}

fn has_sync(ev: &[SessionEvent], want: SyncKind) -> bool {
    ev.iter()
        .any(|e| matches!(e, SessionEvent::Synced { how, .. } if *how == want))
}

/// Zapis z dysku odtwarza ten sam stan co sesja.
fn assert_disk_save(path: &std::path::Path, s: &Session) {
    let bytes = std::fs::read(path).expect("autozapis istnieje");
    let save = SaveFile::from_bytes(&bytes).expect("autozapis czytelny");
    let restored = save.checked_restore().expect("autozapis odtwarzalny");
    assert_eq!(state_hash(&restored), state_hash(s.state()));
}

#[test]
fn session_incremental_save_matches_postcard_through_long_history_and_replacement() {
    let dir = TempDir::new("save-bytes");
    let mut cfg = config(Role::Host, "host", &dir);
    cfg.save_path = None;
    let mut host = Session::start(cfg).unwrap();
    let check = |s: &mut Session| {
        assert_eq!(s.save_bytes(), s.save_file().to_bytes());
        assert_eq!(s.encoded_log.count, s.log().len());
        assert_eq!(s.hello().state_hash, state_hash(s.state()));
    };
    check(&mut host);
    let mut replacement = SaveFile::new(GameState::new(GameId([7; 16])), Vec::new());
    let mut state = replacement.snapshot.clone();
    let (entry, _) = execute(
        &mut state,
        PlayerId::Guest,
        Action::Chat {
            text: "inna historia".into(),
        },
    )
    .unwrap();
    replacement.log_since_snapshot.push(entry);
    host.propose(Action::Chat {
        text: "stara historia".into(),
    });
    check(&mut host);
    // Nawet przy tej samej długości logu nie wolno użyć poprzedniego prefiksu.
    host.adopt(replacement, state);
    check(&mut host);
    for i in 2..=980 {
        let action = Action::Chat {
            text: format!("{i} {}", "x".repeat(250)),
        };
        if i % 2 == 0 {
            host.propose(action);
        } else {
            host.host_propose(i, action);
        }
        // Granica zmiany długości varint oraz dopisanie całego ogona naraz.
        if matches!(i, 127..=129 | 979..=980) {
            check(&mut host);
        }
    }
    assert_eq!(host.log().len(), 980);
    let prefix = host.encoded_log.bytes.clone();
    host.clock.set(123456);
    host.clock.paused = true;
    host.legacy_setup_until = 128;
    host.squad_nonce = Some([42; 32]);
    host.data.data_hash = [5; 32];
    check(&mut host);
    assert_eq!(host.encoded_log.bytes, prefix);
    let save = SaveFile::from_bytes(&host.save_bytes()).unwrap();
    assert_eq!(&save.checked_restore().unwrap(), host.state());
}

#[test]
fn session_guest_restarts_after_host_undo_and_undoes_own_action() {
    use PlayerId::{Guest, Host};
    let dir = TempDir::new("undo-resume");
    let (host, ticket) = start_host(config(Role::Host, "host", &dir));
    let mut guest = config(Role::Join(ticket), "guest", &dir);
    guest.secret_key = Some(random_bytes());
    guest.auto_accept_snapshot = false;
    let mut duo = Duo::new(host, guest.clone());
    duo.run(&script(0, SPAWNS)[..SPAWNS]);
    let ships = duo.host.state().ships.clone();
    for (who, ship) in [(Host, 1), (Guest, 2)] {
        duo.act(
            who,
            Action::AddToken {
                ship,
                token: Token::Focus,
            },
        );
    }
    duo.guest.set_online(false);
    duo.pump_until("rozłączenie przed cofnięciem", |h, g| {
        h.link_state() == LinkState::Offline && g.link_state() == LinkState::Offline
    });
    drop(duo.guest);
    duo.host.propose(Action::Undo);
    assert_disk_save(&dir.file("host.icesave"), &duo.host);
    let bytes = std::fs::read(dir.file("guest.icesave")).unwrap();
    guest.load = Some(SaveFile::from_bytes(&bytes).unwrap());
    let mut duo = Duo::new(duo.host, guest);
    assert!(has_sync(&duo.gev, SyncKind::LogTail { entries: 1 }));
    duo.act(Guest, Action::Undo);
    duo.assert_same();
    let st = duo.host.state();
    st.validate().unwrap();
    assert_eq!(st.seq, SPAWNS as u64 + 4);
    assert_eq!(st.ships, ships);
    for (name, s) in [("host.icesave", &duo.host), ("guest.icesave", &duo.guest)] {
        assert_disk_save(&dir.file(name), s);
        assert_eq!(
            std::fs::read(dir.file(name)).unwrap(),
            s.save_file().to_bytes()
        );
    }
}

#[test]
fn session_50_actions_with_rolls_and_dials_over_iroh() {
    let dir = TempDir::new("s1");
    let (host, ticket) = start_host(config(Role::Host, "host", &dir));
    let mut duo = Duo::new(host, config(Role::Join(ticket), "guest", &dir));

    let steps = script(0x5E55_0001, 50);
    assert_eq!(steps.len(), 50);
    duo.run(&steps);
    duo.settle("koniec skryptu");
    duo.assert_same();

    let st = duo.host.state();
    let roll_steps = steps
        .iter()
        .filter(|s| matches!(s.act, Act::Roll(_)))
        .count();
    assert_eq!(st.roll_results.len(), roll_steps, "każdy rzut ujawniony");
    for p in PlayerId::ALL {
        assert!(
            st.roll_results.values().any(|r| r.owner == p),
            "{p:?} bez rzutu"
        );
    }
    let dial_steps = steps
        .iter()
        .filter(|s| matches!(s.act, Act::Reveal(_)))
        .count();
    let revealed = count_events(&duo.gev, |e| matches!(e, Event::DialRevealed { .. }));
    assert_eq!(revealed, dial_steps, "gość widzi każde odsłonięcie tarczy");
    // Gość wniósł ziarno do każdego rzutu hosta i odwrotnie: 3 wpisy na rzut.
    assert!(duo.host.log().len() >= SPAWNS + 3 * roll_steps);

    assert_disk_save(&dir.file("host.icesave"), &duo.host);
    assert_disk_save(&dir.file("guest.icesave"), &duo.guest);
    for name in ["host.icesecret", "guest.icesecret"] {
        let bytes = std::fs::read(dir.file(name)).expect("plik sekretów");
        let s = icewing_core::fair::Secrets::from_bytes(&bytes).unwrap();
        assert_eq!(s.game_id, st.game_id);
        // Po ujawnieniu wszystkiego `prune` czyści sekrety rzutów.
        assert!(
            s.rolls.is_empty(),
            "{name}: zostały ziarna {:?}",
            s.rolls.len()
        );
    }
}

#[test]
fn session_host_mat_follows_sync_changes_and_reconnect_outside_the_save() {
    let dir = TempDir::new("host-mat");
    let (mut host, ticket) = start_host(config(Role::Host, "host", &dir));
    host.set_host_mat("kamino");
    let save = host.save_file().to_bytes();
    let mut duo = Duo::new(host, config(Role::Join(ticket), "guest", &dir));
    duo.pump_until("mata po dołączeniu", |_, g| {
        g.remote_mat() == Some("kamino")
    });
    assert_eq!(duo.host.remote_mat(), None);
    duo.guest.set_host_mat("stars");
    assert_eq!(duo.guest.remote_mat(), Some("kamino"));
    // Nawet z pominięciem API gość nie steruje matą, nazwa nie może być ścieżką.
    duo.host
        .on_net(NetEvent::Frame(Frame::HostMat("stars".into())));
    assert_eq!(duo.host.host_mat(), Some("kamino"));
    for bad in ["", "../x", r"..\x", "https://x", "a.png", &"a".repeat(97)] {
        duo.guest
            .on_net(NetEvent::Frame(Frame::HostMat(bad.into())));
        assert_eq!(duo.guest.remote_mat(), Some("kamino"));
    }

    duo.host.set_host_mat("standard-07-hoth-limb");
    duo.pump_until("zmiana podczas gry", |_, g| {
        g.remote_mat() == Some("standard-07-hoth-limb")
    });
    duo.guest.set_online(false);
    duo.pump_until("rozłączenie", |h, g| {
        h.link_state() == LinkState::Offline && g.link_state() == LinkState::Offline
    });
    duo.host.set_host_mat("stars");
    assert_eq!(duo.guest.remote_mat(), Some("standard-07-hoth-limb"));
    duo.guest.set_online(true);
    duo.pump_until("zmiana podczas rozłączenia", |_, g| {
        g.remote_mat() == Some("stars")
    });
    duo.assert_same();
    assert_eq!(duo.host.save_file().to_bytes(), save);
}

#[test]
fn session_reconnect_catches_up_with_log_tail() {
    let dir = TempDir::new("s2");
    let (host, ticket) = start_host(config(Role::Host, "host", &dir));
    let mut duo = Duo::new(host, config(Role::Join(ticket), "guest", &dir));
    let steps = script(0x5E55_0002, 50);
    duo.run(&steps[..25]);
    duo.settle("przed zerwaniem");

    duo.guest.set_online(false);
    duo.pump_until("zerwanie", |h, g| {
        h.link_state() == LinkState::Offline && g.link_state() == LinkState::Offline
    });
    let guest_seq = duo.guest.state().seq;
    for i in 0..5 {
        let action = match i {
            1 => Action::AddToken {
                ship: 1,
                token: Token::Evade,
            },
            3 => Action::ExecuteManeuver {
                ship: 3,
                maneuver: Maneuver::straight(1),
            },
            _ => Action::Chat {
                text: format!("host bez gościa {i}"),
            },
        };
        duo.host.propose(action);
    }
    // Gość bez połączenia: propozycje czekają w kolejce, stan się nie zmienia.
    for i in 0..2 {
        duo.guest.propose(Action::Chat {
            text: format!("gość w kolejce {i}"),
        });
    }
    duo.pump_until("propozycje w kolejce", |_, g| g.pending_proposals() == 2);
    assert_eq!(
        duo.guest.state().seq,
        guest_seq,
        "gość zastosował akcję przed Commit"
    );
    assert_eq!(duo.host.state().seq, guest_seq + 5);

    let (hmark, gmark) = (duo.hev.len(), duo.gev.len());
    duo.guest.set_online(true);
    duo.settle("po powrocie");
    let want = SyncKind::LogTail { entries: 5 };
    assert!(
        has_sync(&duo.gev[gmark..], want),
        "gość: {:#?}",
        &duo.gev[gmark..]
    );
    assert!(
        has_sync(&duo.hev[hmark..], want),
        "host: {:#?}",
        &duo.hev[hmark..]
    );
    assert!(!has_sync(&duo.gev[gmark..], SyncKind::Snapshot));
    for i in 0..2 {
        let text = format!("gość w kolejce {i}");
        let n = duo
            .host
            .state()
            .chat
            .iter()
            .filter(|c| c.text == text && c.from == PlayerId::Guest)
            .count();
        assert_eq!(n, 1, "propozycja z kolejki {i} w logu {n} razy");
    }
    assert_eq!(duo.host.state().seq, guest_seq + 7);

    duo.run(&steps[25..]);
    duo.settle("koniec skryptu");
    duo.assert_same();
}

#[test]
fn session_corrupt_guest_state_ends_with_snapshot() {
    let dir = TempDir::new("s3");
    let (host, ticket) = start_host(config(Role::Host, "host", &dir));
    let mut duo = Duo::new(host, config(Role::Join(ticket), "guest", &dir));
    let steps = script(0x5E55_0003, 40);
    duo.run(&steps[..15]);
    duo.settle("przed zepsuciem");

    // Celowo zepsuty stan gościa: inna poza statku przy tym samym `seq`.
    duo.guest.state.ships.get_mut(&1).unwrap().pose.x += 1000;
    let gmark = duo.gev.len();
    duo.host.propose(Action::Chat {
        text: "po zepsuciu".into(),
    });
    duo.settle("migawka po rozjeździe");
    let tail = &duo.gev[gmark..];
    assert!(
        tail.iter()
            .any(|e| matches!(e, SessionEvent::Desync { .. })),
        "{tail:#?}"
    );
    assert!(has_sync(tail, SyncKind::Snapshot), "{tail:#?}");
    duo.assert_same();

    // To samo z decyzją użytkownika: migawka czeka, host w tym czasie idzie dalej.
    duo.guest.auto_accept_snapshot = false;
    duo.guest.state.ships.get_mut(&2).unwrap().pose.y -= 1000;
    let gmark = duo.gev.len();
    duo.host.propose(Action::Chat {
        text: "drugie zepsucie".into(),
    });
    duo.pump_until("propozycja migawki", |_, g| {
        g.link_state() == LinkState::AwaitingDecision
    });
    assert!(
        duo.gev[gmark..]
            .iter()
            .any(|e| matches!(e, SessionEvent::SnapshotOffered { .. }))
    );
    duo.host.propose(Action::Chat {
        text: "w czasie decyzji".into(),
    });
    duo.guest.propose(Action::Chat {
        text: "gość w czasie decyzji".into(),
    });
    duo.pump_until("host po decyzji", |h, _| h.state().chat.len() >= 3);
    duo.guest.accept_snapshot();
    assert_disk_save(&dir.file("guest.icesave"), &duo.guest);
    duo.settle("po przyjęciu migawki");
    assert!(
        duo.host
            .state()
            .chat
            .iter()
            .any(|c| c.text == "gość w czasie decyzji")
    );
    duo.assert_same();

    duo.run(&steps[15..]);
    duo.settle("koniec skryptu");
    duo.assert_same();
}

#[test]
fn session_guest_autosaves_incoming_snapshot_once() {
    let dir = TempDir::new("one-save");
    let (mut host, ticket) = start_host(config(Role::Host, "host", &dir));
    host.propose(Action::Chat {
        text: "przed dołączeniem".into(),
    });
    let mut guest = config(Role::Join(ticket), "guest", &dir);
    // Brak katalogu daje jedno zdarzenie błędu na każdą próbę zapisu.
    guest.save_path = Some(dir.file("missing/guest.icesave"));
    let duo = Duo::new(host, guest);
    assert!(has_sync(&duo.gev, SyncKind::Snapshot));
    let writes = duo
        .gev
        .iter()
        .filter(|ev| matches!(ev, SessionEvent::Error(msg) if msg.contains("guest.icesave")))
        .count();
    assert_eq!(writes, 1);
    duo.assert_same();
}

#[test]
fn session_host_loads_save_and_fresh_guest_joins() {
    let dir = TempDir::new("s4");
    let host_cfg = config(Role::Host, "host", &dir);
    let steps = script(0x5E55_0004, 30);

    // Host gra sam: rozstawia statki obu stron, rusza się i zaczyna rzut (bez gościa rzut
    // czeka na wkład przeciwnika).
    let mut host = Session::start(host_cfg.clone()).expect("start hosta");
    for s in &steps[..SPAWNS] {
        let Act::Plain(a) = &s.act else {
            unreachable!()
        };
        host.propose(a.clone());
    }
    host.propose(Action::ExecuteManeuver {
        ship: 1,
        maneuver: Maneuver::straight(2),
    });
    host.propose(Action::Chat {
        text: "przed zapisem".into(),
    });
    host.roll(RollSpec::Dice {
        color: DieColor::Red,
        count: 4,
    });
    let _ = host.poll();
    assert_eq!(host.state().rolls.len(), 1, "rzut czeka na gościa");
    let saved_hash = state_hash(host.state());
    let saved_seq = host.state().seq;
    drop(host);

    // Nowy proces hosta: wczytuje autozapis i własne sekrety.
    let bytes = std::fs::read(dir.file("host.icesave")).unwrap();
    let mut cfg = host_cfg;
    cfg.load = Some(SaveFile::from_bytes(&bytes).expect("autozapis"));
    let (host, ticket) = start_host(cfg);
    assert_eq!(state_hash(host.state()), saved_hash);
    assert_eq!(host.state().seq, saved_seq);

    // Gość od zera: dostaje migawkę bez pytania, dokłada ziarno, host ujawnia rzut.
    let mut guest_cfg = config(Role::Join(ticket), "guest", &dir);
    guest_cfg.auto_accept_snapshot = false;
    let mut duo = Duo::new(host, guest_cfg);
    duo.settle("rzut z zapisu dokończony");
    assert!(has_sync(&duo.gev, SyncKind::Snapshot), "{:#?}", duo.gev);
    let results: Vec<_> = duo.host.state().roll_results.values().collect();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].owner, PlayerId::Host);
    duo.assert_same();

    duo.run(&steps[SPAWNS..]);
    duo.settle("koniec skryptu");
    duo.assert_same();
    assert_disk_save(&dir.file("guest.icesave"), &duo.guest);
}

#[test]
fn session_second_guest_is_rejected() {
    let dir = TempDir::new("s5");
    let (host, ticket) = start_host(config(Role::Host, "host", &dir));
    let mut duo = Duo::new(host, config(Role::Join(ticket.clone()), "guest", &dir));

    let mut intruder = Session::start(config(Role::Join(ticket), "intruder", &dir)).expect("start");
    let deadline = Instant::now() + STEP_TIMEOUT;
    let fatal = 'outer: loop {
        assert!(Instant::now() < deadline, "drugi gość nie dostał odmowy");
        duo.pump_until("tło", |_, _| true);
        for ev in intruder.poll_timeout(Duration::from_millis(20)) {
            match ev {
                SessionEvent::Fatal(e) => break 'outer e,
                SessionEvent::Synced { .. } => panic!("drugi gość zsynchronizowany"),
                _ => {}
            }
        }
    };
    assert!(fatal.contains("innego gościa"), "{fatal}");
    assert_eq!(intruder.link_state(), LinkState::Stopped);
    // Pierwszy gość dalej gra.
    duo.guest.propose(Action::Chat {
        text: "nadal tu jestem".into(),
    });
    duo.settle("po odmowie");
    duo.assert_same();
}

/// Wersja danych hosta w testach (atrapa: skróty z bajtów stałych).
const HOST_DATA: DataVersion = DataVersion {
    data_hash: [1; 32],
    base_hash: [7; 32],
    yasb_sha: [9; 20],
};

/// Host z `HOST_DATA` i gość z inną wersją; para jeszcze przed połączeniem.
fn data_mismatch_duo(dir: &TempDir) -> Duo {
    let mut hc = config(Role::Host, "host", dir);
    hc.data_hash = HOST_DATA.data_hash;
    hc.base_hash = HOST_DATA.base_hash;
    hc.yasb_sha = HOST_DATA.yasb_sha;
    let (host, ticket) = start_host(hc);
    let mut gc = config(Role::Join(ticket), "guest", dir);
    gc.data_hash = [2; 32];
    gc.base_hash = HOST_DATA.base_hash;
    Duo {
        host,
        guest: Session::start(gc).expect("start gościa"),
        hev: Vec::new(),
        gev: Vec::new(),
    }
}

fn data_needed(ev: &[SessionEvent]) -> Vec<DataVersion> {
    ev.iter()
        .filter_map(|e| match e {
            SessionEvent::DataNeeded {
                data_hash,
                base_hash,
                yasb_sha,
            } => Some(DataVersion {
                data_hash: *data_hash,
                base_hash: *base_hash,
                yasb_sha: *yasb_sha,
            }),
            _ => None,
        })
        .collect()
}

/// (5') Gość z innym `data_hash` dostaje `DataNeeded` z wersją hosta, "pobiera" ją (atrapa),
/// woła `set_data`, łączy się ponownie i obie strony kończą skrypt z równym stanem.
#[test]
fn session_guest_with_other_data_switches_to_host_version() {
    let dir = TempDir::new("s6");
    let mut duo = data_mismatch_duo(&dir);
    duo.pump_until("AwaitingData po obu stronach", |h, g| {
        g.link_state() == LinkState::AwaitingData && h.link_state() == LinkState::AwaitingData
    });
    assert_eq!(data_needed(&duo.gev), vec![HOST_DATA], "{:#?}", duo.gev);
    assert_eq!(duo.guest.needed_data(), Some(HOST_DATA));
    assert!(!duo.host.is_live() && !duo.guest.is_live());

    // Host w tym czasie gra dalej sam.
    duo.host.propose(Action::Chat {
        text: "host czeka na dane gościa".into(),
    });
    // Atrapa pobrania: gość "ma" teraz wersję hosta.
    let gmark = duo.gev.len();
    duo.guest
        .set_data(HOST_DATA.data_hash, HOST_DATA.base_hash, HOST_DATA.yasb_sha);
    assert_eq!(duo.guest.data_version(), HOST_DATA);
    duo.settle_empty("po set_data");
    assert!(has_sync(&duo.gev[gmark..], SyncKind::Snapshot));
    assert_eq!(duo.guest.needed_data(), None);
    assert!(data_needed(&duo.gev[gmark..]).is_empty());

    let steps = script(0x5E55_0006, 30);
    duo.run(&steps);
    duo.settle("koniec skryptu");
    duo.assert_same();
    assert!(
        duo.guest
            .state()
            .chat
            .iter()
            .any(|c| c.text == "host czeka na dane gościa")
    );
    // Zapis obu stron pamięta wersję danych hosta.
    for name in ["host.icesave", "guest.icesave"] {
        let bytes = std::fs::read(dir.file(name)).unwrap();
        assert_eq!(
            SaveFile::peek_data_hash(&bytes),
            Ok(HOST_DATA.data_hash),
            "{name}"
        );
        let save = SaveFile::from_bytes(&bytes).unwrap();
        assert_eq!(save.data_hash, HOST_DATA.data_hash, "{name}");
    }
}

/// `set_data` zaraz po starcie gościa, zwykle w trakcie pierwszego łączenia ze starym `Hello`:
/// transport łączy się od nowa z nowym (inaczej host czekałby na dane, a gość na resync).
#[test]
fn session_set_data_during_dial_still_syncs() {
    let dir = TempDir::new("s8");
    let mut duo = data_mismatch_duo(&dir);
    // Pierwsza próba łączenia już ruszyła (ze starym `Hello`).
    let deadline = Instant::now() + STEP_TIMEOUT;
    'dial: loop {
        assert!(Instant::now() < deadline, "gość się nie łączy");
        for ev in duo.guest.poll_timeout(Duration::from_millis(5)) {
            let connecting = matches!(ev, SessionEvent::Connecting { .. });
            duo.gev.push(ev);
            if connecting {
                break 'dial;
            }
        }
    }
    duo.guest
        .set_data(HOST_DATA.data_hash, HOST_DATA.base_hash, HOST_DATA.yasb_sha);
    duo.settle_empty("po wczesnym set_data");
    duo.guest.propose(Action::Chat {
        text: "gość po zmianie danych".into(),
    });
    duo.settle("czat gościa");
    duo.assert_same();
}

/// (6') Gość nie ma wersji hosta: `data_unavailable` zostawia go w `AwaitingData` bez
/// połączenia, a host w tym czasie wykonuje własne akcje bez błędu i bez `Fatal`. Gdy gość
/// później zdobędzie dane, dogania hosta.
#[test]
fn session_guest_without_host_data_waits_and_host_plays_on() {
    let dir = TempDir::new("s7");
    let mut duo = data_mismatch_duo(&dir);
    duo.pump_until("AwaitingData u gościa", |_, g| {
        g.link_state() == LinkState::AwaitingData
    });
    assert_eq!(data_needed(&duo.gev), vec![HOST_DATA]);

    // Atrapa: brak sieci i brak tej wersji w magazynie.
    duo.guest.data_unavailable("brak wersji danych hosta");
    let unavailable = duo.guest.poll();
    assert!(
        unavailable.iter().any(|e| matches!(
            e,
            SessionEvent::DataUnavailable { data_hash, reason }
                if *data_hash == HOST_DATA.data_hash && reason.contains("brak wersji")
        )),
        "{unavailable:#?}"
    );
    duo.gev.extend(unavailable);

    let hmark = duo.hev.len();
    let start_seq = duo.host.state().seq;
    for s in &script(0x5E55_0007, SPAWNS) {
        let Act::Plain(a) = &s.act else {
            unreachable!()
        };
        duo.host.propose(a.clone());
    }
    for i in 0..5u8 {
        duo.host.propose(Action::ExecuteManeuver {
            ship: 1,
            maneuver: Maneuver::straight(1 + i % 3),
        });
        duo.host.propose(Action::Chat {
            text: format!("host sam {i}"),
        });
    }
    // Chwila pracy sieci: gość ani się nie łączy, ani niczego nie dostaje.
    let until = Instant::now() + Duration::from_millis(1500);
    duo.pump_until("host gra sam", move |_, _| Instant::now() > until);
    assert_eq!(duo.host.state().seq, start_seq + SPAWNS as u64 + 10);
    assert_eq!(duo.guest.state().seq, 0);
    assert_eq!(duo.guest.link_state(), LinkState::AwaitingData);
    for e in &duo.hev[hmark..] {
        assert!(
            !matches!(
                e,
                SessionEvent::Rejected { .. } | SessionEvent::Error(_) | SessionEvent::Fatal(_)
            ),
            "host: {e:?}"
        );
    }
    assert!(
        !duo.gev.iter().any(|e| matches!(
            e,
            SessionEvent::Synced { .. } | SessionEvent::Applied { .. }
        )),
        "{:#?}",
        duo.gev
    );

    // Później gość jednak ma dane (np. pobrał po powrocie sieci): dogania hosta.
    duo.guest
        .set_data(HOST_DATA.data_hash, HOST_DATA.base_hash, HOST_DATA.yasb_sha);
    duo.settle_empty("gość po zdobyciu danych");
    duo.assert_same();
}

// --- Wskazania (krok 10b.2) ----------------------------------------------------------------

use icewing_core::signal::{CardSlot, Signal};

/// Wskazania odebrane w zdarzeniach (nadawca według sesji, sygnał po przycięciu).
fn signals(ev: &[SessionEvent]) -> Vec<(PlayerId, Signal)> {
    ev.iter()
        .filter_map(|e| match e {
            SessionEvent::Signal { from, signal } => Some((*from, *signal)),
            _ => None,
        })
        .collect()
}

fn signal_kind(s: &Signal) -> u8 {
    match s {
        Signal::Spot { .. } => 0,
        Signal::Ship { .. } => 1,
        Signal::Arrow { .. } => 2,
        Signal::Card { .. } => 3,
        Signal::Segment { .. } => 4,
        Signal::AttackArc { .. } => 5,
    }
}

/// Sygnał numer `i`: po kolei wszystkie rodzaje, z różnymi wartościami (także spoza
/// `POSE_LIMIT`, żeby sprawdzić przycinanie u odbiorcy).
fn sample_signal(i: usize, salt: i32) -> Signal {
    let n = i32::try_from(i).unwrap() + salt;
    let id = u32::try_from(i % 4).unwrap() + 1;
    let alternate = (i / 6).is_multiple_of(2);
    match i % 6 {
        0 => Signal::Spot {
            x: n * 1000,
            y: if alternate { i32::MAX } else { -n * 1000 },
        },
        1 => Signal::Ship { ship: id },
        2 => Signal::Arrow {
            from: id,
            to: 1 + id % 4,
        },
        3 => Signal::Card {
            ship: id,
            card: if alternate {
                CardSlot::Pilot
            } else {
                CardSlot::Upgrade(u8::try_from(i % 200).unwrap())
            },
        },
        4 => Signal::Segment {
            ax: i32::MIN,
            ay: n,
            bx: -n,
            by: 400_000,
        },
        _ => Signal::AttackArc {
            seq: i as u64,
            preview: alternate.then_some(icewing_core::signal::ArcPreview::Attack {
                ship: id,
                weapon: Some(icewing_core::rules::Weapon::Card { card: 2 }),
            }),
        },
    }
}

/// Pompuje obie sesje przez `d` (sieć pracuje, zdarzenia trafiają do `hev`/`gev`).
fn pump_for(duo: &mut Duo, what: &str, d: Duration) {
    let until = Instant::now() + d;
    duo.pump_until(what, move |_, _| Instant::now() >= until);
}

/// Pompuje, aż host i gość odbiorą co najmniej po tyle wskazań od `hmark`/`gmark`.
fn wait_signals(duo: &mut Duo, hmark: usize, gmark: usize, at_host: usize, at_guest: usize) {
    let deadline = Instant::now() + STEP_TIMEOUT;
    while signals(&duo.hev[hmark..]).len() < at_host || signals(&duo.gev[gmark..]).len() < at_guest
    {
        assert!(
            Instant::now() < deadline,
            "wskazania: host {} z {at_host}, gość {} z {at_guest}",
            signals(&duo.hev[hmark..]).len(),
            signals(&duo.gev[gmark..]).len()
        );
        pump_for(duo, "wskazania", Duration::from_millis(5));
    }
}

/// Odstęp między wskazaniami jednej strony tak, żeby nadawca nie porzucał nadmiaru.
const SIGNAL_PACE: Duration = Duration::from_millis(1000 / SIGNAL_SEND_PER_SEC as u64 + 15);

#[test]
fn signal_rate_limit_is_a_sliding_window() {
    let t0 = Instant::now();
    let ms = |n: u64| t0 + Duration::from_millis(n);
    let mut rl = RateLimit::new(3);
    assert!(rl.allow(ms(0)));
    assert!(rl.allow(ms(100)));
    assert!(rl.allow(ms(200)));
    assert!(!rl.allow(ms(300)), "czwarty w oknie");
    assert!(!rl.allow(ms(999)));
    // Sekundę po pierwszym zwalnia się jedno miejsce.
    assert!(rl.allow(ms(1000)));
    assert!(!rl.allow(ms(1050)));
    assert!(rl.allow(ms(1100)));
    // Odrzucone się nie liczą: po przerwie pełny limit.
    for i in 0..3 {
        assert!(rl.allow(ms(5000 + i)));
    }
    assert!(!rl.allow(ms(5003)));
}

/// Przebieg skryptu samych akcji jawnych (bez losowości: stały `game_id`, bez rzutów i tarcz)
/// ze wskazaniami albo bez. Wynik: (`seq`, skrót, autozapis hosta, autozapis gościa).
fn signal_run(tag: &str, with_signals: bool) -> (u64, Digest, Vec<u8>, Vec<u8>) {
    let dir = TempDir::new(tag);
    let mut hc = config(Role::Host, "host", &dir);
    hc.load = Some(SaveFile::new(
        GameState::new(GameId([0x5A; 16])),
        Vec::new(),
    ));
    let (host, ticket) = start_host(hc);
    let mut duo = Duo::new(host, config(Role::Join(ticket), "guest", &dir));

    let steps: Vec<(PlayerId, Action)> = script(0x5E55_0010, 80)
        .into_iter()
        .filter_map(|s| match s.act {
            Act::Plain(a) => Some((s.actor, a)),
            _ => None,
        })
        .take(30)
        .collect();
    assert!(steps.len() >= 20, "za krótki skrypt: {}", steps.len());

    let (hmark, gmark) = (duo.hev.len(), duo.gev.len());
    let mut sent_host = Vec::new();
    let mut sent_guest = Vec::new();
    let mut last_signal: Option<Instant> = None;
    for (i, (actor, action)) in steps.iter().enumerate() {
        duo.session(*actor).propose(action.clone());
        if with_signals && i < 20 {
            if let Some(t) = last_signal {
                let wait = (t + SIGNAL_PACE).saturating_duration_since(Instant::now());
                pump_for(&mut duo, "odstęp wskazań", wait);
            }
            let (h, g) = (sample_signal(i, 0), sample_signal(i + 2, 7));
            duo.host.signal(h);
            duo.guest.signal(g);
            last_signal = Some(Instant::now());
            sent_host.push(h);
            sent_guest.push(g);
        }
        duo.settle(&format!("krok {i} {action:?}"));
    }
    duo.settle("koniec skryptu");
    if with_signals {
        wait_signals(&mut duo, hmark, gmark, 20, 20);
        // Chwila na ewentualne nadmiarowe (nie powinno ich być).
        pump_for(&mut duo, "po wskazaniach", Duration::from_millis(200));
        let at_guest = signals(&duo.gev[gmark..]);
        let at_host = signals(&duo.hev[hmark..]);
        let want_guest: Vec<_> = sent_host
            .iter()
            .map(|s| (PlayerId::Host, s.clamped()))
            .collect();
        let want_host: Vec<_> = sent_guest
            .iter()
            .map(|s| (PlayerId::Guest, s.clamped()))
            .collect();
        assert_eq!(at_guest, want_guest, "gość: treść, kolejność albo nadawca");
        assert_eq!(at_host, want_host, "host: treść, kolejność albo nadawca");
        for got in [&at_guest, &at_host] {
            let kinds: BTreeSet<u8> = got.iter().map(|(_, s)| signal_kind(s)).collect();
            assert_eq!(kinds.len(), 6, "nie wszystkie rodzaje: {got:?}");
        }
        assert!(
            at_guest.iter().any(|(_, s)| matches!(
                s,
                Signal::Spot { y, .. } if *y == icewing_core::action::POSE_LIMIT
            )),
            "brak przycięcia: {at_guest:?}"
        );
    } else {
        assert!(signals(&duo.hev).is_empty() && signals(&duo.gev).is_empty());
    }
    duo.assert_same();
    let st = duo.host.state();
    let out = (
        st.seq,
        state_hash(st),
        std::fs::read(dir.file("host.icesave")).unwrap(),
        std::fs::read(dir.file("guest.icesave")).unwrap(),
    );
    assert_eq!(SaveFile::from_bytes(&out.2).unwrap(), duo.host.save_file());
    out
}

/// (1) 20 wskazań w obie strony w trakcie skryptu akcji: dochodzą wszystkie rodzaje, a `seq`,
/// skrót i pliki zapisu są bajt w bajt takie same jak w tym samym skrypcie bez wskazań.
#[test]
fn session_signals_leave_state_log_and_save_untouched() {
    let plain = signal_run("sig1a", false);
    let signalled = signal_run("sig1b", true);
    assert_eq!(signalled.0, plain.0, "seq");
    assert_eq!(signalled.1, plain.1, "state_hash");
    assert!(signalled.2 == plain.2, "zapis hosta różni się bajtami");
    assert!(signalled.3 == plain.3, "zapis gościa różni się bajtami");
}

/// (2) 1000 wskazań naraz: nadawca przepuszcza `SIGNAL_SEND_PER_SEC`, odbiorca najwyżej
/// `SIGNAL_RECV_PER_SEC` na sekundę (zalew z pominięciem limitu nadawcy); połączenie żyje.
#[test]
fn session_signal_flood_is_limited_and_link_survives() {
    let dir = TempDir::new("sig2");
    let (host, ticket) = start_host(config(Role::Host, "host", &dir));
    let mut duo = Duo::new(host, config(Role::Join(ticket), "guest", &dir));

    // Przez `Session::signal`: limit nadawcy.
    let (hmark, gmark) = (duo.hev.len(), duo.gev.len());
    for i in 0..1000 {
        duo.host.signal(sample_signal(i, 0));
    }
    wait_signals(&mut duo, hmark, gmark, 0, SIGNAL_SEND_PER_SEC);
    pump_for(&mut duo, "po zalewie hosta", Duration::from_millis(300));
    assert_eq!(signals(&duo.gev[gmark..]).len(), SIGNAL_SEND_PER_SEC);

    // Ramki wprost (jak peer z innym programem): limit odbiorcy.
    let (hmark, gmark) = (duo.hev.len(), duo.gev.len());
    let t0 = Instant::now();
    for i in 0..1000 {
        duo.guest.net.send_frame(Frame::Signal(sample_signal(i, 3)));
    }
    wait_signals(&mut duo, hmark, gmark, SIGNAL_RECV_PER_SEC, 0);
    pump_for(&mut duo, "po zalewie gościa", Duration::from_millis(300));
    let windows = usize::try_from(t0.elapsed().as_secs()).unwrap() + 1;
    let n = signals(&duo.hev[hmark..]).len();
    assert!(
        (SIGNAL_RECV_PER_SEC..=SIGNAL_RECV_PER_SEC * windows).contains(&n),
        "host przyjął {n} wskazań w {windows} oknach"
    );

    // Połączenie żyje: akcje w obie strony przechodzą, stany zgodne.
    assert!(duo.host.is_live() && duo.guest.is_live());
    duo.guest.propose(Action::Chat {
        text: "po zalewie".into(),
    });
    duo.settle("czat gościa po zalewie");
    duo.host.propose(Action::Chat {
        text: "host po zalewie".into(),
    });
    duo.settle("czat hosta po zalewie");
    duo.assert_same();
    assert_eq!(duo.host.state().chat.len(), 2);

    // Po upływie okna limit nadawcy znów przepuszcza.
    pump_for(&mut duo, "okno limitu", Duration::from_millis(1100));
    let (hmark, gmark) = (duo.hev.len(), duo.gev.len());
    let s = Signal::Ship { ship: 9 };
    duo.host.signal(s);
    wait_signals(&mut duo, hmark, gmark, 0, 1);
    assert_eq!(signals(&duo.gev[gmark..]), vec![(PlayerId::Host, s)]);
}

/// (3) Wskazanie wysłane bez połączenia (albo w resync) przepada: nie dochodzi po ponownym
/// połączeniu. Gość w `Syncing` pomija wskazania od hosta.
#[test]
fn session_signal_without_link_is_dropped_not_queued() {
    let dir = TempDir::new("sig3");
    let (host, ticket) = start_host(config(Role::Host, "host", &dir));
    let mut duo = Duo::new(host, config(Role::Join(ticket), "guest", &dir));

    duo.guest.set_online(false);
    duo.pump_until("zerwanie", |h, g| {
        h.link_state() == LinkState::Offline && g.link_state() == LinkState::Offline
    });
    let (hmark, gmark) = (duo.hev.len(), duo.gev.len());
    duo.host.signal(Signal::Spot { x: 1, y: 2 });
    duo.guest.signal(Signal::Ship { ship: 1 });
    assert_eq!(
        duo.guest.pending_proposals(),
        0,
        "wskazanie w kolejce propozycji"
    );
    duo.guest.set_online(true);
    duo.settle_empty("po powrocie");
    pump_for(&mut duo, "po powrocie", Duration::from_millis(500));
    assert!(
        signals(&duo.hev[hmark..]).is_empty(),
        "{:#?}",
        &duo.hev[hmark..]
    );
    assert!(
        signals(&duo.gev[gmark..]).is_empty(),
        "{:#?}",
        &duo.gev[gmark..]
    );

    // Gość w trakcie resync: nie wysyła i pomija przychodzące.
    let Link::Live { conn } = duo.guest.link else {
        panic!("gość nie jest Live")
    };
    duo.guest.link = Link::Syncing { conn };
    duo.guest.signal(Signal::Ship { ship: 2 });
    duo.guest.on_signal(Signal::Ship { ship: 3 });
    assert!(signals(&duo.guest.poll()).is_empty());
    duo.guest.link = Link::Live { conn };
    pump_for(&mut duo, "po resync", Duration::from_millis(300));
    assert!(
        signals(&duo.hev[hmark..]).is_empty(),
        "{:#?}",
        &duo.hev[hmark..]
    );

    // Świeże wskazania po połączeniu dochodzą (i tylko one).
    let (hmark, gmark) = (duo.hev.len(), duo.gev.len());
    let (h, g) = (
        Signal::Arrow { from: 1, to: 2 },
        Signal::Card {
            ship: 2,
            card: CardSlot::Pilot,
        },
    );
    duo.host.signal(h);
    duo.guest.signal(g);
    wait_signals(&mut duo, hmark, gmark, 1, 1);
    pump_for(&mut duo, "po świeżych", Duration::from_millis(200));
    assert_eq!(signals(&duo.hev[hmark..]), vec![(PlayerId::Guest, g)]);
    assert_eq!(signals(&duo.gev[gmark..]), vec![(PlayerId::Host, h)]);
    duo.settle("koniec");
    duo.assert_same();
}

// Krok 12b.6: pełny atak (rzut, przerzut z namierzenia, skupienie, obrona, obrażenia) i
// zniszczenie przez prawdziwe iroh; wznowienie z zapisu w połowie ataku.

fn duelist(initiative: u8, hull: u16, shields: u16) -> Squad {
    let r = |xws: &str| CardRef {
        xws: xws.into(),
        name: xws.into(),
    };
    Squad {
        extras: Vec::new(),
        name: String::new(),
        faction: "rebelalliance".into(),
        points_set: "XWA".into(),
        points: 4,
        ships: vec![ShipCard {
            pilot: r("pilot"),
            ship: r("t65xwing"),
            faction: "rebelalliance".into(),
            size: BaseSize::Small,
            initiative,
            points: 4,
            loadout: 0,
            limited: 0,
            attacks: vec![ArcAttack {
                arc: "Front Arc".into(),
                value: 3,
            }],
            agility: 2,
            hull,
            shields,
            charges: 0,
            force: 0,
            dial: vec![DialManeuver {
                maneuver: Maneuver::straight(2),
                difficulty: Difficulty::White,
            }],
            upgrades: Vec::new(),
            charge_recover: 0,
            force_recover: 0,
            turret_front_rear: false,
            turret_slots: Vec::new(),
            program: Default::default(),
            bar: Default::default(),
            ship_program: Default::default(),
            ship_ability_name: None,
            droid: false,
        }],
    }
}

impl Duo {
    fn agree_no_support(&mut self) {
        if self.host.support_required() {
            self.host
                .set_support(SupportPlan::from(SupportMode::None), true);
            self.guest
                .set_support(SupportPlan::from(SupportMode::None), true);
            self.pump_until("zgoda na grę bez wsparcia", |h, g| {
                h.agreed_support() == Some(&SupportPlan::from(SupportMode::None))
                    && g.agreed_support() == h.agreed_support()
            });
        }
    }

    fn act(&mut self, who: PlayerId, a: Action) {
        self.session(who).propose(a.clone());
        if a == Action::NextPhase && self.session(who).phase_ready(who) {
            self.session(who.opponent()).propose(a.clone());
            self.pump_until("wspólna zmiana fazy", |h, g| {
                !h.phase_ready(PlayerId::Host) && !g.phase_ready(PlayerId::Guest) && settled(h, g)
            });
            return;
        }
        self.settle(&format!("{who:?} {a:?}"));
    }

    fn roll(&mut self, who: PlayerId, spec: RollSpec) {
        self.session(who).roll(spec.clone());
        self.settle(&format!("{who:?} {spec:?}"));
    }

    /// Rzut modyfikowany w bieżącym oknie ataku i jego ścianki.
    fn window_faces(&self) -> (u32, Vec<DieFace>) {
        let st = self.host.state();
        let roll = rules::mod_reroll_target(st).expect("rzut okna");
        match &st.roll_results[&roll].outcome {
            RollOutcome::Dice { faces, .. } => (roll, faces.clone()),
            o => panic!("{o:?}"),
        }
    }

    fn set_face(&mut self, who: PlayerId, die: u8, face: DieFace) {
        let (roll, _) = self.window_faces();
        self.act(who, Action::SetDieFace { roll, die, face });
    }

    fn step(&self) -> AttackStep {
        self.host.state().attack.as_ref().expect("atak").step
    }
}

// Dwa osobne korytarze lotu. Host leci przez środek, gość przy prawej krawędzi.
// Rozstawienie i wszystkie kolejne rundy przechodzą przez ten sam log co w grze.
const TURN_BACK: Maneuver = Maneuver::straight(4).with_extra(ManeuverExtra::Koiogran);

fn mission_setup(duo: &mut Duo, scenario: Scenario) {
    mission_deploy(duo, scenario);
    duo.act(PlayerId::Host, Action::NextPhase);
}

fn mission_deploy(duo: &mut Duo, scenario: Scenario) {
    use PlayerId::{Guest, Host};
    for (player, initiative) in [(Host, 3), (Guest, 2)] {
        let mut squad = duelist(initiative, 4, 2);
        squad.ships[0].dial = vec![
            DialManeuver {
                maneuver: Maneuver::straight(1),
                difficulty: Difficulty::Blue,
            },
            DialManeuver {
                maneuver: Maneuver::straight(3),
                difficulty: Difficulty::White,
            },
            DialManeuver {
                maneuver: TURN_BACK,
                difficulty: Difficulty::Red,
            },
        ];
        duo.act(player, Action::SpawnSquad { player, squad });
    }
    duo.pump_until("wspólne odkrycie", |h, g| {
        h.state().squads_ready() && settled(h, g)
    });
    choose_obstacles(duo);
    duo.act(Host, Action::SetScenario { scenario });
    mission_objects(duo, scenario);
    for (player, object, pose) in [
        (Guest, 2, Pose::new(360_000, 400_000, 180_000)),
        (Host, 1, Pose::new(0, -400_000, 0)),
    ] {
        duo.act(player, Action::SetPose { object, pose });
    }
}

fn choose_obstacles(duo: &mut Duo) {
    use PlayerId::{Guest, Host};
    duo.agree_no_support();
    for (who, keys) in [
        (Host, ["coreasteroid5", "gascloud1", "yt2400debris2"]),
        (Guest, ["coreasteroid2", "gascloud2", "core2asteroid0"]),
    ] {
        let xws = keys.map(String::from).to_vec();
        duo.act(who, Action::SelectObstacles { xws });
    }
}

fn mission_objects(duo: &mut Duo, scenario: Scenario) {
    use PlayerId::Host;
    duo.roll(Host, RollSpec::FirstPlayer);
    if matches!(scenario, Scenario::Salvage | Scenario::Assault) {
        let first = duo.host.state().first_player.unwrap();
        let side = if first == Host { -1 } else { 1 };
        for (x, y) in [(0, 280), (0, -280), (-250, -130), (250, 130)] {
            let actor = mission::placing(duo.host.state()).unwrap();
            let center = Point {
                x: x * 1000,
                y: y * side * 1000,
            };
            duo.act(
                actor,
                Action::PlaceSatellite {
                    center,
                    heading: 15000,
                },
            );
        }
    } else if matches!(scenario, Scenario::Scramble | Scenario::AncientKnowledge) {
        for heading in [45_000, 315_000] {
            let actor = mission::placing(duo.host.state()).unwrap();
            let y = if actor == Host { 280_000 } else { -280_000 };
            duo.act(
                actor,
                Action::PlaceSatellite {
                    center: Point { x: 0, y },
                    heading,
                },
            );
        }
    }
    for (i, x) in [-180, 180].into_iter().enumerate() {
        for (j, y) in [-195, 0, 195].into_iter().enumerate() {
            let st = duo.host.state();
            let actor = rules::obstacle::placing(st).unwrap();
            let id = st.obstacles.tokens[3 * i + j].id;
            let pose = Pose::new(x * 1000, y * 1000, 30_000);
            let flipped = j == 1;
            duo.act(actor, Action::place_obstacle(id, pose, flipped));
            for peer in [&duo.host, &duo.guest] {
                assert_eq!(peer.state().obstacles.token(id).unwrap().flipped(), flipped);
            }
        }
    }
    let st = duo.host.state();
    assert!(st.obstacles.ready());
    assert_eq!(rules::obstacles(st).len(), 6);
}

/// Od planowania do kroku akcji hosta. Po dwóch prostych kolejne czerwone
/// zawroty i niebieskie proste utrzymują oba statki na macie przez 12 rund.
fn mission_move(duo: &mut Duo, round: u16) {
    use PlayerId::{Guest, Host};
    assert_eq!(duo.host.state().phase, Phase::Planning);
    assert_eq!(duo.host.state().round, round);
    let maneuver = match round {
        1 | 2 => Maneuver::straight(3),
        r if r.is_multiple_of(2) => Maneuver::straight(1),
        _ => TURN_BACK,
    };
    duo.run(&[
        step(Host, Act::Dial(1, maneuver), true),
        step(Guest, Act::Dial(2, maneuver), true),
    ]);
    duo.act(Guest, Action::NextPhase);
    assert_eq!(duo.host.state().phase, Phase::System);
    assert!(duo.host.state().first_player.is_some());
    duo.act(Host, Action::NextPhase);
    for (who, ship) in [(Guest, 2), (Host, 1)] {
        duo.run(&[step(who, Act::Reveal(ship), true)]);
        duo.act(who, Action::ExecuteManeuver { ship, maneuver });
        if who == Guest && rules::action_required(duo.host.state()) == Some(ship) {
            duo.act(who, Action::SkipAction { ship });
        }
    }
    assert_eq!(duo.host.state().phase, Phase::Activation);
}

fn mission_end_phase(duo: &mut Duo) {
    use PlayerId::{Guest, Host};
    if let Some(ship) = rules::action_required(duo.host.state()) {
        duo.act(Host, Action::SkipAction { ship });
    }
    duo.act(Host, Action::NextPhase);
    duo.act(Host, Action::Pass { ship: 1 });
    duo.act(Guest, Action::Pass { ship: 2 });
    duo.act(Guest, Action::NextPhase);
    assert_eq!(duo.host.state().phase, Phase::End);
}

fn assert_mission_saves(duo: &Duo, dir: &TempDir) {
    duo.assert_same();
    assert_disk_save(&dir.file("host.icesave"), &duo.host);
    assert_disk_save(&dir.file("guest.icesave"), &duo.guest);
}

fn live_duo(dir: &TempDir) -> Duo {
    let mut h = config(Role::Host, "host", dir);
    h.scripted = false;
    let (host, ticket) = start_host(h);
    let mut g = config(Role::Join(ticket), "guest", dir);
    g.scripted = false;
    Duo::new(host, g)
}

#[test]
fn session_squads_stay_private_in_both_orders_even_across_reconnect() {
    use PlayerId::{Guest, Host};
    for first in [Host, Guest] {
        let dir = TempDir::new("hidden-squads");
        let mut duo = live_duo(&dir);
        let load = |player| Action::SpawnSquad {
            player,
            squad: duelist(if player == Host { 3 } else { 2 }, 4, 2),
        };
        let before = duo.host.save_file();
        duo.act(first, load(first));
        assert!(duo.session(first).pending_squad().is_some());
        assert!(duo.session(first.opponent()).pending_squad().is_none());
        reject(&mut duo, first, load(first));
        reject(
            &mut duo,
            Host,
            Action::SetScenario {
                scenario: Scenario::Assault,
            },
        );
        duo.guest.set_online(false);
        duo.pump_until("rozłączenie przed ujawnieniem", |h, g| {
            !h.is_live() && !g.is_live()
        });
        duo.guest.set_online(true);
        duo.settle("powrót przed ujawnieniem");
        for session in [&duo.host, &duo.guest] {
            assert_eq!(session.save_file(), before);
            assert!(session.log().is_empty() && session.state().ships.is_empty());
            assert!(session.outbox.is_empty());
            assert_disk_save(session.save_path.as_ref().unwrap(), session);
        }
        assert!(duo.session(first).pending_squad().is_some());
        duo.act(first.opponent(), load(first.opponent()));
        duo.pump_until("wspólne odkrycie", |h, g| {
            h.state().squads_ready() && settled(h, g)
        });
        duo.agree_no_support();
        assert_eq!(duo.host.state().seq, 2);
        for (i, player) in [Host, Guest].into_iter().enumerate() {
            assert!(duo.session(player).pending_squad().is_none());
            assert_eq!(duo.host.log()[i].action, load(player));
            reject(&mut duo, player, Action::Undo);
        }
        assert_eq!(
            *duo.host.state(),
            duo.guest.save_file().checked_live_restore().unwrap()
        );
        assert_mission_saves(&duo, &dir);
    }
}

#[test]
fn session_squad_resync_checks_the_original_pair_before_applying_either_entry() {
    use PlayerId::{Guest, Host};
    let dir = TempDir::new("squad-resync");
    let mut duo = live_duo(&dir);
    duo.host.propose(Action::SpawnSquad {
        player: Host,
        squad: duelist(3, 4, 2),
    });
    duo.pump_until("zobowiązanie", |_, g| g.squads.commitment.is_some());
    duo.guest.propose(Action::SpawnSquad {
        player: Guest,
        squad: duelist(2, 4, 2),
    });
    let Link::Live { conn } = duo.guest.link else {
        panic!("no connection")
    };
    // Odpowiedź Squads mija się z prośbą o synchronizację. Gość w Syncing
    // musi zweryfikować ponowne przesłanie całej pary przez Snapshot.
    duo.guest.request_sync(conn);
    let deadline = Instant::now() + STEP_TIMEOUT;
    while !duo.host.state().squads_ready() {
        assert!(Instant::now() < deadline);
        duo.hev
            .extend(duo.host.poll_timeout(Duration::from_millis(10)));
    }
    let mut snapshot = duo.host.save_file();
    assert!(snapshot.squad_nonce.is_some());
    assert!(
        duo.guest
            .check_squad_snapshot(&snapshot, duo.host.state())
            .is_ok()
    );
    snapshot.squad_nonce.as_mut().unwrap()[0] ^= 1;
    assert!(
        duo.guest
            .check_squad_snapshot(&snapshot, duo.host.state())
            .is_err()
    );
    assert!(duo.guest.state().ships.is_empty());
    duo.gev.clear();
    duo.settle("migawka po utracie odpowiedzi");
    assert!(has_sync(&duo.gev, SyncKind::Snapshot));
    assert!(duo.guest.pending_squad().is_none());
    assert_mission_saves(&duo, &dir);
}

#[test]
fn session_squad_pair_rejects_bad_guest_and_wrong_host_commitment_atomically() {
    use PlayerId::{Guest, Host};
    let dir = TempDir::new("invalid-squads");
    let mut duo = live_duo(&dir);
    let host = duelist(3, 4, 2);
    let guest = duelist(2, 4, 2);
    let spawn = |player, squad| Action::SpawnSquad { player, squad };
    duo.host.squad_verifier = Some(SquadVerifier::new(|sq| sq.ships[0].hull == 4));
    duo.host.propose(spawn(Host, host.clone()));
    duo.pump_until("skrót", |_, g| g.squads.commitment.is_some());
    let before = duo.host.save_file();
    // Nawet bez kontroli kart u gościa nie opublikuj samej listy hosta.
    reject(&mut duo, Guest, spawn(Guest, duelist(2, 8, 2)));
    assert_eq!(duo.host.save_file(), before);
    assert_eq!(duo.guest.save_file(), before);
    assert!(duo.host.pending_squad().is_some());
    assert!(duo.guest.pending_squad().is_none());
    duo.guest.propose(spawn(Guest, guest.clone()));
    let mut st = duo.guest.state().clone();
    let a = execute(&mut st, Host, spawn(Host, host)).unwrap().0;
    let b = execute(&mut st, Guest, spawn(Guest, guest)).unwrap().0;
    duo.guest.on_frame(Frame::Squads {
        nonce: [0; 32],
        entries: Box::new([a, b]),
    });
    assert!(!duo.guest.is_live());
    assert_eq!(duo.guest.save_file(), before);
}

#[test]
fn session_live_checks_squads_after_switching_to_host_data() {
    use PlayerId::{Guest, Host};
    let dir = TempDir::new("live-cards");
    let mut duo = data_mismatch_duo(&dir);
    duo.pump_until("różne katalogi", |h, g| {
        g.link_state() == LinkState::AwaitingData && h.link_state() == LinkState::AwaitingData
    });
    duo.host.set_scripted(false);
    duo.guest.set_scripted(false);
    let actual = SquadVerifier::new(|sq| sq == &duelist(2, 4, 2));
    duo.host.squad_verifier = Some(actual.clone());
    duo.guest.squad_verifier = Some(SquadVerifier::new(|_| false));
    let spawn = |player, hull| Action::SpawnSquad {
        player,
        squad: duelist(2, hull, 2),
    };
    duo.host.propose(spawn(Host, 4));
    duo.guest.set_verified_data(HOST_DATA, Some(actual.clone()));
    duo.settle("zmiana katalogu bez ujawnienia listy hosta");
    assert!(duo.guest.state().ships.is_empty());
    reject(&mut duo, Guest, spawn(Guest, 8));
    duo.act(Guest, spawn(Guest, 4));
    duo.pump_until("odkrycie na nowej wersji", |h, g| {
        h.state().squads_ready() && settled(h, g)
    });
    assert_eq!(duo.guest.state().ships[&1].counter(Counter::Hull), 4);
    assert_eq!(duo.guest.state().ships[&2].counter(Counter::Hull), 4);
    duo.assert_same();
    let mut cfg = config(Role::Host, "reopen", &dir);
    cfg.scripted = false;
    cfg.load = Some(duo.host.save_file());
    cfg.squad_verifier = Some(SquadVerifier::new(|_| false));
    assert!(Session::start(cfg).is_err());

    // Po restarcie magazyn gościa otwiera inną wersję niż jego własny
    // zapis. Historia i sekrety mają dotrwać do uzgodnienia wersji hosta.
    let saved = duo.guest.save_file();
    drop(duo);
    let mut h = config(Role::Host, "reopened", &dir);
    h.scripted = false;
    h.squad_verifier = Some(actual.clone());
    h.data_hash = HOST_DATA.data_hash;
    h.load = Some(saved.clone());
    let (host, ticket) = start_host(h);
    let mut g = config(Role::Join(ticket), "guest", &dir);
    g.scripted = false;
    g.data_hash = [2; 32];
    g.squad_verifier = Some(SquadVerifier::new(|_| false));
    g.load = Some(saved.clone());
    let mut duo = Duo {
        host,
        guest: Session::start(g).unwrap(),
        hev: vec![],
        gev: vec![],
    };
    duo.pump_until("wznowienie przed zmianą wersji", |_, g| {
        g.needed_data().is_some()
    });
    assert_eq!(duo.guest.state(), duo.host.state());
    assert_eq!(
        SaveFile::from_bytes(&std::fs::read(dir.file("guest.icesave")).unwrap()).unwrap(),
        saved
    );
    duo.guest.set_verified_data(HOST_DATA, Some(actual));
    duo.settle("wznowienie po zmianie wersji");
    assert!(has_sync(&duo.gev, SyncKind::UpToDate));
    duo.assert_same();
}

#[test]
fn session_live_rejects_illegal_history_without_repeated_resync() {
    use PlayerId::Host;
    let dir = TempDir::new("live-history");
    let mut duo = live_duo(&dir);
    duo.act(
        Host,
        Action::SpawnSquad {
            player: Host,
            squad: duelist(2, 4, 2),
        },
    );
    duo.act(
        PlayerId::Guest,
        Action::SpawnSquad {
            player: PlayerId::Guest,
            squad: duelist(2, 4, 2),
        },
    );
    duo.pump_until("obie eskadry", |h, g| {
        h.state().squads_ready() && settled(h, g)
    });
    duo.agree_no_support();
    let before = duo.guest.save_file();
    assert_eq!(before.checked_live_restore().unwrap(), *duo.guest.state());

    // Symulacja hosta, który wyłączył lokalne blokady. Wpis jest formalnie
    // poprawny i ma poprawny hash, ale nie może wejść do zwykłej partii.
    duo.host.set_scripted(true);
    duo.host.propose(Action::AddToken {
        ship: 1,
        token: Token::Focus,
    });
    duo.pump_until("odmowa historii", |_, g| {
        g.link_state() == LinkState::Offline
    });
    assert!(
        duo.gev
            .iter()
            .any(|e| matches!(e, SessionEvent::Desync { .. }))
    );
    assert!(
        duo.gev
            .iter()
            .any(|e| matches!(e, SessionEvent::HistoryRejected(msg) if msg.contains("historia")))
    );
    assert_eq!(duo.guest.save_file(), before);
    let injected = duo.host.save_file();
    assert_eq!(injected.checked_restore().unwrap(), *duo.host.state());
    assert!(injected.checked_live_restore().is_err());
    let snapshot = SaveFile::new(duo.host.state().clone(), vec![]);
    assert!(snapshot.checked_live_restore().is_err());
}

/// Próba wysłana wprost do sekwencera, także z pominięciem interfejsu gościa.
fn reject(duo: &mut Duo, who: PlayerId, a: Action) {
    let before = state_hash(duo.host.state());
    duo.act(who, a.clone());
    assert_eq!(before, state_hash(duo.host.state()), "przyjęto {a:?}");
    let events = if who == PlayerId::Host {
        &mut duo.hev
    } else {
        &mut duo.gev
    };
    let i = events
        .iter()
        .rposition(|e| matches!(e, SessionEvent::Rejected { action, .. } if *action == a))
        .unwrap_or_else(|| panic!("brak odmowy {a:?}"));
    events.remove(i);
}

#[test]
fn session_live_turns_actions_and_combat_reject_manual_changes() {
    use PlayerId::{Guest, Host};
    use icewing_core::action::ShipAction;
    use icewing_core::squad::BarEntry;
    use icewing_core::state::ActionKind;
    use rules::TurretFacing;

    let dir = TempDir::new("live-game");
    let mut duo = live_duo(&dir);
    let scenario = Scenario::ChanceEngagement;
    let maneuver = Maneuver::straight(5);
    reject(&mut duo, Host, Action::SetScenario { scenario });
    for (player, initiative) in [(Host, 3), (Guest, 2)] {
        let mut squad = duelist(initiative, 5, 6);
        let c = &mut squad.ships[0];
        c.dial[0].maneuver = maneuver;
        c.attacks[0].arc = "Single Turret Arc".into();
        c.bar = Some(vec![
            BarEntry {
                kind: ActionKind::Focus.into(),
                color: Difficulty::White,
                linked: false,
            },
            BarEntry {
                kind: ActionKind::RotateArc.into(),
                color: Difficulty::Red,
                linked: true,
            },
            BarEntry {
                kind: ActionKind::Evade.into(),
                color: Difficulty::White,
                linked: false,
            },
        ]);
        duo.act(player, Action::SpawnSquad { player, squad });
    }
    duo.pump_until("obie eskadry", |h, g| {
        h.state().squads_ready() && settled(h, g)
    });
    choose_obstacles(&mut duo);
    duo.act(Host, Action::SetScenario { scenario });
    mission_objects(&mut duo, scenario);
    let pose = |object, x| Action::SetPose {
        object,
        pose: if object == 1 {
            Pose::new(x, -385_000, 0)
        } else {
            Pose::new(x, 385_000, 180_000)
        },
    };
    reject(&mut duo, Host, pose(1, 0));
    duo.act(Guest, pose(2, 0));
    duo.act(Host, pose(1, 0));
    reject(&mut duo, Guest, pose(2, 1_000));
    reject(&mut duo, Guest, Action::Undo);
    let rotate = Action::RotateTurret {
        ship: 1,
        facing: TurretFacing::Left,
    };
    duo.act(Host, rotate.clone());
    duo.act(Host, Action::NextPhase);
    assert_eq!(duo.host.state().phase, Phase::Planning);
    let roll = |spec| Action::RollCommit {
        spec,
        commit: [1; 32],
    };
    reject(&mut duo, Host, pose(1, 1_000));
    reject(&mut duo, Host, rotate);
    reject(&mut duo, Guest, roll(RollSpec::FirstPlayer));
    for counter in [Counter::Hull, Counter::Shields, Counter::Force] {
        reject(
            &mut duo,
            Guest,
            Action::SetCounter {
                ship: 2,
                counter,
                value: 1,
            },
        );
    }
    reject(
        &mut duo,
        Guest,
        Action::AddToken {
            ship: 2,
            token: Token::Focus,
        },
    );
    reject(
        &mut duo,
        Guest,
        roll(RollSpec::Damage {
            ship: 2,
            hits: 1,
            crits: 0,
        }),
    );
    duo.run(&[
        step(Host, Act::Dial(1, maneuver), true),
        step(Guest, Act::Dial(2, maneuver), true),
    ]);
    reject(&mut duo, Host, roll(RollSpec::FirstPlayer));
    reject(&mut duo, Guest, roll(RollSpec::FirstPlayer));
    duo.act(Guest, Action::NextPhase);
    assert_eq!(duo.host.state().phase, Phase::System);
    reject(
        &mut duo,
        Guest,
        Action::DialCommit {
            ship: 2,
            commit: [5; 32],
        },
    );
    reject(&mut duo, Guest, Action::Undo);
    duo.act(Host, Action::NextPhase);
    let perform = |action, difficulty| Action::PerformAction {
        ship: 1,
        action,
        difficulty,
    };
    let white = |a| perform(a, Difficulty::White);
    reject(&mut duo, Host, white(ShipAction::Focus));
    reject(&mut duo, Guest, Action::Pass { ship: 2 });
    for (who, ship) in [(Guest, 2), (Host, 1)] {
        duo.run(&[step(who, Act::Reveal(ship), true)]);
        reject(
            &mut duo,
            who,
            Action::ExecuteManeuver {
                ship,
                maneuver: Maneuver::straight(2),
            },
        );
        duo.act(who, Action::ExecuteManeuver { ship, maneuver });
        if who == Guest {
            let skip = Action::SkipAction { ship };
            reject(&mut duo, Host, skip.clone());
            assert_eq!(rules::action_required(duo.host.state()), Some(ship));
            duo.act(Guest, skip.clone());
            reject(&mut duo, Guest, skip);
        }
    }
    reject(&mut duo, Host, white(ShipAction::Calculate));
    let turn = ShipAction::RotateArc(TurretFacing::Front);
    reject(&mut duo, Host, perform(turn, Difficulty::Red));
    duo.act(Host, white(ShipAction::Focus));
    reject(&mut duo, Host, white(ShipAction::Evade));
    reject(&mut duo, Host, white(turn));
    duo.act(Host, perform(turn, Difficulty::Red));
    assert_eq!(duo.host.state().ships[&1].turret, TurretFacing::Front);
    duo.act(Host, Action::NextPhase);
    let attack = Action::Engage {
        ship: 1,
        target: 2,
        weapon: Default::default(),
    };
    duo.act(Host, attack.clone());
    reject(&mut duo, Guest, Action::Undo);
    reject(&mut duo, Host, attack.clone());
    reject(&mut duo, Guest, Action::EndDiceStep);
    let count = rules::attack_dice(duo.host.state());
    reject(&mut duo, Host, roll(RollSpec::Attack { count: count + 1 }));
    duo.roll(Host, RollSpec::Attack { count });
    let (id, _) = duo.window_faces();
    reject(&mut duo, Host, Action::EndDiceStep);
    reject(
        &mut duo,
        Guest,
        Action::ModifyDice {
            source: ModSource::Token(Token::Evade),
            dice: vec![0],
        },
    );
    reject(
        &mut duo,
        Host,
        Action::SetDieFace {
            roll: id,
            die: 0,
            face: DieFace::Crit,
        },
    );
    let invalid = roll(RollSpec::Damage {
        ship: 2,
        hits: 7,
        crits: 0,
    });
    reject(&mut duo, Guest, invalid.clone());
    for _ in 0..12 {
        let st = duo.host.state();
        let who = rules::step_player(st).unwrap();
        match duo.step() {
            AttackStep::AttackerModifiesAttack => {
                reject(
                    &mut duo,
                    Host,
                    roll(RollSpec::ModReroll {
                        source: ModSource::Token(Token::Lock { target: 2 }),
                        dice: vec![0],
                    }),
                );
                duo.act(who, Action::EndDiceStep);
            }
            AttackStep::RollDefense => {
                let count = rules::defense_dice(st);
                duo.roll(who, RollSpec::Defense { count });
            }
            AttackStep::DefenderAfterNeutralize => {
                let result = rules::outcome(st).unwrap_or_default();
                reject(&mut duo, Guest, invalid);
                duo.roll(
                    who,
                    RollSpec::Damage {
                        ship: 2,
                        hits: result.hits,
                        crits: result.crits,
                    },
                );
                break;
            }
            _ => duo.act(who, Action::EndDiceStep),
        }
    }
    assert!(duo.host.state().attack.is_none());
    reject(&mut duo, Host, attack);
    duo.act(Guest, Action::Pass { ship: 2 });
    duo.act(Host, Action::NextPhase);
    assert_eq!(duo.host.state().phase, Phase::End);
    reject(&mut duo, Host, Action::SetObjectives { points: 4 });
    assert_mission_saves(&duo, &dir);
    assert_eq!(
        duo.guest.save_file().checked_live_restore().unwrap(),
        *duo.host.state()
    );
}

#[test]
fn session_live_mission_draw_twice_and_resume() {
    use PlayerId::{Guest, Host};
    let dir = TempDir::new("mission-draw");
    let mut duo = live_duo(&dir);
    let commit = Action::RollCommit {
        spec: RollSpec::Mission,
        commit: [1; 32],
    };
    reject(&mut duo, Host, commit.clone());
    for (player, initiative) in [(Host, 3), (Guest, 2)] {
        duo.act(
            player,
            Action::SpawnSquad {
                player,
                squad: duelist(initiative, 4, 2),
            },
        );
    }
    duo.pump_until("wspólne odkrycie eskadr", |h, g| {
        h.state().squads_ready() && settled(h, g)
    });
    duo.agree_no_support();
    reject(&mut duo, Host, commit.clone());
    choose_obstacles(&mut duo);
    reject(&mut duo, Guest, commit.clone());
    duo.act(
        Host,
        Action::SetScenario {
            scenario: Scenario::Assault,
        },
    );
    assert_eq!(duo.guest.state().mission.scenario, Scenario::Assault);
    assert_eq!(duo.guest.state().mission_draw(), None);

    let check_draw = |duo: &Duo, roll| {
        assert_mission_saves(duo, &dir);
        let st = duo.host.state();
        let scenario = st.mission.scenario;
        let draw = st.mission_draw().expect("wynik losowania misji");
        assert_ne!(scenario, Scenario::Manual);
        assert!(!st.mission_rolling());
        assert_eq!(st.first_player, None);
        assert_eq!(st.roll_results[&roll].owner, Host);
        assert_eq!(
            st.roll_results[&roll].outcome,
            RollOutcome::Mission {
                scenario,
                draw,
                active: true,
            }
        );
        let event = Event::MissionDrawn {
            roll,
            scenario,
            draw,
        };
        for events in [&duo.hev, &duo.gev] {
            assert_eq!(count_events(events, |e| *e == event), 1);
        }
        scenario
    };
    let roll = duo.host.state().next_roll;
    duo.roll(Host, RollSpec::Mission);
    let first = check_draw(&duo, roll);

    // Po utracie połączenia host zapisał zobowiązanie i sekret. Gość ma
    // jeszcze stan po pierwszym losowaniu. Obie strony wznawiają z dysku.
    duo.guest.set_online(false);
    duo.pump_until("rozłączenie przed ponowieniem", |h, g| {
        !h.is_live() && !g.is_live()
    });
    let before = duo.host.state().seq;
    let roll = duo.host.state().next_roll;
    duo.host.roll(RollSpec::Mission);
    assert!(duo.host.state().mission_rolling());
    assert_eq!(duo.host.state().seq, before + 1);
    drop(duo);

    let resume = |role, name| {
        let mut cfg = config(role, name, &dir);
        cfg.scripted = false;
        let bytes = std::fs::read(cfg.save_path.as_ref().unwrap()).unwrap();
        cfg.load = Some(SaveFile::from_bytes(&bytes).unwrap());
        cfg
    };
    let (host, ticket) = start_host(resume(Role::Host, "host"));
    assert!(host.state().mission_rolling());
    let mut duo = Duo::new(host, resume(Role::Join(ticket), "guest"));
    duo.agree_no_support();
    duo.settle("dokończenie drugiego losowania po wznowieniu");
    assert!(has_sync(&duo.gev, SyncKind::LogTail { entries: 1 }));
    assert_eq!(duo.host.state().seq, before + 3);
    let second = check_draw(&duo, roll);
    assert_ne!(first, second);

    mission_objects(&mut duo, second);
    reject(&mut duo, Host, commit);
    assert_mission_saves(&duo, &dir);
}

#[test]
fn session_planning_roll_resumes_without_rerolling_after_disconnect() {
    use PlayerId::{Guest, Host};
    let dir = TempDir::new("planning-roll");
    let mut duo = live_duo(&dir);
    mission_setup(&mut duo, Scenario::ChanceEngagement);
    reject(&mut duo, Host, Action::NextPhase);
    duo.run(&[
        step(Host, Act::Dial(1, Maneuver::straight(3)), true),
        step(Guest, Act::Dial(2, Maneuver::straight(3)), true),
    ]);
    let before = duo.host.state().seq;
    duo.guest.auto_rolls = false;
    duo.guest.propose(Action::NextPhase);
    duo.host.propose(Action::NextPhase);
    duo.pump_until("wspólny początek rzutu", |h, g| {
        h.state().seq == before + 1 && g.state().seq == before + 1
    });
    assert!(duo.guest.state().first_player.is_none());
    duo.guest.set_online(false);
    duo.pump_until("rozłączenie w trakcie rzutu", |h, g| {
        !h.is_live() && !g.is_live()
    });
    duo.guest.auto_rolls = true;
    duo.guest.set_online(true);
    duo.settle("dokończenie uzgodnionego rzutu");
    let winner = duo.host.state().first_player.unwrap();
    assert_eq!(duo.host.state().seq, before + 3);
    assert_eq!(duo.host.state().phase, Phase::Planning);
    assert_eq!(duo.guest.match_time_left(), MATCH_TIME);
    // Po utracie zgód potwierdzamy tylko przejście. Wylosowany wynik pozostaje.
    duo.act(Host, Action::NextPhase);
    assert_eq!(duo.host.state().seq, before + 4);
    assert_eq!(duo.host.state().phase, Phase::System);
    assert_eq!(duo.guest.state().first_player, Some(winner));
    assert_mission_saves(&duo, &dir);
}

#[test]
fn session_both_players_confirm_same_position_and_share_clock() {
    use PlayerId::{Guest, Host};
    let dir = TempDir::new("ready");
    let mut duo = live_duo(&dir);
    mission_deploy(&mut duo, Scenario::ChanceEngagement);
    let seq = duo.host.state().seq;
    assert_eq!(duo.host.match_time_left(), MATCH_TIME);
    duo.guest.propose(Action::NextPhase);
    duo.guest.propose(Action::NextPhase);
    duo.pump_until("guest ready", |h, g| {
        h.phase_ready(Guest) && g.phase_ready(Guest)
    });
    assert_eq!(duo.host.state().seq, seq);
    duo.act(Host, Action::Chat { text: "ok".into() });
    assert!(duo.host.phase_ready(Guest));
    duo.guest.set_online(false);
    duo.pump_until("rozłączenie po pierwszym potwierdzeniu", |h, g| {
        h.link_state() == LinkState::Offline && g.link_state() == LinkState::Offline
    });
    duo.guest.set_online(true);
    duo.settle("powrót po pierwszym potwierdzeniu");
    assert!(!duo.host.phase_ready(Guest) && !duo.guest.phase_ready(Guest));
    duo.guest.propose(Action::NextPhase);
    duo.pump_until("guest ready again", |h, g| {
        h.phase_ready(Guest) && g.phase_ready(Guest)
    });
    duo.act(
        Host,
        Action::SetPose {
            object: 1,
            pose: Pose::new(1_000, -400_000, 0),
        },
    );
    assert!(!duo.host.phase_ready(Guest));
    assert!(!duo.guest.phase_ready(Guest));
    duo.host.on_frame(Frame::PhaseReady {
        seq,
        cycle: [0; 16],
    });
    assert!(!duo.host.phase_ready(Guest));
    duo.host.propose(Action::NextPhase);
    duo.host.propose(Action::NextPhase);
    duo.pump_until("host ready", |h, g| {
        h.phase_ready(Host) && g.phase_ready(Host)
    });
    assert_eq!(duo.host.state().phase, Phase::Setup);
    let seq = duo.host.state().seq;
    duo.guest.propose(Action::NextPhase);
    duo.pump_until("planning", |h, g| {
        h.state().phase == Phase::Planning && settled(h, g)
    });
    assert_eq!(duo.host.state().seq, seq + 1);
    duo.assert_same();
    assert!(!duo.host.phase_ready(Host));
    assert!(!duo.guest.phase_ready(Guest));
    assert_eq!(duo.host.match_time_left(), MATCH_TIME);
    assert!(!duo.guest.can_pause_clock());
    assert!(duo.host.clock.started.is_none());
    duo.run(&[
        step(Host, Act::Dial(1, Maneuver::straight(3)), true),
        step(Guest, Act::Dial(2, Maneuver::straight(3)), true),
    ]);
    assert_eq!(duo.guest.match_time_left(), MATCH_TIME);
    let planning_seq = duo.host.state().seq;
    duo.host.propose(Action::NextPhase);
    duo.host.propose(Action::NextPhase);
    duo.pump_until("jedna zgoda bez rzutu", |h, g| {
        h.phase_ready(Host) && g.phase_ready(Host)
    });
    assert_eq!(duo.host.state().seq, planning_seq);
    assert_eq!(duo.host.state().first_player, None);
    duo.guest.propose(Action::NextPhase);
    duo.pump_until("automatyczny rzut i System", |h, g| {
        h.state().phase == Phase::System && settled(h, g)
    });
    assert_eq!(duo.host.state().seq, planning_seq + 4);
    assert!(duo.host.state().first_player.is_some());
    assert_eq!(
        duo.host.state().first_player,
        duo.guest.state().first_player
    );
    assert_eq!(duo.host.state().phase, Phase::System);
    let seq = duo.host.state().seq;
    assert!(duo.host.can_pause_clock() && duo.guest.can_pause_clock());
    // Symulujemy upływ minuty u gospodarza, bez czekania w teście.
    duo.host.clock.set(60_000);
    duo.pump_until("clock", |_, g| {
        g.match_time_left() <= MATCH_TIME - Duration::from_secs(60)
    });
    assert!(
        duo.host
            .match_time_left()
            .abs_diff(duo.guest.match_time_left())
            < Duration::from_secs(1)
    );
    let save = duo.host.save_file();
    assert!(save.elapsed_ms >= 60_000);
    assert_eq!(*duo.host.state(), save.checked_live_restore().unwrap());
    duo.guest.set_online(false);
    duo.pump_until("pauza zegara", |h, g| !h.is_live() && !g.is_live());
    let left = duo.host.match_time_left();
    assert!(duo.host.clock.started.is_none());
    assert_eq!(duo.host.match_time_left(), left);
    duo.guest.set_online(true);
    duo.settle("powrót z zegarem");
    assert!(duo.host.clock.started.is_some());
    assert!(duo.host.match_time_left() <= left);
    assert_eq!(duo.host.state().seq, seq);
    let hash = state_hash(duo.host.state());
    duo.guest.pause_clock(true);
    duo.pump_until("gość zatrzymuje zegar", |h, g| {
        h.clock_paused() && g.clock_paused()
    });
    let paused = duo.host.match_time_left();
    assert!(paused.abs_diff(duo.guest.match_time_left()) < Duration::from_millis(1));
    duo.guest.set_online(false);
    duo.pump_until("rozłączenie podczas pauzy", |h, g| {
        !h.is_live() && !g.is_live()
    });
    duo.guest.set_online(true);
    duo.settle("wznowienie połączenia bez wznowienia czasu");
    assert!(duo.host.clock_paused() && duo.guest.clock_paused());
    assert_eq!(duo.host.match_time_left(), paused);
    let saved = SaveFile::from_bytes(&std::fs::read(dir.file("host.icesave")).unwrap()).unwrap();
    assert!(saved.clock_paused);
    let mut cfg = config(Role::Host, "after-pause", &dir);
    cfg.scripted = false;
    cfg.load = Some(saved);
    let (reopened, _) = start_host(cfg);
    assert!(reopened.clock_paused());
    assert!(paused.abs_diff(reopened.match_time_left()) < Duration::from_millis(1));
    duo.host.pause_clock(false);
    duo.pump_until("host wznawia", |h, g| {
        !h.clock_paused() && !g.clock_paused()
    });
    assert!(duo.host.clock.started.is_some() && duo.guest.clock.started.is_some());
    assert_eq!(duo.host.state().seq, seq);
    assert_eq!(state_hash(duo.guest.state()), hash);
}

#[test]
fn match_clock_pauses_and_clamps_at_zero() {
    let mut clock = MatchClock::default();
    clock.set(5_000);
    clock.tick(true);
    clock.started = Some(Instant::now() - Duration::from_secs(1));
    assert!(clock.tick(false));
    let paused = clock.elapsed();
    assert!(paused >= Duration::from_secs(6));
    assert!(!clock.tick(false));
    assert_eq!(clock.elapsed(), paused);
    clock.set(u32::MAX);
    clock.tick(true);
    assert_eq!(clock.elapsed(), MATCH_TIME);
    assert!(clock.started.is_none());
}

#[test]
fn session_mission_full_twelve_rounds_with_six_obstacles() {
    use PlayerId::{Guest, Host};
    let dir = TempDir::new("mission-complete");
    let mut duo = live_duo(&dir);
    mission_setup(&mut duo, Scenario::ChanceEngagement);
    for round in 1..=12 {
        assert_eq!(duo.host.clock.started.is_some(), round > 1);
        assert_eq!(duo.guest.clock.started.is_some(), round > 1);
        mission_move(&mut duo, round);
        mission_end_phase(&mut duo);
        let st = duo.host.state();
        assert_eq!(mission::score(st, Host).objectives, 4 * (round - 1));
        assert_eq!(mission::score(st, Guest).total(), 0);
        assert_eq!(
            mission::result(st),
            (round == 12).then_some(ResultOfGame::Won(Host))
        );
        duo.act(Host, Action::NextPhase);
    }
    assert!(duo.host.state().mission.finished());
    assert_eq!(duo.host.state().round, 12);
    for events in [&duo.hev, &duo.gev] {
        assert_eq!(
            count_events(events, |e| matches!(
                e,
                Event::GameEnded {
                    winner: Some(Host),
                    scores: [44, 0],
                }
            )),
            1
        );
        assert_eq!(
            count_events(events, |e| matches!(e, Event::DialRevealed { .. })),
            24
        );
    }
    assert_eq!(
        duo.host.save_file().checked_live_restore().unwrap(),
        *duo.host.state()
    );
    assert_mission_saves(&duo, &dir);
}

#[test]
fn session_live_all_other_missions_through_scoring_and_replay() {
    use PlayerId::{Guest, Host};
    use Scenario::{AncientKnowledge, Assault, Salvage, Scramble};
    for scenario in [Assault, Scramble, AncientKnowledge, Salvage] {
        let dir = TempDir::new(&format!("live-{scenario:?}"));
        let mut duo = live_duo(&dir);
        mission_setup(&mut duo, scenario);
        for round in 1..=12 {
            mission_move(&mut duo, round);
            if round == 2 && scenario != Assault {
                let action = match scenario {
                    Scramble => Action::Scramble {
                        ship: 1,
                        satellite: 0,
                    },
                    AncientKnowledge => Action::Transmit { ship: 1, cache: 0 },
                    Salvage => Action::Tow { ship: 1, cache: 0 },
                    _ => unreachable!(),
                };
                reject(&mut duo, Guest, action.clone());
                duo.act(Host, action.clone());
                reject(&mut duo, Host, action);
            }
            mission_end_phase(&mut duo);
            if scenario == AncientKnowledge && round == 2 {
                assert_eq!(duo.host.state().mission.must_forget(), Some(Host));
                reject(&mut duo, Guest, Action::NextPhase);
                duo.act(Host, Action::ForgetKnowledge { ship: 1 });
            }
            let state = duo.host.state();
            let points = mission::score(state, Host).objectives;
            match scenario {
                AncientKnowledge => assert_eq!(points, if round == 1 { 0 } else { 4 }),
                Scramble | Salvage => assert_eq!(points, 4 * (round - 1)),
                Assault => assert_eq!(points > 0, round >= 2),
                _ => unreachable!(),
            }
            assert_eq!(mission::result(state).is_some(), round == 12);
            duo.act(Host, Action::NextPhase);
            duo.assert_same();
        }
        assert!(duo.host.state().mission.finished());
        for peer in [&duo.host, &duo.guest] {
            assert_eq!(
                peer.save_file().checked_live_restore().unwrap(),
                *duo.host.state()
            );
        }
        assert_mission_saves(&duo, &dir);
    }
}

#[test]
fn session_mission_guest_restarts_during_mandatory_salvage_drop() {
    use PlayerId::{Guest, Host};
    let dir = TempDir::new("mission-restart");
    let mut host_cfg = config(Role::Host, "host", &dir);
    host_cfg.scripted = false;
    let (host, ticket) = start_host(host_cfg);
    let mut cfg = config(Role::Join(ticket), "guest", &dir);
    cfg.scripted = false;
    cfg.secret_key = Some(random_bytes());
    let mut duo = Duo::new(host, cfg.clone());
    mission_setup(&mut duo, Scenario::Salvage);
    mission_move(&mut duo, 1);
    mission_end_phase(&mut duo);
    duo.act(Host, Action::NextPhase);
    mission_move(&mut duo, 2);
    duo.act(Host, Action::Tow { ship: 1, cache: 0 });
    duo.act(Host, Action::Jettison { ship: 1 });
    let obligation = Some((Guest, 0, Pose::new(0, -80_000, 0), BaseSize::Small));
    let seq = duo.host.state().seq;
    assert_eq!(duo.guest.state().mission.dropping(), obligation);
    assert_mission_saves(&duo, &dir);

    // Gość wczytuje własny zapis w nowej sesji z tym samym kluczem endpointu.
    // Host pozostaje na stole. Brakująca wiadomość wymusza LogTail.
    duo.guest.set_online(false);
    duo.pump_until("rozłączenie podczas zrzutu", |h, g| {
        h.link_state() == LinkState::Offline && g.link_state() == LinkState::Offline
    });
    drop(duo.guest);
    duo.host.propose(Action::Chat {
        text: "zrzut po powrocie".into(),
    });
    assert_eq!(duo.host.state().seq, seq + 1);
    let bytes = std::fs::read(dir.file("guest.icesave")).unwrap();
    cfg.load = Some(SaveFile::from_bytes(&bytes).unwrap());
    cfg.auto_accept_snapshot = false;
    let mut duo = Duo::new(duo.host, cfg);
    duo.settle("wznowienie zrzutu");
    duo.agree_no_support();
    assert!(has_sync(&duo.gev, SyncKind::LogTail { entries: 1 }));
    assert_eq!(duo.guest.state().mission.dropping(), obligation);
    assert_eq!(
        rules::can_advance(duo.guest.state()),
        Err(rules::RuleError::PlaceCache)
    );
    let center = Point {
        x: 100_000,
        y: -80_000,
    };
    duo.act(Guest, Action::DropCache { center });
    assert_eq!(duo.host.state().seq, seq + 2);
    assert!(duo.host.state().mission.dropping().is_none());
    assert_eq!(duo.host.state().mission.satellites()[0], center);
    mission_end_phase(&mut duo);
    assert_mission_saves(&duo, &dir);
}

/// Rozstawienie, planowanie, aktywacja; kończy tuż przed `Engage` (host statek 1 ini 3, gość 2).
fn duel_to_engagement(duo: &mut Duo) {
    start_duel(duo, duelist(3, 4, 2), duelist(2, 2, 0), None);
}

fn start_duel(duo: &mut Duo, host: Squad, guest: Squad, system: Option<Action>) {
    use PlayerId::{Guest, Host};
    duo.act(
        Host,
        Action::SpawnSquad {
            player: Host,
            squad: host,
        },
    );
    duo.act(
        Guest,
        Action::SpawnSquad {
            player: Guest,
            squad: guest,
        },
    );
    let (h, g) = (1, 2);
    let pose = Pose::new(0, -160_000, 0);
    duo.act(Host, Action::SetPose { object: h, pose });
    let pose = Pose::new(0, 160_000, 180_000);
    duo.act(Guest, Action::SetPose { object: g, pose });
    duo.act(
        Host,
        Action::AddToken {
            ship: h,
            token: Token::Focus,
        },
    );
    let token = Token::Lock { target: g };
    duo.act(Host, Action::AddToken { ship: h, token });
    duo.act(Host, Action::NextPhase);
    for (who, ship) in [(Host, h), (Guest, g)] {
        duo.session(who).commit_dial(ship, Maneuver::straight(2));
        duo.settle("tarcza");
    }
    duo.roll(Host, RollSpec::FirstPlayer);
    duo.act(Host, Action::NextPhase);
    if let Some(action) = system {
        duo.act(Host, action);
    }
    duo.act(Host, Action::NextPhase);
    for (who, ship) in [(Guest, g), (Host, h)] {
        assert!(duo.session(who).reveal_dial(ship));
        duo.settle("odsłonięcie");
        let maneuver = Maneuver::straight(2);
        duo.act(who, Action::ExecuteManeuver { ship, maneuver });
    }
    duo.act(Host, Action::NextPhase);
}

/// `Engage`, rzut ataku, okno obrońcy, przerzut z namierzenia i skupienie: kości
/// [Hit, Crit, Crit, ...] i okno atakującego otwarte.
fn attack_to_modified(duo: &mut Duo) {
    use PlayerId::{Guest, Host};
    let weapon = Default::default();
    duo.act(
        Host,
        Action::Engage {
            ship: 1,
            target: 2,
            weapon,
        },
    );
    let count = rules::attack_dice(duo.host.state());
    assert_eq!(count, 4, "zasięg 1: 3 + 1 kość");
    duo.roll(Host, RollSpec::Attack { count });
    assert_eq!(duo.step(), AttackStep::DefenderModifiesAttack);
    duo.act(Guest, Action::EndDiceStep);
    assert_eq!(duo.step(), AttackStep::AttackerModifiesAttack);
    let source = ModSource::Token(Token::Lock { target: 2 });
    duo.roll(
        Host,
        RollSpec::ModReroll {
            source,
            dice: vec![1],
        },
    );
    duo.set_face(Host, 1, DieFace::Crit);
    duo.set_face(Host, 2, DieFace::Crit);
    duo.set_face(Host, 3, DieFace::Blank);
    duo.set_face(Host, 0, DieFace::Focus);
    let source = ModSource::Token(Token::Focus);
    duo.act(
        Host,
        Action::ModifyDice {
            source,
            dice: vec![],
        },
    );
    let (_, faces) = duo.window_faces();
    assert_eq!(&faces[..3], &[DieFace::Hit, DieFace::Crit, DieFace::Crit]);
}

/// Koniec okna atakującego, rzut obrony, obrażenia i zniszczenie.
fn attack_finish(duo: &mut Duo) {
    use PlayerId::{Guest, Host};
    duo.act(Host, Action::EndDiceStep);
    assert_eq!(duo.step(), AttackStep::RollDefense);
    let count = rules::defense_dice(duo.host.state());
    duo.roll(Guest, RollSpec::Defense { count });
    duo.act(Host, Action::EndDiceStep);
    assert_eq!(duo.step(), AttackStep::DefenderModifiesDefense);
    let (_, faces) = duo.window_faces();
    for die in 0..faces.len() as u8 {
        duo.set_face(Guest, die, DieFace::Blank);
    }
    duo.act(Guest, Action::EndDiceStep);
    assert_eq!(duo.step(), AttackStep::AttackerBeforeNeutralize);
    duo.act(Host, Action::EndDiceStep);
    assert_eq!(duo.step(), AttackStep::DefenderBeforeNeutralize);
    duo.act(Guest, Action::EndDiceStep);
    assert_eq!(duo.step(), AttackStep::AttackerAfterNeutralize);
    duo.act(Host, Action::EndDiceStep);
    assert_eq!(duo.step(), AttackStep::DefenderAfterNeutralize);
    let r = rules::outcome(duo.host.state()).expect("wynik");
    assert_eq!((r.hits, r.crits), (1, 2));
    let spec = RollSpec::Damage {
        ship: 2,
        hits: r.hits,
        crits: r.crits,
    };
    duo.roll(Guest, spec);
}

#[test]
fn session_full_attack_with_modification_and_damage_over_iroh() {
    let dir = TempDir::new("s12b");
    let (host, ticket) = start_host(config(Role::Host, "host", &dir));
    let mut duo = Duo::new(host, config(Role::Join(ticket), "guest", &dir));
    duel_to_engagement(&mut duo);
    attack_to_modified(&mut duo);
    attack_finish(&mut duo);
    duo.settle("koniec ataku");
    duo.assert_same();
    let st = duo.host.state();
    assert!(st.attack.is_none());
    assert!(st.ship(2).is_none(), "zniszczony statek zszedł ze stołu");
    for ev in [&duo.hev, &duo.gev] {
        let n = |f: fn(&Event) -> bool| count_events(ev, f);
        assert_eq!(n(|e| matches!(e, Event::DiceModified { .. })), 1);
        assert_eq!(n(|e| matches!(e, Event::DamageSuffered { .. })), 1);
        assert_eq!(n(|e| matches!(e, Event::ShipDestroyed { .. })), 1);
    }
    assert_disk_save(&dir.file("host.icesave"), &duo.host);
    assert_disk_save(&dir.file("guest.icesave"), &duo.guest);
}

#[test]
fn session_resumes_from_save_in_the_middle_of_an_attack() {
    let dir = TempDir::new("s12b2");
    let host_cfg = config(Role::Host, "host", &dir);
    let (host, ticket) = start_host(host_cfg.clone());
    let mut duo = Duo::new(host, config(Role::Join(ticket), "guest", &dir));
    duel_to_engagement(&mut duo);
    attack_to_modified(&mut duo);
    let (seq, hash) = (duo.host.state().seq, state_hash(duo.host.state()));
    let attack = duo.host.state().attack.clone();
    drop(duo);

    // Nowy proces hosta z autozapisu: atak w toku, okno atakującego otwarte; świeży gość.
    let bytes = std::fs::read(dir.file("host.icesave")).unwrap();
    let mut cfg = host_cfg;
    cfg.load = Some(SaveFile::from_bytes(&bytes).expect("autozapis"));
    let (host, ticket) = start_host(cfg);
    assert_eq!((host.state().seq, state_hash(host.state())), (seq, hash));
    assert_eq!(host.state().attack, attack);
    let mut duo = Duo::new(host, config(Role::Join(ticket), "guest", &dir));
    duo.settle("po wznowieniu");
    duo.assert_same();
    assert_eq!(duo.step(), AttackStep::AttackerModifiesAttack);

    attack_finish(&mut duo);
    duo.settle("koniec ataku");
    duo.assert_same();
    let st = duo.host.state();
    assert!(st.attack.is_none() && st.ship(2).is_none());
}

#[test]
fn failed_condition_save_keeps_the_choice_open() {
    use icewing_core::ability::Mode;
    use icewing_core::rules::ability::{AbilityRef, Frame, Wait};
    use icewing_core::rules::cards::SpecialId;
    use icewing_core::signal::CardSlot;
    let dir = TempDir::new("condition");
    let (mut host, _) = start_host(config(Role::Host, "host", &dir));
    let player = PlayerId::Host;
    host.state.abilities.runs.push(Frame {
        src: AbilityRef {
            ship: 1,
            card: CardSlot::Pilot,
            ability: 0,
        },
        owner: player,
        root: true,
        mode: Mode::May,
        ctx: Default::default(),
        targets: vec![],
        started: true,
        cost: vec![],
        steps: vec![],
        pc: 0,
        each: vec![],
        wait: Some((
            player,
            Wait::Special {
                id: SpecialId::ZamWesellSecretCondition,
                ship: 1,
                data: 0,
            },
        )),
    });
    let before = state_hash(host.state());
    // Zwykły plik w miejscu katalogu gwarantuje błąd również z prawami administratora.
    let blocker = dir.file("blocker");
    std::fs::write(&blocker, []).unwrap();
    host.secrets_path = Some(blocker.join("host.icesecret"));
    assert!(!host.commit_condition("youshouldthankme"));
    assert!(host.secrets().conditions.is_empty());
    assert_eq!(state_hash(host.state()), before);
    assert!(
        host.poll_timeout(Duration::ZERO)
            .iter()
            .any(|e| matches!(e,SessionEvent::Error(msg) if msg.contains("blocker")))
    );
}

#[test]
fn session_guest_rejoins_during_detonation_then_resolves_combat_and_game() {
    use PlayerId::{Guest, Host};
    use icewing_core::ability::{
        AbilitySpec, CardProgram, Cost, Ev, ExtraCard, ExtraKind, Mode, Num, PhaseAt, ShipRef,
        Step, Subject, When,
    };
    use icewing_core::geometry::device::DeviceKind::ProtonBomb;
    use icewing_core::signal::CardSlot;
    let dir = TempDir::new("device-restart");
    let (host, ticket) = start_host(config(Role::Host, "host", &dir));
    let mut cfg = config(Role::Join(ticket), "guest", &dir);
    cfg.secret_key = Some(random_bytes());
    let mut duo = Duo::new(host, cfg.clone());
    let mut carrier = duelist(3, 4, 2);
    carrier.ships[0].charges = 1;
    let launch = AbilitySpec {
        label: "Launch".into(),
        when: When::Phase(Phase::System, PhaseAt::During),
        mode: Mode::May,
        limit: Default::default(),
        cond: Default::default(),
        targets: vec![],
        cost: vec![Cost::Charge(1)],
        steps: vec![Step::Launch {
            kind: ProtonBomb,
            speed: 5,
        }],
    };
    let detonate = AbilitySpec {
        label: "Detonate".into(),
        when: When::Event(Ev::Detonated, Subject::This),
        mode: Mode::Must,
        cost: vec![],
        steps: vec![Step::Damage {
            who: ShipRef::This,
            hits: Num::N(0),
            crits: Num::N(1),
        }],
        ..launch.clone()
    };
    carrier.ships[0].program.abilities.push(launch);
    carrier.extras.push(ExtraCard {
        xws: ProtonBomb.xws().into(),
        name: ProtonBomb.name().into(),
        kind: ExtraKind::Device,
        program: CardProgram {
            abilities: vec![detonate],
            passives: vec![],
        },
    });
    let click = Action::UseCardAbility {
        ship: 1,
        card: CardSlot::Pilot,
        ability: 0,
    };
    start_duel(&mut duo, carrier, duelist(2, 2, 1), Some(click));
    assert_eq!(duo.host.state().phase, Phase::Activation);
    let waiting = duo
        .host
        .state()
        .abilities
        .waiting()
        .expect("pierwsza ofiara");
    assert_mission_saves(&duo, &dir);
    duo.guest.set_online(false);
    duo.pump_until("rozłączenie podczas detonacji", |h, g| {
        h.link_state() == LinkState::Offline && g.link_state() == LinkState::Offline
    });
    drop(duo.guest);
    duo.host.propose(Action::Chat {
        text: "wracamy do detonacji".into(),
    });
    cfg.load =
        Some(SaveFile::from_bytes(&std::fs::read(dir.file("guest.icesave")).unwrap()).unwrap());
    cfg.auto_accept_snapshot = false;
    let mut duo = Duo::new(duo.host, cfg);
    duo.settle("wznowienie detonacji");
    assert!(has_sync(&duo.gev, SyncKind::LogTail { entries: 1 }));
    assert_eq!(duo.guest.state().abilities.waiting(), Some(waiting));
    for _ in 0..2 {
        let (ship, player) = duo.host.state().abilities.waiting().unwrap();
        duo.roll(
            player,
            RollSpec::Damage {
                ship,
                hits: 0,
                crits: 1,
            },
        );
    }
    assert!(duo.host.state().devices.tokens.is_empty());
    assert_eq!(
        duo.host.state().ship(1).unwrap().counter(Counter::Shields),
        1
    );
    assert_eq!(
        duo.host.state().ship(2).unwrap().counter(Counter::Shields),
        0
    );
    duo.act(Host, Action::NextPhase);
    attack_to_modified(&mut duo);
    attack_finish(&mut duo);
    duo.act(Guest, Action::NextPhase);
    assert_eq!(
        mission::result(duo.host.state()),
        Some(ResultOfGame::Won(Host))
    );
    duo.act(Host, Action::NextPhase);
    assert!(duo.host.state().mission.finished());
    assert_mission_saves(&duo, &dir);
}

#[cfg(test)]
mod manual_tests {
    use super::*;
    use ManualCommand::*;
    use PlayerId::{Guest, Host};
    use icewing_core::manual::{ManualOp, ManualRow};

    fn focus(ship: ObjectId, delta: i16) -> ManualOp {
        ManualOp::ChangeToken {
            ship,
            token: Token::Focus,
            delta,
        }
    }

    fn send(duo: &mut Duo, who: PlayerId, command: ManualCommand) {
        duo.session(who)
            .manual_command(command)
            .unwrap_or_else(|e| panic!("{who:?} {command:?}: {e}"));
        duo.pump_until("wspólny szkic", |h, g| {
            settled(h, g) && !h.manual_pending() && !g.manual_pending() && h.manual() == g.manual()
        });
        for s in [&mut duo.host, &mut duo.guest] {
            assert_eq!(s.manual_error(), None, "{who:?} {command:?}");
        }
    }

    fn approved(duo: &mut Duo, first: PlayerId) {
        let before = duo.host.state().clone();
        send(duo, first, Accept);
        assert!(duo.guest.manual().unwrap().accepted[usize::from(first.index())]);
        assert_eq!(&before, duo.host.state());
        assert!(duo.session(first).manual_command(Accept).is_err());
        send(duo, first.opponent(), Accept);
        assert!(duo.host.manual().is_none());
        assert_eq!(duo.host.state().seq, before.seq + 1);
        for s in [&duo.host, &duo.guest] {
            s.state().validate().unwrap();
            assert_eq!(s.state(), &s.save_file().checked_live_restore().unwrap());
        }
    }

    #[test]
    fn manual_p2p_shared_changes_chat_and_reversal() {
        let dir = TempDir::new("manual-p2p");
        let mut duo = live_duo(&dir);
        assert!(duo.host.manual_command(Start).is_err());
        mission_setup(&mut duo, Scenario::ChanceEngagement);
        let before = duo.host.state().clone();
        send(&mut duo, Host, Start);
        assert!(duo.guest.manual_command(Push(focus(1, 1))).is_err());
        send(&mut duo, Host, Push(focus(2, 1)));
        send(&mut duo, Guest, Request);
        assert!(duo.host.manual().unwrap().requested);
        send(&mut duo, Host, Pass);
        send(
            &mut duo,
            Guest,
            Push(ManualOp::MoveByTemplate {
                ship: 1,
                movement: Maneuver::straight(1).into(),
            }),
        );
        let view = &duo.host.manual().unwrap().preview;
        assert_eq!(view.ship(2).unwrap().token_count(Token::Focus), 1);
        assert_eq!(view.ship(1).unwrap().pose, before.ship(1).unwrap().pose);
        assert_eq!(&before, duo.host.state());
        assert_eq!(&before, duo.guest.state());
        assert_mission_saves(&duo, &dir);
        send(&mut duo, Guest, Review);
        assert!(!duo.host.manual().unwrap().accepted.contains(&true));
        send(&mut duo, Guest, Accept);
        send(&mut duo, Host, Back);
        assert_eq!(duo.guest.manual().unwrap().accepted, [false; 2]);
        send(&mut duo, Guest, Replace(0, focus(2, 2)));
        let d = duo.host.manual().unwrap();
        assert_eq!(d.rows[0].player, Host);
        assert_eq!(d.edited_by[0], Guest);
        send(&mut duo, Guest, Review);
        assert_eq!(
            duo.host.manual().unwrap().preview.ship(1).unwrap().pose,
            before.ship(1).unwrap().pose
        );
        send(&mut duo, Host, Accept);
        duo.act(
            Guest,
            Action::Chat {
                text: "ready".into(),
            },
        );
        assert_eq!(duo.host.manual().unwrap().accepted, [true, false]);
        send(&mut duo, Guest, Accept);
        let seq = duo.host.state().seq;
        assert_eq!(seq, before.seq + 2);
        assert_eq!(
            duo.host.state().ship(2).unwrap().token_count(Token::Focus),
            2
        );
        assert_ne!(
            duo.host.state().ship(1).unwrap().pose,
            before.ship(1).unwrap().pose
        );
        assert!(matches!(
            duo.host.log().last().unwrap().action,
            Action::ManualBatch { .. }
        ));
        assert_mission_saves(&duo, &dir);
        reject(&mut duo, Host, Action::Undo);
        reject(&mut duo, Guest, Action::Undo);
        duo.act(
            Host,
            Action::Chat {
                text: "revert".into(),
            },
        );
        send(&mut duo, Guest, Revert(seq));
        assert_eq!(duo.host.manual().unwrap().preview.ships, before.ships);
        approved(&mut duo, Guest);
        let mut expected = before;
        expected.seq += 4;
        expected.chat.clone_from(&duo.host.state().chat);
        assert_eq!(duo.host.state(), &expected);
        assert_mission_saves(&duo, &dir);
    }

    #[test]
    fn manual_placement_edit_history_and_closed_phase_cycle() {
        let dir = TempDir::new("manual-placement");
        let mut duo = live_duo(&dir);
        mission_deploy(&mut duo, Scenario::ChanceEngagement);
        duo.host.propose(Action::NextPhase);
        duo.pump_until("host ready", |_, g| g.phase_ready(Host));
        let before = duo.host.state().clone();
        let seq = before.seq;
        send(&mut duo, Guest, Start);
        assert!(!duo.host.phase_ready(Host));
        let pose = Pose::new(1_000, -400_000, 90_000);
        send(&mut duo, Guest, Drag(Some((1, pose))));
        assert_eq!(duo.host.manual().unwrap().drag, Some((1, pose)));
        send(&mut duo, Guest, Pass);
        assert!(duo.guest.manual().unwrap().drag.is_none());
        send(&mut duo, Host, Drag(Some((1, pose))));
        send(&mut duo, Host, Push(ManualOp::SetPose { ship: 1, pose }));
        assert_eq!(
            duo.guest.manual().unwrap().preview.ship(1).unwrap().pose,
            pose
        );
        assert!(duo.guest.manual().unwrap().drag.is_none());
        send(&mut duo, Host, Push(focus(1, 1)));
        send(&mut duo, Host, Push(focus(1, -1)));
        send(&mut duo, Host, Remove(1));
        assert_eq!(duo.guest.manual().unwrap().issue.as_ref().unwrap().0, 1);
        assert!(duo.host.manual_command(Review).is_err());
        send(&mut duo, Host, Undo);
        send(&mut duo, Host, Redo);
        send(&mut duo, Host, Undo);
        send(&mut duo, Host, Move(2, 1));
        assert!(duo.guest.manual().unwrap().issue.is_some());
        send(&mut duo, Host, Undo);
        send(&mut duo, Host, Review);
        send(&mut duo, Host, Accept);
        send(&mut duo, Guest, Discard);
        duo.host.on_frame(Frame::PhaseReady {
            seq,
            cycle: [0; 16],
        });
        assert!(!duo.host.phase_ready(Guest));
        assert_eq!(duo.host.state(), &before);
        duo.act(Guest, Action::NextPhase);
        assert_eq!(duo.host.state().phase, Phase::Planning);
        assert_mission_saves(&duo, &dir);
    }

    #[test]
    fn manual_rejects_bypass_and_discards_drafts_on_disconnect() {
        let dir = TempDir::new("manual-block");
        let mut duo = live_duo(&dir);
        mission_setup(&mut duo, Scenario::ChanceEngagement);
        let before = duo.host.state().clone();
        let action = Action::ManualBatch {
            rows: vec![ManualRow {
                player: Guest,
                op: focus(1, 1),
            }],
        };
        reject(&mut duo, Host, action.clone());
        reject(&mut duo, Guest, action.clone());
        duo.host.on_frame(Frame::Propose {
            pid: 1,
            action: action.clone(),
        });
        assert_eq!(duo.host.state(), &before);
        send(&mut duo, Guest, Start);
        reject(&mut duo, Host, Action::NextPhase);
        reject(&mut duo, Guest, Action::Undo);
        send(&mut duo, Guest, Push(focus(1, 1)));
        send(&mut duo, Guest, Review);
        send(&mut duo, Guest, Accept);
        duo.guest.set_online(false);
        duo.pump_until("rozłączenie", |h, g| !h.is_live() && !g.is_live());
        assert!(duo.host.manual().is_none() && duo.guest.manual().is_none());
        duo.guest.set_online(true);
        duo.settle("wznowienie bez zgody");
        assert_eq!(duo.host.state(), &before);
        assert!(duo.host.manual_command(Accept).is_err());
        let (entry, _) = execute(&mut before.clone(), Guest, action).unwrap();
        duo.guest.on_frame(Frame::Commit { entry, ack: None });
        assert_eq!(duo.guest.link_state(), LinkState::Offline);
        assert_eq!(duo.guest.state(), &before);
    }

    #[test]
    fn manual_unknown_tail_or_snapshot_requires_an_explicit_decision() {
        for snapshot in [false, true] {
            let dir = TempDir::new("manual-resync");
            let mut duo = live_duo(&dir);
            mission_setup(&mut duo, Scenario::ChanceEngagement);
            let before = duo.guest.state().clone();
            let action = Action::ManualBatch {
                rows: vec![ManualRow {
                    player: Host,
                    op: focus(2, 1),
                }],
            };
            let (entry, _) = execute(&mut before.clone(), Host, action).unwrap();
            let mut save = duo.host.save_file();
            save.log_since_snapshot.push(entry.clone());
            assert!(save.checked_live_restore().is_ok());
            duo.guest.link = Link::Syncing { conn: 1 };
            if snapshot {
                duo.guest.guest_snapshot(&save.to_bytes(), 0);
            } else {
                duo.guest.guest_tail(entry.seq, vec![entry.clone()], 0);
            }
            assert_eq!(duo.guest.manual_history_offer(), vec![&entry]);
            assert_eq!(duo.guest.state(), &before);
            duo.guest.decline_snapshot();
            assert_eq!(duo.guest.state(), &before);
            assert_disk_save(&dir.file("guest.icesave"), &duo.guest);
        }
    }

    fn local_board(dir: &TempDir) -> Duo {
        let cfg = config(Role::Host, "host", dir);
        let (host, mut guest) = Session::local_pair(cfg, "guest", None).unwrap();
        guest.save_path = Some(dir.file("guest.icesave"));
        let mut duo = Duo {
            host,
            guest,
            hev: vec![],
            gev: vec![],
        };
        duo.settle("local pair");
        mission_setup(&mut duo, Scenario::ChanceEngagement);
        duo
    }

    #[test]
    fn manual_racing_open_and_votes_cannot_reuse_old_review() {
        let dir = TempDir::new("manual-race");
        let mut duo = local_board(&dir);
        let before = duo.host.state().clone();
        duo.host.set_scripted(true);
        assert!(duo.host.manual_command(Start).is_err());
        duo.host.set_scripted(false);
        duo.host.manual_command(Start).unwrap();
        duo.guest.manual_command(Start).unwrap();
        duo.pump_until("one editor", |h, g| {
            h.manual() == g.manual() && !h.manual_pending() && !g.manual_pending()
        });
        assert_eq!(duo.guest.manual().unwrap().editor, Host);
        assert!(duo.guest.manual_error().is_some());
        send(&mut duo, Host, Push(focus(2, 1)));
        send(&mut duo, Host, Review);
        duo.guest.manual_command(Accept).unwrap();
        let old_vote = duo.host.net.try_recv().unwrap();
        assert!(matches!(old_vote, NetEvent::Frame(Frame::Manual(_))));
        duo.host.on_net(old_vote.clone());
        duo.guest.poll();
        assert_eq!(duo.guest.manual().unwrap().accepted, [false, true]);
        send(&mut duo, Guest, Back);
        send(&mut duo, Host, Review);
        duo.host.on_net(old_vote);
        duo.guest.poll();
        assert_eq!(duo.host.manual().unwrap().accepted, [false; 2]);
        duo.host.manual_command(Accept).unwrap();
        duo.guest.manual_command(Accept).unwrap();
        duo.pump_until("two votes", |h, g| {
            settled(h, g) && h.manual().is_none() && g.manual().is_none()
        });
        assert_eq!(duo.host.state().seq, before.seq + 1);
        assert_mission_saves(&duo, &dir);
        // A replay of this seq with the old hash and changed operation
        // metadata is not an idempotent retry.
        let mut spoof = duo.host.log().last().unwrap().clone();
        let Action::ManualBatch { rows } = &mut spoof.action else {
            panic!()
        };
        rows[0].player = Guest;
        duo.guest.guest_commit(spoof, None);
        assert_eq!(duo.guest.link_state(), LinkState::Offline);
        assert_eq!(duo.guest.state(), duo.host.state());
    }

    #[test]
    fn manual_corrupt_tail_does_not_apply_its_valid_prefix() {
        let dir = TempDir::new("manual-tail-atomicity");
        let mut duo = local_board(&dir);
        let before = duo.guest.state().clone();
        let mut next = before.clone();
        let (first, _) = execute(&mut next, Host, Action::Chat { text: "ok".into() }).unwrap();
        let (mut second, _) = execute(
            &mut next,
            Host,
            Action::ManualBatch {
                rows: vec![ManualRow {
                    player: Host,
                    op: focus(1, 1),
                }],
            },
        )
        .unwrap();
        second.hash_after[0] ^= 1;
        duo.guest.link = Link::Syncing { conn: 1 };
        duo.guest.guest_tail(first.seq, vec![first, second], 0);
        assert_eq!(duo.guest.link_state(), LinkState::Offline);
        assert_eq!(duo.guest.state(), &before);
        assert_disk_save(&dir.file("guest.icesave"), &duo.guest);
    }

    #[test]
    fn manual_device_placement_waits_for_peer_and_leaves_no_draft_in_saves() {
        use icewing_core::geometry::device::DeviceKind;
        let dir = TempDir::new("manual-device");
        let mut duo = local_board(&dir);
        send(&mut duo, Host, Start);
        let before = duo.host.state().clone();
        let id = icewing_core::manual::next_device_id(&before).unwrap();
        let pose = Pose::new(-20000, 20000, 30000);
        let op = ManualOp::AddDevice {
            id,
            ship: 2,
            kind: DeviceKind::LooseCargo,
            pose,
        };
        duo.host.manual_command(Push(op)).unwrap();
        assert!(duo.host.manual_pending());
        assert!(duo.host.manual().unwrap().rows.is_empty());
        assert!(duo.guest.manual().unwrap().rows.is_empty());
        assert!(duo.host.manual_command(Review).is_err());
        duo.pump_until("device received", |h, g| {
            !h.manual_pending() && h.manual() == g.manual()
        });
        let d = duo.guest.manual().unwrap();
        assert_eq!(
            d.preview
                .devices
                .tokens
                .iter()
                .find(|t| t.id == id)
                .unwrap()
                .pose,
            pose
        );
        assert_eq!(duo.guest.state(), &before);
        assert_mission_saves(&duo, &dir);
        send(&mut duo, Host, Review);
        approved(&mut duo, Guest);
        let seq = duo.host.state().seq;
        send(&mut duo, Host, Revert(seq));
        approved(&mut duo, Host);
        assert_eq!(duo.guest.state().devices, before.devices);
        assert_mission_saves(&duo, &dir);
    }

    #[test]
    fn manual_interrupted_commit_restores_once_with_the_exact_receipt() {
        let dir = TempDir::new("manual-receipt");
        let mut duo = local_board(&dir);
        send(&mut duo, Guest, Start);
        send(&mut duo, Guest, Push(focus(1, 1)));
        send(&mut duo, Guest, Review);
        send(&mut duo, Guest, Accept);
        let before = duo.guest.state().clone();
        duo.host.manual_command(Accept).unwrap();
        let entry = loop {
            match duo
                .guest
                .net
                .try_recv()
                .expect("second approval then commit")
            {
                NetEvent::Frame(Frame::Commit { entry, .. }) => break entry,
                event => duo.guest.on_net(event),
            }
        };
        assert_eq!(duo.guest.state(), &before);
        // Lose the Commit frame after both votes. Read the persisted receipt,
        // never requeue the old command, and accept just that entry.
        duo.guest.manual = manual::Exchange::default();
        duo.guest.restore_manual_receipt();
        duo.guest.link = Link::Syncing { conn: 1 };
        duo.guest.guest_tail(entry.seq, vec![entry.clone()], 0);
        assert!(duo.guest.is_live());
        assert!(duo.guest.manual().is_none());
        duo.guest.guest_commit(entry, None);
        assert_eq!(duo.guest.state().seq, before.seq + 1);
        assert_mission_saves(&duo, &dir);
    }

    #[test]
    fn manual_crosses_round_boundary_and_recovers_both_private_dials() {
        let dir = TempDir::new("manual-round");
        let mut duo = local_board(&dir);
        duo.run(&[
            step(Host, Act::Dial(1, Maneuver::straight(1)), true),
            step(Guest, Act::Dial(2, Maneuver::straight(3)), true),
        ]);
        duo.act(Host, Action::NextPhase);
        duo.act(Guest, Action::NextPhase);
        assert_eq!(duo.host.state().phase, Phase::Activation);
        let mut before = duo.host.state().clone();
        send(&mut duo, Host, Start);
        send(&mut duo, Host, Push(focus(2, 1)));
        send(
            &mut duo,
            Host,
            Push(ManualOp::MoveByTemplate {
                ship: 1,
                movement: Maneuver::straight(1).into(),
            }),
        );
        send(&mut duo, Host, Pass);
        for _ in 0..3 {
            send(&mut duo, Guest, Push(ManualOp::AdvancePhase));
        }
        send(&mut duo, Guest, Review);
        send(&mut duo, Host, Accept);
        duo.guest.pause_clock(true);
        duo.pump_until("pause during review", |h, g| {
            h.clock_paused() && g.clock_paused()
        });
        let remaining = duo.host.match_time_left();
        assert_eq!(duo.guest.manual().unwrap().accepted, [true, false]);
        send(&mut duo, Guest, Accept);
        let st = duo.host.state();
        assert_eq!((st.phase, st.round), (Phase::Planning, 2));
        assert_eq!(st.ship(2).unwrap().token_count(Token::Focus), 1);
        assert!(st.dials.is_empty());
        let seq = st.seq;
        send(&mut duo, Guest, Revert(seq));
        approved(&mut duo, Guest);
        assert_eq!(duo.host.match_time_left(), remaining);
        duo.host.pause_clock(false);
        duo.pump_until("resume after reversal", |h, g| {
            !h.clock_paused() && !g.clock_paused()
        });
        before.seq += 2;
        assert_eq!(&before, duo.host.state());
        for (s, id) in [(&duo.host, 1), (&duo.guest, 2)] {
            assert!(s.secrets().reveal_dial(s.state(), id).is_some());
        }
        duo.run(&[step(Guest, Act::Reveal(2), true)]);
        assert!(duo.guest.state().dials[&2].revealed.is_some());
        assert_mission_saves(&duo, &dir);
    }
}
