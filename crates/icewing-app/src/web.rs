//! The opener selects local replays. A shared URL only selects a live viewer.
use bevy::{prelude::*, window::WindowResolution};
use bevy_egui::{PrimaryEguiContext, egui, input::EguiInputEvent};
use wasm_bindgen::prelude::*;

pub use icewing_web_io::read;

pub const PACK_DIR: &str = "pack";

// One immutable snapshot per page. Hand over even a failed validation so
// CardData can report it through the normal logger after Bevy starts.
type Bundle = Result<icewing_update::Active, icewing_update::StoreError>;
thread_local! {
    static PREPARED: std::cell::Cell<Option<Bundle>> = const { std::cell::Cell::new(None) };
}

pub fn prepare_bundle() {
    PREPARED.set(Some(icewing_update::Store::from_bundle(PACK_DIR.as_ref())));
}

pub fn bundle(root: &std::path::Path) -> Bundle {
    if root == std::path::Path::new(PACK_DIR)
        && let Some(data) = PREPARED.take()
    {
        return data;
    }
    icewing_update::Store::from_bundle(root)
}

#[wasm_bindgen(js_name = startGame)]
pub fn start_game() {
    crate::run();
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = icewingPhone)]
    pub fn phone() -> bool;
    #[wasm_bindgen(js_name = icewingTouch)]
    pub fn touch() -> bool;
    #[wasm_bindgen(js_name = icewingEdit)]
    pub fn edit(id: u32, text: Option<&str>) -> Option<String>;
    #[wasm_bindgen(js_name = icewingCopy)]
    pub fn copy(text: &str);
    #[wasm_bindgen(js_name = icewingMode)]
    fn mode() -> String;
    #[wasm_bindgen(js_name = icewingObserverLink)]
    pub fn observer_link(token: &str) -> String;
    #[wasm_bindgen(js_name = icewingOpenPractice)]
    pub fn open_practice() -> bool;
    #[wasm_bindgen(js_name = icewingClosePractice)]
    pub fn close_practice();
    #[wasm_bindgen(js_name = icewingAssetRoot)]
    pub fn asset_root() -> String;
    #[wasm_bindgen(js_name = icewingReady)]
    fn reveal();
    #[wasm_bindgen(js_name = icewingMenuImage)]
    pub fn menu_image(index: usize, width: usize, height: usize) -> Option<Vec<u8>>;
    #[wasm_bindgen(js_name = icewingResolution)]
    pub fn set_resolution(height: u32);
    #[wasm_bindgen(js_name = icewingMarkResume)]
    fn mark(path: &str, resumable: bool);
    #[wasm_bindgen(js_name = icewingLaunchSection)]
    pub fn launch_section() -> String;
    #[wasm_bindgen(js_name = icewingLaunchQuality)]
    fn launch_quality() -> String;
    #[wasm_bindgen(js_name = icewingDisplayHeight)]
    pub fn display_height() -> f32;
    #[wasm_bindgen(js_name = icewingSoftware)]
    pub fn software_renderer() -> bool;
    #[wasm_bindgen(js_name = icewingPaste)]
    pub fn paste(field: &str, clicked: bool) -> Option<String>;
    #[wasm_bindgen(js_name = icewingSelectAll)]
    fn select_all_requested() -> bool;
}

/// Only a hint for the launch page. The game rechecks the local save before resuming.
pub fn mark_resume(path: &std::path::Path, resumable: bool) {
    if let Some(path) = path.to_str() {
        mark(path, resumable);
    }
}

/// Explicit startup choices also provide a way out of a preset that was too
/// expensive to reach the settings panel. Keep unrelated profile preferences.
pub fn apply_launch_quality(
    mut settings: crate::data_update::AppSettings,
    dir: &std::path::Path,
) -> crate::data_update::AppSettings {
    use crate::data_update::{GraphicsPreset, GraphicsSettings};
    let preset = match launch_quality().as_str() {
        "auto" => GraphicsPreset::Auto,
        "potato" => GraphicsPreset::Potato,
        "low" => GraphicsPreset::Low,
        "medium" => GraphicsPreset::Medium,
        "high" => GraphicsPreset::High,
        _ => return settings,
    };
    let g = &settings.graphics;
    settings.graphics = GraphicsSettings {
        preset,
        light: g.light,
        fill: g.fill,
        sun_azimuth: g.sun_azimuth,
        sun_elevation: g.sun_elevation,
        ..default()
    };
    if let Err(e) = settings.save(dir) {
        warn!("Could not save graphics settings: {e}");
    }
    settings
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
        practice_window: mode == "practice",
        observer_pipe: mode == "live",
        watch_token: mode.strip_prefix("watch=").map(str::to_owned),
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
