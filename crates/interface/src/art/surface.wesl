//! Every worked surface of the interface: walnut inlaid with brass, vellum,
//! buttons, shields, medallions, rings and bands of pattern. All of it is drawn
//! from distances, so it is sharp at any size.
import bevy_render::globals::Globals;
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

struct Surface {
    base: vec4<f32>,
    second: vec4<f32>,
    accent: vec4<f32>,
    // What to draw, corner style, corner size, physical pixels per unit.
    form: vec4<f32>,
    more: vec4<f32>,
}

@group(0) @binding(1) var<uniform> globals: Globals;
@group(1) @binding(0) var<uniform> s: Surface;

const PANEL = 0;
const VELLUM = 1;
const BUTTON = 2;
const BAND = 3;
const SHIELD = 4;
const RING = 5;
const MEDALLION = 6;
const SCRIM = 7;
const WELL = 8;
const ROSETTE = 9;

const BRASS = vec3(0.571, 0.323, 0.0703);
const BRASS_LIGHT = vec3(0.887, 0.645, 0.258);
const BRASS_DARK = vec3(0.162, 0.0823, 0.0194);
const PEARL = vec3(0.79, 0.79, 0.70);
const INK = vec3(0.006, 0.004, 0.003);

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
        mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x),
        u.y,
    );
}

fn fold(p: vec2<f32>) -> f32 {
    return noise(p) * 0.55 + noise(p * 2.13 + 7.1) * 0.3 + noise(p * 4.31 + 3.7) * 0.15;
}

fn cover(d: f32) -> f32 {
    return clamp(0.5 - d, 0.0, 1.0);
}

// A line `w` wide whose middle lies at distance `at`.
fn line(d: f32, at: f32, w: f32) -> f32 {
    return clamp(0.5 + 0.5 * w - abs(d - at), 0.0, 1.0) * min(w, 1.0);
}

fn edge(p: vec2<f32>, half: vec2<f32>, style: i32, c: f32) -> f32 {
    let q = abs(p) - half;
    let square = max(q.x, q.y);
    if style == 1 {
        return max(square, (q.x + q.y + c) * 0.7071);
    }
    if style == 2 {
        return max(square, c - length(q));
    }
    let r = q + c;
    return min(max(r.x, r.y), 0.0) + length(max(r, vec2(0.0))) - c;
}

fn khatam(p: vec2<f32>, a: f32) -> f32 {
    let q = abs(p);
    return min(max(q.x, q.y) - a, (q.x + q.y) * 0.7071 - a);
}

fn quatrefoil(p: vec2<f32>, a: f32) -> f32 {
    let q = abs(p);
    let lobes = min(length(q - vec2(a * 0.62, 0.0)), length(q - vec2(0.0, a * 0.62))) - a * 0.46;
    return min(lobes, (q.x + q.y) * 0.7071 - a * 0.5);
}

// Strapwork: stars and crosses for one side, a diaper of quatrefoils for the
// other. `size` is the pitch in pixels.
fn pattern(p: vec2<f32>, size: f32, style: i32, w: f32) -> f32 {
    if style == 1 {
        let q = (fract(p / size) - 0.5) * size;
        let star = khatam(q, 0.3536 * size);
        let inner = khatam(q, 0.17 * size);
        return max(line(star, 0.0, w), line(inner, 0.0, w) * 0.8);
    }
    let t = vec2(p.x + p.y, p.x - p.y) * 0.7071;
    let pitch = size * 0.7071;
    let q = (fract(t / pitch) - 0.5) * pitch;
    let net = 0.5 * pitch - max(abs(q.x), abs(q.y));
    let r = vec2(q.x + q.y, q.x - q.y) * 0.7071;
    return max(line(net, 0.0, w), line(quatrefoil(r, 0.3 * size), 0.0, w) * 0.9);
}

fn brass(p: vec2<f32>, k: f32) -> vec3<f32> {
    let sheen = 0.5 + 0.5 * sin((p.x * 0.9 - p.y * 1.7) * 0.012 / k + noise(p * 0.02 / k) * 3.0);
    return mix(BRASS, BRASS_LIGHT, sheen * sheen * 0.75);
}

fn walnut(p: vec2<f32>, k: f32, base: vec3<f32>) -> vec3<f32> {
    let u = p / k;
    let sway = fold(u * vec2(0.006, 0.03)) * 26.0;
    let grain = fold(vec2(u.x * 0.012, (u.y + sway) * 0.42));
    let fine = noise(vec2(u.x * 0.06, u.y * 1.9));
    return base * (0.74 + 0.42 * grain + 0.12 * fine);
}

fn over(under: vec4<f32>, colour: vec3<f32>, a: f32) -> vec4<f32> {
    return vec4(mix(under.rgb, colour, a), max(under.a, a * under.a));
}

fn panel(p: vec2<f32>, half: vec2<f32>, k: f32) -> vec4<f32> {
    let style = i32(s.form.y);
    let c = s.form.z * k;
    let d = edge(p, half, style, c);
    let y = (p.y + half.y) / (2.0 * half.y);
    var out = vec4(walnut(p, k, s.base.rgb) * mix(1.22, 0.82, y), s.base.a * cover(d));
    let head = s.more.x * k;
    let top = p.y + half.y;
    if head > 0.0 {
        let in_head = clamp(head - top + 0.5, 0.0, 1.0);
        let dye = walnut(p, k, s.accent.rgb) * mix(0.95, 0.55, clamp(top / head, 0.0, 1.0));
        out = over(out, dye, in_head * 0.92);
        let band = pattern(p + vec2(0.0, half.y - head * 0.5), head * 0.92, style, 0.9 * k);
        out = over(out, brass(p, k), band * in_head * s.more.y);
        out = over(out, brass(p, k), line(top, head, 1.2 * k));
        out = over(out, INK, line(top, head + 1.4 * k, 1.4 * k) * 0.7);
    }
    // Light catches the upper lip of the frame.
    out = over(out, INK, clamp(1.0 + (d + 0.5 * k) / (2.6 * k), 0.0, 1.0) * 0.85);
    out = over(out, brass(p, k) * mix(1.15, 0.7, y), line(d, -3.2 * k, 1.5 * k));
    out = over(out, brass(p, k), line(d, -6.6 * k, 0.8 * k) * 0.42);
    if s.more.z > 0.0 {
        let at = abs(p) - half + vec2(c * 0.5 + 9.5 * k);
        var jewel = 0.0;
        if style == 1 {
            jewel = khatam(at, 3.6 * k);
        } else {
            jewel = quatrefoil(at, 5.2 * k);
        }
        out = over(out, INK, cover(jewel - 1.3 * k) * 0.8);
        out = over(out, brass(p, k) * 1.1, cover(jewel));
        out = over(out, PEARL, cover(jewel + 2.0 * k) * 0.9);
    }
    return out;
}

fn vellum(p: vec2<f32>, half: vec2<f32>, k: f32) -> vec4<f32> {
    let u = p / k;
    let ragged = (fold(u * 0.09) - 0.5) * 3.2 * k;
    let d = edge(p, half - vec2(1.5 * k), 0, 3.0 * k) + ragged;
    let blotch = fold(u * 0.011 + 4.0);
    let fibre = noise(u * vec2(0.9, 0.11)) * 0.5 + noise(u * vec2(0.13, 0.8)) * 0.5;
    var skin = s.base.rgb * (0.83 + 0.2 * blotch + 0.09 * fibre);
    let worn = clamp(1.0 + d / (46.0 * k), 0.0, 1.0);
    skin = mix(skin, skin * vec3(0.72, 0.56, 0.38), worn * worn * 0.62);
    var out = vec4(skin, s.base.a * cover(d));
    if s.more.x > 0.0 {
        let style = i32(s.form.y);
        let f = edge(p, half - vec2(12.0 * k), style, s.form.z * k);
        let gold = brass(p, k) * 1.12;
        out = over(out, s.accent.rgb, line(f, 0.0, 5.0 * k));
        out = over(out, gold, line(f, 0.0, 2.4 * k));
        out = over(out, s.accent.rgb, line(f, -6.0 * k, 0.8 * k) * 0.7);
        let at = abs(p) - half + vec2(12.0 * k + s.form.z * k * 0.55);
        var jewel = 0.0;
        if style == 1 {
            jewel = khatam(at, 7.0 * k);
        } else {
            jewel = quatrefoil(at, 10.0 * k);
        }
        out = over(out, s.accent.rgb, cover(jewel - 1.6 * k));
        out = over(out, gold, cover(jewel));
        out = over(out, s.accent.rgb, cover(jewel + 3.4 * k));
    }
    return out;
}

// more: hover, press, chosen, quiet
fn button(p: vec2<f32>, half: vec2<f32>, k: f32) -> vec4<f32> {
    let d = edge(p, half, i32(s.form.y), s.form.z * k);
    let y = (p.y + half.y) / (2.0 * half.y);
    let hover = s.more.x;
    let press = s.more.y;
    let chosen = s.more.z;
    let quiet = s.more.w;
    var body = walnut(p, k, s.base.rgb) * mix(1.35, 0.8, mix(y, 1.0 - y, press));
    body = body * (1.0 + 0.55 * hover - 0.25 * press);
    let dye = s.accent.rgb * mix(1.15, 0.62, y) * (1.0 + 0.3 * hover);
    body = mix(body, dye, chosen);
    var out = vec4(body, s.base.a * cover(d));
    out = over(out, INK, clamp(1.0 + d / (1.6 * k), 0.0, 1.0) * 0.8);
    let glow = max(hover, chosen);
    let rim = mix(BRASS_DARK * 1.5, brass(p, k) * 1.1, glow);
    out = over(out, rim * mix(1.15, 0.75, y), line(d, -2.0 * k, mix(1.0, 1.5, glow) * k) * (1.0 - 0.75 * quiet * (1.0 - glow)));
    return out;
}

fn well(p: vec2<f32>, half: vec2<f32>, k: f32) -> vec4<f32> {
    let d = edge(p, half, i32(s.form.y), s.form.z * k);
    var out = vec4(s.base.rgb, s.base.a * cover(d));
    let top = p.y + half.y;
    out = over(out, INK, clamp(1.0 - top / (7.0 * k), 0.0, 1.0) * 0.55);
    out = over(out, INK, line(d, -0.6 * k, 1.2 * k) * 0.8);
    out = over(out, s.accent.rgb, line(d, -1.4 * k, 1.0 * k) * s.accent.a);
    return out;
}

fn heater(p: vec2<f32>, half: vec2<f32>) -> f32 {
    let w = half.x;
    let top = -half.y - p.y;
    let t = clamp((p.y + half.y * 0.28) / (half.y * 1.28), 0.0, 1.0);
    let side = w * pow(max(1.0 - pow(t, 1.9), 0.0), 0.72);
    let slope = 1.0 + 1.1 * t * t * w / half.y;
    return max((abs(p.x) - side) / slope, max(top, p.y - half.y));
}

fn charge(u: vec2<f32>, mark: i32) -> f32 {
    switch mark {
        case 1: { return u.x; }
        case 2: { return abs(u.x) - 0.3; }
        case 3: { return abs(u.y + 0.05) - 0.28; }
        case 4: { return (u.x + u.y) * 0.7071; }
        case 5: { return abs(abs(u.x) * 0.75 + u.y * -1.0 + 0.1) - 0.22; }
        case 6: { return u.x * u.y * 1.6; }
        case 7: { return min(abs(u.x), abs(u.y + 0.1)) - 0.17; }
        default: { return 1.0; }
    }
}

// more: mark of the seat, lit rim, dimmed
fn shield(p: vec2<f32>, half: vec2<f32>, k: f32) -> vec4<f32> {
    let h = half - vec2(1.0);
    var d = 0.0;
    if i32(s.form.y) == 1 {
        d = length(p / h) * min(h.x, h.y) - min(h.x, h.y);
    } else {
        d = heater(p, h);
    }
    let u = p / min(h.x, h.y);
    let parted = cover(charge(u, i32(s.more.x)) * min(h.x, h.y));
    let shade = 1.12 - 0.42 * length(u - vec2(-0.35, -0.5)) * 0.8;
    var field = mix(s.base.rgb, s.second.rgb, parted) * shade * (0.92 + 0.16 * noise(p / k * 0.35));
    field = mix(field, vec3(dot(field, vec3(0.3, 0.6, 0.1))) * 0.55, s.more.z);
    var out = vec4(field, cover(d));
    out = over(out, INK, clamp(1.0 + (d + 1.0 * k) / (3.0 * k), 0.0, 1.0) * 0.8);
    let rim = mix(brass(p, k) * 0.62, BRASS_LIGHT * 1.25, s.more.y);
    out = over(out, rim, line(d, -1.3 * k, mix(1.5, 2.2, s.more.y) * k));
    return out;
}

// more: part of the way round, thickness
fn dial(p: vec2<f32>, half: vec2<f32>, k: f32) -> vec4<f32> {
    let r = min(half.x, half.y) - 1.0;
    let w = s.more.y * k;
    let d = abs(length(p) - r + 0.5 * w) - 0.5 * w;
    let turn = fract(atan2(p.x, -p.y) / 6.28318 + 1.0);
    let lit = clamp((s.more.x - turn) * 6.28318 * r + 0.5, 0.0, 1.0);
    let colour = mix(s.second, s.base, lit);
    return vec4(colour.rgb, colour.a * cover(d));
}

fn medallion(p: vec2<f32>, half: vec2<f32>, k: f32) -> vec4<f32> {
    let r = min(half.x, half.y) - 1.0;
    var d = 0.0;
    if i32(s.form.y) == 1 {
        d = khatam(p, r * 0.7071);
    } else {
        d = quatrefoil(p, r * 0.925);
    }
    let shade = 1.15 - 0.5 * length(p / r - vec2(-0.25, -0.45));
    var out = vec4(s.base.rgb * shade, s.base.a * cover(d));
    out = over(out, INK, clamp(1.0 + (d + 1.5 * k) / (3.0 * k), 0.0, 1.0) * 0.75);
    out = over(out, brass(p, k) * 1.1, line(d, -1.8 * k, 1.8 * k));
    out = over(out, brass(p, k), line(d, -5.4 * k, 0.8 * k) * 0.55);
    return out;
}

fn turned(p: vec2<f32>, a: f32) -> vec2<f32> {
    let c = cos(a);
    let n = sin(a);
    return vec2(c * p.x + n * p.y, c * p.y - n * p.x);
}

// Every chord of a star with `n` points whose chords pass `h` from the middle.
fn chords(p: vec2<f32>, n: f32, h: f32) -> f32 {
    let step = 6.2831853 / n;
    let a = atan2(p.y, p.x);
    let near = round(a / step);
    var d = 1e6;
    for (var i = -4.0; i < 4.5; i += 1.0) {
        let at = (near + i) * step;
        d = min(d, abs(dot(p, vec2(cos(at), sin(at))) - h));
    }
    return d;
}

// A strap `w` wide: gilt along both edges, and dark between them.
fn strap(d: f32, w: f32, k: f32) -> vec2<f32> {
    return vec2(line(abs(d), w, 1.3 * k), cover(abs(d) - w));
}

// Two stars of straps in the ring from `lo` to `hi`, whose points touch it.
fn wheel(p: vec2<f32>, lo: f32, hi: f32, w: f32, k: f32) -> vec2<f32> {
    let l = length(p);
    let inside = cover(l - hi) * cover(lo - l);
    let star = max(
        strap(chords(p, 16.0, hi * 0.5556), w, k),
        strap(chords(p, 16.0, hi * 0.8315), w, k),
    );
    return star * inside;
}

// more: does it move, strength
fn rosette(p: vec2<f32>, half: vec2<f32>, k: f32) -> vec4<f32> {
    let r = min(half.x, half.y) - 1.0;
    let t = globals.time * s.more.x;
    let l = length(p);
    let w = 4.2 * k;
    var ink = wheel(turned(p, t * 0.011), 0.585 * r, 0.955 * r, w, k);
    ink = max(ink, wheel(turned(p, 0.2 - t * 0.017), 0.19 * r, 0.565 * r, w, k));
    ink = max(ink, strap(khatam(turned(p, t * 0.017), r * 0.108), w, k));
    for (var i = 0; i < 3; i += 1) {
        ink = max(ink, strap(l - array(0.965, 0.575, 0.178)[i] * r, w * 1.3, k));
    }
    // A lamp is carried slowly round it.
    let way = vec2(cos(t * 0.13 - 1.2), sin(t * 0.13 - 1.2)) * 0.6;
    let lit = exp(-3.2 * dot(p / r - way, p / r - way));
    let gold = mix(BRASS * 0.8, BRASS_LIGHT * 1.35, lit);
    // It rises behind the words and is gone below them.
    let away = (1.0 - 0.6 * smoothstep(0.2, 1.0, p.x / half.x)) * (1.0 - smoothstep(-0.12, 0.22, p.y / half.y));
    let rim = ink.x * (0.4 + 0.9 * lit);
    let a = max(rim, ink.y * 0.55) * s.more.y * away;
    return vec4(mix(INK, gold, rim / max(max(rim, ink.y * 0.55), 1e-4)), a);
}

// Dust in the light, drifting up and across.
fn motes(at: vec2<f32>, k: f32, t: f32) -> f32 {
    var sum = 0.0;
    for (var i = 0; i < 3; i += 1) {
        let f = f32(i);
        let pitch = (170.0 + 70.0 * f) * k;
        let u = (at + vec2(sin(t * 0.05 + f * 2.0) * 60.0 - t * (3.0 + 2.0 * f), t * (7.0 + 4.0 * f)) * k) / pitch;
        let cell = floor(u);
        let seed = hash(cell + 17.0 * f);
        let spot = vec2(0.2 + 0.6 * hash(cell + 3.1 + f), 0.2 + 0.6 * hash(cell + 9.7 + f));
        let away = length(fract(u) - spot) * pitch;
        let twinkle = 0.5 + 0.5 * sin(t * (0.4 + seed) + seed * 40.0);
        let size = (0.8 + 1.5 * seed) * k;
        sum += (1.0 - smoothstep(size * 0.4, size * 1.8, away)) * twinkle * step(0.45, seed);
    }
    return min(sum, 1.0);
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let half = 0.5 * in.size;
    let p = in.uv * in.size - half;
    let k = s.form.w;
    switch i32(s.form.x) {
        case PANEL: { return panel(p, half, k); }
        case VELLUM: { return vellum(p, half, k); }
        case BUTTON: { return button(p, half, k); }
        case BAND: {
            let ink = pattern(p, s.form.z * k, i32(s.form.y), s.more.x * k);
            let ends = mix(1.0, smoothstep(0.0, s.more.y + 0.0001, 0.5 - abs(in.uv.x - 0.5)), step(0.001, s.more.y));
            return vec4(mix(s.base.rgb, brass(p, k), s.more.z), s.base.a * ink * ends);
        }
        case SHIELD: { return shield(p, half, k); }
        case RING: { return dial(p, half, k); }
        case MEDALLION: { return medallion(p, half, k); }
        case WELL: { return well(p, half, k); }
        case ROSETTE: { return rosette(p, half, k); }
        default: {
            let across = 1.0 - smoothstep(s.more.x, s.more.y, in.uv.x);
            let around = smoothstep(0.35, 0.95, length(in.uv - 0.5) * 1.3) * s.more.z;
            let grain = (hash(floor(p)) - 0.5) * 0.012;
            var out = vec4(s.base.rgb + grain, clamp(max(across, around), 0.0, 1.0) * s.base.a);
            if s.more.w > 0.0 {
                out = over(out, BRASS_LIGHT, motes(p, k, globals.time) * 0.7 * s.more.w);
            }
            return out;
        }
    }
}
