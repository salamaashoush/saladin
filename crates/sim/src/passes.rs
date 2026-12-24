//! The country in the large: which stretch of open ground leads to which. A long
//! way is found here first and then looked for in detail only along it, so the
//! far side of a mountain costs no more than the same distance over a plain.

use crate::fortress::Layer;
use crate::map::Tile;
use crate::math::{Fx, V2, dist};
use crate::pathfinding::{AStar, Ground, Spot, Way};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Tiles along the side of one block.
const BLOCK: i32 = 8;
/// Shorter ways are looked for directly.
const LARGE: Fx = crate::fx!("40");
/// Stretches in a corridor that is laid three abreast.
const WIDE: usize = 70;
const NOBODY: u32 = u32::MAX;

/// Open tiles of one block that are joined inside it.
struct Stretch {
    block: (i32, i32),
    middle: V2,
    /// Mean cost of a tile.
    cost: Fx,
    links: Vec<u32>,
}

pub struct Passes {
    size: i32,
    of: Vec<u32>,
    stretches: Vec<Stretch>,
}

/// Buffers of a search in the large, kept between searches.
#[derive(Default)]
pub struct Corridor {
    turn: u32,
    /// The turn a stretch was last reached in, at what cost and from where.
    seen: Vec<(u32, Fx, u32)>,
    /// The turn a stretch was last part of a corridor.
    part: Vec<u32>,
    open: BinaryHeap<Reverse<(Fx, u32)>>,
}

const AHEAD: [(i32, i32); 4] = [(1, 0), (0, 1), (1, 1), (-1, 1)];

impl Passes {
    /// Read off the land itself; whatever is built on it later is not known here.
    pub fn of(size: i32, cost: impl Fn(Tile) -> Option<Fx>, joined: impl Fn(Tile, Tile) -> bool) -> Passes {
        let index = |t: Tile| (t.ty * size + t.tx) as usize;
        let inside = |t: Tile| t.tx >= 0 && t.ty >= 0 && t.tx < size && t.ty < size;
        let costs: Vec<Option<Fx>> = (0..size * size).map(|i| cost(Tile::new(i % size, i / size))).collect();
        let open = |t: Tile| inside(t) && costs[index(t)].is_some();
        let mut out = Passes { size, of: vec![NOBODY; (size * size) as usize], stretches: Vec::new() };
        let block = |t: Tile| (t.tx / BLOCK, t.ty / BLOCK);
        let step = |a: Tile, b: Tile| {
            open(b)
                && (a.tx == b.tx || a.ty == b.ty || open(Tile::new(a.tx, b.ty)) && open(Tile::new(b.tx, a.ty)))
                && joined(a, b)
        };
        let mut line = Vec::new();
        for i in 0..size * size {
            let first = Tile::new(i % size, i / size);
            if !open(first) || out.of[index(first)] != NOBODY {
                continue;
            }
            let name = out.stretches.len() as u32;
            line.clear();
            line.push(first);
            out.of[index(first)] = name;
            let mut next = 0;
            while let Some(&t) = line.get(next) {
                next += 1;
                for (dx, dy) in AHEAD.into_iter().chain(AHEAD.map(|(x, y)| (-x, -y))) {
                    let s = t.step(dx, dy);
                    if inside(s) && block(s) == block(first) && out.of[index(s)] == NOBODY && step(t, s) {
                        out.of[index(s)] = name;
                        line.push(s);
                    }
                }
            }
            let n = Fx::from_num(line.len() as i32);
            let sum = line.iter().fold(V2::ZERO, |a, t| a.add(t.centre()));
            let cost: Fx = line.iter().filter_map(|t| costs[index(*t)]).sum();
            out.stretches.push(Stretch { block: block(first), middle: V2::new(sum.x / n, sum.y / n), cost: cost / n, links: Vec::new() });
        }
        for i in 0..size * size {
            let t = Tile::new(i % size, i / size);
            for (dx, dy) in AHEAD {
                let s = t.step(dx, dy);
                if !open(t) || !open(s) || out.of[index(t)] == out.of[index(s)] || !step(t, s) {
                    continue;
                }
                let (a, b) = (out.of[index(t)], out.of[index(s)]);
                if !out.stretches[a as usize].links.contains(&b) {
                    out.stretches[a as usize].links.push(b);
                    out.stretches[b as usize].links.push(a);
                }
            }
        }
        for s in &mut out.stretches {
            s.links.sort_unstable();
        }
        out
    }

    fn stretch(&self, t: Tile) -> Option<u32> {
        let inside = t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size;
        inside.then(|| self.of[(t.ty * self.size + t.tx) as usize]).filter(|&s| s != NOBODY)
    }

    /// Mark the stretches along the best way in the large, and those beside it.
    fn lay(&self, c: &mut Corridor, from: Tile, to: Tile) -> bool {
        let (Some(from), Some(to)) = (self.stretch(from), self.stretch(to)) else { return false };
        c.turn = c.turn.wrapping_add(1);
        if c.seen.len() != self.stretches.len() || c.turn == 0 {
            c.seen = vec![(0, Fx::ZERO, NOBODY); self.stretches.len()];
            c.part = vec![0; self.stretches.len()];
            c.turn = 1;
        }
        c.open.clear();
        let goal = self.stretches[to as usize].middle;
        let guess = |s: u32| dist(self.stretches[s as usize].middle, goal);
        c.seen[from as usize] = (c.turn, Fx::ZERO, NOBODY);
        c.open.push(Reverse((guess(from), from)));
        while let Some(Reverse((_, n))) = c.open.pop() {
            if n == to {
                break;
            }
            let (here, cost) = (&self.stretches[n as usize], c.seen[n as usize].1);
            for &next in &here.links {
                let there = &self.stretches[next as usize];
                let cost = cost + dist(here.middle, there.middle) * (here.cost + there.cost) / 2;
                let seen = &mut c.seen[next as usize];
                if seen.0 != c.turn || cost < seen.1 {
                    *seen = (c.turn, cost, n);
                    c.open.push(Reverse((cost + guess(next), next)));
                }
            }
        }
        if c.seen[to as usize].0 != c.turn {
            return false;
        }
        let mut n = to;
        let mut long = 0;
        while n != NOBODY {
            c.part[n as usize] = c.turn;
            long += 1;
            n = c.seen[n as usize].2;
        }
        // The longest ways are kept narrow, or looking along them would never end:
        // only what touches two of their stretches, for a step across a corner.
        let mut n = to;
        while n != NOBODY {
            let before = c.seen[n as usize].2;
            let here = &self.stretches[n as usize];
            let across = self.stretches.get(before as usize).filter(|b| b.block.0 != here.block.0 && b.block.1 != here.block.1);
            for &beside in &here.links {
                if long <= WIDE || across.is_some_and(|b| b.links.binary_search(&beside).is_ok()) {
                    c.part[beside as usize] = c.turn;
                }
            }
            n = before;
        }
        true
    }

    /// A way as `AStar::search` finds it, looked for first along the best way in
    /// the large, and anywhere only when something built bars that.
    pub fn search(&self, astar: &mut AStar, c: &mut Corridor, ground: &impl Ground, from: Spot, to: Spot, budget: usize) -> Way {
        let mut looked = 0;
        let large = from.layer == Layer::Ground && to.layer == Layer::Ground && dist(from.at, to.at) > LARGE;
        if large && self.lay(c, Tile::under(from.at), Tile::under(to.at)) {
            let along = Along { ground, passes: self, corridor: c };
            let way = astar.search(&along, from, to, budget);
            if way.whole {
                return way;
            }
            looked = way.looked;
        }
        let way = astar.search(ground, from, to, budget);
        Way { looked: way.looked + looked, ..way }
    }
}

/// The ground of a corridor.
struct Along<'a, G> {
    ground: &'a G,
    passes: &'a Passes,
    corridor: &'a Corridor,
}

impl<G: Ground> Ground for Along<'_, G> {
    fn size(&self) -> i32 {
        self.ground.size()
    }

    fn open(&self, t: Tile, layer: Layer) -> bool {
        let within = self.passes.stretch(t).is_some_and(|s| self.corridor.part[s as usize] == self.corridor.turn);
        within && self.ground.open(t, layer)
    }

    fn cost(&self, t: Tile, layer: Layer) -> Fx {
        self.ground.cost(t, layer)
    }

    fn clear(&self, a: V2, b: V2, layer: Layer) -> bool {
        self.ground.clear(a, b, layer)
    }

    fn direct(&self, a: V2, b: V2) -> bool {
        self.ground.direct(a, b)
    }

    fn joined(&self, a: Tile, b: Tile, layer: Layer) -> bool {
        self.ground.joined(a, b, layer)
    }

    fn climbs(&self, from: Tile, layer: Layer, to: Tile) -> bool {
        self.ground.climbs(from, layer, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Long spurs from alternate sides, so the straight line is wrong at every turn.
    struct Ridges {
        gate: Option<i32>,
    }

    impl Ground for Ridges {
        fn size(&self) -> i32 {
            256
        }

        fn open(&self, t: Tile, layer: Layer) -> bool {
            let inside = (0..256).contains(&t.tx) && (0..256).contains(&t.ty);
            let spur = t.tx % 24 == 12 && if t.tx % 48 == 12 { t.ty < 240 } else { t.ty > 16 };
            let shut = self.gate.is_some_and(|x| t.tx == x);
            inside && layer == Layer::Ground && !spur && !shut
        }
    }

    fn ways(budget: usize, built: Option<i32>) -> (Way, Way) {
        let land = Ridges { gate: None };
        let passes = Passes::of(256, |t| land.open(t, Layer::Ground).then_some(Fx::ONE), |_, _| true);
        let ground = Ridges { gate: built };
        let spot = |x, y| Spot::ground(Tile::new(x, y).centre());
        let (from, to) = (spot(4, 128), spot(250, 128));
        let plain = AStar::new().search(&ground, from, to, budget);
        (plain, passes.search(&mut AStar::new(), &mut Corridor::default(), &ground, from, to, budget))
    }

    #[test]
    fn a_way_through_mountains_is_found_where_a_plain_search_gives_up() {
        let (plain, guided) = ways(24_000, None);
        assert!(!plain.whole && guided.whole, "{} and {} tiles", plain.looked, guided.looked);
        assert!(guided.points.windows(2).all(|w| Ridges { gate: None }.clear(w[0].at, w[1].at, Layer::Ground)));
        let length = |w: &Way| w.points.windows(2).map(|w| dist(w[0].at, w[1].at)).sum::<Fx>();
        let (best, _) = ways(usize::MAX, None);
        assert!(length(&guided) < length(&best) * 11 / 10, "{} against {}", length(&guided), length(&best));
    }

    #[test]
    fn a_wall_right_across_is_reported() {
        assert!(!ways(24_000, Some(200)).1.whole);
    }
}
