//! Podsumowanie końcowe stołu i lokalnej powtórki.
use bevy_egui::egui::{self, Align2, Rect, RichText, Sense, Ui, pos2, vec2};
use icewing_core::state::{DieColor, DieFace};

use crate::{
    game::dice_stats::{Counts, Totals},
    ui2::{theme, widgets as w},
};

pub(crate) fn panel(ui: &mut Ui, totals: &Totals, names: [&str; 2]) {
    let tip = "Average points per combat die before modifiers. Each reroll counts again. The difference from the die’s average is in percentage points (pp).";
    let th = theme::of(ui);
    let width = ui.available_width();
    let label = (width * 0.32).min(108.);
    let column = (width - label) / 2.;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(0., th.sp.xs);
        ui.horizontal(|ui| {
            ui.add_sized(
                [label, 20.],
                egui::Label::new(w::caption_text(ui, "Dice luck")).truncate(),
            )
            .on_hover_text(tip);
            for (i, name) in names.into_iter().enumerate() {
                ui.add_sized(
                    [column, 20.],
                    egui::Label::new(
                        RichText::new(name)
                            .font(th.body_strong())
                            .color(th.player(i as u8 + 1)),
                    )
                    .truncate(),
                )
                .on_hover_text(name);
            }
        });
        for color in [DieColor::Red, DieColor::Green] {
            let (title, ink) = match color {
                DieColor::Red => ("Red dice", th.col.danger),
                DieColor::Green => ("Green dice", th.col.success),
            };
            let (row, _) = ui.allocate_exact_size(vec2(width, 44.), Sense::hover());
            let p = ui.painter();
            p.rect_filled(row, th.r.small, th.col.sunken);
            p.rect_filled(
                Rect::from_min_size(row.min, vec2(3., row.height())),
                th.r.small,
                ink,
            );
            let x = row.left() + th.sp.sm;
            let expected = Counts::expected(color);
            p.text(
                pos2(x, row.top() + 13.),
                Align2::LEFT_CENTER,
                title,
                th.body_strong(),
                ink,
            );
            p.text(
                pos2(x, row.bottom() - 12.),
                Align2::LEFT_CENTER,
                format!("Avg. {expected}%"),
                th.small(),
                th.col.text_muted,
            );
            for (i, counts) in totals.players(color).into_iter().enumerate() {
                let x = row.left() + label + (i as f32 + 0.5) * column;
                let Some(percent) = counts.percent() else {
                    p.text(
                        pos2(x, row.center().y),
                        Align2::CENTER_CENTER,
                        "—",
                        th.heading(),
                        th.col.text_faint,
                    );
                    continue;
                };
                p.text(
                    pos2(x, row.top() + 14.),
                    Align2::CENTER_CENTER,
                    format!("{percent:.1}%"),
                    th.heading(),
                    th.col.text,
                );
                let delta = percent - expected;
                let unit = if counts.dice == 1 { "die" } else { "dice" };
                let detail = format!("{} {unit}  {delta:+.1} pp", counts.dice);
                let tint = if delta.abs() < 0.05 {
                    th.col.text_muted
                } else if delta > 0. {
                    th.col.success
                } else {
                    th.col.danger_hover
                };
                p.text(
                    pos2(x, row.bottom() - 11.),
                    Align2::CENTER_CENTER,
                    detail,
                    th.small(),
                    tint,
                );
            }
        }
        let [crit, hit, focus, blank] =
            [DieFace::Crit, DieFace::Hit, DieFace::Focus, DieFace::Blank].map(Counts::weight);
        w::muted(
            ui,
            &format!("Crit / evade {crit}   ·   Hit {hit}   ·   Focus {focus}   ·   Blank {blank}"),
        )
        .on_hover_text(tip);
        if totals.partial {
            w::muted(ui, "Only rolls after the saved snapshot are available.");
        }
    });
}
