//! Lokalne wyrównanie formacji w trakcie rozstawiania. Poza kursora i kierunek
//! statku pozostają pod kontrolą gracza. Do sesji trafia zwykłe SetPose.
use bevy::prelude::{ButtonInput, KeyCode};
use icewing_core::{
    Action, GameState, PlayerId,
    geometry::{BaseSize, ObjectId, Pose, Shape, ship_shape},
    rules::{self, deployment},
};

const SNAP_UM: i32 = 3_000;
const TEMPLATE_WIDTH_UM: i64 = 20_000;

// Mierzymy od płytki, bez prowadnic manewrów. Rzut obróconej płytki na oś Y
// pozwala ustawić w jednym rzędzie także statki o różnych rozmiarach.
fn plate(pose: Pose, size: BaseSize) -> Shape {
    Shape::new(vec![ship_shape(pose, size).parts()[0].clone()])
}

fn half_height(plate: &Shape) -> i32 {
    let (lo, hi) = plate.bounds();
    ((hi.y - lo.y) * 500.).round() as i32
}

/// Znajdź szczelinę na szerokość szablonu przy zachowaniu wysokości statku.
/// Dla ukośnych płytek skrajne narożniki mogą leżeć na różnych wysokościach.
/// Dlatego szukamy faktycznej odległości krawędzi w małym otoczeniu kursora.
fn spaced_x(pose: Pose, size: BaseSize, other_x: i32, other: &Shape) -> Option<i32> {
    let side = (pose.x - other_x).signum();
    let distance = |x| other.ship_distance_um(Pose { x, ..pose }, size);
    if (distance(pose.x) - TEMPLATE_WIDTH_UM).abs() > i64::from(SNAP_UM) {
        return None;
    }
    let (mut lo, mut hi) = (-SNAP_UM, SNAP_UM);
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let x = pose.x + side * mid;
        match distance(x).cmp(&TEMPLATE_WIDTH_UM) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid - 1,
            std::cmp::Ordering::Equal => return Some(x),
        }
    }
    None
}

pub(super) fn snap(
    st: &GameState,
    me: PlayerId,
    id: ObjectId,
    raw: Pose,
    keys: &ButtonInput<KeyCode>,
) -> Pose {
    if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) || !deployment::active(st) {
        return raw;
    }
    let Some(ship) = st.ship(id).filter(|s| s.owner == me && s.card.is_some()) else {
        return raw;
    };
    let half = half_height(&plate(raw, ship.size));
    let forward = if me == PlayerId::Host { 1 } else { -1 };
    let others = st.ships.iter().filter_map(|(&other, s)| {
        (other != id && s.owner == me && deployment::placed(st, other)).then_some(s)
    });
    let edge = forward * (half - 457_200);
    let y = others
        .clone()
        .flat_map(|s| {
            let front = s.pose.y + forward * (half_height(&plate(s.pose, s.size)) - half);
            [front, s.pose.y]
        })
        // An angled large plate can exceed R1 only with exact edge contact.
        .chain((ship.size == BaseSize::Large).then_some(edge))
        .filter(|&y| (y - raw.y).abs() <= SNAP_UM)
        .min_by_key(|&y| (ship.size == BaseSize::Large && y != edge, (y - raw.y).abs()))
        .unwrap_or(raw.y);
    let row = Pose { y, ..raw };
    let x = others
        .filter_map(|s| {
            let other = plate(s.pose, s.size);
            if (s.pose.y - row.y).abs() > half + half_height(&other) {
                return None;
            }
            spaced_x(row, ship.size, s.pose.x, &other)
        })
        .min_by_key(|&x| (x - raw.x).abs())
        .unwrap_or(raw.x);
    // Magnes nie może wypchnąć podstawki poza strefę ani na inny obiekt.
    // Gdy brakuje miejsca z boku, nadal można wyrównać sam rząd.
    [Pose { x, ..row }, row]
        .into_iter()
        .find(|&pose| {
            pose == raw || rules::validate(st, me, &Action::SetPose { object: id, pose }).is_ok()
        })
        .unwrap_or(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::{dragged_pose, pose_transform};
    use PlayerId::{Guest, Host};
    use icewing_core::{
        GameId,
        geometry::{BaseSize::*, Maneuver, template_shape},
        reducer::apply,
        rules::{Sector, mission::Scenario, obstacle},
        squad::Squad,
    };

    fn squad(player: PlayerId, size: BaseSize) -> Action {
        let mut first = crate::testships::test_card("First", 1, &[]);
        first.size = size;
        Action::SpawnSquad {
            player,
            squad: Squad {
                name: String::new(),
                faction: first.faction.clone(),
                points_set: "Test".into(),
                points: 8,
                ships: vec![first, crate::testships::test_card("Next", 1, &[])],
                extras: vec![],
            },
        }
    }

    fn setup(me: PlayerId, fixed: Pose, size: BaseSize) -> GameState {
        let mut st = GameState::new(GameId([4; 16]));
        for player in [me, me.opponent()] {
            apply(&mut st, player, &squad(player, size)).unwrap();
        }
        apply(
            &mut st,
            Host,
            &Action::SetScenario {
                scenario: Scenario::ChanceEngagement,
            },
        )
        .unwrap();
        for player in PlayerId::ALL {
            let xws = ["coreasteroid0", "coreasteroid1", "coreasteroid2"]
                .map(String::from)
                .to_vec();
            apply(&mut st, player, &Action::SelectObstacles { xws }).unwrap();
        }
        st.first_player = Some(me);
        for (i, (x, y)) in [
            (-200, 0),
            (-200, -190),
            (200, -190),
            (-200, 190),
            (200, 190),
            (200, 0),
        ]
        .into_iter()
        .enumerate()
        {
            let actor = obstacle::placing(&st).unwrap();
            let id = st.obstacles.tokens[i].id;
            let pose = Pose::new(x * 1000, y * 1000, 0);
            apply(&mut st, actor, &Action::PlaceObstacle { id, pose }).unwrap();
        }
        apply(
            &mut st,
            me,
            &Action::SetPose {
                object: 1,
                pose: fixed,
            },
        )
        .unwrap();
        st
    }

    #[test]
    fn facing_turns_the_stationary_base_before_dragging_without_deploying_it() {
        use crate::table::{ConsoleState, Game, Ship, Still, UiClock, drive_game_poses};
        use bevy::{
            ecs::system::RunSystemOnce,
            prelude::{Time, Transform, World},
        };
        use icewing_net::{Role, Session, SessionConfig};

        let (mut host, _guest) =
            Session::local_pair(SessionConfig::new(Role::Host, "A"), "B", None).unwrap();
        host.set_scripted(true);
        host.propose(squad(Host, Small));
        host.propose(Action::SetScenario {
            scenario: Scenario::ChanceEngagement,
        });
        host.propose(Action::SelectObstacles {
            xws: ["coreasteroid0", "coreasteroid1", "coreasteroid2"]
                .map(String::from)
                .to_vec(),
        });
        let before = host.state().clone();
        assert!(deployment::active(&before));
        let pose = before.ships[&1].pose;
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<UiClock>();
        world.init_resource::<Still>();
        world.init_resource::<ConsoleState>();
        world.init_resource::<Game>();
        world.resource_mut::<Game>().session = Some(host);
        let entity = world
            .spawn((
                Ship {
                    name: "First".into(),
                    base_mm: 40.,
                    ship: None,
                    pilot: None,
                    game: Some(1),
                },
                pose_transform(pose),
            ))
            .id();
        for heading in [22_500, 315_000, 90_000, pose.heading] {
            let mut cs = world.resource_mut::<ConsoleState>();
            assert_eq!(cs.turn_in_setup(&before, 1, heading), None);
            world.run_system_once(drive_game_poses).unwrap();
            assert_eq!(
                *world.get::<Transform>(entity).unwrap(),
                pose_transform(Pose { heading, ..pose })
            );
            assert_eq!(world.resource::<Game>().state(), Some(&before));
        }
    }

    #[test]
    fn setup_heading_is_local_until_placement_and_undo_restores_the_original_angle() {
        use crate::ui2::console::ConsoleState;

        for (me, side, heading) in [(Host, -1, 22_500), (Guest, 1, 202_500)] {
            let mut st = setup(me, Pose::new(-200_000, side * 400_000, 0), Small);
            let mut cs = ConsoleState::default();
            let before = st.ships[&2].pose;
            assert_eq!(cs.turn_in_setup(&st, 2, heading), None);
            assert_eq!(cs.setup_pose(&st, 2), Some(Pose { heading, ..before }));
            assert_eq!(st.ships[&2].pose, before);
            assert_eq!(cs.setup_heading(&st, 1), None);
            assert!(deployment::placed(&st, 1));
            assert!(!deployment::placed(&st, 2));
            let raw = Pose::new(0, side * 400_000, cs.setup_heading(&st, 2).unwrap());
            let pose = snap(&st, me, 2, raw, &ButtonInput::default());
            assert_eq!(pose.heading, heading);
            apply(&mut st, me, &Action::SetPose { object: 2, pose }).unwrap();
            assert_eq!(cs.setup_heading(&st, 2), None);
            let rotate = cs.turn_in_setup(&st, 2, heading + 22_500).unwrap();
            rules::validate_live(&st, me, &rotate).unwrap();
            apply(&mut st, me, &rotate).unwrap();
            assert_eq!(
                st.ships[&2].pose,
                Pose::new(pose.x, pose.y, heading + 22_500)
            );
            apply(&mut st, me, &Action::Undo).unwrap();
            assert_eq!(st.ships[&2].pose, pose);
        }
    }

    #[test]
    fn setup_angle_that_needs_room_waits_for_a_new_position() {
        let pose = Pose::new(0, -436_000, 0);
        let mut st = setup(Host, pose, Small);
        let mut cs = crate::ui2::console::ConsoleState::default();
        assert_eq!(cs.turn_in_setup(&st, 1, 45_000), None);
        assert_eq!(cs.setup_pose(&st, 1), Some(Pose::new(0, -436_000, 45_000)));
        assert_eq!(st.ships[&1].pose, pose);
        assert_eq!(cs.turn_in_setup(&st, 1, 0), None);
        assert_eq!(cs.setup_heading(&st, 1), None);
        assert_eq!(cs.turn_in_setup(&st, 1, 45_000), None);
        apply(
            &mut st,
            Host,
            &Action::SetPose {
                object: 2,
                pose: Pose::new(100_000, -400_000, 0),
            },
        )
        .unwrap();
        assert_eq!(cs.setup_pose(&st, 1), None);
    }

    #[test]
    fn large_plate_snaps_to_own_edge_even_without_a_nearby_ship() {
        for me in [Host, Guest] {
            let sign = if me == Host { -1 } else { 1 };
            let mut st = setup(me, Pose::new(-200_000, sign * 400_000, 0), BaseSize::Small);
            let ship = st.ships.get_mut(&2).unwrap();
            ship.size = BaseSize::Large;
            ship.card.as_mut().unwrap().size = BaseSize::Large;
            let mut raw = Pose::new(0, 0, 45_000);
            let edge = sign * (457_200 - half_height(&plate(raw, BaseSize::Large)));
            raw.y = edge - sign * 1_000;
            let pose = snap(&st, me, 2, raw, &ButtonInput::default());
            assert_eq!(pose.y, edge);
            deployment::check(&st, me, 2, pose).unwrap();
            assert!(deployment::check(&st, me, 2, raw).is_err());
        }
    }

    #[test]
    fn both_players_can_line_up_different_bases_on_either_side() {
        let (lo, hi) = template_shape(Pose::default(), Maneuver::straight(1), Small)
            .unwrap()
            .unwrap()
            .bounds();
        assert_eq!(((hi.x - lo.x) * 1000.).round() as i64, TEMPLATE_WIDTH_UM);
        for (me, side, heading) in [(Host, -1, 0), (Guest, 1, 180_000)] {
            let fixed = Pose::new(0, side * 403_000, heading);
            let mut st = setup(me, fixed, Large);
            for x in [-82_000, 78_000] {
                let raw = Pose::new(x, side * 385_000, heading);
                let pose = snap(&st, me, 2, raw, &ButtonInput::default());
                assert_eq!(
                    pose,
                    Pose::new(x.signum() * 80_000, side * 383_000, heading)
                );
                let shown = pose_transform(pose);
                let released = dragged_pose(shown.translation, heading as f32 / 1000.);
                assert_eq!(released, pose);
                apply(
                    &mut st,
                    me,
                    &Action::SetPose {
                        object: 2,
                        pose: released,
                    },
                )
                .unwrap();
                assert_eq!(st.ships[&2].pose, pose);
            }
        }
    }

    #[test]
    fn gap_uses_the_actual_rotated_edges_and_keeps_heading() {
        let fixed = Pose::new(0, -400_000, 30_000);
        let st = setup(Host, fixed, Small);
        let raw = Pose::new(70_000, -401_000, 30_000);
        let pose = snap(&st, Host, 2, raw, &ButtonInput::default());
        assert_eq!(pose.heading, raw.heading);
        assert_eq!(pose.y, fixed.y);
        let shot = rules::measure((fixed, Small), (pose, Small), &[Sector::Full], &[]);
        assert_eq!(shot.base_distance_um, TEMPLATE_WIDTH_UM);
    }

    #[test]
    fn axes_snap_independently_and_shift_or_leaving_the_threshold_releases_them() {
        let fixed = Pose::new(0, -400_000, 0);
        let st = setup(Host, fixed, Medium);
        let mut keys = ButtonInput::default();
        let drag = |x, y| snap(&st, Host, 2, Pose::new(x, y, 0), &keys);
        assert_eq!(drag(100_000, -401_000), Pose::new(100_000, -400_000, 0));
        assert_eq!(drag(69_000, -414_000), Pose::new(70_000, -414_000, 0));
        assert_eq!(drag(74_000, -404_000), Pose::new(74_000, -404_000, 0));
        let raw = Pose::new(68_000, -402_000, 0);
        assert_eq!(
            snap(&st, Host, 2, raw, &keys),
            Pose::new(70_000, -400_000, 0)
        );
        for shift in [KeyCode::ShiftLeft, KeyCode::ShiftRight] {
            keys.press(shift);
            assert_eq!(snap(&st, Host, 2, raw, &keys), raw);
            keys.release(shift);
        }
    }

    #[test]
    fn snapping_excludes_self_unplaced_ships_and_illegal_positions() {
        let fixed = Pose::new(379_000, -400_000, 0);
        let mut st = setup(Host, fixed, Small);
        let keys = ButtonInput::default();
        let raw = Pose::new(437_000, -402_000, 0);
        // A 20 mm gap would take the base off the mat.
        assert_eq!(
            snap(&st, Host, 2, raw, &keys),
            Pose::new(437_000, -400_000, 0)
        );
        assert_eq!(snap(&st, Host, 1, raw, &keys), raw);
        apply(&mut st, Host, &Action::Undo).unwrap();
        assert!(!deployment::placed(&st, 1));
        st.ships.get_mut(&1).unwrap().pose = fixed;
        assert_eq!(snap(&st, Host, 2, raw, &keys), raw);
    }
}
