struct FrameParams {
    // seconds, previous frame's seconds, frame delta, camera view size
    time: vec4<f32>,
    // unit direction the wind blows toward (x, z), strength 0..1, gust rate
    wind: vec4<f32>,
    // unit direction toward the sun or moon, sine of its elevation
    sun_direction: vec4<f32>,
    // linear light colour, illuminance in lux
    sun_color: vec4<f32>,
    // sky radiance in cd/m2 straight up
    sky_zenith: vec4<f32>,
    // sky radiance in cd/m2 at the horizon
    sky_horizon: vec4<f32>,
    // what a matt surface gets from sky and ground facing up, sideways and down
    fill: array<vec4<f32>, 3>,
    // wetness, snow line (world height), snow amount, valley mist amount
    weather: vec4<f32>,
    // rain, blown dust, sheet cloud, share of the lamps lit
    air: vec4<f32>,
    // rows from world position to cloud pattern coordinates, zero for a clear sky
    cloud_u: vec4<f32>,
    cloud_v: vec4<f32>,
    // linear haze tint, strength at the top edge of the view
    haze: vec4<f32>,
    // camera focus, world edge length
    focus: vec4<f32>,
    // corner of the window onto who stands where, one over its span
    crowd: vec4<f32>,
    // soil survey strength, fog of war strength, world edge fade, map inspection index
    overlay: vec4<f32>,
    // contrast, saturation, split-tone strength, vignette strength
    grade: vec4<f32>,
    // gain per channel that adapts the eye part of the way to the light's colour
    balance: vec4<f32>,
    // lush, dry, soil, sand, rock, shallow water, deep water, snow
    palette: array<vec4<f32>, 8>,
    // quality tier (0 low .. 3 ultra), reserved
    flags: vec4<u32>,
}

const QUALITY_LOW: u32 = 0u;
const QUALITY_MEDIUM: u32 = 1u;
const QUALITY_HIGH: u32 = 2u;
const QUALITY_ULTRA: u32 = 3u;
