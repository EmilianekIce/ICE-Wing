//! Lot i rozprysk są odtwarzane wyłącznie ze zdarzeń dokonanych.
use super::{
    BTreeMap, DeviceKind, GameState, Id, LightMesh, Miniature, Model, ObjectId, Pose, SelectRing,
    Still, move_ease, pose_transform,
};
use crate::game::DeviceFx;
use bevy::prelude::*;
use icewing_core::{rules::devices::Device, state::GameId};
use std::f32::consts::TAU;

struct Flight {
    device: Device,
    start: Vec3,
    elapsed: f32,
    duration: f32,
    launch: bool,
}

impl Flight {
    fn sample(&self, mut end: Transform) -> Transform {
        let t = (self.elapsed / self.duration).clamp(0., 1.);
        let p = move_ease(t);
        let arc = 4. * t * (1. - t);
        let lift = if self.launch { 16. } else { 6. };
        end.translation = self.start.lerp(end.translation, p) + Vec3::Y * lift * arc;
        if self.device.kind.is_mine() || self.device.kind.is_bomb() {
            end.rotate_local_x(TAU * p * if self.launch { 1. } else { -1. });
        }
        end.scale *= 0.3 + 0.7 * move_ease(2.5 * t);
        end
    }
}

struct Blast {
    device: Device,
    elapsed: f32,
}

const BLAST_SECONDS: f32 = 0.76;

impl Blast {
    fn draw(&self, lines: &mut Gizmos<SelectRing>, fx: &mut LightMesh) {
        use DeviceKind::*;
        let p = self.elapsed / BLAST_SECONDS;
        let center = pose_transform(self.device.pose).translation + Vec3::Y * 10.;
        let electric = matches!(
            self.device.kind,
            IonBomb | ElectroProtonBomb | ElectroChaff | ConnerNet
        );
        let seismic = self.device.kind == SeismicCharge;
        let tint = if electric {
            Color::linear_rgb(0.23, 1.8, 4.)
        } else if seismic {
            Color::linear_rgb(0.56, 1.25, 4.)
        } else {
            Color::linear_rgb(3.9, 0.67, 0.08)
        };
        let white = Color::linear_rgb(3., 3., 3.);
        let fade = (1. - p).powi(2);
        // Jasny rdzeń rozszerza się i gaśnie szybciej od zewnętrznego gazu.
        fx.flare(center, 20. + 59. * p.sqrt(), tint, 0.95 * fade);
        fx.flare(center, 6. + 25. * p.sqrt(), white, 1.55 * fade * (1. - p));
        // Front fali celowo nie odpowiada żadnemu z pasm zasięgu.
        let reach = if seismic {
            121.
        } else if electric {
            68.
        } else {
            45.
        };
        let wave = (0..=72).map(|i| {
            let a = TAU * i as f32 / 72.;
            let radial = vec3(a.cos(), 0., a.sin());
            let ripple = if electric {
                (a * 4. + p * 21.).sin() + 0.55 * (a * 9. - p * 12.).cos()
            } else {
                0.
            };
            center + (reach * p.sqrt() + 1.7 * ripple) * radial + Vec3::Y * ripple
        });
        lines.linestrip(
            wave,
            tint.with_alpha(fade * if seismic { 0.78 } else { 0.12 }),
        );
        for i in 0..23 {
            let az = i as f32 * 2.4 + (self.device.id % 17) as f32;
            let tilt = (az * 0.81).sin().abs();
            let ray = vec3(
                az.cos(),
                if seismic { 0.03 } else { tilt * 0.83 - 0.1 },
                az.sin(),
            );
            let rate = 23. + (i * 19 % 37) as f32;
            let at = |s: f32| center + ray * (rate * (1. - (-3. * s).exp())) - Vec3::Y * 7. * s * s;
            let head = at(p + 0.04);
            let tail = at((p - 0.039).max(0.));
            let power = fade * (0.32 + tilt * 0.51);
            lines.line_gradient(tail, head, tint.with_alpha(0.), white.with_alpha(power));
            fx.flare(head, 3. + 5. * tilt, tint, power);
            fx.flare(center.lerp(head, 0.48), 9. + 11. * p, tint, fade * 0.17);
            if electric && i % 4 == 0 {
                // Rozgałęziona iskra. Przebieg zmienia się płynnie z czasem.
                let tangent = ray.cross(Vec3::Y);
                let mut prev = center;
                for j in 1..=12 {
                    let t = j as f32 / 12.;
                    let seed = az + j as f32 * 9.7;
                    let noise = (seed + p * 37.).sin() + (seed * 4.7 - p * 64.).cos();
                    let bend = noise * 2.6 * (4. * t * (1. - t));
                    let next = center.lerp(head, t) + tangent * bend + Vec3::Y * bend * 0.5;
                    lines.line_gradient(
                        prev,
                        next,
                        white.with_alpha(power),
                        tint.with_alpha(power * 0.88),
                    );
                    fx.flare(next, 6., tint, power * 0.29);
                    prev = next;
                }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Playback {
    game: Option<GameId>,
    previous: BTreeMap<ObjectId, Pose>,
    flights: BTreeMap<ObjectId, Flight>,
    blasts: Vec<Blast>,
}

impl Playback {
    pub(super) fn accept(
        &mut self,
        st: &GameState,
        events: &[DeviceFx],
        mount: impl Fn(ObjectId) -> Vec3,
    ) {
        if self.game != Some(st.game_id) {
            *self = Self {
                game: Some(st.game_id),
                ..default()
            };
        }
        for event in events {
            match *event {
                DeviceFx::Place {
                    device,
                    ship,
                    launch,
                } if !device.kind.is_buoy() && device.kind != DeviceKind::Blaze => {
                    if let Some(source) = st.ship(ship) {
                        let start =
                            pose_transform(source.pose).transform_point(mount(ship) - Vec3::Y * 5.);
                        self.flights.insert(
                            device.id,
                            Flight {
                                device,
                                start,
                                launch,
                                duration: if launch { 0.62 } else { 0.48 },
                                elapsed: 0.,
                            },
                        );
                    }
                }
                DeviceFx::Relocate(device) => {
                    if let Some(&pose) = self.previous.get(&device)
                        && let Some(&remote) = st.devices.remote(device)
                    {
                        self.flights.insert(
                            device,
                            Flight {
                                device: remote,
                                start: pose_transform(pose).translation + Vec3::Y * 8.,
                                launch: false,
                                duration: 0.49,
                                elapsed: 0.,
                            },
                        );
                    }
                }
                DeviceFx::Detonate(device) => {
                    let delay = self
                        .flights
                        .get(&device.id)
                        .map_or(0., |f| f.duration - f.elapsed);
                    self.blasts.push(Blast {
                        device,
                        elapsed: -delay,
                    });
                }
                DeviceFx::Clear => {
                    self.flights.clear();
                    self.blasts.clear();
                }
                _ => {}
            }
        }
        self.previous.clear();
        self.previous.extend(
            st.devices
                .tokens
                .iter()
                .filter(|d| d.kind.is_remote())
                .map(|d| (d.id, d.pose)),
        );
    }

    pub(super) fn advance(
        &mut self,
        dt: f32,
        desired: &mut BTreeMap<Miniature, Pose>,
        lines: &mut Gizmos<SelectRing>,
        fx: &mut LightMesh,
    ) {
        self.flights.retain(|&id, f| {
            f.elapsed += dt;
            if f.elapsed >= f.duration {
                return false;
            }
            let key = Miniature(Id::Object(id), Model::Device(f.device.kind));
            if self.blasts.iter().any(|b| b.device.id == id) {
                desired.entry(key).or_insert(f.device.pose);
            }
            desired.contains_key(&key)
        });
        self.blasts.retain_mut(|b| {
            b.elapsed += dt;
            if b.elapsed >= BLAST_SECONDS {
                return false;
            }
            if b.elapsed >= 0. {
                b.draw(lines, fx);
            }
            true
        });
    }

    pub(super) fn freeze(
        &mut self,
        still: Still,
        lines: &mut Gizmos<SelectRing>,
        fx: &mut LightMesh,
    ) {
        match still {
            Still::Drop(t) => {
                for f in self.flights.values_mut() {
                    f.elapsed = f.duration * t;
                }
            }
            Still::Blast(t) => {
                self.flights.clear();
                if let Some(b) = self.blasts.last_mut() {
                    b.elapsed = t * BLAST_SECONDS;
                    b.draw(lines, fx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn flight(&self, key: Miniature, end: Transform) -> Option<Transform> {
        let Miniature(Id::Object(id), Model::Device(_)) = key else {
            return None;
        };
        Some(self.flights.get(&id)?.sample(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icewing_core::PlayerId;

    fn mine() -> Device {
        Device {
            id: 2,
            kind: DeviceKind::ProximityMine,
            ship: 1,
            owner: PlayerId::ALL[0],
            pose: Pose::new(80_000, 0, 0),
            damage: 0,
            fuses: 0,
            engaged: false,
            charges: 0,
        }
    }

    #[test]
    fn mine_detonating_at_release_waits_for_the_confirmed_drop() {
        let st = GameState::new(GameId::default());
        let mut fx = Playback::default();
        let device = mine();
        let mut f = Flight {
            device,
            start: Vec3::Y * 58.,
            elapsed: 0.,
            duration: 0.5,
            launch: false,
        };
        let tr = Transform::from_xyz(80., 10., 0.);
        assert_eq!(f.sample(tr).translation, f.start);
        f.elapsed = f.duration;
        assert_eq!(f.sample(tr).translation, tr.translation);
        assert!((f.sample(tr).rotation * Vec3::Y).distance(Vec3::Y) < 1e-5);
        f.elapsed = 0.2;
        fx.accept(&st, &[], |_| Vec3::Y * 63.);
        fx.flights.insert(device.id, f);
        fx.accept(&st, &[DeviceFx::Detonate(device)], |_| Vec3::Y * 63.);
        assert!((fx.blasts[0].elapsed + 0.3).abs() < 1e-5);
        fx.accept(&GameState::new(GameId([7; 16])), &[], |_| Vec3::Y * 63.);
        assert!(fx.blasts.is_empty() && fx.flights.is_empty());
    }
}
