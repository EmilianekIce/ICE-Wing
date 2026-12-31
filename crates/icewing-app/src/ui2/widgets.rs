//! Widżety interfejsu w stylu motywu (D8). Każdy widżet maluje się sam (kolory z
//! [`theme`], czasy z [`anim`]), więc wygląd nie zależy od domyślnych wizualiów egui.
//! Przejścia: kolor przycisku przy najechaniu i wciśnięciu, podświetlenie komórki tarczy,
//! przesuwane podkreślenie zakładki i wskaźnik fazy, błysk licznika po zmianie.
//!
//! `Demo` wymusza stan (najechany, wciśnięty) bez kursora: tylko galeria.

use bevy_egui::egui::{
    self, Align2, Color32, CornerRadius, Frame, Id, Margin, Pos2, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, Widget, epaint::RectShape, pos2, vec2,
};

use super::anim::{self, Flash};
use super::icons::{Sym, UiTex};
use super::theme::{self, Theme};

/// Open Ko-fi only on a deliberate click. Leave the game running in its own tab.
pub(super) fn donate_link(response: Response) -> bool {
    let response = response.on_hover_text("Support ICE-Wing on Ko-fi");
    if !response.clicked() {
        return false;
    }
    let url = crate::text::DONATE_URL;
    #[cfg(not(target_arch = "wasm32"))]
    response.ctx.open_url(egui::OpenUrl::new_tab(url));
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let _ = window.open_with_url_and_target_and_features(url, "_blank", "noopener,noreferrer");
    }
    true
}

/// Return true when the calling widget should display its own confirmation.
/// On touch screens the launcher confirms asynchronously or offers manual copy.
pub(super) fn copy_text(ui: &Ui, text: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    if crate::mobile::touch_ui() {
        crate::web::copy(text);
        return false;
    }
    ui.ctx().copy_text(text.to_owned());
    true
}

/// Desktop reads immediately. The browser resolves its permission prompt
/// asynchronously and returns the result only to the requesting field.
pub fn pasted_text(
    clipboard: &mut bevy_egui::EguiClipboard,
    field: &str,
    clicked: bool,
) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = clipboard;
        crate::web::paste(field, clicked)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = field;
        clicked.then(|| clipboard.get_text().unwrap_or_default())
    }
}

// --- Stany i kolory ---------------------------------------------------------------------------

/// Stan wymuszony w galerii.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Demo {
    Hover,
    Press,
}

/// Postęp najechania i wciśnięcia (0..1, płynnie).
fn interaction(ui: &Ui, resp: &Response, demo: Option<Demo>) -> (f32, f32) {
    let th = theme::of(ui);
    let hovered = demo.is_some() || resp.hovered();
    let pressed = demo == Some(Demo::Press) || resp.is_pointer_button_down_on();
    let h = anim::open_for(ui.ctx(), resp.id.with("hover"), hovered, th.dur.fast);
    let p = anim::open_for(ui.ctx(), resp.id.with("press"), pressed, th.dur.fast);
    (h, p)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

fn text_galley(
    ui: &Ui,
    text: &str,
    font: egui::FontId,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout_no_wrap(text.to_string(), font, color)
}

/// Napis sekcji: drobne wersaliki z rozstrzeleniem.
pub fn caption_text(ui: &Ui, text: &str) -> RichText {
    let th = theme::of(ui);
    RichText::new(text.to_uppercase())
        .font(th.small_strong())
        .color(th.col.text_faint)
        .extra_letter_spacing(0.7)
}

pub fn caption(ui: &mut Ui, text: &str) -> Response {
    let t = caption_text(ui, text);
    ui.label(t)
}

/// Tekst drugorzędny (mniejszy, przygaszony).
pub fn muted(ui: &mut Ui, text: &str) -> Response {
    let th = theme::of(ui);
    ui.label(
        RichText::new(text)
            .font(th.small())
            .color(th.col.text_muted),
    )
}

// --- Ramki ----------------------------------------------------------------------------------

/// No continuous progress animation on touch screens.
pub fn busy(ui: &mut Ui) {
    if crate::mobile::touch_ui() {
        let (r, _) = ui.allocate_exact_size(vec2(12., 16.), egui::Sense::hover());
        ui.painter()
            .circle_filled(r.center(), 3., theme::of(ui).col.accent);
    } else {
        ui.spinner();
    }
}

/// Rama panelu nad stołem.
pub fn panel_frame(th: &Theme) -> Frame {
    Frame::new()
        .fill(th.col.panel)
        .stroke(th.border_stroke())
        .corner_radius(th.panel_radius())
        .shadow(th.panel_shadow())
        .inner_margin(Margin::same(th.sp.md as i8))
}

/// A floating panel keeps its natural size until the corner is dragged.
/// Fixed-width card controls remain reachable through the scroll area.
pub(super) fn floating(ui: &mut Ui, frame: Frame, content: impl FnOnce(&mut Ui)) {
    if crate::mobile::touch_ui() {
        frame.show(ui, content);
        return;
    }
    let id = ui.id().with("floating_size");
    let size = ui.data(|d| d.get_temp::<Vec2>(id));
    let bounds = (ui.ctx().content_rect().size() - frame.total_margin().sum()).max(Vec2::splat(1.));
    let response = frame.show(ui, |ui| {
        if let Some(size) = size {
            let size = size.min(bounds);
            ui.set_min_size(size);
            ui.set_max_size(size);
            egui::ScrollArea::both()
                .auto_shrink([false, false])
                .show(ui, content);
        } else {
            content(ui);
        }
    });
    let grip = Rect::from_min_max(
        response.response.rect.max - Vec2::splat(12.),
        response.response.rect.max,
    );
    let resize = ui
        .interact(grip, id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
    ui.painter().line_segment(
        [grip.left_bottom(), grip.right_top()],
        Stroke::new(1.5, theme::of(ui).col.border_strong),
    );
    if resize.double_clicked() {
        ui.data_mut(|d| d.remove::<Vec2>(id));
    } else if resize.dragged() {
        let next = (response.response.rect.size() - frame.total_margin().sum()
            + resize.drag_delta())
        .max(vec2(150., 72.))
        .min(bounds);
        ui.data_mut(|d| d.insert_temp(id, next));
    }
}

/// Panel w stałym prostokącie ekranu (prostokąty liczy `Layout`, UI.2).
pub fn panel_at<R>(
    ctx: &egui::Context,
    id: Id,
    rect: Rect,
    frame: Frame,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::Area::new(id)
        .fixed_pos(rect.min)
        .constrain(false)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let inner = rect.size() - frame.total_margin().sum();
            frame
                .show(ui, |ui| {
                    ui.set_min_size(inner);
                    ui.set_max_size(inner);
                    add(ui)
                })
                .inner
        })
        .inner
}

/// Pionowa kreska oddzielająca.
pub fn divider_v(ui: &mut Ui, height: f32) {
    let th = theme::of(ui);
    let (r, _) = ui.allocate_exact_size(vec2(1.0, height), Sense::hover());
    ui.painter().rect_filled(r, 0.0, th.col.border);
}

/// Pozioma kreska oddzielająca.
pub fn divider_h(ui: &mut Ui) {
    let th = theme::of(ui);
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, th.col.border);
}

// --- Glify wektorowe ---------------------------------------------------------------------------

/// Proste glify rysowane kreską (bez czcionki ikon).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Book,
    Menu,
    Close,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronDown,
    Check,
    Plus,
    Minus,
    Undo,
    Sliders,
    Dot,
    Ring,
}

/// Maluje glif w kwadracie `rect`.
pub fn paint_glyph(painter: &egui::Painter, rect: Rect, glyph: Glyph, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.5;
    let st = Stroke::new((s * 0.16).clamp(1.3, 2.0), color);
    let p = |x: f32, y: f32| pos2(c.x + x * s, c.y + y * s);
    match glyph {
        Glyph::Book => {
            for side in [-1., 1.] {
                painter.add(Shape::line(
                    vec![
                        p(0., -0.46),
                        p(side * 0.35, -0.61),
                        p(side * 0.80, -0.61),
                        p(side * 0.80, 0.46),
                        p(side * 0.35, 0.46),
                        p(0., 0.61),
                    ],
                    st,
                ));
            }
            painter.line_segment([p(0., -0.46), p(0., 0.61)], st);
        }
        Glyph::Menu => {
            for y in [-0.5, 0.0, 0.5] {
                painter.line_segment([p(-0.65, y), p(0.65, y)], st);
            }
        }
        Glyph::Close => {
            painter.line_segment([p(-0.5, -0.5), p(0.5, 0.5)], st);
            painter.line_segment([p(0.5, -0.5), p(-0.5, 0.5)], st);
        }
        Glyph::ChevronLeft => {
            painter.add(Shape::line(
                vec![p(0.25, -0.5), p(-0.25, 0.0), p(0.25, 0.5)],
                st,
            ));
        }
        Glyph::ChevronRight => {
            painter.add(Shape::line(
                vec![p(-0.25, -0.5), p(0.25, 0.0), p(-0.25, 0.5)],
                st,
            ));
        }
        Glyph::ChevronUp => {
            painter.add(Shape::line(
                vec![p(-0.5, 0.25), p(0.0, -0.25), p(0.5, 0.25)],
                st,
            ));
        }
        Glyph::ChevronDown => {
            painter.add(Shape::line(
                vec![p(-0.5, -0.25), p(0.0, 0.25), p(0.5, -0.25)],
                st,
            ));
        }
        Glyph::Check => {
            painter.add(Shape::line(
                vec![p(-0.55, 0.0), p(-0.15, 0.4), p(0.55, -0.4)],
                st,
            ));
        }
        Glyph::Plus => {
            painter.line_segment([p(-0.55, 0.0), p(0.55, 0.0)], st);
            painter.line_segment([p(0.0, -0.55), p(0.0, 0.55)], st);
        }
        Glyph::Minus => {
            painter.line_segment([p(-0.55, 0.0), p(0.55, 0.0)], st);
        }
        Glyph::Undo => {
            // Łuk od lewej góry przez prawo do dołu i grot przy początku.
            let pts: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI * (-0.95 + 1.35 * i as f32 / 12.0);
                    p(0.5 * a.cos() + 0.05, 0.5 * a.sin() + 0.1)
                })
                .collect();
            let start = pts[0];
            painter.add(Shape::line(pts, st));
            painter.add(Shape::line(
                vec![
                    pos2(start.x - 0.05 * s, start.y - 0.45 * s),
                    start,
                    pos2(start.x + 0.42 * s, start.y - 0.05 * s),
                ],
                st,
            ));
        }
        Glyph::Sliders => {
            for (y, x) in [(-0.45, 0.25), (0.0, -0.3), (0.45, 0.1)] {
                painter.line_segment([p(-0.65, y), p(0.65, y)], st);
                painter.circle_filled(p(x, y), s * 0.16, color);
            }
        }
        Glyph::Dot => {
            painter.circle_filled(c, s * 0.4, color);
        }
        Glyph::Ring => {
            painter.circle_stroke(c, s * 0.38, st);
        }
    }
}

/// Statystyka statku z licznikiem (Moc, ładunki). Kadłub i tarcze to kratki ([`health_bar`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stat {
    Charge,
    Force,
}

impl Stat {
    pub fn color(self, th: &Theme) -> Color32 {
        match self {
            Stat::Charge => th.col.charge,
            Stat::Force => th.col.force,
        }
    }

    pub fn sym(self) -> Sym {
        match self {
            Stat::Charge => Sym::Charge,
            Stat::Force => Sym::Force,
        }
    }
}

/// Maluje symbol X-Wing wyśrodkowany w `rect` (wysokość = rozmiar glifu) czcionką symboli
/// z paczki; bez niej krótki tekst zastępczy w tym samym kolorze.
pub fn paint_sym(painter: &egui::Painter, rect: Rect, sym: Sym, color: Color32) {
    if matches!(sym, Sym::Knowledge | Sym::Supply) {
        let c = rect.center();
        let r = rect.width().min(rect.height()) * 0.41;
        let stroke = Stroke::new((r * 0.19).max(1.), color);
        if sym == Sym::Knowledge {
            painter.circle_stroke(c, r, stroke);
            let d = r * 0.69;
            painter.add(Shape::closed_line(
                vec![
                    c - vec2(d, 0.),
                    c - vec2(0., d),
                    c + vec2(d, 0.),
                    c + vec2(0., d),
                ],
                stroke,
            ));
            painter.circle_filled(c, r * 0.18, color);
        } else {
            let h = r * 0.78;
            painter.rect_stroke(
                Rect::from_center_size(c, vec2(r, h) * 2.),
                1.,
                stroke,
                StrokeKind::Middle,
            );
            for x in [-r * 0.56, r * 0.56] {
                painter.line_segment([c + vec2(x, -h), c + vec2(x, h)], stroke);
            }
            painter.circle_filled(c, r * 0.24, color);
        }
        return;
    }
    let th = theme::get();
    let (ch, fallback) = sym.glyph();
    if theme::symbols_ready(painter.ctx()) {
        // Celownik jest szerszy niż pozostałe glify. Środkuj sam rysunek,
        // aby obie połówki miały ten sam środek i odstęp od sąsiadów.
        if matches!(sym, Sym::TokenLock | Sym::TokenLocked) {
            let size = rect.height().min(rect.width()) * 0.92;
            let g = painter.layout_no_wrap(ch.to_string(), theme::symbol_font(size), color);
            if g.mesh_bounds.is_positive() {
                painter.galley(rect.center() - g.mesh_bounds.center().to_vec2(), g, color);
                return;
            }
        }
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            ch,
            theme::symbol_font(rect.height()),
            color,
        );
    } else {
        let size = (rect.height() * 0.55).clamp(8.0, 13.0);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            fallback,
            th.font_strong(size),
            color,
        );
    }
}

/// Kolor żetonu wg rodzaju (jak w grze): zielone pozytywne, czerwone negatywne, pomarańczowe
/// efekty (jonowe, zakłócenie, wiązka, rozbrojenie).
pub fn token_color(th: &Theme, sym: Sym) -> Color32 {
    match sym {
        Sym::Dial(_, _, d) => th.difficulty(d),
        Sym::TokenFocus
        | Sym::TokenEvade
        | Sym::TokenCalculate
        | Sym::TokenReinforceFore
        | Sym::TokenReinforceAft => th.col.success,
        Sym::TokenStress
        | Sym::TokenStrain
        | Sym::TokenDeplete
        | Sym::TokenLocked
        | Sym::TokenCrit => th.col.danger,
        Sym::TokenIon | Sym::TokenJam | Sym::TokenTractor | Sym::TokenDisarm => th.col.orange_token,
        Sym::TokenCloak | Sym::TokenLock => th.col.info,
        Sym::Knowledge => Color32::from_rgb(79, 227, 206),
        Sym::Supply => th.col.warning,
        _ => th.col.text,
    }
}

// --- Klawisz ------------------------------------------------------------------------------------

fn keycap_size(ui: &Ui, key: &str) -> (std::sync::Arc<egui::Galley>, Vec2) {
    let th = theme::of(ui);
    let g = text_galley(ui, key, th.font_strong(10.0), Color32::PLACEHOLDER);
    let size = vec2((g.size().x + 10.0).max(18.0), 18.0);
    (g, size)
}

fn paint_keycap(
    ui: &Ui,
    rect: Rect,
    galley: std::sync::Arc<egui::Galley>,
    fill: Color32,
    edge: Color32,
    text: Color32,
) {
    let th = theme::of(ui);
    let r = CornerRadius::same(th.r.small);
    let p = ui.painter();
    // Dolna krawędź grubsza: wygląda jak klawisz.
    p.rect_filled(rect, r, edge);
    p.rect_filled(
        Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - 2.0)),
        r,
        fill,
    );
    let pos = pos2(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - 1.0 - galley.size().y * 0.5,
    );
    p.galley(pos, galley, text);
}

/// Podpowiedź klawisza (`Space`, `Ctrl+Z`).
pub fn keycap(ui: &mut Ui, key: &str) -> Response {
    let th = theme::of(ui);
    let (g, size) = keycap_size(ui, key);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    paint_keycap(
        ui,
        rect,
        g,
        th.col.raised,
        th.col.border_strong,
        th.col.text_muted,
    );
    resp
}

// --- Przyciski ----------------------------------------------------------------------------------

/// Rodzaj przycisku: główny (jeden na ekranie), drugorzędny, bez tła, niebezpieczny.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Przycisk motywu. Wyłączony przycisk pokazuje powód po najechaniu.
#[must_use = "dodaj przez ui.add(...)"]
pub struct Button<'a> {
    kind: Kind,
    text: &'a str,
    sym: Option<(Sym, Color32)>,
    /// Symbol za tekstem zamiast przed nim (`Execute 3` + manewr).
    sym_after: bool,
    glyph: Option<Glyph>,
    key: Option<&'a str>,
    disabled: Option<&'a str>,
    small: bool,
    selected: bool,
    min_width: f32,
    demo: Option<Demo>,
}

pub fn button(kind: Kind, text: &str) -> Button<'_> {
    Button {
        kind,
        text,
        sym: None,
        sym_after: false,
        glyph: None,
        key: None,
        disabled: None,
        small: false,
        selected: false,
        min_width: 0.0,
        demo: None,
    }
}

impl<'a> Button<'a> {
    /// Symbol X-Wing przed tekstem w danym kolorze (akcja: biały, czerwony, fioletowy).
    pub fn sym(mut self, sym: Sym, color: Color32) -> Self {
        self.sym = Some((sym, color));
        self
    }

    /// Symbol za tekstem (manewr po prędkości: `Execute 3` + strzałka).
    pub fn sym_after(mut self, sym: Sym, color: Color32) -> Self {
        self.sym = Some((sym, color));
        self.sym_after = true;
        self
    }

    pub fn glyph(mut self, glyph: Glyph) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Klawisz skrótu na przycisku.
    pub fn key(mut self, key: &'a str) -> Self {
        self.key = Some(key);
        self
    }

    /// Wyłączony z powodem (pokazywanym po najechaniu).
    pub fn disabled(mut self, reason: Option<&'a str>) -> Self {
        self.disabled = reason;
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Przełącznik w stanie włączonym.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }

    pub fn demo(mut self, demo: Option<Demo>) -> Self {
        self.demo = demo;
        self
    }
}

/// Kolory przycisku w spoczynku, przy najechaniu, przy wciśnięciu: (tło, ramka, tekst).
fn button_colors(th: &Theme, kind: Kind, selected: bool) -> [(Color32, Color32, Color32); 3] {
    let c = &th.col;
    if selected {
        return [
            (c.accent_soft, c.accent, c.accent),
            (c.accent_soft, c.accent_hover, c.accent_hover),
            (c.accent_soft, c.accent_pressed, c.accent_pressed),
        ];
    }
    match kind {
        Kind::Primary => [
            (c.accent, c.accent, c.on_accent),
            (c.accent_hover, c.accent_hover, c.on_accent),
            (c.accent_pressed, c.accent_pressed, c.on_accent),
        ],
        Kind::Secondary => [
            (c.raised, c.border, c.text),
            (c.hover, c.border_strong, c.text),
            (c.pressed, c.border_strong, c.text),
        ],
        Kind::Ghost => [
            (Color32::TRANSPARENT, Color32::TRANSPARENT, c.text_muted),
            (c.hover, Color32::TRANSPARENT, c.text),
            (c.pressed, Color32::TRANSPARENT, c.text),
        ],
        Kind::Danger => [
            (c.danger_soft, c.danger.gamma_multiply(0.6), c.danger_hover),
            (c.danger, c.danger, c.text),
            (c.danger.gamma_multiply(0.85), c.danger, c.text),
        ],
    }
}

impl Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let th = theme::of(ui);
        let h = if self.small {
            th.size.control_h_small
        } else {
            th.size.control_h
        };
        let pad = if self.small { th.sp.sm } else { th.sp.md };
        let font = if self.small {
            th.small_strong()
        } else {
            th.body_strong()
        };
        let galley = text_galley(ui, self.text, font, Color32::PLACEHOLDER);
        let icon_w = if self.sym.is_some() || self.glyph.is_some() {
            th.size.icon
        } else {
            0.0
        };
        let key = self
            .key
            .filter(|_| !crate::mobile::touch_ui())
            .map(|k| keycap_size(ui, k));
        let mut w = pad * 2.0 + galley.size().x;
        if icon_w > 0.0 {
            w += icon_w + if self.text.is_empty() { 0.0 } else { 6.0 };
        }
        if let Some((_, ks)) = &key {
            w += ks.x + th.sp.sm;
        }
        let sense = if self.disabled.is_some() {
            Sense::hover()
        } else {
            Sense::click()
        };
        let (rect, resp) = ui.allocate_exact_size(vec2(w.max(self.min_width), h), sense);
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let [rest, hov, prs] = button_colors(th, self.kind, self.selected);
        let (ht, pt) = if self.disabled.is_some() {
            (0., 0.)
        } else {
            interaction(ui, &resp, self.demo)
        };
        let (fill, stroke, text) = if self.disabled.is_some() {
            let c = &th.col;
            let fill = match self.kind {
                Kind::Ghost => Color32::TRANSPARENT,
                _ => c.raised.gamma_multiply(0.7),
            };
            (fill, c.border.gamma_multiply(0.7), c.text_faint)
        } else {
            (
                mix(mix(rest.0, hov.0, ht), prs.0, pt),
                mix(mix(rest.1, hov.1, ht), prs.1, pt),
                mix(mix(rest.2, hov.2, ht), prs.2, pt),
            )
        };
        // Pozycja hitboxa nie zależy od animacji, także przy krawędzi panelu.
        let rect = rect
            .shrink(0.65 * pt)
            .translate(vec2(0., pt - 0.8 * ht * (1.0 - pt)));
        let painter = ui.painter();
        painter.add(RectShape::new(
            rect,
            th.control_radius(),
            fill,
            Stroke::new(1.0, stroke),
            StrokeKind::Inside,
        ));
        if self.kind != Kind::Primary && ht > 0. {
            painter.rect_stroke(
                rect,
                th.control_radius(),
                Stroke::new(1.5, anim::fade(th.col.accent_hover, ht)),
                StrokeKind::Inside,
            );
        }
        if self.disabled.is_none() && (self.kind == Kind::Primary || ht > 0.) {
            let alpha = if self.kind == Kind::Primary {
                0.35
            } else {
                ht * 0.2
            };
            painter.hline(
                rect.left() + 6.0..=rect.right() - 6.0,
                rect.top() + 1.0,
                Stroke::new(1.0, anim::fade(Color32::WHITE, alpha * (1.0 - pt))),
            );
        }
        let content_w = w - pad * 2.0;
        let mut x = rect.center().x - content_w * 0.5;
        let cy = rect.center().y;
        let gap = if self.text.is_empty() { 0.0 } else { 6.0 };
        let paint_icon = |x: f32| {
            let ir = Rect::from_center_size(pos2(x + icon_w * 0.5, cy), Vec2::splat(icon_w));
            if let Some((sym, col)) = self.sym {
                let col = if self.disabled.is_some() {
                    col.gamma_multiply(0.4)
                } else {
                    col
                };
                paint_sym(painter, ir, sym, col);
            } else if let Some(g) = self.glyph {
                paint_glyph(painter, ir.shrink(2.0), g, text);
            }
        };
        if icon_w > 0.0 && !self.sym_after {
            paint_icon(x);
            x += icon_w + gap;
        }
        let gs = galley.size();
        painter.galley(pos2(x, cy - gs.y * 0.5), galley, text);
        x += gs.x;
        if icon_w > 0.0 && self.sym_after {
            x += gap;
            paint_icon(x);
            x += icon_w;
        }
        if let Some((kg, ks)) = key {
            let kr = Rect::from_center_size(pos2(x + th.sp.sm + ks.x * 0.5, cy), ks);
            let (kf, ke, kt) = match (self.kind, self.disabled.is_some()) {
                (Kind::Primary, false) => (
                    th.col.on_accent.gamma_multiply(0.14),
                    th.col.on_accent.gamma_multiply(0.3),
                    th.col.on_accent.gamma_multiply(0.8),
                ),
                _ => (th.col.sunken, th.col.border_strong, th.col.text_faint),
            };
            paint_keycap(ui, kr, kg, kf, ke, kt);
        }
        match self.disabled {
            Some(reason) => reason_tooltip(resp, reason),
            None => resp.on_hover_cursor(egui::CursorIcon::PointingHand),
        }
    }
}

/// Kwadratowy przycisk z glifem (bez tła w spoczynku) i podpowiedzią.
pub fn icon_button(ui: &mut Ui, glyph: Glyph, tip: &str) -> Response {
    icon_button_demo(ui, glyph, tip, None)
}

pub fn icon_button_demo(ui: &mut Ui, glyph: Glyph, tip: &str, demo: Option<Demo>) -> Response {
    let th = theme::of(ui);
    let side = th.size.control_h;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let (ht, pt) = interaction(ui, &resp, demo);
    let c = &th.col;
    let fill = mix(mix(Color32::TRANSPARENT, c.hover, ht), c.pressed, pt);
    let fg = mix(c.text_muted, c.text, ht);
    let painter = ui.painter();
    painter.rect_filled(rect, th.control_radius(), fill);
    if ht > 0. {
        painter.rect_stroke(
            rect,
            th.control_radius(),
            Stroke::new(1.2, anim::fade(c.accent_hover, ht)),
            StrokeKind::Inside,
        );
    }
    let inner = Rect::from_center_size(rect.center(), Vec2::splat(th.size.icon + ht * 2.));
    paint_glyph(painter, inner.shrink(2.0), glyph, fg);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// Powód wyłączenia po najechaniu (te same teksty co `rules::check`).
pub fn reason_tooltip(resp: Response, reason: &str) -> Response {
    resp.on_hover_ui(|ui| {
        let th = theme::of(ui);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 3.0, th.col.warning);
            ui.add(
                egui::Label::new(RichText::new(reason).font(th.body()).color(th.col.text)).wrap(),
            );
        });
    })
}

// --- Plakietki ----------------------------------------------------------------------------------

/// Plakietka (pigułka) z tekstem i opcjonalną kropką koloru.
pub fn chip(ui: &mut Ui, text: &str, dot: Option<Color32>) -> Response {
    let th = theme::of(ui);
    let g = text_galley(ui, text, th.small_strong(), th.col.text_muted);
    let dot_w = if dot.is_some() { 12.0 } else { 0.0 };
    let size = vec2(g.size().x + dot_w + th.sp.md * 2.0 - 2.0, th.size.chip_h);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let r = CornerRadius::same((th.size.chip_h * 0.5) as u8);
    p.add(RectShape::new(
        rect,
        r,
        th.col.raised,
        th.border_stroke(),
        StrokeKind::Inside,
    ));
    let mut x = rect.min.x + th.sp.md - 1.0;
    if let Some(c) = dot {
        p.circle_filled(pos2(x + 3.5, rect.center().y), 3.5, c);
        x += dot_w;
    }
    p.galley(
        pos2(x, rect.center().y - g.size().y * 0.5),
        g,
        th.col.text_muted,
    );
    resp
}

/// Plakietka licznika z błyskiem podanym wprost (galeria).
pub fn counter_chip_flash(
    ui: &mut Ui,
    stat: Stat,
    value: i32,
    max: i32,
    editable: bool,
    flash: Flash,
) -> Response {
    let th = theme::of(ui);
    let color = stat.color(th);
    let val = text_galley(ui, &value.to_string(), th.body_strong(), th.col.text);
    let rest = text_galley(ui, &format!("/{max}"), th.small(), th.col.text_faint);
    let w = 12.0 + 6.0 + val.size().x + rest.size().x + th.sp.sm * 2.0;
    let sense = if editable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, th.size.chip_h), sense);
    let (ht, _) = interaction(ui, &resp, None);
    // Odzysk błyska na zielono, wydanie kolorem statystyki.
    let flash_col = if flash.rising { th.col.success } else { color };
    let base = if editable {
        mix(th.col.raised, th.col.hover, ht)
    } else {
        th.col.raised
    };
    let fill = mix(base, flash_col.gamma_multiply(0.55), flash.strength);
    let stroke = mix(th.col.border, flash_col, flash.strength);
    let p = ui.painter();
    p.add(RectShape::new(
        rect,
        th.control_radius(),
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    ));
    let cy = rect.center().y;
    let x = rect.min.x + th.sp.sm;
    paint_sym(
        p,
        Rect::from_center_size(pos2(x + 6.0, cy), Vec2::splat(14.0)),
        stat.sym(),
        color,
    );
    let vx = x + 18.0;
    let vs = val.size();
    p.galley(pos2(vx, cy - vs.y * 0.5), val, th.col.text);
    let rs = rest.size();
    p.galley(
        pos2(vx + vs.x, cy - rs.y * 0.5 + 1.0),
        rest,
        th.col.text_faint,
    );
    if editable {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

// --- Jednostki: kadłub, tarcze, Moc, ładunki -----------------------------------------------------
//
// Decyzja użytkownika (2026-12-02, zastępuje kratki z bramki UI.1): "Ta moc to nie pasek, ale
// zrób po sztuce tej ikonki per ilość, a zużyte są czerwone. Tak samo z jakimiś chargami itd.
// Z tarczami i uszkodzeniami zrób tak samo per sztuka". Każdy punkt to jeden glif z czcionki
// symboli (jak na kartach): dostępny w kolorze statystyki, zużyty albo stracony czerwony na
// swoim miejscu (nie znika). Bez paczki prosta figura. Liczby tylko w podpowiedzi.

/// Rodzaj jednostki.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    Hull,
    Shield,
    Force,
    Charge,
}

impl Unit {
    /// Kolor dostępnej jednostki (jak na kartach).
    pub fn color(self, th: &Theme) -> Color32 {
        match self {
            Unit::Hull => th.col.hull,
            Unit::Shield => th.col.shield,
            Unit::Force => th.col.force,
            Unit::Charge => th.col.charge,
        }
    }

    pub fn sym(self) -> Sym {
        match self {
            Unit::Hull => Sym::Hull,
            Unit::Shield => Sym::Shield,
            Unit::Force => Sym::Force,
            Unit::Charge => Sym::Charge,
        }
    }

    /// Nazwa w podpowiedzi.
    pub fn name(self) -> &'static str {
        match self {
            Unit::Hull => "Hull",
            Unit::Shield => "Shields",
            Unit::Force => "Force",
            Unit::Charge => "Charges",
        }
    }
}

impl From<Stat> for Unit {
    fn from(s: Stat) -> Self {
        match s {
            Stat::Charge => Unit::Charge,
            Stat::Force => Unit::Force,
        }
    }
}

/// Grupa jednostek: rodzaj, dostępne, wszystkie.
pub type UnitGroup = (Unit, i32, i32);

/// Układ jednostek: jeden rząd albo dwa (gdy w jednym glif byłby mniejszy niż `unit_min`),
/// rozmiar glifu (kwadrat).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitsLayout {
    pub rows: u8,
    pub size: f32,
    /// Jednostek w rzędzie (przy dwóch rzędach).
    pub per_row: usize,
}

fn unit_count(groups: &[UnitGroup]) -> (usize, usize) {
    let n: usize = groups.iter().map(|g| g.2.max(0) as usize).sum();
    let non_empty = groups.iter().filter(|g| g.2 > 0).count();
    (n, non_empty)
}

/// Układ grup jednostek w szerokości `width`, glif najwyżej `max` px.
pub fn units_layout(th: &Theme, width: f32, groups: &[UnitGroup], max: f32) -> UnitsLayout {
    let (n, non_empty) = unit_count(groups);
    if n == 0 {
        return UnitsLayout {
            rows: 1,
            size: 0.0,
            per_row: 0,
        };
    }
    let gap = th.size.unit_gap;
    let groups_w = non_empty.saturating_sub(1) as f32 * th.size.unit_group_gap;
    let fit = |k: usize| (width - groups_w - (k as f32 - 1.0) * gap) / k as f32;
    let one = fit(n).min(max);
    if one >= th.size.unit_min || n < 2 {
        return UnitsLayout {
            rows: 1,
            size: one.max(1.0),
            per_row: n,
        };
    }
    let per_row = n.div_ceil(2);
    UnitsLayout {
        rows: 2,
        size: fit(per_row).min((max * 2.0 - gap) * 0.5).max(1.0),
        per_row,
    }
}

/// Wysokość paska jednostek.
pub fn units_height(th: &Theme, width: f32, groups: &[UnitGroup], max: f32) -> f32 {
    let l = units_layout(th, width, groups, max);
    match l.rows {
        2 => l.size * 2.0 + th.size.unit_gap,
        _ => l.size,
    }
}

/// Takie same glify jak na kartach, bez paczki literowe oznaczenia z Sym::glyph.
pub fn paint_unit(p: &egui::Painter, rect: Rect, unit: Unit, color: Color32) {
    paint_sym(p, rect, unit.sym(), color);
}

/// Błysk każdej grupy jednostek po zmianie liczby dostępnych (D7: krótki błysk, czerwony przy
/// spadku kadłuba i tarcz). Klucz błysku to `id` i rodzaj, więc wołający podaje `id` zależne
/// od statku (zmiana pokazywanego statku nie jest zmianą licznika).
pub fn units_flash(ctx: &egui::Context, id: Id, groups: &[UnitGroup]) -> Vec<Flash> {
    groups
        .iter()
        .map(|&(unit, avail, _)| anim::flash(ctx, id.with(("units", unit)), i64::from(avail)))
        .collect()
}

/// Kolor błysku grupy: spadek kadłuba i tarcz czerwony, odzysk zielony, wydanie Mocy
/// i ładunków kolorem rodzaju.
fn flash_color(th: &Theme, unit: Unit, f: Flash) -> Color32 {
    match (unit, f.rising) {
        (_, true) => th.col.success,
        (Unit::Hull | Unit::Shield, false) => th.col.danger,
        (u, false) => u.color(th),
    }
}

/// Maluje grupy jednostek od lewej w `rect` (wysokość z [`units_height`]); dostępne w kolorze
/// rodzaju, zużyte czerwone. `fade` przygasza całość (statek zniszczony). Błysk grup:
/// `flashes` równoległe do `groups` (może być puste), poświata pod glifami grupy
/// i rozjaśnienie glifu, gasnące z siłą błysku.
pub fn paint_units_flash(
    p: &egui::Painter,
    th: &Theme,
    rect: Rect,
    groups: &[UnitGroup],
    max: f32,
    fade: f32,
    flashes: &[Flash],
) {
    let l = units_layout(th, rect.width(), groups, max);
    let gap = th.size.unit_gap;
    let (mut x, mut y) = (rect.min.x, rect.min.y);
    let mut in_row = 0usize;
    let mut first_group = true;
    for (gi, &(unit, avail, total)) in groups.iter().enumerate() {
        if total <= 0 {
            continue;
        }
        if !first_group && in_row > 0 {
            x += th.size.unit_group_gap;
        }
        first_group = false;
        let f = flashes.get(gi).copied().unwrap_or(Flash::NONE);
        let glow = flash_color(th, unit, f);
        for i in 0..total {
            if l.rows == 2 && in_row == l.per_row {
                x = rect.min.x;
                y += l.size + gap;
                in_row = 0;
            }
            let col = if i < avail.clamp(0, total) {
                unit.color(th)
            } else {
                th.col.spent
            };
            let r = Rect::from_min_size(pos2(x, y), Vec2::splat(l.size));
            let col = if f.strength > 0.0 {
                p.rect_filled(
                    r.expand(l.size * 0.18),
                    CornerRadius::same((l.size * 0.3) as u8),
                    glow.gamma_multiply(0.55 * f.strength),
                );
                mix(col, Color32::WHITE, 0.45 * f.strength)
            } else {
                col
            };
            paint_unit(p, r, unit, col.gamma_multiply(fade));
            x += l.size + gap;
            in_row += 1;
        }
    }
}

/// Podpowiedź z liczbami ("Hull 3/4 · Shields 1/2").
pub fn units_tip(groups: &[UnitGroup]) -> String {
    groups
        .iter()
        .filter(|g| g.2 > 0 || g.0 == Unit::Hull)
        .map(|(u, a, t)| format!("{} {a}/{t}", u.name()))
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// Pasek jednostek jako element układu: szerokość `width`, glif najwyżej `max`.
pub fn units_bar(ui: &mut Ui, groups: &[UnitGroup], width: f32, max: f32) -> Response {
    units_bar_flash(ui, None, groups, width, max)
}

/// Jak [`units_bar`]; z `id` grupy błyskają po zmianie liczby ([`units_flash`]).
pub fn units_bar_flash(
    ui: &mut Ui,
    id: Option<Id>,
    groups: &[UnitGroup],
    width: f32,
    max: f32,
) -> Response {
    let th = theme::of(ui);
    let h = units_height(th, width, groups, max);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let flashes = id.map_or_else(Vec::new, |id| units_flash(ui.ctx(), id, groups));
    paint_units_flash(ui.painter(), th, rect, groups, max, 1.0, &flashes);
    resp.on_hover_text(units_tip(groups))
}

/// Jednostki jednego rodzaju (Moc, ładunki ...) w rozmiarze z motywu: `available` z `total`
/// w kolorze, reszta czerwona. Szerokość według liczby (zawija do dwóch rzędów przy wielu).
pub fn unit_pips(ui: &mut Ui, kind: Unit, total: i32, available: i32) -> Response {
    unit_pips_flash(ui, None, kind, total, available)
}

pub(super) fn pips_width(th: &Theme, total: i32) -> f32 {
    let n = total.max(0) as f32;
    n * th.size.unit + (n - 1.).max(0.) * th.size.unit_gap
}

/// Jak [`unit_pips`]; z `id` błysk po zmianie liczby.
pub fn unit_pips_flash(
    ui: &mut Ui,
    id: Option<Id>,
    kind: Unit,
    total: i32,
    available: i32,
) -> Response {
    let th = theme::of(ui);
    let want = pips_width(th, total);
    let width = want.min(ui.available_width().max(th.size.unit));
    units_bar_flash(ui, id, &[(kind, available, total)], width, th.size.unit)
}

/// Podpowiedź kadłuba i tarcz.
pub fn health_tip(hull: (i32, i32), shield: (i32, i32)) -> String {
    units_tip(&[
        (Unit::Hull, hull.0, hull.1),
        (Unit::Shield, shield.0, shield.1),
    ])
}

/// Kadłub i tarcze jako ikony (po jednej na punkt; stracone czerwone) w szerokości `width`.
/// `row_h`: wysokość rzędu ze starego paska kratek; glif ma co najmniej tyle, najwyżej rozmiar
/// z motywu (`size.unit`). Nazwa i parametry zostają dla zgodności z wołającymi.
pub fn health_bar(
    ui: &mut Ui,
    hull: (i32, i32),
    shield: (i32, i32),
    width: f32,
    row_h: f32,
) -> Response {
    let th = theme::of(ui);
    let max = th.size.unit.max(row_h);
    units_bar(
        ui,
        &[
            (Unit::Hull, hull.0, hull.1),
            (Unit::Shield, shield.0, shield.1),
        ],
        width,
        max,
    )
}
/// Inicjatywa statku w kolorze gracza (kwadrat z zaokrągleniem).
pub fn ship_badge(ui: &mut Ui, init: u8, player: u8, side: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    paint_init_badge(ui.painter(), rect, init, player, false);
    resp
}

/// Stan klikalnego żetonu, akcji albo karty (bezpośrednia manipulacja, D2: klik = użycie, bez
/// przycisków "Use ..." i bez pytań).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseState {
    /// Można użyć teraz: klik wykonuje.
    Available,
    /// Nie teraz (przygaszony, powód po najechaniu; klik daje tylko komunikat odmowy).
    Unavailable,
    /// Już użyty w tej rundzie (przygaszony ze znaczkiem).
    Used,
}

/// Klikalny żeton albo akcja: glif symbolu w gnieździe (bez paczki skrót tekstem), liczba przy
/// więcej niż jednym, stan użycia. Kliknięcie dostępnego daje krótki impuls (pierścień
/// rozchodzi się i gaśnie, ikona podskakuje). Podpis tylko po najechaniu.
#[must_use = "pokaż przez .show(ui)"]
pub struct TokenButton<'a> {
    id: Id,
    sym: Sym,
    color: Color32,
    label: &'a str,
    count: u8,
    state: UseState,
    reason: Option<&'a str>,
    side: f32,
    demo: Option<Demo>,
    demo_burst: Option<f32>,
}

/// Klikalny symbol: `sym` w kolorze `color` (akcja: biały, czerwony, fioletowy wg trudności;
/// żeton: kolor rodzaju z [`token_color`]).
pub fn token_button<'a>(id: Id, sym: Sym, color: Color32, label: &'a str) -> TokenButton<'a> {
    TokenButton {
        id,
        sym,
        color,
        label,
        count: 1,
        state: UseState::Available,
        reason: None,
        side: 28.0,
        demo: None,
        demo_burst: None,
    }
}

impl<'a> TokenButton<'a> {
    pub fn count(mut self, count: u8) -> Self {
        self.count = count;
        self
    }

    pub fn state(mut self, state: UseState) -> Self {
        self.state = state;
        self
    }

    /// Powód niedostępności (podpowiedź po najechaniu).
    pub fn reason(mut self, reason: &'a str) -> Self {
        self.reason = Some(reason);
        self
    }

    pub fn side(mut self, side: f32) -> Self {
        self.side = side;
        self
    }

    pub fn demo(mut self, demo: Option<Demo>) -> Self {
        self.demo = demo;
        self
    }

    /// Galeria: impuls użycia zatrzymany w danym postępie.
    pub fn demo_burst(mut self, progress: f32) -> Self {
        self.demo_burst = Some(progress);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let th = theme::of(ui);
        let side = self.side;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        let resp = ui.interact(rect, self.id, Sense::click());
        let available = self.state == UseState::Available;
        let (ht, pt) = if available {
            interaction(ui, &resp, self.demo)
        } else {
            (0.0, 0.0)
        };
        let burst = self
            .demo_burst
            .or_else(|| anim::burst(ui.ctx(), self.id.with("burst"), available && resp.clicked()));
        let b = burst.unwrap_or(0.0);
        let pop = (b * std::f32::consts::PI).sin() * 0.12;
        let scale = 1.0 + 0.06 * ht - 0.06 * pt + pop;
        let c = &th.col;
        let p = ui.painter();
        let center = rect.center();
        let r_base = side * 0.5;
        // Pierścień najechania i impuls użycia.
        if ht > 0.0 {
            p.circle_stroke(
                center,
                r_base * scale + 1.5,
                Stroke::new(1.5, anim::fade(c.accent, ht)),
            );
        }
        if let Some(b) = burst {
            p.circle_stroke(
                center,
                r_base * (1.0 + 0.7 * b),
                Stroke::new(2.0 * (1.0 - b) + 0.5, anim::fade(c.accent, 1.0 - b)),
            );
        }
        let ir = Rect::from_center_size(center, Vec2::splat(side * scale));
        // Gniazdo: ciemne kółko z obwódką, w nim jednokolorowy glif (jak na karcie).
        let (ring, glyph_col) = match self.state {
            UseState::Available => (c.border_strong, self.color),
            UseState::Unavailable => (c.border, self.color.gamma_multiply(0.3)),
            UseState::Used => (c.border, self.color.gamma_multiply(0.45)),
        };
        p.circle(
            center,
            ir.width() * 0.5 - 0.5,
            c.sunken,
            Stroke::new(1.0, ring),
        );
        paint_sym(p, ir.shrink(side * 0.2), self.sym, glyph_col);
        // Znaczek "użyty" i licznik.
        let badge_r = (side * 0.2).clamp(6.0, 8.0);
        if self.state == UseState::Used {
            let bc = pos2(rect.max.x - badge_r + 2.0, rect.max.y - badge_r + 2.0);
            p.circle_filled(bc, badge_r, c.panel.to_opaque());
            let gr = Rect::from_center_size(bc, Vec2::splat(badge_r * 1.5));
            paint_glyph(p, gr, Glyph::Check, c.success);
        }
        if self.count > 1 {
            let bc = pos2(rect.max.x - badge_r + 3.0, rect.min.y + badge_r - 3.0);
            p.circle(
                bc,
                badge_r,
                c.panel.to_opaque(),
                Stroke::new(1.0, c.border_strong),
            );
            p.text(
                bc,
                Align2::CENTER_CENTER,
                self.count.to_string(),
                th.font_strong(badge_r * 1.4),
                c.text,
            );
        }
        let resp = match (self.state, self.reason) {
            (UseState::Available, _) => resp.on_hover_cursor(egui::CursorIcon::PointingHand),
            _ => resp,
        };
        match self.reason.filter(|_| !available) {
            Some(r) => reason_tooltip(resp, r),
            None => resp.on_hover_text(self.label),
        }
    }
}

// --- Zakładki, sekcje, faza ---------------------------------------------------------------------

/// Pasek zakładek z przesuwanym podkreśleniem. Zwraca indeks klikniętej zakładki.
pub fn tab_bar(ui: &mut Ui, id: Id, tabs: &[&str], selected: &mut usize) -> Option<usize> {
    draw_tabs(ui, id, tabs, selected, false)
}

/// Fit every pilot tab on one line and give the shortest labels a full tap target.
pub(super) fn full_width_tab_bar(
    ui: &mut Ui,
    id: Id,
    tabs: &[&str],
    selected: &mut usize,
) -> Option<usize> {
    draw_tabs(ui, id, tabs, selected, true)
}

fn draw_tabs(
    ui: &mut Ui,
    id: Id,
    tabs: &[&str],
    selected: &mut usize,
    stretch: bool,
) -> Option<usize> {
    let th = theme::of(ui);
    let pad = if stretch { 3. } else { th.sp.md };
    let compact = stretch && ui.available_width() < 65. * tabs.len() as f32;
    let font = if compact {
        th.small_strong()
    } else {
        th.body_strong()
    };
    let galleys: Vec<_> = tabs
        .iter()
        .map(|t| text_galley(ui, t, font.clone(), Color32::PLACEHOLDER))
        .collect();
    let mut widths: Vec<f32> = galleys.iter().map(|g| g.size().x + pad * 2.0).collect();
    if stretch && !widths.is_empty() {
        for w in &mut widths {
            *w = w.max(44.);
        }
        let spare = (ui.available_width() - widths.iter().sum::<f32>()).max(0.);
        let extra = spare / widths.len() as f32;
        for w in &mut widths {
            *w += extra;
        }
    }
    let total: f32 = widths.iter().sum();
    let (rect, _) = ui.allocate_exact_size(vec2(total, th.size.tab_h), Sense::hover());
    let mut clicked = None;
    let mut x = rect.min.x;
    let mut sel_x = (rect.min.x, widths.first().copied().unwrap_or(0.0));
    for (i, (g, w)) in galleys.into_iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.min.y), vec2(*w, rect.height()));
        let resp = ui
            .interact(r, id.with(i), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked() {
            clicked = Some(i);
            *selected = i;
        }
        let (ht, _) = interaction(ui, &resp, None);
        let on = anim::open_for(ui.ctx(), id.with(("on", i)), *selected == i, th.dur.normal);
        let col = mix(
            mix(th.col.text_muted, th.col.text, ht),
            th.col.accent_hover,
            on,
        );
        if ht > 0. {
            ui.painter().rect_filled(
                r.shrink(1.),
                th.control_radius(),
                anim::fade(th.col.hover, ht),
            );
        }
        let gs = g.size();
        ui.painter().galley(
            pos2(r.center().x - gs.x * 0.5, r.center().y - gs.y * 0.5 - 1.0),
            g,
            col,
        );
        if *selected == i {
            sel_x = (x, *w);
        }
        x += w;
    }
    // Podkreślenie jedzie do wybranej zakładki.
    let ux = anim::tween(ui.ctx(), id.with("ux"), sel_x.0 - rect.min.x, th.dur.normal);
    let uw = anim::tween(ui.ctx(), id.with("uw"), sel_x.1, th.dur.normal);
    let bar = Rect::from_min_size(
        pos2(rect.min.x + ux + pad * 0.5, rect.max.y - th.size.accent_bar),
        vec2(uw - pad, th.size.accent_bar),
    );
    ui.painter().rect_filled(bar, 1.0, th.col.accent);
    clicked
}

/// Sekcja zwijana: nagłówek wersalikami z obracaną strzałką, treść wsuwana.
pub fn section<R>(
    ui: &mut Ui,
    id: Id,
    title: &str,
    default_open: bool,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let th = theme::of(ui);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let w = ui.available_width();
    let height = if crate::mobile::touch_ui() { 40. } else { 22. };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, height), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        state.toggle(ui);
    }
    let openness = state.openness(ui.ctx());
    let (ht, _) = interaction(ui, &resp, None);
    let col = mix(th.col.text_faint, th.col.text, ht);
    let painter = ui.painter();
    if ht > 0. {
        painter.rect_filled(rect, th.control_radius(), anim::fade(th.col.hover, ht));
    }
    // Strzałka obraca się z prawej (zwinięta) w dół (rozwinięta).
    let c = pos2(rect.min.x + 6.0, rect.center().y);
    let rot = egui::emath::Rot2::from_angle(std::f32::consts::FRAC_PI_2 * openness);
    let pts = [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)]
        .map(|v| c + rot * v)
        .to_vec();
    painter.add(Shape::line(pts, Stroke::new(1.5, col)));
    let label = title.to_uppercase();
    let g = fit_name(painter, &label, th.small_strong(), col, rect.width() - 20.);
    if g.text() != label {
        resp.on_hover_text(title);
    }
    let gs = g.size();
    ui.painter().galley(
        pos2(rect.min.x + 16.0, rect.center().y - gs.y * 0.5),
        g,
        col,
    );
    state.store(ui.ctx());
    state.show_body_unindented(ui, body).map(|r| r.inner)
}

/// Pasek faz z wyróżnioną bieżącą (pigułka jedzie przy zmianie fazy).
pub fn phase_track(ui: &mut Ui, id: Id, phases: &[&str], current: usize) -> Response {
    let th = theme::of(ui);
    let pad = 10.0;
    let sep = 14.0;
    let galleys: Vec<_> = phases
        .iter()
        .map(|t| text_galley(ui, t, th.small_strong(), Color32::PLACEHOLDER))
        .collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + pad * 2.0).collect();
    let total = widths.iter().sum::<f32>() + sep * (phases.len().saturating_sub(1)) as f32;
    let h = th.size.control_h_small;
    let (rect, resp) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
    let mut xs = Vec::with_capacity(phases.len());
    let mut x = rect.min.x;
    for w in &widths {
        xs.push(x);
        x += w + sep;
    }
    let cur = current.min(phases.len().saturating_sub(1));
    let px = anim::tween(
        ui.ctx(),
        id.with("px"),
        xs.get(cur).copied().unwrap_or(x) - rect.min.x,
        th.dur.slow,
    );
    let pw = anim::tween(
        ui.ctx(),
        id.with("pw"),
        widths.get(cur).copied().unwrap_or(0.0),
        th.dur.slow,
    );
    let pill = Rect::from_min_size(pos2(rect.min.x + px, rect.min.y), vec2(pw, h));
    let p = ui.painter();
    p.add(RectShape::new(
        pill,
        CornerRadius::same((h * 0.5) as u8),
        th.col.accent_soft,
        Stroke::new(1.0, th.col.accent.gamma_multiply(0.55)),
        StrokeKind::Inside,
    ));
    for (i, g) in galleys.into_iter().enumerate() {
        let col = match i.cmp(&cur) {
            std::cmp::Ordering::Less => th.col.text_muted,
            std::cmp::Ordering::Equal => th.col.accent,
            std::cmp::Ordering::Greater => th.col.text_faint,
        };
        let gs = g.size();
        let cx = xs[i] + widths[i] * 0.5;
        p.galley(pos2(cx - gs.x * 0.5, rect.center().y - gs.y * 0.5), g, col);
        if i + 1 < phases.len() {
            let sx = xs[i] + widths[i] + sep * 0.5;
            let r = Rect::from_center_size(pos2(sx, rect.center().y), Vec2::splat(8.0));
            paint_glyph(
                p,
                r,
                Glyph::ChevronRight,
                th.col.text_faint.gamma_multiply(0.7),
            );
        }
    }
    resp
}

// --- Tarcza -------------------------------------------------------------------------------------

/// Komórka siatki tarczy.
pub struct DialCell {
    /// Manewr (glif z czcionki symboli; bez paczki strzałka tekstem).
    pub sym: Sym,
    /// Kolor trudności.
    pub color: Color32,
    pub selected: bool,
    pub enabled: bool,
    pub demo: Option<Demo>,
}

/// Komórka tarczy 34x26: manewr w kolorze trudności; wybór podświetla się narastająco.
pub fn dial_cell(ui: &mut Ui, id: Id, cell: DialCell) -> Response {
    let size = theme::of(ui).size.dial_cell;
    dial_cell_sized(ui, id, cell, size)
}

/// Komórka tarczy w podanym rozmiarze (konsola zmniejsza wysokość przy tarczy o 5-6
/// prędkościach, żeby siatka zmieściła się bez przewijania).
pub fn dial_cell_sized(ui: &mut Ui, id: Id, cell: DialCell, size: Vec2) -> Response {
    let th = theme::of(ui);
    let sense = if cell.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let resp = ui.interact(rect, id, sense);
    let (ht, pt) = interaction(ui, &resp, cell.demo);
    let sel = anim::open(ui.ctx(), id.with("sel"), cell.selected);
    let c = &th.col;
    let r = CornerRadius::same(th.r.small);
    let base = if cell.enabled { c.raised } else { c.sunken };
    let fill = mix(
        mix(base, if cell.enabled { c.hover } else { c.raised }, ht),
        c.pressed,
        pt,
    );
    let p = ui.painter();
    p.rect_filled(rect, r, fill);
    if sel > 0.0 {
        p.rect_filled(rect, r, anim::fade(c.accent_soft, sel));
        p.rect_stroke(
            rect,
            r,
            Stroke::new(1.5, anim::fade(c.accent, sel)),
            StrokeKind::Inside,
        );
    } else if ht > 0.0 {
        p.rect_stroke(
            rect,
            r,
            Stroke::new(
                1.5,
                anim::fade(
                    if cell.enabled {
                        c.accent_hover
                    } else {
                        c.border_strong
                    },
                    ht,
                ),
            ),
            StrokeKind::Inside,
        );
    }
    // Do odczytu: przygaszona, ale czytelna; wybór zawsze w pełnym kolorze.
    let fade = if cell.enabled || cell.selected {
        1.0
    } else {
        0.72 + 0.28 * ht
    };
    let gr = Rect::from_center_size(
        rect.center(),
        Vec2::splat(rect.height().min(rect.width()) - 6.0 + 2.0 * ht - 1.5 * pt),
    );
    paint_sym(p, gr, cell.sym, cell.color.gamma_multiply(fade));
    if cell.enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}
// --- Toasty i napis fazy ------------------------------------------------------------------------

/// Rodzaj komunikatu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    /// Odrzucenie przez zasady.
    Rule,
    /// Zdarzenie przeciwnika.
    Event,
}

/// Najwięcej linii tytułu i treści toastu.
const TOAST_MAX_ROWS: usize = 2;

/// Komunikat: pasek koloru z lewej, tytuł, treść. `t` = postęp pojawienia (0..1):
/// przezroczystość; przesunięcie z góry robi ten, kto ustawia obszar.
pub fn toast(
    ui: &mut Ui,
    kind: ToastKind,
    title: &str,
    body: &str,
    width: f32,
    t: f32,
) -> Response {
    let th = theme::of(ui);
    let bar = match kind {
        ToastKind::Rule => th.col.warning,
        ToastKind::Event => th.col.info,
    };
    ui.scope(|ui| {
        ui.multiply_opacity(t.clamp(0.0, 1.0));
        let frame = Frame::new()
            .fill(th.col.panel.to_opaque())
            .stroke(th.border_stroke())
            .corner_radius(th.panel_radius())
            .shadow(th.panel_shadow())
            .inner_margin(Margin {
                left: (th.sp.md + 4.0) as i8,
                right: th.sp.md as i8,
                top: th.sp.sm as i8 + 2,
                bottom: th.sp.sm as i8 + 2,
            });
        let resp = frame
            .show(ui, |ui| {
                let text_w = width - th.sp.md * 2.0 - 4.0;
                ui.set_width(text_w);
                ui.spacing_mut().item_spacing.y = 2.0;
                // Tekst zawijany najwyżej do 2 linii, reszta z wielokropkiem (P-D4).
                let two_lines = |text: &str, font: egui::FontId, color: Color32| {
                    let mut job =
                        egui::text::LayoutJob::simple(text.to_owned(), font, color, text_w);
                    job.wrap.max_rows = TOAST_MAX_ROWS;
                    job
                };
                ui.label(two_lines(title, th.body_strong(), th.col.text));
                if !body.is_empty() {
                    ui.label(two_lines(body, th.body(), th.col.text_muted));
                }
            })
            .response;
        let r = resp.rect;
        let strip = Rect::from_min_max(
            pos2(r.min.x + 5.0, r.min.y + 8.0),
            pos2(r.min.x + 5.0 + 3.0, r.max.y - 8.0),
        );
        ui.painter().rect_filled(strip, 1.5, bar);
        resp
    })
    .inner
}

/// Napis fazy na środku ekranu (nie przechwytuje myszy). `t`: 0..1..0 widoczności.
pub fn phase_banner(ctx: &egui::Context, text: &str, t: f32) {
    if t <= 0.0 {
        return;
    }
    let screen = ctx.content_rect();
    egui::Area::new(Id::new("ui2_phase_banner"))
        .order(egui::Order::Foreground)
        .interactable(false)
        .fixed_pos(screen.center() + vec2(0.0, -screen.height() * 0.18))
        .pivot(Align2::CENTER_CENTER)
        .show(ctx, |ui| banner_label(ui, text, t));
}

/// Sam napis fazy (galeria pokazuje go w miejscu).
pub fn banner_label(ui: &mut Ui, text: &str, t: f32) -> Response {
    let th = theme::of(ui);
    // Galley z gotowym kolorem ignorował zanikanie napisu w Painter::galley.
    let g = text_galley(
        ui,
        &text.to_uppercase(),
        th.font_strong(26.0),
        Color32::PLACEHOLDER,
    );
    let gs = g.size();
    let size = vec2(gs.x + 104.0, gs.y + 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let a = egui::emath::easing::quadratic_out(t.clamp(0.0, 1.0));
    let rect = rect.translate(vec2(0., -9. * (1. - a)));
    p.rect_filled(rect, th.panel_radius(), anim::fade(th.col.panel, a * 0.97));
    p.rect_stroke(
        rect,
        th.panel_radius(),
        Stroke::new(1., anim::fade(th.col.border_strong, a)),
        StrokeKind::Inside,
    );
    for sign in [-1., 1.] {
        let edge = rect.center() + vec2(sign * (gs.x * 0.5 + 16. + 16. * (1. - a)), 0.);
        for i in [0., 6.] {
            let point = edge + vec2(sign * i, 0.);
            p.add(Shape::line(
                vec![
                    point + vec2(sign * 4., -5.),
                    point,
                    point + vec2(sign * 4., 5.),
                ],
                Stroke::new(1.7, anim::fade(th.col.accent, a)),
            ));
        }
    }
    let line_y = rect.max.y - 1.0;
    let half = (gs.x * 0.5 + 24.0) * a;
    p.line_segment(
        [
            pos2(rect.center().x - half, line_y),
            pos2(rect.center().x + half, line_y),
        ],
        Stroke::new(2.0, anim::fade(th.col.accent, a)),
    );
    p.galley(
        pos2(
            rect.center().x - gs.x * 0.5,
            rect.center().y - gs.y * 0.5 - 1.0,
        ),
        g,
        anim::fade(th.col.text, a),
    );
    resp
}

// --- Wiersze i zakładki statków --------------------------------------------------------------
//
// Statek przedstawia się inicjatywą w kolorze gracza (decyzja użytkownika 2026-12-02), nie
// numerem. Statki o tej samej inicjatywie rozróżnia nazwa pilota, która stoi zawsze obok;
// przy skracaniu nazwy zostaje końcowy numer kopii ("Red Squadron V… 2"), więc dwa
// generyczne piloty dalej się różnią. Klawisze 1-8 wybierają statek wg kolejności zakładek
// (rosnąco wg inicjatywy), podpowiedź klawisza stoi drobno w rogu zakładki.

/// Kolejność zakładek eskadry: rosnąco wg inicjatywy; przy równej inicjatywie kolejność
/// wejściowa (numer statku), więc układ jest stały między klatkami. Zwraca indeksy wejścia.
pub fn squad_tab_order(initiatives: &[u8]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..initiatives.len()).collect();
    order.sort_by_key(|&i| initiatives[i]);
    order
}

/// Zakładka wybrana klawiszem w kolejności zakładek: `1`-`8` = pozycja, `Tab` = następna
/// (z zawinięciem; bez wyboru pierwsza), `Shift+Tab` = poprzednia. Pozycje w `0..n`.
pub fn tab_after_key(
    current: Option<usize>,
    n: usize,
    digit: Option<u8>,
    tab: i8,
) -> Option<usize> {
    if n == 0 {
        return None;
    }
    if let Some(d) = digit {
        let i = usize::from(d).checked_sub(1)?;
        return (i < n).then_some(i);
    }
    match (tab, current) {
        (0, _) => None,
        (t, None) if t > 0 => Some(0),
        (_, None) => Some(n - 1),
        (t, Some(c)) if t > 0 => Some((c + 1) % n),
        (_, Some(c)) => Some((c + n - 1) % n),
    }
}

/// Nazwa przycięta do `max_w`; końcowy numer kopii (" 2") zostaje widoczny.
pub fn fit_name(
    painter: &egui::Painter,
    name: &str,
    font: egui::FontId,
    color: Color32,
    max_w: f32,
) -> std::sync::Arc<egui::Galley> {
    let full = painter.layout_no_wrap(name.to_string(), font.clone(), color);
    if full.size().x <= max_w {
        return full;
    }
    let (base, suffix) = match name.rsplit_once(' ') {
        Some((b, s)) if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) => {
            (b, format!(" {s}"))
        }
        _ => (name, String::new()),
    };
    // Najdłuższy początek nazwy, który z wielokropkiem i numerem mieści się w `max_w`.
    let chars: Vec<char> = base.trim_end().chars().collect();
    let ellipsized = |n: usize| {
        let head: String = chars[..n].iter().collect();
        let text = format!("{}\u{2026}{suffix}", head.trim_end());
        painter.layout_no_wrap(text, font.clone(), color)
    };
    let mut best = ellipsized(0);
    if best.size().x > max_w {
        let dots = painter.layout_no_wrap("\u{2026}".to_owned(), font.clone(), color);
        return if dots.size().x <= max_w {
            dots
        } else {
            painter.layout_no_wrap(String::new(), font, color)
        };
    }
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let n = (lo + hi).div_ceil(2);
        let g = ellipsized(n);
        if g.size().x <= max_w {
            lo = n;
            best = g;
        } else {
            hi = n - 1;
        }
    }
    best
}

/// Inicjatywa w kolorze gracza w kwadracie (wspólny wygląd plakietek statków).
pub fn paint_init_badge(painter: &egui::Painter, rect: Rect, init: u8, player: u8, dim: bool) {
    let th = theme::get();
    let col = th.player(player);
    let (fill, text) = if dim {
        (th.col.sunken, col.gamma_multiply(0.55))
    } else {
        (th.player_soft(player), col)
    };
    painter.add(RectShape::new(
        rect,
        CornerRadius::same(th.r.small),
        fill,
        Stroke::new(1.0, col.gamma_multiply(if dim { 0.25 } else { 0.45 })),
        StrokeKind::Inside,
    ));
    let size = (rect.height() * 0.62).clamp(11.0, 24.0);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        init.to_string(),
        th.font_strong(size),
        text,
    );
}

/// Stan pozycji kolejki.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    Done,
    Current,
    Waiting,
}

/// Wiersz kolejki inicjatywy (28 px): inicjatywa w kolorze gracza, nazwa, znak stanu.
pub fn queue_row(
    ui: &mut Ui,
    id: Id,
    init: u8,
    player: u8,
    name: &str,
    state: RowState,
    maneuver: Option<RowManeuver>,
) -> Response {
    let th = theme::of(ui);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, th.size.row_h), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click());
    let (ht, _) = interaction(ui, &resp, None);
    let c = &th.col;
    let p = ui.painter();
    let r = CornerRadius::same(th.r.control);
    if state == RowState::Current {
        p.rect_filled(rect, r, mix(c.accent_soft, c.hover, ht));
        p.rect_filled(
            Rect::from_min_size(rect.min + vec2(0.0, 4.0), vec2(3.0, rect.height() - 8.0)),
            1.5,
            c.accent,
        );
    } else if ht > 0.0 {
        p.rect_filled(rect, r, anim::fade(c.hover, ht));
    }
    if ht > 0. {
        p.rect_stroke(
            rect,
            r,
            Stroke::new(1.25, anim::fade(c.accent_hover, ht)),
            StrokeKind::Inside,
        );
    }
    let dim = state == RowState::Done;
    let cy = rect.center().y;
    let ir = Rect::from_center_size(pos2(rect.min.x + 18.0, cy), Vec2::splat(20.0));
    paint_init_badge(p, ir, init, player, dim);
    let x = ir.max.x + 10.0;
    let name_col = match state {
        RowState::Done => c.text_faint,
        RowState::Current => c.text,
        RowState::Waiting => c.text_muted,
    };
    let font = if state == RowState::Current {
        th.body_strong()
    } else {
        th.body()
    };
    // Odsłonięty manewr (jawny dla obu graczy): prędkość i symbol w kolorze trudności, przed
    // znakiem stanu.
    let mut name_right = rect.max.x - 28.0;
    if let Some(m) = maneuver {
        let col = if dim {
            m.color.gamma_multiply(0.6)
        } else {
            m.color
        };
        let sr = Rect::from_center_size(pos2(name_right - 8.0, cy), Vec2::splat(16.0));
        paint_sym(p, sr, m.sym, col);
        let mut left = sr.min.x;
        if m.speed > 0 {
            let r = p.text(
                pos2(sr.min.x - 1.0, cy),
                Align2::RIGHT_CENTER,
                m.speed.to_string(),
                th.small_strong(),
                col,
            );
            left = r.min.x;
        }
        name_right = left - 6.0;
    }
    let g = fit_name(p, name, font, name_col, name_right - x);
    p.galley(pos2(x, cy - g.size().y * 0.5), g, name_col);
    let sr = Rect::from_center_size(pos2(rect.max.x - 14.0, cy), Vec2::splat(12.0));
    match state {
        RowState::Done => paint_glyph(p, sr, Glyph::Check, c.success),
        RowState::Current => paint_glyph(p, sr, Glyph::Dot, c.accent),
        RowState::Waiting => paint_glyph(p, sr, Glyph::Ring, c.text_faint),
    }
    resp
}

/// Odsłonięty manewr w wierszu kolejki: symbol, prędkość, kolor trudności.
#[derive(Debug, Clone, Copy)]
pub struct RowManeuver {
    pub sym: Sym,
    pub speed: u8,
    pub color: Color32,
}

/// Dane zakładki statku eskadry.
pub struct ShipTab<'a> {
    pub init: u8,
    pub player: u8,
    pub name: &'a str,
    pub hull: (i32, i32),
    pub shield: (i32, i32),
    pub tokens: &'a [(Sym, u16)],
    pub crits: u8,
    /// Klawisz wyboru (1-8, kolejność zakładek).
    pub key: Option<u8>,
    /// `Some(true)`: tarcza ustawiona; `None`: bez kropki (poza Planning).
    pub dial_set: Option<bool>,
    pub selected: bool,
}

/// Stały pas żetonów zapobiega przeskakiwaniu zakładek po dołożeniu pierwszego żetonu.
pub const SHIP_TAB_H: f32 = 44.0 + STATUS_TOKENS_H + 4.0;

/// Najmniejsza kratka w jednym rzędzie zakładki i plakietki (P-D3); mniejsza = forma liczbowa.
const UNIT_ROW_MIN: f32 = 7.5;

/// Kadłub, tarcze (i Moc albo ładunki) w zakładce i plakietce (P-D3): zawsze jeden rząd
/// kratek, a gdy kratka byłaby mniejsza niż [`UNIT_ROW_MIN`], glif z liczbą na grupę.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnitsRow {
    /// Jeden rząd kratek tej wielkości.
    Units(f32),
    /// Glif tej wielkości i liczba dostępnych na grupę.
    Numbers(f32),
}

impl UnitsRow {
    /// Wielkość glifu (wysokość rzędu).
    pub fn size(self) -> f32 {
        match self {
            UnitsRow::Units(s) | UnitsRow::Numbers(s) => s,
        }
    }
}

/// Forma rzędu jednostek w szerokości `width`, kratka najwyżej `max`.
pub fn units_row(th: &Theme, width: f32, groups: &[UnitGroup], max: f32) -> UnitsRow {
    let (n, non_empty) = unit_count(groups);
    if n == 0 {
        return UnitsRow::Units(0.0);
    }
    let gaps = non_empty.saturating_sub(1) as f32 * th.size.unit_group_gap
        + (n as f32 - 1.0) * th.size.unit_gap;
    let fit = ((width - gaps) / n as f32).min(max);
    if fit >= UNIT_ROW_MIN {
        UnitsRow::Units(fit)
    } else {
        // Szerokość grupy obejmuje ikonę, odstęp i dwie cyfry.
        let slot = (width - th.size.unit_group_gap * non_empty.saturating_sub(1) as f32)
            / non_empty as f32;
        UnitsRow::Numbers(max.min(((slot - 2.) * 0.47).max(1.)))
    }
}

/// Prostokąt rzędu jednostek w pasie `band` (pionowo na środku pasa, od lewej).
pub fn units_row_rect(band: Rect, row: UnitsRow) -> Rect {
    let h = row.size().min(band.height());
    Rect::from_min_size(
        pos2(band.min.x, band.center().y - h * 0.5),
        vec2(band.width(), h),
    )
}

/// Maluje rząd jednostek w `rect` (z [`units_row_rect`]): kratki jak [`paint_units_flash`],
/// ale zawsze w jednym rzędzie, albo glif i liczba dostępnych (mniej niż wszystkie: liczba
/// czerwona).
fn paint_units_row(
    p: &egui::Painter,
    th: &Theme,
    rect: Rect,
    groups: &[UnitGroup],
    row: UnitsRow,
    fade: f32,
    flashes: &[Flash],
) {
    let s = rect.height();
    let mut x = rect.min.x;
    let mut first = true;
    for (gi, &(unit, avail, total)) in groups.iter().enumerate() {
        if total <= 0 {
            continue;
        }
        if !first {
            x += th.size.unit_group_gap;
        }
        first = false;
        let f = flashes.get(gi).copied().unwrap_or(Flash::NONE);
        // Błysk grupy: poświata pod glifem i rozjaśnienie (jak w `paint_units_flash`).
        let glow = |r: Rect, col: Color32| -> Color32 {
            if f.strength <= 0.0 {
                return col;
            }
            p.rect_filled(
                r.expand(s * 0.18),
                CornerRadius::same((s * 0.3) as u8),
                flash_color(th, unit, f).gamma_multiply(0.55 * f.strength),
            );
            mix(col, Color32::WHITE, 0.45 * f.strength)
        };
        match row {
            UnitsRow::Units(_) => {
                for i in 0..total {
                    let col = if i < avail.clamp(0, total) {
                        unit.color(th)
                    } else {
                        th.col.spent
                    };
                    let r = Rect::from_min_size(pos2(x, rect.min.y), Vec2::splat(s));
                    paint_unit(p, r, unit, glow(r, col).gamma_multiply(fade));
                    x += s + th.size.unit_gap;
                }
                x -= th.size.unit_gap;
            }
            UnitsRow::Numbers(_) => {
                let r = Rect::from_min_size(pos2(x, rect.min.y), Vec2::splat(s));
                let col = if avail > 0 {
                    unit.color(th)
                } else {
                    th.col.spent
                };
                paint_unit(p, r, unit, glow(r, col).gamma_multiply(fade));
                let num_col = if avail < total {
                    th.col.spent
                } else {
                    th.col.text
                };
                let tr = p.text(
                    pos2(r.max.x + 2.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    avail.max(0).to_string(),
                    th.font_strong((s * 0.85).clamp(8.0, 13.0)),
                    num_col.gamma_multiply(fade),
                );
                x = tr.max.x;
            }
        }
    }
}

/// Wiersze zakładki i plakietki stanu statku.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusRows {
    pub badge: Rect,
    pub units: Rect,
    pub tokens: Rect,
}

/// Największa kratka w zakładce (wysokość wiersza 2).
const TAB_UNIT_MAX: f32 = 14.0;
const COMPACT_TAB_W: f32 = 112.0;

/// Wiersze zakładki o prostokącie `rect` (wysokość [`SHIP_TAB_H`]).
pub fn tab_rows(rect: Rect) -> StatusRows {
    let pad = if rect.width() < COMPACT_TAB_W { 4. } else { 8. };
    ship_rows(rect, pad, 4., TAB_UNIT_MAX)
}

/// Zakładka statku nad konsolą (wybrana łączy się z konsolą).
pub fn ship_tab(ui: &mut Ui, id: Id, tab: ShipTab<'_>, width: f32) -> Response {
    let th = theme::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, SHIP_TAB_H), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click());
    let (ht, _) = interaction(ui, &resp, None);
    let sel = anim::open(ui.ctx(), id.with("sel"), tab.selected);
    let c = &th.col;
    let p = ui.painter();
    let r = CornerRadius {
        nw: th.r.panel,
        ne: th.r.panel,
        sw: 0,
        se: 0,
    };
    let idle = mix(c.panel, c.raised, sel);
    p.add(RectShape::new(
        rect,
        r,
        mix(idle, c.hover, ht),
        Stroke::new(1.0 + ht, mix(c.border, c.accent_hover, ht.max(0.65 * sel))),
        StrokeKind::Inside,
    ));
    if sel > 0.0 {
        let bar = Rect::from_min_size(
            rect.min + vec2(th.r.panel as f32, 0.0),
            vec2(
                (rect.width() - 2.0 * th.r.panel as f32) * sel,
                th.size.accent_bar,
            ),
        );
        p.rect_filled(bar, 1.0, c.accent);
    }
    let mut rows = tab_rows(rect);
    let ir = rows.badge;
    let ty = ir.center().y;
    paint_init_badge(p, ir, tab.init, tab.player, false);
    // Przy dużej eskadrze skrót i stan tarczy manewru trafiają do drugiego
    // wiersza, dzięki czemu widać początek nazwy oraz numer kopii pilota.
    let compact = rect.width() < COMPACT_TAB_W;
    let name_x = ir.max.x + if compact { 3. } else { 6. };
    let info_y = if compact { rows.units.center().y } else { ty };
    let mut right = rect.max.x - if compact { 4. } else { 6. };
    if let Some(k) = tab.key {
        let kr = p.text(
            pos2(right, info_y),
            Align2::RIGHT_CENTER,
            k.to_string(),
            th.font_strong(10.0),
            c.text_faint,
        );
        right = kr.min.x - 5.0;
    }
    if let Some(set) = tab.dial_set {
        let dc = pos2(right - 4.0, info_y);
        if set {
            p.circle_filled(dc, 3.5, c.success);
        } else {
            p.circle_stroke(dc, 3.5, Stroke::new(1.3, c.text_faint));
        }
        right -= 12.0;
    }
    if compact {
        rows.units.max.x = right.max(rows.units.min.x);
        right = rect.max.x - 4.;
    }
    let name_col = mix(mix(c.text_muted, c.text, ht), c.accent_hover, sel);
    let font = match (compact, tab.selected) {
        (true, true) => th.small_strong(),
        (true, false) => th.small(),
        (false, true) => th.body_strong(),
        (false, false) => th.body(),
    };
    let g = fit_name(p, tab.name, font, name_col, right - 2.0 - name_x);
    p.galley(pos2(name_x, ty - g.size().y * 0.5), g, name_col);
    // Kadłub i tarcze w jednym rzędzie pod plakietką i nazwą, nigdy pod plakietką (P-D3).
    let groups = [
        (Unit::Hull, tab.hull.0, tab.hull.1),
        (Unit::Shield, tab.shield.0, tab.shield.1),
    ];
    let row = units_row(th, rows.units.width(), &groups, TAB_UNIT_MAX);
    let hr = units_row_rect(rows.units, row);
    let flashes = units_flash(ui.ctx(), id, &groups);
    paint_units_row(p, th, hr, &groups, row, 1.0, &flashes);
    ui.interact(hr.expand(3.0), id.with("hp"), Sense::hover())
        .on_hover_text(health_tip(tab.hull, tab.shield));
    paint_status_tokens(ui, rows.tokens, tab.tokens, tab.crits, 1.);
    resp
}

/// Stan statku do podglądu eskadry (statki przeciwnika u góry ekranu).
pub struct ShipStatus<'a> {
    pub init: u8,
    pub player: u8,
    pub name: &'a str,
    pub hull: (i32, i32),
    pub shield: (i32, i32),
    /// Moc albo ładunki (statystyka i wartość).
    pub extra: Option<(Stat, i32, i32)>,
    /// Żetony: symbol i liczba.
    pub tokens: &'a [(Sym, u16)],
    /// Odkryte uszkodzenia krytyczne.
    pub crits: u8,
    /// Statek zniszczony (przygaszony).
    pub destroyed: bool,
}

/// Wysokość plakietki stanu statku (stała: układ nie zależy od statku).
pub const SHIP_STATUS_H: f32 = 72.0;

/// Największa kratka na plakietce (wysokość pasa jednostek).
const STATUS_UNIT_MAX: f32 = 15.0;
/// Wysokość wiersza żetonów (glif 22 pt).
const STATUS_TOKENS_H: f32 = 22.0;

/// Wiersze plakietki o prostokącie `rect` (wysokość [`SHIP_STATUS_H`]).
pub fn status_rows(rect: Rect) -> StatusRows {
    ship_rows(rect, 8., 6., STATUS_UNIT_MAX)
}

fn ship_rows(rect: Rect, pad: f32, top: f32, unit_height: f32) -> StatusRows {
    let x0 = rect.min.x + pad;
    let x1 = (rect.max.x - pad).max(x0);
    let badge = Rect::from_min_size(pos2(x0, rect.min.y + top), Vec2::splat(18.0));
    let units_y = badge.bottom() + 4.0;
    let tokens_y = rect.max.y - 4.0 - STATUS_TOKENS_H;
    StatusRows {
        badge,
        units: Rect::from_min_max(pos2(x0, units_y), pos2(x1, units_y + unit_height)),
        tokens: Rect::from_min_max(pos2(x0, tokens_y), pos2(x1, tokens_y + STATUS_TOKENS_H)),
    }
}

/// Ostatnie pole jest licznikiem pozostałych rodzajów żetonu przy braku miejsca.
fn token_slots(width: f32, count: usize, glyphs: bool) -> (usize, f32) {
    let min = if glyphs { 19. } else { 28. };
    let max = if glyphs { 28. } else { 36. };
    let slots = count.min((width / min) as usize);
    let size = (width / slots.max(1) as f32).min(max);
    (slots.saturating_sub(usize::from(slots < count)), size)
}

/// Indeks widocznego żetonu. Pole krytyków i licznik +N pozostają przy
/// pełnym opisie statku, również po przejściu na tekst zastępczy.
pub(super) fn status_token_at(
    row: Rect,
    point: egui::Pos2,
    tokens: usize,
    crits: u8,
    glyphs: bool,
) -> Option<usize> {
    if !row.contains(point) || row.width() <= 0. {
        return None;
    }
    let skip = usize::from(crits > 0);
    let (shown, slot) = token_slots(row.width(), tokens + skip, glyphs);
    let index = ((point.x - row.left()) / slot) as usize;
    (index < shown).then_some(index)?.checked_sub(skip)
}

/// Plakietka stanu statku: inicjatywa, nazwa, kadłub, tarcze i Moc/ładunki ikonami w jednym
/// rzędzie albo liczbami (P-D3; liczby zawsze w podpowiedzi), żetony i krytyki symbolami.
/// Cała eskadra przeciwnika widoczna naraz, bez klikania; najechanie pokazuje kartę (robi to
/// wołający).
pub fn ship_status(ui: &mut Ui, id: Id, s: ShipStatus<'_>, width: f32) -> Response {
    let th = theme::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, SHIP_STATUS_H), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click());
    let (ht, _) = interaction(ui, &resp, None);
    let c = &th.col;
    let p = ui.painter();
    p.add(RectShape::new(
        rect,
        th.panel_radius(),
        mix(c.panel, c.hover, ht),
        Stroke::new(1.0 + ht, mix(c.border, c.accent_hover, ht)),
        StrokeKind::Inside,
    ));
    let fade = if s.destroyed { 0.35 } else { 1.0 };
    let rows = status_rows(rect);
    // Wiersz 1: inicjatywa i nazwa.
    let ir = rows.badge;
    let y1 = ir.center().y;
    paint_init_badge(p, ir, s.init, s.player, s.destroyed);
    let nx = ir.max.x + 6.0;
    let g = fit_name(
        p,
        s.name,
        th.small_strong(),
        c.text.gamma_multiply(fade),
        rect.max.x - 8.0 - nx,
    );
    p.galley(pos2(nx, y1 - g.size().y * 0.5), g, c.text);
    // Wiersz 2: kadłub, tarcze i Moc albo ładunki w jednym rzędzie (po ikonie na punkt,
    // zużyte czerwone) albo liczbami, gdy się nie mieszczą; liczby w podpowiedzi.
    let mut groups = vec![
        (Unit::Hull, s.hull.0, s.hull.1),
        (Unit::Shield, s.shield.0, s.shield.1),
    ];
    if let Some((st, v, m)) = s.extra {
        groups.push((Unit::from(st), v, m));
    }
    let row = units_row(th, rows.units.width(), &groups, STATUS_UNIT_MAX);
    let hr = units_row_rect(rows.units, row);
    let flashes = units_flash(ui.ctx(), id, &groups);
    paint_units_row(p, th, hr, &groups, row, fade, &flashes);
    ui.interact(hr.expand(3.0), id.with("hp"), Sense::hover())
        .on_hover_text(units_tip(&groups));
    paint_status_tokens(ui, rows.tokens, s.tokens, s.crits, fade);
    resp
}

/// Identyczne symbole, liczniki i reguły przepełnienia dla obu eskadr.
fn paint_status_tokens(ui: &Ui, row: Rect, tokens: &[(Sym, u16)], crits: u8, fade: f32) {
    let p = ui.painter();
    let th = theme::of(ui);
    let c = &th.col;
    let glyphs = theme::symbols_ready(ui.ctx());
    let count = tokens.len() + usize::from(crits > 0);
    let (shown, slot) = token_slots(row.width(), count, glyphs);
    let cell = |i: usize| pos2(row.left() + (i as f32 + 0.5) * slot, row.center().y);
    let tokens = (crits > 0)
        .then_some((Sym::TokenCrit, u16::from(crits)))
        .into_iter()
        .chain(tokens.iter().copied());
    for (i, (sym, n)) in tokens.take(shown).enumerate() {
        let c0 = cell(i);
        let h = if glyphs { (slot - 2.).min(22.) } else { 17. };
        let sr = Rect::from_center_size(c0, vec2(slot, h));
        paint_sym(p, sr, sym, token_color(th, sym).gamma_multiply(fade));
        if n > 1 || sym.is_maneuver() {
            let g = text_galley(ui, &n.to_string(), th.font_strong(10.), c.text);
            let at = pos2(sr.right() - g.size().x - 1., row.bottom() - g.size().y);
            p.rect_filled(Rect::from_min_size(at, g.size()).expand(1.), 3., c.sunken);
            p.galley(at, g, c.text);
        }
    }
    if shown < count {
        p.text(
            cell(shown),
            Align2::CENTER_CENTER,
            format!("+{}", count - shown),
            th.small_strong(),
            c.text,
        );
    }
    if count == 0 {
        p.text(
            row.left_center(),
            Align2::LEFT_CENTER,
            "No tokens",
            th.small(),
            c.text_faint.gamma_multiply(fade),
        );
    }
}

// --- Karty ----------------------------------------------------------------------------------------

/// Przycięcie ulepszenia z szarym panelem po lewej (P-D6): bez panelu i ramki po prawej,
/// bez górnej grafiki (zostaje jej pasek, nazwa, tekst, ładunki i atak).
const CROP_LEFT: [f32; 4] = [0.405, 0.30, 0.955, 0.97];
/// To samo lustrzanie (szary panel po prawej).
const CROP_RIGHT: [f32; 4] = [0.045, 0.30, 0.595, 0.97];
/// Pionowa karta pilota bez ilustracji (nazwa od góry, statystyki i typ statku zostają).
const CROP_PILOT: [f32; 4] = [0.0, 0.225, 1.0, 0.965];

/// Przycięcie karty (P-D6): prostokąt UV ze stałych aplikacji, paczka mówi tylko, po której
/// stronie ulepszenie ma szary panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crop {
    Full,
    /// Ulepszenie z szarym panelem po lewej.
    Left,
    /// Ulepszenie z szarym panelem po prawej.
    Right,
    /// Karta pilota: pionowa przycięta, pozioma (Standard Loadout) cała.
    Pilot,
}

/// Współrzędne tekstury karty po przycięciu; `aspect` = szerokość / wysokość tekstury
/// (rozstrzyga pilota pionowego i poziomego).
pub fn crop_uv(crop: Crop, aspect: f32) -> Rect {
    let r = |[x0, y0, x1, y1]: [f32; 4]| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    match crop {
        Crop::Left => r(CROP_LEFT),
        Crop::Right => r(CROP_RIGHT),
        Crop::Pilot if aspect <= 1.0 => r(CROP_PILOT),
        Crop::Full | Crop::Pilot => r([0.0, 0.0, 1.0, 1.0]),
    }
}

/// Proporcja pokazanej części (szer. / wys.) tekstury o proporcji `aspect`.
pub fn cropped_aspect(crop: Crop, aspect: f32) -> f32 {
    let uv = crop_uv(crop, aspect);
    aspect * uv.width() / uv.height().max(0.01)
}

/// Obraz karty o danej szerokości (wysokość z proporcji tekstury i przycięcia).
pub fn card_image(ui: &mut Ui, tex: UiTex, width: f32, crop: Crop) -> Response {
    let th = theme::of(ui);
    let uv = crop_uv(crop, tex.aspect());
    let aspect = cropped_aspect(crop, tex.aspect());
    let size = vec2(width, width / aspect.max(0.01));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let (ht, _) = interaction(ui, &resp, None);
    let r = CornerRadius::same(th.r.panel);
    let p = ui.painter();
    p.add(RectShape::filled(rect, r, Color32::WHITE).with_texture(tex.id, uv));
    p.rect_stroke(
        rect,
        r,
        Stroke::new(
            1.0,
            mix(Color32::from_black_alpha(160), th.col.border_strong, ht),
        ),
        StrokeKind::Inside,
    );
    resp
}

/// Miejsce na kartę bez obrazu (wczytywanie albo widok tekstowy w ramce o proporcjach karty).
pub fn card_placeholder(ui: &mut Ui, size: Vec2, add: impl FnOnce(&mut Ui)) -> Response {
    let th = theme::of(ui);
    let frame = Frame::new()
        .fill(th.col.raised)
        .stroke(th.border_stroke())
        .corner_radius(th.panel_radius())
        .inner_margin(Margin::same(th.sp.md as i8));
    frame
        .show(ui, |ui| {
            ui.set_width(size.x - th.sp.md * 2.0);
            ui.set_min_height(size.y - th.sp.md * 2.0);
            add(ui);
        })
        .response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_uv_matches_plan() {
        let up = 700.0 / 503.0;
        let tall = 503.0 / 700.0;
        let uv = |c, a| {
            let r = crop_uv(c, a);
            [r.min.x, r.min.y, r.max.x, r.max.y]
        };
        // P-D6: ulepszenie z panelem po lewej, po prawej, bez wpisu; pilot pionowy i poziomy.
        assert_eq!(uv(Crop::Left, up), [0.405, 0.30, 0.955, 0.97]);
        assert_eq!(uv(Crop::Right, up), [0.045, 0.30, 0.595, 0.97]);
        assert_eq!(uv(Crop::Full, up), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(uv(Crop::Pilot, tall), [0.0, 0.225, 1.0, 0.965]);
        assert_eq!(uv(Crop::Pilot, up), [0.0, 0.0, 1.0, 1.0]);
        // Wysokość miniatury z tekstury i prostokąta: przycięte ulepszenie jest niższe o 1/3.
        let a = cropped_aspect(Crop::Left, up);
        assert!((a - up * 0.55 / 0.67).abs() < 1e-4);
        assert_eq!(cropped_aspect(Crop::Pilot, up), up);
    }

    #[test]
    fn units_fit_or_wrap() {
        let th = &theme::DARK;
        let hs = |h: i32, s: i32| [(Unit::Hull, h, h), (Unit::Shield, s, s)];
        // Zwykły statek w plakietce: jeden rząd, glif w granicach.
        let l = units_layout(th, 150.0, &hs(4, 2), 15.0);
        assert_eq!(l.rows, 1);
        assert!(l.size >= th.size.unit_min && l.size <= 15.0);
        // Duże wartości w wąskim miejscu: dwa rzędy, każdy rząd mieści się w szerokości.
        let l = units_layout(th, 84.0, &hs(12, 5), 15.0);
        assert_eq!(l.rows, 2);
        assert_eq!(l.per_row, 9);
        assert!(9.0 * l.size + 8.0 * th.size.unit_gap + th.size.unit_group_gap <= 84.01);
        assert_eq!(
            units_height(th, 84.0, &hs(12, 5), 15.0),
            l.size * 2.0 + th.size.unit_gap
        );
        // Brak punktów nie dzieli przez zero.
        assert_eq!(units_layout(th, 84.0, &hs(0, 0), 15.0).size, 0.0);
        assert_eq!(health_tip((3, 4), (0, 0)), "Hull 3/4");
        assert_eq!(
            units_tip(&[
                (Unit::Hull, 3, 4),
                (Unit::Shield, 1, 2),
                (Unit::Force, 0, 1)
            ]),
            "Hull 3/4 \u{b7} Shields 1/2 \u{b7} Force 0/1"
        );
    }

    /// Prostokąty mają wspólne pole (samo stykanie się nie liczy).
    fn overlaps(a: Rect, b: Rect) -> bool {
        a.intersect(b).is_positive()
    }

    /// Szerokość rzędu kratek (forma `Units`).
    fn row_width(th: &Theme, groups: &[UnitGroup], size: f32) -> f32 {
        let (n, non_empty) = unit_count(groups);
        n as f32 * size
            + (n as f32 - 1.0).max(0.0) * th.size.unit_gap
            + non_empty.saturating_sub(1) as f32 * th.size.unit_group_gap
    }

    #[test]
    fn own_tab_renders_tokens_without_selection_and_refreshes_in_place() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, true, None);
        let render = |width, tokens: &[(Sym, u16)], crits| {
            let mut row = Rect::NOTHING;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                let tab = ShipTab {
                    init: 3,
                    player: 2,
                    name: "Wasp",
                    hull: (3, 3),
                    shield: (1, 1),
                    tokens,
                    crits,
                    key: Some(1),
                    dial_set: Some(true),
                    selected: false,
                };
                row = tab_rows(ship_tab(ui, Id::new("tab"), tab, width).rect).tokens;
            });
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|s| {
                    let Shape::Text(text) = &s.shape else {
                        return None;
                    };
                    let center = text.pos + text.galley.size() * 0.5;
                    row.contains(center).then(|| text.galley.text().to_owned())
                })
                .collect::<Vec<_>>()
        };
        let tokens = [
            (Sym::TokenFocus, 1),
            (Sym::TokenStress, 2),
            (Sym::TokenLocked, 1),
        ];
        assert_eq!(render(200., &tokens, 1), ["Crit", "Foc", "Str", "2", "Lck"]);
        assert_eq!(render(76., &tokens, 0), ["Foc", "+2"]);
        assert_eq!(render(76., &[], 0), ["No tokens"]);
    }

    #[test]
    fn token_hover_skips_crits_and_the_overflow_cell() {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(116., SHIP_STATUS_H));
        let row = status_rows(rect).tokens;
        for glyphs in [true, false] {
            let (shown, slot) = token_slots(row.width(), 8, glyphs);
            let at = |i: usize, crits| {
                let point = pos2(row.left() + slot * (i as f32 + 0.5), row.center().y);
                status_token_at(row, point, 7, crits, glyphs)
            };
            assert_eq!(at(0, 0), Some(0));
            assert_eq!(at(0, 1), None);
            assert_eq!(at(1, 1), Some(0));
            assert_eq!(at(shown, 1), None);
        }
    }

    #[test]
    fn token_row_reserves_room_for_the_overflow_count() {
        for width in [68., 96., 114., 144., 156., 184.] {
            for count in 0..=18 {
                for icons in [true, false] {
                    let (shown, w) = token_slots(width, count, icons);
                    assert!(shown <= count);
                    let slots = shown + usize::from(shown < count);
                    assert!(w * slots as f32 <= width + 0.01);
                    assert!(w >= if icons { 19. } else { 28. });
                }
            }
        }
    }

    #[test]
    fn even_long_unicode_names_keep_the_key_and_count_visible() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts(None));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let th = &theme::DARK;
            let name = format!("{} 12", "Łowca 愛 ".repeat(128));
            for width in [0., 3., 15., 48., 104., 205.] {
                let g = fit_name(ui.painter(), &name, th.body_strong(), th.col.text, width);
                assert!(g.size().x <= width + 0.01);
                if width >= 48. {
                    assert!(g.text().ends_with("… 12"));
                }
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn tab_badge_units_and_tokens_never_overlap() {
        // "Hull na Kestrelu" (A1.4): kratki nigdy pod plakietką inicjatywy ani nazwą.
        let th = &theme::DARK;
        for width in (60..=200).step_by(10) {
            let rect = Rect::from_min_size(pos2(10.0, 500.0), vec2(width as f32, SHIP_TAB_H));
            let rows = tab_rows(rect);
            assert!(rect.contains_rect(rows.badge) && rect.contains_rect(rows.units));
            assert!(rect.contains_rect(rows.tokens) && !overlaps(rows.tokens, rows.units));
            assert!(!overlaps(rows.tokens, rows.badge));
            for hull in 1..=20 {
                for shield in 0..=8 {
                    let groups = [(Unit::Hull, hull, hull), (Unit::Shield, shield, shield)];
                    let row = units_row(th, rows.units.width(), &groups, TAB_UNIT_MAX);
                    let hr = units_row_rect(rows.units, row);
                    let ctx = format!("w {width} hull {hull} shield {shield}: {row:?}");
                    assert!(!overlaps(hr, rows.badge), "{ctx}");
                    assert!(rows.units.contains_rect(hr), "{ctx}");
                    assert!(hr.min.y >= rows.badge.max.y + 2.0, "{ctx}");
                    if let UnitsRow::Units(s) = row {
                        assert!(s >= UNIT_ROW_MIN, "{ctx}");
                        assert!(row_width(th, &groups, s) <= hr.width() + 1e-3, "{ctx}");
                    }
                }
            }
        }
    }

    #[test]
    fn status_units_never_reach_badge_or_tokens() {
        let th = &theme::DARK;
        for width in (112..=172).step_by(4) {
            let rect = Rect::from_min_size(pos2(300.0, 52.0), vec2(width as f32, SHIP_STATUS_H));
            let rows = status_rows(rect);
            assert!(rect.contains_rect(rows.tokens) && rect.contains_rect(rows.units));
            assert!(!overlaps(rows.badge, rows.units) && !overlaps(rows.units, rows.tokens));
            for hull in 1..=20 {
                for shield in 0..=8 {
                    for force in 0..=3 {
                        let groups = [
                            (Unit::Hull, hull, hull),
                            (Unit::Shield, shield, shield),
                            (Unit::Force, force, force),
                        ];
                        let row = units_row(th, rows.units.width(), &groups, STATUS_UNIT_MAX);
                        let hr = units_row_rect(rows.units, row);
                        let ctx = format!("w {width} {hull}+{shield}+{force}: {row:?}");
                        assert!(!overlaps(hr, rows.tokens), "{ctx}");
                        assert!(!overlaps(hr, rows.badge), "{ctx}");
                        if let UnitsRow::Units(s) = row {
                            assert!(row_width(th, &groups, s) <= hr.width() + 1e-3, "{ctx}");
                        }
                    }
                }
            }
        }
        // Captain Oicunn 13+4: na szerokiej plakietce jeden rząd, na wąskiej liczby.
        let oicunn = [(Unit::Hull, 13, 13), (Unit::Shield, 4, 4)];
        assert!(matches!(
            units_row(th, 172.0 - 16.0, &oicunn, STATUS_UNIT_MAX),
            UnitsRow::Units(_)
        ));
        assert!(matches!(
            units_row(th, 112.0 - 16.0, &oicunn, STATUS_UNIT_MAX),
            UnitsRow::Numbers(_)
        ));
    }

    #[test]
    fn squad_tabs_follow_initiative_and_keys_follow_tabs() {
        // Luke 5, Wedge 4, Biggs 3, Garven 4 -> Biggs, Wedge, Garven, Luke (remis: numer statku).
        assert_eq!(squad_tab_order(&[5, 4, 3, 4]), [2, 1, 3, 0]);
        assert_eq!(tab_after_key(Some(3), 4, Some(1), 0), Some(0));
        assert_eq!(tab_after_key(Some(0), 4, Some(5), 0), None);
        assert_eq!(tab_after_key(Some(3), 4, None, 1), Some(0));
        assert_eq!(tab_after_key(Some(0), 4, None, -1), Some(3));
        assert_eq!(tab_after_key(None, 4, None, 1), Some(0));
        assert_eq!(tab_after_key(Some(2), 4, None, 0), None);
        assert_eq!(tab_after_key(None, 0, Some(1), 0), None);
    }
}
