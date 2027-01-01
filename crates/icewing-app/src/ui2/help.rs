//! Ściąga sterowania na żądanie (`F1` albo `Controls` w menu gry).
//! Klawisze z tabeli [`hotkeys::BINDINGS`] (jedno źródło), mysz i kamera z `text::MOUSE_HELP`.

use bevy::prelude::*;
use bevy_egui::EguiContexts;
use bevy_egui::egui::{self, Id, RichText, Ui, vec2};

use super::game_menu::{Overlays, modal, raise};
use super::hotkeys::{self, Panel, UiCmd};
use super::theme::{self, Theme};
use super::widgets::{self as w, Glyph};
use crate::data_update::{AppSettings, CameraControls};
use crate::text as t;

/// Opis polecenia klawisza.
pub fn describe(cmd: UiCmd) -> &'static str {
    match cmd {
        UiCmd::SelectOwn(_) => t::KEY_SELECT_OWN,
        UiCmd::SelectLayout(_) => "Switch saved layout",
        UiCmd::Ping => "Ping the mat",
        UiCmd::CycleOwn(d) if d < 0 => t::KEY_PREV_SHIP,
        UiCmd::CycleOwn(_) => t::KEY_NEXT_SHIP,
        UiCmd::Primary => t::KEY_PRIMARY,
        UiCmd::NextPhase => t::KEY_NEXT_PHASE,
        UiCmd::SoloNext => "Allow one bot action (Next button)",
        UiCmd::ArmAttack => t::KEY_ATTACK,
        UiCmd::Cancel => t::KEY_CANCEL,
        UiCmd::Undo => t::KEY_UNDO,
        UiCmd::Toggle(Panel::Cards) => t::KEY_CARDS,
        UiCmd::Toggle(Panel::Journal) => t::KEY_JOURNAL,
        UiCmd::Toggle(Panel::HoverCards) => t::KEY_HOVER,
        UiCmd::Toggle(Panel::ShipLabels) => t::KEY_SHIP_LABELS,
        UiCmd::FocusCamera => t::KEY_FOCUS,
        UiCmd::Help => t::KEY_HELP,
    }
}

/// Wiersze ściągi z tabeli klawiszy: `1`..`8` jako jeden wiersz `1-8`, drugi klawisz tego
/// samego polecenia (`NumpadEnter`) pominięty.
pub fn key_rows(mode: CameraControls) -> Vec<(String, &'static str)> {
    let mut rows: Vec<(String, &'static str)> = Vec::new();
    let mut seen: Vec<UiCmd> = Vec::new();
    let digits: Vec<&str> = hotkeys::BINDINGS
        .iter()
        .filter(|b| matches!(b.cmd, UiCmd::SelectOwn(_)))
        .map(|b| b.name)
        .collect();
    for b in hotkeys::bindings(mode) {
        match b.cmd {
            UiCmd::SelectOwn(_) => {
                if !seen.iter().any(|c| matches!(c, UiCmd::SelectOwn(_))) {
                    let name = match (digits.first(), digits.last()) {
                        (Some(a), Some(z)) if a != z => format!("{a}-{z}"),
                        _ => b.name.to_string(),
                    };
                    rows.push((name, describe(b.cmd)));
                }
            }
            UiCmd::SelectLayout(_) => {
                if !seen.iter().any(|c| matches!(c, UiCmd::SelectLayout(_))) {
                    rows.push(("Shift+1-3".into(), describe(b.cmd)));
                }
            }
            c if seen.contains(&c) => continue,
            c => rows.push((b.name.to_string(), describe(c))),
        }
        seen.push(b.cmd);
    }
    rows
}

fn row(ui: &mut Ui, th: &Theme, key: &str, what: &str, key_w: f32) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(key_w, th.size.control_h_small),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(key_w);
                w::keycap(ui, key);
            },
        );
        ui.label(RichText::new(what).font(th.body()).color(th.col.text_muted));
    });
}

fn ability_help(ui: &mut Ui) {
    ui.add_space(theme::of(ui).sp.sm);
    w::caption(ui, "Card abilities");
    w::muted(
        ui,
        "Both players must confirm the same settings. In Solo, only you confirm.",
    );
    for (mode, description) in [
        ("None", "Use each optional ability yourself."),
        (
            "May",
            "Mark abilities to trigger whenever legal. Online, compare both squads and agree on one list. In Solo, choose your own abilities. The bot plays as usual. You still choose targets and roll dice.",
        ),
        (
            "Queue",
            "Agree on a limit. Using an ability too early queues it for its next legal opportunity. Use × to remove it.",
        ),
    ] {
        ui.strong(mode);
        w::muted(ui, description);
    }
}

/// Okno ściągi.
pub fn help_window(
    mut contexts: EguiContexts,
    mut overlays: ResMut<Overlays>,
    settings: Res<AppSettings>,
) -> Result {
    if !overlays.help {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let mut close = false;
    let id = Id::new("ui2_help");
    let resp = modal(id, None).show(&ctx, |ui| {
        if crate::mobile::touch_ui() {
            ui.set_width((ctx.content_rect().width()-48.).clamp(230.,410.));
            ui.horizontal(|ui|{
                ui.heading("Touch controls");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    close=w::icon_button(ui,Glyph::Close,t::CLOSE).clicked();
                });
            });
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height()-128.).max(90.)).show(ui,|ui|{
                for (title,details) in [
                    ("Table","Tap a ship to select it. Drag to position a piece during setup. Move two fingers to pan or pinch to zoom."),
                    ("Ships","Swipe either squad to see more ships. Tap a ship or its queue row to select it."),
                    ("Ship labels","Choose which details appear beside ships in Settings under Play."),
                    ("Pilot","Use the tabs and scroll down for the full console. Tap the active bottom tab again to return to the table."),
                    ("Cards","Tap a name to read the card or tap Use to activate it."),
                    ("Log","Check chat, your journal and the last dice rolls."),
                    ("Tools","Fit or tilt the camera, rotate pieces, toggle Shift or Point, cancel or undo."),
                    ("Round and phase","Tap the phase at the top for match details, clock, statistics, score and mission.")
                ] {
                    w::caption(ui,title);
                    ui.label(details);
                }
                ability_help(ui);
            });
            return;
        }
        ui.set_width(720.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t::CONTROLS)
                    .font(th.heading())
                    .color(th.col.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = w::icon_button(ui, Glyph::Close, t::CLOSE).clicked();
            });
        });
        ui.add_space(th.sp.sm);
        egui::ScrollArea::vertical()
            .max_height((ctx.content_rect().height() - 112.).max(90.))
            .show(ui, |ui| {
                ui.columns(2, |cols| {
                    cols[0].spacing_mut().item_spacing.y = th.sp.xs;
                    w::caption(&mut cols[0], t::HELP_KEYS);
                    for (k, what) in key_rows(settings.camera_controls) {
                        row(&mut cols[0], th, &k, what, 96.0);
                    }
                    cols[1].spacing_mut().item_spacing.y = th.sp.xs;
                    w::caption(&mut cols[1], t::HELP_MOUSE);
                    for (k, what) in t::MOUSE_HELP {
                        row(&mut cols[1], th, k, what, 120.0);
                    }
                    if settings.camera_controls == CameraControls::Tts {
                        for (k, what) in t::TTS_HELP {
                            row(&mut cols[1], th, k, what, 120.0);
                        }
                    }
                    ability_help(&mut cols[1]);
                });
            });
    });
    raise(&ctx, id);
    if close || resp.backdrop_response.clicked() {
        overlays.help = false;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_cover_every_command_once() {
        let rows = key_rows(CameraControls::Tts);
        assert!(
            rows.iter()
                .any(|r| r.0 == "Shift+A" && r.1 == t::KEY_ATTACK)
        );
        assert!(
            key_rows(CameraControls::Orbit)
                .iter()
                .any(|r| r.0 == "A" && r.1 == t::KEY_ATTACK)
        );
        assert_eq!(rows[0].0, "1-8");
        assert_eq!(rows.iter().filter(|r| r.1 == t::KEY_SELECT_OWN).count(), 1);
        assert_eq!(rows.iter().filter(|r| r.1 == t::KEY_NEXT_PHASE).count(), 1);
        assert!(
            rows.iter()
                .any(|r| r.0 == "Shift+Tab" && r.1 == t::KEY_PREV_SHIP)
        );
        assert!(rows.iter().any(|r| r.0 == "F1" && r.1 == t::KEY_HELP));
        assert!(rows.iter().any(|r| r.0 == "F" && r.1 == t::KEY_FOCUS));
        assert!(rows.iter().any(|r| r.0 == "L" && r.1 == t::KEY_SHIP_LABELS));
        assert!(
            rows.iter()
                .any(|r| r.0 == "N" && r.1 == describe(UiCmd::SoloNext))
        );
        assert!(!rows.iter().any(|r| r.0 == "NumpadEnter"));
        // Każde polecenie z tabeli ma wiersz.
        for b in hotkeys::BINDINGS {
            assert!(rows.iter().any(|r| r.1 == describe(b.cmd)), "{}", b.name);
        }
    }
}
