//! Propozycja przy pierwszym uruchomieniu i podpowiedzi tylko w lokalnej partii
//! szkoleniowej. Wszystkie ruchy wykonuje gracz zwykłymi kontrolkami stołu.
mod lessons;
#[cfg(test)]
mod tests;

use bevy::prelude::*;
use bevy_egui::EguiContexts;
use bevy_egui::egui::{self, Align, Id, Key, Layout, Rect, RichText, Ui, pos2, vec2};

use super::game_menu::{Overlays, modal, raise};
use super::widgets::{self as w, Glyph, Kind, button};
use super::{console::ConsoleState, layout, selection::Selected, theme};
use crate::camera::OrbitCamera;
use crate::data_update::AppSettings;
use crate::game::{Game, GameCmd, GameInbox, TOAST_SECONDS, Toast};
use crate::mobile::{Controls, touch_ui};
use crate::practice_window::{self, Standalone};
use lessons::{Hint, Progress};

/// Żądanie otwarcia/wyjścia żyje tylko do obsługi przez `window`. W trakcie
/// ćwiczenia sterowanie, w tym skróty klawiaturowe, działa jak w zwykłej sesji.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum Tutorial {
    #[default]
    Closed,
    Welcome,
    Start,
    Exit,
}

/// Zanim pojawi się inna partia, usuń zaznaczenie i uzbrojone narzędzia.
/// Numery statków mogą się powtórzyć nawet po restarcie ćwiczenia.
#[allow(clippy::too_many_arguments)]
pub(super) fn switch_table(
    game: Res<Game>,
    mut last: Local<Option<icewing_core::GameId>>,
    mut previous_camera: Local<Option<OrbitCamera>>,
    mut cameras: Query<&mut OrbitCamera>,
    mut selection: ResMut<crate::table::Selection>,
    mut request: ResMut<crate::table::SelectGameShip>,
    mut console: ResMut<ConsoleState>,
    mut cards: ResMut<super::card_dock::CardsUi>,
    mut measure: ResMut<crate::measure::Measure>,
    mut toasts: ResMut<super::toasts::ToastFeed>,
) {
    let active = game
        .session
        .as_ref()
        .filter(|_| game.practice)
        .map(|s| s.state().game_id);
    if *last == active {
        return;
    }
    *last = active;
    selection.0 = None;
    request.0 = None;
    *console = default();
    *cards = default();
    *measure = default();
    toasts.items.clear();
    if let Ok(mut camera) = cameras.single_mut() {
        if active.is_some() {
            previous_camera.get_or_insert(*camera);
            *camera = default();
        } else if let Some(previous) = previous_camera.take() {
            *camera = previous;
        }
    }
}

impl Tutorial {
    pub fn is_open(&self) -> bool {
        *self != Self::Closed
    }

    pub fn offer(&mut self, settings: &AppSettings) {
        if !settings.seen_help && !self.is_open() {
            *self = Self::Welcome;
        }
    }

    fn ask(&mut self, ctx: &egui::Context) {
        if *self == Self::Welcome
            && let Some(start) = welcome(ctx)
        {
            *self = if start { Self::Start } else { Self::Closed };
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn window(
    mut contexts: EguiContexts,
    mut overlays: ResMut<Overlays>,
    mut settings: ResMut<AppSettings>,
    mut game: ResMut<Game>,
    mut inbox: ResMut<GameInbox>,
    pack: Res<crate::pack::Pack>,
    standalone: Res<Standalone>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    if !overlays.tutorial.is_open() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    if !theme::fonts_ready(ctx) {
        return Ok(());
    }
    overlays.tutorial.ask(ctx);
    if overlays.tutorial == Tutorial::Welcome {
        return Ok(());
    }
    if !standalone.0 && !settings.seen_help {
        settings.seen_help = true;
    }
    match std::mem::take(&mut overlays.tutorial) {
        Tutorial::Start if game.session.is_some() && !game.practice => {
            if let Err(text) = practice_window::launch(&pack) {
                game.toasts.push(Toast {
                    text,
                    left: TOAST_SECONDS,
                });
            }
        }
        Tutorial::Start => {
            let mut selected = None;
            let response = modal(Id::new("practice_lessons"), None).show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 56.).clamp(170., 412.));
                ui.heading("Choose a lesson");
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 140.).max(60.))
                    .show(ui, |ui| {
                        for lesson in crate::game::practice::Lesson::ALL {
                            if ui
                                .add_sized(
                                    [ui.available_width(), 42.],
                                    egui::Button::new(lesson.title()).wrap(),
                                )
                                .clicked()
                            {
                                selected = Some(lesson);
                            }
                        }
                    });
                ui.button("Cancel").clicked()
            });
            raise(ctx, Id::new("practice_lessons"));
            if let Some(lesson) = selected {
                if game.practice {
                    inbox.0.push(GameCmd::Leave);
                }
                inbox.0.push(GameCmd::Practice(lesson));
            } else if !response.inner && !response.should_close() {
                overlays.tutorial = Tutorial::Start;
            } else if standalone.0 && !game.practice {
                practice_window::finish(&mut exit);
            }
        }
        Tutorial::Exit if standalone.0 => practice_window::finish(&mut exit),
        Tutorial::Exit if game.practice => inbox.0.push(GameCmd::Leave),
        _ => {}
    }
    Ok(())
}

fn welcome(ctx: &egui::Context) -> Option<bool> {
    let id = Id::new("tutorial_welcome");
    let th = theme::get();
    let response = modal(id, None).show(ctx, |ui| {
        if touch_ui() {
            let width = (ctx.content_rect().width() - 48.).clamp(210., 436.);
            ui.set_width(width);
            ui.label(RichText::new("Welcome to ICE-Wing").font(th.font_strong(20.)).color(th.col.shield));
            let height = (ctx.content_rect().height() - 162.).max(60.);
            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                ui.label(RichText::new("Try a practice round?").font(th.heading()));
                ui.label("Fly Luke’s X-wing, tap cards and roll dice against a bot. You can leave at any time. Practice games aren’t saved.");
                w::muted(ui, "You can also open Tutorial from either menu.");
            });
            let mut answer = None;
            ui.horizontal(|ui| {
                let half = (width - ui.spacing().item_spacing.x) * 0.5;
                for (start, title) in [(true, "Start tutorial"), (false, "Play now")] {
                    let kind = if start { Kind::Primary } else { Kind::Secondary };
                    if ui.add(button(kind, title).min_width(half)).clicked() {
                        answer = Some(start);
                    }
                }
            });
            return answer;
        }
        let width = (ctx.content_rect().width() - 64.).clamp(210., 436.);
        ui.set_width(width);
        ui.add_space(th.sp.sm);
        ui.horizontal(|ui| {
            let (_, rect) = ui.allocate_space(vec2(32., 32.));
            w::paint_glyph(ui.painter(), rect, Glyph::Book, th.col.shield);
            ui.label(RichText::new("Welcome to ICE-Wing").font(th.font_strong(23.)));
        });
        ui.add_space(th.sp.md);
        ui.label(RichText::new("Try a practice round?").font(th.heading()));
        let intro = "Fly Luke’s X-wing, click cards to use their abilities and roll dice against a bot. You can leave at any time. Practice games aren’t saved.";
        ui.label(RichText::new(intro).font(th.font(15.)).color(th.col.text_muted));
        ui.add_space(th.sp.lg);
        let mut answer = None;
        ui.horizontal_wrapped(|ui| {
            let w = if width < 336. { width } else { (width - ui.spacing().item_spacing.x) * 0.5 };
            if ui.add(button(Kind::Primary, "Start tutorial").min_width(w)).clicked() {
                answer = Some(true);
            }
            if ui.add(button(Kind::Secondary, "Play now").min_width(w)).clicked() {
                answer = Some(false);
            }
        });
        ui.add_space(th.sp.sm);
        w::muted(ui, "We’ll only ask once. You can open Tutorial from either menu.");
        answer
    });
    raise(ctx, id);
    // Kliknięcie obok nie jest wyborem.
    response.inner.or_else(|| {
        (response.is_top_modal
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)))
        .then_some(false)
    })
}

/// Położenie elementu pochodzi z bieżącego przebiegu układu egui, razem
/// z przycięciem obszarów przewijania. Ramka nie jest obszarem kliknięcia.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Target {
    Ship,
    Card,
    Upgrade(u8),
    CardHandle,
    Read,
    Expand,
    Fly,
    AttackTab,
    Tokens,
    Straight,
    NextPhase,
    Clock,
    Reveal,
    Execute,
    Focus,
    Skip,
    Attack,
    Defender,
    Pass,
    Roll,
    Done,
    Damage,
}

#[derive(Default, Clone)]
struct Marks(Vec<(Target, Rect)>);

impl Marks {
    fn get(&self, what: Target) -> Option<Rect> {
        self.0
            .iter()
            .find(|(target, _)| *target == what)
            .map(|row| row.1)
    }
}

pub(super) fn mark(ui: &Ui, target: Target, rect: Rect) {
    let visible = rect.intersect(ui.clip_rect());
    if ui.is_visible() && visible.is_positive() {
        record(ui.ctx(), target, visible);
    }
}

pub(super) fn record(ctx: &egui::Context, target: Target, rect: Rect) {
    let id = Id::new("practice_targets");
    ctx.data_mut(|d| {
        if d.get_temp::<bool>(id) == Some(true) {
            d.get_temp_mut_or_default::<Marks>(id)
                .0
                .push((target, rect));
        }
    });
}

pub(super) fn begin(mut contexts: EguiContexts, game: Res<Game>) -> Result {
    let id = Id::new("practice_targets");
    contexts.ctx_mut()?.data_mut(|d| {
        d.insert_temp(id, game.practice);
        d.remove::<Marks>(id);
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn coach(
    mut contexts: EguiContexts,
    settings: Res<AppSettings>,
    game: Res<Game>,
    selected: Res<Selected>,
    console: Res<ConsoleState>,
    layout: Res<layout::Layout>,
    controls: Res<Controls>,
    mut overlays: ResMut<Overlays>,
    mut progress: Local<Progress>,
) -> Result {
    if !game.practice || game.choosing_support() {
        *progress = Progress::default();
        return Ok(());
    }
    let Some(s) = &game.session else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    if !theme::fonts_ready(ctx)
        || overlays.menu
        || overlays.help
        || overlays.report
        || overlays.settings
        || overlays.mission
        || overlays.obstacles
    {
        return Ok(());
    }
    let marks = ctx
        .data_mut(|d| d.remove_temp::<Marks>(Id::new("practice_targets")))
        .unwrap_or_default();
    let page = touch_ui().then_some(controls.page);
    let hint = progress.guide(
        s,
        *selected,
        &console,
        &marks,
        page,
        settings.zoom_cards_on_hover,
    );
    let target = hint.target.and_then(|t| marks.get(t));
    if let Some(rect) = target
        && !progress.hidden
    {
        outline(ctx, rect);
    }
    let quit = if touch_ui() {
        touch_panel(ctx, hint, target, &mut progress.hidden)
    } else {
        panel(ctx, &layout, hint)
    };
    if quit {
        overlays.tutorial = Tutorial::Exit;
    }
    Ok(())
}

fn outline(ctx: &egui::Context, rect: Rect) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::new("tutorial_outline"),
    ));
    let color = theme::get().col.shield;
    let r = rect.expand(3.).intersect(ctx.content_rect().shrink(2.));
    painter.rect_stroke(
        r,
        6.,
        egui::Stroke::new(5., egui::Color32::from_black_alpha(185)),
        egui::StrokeKind::Middle,
    );
    painter.rect_stroke(
        r,
        6.,
        egui::Stroke::new(2.5, color),
        egui::StrokeKind::Middle,
    );
    // Mały znacznik ułatwia znalezienie nawet pojedynczej komórki tarczy.
    let side = if r.left() > 25. { -1. } else { 1. };
    let tip = pos2(
        if side < 0. {
            r.left() - 6.
        } else {
            r.right() + 6.
        },
        r.center().y,
    );
    painter.add(egui::Shape::convex_polygon(
        vec![tip, tip + vec2(side * 10., -7.), tip + vec2(side * 10., 7.)],
        color,
        egui::Stroke::new(1., theme::get().col.app_bg),
    ));
}

pub(super) const PANEL_W: f32 = 284.;

/// Na małym ekranie powiększenie karty może zasłonić końcówki wierszy
/// wskazówki. Mieść je między panelem a dokiem, póki karta pozostaje czytelna.
pub(super) fn zoom_area(layout: &layout::Layout) -> Rect {
    if touch_ui() {
        return layout.screen;
    }
    let mut room = layout.screen;
    room.min.x = layout.center.left() + PANEL_W;
    room.max.x = layout.center.right();
    if room.width() >= layout::DOCK_W {
        room
    } else {
        layout.screen
    }
}

// Fit between the two persistent bars. Prefer a corner clear of the current
// target. A collapsed coach never opens on its own when a lesson changes.
fn touch_rect(screen: Rect, target: Option<Rect>, hidden: bool) -> Rect {
    let room = screen.shrink2(vec2(6., 54.));
    let size = if hidden {
        vec2(44., 44.)
    } else {
        vec2(
            room.width().min(348.),
            (room.height() * 0.66).clamp(130., 194.),
        )
    };
    let corners = [
        room.left_top(),
        room.right_top() - vec2(size.x, 0.),
        room.left_bottom() - vec2(0., size.y),
        room.right_bottom() - size,
    ];
    let rects = corners.map(|pos| Rect::from_min_size(pos, size));
    rects
        .into_iter()
        .find(|r| target.is_none_or(|t| !r.intersects(t.expand(5.))))
        .unwrap_or(rects[0])
}

fn touch_panel(ctx: &egui::Context, hint: Hint, target: Option<Rect>, hidden: &mut bool) -> bool {
    let th = theme::get();
    let rect = touch_rect(ctx.content_rect(), target, *hidden);
    let mut quit = false;
    egui::Area::new(Id::new(("touch_tutorial", *hidden)))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            if *hidden {
                if ui
                    .add(
                        button(Kind::Secondary, "")
                            .glyph(Glyph::Book)
                            .min_width(44.),
                    )
                    .clicked()
                {
                    *hidden = false;
                }
                return;
            }
            let frame = w::panel_frame(th)
                .inner_margin(egui::Margin::same(7))
                .stroke(egui::Stroke::new(1., th.col.shield));
            let inner = rect.size() - frame.total_margin().sum();
            frame.show(ui, |ui| {
                ui.set_width(inner.x);
                ui.spacing_mut().item_spacing.y = 3.;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(hint.stage)
                            .font(th.small_strong())
                            .color(th.col.shield),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (kind, title) = if hint.finished() {
                            (Kind::Primary, "Finish")
                        } else {
                            (Kind::Secondary, "Exit")
                        };
                        quit = ui.add(button(kind, title).small().min_width(54.)).clicked();
                        if ui
                            .add(button(Kind::Ghost, "Hide").small().min_width(54.))
                            .clicked()
                        {
                            *hidden = true;
                        }
                    });
                });
                let (_, track) = ui.allocate_space(vec2(inner.x, 3.));
                ui.painter().rect_filled(track, 2., th.col.border);
                let mut filled = track;
                filled.set_width(inner.x * hint.progress);
                ui.painter().rect_filled(filled, 2., th.col.shield);
                let height = (inner.y - 52.).max(40.);
                egui::ScrollArea::vertical()
                    .id_salt(hint.title)
                    .auto_shrink([false, true])
                    .min_scrolled_height(height)
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(hint.title.replace("Click", "Tap"))
                                .font(th.font_strong(16.)),
                        );
                        let body = hint.body.replace("Click", "Tap").replace("click", "tap");
                        ui.label(RichText::new(body).font(th.body()).color(th.col.text_muted));
                    });
            });
        });
    quit
}

fn panel(ctx: &egui::Context, layout: &layout::Layout, hint: Hint) -> bool {
    let th = theme::get();
    let mut quit = false;
    let id = Id::new("tutorial_coach");
    egui::Area::new(id)
        .fixed_pos(layout.center.min)
        .order(egui::Order::Foreground)
        .movable(false)
        .show(ctx, |ui| {
            let frame = w::panel_frame(th)
                .inner_margin(egui::Margin::same(12))
                .stroke(egui::Stroke::new(1., th.col.shield));
            let width = PANEL_W - frame.total_margin().sum().x;
            frame.show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = th.sp.xs;
                ui.horizontal(|ui| {
                    let (_, rect) = ui.allocate_space(vec2(18., 18.));
                    w::paint_glyph(ui.painter(), rect, Glyph::Book, th.col.shield);
                    ui.label(
                        RichText::new(hint.stage)
                            .font(th.small_strong())
                            .color(th.col.shield),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        quit = ui
                            .add(button(Kind::Ghost, "Exit tutorial").small())
                            .clicked();
                    });
                });
                let (_, track) = ui.allocate_space(vec2(width, 3.));
                ui.painter().rect_filled(track, 2., th.col.border);
                let mut filled = track;
                filled.set_width(width * hint.progress);
                ui.painter().rect_filled(filled, 2., th.col.shield);
                ui.add_space(th.sp.xs);
                ui.label(RichText::new(hint.title).font(th.font_strong(18.)));
                ui.label(
                    RichText::new(hint.body)
                        .font(th.font(15.))
                        .color(th.col.text_muted),
                );
                if hint.finished() {
                    ui.add_space(th.sp.xs);
                    quit |= ui
                        .add(button(Kind::Primary, "Finish tutorial").min_width(width))
                        .clicked();
                }
            });
        });
    quit
}
