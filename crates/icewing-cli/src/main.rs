//! icewing-cli: sesja gry bez grafiki (host/join ze skryptem RON) oraz narzędzia zapisu
//! (`replay`, `hash`). Do testów, diagnozy i prób sieci.

mod data_cmd;
mod script;
mod session_data;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use icewing_core::action::Action;
use icewing_core::log::apply_saved_entry;
use icewing_core::rules;
use icewing_core::save::SaveFile;
use icewing_core::state::{Digest, GameState, PlayerId, RollOutcome, RollSpec, state_hash};
use icewing_net::{
    RelayChoice, RelayUrl, Role, Session, SessionConfig, SessionEvent, Ticket, random_bytes,
};

use script::{Do, Step};

const USAGE: &str = "\
Użycie:
  icewing-cli host [--script a.ron] [opcje]
  icewing-cli join <ticket> [--script b.ron] [opcje]
  icewing-cli replay <plik.icesave>   odtwarza log z kontrolą hash_after, wypisuje wpisy
  icewing-cli hash <plik.icesave>     wypisuje state_hash stanu po logu (hex)
  icewing-cli data <polecenie>        magazyn danych kart i YASB (icewing-cli data --help)

Opcje sesji:
  --script <plik.ron>   kroki do wykonania (opis formatu: docs/protocol.md); bez skryptu
                        tryb ręczny: linia = czat, /hash, /off, /on, /quit
  --save <plik>         autozapis *.icesave po każdym wpisie
  --secrets <plik>      własne sekrety *.icesecret (domyślnie obok --save)
  --load <plik>         stan początkowy z zapisu (host: wznowienie; gość: ponowne dołączenie)
  --key <plik>          stały klucz endpointu (32 B, tworzony, gdy go nie ma)
  --ticket-file <plik>  host: zapisz ticket do pliku
  --pack <folder>       paczka (domyślnie: pack\\ w bieżącym folderze, obok exe,
                        %APPDATA%\\ICE-Wing\\packs\\default)
  --data-dir <folder>   magazyn danych kart (domyślnie ICEWING_DATA_DIR albo
                        %APPDATA%\\ICE-Wing\\data); wersja jak przy starcie aplikacji
  --no-pack             bez danych kart (data_hash = zera); magazyn zostaje dla gościa
  --offline             gość nie pobiera wersji hosta z YASB (tylko magazyn)
  --data-hash <hex>     nadpisuje data_hash w Hello (64 znaki hex, testy)
  --base-hash <hex>     nadpisuje base_hash w Hello (64 znaki hex; zera = brak)
  --yasb-sha <hex>      nadpisuje commit YASB w Hello (40 znaków hex; zera = brak)

Dane kart: host gra na wersji z magazynu (przy --load: na wersji z zapisu, jeśli jest).
Gość z inną wersją niż host bierze wersję hosta z magazynu, inaczej pobiera ją z YASB po SHA
(limit 10 s, ta sama paczka bazowa), inaczej kończy z komunikatem.
  --relay <url>         własny serwer relay (można podać kilka razy); bez usług n0
  --no-relay            bez relay i bez usług zewnętrznych, tylko adresy IP z ticketu
  --bind <ip:port>      lokalny adres UDP (domyślnie wszystkie interfejsy, losowy port)
  --name <nazwa>        nazwa gracza w Hello (domyślnie: host / guest)
  --linger-ms <n>       po skrypcie działaj jeszcze n ms (domyślnie 1500)
  --timeout <s>         limit na cały skrypt (domyślnie 300)
  --quiet               bez wypisywania zdarzeń, tylko wynik

Wynik skryptu: linia `seq=<n> hash=<hex>`. Logi iroh: RUST_LOG (np. RUST_LOG=iroh=debug).";

struct SessionArgs {
    role: Role,
    script: Option<PathBuf>,
    save: Option<PathBuf>,
    secrets: Option<PathBuf>,
    load: Option<PathBuf>,
    key: Option<PathBuf>,
    ticket_file: Option<PathBuf>,
    data_hash: Option<Digest>,
    base_hash: Option<Digest>,
    yasb_sha: Option<[u8; 20]>,
    pack: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    no_pack: bool,
    offline: bool,
    relay: RelayChoice,
    bind: Option<SocketAddr>,
    name: String,
    linger: Duration,
    timeout: Duration,
    quiet: bool,
}

enum Command {
    Session(Box<SessionArgs>),
    Replay(PathBuf),
    Hash(PathBuf),
}

fn parse_hex<const N: usize>(opt: &str, s: &str) -> Result<[u8; N], String> {
    let s = s.trim();
    if s.len() != 2 * N || !s.is_ascii() {
        return Err(format!(
            "{opt}: oczekiwano {} znaków hex, jest {}",
            2 * N,
            s.len()
        ));
    }
    let mut out = [0u8; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).map_err(|e| format!("{opt}: {e}"))?;
    }
    Ok(out)
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// Skrót albo `none` dla samych zer.
fn hex_or_none(d: &[u8]) -> String {
    if d.iter().all(|b| *b == 0) {
        "none".into()
    } else {
        hex(d)
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let role = match args.next().as_deref() {
        Some("host") => Role::Host,
        Some("join") => {
            let t = args.next().ok_or("join wymaga ticketu")?;
            Role::Join(t.parse::<Ticket>().map_err(|e| e.to_string())?)
        }
        Some("replay") => {
            return Ok(Command::Replay(
                args.next().ok_or("replay wymaga pliku")?.into(),
            ));
        }
        Some("hash") => {
            return Ok(Command::Hash(
                args.next().ok_or("hash wymaga pliku")?.into(),
            ));
        }
        Some(other) => return Err(format!("nieznane polecenie: {other}")),
        None => return Err("brak polecenia".into()),
    };
    let mut a = SessionArgs {
        name: match role {
            Role::Host => "host".into(),
            Role::Join(_) => "guest".into(),
        },
        role,
        script: None,
        save: None,
        secrets: None,
        load: None,
        key: None,
        ticket_file: None,
        data_hash: None,
        base_hash: None,
        yasb_sha: None,
        pack: None,
        data_dir: None,
        no_pack: false,
        offline: false,
        relay: RelayChoice::Default,
        bind: None,
        linger: Duration::from_millis(1500),
        timeout: Duration::from_secs(300),
        quiet: false,
    };
    let mut relays: Vec<RelayUrl> = Vec::new();
    let mut no_relay = false;
    while let Some(opt) = args.next() {
        let mut value = |what: &str| args.next().ok_or(format!("{opt} wymaga {what}"));
        match opt.as_str() {
            "--script" => a.script = Some(value("pliku")?.into()),
            "--save" => a.save = Some(value("pliku")?.into()),
            "--secrets" => a.secrets = Some(value("pliku")?.into()),
            "--load" => a.load = Some(value("pliku")?.into()),
            "--key" => a.key = Some(value("pliku")?.into()),
            "--ticket-file" => a.ticket_file = Some(value("pliku")?.into()),
            "--data-hash" => a.data_hash = Some(parse_hex(&opt, &value("wartości")?)?),
            "--base-hash" => a.base_hash = Some(parse_hex(&opt, &value("wartości")?)?),
            "--yasb-sha" => a.yasb_sha = Some(parse_hex(&opt, &value("wartości")?)?),
            "--pack" => a.pack = Some(value("folderu")?.into()),
            "--data-dir" => a.data_dir = Some(value("folderu")?.into()),
            "--no-pack" => a.no_pack = true,
            "--offline" => a.offline = true,
            "--relay" => {
                let url = value("adresu")?;
                relays.push(
                    url.parse()
                        .map_err(|e| format!("zły adres relay {url}: {e}"))?,
                );
            }
            "--no-relay" => no_relay = true,
            "--name" => a.name = value("wartości")?,
            "--bind" => {
                let v = value("adresu")?;
                a.bind = Some(v.parse().map_err(|e| format!("zły adres {v}: {e}"))?);
            }
            "--linger-ms" => {
                let v = value("liczby")?;
                a.linger = Duration::from_millis(v.parse().map_err(|e| format!("{opt}: {e}"))?);
            }
            "--timeout" => {
                let v = value("liczby")?;
                a.timeout = Duration::from_secs(v.parse().map_err(|e| format!("{opt}: {e}"))?);
            }
            "--quiet" => a.quiet = true,
            other => return Err(format!("nieznana opcja: {other}")),
        }
    }
    a.relay = match (no_relay, relays.is_empty()) {
        (true, false) => return Err("--relay i --no-relay wykluczają się".into()),
        (true, true) => RelayChoice::Disabled,
        (false, false) => RelayChoice::Custom(relays),
        (false, true) => RelayChoice::Default,
    };
    if a.no_pack && a.pack.is_some() {
        return Err("--pack i --no-pack wykluczają się".into());
    }
    if a.secrets.is_none() {
        a.secrets = a.save.as_ref().map(|p| p.with_extension("icesecret"));
    }
    Ok(Command::Session(Box::new(a)))
}

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("data") {
        return data_cmd::run(std::env::args().skip(2));
    }
    let cmd = match parse_args(std::env::args().skip(1)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();
    let res = match cmd {
        Command::Replay(p) => replay(&p, true),
        Command::Hash(p) => replay(&p, false),
        Command::Session(a) => run_session(*a),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("błąd: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `replay` (z wypisaniem wpisów) i `hash` (sam wynik).
fn replay(path: &Path, verbose: bool) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let save = SaveFile::from_bytes(&bytes).map_err(|e| e.to_string())?;
    save.snapshot
        .validate()
        .map_err(|e| format!("migawka: {e}"))?;
    let mut state: GameState = save.snapshot.clone();
    if verbose {
        println!("data_hash={}", hex_or_none(&save.data_hash));
        println!(
            "migawka: game_id={} seq={} hash={} wpisów w logu: {}",
            hex(&state.game_id.0),
            state.seq,
            hex(&state_hash(&state)),
            save.log_since_snapshot.len()
        );
    }
    for entry in &save.log_since_snapshot {
        let events = apply_saved_entry(&mut state, entry, save.legacy_setup_until)
            .map_err(|e| e.to_string())?;
        if verbose {
            println!(
                "[{}] {:?}: {}",
                entry.seq,
                entry.actor,
                describe(&entry.action, &events)
            );
        }
    }
    state.validate().map_err(|e| e.to_string())?;
    if verbose {
        println!("seq={} hash={}", state.seq, hex(&state_hash(&state)));
    } else {
        println!("{}", hex(&state_hash(&state)));
    }
    Ok(())
}

fn describe(action: &Action, events: &[icewing_core::action::Event]) -> String {
    match action {
        Action::Chat { text } => format!("czat: {text}"),
        _ => events
            .iter()
            .map(|e| format!("{e:?}"))
            .collect::<Vec<_>>()
            .join("; "),
    }
}

fn load_or_create_key(path: &Path) -> Result<[u8; 32], String> {
    match std::fs::read(path) {
        Ok(b) => b
            .try_into()
            .map_err(|_| format!("{}: klucz musi mieć 32 bajty", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let key: [u8; 32] = random_bytes();
            std::fs::write(path, key).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(key)
        }
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

struct Runner {
    session: Session,
    data: session_data::CliData,
    quiet: bool,
    ticket_file: Option<PathBuf>,
    deadline: Instant,
    /// Pierwsze odrzucenie własnej akcji przez zasady przebiegu rundy (skrypt kończy się błędem).
    rule_reject: Option<String>,
}

impl Runner {
    fn print_event(&self, ev: &SessionEvent) {
        if let SessionEvent::Listening { ticket } = ev {
            // Ticket zawsze, także w trybie cichym: bez niego gość się nie połączy.
            println!("[net] ticket (przekaż gościowi):\n{ticket}");
        }
        if self.quiet {
            if let SessionEvent::Fatal(e) | SessionEvent::Error(e) = ev {
                eprintln!("[net] {e}");
            }
            return;
        }
        match ev {
            SessionEvent::Listening { .. } => {}
            SessionEvent::Connecting { attempt } => println!("[net] łączenie, próba {attempt}"),
            SessionEvent::Reconnecting { attempt, delay } => {
                println!("[net] próba {attempt} za {} ms", delay.as_millis())
            }
            SessionEvent::Connected { peer } => {
                println!(
                    "[net] połączono z {} ({}, wersja {})",
                    peer.name, peer.id, peer.app_version
                );
                let mine = self.session.data_version().data_hash;
                if self.session.me() == PlayerId::Host && peer.hello.data_hash != mine {
                    println!(
                        "[dane] gość ma inne dane kart ({}); czekam, aż połączy się z naszymi ({})",
                        hex_or_none(&peer.hello.data_hash),
                        hex_or_none(&mine)
                    );
                }
            }
            SessionEvent::Disconnected { reason } => println!("[net] rozłączono: {reason}"),
            SessionEvent::Synced { seq, how } => println!("[sync] seq {seq}: {how:?}"),
            SessionEvent::Applied { entry, events } => println!(
                "[{}] {:?}: {}",
                entry.seq,
                entry.actor,
                describe(&entry.action, events)
            ),
            SessionEvent::Rejected { action, error } => {
                println!("[odrzucone] {error}: {action:?}")
            }
            SessionEvent::SnapshotOffered { seq, .. } => {
                println!("[sync] migawka hosta (seq {seq}) czeka na decyzję")
            }
            SessionEvent::Desync { error } => println!("[sync] rozjazd: {error}"),
            SessionEvent::DataNeeded {
                data_hash,
                base_hash,
                yasb_sha,
            } => println!(
                "[dane] host gra na innych danych kart: data_hash={} base={} yasb={} (nasze: {})",
                hex_or_none(data_hash),
                hex_or_none(base_hash),
                hex_or_none(yasb_sha),
                hex_or_none(&self.session.data_version().data_hash)
            ),
            // Powód wypisuje `main` jako błąd końcowy.
            SessionEvent::DataUnavailable { .. } | SessionEvent::HistoryRejected(_) => {}
            SessionEvent::Signal { from, signal } => println!("[signal] {from:?}: {signal:?}"),
            SessionEvent::Error(e) => eprintln!("[net] błąd: {e}"),
            SessionEvent::Fatal(e) => eprintln!("[net] błąd krytyczny: {e}"),
            SessionEvent::Stopped => println!("[net] koniec pracy sieci"),
        }
    }

    /// Jedna tura: zdarzenia z sieci (czeka najwyżej 20 ms). Błąd = koniec sieci.
    fn turn(&mut self) -> Result<(), String> {
        self.data.poll(&mut self.session);
        for ev in self.session.poll_timeout(Duration::from_millis(20)) {
            self.print_event(&ev);
            match ev {
                SessionEvent::Listening { ticket } => {
                    if let Some(p) = &self.ticket_file {
                        std::fs::write(p, ticket.to_string())
                            .map_err(|e| format!("{}: {e}", p.display()))?;
                    }
                }
                // Brak przeglądu w CLI nie może zastępować zgody gracza.
                SessionEvent::SnapshotOffered { .. } => {
                    if let Some(first) = self.session.manual_history_offer().first() {
                        let seq = first.seq;
                        self.session.decline_snapshot();
                        return Err(format!(
                            "Historia od wpisu #{seq} zawiera niepotwierdzone zmiany ręczne. Sprawdź listę w aplikacji ICE-Wing. Zachowano lokalną partię."
                        ));
                    }
                    self.session.accept_snapshot();
                }
                // Wersja hosta: magazyn, potem YASB po SHA (wątek tła), inaczej koniec.
                SessionEvent::DataNeeded {
                    data_hash,
                    base_hash,
                    yasb_sha,
                } => self.data.on_needed(
                    &mut self.session,
                    icewing_net::DataVersion {
                        data_hash,
                        base_hash,
                        yasb_sha,
                    },
                ),
                SessionEvent::DataUnavailable { reason, .. } => return Err(reason),
                SessionEvent::HistoryRejected(reason) => {
                    return Err(format!("odrzucono historię hosta: {reason}"));
                }
                SessionEvent::Rejected {
                    error: error @ icewing_core::action::ActionError::Rule(_),
                    action,
                } => {
                    self.rule_reject
                        .get_or_insert(format!("{error}: {action:?}"));
                }
                SessionEvent::Fatal(e) => return Err(e),
                SessionEvent::Stopped => return Err("sieć zakończyła pracę".into()),
                _ => {}
            }
        }
        Ok(())
    }

    fn wait(&mut self, what: &str, cond: impl Fn(&Session) -> bool) -> Result<(), String> {
        loop {
            if let Some(e) = self.rule_reject.take() {
                return Err(format!("odrzucone przez zasady ({what}): {e}"));
            }
            if cond(&self.session) {
                return Ok(());
            }
            if Instant::now() > self.deadline {
                return Err(format!("przekroczony czas: {what}"));
            }
            self.turn()?;
        }
    }

    /// Zgodny z peerem, bez własnych propozycji w drodze i bez własnego rzutu w toku.
    fn idle(s: &Session) -> bool {
        s.is_live()
            && s.pending_proposals() == 0
            && s.state().rolls.values().all(|r| r.owner != s.me())
    }

    /// Kroki ataku liczone ze stanu w chwili wykonania (po `idle`).
    fn combat(&mut self, step: &Step) -> Result<(), String> {
        let st = self.session.state();
        match step {
            Step::AttackRoll => {
                let count = rules::attack_dice(st);
                self.session.roll(RollSpec::Attack { count });
            }
            Step::DefenseRoll => {
                let count = rules::defense_dice(st);
                self.session.roll(RollSpec::Defense { count });
            }
            Step::ApplyDamage => {
                let (Some(a), Some(r)) = (st.attack.as_ref(), rules::outcome(st)) else {
                    return Err("ApplyDamage: brak ataku w toku".into());
                };
                let spec = RollSpec::Damage {
                    ship: a.defender,
                    hits: r.hits,
                    crits: r.crits,
                };
                self.session.roll(spec);
            }
            Step::SetFace { .. } | Step::SetAllFaces(_) => {
                let roll = rules::mod_reroll_target(st)
                    .ok_or("SetFace: brak rzutu modyfikowanego w tym oknie")?;
                let n = match st.roll_results.get(&roll).map(|r| &r.outcome) {
                    Some(RollOutcome::Dice { faces, .. }) => faces.len(),
                    _ => return Err("SetFace: rzut bez kości".into()),
                };
                let (dice, face) = match step {
                    Step::SetFace { die, face } => (vec![*die], *face),
                    Step::SetAllFaces(face) => ((0..n as u8).collect(), *face),
                    _ => unreachable!(),
                };
                for die in dice {
                    self.session.propose(Action::SetDieFace { roll, die, face });
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn run_script(&mut self, steps: &[Step]) -> Result<(), String> {
        for (i, step) in steps.iter().enumerate() {
            let todo = step.to_do().map_err(|e| format!("krok {}: {e}", i + 1))?;
            self.wait(&format!("przed krokiem {}", i + 1), Self::idle)?;
            match todo {
                Do::AssignSecret(key) => {
                    if !self.session.commit_condition(&key) {
                        return Err(format!(
                            "krok {}: nie można przypisać zakrytej karty",
                            i + 1
                        ));
                    }
                }
                Do::RevealCondition => {
                    let input = self
                        .session
                        .reveal_card_input()
                        .ok_or_else(|| format!("krok {}: brakuje sekretu karty", i + 1))?;
                    self.session
                        .propose(icewing_core::Action::AbilityInput { input });
                }
                Do::Propose(a) => self.session.propose(a),
                Do::Roll(spec) => self.session.roll(spec),
                Do::Dial(ship, m) => self.session.commit_dial(ship, m),
                Do::Reveal(ship) => {
                    if !self.session.reveal_dial(ship) {
                        return Err(format!(
                            "krok {}: statek {ship} nie ma naszej tarczy",
                            i + 1
                        ));
                    }
                }
                Do::WaitSeq(n) => self.wait(&format!("seq {n}"), |s| s.state().seq >= n)?,
                Do::WaitTurn(id) => self.wait(&format!("kolejka statku {id}"), |s| {
                    icewing_core::rules::is_current(s.state(), id)
                })?,
                Do::WaitShips(n) => self.wait(&format!("{n} statków"), |s| {
                    s.state().ships.len() >= usize::try_from(n).unwrap_or(usize::MAX)
                })?,
                Do::Signal(s) => self.session.signal(s),
                Do::WaitPhase(p) => self.wait(&format!("faza {p:?}"), |s| s.state().phase == p)?,
                Do::WaitActivated(id) => self.wait(&format!("statek {id} zaktywowany"), |s| {
                    s.state().ship(id).is_some_and(|x| x.activated)
                })?,
                Do::WaitAttack(step) => self.wait(&format!("krok ataku {step:?}"), |s| {
                    s.state().attack.as_ref().is_some_and(|a| a.step == step)
                })?,
                Do::WaitNoAttack => self.wait("koniec ataku", |s| s.state().attack.is_none())?,
                Do::WaitObstacleTurn => self.wait("kolej rozstawienia przeszkody", |s| {
                    icewing_core::rules::obstacle::placing(s.state()) == Some(s.me())
                })?,
                Do::WaitAbility(p) => self
                    .wait(&format!("przebieg zdolności czeka na {p:?}"), |s| {
                        s.state().abilities.waiting().map(|(_, w)| w) == p
                    })?,
                Do::Combat(step) => {
                    let n = i + 1;
                    self.combat(&step).map_err(|e| format!("krok {n}: {e}"))?;
                }
                Do::Sleep(ms) => {
                    let until = Instant::now() + Duration::from_millis(ms);
                    while Instant::now() < until {
                        self.turn()?;
                    }
                }
            }
        }
        self.wait("koniec skryptu", Self::idle)
    }

    fn interactive(&mut self) -> Result<(), String> {
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        loop {
            while let Ok(line) = rx.try_recv() {
                match line.trim() {
                    "/quit" => return Ok(()),
                    "/hash" => self.print_result(),
                    "/off" => self.session.set_online(false),
                    "/on" => self.session.set_online(true),
                    "" => {}
                    text => self.session.propose(Action::Chat { text: text.into() }),
                }
            }
            self.turn()?;
        }
    }

    fn print_result(&self) {
        let st = self.session.state();
        println!("seq={} hash={}", st.seq, hex(&state_hash(st)));
    }
}

fn run_session(a: SessionArgs) -> Result<(), String> {
    let steps = match &a.script {
        Some(p) => {
            let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
            Some(script::parse(&text).map_err(|e| format!("{}: {e}", p.display()))?)
        }
        None => None,
    };
    let load = match &a.load {
        Some(p) => {
            let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            Some(SaveFile::from_bytes(&bytes).map_err(|e| format!("{}: {e}", p.display()))?)
        }
        None => None,
    };
    let secret_key = a.key.as_deref().map(load_or_create_key).transpose()?;
    // Dane kart z magazynu (host z --load: wersja z zapisu, jeśli jest).
    let is_host = matches!(a.role, Role::Host);
    let mut data = session_data::CliData::open(&session_data::Options {
        pack: a.pack.as_deref(),
        data_dir: a.data_dir.as_deref(),
        no_pack: a.no_pack,
        offline: a.offline,
        load: load.as_ref().filter(|_| is_host),
    })?;
    // Nadpisania do testów.
    if let Some(h) = a.data_hash {
        data.version.data_hash = h;
        data.origin = "override".into();
    }
    if let Some(h) = a.base_hash {
        data.version.base_hash = h;
    }
    if let Some(s) = a.yasb_sha {
        data.version.yasb_sha = s;
    }
    if !a.quiet {
        println!(
            "[dane] data_hash={} base={} yasb={} origin={}",
            hex_or_none(&data.version.data_hash),
            hex_or_none(&data.version.base_hash),
            hex_or_none(&data.version.yasb_sha),
            data.origin
        );
    }
    let mut cfg = SessionConfig::new(a.role, a.name);
    cfg.scripted = steps.is_some();
    cfg.squad_verifier = data.verifier.take();
    cfg.relay = a.relay;
    cfg.bind = a.bind;
    cfg.secret_key = secret_key;
    cfg.data_hash = data.version.data_hash;
    cfg.base_hash = data.version.base_hash;
    cfg.yasb_sha = data.version.yasb_sha;
    cfg.load = load;
    cfg.save_path = a.save;
    cfg.secrets_path = a.secrets;
    cfg.auto_accept_snapshot = true;
    let session = Session::start(cfg).map_err(|e| e.to_string())?;
    let mut r = Runner {
        session,
        data,
        quiet: a.quiet,
        ticket_file: a.ticket_file,
        deadline: Instant::now() + a.timeout,
        rule_reject: None,
    };
    match steps {
        Some(steps) => {
            r.run_script(&steps)?;
            // Chwila na dostarczenie ostatnich ramek peerowi przed zamknięciem.
            let until = Instant::now() + a.linger;
            while Instant::now() < until {
                if r.turn().is_err() {
                    break;
                }
            }
            // Wynik to stan przy wyjściu (z wpisami, które doszły w czasie `linger`).
            r.print_result();
            Ok(())
        }
        None => {
            r.deadline = Instant::now() + Duration::from_secs(u64::from(u32::MAX));
            let res = r.interactive();
            r.print_result();
            res
        }
    }
}
