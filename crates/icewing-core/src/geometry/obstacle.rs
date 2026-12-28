//! Żetony przeszkód. Współrzędne lokalne są całkowite i wspólne dla obu graczy,
//! niezależnie od dostępności modeli i tekstur w lokalnej paczce.

use super::{Pose, Shape, Vec2, shape::TokenGeometry};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ObstacleKind {
    Asteroid,
    Debris,
    Gas,
    Blaze,
    ElectroChaff,
    LooseCargo,
    SpareParts,
}

/// Wierzchołki biegną przeciwnie do ruchu wskazówek zegara. Części wypukłe indeksują ten sam obrys,
/// żeby rysunek i testy kolizji miały identyczne krawędzie, również we wcięciach.
#[derive(Debug, PartialEq, Eq)]
pub struct ObstacleDef {
    pub xws: &'static str,
    pub kind: ObstacleKind,
    /// Nazwa bazowa modelu w katalogu media/obstacles/models.
    pub model: &'static str,
    um_per_unit: u32,
    vertices: &'static [(i32, i32)],
    parts: &'static [&'static [u8]],
}

impl ObstacleDef {
    /// Skala pozioma dla modelu z paczki. Obrys już uwzględnia tę skalę.
    pub fn mm_per_unit(&self) -> f64 {
        f64::from(self.um_per_unit) / 1000.
    }

    /// Każda część wypukła wskazuje wierzchołki z `outline` awersu w kolejności obiegu.
    pub fn part_indices(&self) -> &'static [&'static [u8]] {
        self.parts
    }

    fn geometry(&self) -> TokenGeometry {
        TokenGeometry {
            vertices: self.vertices,
            parts: self.parts,
        }
    }

    /// Zewnętrzna krawędź awersu w mm, bez powtórzenia pierwszego punktu.
    pub fn outline(&self, pose: Pose) -> Vec<Vec2> {
        self.outline_on(pose, false)
    }

    /// Obrys obu stron biegnie przeciwnie do ruchu wskazówek zegara.
    /// Rewers odbija lokalne X przed obrotem i przesunięciem żetonu.
    pub fn outline_on(&self, pose: Pose, flipped: bool) -> Vec<Vec2> {
        self.geometry().outline_on(pose, flipped)
    }

    pub fn shape(&self, pose: Pose) -> Shape {
        self.shape_on(pose, false)
    }

    /// Kształt kolizyjny tej samej strony żetonu co w [`Self::outline_on`].
    pub fn shape_on(&self, pose: Pose, flipped: bool) -> Shape {
        self.geometry().shape_on(pose, flipped)
    }
}

pub fn lookup(xws: &str) -> Option<&'static ObstacleDef> {
    CATALOG.iter().find(|def| def.xws == xws)
}

include!("obstacle_data.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{BaseSize, Blocker, parse_code, resolve_move};
    use std::collections::BTreeSet;

    fn area(points: &[Vec2]) -> f64 {
        let next = points.iter().cycle().skip(1);
        points
            .iter()
            .zip(next)
            .map(|(a, b)| a.x * b.y - a.y * b.x)
            .sum::<f64>()
            / 2.
    }

    #[test]
    fn catalogue_preserves_concavity_area_and_orientation() {
        let mut names = BTreeSet::new();
        let mut models = BTreeSet::new();
        assert_eq!(CATALOG.len(), 30);
        for def in CATALOG {
            assert!(names.insert(def.xws));
            assert!(models.insert(def.model));
            let pose = Pose::from_mm(-81., 125., 37.5);
            let frame = pose.frame();
            let front = def.outline(pose);
            let back = def.outline_on(pose, true);
            let reflected: Vec<_> = def
                .outline(Pose::default())
                .iter()
                .rev()
                .map(|p| frame.to_world(-p.x, p.y))
                .collect();
            assert_eq!(back, reflected, "{}", def.xws);
            assert!((area(&front) - area(&back)).abs() < 1e-7, "{}", def.xws);
            check_parts(def, &front, &def.shape(pose));
            check_parts(def, &back, &def.shape_on(pose, true));
        }
    }

    fn check_parts(def: &ObstacleDef, outline: &[Vec2], shape: &Shape) {
        let outer = area(outline);
        assert!((500.0..4000.).contains(&outer), "{}", def.xws);
        let mut covered = 0.;
        for (i, part) in shape.parts().iter().enumerate() {
            let p = part.points();
            assert!(area(p) > 0.);
            covered += area(p);
            for j in 0..p.len() {
                let a = p[j];
                let b = p[(j + 1) % p.len()];
                let c = p[(j + 2) % p.len()];
                assert!(outline.contains(&a), "{}", def.xws);
                assert!(area(&[a, b, c]) >= -1e-8, "{}", def.xws);
            }
            for other in &shape.parts()[..i] {
                assert!(!part.overlaps(other), "{}", def.xws);
            }
        }
        assert!((covered - outer).abs() < 1e-7, "{}", def.xws);
    }

    #[test]
    fn xws_model_and_scale() {
        assert!(lookup("coreasteroid6").is_none());
        assert!(lookup("gascloud0").is_none());
        assert_eq!(lookup("yt2400debris2").unwrap().model, "Debris1");
        assert_eq!(lookup("gascloud3").unwrap().model, "GasCloud1");
        let core = lookup("coreasteroid5").unwrap();
        assert_eq!(core.model, "Core1");
        assert!((core.mm_per_unit() * 0.03637 - 1.).abs() < 0.00002);
        let points = core.outline(Pose::default());
        // Ekstrema X/Z Core1-col.obj po zastosowaniu Dim.mm_igu_ratio.
        let span = |axis: fn(&Vec2) -> f64| {
            points.iter().map(axis).fold(f64::NEG_INFINITY, f64::max)
                - points.iter().map(axis).fold(f64::INFINITY, f64::min)
        };
        assert!((span(|p| p.x) - 60.97).abs() < 0.05);
        assert!((span(|p| p.y) - 75.38).abs() < 0.05);
    }

    #[test]
    fn rotated_debris_notch_changes_sides_when_flipped() {
        let token = lookup("yt2400debris2").unwrap();
        let probe = Shape::convex(vec![
            Vec2::new(13., 14.),
            Vec2::new(16., 14.),
            Vec2::new(16., 17.),
            Vec2::new(13., 17.),
        ]);
        // Sonda leży wewnątrz otoczki wypukłej, ale między ramionami szczątków.
        assert!(!token.shape(Pose::default()).overlaps(&probe));
        let pose = Pose::from_mm(-1., 30., 90.);
        let front = token.shape_on(pose, false);
        let back = token.shape_on(pose, true);
        assert!(!front.overlaps(&probe));
        assert_eq!(front.distance_um(&probe), 3103);
        assert!(back.overlaps(&probe));
        assert_eq!(back.distance_um(&probe), 0);
        assert!(token.shape(Pose::from_mm(14., 15., 90.)).overlaps(&probe));
    }

    #[test]
    fn straight_three_crosses_a_real_asteroid_but_not_its_neighbour() {
        let rock = lookup("coreasteroid5").unwrap();
        let obstacles = [
            Blocker::obstacle(11, rock.shape(Pose::from_mm(0., 80., 0.))),
            Blocker::obstacle(12, rock.shape(Pose::from_mm(80., 80., 45.))),
        ];
        let hits = |x| {
            resolve_move(
                Pose::from_mm(x, 0., 0.),
                parse_code("s3").unwrap(),
                BaseSize::Small,
                &obstacles,
            )
            .unwrap()
            .touched
        };
        assert_eq!(hits(0.), vec![11]);
        assert_eq!(hits(80.), vec![12]);
        assert!(hits(-41.).is_empty());
    }
}
