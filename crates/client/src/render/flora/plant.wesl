import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
import package::render::shaders::lib::{
    frame::FrameParams,
    noise::{hash21, interleaved_gradient_noise, value_noise},
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::{
    deferred::functions::deferred_output,
    prepass::io::FragmentOutput,
    render::{mesh_view_bindings::view, pbr_fragment::pbr_input_from_standard_material, pbr_functions::visibility_range_dither},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> frame: FrameParams;
// how far the top sways, how far neighbours differ in colour, gain on leaves
// for the light that shines through them, how round a crown takes its light
@group(constants::MATERIAL_BIND_GROUP) @binding(118) var<uniform> habit: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(119) var crowd_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(120) var crowd_sampler: sampler;

// A crown lit leaf by leaf is noise. Leaves borrow the direction they lie in
// from the trunk, so the whole crown has a sunny side and a shaded one.
fn crown_normal(normal: vec3<f32>, color: vec4<f32>, reach: vec3<f32>, instance: u32) -> vec3<f32> {
    let own = mesh_functions::mesh_normal_local_to_world(normal, instance);
    let outward = normalize(vec3<f32>(reach.x, 0.35 + length(reach.xz) * 0.55, reach.z));
    return normalize(mix(own, outward, habit.w * color.a));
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
    // No two trees of a wood are quite the same green, and a stand of them
    // leans one way together.
    let stand = value_noise(root.xz * 0.045 + 31.7) + value_noise(root.xz * 0.13) * 0.5 - 0.75;
    let warm = (own - 0.5) * habit.y * 0.7 + stand * habit.y * 0.9;
    let light = 1.0 + (hash21(root.zx * 5.1) - 0.5) * habit.y;
    let leaf = input.color.a;
    // Sky light in the shade turns a pure green to emerald.
    let grey = dot(input.color.rgb, vec3<f32>(0.3, 0.6, 0.1));
    let dusty = mix(input.color.rgb, vec3<f32>(1.10, 1.0, 0.72) * grey, 0.14 * leaf);
    let tint = vec3<f32>(1.0 + warm * 0.9, 1.0 + warm * 0.2, 1.0 - warm * 0.6);
    out.color = vec4<f32>(dusty * light * mix(1.0, habit.z, leaf) * tint, root.y);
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

// How much of a leaf has to give way to the soldier it would hide: he stands
// where the line from the eye through the leaf comes down. The foot of the
// plant comes in the alpha of its colour.
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
fn hides_somebody(world: vec3<f32>, foot: f32) -> f32 {
    let eye = view.world_position.xyz;
    let way = world - eye;
    let chest = foot + 0.5;
    if frame.crowd.w == 0.0 || habit.w == 0.0 || world.y < chest || way.y > -0.01 { return 0.0; }
    let ground = eye.xz + way.xz * ((chest - eye.y) / way.y);
    let at = clamp((ground - frame.crowd.xy) * frame.crowd.z, vec2<f32>(0.0), vec2<f32>(1.0));
    return smoothstep(0.05, 0.6, textureSampleLevel(crowd_map, crowd_sampler, at, 0.0).y);
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);
    let grain = interleaved_gradient_noise(in.position.xy + f32(view.frame_count % 32u) * 5.588238);
    if hides_somebody(in.world_position.xyz, in.color.a) * 1.02 > grain { discard; }
    var shown = in;
    shown.color.a = 1.0;
    return deferred_output(shown, pbr_input_from_standard_material(shown, front));
}
