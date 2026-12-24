import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> detail: vec4<f32>;

fn hash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(mix(hash(i), hash(i + vec3<f32>(1.0, 0.0, 0.0)), u.x),
            mix(hash(i + vec3<f32>(0.0, 1.0, 0.0)), hash(i + vec3<f32>(1.0, 1.0, 0.0)), u.x), u.y),
        mix(mix(hash(i + vec3<f32>(0.0, 0.0, 1.0)), hash(i + vec3<f32>(1.0, 0.0, 1.0)), u.x),
            mix(hash(i + vec3<f32>(0.0, 1.0, 1.0)), hash(i + vec3<f32>(1.0, 1.0, 1.0)), u.x), u.y), u.z);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xyz;
    let normal = normalize(in.world_normal);
    let pixel = max(max(fwidth(p.x), fwidth(p.y)), fwidth(p.z));
    let fade = 1.0 - smoothstep(0.015, 0.075, pixel);
    var surface = 0.0;
@if(VERTEX_UVS_B) {
    // UV1.x carries the Blender material class.
    surface = in.uv_b.x;
}
    let wood = step(0.5, surface) * (1.0 - step(1.5, surface));
    let mail = step(5.5, surface) * (1.0 - step(6.5, surface));
    let metal = step(1.5, surface) * (1.0 - step(2.5, surface)) + mail;
    let cloth = step(2.5, surface) * (1.0 - step(3.5, surface));
    let skin = step(3.5, surface) * (1.0 - step(4.5, surface));
    let leather = step(4.5, surface) * (1.0 - step(5.5, surface));
    let stone = 1.0 - max(max(max(wood, metal), cloth), max(skin, leather));
    var links = 0.0;
    var mail_fade = 0.0;
@if(VERTEX_UVS_A) {
    let weave = in.uv * 96.0;
    let footprint = max(length(dpdx(weave)), length(dpdy(weave)));
    mail_fade = (1.0 - smoothstep(0.35, 1.1, footprint)) * mail;
    let offset = fract(floor(weave.y) * 0.5);
    let cell = fract(weave + vec2<f32>(offset, 0.0)) - 0.5;
    let radius = length(cell * vec2<f32>(1.0, 1.3));
    let antialias = max(fwidth(radius), 0.025);
    links = 1.0 - smoothstep(0.07 - antialias, 0.07 + antialias, abs(radius - 0.33));
}
    let grain_pos = mix(p * 19.0, p * vec3<f32>(28.0, 2.0, 28.0), wood);
    let broad = noise(p * 3.4);
    let grain = noise(grain_pos);
    let pores = smoothstep(0.62, 0.84, grain);
    let worn = (broad - 0.5) * detail.x * stone + (grain - 0.5) * detail.y * wood;
    pbr.material.base_color = vec4<f32>(pbr.material.base_color.rgb * (1.0 + worn - pores * 0.1 * stone * fade + (links - 0.4) * mail_fade * 0.24), pbr.material.base_color.a);
    pbr.material.perceptual_roughness = clamp(0.86 + broad * 0.1 - metal * 0.58 + cloth * 0.03 - skin * 0.25 - leather * 0.1 + mail * 0.24, 0.25, 1.0);
    pbr.material.metallic = metal * 0.8;
    let height = (grain * 0.025 + broad * 0.01) * (stone + wood * 0.7 + cloth * 0.25 + leather * 0.12 + skin * 0.025) * fade + links * mail_fade * 0.002;
    let dpdx_p = dpdx(p);
    let dpdy_p = dpdy(p);
    let r1 = cross(dpdy_p, normal);
    let r2 = cross(normal, dpdx_p);
    let determinant = dot(dpdx_p, r1);
    let gradient = sign(determinant) * (dpdx(height) * r1 + dpdy(height) * r2);
    if abs(determinant) > 0.0000000001 {
        pbr.N = normalize(abs(determinant) * pbr.N - gradient * detail.z);
    }
    pbr.material.base_color = alpha_discard(pbr.material.flags, pbr.material.alpha_cutoff, pbr.material.base_color);
    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr);
} @else {
    out.color = apply_pbr_lighting(pbr);
    out.color = main_pass_post_lighting_processing(pbr, out.color);
}
    return out;
}
