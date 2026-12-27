use super::DeviceKind::*;
use super::*;
use crate::geometry::{BaseSize::*, Blocker, obstacle, parse_code, resolve_move};

const ORIGIN: Pose = Pose::new(0, 0, 0);

#[test]
fn objective_outline_and_measurement_keep_the_four_guides_and_both_notches() {
    let points = objective_outline(ORIGIN);
    assert_eq!(points.len(), 20);
    assert_eq!(points[0], Vec2::new(-18., -15.1));
    assert_eq!(points[4], Vec2::new(-9.83, -15.1));
    let marker = objective_shape(ORIGIN);
    assert_eq!(marker.parts().len(), 5);
    for sign in [-1., 1.] {
        assert_eq!(marker.point_distance_um(Vec2::new(0., sign * 18.)), 2900);
        assert_eq!(marker.point_distance_um(Vec2::new(sign * 18., 0.)), 0);
        for side in [-1., 1.] {
            assert_eq!(
                marker.point_distance_um(Vec2::new(side * 13., sign * 18.)),
                0
            );
            assert_eq!(
                marker.point_distance_um(Vec2::new(side * 18., sign * 18.)),
                2051
            );
        }
    }
    let moved = Pose::new(5_000, -20_000, 90_000);
    assert_eq!(
        objective_shape(moved).point_distance_um(Vec2::new(23., -20.)),
        2900
    );
    assert_eq!(
        objective_shape(moved).point_distance_um(Vec2::new(5., -2.)),
        0
    );
    assert_eq!(
        objective_outline(moved),
        outline(Commando(Team::ClanWren), moved)
    );
    assert_eq!(
        objective_shape(moved),
        shape(Commando(Team::ClanWren), moved)
    );
}

#[test]
fn curved_templates_end_on_the_tangent_with_the_selected_guides() {
    let place = |guides, template| {
        place_template(ProtonBomb, ORIGIN, Small, Placement { guides, template })
    };
    let right = Maneuver::turn(Direction::Right, 3);
    assert_eq!(
        place(Guides::Rear, right),
        Some(Pose::new(-105_500, -110_000, 270_000))
    );
    assert_eq!(
        place(Guides::Front, right.mirrored()),
        Some(Pose::new(-105_500, 110_000, 270_000))
    );
    assert_eq!(
        place(Guides::Side(Direction::Left), Maneuver::straight(1)),
        Some(Pose::new(-75_500, 0, 270_000))
    );
    let bank = Maneuver::bank(Direction::Right, 1);
    let p = place(Guides::Front, bank).unwrap();
    assert_eq!(p, Pose::new(34_392, 87_529, 45_000));
    assert_eq!(place(Guides::Front, bank.mirrored()), Some(p.mirrored()));
    assert!(place(Guides::Front, Maneuver::turn(Direction::Right, 4)).is_none());
    assert!(place(Guides::Front, bank.with_extra(ManeuverExtra::Segnor)).is_none());
}

#[test]
fn drop_one_and_launch_follow_the_ship_guides() {
    for kind in [
        Bomblet,
        IonBomb,
        ProtonBomb,
        ConcussionBomb,
        ElectroProtonBomb,
        ThermalDetonator,
        SeismicCharge,
    ] {
        assert_eq!(
            place(kind, ORIGIN, Small, 1, false),
            Some(Pose::new(0, -75_500, 180_000))
        );
        assert_eq!(
            place(kind, Pose::new(12_000, -400, 90_000), Large, 5, true),
            Some(Pose::new(267_500, -400, 90_000))
        );
        assert!(!kind.is_mine());
    }
    let ship = Pose::new(1_000, 32_000, 270_000);
    for (kind, offset) in [
        (ProximityMine, 145_000),
        (ConnerNet, 151_000),
        (ClusterMine, 130_000),
    ] {
        assert_eq!(
            place(kind, ship, Medium, 2, false),
            Some(Pose::new(1_000 + offset, 32_000, 90_000))
        );
        assert!(kind.is_mine());
    }
    assert_eq!(place(ClusterMineSide, ORIGIN, Small, 1, false), None);
    for speed in [0, 6, 255] {
        assert_eq!(place(ProtonBomb, ORIGIN, Small, speed, false), None);
    }
}

#[test]
fn cluster_is_three_distinct_tokens_rotated_with_the_template() {
    let center = place(ClusterMine, Pose::new(0, 0, 90_000), Small, 1, true).unwrap();
    let [a, b, c] = cluster(center);
    assert_eq!(a, Pose::new(78_500, 43_500, 90_000));
    assert_eq!(b, Pose::new(80_000, 0, 90_000));
    assert_eq!(c, Pose::new(78_500, -43_500, 90_000));
    for side in [a, c] {
        assert!(!shape(ClusterMineSide, side).overlaps(&shape(ClusterMine, b)));
        assert!(overlaps_ship(ClusterMineSide, side, side, Small));
        assert!(!overlaps_ship(ClusterMine, b, side, Small));
    }
    assert_eq!(ClusterMineSide.xws(), ClusterMine.xws());
    assert_eq!(ClusterMineSide.upgrade(), ClusterMine.upgrade());
}

#[test]
fn entire_device_must_fit_even_if_only_a_guide_or_side_token_would_be_out() {
    // Najdalej wysunięty punkt przy obu prowadnicach bomby jest 18,448 mm od środka.
    assert!(on_mat(ProtonBomb, Pose::new(0, -438_752, 0)));
    assert!(!on_mat(ProtonBomb, Pose::new(0, -438_753, 0)));
    assert!(on_mat(ProtonBomb, Pose::new(437_000, 0, 0)));
    assert!(!on_mat(ProtonBomb, Pose::new(437_000, 0, 45_000)));
    assert_eq!(
        place(ConnerNet, Pose::new(0, -320_000, 0), Small, 1, false),
        None
    );
    // 391,2 + 43,5 + 22,5 = 457,2 mm.
    let drop = |x| place(ClusterMine, Pose::new(x, 0, 0), Small, 1, false);
    for sign in [-1, 1] {
        assert!(drop(sign * 391_200).is_some());
        assert!(drop(sign * 391_201).is_none());
    }
}

#[test]
fn outlines_cover_exactly_the_convex_parts_with_no_filled_notches() {
    let area = |points: &[Vec2]| {
        points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .map(|(a, b)| a.x * b.y - a.y * b.x)
            .sum::<f64>()
            / 2.
    };
    let pose = Pose::from_mm(-100., 31., 37.25);
    for (kind, mm2) in [
        (ProtonBomb, 1035.),
        (ProximityMine, 3969.),
        (ConnerNet, 3373.),
        (ClusterMine, 1583.),
        (ClusterMineSide, 1588.),
    ] {
        let outer = area(&outline(kind, pose));
        assert!((outer - mm2).abs() < 0.5);
        let token = shape(kind, pose);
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
    let net = shape(ConnerNet, ORIGIN);
    assert!(net.point_distance_um(Vec2::new(20., 0.)) > 6_000);
    assert_eq!(net.point_distance_um(Vec2::new(20., 32.)), 0);
}

#[test]
fn xwa_range_includes_the_devices_guides_but_excludes_ship_pegs() {
    // Z tyłu najbliższa jest prowadnica, z przodu prosta krawędź.
    let distance = |ship| ship_distance_um(ProtonBomb, ORIGIN, ship, Small);
    assert_eq!(distance(Pose::new(0, -138_448, 0)), 100_000);
    assert_eq!(distance(Pose::new(0, -138_449, 0)), 100_001);
    assert_eq!(distance(Pose::new(0, 135_466, 0)), 100_000);
    let rotated = Pose::from_mm(0., 143.75, 45.);
    assert_eq!(distance(rotated), 100_000);
    let touching = Pose::new(0, 35_466, 90_000);
    assert_eq!(distance(touching), 0);
    assert!(!overlaps_ship(ProtonBomb, ORIGIN, touching, Small));
    let pegged = Pose::new(0, 37_000, 0);
    assert_eq!(distance(pegged), 1_534);
    assert!(overlaps_ship(ProtonBomb, ORIGIN, pegged, Small));
}

#[test]
fn seismic_charge_range_uses_the_actual_asteroid_edge() {
    let rock = obstacle::lookup("coreasteroid5").unwrap();
    let pose = Pose::new(34_000, 700, 39_000);
    let tip = rock
        .outline(pose)
        .into_iter()
        .min_by(|p, q| p.y.total_cmp(&q.y))
        .unwrap();
    let token = Pose::from_mm(tip.x, tip.y - 115.466, 0.);
    let asteroid = rock.shape(pose);
    assert_eq!(distance_um(SeismicCharge, token, &asteroid), 100_000);
    assert_eq!(
        distance_um(SeismicCharge, Pose::new(token.x, token.y - 1, 0), &asteroid),
        100_001
    );
    assert_eq!(distance_um(SeismicCharge, pose, &asteroid), 0);
}

#[test]
fn xwa_mines_use_the_template_or_final_base_and_do_not_block_actions() {
    for (code, crossed) in [
        ("s3", Pose::from_mm(0., 80., 0.)),
        ("tr3", Pose::from_mm(26., 84., 0.)),
        ("r2r", Pose::from_mm(60., 0., 0.)),
        ("s2b", Pose::from_mm(0., 60., 0.)),
        ("s3r", Pose::from_mm(0., -80., 0.)),
    ] {
        let m = parse_code(code).unwrap();
        let movement = resolve_move(ORIGIN, m, Small, &[]).unwrap();
        let hit = |kind, at| hit_in_move(kind, at, ORIGIN, Small, m, &movement);
        assert_eq!(movement.kind, MoveKind::Full);
        assert!(!overlaps_ship(
            ClusterMineSide,
            crossed,
            movement.pose,
            Small
        ));
        assert!(hit(ClusterMineSide, crossed), "{code}");
        assert!(hit(ProximityMine, movement.pose));
        assert!(!hit(ProtonBomb, movement.pose));
    }
}

#[test]
fn xwa_mine_after_a_fuse_may_be_triggered_by_the_next_move() {
    let m = parse_code("s3").unwrap();
    let movement = resolve_move(ORIGIN, m, Small, &[]).unwrap();
    let hit = |p| hit_in_move(ClusterMineSide, p, ORIGIN, Small, m, &movement);
    assert!(hit(ORIGIN)); // Żeton wystaje pod szablon.
    assert!(!hit(Pose::new(0, -10_000, 0))); // Sam start na żetonie nie wystarcza.
    assert!(!hit(Pose::new(32_500, 80_000, 0))); // Styk z bokiem szablonu.
    assert!(hit(Pose::new(32_499, 80_000, 0)));
}

#[test]
fn xwa_unused_template_and_blocked_actions_do_not_trigger_mines() {
    let m = parse_code("s3").unwrap();
    let blocking = [Blocker::ship(1, Pose::new(0, 125_000, 0), Small)];
    let partial = resolve_move(ORIGIN, m, Small, &blocking).unwrap();
    assert!(matches!(partial.kind, MoveKind::Partial { .. }));
    let hit = |y| {
        hit_in_move(
            ClusterMineSide,
            Pose::new(0, y, 0),
            ORIGIN,
            Small,
            m,
            &partial,
        )
    };
    assert!(hit(40_000));
    assert!(hit(partial.pose.y));
    assert!(!hit(139_000));
    let boost = parse_code("s2b").unwrap();
    let blocked = resolve_move(ORIGIN, boost, Small, &blocking).unwrap();
    assert_eq!(blocked.kind, MoveKind::Blocked);
    assert!(!hit_in_move(
        ProximityMine,
        ORIGIN,
        ORIGIN,
        Small,
        boost,
        &blocked
    ));
}
