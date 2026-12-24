import super::frame::FrameParams;

// Depth and flow travel with the shore distance so one sample answers every
// water question.
struct Water {
    // tiles to the shoreline, negative in water, clamped to 32
    shore: f32,
    depth: f32,
    // tiles per second
    flow: vec2<f32>,
}

struct Site {
    wood: f32,
    fertility: f32,
    // 1 at the brim of a cliff, -1 at its foot
    verge: f32,
    // direction the furrows run, in radians
    furrow: f32,
}

// Tiles of country every world map holds beyond each border of the playable
// square, whose edge length is `size`.
const APRON: f32 = 32.0;

// Past the apron the maps fold back over themselves, so the country runs on
// instead of smearing its last row into the distance.
fn map_share(world: vec2<f32>, size: f32) -> vec2<f32> {
    let share = (world + APRON) / (size + 2.0 * APRON);
    return clamp(1.0 - abs(1.0 - abs(share)), vec2<f32>(0.0), vec2<f32>(1.0));
}

// Maps store samples on lattice corners, so the first and last texel centres
// sit on the outer edge of the apron.
fn corner_uv(world: vec2<f32>, size: f32, texels: f32) -> vec2<f32> {
    return (map_share(world, size) * (texels - 1.0) + 0.5) / texels;
}

// x: ground or lake bed, y: water surface (nearest water's level on dry land).
// Float32 textures cannot be filtered, so this interpolates by hand.
fn world_heights(map: texture_2d<f32>, world: vec2<f32>, size: f32) -> vec2<f32> {
    let last = vec2<f32>(textureDimensions(map)) - 1.0;
    let p = map_share(world, size) * last;
    let low = vec2<i32>(floor(p));
    let high = min(low + 1, vec2<i32>(last));
    let t = p - floor(p);
    return mix(
        mix(textureLoad(map, low, 0).xy, textureLoad(map, vec2<i32>(high.x, low.y), 0).xy, t.x),
        mix(textureLoad(map, vec2<i32>(low.x, high.y), 0).xy, textureLoad(map, high, 0).xy, t.x),
        t.y,
    );
}

// Height on the drawn triangles, for anything rooted in the ground.
fn lattice_height(map: texture_2d<f32>, relief: texture_2d<f32>, world: vec2<f32>, size: f32) -> f32 {
    let last = vec2<f32>(textureDimensions(map)) - 1.0;
    let p = map_share(world, size) * last;
    let cell = min(vec2<i32>(floor(p)), vec2<i32>(last) - 1);
    let t = p - vec2<f32>(cell);
    let a = textureLoad(map, cell, 0).x;
    let b = textureLoad(map, cell + vec2<i32>(1, 0), 0).x;
    let c = textureLoad(map, cell + vec2<i32>(0, 1), 0).x;
    let d = textureLoad(map, cell + vec2<i32>(1, 1), 0).x;
    if textureLoad(relief, cell, 0).w > 0.5 {
        return select(a + (d - c) * t.x + (c - a) * t.y, a + (b - a) * t.x + (d - b) * t.y, t.x >= t.y);
    }
    return select(d + (c - d) * (1.0 - t.x) + (b - d) * (1.0 - t.y), a + (b - a) * t.x + (c - a) * t.y, t.x + t.y <= 1.0);
}

fn world_normal(map: texture_2d<f32>, world: vec2<f32>, size: f32) -> vec3<f32> {
    let e = 0.5;
    let dx = world_heights(map, world + vec2<f32>(e, 0.0), size).x - world_heights(map, world - vec2<f32>(e, 0.0), size).x;
    let dz = world_heights(map, world + vec2<f32>(0.0, e), size).x - world_heights(map, world - vec2<f32>(0.0, e), size).x;
    return normalize(vec3<f32>(-dx, 2.0 * e, -dz));
}

fn world_map(map: texture_2d<f32>, map_sampler: sampler, world: vec2<f32>, size: f32) -> vec4<f32> {
    return textureSampleLevel(map, map_sampler, corner_uv(world, size, f32(textureDimensions(map).x)), 0.0);
}

// The same map averaged over ever broader country, one doubling a level.
fn world_map_broad(map: texture_2d<f32>, map_sampler: sampler, world: vec2<f32>, size: f32, level: f32) -> vec4<f32> {
    return textureSampleLevel(map, map_sampler, map_share(world, size), level);
}

fn world_water(map: texture_2d<f32>, map_sampler: sampler, world: vec2<f32>, size: f32) -> Water {
    let w = world_map(map, map_sampler, world, size);
    return Water(w.x, w.y, w.zw);
}

fn world_site(map: texture_2d<f32>, map_sampler: sampler, world: vec2<f32>, size: f32) -> Site {
    let s = world_map(map, map_sampler, world, size);
    let texel = vec2<i32>(corner_uv(world, size, f32(textureDimensions(map).x)) * vec2<f32>(textureDimensions(map)));
    return Site(s.x, s.y, s.z * 2.0 - 1.0, textureLoad(map, texel, 0).w * 3.14159265);
}

// Travelling gust envelope, 0..1.
fn gust(frame: FrameParams, world: vec2<f32>, seconds: f32) -> f32 {
    let along = dot(world, frame.wind.xy);
    let across = dot(world, vec2<f32>(-frame.wind.y, frame.wind.x));
    // The clock wraps after an hour; whole cycles per hour hide the wrap.
    let phase = seconds * round(frame.wind.w * 3600.0) / 3600.0 * 6.28318530718;
    let front = sin(along * 0.115 + sin(across * 0.07) * 1.3 - phase);
    let ripple = sin(along * 0.31 - across * 0.12 - phase * 3.0);
    return clamp(0.5 + 0.38 * front + 0.12 * ripple, 0.0, 1.0);
}

// Horizontal displacement for something of height `reach` rooted at `world`,
// at its tip. Scale by the square of the normalised height along the stem.
// Pass `frame.time.x`, and `frame.time.y` for the previous frame's position
// when writing motion vectors.
fn sway(frame: FrameParams, world: vec2<f32>, reach: f32, stiffness: f32, seconds: f32) -> vec2<f32> {
    let g = gust(frame, world, seconds);
    let phase = seconds * 6.28318530718;
    let flutter = sin(phase * 1.75 + dot(world, vec2<f32>(1.7, -1.1)));
    let cross_flutter = sin(phase * 1.25 + dot(world, vec2<f32>(-0.9, 1.4)));
    let lean = frame.wind.z * reach * (1.0 - stiffness);
    let across = vec2<f32>(-frame.wind.y, frame.wind.x);
    return (frame.wind.xy * (0.15 + 0.55 * g + 0.10 * flutter * (0.3 + g)) + across * 0.08 * cross_flutter) * lean;
}

// Share of sunlight the clouds let through. Lit materials get this from the
// light's own texture already; unlit water volumes and particles need to ask.
fn cloud_light(frame: FrameParams, pattern: texture_2d<f32>, world: vec3<f32>) -> f32 {
    if dot(frame.cloud_u.xyz, frame.cloud_u.xyz) == 0.0 { return 1.0; }
    let uv = fract(vec2<f32>(dot(frame.cloud_u, vec4<f32>(world, 1.0)), dot(frame.cloud_v, vec4<f32>(world, 1.0))));
    let size = vec2<i32>(textureDimensions(pattern));
    let p = uv * vec2<f32>(size) - 0.5;
    let low = (vec2<i32>(floor(p)) + size) % size;
    let high = (low + 1) % size;
    let t = fract(p);
    return mix(
        mix(textureLoad(pattern, low, 0).x, textureLoad(pattern, vec2<i32>(high.x, low.y), 0).x, t.x),
        mix(textureLoad(pattern, vec2<i32>(low.x, high.y), 0).x, textureLoad(pattern, high, 0).x, t.x),
        t.y,
    );
}
