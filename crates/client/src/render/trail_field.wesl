@group(constants::MATERIAL_BIND_GROUP) @binding(101) var trail_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var trail_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var<uniform> trail_settings: vec4<f32>;

fn trail_weight(position: vec2<f32>, time: f32) -> f32 {
    if trail_settings.w == 0.0 { return 0.0; }
    let uv = position * trail_settings.x;
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) { return 0.0; }
    let field = textureSampleLevel(trail_map, trail_sampler, uv, 0.0).rg;
    var elapsed = time - trail_settings.y;
    if elapsed < -1800.0 { elapsed += 3600.0; }
    return mix(field.r, field.g, smoothstep(0.0, trail_settings.z, elapsed));
}
