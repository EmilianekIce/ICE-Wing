//! Układ krążków w płaszczyźnie maty (X, Z w mm). Obrys należy do
//! widocznej pozy statku, również w trakcie przeciągania i animacji.

use super::{DISC_STEP, Disc, MAX_COPIES, ROUND_D, SQUARE_SIDE, chips};
use crate::coords::{MAT_SIZE_MM, pose_to_transform};
use bevy::prelude::*;
use icewing_core::{
    geometry::{ObjectId, Pose, Vec2 as Mm, objective_outline, obstacle},
    rules::TokenShape,
    state::GameState,
};

// W typowej luce 20 mm mieści się krążek 19 mm z odstępem po obu stronach.
const GAP: f32 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Footprint {
    pub center: Vec2,
    /// Oś lokalnego X podstawki lub żetonu. Prostopadła do niej jest oś Z.
    axis: Vec2,
    half: Vec2,
    round: bool,
}

impl Footprint {
    pub fn new(tr: &Transform, half: Vec2) -> Self {
        Self {
            center: tr.translation.xz(),
            axis: (tr.rotation * Vec3::X).xz().normalize_or(Vec2::X),
            half,
            round: false,
        }
    }

    fn at(pose: Pose, half: Vec2) -> Self {
        Self::new(&pose_to_transform(pose.x, pose.y, pose.heading), half)
    }

    fn from_outline(pose: Pose, outline: Vec<Mm>) -> Self {
        let half = outline.iter().fold(Vec2::ZERO, |h, p| {
            h.max(Vec2::new(p.x as f32, p.y as f32).abs())
        });
        Self::at(pose, half)
    }

    pub fn transform(self, height: f32) -> Transform {
        Transform::from_xyz(self.center.x, height, self.center.y)
            .with_rotation(Quat::from_rotation_y(-self.axis.to_angle()))
    }

    pub fn corners(self) -> [Vec2; 4] {
        let x = self.axis * self.half.x;
        let y = self.axis.perp() * self.half.y;
        [
            self.center + x + y,
            self.center + x - y,
            self.center - x - y,
            self.center - x + y,
        ]
    }

    fn delta(self, p: Vec2) -> Vec2 {
        let d = p - self.center;
        Vec2::new(self.axis.dot(d), self.axis.perp().dot(d))
    }

    pub fn contains(self, point: Vec2) -> bool {
        if self.round {
            point.distance_squared(self.center) <= self.half.x * self.half.x
        } else {
            self.delta(point).abs().cmple(self.half).all()
        }
    }

    fn support(self, axis: Vec2) -> f32 {
        if self.round {
            self.half.x
        } else {
            self.axis.dot(axis).abs() * self.half.x + self.axis.perp().dot(axis).abs() * self.half.y
        }
    }

    fn on_mat(self) -> bool {
        let bounds = Vec2::new(self.support(Vec2::X), self.support(Vec2::Y));
        (self.center.abs() + bounds).max_element() <= MAT_SIZE_MM * 0.5
    }

    /// Rozłączne przedziały na którejkolwiek osi wykluczają kolizję
    /// obróconych prostokątów. Koło testujemy do najbliższego punktu brzegu.
    fn intersects(self, other: Self) -> bool {
        let d = self.center - other.center;
        if self.round && other.round {
            return d.length_squared() < (self.half.x + other.half.x + GAP).powi(2);
        }
        if self.round || other.round {
            let (disc, rect) = if self.round {
                (self, other)
            } else {
                (other, self)
            };
            let offset = rect.delta(disc.center).abs() - rect.half;
            return offset.max(Vec2::ZERO).length_squared() < (disc.half.x + GAP).powi(2);
        }
        [self.axis, self.axis.perp(), other.axis, other.axis.perp()]
            .into_iter()
            .all(|axis| d.dot(axis).abs() < self.support(axis) + other.support(axis) + GAP)
    }

    /// Przy tej samej odległości zwykłe żetony preferują prawy bok.
    fn nearest(self, shape: TokenShape, occupied: &[Self], carried: bool) -> Option<Self> {
        let round = shape == TokenShape::Circular;
        let half = Vec2::splat(0.5 * if round { ROUND_D } else { SQUARE_SIDE });
        let available = |offset: Vec2| {
            let candidate = Self {
                center: self.center + self.axis * offset.x + self.axis.perp() * offset.y,
                axis: self.axis,
                half,
                round,
            };
            (candidate.on_mat() && !occupied.iter().any(|o| candidate.intersects(*o)))
                .then_some(candidate)
        };
        // W widoku z góry szerokie skrzydła (np. K-wing) zasłaniają środek
        // boku. Skrzynię i wiedzę trzymamy przy tylnym narożniku podstawki.
        if carried {
            for side in [1., -1.] {
                let offset =
                    Vec2::new(side * (self.half.x - half.x), self.half.y + DISC_STEP * 0.5);
                if let Some(place) = available(offset) {
                    return Some(place);
                }
            }
        }
        let last = (MAT_SIZE_MM * std::f32::consts::SQRT_2 / DISC_STEP).ceil() as i32;
        for ring in 0..=last {
            let edge = self.half + Vec2::splat(DISC_STEP * (0.5 + ring as f32));
            let mut nearest = None;
            let mut best_distance = f32::INFINITY;
            for side in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
                let across = Vec2::new(side.y.abs(), side.x.abs());
                let slots =
                    ((self.half.dot(across) * 2. / DISC_STEP).round() as i32).max(1) + 2 * ring;
                for i in 0..slots {
                    let along = (i as f32 - (slots - 1) as f32 * 0.5) * DISC_STEP;
                    let offset = side * edge + across * along;
                    if offset.length_squared() < best_distance
                        && let Some(place) = available(offset)
                    {
                        nearest = Some(place);
                        best_distance = offset.length_squared();
                    }
                }
            }
            if nearest.is_some() {
                return nearest;
            }
            for sign in [
                Vec2::ONE,
                Vec2::new(1., -1.),
                Vec2::NEG_ONE,
                Vec2::new(-1., 1.),
            ] {
                if let Some(place) = available(sign * edge) {
                    return Some(place);
                }
            }
        }
        None
    }
}

#[derive(Clone, Debug)]
pub(super) struct Placement {
    pub at: ObjectId,
    pub disc: Disc,
    pub footprint: Footprint,
}

pub(super) fn arrange(
    st: &GameState,
    ships: &[(ObjectId, Footprint)],
    devices: impl Iterator<Item = (ObjectId, Vec2)>,
) -> Vec<Placement> {
    let mut objects = ships.to_vec();
    objects.extend(st.obstacles.tokens.iter().filter_map(|token| {
        let edge = obstacle::lookup(&token.xws)?.outline_on(Pose::default(), token.flipped());
        Some((token.id, Footprint::from_outline(token.pose?, edge)))
    }));
    objects.extend(
        devices
            .filter_map(|(id, half)| Some((id, Footprint::at(st.devices.token(id)?.pose, half)))),
    );
    // Kolejność zapytań Bevy nie decyduje, który statek zajmie lukę w szyku.
    objects.sort_by_key(|(id, _)| *id);
    let mut occupied: Vec<_> = objects.iter().map(|(_, f)| *f).collect();
    for i in 0..st.mission.satellites().len() {
        if let Some(pose) = st.mission.objective_pose(i) {
            occupied.push(Footprint::from_outline(
                pose,
                objective_outline(Pose::default()),
            ));
        }
    }
    let mut result = Vec::new();
    for (at, body) in objects {
        // Znacznik misji leży najbliżej podstawki nawet przy wielu żetonach.
        let carried = Disc::carried(st, at);
        for disc in carried
            .into_iter()
            .chain(chips(st, at).into_iter().map(Disc::Token))
        {
            let (shape, count) = match disc {
                Disc::Token(chip) => (chip.shape, chip.count.min(MAX_COPIES)),
                Disc::Knowledge => (TokenShape::Circular, 1),
                Disc::Supply(_) => (TokenShape::Square, 1),
            };
            for _ in 0..count {
                let Some(footprint) = body.nearest(shape, &occupied, Some(disc) == carried) else {
                    break;
                };
                occupied.push(footprint);
                result.push(Placement {
                    at,
                    disc,
                    footprint,
                });
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens_ui::tests::ship;
    use icewing_core::state::{GameId, PlayerId, Token};

    fn body(x: f32, z: f32, angle: f32) -> Footprint {
        let tr = Transform::from_xyz(x, 0., z).with_rotation(Quat::from_rotation_y(angle));
        Footprint::new(&tr, Vec2::splat(20.))
    }

    #[test]
    fn closest_free_side_follows_the_moving_neighbour() {
        let a = body(0., 0., 0.);
        let right = a.nearest(TokenShape::Circular, &[a], false).unwrap();
        assert_eq!(right.center, Vec2::new(30., -10.));
        let next = a.nearest(TokenShape::Square, &[a, right], false).unwrap();
        assert_eq!(next.center, Vec2::new(30., 10.));
        let b = body(40., 0., 0.);
        let left = a.nearest(TokenShape::Circular, &[a, b], false).unwrap();
        assert_eq!(left.center, Vec2::new(-30., -10.));
        // Jeśli sąsiad odsunął się o 20 mm, mieści się nawet żeton okrągły.
        let b = body(60., 0., 0.);
        assert_eq!(a.nearest(TokenShape::Circular, &[a, b], false), Some(right));
    }

    #[test]
    fn carried_markers_share_space_with_tokens_and_follow_only_their_ship() {
        let mut st = GameState::new(GameId([7; 16]));
        st.ships.insert(1, ship(PlayerId::Host));
        let mut other = ship(PlayerId::Guest);
        other.tokens.insert(Token::Stress, 2);
        st.ships.insert(2, other);
        let a = (1, body(-90., 40., 0.));
        let b = (2, body(0., 0., 1.));
        let run = |st: &GameState, b| arrange(st, &[a, b], std::iter::empty());
        let empty = st.mission.clone();
        for disc in [Disc::Knowledge, Disc::Supply(3)] {
            let mut mission = serde_json::to_value(&empty).unwrap();
            if disc == Disc::Knowledge {
                mission["caches"]["knowledge"] = serde_json::json!([2]);
            } else {
                mission["caches"]["carriers"][3] = serde_json::json!(2);
            }
            st.mission = serde_json::from_value(mission).unwrap();
            let pieces = run(&st, b);
            assert_eq!(pieces.len(), 3);
            assert_eq!(pieces[0].disc, disc);
            assert_eq!(pieces[0].at, 2);
            assert!((b.1.delta(pieces[0].footprint.center).y - 30.).abs() < 0.01);
            assert_eq!(pieces[0].footprint.round, disc == Disc::Knowledge);
            for other in &pieces[1..] {
                assert!(!pieces[0].footprint.intersects(other.footprint));
            }
            let moved = run(&st, (2, body(160., 80., 2.)));
            assert!(moved[0].footprint.center.distance(vec2(160., 80.)) < 35.);
            assert_eq!(arrange(&st, &[a], std::iter::empty()).len(), 0);
            st.mission = empty.clone();
            assert_eq!(run(&st, b).len(), 2);
        }
    }

    #[test]
    fn two_ships_claiming_the_same_gap_get_distinct_positions_in_either_query_order() {
        let mut state = GameState::new(GameId([7; 16]));
        let mut a = ship(PlayerId::Host);
        let mut b = ship(PlayerId::Guest);
        a.tokens.insert(Token::Focus, 2);
        a.tokens.insert(Token::Lock { target: 2 }, 1);
        b.tokens.insert(Token::Stress, 2);
        state.ships.insert(1, a);
        state.ships.insert(2, b);
        let a = (1, body(0., 0., 0.));
        let b = (2, body(60., 0., std::f32::consts::PI));
        let run = |ships: &[_]| {
            arrange(&state, ships, std::iter::empty())
                .into_iter()
                .map(|p| (p.at, p.footprint))
                .collect::<Vec<_>>()
        };
        let places = run(&[a, b]);
        assert_eq!(places.len(), 5); // po dwa takie same oraz TL przy celu
        assert_eq!(places.iter().filter(|(id, _)| *id == 1).count(), 2);
        assert_eq!(places, run(&[b, a]));
        assert_eq!(places.iter().filter(|(_, f)| f.center.x == 30.).count(), 2);
        let mut occupied = vec![a.1, b.1];
        for (_, f) in places {
            assert!(!occupied.iter().any(|o| f.intersects(*o)));
            occupied.push(f);
        }
    }

    #[test]
    fn dense_rotated_corner_stays_on_mat_and_uses_actual_hover_shape() {
        let base = body(428., -428., std::f32::consts::FRAC_PI_4);
        let mut occupied = vec![base];
        for shape in [TokenShape::Square, TokenShape::Circular]
            .into_iter()
            .cycle()
            .take(24)
        {
            let f = base.nearest(shape, &occupied, false).unwrap();
            assert!(f.on_mat());
            assert!(!occupied.iter().any(|o| o.intersects(f)));
            assert!(f.contains(f.center));
            let diagonal = (f.axis + f.axis.perp()) * 8.;
            assert_eq!(f.contains(f.center + diagonal), shape == TokenShape::Square);
            assert!(!f.contains(f.center + f.axis * 10.));
            let tr = f.transform(0.8);
            assert!(f.axis.abs_diff_eq((tr.rotation * Vec3::X).xz(), 1e-5));
            occupied.push(f);
        }
    }
}
