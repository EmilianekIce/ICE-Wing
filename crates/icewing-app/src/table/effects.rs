//! Efekty korzystają z potwierdzonego ruchu i wyniku ataku, bez obliczania
//! możliwych celów ani przewidywania wyniku rzutu.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use icewing_core::geometry::{FULL_TURN, Pose};
use icewing_core::state::GameId;

use super::{
    BASE_HEIGHT, SELECT_COLOR, SelectRing, Selection, Ship, ShipAnim, ShipHit, Still,
    landing::Landings, move_ease, pose_transform, sample_pose,
};
use crate::game::{Flight, Game, Impact, Shot};
mod damage;
pub(super) mod destruction;
mod engines;
pub(super) mod gunnery;
mod impact;
use crate::measure::Measure;
use crate::pack::Pack;
use crate::ui2::anim::UiClock;

#[derive(Component)]
pub(super) struct HullPivot;

/// Punkty zapisane przez generator modeli w milimetrach lokalnych. Starsza
/// paczka lub samodzielnie dołączona siatka nadal korzysta z pomiaru kadłuba.
#[derive(Component, serde::Deserialize)]
pub(super) struct Rig {
    vertices: usize,
    engines: Vec<Nozzle>,
    guns: Vec<[f32; 3]>,
    aft: Vec<[f32; 3]>,
}

#[derive(serde::Deserialize)]
struct Nozzle {
    position: [f32; 3],
    radius: f32,
    rgb: [u8; 3],
}

impl Rig {
    pub(super) fn load(pack: &Pack, model: &str) -> Option<Self> {
        let path = pack.dir.as_ref()?.join(model).with_file_name("mounts.json");
        const MAX_BYTES: usize = 16_384;
        #[cfg(not(target_arch = "wasm32"))]
        if path.metadata().ok()?.len() > MAX_BYTES as u64 {
            return None;
        }
        let bytes = crate::media::read_file(path).ok()?;
        if bytes.len() > MAX_BYTES {
            return None;
        }
        serde_json::from_slice(&bytes).ok()
    }

    fn apply(&self, hull: &mut Hull, count: usize) -> bool {
        let anchors = self
            .engines
            .iter()
            .map(|e| &e.position)
            .chain(&self.guns)
            .chain(&self.aft);
        if count != self.vertices
            || !(1..=12).contains(&self.engines.len())
            || self.guns.len() + self.aft.len() > 24
            || self.engines.iter().any(|e| !(0.1..=6.).contains(&e.radius))
            || !anchors.flatten().all(|v| v.abs() < 150.)
        {
            return false;
        }
        let point = |p: &[f32; 3]| hull.pose.transform_point(Vec3::from_array(*p) / 17.2945);
        hull.motors = self.engines.iter().map(|e| point(&e.position)).collect();
        hull.nozzles = self
            .engines
            .iter()
            .map(|e| {
                let rgb = Vec3::from_array(e.rgb.map(f32::from)) / 255.;
                let light = rgb * rgb * 2.95;
                (e.radius, Color::linear_rgb(light.x, light.y, light.z))
            })
            .collect();
        hull.ports = self.guns.iter().map(point).collect();
        hull.aft = self.aft.iter().map(point).collect();
        true
    }
}

/// Punkty w milimetrach układu kadłuba. Siatki konfiguracji mają własne
/// wymiary, a rozpiętość skrzydeł bywa większa niż bok podstawki.
#[derive(Component)]
pub(super) struct Hull {
    mesh: AssetId<Mesh>,
    pose: Transform,
    center: Vec3,
    radius: f32,
    tips: [Vec3; 2],
    motors: Vec<Vec3>,
    nozzles: Vec<(f32, Color)>,
    mounts: &'static [gunnery::Mount],
    ports: Vec<Vec3>,
    aft: Vec<Vec3>,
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
            motors: Vec::new(),
            nozzles: Vec::new(),
            mounts: &[],
            ports: Vec::new(),
            aft: Vec::new(),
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
    models: Query<(Entity, &Mesh3d, &Transform, &ChildOf), With<crate::scene::HullGloss>>,
    pivots: Query<&ChildOf, With<HullPivot>>,
    profiles: Query<(&Ship, Option<&Hull>)>,
    moving_parts: Query<(), Changed<super::configuration::Variant>>,
    rigs: Query<&Rig>,
) {
    for (entity, model, pose, parent) in &models {
        let Ok(pivot) = pivots.get(parent.parent()) else {
            continue;
        };
        let ship = pivot.parent();
        let Ok((spec, profile)) = profiles.get(ship) else {
            continue;
        };
        if profile.is_some_and(|h| h.mesh == model.0.id()) && !moving_parts.contains(entity) {
            continue;
        }
        if let Some(mesh) = meshes.get(&model.0)
            && let Some(data) = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .and_then(|v| v.as_float3())
            && let Some(mut hull) = Hull::measure(model.0.id(), data, pose)
        {
            let key = spec.ship.as_deref().unwrap_or_default();
            if pose.scale.x > 1. {
                hull.mounts = gunnery::verified(key, mesh);
            }
            if !(pose.scale.x > 1.
                && rigs
                    .get(entity)
                    .is_ok_and(|rig| rig.apply(&mut hull, data.len())))
            {
                hull.motors = engines::sockets(key, data, pose, hull.center);
                if pose.scale.x > 1. {
                    hull.ports = gunnery::muzzle_points(key, data, *pose, hull.center);
                }
            }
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

/// Lokalny ruch względem środka siatki. Podstawka obraca się tylko
/// w płaszczyźnie maty, nawet gdy kadłub przelatuje do góry dnem.
fn aerobatics(anim: &ShipAnim, t: f32, radius: f32) -> (Quat, f32) {
    if anim.current.undo || t <= 0. || t >= 1. {
        return (Quat::IDENTITY, 0.);
    }
    let arc = (PI * t).sin().powi(2);
    let path = &anim.current.samples;
    match anim.current.flight {
        Flight::Roll(side) => {
            let sign = if side == icewing_core::geometry::Direction::Right {
                -1.
            } else {
                1.
            };
            let roll = sign * TAU * move_ease((t - 0.055) / 0.89);
            let pitch = 0.12 * (TAU * t).sin() * arc.sqrt();
            (
                Quat::from_rotation_x(pitch) * Quat::from_rotation_z(roll),
                (radius * 0.52).clamp(11., 30.) * arc,
            )
        }
        Flight::Flip => {
            // Immelmann: wzlot, półpętla, półbeczka. Niwelujemy obrót
            // płaskiego szablonu, by nos leciał w pionowej płaszczyźnie.
            let start = pose_transform(path[0]).rotation;
            let root = pose_transform(sample_pose(path, anim.distance(t))).rotation;
            let pitch = PI * move_ease((t - 0.19) / 0.59);
            let level = PI * move_ease((t - 0.55) / 0.45);
            (
                root.inverse()
                    * start
                    * Quat::from_rotation_x(pitch)
                    * Quat::from_rotation_z(level),
                (radius * 0.93).clamp(19., 42.) * arc,
            )
        }
        style => {
            let boost = matches!(style, Flight::Boost | Flight::Slam);
            let pitch = if boost {
                0.145 * (TAU * t).sin() * arc.sqrt()
            } else {
                0.
            };
            (
                bank(path, t) * Quat::from_rotation_x(pitch),
                if boost { 8. * arc } else { 4.5 * arc },
            )
        }
    }
}

fn pivot_at(anim: &ShipAnim, t: f32, center: Vec3, radius: f32, mount: Vec3) -> Transform {
    let (rotation, climb) = aerobatics(anim, t, radius);
    Transform::from_translation(mount + Vec3::Y * climb + center - rotation * center)
        .with_rotation(rotation)
}

/// Drobne korekty ciągu podczas zawisu. Wolniejszy dryf i krótszy
/// cykl podtrzymania mają inne okresy i fazy dla każdego kadłuba.
fn hover_pose(now: f32, phase: f32, base_mm: f32, center: Vec3, strength: f32) -> Transform {
    let light = (40. / base_mm.max(40.)).sqrt();
    let t = now * light * (1. + 0.13 * (phase * 2.7).cos());
    let drift = 0.89 * t + phase;
    let lift = 1.65 * t + phase * 1.83 + 0.27 * drift.sin();
    let sway = 1.23 * t + phase * 0.7;
    let amount = light * strength;
    let shift = vec3(
        1.52 * drift.sin() + 0.31 * (1.77 * sway).sin(),
        3.34 * lift.sin() + 0.77 * (0.72 * t + phase).cos(),
        1.26 * (sway * 0.82).cos(),
    ) * amount;
    let rotation = Quat::from_euler(
        EulerRot::YXZ,
        0.035 * (drift * 0.73).sin() * amount,
        (0.047 * (lift + 0.61).cos() + 0.017 * sway.sin()) * amount,
        (0.081 * drift.sin() + 0.029 * (1.52 * sway).cos()) * amount,
    );
    Transform::from_translation(shift + center - rotation * center).with_rotation(rotation)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn bank_hulls(
    ships: Query<(&Ship, &Transform, Option<&ShipAnim>, Option<&Hull>), Without<HullPivot>>,
    mut hulls: Query<(&ChildOf, &mut Transform), With<HullPivot>>,
    camera: Query<&Transform, (With<super::OrbitCamera>, Without<HullPivot>)>,
    recoil: Res<Recoil>,
    clock: super::TableClock,
    landings: Res<Landings>,
    still: Res<Still>,
    pack: Res<Pack>,
    time: Res<Time>,
    mut glow: Gizmos<Glow>,
    mut lines: Gizmos<SelectRing>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut light: Local<field::LightLayer>,
) {
    let mut plumes = light.begin(camera.iter().next().map_or(Quat::IDENTITY, |t| t.rotation));
    let height = Vec3::Y * pack.ship_height_mm;
    let hover_time = match *still {
        Still::Idle(t) if clock.ui.enabled => Some(6. * t),
        _ if !clock.instant() => Some(time.elapsed_secs()),
        _ => None,
    };
    let now = hover_time.unwrap_or(0.);
    let mut impacts = impact::Impacts::default();
    if clock.ui.enabled {
        for (ship, _, anim, hull) in &ships {
            if let Some(a) = anim.filter(|a| !a.current.contacts.is_empty() && !a.current.undo) {
                let droid = ship.strut_chassis();
                impacts.add(
                    a,
                    height.y,
                    hull.map_or(20., |h| h.radius),
                    droid,
                    &mut plumes,
                );
            }
        }
    }
    for (parent, mut pose) in &mut hulls {
        let entity = parent.parent();
        let Ok((ship, root, anim, hull)) = ships.get(entity) else {
            continue;
        };
        let seated = ship.game.map_or(0., |id| landings.amount(id));
        let kick = recoil.get(entity) * (1. - 0.77 * seated);
        let phase = (ship.game.unwrap_or(entity.index().index()) % 67) as f32 * 2.4;
        let (center, radius) = hull.map_or((Vec3::ZERO, 20.), |h| (h.center, h.radius));
        let mut next = if let Some(a) = anim {
            pivot_at(a, a.progress(), center, radius, height)
        } else {
            Transform::from_translation(height)
        };
        if let Some(seconds) = hover_time {
            // Zanik dryfu w locie i pełna ciągłość na obu końcach ruchu.
            // Podpory osobno sprowadzają figurkę do stałej pozy na skale.
            let weight = anim.map_or(1., |a| (PI * a.progress()).cos().powi(4));
            next = next.mul_transform(hover_pose(seconds, phase, ship.base_mm, center, weight));
        }
        if let Some(id) = ship.game {
            impacts.adjust(id, root.rotation, &mut next);
        }
        if seated > 0.
            && let Some(id) = ship.game
        {
            let mount = landings.mount(id, pack.ship_height_mm);
            next.translation = mount.translation + (next.translation - height) * (1. - seated);
            next.rotation = mount.rotation * Quat::IDENTITY.slerp(next.rotation, 1. - seated);
        }
        next.translation += kick;
        next.rotation *=
            Quat::from_rotation_z(-0.02 * kick.x) * Quat::from_rotation_x(0.02 * kick.z);
        pose.set_if_neq(next);
        if clock.ui.enabled
            && let Some(h) = hull
        {
            let flight = anim.filter(|a| !a.current.undo && seated < 0.5);
            if let Some(a) = flight {
                wake(a, h, height, &mut lines, &mut glow);
            }
            engines::exhaust(
                &mut plumes,
                ship.ship.as_deref().unwrap_or_default(),
                h,
                root.mul_transform(next),
                flight,
                now + phase,
                1. - seated,
            );
        }
    }
    light.update(plumes, &mut commands, &mut meshes, &mut materials);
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
        let root = pose_transform(sample_pose(path, anim.distance(t)));
        let local = pivot_at(anim, t, hull.center, hull.radius, pivot);
        hull.tips
            .map(|point| root.transform_point(local.transform_point(point)))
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

pub(super) mod field;
mod weapons;

use weapons::{Projectile, Weapon};

/// Przesunięcie tylko dla kadłuba. Kierunek w lokalnych osiach statku,
/// nigdy w transformacji podstawki ani w pozycji używanej do pomiarów.
#[derive(Resource, Default)]
pub(super) struct Recoil(Vec<(Entity, Vec3)>, Vec<gunnery::Aim>);

impl Recoil {
    pub(super) fn get(&self, ship: Entity) -> Vec3 {
        self.0
            .iter()
            .filter_map(|(id, shift)| (*id == ship).then_some(*shift))
            .sum::<Vec3>()
            .clamp_length_max(4.5)
    }
}

/// Odgłos kontaktu i rozbłysk trafienia mają ten sam czas dolotu.
pub(crate) fn shot_audio(
    shot: &crate::game::Shot,
    chassis: &str,
    distance_mm: f32,
) -> (bool, f32, Vec<f32>) {
    let profile = Weapon::from_xws(&shot.weapon);
    (
        profile.ordnance(),
        profile.travel(distance_mm),
        profile.launches(chassis, shot.turret),
    )
}

/// Pozostawiamy wizualny model na stole do końca wymiany ognia.
/// Pozycja, dostępność akcji i punktacja nadal wynikają tylko ze stanu gry.
#[derive(Resource, Default)]
pub(super) struct Volleys {
    live: Vec<Salvo>,
    capture: bool,
}

impl Volleys {
    pub(super) fn delay(&self, entity: Entity) -> f32 {
        self.live
            .iter()
            .map(|fx| {
                if self.capture && fx.recoil.is_some_and(|(id, _)| id == entity) {
                    fx.contact_time()
                } else {
                    fx.remaining(entity)
                }
            })
            .fold(0., f32::max)
    }
}

pub(super) struct Salvo {
    game: GameId,
    launches: Vec<f32>,
    // Wylot blokujemy w chwili wystrzału. Po starcie smuga nie może
    // zmieniać początku, nawet jeśli statek przechyla się lub znika.
    origins: Vec<Vec3>,
    attacker: Option<Entity>,
    aim: Option<gunnery::Aim>,
    start: Vec3,
    target: Vec3,
    radius: f32,
    contact: Vec3,
    recoil: Option<(Entity, Vec3)>,
    weapon: Weapon,
    green: bool,
    hit: bool,
    shield: Impact,
    hull: Impact,
    elapsed: f32,
}

impl Salvo {
    fn travel(&self) -> f32 {
        self.weapon.travel(self.start.distance(self.target))
    }

    fn duration(&self) -> f32 {
        let last = *self.launches.last().unwrap();
        let mut tail = last + if self.hit { 0.53 } else { 0.26 };
        if self.hit && self.shield == Impact::Crit {
            tail = tail.max(self.launches[0] + damage::OVERLOAD);
        }
        if self.hit && self.hull == Impact::Crit {
            tail = last + self.penetration() + damage::RUPTURE;
        }
        self.travel() + tail
    }

    fn contact_time(&self) -> f32 {
        self.launches.last().unwrap() + self.travel() + self.penetration()
    }

    fn remaining(&self, entity: Entity) -> f32 {
        let until = if self.hit && self.recoil.is_some_and(|(id, _)| id == entity) {
            self.contact_time()
        } else if self.attacker == Some(entity) {
            *self.launches.last().unwrap()
        } else {
            0.
        };
        (until - self.elapsed).max(0.)
    }

    fn penetration(&self) -> f32 {
        if self.shield.present() && self.hull.present() && self.launches.len() == 1 {
            Shot::PENETRATION
        } else {
            0.
        }
    }

    fn kick(&self) -> f32 {
        if !self.hit {
            return 0.;
        }
        let pulses = self.launches.len();
        let amplitude = if self.weapon.ordnance() { 5.2 } else { 2.85 };
        self.launches
            .iter()
            .enumerate()
            .map(|(i, launch)| {
                let since = self.elapsed - self.travel() - launch;
                let surface = self.shield.present() && (i == 0 || !self.hull.present());
                let response = |age: f32, duration: f32| {
                    let p = (age / duration).clamp(0., 1.);
                    (p * TAU).sin() * (1. - p).powi(2)
                };
                let mut recoil = response(since, 0.53) * if surface { 0.72 } else { 1. };
                if i == 0 && self.shield == Impact::Crit {
                    recoil += 0.67 * response(since, 0.49);
                }
                if i + 1 == pulses && self.hull == Impact::Crit {
                    recoil += 1.36 * response(since - self.penetration(), 0.67);
                }
                recoil
            })
            .sum::<f32>()
            * amplitude
            / (pulses as f32).sqrt()
    }

    fn muzzle(&self, n: usize, source: Option<(Vec3, Option<(&Hull, Quat)>)>) -> Vec3 {
        let (center, profile) = source.unwrap_or((self.start, None));
        let forward = (self.target - center).normalize_or_zero();
        if let Some((h, rot)) = profile {
            let world = |p: Vec3| center + rot * (p - h.center);
            if let Some(aim) = self.aim {
                if let Some(&m) = h.mounts.get(aim.index) {
                    return world(gunnery::origin(m, aim.heading, n, h.pose));
                }
                // Nierozpoznana siatka. Zostawiamy oryginalny model
                // i pokazujemy ogień od strony celu nad kadłubem.
                return center + rot * Vec3::Y * (0.39 * h.radius) + forward * 5.;
            }
            let ports = if (rot * Vec3::NEG_Z).dot(forward) > 0. {
                &h.ports
            } else {
                &h.aft
            };
            if !self.weapon.ordnance() && !ports.is_empty() {
                return world(ports[n % ports.len()]);
            }
        }
        let side = if n.is_multiple_of(2) { -1. } else { 1. };
        let spread = if self.weapon.ordnance() { 2. } else { 5. };
        center + forward.cross(Vec3::Y).normalize_or_zero() * spread * side + forward * 7.
    }

    /// Tor pudła styczny do umownej sfery wokół celu. Nie skracamy
    /// lotu wzdłuż stycznej, nawet gdy kadłub zasłania pół stołu.
    fn beam(&self, n: usize, side: f32, shield: bool) -> (Vec3, Vec3) {
        let origin = self.origins.get(n).copied().unwrap_or(self.start);
        let delta = self.target - origin;
        let forward = delta.normalize_or_zero();
        let lateral = forward.cross(Vec3::Y).normalize_or_zero() * side;
        let end = if self.hit && shield {
            let offset = self.radius.min(22.) * (0.13 + 0.065 * (n / 2) as f32);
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

    fn draw(
        &self,
        lines: &mut Gizmos<SelectRing>,
        glow: &mut Gizmos<Glow>,
        light: &mut field::LightMesh,
    ) {
        let direction = (self.target - self.start).normalize_or_zero();
        let right = direction.cross(Vec3::Y).normalize_or_zero();
        let travel = self.travel();
        let color = self.weapon.color(self.green);
        let pulses = self.launches.len();
        for n in 0..pulses {
            let t = (self.elapsed - self.launches[n]) / travel;
            if t < 0. {
                continue;
            }
            let side = if n.is_multiple_of(2) { -1. } else { 1. };
            let shield = self.shield.present() && (!self.hull.present() || n == 0);
            let (start, end) = self.beam(n, side, shield);
            if t < 0.26 {
                let center = start + (end - start).normalize_or_zero() * 0.65;
                let alpha = (1. - t / 0.26).powi(2);
                light.flare(center, 8.6, color, 1.24 * alpha);
                light.flare(center, 3.8, Color::WHITE, alpha);
                for axis in [right, -right, Vec3::Y, Vec3::NEG_Y] {
                    glow.line_gradient(
                        center,
                        center + axis * (4. + t * 32.),
                        color.with_alpha(alpha),
                        color.with_alpha(0.),
                    );
                }
            }
            Projectile {
                weapon: self.weapon,
                start,
                end,
                side,
                hit: self.hit,
                color,
            }
            .draw(t, lines, glow, light);
            if !self.hit || t < 1. {
                continue;
            }

            let age = (t - 1.) * travel;
            if shield {
                let normal = (end - self.target).normalize_or_zero();
                if self.shield == Impact::Crit && n == 0 {
                    self.overload(normal, age, lines, glow, light);
                }
                let p = age / 0.41;
                if p < 1. {
                    light.flare(
                        end,
                        11. + 13. * p,
                        Color::linear_rgb(0.32, 1.7, 3.8),
                        (1. - p).powi(4),
                    );
                    // Jedno pole na salwę; każda kolejna wiązka wzbudza osobną falę.
                    if n == 0 {
                        light.shield(self.target, self.radius, normal, p);
                    }
                    self.deflect(normal, p, color, lines, glow);
                }
                // Jeden pocisk może jednocześnie przebić osłonę i trafić w kadłub.
                if !self.hull.present() || pulses > 1 {
                    continue;
                }
                if age < Shot::PENETRATION {
                    glow.line_gradient(
                        end,
                        end.lerp(self.contact, age / Shot::PENETRATION),
                        color.with_alpha(0.12),
                        color,
                    );
                    continue;
                }
            }
            let age = age - self.penetration();
            if self.hull == Impact::Crit && n == pulses - 1 {
                self.rupture(age, lines, glow, light);
                continue;
            }
            let p = age / 0.36;
            if p >= 1. {
                continue;
            }
            let flash = if !self.hull.present() {
                Color::linear_rgb(1.7, 0.65, 3.2)
            } else if self.weapon.ordnance() || self.weapon == Weapon::IonCannon {
                color
            } else {
                Color::linear_rgb(4., 1.32, 0.24)
            };
            let alpha = (1. - p).powi(2);
            light.flare(self.contact, 15., flash, alpha);
            if self.weapon.ordnance() {
                let radius = 3. + 19. * p.sqrt();
                let wave = (0..=48).map(|i| {
                    let a = TAU * i as f32 / 48.;
                    self.contact + radius * (Vec3::X * a.cos() + Vec3::Z * a.sin())
                });
                glow.linestrip(wave, flash.with_alpha(alpha * 0.6));
            }
            // Odłamki o różnych prędkościach i krótkich, gasnących smugach.
            for i in 0..9 {
                let a = 2.4 * i as f32 + 0.83 * n as f32;
                let spark = right * a.cos() + Vec3::Y * a.sin()
                    - direction * (0.25 + (i % 3) as f32 * 0.35);
                let speed = 18. + (i * 13 % 25) as f32;
                let point = |s: f32| {
                    self.contact + spark * (speed * (1. - (-2.4 * s).exp())) - Vec3::Y * 6. * s * s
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

    /// Czoło fali biegnie od miejsca uderzenia, a odłamki wiązki ślizgają
    /// się po powierzchni pola i odrywają od niego po stycznej.
    fn deflect(
        &self,
        normal: Vec3,
        p: f32,
        color: Color,
        lines: &mut Gizmos<SelectRing>,
        glow: &mut Gizmos<Glow>,
    ) {
        let (x, y) = normal.any_orthonormal_pair();
        let flash = Color::linear_rgb(0.11, 1.4, 3.9);
        let alpha = (1. - p).powi(2);
        let angle = field::wave_angle(p);
        let tangent = |a: f32| x * a.cos() + y * a.sin();
        let ring = (0..=40).map(|i| {
            let radial = tangent(TAU * i as f32 / 40.);
            self.target + self.radius * (normal * angle.cos() + radial * angle.sin())
        });
        glow.linestrip(ring.clone(), flash.with_alpha(alpha * 0.2));
        lines.linestrip(ring, flash.with_alpha(alpha * 0.75));

        for i in 0..6 {
            let lateral = tangent(i as f32 * 2.4 + 0.3);
            let point = |u: f32| {
                let distance = (1.3 + i as f32 * 0.16) * u;
                let a = distance.min(0.54);
                let surface = normal * a.cos() + lateral * a.sin();
                let escape = lateral * a.cos() - normal * a.sin();
                self.target + self.radius * (surface + (distance - a) * escape)
            };
            let fragment = (0..=6).map(|j| {
                let s = j as f32 / 6.;
                let u = (p.sqrt() - 0.18 * (1. - s)).max(0.);
                (point(u), color.with_alpha(s * alpha))
            });
            lines.linestrip_gradient(fragment.clone());
            glow.linestrip_gradient(
                fragment.map(|(point, _)| (point, flash.with_alpha(alpha * 0.24))),
            );
        }
    }
}

/// Przed usunięciem encji zniszczonego statku zapamiętujemy położenie
/// modelu. Animacja nie blokuje kolejnego kroku i nie zmienia stanu gry.
#[allow(clippy::too_many_arguments)]
pub(super) fn salvos(
    mut game: ResMut<Game>,
    ships: Query<(Entity, &Ship, &Transform, Option<&Hull>)>,
    camera: Query<&Transform, With<super::OrbitCamera>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut light: Local<field::LightLayer>,
    mut recoil: ResMut<Recoil>,
    pivots: Query<(&ChildOf, &Transform), With<HullPivot>>,
    pack: Res<Pack>,
    time: Res<Time>,
    clock: super::TableClock,
    still: Res<Still>,
    mut volleys: ResMut<Volleys>,
    mut lines: Gizmos<SelectRing>,
    mut glow: Gizmos<Glow>,
) {
    volleys.capture = matches!(*still, Still::Destroy(_));
    let live = &mut volleys.live;
    recoil.0.clear();
    recoil.1.clear();
    // Dźwięki korzystają z odległości między figurkami jeszcze przed ich
    // usunięciem, także gdy gracz wyłączył same animacje.
    if !clock.ui.frozen
        && clock.cut.is_none()
        && !game.shots.is_empty()
        && let Some(state) = game.state()
    {
        let mut cues = Vec::new();
        let point = |id| {
            ships
                .iter()
                .find(|(_, s, _, _)| s.game == Some(id))
                .map(|(_, _, t, _)| t.translation)
        };
        for shot in &game.shots {
            let range = point(shot.attacker)
                .zip(point(shot.defender))
                .map(|(a, b)| a.distance(b));
            crate::sound::attack(&mut cues, state, shot, range);
        }
        game.sounds.extend(cues);
    }
    let sound_only = !clock.ui.enabled && !clock.ui.frozen && clock.cut.is_none();
    if sound_only {
        live.clear();
        light.clear(&mut commands);
    }
    let draw = clock.ui.enabled
        && (!clock.instant() || matches!(*still, Still::Shot(_) | Still::Destroy(_)));
    if (!sound_only && !draw) || game.state().is_none() {
        game.shots.clear();
        live.clear();
        light.clear(&mut commands);
        return;
    }
    if game.shots.is_empty() && live.is_empty() {
        return;
    }
    let shots = std::mem::take(&mut game.shots);
    let Some(st) = game.state() else { return };
    let position = |id| {
        if id == crate::game::MISSION_OBJECTIVE && st.mission.scenario.is_campaign() {
            // An objective volley is emitted on reveal, before another roll
            // can be resolved. Read the recorded target in replays as well.
            let (x, y) = game.campaign_view(st).impact?;
            return Some((
                Vec3::new(x as f32 / 1000., 1., -(y as f32) / 1000.),
                10.,
                None,
                None,
            ));
        }
        ships
            .iter()
            .find(|(_, s, _, _)| s.game == Some(id))
            .map(|(entity, s, t, hull)| {
                // Salwa wychodzi z faktycznej pozy modelu, także w zawisie
                // i po opuszczeniu kadłuba na rozłożonych podporach.
                let pivot = pivots
                    .iter()
                    .find(|(parent, _)| parent.parent() == entity)
                    .map_or_else(
                        || Transform::from_xyz(0., pack.ship_height_mm, 0.),
                        |(_, pose)| *pose,
                    );
                let mount = t.mul_transform(pivot);
                (
                    mount.transform_point(hull.map_or(Vec3::ZERO, |h| h.center)),
                    hull.map_or(s.base_mm * std::f32::consts::FRAC_1_SQRT_2, |h| {
                        h.radius + 2.
                    }),
                    hull.map(|h| (h, mount.rotation)),
                    Some((entity, t.rotation)),
                )
            })
            .or_else(|| {
                st.devices.remote(id).map(|d| {
                    (
                        pose_transform(d.pose).translation + Vec3::Y * 4.,
                        12.,
                        None,
                        None,
                    )
                })
            })
    };
    // Na telefonie Volleys::delay nadal synchronizuje dźwięk zniszczenia
    // z ostatnim trafieniem. Potrzebuje czasu lotu między środkami modeli
    // i rozkładu strzałów, ale nie przecięcia siatki ani celowania wieżyczki.
    let timing_only = sound_only && crate::mobile::touch_ui();
    for shot in shots {
        if matches!(*still, Still::Destroy(_)) && !game.destroyed.contains(&shot.defender) {
            continue;
        }
        if let (Some((start, _, source, attacker)), Some((target, radius, profile, defender))) =
            (position(shot.attacker), position(shot.defender))
        {
            let Some(incoming) = (start - target).try_normalize() else {
                continue;
            };
            let contact = profile
                .filter(|_| !timing_only)
                .and_then(|(h, rot)| {
                    let point = h.surface(meshes.get(h.mesh)?, rot.inverse() * incoming)?;
                    Some(target + rot * (point - h.center))
                })
                .unwrap_or(target + incoming * (0.55 * radius));
            let green = !timing_only
                && st
                    .ship(shot.attacker)
                    .and_then(|s| s.card.as_ref())
                    .is_some_and(|c| matches!(c.faction.as_str(), "galacticempire" | "firstorder"));
            if matches!(*still, Still::Shot(_) | Still::Destroy(_)) {
                live.clear();
            }
            let chassis = st
                .squad_ship(shot.attacker)
                .and_then(|s| s.card.as_ref())
                .map_or("", |card| card.ship.xws.as_str());
            let weapon = Weapon::from_xws(&shot.weapon);
            let aim = if shot.turret && !timing_only {
                source.zip(attacker).and_then(|((h, rot), (entity, _))| {
                    let ship = st.squad_ship(shot.attacker)?;
                    let facing = super::turrets::direction(ship.turret);
                    Some(gunnery::Aim::at(
                        entity,
                        h.mounts.len(),
                        rot.inverse() * (target - start),
                        facing,
                    ))
                })
            } else {
                None
            };
            live.push(Salvo {
                game: st.game_id,
                launches: weapon.launches(chassis, shot.turret),
                aim,
                attacker: attacker.map(|(e, _)| e),
                origins: Vec::new(),
                start,
                target,
                radius,
                contact,
                recoil: defender.map(|(id, rotation)| (id, rotation.inverse() * -incoming)),
                weapon,
                green,
                hit: shot.hit,
                shield: shot.shield,
                hull: shot.hull,
                elapsed: 0.,
            });
        }
    }
    if sound_only {
        return;
    }
    let mut frame = light.begin(camera.iter().next().map_or(Quat::IDENTITY, |t| t.rotation));
    live.retain_mut(|fx| {
        let duration = fx.duration();
        fx.elapsed = match *still {
            Still::Shot(t) => duration * t,
            Still::Destroy(t) => (fx.contact_time() + destruction::LIFETIME) * t,
            _ => fx.elapsed + time.delta_secs(),
        };
        if fx.game != st.game_id {
            return false;
        }
        if fx.elapsed > duration {
            return matches!(*still, Still::Destroy(_));
        }
        let source = fx
            .attacker
            .and_then(|e| ships.get(e).ok()?.1.game)
            .and_then(position);
        if let Some(mut aim) = fx.aim {
            let since_last = fx.elapsed - fx.launches.last().unwrap();
            aim.weight = move_ease(fx.elapsed / gunnery::AIM_TIME)
                * move_ease(1. - (since_last - 0.09) / 0.28);
            if let Some((center, _, Some((h, rot)), _)) = source {
                let to = rot.inverse() * (fx.target - center);
                let local =
                    to + h.center - h.mounts.get(aim.index).map_or(h.center, |m| m.axis(h.pose));
                aim.heading = gunnery::bearing(local, aim.heading);
            }
            if let Some(start) = fx.launches.iter().rev().find(|t| **t <= fx.elapsed) {
                let p = ((fx.elapsed - start) / 0.115).min(1.);
                aim.kick = 0.92 * (PI * p).sin() * (1. - p);
            }
            fx.aim = Some(aim);
            recoil.1.push(aim);
        }
        fx.origins
            .truncate(fx.launches.partition_point(|t| *t <= fx.elapsed));
        while fx.origins.len() < fx.launches.len() && fx.launches[fx.origins.len()] <= fx.elapsed {
            let n = fx.origins.len();
            let origin = fx.muzzle(n, source.map(|(c, _, h, _)| (c, h)));
            fx.origins.push(origin);
        }
        if let Some((id, direction)) = fx.recoil {
            recoil.0.push((id, direction * fx.kick()));
        }
        fx.draw(&mut lines, &mut glow, &mut frame);
        true
    });
    light.update(frame, &mut commands, &mut meshes, &mut materials);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "wymaga ICEWING_TEST_PACK z modelami Special Operatives"]
    fn special_operatives_rigs_match_the_exported_meshes() {
        use bevy::mesh::{Indices, PrimitiveTopology};
        let pack = Pack {
            dir: Some(std::env::var_os("ICEWING_TEST_PACK").unwrap().into()),
            ..default()
        };
        let scale = Transform::from_scale(Vec3::splat(17.2945));
        for (ship, engines, front, rear) in [
            ("firstordertierbheavy", 2, 2, 0),
            ("omicronclassattackshuttle", 2, 7, 2),
            ("sheathipedeiclassshuttle", 2, 2, 2),
            ("resistanceracer/black", 3, 4, 0),
            ("resistanceracer/blue", 2, 4, 0),
            ("resistanceracer/green", 2, 2, 0),
            ("resistanceracer/red", 2, 4, 0),
            ("resistanceracer/yellow", 2, 2, 0),
        ] {
            let model = format!("media/ships/{ship}/model.glb");
            let bytes = std::fs::read(pack.dir.as_ref().unwrap().join(&model)).expect(ship);
            let glb = crate::dice3d::read_glb(&bytes).unwrap();
            let rig = Rig::load(&pack, &model).expect(ship);
            let mut hull = Hull::measure(AssetId::default(), &glb.positions, &scale).unwrap();
            assert!(!rig.apply(&mut hull, glb.positions.len() + 1));
            assert!(rig.apply(&mut hull, glb.positions.len()), "{ship}");
            assert_eq!(hull.motors.len(), engines);
            assert_eq!(hull.nozzles.len(), engines);
            assert_eq!(hull.ports.len(), front);
            assert_eq!(hull.aft.len(), rear);
            for point in hull.ports.iter().chain(&hull.aft).chain(&hull.motors) {
                assert!(
                    glb.positions
                        .iter()
                        .any(|&v| scale.transform_point(Vec3::from_array(v)).distance(*point) < 3.),
                    "{ship} punkt poza bryłą {point:?}"
                );
            }
            if ship == "firstordertierbheavy" {
                let mesh = Mesh::new(PrimitiveTopology::TriangleList, default())
                    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, glb.positions)
                    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, glb.normals)
                    .with_inserted_indices(Indices::U32(glb.indices));
                let mounts = gunnery::verified(ship, &mesh);
                assert_eq!(mounts.len(), 1);
                for (i, p) in hull.ports.iter().enumerate() {
                    assert!(
                        gunnery::origin(mounts[0], Quat::IDENTITY, i, scale).distance(*p) < 0.001
                    );
                }
            }
        }
    }

    #[test]
    fn hovering_is_independent_bounded_and_stops_on_a_maneuver() {
        let center = vec3(2., 4., -8.);
        let at = |t, phase, base, gain| hover_pose(t, phase, base, center, gain);
        let mut hi = f32::NEG_INFINITY;
        let mut lo = f32::INFINITY;
        for i in 0..601 {
            let t = i as f32 * 0.01;
            let pose = at(t, 2.4, 40., 1.);
            let offset = pose.transform_point(center) - center;
            hi = hi.max(offset.y);
            lo = lo.min(offset.y);
            assert!(offset.length() < 5.);
            assert!(pose.rotation.angle_between(Quat::IDENTITY) < 0.145);
            assert!(at(t, 2.4, 80., 1.).transform_point(center).distance(center) < 3.6);
            assert_eq!(at(t, 2.4, 40., 0.), Transform::IDENTITY);
        }
        assert!(hi - lo > 6.);
        assert_ne!(at(1., 2.4, 40., 1.), at(1., 4.8, 40., 1.));
    }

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
    fn barrel_roll_inverts_the_hull_and_returns_to_mount_without_moving_the_plate() {
        use icewing_core::geometry::Direction;
        let mount = Vec3::Y * 63.;
        for side in [Direction::Left, Direction::Right] {
            let sign = if side == Direction::Right { 1. } else { -1. };
            let anim = ShipAnim::new(crate::game::AnimRequest {
                ship: 1,
                samples: vec![Pose::default(), Pose::new((sign * 80_000.) as i32, 0, 0)],
                flight: Flight::Roll(side),
                contacts: vec![],
                seconds: 1.,
                undo: false,
            });
            let center = Vec3::new(0., 3., -4.);
            let at = |t| pivot_at(&anim, t, center, 26., mount);
            assert!((at(0.25).rotation * Vec3::X).y * sign < 0.);
            let middle = at(0.5);
            assert!((middle.rotation * Vec3::Y).y < -0.999);
            let shift = middle.transform_point(center) - center - mount;
            assert!(shift.y > 10. && shift.xz().length() < 0.001);
            for end in [0., 1.] {
                assert_eq!(at(end), Transform::from_translation(mount));
            }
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
            attacker: None,
            aim: None,
            origins: Vec::new(),
            launches: vec![0.],
            start: Vec3::ZERO,
            target: Vec3::new(0., 0., -95.),
            radius: 57.,
            contact: Vec3::new(0., 0., -72.),
            weapon: Weapon::Laser,
            recoil: None,
            green: false,
            hit: false,
            shield: Impact::Hit,
            hull: Impact::None,
            elapsed: 0.,
        };
        for side in [-1., 1.] {
            let (start, end) = fx.beam(0, side, false);
            let distance = (fx.target - start)
                .cross((end - start).normalize())
                .length();
            assert!(distance > fx.radius);
            assert!(end.z < fx.target.z);
            fx.hit = true;
            assert!(fx.beam(0, side, false).1.distance(fx.target) < fx.radius);
            assert!((fx.beam(0, side, true).1.distance(fx.target) - fx.radius).abs() < 0.001);
            fx.hit = false;
        }
        fx.elapsed = fx.travel() + 0.1;
        assert_eq!(fx.kick(), 0.);
        fx.hit = true;
        let target = Entity::from_bits(3);
        let source = Entity::from_bits(4);
        fx.recoil = Some((target, Vec3::Z));
        fx.attacker = Some(source);
        fx.launches = vec![0., 0.15, 0.44];
        fx.elapsed = 0.2;
        assert!((fx.remaining(target) - 0.24 - fx.travel()).abs() < 1e-5);
        assert!((fx.remaining(source) - 0.24).abs() < 1e-5);
        fx.elapsed = fx.contact_time();
        assert_eq!(fx.remaining(target), 0.);
        fx.launches = vec![0.];
        for weapon in [
            Weapon::Laser,
            Weapon::Volley,
            Weapon::Proton,
            Weapon::Tractor,
        ] {
            fx.weapon = weapon;
            fx.elapsed = fx.travel();
            assert_eq!(fx.kick(), 0.);
            fx.elapsed += 0.1;
            assert!(fx.kick() > 0.);
            fx.elapsed = fx.duration();
            assert!(fx.kick().abs() < 0.001);
        }
    }
}
