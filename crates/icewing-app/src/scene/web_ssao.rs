//! SSAO z samej głębi na adapterach WebGPU z limitem czterech tekstur
//! magazynowych. Filtr Bevy wymaga pięciu oraz filtrowalnej tekstury głębi.
//! Działa na obrazie stołu po głównym przebiegu, przed tonemappingiem i SMAA.

use bevy::{
    core_pipeline::{
        Core3dSystems, FullscreenShader, prepass::ViewPrepassTextures, schedule::Core3d,
    },
    prelude::*,
    render::{
        RenderApp,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        render_resource::{
            binding_types::{texture_2d, texture_depth_2d},
            *,
        },
        renderer::{RenderAdapter, RenderContext, RenderDevice, ViewQuery},
        view::ViewTarget,
    },
};

#[derive(Component, Clone, ExtractComponent)]
#[extract_app(RenderApp)]
pub(super) struct ContactShadows(Handle<Shader>);

pub(super) fn fallback(
    device: &RenderDevice,
    adapter: &RenderAdapter,
    shaders: &mut Assets<Shader>,
) -> Option<ContactShadows> {
    let half_depth = adapter
        .get_texture_format_features(TextureFormat::R16Float)
        .allowed_usages
        .contains(TextureUsages::STORAGE_BINDING);
    if device.limits().max_storage_textures_per_shader_stage >= 5
        && (half_depth || device.features().contains(WgpuFeatures::FLOAT32_FILTERABLE))
    {
        return None;
    }
    let shader = Shader::from_wgsl(include_str!("web_ssao.wgsl"), "icewing/web_ssao.wgsl");
    Some(ContactShadows(shaders.add(shader)))
}

pub(super) fn install(app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<ContactShadows>::default());
    if let Some(renderer) = app.get_sub_app_mut(RenderApp) {
        renderer.add_systems(
            Core3d,
            render
                .after(Core3dSystems::MainPass)
                .before(Core3dSystems::PostProcess),
        );
    }
}

struct Pass {
    format: TextureFormat,
    layout: BindGroupLayoutDescriptor,
    id: CachedRenderPipelineId,
}

impl Pass {
    fn new(
        format: TextureFormat,
        shader: Handle<Shader>,
        vertex: &FullscreenShader,
        cache: &PipelineCache,
    ) -> Self {
        let layout = BindGroupLayoutDescriptor::new(
            "table_ssao",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    texture_2d(TextureSampleType::Float { filterable: false }),
                    texture_depth_2d(),
                ),
            ),
        );
        let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("table_ssao".into()),
            layout: vec![layout.clone()],
            vertex: vertex.to_vertex_state(),
            fragment: Some(FragmentState {
                shader,
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        });
        Self { format, layout, id }
    }
}

fn render(
    view: ViewQuery<(&ViewTarget, &ViewPrepassTextures, &ContactShadows)>,
    cache: Res<PipelineCache>,
    vertex: Res<FullscreenShader>,
    mut passes: Local<Vec<Pass>>,
    mut ctx: RenderContext,
) {
    let (target, prepass, shadow) = view.into_inner();
    let Some(depth) = prepass.depth_only_view() else {
        return;
    };
    // Poświata zmienia format na HDR. Potok dla danego formatu kompilujemy
    // dopiero po włączeniu efektu i zachowujemy po zmianie jakości.
    let format = target.main_texture_format();
    let Some(pass) = passes.iter().find(|p| p.format == format) else {
        passes.push(Pass::new(format, shadow.0.clone(), &vertex, &cache));
        return;
    };
    let Some(pipeline) = cache.get_render_pipeline(pass.id) else {
        return;
    };
    let output = target.post_process_write();
    let group = ctx.render_device().create_bind_group(
        "table_ssao",
        &cache.get_bind_group_layout(&pass.layout),
        &BindGroupEntries::sequential((output.source, depth)),
    );
    let mut draw = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("table_ssao"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: output.destination,
                depth_slice: None,
                resolve_target: None,
                ops: Operations::default(),
            })],
            ..default()
        });
    draw.set_pipeline(pipeline);
    draw.set_bind_group(0, &group, &[]);
    draw.draw(0..3, 0..1);
}
