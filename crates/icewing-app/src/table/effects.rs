//! Efekty korzystają z potwierdzonego ruchu i wyniku ataku, bez obliczania
//! możliwych celów ani przewidywania wyniku rzutu.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use icewing_core::geometry::{FULL_TURN, Pose};
use icewing_core::state::GameId;

use super::{
    BASE_HEIGHT, SELECT_COLOR, SelectRing, Selection, Ship, ShipAnim, ShipHit, Still, move_ease,
    pose_transform, sample_pose,
};
use crate::game::Game;
use crate::measure::Measure;
use crate::pack::Pack;
use crate::ui2::anim::UiClock;

#[derive(Component)]
pub(super) struct HullPivot;

/// Punkty w milimetrach układu kadłuba. Siatki konfiguracji mają własne
/// wymiary, a rozpiętość skrzydeł bywa większa niż bok podstawki.
#[derive(Component)]
pub(super) struct Hull {
    mesh: AssetId<Mesh>,
    pose: Transform,
    center: Vec3,
    radius: f32,
    tips: [Vec3; 2],
}

impl Hull {
    fn measure(mesh: AssetId<Mesh>, positions: &[[f32; 3]], pose: &Transform) -> Option<Self> {
        let points = || {
            positions
                .iter()
                .map(|&p| pose.transform_point(Vec3::from_array(p)))
        };
        let first = points().next()?;
        let (lo, hi) = points().fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let center = lo.midpoint(hi);
        let radius = points()
            .map(|p| p.distance_squared(center))
            .fold(0., f32::max)
            .sqrt();
        // Tylny narożnik każdego skrzydła, na rzeczywistej powierzchni
        // (skrajny X z preferencją tylnej krawędzi). Przy TIE są to panele.
        let tips = [-1., 1.].map(|sign| {
            let score = |p: &Vec3| {
                (p.x - center.x) * sign + (p.z - center.z) * 0.27 - (p.y - center.y).abs() * 0.32
            };
            points()
                .max_by(|a, b| score(a).total_cmp(&score(b)))
                .unwrap_or(center)
        });
        (radius.is_finite() && radius > 0.).then_some(Self {
            mesh,
            pose: *pose,
            center,
            radius,
            tips,
        })
    }

    /// Trafienie w powierzchnię zwróconą do strzelca, blisko linii
    /// celowania. Wybieramy wierzchołek siatki, nie punkt wewnątrz modelu.
    fn surface(&self, mesh: &Mesh, toward: Vec3) -> Option<Vec3> {
        let score = |p: &Vec3| {
            let d = *p - self.center;
            d.dot(toward) - 0.8 * d.cross(toward).length()
        };
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)?
            .as_float3()?
            .iter()
            .map(|&v| self.pose.transform_point(Vec3::from_array(v)))
            .max_by(|a, b| score(a).total_cmp(&score(b)))
    }
}

/// Pomiar wierzchołków przy załadowaniu lub zmianie modelu.
pub(super) fn measure_hulls(
    mut commands: Commands,
    meshes: Res<Assets<Mesh>>,
    models: Query<(&Mesh3d, &Transform, &ChildOf), With<crate::scene::HullGloss>>,
    pivots: Query<&ChildOf, With<HullPivot>>,
    profiles: Query<&Hull>,
) {
    for (model, pose, parent) in &models {
        let Ok(pivot) = pivots.get(parent.parent()) else {
            continue;
        };
        let ship = pivot.parent();
        if profiles.get(ship).is_ok_and(|h| h.mesh == model.0.id()) {
            continue;
        }
        if let Some(mesh) = meshes.get(&model.0)
            && let Some(data) = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .and_then(|v| v.as_float3())
            && let Some(hull) = Hull::measure(model.0.id(), data, pose)
        {
            commands.entity(ship).insert(hull);
        }
    }
}

/// Kierunek przechyłu wynika z lokalnego przyrostu kursu, z uwzględnieniem
/// zawinięcia kąta przez zero. Zerowy na obu końcach ruchu.
fn bank(samples: &[Pose], t: f32) -> Quat {
    if samples.len() < 2 || !(0.0..1.0).contains(&t) || t == 0. {
        return Quat::IDENTITY;
    }
    let a = sample_pose(samples, move_ease(t - 0.09));
    let b = sample_pose(samples, move_ease(t + 0.14));
    let turn = (b.heading - a.heading + FULL_TURN / 2).rem_euclid(FULL_TURN) - FULL_TURN / 2;
    let amount = (PI * t).sin().powi(2);
    let mid = pose_transform(sample_pose(samples, move_ease(t)));
    let velocity =
        mid.rotation.inverse() * (pose_transform(b).translation - pose_transform(a).translation);
    // Przy ruchu poprzecznym kładziemy skrzydło w stronę przesunięcia.
    // Zmiana znaku podczas hamowania wyrównuje kadłub. Pochylenie
    // zależy od kierunku lotu, także w manewrze wstecznym.
    let lateral = (velocity.x / 16.).clamp(-1., 1.);
    let roll = -(0.44 * (turn as f32 / 34_000.).clamp(-1., 1.)
        + 0.31 * lateral * (PI * (t - 0.26)).cos())
    .clamp(-0.56, 0.56)
        * amount;
    let pitch = 0.115 * (TAU * t).sin() * (-velocity.z / 15.).clamp(-1., 1.) * amount.sqrt();
    Quat::from_rotation_z(roll) * Quat::from_rotation_x(pitch)
}

pub(super) fn bank_hulls(
    ships: Query<(&ShipAnim, Option<&Hull>)>,
    mut hulls: Query<(&ChildOf, &mut Transform), With<HullPivot>>,
    mut glow: Gizmos<Glow>,
    mut lines: Gizmos<SelectRing>,
) {
    for (parent, mut pose) in &mut hulls {
        let target = ships
            .get(parent.parent())
            .map_or(Quat::IDENTITY, |(anim, hull)| {
                if anim.current.undo {
                    return Quat::IDENTITY;
                }
                if let Some(h) = hull {
                    wake(anim, h, pose.translation, &mut lines, &mut glow);
                }
                bank(&anim.current.samples, anim.progress())
            });
        if pose.rotation != target {
            pose.rotation = target;
        }
    }
}

/// Krótkie ślady z poprzednich pozycji końcówek skrzydeł. Próbkujemy
/// czas, nie klatki renderera. Nie rysujemy dalszej trasy ani miejsca docelowego.
fn wake(
    anim: &ShipAnim,
    hull: &Hull,
    pivot: Vec3,
    lines: &mut Gizmos<SelectRing>,
    glow: &mut Gizmos<Glow>,
) {
    let strength = (PI * anim.progress()).sin().max(0.).powi(2);
    if strength < 0.02 {
        return;
    }
    let tip_at = |t: f32| {
        let path = &anim.current.samples;
        let root = pose_transform(sample_pose(path, move_ease(t)));
        let rotation = bank(path, t);
        hull.tips
            .map(|point| root.transform_point(pivot + rotation * point))
    };
    let color = Color::linear_rgb(0.35, 1.1, 2.3);
    let mut previous = tip_at(anim.progress());
    for i in 1..=12 {
        let age = i as f32 / 12.;
        let t = (anim.elapsed - 0.16 * age).max(0.) / anim.current.seconds;
        let next = tip_at(t);
        let alpha = |v: f32| (1. - v).powi(2) * strength;
        let a = alpha(age - 1. / 12.);
        let b = alpha(age);
        for (start, end) in previous.into_iter().zip(next) {
            if start.distance_squared(end) < 0.01 {
                continue;
            }
            glow.line_gradient(
                start,
                end,
                color.with_alpha(a * 0.21),
                color.with_alpha(b * 0.21),
            );
            lines.line_gradient(
                start,
                end,
                color.with_alpha(a * 0.76),
                color.with_alpha(b * 0.76),
            );
        }
        if t <= 0. {
            break;
        }
        previous = next;
    }
}

/// Narożniki pokazują wyłącznie statki pod kursorem i aktualny wybór.
/// Ten sam test trafienia dla obu stron, także w trybie wskazywania celu.
#[allow(clippy::too_many_arguments)]
pub(super) fn hover(
    hit: Res<ShipHit>,
    measure: Res<Measure>,
    selected: Res<Selection>,
    ships: Query<(
        Entity,
        &Ship,
        &Transform,
        Option<&crate::bases::MountedBase>,
    )>,
    time: Res<Time>,
    clock: Res<UiClock>,
    mut last: Local<(Option<Entity>, f32)>,
    mut lines: Gizmos<SelectRing>,
) {
    let hovered = hit.entity.filter(|_| !measure.captures_clicks());
    if last.0 != hovered {
        *last = (hovered, 0.);
    }
    last.1 = if clock.instant() {
        1.
    } else {
        (last.1 + time.delta_secs() / 0.13).min(1.)
    };
    for (entity, ship, pose, base) in &ships {
        let (ink, gap) = if Some(entity) == hovered {
            (
                Color::srgb(0.47, 0.93, 1.),
                3. + 5. * (1. - move_ease(last.1)),
            )
        } else if Some(entity) == selected.0 {
            (SELECT_COLOR, 2.)
        } else {
            continue;
        };
        let h = ship.base_mm * 0.5 + gap;
        let len = ship.base_mm * 0.22;
        let y = base.map_or(BASE_HEIGHT + 0.1, crate::bases::MountedBase::outline_y);
        let point = |x, z| pose.transform_point(Vec3::new(x, y, z));
        for (x, z) in [(1., 1.), (1., -1.), (-1., 1.), (-1., -1.)] {
            lines.linestrip(
                [
                    point(x * (h - len), z * h),
                    point(x * h, z * h),
                    point(x * h, z * (h - len)),
                ],
                ink,
            );
        }
    }
}

#[derive(Default, Reflect, GizmoConfigGroup)]
pub(super) struct Glow;

pub(super) struct Salvo {
    game: GameId,
    start: Vec3,
    target: Vec3,
    radius: f32,
    contact: Vec3,
    green: bool,
    hit: bool,
    shield: bool,
    hull: bool,
    critical: bool,
    elapsed: f32,
}

impl Salvo {
    /// Tor pudła styczny do umownej sfery wokół celu. Stały odstęp od środka
    /// sprawiałby, że wiązka mogłaby przejść przez większy model.
    fn beam(&self, side: f32, shield: bool) -> (Vec3, Vec3) {
        let delta = self.target - self.start;
        let forward = delta.normalize_or_zero();
        let lateral = forward.cross(Vec3::Y).normalize_or_zero() * side;
        let origin = self.start + lateral * 6.;
        let end = if self.hit && shield {
            let offset = self.radius.min(22.) * 0.18;
            self.target + lateral * offset - forward * (self.radius.powi(2) - offset.powi(2)).sqrt()
        } else if self.hit {
            self.contact
        } else {
            let distance = delta.length();
            let sin = ((self.radius + 3.) / distance.max(1.)).min(0.96);
            let tangent = forward * (1. - sin * sin).sqrt() + lateral * sin;
            origin + tangent * (distance + 55.)
        };
        (origin, end)
    }

    /// Każdy impuls wychodzi z innej strony modelu. Po pudle smuga przelatuje
    /// obok statku. Kontakt z osłoną i kontakt z kadłubem mają inne rozbłyski.
    fn draw(&self, lines: &mut Gizmos<SelectRing>, glow: &mut Gizmos<Glow>) {
        let delta = self.target - self.start;
        let direction = delta.normalize_or_zero();
        let right = direction.cross(Vec3::Y).normalize_or_zero();
        let travel = 0.16 + (delta.length() / 1800.).min(0.22);
        let (plasma, core) = if self.green {
            (
                Color::linear_rgb(0.06, 2.9, 0.24),
                Color::linear_rgb(1.7, 4., 1.2),
            )
        } else {
            (
                Color::linear_rgb(2.7, 0.15, 0.06),
                Color::linear_rgb(4., 1.9, 0.95),
            )
        };
        for (n, side) in [-1., 1., -1.].into_iter().enumerate() {
            let t = (self.elapsed - n as f32 * 0.085) / travel;
            if t < 0. {
                continue;
            }
            let shield = self.shield && (!self.hull || n == 0);
            let (start, end) = self.beam(side, shield);
            if t < 0.26 {
                let center = start + direction * 8.;
                let alpha = (1. - t / 0.26).powi(2);
                for axis in [right, -right, Vec3::Y, Vec3::NEG_Y] {
                    glow.line_gradient(
                        center,
                        center + axis * (4. + t * 32.),
                        plasma.with_alpha(alpha),
                        plasma.with_alpha(0.),
                    );
                }
            }
            if t < 1.2 {
                let head = start.lerp(end, t.min(1.));
                let tail = start.lerp(end, (t - 0.2).max(0.));
                glow.line_gradient(tail, head, plasma.with_alpha(0.06), plasma.with_alpha(0.45));
                lines.line_gradient(tail, head, plasma, core);
            }
            if self.hit && t >= 1. {
                let critical = self.critical && !shield && n == 2;
                let p = (t - 1.) * travel / if critical { 0.42 } else { 0.29 };
                if p >= 1. {
                    continue;
                }
                let flash = if shield {
                    Color::linear_rgb(0.18, 1.7, 4.)
                } else if self.hull {
                    Color::linear_rgb(4., 1.32, 0.24)
                } else {
                    // Kontakt bez zadania obrażeń, np. przydzielenie żetonu.
                    Color::linear_rgb(1.7, 0.65, 3.2)
                };
                let alpha = (1. - p).powi(2);
                if shield {
                    // Fala energii owija się wokół kadłuba. Tylko efekt
                    // graficzny, odległości nie odnoszą się do miarki w grze.
                    let angle = 0.25 + 2. * p.sqrt();
                    let center = self.target - direction * self.radius * angle.cos();
                    let ring = (0..=32).map(|i| {
                        let a = TAU * i as f32 / 32.;
                        let radial = right * a.cos() + right.cross(direction) * a.sin();
                        center + radial * self.radius * angle.sin()
                    });
                    glow.linestrip(ring.clone(), flash.with_alpha(alpha * 0.18));
                    lines.linestrip(ring, flash.with_alpha(alpha * 0.75));
                }
                if critical {
                    let burn = Color::linear_rgb(3.9, 0.42, 0.06);
                    let radius = 3. + 24. * p.sqrt();
                    let wave = (0..=48).map(|i| {
                        let a = TAU * i as f32 / 48.;
                        end + radius * (Vec3::X * a.cos() + Vec3::Z * a.sin())
                    });
                    glow.linestrip(wave, burn.with_alpha(alpha * 0.6));
                }
                // Odłamki mają różne prędkości i krótkie, gasnące smugi.
                // Trajektorie są funkcjami czasu bez losowania w klatce.
                for i in 0..if critical {
                    18
                } else if shield {
                    5
                } else {
                    9
                } {
                    let a = 2.4 * i as f32 + 0.83 * n as f32;
                    let spark = right * a.cos() + Vec3::Y * a.sin()
                        - direction * (0.25 + (i % 3) as f32 * 0.35);
                    let speed = (18. + (i * 13 % 25) as f32) * if shield { 0.5 } else { 1. };
                    let point = |s: f32| {
                        end + spark * (speed * (1. - (-2.4 * s).exp())) - Vec3::Y * 6. * s * s
                    };
                    let tip = point(p + 0.09);
                    let tail = point((p - 0.11).max(0.));
                    glow.line_gradient(
                        tail,
                        tip,
                        flash.with_alpha(alpha * 0.4),
                        flash.with_alpha(0.),
                    );
                    lines.line_gradient(tail, tip, flash.with_alpha(alpha), flash.with_alpha(0.));
                }
            }
        }
    }
}

/// Przed usunięciem encji zniszczonego statku zapamiętujemy położenie
/// modelu. Animacja nie blokuje kolejnego kroku i nie zmienia stanu gry.
#[allow(clippy::too_many_arguments)]
pub(super) fn salvos(
    mut game: ResMut<Game>,
    ships: Query<(&Ship, &Transform, Option<&Hull>)>,
    meshes: Res<Assets<Mesh>>,
    pack: Res<Pack>,
    time: Res<Time>,
    clock: super::TableClock,
    still: Res<Still>,
    mut live: Local<Vec<Salvo>>,
    mut lines: Gizmos<SelectRing>,
    mut glow: Gizmos<Glow>,
) {
    if (clock.instant() && !matches!(*still, Still::Shot(_))) || game.state().is_none() {
        game.shots.clear();
        live.clear();
        return;
    }
    if game.shots.is_empty() && live.is_empty() {
        return;
    }
    let shots = std::mem::take(&mut game.shots);
    let Some(st) = game.state() else { return };
    let position = |id| {
        ships
            .iter()
            .find(|(s, _, _)| s.game == Some(id))
            .map(|(s, t, hull)| {
                (
                    t.translation
                        + Vec3::Y * pack.ship_height_mm
                        + t.rotation * hull.map_or(Vec3::ZERO, |h| h.center),
                    hull.map_or(s.base_mm * std::f32::consts::FRAC_1_SQRT_2, |h| {
                        h.radius + 2.
                    }),
                    hull.map(|h| (h, t.rotation)),
                )
            })
            .or_else(|| {
                st.devices
                    .remote(id)
                    .map(|d| (pose_transform(d.pose).translation + Vec3::Y * 4., 12., None))
            })
    };
    for shot in shots {
        if let (Some((start, _, _)), Some((target, radius, profile))) =
            (position(shot.attacker), position(shot.defender))
        {
            let incoming = (start - target).normalize_or_zero();
            let contact = profile
                .and_then(|(h, rot)| {
                    let point = h.surface(meshes.get(h.mesh)?, rot.inverse() * incoming)?;
                    Some(target + rot * (point - h.center))
                })
                .unwrap_or(target + incoming * (0.55 * radius));
            let green = st
                .ship(shot.attacker)
                .and_then(|s| s.card.as_ref())
                .is_some_and(|c| matches!(c.faction.as_str(), "galacticempire" | "firstorder"));
            if matches!(*still, Still::Shot(_)) {
                live.clear();
            }
            live.push(Salvo {
                game: st.game_id,
                start,
                target,
                radius,
                contact,
                green,
                hit: shot.hit,
                shield: shot.shield,
                hull: shot.hull,
                critical: shot.critical,
                elapsed: 0.,
            });
        }
    }
    live.retain_mut(|fx| {
        let duration = 0.16
            + (fx.target.distance(fx.start) / 1800.).min(0.22)
            + 0.17
            + if fx.critical {
                0.42
            } else if fx.hit {
                0.29
            } else {
                0.07
            };
        fx.elapsed = if let Still::Shot(t) = *still {
            duration * t
        } else {
            fx.elapsed + time.delta_secs()
        };
        if fx.game != st.game_id || fx.elapsed > duration {
            return false;
        }
        fx.draw(&mut lines, &mut glow);
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_wingtips_and_impact_use_the_hull_mesh() {
        let mesh = Mesh::from(Cuboid::new(10., 2., 4.));
        let data = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let pose = Transform::from_xyz(0., 1., -2.).with_scale(Vec3::splat(2.));
        let hull = Hull::measure(Handle::<Mesh>::default().id(), data, &pose).unwrap();
        assert_eq!(hull.center, pose.translation);
        assert_eq!(hull.tips[0].x, -10.);
        assert_eq!(hull.tips[1].x, 10.);
        assert!(hull.tips.iter().all(|tip| tip.z == 2.));
        let contact = hull.surface(&mesh, Vec3::NEG_Z).unwrap();
        assert_eq!(contact.z, -6.);
        for &vertex in data {
            assert!(
                pose.transform_point(Vec3::from_array(vertex))
                    .distance(hull.center)
                    <= hull.radius + 0.001
            );
        }
    }

    #[test]
    fn lateral_roll_and_reverse_pitch_follow_the_displacement() {
        let start = Pose::default();
        let right = bank(&[start, Pose::new(80_000, 0, 0)], 0.3);
        let left = bank(&[start, Pose::new(-80_000, 0, 0)], 0.3);
        assert!((right * Vec3::X).y < 0.);
        assert!((left * Vec3::X).y > 0.);
        let forward = bank(&[start, Pose::new(0, 80_000, 0)], 0.3);
        let reverse = bank(&[start, Pose::new(0, -80_000, 0)], 0.3);
        assert!((forward * Vec3::NEG_Z).y > 0.);
        assert!((reverse * Vec3::NEG_Z).y < 0.);
    }

    #[test]
    fn hull_banks_into_the_turn_and_stops_level() {
        let path = [Pose::new(0, 0, 350_000), Pose::new(0, 120_000, 35_000)];
        assert_eq!(bank(&path, 0.), Quat::IDENTITY);
        assert_eq!(bank(&path, 1.), Quat::IDENTITY);
        assert!((bank(&path, 0.5) * Vec3::X).y < 0.);
        assert!((bank(&[path[1], path[0]], 0.5) * Vec3::X).y > 0.);
    }

    #[test]
    fn misses_avoid_even_the_large_target_and_hits_reach_it() {
        let mut fx = Salvo {
            game: GameId::default(),
            start: Vec3::ZERO,
            target: Vec3::new(0., 0., -95.),
            radius: 57.,
            contact: Vec3::new(0., 0., -72.),
            green: false,
            hit: false,
            shield: true,
            hull: false,
            critical: false,
            elapsed: 0.,
        };
        for side in [-1., 1.] {
            let (start, end) = fx.beam(side, false);
            let distance = (fx.target - start)
                .cross((end - start).normalize())
                .length();
            assert!(distance > fx.radius);
            assert!(end.z < fx.target.z);
            fx.hit = true;
            assert!(fx.beam(side, false).1.distance(fx.target) < fx.radius);
            assert!((fx.beam(side, true).1.distance(fx.target) - fx.radius).abs() < 0.001);
            fx.hit = false;
        }
    }
}
