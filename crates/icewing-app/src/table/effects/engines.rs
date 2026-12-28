//! Położenie dysz w układzie kadłuba. Ustawiamy je raz po wczytaniu
//! siatki, również przy zmianie położenia skrzydeł.
use super::{Flight, Hull, ShipAnim, field::LightMesh};
use bevy::prelude::*;

pub(super) fn sockets(key: &str, data: &[[f32; 3]], pose: &Transform, center: Vec3) -> Vec<Vec3> {
    let points = || {
        data.iter()
            .map(|p| pose.transform_point(Vec3::from_array(*p)))
    };
    let (lo, hi) = points().fold((center, center), |(lo, hi), p| (lo.min(p), hi.max(p)));
    let width = hi.x - lo.x;
    let mid = center.x;
    let mut motors = Vec::with_capacity(4);
    // Dla kadłubów z wysuniętymi płatami sam najdalszy przekrój
    // wypada na skrzydłach. Kotwice zmierzone na modelach z paczki
    // w mm przenosimy przez tę samą macierz, co samą siatkę.
    if pose.scale.x > 1. {
        let local = |v| pose.transform_point(v / 17.2945);
        let pair = |x: f32, y, z| vec![local(vec3(-x, y, z)), local(vec3(x, y, z))];
        match key {
            "hyenaclassdroidbomber" => {
                return vec![local(vec3(-3.8, 0.5, 14.9)), local(vec3(4.7, 0.5, 14.9))];
            }
            "vultureclassdroidfighter" => return vec![local(vec3(0.1, 0.3, 9.6))],
            "tiefofighter" => return pair(2.45, 5., 5.4),
            "rz2awing" => return pair(4.3, 2.1, 15.3),
            "fangfighter" => return pair(3.5, 2.8, 20.8),
            "delta7aethersprite" => return pair(3.1, 1.1, 10.6),
            "nabooroyaln1starfighter" => return pair(10.55, 2., 6.3),
            "arc170starfighter" => return pair(8.3, 5.7, 15.1),
            "firesprayclasspatrolcraft" => return pair(14., 18., 14.8),
            _ => {}
        }
    }
    if wide_drive(key) && hi.z > 0. && !data.is_empty() {
        let (a, b) = points().filter(|v| v.z >= hi.z - 0.18).fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(a, b), v| (a.min(v), b.max(v)),
        );
        let rear = a.midpoint(b);
        // Krawędź dyszy biegnie wzdłuż całej zaokrąglonej rufy.
        return (-10..=10)
            .map(|i| {
                let u = i as f32 * 0.064;
                rear + vec3(u, 0., -0.49 * u * u) * hi.z
            })
            .collect();
    }
    if matches!(
        key,
        "t65xwing"
            | "t70xwing"
            | "btla4ywing"
            | "btlbywing"
            | "btanr2ywing"
            | "rz1awing"
            | "v19torrentstarfighter"
    ) {
        // Dysze na tylnej krawędzi. Środek każdego wylotu wyznaczamy z
        // jego obwiedni, nie z liczby wierzchołków powielonych w UV.
        let four = key.ends_with("xwing");
        for sign in [-1., 1.] {
            for side in if four { &[-1., 1.][..] } else { &[0.][..] } {
                let mut a = Vec3::splat(f32::INFINITY);
                let mut b = Vec3::splat(f32::NEG_INFINITY);
                for p in points().filter(|p| {
                    p.z >= hi.z - 0.18
                        && sign * (p.x - mid) > 0.
                        && (!four || *side * (p.y - center.y) > 0.)
                }) {
                    a = a.min(p);
                    b = b.max(p);
                }
                if a.is_finite() {
                    motors.push(a.midpoint(b));
                }
            }
        }
        if !motors.is_empty() {
            return motors;
        }
    }
    // Panele boczne myśliwców i końcówki skrzydeł często wystają
    // daleko za silnik. Szukamy powierzchni rufy blisko osi ciągu.
    let twin = key.starts_with("tie") || key.contains("droid") || width > 45.;
    let spacing = if key.starts_with("tie") { 0.064 } else { 0.16 };
    for side in if twin { &[-1., 1.][..] } else { &[0.][..] } {
        let x = mid + side * width * spacing;
        let score = |p: &Vec3| p.z - 2.65 * (p.x - x).abs() - 1.35 * (p.y - center.y).abs();
        if let Some(p) = points().max_by(|a, b| score(a).total_cmp(&score(b))) {
            let at = Vec3::new(x, p.y, p.z);
            motors.push(at);
        }
    }
    motors
}

fn wide_drive(key: &str) -> bool {
    matches!(
        key,
        "modifiedyt1300lightfreighter"
            | "customizedyt1300lightfreighter"
            | "scavengedyt1300lightfreighter"
            | "scavengedyt1300"
    )
}

fn thrust(flight: Flight, t: f32) -> f32 {
    let (peak, attack) = match flight {
        Flight::Boost => (1.25, 7.5),
        Flight::Slam => (1.55, 6.5),
        Flight::Roll(_) => (0.46, 3.),
        Flight::Decloak => (0.83, 4.),
        _ => (0.67, 3.9),
    };
    peak * crate::table::move_ease(t * attack) * crate::table::move_ease((1. - t) * 2.6)
}

pub(super) fn exhaust(
    frame: &mut LightMesh,
    name: &str,
    hull: &Hull,
    world: Transform,
    flight: Option<&ShipAnim>,
    time: f32,
    airborne: f32,
) {
    let power = flight.map_or(0., |a| thrust(a.current.flight, a.progress()));
    if airborne <= 0.01 {
        return;
    }
    let tint = if name.ends_with("xwing") {
        Color::linear_rgb(2.8, 0.055, 0.74)
    } else if name.starts_with("tie") {
        Color::linear_rgb(2.65, 0.27, 0.045)
    } else if name.ends_with("ywing") || name.ends_with("awing") {
        Color::linear_rgb(2.7, 0.88, 0.09)
    } else {
        Color::linear_rgb(0.09, 1.08, 2.95)
    };
    let flutter = 1. + 0.074 * (time * 2.71).sin() + 0.038 * (time * 6.27).sin();
    if wide_drive(name) && hull.motors.len() > 2 {
        frame.drive_strip(&hull.motors, world, flutter, power, tint);
        return;
    }
    let radius = if hull.motors.len() >= 4 {
        1.17
    } else if name.starts_with("tie") {
        0.97
    } else {
        (hull.radius * 0.067).clamp(1.19, 2.65)
    };
    let axis = world.rotation * Vec3::Z;
    for (i, p) in hull.motors.iter().enumerate() {
        let (radius, tint) = hull.nozzles.get(i).copied().unwrap_or((radius, tint));
        let phase = time * 13. + i as f32 * 1.7;
        let pulse = flutter + 0.057 * phase.sin() + 0.035 * (phase * 1.71).sin();
        let size = radius * (0.95 + power * 0.4) * pulse * airborne.sqrt();
        let length = (6.3 + power * 19.) * pulse * radius.sqrt() * airborne;
        let port = world.transform_point(*p);
        frame.jet(port, world.rotation, size, length, tint);
        frame.flare(
            port + axis * size * 0.8,
            size * 3.6,
            tint,
            (0.43 + 0.14 * power) * airborne,
        );
        if power > 0.02 {
            frame.flare(
                port + axis * (length * 0.33),
                size * 3.4,
                tint,
                0.12 * power * airborne,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn droid_motors_clear_the_center_and_wide_drive_curves_along_the_stern() {
        let scale = Transform::from_scale(Vec3::splat(17.2945));
        let points = [
            [0., -0.5, 2.7],
            [0., 0.5, 2.7],
            [-2., 0., -1.],
            [2., 0., -1.],
        ];
        let hyena = sockets("hyenaclassdroidbomber", &points, &scale, Vec3::ZERO);
        assert_eq!(hyena.len(), 2);
        assert!(hyena[0].x < 0. && hyena[1].x > 0.);
        let strip = sockets("modifiedyt1300lightfreighter", &points, &scale, Vec3::ZERO);
        assert!(strip.windows(2).all(|p| p[0].x < p[1].x));
        let center = strip[strip.len() / 2];
        assert!((center.z - 46.7).abs() < 0.1);
        assert!(strip[0].z < center.z && strip.last().unwrap().z < center.z);
    }

    #[test]
    fn exhaust_follows_the_nozzles_and_spools_down() {
        let points = [
            [-5., -2., 15.],
            [5., -2., 15.],
            [-5., 2., 15.],
            [5., 2., 15.],
            [0., 0., -23.],
        ];
        let mounts = sockets("t65xwing", &points, &Transform::IDENTITY, Vec3::ZERO);
        assert_eq!(mounts.len(), 4);
        for point in mounts {
            assert!(points.contains(&point.to_array()));
        }
        assert!(thrust(Flight::Boost, 0.25) > 1.7 * thrust(Flight::Cruise, 0.25));
        assert_eq!(thrust(Flight::Boost, 0.), 0.);
        assert_eq!(thrust(Flight::Slam, 1.), 0.);
    }
}
