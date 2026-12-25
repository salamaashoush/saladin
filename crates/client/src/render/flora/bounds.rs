//! What people put round a field, and why.
//!
//! Grain lies open, for beasts are let onto the stubble, and so do groves, which
//! they graze under. What a goat would ruin in a night, gardens and vines, is
//! closed all the way round with one way in. Neighbours close theirs together,
//! out of what the land gives them: stones where the soil is thin, prickly pear
//! where it is dry, a hedge elsewhere. Scraps and strips are not worth it.

use std::collections::HashMap;

use bevy::prelude::*;

use super::plants::{Placed, Plant};
use crate::render::core::crags;
use crate::render::core::sim_source::{APRON, GroundKind, TILES, WorldFields};

/// Length of the hedge and wall models.
const PIECE: f32 = 1.5;
/// Less edge than this is a corner of a field and not a field.
const SHORTEST: f32 = 18.0;
/// Soil poorer than this turns up more stones than a plough can live with.
const THIN: f32 = 0.42;
const DRY: f32 = 0.34;
/// Tiles of the smallest ground worth closing.
const SMALLEST: usize = 24;
/// How near to round it is, a disc being one and a square four fifths.
const COMPACT: f32 = 0.5;

/// Lines where a share crosses a half, in world units, with the shared side
/// on the right, for a piece of the land that many samples wide from its low corner.
fn contours(share: &[f32], wide: usize, corner: Vec2) -> Vec<Vec<Vec2>> {
    let deep = share.len() / wide;
    const HALF: f32 = 0.5;
    let at = |x: usize, z: usize| share[z * wide + x];
    // Every crossed cell edge is named by its low corner and its direction.
    let crossing = |x: usize, z: usize, down: bool| {
        let (a, b) = (at(x, z), if down { at(x, z + 1) } else { at(x + 1, z) });
        let t = (HALF - a) / (b - a);
        let step = if down { Vec2::Y } else { Vec2::X };
        (Vec2::new(x as f32, z as f32) + step * t) * 0.5 + corner
    };
    let mut next: HashMap<(usize, usize, bool), (usize, usize, bool)> = HashMap::new();
    for z in 0..deep - 1 {
        for x in 0..wide - 1 {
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
fn paced(line: &[Vec2], shortest: f32) -> Vec<(Vec2, Vec2)> {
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

fn precious(kind: GroundKind) -> bool {
    matches!(kind, GroundKind::Garden | GroundKind::Vineyard)
}

/// A piece of fence and the ground it helps to close.
pub struct Fence {
    pub placed: Placed,
    pub closes: u16,
}

/// The line round some tiles.
fn outline(tiles: &[usize]) -> Vec<Vec<Vec2>> {
    const ROOM: usize = 2;
    let places = || tiles.iter().map(|i| (i % TILES, i / TILES));
    let low = places().fold((TILES, TILES), |low, at| (low.0.min(at.0), low.1.min(at.1)));
    let high = places().fold((0, 0), |high, at| (high.0.max(at.0), high.1.max(at.1)));
    let wide = high.0 - low.0 + 1 + ROOM * 2;
    let mut on = vec![false; wide * (high.1 - low.1 + 1 + ROOM * 2)];
    for (x, z) in places() {
        on[(z - low.1 + ROOM) * wide + x - low.0 + ROOM] = true;
    }
    let corner = Vec2::new(low.0 as f32, low.1 as f32) - (ROOM + APRON) as f32;
    contours(&crags::softened(&on, wide), wide * 2 + 1, corner)
}

/// Precious ground that hangs together, plot by plot, side to side.
fn holdings(fields: &WorldFields) -> Vec<Vec<usize>> {
    let ours = |i: usize| fields.plot[i] != 0 && precious(fields.kind[i]);
    let mut seen = vec![false; TILES * TILES];
    let mut out = Vec::new();
    for first in 0..TILES * TILES {
        if seen[first] || !ours(first) {
            continue;
        }
        seen[first] = true;
        let mut tiles = vec![first];
        let mut next = 0;
        while let Some(&i) = tiles.get(next) {
            next += 1;
            let (x, z) = (i % TILES, i / TILES);
            let beside = [(x > 0, 1, false), (x + 1 < TILES, 1, true), (z > 0, TILES, false), (z + 1 < TILES, TILES, true)];
            for (there, step, up) in beside {
                if !there {
                    continue;
                }
                let to = if up { i + step } else { i - step };
                if !seen[to] && ours(to) {
                    seen[to] = true;
                    tiles.push(to);
                }
            }
        }
        out.push(tiles);
    }
    out
}

/// What the land gives for closing it with.
fn stuff(fields: &WorldFields, tiles: &[usize]) -> Plant {
    let mean = |of: &dyn Fn(usize) -> f32| tiles.iter().map(|i| of(*i)).sum::<f32>() / tiles.len() as f32;
    if mean(&|i| fields.site[i].fertility) < THIN {
        Plant::DryWall
    } else if mean(&|i| fields.site[i].moisture) < DRY {
        Plant::PricklyPear
    } else {
        Plant::Hedge
    }
}

fn length(line: &[Vec2]) -> f32 {
    line.windows(2).map(|ends| ends[0].distance(ends[1])).sum()
}

/// `open` answers whether anything can stand at a point, `wet` whether water
/// keeps beasts out there. The second list is what each closed tile belongs to.
pub fn placed(fields: &WorldFields, open: impl Fn(Vec2) -> bool, wet: impl Fn(Vec2) -> bool) -> (Vec<Fence>, Vec<(usize, u16)>) {
    let (mut fences, mut closed) = (Vec::new(), Vec::new());
    for (n, tiles) in holdings(fields).iter().enumerate() {
        let middle = |i: usize| Vec2::new((i % TILES) as f32, (i / TILES) as f32) + 0.5 - APRON as f32;
        if tiles.len() < SMALLEST || tiles.iter().any(|i| !open(middle(*i)) && !wet(middle(*i))) {
            continue;
        }
        let Some(line) = outline(tiles).into_iter().max_by(|a, b| length(a).total_cmp(&length(b))) else { continue };
        let round = 4.0 * std::f32::consts::PI * tiles.len() as f32 / length(&line).powi(2);
        let pieces = paced(&line, SHORTEST);
        if round < COMPACT || pieces.iter().any(|(at, _)| !open(*at) && !wet(*at)) {
            continue;
        }
        let road = |at: Vec2| fields.roads.iter().flat_map(|road| &road.points).map(|p| p.distance_squared(at)).fold(f32::MAX, f32::min);
        let gate = (0..pieces.len()).filter(|k| !wet(pieces[*k].0)).min_by(|a, b| road(pieces[*a].0).total_cmp(&road(pieces[*b].0)));
        let plant = stuff(fields, tiles);
        for (k, (at, along)) in pieces.iter().enumerate() {
            if Some(k) == gate || wet(*at) {
                continue;
            }
            let turn = -along.y.atan2(along.x) + if k % 2 == 0 { std::f32::consts::PI } else { 0.0 };
            fences.push(Fence { placed: Placed { plant, at: *at, scale: 1.0, turn }, closes: n as u16 });
        }
        closed.extend(tiles.iter().map(|i| (*i, n as u16)));
    }
    (fences, closed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::core::sim_source::LATTICE;

    #[test]
    fn what_is_closed_is_closed_all_round_with_one_way_in() {
        use crate::render::core::sim_source::{laid, read_world};
        let mut fields = read_world(&laid(11, 1));
        fields.kind.fill(GroundKind::Meadow);
        fields.plot.fill(0);
        let mut sow = |plot: u16, kind: GroundKind, x: usize| {
            for z in 100..109 {
                for x in x..x + 9 {
                    (fields.plot[z * TILES + x], fields.kind[z * TILES + x]) = (plot, kind);
                }
            }
        };
        sow(1, GroundKind::Vineyard, 100);
        sow(2, GroundKind::Garden, 109);
        sow(3, GroundKind::Wheat, 130);
        sow(4, GroundKind::Garden, 150);
        sow(5, GroundKind::Orchard, 170);
        // A strip along a road is no place to close.
        for x in 200..230 {
            (fields.plot[100 * TILES + x], fields.kind[100 * TILES + x]) = (6, GroundKind::Garden);
        }
        let built = |at: Vec2| (at + APRON as f32).distance(Vec2::new(154.0, 104.0)) < 2.0;
        let (fences, closed) = placed(&fields, |at| !built(at), |_| false);
        let plots: std::collections::BTreeSet<u16> = closed.iter().map(|(i, _)| fields.plot[*i]).collect();
        assert_eq!(plots.into_iter().collect::<Vec<_>>(), [1, 2], "neighbours in one, and nothing else");
        // The rounded corners cost a little of the 54 tiles.
        let whole = 54.0 / PIECE;
        assert!((whole * 0.85 - 1.0..whole).contains(&(fences.len() as f32)), "{} pieces", fences.len());
        let first = &fences[0];
        assert!(fences.iter().all(|fence| fence.closes == first.closes && fence.placed.plant == first.placed.plant));
    }

    #[test]
    fn a_round_plot_is_walked_once_around() {
        let centre = Vec2::new(100.0, 80.0);
        let share: Vec<f32> = (0..LATTICE * LATTICE)
            .map(|i| {
                let p = Vec2::new((i % LATTICE) as f32, (i / LATTICE) as f32) * 0.5 - APRON as f32;
                (0.5 + (10.0 - p.distance(centre)) * 0.5).clamp(0.0, 1.0)
            })
            .collect();
        let lines = contours(&share, LATTICE, Vec2::splat(-(APRON as f32)));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0][0], *lines[0].last().unwrap());
        assert!(lines[0].iter().all(|p| (p.distance(centre) - 10.0).abs() < 0.1));
        let pieces = paced(&lines[0], SHORTEST);
        assert_eq!(pieces.len(), (std::f32::consts::TAU * 10.0 / PIECE) as usize);
        assert!(pieces.iter().all(|(at, along)| along.dot((*at - centre).normalize()).abs() < 0.1));
    }
}
