// Horizon obscurance for the tabletop camera. Opposing samples cancel on
// sloping planes. Pixel coordinates follow the same reverse-Z perspective
// as table::setup (millimetres, 5 mm near plane, 45 degree vertical FOV).
@group(0) @binding(0) var scene_color: texture_2d<f32>;
@group(0) @binding(1) var scene_depth: texture_depth_2d;

const axes = array<vec2f, 6>(
    vec2f( 0.13, 0.00), vec2f(-0.035, 0.208),
    vec2f(-0.31, -0.11), vec2f(0.23, -0.398),
    vec2f(0.50, 0.42), vec2f(-0.70, 0.59)
);

fn horizon(p: vec2i, limit: vec2i, z: f32, radius_squared: f32) -> f32 {
    let d = textureLoad(scene_depth, clamp(p, vec2i(0), limit), 0);
    let delta = z - 5.0 / max(d, 1e-6);
    let contact = 1.0 - smoothstep(8.0, 28.0, abs(delta));
    return contact * delta * inverseSqrt(delta * delta + radius_squared);
}

@fragment
fn fragment(@builtin(position) position: vec4f, @location(0) uv: vec2f) -> @location(0) vec4f {
    let p = vec2i(position.xy);
    let color = textureLoad(scene_color, p, 0);
    let size = textureDimensions(scene_depth);
    let d = textureLoad(scene_depth, p, 0);
    if d <= 0.0 { return color; }
    let z = 5.0 / d;
    let mm = 0.8284271 * z / f32(size.y);
    let radius = clamp(28.0 / mm, 8.0, 36.0);
    let limit = vec2i(size) - 1;
    var occlusion = 0.0;
    for (var i = 0; i < 6; i++) {
        let step = round(axes[i] * radius);
        let r2 = dot(step, step) * mm * mm;
        let sum = horizon(p + vec2i(step), limit, z, r2)
                + horizon(p - vec2i(step), limit, z, r2);
        occlusion += max(sum - 0.035, 0.0);
    }
    return vec4f(color.rgb * (1.0 - min(0.36, occlusion * 0.068)), color.a);
}
