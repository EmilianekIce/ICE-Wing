//! Dziennik z czatem (D3, krok UI.3): region `Layout::journal` w lewej kolumnie, widoczny wg
//! ustawienia `show_journal` (klawisz `J`, przycisk zamykania w nagłówku). Pełny log partii
//! (wiersze z `Game::journal`) i pole czatu. Przy schowanym dzienniku wiadomości czatu
//! i akcje przeciwnika pokazują toasty (`toasts.rs`). Logika przeniesiona z
//! `hud.rs::journal_panel`.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Id, RichText};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};
use icewing_core::action::Action;

use super::UiPanels;
use super::layout::Layout;
use super::theme::{self, Theme};
use super::widgets::{self as w, Glyph, Kind, button};
use crate::data_update::AppSettings;
use crate::game::{Game, GameCmd, GameInbox};
use crate::text::{self as t, LineKind};

pub struct JournalPlugin;

impl Plugin for JournalPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<JournalState>()
            .add_systems(EguiPrimaryContextPass, journal_panel.in_set(UiPanels));
    }
}

/// Pole czatu (lokalne).
#[derive(Resource, Debug, Default)]
pub struct JournalState {
    pub chat: String,
}

/// Kolor wiersza dziennika wg rodzaju.
pub fn line_color(th: &Theme, k: LineKind) -> Color32 {
    match k {
        LineKind::Chat => th.col.info,
        LineKind::Action => th.col.text,
        LineKind::Alert => th.col.warning,
        LineKind::Local => th.col.text_faint,
    }
}

fn journal_panel(
    mut contexts: EguiContexts,
    game: Res<Game>,
    layout: Res<Layout>,
    mut settings: ResMut<AppSettings>,
    mut state: ResMut<JournalState>,
    mut inbox: ResMut<GameInbox>,
) -> Result {
    if game.session.is_none() || !settings.show_journal {
        return Ok(());
    }
    let rect = layout.journal;
    if rect.height() <= 0.0 {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let mut send = false;
    let mut hide = false;
    w::panel_at(
        &ctx,
        Id::new("ui2_journal"),
        rect,
        w::panel_frame(th).inner_margin(egui::Margin::same(th.sp.sm as i8)),
        |ui| {
            ui.spacing_mut().item_spacing.y = th.sp.xs;
            ui.horizontal(|ui| {
                ui.add_space(th.sp.xs);
                ui.label(w::caption_text(ui, t::JOURNAL));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    hide = w::icon_button(ui, Glyph::Close, t::HIDE_JOURNAL).clicked();
                });
            });
            // Lista nad polem czatu (wysokość pola i odstępu z motywu).
            let input_h = th.size.control_h + th.sp.xs;
            let list_h = (ui.available_height() - input_h).max(0.0);
            egui::ScrollArea::vertical()
                .id_salt("ui2_journal_list")
                .max_height(list_h)
                .min_scrolled_height(list_h)
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for l in &game.journal {
                        let mut job = egui::text::LayoutJob::default();
                        if let Some(seq) = l.seq {
                            job.append(
                                &format!("{seq} "),
                                0.0,
                                egui::TextFormat::simple(th.small(), th.col.text_faint),
                            );
                        }
                        job.append(
                            &l.text,
                            0.0,
                            egui::TextFormat::simple(th.small(), line_color(th, l.kind)),
                        );
                        ui.add(egui::Label::new(job).wrap());
                    }
                });
            ui.horizontal(|ui| {
                let send_w = 56.0;
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.chat)
                        .font(th.body())
                        .desired_width(
                            (ui.available_width() - send_w - th.sp.xs - th.sp.sm * 2.0).max(40.0),
                        )
                        .hint_text(RichText::new(t::CHAT_HINT).color(th.col.text_faint)),
                );
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui
                    .add(button(Kind::Secondary, t::SEND).small().min_width(send_w))
                    .clicked()
                    || enter
                {
                    send = true;
                    if enter {
                        resp.request_focus();
                    }
                }
            });
        },
    );
    if hide {
        settings.show_journal = false;
    }
    if send && !state.chat.trim().is_empty() {
        let text = std::mem::take(&mut state.chat);
        inbox.0.push(GameCmd::Propose(Action::Chat {
            text: text.trim().to_string(),
        }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_colors_differ_by_kind() {
        let th = theme::get();
        let all = [
            LineKind::Chat,
            LineKind::Action,
            LineKind::Alert,
            LineKind::Local,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(line_color(th, *a), line_color(th, *b));
            }
        }
    }
}
