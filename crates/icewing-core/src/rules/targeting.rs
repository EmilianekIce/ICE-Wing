//! Łuki, zasięg, przesłonięcie i legalność ataku (etap 11).
//!
//! Pochodzenie: reguły przeniesione z FlyCasual (github.com/Sandrem/FlyCasual, commit c5ed93ae,
//! MIT, Copyright (c) 2018 Sandrem; `NOTICE`): `TargetIsLegalForShotRule.cs` (LEG-1..LEG-6),
//! `DistanceBonusRule.cs` (RNG-1, RNG-2), `ObstaclesObstructionRule.cs` (OBS-1),
//! `BullseyeArcRule.cs` (sam łuk; zdolność karty BULL-1 jest ręczna), `StrainRule.cs` (STN-1),
//! `DepleteRule.cs` (DEP-1) i pomocniczo `Board\Info\ShotInfoArc.cs` (zasięg ataku mierzony od
//! krawędzi łuku atakującego do części obrońcy w łuku). Geometria łuków i zasięgu nie jest
//! z FlyCasual, tylko z modu TTS (`ArcCheck.lua`): kąty łuków wg bazy (l. 33-36), odcinki
//! krawędzi łuku (`CalculateArcLineSegments`), przycięcie bazy celu do łuku
//! (`GetTargetLineSegmentsInArc`), najbliższe punkty dwóch zbiorów odcinków
//! (`GetDistanceBetweenLineSegments`) i pas bullseye szerokości 14 mm. Kodu nie kopiujemy:
//! przycięcie robimy dokładnie (półpłaszczyzny), a nie przybliżeniem modu.
//!
//! Pierwszeństwo (docs/rules-notes.md p. 9, 11, 15): zasięg broni głównej 0-3 (LEG-2), premia
//! zasięgu dla wszystkich ataków poza bronią z ikoną ordnance (RNG-1, RNG-2), przesłonięcie
//! tylko przez przeszkody (OBS-1; statki bez skutku, OBS-2), atak na stykający się statek
//! dozwolony (LEG-5, COL-7) i ma zasięg 0, kości zawsze 0..=6. Strain, deplete i "tractored"
//! (RR TRACTOR, TRB-1) odejmują po jednej kości, peleryna dodaje dwie kości obrony (RR CLOAK);
//! zdjęcie strain i deplete "przy zastosowaniu efektu" należy do rzutu (`rules\combat.rs`),
//! tu liczymy tylko liczbę kości ([`dice_counts`], wspólne z przebiegiem ataku, krok 12b.2).
//!
//! Broń specjalna (krok 12b.4, PLAN.md 12b R9; FlyCasual LEG-3, `Content\Core\Upgrade\
//! SpecialWeapon\GenericSpecialWeapon.cs:64-120`, ta sama kolejność: ładunki, łuk, zasięg,
//! żeton; ładunków co najmniej tyle, ile koszt - RR CHARGES): wymaganie z nagłówka
//! `Attack ([Lock] ...)` (wystarczy jeden żeton; namierzenie na obrońcę; żeton nie jest
//! wydawany) i koszt w ładunkach karty sprawdza [`declare`], a ładunki zdejmuje `Engage` w tym
//! samym wpisie (koszt w kroku Declare Target, przed rzutem). Zdolności statku "Heavy Weapon
//! Turret", "Rotating Cannons", "Refined Gyrostabilizers", "Vectored Cannons": wskaźnik
//! wieżyczki tylko na przód albo tył ([`check_rotate`]), a broń ze slotów
//! `ShipCard::turret_slots` z łukiem `Front Arc` mierzy łukiem wieżyczki ([`weapons`]).
//!
//! Wszystko liczone w `f64` + `libm` i kwantowane do µm przed porównaniem z pasmami zasięgu,
//! więc wynik jest ten sam u obu graczy i w odtwarzaniu logu.

use serde::{Deserialize, Serialize};

use crate::geometry::{BaseSize, Blocker, BlockerKind, Convex, ObjectId, Pose, Vec2};
use crate::squad::{AttackReq, OnHit};
use crate::state::{Counter, DamageKind, GameState, PlayerId, Ship, Token};

use super::RuleError;
use super::ability::{self, RunCtx, hooks};
use super::damage::crit_count;
use crate::ability::Hook;

/// Szerokość pasa bullseye (mm), `ArcCheck.bullseye_data.size`.
pub const BULLSEYE_WIDTH_MM: f64 = 14.0;
/// Długość pasma zasięgu (µm): zasięg 1 to (0, 100] mm.
pub const RANGE_BAND_UM: i64 = 100_000;
/// Najdalsze pasmo zasięgu, jakie podajemy (dalej `None`).
pub const MAX_RANGE: u8 = 5;
/// Zasięg broni głównej (LEG-2; min 0 w XWA, docs/rules-notes.md p. 15).
pub const PRIMARY_RANGE: (u8, u8) = (0, 3);
/// Najwięcej kości w rzucie ataku albo obrony (RR ATTACK, docs/rules-notes.md p. 9).
pub const MAX_ATTACK_DICE: u8 = 6;

/// Tolerancja przynależności do łuku (mm): punkt na linii łuku jest w łuku.
const EPS: f64 = 1e-9;
/// Tolerancja remisu najbliższych punktów (mm); w modzie `epsilon` w
/// `GetDistanceBetweenLineSegments`.
const TIE_MM: f64 = 1e-3;
/// Dwie pary punktów bliższe niż to (mm) to ta sama linia (`CheckEqualLineSegments`).
const SAME_POINT_MM: f64 = 0.02;

/// Kąt łuku przedniego i tylnego (stopnie) wg bazy, `ArcCheck.lua` l. 33-35 (pomiary Muona
/// z Vassala). Łuki boczne mają `180 - kąt`.
pub fn arc_degrees(size: BaseSize) -> f64 {
    match size {
        BaseSize::Small => 81.24,
        BaseSize::Medium => 82.8,
        BaseSize::Large => 83.52,
    }
}

/// Podstawowy wycinek łuku statku (lokalnie: `x` w prawo, `y` do przodu, wierzchołek w środku
/// bazy).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub enum Sector {
    Front,
    Rear,
    Left,
    Right,
    FullFront,
    FullRear,
    Bullseye,
    /// Pełne 360 stopni (sam zasięg, `full` w modzie).
    Full,
}

/// Kierunek wskaźnika wieżyczki (akcja `RotateTurret`). Wieżyczka podwójna obejmuje też łuk
/// przeciwny. Nowe warianty tylko na końcu (stan i akcje).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
pub enum TurretFacing {
    #[default]
    Front,
    Right,
    Rear,
    Left,
}

impl TurretFacing {
    pub const ALL: [TurretFacing; 4] = [
        TurretFacing::Front,
        TurretFacing::Right,
        TurretFacing::Rear,
        TurretFacing::Left,
    ];

    /// Kierunki wskaźnika wynikające z karty, także po zmianie konfiguracji.
    /// Ograniczenia konkretnej akcji nadal sprawdza `check_rotate`.
    pub fn for_ship(ship: &Ship) -> &'static [Self] {
        if ship.card.as_ref().is_some_and(|c| c.turret_front_rear) {
            &[Self::Front, Self::Rear]
        } else {
            &Self::ALL
        }
    }

    /// Jeśli wskaźnik ma tylko drugą pozycję, sam klik obrotu ją wybiera.
    pub fn only_rotation(ship: &Ship) -> Option<Self> {
        match Self::for_ship(ship) {
            [a, b] if *a == ship.turret => Some(*b),
            [a, b] if *b == ship.turret => Some(*a),
            _ => None,
        }
    }

    pub fn sector(self) -> Sector {
        match self {
            TurretFacing::Front => Sector::Front,
            TurretFacing::Right => Sector::Right,
            TurretFacing::Rear => Sector::Rear,
            TurretFacing::Left => Sector::Left,
        }
    }

    pub fn opposite(self) -> Self {
        match self {
            TurretFacing::Front => TurretFacing::Rear,
            TurretFacing::Right => TurretFacing::Left,
            TurretFacing::Rear => TurretFacing::Front,
            TurretFacing::Left => TurretFacing::Right,
        }
    }
}

/// Łuk z karty (pole `arc` w danych, np. `Front Arc`). W sygnale podglądu od protokołu 33.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ArcKind {
    Front,
    Rear,
    Left,
    Right,
    FullFront,
    FullRear,
    Bullseye,
    SingleTurret,
    DoubleTurret,
    /// Pełne 360 stopni (miarka zasięgu, nie łuk ataku z kart).
    Full,
}

impl ArcKind {
    /// Łuk z nazwy w danych kart; nieznana nazwa = `None`.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name.trim() {
            "Front Arc" => ArcKind::Front,
            "Rear Arc" => ArcKind::Rear,
            "Left Arc" => ArcKind::Left,
            "Right Arc" => ArcKind::Right,
            "Full Front Arc" => ArcKind::FullFront,
            "Full Rear Arc" => ArcKind::FullRear,
            "Bullseye Arc" => ArcKind::Bullseye,
            "Single Turret Arc" => ArcKind::SingleTurret,
            "Double Turret Arc" => ArcKind::DoubleTurret,
            _ => return None,
        })
    }

    pub fn is_turret(self) -> bool {
        matches!(self, ArcKind::SingleTurret | ArcKind::DoubleTurret)
    }

    /// Wycinki łuku przy danym kierunku wieżyczki.
    pub fn sectors(self, turret: TurretFacing) -> Vec<Sector> {
        match self {
            ArcKind::Front => vec![Sector::Front],
            ArcKind::Rear => vec![Sector::Rear],
            ArcKind::Left => vec![Sector::Left],
            ArcKind::Right => vec![Sector::Right],
            ArcKind::FullFront => vec![Sector::FullFront],
            ArcKind::FullRear => vec![Sector::FullRear],
            ArcKind::Bullseye => vec![Sector::Bullseye],
            ArcKind::SingleTurret => vec![turret.sector()],
            ArcKind::DoubleTurret => vec![turret.sector(), turret.opposite().sector()],
            ArcKind::Full => vec![Sector::Full],
        }
    }
}

/// Punkt na macie w µm (jak `Pose`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    fn from_mm(p: Vec2) -> Self {
        Point {
            x: libm::round(p.x * 1000.0) as i32,
            y: libm::round(p.y * 1000.0) as i32,
        }
    }
}

/// Pasmo zasięgu odległości w µm: 0 (styk) albo 1..=5 po 100 mm (cel dokładnie na 100,0 mm
/// to zasięg 1); dalej `None`.
pub fn range_band(distance_um: i64) -> Option<u8> {
    if distance_um <= 0 {
        return Some(0);
    }
    let band = (distance_um + RANGE_BAND_UM - 1) / RANGE_BAND_UM;
    u8::try_from(band).ok().filter(|b| *b <= MAX_RANGE)
}

/// Odległość (mm) skwantowana do µm.
fn to_um(mm: f64) -> i64 {
    libm::round(mm * 1000.0) as i64
}

// --- Geometria odcinków ----------------------------------------------------------------------

type Seg = (Vec2, Vec2);

fn sub(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x - b.x, a.y - b.y)
}

fn add_scaled(a: Vec2, d: Vec2, t: f64) -> Vec2 {
    Vec2::new(a.x + d.x * t, a.y + d.y * t)
}

fn dot(a: Vec2, b: Vec2) -> f64 {
    a.x * b.x + a.y * b.y
}

fn cross(a: Vec2, b: Vec2) -> f64 {
    a.x * b.y - a.y * b.x
}

fn dist(a: Vec2, b: Vec2) -> f64 {
    let d = sub(a, b);
    libm::sqrt(dot(d, d))
}

/// Kierunek o kącie `deg` (0 = do przodu, dodatni zgodnie z zegarem).
fn dir(deg: f64) -> Vec2 {
    let r = deg.to_radians();
    Vec2::new(libm::sin(r), libm::cos(r))
}

/// Półpłaszczyzna `n . p >= c`.
type Half = (Vec2, f64);

/// Stożek z wierzchołkiem w (0, 0): kierunek `dir_deg`, połowa rozwarcia `spread_deg` (<= 90).
fn cone(dir_deg: f64, spread_deg: f64) -> Vec<Half> {
    let l = dir(dir_deg - spread_deg);
    let r = dir(dir_deg + spread_deg);
    vec![(Vec2::new(l.y, -l.x), 0.0), (Vec2::new(-r.y, r.x), 0.0)]
}

/// Obszar wycinka w układzie statku (`None` = cała płaszczyzna).
fn region(sector: Sector, size: BaseSize) -> Option<Vec<Half>> {
    let deg = arc_degrees(size);
    let side = (180.0 - deg) / 2.0;
    Some(match sector {
        Sector::Front => cone(0.0, deg / 2.0),
        Sector::Rear => cone(180.0, deg / 2.0),
        Sector::Left => cone(-90.0, side),
        Sector::Right => cone(90.0, side),
        Sector::FullFront => cone(0.0, 90.0),
        Sector::FullRear => cone(180.0, 90.0),
        Sector::Bullseye => {
            let w = BULLSEYE_WIDTH_MM / 2.0;
            vec![
                (Vec2::new(1.0, 0.0), -w),
                (Vec2::new(-1.0, 0.0), -w),
                (Vec2::new(0.0, 1.0), 0.0),
            ]
        }
        Sector::Full => return None,
    })
}

/// Krawędzie bazy statku, z których mierzy się zasięg w danym wycinku (lokalnie), jak
/// `CalculateArcLineSegments`: część krawędzi bazy między liniami łuku.
pub fn arc_edges(sector: Sector, size: BaseSize) -> Vec<(Vec2, Vec2)> {
    let h = size.mm() / 2.0;
    let a = libm::tan((arc_degrees(size) / 2.0).to_radians()) * h;
    let p = Vec2::new;
    match sector {
        Sector::Front => vec![(p(-a, h), p(a, h))],
        Sector::Rear => vec![(p(-a, -h), p(a, -h))],
        Sector::Left => vec![
            (p(-a, -h), p(-h, -h)),
            (p(-h, -h), p(-h, h)),
            (p(-h, h), p(-a, h)),
        ],
        Sector::Right => vec![
            (p(a, -h), p(h, -h)),
            (p(h, -h), p(h, h)),
            (p(h, h), p(a, h)),
        ],
        Sector::FullFront => vec![
            (p(-h, 0.0), p(-h, h)),
            (p(-h, h), p(h, h)),
            (p(h, h), p(h, 0.0)),
        ],
        Sector::FullRear => vec![
            (p(-h, 0.0), p(-h, -h)),
            (p(-h, -h), p(h, -h)),
            (p(h, -h), p(h, 0.0)),
        ],
        Sector::Bullseye => {
            let w = BULLSEYE_WIDTH_MM / 2.0;
            vec![(p(-w, h), p(w, h))]
        }
        Sector::Full => square_edges(h),
    }
}

/// Cztery krawędzie kwadratu o połowie boku `h` (lokalnie).
fn square_edges(h: f64) -> Vec<Seg> {
    let c = [
        Vec2::new(-h, h),
        Vec2::new(h, h),
        Vec2::new(h, -h),
        Vec2::new(-h, -h),
    ];
    (0..4).map(|i| (c[i], c[(i + 1) % 4])).collect()
}

/// Kierunki linii łuku od środka bazy (stopnie, lokalnie; dla rysowania): `(środek, połowa
/// rozwarcia)`; bullseye i pełny zasięg nie mają stożka (`None`).
pub fn sector_cone(sector: Sector, size: BaseSize) -> Option<(f64, f64)> {
    let deg = arc_degrees(size);
    let side = (180.0 - deg) / 2.0;
    match sector {
        Sector::Front => Some((0.0, deg / 2.0)),
        Sector::Rear => Some((180.0, deg / 2.0)),
        Sector::Left => Some((-90.0, side)),
        Sector::Right => Some((90.0, side)),
        Sector::FullFront => Some((0.0, 90.0)),
        Sector::FullRear => Some((180.0, 90.0)),
        Sector::Bullseye | Sector::Full => None,
    }
}

/// Część odcinka w obszarze (przecięcie z półpłaszczyznami, Liang-Barsky); brzeg należy do
/// obszaru.
fn clip(s: Seg, halves: &[Half]) -> Option<Seg> {
    let d = sub(s.1, s.0);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (n, c) in halves {
        let a = dot(*n, s.0) - c;
        let b = dot(*n, d);
        if b.abs() < 1e-15 {
            if a < -EPS {
                return None;
            }
            continue;
        }
        let t = -a / b;
        if b > 0.0 {
            t0 = t0.max(t - EPS / b.abs());
        } else {
            t1 = t1.min(t + EPS / b.abs());
        }
        if t0 > t1 {
            return None;
        }
    }
    Some((
        add_scaled(s.0, d, t0.max(0.0)),
        add_scaled(s.0, d, t1.min(1.0)),
    ))
}

/// Najbliższy punkt odcinka `s` do punktu `p`.
fn closest_on(s: Seg, p: Vec2) -> Vec2 {
    let d = sub(s.1, s.0);
    let len2 = dot(d, d);
    if len2 <= 0.0 {
        return s.0;
    }
    let t = (dot(sub(p, s.0), d) / len2).clamp(0.0, 1.0);
    add_scaled(s.0, d, t)
}

/// Punkt przecięcia odcinków (z brzegami), jeśli istnieje i nie są równoległe.
fn intersection(a: Seg, b: Seg) -> Option<Vec2> {
    let r = sub(a.1, a.0);
    let s = sub(b.1, b.0);
    let den = cross(r, s);
    if den.abs() < 1e-12 {
        return None;
    }
    let q = sub(b.0, a.0);
    let t = cross(q, s) / den;
    let u = cross(q, r) / den;
    let ok = |v: f64| (-1e-12..=1.0 + 1e-12).contains(&v);
    (ok(t) && ok(u)).then(|| add_scaled(a.0, r, t))
}

/// Para punktów: `a` na statku mierzącym, `b` na celu, `d` = odległość (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pair {
    a: Vec2,
    b: Vec2,
    d: f64,
}

/// Wszystkie pary najbliższych punktów dwóch zbiorów odcinków (remisy w tolerancji, bez
/// powtórzeń), w stałej kolejności; pusta lista, gdy któryś zbiór jest pusty.
fn closest_pairs(own: &[Seg], target: &[Seg]) -> Vec<Pair> {
    let mut all = Vec::new();
    for &o in own {
        for &t in target {
            if let Some(x) = intersection(o, t) {
                all.push(Pair { a: x, b: x, d: 0.0 });
            }
            for p in [t.0, t.1] {
                let q = closest_on(o, p);
                all.push(Pair {
                    a: q,
                    b: p,
                    d: dist(q, p),
                });
            }
            for p in [o.0, o.1] {
                let q = closest_on(t, p);
                all.push(Pair {
                    a: p,
                    b: q,
                    d: dist(p, q),
                });
            }
        }
    }
    let Some(min) = all.iter().map(|p| p.d).reduce(f64::min) else {
        return Vec::new();
    };
    let mut out: Vec<Pair> = Vec::new();
    for p in all.into_iter().filter(|p| p.d <= min + TIE_MM) {
        let same = out
            .iter()
            .any(|q| dist(p.a, q.a) < SAME_POINT_MM && dist(p.b, q.b) < SAME_POINT_MM);
        if !same {
            out.push(p);
        }
    }
    // Najkrótsza najpierw; przy remisie kolejność wyliczenia.
    out.sort_by(|x, y| x.d.total_cmp(&y.d));
    out
}

/// Czy odcinek przecina wielokąt wypukły (z brzegiem).
fn crosses_convex(s: Seg, poly: &Convex) -> bool {
    let pts = poly.points();
    if pts.len() < 3 {
        return false;
    }
    let n = pts.len();
    let area: f64 = (0..n).map(|i| cross(pts[i], pts[(i + 1) % n])).sum();
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let halves: Vec<Half> = (0..n)
        .map(|i| {
            let e = sub(pts[(i + 1) % n], pts[i]);
            let normal = Vec2::new(-e.y * sign, e.x * sign);
            (normal, dot(normal, pts[i]))
        })
        .collect();
    clip(s, &halves).is_some()
}

/// Przeszkody (`BlockerKind::Obstacle`), które przecina odcinek `a`-`b` (świat, mm).
fn obstructions(a: Vec2, b: Vec2, obstacles: &[Blocker]) -> Vec<ObjectId> {
    obstacles
        .iter()
        .filter(|o| o.kind == BlockerKind::Obstacle)
        .filter(|o| o.shape.parts().iter().any(|p| crosses_convex((a, b), p)))
        .map(|o| o.id)
        .collect()
}

/// Dwie równoległe krawędzie wyznaczają ciągłość najkrótszych linii, nie tylko
/// dwie linie skrajne. Rzut każdej wypukłej części przeszkody na bok tego pasa
/// daje jeden przedział. Przycinamy go także od strony obu statków.
fn parallel_line(
    a: Vec2,
    b: Vec2,
    across: Vec2,
    obstacles: &[Blocker],
    prefer_blocked: bool,
) -> Option<f64> {
    let along = sub(b, a);
    let width_sq = dot(across, across);
    let back = Vec2::new(-along.x, -along.y);
    let slab = [(along, dot(along, a)), (back, dot(back, b))];
    let mut shadows = Vec::new();
    for part in obstacles
        .iter()
        .filter(|o| o.kind == BlockerKind::Obstacle)
        .flat_map(|o| o.shape.parts())
    {
        let points = part.points();
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for (&v, &w) in points.iter().zip(points.iter().cycle().skip(1)) {
            if let Some((u, v)) = clip((v, w), &slab) {
                for p in [u, v] {
                    let t = dot(sub(p, a), across) / width_sq;
                    lo = lo.min(t);
                    hi = hi.max(t);
                }
            }
        }
        // Część może przecinać pas między statkami całkowicie z boku łuku.
        // Wybieramy wyłącznie linie z odcinka między dwiema skrajnymi.
        let (lo, hi) = (lo.max(0.), hi.min(1.));
        if lo <= hi {
            if prefer_blocked {
                return Some((lo + hi) * 0.5);
            }
            shadows.push((lo, hi));
        }
    }
    if prefer_blocked {
        return None;
    }
    shadows.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut end = 0.0_f64;
    for (lo, hi) in shadows {
        if lo > end + EPS {
            return Some((lo + end) * 0.5);
        }
        end = end.max(hi);
    }
    (end < 1.0 - EPS).then_some((end + 1.0) * 0.5)
}

fn choose_line(
    pairs: &[Pair],
    own: &[Seg],
    inside: &[Seg],
    world: impl Fn(Vec2) -> Vec2,
    obstacles: &[Blocker],
    prefer_blocked: bool,
) -> Option<(Pair, Vec<ObjectId>)> {
    let &first = pairs.first()?;
    if obstacles.is_empty() {
        return Some((first, Vec::new()));
    }
    let mut fallback = None;
    for &p in pairs {
        let hits = obstructions(world(p.a), world(p.b), obstacles);
        if hits.is_empty() != prefer_blocked {
            return Some((p, hits));
        }
        fallback.get_or_insert((p, hits));
    }
    // Nie łącz linii z rozłącznych sektorów ani z różnych boków tej samej bazy.
    let same_edge = |segs: &[Seg], a: Vec2, b: Vec2| {
        segs.iter()
            .any(|&s| dist(closest_on(s, a), a) < EPS && dist(closest_on(s, b), b) < EPS)
    };
    for (i, p) in pairs.iter().enumerate() {
        for q in &pairs[..i] {
            let shift = sub(q.a, p.a);
            if p.d < EPS
                || dist(p.a, q.a) < SAME_POINT_MM
                || dist(shift, sub(q.b, p.b)) > EPS
                || !same_edge(own, p.a, q.a)
                || !same_edge(inside, p.b, q.b)
            {
                continue;
            }
            let a = world(p.a);
            let Some(t) =
                parallel_line(a, world(p.b), sub(world(q.a), a), obstacles, prefer_blocked)
            else {
                continue;
            };
            let line = Pair {
                a: add_scaled(p.a, shift, t),
                b: add_scaled(p.b, shift, t),
                d: p.d,
            };
            let hits = obstructions(world(line.a), world(line.b), obstacles);
            if hits.is_empty() != prefer_blocked {
                return Some((line, hits));
            }
        }
    }
    fallback
}

// --- Pomiar ----------------------------------------------------------------------------------

/// Wynik pomiaru od statku do statku w łuku.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shot {
    /// Jakakolwiek część bazy celu jest w łuku.
    pub in_arc: bool,
    /// Zasięg ataku 0..=5 (0 = bazy się stykają), `None`: poza łukiem albo dalej niż 5.
    pub range: Option<u8>,
    /// Odległość w łuku (µm) od krawędzi łuku mierzącego do części celu w łuku.
    pub distance_um: Option<i64>,
    /// Linia pomiaru: punkt na mierzącym i na celu (µm). Przy kilku równie bliskich liniach
    /// pierwsza nieprzesłonięta (wybór atakującego, RR OBSTRUCTED), inaczej pierwsza.
    pub closest_points: Option<(Point, Point)>,
    /// Przeszkody przecinające linię pomiaru (OBS-1).
    pub obstructed_by: Vec<ObjectId>,
    /// Odległość baza-baza bez łuku (µm) i jej pasmo (namierzenie, zasięg 0).
    pub base_distance_um: i64,
    pub base_range: Option<u8>,
}

/// Mierzy od bazy `from` do bazy `to` w wycinkach `sectors` (suma wycinków), z przesłonięciem
/// przez przeszkody `obstacles` (inne obiekty są pomijane).
pub fn measure(
    from: (Pose, BaseSize),
    to: (Pose, BaseSize),
    sectors: &[Sector],
    obstacles: &[Blocker],
) -> Shot {
    measure_line(from, to, sectors, obstacles, false)
}

fn measure_line(
    from: (Pose, BaseSize),
    to: (Pose, BaseSize),
    sectors: &[Sector],
    obstacles: &[Blocker],
    prefer_blocked: bool,
) -> Shot {
    let frame = from.0.frame();
    let to_frame = to.0.frame();
    let th = to.1.mm() / 2.0;
    // Krawędzie bazy celu w układzie mierzącego.
    let target_edges: Vec<Seg> = square_edges(th)
        .into_iter()
        .map(|(a, b)| {
            (
                frame.to_local(to_frame.to_world(a.x, a.y)),
                frame.to_local(to_frame.to_world(b.x, b.y)),
            )
        })
        .collect();
    measure_edges(
        Origin::Ship(from),
        target_edges,
        sectors,
        obstacles,
        prefer_blocked,
        crate::geometry::ships_touch(from, to),
    )
}

/// Odległość mierzymy od całej podstawki, potem osobno sprawdzamy przedni łuk.
pub(super) fn close_bullseye(
    state: &GameState,
    ship: ObjectId,
    me: &Ship,
    target: ObjectId,
) -> bool {
    state.ship(target).is_some_and(|s| s.owner != me.owner)
        && hooks::last(state, ship, me, |h| {
            (*h == Hook::CloseBullseye).then_some(())
        })
        .is_some()
        && measure_unit(state, me, target, &[Sector::Front], &[], false)
            .is_some_and(|s| s.in_arc && s.base_range.is_some_and(|n| n <= 1))
}

pub(super) fn explosive_in_line(
    state: &GameState,
    attacker: &Ship,
    attack: &crate::state::Attack,
    sectors: &[Sector],
) -> bool {
    let Some((a, b)) = measure_unit(
        state,
        attacker,
        attack.defender,
        sectors,
        &obstacles(state),
        attack.obstructed,
    )
    .and_then(|shot| shot.closest_points) else {
        return false;
    };
    let mm = |p: Point| Vec2::new(f64::from(p.x) / 1000., f64::from(p.y) / 1000.);
    state.devices.tokens.iter().any(|d| {
        (d.kind.is_mine() || d.kind.is_bomb())
            && crate::geometry::device::shape(d.kind, d.pose)
                .parts()
                .iter()
                .any(|p| crosses_convex((mm(a), mm(b)), p))
    })
}

pub(super) fn obstructs_attack(
    state: &GameState,
    attacker: &Ship,
    attack: &crate::state::Attack,
    blocker: &Ship,
    sectors: &[Sector],
) -> bool {
    let Some((a, b)) = measure_unit(
        state,
        attacker,
        attack.defender,
        sectors,
        &obstacles(state),
        attack.obstructed,
    )
    .and_then(|shot| shot.closest_points) else {
        return false;
    };
    let mm = |p: Point| Vec2::new(f64::from(p.x) / 1000.0, f64::from(p.y) / 1000.0);
    // Statek może uruchomić kartę, ale sam przez się nie przyznaje premii za przeszkodę.
    let base = Blocker::ship(0, blocker.pose, blocker.size);
    base.shape
        .parts()
        .iter()
        .any(|p| crosses_convex((mm(a), mm(b)), p))
}

pub(super) fn measure_unit(
    state: &GameState,
    me: &Ship,
    target: ObjectId,
    sectors: &[Sector],
    obstacles: &[Blocker],
    prefer_blocked: bool,
) -> Option<Shot> {
    let from = (me.pose, me.size);
    if let Some(t) = state.ship(target) {
        return Some(measure_line(
            from,
            (t.pose, t.size),
            sectors,
            obstacles,
            prefer_blocked,
        ));
    }
    // Karty mierzą też do bomb i min. Legalność celu ataku sprawdza unit_owner.
    let frame = me.pose.frame();
    let poly = if let Some(d) = state.devices.token(target) {
        crate::geometry::device::outline(d.kind, d.pose)
    } else {
        // Przeszkody są obiektami namierzenia. Mierzymy do obrysu żetonu,
        // także gdy jego środek znajduje się poza łukiem.
        let token = state.obstacles.token(target)?;
        crate::geometry::obstacle::lookup(&token.xws)?.outline_on(token.pose?, token.flipped())
    };
    let edges = poly
        .iter()
        .zip(poly.iter().cycle().skip(1))
        .map(|(&a, &b)| (frame.to_local(a), frame.to_local(b)))
        .collect();
    let overlap = super::devices::lock_distance(state, target, me) == Some(0);
    Some(measure_edges(
        Origin::Ship(from),
        edges,
        sectors,
        obstacles,
        prefer_blocked,
        overlap,
    ))
}

enum Origin {
    Ship((Pose, BaseSize)),
    Team(super::devices::Device),
}

fn edges_of(poly: &[Vec2]) -> Vec<Seg> {
    poly.iter()
        .copied()
        .zip(poly.iter().copied().cycle().skip(1))
        .collect()
}

/// Krawędź przedniego łuku żetonu do pomiaru i rysowania w aplikacji.
pub fn team_arc_edges() -> Vec<(Vec2, Vec2)> {
    use crate::geometry::device::{self, DeviceKind, Team};
    let poly = device::outline(DeviceKind::Commando(Team::ClanWren), Pose::default());
    let arc = cone(0., device::COMMANDO_HALF_ARC);
    edges_of(&poly)
        .into_iter()
        .filter_map(|e| clip(e, &arc))
        .collect()
}

/// Pomiar od obrysu oddziału w jego przednim łuku, także do innego obiektu zdalnego.
pub fn team_shot(
    state: &GameState,
    id: ObjectId,
    target: ObjectId,
    prefer_blocked: bool,
) -> Option<Shot> {
    use crate::geometry::device;
    let team = *state.devices.remote(id).filter(|d| d.kind.is_team())?;
    let frame = team.pose.frame();
    let (edges, overlap) = if let Some(t) = state.ship(target) {
        let local = |v: Vec2| frame.to_local(t.pose.frame().to_world(v.x, v.y));
        let edges = square_edges(t.size.mm() / 2.)
            .into_iter()
            .map(|(a, b)| (local(a), local(b)))
            .collect();
        (
            edges,
            device::ship_distance_um(team.kind, team.pose, t.pose, t.size) == 0,
        )
    } else {
        let d = state.devices.remote(target)?;
        let edges = edges_of(&device::outline(d.kind, d.pose))
            .into_iter()
            .map(|(a, b)| (frame.to_local(a), frame.to_local(b)))
            .collect();
        (
            edges,
            device::distance_um(team.kind, team.pose, &device::shape(d.kind, d.pose)) == 0,
        )
    };
    Some(measure_edges(
        Origin::Team(team),
        edges,
        &[Sector::Front],
        &obstacles(state),
        prefer_blocked,
        overlap,
    ))
}

fn measure_edges(
    from: Origin,
    target_edges: Vec<Seg>,
    sectors: &[Sector],
    obstacles: &[Blocker],
    prefer_blocked: bool,
    overlap: bool,
) -> Shot {
    let (frame, base) = match from {
        Origin::Ship((p, size)) => (p.frame(), square_edges(size.mm() / 2.)),
        Origin::Team(d) => (
            d.pose.frame(),
            edges_of(&crate::geometry::device::outline(d.kind, Pose::default())),
        ),
    };
    let base_pairs = closest_pairs(&base, &target_edges);
    let base_distance_um = if overlap {
        0
    } else {
        base_pairs.first().map_or(i64::MAX, |p| to_um(p.d))
    };
    let base_range = range_band(base_distance_um);

    let mut own = Vec::new();
    let mut inside = Vec::new();
    for &s in sectors {
        let halves = match from {
            Origin::Ship((_, size)) => {
                own.extend(arc_edges(s, size));
                region(s, size)
            }
            Origin::Team(_) => {
                let arc = cone(0., crate::geometry::device::COMMANDO_HALF_ARC);
                own.extend(team_arc_edges());
                Some(arc)
            }
        };
        match halves {
            None => inside.extend(target_edges.iter().copied()),
            Some(h) => inside.extend(target_edges.iter().filter_map(|e| clip(*e, &h))),
        }
    }
    let pairs = closest_pairs(&own, &inside);
    let world = |p: Vec2| frame.to_world(p.x, p.y);
    let chosen = choose_line(&pairs, &own, &inside, world, obstacles, prefer_blocked);
    let in_arc = !inside.is_empty();
    let distance_um = pairs.first().map(|p| to_um(p.d));
    // Bazy stykające się: zasięg ataku 0 niezależnie od części w łuku (RR ATTACK, RANGE).
    let range = match distance_um {
        Some(_) if base_distance_um == 0 => Some(0),
        Some(d) => range_band(d),
        None => None,
    };
    Shot {
        in_arc,
        range,
        distance_um,
        closest_points: chosen
            .as_ref()
            .map(|(p, _)| (Point::from_mm(world(p.a)), Point::from_mm(world(p.b)))),
        obstructed_by: chosen.map(|(_, o)| o).unwrap_or_default(),
        base_distance_um,
        base_range,
    }
}

/// Odległość między punktami na macie (µm, bez łuku) i jej pasmo: wolna miarka.
pub fn point_range(a: Point, b: Point) -> (i64, Option<u8>) {
    let dx = f64::from(b.x) - f64::from(a.x);
    let dy = f64::from(b.y) - f64::from(a.y);
    let d = libm::round(libm::sqrt(dx * dx + dy * dy)) as i64;
    (d, range_band(d))
}

/// Ten sam obrys, który bierze udział w ruchu i sprawdzeniu rozstawienia.
pub fn obstacles(state: &GameState) -> Vec<Blocker> {
    super::obstacle::shapes(state)
        .map(|(id, shape)| Blocker::obstacle(id, shape))
        .collect()
}

/// Cel w łuku statku: wynik [`targets_in_arc`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub target: ObjectId,
    pub in_arc: bool,
    /// Zasięg ataku w łuku (0..=5), `None` poza łukiem albo dalej.
    pub range: Option<u8>,
    pub closest_points: Option<(Point, Point)>,
    pub obstructed_by: Vec<ObjectId>,
    /// Zasięg baza-baza (bez łuku).
    pub base_range: Option<u8>,
    /// Cel w pasie bullseye mierzącego.
    pub bullseye: bool,
}

/// Wszystkie inne jednostki na stole z pomiarem w łuku `arc` statku `ship` (wieżyczka w swoim
/// obecnym kierunku), rosnąco po identyfikatorze. Nieistniejący statek: pusta lista.
pub fn targets_in_arc(state: &GameState, ship: ObjectId, arc: ArcKind) -> Vec<Target> {
    let Some(me) = state.ship(ship) else {
        return Vec::new();
    };
    let sectors = arc.sectors(me.turret);
    let obstacles = obstacles(state);
    let mut ids = state
        .ships
        .keys()
        .copied()
        .chain(
            state
                .devices
                .tokens
                .iter()
                .filter(|d| d.kind.is_remote())
                .map(|d| d.id),
        )
        .filter(|&id| id != ship)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.into_iter()
        .filter_map(|id| {
            let shot = measure_unit(state, me, id, &sectors, &obstacles, false)?;
            let bullseye = measure_unit(state, me, id, &[Sector::Bullseye], &[], false)?.in_arc;
            Some(Target {
                target: id,
                in_arc: shot.in_arc,
                range: shot.range,
                closest_points: shot.closest_points,
                obstructed_by: shot.obstructed_by,
                base_range: shot.base_range,
                bullseye,
            })
        })
        .collect()
}

// --- Broń i deklaracja ataku -----------------------------------------------------------------

/// Broń ataku wskazana przez gracza (LEG-6: silnik nie wybiera za gracza). Nowe warianty tylko
/// na końcu (pole akcji `Engage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Weapon {
    /// Broń główna w łuku `arc` = indeks w `ShipCard::attacks`.
    Primary { arc: u8 },
    /// Broń specjalna z ulepszenia o indeksie `card` w `ShipCard::upgrades`.
    Card { card: u8 },
}

impl Default for Weapon {
    fn default() -> Self {
        Weapon::Primary { arc: 0 }
    }
}

/// Dane broni potrzebne do legalności, kosztu, liczby kości i porównania.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponStats {
    pub arc: ArcKind,
    pub value: u8,
    pub min_range: u8,
    pub max_range: u8,
    /// Premia zasięgu (RNG-1, RNG-2): wszystkie bronie poza ordnance.
    pub range_bonus: bool,
    /// Żeton wymagany do deklaracji (broń specjalna; broń główna bez wymagań).
    pub requires: AttackReq,
    /// Ładunki karty pobierane przy deklaracji (broń główna 0).
    pub charge_cost: u8,
    /// Skutek trafienia (broń główna: zwykłe obrażenia).
    pub on_hit: OnHit,
}

impl WeaponStats {
    pub(super) fn commando() -> Self {
        Self {
            min_range: 1,
            max_range: 2,
            charge_cost: 1,
            range_bonus: false,
            ..Self::primary(ArcKind::Front, 2)
        }
    }

    /// Broń główna w łuku `arc` (zasięg 0-3, premia zasięgu, bez wymagań i kosztu).
    pub fn primary(arc: ArcKind, value: u8) -> Self {
        WeaponStats {
            arc,
            value,
            min_range: PRIMARY_RANGE.0,
            max_range: PRIMARY_RANGE.1,
            range_bonus: true,
            requires: AttackReq::default(),
            charge_cost: 0,
            on_hit: OnHit::Damage,
        }
    }
}

/// Bronie statku z karty: najpierw łuki broni głównej, potem ulepszenia z atakiem na aktywnej
/// stronie (strona B karty dwustronnej nie ma ataku w danych). Łuk o nieznanej nazwie jest
/// pomijany. Broń ze slotu z `ShipCard::turret_slots` z łukiem przednim mierzy łukiem
/// wieżyczki (krok 12b.4). Statek bez karty nie ma broni.
pub fn weapons(ship: &Ship) -> Vec<(Weapon, WeaponStats)> {
    let Some(card) = &ship.card else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // RR Arc: podwójny wskaźnik wyznacza dwa przeciwległe łuki wieżyczki.
    // Warunek Hodo na K-wingu korzysta z obu, tak jak jego broń podstawowa.
    let mut turret_arc = ArcKind::SingleTurret;
    for (i, a) in card.attacks.iter().enumerate() {
        if let (Some(arc), Ok(i)) = (ArcKind::parse(&a.arc), u8::try_from(i)) {
            if arc == ArcKind::DoubleTurret {
                turret_arc = arc;
            }
            out.push((
                Weapon::Primary { arc: i },
                WeaponStats::primary(arc, a.value),
            ));
        }
    }
    for (i, u) in card.upgrades.iter().enumerate() {
        let Ok(i) = u8::try_from(i) else { continue };
        if ship.flipped.contains(&i) {
            continue;
        }
        if let Some(a) = &u.attack
            && let Some(arc) = ArcKind::parse(&a.arc)
        {
            let turret = arc == ArcKind::Front && card.turret_slots.contains(&u.slot);
            out.push((
                Weapon::Card { card: i },
                WeaponStats {
                    arc: if turret { turret_arc } else { arc },
                    value: a.value,
                    min_range: a.min_range,
                    max_range: a.max_range,
                    range_bonus: !a.ordnance,
                    requires: a.requires,
                    charge_cost: a.charge_cost,
                    on_hit: a.on_hit,
                },
            ));
        }
    }
    out
}

/// Dane jednej broni statku.
pub fn weapon(ship: &Ship, w: Weapon) -> Option<WeaponStats> {
    weapons(ship)
        .into_iter()
        .find(|(x, _)| *x == w)
        .map(|(_, s)| s)
}

/// Statek ma łuk wieżyczki (broń główna albo ulepszenie, także broń ze slotu mierzonego
/// wieżyczką, `ShipCard::turret_slots`): może obracać wskaźnik.
pub fn has_turret(ship: &Ship) -> bool {
    ship.card.as_ref().is_some_and(|c| {
        let slot_turret = c.upgrades.iter().any(|u| {
            c.turret_slots.contains(&u.slot)
                && u.attack
                    .as_ref()
                    .is_some_and(|a| ArcKind::parse(&a.arc) == Some(ArcKind::Front))
        });
        slot_turret
            || c.attacks
                .iter()
                .map(|a| a.arc.as_str())
                .chain(
                    c.upgrades
                        .iter()
                        .filter_map(|u| u.attack.as_ref())
                        .map(|a| a.arc.as_str()),
                )
                .any(|a| ArcKind::parse(a).is_some_and(ArcKind::is_turret))
    })
}

/// Wymaganie broni spełnione przez żetony atakującego `me` przy ataku na `target` (wystarczy
/// jeden z zaznaczonych; namierzenie tylko na obrońcę). Broń bez wymagań: zawsze.
pub fn requirement_met(me: &Ship, target: ObjectId, req: AttackReq) -> bool {
    !req.any()
        || (req.lock && me.token_count(Token::Lock { target }) > 0)
        || (req.focus && me.token_count(Token::Focus) > 0)
        || (req.calculate && me.token_count(Token::Calculate) > 0)
}

/// Składnik liczby kości (do dziennika).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DiceNote {
    /// Zasięg 1: +1 kość ataku (RNG-1).
    CloseRange,
    /// Zasięg 3: +1 kość obrony (RNG-2).
    LongRange,
    /// Przesłonięcie przeszkodą: +1 kość obrony (OBS-1).
    Obstructed,
    /// Atakujący ma deplete: -1 kość ataku (DEP-1).
    Deplete,
    /// Obrońca ma strain: -1 kość obrony (STN-1).
    Strain,
    /// Obrońca z peleryną: zwrotność +2, czyli +2 kości obrony (RR CLOAK; krok 12b.2).
    Cloak,
    /// Obrońca "tractored": -1 kość obrony (RR TRACTOR, TRB-1; krok 12b.2).
    Tractor,
    /// Atakujący z odkrytą kartą Weapons Failure: -1 kość ataku (krok 12b.5).
    WeaponsFailure,
    /// Obrońca z odkrytą kartą Structural Damage: -1 kość obrony (krok 12b.5).
    StructuralDamage,
    CardAttack(i32),
    CardDefense(i32),
}

/// Niektóre statki potrzebują kilku żetonów. Sprawdź ten sam próg przy
/// liczeniu kości i przy zdejmowaniu żetonu po zastosowaniu efektu.
pub(super) fn token_penalty(state: &GameState, id: ObjectId, token: Token) -> bool {
    let Some(ship) = state.ship(id) else {
        return false;
    };
    let n = ship.token_count(token);
    n > 0
        && hooks::last(state, id, ship, |h| {
            (*h == Hook::StrainDepleteThreshold).then_some(())
        })
        .is_none_or(|(_, threshold)| i32::from(n) >= threshold)
}

/// R5-TK dotyczy innych przyjaznych statków, nigdy samego strzelca ani urządzeń.
pub fn friendly_attack(state: &GameState, id: ObjectId, target: ObjectId) -> bool {
    id != target
        && state.ship(target).is_some()
        && state.ship(id).is_some_and(|ship| {
            hooks::friendly(state, id, target)
                && hooks::last(state, id, ship, |h| {
                    (*h == Hook::FriendlyAttack).then_some(())
                })
                .is_some()
        })
}

/// Kierunek strzału z podwójnej wieżyczki ustalamy według bazy celu.
/// Wskaźnik może zmienić położenie po tym ataku.
pub(super) fn turret_sector(
    state: &GameState,
    me: &Ship,
    target: ObjectId,
    arc: ArcKind,
) -> Option<TurretFacing> {
    if !arc.is_turret() {
        return None;
    }
    if arc == ArcKind::DoubleTurret
        && !measure_unit(state, me, target, &[me.turret.sector()], &[], false)
            .is_some_and(|s| s.in_arc)
    {
        Some(me.turret.opposite())
    } else {
        Some(me.turret)
    }
}

/// Wyjątki deklaracji działają tylko na konkretną broń i cel. Używamy
/// tego samego kontekstu dla porównania bliższych celów.
fn check_attack_permissions(
    state: &GameState,
    me: &Ship,
    attack: &crate::state::Attack,
    req: AttackReq,
) -> Result<(), RuleError> {
    let (ship, target) = (attack.attacker, attack.defender);
    let mut allowed = !super::tokens::disarmed(me);
    let mut meets_req = requirement_met(me, target, req);
    if !allowed || !meets_req {
        let mut ctx = RunCtx {
            each: Some(target),
            attack: Some((ship, target)),
            fight: Some(Box::new(attack.clone())),
            ..Default::default()
        };
        hooks::visit_ctx(
            state,
            ship,
            me,
            &mut ctx,
            |h| match h {
                Hook::AttackWhileDisarmed => Some(true),
                Hook::DisarmedPrimaryBullseye
                    if matches!(attack.weapon, Weapon::Primary { .. }) && attack.bullseye =>
                {
                    Some(true)
                }
                Hook::IgnoreFocusOrLock
                    if (req.lock || req.focus) && matches!(attack.weapon, Weapon::Card { .. }) =>
                {
                    Some(false)
                }
                Hook::IgnoreLockRequirement if req.lock => Some(false),
                Hook::IgnoreTokenRequirement => Some(false),
                _ => None,
            },
            |permission, _, _| {
                if permission {
                    allowed = true;
                } else {
                    meets_req = true;
                }
            },
        );
    }
    if !allowed || super::tokens::cloaked(me) {
        return Err(if me.token_count(Token::Disarm) > 0 {
            RuleError::Disarmed { ship }
        } else {
            RuleError::Cloaked { ship }
        });
    }
    if !meets_req {
        return Err(RuleError::WeaponRequirement {
            ship,
            target,
            need: req,
        });
    }
    Ok(())
}

pub(super) fn base_agility(state: &GameState, id: ObjectId, ship: &Ship) -> i32 {
    state
        .abilities
        .timed
        .iter()
        .rev()
        .find(|r| r.ship == id && r.hook == Hook::AgilityValue)
        .map_or_else(
            || ship.card.as_ref().map_or(0, |c| i32::from(c.agility)),
            |r| r.value,
        )
}

/// RR FAQ, Objects (Qi'ra / Trick Shot). Odnotowujemy przesłonięcie
/// nawet wtedy, gdy żadna z przeszkód nie zwiększa liczby kości obrony.
/// Stan namierzeń jest stanem z chwili deklaracji, przed ich wydaniem.
pub(super) fn ignores_obstruction(
    st: &GameState,
    attacker: ObjectId,
    defender: ObjectId,
    dice: &AttackDice,
) -> bool {
    if dice.obstructed_by.is_empty() {
        return false;
    }
    let Some(ship) = st.ship(attacker) else {
        return false;
    };
    let mut distant = false;
    if matches!(dice.weapon, Weapon::Primary { .. }) {
        hooks::visit(
            st,
            attacker,
            ship,
            Some(defender),
            |h| (*h == Hook::IgnoreDistantObstacles).then_some(()),
            |(), _| distant = true,
        );
    }
    dice.obstructed_by.iter().all(|&id| {
        super::obstacle_effects::ignored(st, attacker, id, false, true)
            || (distant && !super::obstacle::at_zero_of(st, ship.pose, ship.size, id))
    })
}

pub(super) struct Counts {
    pub attack: u8,
    pub defense: u8,
    pub cap: [u8; 2],
    notes: Vec<DiceNote>,
    closest: bool,
}

/// Liczba kości ataku i obrony z danych broni, zasięgu i przesłonięcia (zamrożonych przy
/// deklaracji) oraz bieżących żetonów atakującego `me` i obrońcy `t` (R4; wspólne dla
/// [`declare`] i `rules::combat`). Każda liczba w 0..=[`MAX_ATTACK_DICE`].
pub(super) fn dice_counts(
    state: &GameState,
    a: &crate::state::Attack,
    stats: &WeaponStats,
    me: Option<&Ship>,
    t: Option<&Ship>,
) -> Counts {
    let range = a.range;
    let obstructed = a.obstructed;
    // Przy rzucie Env korzysta bezpośrednio z ataku w stanie. Podgląd innego
    // strzału musi mieć własny kontekst również podczas trwającej walki.
    let mut ctx = RunCtx {
        attack: Some((a.attacker, a.defender)),
        fight: state
            .attack
            .as_ref()
            .is_none_or(|live| !std::ptr::eq(live, a))
            .then(|| Box::new(a.clone())),
        ..Default::default()
    };
    let mut notes = Vec::new();
    let mut bonus = [stats.range_bonus; 2];
    let mut changes = a.dice_mod.map(i32::from);
    let primary_zero = range == 0 && matches!(a.weapon, Weapon::Primary { .. });
    if primary_zero {
        changes[0] = changes[0].min(0);
    }
    let mut closest = false;
    let mut cap = [i32::from(MAX_ATTACK_DICE); 2];
    if range > 0
        && a.flags
            .contains(&crate::ability::AttackFlag::DefenseLimitedByHits)
    {
        cap[1] = [crate::state::DieFace::Hit, crate::state::DieFace::Crit]
            .into_iter()
            .map(|face| i32::from(super::combat::attack_results(state, a, face)))
            .sum();
    }
    for (side, (id, ship)) in [(a.attacker, me), (a.defender, t)].into_iter().enumerate() {
        let Some(ship) = ship else {
            if let Some(rule) = state
                .abilities
                .timed
                .iter()
                .rev()
                .find(|t| t.ship == id && t.hook == Hook::RangeBonus)
            {
                bonus[side] = rule.value > 0;
            }
            continue;
        };
        hooks::visit_ctx(
            state,
            id,
            ship,
            &mut ctx,
            |h| match h {
                Hook::RangeBonus => Some(Hook::RangeBonus),
                Hook::MustTargetClosest if side == 0 => Some(Hook::MustTargetClosest),
                Hook::AttackDice if side == 0 => Some(Hook::AttackDice),
                Hook::MaxAttackDice if side == 0 => Some(Hook::MaxAttackDice),
                Hook::MaxDefenseDice if side == 1 => Some(Hook::MaxDefenseDice),
                Hook::DefenseDice if side == 1 => Some(Hook::DefenseDice),
                _ => None,
            },
            |hook, value, enemy| match hook {
                Hook::MustTargetClosest => closest = true,
                Hook::MaxAttackDice | Hook::MaxDefenseDice => {
                    if !(range == 0 && enemy && side == 1) {
                        cap[side] = cap[side].min(value.max(0));
                    }
                }
                Hook::RangeBonus => bonus[side] = value > 0,
                Hook::AttackDice if primary_zero && value > 0 => (),
                Hook::DefenseDice if range == 0 && enemy && value < 0 => (),
                _ => changes[side] = changes[side].saturating_add(value),
            },
        );
    }
    let mut attack = i32::from(stats.value);
    let mut defense = t.map_or_else(
        || match state.devices.remote(a.defender).map(|d| d.kind) {
            Some(k) if k.is_buoy() || k == crate::geometry::device::DeviceKind::Drk1 => 3,
            Some(crate::geometry::device::DeviceKind::BuzzSwarm) => 1,
            Some(k) if k.is_team() => 2,
            _ => 0,
        },
        |t| base_agility(state, a.defender, t),
    );
    if bonus[0] && range == 1 {
        attack += 1;
        notes.push(DiceNote::CloseRange);
    }
    if token_penalty(state, a.attacker, Token::Deplete) {
        attack -= 1;
        notes.push(DiceNote::Deplete);
    }
    // FlyCasual: WeaponsFailure.cs:39-44 (krok 12b.5; tylko karta odkryta).
    for _ in 0..me.map_or(0, |s| crit_count(s, DamageKind::WeaponsFailure)) {
        attack -= 1;
        notes.push(DiceNote::WeaponsFailure);
    }
    if bonus[1] && range == 3 {
        defense += 1;
        notes.push(DiceNote::LongRange);
    }
    if obstructed
        && !a
            .flags
            .contains(&crate::ability::AttackFlag::IgnoreObstruction)
    {
        defense += 1;
        notes.push(DiceNote::Obstructed);
    }
    if let Some(t) = t {
        if super::tokens::cloaked(t) {
            defense += 2;
            notes.push(DiceNote::Cloak);
        }
        if token_penalty(state, a.defender, Token::Strain) {
            defense -= 1;
            notes.push(DiceNote::Strain);
        }
        if super::tokens::tractored(t) {
            defense -= 1;
            notes.push(DiceNote::Tractor);
        }
        // FlyCasual: StructuralDamage.cs:28-35 (krok 12b.5; tylko karta odkryta).
        for _ in 0..crit_count(t, DamageKind::StructuralDamage) {
            defense -= 1;
            notes.push(DiceNote::StructuralDamage);
        }
    }
    let clamp = |v: i32| u8::try_from(v.clamp(0, i32::from(MAX_ATTACK_DICE))).unwrap_or(0);
    if changes[0] != 0 {
        notes.push(DiceNote::CardAttack(changes[0]));
    }
    if changes[1] != 0 {
        notes.push(DiceNote::CardDefense(changes[1]));
    }
    Counts {
        attack: clamp(attack.saturating_add(changes[0]).min(cap[0])),
        defense: clamp(defense.saturating_add(changes[1]).min(cap[1])),
        cap: cap.map(clamp),
        notes,
        closest,
    }
}

/// Liczba kości ataku i obrony policzona przy deklaracji ataku.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackDice {
    pub weapon: Weapon,
    /// Faktycznie użyty łuk, także po zmianie wymagania broni.
    pub arc: ArcKind,
    pub range: u8,
    pub attack: u8,
    pub defense: u8,
    pub bullseye: bool,
    pub obstructed_by: Vec<ObjectId>,
    pub notes: Vec<DiceNote>,
}

/// Sprawdza atak `ship` na `target` bronią `weapon` i liczy kości (LEG-1, LEG-2, LEG-3, LEG-5;
/// RNG-1, RNG-2, OBS-1, STN-1, DEP-1).
///
/// `Ok(None)`: rdzeń nie ma czego sprawdzić - nieistniejący statek albo cel, cel własny (błąd
/// formalny zgłasza reducer) albo statek testowy bez karty (bez danych broni; deklaracja jak
/// przed etapem 11). Broń specjalna (krok 12b.4): najpierw ładunki karty
/// (`RuleError::CannotPayWeapon`), potem łuk i zasięg, na końcu żeton wymagania
/// (`RuleError::WeaponRequirement`). Potem obowiązuje ewentualne ograniczenie do najbliższego pasma.
pub fn declare(
    state: &GameState,
    ship: ObjectId,
    target: ObjectId,
    weapon_choice: Weapon,
) -> Result<Option<AttackDice>, RuleError> {
    declare_line(state, ship, target, weapon_choice, false)
}

pub(crate) fn declare_line(
    state: &GameState,
    ship: ObjectId,
    target: ObjectId,
    weapon_choice: Weapon,
    prefer_blocked: bool,
) -> Result<Option<AttackDice>, RuleError> {
    if let Some(d) = state.devices.remote(ship).filter(|d| d.kind.is_team()) {
        if state.unit_owner(target) != Some(d.owner.opponent()) {
            return Ok(None);
        }
        if weapon_choice != Weapon::default() {
            return Err(RuleError::NoWeapon { ship });
        }
        if d.charges == 0 {
            return Err(RuleError::CannotPayWeapon { ship, cost: 1 });
        }
        if state.ships.values().any(|s| {
            s.owner != d.owner
                && crate::geometry::device::ship_distance_um(d.kind, d.pose, s.pose, s.size) == 0
        }) {
            return Err(RuleError::TeamEnemyAtZero);
        }
        let Some(shot) = team_shot(state, ship, target, prefer_blocked) else {
            return Ok(None);
        };
        if !shot.in_arc {
            return Err(RuleError::NotInArc { ship, target });
        }
        let stats = WeaponStats::commando();
        let range = shot
            .range
            .filter(|r| (stats.min_range..=stats.max_range).contains(r))
            .ok_or(RuleError::OutOfRange { ship, target })?;
        let mut dice = AttackDice {
            weapon: weapon_choice,
            arc: stats.arc,
            range,
            attack: 0,
            defense: 0,
            bullseye: false,
            obstructed_by: shot.obstructed_by,
            notes: vec![],
        };
        let a = super::combat::declared_attack(state, ship, target, &dice, false);
        let counts = dice_counts(state, &a, &stats, None, state.ship(target));
        dice.attack = counts.attack;
        dice.defense = counts.defense;
        dice.notes = counts.notes;
        return Ok(Some(dice));
    }
    let (Some(me), Some(owner)) = (state.ship(ship), state.unit_owner(target)) else {
        return Ok(None);
    };
    if me.owner == owner && !friendly_attack(state, ship, target) {
        return Ok(None);
    }
    if super::obstacle::attack_blocked(
        state,
        ship,
        me,
        matches!(weapon_choice, Weapon::Card { .. }),
    ) {
        return Err(RuleError::OnObstacle);
    }
    if me.card.is_none() {
        return Ok(None);
    }
    let mut stats = weapon(me, weapon_choice).ok_or(RuleError::NoWeapon { ship })?;
    // FlyCasual: GenericSpecialWeapon.cs:73 (LEG-3); u nas koszt N ładunków, nie "ma ładunek".
    if let Weapon::Card { card } = weapon_choice
        && stats.charge_cost > 0
        && !super::ability::steps_dice::prepaid(state, ship, weapon_choice, None)
        && me.counter(Counter::UpgradeCharges(card)) < u16::from(stats.charge_cost)
    {
        return Err(RuleError::CannotPayWeapon {
            ship,
            cost: stats.charge_cost,
        });
    }
    let has = |h: Hook| hooks::last(state, ship, me, |x| (*x == h).then_some(())).is_some();
    let slot = match weapon_choice {
        Weapon::Card { card } => me
            .card
            .as_ref()
            .and_then(|c| c.upgrades.get(usize::from(card)))
            .map(|u| u.slot.as_str()),
        _ => None,
    };
    let warhead = matches!(slot, Some("Missile" | "Torpedo"));
    if warhead && has(Hook::ExtendWarheadRange) {
        stats.min_range = stats.min_range.saturating_sub(1);
        stats.max_range = stats.max_range.saturating_add(1).min(3);
    }
    let blockers = obstacles(state);
    let line = |arc: ArcKind| {
        measure_unit(
            state,
            me,
            target,
            &arc.sectors(me.turret),
            &blockers,
            prefer_blocked,
        )
    };
    let Some(mut shot) = line(stats.arc) else {
        return Ok(None);
    };
    let expanded = close_bullseye(state, ship, me, target);
    if expanded
        && stats.arc == ArcKind::Bullseye
        && !shot.in_arc
        && let Some(other) = line(ArcKind::Front)
    {
        shot = other;
    }
    if slot.is_some()
        && !(shot.in_arc
            && shot
                .range
                .is_some_and(|r| (stats.min_range..=stats.max_range).contains(&r)))
    {
        let alternative = match stats.arc {
            ArcKind::Front if has(Hook::RearSpecial) => {
                Some((ArcKind::Rear, stats.min_range, stats.max_range))
            }
            ArcKind::Front if warhead && has(Hook::RearWarhead) => Some((ArcKind::Rear, 1, 2)),
            ArcKind::Bullseye
                if slot == Some("Cannon") && has_turret(me) && has(Hook::TurretCannon) =>
            {
                Some((ArcKind::SingleTurret, 2, 2))
            }
            _ => None,
        };
        if let Some((arc, min, max)) = alternative
            && let Some(other) = line(arc).filter(|s| s.in_arc)
        {
            shot = other;
            stats.arc = arc;
            stats.min_range = min;
            stats.max_range = max;
        }
    }
    let sectors = stats.arc.sectors(me.turret);
    if !shot.in_arc {
        return Err(RuleError::NotInArc { ship, target });
    }
    if let Some(facing) = turret_sector(state, me, target, stats.arc)
        && me
            .attacks_round
            .iter()
            .any(|r| r.exhausted_turret == Some(facing))
    {
        return Err(RuleError::NotInArc { ship, target });
    }
    let range = shot
        .range
        .map(|r| {
            if r == 0 && has(Hook::TreatZeroAsOne) {
                1
            } else {
                r
            }
        })
        .filter(|r| (stats.min_range..=stats.max_range).contains(r))
        .ok_or(RuleError::OutOfRange { ship, target })?;
    let bullseye = expanded
        || measure_unit(state, me, target, &[Sector::Bullseye], &[], false)
            .is_some_and(|s| s.in_arc);
    let mut dice = AttackDice {
        weapon: weapon_choice,
        arc: stats.arc,
        range,
        attack: 0,
        defense: 0,
        bullseye,
        obstructed_by: shot.obstructed_by,
        notes: Vec::new(),
    };
    let bonus = ability::attack_grant(state, ship).is_some();
    let a = super::combat::declared_attack(state, ship, target, &dice, bonus);
    check_attack_permissions(state, me, &a, stats.requires)?;
    let counts = dice_counts(state, &a, &stats, Some(me), state.ship(target));
    // Porównujemy pasma tej samej broni. Remis pozostawia wybór graczowi.
    if counts.closest
        && range > stats.min_range
        && state.ships.iter().any(|(&id, other)| {
            if id == target
                || other.owner == me.owner
                || (bonus
                    && ability::steps_dice::bonus_mismatch(state, ship, id, weapon_choice)
                        .is_some())
            {
                return false;
            }
            let alt = measure((me.pose, me.size), (other.pose, other.size), &sectors, &[]);
            let Some(r) = alt
                .range
                .filter(|r| alt.in_arc && (stats.min_range..range).contains(r))
            else {
                return false;
            };
            let mut candidate = a.clone();
            candidate.defender = id;
            candidate.range = r;
            candidate.bullseye = close_bullseye(state, ship, me, id)
                || measure_unit(state, me, id, &[Sector::Bullseye], &[], false)
                    .is_some_and(|s| s.in_arc);
            candidate.obstructed = !alt.obstructed_by.is_empty();
            check_attack_permissions(state, me, &candidate, stats.requires).is_ok()
        })
    {
        return Err(RuleError::CloserTargetRequired { ship });
    }
    dice.attack = counts.attack;
    dice.defense = counts.defense;
    dice.notes = counts.notes;
    Ok(Some(dice))
}

/// `RotateTurret`: statek z kartą musi mieć łuk wieżyczki; statek z `turret_front_rear`
/// obraca go tylko na przód albo tył (krok 12b.4). Nieistniejący albo cudzy statek przechodzi
/// (błąd formalny zgłasza reducer).
pub fn check_rotate(
    state: &GameState,
    actor: PlayerId,
    ship: ObjectId,
    facing: TurretFacing,
) -> Result<(), RuleError> {
    match state.ship(ship) {
        Some(s) if s.owner == actor && !has_turret(s) => Err(RuleError::NoTurret { ship }),
        Some(s)
            if s.owner == actor
                && facing == TurretFacing::Rear
                && super::ability::hooks::last(state, ship, s, |h| {
                    (*h == crate::ability::Hook::NoRearTurret).then_some(())
                })
                .is_some() =>
        {
            Err(RuleError::TurretRestricted { ship })
        }
        Some(s) if s.owner == actor && !TurretFacing::for_ship(s).contains(&facing) => {
            Err(RuleError::TurretRestricted { ship })
        }
        _ => Ok(()),
    }
}
