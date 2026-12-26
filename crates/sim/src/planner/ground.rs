//! The ground as a commander thinks of it: how far things are on foot, where the
//! road runs narrow, where there is water and where men can hide.

use crate::biomes::Biome;
use crate::map::{GameMap, NodeKind, RegionId, Tile};
use crate::water::Springs;
use crate::math::{Fx, V2, dist2};
use crate::sight::covers;
use crate::map::Domain;
use std::cmp::Reverse;

pub const CELL: i32 = 4;
/// Distances are kept in tenths of a tile of plain ground.
pub const FAR: u16 = u16::MAX;
const TENTHS: i32 = 10;
const AROUND: [(i32, i32); 8] = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];
/// Ground with less than this many tiles either side is a defile.
pub const NARROW: u8 = 6;

/// How hard a kind of country dries men out: 0 wet, 1 steppe, 2 desert.
/// Square of how far from the water a halt to drink may be.
const BRINK: u8 = 16;

fn dryness(cover: Biome) -> u8 {
    match cover {
        Biome::Desert | Biome::Dunes | Biome::Hammada | Biome::SaltFlat | Biome::Wadi => 2,
        Biome::Steppe | Biome::Savanna | Biome::Scrub => 1,
        _ => 0,
    }
}

/// Everything here follows from the map alone, so it is worked out once and
/// never saved. Behind the cells of the land come as many of the sea, so that one
/// search can go down to a shore, over the water and on.
pub struct Ground {
    size: i32,
    side: i32,
    /// Tenths of a tile to cross one tile here; zero where nobody can stand.
    cost: Vec<u8>,
    /// Which neighbours can be walked to, one bit each in the order of `AROUND`.
    links: Vec<u8>,
    foot: Vec<Tile>,
    dry: Vec<u8>,
    /// Where men who stand in a cell drink, if they can there.
    drink: Vec<Option<Tile>>,
    hides: Vec<bool>,
    /// Tiles from the middle of the widest gap in the cell to its sides.
    room: Vec<u8>,
    ford: Vec<bool>,
    /// Where men go aboard in a cell: a place on the shore and one afloat.
    quays: Vec<Option<(Tile, Tile)>>,
    /// Whether some places worth having can only be reached by ship.
    pub parted: bool,
    /// Tiles that hold a deposit, which nothing may be built on.
    pub deposits: Vec<Option<NodeKind>>,
}

/// Room to work in, kept between searches.
#[derive(Default)]
pub struct Scratch {
    /// Cells waiting, by distance modulo the number of lanes.
    lanes: Vec<Vec<u16>>,
    tolls: Vec<u16>,
}

/// More than the dearest single step with its toll, and a power of two.
const LANES: usize = 2048;
/// Tenths of a tile a host loses waiting for boats, on each side of the water, and
/// what a cell of open sea costs beside plain ground.
const BOARDING: u32 = 300;
const AFLOAT: u8 = 7;
const TOLL_MAX: u32 = 600;
const UNASKED: u16 = u16::MAX;

impl Ground {
    pub fn lay(map: &GameMap) -> Ground {
        let size = map.size();
        let side = (size + CELL - 1) / CELL;
        let cells = (side * side) as usize;
        let room_at = clearance(map);
        let mut g = Ground {
            size,
            side,
            cost: vec![0; cells * 2],
            links: vec![0; cells * 2],
            foot: vec![Tile::new(0, 0); cells * 2],
            dry: vec![0; cells * 2],
            drink: vec![None; cells * 2],
            hides: vec![false; cells * 2],
            room: vec![0; cells * 2],
            ford: vec![false; cells * 2],
            quays: vec![None; cells],
            parted: parted(map),
            deposits: vec![None; (size * size) as usize],
        };
        for n in map.nodes() {
            if let Some(i) = map.index(Tile::under(n.pos)) {
                g.deposits[i] = Some(n.kind);
            }
        }
        let mut region: Vec<Option<RegionId>> = vec![None; cells * 2];
        let springs = Springs::of(map);
        for c in 0..cells {
            let corner = Tile::new(c as i32 % side * CELL, c as i32 / side * CELL);
            let middle = corner.step(CELL / 2, CELL / 2).centre();
            let (mut sum, mut open, mut dry, mut trees) = (Fx::ZERO, 0i32, 0i32, 0i32);
            let mut best: Option<(Fx, Tile)> = None;
            let mut pool: Option<(u8, Fx, Tile)> = None;
            for t in (0..CELL * CELL).map(|n| corner.step(n % CELL, n / CELL)).filter(|&t| map.contains(t)) {
                let info = map.tile(t);
                g.ford[c] |= info.cover == Biome::Ford;
                if !map.passable(Domain::Land, t) {
                    continue;
                }
                sum += map.move_cost(Domain::Land, t);
                open += 1;
                dry += i32::from(dryness(info.cover));
                trees += i32::from(covers(info.cover));
                g.room[c] = g.room[c].max(room_at[(t.ty * size + t.tx) as usize]);
                let rank = (dist2(t.centre(), middle), t);
                if best.is_none_or(|b| rank < b) {
                    best = Some(rank);
                }
                // A crowd that halts here spreads out, and all of it should reach the water.
                if let Some(off) = springs.off(t).filter(|&off| off <= BRINK && pool.is_none_or(|b| (off, rank.0, t) < b)) {
                    pool = Some((off, rank.0, t));
                }
            }
            let Some((_, foot)) = best else { continue };
            // A cell half shut is slower going than its open tiles say.
            let crowd = Fx::from_num(CELL * CELL + open) / Fx::from_num(2 * open);
            g.cost[c] = (sum / Fx::from_num(open) * crowd * TENTHS as i64).to_num::<i32>().clamp(TENTHS, 250) as u8;
            g.foot[c] = foot;
            g.dry[c] = ((dry * 2 + open) / (2 * open)) as u8;
            g.hides[c] = trees * 2 >= open;
            region[c] = map.region(Domain::Land, foot.centre());
            g.drink[c] = pool.map(|p| p.2).filter(|t| map.region(Domain::Land, t.centre()) == region[c]);
        }
        if g.parted {
            g.launch(map, &mut region);
        }
        g.join(map, &region);
        g
    }

    /// The sea as cells of its own, and the shores where the two meet.
    fn launch(&mut self, map: &GameMap, region: &mut [Option<RegionId>]) {
        let (cells, sea) = (self.cells(), map.main_sea());
        let afloat = |t: Tile| map.region(Domain::Sea, t.centre()) == sea && map.point_clear(Domain::Sea, t.centre());
        for c in 0..cells {
            let corner = Tile::new(c as i32 % self.side * CELL, c as i32 / self.side * CELL);
            let middle = corner.step(CELL / 2, CELL / 2).centre();
            let tiles = || (0..CELL * CELL).map(|n| corner.step(n % CELL, n / CELL)).filter(|&t| map.contains(t));
            let Some(spot) = tiles().filter(|&t| afloat(t)).min_by_key(|t| (dist2(t.centre(), middle), *t)) else { continue };
            (self.cost[cells + c], self.foot[cells + c], self.room[cells + c]) = (AFLOAT, spot, u8::MAX);
            region[cells + c] = sea;
        }
        for c in (0..cells).filter(|&c| region[c].is_some()) {
            let corner = Tile::new(c as i32 % self.side * CELL, c as i32 / self.side * CELL);
            // The water may begin just where the cell ends.
            let round = |over: i32| {
                let n = CELL + over * 2;
                (0..n * n).map(move |i| corner.step(i % n - over, i / n - over)).filter(|&t| map.contains(t))
            };
            let ashore = |t: &Tile| map.region(Domain::Land, t.centre()) == region[c] && map.point_clear(Domain::Land, t.centre());
            let water: Vec<Tile> = round(1).filter(|&w| afloat(w)).collect();
            self.quays[c] = round(0)
                .filter(ashore)
                .flat_map(|t| water.iter().map(move |&w| (dist2(t.centre(), w.centre()), t, w)))
                .min()
                .filter(|q| q.0 <= 5)
                .map(|q| (q.1, q.2));
        }
    }

    fn join(&mut self, map: &GameMap, region: &[Option<RegionId>]) {
        let cells = region.len();
        let shore = self.cells();
        for c in 0..cells {
            let sea = c / shore * shore;
            let domain = if sea > 0 { Domain::Sea } else { Domain::Land };
            let same = |t: Tile, r: Option<RegionId>| r.is_some() && map.region(domain, t.centre()) == r;
            let (x, y) = ((c - sea) as i32 % self.side, (c - sea) as i32 / self.side);
            for (bit, (dx, dy)) in AROUND.iter().enumerate().take(2) {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= self.side || ny >= self.side {
                    continue;
                }
                let n = sea + (ny * self.side + nx) as usize;
                let corner = Tile::new(x * CELL, y * CELL);
                let meets = (0..CELL).any(|k| {
                    let a = if bit == 0 { corner.step(CELL - 1, k) } else { corner.step(k, CELL - 1) };
                    same(a, region[c]) && same(a.step(*dx, *dy), region[n]) && region[c] == region[n]
                });
                if meets {
                    self.links[c] |= 1 << bit;
                    self.links[n] |= 1 << (bit + 2);
                }
            }
        }
        // A corner may be cut only where both ways round it are open.
        for c in 0..cells {
            for bit in 4..8 {
                let (dx, dy) = AROUND[bit];
                let across = AROUND.iter().position(|&d| d == (dx, 0)).expect("a side");
                let along = AROUND.iter().position(|&d| d == (0, dy)).expect("a side");
                let turn = |first: usize, then: usize| {
                    self.links[c] & (1 << first) != 0
                        && self.neighbour(c, first).is_some_and(|n| self.links[n] & (1 << then) != 0)
                };
                if turn(across, along) && turn(along, across) {
                    self.links[c] |= 1 << bit;
                }
            }
        }
    }

    fn neighbour(&self, c: usize, bit: usize) -> Option<usize> {
        let (dx, dy) = AROUND[bit];
        let sea = c / self.cells() * self.cells();
        let (x, y) = ((c - sea) as i32 % self.side + dx, (c - sea) as i32 / self.side + dy);
        ((0..self.side).contains(&x) && (0..self.side).contains(&y)).then(|| sea + (y * self.side + x) as usize)
    }

    /// Cells on the other side of the waterline that a quay joins to this one.
    fn across(&self, c: usize) -> impl Iterator<Item = usize> + '_ {
        let cells = self.cells();
        let berth = move |n: usize| self.quays[n].map(|q| self.cell(q.1.centre()) + cells);
        let out = if c < cells { berth(c) } else { None };
        let back = (c >= cells).then(|| self.beside(c - cells, 1).map(|n| n.0).filter(move |&n| berth(n) == Some(c)));
        out.into_iter().chain(back.into_iter().flatten())
    }

    /// The cell of open water a ship at `p` is in, or one close by.
    pub fn afloat(&self, p: V2) -> Option<usize> {
        let near = self.beside(self.cell(p), 2).map(|(n, off)| (n + self.cells(), off)).filter(|&(n, _)| self.open(n));
        near.min_by_key(|&(n, (x, y))| (x * x + y * y, n)).map(|n| n.0)
    }

    fn beside(&self, c: usize, r: i32) -> impl Iterator<Item = (usize, (i32, i32))> + use<> {
        let (x, y, side) = (c as i32 % self.side, c as i32 / self.side, self.side);
        (-r..=r).flat_map(move |dy| (-r..=r).map(move |dx| (dx, dy))).filter_map(move |(dx, dy)| {
            let (x, y) = (x + dx, y + dy);
            ((0..side).contains(&x) && (0..side).contains(&y)).then(|| ((y * side + x) as usize, (dx, dy)))
        })
    }

    pub fn cells(&self) -> usize {
        self.cost.len() / 2
    }

    pub fn cell(&self, p: V2) -> usize {
        let last = self.size - 1;
        let t = Tile::under(p);
        (t.ty.clamp(0, last) / CELL * self.side + t.tx.clamp(0, last) / CELL) as usize
    }

    /// A place to stand in an open cell.
    pub fn at(&self, c: usize) -> V2 {
        self.foot[c].centre()
    }

    pub fn open(&self, c: usize) -> bool {
        self.cost[c] > 0
    }

    pub fn dry(&self, p: V2) -> u8 {
        self.dry[self.cell(p)]
    }

    pub fn drink(&self, c: usize) -> Option<V2> {
        self.drink[c].map(Tile::centre)
    }

    pub fn ford(&self, c: usize) -> bool {
        self.ford[c]
    }

    pub fn hides(&self, p: V2) -> bool {
        self.hides[self.cell(p)]
    }

    pub fn deposit(&self, t: Tile) -> Option<NodeKind> {
        let inside = t.tx >= 0 && t.ty >= 0 && t.tx < self.size && t.ty < self.size;
        if inside { self.deposits[(t.ty * self.size + t.tx) as usize] } else { None }
    }

    /// Walking distance from the nearest of `from` to every cell, with `toll`
    /// added for each cell entered. With `goal` given it stops there, and cells
    /// further off are left with no more than a guess. Those who have ships may
    /// also go `by_sea`.
    pub fn measure(
        &self,
        from: &[V2],
        goal: Option<V2>,
        by_sea: bool,
        toll: impl Fn(usize) -> u32,
        out: &mut Vec<u16>,
        s: &mut Scratch,
    ) {
        let by_sea = by_sea && self.parted;
        let ashore = |p: &V2| {
            let c = self.cell(*p);
            let near = self.beside(c, 2).filter(|&(n, _)| self.open(n));
            if self.open(c) { Some(c) } else { near.min_by_key(|&(n, (x, y))| (x * x + y * y, n)).map(|n| n.0) }
        };
        let starts: Vec<usize> = from.iter().filter_map(ashore).collect();
        // A goal nobody can stand on is reached beside it, so go on a little.
        let goal = goal.map(|p| self.cell(p)).filter(|&c| self.open(c));
        self.flood(&starts, goal, by_sea, toll, out, s);
    }

    /// How far every cell of the sea is for the nearest of these ships.
    pub fn sail(&self, from: &[V2], out: &mut Vec<u16>, s: &mut Scratch) {
        let starts: Vec<usize> = from.iter().filter_map(|&p| self.afloat(p)).collect();
        self.flood(&starts, None, false, |_| 0, out, s);
    }

    /// The best shore for men at `walk` to meet a ship at `sail` on the way that
    /// `field` measures: whoever is there first waits for the other.
    pub fn meeting(&self, walk: &[u16], sail: &[u16], field: &[u16]) -> Option<(usize, usize)> {
        let cells = self.cells();
        (0..cells)
            .filter(|&c| walk[c] != FAR)
            .filter_map(|c| {
                let sea = cells + self.cell(self.quays[c]?.1.centre());
                let (came, goes) = (*sail.get(sea)?, *field.get(sea)?);
                (came != FAR && goes != FAR).then(|| (u32::from(walk[c].max(came)) + u32::from(goes), c, sea))
            })
            .min()
            .map(|(_, c, sea)| (c, sea))
    }

    pub fn quay(&self, c: usize) -> Option<(Tile, Tile)> {
        self.quays[c]
    }

    fn flood(&self, starts: &[usize], goal: Option<usize>, by_sea: bool, toll: impl Fn(usize) -> u32, out: &mut Vec<u16>, s: &mut Scratch) {
        let nodes = if by_sea || starts.iter().any(|&c| c >= self.cells()) { self.cost.len() } else { self.cells() };
        out.clear();
        out.resize(nodes, FAR);
        s.lanes.resize_with(LANES, Vec::new);
        s.lanes.iter_mut().for_each(Vec::clear);
        s.tolls.clear();
        s.tolls.resize(nodes, UNASKED);
        let mut waiting = 0usize;
        for &c in starts {
            out[c] = 0;
            s.lanes[0].push(c as u16);
            waiting += 1;
        }
        let side = self.side as isize;
        let hops = AROUND.map(|(x, y)| y as isize * side + x as isize);
        let mut d = 0u32;
        while waiting > 0 {
            let mut lane = std::mem::take(&mut s.lanes[d as usize % LANES]);
            waiting -= lane.len();
            for &c in &lane {
                let c = usize::from(c);
                if u32::from(out[c]) != d {
                    continue;
                }
                for n in self.across(c).take(if by_sea { usize::MAX } else { 0 }) {
                    let there = (d + BOARDING).min(u32::from(FAR) - 1);
                    if there < u32::from(out[n]) {
                        out[n] = there as u16;
                        s.lanes[there as usize % LANES].push(n as u16);
                        waiting += 1;
                    }
                }
                for (bit, hop) in hops.iter().enumerate() {
                    if self.links[c] & (1 << bit) == 0 {
                        continue;
                    }
                    let n = c.wrapping_add_signed(*hop);
                    let step = (u32::from(self.cost[c]) + u32::from(self.cost[n])) * CELL as u32 / 2;
                    let step = if bit < 4 { step } else { step * 14 / 10 };
                    if d + step >= u32::from(out[n]) {
                        continue;
                    }
                    if s.tolls[n] == UNASKED {
                        s.tolls[n] = toll(n).min(TOLL_MAX) as u16;
                    }
                    let there = (d + step + u32::from(s.tolls[n])).min(u32::from(FAR) - 1);
                    if there < u32::from(out[n]) {
                        out[n] = there as u16;
                        s.lanes[there as usize % LANES].push(n as u16);
                        waiting += 1;
                    }
                }
            }
            lane.clear();
            s.lanes[d as usize % LANES] = lane;
            if goal.is_some_and(|g| u32::from(out[g]) <= d) {
                break;
            }
            d += 1;
        }
    }

    /// Tiles of plain walking to `p` in a measured field, or nothing when there
    /// is no way.
    pub fn walk(&self, field: &[u16], p: V2) -> Option<Fx> {
        let c = self.cell(p);
        let near = if field[c] != FAR {
            Some(field[c])
        } else {
            self.beside(c, 2).map(|(n, _)| field[n]).filter(|&d| d != FAR).min()
        };
        near.map(|d| Fx::from_num(d) / TENTHS as i64)
    }

    /// The cells walked from where the field was measured to `to`, both included.
    pub fn way(&self, field: &[u16], to: V2) -> Vec<u16> {
        let mut c = self.cell(to);
        if field[c] == FAR {
            let near = self.beside(c, 2).filter(|&(n, _)| field[n] != FAR);
            match near.min_by_key(|&(n, (x, y))| (x * x + y * y, n)) {
                Some((n, _)) => c = n,
                None => return Vec::new(),
            }
        }
        let mut way = self.way_from(field, c);
        way.reverse();
        way
    }

    /// The cells walked by somebody in a known cell, who may be at sea, to where the
    /// field was measured.
    pub fn way_from(&self, field: &[u16], mut c: usize) -> Vec<u16> {
        if field.get(c).is_none_or(|&d| d == FAR) {
            return Vec::new();
        }
        let mut out = vec![c as u16];
        while field[c] != 0 && out.len() < 512 {
            let next = (0..8)
                .filter(|bit| self.links[c] & (1 << bit) != 0)
                .filter_map(|bit| self.neighbour(c, bit))
                .chain(self.across(c).filter(|&n| n < field.len()))
                .min_by_key(|&n| (field[n], n));
            match next {
                Some(n) if field[n] < field[c] => c = n,
                _ => break,
            }
            out.push(c as u16);
        }
        out
    }

    /// Where a march along `way` first goes aboard and first lands again: the shore
    /// and the ship's place for each. A way that begins at sea has only a landing.
    pub fn passage(&self, way: &[u16]) -> Option<[(Tile, Tile); 2]> {
        let cells = self.cells();
        let sea = |c: u16| usize::from(c) >= cells;
        let on = way.iter().position(|&c| sea(c))?;
        let off = on + way[on..].iter().position(|&c| !sea(c))?;
        let landing = self.quays[usize::from(way[off])]?;
        let quay = on.checked_sub(1).and_then(|i| self.quays[usize::from(way[i])]);
        Some([quay.unwrap_or(landing), landing])
    }

    /// A few points that keep a march on `way`: the corners that matter, never
    /// more than `most`, always ending at its end.
    pub fn waypoints(&self, way: &[u16], most: usize) -> Vec<V2> {
        let at: Vec<V2> = way.iter().map(|&c| self.at(usize::from(c))).collect();
        let Some(&last) = at.last() else { return Vec::new() };
        let mut keep = vec![0, at.len() - 1];
        while keep.len() <= most {
            // The point furthest off the line drawn so far is the next corner.
            let mut worst: Option<(Fx, usize)> = None;
            for w in keep.windows(2) {
                for i in w[0] + 1..w[1] {
                    let off = off_line(at[i], at[w[0]], at[w[1]]);
                    if off > Fx::from_num(6) && worst.is_none_or(|b| (off, Reverse(i)) > (b.0, Reverse(b.1))) {
                        worst = Some((off, i));
                    }
                }
            }
            let Some((_, i)) = worst else { break };
            keep.push(i);
            keep.sort_unstable();
        }
        let mut out: Vec<V2> = keep[1..].iter().map(|&i| at[i]).collect();
        *out.last_mut().expect("the end is kept") = last;
        out
    }

    /// Thirst men gain on this way at `speed` before they next drink, and where
    /// along it they last could.
    pub fn thirst(&self, way: &[u16], speed: Fx, start: Fx) -> (Fx, Option<V2>) {
        let (mut now, mut worst, mut spring) = (start, start, None);
        for w in way.windows(2) {
            let (a, b) = (self.at(usize::from(w[0])), self.at(usize::from(w[1])));
            let c = usize::from(w[1]);
            if let Some(pool) = self.drink(c) {
                (now, spring) = (Fx::ZERO, Some(pool));
                continue;
            }
            let secs = b.sub(a).len() * i64::from(self.cost[c]) / TENTHS as i64 / speed.max(Fx::ONE);
            now += secs * i64::from(self.dry[c]) / 2;
            worst = worst.max(now);
        }
        (worst, spring)
    }

    /// The narrowest place on a way, away from both its ends: which cell, and
    /// how many tiles across.
    pub fn narrows(&self, way: &[u16]) -> Option<(usize, u8)> {
        if way.len() < 9 {
            return None;
        }
        way[4..way.len() - 4]
            .iter()
            .map(|&c| (self.room[usize::from(c)], usize::from(c)))
            .min()
            .filter(|&(room, _)| room < NARROW)
            .map(|(room, c)| (c, room * 2))
    }

    /// The nearest place to `p` where halted men are not seen, at least `least`
    /// and at most `most` tiles from it.
    pub fn cover_by(&self, p: V2, least: i32, most: i32, ok: impl Fn(V2) -> bool) -> Option<V2> {
        let home = self.cell(p);
        let r = most / CELL + 1;
        self.beside(home, r)
            .filter(|&(c, _)| self.open(c) && self.hides[c])
            .map(|(c, _)| (dist2(self.at(c), p), c))
            .filter(|&(d, c)| {
                d >= Fx::from_num(least * least) && d <= Fx::from_num(most * most) && ok(self.at(c))
            })
            .min()
            .map(|(_, c)| self.at(c))
    }

    /// The cell with water nearest by `field`.
    pub fn spring(&self, field: &[u16]) -> Option<(V2, Fx)> {
        (0..self.cells())
            .filter(|&c| field[c] != FAR)
            .filter_map(|c| Some((field[c], c, self.drink(c)?)))
            .min_by_key(|&(far, c, _)| (far, c))
            .map(|(far, _, at)| (at, Fx::from_num(far) / TENTHS as i64))
    }

    /// An open place about `r` tiles from `centre` on the side of `toward`.
    pub fn stand_off(&self, centre: V2, toward: V2, r: Fx) -> V2 {
        let way = toward.sub(centre);
        let len = way.len().max(Fx::ONE);
        self.foothold(centre.add(way.scale(r / len))).unwrap_or(centre)
    }

    /// An open place at `want` or close to it, unless that lies well out on the
    /// water or in the cliffs.
    pub fn foothold(&self, want: V2) -> Option<V2> {
        let c = self.cell(want);
        if self.open(c) {
            return Some(self.at(c));
        }
        let near = self.beside(c, 3).map(|(n, _)| n).filter(|&n| self.open(n));
        near.map(|n| self.at(n)).min_by_key(|&p| (dist2(p, want), Tile::under(p)))
    }
}

/// Whether water lies between some of the places a war is fought over.
fn parted(map: &GameMap) -> bool {
    let of = |t: Tile| map.nearest_open(Domain::Land, t.centre(), 9).and_then(|p| map.region(Domain::Land, p));
    let mut all = map.seats().iter().map(|s| s.keep).chain(map.plan().sites.iter().map(|s| s.at)).filter_map(of);
    let first = all.next();
    map.main_sea().is_some() && all.any(|r| Some(r) != first)
}

/// How far a point lies from the straight way between two others.
pub fn off_line(p: V2, a: V2, b: V2) -> Fx {
    let (along, rel) = (b.sub(a), p.sub(a));
    let len = along.len();
    if len < Fx::ONE {
        return rel.len();
    }
    ((rel.x * along.y - rel.y * along.x) / len).abs()
}

/// Steps from every tile to the nearest one that cannot be walked, capped.
fn clearance(map: &GameMap) -> Vec<u8> {
    let size = map.size();
    let n = (size * size) as usize;
    let mut out: Vec<u8> = (0..n)
        .map(|i| {
            let t = Tile::new(i as i32 % size, i as i32 / size);
            if map.passable(Domain::Land, t) { 100 } else { 0 }
        })
        .collect();
    let mut relax = |x: i32, y: i32, near: [(i32, i32); 4]| {
        let i = (y * size + x) as usize;
        for (dx, dy) in near {
            let (nx, ny) = (x + dx, y + dy);
            if (0..size).contains(&nx) && (0..size).contains(&ny) {
                out[i] = out[i].min(out[(ny * size + nx) as usize] + 1);
            }
        }
    };
    for y in 0..size {
        for x in 0..size {
            relax(x, y, [(-1, 0), (0, -1), (-1, -1), (1, -1)]);
        }
    }
    for y in (0..size).rev() {
        for x in (0..size).rev() {
            relax(x, y, [(1, 0), (0, 1), (1, 1), (-1, 1)]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: i32, y: i32) -> V2 {
        Tile::new(x, y).centre()
    }

    /// Two plains with a cliff between them and a gap four wide.
    fn pass() -> GameMap {
        let row = |y: i32| -> String {
            (0..80).map(|x| if (38..42).contains(&x) && !(60..64).contains(&y) { '#' } else { '.' }).collect()
        };
        GameMap::from_ascii(&(0..80).map(row).collect::<Vec<_>>().join("\n"))
    }

    fn measured(g: &Ground, from: V2) -> Vec<u16> {
        let mut out = Vec::new();
        g.measure(&[from], None, false, |_| 0, &mut out, &mut Scratch::default());
        out
    }

    #[test]
    fn the_way_goes_through_the_pass_and_knows_it_is_narrow() {
        let g = Ground::lay(&pass());
        let field = measured(&g, v(10, 10));
        let walk = g.walk(&field, v(70, 10)).unwrap();
        assert!(walk > Fx::from_num(100) && walk < Fx::from_num(150), "{walk}");
        let way = g.way(&field, v(70, 10));
        let (c, width) = g.narrows(&way).unwrap();
        assert!((34..46).contains(&Tile::under(g.at(c)).tx) && width <= 6, "{width}");
        let points = g.waypoints(&way, 5);
        assert!(points.len() <= 5 && points.iter().any(|p| p.y > 54), "{points:?}");
        assert!(dist2(*points.last().unwrap(), v(70, 10)) < 20);
    }

    #[test]
    fn nobody_is_told_to_stand_on_the_water() {
        let row = format!("{}{}\n", ".".repeat(24), "~".repeat(40));
        let map = GameMap::from_ascii(&row.repeat(64));
        let g = Ground::lay(&map);
        let near = g.foothold(v(27, 30)).unwrap();
        assert!(map.passable(Domain::Land, Tile::under(near)) && dist2(near, v(27, 30)) < 100, "{near:?}");
        assert_eq!(g.foothold(v(55, 30)), None);
    }

    #[test]
    fn a_wall_without_a_gap_has_no_way_round() {
        let g = Ground::lay(&GameMap::from_ascii(&"....................####....................\n".repeat(44)));
        let field = measured(&g, v(4, 20));
        assert_eq!(g.walk(&field, v(40, 20)), None);
        assert!(g.way(&field, v(40, 20)).is_empty());
    }

    #[test]
    fn ships_make_a_way_over_the_sea_with_a_quay_on_either_shore() {
        for wide in 12..18 {
            let row = format!("....C{}{}V{}\n", ".".repeat(15), "~".repeat(wide), ".".repeat(43 - wide));
            let g = Ground::lay(&GameMap::from_ascii(&row.repeat(64)));
            assert!(g.parted);
            assert_eq!(g.walk(&measured(&g, v(4, 20)), v(60, 40)), None);
            let mut field = Vec::new();
            g.measure(&[v(4, 20)], None, true, |_| 0, &mut field, &mut Scratch::default());
            let way = g.way(&field, v(60, 40));
            let [(quay, berth), (beach, off)] = g.passage(&way).unwrap();
            let east = 20 + wide as i32;
            assert!(quay.tx < 20 && berth.tx >= 20 && off.tx < east && beach.tx >= east, "{quay:?} {berth:?} {off:?} {beach:?}");
        }
    }

    #[test]
    fn whoever_is_sent_to_drink_stands_where_he_can() {
        let mut art = vec![vec!['.'; 80]; 80];
        for (y, row) in art.iter_mut().enumerate() {
            row[37 + y / 20] = '=';
        }
        let map = GameMap::from_ascii(&art.iter().map(|r| r.iter().collect::<String>() + "\n").collect::<String>());
        let (g, springs) = (Ground::lay(&map), Springs::of(&map));
        let pools: Vec<V2> = (0..g.cells()).filter_map(|c| g.drink(c)).collect();
        assert!(pools.len() > 40 && pools.iter().all(|&p| springs.near(p)));
        let (at, _) = g.spring(&measured(&g, v(4, 40))).unwrap();
        assert!(springs.near(at));
    }

    #[test]
    fn men_go_aboard_where_their_ship_can_meet_them() {
        // A spit of land with sea on either side, and the far country beyond both.
        let row = |y: usize| {
            let land = |mark: &str, wide: usize| if (8..92).contains(&y) { mark.repeat(wide) } else { "~".repeat(wide) };
            let (home, there) = if y == 50 { ("C", "V") } else { (".", ".") };
            format!("{0}{1}{2}{0}{3}{4}\n", "~".repeat(20), land(home, 1), land(".", 19), land(there, 1), land(".", 39))
        };
        let g = Ground::lay(&GameMap::from_ascii(&(0..100).map(row).collect::<String>()));
        let mut s = Scratch::default();
        let (walk, mut sail, mut field) = (measured(&g, v(30, 40)), Vec::new(), Vec::new());
        g.measure(&[v(80, 40)], None, true, |_| 0, &mut field, &mut s);
        for (ship, east) in [(v(50, 40), true), (v(10, 40), false)] {
            g.sail(&[ship], &mut sail, &mut s);
            let (c, sea) = g.meeting(&walk, &sail, &field).unwrap();
            assert_eq!(g.at(sea).x > 36, east, "{c} {:?}", g.at(sea));
        }
    }

    #[test]
    fn a_toll_turns_the_march_aside() {
        let g = Ground::lay(&GameMap::from_ascii(&format!("{}\n", ".".repeat(80)).repeat(80)));
        let mut out = Vec::new();
        let feared = g.cell(v(40, 40));
        g.measure(
            &[v(4, 40)],
            None,
            false,
            |c| if dist2(g.at(c), g.at(feared)) < 200 { 200 } else { 0 },
            &mut out,
            &mut Scratch::default(),
        );
        let way = g.way(&out, v(76, 40));
        assert!(way.iter().all(|&c| dist2(g.at(usize::from(c)), g.at(feared)) >= 150));
    }

    #[test]
    fn desert_dries_men_and_an_oasis_on_the_way_does_not() {
        let art = |middle: &str| format!("{}{middle}{}\n", "d".repeat(80), "d".repeat(78)).repeat(160);
        let dry = |middle| {
            let g = Ground::lay(&GameMap::from_ascii(&art(middle)));
            let way = g.way(&measured(&g, v(2, 80)), v(156, 80));
            g.thirst(&way, crate::fx!("2.2"), Fx::ZERO).0
        };
        assert!(dry("dd") > Fx::from_num(60));
        assert!(dry("--") < dry("dd") * 2 / 3);
    }
}
