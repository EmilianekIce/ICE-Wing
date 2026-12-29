use super::{GameCmd, Kind, big_button, theme, w};
use crate::game::solo::{Config, LEVELS, Squadron};
use bevy_egui::egui::{self, Ui};
use icewing_ai::Level;

fn description(level: Level) -> &'static str {
    match level {
        Level::Cadet => "Simple maneuvers and close targets.",
        Level::Pilot => "Balances attacks, defense and objectives.",
        Level::Ace => "Plans coordinated attacks and manages resources.",
        Level::Expert => "Weighs likely replies and plans escape routes.",
    }
}

pub(super) fn menu(ui: &mut Ui, config: &mut Config, blocked: Option<&str>) -> Option<GameCmd> {
    let th = theme::of(ui);
    let width = ui.available_width();
    w::caption(ui, "Opponent’s squad");
    egui::ComboBox::from_id_salt("ai_squad")
        .width(width)
        .selected_text(config.squad.label())
        .show_ui(ui, |ui| {
            for squad in [Squadron::Empire, Squadron::Rebels] {
                ui.selectable_value(&mut config.squad, squad, squad.label());
            }
        });
    w::muted(ui, "Choose your own squad at the table.");
    ui.add_space(th.sp.md);
    w::caption(ui, "Difficulty");
    ui.horizontal_wrapped(|ui| {
        for level in LEVELS {
            ui.selectable_value(&mut config.level, level, format!("{level:?}"));
        }
    });
    w::muted(ui, description(config.level));
    ui.add_space(th.sp.lg);
    big_button(ui, Kind::Primary, "Start game", width, blocked)
        .clicked()
        .then_some(GameCmd::Solo(*config))
}
