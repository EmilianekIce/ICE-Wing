//! Poza obiektu na macie i przejście z lokalnego przesunięcia (jak wpis LUT) do pozy świata.

use core::f64::consts::PI;

use super::shape::Vec2;

/// Pełny obrót w milistopniach.
pub const FULL_TURN: i32 = 360_000;

/// Poza na macie: pozycja środka bazy w mikrometrach, kąt w milistopniach 0..360000.
///
/// Kąt 0 to +Y, dodatni zgodnie z ruchem wskazówek zegara (jak `rotY` w LUT modu).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Pose {
    pub x: i32,
    pub y: i32,
    pub heading: i32,
}

impl Pose {
    /// Tworzy pozę; kąt jest sprowadzany do zakresu 0..360000.
    pub const fn new(x: i32, y: i32, heading: i32) -> Self {
        Self {
            x,
            y,
            heading: heading.rem_euclid(FULL_TURN),
        }
    }

    /// Tworzy pozę z milimetrów i stopni (kwantowanie do µm i milistopni).
    pub fn from_mm(x_mm: f64, y_mm: f64, heading_deg: f64) -> Self {
        Self::new(quantize(x_mm), quantize(y_mm), quantize(heading_deg))
    }

    pub fn x_mm(self) -> f64 {
        f64::from(self.x) / 1000.0
    }

    pub fn y_mm(self) -> f64 {
        f64::from(self.y) / 1000.0
    }

    pub fn heading_deg(self) -> f64 {
        f64::from(self.heading) / 1000.0
    }

    /// Lustro względem osi Y (x -> -x, kąt -> -kąt).
    pub const fn mirrored(self) -> Self {
        Self::new(-self.x, self.y, -self.heading)
    }

    pub(crate) fn frame(self) -> Frame {
        let (sin, cos) = sin_cos(self.heading);
        Frame {
            x_mm: self.x_mm(),
            y_mm: self.y_mm(),
            sin,
            cos,
        }
    }
}

/// Lokalne przesunięcie względem statku: w prawo i do przodu (mm), obrót (stopnie, zgodnie z zegarem).
/// To jest wpis LUT modu: `right` = `x`, `fwd` = `z`, `rot` = `rotY`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Offset {
    pub right: f64,
    pub fwd: f64,
    pub rot: f64,
}

/// Układ lokalny pozy (f64, tylko do obliczeń).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Frame {
    x_mm: f64,
    y_mm: f64,
    sin: f64,
    cos: f64,
}

impl Frame {
    /// Wektor lokalny (w prawo, do przodu) obrócony do osi świata, bez przesunięcia.
    fn rotate(self, right: f64, fwd: f64) -> (f64, f64) {
        (
            right * self.cos + fwd * self.sin,
            -right * self.sin + fwd * self.cos,
        )
    }

    /// Punkt lokalny (mm) w układzie świata (mm).
    pub fn to_world(self, right: f64, fwd: f64) -> Vec2 {
        let (dx, dy) = self.rotate(right, fwd);
        Vec2::new(self.x_mm + dx, self.y_mm + dy)
    }

    /// Punkt świata (mm) w układzie lokalnym: `x` w prawo, `y` do przodu (odwrotność
    /// [`Frame::to_world`]).
    pub fn to_local(self, p: Vec2) -> Vec2 {
        let (dx, dy) = (p.x - self.x_mm, p.y - self.y_mm);
        Vec2::new(dx * self.cos - dy * self.sin, dx * self.sin + dy * self.cos)
    }
}

/// Stosuje lokalne przesunięcie do pozy startowej i kwantuje wynik.
///
/// Przesunięcie jest kwantowane osobno i dodawane do całkowitej pozy startowej, więc wynik
/// nie zależy od położenia na macie (tylko od kąta startowego).
pub(crate) fn apply(start: Pose, off: Offset) -> Pose {
    let (dx, dy) = start.frame().rotate(off.right, off.fwd);
    Pose::new(
        start.x.wrapping_add(quantize(dx)),
        start.y.wrapping_add(quantize(dy)),
        start.heading.wrapping_add(quantize(off.rot)),
    )
}

/// mm -> µm albo stopnie -> milistopnie, zaokrąglenie połówek od zera (`libm::round`).
fn quantize(v: f64) -> i32 {
    libm::round(v * 1000.0) as i32
}

/// Sinus i cosinus kąta w milistopniach. Ćwiartki są wydzielane dokładnie, więc kąty
/// 0/90/180/270 stopni dają dokładne 0 i 1.
fn sin_cos(heading: i32) -> (f64, f64) {
    let h = heading.rem_euclid(FULL_TURN);
    let rest = f64::from(h % 90_000) * (PI / 180_000.0);
    let (s, c) = (libm::sin(rest), libm::cos(rest));
    match h / 90_000 {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_pose_heading_normalized() {
        assert_eq!(Pose::new(0, 0, -90_000).heading, 270_000);
        assert_eq!(Pose::new(0, 0, 720_000).heading, 0);
        assert_eq!(
            Pose::from_mm(1.0, -2.5, 45.0),
            Pose::new(1000, -2500, 45_000)
        );
    }

    #[test]
    fn geometry_pose_axes() {
        // Kąt 90 stopni: przód to +X, prawo to -Y.
        let p = Pose::new(1000, 2000, 90_000);
        let moved = apply(
            p,
            Offset {
                right: 0.0,
                fwd: 10.0,
                rot: 0.0,
            },
        );
        assert_eq!(moved, Pose::new(11_000, 2000, 90_000));
        let moved = apply(
            p,
            Offset {
                right: 10.0,
                fwd: 0.0,
                rot: 0.0,
            },
        );
        assert_eq!(moved, Pose::new(1000, -8000, 90_000));
    }
}
