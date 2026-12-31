//! A single mission opens straight into its briefing. Reuse the home artwork
//! and the locally validated History entries, including after a browser restart.
use super::{GameCmd, Kind, Section, StartUi, big_button, button, t, theme, w};
use crate::game::solo::{Config, LEVELS};
use bevy_egui::egui::{
    self, Align2, Color32, Rect, RichText, Sense, TextureHandle, Ui, pos2, vec2,
};
use icewing_ai::Level;
use icewing_core::rules::mission::Scenario;

pub(super) fn show(ui: &mut Ui, st: &mut StartUi, blocked: Option<&str>) -> Option<GameCmd> {
    let th = theme::of(ui);
    let texture = st.artwork.as_ref().and_then(|a| a.campaign());
    let save = st.history.rows().iter().find_map(|row| {
        row.yavin_round
            .filter(|_| row.resumable)
            .map(|round| (round, row))
    });
    let width = ui.available_width();
    let height = ui.ctx().content_rect().height();
    let stacked = width < 500.;
    let compact = height < if stacked { 780. } else { 580. };
    let mut briefing = |ui: &mut Ui| {
        ui.label(
            RichText::new("Destroy the Death Star")
                .font(th.font_strong(21.))
                .color(th.col.text),
        );
        if height >= 360. {
            ui.label(
                RichText::new("Lead the Rebels on an eight-round trench run.")
                    .font(th.body_strong())
                    .color(th.col.shield),
            );
        }
        let rules = |ui: &mut Ui| {
            for line in t::YAVIN_RULES.lines() {
                ui.label(RichText::new(line).font(th.body()).color(th.col.text_muted));
            }
        };
        if compact {
            w::section(
                ui,
                ui.id().with("yavin_rules"),
                "Mission rules",
                false,
                rules,
            );
        } else {
            ui.add_space(th.sp.xs);
            rules(ui);
            ui.add_space(th.sp.sm);
            w::divider_h(ui);
            ui.add_space(th.sp.xs);
        }
        difficulty(ui, &mut st.campaign_level, save.is_some());
        ui.add_space(th.sp.sm);
        let width = ui.available_width();
        if let Some((round, row)) = save {
            let resume = format!("Continue · Round {round}");
            if big_button(ui, Kind::Secondary, &resume, width, blocked)
                .on_hover_text(&row.line)
                .clicked()
                && blocked.is_none()
            {
                return Some(GameCmd::Host {
                    load: Some(row.path.clone()),
                });
            }
        }
        let launch = if save.is_some() {
            "New mission"
        } else {
            "Start mission"
        };
        (big_button(ui, Kind::Primary, launch, width, blocked).clicked() && blocked.is_none())
            .then(|| GameCmd::Solo(Config::yavin(st.campaign_level)))
    };

    if stacked {
        let height = (height * 0.19).clamp(96., 168.);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        cover(ui, rect, texture);
        ui.add_space(th.sp.xs);
        return briefing(ui);
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = th.sp.lg;
        let poster = (width * 0.38).min(width - th.sp.lg - 320.);
        let (mut rect, _) = ui.allocate_exact_size(vec2(poster, 0.), Sense::hover());
        let details = ui.vertical(|ui| {
            ui.set_width(width - poster - th.sp.lg);
            briefing(ui)
        });
        rect.max.y = details.response.rect.bottom();
        cover(ui, rect, texture);
        details.inner
    })
    .inner
}

fn difficulty(ui: &mut Ui, level: &mut Level, has_save: bool) {
    let caption = if has_save {
        "Bot difficulty for new mission"
    } else {
        "Imperial bot difficulty"
    };
    w::caption(ui, caption);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let cols = if ui.available_width() < 318. { 3. } else { 5. };
        let width = (ui.available_width() + 4.) / cols - 4.5;
        for l in LEVELS {
            if ui
                .add(
                    button(Kind::Secondary, &format!("{l:?}"))
                        .small()
                        .min_width(width)
                        .selected(*level == l),
                )
                .clicked()
            {
                *level = l;
            }
        }
    });
}

fn cover(ui: &Ui, rect: Rect, texture: Option<&TextureHandle>) {
    let p = ui.painter();
    let th = theme::of(ui);
    let accent = Section::Campaign.color();
    p.rect_filled(rect, 0., th.col.raised);
    if let Some(texture) = texture {
        let size = texture.size_vec2();
        let scale = (rect.size() / size).max_elem();
        let fraction = rect.size() / (size * scale);
        let crop = (egui::Vec2::splat(1.) - fraction) * vec2(0.5, 0.33);
        let uv = Rect::from_min_size(crop.to_pos2(), fraction);
        p.image(texture.id(), rect, uv, Color32::WHITE);
    }
    let mut shade = egui::Mesh::default();
    let top = (rect.bottom() - 150.).max(rect.top());
    for (y, alpha) in [(top, 0), (rect.bottom() - 57., 186), (rect.bottom(), 255)] {
        for x in [rect.left(), rect.right()] {
            shade.colored_vertex(
                pos2(x, y),
                Color32::from_rgba_unmultiplied(5, 12, 24, alpha),
            );
        }
    }
    for k in [0, 2] {
        shade.add_triangle(k, k + 1, k + 2);
        shade.add_triangle(k + 1, k + 2, k + 3);
    }
    p.add(shade);
    p.hline(rect.x_range(), rect.bottom() - 1., (2., accent));
    let title = t::scenario_name(Scenario::Yavin).to_uppercase();
    let size = ((rect.width() - 28.) / 8.8).min(29.);
    let left = rect.left() + 14.;
    p.text(
        pos2(left, rect.bottom() - 19. - size),
        Align2::LEFT_BOTTOM,
        "MISSION 01   /   SOLO",
        th.small_strong(),
        accent,
    );
    p.text(
        pos2(left, rect.bottom() - 12.),
        Align2::LEFT_BOTTOM,
        title,
        th.font_strong(size),
        Color32::WHITE,
    );
}
