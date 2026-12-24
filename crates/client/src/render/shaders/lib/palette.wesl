import super::frame::FrameParams;

const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

fn luminance(color: vec3<f32>) -> f32 {
    return dot(color, LUMA);
}

fn lush(frame: FrameParams) -> vec3<f32> { return frame.palette[0].rgb; }
fn dry(frame: FrameParams) -> vec3<f32> { return frame.palette[1].rgb; }
fn soil(frame: FrameParams) -> vec3<f32> { return frame.palette[2].rgb; }
fn sand(frame: FrameParams) -> vec3<f32> { return frame.palette[3].rgb; }
fn rock(frame: FrameParams) -> vec3<f32> { return frame.palette[4].rgb; }
fn shallow_water(frame: FrameParams) -> vec3<f32> { return frame.palette[5].rgb; }
fn deep_water(frame: FrameParams) -> vec3<f32> { return frame.palette[6].rgb; }
fn snow(frame: FrameParams) -> vec3<f32> { return frame.palette[7].rgb; }

// Linear counterparts of colours the climate does not change.
const GRAVEL: vec3<f32> = vec3<f32>(0.305, 0.262, 0.202);
const MUD: vec3<f32> = vec3<f32>(0.112, 0.078, 0.050);
const SALT: vec3<f32> = vec3<f32>(0.680, 0.640, 0.560);
const PARCHMENT: vec3<f32> = vec3<f32>(0.690, 0.592, 0.420);
const INK: vec3<f32> = vec3<f32>(0.105, 0.059, 0.031);

// Average ground colour for the baked cover weights, for anything that has to
// match the terrain without sampling its textures.
fn ground_tint(frame: FrameParams, a: vec4<f32>, b: vec4<f32>) -> vec3<f32> {
    let color = lush(frame) * a.x + dry(frame) * a.y + soil(frame) * a.z + sand(frame) * a.w
        + GRAVEL * b.x + MUD * b.y + SALT * b.z + snow(frame) * b.w;
    return color / max(dot(a, vec4<f32>(1.0)) + dot(b, vec4<f32>(1.0)), 0.001);
}

// Moves a tiled texture toward a palette colour while keeping its own light
// and dark. `mean` is the texture's average linear colour.
fn tint_to(texel: vec3<f32>, mean: vec3<f32>, goal: vec3<f32>, amount: f32) -> vec3<f32> {
    return mix(texel, texel / max(mean, vec3<f32>(0.02)) * goal, amount);
}

// Water darkens and saturates porous ground.
fn wetten(albedo: vec3<f32>, amount: f32) -> vec3<f32> {
    let dark = albedo * mix(0.62, 0.50, 1.0 - luminance(albedo));
    let saturated = mix(vec3<f32>(luminance(dark)), dark, 1.18);
    return mix(albedo, max(saturated, vec3<f32>(0.0)), amount);
}
