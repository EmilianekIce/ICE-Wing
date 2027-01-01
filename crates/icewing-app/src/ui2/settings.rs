//! Ustawienia (D9, krok UI.2): [`AppSettings`] jako zasób Bevy, zapis do `<profil>\settings.ron`
//! przy każdej zmianie, skala interfejsu, wyłącznik animacji i maksymalizacja okna. Okno
//! ustawień (UI.6, [`settings_window`]): menu gry albo koło zębate na ekranie startowym;
//! sekcja `Card data` z wersjami tylko przy `Diagnostics and network`. Przełączniki sekcji
//! `Graphics` tylko się zapisują; scenę z nich ustawia UI.7b.
//!
//! W trybie `--script`/`--screenshot` pliku się nie czyta ani nie pisze ([`SettingsFile`] bez
//! folderu): wartości domyślne i kroki skryptu.
//!
//! Skala: `ui_scale_pct` to docelowa liczba pikseli fizycznych na punkt interfejsu w procentach
//! (0 = automatycznie z wysokości okna, [`auto_scale_pct`]); skalę systemu (DPI) egui już
//! uwzględnia, więc powiększenie egui = cel / skala systemu.

use std::path::PathBuf;

#[cfg(not(target_arch = "wasm32"))]
use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
#[cfg(not(target_arch = "wasm32"))]
use bevy::window::{Monitor, MonitorSelection, WindowPosition};
use bevy_egui::EguiContexts;
use bevy_egui::egui::{
    self, CornerRadius, Id, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use icewing_update::format_time;

use super::anim::{self, UiClock};
use super::game_menu::{Overlays, modal, raise};
use super::theme::{self, Theme};
use super::widgets::{self as w, Glyph, Kind, button};
#[cfg(not(target_arch = "wasm32"))]
use crate::data_update::WindowSettings;
use crate::data_update::{
    AppSettings, BotPace, CameraControls, CardData, CardView, CheckState, DiceSkin, FILL_PCT,
    GraphicsPreset, GraphicsSettings, LIGHT_PCT, MAT_STARS, QueueMode, SUN_ELEVATION,
    auto_scale_pct,
};
use crate::game::Game;
use crate::pack::{MatEntry, Pack};
use crate::scene;
use crate::sound::{Mixer, SoundGroup};
use crate::text as t;

/// Kroki skali w oknie ustawień (0 = automatycznie).
const SCALE_STEPS: [u16; 5] = [0, 100, 125, 150, 200];
/// Szerokość okna ustawień (dwie kolumny).
const SETTINGS_W: f32 = 864.0;

/// Folder profilu z `settings.ron`; `None` = tryb skryptu i zrzutów (bez pliku).
#[derive(Resource, Debug, Clone, Default)]
pub struct SettingsFile {
    pub dir: Option<PathBuf>,
}

/// Zapis po każdej zmianie wartości (porównanie z ostatnio zapisaną, nie wykrywanie zmian
/// Bevy: samo pożyczenie `ResMut` nie jest zmianą).
pub fn save_settings(
    settings: Res<AppSettings>,
    file: Res<SettingsFile>,
    mut last: Local<Option<AppSettings>>,
) {
    let Some(prev) = last.as_ref() else {
        // Pierwsza klatka: wartości z pliku albo domyślne, nic do zapisu.
        *last = Some(settings.clone());
        return;
    };
    if *prev == *settings {
        return;
    }
    *last = Some(settings.clone());
    if let Some(dir) = &file.dir
        && let Err(e) = settings.save(dir)
    {
        warn!("ustawienia {}: {e}", dir.display());
    }
}

/// Ustawienie `Animations` -> zegar animacji interfejsu.
pub fn sync_clock(settings: Res<AppSettings>, mut clock: ResMut<UiClock>) {
    let enabled = settings.animations && !crate::mobile::touch_ui();
    if clock.enabled != enabled {
        clock.enabled = enabled;
    }
}

/// Docelowa skala w procentach dla okna o wysokości `physical_height` px.
pub fn scale_pct(settings: &AppSettings, physical_height: u32) -> u16 {
    match settings.ui_scale_pct {
        0 => auto_scale_pct(physical_height),
        p => p.clamp(50, 400),
    }
}

/// Zostaw miejsce na konsolę, dok i nagłówek także w małym oknie z dużym DPI.
/// Nie nadpisuj wybranego powiększenia – wróci po powiększeniu okna.
fn fit_scale(pct: u16, width: u32, height: u32, journal: bool) -> f32 {
    let min_width = if journal { 1280. } else { 1064. };
    (f32::from(pct) / 100.)
        .min(width as f32 / min_width)
        .min(height as f32 / 640.)
        .max(0.5)
}

/// Skala interfejsu: powiększenie egui tak, żeby punkt miał `scale_pct` % piksela fizycznego.
/// Skróty egui do powiększania (`Ctrl` `+`/`-`/`0`) są wyłączone, żeby ustawienie było jedynym
/// źródłem skali.
pub fn apply_scale(
    mut contexts: EguiContexts,
    settings: Res<AppSettings>,
    panels: Res<super::layout::LayoutState>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut configured: Local<bool>,
) -> Result {
    let Ok(window) = window.single() else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    if !*configured {
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        *configured = true;
    }
    let native = ctx
        .native_pixels_per_point()
        .unwrap_or(window.scale_factor());
    if native <= 0.0 {
        return Ok(());
    }
    #[cfg(target_arch = "wasm32")]
    if crate::mobile::touch_ui() {
        // Keep one point per CSS pixel at every render budget.
        let zoom = window.physical_height().max(1) as f32 / crate::web::display_height().max(1.);
        if (ctx.zoom_factor() - zoom).abs() > 0.001 {
            ctx.set_zoom_factor(zoom);
        }
        return Ok(());
    }
    // Keep controls anchored to the display when Auto changes the GPU buffer.
    // The CPU path already fits its small buffer to the minimum game layout.
    let height = window.physical_height();
    #[cfg(target_arch = "wasm32")]
    let height = if crate::web::software_renderer() {
        height
    } else {
        (crate::web::display_height().round() as u32).max(height)
    };
    let ratio = window.physical_height().max(1) as f32 / height.max(1) as f32;
    let pct = scale_pct(&settings, height);
    let zoom = fit_scale(
        pct,
        (window.physical_width() as f32 / ratio).round() as u32,
        height,
        settings.show_journal || panels.chat_open || settings.layout.queue == QueueMode::Full,
    ) * ratio
        / native;
    if (ctx.zoom_factor() - zoom).abs() > 1e-3 {
        info!(
            "ui scale {}% (requested {pct}%, window {}x{} px, system scale {native})",
            (zoom * native * 100.).round(),
            window.physical_width(),
            window.physical_height()
        );
        ctx.set_zoom_factor(zoom);
    }
    Ok(())
}

/// Poza trybem zrzutów okno startuje tak, jak je zostawiono (`AppSettings::window`; domyślnie
/// zmaksymalizowane, czyli w rozdzielczości monitora). Rozmiar i położenie ustawia `main.rs`
/// przy tworzeniu okna; tu raz, gdy okno i monitory już są: maksymalizacja i powrót na środek
/// monitora głównego, gdy zapamiętane położenie nie leży na żadnym monitorze (odłączony ekran).
#[cfg(not(target_arch = "wasm32"))]
pub fn restore_window(
    mut window: Query<&mut Window, With<PrimaryWindow>>,
    monitors: Query<&Monitor>,
    settings: Res<AppSettings>,
    mut frames: Local<u32>,
) {
    if *frames == u32::MAX {
        return;
    }
    let Ok(mut w) = window.single_mut() else {
        return;
    };
    // Monitory pojawiają się w pierwszych klatkach; bez nich po kilku klatkach bez sprawdzania.
    *frames += 1;
    if monitors.is_empty() && *frames < 10 {
        return;
    }
    *frames = u32::MAX;
    let ws = &settings.window;
    if let Some((x, y)) = ws.position {
        let size = IVec2::new(
            w.resolution.physical_width() as i32,
            w.resolution.physical_height() as i32,
        );
        let rects: Vec<(IVec2, IVec2)> = monitors
            .iter()
            .map(|m| {
                let s = IVec2::new(m.physical_width as i32, m.physical_height as i32);
                (m.physical_position, s)
            })
            .collect();
        if !rects.is_empty() && !window_visible(IVec2::new(x, y), size, &rects) {
            w.position = WindowPosition::Centered(MonitorSelection::Primary);
        }
    }
    if ws.maximized {
        w.set_maximized(true);
    }
}

/// Czy okno (lewy górny róg, rozmiar) pokazuje co najmniej 100 x 50 px na którymś monitorze.
#[cfg(any(test, not(target_arch = "wasm32")))]
fn window_visible(pos: IVec2, size: IVec2, monitors: &[(IVec2, IVec2)]) -> bool {
    monitors.iter().any(|&(mp, ms)| {
        let lo = pos.max(mp);
        let hi = (pos + size).min(mp + ms);
        hi.x - lo.x >= 100 && hi.y - lo.y >= 50
    })
}

/// Zapamiętuje okno w `settings.ron`: maksymalizację, a dla okna zwykłego rozmiar (px
/// fizyczne) i położenie. Zapis dopiero, gdy stan stoi 0,5 s (przeciąganie i przejście w
/// maksymalizację przy starcie nie zapisują stanów pośrednich); okno zminimalizowane się nie
/// liczy. Stan maksymalizacji z winit (Bevy go nie odczytuje), więc system biegnie w wątku
/// głównym.
#[cfg(not(target_arch = "wasm32"))]
pub fn track_window(
    window: Query<(Entity, &Window), With<PrimaryWindow>>,
    file: Res<SettingsFile>,
    time: Res<Time<Real>>,
    mut settings: ResMut<AppSettings>,
    mut pending: Local<Option<(f64, WindowSettings)>>,
    _main_thread: NonSendMarker,
) {
    // Przez pierwsze 2 s okno dopiero przyjmuje stan z `restore_window`.
    if file.dir.is_none() || time.elapsed_secs_f64() < 2.0 {
        return;
    }
    let Ok((entity, w)) = window.single() else {
        return;
    };
    // Położenie też z winit (lewy górny róg z ramką, jak `WindowPosition::At`): Bevy zna je
    // dopiero po przesunięciu okna.
    let state = bevy::winit::WINIT_WINDOWS.with_borrow(|all| {
        all.get_window(entity).map(|ww| {
            (
                ww.is_maximized(),
                ww.is_minimized().unwrap_or(false),
                ww.outer_position().ok().map(|p| (p.x, p.y)),
            )
        })
    });
    let Some((maximized, false, outer)) = state else {
        return;
    };
    let mut want = settings.window.clone();
    want.maximized = maximized;
    if !maximized {
        want.width = w.resolution.physical_width();
        want.height = w.resolution.physical_height();
        want.position = outer.or(match w.position {
            WindowPosition::At(p) => Some((p.x, p.y)),
            _ => want.position,
        });
    }
    if want == settings.window {
        *pending = None;
        return;
    }
    let now = time.elapsed_secs_f64();
    match pending.as_ref() {
        Some((since, p)) if *p == want => {
            if now - since >= 0.5 {
                settings.window = want;
                *pending = None;
            }
        }
        _ => *pending = Some((now, want)),
    }
}

fn parse_bool(value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => Ok(true),
        "false" | "off" | "no" | "0" => Ok(false),
        v => Err(format!("'{v}' is not true/false")),
    }
}

/// `true`/`false`, albo `auto` = wg presetu.
fn parse_opt_bool(value: &str) -> Result<Option<bool>, String> {
    if value.trim().eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    parse_bool(value).map(Some)
}

/// Liczba w zakresie `(najmniej, _, najwięcej)` (ustawienia światła).
fn parse_u16(name: &str, value: &str, range: (u16, u16, u16)) -> Result<u16, String> {
    let v: u16 = value
        .trim()
        .parse()
        .map_err(|_| format!("{name}: '{value}' is not a number"))?;
    if v < range.0 || v > range.2 {
        return Err(format!("{name}: {v} outside {}..={}", range.0, range.2));
    }
    Ok(v)
}

/// Ustawienie z nazwy pola i wartości tekstem (krok skryptu `Setting("show_journal","true")`).
pub fn set(s: &mut AppSettings, name: &str, value: &str) -> Result<(), String> {
    let g = &mut s.graphics;
    match name.trim() {
        "check_updates" => s.check_updates = parse_bool(value)?,
        "auto_update_app" => s.auto_update_app = parse_bool(value)?,
        "bot_manual" => s.bot_pace.manual = parse_bool(value)?,
        "player_name" => s.player_name = value.trim().to_string(),
        "show_journal" => s.show_journal = parse_bool(value)?,
        "cards_left" => s.layout.cards_left = parse_bool(value)?,
        "side_dice" => s.layout.side_dice = parse_bool(value)?,
        "compact_chat" => s.layout.compact_chat = parse_bool(value)?,
        "wide_console" => s.layout.wide_console = parse_bool(value)?,
        "queue" => {
            s.layout.queue = match value.trim() {
                "auto" => QueueMode::Auto,
                "full" => QueueMode::Full,
                "compact" => QueueMode::Compact,
                _ => return Err("queue: auto|full|compact".into()),
            }
        }
        "advanced" => s.advanced = parse_bool(value)?,
        "camera_controls" => {
            s.camera_controls = match value.trim().to_ascii_lowercase().as_str() {
                "tts" => CameraControls::Tts,
                "orbit" => CameraControls::Orbit,
                v => return Err(format!("camera_controls: '{v}' (tts|orbit)")),
            }
        }
        "card_view" => {
            s.card_view = match value.trim() {
                "names" => CardView::Names,
                "descriptions" => CardView::Descriptions,
                "original" => CardView::Original,
                v => return Err(format!("card_view: '{v}' (names|descriptions|original)")),
            }
        }
        "hover_cards" => s.hover_cards = parse_bool(value)?,
        "zoom_cards_on_hover" => s.zoom_cards_on_hover = parse_bool(value)?,
        "ship_labels" => s.ship_labels.enabled = parse_bool(value)?,
        "ship_labels.initiative" => s.ship_labels.initiative = parse_bool(value)?,
        "ship_labels.hull" => s.ship_labels.hull = parse_bool(value)?,
        "ship_labels.shields" => s.ship_labels.shields = parse_bool(value)?,
        "ship_labels.turret" => s.ship_labels.turret = parse_bool(value)?,
        "ship_labels.dial" => s.ship_labels.dial = parse_bool(value)?,
        "animations" => s.animations = parse_bool(value)?,
        "master_volume" => s.master_volume = parse_u16(name, value, (0, 100, 100))? as u8,
        "table_volume" => s.set_table_volume(parse_u16(name, value, (0, 65, 100))? as u8),
        "bomb_volume" => s.bomb_volume = Some(parse_u16(name, value, (0, 65, 100))? as u8),
        "dice_volume" => s.dice_volume = Some(parse_u16(name, value, (0, 65, 100))? as u8),
        "token_volume" => s.token_volume = Some(parse_u16(name, value, (0, 65, 100))? as u8),
        "ui_volume" => s.ui_volume = parse_u16(name, value, (0, 40, 100))? as u8,
        "ui_scale_pct" => {
            s.ui_scale_pct = match value.trim() {
                "auto" => 0,
                v => v
                    .parse()
                    .map_err(|_| format!("ui_scale_pct: '{v}' is not a number"))?,
            }
        }
        "seen_help" => s.seen_help = parse_bool(value)?,
        "auto_next_dial" => s.auto_next_dial = parse_bool(value)?,
        "graphics.preset" => {
            g.preset = match value.trim().to_ascii_lowercase().as_str() {
                "auto" => GraphicsPreset::Auto,
                "potato" => GraphicsPreset::Potato,
                "low" => GraphicsPreset::Low,
                "medium" => GraphicsPreset::Medium,
                "high" => GraphicsPreset::High,
                v => {
                    return Err(format!(
                        "graphics.preset: '{v}' (auto|potato|low|medium|high)"
                    ));
                }
            }
        }
        "graphics.shadows" => g.shadows = parse_opt_bool(value)?,
        "graphics.reflections" => g.reflections = parse_opt_bool(value)?,
        "graphics.bloom" => g.bloom = parse_opt_bool(value)?,
        "graphics.ssao" => g.ssao = parse_opt_bool(value)?,
        "graphics.light" => g.light = parse_u16(name, value, LIGHT_PCT)?,
        "graphics.fill" => g.fill = parse_u16(name, value, FILL_PCT)?,
        "graphics.sun_azimuth" => g.sun_azimuth = parse_u16(name, value, (0, 0, 359))?,
        "graphics.sun_elevation" => g.sun_elevation = parse_u16(name, value, SUN_ELEVATION)?,
        "mat" => s.mat = value.trim().to_string(),
        "dice.attack" | "dice.defense" => {
            let skin = DiceSkin::parse(value).ok_or_else(|| {
                format!("{name}: '{value}' (standard|black|white|metal|marbled|glitter|crystal)")
            })?;
            if name.trim() == "dice.attack" {
                s.dice.attack = skin;
            } else {
                s.dice.defense = skin;
            }
        }
        other => return Err(format!("unknown setting '{other}'")),
    }
    Ok(())
}

// --- Okno ustawień (krok UI.6) ----------------------------------------------------------------

/// Przełącznik (pigułka z gałką); `true` po zmianie.
pub fn switch(ui: &mut Ui, id: Id, on: &mut bool) -> bool {
    let th = theme::of(ui);
    let size = vec2(34.0, 18.0);
    let target = if crate::mobile::touch_ui() {
        vec2(48., 40.)
    } else {
        size
    };
    let (area, resp) = ui.allocate_exact_size(target, Sense::click());
    let rect = egui::Rect::from_center_size(area.center(), size);
    let changed = resp.clicked();
    if changed {
        *on = !*on;
    }
    let t = anim::open_for(ui.ctx(), id, *on, th.dur.normal);
    let hov = anim::open_for(ui.ctx(), id.with("hover"), resp.hovered(), th.dur.fast);
    let c = &th.col;
    let off_fill = c.sunken.lerp_to_gamma(c.hover, hov);
    let fill = off_fill.lerp_to_gamma(c.accent, t);
    let stroke = c
        .border_strong
        .lerp_to_gamma(c.accent_hover, t.max(hov * 0.5));
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(9),
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let x = egui::lerp(rect.min.x + 9.0..=rect.max.x - 9.0, t);
    let knob = c.text_muted.lerp_to_gamma(c.on_accent, t);
    p.circle_filled(pos2(x, rect.center().y), 6.0, knob);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    changed
}

/// Rząd wyboru jednej z opcji (przyciski jak przełączniki).
fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    ui.spacing_mut().item_spacing.x = 4.0;
    // Od prawej (wiersz ustawień układa kontrolkę z prawej strony).
    for (v, label) in options.iter().rev() {
        let sel = *value == *v;
        if ui
            .add(button(Kind::Secondary, label).small().selected(sel))
            .clicked()
            && !sel
        {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// Wiersz ustawienia: nazwa z lewej (opis po najechaniu), kontrolka z prawej.
fn setting_row(ui: &mut Ui, title: &str, hint: Option<&str>, control: impl FnOnce(&mut Ui)) {
    let th = theme::of(ui);
    let w = ui.available_width();
    if crate::mobile::touch_ui() && w < 430. {
        ui.label(RichText::new(title).font(th.body()).color(th.col.text));
        ui.allocate_ui_with_layout(
            vec2(w, 40.),
            egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
            control,
        );
        ui.add_space(th.sp.xs);
        return;
    }
    let bg = ui.painter().add(egui::Shape::Noop);
    let row = ui
        .allocate_ui_with_layout(
            vec2(w, th.size.control_h),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let r = ui.label(RichText::new(title).font(th.body()).color(th.col.text));
                if let Some(h) = hint {
                    r.on_hover_text(h);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
            },
        )
        .response;
    let h = anim::open_for(
        ui.ctx(),
        row.id.with("setting_hover"),
        ui.rect_contains_pointer(row.rect),
        th.dur.fast,
    );
    if h > 0. {
        ui.painter().set(
            bg,
            egui::Shape::rect_filled(
                row.rect.expand2(vec2(5., 1.)),
                th.control_radius(),
                anim::fade(th.col.hover, 0.62 * h),
            ),
        );
    }
}

pub(super) fn bot_pace(ui: &mut Ui, pace: &mut BotPace) {
    setting_row(ui, "Bot pace", None, |ui| {
        segmented(
            ui,
            &mut pace.manual,
            &[(false, "Automatic"), (true, "Next button")],
        );
    });
    if pace.manual {
        w::muted(
            ui,
            "Click Next or press N for one bot action. You can play cards before you continue.",
        );
    } else {
        w::muted(
            ui,
            "The bot acts automatically. Undo switches to the Next button.",
        );
    }
}

fn volume_row(
    ui: &mut Ui,
    title: &str,
    volume: &mut u8,
    test: Option<SoundGroup>,
    mixer: &mut Mixer,
) {
    setting_row(ui, title, Some(t::SET_VOLUME_HINT), |ui| {
        if let Some(group) = test
            && ui
                .add(
                    button(Kind::Secondary, t::SET_TEST_AUDIO)
                        .small()
                        .min_width(50.),
                )
                .clicked()
        {
            mixer.preview = Some(group);
        }
        ui.spacing_mut().interact_size.x = 56.;
        let width = if test.is_some() { 136. } else { 194. };
        ui.spacing_mut().slider_width = (ui.available_width() - 64.).clamp(72., width);
        ui.add(egui::Slider::new(volume, 0..=100).suffix("%"));
    });
}

fn sound_section(ui: &mut Ui, s: &mut AppSettings, mixer: &mut Mixer) {
    section_caption(ui, t::SETTINGS_AUDIO);
    volume_row(ui, t::SET_MASTER_AUDIO, &mut s.master_volume, None, mixer);
    let mut ships = s.table_volume;
    volume_row(
        ui,
        t::SET_TABLE_AUDIO,
        &mut ships,
        Some(SoundGroup::Ships),
        mixer,
    );
    for (title, group, level) in [
        (t::SET_BOMB_AUDIO, SoundGroup::Bombs, &mut s.bomb_volume),
        (t::SET_DICE_AUDIO, SoundGroup::Dice, &mut s.dice_volume),
        (t::SET_TOKEN_AUDIO, SoundGroup::Tokens, &mut s.token_volume),
    ] {
        let current = level.unwrap_or(s.table_volume);
        let mut volume = current;
        volume_row(ui, title, &mut volume, Some(group), mixer);
        if volume != current {
            *level = Some(volume);
        }
    }
    volume_row(
        ui,
        t::SET_UI_AUDIO,
        &mut s.ui_volume,
        Some(SoundGroup::Interface),
        mixer,
    );
    if ships != s.table_volume {
        s.set_table_volume(ships);
    }
}

fn bool_row(ui: &mut Ui, id: &str, title: &str, hint: &str, value: &mut bool) {
    if crate::mobile::touch_ui() {
        ui.horizontal(|ui| {
            switch(ui, Id::new(("ui2_set", id)), value);
            ui.add(egui::Label::new(title).wrap());
        });
        return;
    }
    setting_row(ui, title, Some(hint), |ui| {
        switch(ui, Id::new(("ui2_set", id)), value);
    });
}

/// Przełącznik grafiki: `None` = z jakości (`Preset`), albo wprost włączony/wyłączony.
/// Podłącza je UI.7b (scena); tu tylko zapis w `settings.ron`.
fn gfx_row(ui: &mut Ui, title: &str, hint: Option<&str>, value: &mut Option<bool>) {
    setting_row(ui, title, hint, |ui| {
        segmented(
            ui,
            value,
            &[
                (None, t::FROM_QUALITY),
                (Some(true), t::ON),
                (Some(false), t::OFF),
            ],
        );
    });
}

fn section_caption(ui: &mut Ui, text: &str) {
    let th = theme::of(ui);
    ui.add_space(th.sp.sm);
    ui.horizontal(|ui| {
        ui.set_height(18.);
        ui.label(w::caption_text(ui, text).color(th.col.info));
        w::divider_h(ui);
    });
    ui.add_space(4.0);
}

/// Stały nagłówek i obie kolumny w przewijanej części. Rezerwa na marginesy
/// okna, przycisk zamykania i oddech przy dolnej krawędzi.
fn settings_bounds(screen: egui::Vec2) -> (f32, f32, f32) {
    let top = (screen.y * 0.075).clamp(12., 56.);
    (
        top,
        (screen.x - 64.).clamp(260., SETTINGS_W),
        (screen.y - top - 94.).max(120.),
    )
}

fn ship_labels(ui: &mut Ui, s: &mut AppSettings) {
    use super::hotkeys::{Panel, UiCmd, hint};
    let touch = crate::mobile::touch_ui();
    let labels = &mut s.ship_labels;
    if touch {
        bool_row(
            ui,
            "ship_labels",
            t::SET_SHIP_LABELS,
            t::SET_SHIP_LABELS_HINT,
            &mut labels.enabled,
        );
    } else {
        setting_row(
            ui,
            t::SET_SHIP_LABELS,
            Some(t::SET_SHIP_LABELS_HINT),
            |ui| {
                switch(ui, Id::new(("ui2_set", "ship_labels")), &mut labels.enabled);
                w::keycap(
                    ui,
                    hint(s.camera_controls, UiCmd::Toggle(Panel::ShipLabels)),
                );
            },
        );
    }
    ui.add_enabled_ui(labels.enabled, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            for (name, field) in [
                ("Initiative", &mut labels.initiative),
                ("Hull", &mut labels.hull),
                ("Shields", &mut labels.shields),
                ("Turret", &mut labels.turret),
                ("Dial", &mut labels.dial),
            ] {
                let b = button(Kind::Secondary, name).selected(*field);
                if ui.add(if touch { b } else { b.small() }).clicked() {
                    *field = !*field;
                }
            }
        });
    });
    ui.add_space(4.);
}

fn play_settings(ui: &mut Ui, s: &mut AppSettings, popups: &mut Vec<Id>) {
    let th = theme::of(ui);
    let touch = crate::mobile::touch_ui();
    section_caption(ui, t::SETTINGS_INTERFACE);
    // Nazwa: bufor w pamięci egui, do ustawień idzie tylko niepusta (pusta nazwa
    // wywołałaby okno pierwszego uruchomienia).
    setting_row(ui, t::SET_NAME, Some(t::SET_NAME_HINT), |ui| {
        let id = Id::new("ui2_set_name");
        let mut buf = ui
            .data_mut(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| s.player_name.clone());
        let field = egui::TextEdit::singleline(&mut buf)
            .font(th.body())
            .desired_width(200.0)
            .char_limit(t::NAME_MAX);
        let r = ui.add(if touch {
            field.margin(vec2(10., 12.))
        } else {
            field
        });
        let changed = crate::mobile::edit(&r, &mut buf) || r.changed();
        if changed && !buf.trim().is_empty() {
            s.player_name = t::clip_name(&buf);
        }
        if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, buf));
        } else {
            ui.data_mut(|d| d.remove::<String>(id));
        }
    });
    if !touch {
        setting_row(ui, t::SET_CAMERA, Some(t::SET_CAMERA_HINT), |ui| {
            segmented(
                ui,
                &mut s.camera_controls,
                &[
                    (CameraControls::Tts, "TTS"),
                    (CameraControls::Orbit, "Orbit"),
                ],
            );
        });
    }
    ship_labels(ui, s);
    setting_row(ui, t::SET_CARDS, Some(t::SET_CARDS_HINT), |ui| {
        let r = egui::ComboBox::from_id_salt("card_view")
            .width(200.)
            .selected_text(t::card_view_label(s.card_view))
            .show_ui(ui, |ui| {
                for mode in [CardView::Names, CardView::Descriptions, CardView::Original] {
                    ui.selectable_value(&mut s.card_view, mode, t::card_view_label(mode));
                }
            });
        popups.push(r.response.id.with("popup"));
    });
    if !touch {
        bool_row(
            ui,
            "hover",
            t::SET_HOVER,
            t::SET_HOVER_HINT,
            &mut s.hover_cards,
        );
        bool_row(
            ui,
            "zoom_cards_on_hover",
            "Card previews",
            "Show full cards on right-click and allow ship previews on hover.",
            &mut s.zoom_cards_on_hover,
        );
    }
    bool_row(
        ui,
        "auto_next",
        t::SET_AUTO_NEXT,
        t::SET_AUTO_NEXT_HINT,
        &mut s.auto_next_dial,
    );
    if !touch {
        bool_row(
            ui,
            "anim",
            t::SET_ANIMATIONS,
            t::SET_ANIMATIONS_HINT,
            &mut s.animations,
        );
        setting_row(
            ui,
            t::SET_SCALE,
            Some("Scale adapts to smaller windows so the controls stay visible."),
            |ui| {
                let opts: Vec<(u16, String)> = SCALE_STEPS
                    .iter()
                    .map(|&p| match p {
                        0 => (p, t::AUTO.to_string()),
                        _ => (p, format!("{p}%")),
                    })
                    .collect();
                let refs: Vec<(u16, &str)> = opts.iter().map(|(p, l)| (*p, l.as_str())).collect();
                segmented(ui, &mut s.ui_scale_pct, &refs);
            },
        );
    }
    section_caption(ui, "Solo play");
    bot_pace(ui, &mut s.bot_pace);
}

fn layout_settings(ui: &mut Ui, preview: &mut Ui, s: &mut AppSettings, screen: egui::Vec2) {
    use super::layout::{self, LayoutFlags};
    let th = theme::of(ui);
    use crate::data_update::LayoutSlot;
    preview.spacing_mut().item_spacing = vec2(th.sp.sm, th.sp.sm);
    section_caption(preview, "Saved layouts");
    preview.horizontal(|ui| {
        let width = (ui.available_width() - 2. * th.sp.sm) / 3.;
        for (slot, title) in [
            (LayoutSlot::One, "Layout 1"),
            (LayoutSlot::Two, "Layout 2"),
            (LayoutSlot::Three, "Layout 3"),
        ] {
            if ui
                .add(
                    button(Kind::Secondary, title)
                        .selected(slot == s.layout_slot)
                        .min_width(width),
                )
                .clicked()
            {
                s.select_layout(slot);
            }
        }
    });
    section_caption(ui, "Side panels");
    let prefs = &mut s.layout;
    setting_row(ui, "Card panel", None, |ui| {
        segmented(
            ui,
            &mut prefs.cards_left,
            &[(true, "Left"), (false, "Right")],
        );
    });
    let mut cards = !prefs.hide_cards;
    bool_row(
        ui,
        "dock",
        "Show selected ship’s cards",
        "Toggle with C during play.",
        &mut cards,
    );
    prefs.hide_cards = !cards;
    setting_row(
        ui,
        "Queue",
        Some("Auto switches to ship numbers in narrow windows."),
        |ui| {
            segmented(
                ui,
                &mut prefs.queue,
                &[
                    (QueueMode::Auto, "Auto"),
                    (QueueMode::Full, "Full"),
                    (QueueMode::Compact, "Compact"),
                ],
            );
        },
    );
    bool_row(
        ui,
        "side_dice",
        "Last rolls",
        "Show attack and defense dice above the queue.",
        &mut prefs.side_dice,
    );
    section_caption(ui, "Chat and controls");
    bool_row(
        ui,
        "journal",
        t::SET_JOURNAL,
        t::SET_JOURNAL_HINT,
        &mut s.show_journal,
    );

    if s.show_journal || prefs.queue.collapsed(screen.x) {
        setting_row(ui, "Chat", None, |ui| {
            let text = if s.show_journal {
                "Open with journal"
            } else {
                "Minimized with queue"
            };
            ui.label(
                RichText::new(text)
                    .font(th.small())
                    .color(th.col.text_muted),
            );
        });
    } else {
        bool_row(
            ui,
            "compact_chat",
            "Minimize chat",
            "Keep the unread count visible. Click to open chat.",
            &mut prefs.compact_chat,
        );
    }
    bool_row(
        ui,
        "opponent",
        "Collapse opponent’s squad",
        "Keep the arrow above the table.",
        &mut prefs.hide_opponent,
    );
    bool_row(
        ui,
        "console",
        "Collapse ship controls",
        "Required combat and card controls still appear.",
        &mut prefs.collapse_console,
    );
    bool_row(
        ui,
        "wide_console",
        "Full-width console",
        "Extend the ship controls across the space between panels.",
        &mut prefs.wide_console,
    );
    ui.add_space(th.sp.md);
    if ui.add(button(Kind::Secondary, "Reset layout")).clicked() {
        *prefs = s.layout_slot.initial();
        s.show_journal = s.layout_slot == crate::data_update::LayoutSlot::One;
    }

    section_caption(preview, "Preview");
    let l = layout::compute(
        screen,
        LayoutFlags {
            prefs: *prefs,
            journal: s.show_journal,
            dock: !prefs.hide_cards,
            console: !prefs.collapse_console,
        },
    );
    let scale = (preview.available_width() / screen.x).min(246. / screen.y);
    let (area, _) = preview.allocate_exact_size(screen * scale, Sense::hover());
    let p = preview.painter();
    p.rect_filled(area, 5, th.col.sunken);
    let regions = [
        (l.top_bar, "", th.col.border_strong),
        (
            if prefs.hide_opponent {
                egui::Rect::NOTHING
            } else {
                l.opp_strip
            },
            "",
            th.col.border,
        ),
        (l.dice, "Dice", th.col.raised),
        (l.queue, "Queue", th.col.raised),
        (
            l.journal,
            if s.show_journal { "Log" } else { "Chat" },
            th.col.raised,
        ),
        (l.card_dock, "Cards", th.col.accent_soft),
        (l.squad_tabs, "", th.col.border_strong),
        (l.console, "Console", th.col.accent_soft),
    ];
    let swap_id = preview.id().with(("swap_layout", s.layout_slot as u8));
    let mut swap = preview.data(|d| d.get_temp::<usize>(swap_id));
    for (index, (rect, label, fill)) in regions.into_iter().enumerate() {
        if !rect.is_positive() {
            continue;
        }
        let r =
            egui::Rect::from_min_size(area.min + rect.min.to_vec2() * scale, rect.size() * scale)
                .shrink(0.5);
        let id = preview.id().with(("layout_drag", index));
        let drag = preview
            .interact(r, id, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Move);
        let grip = egui::Rect::from_min_max(r.max - egui::vec2(9., 9.), r.max);
        let resize = preview
            .interact(grip, id.with("resize"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
        if drag.secondary_clicked() {
            if let Some(first) = swap.take() {
                let other = regions[first].0;
                if first != index && other.is_positive() {
                    prefs.positions[index] = Some(layout::normalized(other, screen));
                    prefs.positions[first] = Some(layout::normalized(rect, screen));
                }
                preview.data_mut(|d| d.remove::<usize>(swap_id));
            } else {
                swap = Some(index);
                preview.data_mut(|d| d.insert_temp(swap_id, index));
            }
        }
        if drag.dragged() || resize.dragged() {
            let delta = preview.input(|i| i.pointer.delta()) / scale;
            let mut next = rect;
            if resize.dragged() {
                next.max = (rect.max + delta)
                    .max(rect.min + layout::panel_min(index))
                    .min(screen.to_pos2());
            } else {
                next = egui::Rect::from_min_size(
                    (rect.min + delta).clamp(egui::Pos2::ZERO, (screen - rect.size()).to_pos2()),
                    rect.size(),
                );
            }
            prefs.positions[index] = Some(layout::normalized(next, screen));
        }
        p.rect_filled(
            r,
            3,
            if swap == Some(index) {
                th.col.accent
            } else {
                fill
            },
        );
        p.line_segment(
            [grip.left_bottom(), grip.right_top()],
            egui::Stroke::new(1.5, th.col.accent),
        );
        if r.width() > 46. && r.height() > 16. && !label.is_empty() {
            p.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                label,
                th.small(),
                th.col.text,
            );
        }
    }
    preview.label(RichText::new("Drag panels to move them or use the lower right corner to resize. Right-click two panels to swap them.").font(th.small()).color(th.col.text_muted));
}

/// Okno ustawień (D9/D10): interfejs, grafika (pod UI.7b), dane kart, `Diagnostics and network`.
/// Zmiana działa od razu i zapisuje się (`save_settings`); sprawdzanie danych kart działa od
/// następnego startu.
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
pub fn settings_window(
    mut contexts: EguiContexts,
    mut overlays: ResMut<Overlays>,
    mut panels: ResMut<super::layout::LayoutState>,
    mut settings: ResMut<AppSettings>,
    game: Res<Game>,
    mut card: ResMut<CardData>,
    mut pack: ResMut<Pack>,
    mut mixer: ResMut<Mixer>,
    support: Res<crate::scene::GraphicsSupport>,
    #[cfg(target_arch = "wasm32")] gfx: Res<crate::scene::Gfx>,
    #[cfg(target_arch = "wasm32")] window: Query<&Window, With<PrimaryWindow>>,
    #[cfg(target_arch = "wasm32")] diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
) -> Result {
    if !overlays.settings {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    // Edycja na kopii: zasób zmienia się tylko przy faktycznej zmianie.
    let mut s = settings.clone();
    let mut close = false;
    let touch = crate::mobile::touch_ui();
    let screen = ctx.content_rect().size();
    let (top, width, max_h) = if touch {
        (
            8.,
            (screen.x - 48.).clamp(210., 590.),
            (screen.y - 150.).max(60.),
        )
    } else {
        settings_bounds(screen)
    };
    let id = Id::new("ui2_settings");
    let mut mat_popup = Id::NULL;
    let mut popups: Vec<Id> = Vec::new();
    let resp = modal(id, Some(top)).show(&ctx, |ui| {
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t::SETTINGS)
                    .font(th.heading())
                    .color(th.col.text),
            );
            ui.label(RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                .font(th.body()).color(th.col.text_muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = w::icon_button(ui, Glyph::Close, t::CLOSE).clicked();
            });
        });
        let key = id.with("settings_page");
        let mut tab = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or_default();
        if touch && tab == 3 { tab = 0; }
        if overlays.mat_list {
            tab = 2;
        } else if std::mem::take(&mut overlays.layout_page) && !touch {
            tab = 3;
        }
        let pages: &[(usize, &str)] = if touch {
            &[(0, "Play"), (1, "Audio"), (2, "Graphics")]
        } else {
            &[(0, "Play"), (3, "Layout"), (1, "Audio"), (2, "Graphics")]
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for &(i, title) in pages {
                let b = button(Kind::Secondary, title).selected(i == tab)
                    .small().min_width((width + 4.) / pages.len() as f32 - 4.);
                if ui.add(b).clicked() { tab = i; }
            }
        });
        ui.data_mut(|d| d.insert_temp(key, tab));
        let scroll = egui::ScrollArea::vertical().id_salt(tab);
        let max_h = if touch { max_h } else { max_h - th.size.control_h - th.sp.sm };
        scroll
            .auto_shrink([false, true])
            // Wysokość z ekranu, nie z poprzedniej klatki okna modalnego.
            // auto_shrink nadal dopasowuje obszar do krótszej treści.
            .min_scrolled_height(max_h)
            .max_height(max_h)
            .show(ui, |ui| {
                ui.set_width(if touch { width - 10. } else { (width - 10.).max(812.) });
                // Odstęp kolumn = odstęp poziomy; w kolumnach wraca zwykły.
                ui.spacing_mut().item_spacing.x = th.sp.lg * 2.0;
                ui.columns(if touch { 1 } else { 2 }, |cols| {
                    let (left, right) = cols.split_at_mut(1);
                    let ui = &mut left[0];
                    ui.spacing_mut().item_spacing = vec2(th.sp.sm, 2.0);
                    if tab == 3 {
                        layout_settings(ui, &mut right[0], &mut s, screen);
                        return;
                    }
                    if tab == 0 {
                        play_settings(ui, &mut s, &mut popups);
                        if touch { return; }
                    }
                    if tab == 1 {
                        sound_section(ui, &mut s, &mut mixer);
                        if !touch {
                            let ui = &mut right[0];
                            ui.spacing_mut().item_spacing = vec2(th.sp.sm, 2.);
                            section_caption(ui, t::SETTINGS_DICE);
                            let red_popup = dice_row(ui, t::SET_DICE_ATTACK, &mut s.dice.attack, true);
                            let green_popup = dice_row(ui, t::SET_DICE_DEFENSE, &mut s.dice.defense, false);
                            popups.extend([red_popup, green_popup]);
                        }
                        return;
                    }
                    if tab == 2 {
                        section_caption(ui, t::SETTINGS_GRAPHICS);
                        let g = &mut s.graphics;
                        #[cfg(target_arch = "wasm32")]
                        if let Ok(window) = window.single() {
                            use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
                            let api = if scene::WEBGL2 { "WebGL 2" } else { "WebGPU" };
                            let mode = if crate::web::software_renderer() { "CPU" } else { "GPU" };
                            let quality = if gfx.high { t::QUALITY_HIGH } else if gfx.medium { t::QUALITY_MEDIUM } else if gfx.potato { t::QUALITY_POTATO } else { t::QUALITY_LOW };
                            let fps = diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS)
                                .and_then(|d| d.smoothed()).unwrap_or_default();
                            ui.label(RichText::new(format!(
                                "{api} · {mode} · {quality} · {}×{} · {fps:.0} FPS",
                                window.physical_width(), window.physical_height()
                            )).font(th.body()).color(th.col.info));
                        }
                        setting_row(ui, t::SET_QUALITY, Some(t::SET_QUALITY_HINT), |ui| {
                            segmented(
                                ui,
                                &mut g.preset,
                                &[
                                    (GraphicsPreset::Auto, t::AUTO),
                                    (GraphicsPreset::Potato, t::QUALITY_POTATO),
                                    (GraphicsPreset::Low, t::QUALITY_LOW),
                                    (GraphicsPreset::Medium, t::QUALITY_MEDIUM),
                                    (GraphicsPreset::High, t::QUALITY_HIGH),
                                ],
                            );
                        });
                        #[cfg(target_arch = "wasm32")]
                        setting_row(ui, "Resolution", Some("Native uses every display pixel. The other limits keep the window shape. Auto follows quality and frame rate."), |ui| {
                            use crate::data_update::WebResolution::*;
                            segmented(ui, &mut g.resolution, &[(Auto, t::AUTO), (P720, "720p"), (P1080, "1080p"), (P1440, "1440p"), (Native, "Native")]);
                        });
                        gfx_row(ui, t::SET_SHADOWS, None, &mut g.shadows);
                        gfx_row(ui, t::SET_REFLECTIONS, None, &mut g.reflections);
                        for (title, hint, value, supported) in [
                            (t::SET_BLOOM, None, &mut g.bloom, support.bloom),
                            (
                                t::SET_SSAO,
                                Some(t::SET_SSAO_HINT),
                                &mut g.ssao,
                                support.ssao,
                            ),
                        ] {
                            if supported {
                                gfx_row(ui, title, hint, value);
                            } else {
                                setting_row(ui, title, None, |ui| {
                                    ui.weak("Unavailable in WebGL 2");
                                });
                            }
                        }
                        let remote_mat = game.session.as_ref().and_then(|s| s.remote_mat());
                        mat_popup =
                            mat_row(ui, &mut s.mat, &pack.mats(), remote_mat, overlays.mat_list);
                        let ui = right.first_mut().unwrap_or(ui);
                        ui.spacing_mut().item_spacing = vec2(th.sp.sm, 2.);
                        section_caption(ui, t::SETTINGS_LIGHT);
                        light_section(ui, &mut s.graphics);
                        if !touch { return; }
                    }
                    let ui = right.first_mut().unwrap_or(ui);
                    ui.spacing_mut().item_spacing = vec2(th.sp.sm, 2.);
                    section_caption(ui, t::SETTINGS_ADVANCED);
                    bool_row(
                        ui,
                        "advanced",
                        t::SET_ADVANCED,
                        t::SET_ADVANCED_HINT,
                        &mut s.advanced,
                    );
                    if !cfg!(target_arch = "wasm32") || s.advanced {
                        section_caption(ui, t::SETTINGS_DATA);
                    }
                    #[cfg(feature = "self-update")]
                    bool_row(
                        ui,
                        "auto_update_app",
                        t::AUTO_UPDATE_APP,
                        t::AUTO_UPDATE_APP_HINT,
                        &mut s.auto_update_app,
                    );
                    #[cfg(not(target_arch = "wasm32"))]
                    bool_row(
                        ui,
                        "updates",
                        t::CHECK_UPDATES,
                        t::CHECK_UPDATES_HINT,
                        &mut s.check_updates,
                    );
                    if s.advanced {
                        ui.add_space(th.sp.xs);
                        card_data(ui, th, &mut card, &mut pack);
                    }
                });
            });
    });
    raise(&ctx, id);
    // Lista mat (popup `ComboBox`) nad oknem: `raise` przesuwa okno na wierzch w każdej
    // klatce, a popup tylko w klatce otwarcia, więc bez tego od drugiej klatki górna część
    // listy chowa się pod oknem (sprawdzone zrzutem). Podwarstwa idzie zawsze tuż nad rodzicem.
    popups.push(mat_popup);
    for p in popups {
        if egui::Popup::is_id_open(&ctx, p) {
            ctx.set_sublayer(
                egui::LayerId::new(egui::Order::Foreground, id),
                egui::LayerId::new(egui::Order::Foreground, p),
            );
        }
    }
    if settings.layout_slot != s.layout_slot
        || settings.layout != s.layout
        || settings.show_journal != s.show_journal
    {
        panels.chat_open = false;
    }
    if *settings != s {
        *settings = s;
    }
    if close || resp.backdrop_response.clicked() {
        overlays.settings = false;
        overlays.mat_list = false;
    }
    Ok(())
}

/// Światło (UI.7e): kółko kierunku słońca wokół miniatury maty (klik albo przeciąganie; strona
/// gracza na dole) i suwaki siły słońca, doświetlenia cieni i wysokości słońca.
fn light_section(ui: &mut Ui, g: &mut GraphicsSettings) {
    let th = theme::of(ui);
    let narrow = crate::mobile::touch_ui() && ui.available_width() < 410.;
    let lights = |ui: &mut Ui| {
        sun_wheel(ui, &mut g.sun_azimuth, g.sun_elevation);
        ui.add_space(th.sp.sm);
        ui.vertical(|ui| {
            // Nazwa i suwak w jednym wierszu: sekcja nie wydłuża lewej kolumny okna (1280x720).
            let slider = |ui: &mut Ui,
                          title: &str,
                          hint: &str,
                          v: &mut u16,
                          r: (u16, u16, u16),
                          unit: &str| {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(84.0, 20.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(84.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(title)
                                        .font(th.small())
                                        .color(th.col.text_muted),
                                )
                                .truncate(),
                            )
                            .on_hover_text(hint);
                        },
                    );
                    // Pole wartości stałej szerokości: suwaki równej długości.
                    ui.spacing_mut().interact_size.x = 58.0;
                    ui.spacing_mut().slider_width =
                        (ui.available_width() - 58.0 - ui.spacing().item_spacing.x).max(60.0);
                    ui.add(egui::Slider::new(v, r.0..=r.2).suffix(unit).step_by(5.0))
                        .on_hover_text(hint);
                });
            };
            slider(
                ui,
                t::SET_SUN,
                t::SET_SUN_HINT,
                &mut g.light,
                LIGHT_PCT,
                "%",
            );
            slider(
                ui,
                t::SET_FILL,
                t::SET_FILL_HINT,
                &mut g.fill,
                FILL_PCT,
                "%",
            );
            slider(
                ui,
                t::SET_SUN_HEIGHT,
                t::SET_SUN_HEIGHT_HINT,
                &mut g.sun_elevation,
                SUN_ELEVATION,
                "°",
            );
            let d = GraphicsSettings::default();
            let is_default = g.light == d.light
                && g.fill == d.fill
                && g.sun_azimuth == d.sun_azimuth
                && g.sun_elevation == d.sun_elevation;
            ui.add_space(2.0);
            if ui
                .add_enabled(!is_default, button(Kind::Ghost, t::RESET_LIGHT).small())
                .clicked()
            {
                g.light = d.light;
                g.fill = d.fill;
                g.sun_azimuth = d.sun_azimuth;
                g.sun_elevation = d.sun_elevation;
            }
        });
    };
    if narrow {
        ui.vertical(lights);
    } else {
        ui.horizontal_top(lights);
    }
}

/// Kółko kierunku słońca: miniatura maty (strona gracza na dole, jej krawędź wyróżniona),
/// okrąg z uchwytem słońca i cień kołka w środku maty w przeciwną stronę (dłuższy przy niskim
/// słońcu). Kąt jak kurs rdzenia: 0 = góra (strona przeciwnika), zgodnie z zegarem.
fn sun_wheel(ui: &mut Ui, azimuth: &mut u16, elevation: u16) {
    let th = theme::of(ui);
    let c = &th.col;
    let size = 118.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click_and_drag());
    let center = rect.center();
    let ring = size / 2.0 - 9.0;
    if let Some(p) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        let d = p - center;
        if d.length() > 4.0 {
            let deg = d.x.atan2(-d.y).to_degrees().rem_euclid(360.0);
            *azimuth = (deg.round() as u16) % 360;
        }
    }
    let p = ui.painter();
    let hov = resp.hovered() || resp.dragged();
    let ring_col = if hov { c.border_strong } else { c.border };
    p.circle_stroke(
        center,
        ring,
        Stroke::new(if hov { 2.0 } else { 1.5 }, ring_col),
    );
    // Mata (granat) z krawędzią gracza na dole.
    let half = ring * 0.52;
    let mat = egui::Rect::from_center_size(center, vec2(half * 2.0, half * 2.0));
    let corner = CornerRadius::same(2);
    p.rect_filled(mat, corner, egui::Color32::from_rgb(28, 40, 78));
    p.rect_stroke(
        mat,
        corner,
        Stroke::new(1.0, c.border_strong),
        StrokeKind::Inside,
    );
    p.line_segment(
        [
            pos2(mat.min.x + 3.0, mat.max.y - 2.0),
            pos2(mat.max.x - 3.0, mat.max.y - 2.0),
        ],
        Stroke::new(2.0, c.accent),
    );
    let a = f32::from(*azimuth % 360).to_radians();
    let dir = vec2(a.sin(), -a.cos());
    // Cień kołka w środku maty: długość jak 1 / tg(wysokości), przycięta do maty.
    let el = f32::from(elevation.clamp(SUN_ELEVATION.0, SUN_ELEVATION.2)).to_radians();
    let len = (12.0 / el.tan()).min(half - 3.0);
    p.line_segment(
        [center, center - dir * len],
        Stroke::new(4.0, egui::Color32::from_black_alpha(170)),
    );
    p.circle_filled(center, 3.0, c.text);
    // Słońce na okręgu i promień w stronę maty.
    let sun = center + dir * ring;
    let r = if hov { 8.0 } else { 7.0 };
    p.line_segment(
        [sun, center + dir * (half + 2.0)],
        Stroke::new(1.0, c.warning.gamma_multiply(0.6)),
    );
    p.circle_filled(sun, r, c.warning);
    p.circle_stroke(sun, r, Stroke::new(1.0, c.panel));
    resp.on_hover_text(t::SET_SUN_DIR_HINT)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// Wybór maty (UI.7c): maty z paczki i mata z gwiazdami; pusty wybór = domyślna (pierwsza
/// z listy domyślnych w `scene.rs`). Lista w dwóch grupach wg wymiarów grafiki w paczce:
/// "High resolution" i "Standard". `open`: lista rozwinięta (krok skryptu
/// `UiOpen("settings.mat")`). Zwraca identyfikator popupu listy (do trzymania go nad oknem).
fn mat_row(
    ui: &mut Ui,
    mat: &mut String,
    mats: &[MatEntry],
    remote: Option<&str>,
    open: bool,
) -> Id {
    let label = |m: &str| match m {
        "" => t::MAT_DEFAULT_LABEL.to_string(),
        MAT_STARS => t::MAT_STARS_LABEL.to_string(),
        m => scene::mat_label(m),
    };
    if let Some(id) = remote {
        setting_row(ui, t::SET_HOST_MAT, Some(t::SET_MAT_HINT), |ui| {
            if id == MAT_STARS || mats.iter().any(|e| e.name == id) {
                ui.label(label(id));
            } else {
                ui.label(t::MAT_MISSING_LABEL);
            }
        });
        return Id::NULL;
    }
    let mut popup = Id::NULL;
    setting_row(ui, t::SET_MAT, Some(t::SET_MAT_HINT), |ui| {
        let picker = egui::ComboBox::from_id_salt("ui2_set_mat")
            .selected_text(label(mat))
            .height(520.0);
        let picker = if crate::mobile::touch_ui() {
            picker
                .truncate()
                .height((ui.ctx().content_rect().height() * 0.44).min(360.))
        } else {
            picker
        };
        let r = picker.show_ui(ui, |ui| {
            if crate::mobile::touch_ui() {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.set_width((ui.ctx().content_rect().width() - 72.).clamp(180., 290.));
            }
            for m in ["", MAT_STARS] {
                ui.selectable_value(mat, m.to_string(), label(m));
            }
            // Grupy z wymiarów grafiki w paczce (`MatEntry::high_res`), nie z listy nazw.
            for (high, caption) in [(true, t::MAT_GROUP_HIGH), (false, t::MAT_GROUP_STANDARD)] {
                let group: Vec<&MatEntry> = mats.iter().filter(|e| e.high_res() == high).collect();
                if group.is_empty() {
                    continue;
                }
                ui.add_space(4.0);
                w::caption(ui, caption);
                for e in group {
                    let text = match e.side {
                        Some(s) => format!("{}  ·  {s} px", label(&e.name)),
                        None => label(&e.name),
                    };
                    ui.selectable_value(mat, e.name.clone(), text);
                }
            }
        });
        // Identyfikator popupu jak w `ComboBox` (przycisk `.with("popup")`); liczony z odpowiedzi,
        // bo `from_id_salt` miesza sól inaczej niż `make_persistent_id(&str)`.
        popup = r.response.id.with("popup");
        if open && !egui::Popup::is_id_open(ui.ctx(), popup) {
            egui::Popup::open_id(ui.ctx(), popup);
            ui.ctx().request_repaint();
        }
    });
    popup
}

/// Wybór typu kości 3D (krok 12b.7): typy z modu, lokalnie. Zwraca identyfikator popupu listy.
fn dice_row(ui: &mut Ui, title: &str, skin: &mut DiceSkin, red: bool) -> Id {
    let mut popup = Id::NULL;
    let shown = skin.for_color(red);
    setting_row(ui, title, Some(t::SET_DICE_HINT), |ui| {
        let r = egui::ComboBox::from_id_salt(("ui2_set_dice", red))
            .selected_text(t::dice_skin(shown, red))
            .show_ui(ui, |ui| {
                for k in DiceSkin::options(red) {
                    ui.selectable_value(skin, *k, t::dice_skin(*k, red));
                }
            });
        popup = r.response.id.with("popup");
    });
    popup
}

// Dane kart (tylko przy `Diagnostics and network`): wersja w użyciu, sprawdzanie, wersje
/// w magazynie z przypinaniem (z dawnego `data_update::settings_ui`).
fn card_data(ui: &mut Ui, th: &Theme, card: &mut CardData, pack: &mut Pack) {
    let current = match (&pack.active.info, pack.data()) {
        (Some(i), _) => t::version_line(i),
        (None, Some(d)) => format!(
            "{}  {}",
            &d.manifest.data_hash[..d.manifest.data_hash.len().min(8)],
            t::NO_STORE
        ),
        (None, None) => t::NO_CARD_DATA.into(),
    };
    ui.label(
        RichText::new(current)
            .font(th.small_strong())
            .color(th.col.text),
    );
    ui.horizontal(|ui| {
        if card.check == CheckState::Running {
            crate::ui2::widgets::busy(ui);
        }
        let line = match &card.check {
            CheckState::Disabled(s) => *s,
            CheckState::Running => t::CHECKING,
            CheckState::Done(s) => s.as_str(),
        };
        w::muted(ui, line);
    });
    if let Some(n) = &card.notice {
        ui.label(RichText::new(n).font(th.small()).color(th.col.info));
    }
    if !card.has_store() {
        return;
    }
    let versions = card.versions();
    let pinned = card.pinned().map(str::to_string);
    let in_use = pack.active.info.as_ref().map(|i| i.data_hash.clone());
    let mut action: Option<Option<String>> = None;
    ui.add_space(th.sp.xs);
    w::caption(ui, t::VERSIONS);
    egui::ScrollArea::vertical()
        .id_salt("ui2_versions")
        .max_height(120.0)
        .show(ui, |ui| {
            for v in &versions {
                ui.horizontal(|ui| {
                    let is_pinned = pinned.as_deref() == Some(v.data_hash.as_str());
                    let label = if is_pinned { t::UNPIN } else { t::PIN };
                    if ui
                        .add(button(Kind::Ghost, label).small().selected(is_pinned))
                        .clicked()
                    {
                        action = Some((!is_pinned).then(|| v.data_hash.clone()));
                    }
                    let date = format_time(v.created);
                    let mut line = format!("{}  {}", &date[..10], t::version_line(v));
                    if is_pinned {
                        line = format!("{line}  ({})", t::PINNED);
                    }
                    let used = in_use.as_deref() == Some(v.data_hash.as_str());
                    if used {
                        line = format!("{line}  ({})", t::IN_USE);
                    }
                    let color = if used { th.col.text } else { th.col.text_muted };
                    // Przycięty do kolumny (pełny skrót po najechaniu na wiersz).
                    ui.add(
                        egui::Label::new(RichText::new(line).font(th.small()).color(color))
                            .truncate(),
                    );
                })
                .response
                .on_hover_text(&v.data_hash);
            }
        });
    if let Some(a) = action
        && let Err(e) = card.pin(pack, a.as_deref())
    {
        card.notice = Some(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modal_header_and_scroll_fit_small_windows_at_all_scales() {
        for (x, y) in [
            (640, 360),
            (800, 600),
            (1024, 576),
            (1280, 720),
            (1366, 768),
            (1920, 1080),
        ] {
            for pct in SCALE_STEPS {
                for journal in [false, true] {
                    let scale = fit_scale(pct.max(100), x, y, journal);
                    let logical = vec2(x as f32, y as f32) / scale;
                    let (top, w, h) = settings_bounds(logical);
                    assert!(top + h + 94. <= logical.y + 0.01);
                    assert!(w + 64. <= logical.x + 0.01);
                    assert!(w >= 822. && h >= 490.);
                }
            }
        }
    }

    #[test]
    fn solo_pacing_switches_between_manual_and_automatic() {
        let mut s = AppSettings::default();
        set(&mut s, "bot_manual", "true").unwrap();
        assert!(s.bot_pace.manual);
        set(&mut s, "bot_manual", "false").unwrap();
        assert!(!s.bot_pace.manual);
    }

    #[test]
    fn ship_label_switch_remembers_individual_fields() {
        let mut settings = AppSettings::default();
        for field in ["initiative", "hull", "shields", "turret", "dial"] {
            set(&mut settings, &format!("ship_labels.{field}"), "off").unwrap();
        }
        set(&mut settings, "ship_labels.hull", "on").unwrap();
        set(&mut settings, "ship_labels", "false").unwrap();
        assert!(!settings.ship_labels.enabled);
        assert!(set(&mut settings, "ship_labels.hull", "?").is_err());
        set(&mut settings, "ship_labels", "true").unwrap();
        let l = settings.ship_labels;
        assert!(l.enabled && l.hull && !l.shields && !l.initiative && !l.turret && !l.dial);
    }

    #[test]
    fn card_view_is_independent_of_ship_hover() {
        let mut s = AppSettings::default();
        assert_eq!(s.card_view, CardView::Original);
        set(&mut s, "zoom_cards_on_hover", "false").unwrap();
        assert!(s.hover_cards && !s.zoom_cards_on_hover);
        set(&mut s, "hover_cards", "false").unwrap();
        set(&mut s, "zoom_cards_on_hover", "true").unwrap();
        assert!(!s.hover_cards && s.zoom_cards_on_hover);
        for (value, expected) in [
            ("names", CardView::Names),
            ("descriptions", CardView::Descriptions),
            ("original", CardView::Original),
        ] {
            set(&mut s, "card_view", value).unwrap();
            assert_eq!(s.card_view, expected);
            assert!(!s.hover_cards);
        }
        assert!(set(&mut s, "card_view", "unknown").is_err());
    }

    #[test]
    fn click_saved_layouts_and_reset_only_the_selected_one() {
        use crate::data_update::LayoutSlot;
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let mut settings = AppSettings::default();
        let mut frame = |events, label: &str| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..default()
                },
                |ui| {
                    ui.set_width(850.);
                    ui.columns(2, |cols| {
                        let (left, right) = cols.split_at_mut(1);
                        layout_settings(
                            &mut left[0],
                            &mut right[0],
                            &mut settings,
                            vec2(1280., 720.),
                        );
                    });
                },
            );
            output.textures_delta.clear();
            let pos = output.shapes.iter().find_map(|s| {
                let egui::Shape::Text(text) = &s.shape else {
                    return None;
                };
                text.galley
                    .text()
                    .eq_ignore_ascii_case(label)
                    .then(|| text.pos + text.galley.size() * 0.5)
            });
            (pos, settings.layout_slot, settings.layout)
        };
        let mut click = |label| {
            let pos = frame(vec![], label)
                .0
                .unwrap_or_else(|| panic!("missing {label}"));
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: default(),
            };
            frame(vec![egui::Event::PointerMoved(pos), pointer(true)], label);
            frame(vec![pointer(false)], label)
        };
        assert_eq!(click("Compact").2.queue, QueueMode::Compact);
        assert!(click("Layout 2").2.cards_left);
        assert!(!click("Right").2.cards_left);
        assert!(click("Reset layout").2.cards_left);
        let (_, slot, prefs) = click("Layout 1");
        assert_eq!(slot, LayoutSlot::One);
        assert_eq!(prefs.queue, QueueMode::Compact);
        let cards = frame(vec![], "Cards").0.unwrap();
        let pointer = |pos, button, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: default(),
        };
        let primary = egui::PointerButton::Primary;
        frame(
            vec![
                egui::Event::PointerMoved(cards),
                pointer(cards, primary, true),
            ],
            "",
        );
        let moved = cards - vec2(12., 0.);
        frame(vec![egui::Event::PointerMoved(moved)], "");
        let layout = frame(vec![pointer(moved, primary, false)], "").2;
        assert!(layout.positions[5].is_some());
        let mut swap = |label| {
            let pos = frame(vec![], label).0.unwrap();
            let button = egui::PointerButton::Secondary;
            frame(
                vec![egui::Event::PointerMoved(pos), pointer(pos, button, true)],
                "",
            );
            frame(vec![pointer(pos, button, false)], "").2
        };
        swap("Cards");
        assert_eq!(swap("Console").positions[7], layout.positions[5]);
    }

    #[test]
    fn test_buttons_preview_their_own_group_without_changing_levels() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let mut settings = AppSettings::default();
        let mut mixer = Mixer::default();
        let mut frame = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..default()
                },
                |ui| {
                    ui.set_width(390.);
                    sound_section(ui, &mut settings, &mut mixer);
                },
            );
            output.textures_delta.clear();
            let buttons = output
                .shapes
                .iter()
                .filter_map(|s| {
                    let egui::Shape::Text(text) = &s.shape else {
                        return None;
                    };
                    (text.galley.text() == t::SET_TEST_AUDIO)
                        .then(|| text.pos + text.galley.size() * 0.5)
                })
                .collect::<Vec<_>>();
            (buttons, mixer.preview.take())
        };
        let (buttons, preview) = frame(vec![]);
        assert_eq!(buttons.len(), 5);
        assert!(preview.is_none());
        for (pos, group) in buttons.into_iter().zip([
            SoundGroup::Ships,
            SoundGroup::Bombs,
            SoundGroup::Dice,
            SoundGroup::Tokens,
            SoundGroup::Interface,
        ]) {
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: default(),
            };
            frame(vec![egui::Event::PointerMoved(pos), pointer(true)]);
            assert_eq!(frame(vec![pointer(false)]).1, Some(group));
        }
        assert_eq!(settings, AppSettings::default());
    }

    #[test]
    fn volume_settings_accept_percentages_and_reject_invalid_values() {
        let mut s = AppSettings::default();
        for (key, value) in [
            ("master_volume", "72"),
            ("table_volume", "0"),
            ("bomb_volume", "100"),
            ("dice_volume", "41"),
            ("token_volume", "12"),
            ("ui_volume", "11"),
        ] {
            set(&mut s, key, value).unwrap();
            let prev = s.clone();
            for bad in ["-1", "101", "loud"] {
                assert!(set(&mut s, key, bad).is_err());
                assert_eq!(s, prev);
            }
        }
        assert_eq!(
            (
                s.master_volume,
                s.table_volume,
                s.bomb_volume(),
                s.dice_volume(),
                s.token_volume(),
                s.ui_volume
            ),
            (72, 0, 100, 41, 12, 11)
        );
    }

    #[test]
    fn set_by_name() {
        let mut s = AppSettings::default();
        set(&mut s, "show_journal", "true").unwrap();
        set(&mut s, "hover_cards", "false").unwrap();
        set(&mut s, "ui_scale_pct", "125").unwrap();
        set(&mut s, "player_name", " Wedge ").unwrap();
        set(&mut s, "camera_controls", "Orbit").unwrap();
        assert_eq!(s.camera_controls, CameraControls::Orbit);
        assert!(set(&mut s, "camera_controls", "unknown").is_err());
        set(&mut s, "camera_controls", "TTS").unwrap();
        assert_eq!(s.camera_controls, CameraControls::Tts);
        set(&mut s, "graphics.preset", "High").unwrap();
        set(&mut s, "graphics.shadows", "off").unwrap();
        set(&mut s, "graphics.bloom", "auto").unwrap();
        assert!(s.show_journal && !s.hover_cards);
        assert_eq!(s.ui_scale_pct, 125);
        assert_eq!(s.player_name, "Wedge");
        assert_eq!(s.graphics.preset, GraphicsPreset::High);
        assert_eq!(s.graphics.shadows, Some(false));
        assert_eq!(s.graphics.bloom, None);
        set(&mut s, "ui_scale_pct", "auto").unwrap();
        assert_eq!(s.ui_scale_pct, 0);
        assert!(set(&mut s, "show_journal", "maybe").is_err());
        assert!(set(&mut s, "journal", "true").is_err());
        set(&mut s, "dice.attack", "Crystal").unwrap();
        set(&mut s, "dice.defense", "metal").unwrap();
        assert_eq!(s.dice.attack, DiceSkin::Crystal);
        assert_eq!(s.dice.defense, DiceSkin::Metal);
        // Obrona nie ma modelu `Crystal`: wybór daje `Glitter`.
        assert_eq!(DiceSkin::Crystal.for_color(false), DiceSkin::Glitter);
        assert!(set(&mut s, "dice.attack", "pink").is_err());
    }

    #[test]
    fn scale_keeps_controls_visible_on_small_windows() {
        for (w, h) in [(960, 540), (1280, 720), (1366, 768), (1920, 1080)] {
            for journal in [false, true] {
                let scale = fit_scale(200, w, h, journal);
                let layout = super::super::layout::compute(
                    egui::vec2(w as f32 / scale, h as f32 / scale),
                    super::super::layout::LayoutFlags {
                        journal,
                        dock: true,
                        console: true,
                        ..Default::default()
                    },
                );
                assert!(
                    layout.console.width() >= 680. && layout.console.height() >= 200.,
                    "{layout:?}"
                );
                assert!(layout.queue.height() >= 120.);
            }
        }
        assert_eq!(fit_scale(150, 2560, 1440, true), 1.5);
    }

    #[test]
    fn scale_auto_and_explicit() {
        let mut s = AppSettings::default();
        assert_eq!(scale_pct(&s, 720), 100);
        assert_eq!(scale_pct(&s, 1009), 125);
        s.ui_scale_pct = 150;
        assert_eq!(scale_pct(&s, 720), 150);
        s.ui_scale_pct = 1000;
        assert_eq!(scale_pct(&s, 720), 400);
    }

    #[test]
    fn window_on_a_disconnected_monitor_is_not_visible() {
        let mons = [(IVec2::ZERO, IVec2::new(1920, 1080))];
        let size = IVec2::new(1280, 720);
        assert!(window_visible(IVec2::new(100, 100), size, &mons));
        // Prawie całe poza ekranem, ale róg widać.
        assert!(window_visible(IVec2::new(1800, 1000), size, &mons));
        // Drugi monitor po prawej odłączony.
        assert!(!window_visible(IVec2::new(2200, 100), size, &mons));
        assert!(!window_visible(IVec2::new(-1500, 0), size, &mons));
    }
}
