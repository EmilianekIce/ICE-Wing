//! Broadcast graphics. All values refer to the public playback cursor.
use bevy::prelude::*;
use bevy_egui::{
    EguiContexts,
    egui::{self, Align2, Color32 as C, Painter, Pos2, Rect as R, Stroke, StrokeKind, pos2, vec2},
};
use icewing_core::{geometry::ObjectId, rules::mission, state::DieFace};
use std::collections::BTreeMap;

use super::{
    Director, Lens, ObserverCamera,
    public::{Frame, Kind},
    roster,
};
use crate::{
    game::dice_stats::Totals,
    pack::Pack,
    table::Ship,
    text,
    ui2::{
        anim::{self, UiClock},
        icons::{Sym, SymbolFont},
        theme,
        topbar::luck,
        widgets::{paint_sym, panel_at},
    },
};

const INK: C = C::from_rgb(9, 15, 25);
const PANEL: C = C::from_rgb(15, 24, 38);
const LINE: C = C::from_rgb(42, 59, 80);
const WHITE: C = C::from_rgb(244, 248, 255);
const SOFT: C = C::from_rgb(161, 182, 206);
const GOLD: C = C::from_rgb(255, 187, 78);
const RED: C = C::from_rgb(255, 121, 101);
const BLUE: C = C::from_rgb(98, 197, 255);
const MINT: C = C::from_rgb(110, 235, 187);

/// The entire playable area stays unobstructed. All information fits outside it.
pub(super) fn bounds(w: f32, h: f32, clean: bool) -> Rect {
    let edge = if clean {
        w.min(h)
    } else {
        (h * 0.794).min(w * 0.558)
    };
    let y = if clean { h * 0.5 } else { h * 0.472 };
    Rect::from_center_size(Vec2::new(w * 0.5, y), Vec2::splat(edge))
}

// When viewing local replay statistics, the dice trays give way to a full-width
// score and statistics strip. Keep the mat square and entirely above it.
const STACK_BELOW: f32 = 520.;
fn stats_height(partial: bool) -> f32 {
    if partial { 184. } else { 162. }
}

pub(super) fn stats_bounds(w: f32, h: f32, scale: f32, partial: bool) -> Rect {
    let mat = bounds(w, h, false);
    let stacked = w < STACK_BELOW * scale;
    let strip = (stats_height(partial) + if stacked { 72. } else { 0. }) * scale;
    let edge = mat.width().min(h - mat.min.y - strip.min(h * 0.5));
    Rect::from_center_size(
        Vec2::new(w * 0.5, mat.min.y + edge * 0.5),
        Vec2::splat(edge),
    )
}

fn fit(p: &Painter, r: R, text: &str, mut size: f32, color: C) {
    if r.width() < 1. || size < 1. {
        return;
    }
    let th = theme::get();
    let mut line = p.layout_no_wrap(text.into(), th.font_strong(size), color);
    if line.size().x > r.width() {
        size = (size * r.width() / line.size().x).max(size * 0.65);
        line = p.layout_no_wrap(text.into(), th.font_strong(size), color);
    }
    if line.size().x > r.width() {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.into(), th.font_strong(size), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
        line = p.layout_job(job);
    }
    p.galley(r.center() - line.size() * 0.5, line, color);
}

fn band(r: R, from: f32, to: f32) -> R {
    let x = |t| r.left() + r.width() * t;
    R::from_min_max(pos2(x(from), r.top()), pos2(x(to), r.bottom()))
}

fn header(p: &Painter, r: R, f: &Frame, view: &Director) {
    let u = (r.height() / 78.).min(r.width() / 855.);
    p.rect_filled(r, 0., PANEL);
    p.hline(r.x_range(), r.bottom() - 1., Stroke::new(1., LINE));
    let live = if view.paused {
        "PAUSED"
    } else if view.catching_up || view.replay {
        "REPLAY"
    } else if f.result.is_some() {
        "FINAL"
    } else {
        "LIVE"
    };
    let accent = if live == "LIVE" { MINT } else { GOLD };
    let mut status = band(r, 0.015, 0.151);
    if view.live_only {
        fit(
            p,
            status.translate(vec2(0., 12. * u)),
            "Tab · Camera",
            13. * u,
            SOFT,
        );
        status = status.translate(vec2(0., -10. * u));
    }
    let dot = pos2(status.left() + 10. * u, status.center().y);
    let pulse = (p.ctx().input(|i| i.time) as f32 * 3.4).sin();
    p.circle_filled(dot, (8.5 + pulse) * u, accent.gamma_multiply(0.13));
    p.circle_filled(dot, 4.4 * u, accent);
    fit(p, band(status, 0.20, 1.), live, 17. * u, accent);
    let round = band(r, 0.17, 0.35);
    let campaign = f.state.mission.scenario.is_campaign();
    let limit = if campaign {
        mission::campaign::LAST_ROUND
    } else {
        mission::LAST_ROUND
    };
    fit(
        p,
        round.translate(vec2(0., -5. * u)),
        &format!("ROUND  {} / {limit}", f.state.round),
        18. * u,
        WHITE,
    );
    for n in 0..limit {
        let q = band(
            round,
            n as f32 / f32::from(limit),
            (n + 1) as f32 / f32::from(limit),
        );
        p.rect_filled(
            R::from_center_size(
                q.center() + vec2(0., 15. * u),
                vec2((q.width() - 2. * u).max(1.), 3. * u),
            ),
            1.,
            if n < f.state.round { GOLD } else { LINE },
        );
    }
    // Never mix the current wall clock with historical frames or saved games.
    let (phase_start, scenario_start) =
        if let Some(clock) = view.clock.filter(|_| live == "LIVE" && !campaign) {
            let area = band(r, 0.37, 0.49);
            let color = clock.color(WHITE, GOLD, RED);
            fit(
                p,
                area.translate(vec2(0., -12. * u)),
                clock.caption(),
                13. * u,
                color,
            );
            fit(
                p,
                area.translate(vec2(0., 10. * u)),
                &clock.digits(),
                21. * u,
                color,
            );
            (0.50, 0.71)
        } else {
            (0.36, 0.62)
        };
    fit(
        p,
        band(r, phase_start + 0.01, scenario_start - 0.01),
        &text::phase_name(f.state.phase).to_uppercase(),
        21. * u,
        GOLD,
    );
    let mission = band(r, scenario_start + 0.015, 0.985);
    fit(
        p,
        mission.translate(vec2(0., -12. * u)),
        "SCENARIO",
        13. * u,
        SOFT,
    );
    fit(
        p,
        mission.translate(vec2(0., 10. * u)),
        text::scenario_name(f.state.mission.scenario),
        18. * u,
        WHITE,
    );
    let clock_divider = (phase_start > 0.36).then_some(phase_start);
    for x in [0.157, 0.36, scenario_start]
        .into_iter()
        .chain(clock_divider)
    {
        let at = r.left() + x * r.width();
        p.vline(
            at,
            (r.center().y - 16. * u)..=(r.center().y + 16. * u),
            Stroke::new(1., LINE),
        );
    }
}

fn dice(
    p: &Painter,
    r: R,
    faces: &[DieFace],
    attack: bool,
    u: f32,
    active: bool,
    age: Option<f32>,
) {
    let color = if attack { RED } else { MINT };
    let name = match (attack, active) {
        (true, true) => "ATTACK",
        (false, true) => "DEFENSE",
        (true, false) => "LAST ATTACK",
        (false, false) => "LAST DEFENSE",
    };
    let title = if faces.is_empty() {
        name.into()
    } else {
        format!("{name}    ×{}", faces.len())
    };
    fit(p, r.translate(vec2(0., -30. * u)), &title, 15.5 * u, color);
    if faces.is_empty() {
        fit(p, r.translate(vec2(0., 10. * u)), "—", 24. * u, SOFT);
        return;
    }
    let stride = (r.width() / faces.len() as f32).min(42. * u);
    let origin = r.center() - vec2(stride * (faces.len() as f32 - 1.) * 0.5, -11. * u);
    for (i, &face) in faces.iter().enumerate() {
        let t = (age.unwrap_or(2.) / (0.54 + 0.045 * (i % 5) as f32)).clamp(0., 1.);
        let bounce = (t * 10.).sin().abs() * (1. - t);
        let center = origin + vec2(stride * i as f32, -stride * 0.42 * bounce);
        if t < 1. {
            let angle = (1. - t) * (8. + i as f32);
            let rotate = egui::emath::Rot2::from_angle(angle);
            let points = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
                .map(|(x, y)| center + rotate * vec2(x, y) * stride * 0.36);
            p.add(egui::Shape::convex_polygon(
                points.to_vec(),
                color.gamma_multiply(0.55),
                Stroke::new(1.5, color),
            ));
            p.circle_filled(
                center + rotate * vec2(0., -stride * 0.15),
                stride * 0.075,
                INK,
            );
            continue;
        }
        let die = R::from_center_size(center, vec2(stride * 0.91, stride * 0.91));
        p.rect(
            die,
            5.,
            color.gamma_multiply(0.12),
            Stroke::new(1., color.gamma_multiply(0.4)),
            StrokeKind::Inside,
        );
        let sym = match face {
            DieFace::Hit => Sym::Hit,
            DieFace::Crit => Sym::Crit,
            DieFace::Focus => Sym::Focus,
            DieFace::Evade => Sym::Evade,
            DieFace::Blank => {
                p.circle_stroke(center, stride * 0.22, Stroke::new(1.7 * u, color));
                continue;
            }
        };
        paint_sym(p, die.shrink(stride * 0.115), sym, color);
    }
}

fn caption(kind: Kind) -> &'static str {
    match kind {
        Kind::Move => "MANEUVER",
        Kind::Action => "ACTION",
        Kind::Damage => "DAMAGE",
        Kind::Attack => "ATTACK",
        Kind::Ability => "ABILITY",
        Kind::Phase => "PHASE",
        Kind::Score => "SCORING",
        Kind::Roll => "DICE",
        Kind::Setup => "SETUP",
        Kind::Undo => "UNDO",
    }
}

pub(super) fn move_color(cue: &super::public::Cue) -> C {
    use icewing_core::squad::Difficulty;
    match cue.difficulty {
        Some(Difficulty::Blue) => BLUE,
        Some(Difficulty::Red) => RED,
        Some(Difficulty::Purple) => C::from_rgb(206, 149, 255),
        _ => WHITE,
    }
}

fn action_symbol(action: icewing_core::state::ActionKind) -> Option<Sym> {
    use icewing_core::state::ActionKind as A;
    Some(match action {
        A::Focus => Sym::Focus,
        A::Evade => Sym::Evade,
        A::Calculate => Sym::Calculate,
        A::Lock => Sym::Lock,
        A::Jam => Sym::Jam,
        A::Reinforce => Sym::Reinforce,
        A::Cloak => Sym::Cloak,
        A::Reload => Sym::Reload,
        A::Coordinate => Sym::Coordinate,
        A::BarrelRoll => Sym::BarrelRoll,
        A::Boost => Sym::Boost,
        A::Slam => Sym::Slam,
        A::RotateArc => Sym::RotateArc,
        A::Card { .. } | A::Tow | A::Scramble | A::Transmit => return None,
    })
}

fn lower(p: &Painter, r: R, f: &Frame, d: &Director) {
    let mut u = (r.width() / 855.).min(r.height() / 134.);
    p.rect_filled(r, 0., PANEL);
    p.hline(r.x_range(), r.top(), Stroke::new(1., LINE));
    let combat = f.attack.as_ref();
    let card = if let Some(totals) = d.visible_stats() {
        let card = score_and_stats(p, r, f, totals);
        u = (card.height() / 134.).min(1.3);
        card
    } else {
        dice(
            p,
            band(r, 0.013, 0.232),
            &f.dice[0],
            true,
            u,
            combat.is_some(),
            d.roll_age[0],
        );
        dice(
            p,
            band(r, 0.768, 0.987),
            &f.dice[1],
            false,
            u,
            combat.is_some(),
            d.roll_age[1],
        );
        band(r, 0.245, 0.755)
    };
    p.rect_filled(card, 0., INK);
    let cue = d.previous.as_ref();
    let tone = if f.result.is_some() {
        GOLD
    } else {
        cue.and_then(|c| c.actor)
            .and_then(|id| f.roster.get(&id))
            .map_or(GOLD, |s| [RED, BLUE][s.owner.index() as usize])
    };
    p.hline(card.x_range(), card.top() + 1., Stroke::new(2.5 * u, tone));
    let slide = if anim::clock(p.ctx()).instant() {
        0.
    } else {
        (1. - d.cue_age * 4.5).clamp(0., 1.).powi(3) * 10. * u
    };
    let content = card.shrink(10. * u).translate(vec2(0., slide));
    let name = |id: ObjectId| {
        f.roster
            .get(&id)
            .map_or_else(|| format!("#{id}"), |s| s.name.clone())
    };
    let (tag, head, detail) = if let Some(result) = &f.result
        && f.state.mission.scenario.is_strike()
    {
        (
            text::scenario_name(f.state.mission.scenario).to_uppercase(),
            result.clone(),
            text::campaign_outcome(f.state.mission.scenario, f.campaign.won).into(),
        )
    } else if let Some(result) = &f.result {
        (
            "FINAL SCORE".to_string(),
            result.clone(),
            format!(
                "{}   –   {}",
                f.state.players[0].score, f.state.players[1].score
            ),
        )
    } else if let Some(a) = combat {
        let weapon = a.weapon.replacen("primary (", "Primary (", 1);
        let detail = if let Some(c) = cue.filter(|c| {
            matches!(c.kind, Kind::Ability | Kind::Action | Kind::Damage) && d.cue_age < 3.
        }) {
            format!("{} · {}", weapon, c.detail)
        } else {
            weapon
        };
        (
            format!("RANGE {}    /    {}", a.range, a.step.to_uppercase()),
            format!("{}  →  {}", name(a.attacker), name(a.defender)),
            detail,
        )
    } else if let Some(c) = cue {
        (caption(c.kind).into(), c.title.clone(), c.detail.clone())
    } else {
        (
            "ICE-WING".into(),
            text::phase_name(f.state.phase).to_string(),
            text::scenario_name(f.state.mission.scenario).into(),
        )
    };
    let icon = cue
        .filter(|_| combat.is_none() && f.result.is_none())
        .and_then(|c| {
            if let Some(m) = c.maneuver {
                Some((Sym::maneuver(&m), move_color(c)))
            } else {
                Some((action_symbol(c.action?)?, MINT))
            }
        });
    let content = if let Some((symbol, color)) = icon {
        let icon = band(content, 0., 0.17);
        paint_sym(
            p,
            R::from_center_size(icon.center(), vec2(40., 40.) * u),
            symbol,
            color,
        );
        band(content, 0.17, 1.)
    } else {
        content
    };
    fit(
        p,
        content.translate(vec2(0., -33. * u)),
        &tag,
        16. * u,
        tone,
    );
    fit(p, content, &head, 25. * u, WHITE);
    fit(
        p,
        content.translate(vec2(0., 32. * u)),
        &detail,
        18.5 * u,
        SOFT,
    );
}

/// Draw the same panel as at the table and return the area left for the score.
fn score_and_stats(p: &Painter, r: R, f: &Frame, totals: &Totals) -> R {
    let mut card = R::from_center_size(r.center(), vec2(r.width().min(840.), r.height()));
    let mut stats = card;
    if card.width() < STACK_BELOW {
        card.set_height(72_f32.min(r.height() * 0.35));
        stats.min.y = card.bottom();
    } else {
        stats.min.x = card.right() - (card.width() * 0.55).clamp(350., 420.);
        card.max.x = stats.left();
    }
    let size = stats.size().min(vec2(420., stats_height(totals.partial)));
    let area = R::from_center_size(stats.center(), size);
    panel_at(
        p.ctx(),
        egui::Id::new("replay-dice-stats"),
        area,
        egui::Frame::new().fill(PANEL).inner_margin(8),
        |ui| {
            let names = f.names.each_ref().map(String::as_str);
            egui::ScrollArea::both().show(ui, |ui| {
                ui.set_width((area.width() - 16.).max(330.));
                luck::panel(ui, totals, names);
            });
        },
    );
    card
}

struct Tracked {
    point: Pos2,
    half: f32,
    color: C,
}
fn board(
    p: &Painter,
    view: &Director,
    lens: &mut Lens,
    project: impl Fn(Vec3) -> Option<Pos2>,
    ships: &Query<(&Ship, &GlobalTransform)>,
) -> Option<ObjectId> {
    let packet = view.shown.as_ref()?;
    let f = &packet.frame;
    let r = p.clip_rect();
    let u = r.width() / 850.;
    let mut tracked = BTreeMap::new();
    for (ship, tr) in ships.iter() {
        let Some(id) = ship.game else { continue };
        let Some(s) = f.state.ship(id) else { continue };
        let pos = tr.translation();
        if let (Some(point), Some(edge)) =
            (project(pos), project(pos + Vec3::X * ship.base_mm * 0.5))
        {
            tracked.insert(
                id,
                Tracked {
                    point,
                    half: point.distance(edge),
                    color: [RED, BLUE][s.owner.index() as usize],
                },
            );
        }
    }
    if let Some(a) = &f.attack
        && let (Some(left), Some(right)) = (tracked.get(&a.attacker), tracked.get(&a.defender))
    {
        let dir = (right.point - left.point).normalized();
        let start = left.point + dir * left.half;
        let end = right.point - dir * right.half;
        if (end - start).dot(dir) > 6. * u {
            p.line_segment([start, end], Stroke::new(7. * u, GOLD.gamma_multiply(0.2)));
            p.line_segment([start, end], Stroke::new(2.2 * u, GOLD));
            let pos = if anim::clock(p.ctx()).instant() {
                0.65
            } else {
                (anim::now(p.ctx()) as f32 * 0.85).fract()
            };
            let at = start + (end - start) * pos;
            p.circle_filled(at, 3.8 * u, WHITE);
            p.add(egui::Shape::convex_polygon(
                vec![
                    end,
                    end - dir * 13. * u + dir.rot90() * 6. * u,
                    end - dir * 13. * u - dir.rot90() * 6. * u,
                ],
                GOLD,
                Stroke::NONE,
            ));
        }
    } else if view.cue_age < 3.6 {
        for a in &packet.anims {
            let path: Vec<_> = a
                .samples
                .iter()
                .filter_map(|s| project(Vec3::new(s.x as f32 / 1000., 0., -s.y as f32 / 1000.)))
                .collect();
            if path.len() > 1 {
                let alpha = ((3.6 - view.cue_age) * 1.5).clamp(0., 1.);
                p.add(egui::Shape::line(
                    path,
                    Stroke::new(2.6 * u, GOLD.gamma_multiply(alpha)),
                ));
            }
        }
    }
    for i in 0..f.state.mission.satellites().len() {
        let Some(owner) = f.state.mission.control(i) else {
            continue;
        };
        let Some(pos) = f.state.mission.objective_pose(i) else {
            continue;
        };
        if let Some(center) = project(Vec3::new(pos.x as f32 / 1000., 0., -pos.y as f32 / 1000.)) {
            let team = usize::from(owner.index());
            let color = [RED, BLUE][team];
            let radius = 19. * u * lens.zoom;
            p.circle_stroke(center, radius, Stroke::new(3. * u, color));
            let badge = center + vec2(0., -radius - 10. * u);
            p.rect_filled(R::from_center_size(badge, vec2(90., 19.) * u), 3., INK);
            fit(
                p,
                R::from_center_size(badge, vec2(86., 18.) * u),
                &f.names[team],
                14. * u,
                color,
            );
        }
    }
    let on_board = f
        .state
        .mission
        .satellites()
        .iter()
        .enumerate()
        .filter_map(|(i, _)| f.state.mission.objective_pose(i))
        .chain(f.state.obstacles.tokens.iter().filter_map(|o| o.pose))
        .chain(f.state.devices.tokens.iter().map(|d| d.pose));
    let blocked: Vec<_> = on_board
        .filter_map(|pos| project(Vec3::new(pos.x as f32 / 1000., 0., -pos.y as f32 / 1000.)))
        .map(|v| R::from_center_size(v, vec2(26., 26.) * u * lens.zoom))
        .collect();
    let hovered = p.ctx().pointer_hover_pos();
    let mut clicked = None;
    let mut labels = Vec::new();
    for (&id, s) in &tracked {
        let active = f
            .attack
            .as_ref()
            .is_some_and(|a| [a.attacker, a.defender].contains(&id))
            || view
                .previous
                .as_ref()
                .is_some_and(|c| c.actor == Some(id) && view.cue_age < 4.)
            || lens.focus == Some(id);
        let over =
            hovered.is_some_and(|q| r.contains(q) && q.distance(s.point) < s.half.max(12. * u));
        if over && p.ctx().input(|i| i.pointer.primary_clicked()) {
            clicked = Some(id);
        }
        if active || over {
            let rad = s.half * 1.38 + 4. * u;
            p.circle_stroke(
                s.point,
                rad,
                Stroke::new(6. * u, s.color.gamma_multiply(0.22)),
            );
            p.circle_stroke(
                s.point,
                rad,
                Stroke::new(1.8 * u, if over { GOLD } else { s.color }),
            );
        }
        if view.labels_off || !r.contains(s.point) {
            continue;
        }
        let ship = &f.roster[&id];
        let font_size = if active || over { 17.2 * u } else { 15.6 * u };
        let text_width = p
            .layout_no_wrap(
                ship.name.clone(),
                theme::get().font_strong(font_size),
                s.color,
            )
            .size()
            .x;
        let width = (text_width + 18. * u).clamp(72. * u, 194. * u);
        let size = vec2(width, 24. * u);
        let offset = s.half * 1.28 + size.y * 0.75;
        let center = pos2(
            s.point
                .x
                .clamp(r.left() + width / 2., r.right() - width / 2.),
            s.point.y,
        );
        let sign = if f.attack.as_ref().is_some_and(|a| {
            let other = if a.attacker == id {
                a.defender
            } else if a.defender == id {
                a.attacker
            } else {
                return false;
            };
            tracked.get(&other).is_some_and(|o| o.point.y > s.point.y)
        }) {
            -1.
        } else {
            1.
        };
        let valid = |label: &R| {
            r.contains_rect(*label)
                && labels.iter().all(|other| !label.intersects(*other))
                && blocked.iter().all(|other| !label.intersects(*other))
                && tracked
                    .values()
                    .all(|o| !label.intersects(R::from_center_size(o.point, vec2(2., 2.) * o.half)))
        };
        let Some(label) = [offset, -offset, offset + size.y, -offset - size.y]
            .into_iter()
            .map(|y| R::from_center_size(center + vec2(0., sign * y), size))
            .find(valid)
        else {
            continue;
        };
        labels.push(label);
        p.rect(
            label,
            4.,
            C::from_rgba_unmultiplied(5, 11, 19, 227),
            Stroke::new(1., s.color.gamma_multiply(0.65)),
            StrokeKind::Inside,
        );
        fit(
            p,
            label.shrink2(vec2(4. * u, 0.)),
            &ship.name,
            font_size,
            s.color,
        );
    }
    clicked
}

fn control_overlay(ctx: &egui::Context, v: &mut Director, lens: &mut Lens) {
    let r = ctx.content_rect();
    egui::Window::new("Director")
        .id(egui::Id::new("observer-director"))
        .resizable(false)
        .collapsible(false)
        .anchor(Align2::CENTER_CENTER, vec2(0., 0.))
        .show(ctx, |ui| {
            ui.set_width((r.width() - 64.).clamp(180., 420.));
            ui.label(if v.live_only {
                "Tab shows or hides camera controls."
            } else {
                "Tab hides this panel before capture."
            });
            ui.separator();
            if !v.live_only {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(if v.paused { "Play" } else { "Pause" }).clicked() {
                        if v.paused {
                            v.play();
                        } else {
                            v.seek(v.cursor);
                        }
                    }
                    if ui.button("Replay last plays").clicked() {
                        v.recent();
                    }
                    if ui
                        .button(if v.replay { "Final frame" } else { "Go live" })
                        .clicked()
                    {
                        v.live();
                    }
                });
                let mut cursor = v.cursor;
                if ui
                    .add(egui::Slider::new(&mut cursor, 0..=v.last()).text("Event"))
                    .changed()
                {
                    v.seek(cursor);
                }
                if v.replay {
                    ui.checkbox(&mut v.show_stats, "S   Show dice luck throughout replay");
                }
            }
            if ui
                .checkbox(&mut v.auto, "A   Follow active ships")
                .changed()
            {
                v.focus_frame = true;
                if !v.auto {
                    lens.reset();
                }
            }
            ui.checkbox(&mut lens.flipped, "F   Reverse the table");
            ui.checkbox(&mut v.labels_off, "H   Hide pilot labels");
            ui.checkbox(&mut v.clean, "O   Table only");
            ui.label("Click a ship to follow   ·   Esc resets the camera");
            if v.live_only {
                ui.label("− / +   Zoom");
            } else {
                ui.label("←  →  Step     R  Replay     End  Live     Space  Pause");
                ui.label("1 / 2 / 3   Playback speed      − / +   Zoom");
            }
            if ui.button("Hide controls").clicked() {
                v.controls = false;
            }
        });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    mut contexts: EguiContexts,
    mut view: ResMut<Director>,
    mut lens: ResMut<Lens>,
    camera: Single<(&Camera, &GlobalTransform), With<ObserverCamera>>,
    ships: Query<(&Ship, &GlobalTransform)>,
    font: Res<SymbolFont>,
    pack: Res<Pack>,
    clock: Res<UiClock>,
    mut installed: Local<bool>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    // Po ograniczeniu bufora 3D okno obserwatora może mieć np. 504 px
    // wysokości przy DPR=2. Zachowaj miejsce na cały panel sterowania.
    #[cfg(target_arch = "wasm32")]
    if let Some(size) = camera.0.physical_target_size() {
        let native = ctx.native_pixels_per_point().unwrap_or(1.);
        let zoom = (size.y as f32 / 640. / native).clamp(0.1, 1.);
        if (ctx.zoom_factor() - zoom).abs() > 1e-3 {
            ctx.set_zoom_factor(zoom);
        }
    }
    if !*installed {
        let mut defs = theme::fonts(font.0.as_deref().map(Vec::as_slice));
        roster::install_fonts(&ctx, &mut defs, &pack);
        ctx.set_fonts(defs);
        ctx.set_theme(egui::Theme::Dark);
        ctx.set_style_of(
            egui::Theme::Dark,
            theme::get().style(&ctx.style_of(egui::Theme::Dark), clock.instant()),
        );
        anim::install(&ctx, *clock);
        *installed = true;
        return Ok(());
    }
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let screen = ctx.content_rect();
    let scale = ctx.pixels_per_point();
    let at = |v: Vec2| pos2(v.x / scale, v.y / scale);
    let mat = R::from_min_max(at(lens.rect.min), at(lens.rect.max));
    let p = ctx.layer_painter(egui::LayerId::background());
    let side = mat.left().max(0.);
    let summary = view.visible_stats().is_some();
    let side_bottom = if summary {
        mat.bottom()
    } else {
        screen.bottom()
    };
    let sides = [
        R::from_min_max(screen.min, pos2(side, side_bottom)),
        R::from_min_max(pos2(mat.right(), 0.), pos2(screen.right(), side_bottom)),
    ];
    let top = R::from_min_max(pos2(side, 0.), mat.right_top());
    let bottom = if summary {
        R::from_min_max(pos2(screen.left(), mat.bottom()), screen.max)
    } else {
        R::from_min_max(mat.left_bottom(), pos2(mat.right(), screen.bottom()))
    };
    for r in [top, bottom, sides[0], sides[1]] {
        p.rect_filled(r, 0., INK);
    }
    if let Some(packet) = &view.shown {
        if !view.clean {
            let f = &packet.frame;
            header(&p, top, f, &view);
            lower(&p, bottom, f, &view);
            let selected = roster::paint(&ctx, f, sides, lens.focus, lens.flipped, &view.recent);
            let (c, t) = *camera;
            let dpi = c.target_scaling_factor().unwrap_or(1.);
            let project = |v| {
                c.world_to_viewport(t, v)
                    .ok()
                    .map(|p| crate::coords::viewport_to_egui(p, dpi, scale))
            };
            let clicked = board(&p.with_clip_rect(mat), &view, &mut lens, project, &ships);
            if let Some(id) = selected
                .or(clicked)
                .filter(|id| f.state.ships.contains_key(id))
                && !view.controls
            {
                lens.select(id);
                view.auto = false;
            }
        }
    } else {
        p.rect_filled(screen, 0., INK);
        fit(
            &p,
            screen,
            "ICE-WING   /   Waiting for the table",
            22.,
            SOFT,
        );
    }
    if view.controls {
        control_overlay(&ctx, &mut view, &mut lens);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn final_stats_fit_below_the_mat_even_with_a_partial_save() {
        for (w, h, dpi) in [
            (1920., 1080., 1.),
            (1280., 720., 1.),
            (960., 540., 1.),
            (1366., 768., 1.5),
            (780., 1688., 2.),
        ] {
            let mat = stats_bounds(w, h, dpi, true);
            let strip = (h - mat.max.y) / dpi;
            assert!(strip >= stats_height(true) - 0.1);
            assert!(mat.min.y > 0. && mat.min.x > 0.);
            assert!((mat.width() - mat.height()).abs() < 0.01);
        }
    }

    #[test]
    fn mat_and_panels_fit_the_capture() {
        for (w, h) in [
            (1920., 1080.),
            (1280., 720.),
            (960., 540.),
            (1024., 768.),
            (320., 240.),
        ] {
            let rect = bounds(w, h, false);
            assert!(rect.min.x >= 0.21 * w && rect.max.x <= 0.79 * w);
            assert!(rect.min.y >= 0.07 * h && rect.max.y <= 0.88 * h);
            assert!((rect.width() - rect.height()).abs() < 0.01);
        }
    }
}
