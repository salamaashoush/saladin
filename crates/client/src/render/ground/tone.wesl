// The colour of the country before any texture. Ground and grass both start
// here, so a meadow and the blades standing in it cannot disagree.

import package::render::shaders::lib::{
    material::{cover_a_at, frame, map_sampler, water_at},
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
    let grazed = smoothstep(0.44, 0.60, value_noise(world / 11.0 + 7.7) * 0.72 + value_noise(world / 3.6 + 19.0) * 0.28) * (turf.x + turf.y);
    var color = raw.rgb * climate * (1.0 + wander.x * 0.52 + bands);
    color *= mix(vec3<f32>(0.90, 0.94, 0.88), vec3<f32>(1.17, 1.09, 0.98), grazed);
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
    return (1.0 - smoothstep(-1.1, -0.2, beside)) * step(0.02, length(flow));
}
