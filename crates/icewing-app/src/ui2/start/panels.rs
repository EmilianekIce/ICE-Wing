//! Opcje wybranego trybu, lokalna historia i wznawianie.
use super::{
    AppSettings, EguiClipboard, GameCmd, Glyph, History, Kind, Pack, Section, StartUi, Ticket,
    big_button, button, field, no_pack_note, t, theme, w,
};
use crate::{
    observer::WindowFeed,
    ui2::{game_menu, settings},
};
use bevy_egui::egui::{self, Align, Color32, Id, RichText, Ui, vec2};
use icewing_core::rules::mission::Scenario;

pub(super) fn heading(ui: &mut Ui, title: &str, color: Color32) -> bool {
    let th = theme::of(ui);
    let touch = crate::mobile::touch_ui();
    let close = ui
        .horizontal(|ui| {
            let size = if touch { 18. } else { 21. };
            ui.label(RichText::new(title).font(th.font_strong(size)).color(color));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                w::icon_button(ui, Glyph::Close, t::CLOSE).clicked()
            })
            .inner
        })
        .inner;
    if !touch {
        ui.add_space(th.sp.sm);
    }
    w::divider_h(ui);
    if !touch {
        ui.add_space(th.sp.md);
    }
    close
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    ctx: &egui::Context,
    section: Section,
    st: &mut StartUi,
    settings: &AppSettings,
    pace: &mut crate::data_update::BotPace,
    clipboard: &mut EguiClipboard,
    observer: &mut WindowFeed,
    pack: &Pack,
    blocked: Option<&str>,
    search_blocked: Option<&str>,
) -> Option<GameCmd> {
    let th = theme::get();
    let mut cmd = None;
    let width = match section {
        Section::History => 680.,
        Section::Bot | Section::Blitzwing => 510.,
        Section::Campaign if st.battle.is_none() && st.trilogy_episode.is_none() => 960.,
        Section::Campaign => 760.,
        _ => 440.,
    };
    let panel = Id::new((
        "start_mode",
        section as u8,
        st.battle,
        st.trilogy_episode,
        st.battle.map(|_| st.campaign_mode),
    ));
    let response = game_menu::modal(panel, None).show(ctx, |ui| {
        let touch = crate::mobile::touch_ui();
        let margin = if touch { 48. } else { 64. };
        ui.set_width((ctx.content_rect().width() - margin).clamp(210., width));
        let mut reserved = if touch { 108. } else { 138. };
        let close = if section == Section::Campaign {
            if st.battle.is_some() && ui.available_width() < 600. {
                reserved += th.size.control_h + ui.spacing().item_spacing.y;
            }
            super::campaign::heading(ui, st)
        } else {
            heading(ui, section.title(), section.color())
        };
        let max_h = (ctx.content_rect().height() - reserved).max(60.);
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .min_scrolled_height(max_h)
            .max_height(max_h)
            .show(ui, |ui| {
                let no_pack = pack.data().is_none();
                if no_pack {
                    no_pack_note(ui, th, settings.advanced);
                    ui.add_space(th.sp.md);
                }
                cmd = match section {
                    Section::Public => public(ui, st, settings, search_blocked, None),
                    Section::Private => {
                        let result = private(ui, st, clipboard, blocked, None);
                        if settings.advanced && !cfg!(target_arch = "wasm32") {
                            ui.add_space(th.sp.md);
                            ui.horizontal(|ui| {
                                settings::switch(ui, Id::new("ui2_start_lan"), &mut st.lan_only);
                                ui.label(t::LAN_ONLY);
                            });
                        }
                        result
                    }
                    Section::Bot if !no_pack => st.solo.show(ui, pack, clipboard, pace, blocked),
                    Section::Blitzwing if !no_pack => {
                        ui.label("2 ships · 25 points · 15 minutes");
                        w::muted(ui, "Plan in 60 seconds. From round 2 the central satellite scores 4 points, or 1 each if contested.");
                        ui.add_space(th.sp.sm);
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut st.blitz_private, false, "Solo");
                            ui.selectable_value(&mut st.blitz_private, true, "Private 1v1");
                        });
                        ui.separator();
                        if st.blitz_private {
                            private(ui, st, clipboard, blocked, Some(Scenario::Blitzwing))
                        } else {
                            st.blitz_solo.blitz = true;
                            st.blitz_solo.show(ui, pack, clipboard, pace, blocked)
                        }
                    }
                    Section::Campaign if !no_pack => {
                        super::campaign::show(ui, st, blocked, max_h, |ui, st, battle| {
                            if st.campaign_mode == super::campaign::Mode::Private {
                                private(ui, st, clipboard, blocked, Some(battle))
                            } else {
                                public(ui, st, settings, search_blocked, Some(battle))
                            }
                        })
                    }
                    Section::History => history(ui, &st.history, observer, pack, blocked),
                    _ => None,
                };
            });
        close
    });
    if response.inner || response.should_close() {
        if section == Section::Campaign && st.battle.take().is_some() {
            st.campaign_mode = super::campaign::Mode::Solo;
            st.code.clear();
        } else if section != Section::Campaign || st.trilogy_episode.take().is_none() {
            st.section = None;
        }
        st.code_error = None;
    }
    cmd
}

fn public(
    ui: &mut Ui,
    st: &mut StartUi,
    settings: &AppSettings,
    blocked: Option<&str>,
    campaign: Option<Scenario>,
) -> Option<GameCmd> {
    let nick = if settings.player_name.trim().is_empty() {
        &st.name
    } else {
        &settings.player_name
    };
    if let Some(reason) = blocked {
        ui.colored_label(theme::of(ui).col.warning, reason);
    }
    st.matchmaking.menu(ui, nick, blocked, campaign)
}

fn private(
    ui: &mut Ui,
    st: &mut StartUi,
    clipboard: &mut EguiClipboard,
    blocked: Option<&str>,
    campaign: Option<Scenario>,
) -> Option<GameCmd> {
    let th = theme::of(ui);
    let width = ui.available_width();
    let mut cmd = None;
    let has_code = !st.code.trim().is_empty();
    ui.label(
        RichText::new(t::HOST_GAME_HINT)
            .font(th.body())
            .color(th.col.text_muted),
    );
    ui.add_space(th.sp.xs);
    let kind = if has_code {
        Kind::Secondary
    } else {
        Kind::Primary
    };
    if big_button(ui, kind, t::HOST_GAME, width, blocked).clicked() {
        cmd = Some(campaign.map_or(GameCmd::Host { load: None }, GameCmd::CampaignHost));
    }
    ui.add_space(th.sp.lg);
    w::divider_h(ui);
    ui.add_space(th.sp.lg);
    ui.label(
        RichText::new(t::JOIN_GAME_HINT)
            .font(th.body())
            .color(th.col.text_muted),
    );
    let enter = ui
        .horizontal(|ui| {
            let r = ui.add(field(
                &mut st.code,
                t::INVITE_CODE_HINT,
                th,
                width - 60. - ui.spacing().item_spacing.x,
            ));
            if crate::mobile::edit(&r, &mut st.code) || r.changed() {
                st.code_error = None;
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let paste = ui
                .add(
                    button(Kind::Secondary, t::PASTE)
                        .min_width(60.)
                        .disabled(blocked),
                )
                .clicked();
            if let Some(text) = w::pasted_text(clipboard, "invite", paste) {
                if text.trim().is_empty() {
                    st.code_error = Some(t::EMPTY_CLIPBOARD);
                } else {
                    st.code = text.trim().to_owned();
                    st.code_error = None;
                }
            }
            enter
        })
        .inner;
    if let Some(error) = st.code_error {
        ui.colored_label(th.col.danger, error);
    }
    ui.add_space(th.sp.xs);
    let reason = blocked.or(st.code.trim().is_empty().then_some(t::JOIN_GAME_HINT));
    let kind = if has_code {
        Kind::Primary
    } else {
        Kind::Secondary
    };
    if (big_button(ui, kind, t::JOIN_GAME, width, reason).clicked() || enter) && reason.is_none() {
        let ticket = st.code.trim();
        if ticket.parse::<Ticket>().is_ok() {
            let ticket = ticket.to_owned();
            cmd = Some(match campaign {
                Some(scenario) => GameCmd::CampaignJoin { ticket, scenario },
                None => GameCmd::Join { ticket },
            });
        } else {
            st.code_error = Some(t::BAD_INVITE);
        }
    }
    if campaign.is_some() {
        ui.add_space(th.sp.xs);
        w::muted(ui, "To resume an online battle, the host opens History.");
    }
    cmd
}

fn history(
    ui: &mut Ui,
    history: &History,
    observer: &mut WindowFeed,
    pack: &Pack,
    blocked: Option<&str>,
) -> Option<GameCmd> {
    let th = theme::of(ui);
    let mut cmd = None;
    if history.rows().is_empty() && !history.loading() {
        ui.label("No games saved on this device yet.");
    }
    if observer.playing_save() && ui.add(button(Kind::Secondary, "Close replay")).clicked() {
        observer.stop();
    }
    if let Some(error) = &observer.error {
        ui.colored_label(th.col.danger, error);
    }
    for (i, row) in history.rows().iter().enumerate() {
        if i > 0 {
            ui.add_space(th.sp.sm);
            w::divider_h(ui);
            ui.add_space(th.sp.sm);
        }
        let wide = ui.available_width() > 520.;
        let label = |ui: &mut Ui| {
            ui.label(
                RichText::new(&row.line)
                    .font(th.body_strong())
                    .color(th.col.text),
            );
            if !row.age.is_empty() {
                w::muted(ui, &row.age);
            }
        };
        if !wide {
            label(ui);
        }
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 34.),
            egui::Layout::right_to_left(Align::Center),
            |ui| {
                if ui
                    .add(button(Kind::Secondary, "Replay").disabled(blocked))
                    .on_hover_text("Open in ICE-Wing Observer")
                    .clicked()
                {
                    observer.open_save(&row.path, pack);
                }
                if row.resumable
                    && ui
                        .add(button(Kind::Primary, t::CONTINUE).disabled(blocked))
                        .clicked()
                {
                    cmd = Some(GameCmd::Host {
                        load: Some(row.path.clone()),
                    });
                }
                if wide {
                    ui.vertical(label);
                }
            },
        );
    }
    if history.loading() {
        crate::ui2::widgets::busy(ui);
    }
    cmd
}
