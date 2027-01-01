//! Campaign selection and mission briefings. Only a validated, unfinished
//! solo save for the chosen battle offers Continue here. Hosts resume online
//! battles from History.
use super::trilogy;
use super::{
    GameCmd, Glyph, History, Kind, SaveRow, StartUi, anim, big_button, button, t, theme, w,
};
use crate::game::solo::{Config, LEVELS};
use bevy_egui::egui::{
    self, Align2, Color32, Rect, RichText, Sense, StrokeKind, TextureHandle, Ui, pos2, vec2,
};
use icewing_ai::Level;
use icewing_core::rules::mission::{Scenario, trilogy::Battle as Mission};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Selection {
    Classic(usize),
    Trilogy(Mission),
}

impl Selection {
    fn details(self) -> Battle {
        match self {
            Self::Classic(i) => BATTLES[i],
            Self::Trilogy(mission) => {
                let (objective, lead) = t::trilogy_briefing(mission);
                Battle {
                    scenario: Scenario::Trilogy(mission),
                    sides: "Rebels vs Empire",
                    roles: lead,
                    objective,
                    lead,
                    accent: trilogy::accent(mission),
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(super) enum Mode {
    #[default]
    Solo,
    Private,
    Matchmaking,
}

#[derive(Clone, Copy)]
pub(super) struct Battle {
    pub(super) scenario: Scenario,
    sides: &'static str,
    roles: &'static str,
    objective: &'static str,
    lead: &'static str,
    accent: Color32,
}

// Order also determines the cover in home::Artwork.
pub(super) const BATTLES: [Battle; 3] = [
    Battle {
        scenario: Scenario::Yavin,
        sides: "Rebels vs Empire",
        roles: "Host attacks with the Rebels. Guest defends with the Empire.",
        objective: "Destroy the Death Star",
        lead: "Lead the Rebels on an eight-round trench run.",
        accent: Color32::from_rgb(255, 148, 135),
    },
    Battle {
        scenario: Scenario::Coruscant,
        sides: "Republic vs Separatists",
        roles: "Host attacks with the Republic. Guest defends with the Separatists.",
        objective: "Rescue the Chancellor",
        lead: "Lead the Republic strike force and bring the Chancellor home.",
        accent: Color32::from_rgb(108, 210, 255),
    },
    Battle {
        scenario: Scenario::Endor,
        sides: "Rebels vs Empire",
        roles: "Host attacks with the Rebels. Guest defends with the Empire.",
        objective: "Destroy the bridge",
        lead: "Take down both shield generators, then strike the bridge.",
        accent: Color32::from_rgb(112, 228, 172),
    },
];

pub(super) fn save(scenario: Scenario, history: &History) -> Option<(u16, &SaveRow)> {
    history.rows().iter().find_map(|row| {
        let (saved, round) = row.solo_battle?;
        (row.resumable && saved == scenario).then_some((round, row))
    })
}

fn modes(ui: &mut Ui, current: &mut Mode, width: f32, reverse: bool) {
    let mut choices = [
        (Mode::Solo, "Solo", 0.26),
        (Mode::Private, "Private", 0.31),
        (Mode::Matchmaking, "Matchmaking", 0.43),
    ];
    if reverse {
        choices.reverse();
    }
    ui.spacing_mut().item_spacing.x = 5.;
    for (mode, label, share) in choices {
        let option = button(Kind::Secondary, label)
            .min_width((width - 11.) * share)
            .selected(mode == *current);
        if ui
            .add(if width < 300. { option.small() } else { option })
            .clicked()
        {
            *current = mode;
        }
    }
}

pub(super) fn heading(ui: &mut Ui, st: &mut StartUi) -> bool {
    let selected = st.battle;
    let th = theme::of(ui);
    let accent = selected.map_or(th.col.text, |s| s.details().accent);
    let title = if selected.is_some() {
        "Mission briefing"
    } else {
        "Choose a battle"
    };
    let width = ui.available_width();
    let wide = width >= 600.;
    let back = ui
        .horizontal(|ui| {
            let response = ui.add(button(Kind::Secondary, t::BACK).glyph(Glyph::ChevronLeft));
            ui.add_space(th.sp.sm);
            ui.label(
                RichText::new(title)
                    .font(th.font_strong(if wide { 21. } else { 17. }))
                    .color(accent),
            );
            if wide && selected.is_some() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    modes(ui, &mut st.campaign_mode, 340., true);
                });
            }
            response.clicked()
        })
        .inner;
    if !wide && selected.is_some() {
        ui.horizontal(|ui| modes(ui, &mut st.campaign_mode, width, false));
    }
    ui.add_space(th.sp.sm);
    back
}

pub(super) fn show(
    ui: &mut Ui,
    st: &mut StartUi,
    blocked: Option<&str>,
    max_h: f32,
    online: impl FnOnce(&mut Ui, &mut StartUi, Scenario) -> Option<GameCmd>,
) -> Option<GameCmd> {
    let Some(selection) = st.battle else {
        if let Some(episode) = st.trilogy_episode {
            trilogy::gallery(ui, st, episode, max_h);
        } else {
            gallery(ui, st, max_h);
        }
        return None;
    };
    let battle = &selection.details();
    let th = theme::of(ui);
    let texture = match selection {
        Selection::Classic(i) => st.artwork.as_ref().and_then(|a| a.cover(i)).cloned(),
        Selection::Trilogy(_) => None,
    };
    let width = ui.available_width();
    let height = ui.ctx().content_rect().height();
    let trilogy = matches!(selection, Selection::Trilogy(_));
    let stacked = width < if trilogy { 650. } else { 500. };
    let solo = st.campaign_mode == Mode::Solo;
    let compact = !solo || height < if stacked { 820. } else { 580. };
    let briefing = |ui: &mut Ui| {
        ui.label(
            RichText::new(if solo {
                battle.objective
            } else {
                t::scenario_name(battle.scenario)
            })
            .font(th.font_strong(21.))
            .color(th.col.text),
        );
        if height >= 360. || !solo {
            ui.label(
                RichText::new(if solo { battle.lead } else { battle.roles })
                    .font(th.body_strong())
                    .color(battle.accent),
            );
        }
        if let Selection::Trilogy(mission) = selection {
            trilogy::lineups(ui, mission, solo);
        }
        let rules = |ui: &mut Ui| {
            for line in t::campaign_rules(battle.scenario).lines() {
                ui.label(RichText::new(line).font(th.body()).color(th.col.text_muted));
            }
        };
        if compact {
            w::section(
                ui,
                ui.id().with("mission_rules"),
                if solo || trilogy {
                    "Mission rules"
                } else {
                    "Attacker objectives"
                },
                false,
                rules,
            );
        } else {
            ui.add_space(th.sp.xs);
            rules(ui);
            ui.add_space(th.sp.sm);
            w::divider_h(ui);
            ui.add_space(th.sp.xs);
        }
        if !solo {
            return online(ui, st, battle.scenario);
        }
        let save = save(battle.scenario, &st.history);
        difficulty(ui, &mut st.campaign_level, save.is_some());
        ui.add_space(th.sp.sm);
        let width = ui.available_width();
        if let Some((round, row)) = save {
            if row.mirror_match {
                w::muted(
                    ui,
                    "Continue keeps the identical squads from your save. Choose New mission for Rebels vs Empire.",
                );
            }
            let resume = format!("Continue · Round {round}");
            if big_button(ui, Kind::Secondary, &resume, width, blocked)
                .on_hover_text(&row.line)
                .clicked()
                && blocked.is_none()
            {
                return Some(GameCmd::Host {
                    load: Some(row.path.clone()),
                });
            }
        }
        let launch = if save.is_some() {
            "New mission"
        } else {
            "Start mission"
        };
        (big_button(ui, Kind::Primary, launch, width, blocked).clicked() && blocked.is_none())
            .then(|| GameCmd::Solo(Config::campaign(st.campaign_level, battle.scenario)))
    };

    if let Selection::Trilogy(mission) = selection {
        if stacked {
            trilogy::trilogy_chart(ui, mission, 0);
            ui.add_space(th.sp.xs);
            return briefing(ui);
        }
        return ui
            .horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = th.sp.lg;
                let poster = width * 0.39;
                ui.vertical(|ui| {
                    ui.set_width(poster);
                    trilogy::poster(ui, mission);
                });
                ui.vertical(|ui| {
                    ui.set_width(width - poster - th.sp.lg);
                    briefing(ui)
                })
                .inner
            })
            .inner;
    }
    if stacked {
        let height = (height * 0.19).clamp(96., 168.);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        cover(ui, rect, texture.as_ref(), battle, None);
        ui.add_space(th.sp.xs);
        return briefing(ui);
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = th.sp.lg;
        let poster = (width * 0.38).min(width - th.sp.lg - 320.);
        let (mut rect, _) = ui.allocate_exact_size(vec2(poster, 0.), Sense::hover());
        let details = ui.vertical(|ui| {
            ui.set_width(width - poster - th.sp.lg);
            briefing(ui)
        });
        rect.max.y = details.response.rect.bottom();
        cover(ui, rect, texture.as_ref(), battle, None);
        details.inner
    })
    .inner
}

fn difficulty(ui: &mut Ui, level: &mut Level, has_save: bool) {
    let caption = if has_save {
        "Bot difficulty for new mission"
    } else {
        "Bot difficulty"
    };
    w::caption(ui, caption);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let cols = if ui.available_width() < 318. { 3. } else { 5. };
        let width = (ui.available_width() + 4.) / cols - 4.5;
        for l in LEVELS {
            if ui
                .add(
                    button(Kind::Secondary, &format!("{l:?}"))
                        .small()
                        .min_width(width)
                        .selected(*level == l),
                )
                .clicked()
            {
                *level = l;
            }
        }
    });
}

fn gallery(ui: &mut Ui, st: &mut StartUi, max_h: f32) {
    let th = theme::of(ui);
    let width = ui.available_width();
    let stacked = width < 500. || (width < 700. && max_h > width);
    let gap = if stacked { 8. } else { 14. };
    let rows = if stacked { 6. } else { 2. };
    let label_h = 25.;
    let height = ((max_h - 2. * label_h - rows * gap) / rows).clamp(
        if stacked { 100. } else { 145. },
        if stacked { 156. } else { width * 0.34 },
    );
    let row_height = if stacked {
        3. * height + 2. * gap
    } else {
        height
    };
    let (area, _) = ui.allocate_exact_size(
        vec2(width, 2. * (label_h + row_height) + gap),
        Sense::hover(),
    );
    let row = |label: &str, top: f32| {
        let start = area.min + vec2(0., top);
        let text = ui.painter().text(
            start,
            Align2::LEFT_TOP,
            label,
            th.small_strong(),
            th.col.text_muted,
        );
        ui.painter().hline(
            text.right() + 12. ..=area.right(),
            text.center().y,
            (1., th.col.raised),
        );
        std::array::from_fn::<_, 3, _>(|index| {
            let w = if stacked {
                width
            } else {
                (width - 2. * gap) / 3.
            };
            let stride = if stacked {
                vec2(0., height + gap)
            } else {
                vec2(w + gap, 0.)
            };
            Rect::from_min_size(
                start + vec2(0., label_h) + stride * index as f32,
                vec2(w, height),
            )
        })
    };
    let classic = row("CLASSICS", 0.);
    let films = row("ORIGINAL TRILOGY", label_h + row_height + gap);
    for (index, rect) in classic.into_iter().enumerate() {
        let battle = &BATTLES[index];
        let (clicked, hot) = card(ui, rect, t::scenario_name(battle.scenario));
        let texture = st.artwork.as_ref().and_then(|a| a.cover(index));
        cover(ui, rect, texture, battle, Some(hot));
        if let Some((round, _)) = save(battle.scenario, &st.history) {
            badge(ui, rect, &format!("Solo · Round {round}"), battle.accent);
        }
        if clicked {
            st.battle = Some(Selection::Classic(index));
            st.campaign_mode = Mode::Solo;
        }
    }
    for (index, rect) in films.into_iter().enumerate() {
        let (clicked, hot) = card(ui, rect, trilogy::EPISODES[index].1);
        episode_cover(ui, st, rect, index, Some(hot));
        if clicked {
            st.trilogy_episode = Some(index);
        }
    }
}

fn card(ui: &Ui, rect: Rect, title: &str) -> (bool, f32) {
    let id = ui.id().with(("campaign", title));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    let hot = anim::open(
        ui.ctx(),
        id.with("hover"),
        response.hovered() || response.has_focus(),
    );
    (response.clicked(), hot)
}

fn badge(ui: &Ui, rect: Rect, text: &str, ink: Color32) {
    let p = ui.painter();
    let th = theme::of(ui);
    let label = p.layout_no_wrap(text.into(), th.small_strong(), ink);
    let badge = Rect::from_min_size(rect.min + vec2(10., 10.), label.size() + vec2(18., 10.));
    p.rect_filled(badge, 4., th.col.sunken);
    p.rect_stroke(badge, 4., (1., ink.gamma_multiply(0.6)), StrokeKind::Inside);
    p.galley(badge.min + vec2(9., 5.), label, ink);
}

pub(super) fn episode_cover(ui: &Ui, st: &StartUi, rect: Rect, episode: usize, hover: Option<f32>) {
    let (roman, film, accent) = trilogy::EPISODES[episode];
    let texture = st.artwork.as_ref().and_then(|a| a.episode(episode));
    let pad = frame(ui, rect, texture, accent, hover);
    let th = theme::of(ui);
    let p = ui.painter();
    let left = rect.left() + pad;
    let bottom = rect.bottom() - 12.;
    let compact = rect.height() < 140.;
    let y = bottom - if compact { 0. } else { 22. };
    let mut font = th.font_strong(if compact { 19. } else { 23. });
    let title_width = p
        .layout_no_wrap(film.into(), font.clone(), Color32::WHITE)
        .size()
        .x;
    font.size *= ((rect.width() - 2. * pad - if compact { 18. } else { 0. }) / title_width).min(1.);
    p.text(
        pos2(left, y - font.size * 1.22),
        Align2::LEFT_BOTTOM,
        format!("EPISODE {roman}"),
        th.small_strong(),
        accent,
    );
    p.text(
        pos2(left, y),
        Align2::LEFT_BOTTOM,
        film,
        font,
        Color32::WHITE,
    );
    if !compact {
        p.text(
            pos2(left, bottom),
            Align2::LEFT_BOTTOM,
            format!("{} missions", trilogy::MISSIONS),
            th.body(),
            th.col.text_muted,
        );
    }
    badge(ui, rect, "AI Made", Color32::from_rgb(255, 195, 91));
}

fn cover(
    ui: &Ui,
    rect: Rect,
    texture: Option<&TextureHandle>,
    battle: &Battle,
    hover: Option<f32>,
) {
    let p = ui.painter();
    let th = theme::of(ui);
    let accent = battle.accent;
    let pad = frame(ui, rect, texture, accent, hover);
    let title = t::scenario_name(battle.scenario).to_uppercase();
    let (caption, name) = title.rsplit_once(' ').unwrap_or(("", &title));
    let left = rect.left() + pad;
    let bottom = rect.bottom() - 12.;
    let size = ((rect.width() - 2. * pad) / 7.)
        .min(35.)
        .min(rect.height() * 0.23);
    let details = rect.width() >= 220. && rect.height() >= 140.;
    let y = if details { bottom - 21. } else { bottom };
    if details {
        p.text(
            pos2(left, bottom),
            Align2::LEFT_BOTTOM,
            battle.sides,
            th.body(),
            th.col.text_muted,
        );
    }
    p.text(
        pos2(left, y - size * 1.18),
        Align2::LEFT_BOTTOM,
        caption,
        th.small_strong(),
        accent,
    );
    p.text(
        pos2(left, y),
        Align2::LEFT_BOTTOM,
        name,
        th.font_strong(size),
        Color32::WHITE,
    );
}

fn frame(
    ui: &Ui,
    rect: Rect,
    texture: Option<&TextureHandle>,
    accent: Color32,
    hover: Option<f32>,
) -> f32 {
    let p = ui.painter();
    let th = theme::of(ui);
    let hot = hover.unwrap_or_default();
    p.rect_filled(rect, 0., th.col.raised);
    if let Some(texture) = texture {
        let size = texture.size_vec2();
        let scale = (rect.size() / size).max_elem() * (1. + 0.045 * hot);
        let fraction = rect.size() / (size * scale);
        // The episode illustrations place the lead ship right of center.
        // Keep its nose in view on the tall poster beside the mission list.
        let anchor = if size.x > size.y {
            vec2(if hover.is_some() { 0.62 } else { 0.8 }, 0.23)
        } else {
            vec2(0.5, 0.33)
        };
        let crop = (egui::Vec2::splat(1.) - fraction) * anchor;
        let uv = Rect::from_min_size(crop.to_pos2(), fraction);
        p.image(texture.id(), rect, uv, Color32::WHITE);
    }
    let mut shade = egui::Mesh::default();
    let top = (rect.bottom() - 180.).max(rect.top());
    for (y, alpha) in [(top, 0), (rect.bottom() - 68., 200), (rect.bottom(), 255)] {
        for x in [rect.left(), rect.right()] {
            shade.colored_vertex(
                pos2(x, y),
                Color32::from_rgba_unmultiplied(5, 12, 24, alpha),
            );
        }
    }
    for k in [0, 2] {
        shade.add_triangle(k, k + 1, k + 2);
        shade.add_triangle(k + 1, k + 2, k + 3);
    }
    p.add(shade);
    let pad = (rect.width() * 0.06).clamp(10., 20.);
    let bottom = rect.bottom() - 12.;
    if hover.is_some() {
        p.rect_stroke(
            rect,
            0.,
            (1. + hot, accent.gamma_multiply(0.35 + hot * 0.65)),
            StrokeKind::Inside,
        );
        let arrow = pos2(rect.right() - pad - 6., bottom - 8.);
        w::paint_glyph(
            p,
            Rect::from_center_size(arrow, vec2(18., 18.)),
            Glyph::ChevronRight,
            accent,
        );
    }
    p.hline(rect.x_range(), rect.bottom() - 1., (2. + hot, accent));
    pad
}
