//! Aktualizacja programu w tle. Działająca partia pozostaje na bieżącej wersji.

use std::sync::{Mutex, mpsc};
use std::thread::Builder;

use bevy::prelude::Resource;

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
}

#[derive(Resource)]
pub struct AppUpdate {
    pub status: Status,
    pub popup: bool,
    events: Option<Mutex<mpsc::Receiver<Status>>>,
}

impl AppUpdate {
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
                    icewing_update::release::install_latest_with_progress(|version, percent| {
                        let _ = tx.send(Status::Downloading {
                            version: version.into(),
                            percent,
                        });
                    });
                let _ = tx.send(match result {
                    Ok(Some(version)) => Status::Installed(version),
                    Ok(None) => Status::Current,
                    Err(error) => Status::Failed(error),
                });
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

    /// Nowe powiadomienie tylko na początku i na końcu rzeczywistej aktualizacji.
    /// Ukrycie okna w czasie pobierania obowiązuje do wyniku instalacji.
    pub fn poll(&mut self) -> bool {
        let Some(events) = self.events.as_mut() else {
            return false;
        };
        let events = events.get_mut().unwrap();
        let mut notify = false;
        loop {
            let next = match events.try_recv() {
                Ok(status) => status,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Status::Failed("Update thread stopped".into())
                }
            };
            let downloading = matches!(next, Status::Downloading { .. });
            notify |= downloading != matches!(self.status, Status::Downloading { .. });
            self.status = next;
            if !downloading {
                self.events = None;
                break;
            }
        }
        self.popup |= notify;
        notify
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checking() -> (AppUpdate, mpsc::Sender<Status>) {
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

    fn download(percent: u8) -> Status {
        Status::Downloading {
            version: "2.0.0".into(),
            percent,
        }
    }

    #[test]
    fn routine_checks_do_not_open_a_popup() {
        for result in [Status::Current, Status::Failed("offline".into())] {
            let (mut update, tx) = checking();
            assert!(!update.poll());
            tx.send(result).unwrap();
            assert!(!update.poll());
            assert!(!update.popup);
        }
    }

    #[test]
    fn background_download_reopens_once_for_install_result() {
        for result in [
            Status::Installed("2.0.0".into()),
            Status::Failed("checksum".into()),
        ] {
            let (mut update, tx) = checking();
            tx.send(download(0)).unwrap();
            assert!(update.poll() && update.popup);
            update.popup = false;
            tx.send(download(25)).unwrap();
            tx.send(download(100)).unwrap();
            assert!(!update.poll() && !update.popup);
            assert_eq!(update.status, download(100));
            tx.send(result).unwrap();
            assert!(update.poll() && update.popup);
            assert!(!update.poll() && update.popup);
            update.popup = false;
            assert!(!update.poll() && !update.popup);
        }
    }

    #[test]
    fn result_before_first_frame_still_opens_the_popup() {
        let (mut update, tx) = checking();
        tx.send(download(0)).unwrap();
        tx.send(Status::Installed("2.0.0".into())).unwrap();
        drop(tx);
        assert!(update.poll() && update.popup);
        assert!(matches!(update.status, Status::Installed(_)));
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
