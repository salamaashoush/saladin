import bevy_pbr::render::{
    mesh_view_bindings::view,
    shadows::fetch_directional_shadow,
    view_transformations::{position_world_to_clip, depth_ndc_to_view_z},
};
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;
import package::render::shaders::lib::{
    frame::FrameParams,
    noise::{hash21, value_noise, value_noise_gradient},
    palette::ground_tint,
    world::{cloud_light, gust, world_map},
};

struct Record {
    at: vec3<f32>,
    birth: f32,
    velocity: vec3<f32>,
    life: f32,
    size: vec2<f32>,
    drag: f32,
    lift: f32,
    colour: u32,
    kind: u32,
    seed: f32,
    floor_: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> frame: FrameParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var cover_a: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var cover_b: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var map_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var cloud_pattern: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<storage, read> records: array<Record>;

const PUFF: u32 = 0u;
const DUST: u32 = 1u;
const FLAME: u32 = 2u;
const SPARK: u32 = 3u;
const CHUNK: u32 = 4u;
const DROP: u32 = 5u;
const FOAM: u32 = 6u;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) world: vec3<f32>,
    // share of its life gone, size now, sunlight that reaches it
    @location(2) state: vec3<f32>,
    @location(3) @interpolate(flat) tint: vec3<f32>,
    @location(4) @interpolate(flat) kind: u32,
    @location(5) @interpolate(flat) seed: f32,
}

struct Flight {
    at: vec3<f32>,
    velocity: vec3<f32>,
}

// Closed form of motion under linear drag, a steady pull and a steady wind.
fn flight(r: Record, age: f32) -> Flight {
    var out: Flight;
    let loose = select(0.0, 1.0, r.kind <= FLAME);
    let wind = vec3<f32>(frame.wind.x, 0.0, frame.wind.y) * frame.wind.z * (0.55 + 0.6 * gust(frame, r.at.xz, r.birth));
    let settled = vec3<f32>(0.0, r.lift / r.drag, 0.0) + wind * loose * 0.9;
    let fade = exp(-r.drag * age);
    out.velocity = settled + (r.velocity - settled) * fade;
    out.at = r.at + settled * age + (r.velocity - settled) * (1.0 - fade) / r.drag;
    if out.at.y < r.floor_ {
        out.at.y = r.floor_;
        out.velocity = vec3<f32>(0.0);
    }
    return out;
}

@vertex
fn vertex(@location(0) input: vec3<f32>) -> Out {
    var out: Out;
    let r = records[u32(input.z + 0.5)];
    var age = frame.time.x - r.birth;
    if age < -1800.0 { age += 3600.0; }
    if r.life <= 0.0 || age < 0.0 || age >= r.life {
        out.position = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    let t = age / r.life;
    let moved = flight(r, age);
    var size = mix(r.size.x, r.size.y, 1.0 - (1.0 - t) * (1.0 - t));
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    var world: vec3<f32>;
    if r.kind == FOAM {
        world = moved.at + vec3<f32>(input.x, 0.0, -input.y) * size;
    } else if r.kind == SPARK || r.kind == DROP {
        // Along its path as the camera sees it.
        let way = vec2<f32>(dot(moved.velocity, right), dot(moved.velocity, up));
        let pace = length(way);
        let along = select(vec2<f32>(0.0, 1.0), way / max(pace, 1e-4), pace > 1e-3);
        let long_ = size + min(pace * select(0.030, 0.045, r.kind == SPARK), size * 9.0);
        // Turned so that the quad still faces the eye.
        let across = vec2<f32>(along.y, -along.x);
        let flat_ = along * input.y * long_ + across * input.x * size;
        world = moved.at + right * flat_.x + up * flat_.y;
    } else {
        let spin = select(0.0, (r.seed - 0.5) * (1.4 + 9.0 * select(0.0, 1.0, r.kind == CHUNK)) * age, r.kind != FLAME)
            + select(r.seed * 6.2831853, 0.0, r.kind == FLAME);
        let s = sin(spin);
        let c = cos(spin);
        var p = vec2<f32>(input.x * c - input.y * s, input.x * s + input.y * c);
        if r.kind == FLAME { p = vec2<f32>(input.x * 1.15, input.y * 1.30 + 0.75); }
        world = moved.at + (right * p.x + up * p.y) * size;
    }
    out.position = position_world_to_clip(world);
    out.corner = input.xy;
    out.world = world;
    out.kind = r.kind;
    out.seed = r.seed;
    out.tint = unpack4x8unorm(r.colour).rgb;
    if r.kind == DUST {
        let a = world_map(cover_a, map_sampler, r.at.xz, frame.focus.w);
        let b = world_map(cover_b, map_sampler, r.at.xz, frame.focus.w);
        out.tint = mix(ground_tint(frame, a, b), vec3<f32>(0.46, 0.38, 0.27), 0.35) * 0.85;
    }
    out.state = vec3<f32>(t, size, cloud_light(frame, cloud_pattern, moved.at));
    return out;
}

// Outgoing radiance of a rough surface facing `n`, `soft` letting light wrap
// around it as it does through smoke.
fn lit(albedo: vec3<f32>, n: vec3<f32>, soft: f32, sun: f32) -> vec3<f32> {
    let facing = clamp((dot(n, frame.sun_direction.xyz) + soft) / (1.0 + soft), 0.0, 1.0);
    let direct = frame.sun_color.rgb * frame.sun_color.w * facing * sun / 3.14159265;
    let sky = mix(frame.fill[1].rgb, select(frame.fill[2].rgb, frame.fill[0].rgb, n.y > 0.0), abs(n.y));
    return albedo * (direct + sky) * view.exposure;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let t = in.state.x;
    let radius = length(in.corner);
    let seat = in.seed * 73.0;
    var alpha = 0.0;
    var color = vec3<f32>(0.0);
    var glow = 0.0;

    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    let back = view.world_from_view[2].xyz;
    // Dust in the shade of a wall is as dark as the ground it rose from.
    var sun = in.state.z;
    if in.kind != FLAME && in.kind != SPARK {
        sun *= fetch_directional_shadow(0u, vec4<f32>(in.world, 1.0), vec3<f32>(0.0, 1.0, 0.0), depth_ndc_to_view_z(in.position.z), in.position.xy);
    }

    if in.kind == PUFF || in.kind == DUST {
        let coarse = value_noise_gradient(in.corner * 1.7 + seat);
        let fine = value_noise(in.corner * 4.6 - seat - t * 0.8);
        let wisps = value_noise(in.corner * 11.0 + seat * 1.7 + t * 1.6);
        let bulk = 1.0 - radius * radius + (coarse.x - 0.5) * 0.95 + (fine - 0.5) * 0.50 + (wisps - 0.5) * 0.24;
        // Edges are eaten away rather than faded: chunky, never a disc.
        let eaten = mix(0.22, 0.95, t * t);
        alpha = smoothstep(eaten, eaten + 0.42, bulk) * (1.0 - smoothstep(0.80, 1.0, radius));
        let thick = select(0.62, 0.42, in.kind == DUST);
        alpha *= thick * smoothstep(0.0, 0.08, t) * (1.0 - smoothstep(0.55, 1.0, t));
        let bump = in.corner * 0.9 - coarse.yz * 0.35 + (vec2<f32>(fine, wisps) - 0.5) * 0.55;
        let n = normalize(right * bump.x + up * bump.y + back * sqrt(max(1.0 - radius * radius, 0.05)));
        color = lit(in.tint, n, 0.55, sun);
    } else if in.kind == FLAME {
        let q = vec2<f32>(in.corner.x, in.corner.y * 0.5 + 0.5);
        // Tongues tear off a broad foot and climb faster than the flame does.
        let climb = value_noise(vec2<f32>(q.x * 2.1 + seat, q.y * 1.9 - t * 3.0 + seat));
        let lick = value_noise(vec2<f32>(q.x * 4.6 - seat, q.y * 3.4 - t * 6.5));
        let lean = q.x + (climb - 0.5) * 0.85 * q.y;
        let breadth = 0.80 * pow(max(1.0 - q.y, 0.0), 0.62) * smoothstep(0.0, 0.22, q.y);
        let torn = (climb * 0.55 + lick * 0.75) * smoothstep(0.08, 0.85, q.y);
        let heat = (breadth - abs(lean)) * 1.9 - torn * 0.62 - t * t * 0.55;
        alpha = smoothstep(0.0, 0.50, heat) * smoothstep(0.0, 0.14, t) * 0.8;
        color = mix(vec3<f32>(1.0, 0.11, 0.012), vec3<f32>(1.0, 0.42, 0.06), smoothstep(0.10, 0.45, heat));
        color = mix(color, vec3<f32>(1.0, 0.62, 0.17), smoothstep(0.42, 0.95, heat));
        glow = mix(0.55, 1.0, smoothstep(0.2, 0.9, heat));
    } else if in.kind == SPARK {
        let core = 1.0 - smoothstep(0.0, 1.0, radius);
        alpha = core * (1.0 - t * t);
        color = mix(vec3<f32>(1.0, 0.85, 0.5), vec3<f32>(1.0, 0.25, 0.03), t);
        glow = 6.0;
    } else if in.kind == CHUNK {
        // An irregular chip: a few straight cuts around the middle.
        var cut = -1.0;
        for (var i = 0; i < 5; i += 1) {
            let a = (f32(i) + hash21(vec2<f32>(f32(i), seat)) * 0.8) * 1.2566371;
            let d = 0.45 + 0.4 * hash21(vec2<f32>(seat, f32(i)));
            cut = max(cut, dot(in.corner, vec2<f32>(cos(a), sin(a))) - d);
        }
        alpha = (1.0 - smoothstep(-0.05, 0.08, cut)) * (1.0 - smoothstep(0.85, 1.0, t));
        let n = normalize(right * (in.corner.x + in.seed - 0.5) + up * (in.corner.y + 0.4) + back * 0.6);
        color = lit(in.tint * (0.75 + 0.5 * value_noise(in.corner * 2.0 + seat)), n, 0.1, sun);
    } else if in.kind == DROP {
        alpha = (1.0 - smoothstep(0.45, 1.0, radius)) * (1.0 - smoothstep(0.7, 1.0, t)) * 0.85;
        color = lit(in.tint, normalize(up + back * 0.5), 0.4, sun);
    } else {
        // Broken froth that thins as it spreads, thickest towards its rim.
        let cells = value_noise(in.world.xz * 7.0 + seat) * 0.6 + value_noise(in.world.xz * 17.0 - seat) * 0.4;
        let body = (1.0 - smoothstep(0.35, 1.0, radius)) * (0.80 + 0.35 * smoothstep(0.15, 0.70, radius));
        let holes = mix(0.34, 0.80, t);
        alpha = smoothstep(holes, holes + 0.16, body * (0.42 + cells)) * (1.0 - t) * 0.60 * smoothstep(0.0, 0.08, t);
        color = lit(in.tint, vec3<f32>(0.0, 1.0, 0.0), 0.2, sun);
    }

@if(DEPTH_PREPASS) {
    if in.kind != FOAM {
        let behind = -depth_ndc_to_view_z(prepass_depth(in.position, 0u));
        let here = -depth_ndc_to_view_z(in.position.z);
        let depth = select(in.state.y * 0.8, 0.05, in.kind >= SPARK);
        alpha *= smoothstep(0.0, 1.0, (behind - here) / max(depth, 0.02));
    }
}
    if alpha < 0.004 { discard; }
    if glow > 0.0 {
        // Fire is judged against the scene around it, so it is set in screen
        // brightness: bright at noon, brilliant at night through bloom.
        return vec4<f32>(color * glow * alpha, alpha * select(0.42, 0.0, in.kind == SPARK));
    }
    return vec4<f32>(color * alpha, alpha);
}
