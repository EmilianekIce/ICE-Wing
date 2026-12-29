//! Lokalny szkic zgłoszenia. Dopiero kliknięcie „Publish report” wysyła tekst na publiczną listę.

use std::sync::mpsc::{Receiver, TryRecvError};

use bevy::prelude::*;
use bevy_egui::{
    EguiContexts,
    egui::{self, Id, RichText, Ui},
};

use super::{COPIED_SECS, Overlays, modal, raise};
use crate::game::Game;
use crate::text as t;
use crate::ui2::{
    theme,
    widgets::{self as w, Glyph, Kind, button},
};

mod post;

pub(super) const TITLE: &str = "Report a bug";
const REPORTS: &str = "https://icewing.net/bugs";
const MAX_SUMMARY: usize = 120;
const MAX_DESCRIPTION: usize = 3000;

pub(super) fn open(overlays: &mut Overlays) {
    // The APK serves its files from an isolated origin. The public form accepts
    // same-origin submissions only, so open it directly without forwarding data.
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window()
        && window.location().hostname().as_deref() == Ok("appassets.androidplatform.net")
    {
        let _ =
            window.open_with_url_and_target_and_features(REPORTS, "_blank", "noopener,noreferrer");
        return;
    }
    overlays.report = true;
}

#[derive(Default)]
enum Status {
    #[default]
    Editing,
    Sending(Receiver<post::Publication>),
    Done(post::Publication),
}

#[derive(Default)]
pub(super) struct Draft {
    summary: String,
    actual: String,
    steps: String,
    expected: String,
    copied_until: f64,
    status: Status,
}

fn build_label() -> String {
    let os = match std::env::consts::OS {
        "windows" => "Windows",
        "linux" => "Linux",
        "macos" => "macOS",
        _ if cfg!(target_arch = "wasm32") => "Web",
        other => other,
    };
    format!(
        "ICE-Wing {} · {os} · protocol {}",
        icewing_net::APP_VERSION,
        icewing_net::PROTO_VERSION
    )
}

impl Draft {
    fn body(&self) -> String {
        let mut body = self.actual.trim().to_owned();
        for (heading, value) in [
            ("Steps to reproduce", self.steps.trim()),
            ("Expected result", self.expected.trim()),
        ] {
            if !value.is_empty() {
                body.push_str(&format!("\n\n{heading}\n{value}"));
            }
        }
        body.push_str(&format!("\n\n{}", build_label()));
        body
    }

    fn payload(&self, body: &str) -> String {
        serde_json::json!({"title": self.summary.trim(), "description": body}).to_string()
    }

    fn blocked(&self, count: usize) -> Option<&'static str> {
        if matches!(self.status, Status::Sending(_)) {
            Some("Publishing…")
        } else if self.summary.trim().is_empty() || self.actual.trim().is_empty() {
            Some("Enter a summary and what happened.")
        } else if self.summary.chars().count() > MAX_SUMMARY {
            Some("Shorten the summary before publishing.")
        } else if count > MAX_DESCRIPTION {
            Some("Shorten the description before publishing.")
        } else {
            None
        }
    }

    fn poll(&mut self) {
        let Status::Sending(rx) = &self.status else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(post::UNCONFIRMED),
        };
        if result.is_ok() {
            *self = Self::default();
        }
        self.status = Status::Done(result);
    }
}

fn fields(ui: &mut Ui, draft: &mut Draft) {
    let th = theme::get();
    let touch = crate::mobile::touch_ui();
    ui.label("Your report will be public on icewing.net immediately. No sign-in required.");
    w::muted(
        ui,
        "Leave out private details and invite codes. No logs, chat or saves are attached.",
    );
    ui.add_space(th.sp.sm);
    w::caption(ui, "Summary");
    let summary = ui.add(
        egui::TextEdit::singleline(&mut draft.summary)
            .font(th.body())
            .char_limit(MAX_SUMMARY)
            .desired_width(f32::INFINITY)
            .margin(egui::vec2(8., if touch { 12. } else { 6. }))
            .hint_text("Give the problem a short title"),
    );
    let edited = crate::mobile::edit(&summary, &mut draft.summary);
    if edited {
        draft.summary = draft.summary.lines().collect::<Vec<_>>().join(" ");
    }
    let mut changed = edited || summary.changed();
    let length = draft.summary.chars().count();
    if length > MAX_SUMMARY {
        ui.colored_label(
            th.col.danger,
            format!("Summary too long · {length} / {MAX_SUMMARY}"),
        );
    }
    for (label, text, hint) in [
        (
            "What happened?",
            &mut draft.actual,
            "Describe the bug or error message",
        ),
        (
            "Steps to reproduce (optional)",
            &mut draft.steps,
            "What did you do just before it happened?",
        ),
        (
            "Expected result (optional)",
            &mut draft.expected,
            "What should have happened instead?",
        ),
    ] {
        ui.add_space(th.sp.xs);
        w::caption(ui, label);
        let field = ui.add(
            egui::TextEdit::multiline(text)
                .font(th.body())
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .margin(egui::vec2(8., 6.))
                .hint_text(hint),
        );
        changed |= crate::mobile::edit(&field, text) || field.changed();
    }
    if changed && matches!(draft.status, Status::Done(_)) {
        draft.status = Status::Editing;
    }
    w::muted(
        ui,
        &format!("Included in the report   ·   {}", build_label()),
    );
}

fn actions(ui: &mut Ui, draft: &mut Draft) -> egui::Response {
    let th = theme::of(ui);
    let body = draft.body();
    let count = body.chars().count();
    let blocked = draft.blocked(count);
    match draft.status {
        Status::Done(Ok(id)) => {
            ui.colored_label(th.col.success, format!("Report #{id} published."));
        }
        Status::Done(Err(error)) => {
            ui.colored_label(th.col.danger, error);
        }
        _ if count > MAX_DESCRIPTION => {
            ui.colored_label(
                th.col.danger,
                format!("Description too long · {count} / {MAX_DESCRIPTION}"),
            );
        }
        _ => {
            w::muted(ui, &format!("Description · {count} / {MAX_DESCRIPTION}"));
        }
    }
    let label = if matches!(draft.status, Status::Sending(_)) {
        "Publishing…"
    } else {
        "Publish report"
    };
    let now = ui.input(|i| i.time);
    if crate::mobile::touch_ui() {
        w::muted(ui, "Publishing makes this report visible to everyone.");
    }
    let response = ui.horizontal_wrapped(|ui| {
        if ui
            .add(button(Kind::Primary, label).disabled(blocked))
            .clicked()
        {
            draft.status = Status::Sending(post::publish(draft.payload(&body)));
        }
        let copy = ui.add(button(Kind::Secondary, "Copy report"));
        if copy.clicked() && w::copy_text(ui, &format!("{}\n\n{body}", draft.summary.trim())) {
            draft.copied_until = now + COPIED_SECS;
        }
        if draft.copied_until > now {
            w::muted(ui, "Copied");
        }
        copy
    });
    ui.add(
        egui::Hyperlink::from_label_and_url("View public reports", REPORTS).open_in_new_tab(true),
    );
    response.inner
}

pub(super) fn window(
    mut contexts: EguiContexts,
    game: Res<Game>,
    mut overlays: ResMut<Overlays>,
    mut draft: Local<Draft>,
) -> Result {
    if game.session.is_none() {
        *draft = default();
        overlays.report = false;
        return Ok(());
    }
    if !overlays.report {
        return Ok(());
    }
    draft.poll();
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let id = Id::new("ui2_report");
    let mut close = false;
    let resp = modal(id, None).show(&ctx, |ui| {
        let touch = crate::mobile::touch_ui();
        let margin = if touch { 48. } else { 64. };
        ui.set_width((ctx.content_rect().width() - margin).clamp(210., 560.));
        ui.spacing_mut().item_spacing.y = th.sp.xs;
        ui.horizontal(|ui| {
            ui.label(RichText::new(TITLE).font(th.heading()).color(th.col.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = w::icon_button(ui, Glyph::Close, t::CLOSE).clicked();
            });
        });
        let reserve = if touch { 98. } else { 210. };
        let height = (ctx.content_rect().height() - reserve).max(90.);
        egui::ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(if touch { height } else { 64. })
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add_enabled_ui(!matches!(draft.status, Status::Sending(_)), |ui| {
                    fields(ui, &mut draft);
                });
                if touch {
                    w::divider_h(ui);
                    actions(ui, &mut draft);
                }
            });
        if !touch {
            w::divider_h(ui);
            actions(ui, &mut draft);
        }
    });
    raise(&ctx, id);
    if close || resp.backdrop_response.clicked() {
        overlays.report = false;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_only_typed_sections_and_the_visible_build_label() {
        let draft = Draft {
            summary: " Żółć & #1 ".into(),
            actual: "  Flicker  ".into(),
            steps: "  ".into(),
            expected: "Stable \"display\"".into(),
            ..default()
        };
        let payload = draft.payload(&draft.body());
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&payload).unwrap(),
            serde_json::json!({
                "title": "Żółć & #1",
                "description": format!("Flicker\n\nExpected result\nStable \"display\"\n\n{}", build_label())
            })
        );
    }

    #[test]
    fn requires_both_fields_and_counts_unicode_including_extra_sections() {
        let mut draft = Draft {
            summary: " ".into(),
            actual: "Details".into(),
            steps: "Roll left".into(),
            ..default()
        };
        assert!(draft.blocked(123).is_some());
        draft.summary = "🪐".repeat(MAX_SUMMARY);
        draft.actual = " ".into();
        assert!(draft.blocked(123).is_some());
        draft.actual = "ą".repeat(MAX_DESCRIPTION - draft.body().chars().count());
        assert!(draft.blocked(draft.body().chars().count()).is_none());
        draft.actual.push('ą');
        assert!(draft.blocked(draft.body().chars().count()).is_some());
    }

    #[test]
    fn editor_cannot_bypass_summary_limit() {
        let mut draft = Draft {
            summary: "Ż".repeat(MAX_SUMMARY),
            actual: "Description".into(),
            ..default()
        };
        assert!(draft.blocked(100).is_none());
        draft.summary.push('A');
        assert!(draft.blocked(100).is_some());
    }

    #[test]
    fn blocks_double_submit_and_clears_the_draft_only_after_confirmation() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut draft = Draft {
            summary: "Bug".into(),
            actual: "Description".into(),
            status: Status::Sending(rx),
            ..default()
        };
        draft.poll();
        assert!(draft.blocked(100).is_some());
        drop(tx);
        draft.poll();
        assert!(matches!(draft.status, Status::Done(Err(_))));
        assert_eq!(draft.actual, "Description");
        assert!(draft.blocked(100).is_none());
        let (tx, rx) = std::sync::mpsc::channel();
        draft.status = Status::Sending(rx);
        tx.send(Ok(123)).unwrap();
        draft.poll();
        assert!(matches!(draft.status, Status::Done(Ok(123))));
        assert!(draft.actual.is_empty() && draft.summary.is_empty());
        assert!(draft.blocked(100).is_some());
    }

    #[test]
    fn copying_an_oversized_report_preserves_the_full_text_without_opening_a_browser() {
        let mut draft = Draft {
            summary: "🪐".repeat(MAX_SUMMARY),
            actual: "ą".repeat(MAX_DESCRIPTION),
            steps: "Step one\nStep two".into(),
            ..default()
        };
        let expected = format!("{}\n\n{}", draft.summary, draft.body());
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let mut frame = |events| {
            let mut pos = egui::Pos2::ZERO;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..default()
                },
                |ui| {
                    ui.set_width(560.);
                    pos = actions(ui, &mut draft).rect.center();
                },
            );
            output.textures_delta.clear();
            (pos, output.platform_output.commands)
        };
        let (pos, commands) = frame(vec![]);
        assert!(commands.is_empty());
        let click = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: default(),
        };
        assert!(
            frame(vec![egui::Event::PointerMoved(pos), click(true)])
                .1
                .is_empty()
        );
        let commands = frame(vec![click(false)]).1;
        assert!(
            matches!(commands.as_slice(), [egui::OutputCommand::CopyText(text)] if text == &expected)
        );
    }
}
