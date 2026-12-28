@group(3) @binding(0) var mat_image: texture_2d<f32>;
@group(3) @binding(1) var mat_sampler: sampler;

@fragment
fn fragment(@location(2) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return textureSample(mat_image, mat_sampler, uv);
}
