import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::view::View;
import package::render::shaders::lib::{
    frame::FrameParams,
    noise::{fbm, value_noise},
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

// Low mist lies on water and in the hollows beside it, and thins with height.
fn mist(world: vec3<f32>, ray: vec3<f32>, water: Water, level: f32) -> f32 {
    if frame.weather.w <= 0.0 { return 0.0; }
    let drift = frame.wind.xy * frame.time.x * 0.5;
    let bank = fbm((world.xz - drift) * vec2<f32>(0.050, 0.065), 4, 0.0);
    let top = level + 0.3 + bank * 1.8;
    let thickness = max(top - world.y, 0.0) / max(-ray.y, 0.3);
    let near_water = 1.0 - smoothstep(0.5, 7.0, water.shore);
    // Open sea keeps a trace only, and a wide view thins the rest, or the mist
    // reads as a layer of cloud below the camera.
    let sheltered = mix(0.25, 1.0, smoothstep(-16.0, -4.0, water.shore));
    let near_view = mix(1.0, 0.4, smoothstep(18.0, 60.0, frame.time.w));
    let density = frame.weather.w * near_water * sheltered * near_view * smoothstep(0.42, 0.86, bank);
    return min(1.0 - exp(-density * thickness * 0.32), 0.25);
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
    let haze = frame.haze.w * smoothstep(-0.05, 0.42, beyond);
    color = mix(color, frame.haze.rgb * view.exposure, haze);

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

    // The playable land ends like a drawn map: painted world, torn wash, paper.
    let inset = min(min(world.x, world.z), min(size - world.x, size - world.z));
    let tear = fbm(world.xz * 0.11, 4, footprint * 0.11) - 0.5;
    let nick = value_noise(world.xz * 1.7) - 0.5;
    let margin = inset + tear * 7.0 + nick * 0.7;
    let paper = 1.0 - smoothstep(-1.3, 0.5, margin);
    if paper > 0.0 {
        var sheet = parchment(world.xz, footprint);
        let line_width = max(0.10, footprint * 0.7);
        let frame_line = 1.0 - smoothstep(line_width, line_width * 2.0, abs(inset + 9.0));
        let second_line = 1.0 - smoothstep(line_width, line_width * 2.0, abs(inset + 10.2));
        let inside = step(-10.6, inset);
        sheet = mix(sheet, INK * paper_light(), max(frame_line, second_line * 0.6) * inside * 0.7);
        let burn = smoothstep(-9.0, -2.0, margin) * (1.0 - smoothstep(-2.0, 0.6, margin));
        sheet *= 1.0 - burn * vec3<f32>(0.14, 0.22, 0.30);
        color = mix(color, sheet, smoothstep(0.0, 1.0, paper));
    }

    let kind = i32(frame.overlay.w);
    if kind > 0 {
        return vec4<f32>(inspect(kind, world, color), texel.a);
    }
    return vec4<f32>(color, texel.a);
}
