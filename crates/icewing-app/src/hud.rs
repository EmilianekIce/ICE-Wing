//! Napisy pod statkami (egui). Od UI.3 pasek górny, kolejka, toasty, dziennik i taca kości są
//! w `ui2\`; od UI.6 także ekran startowy, menu gry i okno migawki hosta. Tarcza i akcje statku
//! są w konsoli statku (`ui2::console`, UI.4).
//!
//! Napis (P-D5): plakietka inicjatywy w kolorze gracza (jak w zakładkach i plakietkach, Bramka
//! UI.1), kadłub/tarcze liczbami i znacznik tarczy manewru, w stylu motywu; bez nazwy (jest na
//! nadruku podstawki i w panelach). Napisy pod panelami są ukrywane. Za rozdzielenie
//! sąsiadujących podpisów i ograniczenie ich odsunięcia odpowiada [`place_labels`]. Napisy leżą
//! w warstwie tła i nie przechwytują myszy.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind, vec2};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};
use icewing_core::geometry::ObjectId;
use icewing_core::state::{Counter, PlayerId};
use icewing_net::Session;

use crate::coords::viewport_to_egui;
use crate::data_update::{AppSettings, ShipLabels};
use crate::game::Game;
use crate::table::{Ship, player_color};
use crate::text as t;
use crate::ui2::icons::Sym;
use crate::ui2::layout::Layout;
use crate::ui2::{UiPanels, anim, theme, widgets as w};

/// Odstęp napisu od krawędzi bazy na ekranie (pt).
const LABEL_GAP: f32 = 4.0;
/// Najmniejszy pionowy odstęp rozsuwanych napisów (pt).
const LABEL_SPACING: f32 = 2.0;
/// Plakietka inicjatywy w napisie (pt) i wewnętrzne marginesy napisu.
const LABEL_BADGE: f32 = 16.0;
const LABEL_PAD_X: f32 = 4.0;
const LABEL_PAD_Y: f32 = 2.0;
const LABEL_ITEM_GAP: f32 = 5.0;

/// Wymiary podpisu oblicza ten sam układ, który następnie malujemy. Symbole
/// kadłuba i osłon pochodzą z czcionki X-Wing, tak jak w konsoli i na kartach.
fn health_job(label: &str, symbols: bool, fields: ShipLabels) -> egui::text::LayoutJob {
    let th = theme::get();
    let mut job = egui::text::LayoutJob::default();
    let mut part = |text: &str, gap, font, color| {
        let mut format = egui::TextFormat::simple(font, color);
        format.valign = egui::Align::Center;
        job.append(text, gap, format);
    };
    if let Some((hull, rest)) = label.split_once('/') {
        let (shield, suffix) = rest.split_at(rest.find(' ').unwrap_or(rest.len()));
        let mut gap = 0.;
        for (sym, n, visible, color) in [
            (Sym::Hull, hull, fields.hull, th.col.hull),
            (Sym::Shield, shield, fields.shields, th.col.shield),
        ] {
            if !visible {
                continue;
            }
            let (glyph, fallback) = sym.glyph();
            if symbols {
                part(
                    &glyph.to_string(),
                    gap,
                    theme::symbol_font(LABEL_BADGE),
                    color,
                );
            } else {
                part(fallback, gap, th.small_strong(), color);
            }
            part(n, 1., th.small_strong(), color);
            gap = 4.;
        }
        if !suffix.is_empty() {
            let suffix = if fields.hull || fields.shields {
                suffix
            } else {
                suffix.trim_start_matches(" · ")
            };
            part(suffix, 0., th.small_strong(), th.col.text);
        }
    } else {
        part(label, 0., th.small_strong(), th.col.text);
    }
    job
}

/// Każdy widoczny element ma tylko jeden odstęp od poprzedniego.
/// Pusta etykieta nie powinna przesuwać podpisów innych statków.
fn label_width(
    initiative: bool,
    health: Option<f32>,
    turret: bool,
    dial_set: bool,
    mark: Option<f32>,
) -> f32 {
    let mut width = 0.;
    for item in [
        initiative.then_some(LABEL_BADGE),
        health,
        turret.then_some(LABEL_BADGE),
        if dial_set {
            Some(7.)
        } else {
            mark.map(|w| w + 2. * LABEL_PAD_X)
        },
    ]
    .into_iter()
    .flatten()
    {
        width += if width == 0. {
            2. * LABEL_PAD_X
        } else {
            LABEL_ITEM_GAP
        };
        width += item;
    }
    width
}

pub struct HudPlugin;

/// Zajęte przez modele i podpisy celów misji w tej samej klatce.
#[derive(Resource, Default)]
pub(crate) struct ObjectiveBounds(pub Vec<Rect>);

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        // EguiPrimaryContextPass działa z EndPass. Bez jawnej kolejności zarówno
        // kamera, jak i statek mogły mieć GlobalTransform sprzed przesunięcia.
        app.configure_sets(
            PostUpdate,
            bevy_egui::EguiPostUpdateSet::EndPass
                .after(TransformSystems::Propagate)
                .after(bevy::camera::CameraUpdateSystems),
        );
        app.init_resource::<ObjectiveBounds>().add_systems(
            EguiPrimaryContextPass,
            ship_labels
                .after(UiPanels)
                .after(crate::measure::measure_labels),
        );
    }
}

fn egui_color(c: Color) -> egui::Color32 {
    let s = c.to_srgba();
    egui::Color32::from_rgb(
        (s.red * 255.0) as u8,
        (s.green * 255.0) as u8,
        (s.blue * 255.0) as u8,
    )
}

pub fn player_egui(p: PlayerId) -> egui::Color32 {
    // Jaśniej niż baza, żeby tekst był czytelny na ciemnym tle.
    egui_color(player_color(p.index() + 1).lighter(0.15))
}

/// Pierwszeństwo według stałego ID. Nawet przy minimalnym obrocie kamery
/// sąsiednie napisy w szyku nie zamienią się wierszami wskutek zmiany kolejności Y.
fn place_labels(
    wanted: &[Rect],
    blocked: &[Rect],
    screen: Rect,
    bodies: &[Rect],
) -> Vec<Option<Pos2>> {
    let mut placed: Vec<Rect> = Vec::new();
    wanted
        .iter()
        .enumerate()
        .map(|(i, &r)| {
            if !r.is_positive() {
                return None;
            }
            let obstacles = || {
                placed
                    .iter()
                    .chain(bodies)
                    .chain(blocked)
                    .filter(|p| p.is_positive())
            };
            let visible = |b: Rect| {
                screen.contains_rect(b) && !obstacles().any(|o| o.expand(0.5).intersects(b))
            };
            let body = bodies.get(i);
            let side = body.map_or(0., |_| r.width().min(64.));
            // W każdym wierszu sprawdzamy tylko żądane położenie i krawędzie
            // sąsiadów. Odsunięcie ograniczamy do szerokości etykiety, do 64 pt.
            let row = |b: Rect| {
                let at = b.left();
                if visible(b) {
                    return Some(b);
                }
                let xs = obstacles()
                    .filter(|o| o.bottom() + 1. >= b.top() && o.top() - 1. <= b.bottom())
                    .flat_map(|o| {
                        [
                            o.right() + LABEL_SPACING,
                            o.left() - b.width() - LABEL_SPACING,
                        ]
                    });
                let x = xs
                    .filter(|x| (x - at).abs() <= side)
                    .filter(|&x| visible(b.translate(vec2(x - at, 0.))))
                    .min_by(|x, y| (x - at).abs().total_cmp(&(y - at).abs()))?;
                Some(b.translate(vec2(x - at, 0.)))
            };
            // Preferowany jest pion tuż pod statkiem. Rzędy poniżej pozwalają
            // rozsunąć szyk. Nad modelem szukamy miejsca w ostatniej kolejności.
            let found = (0..=2)
                .filter_map(|n| row(r.translate(vec2(0., n as f32 * (r.height() + LABEL_SPACING)))))
                .min_by(|x, y| {
                    let cost = |p: &Rect| (p.left() - r.left()).abs() * 1.5 + (p.top() - r.top());
                    cost(x).total_cmp(&cost(y))
                })
                .or_else(|| row(r.translate(vec2(0., body?.top() - LABEL_GAP - r.bottom()))))?;
            placed.push(found);
            Some(found.min)
        })
        .collect()
}

/// Najniższy punkt rzeczywistej podstawki po rzucie perspektywicznym.
/// Zmiana nachylenia kamery skraca widoczną głębokość kwadratu.
fn anchor(
    base_mm: f32,
    mast: f32,
    mut project: impl FnMut(Vec3) -> Option<Pos2>,
) -> Option<(Pos2, Rect)> {
    let c = project(Vec3::ZERO)?;
    let mut body = Rect::from_two_pos(c, c);
    let h = base_mm * 0.5;
    for (x, z) in [(-h, -h), (-h, h), (h, -h), (h, h)] {
        body.extend_with(project(Vec3::new(x, 0., z))?);
        if let Some(top) = project(Vec3::new(x, mast, z)) {
            body.min.y = body.min.y.min(top.y);
        }
    }
    Some((egui::pos2(c.x, body.bottom() + LABEL_GAP), body))
}

/// Treść napisu jednego statku.
struct Label {
    id: ObjectId,
    /// Środek górnej krawędzi napisu (pod bazą), punkty egui.
    anchor: Pos2,
    body: Rect,
    init: u8,
    player: u8,
    health: String,
    integrity: i64,
    /// Oś tego samego wskaźnika co na bazie, także gdy jest zasłonięty przez model.
    turret: Option<(egui::Vec2, crate::table::turrets::Turret)>,
    dial_set: bool,
    /// Znacznik tarczy: tekst i kolor.
    mark: Option<(String, Color32)>,
}

/// Odcinek od krawędzi do krawędzi. W zwarciu zostają ramki i oznaczenia
/// obu statków, bez strzałki odwróconej przez nachodzące na siebie prostokąty.
fn shot_segment(from: Rect, to: Rect) -> Option<(Pos2, Pos2)> {
    let dir = (to.center() - from.center()).normalized();
    let edge = |r: Rect| {
        let dx = r.width() / dir.x.abs().max(0.001);
        let dy = r.height() / dir.y.abs().max(0.001);
        dx.min(dy) * 0.5 + 7.
    };
    let start = from.center() + dir * edge(from);
    let end = to.center() - dir * edge(to);
    ((end - start).dot(dir) >= 16.).then_some((start, end))
}

/// Przy strzale w górę ekranu plakietka celu leży między statkami. Skracamy
/// odcinek z obu stron tak, żeby zmieścić także grot i nie zasłaniać liczb.
fn clear_shot(mut start: Pos2, mut end: Pos2, badges: &[Rect]) -> Option<(Pos2, Pos2)> {
    let dir = (end - start).normalized();
    let covered = |p| badges.iter().any(|b| b.expand(4.).contains(p));
    while (end - start).dot(dir) >= 16. {
        if covered(end) || covered(end - dir * 6.) || covered(end - dir * 11.) {
            end -= dir * 3.;
        } else if covered(start) {
            start += dir * 3.;
        } else {
            return Some((start, end));
        }
    }
    None
}

fn paint_shot(
    p: &egui::Painter,
    labels: &[Label],
    attack: &icewing_core::state::Attack,
    badges: &[Rect],
) {
    let th = theme::get();
    let frame = |id, color| {
        let body = labels.iter().find(|l| l.id == id)?.body;
        p.rect_stroke(
            body.expand(3.),
            CornerRadius::same(th.r.small),
            Stroke::new(2., color),
            StrokeKind::Outside,
        );
        Some(body)
    };
    let from = frame(attack.attacker, th.col.danger);
    let to = frame(attack.defender, th.col.success);
    if let (Some(from), Some(to)) = (from, to)
        && let Some((start, end)) =
            shot_segment(from, to).and_then(|(a, b)| clear_shot(a, b, badges))
    {
        let dir = (end - start).normalized();
        let base = end - dir * 11.;
        p.line_segment(
            [start, base],
            Stroke::new(5., th.col.panel.gamma_multiply(0.8)),
        );
        p.line_segment([start, base], Stroke::new(2., th.col.accent));
        p.add(egui::Shape::convex_polygon(
            vec![end, base + dir.rot90() * 5., base - dir.rot90() * 5.],
            th.col.accent,
            Stroke::new(1., th.col.panel),
        ));
    }
}

/// Plakietka inicjatywy, kadłub/tarcze i znacznik tarczy pod każdym statkiem gry.
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn ship_labels(
    mut contexts: EguiContexts,
    game: Res<Game>,
    settings: Res<AppSettings>,
    layout: Res<Layout>,
    objectives: Res<ObjectiveBounds>,
    tokens: Res<crate::tokens_ui::TokenDiscs>,
    pack: Res<crate::pack::Pack>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<crate::camera::OrbitCamera>>,
    ships: Query<(&Ship, &GlobalTransform, &Children)>,
    pointers: Query<(&crate::table::turrets::Turret, &GlobalTransform)>,
) -> Result {
    let Some(st) = game.state() else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?.clone();
    if !theme::fonts_ready(&ctx) {
        return Ok(());
    }
    let th = theme::get();
    let (camera, cam_t) = *camera;
    let (scale, ppp) = (window.scale_factor(), ctx.pixels_per_point());
    let fields = settings.ship_labels;
    // Podpowiedzi po najechaniu na żeton są niezależne od etykiet statków.
    let mut blocked = layout.blocking().to_vec();
    blocked.extend_from_slice(&objectives.0);
    tokens.overlay(&ctx, &game, &window, (camera, cam_t), &mut blocked);
    let lock_offer = game
        .session
        .as_ref()
        .and_then(|session| crate::ui2::ability::lock_offer(st, session.me()));
    let decision_ship = lock_offer
        .map(|(ship, _)| ship)
        .or_else(|| icewing_core::rules::ability::choice_target(st, game.session.as_ref()?.me()));
    if !fields.enabled && decision_ship.is_none() && st.attack.is_none() {
        return Ok(());
    }
    let mut labels = Vec::new();
    for (ship, gt, children) in &ships {
        let Some(id) = ship.game else { continue };
        let Some(s) = st.ship(id) else { continue };
        let Some((anchor, body)) = anchor(ship.base_mm, pack.ship_height_mm, |point| {
            let p = camera
                .world_to_viewport(cam_t, gt.transform_point(point))
                .ok()?;
            Some(viewport_to_egui(p, scale, ppp))
        }) else {
            continue;
        };
        if !layout.screen.intersects(body)
            || layout.blocking().iter().any(|p| p.contains_rect(body))
        {
            continue;
        }
        let turret = children
            .iter()
            .take_while(|_| fields.enabled && fields.turret)
            .find_map(|e| {
                let (turret, pose) = pointers.get(e).ok()?;
                let project = |p| camera.world_to_viewport(cam_t, p).ok();
                let a = project(pose.translation())?;
                let b = project(pose.transform_point(Vec3::NEG_Z * 1.28))?;
                let axis = (b - a).try_normalize()?;
                Some((vec2(axis.x, axis.y), *turret))
            });
        let own_move = game
            .session
            .as_ref()
            .and_then(|session| crate::ui2::console::private_maneuver(session, st, id));
        let dial = st.dials.get(&id).filter(|_| fields.enabled && fields.dial);
        let mark = dial.and_then(|d| match d.revealed.or(d.shown).or(own_move) {
            None => None,
            Some(m) if !d.executed => {
                let diff = s.card.as_ref().and_then(|c| {
                    c.dial
                        .iter()
                        .find(|e| e.maneuver == m)
                        .map(|_| icewing_core::rules::maneuver_difficulty(st, id, m))
                });
                Some((
                    t::maneuver(&m),
                    diff.map_or(th.col.text, |d| th.difficulty(d)),
                ))
            }
            Some(_) => None,
        });
        labels.push(Label {
            id,
            anchor,
            body,
            turret,
            dial_set: own_move.is_none() && dial.is_some_and(|d| d.revealed.or(d.shown).is_none()),
            init: icewing_core::rules::initiative(st, id),
            player: s.owner.index() + 1,
            health: t::ship_label_status(
                st,
                id,
                s.counter(Counter::Hull),
                s.counter(Counter::Shields),
            ),
            integrity: i64::from(fields.hull) * i64::from(s.counter(Counter::Hull))
                + i64::from(fields.shields) * i64::from(s.counter(Counter::Shields)),
            mark: match lock_offer {
                _ if decision_ship == Some(id) => Some((format!("#{id}"), th.col.accent)),
                Some((_, target)) if target == id => Some((format!("#{id}"), th.col.text)),
                _ if st.attack.as_ref().is_some_and(|a| a.attacker == id) => {
                    Some((format!("#{id}"), th.col.danger))
                }
                _ if st.attack.as_ref().is_some_and(|a| a.defender == id) => {
                    Some((format!("#{id}"), th.col.success))
                }
                _ => mark,
            },
        });
    }
    // Kolejność niezależna od kolejności zapytania i ruchu kamery.
    labels.sort_by_key(|l| l.id);
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("ship_labels"),
    ));
    if let Some(ship) = decision_ship
        && let Some(label) = labels.iter().find(|l| l.id == ship)
    {
        painter.rect_stroke(
            label.body.expand(3.),
            CornerRadius::same(th.r.small),
            Stroke::new(2., th.col.accent),
            StrokeKind::Outside,
        );
    }
    if !fields.enabled {
        if let Some(attack) = &st.attack {
            paint_shot(&painter, &labels, attack, &[]);
        }
        return Ok(());
    }
    // Pomiar: plakietka, liczby, znacznik tarczy.
    let symbols = theme::symbols_ready(&ctx);
    let built: Vec<_> = labels
        .iter()
        .map(|l| {
            let job = health_job(&l.health, symbols, fields);
            let health = (!job.text.is_empty()).then(|| painter.layout_job(job));
            let mark = l
                .mark
                .as_ref()
                .map(|(m, col)| painter.layout_no_wrap(m.clone(), th.small(), *col));
            let w_total = label_width(
                fields.initiative,
                health.as_ref().map(|g| g.size().x),
                l.turret.is_some(),
                l.dial_set,
                mark.as_ref().map(|g| g.size().x),
            );
            let size = vec2(w_total, LABEL_BADGE + 2.0 * LABEL_PAD_Y);
            let rect = Rect::from_min_size(l.anchor - vec2(size.x * 0.5, 0.0), size);
            (rect, health, mark)
        })
        .collect();
    let wanted: Vec<Rect> = built.iter().map(|b| b.0).collect();
    let bodies: Vec<_> = labels.iter().map(|l| l.body).collect();
    let places = place_labels(&wanted, &blocked, layout.screen, &bodies);
    if let Some(a) = &st.attack {
        let badges: Vec<_> = wanted
            .iter()
            .zip(&places)
            .filter_map(|(r, at)| at.map(|p| Rect::from_min_size(p, r.size())))
            .collect();
        paint_shot(&painter, &labels, a, &badges);
    }
    for ((l, (rect, health, mark)), at) in labels.iter().zip(built).zip(places) {
        let Some(at) = at else { continue };
        let r = rect.translate(at - rect.min);
        let flash = anim::flash(
            &ctx,
            egui::Id::new(("hull", st.game_id, l.id, fields.hull, fields.shields)),
            l.integrity,
        );
        let color = if flash.rising {
            th.col.success
        } else {
            th.col.danger
        };
        painter.rect(
            r,
            CornerRadius::same(th.r.small),
            th.col
                .panel
                .lerp_to_gamma(color, flash.strength * 0.4)
                .gamma_multiply(0.94),
            Stroke::new(1.0, th.col.border.lerp_to_gamma(color, flash.strength)),
            StrokeKind::Inside,
        );
        let cy = r.center().y;
        let mut x = r.min.x + LABEL_PAD_X;
        if fields.initiative {
            let badge = Rect::from_center_size(
                egui::pos2(x + LABEL_BADGE * 0.5, cy),
                egui::Vec2::splat(LABEL_BADGE),
            );
            w::paint_init_badge(&painter, badge, l.init, l.player, false);
            x += LABEL_BADGE + LABEL_ITEM_GAP;
        }
        if let Some(health) = health {
            let at = egui::pos2(x, cy - health.size().y * 0.5);
            x += health.size().x + LABEL_ITEM_GAP;
            painter.galley(at, health, th.col.text);
        }
        if let Some((axis, turret)) = l.turret {
            let center = egui::pos2(x + LABEL_BADGE * 0.5, cy);
            let [r, g, b] = turret.rgb();
            let color = Color32::from_rgb(r, g, b);
            painter.circle_stroke(center, 5., Stroke::new(2., th.col.border_strong));
            for d in [axis, -axis]
                .into_iter()
                .take(if turret.double { 2 } else { 1 })
            {
                let base = center + d * 3.;
                let wing = d.rot90() * 3.;
                painter.add(egui::Shape::convex_polygon(
                    vec![base - wing, base + wing, center + d * 8.],
                    color,
                    Stroke::NONE,
                ));
            }
            x += LABEL_ITEM_GAP + LABEL_BADGE;
        }
        if l.dial_set {
            // Zakryta tarcza ma tę samą zieloną kropkę co zakładka statku.
            painter.circle_filled(egui::pos2(x + 3.5, cy), 3.5, th.col.success);
        } else if let Some(g) = mark {
            let chip = Rect::from_min_size(
                egui::pos2(x, cy - LABEL_BADGE * 0.5),
                vec2(g.size().x + 2.0 * LABEL_PAD_X, LABEL_BADGE),
            );
            painter.rect(
                chip,
                CornerRadius::same(th.r.small),
                th.col.sunken,
                Stroke::new(1.0, th.col.border),
                StrokeKind::Inside,
            );
            painter.galley(chip.center() - g.size() * 0.5, g, th.col.text);
        }
    }
    Ok(())
}

/// W solo wybieramy właściciela najnowszego wpisu. W P2P cofamy tylko własne akcje.
pub(crate) fn undo_session<'a>(s: &'a Session, bot: Option<&'a Session>) -> &'a Session {
    let seq = |p: &Session| p.state().player(p.me()).undo.last().map(|e| e.seq);
    bot.filter(|b| b.state().seq == s.state().seq && seq(b) > seq(s))
        .unwrap_or(s)
}

pub(crate) fn undo_state(
    s: &Session,
    bot: Option<&Session>,
    names: &t::PlayerNames,
) -> (Option<String>, Option<String>) {
    let s = undo_session(s, bot);
    let st = s.state();
    let last = st
        .player(s.me())
        .undo
        .last()
        .map(|e| t::undo_label(names, st, e));
    let block = if last.is_none() {
        Some(t::UNDO_NOTHING.to_owned())
    } else if st.player(s.me()).undo.last().is_some_and(|e| {
        matches!(
            e.ops.first(),
            Some(
                icewing_core::state::UndoOp::ManualBatch { .. }
                    | icewing_core::state::UndoOp::ManualBoundary
            )
        )
    }) {
        Some(
            "Manual changes require both players. Use Reverse or start a new correction."
                .to_owned(),
        )
    } else if st.mission.finished()
        && icewing_core::rules::validate(st, s.me(), &icewing_core::Action::Undo).is_err()
    {
        Some("Only the player who ended the game can reopen it".to_owned())
    } else if s.pending_proposals() > 0 {
        Some(t::UNDO_WAIT.to_owned())
    } else if s.is_live_game() {
        icewing_core::rules::validate_live(st, s.me(), &icewing_core::Action::Undo)
            .err()
            .map(|e| t::blocked_reason(st, &e))
    } else {
        None
    };
    (last, block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shot_always_points_to_the_defender_and_stops_before_contact() {
        let base = |x| Rect::from_center_size(egui::pos2(x, 100.), vec2(40., 48.));
        for (a, b) in [(0., 160.), (160., 0.)] {
            let (start, end) = shot_segment(base(a), base(b)).unwrap();
            assert!((end.x - start.x) * (b - a) > 0.);
            assert!(!base(a).contains(start) && !base(b).contains(end));
        }
        assert!(shot_segment(base(0.), base(40.)).is_none());
        assert!(shot_segment(base(0.), base(0.)).is_none());
        let badge = Rect::from_center_size(egui::pos2(640., 339.), vec2(107., 19.));
        let p = |y| egui::pos2(640., y);
        let (start, end) = clear_shot(p(378.), p(333.), &[badge]).unwrap();
        assert!(start.y > end.y && end.y > badge.bottom());
        assert!(clear_shot(p(355.), p(333.), &[badge]).is_none());
    }

    #[test]
    fn labels_use_card_symbols_and_keep_towing_or_knowledge() {
        let j = health_job("13/0 · Tow #2", true, ShipLabels::default());
        assert_eq!(j.text, "&13*0 · Tow #2");
        for index in [0, 2] {
            assert_eq!(
                j.sections[index].format.font_id,
                theme::symbol_font(LABEL_BADGE)
            );
        }
        assert_eq!(
            health_job("2/4 · Knowledge", false, ShipLabels::default()).text,
            "H2S4 · Knowledge"
        );
    }

    #[test]
    fn ship_label_fields_do_not_reserve_invisible_space() {
        for mask in 0..32 {
            let f = ShipLabels {
                initiative: mask & 1 != 0,
                hull: mask & 2 != 0,
                shields: mask & 4 != 0,
                turret: mask & 8 != 0,
                dial: mask & 16 != 0,
                enabled: true,
            };
            let job = health_job("12/3", false, f);
            let expected = match (f.hull, f.shields) {
                (true, true) => "H12S3",
                (true, false) => "H12",
                (false, true) => "S3",
                (false, false) => "",
            };
            assert_eq!(job.text, expected);
            if !job.text.is_empty() {
                assert_eq!(job.sections[0].leading_space, 0.);
            }
            let status = health_job("12/3 · Tow #1", false, f);
            assert_eq!(
                status.text,
                if expected.is_empty() {
                    "Tow #1".to_string()
                } else {
                    format!("{expected} · Tow #1")
                }
            );
            let n = usize::from(f.initiative)
                + usize::from(!expected.is_empty())
                + usize::from(f.turret)
                + usize::from(f.dial);
            let health = (!expected.is_empty()).then_some(25.);
            let width = label_width(f.initiative, health, f.turret, f.dial, None);
            let content = 16. * (u8::from(f.initiative) + u8::from(f.turret)) as f32
                + health.unwrap_or(0.)
                + if f.dial { 7. } else { 0. };
            assert_eq!(
                width,
                if n == 0 {
                    0.
                } else {
                    content + 8. + 5. * (n - 1) as f32
                }
            );
        }
        assert_eq!(label_width(false, None, false, false, Some(12.)), 28.);
        let empty = r(12., 15., 0., 20.);
        let visible = r(12., 15., 24., 20.);
        let positions = place_labels(&[empty, visible], &[], r(0., 0., 100., 100.));
        assert_eq!(positions, [None, Some(visible.min)]);
    }

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(egui::pos2(x, y), vec2(w, h))
    }

    fn place_labels(wanted: &[Rect], blocked: &[Rect], screen: Rect) -> Vec<Option<Pos2>> {
        super::place_labels(wanted, blocked, screen, &[])
    }

    #[test]
    fn deployment_labels_stay_clear_of_touch_controls() {
        let screen = r(0., 0., 600., 980.);
        let base = r(286., 826., 28., 26.);
        let label = r(258., 876., 84., 20.);
        let layout = Layout {
            screen,
            touch_nav: r(0., 932., 600., 48.),
            touch_overlay: r(105., 884., 390., 44.),
            ..Default::default()
        };
        let positions = super::place_labels(&[label], &layout.blocking(), screen, &[base]);
        let rect = Rect::from_min_size(positions[0].unwrap(), label.size());
        assert!(rect.bottom() < base.top());
    }

    #[test]
    fn labels_avoid_a_satellite_or_a_panel_under_the_base() {
        let screen = r(0., 0., 800., 720.);
        let base = r(260., 620., 40., 32.);
        let label = r(256., 656., 48., 20.);
        let panel = r(0., 668., 800., 44.);
        let positions = super::place_labels(&[label], &[panel], screen, &[base]);
        assert_eq!(positions[0], Some(egui::pos2(256., 596.)));
        let satellite = r(272., 654., 30., 22.);
        let above = r(255., 584., 50., 28.);
        let positions = super::place_labels(&[label], &[satellite, above], screen, &[base]);
        let rect = Rect::from_min_size(positions[0].unwrap(), label.size());
        assert!(!rect.intersects(satellite));
        assert!(!rect.intersects(base));
    }

    #[test]
    fn two_ranks_of_fighters_fit_between_the_tabs_and_a_satellite() {
        // Górny szyk z uip-live-setup, z zakrytymi tarczami i bez nich.
        let screen = r(0., 0., 1280., 720.);
        let blocked = [
            r(290., 52., 977., 72.),
            r(628., 224., 24., 24.),
            r(649., 226., 17., 20.),
        ];
        let bodies = [
            r(728., 138., 32., 48.),
            r(610., 132., 22., 38.),
            r(654., 132., 22., 38.),
            r(568., 132., 22., 38.),
            r(589., 156., 22., 38.),
            r(632., 156., 22., 38.),
        ];
        for width in [46., 60.] {
            let wanted = bodies.map(|b| {
                r(
                    b.center().x - width / 2.,
                    b.bottom() + LABEL_GAP,
                    width,
                    20.,
                )
            });
            let positions = super::place_labels(&wanted, &blocked, screen, &bodies);
            let mut used = blocked.to_vec();
            used.extend(bodies);
            for position in positions {
                let rect = Rect::from_min_size(position.unwrap(), vec2(width, 20.));
                assert!(used.iter().all(|other| !other.intersects(rect)));
                used.push(rect);
            }
        }
    }

    #[test]
    fn overlapping_labels_keep_their_order_across_camera_motion() {
        let screen = r(0., 0., 800., 720.);
        let a = r(100.0, 200.0, 60.0, 20.0);
        for y in [199.8, 200., 200.2] {
            let b = r(120., y, 60., 20.);
            let out = place_labels(&[a, b], &[], screen);
            assert_eq!(out[0], Some(a.min));
            assert!(out[1].unwrap().distance(egui::pos2(120., 222.)) < 0.21);
        }
        let out = place_labels(&[a; 4], &[], screen);
        assert_eq!(out[2], Some(a.min + vec2(0., 44.)));
        assert_eq!(out[3], None);
        // Napisy obok siebie (bez wspólnego zakresu x) zostają na miejscu.
        let d = r(300.0, 205.0, 60.0, 20.0);
        assert_eq!(
            place_labels(&[a, d], &[], screen),
            vec![Some(a.min), Some(d.min)]
        );
    }

    #[test]
    fn label_anchor_tracks_projected_bottom_corner_at_a_shallow_pitch() {
        let p = anchor(40., 30., |v| {
            Some(egui::pos2(v.x, 100. + 0.1 * (v.z - v.x)))
        });
        assert_eq!(p.unwrap().0, egui::pos2(0., 104. + LABEL_GAP));
        assert!(anchor(40., 30., |v| (v.z >= 0.).then_some(Pos2::ZERO)).is_none());
    }

    #[test]
    fn label_under_a_panel_is_hidden() {
        let screen = r(0., 0., 800., 720.);
        let panel = r(0.0, 600.0, 800.0, 120.0);
        let inside = r(100.0, 610.0, 60.0, 20.0);
        let free = r(300.0, 300.0, 60.0, 20.0);
        assert_eq!(
            place_labels(&[inside, free], &[panel], screen),
            vec![None, Some(free.min)]
        );
        // Ukryty nie spycha innych; zepchnięty pod panel też znika.
        let above = r(100.0, 560.0, 60.0, 20.0);
        let pushed = r(100.0, 565.0, 60.0, 20.0);
        let out = place_labels(&[inside, above, pushed], &[panel], screen);
        assert_eq!(out[0], None);
        assert_eq!(out[1], Some(above.min));
        assert_eq!(out[2], None);
        let low = r(100.0, 579.0, 60.0, 20.0);
        let pushed_more = r(100.0, 580.0, 60.0, 20.0);
        let out = place_labels(&[low, pushed_more], &[panel], screen);
        assert_eq!(out[0], Some(low.min));
        assert_eq!(out[1], None);
        assert_eq!(
            place_labels(&[r(5., 701., 40., 20.)], &[], screen),
            vec![None]
        );
    }
}
