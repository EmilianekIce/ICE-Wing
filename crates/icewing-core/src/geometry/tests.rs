//! Testy etapu 3b: kryteria z PLAN.md (1-6) oraz kody ruchów modu.

use super::*;

const SMALL: BaseSize = BaseSize::Small;
const ORIGIN: Pose = Pose::new(0, 0, 0);

fn code(c: &str) -> Move {
    parse_code(c).unwrap_or_else(|e| panic!("kod {c}: {e:?}"))
}

fn full(c: &str, size: BaseSize) -> Pose {
    final_pose(ORIGIN, code(c), size).unwrap_or_else(|e| panic!("kod {c}: {e:?}"))
}

fn um(mm: f64) -> i32 {
    libm::round(mm * 1000.0) as i32
}

/// Wszystkie manewry i ruchy z akcji (także niepoprawne kombinacje, które `spec` odrzuca).
fn all_moves() -> Vec<Move> {
    use ManeuverExtra as E;
    let mut out = Vec::new();
    let extras = [
        E::None,
        E::Koiogran,
        E::Segnor,
        E::Talon,
        E::TalonForward,
        E::TalonBackward,
        E::Reverse,
        E::Sideslip,
    ];
    let dirs = [Direction::Left, Direction::Right];
    let offsets = [
        RollOffset::Forward,
        RollOffset::Center,
        RollOffset::Backward,
    ];
    let slants = [Slant::Forward, Slant::Backward];
    for speed in 0..=5 {
        for extra in extras {
            out.push(Maneuver::straight(speed).with_extra(extra).into());
            for d in dirs {
                out.push(Maneuver::bank(d, speed).with_extra(extra).into());
                out.push(Maneuver::turn(d, speed).with_extra(extra).into());
            }
        }
        for bearing in [Bearing::Straight, Bearing::Bank, Bearing::Turn] {
            let ds: &[Option<Direction>] = if bearing == Bearing::Straight {
                &[None]
            } else {
                &[Some(Direction::Left), Some(Direction::Right)]
            };
            for &direction in ds {
                out.push(
                    ActionMove::Boost {
                        bearing,
                        direction,
                        speed,
                    }
                    .into(),
                );
            }
        }
    }
    out.push(ActionMove::Adjust { forward: true }.into());
    out.push(ActionMove::Adjust { forward: false }.into());
    out.push(ActionMove::DecloakForward.into());
    for direction in dirs {
        out.push(ActionMove::EchoDecloakForward { direction }.into());
        for offset in offsets {
            out.push(ActionMove::Decloak { direction, offset }.into());
            for length in 1..=3 {
                out.push(
                    ActionMove::BarrelRoll {
                        direction,
                        length,
                        offset,
                    }
                    .into(),
                );
            }
            for slant in slants {
                out.push(
                    ActionMove::ViperTurnRoll {
                        direction,
                        slant,
                        offset,
                    }
                    .into(),
                );
                out.push(
                    ActionMove::EchoDecloak {
                        direction,
                        slant,
                        offset,
                    }
                    .into(),
                );
                for length in 1..=3 {
                    out.push(
                        ActionMove::ViperRoll {
                            direction,
                            slant,
                            length,
                            offset,
                        }
                        .into(),
                    );
                }
            }
        }
    }
    out
}

// --- Kryteria z PLAN.md, etap 3 ---------------------------------------------------------------

#[test]
fn geometry_plan_1_straight_distances() {
    let p = final_pose(ORIGIN, Maneuver::straight(1), SMALL).unwrap();
    assert_eq!(p, Pose::new(0, 80_000, 0));
    let p = final_pose(ORIGIN, Maneuver::straight(5), SMALL).unwrap();
    assert_eq!(p, Pose::new(0, 240_000, 0));
    // Z innym kątem startu przesunięcie jest takie samo co do długości.
    let start = Pose::new(5_000, -7_000, 30_000);
    let p = final_pose(start, Maneuver::straight(1), SMALL).unwrap();
    let (dx, dy) = (f64::from(p.x - start.x), f64::from(p.y - start.y));
    assert!((libm::sqrt(dx * dx + dy * dy) - 80_000.0).abs() <= 1.0);
    assert_eq!(p.heading, 30_000);
}

#[test]
fn geometry_plan_2_turn_heading() {
    let p = final_pose(ORIGIN, Maneuver::turn(Direction::Right, 1), SMALL).unwrap();
    assert_eq!(p.heading, 90_000);
    assert_eq!((p.x, p.y), (55_000, 55_000));
}

#[test]
fn geometry_plan_3_four_turns_return() {
    for start in [ORIGIN, Pose::new(123_456, -98_765, 17_250)] {
        let mut p = start;
        for _ in 0..4 {
            p = final_pose(p, Maneuver::turn(Direction::Right, 1), SMALL).unwrap();
        }
        assert!((p.x - start.x).abs() <= 50, "{p:?}");
        assert!((p.y - start.y).abs() <= 50, "{p:?}");
        assert_eq!(p.heading, start.heading);
    }
}

#[test]
fn geometry_plan_4_head_on_partial() {
    let me = ORIGIN;
    let other = Pose::new(0, 100_000, 180_000);
    let blockers = [Blocker::ship(7, other, SMALL)];
    let r = resolve_move(me, Maneuver::straight(2), SMALL, &blockers).unwrap();
    let MoveKind::Partial { part } = r.kind else {
        panic!("oczekiwano ruchu częściowego: {r:?}");
    };
    assert!(part > 0 && part < PART_MAX);
    assert_eq!(r.bumped, vec![7]);
    assert!(r.touched.is_empty());
    assert!(r.pose.y > 0 && r.pose.x == 0 && r.pose.heading == 0);
    // Bazy (i bolce) się nie nakładają, a krok dalej już tak.
    let mine = ship_shape(r.pose, SMALL);
    assert!(!mine.overlaps(&blockers[0].shape));
    let next = pose_along(me, Maneuver::straight(2), SMALL, part + 1).unwrap();
    assert!(ship_shape(next, SMALL).overlaps(&blockers[0].shape));
    // Same kwadraty baz: przerwa między przodami baz to ok. 5 mm (styk bolców).
    let gap = 80_000 - (r.pose.y + 20_000);
    assert!(gap > 0 && gap < 6_000, "przerwa {gap} µm");
}

#[test]
fn geometry_plan_5_barrel_roll_right() {
    let p = final_pose(ORIGIN, code("rr"), SMALL).unwrap();
    assert_eq!(p, Pose::new(80_000, 0, 0));
    // Przy kącie 90 stopni "w prawo" to -Y.
    let p = final_pose(Pose::new(0, 0, 90_000), code("rr"), SMALL).unwrap();
    assert_eq!(p, Pose::new(0, -80_000, 90_000));
}

#[test]
fn geometry_plan_6_left_mirrors_right() {
    let mut checked = 0;
    for m in all_moves() {
        for size in BaseSize::ALL {
            let right = final_pose(ORIGIN, m, size);
            let left = final_pose(ORIGIN, m.mirrored(), size);
            assert_eq!(right.is_ok(), left.is_ok(), "{m}");
            let (Ok(right), Ok(left)) = (right, left) else {
                continue;
            };
            assert_eq!(left, right.mirrored(), "{m} {size:?}");
            for part in [0, 1, 333, 500, 999, PART_MAX] {
                let r = pose_along(ORIGIN, m, size, part).unwrap();
                let l = pose_along(ORIGIN, m.mirrored(), size, part).unwrap();
                assert_eq!(l, r.mirrored(), "{m} {size:?} part {part}");
            }
            checked += 1;
        }
    }
    assert!(checked > 300, "sprawdzono tylko {checked}");
}

// --- Kody modu ---------------------------------------------------------------------------------

#[test]
fn geometry_codes_roundtrip() {
    let mut valid = 0;
    for m in all_moves() {
        let text = m.to_string();
        if BaseSize::ALL
            .iter()
            .all(|&s| final_pose(ORIGIN, m, s).is_err())
        {
            continue;
        }
        assert_eq!(parse_code(&text), Ok(m), "{text}");
        valid += 1;
    }
    assert!(valid > 100);
}

#[test]
fn geometry_codes_parse_variants() {
    use ActionMove as A;
    // `e` znaczy lewo, wielkość liter i spacje bez znaczenia.
    assert_eq!(code("be2"), code("bl2"));
    assert_eq!(code(" TR1T "), code("tr1t"));
    assert_eq!(
        code("rr"),
        A::BarrelRoll {
            direction: Direction::Right,
            length: 1,
            offset: RollOffset::Center
        }
        .into()
    );
    assert_eq!(code("rr2"), code("rr"));
    assert_eq!(code("r1l3"), code("rl3"));
    assert_eq!(code("vrf"), code("v1rf2"));
    // `k` ma pierwszeństwo przed sufiksem `r` (jak w modzie).
    assert_eq!(code("k2r"), code("k2"));
    assert_eq!(
        code("s3b"),
        A::Boost {
            bearing: Bearing::Straight,
            direction: None,
            speed: 3
        }
        .into()
    );
    assert_eq!(parse_code("xr"), Err(CodeError::Unsupported));
    for bad in [
        "", "s6", "s0b", "b", "bx1", "bl4", "bl1q", "tr5", "tr4t", "tr0s", "tr1f", "r4r", "rrr",
        "vt", "vtrf", "cr", "c", "erf", "esx", "a3", "q", "bl1ft", "s1rr",
    ] {
        assert!(
            parse_code(bad).is_err(),
            "kod {bad:?} powinien być odrzucony"
        );
    }
}

#[test]
fn geometry_codes_full_positions() {
    // (kod, baza, x mm, y mm, kąt stopnie) według MoveLUT.lua i modyfikatorów z MoveData.lua.
    let cases: &[(&str, BaseSize, f64, f64, f64)] = &[
        ("s0", SMALL, 0.0, 0.0, 0.0),
        ("k0", SMALL, 0.0, 0.0, 180.0),
        ("s2", BaseSize::Large, 0.0, 160.0, 0.0),
        ("k3", SMALL, 0.0, 160.0, 180.0),
        ("s2r", SMALL, 0.0, -120.0, 0.0),
        ("bl1", SMALL, -37.574, 90.711, 315.0),
        ("br3", BaseSize::Medium, 73.934, 178.492, 45.0),
        ("br1r", SMALL, 37.574, -90.711, 315.0),
        ("br2s", SMALL, 52.218, 126.066, 225.0),
        ("br1t", SMALL, 37.574, 90.711, 135.0),
        ("bl1t", SMALL, -37.574, 90.711, 225.0),
        ("br1z", SMALL, -90.711, 37.574, 45.0),
        ("tr2", SMALL, 82.5, 82.5, 90.0),
        ("tl3", BaseSize::Large, -130.0, 130.0, 270.0),
        ("tr1t", SMALL, 55.0, 55.0, 180.0),
        ("tr1ft", SMALL, 55.0, 45.0, 180.0),
        ("tl1bt", SMALL, -55.0, 65.0, 180.0),
        ("tr2s", SMALL, 82.5, 82.5, 270.0),
        ("tr1r", SMALL, 55.0, -55.0, 270.0),
        ("tr1z", SMALL, -55.0, 55.0, 90.0),
        ("tr4", SMALL, 0.0, 0.0, 90.0),
        ("tl0", SMALL, 0.0, 0.0, 270.0),
        ("s1b", SMALL, 0.0, 80.0, 0.0),
        ("bl2b", SMALL, -52.218, 126.066, 315.0),
        ("rl1", SMALL, -80.0, 10.0, 0.0),
        ("rr3", BaseSize::Large, 100.0, -20.0, 0.0),
        ("r2r", SMALL, 120.0, 0.0, 0.0),
        ("r3l1", SMALL, -160.0, 10.0, 0.0),
        // Dla większych baz mod zamienia beczkę szablonem 2/3 na zwykłą.
        ("r2r", BaseSize::Medium, 80.0, 0.0, 0.0),
        ("cr2", SMALL, 120.0, 0.0, 0.0),
        ("cl3", BaseSize::Large, -100.0, -20.0, 0.0),
        ("cs", SMALL, 0.0, 120.0, 0.0),
        ("cs", BaseSize::Large, 0.0, 120.0, 0.0),
        ("vrf1", SMALL, 83.64, 44.645, 315.0),
        ("vrb2", SMALL, 90.711, -37.574, 45.0),
        ("vlf2", SMALL, -90.711, 37.574, 45.0),
        ("v2rf2", SMALL, 126.066, 52.218, 315.0),
        (
            "v3rb3",
            SMALL,
            161.421 - 7.071_068,
            -66.863 - 7.071_068,
            45.0,
        ),
        ("vtrf1", SMALL, 75.0, 55.0, 270.0),
        ("vtlb2", SMALL, -55.0, -55.0, 270.0),
        ("erf2", SMALL, 126.066, 52.218, 315.0),
        ("elb1", SMALL, -133.137, -45.147, 315.0),
        ("esl", SMALL, -52.218, 126.066, 315.0),
        // Przesunięcie małej bazy w LUT modu to 10 mm (punkt `dataNum` = 3).
        ("a1", SMALL, 0.0, 10.0, 0.0),
        ("a2", BaseSize::Large, 0.0, -20.0, 0.0),
    ];
    for &(c, size, x, y, h) in cases {
        let p = full(c, size);
        assert!(
            (p.x - um(x)).abs() <= 1 && (p.y - um(y)).abs() <= 1 && p.heading == um(h),
            "{c} {size:?}: {p:?}, oczekiwano ({x}, {y}, {h})"
        );
    }
}

#[test]
fn geometry_codes_not_for_base() {
    for c in ["vrf1", "v2lb3", "vtrf1", "erf2"] {
        assert!(final_pose(ORIGIN, code(c), SMALL).is_ok(), "{c}");
        for size in [BaseSize::Medium, BaseSize::Large] {
            assert_eq!(
                final_pose(ORIGIN, code(c), size),
                Err(MoveError::NotForBase),
                "{c}"
            );
        }
    }
    // Łuk z prędkością 0 jest tylko dla baz ogromnych (`UnsupportedManeuverReason`).
    assert_eq!(
        final_pose(ORIGIN, code("br0"), SMALL),
        Err(MoveError::InvalidSpeed)
    );
}

// --- Interpolacja i ruch częściowy ------------------------------------------------------------

#[test]
fn geometry_pose_along_interpolates_like_mod() {
    // s1 małej bazy: dataNum 82, punkty co 1 mm. Część 500 -> indeks 41 -> (0, 40).
    let p = pose_along(ORIGIN, Maneuver::straight(1), SMALL, 500).unwrap();
    assert_eq!(p, Pose::new(0, 40_000, 0));
    // Część 0 -> indeks 1 (początek).
    assert_eq!(
        pose_along(ORIGIN, Maneuver::straight(1), SMALL, 0).unwrap(),
        ORIGIN
    );
    // Część 250 -> indeks 20,5 -> środek między (0,19) i (0,20).
    let p = pose_along(ORIGIN, Maneuver::straight(1), SMALL, 250).unwrap();
    assert_eq!(p, Pose::new(0, 19_500, 0));
    // Koiogran częściowy nie obraca, pełny tak.
    let k = code("k1");
    assert_eq!(pose_along(ORIGIN, k, SMALL, PART_MAX).unwrap().heading, 0);
    assert_eq!(final_pose(ORIGIN, k, SMALL).unwrap().heading, 180_000);
    // Częściowa beczka Talona to częściowy zwykły skręt.
    assert_eq!(
        pose_along(ORIGIN, code("tr1ft"), SMALL, 600).unwrap(),
        pose_along(ORIGIN, code("tr1"), SMALL, 600).unwrap()
    );
}

#[test]
fn geometry_trajectory_lookup() {
    let l = trajectory(Maneuver::turn(Direction::Left, 1), SMALL)
        .unwrap()
        .unwrap();
    assert_eq!((l.index, l.data_num), (1, 97));
    assert_eq!(trajectory(Maneuver::straight(0), SMALL), Ok(None));
    assert_eq!(allows_partial(code("s3"), SMALL), Ok(true));
    assert_eq!(allows_partial(code("s3b"), SMALL), Ok(false));
    assert_eq!(allows_partial(code("tr4"), SMALL), Ok(false));
    assert_eq!(allows_partial(code("rr"), SMALL), Ok(false));
}

#[test]
fn geometry_resolve_full_and_blocked() {
    // Wolna droga: pełny ruch z obrotem.
    let r = resolve_move(ORIGIN, code("k2"), SMALL, &[]).unwrap();
    assert_eq!(r.kind, MoveKind::Full);
    assert_eq!(r.pose, Pose::new(0, 120_000, 180_000));

    // Beczka (bez ruchu częściowego) w zajęte miejsce: zablokowana, statek zostaje.
    let blockers = [Blocker::ship(3, Pose::new(90_000, 0, 0), SMALL)];
    let r = resolve_move(ORIGIN, code("rr"), SMALL, &blockers).unwrap();
    assert_eq!(r.kind, MoveKind::Blocked);
    assert_eq!(r.pose, ORIGIN);
    assert_eq!(r.bumped, vec![3]);

    // Statek po drodze, ale nie na końcu: pełny ruch (statki blokują tylko pozycję).
    let blockers = [Blocker::ship(4, Pose::new(0, 60_000, 0), SMALL)];
    let r = resolve_move(ORIGIN, code("s4"), SMALL, &blockers).unwrap();
    assert_eq!(r.kind, MoveKind::Full);
    assert!(r.bumped.is_empty());

    // Start w nakładaniu i cel zajęty: nawet część 0 koliduje.
    let blockers = [Blocker::ship(5, Pose::new(0, 30_000, 0), BaseSize::Large)];
    let r = resolve_move(ORIGIN, code("s1"), SMALL, &blockers).unwrap();
    assert_eq!(r.kind, MoveKind::Blocked);
    assert_eq!(r.pose, ORIGIN);

    // Prędkość 0: mod nie sprawdza kolizji ze statkami.
    let r = resolve_move(ORIGIN, code("k0"), SMALL, &blockers).unwrap();
    assert_eq!(r.kind, MoveKind::Full);
    assert_eq!(r.pose.heading, 180_000);
}

#[test]
fn geometry_resolve_partial_is_last_free_part() {
    // Łuk w statek stojący na końcu: wynik to ostatnia wolna część na siatce 1/1000.
    let target = final_pose(ORIGIN, code("br2"), SMALL).unwrap();
    let blockers = [Blocker::ship(9, target, BaseSize::Medium)];
    let r = resolve_move(ORIGIN, code("br2s"), SMALL, &blockers).unwrap();
    let MoveKind::Partial { part } = r.kind else {
        panic!("{r:?}");
    };
    let at = |p| ship_shape(pose_along(ORIGIN, code("br2"), SMALL, p).unwrap(), SMALL);
    assert!(!at(part).overlaps(&blockers[0].shape));
    assert!(at(part + 1).overlaps(&blockers[0].shape));
    // Segnor częściowy nie obraca o 180.
    let heading = |p| pose_along(ORIGIN, code("br2"), SMALL, p).unwrap().heading;
    assert!((heading(part)..=heading(part + 1)).contains(&r.pose.heading));
    let stopped = ship_shape(r.pose, SMALL);
    assert!(!stopped.overlaps(&blockers[0].shape));
    assert!(stopped.distance_um(&blockers[0].shape) <= 2);
    assert_eq!(r.bumped, vec![9]);
}

#[test]
fn geometry_resolve_obstacles_reported() {
    let square = |cx: f64, cy: f64, h: f64| {
        Shape::convex(vec![
            Vec2::new(cx - h, cy - h),
            Vec2::new(cx + h, cy - h),
            Vec2::new(cx + h, cy + h),
            Vec2::new(cx - h, cy + h),
        ])
    };
    let blockers = [
        // Pod szablonem s3 (szablon od y=20 do y=140, szerokość 20).
        Blocker::obstacle(1, square(0.0, 60.0, 3.0)),
        // W pozycji końcowej s3 (środek y=160).
        Blocker::obstacle(2, square(15.0, 170.0, 3.0)),
        // Z boku, poza wszystkim.
        Blocker::obstacle(3, square(60.0, 60.0, 3.0)),
        // Pod bazą na starcie i pod szablonem: ignorowana przy szablonie (jak w modzie).
        Blocker::obstacle(4, square(0.0, 21.0, 3.0)),
    ];
    let r = resolve_move(ORIGIN, code("s3"), SMALL, &blockers).unwrap();
    assert_eq!(r.kind, MoveKind::Full);
    assert_eq!(r.pose, Pose::new(0, 160_000, 0));
    assert_eq!(r.touched, vec![1, 2]);

    // Przeszkoda pod łukiem: łuk w prawo trafia, w lewo nie.
    // Środek łuku szablonu skrętu 2 (promień 62,5 mm, początek w (0, 20)) w połowie kąta.
    let tpl = template_shape(ORIGIN, code("tr2"), SMALL).unwrap().unwrap();
    let a = core::f64::consts::FRAC_PI_4;
    let mid = Vec2::new(62.5 * (1.0 - libm::cos(a)), 20.0 + 62.5 * libm::sin(a));
    let obstacle = Blocker::obstacle(8, square(mid.x, mid.y, 2.0));
    assert!(tpl.overlaps(&obstacle.shape));
    let r = resolve_move(ORIGIN, code("tr2"), SMALL, core::slice::from_ref(&obstacle)).unwrap();
    assert_eq!(r.touched, vec![8]);
    let r = resolve_move(ORIGIN, code("tl2"), SMALL, &[obstacle]).unwrap();
    assert!(r.touched.is_empty());
}

#[test]
fn geometry_templates_follow_mod_placement() {
    // Beczka małej bazy: szablon 20x40 przy prawym boku, od x=20 do x=60.
    let t = template_shape(ORIGIN, code("rr"), SMALL).unwrap().unwrap();
    let pts = t.parts()[0].points();
    let xs: Vec<f64> = pts.iter().map(|p| p.x).collect();
    let ys: Vec<f64> = pts.iter().map(|p| p.y).collect();
    let (min_x, max_x) = xs
        .iter()
        .fold((f64::MAX, f64::MIN), |a, &x| (a.0.min(x), a.1.max(x)));
    let (min_y, max_y) = ys
        .iter()
        .fold((f64::MAX, f64::MIN), |a, &y| (a.0.min(y), a.1.max(y)));
    assert!((min_x - 20.0).abs() < 1e-9 && (max_x - 60.0).abs() < 1e-9);
    assert!((min_y + 10.0).abs() < 1e-9 && (max_y - 10.0).abs() < 1e-9);
    // Wsteczny łuk zaczyna się z tyłu bazy.
    let t = template_shape(ORIGIN, code("br1r"), SMALL)
        .unwrap()
        .unwrap();
    assert!(
        t.parts()
            .iter()
            .flat_map(|p| p.points())
            .all(|p| p.y <= -20.0 + 1e-9)
    );
    // Koniec łuku 1 (środek szablonu) to początek bazy po manewrze.
    let end = final_pose(ORIGIN, code("br1"), SMALL).unwrap();
    let back_mid = Vec2::new(
        end.x_mm() - 20.0 * libm::sin(core::f64::consts::FRAC_PI_4),
        end.y_mm() - 20.0 * libm::cos(core::f64::consts::FRAC_PI_4),
    );
    let t = template_shape(ORIGIN, code("br1"), SMALL).unwrap().unwrap();
    let last = t.parts().last().unwrap().points();
    let tip = Vec2::new((last[2].x + last[3].x) / 2.0, (last[2].y + last[3].y) / 2.0);
    assert!((tip.x - back_mid.x).abs() < 0.01 && (tip.y - back_mid.y).abs() < 0.01);
    // Ruchy bez szablonu.
    assert_eq!(template_shape(ORIGIN, code("a1"), SMALL), Ok(None));
    assert_eq!(template_shape(ORIGIN, code("tr4"), SMALL), Ok(None));
}
