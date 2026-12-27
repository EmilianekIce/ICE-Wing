//! Krytyk osłony ślizga się po sferze. Krytyk poszycia wychodzi
//! z powierzchni modelu, w stronę, z której nadleciał pocisk.
use super::{Glow, Salvo, SelectRing, TAU, field::LightMesh};
use bevy::prelude::*;

pub(super) const OVERLOAD: f32 = 0.79;
pub(super) const RUPTURE: f32 = 0.92;

impl Salvo {
    pub(super) fn overload(
        &self,
        normal: Vec3,
        age: f32,
        lines: &mut Gizmos<SelectRing>,
        glow: &mut Gizmos<Glow>,
        light: &mut LightMesh,
    ) {
        let p = age / OVERLOAD;
        if !(0. ..1.).contains(&p) {
            return;
        }
        let (x, y) = normal.any_orthonormal_pair();
        let contact = self.target + self.radius * normal;
        let violet = Color::linear_rgb(1.37, 0.16, 3.8);
        let frost = Color::linear_rgb(1.13, 1.94, 3.7);
        let echo = (1. - ((age - 0.19) / 0.14).abs()).max(0.);
        light.flare(contact, 26., violet, 1.12 * (1. - p).powi(3) + echo * 0.45);
        light.flare(contact, 10., frost, (1. - p).powi(4) + echo * 0.64);
        // Każda gałąź ma swój przebieg. Punkty korony przesuwają się
        // po sferze, bez losowania nowej łamanej w każdej klatce.
        let surface = |a: f32, theta: f32| {
            self.target
                + self.radius
                    * 1.014
                    * (normal * theta.cos() + (x * a.cos() + y * a.sin()) * theta.sin())
        };
        for i in 0..9 {
            let seed = 2.4 * i as f32;
            let u = (p - 0.037 * (i % 3) as f32) / (0.78 + 0.16 * seed.sin());
            if !(0. ..1.).contains(&u) {
                continue;
            }
            let front = (1.54 + 0.43 * seed.cos()) * (1. - (1. - u).powi(5));
            let alpha = (1. - u * u) * (0.81 + 0.19 * (seed + 34. * u).cos());
            let point = |t: f32| {
                let d = t * front;
                let twist = 0.19 * (3. * d + seed).sin()
                    + 0.095 * (d * 17. + seed + 3. * u).sin()
                    + 0.062 * (d * 43. - seed - 6. * u).cos();
                (seed + twist, d)
            };
            let bolt = (0..=23).map(|j| {
                let t = j as f32 / 23.;
                let (angle, d) = point(t);
                surface(angle, d)
            });
            glow.linestrip(bolt.clone(), violet.with_alpha(alpha * 0.68));
            lines.linestrip(bolt, frost.with_alpha(alpha * 0.97));
            let (a, d) = point(0.52);
            let branch = (0..=8).map(|k| {
                let t = k as f32 / 8.;
                surface(a + t * 0.44 + 0.052 * (t * 19.).sin(), d + t * front * 0.32)
            });
            lines.linestrip(branch, violet.with_alpha(alpha * 0.95));
            let (a, d) = point(1.);
            light.flare(surface(a, d), 6.3, violet, alpha);
        }
        // Druga, cofająca się fala wygasza wyładowania na osłonie.
        if p > 0.21 {
            let u = (p - 0.21) / 0.79;
            let wave = (0..=56).map(|i| surface(TAU * i as f32 / 56., 1.68 * (1. - u)));
            let fade = 4. * u * (1. - u);
            glow.linestrip(wave.clone(), violet.with_alpha(fade * 0.36));
            lines.linestrip(wave, frost.with_alpha(fade * 0.58));
        }
    }

    pub(super) fn rupture(
        &self,
        age: f32,
        lines: &mut Gizmos<SelectRing>,
        glow: &mut Gizmos<Glow>,
        light: &mut LightMesh,
    ) {
        let p = age / RUPTURE;
        if !(0. ..1.).contains(&p) {
            return;
        }
        let normal = (self.start - self.target).normalize();
        let side = Vec3::Y.cross(normal).normalize_or_zero();
        let up = normal.cross(side);
        let center = self.contact + normal * 1.35;
        let hot = Color::linear_rgb(4., 2.05, 0.44);
        let red = Color::linear_rgb(3.9, 0.085, 0.016);
        let orange = Color::linear_rgb(3.9, 0.48, 0.034);
        let burst = |delay: f32, time: f32| (1. - (age - delay).max(0.) / time).max(0.).powi(2);
        light.flare(center, 36., red, 1.36 * burst(0., 0.52));
        light.flare(center, 20., hot, 1.60 * burst(0., 0.23));
        // Dwa nieco odchylone fronty ciśnienia. Drugi impuls odpowiada
        // pęknięciu słyszalnemu po pierwszym uderzeniu.
        for (lag, tilt, radius) in [(0., 0.34, 43.), (0.15, -0.46, 30.)] {
            let u = (age - lag) / 0.45;
            if !(0. ..1.).contains(&u) {
                continue;
            }
            let axis = (normal + up * tilt).normalize_or_zero();
            let wave = (0..=56).map(|j| {
                let a = TAU * j as f32 / 56.;
                center
                    + normal * u * 6.
                    + (3. + radius * u.sqrt()) * (side * a.cos() + axis * a.sin())
            });
            let fade = (1. - u).powi(2);
            glow.linestrip(wave.clone(), red.with_alpha(0.77 * fade));
            lines.linestrip(wave, orange.with_alpha(0.95 * fade));
        }
        for i in 0..8 {
            let a = i as f32 * 2.4;
            let u = (age - 0.024 * i as f32) / 0.48;
            if !(0. ..1.).contains(&u) {
                continue;
            }
            let dir = normal * (0.6 + 0.28 * a.cos()) + side * a.cos() + up * (0.44 + a.sin());
            let at = center + dir * (2.5 + 10.5 * u.sqrt());
            light.flare(at, 11. + 9. * u, red, (1. - u).powi(2) * 0.84);
            light.flare(at, 7.3 + 4. * u, hot, (1. - u).powi(4));
        }
        // Obrót odłamków i opór zamieniają długie smugi w gasnące punkty.
        for i in 0..23 {
            let a = i as f32 * 2.4;
            let u = p / (0.56 + 0.44 * ((i * 17) % 23) as f32 / 22.);
            if u >= 1. {
                continue;
            }
            let velocity = (side * a.cos()
                + up * (a.sin() * 0.72 + 0.26)
                + normal * (0.22 + 0.21 * (i % 4) as f32))
                * (20. + (i * 13 % 33) as f32);
            let point = |s: f32| {
                let mut pos = center + velocity * (1. - (-2.37 * s).exp()) - Vec3::Y * 8. * s * s;
                pos.y = pos.y.max(1.2);
                pos
            };
            let head = point(u);
            let tail = point((u - 0.12).max(0.));
            let alpha = 1. - u;
            glow.line_gradient(
                tail,
                head,
                red.with_alpha(0.),
                orange.with_alpha(alpha * 0.58),
            );
            lines.line_gradient(tail, head, red.with_alpha(0.), hot.with_alpha(alpha));
            if i % 3 == 0 {
                let rot = Quat::from_euler(EulerRot::XYZ, a + 8. * u, 11. * u, a - 14. * u);
                light.fragment(head, rot, 1.3 + 0.38 * a.sin(), alpha);
                light.flare(head, 4.1, orange, alpha * alpha);
            }
        }
    }
}
