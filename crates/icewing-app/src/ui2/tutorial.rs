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
            if game.practice {
                inbox.0.push(GameCmd::Leave);
            }
            inbox.0.push(GameCmd::Practice);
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

pub(super) fn coach(
    mut contexts: EguiContexts,
    game: Res<Game>,
    selected: Res<Selected>,
    console: Res<ConsoleState>,
    layout: Res<layout::Layout>,
    mut overlays: ResMut<Overlays>,
    mut progress: Local<Progress>,
) -> Result {
    if !game.practice {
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
    let hint = progress.guide(s, *selected, &console, &marks);
    if let Some(rect) = hint.target.and_then(|t| marks.get(t)) {
        outline(ctx, rect);
    }
    if panel(ctx, &layout, hint) {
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
    let mut room = layout.screen;
    room.min.x = layout.center.left() + PANEL_W;
    room.max.x = layout.card_dock.left();
    if room.width() >= layout::DOCK_W {
        room
    } else {
        layout.screen
    }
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
