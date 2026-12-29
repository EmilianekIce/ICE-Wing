//! Motyw interfejsu (krok UI.1): jedyne miejsce z kolorami, odstępami, promieniami, rozmiarami
//! tekstu, czcionkami i czasami animacji. Widżety biorą wartości przez [`of`], nigdy z własnych
//! stałych. Kolory graczy pochodzą z `table::player_color` (te same co na stole), kolory
//! trudności manewrów z `squad_ui::difficulty_color`.
//!
//! Ciemny granat, bursztynowy wybór, przycisk główny i bieżąca pozycja.
//! Czerwień i błękit zostają dla graczy, kolory statystyk jak na kartach.

use std::sync::Arc;

use bevy_egui::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, TextStyle, Vec2,
};
use icewing_core::squad::Difficulty;

/// Czcionka Inter 4.1 (SIL OFL 1.1, `assets\fonts\OFL.txt`, wpis w `NOTICE`). Wkompilowana:
/// katalog assetów Bevy wskazuje na paczkę, więc nie idzie przez `AssetServer`.
const INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
pub(crate) const INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");

/// Nazwy czcionek i rodziny pogrubionej w `FontDefinitions`.
const FONT_REGULAR: &str = "Inter-Regular";
const FONT_SEMIBOLD: &str = "Inter-SemiBold";
pub const FAMILY_SEMIBOLD: &str = "semibold";
/// Czcionka symboli X-Wing z paczki (xwing-miniatures-font) i jej rodzina.
const FONT_SYMBOLS: &str = "xwing-miniatures";
pub const FAMILY_SYMBOLS: &str = "xwing";

/// Paleta.
#[derive(Debug, Clone, Copy)]
pub struct Colors {
    /// Tło planszy galerii i ekranów bez stołu.
    pub app_bg: Color32,
    /// Panel nad stołem (nieprzezroczysty: linie maty przebijały i psuły czytelność).
    pub panel: Color32,
    /// Element wyniesiony w panelu (przycisk drugorzędny, komórka, zakładka).
    pub raised: Color32,
    /// Wgłębienie (pole tekstu, tło paska, studzienka).
    pub sunken: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    /// Akcent i jego stany; `on_accent` = tekst na akcencie.
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub danger_hover: Color32,
    pub danger_soft: Color32,
    pub success: Color32,
    pub info: Color32,
    pub warning: Color32,
    /// Statystyki statku (jak na kartach).
    pub hull: Color32,
    pub shield: Color32,
    /// Zużyta albo stracona jednostka (kadłub, tarcza, Moc, ładunek): czerwona, zostaje na
    /// swoim miejscu (decyzja użytkownika 2026-12-02).
    pub spent: Color32,
    pub charge: Color32,
    pub orange_token: Color32,
    pub force: Color32,
    pub shadow: Color32,
}

/// Odstępy (siatka 4 px).
#[derive(Debug, Clone, Copy)]
pub struct Spacing {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
}

/// Promienie zaokrągleń.
#[derive(Debug, Clone, Copy)]
pub struct Radii {
    pub panel: u8,
    pub control: u8,
    pub small: u8,
}

/// Rozmiary tekstu (px logiczne).
#[derive(Debug, Clone, Copy)]
pub struct TextSizes {
    pub body: f32,
    pub small: f32,
    pub heading: f32,
    pub number: f32,
}

/// Wymiary powtarzalnych elementów.
#[derive(Debug, Clone, Copy)]
pub struct Sizes {
    pub control_h: f32,
    pub control_h_small: f32,
    pub icon: f32,
    pub top_bar_h: f32,
    pub row_h: f32,
    pub dial_cell: Vec2,
    pub chip_h: f32,
    pub tab_h: f32,
    pub border: f32,
    pub accent_bar: f32,
    /// Jednostki (kadłub, tarcze, Moc, ładunki; ikona na punkt): rozmiar glifu, odstęp,
    /// dodatkowy odstęp między rodzajami, najmniejszy glif w jednym rzędzie (mniejszy = dwa
    /// rzędy).
    pub unit: f32,
    pub unit_gap: f32,
    pub unit_group_gap: f32,
    pub unit_min: f32,
}

/// Czasy animacji (s) i wygładzanie.
#[derive(Debug, Clone, Copy)]
pub struct Durations {
    pub fast: f32,
    pub normal: f32,
    pub slow: f32,
    /// Błysk plakietki licznika po zmianie.
    pub flash: f32,
    /// Napis fazy na środku ekranu.
    pub banner: f32,
    /// Okres pulsu (otoczki, wskazania).
    pub pulse: f32,
    pub easing: fn(f32) -> f32,
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub col: Colors,
    pub sp: Spacing,
    pub r: Radii,
    pub text: TextSizes,
    pub size: Sizes,
    pub dur: Durations,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, a)
}

/// Jedyny motyw (ciemny).
pub static DARK: Theme = Theme {
    col: Colors {
        app_bg: rgb(8, 13, 22),
        panel: rgb(15, 23, 36),
        raised: rgb(28, 40, 58),
        sunken: rgb(8, 15, 26),
        hover: rgb(43, 66, 94),
        pressed: rgb(48, 76, 107),
        border: rgb(54, 72, 94),
        border_strong: rgb(109, 143, 180),
        text: rgb(240, 245, 252),
        text_muted: rgb(187, 201, 219),
        text_faint: rgb(154, 174, 197),
        accent: rgb(255, 184, 64),
        accent_hover: rgb(255, 200, 110),
        accent_pressed: rgb(228, 158, 42),
        accent_soft: rgba(255, 184, 64, 38),
        on_accent: rgb(30, 21, 6),
        danger: rgb(255, 112, 100),
        danger_hover: rgb(255, 148, 135),
        danger_soft: rgba(239, 88, 76, 40),
        success: rgb(84, 218, 162),
        info: rgb(114, 191, 255),
        warning: rgb(255, 184, 64),
        hull: rgb(255, 208, 87),
        shield: rgb(88, 198, 251),
        spent: rgb(246, 91, 83),
        charge: rgb(255, 213, 54),
        orange_token: rgb(245, 150, 60),
        force: rgb(186, 142, 255),
        shadow: rgba(0, 0, 0, 120),
    },
    sp: Spacing {
        xs: 4.0,
        sm: 8.0,
        md: 12.0,
        lg: 16.0,
    },
    r: Radii {
        panel: 8,
        control: 6,
        small: 4,
    },
    text: TextSizes {
        body: 13.0,
        small: 11.5,
        heading: 17.0,
        number: 20.0,
    },
    size: Sizes {
        control_h: 28.0,
        control_h_small: 24.0,
        icon: 18.0,
        top_bar_h: 44.0,
        row_h: 28.0,
        dial_cell: Vec2::new(34.0, 26.0),
        chip_h: 22.0,
        tab_h: 30.0,
        border: 1.0,
        accent_bar: 2.0,
        unit: 16.0,
        unit_gap: 1.0,
        unit_group_gap: 6.0,
        unit_min: 9.0,
    },
    dur: Durations {
        fast: 0.12,
        normal: 0.18,
        slow: 0.32,
        flash: 0.6,
        banner: 1.2,
        pulse: 1.6,
        easing: egui::emath::easing::cubic_out,
    },
};

/// Motyw dla danego `Ui` (dziś zawsze ciemny; parametr zostaje na skalę i wariant).
pub fn of(_ui: &egui::Ui) -> &'static Theme {
    get()
}

/// Motyw bez `Ui` (systemy, malowanie poza widżetami).
pub fn get() -> &'static Theme {
    static TOUCH: Theme = Theme {
        sp: Spacing {
            sm: 6.,
            md: 8.,
            lg: 12.,
            ..DARK.sp
        },
        size: Sizes {
            control_h: 42.,
            control_h_small: 40.,
            row_h: 40.,
            tab_h: 42.,
            dial_cell: Vec2::new(40., 40.),
            ..DARK.size
        },
        text: TextSizes {
            body: 14.,
            small: 12.,
            ..DARK.text
        },
        ..DARK
    };
    if crate::mobile::touch_ui() {
        &TOUCH
    } else {
        &DARK
    }
}

impl Theme {
    pub fn font(&self, size: f32) -> FontId {
        FontId::proportional(size)
    }

    pub fn font_strong(&self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(FAMILY_SEMIBOLD.into()))
    }

    pub fn body(&self) -> FontId {
        self.font(self.text.body)
    }

    pub fn body_strong(&self) -> FontId {
        self.font_strong(self.text.body)
    }

    pub fn small(&self) -> FontId {
        self.font(self.text.small)
    }

    pub fn small_strong(&self) -> FontId {
        self.font_strong(self.text.small)
    }

    pub fn heading(&self) -> FontId {
        self.font_strong(self.text.heading)
    }

    pub fn number(&self) -> FontId {
        self.font_strong(self.text.number)
    }

    /// Kolor gracza (1 albo 2) na ciemnym tle: baza ze stołu, rozjaśniona dla czytelności.
    pub fn player(&self, player: u8) -> Color32 {
        let c = bevy::color::Color::to_srgba(&crate::table::player_color(player));
        let lift = |v: f32| ((v + (1.0 - v) * 0.39) * 255.0).round() as u8;
        Color32::from_rgb(lift(c.red), lift(c.green), lift(c.blue))
    }

    /// Kolor gracza przyciemniony do tła plakietki.
    pub fn player_soft(&self, player: u8) -> Color32 {
        self.player(player).gamma_multiply(0.22)
    }

    /// Kolor trudności manewru (te same co w starym interfejsie).
    pub fn difficulty(&self, d: Difficulty) -> Color32 {
        crate::squad_ui::difficulty_color(d)
    }

    /// Zaokrąglenie paneli.
    pub fn panel_radius(&self) -> CornerRadius {
        CornerRadius::same(self.r.panel)
    }

    pub fn control_radius(&self) -> CornerRadius {
        CornerRadius::same(self.r.control)
    }

    pub fn panel_shadow(&self) -> Shadow {
        if crate::mobile::touch_ui() {
            return Shadow::NONE;
        }
        Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 0,
            color: self.col.shadow,
        }
    }

    pub fn border_stroke(&self) -> Stroke {
        Stroke::new(self.size.border, self.col.border)
    }

    /// Styl egui wynikający z motywu. `instant`: animacje egui wyłączone (tryb zrzutów albo
    /// ustawienie `Animations`).
    pub fn style(&self, base: &egui::Style, instant: bool) -> egui::Style {
        let c = &self.col;
        let mut s = base.clone();
        let semibold = FontFamily::Name(FAMILY_SEMIBOLD.into());
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(self.text.small)),
            (TextStyle::Body, FontId::proportional(self.text.body)),
            (
                TextStyle::Button,
                FontId::new(self.text.body, semibold.clone()),
            ),
            (
                TextStyle::Heading,
                FontId::new(self.text.heading, semibold.clone()),
            ),
            (TextStyle::Monospace, FontId::monospace(12.0)),
        ]
        .into();
        s.animation_time = if instant { 0.0 } else { self.dur.normal };
        s.interaction.tooltip_delay = 0.16;
        s.interaction.selectable_labels = false;

        let sp = &mut s.spacing;
        sp.item_spacing = Vec2::new(self.sp.sm, self.sp.sm);
        sp.button_padding = Vec2::new(self.sp.md, self.sp.xs);
        sp.window_margin = Margin::same(self.sp.md as i8);
        sp.menu_margin = Margin::same(self.sp.sm as i8);
        sp.interact_size = Vec2::new(40.0, self.size.control_h);
        sp.icon_width = 14.0;
        sp.icon_width_inner = 8.0;
        sp.icon_spacing = 6.0;
        sp.tooltip_width = 300.0;
        sp.indent = self.sp.lg;
        sp.scroll = egui::style::ScrollStyle::thin();
        sp.scroll.floating_width = 4.0;
        sp.scroll.foreground_color = true;
        sp.scroll.dormant_handle_opacity = 0.44;
        sp.scroll.active_handle_opacity = 0.88;

        let v = &mut s.visuals;
        v.dark_mode = true;
        v.override_text_color = None;
        v.weak_text_color = Some(c.text_muted);
        v.hyperlink_color = c.accent;
        v.faint_bg_color = c.raised;
        v.extreme_bg_color = c.sunken;
        v.text_edit_bg_color = Some(c.sunken);
        v.code_bg_color = c.sunken;
        v.warn_fg_color = c.warning;
        v.error_fg_color = c.danger;
        v.window_corner_radius = self.panel_radius();
        v.menu_corner_radius = self.panel_radius();
        v.window_shadow = self.panel_shadow();
        v.popup_shadow = Shadow {
            offset: [0, 4],
            blur: 12,
            spread: 0,
            color: c.shadow,
        };
        v.window_fill = c.panel.to_opaque();
        v.panel_fill = c.panel;
        v.window_stroke = self.border_stroke();
        v.window_highlight_topmost = false;
        v.selection.bg_fill = c.accent_soft;
        v.selection.stroke = Stroke::new(1.0, c.accent);
        v.collapsing_header_frame = false;
        v.indent_has_left_vline = false;
        v.striped = false;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;

        let ctl = self.control_radius();
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = c.panel;
        w.noninteractive.weak_bg_fill = c.panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, c.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, c.text);
        w.noninteractive.corner_radius = ctl;
        w.inactive.bg_fill = c.raised;
        w.inactive.weak_bg_fill = c.raised;
        w.inactive.bg_stroke = Stroke::new(1.0, c.border);
        w.inactive.fg_stroke = Stroke::new(1.0, c.text);
        w.inactive.corner_radius = ctl;
        w.inactive.expansion = 0.0;
        w.hovered.bg_fill = c.hover;
        w.hovered.weak_bg_fill = c.hover;
        w.hovered.bg_stroke = Stroke::new(1.4, c.accent_hover);
        w.hovered.fg_stroke = Stroke::new(1.5, c.text);
        w.hovered.corner_radius = ctl;
        w.hovered.expansion = 0.0;
        w.active.bg_fill = c.pressed;
        w.active.weak_bg_fill = c.pressed;
        w.active.bg_stroke = Stroke::new(1.0, c.accent);
        w.active.fg_stroke = Stroke::new(1.5, c.text);
        w.active.corner_radius = ctl;
        w.active.expansion = 0.0;
        w.open.bg_fill = c.pressed;
        w.open.weak_bg_fill = c.pressed;
        w.open.bg_stroke = Stroke::new(1.0, c.border_strong);
        w.open.fg_stroke = Stroke::new(1.0, c.text);
        w.open.corner_radius = ctl;
        s
    }
}

/// Czcionki interfejsu: Inter na początku rodziny proporcjonalnej (domyślne czcionki egui
/// zostają jako zapas dla znaków, których Inter nie ma), rodzina `semibold` z Inter SemiBold
/// i, gdy paczka ją ma, rodzina `xwing` z czcionką symboli X-Wing (bez paczki tej rodziny nie
/// ma i widżety piszą tekst).
pub fn fonts(symbols: Option<&[u8]>) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    defs.font_data.insert(
        FONT_REGULAR.into(),
        Arc::new(FontData::from_static(INTER_REGULAR)),
    );
    defs.font_data.insert(
        FONT_SEMIBOLD.into(),
        Arc::new(FontData::from_static(INTER_SEMIBOLD)),
    );
    let fallback = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    defs.families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, FONT_REGULAR.into());
    let mut strong = vec![FONT_SEMIBOLD.to_string()];
    strong.extend(fallback);
    defs.families
        .insert(FontFamily::Name(FAMILY_SEMIBOLD.into()), strong);
    if let Some(bytes) = symbols {
        defs.font_data.insert(
            FONT_SYMBOLS.into(),
            Arc::new(FontData::from_owned(bytes.to_vec())),
        );
        defs.families.insert(
            FontFamily::Name(FAMILY_SYMBOLS.into()),
            vec![FONT_SYMBOLS.to_string(), FONT_SEMIBOLD.to_string()],
        );
    }
    defs
}

/// Czcionki motywu już działają (`set_fonts` wchodzi w życie od następnego przebiegu egui;
/// widżet z rodziną `semibold` wcześniej zatrzymałby program).
pub fn fonts_ready(ctx: &egui::Context) -> bool {
    let family = FontFamily::Name(FAMILY_SEMIBOLD.into());
    ctx.fonts(|f| f.definitions().families.contains_key(&family))
}

/// Czcionka symboli X-Wing jest wczytana (z paczki).
pub fn symbols_ready(ctx: &egui::Context) -> bool {
    let family = FontFamily::Name(FAMILY_SYMBOLS.into());
    ctx.fonts(|f| f.definitions().families.contains_key(&family))
}

/// Czcionka symboli o danym rozmiarze.
pub fn symbol_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_SYMBOLS.into()))
}

/// Ustawia czcionki i styl motywu w kontekście (raz; ponownie tylko przy zmianie `instant`).
pub fn apply(ctx: &egui::Context, instant: bool, symbols: Option<&[u8]>) {
    ctx.set_fonts(fonts(symbols));
    ctx.set_theme(egui::Theme::Dark);
    let base = ctx.style_of(egui::Theme::Dark);
    ctx.set_style_of(egui::Theme::Dark, get().style(&base, instant));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_small_text_on_dark_surfaces() {
        let luminance = |c: Color32| {
            let [r, g, b, _] = c.to_array().map(|byte| {
                let channel = f32::from(byte) / 255.;
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let c = DARK.col;
        for ink in [
            c.text,
            c.text_muted,
            c.text_faint,
            c.success,
            c.danger,
            c.info,
            c.accent,
            DARK.player(1),
            DARK.player(2),
        ] {
            for bg in [c.raised, c.panel, c.sunken] {
                assert!(
                    (luminance(ink) + 0.05) / (luminance(bg) + 0.05) >= 4.5,
                    "{ink:?} / {bg:?}"
                );
            }
        }
    }

    #[test]
    fn fonts_register_inter_first() {
        let d = fonts(None);
        assert!(
            !d.families
                .contains_key(&FontFamily::Name(FAMILY_SYMBOLS.into()))
        );
        let s = fonts(Some(INTER_REGULAR));
        assert_eq!(
            s.families[&FontFamily::Name(FAMILY_SYMBOLS.into())][0],
            FONT_SYMBOLS
        );
        assert_eq!(d.families[&FontFamily::Proportional][0], FONT_REGULAR);
        assert_eq!(
            d.families[&FontFamily::Name(FAMILY_SEMIBOLD.into())][0],
            FONT_SEMIBOLD
        );
        assert!(INTER_REGULAR.len() > 100_000 && INTER_SEMIBOLD.len() > 100_000);
    }

    #[test]
    fn spacing_on_4px_grid() {
        let s = DARK.sp;
        for v in [s.xs, s.sm, s.md, s.lg] {
            assert_eq!(v % 4.0, 0.0);
        }
    }

    #[test]
    fn instant_style_has_no_animation() {
        let base = egui::Style::default();
        assert_eq!(DARK.style(&base, true).animation_time, 0.0);
        assert!(DARK.style(&base, false).animation_time > 0.0);
    }
}
