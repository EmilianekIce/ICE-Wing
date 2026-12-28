//! Lokalny szkic zgłoszenia. Gracz przegląda go i publikuje sam na GitHubie.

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

pub(super) const TITLE: &str = "Report a bug";
const ISSUES: &str = "https://github.com/EmilianekIce/ICE-Wing/issues";
const NEW_ISSUE: &str = "https://github.com/EmilianekIce/ICE-Wing/issues/new";
// Zapas na limit długości adresu w systemowym programie do otwierania linków.
const MAX_URL: usize = 1900;
const MAX_SUMMARY: usize = 120;

#[derive(Default)]
pub(super) struct Draft {
    summary: String,
    actual: String,
    steps: String,
    expected: String,
    copied_until: f64,
}

fn build_label() -> String {
    let os = match std::env::consts::OS {
        "windows" => "Windows",
        "linux" => "Linux",
        "macos" => "macOS",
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
        let mut body = format!("## What happened\n\n{}", self.actual.trim());
        for (heading, value) in [
            ("Steps to reproduce", self.steps.trim()),
            ("Expected result", self.expected.trim()),
        ] {
            if !value.is_empty() {
                body.push_str(&format!("\n\n## {heading}\n\n{value}"));
            }
        }
        body.push_str(&format!("\n\n---\n\n{}", build_label()));
        body
    }
}

/// Wartość jednego parametru. Kodujemy również +, #, & i nowe linie.
fn encode(value: &str) -> String {
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        }
    }
    out
}

/// Sam tytuł mieści się nawet dla 120 czterobajtowych znaków UTF-8.
/// Przy długim opisie przenosimy całą treść przez schowek po kliknięciu.
fn issue_link(summary: &str, body: &str) -> (String, bool) {
    let title_url = format!("{NEW_ISSUE}?title={}", encode(summary.trim()));
    if title_url.len() + body.len() <= MAX_URL {
        let full = format!("{title_url}&body={}", encode(body));
        if full.len() <= MAX_URL {
            return (full, false);
        }
    }
    (title_url, true)
}

fn fields(ui: &mut Ui, draft: &mut Draft) {
    let th = theme::get();
    ui.label("Use a GitHub account to review and publish a public issue in your browser.");
    w::muted(
        ui,
        "Leave out private details and invite codes. No logs, chat or saves are attached.",
    );
    ui.add_space(th.sp.sm);
    w::caption(ui, "Summary");
    ui.add(
        egui::TextEdit::singleline(&mut draft.summary)
            .font(th.body())
            .char_limit(MAX_SUMMARY)
            .desired_width(f32::INFINITY)
            .margin(egui::vec2(8., 6.))
            .hint_text("Give the problem a short title"),
    );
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
        ui.add(
            egui::TextEdit::multiline(text)
                .font(th.body())
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .margin(egui::vec2(8., 6.))
                .hint_text(hint),
        );
    }
    w::muted(
        ui,
        &format!("Included in the report   ·   {}", build_label()),
    );
}

fn actions(ui: &mut Ui, draft: &mut Draft) -> egui::Response {
    let body = draft.body();
    let (url, paste) = issue_link(&draft.summary, &body);
    let missing = draft.summary.trim().is_empty() || draft.actual.trim().is_empty();
    let label = if paste {
        w::muted(
            ui,
            "Long report. Paste the copied description into the GitHub form.",
        );
        "Copy description and open GitHub"
    } else {
        w::muted(
            ui,
            "Opening GitHub includes your draft in the browser address.",
        );
        "Review on GitHub"
    };
    let now = ui.input(|i| i.time);
    let response = ui.horizontal_wrapped(|ui| {
        let review = ui.add(
            button(Kind::Primary, label)
                .disabled(missing.then_some("Enter a summary and what happened.")),
        );
        if review.clicked() {
            if paste {
                ui.ctx().copy_text(body.clone());
                draft.copied_until = now + COPIED_SECS;
            }
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        if ui.add(button(Kind::Secondary, "Copy report")).clicked() {
            ui.ctx()
                .copy_text(format!("{}\n\n{body}", draft.summary.trim()));
            draft.copied_until = now + COPIED_SECS;
        }
        if draft.copied_until > now {
            w::muted(ui, "Copied");
        }
        review
    });
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to("View existing issues", ISSUES);
        w::muted(ui, "·");
        ui.hyperlink_to("Open blank form", NEW_ISSUE);
    });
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
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let id = Id::new("ui2_report");
    let mut close = false;
    let resp = modal(id, None).show(&ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.).clamp(210., 560.));
        ui.spacing_mut().item_spacing.y = th.sp.xs;
        ui.horizontal(|ui| {
            ui.label(RichText::new(TITLE).font(th.heading()).color(th.col.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = w::icon_button(ui, Glyph::Close, t::CLOSE).clicked();
            });
        });
        egui::ScrollArea::vertical()
            .max_height((ctx.content_rect().height() - 210.).max(90.))
            .auto_shrink([false, true])
            .show(ui, |ui| fields(ui, &mut draft));
        w::divider_h(ui);
        actions(ui, &mut draft);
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
    fn title_and_body_are_separate_utf8_parameters() {
        let (url, copy) = issue_link(" Żółć &labels=bug ", "#1\nA+B? 100%");
        assert!(!copy);
        assert_eq!(
            url,
            format!(
                "{NEW_ISSUE}?title=%C5%BB%C3%B3%C5%82%C4%87%20%26labels%3Dbug&body=%231%0AA%2BB%3F%20100%25"
            )
        );
    }

    #[test]
    fn only_typed_sections_and_public_build_label_are_included() {
        let draft = Draft {
            actual: "  Flicker  ".into(),
            steps: "  ".into(),
            expected: "Stable".into(),
            ..default()
        };
        assert_eq!(
            draft.body(),
            format!(
                "## What happened\n\nFlicker\n\n## Expected result\n\nStable\n\n---\n\n{}",
                build_label()
            )
        );
    }

    #[test]
    fn long_encoded_report_keeps_title_in_browser_and_full_description_on_clipboard() {
        let mut draft = Draft {
            summary: "🪐".repeat(MAX_SUMMARY),
            actual: "ą".repeat(200),
            steps: "Step one\nStep two".into(),
            ..default()
        };
        let body = draft.body();
        let (url, copy) = issue_link(&draft.summary, &body);
        assert!(copy && url.len() <= MAX_URL);
        assert_eq!(url, format!("{NEW_ISSUE}?title={}", encode(&draft.summary)));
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
        assert!(matches!(commands.as_slice(),
            [egui::OutputCommand::CopyText(text), egui::OutputCommand::OpenUrl(link)]
            if text == &body && link.url == url
        ));
    }
}
