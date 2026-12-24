//! Whole-grid operations on the working lattice: the playable square plus the
//! apron the camera sees beyond it.

use super::crew::Crew;
use crate::math::{Fx, V2};

pub const APRON: usize = 32;
pub const PLAY: usize = crate::WORLD_SIZE as usize;
pub const SIDE: usize = PLAY + 2 * APRON;
pub const CELLS: usize = SIDE * SIDE;

pub const AROUND: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];

pub fn is_diagonal(k: usize) -> bool {
    matches!(k, 0 | 2 | 5 | 7)
}

pub fn xy(i: usize) -> (usize, usize) {
    (i % SIDE, i / SIDE)
}

/// Centre of a cell in map units: the playable square starts at zero.
pub fn place(i: usize) -> V2 {
    let (x, y) = xy(i);
    spot(x, y)
}

pub fn spot(x: usize, y: usize) -> V2 {
    let at = |v: usize| Fx::from_num(v as i32 - APRON as i32) + crate::fx!("0.5");
    V2::new(at(x), at(y))
}

/// Cells between `margin` and the border of the playable square.
pub fn in_play(i: usize, margin: usize) -> bool {
    let (x, y) = xy(i);
    let span = APRON + margin..APRON + PLAY - margin;
    span.contains(&x) && span.contains(&y)
}

/// Index of a playable tile on the working lattice.
pub fn tile_index(tx: usize, ty: usize) -> usize {
    (ty + APRON) * SIDE + tx + APRON
}

pub fn neighbours(side: usize, i: usize) -> impl Iterator<Item = (usize, usize)> {
    let (x, y) = ((i % side) as i32, (i / side) as i32);
    AROUND.iter().enumerate().filter_map(move |(k, (dx, dy))| {
        let (nx, ny) = (x + dx, y + dy);
        let inside = nx >= 0 && ny >= 0 && nx < side as i32 && ny < side as i32;
        inside.then(|| (k, ny as usize * side + nx as usize))
    })
}

pub fn beside(side: usize, i: usize) -> impl Iterator<Item = usize> {
    neighbours(side, i).filter(|(k, _)| !is_diagonal(*k)).map(|(_, j)| j)
}

/// Cells within `r` of `i`, with their squared distance.
pub fn disc(i: usize, r: i32) -> impl Iterator<Item = (usize, i32)> {
    let (x, y) = ((i % SIDE) as i32, (i / SIDE) as i32);
    (-r..=r).flat_map(move |dy| (-r..=r).map(move |dx| (dx, dy))).filter_map(move |(dx, dy)| {
        let (nx, ny, d2) = (x + dx, y + dy, dx * dx + dy * dy);
        let inside = nx >= 0 && ny >= 0 && nx < SIDE as i32 && ny < SIDE as i32;
        (d2 <= r * r && inside).then(|| (ny as usize * SIDE + nx as usize, d2))
    })
}

pub fn gap2(a: usize, b: usize) -> i32 {
    let ((ax, ay), (bx, by)) = (xy(a), xy(b));
    let (dx, dy) = (ax as i32 - bx as i32, ay as i32 - by as i32);
    dx * dx + dy * dy
}

/// Square root of a whole number, to sixteen fractional bits.
pub fn root(v: i32) -> Fx {
    Fx::from_bits(((((v.max(0) as u64) << 32).isqrt()) << 16) as i64)
}

const NOWHERE: i32 = 4 * (SIDE * SIDE) as i32;

pub struct Distance {
    pub squared: Vec<i32>,
    /// The nearest marked cell.
    pub to: Vec<u32>,
}

impl Distance {
    pub fn at(&self, i: usize) -> Fx {
        root(self.squared[i])
    }
}

/// Exact distance to the nearest marked cell (Meijster's two passes).
pub fn distance(crew: Crew, marked: &[bool]) -> Distance {
    let mut across = vec![(0i32, 0u32); CELLS];
    crew.rows(&mut across, SIDE, |y, row| {
        let line = &marked[y * SIDE..(y + 1) * SIDE];
        let mut last: Option<usize> = None;
        for x in 0..SIDE {
            if line[x] {
                last = Some(x);
            }
            row[x] = last.map_or((NOWHERE, 0), |l| (((x - l) * (x - l)) as i32, l as u32));
        }
        let mut next: Option<usize> = None;
        for x in (0..SIDE).rev() {
            if line[x] {
                next = Some(x);
            }
            if let Some(n) = next {
                row[x] = row[x].min((((n - x) * (n - x)) as i32, n as u32));
            }
        }
    });
    let mut turned = vec![(0i32, 0u32); CELLS];
    crew.rows(&mut turned, SIDE, |x, row| {
        let f = |y: usize| across[y * SIDE + x].0;
        // Below `from`, parabola `y` wins until the next one starts.
        let mut hull: Vec<(usize, i32)> = Vec::with_capacity(SIDE);
        for y in 0..SIDE {
            if f(y) >= NOWHERE {
                continue;
            }
            loop {
                let Some(&(v, from)) = hull.last() else {
                    hull.push((y, 0));
                    break;
                };
                let (yi, vi) = (y as i32, v as i32);
                let start = (f(y) + yi * yi - f(v) - vi * vi).div_euclid(2 * (yi - vi)) + 1;
                if start <= from {
                    hull.pop();
                } else {
                    if start < SIDE as i32 {
                        hull.push((y, start));
                    }
                    break;
                }
            }
        }
        let mut k = 0;
        for (y, cell) in row.iter_mut().enumerate() {
            let Some(_) = hull.first() else {
                *cell = (NOWHERE, 0);
                continue;
            };
            while k + 1 < hull.len() && hull[k + 1].1 <= y as i32 {
                k += 1;
            }
            let v = hull[k].0;
            let dy = y as i32 - v as i32;
            *cell = (f(v) + dy * dy, (v * SIDE) as u32 + across[v * SIDE + x].1);
        }
    });
    let mut squared = vec![0; CELLS];
    crew.rows(&mut squared, SIDE, |y, row| row.iter_mut().enumerate().for_each(|(x, c)| *c = turned[x * SIDE + y].0));
    let mut to = vec![0; CELLS];
    crew.rows(&mut to, SIDE, |y, row| row.iter_mut().enumerate().for_each(|(x, c)| *c = turned[x * SIDE + y].1));
    Distance { squared, to }
}

pub fn grow(crew: Crew, marked: &[bool], squared: i32) -> Vec<bool> {
    distance(crew, marked).squared.iter().map(|d| *d <= squared).collect()
}

/// Thin marks drawn out as lines, longest runs first from their loose ends.
pub fn threads(marks: &[bool], least: usize) -> Vec<Vec<usize>> {
    let mut left = marks.to_vec();
    let arms = |i: usize| neighbours(SIDE, i).filter(|&(_, j)| marks[j]).count();
    let mut starts: Vec<usize> = (0..CELLS).filter(|&i| marks[i]).collect();
    starts.sort_by_key(|&i| (arms(i), i));
    let mut out = Vec::new();
    for start in starts {
        if !left[start] {
            continue;
        }
        left[start] = false;
        let mut line = vec![start];
        let mut way = None;
        loop {
            let i = line[line.len() - 1];
            // Straight on if possible, else the gentlest turn.
            let bend = |k: usize| way.map_or(0, |w: usize| {
                let ((a, b), (c, d)) = (AROUND[w], AROUND[k]);
                2 - (a * c + b * d)
            });
            let Some((k, j)) = neighbours(SIDE, i).filter(|&(_, j)| left[j]).min_by_key(|&(k, _)| (bend(k), k)) else { break };
            left[j] = false;
            // Cells at the elbow would otherwise start a line of their own.
            neighbours(SIDE, i).for_each(|(_, n)| left[n] = false);
            way = Some(k);
            line.push(j);
        }
        if line.len() >= least {
            out.push(line);
        }
    }
    out
}

/// Four-connected pieces of the open cells, numbered from one, and their sizes.
/// Two cells touching at a corner are apart, exactly as they are for a walker.
pub fn pieces(side: usize, open: &[bool]) -> (Vec<u32>, Vec<u32>) {
    let mut id = vec![0u32; open.len()];
    let mut sizes = vec![0u32];
    let mut stack = Vec::new();
    for start in 0..open.len() {
        if !open[start] || id[start] != 0 {
            continue;
        }
        let n = sizes.len() as u32;
        sizes.push(0);
        id[start] = n;
        stack.push(start);
        while let Some(i) = stack.pop() {
            sizes[n as usize] += 1;
            for j in beside(side, i) {
                if open[j] && id[j] == 0 {
                    id[j] = n;
                    stack.push(j);
                }
            }
        }
    }
    (id, sizes)
}

/// Drop pieces smaller than `least`.
pub fn sweep(open: &[bool], least: u32) -> Vec<bool> {
    let (id, sizes) = pieces(SIDE, open);
    id.iter().map(|&k| k != 0 && sizes[k as usize] >= least).collect()
}

/// Repeated box blur, close to a Gaussian by the third pass.
pub fn blur(crew: Crew, field: &[Fx], radius: usize, passes: usize) -> Vec<Fx> {
    let share = Fx::ONE / Fx::from_num(2 * radius + 1);
    let mut now = field.to_vec();
    for _ in 0..2 {
        let mut turned = vec![Fx::ZERO; CELLS];
        crew.rows(&mut turned, SIDE, |x, row| {
            for (y, c) in row.iter_mut().enumerate() {
                *c = now[y * SIDE + x];
            }
            let mut from = row.to_vec();
            for _ in 0..passes {
                let at = |v: i32| from[v.clamp(0, SIDE as i32 - 1) as usize];
                let r = radius as i32;
                let mut sum: Fx = (-r..=r).map(at).sum();
                for (y, c) in row.iter_mut().enumerate() {
                    *c = sum * share;
                    sum += at(y as i32 + r + 1) - at(y as i32 - r);
                }
                from.copy_from_slice(row);
            }
        });
        now = turned;
    }
    now
}

/// Costs are in 1/256 of a tile.
pub const TILE: u32 = 256;

/// A cost in tiles as the walker counts it.
pub fn toll(tiles: Fx) -> u32 {
    (tiles * i64::from(TILE)).to_num::<u32>().max(1)
}

pub const SHUT: u32 = u32::MAX;

pub struct Walk {
    pub cost: Vec<u32>,
    pub from: Vec<u32>,
}

impl Walk {
    pub fn path(&self, to: usize) -> Vec<usize> {
        let mut out = vec![to];
        let mut at = to;
        while self.from[at] != SHUT {
            at = self.from[at] as usize;
            out.push(at);
        }
        out
    }
}

/// Cheapest way from any of `starts` to everywhere, or until `stop` is reached.
/// A diagonal step needs both of its corners open.
pub fn walk(side: usize, step: &[u32], starts: &[usize], stop: Option<usize>) -> Walk {
    let mut cost = vec![SHUT; step.len()];
    let mut from = vec![SHUT; step.len()];
    let (least, most) = step.iter().filter(|s| **s != SHUT).fold((SHUT, 1), |(lo, hi), &s| (lo.min(s), hi.max(s)));
    // No step is shorter than a bucket is wide, so whatever lies in the lowest
    // one is settled and needs no order.
    let width = least.clamp(1, most);
    let count = (most / width * 2 + 3) as usize;
    let mut buckets: Vec<Vec<(u32, u32)>> = vec![Vec::new(); count];
    for &s in starts {
        cost[s] = 0;
        buckets[0].push((0, s as u32));
    }
    let mut waiting = starts.len();
    let (mut level, mut now) = (0, Vec::new());
    while waiting > 0 {
        now.clear();
        std::mem::swap(&mut now, &mut buckets[level % count]);
        level += 1;
        waiting -= now.len();
        for &(w, i) in &now {
            let i = i as usize;
            if w > cost[i] {
                continue;
            }
            if stop == Some(i) {
                return Walk { cost, from };
            }
        let (x, y) = (i % side, i / side);
        // A start may stand on closed ground.
        let here = |j: usize| if step[i] == SHUT { step[j] } else { step[i] };
        for (k, j) in neighbours(side, i) {
            if step[j] == SHUT {
                continue;
            }
            let (dx, dy) = AROUND[k];
            let half = (here(j) + step[j]) / 2;
            let edge = if is_diagonal(k) {
                let beside_x = y * side + (x as i32 + dx) as usize;
                let beside_y = (y as i32 + dy) as usize * side + x;
                if step[beside_x] == SHUT || step[beside_y] == SHUT {
                    continue;
                }
                half * 181 / 128
            } else {
                half
            };
            let next = w.saturating_add(edge);
            if next < cost[j] {
                cost[j] = next;
                from[j] = i as u32;
                buckets[(next / width) as usize % count].push((next, j as u32));
                waiting += 1;
            }
        }
        }
    }
    Walk { cost, from }
}

/// The largest drop from each cell to any neighbour.
pub fn drop(crew: Crew, z: &[Fx]) -> Vec<Fx> {
    crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        let low = neighbours(SIDE, i).map(|(_, j)| z[j]).min().unwrap_or(z[i]);
        (z[i] - low).max(Fx::ZERO)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::hash2_u32;

    #[test]
    fn distance_agrees_with_a_brute_search() {
        let marked: Vec<bool> = (0..CELLS).map(|i| hash2_u32(i as i32, 7, 3).is_multiple_of(4001)).collect();
        let seeds: Vec<usize> = (0..CELLS).filter(|&i| marked[i]).collect();
        let got = distance(Crew::new(3), &marked);
        for i in (0..CELLS).step_by(977) {
            let best = seeds.iter().map(|&s| gap2(i, s)).min().unwrap();
            assert_eq!(got.squared[i], best);
            assert_eq!(gap2(i, got.to[i] as usize), best);
        }
    }

    #[test]
    fn a_walk_never_cuts_a_shut_corner() {
        let mut step = vec![TILE; 9];
        step[1] = SHUT;
        step[3] = SHUT;
        assert_eq!(walk(3, &step, &[0], None).cost[4], SHUT);
        step[3] = TILE;
        assert_eq!(walk(3, &step, &[0], None).cost[4], 2 * TILE);
    }
}
