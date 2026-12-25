// Hashed as whole numbers: neighbouring cells work out the corner they share
// by different sums, and a hash made of float fractions can turn the last bit
// between them into a cliff along the edge.
fn lattice2(p: vec2<f32>) -> vec2<u32> {
    return bitcast<vec2<u32>>(vec2<i32>(floor(p * 256.0)));
}

// Jarzynski and Olano 2020, pcg2d and pcg3d.
fn pcg2(seed: vec2<u32>) -> vec2<u32> {
    var v = seed * 1664525u + 1013904223u;
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v ^= v >> vec2<u32>(16u);
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    return v ^ (v >> vec2<u32>(16u));
}

fn hash21(p: vec2<f32>) -> f32 {
    return f32(pcg2(lattice2(p)).x >> 8u) / 16777216.0;
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(pcg2(lattice2(p)) >> vec2<u32>(8u)) / 16777216.0;
}

fn hash31(p: vec3<f32>) -> f32 {
    var v = bitcast<vec3<u32>>(vec3<i32>(floor(p * 256.0))) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    return f32(v.x >> 8u) / 16777216.0;
}

// Value noise in 0..1.
fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash21(i), hash21(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash21(i + vec2<f32>(0.0, 1.0)), hash21(i + vec2<f32>(1.0)), u.x),
        u.y,
    );
}

// Value noise and its analytic gradient: x is the value, yz the slope.
fn value_noise_gradient(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0));
    let k = a - b - c + d;
    return vec3<f32>(
        a + (b - a) * u.x + (c - a) * u.y + k * u.x * u.y,
        du * vec2<f32>(b - a + k * u.y, c - a + k * u.x),
    );
}

const OCTAVE_TURN: mat2x2<f32> = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);

// Fractal value noise in 0..1. Each octave is rotated so the lattice never
// lines up into streaks, and octaves finer than `footprint` (world units per
// pixel times the noise frequency) fade to their mean instead of aliasing.
fn fbm(p: vec2<f32>, octaves: i32, footprint: f32) -> f32 {
    var q = p;
    var amplitude = 0.5;
    var total = 0.0;
    var weight = 0.0;
    var width = footprint;
    for (var i = 0; i < octaves; i += 1) {
        let keep = 1.0 - smoothstep(0.35, 0.9, width);
        total += mix(0.5, value_noise(q), keep) * amplitude;
        weight += amplitude;
        q = OCTAVE_TURN * q * 2.03 + vec2<f32>(17.1, 9.2);
        amplitude *= 0.5;
        width *= 2.03;
    }
    return total / weight;
}

// Distance to the nearest and second nearest feature point, and that point's
// random value.
fn cellular(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p);
    let f = p - i;
    var nearest = vec2<f32>(8.0);
    var tone = 0.0;
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let cell = vec2<f32>(f32(x), f32(y));
            let offset = cell + hash22(i + cell) - f;
            let d = dot(offset, offset);
            if d < nearest.x {
                nearest = vec2<f32>(d, nearest.x);
                tone = hash21(i + cell + 57.0);
            } else {
                nearest.y = min(nearest.y, d);
            }
        }
    }
    return vec3<f32>(sqrt(nearest), tone);
}

// Jimenez 2014. Per-pixel dither whose error a 3x3 filter removes.
fn interleaved_gradient_noise(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}
