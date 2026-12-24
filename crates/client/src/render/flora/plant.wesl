import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
import package::render::shaders::lib::{
    frame::FrameParams,
    noise::{hash21, value_noise},
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> frame: FrameParams;
// how far the top sways, how far neighbours differ in colour, gain on leaves
// for the light that shines through them, how round a crown takes its light
@group(constants::MATERIAL_BIND_GROUP) @binding(118) var<uniform> habit: vec4<f32>;

// A crown lit leaf by leaf is noise. Leaves borrow the direction they lie in
// from the trunk, so the whole crown has a sunny side and a shaded one.
fn crown_normal(normal: vec3<f32>, color: vec4<f32>, reach: vec3<f32>, instance: u32) -> vec3<f32> {
    let own = mesh_functions::mesh_normal_local_to_world(normal, instance);
    let leaf = smoothstep(1.0, 1.25, color.g / max(color.r, 0.001));
    let outward = normalize(vec3<f32>(reach.x, 0.35 + length(reach.xz) * 0.55, reach.z));
    return normalize(mix(own, outward, habit.w * leaf));
}

@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let instance = packed.instance_index;
    let input = decompress_vertex(packed, instance);
    let model = mesh_functions::get_world_from_local(instance);
    let root = model[3].xyz;
    var world = (model * vec4<f32>(input.position, 1.0)).xyz;

    let rise = max(world.y - root.y, 0.0);
    let own = hash21(root.xz * 3.7);
    let wind = frame.wind.xy;
    let gust = value_noise(root.xz * 0.11 - wind * frame.time.x * 0.55);
    let sway = frame.wind.z * (0.25 + gust * 0.9) * habit.x;
    let swing = sin(frame.time.x * (1.1 + own * 0.5) + own * 40.0);
    let rustle = sin(frame.time.x * 3.7 + dot(world, vec3<f32>(5.3, 4.1, 6.7))) * 0.018 * sway;
    let bend = rise * rise * 0.035 * sway * (1.0 + swing * 0.45);
    world += vec3<f32>(wind.x * bend + rustle, rustle * 0.6, wind.y * bend + rustle);

    out.position = position_world_to_clip(world);
    out.world_position = vec4<f32>(world, 1.0);
@if(VERTEX_COLORS) {
    // No two trees of a wood are quite the same green.
    let warm = (own - 0.5) * habit.y;
    let light = 1.0 + (hash21(root.zx * 5.1) - 0.5) * habit.y;
    let leaf = smoothstep(1.0, 1.25, input.color.g / max(input.color.r, 0.001));
    // Shade is already blue; blue-green leaves in it stop looking like leaves.
    let sap = vec3<f32>(max(input.color.r, input.color.g * 0.62), input.color.g, min(input.color.b, input.color.g * 0.42));
    let base = mix(input.color.rgb, sap, leaf);
    out.color = vec4<f32>(base * light * mix(1.0, habit.z, leaf) * vec3<f32>(1.0 + warm * 0.9, 1.0 + warm * 0.2, 1.0 - warm * 0.6), input.color.a);
}
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = crown_normal(input.normal, input.color, world - root, instance);
@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = out.world_position;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = instance;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(instance, model[3]);
    return out;
}
