use crate::fx;
use crate::math::{Fx, V2};
use crate::rng::hash2_u32;

/// Smooth value noise in -1..1, worked out in 1/65536.
fn value(x: Fx, y: Fx, seed: u32) -> i64 {
    const ONE: i64 = 1 << 16;
    let fade = |t: i64| {
        let cube = (((t * t) >> 16) * t) >> 16;
        (cube * (((t * (t * 6 - 15 * ONE)) >> 16) + 10 * ONE)) >> 16
    };
    let split = |v: Fx| ((v.to_bits() >> 32) as i32, (v.to_bits() >> 16) & (ONE - 1));
    let ((ix, u), (iy, v)) = (split(x), split(y));
    let (u, v) = (fade(u), fade(v));
    let at = |dx, dy| i64::from(hash2_u32(ix + dx, iy + dy, seed) >> 15) - ONE;
    let (a, b) = (at(0, 0), at(0, 1));
    let top = a + (((at(1, 0) - a) * u) >> 16);
    let low = b + (((at(1, 1) - b) * u) >> 16);
    top + (((low - top) * v) >> 16)
}

/// One field of fractal noise, roughly -1..1.
#[derive(Clone, Copy)]
pub struct Noise {
    freq: Fx,
    seed: u32,
    octaves: u32,
}

impl Noise {
    pub fn new(freq: Fx, seed: u32, octaves: u32) -> Noise {
        Noise { freq, seed: seed.wrapping_mul(131), octaves: octaves.clamp(1, 4) }
    }

    pub fn at(&self, p: V2) -> Fx {
        let norm = [fx!("1.5"), fx!("1"), fx!("0.857142857"), fx!("0.8")][self.octaves as usize - 1];
        let (mut sum, mut freq) = (0, self.freq);
        for k in 0..self.octaves {
            sum += value(p.x * freq + Fx::from_num(37 * k), p.y * freq + Fx::from_num(91 * k), self.seed.wrapping_add(k)) << (16 - k);
            freq *= fx!("2.03");
        }
        Fx::from_bits(sum) * norm
    }

    pub fn xy(&self, x: Fx, y: Fx) -> Fx {
        self.at(V2::new(x, y))
    }
}

/// Smooth gradient noise in about -1..1, worked out in 1/65536.
fn swell(x: Fx, y: Fx, seed: u32) -> i64 {
    const ONE: i64 = 1 << 16;
    const WAYS: [(i64, i64); 12] = [
        (4, 0), (3, 2), (2, 3), (0, 4), (-2, 3), (-3, 2), (-4, 0), (-3, -2), (-2, -3), (0, -4), (2, -3), (3, -2),
    ];
    let fade = |t: i64| {
        let cube = (((t * t) >> 16) * t) >> 16;
        (cube * (((t * (t * 6 - 15 * ONE)) >> 16) + 10 * ONE)) >> 16
    };
    let split = |v: Fx| ((v.to_bits() >> 32) as i32, (v.to_bits() >> 16) & (ONE - 1));
    let ((ix, u), (iy, v)) = (split(x), split(y));
    let at = |dx: i32, dy: i32| {
        let (gx, gy) = WAYS[(hash2_u32(ix + dx, iy + dy, seed) >> 8) as usize % WAYS.len()];
        (gx * (u - i64::from(dx) * ONE) + gy * (v - i64::from(dy) * ONE)) * 3 / 8
    };
    let (s, t) = (fade(u), fade(v));
    let top = at(0, 0) + (((at(1, 0) - at(0, 0)) * s) >> 16);
    let low = at(0, 1) + (((at(1, 1) - at(0, 1)) * s) >> 16);
    top + (((low - top) * t) >> 16)
}

/// Fractal noise for outlines. [`Noise`] flattens out at its lattice points,
/// so a level of it runs straight along the axes; this has no such ledges, and
/// each octave is turned from the last so that none of them line up.
#[derive(Clone, Copy)]
pub struct Outline(pub Noise);

impl Outline {
    pub fn at(&self, p: V2) -> Fx {
        let (mut sum, mut q) = (0, V2::new(p.x * self.0.freq, p.y * self.0.freq));
        for k in 0..self.0.octaves {
            q = V2::new(q.x * fx!("0.8") - q.y * fx!("0.6"), q.x * fx!("0.6") + q.y * fx!("0.8"));
            sum += swell(q.x + Fx::from_num(37 * k), q.y + Fx::from_num(91 * k), self.0.seed.wrapping_add(k)) << (16 - k);
            q = V2::new(q.x * fx!("2.03"), q.y * fx!("2.03"));
        }
        Fx::from_bits(sum)
    }
}

/// Which cell of a jittered lattice a point falls in, as a hash of that cell.
pub fn stand(p: V2, cell: Fx, seed: u32) -> u32 {
    let on = |v: Fx| v.to_bits().div_euclid(cell.to_bits()) as i32;
    let (gx, gy) = (on(p.x), on(p.y));
    let mut best = (Fx::MAX, 0);
    for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
        let h = hash2_u32(gx + dx, gy + dy, seed);
        let jitter = |bits: u32| Fx::from_num(bits & 1023) / 1024;
        let q = V2::new((Fx::from_num(gx + dx) + jitter(h)) * cell, (Fx::from_num(gy + dy) + jitter(h >> 10)) * cell);
        best = best.min((q.sub(p).len2(), h));
    }
    best.1
}

pub fn smoothstep(a: Fx, b: Fx, x: Fx) -> Fx {
    let (from, whole) = if a < b { (x - a, b - a) } else { (a - x, a - b) };
    if from <= Fx::ZERO {
        return Fx::ZERO;
    }
    if from >= whole {
        return Fx::ONE;
    }
    let t = from / whole;
    t * t * (fx!("3") - t * 2)
}

/// A hump of height one that reaches zero, flat, at `t` = 1.
pub fn hump(t: Fx) -> Fx {
    let t = t.abs().min(Fx::ONE);
    let q = Fx::ONE - t * t;
    q * q
}
