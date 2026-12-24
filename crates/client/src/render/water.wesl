import bevy_pbr::{
    render::{
        forward_io::{VertexOutput, FragmentOutput},
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
        mesh_view_bindings as view_bindings,
        view_transformations::{position_ndc_to_world, position_world_to_view},
        shadows::fetch_directional_shadow,
    },
    prepass::utils::prepass_depth,
};

import super::shaders::lib::{frame::FrameParams, world::cloud_light};

struct WaterUniform {
    absorption: vec4<f32>,
    scattering: vec4<f32>,
    flow: vec4<f32>,
    scene: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> water: WaterUniform;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var flow_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(120) var<storage, read> frame: FrameParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(121) var clouds: texture_2d<f32>;

fn flow_at(world: vec2<f32>) -> vec2<f32> {
    let extent = vec2<i32>(textureDimensions(flow_map)) - vec2<i32>(1);
    let p = clamp(world * vec2<f32>(extent) / water.scene.x, vec2<f32>(0.0), vec2<f32>(extent));
    let a = vec2<i32>(floor(p));
    let b = min(a+vec2<i32>(1),extent);
    let t = fract(p);
    return mix(mix(textureLoad(flow_map,a,0).xy,textureLoad(flow_map,vec2<i32>(b.x,a.y),0).xy,t.x),
        mix(textureLoad(flow_map,vec2<i32>(a.x,b.y),0).xy,textureLoad(flow_map,b,0).xy,t.x),t.y);
}

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * 0.1031);
    q += dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
}

fn wave_gradient(p: vec2<f32>) -> vec2<f32> {
    let cell = floor(p);
    let f = fract(p);
    let u = f*f*(3.0-2.0*f);
    let du = 6.0*f*(1.0-f);
    let a = hash(cell);
    let b = hash(cell+vec2<f32>(1.0,0.0));
    let c = hash(cell+vec2<f32>(0.0,1.0));
    let d = hash(cell+vec2<f32>(1.0,1.0));
    let k = a-b-c+d;
    return du*vec2<f32>(b-a+k*u.y,c-a+k*u.x);
}

fn noise(p:vec2<f32>)->f32 {
    let cell=floor(p);
    let f=fract(p);
    let u=f*f*(3.0-2.0*f);
    return mix(mix(hash(cell),hash(cell+vec2<f32>(1.0,0.0)),u.x),
        mix(hash(cell+vec2<f32>(0.0,1.0)),hash(cell+vec2<f32>(1.0)),u.x),u.y);
}

fn flowing_normal(world:vec2<f32>,velocity:vec2<f32>,depth:f32,footprint:f32)->vec2<f32> {
    let phase = fract(frame.time.x/2.0+noise(world*0.025));
    let second = fract(phase+0.5);
    let w0 = 1.0-abs(2.0*phase-1.0);
    let w1 = 1.0-abs(2.0*second-1.0);
    let p0 = world-velocity*phase*2.0;
    let p1 = world-velocity*second*2.0+vec2<f32>(17.13,9.71);
    let broad = wave_gradient(p0*3.1)*w0+wave_gradient(p1*3.1)*w1;
    let fine = wave_gradient(p0*11.7+vec2<f32>(3.6,11.4))*w0+wave_gradient(p1*11.7)*w1;
    let filtered = 1.0-smoothstep(0.015,0.06,footprint);
    return (broad*0.032+fine*0.009*filtered)*smoothstep(0.0,0.12,depth);
}

fn project(world:vec3<f32>)->vec3<f32> {
    let clip = view_bindings::view.clip_from_world*vec4<f32>(world,1.0);
    let ndc = clip.xyz/clip.w;
    return vec3<f32>(ndc.xy*vec2<f32>(0.5,-0.5)+0.5,ndc.z);
}

fn scene_point(uv:vec2<f32>)->vec4<f32> {
    if any(uv<vec2<f32>(0.0)) || any(uv>=vec2<f32>(1.0)) {return vec4<f32>(0.0);}
    let pixel = uv*view_bindings::view.viewport.zw+view_bindings::view.viewport.xy;
    let depth = prepass_depth(vec4<f32>(pixel,0.0,0.0),0u);
    if depth<=0.0 {return vec4<f32>(0.0);}
    return vec4<f32>(position_ndc_to_world(vec3<f32>(uv*vec2<f32>(2.0,-2.0)+vec2<f32>(-1.0,1.0),depth)),1.0);
}

fn scene_color(uv:vec2<f32>)->vec3<f32> {
    let pixel = uv*view_bindings::view.viewport.zw+view_bindings::view.viewport.xy;
    let size = vec2<f32>(textureDimensions(view_bindings::view_transmission_texture));
    return textureSampleLevel(view_bindings::view_transmission_texture,view_bindings::view_transmission_sampler,pixel/size,0.0).rgb;
}

fn scene_hit(origin:vec3<f32>,direction:vec3<f32>,reach:f32)->vec4<f32> {
    var previous = 0.03;
    for(var i=1u;i<=20u;i+=1u) {
        let t = f32(i)/20.0;
        let distance = 0.03+reach*t*t;
        let p = origin+direction*distance;
        let projected = project(p);
        let uv = projected.xy;
        if any(uv<vec2<f32>(0.005)) || any(uv>vec2<f32>(0.995)) || projected.z<=0.0 || projected.z>=1.0 {return vec4<f32>(0.0);}
        let scene = scene_point(uv);
        let gap = position_world_to_view(scene.xyz).z-position_world_to_view(p).z;
        if scene.w>0.0 && gap>=0.0 {
            var lo = previous;
            var hi = distance;
            for(var step=0u;step<5u;step+=1u) {
                let mid = (lo+hi)*0.5;
                let q = origin+direction*mid;
                let hit = scene_point(project(q).xy);
                if hit.w>0.0 && position_world_to_view(hit.xyz).z-position_world_to_view(q).z>=0.0 {hi=mid;}else{lo=mid;}
            }
            let q = origin+direction*hi;
            let hit_uv = project(q).xy;
            let hit = scene_point(hit_uv);
            let error = abs(position_world_to_view(hit.xyz).z-position_world_to_view(q).z);
            let edge = min(min(hit_uv.x,hit_uv.y),min(1.0-hit_uv.x,1.0-hit_uv.y));
            let valid = (1.0-smoothstep(water.scene.z*0.5,water.scene.z,error))*smoothstep(0.005,0.08,edge);
            return vec4<f32>(hit_uv,hi,valid*hit.w);
        }
        previous=distance;
    }
    return vec4<f32>(0.0);
}

@fragment
fn fragment(in:VertexOutput,@builtin(front_facing) front:bool)->FragmentOutput {
    var pbr=pbr_input_from_standard_material(in,front);
    let world=in.world_position.xyz;
    let depth=max(in.uv.x,0.0);
    if depth<=0.002 {discard;}
    let current=flow_at(world.xz);
    let velocity=mix(water.flow.yz*0.06,current*water.flow.w,in.uv.y);
    let footprint=max(fwidth(world.x),fwidth(world.z));
    let waves=flowing_normal(world.xz,velocity,depth,footprint);
    let normal=normalize(in.world_normal-vec3<f32>(waves.x,0.0,waves.y));
    let view=pbr.V;
    let facing=clamp(dot(normal,view),0.0,1.0);
    let fresnel=0.02037+(1.0-0.02037)*pow(1.0-facing,5.0);
    let refracted=refract(-view,normal,1.0/1.333);
    let screen_uv=(in.position.xy-view_bindings::view.viewport.xy)/view_bindings::view.viewport.zw;
    let refracted_hit=scene_hit(world,refracted,min(30.0,max(1.0,depth*4.0)));
    let fallback=scene_point(screen_uv);
    var length_in_water=30.0;
    var receiver_valid=0.0;
    if fallback.w>0.0 && fallback.y<world.y && position_world_to_view(fallback.xyz).z<position_world_to_view(world).z {
        length_in_water=min(length(fallback.xyz-world),30.0);
        receiver_valid=1.0;
    }
    length_in_water=mix(length_in_water,refracted_hit.z,refracted_hit.w);
    receiver_valid=max(receiver_valid,refracted_hit.w);
    let absorption=mix(water.absorption.rgb*vec3<f32>(1.1,0.75,0.5),water.absorption.rgb,in.uv.y);
    let scattering=water.scattering.rgb;
    let extinction=absorption+scattering;
    let transmission=exp(-extinction*length_in_water);
    var volume=frame.sky_zenith.rgb*0.25*(scattering/extinction)*(1.0-transmission);
    if view_bindings::lights.n_directional_lights>0u {
        let light=view_bindings::lights.directional_lights[0];
        let g=water.scattering.w;
        let cosine=dot(-light.direction_to_light,-refracted);
        let phase=(1.0-g*g)/(12.5663706*pow(1.0+g*g-2.0*g*cosine,1.5));
        let shadow=fetch_directional_shadow(0u,in.world_position,in.world_normal,position_world_to_view(world).z,in.position.xy)*cloud_light(frame,clouds,world);
        let ratio=max(-refracted.y,0.05)/max(light.direction_to_light.y,0.05);
        let path_extinction=extinction*(1.0+ratio);
        volume+=light.color.rgb*shadow*phase*(scattering/path_extinction)*(1.0-exp(-path_extinction*length_in_water));
    }
    volume*=view_bindings::view.exposure;
    let reflected=scene_hit(world+normal*0.015,reflect(-view,normal),water.scene.y);
    pbr.N=normal;
    pbr.material.base_color=vec4<f32>(0.0,0.0,0.0,1.0);
    pbr.material.specular_transmission=0.0;
    pbr.material.reflectance=vec3<f32>(0.35681);
    pbr.material.perceptual_roughness=0.18+smoothstep(0.02,0.10,footprint)*0.08;
    pbr.specular_occlusion*=1.0-reflected.w;
    let reflection=apply_pbr_lighting(pbr).rgb+scene_color(reflected.xy)*reflected.w*fresnel;
    let behind=mix(scene_color(screen_uv),scene_color(refracted_hit.xy),refracted_hit.w)*transmission*receiver_valid;
    var color=reflection+(behind+volume)*(1.0-fresnel);
    if water.scene.w==1.0 {color=vec3<f32>(depth/2.0);}
    if water.scene.w==2.0 {color=vec3<f32>(current*0.5+0.5,0.0);}
    if water.scene.w==3.0 {color=reflection;}
    if water.scene.w==4.0 {color=behind;}
    if water.scene.w==5.0 {color=volume;}
    if water.scene.w==6.0 {color=vec3<f32>(length_in_water/4.0);}
    if water.scene.w==7.0 {color=vec3<f32>(1.0-receiver_valid,refracted_hit.w,receiver_valid-refracted_hit.w);}
    var out:FragmentOutput;
    out.color=main_pass_post_lighting_processing(pbr,vec4<f32>(color,1.0));
    return out;
}
