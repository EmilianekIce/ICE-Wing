//! Adapter for the browser page. Only the trusted local launcher selects an observer.
use bevy::{prelude::*, window::WindowResolution};
use bevy_egui::{PrimaryEguiContext, egui, input::EguiInputEvent};
use wasm_bindgen::prelude::*;

pub use icewing_web_io::read;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = icewingMode)]
    fn mode() -> String;
    #[wasm_bindgen(js_name = icewingAssetRoot)]
    pub fn asset_root() -> String;
    #[wasm_bindgen(js_name = icewingReady)]
    fn reveal();
    #[wasm_bindgen(js_name = icewingResolution)]
    pub fn set_resolution(low: bool, potato: bool, lobby: bool);
    #[wasm_bindgen(js_name = icewingSoftware)]
    pub fn software_renderer() -> bool;
    #[wasm_bindgen(js_name = icewingPaste)]
    pub fn paste(field: &str, clicked: bool) -> Option<String>;
    #[wasm_bindgen(js_name = icewingSelectAll)]
    fn select_all_requested() -> bool;
}

// When Control is pressed and released within a single slow frame the Bevy
// modifier snapshot no longer reflects the state at keydown. Preserve Ctrl+A.
pub fn selection_shortcut(
    context: Query<Entity, With<PrimaryEguiContext>>,
    mut input: MessageWriter<EguiInputEvent>,
) {
    if select_all_requested()
        && let Ok(context) = context.single()
    {
        for pressed in [true, false] {
            input.write(EguiInputEvent {
                context,
                event: egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
            });
        }
    }
}

pub fn args() -> crate::args::Args {
    let mode = mode();
    crate::args::Args {
        offline: true, // Card data comes from the same immutable bundle as the program.
        observer_pipe: mode == "live",
        observe_save: mode
            .strip_prefix("profile/saves/")
            .filter(|file| file.ends_with(".icesave") && !file.contains(['/', '\\']))
            .map(|_| mode.as_str().into()),
        ..Default::default()
    }
}

pub fn resolution() -> WindowResolution {
    let (w, h) = web_sys::window()
        .and_then(|win| {
            Some((
                win.inner_width().ok()?.as_f64()?,
                win.inner_height().ok()?.as_f64()?,
            ))
        })
        .unwrap_or((1280., 720.));
    WindowResolution::new(w as u32, h as u32)
}

// Let the renderer initialize before removing the page's launch screen.
pub fn ready(mut frame: Local<u8>) {
    if *frame < 5 {
        *frame += 1;
        if *frame == 5 {
            reveal();
        }
    }
}
