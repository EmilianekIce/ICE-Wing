//! Ostatnie chwile figurki po faktycznym zdjęciu ze stołu. Zostaje
//! wyłącznie drzewo renderowania, bez komponentu Ship.
mod fracture;

use super::{
    Game, Glow, Hull, HullPivot, Recoil, SelectRing, Still, TAU,
    field::{LightLayer, LightMesh},
};
use crate::table::{OrbitCamera, TableClock};
use bevy::prelude::*;
use icewing_core::{geometry::ObjectId, state::GameId};

pub(super) const LIFETIME: f32 = 1.68;
const BURST: f32 = 0.22;

#[derive(Component)]
pub(in crate::table) struct Wreck {
    id: ObjectId,
    game: GameId,
    delay: f32,
    age: f32,
    rate: f32,
    chassis: String,
    played: bool,
    mount: Option<Transform>,
    pieces: Vec<Piece>,
    broken: bool,
}

impl Wreck {
    pub(in crate::table) fn new(
        id: ObjectId,
        game: GameId,
        base: f32,
        chassis: &str,
        delay: f32,
    ) -> Self {
        let rate = if base > 70. {
            0.80
        } else if base > 50. {
            0.91
        } else {
            1.
        };
        Self {
            id,
            game,
            delay,
            age: -delay,
            rate,
            played: false,
            chassis: chassis.to_owned(),
            mount: None,
            pieces: vec![],
            broken: false,
        }
    }

    fn advance(&mut self, still: Still, delta: f32) {
        self.age = if let Still::Destroy(t) = still {
            t * (self.delay + LIFETIME) - self.delay
        } else {
            self.age + delta
        };
    }

    fn tip(&self, center: Vec3) -> Transform {
        let mut pose = self.mount.unwrap_or_default();
        let phase = (self.age * self.rate / BURST).clamp(0., 1.);
        let sign = if self.id.is_multiple_of(2) { 1. } else { -1. };
        let rot = Quat::from_euler(
            EulerRot::XYZ,
            -0.13 * phase,
            sign * 0.19 * phase,
            sign * 0.48 * phase * phase,
        );
        let pivot = pose.transform_point(center);
        pose.rotation = rot * pose.rotation;
        pose.translation = pivot - pose.rotation * center + Vec3::new(1.7 * sign, 1.8, 3.8) * phase;
        pose
    }
}

struct Piece {
    entity: Entity,
    pivot: Vec3,
    start: Transform,
    velocity: Vec3,
    axis: Vec3,
    spin: f32,
    life: f32,
}

impl Piece {
    /// Obrót wokół środka fragmentu, z prędkością odziedziczoną
    /// po kadłubie i składową od środka eksplozji.
    fn pose(&self, t: f32, floor: f32) -> Transform {
        let p = (t / self.life).clamp(0., 1.);
        let mut at = self.start.transform_point(self.pivot)
            + self.velocity * ((1. - (-1.65 * t).exp()) / 1.65)
            - Vec3::Y * 8. * t * t;
        at.y = at.y.max(floor);
        let rotation = Quat::from_axis_angle(self.axis, t * self.spin) * self.start.rotation;
        let scale = self.start.scale * (1. - ((p - 0.27) / 0.73).clamp(0., 1.).powi(2)).max(0.0001);
        Transform {
            translation: at - rotation * (self.pivot * scale),
            rotation,
            scale,
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(in crate::table) fn animate(
    mut commands: Commands,
    mut game: ResMut<Game>,
    time: Res<Time>,
    clock: TableClock,
    still: Res<Still>,
    recoil: Res<Recoil>,
    mut wrecks: Query<(Entity, &Transform, &Children, Option<&Hull>, &mut Wreck)>,
    pivots: Query<(&Transform, &Children), With<HullPivot>>,
    models: Query<
        (&Mesh3d, &MeshMaterial3d<StandardMaterial>, &Transform),
        With<crate::scene::HullGloss>,
    >,
    camera: Query<&Transform, With<OrbitCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut layer: Local<LightLayer>,
    mut lines: Gizmos<SelectRing>,
    mut glow: Gizmos<Glow>,
) {
    if wrecks.is_empty() {
        layer.clear(&mut commands);
        return;
    }
    let mut light = LightMesh::facing(camera.iter().next().map_or(Quat::IDENTITY, |x| x.rotation));
    for (entity, root, children, hull, mut wreck) in &mut wrecks {
        // Cofnięcie, ponowne wczytanie i skok w powtórce kończą animację.
        if game
            .state()
            .is_none_or(|s| s.game_id != wreck.game || s.ships.contains_key(&wreck.id))
            || clock.cut.as_ref().is_some_and(|cut| cut.0)
        {
            commands.entity(entity).despawn();
            continue;
        }
        let visible = clock.ui.enabled && (!clock.instant() || matches!(*still, Still::Destroy(_)));
        if !wreck.is_added() || matches!(*still, Still::Destroy(_)) {
            wreck.advance(*still, time.delta_secs());
        }
        if !wreck.played && (!visible || wreck.age >= 0.) && clock.cut.is_none() && !clock.ui.frozen
        {
            game.sounds
                .push(crate::sound::destruction(wreck.rate, (-wreck.age).max(0.)));
            wreck.played = true;
        }
        if !visible || wreck.age >= LIFETIME {
            commands.entity(entity).despawn();
            continue;
        }
        let Some((pivot, (pose, bodies))) = children
            .iter()
            .find_map(|e| pivots.get(e).ok().map(|p| (e, p)))
        else {
            commands.entity(entity).despawn();
            continue;
        };
        let (center, radius) = hull.map_or((Vec3::ZERO, 20.), |h| (h.center, h.radius));
        let size = (radius / 22.).clamp(0.66, 1.75);
        wreck.mount.get_or_insert(*pose);
        let mut tilted = wreck.tip(center);
        let t = wreck.age - BURST / wreck.rate;
        if t < 0. {
            tilted.translation += recoil.get(entity);
            commands.entity(pivot).insert(tilted);
            let p = (wreck.age * wreck.rate / BURST).clamp(0., 1.);
            let world = root.mul_transform(tilted);
            if let Some(h) = hull {
                super::engines::exhaust(
                    &mut light,
                    &wreck.chassis,
                    h,
                    world,
                    None,
                    wreck.age,
                    1. - p,
                );
            }
            if wreck.age >= 0. {
                let tips = hull.map_or([center; 2], |h| h.tips);
                for (i, pos) in [tips[0], center, tips[1]].into_iter().enumerate() {
                    let u = (p - 0.275 * i as f32) * 1.6;
                    if u >= 0. {
                        let point = world.transform_point(pos);
                        light.flare(
                            point,
                            19. * size,
                            Color::linear_rgb(4., 0.35, 0.06),
                            1.1 * (1. - u).max(0.),
                        );
                        light.flare(point, 7. * size, Color::WHITE, 1.35 * (1. - u).max(0.));
                    }
                }
            }
            continue;
        }
        let origin = tilted.transform_point(center);
        if !wreck.broken {
            wreck.broken = true;
            // Ukryte razem z podpórką i nadrukiem. Odłamki są nowymi
            // dziećmi tego samego korzenia, więc znikną razem z efektem.
            for child in children.iter() {
                commands.entity(child).insert(Visibility::Hidden);
            }
            if let Some((body, mat, local)) = bodies.iter().find_map(|e| models.get(e).ok())
                && let (Some(mesh), Some(material)) = (meshes.get(&body.0), materials.get(&mat.0))
            {
                let fragments = fracture::split(mesh);
                let mut burned = material.clone();
                burned.cull_mode = None;
                burned.double_sided = true;
                burned.emissive = LinearRgba::rgb(0.19, 0.043, 0.005);
                let material = materials.add(burned);
                let start = tilted.mul_transform(*local);
                for (i, (part, pivot)) in fragments.into_iter().enumerate() {
                    let a = i as f32 * 2.4 + 0.37 * wreck.id as f32;
                    let jitter = vec3(a.cos(), (a * 1.7).sin() * 0.72 + 0.24, a.sin());
                    let radial = (start.transform_point(pivot) - origin).normalize_or_zero();
                    let dir = (radial + jitter * 0.49).normalize_or_zero();
                    let entity = commands
                        .spawn((
                            Mesh3d(meshes.add(part)),
                            MeshMaterial3d(material.clone()),
                            ChildOf(entity),
                            Pickable::IGNORE,
                        ))
                        .id();
                    wreck.pieces.push(Piece {
                        entity,
                        pivot,
                        start,
                        velocity: dir * (64. + (i * 17 % 61) as f32) * size + Vec3::Z * 11.,
                        axis: vec3(a.sin(), a.cos(), 0.55).normalize(),
                        spin: 3.3 + ((i * 7) % 17) as f32 * 0.45,
                        life: 0.71 + (i * 11 % 19) as f32 * 0.027,
                    });
                }
            }
        }
        for piece in &wreck.pieces {
            if t >= piece.life {
                commands.entity(piece.entity).insert(Visibility::Hidden);
            } else {
                let pose = piece.pose(t, 3. - root.translation.y);
                commands.entity(piece.entity).insert(pose);
                let hot = root.transform_point(pose.transform_point(piece.pivot));
                light.flare(
                    hot,
                    7.2 * size,
                    Color::linear_rgb(3.9, 0.64, 0.06),
                    (1. - t / piece.life).powi(2),
                );
            }
        }
        fireball(
            root.transform_point(origin),
            t,
            size,
            wreck.id,
            &mut light,
            &mut lines,
            &mut glow,
        );
    }
    layer.update(light, &mut commands, &mut meshes, &mut materials);
}

/// Czoło wybuchu, kolejne zapłony i rozżarzone drobiny w przestrzeni stołu.
fn fireball(
    center: Vec3,
    t: f32,
    size: f32,
    seed: ObjectId,
    light: &mut LightMesh,
    lines: &mut Gizmos<SelectRing>,
    glow: &mut Gizmos<Glow>,
) {
    let core = Color::linear_rgb(4.0, 2.4, 0.84);
    let gold = Color::linear_rgb(4., 1.02, 0.1);
    let red = Color::linear_rgb(3.2, 0.155, 0.014);
    let phase = seed as f32 * 0.417;
    let flash = (1. - t / 0.32).max(0.).powi(3);
    light.flare(center, 70. * size, gold, 1.18 * flash);
    light.flare(center, 32. * size, core, 1.8 * flash);
    if t < 0.6 {
        let p = t / 0.6;
        let alpha = (1. - p).powi(2);
        let edge = size * (9. + 68. * (1. - (1. - p).powi(3)));
        let axis = vec3(0., 0.19, 1.).normalize();
        let wave = (0..=80).map(|i| {
            let a = TAU * i as f32 / 80.;
            center + edge * (Vec3::X * a.cos() + axis * a.sin())
        });
        lines.linestrip(wave.clone(), core.with_alpha(alpha));
        glow.linestrip(wave, gold.with_alpha(alpha * 0.68));
    }
    for i in 0..22 {
        let a = i as f32 * 2.4 + phase;
        let u = (t - 0.017 * i as f32) / (0.52 + 0.12 * a.cos());
        if !(0. ..1.).contains(&u) {
            continue;
        }
        let dir = vec3(a.cos(), (1.7 * a).sin() * 0.72 + 0.25, a.sin());
        let pos = center + dir * size * (3. + (8. + (i % 5) as f32 * 2.6) * u.sqrt());
        let power = (1. - u).powi(2);
        light.flare(pos, (17. + 11. * u) * size, red, 0.86 * power);
        light.flare(pos, (9. + 6. * u) * size, gold, 0.82 * power * power);
        light.flare(pos, 6. * size, core, 0.56 * power.powi(3));
    }
    for i in 0..58 {
        let a = phase + 2.4 * i as f32;
        let life = 0.48 + (i * 29 % 53) as f32 * 0.017;
        let u = t / life;
        if u >= 1. {
            continue;
        }
        let v = vec3(a.cos(), 0.58 * (a * 1.41).sin() + 0.16, a.sin())
            * size
            * (23. + (i * 23 % 59) as f32);
        let point = |s: f32| {
            let mut p = center + v * (1. - (-2.78 * s).exp()) - Vec3::Y * 8. * s * s;
            p.y = p.y.max(1.);
            p
        };
        let head = point(u);
        let tail = point((u - 0.09).max(0.));
        let alpha = 1. - u;
        glow.line_gradient(
            tail,
            head,
            red.with_alpha(0.),
            gold.with_alpha(alpha * alpha * 0.42),
        );
        lines.line_gradient(
            tail,
            head,
            red.with_alpha(0.),
            core.with_alpha(alpha * alpha),
        );
        if i % 3 == 0 {
            light.fragment(
                head,
                Quat::from_euler(EulerRot::XYZ, a, 14. * u, a + 17. * u),
                1.25 * size,
                alpha,
            );
            light.flare(head, 4.2 * size, gold, alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waits_for_last_contact_then_rolls_around_the_model_center() {
        let mut wreck = Wreck::new(1, GameId::default(), 40., "t65xwing", 0.75);
        let center = vec3(1., -2., 4.);
        wreck.advance(Still::None, 0.65);
        assert!(wreck.age < 0.);
        assert_eq!(wreck.tip(center), Transform::IDENTITY);
        wreck.advance(Still::None, 0.32);
        assert!(wreck.tip(center).rotation.angle_between(Quat::IDENTITY) > 0.3);
        wreck.advance(Still::Destroy(1.), 0.);
        assert!((wreck.age - LIFETIME).abs() < 0.0001);
    }
    #[test]
    fn fragments_start_in_place_and_spin_around_their_own_pivots() {
        let piece = Piece {
            entity: Entity::PLACEHOLDER,
            start: Transform::from_xyz(0., 50., 0.).with_scale(Vec3::splat(18.)),
            pivot: vec3(1., 0.1, -2.),
            velocity: Vec3::X * 40.,
            axis: Vec3::Y,
            spin: 11.,
            life: 1.,
        };
        assert_eq!(piece.pose(0., 1.), piece.start);
        let center = piece.start.transform_point(piece.pivot);
        let middle = piece.pose(0.26, 1.).transform_point(piece.pivot);
        assert!(middle.x > center.x + 6. && (middle.z - center.z).abs() < 0.01);
        assert!(piece.pose(1., 1.).scale.length() < 0.005);
    }
}
