//! Aktualizacja przed rozpoczęciem sesji. Po instalacji uruchamiamy nowy program.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, mpsc};
use std::thread::Builder;

use bevy::prelude::{AppExit, MessageWriter, Res, ResMut, Resource};

use crate::args::Args;
use crate::data_update::AppSettings;

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    Checking,
    Current,
    Downloading { version: String, percent: u8 },
    Installed(String),
    Failed(String),
    RestartFailed { version: String, error: String },
}

enum Event {
    Progress { version: String, percent: u8 },
    Finished(Result<Option<(String, PathBuf)>, String>),
}

#[derive(Resource)]
pub struct AppUpdate {
    pub status: Status,
    pub popup: bool,
    events: Option<Mutex<mpsc::Receiver<Event>>>,
}

pub fn session_ready(update: Res<AppUpdate>) -> bool {
    !update.blocks_start()
}

pub fn poll_update(mut update: ResMut<AppUpdate>, mut exit: MessageWriter<AppExit>) {
    if update.poll(|exe| {
        restart_command(exe, std::env::args_os())
            .spawn()
            .map(|_| ())
    }) {
        exit.write(AppExit::Success);
    }
}

fn restart_command(exe: &Path, args: impl Iterator<Item = std::ffi::OsString>) -> Command {
    let mut command = Command::new(exe);
    command.args(args.skip(1));
    command
}

impl AppUpdate {
    pub fn blocks_start(&self) -> bool {
        !matches!(
            self.status,
            Status::Off | Status::Current | Status::Failed(_)
        )
    }

    fn enabled(args: &Args, settings: &AppSettings) -> bool {
        settings.auto_update_app
            && !args.offline
            && !args.scripted()
            && args.ui_gallery.is_none()
            && args.exit_after.is_none()
    }

    pub fn start(args: &Args, settings: &AppSettings) -> Self {
        let mut update = Self {
            status: Status::Off,
            popup: false,
            events: None,
        };
        if Self::enabled(args, settings) {
            let (tx, rx) = mpsc::channel();
            let worker = Builder::new().name("icewing-update".into()).spawn(move || {
                let result =
                    icewing_update::release::install_latest_for_restart(|version, percent| {
                        let _ = tx.send(Event::Progress {
                            version: version.into(),
                            percent,
                        });
                    });
                let _ = tx.send(Event::Finished(result));
            });
            match worker {
                Ok(_) => {
                    update.status = Status::Checking;
                    update.events = Some(Mutex::new(rx));
                }
                Err(error) => update.status = Status::Failed(error.to_string()),
            }
        }
        update
    }

    /// Tylko wynik instalatora może wywołać restart. Podgląd okna ze skryptu
    /// lub 100% pobrania przed weryfikacją pliku nie wystarczą.
    fn poll(&mut self, launch: impl FnOnce(&Path) -> std::io::Result<()>) -> bool {
        let Some(events) = self.events.as_mut() else {
            return false;
        };
        let events = events.get_mut().unwrap();
        let result = loop {
            match events.try_recv() {
                Ok(Event::Progress { version, percent }) => {
                    self.status = Status::Downloading { version, percent };
                    self.popup = true;
                }
                Ok(Event::Finished(result)) => break result,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => {
                    break Err("Update thread stopped".into());
                }
            }
        };
        self.events = None;
        self.status = match result {
            Ok(Some((version, exe))) => {
                self.popup = true;
                match launch(&exe) {
                    Ok(()) => Status::Installed(version),
                    Err(error) => Status::RestartFailed {
                        version,
                        error: error.to_string(),
                    },
                }
            }
            Ok(None) => Status::Current,
            Err(error) => Status::Failed(error),
        };
        matches!(self.status, Status::Installed(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checking() -> (AppUpdate, mpsc::Sender<Event>) {
        let (tx, rx) = mpsc::channel();
        (
            AppUpdate {
                status: Status::Checking,
                popup: false,
                events: Some(Mutex::new(rx)),
            },
            tx,
        )
    }

    fn download(percent: u8) -> Event {
        Event::Progress {
            version: "2.0.0".into(),
            percent,
        }
    }

    fn no_launch(_: &Path) -> std::io::Result<()> {
        panic!("unexpected restart")
    }

    #[test]
    fn routine_checks_release_the_session_without_a_popup() {
        for result in [Ok(None), Err("offline".into())] {
            let (mut update, tx) = checking();
            assert!(update.blocks_start());
            assert!(!update.poll(no_launch));
            tx.send(Event::Finished(result)).unwrap();
            assert!(!update.poll(no_launch));
            assert!(!update.blocks_start());
            assert!(!update.popup);
        }
    }

    #[test]
    fn failed_install_or_stopped_thread_allows_play_without_restart() {
        for disconnected in [false, true] {
            let (mut update, tx) = checking();
            tx.send(download(0)).unwrap();
            tx.send(download(100)).unwrap();
            assert!(!update.poll(no_launch));
            assert!(update.popup && update.blocks_start());
            if !disconnected {
                tx.send(Event::Finished(Err("checksum".into()))).unwrap();
            }
            drop(tx);
            assert!(!update.poll(no_launch));
            assert!(matches!(update.status, Status::Failed(_)));
            assert!(update.popup && !update.blocks_start());
        }
    }

    #[test]
    fn verified_install_before_first_frame_launches_the_replacement_once() {
        let (mut update, tx) = checking();
        let exe = Path::new("My Games/ICE Wing");
        tx.send(download(0)).unwrap();
        tx.send(Event::Finished(Ok(Some(("2.0.0".into(), exe.into())))))
            .unwrap();
        drop(tx);
        assert!(update.poll(|path| {
            assert_eq!(path, exe);
            Ok(())
        }));
        assert!(matches!(update.status, Status::Installed(_)));
        assert!(update.blocks_start());
        assert!(!update.poll(no_launch));
    }

    #[test]
    fn failed_launch_keeps_the_old_game_blocked_without_retrying() {
        let (mut update, tx) = checking();
        tx.send(Event::Finished(Ok(Some(("2.0.0".into(), "exe".into())))))
            .unwrap();
        assert!(!update.poll(|_| Err(std::io::ErrorKind::PermissionDenied.into())));
        assert!(matches!(update.status, Status::RestartFailed { .. }));
        assert!(update.blocks_start() && update.popup);
        assert!(!update.poll(no_launch));
    }

    #[test]
    fn restart_preserves_launch_options_and_profile_as_separate_arguments() {
        let exe = Path::new("My Games/ICE Wing");
        let args = [
            "old",
            "--data-dir",
            "folder z ł",
            "--join",
            "invite",
            "--name",
            "A & B",
        ];
        let cmd = restart_command(exe, args.into_iter().map(Into::into));
        assert_eq!(cmd.get_program(), exe);
        assert!(
            cmd.get_args()
                .eq(args[1..].iter().map(std::ffi::OsStr::new))
        );
    }

    #[test]
    fn session_command_waits_for_update_check_even_when_set_on_the_command_line() {
        use crate::game::{GameCmd, GameInbox};
        use bevy::prelude::{App, IntoScheduleConfigs, PreUpdate, Update};

        let (update, tx) = checking();
        let mut app = App::new();
        app.insert_resource(update)
            .insert_resource(GameInbox(vec![GameCmd::Host { load: None }]))
            .add_systems(PreUpdate, poll_update)
            .add_systems(
                Update,
                (|mut inbox: ResMut<GameInbox>| inbox.0.clear()).run_if(session_ready),
            );
        app.update();
        assert_eq!(app.world().resource::<GameInbox>().0.len(), 1);
        tx.send(Event::Finished(Ok(None))).unwrap();
        app.update();
        assert!(app.world().resource::<GameInbox>().0.is_empty());
    }

    #[test]
    fn no_background_job_when_disabled_or_automated() {
        let settings = AppSettings::default();
        assert!(AppUpdate::enabled(&Args::default(), &settings));
        for options in [
            &["--offline"][..],
            &["--script", "s.ron"],
            &["--screenshot", "x.png"],
            &["--script", "s.ron", "--live", "--data-dir", "profile"],
            &["--ui-gallery", "mock"],
            &["--exit-after", "5"],
        ] {
            let args = Args::parse(options.iter().map(|s| s.to_string())).unwrap();
            assert!(!AppUpdate::enabled(&args, &settings));
        }
        let disabled = AppSettings {
            auto_update_app: false,
            ..settings
        };
        assert!(!AppUpdate::enabled(&Args::default(), &disabled));
    }
}
