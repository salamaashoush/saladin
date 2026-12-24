// The binding prefix every world material shares. A material's own bindings
// start at 110.

import super::{
    frame::FrameParams,
    world::{Site, Water, cloud_light, lattice_height, world_heights, world_map, world_normal, world_site, world_water},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> frame: FrameParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var stamp_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var relief_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var height_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var cover_a: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var cover_b: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var site_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var water_field: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var map_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var cloud_pattern: texture_2d<f32>;

struct Stamps {
    // earth laid bare by feet and wheels
    wear: f32,
    scorch: f32,
    // blood and churned mud
    churn: f32,
    // the worked ground around a building
    apron: f32,
}

fn stamps_at(world: vec2<f32>) -> Stamps {
    let s = textureSampleLevel(stamp_map, map_sampler, world / frame.focus.w, 0.0);
    return Stamps(s.x, s.y, s.z, s.w);
}

struct Relief {
    normal: vec3<f32>,
    // 1 on open ground, less in a gully, more on a spur
    open: f32,
}

fn relief_at(world: vec2<f32>) -> Relief {
    let r = world_map(relief_map, map_sampler, world, frame.focus.w);
    return Relief(vec3<f32>(r.x, sqrt(max(1.0 - dot(r.xy, r.xy), 0.0)), r.y), r.z);
}

// Ground height exactly as the terrain mesh draws it.
fn drawn_height_at(world: vec2<f32>) -> f32 {
    return lattice_height(height_map, relief_map, world, frame.focus.w);
}

fn heights_at(world: vec2<f32>) -> vec2<f32> {
    return world_heights(height_map, world, frame.focus.w);
}

fn ground_normal_at(world: vec2<f32>) -> vec3<f32> {
    return world_normal(height_map, world, frame.focus.w);
}

// lush, dry, soil, sand
fn cover_a_at(world: vec2<f32>) -> vec4<f32> {
    return world_map(cover_a, map_sampler, world, frame.focus.w);
}

// gravel, mud, salt, snow
fn cover_b_at(world: vec2<f32>) -> vec4<f32> {
    return world_map(cover_b, map_sampler, world, frame.focus.w);
}

fn site_at(world: vec2<f32>) -> Site {
    return world_site(site_map, map_sampler, world, frame.focus.w);
}

fn water_at(world: vec2<f32>) -> Water {
    return world_water(water_field, map_sampler, world, frame.focus.w);
}

fn cloud_light_at(world: vec3<f32>) -> f32 {
    return cloud_light(frame, cloud_pattern, world);
}
