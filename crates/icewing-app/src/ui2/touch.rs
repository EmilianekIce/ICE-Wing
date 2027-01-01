//! The table stays visible when the player switches between local panels.
//! No turn handling here. The ordinary console still owns all game decisions.
use super::{
    console,
    hotkeys::{UiCmd, UiCmds},
    layout::Layout,
    theme,
    tutorial::{Target, mark},
    widgets as w,
};
use crate::{
    game::Game,
    measure::{Measure, Tool},
    mobile::{Controls, Page},
};
use bevy::prelude::*;
use bevy_egui::egui::{self, Id, Pos2, Rect, pos2, vec2};

pub(super) const BAR: f32 = 48.;

fn navigation(size: egui::Vec2) -> Rect {
    Rect::from_min_size(pos2(0., size.y - BAR), vec2(size.x, BAR))
}

fn layout(size: egui::Vec2, page: Page, expanded: bool) -> Layout {
    let (w, h) = (size.x, size.y);
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let status = if h >= 550. && w < 850. { 24. } else { 0. };
    let top_bar = Rect::from_min_size(Pos2::ZERO, vec2(w, BAR + status));
    let body = Rect::from_min_max(pos2(4., top_bar.bottom() + 4.), pos2(w - 4., h - BAR - 4.));
    let empty = Rect::from_min_size(body.min, egui::Vec2::ZERO);
    let mut l = Layout {
        screen,
        top_bar,
        touch_nav: navigation(size),
        touch_overlay: empty,
        center: body,
        queue_collapsed: false,
        dice: empty,
        journal: empty,
        queue: empty,
        opp_strip: empty,
        squad_tabs: empty,
        console: empty,
        console_slot: empty,
        card_dock: empty,
        toasts: empty,
    };
    let wide = w >= 600. && w > h;
    let expand = expanded && matches!(page, Page::Pilot | Page::Cards);
    let mut sheet = body;
    if wide {
        sheet.min.x = body.right()
            - if expand {
                (body.width() - 248.).min(684.)
            } else {
                (w * 0.46).clamp(314., 420.)
            };
    } else {
        sheet.min.y = if expand {
            body.top() + 76.
        } else {
            body.bottom() - (body.height() * 0.57).min(430.)
        };
    }
    match page {
        Page::Pilot | Page::Cards | Page::Tools => {
            if page == Page::Cards {
                sheet.min.x = sheet
                    .min
                    .x
                    .max(sheet.right() - if expand { 684. } else { 480. });
                if !wide {
                    sheet = sheet.translate(vec2(body.center().x - sheet.center().x, 0.));
                }
            }
            if wide {
                l.center.max.x = sheet.left() - 4.;
            } else {
                l.center.max.y = sheet.top() - 4.;
            }
            if page == Page::Cards {
                l.card_dock = sheet;
            }
            if page == Page::Pilot {
                l.console = sheet;
                l.console_slot = sheet;
            }
        }
        Page::Ships => {
            l.opp_strip = Rect::from_min_size(body.min, vec2(body.width(), w::SHIP_STATUS_H));
            l.squad_tabs = Rect::from_min_size(
                body.left_bottom() - vec2(0., w::SHIP_TAB_H),
                vec2(body.width(), w::SHIP_TAB_H),
            );
            let (y0, y1) = (l.opp_strip.bottom() + 4., l.squad_tabs.top() - 4.);
            l.center.min.y = y0;
            l.center.max.y = y1.max(y0);
            if y1 - y0 >= 108. {
                l.queue = Rect::from_min_size(pos2(4., y0), vec2(body.width().min(288.), y1 - y0));
            } else {
                // In short landscape windows group both strips on the left.
                l.opp_strip.max.x = w * 0.54;
                l.squad_tabs.max.x = w * 0.54;
                l.queue = Rect::from_min_max(pos2(w * 0.54 + 4., body.top()), body.max);
                l.center = body;
            }
        }
        Page::Log => {
            if wide {
                l.dice = Rect::from_min_size(body.min, vec2(body.width() * 0.4, 134.));
                l.journal = Rect::from_min_max(pos2(l.dice.right() + 4., body.top()), body.max);
            } else {
                l.dice = Rect::from_min_size(body.min, vec2(body.width(), 134.));
                l.journal = Rect::from_min_max(pos2(body.left(), l.dice.bottom() + 4.), body.max);
            }
        }
        Page::Table => {}
    }
    l.toasts = Rect::from_min_size(
        l.center.min,
        vec2(
            340_f32.min(l.center.width()),
            160_f32.min(l.center.height()),
        ),
    );
    l
}

pub(super) fn compute(world: &mut World, ctx: &egui::Context, selected: Option<u32>) -> Layout {
    let size = ctx.content_rect().size();
    let game = world.resource::<Game>();
    let Some(s) = &game.session else {
        *world.resource_mut::<Controls>() = Controls::default();
        return layout(size, Page::Table, false);
    };
    let selected = selected.or_else(|| console::manual::attack_ship(game));
    let unread = game.unread_chat;
    let combat = world
        .resource::<console::ConsoleTakeovers>()
        .active(world)
        .is_some();
    let deployment = s.state().phase == icewing_core::state::Phase::Setup;
    let own =
        selected.is_some_and(|id| s.state().ship(id).is_some_and(|ship| ship.owner == s.me()));
    let has_ships = s.state().ships.values().any(|ship| ship.owner == s.me());
    let manual = crate::manual::active(game);
    let targeting = if manual {
        console::manual::targeting(game) || game.manual_place.is_some()
    } else {
        world.resource::<console::ConsoleState>().pick.is_some()
    };
    let draggable = game.state().is_some_and(|st| {
        crate::mobile::drag_ships(st.phase, crate::manual::editing(game), targeting)
    });
    let measuring = world.resource::<Measure>().captures_clicks();
    let held = world
        .resource::<ButtonInput<MouseButton>>()
        .pressed(MouseButton::Left);
    let hide = std::mem::take(&mut world.resource_mut::<super::LayoutState>().touch_hide_queue);
    let closed = !world.resource::<super::CardsUi>().panel_open;
    let mut controls = world.resource_mut::<Controls>();
    if hide {
        controls.page = Page::Table;
    }
    if controls.page == Page::Cards && (closed || selected.is_none()) {
        controls.page = Page::Table;
    }
    if (combat && !controls.combat)
        || (selected.is_some()
            && selected != controls.selected
            && !combat
            && controls.page != Page::Cards
            && (!draggable || !held))
    {
        controls.page = Page::Pilot;
    }
    if !combat && selected.is_none() && controls.page == Page::Pilot {
        controls.page = Page::Table;
    }
    controls.combat = combat;
    controls.selected = selected;
    if targeting != controls.targeting {
        controls.targeting = targeting;
        if targeting {
            controls.page = Page::Table;
        } else if controls.page == Page::Table && (combat || selected.is_some()) {
            controls.page = Page::Pilot;
        }
    }
    if theme::fonts_ready(ctx) {
        let th = theme::get();
        let bar = navigation(size);
        w::panel_at(
            ctx,
            Id::new("touch_nav"),
            bar,
            egui::Frame::new().fill(th.col.panel),
            |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                ui.horizontal_centered(|ui| {
                    for (page, name) in [
                        (Page::Table, "Table"),
                        (Page::Ships, "Ships"),
                        (Page::Pilot, if combat { "Combat" } else { "Pilot" }),
                        (Page::Cards, "Cards"),
                        (Page::Log, if unread > 0 { "Chat •" } else { "Log" }),
                        (
                            Page::Tools,
                            match (controls.point, controls.shift) {
                                (true, true) => "Alt+Shift",
                                (true, false) => "Point",
                                (false, true) => "Shift",
                                _ => "Tools",
                            },
                        ),
                    ] {
                        let enabled = match page {
                            Page::Pilot => selected.is_some() || combat,
                            Page::Cards => selected.is_some(),
                            _ => true,
                        };
                        let on = page == controls.page;
                        let (r, response) = ui
                            .allocate_exact_size(vec2(bar.width() / 6., BAR), egui::Sense::click());
                        if on {
                            ui.painter().rect_filled(r, 0., th.col.accent_soft);
                            ui.painter().hline(
                                r.x_range(),
                                r.top() + 1.,
                                egui::Stroke::new(2., th.col.accent),
                            );
                        }
                        let color = if on {
                            th.col.accent
                        } else if enabled {
                            th.col.text
                        } else {
                            th.col.text_faint
                        };
                        let font = if size.x < 410. {
                            th.small_strong()
                        } else {
                            th.body_strong()
                        };
                        ui.painter().text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            name,
                            font,
                            color,
                        );
                        if page == Page::Cards && enabled && !on {
                            mark(ui, Target::CardHandle, r);
                        }
                        if response.clicked() && enabled {
                            controls.page = if on { Page::Table } else { page };
                        }
                    }
                });
            },
        );
    }
    let page = controls.page;
    let can_place = !manual && deployment && own && !targeting && !measuring && !controls.point;
    if !can_place || controls.place != selected || page != Page::Table {
        controls.place = None;
    }
    if controls.point {
        ctx.input_mut(|input| input.modifiers.alt = true);
    }
    let mut l = layout(size, page, controls.expanded);
    if theme::fonts_ready(ctx)
        && has_ships
        && matches!(page, Page::Pilot | Page::Cards | Page::Table)
    {
        let (rect, cmd) = shortcuts(ctx, l.center, &mut controls, can_place, measuring);
        l.touch_overlay = rect;
        if let Some(cmd) = cmd {
            world.resource_mut::<UiCmds>().0.push(cmd);
        }
    }
    world.resource_mut::<super::CardsUi>().panel_open = page == Page::Cards;
    world.resource_mut::<console::ConsoleState>().collapsed = false;
    if page == Page::Tools {
        let mut sheet = Rect::from_min_max(l.center.min, pos2(size.x - 4., size.y - BAR - 4.));
        if l.center.right() < sheet.right() - 1. {
            sheet.min.x = l.center.right() + 4.;
        } else {
            sheet.min.y = l.center.bottom() + 4.;
        }
        l.touch_overlay = sheet;
        tools(world, ctx, sheet);
    }
    l
}

fn shortcuts(
    ctx: &egui::Context,
    room: Rect,
    c: &mut Controls,
    can_place: bool,
    measuring: bool,
) -> (Rect, Option<UiCmd>) {
    let table = c.page == Page::Table;
    let busy = c.place.is_some() || c.targeting || measuring;
    let vertical = table && room.width() > room.height() + 128.;
    #[derive(Debug, Copy, Clone, Hash)]
    enum Key {
        Prev,
        Next,
        ZoomOut,
        ZoomIn,
        Fit,
        Focus,
        Place,
        Cancel,
        Resize,
    }
    use Key::*;
    let keys = [
        (!busy && !c.combat).then_some((Prev, "Prev")),
        (!busy && !c.combat).then_some((Next, "Next")),
        busy.then_some((
            Cancel,
            if c.place.is_some() {
                "Place ×"
            } else {
                "Cancel"
            },
        )),
        table.then_some((ZoomOut, "−")),
        table.then_some((Fit, "Fit")),
        table.then_some((ZoomIn, "+")),
        (!table && can_place).then_some((Place, "Place")),
        (!table && c.selected.is_some() && !busy).then_some((Focus, "Focus")),
        (!table).then_some((Resize, if c.expanded { "Split" } else { "Expand" })),
    ];
    let keys = keys.into_iter().flatten();
    let n = keys.clone().count() as f32;
    let width = if vertical {
        if busy { 88. } else { 52. }
    } else {
        room.width().min(n * 78.)
    };
    let height = if vertical {
        (n * 46.).min(room.height())
    } else {
        44.
    };
    let size = vec2(width, height);
    let rect = if vertical {
        Rect::from_min_size(room.right_center() - vec2(width, height / 2.), size)
    } else {
        Rect::from_min_size(room.center_bottom() - vec2(width / 2., height), size)
    };
    let th = theme::get();
    let mut cmd = None;
    w::panel_at(
        ctx,
        Id::new("touch_shortcuts"),
        rect,
        egui::Frame::new()
            .fill(th.col.panel)
            .corner_radius(th.r.panel),
        |ui| {
            let cell = if vertical {
                vec2(width, height / n)
            } else {
                vec2(width / n, height)
            };
            for (i, (key, label)) in keys.enumerate() {
                let offset = if vertical {
                    vec2(0., cell.y)
                } else {
                    vec2(cell.x, 0.)
                };
                let r = Rect::from_min_size(rect.min + offset * i as f32, cell);
                let response = ui.interact(r, ui.id().with(key), egui::Sense::click());
                if response.is_pointer_button_down_on() {
                    ui.painter()
                        .rect_filled(r.shrink(1.), th.r.panel, th.col.accent_soft);
                }
                let color = if matches!(key, Cancel | Place | Resize) {
                    th.col.accent
                } else {
                    th.col.text
                };
                let label = match key {
                    Prev if cell.x >= 74. => "Prev ship",
                    Next if cell.x >= 74. => "Next ship",
                    _ => label,
                };
                let font = if cell.x < 62. || matches!(key, Prev | Next) && cell.x >= 74. {
                    th.small_strong()
                } else {
                    th.body_strong()
                };
                ui.painter()
                    .text(r.center(), egui::Align2::CENTER_CENTER, label, font, color);
                if response.clicked() {
                    match key {
                        Prev => cmd = Some(UiCmd::CycleOwn(-1)),
                        Next => cmd = Some(UiCmd::CycleOwn(1)),
                        ZoomOut => c.log_zoom -= 0.28,
                        ZoomIn => c.log_zoom += 0.28,
                        Fit => c.reset = true,
                        Focus => {
                            c.page = Page::Table;
                            cmd = Some(UiCmd::FocusCamera);
                        }
                        Place => {
                            c.place = c.selected;
                            c.page = Page::Table;
                        }
                        Cancel if c.place.is_some() => {
                            c.place = None;
                            c.page = Page::Pilot;
                        }
                        Cancel => cmd = Some(UiCmd::Cancel),
                        Resize => c.expanded = !c.expanded,
                    }
                }
            }
        },
    );
    (rect, cmd)
}

fn tools(world: &mut World, ctx: &egui::Context, sheet: Rect) {
    let mut cmd = None;
    let tool = world.resource::<Measure>().tool;
    let placing = world.resource::<Measure>().templates.held()
        || matches!(
            tool,
            Tool::Obstacle(_)
                | Tool::Satellite { .. }
                | Tool::Buoy { .. }
                | Tool::Reinforcement { .. }
        );
    let selected = world.resource::<super::Selected>().ship();
    let game = world.resource::<Game>();
    let manual = crate::manual::active(game);
    let setup_pose = game.session.as_ref().and_then(|s| {
        let id = selected?;
        if manual {
            let ship = game.state()?.ship(id)?;
            return crate::manual::editing(game).then_some((id, ship.pose));
        }
        let ship = s.state().ship(id)?;
        let mut pose = game.setup_drafts.get(&id).map_or(ship.pose, |&(_, p)| p);
        if let Some(angle) = world
            .resource::<console::ConsoleState>()
            .setup_heading(s.state(), id)
        {
            pose.heading = angle;
        }
        (ship.owner == s.me() && s.state().phase == icewing_core::state::Phase::Setup)
            .then_some((id, pose))
    });
    let mut rotate_ship = None;
    let mut commands = Vec::new();
    world.resource_scope(|world, mut c: Mut<Controls>| {
    w::panel_at(
        ctx,
        Id::new("touch_tools"),
        sheet,
        w::panel_frame(theme::get()),
        |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let key = |ui: &mut egui::Ui, name: &str| {
                    ui.add(w::button(w::Kind::Secondary, name).min_width(44.))
                        .clicked()
                };
                w::caption(ui, "Camera");
                ui.horizontal_wrapped(|ui| {
                    if key(ui, "Fit table") {
                        c.reset = true;
                    }
                    if !matches!(tool, Tool::Obstacle(_)) && key(ui, "Focus") {
                        cmd = Some(UiCmd::FocusCamera);
                    }
                    for (label, amount) in [("−", -0.28), ("+", 0.28)] {
                        if key(ui, label) {
                            c.log_zoom += amount;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (label, x, y) in [
                        ("Left", -1., 0.),
                        ("Right", 1., 0.),
                        ("Tilt up", 0., 1.),
                        ("Tilt down", 0., -1.),
                    ] {
                        if key(ui, label) {
                            c.orbit += Vec2::new(x, y) * 15_f32.to_radians();
                        }
                    }
                });
                ui.separator();
                w::caption(ui, "Table controls");
                ui.horizontal_wrapped(|ui| {
                    if crate::manual::start_button(ui, world.resource::<Game>(), &mut commands) {
                        c.page = Page::Table;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (label, action) in [
                        ("Cancel", UiCmd::Cancel),
                        ("Next ship", UiCmd::CycleOwn(1)),
                        ("Undo", UiCmd::Undo),
                    ] {
                        if key(ui, label) {
                            cmd = Some(action);
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.toggle_value(&mut c.point, "Point");
                    ui.toggle_value(&mut c.shift, "Shift");
                });
                if placing || (tool == Tool::None && setup_pose.is_some()) {
                    w::caption(ui, "Rotate");
                    ui.horizontal_wrapped(|ui| {
                        for angle in [-15, -1, 1, 15] {
                            if !key(ui, &format!("{angle:+}°")) {
                                continue;
                            }
                            if placing {
                                c.turn = angle;
                            } else if let Some((id, mut pose)) = setup_pose {
                                pose.heading = (pose.heading + angle * 1000).rem_euclid(360000);
                                rotate_ship = Some(icewing_core::action::Action::SetPose {
                                    object: id,
                                    pose,
                                });
                            }
                        }
                    });
                }
                w::muted(
                    ui,
                    "Pan and zoom with two fingers. Drag ships during setup or Manual editing. Point marks the table. \
                    Shift turns off snap and selects the alternate attack line.",
                );
            });
        },
    );
    });
    world
        .resource_mut::<crate::game::GameInbox>()
        .0
        .extend(commands);
    if let Some(icewing_core::Action::SetPose { object, pose }) = rotate_ship.as_ref()
        && manual
    {
        crate::manual::add(
            &mut world.resource_mut::<Game>(),
            icewing_core::manual::ManualOp::SetPose {
                ship: *object,
                pose: *pose,
            },
        );
    } else if let Some(icewing_core::Action::SetPose { object, pose }) = rotate_ship {
        console::with_ctx(world, |cx| console::setup::select(cx, object, pose.heading));
    }
    if let Some(cmd) = cmd {
        world.resource_mut::<Controls>().page = Page::Table;
        world.resource_mut::<UiCmds>().0.push(cmd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expanded_panels_keep_room_for_the_shortcuts() {
        for size in [
            vec2(320., 568.),
            vec2(600., 970.),
            vec2(640., 320.),
            vec2(970., 600.),
        ] {
            for page in [Page::Pilot, Page::Cards] {
                let panel = |l: Layout| {
                    if page == Page::Pilot {
                        l.console
                    } else {
                        l.card_dock
                    }
                };
                let normal = layout(size, page, false);
                let wide = layout(size, page, true);
                assert!(panel(wide).area() > panel(normal).area());
                assert!(wide.center.height() >= 44. && wide.center.width() >= 200.);
            }
        }
    }

    #[test]
    fn touch_panels_fit_and_keep_the_navigation_free() {
        for size in [
            vec2(320., 568.),
            vec2(360., 720.),
            vec2(600., 970.),
            vec2(720., 320.),
            vec2(970., 600.),
        ] {
            for page in [
                Page::Table,
                Page::Ships,
                Page::Pilot,
                Page::Cards,
                Page::Log,
                Page::Tools,
            ] {
                for expanded in [false, true] {
                    let l = layout(size, page, expanded);
                    let panels = l.blocking();
                    for (i, p) in panels.iter().enumerate().filter(|(_, r)| r.is_positive()) {
                        assert!(
                            l.screen.contains_rect(*p)
                                && (*p == l.touch_nav || p.bottom() <= size.y - BAR),
                            "{size:?} {page:?} {p:?}"
                        );
                        for other in panels.iter().skip(i + 1) {
                            assert!(
                                !other.is_positive() || !other.intersects(*p),
                                "{page:?} {p:?} {other:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
