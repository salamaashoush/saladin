//! Breaks the generator's smooth cliffs into buttresses, gullies and ledges,
//! and steps farmed slopes into terraces.

use bevy::prelude::*;

use super::noise::{noise, ramp};
use super::sim_source::{GroundKind, LATTICE, TILES, lattice_at};

/// Tent-filtered share of tiles that satisfy `is`, on the half-tile lattice.
pub fn share(kind: &[GroundKind], is: impl Fn(GroundKind) -> bool) -> Vec<f32> {
    let on: Vec<f32> = kind.iter().map(|kind| f32::from(is(*kind))).collect();
    let tile = |x: isize, z: isize| {
        let hold = |v: isize| v.clamp(0, TILES as isize - 1) as usize;
        on[hold(z) * TILES + hold(x)]
    };
    (0..LATTICE * LATTICE)
        .map(|i| {
            let (x, z) = ((i % LATTICE) as f32 * 0.5 - 0.5, (i / LATTICE) as f32 * 0.5 - 0.5);
            let (cx, cz) = (x.round() as isize, z.round() as isize);
            let (mut sum, mut weight) = (0.0, 0.0);
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let away = Vec2::new((cx + dx) as f32 - x, (cz + dz) as f32 - z).abs();
                    let w = (1.5 - away.x).max(0.0) * (1.5 - away.y).max(0.0);
                    sum += tile(cx + dx, cz + dz) * w;
                    weight += w;
                }
            }
            sum / weight
        })
        .collect()
}

fn read(ground: &[f32], p: Vec2) -> f32 {
    let last = (LATTICE - 1) as f32;
    let p = p.clamp(Vec2::ZERO, Vec2::splat(last - 1e-3));
    let (x, z) = (p.x as usize, p.y as usize);
    let (tx, tz) = (p.x - x as f32, p.y - z as f32);
    let row = |z: usize| ground[z * LATTICE + x] * (1.0 - tx) + ground[z * LATTICE + x + 1] * tx;
    row(z) * (1.0 - tz) + row(z + 1) * tz
}

fn ridged(p: Vec2, salt: u32) -> f32 {
    1.0 - (noise(p, salt) * 2.0 - 1.0).abs()
}

/// Height of one ledge.
const LEDGE: f32 = 1.05;

pub fn broken(ground: &[f32], cliff: &[f32], edge: &[f32], salt: u32) -> Vec<f32> {
    (0..LATTICE * LATTICE)
        .map(|i| {
            let here = ground[i];
            let much = ramp(0.12, 0.75, cliff[i]) * ramp(0.6, 2.0, edge[i]);
            if much <= 0.0 {
                return here;
            }
            let (x, z) = (i % LATTICE, i / LATTICE);
            let p = Vec2::new(lattice_at(x), lattice_at(z));
            // The face is pushed out where rock is sound and cut back where
            // water has found a crack, by moving the whole profile.
            let around = |dx: isize, dz: isize| {
                let hold = |v: usize, d: isize| (v as isize + d).clamp(0, LATTICE as isize - 1) as usize;
                ground[hold(z, dz) * LATTICE + hold(x, dx)]
            };
            let uphill = Vec2::new(around(4, 0) - around(-4, 0), around(0, 4) - around(0, -4)).normalize_or_zero();
            let along = p + Vec2::splat(noise(p * 0.31, salt ^ 1) * 2.0);
            let buttress = noise(along * 0.19, salt ^ 2) - 0.5;
            let gully = ramp(0.80, 0.97, ridged(along * 0.27, salt ^ 3));
            let chip = noise(p * 0.85, salt ^ 4) - 0.5;
            let push = buttress * 3.6 + chip * 1.3 - gully * 1.9;
            let moved = read(ground, Vec2::new(x as f32, z as f32) + uphill * push * 2.0 * much);
            // Beds of unlike hardness: some hold a ledge, some just slope.
            let bed = moved / LEDGE + noise(p * 0.10, salt ^ 5) * 2.2;
            let hard = noise(Vec2::new(bed.floor() * 7.3, p.dot(Vec2::splat(0.045))), salt ^ 6);
            let within = bed - bed.floor();
            let stepped = (bed.floor() + ramp(0.42, 0.95, within)) - bed;
            here + (moved - here) + stepped * LEDGE * ramp(0.35, 0.65, hard) * 0.9 * much
        })
        .collect()
}

/// Height of a terrace riser.
pub const RISER: f32 = 0.42;

pub fn farmed(kind: GroundKind) -> bool {
    use GroundKind::*;
    matches!(kind, Wheat | Stubble | Fallow | Garden | Orchard | Vineyard)
}

/// Farmed slopes step down the hill instead of running with it.
pub fn terrace(ground: &mut [f32], farmed: &[f32], edge: &[f32]) {
    let source = ground.to_vec();
    for z in 2..LATTICE - 2 {
        for x in 2..LATTICE - 2 {
            let i = z * LATTICE + x;
            let much = ramp(0.45, 0.9, farmed[i]) * ramp(0.8, 2.0, edge[i]);
            if much <= 0.0 {
                continue;
            }
            let slope = Vec2::new(source[i + 2] - source[i - 2], source[i + 2 * LATTICE] - source[i - 2 * LATTICE]).length() * 0.5;
            let steps = ramp(0.10, 0.18, slope) * (1.0 - ramp(0.55, 0.8, slope));
            let bed = source[i] / RISER;
            let stepped = (bed.floor() + ramp(0.55, 1.0, bed - bed.floor())) * RISER;
            ground[i] += (stepped - source[i]) * steps * much * 0.85;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight cliff six high along x = 200 of the lattice.
    fn scarp() -> (Vec<f32>, Vec<f32>) {
        let rise = |i: usize| ((i % LATTICE) as f32 - 400.0) / 8.0;
        let ground = (0..LATTICE * LATTICE).map(|i| rise(i).clamp(0.0, 1.0) * 6.0).collect();
        let cliff = (0..LATTICE * LATTICE).map(|i| f32::from((0.0..=1.0).contains(&rise(i)))).collect();
        (ground, cliff)
    }

    #[test]
    fn a_cliff_loses_its_ruled_edge_and_the_plain_keeps_its_shape() {
        let (ground, cliff) = scarp();
        let edge = vec![9.0; ground.len()];
        let broken = broken(&ground, &cliff, &edge, 5);
        let heights: Vec<f32> = (100..700).map(|z| broken[z * LATTICE + 404]).collect();
        let (low, high) = heights.iter().fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
        assert!(high - low > 2.5, "the face only wanders between {low} and {high}");
        assert!((0..ground.len()).all(|i| cliff[i] > 0.0 || broken[i] == ground[i]));
    }

    #[test]
    fn terraces_stay_within_a_riser_of_the_hill() {
        let hill: Vec<f32> = (0..LATTICE * LATTICE).map(|i| (i % LATTICE) as f32 * 0.12).collect();
        let mut ground = hill.clone();
        let all = vec![1.0; hill.len()];
        terrace(&mut ground, &all, &vec![9.0; hill.len()]);
        assert!(ground.iter().zip(&hill).all(|(a, b)| (a - b).abs() < RISER));
        assert_ne!(ground, hill);
    }
}
