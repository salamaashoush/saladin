import bevy_pbr::render::{
    mesh_functions,
    pbr_types,
    pbr_fragment::pbr_input_from_standard_material,
    view_transformations::position_world_to_clip,
};
import package::render::ground::tone::{country, crowd_at, herbage, land_at, sheep_track};
import package::render::shaders::lib::{
    material::{drawn_height_at, frame, map_sampler, relief_at, site_at, stamps_at, water_at},
    noise::{hash22, value_noise},
    world::world_map,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

// thick, tall, grain, flowers
@group(constants::MATERIAL_BIND_GROUP) @binding(117) var sward_map: texture_2d<f32>;

const TALL: f32 = 0.8;
const ROW: f32 = 0.26;
// Blades of the closest mesh to each one of the next.
const UNDERGROWTH: f32 = 3.4;

// Each vertex carries its blade's foot in x and z, its place up the blade in y,
// its side (-1 or 1) and its blade's rank in uv, and the blade's own two draws
// in uv_b.
@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let instance = packed.instance_index;
    let input = decompress_vertex(packed, instance);
    let model = mesh_functions::get_world_from_local(instance);
    var foot = (model * vec4<f32>(input.position.x, 0.0, input.position.z, 1.0)).xz;
    let up = input.position.y;
    let side = input.uv.x;
    let rank = input.uv.y;
    let draw = input.uv_b;

    // Stands end on a frayed line, never on the tile's edge.
    let fray = (vec2<f32>(value_noise(foot * 0.9), value_noise(foot * 0.9 + 31.7)) - 0.5) * 1.1;
    let sward = world_map(sward_map, map_sampler, foot + fray, frame.focus.w);
    let grain = step(0.45, sward.z);
    // Grain stands in the rows its field was ploughed in.
    let site = site_at(foot);
    let bearing = site.furrow;
    let across_rows = vec2<f32>(-sin(bearing), cos(bearing));
    let row = dot(foot, across_rows);
    foot += across_rows * ((floor(row / ROW) + 0.5 + (draw.x - 0.5) * 0.35) * ROW - row) * grain;

    let relief = relief_at(foot);
    let water = water_at(foot);
    let marks = stamps_at(foot);
    let road = land_at(foot).road;
    let clump = value_noise(foot * 0.75 + 11.0);
    let trodden = max(smoothstep(0.04, 0.45, marks.wear), max(smoothstep(0.05, 0.25, marks.apron), smoothstep(0.05, 0.4, marks.scorch)));
    let reeds = step(0.6, sward.y);
    var thick = sward.x * mix(0.55 + clump * 0.75, 1.0, grain);
    thick *= 1.0 - trodden;
    thick *= 1.0 - smoothstep(-0.55, -0.05, road + (draw.y - 0.5) * 0.5);
    thick *= smoothstep(0.80, 0.90, relief.normal.y);
    thick *= 1.0 - smoothstep(0.20, 0.65, -site.verge + (draw.y - 0.5) * 0.4) * 0.9;
    thick *= smoothstep(mix(0.12, -0.55, reeds), mix(0.45, -0.25, reeds), water.shore);
    let view = frame.time.w;
    let herbs = herbage(foot);
    if thick > rank && grain < 0.5 { thick *= 1.0 - sheep_track(foot) * 0.9; }
    // From high up single tufts are too small to see and too many to rest the
    // eye on; what is left stands in drifts several tiles across.
    let high = smoothstep(18.0, 40.0, view);
    let drifts = smoothstep(0.38, 0.72, value_noise(foot * 0.16 + 5.0) * 0.6 + value_noise(foot * 0.43 + 27.0) * 0.4);
    thick *= mix(1.0, mix(0.10 + drifts * 0.62, 0.40, grain), high);
    // Among the men the sward is finer than a tuft: thin blades, with more and
    // shorter ones between them, whose ranks run on past one.
    let near = smoothstep(9.0, 5.0, view) * smoothstep(17.0, 11.0, distance(foot, frame.focus.xz));
    let extra = max(rank - 1.0, 0.0) / (UNDERGROWTH - 1.0);
    let standing = select((rank < thick), (extra < thick * near), (rank > 1.0));
    let stand = 1.0 - smoothstep(58.0, 74.0, view);

    let base = vec3<f32>(foot.x, drawn_height_at(foot), foot.y);
    let turn = draw.x * 6.2831853;
    let facing = vec2<f32>(cos(turn), sin(turn));
    var tall = sward.y * TALL * mix(0.55 + draw.y * 0.7, 0.86 + draw.y * 0.24, grain) * mix(0.75 + clump * 0.5, 1.0, grain) * stand;
    tall *= 1.0 - trodden * 0.6;
    tall *= mix(mix(0.48, 1.38, herbs.long), 1.0, max(grain, reeds));
    let pressed = smoothstep(0.05, 0.55, crowd_at(foot));
    tall *= 1.0 - pressed * 0.82;
    tall *= mix(1.0, 0.45 + 0.4 * fract(draw.y * 7.3), step(1.0, rank));
    if !standing || tall < 0.015 { tall = 0.0; }

    // Gusts cross the field as waves; each blade shivers in its own time.
    let wind = frame.wind.xy;
    let gust = value_noise(foot * 0.11 - wind * frame.time.x * 0.55);
    let shiver = sin(frame.time.x * (2.6 + draw.y * 1.8) + draw.x * 40.0) * 0.12;
    let press = frame.wind.z * (0.18 + gust * gust * 1.1 + shiver);
    let lean = facing * mix(0.30, 0.10, grain) * (0.4 + draw.y) + wind * press * mix(1.0, 0.75, grain);
    let bow = up * up * tall;
    var world = base + vec3<f32>(lean.x * bow, up * tall * (1.0 - 0.28 * dot(lean, lean) * up), lean.y * bow);

    // A blade is never thinner than a pixel and a bit, or it only sparkles.
    let ear = grain * smoothstep(0.55, 0.75, up) * (1.0 - smoothstep(0.93, 1.0, up));
    let flower = step(1.0 - sward.w * (0.25 + herbs.bloom * 9.0), fract(draw.x * 13.7)) * smoothstep(0.82, 0.90, up);
    let pixel = view / 760.0;
    let slim = mix(1.0 - up * up * 0.9, 0.35 + ear * 1.3, grain) + flower * mix(2.6, 1.7, near);
    let width = max(mix(mix(0.036, 0.015, near), 0.026, grain) * slim, pixel * 0.62 * step(up, 0.98)) * step(0.0001, tall);
    let across = normalize(cross(vec3<f32>(facing.x, 0.0, facing.y), vec3<f32>(0.0, 1.0, 0.0)));
    world += across * side * width;

    out.position = position_world_to_clip(world);
    out.world_position = vec4<f32>(world, 1.0);
    // Grass takes the light the ground under it takes, a little softened by
    // the way each blade faces.
    let away = vec3<f32>(facing.x, 0.0, facing.y) * 0.32 + across * side * 0.25;
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = normalize(relief.normal + away);
    out.uv = vec2<f32>(up, draw.y);
    out.uv_b = vec2<f32>(flower, ear);
@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = out.world_position;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = instance;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = 0;
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    // The normal belongs to the field, so both faces of a blade share it.
    var pbr = pbr_input_from_standard_material(in, true);
    let up = in.uv.x;
    let ground = country(in.world_position.xz).color;
    // Dark at the foot where the light does not reach, bright at the tip where
    // it shines through.
    var color = ground * mix(0.40, 1.34, smoothstep(0.0, 0.95, up)) * (0.84 + in.uv.y * 0.32);
    color = mix(color, color * vec3<f32>(1.16, 1.06, 0.72), up * 0.35 * in.uv.y);
    color = mix(color, vec3<f32>(0.66, 0.45, 0.14), in.uv_b.y * 0.55);
    if in.uv_b.x > 0.5 {
        // A few strangers stand in every drift.
        color = herbage(in.world_position.xz).petal;
        if in.uv.y > 0.67 { color = vec3<f32>(0.80, 0.77, 0.70); }
    }
    pbr.material.base_color = vec4<f32>(color, 1.0);
    pbr.material.perceptual_roughness = 0.82;
    pbr.material.reflectance = vec3<f32>(0.25);
    pbr.N = normalize(in.world_normal);

    var out: FragmentOutput;
    @if(PREPASS_PIPELINE) {
        out = deferred_output(in, pbr);
    } @else {
        out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    }
    return out;
}
