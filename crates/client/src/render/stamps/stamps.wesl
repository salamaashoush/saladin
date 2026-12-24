struct Stamp {
    centre: vec2<f32>,
    // half extents along the stamp's own axes
    reach: vec2<f32>,
    // cosine and sine of its heading
    turn: vec2<f32>,
    // 0 a disc, 1 a rectangle
    square: f32,
    seed: f32,
    amount: vec4<f32>,
}

@group(0) @binding(0) var<storage, read> stamps: array<Stamp>;

struct Drawn {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) world: vec2<f32>,
    @location(2) @interpolate(flat) index: u32,
}

// World edge the map covers.
const EDGE: f32 = 384.0;

@vertex
fn vertex(@builtin(vertex_index) corner: u32, @builtin(instance_index) index: u32) -> Drawn {
    let stamp = stamps[index];
    let local = vec2<f32>(f32((corner << 1u) & 2u), f32(corner & 2u)) * 2.0 - 1.0;
    let spread = local * stamp.reach;
    let world = stamp.centre + vec2<f32>(
        spread.x * stamp.turn.x - spread.y * stamp.turn.y,
        spread.x * stamp.turn.y + spread.y * stamp.turn.x,
    );
    let clip = world / EDGE * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    return Drawn(vec4<f32>(clip, 0.0, 1.0), local, world, index);
}

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p.xyx * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0)), u.x),
        u.y,
    );
}

@fragment
fn fragment(in: Drawn) -> @location(0) vec4<f32> {
    let stamp = stamps[in.index];
    if any(abs(in.local) > vec2<f32>(1.0)) { discard; }
    let edge = abs(in.local);
    // A rectangle keeps an even border whatever its proportions.
    let bite = noise(in.world * 0.8 + stamp.seed * 11.0) * 1.1 + noise(in.world * 2.3) * 0.5;
    let inside = (1.0 - edge) * stamp.reach - bite * 0.7;
    let corner = 1.0 - smoothstep(0.55, 1.0, length(max(2.0 - inside, vec2<f32>(0.0))) * 0.5);
    let round = 1.0 - smoothstep(0.15, 1.0, length(in.local));
    let ragged = 0.72 + 0.56 * noise(in.world * 1.6 + stamp.seed * 37.0);
    return stamp.amount * clamp(select(round, corner, stamp.square > 0.5) * ragged, 0.0, 1.0);
}

@vertex
fn everywhere(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32((corner << 1u) & 2u) * 2.0 - 1.0, f32(corner & 2u) * 2.0 - 1.0, 0.0, 1.0);
}

// One step of an eight-bit channel.
@fragment
fn fade() -> @location(0) vec4<f32> {
    return vec4<f32>(vec3<f32>(1.0 / 255.0), 0.0);
}

@fragment
fn wipe() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
