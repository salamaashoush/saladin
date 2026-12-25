import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::view::View;
import package::render::shaders::lib::{
    frame::FrameParams,
    noise::{fbm, hash21, value_noise},
    palette::{INK, PARCHMENT, ground_tint, luminance},
    world::{Water, world_heights, world_map, world_normal, world_site, world_water},
};

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var scene: texture_2d<f32>;
@group(0) @binding(2) var depth_map: texture_depth_2d;
@group(0) @binding(3) var<storage, read> frame: FrameParams;
@group(0) @binding(4) var height_map: texture_2d<f32>;
@group(0) @binding(5) var water_field: texture_2d<f32>;
@group(0) @binding(6) var vision_map: texture_2d<f32>;
@group(0) @binding(7) var cover_a: texture_2d<f32>;
@group(0) @binding(8) var cover_b: texture_2d<f32>;
@group(0) @binding(9) var site_map: texture_2d<f32>;
@group(0) @binding(10) var map_sampler: sampler;

fn world_ray(uv: vec2<f32>) -> vec3<f32> {
    let ndc = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.5, 1.0);
    let p = view.world_from_clip * ndc;
    return normalize(p.xyz / p.w - view.world_position);
}

fn world_point(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), depth, 1.0);
    let p = view.world_from_clip * ndc;
    return p.xyz / p.w;
}

// Exposed light leaving a white sheet of paper. The margin stays darker than
// the sunlit map, or a corner start would show mostly glare.
fn paper_light() -> vec3<f32> {
    let direct = frame.sun_color.rgb * frame.sun_color.w * frame.sun_direction.w / 3.14159265;
    return (direct * 0.8 + luminance(frame.sky_zenith.rgb)) * view.exposure * 0.62;
}

fn parchment(world: vec2<f32>, footprint: f32) -> vec3<f32> {
    let mottle = fbm(world * 0.035, 4, footprint * 0.035);
    let fibre = fbm(world * vec2<f32>(1.1, 3.4), 2, footprint * 3.4);
    let tone = 0.80 + 0.26 * mottle + 0.07 * (fibre - 0.5);
    return PARCHMENT * tone * paper_light();
}

// One mark of the map-maker's to a cell of ground `cell` tiles wide: where it
// stands, and where this pixel is on it, upright to whoever reads the map.
struct Mark {
    at: vec2<f32>,
    on: vec2<f32>,
    own: f32,
}

fn mark(world: vec2<f32>, cell: f32) -> Mark {
    // Every other row steps aside, or the marks would stand in ranks.
    let row = floor(world.y / cell);
    let shifted = vec2<f32>(world.x + (fract(row * 0.5) * 1.0) * cell, world.y);
    let c = floor(shifted / cell);
    let own = hash21(c + cell * 13.0);
    let stray = (vec2<f32>(own, hash21(c + 71.0)) - 0.5) * 0.30;
    let off = (fract(shifted / cell) - 0.5 - stray) * cell;
    let right = normalize(view.world_from_view[0].xz);
    let up = vec2<f32>(right.y, -right.x);
    return Mark(world - off, vec2<f32>(dot(off, right), dot(off, up)) / (cell * 0.36), own);
}

// `soft` is the size of a pixel in the units of the other two.
fn stroke(away: f32, width: f32, soft: f32) -> f32 {
    return 1.0 - smoothstep(width - soft, width + soft, abs(away));
}

// Lines are drawn with one pen, so they stay thin however close the reader
// bends over the sheet. Sizes are in the units of the glyph.
fn nib(width: f32, soft: f32) -> f32 {
    return min(width, soft * 1.1);
}

// A crown on a stem, shaded on the side away from the light.
fn drawn_tree(on: vec2<f32>, soft: f32) -> f32 {
    let crown = length((on - vec2<f32>(0.0, 0.18)) * vec2<f32>(1.0, 1.15)) - 0.52 + (value_noise(on * 4.0) - 0.5) * 0.18;
    let stem = stroke(on.x, nib(0.07, soft), soft) * step(-0.85, on.y) * step(on.y, -0.30);
    let shade = step(crown, 0.0) * smoothstep(-0.05, 0.45, on.x - on.y * 0.35) * 0.55;
    return max(max(stroke(crown, nib(0.075, soft), soft), stem), max(shade, step(crown, 0.0) * 0.16));
}

// Two flanks and a peak, hatched down the far one.
fn drawn_peak(on: vec2<f32>, own: f32, soft: f32) -> f32 {
    let lean = (own - 0.5) * 0.4;
    let x = on.x - lean * 0.5;
    let brow = 0.62 - abs(x) * (1.25 + lean * sign(x)) + (value_noise(vec2<f32>(on.x * 3.0, own * 40.0)) - 0.5) * 0.24;
    let foot = step(-0.62, on.y) * step(abs(on.x), 0.98);
    let line = stroke((on.y - brow) * 0.62, nib(0.065, soft), soft) * foot;
    let inside = step(on.y, brow) * foot * step(0.02, x);
    let hatch = stroke(fract((on.x * 1.0 + on.y * 0.45) * 5.0) - 0.5, nib(0.14, soft * 4.0), soft * 5.0) * smoothstep(-0.62, 0.1, on.y);
    return max(line, inside * hatch * 0.60);
}

// The country as somebody drew it who had only heard of it: coasts, rivers and
// lakes, the lie of the hills and where the woods are.
fn drawn_map(world: vec2<f32>, water: Water, ground: f32, paper: vec3<f32>, size: f32, footprint: f32) -> vec3<f32> {
    let light = paper_light();
    let wet = smoothstep(0.12, -0.12, water.shore);
    let wash = mix(1.0, 0.62, exp(water.shore * 0.45));
    var sheet = mix(paper, paper * vec3<f32>(0.62, 0.78, 0.86) * wash, wet * 0.85);

    let rise = ground / 1.5;
    let climb = fwidth(rise);
    // On level ground the same height runs on for tiles and would fill it all.
    let sloping = smoothstep(0.004, 0.015, climb / max(footprint, 0.0001));
    let contour = (1.0 - smoothstep(0.6, 1.6, abs(fract(rise + 0.5) - 0.5) / max(climb, 0.0001))) * sloping;
    let coast = stroke(water.shore, min(0.20, footprint * 1.4), footprint);
    // Lines run along the shore on the water side, each fainter than the last.
    let lap = -water.shore;
    let ripples = stroke(lap - 1.1, 0.07, footprint) * 0.40 + stroke(lap - 2.3, 0.06, footprint) * 0.26 + stroke(lap - 3.8, 0.05, footprint) * 0.16;

    let peak = mark(world, 9.0);
    let e = 3.0;
    let slope = vec2<f32>(
        world_heights(height_map, peak.at + vec2<f32>(e, 0.0), size).x - world_heights(height_map, peak.at - vec2<f32>(e, 0.0), size).x,
        world_heights(height_map, peak.at + vec2<f32>(0.0, e), size).x - world_heights(height_map, peak.at - vec2<f32>(0.0, e), size).x,
    ) / (2.0 * e);
    let height = smoothstep(0.16, 0.50, length(slope));
    let dry_peak = step(1.5, world_water(water_field, map_sampler, peak.at, size).shore);
    let peaks = drawn_peak(peak.on / max(0.55 + height * 0.55, 0.1), peak.own, footprint / 3.2) * step(0.05, height) * dry_peak;

    let tree = mark(world + 3.7, 2.9);
    let stand = world_site(site_map, map_sampler, tree.at - 3.7, size).wood;
    let trees = drawn_tree(tree.on, footprint / 1.04) * step(0.5, stand) * (1.0 - peaks);

    let ink = max(max(contour * 0.20 * (1.0 - wet), coast * 0.80), max(max(peaks * 0.92, trees * 0.80), ripples * wet));
    return mix(sheet, INK * light, ink);
}

// At first light thin wisps lie in the wet hollows. They stay low enough and
// faint enough that a man standing in one is still plain to see.
fn mist(world: vec3<f32>, ray: vec3<f32>, water: Water, level: f32) -> f32 {
    if frame.weather.w <= 0.0 { return 0.0; }
    let drift = frame.wind.xy * frame.time.x * 0.35;
    let wisp = fbm((world.xz - drift) * vec2<f32>(0.075, 0.11), 4, 0.0);
    let low = 1.0 - smoothstep(0.1, 1.3, world.y - level);
    let hollow = smoothstep(-5.0, -1.0, water.shore) * (1.0 - smoothstep(1.0, 6.0, water.shore));
    return frame.weather.w * low * hollow * smoothstep(0.52, 0.80, wisp) * 0.16;
}

// Falling rain in three depths, leaning with the wind across the view.
fn streaks(uv: vec2<f32>, aspect: f32) -> f32 {
    let right = normalize(view.world_from_view[0].xz);
    let lean = dot(frame.wind.xy, right) * frame.wind.z * 0.30;
    var total = 0.0;
    for (var k = 0; k < 3; k += 1) {
        let depth = f32(k);
        let scale = 34.0 + depth * 30.0;
        var p = vec2<f32>(uv.x * aspect + uv.y * lean, uv.y) * scale;
        let column = floor(p.x * 2.0);
        let own = hash21(vec2<f32>(column, depth * 17.0 + 3.0));
        let fall = p.y * 0.16 - frame.time.x * (2.6 + own * 0.9) + own * 31.0;
        let drop = floor(fall);
        let along = fract(fall);
        let there = step(0.62, hash21(vec2<f32>(column, drop + depth * 57.0)));
        let across = abs(fract(p.x * 2.0) - 0.5);
        let line = (1.0 - smoothstep(0.02, 0.11, across)) * smoothstep(0.0, 0.5, along) * (1.0 - smoothstep(0.72, 0.80, along));
        total += line * there * (1.0 - depth * 0.24);
    }
    return total;
}

// Seen only when the camera is brought down among the men.
fn sky(ray: vec3<f32>) -> vec3<f32> {
    let up = max(ray.y, 0.0);
    var color = mix(frame.sky_horizon.rgb, frame.sky_zenith.rgb, pow(up, 0.55));
    let toward = max(dot(ray, frame.sun_direction.xyz), 0.0);
    let sun = frame.sun_color.rgb * luminance(frame.sky_horizon.rgb);
    color += sun * (pow(toward, 6.0) * 0.35 + pow(toward, 400.0) * 3.0);
    // A deck of fair-weather cloud, thinning as it nears the horizon.
    let deck = ray.xz / (up + 0.10);
    let shape = fbm(deck * 0.85 + frame.wind.xy * frame.time.x * 0.004, 5, 0.0);
    let cloud = smoothstep(0.50, 0.74, shape) * smoothstep(0.02, 0.22, up);
    let lit = mix(frame.sky_horizon.rgb * 0.95, sun * 0.55 + frame.sky_horizon.rgb, smoothstep(0.80, 0.52, shape));
    color = mix(color, lit, cloud * 0.80);
    return color * view.exposure * frame.balance.rgb;
}

// Not a number, or too large for one. The bits are read because a compiler may
// take it for granted that arithmetic never yields either.
fn broken(color: vec3<f32>) -> bool {
    return any((bitcast<vec3<u32>>(color) & vec3<u32>(0x7f800000u)) == vec3<u32>(0x7f800000u));
}

fn inspect(kind: i32, world: vec3<f32>, raw: vec3<f32>, lit: vec3<f32>) -> vec3<f32> {
    let size = frame.focus.w;
    let p = world.xz;
    let water = world_water(water_field, map_sampler, p, size);
    let a = world_map(cover_a, map_sampler, p, size);
    let b = world_map(cover_b, map_sampler, p, size);
    let site = world_site(site_map, map_sampler, p, size);
    switch kind {
        case 1: { return vec3<f32>(world_heights(height_map, p, size) / 30.0, 0.0).xyz; }
        case 2: {
            let lines = 0.6 + 0.4 * step(0.5, fract(water.shore));
            return select(vec3<f32>(0.6, 0.4, 0.2), vec3<f32>(0.1, 0.3, 0.7), water.shore < 0.0) * lines
                * (1.0 - abs(water.shore) / 40.0);
        }
        case 3: { return a.rgb + a.a * vec3<f32>(0.8, 0.8, 0.3); }
        case 4: { return b.rgb + b.a; }
        case 5: { return vec3<f32>(site.wood, site.fertility, site.verge * 0.5 + 0.5); }
        case 6: { return vec3<f32>(water.depth / 8.0); }
        case 7: { return vec3<f32>(water.flow * 0.5 + 0.5, 0.0); }
        case 8: { return world_normal(height_map, p, size) * 0.5 + 0.5; }
        case 9: { return ground_tint(frame, a, b); }
        case 10: { return vec3<f32>(site.furrow / 3.14159265); }
        // Pixels that hold no number, which the bloom would spread as black.
        case 11: { return select(vec3<f32>(0.0), vec3<f32>(8.0, 0.0, 8.0), broken(raw)); }
        default: { return lit; }
    }
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let texel = textureLoad(scene, pixel, 0);
    let depth = textureLoad(depth_map, pixel, 0);
    let ray = world_ray(in.uv);
    // Past the last triangle the view ends on the plane the world stands on.
    let plane = view.world_position + ray * (view.world_position.y / max(-ray.y, 0.02));
    var world = plane;
    if depth > 0.0 { world = world_point(in.uv, depth); }
    let footprint = max(length(dpdx(plane.xz)), length(dpdy(plane.xz)));
    let size = frame.focus.w;
    var color = texel.rgb;
    if frame.overlay.z <= 0.0 { return texel; }

    let water = world_water(water_field, map_sampler, world.xz, size);
    let heights = world_heights(height_map, world.xz, size);

    let focus_distance = distance(view.world_position, frame.focus.xyz);
    // From among the men the air is as clear as it is from a low hill.
    let beyond = (distance(view.world_position, world) - focus_distance) / max(focus_distance, 30.0);
    let haze = frame.haze.w * smoothstep(0.05, 0.75, beyond);
    color = mix(color, frame.haze.rgb * view.exposure, haze);

    // Rain and dust close in from the rim of the view. The country around the
    // focus stays clear at every height, so a battle there keeps its contrast.
    if frame.air.x + frame.air.y > 0.0 {
        let banks = fbm((world.xz - frame.wind.xy * frame.time.x * 5.5) * vec2<f32>(0.016, 0.022), 4, 0.0);
        let away = distance(world.xz, frame.focus.xz) / max(frame.time.w, 1.0);
        let rim = smoothstep(0.55, 1.75, away);
        let murk = frame.air.x * (0.015 + rim * 0.24) + frame.air.y * (0.02 + rim * 0.32) * (0.35 + smoothstep(0.30, 0.72, banks) * 1.3);
        color = mix(color, frame.sky_horizon.rgb * mix(0.62, 0.80, frame.air.y) * view.exposure, clamp(murk, 0.0, 0.75));
    }
    if frame.air.x > 0.0 {
        color += streaks(in.uv, view.viewport.z / view.viewport.w) * frame.air.x * frame.sky_horizon.rgb * view.exposure * 0.10;
    }

    let veil = mist(world, ray, water, heights.y);
    let glow = mix(frame.sky_horizon.rgb, frame.sun_color.rgb * luminance(frame.sky_horizon.rgb), 0.35);
    color = mix(color, glow * 1.15 * view.exposure, veil);

    // Paper and ink below are drawn as the eye already sees them.
    color *= frame.balance.rgb;

    if frame.overlay.y > 0.0 {
        let seen = textureSampleLevel(vision_map, map_sampler, world.xz / size, 0.0).rg;
        // Remembered country keeps its colours. It lies in a softer light, and
        // what is lost to it is brightness and contrast, not the green.
        let still = mix(color, vec3<f32>(luminance(color)), 0.10);
        let memory = still * vec3<f32>(0.60, 0.61, 0.66);
        let known = mix(memory, color, smoothstep(0.25, 0.75, seen.r));
        // The sheet lies on the ground itself, under whatever stands there.
        var sheet = world;
        for (var k = 0; k < 4; k += 1) {
            let level = max(world_heights(height_map, sheet.xz, size).x, 0.0);
            sheet = view.world_position + ray * ((view.world_position.y - level) / max(-ray.y, 0.02));
        }
        let drawing = drawn_map(sheet.xz, world_water(water_field, map_sampler, sheet.xz, size), sheet.y,
            parchment(sheet.xz, footprint), size, footprint);
        let ragged = seen.g + (value_noise(world.xz * 1.3) - 0.5) * 0.35;
        let unexplored = mix(drawing, known, smoothstep(0.35, 0.65, ragged));
        let rim = smoothstep(0.30, 0.46, ragged) * (1.0 - smoothstep(0.46, 0.66, ragged));
        color = mix(color, mix(unexplored, INK * paper_light(), rim * 0.45), frame.overlay.y);
    }

    // Country goes on past the border and fades into the air. Nothing out
    // there can be reached, so it gives up its colour first. Open sea has no
    // hedge to end at, so there the change takes a long way.
    let outside = -min(min(world.x, world.z), min(size - world.x, size - world.z));
    if outside > -1.0 {
        let billow = (fbm(world.xz * 0.045 + frame.wind.xy * frame.time.x * 0.01, 3, footprint * 0.045) - 0.5) * 12.0;
        let open = smoothstep(0.5, -5.0, water.shore);
        let quiet = smoothstep(mix(-0.5, 0.0, open), mix(4.0, 60.0, open), outside);
        color = mix(color, vec3<f32>(luminance(color)), quiet * 0.35) * (1.0 - quiet * 0.16);
        let depth_of_air = max(outside + billow * smoothstep(8.0, 30.0, outside), 0.0);
        let far = 1.0 - exp(-pow(depth_of_air / 105.0, 1.35));
        let air = frame.haze.rgb * view.exposure * frame.balance.rgb * (0.78 + billow * 0.016);
        color = mix(color, air, max(far, select(0.0, 1.0, depth <= 0.0)));
    }

    if depth <= 0.0 {
        color = mix(color, sky(ray), smoothstep(-0.05, 0.03, ray.y));
    }

    let kind = i32(frame.overlay.w);
    if kind > 0 {
        return vec4<f32>(inspect(kind, world, texel.rgb, color), texel.a);
    }
    return vec4<f32>(color, texel.a);
}
