//! Zakładki własnej eskadry nad konsolą i plakietki eskadry przeciwnika u góry (krok UI.4).
//! Bez wybranego statku konsola jest schowana, a zakładki leżą przy dolnej krawędzi; klik
//! w zakładkę wybiera statek. Gracz może zwinąć konsolę niezależnie od wyboru (P-D2, region
//! `Layout::squad_tabs` liczy się z animowanej wysokości konsoli).
//!
//! Decyzje użytkownika (bramka UI.1, wiążące): statek przedstawia się inicjatywą w kolorze
//! gracza; zakładki idą w kolejności inicjatywy, a klawisze `1`-`8` wg kolejności zakładek;
//! eskadra przeciwnika jest stale widoczna ze stanem (kadłub, tarcze, Moc albo ładunki,
//! żetony, kryty), bez klikania w każdy statek. Własne zakładki też pokazują żetony
//! i odkryte uszkodzenia. Kadłub, tarcze, Moc i ładunki to ikony po
//! jednej na punkt (zużyte czerwone, decyzja 2026-12-02). Klik = wybór statku (konsola),
//! najechanie = karta (jak najechanie na statek na stole: `CardsUi::request_peek` doku kart,
//! wyłącznik `Hover cards`). Przy schowanym doku wskazanie karty pulsuje obwódką zakładki.

use bevy::prelude::*;
use bevy_egui::EguiContexts;
use bevy_egui::egui::{self, Id, Rect, pos2, vec2};
use icewing_core::geometry::ObjectId;
use icewing_core::rules::mission::lost_ships;
use icewing_core::state::{GameState, Phase, PlayerId};

use super::card_dock::CardsUi;
use super::console::{ConsoleState, can_collapse, player_tokens, stats, token_syms};
use super::icons::Sym;
use super::layout::Layout;
use super::selection::{self, Selected};
use super::theme;
use super::tutorial::{Target, mark};
use super::widgets::{self as w, Glyph, ShipStatus, ShipTab, Stat};
use crate::game::Game;
use crate::table::SelectGameShip;
use crate::text as t;

/// Szerokości własnych zakładek i plakietek przeciwnika.
const TAB_MAX_W: f32 = 200.0;
const TAB_MIN_W: f32 = 72.0;
const TAB_GAP: f32 = 4.0;
const PLATE_MAX_W: f32 = 172.0;
const PLATE_MIN_W: f32 = 112.0;

fn tab_width(width: f32, count: usize) -> f32 {
    let n = count as f32;
    ((width - TAB_GAP * (n - 1.)) / n)
        .floor()
        .clamp(TAB_MIN_W, TAB_MAX_W)
}

/// Strzałka poza przewijanym pasem pozostaje w zasięgu nawet przy ośmiu statkach.
fn split_tabs(mut strip: Rect) -> (Rect, Rect) {
    let side = theme::get().size.control_h.min(strip.width());
    let button = Rect::from_min_size(
        pos2(strip.right() - side, strip.bottom() - side - TAB_GAP),
        egui::Vec2::splat(side),
    );
    strip.max.x = (button.left() - TAB_GAP).max(strip.left());
    (strip, button)
}

fn console_toggle(ctx: &egui::Context, rect: Rect, collapsed: &mut bool) {
    area(ctx, "ui2_console_toggle", rect, |ui| {
        let th = theme::of(ui);
        ui.painter()
            .rect_filled(rect, th.control_radius(), th.col.raised);
        let (glyph, tip) = if *collapsed {
            (Glyph::ChevronUp, t::SHOW_SHIP_CONTROLS)
        } else {
            (Glyph::ChevronDown, t::HIDE_SHIP_CONTROLS)
        };
        let response = w::icon_button(ui, glyph, tip);
        if *collapsed {
            mark(ui, Target::Expand, response.rect);
        }
        if response.clicked() {
            *collapsed = !*collapsed;
        }
    });
}

/// W bardzo wąskim oknie lub przy dużym powiększeniu zostają kółko
/// i przeciąganie. Suwak nie przykrywa ikon kadłuba i tarcz.
fn tab_scroll(ui: &mut egui::Ui) -> egui::ScrollArea {
    use egui::scroll_area::{DragScroll, ScrollBarVisibility, ScrollSource};
    ui.style_mut().always_scroll_the_only_direction = true;
    egui::ScrollArea::horizontal()
        .id_salt("squad_strip_scroll")
        .min_scrolled_width(0.)
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        .scroll_source(ScrollSource {
            drag: DragScroll::Always,
            ..Default::default()
        })
}

/// Statki przeciwnika w kolejności inicjatywy (rosnąco), przy równej po numerze.
fn opponent_order(st: &GameState, me: PlayerId) -> Vec<ObjectId> {
    let mut v: Vec<(u8, ObjectId)> = st
        .ships
        .iter()
        .filter(|(_, s)| s.owner != me)
        .map(|(id, _)| (icewing_core::rules::initiative(st, *id), *id))
        .collect();
    v.sort();
    v.into_iter().map(|(_, id)| id).collect()
}

/// Szare pozycje za aktywną częścią eskadry. Podgląd bez wyboru statku i skrótu.
fn lost_tab(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    (id, name, points): (ObjectId, &str, u16),
    available: bool,
) -> egui::Response {
    let sense = if available {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let th = theme::of(ui);
    let c = &th.col;
    let p = ui.painter();
    p.rect(
        rect,
        th.panel_radius(),
        c.panel,
        egui::Stroke::new(1., c.border),
        egui::StrokeKind::Inside,
    );
    let left = rect.left() + 8.;
    let mid = rect.center().y;
    let title = w::fit_name(p, name, th.small_strong(), c.text_muted, rect.width() - 16.);
    p.galley(
        pos2(left, mid - 11. - title.size().y * 0.5),
        title,
        c.text_muted,
    );
    let mark = pos2(left + 6., mid + 11.);
    for sign in [-1., 1.] {
        let d = vec2(4., 4. * sign);
        p.line_segment([mark - d, mark + d], egui::Stroke::new(2., c.text_faint));
    }
    let label = if rect.width() >= 108. {
        format!("Lost · {points} pts")
    } else {
        "Lost".to_string()
    };
    p.text(
        mark + vec2(12., 0.),
        egui::Align2::LEFT_CENTER,
        label,
        th.small(),
        c.text_muted,
    );
    let detail = format!("#{id} {name} · {points} pts\nDestroyed or fled the battlefield");
    if available {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{detail}\nClick to keep cards open until the next click."
            ))
    } else {
        response.on_hover_text(format!("{detail}\nCards unavailable in this snapshot."))
    }
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
pub fn squad_ui(
    mut contexts: EguiContexts,
    game: Res<Game>,
    layout: Res<Layout>,
    selected: Res<Selected>,
    mut select: ResMut<SelectGameShip>,
    mut cards: ResMut<CardsUi>,
    mut settings: ResMut<crate::data_update::AppSettings>,
    mut console: ResMut<ConsoleState>,
    controls: Option<ResMut<crate::mobile::Controls>>,
    mut last_tab: Local<(Option<ObjectId>, f32)>,
) -> Result {
    let Some(s) = game.session.as_ref() else {
        cards.pinned_lost = None;
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    if !layout.squad_tabs.is_positive() {
        if crate::mobile::touch_ui() {
            cards.pinned_lost = None;
        }
        return Ok(());
    }
    let touch = crate::mobile::touch_ui();
    let st = crate::manual::state(&game);
    let me = s.me();
    let current = selection::current_ship(&select, *selected);
    let mut pick = None;
    let mut hover: Option<ObjectId> = None;
    let mut lost_hover = None;
    let mut lost_click = None;
    let mut loss = |ui: &mut egui::Ui, size, row: (ObjectId, &str, u16)| {
        let id = row.0;
        let available = game.lost.get(id).is_some();
        let r = lost_tab(ui, size, row, available);
        if available && r.hovered() {
            lost_hover = Some(id);
        }
        if r.clicked() {
            lost_click = Some((st.game_id, id));
        }
    };
    // Puls wskazania karty przy schowanym doku: obwódka zakładki albo plakietki statku.
    let pulse = |id: ObjectId| (!cards.panel_open).then(|| cards.ship_pulse(id)).flatten();
    let icons = |tokens: &[(Sym, u16, String)]| {
        tokens
            .iter()
            .map(|(sym, n, _)| (*sym, *n))
            .collect::<Vec<_>>()
    };
    // Nad żetonem pokazujemy jego opis zamiast zasłaniać go podglądem karty.
    let mut interact = |ui: &egui::Ui,
                        r: egui::Response,
                        id: ObjectId,
                        owner: PlayerId,
                        row: Rect,
                        tokens: &[(Sym, u16, String)],
                        crits: u8| {
        let pointed = r.hover_pos().and_then(|pos| {
            let i = w::status_token_at(
                row,
                pos,
                tokens.len(),
                crits,
                theme::symbols_ready(ui.ctx()),
            )?;
            tokens.get(i)
        });
        let r = r
            .on_hover_ui(|ui| {
                if let Some((_, n, label)) = pointed {
                    ui.label(format!("{n} × {label}"));
                    return;
                }
                ui.label(format!(
                    "{} · {}",
                    game.names.get(owner),
                    t::ship_label(st, id)
                ));
                if crits > 0 {
                    ui.label(format!("{crits} × critical damage"));
                }
                for (_, n, label) in tokens {
                    ui.label(format!("{n} × {label}"));
                }
            })
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Some(c) = pulse(id) {
            outline(ui, r.rect, c);
        }
        if r.clicked() {
            pick = Some(id);
        }
        if r.hovered() && pointed.is_none() {
            hover = Some(id);
        }
    };
    // Własne zakładki nad konsolą (przy schowanej: przy dolnej krawędzi).
    let own = selection::own_tab_order(st, me);
    let own_lost = lost_ships(st, me).collect::<Vec<_>>();
    let own_count = own.len() + own_lost.len();
    let mut rect = layout.squad_tabs;
    if !crate::mobile::touch_ui()
        && current.is_some_and(|id| st.ship(id).is_some() && can_collapse(st, id))
    {
        let (tabs, toggle) = split_tabs(rect);
        let was_collapsed = console.collapsed;
        console_toggle(&ctx, toggle, &mut console.collapsed);
        if was_collapsed != console.collapsed {
            settings.layout.collapse_console = console.collapsed;
        }
        rect = tabs;
    }
    if cards.own_open && own_count != 0 {
        let gap = TAB_GAP;
        let n = own_count as f32;
        let tab_w = tab_width(rect.width(), own_count).max(if touch { 132. } else { TAB_MIN_W });
        let focus = *last_tab != (current, rect.width());
        *last_tab = (current, rect.width());
        area(&ctx, "ui2_squad_tabs", rect, |ui| {
            // Nieprzezroczyste tło pod pasem: napisy stołu (`dial set`) nie prześwitują przez
            // szczeliny między zakładkami ani przez półprzezroczyste zakładki.
            let th = theme::of(ui);
            let band =
                Rect::from_min_size(rect.min, vec2(n * tab_w + gap * (n - 1.0), rect.height()))
                    .intersect(rect);
            let top = th.r.panel;
            ui.painter().rect_filled(
                band,
                egui::CornerRadius {
                    nw: top,
                    ne: top,
                    sw: 0,
                    se: 0,
                },
                th.col.app_bg,
            );
            tab_scroll(ui).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (pos, &id) in own.iter().enumerate() {
                        let Some(ship) = st.ship(id) else {
                            continue;
                        };
                        let sx = stats(ship);
                        let tokens = player_tokens(id, st, &game.names, Some(s));
                        let crits = ship.damage.iter().filter(|c| c.faceup).count() as u8;
                        let tab = ShipTab {
                            init: icewing_core::rules::initiative(st, id),
                            player: me.index() + 1,
                            name: &t::damaged_name(&ship.name, ship),
                            hull: sx.hull,
                            shield: sx.shields,
                            tokens: &icons(&tokens),
                            crits,
                            key: (!touch && pos < 8).then(|| pos as u8 + 1),
                            dial_set: (st.phase == Phase::Planning)
                                .then(|| st.dials.contains_key(&id)),
                            selected: current == Some(id),
                        };
                        let r = w::ship_tab(ui, Id::new(("ui2_tab", id)), tab, tab_w);
                        mark(ui, Target::Ship, r.rect);
                        if focus && current == Some(id) {
                            r.scroll_to_me(None);
                        }
                        let row = w::tab_rows(r.rect).tokens;
                        interact(ui, r, id, ship.owner, row, &tokens, crits);
                    }
                    for &row in &own_lost {
                        loss(ui, vec2(tab_w, w::SHIP_TAB_H), row);
                    }
                })
            });
        });
    }
    // Plakietki przeciwnika u góry.
    let opp = opponent_order(st, me);
    let opp_lost = lost_ships(st, me.opponent()).collect::<Vec<_>>();
    if !opp.is_empty() || !opp_lost.is_empty() {
        let th = theme::get();
        let rect = layout.opp_strip;
        let gap = th.sp.sm;
        let n = (opp.len() + opp_lost.len()) as f32;
        let btn = if touch { 0. } else { th.size.control_h + gap };
        let min = if touch { 132. } else { PLATE_MIN_W };
        let plate_w = ((rect.width() - btn - gap * (n - 1.0)) / n).clamp(min, PLATE_MAX_W);
        let total = if touch || !settings.layout.hide_opponent {
            btn + n * plate_w + (n - 1.0) * gap
        } else {
            btn
        };
        let r = Rect::from_min_size(
            pos2(rect.center().x - total.min(rect.width()) * 0.5, rect.min.y),
            vec2(total.min(rect.width()), rect.height()),
        );
        let mut toggle = false;
        area(&ctx, "ui2_opp_strip", r, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if !touch {
                    ui.vertical(|ui| {
                        ui.add_space(4.0);
                        let (glyph, tip) = if !settings.layout.hide_opponent {
                            (Glyph::ChevronUp, crate::text::HIDE_OPP_SQUAD)
                        } else {
                            (Glyph::ChevronDown, crate::text::SHOW_OPP_SQUAD)
                        };
                        toggle = w::icon_button(ui, glyph, tip).clicked();
                    });
                    if settings.layout.hide_opponent {
                        return;
                    }
                }
                ui.spacing_mut().scroll.floating_allocated_width = 0.;
                let scroll = if touch {
                    tab_scroll(ui)
                } else {
                    egui::ScrollArea::horizontal()
                };
                scroll.id_salt("opponent_strip_scroll").show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        for &id in &opp {
                            let Some(ship) = st.ship(id) else {
                                continue;
                            };
                            let sx = stats(ship);
                            let extra = if sx.force.1 > 0 {
                                Some((Stat::Force, sx.force.0, sx.force.1))
                            } else if sx.charges.1 > 0 {
                                Some((Stat::Charge, sx.charges.0, sx.charges.1))
                            } else {
                                None
                            };
                            let tokens = token_syms(id, st, &game.names);
                            let crits = ship.damage.iter().filter(|c| c.faceup).count() as u8;
                            let status = ShipStatus {
                                init: icewing_core::rules::initiative(st, id),
                                player: ship.owner.index() + 1,
                                name: &t::damaged_name(&ship.name, ship),
                                hull: sx.hull,
                                shield: sx.shields,
                                extra,
                                tokens: &icons(&tokens),
                                crits,
                                destroyed: icewing_core::rules::destroyed(ship),
                            };
                            let r = w::ship_status(ui, Id::new(("ui2_plate", id)), status, plate_w);
                            let row = w::status_rows(r.rect).tokens;
                            interact(ui, r, id, ship.owner, row, &tokens, crits);
                        }
                        for &row in &opp_lost {
                            loss(ui, vec2(plate_w, w::SHIP_STATUS_H), row);
                        }
                    })
                });
            });
        });
        if toggle {
            settings.layout.hide_opponent = !settings.layout.hide_opponent;
        }
    }
    if let Some(id) = pick {
        selection::select_ship(id, &mut select);
        open_pilot(controls);
    }
    // Najechanie = karta jak przy najechaniu na statek (dok kart UI.5, wyłącznik `Hover cards`).
    if let Some(key) = lost_click {
        cards.pinned_lost = (cards.pinned_lost != Some(key)).then_some(key);
    } else if cards
        .pinned_lost
        .is_some_and(|(game_id, id)| st.game_id != game_id || game.lost.get(id).is_none())
        || ctx.input(|i| i.pointer.any_click())
    {
        cards.pinned_lost = None;
    }
    if let Some(id) = hover.or(lost_hover) {
        cards.request_peek(id);
    }
    Ok(())
}

/// Także gdy użytkownik dotknął ponownie już wybranego statku.
pub(super) fn open_pilot(controls: Option<ResMut<crate::mobile::Controls>>) {
    if crate::mobile::touch_ui()
        && let Some(mut controls) = controls
        && !controls.combat
    {
        controls.page = crate::mobile::Page::Pilot;
    }
}

/// Obszar w stałym prostokącie (bez ramy: zakładki i plakietki malują się same).
fn area(ctx: &egui::Context, id: &str, rect: Rect, add: impl FnOnce(&mut egui::Ui)) {
    egui::Area::new(Id::new(id))
        .fixed_pos(rect.min)
        .constrain(false)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(rect));
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            add(ui);
        });
}

/// Obwódka wskazania (puls karty przy schowanym doku).
fn outline(ui: &egui::Ui, rect: Rect, color: egui::Color32) {
    ui.painter().rect_stroke(
        rect.expand(1.0),
        theme::get().panel_radius(),
        egui::Stroke::new(2.0, color),
        egui::StrokeKind::Outside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui2::layout::{self, LayoutFlags};

    #[test]
    fn lost_ship_tabs_accept_hover_and_click_on_both_strips() {
        for size in [
            vec2(TAB_MIN_W, w::SHIP_TAB_H),
            vec2(PLATE_MAX_W, w::SHIP_STATUS_H),
        ] {
            let ctx = egui::Context::default();
            theme::apply(&ctx, true, None);
            let frame = |events| {
                let mut hit = (Rect::NOTHING, false, false);
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..default()
                    },
                    |ui| {
                        let r = lost_tab(ui, size, (2, "Blue Squadron Escort", 4), true);
                        hit = (r.rect, r.hovered(), r.clicked());
                    },
                );
                output.textures_delta.clear();
                hit
            };
            let pos = frame(vec![]).0.center();
            assert!(frame(vec![egui::Event::PointerMoved(pos)]).1);
            let click = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![click(true)]);
            assert!(frame(vec![click(false)]).2);
        }
    }

    #[test]
    fn ship_controls_collapse_and_reopen_from_the_moving_bottom_strip() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let size = vec2(1280., 720.);
        let mut collapsed = false;
        for expected in [true, false] {
            let layout = layout::compute(
                size,
                LayoutFlags {
                    dock: true,
                    console: !collapsed,
                    ..default()
                },
            );
            let (_, toggle) = split_tabs(layout.squad_tabs);
            let mut frame = |events| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(layout.screen),
                        events,
                        ..default()
                    },
                    |_| console_toggle(&ctx, toggle, &mut collapsed),
                );
                output.textures_delta.clear();
            };
            let pos = toggle.center();
            let click = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![]);
            frame(vec![egui::Event::PointerMoved(pos)]);
            frame(vec![click(true)]);
            frame(vec![click(false)]);
            assert_eq!(collapsed, expected);
        }
    }

    #[test]
    fn eight_tabs_fit_with_cards_open_and_still_scroll_on_tiny_screens() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let frame = |width, events| {
            let mut last = Rect::NOTHING;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(width);
                    tab_scroll(ui).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = TAB_GAP;
                            for k in 1..=8 {
                                let tab = ShipTab {
                                    init: 1,
                                    player: 1,
                                    name: "Academy Pilot 5",
                                    hull: (3, 3),
                                    shield: (0, 0),
                                    tokens: &[(Sym::TokenFocus, 1), (Sym::TokenStress, 2)],
                                    crits: 0,
                                    key: Some(k),
                                    dial_set: Some(false),
                                    selected: k == 8,
                                };
                                last =
                                    w::ship_tab(ui, Id::new(("tab", k)), tab, tab_width(width, 8))
                                        .rect;
                            }
                        });
                    });
                },
            );
            output.textures_delta.clear();
            last
        };
        for width in [1920., 1280., 1024.] {
            let layout = layout::compute(
                vec2(width, 720.),
                LayoutFlags {
                    dock: true,
                    console: true,
                    ..Default::default()
                },
            );
            let (tabs, toggle) = split_tabs(layout.squad_tabs);
            assert!(layout.squad_tabs.contains_rect(toggle) && tabs.right() < toggle.left());
            let available = tabs.width();
            let last = frame(available, vec![]);
            assert!(last.right() <= available, "screen {width}: {last:?}");
        }
        let initial = frame(350., vec![egui::Event::PointerMoved(pos2(20., 15.))]);
        let _ = frame(
            350.,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -80.),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(frame(350., vec![]).left() < initial.left());
    }
}
