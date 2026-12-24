//! Streams and wadis. Each is followed from its head to its mouth, so none
//! begins or ends in the middle of nowhere: heads fade in, and a course that
//! would have to climb dries out before it.

use super::erosion::Drainage;
use super::grid::*;
use super::layout::Layout;
use crate::fx;
use crate::math::{Fx, V2};

/// Rain below which water does not last the year.
pub const ARID: Fx = fx!("0.27");
/// Deepest cut a stream makes through a rise in its way.
const DEEPEST_CUT: Fx = fx!("0.7");
/// Lowest a stream may lie under the water it runs into.
const DEEPEST_FILL: Fx = fx!("0.2");
/// Drought a stream lives through, in tiles times missing rain.
const HARDINESS: Fx = fx!("2.6");
/// Cells over which a head fades in or a dying wadi fades out.
const FADE: usize = 8;
const SHORTEST: u32 = 7;
/// Land that must drain through a dry bed before a flood carves it.
const WADI_LAND: u32 = 700;
const SHORTEST_WADI: u32 = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ChannelKind {
    #[default]
    None,
    /// A river of the plan: never waded but at its fords.
    Trunk,
    Stream,
    /// Dry but for the flood.
    Wadi,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Bed {
    #[default]
    Mud,
    Sand,
    Gravel,
    Stone,
}

/// Where the water of a cell goes and how much of it there is.
pub struct Brooks {
    pub kind: Vec<ChannelKind>,
    /// Bank to bank, in tiles.
    pub width: Vec<Fx>,
    pub depth: Vec<Fx>,
    /// Water surface, in a wadi the level a flood would reach.
    pub level: Vec<Fx>,
    pub down: Vec<u32>,
    /// Second row of a wide channel.
    spare: Vec<bool>,
}

pub fn run(l: &Layout, flow: Drainage, rain: &[Fx], walkable: &[bool], z: &mut [Fx], still: &[Fx]) -> Brooks {
    let Drainage { order, down, area } = flow;
    let runoff: Vec<Fx> = (0..CELLS).map(|i| rain[i] * i64::from(area[i])).collect();
    let next = |i: usize| down[i] as usize;
    // The level of the water each cell drains to.
    let mut outlet = vec![Fx::MIN / 4; CELLS];
    for &i in &order {
        let i = i as usize;
        if l.water(i) {
            outlet[i] = still[i];
        } else if next(i) != i {
            outlet[i] = outlet[next(i)];
        }
    }

    let mut kind = vec![ChannelKind::None; CELLS];
    let mut level = vec![Fx::ZERO; CELLS];
    let mut steps = vec![0u32; CELLS];
    let mut thirst = vec![Fx::ZERO; CELLS];
    // What the cells above hand down.
    let mut arriving = vec![ChannelKind::None; CELLS];
    let mut from_above = vec![Fx::MAX; CELLS];
    let mut dried: Vec<usize> = Vec::new();
    for &i in order.iter().rev() {
        let i = i as usize;
        if l.water(i) {
            continue;
        }
        let missing = ARID - rain[i];
        let own = if missing <= Fx::ZERO && runoff[i] > 125 {
            ChannelKind::Stream
        } else if missing > Fx::ZERO && area[i] > WADI_LAND {
            ChannelKind::Wadi
        } else {
            ChannelKind::None
        };
        thirst[i] = (thirst[i] + missing).max(Fx::ZERO);
        let here = match arriving[i] {
            ChannelKind::Stream if thirst[i] > HARDINESS => ChannelKind::Wadi,
            ChannelKind::Stream => ChannelKind::Stream,
            ChannelKind::Wadi if own == ChannelKind::Stream && thirst[i] == Fx::ZERO => own,
            ChannelKind::Wadi => ChannelKind::Wadi,
            _ => own,
        };
        if here == ChannelKind::None {
            continue;
        }
        let surface = (z[i] - fx!("0.05")).min(from_above[i]);
        if z[i] - surface > DEEPEST_CUT || outlet[i] - surface > DEEPEST_FILL || (!walkable[i] && z[i] - surface > fx!("0.2")) {
            if from_above[i] < Fx::MAX {
                dried.push(i);
            }
            continue;
        }
        kind[i] = here;
        level[i] = surface.max(outlet[i]);
        let j = next(i);
        if j != i && !l.water(j) {
            steps[j] = steps[j].max(steps[i] + 1);
            thirst[j] = thirst[j].max(thirst[i]);
            from_above[j] = from_above[j].min(level[i]);
            if arriving[j] != ChannelKind::Stream {
                arriving[j] = here;
            }
        }
    }

    let mut mouths: Vec<usize> = Vec::new();
    for i in (0..CELLS).filter(|&i| kind[i] != ChannelKind::None) {
        let j = next(i);
        if j == i || l.water(j) || kind[j] == ChannelKind::None {
            mouths.push(i);
        }
    }
    for i in mouths {
        if steps[i] < if kind[i] == ChannelKind::Wadi { SHORTEST_WADI } else { SHORTEST } {
            forget(i, &mut kind, &down);
        }
    }

    let mut width = vec![Fx::ZERO; CELLS];
    for i in 0..CELLS {
        let full = match kind[i] {
            ChannelKind::Stream => fx!("0.75") + (runoff[i] / 420).min(fx!("1.5")),
            ChannelKind::Wadi => fx!("0.9") + (Fx::from_num(area[i]) / 900).min(fx!("1.9")),
            _ => continue,
        };
        width[i] = full * (steps[i] as i64 + 1).min(FADE as i64) / FADE as i64;
    }
    for stop in dried {
        // Everything that ran into the dry place fades out before it.
        let mut row = vec![stop];
        for k in 0..FADE {
            let above = |i: usize| neighbours(SIDE, i).map(|n| n.1).filter(move |&j| next(j) == i && j != i);
            row = row.into_iter().flat_map(above).filter(|&j| kind[j] != ChannelKind::None).collect();
            for &i in &row {
                kind[i] = ChannelKind::Wadi;
                width[i] = width[i] * (k as i64 + 1) / (FADE as i64 + 1);
            }
        }
    }

    let mut depth: Vec<Fx> = (0..CELLS)
        .map(|i| match kind[i] {
            ChannelKind::Stream => fx!("0.07") + width[i] * fx!("0.06"),
            ChannelKind::Wadi => fx!("0.05") + width[i] * fx!("0.05"),
            _ => Fx::ZERO,
        })
        .collect();
    for i in (0..CELLS).filter(|&i| kind[i] != ChannelKind::None) {
        z[i] = level[i] - depth[i];
        for (j, d2) in disc(i, 2) {
            if kind[j] == ChannelKind::None && !l.water(j) {
                let bank = level[i] + fx!("0.02");
                let far = root(d2) - fx!("0.6");
                z[j] = z[j].min(bank + far * fx!("0.34"));
                if d2 <= 2 {
                    z[j] = z[j].max(bank);
                }
            }
        }
    }
    let spare = broaden(l, &mut kind, &mut width, &mut level, &mut depth, z);
    Brooks { kind, width, depth, level, down, spare }
}

/// Unmark a channel too short to be one, from its mouth up.
fn forget(mouth: usize, kind: &mut [ChannelKind], down: &[u32]) {
    let mut stack = vec![mouth];
    while let Some(i) = stack.pop() {
        kind[i] = ChannelKind::None;
        stack.extend(neighbours(SIDE, i).map(|n| n.1).filter(|&j| down[j] as usize == i && kind[j] != ChannelKind::None));
    }
}

/// Wide channels take a second row of cells.
fn broaden(l: &Layout, kind: &mut [ChannelKind], width: &mut [Fx], level: &mut [Fx], depth: &mut [Fx], z: &mut [Fx]) -> Vec<bool> {
    let mut spare = vec![false; CELLS];
    let wide: Vec<usize> = (0..CELLS).filter(|&i| kind[i] != ChannelKind::None && width[i] > fx!("1.5")).collect();
    for i in wide {
        for j in [i + 1, i + SIDE, i + SIDE + 1] {
            if j < CELLS && !l.water(j) && kind[j] == ChannelKind::None && (z[j] - z[i]).abs() < fx!("0.5") {
                (kind[j], width[j], level[j], depth[j]) = (kind[i], width[i], level[i], depth[i]);
                z[j] = level[i] - depth[i];
                spare[j] = true;
            }
        }
    }
    spare
}

/// One stretch of channel of a single kind, from upstream to downstream.
pub struct Reach {
    pub kind: ChannelKind,
    pub from: ReachEnd,
    pub to: ReachEnd,
    /// Dry for part of the year.
    pub seasonal: bool,
    pub points: Vec<ReachPoint>,
}

/// What a reach meets at its head or mouth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum ReachEnd {
    /// Water rises here, or sinks into the ground.
    #[default]
    Ground,
    Sea,
    Lake,
    /// Another reach, or the next stretch of the same water.
    Reach,
    /// The edge of the lattice.
    Edge,
}

#[derive(Clone, Copy, Debug)]
pub struct ReachPoint {
    pub at: V2,
    pub width: Fx,
    pub depth: Fx,
    pub level: Fx,
    pub bed: Bed,
    /// Water passing in a wet season: width times depth.
    pub discharge: Fx,
    /// Which bank a bar builds on: up to one on the left, minus one on the right.
    pub bar: Fx,
    /// How far the outer bank of a bend is scoured, zero to one.
    pub pool: Fx,
}

impl Reach {
    pub fn new(kind: ChannelKind, seasonal: bool, mut points: Vec<ReachPoint>) -> Reach {
        const SPAN: usize = 5;
        for k in 0..points.len() {
            let (a, b) = (k.saturating_sub(SPAN), (k + SPAN).min(points.len() - 1));
            let (into, out) = (points[k].at.sub(points[a].at), points[b].at.sub(points[k].at));
            let long = into.len() * out.len();
            let turn = if long > Fx::ONE { (into.x * out.y - into.y * out.x) / long } else { Fx::ZERO };
            let p = &mut points[k];
            p.bar = (turn * fx!("1.4")).clamp(-Fx::ONE, Fx::ONE);
            p.pool = p.bar.abs();
            p.discharge = p.width * p.depth;
        }
        Reach { kind, from: ReachEnd::Ground, to: ReachEnd::Ground, seasonal, points }
    }
}

fn cell_of(p: &ReachPoint) -> usize {
    let at = |v: Fx| (v.floor().to_num::<i32>() + APRON as i32) as usize;
    at(p.at.y) * SIDE + at(p.at.x)
}

/// Note what every reach comes from and runs into.
pub fn join_ends(l: &Layout, reaches: &mut [Reach]) {
    let mut last = vec![0u32; CELLS];
    let mut shared = vec![false; CELLS];
    for (n, reach) in (1u32..).zip(reaches.iter()) {
        for i in reach.points.iter().map(cell_of) {
            shared[i] |= last[i] != 0 && last[i] != n;
            last[i] = n;
        }
    }
    let rivers: Vec<Vec<usize>> = l.threads().cloned().collect();
    // Two rivers meet bank to bank before their middles touch.
    let joined = |reach: &Reach, p: &ReachPoint| {
        let i = cell_of(p);
        reach.kind == ChannelKind::Trunk
            && rivers.iter().any(|line| line[0] != cell_of(&reach.points[0]) && line.iter().any(|&j| gap2(i, j) <= 25))
    };
    let meet = |reach: &Reach, p: &ReachPoint| {
        let i = cell_of(p);
        let near = |marks: &[bool]| disc(i, 4).any(|(j, _)| marks[j]);
        let (x, y) = xy(i);
        if near(&l.sea) {
            ReachEnd::Sea
        } else if near(&l.lake) {
            ReachEnd::Lake
        } else if x.min(y) < 3 || x.max(y) + 3 >= SIDE {
            ReachEnd::Edge
        } else if shared[i] || joined(reach, p) || (reach.kind != ChannelKind::Trunk && l.river[i]) {
            ReachEnd::Reach
        } else {
            ReachEnd::Ground
        }
    };
    let ends: Vec<_> = reaches.iter().map(|r| (meet(r, &r.points[0]), meet(r, &r.points[r.points.len() - 1]))).collect();
    for (reach, (from, to)) in reaches.iter_mut().zip(ends) {
        (reach.from, reach.to) = (from, to);
    }
}

pub fn bed_of(kind: ChannelKind, slope: Fx, soaked: bool) -> Bed {
    if slope > fx!("0.24") {
        Bed::Stone
    } else if kind == ChannelKind::Wadi {
        if slope > fx!("0.09") { Bed::Gravel } else { Bed::Sand }
    } else if soaked && slope < fx!("0.05") {
        Bed::Mud
    } else {
        Bed::Gravel
    }
}

impl Brooks {
    /// The network as lines. A line ends at still water, at the edge of the
    /// lattice, on a point of another line, or by fading out.
    pub fn reaches(&self, l: &Layout, bed: &[Bed]) -> Vec<Reach> {
        let on = |i: usize| self.kind[i] != ChannelKind::None && !self.spare[i];
        let mut fed = vec![false; CELLS];
        for i in (0..CELLS).filter(|&i| on(i)) {
            fed[self.down[i] as usize] = true;
        }
        let trail = |head: usize| {
            let mut path = vec![head];
            loop {
                let i = path[path.len() - 1];
                let j = self.down[i] as usize;
                if j == i || !(on(j) || l.water(j)) {
                    break;
                }
                path.push(j);
                if l.water(j) {
                    break;
                }
            }
            path
        };
        let mut trails: Vec<Vec<usize>> = (0..CELLS)
            .filter(|&i| on(i) && !fed[i])
            .map(trail)
            .collect();
        trails.sort_by_key(|t| (std::cmp::Reverse(t.len()), t[0]));
        let mut drawn = vec![false; CELLS];
        let mut out = Vec::new();
        for path in trails {
            let mut points: Vec<ReachPoint> = Vec::new();
            let mut kind = self.kind[path[0]];
            for &i in &path {
                let last = points.last().copied();
                let point = match last {
                    // In still water the line keeps the size it arrived with.
                    Some(last) if l.water(i) => ReachPoint { at: place(i), ..last },
                    _ => ReachPoint { at: place(i), width: self.width[i], depth: self.depth[i], level: self.level[i], bed: bed[i], discharge: Fx::ZERO, bar: Fx::ZERO, pool: Fx::ZERO },
                };
                points.push(point);
                if on(i) && self.kind[i] != kind {
                    out.push(Reach::new(kind, kind == ChannelKind::Wadi, std::mem::replace(&mut points, vec![point])));
                    kind = self.kind[i];
                }
                if drawn[i] {
                    break;
                }
                drawn[i] = true;
            }
            if points.len() > 1 {
                out.push(Reach::new(kind, kind == ChannelKind::Wadi, points));
            }
        }
        out
    }
}
