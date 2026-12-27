//! cargo test -p icewing-cli --test device_resume
//! Każda część próby uruchamia dwa nowe procesy. Wznowienie korzysta tylko
//! z kluczy, zapisów i sekretów każdego gracza, bez paczki i bez relay.
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use icewing_core::geometry::device::Placement;
use icewing_core::rules::devices::DevicePrompt;
use icewing_core::signal::CardSlot;
use icewing_core::state::{AttackStep, Counter, Phase, Token};
use icewing_core::{GameState, PlayerId, SaveFile, state_hash};

struct Match {
    dir: PathBuf,
    squad: &'static str,
    last: Option<SaveFile>,
}

impl Drop for Match {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Match {
    fn new() -> Self {
        let id = u64::from_le_bytes(icewing_net::random_bytes());
        let dir = std::env::temp_dir().join(format!("icewing-resume-{id}"));
        fs::create_dir(&dir).unwrap();
        Self {
            dir,
            last: None,
            squad: include_str!("fixtures/device-carrier.ron"),
        }
    }

    fn peer(&self, role: &str, args: &[&str], steps: &str, seq: u64) -> Child {
        let script = format!("{role}.ron");
        let save = format!("{role}.icesave");
        let mut start = String::new();
        if self.last.is_none() && role == "host" {
            let squad = self.squad;
            start = format!(
                "Act(SpawnSquad(player: Host, squad: {squad})),
                 Act(SetPose(object: 1, pose: (x: 0, y: 0, heading: 0))),"
            );
        }
        fs::write(
            self.dir.join(&script),
            format!("[{start}{steps} WaitSeq({seq})]"),
        )
        .unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_icewing-cli"));
        cmd.current_dir(&self.dir)
            // Oba procesy działają jednocześnie, więc ich potoki muszą
            // pomieścić wynik bez czytania logów na bieżąco.
            .env_remove("RUST_LOG")
            .args(args)
            .arg("--quiet")
            .args([
                "--bind",
                "127.0.0.1:0",
                "--no-relay",
                "--no-pack",
                "--offline",
            ])
            .args(["--timeout", "20", "--linger-ms", "250"])
            .args(["--script", &script, "--save", &save])
            .arg("--key")
            .arg(format!("{role}.key"))
            .arg("--data-dir")
            .arg(format!("{role}-data"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if self.last.is_some() {
            cmd.args(["--load", &save]);
        }
        cmd.spawn().unwrap()
    }

    fn run(&mut self, seq: u64, host: &str, guest: &str) -> GameState {
        let file = format!("ticket-{seq}");
        let mut h = self.peer("host", &["host", "--ticket-file", &file], host, seq);
        let deadline = Instant::now() + Duration::from_secs(20);
        let ticket = loop {
            if let Ok(t) = fs::read_to_string(self.dir.join(&file))
                && !t.is_empty()
            {
                break t;
            }
            if h.try_wait().unwrap().is_some() || Instant::now() >= deadline {
                let _ = h.kill();
                panic!("brak ticketu: {:?}", h.wait_with_output().unwrap());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let g = self.peer("guest", &["join", &ticket], guest, seq);
        let host = h.wait_with_output().unwrap();
        let guest = g.wait_with_output().unwrap();
        assert!(
            host.status.success() && guest.status.success(),
            "seq={seq}: {host:?} {guest:?}"
        );
        let read = |name| {
            let bytes = fs::read(self.dir.join(name)).unwrap();
            SaveFile::from_bytes(&bytes).unwrap()
        };
        let save = read("host.icesave");
        // Zegary odmierzają milisekundy lokalnie pomiędzy synchronizacjami.
        let guest_save = read("guest.icesave");
        assert_eq!(save.snapshot, guest_save.snapshot);
        assert_eq!(save.log_since_snapshot, guest_save.log_since_snapshot);
        assert_eq!(save.data_hash, guest_save.data_hash);
        assert_eq!(
            save.checked_restore().unwrap(),
            guest_save.checked_restore().unwrap()
        );
        if let Some(old) = &self.last {
            assert_eq!(save.snapshot, old.snapshot);
            assert!(save.log_since_snapshot.starts_with(&old.log_since_snapshot));
        }
        let state = save.checked_restore().unwrap();
        assert_eq!(state.seq, seq);
        let hash: String = state_hash(&state)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let expected = format!("seq={seq} hash={hash}");
        for out in [host, guest] {
            let log = String::from_utf8(out.stdout).unwrap();
            assert_eq!(log.lines().last(), Some(expected.as_str()), "{log}");
        }
        self.last = Some(save);
        state
    }
}

#[test]
fn restart_before_second_template_and_bomb_order() {
    let mut game = Match::new();
    let first = game.run(
        4,
        "Act(SetPhase(phase: System, round: 1)),
         UseCard(ship: 1, card: Upgrade(0), ability: 0),",
        "",
    );
    let c = first.devices.choice.unwrap();
    assert_eq!(c.owner, PlayerId::Host);
    assert_eq!(
        c.prompt,
        DevicePrompt::Second {
            ship: 1,
            template: Placement::straight(2, false),
            card: CardSlot::Upgrade(0),
        }
    );
    assert_eq!(first.devices.tokens.len(), 1);
    let both = game.run(
        8,
        "Act(ResolveDevice(target: 1)), Act(NextPhase), Act(Pass(ship: 1)), Act(NextPhase),",
        "",
    );
    assert_eq!(both.ship(1).unwrap().counter(Counter::UpgradeCharges(0)), 2);
    let c = both.devices.choice.unwrap();
    assert_eq!(c.prompt, DevicePrompt::Order);
    assert_eq!(c.targets, [2, 3]);
    assert!(both.devices.tokens[1].pose.y < both.devices.tokens[0].pose.y);
    let end = game.run(
        17,
        "Act(ResolveDevice(target: 3)), AbilityRoll(color: Red, count: 1),
         Act(ResolveDevice(target: 2)), AbilityRoll(color: Red, count: 1), Act(NextPhase),",
        "",
    );
    assert_eq!(end.phase, Phase::Engagement);
    assert!(end.devices.tokens.is_empty());
    assert!(end.devices.choice.is_none());
}

#[test]
fn restart_before_mine_target_then_order_and_guest_rolls() {
    let mut game = Match::new();
    let dropped = game.run(
        6,
        "WaitSeq(4), Act(SetPhase(phase: System, round: 1)),
         UseCard(ship: 1, card: Upgrade(1), ability: 0),",
        r#"WaitSeq(2),
           Act(SpawnTestShip(owner: Guest, size: Small, pose: (x: -22000, y: -80000, heading: 0), name: "B")),
           Act(SpawnTestShip(owner: Guest, size: Small, pose: (x: 22000, y: -80000, heading: 0), name: "C")),"#,
    );
    let c = dropped.devices.choice.unwrap();
    assert_eq!(c.prompt, DevicePrompt::Mine(4));
    assert_eq!(c.owner, PlayerId::Host);
    assert_eq!(c.targets, [2, 3]);
    let guest_save = game.dir.join("guest.icesave");
    let before_choice = fs::read(&guest_save).unwrap();
    let chosen = game.run(
        9,
        "Act(ResolveDevice(target: 2)), Act(Undo), Act(ResolveDevice(target: 3)),",
        "",
    );
    let c = chosen.devices.choice.unwrap();
    assert_eq!(c.prompt, DevicePrompt::Order);
    assert_eq!(c.owner, PlayerId::Host);
    assert_eq!(c.targets, [4, 5, 6]);
    // U gościa zachował się wcześniejszy zapis. Przed pierwszym rzutem
    // musi odebrać od hosta wybór ofiary, cofnięcie i poprawiony wybór.
    fs::write(guest_save, before_choice).unwrap();
    let end = game.run(
        21,
        "Act(ResolveDevice(target: 4)), WaitSeq(13),
         Act(ResolveDevice(target: 6)), WaitSeq(17), Act(ResolveDevice(target: 5)),",
        "WaitAbility(Some(Guest)), AbilityRoll(color: Red, count: 2),
         WaitAbility(Some(Guest)), AbilityRoll(color: Red, count: 2),
         WaitAbility(Some(Guest)), AbilityRoll(color: Red, count: 2),",
    );
    assert!(end.devices.tokens.is_empty());
    assert!(end.devices.choice.is_none());
    assert_eq!(end.abilities.waiting(), None);
    assert_eq!(end.ship(2).unwrap().token_count(Token::Stress), 1);
    assert_eq!(end.ship(3).unwrap().token_count(Token::Stress), 2);
}

#[test]
fn restart_before_a_draw_from_multiple_facedown_cards() {
    let mut game = Match::new();
    let pending = game.run(
        6,
        "Damage(ship: 1, hits: 4, crits: 0), UseCard(ship: 1, card: Upgrade(3), ability: 0),",
        "",
    );
    assert_eq!(pending.ship(1).unwrap().damage.len(), 2);
    assert_eq!(pending.abilities.waiting(), Some((1, PlayerId::Host)));
    let repaired = game.run(9, "Index(n: 2),", "");
    assert_eq!(repaired.ship(1).unwrap().damage.len(), 1);
    assert_eq!(repaired.ship(1).unwrap().token_count(Token::Focus), 1);
    assert_eq!(repaired.abilities.waiting(), None);
}

fn guest_at(y: i32) -> String {
    let squad = include_str!("fixtures/device-carrier.ron");
    format!(
        "WaitSeq(2), Act(SpawnSquad(player: Guest, squad: {squad})),
        Act(SetPose(object: 2, pose: (x: 0, y: {y}, heading: 180000))),"
    )
}

#[test]
fn restart_at_the_swarm_owners_choice_after_the_opponents_move() {
    let mut game = Match::new();
    // W aktywacji ostatni musi być statek wpadający w rój. Wyższa
    // inicjatywa gościa daje tę kolejność niezależnie od rzutu.
    let guest = guest_at(240700).replace("initiative: 1,", "initiative: 2,");
    let pending = game.run(
        20,
        r#"WaitSeq(4), Act(SetPhase(phase: Engagement, round: 1)),
        UseCard(ship: 1, card: Upgrade(2), ability: 0), WaitSeq(7), Act(Pass(ship: 1)),
        Act(NextPhase), Act(NextPhase), Dial(ship: 1, code: "s1"), WaitSeq(12),
        FirstPlayer, Act(NextPhase), Act(NextPhase), Act(Pass(ship: 1)),"#,
        &format!(
            r#"{guest}
        WaitSeq(6), Act(Pass(ship: 2)), WaitSeq(11), Dial(ship: 2, code: "s1"),
        WaitSeq(18), Reveal(ship: 2), Move(ship: 2, code: "s1"),"#
        ),
    );
    assert_eq!(pending.abilities.waiting(), Some((2, PlayerId::Host)));
    let aligned = game.run(
        23,
        "AbilityInput(Option(0)), Act(Undo), AbilityInput(Option(1)),",
        "",
    );
    assert_eq!(aligned.devices.remote(3).unwrap().pose.y, 201400);
    assert_eq!(aligned.abilities.waiting(), None);
}

#[test]
fn restart_after_declaring_an_attack_from_a_remote() {
    let mut game = Match::new();
    let declared = game.run(
        11,
        "WaitSeq(4), Act(SetPhase(phase: System, round: 1)),
        UseCard(ship: 1, card: Upgrade(4), ability: 0), Act(NextPhase),
        Act(Pass(ship: 1)), WaitSeq(9), Act(NextPhase), Act(Engage(ship: 3, target: 2)),",
        &format!("{} WaitSeq(8), Act(Pass(ship: 2)),", guest_at(-200000)),
    );
    assert_eq!(declared.devices.remote(3).unwrap().charges, 1);
    assert_eq!(declared.attack.as_ref().unwrap().attacker, 3);
    let rolled = game.run(14, "AttackRoll,", "");
    let attack = rolled.attack.as_ref().unwrap();
    assert_eq!(attack.step, AttackStep::DefenderModifiesAttack);
    let red = attack.attack_roll.unwrap();
    assert_eq!(attack.rolled_dice[0], 3);
    let passed = game.run(15, "", "Act(EndDiceStep),");
    assert_eq!(
        passed.attack.unwrap().step,
        AttackStep::AttackerModifiesAttack
    );
    let defense = game.run(19, "Act(EndDiceStep),", "WaitSeq(16), DefenseRoll,");
    let attack = defense.attack.as_ref().unwrap();
    assert_eq!(attack.step, AttackStep::AttackerModifiesDefense);
    let green = attack.defense_roll.unwrap();
    let resumed = game.run(20, "Act(EndDiceStep),", "");
    let attack = resumed.attack.unwrap();
    assert_eq!(attack.step, AttackStep::DefenderModifiesDefense);
    assert_eq!(attack.attack_roll, Some(red));
    assert_eq!(attack.defense_roll, Some(green));
    assert_eq!(resumed.roll_results[&red], rolled.roll_results[&red]);
    assert_eq!(resumed.roll_results[&green], defense.roll_results[&green]);
    assert_eq!(resumed.devices.remote(3).unwrap().charges, 1);
}

#[test]
fn restart_before_emergency_deployment_and_again_before_damage() {
    let mut game = Match::new();
    game.squad = include_str!("fixtures/docking.ron");
    let destroyed=game.run(5,"Act(Dock(ship: 2,carrier: 1)), Act(SetPhase(phase: System,round: 1)), Act(SetCounter(ship: 1,counter: Hull,value: 0)),","");
    assert_eq!(destroyed.reserve.emergency(), Some(2));
    let choice=game.run(6,"Act(Deploy(ship: 2,rear: true,maneuver: (bearing: Straight,speed: 1,direction: None,extra: None))),","");
    assert_eq!(choice.reserve.needs_damage(), Some(2));
    let deployed = game.run(9, "Damage(ship: 2,hits: 0,crits: 1),", "");
    assert!(deployed.ship(1).is_none());
    assert_eq!(deployed.ships[&2].counter(Counter::Shields), 0);
    assert_eq!(deployed.ships[&2].pose.y, -100000);
    assert!(deployed.reserve.ship(2).is_none());
}

#[test]
fn restart_between_razor_crest_commit_and_reveal_and_again_after_undo() {
    let mut game = Match::new();
    game.squad = include_str!("fixtures/razor.ron");
    let hidden = game.run(
        4,
        r#"Act(NextPhase), AssignSecret("contrabandcybernetics"),"#,
        "",
    );
    let digest = hidden.abilities.illicit[&1];
    assert_eq!(hidden.ships[&1].card.as_ref().unwrap().upgrades.len(), 1);
    let restored=game.run(8,"Act(SetPhase(phase: System,round: 1)), UseCard(ship: 1,card: Upgrade(0),ability: 1), RevealCondition, Act(Undo),","");
    assert_eq!(restored.abilities.illicit[&1], digest);
    assert_eq!(restored.abilities.waiting(), Some((1, PlayerId::Host)));
    let open = game.run(
        11,
        "AbilityInput(Done), UseCard(ship: 1,card: Upgrade(0),ability: 1), RevealCondition,",
        "",
    );
    assert!(open.abilities.illicit.is_empty());
    assert_eq!(
        open.ships[&1].card.as_ref().unwrap().upgrades[1].card.xws,
        "contrabandcybernetics"
    );
    assert_eq!(open.ships[&1].counter(Counter::UpgradeCharges(1)), 1);
}
