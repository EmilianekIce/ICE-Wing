//! Czat pod kolejką. J dodaje lub zamyka zakładkę dziennika.
//! Wiadomości pochodzą ze stanu gry, więc przetrwają migawkę i skracanie dziennika.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Id, RichText};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};
use icewing_core::action::{Action, MAX_CHAT_LEN};
use icewing_core::state::{ChatLine, GameId, PlayerId};

use super::UiPanels;
use super::layout::{Layout, LayoutState, QUEUE_COLLAPSED_W};
use super::theme::{self, Theme};
use super::widgets::{self as w, Glyph, Kind, button};
use crate::data_update::AppSettings;
use crate::game::{Game, GameCmd, GameInbox};
use crate::text::{self as t, LineKind};

pub struct JournalPlugin;

const CHAT_PAGE: usize = 100;

impl Plugin for JournalPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<JournalState>()
            .add_systems(EguiPrimaryContextPass, journal_panel.in_set(UiPanels));
    }
}

#[derive(Resource, Debug, Default)]
struct JournalState {
    game_id: Option<GameId>,
    draft: String,
    enabled: bool,
    journal: bool,
    /// Przy czytaniu wstecz nie przesuwamy początku z każdą nową wiadomością.
    history_start: Option<usize>,
    scroll_to: Option<usize>,
}

impl JournalState {
    fn sync(&mut self, game_id: GameId, enabled: bool) {
        if self.game_id != Some(game_id) {
            *self = Self {
                game_id: Some(game_id),
                ..default()
            };
        }
        // J oraz przełącznik w ustawieniach otwierają dziennik od razu.
        // Dopóki jest włączony, wybór zakładki należy do gracza.
        if self.enabled != enabled {
            self.enabled = enabled;
            self.journal = enabled;
        }
    }

    fn send(&mut self) -> Option<GameCmd> {
        let text = self.draft.trim();
        if text.is_empty() || text.len() > MAX_CHAT_LEN {
            return None;
        }
        let action = Action::Chat {
            text: text.to_owned(),
        };
        self.draft.clear();
        Some(GameCmd::Propose(action))
    }
}

fn unread_label(count: usize, compact: bool) -> String {
    let chat = t::CHAT;
    if count == 0 {
        return chat.into();
    }
    let count = if count > 99 {
        "99+".into()
    } else {
        count.to_string()
    };
    if compact {
        format!("{chat}\n{count}")
    } else {
        format!("{chat} ({count})")
    }
}

/// Kolor wiersza dziennika wg rodzaju.
pub fn line_color(th: &Theme, k: LineKind) -> Color32 {
    match k {
        LineKind::Chat => th.col.info,
        LineKind::Action => th.col.text,
        LineKind::Crit => th.col.danger,
        LineKind::Alert => th.col.warning,
        LineKind::Local => th.col.text_faint,
    }
}

fn journal_panel(
    mut contexts: EguiContexts,
    mut game: ResMut<Game>,
    layout: Res<Layout>,
    mut panels: ResMut<LayoutState>,
    mut settings: ResMut<AppSettings>,
    mut state: ResMut<JournalState>,
    mut inbox: ResMut<GameInbox>,
) -> Result {
    let Some(session) = game.session.as_ref() else {
        *state = JournalState::default();
        panels.chat_open = false;
        return Ok(());
    };
    let st = session.state();
    state.sync(
        st.game_id,
        crate::mobile::touch_ui() || settings.show_journal,
    );
    let rect = layout.journal;
    if rect.height() <= 0.0 {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let unread = game.unread_chat;
    if rect.width() <= QUEUE_COLLAPSED_W {
        w::panel_at(
            &ctx,
            Id::new("compact_chat"),
            rect,
            w::panel_frame(th).inner_margin(0),
            |ui| {
                ui.spacing_mut().button_padding = egui::Vec2::ZERO;
                let label = unread_label(unread, true);
                let color = if unread == 0 {
                    th.col.text
                } else {
                    th.col.accent
                };
                let text = RichText::new(label).font(th.small_strong()).color(color);
                if ui
                    .add_sized(ui.available_size(), egui::Button::new(text).frame(false))
                    .clicked()
                {
                    panels.chat_open = true;
                }
            },
        );
        return Ok(());
    }
    let mut read = false;
    w::panel_at(
        &ctx,
        Id::new("ui2_journal"),
        rect,
        w::panel_frame(th).inner_margin(egui::Margin::same(th.sp.sm as i8)),
        |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::splat(th.sp.xs);
            let jump = chat_tabs(ui, &mut state, &mut panels, unread);
            if !crate::mobile::touch_ui() && settings.show_journal != state.enabled {
                settings.show_journal = state.enabled;
            }
            let input_h = if state.journal {
                0.
            } else {
                th.size.control_h + th.sp.xs
            };
            let list_h = (ui.available_height() - input_h).max(0.0);
            let list = egui::ScrollArea::vertical()
                .id_salt(("ui2_journal_list", st.game_id, state.journal))
                .max_height(list_h)
                .min_scrolled_height(list_h)
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if !state.journal {
                        chat_messages(ui, &game.names, &st.chat, session.me(), &mut state);
                        if jump {
                            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                        }
                        return;
                    }
                    for l in game.journal.iter().filter(|l| l.kind != LineKind::Chat) {
                        let mut job = egui::text::LayoutJob::default();
                        if let Some(seq) = l.seq {
                            job.append(
                                &format!("{seq} "),
                                0.0,
                                egui::TextFormat::simple(th.small(), th.col.text_faint),
                            );
                        }
                        let font = if l.kind == LineKind::Crit {
                            th.small_strong()
                        } else {
                            th.small()
                        };
                        job.append(
                            &l.text,
                            0.0,
                            egui::TextFormat::simple(font, line_color(th, l.kind)),
                        );
                        ui.add(egui::Label::new(job).wrap());
                    }
                });
            if !state.journal {
                let at_bottom =
                    list.state.offset.y + list.inner_rect.height() + 1. >= list.content_size.y;
                if at_bottom {
                    state.history_start = None;
                } else {
                    state
                        .history_start
                        .get_or_insert(st.chat.len().saturating_sub(CHAT_PAGE));
                }
                // Alt+Tab lub okno nad treścią czatu nie oznacza odczytania wiadomości.
                let visible = ctx.input(|i| i.focused)
                    && ctx.layer_id_at(list.inner_rect.center()) == Some(ui.layer_id());
                read = at_bottom && (visible || super::anim::clock(&ctx).frozen);
                if let Some(cmd) = chat_input(ui, &mut state) {
                    inbox.0.push(cmd);
                }
            }
        },
    );
    if read && unread > 0 {
        game.unread_chat = 0;
    }
    Ok(())
}

/// Kliknięcie Chat przełącza zakładkę i przewija do najnowszej wiadomości.
fn chat_tabs(
    ui: &mut egui::Ui,
    state: &mut JournalState,
    panels: &mut LayoutState,
    unread: usize,
) -> bool {
    ui.horizontal(|ui| {
        let kind = if unread > 0 {
            Kind::Primary
        } else {
            Kind::Ghost
        };
        let label = unread_label(unread, false);
        let chat = button(kind, &label)
            .small()
            .selected(!state.journal && unread == 0);
        let jump = ui.add(chat).clicked();
        if jump {
            state.journal = false;
        }
        if state.enabled {
            if ui
                .add(
                    button(Kind::Ghost, t::JOURNAL)
                        .small()
                        .selected(state.journal),
                )
                .clicked()
            {
                state.journal = true;
            }
            if crate::mobile::touch_ui() {
                return jump;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::icon_button(ui, Glyph::Close, t::HIDE_JOURNAL).clicked() {
                    state.enabled = false;
                    state.journal = false;
                }
            });
        } else if panels.chat_open {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::icon_button(
                    ui,
                    if ui.max_rect().center().x > ui.ctx().content_rect().center().x {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronLeft
                    },
                    t::COLLAPSE,
                )
                .clicked()
                {
                    panels.chat_open = false;
                }
            });
        }
        jump
    })
    .inner
}

fn chat_messages(
    ui: &mut egui::Ui,
    names: &t::PlayerNames,
    messages: &[ChatLine],
    me: PlayerId,
    state: &mut JournalState,
) {
    let th = theme::get();
    let start = messages
        .len()
        .saturating_sub(CHAT_PAGE)
        .min(state.history_start.unwrap_or(usize::MAX));
    let scroll_to = state.scroll_to.take();
    if start > 0
        && ui
            .add(button(Kind::Ghost, "Earlier messages").small())
            .clicked()
    {
        state.history_start = Some(start.saturating_sub(CHAT_PAGE));
        state.scroll_to = Some(start);
    }
    for (i, msg) in messages[start..].iter().enumerate() {
        let mut job = egui::text::LayoutJob::default();
        let color = if msg.from == me {
            th.col.text_muted
        } else {
            th.col.info
        };
        job.append(
            &format!("{}  ", names.get(msg.from)),
            0.,
            egui::TextFormat::simple(th.small_strong(), color),
        );
        job.append(
            &msg.text,
            0.,
            egui::TextFormat::simple(th.small(), th.col.text),
        );
        let line = ui.add(egui::Label::new(job).wrap());
        if scroll_to == Some(start + i) {
            line.scroll_to_me(Some(egui::Align::BOTTOM));
        }
    }
}

fn chat_input(ui: &mut egui::Ui, state: &mut JournalState) -> Option<GameCmd> {
    let th = theme::get();
    ui.horizontal(|ui| {
        let send_w = 56.0;
        let resp = ui.add(
            egui::TextEdit::singleline(&mut state.draft)
                .id_salt(("chat_input", state.game_id))
                .font(th.body())
                .desired_width(
                    (ui.available_width() - send_w - th.sp.xs - th.sp.sm * 2.0).max(40.0),
                )
                .hint_text(RichText::new(t::CHAT_HINT).color(th.col.text_faint)),
        );
        crate::mobile::edit(&resp, &mut state.draft);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let limit = (state.draft.trim().len() > MAX_CHAT_LEN)
            .then(|| format!("Message too long. Maximum {MAX_CHAT_LEN} bytes."));
        let send = ui.add(
            button(Kind::Secondary, t::SEND)
                .small()
                .min_width(send_w)
                .disabled(limit.as_deref()),
        );
        if send.clicked() || enter {
            resp.request_focus();
            return state.send();
        }
        None
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unread_tab_click_opens_chat_and_keeps_journal_available() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let mut state = JournalState::default();
        state.sync(GameId::default(), true);
        let mut frame = |events| {
            let mut result = (egui::Pos2::ZERO, false);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..default()
                },
                |ui| {
                    ui.set_width(222.);
                    result.0 = ui.cursor().min + egui::vec2(20., 12.);
                    result.1 = chat_tabs(ui, &mut state, &mut LayoutState::default(), 2);
                },
            );
            output.textures_delta.clear();
            result
        };
        let pos = frame(vec![]).0;
        let click = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: default(),
        };
        assert_eq!(unread_label(2, false), "Chat (2)");
        assert!(!frame(vec![egui::Event::PointerMoved(pos), click(true)]).1);
        assert!(frame(vec![click(false)]).1);
        assert!(!state.journal);
        assert!(state.enabled);
    }

    #[test]
    fn journal_toggles_preserve_draft_and_a_new_match_clears_it() {
        let mut state = JournalState::default();
        let id = GameId([1; 16]);
        state.sync(id, false);
        assert!(!state.journal);
        state.draft = "hello".into();
        state.sync(id, true);
        assert!(state.journal);
        state.journal = false;
        state.sync(id, true);
        assert!(!state.journal);
        state.sync(id, false);
        assert_eq!(state.draft, "hello");
        state.sync(GameId([2; 16]), false);
        assert!(state.draft.is_empty());
    }

    #[test]
    fn send_once_with_byte_limit_and_whitespace_handling() {
        let mut state = JournalState {
            draft: "  ".into(),
            ..default()
        };
        assert!(state.send().is_none());
        state.draft = "ę".repeat(MAX_CHAT_LEN / 2 + 1);
        assert!(state.send().is_none());
        assert!(!state.draft.is_empty());
        state.draft = "  gl hf  ".into();
        assert!(
            matches!(state.send(), Some(GameCmd::Propose(Action::Chat { text })) if text == "gl hf")
        );
        assert!(state.send().is_none());
    }

    #[test]
    fn line_colors_differ_by_kind() {
        let th = theme::get();
        let all = [
            LineKind::Chat,
            LineKind::Action,
            LineKind::Crit,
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
