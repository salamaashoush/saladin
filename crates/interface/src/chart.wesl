// The land as far as it is known: painted where somebody of ours has been, and
// a sheet of parchment with its coasts and hills in ink where nobody has.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Look {
    // How much light stays on ground that is known but not watched.
    kept: f32,
    tiles: f32,
}

@group(1) @binding(0) var<uniform> look: Look;
@group(1) @binding(1) var land: texture_2d<f32>;
@group(1) @binding(2) var land_sampler: sampler;
@group(1) @binding(3) var vellum: texture_2d<f32>;
@group(1) @binding(4) var vellum_sampler: sampler;
@group(1) @binding(5) var sight: texture_2d<f32>;
@group(1) @binding(6) var sight_sampler: sampler;

// The parchment and the ink of the world's own unknown land, as they come
// out of its tone curve.
const PARCHMENT = vec3(0.560, 0.420, 0.240);
const INK = vec3(0.105, 0.058, 0.030);

fn wander(p: vec2<f32>) -> vec2<f32> {
    return vec2(sin(p.y * 0.9 + sin(p.x * 0.7)), sin(p.x * 0.8 + sin(p.y * 0.6) + 2.0));
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let painted = textureSample(land, land_sampler, in.uv).rgb;
    let drawn = textureSample(vellum, vellum_sampler, in.uv).rgb;
    let known = textureSample(sight, sight_sampler, in.uv + wander(in.uv * look.tiles) * 0.7 / look.tiles).r;

    let light = dot(drawn, vec3(0.2126, 0.7152, 0.0722));
    let paper = mix(INK, PARCHMENT, clamp(light * 1.55, 0.0, 1.0));
    let watched = smoothstep(0.62, 0.88, known);
    let grey = vec3(dot(painted, vec3(0.2126, 0.7152, 0.0722)));
    let ground = mix(mix(painted, grey, 0.25) * look.kept, painted, watched);

    let wide = max(fwidth(known), 0.001);
    let border = 1.0 - smoothstep(0.5, 1.6, abs(known - 0.25) / wide);
    let inside = smoothstep(0.25 - wide, 0.25 + wide, known);
    return vec4(mix(mix(paper, ground, inside), INK, border * 0.65), 1.0);
}
