//! The only route from either player to the observer is a one-way public feed.
//! Session events and the replay state stay on the player side of that boundary.
use std::collections::VecDeque;
use std::io::{self, Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::process::{Child, Command, Stdio};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{self, SyncSender};
#[cfg(not(target_arch = "wasm32"))]
use std::thread;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub(super) use web::{next_update, observer_error};

use bevy::prelude::*;
use icewing_core::{
    action::Event,
    log::{LogEntry, apply_saved_entry},
    state::{GameId, GameState},
};
use icewing_net::Session;

use super::{
    DeviceEffect, LiveUpdate, MatchClock, Packet,
    public::{self, Frame},
};
use crate::{
    game::dice_stats::{DiceStats, Totals},
    game::{self, AnimRequest, Game, Shot},
    pack::Pack,
    text::PlayerNames,
};

pub(super) struct Projection {
    state: GameState,
    legacy_until: u64,
    last: Frame,
    shield_loss: game::ShieldLoss,
}

impl Projection {
    pub fn new(state: GameState, names: &PlayerNames) -> Self {
        let last = public::project(&state, names);
        Self {
            state,
            legacy_until: 0,
            last,
            shield_loss: Default::default(),
        }
    }
    /// Replay inside the player's process before opening the pipe. Keep only the
    /// most recent public changes in live mode, even when joining mid-match.
    pub fn history(
        save: icewing_core::save::SaveFile,
        names: &PlayerNames,
        limit: usize,
        totals: Option<&mut VecDeque<Totals>>,
    ) -> io::Result<(Self, VecDeque<Packet>)> {
        // Only local saves collect statistics. Match each snapshot of the
        // totals to the visible frame, since some entries have no frame.
        let mut stats = totals.map(|timeline| {
            let stats = DiceStats::from_snapshot(&save.snapshot);
            timeline.clear();
            timeline.push_back(stats.totals().clone());
            (stats, timeline)
        });
        let mut view = Self::new(save.snapshot, names);
        view.legacy_until = save.legacy_setup_until;
        let mut frames = VecDeque::from([view.current()]);
        for entry in &save.log_since_snapshot {
            let collector = stats.as_mut().map(|(stats, _)| stats);
            if let Some(update) = view.step_with_stats(entry, names, collector)? {
                if let Some((stats, timeline)) = &mut stats {
                    if timeline.len() == limit {
                        timeline.pop_front();
                    }
                    timeline.push_back(stats.totals().clone());
                }
                if frames.len() == limit {
                    frames.pop_front();
                }
                frames.push_back(update);
            }
        }
        Ok((view, frames))
    }

    pub fn current(&self) -> Packet {
        Packet {
            frame: self.last.clone(),
            anims: vec![],
            shots: vec![],
            destroyed: vec![],
            devices: vec![],
        }
    }
    pub fn refresh_names(&mut self, names: &PlayerNames) -> Option<Packet> {
        let names = icewing_core::PlayerId::ALL.map(|id| names.get(id).to_owned());
        if names == self.last.names {
            return None;
        }
        self.last.names = names;
        Some(self.current())
    }
    pub fn step(&mut self, entry: &LogEntry, names: &PlayerNames) -> io::Result<Option<Packet>> {
        self.step_with_stats(entry, names, None)
    }
    fn step_with_stats(
        &mut self,
        entry: &LogEntry,
        names: &PlayerNames,
        stats: Option<&mut DiceStats>,
    ) -> io::Result<Option<Packet>> {
        let before = self.state.clone();
        let events = apply_saved_entry(&mut self.state, entry, self.legacy_until)
            .map_err(|_| io::Error::other("Cannot reconstruct match"))?;
        // A commit need not produce a public frame. Only local save replay
        // passes a collector, and it sees every confirmed event.
        if let Some(stats) = stats {
            stats.observe(&events);
        }
        self.shield_loss.observe(&events);
        let mut frame = public::project(&self.state, names);
        let cue = public::cue(&before, &self.state, entry, &events);
        if frame == self.last && cue.is_none() {
            return Ok(None);
        }
        let mut anims = Vec::new();
        let mut shots = Vec::new();
        let mut destroyed = Vec::new();
        let mut devices = Vec::new();
        for event in &events {
            match event {
                Event::ShipDestroyed { ship, .. }
                    if self.last.state.ships.contains_key(ship)
                        && !frame.state.ships.contains_key(ship) =>
                {
                    destroyed.push(*ship);
                }
                Event::DevicePlaced { device, launch, .. }
                    if frame.state.devices.tokens.iter().any(|d| d.id == device.id) =>
                {
                    devices.push(DeviceEffect::Place(device.id, *launch));
                }
                Event::RemoteRelocated { device, .. }
                    if frame.state.devices.remote(*device).is_some() =>
                {
                    devices.push(DeviceEffect::Relocate(*device));
                }
                Event::DeviceDetonated { device }
                    if self
                        .last
                        .state
                        .devices
                        .tokens
                        .iter()
                        .any(|d| d.id == device.id) =>
                {
                    devices.push(DeviceEffect::Detonate(device.id));
                }
                Event::Moved { ship, from, to, .. }
                    if self
                        .last
                        .state
                        .ships
                        .get(ship)
                        .is_some_and(|s| s.pose == *from)
                        && frame.state.ships.get(ship).is_some_and(|s| s.pose == *to) =>
                {
                    // Resolve contacts only against public objects in this pipe.
                    if let Some(mut motion) = AnimRequest::moved(&frame.state, &entry.action, event)
                    {
                        motion.contacts.retain(|c| match c.other {
                            Some(id) => self.last.state.ship(id).is_some(),
                            None => self
                                .last
                                .state
                                .obstacles
                                .tokens
                                .iter()
                                .any(|t| t.pose == Some(c.pose)),
                        });
                        anims.push(motion);
                    }
                }
                Event::Undone {
                    moved: Some((id, _, _)),
                    ..
                } => {
                    if let (Some(a), Some(b)) = (self.last.state.ship(*id), frame.state.ship(*id)) {
                        anims.push(AnimRequest {
                            ship: *id,
                            samples: vec![a.pose, b.pose],
                            seconds: 0.35,
                            contacts: vec![],
                            flight: game::Flight::Cruise,
                            undo: true,
                        });
                    }
                }
                Event::DiceRolled { roll, .. }
                    if let Some(icewing_core::state::RollOutcome::ProtonShot {
                        ship,
                        focus,
                        faces,
                    }) = self.state.roll_results.get(roll).map(|r| &r.outcome) =>
                {
                    shots.push(Shot::proton(*ship, *focus, faces));
                }
                Event::AttackFinished {
                    attacker,
                    defender,
                    result,
                } if self.last.attack.is_some() => {
                    let key = before
                        .attack
                        .as_ref()
                        .map_or_else(game::FiringMode::default, |a| {
                            game::weapon_key(
                                &self.last.state,
                                *attacker,
                                a.weapon,
                                game::recorded_turret(a.arc.as_ref()),
                            )
                        });
                    let mut shot = Shot::resolved(*attacker, *defender, result.hit, key, &events);
                    self.shield_loss.finish(&mut shot);
                    shots.push(shot);
                }
                _ => {}
            }
        }
        self.last = frame.clone();
        frame.cue = cue;
        Ok(Some(Packet {
            frame,
            anims,
            shots,
            destroyed,
            devices,
        }))
    }
}

const MAX_PACKET: usize = 8 * 1024 * 1024;
fn write_packet(to: &mut impl Write, packet: &impl serde::Serialize) -> io::Result<()> {
    let data = postcard::to_allocvec(packet).map_err(io::Error::other)?;
    if data.len() > MAX_PACKET {
        return Err(io::Error::other("Oversized public frame"));
    }
    to.write_all(&(data.len() as u32).to_le_bytes())?;
    to.write_all(&data)?;
    to.flush()
}
fn read_message<T: serde::de::DeserializeOwned>(from: &mut impl Read) -> io::Result<T> {
    let mut bytes = [0u8; 4];
    from.read_exact(&mut bytes)?;
    let len = u32::from_le_bytes(bytes) as usize;
    if !(1..=MAX_PACKET).contains(&len) {
        return Err(io::Error::other("Invalid public frame size"));
    }
    let mut data = vec![0; len];
    from.read_exact(&mut data)?;
    let (packet, tail) = postcard::take_from_bytes(&data).map_err(io::Error::other)?;
    if !tail.is_empty() {
        return Err(io::Error::other("Trailing frame bytes"));
    }
    Ok(packet)
}

fn read_packet(from: &mut impl Read) -> io::Result<Packet> {
    read_message(from)
}

pub(super) fn read_live(from: &mut impl Read) -> io::Result<LiveUpdate> {
    read_message(from)
}

// The length counts only the public frames, never raw log entries. Read this
// batch as one camera cut, so opening the window starts at the current position.
fn write_initial(to: &mut impl Write, frames: &VecDeque<Packet>) -> io::Result<()> {
    to.write_all(&(frames.len() as u32).to_le_bytes())?;
    for p in frames {
        write_packet(to, p)?;
    }
    Ok(())
}
pub(super) fn read_initial(from: &mut impl Read) -> io::Result<Vec<Packet>> {
    let mut bytes = [0; 4];
    from.read_exact(&mut bytes)?;
    let len = u32::from_le_bytes(bytes) as usize;
    if !(1..=super::MAX_HISTORY).contains(&len) {
        return Err(io::Error::other("Invalid public history length"));
    }
    (0..len).map(|_| read_packet(from)).collect()
}

struct Batch {
    entries: Vec<LogEntry>,
    names: PlayerNames,
    clock: Option<MatchClock>,
    mat: Option<String>,
}

impl Projection {
    /// Only the sanitized public view can cross this boundary, on every platform.
    fn send_batch(
        &mut self,
        batch: Batch,
        mut send: impl FnMut(LiveUpdate) -> io::Result<()>,
    ) -> io::Result<()> {
        if let Some(clock) = batch.clock {
            send(LiveUpdate::Clock(clock))?;
        }
        if let Some(id) = batch.mat {
            send(LiveUpdate::Mat(id))?;
        }
        for entry in batch.entries {
            if let Some(update) = self.step(&entry, &batch.names)? {
                send(LiveUpdate::Frames(vec![update]))?;
            }
        }
        if let Some(packet) = self.refresh_names(&batch.names) {
            send(LiveUpdate::Frames(vec![packet]))?;
        }
        Ok(())
    }
}

struct Running {
    #[cfg(not(target_arch = "wasm32"))]
    child: Child,
    id: GameId,
    count: usize,
    last_hash: Option<icewing_core::state::Digest>,
    names: PlayerNames,
    clock: MatchClock,
    mat: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    tx: SyncSender<Batch>,
    #[cfg(target_arch = "wasm32")]
    view: Projection,
}
#[cfg(not(target_arch = "wasm32"))]
impl Drop for Running {
    fn drop(&mut self) {
        // This is only the private child started by open(). No other processes.
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[derive(Resource, Default)]
pub struct WindowFeed {
    auto: bool,
    pub full_hd: bool,
    pub error: Option<String>,
    active: Option<Running>,
    #[cfg(not(target_arch = "wasm32"))]
    playback: Option<Child>,
    #[cfg(target_arch = "wasm32")]
    playback: Option<()>,
}
#[cfg(not(target_arch = "wasm32"))]
impl Drop for WindowFeed {
    fn drop(&mut self) {
        if let Some(mut c) = self.playback.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl WindowFeed {
    pub fn new(auto: bool) -> Self {
        Self {
            auto,
            full_hd: true,
            active: None,
            playback: None,
            error: None,
        }
    }
    pub fn active(&self) -> bool {
        self.active.is_some()
    }
    pub fn playing_save(&self) -> bool {
        self.playback.is_some()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_save(&mut self, path: &std::path::Path, pack: &Pack) {
        self.stop();
        let launch = || -> io::Result<Child> {
            let mut cmd = window_command(pack)?;
            cmd.arg("--observe-save").arg(path).spawn()
        };
        match launch() {
            Ok(child) => self.playback = Some(child),
            Err(_) => self.error = Some("Could not start replay.".into()),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn open_save(&mut self, path: &std::path::Path, _pack: &Pack) {
        self.stop();
        if let Some(mode) = path.to_str()
            && super::valid_archive_path(path)
            && web::watch(mode, self.full_hd)
        {
            self.playback = Some(());
        } else {
            self.error = Some("Allow pop-ups to open the replay in a new tab.".into());
        }
    }

    pub fn stop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(mut c) = self.playback.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        #[cfg(target_arch = "wasm32")]
        if self.playback.take().is_some() || self.active.is_some() {
            web::close();
        }
        self.active = None;
        self.error = None;
        self.auto = false;
    }
    pub fn open(&mut self, s: &Session, names: &PlayerNames, pack: &Pack) {
        self.stop();
        #[cfg(target_arch = "wasm32")]
        if !web::watch("live", self.full_hd) {
            self.error = Some("Allow pop-ups to open the observer in a new tab.".into());
            return;
        }
        self.reset(s, names, pack);
    }

    fn reset(&mut self, s: &Session, names: &PlayerNames, pack: &Pack) {
        match self.start(s, names, pack) {
            Ok(active) => self.active = Some(active),
            Err(_) => {
                self.active = None;
                self.error = Some("Could not open the observer window.".into());
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn start(&self, s: &Session, names: &PlayerNames, _pack: &Pack) -> io::Result<Running> {
        let (view, frames) = Projection::history(s.save_file(), names, super::MAX_HISTORY, None)?;
        let clock = MatchClock::from_session(s);
        web::history(&frames)?;
        web::send(LiveUpdate::Clock(clock))?;
        Ok(Running {
            id: s.state().game_id,
            count: s.log().len(),
            last_hash: s.log().last().map(|e| e.hash_after),
            names: names.clone(),
            clock,
            mat: None,
            view,
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start(&self, s: &Session, names: &PlayerNames, pack: &Pack) -> io::Result<Running> {
        let mut cmd = window_command(pack)?;
        cmd.args([
            "--observer-pipe",
            "--size",
            if self.full_hd {
                "1920x1080"
            } else {
                "1280x720"
            },
        ]);
        let mut child = cmd.stdin(Stdio::piped()).spawn()?;
        let mut pipe = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Pipe unavailable"))?;
        let (tx, rx) = mpsc::sync_channel::<Batch>(128);
        let clock = MatchClock::from_session(s);
        let running = Running {
            child,
            id: s.state().game_id,
            count: s.log().len(),
            last_hash: s.log().last().map(|e| e.hash_after),
            names: names.clone(),
            clock,
            mat: None, // The first publish sends the shared mat, even without log entries.
            tx,
        };
        let initial = s.save_file();
        let initial_names = names.clone();
        thread::Builder::new()
            .name("observer-publisher".into())
            .spawn(move || -> io::Result<()> {
                let (mut view, frames) =
                    Projection::history(initial, &initial_names, super::MAX_HISTORY, None)?;
                write_initial(&mut pipe, &frames)?;
                drop(frames);
                write_packet(&mut pipe, &LiveUpdate::Clock(clock))?;
                for batch in rx {
                    view.send_batch(batch, |packet| write_packet(&mut pipe, &packet))?;
                }
                Ok(())
            })?;
        Ok(running)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn window_command(pack: &Pack) -> io::Result<Command> {
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("--offline")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = &pack.dir {
        cmd.arg("--pack").arg(dir);
    } else {
        cmd.arg("--no-pack");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // No second console in development builds.
    }
    Ok(cmd)
}

/// No P2P role is assigned to the observer. Either participant can broadcast locally.
pub fn publish(game: Res<Game>, pack: Res<Pack>, mut feed: ResMut<WindowFeed>) {
    #[cfg(target_arch = "wasm32")]
    if (feed.active() || feed.playing_save()) && !web::watching() {
        feed.active = None;
        feed.playback = None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(child) = feed.playback.as_mut() {
        if game.session.is_some() {
            feed.stop();
        } else if let Ok(Some(exit)) = child.try_wait() {
            feed.playback = None;
            if !exit.success() {
                feed.error = Some("The replay could not be opened.".into());
            }
        }
    }
    let Some(s) = game.session.as_ref() else {
        if feed.active() {
            feed.active = None;
        }
        return;
    };
    if feed.auto {
        feed.open(s, &game.names, &pack);
    }
    let Some(active) = feed.active.as_mut() else {
        return;
    };
    // A guest may receive a replacement snapshot after starting the viewer.
    if active.id != s.state().game_id
        || active.count > s.log().len()
        || active
            .count
            .checked_sub(1)
            .and_then(|i| s.log().get(i))
            .map(|e| e.hash_after)
            != active.last_hash
    {
        #[cfg(target_arch = "wasm32")]
        feed.reset(s, &game.names, &pack);
        #[cfg(not(target_arch = "wasm32"))]
        feed.open(s, &game.names, &pack);
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    match active.child.try_wait() {
        Ok(Some(exit)) => {
            feed.stop();
            if !exit.success() {
                feed.error = Some("Observer stopped unexpectedly.".into());
            }
            return;
        }
        Err(_) => {
            feed.stop();
            return;
        }
        Ok(None) => {}
    }
    let entries = &s.log()[active.count..];
    let clock = MatchClock::from_session(s);
    let mat = s.host_mat().filter(|&id| active.mat.as_deref() != Some(id));
    if entries.is_empty() && active.names == game.names && active.clock == clock && mat.is_none() {
        return;
    }
    let batch = Batch {
        entries: entries.to_vec(),
        names: game.names.clone(),
        clock: (active.clock != clock).then_some(clock),
        mat: mat.map(str::to_owned),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let failed = active.tx.try_send(batch).is_err();
    #[cfg(target_arch = "wasm32")]
    let failed = active.view.send_batch(batch, web::send).is_err();
    if failed {
        feed.active = None;
        feed.error =
            Some("Observer disconnected. Reopen to resume at the current position.".into());
    } else {
        active.count = s.log().len();
        active.last_hash = s.log().last().map(|e| e.hash_after);
        active.names = game.names.clone();
        active.clock = clock;
        if let Some(id) = mat {
            active.mat = Some(id.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::{action::Action, log::execute, state::PlayerId};

    #[test]
    fn observer_clock_and_mat_do_not_add_frames_to_public_history() {
        let view = Projection::new(GameState::new(Default::default()), &PlayerNames::default());
        let clock = MatchClock::new(std::time::Duration::from_secs(31), true);
        let mut buf = vec![];
        write_initial(&mut buf, &VecDeque::from([view.current()])).unwrap();
        write_packet(&mut buf, &LiveUpdate::Clock(clock)).unwrap();
        write_packet(&mut buf, &LiveUpdate::Mat("kamino".into())).unwrap();
        write_packet(&mut buf, &LiveUpdate::Frames(vec![view.current()])).unwrap();
        let mut input = &buf[..];
        assert_eq!(read_initial(&mut input).unwrap().len(), 1);
        assert!(matches!(read_live(&mut input).unwrap(), LiveUpdate::Clock(c) if c == clock));
        assert!(matches!(read_live(&mut input).unwrap(), LiveUpdate::Mat(id) if id == "kamino"));
        assert!(matches!(read_live(&mut input).unwrap(), LiveUpdate::Frames(f) if f.len() == 1));
        assert!(input.is_empty());
    }

    #[test]
    fn pipe_contains_only_the_public_projection() {
        let mut st = GameState::new(Default::default());
        let names = PlayerNames::default();
        let mut view = Projection::new(st.clone(), &names);
        let (entry, _) = execute(
            &mut st,
            PlayerId::Host,
            Action::Chat {
                text: "PRIVATE-TEXT".into(),
            },
        )
        .unwrap();
        assert!(view.step(&entry, &names).unwrap().is_none());
        // A metadata update in the same batch must never forward the chat.
        // This is the shared boundary for the browser tab and the native pipe.
        let (entry, _) = execute(
            &mut st,
            PlayerId::Guest,
            Action::Chat {
                text: "PRIVATE-TEXT".into(),
            },
        )
        .unwrap();
        let batch = Batch {
            entries: vec![entry],
            names,
            clock: None,
            mat: Some("kamino".into()),
        };
        let mut live = vec![];
        view.send_batch(batch, |packet| write_packet(&mut live, &packet))
            .unwrap();
        let mut input = &live[..];
        assert!(matches!(read_live(&mut input).unwrap(), LiveUpdate::Mat(id) if id == "kamino"));
        assert!(input.is_empty());
        let mut buf = vec![];
        write_packet(&mut buf, &view.current()).unwrap();
        assert!(!buf.windows(12).any(|s| s == b"PRIVATE-TEXT"));
        assert_eq!(
            read_packet(&mut &buf[..]).unwrap().frame,
            view.current().frame
        );
        assert!(read_packet(&mut &buf[..buf.len() - 1]).is_err());
        assert!(read_packet(&mut &[255u8; 4][..]).is_err());
    }

    #[test]
    fn opening_midgame_counts_only_public_frames_and_keeps_the_latest() {
        let initial = GameState::new(Default::default());
        let mut st = initial.clone();
        let log = [1, 2, 3]
            .into_iter()
            .flat_map(|index| {
                let change = Action::SpawnTestShip {
                    owner: PlayerId::Host,
                    name: format!("Alpha {index}"),
                    size: icewing_core::geometry::BaseSize::Small,
                    pose: icewing_core::geometry::Pose::new(index * 70_000, 0, 0),
                };
                let chat = Action::Chat {
                    text: "PRIVATE-TEXT".into(),
                };
                [change, chat].map(|a| execute(&mut st, PlayerId::Host, a).unwrap().0)
            })
            .collect();
        let save = icewing_core::save::SaveFile::new(initial, log);
        let (projection, frames) =
            Projection::history(save, &PlayerNames::default(), 2, None).unwrap();
        let mut buf = vec![];
        write_initial(&mut buf, &frames).unwrap();
        assert!(!buf.windows(12).any(|s| s == b"PRIVATE-TEXT"));
        let frames = read_initial(&mut &buf[..]).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].frame.roster.len(), 2);
        assert_eq!(frames[1].frame.roster.len(), 3);
        assert_eq!(projection.current().frame.roster.len(), 3);
        assert!(read_initial(&mut &[255; 4][..]).is_err());
    }

    /// Optional real child process probe, using an existing game fixture.
    /// No peer, port or observer credential is required.
    #[test]
    fn native_capture_reads_the_same_pipe_as_the_live_window() {
        let Some(dir) = std::env::var_os("ICEWING_TEST_OBSERVER_DIR") else {
            return;
        };
        let out = std::path::PathBuf::from(dir);
        let exe = std::env::var_os("ICEWING_TEST_OBSERVER_EXE").unwrap();
        let save = std::env::var_os("ICEWING_TEST_OBSERVER_SAVE").unwrap();
        let pack = std::env::var_os("ICEWING_TEST_PACK").unwrap();
        let data = icewing_core::save::SaveFile::from_bytes(&std::fs::read(save).unwrap()).unwrap();
        let mut names = PlayerNames::default();
        names.set(PlayerId::Host, "Aurora");
        names.set(PlayerId::Guest, "Zenith");
        let mut replay = Projection::new(data.snapshot, &names);
        let mut packets = vec![replay.current()];
        for e in data.log_since_snapshot {
            if let Some(p) = replay.step(&e, &names).unwrap() {
                let mut buf = vec![];
                write_packet(&mut buf, &p).unwrap();
                assert_eq!(read_packet(&mut &buf[..]).unwrap().frame, p.frame);
                packets.push(p);
            }
        }
        assert!(packets.len() > 2);
        let screenshot = out.join("live-pipe.png");
        let mut command = Command::new(exe);
        command
            .args([
                "--observer-pipe",
                "--size",
                "1280x720",
                "--offline",
                "--exit-after",
                "90",
                "--pack",
            ])
            .arg(pack)
            .arg("--screenshot")
            .arg(&screenshot)
            .arg("--data-dir")
            .arg(out.join("test-profile"));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.stdin(Stdio::piped()).spawn().unwrap();
        let mut to = child.stdin.take().unwrap();
        let count = packets.len();
        let writer = thread::spawn(move || {
            let initial = packets[..count - 1].iter().cloned().collect();
            write_initial(&mut to, &initial).unwrap();
            let clock = MatchClock::new(std::time::Duration::from_secs(227), false);
            write_packet(&mut to, &LiveUpdate::Clock(clock)).unwrap();
            write_packet(&mut to, &LiveUpdate::Mat("standard-07-hoth-limb".into())).unwrap();
            write_packet(
                &mut to,
                &LiveUpdate::Frames(vec![packets[count - 1].clone()]),
            )
            .unwrap();
            to
        });
        let start = std::time::Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            if start.elapsed().as_secs() > 90 {
                let _ = child.kill();
                let _ = child.wait();
                panic!("Observer timed out");
            }
            thread::sleep(std::time::Duration::from_millis(100));
        }
        drop(writer.join().unwrap());
        assert!(screenshot.metadata().unwrap().len() > 1024);
    }
}
