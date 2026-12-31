//! Miarki i łuki (etap 11): nakładka łuku i pasm zasięgu statku, linie do celów z numerem
//! zasięgu, wolna miarka (dwa kliknięcia) i linijka zasięgu 1-3 przykładana do krawędzi maty.
//!
//! Podgląd łuku broni widzą obaj gracze. Pozostałe miarki są lokalne.
//! Osobne narzędzie rozstawiania satelitów przekazuje kliknięcie
//! jako akcję do sesji. Przycisk "Show opponent" wysyła linie ramkami
//! `Signal::Segment` (krok 10b.5), które oba programy rysują przez kilka sekund. Miarki mierzą
//! tylko to, co stoi na stole (bez pozycji po ruchu). Łuki włącza menu statku (sekcja
//! `Measure`, [`measure_section`]).
//!
//! Podział: [`Measure`] to stan narzędzi; funkcje `*_overlay`/`*_line`/[`edge_ruler`]/
//! [`show_signals`] liczą z `GameState` to, co narysować (w mm rdzenia), bez Bevy; systemy na
//! dole tylko rysują (gizmo, napisy egui) i czytają kliknięcia. Nowy interfejs może wziąć samą
//! logikę. Zasięgi i łuki liczy rdzeń (`icewing_core::rules::targeting`).
//!
//! Nakładka z silnika (UI-P, P-D8): [`auto_overlay`] liczy ze stanu konsoli i gry, co pokazać
//! bez klikania w `Measure`: uzbrojony atak = łuk broni z wypełnionymi pasmami 1/2/3
//! ([`AutoOverlay::Bands`]), wybór celu akcji = sam okrąg granicy zasięgu
//! ([`AutoOverlay::Limit`]). Bez linii do celów i bez numerów zasięgu przy wrogach (legalność
//! orzeka rdzeń przy kliknięciu celu). Automat ma pierwszeństwo: gdy jest, ręczne miarki się nie
//! rysują. Pasma to siatki budowane raz na (rozmiar bazy, wycinek, pasmo), materiał `unlit`
//! nad matą i pod podstawkami; nakładka nie bierze kliknięć (stół trafia statki własną
//! geometrią).

use bevy::asset::RenderAssetUsages;
use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use icewing_core::action::{Action, ShipAction};
use icewing_core::geometry::{BaseSize, ObjectId, Pose};
use icewing_core::rules::mission::{self, Scenario};
use icewing_core::rules::{
    self, ArcKind, MAX_RANGE, Point, RANGE_BAND_UM, Sector, TurretFacing, Weapon, arc_edges,
    point_range, sector_cone, targets_in_arc,
};
use icewing_core::signal::Signal;
use icewing_core::state::{ActionKind, GameState, PlayerId, Ship as StateShip};

use crate::coords::{MAT_SIZE_MM, core_mm_to_bevy, pose_to_transform};
use crate::game::{Game, GameCmd, GameInbox, GameSet, Toast};
use crate::pointer::Pointers;
use crate::text as t;
use crate::ui2::console::{self, ConsoleExt, ConsoleState, Pick, Section, SectionCx, Tab};
use crate::ui2::hotkeys;
use crate::ui2::theme;
use crate::ui2::widgets::{self as w, Kind};

pub mod devices;
pub mod obstacles;
mod placement;
mod preview;
mod templates;
pub(crate) use preview::display_overlay;

/// Wysokość rysunku nad matą (mm), pod znacznikami wskazań.
const DRAW_Y: f32 = 2.8;
/// Wysokość powierzchni maty w Bevy (mm), ze stałej sceny (UI.7e).
const MAT_TOP_MM: f32 = crate::scene::MAT_SURFACE_Y;
/// Pasma nakładki z silnika: nad matą (bez migotania z nią), pod podstawką statku (3 mm).
const FILL_LIFT_MM: f32 = 0.5;
/// Linie granic nakładki z silnika: tuż nad pasmami, też pod podstawką.
const LINE_LIFT_MM: f32 = 0.7;
/// Próbek łuku pasma dookoła bazy (`Sector::Full`: zaokrąglone narożniki).
const FULL_STEPS: usize = 144;
/// Pasma rysowane wokół łuku (zasięg 1-3).
const RINGS: [u8; 3] = [1, 2, 3];
/// Próbek łuku pasma na wycinek.
const RING_STEPS: usize = 40;
/// Długość kreski podziałki linijki (mm).
const TICK_MM: f32 = 8.0;
/// Najwięcej linii do celów wysyłanych przeciwnikowi naraz (limit znaczników gracza to 8).
const MAX_SHOWN: usize = 6;

/// Narzędzie czekające na kliknięcia w stół.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    None,
    /// Wolna miarka: pierwszy punkt (µm) po pierwszym kliknięciu.
    Ruler {
        first: Option<Point>,
    },
    /// Linijka 1-3 przy krawędzi maty: jedno kliknięcie przy krawędzi.
    EdgeRuler,
    /// Narzędzie ważne tylko dla konkretnego kroku rozstawienia.
    Satellite {
        scenario: Scenario,
        index: usize,
        heading: i32,
    },
    /// Każda boja wymaga osobnego wskazania statku z Sensor Buoy Suite.
    Buoy {
        ship: ObjectId,
        heading: i32,
    },
    Reinforcement {
        ship: ObjectId,
        heading: i32,
    },
    /// Nowa przeszkoda z okna rozstawienia lub zmiana pozy po przeciągnięciu.
    Obstacle(obstacles::Grab),
    /// Środek utraconego ładunku. Obrót zachowany z rozstawienia.
    DropCache {
        index: u8,
        from: Pose,
    },
}

/// Stan miarek (lokalny).
#[derive(Resource, Debug, Default)]
pub struct Measure {
    pub(crate) templates: templates::Layout,
    /// Nakładka łuku statku; `ArcKind::Full` = pasma zasięgu dookoła.
    pub arc: Option<(ObjectId, ArcKind)>,
    pub tool: Tool,
    /// Wolna miarka: dwa punkty (µm).
    pub ruler: Option<(Point, Point)>,
    /// Linijka przy krawędzi: punkt na krawędzi (µm), od którego idzie w głąb maty.
    pub edge: Option<Point>,
    /// Narzędzie wzięło kliknięcie w tej klatce (stół je pomija niezależnie od kolejności
    /// systemów).
    pub consumed: bool,
    /// Rysunek w przestrzeni stołu wspólny dla linii, etykiet i sygnałów.
    pub(crate) cached_arc: Option<CachedArc>,
}

#[derive(Debug)]
pub(crate) struct CachedArc {
    key: (icewing_core::GameId, u64, ObjectId, ArcKind),
    overlay: Option<Overlay>,
}

/// Po rozstawieniu pomiary są częścią deklaracji ataku, akcji lub wyboru z karty.
pub fn free_measure(state: &GameState) -> bool {
    state.phase == icewing_core::state::Phase::Setup && !state.mission.finished()
}

impl Measure {
    /// Zasięgi i przesłonięcia zależą również od ruchu pozostałych obiektów.
    /// Każda zatwierdzona akcja, także cofnięcie, zmienia seq. Sam obrót
    /// kamery wymaga jedynie ponownego rzutowania zachowanych punktów.
    fn overlay(&mut self, state: &GameState) -> Option<&Overlay> {
        let (ship, arc) = self.arc?;
        let key = (state.game_id, state.seq, ship, arc);
        if self.cached_arc.as_ref().is_none_or(|c| c.key != key) {
            self.cached_arc = Some(CachedArc {
                key,
                overlay: arc_overlay(state, ship, arc),
            });
        }
        self.cached_arc.as_ref()?.overlay.as_ref()
    }

    fn clear_rulers(&mut self) {
        self.arc = None;
        self.ruler = None;
        self.edge = None;
        if matches!(self.tool, Tool::Ruler { .. } | Tool::EdgeRuler) {
            self.tool = Tool::None;
        }
    }

    /// Narzędzie bierze kliknięcia stołu (stół ich wtedy nie używa do wyboru statków).
    pub fn captures_clicks(&self) -> bool {
        self.tool != Tool::None || self.templates.held()
    }

    /// Kliknięcie w stół w punkcie `p` (µm) przy aktywnym narzędziu.
    pub fn click(&mut self, p: Point) {
        match self.tool {
            Tool::None
            | Tool::Satellite { .. }
            | Tool::Reinforcement { .. }
            | Tool::Buoy { .. }
            | Tool::DropCache { .. }
            | Tool::Obstacle(_) => {}
            Tool::Ruler { first: None } => self.tool = Tool::Ruler { first: Some(p) },
            Tool::Ruler { first: Some(a) } => {
                self.ruler = Some((a, p));
                self.tool = Tool::None;
            }
            Tool::EdgeRuler => {
                self.edge = Some(p);
                self.tool = Tool::None;
            }
        }
    }

    /// Włącza albo wyłącza nakładkę łuku `arc` statku `ship`.
    pub fn toggle_arc(&mut self, ship: ObjectId, arc: ArcKind) {
        self.arc = if self.arc == Some((ship, arc)) {
            None
        } else {
            Some((ship, arc))
        };
    }

    pub fn clear(&mut self) {
        *self = Measure::default();
    }

    pub fn is_empty(&self) -> bool {
        self.arc.is_none() && self.ruler.is_none() && self.edge.is_none() && self.templates.empty()
    }
}

// --- Logika: co narysować (mm rdzenia) -------------------------------------------------------

/// Rodzaj linii pomiaru (kolor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// Cel w łuku i zasięgu 1-3.
    Target,
    /// Jak `Target`, w pasie bullseye.
    Bullseye,
    /// Linia przez przeszkodę.
    Obstructed,
    /// Miarka i linijka.
    Ruler,
}

/// Odcinek z napisem (mm rdzenia).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub a: Vec2,
    pub b: Vec2,
    pub label: String,
    pub kind: LineKind,
}

/// Nakładka łuku: pasma zasięgu (łamane), linie łuku od bazy i linie do celów.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Overlay {
    pub rings: Vec<(u8, Vec<Vec2>)>,
    pub edges: Vec<(Vec2, Vec2)>,
    pub lines: Vec<Line>,
}

fn mm(p: Point) -> Vec2 {
    Vec2::new(p.x as f32 / 1000.0, p.y as f32 / 1000.0)
}

/// Wypełnienie żetonu z dokładnie tych samych wielokątów co pole kolizji.
pub(crate) fn token_mesh(shape: &icewing_core::geometry::Shape) -> Mesh {
    let mut pos = Vec::new();
    let mut idx = Vec::new();
    for part in shape.parts() {
        let start = pos.len() as u32;
        pos.extend(part.points().iter().map(|p| [p.x as f32, 0., -p.y as f32]));
        for i in start + 2..pos.len() as u32 {
            idx.extend([start, i - 1, i]);
        }
    }
    let normals = vec![[0.0, 1.0, 0.0]; pos.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(idx))
}

fn um(p: Vec2) -> Point {
    Point {
        x: (p.x * 1000.0).round() as i32,
        y: (p.y * 1000.0).round() as i32,
    }
}

/// Układ statku: punkt lokalny (`x` w prawo, `y` do przodu, mm) w mm rdzenia.
struct Frame {
    c: (f64, f64),
    sin: f64,
    cos: f64,
}

impl Frame {
    fn of(ship: &StateShip) -> Self {
        Self::at(ship.pose)
    }
    fn at(pose: Pose) -> Self {
        let h = f64::from(pose.heading).to_radians() / 1000.0;
        Frame {
            c: (pose.x_mm(), pose.y_mm()),
            sin: h.sin(),
            cos: h.cos(),
        }
    }

    fn world(&self, x: f64, y: f64) -> Vec2 {
        Vec2::new(
            (self.c.0 + x * self.cos + y * self.sin) as f32,
            (self.c.1 - x * self.sin + y * self.cos) as f32,
        )
    }
}

fn seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let d = (b.0 - a.0, b.1 - a.1);
    let len2 = d.0 * d.0 + d.1 * d.1;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * d.0 + (p.1 - a.1) * d.1) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = (a.0 + d.0 * t, a.1 + d.1 * t);
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt()
}

/// Punkt promienia od środka bazy pod kątem `deg` (lokalnie), w odległości `r` mm od krawędzi
/// łuku `edges` (bisekcja: za krawędzią bazy odległość rośnie wzdłuż promienia).
fn ray_at(deg: f64, half: f64, edges: &[(f64, f64, f64, f64)], r: f64) -> (f64, f64) {
    let d = (deg.to_radians().sin(), deg.to_radians().cos());
    let exit = half / d.0.abs().max(d.1.abs());
    let dist = |t: f64| {
        let p = (d.0 * t, d.1 * t);
        edges
            .iter()
            .map(|e| seg_dist(p, (e.0, e.1), (e.2, e.3)))
            .fold(f64::INFINITY, f64::min)
    };
    let (mut lo, mut hi) = (exit, exit + r + 2.0 * half);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if dist(mid) < r {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (d.0 * lo, d.1 * lo)
}

/// Odległość końca pasma `r` od bazy (mm).
fn band_mm(r: u8) -> f64 {
    f64::from(r) * RANGE_BAND_UM as f64 / 1000.0
}

/// Krawędzie łuku jako `(ax, ay, bx, by)` (lokalnie, mm).
fn local_edges(sector: Sector, size: BaseSize) -> Vec<(f64, f64, f64, f64)> {
    arc_edges(sector, size)
        .iter()
        .map(|(a, b)| (a.x, a.y, b.x, b.y))
        .collect()
}

/// Łamana punktów wycinka w odległości `r` mm od jego krawędzi łuku (lokalnie, mm): `r = 0` to
/// brzeg bazy. Bullseye: odcinek w poprzek pasa.
fn sector_ring(sector: Sector, size: BaseSize, r: f64) -> Vec<(f64, f64)> {
    let half = size.mm() / 2.0;
    if sector == Sector::Bullseye {
        let w = rules::BULLSEYE_WIDTH_MM / 2.0;
        return vec![(-w, half + r), (w, half + r)];
    }
    let edges = local_edges(sector, size);
    let (dir, spread) = sector_cone(sector, size).unwrap_or((0.0, 180.0));
    let steps = if sector == Sector::Full {
        FULL_STEPS
    } else {
        RING_STEPS
    };
    (0..=steps)
        .map(|i| dir - spread + 2.0 * spread * i as f64 / steps as f64)
        .map(|a| ray_at(a, half, &edges, r))
        .collect()
}

/// Pasma zasięgu i linie łuku jednego wycinka (lokalnie, mm).
fn sector_shapes(sector: Sector, size: BaseSize, (min, max): (u8, u8)) -> (Vec<Ring>, Vec<Seg>) {
    let half = size.mm() / 2.0;
    let edges = local_edges(sector, size);
    let first = min.max(1);
    let last = max.min(rules::MAX_RANGE);
    if first > last {
        return (vec![], vec![]);
    }
    let near = band_mm(first - 1);
    let far = band_mm(last);
    let rings = (first..=last)
        .map(|r| (r, sector_ring(sector, size, band_mm(r))))
        .collect();
    if sector == Sector::Bullseye {
        let w = rules::BULLSEYE_WIDTH_MM / 2.0;
        return (
            rings,
            vec![
                ((-w, half + near), (-w, half + far)),
                ((w, half + near), (w, half + far)),
            ],
        );
    }
    let (dir, spread) = sector_cone(sector, size).unwrap_or((0.0, 180.0));
    let mut lines = Vec::new();
    if sector != Sector::Full {
        for a in [dir - spread, dir + spread] {
            lines.push((ray_at(a, half, &edges, near), ray_at(a, half, &edges, far)));
        }
    }
    (rings, lines)
}

type Seg = ((f64, f64), (f64, f64));
/// Pasmo zasięgu: numer i łamana (lokalnie, mm).
type Ring = (u8, Vec<(f64, f64)>);

/// Napis zasięgu: `R2`, przy przesłonięciu `R2 obstructed`.
fn range_label(range: u8, obstructed: bool) -> String {
    if obstructed {
        format!("R{range} {}", t::OBSTRUCTED)
    } else {
        format!("R{range}")
    }
}

/// Nakładka łuku `arc` statku `ship`: pasma 1-3, linie łuku i linie do statków przeciwnika
/// w łuku i zasięgu 1-3 (przy `ArcKind::Full` do wszystkich statków w zasięgu 0-3).
pub fn arc_overlay(state: &GameState, ship: ObjectId, arc: ArcKind) -> Option<Overlay> {
    let me = state.ship(ship)?;
    let frame = Frame::of(me);
    let mut out = Overlay::default();
    for sector in arc.sectors(me.turret) {
        let (rings, edges) = sector_shapes(sector, me.size, (1, 3));
        for (r, pts) in rings {
            out.rings
                .push((r, pts.iter().map(|p| frame.world(p.0, p.1)).collect()));
        }
        for (a, b) in edges {
            out.edges
                .push((frame.world(a.0, a.1), frame.world(b.0, b.1)));
        }
    }
    let full = arc == ArcKind::Full;
    for tg in targets_in_arc(state, ship, arc) {
        let enemy = state
            .unit_owner(tg.target)
            .is_some_and(|owner| owner != me.owner);
        let (Some(range), Some((a, b))) = (tg.range, tg.closest_points) else {
            continue;
        };
        if !tg.in_arc || range > 3 || !(enemy || full) {
            continue;
        }
        let obstructed = !tg.obstructed_by.is_empty();
        out.lines.push(Line {
            a: mm(a),
            b: mm(b),
            label: range_label(range, obstructed),
            kind: if obstructed {
                LineKind::Obstructed
            } else if tg.bullseye && !full {
                LineKind::Bullseye
            } else {
                LineKind::Target
            },
        });
    }
    Some(out)
}

/// Napis odległości: `R2 (153 mm)`, dalej niż 5: `beyond R5 (612 mm)`.
pub fn distance_label(d_um: i64, range: Option<u8>) -> String {
    let mm = (d_um as f64 / 1000.0).round();
    match range {
        Some(r) => format!("R{r} ({mm} mm)"),
        None => format!("{} R{MAX_RANGE} ({mm} mm)", t::BEYOND),
    }
}

/// Wolna miarka między dwoma punktami (µm).
pub fn ruler_line(a: Point, b: Point) -> Line {
    let (d, range) = point_range(a, b);
    Line {
        a: mm(a),
        b: mm(b),
        label: distance_label(d, range),
        kind: LineKind::Ruler,
    }
}

/// Linijka 1-3 przy krawędzi maty: punkt `p` (µm) rzutowany na najbliższą krawędź, linijka
/// prostopadle w głąb maty. Zwraca odcinek (mm) i podziałkę: koniec pasma i jego numer.
pub fn edge_ruler(p: Point) -> (Vec2, Vec2, Vec<(Vec2, u8)>) {
    let half = MAT_SIZE_MM / 2.0;
    let q = mm(p).clamp(Vec2::splat(-half), Vec2::splat(half));
    // Najbliższa krawędź: (punkt na krawędzi, kierunek w głąb).
    let options = [
        (Vec2::new(-half, q.y), Vec2::X, q.x + half),
        (Vec2::new(half, q.y), -Vec2::X, half - q.x),
        (Vec2::new(q.x, -half), Vec2::Y, q.y + half),
        (Vec2::new(q.x, half), -Vec2::Y, half - q.y),
    ];
    let (start, dir, _) = options
        .into_iter()
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .unwrap_or((Vec2::ZERO, Vec2::Y, 0.0));
    let band = RANGE_BAND_UM as f32 / 1000.0;
    let ticks = RINGS
        .iter()
        .map(|r| (start + dir * band * f32::from(*r), *r))
        .collect();
    (start, start + dir * band * 3.0, ticks)
}

/// Linie do pokazania przeciwnikowi (`Signal::Segment`, µm): linie do celów nakładki (najwyżej
/// [`MAX_SHOWN`]), miarka i linijka przy krawędzi.
pub fn show_signals(state: &GameState, m: &mut Measure) -> Vec<Signal> {
    if !free_measure(state) {
        return Vec::new();
    }
    let seg = |a: Vec2, b: Vec2| {
        let (a, b) = (um(a), um(b));
        Signal::Segment {
            ax: a.x,
            ay: a.y,
            bx: b.x,
            by: b.y,
        }
    };
    let mut out = Vec::new();
    if let Some(o) = m.overlay(state) {
        out.extend(o.lines.iter().take(MAX_SHOWN).map(|l| seg(l.a, l.b)));
    }
    if let Some((a, b)) = m.ruler {
        out.push(seg(mm(a), mm(b)));
    }
    if let Some(p) = m.edge {
        let (a, b, _) = edge_ruler(p);
        out.push(seg(a, b));
    }
    out
}

/// Łuki do wyboru w menu statku: łuki jego broni (bez powtórzeń, w kolejności z karty) i pełny
/// zasięg dookoła.
pub fn ship_arcs(ship: &StateShip) -> Vec<ArcKind> {
    let mut out: Vec<ArcKind> = Vec::new();
    for (_, w) in rules::weapons(ship) {
        if !out.contains(&w.arc) {
            out.push(w.arc);
        }
    }
    if out.is_empty() {
        out.push(ArcKind::Front);
    }
    out.push(ArcKind::Full);
    out
}

/// Broń ataku na `target`: wybrana przez gracza (`chosen`), a bez wyboru pierwsza broń główna,
/// która ma cel w łuku i zasięgu (rdzeń sprawdza ją jeszcze raz; bez takiej broni pierwszy łuk
/// broni głównej, żeby odrzucenie podało powód).
pub fn pick_weapon(
    state: &GameState,
    ship: ObjectId,
    target: ObjectId,
    chosen: Option<Weapon>,
) -> Weapon {
    let Some(s) = state.ship(ship) else {
        return Weapon::default();
    };
    // Wybór z konsoli liczy się tylko, gdy to broń tego statku (wybór z innego statku przepada).
    if let Some(w) = chosen.filter(|w| rules::weapon(s, *w).is_some()) {
        return w;
    }
    rules::weapons(s)
        .into_iter()
        .map(|(w, _)| w)
        .filter(|w| matches!(w, Weapon::Primary { .. }))
        .find(|w| rules::declare(state, ship, target, *w).is_ok())
        .unwrap_or_default()
}

/// Nazwa łuku na przycisku.
pub fn arc_label(arc: ArcKind) -> &'static str {
    match arc {
        ArcKind::Front => "Front",
        ArcKind::Rear => "Rear",
        ArcKind::Left => "Left",
        ArcKind::Right => "Right",
        ArcKind::FullFront => "Full front",
        ArcKind::FullRear => "Full rear",
        ArcKind::Bullseye => "Bullseye",
        ArcKind::SingleTurret => "Turret",
        ArcKind::DoubleTurret => "Double turret",
        ArcKind::Full => "Range 1-3",
    }
}

/// Łuk z nazwy w skrypcie: nazwy z danych kart (`Front Arc` ...) albo `Range`.
pub fn parse_arc(name: &str) -> Option<ArcKind> {
    match name {
        "Range" | "Full" => Some(ArcKind::Full),
        other => ArcKind::parse(other),
    }
}

// --- Nakładka z silnika (P-D8) ---------------------------------------------------------------

/// Nakładka zasięgu, którą pokazuje silnik (bez klikania w `Measure`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoOverlay {
    /// Pasma broni lub zdolności, bez wskazywania celów.
    Bands {
        ship: ObjectId,
        sectors: Vec<Sector>,
        range: (u8, u8),
    },
    /// Sam okrąg granicy zasięgu dookoła statku, bez pasm; `bullseye_max` = dalszy zasięg
    /// w pasie bullseye (zagłuszenie).
    Limit {
        ship: ObjectId,
        range: rules::ActionRange,
    },
}

impl AutoOverlay {
    pub fn ship(&self) -> ObjectId {
        match *self {
            AutoOverlay::Bands { ship, .. } | AutoOverlay::Limit { ship, .. } => ship,
        }
    }
}

/// Nazwa nakładki w kroku skryptu `ExpectOverlay`: `none`, `bands`, `limit`.
pub fn overlay_name(o: Option<AutoOverlay>) -> &'static str {
    match o {
        None => "none",
        Some(AutoOverlay::Bands { .. }) => "bands",
        Some(AutoOverlay::Limit { .. }) => "limit",
    }
}

/// Wybór celu może się zdezaktualizować w tej samej fazie, np. gdy
/// druga strona zamknie okno karty. Sprawdzamy źródło, bez szukania
/// dostępnego celu i bez podpowiadania, czy którykolwiek jest w zasięgu.
pub fn pick_window(st: &GameState, me: PlayerId, pick: Pick) -> bool {
    let id = pick.ship();
    if st.unit_owner(id) != Some(me) || st.mission.finished() || st.attack.is_some() {
        return false;
    }
    let probe = match pick {
        Pick::Attack(ship) | Pick::CardAttack { ship, .. } => Action::Engage {
            ship,
            target: ship,
            weapon: match pick {
                Pick::CardAttack { card, .. } => Weapon::Card { card },
                _ => Weapon::default(),
            },
        },
        Pick::Action {
            ship,
            kind: ActionKind::Coordinate,
            difficulty,
        } => {
            // Stres lub zmiana koloru może unieważnić tylko jedną z dwóch
            // koordynacji. Nie przełączamy trwającego wyboru na inną akcję.
            if rules::action_difficulty(st, ship, ActionKind::Coordinate, difficulty) != difficulty
            {
                return false;
            }
            Action::PerformAction {
                ship,
                action: ShipAction::CoordinateNoTarget,
                difficulty,
            }
        }
        Pick::Action {
            ship,
            kind,
            difficulty,
        } => {
            let Some(actor) = st.ship(ship) else {
                return false;
            };
            let Some(action) = crate::tokens_ui::actions_for(kind, Some(ship), actor)
                .into_iter()
                .next()
            else {
                return false;
            };
            return rules::validate_live(
                st,
                me,
                &Action::PerformAction {
                    ship,
                    action,
                    difficulty,
                },
            )
            .is_ok();
        }
    };
    rules::validate_live(st, me, &probe).is_ok() && rules::validate(st, me, &probe).is_ok()
}

pub fn session_overlay(session: &icewing_net::Session, cs: &ConsoleState) -> Option<AutoOverlay> {
    if session.manual().is_some() {
        return None;
    }
    let st = session.state();
    if session.is_live_game()
        && !cs.ability.active
        && st.attack.is_none()
        && let Some(pick) = cs.pick
        && !pick_window(st, session.me(), pick)
    {
        return None;
    }
    auto_overlay(st, cs)
}

/// Nakładka ze stanu konsoli i gry. Uzbrojony atak:
/// łuk broni wybranej w konsoli, a bez wyboru (`Auto`) łuk pierwszej broni statku (statek bez
/// broni: przód). Wybór celu akcji: granica zasięgu tej akcji
/// ([`rules::action_range`]). Rozbrojenie (deklaracja, `Esc`, zmiana statku, fazy,
/// kolejki) zdejmuje wybór w konsoli, więc nakładka gaśnie razem z nim.
pub fn auto_overlay(state: &GameState, cs: &ConsoleState) -> Option<AutoOverlay> {
    if state.devices.choice.is_some() {
        return None;
    }
    if cs.ability.active {
        let rules::ability::TargetMeasure {
            ship,
            sectors,
            range,
        } = rules::ability::target_measure(state)?;
        if sectors.is_empty() {
            return Some(AutoOverlay::Limit {
                ship,
                range: rules::ActionRange {
                    max: range?.1,
                    bullseye_max: None,
                    ..Default::default()
                },
            });
        }
        return Some(AutoOverlay::Bands {
            ship,
            sectors,
            range: range.unwrap_or((1, 3)),
        });
    }
    if let Some(a) = &state.attack {
        return attack_bands(state, a.attacker, Some(a.weapon), true);
    }
    match cs.pick? {
        Pick::CardAttack { ship, card } => {
            attack_bands(state, ship, Some(Weapon::Card { card }), false)
        }
        Pick::Attack(ship) => attack_bands(
            state,
            ship,
            cs.weapon.filter(|w| matches!(w, Weapon::Primary { .. })),
            false,
        ),
        Pick::Action { ship, kind, .. } => Some(AutoOverlay::Limit {
            ship,
            range: rules::action_range(state, ship, kind)?,
        }),
    }
}

/// Wspólna geometria dla wyboru broni po obu stronach i zadeklarowanego ataku.
fn attack_bands(
    state: &GameState,
    ship: ObjectId,
    weapon: Option<Weapon>,
    declared: bool,
) -> Option<AutoOverlay> {
    if state.devices.remote(ship).is_some_and(|d| d.kind.is_team()) {
        return Some(AutoOverlay::Bands {
            ship,
            sectors: vec![Sector::Front],
            range: (1, 2),
        });
    }
    let s = state.ship(ship)?;
    let stats = match weapon {
        Some(w @ Weapon::Card { .. }) if !declared => Some(rules::weapon(s, w)?),
        Some(w) => rules::weapon(s, w),
        None => rules::weapons(s)
            .into_iter()
            .find_map(|(w, stats)| matches!(w, Weapon::Primary { .. }).then_some(stats)),
    };
    Some(AutoOverlay::Bands {
        ship,
        sectors: stats.map_or(ArcKind::Front, |w| w.arc).sectors(s.turret),
        range: stats.map_or((1, 3), |w| (w.min_range.max(1), w.max_range)),
    })
}

/// Co narysować dla nakładki z silnika (mm rdzenia, bez Bevy).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AutoShape {
    /// Wypełnione pasma: wycinek i numer pasma (siatki z [`band_mesh`], ułożone pozą statku).
    pub fills: Vec<(Sector, u8)>,
    /// Linie granic: łamane.
    pub outlines: Vec<Vec<Vec2>>,
    pub excluded: Vec<Vec2>,
    /// Numery przy krawędzi łuku (pasma) albo przy granicy (zasięg graniczny).
    pub labels: Vec<(Vec2, u8)>,
}

/// Rysunek nakładki `o`: pasma przy łuku z kierunkiem wieżyczki ze stanu; `None` bez statku.
pub fn auto_shape(state: &GameState, o: AutoOverlay) -> Option<AutoShape> {
    if let Some(d) = state.devices.remote(o.ship()).filter(|d| d.kind.is_team()) {
        let frame = Frame::at(d.pose);
        let mut shape = AutoShape::default();
        for r in 1..=2 {
            shape.fills.push((Sector::Front, r));
            shape.outlines.push(
                team_ring(band_mm(r))
                    .into_iter()
                    .map(|(x, y)| frame.world(x, y))
                    .collect(),
            );
            let (x, y) = team_point(
                icewing_core::geometry::device::COMMANDO_HALF_ARC,
                band_mm(r) - 50.,
            );
            shape.labels.push((frame.world(x, y), r));
        }
        for sign in [-1., 1.] {
            let a = sign * icewing_core::geometry::device::COMMANDO_HALF_ARC;
            let (x, y) = team_point(a, 200.);
            shape
                .outlines
                .push(vec![frame.world(0., 0.), frame.world(x, y)]);
        }
        return Some(shape);
    }
    let me = state.ship(o.ship())?;
    let frame = Frame::of(me);
    let world = |p: &(f64, f64)| frame.world(p.0, p.1);
    let half = me.size.mm() / 2.0;
    let mut out = AutoShape::default();
    match o {
        AutoOverlay::Bands { sectors, range, .. } => {
            for sector in sectors {
                let (rings, edges) = sector_shapes(sector, me.size, range);
                if let Some((first, _)) = rings.first()
                    && *first > 1
                {
                    let inner = sector_ring(sector, me.size, band_mm(*first - 1));
                    out.outlines.push(inner.iter().map(world).collect());
                }
                for (r, pts) in rings {
                    out.fills.push((sector, r));
                    out.outlines.push(pts.iter().map(world).collect());
                    let mid = band_mm(r) - band_mm(1) / 2.0;
                    let p = match sector_cone(sector, me.size) {
                        Some((dir, spread)) => {
                            ray_at(dir + spread, half, &local_edges(sector, me.size), mid)
                        }
                        None if sector == Sector::Bullseye => {
                            (rules::BULLSEYE_WIDTH_MM / 2.0 + 8.0, half + mid)
                        }
                        None => ray_at(90.0, half, &local_edges(sector, me.size), mid),
                    };
                    out.labels.push((world(&p), r));
                }
                for (a, b) in edges {
                    out.outlines.push(vec![world(&a), world(&b)]);
                }
            }
        }
        AutoOverlay::Limit {
            range:
                rules::ActionRange {
                    max,
                    bullseye_max,
                    conditional,
                    exclude_one,
                    beyond_three_only,
                    unlimited,
                },
            ..
        } => {
            if let Some(extra) = conditional {
                let ring = sector_ring(Sector::Full, me.size, band_mm(extra));
                for segment in ring.windows(2).step_by(2) {
                    out.outlines.push(segment.iter().map(world).collect());
                }
                let edges = local_edges(Sector::Full, me.size);
                out.labels
                    .push((world(&ray_at(0.0, half, &edges, band_mm(extra))), extra));
            }
            if exclude_one || beyond_three_only {
                out.excluded = sector_ring(
                    Sector::Full,
                    me.size,
                    band_mm(if beyond_three_only { 3 } else { 1 }),
                )
                .iter()
                .map(world)
                .collect();
            }
            if unlimited {
                return Some(out);
            }
            let ring = sector_ring(Sector::Full, me.size, band_mm(max));
            out.outlines.push(ring.iter().map(world).collect());
            if let Some(far) = bullseye_max.filter(|far| *far > max) {
                let w = rules::BULLSEYE_WIDTH_MM / 2.0;
                let (near, far) = (half + band_mm(max), half + band_mm(far));
                out.outlines.push(
                    [(-w, near), (-w, far), (w, far), (w, near)]
                        .iter()
                        .map(world)
                        .collect(),
                );
            }
            let edges = local_edges(Sector::Full, me.size);
            out.labels.push((
                world(&ray_at(
                    if max > 3 { 0.0 } else { 90.0 },
                    half,
                    &edges,
                    band_mm(max),
                )),
                max,
            ));
        }
    }
    Some(out)
}

/// Siatka pasma `r` wycinka (lokalnie: Bevy `x` w prawo, `-z` do przodu, `y = 0`): pas między
/// granicą pasma `r - 1` (dla 1: brzeg bazy) a granicą pasma `r`.
pub fn band_mesh(sector: Sector, size: BaseSize, r: u8) -> Mesh {
    let inner = sector_ring(sector, size, band_mm(r.saturating_sub(1)));
    let outer = sector_ring(sector, size, band_mm(r));
    between_rings(&inner, &outer)
}

fn team_point(deg: f64, radius: f64) -> (f64, f64) {
    let edges: Vec<_> = rules::team_arc_edges()
        .into_iter()
        .map(|(a, b)| (a.x, a.y, b.x, b.y))
        .collect();
    ray_at(deg, 15.1, &edges, radius)
}

fn team_ring(radius: f64) -> Vec<(f64, f64)> {
    let half = icewing_core::geometry::device::COMMANDO_HALF_ARC;
    (-44..=44)
        .map(|i| team_point(half * f64::from(i) / 44., radius))
        .collect()
}

fn between_rings(inner: &[(f64, f64)], outer: &[(f64, f64)]) -> Mesh {
    let n = inner.len().min(outer.len());
    let mut pos = Vec::with_capacity(2 * n);
    for (a, b) in inner.iter().zip(outer) {
        pos.push([a.0 as f32, 0.0, -a.1 as f32]);
        pos.push([b.0 as f32, 0.0, -b.1 as f32]);
    }
    let mut idx: Vec<u32> = Vec::with_capacity(6 * n);
    for i in 0..n.saturating_sub(1) as u32 {
        let (a, b, c, d) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        idx.extend([a, b, c, c, b, d]);
    }
    let normals = vec![[0.0, 1.0, 0.0]; pos.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(idx))
}

/// Sekcja `Measure` menu statku: przyciski łuków, miarki i "Show opponent" (obrót wieżyczki
/// jest w zakładce `Attack`, [`turret_section`]). Zwraca polecenia gry (sygnały).
pub fn measure_section(
    ui: &mut egui::Ui,
    state: &GameState,
    id: ObjectId,
    m: &mut Measure,
    out: &mut Vec<GameCmd>,
) {
    let Some(ship) = state.ship(id) else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for arc in ship_arcs(ship) {
            let on = m.arc == Some((id, arc));
            if ui
                .selectable_label(on, arc_label(arc))
                .on_hover_text(if arc == ArcKind::Full {
                    t::MEASURE_FULL_HINT
                } else {
                    t::MEASURE_HINT
                })
                .clicked()
            {
                m.toggle_arc(id, arc);
            }
        }
    });
    tools_row(ui, state, m, out);
}

/// Rząd `Turret:` w zakładce `Attack` własnego statku z wieżyczką (P-D8: przeniesiony
/// z `Measure`). Klik w inny kierunek proponuje `RotateTurret`; odmowa zasad = toast.
fn turret_section(world: &mut World, ui: &mut egui::Ui, sc: &SectionCx) {
    console::with_ctx(world, |cx| {
        let Some(ship) = cx.s.state().ship(sc.ship) else {
            return;
        };
        let facing = ship.turret;
        let directions = TurretFacing::for_ship(ship);
        let th = theme::of(ui);
        ui.label(w::caption_text(ui, t::TURRET));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(th.sp.xs, th.sp.xs);
            for &f in directions {
                let b = w::button(Kind::Secondary, t::turret_name(f))
                    .small()
                    .selected(facing == f);
                if ui.add(b).clicked() && facing != f {
                    cx.propose(Action::RotateTurret {
                        ship: sc.ship,
                        facing: f,
                    });
                }
            }
        });
    });
}

/// Kierunek początkowy podczas rozstawienia. Późniejsze obroty należą
/// do paska akcji lub programu karty.
fn turret_visible(world: &World, sc: &SectionCx) -> bool {
    sc.own
        && world
            .resource::<Game>()
            .session
            .as_ref()
            .filter(|s| !s.is_live_game() || rules::setup_window(s.state(), s.me(), sc.ship))
            .map(|s| s.state())
            .filter(|st| st.phase == icewing_core::state::Phase::Setup)
            .and_then(|st| st.ship(sc.ship))
            .is_some_and(rules::has_turret)
}

/// Przyciski miarek: wolna miarka, linijka przy krawędzi, pokaż przeciwnikowi, wyczyść.
pub fn tools_row(ui: &mut egui::Ui, state: &GameState, m: &mut Measure, out: &mut Vec<GameCmd>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if free_measure(state) && m.templates.game_active() && m.tool == Tool::None {
            m.templates.menu(ui);
        }
        let ruler = matches!(m.tool, Tool::Ruler { .. });
        if ui
            .selectable_label(ruler, t::RULER)
            .on_hover_text(t::RULER_HINT)
            .clicked()
        {
            m.tool = if ruler {
                Tool::None
            } else {
                Tool::Ruler { first: None }
            };
        }
        let edge = m.tool == Tool::EdgeRuler;
        if ui
            .selectable_label(edge, t::EDGE_RULER)
            .on_hover_text(t::EDGE_RULER_HINT)
            .clicked()
        {
            m.tool = if edge { Tool::None } else { Tool::EdgeRuler };
        }
        let can_show = free_measure(state)
            && (m.ruler.is_some()
                || m.edge.is_some()
                || m.overlay(state).is_some_and(|o| !o.lines.is_empty()));
        if ui
            .add_enabled(can_show, egui::Button::new(t::SHOW_OPPONENT))
            .on_hover_text(t::SHOW_OPPONENT_HINT)
            .clicked()
        {
            out.extend(show_signals(state, m).into_iter().map(GameCmd::Signal));
        }
        if ui
            .add_enabled(!m.is_empty(), egui::Button::new(t::CLEAR))
            .clicked()
        {
            m.clear();
        }
    });
    match m.tool {
        Tool::Ruler { first: None } => {
            ui.weak(t::RULER_PICK_FIRST);
        }
        Tool::Ruler { first: Some(_) } => {
            ui.weak(t::RULER_PICK_SECOND);
        }
        Tool::EdgeRuler => {
            ui.weak(t::EDGE_RULER_PICK);
        }
        Tool::Satellite { .. } => {
            ui.weak(t::SATELLITE_SETUP);
        }
        Tool::Reinforcement { heading, .. } => {
            ui.label(format!(
                "Place reserve · Q / E to turn · {}°",
                heading / 1000
            ));
        }
        Tool::Buoy { .. } => {
            ui.weak(t::BUOY_SETUP);
        }
        Tool::Obstacle(_) => {
            ui.weak(t::OBSTACLE_SETUP);
        }
        Tool::DropCache { .. } => {
            ui.weak(t::DROP_CACHE);
        }
        Tool::None => {}
    }
}

// --- Rysowanie i wejście ---------------------------------------------------------------------

/// Linie miarek: grube, przed geometrią stołu.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct MeasureGizmos;

/// Linie granic nakładki z silnika: cienkie, z testem głębi (podstawki statków je zasłaniają).
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct AutoGizmos;

pub struct MeasurePlugin;

/// Najpierw sprawdź chwyt przeszkody, potem klik w pusty stół lub statek.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, SystemSet)]
pub struct ToolInput;

fn piece_lines() -> GizmoConfig {
    GizmoConfig {
        line: GizmoLineConfig {
            width: 1.5,
            ..default()
        },
        ..default()
    }
}

/// Widok transmisji korzysta wyłącznie z modeli i nadruków wystawionych
/// żetonów. Nie rejestruje zasobu Measure, podglądów ani obsługi wejścia.
pub(crate) fn observer_pieces(app: &mut App) {
    app.insert_gizmo_config(AutoGizmos, piece_lines())
        .add_systems(
            Update,
            (
                obstacles::sync,
                obstacles::outlines,
                devices::sync,
                devices::draw,
            )
                .chain()
                .in_set(crate::table::ObserverTableSet),
        );
}

impl Plugin for MeasurePlugin {
    fn build(&self, app: &mut App) {
        templates::install(app);
        app.init_resource::<Measure>()
            .init_resource::<AutoOverlayView>()
            .insert_gizmo_config(
                MeasureGizmos,
                GizmoConfig {
                    line: GizmoLineConfig {
                        width: 3.0,
                        ..default()
                    },
                    depth_bias: -1.0,
                    ..default()
                },
            )
            .insert_gizmo_config(AutoGizmos, piece_lines())
            .add_systems(
                Update,
                (
                    measure_clicks
                        .in_set(ToolInput)
                        .before(hotkeys::apply_cmds)
                        .run_if(crate::ui2::game_menu::table_input),
                    placement::sync,
                    obstacles::sync,
                    obstacles::outlines,
                    obstacles::draw,
                    devices::sync,
                    devices::draw,
                    preview::publish,
                    sync_auto_overlay,
                    draw_satellites,
                    draw_measure,
                    draw_auto,
                )
                    .chain()
                    .after(GameSet),
            )
            .add_systems(
                EguiPrimaryContextPass,
                (
                    measure_labels.after(crate::ui2::UiPanels),
                    auto_labels,
                    devices::labels,
                ),
            )
            // Zakładka `Measure` konsoli statku (krok UI.4).
            .add_console_section(Section {
                id: "measure",
                tab: Tab::Measure,
                order: 10,
                visible: |world, _| {
                    let game = world.resource::<Game>();
                    crate::manual::active(game) || game.state().is_some_and(free_measure)
                },
                ui: console_section,
            })
            // Obrót wieżyczki w zakładce `Attack` (P-D8), prawa kolumna obok ataku.
            .add_console_section(Section {
                id: "turret",
                tab: Tab::Attack,
                order: 20,
                visible: turret_visible,
                ui: turret_section,
            });
    }
}

/// Sekcja `Measure` w konsoli statku: ta sama treść co dawna sekcja menu statku.
fn console_section(world: &mut World, ui: &mut egui::Ui, sc: &SectionCx) {
    world.resource_scope(|world, mut m: Mut<Measure>| {
        console::with_ctx(world, |cx| {
            let mut out = Vec::new();
            measure_section(ui, cx.s.state(), sc.ship, &mut m, &mut out);
            cx.out.extend(out);
        });
    });
}

// --- Nakładka z silnika: rysowanie ------------------------------------------------------------

/// Pasmo nakładki z silnika na stole (encja z siatką pasma).
#[derive(Component)]
struct AutoBand;

/// Klucz rysunku: zmiana nakładki, pozy, rozmiaru albo wieżyczki = nowy rysunek.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AutoKey {
    overlay: AutoOverlay,
    pose: Pose,
    size: Option<BaseSize>,
    turret: TurretFacing,
}

type BandMeshKey = (Option<BaseSize>, Sector, u8);

/// Stan nakładki z silnika: siatki pasm budowane raz na (rozmiar bazy, wycinek, pasmo),
/// materiały pasm 1-3 i bieżący rysunek.
#[derive(Resource, Default)]
pub struct AutoOverlayView {
    meshes: Vec<(BandMeshKey, Handle<Mesh>)>,
    materials: Vec<Handle<StandardMaterial>>,
    key: Option<AutoKey>,
    /// Rysunek bieżącej nakładki (`None` = brak; ręczne miarki rysują się tylko wtedy).
    pub shape: Option<AutoShape>,
}

impl AutoOverlayView {
    /// Siatka pasma z pamięci; budowana przy pierwszym użyciu.
    fn mesh(
        &mut self,
        meshes: &mut Assets<Mesh>,
        size: Option<BaseSize>,
        sector: Sector,
        r: u8,
    ) -> Handle<Mesh> {
        let key = (size, sector, r);
        if let Some((_, h)) = self.meshes.iter().find(|(k, _)| *k == key) {
            return h.clone();
        }
        let h = meshes.add(match size {
            Some(size) => band_mesh(sector, size, r),
            None => between_rings(
                &team_ring(band_mm(r.saturating_sub(1))),
                &team_ring(band_mm(r)),
            ),
        });
        self.meshes.push((key, h.clone()));
        h
    }

    /// Materiał pasma `r` (1-3: krycie malejące).
    fn material(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        r: u8,
    ) -> Handle<StandardMaterial> {
        if self.materials.is_empty() {
            self.materials = RINGS
                .iter()
                .map(|r| {
                    materials.add(StandardMaterial {
                        base_color: band_fill(*r),
                        unlit: true,
                        alpha_mode: AlphaMode::Blend,
                        double_sided: true,
                        cull_mode: None,
                        ..default()
                    })
                })
                .collect();
        }
        let i = usize::from(r.clamp(1, 3) - 1);
        self.materials[i].clone()
    }
}

/// Kolor pasm i linii nakładki z silnika (sRGB, składowe <= 1: bloom ich nie wybiela).
const AUTO_RGB: [f32; 3] = [1.0, 0.42, 0.12];

/// Wypełnienie pasma `r`: krycie maleje z zasięgiem.
fn band_fill(r: u8) -> Color {
    let a = match r {
        1 => 0.30,
        2 => 0.20,
        _ => 0.12,
    };
    Color::srgba(AUTO_RGB[0], AUTO_RGB[1], AUTO_RGB[2], a)
}

fn auto_line_color() -> Color {
    Color::srgba(AUTO_RGB[0], AUTO_RGB[1], AUTO_RGB[2], 0.85)
}

/// Stawia albo zdejmuje pasma nakładki z silnika, gdy zmieni się klucz rysunku.
#[allow(clippy::too_many_arguments)] // zasoby systemu Bevy
fn sync_auto_overlay(
    mut commands: Commands,
    game: Res<Game>,
    console: Res<ConsoleState>,
    measure: Res<Measure>,
    pointers: Res<Pointers>,
    mut view: ResMut<AutoOverlayView>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    bands: Query<Entity, With<AutoBand>>,
) {
    let state = game.state();
    let overlay = game
        .session
        .as_ref()
        .filter(|s| s.manual().is_none())
        .and_then(|s| display_overlay(s, &console, &measure, &pointers));
    let key = state.zip(overlay).and_then(|(st, o)| {
        let (pose, size, turret) = if let Some(s) = st.ship(o.ship()) {
            (s.pose, Some(s.size), s.turret)
        } else {
            let d = st.devices.remote(o.ship()).filter(|d| d.kind.is_team())?;
            (d.pose, None, TurretFacing::default())
        };
        Some(AutoKey {
            overlay: o,
            pose,
            size,
            turret,
        })
    });
    if key == view.key {
        return;
    }
    for e in &bands {
        commands.entity(e).despawn();
    }
    view.key = key;
    view.shape = state
        .zip(view.key.as_ref())
        .and_then(|(st, k)| auto_shape(st, k.overlay.clone()));
    let Some((pose, size)) = view.key.as_ref().map(|k| (k.pose, k.size)) else {
        return;
    };
    let mut tf = pose_to_transform(pose.x, pose.y, pose.heading);
    tf.translation.y = MAT_TOP_MM + FILL_LIFT_MM;
    let fills = view
        .shape
        .as_ref()
        .map(|s| s.fills.clone())
        .unwrap_or_default();
    for (sector, r) in fills {
        let mesh = view.mesh(&mut meshes, size, sector, r);
        let material = view.material(&mut materials, r);
        commands.spawn((
            Name::new("Pasmo zasięgu"),
            AutoBand,
            Mesh3d(mesh),
            MeshMaterial3d(material),
            tf,
            NotShadowCaster,
        ));
    }
}

/// Linie granic nakładki z silnika.
fn draw_auto(view: Res<AutoOverlayView>, mut g: Gizmos<AutoGizmos>) {
    let Some(shape) = &view.shape else {
        return;
    };
    let y = MAT_TOP_MM + LINE_LIFT_MM;
    if !shape.excluded.is_empty() {
        g.linestrip(
            shape.excluded.iter().map(|p| core_mm_to_bevy(p.x, p.y, y)),
            Color::srgb(1.0, 0.3, 0.2),
        );
    }
    for line in &shape.outlines {
        g.linestrip(
            line.iter().map(|p| core_mm_to_bevy(p.x, p.y, y)),
            auto_line_color(),
        );
    }
}

/// Numery pasm nakładki z silnika (egui, tło: pod panelami, nie bierze kliknięć).
fn auto_labels(
    mut contexts: EguiContexts,
    view: Res<AutoOverlayView>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<crate::camera::OrbitCamera>>,
) -> Result {
    let Some(shape) = &view.shape else {
        return Ok(());
    };
    if shape.labels.is_empty() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    if !theme::fonts_ready(ctx) {
        return Ok(());
    }
    let (scale, ppp) = (window.scale_factor(), ctx.pixels_per_point());
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("auto_overlay_labels"),
    ));
    let (camera, cam_t) = *camera;
    let col = egui::Color32::from_rgb(
        (AUTO_RGB[0] * 255.0) as u8,
        (AUTO_RGB[1] * 255.0) as u8,
        (AUTO_RGB[2] * 255.0) as u8,
    );
    let y = MAT_TOP_MM + LINE_LIFT_MM;
    for (p, r) in &shape.labels {
        let Ok(s) = camera.world_to_viewport(cam_t, core_mm_to_bevy(p.x, p.y, y)) else {
            continue;
        };
        let s = crate::coords::viewport_to_egui(s, scale, ppp);
        let galley = painter.layout_no_wrap(r.to_string(), theme::get().font_strong(13.0), col);
        let rect = egui::Align2::CENTER_CENTER
            .anchor_size(s, galley.size())
            .expand2(egui::vec2(4.0, 1.0));
        painter.rect_filled(rect, 3.0, egui::Color32::from_black_alpha(170));
        painter.galley(rect.min + egui::vec2(4.0, 1.0), galley, col);
    }
    Ok(())
}

fn kind_color(k: LineKind) -> Color {
    match k {
        LineKind::Target => Color::srgb(0.35, 0.65, 1.0),
        LineKind::Bullseye => Color::srgb(1.0, 0.35, 1.0),
        LineKind::Obstructed => Color::srgb(1.0, 0.85, 0.25),
        LineKind::Ruler => Color::srgb(0.95, 0.95, 0.95),
    }
}

fn ring_color(r: u8) -> Color {
    let a = match r {
        1 => 0.9,
        2 => 0.65,
        _ => 0.45,
    };
    Color::srgba(1.0, 0.55, 0.2, a)
}

fn at(p: Vec2) -> Vec3 {
    core_mm_to_bevy(p.x, p.y, DRAW_Y)
}

/// Punkt stołu pod kursorem (mm rdzenia).
fn cursor_core(window: &Window, camera: &Camera, cam: &GlobalTransform) -> Option<Vec2> {
    let cursor = window.cursor_position()?;
    let ray = camera.viewport_to_world(cam, cursor).ok()?;
    let p = ray.plane_intersection_point(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))?;
    Some(Vec2::new(p.x, -p.z))
}

/// Zmiana misji, Undo, zmiana gracza lub koniec rozstawienia unieważnia stary wybór.
fn placing_satellite(tool: Tool, st: &GameState, me: PlayerId) -> bool {
    matches!(tool, Tool::Satellite { scenario, index, .. }
        if scenario == st.mission.scenario && index == st.mission.satellites().len()
            && mission::placing(st) == Some(me))
}

/// Lista własnych kart w Setup. Liczbę wystawionych boi oraz miejsce
/// i kolejność rozstawienia sprawdzi rdzeń dopiero po kliknięciu maty.
pub(crate) fn buoy_carriers(st: &GameState, me: PlayerId) -> impl Iterator<Item = ObjectId> {
    st.ships.iter().filter_map(move |(&id, ship)| {
        (st.phase == icewing_core::state::Phase::Setup
            && ship.owner == me
            && rules::devices::buoy_carrier(ship))
        .then_some(id)
    })
}

fn placing_marker(tool: Tool, st: &GameState, me: PlayerId) -> bool {
    if let Tool::Reinforcement { ship, .. } = tool {
        return rules::reserve::required(st) == Some(ship)
            && st.reserve.ship(ship).is_some_and(|s| s.owner == me);
    }
    if let Tool::Buoy { ship, .. } = tool {
        return buoy_carriers(st, me).any(|id| id == ship);
    }
    if let Some((player, index, from, _)) = st.mission.dropping() {
        player == me && tool == Tool::DropCache { index, from }
    } else {
        placing_satellite(tool, st, me)
    }
}

fn marker_click(
    m: &mut Measure,
    st: &GameState,
    me: PlayerId,
    center: Point,
) -> Result<Action, rules::RuleError> {
    let action = match m.tool {
        Tool::Reinforcement { ship, heading } => Action::PlaceReserve {
            ship,
            pose: Pose::new(center.x, center.y, heading),
        },
        Tool::Buoy { ship, heading } => Action::PlaceBuoy {
            ship,
            center,
            heading,
        },
        Tool::DropCache { .. } => Action::DropCache { center },
        Tool::Satellite { heading, .. } => Action::PlaceSatellite { center, heading },
        _ => unreachable!("kliknięcie poza narzędziem rozstawienia"),
    };
    rules::validate(st, me, &action)?;
    m.tool = Tool::None;
    Ok(action)
}

fn rotation_delta(keys: &ButtonInput<KeyCode>) -> i32 {
    let turns =
        i32::from(keys.just_pressed(KeyCode::KeyE)) - i32::from(keys.just_pressed(KeyCode::KeyQ));
    if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        turns
    } else {
        turns * 15
    }
}

fn rotate_placement(tool: &mut Tool, keys: &ButtonInput<KeyCode>) {
    turn_tool(tool, rotation_delta(keys));
}

fn turn_tool(tool: &mut Tool, degrees: i32) {
    match tool {
        Tool::Obstacle(grab) => grab.rotate(degrees),
        Tool::Satellite { heading, .. }
        | Tool::Reinforcement { heading, .. }
        | Tool::Buoy { heading, .. } => {
            *heading = (*heading + degrees * 1000).rem_euclid(icewing_core::geometry::FULL_TURN);
        }
        _ => {}
    }
}

/// Kliknięcia narzędzi (stół ich nie bierze, gdy narzędzie czeka: `Measure::captures_clicks`).
/// `Esc` przerywa narzędzie.
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn measure_clicks(
    touch: Option<ResMut<crate::mobile::Controls>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut cmds: ResMut<hotkeys::UiCmds>,
    egui_input: Res<EguiWantsInput>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<crate::camera::OrbitCamera>>,
    mut m: ResMut<Measure>,
    mut game: ResMut<Game>,
    mut inbox: ResMut<GameInbox>,
    console: Res<ConsoleState>,
    kit: Res<templates::Kit>,
) {
    let manual = crate::manual::active(&game);
    if manual && !matches!(m.tool, Tool::None | Tool::Ruler { .. } | Tool::EdgeRuler) {
        m.tool = Tool::None;
    }
    if !manual && !game.state().is_some_and(free_measure) {
        m.clear_rulers();
    }
    if m.consumed {
        m.consumed = false;
    }
    let templates_enabled = templates::prepare(&mut m, &game);
    let mut pointing = false;
    let mut cancel_drag = false;
    if let Some(mut c) = touch {
        pointing = c.point;
        cancel_drag = c.cancel_drag;
        if c.turn != 0 {
            let degrees = std::mem::take(&mut c.turn);
            turn_tool(&mut m.tool, degrees);
            m.templates.rotate(degrees);
        }
        if c.cancel_drag && matches!(m.tool,Tool::Obstacle(grab) if grab.dragging()) {
            m.tool = Tool::None;
            return;
        }
    }
    let press = !pointing
        && mouse.just_pressed(MouseButton::Left)
        && !egui_input.wants_pointer_input()
        && !keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let cursor = || cursor_core(&window, camera.0, camera.1).map(um);
    if templates_enabled
        && (m.templates.held() || (press && !console.picking()))
        && templates::input(
            &mut m.templates,
            &kit,
            cursor_core(&window, camera.0, camera.1).filter(|_| !egui_input.wants_pointer_input()),
            press,
            mouse.pressed(MouseButton::Left),
            (!egui_input.wants_keyboard_input()).then_some(&keys),
            cancel_drag || !window.focused,
        )
    {
        m.consumed = true;
        return;
    }
    if !manual
        && !m.captures_clicks()
        && press
        && !console.picking()
        && let Some(s) = &game.session
        && let Some(p) = cursor()
        && let Some(grab) = obstacles::pickup(s.state(), s.me(), p)
    {
        m.tool = Tool::Obstacle(grab);
    }
    if !egui_input.wants_keyboard_input()
        && matches!(
            m.tool,
            Tool::Obstacle(_)
                | Tool::Satellite { .. }
                | Tool::Reinforcement { .. }
                | Tool::Buoy { .. }
        )
    {
        rotate_placement(&mut m.tool, &keys);
    }
    if let Tool::Obstacle(grab) = &mut m.tool {
        cmds.obstacle_keys(grab);
        let grab = *grab;
        let Some(s) = &game.session else {
            m.tool = Tool::None;
            return;
        };
        // Po zmianie okna możemy zgubić puszczenie przycisku w trakcie
        // przeciągania. Zwykły wybór z puli nie wymaga trzymania myszy.
        if (!window.focused && grab.dragging())
            || keys.just_pressed(KeyCode::Escape)
            || !grab.active(s.state(), s.me())
        {
            m.tool = Tool::None;
            return;
        }
        let drag = grab.dragging();
        if (drag && !mouse.pressed(MouseButton::Left)) || (!drag && press) {
            m.consumed = true;
            m.tool = Tool::None;
            if let Some(p) = cursor().filter(|_| !egui_input.wants_pointer_input()) {
                match grab.finish(s.state(), s.me(), p) {
                    Ok(Some(action)) => inbox.0.push(GameCmd::Propose(action)),
                    Ok(None) => {}
                    Err(error) => {
                        let text = t::rule_reason(s.state(), &error);
                        game.toasts.push(Toast { text, left: 3.0 });
                        if !drag {
                            m.tool = Tool::Obstacle(grab);
                        }
                    }
                }
            }
        }
        return;
    }
    if !m.captures_clicks() {
        return;
    }
    let marker = matches!(
        m.tool,
        Tool::Satellite { .. }
            | Tool::Reinforcement { .. }
            | Tool::Buoy { .. }
            | Tool::DropCache { .. }
    );
    if keys.just_pressed(KeyCode::Escape)
        || marker
            && !game
                .session
                .as_ref()
                .is_some_and(|s| placing_marker(m.tool, s.state(), s.me()))
    {
        m.tool = Tool::None;
        return;
    }
    if press {
        let (camera, cam_t) = *camera;
        if let Some(p) = cursor_core(&window, camera, cam_t) {
            m.consumed = true;
            if marker {
                let Some(s) = &game.session else { return };
                match marker_click(&mut m, s.state(), s.me(), um(p)) {
                    Ok(action) => inbox.0.push(GameCmd::Propose(action)),
                    Err(error) => {
                        let text = t::rule_reason(s.state(), &error);
                        game.toasts.push(Toast { text, left: 3.0 });
                    }
                }
            } else {
                m.click(um(p));
            }
        }
    }
}

/// Linie podziałki co 100 mm na odcinku `a`-`b`.
fn ticks(g: &mut Gizmos<MeasureGizmos>, a: Vec2, b: Vec2, color: Color) {
    let d = b - a;
    let len = d.length();
    if len < 1.0 {
        return;
    }
    let dir = d / len;
    let side = Vec2::new(-dir.y, dir.x) * TICK_MM;
    let band = RANGE_BAND_UM as f32 / 1000.0;
    let mut s = band;
    while s < len {
        let p = a + dir * s;
        g.line(at(p - side), at(p + side), color);
        s += band;
    }
}

fn satellite_color(owner: Option<PlayerId>) -> Color {
    owner.map_or_else(
        || Color::srgb(1.0, 0.81, 0.33),
        |p| crate::table::player_color(p.index() + 1),
    )
}

/// Linie rozstawienia są obwiednią dla środka obróconego żetonu.
/// Dla każdego kierunku bierzemy skrajne wierzchołki obu obrysów.
/// Dokładny test pozycji pod kursorem wykonuje rdzeń na wielokątach.
fn satellite_guides(g: &mut Gizmos<MeasureGizmos>, st: &GameState, me: PlayerId, heading: i32) {
    use icewing_core::geometry::objective_outline;
    let points = |pose| {
        objective_outline(pose)
            .into_iter()
            .map(|p| Vec2::new(p.x as f32, p.y as f32))
            .collect::<Vec<_>>()
    };
    let extreme = |edge: &[Vec2], dir: Vec2| {
        edge.iter()
            .copied()
            .max_by(|a, b| dir.dot(*a).total_cmp(&dir.dot(*b)))
            .unwrap_or_default()
    };
    let moving = points(Pose::new(0, 0, heading));
    let markers = &st.mission;
    let side = placement::satellite_side(st, me);
    let ink = Color::srgba(0.60, 0.88, 1.0, 0.52);
    let extent = extreme(&moving, Vec2::Y).y;
    let Some(origin) = markers.objective_pose(0) else {
        return;
    };
    let center = points(origin);
    let width = band_mm(3) as f32 + extreme(&moving, Vec2::X).x + extreme(&center, Vec2::X).x;
    for range in [1, 4] {
        let y = side * (MAT_SIZE_MM * 0.5 - extent - band_mm(range) as f32);
        g.line(at(Vec2::new(-width, y)), at(Vec2::new(width, y)), ink);
    }
    for i in 0..markers.satellites().len() {
        let Some(pose) = markers.objective_pose(i) else {
            continue;
        };
        let fixed = points(pose);
        for band in 2..=if i == 0 { 3 } else { 2 } {
            let point = |n| {
                let d = Vec2::from_angle(std::f32::consts::TAU * n as f32 / 192.);
                extreme(&fixed, d) - extreme(&moving, -d) + d * band_mm(band) as f32
            };
            for n in (0..192).step_by(2) {
                let a = point(n);
                if a.y * side >= 0. && a.x.abs() <= width && a.y.abs() < MAT_SIZE_MM * 0.5 {
                    g.line(at(a), at(point(n + 1)), ink);
                }
            }
        }
    }
}

fn objective_edge(g: &mut Gizmos<MeasureGizmos>, pose: Pose, ink: Color) {
    let edge = icewing_core::geometry::objective_outline(pose);
    g.linestrip(
        edge.iter()
            .chain(edge.first())
            .map(|p| at(Vec2::new(p.x as f32, p.y as f32))),
        ink,
    );
}

pub(crate) fn draw_satellites(
    game: Res<Game>,
    m: Res<Measure>,
    mut ghost: ResMut<crate::table::models::ObjectiveGhost>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<crate::camera::OrbitCamera>>,
    egui_input: Res<EguiWantsInput>,
    mut g: Gizmos<MeasureGizmos>,
) {
    ghost.0 = None;
    let Some(s) = &game.session else { return };
    let st = s.state();
    if let Tool::Buoy { heading, .. } = m.tool {
        if !egui_input.wants_pointer_input()
            && let Some(p) = cursor_core(&window, camera.0, camera.1)
        {
            use icewing_core::geometry::device::{DeviceKind, outline};
            // Obie boje mają ten sam obrys. Kolor nie sugeruje legalności.
            let center = um(p);
            let edge = outline(DeviceKind::RedBuoy, Pose::new(center.x, center.y, heading));
            let points = edge
                .iter()
                .chain(edge.first())
                .map(|p| at(Vec2::new(p.x as f32, p.y as f32)));
            g.linestrip(points, Color::srgb(0.60, 0.88, 1.0));
        }
        return;
    }
    for i in 0..st.mission.satellites().len() {
        if let Some(pose) = st.mission.objective_pose(i)
            && let Some(owner) = st.mission.control(i)
        {
            objective_edge(&mut g, pose, satellite_color(Some(owner)));
        }
    }
    if !placing_marker(m.tool, st, s.me()) {
        return;
    }
    let heading = match m.tool {
        Tool::Satellite { heading, .. } => {
            satellite_guides(&mut g, st, s.me(), heading);
            heading
        }
        Tool::DropCache { index, .. } => st.mission.heading(index.into()),
        _ => return,
    };
    if !egui_input.wants_pointer_input()
        && let Some(p) = cursor_core(&window, camera.0, camera.1)
    {
        let center = um(p);
        ghost.0 = Some(Pose::new(center.x, center.y, heading));
        let a = match m.tool {
            Tool::DropCache { .. } => Action::DropCache { center },
            _ => Action::PlaceSatellite { center, heading },
        };
        let ink = if rules::validate(st, s.me(), &a).is_ok() {
            Color::srgb(0.35, 1.0, 0.72)
        } else {
            Color::srgb(1.0, 0.35, 0.28)
        };
        objective_edge(&mut g, Pose::new(center.x, center.y, heading), ink);
    }
}

fn draw_measure(
    game: Res<Game>,
    mut m: ResMut<Measure>,
    view: Res<AutoOverlayView>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<crate::camera::OrbitCamera>>,
    mut g: Gizmos<MeasureGizmos>,
) {
    // Measure against committed poses only, never against draft placements.
    let Some(state) = game
        .session
        .as_ref()
        .map(|s| s.state())
        .or_else(|| game.state())
    else {
        return;
    };
    // Automat ma pierwszeństwo: ręczne miarki nie rysują się razem z nim.
    if (!crate::manual::active(&game) && !free_measure(state)) || view.shape.is_some() {
        return;
    }
    if let Some(o) = m.overlay(state) {
        for (r, pts) in &o.rings {
            g.linestrip(pts.iter().map(|p| at(*p)), ring_color(*r));
        }
        for (a, b) in &o.edges {
            g.line(at(*a), at(*b), ring_color(1));
        }
        for l in &o.lines {
            g.line(at(l.a), at(l.b), kind_color(l.kind));
        }
    }
    let white = kind_color(LineKind::Ruler);
    if let Some((a, b)) = m.ruler {
        g.line(at(mm(a)), at(mm(b)), white);
        ticks(&mut g, mm(a), mm(b), white);
    }
    if let Some(p) = m.edge {
        let (a, b, _) = edge_ruler(p);
        g.line(at(a), at(b), white);
        ticks(&mut g, a, b + (b - a) * 0.01, white);
    }
    // Gumka wolnej miarki od pierwszego punktu do kursora.
    if let Tool::Ruler { first: Some(a) } = m.tool {
        let (camera, cam_t) = *camera;
        if let Some(c) = cursor_core(&window, camera, cam_t) {
            g.line(at(mm(a)), at(c), white.with_alpha(0.6));
        }
    }
}

/// Napisy zasięgu przy liniach (egui, na środku odcinka).
#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
pub(crate) fn measure_labels(
    mut contexts: EguiContexts,
    game: Res<Game>,
    mut m: ResMut<Measure>,
    view: Res<AutoOverlayView>,
    layout: Res<crate::ui2::layout::Layout>,
    mut bounds: ResMut<crate::hud::ObjectiveBounds>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<crate::camera::OrbitCamera>>,
) -> Result {
    bounds.0.clear();
    let Some(state) = game.state() else {
        return Ok(());
    };
    let mut labels: Vec<(Vec2, String, Color)> = Vec::new();
    let mut objective_sizes = Vec::new();
    for (index, &p) in state.mission.satellites().iter().enumerate() {
        if !state.mission.on_table(index) {
            continue;
        }
        let owner = state.mission.control(index);
        let text = if state.mission.scenario == Scenario::AncientKnowledge {
            t::cache_label(index, state.mission.charged(index))
        } else {
            owner.map_or_else(
                || format!("#{index}"),
                |o| format!("#{index} · {}", game.names.get(o)),
            )
        };
        let label_color = owner.map_or_else(
            || satellite_color(None),
            |player| {
                let c = theme::get().player(player.index() + 1);
                Color::srgb_u8(c.r(), c.g(), c.b())
            },
        );
        let edge = icewing_core::geometry::objective_outline(Pose::new(
            0,
            0,
            state.mission.heading(index),
        ));
        let radius = edge
            .iter()
            .map(|v| {
                let v = Vec3::new(v.x as f32, 0., -v.y as f32);
                v.dot(camera.1.right().as_vec3()).abs()
            })
            .fold(0.0, f32::max);
        objective_sizes.push(radius);
        labels.push((mm(p), text, label_color));
    }
    let objective_count = labels.len();
    if let Some((_, index, from, _)) = state.mission.dropping() {
        // Po zniszczeniu lub ucieczce holownika nadal widać miejsce zrzutu.
        // To faktyczna pozycja bazowa, bez linii zasięgu i bez wyboru miejsca.
        labels.push((
            mm(Point {
                x: from.x,
                y: from.y,
            }),
            t::dropped_cache_label(index),
            satellite_color(None),
        ));
    }
    let (camera, cam_t) = *camera;
    if (crate::manual::active(&game) || free_measure(state)) && view.shape.is_none() {
        let committed = game.session.as_ref().map_or(state, |s| s.state());
        if let Some(o) = m.overlay(committed) {
            for l in &o.lines {
                labels.push(((l.a + l.b) / 2.0, l.label.clone(), kind_color(l.kind)));
            }
        }
        let white = kind_color(LineKind::Ruler);
        if let Some((a, b)) = m.ruler {
            let l = ruler_line(a, b);
            labels.push(((l.a + l.b) / 2.0, l.label, white));
        }
        if let Some(p) = m.edge {
            let (a, _, marks) = edge_ruler(p);
            let mut prev = a;
            for (q, r) in marks {
                labels.push(((prev + q) / 2.0, r.to_string(), white));
                prev = q;
            }
        }
        if let Tool::Ruler { first: Some(a) } = m.tool
            && let Some(c) = cursor_core(&window, camera, cam_t)
        {
            let l = ruler_line(a, um(c));
            labels.push(((l.a + l.b) / 2.0, l.label, white));
        }
    }
    if labels.is_empty() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    if !theme::fonts_ready(ctx) {
        return Ok(());
    }
    let (scale, ppp) = (window.scale_factor(), ctx.pixels_per_point());
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("measure_labels"),
    ));
    for (i, (p, text, color)) in labels.into_iter().enumerate() {
        let c = color.to_srgba();
        let col = egui::Color32::from_rgb(
            (c.red * 255.0) as u8,
            (c.green * 255.0) as u8,
            (c.blue * 255.0) as u8,
        );
        let font = if i < objective_count {
            theme::get().small_strong()
        } else {
            egui::FontId::proportional(15.0)
        };
        let galley = painter.layout_no_wrap(text, font, col);
        let screen_at = |point| {
            let s = camera.world_to_viewport(cam_t, point).ok()?;
            Some(crate::coords::viewport_to_egui(s, scale, ppp))
        };
        let project = |point, align: egui::Align2| {
            Some(
                align
                    .anchor_size(screen_at(point)?, galley.size())
                    .expand(3.0),
            )
        };
        // Zachowaj czytelność obróconego modelu. Jeżeli po prawej jest
        // panel lub koniec okna, spróbuj po przeciwnej stronie znacznika.
        let rect = if i < objective_count {
            let right = cam_t.right().as_vec3() * (objective_sizes[i] + 3.);
            if let (Some(c), Some(r)) = (screen_at(at(p)), screen_at(at(p) + right)) {
                let size = egui::Vec2::splat(2. * c.distance(r));
                bounds.0.push(egui::Rect::from_center_size(c, size));
            }
            [
                (at(p) + right, egui::Align2::LEFT_CENTER),
                (at(p) - right, egui::Align2::RIGHT_CENTER),
            ]
            .into_iter()
            .filter_map(|(point, align)| project(point, align))
            .find(|r| {
                layout.screen.contains_rect(*r)
                    && !layout
                        .blocking()
                        .iter()
                        .any(|b| b.is_positive() && b.intersects(*r))
            })
        } else {
            project(at(p), egui::Align2::CENTER_CENTER)
        };
        let Some(rect) = rect else { continue };
        if i < objective_count {
            bounds.0.push(rect);
        }
        painter.rect_filled(rect, 3.0, egui::Color32::from_black_alpha(170));
        painter.galley(rect.min + egui::vec2(3.0, 3.0), galley, col);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use icewing_core::action::Action;
    use icewing_core::geometry::Pose;
    use icewing_core::reducer::apply;
    use icewing_core::squad::Difficulty;
    use icewing_core::state::{ActionKind, GameId, PlayerId};

    use super::*;

    fn two_ships(b: Pose) -> GameState {
        let mut s = GameState::new(GameId([3; 16]));
        for (p, pose) in [(PlayerId::Host, Pose::new(0, 0, 0)), (PlayerId::Guest, b)] {
            let a = Action::SpawnTestShip {
                owner: p,
                size: BaseSize::Small,
                pose,
                name: "t".into(),
            };
            apply(&mut s, p, &a).unwrap();
        }
        s
    }

    #[test]
    fn obstacle_flip_consumes_focus_before_placement_and_drag_release() {
        let mut st = GameState::new(GameId([7; 16]));
        let host = PlayerId::Host;
        for player in PlayerId::ALL {
            let xws = ["coreasteroid5", "yt2400debris0", "gascloud5"]
                .map(String::from)
                .to_vec();
            apply(&mut st, player, &Action::SelectObstacles { xws }).unwrap();
        }
        st.first_player = Some(host);
        let mut grab = obstacles::Grab::new(&st, &st.obstacles.tokens[0]).unwrap();
        let focus = hotkeys::cmd_for_name("F").unwrap();
        let other = hotkeys::UiCmd::Help;
        let mut cmds = hotkeys::UiCmds(vec![focus, other]);
        cmds.obstacle_keys(&mut grab);
        assert_eq!(cmds.0, [other]);
        assert!(grab.flipped());
        let center = Point { x: 0, y: 0 };
        let action = grab.finish(&st, host, center).unwrap().unwrap();
        apply(&mut st, host, &action).unwrap();
        let mut drag = obstacles::pickup(&st, host, center).unwrap();
        assert!(drag.dragging() && drag.flipped());
        cmds.0.push(focus);
        cmds.obstacle_keys(&mut drag);
        assert_eq!(cmds.0, [other]);
        assert!(!drag.flipped());
        let action = drag.finish(&st, host, center).unwrap().unwrap();
        apply(&mut st, host, &action).unwrap();
        assert!(!st.obstacles.tokens[0].flipped());
    }

    #[test]
    fn setup_sensor_buoy_owner_rotates_retries_and_leaves_setup() {
        use icewing_core::state::Phase;
        let host = PlayerId::Host;
        let guest = host.opponent();
        let mut st = two_ships(Pose::new(0, 170_000, 180_000));
        let mut card = crate::testships::test_card("Pilot", 3, &["Front Arc"]);
        card.upgrades.push(
            ron::from_str(
                r#"(card: (xws: "sensorbuoysuite", name: "Sensor Buoy Suite"),
                    slot: "Tech", points: 0, charges: 0, dual: false)"#,
            )
            .unwrap(),
        );
        st.ships.get_mut(&1).unwrap().card = Some(card);
        let mut m = Measure {
            tool: Tool::Buoy {
                ship: 1,
                heading: 0,
            },
            ..Default::default()
        };
        assert!(placing_marker(m.tool, &st, host));
        assert!(!placing_marker(m.tool, &st, guest));
        assert!(!placing_satellite(m.tool, &st, host));
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyQ);
        rotate_placement(&mut m.tool, &keys);
        keys.clear();
        keys.press(KeyCode::ShiftLeft);
        keys.press(KeyCode::KeyE);
        rotate_placement(&mut m.tool, &keys);
        let rotated = m.tool;
        assert!(marker_click(&mut m, &st, host, um(Vec2::splat(400.))).is_err());
        assert_eq!(m.tool, rotated);
        let center = um(Vec2::new(-120., -100.));
        let action = marker_click(&mut m, &st, host, center).unwrap();
        assert_eq!(
            action,
            Action::PlaceBuoy {
                ship: 1,
                center,
                heading: 346_000,
            }
        );
        assert!(!m.captures_clicks());
        st.phase = Phase::Planning;
        assert!(!placing_marker(rotated, &st, host));
        st.phase = Phase::Setup;
        st.ships.get_mut(&1).unwrap().card = None;
        assert!(!placing_marker(rotated, &st, host));
    }

    #[test]
    fn setup_satellite_click_retries_and_tracks_turns_and_undo() {
        let host = PlayerId::Host;
        let guest = host.opponent();
        let mut st = two_ships(Pose::new(0, 170_000, 180_000));
        let scenario = Scenario::Scramble;
        apply(&mut st, host, &Action::SetScenario { scenario }).unwrap();
        let mut m = Measure {
            tool: Tool::Satellite {
                scenario,
                index: 1,
                heading: 0,
            },
            ..Default::default()
        };
        let first = m.tool;
        assert!(!placing_satellite(first, &st, host));
        st.first_player = Some(host);
        assert!(placing_satellite(first, &st, host));
        assert!(!placing_satellite(first, &st, guest));
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyQ);
        rotate_placement(&mut m.tool, &keys);
        keys.clear();
        keys.press(KeyCode::ShiftLeft);
        keys.press(KeyCode::KeyE);
        rotate_placement(&mut m.tool, &keys);
        assert!(marker_click(&mut m, &st, host, um(Vec2::ZERO)).is_err());
        assert!(m.captures_clicks());
        let center = um(Vec2::new(0., 280.));
        let action = marker_click(&mut m, &st, host, center).unwrap();
        assert_eq!(
            action,
            Action::PlaceSatellite {
                center,
                heading: 346_000
            }
        );
        assert!(!m.captures_clicks());
        apply(&mut st, host, &action).unwrap();
        assert_eq!(st.mission.satellites()[1], center);
        assert_eq!(st.mission.heading(1), 346_000);
        assert!(!placing_satellite(first, &st, host));
        let second = Tool::Satellite {
            scenario,
            index: 2,
            heading: 0,
        };
        assert!(placing_satellite(second, &st, guest));
        apply(&mut st, host, &Action::Undo).unwrap();
        assert!(!placing_satellite(second, &st, guest));
        assert!(placing_satellite(first, &st, host));
        apply(
            &mut st,
            host,
            &Action::SetScenario {
                scenario: Scenario::Assault,
            },
        )
        .unwrap();
        assert!(!placing_satellite(first, &st, host));
    }

    #[test]
    fn dropped_cache_uses_the_opponents_click_without_the_setup_guides() {
        use icewing_core::geometry::Maneuver;
        use icewing_core::state::Phase;
        let host = PlayerId::Host;
        let guest = host.opponent();
        let mut st = two_ships(Pose::new(0, 300_000, 180_000));
        apply(
            &mut st,
            host,
            &Action::SetScenario {
                scenario: Scenario::Salvage,
            },
        )
        .unwrap();
        st.first_player = Some(host);
        for (x, y) in [(-240., -120.), (240., 120.), (-240., 120.), (240., -120.)] {
            let actor = mission::placing(&st).unwrap();
            apply(
                &mut st,
                actor,
                &Action::PlaceSatellite {
                    heading: 0,
                    center: um(Vec2::new(x, y)),
                },
            )
            .unwrap();
        }
        let maneuver = Maneuver::straight(2);
        let ship = 1;
        for action in [
            Action::SetPose {
                object: ship,
                pose: Pose::new(0, -180_000, 0),
            },
            Action::SetPhase {
                phase: Phase::Activation,
                round: 2,
            },
            Action::DialCommit {
                ship,
                commit: icewing_core::fair::dial_commit(&maneuver, &[0; 32]),
            },
            Action::DialReveal {
                ship,
                maneuver,
                nonce: [0; 32],
            },
            Action::ExecuteManeuver { ship, maneuver },
            Action::Tow { ship, cache: 0 },
        ] {
            apply(&mut st, host, &action).unwrap();
        }
        assert_eq!(st.mission.towing(ship), Some(0));
        assert!(!st.mission.on_table(0));
        assert!(t::ship_label_status(&st, ship, 3, 0).contains("#0"));
        apply(&mut st, host, &Action::Jettison { ship }).unwrap();
        let from = st.ships[&ship].pose;
        let mut m = Measure {
            tool: Tool::DropCache { index: 0, from },
            ..Default::default()
        };
        assert!(!placing_satellite(m.tool, &st, guest));
        assert!(!placing_marker(m.tool, &st, host));
        assert!(placing_marker(m.tool, &st, guest));
        assert_eq!(placement::tint_tool(&st, guest, Tool::None), Some(m.tool));
        assert_eq!(placement::tint_tool(&st, host, m.tool), None);
        let center = um(Vec2::new(100., -60.));
        assert!(marker_click(&mut m, &st, guest, um(Vec2::splat(400.))).is_err());
        assert!(m.captures_clicks());
        let action = marker_click(&mut m, &st, guest, center).unwrap();
        assert_eq!(action, Action::DropCache { center });
        apply(&mut st, guest, &action).unwrap();
        assert!(!m.captures_clicks());
        assert_eq!(st.mission.satellites()[0], center);
        assert_eq!(placement::tint_tool(&st, guest, Tool::None), None);
        assert!(st.mission.on_table(0));
    }

    /// Wybór broni z konsoli liczy się tylko, gdy to broń tego statku.
    #[test]
    fn pick_weapon_ignores_weapons_of_other_ships() {
        let mut s = two_ships(Pose::new(0, 170_000, 180_000));
        s.ships.get_mut(&1).unwrap().card = Some(crate::testships::test_card(
            "Pilot",
            3,
            &["Front Arc", "Rear Arc"],
        ));
        let rear = Weapon::Primary { arc: 1 };
        let front = Weapon::Primary { arc: 0 };
        // Własna broń: zostaje, nawet bez celu w łuku (rdzeń poda powód odmowy).
        assert_eq!(pick_weapon(&s, 1, 2, Some(rear)), rear);
        // Indeksy z innego statku (ulepszenie, trzeci łuk): jak bez wyboru.
        assert_eq!(pick_weapon(&s, 1, 2, Some(Weapon::Card { card: 0 })), front);
        assert_eq!(
            pick_weapon(&s, 1, 2, Some(Weapon::Primary { arc: 2 })),
            front
        );
        assert_eq!(pick_weapon(&s, 1, 2, None), front);
    }

    #[test]
    fn arc_overlay_has_rings_and_a_range_line() {
        let s = two_ships(Pose::new(0, 170_000, 180_000));
        let o = arc_overlay(&s, 1, ArcKind::Front).unwrap();
        assert_eq!(o.rings.len(), 3);
        assert_eq!(o.edges.len(), 2);
        // Pasmo 1 na osi: 100 mm przed przodem bazy (y = 20 + 100).
        let mid = o.rings[0].1[RING_STEPS / 2];
        assert!(
            (mid.y - 120.0).abs() < 0.01 && mid.x.abs() < 0.01,
            "{mid:?}"
        );
        assert_eq!(o.lines.len(), 1);
        assert_eq!(o.lines[0].label, "R2");
        assert_eq!(o.lines[0].kind, LineKind::Bullseye);
        // Tył: brak linii, ale pasma są.
        let o = arc_overlay(&s, 1, ArcKind::Rear).unwrap();
        assert!(o.lines.is_empty());
        assert_eq!(o.rings.len(), 3);
    }

    #[test]
    fn manual_arc_reuses_geometry_until_selection_or_game_changes() {
        let mut st = two_ships(Pose::new(0, 170_000, 180_000));
        let mut m = Measure::default();
        m.toggle_arc(1, ArcKind::Front);
        let first = m.overlay(&st).unwrap().rings[0].1.as_ptr();
        let signals = show_signals(&st, &mut m);
        assert_eq!(signals.len(), 1);
        assert_eq!(m.overlay(&st).unwrap().rings[0].1.as_ptr(), first);
        m.toggle_arc(1, ArcKind::Rear);
        assert!(show_signals(&st, &mut m).is_empty());
        m.toggle_arc(1, ArcKind::Front);
        assert_eq!(show_signals(&st, &mut m), signals);
        let away = Pose::new(0, -170_000, 180_000);
        apply(
            &mut st,
            PlayerId::Guest,
            &Action::SetPose {
                object: 2,
                pose: away,
            },
        )
        .unwrap();
        assert!(show_signals(&st, &mut m).is_empty());
        apply(&mut st, PlayerId::Guest, &Action::Undo).unwrap();
        assert_eq!(show_signals(&st, &mut m), signals);
        let mut other = two_ships(away);
        other.game_id = GameId([9; 16]);
        other.seq = st.seq;
        assert!(show_signals(&other, &mut m).is_empty());
        m.toggle_arc(1, ArcKind::Front);
        assert!(m.overlay(&st).is_none());
    }

    #[test]
    fn phase_change_clears_rulers_but_not_required_placement() {
        let mut st = two_ships(Pose::new(0, 170_000, 180_000));
        let p = Point { x: 1, y: 2 };
        let mut m = Measure {
            tool: Tool::Ruler { first: Some(p) },
            edge: Some(p),
            ruler: Some((p, p)),
            arc: Some((1, ArcKind::Full)),
            ..default()
        };
        for phase in [
            icewing_core::state::Phase::Planning,
            icewing_core::state::Phase::System,
            icewing_core::state::Phase::Activation,
            icewing_core::state::Phase::Engagement,
            icewing_core::state::Phase::End,
        ] {
            st.phase = phase;
            assert!(!free_measure(&st));
            assert!(show_signals(&st, &mut m).is_empty());
        }
        m.clear_rulers();
        assert!(m.is_empty() && !m.captures_clicks());
        m.tool = Tool::Buoy {
            ship: 1,
            heading: 0,
        };
        m.clear_rulers();
        assert!(m.captures_clicks());
    }

    #[test]
    fn rulers_and_signals() {
        let a = Point { x: 0, y: 0 };
        let l = ruler_line(a, Point { x: 0, y: 100_000 });
        assert_eq!(l.label, "R1 (100 mm)");
        assert_eq!(
            ruler_line(a, Point { x: 0, y: 600_000 }).label,
            format!("{} R5 (600 mm)", t::BEYOND)
        );
        // Klik przy lewej krawędzi: linijka od x = -457,2 w prawo.
        let (s, e, marks) = edge_ruler(Point {
            x: -440_000,
            y: 10_000,
        });
        assert!((s.x + 457.2).abs() < 1e-3 && (s.y - 10.0).abs() < 1e-3);
        assert!((e.x + 157.2).abs() < 1e-3);
        assert_eq!(marks.len(), 3);
        let mut m = Measure {
            tool: Tool::Ruler { first: None },
            ..default()
        };
        assert!(m.captures_clicks());
        m.click(a);
        m.click(Point { x: 3, y: 4 });
        assert_eq!(m.ruler, Some((a, Point { x: 3, y: 4 })));
        assert!(!m.captures_clicks());
        let s = two_ships(Pose::new(0, 170_000, 180_000));
        m.toggle_arc(1, ArcKind::Front);
        let sig = show_signals(&s, &mut m);
        assert_eq!(sig.len(), 2);
        assert!(matches!(sig[1], Signal::Segment { bx: 3, by: 4, .. }));
    }

    /// Konsola z wyborem `pick` i bronią `weapon`.
    fn console(pick: Option<Pick>, weapon: Option<Weapon>) -> ConsoleState {
        let mut cs = ConsoleState::default();
        cs.pick = pick;
        cs.weapon = weapon;
        cs
    }

    fn lock_pick(kind: ActionKind) -> Option<Pick> {
        Some(Pick::Action {
            ship: 1,
            kind,
            difficulty: Difficulty::White,
        })
    }

    #[test]
    fn conditional_outline_does_not_depend_on_other_ships() {
        let mut s = two_ships(Pose::new(0, 320_000, 180_000));
        let mut card = crate::testships::test_card("Pilot", 3, &["Front Arc"]);
        card.program=ron::from_str("(passives:[(hook:CoordinateRange,value:5,cond:HasAction(Each,Calculate)),(hook:LockRange,value:5),(hook:NoLockAtOne)])").unwrap();
        s.ships.get_mut(&1).unwrap().card = Some(card);
        let cs = console(lock_pick(ActionKind::Coordinate), None);
        let o = auto_overlay(&s, &cs).unwrap();
        let shape = auto_shape(&s, o.clone()).unwrap();
        assert_eq!(
            shape.labels.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
            [5, 2]
        );
        assert!(shape.fills.is_empty());
        s.ships.remove(&2);
        assert_eq!(auto_overlay(&s, &cs), Some(o));
        let lock = auto_overlay(&s, &console(lock_pick(ActionKind::Lock), None)).unwrap();
        let ring = auto_shape(&s, lock).unwrap();
        assert!(!ring.excluded.is_empty());
        assert_eq!(ring.labels[0].1, 5);
    }

    #[test]
    fn experimental_scanners_exclude_one_without_an_outer_limit() {
        let mut s = two_ships(Pose::new(0, 320_000, 180_000));
        let mut card = crate::testships::test_card("Pilot", 3, &["Front Arc"]);
        card.program =
            ron::from_str("(passives:[(hook:LockBeyondThree),(hook:NoLockAtOne)])").unwrap();
        s.ships.get_mut(&1).unwrap().card = Some(card);
        let lock = auto_overlay(&s, &console(lock_pick(ActionKind::Lock), None)).unwrap();
        let ring = auto_shape(&s, lock).unwrap();
        assert!(!ring.excluded.is_empty());
        assert!(ring.labels.is_empty() && ring.outlines.is_empty());
    }

    #[test]
    fn picks_cannot_reopen_measurement_after_a_window_closes() {
        use icewing_core::state::Phase;
        let mut st = two_ships(Pose::new(0, 170_000, 180_000));
        st.ships.get_mut(&1).unwrap().card =
            Some(crate::testships::test_card("Pilot", 5, &["Front Arc"]));
        for phase in [
            Phase::Setup,
            Phase::Planning,
            Phase::System,
            Phase::Activation,
            Phase::End,
        ] {
            st.phase = phase;
            assert!(!pick_window(&st, PlayerId::Host, Pick::Attack(1)));
            assert!(!pick_window(
                &st,
                PlayerId::Host,
                lock_pick(ActionKind::Lock).unwrap()
            ));
        }
        st.phase = Phase::Engagement;
        st.round = 1;
        st.first_player = Some(PlayerId::Host);
        assert!(pick_window(&st, PlayerId::Host, Pick::Attack(1)));
        assert!(!pick_window(&st, PlayerId::Guest, Pick::Attack(1)));
        st.ships.get_mut(&1).unwrap().engaged = true;
        assert!(!pick_window(&st, PlayerId::Host, Pick::Attack(1)));
    }

    #[test]
    fn auto_overlay_follows_console_pick() {
        let mut s = two_ships(Pose::new(0, 170_000, 180_000));
        s.ships.get_mut(&1).unwrap().card = Some(crate::testships::test_card(
            "Pilot",
            3,
            &["Front Arc", "Rear Arc"],
        ));
        // Brak wyboru: nic.
        assert_eq!(auto_overlay(&s, &console(None, None)), None);
        // Uzbrojony atak bez wyboru broni: pierwsza broń (przód).
        let armed = Some(Pick::Attack(1));
        assert_eq!(
            auto_overlay(&s, &console(armed, None)),
            Some(AutoOverlay::Bands {
                ship: 1,
                sectors: vec![Sector::Front],
                range: (1, 3)
            })
        );
        // Wybrana broń tylna: łuk tylny; broń spoza statku: jak bez wyboru.
        let rear = Some(Weapon::Primary { arc: 1 });
        assert_eq!(
            auto_overlay(&s, &console(armed, rear)),
            Some(AutoOverlay::Bands {
                ship: 1,
                sectors: vec![Sector::Rear],
                range: (1, 3)
            })
        );
        let foreign = Some(Weapon::Card { card: 4 });
        assert!(matches!(
            auto_overlay(&s, &console(armed, foreign)),
            Some(AutoOverlay::Bands {
                sectors, ..
            }) if sectors == vec![Sector::Front]
        ));
        // Statek bez broni (testowy): przód.
        assert_eq!(
            auto_overlay(&s, &console(Some(Pick::Attack(2)), None)),
            Some(AutoOverlay::Bands {
                ship: 2,
                sectors: vec![Sector::Front],
                range: (1, 3)
            })
        );
        // Wybór celu akcji: granice zasięgu, bez pasm.
        assert_eq!(
            auto_overlay(&s, &console(lock_pick(ActionKind::Lock), None)),
            Some(AutoOverlay::Limit {
                ship: 1,
                range: rules::ActionRange {
                    max: 3,
                    bullseye_max: None,
                    ..Default::default()
                },
            })
        );
        assert_eq!(
            auto_overlay(&s, &console(lock_pick(ActionKind::Jam), None)),
            Some(AutoOverlay::Limit {
                ship: 1,
                range: rules::ActionRange {
                    max: 1,
                    bullseye_max: Some(2),
                    ..Default::default()
                },
            })
        );
        assert_eq!(
            auto_overlay(&s, &console(lock_pick(ActionKind::Coordinate), None)),
            Some(AutoOverlay::Limit {
                ship: 1,
                range: rules::ActionRange {
                    max: 2,
                    bullseye_max: None,
                    ..Default::default()
                },
            })
        );
        // `Esc` (i deklaracja, zmiana statku) zdejmuje wybór w konsoli: nakładka gaśnie.
        let mut cs = console(lock_pick(ActionKind::Lock), None);
        cs.pick = None;
        assert_eq!(auto_overlay(&s, &cs), None);
        assert_eq!(overlay_name(None), "none");
        // Statku już nie ma: nic.
        assert_eq!(
            auto_overlay(&s, &console(Some(Pick::Attack(9)), None)),
            None
        );
    }

    #[test]
    fn auto_shape_bands_and_limit() {
        let s = two_ships(Pose::new(0, 170_000, 180_000));
        let bands = auto_shape(
            &s,
            AutoOverlay::Bands {
                ship: 1,
                sectors: vec![Sector::Front],
                range: (1, 3),
            },
        )
        .unwrap();
        // Trzy pasma, trzy granice pasm + dwie krawędzie łuku, numery 1-3; bez linii do celów
        // (statek 2 stoi w łuku w zasięgu 2, a nakładka go nie wskazuje).
        assert_eq!(
            bands.fills,
            vec![(Sector::Front, 1), (Sector::Front, 2), (Sector::Front, 3)]
        );
        assert_eq!(bands.outlines.len(), 5);
        assert_eq!(
            bands.labels.iter().map(|l| l.1).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        let limited = auto_shape(
            &s,
            AutoOverlay::Bands {
                ship: 1,
                sectors: vec![Sector::Front, Sector::Rear],
                range: (2, 2),
            },
        )
        .unwrap();
        assert_eq!(limited.fills, vec![(Sector::Front, 2), (Sector::Rear, 2)]);
        assert_eq!(limited.labels.len(), 2);
        // Każdy łuk ma obie granice pasma oraz dwie krawędzie boczne.
        assert_eq!(limited.outlines.len(), 8);
        let (rings, _) = sector_shapes(Sector::Bullseye, BaseSize::Small, (4, 5));
        assert_eq!(rings.iter().map(|r| r.0).collect::<Vec<_>>(), [4, 5]);
        assert_eq!(
            sector_shapes(Sector::Rear, BaseSize::Small, (0, 0)),
            (vec![], vec![])
        );
        // Zagłuszenie: okrąg zasięgu 1 i pas bullseye do zasięgu 2, bez pasm.
        let jam = auto_shape(
            &s,
            AutoOverlay::Limit {
                ship: 1,
                range: rules::ActionRange {
                    max: 1,
                    bullseye_max: Some(2),
                    ..Default::default()
                },
            },
        )
        .unwrap();
        assert!(jam.fills.is_empty());
        assert_eq!(jam.outlines.len(), 2);
        // Namierzenie: jeden okrąg zasięgu 3 dookoła; wszystkie punkty 300 mm od bazy.
        let lock = auto_shape(
            &s,
            AutoOverlay::Limit {
                ship: 1,
                range: rules::ActionRange {
                    max: 3,
                    bullseye_max: None,
                    ..Default::default()
                },
            },
        )
        .unwrap();
        assert!(lock.fills.is_empty());
        assert_eq!(lock.outlines.len(), 1);
        assert_eq!(lock.labels.len(), 1);
        for p in &lock.outlines[0] {
            // Odległość od kwadratu bazy 40 x 40 mm w (0, 0).
            let d = Vec2::new((p.x.abs() - 20.0).max(0.0), (p.y.abs() - 20.0).max(0.0));
            assert!((d.length() - 300.0).abs() < 0.5, "{p:?}");
        }
    }

    #[test]
    fn band_meshes_are_built_once() {
        let mut meshes = Assets::<Mesh>::default();
        let mut view = AutoOverlayView::default();
        let a = view.mesh(&mut meshes, Some(BaseSize::Small), Sector::Front, 2);
        let b = view.mesh(&mut meshes, Some(BaseSize::Small), Sector::Front, 2);
        assert_eq!(a, b);
        assert_eq!(meshes.len(), 1);
        view.mesh(&mut meshes, Some(BaseSize::Large), Sector::Front, 2);
        assert_eq!(meshes.len(), 2);
        // Pasmo 2 przodu małej bazy: pas od 100 do 200 mm przed bazą, na wysokości 0.
        let m = meshes.get(&a).unwrap();
        let pos = m
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|v| v.as_float3())
            .unwrap();
        assert_eq!(pos.len(), 2 * (RING_STEPS + 1));
        assert!(pos.iter().all(|p| p[1] == 0.0));
        let mid = RING_STEPS / 2 * 2;
        assert!((pos[mid][2] + 120.0).abs() < 0.01, "{:?}", pos[mid]);
        assert!((pos[mid + 1][2] + 220.0).abs() < 0.01, "{:?}", pos[mid + 1]);
    }
}
