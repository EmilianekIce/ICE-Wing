//! Tryb bez oczu: zrzut ekranu w zadanej klatce i wyjście z kodem 0.
//!
//! Zrzut czeka dodatkowo, aż grafiki z paczki się wczytają (najwyżej `MAX_WAIT_FRAMES` klatek),
//! kroki gry ze skryptu się skończą (każdy ma własny limit czasu) i animacje statków
//! oraz kości staną.
//! Skrypt zakończony błędem daje po zrzucie kod wyjścia 6.

use std::path::PathBuf;

use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};

use crate::dice3d::DiceTable;
use crate::media::{MAX_WAIT_FRAMES, MediaReady};
use crate::script::ScriptRunner;
use crate::table::{ShipAnim, Still};

/// Kod wyjścia, gdy kroki skryptu się nie udały.
const SCRIPT_FAILED_EXIT: u8 = 6;

fn exit_code(runner: Option<&ScriptRunner>) -> AppExit {
    match runner.and_then(|r| r.failed.as_ref()) {
        Some(e) => {
            error!("script failed: {e}");
            AppExit::from_code(SCRIPT_FAILED_EXIT)
        }
        None => AppExit::Success,
    }
}

/// Ile klatek po zleceniu zrzutu czekamy na jego zapis, zanim uznamy to za błąd.
const SCREENSHOT_TIMEOUT_FRAMES: u32 = 600;

#[derive(Resource, Debug, Clone)]
pub struct CaptureConfig {
    /// Klatka zrzutu albo wyjścia.
    pub frame: u32,
    /// Ścieżka PNG; `None` = tylko wyjście po `frame` klatkach.
    pub screenshot: Option<PathBuf>,
}

#[derive(Resource, Default)]
struct CaptureState {
    requested_at: Option<u32>,
    // Opcjonalna seria diagnostyczna PNG jednego potwierdzonego zdarzenia.
    steps: u32,
    index: u32,
}

pub struct CapturePlugin(pub CaptureConfig);

impl Plugin for CapturePlugin {
    fn build(&self, app: &mut App) {
        let steps = std::env::var("ICEWING_TABLE_STEPS")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|n| (1..=240).contains(n))
            .unwrap_or(0);
        app.insert_resource(self.0.clone())
            .insert_resource(CaptureState { steps, ..default() })
            .add_systems(Last, drive_capture);
    }
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn drive_capture(
    mut commands: Commands,
    frames: Res<FrameCount>,
    config: Res<CaptureConfig>,
    mut state: ResMut<CaptureState>,
    mut exit: MessageWriter<AppExit>,
    ready: Res<MediaReady>,
    runner: Option<Res<ScriptRunner>>,
    anims: Query<(), (With<ShipAnim>, Without<crate::table::FrozenFlight>)>,
    dice: Option<Res<DiceTable>>,
    still: Option<Res<Still>>,
) {
    let frame = frames.0;
    if frame < config.frame {
        return;
    }
    let script_busy = runner.as_ref().is_some_and(|r| !r.done)
        || !anims.is_empty()
        || dice.is_some_and(|d| !d.all_settled());
    if state.requested_at.is_none() && script_busy {
        return;
    }
    if state.requested_at.is_none() && !ready.0 {
        if frame < config.frame + MAX_WAIT_FRAMES {
            return;
        }
        warn!("grafiki nie wczytały się w {MAX_WAIT_FRAMES} klatek; zrzut mimo to");
    }
    let Some(path) = &config.screenshot else {
        info!("--exit-after {}: koniec", config.frame);
        exit.write(exit_code(runner.as_deref()));
        return;
    };
    let series = state.steps > 0 && still.is_some_and(|s| *s != Still::None);
    let path = if series {
        path.with_extension("frames")
            .join(format!("{:03}.png", state.index))
    } else {
        path.clone()
    };
    match state.requested_at {
        None => {
            if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty())
                && let Err(e) = std::fs::create_dir_all(dir)
            {
                error!("nie można utworzyć {}: {e}", dir.display());
                exit.write(AppExit::from_code(3));
                return;
            }
            // Stary plik usuwamy, żeby po zapisie móc sprawdzić, że powstał nowy.
            if let Err(e) = std::fs::remove_file(&path)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                error!("nie można usunąć starego {}: {e}", path.display());
                exit.write(AppExit::from_code(3));
                return;
            }
            state.requested_at = Some(frame);
            let mut save = save_to_disk(path.clone());
            commands.spawn(Screenshot::primary_window()).observe(
                move |captured: On<ScreenshotCaptured>,
                      mut exit: MessageWriter<AppExit>,
                      runner: Option<Res<ScriptRunner>>,
                      mut state: ResMut<CaptureState>,
                      mut still: Option<ResMut<Still>>| {
                    // `save_to_disk` zapisuje plik synchronicznie w obserwatorze
                    // i tylko loguje błąd, więc sprawdzamy wynik sami.
                    save(captured);
                    if path.is_file() {
                        if series
                            && state.index < state.steps
                            && let Some(s) = &mut still
                        {
                            state.index += 1;
                            s.seek(state.index as f32 / state.steps as f32);
                            state.requested_at = None;
                        } else {
                            exit.write(exit_code(runner.as_deref()));
                        }
                    } else {
                        error!("zrzut nie został zapisany: {}", path.display());
                        exit.write(AppExit::from_code(5));
                    }
                },
            );
        }
        Some(at) if frame - at > SCREENSHOT_TIMEOUT_FRAMES => {
            error!("zrzut ekranu nie dotarł w {SCREENSHOT_TIMEOUT_FRAMES} klatek");
            exit.write(AppExit::from_code(4));
        }
        Some(_) => {}
    }
}
