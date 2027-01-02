//! Okno importu eskadry z YASB lub XWS. [`ImportState`] dostarcza podgląd
//! statków z punktami, wyposażeniem i uwagami przed wystawieniem listy.

use bevy::prelude::*;
use bevy_egui::egui::{self, Id, RichText, Ui};
use bevy_egui::{EguiClipboard, EguiContexts};
use icewing_core::action::Action;
use icewing_core::xws::{Resolved, SquadList};

use super::game_menu::{modal, raise};
use super::theme::{self, Theme};
use super::widgets::{self as w, Glyph, Kind, button};
use crate::game::{Game, GameCmd, GameInbox, solo::random};
use crate::pack::Pack;
use crate::squad_ui::ImportState;
use crate::text as t;

/// Szerokość okna.
const IMPORT_W: f32 = 600.0;

// Keep the field's drop-down above the raised Import dialog. The other
// caller is the Solo menu, where this also keeps long lists scrollable.
fn above_form(ui: &Ui, field_id: Id) {
    let popup = field_id.with("popup");
    if crate::mobile::touch_ui() && egui::Popup::is_id_open(ui.ctx(), popup) {
        let layer = ui.layer_id();
        ui.ctx()
            .set_sublayer(layer, egui::LayerId::new(layer.order, popup));
    }
}

pub(super) fn faction_picker(ui: &mut Ui, faction: &mut Option<&'static str>) -> bool {
    let before = *faction;
    let picker = egui::ComboBox::from_id_salt("random_squad_faction")
        .width(182.)
        .truncate()
        .selected_text(faction.map_or("Random faction", t::faction))
        .show_ui(ui, |ui| {
            ui.selectable_value(faction, None, "Random faction");
            for f in random::factions() {
                ui.selectable_value(faction, Some(f), t::faction(f));
            }
        });
    above_form(ui, picker.response.id);
    *faction != before
}

#[derive(Default)]
pub(crate) struct PlayerDraw {
    faction: Option<&'static str>,
    error: Option<String>,
}

impl PlayerDraw {
    pub(super) fn show(&mut self, ui: &mut Ui, pack: &Pack, st: &mut ImportState, blitz: bool) {
        let Some(data) = pack.data() else { return };
        ui.horizontal_wrapped(|ui| {
            if faction_picker(ui, &mut self.faction) {
                self.error = None;
            }
            let (label, hint) = if blitz {
                ("Draw pair", "Draw two XWA ships worth exactly 25 points.")
            } else {
                (
                    "Random squad",
                    "Replace the text below with a 50-point squad.",
                )
            };
            if ui
                .add(button(Kind::Secondary, label).small())
                .on_hover_text(hint)
                .clicked()
            {
                let draw = if blitz {
                    random::draw_for(data, self.faction, &st.text, true)
                } else {
                    random::draw(data, self.faction, &st.text)
                };
                match draw {
                    Ok(text) => {
                        st.text = text;
                        st.set = None;
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                }
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(theme::of(ui).col.warning, error);
        }
    }
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
pub fn import_window(
    mut contexts: EguiContexts,
    game: Res<Game>,
    pack: Res<Pack>,
    mut st: ResMut<ImportState>,
    mut inbox: ResMut<GameInbox>,
    mut clipboard: ResMut<EguiClipboard>,
    mut draw: Local<PlayerDraw>,
) -> Result {
    if !st.open {
        draw.error = None;
        return Ok(());
    }
    let Some(s) = game.session.as_ref() else {
        st.open = false;
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let me = s.me();
    if s.pending_squad().is_some() {
        st.open = false;
        return Ok(());
    }
    let placed = s.state().player(me).squad.is_some();
    let blitz = s.blitzwing();
    if blitz {
        st.set = None;
    }
    let mut close = false;
    let mut place = None;
    let sets: Vec<(String, String)> = pack.data().map_or(Vec::new(), |d| {
        d.rulesets
            .rulesets
            .iter()
            .map(|r| (r.id.clone(), r.label.clone()))
            .collect()
    });
    let max_h = ctx.content_rect().height() - 80.0;
    let id = Id::new("ui2_import");
    let touch = crate::mobile::touch_ui();
    let resp = modal(id, None).show(&ctx, |ui| {
        ui.set_width(if touch {
            (ctx.content_rect().width() - 48.).clamp(210., IMPORT_W)
        } else {
            IMPORT_W
        });
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if blitz {
                    "Blitzwing · 2 ships · 25 points"
                } else {
                    t::IMPORT_TITLE
                })
                .font(th.heading())
                .color(th.col.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = w::icon_button(ui, Glyph::Close, t::CLOSE).clicked();
            });
        });
        let mut form = |ui: &mut Ui| {
            if placed && touch {
                w::muted(ui, t::SQUAD_PLACED);
            }
            ui.label(
                RichText::new(t::IMPORT_HELP)
                    .font(th.body())
                    .color(th.col.text_muted),
            );
            ui.add_space(th.sp.sm);
            if (blitz || game.solo.is_some()) && !placed {
                draw.show(ui, &pack, &mut st, blitz);
                ui.add_space(th.sp.sm);
            }
            egui::ScrollArea::vertical()
                .id_salt("ui2_import_text")
                .max_height(if touch { 70. } else { 110. })
                .show(ui, |ui| {
                    let r = ui.add(
                        egui::TextEdit::multiline(&mut st.text)
                            .font(egui::TextStyle::Monospace)
                            .margin(egui::vec2(10.0, 8.0))
                            .desired_rows(if touch { 2 } else { 5 })
                            .desired_width(f32::INFINITY)
                            .hint_text(
                                RichText::new("https://yasb.app/?f=...&d=...  or  XWS JSON")
                                    .color(th.col.text_faint),
                            ),
                    );
                    crate::mobile::edit(&r, &mut st.text);
                });
            ui.add_space(th.sp.xs);
            ui.horizontal_wrapped(|ui| {
                let clicked = ui.add(button(Kind::Secondary, t::PASTE).small()).clicked();
                if let Some(text) = w::pasted_text(&mut clipboard, "squad", clicked)
                    .filter(|s| !s.trim().is_empty())
                {
                    st.text = text;
                }
                ui.add_space(th.sp.sm);
                if blitz {
                    w::caption(ui, "XWA");
                    return;
                }
                w::caption(ui, t::POINTS_SET);
                let current = st
                    .set
                    .clone()
                    .or_else(|| pack.data().map(|d| d.rulesets.default.clone()));
                let picker = egui::ComboBox::from_id_salt("ui2_points_set")
                    .selected_text(current.clone().unwrap_or_else(|| "-".into()))
                    .show_ui(ui, |ui| {
                        for (id, label) in &sets {
                            if ui
                                .selectable_label(current.as_deref() == Some(id), label)
                                .clicked()
                            {
                                st.set = Some(id.clone());
                            }
                        }
                    });
                above_form(ui, picker.response.id);
            });
            ui.add_space(th.sp.sm);
            w::divider_h(ui);
            ui.add_space(th.sp.sm);
            // Po zmianie zestawu, wklejeniu lub edycji listy podgląd i przycisk
            // muszą dotyczyć już nowej listy w tej samej klatce.
            st.refresh(&pack);
            let xwa = pack
                .data()
                .and_then(|d| d.points_set(st.set.as_deref()))
                .is_some_and(|p| p.id == icewing_data::overlay::XWA_SET);
            if let Some(Ok((_, r))) = st.result() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t::import_total(&r.squad, xwa, blitz))
                            .font(th.body_strong())
                            .color(th.col.text),
                    );
                    if !r.warnings.is_empty() {
                        ui.label(
                            RichText::new(t::import_warnings(r.warnings.len(), placed))
                                .font(th.small())
                                .color(th.col.warning),
                        );
                    }
                });
            }
            let show_result = |ui: &mut Ui| match st.result() {
                None => {
                    w::muted(ui, t::IMPORT_EMPTY);
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e).font(th.body()).color(th.col.danger));
                }
                Some(Ok((list, r))) => preview(ui, th, list, r, xwa),
            };
            if touch {
                show_result(ui);
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("ui2_import_preview")
                    .max_height((max_h - 360.0).max(100.0))
                    .show(ui, show_result);
            }
            ui.add_space(th.sp.sm);
        };
        let lock = s.is_live_game() && !placed;
        if touch {
            let height = (max_h - if lock { 112. } else { 64. }).max(60.);
            egui::ScrollArea::vertical()
                .id_salt("ui2_import_form")
                .auto_shrink([false, true])
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, form);
            w::divider_h(ui);
        } else {
            form(ui);
        }
        if lock {
            w::muted(
                ui,
                "Both squads will be revealed together. Once confirmed, your list is locked.",
            );
        }
        ui.horizontal_wrapped(|ui| {
            let reason = if placed {
                Some(t::SQUAD_PLACED)
            } else {
                match st.result() {
                    None => Some(t::IMPORT_EMPTY),
                    Some(Err(error)) => Some(error.as_str()),
                    Some(Ok((_, r))) if blitz && !r.squad.is_blitzwing_pair() => {
                        Some("Choose two XWA ships worth exactly 25 points.")
                    }
                    Some(Ok(_)) => None,
                }
            };
            if ui
                .add(button(Kind::Primary, t::PLACE_SQUAD).disabled(reason))
                .clicked()
                && let Some(Ok((list, r))) = st.result()
            {
                place = Some((r.squad.clone(), list.obstacles.clone()));
            }
            if ui.add(button(Kind::Ghost, t::CANCEL)).clicked() {
                close = true;
            }
            if placed && !touch {
                w::muted(ui, t::SQUAD_PLACED);
            }
        });
    });
    raise(&ctx, id);
    if let Some((squad, obstacles)) = place {
        st.obstacles = Some((s.state().game_id, obstacles));
        inbox
            .0
            .push(GameCmd::Propose(Action::SpawnSquad { player: me, squad }));
        st.open = false;
    } else if close || resp.backdrop_response.clicked() {
        st.open = false;
    }
    Ok(())
}

/// Podgląd rozwiązanej listy: nazwa i frakcja, uwagi, statki z punktami i wyposażeniem.
fn preview(ui: &mut Ui, th: &Theme, list: &SquadList, r: &Resolved, xwa: bool) {
    let sq = &r.squad;
    ui.horizontal_wrapped(|ui| {
        let name = if sq.name.is_empty() {
            t::NO_SQUAD_NAME
        } else {
            &sq.name
        };
        ui.label(RichText::new(name).font(th.heading()).color(th.col.text));
        ui.label(
            RichText::new(t::faction(&sq.faction))
                .font(th.body())
                .color(th.col.text_muted),
        );
        if let Some(b) = &list.builder {
            w::muted(ui, &t::import_from(b));
        }
    });
    for warn in &r.warnings {
        ui.label(RichText::new(warn).font(th.small()).color(th.col.warning));
    }
    if !list.obstacles.is_empty() {
        w::muted(ui, t::OBSTACLE_IMPORT);
    }
    ui.add_space(th.sp.xs);
    if crate::mobile::touch_ui() {
        for ship in &sq.ships {
            w::divider_h(ui);
            ui.label(
                RichText::new(&ship.pilot.name)
                    .font(th.body_strong())
                    .color(th.col.text),
            );
            ui.label(format!(
                "{} · Init {} · {} pts",
                ship.ship.name, ship.initiative, ship.points
            ));
            let used = ship.upgrade_points();
            let over = used > u32::from(ship.loadout) && (xwa || ship.loadout > 0);
            let color = if over {
                th.col.warning
            } else {
                th.col.text_muted
            };
            ui.colored_label(color, format!("Loadout {used}/{}", ship.loadout));
            if !ship.upgrades.is_empty() {
                let upgrades = ship
                    .upgrades
                    .iter()
                    .map(|u| u.card.name.as_str())
                    .collect::<Vec<_>>();
                w::muted(ui, &upgrades.join(", "));
            }
        }
        return;
    }
    egui::Grid::new("ui2_import_grid")
        .num_columns(5)
        .spacing(egui::vec2(th.sp.md, th.sp.xs))
        .show(ui, |ui| {
            for h in t::IMPORT_COLUMNS {
                w::caption(ui, h);
            }
            ui.end_row();
            for s in &sq.ships {
                ui.vertical(|ui| {
                    ui.set_min_width(250.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(
                        RichText::new(&s.pilot.name)
                            .font(th.body_strong())
                            .color(th.col.text),
                    );
                    if !s.upgrades.is_empty() {
                        let ups: Vec<&str> =
                            s.upgrades.iter().map(|u| u.card.name.as_str()).collect();
                        ui.add(
                            egui::Label::new(
                                RichText::new(ups.join(", "))
                                    .font(th.small())
                                    .color(th.col.text_muted),
                            )
                            .wrap(),
                        );
                    }
                });
                let cell = |ui: &mut Ui, text: String, color| {
                    ui.label(RichText::new(text).font(th.body()).color(color));
                };
                cell(ui, s.ship.name.clone(), th.col.text_muted);
                cell(ui, s.initiative.to_string(), th.col.text);
                cell(ui, s.points.to_string(), th.col.text);
                let used = s.upgrade_points();
                let over = used > u32::from(s.loadout) && (xwa || s.loadout > 0);
                cell(
                    ui,
                    format!("{used}/{}", s.loadout),
                    if over {
                        th.col.warning
                    } else {
                        th.col.text_muted
                    },
                );
                ui.end_row();
            }
        });
}
