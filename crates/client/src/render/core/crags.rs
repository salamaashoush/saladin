//! Breaks the generator's smooth cliffs into buttresses, gullies and ledges,
//! and steps farmed slopes into terraces.

use bevy::prelude::*;

use super::noise::{noise, ramp};
use super::sim_source::{GroundKind, LATTICE, TILES, lattice_at};

/// Tent-filtered share of tiles that satisfy `is`, on the half-tile lattice.
pub fn share(kind: &[GroundKind], is: impl Fn(GroundKind) -> bool) -> Vec<f32> {
    softened(&kind.iter().map(|kind| is(*kind)).collect::<Vec<_>>(), TILES)
}

/// The same for any choice of tiles, out of a piece of land that many tiles wide.
pub fn softened(on: &[bool], wide: usize) -> Vec<f32> {
    let deep = on.len() / wide;
    let lattice = wide * 2 + 1;
    let on: Vec<f32> = on.iter().map(|on| f32::from(*on)).collect();
    let tile = |x: isize, z: isize| {
        let hold = |v: isize, side: usize| v.clamp(0, side as isize - 1) as usize;
        on[hold(z, deep) * wide + hold(x, wide)]
    };
    (0..lattice * (deep * 2 + 1))
        .map(|i| {
            let (x, z) = ((i % lattice) as f32 * 0.5 - 0.5, (i / lattice) as f32 * 0.5 - 0.5);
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
const LEDGE: f32 = 1.3;

pub fn broken(ground: &[f32], cliff: &[f32], edge: &[f32], salt: u32) -> Vec<f32> {
    let mut out: Vec<f32> = (0..LATTICE * LATTICE)
        .map(|i| {
            let here = ground[i];
            let much = ramp(0.12, 0.75, cliff[i]) * ramp(0.6, 2.0, edge[i]);
            if much <= 0.0 {
                return here;
            }
            let (x, z) = (i % LATTICE, i / LATTICE);
            let p = Vec2::new(lattice_at(x), lattice_at(z));
            // The face is pushed out where rock is sound and cut back where
            // water has found a crack, by moving the whole profile. Both are
            // broad: what is finer than the lattice belongs to the material.
            let around = |dx: isize, dz: isize| {
                let hold = |v: usize, d: isize| (v as isize + d).clamp(0, LATTICE as isize - 1) as usize;
                ground[hold(z, dz) * LATTICE + hold(x, dx)]
            };
            let rise = Vec2::new(around(4, 0) - around(-4, 0), around(0, 4) - around(0, -4)) / 4.0;
            let uphill = rise.normalize_or_zero();
            let buttress = noise(p * 0.17, salt ^ 2) - 0.5;
            let gully = ramp(0.86, 0.99, ridged(p * 0.13, salt ^ 3));
            let push = buttress * 2.4 - gully * 1.3;
            let moved = read(ground, Vec2::new(x as f32, z as f32) + uphill * push * 2.0 * much);
            // Hard beds stand out as ledges wherever the face leans back far
            // enough to carry one.
            let bed = moved / LEDGE + noise(p * 0.05, salt ^ 5) * 1.2;
            let hard = noise(Vec2::new(bed.floor() * 7.3, p.dot(Vec2::splat(0.03))), salt ^ 6);
            let stepped = bed.floor() + ramp(0.35, 0.95, bed - bed.floor()) - bed;
            let leans = 1.0 - ramp(0.55, 1.0, rise.length());
            moved + stepped * LEDGE * ramp(0.35, 0.65, hard) * 0.55 * leans * much
        })
        .collect();
    // A corner sharper than the lattice shows as a crease between triangles.
    for _ in 0..2 {
        let sharp = out.clone();
        for z in 1..LATTICE - 1 {
            for x in 1..LATTICE - 1 {
                let i = z * LATTICE + x;
                let much = ramp(0.12, 0.75, cliff[i]) * ramp(0.6, 2.0, edge[i]);
                if much > 0.0 {
                    let beside = sharp[i - 1] + sharp[i + 1] + sharp[i - LATTICE] + sharp[i + LATTICE];
                    let corners = sharp[i - LATTICE - 1] + sharp[i - LATTICE + 1] + sharp[i + LATTICE - 1] + sharp[i + LATTICE + 1];
                    out[i] += (sharp[i] * 0.25 + beside * 0.125 + corners * 0.0625 - sharp[i]) * much;
                }
            }
        }
    }
    out
}

/// Tiles from a cliff at which its brim and its foot are forgotten.
pub const VERGE: f32 = 3.5;

/// 1 on level ground at the brim of a cliff, -1 at its foot, fading to 0 over
/// `VERGE` tiles and on the face itself. Read on the half-tile lattice.
pub fn verge(kind: &[GroundKind], ground: &[f32]) -> Vec<f32> {
    let reach = VERGE.ceil() as isize;
    let cliff = |i: usize| kind[i] == GroundKind::Cliff;
    let mut near = vec![(f32::MAX, 0.0); TILES * TILES];
    for i in (0..TILES * TILES).filter(|i| cliff(*i)) {
        let (x, z) = ((i % TILES) as isize, (i / TILES) as isize);
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                let (nx, nz) = (x + dx, z + dz);
                if nx < 0 || nz < 0 || nx >= TILES as isize || nz >= TILES as isize {
                    continue;
                }
                let away = Vec2::new(dx as f32, dz as f32).length();
                let there = &mut near[nz as usize * TILES + nx as usize];
                if away < there.0 {
                    *there = (away, ground[i]);
                }
            }
        }
    }
    let side: Vec<f32> = (0..TILES * TILES)
        .map(|i| {
            let (away, level) = near[i];
            let near = (1.0 - (away - 1.0) / VERGE).clamp(0.0, 1.0);
            if cliff(i) { 0.0 } else { near * ((ground[i] - level) / 0.3).clamp(-1.0, 1.0) }
        })
        .collect();
    (0..LATTICE * LATTICE)
        .map(|i| {
            let at = |v: usize| ((v as f32 * 0.5 - 0.5).clamp(0.0, (TILES - 1) as f32 - 1e-3), TILES);
            let ((x, n), (z, _)) = (at(i % LATTICE), at(i / LATTICE));
            let (cx, cz) = (x as usize, z as usize);
            let (tx, tz) = (x - cx as f32, z - cz as f32);
            let row = |z: usize| side[z * n + cx] * (1.0 - tx) + side[z * n + cx + 1] * tx;
            row(cz) * (1.0 - tz) + row(cz + 1) * tz
        })
        .collect()
}

/// Height of a terrace riser.
const RISER: f32 = 0.42;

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
        assert!(high - low > 1.5, "the face only wanders between {low} and {high}");
        assert!((0..ground.len()).all(|i| cliff[i] > 0.0 || broken[i] == ground[i]));
    }

    /// Heights along a face may not zigzag, or its beds read as shards.
    #[test]
    fn a_broken_face_still_climbs_all_the_way() {
        let (ground, cliff) = scarp();
        let broken = broken(&ground, &cliff, &vec![9.0; ground.len()], 5);
        let falls = (100..700)
            .flat_map(|z| (380..430).map(move |x| z * LATTICE + x))
            .filter(|i| broken[i + 1] < broken[*i] - 0.12)
            .count();
        assert!(falls < 600 * 50 / 200, "the face falls back at {falls} places");
    }

    #[test]
    fn a_cliff_has_a_brim_above_and_a_foot_below() {
        let x = |i: usize| i % TILES;
        let kind: Vec<_> = (0..TILES * TILES)
            .map(|i| if (200..203).contains(&x(i)) { GroundKind::Cliff } else { GroundKind::Meadow })
            .collect();
        let ground: Vec<f32> = (0..TILES * TILES).map(|i| (x(i) as f32 - 199.0).clamp(0.0, 4.0) * 2.0).collect();
        let verge = verge(&kind, &ground);
        let at = |tile: usize| verge[600 * LATTICE + tile * 2 + 1];
        assert!(at(199) < -0.9 && at(203) > 0.9, "{} {}", at(199), at(203));
        assert_eq!(at(201), 0.0);
        assert_eq!((at(190), at(215)), (0.0, 0.0));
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
