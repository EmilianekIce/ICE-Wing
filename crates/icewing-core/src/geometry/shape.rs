//! Kształty do kolizji: wielokąty wypukłe (SAT), baza statku z bolcami, szablon ruchu.

use core::f64::consts::FRAC_1_SQRT_2;

use super::moves::{BaseSize, Direction, TemplateAt, TemplateGeom, TemplateSpec};
use super::pose::{Frame, Pose};

/// Tolerancja nakładania w mm: kształty stykające się krawędzią nie nachodzą na siebie.
const EPS: f64 = 1e-6;

/// Punkt albo wektor na macie (mm, f64; tylko do obliczeń, nie do stanu).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// Prostokąt otaczający (min, max).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Aabb {
    min: Vec2,
    max: Vec2,
}

impl Aabb {
    fn of(points: impl IntoIterator<Item = Vec2>) -> Self {
        let mut min = Vec2::new(f64::INFINITY, f64::INFINITY);
        let mut max = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in points {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        Self { min, max }
    }

    fn overlaps(&self, o: &Aabb) -> bool {
        self.max.x - o.min.x > EPS
            && o.max.x - self.min.x > EPS
            && self.max.y - o.min.y > EPS
            && o.max.y - self.min.y > EPS
    }
}

/// Wielokąt wypukły (wierzchołki w dowolnym, ale spójnym kierunku obiegu).
#[derive(Debug, Clone, PartialEq)]
pub struct Convex {
    points: Vec<Vec2>,
    aabb: Aabb,
}

impl Convex {
    /// Tworzy wielokąt. Wypukłość nie jest sprawdzana. Panikuje dla pustej listy.
    pub fn new(points: Vec<Vec2>) -> Self {
        assert!(!points.is_empty(), "Convex: pusta lista wierzchołków");
        let aabb = Aabb::of(points.iter().copied());
        Self { points, aabb }
    }

    pub fn points(&self) -> &[Vec2] {
        &self.points
    }

    fn edges(&self) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
        self.points
            .iter()
            .copied()
            .zip(self.points.iter().copied().cycle().skip(1))
    }

    /// Odległość do wypełnienia. Wierzchołki mogą być w dowolnym kierunku.
    fn point_distance_sq(&self, p: Vec2) -> f64 {
        let mut best = f64::INFINITY;
        let (mut positive, mut negative) = (false, false);
        for (a, b) in self.edges() {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let (px, py) = (p.x - a.x, p.y - a.y);
            let side = dx * py - dy * px;
            positive |= side > 0.;
            negative |= side < 0.;
            let len_sq = dx * dx + dy * dy;
            let t = if len_sq > 0. {
                ((dx * px + dy * py) / len_sq).clamp(0., 1.)
            } else {
                0.
            };
            let (x, y) = (px - t * dx, py - t * dy);
            best = best.min(x * x + y * y);
        }
        if self.points.len() >= 3 && positive != negative {
            0.
        } else {
            best
        }
    }

    /// Czy wnętrza wielokątów nachodzą na siebie (twierdzenie o osi rozdzielającej).
    pub fn overlaps(&self, other: &Convex) -> bool {
        self.aabb.overlaps(&other.aabb)
            && !self.has_separating_axis(other)
            && !other.has_separating_axis(self)
    }

    /// Czy któraś normalna krawędzi `self` rozdziela oba wielokąty.
    fn has_separating_axis(&self, other: &Convex) -> bool {
        let n = self.points.len();
        if n < 2 {
            return false;
        }
        for i in 0..n {
            let a = self.points[i];
            let b = self.points[(i + 1) % n];
            let axis = Vec2::new(a.y - b.y, b.x - a.x);
            let len = libm::sqrt(axis.x * axis.x + axis.y * axis.y);
            if len <= 0.0 {
                continue;
            }
            let (min_a, max_a) = project(&self.points, axis);
            let (min_b, max_b) = project(&other.points, axis);
            let eps = EPS * len;
            if max_a - min_b <= eps || max_b - min_a <= eps {
                return true;
            }
        }
        false
    }
}

fn project(points: &[Vec2], axis: Vec2) -> (f64, f64) {
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for p in points {
        let d = p.x * axis.x + p.y * axis.y;
        min = min.min(d);
        max = max.max(d);
    }
    (min, max)
}

/// Kształt kolizyjny: suma wielokątów wypukłych.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    parts: Vec<Convex>,
    aabb: Aabb,
}

impl Shape {
    /// Tworzy kształt z listy wielokątów wypukłych. Panikuje dla pustej listy.
    pub fn new(parts: Vec<Convex>) -> Self {
        assert!(!parts.is_empty(), "Shape: pusta lista wielokątów");
        let aabb = Aabb::of(parts.iter().flat_map(|p| [p.aabb.min, p.aabb.max]));
        Self { parts, aabb }
    }

    /// Kształt z jednego wielokąta wypukłego.
    pub fn convex(points: Vec<Vec2>) -> Self {
        Self::new(vec![Convex::new(points)])
    }

    pub fn parts(&self) -> &[Convex] {
        &self.parts
    }

    /// Narożniki prostokąta otaczającego w osiach maty (minimum, maksimum) w mm.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        (self.aabb.min, self.aabb.max)
    }

    /// Cały obrys mieści się na macie, z dopuszczalnym stykiem z jej brzegiem.
    pub fn on_mat(&self) -> bool {
        let (min, max) = self.bounds();
        (-min.x).max(-min.y).max(max.x).max(max.y) <= 457.2 + EPS
    }

    /// Zasięg do samej płytki statku, bez bolców służących do ruchu.
    pub fn ship_distance_um(&self, ship: Pose, size: BaseSize) -> i64 {
        let plate = ship_plate(ship.frame(), size.mm() / 2.);
        self.distance_um(&Shape::new(vec![plate]))
    }

    /// Najkrótsza odległość od punktu do wypełnienia kształtu, w µm.
    pub fn point_distance_um(&self, p: Vec2) -> i64 {
        let d2 = self
            .parts
            .iter()
            .map(|c| c.point_distance_sq(p))
            .fold(f64::INFINITY, f64::min);
        libm::round(libm::sqrt(d2) * 1000.) as i64
    }

    /// Odległość krawędź–krawędź w µm. Przy nałożeniu (także przecięciu samych
    /// krawędzi bez wierzchołka wewnątrz drugiego kształtu) wynosi zero.
    pub fn distance_um(&self, other: &Shape) -> i64 {
        if self.overlaps(other) {
            return 0;
        }
        let vertices_to_shape = |a: &Shape, b: &Shape| {
            a.parts
                .iter()
                .flat_map(|part| &part.points)
                .map(|&p| b.point_distance_um(p))
                .min()
                .unwrap_or(i64::MAX)
        };
        vertices_to_shape(self, other).min(vertices_to_shape(other, self))
    }

    /// Czy kształty nachodzą na siebie (styk krawędzi to nie nakładanie).
    pub fn overlaps(&self, other: &Shape) -> bool {
        self.aabb.overlaps(&other.aabb)
            && self
                .parts
                .iter()
                .any(|a| other.parts.iter().any(|b| a.overlaps(b)))
    }
}

/// Wspólny obrys żetonu urządzenia lub przeszkody. Części wypukłe odwołują się
/// do tego samego zestawu wierzchołków co zewnętrzna krawędź żetonu.
pub(super) struct TokenGeometry {
    pub vertices: &'static [(i32, i32)],
    pub parts: &'static [&'static [u8]],
}

impl TokenGeometry {
    /// Odbicie przed obrotem zachowuje osie lokalne żetonu. Kolejność indeksów
    /// pozostaje tu bez zmian, żeby części wypukłe sięgały do tych samych punktów.
    fn world_vertices(&self, pose: Pose, flipped: bool) -> Vec<Vec2> {
        let frame = pose.frame();
        let x_divisor = if flipped { -1000. } else { 1000. };
        self.vertices
            .iter()
            .map(|&(x, y)| frame.to_world(f64::from(x) / x_divisor, f64::from(y) / 1000.))
            .collect()
    }

    pub fn outline(&self, pose: Pose) -> Vec<Vec2> {
        self.outline_on(pose, false)
    }

    pub fn outline_on(&self, pose: Pose, flipped: bool) -> Vec<Vec2> {
        let mut points = self.world_vertices(pose, flipped);
        if flipped {
            points.reverse();
        }
        points
    }

    pub fn shape(&self, pose: Pose) -> Shape {
        self.shape_on(pose, false)
    }

    pub fn shape_on(&self, pose: Pose, flipped: bool) -> Shape {
        let points = self.world_vertices(pose, flipped);
        Shape::new(
            self.parts
                .iter()
                .map(|part| {
                    let vertices = part.iter().map(|&i| points[usize::from(i)]);
                    Convex::new(if flipped {
                        vertices.rev().collect()
                    } else {
                        vertices.collect()
                    })
                })
                .collect(),
        )
    }
}

/// Bolce bazy (prowadnice szablonu) jak w `MoveModule.castData` modu: x = ±11,38 mm,
/// y = ±(pół bazy + 0,858) mm, promień 1,7 mm (kula o średnicy 3,4 mm).
const PEG_X: f64 = 11.38;
const PEG_OUT: f64 = 0.858;
const PEG_R: f64 = 1.7;

/// Sama płytka bez prowadnic służy do pomiaru zasięgu.
fn ship_plate(f: Frame, h: f64) -> Convex {
    Convex::new(
        [(-h, -h), (h, -h), (h, h), (-h, h)]
            .iter()
            .map(|&(r, v)| f.to_world(r, v))
            .collect(),
    )
}

/// RR RANGE. Styk uwzględnia bolce, pozostałe odległości liczymy od płytki.
/// Tolerancja odpowiada kwantyzacji pozycji (µm) i kąta (0,001°).
pub(crate) fn ships_touch(a: (Pose, BaseSize), b: (Pose, BaseSize)) -> bool {
    let limit = ((a.1.mm() + b.1.mm()) * FRAC_1_SQRT_2 * 1000.).ceil() as u32 + 2;
    if a.0.x.abs_diff(b.0.x) > limit || a.0.y.abs_diff(b.0.y) > limit {
        return false;
    }
    ship_shape(a.0, a.1).distance_um(&ship_shape(b.0, b.1)) <= 2
}

/// Kształt bazy statku: kwadrat bazy i cztery bolce (ośmiokąty wpisane w okrąg bolca).
pub fn ship_shape(pose: Pose, size: BaseSize) -> Shape {
    let f = pose.frame();
    let h = size.mm() / 2.0;
    let mut parts = Vec::with_capacity(5);
    parts.push(ship_plate(f, h));
    let d = PEG_R * FRAC_1_SQRT_2;
    let octagon = [
        (PEG_R, 0.0),
        (d, d),
        (0.0, PEG_R),
        (-d, d),
        (-PEG_R, 0.0),
        (-d, -d),
        (0.0, -PEG_R),
        (d, -d),
    ];
    for (px, py) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        let cx = px * PEG_X;
        let cy = py * (h + PEG_OUT);
        parts.push(Convex::new(
            octagon
                .iter()
                .map(|&(ox, oy)| f.to_world(cx + ox, cy + oy))
                .collect(),
        ));
    }
    Shape::new(parts)
}

/// Szerokość szablonu ruchu w mm.
const TEMPLATE_WIDTH: f64 = 20.0;

/// Kształt szablonu w świecie dla pozy startowej statku.
pub(crate) fn template_world(start: Pose, size: BaseSize, t: &TemplateSpec) -> Shape {
    let half = size.mm() / 2.0;
    // Kierunek szablonu (w prawo, do przodu) i jego prawa strona.
    let (tu, tv) = match t.at {
        TemplateAt::Front => (0.0, 1.0),
        TemplateAt::Back => (0.0, -1.0),
        TemplateAt::Left => (-1.0, 0.0),
        TemplateAt::Right => (1.0, 0.0),
    };
    let (ru, rv) = (tv, -tu);
    let f = start.frame();
    let local =
        |tr: f64, tf: f64| f.to_world(tu * half + tr * ru + tf * tu, tv * half + tr * rv + tf * tv);
    match t.geom {
        TemplateGeom::Box { width, length } => {
            let w = width / 2.0;
            Shape::convex(vec![
                local(-w, 0.0),
                local(w, 0.0),
                local(w, length),
                local(-w, length),
            ])
        }
        TemplateGeom::Arc {
            radius,
            angle_deg,
            curve,
            segments,
        } => {
            let sign = match curve {
                Direction::Right => 1.0,
                Direction::Left => -1.0,
            };
            // Środek łuku leży w odległości `radius` po stronie skrętu; punkt na promieniu `r`
            // pod kątem `a` od początku szablonu.
            let point =
                |r: f64, a: f64| local(sign * (radius - r * libm::cos(a)), r * libm::sin(a));
            let (r_in, r_out) = (radius - TEMPLATE_WIDTH / 2.0, radius + TEMPLATE_WIDTH / 2.0);
            let total = angle_deg.to_radians();
            let n = f64::from(segments);
            let parts = (0..segments)
                .map(|i| {
                    let a0 = total * f64::from(i) / n;
                    let a1 = total * f64::from(i + 1) / n;
                    Convex::new(vec![
                        point(r_in, a0),
                        point(r_out, a0),
                        point(r_out, a1),
                        point(r_in, a1),
                    ])
                })
                .collect();
            Shape::new(parts)
        }
    }
}

/// RR OBSTACLES: po cofnięciu po szablonie liczy się tylko fragment między
/// bazami. Przycinamy każdy wypukły kawałek do półpłaszczyzny za końcową bazą.
/// Procent drogi środka statku nie jest procentem długości szablonu.
pub(crate) fn trim_template(
    tpl: Shape,
    end: Pose,
    size: BaseSize,
    at: TemplateAt,
) -> Option<Shape> {
    let f = end.frame();
    let distance = |p: Vec2| {
        let q = f.to_local(p);
        let along = match at {
            TemplateAt::Front => q.y,
            TemplateAt::Back => -q.y,
            TemplateAt::Left => -q.x,
            TemplateAt::Right => q.x,
        };
        along + size.mm() / 2.
    };
    let mut parts = Vec::new();
    for part in tpl.parts {
        let mut points = Vec::new();
        for (a, b) in part.edges() {
            let (da, db) = (distance(a), distance(b));
            if da <= 0. {
                points.push(a);
            }
            if da * db < 0. {
                let t = da / (da - db);
                points.push(Vec2::new(a.x + t * (b.x - a.x), a.y + t * (b.y - a.y)));
            }
        }
        if points.len() >= 3 {
            parts.push(Convex::new(points));
        }
    }
    (!parts.is_empty()).then(|| Shape::new(parts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(cx: f64, cy: f64, h: f64) -> Shape {
        Shape::convex(vec![
            Vec2::new(cx - h, cy - h),
            Vec2::new(cx + h, cy - h),
            Vec2::new(cx + h, cy + h),
            Vec2::new(cx - h, cy + h),
        ])
    }

    #[test]
    fn geometry_sat_basic() {
        assert!(square(0.0, 0.0, 1.0).overlaps(&square(1.5, 0.0, 1.0)));
        // Styk krawędzi to nie nakładanie.
        assert!(!square(0.0, 0.0, 1.0).overlaps(&square(2.0, 0.0, 1.0)));
        // Romb obok kwadratu: AABB się nakładają, SAT rozdziela.
        let diamond = Shape::convex(vec![
            Vec2::new(2.5, 0.0),
            Vec2::new(3.5, 1.0),
            Vec2::new(2.5, 2.0),
            Vec2::new(1.5, 1.0),
        ]);
        assert!(!square(0.0, 0.0, 1.0).overlaps(&diamond));
        assert!(square(1.0, 0.5, 1.0).overlaps(&diamond));
    }

    #[test]
    fn geometry_measures_gaps_against_edges_and_concavities() {
        let bar = Shape::convex(vec![
            Vec2::new(-8., -1.),
            Vec2::new(8., -1.),
            Vec2::new(8., 1.),
            Vec2::new(-8., 1.),
        ]);
        let crossing = Shape::convex(vec![
            Vec2::new(-1., -8.),
            Vec2::new(-1., 8.),
            Vec2::new(1., 8.),
            Vec2::new(1., -8.),
        ]);
        assert_eq!(bar.distance_um(&crossing), 0);
        let off = square(4., 102.001, 1.);
        assert_eq!(bar.distance_um(&off), 100_001);
        assert_eq!(off.distance_um(&bar), 100_001);
        assert_eq!(bar.point_distance_um(Vec2::new(11., 5.)), 5000);
        assert_eq!(crossing.point_distance_um(Vec2::new(0., 1.)), 0);
        let plus = Shape::new(vec![bar.parts[0].clone(), crossing.parts[0].clone()]);
        assert_eq!(plus.point_distance_um(Vec2::new(3., 3.)), 2000);
    }

    #[test]
    fn geometry_ship_shape_pegs_stick_out() {
        let a = ship_shape(Pose::new(0, 0, 0), BaseSize::Small);
        // Kwadrat 1 mm przed bazą (y 20.5..21.5) na wysokości bolca trafia w bolec, a obok bolca nie.
        assert!(a.overlaps(&square(11.38, 21.0, 0.5)));
        assert!(!a.overlaps(&square(0.0, 21.0, 0.5)));
    }
}
