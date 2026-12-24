import bevy_pbr::render::{pbr_types, pbr_fragment::pbr_input_from_standard_material};
import super::evaluate::evaluate_ground;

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

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, front);
    let world = in.world_position.xyz;
    let ground = evaluate_ground(world, normalize(in.world_normal), dpdx(world), dpdy(world));
    pbr.material.base_color = vec4<f32>(ground.albedo, 1.0);
    pbr.material.perceptual_roughness = ground.roughness;
    pbr.diffuse_occlusion = min(pbr.diffuse_occlusion, vec3<f32>(ground.occlusion));
    pbr.specular_occlusion = min(pbr.specular_occlusion, ground.occlusion);
    pbr.N = ground.normal;

    var out: FragmentOutput;
    @if(PREPASS_PIPELINE) {
        out = deferred_output(in, pbr);
    } @else {
        out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    }
    return out;
}
