//! Kontakt kadłubów i kruszenie skały. To reakcja na wykonany ruch,
//! niezależna od późniejszego rozpatrywania kart, rzutów i obrażeń.
use std::collections::BTreeMap;

use super::{ShipAnim, field::LightMesh, move_ease, pose_transform, sample_pose};
use crate::game::Contact;
use bevy::prelude::*;
use icewing_core::geometry::ObjectId;

#[derive(Default)]
struct Jolt {
    shift: Vec3,
    spin: Vec3,
}

#[derive(Default)]
pub(super) struct Impacts(BTreeMap<ObjectId, Jolt>);

impl Impacts {
    pub(super) fn adjust(&self, id: ObjectId, root: Quat, pose: &mut Transform) {
        if let Some(j) = self.0.get(&id) {
            let shift = j.shift.xz().clamp_length_max(7.);
            pose.translation += root.inverse() * vec3(shift.x, j.shift.y.clamp(-28., 8.), shift.y);
            pose.rotation *= Quat::from_scaled_axis(root.inverse() * j.spin.clamp_length_max(0.39));
        }
    }

    pub(super) fn add(
        &mut self,
        anim: &ShipAnim,
        height: f32,
        radius: f32,
        droid: bool,
        fx: &mut LightMesh,
    ) {
        for hit in &anim.current.contacts {
            let dt = anim.elapsed - hit.at;
            let lead = hit.at.min(0.21);
            if dt < -lead || anim.elapsed >= hit.at + Contact::SECONDS {
                continue;
            }
            let t = hit.at / anim.current.seconds;
            let at = |t| pose_transform(sample_pose(&anim.current.samples, anim.distance(t)));
            let root = at(t);
            let into = (at(t + 0.06).translation - at(t - 0.09).translation)
                .try_normalize()
                .unwrap_or(root.rotation * Vec3::NEG_Z);
            let delta = pose_transform(hit.pose).translation - root.translation;
            let normal = delta.try_normalize().unwrap_or(into);
            let side = normal.cross(Vec3::Y);
            let p = (dt / Contact::SECONDS).max(0.);
            let approach = move_ease((dt + lead) / lead) * (1. - move_ease(p / 0.33));
            // Uderzenie ma krótki pierwszy impuls i dłuższe, tłumione
            // wychylenie powrotne. Nie całkujemy po klatkach renderera.
            let recoil = (p * 12.).sin() * (-3.7 * p).exp() * (1. - p);
            let tilt = (p * 16.).sin() * (-3. * p).exp() * (1. - p);
            let a = self.0.entry(anim.current.ship).or_default();
            if let Some(id) = hit.other {
                let reach = (delta.length() * 0.5).min(radius + 4.);
                let close = (reach - radius * 0.6).clamp(0., 5.);
                a.shift += normal * (close * approach - 8.8 * recoil) + Vec3::Y * 4.7 * recoil;
                a.spin += (side * 0.31 + normal * 0.44) * tilt;
                let b = self.0.entry(id).or_default();
                b.shift += normal * (7.4 * recoil - 1.8 * approach) - Vec3::Y * 2.4 * recoil;
                b.spin -= (side * 0.24 + normal * 0.32) * tilt;
                let center = root.translation + normal * reach + Vec3::Y * height;
                if dt >= 0. {
                    spray(fx, center, normal, p, false, 1.);
                }
            } else {
                // Przelot przez skałę opuszcza dziób do grzbietu. Droidy
                // podchodzą łagodnie, łapy rozkłada dopiero otwarcie karty.
                let soft = droid && t > 0.78;
                let force = if soft { 0.28 } else { 1. };
                let dive = (height - 24. - radius * 0.64).clamp(0., 27.);
                a.shift += normal * (4. * approach) - into * (6. * recoil * force)
                    + Vec3::Y * (9. * recoil * force - dive * approach);
                a.spin += into.cross(Vec3::Y) * (0.18 * approach - 0.37 * tilt) * force
                    + into * (0.56 * tilt * force);
                let center = root.translation
                    + normal * (delta.length() * 0.63).min(radius + 4.)
                    + Vec3::Y * (height - dive - radius * 0.35);
                if dt >= 0. {
                    spray(fx, center, normal, p, true, force);
                }
            }
        }
    }
}

fn spray(fx: &mut LightMesh, origin: Vec3, axis: Vec3, p: f32, rock: bool, force: f32) {
    let gold = Color::linear_rgb(3.2, 1.06, 0.18);
    let ice = Color::linear_rgb(0.31, 1.47, 2.95);
    let hot = Color::linear_rgb(3.2, 2.6, 1.9);
    let fade = (1. - p).powi(2) * force;
    fx.flare(
        origin,
        14. + 24. * p,
        if rock { gold } else { ice },
        fade * 0.88,
    );
    fx.flare(origin, 9.0, hot, fade * 1.35);
    let across = axis.cross(Vec3::Y);
    for i in 0..if rock { 29 } else { 21 } {
        let n = i as f32;
        let a = n * 2.39996;
        let v = (0.61 + n * 1.04).sin();
        let dir = if rock {
            across * a.cos() - axis * (a.sin() + 0.24) + Vec3::Y * (0.57 + 0.55 * v)
        } else {
            across * a.sin() + Vec3::Y * a.cos() + axis * (0.43 * v)
        };
        let speed = (12. + (i * 13 % 29) as f32) * force.sqrt();
        let head = origin + dir * speed * (1. - (-3.1 * p).exp());
        if rock && i % 3 == 0 {
            fx.fragment(
                head,
                Quat::from_euler(EulerRot::XYZ, a + 8. * p, n + 4. * p, 6. * p),
                (1.7 + 0.8 * v) * (1. - p) * force.sqrt(),
                fade,
            );
        } else {
            let tint = if !rock && i % 3 == 0 { ice } else { gold };
            fx.comet(
                head,
                dir.normalize_or_zero(),
                (0.72 + v * 0.31) * fade.sqrt(),
                tint,
            );
            fx.flare(head, 3.6 * (1. - p), tint, 0.87 * fade);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{AnimRequest, Flight};
    use icewing_core::geometry::Pose;

    #[test]
    fn bump_pushes_hulls_apart_and_settles_without_touching_either_plate() {
        let end = Pose::new(0, 120_000, 0);
        let hit = Contact {
            at: 0.92,
            pose: Pose::new(0, 160_000, 0),
            other: Some(2),
        };
        let mut anim = ShipAnim::new(AnimRequest {
            flight: Flight::Cruise,
            ship: 1,
            samples: vec![Pose::default(), end],
            contacts: vec![hit],
            seconds: 1.,
            undo: false,
        });
        let frame = |a: &ShipAnim| {
            let mut j = Impacts::default();
            j.add(a, 63., 19., false, &mut LightMesh::default());
            [1, 2].map(|id| {
                let mut tr = Transform::IDENTITY;
                j.adjust(id, Quat::IDENTITY, &mut tr);
                tr
            })
        };
        assert_eq!(frame(&anim), [Transform::IDENTITY; 2]);
        anim.advance(1.);
        let [a, b] = frame(&anim);
        assert!(a.translation.z > 0. && b.translation.z < 0.);
        assert_ne!(a.rotation, Quat::IDENTITY);
        assert_eq!(anim.pose(), end);
        anim.advance(1.);
        assert_eq!(frame(&anim), [Transform::IDENTITY; 2]);
        assert_eq!(anim.pose(), end);
    }
}
