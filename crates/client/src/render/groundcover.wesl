import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
import super::trail_field::trail_weight;

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@if(PREPASS_PIPELINE)
import bevy_render::globals::Globals;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_view_bindings::globals,
};

@if(PREPASS_PIPELINE)
@group(0) @binding(1) var<uniform> globals: Globals;

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wind: vec4<f32>;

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

fn bent_normal(local: vec3<f32>, instance: u32, resting: vec3<f32>, growth: f32, remaining: f32) -> vec3<f32> {
    var normal = mesh_functions::mesh_normal_local_to_world(local, instance);
    normal.y /= remaining;
    normal.y -= dot(normal.xz, breeze(resting, globals.time)) * 2.0 * growth * remaining;
    return normalize(normal);
}

@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let instance = packed.instance_index;
    let input = decompress_vertex(packed, instance);
    let model = mesh_functions::get_world_from_local(instance);
    let resting = mesh_functions::mesh_position_local_to_world(model, vec4<f32>(input.position, 1.0));
    let wear = trail_weight(resting.xz, globals.time);
    let remaining = 1.0 - wear * 0.92;
    out.world_position = bend(resting, input.uv, globals.time, wear);
    out.position = position_world_to_clip(out.world_position.xyz);
    out.uv = input.uv;
    out.color = input.color;

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = bent_normal(input.normal, instance, resting.xyz, input.uv.x, remaining);
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
    let previous_model = mesh_functions::get_previous_world_from_local(instance);
    let previous_resting = mesh_functions::mesh_position_local_to_world(previous_model, vec4<f32>(input.position, 1.0));
    let previous_time = globals.time - globals.delta_time;
    out.previous_world_position = bend(previous_resting, input.uv, previous_time, trail_weight(previous_resting.xz, previous_time));
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = instance;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(instance, model[3]);
    return out;
}
