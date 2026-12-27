//! Napisy pod statkami (egui). Od UI.3 pasek górny, kolejka, toasty, dziennik i taca kości są
//! w `ui2\`; od UI.6 także ekran startowy, menu gry i okno migawki hosta. Tarcza i akcje statku
//! są w konsoli statku (`ui2::console`, UI.4).
//!
//! Napis (P-D5): plakietka inicjatywy w kolorze gracza (jak w zakładkach i plakietkach, Bramka
//! UI.1), kadłub/tarcze liczbami i znacznik tarczy manewru, w stylu motywu; bez nazwy (jest na
//! nadruku podstawki i w panelach). Napis, którego środek wpada w panel z `Layout`, nie jest
//! rysowany, a nachodzące na siebie są rozsuwane w pionie ([`place_labels`]). Napisy leżą
//! w warstwie tła i nie przechwytują myszy.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind, vec2};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};
use icewing_core::geometry::ObjectId;
use icewing_core::state::{Counter, PlayerId};
use icewing_net::Session;

use crate::coords::viewport_to_egui;
use crate::game::Game;
use crate::table::{Ship, player_color};
use crate::text as t;
use crate::ui2::layout::Layout;
use crate::ui2::{UiPanels, theme, widgets as w};

/// Odstęp napisu od krawędzi bazy na ekranie (pt).
const LABEL_GAP: f32 = 4.0;
/// Najmniejszy pionowy odstęp rozsuwanych napisów (pt).
const LABEL_SPACING: f32 = 2.0;
/// Plakietka inicjatywy w napisie (pt) i wewnętrzne marginesy napisu.
const LABEL_BADGE: f32 = 16.0;
const LABEL_PAD_X: f32 = 4.0;
const LABEL_PAD_Y: f32 = 2.0;
const LABEL_ITEM_GAP: f32 = 5.0;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        // Po panelach: układ (`Layout`) tej klatki jest już policzony.
        app.add_systems(EguiPrimaryContextPass, ship_labels.after(UiPanels));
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

/// Miejsca napisów (lewy górny róg) dla prostokątów `wanted` (napis tuż pod bazą). Napis,
/// którego środek wpada w któryś z `blocked` (panele), dostaje `None`. Pozostałe idą od
/// najwyższego (`y`, przy równym `x`, potem kolejność wejścia); każdy, który nachodzi na już
/// położony (w poziomie się pokrywają, w pionie bliżej niż [`LABEL_SPACING`]), zjeżdża pod
/// niego. Napis zepchnięty pod panel też dostaje `None`.
pub fn place_labels(wanted: &[Rect], blocked: &[Rect]) -> Vec<Option<Pos2>> {
    let under_panel = |r: &Rect| blocked.iter().any(|b| b.contains(r.center()));
    let mut out = vec![None; wanted.len()];
    let mut order: Vec<usize> = (0..wanted.len())
        .filter(|&i| !under_panel(&wanted[i]))
        .collect();
    order.sort_by(|&a, &b| {
        let (ra, rb) = (wanted[a], wanted[b]);
        ra.min
            .y
            .total_cmp(&rb.min.y)
            .then(ra.min.x.total_cmp(&rb.min.x))
    });
    let mut placed: Vec<Rect> = Vec::new();
    for i in order {
        let mut r = wanted[i];
        // Każdy krok przesuwa w dół o dodatnią wartość, a położonych jest skończenie wiele.
        while let Some(bottom) = placed
            .iter()
            .filter(|p| {
                p.min.x < r.max.x
                    && r.min.x < p.max.x
                    && p.min.y < r.max.y + LABEL_SPACING
                    && r.min.y < p.max.y + LABEL_SPACING
            })
            .map(|p| p.max.y)
            .reduce(f32::max)
        {
            r = r.translate(vec2(0.0, bottom + LABEL_SPACING - r.min.y));
        }
        if under_panel(&r) {
            continue;
        }
        placed.push(r);
        out[i] = Some(r.min);
    }
    out
}

/// Treść napisu jednego statku.
struct Label {
    id: ObjectId,
    /// Środek górnej krawędzi napisu (pod bazą), punkty egui.
    anchor: Pos2,
    init: u8,
    player: u8,
    health: String,
    /// Znacznik tarczy: tekst i kolor.
    mark: Option<(String, Color32)>,
}

/// Plakietka inicjatywy, kadłub/tarcze i znacznik tarczy pod każdym statkiem gry.
fn ship_labels(
    mut contexts: EguiContexts,
    game: Res<Game>,
    layout: Res<Layout>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<crate::camera::OrbitCamera>>,
    ships: Query<(&Ship, &GlobalTransform)>,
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
    let mut labels = Vec::new();
    for (ship, gt) in &ships {
        let Some(id) = ship.game else { continue };
        let Some(s) = st.ship(id) else { continue };
        // Pod bazą na ekranie, żeby napis nie zasłaniał statku: promień bazy w pikselach
        // z rzutu punktu odsuniętego wzdłuż osi "w prawo" kamery.
        let center = gt.translation();
        let edge = center + cam_t.right().as_vec3() * (ship.base_mm * 0.72);
        let (Ok(c), Ok(e)) = (
            camera.world_to_viewport(cam_t, center),
            camera.world_to_viewport(cam_t, edge),
        ) else {
            continue;
        };
        // Dalej w punktach egui (P-D1).
        let (c, e) = (
            viewport_to_egui(c, scale, ppp),
            viewport_to_egui(e, scale, ppp),
        );
        let radius = c.distance(e);
        // Znacznik tarczy dla obu graczy: zakryta = sam znak bez treści; odsłonięta
        // i niewykonana = manewr w kolorze z tarczy statku; inaczej nic.
        let mark = st
            .dials
            .get(&id)
            .and_then(|d| match d.revealed.or(d.shown) {
                None => Some((t::DIAL_SET_MARK.to_string(), th.col.text_muted)),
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
            anchor: c + vec2(0.0, radius + LABEL_GAP),
            init: icewing_core::rules::initiative(st, id),
            player: s.owner.index() + 1,
            health: t::ship_label_status(
                st,
                id,
                s.counter(Counter::Hull),
                s.counter(Counter::Shields),
            ),
            mark,
        });
    }
    // Kolejność niezależna od kolejności zapytania (równe `y` rozsuwa ta sama kolejność).
    labels.sort_by_key(|l| l.id);
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("ship_labels"),
    ));
    // Pomiar: plakietka, liczby, znacznik tarczy.
    let built: Vec<_> = labels
        .iter()
        .map(|l| {
            let health = painter.layout_no_wrap(l.health.clone(), th.small_strong(), th.col.text);
            let mark = l
                .mark
                .as_ref()
                .map(|(m, col)| painter.layout_no_wrap(m.clone(), th.small(), *col));
            let mut w_total = LABEL_PAD_X * 2.0 + LABEL_BADGE + LABEL_ITEM_GAP + health.size().x;
            if let Some(g) = &mark {
                w_total += LABEL_ITEM_GAP + g.size().x + 2.0 * LABEL_PAD_X;
            }
            let size = vec2(w_total, LABEL_BADGE + 2.0 * LABEL_PAD_Y);
            let rect = Rect::from_min_size(l.anchor - vec2(size.x * 0.5, 0.0), size);
            (rect, health, mark)
        })
        .collect();
    let wanted: Vec<Rect> = built.iter().map(|b| b.0).collect();
    let places = place_labels(&wanted, &layout.blocking());
    for ((l, (rect, health, mark)), at) in labels.iter().zip(built).zip(places) {
        let Some(at) = at else { continue };
        let r = rect.translate(at - rect.min);
        painter.rect(
            r,
            CornerRadius::same(th.r.small),
            th.col.panel.gamma_multiply(0.88),
            Stroke::new(1.0, th.col.border),
            StrokeKind::Inside,
        );
        let cy = r.center().y;
        let badge = Rect::from_center_size(
            egui::pos2(r.min.x + LABEL_PAD_X + LABEL_BADGE * 0.5, cy),
            egui::Vec2::splat(LABEL_BADGE),
        );
        w::paint_init_badge(&painter, badge, l.init, l.player, false);
        let hx = badge.max.x + LABEL_ITEM_GAP;
        let health_w = health.size().x;
        painter.galley(
            egui::pos2(hx, cy - health.size().y * 0.5),
            health,
            th.col.text,
        );
        if let Some(g) = mark {
            let chip = Rect::from_min_size(
                egui::pos2(hx + health_w + LABEL_ITEM_GAP, badge.min.y),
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

/// Ostatni wpis własnego stosu cofania i czy można go teraz cofnąć (u gościa nie, dopóki
/// poprzednia propozycja czeka na `Commit`: podwójne kliknięcie nie cofnie dwóch akcji).
pub(crate) fn undo_state(s: &Session) -> (Option<String>, Option<&'static str>) {
    let st = s.state();
    let last = st.player(s.me()).undo.last().map(|e| t::undo_label(st, e));
    let block = if last.is_none() {
        Some(t::UNDO_NOTHING)
    } else if st.mission.finished()
        && icewing_core::rules::validate(st, s.me(), &icewing_core::Action::Undo).is_err()
    {
        Some("Only the player who ended the game can reopen it")
    } else if s.pending_proposals() > 0 {
        Some(t::UNDO_WAIT)
    } else {
        None
    };
    (last, block)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(egui::pos2(x, y), vec2(w, h))
    }

    #[test]
    fn overlapping_labels_are_pushed_apart_vertically() {
        // Dwa napisy prawie w tym samym miejscu: wyższy zostaje, drugi zjeżdża pod niego.
        let a = r(100.0, 200.0, 60.0, 20.0);
        let b = r(120.0, 205.0, 60.0, 20.0);
        let out = place_labels(&[b, a], &[]);
        assert_eq!(out[1], Some(a.min));
        let pb = out[0].unwrap();
        assert_eq!(pb.x, b.min.x);
        assert_eq!(pb.y, a.max.y + LABEL_SPACING);
        // Trzeci w tej samej kolumnie zjeżdża pod oba.
        let c = r(110.0, 201.0, 60.0, 20.0);
        let out = place_labels(&[a, b, c], &[]);
        let ys: Vec<f32> = out.iter().map(|p| p.unwrap().y).collect();
        assert_eq!(ys[0], 200.0);
        assert_eq!(ys[2], 200.0 + 20.0 + LABEL_SPACING);
        assert_eq!(ys[1], 200.0 + 2.0 * (20.0 + LABEL_SPACING));
        // Napisy obok siebie (bez wspólnego zakresu x) zostają na miejscu.
        let d = r(300.0, 205.0, 60.0, 20.0);
        assert_eq!(place_labels(&[a, d], &[]), vec![Some(a.min), Some(d.min)]);
    }

    #[test]
    fn label_under_a_panel_is_hidden() {
        let panel = r(0.0, 600.0, 800.0, 120.0);
        let inside = r(100.0, 610.0, 60.0, 20.0);
        let free = r(300.0, 300.0, 60.0, 20.0);
        assert_eq!(
            place_labels(&[inside, free], &[panel]),
            vec![None, Some(free.min)]
        );
        // Ukryty nie spycha innych; zepchnięty pod panel też znika.
        let above = r(100.0, 560.0, 60.0, 20.0);
        let pushed = r(100.0, 565.0, 60.0, 20.0);
        let out = place_labels(&[inside, above, pushed], &[panel]);
        assert_eq!(out[0], None);
        assert_eq!(out[1], Some(above.min));
        assert_eq!(out[2], Some(egui::pos2(100.0, 582.0)));
        let low = r(100.0, 579.0, 60.0, 20.0);
        let pushed_more = r(100.0, 580.0, 60.0, 20.0);
        let out = place_labels(&[low, pushed_more], &[panel]);
        assert_eq!(out[0], Some(low.min));
        assert_eq!(out[1], None);
    }
}
