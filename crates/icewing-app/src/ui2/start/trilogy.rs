//! Episode mission lists and diagrams of the scoring zones used on the table.
use super::{
    Glyph, StartUi,
    campaign::{self, Selection},
    t, theme, w,
};
use bevy_egui::egui::{self, Align2, Color32, Painter, Rect, Sense, StrokeKind, Ui, pos2, vec2};
use icewing_core::rules::mission::{
    Scenario,
    trilogy::{ALL, Battle, Zone},
};

pub(super) const EPISODES: [(&str, &str, Color32); 3] = [
    ("IV", "A New Hope", Color32::from_rgb(255, 190, 110)),
    (
        "V",
        "The Empire Strikes Back",
        Color32::from_rgb(128, 207, 255),
    ),
    ("VI", "Return of the Jedi", Color32::from_rgb(114, 226, 180)),
];
pub(super) const MISSIONS: usize = ALL.len() / EPISODES.len();
const ROUNDS: [(u16, &str); 3] = [(2, "2–3"), (4, "4–5"), (6, "6–8")];
const CYAN: Color32 = Color32::from_rgb(99, 221, 255);
const GOLD: Color32 = Color32::from_rgb(255, 184, 73);

fn index(battle: Battle) -> usize {
    ALL.iter()
        .position(|&b| b == battle)
        .expect("episode mission")
}

pub(super) fn accent(battle: Battle) -> Color32 {
    EPISODES[index(battle) / MISSIONS].2
}

pub(super) fn lineups(ui: &mut Ui, battle: Battle, solo: bool) {
    let th = theme::of(ui);
    let [rebels, empire] = crate::game::solo::campaign::wing_names(battle);
    let (host, guest) = if solo {
        ("Rebels (you)", "\nEmpire (bot)")
    } else {
        ("Rebels (host)", "\nEmpire (guest)")
    };
    let mut job = egui::text::LayoutJob::default();
    for (seat, label, ships) in [(1, host, rebels), (2, guest, empire)] {
        job.append(
            label,
            0.,
            egui::TextFormat::simple(th.small_strong(), th.player(seat)),
        );
        job.append(
            ships,
            th.sp.sm,
            egui::TextFormat::simple(th.small(), th.col.text_muted),
        );
    }
    ui.label(job);
}

// An abstract horizon, drawn within the title panel at any scale.
fn horizon(ui: &Ui, rect: Rect, episode: usize) {
    let (roman, film, ink) = EPISODES[episode];
    let th = theme::of(ui);
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 4., th.col.sunken);
    for i in 0..55 {
        let v = vec2(
            ((i * 73 + 17) % 131) as f32 / 131.,
            ((i * i * 31 + 9) % 163) as f32 / 163.,
        );
        p.circle_filled(
            rect.min + v * rect.size(),
            if i % 7 == 0 { 1. } else { 0.6 },
            ink.gamma_multiply(0.42),
        );
    }
    let center = rect.right_bottom() + vec2(33., 51.);
    for (r, a) in [(119., 0.05), (111., 0.1), (105., 0.25), (102., 0.92)] {
        p.circle_filled(center, r, ink.gamma_multiply(a));
    }
    p.circle_filled(center + vec2(1., 2.), 101., th.col.panel);
    p.circle_stroke(center, 131., (1., ink.gamma_multiply(0.29)));
    let moon = rect.right_top() + vec2(-52., 19.);
    p.circle_filled(moon, 4.5, ink);
    p.circle_filled(moon + vec2(2., 1.), 4., th.col.sunken);
    p.text(
        rect.left_top() + vec2(14., 10.),
        Align2::LEFT_TOP,
        format!("EPISODE {roman}"),
        th.small_strong(),
        ink,
    );
    p.text(
        rect.left_bottom() + vec2(14., -10.),
        Align2::LEFT_BOTTOM,
        film,
        th.font_strong((rect.width() / 14.5).clamp(13., 19.)),
        th.col.text,
    );
    p.hline(rect.x_range(), rect.bottom() - 1., (2., ink));
}

pub(super) fn gallery(ui: &mut Ui, st: &mut StartUi, episode: usize, max_h: f32) {
    let th = theme::of(ui);
    let width = ui.available_width();
    let stacked = width < 590.;
    let gap = if stacked { 8. } else { 16. };
    let poster = if stacked {
        (max_h * 0.26).clamp(115., 176.)
    } else {
        0.
    };
    let overhead = if stacked { poster + gap } else { 0. };
    let step = ((max_h - overhead) / MISSIONS as f32).clamp(49., 66.);
    let height = overhead + step * MISSIONS as f32;
    let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut cover = area;
    let mut list = area;
    if stacked {
        cover.set_height(poster);
        list.min.y += overhead;
    } else {
        cover.set_width(width * 0.49);
        list.min.x = cover.right() + gap;
    }
    campaign::episode_cover(ui, st, cover, episode, None);
    let ink = EPISODES[episode].2;
    let w = list.width();
    for row in 0..MISSIONS {
        let b = ALL[episode * MISSIONS + row];
        let rect = Rect::from_min_size(
            list.min + vec2(0., row as f32 * step),
            vec2(w, step - if row + 1 == MISSIONS { 0. } else { 5. }),
        );
        let (title, lead) = t::trilogy_briefing(b);
        let response = ui
            .interact(rect, ui.id().with(b), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(lead);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
        let hot = response.hovered() || response.has_focus();
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 4., if hot { th.col.hover } else { th.col.raised });
        if hot {
            p.rect_stroke(rect, 4., (1., ink), StrokeKind::Inside);
        }
        let y = rect.center().y;
        let x = rect.left() + 12.;
        p.text(
            pos2(x, y),
            Align2::LEFT_CENTER,
            format!("{:02}", row + 1),
            th.small_strong(),
            ink,
        );
        let save = campaign::save(Scenario::Trilogy(b), &st.history);
        let size = ((w - 79.) / 12.).clamp(12., 16.);
        let mut font = th.font_strong(size);
        let title_width = p
            .layout_no_wrap(title.to_owned(), font.clone(), th.col.text)
            .size()
            .x;
        font.size *= ((w - 69.) / title_width).min(1.);
        p.text(
            pos2(x + 27., y - if save.is_some() { 8. } else { 0. }),
            Align2::LEFT_CENTER,
            title,
            font,
            th.col.text,
        );
        if let Some((round, _)) = save {
            p.text(
                pos2(x + 27., y + 10.),
                Align2::LEFT_CENTER,
                format!("Solo · Round {round}"),
                th.small(),
                ink,
            );
        }
        w::paint_glyph(
            &p,
            Rect::from_center_size(pos2(rect.right() - 16., y), vec2(15., 15.)),
            Glyph::ChevronRight,
            ink,
        );
        if response.clicked() {
            st.battle = Some(Selection::Trilogy(b));
            st.campaign_mode = campaign::Mode::Solo;
        }
    }
}

fn plot(p: &Painter, map: Rect, zones: &[Zone], active: bool) {
    let base = Color32::from_rgb(9, 20, 33);
    let border = Color32::from_rgb(49, 74, 97);
    p.rect_filled(map, 3., base);
    p.rect_stroke(
        map,
        3.,
        (1., if active { CYAN } else { border }),
        StrokeKind::Inside,
    );
    let scale = map.width() / 914_400.;
    let mid = map.center();
    for a in [-0.25, 0., 0.25] {
        let d = a * map.width();
        p.hline(map.x_range(), mid.y + d, (0.6, border.gamma_multiply(0.6)));
        p.vline(mid.x + d, map.y_range(), (0.6, border.gamma_multiply(0.6)));
    }
    for z in zones {
        let c = mid + vec2(z.x as f32, -z.y as f32) * scale;
        let r = z.radius as f32 * scale;
        let ink = if z.weight == 2 { GOLD } else { CYAN };
        p.circle_filled(c, r, ink.gamma_multiply(0.18));
        p.circle_stroke(c, r, (1.5, ink));
        if z.weight == 2 {
            p.circle_stroke(c, r * 0.68, (1., ink));
        }
        p.circle_filled(c, 1.8, ink);
    }
}

pub(in crate::ui2) fn trilogy_chart(ui: &mut Ui, battle: Battle, round: u16) {
    let th = theme::of(ui);
    let width = ui.available_width();
    let side = ((width - 16.) / 3.).min(102.);
    let (row, _) = ui.allocate_exact_size(vec2(width, side + 23.), Sense::hover());
    for (i, (start, label)) in ROUNDS.into_iter().enumerate() {
        let active = round > 0 && Battle::stage(round) == i;
        let center = pos2(
            row.left() + width * (i as f32 + 0.5) / 3.,
            row.top() + side / 2.,
        );
        let rect = Rect::from_center_size(center, vec2(side, side));
        plot(ui.painter(), rect, battle.zones(start), active);
        ui.painter().text(
            rect.center_bottom() + vec2(0., 5.),
            Align2::CENTER_TOP,
            format!("R{label}"),
            th.small_strong(),
            if active { CYAN } else { th.col.text_muted },
        );
    }
}

pub(super) fn poster(ui: &mut Ui, battle: Battle) {
    let th = theme::of(ui);
    let width = ui.available_width();
    let i = index(battle);
    let (banner, _) = ui.allocate_exact_size(vec2(width, 72.), Sense::hover());
    horizon(ui, banner, i / MISSIONS);
    ui.add_space(th.sp.xs);
    w::caption(
        ui,
        &format!("AI MADE    /    MISSION {:02} OF 07", i % MISSIONS + 1),
    );
    ui.add_space(th.sp.sm);
    trilogy_chart(ui, battle, 0);
    ui.add_space(th.sp.xs);
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(CYAN, "Single ring ×1");
        ui.add_space(th.sp.sm);
        ui.colored_label(GOLD, "Double ring ×2");
    });
    w::muted(ui, "The active zones change in rounds 4 and 6.");
}
