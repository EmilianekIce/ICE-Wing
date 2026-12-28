//! Kształt i rytm potwierdzonego strzału. Identyfikator XWS nie decyduje
//! o trafieniu ani o skutkach karty – te przychodzą wyłącznie z silnika.

use super::{Glow, PI, SelectRing, TAU, field::LightMesh};
use bevy::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Weapon {
    Laser,
    Heavy,
    IonCannon,
    ProtonCannon,
    Tractor,
    Jam,
    Proton,
    Advanced,
    Plasma,
    Ion,
    Homing,
    Missile,
    Volley,
    Tracer,
}

impl Weapon {
    pub(super) fn from_xws(xws: &str) -> Self {
        // Warianty ze standardowych zestawów mają przyrostek po myślniku.
        match xws.split('-').next().unwrap_or_default() {
            "protontorpedoes" => Self::Proton,
            "advprotontorpedoes" => Self::Advanced,
            "plasmatorpedoes" | "heavyplasmamissiles" => Self::Plasma,
            "iontorpedoes" | "ionmissiles" | "magpulsewarheads" => Self::Ion,
            "homingtorpedoes" | "homingmissiles" | "seekermissiles" => Self::Homing,
            "clustermissiles" | "multimissilepods" | "barragerockets" | "saturationrockets"
            | "protonrockets" => Self::Volley,
            "xx23sthreadtracers" | "trackingtorpedoes" => Self::Tracer,
            "energyshellcharges" => Self::Missile,
            "tractorbeam" => Self::Tractor,
            "jammingbeam" => Self::Jam,
            "ioncannon" | "ioncannonturret" | "ancillaryionweapons" => Self::IonCannon,
            "protoncannons" => Self::ProtonCannon,
            "heavylasercannon" | "precisiontunedcannons" | "syncedlasercannons" => Self::Heavy,
            id if id.ends_with("missiles") || id.ends_with("torpedoes") => Self::Missile,
            _ => Self::Laser,
        }
    }

    pub(super) fn ordnance(self) -> bool {
        matches!(
            self,
            Self::Proton
                | Self::Advanced
                | Self::Plasma
                | Self::Ion
                | Self::Homing
                | Self::Missile
                | Self::Volley
                | Self::Tracer
        )
    }

    pub(super) fn travel(self, distance: f32) -> f32 {
        match self {
            Self::Advanced => 0.30 + (distance / 1150.).min(0.20),
            Self::Homing | Self::Tracer => 0.42 + (distance / 910.).min(0.40),
            Self::Tractor | Self::Jam => 0.09,
            w if w.ordnance() => 0.32 + (distance / 1050.).min(0.36),
            _ => 0.16 + (distance / 1800.).min(0.22),
        }
    }

    /// Sekundy od zakończenia ataku. Odstępy w obrębie serii są
    /// krótsze niż przerwa między parami. Jedna sekwencja dla obrazu i audio.
    pub(super) fn launches(self, chassis: &str, turret: bool) -> Vec<f32> {
        let pattern: &[f32] = match self {
            Self::Volley => &[0., 0.058, 0.116, 0.174],
            Self::Heavy => &[0., 0.135, 0.345],
            Self::ProtonCannon => &[0., 0.145],
            Self::IonCannon => &[0., 0.147, 0.355],
            Self::Laser if turret && chassis.contains("yt1300") => {
                &[0., 0.10, 0.20, 0.30, 0.53, 0.63]
            }
            Self::Laser if turret && chassis == "firstordertierbheavy" => &[0., 0.085, 0.36, 0.445],
            Self::Laser if turret => &[0., 0.114, 0.32, 0.434],
            Self::Laser if chassis == "resistanceracer" => &[0., 0.081, 0.207, 0.288],
            Self::Laser if chassis == "omicronclassattackshuttle" => &[0., 0.111, 0.307, 0.418],
            Self::Laser if chassis == "sheathipedeiclassshuttle" => &[0., 0.146, 0.327],
            Self::Laser if chassis.ends_with("xwing") => &[0., 0.108, 0.275, 0.383],
            Self::Laser if chassis.starts_with("tie") => &[0., 0.097, 0.194, 0.38, 0.477],
            Self::Laser => &[0., 0.117, 0.265],
            _ => &[0.],
        };
        let aim = if turret { super::gunnery::AIM_TIME } else { 0. };
        pattern.iter().map(|t| t + aim).collect()
    }

    pub(super) fn color(self, green: bool) -> Color {
        let rgb = match self {
            Self::Proton | Self::ProtonCannon => [3.8, 0.06, 0.34],
            Self::Advanced => [4.1, 0.63, 0.04],
            Self::Plasma => [2.4, 0.12, 3.8],
            Self::Ion | Self::IonCannon => [0.08, 1.48, 4.0],
            Self::Homing => [3.9, 2.1, 0.04],
            Self::Volley | Self::Missile => [3.2, 1.15, 0.18],
            Self::Tractor | Self::Tracer => [0.12, 3.1, 2.4],
            Self::Jam => [1.32, 0.56, 3.2],
            _ if green => [0.06, 2.9, 0.24],
            _ => [2.7, 0.15, 0.06],
        };
        Color::linear_rgb(rgb[0], rgb[1], rgb[2])
    }
}

pub(super) struct Projectile {
    pub weapon: Weapon,
    pub start: Vec3,
    pub end: Vec3,
    pub side: f32,
    pub hit: bool,
    pub color: Color,
}

impl Projectile {
    fn at(&self, t: f32) -> Vec3 {
        let t = t.clamp(0., 1.);
        let delta = self.end - self.start;
        let right = delta.cross(Vec3::Y).normalize_or_zero() * self.side;
        // Łuk i odejście od osi wygasają dokładnie w miejscu kontaktu.
        // Przy pudle tor odchyla się tylko na zewnątrz stycznej.
        let (sweep, lift) = match self.weapon {
            Weapon::Proton => (0., 15.),
            Weapon::Advanced => (5. * (TAU * t).sin(), 6. * (TAU * t).cos()),
            Weapon::Plasma => (11. * (TAU * t).sin(), 12.),
            Weapon::Ion => (3., 6. + 3. * (TAU * 2. * t).sin()),
            Weapon::Homing => (35. * (PI * (t - 0.22)).cos(), 24. * t),
            Weapon::Volley => (15., 8. * self.side),
            Weapon::Tracer => (20., 25.),
            _ => (6., 11.),
        };
        let arc = (4. * t * (1. - t)).powi(2) * (delta.length() / 120.).min(1.);
        let sweep = if self.hit { sweep } else { sweep.abs() };
        self.start + delta * (t * (0.50 + 0.50 * t)) + (right * sweep + Vec3::Y * lift) * arc
    }

    /// Żar i smuga korzystają z tej samej funkcji czasu, także w stopklatce.
    pub(super) fn draw(
        &self,
        t: f32,
        lines: &mut Gizmos<SelectRing>,
        glow: &mut Gizmos<Glow>,
        light: &mut LightMesh,
    ) {
        let beam = matches!(self.weapon, Weapon::Jam | Weapon::Tractor);
        let white = Color::linear_rgb(3.4, 3.6, 4.);
        if !self.weapon.ordnance() {
            let tail = match self.weapon {
                Weapon::Jam | Weapon::Tractor => 2.8,
                Weapon::Heavy | Weapon::ProtonCannon => 0.34,
                _ => 0.20,
            };
            if t >= 1. + tail {
                return;
            }
            let head = self.start.lerp(self.end, t.min(1.));
            let back = self.start.lerp(self.end, (t - tail).max(0.));
            glow.line_gradient(
                back,
                head,
                self.color.with_alpha(0.10),
                self.color.with_alpha(0.66),
            );
            lines.line_gradient(back, head, self.color, white);
            if !beam {
                let width = match self.weapon {
                    Weapon::Heavy | Weapon::IonCannon | Weapon::ProtonCannon => 1.35,
                    _ => 0.81,
                };
                light.bolt(back, head, width, self.color);
            }
            if beam {
                let right = (self.end - self.start).cross(Vec3::Y).normalize_or_zero();
                for sign in [-1., 1.] {
                    glow.linestrip(
                        (0..=48).map(|i| {
                            let u = i as f32 / 48.;
                            let a = TAU * (3. * u - 0.9 * t);
                            back.lerp(head, u)
                                + sign * (right * a.sin() + Vec3::Y * a.cos()) * 8. * (PI * u).sin()
                        }),
                        self.color.with_alpha(0.28),
                    );
                }
            }
            return;
        }
        if t >= 1.32 {
            return;
        }
        let head = self.at(t);
        let Some(dir) = (head - self.at(t.min(1.) - 0.018)).try_normalize() else {
            return;
        };
        let size = match self.weapon {
            Weapon::Advanced | Weapon::Plasma => 3.4,
            Weapon::Volley => 1.55,
            _ => 2.45,
        };
        if t < 1. {
            light.comet(head, dir, size, self.color);
            lines.line_gradient(head - dir * size * 2.7, head, self.color, white);
        }
        let right = dir.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(dir);
        // Po trafieniu ogon dobiega do osłony. Próbkujemy tylko odcinek
        // nadal w locie, żeby smuga nie złożyła się w zerowe segmenty.
        let front = t.min(1.);
        let back = (t - 0.32).max(0.);
        let trail = |strand: f32| {
            (0..=24).map(move |i| {
                let age = i as f32 / 24.;
                let time = front + (back - front) * age;
                let wave = TAU * (time * 7. + t);
                let offset = match self.weapon {
                    Weapon::Plasma | Weapon::Advanced => {
                        (right * wave.cos() + up * wave.sin()) * 4.
                    }
                    Weapon::Ion => (right * (time * 151.).cos() + up * (time * 203.).sin()) * 3.,
                    _ => right * size,
                };
                let spread = strand * (age * PI).sin() * ((front - back) / 0.32);
                let alpha = (1. - age).powi(2) * (1. - ((t - 1.) / 0.32).clamp(0., 1.));
                (
                    self.at(time) + offset * spread,
                    self.color.with_alpha(alpha),
                )
            })
        };
        glow.linestrip_gradient(trail(0.));
        if matches!(self.weapon, Weapon::Ion | Weapon::Plasma | Weapon::Advanced) {
            for sign in [-1., 1.] {
                lines.linestrip_gradient(trail(sign));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_rhythm_depends_on_chassis_and_mount_but_torpedoes_are_single() {
        let x = Weapon::Laser.launches("t65xwing", false);
        let tie = Weapon::Laser.launches("tielnfighter", false);
        let twin = Weapon::Laser.launches("modifiedyt1300lightfreighter", true);
        assert_eq!((x.len(), tie.len(), twin.len()), (4, 5, 6));
        assert_eq!(x[0], 0.);
        assert!(twin[0] > 0.);
        assert!(twin[4] - twin[3] > 2. * (twin[1] - twin[0]));
        for times in [x, tie, twin] {
            assert!(times.windows(2).all(|p| p[0] < p[1]));
        }
        assert_eq!(Weapon::Laser.launches("btla4ywing", false)[0], 0.);
        assert!(Weapon::Laser.launches("btla4ywing", true)[0] > 0.);
        for weapon in [
            Weapon::Proton,
            Weapon::Advanced,
            Weapon::Ion,
            Weapon::Homing,
            Weapon::Plasma,
        ] {
            assert_eq!(weapon.launches("t65xwing", false), [0.]);
        }
    }

    #[test]
    fn torpedoes_take_distinct_paths_to_the_same_contact() {
        let mut midpoints = Vec::new();
        for id in [
            "protontorpedoes",
            "advprotontorpedoes",
            "iontorpedoes",
            "plasmatorpedoes",
            "homingtorpedoes",
        ] {
            let weapon = Weapon::from_xws(id);
            assert!(weapon.ordnance());
            let p = Projectile {
                weapon,
                start: Vec3::ZERO,
                end: Vec3::NEG_Z * 172.,
                side: 1.,
                hit: true,
                color: weapon.color(false),
            };
            assert_eq!(p.at(0.), p.start);
            assert_eq!(p.at(1.), p.end);
            let point = p.at(0.38);
            assert!(!midpoints.contains(&point));
            midpoints.push(point);
        }
    }
}
