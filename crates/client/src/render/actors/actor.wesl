// Everything drawn from vertex colours: people, mounts, animals, engines,
// hulls, trees, deposits. One draw per mesh; each instance's tag finds its row.

import bevy_pbr::render::{
    mesh_bindings::mesh,
    mesh_functions,
    pbr_fragment::pbr_input_from_standard_material,
    view_transformations::position_world_to_clip,
};
import package::render::shaders::lib::{
    frame::FrameParams,
    noise::{hash31, value_noise},
    world::{gust, sway},
};

// Depth-only passes compile this file without a fragment stage.
@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::{
    prepass::io::FragmentOutput,
    deferred::functions::deferred_output,
};
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct Track {
    // cycles already gone at `start`
    phase: f32,
    start: f32,
    // cycles per second
    rate: f32,
    // when this clip took over (current), how long that takes (previous)
    blend: f32,
}

struct Actor {
    now: Track,
    before: Track,
    // clip headers, owner's colour, look flags
    clip: u32,
    clip_before: u32,
    colour: u32,
    flags: u32,
    // rig unit in tiles, random 0..1, health, padding
    unit: f32,
    seed: f32,
    health: f32,
    // for a banner, how much larger its cloth is than its pole asks for
    cloth: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> frame: FrameParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<storage, read> actors: array<Actor>;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var<storage, read> clips: array<vec4<u32>>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var<storage, read> poses: array<vec4<f32>>;

const FLAG_CRUSADER: u32 = 1u;
const FLAG_MOUNTED: u32 = 2u;
const FLAG_SCENERY: u32 = 4u;
// Tools and loads that show, one bit each from here up.
const FLAG_PARTS: u32 = 8u;
const FLAG_CHOSEN: u32 = 536870912u;
const FLAG_OWNED: u32 = 1073741824u;
const FLAG_BANNER: u32 = 2147483648u;

const CLASS_STONE: f32 = 0.0;
const CLASS_TIMBER: f32 = 1.0;
const CLASS_METAL: f32 = 2.0;
const CLASS_CLOTH: f32 = 3.0;
const CLASS_SKIN: f32 = 4.0;
const CLASS_LEATHER: f32 = 5.0;
const CLASS_MAIL: f32 = 6.0;
const CLASS_FOLIAGE: f32 = 7.0;
const CLASS_BLAZON: f32 = 8.0;

fn turn(q: vec4<f32>, p: vec3<f32>) -> vec3<f32> {
    return p + 2.0 * cross(q.xyz, cross(q.xyz, p) + q.w * p);
}

// The clock wraps after an hour.
fn since(start: f32, seconds: f32) -> f32 {
    let gone = seconds - start;
    return select(gone, gone + 3600.0, gone < -1800.0);
}

struct Posed {
    position: vec3<f32>,
    normal: vec3<f32>,
}

fn skin(first: u32, bones: vec2<u32>, weight: f32, unit: f32, rest: Posed) -> Posed {
    let a = first + bones.x * 2u;
    var out: Posed;
    let qa = poses[a];
    out.position = turn(qa, rest.position) + poses[a + 1u].xyz * unit;
    out.normal = turn(qa, rest.normal);
    if weight < 0.999 {
        let b = first + bones.y * 2u;
        let qb = poses[b];
        out.position = mix(turn(qb, rest.position) + poses[b + 1u].xyz * unit, out.position, weight);
        out.normal = mix(turn(qb, rest.normal), out.normal, weight);
    }
    return out;
}

fn play(clip: u32, track: Track, seconds: f32, bones: vec2<u32>, weight: f32, unit: f32, rest: Posed) -> Posed {
    let header = clips[clip];
    let cycle = track.phase + since(track.start, seconds) * track.rate;
    let frames = f32(header.y);
    let loops = header.w != 0u;
    let at = select(clamp(cycle, 0.0, 1.0) * (frames - 1.0), fract(cycle) * frames, loops);
    let low = min(u32(at), header.y - 1u);
    let high = select(min(low + 1u, header.y - 1u), (low + 1u) % header.y, loops);
    let stride = header.z * 2u;
    let earlier = skin(header.x + low * stride, bones, weight, unit, rest);
    let later = skin(header.x + high * stride, bones, weight, unit, rest);
    let t = at - f32(low);
    var out: Posed;
    out.position = mix(earlier.position, later.position, t);
    out.normal = mix(earlier.normal, later.normal, t);
    return out;
}

fn posed(actor: Actor, seconds: f32, packed: vec2<f32>, rest: Posed) -> Posed {
    if clips[actor.clip].z == 0u { return rest; }
    let both = u32(packed.x + 0.5);
    let bones = vec2<u32>(both % 64u, both / 64u);
    var out = play(actor.clip, actor.now, seconds, bones, packed.y, actor.unit, rest);
    let blend = since(actor.now.blend, seconds) / max(actor.before.blend, 0.001);
    if blend < 1.0 {
        let old = play(actor.clip_before, actor.before, seconds, bones, packed.y, actor.unit, rest);
        let w = smoothstep(0.0, 1.0, blend);
        out.position = mix(old.position, out.position, w);
        out.normal = mix(old.normal, out.normal, w);
    }
    return out;
}

// A part that is not shown folds into one point and covers no pixels.
fn shown(actor: Actor, part: f32) -> bool {
    let id = u32(part + 0.5);
    return id == 0u || (actor.flags & (FLAG_PARTS << (id - 1u))) != 0u;
}

struct Cloth {
    offset: vec3<f32>,
    normal: vec3<f32>,
}

// A flag streaming from its pole: ripples run out along the fly and grow, and
// the free end sinks as the wind drops. `rest.x` is the way along the fly.
fn stream(actor: Actor, root: vec2<f32>, rest: vec3<f32>, face: f32, seconds: f32) -> Cloth {
    let g = gust(frame, root, seconds);
    let pull = clamp(frame.wind.z * 0.6 + 0.35 + 0.4 * g, 0.0, 1.0);
    let free = rest.x / 0.46;
    let phase = seconds * 6.28318530718;
    let swing = 0.35 * sin(phase * 0.21 + actor.seed * 6.28) * (1.0 - pull * 0.6);
    let c = cos(swing);
    let s = sin(swing);
    let dir = vec2<f32>(frame.wind.x * c - frame.wind.y * s, frame.wind.x * s + frame.wind.y * c);
    let side = vec2<f32>(-dir.y, dir.x);
    let run = free * 7.5 - phase * (1.0 + actor.seed * 0.25) + rest.y * 2.5 + actor.seed * 20.0;
    let wave = (sin(run) * 0.055 + sin(run * 2.3 + 1.0) * 0.018) * smoothstep(0.0, 0.6, free);
    let slope = (cos(run) * 0.055 * 7.5 + cos(run * 2.3 + 1.0) * 0.018 * 17.0) * smoothstep(0.0, 0.6, free) / 0.46;
    let droop = (1.0 - pull) * 0.55 * free * free;
    let along = rest.x * (1.0 - 0.3 * (1.0 - pull)) * actor.unit * actor.cloth;
    let high = 0.985 - (0.985 - rest.y) * actor.cloth;
    var out: Cloth;
    out.offset = vec3<f32>(dir.x * along + side.x * wave * actor.unit, (high - droop * 0.46) * actor.unit, dir.y * along + side.y * wave * actor.unit);
    let normal = side - dir * slope;
    out.normal = normalize(vec3<f32>(normal.x, 0.05, normal.y)) * face;
    return out;
}

@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let instance = packed.instance_index;
    let input = decompress_vertex(packed, instance);
    let actor = actors[mesh[instance].tag];
    let model = mesh_functions::get_world_from_local(instance);

    var rest: Posed;
    rest.position = select(vec3<f32>(0.0), input.position, shown(actor, input.uv_b.y));
    rest.normal = vec3<f32>(0.0, 1.0, 0.0);
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    rest.normal = input.normal;

    let scenery = (actor.flags & FLAG_SCENERY) != 0u;
    var now = posed(actor, frame.time.x, input.uv, rest);
    let banner = (actor.flags & FLAG_BANNER) != 0u;
    let cloth = banner && input.uv_b.x > CLASS_MAIL;
    // A pole seen from far off keeps a pixel or two of width.
    if banner { now.position = now.position * vec3<f32>(actor.cloth * actor.cloth, 1.0, actor.cloth * actor.cloth); }
    var world = mesh_functions::mesh_position_local_to_world(model, vec4<f32>(now.position * select(1.0, actor.unit, banner), 1.0));
    var cloth_normal = vec3<f32>(0.0);
    if cloth {
        let streamed = stream(actor, model[3].xz, input.position, sign(rest.normal.z), frame.time.x);
        world = vec4<f32>(model[3].xyz + streamed.offset, 1.0);
        cloth_normal = streamed.normal;
    }
    // For scenery `health` carries how far a gust moves the tip.
    let bend = select(0.0, actor.health * smoothstep(0.0, 1.0, input.position.y / max(actor.unit, 0.01)), scenery);
    let root = model[3].xz;
    if bend > 0.0 {
        let push = sway(frame, root + input.position.xz * 0.35, 1.0, 0.0, frame.time.x) * bend;
        world = vec4<f32>(world.x + push.x, world.y, world.z + push.y, world.w);
    }
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    out.uv = input.uv;
    out.uv_b = input.uv_b;
    out.color = input.color;

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
    out.world_normal = select(mesh_functions::mesh_normal_local_to_world(normalize(now.normal), instance), cloth_normal, cloth);
    out.world_tangent = input.tangent;
}
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
    let old = posed(actor, frame.time.y, input.uv, rest);
    let old_model = mesh_functions::get_previous_world_from_local(instance);
    var old_world = mesh_functions::mesh_position_local_to_world(old_model, vec4<f32>(old.position * select(1.0, actor.unit, banner), 1.0));
    if cloth { old_world = vec4<f32>(old_model[3].xyz + stream(actor, old_model[3].xz, input.position, 1.0, frame.time.y).offset, 1.0); }
    if bend > 0.0 {
        let push = sway(frame, root + input.position.xz * 0.35, 1.0, 0.0, frame.time.y) * bend;
        old_world = vec4<f32>(old_world.x + push.x, old_world.y, old_world.z + push.y, old_world.w);
    }
    out.previous_world_position = old_world;
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = instance;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(instance, model[3]);
    return out;
}

fn is(kind: f32, wanted: f32) -> f32 {
    return select(0.0, 1.0, abs(kind - wanted) < 0.5);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let e = vec2<f32>(0.0, 1.0);
    return mix(
        mix(mix(hash31(i), hash31(i + e.yxx), u.x), mix(hash31(i + e.xyx), hash31(i + e.yyx), u.x), u.y),
        mix(mix(hash31(i + e.xxy), hash31(i + e.yxy), u.x), mix(hash31(i + e.xyy), hash31(i + e.yyy), u.x), u.y),
        u.z,
    );
}

fn edge(distance: f32, width: f32) -> f32 {
    return 1.0 - smoothstep(-width, width, distance);
}

// Coverage of the realm's device in a unit square: a cross with splayed ends,
// or a roundel around an eight-pointed star.
fn device(p: vec2<f32>, crusader: bool) -> f32 {
    let w = max(fwidth(p.x) + fwidth(p.y), 0.02) * 0.6;
    if crusader {
        let q = abs(p);
        let long = max(q.x, q.y);
        let short = min(q.x, q.y);
        return edge(max(short - (0.10 + 0.16 * long * long), long - 0.78), w);
    }
    let q = abs(p);
    let square = max(q.x, q.y) - 0.40;
    let diamond = (q.x + q.y) * 0.7071 - 0.40;
    let ring = abs(length(p) - 0.72) - 0.07;
    return edge(min(min(square, diamond), ring), w);
}

@if(!PREPASS_PIPELINE || PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let actor = actors[mesh[in.instance_index].tag];
    let kind = in.uv_b.x;
    let scenery = (actor.flags & FLAG_SCENERY) != 0u;
    let crusader = (actor.flags & FLAG_CRUSADER) != 0u;
    let rest = in.world_tangent.xyz;
    let team = unpack4x8unorm(actor.colour).rgb;

    let metal = is(kind, CLASS_METAL);
    let mail = is(kind, CLASS_MAIL);
    let blazon = is(kind, CLASS_BLAZON);
    // What the art leaves unclassed is stone in the country and homespun on men.
    let plain = is(kind, CLASS_STONE);
    let homespun = select(plain, 0.0, scenery);
    let cloth = max(max(is(kind, CLASS_CLOTH), blazon), homespun);
    let skin_ = is(kind, CLASS_SKIN);
    let leather = is(kind, CLASS_LEATHER);
    let timber = is(kind, CLASS_TIMBER);
    let stone = plain - homespun;
    let leaf = is(kind, CLASS_FOLIAGE);

    var color = in.color.rgb;
    let grain_at = select(rest, in.world_position.xyz, scenery);
    let footprint = max(length(dpdx(grain_at)), length(dpdy(grain_at)));
    let close = 1.0 - smoothstep(0.004, 0.02, footprint);
    let broad = noise3(grain_at * 6.0 + actor.seed * 31.0);
    let fine = noise3(grain_at * mix(vec3<f32>(46.0), vec3<f32>(60.0, 7.0, 60.0), max(timber, cloth * 0.6)));

    var roughness = 0.88 - metal * 0.52 - mail * 0.34 - skin_ * 0.28 - leather * 0.18;
    let livery = in.color.a;
    if scenery {
        // The row's colour tints scenery whole.
        color *= team * 2.0;
        color *= 0.88 + 0.24 * broad;
        // A leaf turned from the sun still glows with the light behind it.
        let through = max(-dot(normalize(in.world_normal), frame.sun_direction.xyz), 0.0);
        color = mix(color, color * vec3<f32>(2.1, 1.75, 0.75), leaf * (0.35 + 0.65 * through));
    } else {
        let person = vec3<f32>(actor.seed, fract(actor.seed * 7.13), fract(actor.seed * 13.7));
        // Dye takes the cloth's own light and shade, not its hue.
        let shade = clamp(dot(in.color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)) * 2.6, 0.55, 1.12);
        let faded = mix(team, vec3<f32>(dot(team, vec3<f32>(0.3, 0.6, 0.1))), 0.05 + 0.15 * person.y);
        // Half-dyed cloth is a darker shade of the dye, never a paler one.
        let undyed = color * (0.82 + 0.36 * person.x * (1.0 - metal)) * mix(vec3<f32>(1.0), team * 1.3, livery);
        color = mix(undyed, faded * shade * (0.9 + 0.2 * person.z), livery);
        let gilt = select(vec3<f32>(0.78, 0.60, 0.22), vec3<f32>(0.86, 0.84, 0.76), crusader);
        if blazon > 0.5 {
            color = mix(color, gilt, device(rest.xy, crusader));
            // A dark hem holds the cloth off whatever lies behind it; the
            // company in hand carries a bright one.
            let hem = max(abs(rest.x) - 1.69, abs(rest.y) - 1.25);
            let trim = select(team * 0.12, vec3<f32>(1.0, 0.88, 0.45), (actor.flags & FLAG_CHOSEN) != 0u);
            color = mix(color, trim, smoothstep(-0.26, -0.18, hem));
        } else if livery > 0.5 && cloth > 0.5 {
            let lift = select(0.0, 0.64, (actor.flags & FLAG_MOUNTED) != 0u);
            let chest = vec2<f32>(rest.x, rest.y - 0.715 - lift) / 0.085;
            if max(abs(chest.x), abs(chest.y)) < 1.0 && abs(rest.z) < select(0.3, 0.2, lift > 0.0) {
                color = mix(color, gilt, device(chest, crusader) * 0.92);
            }
        }
        // Road dust climbs from the feet, blood shows on the badly hurt.
        let dust = select(1.0, 0.0, (actor.flags & FLAG_BANNER) != 0u) * smoothstep(0.42, 0.0, rest.y) * (0.35 + 0.4 * broad) * (1.0 - metal * 0.5);
        color = mix(color, vec3<f32>(0.30, 0.235, 0.16), dust * 0.55 * (1.0 - blazon));
        let hurt = smoothstep(0.6, 0.15, actor.health) * smoothstep(0.55, 0.75, broad);
        color = mix(color, vec3<f32>(0.12, 0.012, 0.008), hurt * 0.7);
        roughness -= hurt * 0.3;
    }
    color *= 1.0 + (fine - 0.5) * close * (0.13 * cloth + 0.26 * timber + 0.13 * leather + 0.24 * stone);
    var bump = fine * close * (cloth * 0.0010 + timber * 0.0022 + leather * 0.0010 + stone * 0.0045);
    if mail > 0.5 {
        let weave = vec2<f32>(atan2(rest.z, rest.x) * 0.16 + rest.x * 0.2, rest.y) * 105.0;
        let print = max(length(dpdx(weave)), length(dpdy(weave)));
        let row = floor(weave.y);
        let cell = fract(vec2<f32>(weave.x + row * 0.5, weave.y)) - 0.5;
        let link = (1.0 - smoothstep(0.05, 0.16, abs(length(cell * vec2<f32>(1.0, 1.25)) - 0.34)));
        let keep = 1.0 - smoothstep(0.3, 0.9, print);
        color = mix(vec3<f32>(0.20, 0.215, 0.23), vec3<f32>(0.46, 0.48, 0.50), mix(0.35 + broad * 0.25, link, keep));
        bump += link * keep * 0.004;
    }
    if metal > 0.5 && !scenery {
        color = mix(color, vec3<f32>(0.52, 0.53, 0.54), 0.55) * (0.8 + 0.4 * broad);
        roughness += (fine - 0.4) * 0.25;
    }

    // Mikkelsen 2010: bump from a height's screen derivatives, no tangents.
    let p = in.world_position.xyz;
    let dx = dpdx(p);
    let dy = dpdy(p);
    let r1 = cross(dy, pbr.N);
    let r2 = cross(pbr.N, dx);
    let det = dot(dx, r1);
    if abs(det) > 1e-12 {
        let slope = sign(det) * (dpdx(bump) * r1 + dpdy(bump) * r2);
        pbr.N = normalize(abs(det) * pbr.N - slope);
    }

    let wet = frame.weather.x;
    color *= 1.0 - wet * 0.28 * (1.0 - metal);
    roughness = mix(roughness, roughness * 0.55, wet * 0.7);
    let settled = frame.weather.z * smoothstep(0.55, 0.85, pbr.N.y + (broad - 0.5) * 0.4)
        * smoothstep(-0.5, 0.5, p.y - frame.weather.y) * select(0.45, 1.0, scenery);
    color = mix(color, frame.palette[7].rgb, settled);

    pbr.material.base_color = vec4<f32>(color, 1.0);
    pbr.material.perceptual_roughness = clamp(roughness, 0.18, 1.0);
    pbr.material.metallic = max(metal * 0.85, mail * 0.7) * (1.0 - settled);
    pbr.diffuse_occlusion *= 0.55 + 0.45 * smoothstep(0.0, 0.35, select(rest.y, 1.0, scenery || blazon > 0.5));

    if (actor.flags & (FLAG_OWNED | FLAG_BANNER)) != 0u {
        // Whose man it is must read at night and in blown dust as at noon, so a
        // little of his colour, most of it along his outline, owes the sun nothing.
        let grazing = 1.0 - clamp(dot(pbr.N, pbr.V), 0.0, 1.0);
        let rim = grazing * grazing * smoothstep(-0.2, 0.6, pbr.N.y + 0.35);
        let far = smoothstep(16.0, 60.0, frame.time.w);
        let worn = max(livery, blazon);
        pbr.material.emissive = vec4<f32>(color * worn * mix(0.16, 0.30, far)
            + mix(team, vec3<f32>(1.0, 0.95, 0.85), 0.35) * rim * mix(0.20, 0.34, far) * (1.0 - blazon), 0.0);
    }

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr);
} @else {
    out.color = apply_pbr_lighting(pbr);
    out.color = main_pass_post_lighting_processing(pbr, out.color);
}
    return out;
}
