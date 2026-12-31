//! Układ ekranu gry (D3, krok UI.2): jeden zasób [`Layout`] z prostokątami wszystkich regionów,
//! liczony co klatkę z rozmiaru okna w punktach egui (po skali interfejsu), ustawień i stanu
//! zwinięcia. Panele biorą swoje miejsce stąd i nie czytają już nawzajem swoich prostokątów
//! z pamięci egui.
//!
//! ```text
//! +----------------------------------------------------------------------+
//! | top_bar (44)                                                         |
//! +---------+------------------------------------------------+-----------+
//! | queue   | opp_strip                                      | card_dock |
//! | 240     | toasts                                         | 300       |
//! | (44 zw.)|            center (wolny stół)                 | (wysuwany)|
//! |         |      squad_tabs                                |           |
//! | chat /  |      console (do 720 x 200, wysuwana)          |           |
//! | journal |                                                |           |
//! +---------+------------------------------------------------+-----------+
//! ```
//!
//! Region schowany (dok zamknięty, konsola bez statku) ma rozmiar zero
//! i stoi przy swojej krawędzi. Kolumna boczna ma szerokość kolejki, a przy widocznym dzienniku
//! pełne 240 px. Konsola (P-D2) wysuwa się od dołu: przy schowanej zakładki eskadry leżą przy
//! dolnej krawędzi, a w trakcie wysuwania jadą razem z nią ([`compute_open`] dostaje ułamek
//! otwarcia). Toasty (P-D4) stoją w lewym górnym rogu wolnego stołu.

use bevy::prelude::*;
use bevy_egui::egui::{self, Pos2, Rect, Vec2, pos2, vec2};

use super::theme;
use super::widgets::{SHIP_STATUS_H, SHIP_TAB_H};
use crate::data_update::{QueueMode, TableLayout};

/// Szerokość kolejki rozwiniętej i zwiniętej (same numery).
pub const QUEUE_W: f32 = 240.0;
pub const QUEUE_COLLAPSED_W: f32 = 44.0;
/// Próg zwijania kolejki w trybie automatycznym.
pub const NARROW_W: f32 = 1280.0;
/// Dok karty wybranego statku.
pub const DOCK_W: f32 = 300.0;
/// Konsola statku: największa szerokość i wysokość.
pub const CONSOLE_MAX_W: f32 = 720.0;
pub const CONSOLE_H: f32 = 200.0;
/// Zakładki własnej eskadry nad konsolą (plakietka z nazwą, kratki, żetony).
pub const TABS_H: f32 = SHIP_TAB_H;
/// Toasty (P-D4): największa szerokość, udział szerokości wolnego stołu i wysokość stosu
/// (3 komunikaty po najwyżej 2 linie tekstu; ostatni zaczęty w regionie rysuje się cały).
pub const TOASTS_MAX_W: f32 = 340.0;
pub const TOASTS_W_FRAC: f32 = 0.3;
pub const TOASTS_MAX_H: f32 = 200.0;
/// Dziennik: udział wysokości lewej kolumny i granice; kolejka zachowuje co najmniej
/// `QUEUE_MIN_H`.
const JOURNAL_FRAC: f32 = 0.45;
const JOURNAL_MIN_H: f32 = 160.0;
const JOURNAL_MAX_H: f32 = 320.0;
const CHAT_H: f32 = 184.0;
const QUEUE_MIN_H: f32 = 120.0;

/// Co wpływa na układ poza rozmiarem okna.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayoutFlags {
    /// Pełny panel z dziennikiem lub ręcznie rozwinięty czat.
    pub journal: bool,
    pub prefs: TableLayout,
    /// Dok karty wysunięty (jest wybrany statek, a gracz go nie schował).
    pub dock: bool,
    /// Konsola widoczna (wybrany statek albo aktywny widok zastępujący, `Takeover`).
    pub console: bool,
}

impl QueueMode {
    pub(super) fn collapsed(self, width: f32) -> bool {
        match self {
            Self::Auto => width < NARROW_W,
            Self::Full => false,
            Self::Compact => true,
        }
    }
}

/// Prostokąty regionów ekranu gry w punktach egui.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub screen: Rect,
    pub top_bar: Rect,
    /// Nawigacja oraz skróty lub narzędzia nad stołem na ekranie dotykowym.
    pub touch_nav: Rect,
    pub touch_overlay: Rect,
    pub dice: Rect,
    pub queue: Rect,
    /// Kolejka jest zwinięta do samych numerów.
    pub queue_collapsed: bool,
    pub journal: Rect,
    pub opp_strip: Rect,
    pub squad_tabs: Rect,
    /// Widoczna część konsoli (przy schowanej wysokość zero przy dolnej krawędzi).
    pub console: Rect,
    /// Konsola w pełni wysunięta (to samo miejsce bez względu na ułamek otwarcia); panel
    /// rysuje się w tym rozmiarze, przesunięty w dół do [`Layout::console`].
    pub console_slot: Rect,
    pub card_dock: Rect,
    pub toasts: Rect,
    /// Wolny stół między paskiem przeciwnika a zakładkami (toasty, karty stanu pustego,
    /// napis fazy).
    pub center: Rect,
}

impl Default for Layout {
    fn default() -> Self {
        compute(vec2(1280.0, 720.0), LayoutFlags::default())
    }
}

impl Layout {
    /// Prostokąt rysowania panelu konsoli: pełny rozmiar, górą przy widocznej części (w trakcie
    /// wysuwania dół wystaje poza okno).
    pub fn console_panel(&self) -> Rect {
        Rect::from_min_size(self.console.min, self.console_slot.size())
    }

    /// Prostokąty paneli, które zasłaniają stół (wszystko poza `center` i regionem toastów,
    /// który leży w `center`): napisy pod statkami w nich nie są rysowane (P-D5).
    pub fn blocking(&self) -> [Rect; 10] {
        [
            self.top_bar,
            self.touch_nav,
            self.touch_overlay,
            self.dice,
            self.queue,
            self.journal,
            self.opp_strip,
            self.squad_tabs,
            self.console,
            self.card_dock,
        ]
    }

    /// Regiony paneli (bez `screen` i `center`, które je zawierają) z nazwami, do testów
    /// i diagnostyki.
    #[cfg(test)]
    pub fn panels(&self) -> [(&'static str, Rect); 9] {
        [
            ("top_bar", self.top_bar),
            ("dice", self.dice),
            ("queue", self.queue),
            ("journal", self.journal),
            ("opp_strip", self.opp_strip),
            ("squad_tabs", self.squad_tabs),
            ("console", self.console),
            ("card_dock", self.card_dock),
            ("toasts", self.toasts),
        ]
    }
}

/// Prostokąt od `min` do `max`, nigdy odwrócony (za mało miejsca = rozmiar zero).
fn span(min: Pos2, max: Pos2) -> Rect {
    Rect::from_min_max(min, pos2(max.x.max(min.x), max.y.max(min.y)))
}

/// Układ dla okna `size` (punkty egui, czyli piksele logiczne po skali interfejsu), konsola
/// w stanie końcowym wg `flags.console`.
pub fn compute(size: Vec2, flags: LayoutFlags) -> Layout {
    compute_open(size, flags, if flags.console { 1.0 } else { 0.0 })
}

/// Jak [`compute`], z ułamkiem otwarcia konsoli `console_open` (0 schowana .. 1 wysunięta;
/// animację liczy wołający, przy zamrożonym zegarze od razu stan końcowy).
pub fn compute_open(size: Vec2, flags: LayoutFlags, console_open: f32) -> Layout {
    let th = theme::get();
    let m = th.sp.sm;
    let (w, h) = (size.x.max(0.0), size.y.max(0.0));
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
    let top_bar = span(Pos2::ZERO, pos2(w, th.size.top_bar_h.min(h)));
    let y0 = top_bar.max.y + m;
    let y1 = (h - m).max(y0);

    // Lewa kolumna: kolejka, pod nią czat z opcjonalnym dziennikiem.
    let prefs = flags.prefs;
    let queue_collapsed = prefs.queue.collapsed(w);
    let queue_w = if queue_collapsed {
        QUEUE_COLLAPSED_W
    } else {
        QUEUE_W
    };
    let compact_chat = !flags.journal && (queue_collapsed || prefs.compact_chat);
    let chat_w = if compact_chat {
        QUEUE_COLLAPSED_W
    } else {
        QUEUE_W
    };
    let column_w = chat_w.max(queue_w);
    let column_h = y1 - y0;
    // Opcjonalna historia rzutów nie zajmuje miejsca po wyłączeniu.
    let dice_h = (if !prefs.side_dice {
        0.
    } else if column_w < QUEUE_W {
        100.0_f32
    } else {
        142.0_f32
    })
    .min((column_h - QUEUE_MIN_H - m).max(0.0));
    let dice = span(pos2(m, y0), pos2(m + column_w, y0 + dice_h));
    let queue_top = dice.bottom() + if dice_h > 0. { m } else { 0. };
    let panel_h = if flags.journal {
        (column_h * JOURNAL_FRAC).clamp(JOURNAL_MIN_H, JOURNAL_MAX_H)
    } else if compact_chat {
        // Zostaw przycisk czatu z liczbą nowych wiadomości nawet w wąskim oknie.
        QUEUE_COLLAPSED_W
    } else {
        CHAT_H
    }
    .min(y1 - queue_top - m - QUEUE_MIN_H)
    .max(0.0);
    let journal = span(pos2(m, y1 - panel_h), pos2(m + chat_w, y1));
    let queue_bottom = journal.min.y - m;
    let queue = span(pos2(m, queue_top), pos2(m + queue_w, queue_bottom));

    // Prawy dok.
    let card_dock = if flags.dock {
        span(pos2((w - m - DOCK_W).max(0.0), y0), pos2(w - m, y1))
    } else {
        span(pos2(w - m, y0), pos2(w - m, y1))
    };

    // Środek: między lewą kolumną a dokiem.
    let left = m + column_w + m;
    let right = if flags.dock {
        card_dock.min.x - m
    } else {
        w - m
    };
    let mid = span(pos2(left, y0), pos2(right, y1));

    // Nie zasłaniaj skrajnej plakietki uchwytem schowanego doku.
    let handle = if prefs.hide_cards && !flags.dock {
        th.size.control_h + 2. * m
    } else {
        0.
    };
    let opp_h = if prefs.hide_opponent {
        th.size.control_h + 4.
    } else {
        SHIP_STATUS_H
    };
    let opp_strip = span(mid.min, pos2(mid.max.x - handle, (y0 + opp_h).min(y1)));
    // Konsola na dole środka (wysuwana od dołu); zakładki przyklejone nad jej widoczną
    // częścią, przy schowanej przy dolnej krawędzi.
    let console_w = if prefs.wide_console {
        mid.width()
    } else {
        CONSOLE_MAX_W.min(mid.width())
    };
    let room = (mid.height() - opp_strip.height() - TABS_H - 2.0 * m).max(0.0);
    let console_full_h = CONSOLE_H.min(room);
    let console_h = console_full_h * console_open.clamp(0.0, 1.0);
    let (cx0, cx1) = (
        mid.center().x - console_w * 0.5,
        mid.center().x + console_w * 0.5,
    );
    let console_slot = span(pos2(cx0, y1 - console_full_h), pos2(cx1, y1));
    let console = span(pos2(cx0, y1 - console_h), pos2(cx1, y1));
    let squad_tabs = span(
        pos2(console.min.x, (console.min.y - TABS_H).max(opp_strip.max.y)),
        pos2(console.max.x, console.min.y),
    );
    let center = span(
        pos2(mid.min.x, opp_strip.max.y + m),
        pos2(mid.max.x, squad_tabs.min.y - m),
    );
    // Toasty w lewym górnym rogu wolnego stołu (przy kolejce, nad blatem, nie nad matą).
    let toasts_w = TOASTS_MAX_W.min(TOASTS_W_FRAC * center.width());
    let toasts = span(
        center.min,
        pos2(
            center.min.x + toasts_w,
            (center.min.y + TOASTS_MAX_H).min(center.max.y),
        ),
    );
    let mut result = Layout {
        screen,
        top_bar,
        touch_nav: Rect::NOTHING,
        touch_overlay: Rect::NOTHING,
        dice,
        queue,
        queue_collapsed,
        journal,
        opp_strip,
        squad_tabs,
        console,
        console_slot,
        card_dock,
        toasts,
        center,
    };
    if prefs.cards_left {
        // Odbijamy tylko położenie paneli. Tekst i kolejność statków pozostają bez zmian.
        for r in [
            &mut result.dice,
            &mut result.queue,
            &mut result.journal,
            &mut result.card_dock,
            &mut result.opp_strip,
            &mut result.squad_tabs,
            &mut result.console,
            &mut result.console_slot,
            &mut result.center,
        ] {
            (r.min.x, r.max.x) = (w - r.max.x, w - r.min.x);
        }
        result.toasts = Rect::from_min_size(result.center.min, toasts.size());
    }
    for (index, panel) in [
        &mut result.top_bar,
        &mut result.opp_strip,
        &mut result.dice,
        &mut result.queue,
        &mut result.journal,
        &mut result.card_dock,
        &mut result.squad_tabs,
        &mut result.console,
    ]
    .into_iter()
    .enumerate()
    {
        let Some([x, y, width, height]) = prefs.positions[index] else {
            continue;
        };
        if !panel.is_positive() {
            continue;
        }
        let size = egui::vec2(w * width as f32, h * height as f32) / 10000.;
        let size = size.max(panel_min(index)).min(screen.size());
        let origin = (egui::vec2(w * x as f32, h * y as f32) / 10000.).min(screen.size() - size);
        *panel = Rect::from_min_size(origin.to_pos2(), size);
        if index == 7 {
            result.console_slot = *panel;
            panel.set_height(size.y * console_open.clamp(0., 1.));
        }
    }
    result
}

pub(super) fn panel_min(index: usize) -> Vec2 {
    let (x, y) = [
        (700., 44.),
        (240., 50.),
        (180., 110.),
        (44., 110.),
        (160., 130.),
        (250., 180.),
        (240., 50.),
        (510., 185.),
    ][index];
    egui::vec2(x, y)
}

pub(super) fn normalized(rect: Rect, screen: Vec2) -> [u16; 4] {
    let a = rect.min.to_vec2() / screen;
    let b = rect.size() / screen;
    [a.x, a.y, b.x, b.y].map(|v| (v.clamp(0., 1.) * 10000.).round() as u16)
}

/// Stan przejściowy paneli poza zapisanymi preferencjami.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct LayoutState {
    /// Czat rozwinięty z przycisku w wąskiej kolumnie.
    pub chat_open: bool,
    pub slot: Option<crate::data_update::LayoutSlot>,
    /// Nie cofaj wymuszonego otwarcia np. przy koordynacji w kolejnej klatce.
    pub applied_console: Option<(Option<icewing_core::GameId>, bool)>,
    pub touch_hide_queue: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_flags() -> Vec<LayoutFlags> {
        let mut out = Vec::new();
        for journal in [false, true] {
            for queue_collapsed in [false, true] {
                for dock in [false, true] {
                    for console in [false, true] {
                        out.push(LayoutFlags {
                            journal,
                            prefs: TableLayout {
                                queue: if queue_collapsed {
                                    QueueMode::Compact
                                } else {
                                    QueueMode::Auto
                                },
                                ..Default::default()
                            },
                            dock,
                            console,
                        });
                    }
                }
            }
        }
        out
    }

    fn overlap(a: Rect, b: Rect) -> f32 {
        let i = a.intersect(b);
        if i.is_positive() { i.area() } else { 0.0 }
    }

    fn check(size: Vec2, flags: LayoutFlags) -> Layout {
        let l = compute(size, flags);
        let ctx = format!("{size:?} {flags:?}");
        let panels = l.panels();
        for (i, (na, a)) in panels.iter().enumerate() {
            assert!(
                l.screen.contains_rect(*a),
                "{ctx}: {na} {a:?} poza oknem {:?}",
                l.screen
            );
            assert!(
                a.width() >= 0.0 && a.height() >= 0.0,
                "{ctx}: {na} odwrócony"
            );
            for (nb, b) in &panels[i + 1..] {
                assert_eq!(
                    overlap(*a, *b),
                    0.0,
                    "{ctx}: {na} {a:?} nachodzi na {nb} {b:?}"
                );
            }
        }
        // Wolny stół zawiera toasty i nie nachodzi na pozostałe panele.
        assert!(
            l.center.contains_rect(l.toasts),
            "{ctx}: toasty poza środkiem"
        );
        for (n, r) in panels.iter().filter(|(n, _)| *n != "toasts") {
            assert_eq!(overlap(l.center, *r), 0.0, "{ctx}: środek nachodzi na {n}");
        }
        // Toasty w lewym górnym rogu środka (P-D4).
        assert_eq!(
            l.toasts.min, l.center.min,
            "{ctx}: toasty poza lewym górnym rogiem"
        );
        assert!(l.toasts.width() <= TOASTS_MAX_W.min(TOASTS_W_FRAC * l.center.width()) + 1e-3);
        // Zakładki zawsze tuż nad widoczną częścią konsoli, środek tuż nad zakładkami.
        let m = theme::get().sp.sm;
        assert_eq!(l.squad_tabs.max.y, l.console.min.y, "{ctx}");
        assert_eq!(l.center.max.y, l.squad_tabs.min.y - m, "{ctx}");
        assert!(l.console_slot.contains_rect(l.console), "{ctx}");
        if flags.console {
            assert_eq!(l.console, l.console_slot, "{ctx}");
        } else {
            // Schowana konsola: zakładki przy dolnej krawędzi.
            assert_eq!(l.console.height(), 0.0, "{ctx}");
            assert_eq!(l.squad_tabs.max.y, size.y - m, "{ctx}");
            assert_eq!(l.squad_tabs.height(), TABS_H, "{ctx}");
        }
        l
    }

    /// Okna z testów: 720p, Full HD, wąskie, 2560x1440 przy skali 150%.
    const SIZES: [Vec2; 4] = [
        vec2(1280.0, 720.0),
        vec2(1920.0, 1080.0),
        vec2(1024.0, 700.0),
        vec2(1707.0, 960.0),
    ];

    #[test]
    fn normalized_panel_layout_follows_the_viewport_and_keeps_console_size() {
        let size = egui::vec2(1600., 900.);
        let mut flags = LayoutFlags {
            console: true,
            dock: true,
            ..Default::default()
        };
        let rect = Rect::from_min_size(pos2(320., 360.), egui::vec2(640., 225.));
        flags.prefs.positions[7] = Some(normalized(rect, size));
        let layout = compute(size, flags);
        assert_eq!(layout.console_panel(), rect);
        flags.prefs.positions[5] = Some([9999, 9999, 9000, 9000]);
        assert!(
            compute(size, flags)
                .screen
                .contains_rect(compute(size, flags).card_dock)
        );
    }

    #[test]
    fn regions_fit_and_do_not_overlap() {
        for size in SIZES {
            for flags in all_flags() {
                check(size, flags);
            }
        }
    }

    #[test]
    fn custom_layouts_keep_panels_separate_and_release_unused_space() {
        for size in SIZES {
            for mut flags in all_flags() {
                for bits in 0..32 {
                    flags.prefs.cards_left = bits & 1 != 0;
                    flags.prefs.compact_chat = bits & 2 != 0;
                    flags.prefs.side_dice = bits & 4 != 0;
                    flags.prefs.hide_opponent = bits & 8 != 0;
                    flags.prefs.wide_console = bits & 16 != 0;
                    flags.prefs.hide_cards = !flags.dock;
                    let result = check(size, flags);
                    assert_eq!(result.dice.is_positive(), flags.prefs.side_dice);
                    assert_eq!(
                        result.queue.left() > result.center.right(),
                        flags.prefs.cards_left
                    );
                    if flags.prefs.wide_console {
                        assert_eq!(result.console.width(), result.center.width());
                    }
                    if !flags.prefs.side_dice {
                        assert_eq!(result.queue.top(), result.opp_strip.top());
                    }
                }
            }
        }
        let mut flags = LayoutFlags::default();
        flags.prefs.queue = QueueMode::Full;
        assert!(!compute(vec2(1100., 700.), flags).queue_collapsed);
    }

    #[test]
    fn hidden_console_puts_tabs_at_the_bottom_and_they_ride_with_it() {
        for size in SIZES {
            let flags = LayoutFlags {
                dock: true,
                ..LayoutFlags::default()
            };
            let hidden = compute(size, flags);
            let shown = compute(
                size,
                LayoutFlags {
                    console: true,
                    ..flags
                },
            );
            assert_eq!(hidden.squad_tabs.max.y, size.y - theme::get().sp.sm);
            assert!(hidden.center.height() > shown.center.height());
            assert_eq!(hidden.console_slot, shown.console_slot);
            // W połowie wysuwania zakładki są w połowie drogi.
            let half = compute_open(size, flags, 0.5);
            let mid_y = (hidden.squad_tabs.min.y + shown.squad_tabs.min.y) * 0.5;
            assert!((half.squad_tabs.min.y - mid_y).abs() < 1e-3, "{size:?}");
            assert_eq!(compute_open(size, flags, 1.0), shown);
            assert_eq!(compute_open(size, flags, 0.0), hidden);
        }
    }

    #[test]
    fn console_and_dock_fit_at_1280x720() {
        let l = check(
            vec2(1280.0, 720.0),
            LayoutFlags {
                dock: true,
                console: true,
                ..LayoutFlags::default()
            },
        );
        assert_eq!(l.top_bar.height(), 44.0);
        assert_eq!(l.queue.width(), QUEUE_W);
        assert_eq!(l.dice.width(), QUEUE_W);
        assert_eq!(l.dice.height(), 0.);
        assert_eq!(l.queue.top(), l.card_dock.top());
        assert!(!l.queue_collapsed);
        assert_eq!(l.card_dock.width(), DOCK_W);
        assert_eq!(l.console.height(), CONSOLE_H);
        assert_eq!(l.squad_tabs.height(), TABS_H);
        // Przy 1280 konsola jest tylko trochę węższa niż 720.
        assert!(l.console.width() >= 700.0, "{:?}", l.console);
        assert!(l.console.max.y <= 720.0 && l.card_dock.max.x <= 1280.0);
        // Czat pozostaje dostępny po schowaniu dziennika.
        assert_eq!(l.journal.height(), CHAT_H);
        assert_eq!(l.journal.max.y, 712.0);
        assert!(l.queue.max.y < l.journal.min.y);
        // Dok wysunięty, wolny stół między kolejką a dokiem.
        assert!(l.center.min.x >= l.queue.max.x && l.center.max.x <= l.card_dock.min.x);
    }

    #[test]
    fn full_hd_has_full_console_and_journal_under_queue() {
        let l = check(
            vec2(1920.0, 1080.0),
            LayoutFlags {
                journal: true,
                dock: true,
                prefs: TableLayout::default(),
                console: true,
            },
        );
        assert_eq!(l.console.width(), CONSOLE_MAX_W);
        assert!(l.journal.height() >= JOURNAL_MIN_H);
        assert!(l.journal.min.y > l.queue.max.y);
        assert_eq!(l.journal.width(), QUEUE_W);
    }

    #[test]
    fn narrow_window_collapses_queue() {
        let l = check(
            vec2(1024.0, 700.0),
            LayoutFlags {
                dock: true,
                ..LayoutFlags::default()
            },
        );
        assert!(l.queue_collapsed);
        assert_eq!(l.queue.width(), QUEUE_COLLAPSED_W);
        assert_eq!(l.journal.size(), Vec2::splat(QUEUE_COLLAPSED_W));
        assert!(l.console.width() > 500.0);
        assert!(l.console.max.y <= 700.0 && l.card_dock.max.x <= 1024.0);
        // Szeroko i bez zwinięcia przez gracza: rozwinięta.
        let wide = compute(vec2(1280.0, 720.0), LayoutFlags::default());
        assert!(!wide.queue_collapsed);
    }

    #[test]
    fn closed_dock_widens_the_table() {
        let open = compute(
            vec2(1280.0, 720.0),
            LayoutFlags {
                dock: true,
                ..LayoutFlags::default()
            },
        );
        let closed = compute(vec2(1280.0, 720.0), LayoutFlags::default());
        assert_eq!(closed.card_dock.area(), 0.0);
        assert!(closed.center.width() > open.center.width());
        assert_eq!(closed.console.width(), CONSOLE_MAX_W);
    }
}
