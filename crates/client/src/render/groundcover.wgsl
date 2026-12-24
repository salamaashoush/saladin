#import bevy_pbr::{
    mesh_functions,
    view_transformations::position_world_to_clip,
}
#import "embedded://saladin_client/render/trail_field.wgsl"::trail_weight
#ifdef PREPASS_PIPELINE
#import bevy_pbr::prepass_io::{Vertex, VertexOutput}
#import bevy_render::globals::Globals
@group(0) @binding(1) var<uniform> globals: Globals;
#else
#import bevy_pbr::forward_io::{Vertex, VertexOutput}
#import bevy_pbr::mesh_view_bindings::globals
#endif

@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> wind: vec4<f32>;

fn breeze(position: vec3<f32>, time: f32) -> vec2<f32> {
    // Integer cycles preserve motion across the Globals clock's one-hour wrap.
    let phase = time * (6.28318530718 / 3600.0);
    let wave = sin(dot(position.xz, vec2<f32>(0.31, 0.17)) - phase * wind.y);
    let flutter = sin(dot(position.xz, vec2<f32>(1.7, -1.1)) + phase * 1490.0);
    let gust = 0.65 + 0.35 * sin(dot(position.xz, vec2<f32>(0.043, 0.027)) - phase * 264.0);
    return normalize(wind.zw) * wind.x * gust * (wave * 0.8 + flutter * 0.2);
}

fn bend(position: vec4<f32>, growth: vec2<f32>, time: f32, wear: f32) -> vec4<f32> {
    let remaining = 1.0 - wear * 0.92;
    let offset = breeze(position.xyz, time) * growth.x * growth.x * growth.y * remaining;
    let lowered = growth.x * growth.y * (1.0 - remaining);
    return position + vec4<f32>(offset.x, -lowered - dot(offset, offset) / max(2.0 * growth.y, 0.01), offset.y, 0.0);
}

@vertex
fn vertex(input: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let model = mesh_functions::get_world_from_local(input.instance_index);
    let resting = mesh_functions::mesh_position_local_to_world(model, vec4<f32>(input.position, 1.0));
    let wear = trail_weight(resting.xz, globals.time);
    let remaining = 1.0 - wear * 0.92;
    out.world_position = bend(resting, input.uv, globals.time, wear);
    out.position = position_world_to_clip(out.world_position.xyz);
    out.uv = input.uv;
    out.color = input.color;

#ifdef PREPASS_PIPELINE
#ifdef UNCLIPPED_DEPTH_ORTHO_EMULATION
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
#endif
#ifdef NORMAL_PREPASS_OR_DEFERRED_PREPASS
    var normal = mesh_functions::mesh_normal_local_to_world(input.normal, input.instance_index);
    normal.y /= remaining;
    normal.y -= dot(normal.xz, breeze(resting.xyz, globals.time)) * 2.0 * input.uv.x * remaining;
    out.world_normal = normalize(normal);
#endif
#ifdef MOTION_VECTOR_PREPASS
    let previous_model = mesh_functions::get_previous_world_from_local(input.instance_index);
    let previous_resting = mesh_functions::mesh_position_local_to_world(previous_model, vec4<f32>(input.position, 1.0));
    let previous_time = globals.time - globals.delta_time;
    out.previous_world_position = bend(previous_resting, input.uv, previous_time, trail_weight(previous_resting.xz, previous_time));
#endif
#else
    var normal = mesh_functions::mesh_normal_local_to_world(input.normal, input.instance_index);
    normal.y /= remaining;
    normal.y -= dot(normal.xz, breeze(resting.xyz, globals.time)) * 2.0 * input.uv.x * remaining;
    out.world_normal = normalize(normal);
#endif
#ifdef VERTEX_OUTPUT_INSTANCE_INDEX
    out.instance_index = input.instance_index;
#endif
#ifdef VISIBILITY_RANGE_DITHER
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(input.instance_index, model[3]);
#endif
    return out;
}
