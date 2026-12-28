//! Galeria widżetów i makieta ekranu gry (krok UI.1, `--ui-gallery gallery|mock`).
//!
//! Narzędzie do oceny wyglądu, niepodłączone do gry: dane są na sztywno, teksty też (to nie
//! jest interfejs gracza, więc nie idą do `text.rs`). W tym trybie stare panele egui nie są
//! rysowane (harmonogram `EguiPrimaryContextPass` jest podmieniany). Tryb `mock` znika w UI.8,
//! `gallery` zostaje jako narzędzie.

use bevy::prelude::*;
use bevy_egui::EguiContexts;
use bevy_egui::egui::{self, Color32, Id, Rect, RichText, Ui, pos2, vec2};
use icewing_core::squad::Difficulty;

use super::anim::Flash;
use super::icons::{Sym, UiImages, UiTex};
use super::layout::{self, LayoutFlags};
use super::theme::{self, Theme};
use super::widgets::{
    self as w, Crop, Demo, DialCell, Glyph, Kind, RowState, ShipStatus, ShipTab, Stat, ToastKind,
    Unit, UseState, button,
};
use crate::args::UiGallery;
use crate::pack::Pack;

/// Tryb galerii jako zasób.
#[derive(Resource, Debug, Clone, Copy)]
pub struct GalleryMode(pub UiGallery);

/// Stan lokalny makiety (klikalne zakładki, żeby galeria dała się też obejrzeć na żywo).
#[derive(Default)]
pub struct GalleryState {
    console_tab: usize,
    tab_a: usize,
    /// Wybrana zakładka własnej eskadry (`None` = domyślna w makiecie).
    ship: Option<usize>,
}

/// Obrazy z paczki dla galerii.
struct Gfx<'a> {
    images: &'a UiImages,
    pack: &'a Pack,
}

enum CardTex {
    Ready(UiTex),
    Loading,
    Missing,
}

impl Gfx<'_> {
    fn card(&self, kind: &str, key: &str) -> CardTex {
        let Some(path) = self.pack.card_image(kind, key) else {
            return CardTex::Missing;
        };
        match self.images.get(&path) {
            Some(t) => CardTex::Ready(t),
            None if self.images.failed(&path) => CardTex::Missing,
            None => CardTex::Loading,
        }
    }
}

pub fn draw_gallery(
    mut contexts: EguiContexts,
    mode: Res<GalleryMode>,
    images: Res<UiImages>,
    pack: Res<Pack>,
    mut st: Local<GalleryState>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let gfx = Gfx {
        images: &images,
        pack: &pack,
    };
    match mode.0 {
        UiGallery::Gallery => gallery(&ctx, &mut st),
        UiGallery::Mock => mock(&ctx, &gfx, &mut st),
    }
    Ok(())
}

/// Kolory akcji jak na kartach: zwykła biała, czerwona, fioletowa (Moc).
fn white(th: &Theme) -> Color32 {
    th.difficulty(Difficulty::White)
}

fn red(th: &Theme) -> Color32 {
    th.difficulty(Difficulty::Red)
}

fn purple(th: &Theme) -> Color32 {
    th.difficulty(Difficulty::Purple)
}

// --- Galeria ----------------------------------------------------------------------------------

/// Karta galerii: tytuł i treść w ramie panelu.
fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let th = theme::of(ui);
    w::panel_frame(th)
        .shadow(egui::Shadow::NONE)
        .inner_margin(egui::Margin::symmetric(th.sp.md as i8, th.sp.sm as i8 + 2))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            w::caption(ui, title);
            ui.add_space(th.sp.xs);
            add(ui)
        })
        .inner
}

fn gallery(ctx: &egui::Context, st: &mut GalleryState) {
    let th = theme::get();
    let frame = egui::Frame::new()
        .fill(th.col.app_bg)
        .inner_margin(egui::Margin::same(th.sp.lg as i8));
    w::panel_at(
        ctx,
        Id::new("gallery_bg"),
        ctx.content_rect(),
        frame,
        |ui| {
            let widths = [448.0, 404.0, 348.0];
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = th.sp.lg;
                ui.vertical(|ui| {
                    ui.set_width(widths[0]);
                    gallery_col1(ui);
                });
                ui.vertical(|ui| {
                    ui.set_width(widths[1]);
                    gallery_col2(ui, st);
                });
                ui.vertical(|ui| {
                    ui.set_width(widths[2]);
                    gallery_col3(ui);
                });
            });
        },
    );
}

fn gallery_col1(ui: &mut Ui) {
    let th = theme::of(ui);
    ui.spacing_mut().item_spacing.y = th.sp.sm;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("ICE-Wing interface")
                .font(th.font_strong(22.0))
                .color(th.col.text),
        );
        ui.add_space(th.sp.xs);
        w::chip(ui, "UI.1 gallery", Some(th.col.accent));
    });
    card(ui, "Buttons", |ui| {
        let states: [(&str, Option<Demo>, bool); 4] = [
            ("Normal", None, false),
            ("Hover", Some(Demo::Hover), false),
            ("Pressed", Some(Demo::Press), false),
            ("Disabled", None, true),
        ];
        let kinds = [
            (Kind::Primary, "Next phase"),
            (Kind::Secondary, "Reveal"),
            (Kind::Ghost, "Undo"),
            (Kind::Danger, "Leave"),
        ];
        let col_w = 96.0;
        egui::Grid::new("g_buttons")
            .spacing(vec2(th.sp.sm, th.sp.sm))
            .show(ui, |ui| {
                for (name, _, _) in states {
                    ui.allocate_ui(vec2(col_w, 14.0), |ui| {
                        ui.label(
                            RichText::new(name)
                                .font(th.small())
                                .color(th.col.text_faint),
                        );
                    });
                }
                ui.end_row();
                for (kind, label) in kinds {
                    for (_, demo, disabled) in states {
                        // Najwyżej jeden aktywny Primary na ekranie: tu tylko zwykły
                        // i wyłączony; najechany i wciśnięty opisane tekstem.
                        if kind == Kind::Primary && demo.is_some() {
                            ui.allocate_ui(vec2(col_w, th.size.control_h), |ui| {
                                ui.set_min_size(vec2(col_w, th.size.control_h));
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        RichText::new("lighter / darker")
                                            .font(th.small())
                                            .color(th.col.text_faint),
                                    );
                                });
                            });
                            continue;
                        }
                        let reason = disabled.then_some("2 ships still to activate");
                        ui.add(
                            button(kind, label)
                                .min_width(col_w)
                                .demo(demo)
                                .disabled(reason),
                        );
                    }
                    ui.end_row();
                }
            });
        w::muted(ui, "At most one active Primary on screen at a time.");
    });
    card(ui, "Icons, keys, toggles", |ui| {
        ui.horizontal(|ui| {
            ui.add(button(Kind::Secondary, "Reveal").key("Space"));
            ui.add(button(Kind::Secondary, "Focus").sym(Sym::Focus, white(th)));
            ui.add(
                button(Kind::Ghost, "Undo")
                    .glyph(Glyph::Undo)
                    .key("Ctrl+Z")
                    .demo(Some(Demo::Hover)),
            );
        });
        ui.horizontal(|ui| {
            ui.add(button(Kind::Secondary, "Image").small().selected(true));
            ui.add(button(Kind::Secondary, "Text").small());
            ui.add(
                button(Kind::Secondary, "Left")
                    .small()
                    .glyph(Glyph::ChevronLeft),
            );
            ui.add(button(Kind::Secondary, "Right").small());
            ui.add_space(th.sp.xs);
            w::icon_button(ui, Glyph::Menu, "Menu");
            w::icon_button_demo(ui, Glyph::Sliders, "Settings", Some(Demo::Hover));
            w::icon_button(ui, Glyph::Close, "Close");
            w::icon_button(ui, Glyph::ChevronDown, "Collapse");
        });
        ui.horizontal(|ui| {
            for k in [
                "1", "Tab", "Space", "Enter", "Ctrl+Z", "Esc", "F1", "C", "J", "H",
            ] {
                w::keycap(ui, k);
            }
        });
    });
    card(ui, "Type, symbols, colour", |ui| {
        ui.spacing_mut().item_spacing.y = th.sp.xs;
        ui.horizontal(|ui| {
            ui.label(RichText::new("4/4").font(th.number()).color(th.col.text));
            ui.label(
                RichText::new("Luke Skywalker")
                    .font(th.heading())
                    .color(th.col.text),
            );
            ui.label(
                RichText::new("Initiative 5 \u{b7} T-65 X-wing")
                    .font(th.small())
                    .color(th.col.text_muted),
            );
        });
        ui.label(
            RichText::new(
                "After you become the defender (before dice are rolled), you may recover 1 Force.",
            )
            .font(th.body())
            .color(th.col.text),
        );
        // Symbole z czcionki paczki: statystyki, kości, akcje w kolorach trudności.
        let stats = [
            (Sym::Attack, red(th)),
            (Sym::Agility, th.col.success),
            (Sym::Hull, th.col.hull),
            (Sym::Shield, th.col.shield),
            (Sym::Force, th.col.force),
            (Sym::Charge, th.col.charge),
            (Sym::Hit, th.col.text),
            (Sym::Crit, th.col.text),
        ];
        let actions = [
            (Sym::Focus, white(th)),
            (Sym::Evade, white(th)),
            (Sym::Lock, white(th)),
            (Sym::BarrelRoll, red(th)),
            (Sym::Boost, purple(th)),
            (Sym::Calculate, white(th)),
            (Sym::Reinforce, white(th)),
            (Sym::Cloak, white(th)),
            (Sym::Jam, white(th)),
            (Sym::Coordinate, white(th)),
            (Sym::Reload, white(th)),
            (Sym::Slam, red(th)),
            (Sym::RotateArc, white(th)),
        ];
        for row in [&stats[..], &actions[..]] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (s, c) in row {
                    let (r, _) = ui.allocate_exact_size(vec2(20.0, 22.0), egui::Sense::hover());
                    w::paint_sym(
                        ui.painter(),
                        Rect::from_center_size(r.center(), vec2(20.0, 20.0)),
                        *s,
                        *c,
                    );
                }
            });
        }
        let c = &th.col;
        let swatches = [
            c.app_bg,
            c.panel.to_opaque(),
            c.raised,
            c.hover,
            c.border_strong,
            c.text_muted,
            c.text,
            c.accent,
            c.danger,
            c.success,
            c.info,
            th.player(1),
            th.player(2),
            c.hull,
            c.shield,
            c.charge,
            c.force,
        ];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for s in swatches {
                let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
                ui.painter().rect_filled(r, th.r.small, s);
                ui.painter().rect_stroke(
                    r,
                    th.r.small,
                    egui::Stroke::new(1.0, Color32::from_white_alpha(18)),
                    egui::StrokeKind::Inside,
                );
            }
        });
    });
}

fn gallery_col2(ui: &mut Ui, st: &mut GalleryState) {
    let th = theme::of(ui);
    ui.spacing_mut().item_spacing.y = th.sp.sm;
    card(ui, "Chips and counters", |ui| {
        ui.horizontal(|ui| {
            w::chip(ui, "Wedge (opponent)", Some(th.col.success));
            w::chip(ui, "Round 2", None);
            w::chip(ui, "Reconnecting", Some(th.col.warning));
        });
        ui.horizontal(|ui| {
            let gain = Flash {
                strength: 0.8,
                rising: true,
            };
            w::counter_chip_flash(ui, Stat::Charge, 1, 2, true, Flash::NONE);
            w::counter_chip_flash(ui, Stat::Force, 2, 2, true, Flash::NONE);
            w::counter_chip_flash(ui, Stat::Force, 2, 2, false, gain);
            w::muted(ui, "flash");
            ui.add_space(th.sp.xs);
            w::icon_button(ui, Glyph::Minus, "-1");
            w::icon_button(ui, Glyph::Plus, "+1");
        });
        ui.add_space(2.0);
        // Akcje pokazuje się tylko dozwolone teraz (bez stanu "niedostępna"); stany
        // "nieczynny"/"wydany" dotyczą żetonów i kart.
        ui.label(w::caption_text(
            ui,
            "Actions (legal now) and tokens: click = use",
        ));
        egui::Grid::new("g_tokens")
            .spacing(vec2(th.sp.md, 2.0))
            .show(ui, |ui| {
                let t = |id: &str, s: Sym, c: Color32, label: &'static str| {
                    w::token_button(Id::new(("g_tok", id.to_string())), s, c, label)
                };
                t("a", Sym::Focus, white(th), "Focus").show(ui);
                t("h", Sym::Evade, white(th), "Evade")
                    .demo(Some(Demo::Hover))
                    .show(ui);
                t("b", Sym::BarrelRoll, red(th), "Barrel roll (red)")
                    .demo_burst(0.3)
                    .show(ui);
                t("f", Sym::Boost, purple(th), "Boost (Force)").show(ui);
                let evade = Sym::TokenEvade;
                t("u", evade, w::token_color(th, evade), "Evade token")
                    .state(UseState::Unavailable)
                    .reason("Nothing to cancel")
                    .show(ui);
                let calc = Sym::TokenCalculate;
                t("d", calc, w::token_color(th, calc), "Calculate token")
                    .state(UseState::Used)
                    .show(ui);
                let stress = Sym::TokenStress;
                t("c", stress, w::token_color(th, stress), "Stress")
                    .count(2)
                    .show(ui);
                ui.end_row();
                for l in ["white", "hover", "using", "Force", "idle", "spent", "token"] {
                    ui.label(RichText::new(l).font(th.small()).color(th.col.text_faint));
                }
                ui.end_row();
            });
    });
    card(ui, "Tabs and sections", |ui| {
        let tabs = ["Fly", "Attack", "Tokens", "Measure", "More"];
        w::tab_bar(ui, Id::new("g_tabs_a"), &tabs, &mut st.tab_a);
        w::section(ui, Id::new("g_sec_open"), "Other maneuver", true, |ui| {
            w::muted(ui, "Replacement maneuvers and colour choice live here.");
        });
        w::section(ui, Id::new("g_sec_closed"), "All moves", false, |ui| {
            w::muted(ui, "hidden");
        });
    });
    card(ui, "Phase", |ui| {
        let phases = ["Planning", "System", "Activation", "Engagement", "End"];
        w::phase_track(ui, Id::new("g_phase"), &phases, 2);
        ui.vertical_centered(|ui| {
            w::banner_label(ui, "Activation", 1.0);
        });
    });
    card(ui, "Units: 1 icon = 1 point, spent = red", |ui| {
        ui.spacing_mut().interact_size.y = 12.0;
        // Kadłub i tarcze w szerokości plakietki wroga i w wąskiej (dwa rzędy przy dużych),
        // Moc i ładunki pojedynczo (`unit_pips`).
        let rows = [
            ("full", (4, 4), (2, 2)),
            ("damaged", (2, 4), (1, 2)),
            ("shields gone", (3, 3), (0, 2)),
            ("no shields", (3, 3), (0, 0)),
            ("large", (12, 12), (5, 5)),
            ("large, hit", (7, 12), (0, 5)),
        ];
        egui::Grid::new("g_health")
            .spacing(vec2(th.sp.md, 6.0))
            .show(ui, |ui| {
                for (name, hull, shield) in rows {
                    ui.label(
                        RichText::new(name)
                            .font(th.small())
                            .color(th.col.text_muted),
                    );
                    w::health_bar(ui, hull, shield, 150.0, 7.0);
                    w::health_bar(ui, hull, shield, 84.0, 5.0);
                    ui.end_row();
                }
                for (name, unit, avail, total) in [
                    ("Force 2/3", Unit::Force, 2, 3),
                    ("charges 1/2", Unit::Charge, 1, 2),
                    ("charges 0/4", Unit::Charge, 0, 4),
                ] {
                    ui.label(
                        RichText::new(name)
                            .font(th.small())
                            .color(th.col.text_muted),
                    );
                    w::unit_pips(ui, unit, total, avail);
                    ui.end_row();
                }
            });
    });
}

fn gallery_col3(ui: &mut Ui) {
    let th = theme::of(ui);
    ui.spacing_mut().item_spacing.y = th.sp.sm;
    card(ui, "Dial cells", |ui| {
        let rows = [
            (Difficulty::White, "White", Sym::TurnLeft),
            (Difficulty::Blue, "Blue", Sym::BankRight),
            (Difficulty::Red, "Red", Sym::KTurn),
            (Difficulty::Purple, "Purple", Sym::TallonRight),
        ];
        egui::Grid::new("g_dial")
            .spacing(vec2(th.sp.sm, 4.0))
            .show(ui, |ui| {
                ui.label("");
                for h in ["Normal", "Hover", "Selected", "Disabled"] {
                    ui.label(RichText::new(h).font(th.small()).color(th.col.text_faint));
                }
                ui.end_row();
                for (d, name, sym) in rows {
                    ui.label(
                        RichText::new(name)
                            .font(th.small())
                            .color(th.col.text_muted),
                    );
                    let cells = [
                        (None, false, true),
                        (Some(Demo::Hover), false, true),
                        (None, true, true),
                        (None, false, false),
                    ];
                    for (i, (demo, selected, enabled)) in cells.into_iter().enumerate() {
                        w::dial_cell(
                            ui,
                            Id::new(("g_cell", name, i)),
                            DialCell {
                                sym,
                                color: th.difficulty(d),
                                selected,
                                enabled,
                                demo,
                            },
                        );
                    }
                    ui.end_row();
                }
            });
        ui.add_space(2.0);
        let all = [
            (Sym::Stop, Difficulty::Red),
            (Sym::Straight, Difficulty::Blue),
            (Sym::BankLeft, Difficulty::Blue),
            (Sym::TurnRight, Difficulty::White),
            (Sym::KTurn, Difficulty::Red),
            (Sym::SloopLeft, Difficulty::Red),
            (Sym::TallonRight, Difficulty::Red),
            (Sym::ReverseStraight, Difficulty::Red),
            (Sym::ReverseBankLeft, Difficulty::Red),
        ];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, (s, d)) in all.into_iter().enumerate() {
                w::dial_cell(
                    ui,
                    Id::new(("g_shape", i)),
                    DialCell {
                        sym: s,
                        color: th.difficulty(d),
                        selected: false,
                        enabled: true,
                        demo: None,
                    },
                );
            }
        });
    });
    card(ui, "Initiative queue", |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let rows = [
            (3, 2, "Black Squadron Ace", RowState::Done),
            (3, 1, "Red Squadron Veteran 2", RowState::Done),
            (5, 1, "Luke Skywalker", RowState::Current),
            (6, 2, "Darth Vader", RowState::Waiting),
        ];
        for (i, (init, p, name, s)) in rows.into_iter().enumerate() {
            w::queue_row(ui, Id::new(("g_q", i)), init, p, name, s, None);
        }
    });
    card(ui, "Opponent ship status", |ui| {
        let tokens = [(Sym::TokenFocus, 1), (Sym::TokenLock, 1)];
        w::ship_status(
            ui,
            Id::new("g_status"),
            ShipStatus {
                init: 6,
                player: 2,
                name: "Darth Vader",
                hull: (3, 3),
                shield: (1, 3),
                extra: Some((Stat::Force, 2, 3)),
                tokens: &tokens,
                crits: 1,
                destroyed: false,
            },
            200.0,
        );
    });
    card(ui, "Toasts", |ui| {
        let width = ui.available_width();
        w::toast(
            ui,
            ToastKind::Rule,
            "Not allowed",
            "Luke Skywalker is stressed: red maneuvers are not allowed.",
            width,
            1.0,
        );
    });
}

// --- Makieta ekranu gry (D3) ------------------------------------------------------------------

/// Wysokość panelu kolejki w makiecie (7 wierszy; region `Layout::queue` sięga do dołu).
const MOCK_QUEUE_H: f32 = 266.0;

/// Makieta w regionach z `Layout` (dziennik schowany, dok wysunięty).
fn mock(ctx: &egui::Context, gfx: &Gfx, st: &mut GalleryState) {
    let screen = ctx.content_rect();
    let r = layout::compute(
        screen.size(),
        LayoutFlags {
            dock: true,
            console: true,
            ..LayoutFlags::default()
        },
    );
    let queue = Rect::from_min_size(
        r.queue.min,
        vec2(r.queue.width(), MOCK_QUEUE_H.min(r.queue.height())),
    );
    mock_top_bar(ctx, r.top_bar);
    mock_queue(ctx, queue);
    mock_opponent(ctx, r.opp_strip, gfx);
    mock_tabs(ctx, r.squad_tabs, st);
    mock_console(ctx, r.console, st);
    mock_dock(ctx, r.card_dock, gfx);
}

fn area(ctx: &egui::Context, id: &str, rect: Rect, add: impl FnOnce(&mut Ui)) {
    egui::Area::new(Id::new(id))
        .fixed_pos(rect.min)
        .constrain(false)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            add(ui);
        });
}

fn mock_top_bar(ctx: &egui::Context, rect: Rect) {
    let th = theme::get();
    let frame = egui::Frame::new()
        .fill(th.col.panel)
        .inner_margin(egui::Margin::symmetric(th.sp.sm as i8, 0));
    w::panel_at(ctx, Id::new("mock_top"), rect, frame, |ui| {
        let b = rect;
        ui.painter()
            .hline(b.x_range(), b.max.y - 0.5, th.border_stroke());
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = th.sp.sm;
            w::icon_button(ui, Glyph::Menu, "Menu (Esc)");
            w::chip(ui, "Wedge", Some(th.col.success));
            ui.add_space(th.sp.xs);
            w::divider_v(ui, 20.0);
            ui.add_space(th.sp.xs);
            ui.label(w::caption_text(ui, "Round"));
            ui.label(RichText::new("2").font(th.heading()).color(th.col.text));
            ui.add_space(th.sp.sm);
            let phases = ["Planning", "System", "Activation", "Engagement", "End"];
            w::phase_track(ui, Id::new("mock_phase"), &phases, 2);
            ui.add_space(th.sp.md);
            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 14.0), egui::Sense::hover());
            ui.painter()
                .circle_filled(dot.center(), 3.0, th.col.warning);
            ui.label(
                RichText::new("3 ships still to activate")
                    .font(th.body())
                    .color(th.col.text_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    button(Kind::Primary, "Next phase")
                        .key("Enter")
                        .disabled(Some("3 ships still to activate")),
                );
                ui.add(button(Kind::Ghost, "Undo").glyph(Glyph::Undo).key("Ctrl+Z"))
                    .on_hover_text("Undo #41: Garven Dreis executed 2 straight");
            });
        });
    });
}

fn mock_queue(ctx: &egui::Context, rect: Rect) {
    let th = theme::get();
    w::panel_at(
        ctx,
        Id::new("mock_queue"),
        rect,
        w::panel_frame(th).inner_margin(egui::Margin::same(th.sp.sm as i8)),
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.add_space(th.sp.xs);
                ui.label(w::caption_text(ui, "Activation order"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    w::icon_button(ui, Glyph::ChevronLeft, "Collapse");
                });
            });
            ui.add_space(2.0);
            let rows = [
                (3, 2, "Gamma Squadron Ace", RowState::Done),
                (3, 1, "Biggs Darklighter", RowState::Done),
                (4, 1, "Garven Dreis", RowState::Done),
                (4, 1, "Wedge Antilles", RowState::Done),
                (5, 1, "Luke Skywalker", RowState::Current),
                (6, 2, "Darth Vader", RowState::Waiting),
                (6, 2, "Soontir Fel", RowState::Waiting),
            ];
            for (i, (init, p, name, s)) in rows.into_iter().enumerate() {
                w::queue_row(ui, Id::new(("mock_q", i)), init, p, name, s, None);
            }
        },
    );
}

/// Eskadra przeciwnika: wszystkie statki naraz w kolejności inicjatywy (inicjatywa, kadłub,
/// tarcze, Moc albo ładunki, żetony, krytyki), bez klikania; najechanie na plakietkę pokazuje
/// kartę pilota pod nią (makieta: Soontir Fel jako najechany). Pod paskiem toasty (D3).
fn mock_opponent(ctx: &egui::Context, rect: Rect, gfx: &Gfx) {
    let th = theme::get();
    let gamma_tokens = [(Sym::TokenEvade, 1)];
    let vader_tokens = [(Sym::TokenFocus, 1), (Sym::TokenLock, 1)];
    let fel_tokens = [(Sym::TokenFocus, 1), (Sym::TokenStress, 2)];
    let ships = [
        ShipStatus {
            init: 3,
            player: 2,
            name: "Gamma Squadron Ace",
            hull: (2, 6),
            shield: (0, 0),
            extra: Some((Stat::Charge, 1, 2)),
            tokens: &gamma_tokens,
            crits: 2,
            destroyed: false,
        },
        ShipStatus {
            init: 6,
            player: 2,
            name: "Darth Vader",
            hull: (3, 3),
            shield: (1, 3),
            extra: Some((Stat::Force, 2, 3)),
            tokens: &vader_tokens,
            crits: 0,
            destroyed: false,
        },
        ShipStatus {
            init: 6,
            player: 2,
            name: "Soontir Fel",
            hull: (3, 3),
            shield: (1, 1),
            extra: None,
            tokens: &fel_tokens,
            crits: 0,
            destroyed: false,
        },
    ];
    let plate_w = 172.0;
    let gap = th.sp.sm;
    let n = ships.len() as f32;
    let total = 28.0 + n * plate_w + n * gap;
    let r = Rect::from_min_size(
        pos2(rect.center().x - total * 0.5, rect.min.y),
        vec2(total, rect.height()),
    );
    let mut plates = Vec::new();
    area(ctx, "mock_opp", r, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| {
                ui.add_space(4.0);
                w::icon_button(ui, Glyph::ChevronUp, "Hide opponent squad");
            });
            for (i, s) in ships.into_iter().enumerate() {
                plates.push(w::ship_status(ui, Id::new(("mock_os", i)), s, plate_w).rect);
            }
        });
    });
    let (Some(first), Some(fel)) = (plates.first().copied(), plates.last().copied()) else {
        return;
    };
    // Toast pod paskiem przeciwnika, od jego lewej krawędzi (D3: toasty pod paskiem).
    let toast = Rect::from_min_size(pos2(first.min.x, first.max.y + th.sp.sm), vec2(300.0, 40.0));
    area(ctx, "mock_toast", toast, |ui| {
        w::toast(
            ui,
            ToastKind::Event,
            "Darth Vader revealed 3 bank right",
            "",
            toast.width(),
            1.0,
        );
    });
    // Karta przeciwnika po najechaniu (tu na stałe dla Fela): przy prawej krawędzi stołu,
    // obok doku, żeby nie zasłaniała środka stołu.
    let peek_w = 180.0;
    let peek = Rect::from_min_size(
        pos2(rect.max.x - peek_w, fel.max.y + 6.0),
        vec2(peek_w, 260.0),
    );
    egui::Area::new(Id::new("mock_peek"))
        .fixed_pos(peek.min)
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_width(peek_w);
            match gfx.card("pilots", "soontirfel") {
                CardTex::Ready(t) => {
                    w::card_image(ui, t, peek_w, Crop::Full);
                }
                CardTex::Loading => {
                    w::card_placeholder(ui, vec2(peek_w, peek_w * 700.0 / 503.0), |_| {});
                }
                CardTex::Missing => {
                    w::card_placeholder(ui, vec2(peek_w, 120.0), |ui| {
                        ui.label(
                            RichText::new("\u{2022}Soontir Fel")
                                .font(th.body_strong())
                                .color(th.col.text),
                        );
                        ui.label(
                            RichText::new(
                                "At the start of the Engagement Phase, if there is an enemy \
                                 ship in your bullseye arc, gain 1 focus token.",
                            )
                            .font(th.small())
                            .color(th.col.text_muted),
                        );
                    });
                }
            }
        });
}

/// Własna eskadra w kolejności z listy (numer statku); zakładki układa `squad_tab_order`
/// rosnąco wg inicjatywy, a klawisze 1-4 i `Tab` idą wg kolejności zakładek.
/// Statek makiety: inicjatywa, nazwa, kadłub (stan, maks.), tarcze (stan, maks.).
type MockShip = (u8, &'static str, (i32, i32), (i32, i32));

const MOCK_SQUAD: [MockShip; 4] = [
    (5, "Luke Skywalker", (4, 4), (1, 2)),
    (4, "Wedge Antilles", (4, 4), (2, 2)),
    (3, "Biggs Darklighter", (4, 4), (2, 2)),
    (4, "Garven Dreis", (2, 4), (0, 2)),
];

fn mock_tabs(ctx: &egui::Context, rect: Rect, st: &mut GalleryState) {
    let inits = MOCK_SQUAD.map(|s| s.0);
    let order = w::squad_tab_order(&inits);
    // Domyślnie wybrany Luke (ostatnia zakładka).
    let current = st.ship.unwrap_or(order.len() - 1);
    let (digit, tab) = ctx.input(|i| {
        let keys = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
            egui::Key::Num8,
        ];
        let digit = (1u8..)
            .zip(keys)
            .find(|(_, k)| i.key_pressed(*k))
            .map(|(d, _)| d);
        let tab = match (i.key_pressed(egui::Key::Tab), i.modifiers.shift) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => -1,
        };
        (digit, tab)
    });
    if let Some(next) = w::tab_after_key(Some(current), order.len(), digit, tab) {
        st.ship = Some(next);
    }
    let selected = st.ship.unwrap_or(current);
    let gap = 4.0;
    let n = order.len() as f32;
    let tab_w = ((rect.width() - gap * (n - 1.0)) / n).min(200.0);
    area(ctx, "mock_tabs", rect, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (pos, &i) in order.iter().enumerate() {
                let (init, name, hull, shield) = MOCK_SQUAD[i];
                let tab = ShipTab {
                    init,
                    player: 1,
                    name,
                    hull,
                    shield,
                    tokens: &[(Sym::TokenFocus, 1), (Sym::TokenStress, 2)],
                    crits: 0,
                    key: Some(pos as u8 + 1),
                    dial_set: None,
                    selected: pos == selected,
                };
                if w::ship_tab(ui, Id::new(("mock_tab", i)), tab, tab_w).clicked() {
                    st.ship = Some(pos);
                }
            }
        });
    });
}

/// Tarcza T-65 (makieta): wiersze od prędkości 4 do 1, kolumny: skręt L, przechył L, prosto,
/// przechył P, skręt P, dwa manewry specjalne. `None` = brak manewru.
type MockCell = Option<(Sym, Difficulty)>;

const MOCK_DIAL: [(u8, [MockCell; 7]); 4] = {
    use Difficulty::{Blue as B, Red as R, White as W};
    [
        (
            4,
            [
                None,
                None,
                Some((Sym::Straight, W)),
                None,
                None,
                Some((Sym::KTurn, R)),
                None,
            ],
        ),
        (
            3,
            [
                Some((Sym::TurnLeft, W)),
                Some((Sym::BankLeft, W)),
                Some((Sym::Straight, W)),
                Some((Sym::BankRight, W)),
                Some((Sym::TurnRight, W)),
                Some((Sym::TallonLeft, R)),
                Some((Sym::TallonRight, R)),
            ],
        ),
        (
            2,
            [
                Some((Sym::TurnLeft, W)),
                Some((Sym::BankLeft, B)),
                Some((Sym::Straight, B)),
                Some((Sym::BankRight, B)),
                Some((Sym::TurnRight, W)),
                None,
                None,
            ],
        ),
        (
            1,
            [
                None,
                Some((Sym::BankLeft, B)),
                Some((Sym::Straight, B)),
                Some((Sym::BankRight, B)),
                None,
                None,
                None,
            ],
        ),
    ]
};

fn mock_console(ctx: &egui::Context, rect: Rect, st: &mut GalleryState) {
    let th = theme::get();
    let frame = w::panel_frame(th).corner_radius(egui::CornerRadius {
        nw: 0,
        ne: th.r.panel,
        sw: th.r.panel,
        se: th.r.panel,
    });
    w::panel_at(ctx, Id::new("mock_console"), rect, frame, |ui| {
        let inner_h = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = th.sp.md;
            // Tożsamość.
            ui.vertical(|ui| {
                ui.set_width(170.0 - th.sp.md);
                ui.spacing_mut().item_spacing.y = th.sp.xs;
                ui.horizontal(|ui| {
                    w::ship_badge(ui, 5, 1, 36.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("Luke Skywalker")
                                .font(th.body_strong())
                                .color(th.col.text),
                        );
                        ui.label(
                            RichText::new("T-65 X-wing")
                                .font(th.small())
                                .color(th.col.text_muted),
                        );
                    });
                });
                ui.add_space(th.sp.xs);
                w::health_bar(ui, (4, 4), (1, 2), ui.available_width(), 8.0);
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    w::unit_pips(ui, Unit::Force, 2, 1);
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let l = Sym::TokenLock;
                    w::token_button(
                        Id::new("mock_t_lock"),
                        l,
                        w::token_color(th, l),
                        "Lock on Darth Vader",
                    )
                    .side(26.0)
                    .show(ui);
                });
            });
            w::divider_v(ui, inner_h);
            // Zakładki i treść.
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = th.sp.sm;
                ui.horizontal(|ui| {
                    let tabs = ["Fly", "Attack", "Tokens", "Measure", "More"];
                    w::tab_bar(ui, Id::new("mock_ctabs"), &tabs, &mut st.console_tab);
                    // Krok akcji: manewr wykonany, więc zamiast `Reveal` napis stanu.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        w::muted(ui, "Executed 2 bank left");
                    });
                });
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = th.sp.lg;
                    mock_dial(ui);
                    w::divider_v(ui, 128.0);
                    mock_moves(ui);
                });
            });
        });
    });
}

fn mock_dial(ui: &mut Ui) {
    let th = theme::of(ui);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        for (speed, cells) in MOCK_DIAL {
            ui.horizontal(|ui| {
                let (r, _) =
                    ui.allocate_exact_size(vec2(10.0, th.size.dial_cell.y), egui::Sense::hover());
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    speed.to_string(),
                    th.small_strong(),
                    th.col.text_faint,
                );
                for (col, cell) in cells.iter().enumerate() {
                    match cell {
                        Some((sym, d)) => {
                            w::dial_cell(
                                ui,
                                Id::new(("mock_dial", speed, col)),
                                DialCell {
                                    sym: *sym,
                                    color: th.difficulty(*d),
                                    selected: speed == 2 && col == 1,
                                    enabled: true,
                                    demo: None,
                                },
                            );
                        }
                        None => {
                            ui.allocate_exact_size(th.size.dial_cell, egui::Sense::hover());
                        }
                    }
                }
            });
        }
    });
}

fn mock_moves(ui: &mut Ui) {
    let th = theme::of(ui);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(th.sp.sm, th.sp.sm);
        // Krok akcji: tylko akcje, które silnik teraz przyjmie (decyzja użytkownika, bramka
        // UI.1); niedozwolonych i już wykonanych nie ma wcale, a poza krokiem akcji nie ma
        // przycisków akcji. Klik = wykonanie, nazwa po najechaniu. Filtr na sztywno; prawdziwy
        // z `rules::legal_actions` w UI.4.
        ui.label(w::caption_text(ui, "Action"));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = th.sp.md;
            for (id, sym, name) in [
                ("mock_a_focus", Sym::Focus, "Focus"),
                ("mock_a_lock", Sym::Lock, "Lock"),
                ("mock_a_roll", Sym::BarrelRoll, "Barrel roll"),
            ] {
                w::token_button(Id::new(id), sym, white(th), name)
                    .side(34.0)
                    .show(ui);
            }
        });
        w::divider_h(ui);
        // Ruch z akcji: strona i położenie szablonu.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 28.0), egui::Sense::hover());
            w::paint_sym(
                ui.painter(),
                Rect::from_center_size(r.center(), vec2(18.0, 18.0)),
                Sym::BarrelRoll,
                th.col.text_muted,
            );
            ui.add_space(th.sp.xs);
            w::icon_button(ui, Glyph::ChevronLeft, "Left");
            w::icon_button(ui, Glyph::ChevronRight, "Right");
            ui.add_space(th.sp.sm);
            w::divider_v(ui, 20.0);
            ui.add_space(th.sp.sm);
            w::icon_button(ui, Glyph::ChevronUp, "Forward");
            w::icon_button(ui, Glyph::Dot, "Center");
            w::icon_button(ui, Glyph::ChevronDown, "Back");
        });
    });
}

fn mock_dock(ctx: &egui::Context, rect: Rect, gfx: &Gfx) {
    let th = theme::get();
    w::panel_at(
        ctx,
        Id::new("mock_dock"),
        rect,
        w::panel_frame(th).inner_margin(egui::Margin::same(th.sp.sm as i8)),
        |ui| {
            ui.spacing_mut().item_spacing.y = th.sp.sm;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = th.sp.sm;
                w::ship_badge(ui, 5, 1, 24.0);
                ui.label(
                    RichText::new("Luke Skywalker")
                        .font(th.heading())
                        .color(th.col.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    w::icon_button(ui, Glyph::Close, "Hide card (C)");
                    w::keycap(ui, "C");
                });
            });
            let full_w = ui.available_width();
            w::health_bar(ui, (4, 4), (1, 2), full_w, 8.0);
            match gfx.card("pilots", "lukeskywalker") {
                CardTex::Ready(t) => {
                    w::card_image(ui, t, full_w, Crop::Full);
                }
                CardTex::Loading => {
                    w::card_placeholder(ui, vec2(full_w, full_w * 700.0 / 503.0), |_| {});
                }
                CardTex::Missing => {
                    w::card_placeholder(ui, vec2(full_w, 300.0), |ui| {
                        ui.spacing_mut().item_spacing.y = th.sp.xs;
                        ui.label(
                            RichText::new("\u{2022}Luke Skywalker")
                                .font(th.heading())
                                .color(th.col.text),
                        );
                        ui.label(
                            RichText::new("Red Five")
                                .italics()
                                .font(th.small())
                                .color(th.col.text_muted),
                        );
                        ui.label(
                            RichText::new("Initiative 5 \u{b7} T-65 X-wing \u{b7} 6 pts")
                                .font(th.small())
                                .color(th.col.text_muted),
                        );
                        w::divider_h(ui);
                        ui.label(
                            RichText::new(
                                "After you become the defender (before dice are rolled), you may \
                                 recover 1 Force.",
                            )
                            .font(th.body())
                            .color(th.col.text),
                        );
                        ui.add_space(th.sp.xs);
                        ui.label(
                            RichText::new("Text view: the pack has no card images.")
                                .font(th.small())
                                .color(th.col.text_faint),
                        );
                    });
                }
            }
            let col_w = (full_w - th.sp.sm) * 0.5;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = th.sp.sm;
                for (key, crop, name, text) in [
                    (
                        "r2d2",
                        Crop::Left,
                        "R2-D2",
                        "After you reveal your dial, you may spend 1 charge and gain 1 disarm \
                         token to recover 1 shield.",
                    ),
                    (
                        "servomotorsfoils",
                        Crop::Right,
                        "Servomotor S-foils (Open)",
                        "Before you activate, you may flip this card.",
                    ),
                ] {
                    ui.vertical(|ui| {
                        ui.set_width(col_w);
                        match gfx.card("upgrades", key) {
                            CardTex::Ready(t) => {
                                w::card_image(ui, t, col_w, crop);
                            }
                            CardTex::Loading => {
                                w::card_placeholder(ui, vec2(col_w, col_w / 0.835), |_| {});
                            }
                            CardTex::Missing => {
                                w::card_placeholder(ui, vec2(col_w, 150.0), |ui| {
                                    ui.spacing_mut().item_spacing.y = th.sp.xs;
                                    ui.label(
                                        RichText::new(name)
                                            .font(th.body_strong())
                                            .color(th.col.text),
                                    );
                                    ui.label(
                                        RichText::new(text)
                                            .font(th.small())
                                            .color(th.col.text_muted),
                                    );
                                });
                            }
                        }
                    });
                }
            });
        },
    );
}
