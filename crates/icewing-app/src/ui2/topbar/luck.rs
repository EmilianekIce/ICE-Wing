//! Podgląd rzutów w trakcie gry, w wyniku końcowym i w lokalnej powtórce.
use bevy_egui::egui::{self, Align2, Rect, RichText, Sense, Ui, pos2, vec2};
use icewing_core::state::{DieColor, DieFace};

use crate::{
    game::dice_stats::{Counts, Totals},
    ui2::{theme, widgets as w},
};

pub(crate) fn popup_id() -> egui::Id {
    egui::Id::new("live_dice_stats")
}

/// Independent of the mission window, the clock and the current combat step.
pub(super) fn button(ui: &mut Ui, open: &mut bool, totals: &Totals, names: [&str; 2]) {
    let response = ui.add(
        w::button(w::Kind::Secondary, "Stats")
            .small()
            .selected(*open),
    );
    if response.clicked() {
        *open = !*open;
    }
    egui::Popup::from_response(&response)
        .id(popup_id())
        .gap(theme::of(ui).sp.md)
        .open_bool(open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width((ui.ctx().content_rect().width() - 36.).clamp(1., 400.));
            if crate::mobile::touch_ui() {
                egui::ScrollArea::vertical()
                    .max_height((ui.ctx().content_rect().height() - 112.).max(96.))
                    .show(ui, |ui| panel(ui, totals, names));
            } else {
                panel(ui, totals, names);
            }
        });
    if !*open {
        response.on_hover_text("Check both players’ combat dice at any time.");
    }
}

pub(crate) fn panel(ui: &mut Ui, totals: &Totals, names: [&str; 2]) {
    let tip = "Average points per combat die before modifiers. Each reroll counts again. The difference from the die’s average is in percentage points (pp).";
    let th = theme::of(ui);
    let width = ui.available_width();
    let touch = crate::mobile::touch_ui();
    let label = if touch { 86. } else { (width * 0.32).min(108.) };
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
            let height = if touch { 64. } else { 44. };
            let (row, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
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
                pos2(x, row.center().y - 9.),
                Align2::LEFT_CENTER,
                title,
                th.body_strong(),
                ink,
            );
            p.text(
                pos2(x, row.center().y + 10.),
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
                    if touch && column < 72. {
                        th.body_strong()
                    } else {
                        th.heading()
                    },
                    th.col.text,
                );
                let delta = percent - expected;
                let unit = if counts.dice == 1 { "die" } else { "dice" };
                let detail = if touch {
                    p.text(
                        pos2(x, row.center().y + 1.),
                        Align2::CENTER_CENTER,
                        format!("{} {unit}", counts.dice),
                        th.small(),
                        th.col.text_muted,
                    );
                    format!("{delta:+.1} pp")
                } else {
                    format!("{} {unit}  {delta:+.1} pp", counts.dice)
                };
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
        if touch {
            w::muted(ui, tip);
        }
        if totals.partial {
            w::muted(ui, "Only rolls after the saved snapshot are available.");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::dice_stats::DiceStats;
    use icewing_core::{Event, PlayerId, state::RollSpec};

    #[test]
    fn stats_toggle_opens_before_the_first_roll_and_updates_while_open() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let mut open = false;
        let mut stats = DiceStats::default();
        let frame = |open: &mut bool, stats: &DiceStats, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 720.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal(|ui| button(ui, open, stats.totals(), ["Red", "Blue"]));
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|s| {
                    let egui::Shape::Text(t) = &s.shape else {
                        return None;
                    };
                    let center = t.pos + t.galley.size() * 0.5;
                    s.clip_rect
                        .contains(center)
                        .then(|| (t.galley.text().to_owned(), center))
                })
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let labels = frame(&mut open, &stats, vec![]);
        assert!(!labels.contains_key("DICE LUCK"));
        let pos = labels["Stats"];
        let toggle = |open: &mut bool, stats: &DiceStats| {
            for pressed in [true, false] {
                let click = egui::Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                };
                frame(open, stats, vec![egui::Event::PointerMoved(pos), click]);
            }
        };
        toggle(&mut open, &stats);
        assert!(open);
        let labels = frame(&mut open, &stats, vec![]);
        for name in ["DICE LUCK", "Red", "Blue", "Red dice", "Green dice", "—"] {
            assert!(labels.contains_key(name), "{name}: {labels:?}");
        }
        stats.observe(&[
            Event::RollCommitted {
                roll: 1,
                owner: PlayerId::Host,
                spec: RollSpec::Attack { count: 2 },
            },
            Event::DiceRolled {
                roll: 1,
                owner: PlayerId::Host,
                color: DieColor::Red,
                faces: vec![DieFace::Crit, DieFace::Hit],
            },
        ]);
        let labels = frame(&mut open, &stats, vec![]);
        assert!(labels.contains_key("90.0%"));
        assert!(labels.contains_key("2 dice  +45.0 pp"));
        toggle(&mut open, &stats);
        assert!(!open);
        assert!(!frame(&mut open, &stats, vec![]).contains_key("DICE LUCK"));
    }
}
