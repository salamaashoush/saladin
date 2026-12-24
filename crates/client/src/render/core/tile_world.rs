//! Turns land given one value per tile into the half-tile fields the renderer
//! draws, with shorelines, beds and roads smoothed out of their tile steps.

use bevy::prelude::*;

use super::sim_source::{GroundKind, LATTICE, Road, Site, TILES, WorldFields, natural_split};

/// Land as a generator lays it: `TILES`^2 values each, taken at tile centres,
/// apron included.
#[derive(Clone)]
pub struct TileWorld {
    pub digest: u64,
    pub ground: Vec<f32>,
    /// Level of the water on wet tiles. Dry tiles are ignored.
    pub water: Vec<f32>,
    /// Tiles to the edge of sea, lake or river, negative inside them. Streams
    /// do not count.
    pub shore: Vec<f32>,
    pub flow: Vec<Vec2>,
    pub kind: Vec<GroundKind>,
    pub site: Vec<Site>,
    /// Points in world space.
    pub roads: Vec<Road>,
    pub seats: Vec<Vec2>,
    pub climate: &'static str,
    pub wind: Vec2,
}

/// Half the width of a stream. Two that run side by side join into one.
const STREAM: f32 = 0.57;
/// How far up a bank water still knows its level.
const BANK: usize = 4;

fn index(x: isize, z: isize) -> usize {
    let hold = |v: isize| v.clamp(0, TILES as isize - 1) as usize;
    hold(z) * TILES + hold(x)
}

/// Three-by-three tent filter.
fn soften(values: &[f32]) -> Vec<f32> {
    (0..TILES * TILES)
        .map(|i| {
            let (x, z) = ((i % TILES) as isize, (i / TILES) as isize);
            let mut sum = 0.0;
            for (dz, wz) in [(-1, 1.0), (0, 2.0), (1, 1.0)] {
                for (dx, wx) in [(-1, 1.0), (0, 2.0), (1, 1.0)] {
                    sum += values[index(x + dx, z + dz)] * wx * wz;
                }
            }
            sum / 16.0
        })
        .collect()
}

/// Catmull-Rom through tile centres, read at a lattice sample.
fn smooth(values: &[f32], ix: usize, iz: usize) -> f32 {
    let weights = |i: usize| -> (isize, [f32; 4]) {
        let at = i as f32 * 0.5 - 0.5;
        let cell = at.floor();
        let t = at - cell;
        let (t2, t3) = (t * t, t * t * t);
        (
            cell as isize - 1,
            [
                (-t3 + 2.0 * t2 - t) * 0.5,
                (3.0 * t3 - 5.0 * t2 + 2.0) * 0.5,
                (-3.0 * t3 + 4.0 * t2 + t) * 0.5,
                (t3 - t2) * 0.5,
            ],
        )
    };
    let ((x0, wx), (z0, wz)) = (weights(ix), weights(iz));
    let mut sum = 0.0;
    for (dz, wz) in wz.into_iter().enumerate() {
        for (dx, wx) in wx.into_iter().enumerate() {
            sum += values[index(x0 + dx as isize, z0 + dz as isize)] * wx * wz;
        }
    }
    sum
}

/// Bilinear between tile centres at a lattice sample.
fn between(ix: usize, iz: usize) -> [(usize, f32); 4] {
    let split = |i: usize| {
        let at = i as f32 * 0.5 - 0.5;
        (at.floor() as isize, at - at.floor())
    };
    let ((x, tx), (z, tz)) = (split(ix), split(iz));
    [
        (index(x, z), (1.0 - tx) * (1.0 - tz)),
        (index(x + 1, z), tx * (1.0 - tz)),
        (index(x, z + 1), (1.0 - tx) * tz),
        (index(x + 1, z + 1), tx * tz),
    ]
}

/// Water levels carried from wet tiles into the banks around them.
fn levels(world: &TileWorld, wet: &[bool]) -> Vec<f32> {
    let mut level: Vec<f32> = wet.iter().zip(&world.water).map(|(wet, w)| if *wet { *w } else { f32::NAN }).collect();
    for _ in 0..BANK {
        let known = level.clone();
        for (i, here) in level.iter_mut().enumerate().filter(|(_, v)| v.is_nan()) {
            let (x, z) = ((i % TILES) as isize, (i / TILES) as isize);
            let (mut sum, mut count) = (0.0, 0.0);
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
                let there = known[index(x + dx, z + dz)];
                if !there.is_nan() {
                    sum += there;
                    count += 1.0;
                }
            }
            if count > 0.0 {
                *here = sum / count;
            }
        }
    }
    level.iter().zip(&world.ground).map(|(level, ground)| if level.is_nan() { ground - 1.0 } else { *level }).collect()
}

/// Distance outside the banks of every stream, over the lattice.
fn stream_edge(world: &TileWorld) -> Vec<f32> {
    let mut edge = vec![f32::MAX; LATTICE * LATTICE];
    for i in (0..TILES * TILES).filter(|i| world.kind[*i] == GroundKind::Stream) {
        let (x, z) = ((i % TILES) as f32 + 0.5, (i / TILES) as f32 + 0.5);
        let from = Vec2::new(x, z);
        let step = world.flow[i].normalize_or_zero();
        let along = Vec2::new(
            if step.x.abs() > 0.38 { step.x.signum() } else { 0.0 },
            if step.y.abs() > 0.38 { step.y.signum() } else { 0.0 },
        );
        let near = |v: f32| ((v * 2.0) as usize).saturating_sub(4)..=(((v * 2.0) as usize) + 5).min(LATTICE - 1);
        for iz in near(z) {
            for ix in near(x) {
                let p = Vec2::new(ix as f32, iz as f32) * 0.5 - from;
                let t = (p.dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
                let here = &mut edge[iz * LATTICE + ix];
                *here = here.min(p.distance(along * t) - STREAM);
            }
        }
    }
    edge
}

/// Rounds the corners a path takes from tile to tile.
fn rounded(points: &[Vec2]) -> Vec<Vec2> {
    let mut points = points.to_vec();
    for _ in 0..4 {
        let old = points.clone();
        for i in 1..old.len().saturating_sub(1) {
            points[i] = old[i] * 0.5 + (old[i - 1] + old[i + 1]) * 0.25;
        }
    }
    points
}

impl TileWorld {
    pub fn into_fields(self) -> WorldFields {
        let wet: Vec<bool> =
            self.shore.iter().zip(&self.kind).map(|(shore, kind)| *shore < 0.0 || *kind == GroundKind::Stream).collect();
        let level = levels(&self, &wet);
        let banks = soften(&soften(&self.shore));
        let streams = stream_edge(&self);
        let count = LATTICE * LATTICE;
        let mut ground = Vec::with_capacity(count);
        let mut water = Vec::with_capacity(count);
        let mut shore = Vec::with_capacity(count);
        let mut flow = Vec::with_capacity(count);
        for iz in 0..LATTICE {
            for ix in 0..LATTICE {
                let around = between(ix, iz);
                let mix = |values: &[f32]| around.iter().map(|(i, w)| values[*i] * w).sum::<f32>();
                let bank = smooth(&banks, ix, iz);
                let stream = streams[iz * LATTICE + ix];
                let edge = bank.min(stream);
                let surface = mix(&level);
                let mut bed = smooth(&self.ground, ix, iz);
                if edge < 0.0 {
                    // The generator keeps its beds shallow enough to reason
                    // about. The eye wants a shelf that falls away.
                    let sea = around.iter().any(|(i, _)| self.kind[*i] == GroundKind::Seabed);
                    let ford = around.iter().any(|(i, _)| self.kind[*i] == GroundKind::Ford);
                    let off = -edge;
                    let depth = if stream < bank {
                        off * 0.35
                    } else if ford {
                        (off * 0.3).min(0.12)
                    } else if sea {
                        off * 0.16 + (off - 3.0).max(0.0) * 0.16
                    } else {
                        (off * 0.42).min(1.1)
                    };
                    bed = surface - depth.min(8.0);
                } else if edge < 2.0 {
                    bed = bed.max(surface + edge.min(0.4) * 0.2);
                }
                ground.push(bed);
                water.push(surface);
                shore.push(edge);
                flow.push(around.iter().map(|(i, w)| self.flow[*i] * w).sum());
            }
        }
        WorldFields {
            digest: self.digest,
            split: natural_split(&ground),
            ground,
            water,
            shore,
            flow,
            kind: self.kind,
            site: self.site,
            roads: self.roads.into_iter().map(|road| Road { points: rounded(&road.points), ..road }).collect(),
            seats: self.seats,
            climate: self.climate,
            wind: self.wind.try_normalize().unwrap_or(Vec2::X),
            identity: self.digest,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::core::sim_source::lattice_at;

    /// Land west of a straight coast, with a stream running east into the sea.
    fn coast() -> TileWorld {
        let edge = 200.0;
        let at = |i: usize| ((i % TILES) as f32 + 0.5, i / TILES);
        let tiles = 0..TILES * TILES;
        TileWorld {
            digest: 7,
            ground: tiles.clone().map(|i| if at(i).0 < edge { 1.5 } else { -1.0 }).collect(),
            water: tiles.clone().map(|i| if at(i).0 < edge { 1.45 } else { 0.0 }).collect(),
            shore: tiles.clone().map(|i| edge - at(i).0).collect(),
            flow: tiles.clone().map(|i| if at(i).1 == 100 { Vec2::X } else { Vec2::ZERO }).collect(),
            kind: tiles
                .clone()
                .map(|i| match at(i) {
                    (x, _) if x > edge => GroundKind::Seabed,
                    (_, 100) => GroundKind::Stream,
                    _ => GroundKind::Meadow,
                })
                .collect(),
            site: vec![Site::default(); TILES * TILES],
            roads: vec![Road { points: vec![Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::new(2.0, 1.0)], width: 1.5 }],
            seats: Vec::new(),
            climate: "levant",
            wind: Vec2::ZERO,
        }
    }

    #[test]
    fn water_lies_over_its_bed_and_land_stands_clear_of_it() {
        let fields = coast().into_fields();
        for i in 0..LATTICE * LATTICE {
            if fields.shore[i] < 0.0 {
                assert!(fields.ground[i] < fields.water[i], "no bed at {i}");
            } else {
                assert!(fields.ground[i] >= fields.water[i], "drowned land at {i}");
            }
        }
        let row = &fields.ground[600 * LATTICE..601 * LATTICE];
        assert!(row[LATTICE - 1] < -7.0, "the shelf falls away");
        assert_eq!(lattice_at(400), 168.0);
        assert!(fields.shore[600 * LATTICE + 400].abs() < 0.3, "the shore stays where it was laid");
    }

    #[test]
    fn a_stream_runs_unbroken_to_the_sea() {
        let fields = coast().into_fields();
        assert!((20..380).all(|x| fields.shore[201 * LATTICE + x] < 0.0));
        assert!(fields.shore[205 * LATTICE + 200] > 0.0);
    }

    #[test]
    fn a_road_keeps_its_ends_and_loses_its_corners() {
        let road = &coast().into_fields().roads[0];
        assert_eq!(road.points[0], Vec2::ZERO);
        assert_eq!(road.points[3], Vec2::new(2.0, 1.0));
        assert!(road.points[1].y > 0.05);
    }
}
