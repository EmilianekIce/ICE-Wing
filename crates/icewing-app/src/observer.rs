//! Independent, read-only director window. A viewer has no GamePlugin,
//! player session, gameplay inputs or private overlays.
mod bridge;
mod link;
mod overlay;
mod public;
mod roster;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use bridge::window_command;
pub use bridge::{WindowFeed, publish};
pub(crate) use link::{Sharing, broadcast};

use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Mutex;
use std::sync::{Arc, mpsc};

use crate::{
    args::Args,
    game::{AnimRequest, DeviceFx, Game, Shot, dice_stats::Totals},
    pack::Pack,
    profile::Profile,
    text::PlayerNames,
    ui2::{anim::UiClock, icons::SymbolFont, topbar::clock::MatchClock},
};
use bevy::{prelude::*, window::PrimaryWindow};
use bevy_egui::{EguiContexts, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass};
use icewing_core::{geometry::ObjectId, save::SaveFile, state::PlayerId};
use public::Frame;

pub const TITLE: &str = "ICE-Wing Observer";
const MAX_HISTORY: usize = 240;
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Packet {
    pub(crate) frame: Frame,
    anims: Vec<AnimRequest>,
    shots: Vec<Shot>,
    destroyed: Vec<ObjectId>,
    devices: Vec<DeviceEffect>,
}

/// Jedynie identyfikatory widocznych żetonów. Współrzędne efektów
/// pobieramy z sąsiednich klatek publicznych, nigdy z dziennika gracza.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
enum DeviceEffect {
    Place(ObjectId, bool),
    Relocate(ObjectId),
    Detonate(ObjectId),
}

impl DeviceEffect {
    fn event(self, before: &Frame, after: &Frame) -> Option<DeviceFx> {
        Some(match self {
            Self::Place(id, launch) => {
                let device = *after.state.devices.tokens.iter().find(|d| d.id == id)?;
                DeviceFx::Place {
                    ship: device.ship,
                    device,
                    launch,
                }
            }
            Self::Relocate(device) => DeviceFx::Relocate(device),
            Self::Detonate(id) => {
                DeviceFx::Detonate(*before.state.devices.tokens.iter().find(|d| d.id == id)?)
            }
        })
    }
}

#[derive(Resource)]
pub struct Lens {
    pub rect: Rect,
    pub focus: Option<ObjectId>,
    pub flipped: bool,
    pub zoom: f32,
}
impl Lens {
    fn reset(&mut self) {
        self.focus = None;
        self.zoom = 1.;
    }
    fn select(&mut self, id: ObjectId) {
        if self.focus == Some(id) {
            self.reset();
        } else {
            self.focus = Some(id);
            self.zoom = 2.45;
        }
    }
}

#[derive(Component)]
pub struct ObserverCamera;

/// The clock and mat are live metadata and must not create replay steps.
#[derive(serde::Serialize, serde::Deserialize)]
enum LiveUpdate {
    Frames(Vec<Packet>),
    Clock(MatchClock),
    Mat(String),
    #[cfg(target_arch = "wasm32")]
    #[serde(skip)]
    Reset(Vec<Packet>),
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Resource)]
struct InputPipe(Mutex<mpsc::Receiver<LiveUpdate>>);
#[cfg(target_arch = "wasm32")]
#[derive(Resource)]
struct InputPipe;

#[derive(Resource, Default)]
struct Director {
    clock: Option<MatchClock>,
    /// A shared link has no timeline. Keep only the next public frame and
    /// the one currently on screen, needed to animate their transition.
    live_only: bool,
    history: VecDeque<Arc<Packet>>,
    cursor: usize,
    // Set on any discontinuity. Never fly through an unseen position on seek.
    shown: Option<Arc<Packet>>,
    replay: bool,
    // Local save only. Never include these in public packets.
    replay_totals: VecDeque<Totals>,
    show_stats: bool,
    paused: bool,
    catching_up: bool,
    elapsed: f32,
    auto: bool,
    labels_off: bool,
    clean: bool,
    controls: bool,
    previous: Option<public::Cue>,
    recent: Vec<public::Cue>,
    cue_age: f32,
    roll_age: [Option<f32>; 2],
    speed: f32,
    focus_frame: bool,
}
const MAX_RECENT: usize = 24;

fn roster_cue(frame: &Frame) -> Option<public::Cue> {
    let mut cue = frame
        .cue
        .as_ref()
        .filter(|c| {
            c.actor.is_some()
                && matches!(
                    c.kind,
                    public::Kind::Move
                        | public::Kind::Action
                        | public::Kind::Attack
                        | public::Kind::Ability
                        | public::Kind::Damage
                )
        })?
        .clone();
    if frame.state.round > 0 {
        cue.title = format!("R{}  ·  {}", frame.state.round, cue.title);
    }
    Some(cue)
}

impl Director {
    fn push(&mut self, p: Packet) {
        if self.live_only {
            // Replacing an unshown frame skips a transition. Cut to the new
            // table instead of animating a move from the wrong position.
            if let Some(last) = self.history.pop_back()
                && !self.shown.as_ref().is_some_and(|s| Arc::ptr_eq(s, &last))
            {
                self.focus_frame = true;
            }
            if let Some(cue) = roster_cue(&p.frame) {
                self.recent.insert(0, cue);
                self.recent.truncate(MAX_RECENT);
            }
        } else if !self.replay && self.history.len() >= MAX_HISTORY {
            self.history.pop_front();
            self.cursor = self.cursor.saturating_sub(1);
        }
        self.history.push_back(Arc::new(p));
        if !self.paused && !self.catching_up && !self.replay {
            self.cursor = self.last();
        }
    }
    fn last(&self) -> usize {
        self.history.len().saturating_sub(1)
    }
    fn load_replay(&mut self, save: SaveFile, names: &PlayerNames) -> io::Result<()> {
        let mut totals = VecDeque::new();
        let (_, frames) = bridge::Projection::history(save, names, usize::MAX, Some(&mut totals))?;
        self.replay_totals = totals;
        self.replay = true;
        self.history = frames.into_iter().map(Arc::new).collect();
        Ok(())
    }
    fn visible_stats(&self) -> Option<&Totals> {
        if !self.replay || self.clean {
            return None;
        }
        let current = self.history.get(self.cursor)?;
        // A seek from the director panel can precede the next table redraw.
        // Never put later dice on an earlier frame, even for one UI pass.
        if self
            .shown
            .as_ref()
            .is_some_and(|p| !Arc::ptr_eq(p, current))
        {
            return None;
        }
        let finished = self.cursor == self.last() && current.frame.result.is_some();
        self.replay_totals
            .get(self.cursor)
            .filter(|_| self.show_stats || finished)
    }
    fn seek(&mut self, index: usize) {
        if self.live_only {
            return;
        }
        self.cursor = index.min(self.last());
        self.paused = true;
        self.catching_up = false;
        self.elapsed = 0.;
        self.focus_frame = true;
    }
    fn live(&mut self) {
        self.seek(self.last());
        self.paused = self.replay;
    }
    fn play(&mut self) {
        if self.replay && self.cursor == self.last() {
            self.seek(0);
        }
        self.paused = false;
        self.catching_up = self.cursor < self.last();
    }
    fn next(&mut self, dt: f32) {
        if !self.paused {
            self.cue_age += dt;
            for age in self.roll_age.iter_mut().flatten() {
                *age += dt;
            }
        }
        if !self.catching_up || self.paused {
            return;
        }
        self.elapsed += dt * self.speed;
        let step = if self
            .history
            .get(self.cursor)
            .is_some_and(|p| p.frame.cue.is_some())
        {
            1.8
        } else {
            0.65
        };
        if self.elapsed >= step {
            self.elapsed = 0.;
            self.cursor = (self.cursor + 1).min(self.last());
            if self.cursor == self.last() {
                self.catching_up = false;
                self.paused = self.replay;
            }
        }
    }
    fn recent(&mut self) {
        let start = (0..self.cursor)
            .rev()
            .filter(|&i| self.history[i].frame.cue.is_some())
            .nth(5)
            .unwrap_or(0);
        self.seek(start);
        self.play();
    }
    fn present(&mut self, game: &mut Game, lens: &mut Lens, cut: &mut crate::table::ObserverCut) {
        let Some(packet) = self.history.get(self.cursor).cloned() else {
            return;
        };
        if !self.focus_frame && self.shown.as_ref().is_some_and(|v| Arc::ptr_eq(v, &packet)) {
            return;
        }
        let f = &packet.frame;
        let previous = self.shown.as_ref().filter(|prev| {
            !self.focus_frame
                && (self.live_only
                    || (self.cursor > 0 && Arc::ptr_eq(prev, &self.history[self.cursor - 1])))
        });
        for (i, age) in self.roll_age.iter_mut().enumerate() {
            if let Some(prev) = previous {
                if f.cue.as_ref().is_some_and(|c| c.kind == public::Kind::Roll)
                    && (prev.frame.dice[i] != f.dice[i]
                        || f.cue.as_ref().is_some_and(|c| {
                            c.title
                                .contains(if i == 0 { "red dice" } else { "green dice" })
                        }))
                {
                    *age = Some(0.);
                }
            } else {
                *age = None;
            }
        }
        if let Some(previous) = previous {
            game.anims.extend(packet.anims.iter().cloned());
            game.shots.extend(packet.shots.iter().cloned());
            game.destroyed.extend_from_slice(&packet.destroyed);
            if f.cue.as_ref().is_some_and(|c| c.kind == public::Kind::Undo) {
                game.device_fx.push(DeviceFx::Clear);
            }
            game.device_fx.extend(
                packet
                    .devices
                    .iter()
                    .filter_map(|fx| fx.event(&previous.frame, f)),
            );
        } else {
            cut.0 = true;
            game.anims.clear();
            game.shots.clear();
            game.destroyed.clear();
            game.device_fx.clear();
        }
        if previous.is_none() || f.cue.is_some() {
            self.previous = self
                .history
                .range(..=self.cursor)
                .rev()
                .find_map(|p| p.frame.cue.clone());
            self.cue_age = 0.;
        }
        if lens
            .focus
            .is_some_and(|id| !f.state.ships.contains_key(&id))
        {
            lens.reset();
        }
        if self.auto {
            if f.attack.is_some() {
                lens.reset();
            } else if let Some(actor) = f
                .cue
                .as_ref()
                .and_then(|c| c.actor)
                .filter(|id| f.state.ships.contains_key(id))
            {
                lens.focus = Some(actor);
                lens.zoom = 1.8;
            } else if matches!(
                f.cue.as_ref().map(|c| c.kind),
                Some(public::Kind::Phase | public::Kind::Score)
            ) {
                lens.reset();
            }
        }
        if !self.live_only {
            self.recent = self
                .history
                .range(..=self.cursor)
                .rev()
                .filter_map(|p| roster_cue(&p.frame))
                .take(MAX_RECENT)
                .collect();
        }
        self.focus_frame = false;
        game.observer = Some(packet.clone());
        self.shown = Some(packet);
    }
}

// Display metadata stays local, outside the deterministic log and save format.
// A guest save path can be reused, so bind names to the full match identifier.
#[derive(serde::Serialize, serde::Deserialize)]
struct MatchNames {
    id: icewing_core::state::GameId,
    players: [String; 2],
}

pub fn record_names(path: &std::path::Path, state: &icewing_core::GameState, names: &PlayerNames) {
    let data = MatchNames {
        id: state.game_id,
        players: PlayerId::ALL.map(|id| names.get(id).to_owned()),
    };
    if let Ok(bytes) = serde_json::to_vec(&data) {
        #[cfg(target_arch = "wasm32")]
        use icewing_web_io::write;
        #[cfg(not(target_arch = "wasm32"))]
        use std::fs::write;
        let _ = write(path.with_extension("iceplayers"), bytes);
    }
}

fn replay_names(
    path: &std::path::Path,
    id: icewing_core::state::GameId,
    alias: Option<&str>,
) -> PlayerNames {
    let stored = crate::profile::read(path.with_extension("iceplayers"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<MatchNames>(&bytes).ok())
        .filter(|data| data.id == id);
    let (a, b) = alias
        .and_then(|s| s.split_once('|'))
        .or_else(|| {
            stored
                .as_ref()
                .map(|data| (data.players[0].as_str(), data.players[1].as_str()))
        })
        .unwrap_or(("Red Squadron", "Blue Squadron"));
    let mut names = PlayerNames::default();
    names.set(PlayerId::Host, a);
    names.set(PlayerId::Guest, b);
    names
}

#[cfg(any(test, target_arch = "wasm32"))]
fn valid_archive_path(path: &std::path::Path) -> bool {
    path.parent() == Some(std::path::Path::new("profile/saves"))
        && path.extension().is_some_and(|ext| ext == "icesave")
}

fn archive(path: &std::path::Path, viewer: &mut Director, args: &Args) -> io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    if !valid_archive_path(path) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let save = SaveFile::from_bytes(&crate::profile::read(path)?).map_err(io::Error::other)?;
    let names = replay_names(path, save.snapshot.game_id, args.name.as_deref());
    viewer.load_replay(save, &names)?;
    if args.target_frame().is_some() {
        let frame = std::env::var("ICEWING_OBSERVER_FRAME")
            .ok()
            .and_then(|x| x.parse().ok())
            .unwrap_or(viewer.last());
        viewer.seek(frame);
        for (i, p) in viewer.history.iter().enumerate() {
            if let Some(c) = &p.frame.cue {
                println!("observer {i} {:?} {} {}", c.kind, c.title, c.detail);
            }
        }
    } else {
        viewer.seek(
            viewer
                .history
                .iter()
                .position(|p| !p.frame.roster.is_empty())
                .unwrap_or(0),
        );
        viewer.play();
    }
    Ok(())
}

fn controls(keys: Res<ButtonInput<KeyCode>>, mut d: ResMut<Director>, mut lens: ResMut<Lens>) {
    let press = |key| keys.just_pressed(key);
    if press(KeyCode::KeyF) {
        lens.flipped = !lens.flipped;
    }
    if press(KeyCode::KeyA) {
        d.auto = !d.auto;
        d.focus_frame = true;
        if !d.auto {
            lens.reset();
        }
    }
    if press(KeyCode::KeyH) {
        d.labels_off = !d.labels_off;
    }
    if press(KeyCode::KeyO) {
        d.clean = !d.clean;
    }
    if press(KeyCode::Tab) {
        d.controls = !d.controls;
    }
    if press(KeyCode::Escape) {
        lens.reset();
        d.controls = false;
        d.auto = false;
    }
    if press(KeyCode::Equal) || press(KeyCode::NumpadAdd) {
        lens.zoom = (lens.zoom + 0.35).min(4.);
    }
    if press(KeyCode::Minus) || press(KeyCode::NumpadSubtract) {
        lens.zoom = (lens.zoom - 0.35).max(1.);
    }
    if d.live_only {
        return;
    }
    if d.replay && press(KeyCode::KeyS) {
        d.show_stats = !d.show_stats;
    }
    let pos = d.cursor;
    if press(KeyCode::Space) {
        if d.paused {
            d.play();
        } else {
            d.seek(pos);
        }
    }
    if press(KeyCode::ArrowLeft) {
        d.seek(pos.saturating_sub(1));
    }
    if press(KeyCode::ArrowRight) {
        d.seek(pos + 1);
    }
    if press(KeyCode::Home) {
        d.seek(0);
    }
    if press(KeyCode::End) {
        d.live();
    }
    if press(KeyCode::KeyR) {
        d.recent();
    }
    if press(KeyCode::Digit1) {
        d.speed = 0.5;
    }
    if press(KeyCode::Digit2) {
        d.speed = 1.;
    }
    if press(KeyCode::Digit3) {
        d.speed = 2.;
    }
}

fn ingest(
    pipe: Option<Res<InputPipe>>,
    stream: Option<ResMut<link::Stream>>,
    mut viewer: ResMut<Director>,
    mut settings: ResMut<crate::data_update::AppSettings>,
    mut exit: MessageWriter<AppExit>,
) {
    if pipe.is_none() && stream.is_none() {
        return;
    }
    // Keep confirmed maneuvers and their immediate follow-up actions legible
    // without delaying a pause, step or manual jump to the live feed.
    if !viewer.paused
        && !viewer.catching_up
        && viewer.shown.is_some()
        && viewer.previous.as_ref().is_some_and(|c| {
            matches!(
                c.kind,
                public::Kind::Move
                    | public::Kind::Action
                    | public::Kind::Damage
                    | public::Kind::Ability
            )
        })
        && viewer.cue_age < 0.92
    {
        return;
    }
    if let Some(mut stream) = stream {
        if let Err(error) = stream.receive(&mut viewer, &mut settings) {
            let message = if error.kind() == io::ErrorKind::InvalidInput {
                "Invalid observer link. Ask a player to copy a new one from the game menu."
            } else if viewer.shown.is_some() {
                "The live feed has ended. If the players are still sharing, try again."
            } else {
                "This live feed is unavailable. Try again or ask a player for a new observer link."
            };
            #[cfg(target_arch = "wasm32")]
            bridge::observer_error(message);
            #[cfg(not(target_arch = "wasm32"))]
            eprintln!("{message}");
            exit.write(if viewer.shown.is_some() {
                AppExit::Success
            } else {
                AppExit::error()
            });
        }
        return;
    }
    let Some(_pipe) = pipe else { return };
    #[cfg(not(target_arch = "wasm32"))]
    let rx = _pipe.0.lock().unwrap();
    #[cfg(not(target_arch = "wasm32"))]
    let next_update = || rx.try_recv();
    #[cfg(target_arch = "wasm32")]
    let next_update = bridge::next_update;
    // Give each confirmed action a chance to appear, even in a short burst.
    for _ in 0..8 {
        match next_update() {
            #[cfg(target_arch = "wasm32")]
            Ok(LiveUpdate::Reset(frames)) => {
                viewer.history.clear();
                viewer.shown = None;
                viewer.clock = None;
                for frame in frames {
                    viewer.push(frame);
                }
                viewer.live();
            }
            Ok(LiveUpdate::Clock(clock)) => viewer.clock = Some(clock),
            // This process has its own in-memory settings, without profile persistence.
            Ok(LiveUpdate::Mat(id)) => settings.mat = id,
            Ok(LiveUpdate::Frames(updates)) => {
                let highlight = updates.len() > 1
                    || updates
                        .iter()
                        .any(|u| u.frame.cue.is_some() || !u.anims.is_empty());
                for update in updates {
                    viewer.push(update);
                }
                if highlight {
                    break;
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                #[cfg(target_arch = "wasm32")]
                bridge::observer_error(
                    "Could not read the public game feed. Reopen the observer from the game menu.",
                );
                exit.write(AppExit::Success);
                return;
            }
            Err(mpsc::TryRecvError::Empty) => return,
        }
    }
}

fn advance(
    mut viewer: ResMut<Director>,
    mut lens: ResMut<Lens>,
    mut game: ResMut<Game>,
    mut cut: ResMut<crate::table::ObserverCut>,
    time: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut contexts: EguiContexts,
) {
    let w = window.physical_width() as f32;
    let h = window.physical_height() as f32;
    viewer.next(time.delta_secs());
    viewer.present(&mut game, &mut lens, &mut cut);
    lens.rect = if let Some(totals) = viewer.visible_stats() {
        let scale = contexts
            .ctx_mut()
            .map_or(window.scale_factor(), |ctx| ctx.pixels_per_point());
        overlay::stats_bounds(w, h, scale, totals.partial)
    } else {
        overlay::bounds(w, h, viewer.clean)
    };
}
pub fn run(mut app: App, args: &Args, pack_dir: Option<PathBuf>, profile: Profile) -> ExitCode {
    let mut viewer = Director {
        speed: 1.,
        ..default()
    };
    if let Some(token) = &args.watch_token {
        viewer.live_only = true;
        app.insert_resource(link::Stream::Pending(token.clone()));
    } else if let Some(file) = args.observe_save.as_ref() {
        if let Err(e) = archive(file, &mut viewer, args) {
            #[cfg(not(target_arch = "wasm32"))]
            eprintln!("Observer: {e}");
            #[cfg(target_arch = "wasm32")]
            bridge::observer_error(match e.kind() {
                io::ErrorKind::NotFound => {
                    "This save is no longer available. Open another replay from the game."
                }
                io::ErrorKind::PermissionDenied => {
                    "Enable storage for this site and reopen the replay from the game."
                }
                _ => {
                    "This replay could not be opened. The save may be damaged or from an incompatible version."
                }
            });
            return ExitCode::FAILURE;
        }
    } else {
        #[cfg(target_arch = "wasm32")]
        app.insert_resource(InputPipe);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tx, rx) = mpsc::sync_channel(32);
            app.insert_resource(InputPipe(Mutex::new(rx)));
            std::thread::spawn(move || {
                let mut input = io::stdin().lock();
                let Ok(initial) = bridge::read_initial(&mut input) else {
                    return;
                };
                if tx.send(LiveUpdate::Frames(initial)).is_err() {
                    return;
                }
                while let Ok(update) = bridge::read_live(&mut input) {
                    if tx.send(update).is_err() {
                        break;
                    }
                }
            });
        }
    }
    let cards = crate::data_update::CardData::init(&crate::data_update::DataOptions {
        profile_dir: &profile.dir,
        explicit_dir: args.data_dir.is_some(),
        bundle_only: false,
        pack_dir: pack_dir.as_deref(),
        no_pack: args.no_pack,
        offline: true,
        headless: true,
        check_updates: false,
    });
    let pack = Pack::new(pack_dir, cards.own().clone());
    let mut settings = crate::data_update::AppSettings::default();
    #[cfg(not(target_arch = "wasm32"))]
    {
        settings.graphics.preset = crate::data_update::GraphicsPreset::Low;
    }
    #[cfg(target_arch = "wasm32")]
    {
        // A replay uses the same local graphics as the table. The viewer never
        // writes the player's settings or shares its adaptive quality state.
        settings.graphics = crate::data_update::AppSettings::load(&profile.dir).graphics;
    }
    let (w, h) = args.size.unwrap_or((1280, 720));
    let lens = Lens {
        rect: overlay::bounds(w as f32, h as f32, false),
        focus: None,
        flipped: false,
        zoom: 1.,
    };
    app.insert_resource(EguiGlobalSettings {
        auto_create_primary_context: false,
        ..default()
    })
    .add_plugins((
        EguiPlugin::default(),
        bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
        crate::media::MediaPlugin,
        crate::table::ObserverTablePlugin,
        crate::tokens_ui::TokenDiscsPlugin,
    ))
    .init_resource::<Game>()
    .insert_resource(SymbolFont::from_pack(&pack))
    .insert_resource(pack)
    .insert_resource(settings)
    .insert_resource(UiClock {
        frozen: args.target_frame().is_some(),
        enabled: !crate::mobile::touch_ui(),
    })
    .insert_resource(lens)
    .insert_resource(viewer)
    .add_systems(
        PreUpdate,
        (ingest, controls.after(bevy::input::InputSystems), advance).chain(),
    )
    .add_systems(EguiPrimaryContextPass, overlay::draw);
    if let Some(frame) = args.target_frame() {
        app.add_plugins(crate::capture::CapturePlugin(
            crate::capture::CaptureConfig {
                frame,
                screenshot: args.screenshot.clone(),
            },
        ));
    }
    match app.run() {
        AppExit::Success => ExitCode::SUCCESS,
        AppExit::Error(c) => ExitCode::from(c.get()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_replay_only_accepts_local_public_saves() {
        use std::path::Path;
        assert!(valid_archive_path(Path::new(
            "profile/saves/host-123.icesave"
        )));
        for path in [
            "profile/host.key",
            "profile/saves/host-123.icesecret",
            "profile/saves/../host.icesave",
            "pack/data/file.icesave",
            "/profile/saves/file.icesave",
        ] {
            assert!(!valid_archive_path(Path::new(path)));
        }
    }
    fn packet(round: u16) -> Packet {
        let mut state = icewing_core::GameState::new(Default::default());
        state.round = round;
        bridge::Projection::new(state, &PlayerNames::default()).current()
    }

    #[test]
    fn nicknames_follow_the_save_only_for_the_same_game() {
        use icewing_core::state::GameId;
        let path = std::env::temp_dir().join(format!("ice-names-{}.icesave", std::process::id()));
        let mut names = PlayerNames::default();
        names.set(PlayerId::Host, "Aurora");
        names.set(PlayerId::Guest, "Zenith");
        let id = GameId([3; 16]);
        record_names(&path, &icewing_core::GameState::new(id), &names);
        assert_eq!(replay_names(&path, id, None), names);
        assert_eq!(
            replay_names(&path, id, Some("R|B")).get(PlayerId::Guest),
            "B"
        );
        assert_eq!(
            replay_names(&path, GameId([2; 16]), None).get(PlayerId::Host),
            "Red Squadron"
        );
        let _ = std::fs::remove_file(path.with_extension("iceplayers"));
    }

    #[test]
    fn replay_does_not_pause_the_underlying_match() {
        let mut d = Director {
            speed: 1.,
            ..default()
        };
        d.push(packet(1));
        d.seek(0);
        d.push(packet(2));
        d.push(packet(3));
        assert_eq!(d.history[d.cursor].frame.state.round, 1);
        d.play();
        d.next(2.);
        assert_eq!(d.history[d.cursor].frame.state.round, 2);
        d.live();
        assert_eq!(d.history[d.cursor].frame.state.round, 3);
        d.push(packet(4));
        assert_eq!(d.history[d.cursor].frame.state.round, 4);
        d.recent();
        assert_eq!(d.cursor, 0);
        assert!(d.catching_up);
        d.next(2.);
        assert_eq!(d.cursor, 1);
    }

    #[test]
    fn replay_stats_follow_the_cursor_and_open_automatically_at_the_final_score() {
        use crate::{
            game::GameCmd,
            script::{Script, Step},
        };
        use icewing_core::{
            Action, GameState, execute,
            fair::{Secrets, contribute},
            rules::{self, mission},
            state::DieColor,
        };
        let script = Script::parse(include_str!("../../../docs/scripts/e12b-no-pack.ron")).unwrap();
        let mut st = GameState::new(Default::default());
        let mut save = SaveFile::new(st.clone(), vec![]);
        let mut secrets = Secrets::new(st.game_id);
        let mut append = |st: &mut GameState, actor, action| {
            save.log_since_snapshot
                .push(execute(st, actor, action).unwrap().0);
        };
        for step in script.steps {
            let (who, step) = match step {
                Step::Guest(step) => (PlayerId::Guest, *step),
                step => (PlayerId::Host, step),
            };
            match step {
                Step::Act(Action::SetPhase { phase, .. }) => append(
                    &mut st,
                    who,
                    Action::SetPhase {
                        phase,
                        round: mission::LAST_ROUND,
                    },
                ),
                Step::Act(a) => append(&mut st, who, a),
                Step::Engage { ship, target, .. } => {
                    append(
                        &mut st,
                        who,
                        Action::Engage {
                            ship,
                            target,
                            weapon: Default::default(),
                        },
                    );
                    break;
                }
                _ => {}
            }
        }
        while let Some(cmd) = crate::ui2::combat::advance(&st) {
            let who = rules::step_player(&st).unwrap();
            match cmd {
                GameCmd::Propose(a) => append(&mut st, who, a),
                GameCmd::Roll(specs) => {
                    for spec in specs {
                        let roll = st.next_roll;
                        let seed_a = [roll as u8; 32];
                        append(&mut st, who, secrets.commit_roll(spec, seed_a));
                        append(&mut st, who.opponent(), contribute(roll, [44; 32]));
                        append(&mut st, who, Action::RollReveal { roll, seed_a });
                    }
                }
                _ => panic!("unexpected combat step"),
            }
        }
        if st.ship(2).is_some_and(|ship| !ship.engaged) {
            append(&mut st, PlayerId::Guest, Action::Pass { ship: 2 });
        }
        append(&mut st, PlayerId::Host, Action::NextPhase);
        append(&mut st, PlayerId::Host, Action::NextPhase);
        assert!(save.checked_restore().unwrap().mission.finished());
        let mut viewer = Director::default();
        let names = PlayerNames::default();
        viewer.load_replay(save.clone(), &names).unwrap();
        viewer.live();
        let totals = viewer.visible_stats().unwrap();
        assert_eq!(totals.players(DieColor::Red).map(|c| c.dice), [3, 0]);
        assert_eq!(totals.players(DieColor::Green).map(|c| c.dice), [0, 2]);
        viewer.seek(viewer.last() - 1);
        assert!(viewer.visible_stats().is_none());
        viewer.live();
        assert!(viewer.visible_stats().is_some());
        save.log_since_snapshot.pop();
        viewer.load_replay(save, &names).unwrap();
        viewer.live();
        assert!(viewer.visible_stats().is_none());
        viewer.show_stats = true;
        assert_eq!(viewer.replay_totals.len(), viewer.history.len());
        let dice = |viewer: &Director| {
            [DieColor::Red, DieColor::Green].map(|color| {
                viewer
                    .visible_stats()
                    .unwrap()
                    .players(color)
                    .map(|c| c.dice)
            })
        };
        assert_eq!(dice(&viewer), [[3, 0], [0, 2]]);
        let attack_only = (0..viewer.last())
            .find(|&frame| {
                viewer.seek(frame);
                dice(&viewer) == [[3, 0], [0, 0]]
            })
            .expect("attack visible before the defense roll");
        viewer.seek(0);
        assert_eq!(dice(&viewer), [[0, 0], [0, 0]]);
        let mut game = Game::default();
        let mut lens = test_lens();
        let mut cut = crate::table::ObserverCut(false);
        viewer.present(&mut game, &mut lens, &mut cut);
        viewer.seek(attack_only);
        assert!(viewer.visible_stats().is_none());
        viewer.present(&mut game, &mut lens, &mut cut);
        assert_eq!(dice(&viewer), [[3, 0], [0, 0]]);
        viewer.clean = true;
        assert!(viewer.visible_stats().is_none());
        viewer.clean = false;
        viewer.replay = false;
        assert!(viewer.visible_stats().is_none());
    }

    fn test_lens() -> Lens {
        Lens {
            rect: overlay::bounds(1280., 720., false),
            focus: None,
            flipped: false,
            zoom: 1.,
        }
    }

    #[test]
    fn shared_link_keeps_cue_text_and_releases_old_frames_after_animation() {
        let mut d = Director {
            live_only: true,
            ..default()
        };
        let mut lens = test_lens();
        let mut game = Game::default();
        let mut cut = crate::table::ObserverCut(false);
        d.push(packet(1));
        d.present(&mut game, &mut lens, &mut cut);
        let first = Arc::downgrade(d.shown.as_ref().unwrap());
        assert!(cut.0);
        cut.0 = false;
        for round in 2..=30 {
            let mut p = packet(round);
            p.frame.cue = Some(public::Cue {
                kind: public::Kind::Action,
                actor: Some(1),
                target: None,
                title: "Focus".into(),
                detail: String::new(),
                maneuver: None,
                difficulty: None,
                action: None,
            });
            d.push(p);
            d.present(&mut game, &mut lens, &mut cut);
            assert!(!cut.0);
        }
        assert!(first.upgrade().is_none());
        assert_eq!(d.history.len(), 1);
        assert_eq!(d.recent.len(), MAX_RECENT);
        assert_eq!(d.recent[0].title, "R30  ·  Focus");
        d.seek(0);
        assert!(!d.paused);
        d.push(packet(31));
        d.push(packet(32));
        d.present(&mut game, &mut lens, &mut cut);
        assert!(cut.0);
        assert_eq!(d.shown.unwrap().frame.state.round, 32);
    }

    #[test]
    fn shared_link_ignores_playback_keys_but_accepts_camera_controls() {
        let mut app = App::new();
        let mut keys = ButtonInput::default();
        for key in [
            KeyCode::Space,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::KeyR,
            KeyCode::Digit3,
            KeyCode::KeyF,
            KeyCode::Tab,
        ] {
            keys.press(key);
        }
        app.insert_resource(keys)
            .insert_resource(test_lens())
            .insert_resource(Director {
                live_only: true,
                speed: 1.,
                ..default()
            })
            .add_systems(Update, controls);
        app.update();
        let d = app.world().resource::<Director>();
        assert!(d.controls);
        assert!(app.world().resource::<Lens>().flipped);
        assert!(!d.paused && !d.catching_up && !d.focus_frame);
        assert_eq!(d.speed, 1.);
    }

    #[test]
    fn paused_live_history_is_bounded_and_can_resume_after_eviction() {
        let mut d = Director {
            speed: 1.,
            ..default()
        };
        d.push(packet(1));
        d.seek(0);
        for i in 2..=(MAX_HISTORY + 6) {
            d.push(packet(i as u16));
        }
        assert_eq!(d.history.len(), MAX_HISTORY);
        assert_eq!(d.history[d.cursor].frame.state.round, 7);
        d.live();
        assert_eq!(d.cursor, MAX_HISTORY - 1);
        assert!(!d.paused);
    }

    #[test]
    fn observer_command_line_never_starts_a_network_player() {
        for flag in ["--host", "--observer", "--live"] {
            assert!(Args::parse(["--observer-pipe", flag].into_iter().map(String::from)).is_err());
        }
        let args = Args::parse(
            ["--observe-save", "match.icesave", "--size", "1920x1080"]
                .into_iter()
                .map(String::from),
        )
        .unwrap();
        assert!(args.view_only());
    }
}
