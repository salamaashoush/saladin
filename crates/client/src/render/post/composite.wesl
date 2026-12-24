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

fn inspect(kind: i32, world: vec3<f32>, lit: vec3<f32>) -> vec3<f32> {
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
        case 5: { return vec3<f32>(site.moisture, site.fertility, site.slope); }
        case 6: { return vec3<f32>(water.depth / 8.0); }
        case 7: { return vec3<f32>(water.flow * 0.5 + 0.5, 0.0); }
        case 8: { return world_normal(height_map, p, size) * 0.5 + 0.5; }
        case 9: { return ground_tint(frame, a, b); }
        case 10: { return vec3<f32>(site.ore); }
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
    let beyond = distance(view.world_position, world) / focus_distance - 1.0;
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
        let memory = mix(color, vec3<f32>(luminance(color)), 0.55) * 0.75;
        let known = mix(memory, color, smoothstep(0.25, 0.75, seen.r));
        let paper = parchment(world.xz, footprint);
        let rise = heights.x / 1.5;
        let contour = 1.0 - smoothstep(0.6, 1.6, abs(fract(rise + 0.5) - 0.5) / max(fwidth(rise), 0.0001));
        let coast = 1.0 - smoothstep(0.10, 0.28, abs(water.shore));
        let drawing = mix(paper, INK * paper_light(), max(contour * 0.22, coast * 0.55));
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

    let kind = i32(frame.overlay.w);
    if kind > 0 {
        return vec4<f32>(inspect(kind, world, color), texel.a);
    }
    return vec4<f32>(color, texel.a);
}
