//! What parts one field from the next: hedges, dry stone walls, or nothing.

use std::collections::HashMap;

use bevy::prelude::*;

use super::plants::{Placed, Plant};
use crate::render::core::crags;
use crate::render::core::noise::{draw, noise};
use crate::render::core::sim_source::{APRON, GroundKind, LATTICE, TILES, WorldFields};

/// Length of the hedge and wall models.
pub const PIECE: f32 = 1.5;
/// A plot with less edge than this is a kitchen garden, open on all sides.
const SHORTEST: f32 = 18.0;

/// Lines where a share crosses a half, in world units, with the shared side
/// on the right.
pub fn contours(share: &[f32]) -> Vec<Vec<Vec2>> {
    const HALF: f32 = 0.5;
    let at = |x: usize, z: usize| share[z * LATTICE + x];
    // Every crossed cell edge is named by its low corner and its direction.
    let crossing = |x: usize, z: usize, down: bool| {
        let (a, b) = (at(x, z), if down { at(x, z + 1) } else { at(x + 1, z) });
        let t = (HALF - a) / (b - a);
        let step = if down { Vec2::Y } else { Vec2::X };
        (Vec2::new(x as f32, z as f32) + step * t) * 0.5 - APRON as f32
    };
    let mut next: HashMap<(usize, usize, bool), (usize, usize, bool)> = HashMap::new();
    for z in 0..LATTICE - 1 {
        for x in 0..LATTICE - 1 {
            let inside = [at(x, z), at(x + 1, z), at(x + 1, z + 1), at(x, z + 1)].map(|v| v > HALF);
            if inside.iter().all(|v| *v == inside[0]) {
                continue;
            }
            let sides = [(x, z, false), (x + 1, z, true), (x, z + 1, false), (x, z, true)];
            // Walking round the cell, the line enters where it goes from
            // outside to inside and leaves where it comes out again.
            let entries = (0..4).filter(|k| !inside[*k] && inside[(k + 1) % 4]);
            for enter in entries {
                let leave = (1..4).map(|step| (enter + step) % 4).find(|k| inside[*k] && !inside[(k + 1) % 4]);
                if let Some(leave) = leave {
                    next.insert(sides[leave], sides[enter]);
                }
            }
        }
    }
    let entered: std::collections::HashSet<_> = next.values().copied().collect();
    let mut starts: Vec<_> = next.keys().copied().collect();
    // Open lines first, from their beginning; what is left are loops.
    starts.sort_unstable_by_key(|key| (entered.contains(key), *key));
    let mut lines = Vec::new();
    for start in starts {
        let mut line = Vec::new();
        let mut key = start;
        while let Some(after) = next.remove(&key) {
            line.push(crossing(key.0, key.1, key.2));
            key = after;
        }
        if !line.is_empty() {
            line.push(crossing(key.0, key.1, key.2));
            lines.push(line);
        }
    }
    lines
}

/// Points `PIECE` apart along a line, with the direction it runs there.
pub fn paced(line: &[Vec2], shortest: f32) -> Vec<(Vec2, Vec2)> {
    let length: f32 = line.windows(2).map(|ends| ends[0].distance(ends[1])).sum();
    if length < shortest {
        return Vec::new();
    }
    let mut corners = vec![line[0]];
    let mut walked = 0.0;
    for ends in line.windows(2) {
        let span = ends[0].distance(ends[1]);
        while span > 0.0 && walked + span >= corners.len() as f32 * PIECE {
            let t = (corners.len() as f32 * PIECE - walked) / span;
            corners.push(ends[0].lerp(ends[1], t));
        }
        walked += span;
    }
    corners.windows(2).map(|ends| ((ends[0] + ends[1]) * 0.5, (ends[1] - ends[0]).normalize_or(Vec2::X))).collect()
}

pub fn placed(fields: &WorldFields, roads: &[bool]) -> Vec<Placed> {
    let salt = fields.identity as u32 ^ 0xf1e1d;
    let tile = |p: Vec2| {
        let hold = |v: f32| ((v + APRON as f32).max(0.0) as usize).min(TILES - 1);
        hold(p.y) * TILES + hold(p.x)
    };
    let mut out = Vec::new();
    for kind in GroundKind::ALL.into_iter().filter(|kind| crags::farmed(*kind)) {
        for line in contours(&crags::share(&fields.kind, |k| k == kind)) {
            for (n, (at, along)) in paced(&line, SHORTEST).into_iter().enumerate() {
                let beside = [at + along.perp() * 0.9, at - along.perp() * 0.9];
                // Two plots share one edge; the first kind of the two plants it.
                let shared = beside.iter().any(|p| {
                    let other = fields.kind[tile(*p)];
                    crags::farmed(other) && (other as usize) < kind as usize
                });
                let place = |p: &Vec2| roads[tile(*p)] || fields.kind[tile(*p)] == GroundKind::Cliff;
                if shared || beside.iter().any(place) || place(&at) {
                    continue;
                }
                let shore = fields.shore[((at.y + APRON as f32) * 2.0) as usize * LATTICE + ((at.x + APRON as f32) * 2.0) as usize];
                let roll = |k: u32| draw(n as i32, at.x as i32 * 1000 + at.y as i32, salt ^ k);
                if shore < 0.8 || roll(1) < 0.09 {
                    continue;
                }
                // The pear hedges the plots that no brook reaches.
                let dry = noise(at * 0.021, salt ^ 0x9ea) > 0.6;
                let plant = match noise(at * 0.043, salt) {
                    v if v < 0.46 && dry => Plant::PricklyPear,
                    v if v < 0.46 => Plant::Hedge,
                    v if v < 0.66 && roll(3) < 0.08 => Plant::TumbledWall,
                    v if v < 0.66 => Plant::DryWall,
                    _ => continue,
                };
                let turn = -along.y.atan2(along.x) + if roll(2) < 0.5 { std::f32::consts::PI } else { 0.0 };
                out.push(Placed { plant, at, scale: 1.0, turn });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_plot_is_walked_once_around() {
        let centre = Vec2::new(100.0, 80.0);
        let share: Vec<f32> = (0..LATTICE * LATTICE)
            .map(|i| {
                let p = Vec2::new((i % LATTICE) as f32, (i / LATTICE) as f32) * 0.5 - APRON as f32;
                (0.5 + (10.0 - p.distance(centre)) * 0.5).clamp(0.0, 1.0)
            })
            .collect();
        let lines = contours(&share);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0][0], *lines[0].last().unwrap());
        assert!(lines[0].iter().all(|p| (p.distance(centre) - 10.0).abs() < 0.1));
        let pieces = paced(&lines[0], SHORTEST);
        assert_eq!(pieces.len(), (std::f32::consts::TAU * 10.0 / PIECE) as usize);
        assert!(pieces.iter().all(|(at, along)| along.dot((*at - centre).normalize()).abs() < 0.1));
    }
}
