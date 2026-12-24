//! Smooth deterministic noise for shaping what is only ever drawn.

use bevy::prelude::*;

/// 0..1, the same for the same cell and salt.
pub fn draw(x: i32, z: i32, salt: u32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x9e37_79b1) ^ (z as u32).wrapping_mul(0x85eb_ca77) ^ salt.wrapping_mul(0xc2b2_ae3d);
    v = (v ^ (v >> 15)).wrapping_mul(0x2c1b_3c6d);
    v = (v ^ (v >> 12)).wrapping_mul(0x297a_2d39);
    (v ^ (v >> 15)) as f32 / u32::MAX as f32
}

/// Value noise in 0..1 with one feature to a unit.
pub fn noise(p: Vec2, salt: u32) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let u = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let at = |dx: i32, dz: i32| draw(cell.x as i32 + dx, cell.y as i32 + dz, salt);
    let row = |dz: i32| at(0, dz) * (1.0 - u.x) + at(1, dz) * u.x;
    row(0) * (1.0 - u.y) + row(1) * u.y
}

pub fn ramp(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_smooth_and_fills_its_range() {
        let (mut low, mut high) = (1.0f32, 0.0f32);
        for i in 0..4000 {
            let p = Vec2::new(i as f32 * 0.037 - 40.0, i as f32 * 0.021);
            let here = noise(p, 3);
            assert!((here - noise(p + Vec2::splat(1e-3), 3)).abs() < 0.01);
            (low, high) = (low.min(here), high.max(here));
        }
        assert!(low < 0.1 && high > 0.9, "{low}..{high}");
    }
}
