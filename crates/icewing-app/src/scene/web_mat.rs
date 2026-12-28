//! Na CPU próbkujemy powierzchnię maty bez pełnego shadera PBR.
//! Siatka, geometria krawędzi i głębia pozostają te same.
use super::{AppSettings, Gfx, GraphicsSettings, SceneAssets, light_rig};
use bevy::{
    asset::uuid_handle, prelude::*, reflect::TypePath, render::render_resource::AsBindGroup,
    shader::ShaderRef,
};

#[derive(Component)]
pub(super) struct MatSurface;

const SHADER: Handle<Shader> = uuid_handle!("eac439bf-1236-4efe-a542-d074b0e11455");

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct MatTexture {
    #[texture(0)]
    #[sampler(1)]
    image: Handle<Image>,
}

impl Material for MatTexture {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

pub(super) fn install(app: &mut App) {
    app.world_mut()
        .resource_mut::<Assets<Shader>>()
        .insert(
            SHADER.id(),
            Shader::from_wgsl(include_str!("web_mat.wgsl"), "icewing/web_mat.wgsl"),
        )
        .unwrap();
    app.add_plugins(MaterialPlugin::<MatTexture>::default())
        .add_systems(
            Update,
            sync.after(super::finish_mat).after(super::apply_gfx),
        );
}

fn sync(
    mut commands: Commands,
    gfx: Res<Gfx>,
    settings: Res<AppSettings>,
    assets: Res<SceneAssets>,
    materials: Res<Assets<StandardMaterial>>,
    mut flat: ResMut<Assets<MatTexture>>,
    surface: Single<(Entity, Option<&MeshMaterial3d<MatTexture>>), With<MatSurface>>,
) {
    let (entity, current) = *surface;
    if !gfx.software_low()
        || light_rig(&settings.graphics) != light_rig(&GraphicsSettings::default())
    {
        if current.is_some() {
            commands
                .entity(entity)
                .remove::<MeshMaterial3d<MatTexture>>()
                .insert(MeshMaterial3d(assets.mat_material.clone()));
        }
        return;
    }
    let Some(image) = materials
        .get(&assets.mat_material)
        .and_then(|m| m.base_color_texture.as_ref())
    else {
        return;
    };
    if current
        .and_then(|m| flat.get(&m.0))
        .is_some_and(|m| m.image == *image)
    {
        return;
    }
    commands
        .entity(entity)
        .remove::<MeshMaterial3d<StandardMaterial>>()
        .insert(MeshMaterial3d(flat.add(MatTexture {
            image: image.clone(),
        })));
}
