//! Kolejka inicjatywy (D3, krok UI.3): panel boczny z listą z `rules::queue`; wiersz 28 px
//! z inicjatywą w kolorze gracza, nazwą i znakiem stanu (odhaczony, na ruchu, czeka); klik =
//! wybór statku. Zwinięta (przyciskiem albo przy oknie węższym niż 1280 punktów) pokazuje same
//! plakietki inicjatywy. Logika przeniesiona z dawnego `queue.rs::queue_panel` (otoczki na stole
//! zostają tam).
//!
//! Kolejka tylko pokazuje: żadnych okien "twoja kolej" ani automatycznego wyboru statku.

use bevy::prelude::*;
use bevy_egui::egui::{self, Id, Rect, RichText, Stroke, StrokeKind, Ui, vec2};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};
use icewing_core::geometry::ObjectId;
use icewing_core::rules::{self, QueueItem};
use icewing_core::state::{GameState, Phase};

use super::UiPanels;

use super::icons::Sym;
use super::layout::{Layout, LayoutState};
use super::selection::Selected;
use super::theme::{self, Theme};
use super::widgets::{self as w, Glyph, RowState};

use crate::game::Game;
use crate::ship_moves;
use crate::table::SelectGameShip;
use crate::text as t;

/// Odstęp między wierszami (px).
const ROW_GAP: f32 = 2.0;
/// Wysokość nagłówka panelu z przyciskiem zwijania (px).
const HEADER_H: f32 = 28.0;

fn setup_progress(ui: &mut Ui, th: &Theme, s: &icewing_net::Session, note: &str) {
    let st = s.manual().map_or_else(|| s.state(), |d| &d.preview);
    let squads = st.players.iter().filter(|p| p.squad.is_some()).count()
        + usize::from(s.pending_squad().is_some() && st.player(s.me()).squad.is_none());
    let placed = st
        .obstacles
        .tokens
        .iter()
        .filter(|o| o.pose.is_some())
        .count();
    let deployed = st
        .ships
        .keys()
        .filter(|&&id| rules::deployment::placed(st, id))
        .count();
    for (name, count, total) in [
        ("Squads", squads, 2),
        ("Obstacles on table", placed, 6),
        ("Ships deployed", deployed, st.ships.len()),
    ] {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(name)
                    .font(th.small())
                    .color(th.col.text_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let color = if total > 0 && count == total {
                    th.col.success
                } else {
                    th.col.text
                };
                let text = if total == 0 {
                    "–".to_owned()
                } else {
                    format!("{count} / {total}")
                };
                ui.label(RichText::new(text).font(th.small()).color(color));
            });
        });
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.), egui::Sense::hover());
        ui.painter().rect_filled(bar, 2., th.col.border);
        let progress = super::anim::tween(
            ui.ctx(),
            ui.id().with(("setup-progress", name)),
            count.min(total) as f32 / total.max(1) as f32,
            th.dur.normal,
        );
        if progress > 0. {
            let width = bar.width() * progress;
            let color = if count == total {
                th.col.success
            } else {
                th.col.accent
            };
            ui.painter().rect_filled(
                Rect::from_min_size(bar.min, vec2(width, bar.height())),
                2.,
                color,
            );
        }
        ui.add_space(th.sp.xs);
    }
    ui.add(
        egui::Label::new(
            RichText::new(note)
                .font(th.small())
                .color(th.col.text_muted),
        )
        .wrap(),
    );
}

pub struct QueuePanelPlugin;

impl Plugin for QueuePanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<QueueContent>()
            .add_systems(EguiPrimaryContextPass, queue_panel.in_set(UiPanels));
    }
}

#[derive(Resource)]
pub(super) struct QueueContent {
    items: Vec<QueueItem>,
    setup: bool,
    header: bool,
    list_max: f32,
    rect: Rect,
}

impl Default for QueueContent {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            setup: false,
            header: false,
            list_max: 0.,
            rect: Rect::NOTHING,
        }
    }
}

/// Etykiety statków mogą zajmować wolne miejsce pod krótką kolejką.
/// Liczymy listę raz, przed rysowaniem zarówno panelu, jak i etykiet.
pub(super) fn fit_queue(world: &mut World, layout: &mut Layout) {
    if !layout.queue.is_positive() {
        return;
    }
    let Some(s) = world.resource::<Game>().session.as_ref() else {
        return;
    };
    let st = s.manual().map_or_else(|| s.state(), |d| &d.preview);
    let items = rules::live_queue(st);
    let th = theme::get();
    let region = layout.queue;
    let collapsed = layout.queue_collapsed;
    let touch = crate::mobile::touch_ui();
    let pad = th.sp.sm;
    let step = th.size.row_h + ROW_GAP;
    let setup =
        st.phase == Phase::Setup && s.campaign().is_none() && s.is_live_game() && items.is_empty();
    let body_h = if setup && !collapsed {
        140.
    } else if items.is_empty() {
        if collapsed { 0.0 } else { 36.0 }
    } else {
        items.len() as f32 * step - ROW_GAP
    };
    // Grubość obu obramowań i odstęp pod nagłówkiem zajmują część panelu.
    // Dolna nawigacja zamyka ekran statków. W niskim oknie zachowaj miejsce na wiersze.
    let header = !touch || region.height() >= 180.;
    let chrome = 2.0 * (pad + th.size.border)
        + if header {
            HEADER_H.max(th.size.control_h) + th.sp.xs + ROW_GAP
        } else {
            0.
        };
    let want = chrome + body_h;
    let rect = Rect::from_min_size(region.min, vec2(region.width(), want.min(region.height())));
    let list_max = (rect.height() - chrome).max(0.0);
    if !touch {
        layout.queue = rect;
    }
    *world.resource_mut::<QueueContent>() = QueueContent {
        items,
        setup,
        header,
        list_max,
        rect,
    };
}

/// Stan pozycji kolejki do wiersza.
pub fn row_state(q: &QueueItem) -> RowState {
    if q.done {
        RowState::Done
    } else if q.current {
        RowState::Current
    } else {
        RowState::Waiting
    }
}

/// Opis stanu pozycji kolejki (po najechaniu).
pub fn item_hint(phase: Phase, q: &QueueItem) -> &'static str {
    match (phase, q.done) {
        (Phase::Setup, true) => "Locked",
        (Phase::Setup, false) if q.current => "Ready to place or adjust",
        (Phase::Planning, true) => t::QUEUE_DONE_PLANNING,
        (Phase::Planning, false) => t::QUEUE_CURRENT_PLANNING,
        (Phase::Activation, true) => t::QUEUE_DONE_ACTIVATION,
        (_, true) => t::QUEUE_DONE_ENGAGEMENT,
        (_, false) if q.current => t::QUEUE_CURRENT,
        _ => "",
    }
}

/// Przesunięcie listy, przy którym wiersz `index` jest cały widoczny, a przesunięcie zmienia
/// się najmniej (`view` = wysokość widocznej części listy, `step` = wiersz z odstępem).
pub fn scroll_to_row(offset: f32, index: usize, view: f32, row_h: f32, step: f32) -> f32 {
    let top = index as f32 * step;
    let bottom = top + row_h;
    if top < offset {
        top
    } else if bottom > offset + view {
        (bottom - view).max(0.0)
    } else {
        offset
    }
}

/// Pamięć panelu między klatkami.
#[derive(Default)]
struct Memo {
    /// Faza, runda i pierwszy bieżący statek, do którego lista ostatnio się przewinęła.
    scrolled_to: Option<(Phase, u16, Option<ObjectId>)>,
    /// Przesunięcie listy z poprzedniej klatki (px).
    offset: f32,
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn queue_panel(
    mut contexts: EguiContexts,
    game: Res<Game>,
    layout: Res<Layout>,
    content: Res<QueueContent>,
    controls: Option<ResMut<crate::mobile::Controls>>,
    selected: Res<Selected>,
    mut lstate: ResMut<LayoutState>,
    mut settings: ResMut<crate::data_update::AppSettings>,
    mut select: ResMut<SelectGameShip>,
    mut memo: Local<Memo>,
) -> Result {
    let Some(s) = game.session.as_ref() else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let st = s.manual().map_or_else(|| s.state(), |d| &d.preview);
    if !layout.queue.is_positive() {
        return Ok(());
    }
    let items = &content.items;
    let first_current = items.iter().position(|q| q.current);
    // Przewinięcie do bieżących statków tylko przy zmianie fazy albo kroku kolejki, żeby nie
    // walczyć z ręcznym przewijaniem.
    let key = Some((st.phase, st.round, first_current.map(|i| items[i].ship)));
    let scroll_row = (key != memo.scrolled_to).then_some(first_current).flatten();
    memo.scrolled_to = key;

    let collapsed = layout.queue_collapsed;
    let right = layout.queue.center().x > layout.screen.center().x;
    let pad = th.sp.sm;
    let step = th.size.row_h + ROW_GAP;
    let QueueContent {
        setup,
        header,
        list_max,
        rect,
        ..
    } = *content;
    let sel = selected.ship();
    let mut pick = None;
    let mut toggle = false;
    w::panel_at(
        &ctx,
        Id::new("ui2_queue"),
        rect,
        w::panel_frame(th).inner_margin(egui::Margin::same(pad as i8)),
        |ui| {
            ui.spacing_mut().item_spacing = vec2(th.sp.xs, ROW_GAP);
            // Nagłówek: nazwa i zwijanie (zwinięta: sam przycisk rozwijania).
            if header {
                ui.horizontal(|ui| {
                    ui.set_height(HEADER_H);
                    if collapsed {
                        let r = w::icon_button(
                            ui,
                            if right {
                                Glyph::ChevronLeft
                            } else {
                                Glyph::ChevronRight
                            },
                            t::EXPAND,
                        );
                        toggle |= r.clicked();
                    } else {
                        ui.add_space(th.sp.xs);
                        ui.label(w::caption_text(
                            ui,
                            if st.phase == Phase::Setup {
                                "Setup"
                            } else {
                                t::QUEUE_TITLE
                            },
                        ));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let r = w::icon_button(
                                ui,
                                if right {
                                    Glyph::ChevronRight
                                } else {
                                    Glyph::ChevronLeft
                                },
                                t::COLLAPSE,
                            );
                            toggle |= r.clicked();
                        });
                    }
                });
                ui.add_space(th.sp.xs);
            }
            if items.is_empty() {
                if setup && !collapsed {
                    let step = super::obstacles::Setup::current(s);
                    let note = step.status(s.me(), &game.names);
                    egui::ScrollArea::vertical()
                        .min_scrolled_height(0.)
                        .max_height(list_max)
                        .show(ui, |ui| {
                            setup_progress(
                                ui,
                                th,
                                s,
                                note.as_deref().unwrap_or(t::QUEUE_EMPTY_SETUP),
                            );
                        });
                } else if !collapsed {
                    let note = match st.phase {
                        Phase::Setup => t::QUEUE_EMPTY_SETUP,
                        Phase::System => t::QUEUE_EMPTY_SYSTEM,
                        Phase::End => t::QUEUE_EMPTY_END,
                        _ => t::QUEUE_NO_SHIPS,
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(note)
                                .font(th.small())
                                .color(th.col.text_faint),
                        )
                        .wrap(),
                    );
                }
                return;
            }
            let mut area = egui::ScrollArea::vertical()
                .id_salt("ui2_queue_list")
                .min_scrolled_height(list_max)
                .max_height(list_max)
                .auto_shrink([false, true]);
            if let Some(i) = scroll_row {
                area = area.vertical_scroll_offset(scroll_to_row(
                    memo.offset,
                    i,
                    list_max,
                    th.size.row_h,
                    step,
                ));
            }
            let list = area.show(ui, |ui| {
                for q in items {
                    let resp = if collapsed {
                        mini_row(ui, th, q)
                    } else {
                        let name = st
                            .ship(q.ship)
                            .map(|s| s.name.as_str())
                            .or_else(|| st.devices.remote(q.ship).map(|d| d.kind.name()))
                            .unwrap_or_default();
                        w::queue_row(
                            ui,
                            Id::new(("ui2_queue_row", q.ship)),
                            q.initiative,
                            q.owner.index() + 1,
                            name,
                            row_state(q),
                            row_maneuver(th, st, q.ship, s),
                        )
                    };
                    if sel == Some(q.ship) {
                        ui.painter().rect_stroke(
                            resp.rect,
                            th.control_radius(),
                            Stroke::new(1.5, th.col.accent),
                            StrokeKind::Inside,
                        );
                    }
                    let resp = resp
                        .on_hover_text(row_tip(st, q, game.names.get(q.owner)))
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() && st.ship(q.ship).is_some() {
                        pick = Some(q.ship);
                    }
                }
            });
            memo.offset = list.state.offset.y;
        },
    );
    if toggle && crate::mobile::touch_ui() {
        lstate.touch_hide_queue = true;
    } else if toggle {
        use crate::data_update::QueueMode;
        settings.layout.queue = if collapsed {
            QueueMode::Full
        } else {
            QueueMode::Compact
        };
    }
    if let Some(id) = pick {
        select.0 = Some(id);
        super::squad::open_pilot(controls);
    }
    Ok(())
}

/// Własny lub odsłonięty manewr statku do wiersza (UI.7): symbol, prędkość, kolor trudności z tarczy
/// statku (bez danych tarczy: kolor tekstu).
fn row_maneuver(
    th: &Theme,
    st: &GameState,
    ship: ObjectId,
    s: &icewing_net::Session,
) -> Option<w::RowManeuver> {
    let m = st
        .dials
        .get(&ship)?
        .revealed
        .or_else(|| super::console::private_maneuver(s, st, ship))?;
    let color = ship_moves::dial_entries(st, ship)
        .and_then(|e| e.into_iter().find(|(x, _)| *x == m))
        .map_or(th.col.text, |(_, d)| th.difficulty(d));
    Some(w::RowManeuver {
        sym: Sym::maneuver(&m),
        speed: m.speed,
        color,
    })
}

fn row_tip(st: &GameState, q: &QueueItem, name: &str) -> String {
    t::queue_row_tip(st, q.ship, name, q.initiative, item_hint(st.phase, q))
}

/// Wiersz zwiniętej kolejki: sama plakietka inicjatywy, bieżący z paskiem akcentu.
fn mini_row(ui: &mut Ui, th: &Theme, q: &QueueItem) -> egui::Response {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, th.size.row_h), egui::Sense::hover());
    let resp = ui.interact(
        rect,
        Id::new(("ui2_queue_mini", q.ship)),
        egui::Sense::click(),
    );
    let p = ui.painter();
    let state = row_state(q);
    if state == RowState::Current {
        p.rect_filled(rect, th.control_radius(), th.col.accent_soft);
        p.rect_filled(
            Rect::from_min_size(rect.min + vec2(0.0, 4.0), vec2(3.0, rect.height() - 8.0)),
            1.5,
            th.col.accent,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, th.control_radius(), th.col.hover);
    }
    let badge = Rect::from_center_size(rect.center(), egui::Vec2::splat(20.0));
    w::paint_init_badge(
        p,
        badge,
        q.initiative,
        q.owner.index() + 1,
        state == RowState::Done,
    );
    resp
}

#[cfg(test)]
mod tests {
    use icewing_core::state::PlayerId;

    use super::*;

    fn item(done: bool, current: bool) -> QueueItem {
        QueueItem {
            ship: 1,
            owner: PlayerId::Host,
            initiative: 3,
            done,
            current,
        }
    }

    #[test]
    fn scroll_to_row_moves_the_least() {
        let (row, step) = (28.0, 30.0);
        // Widoczny: bez zmiany.
        assert_eq!(scroll_to_row(0.0, 2, 100.0, row, step), 0.0);
        // Pierwszy wiersz przycięty o kilka pikseli: do zera.
        assert_eq!(scroll_to_row(4.0, 0, 100.0, row, step), 0.0);
        // Wiersz pod widokiem: dół wiersza na dole widoku.
        assert_eq!(
            scroll_to_row(0.0, 8, 100.0, row, step),
            8.0 * step + row - 100.0
        );
        // Wiersz nad widokiem: góra wiersza na górze widoku.
        assert_eq!(scroll_to_row(5.0 * step, 1, 100.0, row, step), step);
    }

    #[test]
    fn row_state_and_hint() {
        assert_eq!(row_state(&item(true, false)), RowState::Done);
        assert_eq!(row_state(&item(false, true)), RowState::Current);
        assert_eq!(row_state(&item(false, false)), RowState::Waiting);
        assert_eq!(
            item_hint(Phase::Planning, &item(false, true)),
            t::QUEUE_CURRENT_PLANNING
        );
        assert_eq!(
            item_hint(Phase::Activation, &item(true, false)),
            t::QUEUE_DONE_ACTIVATION
        );
        assert_eq!(
            item_hint(Phase::Engagement, &item(false, true)),
            t::QUEUE_CURRENT
        );
        assert_eq!(item_hint(Phase::Engagement, &item(false, false)), "");
    }
}
