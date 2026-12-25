import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var depths: texture_depth_2d;
@group(0) @binding(3) var facings: texture_2d<f32>;
@group(0) @binding(4) var surfaces: texture_2d<u32>;

// Every texel under the pixel counts, four to a sample. At full size that is
// the one texel itself.
@fragment
fn shrink(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let span = vec2<f32>(dpdx(in.uv.x), dpdy(in.uv.y));
    let texels = abs(span) * vec2<f32>(textureDimensions(picture));
    let taps = max(vec2<i32>(ceil(texels * 0.5 - 0.01)), vec2<i32>(1));
    var sum = vec3<f32>(0.0);
    for (var y = 0; y < taps.y; y++) {
        for (var x = 0; x < taps.x; x++) {
            let at = (vec2<f32>(vec2<i32>(x, y)) + 0.5) / vec2<f32>(taps) - 0.5;
            sum += textureSampleLevel(picture, smooth_sampler, in.uv + span * at, 0.0).rgb;
        }
    }
    return vec4<f32>(sum / f32(taps.x * taps.y), 1.0);
}

@fragment
fn depth(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(depths, vec2<i32>(in.position.xy), 0), 0.0, 0.0, 1.0);
}

@fragment
fn normals(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(facings, vec2<i32>(in.position.xy), 0).rgb, 1.0);
}

// The G-buffer keeps the base colour in the low bytes of its first word,
// already in perceptual values.
@fragment
fn unlit(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let word = textureLoad(surfaces, vec2<i32>(in.position.xy), 0).r;
    return vec4<f32>(unpack4x8unorm(word).rgb, 1.0);
}
