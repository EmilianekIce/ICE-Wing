//! Publiczna gra jest osobnym wyborem. Samo pokazanie menu ani wklejenie
//! prywatnego zaproszenia nie powinny uruchamiać wyszukiwania.

use super::{GameCmd, Kind, RelayChoice, StartUi, button, card_body, card_title, t, theme, w};
use crate::ui2::game_menu;
use bevy_egui::egui::{self, Align, Id, RichText, Ui, vec2};
use icewing_core::rules::mission::Scenario;
use icewing_net::matchmaking::{Kind as Mode, Opponents, Stage, View};

#[derive(Default)]
pub(super) struct Menu {
    pub(super) pending: Option<(Mode, Option<Scenario>)>,
    opponents: Opponents,
    /// Zgoda dotyczy tylko tej instancji aplikacji.
    confirmed: bool,
}

pub(super) fn disabled(st: &StartUi, no_pack: bool, bound: bool) -> Option<&'static str> {
    if no_pack {
        Some("Install the card pack to use matchmaking.")
    } else if st.lan_only {
        Some("Turn off Local network only to use matchmaking.")
    } else if bound || matches!(st.cli_relay, Some(RelayChoice::Custom(_))) {
        Some("Matchmaking requires the default network settings.")
    } else {
        None
    }
}

fn label(mode: Mode) -> &'static str {
    match mode {
        Mode::Quick => "Quick match",
        Mode::Browse => "Public games",
        Mode::Host => "Host public game",
    }
}

fn hint(mode: Mode) -> &'static str {
    match mode {
        Mode::Quick => "Find another player automatically. You both decide whether to play.",
        Mode::Browse => "Choose an open table and ask the host to play.",
        Mode::Host => "List your table for other players. You decide which request to accept.",
    }
}

fn row<R>(ui: &mut Ui, fill: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), theme::of(ui).size.control_h),
        egui::Layout::right_to_left(Align::Center),
        fill,
    )
    .inner
}

impl Menu {
    fn filter(&mut self, ui: &mut Ui) -> bool {
        let before = self.opponents;
        if crate::mobile::touch_ui() {
            w::caption(ui, "Opponents");
            ui.columns(2, |cols| {
                for (col, (mode, label)) in cols.iter_mut().zip([
                    (Opponents::All, "All players"),
                    (Opponents::ExcludePhones, "Exclude phones"),
                ]) {
                    let width = col.available_width();
                    let option = button(Kind::Secondary, label)
                        .min_width(width)
                        .selected(self.opponents == mode);
                    if col
                        .add(if width < 130. { option.small() } else { option })
                        .clicked()
                    {
                        self.opponents = mode;
                    }
                }
            });
            return self.opponents != before;
        }
        let inline = ui.available_width() >= 360.;
        if !inline {
            w::caption(ui, "Opponents");
        }
        ui.horizontal_wrapped(|ui| {
            if inline {
                w::caption(ui, "Opponents");
            }
            ui.radio_value(&mut self.opponents, Opponents::All, "All players");
            ui.radio_value(
                &mut self.opponents,
                Opponents::ExcludePhones,
                "Exclude phones",
            );
        });
        self.opponents != before
    }

    pub(super) fn menu(
        &mut self,
        ui: &mut Ui,
        nick: &str,
        disabled: Option<&str>,
        campaign: Option<Scenario>,
    ) -> Option<GameCmd> {
        let th = theme::of(ui);
        let mut cmd = None;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t::NAME_PLAYING_AS)
                    .font(th.body())
                    .color(th.col.text_muted),
            );
            player(ui, nick);
        });
        self.filter(ui);
        ui.add_space(th.sp.xs);
        let width = ui.available_width();
        for mode in [Mode::Quick, Mode::Browse, Mode::Host] {
            let style = if mode == Mode::Quick {
                Kind::Primary
            } else {
                Kind::Secondary
            };
            if super::big_button(ui, style, label(mode), width, disabled).clicked() {
                if self.confirmed {
                    cmd = Some(GameCmd::Search(mode, self.opponents, campaign));
                } else {
                    self.pending = Some((mode, campaign));
                }
            }
            let description = match (campaign, mode) {
                (Some(_), Mode::Quick) => {
                    "Find a player for this battle. Sides are assigned automatically."
                }
                (Some(Scenario::Trilogy(_)), Mode::Browse) => "Join this battle as the Empire.",
                (Some(Scenario::Trilogy(_)), Mode::Host) => {
                    "Lead the Rebels. Choose which request to accept."
                }
                (Some(_), Mode::Browse) => "Join as defender at a table for this battle.",
                (Some(_), Mode::Host) => "Play as attacker. Choose which request to accept.",
                _ => hint(mode),
            };
            card_body(ui, th, description);
            if mode != Mode::Host {
                ui.add_space(th.sp.md);
            }
        }
        cmd
    }

    pub(super) fn confirm(
        &mut self,
        ctx: &egui::Context,
        disabled: Option<&str>,
    ) -> Option<GameCmd> {
        let (mode, campaign) = self.pending?;
        let th = theme::get();
        let id = Id::new("matchmaking_consent");
        let mut start = false;
        let response = game_menu::modal(id, None).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.).clamp(240., 440.));
            card_title(ui, th, label(mode));
            if let Some(battle) = campaign {
                w::caption(ui, t::scenario_name(battle));
            }
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 160.).max(60.))
                .show(ui, |ui| {
                    card_body(ui, th, hint(mode));
                    ui.add_space(th.sp.xs);
                    card_body(
                        ui,
                        th,
                        "ICE-Wing posts a temporary ID and search mode to public \
                        Nostr relays. These posts contain no name or invite code.",
                    );
                    card_body(
                        ui,
                        th,
                        "Players exchange display names, phone status, filters and the selected battle privately \
                        before checking for a match. Your opponent may see your IP address.",
                    );
                });
            ui.add_space(th.sp.sm);
            row(ui, |ui| {
                let action = match mode {
                    Mode::Quick => "Find a match",
                    Mode::Browse => "Browse games",
                    Mode::Host => "List my game",
                };
                start = ui
                    .add(button(Kind::Primary, action).disabled(disabled))
                    .clicked();
                ui.add(button(Kind::Secondary, t::BACK)).clicked()
            })
        });
        if response.inner || response.should_close() {
            self.pending = None;
        } else if start {
            self.pending = None;
            self.confirmed = true;
            return Some(GameCmd::Search(mode, self.opponents, campaign));
        }
        None
    }
}

fn player(ui: &mut Ui, name: &str) {
    let th = theme::of(ui);
    let name = t::clip_name(name);
    let nick = if name.is_empty() { t::NAME_HINT } else { &name };
    ui.add(egui::Label::new(RichText::new(nick).font(th.heading()).color(th.col.text)).truncate())
        .on_hover_text(nick);
}

fn waiting(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        crate::ui2::widgets::busy(ui);
        card_body(ui, theme::of(ui), text);
    });
}

fn tables(ui: &mut Ui, view: &View) -> Option<GameCmd> {
    if view.tables.is_empty() {
        waiting(ui, "Looking for open tables…");
        w::muted(
            ui,
            "Tables appear when game and card versions match and both players’ filters allow it.",
        );
        return None;
    }
    let mut command = None;
    for table in &view.tables {
        ui.push_id(&table.id, |ui| {
            if ui.available_width() < 300. {
                player(ui, &table.name);
                if ui
                    .add(button(Kind::Secondary, "Request game").min_width(ui.available_width()))
                    .clicked()
                {
                    command = Some(GameCmd::ChooseTable(table.id.clone()));
                }
                w::divider_h(ui);
                return;
            }
            row(ui, |ui| {
                if ui.add(button(Kind::Secondary, "Request game")).clicked() {
                    command = Some(GameCmd::ChooseTable(table.id.clone()));
                }
                ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                    player(ui, &table.name);
                });
            });
        });
    }
    command
}

impl Menu {
    pub(super) fn dialog(
        &mut self,
        ctx: &egui::Context,
        mode: Mode,
        view: &View,
        campaign: Option<Scenario>,
    ) -> Option<GameCmd> {
        let th = theme::get();
        let mut cmd = None;
        let response = game_menu::modal(Id::new("matchmaking"), None).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.).clamp(240., 440.));
            ui.horizontal(|ui| {
                card_title(ui, th, label(mode));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let seconds = view.elapsed;
                    w::muted(ui, &format!("{}:{:02}", seconds / 60, seconds % 60));
                });
            });
            if let Some(battle) = campaign {
                w::caption(ui, t::scenario_name(battle));
            }
            w::divider_h(ui);
            ui.add_space(th.sp.xs);
            egui::ScrollArea::vertical()
                .id_salt((
                    "search_body",
                    mode as u8,
                    matches!(view.stage, Stage::Offer { .. }),
                ))
                .max_height((ctx.content_rect().height() - 158.).clamp(64., 320.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if matches!(view.stage, Stage::Connecting | Stage::Searching) && self.filter(ui)
                    {
                        cmd = Some(GameCmd::Search(mode, self.opponents, campaign));
                        return;
                    }
                    match &view.stage {
                        Stage::Connecting => waiting(ui, "Connecting to matchmaking…"),
                        Stage::Searching => match mode {
                            Mode::Quick => waiting(ui, "Looking for an opponent…"),
                            Mode::Host => waiting(ui, "Waiting for a request to join your table…"),
                            Mode::Browse => cmd = tables(ui, view),
                        },
                        Stage::Offer {
                            name,
                            remaining,
                            accepted,
                        } => {
                            let status = match (accepted, mode) {
                                (true, _) => "Waiting for confirmation",
                                (false, Mode::Host) => "Request to join",
                                (false, Mode::Browse) => "Play with this host?",
                                (false, Mode::Quick) => "Match found",
                            };
                            ui.label(w::caption_text(ui, status).color(th.col.info));
                            row(ui, |ui| {
                                let color = if *remaining <= 5 {
                                    th.col.warning
                                } else {
                                    th.col.accent
                                };
                                ui.label(
                                    RichText::new(format!("{remaining}s"))
                                        .font(th.body_strong())
                                        .color(color),
                                );
                                ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                                    player(ui, name)
                                });
                            });
                            if !accepted {
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add(button(Kind::Primary, "Accept").min_width(92.))
                                        .clicked()
                                    {
                                        cmd = Some(GameCmd::AnswerMatch(true));
                                    }
                                    if ui.add(button(Kind::Secondary, "Decline")).clicked() {
                                        cmd = Some(GameCmd::AnswerMatch(false));
                                    }
                                });
                            }
                        }
                        Stage::Starting => waiting(ui, "Starting the game…"),
                    }
                    if view.online == 0
                        && view.elapsed >= 10
                        && matches!(view.stage, Stage::Connecting | Stage::Searching)
                    {
                        w::muted(
                            ui,
                            "No relay is reachable yet. You can still play by invite code.",
                        );
                    }
                });
            ui.add_space(th.sp.xs);
            w::divider_h(ui);
            row(ui, |ui| {
                if ui.add(button(Kind::Secondary, t::CANCEL)).clicked() {
                    cmd = Some(GameCmd::CancelSearch);
                }
                let (status, color) = match view.online {
                    0 => ("No relays connected".to_owned(), th.col.text_muted),
                    1 => ("1 relay connected".to_owned(), th.col.success),
                    n => (format!("{n} relays connected"), th.col.success),
                };
                ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                    ui.label(RichText::new(status).font(th.small()).color(color));
                });
            });
        });
        if response.should_close() {
            return Some(GameCmd::CancelSearch);
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Odszukaj rzeczywisty przycisk w wyniku malowania i odtwórz dwa zdarzenia myszy.
    fn click(text: &str, mut render: impl FnMut(&mut Ui) -> Option<GameCmd>) -> Option<GameCmd> {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 450.));
        let mut frame = |events| {
            let mut cmd = None;
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| cmd = render(ui),
            );
            let pos = output.shapes.iter().find_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                (t.galley.text() == text
                    && screen.contains_rect(rect)
                    && s.clip_rect.contains_rect(rect))
                .then_some(rect.center())
            });
            output.drop_without_applying_deltas();
            (pos, cmd)
        };
        assert!(frame(vec![]).1.is_none());
        let pos = frame(vec![])
            .0
            .unwrap_or_else(|| panic!("missing or clipped {text}"));
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(
            frame(vec![egui::Event::PointerMoved(pos), button(true)])
                .1
                .is_none()
        );
        frame(vec![button(false)]).1
    }

    #[test]
    fn matchmaking_waits_for_explicit_consent_and_respects_network_settings() {
        let mut menu = Menu::default();
        let nick = "W".repeat(t::NAME_MAX);
        for mode in [Mode::Quick, Mode::Host, Mode::Browse] {
            assert!(
                click(label(mode), |ui| {
                    ui.set_width(580.);
                    menu.menu(ui, &nick, None, None)
                })
                .is_none()
            );
            assert_eq!(menu.pending, Some((mode, None)));
            assert!(click(t::BACK, |ui| menu.confirm(ui.ctx(), None)).is_none());
            assert!(menu.pending.is_none());
        }
        menu.pending = Some((Mode::Quick, None));
        assert!(matches!(
            click("Find a match", |ui| menu.confirm(ui.ctx(), None)),
            Some(GameCmd::Search(Mode::Quick, Opponents::All, None))
        ));
        let mut st = StartUi::default();
        assert!(disabled(&st, false, false).is_none());
        assert!(disabled(&st, true, false).is_some());
        assert!(disabled(&st, false, true).is_some());
        st.lan_only = true;
        let reason = disabled(&st, false, false);
        assert!(reason.is_some());
        assert!(click(label(Mode::Host), |ui| menu.menu(ui, &nick, reason, None)).is_none());
    }

    #[test]
    fn phone_filter_survives_consent_and_can_change_during_search() {
        let mut menu = Menu::default();
        let view = View {
            stage: Stage::Searching,
            online: 1,
            ..Default::default()
        };
        assert!(
            click("Exclude phones", |ui| {
                ui.set_width(268.);
                menu.menu(ui, "Aurora", None, None)
            })
            .is_none()
        );
        assert_eq!(menu.opponents, Opponents::ExcludePhones);
        assert!(menu.pending.is_none());
        assert!(click("Public games", |ui| menu.menu(ui, "Aurora", None, None)).is_none());
        assert!(matches!(
            click("Browse games", |ui| menu.confirm(ui.ctx(), None)),
            Some(GameCmd::Search(
                Mode::Browse,
                Opponents::ExcludePhones,
                None
            ))
        ));
        for mode in [Mode::Browse, Mode::Host, Mode::Quick] {
            assert!(matches!(
                click(label(mode), |ui| menu.menu(ui, "Aurora", None, None)),
                Some(GameCmd::Search(kind, Opponents::ExcludePhones, None)) if kind == mode
            ));
            assert!(matches!(
                click("All players", |ui| menu.dialog(ui.ctx(), mode, &view, None)),
                Some(GameCmd::Search(kind, Opponents::All, None)) if kind == mode
            ));
            assert!(click("All players", |ui| menu.dialog(ui.ctx(), mode, &view, None)).is_none());
            assert!(matches!(
                click("Exclude phones", |ui| menu.dialog(ui.ctx(), mode, &view, None)),
                Some(GameCmd::Search(kind, Opponents::ExcludePhones, None)) if kind == mode
            ));
        }
    }

    #[test]
    fn matchmaking_keeps_the_chosen_battle_through_consent_and_filter_changes() {
        let view = View {
            stage: Stage::Searching,
            ..Default::default()
        };
        for scenario in [Scenario::Yavin, Scenario::Coruscant, Scenario::Endor] {
            let mut menu = Menu::default();
            let battle = Some(scenario);
            assert!(click("Quick match", |ui| menu.menu(ui, "Aurora", None, battle)).is_none());
            assert_eq!(menu.pending, Some((Mode::Quick, battle)));
            assert!(matches!(
                click("Find a match", |ui| menu.confirm(ui.ctx(), None)),
                Some(GameCmd::Search(Mode::Quick, Opponents::All, selected)) if selected == battle
            ));
            assert!(matches!(
                click("Exclude phones", |ui| menu.dialog(ui.ctx(), Mode::Quick, &view, battle)),
                Some(GameCmd::Search(Mode::Quick, Opponents::ExcludePhones, selected)) if selected == battle
            ));
            assert!(matches!(
                click("Public games", |ui| menu.menu(ui, "Aurora", None, None)),
                Some(GameCmd::Search(
                    Mode::Browse,
                    Opponents::ExcludePhones,
                    None
                ))
            ));
        }
    }

    #[test]
    fn public_games_and_quick_matches_send_only_the_selected_action() {
        let mut menu = Menu::default();
        let mut view = View::default();
        let name = "W".repeat(t::NAME_MAX);
        view.tables.push(icewing_net::matchmaking::Table {
            id: "host-id".into(),
            name: name.clone(),
        });
        view.stage = Stage::Searching;
        view.online = 2;
        assert!(matches!(
            click("Request game", |ui| menu.dialog(ui.ctx(), Mode::Browse, &view, None)),
            Some(GameCmd::ChooseTable(id)) if id == "host-id"
        ));
        view.stage = Stage::Offer {
            name,
            remaining: 15,
            accepted: false,
        };
        assert!(matches!(
            click("Accept", |ui| menu.dialog(
                ui.ctx(),
                Mode::Quick,
                &view,
                None
            )),
            Some(GameCmd::AnswerMatch(true))
        ));
        assert!(matches!(
            click("Decline", |ui| menu.dialog(
                ui.ctx(),
                Mode::Host,
                &view,
                None
            )),
            Some(GameCmd::AnswerMatch(false))
        ));
        assert!(matches!(
            click(t::CANCEL, |ui| menu.dialog(
                ui.ctx(),
                Mode::Quick,
                &view,
                None
            )),
            Some(GameCmd::CancelSearch)
        ));
    }
}
