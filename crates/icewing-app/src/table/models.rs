//! Żetony zawsze zostają na macie. Miniatury nad nimi są tylko dekoracją,
//! bez udziału w pomiarach, wyborze celu ani rozstawianiu.
use super::{
    OrbitCamera, SelectRing, Ship, Still, TableClock,
    effects::field::{LightLayer, LightMesh},
    landing::{self, Landings},
    move_ease, pose_transform,
};
use crate::{game::Game, pack::Pack};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use icewing_core::geometry::{ObjectId, Pose, device::DeviceKind, objective_shape, obstacle};
use icewing_core::rules::mission::Scenario;
use icewing_core::state::GameState;
use std::collections::BTreeMap;

mod deployment;
mod miniatures;
pub(crate) use miniatures::{knowledge_token, supply_token};

const MODEL: &str = "media/tokens/objective_new.glb";
const ATLAS: &str = "media/tokens/objectiveTokenAMG.jpg";
// W zapisie TTS skala 3.63 i 0.03637 jednostki/mm. Tak jak dla innych
// żetonów korygujemy zaokrąglenie skali w zapisie do 36 mm na 0.36 OBJ.
const MM: f32 = 100.0;
const HEIGHT: f32 = 0.025759 * MM;
const LIFT: f32 = 0.13;

#[derive(Resource)]
pub(super) struct Models {
    sides: [Handle<Mesh>; 2],
    material: Handle<StandardMaterial>,
    from_mod: bool,
}

// Starsza paczka zawiera atlas, ale nie zawsze zawiera model Epic.
// Rozpięcie UV według skrajnych wierzchołków obu stron objective_new.obj.
fn flat_token(cargo: bool) -> Mesh {
    let shape = objective_shape(Pose::default());
    let uv: Vec<_> = shape
        .parts()
        .iter()
        .flat_map(|part| part.points())
        .map(|p| {
            let v = 0.4138 + p.x as f32 * (0.399 / 18.);
            let u = (if cargo { 0.6627 } else { 0.2209 }) + p.y as f32 * (0.2145 / 18.);
            [u, if cargo { v } else { 1. - v }]
        })
        .collect();
    crate::measure::token_mesh(&shape).with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
}

pub(super) fn setup(
    mut commands: Commands,
    pack: Res<Pack>,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let from_mod = pack.file_exists(MODEL);
    let sides = if from_mod {
        let token = server.load(
            GltfAssetLabel::Primitive {
                mesh: 0,
                primitive: 0,
            }
            .from_asset(MODEL),
        );
        [token.clone(), token]
    } else {
        [false, true].map(|cargo| meshes.add(flat_token(cargo)))
    };
    let texture = pack.file_exists(ATLAS).then(|| server.load(ATLAS));
    let material = materials.add(StandardMaterial {
        base_color: if texture.is_some() {
            Color::WHITE
        } else {
            Color::srgb(0.69, 0.67, 0.60)
        },
        base_color_texture: texture,
        unlit: true,
        ..default()
    });
    commands.insert_resource(Models {
        sides,
        material,
        from_mod,
    });
}

#[derive(Resource, Default)]
pub(crate) struct ObjectiveGhost(pub Option<Pose>);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(super) struct Objective {
    index: Option<usize>,
    cargo: bool,
}

fn transform(pose: Pose, cargo: bool, model: bool) -> Transform {
    let mut tr = pose_transform(pose);
    tr.translation.y = LIFT;
    if model {
        // ObjectiveBag.lua. Oś X celu jest skierowana wzdłuż kursu.
        // Górna strona to ładunek, dolna to satelita.
        tr.rotation *= Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        if !cargo {
            tr.rotation *= Quat::from_rotation_x(std::f32::consts::PI);
            tr.translation.y += HEIGHT;
        }
        tr.scale = Vec3::splat(MM);
    }
    tr
}

pub(super) fn objectives(
    mut commands: Commands,
    game: Res<Game>,
    ghost: Option<Res<ObjectiveGhost>>,
    models: Res<Models>,
    mut live: Query<(Entity, &Objective, &mut Transform)>,
) {
    let Some(st) = game.state() else {
        for (entity, ..) in &live {
            commands.entity(entity).despawn();
        }
        return;
    };
    let m = &st.mission;
    let cargo = matches!(m.scenario, Scenario::AncientKnowledge | Scenario::Salvage);
    let mut wanted: Vec<_> = (0..m.satellites().len())
        .filter_map(|i| Some((Some(i), m.objective_pose(i)?)))
        .chain(ghost.and_then(|g| g.0).map(|pose| (None, pose)))
        .map(|(index, pose)| {
            (
                Objective { index, cargo },
                transform(pose, cargo, models.from_mod),
            )
        })
        .collect();
    for (entity, key, mut transform) in &mut live {
        if let Some(i) = wanted.iter().position(|(id, _)| id == key) {
            let (_, tr) = wanted.swap_remove(i);
            transform.set_if_neq(tr);
        } else {
            commands.entity(entity).despawn();
        }
    }
    for (key, tr) in wanted {
        commands.spawn((
            key,
            tr,
            Mesh3d(models.sides[usize::from(cargo)].clone()),
            MeshMaterial3d(models.material.clone()),
        ));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Model {
    Satellite,
    Crate,
    // Strona jest częścią klucza encji i siatki, również przy odbiciu bez ruchu.
    Obstacle(&'static str, bool),
    Device(DeviceKind),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Id {
    Marker(usize),
    Object(ObjectId),
}

#[derive(Component, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Miniature(Id, Model);

/// Podpory korzystają z wierzchołków tego samego modelu co scena.
/// Odczyt przy zajęciu nowej pozycji, poza pętlą nieruchomej figurki.
pub(super) fn surface_points(xws: &'static str, flipped: bool) -> Vec<Vec3> {
    let (mesh, _) = miniatures::build(Model::Obstacle(xws, flipped));
    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(|v| v.as_float3())
        .into_iter()
        .flatten()
        .map(|&v| Vec3::from_array(v))
        .collect()
}

fn pieces(st: &GameState) -> BTreeMap<Miniature, Pose> {
    let m = &st.mission;
    let kind = if matches!(m.scenario, Scenario::AncientKnowledge | Scenario::Salvage) {
        Model::Crate
    } else {
        Model::Satellite
    };
    let markers = (0..m.satellites().len())
        .filter_map(|i| Some((Miniature(Id::Marker(i), kind), m.objective_pose(i)?)));
    let terrain = st.obstacles.tokens.iter().filter_map(|t| {
        let def = obstacle::lookup(&t.xws)?;
        Some((
            Miniature(Id::Object(t.id), Model::Obstacle(def.xws, t.flipped())),
            t.pose?,
        ))
    });
    let devices = st
        .devices
        .tokens
        .iter()
        .map(|d| (Miniature(Id::Object(d.id), Model::Device(d.kind)), d.pose));
    markers.chain(terrain).chain(devices).collect()
}

impl Miniature {
    fn resting(self, pose: Pose, seconds: f32) -> Transform {
        let phase = match self.0 {
            Id::Marker(i) => i as f32,
            Id::Object(id) => (id % 23) as f32,
        } * 1.81;
        let mut tr = pose_transform(pose);
        let sway = (phase + seconds * 0.79).sin();
        let (height, yaw, roll) = match self.1 {
            Model::Satellite => (11., seconds * 0.19 + 0.2 * phase, 0.095),
            Model::Crate => (9., 0.11 * sway, 0.065),
            Model::Obstacle(..) => (1.9, 0.035 * sway, 0.023),
            Model::Device(kind) if kind.is_bomb() || kind.is_mine() => (10., 0.09 * sway, 0.06),
            Model::Device(_) => (8., 0.07 * sway, 0.053),
        };
        tr.translation.y = height + 0.68 * (phase + seconds * 1.34).cos();
        if let Model::Obstacle(xws, _) = self.1
            && obstacle::lookup(xws).is_some_and(|o| o.kind == obstacle::ObstacleKind::Gas)
        {
            tr.scale.y = 1. + 0.092 * sway + 0.047 * (seconds * 1.63 + phase * 2.).cos();
        }
        // Odbicie lokalnego X odwraca kierunek kołysania wokół Y i Z.
        let sign = if matches!(self.1, Model::Obstacle(_, true)) {
            -1.
        } else {
            1.
        };
        tr.rotate_local_y(sign * yaw);
        tr.rotate_local_z(sign * roll * (phase + seconds).sin());
        tr
    }
}

#[derive(Default)]
pub(super) struct Scenery {
    assets: BTreeMap<Model, (Handle<Mesh>, Handle<StandardMaterial>)>,
    playback: deployment::Playback,
    flashes: LightLayer,
    time: f32,
}

/// Jeden wspólny model na rodzaj, również dla całego pola minowego.
/// Zrzut z karty może wybuchnąć w tym samym wpisie co jego wystawienie.
/// Wtedy miniaturę w locie rysujemy z potwierdzonego zdarzenia.
#[allow(clippy::too_many_arguments)]
pub(super) fn scenery(
    mut commands: Commands,
    mut game: ResMut<Game>,
    pack: Res<Pack>,
    clock: TableClock,
    still: Res<Still>,
    time: Res<Time>,
    landings: Res<Landings>,
    mut cache: Local<Scenery>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut live: Query<(Entity, &Miniature, &mut Transform)>,
    ships: Query<(&Ship, &Transform), Without<Miniature>>,
    camera: Query<&Transform, (With<OrbitCamera>, Without<Miniature>)>,
    mut lines: Gizmos<SelectRing>,
) {
    let events = std::mem::take(&mut game.device_fx);
    let Some(st) = game.state().filter(|_| clock.ui.enabled) else {
        for (entity, ..) in &live {
            commands.entity(entity).despawn();
        }
        cache.playback = default();
        cache.flashes.clear(&mut commands);
        cache.time = 0.;
        return;
    };
    let mut desired = pieces(st);
    let mut fx = cache
        .flashes
        .begin(camera.iter().next().map_or(Quat::IDENTITY, |t| t.rotation));
    let mount = |id| landings.mount(id, pack.ship_height_mm).translation;
    if matches!(*still, Still::Drop(_) | Still::Blast(_)) {
        cache.playback.accept(st, &events, mount);
        cache.playback.freeze(*still, &mut lines, &mut fx);
    } else if clock.instant() {
        cache.playback = default();
        cache.time = match *still {
            Still::Idle(t) => 6. * t,
            _ => 0.,
        };
    } else {
        cache.time += time.delta_secs();
        cache.playback.accept(st, &events, mount);
        cache
            .playback
            .advance(time.delta_secs(), &mut desired, &mut lines, &mut fx);
    }
    let mut at = |key: Miniature, pose| {
        let mut tr = key.resting(pose, cache.time);
        if let Some(flying) = cache.playback.flight(key, tr) {
            return Some(flying);
        }
        // Pomiar od krawędzi podstawki w jej własnym układzie.
        let margin = match key.1 {
            Model::Obstacle(..) => 23.,
            Model::Satellite => 13.,
            _ => 9.,
        };
        let distance = ships
            .iter()
            .map(|(ship, base)| {
                let local = base.rotation.inverse() * (tr.translation - base.translation);
                (local.xz().abs() - Vec2::splat(ship.base_mm * 0.5))
                    .max(Vec2::ZERO)
                    .length()
            })
            .fold(f32::INFINITY, f32::min);
        // Skała i wrak pozostają pod kadłubem także w trakcie dolotu.
        // Płytka wsuwa się pod bryłę. Nie zdradzamy, który statek ma
        // podpory, zanim gracz zdecyduje o otwarciu karty.
        if let Miniature(Id::Object(id), Model::Obstacle(xws, _)) = key
            && obstacle::lookup(xws).is_some_and(|o| {
                matches!(
                    o.kind,
                    obstacle::ObstacleKind::Asteroid | obstacle::ObstacleKind::Debris
                )
            })
        {
            let at = landing::surface(pose);
            let weight = move_ease((42. - distance) / 22.).max(landings.obstacle(id));
            tr.translation = tr.translation.lerp(at.translation, weight);
            tr.rotation = tr.rotation.slerp(at.rotation, weight);
            tr.scale = tr.scale.lerp(at.scale, weight);
            return Some(tr);
        }
        // Inne dekoracje ustępują przed nadrukiem.
        if distance <= 0.5 {
            return None;
        }
        let scale = move_ease(distance / margin);
        tr.scale *= scale;
        tr.translation.y = 3. + (tr.translation.y - 3.) * scale;
        if let Miniature(Id::Object(id), Model::Device(DeviceKind::Blaze)) = key {
            // Obłok jest tylko niską warstwą żaru u nasady płomieni.
            tr.scale *= vec3(1.58, 0.39, 1.58);
            tr.translation.y = 3. + 2.8 * scale;
            tr.rotation = Quat::IDENTITY;
            fx.fire(tr.translation, scale, cache.time + (id % 17) as f32 * 0.73);
        }
        Some(tr)
    };
    let mut targets: BTreeMap<_, _> = desired
        .into_iter()
        .filter_map(|(key, pose)| Some((key, at(key, pose)?)))
        .collect();
    cache
        .flashes
        .update(fx, &mut commands, &mut meshes, &mut materials);
    for (entity, key, mut transform) in &mut live {
        if let Some(tr) = targets.remove(key) {
            transform.set_if_neq(tr);
        } else {
            commands.entity(entity).despawn();
        }
    }
    for (key, tr) in targets {
        let (mesh, paint) = cache.assets.entry(key.1).or_insert_with(|| {
            let (mesh, paint) = miniatures::build(key.1);
            (meshes.add(mesh), materials.add(paint))
        });
        let mut prop = commands.spawn((
            key,
            tr,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(paint.clone()),
            Pickable::IGNORE,
        ));
        if materials
            .get(&*paint)
            .is_some_and(|m| m.alpha_mode != AlphaMode::Opaque)
        {
            prop.insert(NotShadowCaster);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flipping_in_place_mirrors_animated_terrain_and_preserves_outward_faces() {
        let pose = Pose::from_mm(52., -31., 37.);
        let base = pose_transform(pose);
        let mirror = vec3(-1., 1., 1.);
        for xws in ["coreasteroid0", "pomdebris1", "gascloud1"] {
            let [front, back] = [false, true]
                .map(|flipped| Miniature(Id::Object(10_001), Model::Obstacle(xws, flipped)));
            let (a, _) = miniatures::build(front.1);
            let (mut b, _) = miniatures::build(back.1);
            b.invert_winding().unwrap();
            assert!(a.indices().unwrap().iter().eq(b.indices().unwrap().iter()));
            let local = |tr: Transform, p| {
                base.rotation.inverse() * (tr.transform_point(p) - base.translation)
            };
            for time in [0., 2.3] {
                let [ta, tb] = [front, back].map(|m| m.resting(pose, time));
                let positions = Mesh::ATTRIBUTE_POSITION;
                let av = a.attribute(positions).unwrap().as_float3().unwrap();
                let bv = b.attribute(positions).unwrap().as_float3().unwrap();
                assert_eq!(av.len(), bv.len());
                for (&p, &q) in av.iter().zip(bv) {
                    let expected = local(ta, Vec3::from_array(p)) * mirror;
                    assert!(local(tb, Vec3::from_array(q)).distance(expected) < 0.001);
                }
            }
        }
    }

    #[test]
    fn both_sides_use_the_same_outline_and_fit_under_a_base() {
        for cargo in [true, false] {
            let mesh = flat_token(cargo);
            let uv = mesh.attribute(Mesh::ATTRIBUTE_UV_0).unwrap();
            assert_eq!(mesh.count_vertices(), uv.len());
            let tr = transform(Pose::new(0, 0, 90_000), cargo, true);
            for h in [0., HEIGHT / MM] {
                let v = tr.transform_point(Vec3::new(0.18, h, 0.));
                assert!((v.x - 18.).abs() < 0.01);
                assert!(v.y > 0. && v.y < super::super::BASE_HEIGHT);
            }
        }
    }
}
