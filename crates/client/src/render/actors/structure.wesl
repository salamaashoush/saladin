// Buildings: baked textures plus everything one instance adds to its type,
// owner's colour, building progress, damage, fire, weather, moving parts.

import bevy_pbr::render::{
    mesh_bindings::mesh,
    mesh_functions,
    mesh_view_bindings::view,
    pbr_bindings,
    pbr_fragment::pbr_input_from_standard_material,
    view_transformations::position_world_to_clip,
};
import package::render::shaders::lib::{
    frame::FrameParams,
    noise::hash31,
};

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

struct Structure {
    colour: u32,
    flags: u32,
    seed: f32,
    // share built, 1 once finished
    built: f32,
    // share of its health gone, and how fiercely it burns
    damage: f32,
    fire: f32,
    // height of the wall head, half the footprint
    head: f32,
    reach: f32,
    // open share before, now, when it changed, how long it takes
    gate: vec4<f32>,
    // cycles gone at start, start, cycles per second; how far it has fallen in
    turn: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> frame: FrameParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<storage, read> structures: array<Structure>;

const FLAG_PLAN: u32 = 1u;
const FLAG_LAID: u32 = 2u;
// How much of the walls a marked-out building shows.
const COURSE: f32 = 0.16;
// Exposed radiance of a well lit room seen from without.
const LAMP: f32 = 1.5;

const PART_LEAF_LEFT: f32 = 1.0;
const PART_LEAF_RIGHT: f32 = 2.0;
const PART_SAILS: f32 = 3.0;
const PART_TURNTABLE: f32 = 4.0;

fn since(start: f32, seconds: f32) -> f32 {
    let gone = seconds - start;
    return select(gone, gone + 3600.0, gone < -1800.0);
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

fn about_y(p: vec3<f32>, angle: f32) -> vec3<f32> {
    let s = sin(angle);
    let c = cos(angle);
    return vec3<f32>(p.x * c + p.z * s, p.y, p.z * c - p.x * s);
}

fn about_z(p: vec3<f32>, angle: f32) -> vec3<f32> {
    let s = sin(angle);
    let c = cos(angle);
    return vec3<f32>(p.x * c - p.y * s, p.x * s + p.y * c, p.z);
}

// Turns a moving part; `pivot.w` says which kind it is.
fn swung(row: Structure, pivot: vec4<f32>, p: vec3<f32>, seconds: f32) -> vec3<f32> {
    if pivot.w < 0.5 { return p; }
    let part = floor(pivot.w + 0.5);
    if part <= PART_LEAF_RIGHT {
        let open = mix(row.gate.x, row.gate.y, smoothstep(0.0, 1.0, since(row.gate.z, seconds) / row.gate.w));
        let angle = 1.5707963 * open * select(-1.0, 1.0, part == PART_LEAF_LEFT);
        return about_y(p, angle);
    }
    let angle = 6.2831853 * fract(row.turn.x + since(row.turn.y, seconds) * row.turn.z);
    if part == PART_SAILS { return about_z(p, angle); }
    return about_y(p, angle);
}

fn placed(row: Structure, pivot: vec4<f32>, p: vec3<f32>, seconds: f32) -> vec3<f32> {
    if pivot.w < 0.5 { return p; }
    return swung(row, pivot, p - pivot.xyz, seconds) + pivot.xyz;
}

@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let instance = packed.instance_index;
    let input = decompress_vertex(packed, instance);
    let row = structures[mesh[instance].tag];
    let model = mesh_functions::get_world_from_local(instance);
    let local = placed(row, input.color, input.position, frame.time.x);
    out.world_position = mesh_functions::mesh_position_local_to_world(model, vec4<f32>(local, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
    out.uv = input.uv;
    // Height above the foot before anything moved.
    out.uv_b = vec2<f32>(input.position.y, 0.0);
    out.color = vec4<f32>(1.0);

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
    let normal = swung(row, vec4<f32>(0.0, 0.0, 0.0, input.color.w), input.normal, frame.time.x);
    let tangent = swung(row, vec4<f32>(0.0, 0.0, 0.0, input.color.w), input.tangent.xyz, frame.time.x);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(normal, instance);
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(model, vec4<f32>(tangent, input.tangent.w), instance);
}
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
    let old_model = mesh_functions::get_previous_world_from_local(instance);
    let old = placed(row, input.color, input.position, frame.time.y);
    out.previous_world_position = mesh_functions::mesh_position_local_to_world(old_model, vec4<f32>(old, 1.0));
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = instance;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(instance, model[3]);
    return out;
}

// Where a point lies on its own mesh, however the building leans.
fn on_mesh(instance: u32, world: vec3<f32>) -> vec3<f32> {
    let m = mesh_functions::get_world_from_local(instance);
    let d = world - m[3].xyz;
    return vec3<f32>(dot(d, m[0].xyz), dot(d, m[1].xyz), dot(d, m[2].xyz)) / dot(m[0].xyz, m[0].xyz);
}

// True where this instance has no wall: not built yet, or knocked out.
fn missing(row: Structure, instance: u32, world: vec3<f32>, height: f32, pixel: vec2<f32>) -> bool {
    if (row.flags & FLAG_PLAN) != 0u { return false; }
    if (row.flags & FLAG_LAID) != 0u {
        // The rest stands over its first course as a thin veil, so that a wall
        // yet to be built is still seen among trees.
        let cell = vec2<u32>(pixel) % 2u;
        return height > COURSE && cell.x == 0u && cell.y == 0u;
    }
    if row.turn.w > 0.0 {
        // Its head breaks off in ragged blocks; what is under them goes down whole.
        let p = on_mesh(instance, world) + (noise3(world * 5.0) - 0.5) * 0.05;
        let course = floor(p.y / 0.15);
        let block = floor(vec3<f32>(p.x / 0.28 + course * 0.5, course, p.z / 0.28 + course * 0.5));
        let ragged = hash31(block + row.seed * 97.0) * 0.30 + noise3(vec3<f32>(p.xz * 1.7, row.seed * 31.0)) * 0.9;
        if height > row.head * 1.05 - ragged * smoothstep(0.0, 0.12, row.turn.w) - row.head * 0.4 * row.turn.w { return true; }
    }
    if row.built < 1.0 {
        // Courses go up a few stones at a time, never as a level cut.
        let course = floor(height / 0.075);
        let stone = floor(vec3<f32>(world.x / 0.17 + course * 0.5, course, world.z / 0.17 + course * 0.5));
        let ragged = hash31(stone) * 0.17 + noise3(vec3<f32>(world.xz * 0.9, row.seed * 9.0)) * 0.3;
        return height > row.built * (row.head + 0.45) - ragged + 0.04;
    }
    if row.damage > 0.45 {
        let bite = noise3(world * 2.6 + row.seed * 23.0) * 0.72 + noise3(world * 7.0) * 0.28;
        let high = smoothstep(0.18, 1.0, height / row.head);
        return bite > 1.18 - (row.damage - 0.45) * (0.45 + 0.75 * high);
    }
    return false;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    if missing(structures[mesh[in.instance_index].tag], in.instance_index, in.world_position.xyz, in.uv_b.x, in.position.xy) { discard; }
}

@if(!PREPASS_PIPELINE || PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let row = structures[mesh[in.instance_index].tag];
    let world = in.world_position.xyz;
    let height = in.uv_b.x;
@if(MAY_DISCARD) {
    if missing(row, in.instance_index, world, height, in.position.xy) { discard; }
}
    var pbr = pbr_input_from_standard_material(in, is_front);
    let mask = pbr.material.base_color.a;
    var color = pbr.material.base_color.rgb;
    let pale = smoothstep(0.07, 0.20, dot(color, vec3<f32>(0.2126, 0.7152, 0.0722)));
    var roughness = pbr.material.perceptual_roughness;
    let broad = noise3(world * 1.7 + row.seed * 11.0);
    let mid = noise3(world * 6.3);
    let fine = noise3(world * 23.0);

    // Dyed cloth and painted shields keep the shading that was baked in.
    let team = unpack4x8unorm(row.colour).rgb;
    let shade = clamp(dot(color, vec3<f32>(0.2126, 0.7152, 0.0722)) * 2.2, 0.35, 1.25);
    color = mix(color, team * shade, mask);

    // No two of a kind weather alike.
    color *= mix(vec3<f32>(0.90, 0.92, 0.95), vec3<f32>(1.08, 1.03, 0.95), row.seed) * (0.90 + 0.20 * broad);
    let splash = smoothstep(0.42, 0.0, height + (mid - 0.5) * 0.24) * (1.0 - mask);
    color = mix(color, color * vec3<f32>(0.62, 0.55, 0.46), splash * 0.7);
    pbr.diffuse_occlusion *= 0.62 + 0.38 * smoothstep(0.0, 0.22, height);

    let inside = !is_front;
    if inside {
        // Rubble core and bare timber, seen only where the skin is gone.
        color = mix(vec3<f32>(0.25, 0.20, 0.15), vec3<f32>(0.42, 0.36, 0.28), fine) * (0.55 + 0.5 * mid);
        roughness = 0.95;
    }
    if row.built < 1.0 {
        // Fresh mortar near the working edge.
        let edge = smoothstep(0.45, 0.0, row.built * (row.head + 0.45) - height);
        color = mix(color, color * 1.18 + 0.03, edge * 0.6);
    }

    let hurt = row.damage;
    let soot = smoothstep(1.05 - hurt * 0.75, 1.25 - hurt * 0.55, broad * 0.75 + height / max(row.head, 0.1) * 0.45);
    let crack = smoothstep(0.030, 0.0, abs(noise3(world * 4.1 + row.seed * 5.0) - 0.5)) * smoothstep(0.25, 0.7, hurt);
    color = mix(color, vec3<f32>(0.030, 0.026, 0.024), clamp(soot * hurt * 1.35 + crack * 0.7, 0.0, 0.93));
    var glow = vec3<f32>(0.0);
    var plan = vec3<f32>(0.0);
    if row.fire > 0.0 {
        // Stone and plaster blacken; timber glows along its cracks as well.
        let breath = 0.75 + 0.25 * sin(frame.time.x * 3.1 + broad * 20.0);
        let crackle = noise3(world * vec3<f32>(17.0, 9.0, 17.0) - vec3<f32>(0.0, frame.time.x * 0.12, 0.0));
        let seat = smoothstep(0.52, 0.80, noise3(world * 3.1 + row.seed * 41.0 + frame.time.x * 0.05));
        let vein = smoothstep(0.045, 0.0, abs(crackle - 0.5)) * seat;
        let char_ = clamp(row.fire * 1.3 * smoothstep(0.35, 0.75, broad + height * 0.18), 0.0, 1.0);
        color = mix(color, vec3<f32>(0.022, 0.018, 0.016), char_ * 0.85);
        glow = mix(vec3<f32>(1.0, 0.12, 0.01), vec3<f32>(1.0, 0.30, 0.04), vein) * vein * smoothstep(0.35, 0.9, char_) * breath * 1300.0 * (1.0 - pale);
    }
    let veiled = (row.flags & FLAG_LAID) != 0u && height > COURSE;
    if (row.flags & FLAG_PLAN) != 0u || veiled {
        // An architect's drawing: walls, roofs and openings keep their light
        // and shade, lit from one side whatever the hour, in a single ink.
        let paint = dot(pbr.material.base_color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        let lit = 0.30 + 0.70 * clamp(dot(pbr.N, normalize(vec3<f32>(0.25, 0.75, 0.60))), 0.0, 1.0);
        // Dark timber must read as well as pale stone, so paint only shades it.
        let hollow = pbr.diffuse_occlusion.g;
        let tone = clamp(lit * mix(0.80, 1.25, smoothstep(0.01, 0.55, paint)) * mix(0.45, 1.0, hollow), 0.0, 1.25);
        let edge = pow(1.0 - clamp(dot(pbr.N, pbr.V), 0.0, 1.0), 3.0);
        let ink = mix(team * 0.22, mix(team, vec3<f32>(1.0, 0.97, 0.86), 0.38), smoothstep(0.12, 1.0, tone));
        color = vec3<f32>(0.0);
        plan = ink * select(1.0, 1.15, veiled) + team * edge * 0.35;
        roughness = 1.0;
    }

    if (row.flags & FLAG_LAID) != 0u && !veiled {
        // Limewash over the first course, with a line of the owner's dye on it.
        let dyed = smoothstep(COURSE - 0.05, COURSE - 0.03, height);
        color = mix(vec3<f32>(0.70, 0.66, 0.57) * (0.80 + 0.25 * mid), team, dyed * 0.85);
        pbr.diffuse_occlusion = vec3<f32>(1.0);
        roughness = 0.95;
    }

    // Lamplight behind the openings of whoever lives here, a little apart in time
    // from house to house. The eye that has got used to a red sky sees it as orange still.
    let lamps = smoothstep(row.seed * 0.5, row.seed * 0.5 + 0.5, frame.air.w);
    if lamps > 0.0 && row.built >= 1.0 && row.flags == 0u && row.turn.w == 0.0 && !inside {
        let room = textureSampleBias(pbr_bindings::metallic_roughness_texture, pbr_bindings::metallic_roughness_sampler, in.uv, view.mip_bias).a;
        let flicker = 0.93 + 0.07 * sin(frame.time.x * 5.3 + row.seed * 60.0 + broad * 9.0);
        let upright = smoothstep(0.75, 0.45, abs(pbr.N.y));
        plan += mix(vec3<f32>(1.0, 0.30, 0.05), vec3<f32>(1.0, 0.48, 0.13), room) * room * upright * lamps * flicker * LAMP * (1.0 - hurt)
            / frame.balance.rgb;
    }

    let up = pbr.N.y;
    let wet = frame.weather.x;
    color *= 1.0 - wet * 0.30;
    roughness = mix(roughness, roughness * mix(0.62, 0.30, smoothstep(0.6, 0.95, up)), wet * 0.8);
    let snow = frame.weather.z * smoothstep(0.45, 0.75, up + (mid - 0.5) * 0.35)
        * smoothstep(-0.5, 0.5, world.y - frame.weather.y) * (1.0 - clamp(row.fire * 2.0, 0.0, 1.0));
    color = mix(color, frame.palette[7].rgb, snow);
    roughness = mix(roughness, 0.75, snow);

    pbr.material.base_color = vec4<f32>(color, 1.0);
    pbr.material.perceptual_roughness = clamp(roughness, 0.12, 1.0);
    pbr.material.metallic *= 1.0 - max(snow, soot * hurt);
    // The G-buffer stores this as already exposed.
    pbr.material.emissive = vec4<f32>(glow * view.exposure + plan, 0.0);

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr);
} @else {
    out.color = apply_pbr_lighting(pbr);
    out.color = main_pass_post_lighting_processing(pbr, out.color);
}
    return out;
}
