import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import package::render::shaders::lib::{frame::FrameParams, palette::luminance};

@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> frame: FrameParams;

const PIVOT: f32 = 0.40;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let texel = textureLoad(scene, vec2<i32>(in.position.xy), 0);
    // Contrast works on perceptual values, or it crushes the shadows.
    var color = sqrt(clamp(texel.rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
    // A curve through black, the pivot and white: contrast without clipping.
    let power = frame.grade.x;
    let below = PIVOT * pow(color / PIVOT, vec3<f32>(power));
    let above = 1.0 - (1.0 - PIVOT) * pow((1.0 - color) / (1.0 - PIVOT), vec3<f32>(power));
    color = select(above, below, color < vec3<f32>(PIVOT));

    let light = luminance(color);
    let shade = 1.0 - smoothstep(0.0, 0.45, light);
    let glow = smoothstep(0.45, 0.95, light);
    color *= 1.0 + frame.grade.z * (vec3<f32>(-0.9, -0.1, 1.5) * shade + vec3<f32>(0.7, 0.1, -1.1) * glow);

    let gray = vec3<f32>(luminance(color));
    // Colours that are already vivid move least, so flags do not turn neon.
    let vivid = max(max(color.r, color.g), color.b) - min(min(color.r, color.g), color.b);
    color = mix(gray, color, 1.0 + (frame.grade.y - 1.0) * (1.0 - vivid * 0.6));

    let corner = in.uv * 2.0 - 1.0;
    color *= 1.0 - frame.grade.w * smoothstep(0.5, 1.9, dot(corner, corner));
    color = max(color, vec3<f32>(0.0));
    return vec4<f32>(color * color, texel.a);
}
