//! Przeszkody pojawiające się w trakcie gry. Źródła obrysów
//! i punkty odniesienia prowadnic opisuje docs/device-geometry.md.

use super::device::{self, Placement};
use super::pose::{Offset, apply};
use super::shape::TokenGeometry;
use super::{BaseSize, Pose, Shape, Vec2};

include!("special_obstacle_data.rs");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Blaze,
    ElectroChaff,
    LooseCargo,
    SpareParts,
}

pub(super) fn geometry(kind: Kind) -> &'static TokenGeometry {
    match kind {
        Kind::Blaze => &BLAZE,
        Kind::ElectroChaff => &ELECTRO_CHAFF,
        Kind::LooseCargo => &LOOSE_CARGO,
        Kind::SpareParts => &SPARE_PARTS,
    }
}

pub(super) fn blazer_geometry() -> &'static TokenGeometry {
    &BLAZER_BOMB
}

pub fn outline(kind: Kind, pose: Pose) -> Vec<Vec2> {
    geometry(kind).outline(pose)
}

pub fn shape(kind: Kind, pose: Pose) -> Shape {
    geometry(kind).shape(pose)
}

/// Prowadnice Blaze zakłada się na wypustkę z przodu wybuchającej bomby.
pub fn blaze(bomb: Pose) -> Pose {
    apply(
        bomb,
        Offset {
            fwd: 53.,
            ..Offset::default()
        },
    )
}

/// Wybór szablonu wynika z karty. Spare Parts używa oznaczenia zrzutu 1,
/// ale jego wypustka styka się bezpośrednio z tyłem podstawki (RR s. 27).
/// Blaze umieszcza się wyłącznie względem bomby przez [`blaze`].
pub fn place(kind: Kind, ship: Pose, size: BaseSize, placement: Placement) -> Option<Pose> {
    let pose = match kind {
        Kind::Blaze => return None,
        Kind::ElectroChaff => apply(
            device::template_pose(ship, size, placement, 32.5)?,
            Offset {
                right: -0.05,
                ..Offset::default()
            },
        ),
        Kind::LooseCargo => device::template_pose(ship, size, placement, 29.5)?,
        Kind::SpareParts => {
            if placement != Placement::straight(1, false) {
                return None;
            }
            apply(
                ship,
                Offset {
                    fwd: -(size.mm() / 2. + 22.072),
                    right: 0.,
                    rot: 180.,
                },
            )
        }
    };
    outline(kind, pose)
        .iter()
        .all(|p| p.x.abs().max(p.y.abs()) <= 457.2 + 1e-6)
        .then_some(pose)
}

#[cfg(test)]
mod tests {
    use super::Kind::*;
    use super::*;
    use crate::geometry::{BaseSize::*, Direction, Maneuver, device::Guides, ship_shape};

    #[test]
    fn straight_and_curved_templates_align_the_guides() {
        let drop = Placement::straight(1, false);
        let origin = Pose::default();
        assert_eq!(
            place(LooseCargo, origin, Small, drop),
            Some(Pose::new(0, -89_500, 180_000))
        );
        assert_eq!(
            place(ElectroChaff, origin, Small, Placement::straight(4, true)),
            Some(Pose::new(-50, 212_500, 0))
        );
        let bank = Placement {
            guides: Guides::Front,
            template: Maneuver::bank(Direction::Right, 3),
        };
        let pose = place(ElectroChaff, origin, Medium, bank).unwrap();
        assert_eq!(pose.heading, 45_000);
        let tip = device::template_pose(origin, Medium, bank, 0.).unwrap();
        let local = tip.frame().to_local(Vec2::new(pose.x_mm(), pose.y_mm()));
        assert!((local.x + 0.05).abs() < 0.002);
        assert!((local.y - 32.5).abs() < 0.002);
        assert_eq!(place(Blaze, origin, Small, drop), None);
        assert_eq!(place(SpareParts, origin, Small, bank), None);
    }

    #[test]
    fn spare_parts_tab_touches_the_base_between_the_rear_pegs() {
        let drop = Placement::straight(1, false);
        for size in [Small, Medium, Large] {
            for heading in [0, 90_000, 180_000, 270_000] {
                let ship = Pose::new(46_000, -20_300, heading);
                let pose = place(SpareParts, ship, size, drop).unwrap();
                assert_eq!(pose.heading, (heading + 180_000) % 360_000);
                let base = ship_shape(ship, size);
                let parts = shape(SpareParts, pose);
                assert_eq!(parts.distance_um(&base), 0);
                assert!(!parts.overlaps(&base));
            }
        }
    }

    #[test]
    fn blaze_follows_bomb_orientation_without_another_template() {
        assert_eq!(
            blaze(Pose::new(0, -75_500, 180_000)),
            Pose::new(0, -128_500, 180_000)
        );
        assert_eq!(
            blaze(Pose::new(42, -450, 90_000)),
            Pose::new(53_042, -450, 90_000)
        );
    }

    #[test]
    fn placement_checks_the_whole_outline_and_template() {
        let chaff = |x| {
            place(
                ElectroChaff,
                Pose::new(x, 0, 0),
                Small,
                Placement::straight(4, true),
            )
        };
        assert!(chaff(-398_619).is_some());
        assert!(chaff(-398_620).is_none());
        for kind in [LooseCargo, SpareParts, ElectroChaff] {
            assert!(place(kind, Pose::default(), Small, Placement::straight(0, false)).is_none());
            assert!(
                place(
                    kind,
                    Pose::new(0, -410_000, 0),
                    Large,
                    Placement::straight(1, false)
                )
                .is_none()
            );
        }
    }

    #[test]
    fn convex_parts_cover_rotated_outlines_without_filling_gaps() {
        let area = |points: &[Vec2]| {
            points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .map(|(a, b)| a.x * b.y - a.y * b.x)
                .sum::<f64>()
                / 2.
        };
        let pose = Pose::from_mm(-100., 31., 37.25);
        for (geom, mm2) in [
            (blazer_geometry(), 1075.320),
            (geometry(Blaze), 4075.073),
            (geometry(ElectroChaff), 2653.893),
            (geometry(LooseCargo), 4023.133),
            (geometry(SpareParts), 1400.867),
        ] {
            let outer = area(&geom.outline(pose));
            assert!((outer - mm2).abs() < 0.001);
            let token = geom.shape(pose);
            let mut covered = 0.;
            for (i, part) in token.parts().iter().enumerate() {
                let points = part.points();
                assert!(area(points) > 0.);
                covered += area(points);
                for j in 0..points.len() {
                    let [a, b, c] = [j, j + 1, j + 2].map(|idx| points[idx % points.len()]);
                    assert!(area(&[a, b, c]) >= -1e-8);
                }
                assert!(!token.parts()[..i].iter().any(|other| part.overlaps(other)));
            }
            assert!((outer - covered).abs() < 1e-7);
        }
    }
}
