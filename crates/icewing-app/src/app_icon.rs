//! Wspólny znak okna gry i osobnego procesu obserwatora, również bez paczki.

use bevy::{ecs::system::NonSendMarker, prelude::*, window::WindowCreated, winit::WINIT_WINDOWS};
use winit::window::{BadIcon, Icon};

#[cfg(any(all(target_os = "linux", feature = "portable"), test))]
pub mod desktop;

#[cfg(any(target_os = "linux", test))]
pub const APP_ID: &str = "io.github.EmilianekIce.ICEWing";

pub fn set_window_icon(mut created: MessageReader<WindowCreated>, _main_thread: NonSendMarker) {
    for event in created.read() {
        WINIT_WINDOWS.with_borrow(|windows| {
            if let Some(window) = windows.get_window(event.window)
                && let Err(error) = apply(window)
            {
                warn!("Could not set the ICE-Wing window icon: {error}");
            }
        });
    }
}

#[cfg(windows)]
fn apply(window: &winit::window::Window) -> Result<(), BadIcon> {
    use winit::dpi::PhysicalSize;
    use winit::platform::windows::{IconExtWindows, WindowExtWindows};

    // Zasób nr 1 w pliku EXE zawiera również rozmiary dla większych DPI.
    let load = |logical: f64| {
        let px = (window.scale_factor() * logical).round() as u32;
        Icon::from_resource(1, Some(PhysicalSize::new(px, px)))
    };
    window.set_window_icon(Some(load(16.)?));
    window.set_taskbar_icon(Some(load(32.)?));
    Ok(())
}

#[cfg(all(test, windows))]
#[test]
fn executable_contains_the_icon_for_both_taskbar_and_caption() {
    use winit::{dpi::PhysicalSize, platform::windows::IconExtWindows};
    for size in [16, 32, 256] {
        Icon::from_resource(1, Some(PhysicalSize::new(size, size))).unwrap();
    }
}

#[cfg(target_os = "linux")]
fn apply(window: &winit::window::Window) -> Result<(), BadIcon> {
    let pixels = include_bytes!(concat!(env!("OUT_DIR"), "/icewing.rgba"));
    window.set_window_icon(Some(Icon::from_rgba(pixels.to_vec(), 128, 128)?));
    Ok(())
}
