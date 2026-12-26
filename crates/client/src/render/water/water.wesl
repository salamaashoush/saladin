import bevy_pbr::{
    render::{
        forward_io::{VertexOutput, FragmentOutput},
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
        mesh_view_bindings as view_bindings,
        view_transformations::{position_ndc_to_world, position_world_to_view},
        shadows::fetch_directional_shadow,
    },
    prepass::utils::prepass_depth,
};
import package::render::ground::tone::{land_at, wades};
import package::render::shaders::lib::{
    material::{cloud_light_at, frame, water_at},
    noise::{value_noise, value_noise_gradient},
    palette::{deep_water, luminance, shallow_water},
};

struct Mark {
    // world x and z, ring radius, strength
    place: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(116) var<storage, read> marks: array<Mark>;

struct Waves {
    slope: vec2<f32>,
    // 0..1, high on the crests
    crest: f32,
}

// One train of waves: noise stretched along its crests, running downwind.
fn train(p: vec2<f32>, heading: vec2<f32>, length_: f32, speed: f32, footprint: f32) -> vec3<f32> {
    let across = vec2<f32>(-heading.y, heading.x);
    let q = vec2<f32>(dot(p, heading) - frame.time.x * speed, dot(p, across) * 0.45) / length_;
    let n = value_noise_gradient(q);
    let keep = 1.0 - smoothstep(0.25, 0.7, footprint / length_);
    return vec3<f32>(n.x, (heading * n.y + across * n.z * 0.45) * keep);
}

fn sea(p: vec2<f32>, footprint: f32) -> Waves {
    let wind = frame.wind.xy;
    let quarter = normalize(wind + vec2<f32>(-wind.y, wind.x) * 0.7);
    let counter = normalize(wind - vec2<f32>(-wind.y, wind.x) * 0.45);
    let long = train(p, wind, 5.0, 1.1, footprint);
    let middle = train(p + 13.7, quarter, 1.9, 0.8, footprint);
    let short = train(p + 41.1, counter, 0.62, 0.55, footprint);
    let strength = 0.6 + frame.wind.z * 0.8;
    let slope = (long.yz * 0.16 + middle.yz * 0.13 + short.yz * 0.085) * strength;
    return Waves(slope, long.x * 0.55 + middle.x * 0.45);
}

// Two copies of a pattern carried by the current take turns, so neither is
// ever stretched far.
struct Carried {
    a: vec2<f32>,
    b: vec2<f32>,
    share: f32,
}

fn carried(p: vec2<f32>, flow: vec2<f32>) -> Carried {
    let period = 2.6;
    let phase = fract(frame.time.x / period + value_noise(p * 0.13) * 0.8);
    let other = fract(phase + 0.5);
    return Carried(p - flow * phase * period, p - flow * other * period + 23.9, abs(2.0 * phase - 1.0));
}

// Noise drawn out along the current. The samples step downstream instead of
// turning the pattern to face it, which would shear it wherever a river bends.
fn combed(p: vec2<f32>, along: vec2<f32>, reach: f32) -> vec3<f32> {
    return (value_noise_gradient(p) + value_noise_gradient(p + along * reach) + value_noise_gradient(p - along * reach)) / 3.0;
}

fn heading(flow: vec2<f32>) -> vec2<f32> {
    let speed = length(flow);
    return select(vec2<f32>(0.0), flow / max(speed, 0.001), speed > 0.02);
}

fn river(p: vec2<f32>, flow: vec2<f32>, footprint: f32) -> Waves {
    let along = heading(flow);
    let c = carried(p, flow);
    let keep = 1.0 - smoothstep(0.10, 0.40, footprint);
    let mixed = mix(combed(c.a * 1.9, along, 0.7), combed(c.b * 1.9, along, 0.7), c.share);
    let fine = value_noise_gradient(p * 4.7 + vec2<f32>(frame.time.x * 0.7, -frame.time.x * 0.5));
    let slope = mixed.yz * 0.17 * (0.5 + min(length(flow), 1.0)) * keep + fine.yz * 0.035 * keep;
    return Waves(slope, mixed.x);
}

fn scene_color(pixel: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(view_bindings::view_transmission_texture));
    return textureSampleLevel(view_bindings::view_transmission_texture, view_bindings::view_transmission_sampler, pixel / size, 0.0).rgb;
}

// Ground seen through a pixel; w is 0 where nothing was drawn.
fn scene_point(pixel: vec2<f32>) -> vec4<f32> {
    let depth = prepass_depth(vec4<f32>(pixel, 0.0, 0.0), 0u);
    if depth <= 0.0 { return vec4<f32>(0.0); }
    let uv = (pixel - view_bindings::view.viewport.xy) / view_bindings::view.viewport.zw;
    return vec4<f32>(position_ndc_to_world(vec3<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), depth)), 1.0);
}

// Lines of spent surf walking up the beach, and the lace they leave at the edge.
fn surf(p: vec2<f32>, off: f32, rocky: f32, crest: f32) -> f32 {
    let bend = value_noise(p * 0.21) * 1.5 + value_noise(p * 0.75) * 0.45;
    let beat = off * 0.52 + frame.time.x * mix(0.13, 0.2, rocky) + bend;
    let step_ = fract(beat);
    let life = floor(beat);
    // Thick where it breaks, and lace behind, with holes that open as it dies.
    let bubbles = value_noise(p * 5.3 + life * 3.1) * 0.45 + value_noise(p * 12.7 - life) * 0.35 + value_noise(p * 2.3 + life * 7.3) * 0.20;
    let thick = smoothstep(0.45, 0.93, step_ + (bubbles - 0.5) * 0.10) * (1.0 - smoothstep(0.95, 0.99, step_ + (bubbles - 0.5) * 0.10));
    let line = smoothstep(0.70 - thick * 0.45, 0.86 - thick * 0.45, bubbles) * smoothstep(0.02, 0.25, thick);
    let torn = smoothstep(0.32, 0.62, value_noise(p * 1.7 + life * 7.3) * 0.65 + value_noise(p * 4.9 + life) * 0.35);
    let reach = 1.0 - smoothstep(mix(1.4, 2.0, rocky), mix(4.2, 5.5, rocky), off);
    let lace = 1.0 - smoothstep(0.05, 0.42 + rocky * 0.4, off + (value_noise(p * 2.9 + frame.time.x * 0.3) - 0.5) * 0.55);
    return max(line * torn * reach * (0.75 + crest * 0.4), lace * 0.85);
}

fn rapids(p: vec2<f32>, flow: vec2<f32>, depth: f32, bank: f32) -> f32 {
    let speed = length(flow);
    let along = heading(flow);
    let c = carried(p, flow);
    let streak = mix(combed(c.a * 2.7, along, 0.8).x, combed(c.b * 2.7, along, 0.8).x, c.share);
    let shallow = 1.0 - smoothstep(0.10, 0.35, depth);
    let quick = smoothstep(0.35, 1.4, speed);
    // Broken water is a net of bubbles, not a sheet.
    let net = mix(value_noise(c.a * 8.3), value_noise(c.b * 8.3), c.share) * 0.6 + value_noise(p * 14.0 + frame.time.x) * 0.4;
    let torn = 1.0 - smoothstep(0.05, 0.22, abs(net - 0.5));
    let white = smoothstep(0.58, 0.84, streak + shallow * quick * 0.16) * quick * (0.12 + torn * 0.5);
    let lace = (1.0 - smoothstep(0.02, 0.16, bank)) * smoothstep(0.45, 0.70, streak) * 0.35;
    return max(white, lace);
}

// Where a way wades through: the bed is trodden flat, the water spreads thin
// over it and breaks white along the edge it falls from.
fn ford(p: vec2<f32>, flow: vec2<f32>, crossing: f32) -> f32 {
    let along = heading(flow);
    let c = carried(p, flow * 0.8);
    let chatter = mix(value_noise(c.a * 3.4), value_noise(c.b * 3.4), c.share) * 0.65 + value_noise(p * 7.0 + frame.time.x * 0.8) * 0.35;
    // The band of the crossing fades out at both of its edges; the white lies
    // on the fading part.
    let sill = crossing * (1.0 - crossing) * 4.0;
    return smoothstep(0.42, 0.66, chatter + sill * 0.16) * (sill * 0.26 + crossing * 0.10) * step(0.001, dot(along, along));
}

fn rings(p: vec2<f32>) -> vec3<f32> {
    var out = vec3<f32>(0.0);
    let count = i32(marks[0].place.x);
    for (var i = 1; i <= count; i += 1) {
        let mark = marks[i].place;
        let away = p - mark.xy;
        let distance = length(away);
        if distance > mark.z + 0.3 { continue; }
        let wave = exp(-pow((distance - mark.z) / 0.09, 2.0)) * mark.w;
        out += vec3<f32>(away / max(distance, 0.01) * wave * 0.5, wave);
    }
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, front);
    let world = in.world_position.xyz;
    let p = world.xz;
    let footprint = max(length(dpdx(p)), length(dpdy(p)));
    let here = water_at(p);
    let land = land_at(p);
    // A stream keeps to its own banks across the beach: no surf breaks in it.
    let fresh = max(smoothstep(0.35, 0.65, land.fresh), smoothstep(0.05, 0.25, length(here.flow)));
    // Fresh water finds its edge among stones and roots, not along the mesh.
    let nibble = (value_noise(p * 2.3) - 0.5) * 0.22 + (value_noise(p * 6.1) - 0.5) * 0.10;
    let edge = here.shore + nibble * fresh;
    if edge > mix(0.8, 0.0, fresh) { discard; }
    let off = max(-edge, 0.0);

    let ring = rings(p);
    let open = sea(p, footprint);
    let running = river(p, here.flow, footprint);
    let shoaling = mix(0.35, 1.0, smoothstep(0.0, 3.0, off));
    var slope = mix(open.slope * shoaling, running.slope, fresh) + ring.xy;
    if frame.air.x > 0.0 {
        // Drops land everywhere at once; from this height they only roughen it.
        let hop = floor(frame.time.x * 9.0);
        let drops = value_noise_gradient(p * 6.5 + vec2<f32>(hop * 7.31, hop * 3.77));
        slope += drops.yz * 0.10 * frame.air.x * (1.0 - smoothstep(0.05, 0.25, footprint));
    }
    let normal = normalize(vec3<f32>(-slope.x, 1.0, -slope.y));

    // How much water the eye looks through. A bent ray that lands on something
    // in front of the water is refused.
    let below = scene_point(in.position.xy);
    var thickness = 12.0;
    if below.w > 0.0 { thickness = max(world.y - below.y, 0.0); }
    let bend = position_world_to_view(world + vec3<f32>(slope.x, 0.0, slope.y)) - position_world_to_view(world);
    let reach = min(thickness, 1.2) * view_bindings::view.viewport.w * 0.35 / max(-position_world_to_view(world).z, 1.0);
    var bent = in.position.xy + bend.xy * vec2<f32>(1.0, -1.0) * reach;
    let struck = scene_point(bent);
    if struck.w > 0.0 && struck.y > world.y - 0.02 { bent = in.position.xy; }
    else if struck.w > 0.0 { thickness = max(world.y - struck.y, 0.0); }

    // A stream too shallow to colour itself still has to read as water.
    let crossing = max(smoothstep(-1.9, -0.7, land.road + nibble) * wades(p, here.flow), smoothstep(0.05, 0.95, land.ford + nibble * 1.6)) * fresh;
    let channel = 0.34 * smoothstep(0.0, 0.5, off) * (1.0 - crossing * 0.85);
    let depth = mix(thickness, max(thickness * (1.0 - crossing * 0.6), channel), fresh);
    let fade_in = smoothstep(0.0, 0.10, thickness);

    // Snowmelt and spring water over stones: green where it runs thin, a deep
    // cold blue in the pools, so a river tells from a road at any height.
    let shoal = mix(shallow_water(frame), vec3<f32>(0.062, 0.165, 0.150), fresh);
    let deep = mix(deep_water(frame), mix(vec3<f32>(0.010, 0.080, 0.105), deep_water(frame), 0.35), fresh);
    let murk = smoothstep(mix(0.5, 0.15, fresh), mix(5.0, 1.1, fresh), depth);
    let swirl = 1.0 + (value_noise(p * 0.045 + frame.time.x * 0.01) - 0.5) * 0.22;
    let body = mix(shoal, deep, murk) * swirl;
    let clarity = exp(-depth * mix(vec3<f32>(0.78, 0.42, 0.40), vec3<f32>(3.0, 1.9, 2.3), fresh));

    var sun = vec3<f32>(0.0);
    if view_bindings::lights.n_directional_lights > 0u {
        let light = view_bindings::lights.directional_lights[0];
        let shade = fetch_directional_shadow(0u, in.world_position, vec3<f32>(0.0, 1.0, 0.0), position_world_to_view(world).z, in.position.xy);
        sun = light.color.rgb * max(light.direction_to_light.y, 0.0) * shade * cloud_light_at(world);
    }
    let sky = (frame.sky_zenith.rgb * 0.7 + frame.sky_horizon.rgb * 0.3);
    let light = (sun / 3.14159265 + sky) * view_bindings::view.exposure;

    // Seen from low down the back of a wave would mirror the ground under the
    // horizon; what it really shows is the next wave, and that shows sky.
    var glint = reflect(-pbr.V, normal);
    glint.y = max(glint.y, 0.06);
    let facing = normalize(normalize(glint) + pbr.V);
    pbr.N = facing;
    pbr.clearcoat_N = facing;
    let glancing = pow(1.0 - clamp(dot(normal, pbr.V), 0.0, 1.0), 5.0);
    // Water chattering over stones throws the sky about and shows its bed.
    let mirrored = (0.02 + 0.98 * glancing) * (1.0 - crossing * 0.65);
    // From above a stream shows mostly the bright sky lying on it.
    let sheen = fresh * (0.02 + smoothstep(0.5, 0.8, running.crest) * 0.10 * smoothstep(0.1, 0.4, length(here.flow))) * smoothstep(0.0, 0.25, off) * (1.0 - crossing);
    pbr.material.base_color = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    pbr.material.specular_transmission = 0.0;
    pbr.material.reflectance = vec3<f32>(0.35);
    pbr.material.perceptual_roughness = clamp(0.16 + footprint * 0.7, 0.16, 0.42);
    let gleam = apply_pbr_lighting(pbr).rgb;

    // Crests show the light that passed through them.
    let through = body * (1.0 + open.crest * 0.25 * (1.0 - fresh));
    var color = scene_color(bent) * clarity + through * light * (1.0 - clarity);
    color = color * (1.0 - mirrored * fade_in) + gleam * fade_in;
    color = mix(color, frame.sky_zenith.rgb * vec3<f32>(0.78, 0.95, 1.0) * view_bindings::view.exposure, sheen);

    let foam = max(mix(surf(p, off, land.rock, open.crest), max(rapids(p, here.flow, thickness, off) * (1.0 - crossing), ford(p, here.flow, crossing)), fresh), ring.z);
    let lather = vec3<f32>(0.86, 0.90, 0.90) * light;
    color = mix(color, lather, clamp(foam, 0.0, 1.0) * 0.85 * smoothstep(0.0, 0.03, thickness));

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, vec4<f32>(color, 1.0));
    return out;
}
