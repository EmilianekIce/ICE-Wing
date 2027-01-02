use super::{EguiClipboard, GameCmd, Kind, Pack, big_button, button, t, theme, w};
use crate::data_update::BotPace;
use crate::game::solo::{Config, LEVELS};
use crate::squad_ui::ImportState;
use bevy_egui::egui::{self, RichText, Ui};
use icewing_ai::Level;
use icewing_core::{rules::obstacle::valid_selection, xws::Resolved};

mod draw;
use draw::{Draw, Generated};

fn description(level: Level) -> &'static str {
    match level {
        Level::Cadet => "Simple maneuvers and close targets.",
        Level::Pilot => "Balances attacks, defense and objectives.",
        Level::Ace => "Plans coordinated attacks and manages resources.",
        Level::Expert => "Weighs likely replies and plans escape routes.",
        Level::Master => {
            "Anticipates enemy formations, plans follow-up moves and weighs risky plays."
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    #[default]
    Random,
    Practice,
    Tournament,
    Import,
}

struct Pool {
    mode: Mode,
    data_hash: [u8; 32],
    input: String,
    draw: Result<Draw, String>,
}

#[derive(Default)]
pub(super) struct Menu {
    pub(super) blitz: bool,
    level: Level,
    mode: Mode,
    generated: Generated,
    // Keep an independent import cache. The player's own Import squad
    // window never supplies a list or a filter to the opponent.
    input: String,
    preview: ImportState,
    pool: Option<Pool>,
}

impl Menu {
    pub(super) fn open_tournament(&mut self) {
        self.mode = Mode::Tournament;
        self.level = Level::Master;
    }

    fn paste(&mut self, ui: &mut Ui, clipboard: &mut EguiClipboard) {
        egui::ScrollArea::vertical()
            .id_salt("bot_input")
            .max_height(72.)
            .show(ui, |ui| {
                let response = ui.add(
                    egui::TextEdit::multiline(&mut self.input)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .margin(egui::vec2(8., 6.))
                        .hint_text("Paste a YASB squad link or XWS JSON"),
                );
                crate::mobile::edit(&response, &mut self.input);
            });
        ui.horizontal_wrapped(|ui| {
            let paste = ui.add(button(Kind::Secondary, t::PASTE).small()).clicked();
            if let Some(text) =
                w::pasted_text(clipboard, "bot_squad", paste).filter(|s| !s.trim().is_empty())
            {
                self.input = text;
            }
            if !self.input.is_empty() && ui.add(button(Kind::Ghost, "Clear").small()).clicked() {
                self.input.clear();
            }
            w::muted(
                ui,
                "Paste an array of XWS squads to draw from your own pool.",
            );
        });
    }

    fn select(&mut self, ui: &mut Ui, pack: &Pack) -> Result<(), String> {
        let input = self.input.trim().trim_start_matches('\u{feff}').trim();
        let text = match self.mode {
            Mode::Random => self.generated.show(ui, pack, self.blitz)?,
            Mode::Import if !input.starts_with('[') => input,
            mode => {
                let input = if mode == Mode::Import { input } else { "" };
                let data_hash = pack.active.data_hash;
                let data = pack.data().ok_or(t::NO_DATA_FOR_IMPORT)?;
                let pool = self.pool.get_or_insert_with(|| Pool {
                    mode,
                    input: input.into(),
                    data_hash,
                    draw: Draw::new(data, mode, input),
                });
                if mode != pool.mode || input != pool.input || data_hash != pool.data_hash {
                    pool.mode = mode;
                    pool.input = input.into();
                    pool.data_hash = data_hash;
                    pool.draw = Draw::new(data, mode, input);
                }
                pool.draw.as_mut().map_err(|e| e.clone())?.show(ui)
            }
        };
        if self.preview.text != text {
            self.preview.text = text.into();
        }
        self.preview.refresh(pack);
        Ok(())
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        pack: &Pack,
        clipboard: &mut EguiClipboard,
        pace: &mut BotPace,
        blocked: Option<&str>,
    ) -> Option<GameCmd> {
        let th = theme::of(ui);
        let width = ui.available_width();
        w::caption(ui, "Opponent’s squad");
        ui.horizontal_wrapped(|ui| {
            let tab_width = if crate::mobile::touch_ui() {
                let cols = if self.blitz || width < 440. { 2. } else { 4. };
                (width - (cols - 1.) * ui.spacing().item_spacing.x) / cols - 0.5
            } else {
                0.
            };
            for (mode, label) in [
                (Mode::Random, "Random"),
                (Mode::Practice, "Practice"),
                (Mode::Tournament, "Tournament"),
                (Mode::Import, "YASB / XWS"),
            ] {
                if self.blitz && matches!(mode, Mode::Practice | Mode::Tournament) {
                    continue;
                }
                if ui
                    .add(
                        button(Kind::Secondary, label)
                            .small()
                            .min_width(tab_width)
                            .selected(self.mode == mode),
                    )
                    .clicked()
                {
                    self.mode = mode;
                }
            }
        });
        ui.add_space(th.sp.xs);
        match self.mode {
            Mode::Import => self.paste(ui, clipboard),
            Mode::Practice => {
                w::muted(ui, "Draw a practice squad or choose one from the list.");
            }
            Mode::Tournament => {
                w::muted(
                    ui,
                    "Draw a tournament squad from ListFortress or choose one below.",
                );
            }
            Mode::Random => {
                w::muted(
                    ui,
                    if self.blitz {
                        "Draw two ships worth 25 points."
                    } else {
                        "Generate a 50-point squad with equipped pilots."
                    },
                );
            }
        }
        let result = self.select(ui, pack);
        let selected = match result {
            Ok(()) => self.preview.result(),
            Err(ref error) => {
                ui.colored_label(th.col.danger, error);
                None
            }
        };
        if let Some(Ok((list, r))) = selected {
            let xwa = pack
                .data()
                .and_then(|d| d.points_set(None))
                .is_some_and(|p| p.id == icewing_data::overlay::XWA_SET);
            preview(
                ui,
                r,
                xwa,
                self.blitz,
                self.mode == Mode::Import,
                &list.obstacles,
            );
        } else if let Some(Err(error)) = selected {
            ui.colored_label(th.col.danger, error);
        }
        ui.add_space(th.sp.md);
        w::divider_h(ui);
        ui.add_space(th.sp.sm);
        w::caption(ui, "Difficulty");
        ui.horizontal_wrapped(|ui| {
            for level in LEVELS {
                ui.selectable_value(&mut self.level, level, format!("{level:?}"));
            }
        });
        w::muted(ui, description(self.level));
        ui.add_space(th.sp.sm);
        crate::ui2::settings::bot_pace(ui, pace);
        ui.add_space(th.sp.md);
        let chosen = selected.and_then(|r| r.as_ref().ok());
        let reason = blocked
            .or(chosen.is_none().then_some("Choose a valid opponent squad."))
            .or(
                (self.blitz && chosen.is_some_and(|(_, r)| !r.squad.is_blitzwing_pair()))
                    .then_some("Choose two XWA ships worth exactly 25 points."),
            );
        let start = big_button(ui, Kind::Primary, "Start game", width, reason).clicked();
        w::muted(ui, "Choose your own squad at the table.");
        if !start || reason.is_some() {
            return None;
        }
        let (list, resolved) = chosen?;
        Some(GameCmd::Solo(if self.blitz {
            Config::blitzwing(self.level, list, resolved)
        } else {
            Config::imported(self.level, list, resolved)
        }))
    }
}

fn preview(ui: &mut Ui, r: &Resolved, xwa: bool, blitz: bool, named: bool, obstacles: &[String]) {
    let th = theme::of(ui);
    let squad = &r.squad;
    ui.add_space(th.sp.xs);
    if named && !squad.name.is_empty() {
        ui.label(RichText::new(&squad.name).font(th.body_strong()));
    }
    ui.label(
        RichText::new(format!(
            "{} · {}",
            t::faction(&squad.faction),
            t::import_total(squad, xwa, blitz)
        ))
        .color(th.col.shield),
    );
    let pilots = squad
        .ships
        .iter()
        .map(|s| s.pilot.name.as_str())
        .collect::<Vec<_>>();
    w::muted(ui, &pilots.join("  ·  "));
    if !r.warnings.is_empty() {
        ui.colored_label(th.col.warning, t::import_warnings(r.warnings.len(), false));
    }
    if !obstacles.is_empty() && !valid_selection(obstacles) {
        ui.colored_label(
            th.col.warning,
            "Invalid obstacle set. The bot will use three default asteroids.",
        );
    }
    egui::CollapsingHeader::new("Squad details").show(ui, |ui| {
        for warning in &r.warnings {
            ui.colored_label(th.col.warning, warning);
        }
        for s in &squad.ships {
            ui.label(format!(
                "{} · {} · {} pts",
                s.pilot.name, s.ship.name, s.points
            ));
            if !s.upgrades.is_empty() {
                let upgrades = s
                    .upgrades
                    .iter()
                    .map(|u| u.card.name.as_str())
                    .collect::<Vec<_>>();
                w::muted(ui, &upgrades.join(", "));
            }
        }
        if valid_selection(obstacles) {
            w::muted(ui, &obstacles.join("  ·  "));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn click_button(
        menu: &mut Menu,
        pack: &Pack,
        label: &str,
    ) -> (Option<GameCmd>, Option<String>) {
        click_in(label, |ui| {
            menu.show(
                ui,
                pack,
                &mut EguiClipboard::default(),
                &mut BotPace::default(),
                None,
            )
        })
    }

    fn click_in(
        label: &str,
        mut show: impl FnMut(&mut Ui) -> Option<GameCmd>,
    ) -> (Option<GameCmd>, Option<String>) {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(510., 840.),
                )),
                events,
                ..Default::default()
            };
            let mut command = None;
            let mut out = ctx.run_ui(input, |ui| command = show(ui));
            out.textures_delta.clear();
            let center = out.shapes.iter().find_map(|s| {
                let egui::Shape::Text(txt) = &s.shape else {
                    return None;
                };
                (txt.galley.text() == label).then(|| txt.pos + txt.galley.size() * 0.5)
            });
            let copied = out
                .platform_output
                .commands
                .into_iter()
                .find_map(|c| match c {
                    egui::OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                });
            (center, (command, copied))
        };
        frame(vec![]);
        let pos = frame(vec![])
            .0
            .unwrap_or_else(|| panic!("missing button {label}"));
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos), click(true)]);
        frame(vec![click(false)]).1
    }

    fn click_start(menu: &mut Menu, pack: &Pack) -> Option<GameCmd> {
        click_button(menu, pack, "Start game").0
    }

    #[test]
    fn only_a_valid_current_preview_can_start_a_match() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../icewing-data/tests/fixtures/pack");
        let data = icewing_data::PackData::load(&path).unwrap();
        let text = r#"{"faction":"rebelalliance","pilots":[{"id":"aceone"}]}"#;
        let (list, resolved) = icewing_data::squad::import(text, &data, None).unwrap();
        let pack = Pack {
            active: crate::pack::active_from(data),
            ..Pack::default()
        };
        let mut menu = Menu {
            mode: Mode::Import,
            input: text.into(),
            level: Level::Master,
            ..Menu::default()
        };
        let Some(GameCmd::Solo(selection)) = click_start(&mut menu, &pack) else {
            panic!("valid XWS should enable Start game");
        };
        assert_eq!(selection, Config::imported(Level::Master, &list, &resolved));
        menu.input = "[".into();
        assert!(click_start(&mut menu, &pack).is_none());
        menu.input = "{}".into();
        assert!(click_start(&mut menu, &pack).is_none());
        menu.input.clear();
        assert!(click_start(&mut menu, &pack).is_none());
    }

    #[test]
    #[ignore = "requires ICEWING_TEST_PACK and ICEWING_EFFECTIVE_DIR"]
    fn yasb_and_xws_start_the_same_squad_and_both_catalogs_can_launch() {
        let path = PathBuf::from(std::env::var_os("ICEWING_EFFECTIVE_DIR").unwrap());
        let data = icewing_data::PackData::load(&path).unwrap();
        let pack = Pack {
            dir: Some(PathBuf::from(
                std::env::var_os("ICEWING_TEST_PACK").unwrap(),
            )),
            active: crate::pack::active_from(data),
            ..Pack::default()
        };
        let mut menu = Menu {
            mode: Mode::Import,
            input: include_str!("../../../../../docs/scripts/yasb-empire.txt").into(),
            level: Level::Master,
            ..Menu::default()
        };
        let Some(GameCmd::Solo(link)) = click_start(&mut menu, &pack) else {
            panic!("valid YASB link should enable Start game");
        };
        menu.input = include_str!("../../../../../docs/scripts/training-empire.json").into();
        let Some(GameCmd::Solo(xws)) = click_start(&mut menu, &pack) else {
            panic!("valid XWS should enable Start game");
        };
        assert_eq!(link, xws);
        let mut player = crate::ui2::import::PlayerDraw::default();
        let mut own = ImportState::default();
        click_in("Random squad", |ui| {
            player.show(ui, &pack, &mut own, false);
            None
        });
        own.refresh(&pack);
        let (_, r) = own.result().unwrap().as_ref().unwrap();
        assert_eq!(r.squad.points, 50);
        assert!(r.warnings.is_empty());
        for mode in [Mode::Random, Mode::Practice, Mode::Tournament] {
            menu.mode = mode;
            if mode == Mode::Random {
                click_button(&mut menu, &pack, "Draw again");
            }
            let copy = click_button(&mut menu, &pack, "Copy XWS").1.unwrap();
            let (list, resolved) =
                icewing_data::squad::import(&copy, pack.data().unwrap(), None).unwrap();
            let first = Config::imported(Level::Master, &list, &resolved);
            let Some(GameCmd::Solo(second)) = click_start(&mut menu, &pack) else {
                panic!("selection lost");
            };
            assert_eq!(first, second);
        }
    }
}
