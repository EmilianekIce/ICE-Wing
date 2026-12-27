//! Aktualizacja programu w tle. Działająca partia pozostaje na bieżącej wersji.

use std::thread::{Builder, JoinHandle};

use bevy::prelude::Resource;

use crate::args::Args;
use crate::data_update::AppSettings;

#[derive(Resource)]
pub enum AppUpdate {
    Off,
    Running(JoinHandle<Result<Option<String>, String>>),
    Current,
    Installed(String),
    Failed(String),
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
        if !Self::enabled(args, settings) {
            return Self::Off;
        }
        match Builder::new()
            .name("icewing-update".into())
            .spawn(icewing_update::release::install_latest)
        {
            Ok(worker) => Self::Running(worker),
            Err(error) => Self::Failed(error.to_string()),
        }
    }

    /// Odbieramy wynik tylko na ekranie startowym, bez blokowania klatki na pobieranie.
    pub fn poll(&mut self) {
        if let Self::Running(worker) = self
            && worker.is_finished()
            && let Self::Running(worker) = std::mem::replace(self, Self::Off)
        {
            *self = match worker.join() {
                Ok(Ok(Some(version))) => Self::Installed(version),
                Ok(Ok(None)) => Self::Current,
                Ok(Err(error)) => Self::Failed(error),
                Err(_) => Self::Failed("Update thread stopped".into()),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
