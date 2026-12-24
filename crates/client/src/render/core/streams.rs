//! Joins stream tiles into running lines: each rises at a spring, widens with
//! what flows into it, and ends in open water or sinks into the ground.

use bevy::prelude::*;

use super::noise::{noise, ramp};
use super::sim_source::{APRON, GroundKind, TILES};
use super::tile_world::TileWorld;

#[derive(Clone, Copy, Debug)]
pub struct StreamPoint {
    pub at: Vec2,
    /// Half the width of the water.
    pub reach: f32,
    pub level: f32,
}

/// From the spring down.
#[derive(Clone, Debug, Default)]
pub struct Stream {
    pub points: Vec<StreamPoint>,
}

/// A stream shorter than this that reaches nothing is a puddle, not drawn.
const SHORTEST: usize = 8;
/// Tiles over which a stream that reaches nothing dwindles.
const SINKING: f32 = 9.0;
const STEPS: [(isize, isize); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

fn neighbour(i: usize, (dx, dz): (isize, isize)) -> Option<usize> {
    let (x, z) = ((i % TILES).checked_add_signed(dx)?, (i / TILES).checked_add_signed(dz)?);
    (x < TILES && z < TILES).then_some(z * TILES + x)
}

fn centre(i: usize) -> Vec2 {
    Vec2::new((i % TILES) as f32, (i / TILES) as f32) + 0.5 - APRON as f32
}

/// Where each stream tile empties: the wet neighbour its current points at.
fn downstream(world: &TileWorld) -> Vec<Option<usize>> {
    let wet = |i: usize| world.shore[i] < 0.0;
    let stream = |i: usize| world.kind[i] == GroundKind::Stream && !wet(i);
    (0..TILES * TILES)
        .map(|i| {
            if !stream(i) {
                return None;
            }
            let along = world.flow[i].normalize_or_zero();
            STEPS
                .into_iter()
                .filter_map(|step| {
                    let j = neighbour(i, step)?;
                    let turn = Vec2::new(step.0 as f32, step.1 as f32).normalize().dot(along);
                    ((stream(j) || wet(j)) && turn > 0.3).then_some((j, turn))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(j, _)| j)
        })
        .collect()
}

/// Tiles in the order water passes them, and how many lie above each.
fn gathered(next: &[Option<usize>], on: &[bool]) -> Vec<u32> {
    let mut above = vec![0u32; next.len()];
    for i in next.iter().flatten() {
        above[*i] += 1;
    }
    let mut gathered: Vec<u32> = on.iter().map(|on| u32::from(*on)).collect();
    let mut ready: Vec<usize> = (0..next.len()).filter(|i| on[*i] && above[*i] == 0).collect();
    while let Some(i) = ready.pop() {
        if let Some(j) = next[i] {
            gathered[j] += gathered[i];
            above[j] -= 1;
            if above[j] == 0 && on[j] {
                ready.push(j);
            }
        }
    }
    gathered
}

pub fn trace(world: &TileWorld) -> Vec<Stream> {
    let wet = |i: usize| world.shore[i] < 0.0;
    let on: Vec<bool> = (0..TILES * TILES).map(|i| world.kind[i] == GroundKind::Stream && !wet(i)).collect();
    let next = downstream(world);
    let gathered = gathered(&next, &on);
    let mut fed = vec![false; on.len()];
    for i in next.iter().flatten() {
        fed[*i] = true;
    }
    let mut heads: Vec<usize> = (0..on.len()).filter(|i| on[*i] && !fed[*i]).collect();
    // Follow the longest first, so a side arm joins a trunk and not the reverse.
    let length = |head: usize| {
        let mut n = 0u32;
        let mut at = Some(head);
        while let Some(i) = at.filter(|_| n < 4000) {
            n += 1;
            at = next[i];
        }
        n
    };
    heads.sort_by_key(|head| (std::cmp::Reverse(length(*head)), *head));
    let mut owner = vec![u32::MAX; on.len()];
    let mut streams = Vec::new();
    for (id, head) in heads.into_iter().enumerate() {
        let mut tiles = vec![head];
        let mut at = head;
        let mut lands = false;
        while let Some(j) = next[at] {
            if tiles.len() > 4000 {
                break;
            }
            tiles.push(j);
            if wet(j) || owner[j] != u32::MAX {
                lands = true;
                break;
            }
            at = j;
        }
        // Two tiles of one channel side by side would run as twins.
        let beside = tiles
            .iter()
            .filter(|i| STEPS.iter().any(|step| neighbour(**i, *step).is_some_and(|j| owner[j] != u32::MAX)))
            .count();
        if beside * 10 > tiles.len() * 6 || (!lands && tiles.len() < SHORTEST) {
            continue;
        }
        for i in &tiles {
            if on[*i] {
                owner[*i] = id as u32;
            }
        }
        streams.push(run(world, &tiles, &gathered, lands));
    }
    streams
}

fn relaxed(points: &mut [Vec2], rounds: usize) {
    for _ in 0..rounds {
        let old = points.to_vec();
        for i in 1..old.len().saturating_sub(1) {
            points[i] = old[i] * 0.4 + (old[i - 1] + old[i + 1]) * 0.3;
        }
    }
}

fn run(world: &TileWorld, tiles: &[usize], gathered: &[u32], lands: bool) -> Stream {
    let salt = world.digest as u32 ^ 0x5712;
    let mut line: Vec<Vec2> = tiles.iter().map(|i| centre(*i)).collect();
    relaxed(&mut line, 6);
    let mut level: Vec<f32> = tiles
        .iter()
        .map(|i| if world.shore[*i] < 0.0 { world.water[*i] } else { world.ground[*i] - 0.05 })
        .collect();
    for i in 1..level.len() {
        level[i] = level[i].min(level[i - 1]);
    }
    let last = line.len() - 1;
    let mut points = Vec::with_capacity(line.len() * 2);
    for step in 0..=last * 2 {
        let (i, t) = (step / 2, (step % 2) as f32 * 0.5);
        let j = (i + 1).min(last);
        let gathered = gathered[tiles[i]].min(400) as f32;
        let mut at = line[i].lerp(line[j], t);
        let along = (line[(i + 1).min(last)] - line[i.saturating_sub(1)]).normalize_or(Vec2::X);
        let (walked, left) = (i as f32 + t, (last - i) as f32 - t);
        // The generator steps from tile to tile; water wanders between them.
        let free = ramp(0.0, 4.0, walked) * ramp(0.0, 4.0, left);
        at += along.perp() * (noise(Vec2::new(walked * 0.21, tiles[0] as f32), salt) - 0.5) * 1.3 * free;
        let pool = noise(Vec2::new(walked * 0.33, tiles[0] as f32 + 9.0), salt);
        let mut reach = (0.13 + 0.028 * gathered.sqrt()).min(0.55) * (0.45 + pool * 1.25);
        // It wells up in a small basin.
        reach = reach.max(0.52 * (1.0 - ramp(0.4, 1.8, walked)));
        if !lands {
            reach *= ramp(0.0, SINKING, left);
        }
        points.push(StreamPoint { at, reach, level: level[i] + (level[j] - level[i]) * t });
    }
    Stream { points }
}

/// Nearest stream water to a point: tiles outside its edge, its level and its
/// current.
#[derive(Clone, Copy)]
pub struct Near {
    pub outside: f32,
    pub level: f32,
    pub flow: Vec2,
    pub reach: f32,
}

impl Near {
    pub const NONE: Self = Self { outside: f32::MAX, level: 0.0, flow: Vec2::ZERO, reach: 0.0 };
}

/// The stream water around every sample of a square map of `side` samples
/// across the apron and all, out to `margin` tiles from its edge.
pub fn chart(streams: &[Stream], side: usize, margin: f32) -> Vec<Near> {
    let scale = (side - 1) as f32 / TILES as f32;
    let mut near = vec![Near::NONE; side * side];
    for stream in streams {
        for ends in stream.points.windows(2) {
            let (a, b) = (ends[0], ends[1]);
            let pad = Vec2::splat(a.reach.max(b.reach) + margin);
            let sample = |v: f32| ((v + APRON as f32) * scale).clamp(0.0, (side - 1) as f32);
            let (low, high) = (a.at.min(b.at) - pad, a.at.max(b.at) + pad);
            let along = b.at - a.at;
            let span = along.length();
            let fall = ((a.level - b.level) / span.max(0.01)).clamp(0.0, 0.5);
            for z in sample(low.y).ceil() as usize..=sample(high.y) as usize {
                for x in sample(low.x).ceil() as usize..=sample(high.x) as usize {
                    let p = Vec2::new(x as f32, z as f32) / scale - APRON as f32 - a.at;
                    let t = (p.dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
                    let reach = a.reach + (b.reach - a.reach) * t;
                    let outside = p.distance(along * t) - reach;
                    let here = &mut near[z * side + x];
                    if outside < here.outside && reach > 0.02 {
                        // Water hurries through the narrows and idles in pools.
                        let speed = 0.35 + fall * 2.5 + (0.45 - reach).max(0.0);
                        *here = Near {
                            outside,
                            level: a.level + (b.level - a.level) * t,
                            flow: along / span.max(1e-4) * speed,
                            reach,
                        };
                    }
                }
            }
        }
    }
    near
}
