// Rings and strokes on the ground and bars in the air, all from one strip of
// quads.

import bevy_pbr::render::{
    mesh_bindings::mesh,
    mesh_functions,
    mesh_view_bindings::view,
    view_transformations::{depth_ndc_to_view_z, position_world_to_clip},
};
import bevy_pbr::prepass::utils::prepass_depth;
import package::render::shaders::lib::{frame::FrameParams, world::world_heights};

struct Mark {
    colour: u32,
    flags: u32,
    value: f32,
    wide: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> frame: FrameParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var height_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<storage, read> marks: array<Mark>;

const DASHED: u32 = 1u;
const BAR: u32 = 2u;
const LINE: u32 = 4u;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) along: vec2<f32>,
    @location(1) shape: vec2<f32>,
    @location(2) @interpolate(flat) instance: u32,
}

@vertex
fn vertex(
    @builtin(instance_index) instance: u32,
    @location(0) at: vec3<f32>,
) -> Out {
    var out: Out;
    let mark = marks[mesh[instance].tag];
    let model = mesh_functions::get_world_from_local(instance);
    let centre = model[3].xyz;
    let size = length(model[0].xyz);
    let away = distance(centre, view.world_position);
    out.instance = instance;
    out.along = at.xy;
    var world: vec3<f32>;
    if (mark.flags & BAR) != 0u {
        let right = view.world_from_view[0].xyz;
        let up = view.world_from_view[1].xyz;
        let tall = clamp(away * 0.0042, 0.035, 0.16);
        world = centre + right * (at.x - 0.5) * size + up * (at.y - 0.5) * tall;
        out.shape = vec2<f32>(size / tall, 0.0);
    } else if (mark.flags & LINE) != 0u {
        let along = normalize(model[0].xyz);
        let band = max(mark.wide, away * 0.0016);
        world = centre + along * (at.x - 0.5) * size + vec3<f32>(-along.z, 0.0, along.x) * (at.y - 0.5) * band;
        world.y = world_heights(height_map, world.xz, frame.focus.w).x + 0.04 + away * 0.0006;
        out.shape = vec2<f32>(size / band, 0.0);
    } else {
        let band = clamp(away * 0.0024, 0.022, 0.14);
        let angle = at.x * 6.2831853;
        let reach = size + (at.y - 0.5) * band;
        world = centre + vec3<f32>(sin(angle), 0.0, cos(angle)) * reach;
        // On a wall walk or a deck the ring lies flat; on the ground it drapes.
        let ground = world_heights(height_map, centre.xz, frame.focus.w).x;
        if centre.y - ground < 0.25 {
            world.y = max(world_heights(height_map, world.xz, frame.focus.w).x, world.y - 0.6);
        }
        world.y += 0.03 + away * 0.0006;
        out.shape = vec2<f32>(6.2831853 * size / band, size);
    }
    out.position = position_world_to_clip(world);
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let mark = marks[mesh[in.instance].tag];
    let tint = unpack4x8unorm(mark.colour).rgb;
    // Not exposed: a mark reads the same at noon and at midnight.
    let level = 0.9;
    // How far beyond the nearest thing drawn here this lies.
    let behind = depth_ndc_to_view_z(prepass_depth(in.position, 0u)) - depth_ndc_to_view_z(in.position.z);
    if (mark.flags & BAR) != 0u {
        let edge = vec2<f32>(min(in.along.x, 1.0 - in.along.x) * in.shape.x, min(in.along.y, 1.0 - in.along.y));
        let frame_ = 1.0 - smoothstep(0.10, 0.20, min(edge.x, edge.y));
        let soft = fwidth(in.along.x) + 1e-4;
        let full = 1.0 - smoothstep(-soft, soft, in.along.x - mark.value);
        let gloss = 0.82 + 0.36 * smoothstep(0.35, 0.75, in.along.y);
        var color = mix(vec3<f32>(0.035, 0.028, 0.022), tint * gloss, full);
        color = mix(color, vec3<f32>(0.02, 0.016, 0.012), frame_);
        let alpha = 0.92 * (1.0 - smoothstep(2.0, 3.0, behind));
        return vec4<f32>(color * level * alpha, alpha);
    }
    let across = abs(in.along.y - 0.5) * 2.0;
    var alpha = 1.0 - smoothstep(0.55, 0.95, across);
    alpha *= (1.0 - 0.35 * smoothstep(0.03, 0.12, behind)) * (1.0 - smoothstep(0.7, 1.1, behind));
    let rim = smoothstep(0.35, 0.6, across);
    if (mark.flags & DASHED) != 0u {
        let count = max(round(in.shape.y * 5.0), 6.0);
        let dash = abs(fract(in.along.x * count - frame.time.x * 0.35) - 0.5) * 2.0;
        alpha *= smoothstep(0.28, 0.40, dash) * 0.8;
    }
    let color = mix(tint, tint * 0.25, rim);
    return vec4<f32>(color * level * alpha, alpha * 0.9);
}
