// The land as far as it is known: painted where somebody of ours has been, and
// a sheet of parchment with its coasts and hills in ink where nobody has.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Look {
    // How much light stays on ground that is known but not watched.
    kept: f32,
    tiles: f32,
    // Seconds that a ping rings.
    rings: f32,
    unused: f32,
    // Corners of the ground in view, two to each.
    frame: array<vec4<f32>, 2>,
    // Where, how far through its time, and how grave, or nothing.
    pings: array<vec4<f32>, 4>,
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

const PEARL = vec3(0.905, 0.831, 0.701);
const BRASS = vec3(0.887, 0.645, 0.258);
const AMBER = vec3(0.871, 0.423, 0.065);
const MADDER = vec3(0.888, 0.144, 0.080);

fn from_line(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let along = b - a;
    return distance(p, a + along * clamp(dot(p - a, along) / max(dot(along, along), 1e-6), 0.0, 1.0));
}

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
    var out = mix(mix(paper, ground, inside), INK, border * 0.65);

    let at = in.uv * look.tiles;
    let pixel = look.tiles / in.size.x;
    let corner = array(look.frame[0].xy, look.frame[0].zw, look.frame[1].xy, look.frame[1].zw);
    if any(corner[0] != corner[2]) {
        var near = 1e6;
        for (var i = 0; i < 4; i += 1) {
            near = min(near, from_line(at, corner[i], corner[(i + 1) % 4]));
        }
        out = mix(out, INK, 0.65 * (1.0 - smoothstep(1.2, 2.4, near / pixel)));
        out = mix(out, PEARL, 1.0 - smoothstep(0.3, 1.3, near / pixel));
    }
    for (var i = 0; i < 4; i += 1) {
        let ping = look.pings[i];
        if ping.w < 0.5 || ping.z >= 1.0 {
            continue;
        }
        let colour = select(select(BRASS, AMBER, ping.w > 1.5), MADDER, ping.w > 2.5);
        let away = distance(at, ping.xy);
        let wave = fract(ping.z * look.rings);
        let ring = 1.0 - smoothstep(0.8, 2.2, abs(away - 4.0 - wave * 16.0) / pixel);
        out = mix(out, colour, ring * (1.0 - ping.z) * (1.0 - wave));
        out = mix(out, colour, 1.0 - smoothstep(2.2, 3.0, away));
    }
    return vec4(out, 1.0);
}
