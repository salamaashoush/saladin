// The colour of the country before any texture. Ground and grass both start
// here, so a meadow and the blades standing in it cannot disagree.

import package::render::shaders::lib::{
    material::{cover_a_at, frame, heights_at, map_sampler, site_at, water_at},
    noise::value_noise,
    palette::{dry, lush, luminance},
    world::{world_map, world_map_broad},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(110) var tone_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var land_map: texture_2d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(118) var crowd_map: texture_2d<f32>;

// How firmly somebody stands on this spot at this moment, 0..1.
fn crowd_at(world: vec2<f32>) -> f32 {
    let at = clamp((world - frame.crowd.xy) * frame.crowd.z, vec2<f32>(0.0), vec2<f32>(1.0));
    return textureSampleLevel(crowd_map, map_sampler, at, 0.0).x;
}

// Turf of the reference climate, which the tones were picked for.
const HOME_LUSH: vec3<f32> = vec3<f32>(0.2016, 0.2747, 0.0685);
const HOME_DRY: vec3<f32> = vec3<f32>(0.4851, 0.3712, 0.1221);

struct Tone {
    color: vec3<f32>,
    // share of the soil drawn in furrows
    furrows: f32,
}

// Slow drifts of light and dark, and of green and straw, that no tile repeats.
fn drift(world: vec2<f32>) -> vec2<f32> {
    let broad = value_noise(world / 90.0 + 3.1);
    let middle = value_noise(world / 28.0 + 17.7);
    let close = value_noise(world / 9.0 + 41.3);
    return vec2<f32>(broad * 0.34 + middle * 0.36 + close * 0.30, broad * 0.45 + middle * 0.35 + (1.0 - close) * 0.20) - 0.5;
}

struct Herbage {
    // 0 where the herds have cropped it, 1 where it stands long
    long: f32,
    // how thickly one flower has taken the place over
    bloom: f32,
    petal: vec3<f32>,
}

// How the turf stands from place to place. The richer the soil, the longer the
// grass and the more flowers; each drift belongs to one kind.
fn herbage(world: vec2<f32>) -> Herbage {
    let rich = site_at(world).fertility - 0.42;
    let along = vec2<f32>(dot(world, frame.wind.xy), dot(world, vec2<f32>(-frame.wind.y, frame.wind.x)));
    let long = smoothstep(0.40, 0.58, value_noise(world / 12.0 + 7.7) * 0.70 + value_noise(world / 3.6 + 19.0) * 0.30 + rich * 0.30);
    let drifts = value_noise(along / vec2<f32>(21.0, 12.0) + 50.0) * 0.62 + value_noise(world / 4.3 + 23.0) * 0.38;
    let bloom = smoothstep(0.54, 0.70, drifts + rich * 0.25);
    let kind = value_noise(world / 31.0 + 90.0);
    var petal = vec3<f32>(0.62, 0.055, 0.035);
    if kind > 0.44 { petal = vec3<f32>(0.80, 0.60, 0.09); }
    if kind > 0.60 { petal = vec3<f32>(0.80, 0.77, 0.70); }
    return Herbage(long, bloom, petal);
}

fn wander_level(world: vec2<f32>) -> f32 {
    return value_noise(world * 0.05 + 71.0) * 5.0 + value_noise(world * 0.17 + 33.0) * 0.8 + heights_at(world).x * 0.55;
}

// Paths the sheep have trodden, 0..1. They keep to the level along a slope and
// stray on the flat.
fn sheep_track(world: vec2<f32>) -> f32 {
    let used = smoothstep(0.47, 0.60, value_noise(world * 0.055 + 9.0));
    if used <= 0.0 { return 0.0; }
    let here = wander_level(world);
    let e = 0.3;
    let rise = length(vec2<f32>(wander_level(world + vec2<f32>(e, 0.0)) - here, wander_level(world + vec2<f32>(0.0, e)) - here)) / e;
    let away = abs(fract(here) - 0.5) / max(rise, 0.04);
    // Where the lines crowd on a steep bank only some of them are walked.
    return (1.0 - smoothstep(0.07, 0.19, away)) * used * (1.0 - smoothstep(0.55, 1.1, rise));
}

fn country(world: vec2<f32>) -> Tone {
    let near = world_map(tone_map, map_sampler, world, frame.focus.w);
    // The higher the eye, the more a region speaks with one voice. Shores keep
    // their own, or the sand would bleed into the fields behind it.
    let region = world_map_broad(tone_map, map_sampler, world, frame.focus.w, 4.0).rgb;
    let inland = smoothstep(3.0, 9.0, water_at(world).shore);
    let raw = vec4<f32>(mix(near.rgb, region, smoothstep(18.0, 70.0, frame.time.w) * 0.22 * inland), near.a);
    let wander = drift(world);
    let turf = cover_a_at(world);
    let climate = mix(
        vec3<f32>(1.0),
        clamp(lush(frame) / HOME_LUSH, vec3<f32>(0.78), vec3<f32>(1.22)),
        turf.x,
    ) * mix(
        vec3<f32>(1.0),
        clamp(dry(frame) / HOME_DRY, vec3<f32>(0.78), vec3<f32>(1.22)),
        turf.y,
    );
    // Swells and hollows of growth a few tiles across, drawn out downwind.
    let along = vec2<f32>(dot(world, frame.wind.xy), dot(world, vec2<f32>(-frame.wind.y, frame.wind.x)));
    let swath = value_noise(along * vec2<f32>(0.10, 0.24) + 61.0) * 0.6 + value_noise(along * vec2<f32>(0.27, 0.55) + 13.0) * 0.4;
    let bands = (smoothstep(0.34, 0.66, swath) - 0.5) * 0.20 * (turf.x + turf.y);
    // Herds keep some of the grass short and leave the rest to stand and dry.
    let herbs = herbage(world);
    let grazed = herbs.long * (turf.x + turf.y);
    var color = raw.rgb * climate * (1.0 + wander.x * 0.52 + bands);
    color *= mix(vec3<f32>(0.86, 0.92, 0.84), vec3<f32>(1.20, 1.11, 0.98), grazed);
    let straw = vec3<f32>(1.22, 1.02, 0.72);
    let sap = vec3<f32>(0.84, 1.03, 0.82);
    color *= mix(vec3<f32>(1.0), select(sap, straw, wander.y > 0.0), min(abs(wander.y) * 2.0, 0.75) * (turf.x + turf.y));
    // Ground that drinks from a stream stays green through the dry months.
    let l = world_map(land_map, map_sampler, world, frame.focus.w);
    let reach = water_at(world).shore + (value_noise(world * 0.8 + 8.3) - 0.5) * 1.6;
    let drinks = (1.0 - smoothstep(0.5, 2.6, reach)) * smoothstep(0.35, 0.65, l.z) * (1.0 - smoothstep(0.25, 0.6, l.w));
    color = mix(color, lush(frame) * vec3<f32>(0.62, 0.80, 0.60), drinks * 0.72);
    // Beyond the bank the green thins out into the dry country over a stone's
    // throw, so every valley shows from above.
    let valley = (1.0 - smoothstep(2.0, 15.0, reach + wander.x * 9.0)) * smoothstep(0.35, 0.65, l.z) * turf.y;
    color = mix(color, color * vec3<f32>(0.72, 0.94, 0.70), valley * 0.8);
    // Petals too small to draw one by one still colour the meadow.
    let sprinkled = smoothstep(0.30, 0.80, value_noise(world * 2.3 + 5.0) * 0.45 + value_noise(world * 6.1 + 15.0) * 0.55) * smoothstep(7.0, 20.0, frame.time.w);
    color = mix(color, herbs.petal * 0.72, herbs.bloom * sprinkled * 0.42 * smoothstep(0.35, 0.8, turf.x + turf.y * 0.7) * (1.0 - raw.a));
    return Tone(color, raw.a * (1.0 - drinks));
}

struct Land {
    litter: f32,
    // tiles inside the edge of a road, negative beside it
    road: f32,
    fresh: f32,
    // gravel laid across a river by the river itself
    ford: f32,
    rock: f32,
}

// Fresh water fills the channel up to here; a ford takes the rest of it.
const FRESH: f32 = 0.75;

fn land_at(world: vec2<f32>) -> Land {
    let l = world_map(land_map, map_sampler, world, frame.focus.w);
    return Land(l.x, (l.y - 0.5) * 8.0, min(l.z / FRESH, 1.0), max(l.z - FRESH, 0.0) / (1.0 - FRESH), l.w);
}

// How far a way here goes through the water rather than beside it. The two
// part company a few tiles up and down the stream.
fn wades(world: vec2<f32>, flow: vec2<f32>) -> f32 {
    let along = flow / max(length(flow), 0.001) * 4.0;
    let beside = max(land_at(world + along).road, land_at(world - along).road);
    return (1.0 - smoothstep(-2.3, -1.2, beside)) * step(0.02, length(flow));
}
