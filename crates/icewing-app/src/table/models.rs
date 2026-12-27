//! Dwustronny żeton Objective Tokens z lokalnego dodatku, ten sam dla
//! satelity i ładunku. Obrys do pomiarów pochodzi z ObjectiveTokenData.lua.
use super::pose_transform;
use crate::{game::Game, pack::Pack};
use bevy::prelude::*;
use icewing_core::geometry::{Pose, objective_shape};
use icewing_core::rules::mission::Scenario;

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

#[cfg(test)]
mod tests {
    use super::*;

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
