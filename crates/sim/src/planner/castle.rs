//! Where walls go. A line is drawn round the Keep that uses as little stone as
//! the ground allows: cliffs and water stand in for wall wherever they can, so in
//! a valley it closes the gap and on a plain it is a ring. Gates look down the
//! high street, towers cover the gates and the long stretches.

use crate::fortress::STAIR_FOOT;
use crate::map::Tile;
use crate::math::{Fx, V2, fx_sqrt};
use crate::placement::{TOWER, TOWER_APART, line_on};
use crate::structures::BuildingKind;
use serde::{Deserialize, Serialize};

/// Directions from the Keep the line is drawn on; the four quarters are multiples
/// of twelve.
pub const RAYS: usize = 48;
const QUARTER: usize = RAYS / 4;
/// Rays in one stretch, which is one order to the masons.
const STRETCH: usize = 6;
/// Half the straight piece a gate sits in.
const GATE_HALF: i32 = FLANK + TOWER / 2;
/// From the middle of a gate to the middle of a tower beside it, with a tile of
/// wall between them.
const FLANK: i32 = crate::scale::ground("gatehouse").0 / 2 + 1 + TOWER / 2 + 1;
const TOWER_GAP: usize = crate::placement::TOWER_EVERY;
const BRICK: u32 = 10;
const ROUGH: u32 = 14;
/// Ground a man can cross and a mason cannot build on: a hole in any wall.
const HOLE: u32 = 900;
/// Rays and tiles a gate may stand aside from the middle of its quarter.
const ASIDE: i32 = 4;

/// What a tile is to a mason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plot {
    Free,
    /// A ford or a scarp: it takes a wall, and no gate or tower.
    Rough,
    /// Nobody can cross it as it is: cliff, deep water, a solid house.
    Shut,
    /// Can be crossed and not built on.
    Bad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub kind: BuildingKind,
    pub at: Tile,
    pub facing: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Works {
    /// Gate and towers of each stretch come before its wall.
    pub gates: Vec<Piece>,
    pub towers: Vec<Piece>,
    /// Corners of each stretch, the one with the main gate first.
    pub walls: Vec<Vec<Tile>>,
    /// Tiles of wall it takes, gates and towers left out.
    pub bricks: Vec<Tile>,
}

fn ray(i: usize) -> V2 {
    let (q, k) = (i / QUARTER % 4, (i % QUARTER) as i64);
    let (d, n) = (STAIR_FOOT[q], STAIR_FOOT[(q + 1) % 4]);
    let half = QUARTER as i64 / 2;
    let (a, b) = if k <= half { (Fx::ONE, Fx::from_num(k) / half) } else { (Fx::from_num(QUARTER as i64 - k) / half, Fx::ONE) };
    let v = V2::new(a * d.0 as i64 + b * n.0 as i64, a * d.1 as i64 + b * n.1 as i64);
    v.scale(Fx::ONE / fx_sqrt(v.len2()))
}

fn on_ray(keep: Tile, i: usize, r: i32) -> Tile {
    along(keep, ray(i), r)
}

fn along(keep: Tile, way: V2, r: i32) -> Tile {
    let v = way.scale(Fx::from_num(r));
    keep.step(v.x.round().to_num(), v.y.round().to_num())
}

/// Radius of the cheapest closed line on every ray, between `near` and `far`
/// tiles out and as close to `want` as costs nothing extra. `inside` gives the
/// least radius a ray may have, for houses that must be within.
pub fn ring(
    keep: Tile,
    (near, want, far): (i32, i32, i32),
    inside: &[u8; RAYS],
    plot: impl Fn(Tile) -> Plot,
) -> Option<Vec<u8>> {
    let span = (far - near + 1) as usize;
    const TURN: i32 = 2;
    let turns = (TURN * 2 + 1) as usize;
    let mut price = vec![u32::MAX; RAYS * span * turns];
    let rays: [V2; RAYS] = std::array::from_fn(ray);
    // Lines cross the same ground many times over, so it is priced once.
    let (reach, side) = (far + 1, far * 2 + 3);
    let ground: Vec<u32> = (0..side * side)
        .map(|k| match plot(keep.step(k % side - reach, k / side - reach)) {
            Plot::Free => BRICK,
            Plot::Rough => ROUGH,
            Plot::Shut => 0,
            Plot::Bad => HOLE,
        })
        .collect();
    let low = |i: usize| (i32::from(inside[i]) - near).clamp(0, span as i32 - 1) as usize;
    for i in 0..RAYS {
        for a in low(i)..span {
            let from = along(keep, rays[i], near + a as i32);
            for d in 0..turns {
                let b = a as i32 + d as i32 - TURN;
                if b < low((i + 1) % RAYS) as i32 || b >= span as i32 {
                    continue;
                }
                let to = along(keep, rays[(i + 1) % RAYS], near + b);
                let mut sum = (near + a as i32 - want).unsigned_abs();
                walk(from, to, |t| {
                    sum += ground[((t.ty - keep.ty + reach) * side + t.tx - keep.tx + reach) as usize];
                });
                price[(i * span + a) * turns + d] = sum;
            }
        }
    }
    let mut best: Option<(u32, usize, Vec<u8>)> = None;
    let mut cost = vec![u32::MAX; (RAYS + 1) * span];
    let mut came = vec![0u8; (RAYS + 1) * span];
    for start in low(0)..span {
        cost.fill(u32::MAX);
        cost[start] = 0;
        for i in 0..RAYS {
            for a in 0..span {
                let here = cost[i * span + a];
                if here == u32::MAX {
                    continue;
                }
                for d in 0..turns {
                    let p = price[(i * span + a) * turns + d];
                    if p == u32::MAX {
                        continue;
                    }
                    let j = (i + 1) * span + (a + d - TURN as usize);
                    if here + p < cost[j] {
                        (cost[j], came[j]) = (here + p, a as u8);
                    }
                }
            }
        }
        let total = cost[RAYS * span + start];
        if total < best.as_ref().map_or(u32::MAX, |b| b.0) {
            let mut line = vec![0u8; RAYS];
            let mut a = start;
            for i in (0..RAYS).rev() {
                a = usize::from(came[(i + 1) * span + a]);
                line[i] = (near + a as i32) as u8;
            }
            best = Some((total, start, line));
        }
    }
    best.map(|b| b.2)
}

/// Every tile stepped on from `a` toward `b`, `b` itself left to the next leg,
/// edge to edge as a drawn wall runs.
fn walk(a: Tile, b: Tile, mut f: impl FnMut(Tile)) {
    let (dx, dy) = ((b.tx - a.tx).abs(), (b.ty - a.ty).abs());
    let (sx, sy) = ((b.tx - a.tx).signum(), (b.ty - a.ty).signum());
    let (mut x, mut y, mut at) = (0, 0, a);
    while at != b {
        f(at);
        if (2 * x + 1) * dy <= (2 * y + 1) * dx && x < dx || y == dy {
            at.tx += sx;
            x += 1;
        } else {
            at.ty += sy;
            y += 1;
        }
    }
}

/// A line as it was laid out, which stays put whatever is built about it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Radius on every ray.
    pub ring: Vec<u8>,
    /// The ray each gate stands on and the tile it stands over, the main one first.
    pub gates: Vec<(u8, Tile)>,
}

impl Line {
    pub fn is_empty(&self) -> bool {
        self.gates.is_empty()
    }
}

/// Where gates go in a ring. `front` is the quarter the high street runs to; a
/// second one looks the other way when the line is long enough to need it. Each
/// stands as near the middle of its quarter as the ground lets it, and only where
/// it leads from the town into the open: a line along a shore may leave a strip
/// within it that is no part of the town.
pub fn gated(keep: Tile, front: u8, ring: Vec<u8>, plot: impl Fn(Tile) -> Plot) -> Line {
    let long: i32 = ring.iter().map(|&r| i32::from(r)).sum();
    let quarters = if long > 12 * RAYS as i32 { vec![front % 4, (front + 2) % 4] } else { vec![front % 4] };
    let mut spots: Vec<(i32, i32)> = (-ASIDE..=ASIDE).flat_map(|i| (-ASIDE..=ASIDE).map(move |r| (i, r))).collect();
    spots.sort_by_key(|&(i, r)| (i.abs() * 2 + r.abs(), i, r));
    let shut = {
        let mut corners: Vec<Tile> = (0..RAYS).map(|i| on_ray(keep, i, i32::from(ring[i]))).collect();
        corners.push(corners[0]);
        let mut tiles = line_on(&corners, 1, |t| matches!(plot(t), Plot::Free | Plot::Rough));
        tiles.sort_unstable();
        tiles
    };
    let reach = ring.iter().copied().max().map_or(0, i32::from) + BEYOND;
    let open = |t: Tile| plot(t) != Plot::Shut && shut.binary_search(&t).is_err();
    let within = Steps::from(square(keep, LANE), keep, reach, open);
    let without = Steps::from(square(keep, reach), keep, reach, open);
    let leads = |s: &Steps, on: Tile, d: (i32, i32)| (1..=ASIDE).any(|k| s.to(on.step(d.0 * k, d.1 * k)) != u16::MAX);
    let gate = |q: u8| {
        let (d, n) = (STAIR_FOOT[usize::from(q)], STAIR_FOOT[(usize::from(q) + 1) % 4]);
        spots.iter().find_map(|&(aside, out)| {
            let i = (i32::from(q) * QUARTER as i32 + aside).rem_euclid(RAYS as i32) as usize;
            let middle = on_ray(keep, i, i32::from(ring[i]) + out);
            let clear = (-GATE_HALF..=GATE_HALF).all(|k| plot(middle.step(n.0 * k, n.1 * k)) == Plot::Free)
                && (-2..=2).all(|k| plot(middle.step(d.0 * k, d.1 * k)) == Plot::Free);
            // The wall comes to the gate, wherever the line ran before.
            let line = on_ray(keep, i, i32::from(ring[i]));
            let through = || leads(&within, line, (-d.0, -d.1)) && leads(&without, line, d);
            (clear && through()).then_some((i as u8, middle))
        })
    };
    let gates = quarters.into_iter().filter_map(gate).collect();
    Line { ring, gates }
}

/// The pieces a line is made of.
pub fn works(keep: Tile, line: &Line, plot: impl Fn(Tile) -> Plot) -> Works {
    let mut out = Works::default();
    let ring = &line.ring;
    if ring.len() != RAYS || line.gates.is_empty() {
        return out;
    }
    let mut points: Vec<Tile> = (0..RAYS).map(|i| on_ray(keep, i, i32::from(ring[i]))).collect();
    let mut taken: Vec<Tile> = Vec::new();
    for &(i, middle) in &line.gates {
        let i = usize::from(i) % RAYS;
        let q = (i + QUARTER / 2) / QUARTER % 4;
        let (d, n) = (STAIR_FOOT[q], STAIR_FOOT[(q + 1) % 4]);
        let along = |k: i32| middle.step(n.0 * k, n.1 * k);
        // The wall runs straight past a gate, or the gate would leave a gap.
        points[i] = middle;
        points[(i + RAYS - 1) % RAYS] = along(-GATE_HALF);
        points[(i + 1) % RAYS] = along(GATE_HALF);
        let (kind, facing) = (BuildingKind::Gatehouse, u8::from(d.0 != 0));
        let at = crate::placement::astride(kind, middle, facing);
        out.gates.push(Piece { kind, at, facing });
        taken.extend(crate::placement::covered(kind, at, facing));
        // A pair of towers whose bows reach the gate's own foot.
        for k in [-FLANK, FLANK] {
            tower(&mut out.towers, &mut taken, along(k), &plot);
        }
    }
    // Start behind the main gate's own stretch, so that stretch comes first.
    let first = usize::from(line.gates[0].0) + RAYS - STRETCH / 2;
    let count = RAYS / STRETCH;
    for s in 0..count {
        // Outward from the gate: 0, 1, -1, 2, -2 ...
        let turn = if s % 2 == 1 { s.div_ceil(2) } else { count - s / 2 };
        let from = first + turn % count * STRETCH;
        let mut corners: Vec<Tile> = (0..=STRETCH).map(|k| points[(from + k) % RAYS]).collect();
        corners.dedup();
        let holds = |t: Tile| matches!(plot(t), Plot::Free | Plot::Rough);
        let tiles = line_on(&corners, 1, holds);
        for (n, &t) in tiles.iter().enumerate() {
            if n % TOWER_GAP == TOWER_GAP / 2 && plot(t) == Plot::Free {
                tower(&mut out.towers, &mut taken, t, &plot);
            }
        }
        let bricks = tiles.into_iter().filter(|t| holds(*t) && !taken.contains(t));
        let before = out.bricks.len();
        out.bricks.extend(bricks);
        if out.bricks.len() > before {
            out.walls.push(corners);
        }
    }
    out.bricks.sort_unstable();
    out.bricks.dedup();
    out.bricks.retain(|t| !taken.contains(t));
    out
}

/// Tiles beyond the line within which the open country begins.
const BEYOND: i32 = 6;

/// The rim of a square about a tile.
fn square(middle: Tile, r: i32) -> impl Iterator<Item = Tile> {
    (-r..=r).flat_map(move |k| [(k, -r), (k, r), (-r, k), (r, k)]).map(move |(x, y)| middle.step(x, y))
}

/// Tiles a hand walks for a load, and the longest way round to the same place he
/// still takes.
const ERRAND: u16 = 45;
const WAY_ROUND: u16 = 60;

/// Steps to every tile within `reach` of the middle.
pub struct Steps {
    middle: Tile,
    reach: i32,
    far: Vec<u16>,
}

impl Steps {
    pub fn from(starts: impl IntoIterator<Item = Tile>, middle: Tile, reach: i32, open: impl Fn(Tile) -> bool) -> Steps {
        let side = (reach * 2 + 1) as usize;
        let mut s = Steps { middle, reach, far: vec![u16::MAX; side * side] };
        let mut line: std::collections::VecDeque<(Tile, u16)> = starts.into_iter().filter(|&t| open(t)).map(|t| (t, 0)).collect();
        while let Some((t, n)) = line.pop_front() {
            let Some(i) = s.index(t).filter(|&i| s.far[i] == u16::MAX) else { continue };
            s.far[i] = n;
            line.extend(STAIR_FOOT.iter().map(|d| t.step(d.0, d.1)).filter(|&t| open(t)).map(|t| (t, n + 1)));
        }
        s
    }

    fn index(&self, t: Tile) -> Option<usize> {
        let (x, y) = (t.tx - self.middle.tx + self.reach, t.ty - self.middle.ty + self.reach);
        let side = self.reach * 2 + 1;
        ((0..side).contains(&x) && (0..side).contains(&y)).then_some((y * side + x) as usize)
    }

    /// `u16::MAX` where nobody can go.
    pub fn to(&self, t: Tile) -> u16 {
        self.index(t).map_or(u16::MAX, |i| self.far[i])
    }
}

/// What a line would cost the town in deposits it lives on.
pub struct Lost {
    /// Deposits in reach of the Keep with no wall, and those of them a finished
    /// wall puts out of reach.
    pub had: usize,
    pub gone: usize,
    /// The wall that stands in the way to them.
    pub across: Vec<Tile>,
}

impl Lost {
    /// More than a town can spare.
    pub fn sorely(&self) -> bool {
        self.gone * 4 > self.had
    }
}

pub fn lost(keep: Tile, w: &Works, plot: impl Fn(Tile) -> Plot, deposits: &[Tile]) -> Lost {
    let mut wall = w.bricks.clone();
    wall.extend(w.towers.iter().flat_map(|p| crate::placement::covered(p.kind, p.at, p.facing)));
    wall.sort_unstable();
    let open = |t: Tile| plot(t) != Plot::Shut;
    let foot = || {
        let half = crate::map::KEEP_FOOTPRINT / 2;
        crate::placement::border(BuildingKind::Keep, keep.step(-half, -half), 0)
    };
    let before = Steps::from(foot(), keep, i32::from(ERRAND), open);
    let after = Steps::from(foot(), keep, i32::from(WAY_ROUND), |t| open(t) && wall.binary_search(&t).is_err());
    let gone = |t: Tile| before.to(t) <= ERRAND && after.to(t) > WAY_ROUND;
    let across = wall.iter().copied().filter(|t| STAIR_FOOT.iter().map(|d| t.step(d.0, d.1)).any(|n| wall.binary_search(&n).is_err() && gone(n)));
    Lost {
        had: deposits.iter().filter(|&&t| before.to(t) <= ERRAND).count(),
        gone: deposits.iter().filter(|&&t| gone(t)).count(),
        across: across.collect(),
    }
}

/// Rays a new gate keeps from those there are.
const GATES_APART: usize = 6;

/// One more gate for a wall that stands, where it opens the way to the most
/// deposits this wall has shut off. `None` while the town can spare them.
pub fn side_gate(keep: Tile, line: &Line, plot: impl Fn(Tile) -> Plot + Copy, deposits: &[Tile], reach: i32) -> Option<(u8, Tile)> {
    let now = lost(keep, &works(keep, line, plot), plot, deposits);
    if !now.sorely() {
        return None;
    }
    let near = |t: Tile| now.across.iter().any(|a| (a.tx - t.tx).abs().max((a.ty - t.ty).abs()) <= 2);
    let apart = |i: usize| {
        line.gates.iter().all(|g| {
            let off = i.abs_diff(usize::from(g.0));
            off.min(RAYS - off) >= GATES_APART
        })
    };
    let with = |i: usize| {
        let middle = on_ray(keep, i, i32::from(line.ring[i]));
        let q = (i + QUARTER / 2) / QUARTER % 4;
        let (d, n) = (STAIR_FOOT[q], STAIR_FOOT[(q + 1) % 4]);
        let clear = (-GATE_HALF..=GATE_HALF).all(|k| plot(middle.step(n.0 * k, n.1 * k)) == Plot::Free)
            && (-2..=2).all(|k| plot(middle.step(d.0 * k, d.1 * k)) == Plot::Free);
        if !near(middle) || !clear {
            return None;
        }
        let mut more = line.clone();
        more.gates.push((i as u8, middle));
        let w = works(keep, &more, plot);
        let gone = lost(keep, &w, plot, deposits).gone;
        (gone < now.gone && holds(keep, &w, plot, reach) == (true, true)).then_some((gone, i, middle))
    };
    let best = (0..RAYS).filter(|&i| apart(i)).filter_map(with).min()?;
    Some((best.1 as u8, best.2))
}

/// Tiles between the wall and what is dug or driven in before it, which leaves
/// room for the bow of a great tower.
const BEFORE: i32 = 4;

/// Ditch or stakes before the main gate, one line on each hand, with the road to
/// the gate left open between them. Whoever comes for the gate comes by the road.
pub fn outworks(keep: Tile, line: &Line) -> Vec<Vec<Tile>> {
    let Some(&(ray, middle)) = line.gates.first().filter(|_| line.ring.len() == RAYS) else { return Vec::new() };
    let i = i32::from(ray);
    let q = ((i as usize + QUARTER / 2) / QUARTER) % 4;
    let (d, n) = (STAIR_FOOT[q], STAIR_FOOT[(q + 1) % 4]);
    let side = |s: i32| {
        let level = |k: i32| middle.step(d.0 * BEFORE + n.0 * k * s, d.1 * BEFORE + n.1 * k * s);
        let mut corners = vec![level(crate::scale::ground("gatehouse").0 / 2 + 1), level(GATE_HALF)];
        corners.extend((2..=STRETCH as i32).map(|k| {
            let r = (i + k * s).rem_euclid(RAYS as i32) as usize;
            on_ray(keep, r, i32::from(line.ring[r]) + BEFORE)
        }));
        corners
    };
    vec![side(-1), side(1)]
}

/// A tower astride the wall at `on`.
fn tower(out: &mut Vec<Piece>, taken: &mut Vec<Tile>, on: Tile, plot: &impl Fn(Tile) -> Plot) {
    let at = crate::placement::astride(BuildingKind::Tower, on, 0);
    let tiles: Vec<Tile> = crate::placement::covered(BuildingKind::Tower, at, 0).collect();
    let close = |p: &Piece| (p.at.tx - at.tx).abs().max((p.at.ty - at.ty).abs()) < TOWER_APART;
    if tiles.iter().any(|t| plot(*t) != Plot::Free || taken.contains(t)) || out.iter().any(close) {
        return;
    }
    taken.extend(tiles);
    out.push(Piece { kind: BuildingKind::Tower, at, facing: 0 });
}

/// Tiles from the middle of the Keep to the lane about its foot.
const LANE: i32 = crate::map::KEEP_FOOTPRINT / 2 + 1;

/// The least radius on every ray of a line close about the Keep, which leaves the
/// lane at its foot open round every corner.
pub fn round_the_keep() -> [u8; RAYS] {
    std::array::from_fn(|i| {
        let clear = |r: &u8| {
            let t = on_ray(Tile::new(0, 0), i, i32::from(*r));
            t.tx.abs().max(t.ty.abs()) > LANE + 1
        };
        (0..=u8::MAX).find(clear).unwrap_or(u8::MAX)
    })
}

/// Whether the finished line shuts the Keep in with its gates barred, and still
/// lets out whoever stands at any side of it with them open. A line is worth its
/// stone only when both hold.
pub fn holds(keep: Tile, w: &Works, plot: impl Fn(Tile) -> Plot, reach: i32) -> (bool, bool) {
    let mut wall: Vec<Tile> = w.bricks.clone();
    let covers = |p: &Piece| crate::placement::covered(p.kind, p.at, p.facing);
    wall.extend(w.towers.iter().flat_map(covers));
    wall.sort_unstable();
    let mut barred = wall.clone();
    barred.extend(w.gates.iter().flat_map(covers));
    barred.sort_unstable();
    let edge = |r: i32| square(keep, r);
    let from_outside = |shut: &[Tile]| {
        let open = |t: Tile| plot(t) != Plot::Shut && shut.binary_search(&t).is_err();
        let far = Steps::from(edge(reach), keep, reach, open);
        edge(LANE).filter(|&t| far.to(t) != u16::MAX).collect::<Vec<Tile>>()
    };
    let (free, let_in, stormed) = (from_outside(&[]), from_outside(&wall), from_outside(&barred));
    let out = free.iter().filter(|t| wall.binary_search(t).is_err()).all(|t| let_in.contains(t));
    (stormed.is_empty(), out && !let_in.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEEP: Tile = Tile::new(40, 40);

    fn plain(_: Tile) -> Plot {
        Plot::Free
    }

    /// A valley running east to west: cliffs above and below.
    fn valley(t: Tile) -> Plot {
        if (t.ty - 40).abs() > 9 { Plot::Shut } else { Plot::Free }
    }

    fn drawn(front: u8, plot: impl Fn(Tile) -> Plot + Copy) -> Works {
        works(KEEP, &gated(KEEP, front, ring(KEEP, (13, 16, 24), &[0; RAYS], plot).unwrap(), plot), plot)
    }

    #[test]
    fn a_ring_on_a_plain_is_closed_and_never_a_prison() {
        for front in 0..4 {
            let w = drawn(front, plain);
            assert_eq!(holds(KEEP, &w, plain, 30), (true, true), "front {front}");
            assert_eq!(w.gates.len(), 2);
            // Towers and gates are part of the wall they stand in.
            let round = w.bricks.len() as i32 + w.towers.len() as i32 * TOWER + w.gates.len() as i32 * crate::scale::ground("gatehouse").0;
            assert!((70..140).contains(&round), "{round} tiles");
            assert!(w.towers.len() >= 6, "{} towers", w.towers.len());
        }
    }

    #[test]
    fn in_a_valley_the_wall_only_closes_the_two_ends() {
        let w = drawn(1, valley);
        assert_eq!(holds(KEEP, &w, valley, 30), (true, true));
        assert!(w.bricks.len() < 45, "{} tiles to close two gaps of 19", w.bricks.len());
        assert!(w.gates.iter().all(|g| g.facing == 1));
    }

    #[test]
    fn no_gate_opens_on_a_strip_that_is_no_part_of_the_town() {
        // A bay within the line parts the northern shore from the town.
        let bay = |t: Tile| if (24..=30).contains(&t.ty) { Plot::Shut } else { Plot::Free };
        let round = vec![19u8; RAYS];
        let north = |line: &Line| line.gates.iter().any(|g| g.1.ty < 30);
        let all = |plot: &dyn Fn(Tile) -> Plot| (0..4).map(|front| gated(KEEP, front, round.clone(), plot)).collect::<Vec<_>>();
        assert!(all(&plain).iter().any(north));
        assert!(!all(&bay).iter().any(north));
        assert!(all(&bay).iter().any(|l| !l.is_empty()));
    }

    #[test]
    fn towers_stand_within_bowshot_of_the_main_gate() {
        let w = drawn(2, plain);
        let gate = w.gates[0].at;
        let near = |p: &&Piece| (p.at.tx - gate.tx).abs().max((p.at.ty - gate.ty).abs()) <= 5;
        assert!(w.towers.iter().filter(near).count() >= 2);
    }

    #[test]
    fn houses_that_must_be_inside_push_the_line_out() {
        let mut inside = [0; RAYS];
        inside[20] = 22;
        let r = ring(KEEP, (13, 14, 24), &inside, plain).unwrap();
        assert!(r[20] >= 22 && r[0] <= 16, "{r:?}");
    }

    #[test]
    fn ground_that_cannot_be_built_on_is_gone_round() {
        let marsh = |t: Tile| if t.tx > 52 && t.tx < 57 && (t.ty - 40).abs() < 5 { Plot::Bad } else { Plot::Free };
        let w = drawn(3, marsh);
        assert_eq!(holds(KEEP, &w, marsh, 30), (true, true), "the wall ran into the marsh");
    }

    #[test]
    fn a_brook_and_a_shut_gateway_do_not_leave_the_town_open() {
        let brook = |t: Tile| match t {
            _ if (t.tx - 40).abs() <= 1 => Plot::Rough,
            _ if (t.ty - 40).abs() <= 2 && t.tx > 46 => Plot::Bad,
            _ => Plot::Free,
        };
        for front in 0..4 {
            let w = drawn(front, brook);
            assert!(!w.gates.is_empty(), "no gate, front {front}");
            assert!(w.bricks.iter().any(|t| brook(*t) == Plot::Rough), "front {front}");
            let line = gated(KEEP, front, ring(KEEP, (13, 16, 24), &[0; RAYS], brook).unwrap(), brook);
            let crowded = |t: Tile| if (t.tx + t.ty) % 3 == 0 { Plot::Shut } else { brook(t) };
            assert_eq!(works(KEEP, &line, crowded).gates, w.gates, "houses moved the gate");
        }
    }

    #[test]
    fn what_lies_before_the_gate_leaves_the_road_open_and_the_wall_alone() {
        for front in 0..4 {
            let line = gated(KEEP, front, ring(KEEP, (13, 16, 24), &[0; RAYS], plain).unwrap(), plain);
            let w = works(KEEP, &line, plain);
            let dug: Vec<Tile> = outworks(KEEP, &line).iter().flat_map(|c| crate::placement::line_tiles(c, 1)).collect();
            let apart = |a: Tile, b: Tile| (a.tx - b.tx).abs().max((a.ty - b.ty).abs());
            assert!(dug.len() > 12, "front {front}: {} tiles", dug.len());
            assert!(dug.iter().all(|t| w.bricks.iter().all(|b| apart(*t, *b) >= 2)), "front {front}: dug under the wall");
            let (_, gate) = line.gates[0];
            let way = STAIR_FOOT[usize::from(front)];
            for k in 0..8 {
                let road = gate.step(way.0 * k, way.1 * k);
                assert!(dug.iter().all(|t| apart(*t, road) >= 2), "front {front}: the road is cut at {road:?}");
            }
        }
    }

    #[test]
    fn every_stretch_is_one_order_the_masons_accept() {
        for w in [drawn(0, plain), drawn(1, valley)] {
            for s in &w.walls {
                assert!(s.len() <= crate::placement::LINE_CORNERS);
                assert!(crate::placement::line_tiles(s, 1).len() <= crate::placement::LINE_TILES);
            }
        }
    }

    /// A cliff east of the Keep with one pass in it, too steep for a gate, and
    /// all the wood behind it.
    #[test]
    fn a_line_close_about_the_keep_leaves_the_way_round_it_open() {
        let off = |t: Tile| (t.tx - KEEP.tx).abs().max((t.ty - KEEP.ty).abs());
        let plot = |t: Tile| if off(t) < LANE { Plot::Shut } else { Plot::Free };
        let draw = |front, ring| works(KEEP, &gated(KEEP, front, ring, plot), plot);
        for front in 0..4 {
            let w = draw(front, ring(KEEP, (5, 7, 10), &round_the_keep(), plot).unwrap());
            assert_eq!(holds(KEEP, &w, plot, 14), (true, true), "front {front}");
            assert!(w.bricks.iter().all(|&t| off(t) > LANE), "front {front}: a wall on the lane");
        }
        // Drawn round, it cuts the corners of the lane and shuts a side in.
        assert_eq!(holds(KEEP, &draw(0, vec![5; RAYS]), plot, 14), (true, false));
    }

    #[test]
    fn a_line_that_shuts_the_town_off_from_its_wood_is_told_apart() {
        let pass = |t: Tile| t.tx == KEEP.tx + 20 && (t.ty - KEEP.ty).abs() < 2;
        let plot = |t: Tile| match t.tx == KEEP.tx + 20 {
            true if pass(t) => Plot::Rough,
            true => Plot::Shut,
            false => Plot::Free,
        };
        let wood: Vec<Tile> = (-6..6).map(|k| KEEP.step(26, k)).collect();
        let plugged = Works { bricks: (-1..=1).map(|k| KEEP.step(20, k)).collect(), ..Works::default() };
        let cut = lost(KEEP, &plugged, plot, &wood);
        assert_eq!((cut.had, cut.gone, cut.sorely()), (12, 12, true));
        assert_eq!(cut.across, plugged.bricks);

        let avoided = |t: Tile| if cut.across.contains(&t) { Plot::Bad } else { plot(t) };
        let line = gated(KEEP, 1, ring(KEEP, (13, 20, 26), &[0; RAYS], avoided).unwrap(), plot);
        let w = works(KEEP, &line, plot);
        assert_eq!(holds(KEEP, &w, plot, 40), (true, true));
        assert!(!lost(KEEP, &w, plot, &wood).sorely(), "still shut off: {:?}", line.gates);
    }

    #[test]
    fn a_wall_that_shuts_off_the_wood_gets_a_gate_on_that_side() {
        // Woods in a dell that opens on nothing but the town.
        let rock = |t: Tile| {
            let (x, y) = (t.tx - KEEP.tx, t.ty - KEEP.ty);
            x < 0 && y.abs() == 12 || x == -32 && y.abs() <= 12
        };
        let plot = |t: Tile| if rock(t) { Plot::Shut } else { Plot::Free };
        let wood: Vec<Tile> = (-6..6).map(|k| KEEP.step(-26, k)).collect();
        let mut line = gated(KEEP, 1, ring(KEEP, (13, 16, 20), &[0; RAYS], plot).unwrap(), plot);
        line.gates.truncate(1);
        let gone = |l: &Line| lost(KEEP, &works(KEEP, l, plot), plot, &wood).gone;
        assert_eq!(gone(&line), wood.len());
        let gate = side_gate(KEEP, &line, plot, &wood, 40).expect("a place for a gate");
        assert!(gate.1.tx < KEEP.tx - 8, "{gate:?}");
        line.gates.push(gate);
        assert_eq!(gone(&line), 0);
        assert_eq!(side_gate(KEEP, &line, plot, &wood, 40), None);
    }
}
