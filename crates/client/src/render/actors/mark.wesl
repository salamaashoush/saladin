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
const PLATE: u32 = 8u;
const UNDERFOOT: u32 = 16u;
// Tiles one pixel covers a tile away, at 1080 lines.
const PIXEL: f32 = 0.00067;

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
        let band = max(mark.wide, away * 0.0042);
        world = centre + along * (at.x - 0.5) * size + vec3<f32>(-along.z, 0.0, along.x) * (at.y - 0.5) * band;
        world.y = world_heights(height_map, world.xz, frame.focus.w).x + 0.04 + away * 0.0006;
        out.shape = vec2<f32>(size / band, band / (away * PIXEL));
    } else {
        // Small rings are filled, so that from high up a company is a patch of
        // colour when its single rings are too fine to draw.
        let band = clamp(away * 0.0044, 0.05, 0.42);
        let angle = at.x * 6.2831853;
        let radius = max(size, band * 0.5);
        let inner = select(radius - band * 0.5, 0.0, size < 1.0 && (mark.flags & DASHED) == 0u);
        let reach = mix(inner, radius + band * 0.5, at.y);
        world = centre + vec3<f32>(sin(angle), 0.0, cos(angle)) * reach;
        // On a wall walk or a deck the ring lies flat; on the ground it drapes.
        let ground = world_heights(height_map, centre.xz, frame.focus.w).x;
        if centre.y - ground < 0.25 {
            world.y = max(world_heights(height_map, world.xz, frame.focus.w).x, world.y - 0.6);
        }
        world.y += 0.03 + away * 0.0006;
        out.shape = vec2<f32>((reach - radius) / (band * 0.5), size);
    }
    out.position = position_world_to_clip(world);
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let mark = marks[mesh[in.instance].tag];
    let tint = unpack4x8unorm(mark.colour).rgb;
    // Not exposed, but the grade lays noon down flatter than midnight.
    let level = mix(0.9, 1.9, smoothstep(50.0, 5000.0, frame.sun_color.w));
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
    let line = (mark.flags & LINE) != 0u;
    // A ring round a man is under his feet, where the grass has lain down, so
    // he covers it as he would anything on the ground.
    let underfoot = (mark.flags & UNDERFOOT) != 0u;
    let hidden = select(1.0, 1.0 - smoothstep(0.06, 0.20, behind), underfoot) * (1.0 - 0.35 * smoothstep(0.03, 0.12, behind)) * (1.0 - smoothstep(0.7, 1.1, behind));
    if (mark.flags & PLATE) != 0u {
        // A field of colour with a firm hem.
        let wide = in.shape.y;
        let away_ = min(min(in.along.y, 1.0 - in.along.y) * wide, min(in.along.x, 1.0 - in.along.x) * wide * in.shape.x);
        let hem = 1.0 - smoothstep(1.2, 2.4, away_);
        let alpha = mix(0.24, 0.85, hem) * smoothstep(0.0, 1.0, away_) * hidden;
        return vec4<f32>(tint * level * alpha, alpha);
    }
    let across = select(abs(in.shape.x), abs(in.along.y - 0.5) * 2.0, line);
    let core = select(0.42, 0.60, line);
    // Dark on both sides of a bright core holds on sand and on turf alike.
    var alpha = (1.0 - smoothstep(0.82, 1.0, across)) * mix(1.0, 0.72, smoothstep(core, core + 0.16, across));
    let rim = smoothstep(core, core + 0.16, across);
    if !line && in.shape.x < 0.0 { alpha = max(alpha, 0.20 * step(in.shape.y, 1.0)); }
    alpha *= hidden;
    if (mark.flags & DASHED) != 0u {
        let count = max(round(in.shape.y * 5.0), 6.0);
        let dash = abs(fract(in.along.x * count - frame.time.x * 0.35) - 0.5) * 2.0;
        alpha *= smoothstep(0.28, 0.40, dash) * 0.8;
    }
    let inside = select(0.0, smoothstep(0.8, 1.0, across), !line && in.shape.x < 0.0 && in.shape.y < 1.0);
    let color = mix(mix(tint, tint * 0.10, rim), tint, inside);
    return vec4<f32>(color * level * alpha, alpha);
}
