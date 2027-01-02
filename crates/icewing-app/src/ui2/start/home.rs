//! Strona główna. Tekstura pozostaje prostokątna, tylko krawędzie paneli są ścięte.
use super::{
    Align2, Glyph, Id, Kind, Rect, Sense, StartUi, Stroke, Ui, anim, button, mix, t, theme, w,
};
#[cfg(not(target_arch = "wasm32"))]
use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, Image, ImageSampler, ImageType},
};
use bevy_egui::egui::{
    self, Color32 as Color, Painter, Pos2, TextureHandle, epaint::Vertex, pos2, vec2,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Section {
    Public,
    Private,
    Bot,
    Campaign,
    Blitzwing,
    History,
    Settings,
    Tutorial,
    Resume,
}

// Keep the existing cover order in web/build.py via artwork_index.
const MODES: [Section; 5] = [
    Section::Public,
    Section::Private,
    Section::Bot,
    Section::Campaign,
    Section::Blitzwing,
];

impl Section {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Public => t::PLAY_PUBLIC,
            Self::Private => t::PLAY_PRIVATE,
            Self::Bot => t::PLAY_BOT,
            Self::Campaign => "Campaign",
            Self::Blitzwing => "Blitzwing",
            Self::History => t::HISTORY,
            Self::Settings => t::SETTINGS,
            Self::Tutorial => t::TUTORIAL,
            Self::Resume => t::CONTINUE,
        }
    }

    pub(super) fn color(self) -> Color {
        let c = &theme::get().col;
        match self {
            Self::Private => c.accent_hover,
            Self::Bot => c.force,
            Self::Campaign => c.danger_hover,
            Self::Blitzwing => Color::from_rgb(86, 239, 197),
            _ => c.shield,
        }
    }
}

// The Campaign card also serves as the first cover in the battle list.
const FIRST_COVER: usize = 3;
const FIRST_EPISODE: usize = FIRST_COVER + super::campaign::BATTLES.len();
const BLITZ_ART: usize = FIRST_EPISODE + super::trilogy::EPISODES.len();
const IMAGE_COUNT: usize = BLITZ_ART + 1;
fn artwork_index(i: usize) -> usize {
    if MODES[i] == Section::Blitzwing {
        BLITZ_ART
    } else {
        i
    }
}
pub(super) struct Artwork([Option<TextureHandle>; IMAGE_COUNT]);

impl Artwork {
    pub(super) fn cover(&self, battle: usize) -> Option<&TextureHandle> {
        self.0[FIRST_COVER + battle].as_ref()
    }

    pub(super) fn episode(&self, index: usize) -> Option<&TextureHandle> {
        self.0[FIRST_EPISODE + index].as_ref()
    }

    fn title(index: usize) -> &'static str {
        if index == BLITZ_ART {
            Section::Blitzwing.title()
        } else if index < FIRST_COVER {
            MODES[index].title()
        } else if index >= FIRST_EPISODE {
            super::trilogy::EPISODES[index - FIRST_EPISODE].1
        } else {
            t::scenario_name(super::campaign::BATTLES[index - FIRST_COVER].scenario)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load(ctx: &egui::Context) -> Self {
        let images: [&[u8]; FIRST_EPISODE] = [
            include_bytes!("../../../assets/menu/public.jpg"),
            include_bytes!("../../../assets/menu/private.jpg"),
            include_bytes!("../../../assets/menu/bot.jpg"),
            include_bytes!("../../../assets/menu/campaign.jpg"),
            include_bytes!("../../../assets/menu/coruscant.jpg"),
            include_bytes!("../../../assets/menu/endor.jpg"),
        ];
        Self(std::array::from_fn(|i| {
            let mut img = Image::from_buffer(
                images.get(i)?,
                ImageType::Extension("jpg"),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::default(),
                RenderAssetUsages::MAIN_WORLD,
            )
            .expect("menu artwork");
            if crate::mobile::touch_ui() {
                // Reuse the hull texture filter in place. Egui needs only
                // the first retained level, 600 × 760 for the bundled art.
                crate::media::mipmaps(&mut img, 768);
            }
            let size = [img.width() as usize, img.height() as usize];
            let base = &img.data.as_deref().unwrap()[..size[0] * size[1] * 4];
            let pixels = egui::ColorImage::from_rgba_premultiplied(size, base);
            Some(ctx.load_texture(Self::title(i), pixels, egui::TextureOptions::LINEAR))
        }))
    }

    // The browser has already fetched the front-page images for /play/.
    // A slow or missing decoration must never block the menu controls.
    #[cfg(target_arch = "wasm32")]
    fn refresh(&mut self, ctx: &egui::Context, campaign_only: bool) {
        let small = crate::mobile::touch_ui()
            || ctx.content_rect().height() * ctx.pixels_per_point() <= 900.;
        for (i, slot) in self.0.iter_mut().enumerate() {
            if slot.is_some()
                || (campaign_only && (i < FIRST_COVER || i == BLITZ_ART))
                || (!campaign_only && i > FIRST_COVER && i != BLITZ_ART)
            {
                continue;
            }
            let [w, h] = match ((FIRST_EPISODE..BLITZ_ART).contains(&i), small) {
                (true, true) => [600, 400],
                (true, false) => [1080, 720],
                (false, true) => [600, 760],
                (false, false) => [1200, 1520],
            };
            let Some(rgba) = crate::web::menu_image(i, w, h) else {
                continue;
            };
            let pixels = if rgba.len() == w * h * 4 {
                egui::ColorImage::from_rgba_premultiplied([w, h], &rgba)
            } else {
                egui::ColorImage::filled([1, 1], Color::from_rgb(20, 40, 62))
            };
            *slot = Some(ctx.load_texture(Self::title(i), pixels, egui::TextureOptions::LINEAR));
        }
    }
}

/// Prostokąt przed nachyleniem i przesunięcie górnej krawędzi względem dolnej.
#[derive(Clone, Copy)]
struct Card {
    rect: Rect,
    slant: f32,
}

impl Card {
    fn point(self, x: f32, y: f32) -> Pos2 {
        self.rect.lerp_inside(vec2(x, y)) + vec2(self.slant * (0.5 - y), 0.)
    }

    fn contains(self, pos: Pos2) -> bool {
        let y = (pos.y - self.rect.top()) / self.rect.height();
        self.rect.contains(pos - vec2(self.slant * (0.5 - y), 0.))
    }
}

fn cards(area: Rect, hot: [f32; MODES.len()]) -> [Card; MODES.len()] {
    let slant = (area.height() * 0.14).min(area.width() * 0.075);
    let gap = (area.width() * 0.013).clamp(5., 22.);
    let count = MODES.len() as f32;
    let total = area.width() - slant - (count - 1.) * gap;
    let base = total / (count + hot.iter().sum::<f32>() * 0.40);
    let mut x = area.left() + slant * 0.5;
    hot.map(|value| {
        let width = base * (1. + 0.40 * value);
        let rise = area.height() * 0.028 * value;
        let rect = Rect::from_min_max(
            pos2(x, area.top() - rise),
            pos2(x + width, area.bottom() + rise),
        );
        x += width + gap;
        Card { rect, slant }
    })
}

/// Pokrycie bez zmiany proporcji. Na szerszym kaflu zachowaj górną część zdjęcia.
fn paint_card(p: &Painter, card: Card, index: usize, texture: &Option<TextureHandle>, hot: f32) {
    let th = theme::get();
    let mode = MODES[index];
    let color = mode.color();
    let r = card.rect;
    let points = [
        card.point(0., 0.),
        card.point(1., 0.),
        card.point(1., 1.),
        card.point(0., 1.),
    ];
    if let Some(texture) = texture {
        let size = texture.size_vec2();
        let scale = ((r.width() + card.slant) / size.x).max(r.height() / size.y);
        let crop = Rect::from_min_size(
            r.center_top() - vec2(0.5 * size.x * scale, (size.y * scale - r.height()) * 0.33),
            size * scale,
        );
        let mut image = egui::Mesh::with_texture(texture.id());
        for pos in points {
            let uv = ((pos - crop.min) / crop.size()).to_pos2();
            image.vertices.push(Vertex {
                pos,
                uv,
                color: Color::from_gray((226. + 29. * hot) as u8),
            });
        }
        image.add_triangle(0, 1, 2);
        image.add_triangle(2, 3, 0);
        p.add(image);
    }
    let mut shade = egui::Mesh::default();
    for (y, a) in [(0.36, 0), (0.62, 150), (0.79, 245), (1., 255)] {
        for x in [0., 1.] {
            shade.colored_vertex(card.point(x, y), Color::from_rgba_unmultiplied(4, 9, 18, a));
        }
    }
    for k in [0, 2, 4] {
        shade.add_triangle(k, k + 1, k + 2);
        shade.add_triangle(k + 1, k + 2, k + 3);
    }
    p.add(shade);
    p.add(egui::Shape::closed_line(
        points.to_vec(),
        Stroke::new(1. + hot, mix(color.gamma_multiply(0.40), color, hot)),
    ));
    let hint = [
        "Find an opponent",
        "Invite a friend",
        "Choose a difficulty",
        "Solo or online 1v1",
        "15 min · Solo or 1v1",
    ][index];
    let label = mode.title().to_uppercase();
    if card.slant == 0. {
        let detail = r.height() >= 108.;
        let y = r.bottom() - if detail { 42. } else { 20. };
        let left = r.left() + 12.;
        let font = th.font_strong(((r.width() - 24.) / 9.).min(22.).min(r.height() * 0.38));
        p.text(
            pos2(left, y),
            Align2::LEFT_CENTER,
            label,
            font,
            Color::WHITE,
        );
        if detail {
            p.text(
                pos2(left, r.bottom() - 19.),
                Align2::LEFT_CENTER,
                hint,
                th.body(),
                th.col.text,
            );
        }
        p.hline(r.x_range(), r.bottom() - 1.5, (3., color));
        return;
    }
    let s = (r.width() / 330.).min(r.height() / 440.).min(1.8);
    let x = card.point(0.10, 0.78).x;
    let y = card.point(0., 0.815 - 0.022 * hot).y;
    let bar = pos2(x, y - 34. * s);
    let end = bar + vec2((40. + 30. * hot) * s, 0.);
    p.line_segment([bar, end], (3. * s, color));
    for offset in [7., 13.] {
        let a = end + vec2(offset * s, 0.);
        p.line_segment([a, a + vec2(2. * s, -3. * s)], (2. * s, color));
    }
    let font = th.font_strong(28. * s);
    let mut job = egui::text::LayoutJob::simple_singleline(label, font, Color::WHITE);
    job.sections[0].format.italics = true;
    let text = p.layout_job(job);
    p.galley(pos2(x, y - text.size().y * 0.5), text, Color::WHITE);
    p.text(
        pos2(x, y + 33. * s),
        Align2::LEFT_CENTER,
        hint,
        th.font(15. * s),
        th.col.text_muted,
    );
    let tip = pos2(card.point(0.875 + 0.03 * hot, 0.89).x, y + 33. * s);
    let stroke = Stroke::new(2. * s, color);
    p.line_segment([tip - vec2((20. + 10. * hot) * s, 0.), tip], stroke);
    p.add(egui::Shape::line(
        vec![tip - vec2(7., 7.) * s, tip, tip - vec2(7., -7.) * s],
        stroke,
    ));
    let stripe = card.point(0., 1.);
    p.line_segment([stripe, stripe + vec2(r.width(), 0.)], (2. + hot, color));
}

// Znak z assets/icewing.svg bez tła ikony okna.
fn logo(p: &Painter, center: Pos2, height: f32) {
    let pt = |x: f32, y: f32| center + vec2(x - 128., y - 126.) * (height / 197.);
    let fill = |points: Vec<Pos2>, rgb: [u8; 3]| {
        p.add(egui::Shape::convex_polygon(
            points,
            Color::from_rgb(rgb[0], rgb[1], rgb[2]),
            Stroke::NONE,
        ));
    };
    for d in [-1.0_f32, 1.] {
        let at = |x, y| pt(128. + d * x, y);
        fill(
            vec![at(114., 65.), at(40., 92.), at(31., 136.), at(87., 102.)],
            [198, 244, 255],
        );
        fill(
            vec![at(114., 65.), at(31., 136.), at(87., 102.)],
            [104, 203, 255],
        );
        fill(
            vec![at(83., 122.), at(27., 153.), at(16., 192.), at(61., 152.)],
            [121, 222, 255],
        );
        fill(
            vec![at(83., 122.), at(16., 192.), at(61., 152.)],
            [52, 152, 235],
        );
    }
    fill(
        vec![
            pt(128., 27.),
            pt(156., 112.),
            pt(128., 224.),
            pt(100., 112.),
        ],
        [243, 253, 255],
    );
    fill(
        vec![pt(128., 27.), pt(156., 112.), pt(128., 224.)],
        [105, 214, 255],
    );
    fill(
        vec![
            pt(100., 112.),
            pt(128., 134.),
            pt(156., 112.),
            pt(128., 224.),
        ],
        [43, 140, 229],
    );
}

fn modes(ui: &mut Ui, area: Rect, art: &Artwork, active: bool) -> Option<Section> {
    let id = ui.id().with("modes");
    let response = ui.interact(
        area.expand2(vec2(0., area.height() * 0.03)),
        id,
        Sense::CLICK,
    );
    // Testujemy geometrię widoczną w chwili zdarzenia. Wspólny prostokąt
    // myszy zapobiega nakładaniu się stref kliknięć przy skośnych bokach.
    let prev = ui
        .data(|d| d.get_temp::<[f32; MODES.len()]>(id))
        .unwrap_or_default();
    let visible = cards(area, prev);
    let pointer = response.hover_pos().filter(|_| active);
    let hovered = pointer.and_then(|pos| visible.iter().position(|c| c.contains(pos)));
    if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mut selected = None;
    let mut hot = [0.; MODES.len()];
    for (i, card) in visible.iter().enumerate() {
        let key = ui.interact(card.rect, id.with(i), Sense::focusable_noninteractive());
        key.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, active, MODES[i].title())
        });
        let focus = active && key.has_focus();
        let pressed = focus
            && ui.input(|k| k.key_pressed(egui::Key::Enter) || k.key_pressed(egui::Key::Space));
        if pressed || (hovered == Some(i) && response.clicked()) {
            selected = Some(MODES[i]);
        }
        let target = hovered == Some(i) || (hovered.is_none() && focus);
        hot[i] = anim::tween(
            ui.ctx(),
            id.with(("grow", i)),
            if target { 1. } else { 0. },
            0.32,
        );
    }
    ui.data_mut(|d| d.insert_temp(id, hot));
    for (i, mut card) in cards(area, hot).into_iter().enumerate() {
        let appear = anim::reveal(ui.ctx(), id.with("enter"), i, 0.055);
        card.rect = card
            .rect
            .translate(vec2(0., (1. - appear) * area.height() * 0.06));
        let mut p = ui.painter().clone();
        p.multiply_opacity(appear);
        paint_card(&p, card, i, &art.0[artwork_index(i)], hot[i]);
    }
    selected
}

// On touch the hit targets stay still, including while a finger is down.
// Keep a row for each of the header, navigation and (when present) Continue.
fn touch_rects(area: Rect, resume: bool) -> [Rect; MODES.len()] {
    let cards = Rect::from_min_max(
        area.min + vec2(0., 48.),
        area.max - vec2(0., if resume { 96. } else { 48. }),
    );
    let columns = if cards.width() >= 5. * 148. + 32. && area.height() < 500.
        || cards.width() >= 900. && area.height() < area.width()
    {
        MODES.len()
    } else if cards.height() < 360. || cards.width() >= 500. {
        2
    } else {
        1
    };
    let gap = vec2(8., 8.);
    let cells = vec2(columns as f32, MODES.len().div_ceil(columns) as f32);
    let stride = (cards.size() + gap) / cells;
    std::array::from_fn(|i| {
        let cell = vec2((i % columns) as f32, (i / columns) as f32);
        let mut size = stride - gap;
        if columns == 2 && i == MODES.len() - 1 {
            size.x = cards.width();
        }
        Rect::from_min_size(cards.min + cell * stride, size)
    })
}

fn touch_home(
    ui: &mut Ui,
    screen: Rect,
    art: &Artwork,
    save: Option<&super::SaveRow>,
    blocked: Option<&str>,
) -> Option<Section> {
    let th = theme::of(ui);
    let area = screen.shrink(8.);
    let row = |ui: &mut Ui, y| {
        ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    pos2(area.left(), y),
                    vec2(area.width(), 40.),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        )
    };
    let mut choice = None;
    let mut header = row(ui, area.top());
    logo(ui.painter(), area.min + vec2(21., 20.), 30.);
    ui.painter().text(
        area.min + vec2(48., 20.),
        Align2::LEFT_CENTER,
        t::APP_TITLE.to_uppercase(),
        th.font_strong(20.),
        th.col.text,
    );
    header.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        w::donate_link(ui.add(button(Kind::Secondary, t::DONATE).min_width(84.)));
    });
    for (i, rect) in touch_rects(area, save.is_some()).into_iter().enumerate() {
        let response = ui.interact(rect, ui.id().with(("mode", i)), Sense::click());
        let section = MODES[i];
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), section.title())
        });
        if response.clicked() {
            choice = Some(section);
        }
        let pressed = if response.is_pointer_button_down_on() {
            1.
        } else {
            0.
        };
        paint_card(
            ui.painter(),
            Card { rect, slant: 0. },
            i,
            &art.0[artwork_index(i)],
            pressed,
        );
    }
    if let Some(save) = save {
        let mut bar = row(ui, area.bottom() - 88.);
        if bar
            .add(button(Kind::Primary, t::CONTINUE).disabled(blocked))
            .clicked()
            || super::save_button(&mut bar, th, save, blocked).clicked()
        {
            choice = Some(Section::Resume);
        }
    }
    let mut footer = row(ui, area.bottom() - 40.);
    footer.spacing_mut().item_spacing.x = 6.;
    for (section, glyph) in [
        (Section::Tutorial, Glyph::Book),
        (Section::History, Glyph::Undo),
        (Section::Settings, Glyph::Sliders),
    ] {
        let mut control = button(Kind::Secondary, section.title());
        if area.width() > 380. {
            control = control.glyph(glyph);
        }
        if footer
            .add(control.min_width((area.width() - 12.) / 3.))
            .clicked()
        {
            choice = Some(section);
        }
    }
    choice
}

pub(super) fn show(
    ctx: &egui::Context,
    st: &mut StartUi,
    blocked: Option<&str>,
    active: bool,
) -> Option<Section> {
    let th = theme::get();
    let screen = ctx.content_rect();
    let active = active && st.section.is_none();
    let hidden = st.section == Some(Section::Campaign) || (crate::mobile::touch_ui() && !active);
    if hidden && st.section != Some(Section::Campaign) {
        // A direct visit from /play/ only needs the art in the visible form.
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let art = st.artwork.get_or_insert_with(|| Artwork::load(ctx));
    #[cfg(target_arch = "wasm32")]
    let art = {
        let art = st
            .artwork
            .get_or_insert_with(|| Artwork(Default::default()));
        art.refresh(ctx, hidden);
        art
    };
    if hidden {
        return None;
    }
    let width = (screen.width() * 0.88).min(screen.height() * 1.64);
    let height = (screen.height() * 0.665).min(width * 0.63);
    let area = Rect::from_center_size(screen.center(), vec2(width, height));
    let mut choice = None;
    egui::Area::new(Id::new("ui2_start"))
        .order(egui::Order::Background)
        .fixed_pos(screen.min)
        .movable(false)
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            if !active {
                ui.disable();
            }
            if crate::mobile::touch_ui()
                || screen.width() < 940.
                || screen.width() <= screen.height()
            {
                choice = touch_home(ui, screen, art, st.history.latest(), blocked);
                return;
            }
            let head_h = (area.top() - screen.top()).min(136.);
            let mid = area.top() - head_h * 0.5;
            let unit = (width / 1100.).clamp(0.65, 1.65).min(head_h / 75.);
            logo(
                ui.painter(),
                pos2(area.left() + 22. * unit, mid),
                38. * unit,
            );
            if width > 525. {
                let mut job = egui::text::LayoutJob::simple_singleline(
                    t::APP_TITLE.to_uppercase(),
                    th.font_strong(27. * unit),
                    th.col.text,
                );
                job.sections[0].format.extra_letter_spacing = 2.6 * unit;
                job.sections[0].format.italics = true;
                let title = ui.painter().layout_job(job);
                ui.painter().galley(
                    pos2(area.left() + 56. * unit, mid - title.size().y * 0.5),
                    title,
                    th.col.text,
                );
            }
            let mut nav = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_center_size(
                        pos2(area.center().x, mid),
                        vec2(width, 38.),
                    ))
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            nav.spacing_mut().item_spacing.x = th.sp.md;
            for (section, glyph) in [
                (Section::Settings, Glyph::Sliders),
                (Section::History, Glyph::Undo),
                (Section::Tutorial, Glyph::Book),
            ] {
                if nav
                    .add(button(Kind::Ghost, section.title()).glyph(glyph))
                    .clicked()
                {
                    choice = Some(section);
                }
            }
            if let Some(mode) = modes(ui, area, art, active) {
                choice = Some(mode);
            }
            let mut footer = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_max(
                        pos2(
                            screen.left(),
                            screen.bottom() - th.sp.sm - th.size.control_h_small,
                        ),
                        screen.right_bottom() - vec2(th.sp.lg, th.sp.sm),
                    ))
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            w::donate_link(footer.add(button(Kind::Secondary, t::DONATE).small().min_width(84.)));
            if let Some(row) = st.history.latest() {
                let w = width.min(620.);
                let y = area.bottom() + head_h * 0.49;
                let mut bar = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_center_size(
                            pos2(area.center().x, y),
                            vec2(w, 36.),
                        ))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                if bar
                    .add(
                        button(Kind::Primary, t::CONTINUE)
                            .min_width(100.)
                            .disabled(blocked),
                    )
                    .clicked()
                    || (bar.available_width() > 145.
                        && super::save_button(&mut bar, th, row, blocked).clicked())
                {
                    choice = Some(Section::Resume);
                }
            }
        });
    choice
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn touch_mode_targets_fit_between_the_header_and_both_footer_rows() {
        for (w, h) in [(320., 320.), (360., 800.), (640., 320.), (900., 440.)] {
            let area = Rect::from_min_size(Pos2::ZERO, vec2(w, h)).shrink(8.);
            for resume in [true, false] {
                let cards = touch_rects(area, resume);
                for (i, card) in cards.iter().enumerate() {
                    assert!(card.height() >= 44. && card.width() >= 148.);
                    assert!(card.top() > area.top() + 40.);
                    assert!(card.bottom() < area.bottom() - if resume { 88. } else { 40. });
                    assert!(cards[..i].iter().all(|other| !card.intersects(*other)));
                }
            }
        }
    }
    #[test]
    fn slanted_edges_match_painted_cards_even_mid_transition() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1120., 476.));
        for hot in [
            [0.; 5],
            [1., 0., 0., 0., 0.],
            [0.2, 0.8, 0., 0., 0.],
            [0., 0., 0., 0., 1.],
        ] {
            let cards = cards(area, hot);
            for (i, card) in cards.iter().enumerate() {
                for x in [0.002, 0.5, 0.998] {
                    for y in [0.002, 0.5, 0.998] {
                        for (j, other) in cards.iter().enumerate() {
                            assert_eq!(other.contains(card.point(x, y)), i == j);
                        }
                    }
                }
            }
        }
    }
}
