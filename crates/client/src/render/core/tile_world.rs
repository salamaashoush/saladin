//! Turns land given one value per tile into the half-tile fields the renderer
//! draws, with shorelines, beds and roads smoothed out of their tile steps.

use bevy::prelude::*;

use super::noise::{noise, ramp};
use super::sim_source::{GroundKind, Dressed, LATTICE, Road, Site, TILES, WorldFields, dress, natural_split};
use super::streams::{self, Course};
use super::crags;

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
    pub courses: Vec<Course>,
    /// One more than the number of the plot a tile belongs to, zero off them.
    pub plot: Vec<u16>,
    /// Direction the furrows of each plot run, in turns of half a circle.
    pub bearing: Vec<f32>,
}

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

/// What grows or lies around a stream tile, so its line can run through the
/// country instead of along a strip of its own.
fn without_streams(kind: &[GroundKind]) -> Vec<GroundKind> {
    use GroundKind::{Cliff, Ford, Riverbed, Seabed, Stream};
    (0..TILES * TILES)
        .map(|i| {
            if kind[i] != Stream {
                return kind[i];
            }
            let (x, z) = ((i % TILES) as isize, (i / TILES) as isize);
            let mut votes = [0u8; GroundKind::ALL.len()];
            for dz in -2..=2 {
                for dx in -2..=2 {
                    let there = kind[index(x + dx, z + dz)];
                    if !matches!(there, Stream | Seabed | Riverbed | Ford | Cliff) {
                        votes[there as usize] += 1;
                    }
                }
            }
            let most = (0..votes.len()).max_by_key(|k| (votes[*k], usize::MAX - k)).unwrap_or(0);
            if votes[most] == 0 { GroundKind::Meadow } else { GroundKind::ALL[most] }
        })
        .collect()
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
        let salt = self.digest as u32;
        let lines = |river: bool| -> Vec<streams::Stream> {
            self.courses.iter().filter(|course| course.river == river).map(|course| streams::run(course, salt ^ 0x5712)).collect()
        };
        let streams = lines(false);
        let near = streams::chart(&streams, LATTICE, 4.0);
        let trunk = streams::chart(&lines(true), LATTICE, 4.0);
        let wet: Vec<bool> = self.shore.iter().map(|shore| *shore < 0.0).collect();
        let level = levels(&self, &wet);
        // Rounding a corner may not lift a hull out of the water, or drown a man.
        let mut banks = soften(&soften(&self.shore));
        for (bank, shore) in banks.iter_mut().zip(&self.shore) {
            *bank = if *shore < 0.0 { bank.min(-0.2) } else { bank.max(0.2) };
        }
        let running = crags::share(&self.kind, |kind| matches!(kind, GroundKind::Riverbed | GroundKind::Ford));
        let fording = crags::share(&self.kind, |kind| kind == GroundKind::Ford);
        let count = LATTICE * LATTICE;
        let lattice = |i: usize| (i % LATTICE, i / LATTICE);
        let bank: Vec<f32> = (0..count)
            .map(|i| {
                let (ix, iz) = lattice(i);
                let p = Vec2::new(ix as f32, iz as f32) * 0.5;
                let smooth = smooth(&banks, ix, iz);
                let river = trunk[i];
                if river.outside > 3.0 {
                    return smooth;
                }
                // The line of the river draws its banks, for the tiles know
                // them only in steps. Where the two disagree there is a lake
                // or a mouth, and the tiles are right.
                let fray = (noise(p * 0.55, salt ^ 0x22) - 0.5) * 0.45;
                let shoal = ramp(0.35, 0.95, river.bar) * 0.9;
                let line = river.outside + fray + shoal;
                let agree = 1.0 - ramp(0.9, 2.0, (river.outside - smooth).abs());
                let island = ramp(0.60, 0.74, noise(p * 0.62, salt ^ 0x23)) * ramp(0.4, 0.8, fording[i]) * 1.4;
                smooth + (line - smooth).clamp(-0.7, 0.7) * agree + island * ramp(-0.3, -1.0, line)
            })
            .collect();
        let edge: Vec<f32> = bank.iter().zip(&near).map(|(bank, near)| bank.min(near.outside)).collect();
        let raw: Vec<f32> = (0..count).map(|i| lattice(i)).map(|(ix, iz)| smooth(&self.ground, ix, iz)).collect();
        let Dressed { kind, snow, snow_line } = dress(&without_streams(&self.kind), &raw, salt ^ 0x41);
        let cliff = crags::share(&self.kind, |kind| kind == GroundKind::Cliff);
        let mut ground = crags::broken(&raw, &cliff, &edge, salt ^ 0x31);
        crags::terrace(&mut ground, &crags::share(&kind, crags::farmed), &edge);
        let mut water = Vec::with_capacity(count);
        let mut flow = Vec::with_capacity(count);
        for i in 0..count {
            let (ix, iz) = lattice(i);
            let around = between(ix, iz);
            let p = Vec2::new(ix as f32, iz as f32) * 0.5;
            let mut surface: f32 = around.iter().map(|(i, w)| level[*i] * w).sum();
            let mut current: Vec2 = around.iter().map(|(i, w)| self.flow[*i] * w).sum();
            let (bank, stream) = (bank[i], near[i]);
            let bed = &mut ground[i];
            if bank < 0.0 {
                // The generator keeps its beds shallow enough to reason
                // about. The eye wants a shelf that falls away.
                let sea = around.iter().any(|(i, _)| self.kind[*i] == GroundKind::Seabed);
                let ford = around.iter().any(|(i, _)| self.kind[*i] == GroundKind::Ford);
                let off = -bank;
                let bend = if trunk[i].outside < 3.0 { trunk[i].bar } else { 0.0 };
                let pool = (ramp(0.30, 0.75, noise(p * 0.15, salt ^ 0x24)) * 0.7 + 0.3 - bend * 0.6).clamp(0.0, 1.0);
                let depth = if ford {
                    (off * 0.25).min(0.11)
                } else if sea {
                    off * 0.16 + (off - 3.0).max(0.0) * 0.16
                } else {
                    (off * (0.22 + pool * 0.40)).min(0.45 + pool * 1.05) + (off - 1.8).max(0.0) * 0.35
                };
                *bed = surface - depth.min(8.0);
                current *= 1.35 - pool * 0.8;
            } else if bank < 2.0 {
                // Banks know which way the water beside them runs.
                if trunk[i].outside < 3.0 {
                    current = trunk[i].flow;
                }
                *bed = bed.max(surface + bank.min(0.5) * (0.12 + running[i] * 0.10));
            }
            if stream.outside < bank && stream.outside < 4.0 {
                // A streamlet is narrower than the lattice can cut, so its
                // hollow is cut wider and the water finds its own edge in it.
                let hollow = stream.level - 0.05 - (stream.reach * 0.35).min(0.25) + (stream.outside + 0.1).max(0.0) * 0.28;
                *bed = bed.min(hollow.max(stream.level - 0.4));
                surface = stream.level;
                current = stream.flow;
            }
            water.push(surface);
            flow.push(current);
        }
        // Near enough to a streamlet's line that some sample always counts as wet.
        let shore = bank.iter().zip(&near).map(|(bank, near)| bank.min(near.outside + near.reach - near.reach.max(0.38))).collect();
        WorldFields {
            digest: self.digest,
            split: natural_split(&ground),
            ground,
            water,
            shore,
            banks: bank,
            streams,
            flow,
            kind,
            snow,
            snow_line,
            site: self.site,
            roads: self.roads.into_iter().map(|road| Road { points: rounded(&road.points), ..road }).collect(),
            seats: self.seats,
            verge: crags::verge(&self.kind, &self.ground),
            furrow: self.plot.iter().map(|plot| plot.checked_sub(1).map_or(0.0, |plot| self.bearing[plot as usize])).collect(),
            plot: self.plot,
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
            courses: vec![Course {
                rises: true,
                points: (0..=235)
                    .map(|x| streams::CoursePoint { at: Vec2::new(x as f32 - 31.5, 68.5), width: 0.8, level: 1.45 - x as f32 * 0.006, bar: 0.0 })
                    .collect(),
                ..default()
            }],
            plot: vec![0; TILES * TILES],
            bearing: Vec::new(),
        }
    }

    #[test]
    fn water_lies_over_its_bed_and_land_stands_clear_of_it() {
        let fields = coast().into_fields();
        for i in 0..LATTICE * LATTICE {
            if fields.shore[i] < 0.0 {
                assert!(fields.ground[i] < fields.water[i], "no bed at {i}");
            } else {
                // A streamlet's hollow is wider than its water.
                let hollow = if fields.shore[i] < fields.banks[i] { 0.35 } else { 0.0 };
                assert!(fields.ground[i] >= fields.water[i] - hollow, "drowned land at {i}");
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
        let stream = &fields.streams[0];
        assert!(stream.points.last().unwrap().at.x > 167.0, "it ends in the sea");
        for (i, point) in stream.points.iter().enumerate() {
            let place = |v: f32| ((v - lattice_at(0)) * 2.0).round() as usize;
            let (x, z) = (place(point.at.x), place(point.at.y));
            let wet = (z - 1..=z + 1).any(|z| (x.saturating_sub(1)..=x + 1).any(|x| fields.shore[z * LATTICE + x] < 0.0));
            assert!(wet, "dry at point {i}, {}", point.at);
            assert!((point.at.y - 68.5).abs() < 1.5, "the stream left its valley at {}", point.at);
        }
        assert!(fields.shore[210 * LATTICE + 200] > 0.0);
    }

    #[test]
    fn a_road_keeps_its_ends_and_loses_its_corners() {
        let road = &coast().into_fields().roads[0];
        assert_eq!(road.points[0], Vec2::ZERO);
        assert_eq!(road.points[3], Vec2::new(2.0, 1.0));
        assert!(road.points[1].y > 0.05);
    }
}
